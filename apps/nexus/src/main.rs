//! Nexus browser window: an address bar over a page. Pages load in a thread of their own; the title bar shows RAM,
//! frame time, time to first frame and, for pages from the network, the network time.

use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::{error_page, interpret_input, load_target, Action, LoadError, Loaded, Page, Scroll, Session};
use nexus_engine::{Target, Url};
use nexus_net::Client;
use nexus_paint::{DisplayList, Frame};
use nexus_sys::{clipboard_text, set_clipboard_text};
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use softbuffer::{Context, Surface};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Window, WindowId};

mod bar;
mod field;
mod input;

use bar::{bar_hit, Bar, BarPart, BarView, BAR_HEIGHT};
use field::{classify_key, FieldKey, TextField};
use input::{bar_cursor, button_step, history_key, ignores_repeat, page_cursor, page_point, Step};

const BACKGROUND: u32 = 0x00FF_FFFF;
const TITLE_REFRESH: Duration = Duration::from_secs(1);
/// Shown when no thread can be started for a load.
const NO_THREAD: &str = "Der Ladevorgang kann nicht gestartet werden.";
/// Shown when a load thread panics.
const LOAD_PANIC: &str = "Beim Laden ist ein interner Fehler aufgetreten.";

/// Sent to the event loop by a load thread.
enum UserEvent {
    Loaded { generation: u64, result: Result<Loaded, LoadError> },
}

/// The page on screen and everything that belongs to showing it.
struct Shown {
    /// File name or URL, for the title.
    name: String,
    /// What went wrong, for an error page.
    error: Option<String>,
    /// Time to fetch the HTML, for a page from the network.
    net_ms: Option<f64>,
    page: Page,
    scroll: Scroll,
    frame: Option<Frame>,
}

struct Gfx {
    window: Rc<Window>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    /// Start of the latest load; for the page given on the command line, the process start.
    start: Instant,
    fonts: Fonts,
    glyphs: GlyphCache,
    client: Client,
    proxy: EventLoopProxy<UserEvent>,
    session: Session,
    /// The generation and target of the last load started, to name its error page.
    last_load: Option<(u64, Target)>,
    shown: Option<Box<Shown>>,
    /// The page viewport in CSS px, from the last window size that was not 0×0.
    device: Device,
    field: TextField,
    /// The keyboard focus is in the address field.
    focused: bool,
    bar: Bar,
    /// The bar's display list as last rastered.
    bar_list: Option<DisplayList>,
    bar_frame: Option<Frame>,
    gfx: Option<Gfx>,
    modifiers: ModifiersState,
    /// The mouse position in device px.
    cursor: (f64, f64),
    /// The mouse cursor icon as last set on the window.
    icon: CursorIcon,
    /// Time from [`App::start`] to the first presented frame of the page shown.
    first_frame_ms: Option<f64>,
    /// Render time of the last frame (bar and page).
    frame_ms: f64,
}

