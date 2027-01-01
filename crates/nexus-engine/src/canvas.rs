//! The canvases of a page, and the pictures its scripts draw: what `canvas.js` asks through `Ask::Canvas`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use nexus_dom::NodeId;
use nexus_image::Bitmap;
use nexus_js::{CanvasAnswer, CanvasAsk};
use nexus_layout::{ImageState, ImageStates};
use nexus_paint::canvas::{canvas_font, measure_text, parse_canvas_color, Canvas, Letters, Picture};
use nexus_text::{Fonts, GlyphCache};
use url::Url;

use crate::easel::{Drawing, From, Sheet};
use crate::image_service::{fetch_bytes, ImageSource};

/// A canvas that is drawn on without a pause is waited for after so long, for something to show.
const SHOWN_AT_LEAST: Duration = Duration::from_millis(100);

struct Slot {
    sheet: Arc<Sheet>,
    letters: Letters,
    size: (u32, u32),
    /// It has pixels: neither empty nor too large.
    real: bool,
    /// `{alpha: false}`.
    opaque: bool,
    /// The `<canvas>` that shows it; `None` for an `OffscreenCanvas`.
    node: Option<NodeId>,
    key: Arc<str>,
}

impl Slot {
    /// Still drawn on, and not for so long that it must be waited for.
    fn unfinished(&self) -> bool {
        self.sheet.busy().is_some_and(|t| t.elapsed() < SHOWN_AT_LEAST)
    }

    /// Something was drawn that can be shown now.
    fn is_new(&self) -> bool {
        match self.sheet.busy() {
            Some(_) => !self.unfinished(),
            None => self.sheet.seen().is_changed(),
        }
    }
}

struct Held {
    picture: Picture,
    /// How many objects of the scripts stand for it.
    uses: u32,
    url: Option<String>,
}

pub(crate) struct CanvasHub {
    /// Makes the keys of this page's canvases unique across pages.
    page: u64,
    next: u32,
    slots: HashMap<u32, Slot>,
    pictures: HashMap<u32, Held>,
    by_url: HashMap<String, u32>,
    glyphs: GlyphCache,
    /// What the canvases are drawn with on their thread: a copy of the fonts with this number and so many faces.
    painting: Option<((u64, usize), Arc<Fonts>)>,
    pub(crate) source: ImageSource,
    /// A `<canvas>` got its first bitmap: its box must show it.
    pub(crate) relayout: bool,
}

impl CanvasHub {
    pub(crate) fn new(page: u64) -> CanvasHub {
        CanvasHub {
            page,
            next: 1,
            slots: HashMap::new(),
            pictures: HashMap::new(),
            by_url: HashMap::new(),
            glyphs: GlyphCache::default(),
            painting: None,
            source: ImageSource::default(),
            relayout: false,
        }
    }

    /// The bitmaps that go to the window: those that changed, and those `has` does not know (any more). Without `wait`
    /// those still drawn on are left for the next time.
    pub(crate) fn frames(&mut self, has: &dyn Fn(&str) -> bool, wait: bool) -> Vec<(Arc<str>, Bitmap)> {
        let mut out = Vec::new();
        for slot in self.slots.values_mut().filter(|s| s.node.is_some()) {
            if !wait && slot.unfinished() {
                continue;
            }
            let mut canvas = slot.sheet.seen();
            if !canvas.take_changed() && has(&slot.key) {
                continue;
            }
            let (w, h) = canvas.size();
            let Some(data) = canvas.data().map(Arc::from) else { continue };
            let bitmap = if canvas.is_opaque() { Bitmap::new_opaque(w, h, data) } else { Bitmap::new(w, h, data) };
            out.extend(bitmap.map(|b| (slot.key.clone(), b)));
        }
        out
    }

    pub(crate) fn changed(&self) -> bool {
        self.relayout || self.slots.values().any(|s| s.node.is_some() && s.is_new())
    }

    /// Whether a canvas the page shows is still drawn on.
    pub(crate) fn busy(&self) -> bool {
        self.slots.values().any(|s| s.node.is_some() && s.sheet.busy().is_some())
    }

