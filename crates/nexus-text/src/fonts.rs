//! Font database, family resolution and font metrics.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

use fontdb::{Database, Query, Source, Stretch, Style, Weight};
use rustybuzz::ttf_parser;

use crate::{store, testfont};

/// A list of faces for one `font-family` list, weight and style; the first is the primary font.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GroupId(pub(crate) u32);

/// A loaded font face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceId(pub(crate) u32);

/// One entry of a `font-family` list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Family<'a> {
    Name(&'a str),
    Serif,
    SansSerif,
    Monospace,
    Cursive,
    Fantasy,
    SystemUi,
}

/// Unrounded metrics of a face at a font size, in px. `descent` is positive.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
    pub x_height: f32,
}

/// Font sizes are clamped to this, like Blink's `kMaximumAllowedFontSize`.
pub const MAX_FONT_SIZE: f32 = 10_000.0;

/// The largest size in device px that the rasterizer's outlines take: [`MAX_FONT_SIZE`] times a scale of 8 (Windows
/// stops at 5, `nexus-shot` at 4).
pub const MAX_DEVICE_FONT_SIZE: f32 = MAX_FONT_SIZE * 8.0;

/// A usable font size: not finite or not positive → 0, at most [`MAX_FONT_SIZE`].
pub(crate) fn sanitize_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 { size.min(MAX_FONT_SIZE) } else { 0.0 }
}

/// Like [`sanitize_size`] for a size in device px: at most [`MAX_DEVICE_FONT_SIZE`].
pub(crate) fn sanitize_device_size(size: f32) -> f32 {
    if size.is_finite() && size > 0.0 { size.min(MAX_DEVICE_FONT_SIZE) } else { 0.0 }
}

/// Chrome's default fonts on Windows: serif, sans-serif, monospace, cursive, fantasy, system-ui.
const SYSTEM_GENERICS: [&str; 6] = ["Times New Roman", "Arial", "Consolas", "Comic Sans MS", "Impact", "Segoe UI"];

/// Families tried, in order, for characters no font of a group covers (Windows).
const SYSTEM_FALLBACK: &[&str] = &[
    "Segoe UI",
    "Segoe UI Symbol",
    "Segoe UI Emoji",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Gadugi",
    "Segoe UI Historic",
    "Microsoft Himalaya",
    "Mongolian Baiti",
    "Myanmar Text",
    "Sylfaen",
];

/// The per-character font choice cache holds at most this many entries.
const CHAR_CACHE_LIMIT: usize = 4096;

pub(crate) struct Group {
    pub(crate) faces: Vec<FaceId>,
    weight: u16,
    italic: bool,
    /// Faces the page will bring once they are asked for, each with its place among `faces`.
    waiting: Vec<(usize, Arc<Promise>)>,
}

/// A face a page names with `@font-face` whose file is not here; see [`Fonts::promise_face`].
#[derive(Clone, Debug)]
struct Promise {
    key: usize,
    weight: u16,
    italic: bool,
    ranges: Vec<(u32, u32)>,
    /// Text that waits for it is not seen.
    hides: bool,
}

fn within(ranges: &[(u32, u32)], ch: char) -> bool {
    ranges.is_empty() || ranges.iter().any(|&(a, b)| (a..=b).contains(&(ch as u32)))
}

#[derive(Clone)]
pub(crate) struct Face {
    pub(crate) face: rustybuzz::Face<'static>,
    data: &'static [u8],
    index: u32,
    name: String,
    pub(crate) upem: f32,
    /// Metrics in font units.
    ascent: f32,
    descent: f32,
    line_gap: f32,
    x_height: f32,
    /// How the em box lies around the baseline: the typographic ascent and descent, together one em.
    em: (f32, f32),
    /// Which of the first characters it has a glyph for, by bits: nearly all text is made of them.
    low: [u64; LOW / 64],
    /// Takes the place of its text but paints nothing.
    ghost: bool,
}

/// See [`Face::low`].
const LOW: usize = 0x300;