/// The window's scale factor; anything that is not finite and positive counts as 1.
fn sane_scale(scale: f64) -> f32 {
    let scale = scale as f32;
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// Height of the bar in device px: `round(40 · scale)`.
fn bar_px(scale: f32) -> u32 {
    (BAR_HEIGHT * scale).round() as u32
}

/// Device px to CSS px.
fn css_px(v: f64, scale: f32) -> f32 {
    v as f32 / scale
}

/// Whether the device row `y` lies in the bar.
fn in_bar(y: f64, scale: f32) -> bool {
    y < bar_px(scale) as f64
}

/// The page viewport in CSS px for a window of `width` × `height` device px: everything below the bar.
fn page_device(width: u32, height: u32, scale: f32) -> Device {
    Device { width: width as f32 / scale, height: height.saturating_sub(bar_px(scale)) as f32 / scale, scale }
}

/// The page viewport for a window of `width` × `height` device px at `scale` if it differs from `current`; `None`
/// for a 0×0 (minimised) window, which keeps viewport, layout and scroll as they are.
fn new_viewport(current: Device, width: u32, height: u32, scale: f32) -> Option<Device> {
    if width == 0 || height == 0 {
        return None;
    }
    let device = page_device(width, height, scale);
    (device != current).then_some(device)
}

/// A finished load shows its address in the field, unless the field has the focus: then the text the user is
/// typing, the caret, the selection and the focus stay as they are.
fn show_address(field: &mut TextField, focused: bool, address: &str) {
    if !focused {
        field.set(address);
    }
}

/// The address text for the command-line argument: a path that exists becomes absolute (so a relative path opens
/// the file instead of being searched for), anything else stays as given.
fn command_line_input(arg: &str) -> String {
    let path = Path::new(arg);
    match path.exists().then(|| std::path::absolute(path)) {
        Some(Ok(abs)) => abs.display().to_string(),
        _ => arg.to_owned(),
    }
}

/// The URL a load of `target` stands for: the URL itself or the file's `file:` URL (`about:blank` if it has none).
fn requested_url(target: &Target) -> Url {
    let url = match target {
        Target::Url(url) => Some(url.clone()),
        Target::File(path) => std::path::absolute(path).ok().and_then(|p| Url::from_file_path(p).ok()),
    };
    url.unwrap_or_else(|| Url::parse("about:blank").expect("constant URL"))
}

/// Runs `load` for `target`; a panic becomes a [`LoadError`], so that the session still gets a result and ends
/// the pending load.
fn guarded(target: &Target, load: impl FnOnce() -> Result<Loaded, LoadError>) -> Result<Loaded, LoadError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(load))
        .unwrap_or_else(|_| Err(LoadError { url: requested_url(target).to_string(), message: LOAD_PANIC.to_owned() }))
}

/// The page's name in the title: a file's name, else the URL.
fn page_name(url: &Url) -> String {
    let file = url.to_file_path().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()));
    file.unwrap_or_else(|| url.to_string())
}

/// Whether two display lists paint the same, whatever their generations.
fn same_list(a: &DisplayList, b: &DisplayList) -> bool {
    a.canvas == b.canvas && a.extent == b.extent && a.items == b.items && a.bounds == b.bounds && a.glyphs == b.glyphs
}

/// Makes `frame` `width` × `height` device px at `scale`; false if there can be no such frame.
fn fit(frame: &mut Option<Frame>, width: u32, height: u32, scale: f32) -> bool {
    match frame {
        Some(f) if (f.width(), f.height(), f.scale()) == (width, height, scale) => true,
        Some(f) => f.resize(width, height, scale),
        None => {
            *frame = Frame::new(width, height, scale);
            frame.is_some()
        }
    }
}

impl App {
    fn new(start: Instant, proxy: EventLoopProxy<UserEvent>) -> App {
        App {
            start,
            fonts: Fonts::system(),
            glyphs: GlyphCache::new(DEFAULT_GLYPH_BUDGET),
            client: Client::new(),
            proxy,
            session: Session::new(),
            last_load: None,
            shown: None,
            device: Device::DESKTOP,
            field: TextField::new(),
            focused: false,
            bar: Bar::new(),
            bar_list: None,
            bar_frame: None,
            gfx: None,
            modifiers: ModifiersState::empty(),
            cursor: (0.0, 0.0),
            icon: CursorIcon::Default,
            first_frame_ms: None,
            frame_ms: 0.0,
        }
    }

    /// Opens the command-line argument; without one the window starts empty with the focus in the field.
    fn start_session(&mut self) {
        // The first page counts from the process start, as in the baselines before M5.
        let process_start = self.start;
        let opened = std::env::args().nth(1).is_some_and(|arg| self.open(&command_line_input(&arg)));
        self.start = process_start;
        if !opened {
            self.focused = true;
        }
    }

    /// Opens typed input in the session; false for empty input.
    fn open(&mut self, input: &str) -> bool {
        let Some((target, fragment)) = interpret_input(input) else { return false };
        let actions = self.session.open(target, fragment, self.scroll_y());
        self.run(actions);
        self.field.set(&self.session.bar_text());
        self.focused = false;
        true
    }

