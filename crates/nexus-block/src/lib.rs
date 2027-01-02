//! Leaves advertising out: a [`Blocker`] knows the rules of the usual filter lists and answers for the pages of a
//! [`nexus_net::Client`] (see [`nexus_net::Gate`]). Which requests, elements and data are advertising is only in the
//! lists and in `own.txt`; no code here is about a site. The lists are not part of the browser: `lists.rs` fetches them.
//!
//! Rules that would get past a protection (the `trusted-…` scriptlets and those that rewrite scripts) are not
//! supported, see `scriptlets.rs`.

use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex, RwLock};

use adblock::lists::{FilterSet, ParseOptions};
use adblock::request::Request;
use adblock::Engine;
use nexus_net::{Answer, Extras, From, Gate, What};
use url::Url;

mod lists;
mod scriptlets;

pub use lists::{keep_current, LISTS};

/// What the user chose: whether advertising is left out, and the sites where it is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub on: bool,
    /// Host names without `www.`.
    pub except: BTreeSet<String>,
}

impl Default for Choice {
    fn default() -> Choice {
        Choice { on: true, except: BTreeSet::new() }
    }
}

impl Choice {
    /// Reads what [`Choice::text`] wrote; lines that make no sense are left out.
    pub fn read(text: &str) -> Choice {
        let mut choice = Choice::default();
        for line in text.lines().map(str::trim) {
            match line.split_once(' ') {
                None if line == "off" => choice.on = false,
                Some(("except", site)) if !site.trim().is_empty() => {
                    choice.except.insert(site.trim().to_owned());
                }
                _ => {}
            }
        }
        choice
    }

    /// One line per choice that differs from the default; empty if none does.
    pub fn text(&self) -> String {
        let off = if self.on { "" } else { "off\n" };
        self.except.iter().fold(off.to_owned(), |text, site| text + "except " + site + "\n")
    }

    /// Whether advertising is left out on the page at `url`.
    pub fn applies(&self, url: &Url) -> bool {
        self.on && site_of(url).is_none_or(|site| !self.except.contains(&site))
    }
}

/// The name a page is excepted by: its host without `www.`; `None` for what does not come from the web.
pub fn site_of(url: &Url) -> Option<String> {
    let host = url.host_str().filter(|_| matches!(url.scheme(), "http" | "https"))?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_owned())
}

#[derive(Default)]
enum Rules {
    /// Those of the last time are still being read.
    #[default]
    Reading,
    /// There are none yet.
    None,
    Ready(Arc<Engine>),
}

#[derive(Default)]
pub struct Blocker {
    rules: Mutex<Rules>,
    read: Condvar,
    choice: RwLock<Choice>,
}

impl Blocker {
    /// Pages wait for the rules until [`Blocker::set`] or [`Blocker::set_none`] is called.
    pub fn new(choice: Choice) -> Blocker {
        Blocker { choice: RwLock::new(choice), ..Blocker::default() }
    }

    /// A blocker with the rules of `lists`, for tests.
    pub fn with_lists(lists: &[&str]) -> Blocker {
        let blocker = Blocker::default();
        blocker.set(engine(lists.iter().map(|&l| l.to_owned())));
        blocker
    }

    pub(crate) fn set(&self, engine: Engine) {
        self.put(Rules::Ready(Arc::new(engine)));
    }

    pub(crate) fn set_none(&self) {
        self.put(Rules::None);
    }

    fn put(&self, rules: Rules) {
        *self.rules.lock().unwrap_or_else(|e| e.into_inner()) = rules;
        self.read.notify_all();
    }

