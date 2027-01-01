//! Nexus browser window: an address bar over a page. Pages load in a thread of their own; the title bar shows RAM,
//! frame time, time to first frame and, for pages from the network, the network time.

// A released build is started from the Start menu: no console window.
#![cfg_attr(released, windows_subsystem = "windows")]

use std::collections::HashMap;
use std::num::NonZeroU32;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nexus_block::Blocker;
use nexus_css::{Cursor, Device};
use nexus_engine::{
    control_value, error_page, interpret_input, is_text_control, load_own, load_target, Search, OWN, Action, Caret, Edit, LoadError, Loaded, Move,
    Page, Scroll, Session,
};
use nexus_engine::{frames, ImageEvent, ImageService, ImageSource, MouseKind, NodeId, Js, Target, Update, Url};
use nexus_image::{DecodedCache, DECODED_BUDGET};
use nexus_net::Client;
use nexus_paint::{Before, Bitmaps, DisplayList, Frame, VideoPlace};
use nexus_sys::{clipboard_text, set_clipboard_text};
use nexus_text::{Fonts, GlyphCache, DEFAULT_GLYPH_BUDGET};
use softbuffer::{Context, Rect, Surface};
use keys::Press;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Theme, Window, WindowId};

mod bar;
mod bookmarks;
mod classic {
    pub mod bar;
    pub mod menu;
}
mod design;
mod cinema;
mod drive;
mod keys;
mod field;
mod input;
mod look;
mod menu;
mod pages;
mod ride;
mod shelf;
mod sites;
mod update;

use bar::{BarPart, BarView, TabLabel};
use bookmarks::{Bookmarks, Entry};
use pages::Act;
use design::{Bar, Design};
use shelf::{Does, Popup, Shelf};
use sites::Sites;
use field::{classify_key, FieldKey, TextField};
use input::{bar_cursor, button_step, history_key, ignores_repeat, page_cursor, page_point, reload_key, Step};

/// The scripts of the page hear of a moving mouse at most this often, about once per picture (as in Chrome).
const MOUSE_EVERY: Duration = Duration::from_millis(7);
/// When the page changed under a mouse that stands still, what is under it now is looked up this much later.
const MOUSE_LOOK: Duration = Duration::from_millis(50);
/// Presses this close to each other, in time and place (CSS px), count as a double click.
const DOUBLE_CLICK: (Duration, f32) = (Duration::from_millis(500), 4.0);

const BACKGROUND: u32 = 0x00FF_FFFF;
const DARK_BACKGROUND: u32 = 0x0012_1212;
/// The blue of [`look::BLUE`] in the pixels of the window.
const LINE_COLOR: u32 = 0x001D_10FF;

/// While a wheel glide runs, the page's timers get a turn at most this often, and a short one. Without any, someone who
/// keeps scrolling sees no new pictures; each turn costs a hitch.
const GLIDE_TIMER_GAP: Duration = Duration::from_millis(250);
/// A turn that was expensive is followed by a pause this many times as long, so the glide keeps most of the time.
const GLIDE_TIMER_PAUSE: u32 = 12;

/// When timers due at `due` may run, after a turn that ended at `ran.0` and took `ran.1`: during a glide not at once.
/// They must not wait for the page to rest: someone who keeps scrolling would never see the pictures the scripts load.
fn timer_time(due: Instant, gliding: bool, ran: Option<(Instant, Duration)>) -> Instant {
    match ran {
        Some((end, cost)) if gliding => due.max(end + GLIDE_TIMER_GAP.max(cost * GLIDE_TIMER_PAUSE)),
        _ => due,
    }
}
/// While a wheel glide runs, what the scripts changed is laid out and painted at most this often: such a frame takes
/// twice as long as one that only moves the page, and pages change something on most steps.
const GLIDE_UPDATE_GAP: Duration = Duration::from_millis(120);
/// The same while a thread of its own moves the page (see [`ride`]): the glide does not wait for it.
const RIDE_UPDATE_GAP: Duration = Duration::from_millis(30);

/// While scripts have timers due, pictures that arrive are drawn at most this often.
const PICTURES_GAP: Duration = Duration::from_millis(16);
/// While a canvas is drawn by its thread, this often is looked whether it is done.
const CANVAS_LOOK: Duration = Duration::from_millis(3);
/// Between two display lists of an animated page that another thread paints.
const ANIMATED_GAP: Duration = Duration::from_millis(4);
/// The script engine does its own work (collecting garbage) when no script and no picture is due for this long.
const ENGINE_ROOM: Duration = Duration::from_millis(1);
/// On a page that is never that quiet, the script engine waits at most this long.
const ENGINE_PATIENCE: Duration = Duration::from_secs(2);

/// The time to wake up instead of the one in `flow`, if something is due before it.
fn sooner(flow: ControlFlow, due: Option<Instant>) -> Option<Instant> {
    match flow {
        ControlFlow::Poll => None,
        ControlFlow::Wait => due,
        ControlFlow::WaitUntil(wake) => due.filter(|t| *t < wake),
    }
}

/// How many times in a row the button went down with a press at `at` now; `last`: the press before, and its number.
fn clicks_in_a_row(last: Option<(Instant, (f32, f32), u32)>, now: Instant, at: (f32, f32)) -> u32 {
    match last {
        Some((t, (x, y), n)) if now.duration_since(t) <= DOUBLE_CLICK.0 && (x - at.0).abs() <= DOUBLE_CLICK.1 && (y - at.1).abs() <= DOUBLE_CLICK.1 => n + 1,
        _ => 1,
    }
}

/// Whether a frame takes over what the scripts changed; `last`: when a frame did so before; `gap`: the least time between
/// two such frames, if there is one.
fn update_now(gap: Option<Duration>, last: Option<Instant>, now: Instant) -> bool {
    gap.is_none_or(|gap| last.is_none_or(|t| now.duration_since(t) >= gap))
}

/// Scripts may leave the page this often within [`SCRIPT_NAV_SPAN`]: a sign-in passes through several pages quickly, a
/// page that reloads itself for ever is stopped.
const SCRIPT_NAVS: usize = 5;
const SCRIPT_NAV_SPAN: Duration = Duration::from_secs(10);
/// Whether a script may leave the page at `now`, after having done so at the times in `navs` (which gets this one).
fn may_navigate(navs: &mut Vec<Instant>, now: Instant) -> bool {
    navs.retain(|&t| now.saturating_duration_since(t) < SCRIPT_NAV_SPAN);
    let may = navs.len() < SCRIPT_NAVS;
    if may {
        navs.push(now);
    }
    may
}
/// A page that loads itself again waits at least this long, whatever it says.
const SHORTEST_REFRESH: Duration = Duration::from_secs(1);
/// What the window's thread is busy with and since when, for [`watch_for_hangs`]; `None` while it waits for events.
static BUSY: Mutex<Option<(Instant, &'static str)>> = Mutex::new(None);

/// Notes that the window's thread starts on `what` (`None`: it is done).
fn busy(what: Option<&'static str>) {
    *BUSY.lock().unwrap_or_else(|e| e.into_inner()) = what.map(|w| (Instant::now(), w));
}

/// Diagnostics (`NEXUS_PERF`): when the window does not answer for seconds, says what it is busy with and in which
/// script function.
fn watch_for_hangs() {
    if std::env::var_os("NEXUS_PERF").is_none() {
        return;
    }
    let _ = std::thread::Builder::new().name("hang-watch".into()).spawn(|| loop {
        std::thread::sleep(Duration::from_secs(3));
        let now = *BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((since, what)) = now.filter(|(t, _)| t.elapsed() > Duration::from_secs(3)) {
            eprintln!("hang: {:.0} s in: {what}", since.elapsed().as_secs_f64());
            nexus_js::report_stuck_script();
        }
    });
}
/// The time between two pictures of a bar that moves, and how long the mouse rests on a button before its tip shows.
const BAR_EVERY: Duration = Duration::from_millis(16);
const TIP_AFTER: Duration = Duration::from_millis(450);
/// How long a word to the user stays.
const WORD_FOR: Duration = Duration::from_secs(2);
/// The tabs closed last that can be opened again.
const CLOSED_TABS: usize = 10;
const TITLE_REFRESH: Duration = Duration::from_secs(1);
/// How long the scripts that wait for the first picture of a page wait at most.
const REST_WAIT: Duration = Duration::from_millis(100);
/// How often players are asked for pictures and events at least.
const MEDIA_EVERY: Duration = Duration::from_millis(16);
/// The rows from `first` to before `end` of a window `width` px wide; `None` if there are none.
fn window_rows(width: u32, first: u32, end: u32) -> Option<Rect> {
    Some(Rect { x: 0, y: first, width: NonZeroU32::new(width)?, height: NonZeroU32::new(end.saturating_sub(first))? })
}

/// Shown when no thread can be started for a load.
const NO_THREAD: &str = "Der Ladevorgang kann nicht gestartet werden.";
/// Shown when a load thread panics.
const LOAD_PANIC: &str = "Beim Laden ist ein interner Fehler aufgetreten.";

/// Sent to the event loop by a load thread or the image service.
enum UserEvent {
    Loaded { generation: u64, result: Result<Loaded, LoadError> },
    /// A result of the image service is waiting in [`App::inbox`].
    ImageReady,
    /// The answer to a script's `fetch`/`XMLHttpRequest`.
    Net { generation: u64, id: u32, result: Result<nexus_engine::NetReply, ()> },
    /// The document of a frame of the page.
    Frame { generation: u64, done: nexus_engine::frames::FrameLoaded },
    /// The script engine left itself something to do.
    Engine,
    /// The search for an update or its download ended.
    Update(update::Done),
    /// The user picked this file with bookmarks.
    Picked(std::path::PathBuf),
    /// The picture of a site, by its [`sites::key`].
    Site(String, Vec<u8>),
}

/// The page on screen and everything that belongs to showing it.
struct Shown {
    /// The load generation of the page; image events of other generations are ignored.
    generation: u64,
    /// File name or URL, for the title.
    name: String,
    /// What went wrong, for an error page.
    error: Option<String>,
    /// Time to fetch the HTML, for a page from the network.
    net_ms: Option<f64>,
    page: Page,
    /// The page's JavaScript realm (it lives on this thread), for events and timers.
    js: Option<Js>,
    /// For the requests it makes.
    client: Client,
    scroll: Scroll,
    /// Not here while the page is on a [`ride`].
    frame: Option<Frame>,
    ride: Option<ride::Ride>,
    /// When the page wants to move on by itself and where to (`None`: load it again); see [`Page::refresh`].
    refresh: Option<(Instant, Option<Url>)>,
}

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Update,
    /// Remembers the page, or forgets it.
    Keep,
    /// Shows advertising on the site, or leaves it out again.
    Ads,
    Bookmarks,
    Settings,
    Design,
    Version,
}

/// How a page was shown the first time, while scripts of it waited for that.
#[derive(Default)]
struct Landed {
    /// The place it was scrolled to, and what for.
    y: f32,
    actions: Vec<Action>,
    at: Option<Instant>,
}

/// When and where a page shown at `at` wants to move on by itself; an error page stays.
fn refresh_due(page: &Page, error: bool, at: Instant) -> Option<(Instant, Option<Url>)> {
    let (after, url) = page.refresh().filter(|_| !error)?;
    Some((at + if url.is_none() { after.max(SHORTEST_REFRESH) } else { after }, url))
}

/// Where on the page the mouse button went down.
#[derive(Clone, Copy)]
enum Held {
    Page(NodeId),
    Frame(frames::Hit),
}

/// What the bar and its menus are painted with.
struct Pictures<'a>(&'a look::Icons, &'a Sites);

impl nexus_paint::Bitmaps for Pictures<'_> {
    fn bitmap(&self, name: &str) -> Option<&nexus_image::Bitmap> {
        self.0.bitmap(name).or_else(|| self.1.bitmap(name))
    }
}

struct Gfx {
    window: Rc<Window>,
    /// Lets the bar of the new design be the title bar.
    #[cfg(windows)]
    caption: Option<nexus_sys::caption::OwnCaption>,
    surface: Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    /// Start of the latest load; for the page given on the command line, the process start.
    start: Instant,
    fonts: Fonts,
    glyphs: GlyphCache,
    client: Client,
    /// What leaves advertising out of the pages.
    ads: Arc<Blocker>,
    /// The client for the requests of the page shown, for those its scripts make on threads of their own.
    page_client: Arc<Mutex<Client>>,
    search: Search,
    bookmarks: Bookmarks,
    /// The pictures of the sites that have a bookmark.
    sites: Sites,
    /// The user wants to see the bookmarks bar; it shows as soon as there is a bookmark.
    shelf_on: bool,
    /// That bar as last laid out, and for which bookmarks ([`Bookmarks::version`]), width and design.
    shelf: Option<((u64, f32, Design), Shelf)>,
    /// An open menu of that bar or of the star, and the part it hangs on.
    popup: Option<(Popup, BarPart)>,
    /// What the page with the bookmarks says about the last click there, and the address of the one whose title is being
    /// changed.
    notice: String,
    editing: Option<String>,
    proxy: EventLoopProxy<UserEvent>,
    /// The session of the active tab; the other tabs hold theirs in [`App::tabs`] (that of the active one is a
    /// placeholder there).
    session: Session,
    tabs: Vec<Tab>,
    active: usize,
    /// The sessions of the tabs closed last, the newest at the end.
    closed: Vec<Tab>,
    /// Tabs opened so far.
    tab_count: u64,
    /// Fetches and decodes the images of the page shown; its results come back as [`UserEvent::Image`].
    images: ImageService,
    /// Results of the image service not yet applied. They are taken before the timers run: a script batch can take
    /// hundreds of ms, and the event queue is only read after it.
    inbox: Arc<Mutex<Vec<ImageEvent>>>,
    /// Decoded images, kept across pages (Back shows them at once).
    bitmaps: DecodedCache,
    /// What the headers that arrived since the last frame need of the page; applied once before the next frame.
    pending: Update,
    /// Decodes asked for and not answered yet, with their size, so a frame does not ask again.
    decoding: HashMap<Arc<str>, (u32, u32)>,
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
    icons: look::Icons,
    /// The part of the bar under the mouse, since when, and whether the button went down on it (then it has no tip).
    bar_hover: (BarPart, Instant),
    bar_pressed: bool,
    /// The left button went down on the bar and is down still.
    bar_down: bool,
    /// The tip of that part shows.
    tip: bool,
    /// When the bar last moved, and when it moves on: its buttons are springs, and a load has a ball that jumps.
    bar_moved: Instant,
    bar_due: Option<Instant>,
    /// Dark or light as the user chose it with the moon; `None`: as the system.
    dark: Option<bool>,
    gfx: Option<Gfx>,
    modifiers: ModifiersState,
    /// The mouse position in device px.
    cursor: (f64, f64),
    /// The left mouse button is down (a drag selects text in a field).
    pressed: bool,
    /// Where the button went down on the page, until it is up again.
    held: Option<Held>,
    /// When and where (CSS px) the button went down last, and how many times in a row.
    clicks: Option<(Instant, (f32, f32), u32)>,
    /// When the page is told next where the mouse is, and whether it moved since the last time.
    mouse_due: Option<Instant>,
    mouse_moved: bool,
    /// When the page was told last.
    mouse_told: Option<Instant>,
    /// The page has the whole screen: no bar.
    fullscreen: bool,
    /// The page has not heard yet that this changed.
    fullscreen_news: bool,
    /// The mouse cursor icon as last set on the window.
    icon: CursorIcon,
    /// Time from [`App::start`] to the first presented frame of the page shown.
    first_frame_ms: Option<f64>,
    /// Render time of the last frame (bar and page).
    frame_ms: f64,
    /// When the wheel glide last advanced.
    last_glide: Option<Instant>,
    /// When a frame last took over the changes of the scripts.
    last_flush: Option<Instant>,
    /// When the page's timers ran last, and how long that took with the update it caused.
    timers_ran: Option<(Instant, Duration)>,
    /// A script changed the document since the last frame: restyle and layout happen once, before the next frame.
    script_dirty: bool,
    /// Scripts of the page wait for its first picture, but not longer than this (a minimized window draws none).
    rest_due: Option<Instant>,
    /// Where the page was scrolled to for its first picture, and what for.
    landed: Landed,
    /// Where the page scrolled itself to; done once the layout its script made is there.
    scroll_wish: Option<f32>,
    /// When a script last navigated (`location.reload()`): one navigation per few seconds stops reload loops.
    script_navs: Vec<Instant>,
    /// When the last redraw ended and how long it took: a script that keeps changing the page redraws at a pace that
    /// leaves the script most of the time.
    last_redraw: Option<(Instant, Duration)>,
    /// The pictures of the monitor, counted.
    beat: Option<Arc<nexus_sys::Beat>>,
    /// A redraw that waits for its turn after script changes.
    redraw_due: Option<Instant>,
    /// The window was asked to draw and has not yet.
    redraw_asked: std::cell::Cell<bool>,
    /// When to look whether the canvases are drawn.
    canvas_due: Option<Instant>,
    /// When the players are asked again for pictures and events (while one plays or loads).
    media_due: Option<Instant>,
    /// Shows the pictures of a playing video, where that takes no painting of the page.
    cinema: Option<cinema::Cinema>,
    /// Moves the page while it glides; `None` where only the window's thread can draw.
    rider: Option<ride::Rider>,
    /// Has this thread look for turns of the wheel while a script runs, see [`ride::Job::look`].
    look: Option<Arc<dyn Fn() + Send + Sync>>,
    /// Where those go: the ride that is on.
    wheel_to: Rc<std::cell::RefCell<Option<ride::Wheel>>>,
    /// Above 0 no ride begins.
    still: u32,
    /// The fonts as the rider needs them, and how many faces they had.
    painting_fonts: Option<(usize, Arc<Fonts>)>,
    /// Where the last frame found the place of that video, and for what; `None`: to be looked for again.
    placed: Option<Placed>,
    /// The page (its generation) and the window size whose pixels the window's buffer was last filled with.
    copied: Option<(u64, u32, u32)>,
    /// The window size for which its buffer has the bar as last painted, also while another thread shows the page.
    bar_copied: Option<(u32, u32)>,
    /// The menu under the three dots is open; the row under the mouse.
    menu: Option<Option<usize>>,
    /// Something to tell the user, below the bar, and until when.
    word: Option<(&'static str, Instant)>,
    update: update::State,
    /// Diagnostics: `NEXUS_DRIVE`.
    drive: drive::Drive,
}

/// The place of a video in the window.
struct Placed {
    /// The list of the page, the key of the picture, the first device row of the page, the size of the page area and
    /// its scale.
    of: (u64, Arc<str>, i32, (u32, u32), f32),
    place: Option<Arc<VideoPlace>>,
    /// Something else may lie over it by now.
    old: bool,
}

/// A tab: its session while it is in the background, and the title shown in the strip.
struct Tab {
    session: Session,
    title: String,
    /// A number of its own: it chooses the little sign before the title.
    id: u64,
}

impl Tab {
    fn new(id: u64) -> Tab {
        Tab { session: Session::new(), title: String::new(), id }
    }
}

/// Puts the tab of a bookmark opened in the background at the end of the row, as Chromium does with bookmarks.
fn open_behind(tabs: &mut Vec<Tab>, tab: Tab) {
    tabs.push(tab);
}

/// The text of the page's `<title>`, whitespace collapsed.
fn page_title(page: &Page) -> Option<String> {
    let doc = &page.doc;
    let title = doc.descendants(doc.root()).find(|&n| doc.local_name(n) == Some("title"))?;
    let text = doc.text_content(title).split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// What a tab without a title shows: the host of its address, else the address, else "Neuer Tab".
fn tab_fallback(address: &str) -> String {
    if address.is_empty() {
        return "Neuer Tab".to_owned();
    }
    Url::parse(address).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| address.to_owned())
}

/// The window's scale factor; anything that is not finite and positive counts as 1.
fn sane_scale(scale: f64) -> f32 {
    let scale = scale as f32;
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

/// Height in device px of a bar `bar` CSS px high.
fn bar_px(bar: f32, scale: f32) -> u32 {
    (bar * scale).round() as u32
}

/// Device px to CSS px.
fn css_px(v: f64, scale: f32) -> f32 {
    v as f32 / scale
}

/// Where a page scrolled to `y` in a view `height` px high goes to show a line at `top`; `None` if one sees it.
fn reveal(top: f32, y: f32, height: f32) -> Option<f32> {
    // The line itself takes some room too.
    let seen = top >= y && top + 60.0 <= y + height;
    (!seen).then(|| (top - height / 3.0).max(0.0))
}

/// Whether the device row `y` lies in the bar.
fn in_bar(bar: f32, y: f64, scale: f32) -> bool {
    y < bar_px(bar, scale) as f64
}

/// The page viewport in CSS px for a window of `width` × `height` device px: everything below the bar.
fn page_device(bar: f32, width: u32, height: u32, scale: f32) -> Device {
    Device { width: width as f32 / scale, height: height.saturating_sub(bar_px(bar, scale)) as f32 / scale, scale, dark: false }
}

/// Whether pages and the bar are dark: as the user set it in the system (`theme`), or as `NEXUS_THEME` says (`dark` or
/// `light`; for tests and screenshots).
fn prefers_dark(theme: Option<Theme>) -> bool {
    static FORCED: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    match FORCED.get_or_init(|| std::env::var("NEXUS_THEME").ok()).as_deref() {
        Some("dark") => true,
        Some("light") => false,
        _ => theme == Some(Theme::Dark),
    }
}

/// The file that remembers a choice of dark or light.
fn look_file() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("look.txt"))
}

/// The file that remembers which design the user chose; without it the window has the classic one.
fn design_file() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("design.txt"))
}

/// The file that remembers the search engine.
fn search_file() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("search.txt"))
}

/// The file that remembers that the bookmarks bar is not to show.
fn shelf_file() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("shelf.txt"))
}

/// The file that remembers where advertising is not left out.
fn ads_file() -> Option<std::path::PathBuf> {
    data_dir().map(|d| d.join("ads.txt"))
}

/// Writes `text` into a file of the browser's own data; `None` removes it. Where that fails, a choice holds until the
/// window closes.
fn remember(file: Option<std::path::PathBuf>, text: Option<&str>) {
    let Some(file) = file else { return };
    let _ = match text {
        Some(text) => file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, text)),
        None => std::fs::remove_file(&file),
    };
}

/// Dark or light as `text`, the content of that file, says.
fn chosen_look(text: &str) -> Option<bool> {
    match text.trim() {
        "dark" => Some(true),
        "light" => Some(false),
        _ => None,
    }
}

/// The page viewport for a window of `width` × `height` device px at `scale` if it differs from `current`; `None`
/// for a 0×0 (minimised) window, which keeps viewport, layout and scroll as they are.
fn new_viewport(bar: f32, current: Device, width: u32, height: u32, scale: f32) -> Option<Device> {
    if width == 0 || height == 0 {
        return None;
    }
    let device = Device { dark: current.dark, ..page_device(bar, width, height, scale) };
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
        Target::Url(url) | Target::Post { url, .. } => Some(url.clone()),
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

/// `scroll` as another thread had it, for `page` in a view `height` px high. A page that is laid out but not painted has
/// no height: it must not be taken for empty.
fn came_back(mut scroll: Scroll, page: &Page, height: f32) -> Scroll {
    if page.display.is_some() {
        scroll.set_extent(page.content_height(), height);
    }
    scroll
}

/// `fonts` as another thread needs them to paint; `kept`: the last ones and how many faces they had.
fn painting_fonts(kept: &mut Option<(usize, Arc<Fonts>)>, fonts: &Fonts) -> Arc<Fonts> {
    let faces = fonts.loaded_faces();
    match kept {
        Some((n, copy)) if *n == faces => copy.clone(),
        _ => kept.insert((faces, Arc::new(fonts.for_painting()))).1.clone(),
    }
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
            // Room to paint ahead (see [`ride`]): one window more.
            *frame = Frame::with_spare(width, height, scale, height);
            frame.is_some()
        }
    }
}

/// Sends the `<img>`s whose picture is there (or failed) their `load` (or `error`) event: pages reveal a picture from
/// it. True if there were any.
fn tell_loaded_images(shown: &mut Shown, fonts: &mut Fonts) -> bool {
    let Some(js) = &mut shown.js else { return false };
    let loaded = shown.page.take_loaded_images();
    if loaded.is_empty() {
        return false;
    }
    shown.page.media_install();
    let all_fonts: *mut Fonts = &raw mut *fonts;
    shown.page.live(fonts, &mut |_| (), |doc| frames::with_fonts(all_fonts, || {
        for &(n, ok) in &loaded {
            js.dispatch(doc, Some(n), if ok { "load" } else { "error" }, false, "Event", &[]);
        }
    }));
    true
}

/// The picture of `key` is there, or another one: the next frame shows it.
fn show_picture(shown: &mut Shown, bitmaps: &mut DecodedCache, key: Arc<str>, bitmap: nexus_image::Bitmap) {
    // The frame only paints new rows when scrolling: the bitmap may land in rows already shown.
    if let (Some(frame), Some(list)) = (&mut shown.frame, &shown.page.display) {
        frame.image_arrived(list, &key);
    }
    if let Some(ride) = &mut shown.ride {
        ride.picture(key.clone(), bitmap.clone());
    }
    bitmaps.insert(key, bitmap);
}

