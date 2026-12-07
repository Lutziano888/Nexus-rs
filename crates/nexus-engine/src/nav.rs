//! Navigation as pure state: address input, history, link rules and the session that turns user
//! actions into [`Action`]s for the window to execute.

use url::Url;

use crate::load::Target;

/// Search engine used for input that is not an address.
const SEARCH: &str = "https://html.duckduckgo.com/html/";

/// The search page for `query`.
pub fn search_url(query: &str) -> Url {
    let mut url = Url::parse(SEARCH).expect("constant URL");
    url.query_pairs_mut().append_pair("q", query);
    url
}

/// `url` without its fragment, and the fragment.
pub fn split_fragment(url: &Url) -> (Url, Option<String>) {
    let mut bare = url.clone();
    bare.set_fragment(None);
    (bare, url.fragment().map(str::to_owned))
}

/// True if `target` has a fragment and equals `doc_url` otherwise.
pub fn fragment_only(doc_url: &Url, target: &Url) -> bool {
    target.fragment().is_some() && split_fragment(doc_url).0 == split_fragment(target).0
}

/// Whether a link to `target` on a page loaded from `load_url` may be followed: `http` and `https`; `file` only
/// from a `file` page.
pub fn link_allowed(load_url: &Url, target: &Url) -> bool {
    match target.scheme() {
        "http" | "https" => true,
        "file" => load_url.scheme() == "file",
        _ => false,
    }
}

/// A `file:` URL as a file target, other URLs (without fragment) as URL targets; `None` for a `file:` URL that
/// is no local path.
fn target_of(url: Url) -> Option<Target> {
    if url.scheme() == "file" {
        return url.to_file_path().ok().map(Target::File);
    }
    Some(Target::Url(url))
}

/// `D:\…`, `D:/…` or `\\server\…`.
fn is_windows_path(s: &str) -> bool {
    let b = s.as_bytes();
    (b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
        || s.starts_with("\\\\")
}

/// Interprets what was typed in the address bar (design §6.4): the target and its fragment; `None` for empty
/// input.
pub fn interpret_input(input: &str) -> Option<(Target, Option<String>)> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if is_windows_path(input) {
        return Some((Target::File(input.into()), None));
    }
    if let Ok(url) = Url::parse(input) {
        if matches!(url.scheme(), "http" | "https" | "file") {
            let (bare, fragment) = split_fragment(&url);
            if let Some(target) = target_of(bare) {
                return Some((target, fragment));
            }
        }
    }
    if !input.chars().any(char::is_whitespace) {
        if let Ok(url) = Url::parse(&format!("https://{input}")) {
            let is_address = url.port().is_some()
                || match url.host() {
                    Some(url::Host::Domain(d)) => d.contains('.') || d == "localhost",
                    Some(_) => true,
                    None => false,
                };
            if is_address {
                let (bare, fragment) = split_fragment(&url);
                return Some((Target::Url(bare), fragment));
            }
        }
    }
    Some((Target::Url(search_url(input)), None))
}

/// One place in the history.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub target: Target,
    pub fragment: Option<String>,
    /// Scroll position the page had when it was left.
    pub scroll: f32,
}

/// Visited pages and the position in them.
#[derive(Debug, Default)]
pub struct History {
    entries: Vec<Entry>,
    index: usize,
}

impl History {
    /// Entries kept; the oldest fall away.
    pub const MAX: usize = 100;

    pub fn new() -> History {
        History::default()
    }

    /// Adds a new current entry; the entries after the current one are dropped.
    pub fn push(&mut self, target: Target, fragment: Option<String>) {
        if !self.entries.is_empty() {
            self.entries.truncate(self.index + 1);
        }
        self.entries.push(Entry { target, fragment, scroll: 0.0 });
        if self.entries.len() > History::MAX {
            self.entries.remove(0);
        }
        self.index = self.entries.len() - 1;
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.index)
    }

    /// Remembers the scroll position of the current entry.
    pub fn set_scroll(&mut self, y: f32) {
        if let Some(e) = self.entries.get_mut(self.index) {
            e.scroll = y;
        }
    }

    /// Moves one entry back and returns it; `None` (and no move) at the oldest.
    pub fn back(&mut self) -> Option<&Entry> {
        if !self.can_back() {
            return None;
        }
        self.index -= 1;
        self.current()
    }

    /// Moves one entry forward and returns it; `None` (and no move) at the newest.
    pub fn forward(&mut self) -> Option<&Entry> {
        if !self.can_forward() {
            return None;
        }
        self.index += 1;
        self.current()
    }

    pub fn can_back(&self) -> bool {
        self.index > 0
    }

    pub fn can_forward(&self) -> bool {
        self.index + 1 < self.entries.len()
    }
}

/// Numbers loads so that only the latest one is accepted.
#[derive(Debug, Default)]
pub struct Navigator {
    latest: u64,
}

impl Navigator {
    pub fn new() -> Navigator {
        Navigator::default()
    }

    /// Starts a load; earlier ones become stale.
    pub fn start(&mut self) -> u64 {
        self.latest += 1;
        self.latest
    }

    pub fn accept(&self, generation: u64) -> bool {
        generation == self.latest
    }
}

/// What the window has to do after a navigation event.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Load `target`; report the result with `generation`.
    Load { generation: u64, target: Target },
    ScrollTo(f32),
    ScrollToAnchor(String),
}

