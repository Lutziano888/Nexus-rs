//! The scripts that do not stand in the way of a page's first picture (`defer`, `async` and modules), fetched while the
//! page is shown already: a [`Plan`] says what is wanted, threads of the loader fill a [`Feed`] with it, and
//! [`crate::Page::finish_scripts`] takes out what has come.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;

use nexus_js::ImportMap;
use url::Url;

use crate::ResourceLoader;

/// What a [`Plan`] asks for.
#[derive(Clone, Debug)]
pub(crate) enum Wanted {
    /// The classic script of an element (its arena index).
    Script { node: usize, url: Url },
    /// A module script with all it imports: its name in [`nexus_js::ModuleSet::entries`] and the modules it starts from.
    Module { key: String, roots: Vec<Url> },
}

/// The files of a page that its first picture does not wait for, in document order.
#[derive(Default)]
pub struct Plan {
    pub(crate) wanted: VecDeque<Wanted>,
    pub(crate) map: ImportMap,
    /// Also what `import()` names is fetched before a module runs.
    pub(crate) dynamic: bool,
}

impl Plan {
    pub(crate) fn modules(&self) -> impl Iterator<Item = &str> {
        self.wanted.iter().filter_map(|w| match w {
            Wanted::Module { key, .. } => Some(key.as_str()),
            Wanted::Script { .. } => None,
        })
    }
}

/// What came since somebody looked.
#[derive(Default)]
pub(crate) struct Arrived {
    /// The element of each script and its text; `None`: it could not be fetched.
    pub scripts: Vec<(usize, Option<String>)>,
    /// Module scripts that are here with all they import, as far as that can be had.
    pub modules: Vec<String>,
    /// The text of those modules by address.
    pub sources: HashMap<String, String>,
    /// Modules that could not be fetched.
    pub missing: Vec<String>,
}

impl Arrived {
    fn is_empty(&self) -> bool {
        self.scripts.is_empty() && self.modules.is_empty()
    }
}

/// Called when something came into an empty [`Feed`].
pub type Wake = Box<dyn Fn() + Send>;

/// Where the files of a [`Plan`] arrive. The page holds it; when the page is gone, nothing more is fetched for it.
pub struct Feed {
    arrived: Mutex<Arrived>,
    came: Condvar,
    wake: Mutex<Wake>,
}

impl Feed {
    pub(crate) fn new(wake: Wake) -> Arc<Feed> {
        Arc::new(Feed { arrived: Mutex::default(), came: Condvar::new(), wake: Mutex::new(wake) })
    }

    fn lock(&self) -> MutexGuard<'_, Arrived> {
        self.arrived.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(&self, fill: impl FnOnce(&mut Arrived)) {
        let first = {
            let mut a = self.lock();
            let first = a.is_empty();
            fill(&mut a);
            first
        };
        self.came.notify_all();
        if first {
            (self.wake.lock().unwrap_or_else(|e| e.into_inner()))();
        }
    }

    /// Takes out what has come; the next arrival wakes again.
    pub(crate) fn take(&self) -> Arrived {
        std::mem::take(&mut *self.lock())
    }

    /// Like [`Feed::take`], after waiting up to `most` for something to come.
    pub(crate) fn wait(&self, most: Duration) -> Arrived {
        let (mut a, _) = self.came.wait_timeout_while(self.lock(), most, |a| a.is_empty()).unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *a)
    }
}

/// Reports a wanted file as missing when dropped unfinished (a thread that panicked must not hold up `load` for good).
struct Owed<'a> {
    feed: &'a Weak<Feed>,
    wanted: Option<Wanted>,
}

impl Drop for Owed<'_> {
    fn drop(&mut self) {
        let (Some(wanted), Some(feed)) = (self.wanted.take(), self.feed.upgrade()) else { return };
        feed.put(|a| match wanted {
            Wanted::Script { node, .. } => a.scripts.push((node, None)),
            Wanted::Module { key, roots } => {
                a.modules.push(key);
                a.missing.extend(roots.into_iter().map(String::from));
            }
        });
    }
}

/// Fetches what `plan` still wants through `loader`, one after the other; several threads may share a plan. Ends early
/// when nobody holds the feed any more.
pub(crate) fn work(plan: &Mutex<Plan>, feed: &Weak<Feed>, loader: &dyn ResourceLoader) {
    let next = || {
        let mut p = plan.lock().unwrap_or_else(|e| e.into_inner());
        let wanted = p.wanted.pop_front()?;
        Some((wanted, p.map.clone(), p.dynamic))
    };
    while feed.strong_count() > 0 {
        let Some((wanted, map, dynamic)) = next() else { return };
        let mut owed = Owed { feed, wanted: Some(wanted.clone()) };
        match wanted {
            Wanted::Script { node, url } => {
                let text = loader.load_script(&url).map(|bytes| nexus_net::text_of_slice(&bytes));
                let Some(feed) = feed.upgrade() else { return };
                feed.put(|a| a.scripts.push((node, text)));
            }
            Wanted::Module { key, roots } => {
                let mut graph = Graph::default();
                graph.fetch(roots, &map, dynamic, loader, &|| feed.strong_count() > 0);
                let Some(feed) = feed.upgrade() else { return };
                feed.put(|a| {
                    a.sources.extend(graph.sources);
                    a.missing.extend(graph.missing);
                    a.modules.push(key);
                });
            }
        }
        owed.wanted = None;
    }
}

