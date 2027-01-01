//! The images of one page: which ones it needs now (with the lazy range), what their headers said, what a new
//! header means for the page (relayout or repaint) and the device sizes to decode them at.

use std::hash::BuildHasher;
use std::sync::Arc;

use nexus_css::hash::{FastMap, FastSet};
use nexus_css::{ComputedStyle, ContentC, ContentPart, Device, Display, Position, SizeC, StyleMap, SvgFill};
use nexus_dom::{local_name, Change, Document, NodeId, NodeMap, NodeSet};
use nexus_layout::{BoxTree, Children, FragKind, ImageState, ImageStates, Source};
use nexus_paint::{DisplayList, ImageLookup, Item};
use url::Url;

use crate::select_image;

/// At most this many distinct image keys are requested per page.
pub const MAX_IMAGES: usize = 20_000;

/// Pictures that wait to be needed (`loading=lazy`, backgrounds) load this far (CSS px) before they come into sight, as
/// in Chrome with a fast connection; in a taller view one of its heights.
const AHEAD: f32 = 1250.0;

/// From where to where (CSS px) the pictures of a page are made ready that shows the `h` px from `y` on.
pub fn near(y: f32, h: f32) -> (f32, f32) {
    let ahead = AHEAD.max(h);
    (y - ahead, y + h + ahead)
}

/// An image to fetch: `url` without fragment, `key` the same as a string.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageRequest {
    pub url: Url,
    pub key: Arc<str>,
}

/// What the header of an image said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    Ready { width: u32, height: u32 },
    Broken,
}

/// What the page must do so a probed image shows: `Repaint`: call [`crate::Page::paint`]; `Relayout`:
/// [`crate::Page::layout`], then `paint`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    None,
    Repaint,
    Relayout,
}

impl Update {
    /// The stronger of the two: `Relayout` beats `Repaint` beats `None`.
    pub fn max(self, other: Update) -> Update {
        let rank = |u: Update| match u {
            Update::None => 0,
            Update::Repaint => 1,
            Update::Relayout => 2,
        };
        if rank(other) > rank(self) { other } else { self }
    }
}

/// Counts of a page's images: keys requested, ready, broken, and keys left out over [`MAX_IMAGES`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImageStats {
    pub requested: u32,
    pub ready: u32,
    pub broken: u32,
    pub skipped: u32,
}

/// The address of a picture with its hash: that of an inline one is all of its markup, too long to be read again each
/// time the table is asked for it.
#[derive(Clone, Debug)]
struct Key {
    text: Arc<str>,
    hash: u64,
}

impl Key {
    fn new(text: Arc<str>) -> Key {
        let hash = nexus_css::hash::FastBuild::default().hash_one(&*text);
        Key { text, hash }
    }
}

impl std::hash::Hash for Key {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        state.write_u64(self.hash);
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        Arc::ptr_eq(&self.text, &other.text) || (self.hash == other.hash && self.text == other.text)
    }
}

impl Eq for Key {}

impl std::ops::Deref for Key {
    type Target = Arc<str>;
    fn deref(&self) -> &Arc<str> {
        &self.text
    }
}

/// The source chosen for an `<img>`.
#[derive(Clone, Debug)]
struct Selected {
    /// `None` for the inline ones: their key is a whole address, and reading a long one takes longer than all else here.
    url: Option<Url>,
    key: Key,
    density: f32,
}

/// What the `data:` URL of an inline `<svg>` was written from, and the source it gave.
struct Svg {
    markup: String,
    /// What it inherited then.
    inherited: Option<Arc<nexus_css::InheritedStyle>>,
    selected: Option<Selected>,
    /// Something in it may have changed since: see [`PageImages::settle`].
    stale: bool,
}

/// A requested key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Requested,
    Ready { width: u32, height: u32 },
    Broken,
}

/// One place an image is shown: vertical extent of its box, whether it waits for the lazy range, document order.
#[derive(Clone, Debug)]
struct Use {
    url: Url,
    key: Key,
    top: f32,
    bottom: f32,
    lazy: bool,
    order: u32,
}

