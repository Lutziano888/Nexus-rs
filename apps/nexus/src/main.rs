//! Nexus browser window. M0: opens a local HTML file, parses it and shows node count
//! and RAM usage in the title bar. Page painting arrives in M4.

use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{Window, WindowId};

const BACKGROUND: u32 = 0x00FF_FFFF;
const TITLE_REFRESH: Duration = Duration::from_secs(1);

/// What the window shows about the loaded file.
enum Loaded {
    Nothing,
    Page { name: String, nodes: usize },
    Failed(String),
}

impl Loaded {
    fn from_args() -> Self {
        let Some(path) = std::env::args().nth(1) else { return Loaded::Nothing };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let doc = nexus_dom::parse_html_bytes(&bytes, None);
                let name = Path::new(&path)
                    .file_name()
                    .map_or(path.clone(), |n| n.to_string_lossy().into_owned());
                Loaded::Page { name, nodes: doc.len() }
            }
            Err(e) => Loaded::Failed(format!("{path}: {e}")),
        }
    }

    fn title(&self) -> String {
        let ram = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        match self {
            Loaded::Nothing => format!("Nexus — RAM {ram:.1} MB"),
            Loaded::Page { name, nodes } => format!("Nexus — {name} — {nodes} Knoten — RAM {ram:.1} MB"),
            Loaded::Failed(e) => format!("Nexus — Fehler: {e}"),
        }
    }
}

struct Gfx {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    loaded: Loaded,
    gfx: Option<Gfx>,
}

impl App {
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
        if let Ok(mut buf) = gfx.surface.buffer_mut() {
            buf.fill(BACKGROUND);
            let _ = buf.present();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.gfx.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title(self.loaded.title())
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
            Ok(surface) => self.gfx = Some(Gfx { window, surface }),
            Err(e) => {
                eprintln!("error: cannot create drawing surface: {e}");
                event_loop.exit();
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } | StartCause::Init = cause {
            if let Some(gfx) = &self.gfx {
                gfx.window.set_title(&self.loaded.title());
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + TITLE_REFRESH));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) | WindowEvent::RedrawRequested => self.redraw(),
            _ => {}
        }
    }
}

fn main() {
    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("error: cannot start event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App { loaded: Loaded::from_args(), gfx: None };
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
