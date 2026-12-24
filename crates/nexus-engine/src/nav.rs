//! Navigation as pure state: address input, history, link rules and the session that turns user
//! actions into [`Action`]s for the window to execute.

use url::Url;

use crate::load::Target;

/// The search engine for input that is not an address. Its start page is what a window and a new tab show before anything
/// is opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Search {
    #[default]
    DuckDuckGo,
    Google,
    Yahoo,
}

impl Search {
    pub const ALL: [Search; 3] = [Search::DuckDuckGo, Search::Google, Search::Yahoo];

    pub fn name(self) -> &'static str {
        match self {
            Search::DuckDuckGo => "DuckDuckGo",
            Search::Google => "Google",
            Search::Yahoo => "Yahoo",
        }
    }

    /// The one with this [`Search::name`].
    pub fn named(name: &str) -> Option<Search> {
        Search::ALL.into_iter().find(|s| s.name() == name.trim())
    }

    /// Its start page.
    pub fn home(self) -> &'static str {
        match self {
            Search::DuckDuckGo => "https://start.duckduckgo.com/",
            Search::Google => "https://www.google.com/",
            Search::Yahoo => "https://search.yahoo.com/",
        }
    }

    /// The address its results come from, and the parameter that holds what is looked for.
    fn results(self) -> (&'static str, &'static str) {
        match self {
            Search::DuckDuckGo => (self.home(), "q"),
            Search::Google => ("https://www.google.com/search", "q"),
            Search::Yahoo => ("https://search.yahoo.com/search", "p"),
        }
    }

    /// The search page for `query`.
    pub fn url(self, query: &str) -> Url {
        let (address, name) = self.results();
        let mut url = Url::parse(address).expect("constant URL");
        url.query_pairs_mut().append_pair(name, query);
        url
    }
}

/// The scheme of the pages that are part of the browser. No page of the web can link to them.
pub const OWN: &str = "lazuli";

/// The built-in start page, for who opens it by this address. The address bar is empty there.
pub const START: &str = "lazuli://start";

