//! The little pictures of the sites on the bookmarks bar. They are taken from the pages while one visits them, only those of
//! sites that have a bookmark, and kept in a folder of the browser's data. Pure but for the files.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use nexus_engine::{Document, Url};
use nexus_image::Bitmap;
use nexus_paint::{Bitmaps, DisplayList, Item};

/// Width and height of a picture in CSS px.
pub const SIDE: f32 = 16.0;
/// A larger file is no little picture.
const MOST: usize = 512 << 10;
/// After this time a site is asked again.
const FRESH: Duration = Duration::from_secs(7 * 24 * 3600);

/// What the pictures of the pages of `url` go by: the site, with or without `www.`; also the name of its file.
pub fn key(url: &str) -> Option<String> {
    let url = Url::parse(url).ok().filter(|u| matches!(u.scheme(), "http" | "https"))?;
    let host = url.host_str()?;
    let mut key = host.strip_prefix("www.").unwrap_or(host).to_owned();
    if let Some(port) = url.port() {
        key += &format!("_{port}");
    }
    Some(key.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-') { c } else { '_' }).collect())
}

/// Where the page `doc` at `url` says its picture is: of those with a size the smallest that is large enough, else the last
/// one named; without a word about it `/favicon.ico`.
pub fn link(doc: &Document, url: &Url) -> Option<Url> {
    let named = |name: &'static str| doc.descendants(doc.root()).filter(move |&n| doc.local_name(n) == Some(name));
    let base = named("base").find_map(|n| url.join(doc.attr(n, "href")?).ok()).unwrap_or_else(|| url.clone());
    let mut best: Option<(u32, Url)> = None;
    for n in named("link") {
        let is_icon = doc.attr(n, "rel").is_some_and(|rel| rel.split_ascii_whitespace().any(|r| r.eq_ignore_ascii_case("icon")));
        if !is_icon || doc.attr(n, "media").is_some() {
            continue;
        }
        let Some(at) = doc.attr(n, "href").filter(|h| !h.trim().is_empty()).and_then(|h| base.join(h.trim()).ok()) else { continue };
        let widths = doc.attr(n, "sizes").unwrap_or_default().split_ascii_whitespace();
        let width = widths.filter_map(|s| s.to_ascii_lowercase().split_once('x')?.0.parse::<u32>().ok()).max().unwrap_or(0);
        // Large enough on a screen of twice the resolution.
        let enough = |w: u32| w >= 2 * SIDE as u32;
        let better = match &best {
            None => true,
            Some((have, _)) if enough(*have) => enough(width) && width < *have,
            Some((have, _)) => width >= *have,
        };
        if better {
            best = Some((width, at));
        }
    }
    best.map(|b| b.1).or_else(|| url.join("/favicon.ico").ok())
}

/// The pictures there are.
pub struct Sites {
    dir: Option<PathBuf>,
    /// By [`key`].
    have: HashMap<String, Arc<[u8]>>,
    asked: HashSet<String>,
    /// Ready for a window of this scale, by the names they are painted by.
    ready: HashMap<String, Bitmap>,
    scale: f32,
}

/// The name a picture is painted by begins with this.
const NAME: &str = "site:";

impl Sites {
    /// Those in `dir` of the sites of `urls`; those of other sites are removed.
    pub fn open<'a>(dir: Option<PathBuf>, urls: impl Iterator<Item = &'a str>) -> Sites {
        let wanted: HashSet<String> = urls.filter_map(key).collect();
        let mut sites = Sites { dir, have: HashMap::new(), asked: HashSet::new(), ready: HashMap::new(), scale: 1.0 };
        let files = sites.dir.as_ref().and_then(|d| std::fs::read_dir(d).ok());
        for file in files.into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if !wanted.contains(&name) {
                let _ = std::fs::remove_file(file.path());
                continue;
            }
            let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| SystemTime::now().duration_since(t).ok());
            if age.is_none_or(|a| a < FRESH) {
                sites.asked.insert(name.clone());
            }
            if let Ok(bytes) = std::fs::read(file.path()) {
                sites.have.insert(name, bytes.into());
            }
        }
        sites
    }

    /// Whether the picture of the site of `url` is to be fetched now: it is missing or old, and was not asked for yet.
    pub fn wanted(&mut self, url: &str) -> bool {
        key(url).is_some_and(|k| self.asked.insert(k))
    }

    /// The picture of the site `key` came; false if it is none.
    pub fn arrived(&mut self, key: &str, bytes: &[u8]) -> bool {
        if bytes.len() > MOST || nexus_image::decode(bytes, SIDE as u32, SIDE as u32).is_none() {
            return false;
        }
        if let Some(dir) = &self.dir {
            let _ = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(dir.join(key), bytes));
        }
        self.ready.remove(&format!("{NAME}{key}"));
        self.have.insert(key.to_owned(), bytes.into());
        true
    }

    /// The name by which the picture for `url` is painted, if there is one.
    pub fn name(&self, url: &str) -> Option<String> {
        key(url).filter(|k| self.have.contains_key(k)).map(|k| format!("{NAME}{k}"))
    }

    /// Draws the pictures `list` asks for, for a window of this scale.
    pub fn fit(&mut self, list: &DisplayList, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            self.ready.clear();
        }
        let side = (SIDE * scale).round().max(1.0) as u32;
        for item in &list.items {
            let Item::Image { key: name, .. } = item else { continue };
            let Some(bytes) = name.strip_prefix(NAME).and_then(|key| self.have.get(key)) else { continue };
            if !self.ready.contains_key(&**name)
                && let Some(b) = nexus_image::decode(bytes, side, side)
            {
                self.ready.insert(name.to_string(), b);
            }
        }
    }
}