    /// Carries out what the session asks for.
    fn run(&mut self, actions: Vec<Action>) {
        for action in actions {
            match action {
                Action::Load { generation, target } => self.spawn_load(generation, target),
                Action::ScrollTo(y) => self.scroll_with(|s| s.to(y)),
                Action::ScrollToAnchor(fragment) => {
                    if let Some(y) = self.shown.as_ref().and_then(|s| s.page.anchor_top(&fragment)) {
                        self.scroll_with(|s| s.to(y));
                    }
                }
            }
        }
        self.request_redraw();
    }

    /// Loads `target` in a thread of its own for the current viewport; the result comes back as a [`UserEvent`].
    fn spawn_load(&mut self, generation: u64, target: Target) {
        self.start = Instant::now();
        self.last_load = Some((generation, target.clone()));
        let (device, client, proxy) = (self.device, self.client.clone(), self.proxy.clone());
        let spawned = std::thread::Builder::new().name("load".into()).spawn(move || {
            let result = guarded(&target, || load_target(&target, &device, &client));
            // A closed event loop wants no page any more.
            let _ = proxy.send_event(UserEvent::Loaded { generation, result });
        });
        if spawned.is_err() {
            let url = self.requested_url_of(generation).to_string();
            let error = LoadError { url, message: NO_THREAD.to_owned() };
            let _ = self.proxy.send_event(UserEvent::Loaded { generation, result: Err(error) });
        }
    }

    /// The URL of the load `generation` if it is the last one started (only that one can be accepted).
    fn requested_url_of(&self, generation: u64) -> Url {
        match &self.last_load {
            Some((g, target)) if *g == generation => requested_url(target),
            _ => Url::parse("about:blank").expect("constant URL"),
        }
    }

    /// A load is done: shows its page (or an error page for its URL) unless the session has moved on.
    fn loaded(&mut self, generation: u64, result: Result<Loaded, LoadError>) {
        let (load_url, doc_url) = match &result {
            Ok(l) => (l.load_url.clone(), l.doc_url.clone()),
            Err(_) => {
                let url = self.requested_url_of(generation);
                (url.clone(), url)
            }
        };
        let net = matches!(load_url.scheme(), "http" | "https");
        let name = page_name(&load_url);
        let Some(actions) = self.session.loaded(generation, load_url, doc_url) else { return };
        let (mut page, error) = match result {
            Ok(l) => (l.page, None),
            Err(e) => (error_page(&e, &self.device), Some(format!("{}: {}", e.url, e.message))),
        };
        // Styled for the viewport when the load started: a new width restyles, lays out and paints.
        if !page.resize(&self.device, &mut self.fonts) {
            page.layout(&mut self.fonts);
            page.paint(&self.fonts);
        }
        let net_ms = (net && error.is_none()).then_some(page.timings.net_ms);
        let mut scroll = Scroll::new();
        scroll.set_extent(page.content_height(), self.device.height);
        let frame = self.shown.take().and_then(|s| s.frame);
        self.first_frame_ms = None;
        self.shown = Some(Box::new(Shown { name, error, net_ms, page, scroll, frame }));
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.refresh_title();
        self.update_cursor();
    }