/// The image table of a page.
#[derive(Default)]
pub struct PageImages {
    base: Option<Url>,
    /// The page URL is `file:`: only then are `file:` images allowed (not for a `file:` `<base>` on a remote page).
    file_page: bool,
    /// Every `<img>` with its chosen source; `None`: no usable source.
    selected: NodeMap<Option<Selected>>,
    /// The inline `<svg>`s as last written: writing and parsing their URLs again costs far more than comparing.
    svgs: NodeMap<Svg>,
    /// The `<img>`s and the outermost `<svg>`s, as of this version of the tree.
    places: Option<(u64, Vec<NodeId>, Vec<NodeId>)>,
    /// What the `<img>`s were chosen for.
    device: Option<Device>,
    /// Requested keys (at most [`MAX_IMAGES`]) and what is known about them.
    entries: FastMap<Key, State>,
    /// Keys not requested because the page has [`MAX_IMAGES`] already.
    skipped: FastSet<Key>,
    /// Background URLs as written in the styles and their keys (`None`: not allowed).
    backgrounds: FastMap<Arc<str>, Option<(Url, Key)>>,
    /// The background last looked up that is not in there, and its key.
    last: std::cell::RefCell<(String, Option<Key>)>,
    /// The same for the pictures in the `content` of pseudo-elements.
    contents: FastMap<Arc<str>, Option<(Url, Key)>>,
    /// The source of each `<img>` its scripts were told about, and whether it loaded.
    told: NodeMap<(Arc<str>, bool)>,
    /// `<img>`s outside of the document (`new Image()`) whose picture a script waits for.
    loose: Vec<(NodeId, Url, Key)>,
    /// Whether there may be something to tell.
    news: bool,
    /// Position of each node in document order.
    order: NodeMap<u32>,
    /// The uses in the current box tree of what was not asked for when it was looked through; `None` after a new layout.
    uses: Option<Vec<Use>>,
}

impl PageImages {
    /// The table of `doc` loaded from `page_url`, with document base `base`, with the sources of its `<img>`s
    /// chosen for `device`.
    pub(crate) fn new(
        doc: &Document,
        page_url: Option<&Url>,
        base: Option<&Url>,
        device: &Device,
        styles: &StyleMap,
    ) -> PageImages {
        let order = doc.descendants_deep(doc.root()).enumerate().map(|(i, n)| (n, u32::try_from(i).unwrap_or(u32::MAX)));
        let file_page = page_url.is_some_and(|u| u.scheme() == "file");
        let mut images = PageImages { base: base.cloned(), file_page, order: order.collect(), ..PageImages::default() };
        images.select(doc, device, styles, None);
        images.settle(doc, styles);
        images
    }

    /// Chooses the source of every `<img>` for `device` again. `touched`: the pictures that changes of the document or of
    /// the rules for their parts can have reached since the last time (see [`touched_pictures`]), if that is known.
    ///
    /// The inline `<svg>`s are pictures too, but none is written here: see [`PageImages::settle`].
    pub(crate) fn select(&mut self, doc: &Document, device: &Device, styles: &StyleMap, touched: Option<&NodeSet>) {
        let now = doc.tree_version();
        let (imgs, svgs) = match self.places.take() {
            Some((then, imgs, svgs)) if then == now => (imgs, svgs),
            _ => pictures(doc),
        };
        let touched = touched.filter(|_| self.device == Some(*device));
        self.device = Some(*device);
        for &n in &imgs {
            if touched.is_some_and(|t| !t.contains(&n)) && self.selected.contains_key(&n) {
                continue;
            }
            let sel = select_image(doc, n, device).and_then(|(written, density)| {
                let (url, key) = self.resolve(&written)?;
                Some(Selected { url: Some(url), key, density })
            });
            self.selected.insert(n, sel);
        }
        for &n in &svgs {
            let inherited = styles.get(n).map(|s| &s.inherited);
            let svg = self.svgs.entry(n).or_insert_with(|| {
                self.selected.insert(n, None);
                Svg { markup: String::new(), inherited: None, selected: None, stale: true }
            });
            // Beside its own changes only what it inherits gets in.
            svg.stale |= touched.is_none_or(|t| t.contains(&n))
                || match (&svg.inherited, inherited) {
                    (Some(a), Some(b)) => !Arc::ptr_eq(a, b),
                    (a, b) => a.is_some() || b.is_some(),
                };
        }
        // All of them are in there by now: more means that some are gone.
        if self.selected.len() > imgs.len() + svgs.len() || self.svgs.len() > svgs.len() {
            let there: NodeSet = imgs.iter().chain(&svgs).copied().collect();
            self.selected.retain(|n, _| there.contains(n));
            self.svgs.retain(|n, _| there.contains(n));
        }
        self.places = Some((now, imgs, svgs));
        self.uses = None;
        self.news = true;
    }