    /// `fonts` for the thread that draws.
    fn painting(&mut self, fonts: &Fonts) -> Arc<Fonts> {
        let now = (fonts.id(), fonts.loaded_faces());
        match &self.painting {
            Some((of, copy)) if *of == now => copy.clone(),
            _ => self.painting.insert((now, Arc::new(fonts.for_painting()))).1.clone(),
        }
    }

    pub(crate) fn extend_states(&self, states: &mut ImageStates) {
        for slot in self.slots.values() {
            let (width, height) = slot.size;
            if let Some(node) = slot.node.filter(|_| slot.real) {
                states.insert(node, ImageState::Ready { key: slot.key.clone(), width, height, density: 1.0 });
            }
        }
    }

    fn id(&mut self) -> u32 {
        self.next += 1;
        self.next - 1
    }

    fn hold(&mut self, picture: Picture, url: Option<String>) -> CanvasAnswer {
        let (w, h) = picture.size();
        let id = self.id();
        if let Some(url) = &url {
            self.by_url.insert(url.clone(), id);
        }
        self.pictures.insert(id, Held { picture, uses: 1, url });
        CanvasAnswer::Nums(vec![f64::from(id), f64::from(w), f64::from(h)])
    }

    /// The picture at `url`, from `bytes` if given (then `clean` says whether it may be read).
    fn image(&mut self, url: &str, page: Option<&Url>, bytes: Option<(&[u8], bool)>) -> CanvasAnswer {
        if bytes.is_none()
            && let Some(held) = self.by_url.get(url).and_then(|id| self.pictures.get_mut(id).map(|h| (*id, h)))
        {
            held.1.uses += 1;
            let (w, h) = held.1.picture.size();
            return CanvasAnswer::Nums(vec![f64::from(held.0), f64::from(w), f64::from(h)]);
        }
        let fetched;
        let (bytes, clean) = match bytes {
            Some(b) => b,
            None => {
                let Ok(u) = Url::parse(url) else { return CanvasAnswer::Nothing };
                let Some(b) = fetch_bytes(&u, &self.source) else { return CanvasAnswer::Nothing };
                let own = u.scheme() == "data" || page.is_some_and(|p| p.origin() == u.origin() && p.origin().is_tuple());
                fetched = b;
                (&fetched[..], own)
            }
        };
        let picture = nexus_image::probe(bytes)
            .and_then(|(_, w, h)| nexus_image::decode(bytes, w, h))
            .and_then(|b| Picture::new(b.width(), b.height(), b.data().to_vec(), !clean));
        match picture {
            Some(p) => self.hold(p, Some(url.to_owned())),
            None => CanvasAnswer::Nothing,
        }
    }

    /// Lays `text` out in the CSS font `font`, for the faces that needs.
    pub(crate) fn measure(&mut self, fonts: &mut Fonts, font: &str, text: &str) {
        measure_text(fonts, &mut self.glyphs, font, text, 0.0, 0.0, false);
    }