/// Whether `target` is the built-in start page.
fn is_start(target: &Target) -> bool {
    matches!(target, Target::Url(url) if url.as_str() == START)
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

/// The `content` of a `<meta http-equiv="refresh">`: seconds, then perhaps `;` or `,` and an address with or without
/// `url=` and quotes. `None` when it does not start with a number or the address cannot be resolved.
pub(crate) fn parse_refresh(content: &str, base: Option<&Url>) -> Option<(std::time::Duration, Option<Url>)> {
    /// Longer waits are cut to this: a month.
    const LONGEST: u64 = 30 * 24 * 3600;
    let text = content.trim_start();
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    if digits == 0 && !text.starts_with('.') {
        return None;
    }
    let seconds = if digits == 0 { 0 } else { text[..digits].parse().unwrap_or(LONGEST) };
    let after = std::time::Duration::from_secs(seconds.min(LONGEST));
    let rest = text[digits..].trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let mut address = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ';' || c == ',').trim_end();
    if address.get(..3).is_some_and(|u| u.eq_ignore_ascii_case("url"))
        && let Some(value) = address[3..].trim_start().strip_prefix('=')
    {
        address = value.trim_start();
    }
    if let Some(quote) = address.chars().next().filter(|c| matches!(c, '"' | '\'')) {
        address = address[1..].split(quote).next().unwrap_or("");
    }
    if address.is_empty() {
        return Some((after, None));
    }
    Some((after, Some(base?.join(address).ok()?)))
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
/// input. What is no address goes to `search`.
pub fn interpret_input(input: &str, search: Search) -> Option<(Target, Option<String>)> {
    let input = input.trim();
    if input.is_empty() {
        return None;
    }
    if is_windows_path(input) {
        return Some((Target::File(input.into()), None));
    }
    if let Ok(url) = Url::parse(input) {
        if matches!(url.scheme(), "http" | "https" | "file") || url.scheme() == OWN && url.has_host() {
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
    Some((Target::Url(search.url(input)), None))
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

    /// Drops the current entry and those after it: the entry pushed next takes its place.
    fn leave(&mut self) {
        self.entries.truncate(self.index);
        self.index = self.index.saturating_sub(1);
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

    /// The entry at `i` without moving.
    fn at(&self, i: usize) -> Option<&Entry> {
        self.entries.get(i)
    }

    /// Makes entry `i` the current one (ignored when out of range).
    fn go(&mut self, i: usize) {
        if i < self.entries.len() {
            self.index = i;
        }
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

/// Where a finished load goes in the history.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Slot {
    /// A new entry after the shown one.
    New,
    /// The existing entry with this index (back/forward).
    Index(usize),
}

/// A navigation whose load is running; it is not part of the history until the page is displayed.
#[derive(Debug)]
struct Pending {
    target: Target,
    fragment: Option<String>,
    slot: Slot,
}

/// The whole navigation logic of a window: history, load numbering and what is displayed. The history index
/// always points at the entry of the displayed page.
#[derive(Debug, Default)]
pub struct Session {
    history: History,
    navigator: Navigator,
    shown: Option<Shown>,
    pending: Option<Pending>,
}

/// The URL text of a target.
fn target_text(target: &Target) -> String {
    match target {
        Target::Url(url) | Target::Post { url, .. } => url.as_str().to_owned(),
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

    /// The session of a tab opened in the background: its page is loaded when [`Session::resume`] is called.
    pub fn waiting(target: Target, fragment: Option<String>) -> Session {
        let mut session = Session::new();
        session.history.push(target, fragment);
        session
    }

    /// Navigates to a new `target`. `scroll_y` is the scroll position of the page being left.
    pub fn open(&mut self, target: Target, fragment: Option<String>, scroll_y: f32) -> Vec<Action> {
        self.history.set_scroll(scroll_y);
        self.start_load(Pending { target, fragment, slot: Slot::New })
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
            self.history.set_scroll(scroll_y);
            self.cancel_load();
            self.history.push(target, Some(fragment.clone()));
            return vec![Action::ScrollToAnchor(fragment)];
        }
        let (bare, fragment) = split_fragment(url);
        match target_of(bare) {
            Some(target) => self.open(target, fragment, scroll_y),
            None => Vec::new(),
        }
    }

    /// The displayed page changed its own address without leaving (`history.pushState`): the bar, a reload and the
    /// history show the new one.
    pub fn page_address(&mut self, url: &Url) {
        let Some(shown) = &mut self.shown else { return };
        if !matches!(url.scheme(), "http" | "https") || url.origin() != shown.load_url.origin() {
            return;
        }
        let (bare, fragment) = split_fragment(url);
        if shown.doc_url == shown.load_url {
            shown.doc_url = bare.clone();
        }
        shown.load_url = bare.clone();
        shown.target = Target::Url(bare.clone());
        if let Some(entry) = self.history.entries.get_mut(self.history.index) {
            entry.target = Target::Url(bare);
            entry.fragment = fragment;
        }
    }

    /// The displayed page moves on by itself (`<meta http-equiv="refresh">`): to `url`, or `None` to load it again. The
    /// new page takes its place in the history, so going back does not lead to a page that moves on at once.
    pub fn refresh(&mut self, url: Option<&Url>, scroll_y: f32) -> Vec<Action> {
        let Some(shown) = &self.shown else { return Vec::new() };
        let url = url.unwrap_or(&shown.load_url);
        if !link_allowed(&shown.load_url, url) {
            return Vec::new();
        }
        let (bare, fragment) = split_fragment(url);
        let same = bare == shown.load_url;
        let Some(target) = target_of(bare) else { return Vec::new() };
        self.history.set_scroll(if same { scroll_y } else { 0.0 });
        self.start_load(Pending { target, fragment, slot: Slot::Index(self.history.index) })
    }

    /// Loads the displayed page again, in its place in the history and with its scroll position; while another page
    /// loads, that one starts over.
    pub fn reload(&mut self, scroll_y: f32) -> Vec<Action> {
        if let Some(pending) = self.pending.take() {
            return self.start_load(pending);
        }
        let Some(target) = self.shown.as_ref().map(|s| s.target.clone()) else { return Vec::new() };
        let fragment = self.history.current().and_then(|e| e.fragment.clone());
        self.history.set_scroll(scroll_y);
        self.start_load(Pending { target, fragment, slot: Slot::Index(self.history.index) })
    }

    /// One step back from the entry being loaded, else from the shown one.
    pub fn back(&mut self, scroll_y: f32) -> Vec<Action> {
        match self.can_back() {
            true => self.go_to(self.position() - 1, scroll_y),
            false => Vec::new(),
        }
    }

    /// One step forward from the entry being loaded, else from the shown one.
    pub fn forward(&mut self, scroll_y: f32) -> Vec<Action> {
        match self.can_forward() {
            true => self.go_to(self.position() + 1, scroll_y),
            false => Vec::new(),
        }
    }

    /// Where back and forward step from: the history entry being loaded, else the shown entry. Quick steps thus
    /// add up before the pages arrive.
    fn position(&self) -> usize {
        match &self.pending {
            Some(Pending { slot: Slot::Index(i), .. }) => *i,
            _ => self.history.index,
        }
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
        let target = match pending.target {
            // A `POST` entry is reloaded with `GET`, like a link to the same URL (a browser asks before it repeats
            // the body; Nexus keeps the simpler way).
            Target::Url(_) | Target::Post { .. } => Target::Url(load_url.clone()),
            file => file,
        };
        self.shown = Some(Shown { target: target.clone(), load_url, doc_url });
        let from_history = match pending.slot {
            Slot::New => {
                // The empty start page is no place to go back to.
                if self.history.current().is_some_and(|e| is_start(&e.target)) {
                    self.history.leave();
                }
                self.history.push(target, pending.fragment);
                false
            }
            Slot::Index(i) => {
                self.history.go(i);
                let entry = self.history.entries.get_mut(i)?;
                entry.target = target;
                entry.fragment = pending.fragment;
                true
            }
        };
        let entry = self.history.current()?;
        Some(vec![match (&entry.fragment, from_history) {
            (_, true) => Action::ScrollTo(entry.scroll),
            (Some(fragment), false) => Action::ScrollToAnchor(fragment.clone()),
            (None, false) => Action::ScrollTo(0.0),
        }])
    }

    /// Where the displayed page came from.
    pub fn shown_url(&self) -> Option<&Url> {
        self.shown.as_ref().map(|s| &s.load_url)
    }

    /// The `#part` of the current entry, without the `#`.
    pub fn fragment(&self) -> Option<&str> {
        self.history.current()?.fragment.as_deref()
    }

    /// The text for the address bar: the loaded URL of the displayed page plus the fragment of the current entry;
    /// while loading, the requested target. Empty for the start page.
    pub fn bar_text(&self) -> String {
        let (mut text, fragment) = match (&self.pending, &self.shown) {
            (Some(p), _) => (target_text(&p.target), p.fragment.as_deref()),
            (None, Some(shown)) => {
                (shown.load_url.as_str().to_owned(), self.history.current().and_then(|e| e.fragment.as_deref()))
            }
            // A suspended session still names its current entry.
            (None, None) => match self.history.current() {
                Some(e) => (target_text(&e.target), e.fragment.as_deref()),
                None => return String::new(),
            },
        };
        if text == START {
            return String::new();
        }
        if let Some(fragment) = fragment {
            text.push('#');
            text.push_str(fragment);
        }
        text
    }

    /// The window switches to another tab: remembers the scroll position, drops the displayed page and any running
    /// load. [`Session::resume`] brings the current entry back.
    pub fn suspend(&mut self, scroll_y: f32) {
        if self.shown.is_some() {
            self.history.set_scroll(scroll_y);
        }
        self.cancel_load();
        self.shown = None;
    }

    /// Loads the current history entry again after [`Session::suspend`] (scroll position restored); nothing to do
    /// for an empty history or a page that is on display.
    pub fn resume(&mut self) -> Vec<Action> {
        if self.shown.is_some() || self.pending.is_some() {
            return Vec::new();
        }
        let i = self.history.index;
        let Some(entry) = self.history.at(i).cloned() else { return Vec::new() };
        self.start_load(Pending { target: entry.target, fragment: entry.fragment, slot: Slot::Index(i) })
    }

    pub fn loading(&self) -> bool {
        self.pending.is_some()
    }

    /// The user stops the running load; the displayed page stays. False if there is no page to stay on.
    pub fn stop(&mut self) -> bool {
        self.cancel_load();
        self.shown.is_some()
    }

    pub fn can_back(&self) -> bool {
        self.position() > 0
    }

    pub fn can_forward(&self) -> bool {
        self.position() + 1 < self.history.entries.len()
    }

    fn start_load(&mut self, pending: Pending) -> Vec<Action> {
        let generation = self.navigator.start();
        let target = pending.target.clone();
        self.pending = Some(pending);
        vec![Action::Load { generation, target }]
    }

    /// Abandons a running load: its result becomes stale and the displayed page stays.
    fn cancel_load(&mut self) {
        if self.pending.take().is_some() {
            self.navigator.start();
        }
    }

    /// Back/forward to entry `i`; `scroll_y` belongs to the displayed page, i.e. the current entry.
    fn go_to(&mut self, i: usize, scroll_y: f32) -> Vec<Action> {
        self.history.set_scroll(scroll_y);
        let Some(entry) = self.history.at(i).cloned() else { return Vec::new() };
        if self.shown.as_ref().is_some_and(|s| s.target == entry.target) {
            self.cancel_load();
            self.history.go(i);
            return vec![Action::ScrollTo(entry.scroll)];
        }
        self.start_load(Pending { target: entry.target, fragment: entry.fragment, slot: Slot::Index(i) })
    }
}