/// Modules fetched per page.
const MAX_MODULES: usize = 2000;

/// Modules with all they import.
#[derive(Default)]
pub(crate) struct Graph {
    pub sources: HashMap<String, String>,
    pub missing: HashSet<String>,
}

impl Graph {
    /// Fetches `roots` and what they import, level by level, as long as somebody `cares`. With `dynamic` what `import()`
    /// names counts too.
    pub fn fetch(&mut self, roots: Vec<Url>, map: &ImportMap, dynamic: bool, loader: &dyn ResourceLoader, cares: &dyn Fn() -> bool) {
        let report = std::env::var_os("NEXUS_JS_CONSOLE").is_some();
        let mut queue = roots;
        while !queue.is_empty() && self.sources.len() < MAX_MODULES && cares() {
            let batch: Vec<Url> = std::mem::take(&mut queue).into_iter().filter(|u| !self.known(u)).collect();
            loader.prefetch_scripts(&batch);
            for url in batch {
                if self.known(&url) {
                    continue;
                }
                let Some(bytes) = loader.load_script(&url) else {
                    if report {
                        eprintln!("load: module NOT loaded {url}");
                    }
                    self.missing.insert(url.into());
                    continue;
                };
                let text = nexus_net::text_of_slice(&bytes);
                if report {
                    eprintln!("load: module {url} ({} bytes)", bytes.len());
                }
                if !url.path().ends_with(".json") {
                    queue.extend(imports(&text, dynamic).iter().filter_map(|spec| map.resolve(spec, Some(&url))));
                }
                self.sources.insert(url.into(), text);
            }
        }
    }

    fn known(&self, url: &Url) -> bool {
        self.sources.contains_key(url.as_str()) || self.missing.contains(url.as_str())
    }
}

/// What a module names that is to be fetched before it runs.
pub(crate) fn imports(text: &str, dynamic: bool) -> Vec<String> {
    if dynamic { nexus_js::import_specifiers(text) } else { nexus_js::static_imports(text) }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use crate::MapLoader;

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    fn files() -> MapLoader {
        MapLoader(
            [("https://a.test/m.js", "import './n.js'; import './gone.js'"), ("https://a.test/n.js", "import './m.js'"), ("https://a.test/s.js", "1")]
                .map(|(k, v)| (k.to_owned(), v.as_bytes().to_vec()))
                .into(),
        )
    }

    fn plan() -> Mutex<Plan> {
        Mutex::new(Plan {
            wanted: [
                Wanted::Script { node: 3, url: url("https://a.test/s.js") },
                Wanted::Script { node: 4, url: url("https://a.test/no.js") },
                Wanted::Module { key: "https://a.test/m.js".into(), roots: vec![url("https://a.test/m.js")] },
            ]
            .into(),
            ..Plan::default()
        })
    }

    #[test]
    fn a_feed_wakes_once_until_somebody_looks() {
        static WOKEN: AtomicUsize = AtomicUsize::new(0);
        let feed = Feed::new(Box::new(|| {
            WOKEN.fetch_add(1, Ordering::SeqCst);
        }));
        work(&plan(), &Arc::downgrade(&feed), &files());
        assert_eq!(WOKEN.load(Ordering::SeqCst), 1);
        let a = feed.take();
        assert_eq!(a.scripts, [(3, Some("1".to_owned())), (4, None)]);
        assert_eq!(a.modules, ["https://a.test/m.js"]);
        assert_eq!(a.sources.len(), 2);
        assert_eq!(a.missing, ["https://a.test/gone.js"]);
        work(&plan(), &Arc::downgrade(&feed), &files());
        assert_eq!(WOKEN.load(Ordering::SeqCst), 2);
    }

    /// The page was left: nothing more is fetched for it.
    #[test]
    fn without_a_page_nothing_is_fetched() {
        struct Never;
        impl ResourceLoader for Never {
            fn load(&self, url: &Url) -> Option<Vec<u8>> {
                panic!("{url} was fetched")
            }
        }
        let plan = plan();
        let gone = Arc::downgrade(&Feed::new(Box::new(|| ())));
        work(&plan, &gone, &Never);
        assert_eq!(plan.lock().unwrap().wanted.len(), 3);
    }

    #[test]
    fn what_a_thread_that_panicked_had_to_bring_is_missing() {
        struct Breaks;
        impl ResourceLoader for Breaks {
            fn load(&self, _: &Url) -> Option<Vec<u8>> {
                panic!("expected by the test")
            }
        }
        let (plan, feed) = (plan(), Feed::new(Box::new(|| ())));
        for _ in 0..3 {
            let weak = Arc::downgrade(&feed);
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&plan, &weak, &Breaks))).is_err());
        }
        let a = feed.take();
        assert_eq!((a.scripts, a.modules.len(), a.missing.len()), (vec![(3, None), (4, None)], 1, 1));
    }
}