    /// Writes the inline `<svg>`s that may have changed again: their markup travels as a `data:` URL. That takes long for
    /// a large one, and their boxes do not depend on it, so it waits until the page is painted, however often scripts
    /// measure something in between. Returns those that are other pictures now.
    pub(crate) fn settle(&mut self, doc: &Document, styles: &StyleMap) -> Vec<NodeId> {
        let stale: Vec<NodeId> = self.svgs.iter().filter(|(_, svg)| svg.stale).map(|(&n, _)| n).collect();
        let mut changed = Vec::new();
        for n in stale {
            let markup = doc.outer_html_styled(n, &|part| svg_style(doc, styles, n, part));
            let was = self.svgs.get(&n).filter(|svg| svg.markup == markup && !markup.is_empty());
            let selected = match was {
                Some(svg) => svg.selected.clone(),
                None => {
                    changed.push(n);
                    svg_data_url(&markup).map(|written| Selected { url: None, key: Key::new(written.into()), density: 1.0 })
                }
            };
            self.selected.insert(n, selected.clone());
            let inherited = styles.get(n).map(|s| s.inherited.clone());
            self.svgs.insert(n, Svg { markup, inherited, selected, stale: false });
        }
        if !changed.is_empty() {
            self.uses = None;
            self.news = true;
        }
        changed
    }

    /// Chooses the source of the `<img>` `n` again after its `src` changed. `false` if its box may change with it: the
    /// size depends on the picture, or a broken one shows its `alt` text.
    pub(crate) fn reselect(&mut self, doc: &Document, device: &Device, n: NodeId, styles: &StyleMap) -> bool {
        if !fixed_size(doc, styles, n) {
            return false;
        }
        let sel = select_image(doc, n, device).and_then(|(written, density)| {
            let (url, key) = self.resolve(&written)?;
            Some(Selected { url: Some(url), key, density })
        });
        if sel.as_ref().is_some_and(|s| self.entries.get(&s.key) == Some(&State::Broken)) {
            return false;
        }
        self.selected.insert(n, sel);
        self.uses = None;
        self.news = true;
        true
    }

    /// The box tree changed: the uses are collected again.
    pub(crate) fn invalidate(&mut self) {
        self.uses = None;
    }

    /// `written` resolved against the base (absolute only without one), without fragment, and its key; `None` for
    /// schemes that are never requested.
    fn resolve(&self, written: &str) -> Option<(Url, Key)> {
        let written = written.trim();
        let mut url = match &self.base {
            Some(b) => b.join(written).ok()?,
            None => Url::parse(written).ok()?,
        };
        match url.scheme() {
            "http" | "https" | "data" | "blob" => {}
            "file" if self.file_page => {}
            _ => return None,
        }
        url.set_fragment(None);
        let key = Key::new(Arc::from(url.as_str()));
        Some((url, key))
    }

    /// A script waits for the picture at `written` of the `<img>` `n`, which is not in the document. False if there
    /// is none to be had.
    pub(crate) fn load_loose(&mut self, n: NodeId, written: &str) -> bool {
        let Some((url, key)) = self.resolve(written) else { return false };
        self.loose.retain(|l| l.0 != n);
        self.loose.push((n, url, key));
        self.news = true;
        true
    }

    /// Pictures for which [`Page::image_requests`] was not asked yet.
    pub(crate) fn loose_waiting(&self) -> bool {
        self.loose.iter().any(|(_, _, key)| !self.entries.contains_key(key) && !self.skipped.contains(key))
    }

    pub(crate) fn awaited(&self, key: &str) -> bool {
        self.loose.iter().any(|l| **l.2 == *key)
    }

    /// The pixel size of the picture at `written`, if it is there.
    pub(crate) fn size_at(&self, written: &str) -> Option<(u32, u32)> {
        match self.entries.get(&self.resolve(written)?.1)? {
            &State::Ready { width, height } => Some((width, height)),
            _ => None,
        }
    }

    /// The key of background URL `written` (memoized).
    fn background_key(&mut self, written: &Arc<str>) -> Option<(Url, Key)> {
        if let Some(known) = self.backgrounds.get(written) {
            return known.clone();
        }
        let resolved = self.resolve(written);
        self.backgrounds.insert(written.clone(), resolved.clone());
        resolved
    }