    fn title(&self) -> String {
        let ram = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let Some(s) = &self.shown else { return format!("Nexus — RAM {ram:.1} MB") };
        if let Some(e) = &s.error {
            return format!("Nexus — Fehler: {e}");
        }
        let first = self.first_frame_ms.map_or(String::from("…"), |ms| format!("{ms:.0} ms"));
        let net = s.net_ms.map_or(String::new(), |ms| format!(" — Netz {ms:.0} ms"));
        format!("Nexus — {} — RAM {ram:.1} MB — Bild {:.1} ms — erstes Bild {first}{net}", s.name, self.frame_ms)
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

    /// Brings the page viewport in line with the window's current size and scale: lays out again only if the CSS
    /// width changed, keeps the scroll in range. Runs on `Resized` and before every frame, never inside
    /// `ScaleFactorChanged`: there winit (Windows) already reports the new scale with the old physical size, which
    /// would give a wrong width and two needless layouts.
    fn sync_size(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let size = gfx.window.inner_size();
        let scale = sane_scale(gfx.window.scale_factor());
        let Some(device) = new_viewport(self.device, size.width, size.height, scale) else { return };
        self.device = device;
        if let Some(s) = &mut self.shown {
            if s.page.resize(&self.device, &mut self.fonts)
                && let Some(frame) = &mut s.frame
            {
                frame.invalidate();
            }
            s.scroll.set_extent(s.page.content_height(), self.device.height);
        }
    }

    /// Draws the bar into the top rows and the page below it. The bar is rastered again only when its display list
    /// changes.
    fn redraw(&mut self) {
        self.sync_size();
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
        let scale = sane_scale(gfx.window.scale_factor());
        let (w, h) = (w.get(), h.get());
        let bar_h = bar_px(scale).min(h);
        let (bar_buf, page_buf) = buf.split_at_mut(w as usize * bar_h as usize);
        let mut ms = 0.0;

        let view = BarView {
            field: &self.field,
            focused: self.focused,
            can_back: self.session.can_back(),
            can_forward: self.session.can_forward(),
            loading: self.session.loading(),
        };
        let list = self.bar.build(&view, css_px(w as f64, scale), &mut self.fonts);
        if !self.bar_list.as_ref().is_some_and(|old| same_list(old, &list)) {
            self.bar_list = Some(list);
        }
        let ready = fit(&mut self.bar_frame, w, bar_h, scale);
        if let (true, Some(frame), Some(list)) = (ready, &mut self.bar_frame, &self.bar_list) {
            ms += frame.render(list, 0.0, &self.fonts, &mut self.glyphs).ms;
            frame.copy_xrgb(bar_buf);
        } else {
            bar_buf.fill(BACKGROUND);
        }

        let mut painted = false;
        if let Some(s) = &mut self.shown
            && fit(&mut s.frame, w, h - bar_h, scale)
            && let (Some(frame), Some(list)) = (&mut s.frame, &s.page.display)
        {
            ms += frame.render(list, s.scroll.y(), &self.fonts, &mut self.glyphs).ms;
            frame.copy_xrgb(page_buf);
            painted = true;
        }
        if !painted {
            page_buf.fill(BACKGROUND);
        }
        self.frame_ms = ms;
        let _ = buf.present();
        if painted && self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.start.elapsed().as_secs_f64() * 1000.0);
            self.refresh_title();
        }
    }

    fn scroll_y(&self) -> f32 {
        self.shown.as_ref().map_or(0.0, |s| s.scroll.y())
    }

    /// Scrolls with `f`; redraws only if the position changed.
    fn scroll_with(&mut self, f: impl FnOnce(&mut Scroll) -> bool) {
        if let Some(s) = &mut self.shown
            && f(&mut s.scroll)
        {
            self.request_redraw();
            // The page moved under the mouse.
            self.update_cursor();
        }
    }

    /// The link of the shown page under the mouse, if the mouse is over the page.
    fn link_under_mouse(&self) -> Option<Url> {
        let gfx = self.gfx.as_ref()?;
        let scale = sane_scale(gfx.window.scale_factor());
        if in_bar(self.cursor.1, scale) {
            return None;
        }
        let shown = self.shown.as_ref()?;
        let (x, y) = page_point(self.cursor.0, self.cursor.1, scale, bar_px(scale), shown.scroll.y());
        shown.page.link_at(x, y)
    }

    /// Sets the mouse cursor icon for the mouse position; the window is only touched when the icon changes. While a
    /// load is pending the page still shown answers.
    fn update_cursor(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        let icon = if in_bar(self.cursor.1, scale) {
            let width = css_px(gfx.window.inner_size().width as f64, scale);
            let part = bar_hit(css_px(self.cursor.0, scale), css_px(self.cursor.1, scale), width);
            bar_cursor(part, self.session.can_back(), self.session.can_forward())
        } else {
            page_cursor(self.link_under_mouse().is_some())
        };
        if icon != self.icon {
            self.icon = icon;
            if let Some(gfx) = &self.gfx {
                gfx.window.set_cursor(icon);
            }
        }
    }

    /// Goes one step through the history; the session decides what that means (scroll restore, reload).
    fn step(&mut self, step: Step) {
        let scroll = self.scroll_y();
        let actions = match step {
            Step::Back => self.session.back(scroll),
            Step::Forward => self.session.forward(scroll),
        };
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.request_redraw();
        self.update_cursor();
    }

    /// Follows `url`, a link of the shown page; the session decides whether and how.
    fn follow(&mut self, url: &Url) {
        let actions = self.session.link(url, self.scroll_y());
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.request_redraw();
    }

    /// A key press: Alt+←/→ step through the history; Ctrl+L selects the address; otherwise the key edits the field
    /// when that has the focus, else scrolls. Holding Enter or Alt+←/→ acts once.
    fn key(&mut self, event: &KeyEvent) {
        let (alt, ctrl) = (self.modifiers.alt_key(), self.modifiers.control_key());
        if event.repeat && ignores_repeat(&event.logical_key, alt, ctrl) {
            return;
        }
        if let Some(step) = history_key(&event.logical_key, alt, ctrl) {
            self.step(step);
            return;
        }
        let logical = match &event.logical_key {
            Key::Character(c) => Some(c.as_str()),
            _ => None,
        };
        let text = event.text.as_ref().map(|t| t.as_str());
        let typed = classify_key(ctrl, alt, logical, text);
        if typed == FieldKey::Shortcut('l') {
            self.focused = true;
            self.field.select_all();
            self.request_redraw();
        } else if self.focused {
            self.field_key(&event.logical_key, typed);
        } else {
            self.scroll_key(&event.logical_key);
        }
    }

    /// A key press with the focus in the address field.
    fn field_key(&mut self, key: &Key, typed: FieldKey) {
        let shift = self.modifiers.shift_key();
        match key {
            Key::Named(NamedKey::Enter) => {
                let input = self.field.text().to_owned();
                self.open(&input);
            }
            Key::Named(NamedKey::Escape) => {
                self.field.set(&self.session.bar_text());
                self.focused = false;
            }
            Key::Named(NamedKey::Backspace) => self.field.backspace(),
            Key::Named(NamedKey::Delete) => self.field.delete(),
            Key::Named(NamedKey::ArrowLeft) => self.field.left(shift),
            Key::Named(NamedKey::ArrowRight) => self.field.right(shift),
            Key::Named(NamedKey::Home) => self.field.home(shift),
            Key::Named(NamedKey::End) => self.field.end(shift),
            _ => match typed {
                FieldKey::Insert(text) => self.field.insert(&text),
                FieldKey::Shortcut('a') => self.field.select_all(),
                FieldKey::Shortcut('c') => {
                    if let Some(selected) = self.field.selected_text() {
                        set_clipboard_text(selected);
                    }
                }
                FieldKey::Shortcut('x') => {
                    // Only what reached the clipboard leaves the field.
                    if self.field.selected_text().is_some_and(set_clipboard_text) {
                        self.field.cut();
                    }
                }
                FieldKey::Shortcut('v') => {
                    if let Some(pasted) = clipboard_text() {
                        self.field.insert(&pasted);
                    }
                }
                _ => return,
            },
        }
        self.request_redraw();
    }

    /// A key press without the focus in the field: scrolls the page.
    fn scroll_key(&mut self, key: &Key) {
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

    /// A left click (on press) at the mouse position: into the field focuses it and places the caret; on an active
    /// button steps through the history; into the page takes the focus away and follows a link under the mouse.
    fn click(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        let width = css_px(gfx.window.inner_size().width as f64, scale);
        let (x, y) = (css_px(self.cursor.0, scale), css_px(self.cursor.1, scale));
        if !in_bar(self.cursor.1, scale) {
            self.focused = false;
            if let Some(url) = self.link_under_mouse() {
                self.follow(&url);
            }
        } else {
            let part = bar_hit(x, y, width);
            if part == BarPart::Field {
                self.focused = true;
                let at = self.bar.caret_at(x, &self.field, &mut self.fonts);
                self.field.set_caret(at);
            } else if let Some(step) = button_step(part, self.session.can_back(), self.session.can_forward()) {
                self.step(step);
            }
        }
        self.request_redraw();
    }
}

