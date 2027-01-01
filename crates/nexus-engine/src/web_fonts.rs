//! The `@font-face` files of a page that is shown before they are here: a file is fetched once some text needs it (CSS
//! Fonts 4 §4.9), on threads of its own, and [`crate::Page::take_fonts`] brings what came into the page.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use nexus_css::{ComputedStyle, ContentC, Display, FontDisplay, FontFace, FontFamily, FontStyle, StyleMap};
use nexus_dom::{Document, NodeData};
use nexus_text::{face_rank, webfont_sfnt};
use url::Url;

use crate::late::Wake;
use crate::{PageFont, MAX_FONTS};

/// Text in a font with `font-display: auto` or `block` is not seen for this long, then it shows in another one; a font
/// with `fallback` that takes longer is not used at all.
const BLOCK: Duration = Duration::from_secs(3);
/// A font with `font-display: optional` that takes longer is not used.
const SHORT: Duration = Duration::from_millis(100);
/// Files fetched at the same time.
const WORKERS: usize = 6;

/// How a page gets its fonts later.
pub struct LateFonts {
    pub fetch: Arc<dyn Fn(&Url) -> Option<Vec<u8>> + Send + Sync>,
    /// Called from any thread when something came and nobody has looked since.
    pub wake: Wake,
}

#[derive(Default)]
struct Goods {
    wanted: VecDeque<(usize, Url)>,
    workers: usize,
    /// The number of a file, the font in it and when it was here.
    came: Vec<(usize, Option<Vec<u8>>, Instant)>,
    /// Files whose block period is over.
    overdue: Vec<usize>,
}

impl Goods {
    fn nothing_new(&self) -> bool {
        self.came.is_empty() && self.overdue.is_empty()
    }
}

/// Where the files arrive. The page holds it; when the page is gone, nothing more is fetched.
struct Shelf {
    goods: Mutex<Goods>,
    filled: Condvar,
    fetch: Arc<dyn Fn(&Url) -> Option<Vec<u8>> + Send + Sync>,
    wake: Mutex<Wake>,
}

impl Shelf {
    fn lock(&self) -> MutexGuard<'_, Goods> {
        self.goods.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn put(&self, fill: impl FnOnce(&mut Goods)) {
        let first = {
            let mut g = self.lock();
            let before = g.nothing_new();
            fill(&mut g);
            before && !g.nothing_new()
        };
        self.filled.notify_all();
        if first {
            (self.wake.lock().unwrap_or_else(|e| e.into_inner()))();
        }
    }

    fn work(shelf: &Weak<Shelf>) {
        loop {
            let Some(s) = shelf.upgrade() else { return };
            let (file, url) = {
                let mut g = s.lock();
                let Some(next) = g.wanted.pop_front() else {
                    g.workers -= 1;
                    return;
                };
                next
            };
            let fetch = s.fetch.clone();
            drop(s);
            // A broken file must not take the thread with it: the page waits for an answer.
            let data = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| fetch(&url).and_then(webfont_sfnt))).unwrap_or(None);
            let Some(s) = shelf.upgrade() else { return };
            s.put(|g| g.came.push((file, data, Instant::now())));
        }
    }
}

struct File {
    url: Url,
    asked: Option<Instant>,
    /// It came or cannot be had.
    settled: bool,
}

struct Face {
    family: Arc<str>,
    weight: u16,
    italic: bool,
    ranges: Vec<(u32, u32)>,
    display: FontDisplay,
    file: usize,
}

/// What a page does with the fonts that are not here.
pub(crate) struct Desk {
    shelf: Arc<Shelf>,
    files: Vec<File>,
    /// In the order of the rules; a face is known to [`nexus_text::Fonts`] by its place here.
    faces: Vec<Face>,
    /// How many of them [`nexus_text::Fonts`] was told of.
    told: usize,
}

/// What came, by [`Desk::take`].
#[derive(Default)]
pub(crate) struct Came {
    pub fonts: Vec<PageFont>,
    /// The faces nobody has to wait for any more.
    pub over: HashSet<usize>,
    /// The faces whose text is to be seen in another font from now on.
    pub overdue: HashSet<usize>,
}