/// An event of the image service for the page `generation` shown in `shown`: a header goes to the page and raises
/// `pending` (applied once before the next frame), a bitmap goes into `bitmaps` and makes the frame paint in full.
/// Events of other generations change nothing. True if the window must draw again.
fn apply_image_event(
    shown: &mut Shown,
    generation: u64,
    event: ImageEvent,
    bitmaps: &mut DecodedCache,
    pending: &mut Update,
) -> bool {
    match event {
        ImageEvent::Probed { generation: g, key, probe } if g == generation => {
            let mut update = shown.page.image_probed(&key, probe);
            if frames::image_probed(&key, &probe) {
                update = update.max(Update::Repaint);
            }
            *pending = pending.max(update);
            update != Update::None
        }
        ImageEvent::Decoded { generation: g, key, bitmap } if g == generation => {
            show_picture(shown, bitmaps, key, bitmap);
            true
        }
        _ => false,
    }
}

/// Lays out and paints the page again as `pending` says, once for all headers since the last frame, and resets it.
/// The scroll position stays in CSS px, only clamped to the new height in the viewport `device`.
/// Paints the page again with the boxes as they are; the frame keeps the rows that look the same.
fn repaint(shown: &mut Shown, fonts: &Fonts) {
    let before = shown.page.take_painted();
    shown.page.paint(fonts);
    if let (Some(frame), Some(before), Some(list)) = (&mut shown.frame, before, &shown.page.display) {
        frame.list_changed(list, &before);
    }
}

fn apply_pending(shown: &mut Shown, pending: &mut Update, device: Device, fonts: &mut Fonts) {
    match std::mem::replace(pending, Update::None) {
        Update::None => return,
        Update::Repaint => repaint(shown, fonts),
        Update::Relayout => {
            shown.page.layout(fonts);
            shown.page.paint(fonts);
        }
    }
    shown.scroll.set_extent(shown.page.content_height(), device.height);
}

/// The decodes to ask for from `wanted` (see [`Page::wanted_sizes_in`]): keys without a bitmap in `bitmaps` or with
/// one smaller than wanted on either side, unless a decode at that size is already on its way (`decoding`, which
/// gets the new ones). Stops before the wanted bitmaps (cached, on their way and new) would need more than `budget`
/// bytes, the budget of `bitmaps`: else each arrival would evict another wanted one, decoded again next frame.
fn decodes_wanted(
    wanted: Vec<(Arc<str>, u32, u32)>,
    bitmaps: &DecodedCache,
    decoding: &mut HashMap<Arc<str>, (u32, u32)>,
    budget: usize,
) -> Vec<(Arc<str>, u32, u32)> {
    let bytes = |w: u32, h: u32| w as u64 * h as u64 * 4;
    let enough = |key: &str, w: u32, h: u32| bitmaps.size_of(key).is_some_and(|(bw, bh)| bw >= w && bh >= h);
    let mut used: u64 = 0;
    let mut todo = Vec::new();
    for (key, w, h) in wanted {
        if let Some((bw, bh)) = bitmaps.size_of(&key).filter(|_| enough(&key, w, h)) {
            used += bytes(bw, bh);
        } else if decoding.get(&key) == Some(&(w, h)) {
            used += bytes(w, h);
        } else {
            todo.push((key, w, h));
        }
    }
    let mut out = Vec::new();
    for (key, w, h) in todo {
        used += bytes(w, h);
        if used > budget as u64 {
            break;
        }
        decoding.insert(key.clone(), (w, h));
        out.push((key, w, h));
    }
    out
}

/// The decodes to ask for (see [`decodes_wanted`]), those of the `visible` images first: what else is `near` must not take
/// their room.
fn decodes_near(
    visible: Vec<(Arc<str>, u32, u32)>,
    near: Vec<(Arc<str>, u32, u32)>,
    bitmaps: &DecodedCache,
    decoding: &mut HashMap<Arc<str>, (u32, u32)>,
    budget: usize,
) -> Vec<(Arc<str>, u32, u32)> {
    let mut out = decodes_wanted(visible, bitmaps, decoding, budget);
    out.extend(decodes_wanted(near, bitmaps, decoding, budget));
    out
}

impl App {
    fn new(start: Instant, proxy: EventLoopProxy<UserEvent>) -> App {
        // Runs on a worker thread under the service lock: only hands the event to the event loop (never blocks,
        // never calls the service). The mutex makes the proxy `Sync` on every platform.
        let to_window = Mutex::new(proxy.clone());
        let inbox: Arc<Mutex<Vec<ImageEvent>>> = Arc::default();
        let waiting = inbox.clone();
        let notify = move |event: ImageEvent| {
            waiting.lock().unwrap_or_else(|e| e.into_inner()).push(event);
            let proxy = to_window.lock().unwrap_or_else(|e| e.into_inner());
            // A closed event loop wants no images any more.
            let _ = proxy.send_event(UserEvent::ImageReady);
        };
        let to_window = Mutex::new(proxy.clone());
        nexus_js::wake_for_engine_tasks(move || {
            let _ = to_window.lock().unwrap_or_else(|e| e.into_inner()).send_event(UserEvent::Engine);
        });
        let mut fonts = Fonts::system();
        look::add_fonts(&mut fonts);
        let forced = std::env::var_os("NEXUS_THEME").is_some();
        let dark = look_file().filter(|_| !forced).and_then(|f| chosen_look(&std::fs::read_to_string(f).ok()?));
        let design = design_file().and_then(|f| std::fs::read_to_string(f).ok()).map_or(Design::Classic, |t| Design::named(&t));
        let text = |file: Option<std::path::PathBuf>| file.and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let ads = Arc::new(Blocker::new(nexus_block::Choice::read(&text(ads_file()))));
        let bookmarks = Bookmarks::open(data_dir().map(|d| d.join("bookmarks.json")));
        let client = Client::new();
        let page_client = Arc::new(Mutex::new(client.for_browser()));
        set_up_client(&client, &page_client, &ads);
        App {
            start,
            fonts,
            glyphs: GlyphCache::new(DEFAULT_GLYPH_BUDGET),
            client,
            ads,
            page_client,
            search: Search::named(&text(search_file())).unwrap_or_default(),
            sites: Sites::open(data_dir().map(|d| d.join("sites")), bookmarks.list().iter().map(|b| b.url.as_str())),
            bookmarks,
            shelf_on: text(shelf_file()).trim() != "hide",
            shelf: None,
            popup: None,
            notice: String::new(),
            editing: None,
            proxy,
            session: Session::new(),
            tabs: vec![Tab::new(0)],
            active: 0,
            closed: Vec::new(),
            tab_count: 1,
            images: ImageService::new(Box::new(notify)),
            inbox,
            bitmaps: DecodedCache::new(DECODED_BUDGET),
            pending: Update::None,
            decoding: HashMap::new(),
            last_load: None,
            shown: None,
            device: Device::DESKTOP,
            field: TextField::new(),
            focused: false,
            bar: Bar::new(design),
            bar_list: None,
            bar_frame: None,
            icons: look::Icons::default(),
            bar_hover: (BarPart::None, start),
            bar_pressed: false,
            bar_down: false,
            tip: false,
            bar_moved: start,
            bar_due: None,
            dark,
            gfx: None,
            modifiers: ModifiersState::empty(),
            cursor: (0.0, 0.0),
            pressed: false,
            held: None,
            clicks: None,
            mouse_due: None,
            mouse_moved: false,
            mouse_told: None,
            fullscreen: false,
            fullscreen_news: false,
            icon: CursorIcon::Default,
            first_frame_ms: None,
            frame_ms: 0.0,
            last_glide: None,
            last_flush: None,
            timers_ran: None,
            script_dirty: false,
            rest_due: None,
            landed: Landed::default(),
            scroll_wish: None,
            script_navs: Vec::new(),
            last_redraw: None,
            beat: nexus_sys::screen_beat().map(Arc::new),
            redraw_due: None,
            redraw_asked: std::cell::Cell::new(false),
            canvas_due: None,
            media_due: None,
            cinema: None,
            rider: None,
            look: None,
            wheel_to: Default::default(),
            still: 0,
            painting_fonts: None,
            placed: None,
            copied: None,
            bar_copied: None,
            menu: None,
            word: None,
            update: update::State::new(),
            drive: drive::Drive::from_env(start),
        }
    }

    /// Shows the start page with the focus in the field and its address, if it has one, selected: typing replaces it.
    fn open_home(&mut self) {
        self.open(self.search.home());
        self.field.select_all();
        self.focused = true;
    }

    /// Opens the command-line argument; without one the start page.
    fn start_session(&mut self) {
        // The first page counts from the process start, as in the baselines before M5.
        let process_start = self.start;
        let opened = std::env::args().nth(1).is_some_and(|arg| self.open(&command_line_input(&arg)));
        if !opened {
            self.open_home();
        }
        self.start = process_start;
    }

    /// What the tab strip shows of each tab.
    fn tab_labels(&self) -> Vec<TabLabel> {
        (0..self.tabs.len())
            .map(|i| {
                let (title, address) = if i == self.active {
                    (self.shown.as_ref().and_then(|s| page_title(&s.page)), self.session.bar_text())
                } else {
                    (Some(self.tabs[i].title.clone()).filter(|t| !t.is_empty()), self.tabs[i].session.bar_text())
                };
                TabLabel { title: title.unwrap_or_else(|| tab_fallback(&address)), active: i == self.active, sign: self.tabs[i].id }
            })
            .collect()
    }

    /// Puts the active tab to the background: remembers its title and scroll position and drops its page (and
    /// scripts), which frees the memory.
    fn park_active(&mut self) {
        self.land_ride();
        let title = self.shown.as_ref().and_then(|s| page_title(&s.page)).unwrap_or_default();
        self.tabs[self.active].title = title;
        let scroll = self.scroll_y();
        self.session.suspend(scroll);
        self.shown = None;
        self.popup = None;
        frames::begin(None);
        // The players of the parked page stop with it (the thread keeps no host of a page that is gone).
        nexus_engine::release_media_host();
        self.pending = Update::None;
        self.script_dirty = false;
        self.scroll_wish = None;
        self.decoding.clear();
        self.last_load = None;
        self.images.start_page(0, ImageSource::default());
        let parked = std::mem::take(&mut self.session);
        self.tabs[self.active].session = parked;
    }

    /// Makes tab `i` the active one: its page is loaded again from the history entry it was left at.
    fn switch_tab(&mut self, i: usize) {
        if i >= self.tabs.len() || i == self.active {
            return;
        }
        self.park_active();
        self.active = i;
        self.session = std::mem::take(&mut self.tabs[i].session);
        let actions = self.session.resume();
        self.run(actions);
        self.focused = self.session.bar_text().is_empty();
        self.field.set(&self.session.bar_text());
        if self.focused {
            self.field.select_all();
        }
        self.refresh_title();
        self.update_cursor();
        self.request_redraw();
    }

    /// An empty tab with a number of its own.
    fn fresh_tab(&mut self) -> Tab {
        self.tab_count += 1;
        Tab::new(self.tab_count - 1)
    }

    /// Whether a tab with the address `text` shows nothing but the start page.
    fn is_home(&self, text: &str) -> bool {
        text.is_empty() || Search::ALL.iter().any(|s| text == s.home())
    }

    /// Keeps a closed tab, so that Ctrl+Shift+T can bring it back; one that showed only the start page is not worth it.
    fn keep_closed(&mut self, tab: Tab) {
        if self.is_home(&tab.session.bar_text()) {
            return;
        }
        if self.closed.len() == CLOSED_TABS {
            self.closed.remove(0);
        }
        self.closed.push(tab);
    }

    /// Opens the tab closed last again, after the active one.
    fn reopen_tab(&mut self) {
        let Some(tab) = self.closed.pop() else { return };
        self.tabs.insert(self.active + 1, tab);
        self.switch_tab(self.active + 1);
    }

    /// Opens an empty tab after the active one and puts the focus into the address field.
    fn new_tab(&mut self) {
        self.park_active();
        let tab = self.fresh_tab();
        self.tabs.insert(self.active + 1, tab);
        self.active += 1;
        self.session = Session::new();
        self.open_home();
        self.refresh_title();
        self.request_redraw();
    }