    pub fn choice(&self) -> Choice {
        self.choice.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn choose(&self, choice: Choice) {
        *self.choice.write().unwrap_or_else(|e| e.into_inner()) = choice;
    }

    /// The rules, if they apply to the page. Waits for those of the last time: they take a few milliseconds to read, and
    /// the first page is asked for at the same moment.
    fn engine_for(&self, from: From) -> Option<Arc<Engine>> {
        if !matches!(from.top.scheme(), "http" | "https") || !self.choice.read().unwrap_or_else(|e| e.into_inner()).applies(from.top) {
            return None;
        }
        let rules = self.rules.lock().unwrap_or_else(|e| e.into_inner());
        let rules = self.read.wait_while(rules, |r| matches!(r, Rules::Reading)).unwrap_or_else(|e| e.into_inner());
        match &*rules {
            Rules::Ready(engine) => Some(engine.clone()),
            _ => None,
        }
    }
}

impl Gate for Blocker {
    fn ask(&self, from: From, url: &Url, what: What) -> Answer {
        if !matches!(url.scheme(), "http" | "https") {
            return Answer::Go;
        }
        let Some(engine) = self.engine_for(from) else { return Answer::Go };
        let kind = match what {
            What::Frame => "subdocument",
            What::Script => "script",
            What::Stylesheet => "stylesheet",
            What::Image => "image",
            What::Media => "media",
            What::Fetch => "xmlhttprequest",
        };
        let Ok(request) = Request::new(url.as_str(), from.document.as_str(), kind, "GET") else { return Answer::Go };
        let found = engine.check_network_request(&request);
        if found.filter.is_none() || found.exception.is_some() && !found.important {
            return Answer::Go;
        }
        found.redirect.as_deref().and_then(instead).unwrap_or(Answer::Stop)
    }

    fn extras(&self, from: From) -> Extras {
        let Some(engine) = self.engine_for(from) else { return Extras::default() };
        let found = engine.url_cosmetic_resources(from.document.as_str());
        let mut hide: Vec<_> = found.hide_selectors.iter().map(String::as_str).collect();
        hide.sort_unstable();
        Extras { css: hiding(&hide), script: scriptlets::wrap(&found.injected_script), by_name: !found.generichide }
    }

    fn hidden_names(&self, from: From, classes: &[&str], ids: &[&str]) -> String {
        let Some(engine) = self.engine_for(from) else { return String::new() };
        let page = engine.url_cosmetic_resources(from.document.as_str());
        if page.generichide {
            return String::new();
        }
        let mut hide = engine.hidden_class_id_selectors(classes, ids, &page.exceptions);
        hide.sort_unstable();
        hide.dedup();
        hiding(&hide.iter().map(String::as_str).collect::<Vec<_>>())
    }
}

/// A rule of its own for each selector: one that cannot be read takes no other along.
fn hiding(selectors: &[&str]) -> String {
    let mut css = String::new();
    for s in selectors {
        css.push_str(s);
        css.push_str("{display:none!important}\n");
    }
    css
}

/// The `data:` address a rule names in place of the file.
fn instead(data: &str) -> Option<Answer> {
    use base64::{engine::general_purpose::STANDARD, Engine as _};
    let (kind, body) = data.strip_prefix("data:")?.split_once(";base64,")?;
    Some(Answer::Instead { content_type: kind.to_owned(), body: STANDARD.decode(body).ok()? })
}

/// Rules that come with the browser.
const OWN: &str = include_str!("own.txt");

/// The rules of `lists` (their texts) and the browser's own, ready to be asked.
fn engine(lists: impl IntoIterator<Item = String>) -> Engine {
    let mut set = FilterSet::new(false);
    for text in lists {
        set.add_filter_list(lists::for_us(&text), ParseOptions::default());
    }
    set.add_filter_list(OWN.to_owned(), ParseOptions::default());
    let mut engine = Engine::new_with_filter_set(set);
    engine.use_resources(scriptlets::resources());
    engine
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_browsers_own_rules_are_there_with_any_list() {
        let blocker = Blocker::with_lists(&["||ads.example^"]);
        let script = |page: &str| {
            let page = Url::parse(page).unwrap();
            blocker.extras(From { top: &page, document: &page }).script
        };
        assert!(script("https://www.youtube.com/watch?v=a").contains("get_watch"));
        assert!(!script("https://example.com/").contains("get_watch"));
    }
}