    /// The states the layout builds the `<img>` boxes from.
    pub(crate) fn states(&self) -> ImageStates {
        let mut out = ImageStates::new();
        for (&n, sel) in &self.selected {
            let Some(sel) = sel else { continue };
            let state = match self.entries.get(&sel.key) {
                Some(&State::Ready { width, height }) => {
                    ImageState::Ready { key: sel.key.text.clone(), width, height, density: sel.density }
                }
                Some(State::Broken) => ImageState::Broken,
                _ => ImageState::Pending,
            };
            out.insert(n, state);
        }
        for (written, resolved) in &self.contents {
            let Some((_, key)) = resolved else { continue };
            if let Some(&State::Ready { width, height }) = self.entries.get(key) {
                out.contents.insert(written.clone(), ImageState::Ready { key: key.text.clone(), width, height, density: 1.0 });
            }
        }
        out
    }

    /// Whether `key` was requested, or never will be.
    fn asked(&self, key: &Key) -> bool {
        self.entries.contains_key(key) || self.skipped.contains(key)
    }

    /// Every place in `tree` that shows an image that was not asked for yet, in box order.
    fn collect(&mut self, doc: &Document, tree: &BoxTree) -> Vec<Use> {
        let mut uses = Vec::new();
        // Only what shows a picture needs its place: a page has thousands of boxes that show none.
        let order_of = |source: Source, order: &NodeMap<u32>| match source {
            Source::Element(n) | Source::Before(n) | Source::After(n) | Source::Marker(n) => {
                order.get(&n).copied().unwrap_or(u32::MAX)
            }
            Source::Anonymous => u32::MAX,
        };
        let pseudos = tree.boxes.iter().map(|b| (b.source, &b.style)).chain(tree.inline_boxes.iter().map(|b| (b.source, &b.style)));
        for (source, style) in pseudos {
            let (Source::Before(_) | Source::After(_), ContentC::Items(parts)) = (source, &style.reset.content) else { continue };
            for part in parts.iter() {
                let ContentPart::Image(written) = part else { continue };
                if !self.contents.contains_key(written) {
                    let resolved = self.resolve(written);
                    self.contents.insert(written.clone(), resolved);
                }
                if let Some(Some((url, key))) = self.contents.get(written)
                    && !self.asked(key)
                {
                    uses.push(Use { url: url.clone(), key: key.clone(), top: 0.0, bottom: 0.0, lazy: false, order: order_of(source, &self.order) });
                }
            }
        }
        // Many boxes have the same style; its addresses are only looked up once.
        let mut known: FastSet<*const u8> = FastSet::default();
        for b in &tree.boxes {
            let rect = b.geo.border_box();
            if let Source::Element(n) = b.source
                && let Some(Some(sel)) = self.selected.get(&n)
                && !self.asked(&sel.key)
            {
                let lazy = doc.attr(n, "loading").is_some_and(|l| l.trim().eq_ignore_ascii_case("lazy"));
                let Some(url) = sel.url.clone().or_else(|| Url::parse(&sel.key).ok()) else { continue };
                let key = sel.key.clone();
                let order = order_of(b.source, &self.order);
                uses.push(Use { url, key, top: rect.y, bottom: rect.y + rect.height, lazy, order });
            }
            if shows_background(&b.style) {
                let order = order_of(b.source, &self.order);
                self.background_uses(&b.style, rect.y, rect.y + rect.height, order, &mut known, &mut uses);
            }
            if let Children::Inline(i) = b.children
                && let Some(content) = tree.inlines.get(i as usize)
            {
                let origin = b.geo.content_box();
                for f in &content.frags {
                    let FragKind::Box { ib, .. } = f.kind else { continue };
                    let Some(ibox) = tree.inline_boxes.get(ib as usize) else { continue };
                    let top = origin.y + f.y;
                    if !shows_background(&ibox.style) {
                        continue;
                    }
                    let order = order_of(ibox.source, &self.order);
                    self.background_uses(&ibox.style, top, top + f.height, order, &mut known, &mut uses);
                }
            }
        }
        uses
    }

