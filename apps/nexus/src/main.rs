//! Nexus browser window: opens a local HTML file, paints it and scrolls it. The window shows
//! RAM, frame time and time to first frame in its title bar.

use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::{open_file, Page, Scroll};
use nexus_paint::Frame;
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

#[cfg_attr(not(test), allow(dead_code))] // wired into the window in Task 9
mod field;

#[cfg_attr(not(test), allow(dead_code))] // wired into the window in Task 9
mod bar;

const BACKGROUND: u32 = 0x00FF_FFFF;
const TITLE_REFRESH: Duration = Duration::from_secs(1);

/// What the window shows.
enum Content {
    Nothing,
    Page(Box<Loaded>),
    Failed(String),
}

/// A page and everything that belongs to showing it.
struct Loaded {
    name: String,
    page: Page,
    scroll: Scroll,
    frame: Option<Frame>,
}

struct Gfx {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    start: Instant,
    fonts: Fonts,
    glyphs: GlyphCache,
    content: Content,
    gfx: Option<Gfx>,
    modifiers: ModifiersState,
    /// Time from process start to the first presented frame.
    first_frame_ms: Option<f64>,
    /// Render time of the last frame.
    frame_ms: f64,
}

/// The window's inner size in CSS px.
fn device_of(window: &Window) -> Device {
    let size = window.inner_size();
    let scale = window.scale_factor() as f32;
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    Device { width: size.width as f32 / scale, height: size.height as f32 / scale }
}

impl App {
    fn new(start: Instant) -> App {
        App {
            start,
            fonts: Fonts::system(),
            glyphs: GlyphCache::new(DEFAULT_GLYPH_BUDGET),
            content: Content::Nothing,
            gfx: None,
            modifiers: ModifiersState::empty(),
            first_frame_ms: None,
            frame_ms: 0.0,
        }
    }

    /// Loads the file named on the command line (if any) for a window of `device` size.
    fn load(&mut self, device: &Device) {
        let Some(arg) = std::env::args().nth(1) else { return };
        let path = Path::new(&arg);
        self.content = match open_file(path, device) {
            Ok(opened) => {
                let mut page = opened.page;
                page.layout(&mut self.fonts);
                page.paint(&self.fonts);
                let name = path.file_name().map_or(arg.clone(), |n| n.to_string_lossy().into_owned());
                let mut scroll = Scroll::new();
                scroll.set_extent(page.content_height(), device.height);
                Content::Page(Box::new(Loaded { name, page, scroll, frame: None }))
            }
            Err(e) => Content::Failed(format!("{arg}: {e}")),
        };
    }

    fn title(&self) -> String {
        let ram = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        match &self.content {
            Content::Nothing => format!("Nexus — RAM {ram:.1} MB"),
            Content::Failed(e) => format!("Nexus — Fehler: {e}"),
            Content::Page(l) => {
                let first = self.first_frame_ms.map_or(String::from("…"), |ms| format!("{ms:.0} ms"));
                format!(
                    "Nexus — {} — RAM {ram:.1} MB — Bild {:.1} ms — erstes Bild {first}",
                    l.name, self.frame_ms
                )
            }
        }
    }

    fn refresh_title(&self) {
        if let Some(gfx) = &self.gfx {
            gfx.window.set_title(&self.title());
        }
    }

    fn request_redraw(&self) {
        if let Some(gfx) = &self.gfx {
            gfx.window.request_redraw();
        }
    }

    /// The window changed size or scale: lay out again if the width changed, keep the scroll in range.
    fn resized(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let size = gfx.window.inner_size();
        // Minimizing reports 0×0: keep the layout and scroll as they are.
        if size.width == 0 || size.height == 0 {
            return;
        }
        let device = device_of(&gfx.window);
        if let Content::Page(l) = &mut self.content {
            if l.page.resize(&device, &mut self.fonts)
                && let Some(frame) = &mut l.frame
            {
                frame.invalidate();
            }
            l.scroll.set_extent(l.page.content_height(), device.height);
        }
        gfx.window.request_redraw();
    }

    fn redraw(&mut self) {
        let Some(gfx) = &mut self.gfx else { return };
        let size = gfx.window.inner_size();
        // Minimized windows report 0×0; softbuffer needs non-zero sizes.
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if gfx.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = gfx.surface.buffer_mut() else { return };
        let mut painted = false;
        if let Content::Page(l) = &mut self.content {
            let scale = gfx.window.scale_factor() as f32;
            let ready = match &mut l.frame {
                Some(f) if (f.width(), f.height(), f.scale()) == (w.get(), h.get(), scale) => true,
                Some(f) => f.resize(w.get(), h.get(), scale),
                None => {
                    l.frame = Frame::new(w.get(), h.get(), scale);
                    l.frame.is_some()
                }
            };
            if let (true, Some(frame), Some(list)) = (ready, &mut l.frame, &l.page.display) {
                let stats = frame.render(list, l.scroll.y(), &self.fonts, &mut self.glyphs);
                self.frame_ms = stats.ms;
                frame.copy_xrgb(&mut buf);
                painted = true;
            }
        }
        if !painted {
            buf.fill(BACKGROUND);
        }
        let _ = buf.present();
        if painted && self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.start.elapsed().as_secs_f64() * 1000.0);
            self.refresh_title();
        }
    }

    /// Scrolls with `f`; redraws only if the position changed.
    fn scroll_with(&mut self, f: impl FnOnce(&mut Scroll) -> bool) {
        if let Content::Page(l) = &mut self.content
            && f(&mut l.scroll)
        {
            self.request_redraw();
        }
    }

    fn key(&mut self, key: &Key) {
        let shift = self.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::ArrowUp) => self.scroll_with(|s| s.by(-Scroll::LINE)),
            Key::Named(NamedKey::ArrowDown) => self.scroll_with(|s| s.by(Scroll::LINE)),
            Key::Named(NamedKey::PageUp) => self.scroll_with(|s| s.by(-s.page())),
            Key::Named(NamedKey::PageDown) => self.scroll_with(|s| s.by(s.page())),
            Key::Named(NamedKey::Space) => {
                self.scroll_with(|s| if shift { s.by(-s.page()) } else { s.by(s.page()) });
            }
            Key::Named(NamedKey::Home) => self.scroll_with(|s| s.to(0.0)),
            Key::Named(NamedKey::End) => self.scroll_with(|s| s.to(f32::MAX)),
            _ => {}
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.title())
            .with_inner_size(LogicalSize::new(1280.0, 800.0));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Rc::new(w),
            Err(e) => {
                eprintln!("error: cannot create window: {e}");
                event_loop.exit();
                return;
            }
        };
        let surface = Context::new(window.clone()).and_then(|ctx| Surface::new(&ctx, window.clone()));
        match surface {
            Ok(surface) => {
                let device = device_of(&window);
                self.gfx = Some(Gfx { window, surface });
                self.load(&device);
                self.refresh_title();
                self.request_redraw();
            }
            Err(e) => {
                eprintln!("error: cannot create drawing surface: {e}");
                event_loop.exit();
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } | StartCause::Init = cause {
            if let Some(gfx) = &self.gfx {
                gfx.window.set_title(&self.title());
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + TITLE_REFRESH));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.resized(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self.gfx.as_ref().map_or(1.0, |g| g.window.scale_factor() as f32);
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * Scroll::WHEEL,
                    MouseScrollDelta::PixelDelta(p) => -(p.y as f32) / scale,
                };
                self.scroll_with(|s| s.by(dy));
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key);
            }
            _ => {}
        }
    }
}

fn main() {
    let start = Instant::now();
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("error: cannot start event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(start);
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