    /// Closes tab `i`; the last tab left is replaced by a new one.
    fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            self.park_active();
            let tab = self.fresh_tab();
            let old = std::mem::replace(&mut self.tabs[0], tab);
            self.keep_closed(old);
            self.session = Session::new();
            self.open_home();
        } else if i == self.active {
            self.park_active();
            let old = self.tabs.remove(i);
            self.keep_closed(old);
            self.active = i.min(self.tabs.len() - 1);
            self.session = std::mem::take(&mut self.tabs[self.active].session);
            let actions = self.session.resume();
            self.run(actions);
            self.focused = self.session.bar_text().is_empty();
            self.field.set(&self.session.bar_text());
        } else {
            let old = self.tabs.remove(i);
            self.keep_closed(old);
            if i < self.active {
                self.active -= 1;
            }
        }
        self.refresh_title();
        self.update_cursor();
        self.request_redraw();
    }

    /// Ctrl+T, Ctrl+Shift+T, Ctrl+W, Ctrl+Tab, Ctrl+Shift+Tab, Ctrl+1…9, for the look Ctrl+Shift+D, for a bookmark Ctrl+D and for the
    /// bar with them Ctrl+Shift+B;
    /// true if the key was one of them.
    fn tab_key(&mut self, key: &Key) -> bool {
        if !self.modifiers.control_key() || self.modifiers.alt_key() {
            return false;
        }
        let n = self.tabs.len();
        match key {
            Key::Named(NamedKey::Tab) => {
                let next = if self.modifiers.shift_key() { (self.active + n - 1) % n } else { (self.active + 1) % n };
                self.switch_tab(next);
            }
            Key::Character(c) => match c.as_str() {
                "t" | "T" if self.modifiers.shift_key() => self.reopen_tab(),
                "t" | "T" => self.new_tab(),
                "d" | "D" if self.modifiers.shift_key() => self.toggle_dark(),
                "d" | "D" => self.toggle_bookmark(),
                "b" | "B" if self.modifiers.shift_key() => self.show_shelf(!self.shelf_on),
                "w" | "W" => self.close_tab(self.active),
                d if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() && d != "0" => {
                    // Ctrl+9 is the last tab, as in Chrome.
                    let k = (d.as_bytes()[0] - b'1') as usize;
                    self.switch_tab(if k == 8 { n - 1 } else { k.min(n - 1) });
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// Opens typed input in the session; false for empty input.
    fn open(&mut self, input: &str) -> bool {
        let Some((target, fragment)) = interpret_input(input, self.search) else { return false };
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
                    let href = self.session.bar_text();
                    self.with_js(|js, doc| js.fragment(doc, &href));
                    self.after_script();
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
        let own = match &target {
            Target::Url(url) => self.own_page(url).map(|html| (html, url.clone())),
            _ => None,
        };
        let spawned = std::thread::Builder::new().name("load".into()).spawn(move || {
            let result = guarded(&target, || match &own {
                Some((html, url)) => Ok(load_own(html, url, &device)),
                None => load_target(&target, &device, &client),
            });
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
        // The first picture of the page brings the bar along: until then its scripts are not interrupted for it.
        self.bar_due = None;
        let (mut page, error, source) = match result {
            Ok(l) => (l.page, None, l.images),
            Err(e) => {
                let message = format!("{}: {}", e.url, e.message);
                (error_page(&e, &self.device), Some(message), ImageSource::default())
            }
        };
        let source = ImageSource { packed: Some(self.images.packed()), ..source };
        let client = source.client.clone().unwrap_or_else(|| self.client.for_browser());
        *self.page_client.lock().unwrap_or_else(|e| e.into_inner()) = client.clone();
        // The media of the page come from where its images come from; scripts reach the players from now on.
        page.set_media_source(source.clone());
        page.media_install();
        frames::begin(Some(&page));
        page.fragment = self.session.fragment().map(str::to_owned);
        let mut js = page.start_scripts(&mut self.fonts);
        page.media_install();
        page.media_scan(true);
        // Styled for the viewport when the load started: a new width restyles, lays out and paints.
        if !page.resize(&self.device, &mut self.fonts) {
            page.layout(&mut self.fonts);
            page.paint(&self.fonts);
        }
        if let Some(j) = &mut js {
            j.set_layout(page.node_rects(), (self.device.width as f32, self.device.height as f32));
            if j.wants_styles() {
                j.set_styles(page.style_snapshot());
            }
        }
        let net_ms = (net && error.is_none()).then_some(page.timings.net_ms);
        let mut scroll = Scroll::new();
        scroll.set_extent(page.content_height(), self.device.height);
        self.land_ride();
        let frame = self.shown.take().and_then(|s| s.frame);
        self.first_frame_ms = None;
        // From here on only results for this page count; work for the old one is dropped.
        self.images.start_page(generation, source);
        self.pending = Update::None;
        self.script_dirty = false;
        self.decoding.clear();
        // Scripts that wait for the first picture may still change it: see `finish_scripts`.
        let refresh = refresh_due(&page, error.is_some(), Instant::now()).filter(|_| !page.scripts_left());
        self.shown = Some(Box::new(Shown { generation, name, error, net_ms, page, js, client, scroll, frame, ride: None, refresh }));
        // The screen was given to the page before; a button that is still down was pressed there.
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        self.held = None;
        self.mouse_due = Some(Instant::now() + MOUSE_LOOK);
        self.pump_net();
        self.frame_work();
        // Scroll and anchor first: the images due depend on the position.
        let left = self.shown.as_ref().is_some_and(|s| s.page.scripts_left());
        self.rest_due = left.then(|| Instant::now() + REST_WAIT);
        if left {
            // The rest of the page may still move the place, or bring it: see `finish_scripts`.
            self.land(&actions);
            self.landed = Landed { y: self.scroll_y(), at: Some(Instant::now()), actions };
            self.request_redraw();
        } else {
            self.run(actions);
        }
        self.request_images();
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.refresh_title();
        self.update_cursor();
        self.want_picture();
        self.show_edited();
        self.script_navigation();
    }

    /// Scrolls to where `actions` say, as far as that is there already.
    fn land(&mut self, actions: &[Action]) {
        for action in actions {
            let y = match action {
                Action::ScrollTo(y) => Some(*y),
                Action::ScrollToAnchor(fragment) => self.shown.as_ref().and_then(|s| s.page.anchor_top(fragment)),
                Action::Load { .. } => None,
            };
            if let Some(y) = y {
                self.scroll_with(|s| s.to(y));
            }
        }
    }

    /// Runs the scripts of the page that waited for its first picture (`defer`, modules, `async`).
    fn finish_scripts(&mut self) {
        self.rest_due = None;
        let Some(s) = self.shown.as_mut().filter(|s| s.page.scripts_left()) else { return };
        let Some(js) = &mut s.js else { return };
        busy(Some("the scripts of a page"));
        let landed = std::mem::take(&mut self.landed);
        s.page.media_install();
        let fonts = &mut self.fonts;
        let all_fonts: *mut Fonts = &raw mut *fonts;
        frames::with_fonts(all_fonts, || s.page.finish_scripts(js, fonts));
        s.page.media_install();
        s.page.media_scan(true);
        if let Some(at) = landed.at {
            s.refresh = refresh_due(&s.page, s.error.is_some(), at);
        }
        self.script_dirty = true;
        self.after_script();
        // Neither the user nor a script went elsewhere meanwhile: the place may be there only now.
        let stayed = self.scroll_y() == landed.y && !self.shown.as_ref().is_some_and(|s| s.scroll.gliding()) && self.scroll_wish.is_none() && !self.session.loading();
        self.flush_script();
        if stayed {
            self.land(&landed.actions);
        }
        self.request_images();
        self.request_redraw();
    }

    /// Asks the image service for the images of the shown page that are due at its scroll position and not asked
    /// for yet (after a load, a scroll, a resize and a new layout).
    fn request_images(&mut self) {
        if let Some(s) = &mut self.shown {
            let mut requests = s.page.image_requests(s.scroll.y());
            requests.extend(frames::image_requests());
            self.images.request(s.generation, requests);
        }
    }

    /// Before a frame: applies the bundled update of the headers that arrived, asks for images due now and for the
    /// decodes the display list needs at the current scale.
    fn image_work(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let relayout = self.pending == Update::Relayout;
        apply_pending(s, &mut self.pending, self.device, &mut self.fonts);
        self.request_images();
        // An `<img>` may have got a picture that arrived long ago.
        if self.shown.as_mut().is_some_and(|s| tell_loaded_images(s, &mut self.fonts)) {
            self.after_script();
        }
        if let Some(s) = &mut self.shown {
            frames::tell_loaded_images(&mut s.page, &mut self.fonts);
        }
        let Some(s) = &self.shown else { return };
        // Only the images near the view (the lazy range): all of a long page might not fit the cache.
        let (top, view, scale) = (s.scroll.y(), self.device.height, self.device.scale);
        let visible = s.page.wanted_sizes_in(scale, top, top + view);
        let (from, to) = nexus_engine::near(top, view);
        let mut wanted = s.page.wanted_sizes_in(scale, from, to);
        wanted.extend(frames::wanted_sizes(scale));
        for (key, width, height) in decodes_near(visible, wanted, &self.bitmaps, &mut self.decoding, DECODED_BUDGET) {
            self.images.decode(s.generation, key, width, height);
        }
        if relayout {
            // The page moved under the mouse.
            self.update_cursor();
        }
    }

    /// A result of the image service; results for another page than the one shown are dropped.
    /// Sends the requests the scripts of the shown page made, each on a thread of its own.
    fn pump_net(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let Some(js) = &mut s.js else { return };
        // `NEXUS_JS_CONSOLE=1`: what the scripts write to the console (errors included) goes to stderr.
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            for line in js.take_console() {
                eprintln!("js: {line}");
            }
        }
        for r in js.take_requests() {
            let Ok(url) = Url::parse(&r.url) else { continue };
            if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
                eprintln!("net: #{} {} {}", r.id, r.method, url);
            }
            let (client, proxy, generation, id) = (s.client.clone(), self.proxy.clone(), s.generation, r.id);
            let body = r.body_bytes();
            let req = nexus_net::ScriptRequest { method: r.method, url, headers: r.headers, body };
            let _ = std::thread::Builder::new().name("script-net".into()).spawn(move || {
                let result = client
                    .send(&req)
                    .map(|a| nexus_engine::NetReply { status: a.status, url: a.url.to_string(), headers: a.headers, body: a.body })
                    .map_err(|_| ());
                let _ = proxy.send_event(UserEvent::Net { generation, id, result });
            });
        }
    }

    /// An answer to a script request: handed to the script of the page that asked, if it is still shown.
    fn net_event(&mut self, generation: u64, id: u32, result: Result<nexus_engine::NetReply, ()>) {
        let Some(s) = &mut self.shown else { return };
        if s.generation != generation {
            return;
        }
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            match &result {
                Ok(r) => eprintln!("net: #{id} -> {} ({} bytes)", r.status, r.body.len()),
                Err(()) => eprintln!("net: #{id} -> failed"),
            }
        }
        self.with_js(|js, doc| js.net_done(doc, id, result));
        self.after_script();
    }

    /// Applies the results of the image service that wait; true if the picture must be drawn again.
    fn take_images(&mut self) -> bool {
        let events = std::mem::take(&mut *self.inbox.lock().unwrap_or_else(|e| e.into_inner()));
        let mut redraw = false;
        for event in events {
            redraw |= self.image_event(event);
        }
        redraw
    }

    fn image_event(&mut self, event: ImageEvent) -> bool {
        let Some(s) = &mut self.shown else { return false };
        let (ImageEvent::Probed { generation, key, .. } | ImageEvent::Decoded { generation, key, .. }) = &event;
        let answered = (*generation == s.generation).then(|| key.clone());
        // The scripts hear of a picture when the window is drawn.
        let awaited = answered.as_ref().is_some_and(|key| s.page.image_awaited(key) || frames::image_awaited(key));
        if let Some(placed) = &mut self.placed {
            placed.old = true;
        }
        let redraw = apply_image_event(s, s.generation, event, &mut self.bitmaps, &mut self.pending) || awaited;
        if let Some(key) = answered {
            // A bitmap or a broken report ends a decode on its way.
            self.decoding.remove(&key);
        }
        if self.shown.as_mut().is_some_and(|s| tell_loaded_images(s, &mut self.fonts)) {
            self.after_script();
        }
        if redraw {
            self.request_redraw();
        }
        redraw
    }

    fn title(&self) -> String {
        let ram = nexus_sys::working_set_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
        let Some(s) = &self.shown else { return format!("Lazuli — RAM {ram:.1} MB") };
        if let Some(e) = &s.error {
            return format!("Lazuli — Fehler: {e}");
        }
        let first = self.first_frame_ms.map_or(String::from("…"), |ms| format!("{ms:.0} ms"));
        let net = s.net_ms.map_or(String::new(), |ms| format!(" — Netz {ms:.0} ms"));
        // `NEXUS_MEM=1`: where the memory goes (decoded bitmaps, nodes, boxes, display list items).
        let mem = if std::env::var_os("NEXUS_MEM").is_some() {
            let p = &s.page;
            let nodes = p.doc.descendants(p.doc.root()).count();
            let boxes = p.boxes.as_ref().map_or(0, |b| b.boxes.len());
            let items = p.display.as_ref().map_or(0, |d| d.items.len());
            format!(
                " — Bitmaps {:.1} MB — Knoten {nodes} — Boxen {boxes} — Items {items} — Skript {}",
                self.bitmaps.bytes() as f64 / (1024.0 * 1024.0),
                if s.js.is_some() { "ja" } else { "nein" }
            )
        } else {
            let engine = match &s.js {
                Some(Js::Vm(j)) => if j.engine_name() == "V8" { "Skript: V8" } else { "Skript: Nexus-VM" },
                Some(Js::Boa(_)) => "Skript: Boa",
                None => "Skript: aus",
            };
            format!(" — {engine}")
        };
        format!("Lazuli — {} — RAM {ram:.1} MB — Bild {:.1} ms — erstes Bild {first}{net}{mem}", s.name, self.frame_ms)
    }

    fn refresh_title(&self) {
        if let Some(gfx) = &self.gfx {
            gfx.window.set_title(&self.title());
        }
    }

    fn request_redraw(&self) {
        if let Some(gfx) = &self.gfx {
            self.redraw_asked.set(true);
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
        let wanted = Device { dark: self.dark.unwrap_or_else(|| prefers_dark(gfx.window.theme())), ..self.device };
        // Without the bar its height belongs to the page too.
        let height = if self.fullscreen { size.height.saturating_add(bar_px(self.bar_css(), scale)) } else { size.height };
        let device = new_viewport(self.bar_css(), wanted, size.width, height, scale).unwrap_or(wanted);
        if device == self.device {
            return;
        }
        self.device = device;
        if let Some(s) = &mut self.shown {
            let relaid = s.page.resize(&self.device, &mut self.fonts);
            if relaid && let Some(frame) = &mut s.frame {
                frame.invalidate();
            }
            s.scroll.set_extent(s.page.content_height(), self.device.height);
            if relaid && let Some(j) = &mut s.js {
                j.set_layout(s.page.node_rects(), (self.device.width as f32, self.device.height as f32));
                self.with_js(|js, doc| js.dispatch(doc, None, "resize", false, "Event", &[]));
                self.after_script();
            }
        }
    }

    /// The moon or the sun: the window and its pages turn dark or light, and stay so the next time. Back at what the system
    /// says they follow the system again.
    fn toggle_dark(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let dark = !self.device.dark;
        self.choose_look((dark != prefers_dark(gfx.window.theme())).then_some(dark));
    }

    /// Dark or light from now on; `None`: as the system.
    fn choose_look(&mut self, dark: Option<bool>) {
        self.dark = dark;
        remember(look_file(), self.dark.map(|d| if d { "dark" } else { "light" }));
        self.show_theme();
        self.sync_size();
        self.request_redraw();
    }

    /// The row of the menu: the window gets the other design at once, and has it the next time too.
    fn switch_design(&mut self) {
        self.bar = Bar::new(self.bar.design.other());
        let design = self.bar.design;
        remember(design_file(), (design != Design::default()).then_some(design.name()));
        (self.bar_list, self.bar_frame, self.copied, self.menu, self.popup) = (None, None, None, None, None);
        self.bar_copied = None;
        self.show_caption(self.fullscreen, true);
        self.show_theme();
        self.sync_size();
        self.update_cursor();
        self.request_redraw();
    }

    /// The title bar of the window goes with the choice.
    fn show_theme(&self) {
        if let Some(gfx) = &self.gfx {
            gfx.window.set_theme(self.dark.map(|d| if d { Theme::Dark } else { Theme::Light }));
        }
    }

    /// The part of the bar under the mouse.
    fn bar_part(&self) -> BarPart {
        let Some((x, y, width)) = self.mouse_in_window() else { return BarPart::None };
        let scale = self.gfx.as_ref().map_or(1.0, |g| sane_scale(g.window.scale_factor()));
        if !self.in_bar(scale) || y < 0.0 {
            return BarPart::None;
        }
        let design = self.bar.design;
        if y >= design.bar_height() {
            let part = self.shelf.as_ref().and_then(|(_, s)| s.hit(x, y - design.bar_height()));
            return part.map_or(BarPart::None, BarPart::Shelf);
        }
        if self.star().is_some() && design.star(width).is_some_and(|r| look::holds(&r, x, y)) {
            return BarPart::Star;
        }
        design.hit(x, y, width, self.tabs.len(), self.active)
    }

    /// The star in the field, and whether the page is remembered; none while someone types there, and beside a page that
    /// is not of the web.
    fn star(&self) -> Option<bool> {
        let (_, url) = self.page_here().filter(|_| !self.focused)?;
        Some(self.bookmarks.holds(url.as_str()))
    }

    /// Lays out the bookmarks bar for a window of `width` CSS px, unless it is.
    fn fit_shelf(&mut self, width: f32) {
        let wanted = (self.bookmarks.version(), width, self.bar.design);
        if self.shelf.as_ref().is_none_or(|(have, _)| *have != wanted) {
            let entries = bookmarks::inside(self.bookmarks.list(), "");
            self.shelf = Some((wanted, Shelf::new(entries, width, self.bar.design, &mut self.fonts)));
        }
    }

    /// Notes which part of the bar is under the mouse: it shows that, and after a moment its tip.
    fn track_bar(&mut self) {
        let part = match &self.popup {
            Some((_, from)) => *from,
            None if self.menu.is_some() => BarPart::None,
            None => self.bar_part(),
        };
        if part == self.bar_hover.0 {
            return;
        }
        self.bar_hover = (part, Instant::now());
        self.bar_pressed = false;
        self.bar_due = Some(Instant::now());
        self.hide_tip();
    }

    fn hide_tip(&mut self) {
        if std::mem::take(&mut self.tip) {
            self.request_redraw();
        }
    }

    /// When the tip of the part under the mouse is to appear, if it has one and does not show yet.
    fn tip_due(&self) -> Option<Instant> {
        let (part, since) = self.bar_hover;
        let has = self.bar.design.has_tip(part) || matches!(part, BarPart::Shelf(shelf::Part::Entry(_)));
        let wanted = !self.tip && !self.bar_pressed && self.menu.is_none() && self.popup.is_none() && has;
        wanted.then(|| since + TIP_AFTER)
    }

    /// Paints the bar for a window `w` px wide into its frame; the rows that changed, 0 if none. `None`: there is no bar.
    fn paint_bar(&mut self, w: u32, bar_h: u32, scale: f32) -> Option<nexus_paint::FrameStats> {
        self.bar_due = None;
        if bar_h == 0 {
            return None;
        }
        let labels = self.tab_labels();
        let now = Instant::now();
        let view = BarView {
            dark: self.device.dark,
            field: &self.field,
            focused: self.focused,
            can_back: self.session.can_back(),
            can_forward: self.session.can_forward(),
            loading: self.session.loading(),
            tabs: &labels,
            hover: self.bar_hover.0,
            down: self.bar_down,
            maximized: self.gfx.as_ref().is_some_and(|g| g.window.is_maximized()),
            time: now.duration_since(self.start).as_secs_f64(),
            star: self.star(),
        };
        if self.bar.step(&view, now.duration_since(self.bar_moved).as_secs_f32()) {
            self.bar_due = Some(now + BAR_EVERY);
        }
        self.bar_moved = now;
        self.tell_caption(w, bar_h, scale);
        let width = css_px(w as f64, scale);
        let mut list = self.bar.build(&view, width, &mut self.fonts);
        if self.bar_css() > self.bar.design.bar_height() {
            self.fit_shelf(width);
            let lit = match self.bar_hover.0 {
                BarPart::Shelf(part) => Some(part),
                _ => None,
            };
            let top = list.extent.height;
            list.extent.height += shelf::HEIGHT;
            if let Some((_, shelf)) = &self.shelf {
                let picture = |url: &str| self.sites.name(url);
                shelf.paint(&mut list, top, lit, shelf::Paint { design: self.bar.design, dark: self.device.dark, picture: &picture }, &mut self.fonts);
            }
        }
        self.icons.fit(scale);
        self.sites.fit(&list, scale);
        if !fit(&mut self.bar_frame, w, bar_h, scale) {
            return None;
        }
        match &self.bar_list {
            Some(old) if same_list(old, &list) => {}
            old => {
                // Only the rows that changed are painted: a ball that jumps is in those of the tabs.
                if let (Some(old), Some(frame)) = (old, &mut self.bar_frame) {
                    frame.list_changed(&list, old);
                }
                self.bar_list = Some(list);
            }
        }
        Some(self.bar_frame.as_mut()?.render_with(self.bar_list.as_ref()?, 0.0, &self.fonts, &mut self.glyphs, &Pictures(&self.icons, &self.sites)))
    }

    /// Tells the system which places of the bar are a title bar: those with nothing to click. While the menu is open there
    /// are none, for a click beside it closes it.
    #[cfg_attr(not(windows), allow(unused_variables))]
    fn tell_caption(&self, w: u32, bar_h: u32, scale: f32) {
        #[cfg(windows)]
        if let Some(caption) = self.gfx.as_ref().and_then(|g| g.caption.as_ref())
            && self.bar.design.own_caption()
        {
            let px = |v: f32| (v * scale).round() as i32;
            let part = |r: nexus_layout::Rect| [px(r.x), px(r.y), px(r.x + r.width), px(r.y + r.height)];
            let bar = match self.menu.is_some() || self.popup.is_some() {
                true => nexus_sys::caption::Bar::default(),
                false => nexus_sys::caption::Bar {
                    // The bookmarks bar below is none.
                    height: (bar_h as i32).min(px(self.bar.design.bar_height())),
                    parts: bar::parts(css_px(w as f64, scale), self.tabs.len(), self.active).into_iter().map(part).collect(),
                },
            };
            caption.set_bar(bar);
        }
    }

    /// Takes the title bar of the system away where the bar is one, and not from a page that has the whole screen.
    #[cfg_attr(not(windows), allow(unused_variables))]
    fn show_caption(&self, fullscreen: bool, now: bool) {
        #[cfg(windows)]
        if let Some(caption) = self.gfx.as_ref().and_then(|g| g.caption.as_ref()) {
            caption.set(self.bar.design.own_caption() && !fullscreen, now);
        }
    }

    /// Puts the bar as last painted into the top rows `out` of a window `w` px wide, and while a page loads the line that
    /// grows along its lower edge.
    fn copy_bar(frame: &Frame, out: &mut [u32], w: u32, scale: f32, loading: Option<f64>) {
        frame.copy_xrgb(out);
        if let Some(time) = loading {
            let (rows, columns) = ((bar::LOAD_LINE * scale).round() as usize, (w as f32 * bar::load_share(time)) as usize);
            for row in out.rchunks_exact_mut(w as usize).take(rows) {
                row[..columns].fill(LINE_COLOR);
            }
        }
    }

    /// How long the active tab has been loading; `None` if it does not, and in the classic design, whose line is still.
    fn loading_for(&self) -> Option<f64> {
        (self.bar.design == Design::Lazuli && self.session.loading()).then(|| self.start.elapsed().as_secs_f64())
    }

    /// Draws only the bar, whose buttons move: the page below it stays in the window as it is, and its scripts are not
    /// kept waiting. Where the window does not hold the last picture any more, all of it is drawn.
    fn redraw_bar(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let (size, scale) = (gfx.window.inner_size(), sane_scale(gfx.window.scale_factor()));
        let bar_h = self.bar_height(scale).min(size.height);
        if self.copied.is_none_or(|(_, w, h)| (w, h) != (size.width, size.height)) {
            self.bar_due = None;
            return self.request_redraw();
        }
        let Some(stats) = self.paint_bar(size.width, bar_h, scale) else { return };
        let loading = self.loading_for();
        let (Some(gfx), Some(frame)) = (&mut self.gfx, &self.bar_frame) else { return };
        if stats.rows == 0 && loading.is_none() {
            return;
        }
        let Ok(mut buf) = gfx.surface.buffer_mut() else { return };
        if buf.age() != 1 {
            drop(buf);
            self.redraw_asked.set(true);
            return gfx.window.request_redraw();
        }
        App::copy_bar(frame, &mut buf[..(size.width * bar_h) as usize], size.width, scale, loading);
        if let Some(rows) = window_rows(size.width, 0, bar_h) {
            let _ = buf.present_with_damage(&[rows]);
        }
    }

    /// Draws the bar into the top rows and the page below it. The bar is rastered again only when its display list
    /// changes.
    fn redraw(&mut self) {
        busy(Some("drawing"));
        let started = Instant::now();
        self.redraw_due = None;
        self.redraw_asked.set(false);
        let beats = self.beat.as_ref().map_or(0, |b| b.count());
        self.redraw_frame();
        nexus_engine::perf(started, format_args!("frame (all of it)"));
        self.last_redraw = Some((Instant::now(), started.elapsed()));
        if self.rest_due.is_some() {
            self.finish_scripts();
        }
        // One picture of a glide per picture of the monitor, each at the place that belongs to its time: more would
        // never be seen, and at uneven distances the page stutters.
        if let (true, Some(beat)) = (self.gliding(), &self.beat) {
            let t = Instant::now();
            beat.after(beats);
            nexus_engine::perf(t, format_args!("wait for the screen"));
        }
    }

    fn redraw_frame(&mut self) {
        self.sync_size();
        if std::mem::take(&mut self.fullscreen_news) {
            let on = self.fullscreen;
            self.with_js(|js, doc| js.fullscreen_is(doc, on));
            self.after_script();
        }
        self.glide();
        self.animate();
        self.media_work();
        // The frames of a glide follow each other, so what waits here is not forgotten.
        let gap = match self.gliding() {
            true if self.glides_here() => Some(GLIDE_UPDATE_GAP),
            true => Some(RIDE_UPDATE_GAP),
            false => None,
        };
        if update_now(gap, self.last_flush, Instant::now()) {
            self.flush_script();
        }
        self.canvas_work();
        self.image_work();
        // The frames are part of the picture of the page.
        if let Some(s) = &mut self.shown
            && frames::draw(&mut s.page, &mut self.fonts)
        {
            repaint(s, &self.fonts);
            self.request_images();
        }
        let menu = self.menu.map(|hover| (self.menu_rows(), hover));
        let bar_css = self.bar_css();
        self.tip |= self.tip_due().is_some_and(|t| t <= Instant::now());
        let Some(gfx) = &self.gfx else { return };
        let (size, scale) = (gfx.window.inner_size(), sane_scale(gfx.window.scale_factor()));
        let bar_h = self.bar_height(scale).min(size.height);
        // What floats above the page is not in its list.
        let covered = menu.is_some() || self.popup.is_some() || self.tip || self.word.is_some();
        let video = self.place_video((size.width, size.height - bar_h), scale, covered);
        // The thread that moves the page and the one that shows the video do not know of each other.
        self.keep_riding((bar_h, size.width, size.height - bar_h), covered || video.is_some());
        if !covered && video.is_none() && self.still == 0 {
            self.paint_elsewhere((bar_h, size.width, size.height - bar_h), scale);
        }
        let t = Instant::now();
        // Waits for the font scan on the very first draw.
        let bar_stats = if size.width > 0 { self.paint_bar(size.width, bar_h, scale) } else { None };
        nexus_engine::perf(t, format_args!("window bar"));
        let loading = self.loading_for();
        let Some(gfx) = &mut self.gfx else { return };
        // Minimized windows report 0×0; softbuffer needs non-zero sizes.
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
            return;
        };
        if gfx.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buf) = gfx.surface.buffer_mut() else { return };
        let (w, h) = (w.get(), h.get());
        // Whether the buffer still holds what was put there the last time.
        let kept = buf.age() == 1;
        let copied = self.copied.take();
        let bar_copied = self.bar_copied.take();
        // The rows of the window that change, if not all of them.
        let mut damage = None;
        let empty = if self.device.dark { DARK_BACKGROUND } else { BACKGROUND };
        let (bar_buf, page_buf) = buf.split_at_mut(w as usize * bar_h as usize);
        let mut ms = 0.0;

        if let (Some(stats), Some(frame)) = (bar_stats, &self.bar_frame) {
            ms += stats.ms;
            // The window has it already, unless the bar changed.
            if stats.rows > 0 || loading.is_some() || !kept || bar_copied != Some((w, h)) {
                App::copy_bar(frame, bar_buf, w, scale, loading);
            }
            // The line of a loading page is not part of the bar.
            self.bar_copied = Some((w, h)).filter(|_| loading.is_none());
        } else {
            bar_buf.fill(empty);
        }

        let mut painted = false;
        if self.shown.as_ref().is_some_and(|s| s.ride.is_some()) {
            // The page is in other hands.
            damage = Some(window_rows(w, 0, bar_h).into_iter().collect());
            painted = true;
        }
        // While it is held no picture of the video goes into the window but through `buf`.
        let mut stage = None;
        if let Some(s) = self.shown.as_mut().filter(|s| s.ride.is_none())
            && fit(&mut s.frame, w, h - bar_h, scale)
            && let (Some(frame), Some(list)) = (&mut s.frame, &s.page.display)
        {
            let t = Instant::now();
            let holds = (s.generation, w, h);
            // Whether the window shows the picture before this one, and whether it was brought up to date by scrolling.
            let same = kept && copied == Some(holds);
            let (stats, scrolled) = match same {
                true => frame.render_scrolling(list, s.scroll.y(), &self.fonts, &mut self.glyphs, &self.bitmaps, page_buf),
                false => (frame.render_with(list, s.scroll.y(), &self.fonts, &mut self.glyphs, &self.bitmaps), false),
            };
            nexus_engine::perf(t, format_args!("draw page: full={} rows={} items={} overlays={}", stats.full, stats.rows, stats.items, list.overlays.len()));
            ms += stats.ms;
            let t = Instant::now();
            let mut changed = vec![(0, h - bar_h)];
            match frame.changed_rows().filter(|_| same) {
                Some(rows) => {
                    let mut rects = vec![window_rows(w, 0, bar_h)];
                    for &(first, end) in rows {
                        frame.copy_xrgb_rows(page_buf, first, end);
                        rects.push(window_rows(w, bar_h + first, bar_h + end));
                    }
                    changed = rows.to_vec();
                    damage = Some(rects.into_iter().flatten().collect::<Vec<_>>());
                }
                None if scrolled => {}
                None => frame.copy_xrgb(page_buf),
            }
            if let (Some(cinema), Some(place)) = (&self.cinema, &video) {
                stage.insert(cinema.stage()).set(place, bar_h, page_buf, w, &changed);
            }
            self.copied = Some(holds);
            nexus_engine::perf(t, format_args!("copy page to the window"));
            painted = true;
        }
        if !painted {
            page_buf.fill(empty);
        }
        let width = css_px(w as f64, scale);
        let shelf_tip = match (self.bar_hover.0, &self.shelf) {
            (BarPart::Shelf(part @ shelf::Part::Entry(i)), Some((_, s))) if self.tip => s.place(part).zip(s.entry(i)),
            _ => None,
        };
        let floating = match menu {
            Some((rows, hover)) if self.bar.design == Design::Classic => {
                let list = classic::menu::build(&rows, hover, self.device.dark, &mut self.fonts);
                let place = classic::menu::place(rows.len(), width);
                let px = |v: f32| (v * scale).round() as usize;
                let (part_w, c) = (px(place.width), list.canvas);
                let mut part = vec![u32::from_be_bytes([0, c.r, c.g, c.b]); part_w * px(place.height)];
                nexus_paint::paint_over(&mut part, part_w as u32, list.extent, &list, scale, &self.fonts, &mut self.glyphs, &self.icons);
                classic::menu::put(&mut buf, w as usize, &part, part_w, px(place.x), px(place.y));
                // The page below it is not in the buffer: the next frame fills it in again.
                (self.copied, self.bar_copied) = (None, None);
                damage = None;
                None
            }
            Some((rows, hover)) => Some(menu::build(&rows, hover, self.device.dark, width, &mut self.fonts)),
            None if let Some((popup, _)) = &self.popup => {
                let picture = |url: &str| self.sites.name(url);
                let built = popup.build(shelf::Paint { design: self.bar.design, dark: self.device.dark, picture: &picture }, &mut self.fonts);
                self.sites.fit(&built.0, scale);
                Some(built)
            }
            None if let Some((at, entry)) = shelf_tip => {
                let (title, site) = match entry {
                    Entry::Page(b) => (b.title.as_str(), Url::parse(&b.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default()),
                    Entry::Folder { name, .. } => (name.as_str(), String::new()),
                };
                let at = nexus_layout::Rect { y: at.y + self.bar.design.bar_height(), ..at };
                Some(menu::tip(title, &site, at, width, &mut self.fonts))
            }
            None if self.tip && !self.fullscreen => {
                design::tip(self.bar_hover.0, self.device.dark, self.session.loading(), width, self.tabs.len(), self.active, &mut self.fonts)
            }
            None if let Some((word, _)) = self.word => {
                let at = nexus_layout::Rect { x: width / 2.0, y: bar_css, width: 0.0, height: 0.0 };
                Some(menu::tip(word, "", at, width, &mut self.fonts))
            }
            None => None,
        };
        if let Some((list, region)) = floating {
            nexus_paint::paint_over(&mut buf, w, region, &list, scale, &self.fonts, &mut self.glyphs, &Pictures(&self.icons, &self.sites));
            // The page below it is not in the buffer: the next frame fills it in again.
            (self.copied, self.bar_copied) = (None, None);
            damage = None;
        }
        self.frame_ms = ms;
        let t = Instant::now();
        let _ = match &damage {
            Some(rects) => buf.present_with_damage(rects),
            None => buf.present(),
        };
        drop(stage);
        nexus_engine::perf(t, format_args!("present"));
        if self.shown.as_ref().is_some_and(|s| s.ride.as_ref().is_some_and(ride::Ride::moves) || s.scroll.gliding()) {
            self.redraw_asked.set(true);
            gfx.window.request_redraw();
        } else if let Some(s) = &self.shown
            && (s.page.animating() || frames::animating())
        {
            // The thread that paints shows one picture per picture of the monitor; there is no use for more lists.
            match &s.ride {
                Some(_) => self.redraw_due = Some(Instant::now() + ANIMATED_GAP),
                None => {
                    self.redraw_asked.set(true);
                    gfx.window.request_redraw();
                }
            }
        }
        if !covered && video.is_none() && self.still == 0 {
            self.start_ride(bar_h);
        }
        if painted && self.first_frame_ms.is_none() {
            self.first_frame_ms = Some(self.start.elapsed().as_secs_f64() * 1000.0);
            self.refresh_title();
        }
    }

    /// Before a frame: the page on a ride looks like it does here; it goes on only while it has its place (the first row,
    /// the width and the height of its `area`) for itself.
    fn keep_riding(&mut self, area: (u32, u32, u32), covered: bool) {
        let Some(s) = &mut self.shown else { return };
        let Some(ride) = &mut s.ride else { return };
        if covered || ride.area != area {
            return self.land_ride();
        }
        // Laid out, but not painted yet: the thread goes on with what it has.
        let Some(list) = &s.page.display else { return };
        let fonts = painting_fonts(&mut self.painting_fonts, &self.fonts);
        ride.show(list, &fonts, (s.page.content_height(), self.device.height));
    }

    /// Finds where the page area (`size` device px) shows the video that plays, if its pictures can be shown without
    /// painting the page (never while something is `covered` that is not on the page), and has [`cinema::Cinema`] show
    /// them, or takes them back.
    fn place_video(&mut self, size: (u32, u32), scale: f32, covered: bool) -> Option<Arc<VideoPlace>> {
        let cinema = self.cinema.as_ref()?;
        let s = self.shown.as_mut()?;
        let list = s.page.display.as_ref()?;
        let moving = s.page.media_moving().filter(|_| !covered);
        if moving.is_none() {
            // The changes of the page are counted from frame to frame.
            self.placed = None;
        }
        let place = moving.and_then(|key| {
            let of = (list.generation(), key.clone(), nexus_paint::device_scroll(s.scroll.y(), scale), size, scale);
            if self.placed.as_ref().is_none_or(|p| p.old || p.of != of) {
                let t = Instant::now();
                let last = self.placed.take().filter(|p| (&p.of.1, p.of.3, p.of.4) == (&key, size, scale)).and_then(|p| p.place);
                let before = s.frame.as_ref().and_then(|f| f.pending(list)).zip(last.as_deref()).map(|(changed, place)| Before {
                    place,
                    changed: changed.map(|(y0, y1)| {
                        let row = |y: i32| (y as i64 - of.2 as i64).clamp(0, size.1 as i64) as u32;
                        (row(y0), row(y1))
                    }),
                });
                let place = VideoPlace::find(list, &key, s.scroll.y(), size, scale, &self.fonts, &mut self.glyphs, &self.bitmaps, before).map(Arc::new);
                nexus_engine::perf(t, format_args!("place of the video: {:?}", place.as_ref().map(|p| p.summary())));
                self.placed = Some(Placed { of, place, old: false });
            }
            let place = self.placed.as_ref()?.place.clone()?;
            if cinema.key().as_ref() != Some(&key) {
                let bitmap = self.bitmaps.bitmap(&key)?.clone();
                cinema.open(key.clone(), s.page.media_view(&key)?, place.clone(), bitmap);
            }
            Some(place)
        });
        if place.is_none() && let Some((key, bitmap)) = cinema.close() {
            // The page shows the picture itself again.
            if let Some(frame) = &mut s.frame {
                frame.image_arrived(list, &key);
            }
            self.bitmaps.insert(key, bitmap);
            self.media_due = Some(Instant::now());
        }
        place
    }

    /// When the next of the things is due that [`ApplicationHandler::new_events`] looks after.
    fn next_due(&self) -> Option<Instant> {
        let lands = self.shown.as_ref().and_then(|s| s.ride.as_ref()?.until());
        let lands = lands.map(|t| t.max(Instant::now() + Duration::from_millis(1)));
        let mouse = self.mouse_due.filter(|_| !self.gliding());
        [self.next_timer(), self.engine_due(), self.redraw_due, self.canvas_due, self.rest_due, self.media_due, self.bar_due, mouse, lands].into_iter().flatten().min()
    }

    /// Whether the script engine may do what it has wanted to do since `due`: when the next timer and the next picture
    /// leave it room, or when it has waited long enough. What the page or the user waits for comes first.
    fn engine_may_run(&self, due: Instant) -> bool {
        let now = Instant::now();
        if due > now {
            return false;
        }
        let busy = self.redraw_asked.get() || [self.next_timer(), self.redraw_due].into_iter().flatten().any(|t| t < now + ENGINE_ROOM);
        !busy || now >= due + ENGINE_PATIENCE
    }

    /// When to look after the script engine again. What waits for a quiet moment gets it after something else woke the
    /// window, at the latest when its patience ends.
    fn engine_due(&self) -> Option<Instant> {
        let due = self.next_engine_task()?;
        Some(if due > Instant::now() { due } else { due + ENGINE_PATIENCE })
    }

    /// Has the window drawn when there is something new on a canvas, and comes back while another thread draws on one.
    fn look_at_canvases(&mut self) {
        let Some(s) = &self.shown else { return };
        let (changed, busy) = (s.page.canvas_changed() || frames::canvas_changed(), s.page.canvas_busy() || frames::canvas_busy());
        self.canvas_due = busy.then(|| Instant::now() + CANVAS_LOOK);
        if changed {
            self.request_redraw();
        }
    }

    /// What the scripts drew on canvases goes to the pictures the page is painted from.
    fn canvas_work(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let bitmaps = &self.bitmaps;
        let has = |key: &str| bitmaps.size_of(key).is_some();
        let (mut new, relayout) = s.page.canvas_frames(&has, false);
        new.extend(frames::canvas_frames(&has, false));
        if relayout {
            self.pending = Update::Relayout;
        }
        for (key, bitmap) in new {
            if let Some(placed) = &mut self.placed {
                placed.old = true;
            }
            show_picture(s, &mut self.bitmaps, key, bitmap);
        }
    }

    fn scroll_y(&self) -> f32 {
        self.shown.as_ref().map_or(0.0, |s| s.scroll.y())
    }

    /// Brings the `<video>`/`<audio>` elements of the shown page up to date: new pictures go into the bitmap cache,
    /// their events to the scripts, a new size or new controls make the page lay out or paint again. While a player
    /// runs, it is asked again when its next picture is due (at least every 16 ms). True if there is something new to
    /// draw.
    fn media_work(&mut self) -> bool {
        busy(Some("media"));
        self.media_due = None;
        let Some(s) = &mut self.shown else { return false };
        s.page.media_scan(false);
        let tick = s.page.media_tick();
        let draw = !tick.frames.is_empty() || tick.relayout || tick.repaint;
        for (key, bitmap) in tick.frames {
            if let Some(placed) = &mut self.placed {
                placed.old = true;
            }
            show_picture(s, &mut self.bitmaps, key, bitmap);
        }
        if tick.relayout {
            self.pending = self.pending.max(Update::Relayout);
        } else if tick.repaint {
            self.pending = self.pending.max(Update::Repaint);
        }
        if tick.busy {
            let wait = tick.next.map_or(MEDIA_EVERY, |n| n.clamp(Duration::from_millis(2), MEDIA_EVERY));
            self.media_due = Some(Instant::now() + wait);
        }
        if !tick.events.is_empty() {
            if let Some(cinema) = &self.cinema {
                cinema.look();
            }
            busy(Some("media events"));
            let events = tick.events;
            self.with_js(|js, doc| {
                for (index, name) in events {
                    js.dispatch(doc, Some(NodeId::from_index(index)), name, false, "Event", &[]);
                }
            });
            self.after_script();
        }
        draw
    }

    /// Moves the running CSS transitions to this frame: the page paints (or lays out) again with the new values.
    fn animate(&mut self) {
        let Some(s) = &mut self.shown else { return };
        if s.page.animating() {
            let update = s.page.tick_animations(Instant::now());
            self.apply(update);
        }
        let events = self.shown.as_mut().map(|s| s.page.take_animation_events()).unwrap_or_default();
        if !events.is_empty() {
            self.with_js(|js, doc| events.iter().for_each(|e| e.dispatch(js, doc)));
            self.after_script();
        }
    }

    /// Brings the picture up to date after a style change: `Repaint` paints, `Relayout` lays out first.
    fn apply(&mut self, update: Update) {
        let Some(s) = &mut self.shown else { return };
        match update {
            Update::None => {}
            Update::Repaint => repaint(s, &self.fonts),
            Update::Relayout => {
                s.page.layout(&mut self.fonts);
                repaint(s, &self.fonts);
                s.scroll.set_extent(s.page.content_height(), self.device.height);
                if let Some(j) = &mut s.js {
                    j.set_layout(s.page.node_rects(), (self.device.width as f32, self.device.height as f32));
                }
            }
        }
    }

    /// Tells the page which element is under the mouse (`:hover`); `None` off the page.
    fn track_hover(&mut self) {
        let node = self.element_under_mouse().map(|(n, ..)| n);
        if frames::any() && frames::hover(self.frame_under_mouse()) {
            self.request_redraw();
        }
        let Some(s) = &mut self.shown else { return };
        let update = s.page.set_hover(node);
        let animating = s.page.animating();
        self.apply(update);
        if update != Update::None || animating {
            self.request_redraw();
        }
    }

    /// The height of the bar in CSS px, with the bookmarks bar while that shows.
    fn bar_css(&self) -> f32 {
        let shelf = self.shelf_on && !self.bookmarks.list().is_empty();
        self.bar.design.bar_height() + if shelf { shelf::HEIGHT } else { 0.0 }
    }

    /// The height of the bar in device px; a page that has the whole screen has no bar above it.
    fn bar_height(&self, scale: f32) -> u32 {
        if self.fullscreen { 0 } else { bar_px(self.bar_css(), scale) }
    }

    /// Whether the mouse is over the bar.
    fn in_bar(&self, scale: f32) -> bool {
        if self.fullscreen { self.cursor.1 < 0.0 } else { in_bar(self.bar_css(), self.cursor.1, scale) }
    }

    /// Gives the page the whole screen (`requestFullscreen`), or shows it below the bar again. The page hears of it with
    /// the next frame, when it has its new size.
    fn set_fullscreen(&mut self, on: bool) {
        if let Some(gfx) = &self.gfx
            && on != self.fullscreen
        {
            // The system asks again how the window is made when it changes its size.
            self.show_caption(on, false);
            gfx.window.set_fullscreen(on.then_some(winit::window::Fullscreen::Borderless(None)));
        }
        self.fullscreen = on;
        self.fullscreen_news = true;
        (self.menu, self.popup) = (None, None);
        (self.copied, self.bar_copied) = (None, None);
        self.request_redraw();
    }

    fn gliding(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| s.ride.as_ref().is_some_and(ride::Ride::moves) || s.scroll.gliding())
    }

    /// Whether this thread moves the page: whatever else it does stalls the glide.
    fn glides_here(&self) -> bool {
        self.shown.as_ref().is_some_and(|s| s.ride.is_none() && s.scroll.gliding())
    }

    /// The wheel turned; true if the page moves.
    fn wheel(&mut self, dy: f32) -> bool {
        let Some(s) = &mut self.shown else { return false };
        let moved = s.scroll.glide_by(dy);
        if let Some(ride) = &mut s.ride {
            ride.turn(dy);
        }
        moved
    }

    /// The page that glides goes to the thread that moves it, with `below` rows of the window above it. Nothing happens
    /// if that is not possible, or its frame has not painted what the page looks like now.
    fn start_ride(&mut self, below: u32) {
        if self.shown.as_ref().is_some_and(|s| s.scroll.gliding()) {
            self.hand_over(below);
        }
    }

    /// The page changed since the window shows it: the thread that moves it paints that, and its scripts go on. Not if
    /// all of it has to be painted (that is another page, or it has another size), nor if nothing has to.
    fn paint_elsewhere(&mut self, area: (u32, u32, u32), scale: f32) {
        let Some(s) = &self.shown else { return };
        let (Some(list), Some(frame)) = (&s.page.display, &s.frame) else { return };
        let (below, w, h) = area;
        if self.copied == Some((s.generation, w, below + h))
            && (frame.width(), frame.height(), frame.scale()) == (w, h, scale)
            && frame.pending(list).is_some_and(|rows| rows.is_some())
        {
            self.hand_over(below);
        }
    }

    fn hand_over(&mut self, below: u32) {
        let (Some(rider), Some(s)) = (&self.rider, &mut self.shown) else { return };
        let (Some(list), Some(frame)) = (&s.page.display, &s.frame) else { return };
        if s.ride.is_some() || frame.pending(list).is_none() {
            return;
        }
        let t = Instant::now();
        let fonts = painting_fonts(&mut self.painting_fonts, &self.fonts);
        if self.look.is_none()
            && !self.drive.on
            && let Some(window) = self.gfx.as_ref().and_then(|g| system_handle(&g.window))
        {
            // A script can take half a second: the page glides on, and turns of the wheel must not wait for its end.
            let to = self.wheel_to.clone();
            let look = nexus_engine::look_while_scripts_run(move || {
                if let Some(wheel) = to.try_borrow().ok().and_then(|w| w.clone()) {
                    let notches = nexus_sys::take_wheel(window);
                    if notches != 0.0 {
                        wheel.turn(-notches * Scroll::WHEEL);
                    }
                }
            });
            self.look = look.map(|look| Arc::new(look) as Arc<dyn Fn() + Send + Sync>);
        }
        let Some(frame) = s.frame.take() else { return };
        let job = ride::Job { frame, list: list.clone(), fonts, bitmaps: self.bitmaps.clone(), scroll: s.scroll, below, look: self.look.clone() };
        let ride = rider.start(job);
        *self.wheel_to.borrow_mut() = Some(ride.wheel());
        s.ride = Some(ride);
        nexus_engine::perf(t, format_args!("ride: starts"));
    }

    /// Diagnostics: draws a frame on this thread, whose pixels can be read.
    fn draw_here(&mut self) {
        if self.shown.as_ref().is_none_or(|s| s.ride.is_none()) {
            return;
        }
        self.land_ride();
        self.still += 1;
        self.redraw();
        self.still -= 1;
    }

    /// This thread moves and draws the page again.
    fn land_ride(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let Some(ride) = s.ride.take() else { return };
        *self.wheel_to.borrow_mut() = None;
        let t = Instant::now();
        if let Some(job) = ride.land() {
            s.scroll = came_back(job.scroll, &s.page, self.device.height);
            self.bitmaps = job.bitmaps;
            s.frame = Some(job.frame);
        }
        // The window has the page, what it is drawn from does not.
        self.copied = None;
        self.last_glide = None;
        self.request_redraw();
        nexus_engine::perf(t, format_args!("ride: lands"));
    }

    /// Diagnostics: puts the mouse at a place of the page's viewport (CSS px).
    fn place_mouse(&mut self, x: f32, y: f32) {
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        self.cursor = (f64::from(x * scale), f64::from(y * scale) + f64::from(self.bar_height(scale)));
    }

    /// The mouse moved. The page hears of it at once, or, when it only just heard of the last move, a little later: a mouse
    /// may report a thousand places a second.
    fn mouse_to(&mut self) {
        self.mouse_moved = true;
        let now = Instant::now();
        let due = self.mouse_told.map_or(now, |t| t + MOUSE_EVERY).max(now);
        self.mouse_due = Some(due);
        if due <= now {
            self.tell_mouse();
        }
    }

    /// Tells the page where the mouse is, if that is due: its scripts, `:hover`, the cursor. While the page glides that
    /// waits until it rests, as in Chrome: restyling on every step would stall the glide.
    fn tell_mouse(&mut self) {
        if self.gliding() || self.mouse_due.is_none_or(|t| t > Instant::now()) {
            return;
        }
        self.mouse_due = None;
        let moved = std::mem::take(&mut self.mouse_moved);
        if self.pressed {
            self.drag_select();
        } else {
            self.update_cursor();
            self.track_hover();
        }
        self.send_mouse(if moved { MouseKind::Move } else { MouseKind::Look });
        self.mouse_told = Some(Instant::now());
    }

    /// The scripts of the page, or of the frame under the mouse, hear where it is.
    fn send_mouse(&mut self, kind: MouseKind) {
        let props = self.mouse_props(u8::from(self.pressed), 0);
        let mut node = self.element_under_mouse().map(|(n, ..)| n);
        // Dragged out of the window the mouse still belongs to the page.
        if node.is_none() && matches!(self.held, Some(Held::Page(_))) {
            node = self.shown.as_ref().and_then(|s| s.page.doc.find_first("html"));
        }
        let at = if frames::any() && !matches!(self.held, Some(Held::Page(_))) { self.frame_under_mouse() } else { None };
        // Over a frame the page itself only learns that the mouse came there.
        let own = if at.is_some() { MouseKind::Look } else { kind };
        self.with_js(|js, doc| js.mouse(doc, own, node, &props));
        if frames::any()
            && let Some(s) = &mut self.shown
        {
            frames::mouse_move(&mut s.page, &mut self.fonts, at, kind, &props);
        }
        self.after_script();
    }

    /// What the events of the mouse carry: the place in the window and on the screen, the buttons, the modifier keys and
    /// the number of clicks in a row.
    fn mouse_props(&self, buttons: u8, clicks: u32) -> Vec<(&'static str, f64)> {
        let (scale, origin) = self.gfx.as_ref().map_or((1.0, (0, 0)), |g| {
            (f64::from(sane_scale(g.window.scale_factor())), g.window.inner_position().map_or((0, 0), |p| (p.x, p.y)))
        });
        let (x, y) = self.cursor;
        let flag = |b: bool| f64::from(u8::from(b));
        vec![
            ("clientX", x / scale),
            ("clientY", (y - f64::from(self.bar_height(scale as f32))) / scale),
            ("screenX", (x + f64::from(origin.0)) / scale),
            ("screenY", (y + f64::from(origin.1)) / scale),
            ("button", 0.0),
            ("buttons", f64::from(buttons)),
            ("detail", f64::from(clicks)),
            ("ctrlKey", flag(self.modifiers.control_key())),
            ("altKey", flag(self.modifiers.alt_key())),
            ("shiftKey", flag(self.modifiers.shift_key())),
            ("metaKey", flag(self.modifiers.super_key())),
        ]
    }

    /// The button goes down at `at` (CSS px). How many times in a row it did there, this one included.
    fn count_click(&mut self, at: (f32, f32)) -> u32 {
        let now = Instant::now();
        let count = clicks_in_a_row(self.clicks, now, at);
        self.clicks = Some((now, at, count));
        count
    }

    /// The left button went up: the buttons of the window act now, if it went down on them. True if the window closes.
    fn window_button(&mut self) -> bool {
        let part = self.bar_part();
        let Some(gfx) = self.gfx.as_ref().filter(|_| self.bar_down && self.bar_pressed && part == self.bar_hover.0) else { return false };
        match part {
            BarPart::Minimize => gfx.window.set_minimized(true),
            BarPart::Maximize => gfx.window.set_maximized(!gfx.window.is_maximized()),
            BarPart::Quit => return true,
            _ => {}
        }
        false
    }

    fn let_go(&mut self, event_loop: &ActiveEventLoop) {
        let quit = self.window_button();
        self.release();
        if quit {
            self.save_cookies();
            event_loop.exit();
        }
    }

    /// The left button is up again: where it went down on the page and is released there, that is a click, with what
    /// follows from it (a link, a control, a form).
    fn release(&mut self) {
        if std::mem::take(&mut self.bar_down) {
            self.bar_due = Some(Instant::now());
        }
        let held = self.held.take();
        let clicks = self.clicks.map_or(1, |(.., n)| n);
        if let Some(held) = held {
            self.release_at(held, clicks);
        }
        self.pressed = false;
        self.track_active(false);
    }

    fn release_at(&mut self, held: Held, clicks: u32) {
        let props = self.mouse_props(0, clicks);
        let under = self.element_under_mouse();
        let pressed = match held {
            Held::Frame(down) => {
                let at = self.frame_under_mouse();
                let to = self.shown.as_mut().zip(at).and_then(|(s, at)| frames::mouse_up(&mut s.page, &mut self.fonts, down, at, &props));
                return self.leave_frame(to);
            }
            Held::Page(node) => node,
        };
        let Some(s) = &self.shown else { return };
        let node = under.map(|(n, ..)| n).or_else(|| s.page.doc.find_first("html"));
        let clicked = node.and_then(|n| nexus_engine::click_target(&s.page.doc, pressed, n));
        let go_on = self.with_js(|js, doc| js.mouse(doc, MouseKind::Up, node, &props)).unwrap_or(true);
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("  default prevented by script: {}", !go_on);
        }
        self.after_script();
        let (Some(clicked), true) = (clicked, go_on) else { return self.request_redraw() };
        // The controls of a video or audio element take the click.
        if let Some((node, px, py, ..)) = under
            && self.shown.as_ref().is_some_and(|s| s.page.media_click(node, px, py))
        {
            return self.request_redraw();
        }
        let link = self.shown.as_ref().and_then(|s| s.page.link_of_node(clicked));
        if let Some(button) = self.shown.as_ref().and_then(|s| nexus_engine::submitter(&s.page.doc, clicked)) {
            self.submit(button, Some(button));
            return;
        }
        if self.default_action(clicked) {
            self.relayout_now();
        } else if let Some(url) = link {
            self.follow(&url);
        }
        self.request_redraw();
    }


    /// Marks the element under the mouse as pressed (`:active`), or clears it.
    fn track_active(&mut self, down: bool) {
        let node = if down { self.element_under_mouse().map(|(n, ..)| n) } else { None };
        let Some(s) = &mut self.shown else { return };
        let update = s.page.set_active(node);
        let animating = s.page.animating();
        self.apply(update);
        if update != Update::None || animating {
            self.request_redraw();
        }
    }

    /// Advances a wheel glide by the time since the last frame; like any scroll, it tells the page's scripts.
    fn glide(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let (moved, resting) = if let Some(ride) = &mut s.ride {
            let before = s.scroll.y();
            let (scroll, does) = ride.look(Instant::now());
            s.scroll = scroll;
            if does == ride::Now::Over {
                self.land_ride();
            }
            (self.scroll_y() != before, does == ride::Now::Rests)
        } else if s.scroll.gliding() {
            let now = Instant::now();
            let dt = self.last_glide.map_or(1.0 / 60.0, |t| now.duration_since(t).as_secs_f32()).min(0.05);
            self.last_glide = Some(now);
            (s.scroll.tick(dt), !s.scroll.gliding())
        } else {
            self.last_glide = None;
            return;
        };
        let Some(s) = &mut self.shown else { return };
        if moved {
            if let Some(j) = &mut s.js {
                let t = Instant::now();
                j.set_scroll(s.scroll.y());
                self.with_js(|js, doc| js.dispatch(doc, None, "scroll", false, "Event", &[]));
                nexus_engine::perf(t, format_args!("scroll event"));
            }
            self.after_script();
            self.update_cursor();
        }
        // Like Chrome, `:hover` follows once the page rests: restyling on every step of a glide would stall it.
        if resting {
            // One more turn of the event loop, so the timers that waited for the glide run now.
            self.request_redraw();
            let t = Instant::now();
            self.mouse_due = Some(t);
            self.tell_mouse();
            nexus_engine::perf(t, format_args!("hover after scroll"));
        }
    }

    /// Scrolls with `f`; redraws only if the position changed.
    fn scroll_with(&mut self, f: impl FnOnce(&mut Scroll) -> bool) {
        self.land_ride();
        let mut moved = false;
        if let Some(s) = &mut self.shown
            && f(&mut s.scroll)
        {
            moved = true;
            if let Some(j) = &mut s.js {
                j.set_scroll(s.scroll.y());
            }
        }
        if moved {
            self.with_js(|js, doc| js.dispatch(doc, None, "scroll", false, "Event", &[]));
            self.after_script();
            self.request_redraw();
            // The page moved under the mouse.
            self.update_cursor();
        }
    }

    /// The link of the shown page under the mouse, if the mouse is over the page.
    fn link_under_mouse(&self) -> Option<Url> {
        let gfx = self.gfx.as_ref()?;
        let scale = sane_scale(gfx.window.scale_factor());
        if self.in_bar(scale) {
            return None;
        }
        let shown = self.shown.as_ref()?;
        let scroll = shown.scroll.y();
        let (x, y) = page_point(self.cursor.0, self.cursor.1, scale, self.bar_height(scale), scroll);
        // `fixed` and `sticky` boxes are where they are painted for this scroll position.
        let view_h = css_px(gfx.window.inner_size().height as f64 - self.bar_height(scale) as f64, scale).max(0.0);
        if frames::any()
            && let Some(node) = shown.page.element_at_scrolled(x, y, scroll, view_h)
            && let Some(at) = frames::hit(&shown.page, node, x, y)
        {
            return frames::link(at);
        }
        shown.page.link_at_scrolled(x, y, scroll, view_h)
    }

    /// The element of the shown page under the mouse with the mouse position in document and in window CSS px:
    /// `(node, page x, page y, client x, client y)`.
    fn element_under_mouse(&self) -> Option<(NodeId, f32, f32, f32, f32)> {
        let gfx = self.gfx.as_ref()?;
        let scale = sane_scale(gfx.window.scale_factor());
        if self.in_bar(scale) {
            return None;
        }
        let shown = self.shown.as_ref()?;
        let scroll = shown.scroll.y();
        let (x, y) = page_point(self.cursor.0, self.cursor.1, scale, self.bar_height(scale), scroll);
        let view_h = css_px(gfx.window.inner_size().height as f64 - self.bar_height(scale) as f64, scale).max(0.0);
        let node = shown.page.element_at_scrolled(x, y, scroll, view_h)?;
        Some((node, x, y, x, y - scroll))
    }

    /// The click's default action on `node` (checkbox, radio, label, details); true when the
    /// document changed. A script gets `change` for a control that changed.
    fn default_action(&mut self, node: NodeId) -> bool {
        let Some(s) = &mut self.shown else { return false };
        let Some(changed) = nexus_engine::activate(&mut s.page.doc, node) else { return false };
        self.with_js(|js, doc| js.dispatch(doc, Some(changed), "change", true, "Event", &[]));
        true
    }

    /// Styles, layout and paint again after the document changed or the caret moved.
    fn relayout_now(&mut self) {
        if let Some(s) = &mut self.shown {
            s.page.restyle();
        }
        self.layout_now();
    }

    /// Layout and paint again with the styles as they are: after the focus moved, which restyles by itself.
    fn layout_now(&mut self) {
        self.take_pending_selection();
        let Some(s) = &mut self.shown else { return };
        s.page.layout(&mut self.fonts);
        repaint(s, &self.fonts);
        if let Some(j) = &mut s.js {
            j.set_layout(s.page.node_rects(), (self.device.width as f32, self.device.height as f32));
            if j.wants_styles() {
                j.set_styles(s.page.style_snapshot());
            }
        }
        s.scroll.set_extent(s.page.content_height(), self.device.height);
        self.sync_selection();
        self.request_images();
        self.request_redraw();
        self.update_cursor();
    }

    /// Applies a selection a script asked for (`setSelectionRange`, `select`, `selectionStart =`) to the caret.
    fn take_pending_selection(&mut self) -> bool {
        let Some(s) = &mut self.shown else { return false };
        let Some((node, start, end)) = s.js.as_mut().and_then(Js::take_selection) else { return false };
        let Some(value) = control_value(&s.page.doc, node) else { return false };
        let (start, end) = (start.min(value.len()), end.min(value.len()));
        s.page.caret = Some(Caret { node, anchor: start, head: end });
        true
    }

    /// Tells the page's scripts where the caret and the selection of the focused field are.
    fn sync_selection(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let caret = s.page.caret;
        let Some(js) = &mut s.js else { return };
        match caret {
            Some(c) => js.set_selection(Some(c.node), c.anchor, c.head),
            None => js.set_selection(None, 0, 0),
        }
    }

    /// Goes where a script asked to: it sent a form (`form.submit()`) or set an address (`location.reload()` after a
    /// consent choice, `location.href = …`). True when the page is being left.
    fn script_navigation(&mut self) -> bool {
        let Some(js) = self.shown.as_mut().and_then(|s| s.js.as_mut()) else { return false };
        // What was asked for while the page loaded came first.
        let early = js.take_early_navigation();
        let (form, address) = (js.take_form(), js.take_navigation().or(early));
        let (raw, body) = match (form, address) {
            (Some(form), _) => (form.url, form.body),
            (None, Some(address)) => (address, None),
            (None, None) => return false,
        };
        let Ok(url) = Url::parse(&raw) else { return false };
        if !matches!(url.scheme(), "http" | "https") || !may_navigate(&mut self.script_navs, Instant::now()) {
            return false;
        }
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("script navigates to {url}");
        }
        match body {
            Some(body) => {
                let scroll = self.scroll_y();
                let actions = self.session.open(nexus_engine::Target::Post { url, body }, None, scroll);
                self.run(actions);
                show_address(&mut self.field, self.focused, &self.session.bar_text());
                self.request_redraw();
            }
            None => self.follow(&url),
        }
        true
    }

    /// Lets the page move on by itself when its time has come (see [`Page::refresh`]).
    fn refresh_page(&mut self) {
        let due = self.shown.as_mut().and_then(|s| s.refresh.take_if(|(at, _)| *at <= Instant::now()));
        let Some((_, url)) = due else { return };
        // Already on the way to another page.
        if self.session.loading() {
            return;
        }
        let actions = self.session.refresh(url.as_ref(), self.scroll_y());
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.request_redraw();
    }

    /// Looks after the frames of the page: loads what they are to show, takes over what changed in them.
    fn frame_work(&mut self) {
        let Some(s) = &mut self.shown else { return };
        let step = frames::step(&mut s.page, &mut self.fonts, s.scroll.y());
        for load in step.loads {
            if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
                eprintln!("frame {} loads {}", load.frame, load.url());
            }
            let (client, proxy, generation) = (s.client.clone(), self.proxy.clone(), s.generation);
            let _ = std::thread::Builder::new().name("frame".into()).spawn(move || {
                let done = load.run(&client);
                let _ = proxy.send_event(UserEvent::Frame { generation, done });
            });
        }
        if step.changed {
            self.request_redraw();
        }
    }

    /// The document of a frame is there.
    fn frame_loaded(&mut self, generation: u64, done: nexus_engine::frames::FrameLoaded) {
        let Some(s) = self.shown.as_mut().filter(|s| s.generation == generation) else { return };
        s.page.media_install();
        if frames::loaded(&mut s.page, &mut self.fonts, done) {
            self.after_script();
            self.request_redraw();
        }
    }

    /// The place in a frame that is under the mouse.
    fn frame_under_mouse(&self) -> Option<frames::Hit> {
        let (node, x, y, ..) = self.element_under_mouse()?;
        frames::hit(&self.shown.as_ref()?.page, node, x, y)
    }

    /// After a script ran: when it changed the document, styles, layout and paint are made again; a selection the
    /// script asked for goes to the caret.
    fn after_script(&mut self) {
        self.pump_net();
        if self.script_navigation() {
            return;
        }
        self.frame_work();
        if self.shown.as_ref().is_some_and(|s| s.page.images_waiting()) || frames::images_waiting() {
            self.request_images();
        }
        self.look_at_canvases();
        if let Some(on) = self.shown.as_mut().and_then(|s| s.js.as_mut()).and_then(Js::take_fullscreen) {
            self.set_fullscreen(on);
        }
        let selected = self.take_pending_selection();
        if let Some(url) = self.shown.as_mut().and_then(|s| s.js.as_mut()).and_then(Js::take_address).and_then(|a| Url::parse(&a).ok()) {
            self.session.page_address(&url);
            show_address(&mut self.field, self.focused, &self.session.bar_text());
            self.request_redraw();
        }
        if let Some(y) = self.shown.as_mut().and_then(|s| s.js.as_mut()).and_then(Js::take_scroll) {
            self.scroll_wish = Some(y);
        }
        let Some(s) = &mut self.shown else { return };
        let dirty = s.js.as_mut().is_some_and(Js::take_dirty);
        if !dirty && !self.script_dirty {
            self.grant_scroll();
        }
        let Some(s) = &mut self.shown else { return };
        if !dirty {
            // The first `getComputedStyle` call finds no values yet: hand them over for the next ones.
            if let Some(j) = &mut s.js {
                if j.wants_styles() && !j.has_styles() {
                    j.set_styles(s.page.style_snapshot());
                }
            }
            if !selected {
                return;
            }
            s.page.layout(&mut self.fonts);
            s.page.paint(&self.fonts);
            self.sync_selection();
            self.request_redraw();
            return;
        }
        // The caret is placed by the layout, which `flush_script` leaves out after a measurement.
        if selected && s.js.as_ref().is_some_and(Js::measured_layout_is_current) {
            s.page.layout(&mut self.fonts);
        }
        // Many events can come before the next frame: the work waits for it and is done once. A frame costs layout and
        // painting of the whole page: while the script keeps changing it, frames follow at most every 3 frame times
        // (and 120 ms), the rest belongs to the script.
        self.script_dirty = true;
        let gap = self
            .last_redraw
            .map_or(Duration::ZERO, |(_, cost)| (cost * 3).max(Duration::from_millis(120)));
        let due = self.last_redraw.map_or_else(Instant::now, |(end, _)| end + gap);
        if due <= Instant::now() {
            self.redraw_due = None;
            self.request_redraw();
        } else {
            self.redraw_due = Some(due);
        }
    }

    /// Restyles, lays out and paints once for all script changes since the last frame.
    /// Writes the persistent cookies to the data directory.
    fn save_cookies(&self) {
        if let Some(d) = data_dir() {
            self.client.save_cookies(&d.join("cookies.json"));
        }
    }

    /// Scrolls to where the page asked to be. Its scripts know already and tell their listeners themselves.
    fn grant_scroll(&mut self) {
        let Some(y) = self.scroll_wish.take() else { return };
        self.land_ride();
        let Some(s) = &mut self.shown else { return };
        if s.scroll.to(y) {
            self.request_redraw();
            self.update_cursor();
        }
        if let Some(s) = &mut self.shown
            && let Some(j) = &mut s.js
        {
            j.set_scroll(s.scroll.y());
        }
    }

    fn flush_script(&mut self) {
        if !std::mem::take(&mut self.script_dirty) {
            return;
        }
        self.flush_changes();
        self.grant_scroll();
    }

    /// Restyles, lays out and paints what the scripts changed.
    fn flush_changes(&mut self) {
        self.last_flush = Some(Instant::now());
        let Some(s) = &mut self.shown else { return };
        let started = Instant::now();
        // A measurement by the scripts may have laid this very document out a moment ago (if it did not need a new
        // layout for it, the frame can keep what looks the same).
        let update = if s.js.as_ref().is_some_and(Js::measured_layout_is_current) {
            s.page.unpainted().max(Update::Repaint)
        } else {
            let update = s.page.restyle_changes(&mut self.fonts);
            if update == Update::Relayout {
                s.page.layout(&mut self.fonts);
            }
            // A measurement may have taken the changes over already, without painting them.
            update.max(s.page.unpainted())
        };
        if update != Update::None {
            repaint(s, &self.fonts);
        }
        let handover = Instant::now();
        if let Some(j) = &mut s.js {
            j.set_layout(s.page.node_rects(), (self.device.width as f32, self.device.height as f32));
            if j.wants_styles() {
                j.set_styles(s.page.style_snapshot());
            }
        }
        nexus_engine::perf(handover, format_args!("boxes and styles for the scripts"));
        nexus_engine::perf(started, format_args!("update after scripts (all of it)"));
        if update == Update::Relayout {
            s.scroll.set_extent(s.page.content_height(), self.device.height);
            self.request_images();
            self.update_cursor();
            // Something else may lie under the mouse now.
            if self.mouse_due.is_none() {
                self.mouse_due = Some(Instant::now() + MOUSE_LOOK);
            }
        }
    }

    /// Runs `f` on the script realm of the shown page with its document. While `f` runs, a measurement the scripts
    /// make after changing the document (`getBoundingClientRect`, `offsetWidth`) lays the page out again, so a
    /// dialog that was just shown can centre itself. `None` without a page or scripts.
    fn with_js<R>(&mut self, f: impl FnOnce(&mut Js, &mut nexus_engine::Document) -> R) -> Option<R> {
        let s = self.shown.as_mut()?;
        s.page.media_install();
        let js = s.js.as_mut()?;
        let fonts = &mut self.fonts;
        // For the layouts of frames; they and those of the page never run at the same time.
        let all_fonts: *mut Fonts = &raw mut *fonts;
        let (images, generation, scroll_y) = (&self.images, s.generation, s.scroll.y());
        // A script batch can last hundreds of ms: the images it just revealed load meanwhile.
        let mut laid_out = |page: &mut Page| images.request(generation, page.image_requests(scroll_y));
        let r = s.page.live(fonts, &mut laid_out, |doc| frames::with_fonts(all_fonts, || f(js, doc)));
        Some(r)
    }

    /// Runs the timers of the shown page that are due.
    fn run_timers(&mut self) {
        let now = Instant::now();
        // Long batches freeze the window: a page like YouTube has callbacks of 100 ms and more.
        let budget = Duration::from_millis(if self.glides_here() { 4 } else { 12 });
        if self.with_js(|js, doc| js.run_due_timers_within(doc, now, Some(budget))).is_none()
            && let Some(s) = &mut self.shown
        {
            frames::run_due(&mut s.page, &mut self.fonts, budget);
        }
        if now.elapsed() > Duration::from_millis(5) {
            nexus_engine::perf(now, format_args!("timers"));
        }
        self.after_script();
        self.timers_ran = Some((Instant::now(), now.elapsed()));
    }

    /// When the script engine has something to do for itself.
    fn next_engine_task(&self) -> Option<Instant> {
        self.shown.as_ref()?.js.as_ref()?.next_engine_task()
    }

    /// When the next timer of the shown page is due. During a wheel glide they are held back (see [`timer_time`]): a
    /// page's callbacks can take 100 ms and more, and a browser scrolls on a thread of its own, while here scripts and
    /// scrolling share one.
    fn next_timer(&self) -> Option<Instant> {
        let s = self.shown.as_ref()?;
        let due = match s.js.as_ref() {
            Some(js) => js.next_wakeup(),
            None => frames::next_wakeup(),
        }?;
        Some(timer_time(due, self.glides_here(), self.timers_ran))
    }

    /// A click on the page while a select list is open: a row chooses its option, a click on the select itself only
    /// closes the list, any other click closes it and goes on. True when the click is used up.
    fn select_page_click(&mut self) -> bool {
        let Some(gfx) = &self.gfx else { return false };
        let scale = sane_scale(gfx.window.scale_factor());
        let (mx, my) = self.cursor;
        let Some(s) = &self.shown else { return false };
        let Some(open) = s.page.open_select() else { return false };
        let (x, y) = page_point(mx, my, scale, self.bar_height(scale), s.scroll.y());
        if let Some((option, _)) =
            open.options.iter().find(|(_, r)| x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
        {
            let option = *option;
            self.choose_option(option);
            return true;
        }
        let on_select = self.element_under_mouse().is_some_and(|(node, ..)| node == open.node);
        if let Some(s) = &mut self.shown {
            s.page.set_open_select(None);
        }
        self.relayout_now();
        on_select
    }

    /// Whether `node` is a select that opens a list.
    fn is_select(&self, node: NodeId) -> bool {
        self.shown.as_ref().is_some_and(|s| {
            let doc = &s.page.doc;
            doc.local_name(node) == Some("select") && doc.attr(node, "disabled").is_none()
        })
    }

    /// Sets option `option` selected in its select, closes the list and tells the page's scripts.
    fn choose_option(&mut self, option: NodeId) {
        let Some(s) = &mut self.shown else { return };
        let Some(select) = s.page.choose_option(option) else { return };
        self.with_js(|js, doc| {
            for ty in ["input", "change"] {
                js.dispatch(doc, Some(select), ty, true, "Event", &[]);
            }
        });
        self.relayout_now();
    }

    /// Closes an open select list; true when one was open.
    fn close_select(&mut self) -> bool {
        if frames::close_select() {
            self.request_redraw();
            return true;
        }
        if self.shown.as_ref().is_none_or(|s| s.page.open_select().is_none()) {
            return false;
        }
        if let Some(s) = &mut self.shown {
            s.page.set_open_select(None);
        }
        self.relayout_now();
        true
    }

    /// Whether the mouse is over a text control of the shown page.
    fn over_text_control(&self) -> bool {
        let Some((node, ..)) = self.element_under_mouse() else { return false };
        self.shown.as_ref().is_some_and(|s| is_text_control(&s.page.doc, node))
    }

    /// The `cursor` of the element under the mouse on the shown page; `auto` without one.
    fn cursor_under_mouse(&self) -> Cursor {
        let Some((node, ..)) = self.element_under_mouse() else { return Cursor::Auto };
        if frames::any()
            && let Some(at) = self.frame_under_mouse()
        {
            return frames::cursor(at);
        }
        self.shown.as_ref().map_or(Cursor::Auto, |s| s.page.cursor_of(node))
    }

    /// Sets the mouse cursor icon for the mouse position; the window is only touched when the icon changes. While a
    /// load is pending the page still shown answers.
    fn update_cursor(&mut self) {
        self.track_bar();
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        let icon = if self.in_bar(scale) {
            bar_cursor(self.bar_part(), self.session.can_back(), self.session.can_forward())
        } else if self.over_text_control() {
            // A text field shows the I-beam, whatever its CSS `cursor` says (Chrome does the same).
            CursorIcon::Text
        } else {
            // Only a link shows the hand by itself; anything else says so with its CSS `cursor` (a click listener on
            // an ancestor, like YouTube's on the whole page, does not).
            page_cursor(self.cursor_under_mouse(), self.link_under_mouse().is_some())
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

    /// Loads the page again.
    fn reload(&mut self) {
        let actions = self.session.reload(self.scroll_y());
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
    }

    /// The user stops the load: the page shown stays; where there is none yet, the start page comes.
    fn stop(&mut self) {
        if !self.session.stop() {
            return self.open_home();
        }
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.request_redraw();
    }

    /// The menu: what each row does, and the row.
    fn menu_items(&self) -> Vec<(Item, menu::Row)> {
        let row = |item, text: &str| (item, (text.to_owned(), true));
        let mut items = vec![(Item::Update, self.update.label())];
        if let Some((_, url)) = self.page_here() {
            let text = if self.bookmarks.holds(url.as_str()) { "Lesezeichen entfernen (Strg+D)" } else { "Diese Seite merken (Strg+D)" };
            items.push(row(Item::Keep, text));
            let choice = self.ads.choice();
            if let Some(site) = nexus_block::site_of(&url).filter(|_| choice.on) {
                let what = if choice.except.contains(&site) { "weglassen" } else { "zeigen" };
                items.push(row(Item::Ads, &format!("Werbung auf {site} {what}")));
            }
        }
        items.push(row(Item::Bookmarks, "Lesezeichen"));
        items.push(row(Item::Settings, "Einstellungen"));
        items.push(row(Item::Design, self.bar.design.switch_label()));
        items.push((Item::Version, (format!("Lazuli {}, Engine Nexus", update::VERSION), false)));
        items
    }

    fn menu_rows(&self) -> Vec<menu::Row> {
        self.menu_items().into_iter().map(|i| i.1).collect()
    }

    /// Title and address of the page of the web that is shown.
    fn page_here(&self) -> Option<(String, Url)> {
        let mut url = self.session.shown_url().filter(|u| matches!(u.scheme(), "http" | "https"))?.clone();
        url.set_fragment(self.session.fragment());
        Some((page_title(&self.shown.as_ref()?.page).unwrap_or_default(), url))
    }

    /// Remembers the page shown, or forgets it.
    fn toggle_bookmark(&mut self) {
        let Some((title, url)) = self.page_here() else { return };
        let word = if self.bookmarks.holds(url.as_str()) {
            self.bookmarks.remove(url.as_str());
            "Lesezeichen entfernt"
        } else {
            self.bookmarks.add(&title, url.as_str());
            self.want_picture();
            "Lesezeichen gemerkt"
        };
        self.word = Some((word, Instant::now() + WORD_FOR));
        self.request_redraw();
    }

    /// Shows the bookmarks bar, or not, now and the next time.
    fn show_shelf(&mut self, on: bool) {
        self.shelf_on = on;
        self.popup = None;
        remember(shelf_file(), (!on).then_some("hide"));
        self.sync_size();
        self.update_cursor();
        self.request_redraw();
    }

    /// A click on the star: the page is remembered, and a menu says what else can be done with the bookmark.
    fn star_click(&mut self) {
        let Some((title, url)) = self.page_here() else { return };
        let new = !self.bookmarks.holds(url.as_str());
        if new {
            self.bookmarks.add(&title, url.as_str());
            self.want_picture();
        }
        let Some(b) = self.bookmarks.list().iter().find(|b| b.url == url.as_str()) else { return };
        let said = if new { "Lesezeichen gemerkt" } else { "Lesezeichen" };
        let mut rows = vec![shelf::Row { text: said.to_owned(), does: Does::Nothing }];
        rows.extend(shelf::actions(b).into_iter().filter(|r| !matches!(r.does, Does::OpenBehind(_))));
        let Some((_, _, width)) = self.mouse_in_window() else { return };
        if let Some(at) = self.bar.design.star(width) {
            self.open_popup(at, rows, BarPart::Star);
        }
    }

    /// A click on the bookmarks bar; `behind`: what it opens is a tab in the background.
    fn shelf_click(&mut self, part: shelf::Part, behind: bool) {
        let Some((_, shelf)) = &self.shelf else { return };
        let Some(at) = shelf.place(part) else { return };
        let rows = match part {
            shelf::Part::Entry(i) => match shelf.entry(i) {
                Some(Entry::Page(b)) => {
                    let url = b.url.clone();
                    return self.open_bookmark(&url, behind);
                }
                Some(Entry::Folder { path, .. }) => shelf::rows(&bookmarks::inside(self.bookmarks.list(), path)),
                None => return,
            },
            shelf::Part::More => shelf::rows(shelf.hidden()),
            shelf::Part::All => {
                let manage = shelf::Row { text: "Lesezeichen verwalten".to_owned(), does: Does::Manage };
                std::iter::once(manage).chain(shelf::rows(&bookmarks::inside(self.bookmarks.list(), ""))).collect()
            }
        };
        let at = nexus_layout::Rect { y: at.y + self.bar.design.bar_height(), ..at };
        self.open_popup(at, rows, BarPart::Shelf(part));
    }

    /// The right button on a bookmark: what can be done with it.
    fn shelf_menu(&mut self) {
        let Some((x, y, _)) = self.mouse_in_window() else { return };
        let under = match (&self.popup, self.bar_part()) {
            (Some((popup, _)), _) if popup.covers(x, y) => match popup.hit(x, y) {
                Some(Does::Open(url)) => Some(url.clone()),
                _ => return,
            },
            (_, BarPart::Shelf(shelf::Part::Entry(i))) => match self.shelf.as_ref().and_then(|(_, s)| s.entry(i)) {
                Some(Entry::Page(b)) => Some(b.url.clone()),
                _ => None,
            },
            _ => None,
        };
        let from = self.popup.take().map_or_else(|| self.bar_part(), |p| p.1);
        if let Some(b) = under.and_then(|url| self.bookmarks.list().iter().find(|b| b.url == url)) {
            let rows = shelf::actions(b);
            self.menu = None;
            self.open_popup(nexus_layout::Rect { x, y, width: 0.0, height: 0.0 }, rows, from);
        }
        self.track_bar();
        self.request_redraw();
    }

    fn open_popup(&mut self, at: nexus_layout::Rect, rows: Vec<shelf::Row>, from: BarPart) {
        let Some(gfx) = &self.gfx else { return };
        let (size, scale) = (gfx.window.inner_size(), sane_scale(gfx.window.scale_factor()));
        let window = (css_px(size.width as f64, scale), css_px(size.height as f64, scale));
        self.popup = Some((Popup::new(at, rows, window, self.bar.design, &mut self.fonts), from));
        self.hide_tip();
        self.track_bar();
        self.request_redraw();
    }

    /// A click while a menu of the bookmarks is open belongs to it: on a row it acts, beside it the menu closes. False
    /// without such a menu, and on another part of the bookmarks bar, which takes the click.
    fn popup_click(&mut self, behind: bool) -> bool {
        let (Some((popup, from)), Some((x, y, _))) = (&self.popup, self.mouse_in_window()) else { return false };
        let covers = popup.covers(x, y);
        let (does, from) = (popup.hit(x, y).cloned(), *from);
        if matches!(does, Some(Does::Folder(_))) || covers && does.is_none() {
            return true;
        }
        self.popup = None;
        self.request_redraw();
        match does {
            Some(Does::Open(url)) => self.open_bookmark(&url, behind),
            Some(Does::OpenBehind(url)) => self.open_bookmark(&url, true),
            Some(Does::Pin(url, on)) => self.bookmarks.pin(&url, on),
            Some(Does::Remove(url)) => self.bookmarks.remove(&url),
            Some(Does::Rename(url)) => {
                self.editing = Some(url);
                self.open_own(pages::BOOKMARKS);
            }
            Some(Does::Manage) => self.open_own(pages::BOOKMARKS),
            Some(Does::Folder(_) | Does::Nothing) => {}
            None => {
                let part = self.bar_part();
                self.track_bar();
                return !(matches!(part, BarPart::Shelf(_)) && part != from);
            }
        }
        self.track_bar();
        true
    }

    /// The mouse moved while a menu of the bookmarks is open: it opens the folder under it, also that of the bar beside
    /// it. True if the mouse is over the menu, not the page.
    fn popup_hover(&mut self) -> bool {
        let Some((x, y, _)) = self.mouse_in_window() else { return false };
        let part = self.bar_part();
        let list = self.bookmarks.list();
        let Some((popup, from)) = &mut self.popup else { return false };
        if popup.hover(x, y, &|folder| shelf::rows(&bookmarks::inside(list, folder)), &mut self.fonts) {
            self.request_redraw();
        } else if let (BarPart::Shelf(before), BarPart::Shelf(now)) = (*from, part)
            && before != now
            && !popup.covers(x, y)
            && self.shelf.as_ref().is_some_and(|(_, s)| !matches!(now, shelf::Part::Entry(i) if matches!(s.entry(i), Some(Entry::Page(_)))))
        {
            self.shelf_click(now, false);
        }
        let Some((popup, _)) = self.popup.as_ref().filter(|(p, _)| p.covers(x, y)) else { return false };
        let icon = if popup.hit(x, y).is_some() { CursorIcon::Pointer } else { CursorIcon::Default };
        if icon != self.icon && let Some(gfx) = &self.gfx {
            gfx.window.set_cursor(icon);
            self.icon = icon;
        }
        true
    }

    /// The wheel over an open menu of the bookmarks moves that; false if the mouse is elsewhere.
    fn popup_scroll(&mut self, dy: f32) -> bool {
        let Some((x, y, _)) = self.mouse_in_window() else { return false };
        let Some((popup, _)) = self.popup.as_mut().filter(|(p, _)| p.covers(x, y)) else { return false };
        if popup.scroll(x, y, dy) {
            self.request_redraw();
        }
        true
    }

    /// Opens a bookmark here, or in a tab in the background, which loads it when it is looked at.
    fn open_bookmark(&mut self, url: &str, behind: bool) {
        if !behind {
            self.open(url);
            return;
        }
        let Some((target, fragment)) = interpret_input(url, self.search) else { return };
        let title = self.bookmarks.list().iter().find(|b| b.url == url).map(|b| b.title.clone()).unwrap_or_default();
        let tab = self.fresh_tab();
        open_behind(&mut self.tabs, Tab { session: Session::waiting(target, fragment), title, ..tab });
        self.request_redraw();
    }

    /// Fetches the little picture of the site shown if it has a bookmark and the picture is missing or old.
    fn want_picture(&mut self) {
        let Some((_, url)) = self.page_here() else { return };
        let Some(key) = sites::key(url.as_str()) else { return };
        let has = self.bookmarks.list().iter().any(|b| sites::key(&b.url).as_ref() == Some(&key));
        let Some(s) = self.shown.as_ref().filter(|s| has && s.error.is_none()) else { return };
        let Some(at) = sites::link(&s.page.doc, &url) else { return };
        if !self.sites.wanted(url.as_str()) {
            return;
        }
        let (client, proxy) = (s.client.clone(), self.proxy.clone());
        let _ = std::thread::Builder::new().name("site".into()).spawn(move || {
            let bytes = match at.scheme() {
                "data" => nexus_engine::data_url(at.as_str()),
                _ => client.fetch(&at, nexus_net::Kind::Image).ok().filter(|r| r.status == 200).map(|r| r.body),
            };
            if let Some(bytes) = bytes {
                let _ = proxy.send_event(UserEvent::Site(key, bytes));
            }
        });
    }

    /// Leaves advertising out on the site shown, or not, and loads the page again.
    fn toggle_ads(&mut self) {
        let Some(site) = self.page_here().and_then(|(_, url)| nexus_block::site_of(&url)) else { return };
        let mut choice = self.ads.choice();
        if !choice.except.remove(&site) {
            choice.except.insert(site);
        }
        self.choose_ads(choice);
        self.reload();
    }

    fn choose_ads(&mut self, choice: nexus_block::Choice) {
        let text = choice.text();
        remember(ads_file(), (!text.is_empty()).then_some(&text));
        self.ads.choose(choice);
    }

    /// The HTML of a page of the browser itself.
    fn own_page(&mut self, url: &Url) -> Option<String> {
        let mut address = url.clone();
        address.set_query(None);
        match address.as_str() {
            pages::SETTINGS => Some(pages::settings(self.dark, self.search, &self.ads.choice(), self.shelf_on)),
            pages::BOOKMARKS => {
                self.bookmarks.read();
                let (notice, editing) = (std::mem::take(&mut self.notice), self.editing.take());
                Some(pages::bookmarks(self.bookmarks.list(), &bookmarks::sources(), editing.as_deref(), &notice))
            }
            _ => None,
        }
    }

    /// Shows a page of the browser itself: in the tab that has it, else in this one if it is empty, else in a new one.
    fn open_own(&mut self, address: &str) {
        let here = self.session.bar_text();
        if let Some(i) = self.tabs.iter().enumerate().position(|(i, t)| i != self.active && t.session.bar_text() == address) {
            return self.switch_tab(i);
        }
        if here != address && !self.is_home(&here) {
            self.new_tab();
        }
        self.open(address);
    }

    /// A click on a page of the browser itself on a link to such a page; false if it is something else.
    fn own_link(&mut self, url: &Url) -> bool {
        if url.scheme() != OWN || self.session.shown_url().is_none_or(|u| u.scheme() != OWN) {
            return false;
        }
        match Act::of(url) {
            Some(act) => {
                self.act(act);
                self.reload();
            }
            None => _ = self.open(url.as_str()),
        }
        true
    }

    fn act(&mut self, act: Act) {
        let title = |all: &Bookmarks, url: &str| all.list().iter().find(|b| b.url == url).map_or_else(String::new, |b| format!("„{}“", b.title));
        match act {
            Act::Look(dark) => self.choose_look(dark),
            Act::Search(search) => {
                self.search = search;
                remember(search_file(), (search != Search::default()).then_some(search.name()));
            }
            Act::Shelf(on) => self.show_shelf(on),
            Act::LeaveOut(on) => self.choose_ads(nexus_block::Choice { on, ..self.ads.choice() }),
            Act::NoException(site) => {
                let mut choice = self.ads.choice();
                choice.except.remove(&site);
                self.choose_ads(choice);
            }
            Act::Pin(url, on) => self.bookmarks.pin(&url, on),
            Act::Remove(url) => {
                self.notice = pages::removed(&title(&self.bookmarks, &url));
                self.bookmarks.remove(&url);
            }
            Act::RemoveFolder(folder) => {
                self.notice = pages::removed(&format!("„{folder}“"));
                self.bookmarks.remove_folder(&folder);
            }
            Act::Undo => self.bookmarks.undo(),
            Act::Edit(url) => self.editing = Some(url),
            Act::Rename(url, title) => self.bookmarks.rename(&url, &title),
            Act::Import(name) => {
                if let Some(source) = bookmarks::sources().into_iter().find(|s| s.name == name) {
                    self.import(&source.file);
                }
            }
            Act::ImportFile => {
                if !cfg!(windows) {
                    self.notice = "Eine Datei auswählen geht bisher nur unter Windows.".to_owned();
                    return;
                }
                let (proxy, owner) = (self.proxy.clone(), self.gfx.as_ref().and_then(|g| system_handle(&g.window)));
                let _ = std::thread::Builder::new().name("pick".into()).spawn(move || {
                    if let Some(file) = nexus_sys::pick_file(owner, "Lesezeichen übernehmen", "Lesezeichen", "*.html;*.htm") {
                        let _ = proxy.send_event(UserEvent::Picked(file));
                    }
                });
            }
        }
    }

    /// Takes over the bookmarks in `file`.
    fn import(&mut self, file: &Path) {
        let found = std::fs::read(file).ok().and_then(|bytes| bookmarks::read_foreign(&bytes));
        self.notice = match found {
            Some(all) => pages::imported(self.bookmarks.import(all)),
            None => "In dieser Datei sind keine Lesezeichen zu finden.".to_owned(),
        };
    }

    /// Scrolls to the bookmark whose title is being changed, if it is out of sight.
    fn show_edited(&mut self) {
        let Some(s) = self.shown.as_ref().filter(|_| self.session.shown_url().is_some_and(|u| u.scheme() == OWN)) else { return };
        let to = s.page.anchor_top(pages::EDIT).and_then(|top| reveal(top, s.scroll.y(), self.device.height));
        if let Some(y) = to {
            self.scroll_with(|s| s.to(y));
        }
    }

    /// The user picked a file with bookmarks.
    fn picked(&mut self, file: &Path) {
        self.import(file);
        self.open_own(pages::BOOKMARKS);
    }

    /// The mouse in CSS px of the window, and the window's width.
    fn mouse_in_window(&self) -> Option<(f32, f32, f32)> {
        let gfx = self.gfx.as_ref()?;
        let scale = sane_scale(gfx.window.scale_factor());
        Some((css_px(self.cursor.0, scale), css_px(self.cursor.1, scale), css_px(gfx.window.inner_size().width as f64, scale)))
    }

    /// A click while the menu is open belongs to it: on a row it acts, beside it the menu closes. False without a menu.
    fn menu_click(&mut self) -> bool {
        if self.menu.is_none() {
            return false;
        }
        let Some((x, y, width)) = self.mouse_in_window() else { return false };
        let (items, rows): (Vec<Item>, Vec<menu::Row>) = self.menu_items().into_iter().unzip();
        let design = self.bar.design;
        let hit = design.menu_hit(x, y, &rows, width).map(|i| items[i]);
        // The row about updates goes on to say how that is going.
        if hit.is_some_and(|i| i != Item::Update) || hit.is_none() && !design.menu_covers(x, y, rows.len(), width) {
            self.menu = None;
        }
        match hit {
            Some(Item::Update) => self.update_step(),
            Some(Item::Keep) => self.toggle_bookmark(),
            Some(Item::Bookmarks) => self.open_own(pages::BOOKMARKS),
            Some(Item::Ads) => self.toggle_ads(),
            Some(Item::Settings) => self.open_own(pages::SETTINGS),
            Some(Item::Design) => self.switch_design(),
            Some(Item::Version) | None => {}
        }
        self.request_redraw();
        true
    }

    /// Marks the row of the open menu under the mouse. True if the mouse is over the menu, not the page.
    fn menu_hover(&mut self) -> bool {
        let (Some(before), Some((x, y, width))) = (self.menu, self.mouse_in_window()) else { return false };
        self.track_bar();
        let rows = self.menu_rows();
        let row = self.bar.design.menu_hit(x, y, &rows, width);
        if row != before {
            self.menu = Some(row);
            self.request_redraw();
        }
        let over = self.bar.design.menu_covers(x, y, rows.len(), width);
        if over {
            let icon = if row.is_some() { CursorIcon::Pointer } else { CursorIcon::Default };
            if icon != self.icon && let Some(gfx) = &self.gfx {
                gfx.window.set_cursor(icon);
                self.icon = icon;
            }
        }
        over
    }

    /// The row about updates was clicked: looks for one, or loads the one found. Threads of their own do the work.
    fn update_step(&mut self) {
        let Some(source) = update::source() else { return };
        let work: Box<dyn FnOnce() -> update::Done + Send> = match &self.update {
            update::State::NotInstalled | update::State::Searching | update::State::Loading => return,
            update::State::Found(release) => {
                let release = release.clone();
                Box::new(move || {
                    let dir = std::env::temp_dir().join("Nexus-Update");
                    update::Done::Loaded(update::load(&update::client(), &source, &release, &dir))
                })
            }
            _ => Box::new(move || update::Done::Searched(update::search(&update::client(), &source, update::VERSION))),
        };
        let next = if matches!(self.update, update::State::Found(_)) { update::State::Loading } else { update::State::Searching };
        let proxy = self.proxy.clone();
        let started = std::thread::Builder::new().name("update".into()).spawn(move || {
            // A closed event loop wants no update any more.
            let _ = proxy.send_event(UserEvent::Update(work()));
        });
        self.update = if started.is_ok() { next } else { update::State::Failed(NO_THREAD.to_owned()) };
    }

    /// The search or the download ended. The installer starts at once and this window closes for it.
    fn updated(&mut self, event_loop: &ActiveEventLoop, done: update::Done) {
        self.update = match done {
            update::Done::Searched(Ok(Some(release))) => update::State::Found(release),
            update::Done::Searched(Ok(None)) => update::State::UpToDate,
            update::Done::Searched(Err(why)) | update::Done::Loaded(Err(why)) => update::State::Failed(why),
            update::Done::Loaded(Ok(setup)) => match update::install(&setup) {
                Ok(()) => {
                    self.save_cookies();
                    event_loop.exit();
                    return;
                }
                Err(why) => update::State::Failed(why),
            },
        };
        self.menu_hover();
        self.request_redraw();
    }

    /// Follows `url`, a link of the shown page; the session decides whether and how.
    fn follow(&mut self, url: &Url) {
        if self.own_link(url) {
            return;
        }
        let actions = self.session.link(url, self.scroll_y());
        self.run(actions);
        show_address(&mut self.field, self.focused, &self.session.bar_text());
        self.request_redraw();
    }

    /// A key press: Alt+←/→ step through the history; Ctrl+L selects the address; otherwise the page's scripts see
    /// `keydown`, `keypress` (printable keys) and `keyup` when the page has the focus, and the key does its default
    /// action unless a handler called `preventDefault`. Holding Enter or Alt+←/→ acts once.
    fn key(&mut self, event: &Press) {
        // Debugging: F9 runs the script in `NEXUS_JS_EVAL` on the shown page and prints its result (and the console).
        if event.logical_key == Key::Named(NamedKey::F9) && !event.repeat {
            if let (Some(code), Some(s)) = (std::env::var_os("NEXUS_JS_EVAL"), &mut self.shown) {
                if let Some(js) = &mut s.js {
                    let code = code.to_string_lossy().into_owned();
                    let _ = js.run(&mut s.page.doc, &format!("console.log('eval:', String((function () {{ return {code}; }})()))"));
                    for line in js.take_console() {
                        eprintln!("js: {line}");
                    }
                }
            }
            return;
        }
        let (alt, ctrl) = (self.modifiers.alt_key(), self.modifiers.control_key());
        if event.repeat && ignores_repeat(&event.logical_key, alt, ctrl) {
            return;
        }
        if (self.menu.is_some() || self.popup.is_some()) && event.logical_key == Key::Named(NamedKey::Escape) {
            (self.menu, self.popup) = (None, None);
            self.track_bar();
            self.request_redraw();
            return;
        }
        if self.fullscreen && event.logical_key == Key::Named(NamedKey::Escape) {
            self.set_fullscreen(false);
            return;
        }
        if self.tab_key(&event.logical_key) {
            return;
        }
        if self.focused {
            if reload_key(&event.logical_key, alt, ctrl) {
                self.reload();
                return;
            }
            let logical = match &event.logical_key {
                Key::Character(c) => Some(c.as_str()),
                _ => None,
            };
            let text = event.text.as_deref();
            self.field_key(&event.logical_key, classify_key(ctrl, alt, logical, text));
            return;
        }
        let allowed = self.page_key("keydown", event);
        key_log(format_args!(
            "{:?} text={:?} bar={} allowed={allowed} caret={:?}",
            event.logical_key,
            event.text,
            self.focused,
            self.shown.as_ref().and_then(|s| s.page.caret)
        ));
        if allows_keypress(&event.logical_key, ctrl, alt) {
            self.page_key("keypress", event);
        }
        if allowed {
            self.key_default(event);
        }
        // Ctrl+L moves the focus into the address bar; the release belongs to the bar then.
        if !self.focused {
            self.page_key("keyup", event);
        }
    }

    /// The default action of a key press on the page: close a select, step the focus or the history, edit a field,
    /// activate the focused control, or scroll.
    fn key_default(&mut self, event: &Press) {
        if event.logical_key == Key::Named(NamedKey::Escape) && self.close_select() {
            return;
        }
        if event.logical_key == Key::Named(NamedKey::Tab) {
            self.tab_focus(self.modifiers.shift_key());
            return;
        }
        let (alt, ctrl) = (self.modifiers.alt_key(), self.modifiers.control_key());
        if let Some(step) = history_key(&event.logical_key, alt, ctrl) {
            self.step(step);
            return;
        }
        if reload_key(&event.logical_key, alt, ctrl) {
            self.reload();
            return;
        }
        let logical = match &event.logical_key {
            Key::Character(c) => Some(c.as_str()),
            _ => None,
        };
        let text = event.text.as_deref();
        if classify_key(ctrl, alt, logical, text) == FieldKey::Shortcut('l') {
            self.focused = true;
            self.field.select_all();
            self.request_redraw();
            return;
        }
        if self.focused_control_key(event) {
            return;
        }
        if self.page_text_key(event) {
            return;
        }
        self.scroll_key(&event.logical_key);
    }

    /// Tab moves the focus to the next (or previous) element the page lets Tab reach; a text control gets the caret
    /// at the end of its value, as in Chrome.
    fn tab_focus(&mut self, backward: bool) {
        if let Some(s) = &mut self.shown
            && frames::tab(&mut s.page, &mut self.fonts, backward)
        {
            self.leave_frame(None);
            return;
        }
        let Some(s) = &self.shown else { return };
        let Some(tree) = s.page.boxes.as_ref() else { return };
        let order = nexus_engine::focus_order(&s.page.doc, tree);
        if order.is_empty() {
            return;
        }
        let current = if self.focused { None } else { s.page.focus };
        let index = current.and_then(|c| order.iter().position(|&n| n == c));
        let next = match index {
            Some(i) if backward => order[(i + order.len() - 1) % order.len()],
            Some(i) => order[(i + 1) % order.len()],
            None if backward => order[order.len() - 1],
            None => order[0],
        };
        self.focused = false;
        self.focus_node(Some(next));
        if let Some(s) = &mut self.shown {
            s.page.set_open_select(None);
            if is_text_control(&s.page.doc, next) {
                let len = control_value(&s.page.doc, next).map_or(0, |v| v.len());
                s.page.caret = Some(Caret { node: next, anchor: len, head: len });
            }
        }
        self.relayout_now();
    }

    /// Enter or Space on the focused element without a caret: a select shows its list, Enter follows a link.
    fn focused_control_key(&mut self, event: &Press) -> bool {
        let space = event.logical_key == Key::Named(NamedKey::Space);
        let presses = (space || event.logical_key == Key::Named(NamedKey::Enter)) && !event.repeat;
        if frames::has_keyboard() {
            let Some(s) = self.shown.as_mut().filter(|_| presses) else { return false };
            let Some(to) = frames::press(&mut s.page, &mut self.fonts, space) else { return false };
            self.leave_frame(to);
            return true;
        }
        if presses && self.press_control(space) {
            return true;
        }
        enum What {
            None,
            Select(NodeId),
            Link(Url),
        }
        let what = match &self.shown {
            Some(s) => match s.page.focus {
                Some(node) if s.page.doc.local_name(node) == Some("select") => What::Select(node),
                Some(node) if s.page.doc.local_name(node) == Some("a") => {
                    s.page.link_of_node(node).map_or(What::None, What::Link)
                }
                _ => What::None,
            },
            None => What::None,
        };
        match (&event.logical_key, what) {
            (Key::Named(NamedKey::Enter), What::Select(node)) | (Key::Named(NamedKey::Space), What::Select(node)) => {
                if let Some(s) = &mut self.shown {
                    s.page.set_open_select(Some(node));
                }
                self.relayout_now();
                true
            }
            (Key::Named(NamedKey::Enter), What::Link(url)) => {
                self.follow(&url);
                true
            }
            _ => false,
        }
    }

    /// Enter or Space on the focused button, checkbox or `<summary>` of the page: a click on it.
    fn press_control(&mut self, space: bool) -> bool {
        let Some(s) = &self.shown else { return false };
        let Some(node) = s.page.focus.filter(|&n| nexus_engine::pressed_by(&s.page.doc, n, space)) else { return false };
        let link = s.page.link_of_node(node);
        let go_on = self.with_js(|js, doc| js.dispatch(doc, Some(node), "click", true, "MouseEvent", &[])).unwrap_or(true);
        self.after_script();
        if !go_on {
            return true;
        }
        let Some(s) = &mut self.shown else { return true };
        if let Some(button) = nexus_engine::submitter(&s.page.doc, node) {
            self.submit(button, Some(button));
        } else if let Some(changed) = nexus_engine::activate(&mut s.page.doc, node) {
            self.with_js(|js, doc| js.dispatch(doc, Some(changed), "change", true, "Event", &[]));
            self.after_script();
            self.relayout_now();
        } else if let Some(url) = link {
            self.follow(&url);
        }
        true
    }

    /// After something was done in a frame: its scripts are heard, its picture is drawn, and the page goes to `to`.
    fn leave_frame(&mut self, to: Option<Target>) {
        self.after_script();
        if let Some(target) = to {
            let scroll = self.scroll_y();
            let actions = match target {
                Target::Url(url) => self.session.link(&url, scroll),
                target => self.session.open(target, None, scroll),
            };
            self.run(actions);
            show_address(&mut self.field, self.focused, &self.session.bar_text());
        }
        self.request_redraw();
    }

    /// A key press with the focus in a text control of the page: edits its value, the selection or the caret. False
    /// for keys that do not edit, so that the page and the scroll can take them.
    fn page_text_key(&mut self, event: &Press) -> bool {
        let multiline = if frames::has_keyboard() {
            let Some(multiline) = frames::field() else { return false };
            if !multiline && event.logical_key == Key::Named(NamedKey::Enter) {
                let to = self.shown.as_mut().and_then(|s| frames::enter(&mut s.page, &mut self.fonts));
                self.leave_frame(to);
                return true;
            }
            multiline
        } else {
            let Some(caret) = self.shown.as_ref().and_then(|s| s.page.caret) else {
                key_log(format_args!("text key without a caret"));
                return false;
            };
            let multiline = self.shown.as_ref().is_some_and(|s| s.page.doc.local_name(caret.node) == Some("textarea"));
            // Enter in a one-line field sends its form (implicit submission).
            if !multiline && event.logical_key == Key::Named(NamedKey::Enter) {
                return self.submit(caret.node, None);
            }
            multiline
        };
        let shift = self.modifiers.shift_key();
        let edit = match &event.logical_key {
            Key::Named(NamedKey::Backspace) => Edit::Backspace,
            Key::Named(NamedKey::Delete) => Edit::Delete,
            Key::Named(NamedKey::ArrowLeft) => Edit::Move { to: Move::Left, extend: shift },
            Key::Named(NamedKey::ArrowRight) => Edit::Move { to: Move::Right, extend: shift },
            Key::Named(NamedKey::Home) => Edit::Move { to: Move::Home, extend: shift },
            Key::Named(NamedKey::End) => Edit::Move { to: Move::End, extend: shift },
            Key::Named(NamedKey::Enter) if multiline => Edit::Insert("\n".to_owned()),
            _ => {
                let logical = match &event.logical_key {
                    Key::Character(c) => Some(c.as_str()),
                    _ => None,
                };
                let text = event.text.as_deref();
                match classify_key(self.modifiers.control_key(), self.modifiers.alt_key(), logical, text) {
                    FieldKey::Insert(t) => Edit::Insert(t),
                    FieldKey::Shortcut('a') => Edit::SelectAll,
                    FieldKey::Shortcut('c') => return self.copy_selection(false),
                    FieldKey::Shortcut('x') => return self.copy_selection(true),
                    FieldKey::Shortcut('v') => return self.paste(),
                    _ => return false,
                }
            }
        };
        key_log(format_args!("edit {edit:?}"));
        self.apply_edit(edit)
    }

    /// Applies `edit` to the focused text control, tells the page's scripts and shows the result.
    fn apply_edit(&mut self, edit: Edit) -> bool {
        let Some(s) = &mut self.shown else { return false };
        if frames::has_keyboard() {
            let done = frames::edit(&mut s.page, &mut self.fonts, edit);
            self.leave_frame(None);
            return done;
        }
        let Some(caret) = s.page.caret else { return false };
        let node = caret.node;
        let Some(out) = nexus_engine::edit(&mut s.page.doc, node, caret.anchor, caret.head, edit) else { return false };
        s.page.caret = Some(out.caret);
        key_log(format_args!("applied changed={} caret={:?}", out.text_changed, out.caret));
        if out.text_changed {
            if let Some(js) = &mut s.js {
                // A handler reads the new selection, as in a browser.
                js.set_selection(Some(out.caret.node), out.caret.anchor, out.caret.head);
            }
            self.with_js(|js, doc| js.dispatch(doc, Some(node), "input", true, "Event", &[]));
        }
        self.relayout_now();
        true
    }

    /// Copies the selection of the focused field to the clipboard; `cut` also deletes it. A password field copies
    /// nothing, as in Chrome.
    fn copy_selection(&mut self, cut: bool) -> bool {
        let text = {
            let Some(s) = &self.shown else { return false };
            if frames::has_keyboard() {
                let Some(text) = frames::selected_text() else { return false };
                text
            } else {
                let Some(caret) = s.page.caret else { return false };
                let doc = &s.page.doc;
                if doc.attr(caret.node, "type").is_some_and(|t| t.eq_ignore_ascii_case("password")) {
                    return false;
                }
                let (Some(range), Some(value)) = (caret.selection(), control_value(doc, caret.node)) else { return false };
                let Some(text) = value.get(range) else { return false };
                text.to_owned()
            }
        };
        if !set_clipboard_text(&text) {
            return false;
        }
        if cut {
            self.apply_edit(Edit::Delete);
        }
        true
    }

    /// Inserts the clipboard text at the caret; a single-line input turns line breaks into spaces.
    fn paste(&mut self) -> bool {
        let Some(text) = clipboard_text() else { return false };
        let Some(s) = self.shown.as_ref() else { return false };
        let multiline = if frames::has_keyboard() {
            frames::field()
        } else {
            s.page.caret.map(|c| s.page.doc.local_name(c.node) == Some("textarea"))
        };
        let Some(multiline) = multiline else { return false };
        let text = if multiline {
            text
        } else {
            text.replace(['\r', '\n'], " ")
        };
        self.apply_edit(Edit::Insert(text))
    }

    /// Sends the form of `control` (a field or a submit button); `pressed` is the button that was clicked, if any. A
    /// `required` field without a value takes the focus instead, as in a browser.
    fn submit(&mut self, control: NodeId, pressed: Option<NodeId>) -> bool {
        let scroll = self.scroll_y();
        let invalid = self.shown.as_ref().and_then(|s| nexus_engine::invalid_control(&s.page, control));
        if let Some(node) = invalid {
            self.focus_node(Some(node));
            if let Some(s) = &mut self.shown {
                if is_text_control(&s.page.doc, node) {
                    let len = control_value(&s.page.doc, node).map_or(0, |v| v.len());
                    s.page.caret = Some(Caret { node, anchor: len, head: len });
                }
            }
            self.relayout_now();
            return true;
        }
        // The page's scripts have their say first: they may fill in fields or send the form their own way.
        if let Some(s) = &mut self.shown
            && let Some(js) = &mut s.js
        {
            let go = nexus_engine::announce_submit(&mut s.page, js, control);
            self.after_script();
            if !go {
                return true;
            }
        }
        let Some(s) = &self.shown else { return false };
        let Some(target) = nexus_engine::submission(&s.page, control, pressed) else { return false };
        // No page of the web gets at those of the browser this way.
        if let Target::Url(url) | Target::Post { url, .. } = &target
            && url.scheme() == OWN
        {
            self.own_link(url);
            return true;
        }
        let actions = self.session.open(target, None, scroll);
        self.run(actions);
        true
    }

    /// A drag with the left button in the focused field extends the selection to the mouse.
    fn drag_select(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        if self.in_bar(scale) {
            return;
        }
        let Some((node, px, py, ..)) = self.element_under_mouse() else { return };
        let Some(s) = &mut self.shown else { return };
        let Some(caret) = s.page.caret else { return };
        if caret.node != node {
            return;
        }
        let head = s.page.caret_at(node, px, py, &mut self.fonts);
        if head == caret.head {
            return;
        }
        s.page.caret = Some(Caret { head, ..caret });
        self.relayout_now();
    }

    /// Sends `ty` (`keydown`, `keypress` or `keyup`) to the focused element, or to the body without one; true when
    /// no handler called `preventDefault`.
    fn page_key(&mut self, ty: &str, event: &Press) -> bool {
        let Some(key) = event.name() else { return true };
        let code = event.code_name();
        let (down, char) = if ty == "keypress" { (event.char_code(), event.char_code()) } else { (event.key_code(), 0) };
        let (ctrl, alt, shift) = (self.modifiers.control_key(), self.modifiers.alt_key(), self.modifiers.shift_key());
        let flag = |b: bool| f64::from(u8::from(b));
        let props = [
            ("ctrlKey", flag(ctrl)), ("altKey", flag(alt)), ("shiftKey", flag(shift)), ("metaKey", flag(self.modifiers.super_key())),
            ("repeat", flag(event.repeat && ty != "keyup")), ("keyCode", f64::from(down)), ("which", f64::from(down)), ("charCode", f64::from(char)),
        ];
        let Some(s) = &mut self.shown else { return true };
        if frames::has_keyboard() {
            let ok = frames::key(&mut s.page, &mut self.fonts, ty, (&key, &code), &props);
            self.after_script();
            return ok;
        }
        if s.js.is_none() {
            return true;
        }
        let target = s.page.focus.or_else(|| s.page.doc.find_first("body"));
        let ok = self
            .with_js(|js, doc| js.dispatch_ex(doc, target, ty, true, "KeyboardEvent", &props, &[("key", &key), ("code", &code)]))
            .unwrap_or(true);
        self.after_script();
        ok
    }

    /// Gives the page's focus to `node`, or takes it away with `None`, and tells the page's scripts: `blur`,
    /// `focusout`, `focusin` and `focus`. True when styles changed.
    fn focus_node(&mut self, node: Option<NodeId>) -> bool {
        let Some(s) = &mut self.shown else { return false };
        let old = s.page.focus;
        if old == node {
            return false;
        }
        self.with_js(|js, doc| js.focus_change(doc, old, node));
        let Some(s) = &mut self.shown else { return false };
        let changed = s.page.set_focus(node);
        self.after_script();
        changed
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
        let of_frame = match key {
            Key::Named(NamedKey::ArrowUp) => Some((0.0, -Scroll::LINE)),
            Key::Named(NamedKey::ArrowDown) => Some((0.0, Scroll::LINE)),
            Key::Named(NamedKey::PageUp) => Some((-0.875, 0.0)),
            Key::Named(NamedKey::PageDown) => Some((0.875, 0.0)),
            Key::Named(NamedKey::Space) => Some((if shift { -0.875 } else { 0.875 }, 0.0)),
            Key::Named(NamedKey::Home) => Some((0.0, -1e9)),
            Key::Named(NamedKey::End) => Some((0.0, 1e9)),
            _ => None,
        };
        if let (Some((heights, px)), Some(s)) = (of_frame, &mut self.shown)
            && frames::scroll(&mut s.page, &mut self.fonts, heights, px)
        {
            self.leave_frame(None);
            return;
        }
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

    /// One step of `NEXUS_DRIVE`: a click goes the way of a real one, from the mouse position on.
    fn run_drive(&mut self, event_loop: &ActiveEventLoop, command: drive::Command) {
        match command {
            drive::Command::Click(x, y) => {
                eprintln!("drive: click {x} {y}");
                self.place_mouse(x, y);
                if self.menu_click() {
                    return;
                }
                self.press();
                self.let_go(event_loop);
            }
            drive::Command::Right(x, y) => {
                eprintln!("drive: right {x} {y}");
                self.place_mouse(x, y);
                self.shelf_menu();
            }
            drive::Command::Down(x, y) => {
                eprintln!("drive: down {x} {y}");
                self.place_mouse(x, y);
                self.press();
            }
            drive::Command::Up(x, y) => {
                eprintln!("drive: up {x} {y}");
                self.place_mouse(x, y);
                self.let_go(event_loop);
            }
            drive::Command::Move(x, y) => {
                eprintln!("drive: move {x} {y}");
                self.place_mouse(x, y);
                let t = Instant::now();
                if !self.popup_hover() {
                    self.mouse_to();
                }
                nexus_engine::perf(t, format_args!("hover after move"));
            }
            drive::Command::Scroll(dy) => {
                eprintln!("drive: scroll {dy}");
                if self.popup_scroll(dy) {
                    return;
                }
                if frames::any()
                    && let Some(at) = self.frame_under_mouse()
                    && let Some(s) = &mut self.shown
                    && frames::wheel(&mut s.page, &mut self.fonts, at, dy)
                {
                    self.after_script();
                    self.request_redraw();
                    return;
                }
                if self.wheel(dy) {
                    self.request_redraw();
                }
            }
            drive::Command::Tap(selector) => {
                let view_h = self.device.height as f32;
                let to = self.shown.as_ref().and_then(|s| drive::tap_target(&s.page, &selector, s.scroll.y(), view_h));
                let Some((y, px, py)) = to else { return eprintln!("drive: tap {selector}: nothing to click") };
                self.scroll_with(|s| s.to(y));
                eprintln!("drive: tap {selector}");
                self.run_drive(event_loop, drive::Command::Click(px, py));
            }
            drive::Command::Type(text) => {
                eprintln!("drive: type {text}");
                for press in Press::typing(&text) {
                    self.key(&press);
                }
            }
            drive::Command::Key(name) => {
                eprintln!("drive: key {name}");
                if let Some(press) = Press::named(&name) {
                    self.key(&press);
                }
            }
            drive::Command::Shot(path) => {
                self.draw_here();
                // The page itself has not seen the pictures of a video that is shown without it.
                if let Some((key, bitmap)) = self.cinema.as_ref().and_then(cinema::Cinema::current)
                    && let Some(s) = &mut self.shown
                    && let (Some(frame), Some(list)) = (&mut s.frame, &s.page.display)
                {
                    frame.image_arrived(list, &key);
                    self.bitmaps.insert(key, bitmap);
                    self.redraw();
                }
                let saved = self.shown.as_ref().and_then(|s| s.frame.as_ref()).map(|f| f.save_png(&path));
                eprintln!("drive: shot {} {saved:?}", path.display());
            }
            drive::Command::Window(path) => {
                self.draw_here();
                // Before the first picture the window has no pixels.
                let Some(gfx) = self.gfx.as_mut().filter(|_| self.bar_list.is_some()) else { return };
                let width = gfx.window.inner_size().width;
                let saved = gfx.surface.buffer_mut().map_err(|e| e.to_string()).and_then(|b| nexus_paint::save_window(&b, width, &path));
                eprintln!("drive: window {} {saved:?}", path.display());
            }
            drive::Command::Eval(path) => {
                let Ok(code) = std::fs::read_to_string(&path) else { return eprintln!("drive: cannot read {}", path.display()) };
                if let Some(Err(e)) = self.with_js(|js, doc| js.run(doc, &code)) {
                    eprintln!("drive: eval: {e}");
                }
                for line in self.with_js(|js, _| js.take_console()).unwrap_or_default() {
                    eprintln!("eval: {line}");
                }
                self.after_script();
            }
            // Like closing the window.
            drive::Command::Quit => {
                self.save_cookies();
                event_loop.exit()
            }
        }
    }

    /// The left button goes down at the mouse position: into the field focuses it and places the caret; on an active
    /// button steps through the history; into the page moves the focus. What is a click there follows in [`App::release`].
    fn press(&mut self) {
        if self.menu_click() || self.popup_click(self.modifiers.control_key()) {
            return;
        }
        // The page hears where the mouse is before it hears of the button.
        if self.mouse_due.is_some() {
            self.mouse_due = Some(Instant::now());
            self.tell_mouse();
        }
        self.pressed = true;
        self.held = None;
        self.press_at();
        self.track_active(true);
    }

    fn press_at(&mut self) {
        let Some(gfx) = &self.gfx else { return };
        let scale = sane_scale(gfx.window.scale_factor());
        let (x, y) = (css_px(self.cursor.0, scale), css_px(self.cursor.1, scale));
        if !self.in_bar(scale) {
            self.focused = false;
            if self.select_page_click() {
                self.request_redraw();
                return;
            }
            let count = self.count_click((x, y));
            let mut focused = false;
            let mut caret = false;
            if let Some((node, px, py, ..)) = self.element_under_mouse() {
                // A click on a frame belongs to the document in it alone.
                if let Some(at) = frames::hit(&self.shown.as_ref().expect("an element of a page").page, node, px, py) {
                    self.focus_node(Some(node));
                    let props = self.mouse_props(1, count);
                    let down = self.shown.as_mut().and_then(|s| frames::mouse_down(&mut s.page, &mut self.fonts, at, &props));
                    self.held = down.map(Held::Frame);
                    self.leave_frame(None);
                    return;
                }
                if let Some(s) = &mut self.shown {
                    frames::blur(&mut s.page, &mut self.fonts);
                }
                if self.is_select(node) {
                    // A click on a select shows its list and takes the focus: no script click, no link.
                    self.focus_node(Some(node));
                    if let Some(s) = &mut self.shown {
                        s.page.set_open_select(Some(node));
                    }
                    self.relayout_now();
                    return;
                }
                if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
                    let has = self.shown.as_ref().is_some_and(|s| s.js.is_some());
                    eprintln!("click: node {} ({:?}) js={has}", node.index(), self.shown.as_ref().and_then(|s| s.page.doc.local_name(node).map(str::to_string)));
                    if let Some(s) = self.shown.as_ref() {
                        let mut chain = Vec::new();
                        let mut cur = Some(node);
                        while let Some(n) = cur.filter(|_| chain.len() < 8) {
                            let d = &s.page.doc;
                            chain.push(format!(
                                "{}#{}.{}",
                                d.local_name(n).unwrap_or("?"),
                                d.attr(n, "id").unwrap_or(""),
                                d.attr(n, "class").unwrap_or("").chars().take(40).collect::<String>()
                            ));
                            cur = d.node(n).parent;
                        }
                        eprintln!("  chain: {}", chain.join(" < "));
                        // Every positioned box at the point, in tree order: how dialog, backdrop and bars are stacked.
                        if let Some(tree) = s.page.boxes.as_ref() {
                            for b in &tree.boxes {
                                use nexus_layout::Source;
                                let Source::Element(n) = b.source else { continue };
                                if b.style.reset.position == nexus_css::Position::Static {
                                    continue;
                                }
                                let r = b.geo.border_box();
                                if px < r.x || px > r.x + r.width || py < r.y || py > r.y + r.height {
                                    continue;
                                }
                                let d = &s.page.doc;
                                eprintln!(
                                    "  positioned: {}#{}.{} {:?} z={:?} anchor={} rect={:.0},{:.0} {:.0}x{:.0}",
                                    d.local_name(n).unwrap_or("?"),
                                    d.attr(n, "id").unwrap_or(""),
                                    d.attr(n, "class").unwrap_or("").chars().take(30).collect::<String>(),
                                    b.style.reset.position,
                                    b.style.reset.z_index,
                                    b.anchor.is_some(),
                                    r.x, r.y, r.width, r.height
                                );
                            }
                        }
                    }
                }
                if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
                    if let Some(report) = self.with_js(|js, doc| js.listener_report(doc, node.index())) {
                        eprintln!("  listeners: {report}");
                    }
                }
                self.held = Some(Held::Page(node));
                let props = self.mouse_props(1, count);
                let go_on = self.with_js(|js, doc| js.mouse(doc, MouseKind::Down, Some(node), &props)).unwrap_or(true);
                self.after_script();
                // The link or control clicked takes the focus (`:focus`), plain content takes it away; a field then
                // shows its ring and, for a text control, the caret at the click. A link about to be followed is
                // not focused: that would restyle and lay out the page it leaves.
                if go_on {
                    let link = self.shown.as_ref().and_then(|s| s.page.link_of_node(node));
                    let target = self.shown.as_ref().and_then(|s| s.page.click_focus(node));
                    focused = self.focus_node(if link.is_some() { None } else { target });
                    if let Some(s) = &mut self.shown
                        && is_text_control(&s.page.doc, node)
                    {
                        let at = s.page.caret_at(node, px, py, &mut self.fonts);
                        s.page.caret = Some(Caret { node, anchor: at, head: at });
                        caret = true;
                    }
                }
            } else {
                focused = self.focus_node(None);
            }
            if focused || caret {
                self.layout_now();
            }
        } else {
            self.pressed = false;
            self.track_bar();
            let part = self.bar_part();
            (self.bar_down, self.bar_pressed) = (true, true);
            self.hide_tip();
            if let BarPart::Tab(i) = part {
                self.switch_tab(i);
            } else if let BarPart::CloseTab(i) = part {
                self.close_tab(i);
            } else if matches!(part, BarPart::NewTab | BarPart::Add) {
                self.new_tab();
            } else if part == BarPart::Star {
                self.star_click();
            } else if let BarPart::Shelf(part) = part {
                self.shelf_click(part, self.modifiers.control_key());
            } else if part == BarPart::Mode {
                self.toggle_dark();
            } else if part == BarPart::Reload && self.session.loading() && self.bar.design == Design::Lazuli {
                self.stop();
            } else if part == BarPart::Reload {
                self.reload();
            } else if part == BarPart::Menu {
                self.popup = None;
                self.menu = Some(None);
                self.track_bar();
            } else if part == BarPart::Field {
                self.focused = true;
                let at = self.bar.caret_at(x, &self.field, &mut self.fonts);
                self.field.set_caret(at);
                // Clicking the address bar takes the focus off the page, as in Chrome.
                let blurred = self.focus_node(None);
                if let Some(s) = &mut self.shown {
                    frames::blur(&mut s.page, &mut self.fonts);
                    s.page.set_open_select(None);
                }
                if blurred {
                    self.relayout_now();
                }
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
            .with_active(!self.drive.on)
            .with_title(self.title())
            .with_window_icon(winit::window::Icon::from_rgba(include_bytes!("../assets/icon_128.rgba").to_vec(), 128, 128).ok())
            .with_inner_size(LogicalSize::new(1280.0, 800.0));
        // Diagnostics: a driven window can be measured at the size someone really uses, and
        // `NEXUS_WINDOW_AT=-1920,0,1920,1032` opens it on another screen, out of the way. (That one is not maximized:
        // Windows would bring it to the front.)
        let at = std::env::var("NEXUS_WINDOW_AT").ok().filter(|_| self.drive.on);
        let at: Vec<i32> = at.iter().flat_map(|at| at.split(',')).filter_map(|n| n.trim().parse().ok()).collect();
        let attrs = match at[..] {
            [x, y, w, h] => attrs.with_position(winit::dpi::PhysicalPosition::new(x, y)).with_inner_size(winit::dpi::PhysicalSize::new(w.max(1), h.max(1))),
            _ if self.drive.on && std::env::var_os("NEXUS_MAXIMIZED").is_some() => attrs.with_maximized(true),
            _ => attrs,
        };
        #[cfg(windows)]
        let attrs = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attrs.with_taskbar_icon(winit::window::Icon::from_rgba(include_bytes!("../assets/icon_128.rgba").to_vec(), 128, 128).ok())
        };
        // Nobody is to see the title bar go.
        let own_caption = self.bar.design.own_caption();
        let window = match event_loop.create_window(attrs.with_visible(!own_caption)) {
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
                #[cfg(windows)]
                let caption = {
                    let handle = system_handle(&window);
                    self.cinema = handle.and_then(cinema::Cinema::new);
                    self.rider = handle.and_then(|h| ride::Rider::new(h, self.beat.clone()));
                    handle.and_then(nexus_sys::caption::OwnCaption::new)
                };
                #[cfg(not(windows))]
                {
                    self.rider = ride::Rider::blind(self.beat.clone());
                }
                self.gfx = Some(Gfx {
                    window: window.clone(),
                    #[cfg(windows)]
                    caption,
                    surface,
                });
                if own_caption {
                    self.show_caption(false, true);
                    window.set_visible(true);
                }
                self.show_theme();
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

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Nothing else to do: the turn of the script engine. Garbage it collects now does not stop a script later.
        if self.next_engine_task().is_some_and(|t| self.engine_may_run(t)) {
            busy(Some("the script engine"));
            if self.with_js(|js, doc| js.run_engine_tasks(doc)) == Some(true) {
                self.after_script();
            }
        }
        busy(None);
        // What was drawn or clicked since the time to wake up was set can have made something due before it.
        if let Some(t) = sooner(event_loop.control_flow(), self.next_due()) {
            event_loop.set_control_flow(ControlFlow::WaitUntil(t));
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        busy(Some(match event {
            UserEvent::Loaded { .. } => "showing a page",
            UserEvent::ImageReady => "pictures",
            UserEvent::Net { .. } => "an answer from the network",
            UserEvent::Frame { .. } => "a frame",
            UserEvent::Engine => "the script engine",
            UserEvent::Update(_) => "an update",
            UserEvent::Picked(_) | UserEvent::Site(..) => "bookmarks",
        }));
        match event {
            UserEvent::Loaded { generation, result } => {
                self.loaded(generation, result);
                self.save_cookies();
            }
            UserEvent::ImageReady => {
                self.take_images();
            }
            // Waking up was all: see `about_to_wait`.
            UserEvent::Engine => {}
            UserEvent::Net { generation, id, result } => self.net_event(generation, id, result),
            UserEvent::Frame { generation, done } => self.frame_loaded(generation, done),
            UserEvent::Update(done) => self.updated(event_loop, done),
            UserEvent::Picked(file) => self.picked(&file),
            UserEvent::Site(key, bytes) => {
                if self.sites.arrived(&key, &bytes) {
                    self.request_redraw();
                }
            }
        }
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        busy(Some("events"));
        if self.next_timer().is_some_and(|t| t <= Instant::now()) {
            busy(Some("timers"));
            // Images that came in while the last batches ran are drawn before the next batch starts, unless the window
            // was drawn a moment ago: scripts need not wait for more pictures than anyone sees.
            if self.take_images() && self.last_redraw.is_none_or(|(end, _)| end.elapsed() > PICTURES_GAP) {
                self.redraw();
            }
            self.run_timers();
        }
        if let StartCause::ResumeTimeReached { .. } | StartCause::Init = cause {
            self.refresh_title();
        }
        if self.redraw_due.is_some_and(|t| t <= Instant::now()) {
            self.redraw_due = None;
            self.request_redraw();
        }
        if self.canvas_due.is_some_and(|t| t <= Instant::now()) {
            self.look_at_canvases();
        }
        // Nothing changed for a while: the page comes back.
        let lands = self.shown.as_ref().and_then(|s| s.ride.as_ref()?.until());
        if lands.is_some_and(|t| t <= Instant::now()) {
            self.request_redraw();
        }
        if self.rest_due.is_some_and(|t| t <= Instant::now()) {
            self.finish_scripts();
        }
        busy(Some("events"));
        self.refresh_page();
        let mut wake = Instant::now() + TITLE_REFRESH;
        if let Some((t, _)) = self.shown.as_ref().and_then(|s| s.refresh.as_ref()) {
            wake = wake.min(*t);
        }
        while let Some(command) = self.drive.due(Instant::now()) {
            self.run_drive(event_loop, command);
        }
        if let Some(t) = self.drive.next() {
            wake = wake.min(t);
        }
        // A player runs (a script or a click started it): its pictures and events are fetched when they are due, and
        // the page is drawn only when they change it.
        let due = match self.media_due {
            Some(t) => t <= Instant::now(),
            None => self.shown.as_ref().is_some_and(|s| s.page.media_busy()),
        };
        if due && self.media_work() {
            self.request_redraw();
        }
        if self.mouse_due.is_some_and(|t| t <= Instant::now()) {
            busy(Some("the mouse"));
            self.tell_mouse();
        }
        if self.bar_due.is_some_and(|t| t <= Instant::now()) {
            busy(Some("the bar"));
            self.redraw_bar();
        }
        match self.word {
            Some((_, until)) if until <= Instant::now() => {
                self.word = None;
                self.request_redraw();
            }
            Some((_, until)) => wake = wake.min(until),
            None => {}
        }
        match self.tip_due() {
            Some(t) if t <= Instant::now() => self.request_redraw(),
            Some(t) => wake = wake.min(t),
            None => {}
        }
        if let Some(t) = self.next_due() {
            wake = wake.min(t);
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        busy(Some("window input"));
        let input = matches!(event, WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_) | WindowEvent::CursorMoved { .. });
        if self.drive.on && input {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.save_cookies();
                event_loop.exit()
            }
            WindowEvent::Resized(_) => {
                if let Some(cinema) = &self.cinema {
                    cinema.hold();
                }
                self.popup = None;
                self.land_ride();
                // A window that comes back from being minimized has its old size, but Windows threw its picture away:
                // all of it goes into the window again, not only the rows that change.
                (self.copied, self.bar_copied) = (None, None);
                self.sync_size();
                self.track_bar();
                self.request_redraw();
            }
            // The size that goes with the new scale arrives later (`Resized`, or unchanged): the frame syncs then.
            WindowEvent::ScaleFactorChanged { .. } => {
                self.land_ride();
                self.request_redraw();
            }
            WindowEvent::ThemeChanged(_) => {
                self.show_theme();
                self.sync_size();
                self.request_redraw();
            }
            WindowEvent::RedrawRequested => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x, position.y);
                if !self.menu_hover() && !self.popup_hover() {
                    self.mouse_to();
                }
            }
            // With the button down the window goes on hearing of the mouse.
            WindowEvent::CursorLeft { .. } if self.pressed => {}
            WindowEvent::CursorLeft { .. } => {
                // Somewhere above the window: over nothing of the page.
                self.cursor = (-1.0, -1.0);
                self.mouse_to();
                if let Some(s) = &mut self.shown {
                    let update = s.page.set_hover(None);
                    self.apply(update);
                    self.request_redraw();
                }
            }
            // The middle button closes the tab under it and opens a bookmark behind the page; the right one says what can
            // be done with a bookmark.
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Right, .. } => self.shelf_menu(),
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Middle, .. } => {
                if self.popup_click(true) {
                    return;
                }
                if let BarPart::Shelf(part) = self.bar_part() {
                    self.shelf_click(part, true);
                    self.request_redraw();
                } else if let BarPart::Tab(i) | BarPart::CloseTab(i) = self.bar_part() {
                    self.close_tab(i);
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (state, button) {
                (ElementState::Pressed, MouseButton::Left) => {
                    self.press();
                }
                (ElementState::Pressed, MouseButton::Back) => self.step(Step::Back),
                (ElementState::Pressed, MouseButton::Forward) => self.step(Step::Forward),
                (ElementState::Released, MouseButton::Left) => {
                    self.let_go(event_loop);
                }
                _ => {}
            },
            // The wheel scrolls the page even with the focus in the field.
            WindowEvent::MouseWheel { delta, .. } => {
                let scale = self.gfx.as_ref().map_or(1.0, |g| sane_scale(g.window.scale_factor()));
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, y) => -y * Scroll::WHEEL,
                    MouseScrollDelta::PixelDelta(p) => css_px(-p.y, scale),
                };
                if self.popup_scroll(dy) {
                    return;
                }
                if self.wheel(dy) {
                    self.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.key(&Press::from(&event)),
            _ => {}
        }
    }
}

/// Writes a diagnostic line when `NEXUS_KEY_LOG` is set.
fn key_log(args: std::fmt::Arguments) {
    if std::env::var_os("NEXUS_KEY_LOG").is_some() {
        eprintln!("[key] {args}");
    }
}

/// Whether `keypress` fires for the key: printable characters and Enter, without Ctrl or Alt.
fn allows_keypress(key: &Key, ctrl: bool, alt: bool) -> bool {
    if ctrl || alt {
        return false;
    }
    matches!(key, Key::Character(_) | Key::Named(NamedKey::Enter | NamedKey::Space))
}

/// Gives `client` the saved cookies, which `document.cookie` reads and writes too, and has `ads` asked about what pages
/// load. The scripts make their requests for the page in `page`.
fn set_up_client(client: &Client, page: &Arc<Mutex<Client>>, ads: &Arc<Blocker>) {
    if let Some(d) = data_dir() {
        client.load_cookies(&d.join("cookies.json"));
        client.set_cache_dir(d.join("cache"));
        nexus_js::set_code_cache_dir(d.join("cache"));
        client.set_gate(ads.clone());
        nexus_block::keep_current(ads.clone(), d.join("lists"), client.for_browser());
    }
    let (g, s) = (client.clone(), client.clone());
    nexus_js::set_cookie_hooks(
        Box::new(move |url| Url::parse(url).map(|u| g.script_cookies(&u)).unwrap_or_default()),
        Box::new(move |url, cookie| {
            if let Ok(u) = Url::parse(url) {
                s.set_script_cookie(&u, cookie);
            }
        }),
    );
    // A module the page imports at run time (computed `import()`, lazy routes) is fetched when it is asked for.
    let now = {
        let page = page.clone();
        move || page.lock().unwrap_or_else(|e| e.into_inner()).clone()
    };
    let shown = now.clone();
    nexus_js::set_module_fetch(Box::new(move |url| shown().module_text(&Url::parse(url).ok()?)));
    // `fetch` and `XMLHttpRequest` of the Nexus engine (`NEXUS_ENGINE=vm`) go out from the engine's own threads.
    nexus_js::set_http_fetch(Box::new(move |document, method, url, headers, body| {
        let req = nexus_net::ScriptRequest { method: method.into(), url: Url::parse(url).ok()?, headers: headers.to_vec(), body: body.to_vec() };
        let started = Instant::now();
        let client = now();
        // A document in a frame has an address of its own.
        let own = Url::parse(document).ok().filter(|d| matches!(d.scheme(), "http" | "https")).map(|d| client.for_page(&d));
        let r = own.unwrap_or(client).send(&req).ok();
        if std::env::var_os("NEXUS_JS_CONSOLE").is_some() {
            eprintln!("load: {method} {url} -> {} ({:.0} ms)", r.as_ref().map_or(0, |r| r.status), started.elapsed().as_secs_f64() * 1000.0);
        }
        let r = r?;
        Some((r.status, r.headers, r.body))
    }));
}

/// The handle by which Windows knows the window; `None` elsewhere.
fn system_handle(window: &Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Where the browser keeps its data: `%APPDATA%\\Nexus` on Windows, `$XDG_DATA_HOME/nexus` or `~/.local/share/nexus` elsewhere.
fn data_dir() -> Option<std::path::PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(std::path::PathBuf::from);
    var("APPDATA").map(|p| p.join("Nexus")).or_else(|| var("XDG_DATA_HOME").map(|p| p.join("nexus"))).or_else(|| var("HOME").map(|p| p.join(".local/share/nexus")))
}

/// Whether a second Lazuli is running (only Windows is asked).
fn another_nexus_runs() -> bool {
    if !cfg!(windows) {
        return false;
    }
    let own = format!("PID ne {}", std::process::id());
    // Installed it is `lazuli.exe`, as built it is `nexus.exe`, and either would overwrite the import.
    ["lazuli.exe", "nexus.exe"].iter().any(|name| {
        let filter = format!("IMAGENAME eq {name}");
        let list = std::process::Command::new("tasklist").args(["/FI", &filter, "/FI", &own, "/FO", "CSV", "/NH"]).output();
        list.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&format!("\"{name}\"")))
    })
}