    /// The background layers of `style` on a box from `top` to `bottom`. `known`: the addresses (by where they lie, the
    /// styles keep them there) that turned out to need nothing.
    fn background_uses(&mut self, style: &ComputedStyle, top: f32, bottom: f32, order: u32, known: &mut FastSet<*const u8>, uses: &mut Vec<Use>) {
        for written in style.reset.background_image.iter().chain(style.reset.mask_image.iter()).flatten() {
            if known.contains(&written.as_ptr()) {
                continue;
            }
            if let Some((url, key)) = self.background_key(written).filter(|(_, key)| !self.asked(key)) {
                uses.push(Use { url, key, top, bottom, lazy: true, order });
            } else {
                known.insert(written.as_ptr());
            }
        }
    }

    /// See [`crate::Page::image_requests`]; nothing without a box tree.
    pub(crate) fn requests(
        &mut self,
        doc: &Document,
        tree: Option<&BoxTree>,
        scroll_y: f32,
        viewport_h: f32,
    ) -> Vec<ImageRequest> {
        let Some(tree) = tree else { return Vec::new() };
        let uses = match self.uses.take() {
            Some(uses) => uses,
            None => self.collect(doc, tree),
        };
        let y = if scroll_y.is_finite() { scroll_y } else { 0.0 };
        let h = if viewport_h.is_finite() { viewport_h.max(0.0) } else { 0.0 };
        let (from, to) = near(y, h);
        // A box 0 x 0 counts at its place: the ends of the ranges are inclusive.
        let meets = |u: &Use, from: f32, to: f32| u.top <= to && u.bottom >= from;
        let mut due: Vec<(bool, u32, usize)> = uses
            .iter()
            .enumerate()
            .filter(|(_, u)| !u.lazy || meets(u, from, to))
            .map(|(i, u)| (!meets(u, y, y + h), u.order, i))
            .collect();
        due.sort_by_key(|&(hidden, order, i)| (hidden, order, i));
        let mut out = Vec::new();
        // Many places show the same picture, and the key of an inline one is all of its markup.
        let mut seen: FastSet<*const u8> = FastSet::default();
        for (url, key) in due.iter().map(|&(_, _, i)| (&uses[i].url, &uses[i].key)).chain(self.loose.iter().map(|(_, url, key)| (url, key))) {
            if !seen.insert(key.as_ptr()) || self.asked(key) {
                continue;
            }
            if self.entries.len() >= MAX_IMAGES {
                self.skipped.insert(key.clone());
                self.news = true;
                continue;
            }
            self.entries.insert(key.clone(), State::Requested);
            out.push(ImageRequest { url: url.clone(), key: key.text.clone() });
        }
        self.uses = Some(uses);
        out
    }

    /// The `<img>`s whose picture loaded (`true`) or failed since the last call. One that gets a picture the page has
    /// already is among them: pages show it only after its `load` event.
    pub(crate) fn take_loaded(&mut self) -> Vec<(NodeId, bool)> {
        if !std::mem::take(&mut self.news) {
            return Vec::new();
        }
        self.told.retain(|n, _| self.selected.get(n).is_some_and(Option::is_some));
        let mut out = Vec::new();
        let selected = &self.selected;
        self.loose.retain(|(n, _, key)| {
            let ok = match self.entries.get(key) {
                Some(State::Ready { .. }) => true,
                Some(State::Requested) => return true,
                Some(State::Broken) => false,
                None => match self.skipped.contains(key) {
                    true => false,
                    false => return true,
                },
            };
            // In the document by now: told below, with the others.
            if !matches!(selected.get(n), Some(Some(sel)) if sel.key == *key) {
                out.push((*n, ok));
            }
            false
        });
        for (&n, sel) in &self.selected {
            let Some(sel) = sel.as_ref().filter(|_| !self.svgs.contains_key(&n)) else { continue };
            let ok = match self.entries.get(&sel.key) {
                Some(State::Ready { .. }) => true,
                Some(State::Broken) => false,
                _ => continue,
            };
            if self.told.get(&n).is_none_or(|(key, was)| *key != *sel.key || *was != ok) {
                self.told.insert(n, (sel.key.text.clone(), ok));
                out.push((n, ok));
            }
        }
        out.sort_by_key(|(n, _)| n.index());
        out
    }