impl ApplicationHandler<UserEvent> for App {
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
                self.gfx = Some(Gfx { window, surface });
                self.sync_size();
                self.start_session();
                self.refresh_title();
                self.request_redraw();
            }
            Err(e) => {
                eprintln!("error: cannot create drawing surface: {e}");
                event_loop.exit();
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Loaded { generation, result } => self.loaded(generation, result),
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        if let StartCause::ResumeTimeReached { .. } | StartCause::Init = cause {
            self.refresh_title();
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + TITLE_REFRESH));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(_) => {
                self.sync_size();
                self.request_redraw();
            }
            // The size that goes with the new scale arrives later (`Resized`, or unchanged): the frame syncs then.
            WindowEvent::ScaleFactorChanged { .. } => self.request_redraw(),
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                self.update_cursor();
            }
            // Middle and right buttons do nothing (there are no tabs to open a link in).
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => match button {
                MouseButton::Left => self.click(),
                MouseButton::Back => self.step(Step::Back),
                MouseButton::Forward => self.step(Step::Forward),
                _ => {}
            },
            // The wheel scrolls the page even with the focus in the field.
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self.gfx.as_ref().map_or(1.0, |g| sane_scale(g.window.scale_factor()));
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * Scroll::WHEEL,
                    MouseScrollDelta::PixelDelta(p) => css_px(-p.y, scale),
                };
                self.scroll_with(|s| s.by(dy));
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.key(&event),
            _ => {}
        }
    }
}