impl Desk {
    pub fn new(from: LateFonts) -> Desk {
        let shelf = Shelf { goods: Mutex::default(), filled: Condvar::new(), fetch: from.fetch, wake: Mutex::new(from.wake) };
        Desk { shelf: Arc::new(shelf), files: Vec::new(), faces: Vec::new(), told: 0 }
    }

    /// Takes over the rules that are new.
    pub fn add(&mut self, rules: &[&FontFace], base: Option<&Url>) {
        for rule in rules {
            let Some(source) = rule.sources.iter().find(|s| crate::readable_format(s.format.as_deref())) else { continue };
            let Some(url) = crate::absolute(base, &source.url) else { continue };
            let file = self.files.iter().position(|f| f.url == url);
            let same = |f: &Face| Some(f.file) == file && (f.weight, f.italic) == (rule.weight, rule.italic) && f.family == rule.family && f.ranges == rule.unicode_range;
            if file.is_some() && self.faces.iter().any(same) {
                continue;
            }
            let file = file.unwrap_or_else(|| {
                self.files.push(File { url, asked: None, settled: false });
                self.files.len() - 1
            });
            self.faces.push(Face {
                family: rule.family.clone(),
                weight: rule.weight,
                italic: rule.italic,
                ranges: rule.unicode_range.clone(),
                display: rule.display,
                file,
            });
        }
    }

    /// Tells `fonts` of the faces it does not know, all of them if it is `new` to this page.
    pub fn tell(&mut self, fonts: &mut nexus_text::Fonts, new: bool) {
        let from = if new { 0 } else { self.told };
        for (i, f) in self.faces.iter().enumerate().skip(from).filter(|(_, f)| !self.files[f.file].settled) {
            let waited = self.files[f.file].asked.is_some_and(|t| t.elapsed() >= BLOCK);
            let hides = matches!(f.display, FontDisplay::Auto | FontDisplay::Block) && !waited;
            fonts.promise_face(i, &f.family, f.weight, f.italic, f.ranges.clone(), hides);
        }
        self.told = self.faces.len();
    }

    /// Has the files of `faces` fetched, each once.
    pub fn ask(&mut self, faces: impl IntoIterator<Item = usize>) {
        let mut asked = self.files.iter().filter(|f| f.asked.is_some()).count();
        let (mut new, mut blocks) = (Vec::new(), Vec::new());
        for i in faces {
            let Some(face) = self.faces.get(i) else { continue };
            let file = &mut self.files[face.file];
            if file.asked.is_some() || asked >= MAX_FONTS {
                continue;
            }
            asked += 1;
            file.asked = Some(Instant::now());
            new.push((face.file, file.url.clone()));
            if matches!(face.display, FontDisplay::Auto | FontDisplay::Block) {
                blocks.push(face.file);
            }
        }
        if new.is_empty() {
            return;
        }
        let more = {
            let mut g = self.shelf.lock();
            g.wanted.extend(new);
            let more = g.wanted.len().min(WORKERS.saturating_sub(g.workers));
            g.workers += more;
            more
        };
        for _ in 0..more {
            let shelf = Arc::downgrade(&self.shelf);
            if std::thread::Builder::new().name("page fonts".into()).spawn(move || Shelf::work(&shelf)).is_err() {
                // Without a thread the page waits for its fonts.
                Shelf::work(&Arc::downgrade(&self.shelf));
            }
        }
        if !blocks.is_empty() {
            let shelf = Arc::downgrade(&self.shelf);
            let _ = std::thread::Builder::new().name("font display".into()).spawn(move || {
                std::thread::sleep(BLOCK);
                if let Some(s) = shelf.upgrade() {
                    s.put(|g| g.overdue.extend(blocks));
                }
            });
        }
    }

    /// Whether a file is on its way.
    pub fn loading(&self) -> bool {
        self.files.iter().any(|f| f.asked.is_some() && !f.settled)
    }

    /// Waits up to `most` for the files on their way, without taking them.
    pub fn wait(&self, most: Duration) {
        let due = self.files.iter().filter(|f| f.asked.is_some() && !f.settled).count();
        drop(self.shelf.filled.wait_timeout_while(self.shelf.lock(), most, |g| g.came.len() < due));
    }