/// The page on display.
#[derive(Debug)]
struct Shown {
    target: Target,
    load_url: Url,
    doc_url: Url,
}

/// The whole navigation logic of a window: history, load numbering and what is displayed.
#[derive(Debug, Default)]
pub struct Session {
    history: History,
    navigator: Navigator,
    shown: Option<Shown>,
    /// The target being loaded, while a load runs.
    pending: Option<Target>,
    /// The running load comes from back/forward (restores the scroll position).
    from_history: bool,
}

/// The URL text of a target.
fn target_text(target: &Target) -> String {
    match target {
        Target::Url(url) => url.as_str().to_owned(),
        Target::File(path) => std::path::absolute(path)
            .ok()
            .and_then(|p| Url::from_file_path(p).ok())
            .map_or_else(|| path.display().to_string(), |u| u.into()),
    }
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Navigates to a new `target`. `scroll_y` is the scroll position of the page being left.
    pub fn open(&mut self, target: Target, fragment: Option<String>, scroll_y: f32) -> Vec<Action> {
        self.remember_scroll(scroll_y);
        self.history.push(target.clone(), fragment);
        self.start_load(target, false)
    }

    /// Follows a link clicked on the displayed page; nothing for a link that is not allowed.
    pub fn link(&mut self, url: &Url, scroll_y: f32) -> Vec<Action> {
        let Some(shown) = &self.shown else { return Vec::new() };
        if !link_allowed(&shown.load_url, url) {
            return Vec::new();
        }
        if fragment_only(&shown.doc_url, url) {
            let target = shown.target.clone();
            let fragment = url.fragment().unwrap_or_default().to_owned();
            self.remember_scroll(scroll_y);
            self.history.push(target, Some(fragment.clone()));
            self.cancel_load();
            return vec![Action::ScrollToAnchor(fragment)];
        }
        let (bare, fragment) = split_fragment(url);
        match target_of(bare) {
            Some(target) => self.open(target, fragment, scroll_y),
            None => Vec::new(),
        }
    }

    pub fn back(&mut self, scroll_y: f32) -> Vec<Action> {
        if !self.history.can_back() {
            return Vec::new();
        }
        self.remember_scroll(scroll_y);
        let entry = self.history.back().cloned();
        self.go_to(entry)
    }

    pub fn forward(&mut self, scroll_y: f32) -> Vec<Action> {
        if !self.history.can_forward() {
            return Vec::new();
        }
        self.remember_scroll(scroll_y);
        let entry = self.history.forward().cloned();
        self.go_to(entry)
    }

    /// A load finished: `load_url` is where the page came from, `doc_url` what its links resolve against.
    /// `None` for a stale result.
    pub fn loaded(&mut self, generation: u64, load_url: Url, doc_url: Url) -> Option<Vec<Action>> {
        if !self.navigator.accept(generation) {
            return None;
        }
        let pending = self.pending.take()?;
        let (load_url, _) = split_fragment(&load_url);
        // After a redirect the entry holds the final URL.
        let target = match pending {
            Target::Url(_) => Target::Url(load_url.clone()),
            file => file,
        };
        self.shown = Some(Shown { target: target.clone(), load_url, doc_url });
        let from_history = std::mem::take(&mut self.from_history);
        let entry = self.history.entries.get_mut(self.history.index)?;
        entry.target = target;
        Some(vec![match (&entry.fragment, from_history) {
            (_, true) => Action::ScrollTo(entry.scroll),
            (Some(fragment), false) => Action::ScrollToAnchor(fragment.clone()),
            (None, false) => Action::ScrollTo(0.0),
        }])
    }

    /// The text for the address bar: the loaded URL of the displayed page plus the fragment of the current entry;
    /// while loading, the requested target.
    pub fn bar_text(&self) -> String {
        let mut text = match (&self.pending, &self.shown) {
            (Some(target), _) => target_text(target),
            (None, Some(shown)) => shown.load_url.as_str().to_owned(),
            (None, None) => return String::new(),
        };
        if let Some(fragment) = self.history.current().and_then(|e| e.fragment.as_deref()) {
            text.push('#');
            text.push_str(fragment);
        }
        text
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    pub fn can_back(&self) -> bool {
        self.history.can_back()
    }

    pub fn can_forward(&self) -> bool {
        self.history.can_forward()
    }

    /// While a load runs, `scroll_y` belongs to the page still on display, not to the current entry.
    fn remember_scroll(&mut self, scroll_y: f32) {
        if self.pending.is_none() {
            self.history.set_scroll(scroll_y);
        }
    }

    fn start_load(&mut self, target: Target, from_history: bool) -> Vec<Action> {
        let generation = self.navigator.start();
        self.pending = Some(target.clone());
        self.from_history = from_history;
        vec![Action::Load { generation, target }]
    }

    /// Abandons a running load: its result becomes stale and the displayed page stays.
    fn cancel_load(&mut self) {
        if self.pending.take().is_some() {
            self.navigator.start();
        }
        self.from_history = false;
    }

    fn go_to(&mut self, entry: Option<Entry>) -> Vec<Action> {
        let Some(entry) = entry else { return Vec::new() };
        if self.shown.as_ref().is_some_and(|s| s.target == entry.target) {
            self.cancel_load();
            return vec![Action::ScrollTo(entry.scroll)];
        }
        self.start_load(entry.target, true)
    }
}