fn main() {
    let start = Instant::now();
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("error: cannot start event loop: {e}");
            std::process::exit(1);
        }
    };
    let mut app = App::new(start, event_loop.create_proxy());
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_text::testfont;

    #[test]
    fn bar_height_in_device_px() {
        assert_eq!(bar_px(1.0), 40);
        assert_eq!(bar_px(1.25), 50);
        assert_eq!(bar_px(1.5), 60);
        assert_eq!(bar_px(1.75), 70);
        assert_eq!(bar_px(1.1), 44);
        assert_eq!(bar_px(1.3), 52);
    }

    #[test]
    fn page_viewport_lies_below_the_bar() {
        assert_eq!(page_device(1280, 800, 1.0), Device { width: 1280.0, height: 760.0, scale: 1.0 });
        assert_eq!(page_device(1600, 1000, 1.25), Device { width: 1280.0, height: 760.0, scale: 1.25 });
        assert_eq!(page_device(1600, 1000, 1.25).scale, 1.25);
        // At 1.1 the bar is 44 device px: (800 − 44) / 1.1 CSS px.
        assert_eq!(page_device(1100, 800, 1.1), Device { width: 1100.0 / 1.1, height: 756.0 / 1.1, scale: 1.1 });
        // A window lower than the bar leaves no page.
        assert_eq!(page_device(800, 30, 1.0), Device { width: 800.0, height: 0.0, scale: 1.0 });
    }

    #[test]
    fn viewport_follows_only_real_changes() {
        let current = page_device(1280, 800, 1.0);
        assert_eq!(new_viewport(current, 1280, 800, 1.0), None);
        assert_eq!(new_viewport(current, 0, 0, 1.0), None);
        assert_eq!(new_viewport(current, 1280, 0, 1.0), None);
        assert_eq!(new_viewport(current, 1280, 900, 1.0), Some(Device { width: 1280.0, height: 860.0, scale: 1.0 }));
        // Moving to a 125% monitor: winit keeps the logical size, so the CSS viewport stays the same, but the scale
        // is new (`resolution` queries): a real change. Once it is known, the same size is no change any more.
        let moved = new_viewport(current, 1600, 1000, 1.25).expect("scale changed");
        assert_eq!((moved.width, moved.height, moved.scale), (1280.0, 760.0, 1.25));
        assert_eq!(new_viewport(moved, 1600, 1000, 1.25), None);
        // Inside `ScaleFactorChanged` the size is still the old one: that would be a different (wrong) width.
        assert_eq!(new_viewport(current, 1280, 800, 1.25).map(|d| d.width), Some(1024.0));
        // A scale change without a new physical size (no `Resized` follows) is a real change, synced by the frame.
        assert_eq!(new_viewport(current, 1280, 800, 2.0), Some(Device { width: 640.0, height: 360.0, scale: 2.0 }));
    }

    #[test]
    fn finished_load_leaves_a_focused_field_alone() {
        let mut field = TextField::new();
        field.set("half typ");
        field.left(true);
        show_address(&mut field, true, "https://example.com/");
        assert_eq!((field.text(), field.caret(), field.selection()), ("half typ", 7, Some(7..8)));
        show_address(&mut field, false, "https://example.com/");
        assert_eq!((field.text(), field.selection()), ("https://example.com/", None));
    }

    #[test]
    fn clicks_map_to_css_px() {
        assert_eq!(css_px(500.0, 1.25), 400.0);
        assert!(in_bar(0.0, 1.0) && in_bar(39.9, 1.0) && !in_bar(40.0, 1.0));
        assert!(in_bar(49.9, 1.25) && !in_bar(50.0, 1.25));
        // The bottom device row of the bar maps into the bar's 40 CSS px.
        assert!(css_px(49.0, 1.25) < BAR_HEIGHT);
        assert_eq!(sane_scale(0.0), 1.0);
        assert_eq!(sane_scale(f64::NAN), 1.0);
        assert_eq!(sane_scale(1.5), 1.5);
    }

    #[test]
    fn existing_relative_path_on_the_command_line_opens_the_file() {
        // Tests run in the package directory.
        let input = command_line_input("Cargo.toml");
        match interpret_input(&input) {
            Some((Target::File(path), None)) => assert!(path.is_absolute() && path.ends_with("Cargo.toml"), "{path:?}"),
            other => panic!("{input}: {other:?}"),
        }
        assert_eq!(command_line_input("example.com"), "example.com");
        assert_eq!(command_line_input("no-such-file.html"), "no-such-file.html");
    }

    #[test]
    fn error_pages_stand_for_the_requested_url() {
        let url = Url::parse("https://example.com/a").unwrap();
        assert_eq!(requested_url(&Target::Url(url.clone())), url);
        let file = requested_url(&Target::File("Cargo.toml".into()));
        assert_eq!(file.scheme(), "file");
        assert!(file.path().ends_with("/apps/nexus/Cargo.toml"), "{file}");
    }

    #[test]
    fn page_names() {
        let file = requested_url(&Target::File("Cargo.toml".into()));
        assert_eq!(page_name(&file), "Cargo.toml");
        assert_eq!(page_name(&Url::parse("https://example.com/").unwrap()), "https://example.com/");
    }

    #[test]
    fn bar_list_comparison_ignores_the_generation() {
        let mut fonts = Fonts::from_static(&[testfont::test()], "Test");
        let mut field = TextField::new();
        field.set("https://example.com/");
        let mut bar = Bar::new();
        let mut view = BarView { field: &field, focused: false, can_back: false, can_forward: false, loading: false };
        let a = bar.build(&view, 800.0, &mut fonts);
        let b = bar.build(&view, 800.0, &mut fonts);
        assert_ne!(a.generation(), b.generation());
        assert!(same_list(&a, &b));
        view.focused = true;
        assert!(!same_list(&a, &bar.build(&view, 800.0, &mut fonts)));
        view.focused = false;
        view.loading = true;
        assert!(!same_list(&a, &bar.build(&view, 800.0, &mut fonts)));
    }

    #[test]
    fn a_panicking_load_becomes_an_error() {
        let target = Target::Url(Url::parse("https://x.test/a").unwrap());
        let err = guarded(&target, || panic!("broken page")).err().unwrap();
        assert_eq!(err, LoadError { url: "https://x.test/a".to_owned(), message: LOAD_PANIC.to_owned() });
        let failed = LoadError { url: "u".to_owned(), message: "m".to_owned() };
        assert_eq!(guarded(&target, || Err(failed.clone())).err(), Some(failed));
    }
}