impl Face {
    fn new(face: rustybuzz::Face<'static>, data: &'static [u8], index: u32, name: String) -> Face {
        let upem = face.units_per_em().max(1) as f32;
        let (ascent, descent, line_gap) = directwrite_metrics(&face);
        let x_height = face.x_height().filter(|&x| x > 0).map_or(upem * 0.5, f32::from);
        let typo = face.tables().os2.map(|o| (f32::from(o.typographic_ascender()), -f32::from(o.typographic_descender())));
        let (up, down) = typo.filter(|&(up, down)| up > 0.0 && down >= 0.0).unwrap_or((ascent, descent));
        let em = if up + down > 0.0 { (up / (up + down), down / (up + down)) } else { (1.0, 0.0) };
        let mut low = [0; LOW / 64];
        for c in (0..LOW).filter(|&c| char::from_u32(c as u32).is_some_and(|c| face.glyph_index(c).is_some())) {
            low[c / 64] |= 1 << (c % 64);
        }
        Face { face, data, index, name, upem, ascent, descent, line_gap, x_height, em, low, ghost: false }
    }
}

/// Ascent, descent and line gap as DirectWrite reports them, which is what Chrome uses on
/// Windows: the typographic values if the font asks for them, else usWinAscent/usWinDescent
/// with the rest of the hhea line spacing as gap, else hhea.
fn directwrite_metrics(face: &ttf_parser::Face) -> (f32, f32, f32) {
    let hhea = face.tables().hhea;
    let (ha, hd, hg) = (f32::from(hhea.ascender), -f32::from(hhea.descender), f32::from(hhea.line_gap));
    match face.tables().os2 {
        Some(os2) if os2.use_typographic_metrics() => (
            f32::from(os2.typographic_ascender()),
            -f32::from(os2.typographic_descender()),
            f32::from(os2.typographic_line_gap()).max(0.0),
        ),
        Some(os2) if os2.windows_ascender() != 0 || os2.windows_descender() != 0 => {
            let (wa, wd) = (f32::from(os2.windows_ascender()), -f32::from(os2.windows_descender()));
            (wa, wd, ((ha + hd + hg) - (wa + wd)).max(0.0))
        }
        _ => (ha, hd, hg.max(0.0)),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Name(String),
    Generic(u8),
}

/// The last [`Fonts::id`] handed out.
static FONTS_ID: AtomicU64 = AtomicU64::new(0);

/// The sfnt font inside a WOFF or WOFF2 file; `data` itself for anything else. `None` when the file is a broken
/// web font.
pub fn webfont_sfnt(data: Vec<u8>) -> Option<Vec<u8>> {
    if data.starts_with(b"wOFF") {
        wuff::decompress_woff1(&data).ok()
    } else if data.starts_with(b"wOF2") {
        wuff::decompress_woff2(&data).ok()
    } else {
        Some(data)
    }
}

/// How well a `@font-face` of `weight` and `italic` fits text that wants `for_weight` and `for_italic`: the least first.
pub fn face_rank(weight: u16, italic: bool, for_weight: u16, for_italic: bool) -> (bool, u16) {
    (italic != for_italic, weight.abs_diff(for_weight))
}

/// One face a page brought and the `@font-face` descriptors it stands for.
#[derive(Clone, Copy, Debug)]
struct PageFace {
    face: FaceId,
    weight: u16,
    italic: bool,
}

/// A font file a page brought and the `unicode-range` it came with.
type WebFile = (Arc<Vec<u8>>, Vec<(u32, u32)>);

/// Families, weight, italic and [`Fonts::reveal`].
type GroupKey = (Vec<Key>, u16, bool, bool);

/// Fonts of the system (or a fixed set for tests), with cached family groups and faces.
///
/// A [`FaceId`] (and a [`GroupId`]) is an index into the `Fonts` that gave it out: use it only with that
/// instance. `GlyphCache` notices another instance by [`Fonts::id`] and starts empty.
pub struct Fonts {
    id: u64,
    pending: Option<JoinHandle<Database>>,
    db: Database,
    /// Family names for serif, sans-serif, monospace, cursive, fantasy, system-ui.
    generics: [String; 6],
    /// Lowercase family name → name as stored in the database.
    names: HashMap<String, String>,
    pub(crate) faces: Vec<Face>,
    by_id: HashMap<fontdb::ID, FaceId>,
    pub(crate) groups: Vec<Group>,
    group_cache: HashMap<GroupKey, GroupId>,
    /// The faces of the page that are not here: lowercase CSS family → its faces, in the order of the rules.
    promised: HashMap<String, Vec<Arc<Promise>>>,
    /// The keys of those that some text needs; see [`Fonts::take_asked`].
    asked: HashSet<usize>,
    /// The face that paints nothing in place of another.
    ghosts: HashMap<FaceId, FaceId>,
    /// Text that waits for its face is seen all the same; see [`Fonts::reveal`].
    reveal: bool,
    /// The page whose faces are in `css_faces`; see [`Fonts::begin_page`].
    page: Option<u64>,
    /// See [`Fonts::version`].
    faces_version: u64,
    /// Faces the page brought with `@font-face`: lowercase CSS family → its faces, in load order.
    css_faces: HashMap<String, Vec<PageFace>>,
    /// The faces of the program itself: lowercase family → its faces.
    built_in: HashMap<String, Vec<PageFace>>,
    /// Every font file a page has brought, so that it is loaded once.
    web_faces: HashMap<WebFile, Vec<FaceId>>,
    /// The `unicode-range` of the page faces that have one, by [`FaceId`].
    page_ranges: HashMap<FaceId, Vec<(u32, u32)>>,
    /// Families for characters a group does not cover, in order.
    fallback_names: Vec<String>,
    /// Resolved fallback faces per (weight, italic).
    fallback_faces: HashMap<(u16, bool), Vec<FaceId>>,
    char_cache: HashMap<(GroupId, char), FaceId>,
    /// The same of the other pages in use at the same time (frames), by page.
    beside: HashMap<u64, PageFonts>,
    pub(crate) shaper: crate::shape::Shaper,
}

/// What [`Fonts`] knows for one page only.
#[derive(Default)]
struct PageFonts {
    faces_version: u64,
    css_faces: HashMap<String, Vec<PageFace>>,
    page_ranges: HashMap<FaceId, Vec<(u32, u32)>>,
    promised: HashMap<String, Vec<Arc<Promise>>>,
    asked: HashSet<usize>,
    group_cache: HashMap<GroupKey, GroupId>,
    char_cache: HashMap<(GroupId, char), FaceId>,
}

impl Fonts {
    fn empty(generics: [String; 6], fallback_names: Vec<String>) -> Fonts {
        Fonts {
            id: FONTS_ID.fetch_add(1, Ordering::Relaxed) + 1,
            pending: None,
            db: Database::new(),
            generics,
            names: HashMap::new(),
            faces: Vec::new(),
            by_id: HashMap::new(),
            groups: Vec::new(),
            group_cache: HashMap::new(),
            promised: HashMap::new(),
            asked: HashSet::new(),
            ghosts: HashMap::new(),
            reveal: false,
            page: None,
            faces_version: 0,
            css_faces: HashMap::new(),
            built_in: HashMap::new(),
            web_faces: HashMap::new(),
            page_ranges: HashMap::new(),
            fallback_names,
            fallback_faces: HashMap::new(),
            char_cache: HashMap::new(),
            beside: HashMap::new(),
            shaper: Default::default(),
        }
    }

    /// The installed fonts. The scan runs on a background thread; this returns at once and
    /// the first query waits for it.
    pub fn system() -> Fonts {
        let mut fonts = Fonts::empty(SYSTEM_GENERICS.map(String::from), SYSTEM_FALLBACK.iter().map(|&s| s.to_owned()).collect());
        let scan = std::thread::Builder::new().name("nexus-fonts".into()).spawn(|| {
            let mut db = Database::new();
            db.load_system_fonts();
            db
        });
        match scan {
            Ok(handle) => fonts.pending = Some(handle),
            Err(_) => {
                fonts.db.load_system_fonts();
                fonts.finish();
            }
        }
        fonts
    }

    /// Only the given fonts; every generic family means `default_family`.
    pub fn from_static(fonts: &[&'static [u8]], default_family: &str) -> Fonts {
        let mut f = Fonts::empty(std::array::from_fn(|_| default_family.to_owned()), Vec::new());
        for &data in fonts {
            f.db.load_font_source(Source::Binary(Arc::new(data)));
        }
        f.finish();
        for face in f.db.faces() {
            if let Some((name, _)) = face.families.first() {
                if !f.fallback_names.contains(name) {
                    f.fallback_names.push(name.clone());
                }
            }
        }
        f
    }

    fn finish(&mut self) {
        if self.db.is_empty() {
            self.db.load_font_source(Source::Binary(Arc::new(testfont::test())));
        }
        for face in self.db.faces() {
            for (name, _) in &face.families {
                self.names.entry(name.to_lowercase()).or_insert_with(|| name.clone());
            }
        }
    }

    /// Waits for the background scan of [`Fonts::system`], if it is still running.
    pub fn ready(&mut self) {
        if let Some(handle) = self.pending.take() {
            self.db = handle.join().unwrap_or_else(|_| Database::new());
            self.finish();
        }
    }

    /// The database name of `family`, if such a family is installed.
    fn canonical(&self, family: &Family) -> Option<String> {
        let wanted = match *family {
            Family::Name(n) => n.trim(),
            Family::Serif => &self.generics[0],
            Family::SansSerif => &self.generics[1],
            Family::Monospace => &self.generics[2],
            Family::Cursive => &self.generics[3],
            Family::Fantasy => &self.generics[4],
            Family::SystemUi => &self.generics[5],
        };
        let lower = wanted.to_lowercase();
        if let Some(name) = self.names.get(&lower) {
            return Some(name.clone());
        }
        let alias = match lower.as_str() {
            "times" => "times new roman",
            "helvetica" => "arial",
            "courier" => "courier new",
            _ => lower.as_str(),
        };
        if let Some(name) = self.names.get(alias) {
            return Some(name.clone());
        }
        // Not installed (Linux, macOS): the metric-compatible or common stand-ins of the Windows defaults.
        let stand_ins: &[&str] = match alias {
            "arial" | "helvetica neue" | "segoe ui" | "system-ui" | "-apple-system" | "blinkmacsystemfont" | "roboto" => {
                &["liberation sans", "helvetica", "dejavu sans", "inter", "freesans"]
            }
            "times new roman" | "georgia" | "palatino" | "cambria" => &["liberation serif", "dejavu serif", "freeserif"],
            "consolas" | "courier new" | "menlo" | "monaco" | "sf mono" => &["liberation mono", "dejavu sans mono", "freemono"],
            "comic sans ms" | "impact" => &["liberation sans", "dejavu sans"],
            _ => return None,
        };
        stand_ins.iter().find_map(|n| self.names.get(*n).cloned())
    }

    /// The faces for a `font-family` list at `weight` (1–1000) and style.
    pub fn group(&mut self, families: &[Family<'_>], weight: u16, italic: bool) -> GroupId {
        self.ready();
        let weight = weight.clamp(1, 1000);
        let key: Vec<Key> = families
            .iter()
            .map(|f| match *f {
                Family::Name(n) => Key::Name(n.trim().to_lowercase()),
                Family::Serif => Key::Generic(0),
                Family::SansSerif => Key::Generic(1),
                Family::Monospace => Key::Generic(2),
                Family::Cursive => Key::Generic(3),
                Family::Fantasy => Key::Generic(4),
                Family::SystemUi => Key::Generic(5),
            })
            .collect();
        let cache_key = (key, weight, italic, self.reveal);
        if let Some(&g) = self.group_cache.get(&cache_key) {
            return g;
        }

        let (mut faces, mut waiting) = (Vec::new(), Vec::new());
        for family in families {
            let mut beside = Vec::new();
            if let Family::Name(name) = family && !self.promised.is_empty() {
                // Only what comes before the faces that are here.
                let name = name.trim().to_lowercase();
                let rank = |w: u16, i: bool| face_rank(w, i, weight, italic);
                let here = self.css_faces.get(&name).and_then(|l| l.iter().map(|f| rank(f.weight, f.italic)).min());
                let mut list: Vec<_> = self.promised.get(&name).into_iter().flatten().rev().cloned().collect();
                list.sort_by_key(|p| rank(p.weight, p.italic));
                for p in list {
                    // One that fits no better is for the characters those here have not.
                    match here {
                        Some(h) if rank(p.weight, p.italic) > h => break,
                        Some(h) if rank(p.weight, p.italic) == h => beside.push(p),
                        _ => waiting.push((faces.len(), p)),
                    }
                }
            }
            let mut found = match *family {
                Family::Name(name) => self.page_faces(name, weight, italic),
                _ => Vec::new(),
            };
            if let (true, Family::Name(name)) = (found.is_empty(), family) {
                let faces = self.built_in.get(&name.trim().to_lowercase());
                found.extend(faces.and_then(|f| f.iter().min_by_key(|f| f.weight.abs_diff(weight))).map(|f| f.face));
            }
            if found.is_empty() {
                if let Some(face) = self.canonical(family).and_then(|name| self.query(&name, weight, italic)) {
                    found.push(face);
                }
            }
            for face in found {
                if !faces.contains(&face) {
                    faces.push(face);
                }
            }
            waiting.extend(beside.into_iter().map(|p| (faces.len(), p)));
        }
        if faces.is_empty() {
            let face = match self.canonical(&Family::Serif).and_then(|name| self.query(&name, weight, italic)) {
                Some(face) => face,
                None => match self.first_loadable() {
                    Some(face) => face,
                    None => self.last_resort(),
                },
            };
            faces.push(face);
        }

        let g = GroupId(self.groups.len() as u32);
        self.groups.push(Group { faces, weight, italic, waiting });
        self.group_cache.insert(cache_key, g);
        g
    }

    /// Makes `page` the page whose `@font-face` faces count, dropping those of the page before; true when `page`
    /// still has to add its own.
    pub fn begin_page(&mut self, page: u64) -> bool {
        if self.page == Some(page) {
            return false;
        }
        if self.beside.contains_key(&page) {
            return self.begin_page_beside(page);
        }
        self.beside.clear();
        self.page = Some(page);
        if !self.css_faces.is_empty() || !self.promised.is_empty() {
            self.css_faces.clear();
            self.page_ranges.clear();
            self.promised.clear();
            self.asked.clear();
            self.faces_changed();
        }
        true
    }

    /// Like [`Fonts::begin_page`], but the page before is kept: a page and its frames take turns. Every page has groups
    /// of its own, so that what was shaped with one page's faces is never shown in another.
    pub fn begin_page_beside(&mut self, page: u64) -> bool {
        if self.page == Some(page) {
            return false;
        }
        let known = self.beside.remove(&page);
        let new = known.is_none();
        let next = known.unwrap_or_default();
        let before = PageFonts {
            faces_version: std::mem::replace(&mut self.faces_version, next.faces_version),
            css_faces: std::mem::replace(&mut self.css_faces, next.css_faces),
            page_ranges: std::mem::replace(&mut self.page_ranges, next.page_ranges),
            promised: std::mem::replace(&mut self.promised, next.promised),
            asked: std::mem::replace(&mut self.asked, next.asked),
            group_cache: std::mem::replace(&mut self.group_cache, next.group_cache),
            char_cache: std::mem::replace(&mut self.char_cache, next.char_cache),
        };
        if let Some(p) = self.page.replace(page) {
            self.beside.insert(p, before);
        }
        new
    }

    /// The page is gone: its faces are not needed any more.
    pub fn end_page(&mut self, page: u64) {
        self.beside.remove(&page);
    }

    /// Adds a font of the program itself under a family name of its own, for all pages;
    /// false when `data` is no font. Call it before the first group is made.
    pub fn add_built_in(&mut self, family: &str, weight: u16, data: &'static [u8]) -> bool {
        let Some(face) = rustybuzz::Face::from_slice(data, 0) else { return false };
        let id = FaceId(self.faces.len() as u32);
        self.faces.push(Face::new(face, data, 0, format!("{family} {weight}")));
        self.built_in.entry(family.to_lowercase()).or_default().push(PageFace { face: id, weight, italic: false });
        true
    }

    /// Registers a face a page brought with `@font-face` under its CSS family; false when `data` is no font.
    /// WOFF and WOFF2 become the sfnt font they package first. `ranges` is the rule's `unicode-range` (empty for
    /// every code point). A later face of the same family and weight replaces the earlier one for new groups.
    pub fn add_face(&mut self, family: &str, weight: u16, italic: bool, ranges: Vec<(u32, u32)>, data: Vec<u8>) -> bool {
        self.ready();
        let Some(data) = webfont_sfnt(data) else { return false };
        let faces = self.web_faces(Arc::new(data), ranges.clone());
        for &face in &faces {
            self.css_faces
                .entry(family.trim().to_lowercase())
                .or_default()
                .push(PageFace { face, weight: weight.clamp(1, 1000), italic });
            if !ranges.is_empty() {
                self.page_ranges.insert(face, ranges.clone());
            }
        }
        if !faces.is_empty() {
            self.faces_changed();
        }
        !faces.is_empty()
    }

    /// The same text may look different from now on.
    fn faces_changed(&mut self) {
        self.faces_version = FONTS_ID.fetch_add(1, Ordering::Relaxed) + 1;
        self.group_cache.clear();
        self.char_cache.clear();
        self.shaper.forget();
    }

    /// Like [`Fonts::add_face`] for a file that is not here: the first text that needs it asks for `key` (see
    /// [`Fonts::take_asked`]). Until [`Fonts::end_promises`] another face stands in for it; with `hides` its text takes
    /// up room but is not seen.
    pub fn promise_face(&mut self, key: usize, family: &str, weight: u16, italic: bool, ranges: Vec<(u32, u32)>, hides: bool) {
        let promise = Promise { key, weight: weight.clamp(1, 1000), italic, ranges, hides };
        self.promised.entry(family.trim().to_lowercase()).or_default().push(Arc::new(promise));
        self.faces_changed();
    }

    /// The promises `over` says are over: the file is here (see [`Fonts::add_face`]) or cannot be had.
    pub fn end_promises(&mut self, over: impl Fn(usize) -> bool) {
        for list in self.promised.values_mut() {
            list.retain(|p| !over(p.key));
        }
        self.promised.retain(|_, list| !list.is_empty());
        self.faces_changed();
    }

    /// Text that waits for the promised faces `which` is seen from now on, in another face.
    pub fn show_waiting(&mut self, which: impl Fn(usize) -> bool) {
        for p in self.promised.values_mut().flatten().filter(|p| p.hides && which(p.key)) {
            Arc::make_mut(p).hides = false;
        }
        self.faces_changed();
    }

    /// The promised faces some text needed since the last call.
    pub fn take_asked(&mut self) -> Vec<usize> {
        let mut keys: Vec<usize> = self.asked.drain().collect();
        keys.sort_unstable();
        keys
    }

    /// While `on`, text that waits for its face is seen in another, for a picture that is not painted again when the
    /// face comes (a canvas).
    pub fn reveal(&mut self, on: bool) {
        self.reveal = on;
    }

    /// `face` without a picture.
    fn ghost_of(&mut self, face: FaceId) -> FaceId {
        if let Some(&ghost) = self.ghosts.get(&face) {
            return ghost;
        }
        let ghost = FaceId(self.faces.len() as u32);
        self.faces.push(Face { ghost: true, ..self.faces[face.0 as usize].clone() });
        self.ghosts.insert(face, ghost);
        ghost
    }

    /// The faces in the font file `data`, loaded only the first time: a loaded face stays in memory for the rest of
    /// the process. They leave the database at once, so only their CSS family finds them, never their own name or
    /// the fallback. The same file under another `unicode-range` is loaded again, as ranges belong to a face.
    fn web_faces(&mut self, data: Arc<Vec<u8>>, ranges: Vec<(u32, u32)>) -> Vec<FaceId> {
        let key = (data, ranges);
        if let Some(faces) = self.web_faces.get(&key) {
            return faces.clone();
        }
        let ids = self.db.load_font_source(Source::Binary(key.0.clone()));
        let mut faces = Vec::new();
        for id in ids {
            faces.extend(self.load(id));
            self.db.remove_face(id);
        }
        self.web_faces.insert(key, faces.clone());
        faces
    }

    /// The faces the page registered for `family`, best first: same style, then the nearest weight, newest first.
    /// All of them stay in the group, so a face whose `unicode-range` excludes a character leaves it to the next.
    fn page_faces(&self, family: &str, weight: u16, italic: bool) -> Vec<FaceId> {
        let Some(list) = self.css_faces.get(&family.trim().to_lowercase()) else { return Vec::new() };
        let mut list = list.clone();
        list.reverse();
        list.sort_by_key(|f| face_rank(f.weight, f.italic, weight, italic));
        list.into_iter().map(|f| f.face).collect()
    }

    fn query(&mut self, family: &str, weight: u16, italic: bool) -> Option<FaceId> {
        let query = Query {
            families: &[fontdb::Family::Name(family)],
            weight: Weight(weight),
            stretch: Stretch::Normal,
            style: if italic { Style::Italic } else { Style::Normal },
        };
        let id = self.db.query(&query)?;
        self.load(id)
    }

    fn first_loadable(&mut self) -> Option<FaceId> {
        let ids: Vec<fontdb::ID> = self.db.faces().map(|f| f.id).collect();
        ids.into_iter().find_map(|id| self.load(id))
    }

    /// The built-in test font, used when no installed font can be loaded.
    fn last_resort(&mut self) -> FaceId {
        let ids = self.db.load_font_source(Source::Binary(Arc::new(testfont::test())));
        ids.first().and_then(|&id| self.load(id)).expect("built-in font loads")
    }

    /// Loads face `id` once; later calls return the same [`FaceId`].
    pub(crate) fn load(&mut self, id: fontdb::ID) -> Option<FaceId> {
        if let Some(&face) = self.by_id.get(&id) {
            return Some(face);
        }
        let (source, index) = self.db.face_source(id)?;
        let data = match source {
            Source::Binary(data) => store::leak(data),
            Source::File(path) | Source::SharedFile(path, _) => {
                let db = &mut self.db;
                // SAFETY: the file is mapped read-only. Like every program that maps font
                // files, we accept that a font replaced while mapped may read inconsistently.
                store::file(&path, || unsafe { db.make_shared_face_data(id) }.map(|(data, _)| data))?
            }
        };
        let face = rustybuzz::Face::from_slice(data, index)?;
        let name = self.db.face(id).map(|info| info.post_script_name.clone()).unwrap_or_default();
        let fid = FaceId(self.faces.len() as u32);
        self.faces.push(Face::new(face, data, index, name));
        self.by_id.insert(id, fid);
        Some(fid)
    }

    /// The primary (first) face of `group`.
    pub fn primary(&self, group: GroupId) -> FaceId {
        self.groups[group.0 as usize].faces[0]
    }

    fn covers(&self, face: FaceId, ch: char) -> bool {
        if let Some(ranges) = self.page_ranges.get(&face) {
            if !within(ranges, ch) {
                return false;
            }
        }
        let face = &self.faces[face.0 as usize];
        match face.low.get(ch as usize / 64) {
            Some(bits) => bits >> (ch as usize % 64) & 1 == 1,
            None => face.face.glyph_index(ch).is_some(),
        }
    }

    /// The face that draws `ch` for `group`: the first face of the group that covers it,
    /// else the first fallback face that does, else the primary face (`.notdef`).
    pub(crate) fn face_for_char(&mut self, group: GroupId, ch: char) -> FaceId {
        let primary = self.primary(group);
        if self.groups[group.0 as usize].waiting.is_empty() && self.covers(primary, ch) {
            return primary;
        }
        if let Some(&face) = self.char_cache.get(&(group, ch)) {
            return face;
        }
        let g = &self.groups[group.0 as usize];
        let (weight, italic) = (g.weight, g.italic);
        let at = g.faces.iter().position(|&f| self.covers(f, ch));
        let in_group = at.map(|i| g.faces[i]);
        let waits = g.waiting.iter().find(|(place, p)| at.is_none_or(|i| *place <= i) && within(&p.ranges, ch)).map(|(_, p)| (p.key, p.hides));
        let face = match in_group {
            Some(face) => face,
            None => {
                let fallback = self.fallback_faces(weight, italic);
                fallback.into_iter().find(|&f| self.covers(f, ch)).unwrap_or(primary)
            }
        };
        let face = match waits {
            Some((key, hides)) => {
                self.asked.insert(key);
                if hides && !self.reveal { self.ghost_of(face) } else { face }
            }
            None => face,
        };
        if self.char_cache.len() >= CHAR_CACHE_LIMIT {
            self.char_cache.clear();
        }
        self.char_cache.insert((group, ch), face);
        face
    }

    fn fallback_faces(&mut self, weight: u16, italic: bool) -> Vec<FaceId> {
        if let Some(faces) = self.fallback_faces.get(&(weight, italic)) {
            return faces.clone();
        }
        let mut faces = Vec::new();
        for name in self.fallback_names.clone() {
            let found = self.canonical(&Family::Name(&name)).and_then(|n| self.query(&n, weight, italic));
            if let Some(face) = found.filter(|f| !faces.contains(f)) {
                faces.push(face);
            }
        }
        self.fallback_faces.insert((weight, italic), faces.clone());
        faces
    }

    /// Metrics of `face` at `size` px (clamped to [0, [`MAX_FONT_SIZE`]]).
    pub fn metrics(&self, face: FaceId, size: f32) -> FontMetrics {
        let f = &self.faces[face.0 as usize];
        let s = sanitize_size(size);
        let px = |units: f32| units * s / f.upem;
        FontMetrics { ascent: px(f.ascent), descent: px(f.descent), line_gap: px(f.line_gap), x_height: px(f.x_height) }
    }

    /// How far the em box of `face` at `size` px reaches above and below the baseline.
    pub fn em_box(&self, face: FaceId, size: f32) -> (f32, f32) {
        let (up, down) = self.faces[face.0 as usize].em;
        (up * sanitize_size(size), down * sanitize_size(size))
    }

    /// Identifies this instance: different for every `Fonts` of the process, never 0.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// Says which faces text is shaped with now: the same as before means that the same text in the same style gets the
    /// same glyphs.
    pub fn version(&self) -> (u64, u64) {
        (self.id, self.faces_version)
    }

    /// PostScript name of `face`; empty for a face this instance has not loaded.
    pub fn face_name(&self, face: FaceId) -> &str {
        self.faces.get(face.0 as usize).map_or("", |f| &f.name)
    }

    /// The font file of `face` and the face's index in it (as loaded), for other font parsers; `None` for a face
    /// this instance has not loaded or that paints nothing.
    pub fn face_data(&self, face: FaceId) -> Option<(&'static [u8], u32)> {
        self.faces.get(face.0 as usize).filter(|f| !f.ghost).map(|f| (f.data, f.index))
    }

    /// What it takes to paint with these fonts, for another thread: the faces loaded so far under their numbers, and
    /// nothing to lay out text with. A [`GlyphCache`](crate::GlyphCache) used with it serves these fonts too.
    pub fn for_painting(&self) -> Fonts {
        let mut copy = Fonts::empty(Default::default(), Vec::new());
        copy.id = self.id;
        copy.faces = self.faces.clone();
        copy
    }

    /// Number of faces loaded so far.
    pub fn loaded_faces(&self) -> usize {
        self.faces.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unicode_range_limits_where_a_page_face_draws() {
        let mut f = Fonts::from_static(&[testfont::test(), testfont::fallback()], "Test");
        // Two subsets of one family: capitals from the bold face, small letters from the regular one.
        assert!(f.add_face("Range", 400, false, vec![(0x41, 0x5A)], testfont::test_bold().to_vec()));
        assert!(f.add_face("Range", 400, false, vec![(0x61, 0x7A)], testfont::test().to_vec()));
        let g = f.group(&[Family::Name("Range")], 400, false);
        let name = |f: &mut Fonts, ch: char| {
            let face = f.face_for_char(g, ch);
            f.face_name(face).to_owned()
        };
        assert_eq!(name(&mut f, 'A'), "Test-Bold");
        assert_eq!(name(&mut f, 'a'), "Test-Regular");
        // Outside both ranges the installed faces draw.
        assert_eq!(name(&mut f, '0'), "Test-Regular");
    }
}