/// `nexus --import-cookies <file>`: takes over another browser's sign-ins from its cookie export. It prints counts
/// only, never names or values. Returns the exit code.
fn import_cookies(file: Option<String>) -> i32 {
    let (Some(file), Some(dir)) = (file, data_dir()) else {
        eprintln!("usage: nexus --import-cookies <cookies.txt | cookies.json>");
        return 2;
    };
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("error: cannot read {file}: {e}");
            return 1;
        }
    };
    if another_nexus_runs() {
        eprintln!("error: Lazuli is still open and would overwrite the import when it exits. Close all its windows first.");
        return 1;
    }
    let jar = dir.join("cookies.json");
    let client = Client::new();
    client.load_cookies(&jar);
    let r = client.import_cookies(&text);
    println!("{} cookies imported, {} expired, {} session cookies skipped", r.added, r.expired, r.session);
    if !r.unreadable.is_empty() {
        println!("unreadable entries: {:?}", r.unreadable);
    }
    if r.added == 0 {
        println!("nothing changed");
        return 1;
    }
    if !client.save_cookies(&jar) {
        eprintln!("error: cannot write {}", jar.display());
        return 1;
    }
    println!("saved unencrypted in {}", jar.display());
    println!("now delete the export file: whoever has it can use your accounts");
    0
}