    /// Takes what came since the last call.
    pub fn take(&mut self) -> Came {
        let (came, overdue) = {
            let mut g = self.shelf.lock();
            (std::mem::take(&mut g.came), std::mem::take(&mut g.overdue))
        };
        let mut out = Came::default();
        for (i, f) in self.faces.iter().enumerate() {
            if overdue.contains(&f.file) && !self.files[f.file].settled {
                out.overdue.insert(i);
            }
        }
        for (file, data, at) in came {
            self.files[file].settled = true;
            let took = self.files[file].asked.map_or(Duration::ZERO, |t| at.saturating_duration_since(t));
            for (i, f) in self.faces.iter().enumerate().filter(|(_, f)| f.file == file) {
                out.over.insert(i);
                let late = match f.display {
                    FontDisplay::Optional => took > SHORT,
                    FontDisplay::Fallback => took > BLOCK + SHORT,
                    _ => false,
                };
                if let Some(data) = data.as_ref().filter(|_| !late) {
                    let (family, ranges) = (f.family.clone(), f.ranges.clone());
                    out.fonts.push(PageFont { family, weight: f.weight, italic: f.italic, ranges, data: data.clone() });
                }
            }
        }
        out
    }

    /// The faces the text of the document will need, as far as that can be seen without the fonts of the system:
    /// fetching them need not wait for the layout.
    pub fn needed(&self, doc: &Document, styles: &StyleMap) -> Vec<usize> {
        if self.faces.is_empty() {
            return Vec::new();
        }
        let mut used = Used::default();
        let mut stack = vec![doc.root()];
        while let Some(n) = stack.pop() {
            if let NodeData::Text(text) = &doc.node(n).data {
                if let Some(style) = doc.node(n).parent.and_then(|p| styles.get(p)) {
                    used.note(style, text);
                }
                continue;
            }
            if styles.get(n).is_some_and(|s| s.reset.display == Display::None) {
                continue;
            }
            for style in [styles.before(n), styles.after(n)].into_iter().flatten() {
                if let ContentC::Items(parts) = &style.reset.content {
                    parts.iter().filter_map(|p| p.text()).for_each(|t| used.note(style, t));
                }
            }
            stack.extend(doc.children(n));
        }
        let mut by_family: HashMap<String, Vec<usize>> = HashMap::new();
        // The newest rule first, as `Fonts` has them.
        for (i, f) in self.faces.iter().enumerate().rev() {
            by_family.entry(f.family.trim().to_lowercase()).or_default().push(i);
        }
        let mut out = HashSet::new();
        for ((_, weight, style), (families, mut chars)) in used.0 {
            for family in families.iter() {
                let FontFamily::Named(name) = family else { break };
                // It may be installed.
                let Some(faces) = by_family.get(&name.trim().to_lowercase()) else { break };
                let mut faces = faces.clone();
                faces.sort_by_key(|&i| face_rank(self.faces[i].weight, self.faces[i].italic, weight, style == FontStyle::Italic));
                chars.retain(|&c| {
                    let face = faces.iter().find(|&&i| {
                        let ranges = &self.faces[i].ranges;
                        ranges.is_empty() || ranges.iter().any(|&(a, b)| (a..=b).contains(&(c as u32)))
                    });
                    out.extend(face);
                    face.is_none()
                });
            }
        }
        let mut out: Vec<usize> = out.into_iter().collect();
        out.sort_unstable();
        out
    }
}

/// The characters in each font: families (by their address, which the list beside it keeps), weight and style.
#[derive(Default)]
struct Used(HashMap<(*const FontFamily, u16, FontStyle), (Arc<[FontFamily]>, HashSet<char>)>);

impl Used {
    fn note(&mut self, style: &ComputedStyle, text: &str) {
        let s = &style.inherited;
        let mut chars = text.chars().filter(|c| !c.is_whitespace()).peekable();
        if chars.peek().is_some() {
            let key = (s.font_family.as_ptr(), s.font_weight, s.font_style);
            self.0.entry(key).or_insert_with(|| (s.font_family.clone(), HashSet::new())).1.extend(chars);
        }
    }
}
