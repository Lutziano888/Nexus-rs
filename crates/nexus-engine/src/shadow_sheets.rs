//! The style sheets of the shadow trees of a page: `<style>` and `<link>` inside them and what their scripts adopted.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use nexus_css::{ua_stylesheet, CssRule, Device, Origin, RuleIndex, Scopes, Stylesheet};
use nexus_dom::{Document, NodeId};
use url::Url;

/// Tells sheets apart by their text (and the address it came from): the components of one kind have the same ones, and
/// share what was made of them.
type Key = (u64, usize);

fn key_of(css: &str, url: &str) -> Key {
    let mut h = DefaultHasher::new();
    css.hash(&mut h);
    url.hash(&mut h);
    (h.finish(), css.len())
}

#[derive(Default)]
pub(crate) struct ShadowSheets {
    device: Option<Device>,
    browser: Option<Arc<RuleIndex>>,
    parsed: HashMap<Key, Arc<Stylesheet>>,
    sets: HashMap<Vec<Key>, Arc<RuleIndex>>,
    /// The sheets of each shadow root, as last seen.
    of: HashMap<NodeId, Vec<Key>>,
    pub(crate) scopes: Scopes,
    /// The sheets with `@keyframes`: their names are looked up for the whole page.
    pub(crate) keyframes: Vec<Stylesheet>,
}

impl ShadowSheets {
    /// Looks at the sheets of every shadow tree in the document. Returns the hosts whose tree has other rules now.
    pub(crate) fn refresh(&mut self, doc: &Document, device: &Device, base: Option<&Url>) -> Vec<NodeId> {
        if !doc.has_shadows() {
            return Vec::new();
        }
        if self.device.as_ref() != Some(device) {
            let (units, memory) = (self.scopes.units.clone(), self.scopes.memory.clone());
            *self = ShadowSheets { device: Some(*device), ..ShadowSheets::default() };
            (self.scopes.units, self.scopes.memory) = (units, memory);
        }
        let mut changed = Vec::new();
        let mut adopted: HashMap<*const u8, Key> = HashMap::new();
        for (host, root) in doc.shadow_roots() {
            if !doc.is_connected(host) {
                continue;
            }
            let mut keys = Vec::new();
            for el in doc.descendants(root) {
                match doc.local_name(el) {
                    Some("style") if crate::is_css_style(doc, el) && crate::media_matches(doc, el, device) => {
                        keys.push(self.sheet(&doc.text_content(el), None));
                    }
                    Some("link") => {
                        let Some(url) = crate::link_url(doc, el, base, device) else { continue };
                        for (from, css) in doc.link_sheets(el, url.as_str()) {
                            keys.push(self.sheet(css, Url::parse(from).ok().as_ref()));
                        }
                    }
                    _ => {}
                }
            }
            for css in doc.adopted_sheets(root) {
                // Many trees share these: each text is looked at once.
                let key = match adopted.get(&Arc::as_ptr(css).cast::<u8>()) {
                    Some(k) => *k,
                    None => {
                        let k = self.sheet(css, None);
                        adopted.insert(Arc::as_ptr(css).cast::<u8>(), k);
                        k
                    }
                };
                keys.push(key);
            }
            if self.of.get(&root) != Some(&keys) {
                if !(keys.is_empty() && !self.of.contains_key(&root)) {
                    changed.push(host);
                }
                self.of.insert(root, keys);
            }
        }
        if !changed.is_empty() || self.browser.is_none() {
            let browser = self.browser.get_or_insert_with(|| Arc::new(RuleIndex::new(&[ua_stylesheet()], device))).clone();
            let mut trees = HashMap::new();
            for (root, keys) in self.of.iter().filter(|(_, k)| !k.is_empty()) {
                let index = self.sets.entry(keys.clone()).or_insert_with(|| {
                    let sheets: Vec<&Stylesheet> = keys.iter().filter_map(|k| self.parsed.get(k)).map(|s| &**s).collect();
                    Arc::new(RuleIndex::new(&sheets, device))
                });
                trees.insert(*root, index.clone());
            }
            let (units, memory) = (self.scopes.units.clone(), self.scopes.memory.clone());
            self.scopes = Scopes::new(browser, trees);
            (self.scopes.units, self.scopes.memory) = (units, memory);
        }
        changed
    }

    fn sheet(&mut self, css: &str, url: Option<&Url>) -> Key {
        let key = key_of(css, url.map_or("", |u| u.as_str()));
        if !self.parsed.contains_key(&key) {
            let mut sheet = nexus_css::parse_stylesheet(css, Origin::Author);
            if let Some(u) = url {
                sheet.resolve_urls(&|s| u.join(s).ok().map(|j| Arc::from(j.as_str())));
            }
            if sheet.rules.iter().any(|r| matches!(r, CssRule::Keyframes(_))) {
                self.keyframes.push(sheet.clone());
            }
            self.parsed.insert(key, Arc::new(sheet));
        }
        key
    }
}