    pub(crate) fn answer(&mut self, fonts: &mut Fonts, page: Option<&Url>, ask: &CanvasAsk) -> CanvasAnswer {
        use CanvasAnswer::{Bytes, Nothing, Nums, Text};
        let n = |i: usize| ask.nums.get(i).copied().unwrap_or(0.0);
        let text = |i: usize| ask.texts.get(i).map_or("", String::as_str);
        match ask.op {
            "new" => {
                let id = self.id();
                let key = Arc::from(format!("canvas:{}:{id}", self.page));
                let canvas = Canvas::new(n(0) as u32, n(1) as u32, n(2) != 0.0);
                let (size, real) = (canvas.size(), canvas.data().is_some());
                self.slots.insert(id, Slot { sheet: Sheet::new(canvas), letters: Letters::default(), size, real, opaque: n(2) != 0.0, node: ask.node, key });
                self.relayout |= ask.node.is_some();
                return Nums(vec![f64::from(id)]);
            }
            "color" => return parse_canvas_color(text(0)).map_or(Nothing, |c| Nums(vec![f64::from(c)])),
            "font" => return canvas_font(text(0), n(0) as f32).map_or(Nothing, Text),
            "measure" => {
                let m = measure_text(fonts, &mut self.glyphs, text(0), text(1), n(0) as f32, n(1) as f32, n(2) != 0.0);
                return Nums([m.width].into_iter().chain(m.ink).chain(m.font).chain(m.em).map(f64::from).collect());
            }
            "image" => {
                let bytes = (!ask.bytes.is_empty()).then_some((ask.bytes, n(0) != 0.0));
                return self.image(text(0), page, bytes);
            }
            "bitmap" => {
                let (w, h) = (n(0) as u32, n(1) as u32);
                let mut c = Canvas::new(w, h, false);
                c.write(ask.bytes, w, 0, 0, [0, 0, i64::from(w), i64::from(h)]);
                return c.picture().map_or(Nothing, |p| self.hold(p, None));
            }
            "blob" => {
                let mut blobs = self.source.blobs.lock().unwrap_or_else(|e| e.into_inner());
                if ask.bytes.is_empty() {
                    blobs.remove(text(0));
                } else {
                    blobs.insert(text(0).to_owned(), Arc::from(ask.bytes));
                }
                return Nothing;
            }
            "drop" => {
                if let Some(h) = self.pictures.get_mut(&ask.id) {
                    h.uses -= 1;
                    if h.uses == 0
                        && let Some(url) = self.pictures.remove(&ask.id).and_then(|h| h.url)
                    {
                        self.by_url.remove(&url);
                    }
                }
                return Nothing;
            }
            _ => {}
        }
        if ask.op == "run" {
            let Some(slot) = self.slots.get_mut(&ask.id) else { return Nothing };
            let mut prepared = slot.letters.prepare(ask.nums, ask.texts, fonts);
            let sheet = slot.sheet.clone();
            let mut wanted = std::mem::take(&mut prepared.pictures);
            wanted.sort_unstable();
            wanted.dedup();
            // Below 0: another canvas as it is now.
            let pictures = wanted.into_iter().filter_map(|id| {
                let from = if id < 0 {
                    From::Sheet(self.slots.get(&(-id as u32)).filter(|_| -id != i64::from(ask.id))?.sheet.clone())
                } else {
                    From::Picture(self.pictures.get(&(id as u32))?.picture.clone())
                };
                Some((id, from))
            });
            let pictures = pictures.collect();
            let fonts = self.painting(fonts);
            sheet.draw(Drawing { ops: ask.nums.to_vec(), prepared, pictures, fonts });
            return Nothing;
        }
        let Some(slot) = self.slots.get_mut(&ask.id) else { return Nothing };
        if ask.op == "reset" {
            // Another sheet: nobody will see what is still to be drawn on this one, unless it goes to another canvas.
            let canvas = Canvas::new(n(0) as u32, n(1) as u32, slot.opaque);
            let had = std::mem::replace(&mut slot.real, canvas.data().is_some());
            (slot.letters, slot.size, slot.sheet) = (Letters::default(), canvas.size(), Sheet::new(canvas));
            self.relayout |= slot.node.is_some() && !had;
            return Nothing;
        }
        let sheet = slot.sheet.clone();
        let c = &mut *sheet.seen();
        match ask.op {
            "tainted" => Nums(vec![f64::from(u8::from(c.tainted))]),
            "read" if !c.tainted => Bytes(c.read(n(0) as i64, n(1) as i64, n(2) as u32, n(3) as u32)),
            "write" => {
                c.write(ask.bytes, n(0) as u32, n(1) as i64, n(2) as i64, [n(3), n(4), n(5), n(6)].map(|v| v as i64));
                Nothing
            }
            "hit" => Nums(vec![f64::from(u8::from(c.hit(n(0), n(1), n(2) != 0.0, n(3) != 0.0)))]),
            "encode" if !c.tainted => {
                let out = match text(0) {
                    "image/jpeg" => {
                        let (w, h) = c.size();
                        c.picture().and_then(|p| nexus_image::encode_jpeg(&p.rgba(), w, h, n(0) as f32))
                    }
                    _ => c.png(),
                };
                out.map_or(Nothing, Bytes)
            }
            "picture" => c.picture().map_or(Nothing, |p| self.hold(p, None)),
            "forget" => {
                self.slots.remove(&ask.id);
                Nothing
            }
            _ => Nothing,
        }
    }
}