    /// Records `probe` for `key`; returns what the page must do, and the `<img>`s whose box only needs the image
    /// (both sizes fixed) for [`crate::Page::image_probed`] to update in place.
    pub(crate) fn probed(
        &mut self,
        doc: &Document,
        styles: &StyleMap,
        key: &str,
        probe: Probe,
    ) -> (Update, Vec<NodeId>) {
        let Some(state) = self.entries.get_mut(&Key::new(key.into())) else { return (Update::None, Vec::new()) };
        let new = match probe {
            Probe::Ready { width, height } => State::Ready { width, height },
            Probe::Broken => State::Broken,
        };
        if *state == new {
            return (Update::None, Vec::new());
        }
        let was_ready = matches!(*state, State::Ready { .. });
        *state = new;
        self.news = true;
        let mut update = Update::None;
        let mut fixed = Vec::new();
        for (&n, sel) in &self.selected {
            if sel.as_ref().is_none_or(|s| **s.key != *key) {
                continue;
            }
            if styles.get(n).is_none() {
                continue;
            }
            let this = match probe {
                Probe::Ready { .. } if fixed_size(doc, styles, n) => {
                    fixed.push(n);
                    Update::Repaint
                }
                Probe::Ready { .. } => Update::Relayout,
                Probe::Broken if was_ready || doc.attr(n, "alt").is_some_and(|a| !a.trim().is_empty()) => {
                    Update::Relayout
                }
                Probe::Broken => Update::None,
            };
            update = update.max(this);
        }
        let background = self.backgrounds.values().flatten().any(|(_, k)| ***k == *key);
        if background && (matches!(probe, Probe::Ready { .. }) || was_ready) {
            update = update.max(Update::Repaint);
        }
        if self.contents.values().flatten().any(|(_, k)| ***k == *key) && (matches!(probe, Probe::Ready { .. }) || was_ready) {
            update = Update::Relayout;
        }
        (update, fixed)
    }

    /// The key, pixel size and density of the ready image of `<img>` `n`.
    pub(crate) fn ready_img(&self, n: NodeId) -> Option<(Arc<str>, u32, u32, f32)> {
        let sel = self.selected.get(&n)?.as_ref()?;
        match self.entries.get(&sel.key)? {
            &State::Ready { width, height } => Some((sel.key.text.clone(), width, height, sel.density)),
            _ => None,
        }
    }