impl Bitmaps for Sites {
    fn bitmap(&self, name: &str) -> Option<&Bitmap> {
        self.ready.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_goes_by_its_host() {
        assert_eq!(key("https://www.a.de/x?y#z").as_deref(), Some("a.de"));
        assert_eq!(key("http://a.de/"), key("https://www.a.de/"));
        assert_eq!(key("http://localhost:8080/").as_deref(), Some("localhost_8080"));
        // Nothing in it means something in the name of a file.
        assert_eq!(key("http://[::1]/").as_deref(), Some("___1_"));
        assert_eq!(key("lazuli://settings"), None);
    }

    #[test]
    fn the_page_says_where_its_picture_is() {
        let at = |html: &str| link(&nexus_dom::parse_html(html), &Url::parse("https://a.de/b/c").unwrap()).map(String::from);
        assert_eq!(at("<p>x").as_deref(), Some("https://a.de/favicon.ico"));
        assert_eq!(at("<link rel='shortcut icon' href=x.ico><link rel=stylesheet href=s.css>").as_deref(), Some("https://a.de/b/x.ico"));
        assert_eq!(at("<link rel=icon href=1.png><link rel=ICON href=//b.de/2.png>").as_deref(), Some("https://b.de/2.png"));
        let sizes = "<link rel=icon sizes=16x16 href=16><link rel=icon sizes=192x192 href=192><link rel=icon sizes='32x32 48x48' href=48><link rel=icon href=any>";
        assert_eq!(at(sizes).as_deref(), Some("https://a.de/b/48"));
        assert_eq!(at("<link rel=icon sizes=16x16 href=16><link rel=icon sizes=8x8 href=8>").as_deref(), Some("https://a.de/b/16"));
        // One for dark windows only, one without an address, and that of a pinned tab are not it.
        let other = "<link rel=icon href=x><link rel=icon media='(prefers-color-scheme: dark)' href=d><link rel=icon><link rel=mask-icon href=m>";
        assert_eq!(at(other).as_deref(), Some("https://a.de/b/x"));
        assert_eq!(at("<base href=/z/><link rel=icon href=x>").as_deref(), Some("https://a.de/z/x"));
    }

    fn picture() -> Vec<u8> {
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><path fill="#f00" d="M0 0h4v4H0z"/></svg>"##.to_vec()
    }

    #[test]
    fn pictures_are_kept_and_those_of_forgotten_sites_go() {
        let dir = std::env::temp_dir().join(format!("nexus-sites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut sites = Sites::open(Some(dir.clone()), ["https://a.de/", "https://b.de/"].into_iter());
        assert!(sites.wanted("https://a.de/1") && !sites.wanted("https://a.de/2"), "one is asked for once");
        assert!(sites.arrived("a.de", &picture()));
        assert!(!sites.arrived("b.de", b"<html>not found"));
        assert!(sites.arrived("b.de", &picture()));
        let mut list = DisplayList::new();
        crate::look::icon(&mut list, "globe", 8.0, 8.0, 1.0, crate::look::BLUE);
        let Some(Item::Image { key, .. }) = list.items.first_mut() else { panic!() };
        *key = "site:a.de".into();
        sites.fit(&list, 2.0);
        assert_eq!(sites.name("https://www.a.de/x"), Some("site:a.de".into()));
        assert_eq!(sites.name("https://c.de/"), None);
        assert_eq!(sites.bitmap("site:a.de").map(|b| (b.width(), b.data()[0])), Some((32, 255)));

        // The next start: the bookmark of b.de is gone.
        let mut sites = Sites::open(Some(dir.clone()), ["https://a.de/"].into_iter());
        assert!(sites.name("https://a.de/").is_some() && sites.name("https://b.de/").is_none());
        assert!(!sites.wanted("https://a.de/"), "it is new enough");
        assert!(dir.join("a.de").is_file() && !dir.join("b.de").exists());
    }
}