#[global_allocator]
static ALLOC: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// A released build is started without a shell that could set these: V8 runs the scripts, and videos play.
#[cfg(released)]
fn released_defaults() {
    for (name, value) in [("NEXUS_ENGINE", "v8"), ("NEXUS_PLAYER", "1")] {
        if std::env::var_os(name).is_none() {
            // SAFETY: called first thing in `main`, before any other thread is started.
            unsafe { std::env::set_var(name, value) };
        }
    }
}

fn main() {
    let start = Instant::now();
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--import-cookies") {
        std::process::exit(import_cookies(args.next()));
    }
    if let Some(d) = data_dir() {
        nexus_js::set_storage_dir(d.join("storage"));
    }
    #[cfg(released)]
    released_defaults();
    nexus_layout::survive_panics();
    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(e) => {
            eprintln!("error: cannot start event loop: {e}");
            std::process::exit(1);
        }
    };
    watch_for_hangs();
    let mut app = App::new(start, event_loop.create_proxy());
    if let Err(e) = event_loop.run_app(&mut app) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_engine::{NoLoader, Probe};
    use nexus_image::Bitmap;
    use nexus_text::testfont;

    const OLD: f32 = classic::bar::BAR_HEIGHT;
    const NEW: f32 = bar::BAR_HEIGHT;

    /// A page that moves by itself asks for its next picture while it is drawn, after the time to wake up was set.
    #[test]
    fn what_becomes_due_before_the_sleep_ends_it() {
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert_eq!(sooner(ControlFlow::WaitUntil(at(300)), Some(at(4))), Some(at(4)));
        assert_eq!(sooner(ControlFlow::WaitUntil(at(3)), Some(at(4))), None);
        assert_eq!(sooner(ControlFlow::WaitUntil(at(3)), None), None);
        assert_eq!(sooner(ControlFlow::Wait, Some(at(4))), Some(at(4)));
        assert_eq!(sooner(ControlFlow::Poll, Some(at(4))), None);
    }

    #[test]
    fn bookmarks_opened_behind_stand_in_the_order_of_the_clicks() {
        let mut tabs = vec![Tab::new(0), Tab::new(1)];
        open_behind(&mut tabs, Tab::new(2));
        open_behind(&mut tabs, Tab::new(3));
        assert_eq!(tabs.iter().map(|t| t.id).collect::<Vec<_>>(), [0, 1, 2, 3]);
    }

    #[test]
    fn bar_height_in_device_px() {
        assert_eq!(bar_px(OLD, 1.0), 70);
        assert_eq!(bar_px(OLD, 1.25), 88);
        assert_eq!(bar_px(OLD, 1.5), 105);
        assert_eq!(bar_px(OLD, 2.0), 140);
    }

    #[test]
    fn page_viewport_lies_below_the_bar() {
        assert_eq!(page_device(OLD, 1280, 800, 1.0), Device { width: 1280.0, height: 730.0, scale: 1.0, dark: false });
        assert_eq!(page_device(OLD, 1600, 1000, 1.25), Device { width: 1280.0, height: 912.0 / 1.25, scale: 1.25, dark: false });
        assert_eq!(page_device(OLD, 1600, 1000, 1.25).scale, 1.25);
        // At 1.1 the bar is 77 device px: (800 − 77) / 1.1 CSS px.
        assert_eq!(page_device(OLD, 1100, 800, 1.1), Device { width: 1100.0 / 1.1, height: 723.0 / 1.1, scale: 1.1, dark: false });
        // A window lower than the bar leaves no page.
        assert_eq!(page_device(OLD, 800, 30, 1.0), Device { width: 800.0, height: 0.0, scale: 1.0, dark: false });
    }

    #[test]
    fn viewport_follows_only_real_changes() {
        let current = page_device(OLD, 1280, 800, 1.0);
        assert_eq!(new_viewport(OLD, current, 1280, 800, 1.0), None);
        assert_eq!(new_viewport(OLD, current, 0, 0, 1.0), None);
        assert_eq!(new_viewport(OLD, current, 1280, 0, 1.0), None);
        assert_eq!(new_viewport(OLD, current, 1280, 900, 1.0), Some(Device { width: 1280.0, height: 830.0, scale: 1.0, dark: false }));
        // Moving to a 125% monitor: winit keeps the logical size, so the CSS viewport stays the same, but the scale
        // is new (`resolution` queries): a real change. Once it is known, the same size is no change any more.
        let moved = new_viewport(OLD, current, 1600, 1000, 1.25).expect("scale changed");
        assert_eq!((moved.width, moved.height, moved.scale), (1280.0, 912.0 / 1.25, 1.25));
        assert_eq!(new_viewport(OLD, moved, 1600, 1000, 1.25), None);
        // Inside `ScaleFactorChanged` the size is still the old one: that would be a different (wrong) width.
        assert_eq!(new_viewport(OLD, current, 1280, 800, 1.25).map(|d| d.width), Some(1024.0));
        // A scale change without a new physical size (no `Resized` follows) is a real change, synced by the frame.
        assert_eq!(new_viewport(OLD, current, 1280, 800, 2.0), Some(Device { width: 640.0, height: 330.0, scale: 2.0, dark: false }));
    }

    #[test]
    fn bar_height_in_device_px_in_the_new_design() {
        assert_eq!(bar_px(NEW, 1.0), 80);
        assert_eq!(bar_px(NEW, 1.25), 100);
        assert_eq!(bar_px(NEW, 1.5), 120);
        assert_eq!(bar_px(NEW, 2.0), 160);
    }

    #[test]
    fn page_viewport_lies_below_the_bar_in_the_new_design() {
        assert_eq!(page_device(NEW, 1280, 800, 1.0), Device { width: 1280.0, height: 720.0, scale: 1.0, dark: false });
        assert_eq!(page_device(NEW, 1600, 1000, 1.25), Device { width: 1280.0, height: 900.0 / 1.25, scale: 1.25, dark: false });
        assert_eq!(page_device(NEW, 1600, 1000, 1.25).scale, 1.25);
        // At 1.1 the bar is 88 device px: (800 − 88) / 1.1 CSS px.
        assert_eq!(page_device(NEW, 1100, 800, 1.1), Device { width: 1100.0 / 1.1, height: 712.0 / 1.1, scale: 1.1, dark: false });
        // A window lower than the bar leaves no page.
        assert_eq!(page_device(NEW, 800, 30, 1.0), Device { width: 800.0, height: 0.0, scale: 1.0, dark: false });
    }

    #[test]
    fn viewport_follows_only_real_changes_in_the_new_design() {
        let current = page_device(NEW, 1280, 800, 1.0);
        assert_eq!(new_viewport(NEW, current, 1280, 800, 1.0), None);
        assert_eq!(new_viewport(NEW, current, 0, 0, 1.0), None);
        assert_eq!(new_viewport(NEW, current, 1280, 0, 1.0), None);
        assert_eq!(new_viewport(NEW, current, 1280, 900, 1.0), Some(Device { width: 1280.0, height: 820.0, scale: 1.0, dark: false }));
        // Moving to a 125% monitor: winit keeps the logical size, so the CSS viewport stays the same, but the scale
        // is new (`resolution` queries): a real change. Once it is known, the same size is no change any more.
        let moved = new_viewport(NEW, current, 1600, 1000, 1.25).expect("scale changed");
        assert_eq!((moved.width, moved.height, moved.scale), (1280.0, 900.0 / 1.25, 1.25));
        assert_eq!(new_viewport(NEW, moved, 1600, 1000, 1.25), None);
        // Inside `ScaleFactorChanged` the size is still the old one: that would be a different (wrong) width.
        assert_eq!(new_viewport(NEW, current, 1280, 800, 1.25).map(|d| d.width), Some(1024.0));
        // A scale change without a new physical size (no `Resized` follows) is a real change, synced by the frame.
        assert_eq!(new_viewport(NEW, current, 1280, 800, 2.0), Some(Device { width: 640.0, height: 320.0, scale: 2.0, dark: false }));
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
        assert!(in_bar(OLD, 0.0, 1.0) && in_bar(OLD, 69.9, 1.0) && !in_bar(OLD, 70.0, 1.0));
        assert!(in_bar(OLD, 87.9, 1.25) && !in_bar(OLD, 88.0, 1.25));
        assert!(in_bar(NEW, 0.0, 1.0) && in_bar(NEW, 79.9, 1.0) && !in_bar(NEW, 80.0, 1.0));
        assert!(in_bar(NEW, 99.9, 1.25) && !in_bar(NEW, 100.0, 1.25));
        // The bottom device row of the bar maps into the bar's CSS px.
        assert!(css_px(87.0, 1.25) < OLD && css_px(99.0, 1.25) < NEW);
        assert_eq!(sane_scale(0.0), 1.0);
        assert_eq!(sane_scale(f64::NAN), 1.0);
        assert_eq!(sane_scale(1.5), 1.5);
    }

    #[test]
    fn existing_relative_path_on_the_command_line_opens_the_file() {
        // Tests run in the package directory.
        let input = command_line_input("Cargo.toml");
        match interpret_input(&input, Search::default()) {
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
    fn tab_titles() {
        assert_eq!(tab_fallback(""), "Neuer Tab");
        assert_eq!(tab_fallback("https://www.example.com/a?b"), "www.example.com");
        assert_eq!(tab_fallback("C:\\x.html"), "C:\\x.html");
    }

    #[test]
    fn a_choice_of_dark_or_light_is_read_back() {
        assert_eq!((chosen_look("dark"), chosen_look("light\n")), (Some(true), Some(false)));
        assert_eq!((chosen_look(""), chosen_look("blue")), (None, None));
    }

    #[test]
    fn a_line_out_of_sight_is_brought_into_view() {
        assert_eq!((reveal(100.0, 0.0, 600.0), reveal(700.0, 300.0, 600.0)), (None, None));
        assert_eq!(reveal(2000.0, 0.0, 600.0), Some(1800.0));
        assert_eq!(reveal(590.0, 0.0, 600.0), Some(390.0), "only its upper edge shows");
        assert_eq!(reveal(50.0, 300.0, 600.0), Some(0.0));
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
        for design in [Design::Classic, Design::Lazuli] {
            let mut bar = Bar::new(design);
            let mut view = BarView { dark: false, field: &field, focused: false, can_back: false, can_forward: false, loading: false, tabs: &[], hover: BarPart::None, down: false, maximized: false, time: 0.0, star: None };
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
    }

    #[test]
    fn scripts_may_pass_through_a_few_pages_but_not_reload_for_ever() {
        let (t, mut navs) = (Instant::now(), Vec::new());
        let at = |ms| t + Duration::from_millis(ms);
        assert!((0..SCRIPT_NAVS as u64).all(|i| may_navigate(&mut navs, at(i * 100))));
        assert!(!may_navigate(&mut navs, at(900)));
        assert!(may_navigate(&mut navs, t + SCRIPT_NAV_SPAN));
    }

    #[test]
    fn script_changes_wait_a_moment_only_while_the_page_glides() {
        let t = Instant::now();
        assert!(update_now(None, Some(t), t));
        assert!(update_now(Some(GLIDE_UPDATE_GAP), None, t));
        assert!(!update_now(Some(GLIDE_UPDATE_GAP), Some(t), t + GLIDE_UPDATE_GAP / 2));
        assert!(update_now(Some(GLIDE_UPDATE_GAP), Some(t), t + GLIDE_UPDATE_GAP));
    }

    #[test]
    fn presses_count_as_one_double_click_only_close_together() {
        let t = Instant::now();
        let ms = Duration::from_millis;
        assert_eq!(clicks_in_a_row(None, t, (5.0, 5.0)), 1);
        let first = Some((t, (5.0, 5.0), 1));
        assert_eq!(clicks_in_a_row(first, t + ms(200), (7.0, 4.0)), 2);
        assert_eq!(clicks_in_a_row(first, t + ms(600), (5.0, 5.0)), 1);
        assert_eq!(clicks_in_a_row(first, t + ms(200), (15.0, 5.0)), 1);
        assert_eq!(clicks_in_a_row(Some((t, (5.0, 5.0), 2)), t + ms(200), (5.0, 5.0)), 3);
    }

    #[test]
    fn timers_still_run_now_and_then_while_the_page_glides() {
        let now = Instant::now();
        let (due, end) = (now, now - Duration::from_millis(50));
        let (cheap, dear) = (Duration::from_millis(2), Duration::from_millis(100));
        assert_eq!(timer_time(due, false, Some((end, dear))), due);
        assert_eq!(timer_time(due, true, Some((end, cheap))), end + GLIDE_TIMER_GAP);
        assert_eq!(timer_time(due, true, Some((end, dear))), end + dear * GLIDE_TIMER_PAUSE);
        assert_eq!(timer_time(due, true, None), due);
        let later = now + Duration::from_secs(5);
        assert_eq!(timer_time(later, true, Some((end, cheap))), later);
    }

    #[test]
    fn a_panicking_load_becomes_an_error() {
        let target = Target::Url(Url::parse("https://x.test/a").unwrap());
        let err = guarded(&target, || panic!("broken page")).err().unwrap();
        assert_eq!(err, LoadError { url: "https://x.test/a".to_owned(), message: LOAD_PANIC.to_owned() });
        let failed = LoadError { url: "u".to_owned(), message: "m".to_owned() };
        assert_eq!(guarded(&target, || Err(failed.clone())).err(), Some(failed));
    }

    const A: &str = "https://x.test/a.png";
    const B: &str = "https://x.test/b.png";
    const C: &str = "https://x.test/c.png";

    pub(crate) fn test_fonts() -> Fonts {
        Fonts::from_static(&[testfont::test()], "Test")
    }

    /// The page `html` from `https://x.test/` shown as generation 2: laid out, painted, its images requested.
    fn shown(html: &str, fonts: &mut Fonts) -> Shown {
        let base = Url::parse("https://x.test/").unwrap();
        let mut page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
        page.layout(fonts);
        page.paint(fonts);
        let mut scroll = Scroll::new();
        scroll.set_extent(page.content_height(), Device::DESKTOP.height);
        let _ = page.image_requests(scroll.y());
        Shown { generation: 2, name: "t".into(), error: None, net_ms: None, page, js: None, client: Client::new(), scroll, frame: None, ride: None, refresh: None }
    }

    fn probed(generation: u64, key: &str, width: u32, height: u32) -> ImageEvent {
        ImageEvent::Probed { generation, key: Arc::from(key), probe: Probe::Ready { width, height } }
    }

    fn decoded(generation: u64, key: &str, width: u32, height: u32) -> ImageEvent {
        let bitmap = Bitmap::new(width, height, Arc::from(vec![0u8; (width * height * 4) as usize])).unwrap();
        ImageEvent::Decoded { generation, key: Arc::from(key), bitmap }
    }

    #[test]
    fn a_page_that_comes_back_unpainted_stays_where_it_was() {
        let mut fonts = test_fonts();
        let mut s = shown("<div style=\"height:5000px\"></div>", &mut fonts);
        let view = Device::DESKTOP.height;
        s.scroll.to(3000.0);
        s.page.layout(&mut fonts);
        assert_eq!(came_back(s.scroll, &s.page, view).y(), 3000.0);
        // Painted, its height counts: here it got shorter.
        let short = shown("<div style=\"height:2000px\"></div>", &mut fonts);
        assert_eq!(came_back(s.scroll, &short.page, view).y(), short.page.content_height() - view);
    }

    #[test]
    fn image_event_of_old_page_is_ignored() {
        let mut fonts = test_fonts();
        let mut s = shown("<img src=a.png>", &mut fonts);
        let (mut bitmaps, mut pending) = (DecodedCache::new(DECODED_BUDGET), Update::None);
        assert!(!apply_image_event(&mut s, 2, probed(1, A, 40, 30), &mut bitmaps, &mut pending));
        assert!(!apply_image_event(&mut s, 2, decoded(1, A, 40, 30), &mut bitmaps, &mut pending));
        let broken = ImageEvent::Probed { generation: 3, key: Arc::from(A), probe: Probe::Broken };
        assert!(!apply_image_event(&mut s, 2, broken, &mut bitmaps, &mut pending));
        assert_eq!(pending, Update::None);
        assert_eq!(bitmaps.size_of(A), None);
        let stats = s.page.image_stats();
        assert_eq!((stats.requested, stats.ready, stats.broken), (1, 0, 0));
    }

    #[test]
    fn probed_marks_relayout_and_decoded_fills_the_cache() {
        let mut fonts = test_fonts();
        let mut s = shown("<img src=b.png width=10 height=10><img src=a.png>", &mut fonts);
        let (mut bitmaps, mut pending) = (DecodedCache::new(DECODED_BUDGET), Update::None);
        // Both sizes fixed: a repaint is enough.
        assert!(apply_image_event(&mut s, 2, probed(2, B, 20, 20), &mut bitmaps, &mut pending));
        assert_eq!(pending, Update::Repaint);
        assert!(apply_image_event(&mut s, 2, probed(2, A, 40, 30), &mut bitmaps, &mut pending));
        assert_eq!(pending, Update::Relayout);
        // A later repaint does not lower a relayout.
        let again = ImageEvent::Probed { generation: 2, key: Arc::from(B), probe: Probe::Broken };
        apply_image_event(&mut s, 2, again, &mut bitmaps, &mut pending);
        assert_eq!(pending, Update::Relayout);
        assert_eq!(s.page.image_stats().ready, 1);
        assert!(apply_image_event(&mut s, 2, decoded(2, A, 40, 30), &mut bitmaps, &mut pending));
        assert_eq!(bitmaps.size_of(A), Some((40, 30)));
        apply_pending(&mut s, &mut pending, Device::DESKTOP, &mut fonts);
        assert_eq!(pending, Update::None);
        // A decode that fails after the header was read reports the image broken: its box changes again.
        let failed = ImageEvent::Probed { generation: 2, key: Arc::from(A), probe: Probe::Broken };
        assert!(apply_image_event(&mut s, 2, failed, &mut bitmaps, &mut pending));
        assert_eq!(pending, Update::Relayout);
        apply_pending(&mut s, &mut pending, Device::DESKTOP, &mut fonts);
        assert!(s.page.wanted_sizes(1.0).is_empty());
    }

    #[test]
    fn relayout_keeps_the_scroll_position() {
        let mut fonts = test_fonts();
        let mut s = shown("<img src=a.png><div style=\"height:3000px\"></div>", &mut fonts);
        let before = s.page.content_height();
        assert!(before >= 3000.0, "{before}");
        assert!(s.scroll.to(1000.0));
        let (mut bitmaps, mut pending) = (DecodedCache::new(DECODED_BUDGET), Update::None);
        assert!(apply_image_event(&mut s, 2, probed(2, A, 400, 400), &mut bitmaps, &mut pending));
        apply_pending(&mut s, &mut pending, Device::DESKTOP, &mut fonts);
        assert!(s.page.content_height() > before + 350.0, "{} {before}", s.page.content_height());
        assert_eq!(s.scroll.y(), 1000.0);
        // The scroll range follows the new height.
        assert!(s.scroll.to(f32::MAX));
        assert_eq!(s.scroll.y(), s.page.content_height() - Device::DESKTOP.height);
    }

    #[test]
    fn pending_relayout_runs_once() {
        let mut fonts = test_fonts();
        let mut s = shown("<img src=a.png><img src=b.png><img src=c.png>", &mut fonts);
        let count = s.page.layout_count;
        let (mut bitmaps, mut pending) = (DecodedCache::new(DECODED_BUDGET), Update::None);
        for key in [A, B, C] {
            assert!(apply_image_event(&mut s, 2, probed(2, key, 20, 20), &mut bitmaps, &mut pending));
        }
        apply_pending(&mut s, &mut pending, Device::DESKTOP, &mut fonts);
        assert_eq!(s.page.layout_count, count + 1);
        apply_pending(&mut s, &mut pending, Device::DESKTOP, &mut fonts);
        assert_eq!(s.page.layout_count, count + 1);
        assert_eq!(s.page.wanted_sizes(1.0).len(), 3);
    }

    #[test]
    fn decodes_only_what_is_missing_or_too_small_and_not_on_its_way() {
        let mut bitmaps = DecodedCache::new(DECODED_BUDGET);
        let mut decoding = HashMap::new();
        let wanted = |w| vec![(Arc::<str>::from(A), w, 20), (Arc::<str>::from(B), 10, 10)];
        let asked = decodes_wanted(wanted(20), &bitmaps, &mut decoding, DECODED_BUDGET);
        assert_eq!(asked, wanted(20));
        // On their way: not asked again.
        assert!(decodes_wanted(wanted(20), &bitmaps, &mut decoding, DECODED_BUDGET).is_empty());
        // A new size while on the way is asked for.
        assert_eq!(decodes_wanted(wanted(30), &bitmaps, &mut decoding, DECODED_BUDGET), vec![(Arc::from(A), 30, 20)]);
        decoding.clear();
        for event in [decoded(2, A, 30, 20), decoded(2, B, 10, 10)] {
            let ImageEvent::Decoded { key, bitmap, .. } = event else { unreachable!() };
            bitmaps.insert(key, bitmap);
        }
        // Large enough (also larger than needed): nothing to do; too small: decoded again.
        assert!(decodes_wanted(wanted(20), &bitmaps, &mut decoding, DECODED_BUDGET).is_empty());
        assert!(decodes_wanted(wanted(30), &bitmaps, &mut decoding, DECODED_BUDGET).is_empty());
        assert_eq!(decodes_wanted(wanted(40), &bitmaps, &mut decoding, DECODED_BUDGET), vec![(Arc::from(A), 40, 20)]);
    }

    #[test]
    fn what_is_on_screen_is_decoded_though_what_is_near_fills_the_budget() {
        let budget = 1000;
        let mut bitmaps = DecodedCache::new(budget);
        let mut decoding = HashMap::new();
        for key in [A, B] {
            let ImageEvent::Decoded { key, bitmap, .. } = decoded(2, key, 10, 10) else { unreachable!() };
            bitmaps.insert(key, bitmap);
        }
        let of = |keys: &[&str]| keys.iter().map(|&k| (Arc::<str>::from(k), 10, 10)).collect::<Vec<_>>();
        assert_eq!(decodes_near(of(&[C]), of(&[A, B, C]), &bitmaps, &mut decoding, budget), of(&[C]));
        // With room for all, the visible ones are asked for first, and none twice.
        decoding.clear();
        let bitmaps = DecodedCache::new(DECODED_BUDGET);
        assert_eq!(decodes_near(of(&[C]), of(&[A, B, C]), &bitmaps, &mut decoding, DECODED_BUDGET), of(&[C, A, B]));
    }

    #[test]
    fn decodes_stop_at_the_budget_so_nothing_is_evicted_and_decoded_again() {
        // Three wanted bitmaps of 400 bytes each; the cache holds 1000 bytes.
        let budget = 1000;
        let mut bitmaps = DecodedCache::new(budget);
        let mut decoding = HashMap::new();
        let wanted = || [A, B, C].map(|k| (Arc::<str>::from(k), 10, 10)).to_vec();
        let asked = decodes_wanted(wanted(), &bitmaps, &mut decoding, budget);
        assert_eq!(asked, wanted()[..2]);
        // The ones on their way count too: nothing more while they decode.
        assert!(decodes_wanted(wanted(), &bitmaps, &mut decoding, budget).is_empty());
        for (key, w, h) in asked {
            let ImageEvent::Decoded { key, bitmap, .. } = decoded(2, &key, w, h) else { unreachable!() };
            decoding.remove(&key);
            bitmaps.insert(key, bitmap);
        }
        // Both stay cached and the next round asks for nothing: no evict / decode again loop.
        assert!(decodes_wanted(wanted(), &bitmaps, &mut decoding, budget).is_empty());
        assert_eq!((bitmaps.size_of(A), bitmaps.size_of(B)), (Some((10, 10)), Some((10, 10))));
        // Scrolled on: A is out of range, so C fits.
        let later = vec![(Arc::<str>::from(B), 10, 10), (Arc::<str>::from(C), 10, 10)];
        assert_eq!(decodes_wanted(later, &bitmaps, &mut decoding, budget), vec![(Arc::from(C), 10, 10)]);
    }
}