    /// See [`crate::Page::wanted_sizes_in`]; sorted by key.
    pub(crate) fn wanted(
        &self,
        display: Option<&DisplayList>,
        scale: f32,
        top: f32,
        bottom: f32,
    ) -> Vec<(Arc<str>, u32, u32)> {
        let Some(display) = display else { return Vec::new() };
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let top = if top.is_finite() { top } else { f32::NEG_INFINITY };
        let bottom = if bottom.is_finite() { bottom } else { f32::INFINITY };
        let device = |v: f32| {
            let d = (v * scale).ceil();
            if d.is_finite() && d > 0.0 { d.min(u32::MAX as f32) as u32 } else { 0 }
        };
        let mut wanted: FastMap<&Key, (u32, u32, u32, u32)> = FastMap::default();
        // Many places show the same picture.
        let mut keys: FastMap<*const u8, Option<(&Key, &State)>> = FastMap::default();
        // The overlays (`fixed` and `sticky` boxes) are on screen wherever the page is scrolled to.
        let page = display.items.iter().map(|i| (i, false));
        let overlays = display.overlays.iter().flat_map(|o| o.list.items.iter()).map(|i| (i, true));
        for (item, overlay) in page.chain(overlays) {
            let Item::Image { key, tile, clip, .. } = item else { continue };
            // The painted area is the clip (never empty in a list).
            if !overlay && (clip.y >= bottom || clip.y + clip.height <= top) {
                continue;
            }
            let known = keys.entry(key.as_ptr()).or_insert_with(|| self.entries.get_key_value(&Key::new(key.clone())));
            let Some((key, &State::Ready { width, height })) = *known else { continue };
            let (w, h) = (device(tile.width), device(tile.height));
            if width == 0 || height == 0 || w == 0 || h == 0 {
                continue;
            }
            let e = wanted.entry(key).or_insert((0, 0, width, height));
            e.0 = e.0.max(w);
            e.1 = e.1.max(h);
        }
        let mut out: Vec<(Arc<str>, u32, u32)> = wanted
            .into_iter()
            .map(|(key, (w, h, pw, ph))| {
                // A vector image can be drawn sharp at any size; a bitmap is never made larger than it is.
                let vector = key.starts_with("data:image/svg") || key.ends_with(".svg");
                let (w, h) = if vector { nexus_image::cap_bitmap(w, h) } else { nexus_image::cap_bitmap(w.min(pw), h.min(ph)) };
                (key.text.clone(), w, h)
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    pub(crate) fn stats(&self) -> ImageStats {
        let count = |f: fn(&State) -> bool| self.entries.values().filter(|s| f(s)).count() as u32;
        ImageStats {
            requested: self.entries.len() as u32,
            ready: count(|s| matches!(s, State::Ready { .. })),
            broken: count(|s| matches!(s, State::Broken)),
            skipped: self.skipped.len() as u32,
        }
    }
}

impl ImageLookup for PageImages {
    /// Only ready images.
    fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)> {
        let key = match self.backgrounds.get(url) {
            Some(known) => known.as_ref()?.1.clone(),
            // Before its first layout is looked through a page asks for the same one again and again.
            None => {
                let mut last = self.last.borrow_mut();
                if last.0 != url {
                    *last = (url.to_owned(), self.resolve(url).map(|r| r.1));
                }
                last.1.clone()?
            }
        };
        match self.entries.get_key_value(&key)? {
            (key, &State::Ready { width, height }) => Some((key.text.clone(), width, height)),
            _ => None,
        }
    }
}

/// Whether the content width and height of the picture `n` do not depend on its image: neither is `auto`, and a
/// percentage height has something to refer to (pictures often fill a box of a fixed size: `height: 100%`).
fn fixed_size(doc: &Document, styles: &StyleMap, n: NodeId) -> bool {
    // The size of an inline `<svg>` comes from its attributes, never from the picture made of it.
    if doc.local_name(n) == Some("svg") {
        return true;
    }
    let Some(style) = styles.get(n) else { return false };
    let (SizeC::Lp(_), SizeC::Lp(height)) = (&style.reset.width, &style.reset.height) else { return false };
    height.pct.0 == 0.0 || (known_side(doc, styles, n, |s| s.reset.width) && known_side(doc, styles, n, |s| s.reset.height))
}

/// Whether one side of the box of `n` is known without looking at any content: a length, or a percentage of a box for
/// which that holds.
fn known_side(doc: &Document, styles: &StyleMap, n: NodeId, side: fn(&ComputedStyle) -> SizeC) -> bool {
    let mut at = n;
    loop {
        let Some(style) = styles.get(at) else { return false };
        match side(style) {
            SizeC::Lp(lp) if lp.pct.0 == 0.0 => return true,
            SizeC::Lp(_) => {}
            SizeC::Auto => return false,
        }
        // The box that a positioned one refers to does not depend on it.
        if matches!(style.reset.position, Position::Absolute | Position::Fixed) {
            return true;
        }
        // An inline parent is not what the percentage refers to, and the cells of a table grow with their content.
        let Some(parent) = doc.parent_element(at) else { return false };
        let boxed = styles.get(parent).is_some_and(|s| {
            matches!(s.reset.display, Display::Block | Display::InlineBlock | Display::Flex | Display::InlineFlex)
        });
        if !boxed {
            return false;
        }
        at = parent;
    }
}

/// Whether `style` has a picture as a background or a mask.
fn shows_background(style: &ComputedStyle) -> bool {
    style.reset.background_image.iter().chain(style.reset.mask_image.iter()).any(Option::is_some)
}

/// The `<img>`s and the outermost `<svg>`s of `doc`, in document order.
fn pictures(doc: &Document) -> (Vec<NodeId>, Vec<NodeId>) {
    let (mut imgs, mut svgs) = (Vec::new(), Vec::new());
    if !doc.ever_pictured() {
        return (imgs, svgs);
    }
    for n in doc.descendants_deep(doc.root()) {
        match doc.element(n).map(|e| &e.name.local) {
            Some(name) if *name == local_name!("img") => imgs.push(n),
            Some(name) if *name == local_name!("svg") && is_outer_svg(doc, n) => svgs.push(n),
            _ => {}
        }
    }
    (imgs, svgs)
}

/// The outermost `<svg>`s around the changed places and the elements `restyled`, whose rules may match differently, and
/// the `<img>`s that may have another source: those changed themselves and those of a changed `<picture>`.
pub(crate) fn touched_pictures<'a>(doc: &Document, changes: &[Change], restyled: impl Iterator<Item = &'a NodeId>) -> NodeSet {
    let places = changes.iter().map(|c| match *c {
        Change::Attr(n, _) | Change::Added(n) | Change::Text(n) | Change::Shadow(n) => n,
        Change::Removed { parent, .. } => parent,
    });
    let mut seen = NodeSet::default();
    let mut out = NodeSet::default();
    for n in places.chain(restyled.copied()) {
        let mut outer = None;
        let mut at = Some(n);
        // What was looked at before has been climbed from.
        while let Some(n) = at.filter(|&n| seen.insert(n)) {
            if let Some(e) = doc.element(n) {
                if e.name.local == local_name!("svg") {
                    outer = Some(n);
                } else if e.name.local == local_name!("img") {
                    out.insert(n);
                } else if e.name.local == local_name!("picture") {
                    out.extend(doc.children(n));
                }
            }
            at = doc.node(n).parent;
        }
        out.extend(outer);
    }
    out
}

/// An `<svg>` element that is not inside another one.
fn is_outer_svg(doc: &Document, n: NodeId) -> bool {
    if doc.local_name(n) != Some("svg") {
        return false;
    }
    let mut cur = doc.node(n).parent;
    while let Some(p) = cur {
        if doc.local_name(p) == Some("svg") {
            return false;
        }
        cur = doc.node(p).parent;
    }
    true
}

/// What the page's style sheets say about `part`, an element of the inline `<svg>` `root` or that itself, as far as the
/// picture made of it does not know: `fill`, the text color for `currentColor`, and what is not displayed.
fn svg_style(doc: &Document, styles: &StyleMap, root: NodeId, part: NodeId) -> Option<String> {
    let paint = |s: &ComputedStyle| match s.inherited.fill? {
        SvgFill::Color(c) => Some(SvgFill::Color(nexus_css::Color::Rgba(c.resolve(s.inherited.color)))),
        other => Some(other),
    };
    let text = |c: nexus_css::Rgba| match c.a {
        255 => format!("#{:02x}{:02x}{:02x}", c.r, c.g, c.b),
        a => format!("rgba({},{},{},{})", c.r, c.g, c.b, f32::from(a) / 255.0),
    };
    let own = styles.get(part)?;
    let up = if part == root { None } else { doc.parent_element(part).and_then(|p| styles.get(p)) };
    if up.is_some() && own.reset.display == Display::None {
        return Some("display:none".to_owned());
    }
    let mut out = String::new();
    if up.is_none_or(|u| u.inherited.color != own.inherited.color) {
        out = format!("color:{}", text(own.inherited.color));
    }
    // The styles have weighed the element's own attributes against the rules: where it has some, they are repeated.
    let own_words = || doc.attr(part, "fill").is_some() || doc.attr(part, "style").is_some_and(|s| s.contains("fill"));
    let fill = paint(own);
    if up.is_none_or(|u| paint(u) != fill) || own_words() {
        let value = match fill {
            Some(SvgFill::None) => "none".to_owned(),
            Some(SvgFill::Color(c)) => text(c.resolve(own.inherited.color)),
            // The markup has it.
            Some(SvgFill::Server) | None => String::new(),
        };
        if !value.is_empty() {
            if !out.is_empty() {
                out.push(';');
            }
            out.push_str("fill:");
            out.push_str(&value);
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The `data:image/svg+xml` URL of an inline `<svg>` with the outer HTML `markup` (see [`svg_style`]): that markup with
/// the XML namespaces.
fn svg_data_url(markup: &str) -> Option<String> {
    if markup.len() > 256 * 1024 {
        return None;
    }
    let mut markup = markup.to_owned();
    if !markup.contains("xmlns=") {
        markup = markup.replacen("<svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"", 1);
    }
    if markup.contains("href=") && !markup.contains("xmlns:xlink") {
        markup = markup.replacen("<svg", "<svg xmlns:xlink=\"http://www.w3.org/1999/xlink\"", 1);
    }
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut url = String::with_capacity(markup.len() * 3 / 2 + 24);
    url.push_str("data:image/svg+xml,");
    for b in markup.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:=".contains(&b) {
            url.push(b as char);
        } else {
            url.extend(['%', HEX[usize::from(b >> 4)] as char, HEX[usize::from(b & 15)] as char]);
        }
    }
    Some(url)
}
