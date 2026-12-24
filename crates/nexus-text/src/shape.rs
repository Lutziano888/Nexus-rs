//! Shaping: text is split into runs by font (per-character fallback) and script, and each
//! run is shaped with rustybuzz. Glyphs are stored in logical order, also for RTL runs.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::LazyLock;

use rustybuzz::{Direction, Feature, Script, ShapePlan, UnicodeBuffer};
use unicode_script::{Script as UScript, UnicodeScript};

use crate::fonts::{sanitize_size, Face, FaceId, Fonts, GroupId};

/// Largest letter or word spacing used, in px (the layout length limit).
const MAX_SPACING: f32 = 33_554_428.0;

/// What text is shaped with.
#[derive(Clone, Copy, Debug)]
pub struct ShapeStyle {
    pub group: GroupId,
    /// Font size in px.
    pub size: f32,
    /// Added after every character (cluster).
    pub letter_spacing: f32,
    /// Added after every space and no-break space.
    pub word_spacing: f32,
    /// OpenType features as (tag, value) pairs; `n_features` pairs are used (at most 8).
    pub features: [u32; 16],
    pub n_features: u8,
}

/// One shaped glyph. `cluster` is the byte offset of its first character in the text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Glyph {
    pub id: u16,
    pub cluster: u32,
    pub advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
}

/// Consecutive glyphs shaped with one face; `start..end` are byte offsets of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedRun {
    pub face: FaceId,
    pub start: u32,
    pub end: u32,
    pub glyphs: Range<u32>,
    pub rtl: bool,
}

/// Reusable shaping state: one worker for every thread that shapes, and what was shaped before.
#[derive(Default)]
pub(crate) struct Shaper {
    workers: Vec<Worker>,
    cache: ShapeCache,
}

/// Plans per (face, script, direction, features), and a buffer.
#[derive(Default)]
struct Worker {
    plans: HashMap<(FaceId, Script, Direction, u64), ShapePlan>,
    buffer: Option<UnicodeBuffer>,
}

impl Shaper {
    /// Which face a character gets may be another now.
    pub(crate) fn forget(&mut self) {
        self.cache = ShapeCache::default();
    }
}

/// Glyphs kept at most (about 6 MiB); when there are more, all are dropped.
const CACHE_GLYPHS: usize = 300_000;
/// Longer texts are not kept: they are rare and would push out everything else.
const CACHE_TEXT: usize = 40_000;

/// So many bytes of new text are worth a thread more (see [`Fonts::prepare`]).
const THREAD_TEXT: usize = 4_000;
const MAX_THREADS: usize = 6;

/// Everything besides the text that the glyphs depend on (numbers as their bits).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct StyleKey {
    group: GroupId,
    size: u32,
    letter: u32,
    word: u32,
    features: [u32; 16],
}

/// A shaped text with offsets and glyph indices counted from its own start.
struct Shaped {
    runs: Box<[ShapedRun]>,
    glyphs: Box<[Glyph]>,
}

/// The same texts are shaped at every layout of a page, and shaping is most of building its boxes.
#[derive(Default)]
struct ShapeCache {
    texts: HashMap<StyleKey, HashMap<Box<str>, Shaped>>,
    glyphs: usize,
}

impl StyleKey {
    fn of(style: &ShapeStyle) -> StyleKey {
        let n = usize::from(style.n_features.min(8));
        let mut features = [0; 16];
        features[..2 * n].copy_from_slice(&style.features[..2 * n]);
        StyleKey {
            group: style.group,
            size: sanitize_size(style.size).to_bits(),
            letter: clamp_spacing(style.letter_spacing).to_bits(),
            word: clamp_spacing(style.word_spacing).to_bits(),
            features,
        }
    }
}

/// What the runs of a text depend on in a character.
#[derive(Clone, Copy)]
struct CharKind {
    /// It never picks a font of its own: it stays with the previous character.
    joins: bool,
    /// A real script, or `None` for Common, Inherited and Unknown, which never split runs.
    script: Option<UScript>,
}

impl CharKind {
    fn find(c: char) -> CharKind {
        let script = c.script();
        let joins = is_default_ignorable(c) || script == UScript::Inherited;
        CharKind { joins, script: Some(script).filter(|s| !matches!(s, UScript::Common | UScript::Inherited | UScript::Unknown)) }
    }

    fn of(c: char) -> CharKind {
        /// The characters of most texts, looked up once.
        static KNOWN: LazyLock<Vec<CharKind>> = LazyLock::new(|| (0..0x3000).filter_map(char::from_u32).map(CharKind::find).collect());
        KNOWN.get(c as usize).copied().unwrap_or_else(|| CharKind::find(c))
    }
}

fn is_default_ignorable(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
        | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

struct Item {
    start: usize,
    end: usize,
    face: FaceId,
    script: Option<UScript>,
}

fn clamp_spacing(v: f32) -> f32 {
    if v.is_finite() { v.clamp(-MAX_SPACING, MAX_SPACING) } else { 0.0 }
}

impl Fonts {
    /// Shapes `text` and appends runs and glyphs. `base` is the byte offset of `text` in the
    /// whole text: clusters and run bounds are absolute, and `ShapedRun::glyphs` indexes
    /// `glyphs`.
    pub fn shape(&mut self, text: &str, base: u32, style: &ShapeStyle, runs: &mut Vec<ShapedRun>, glyphs: &mut Vec<Glyph>) {
        if text.is_empty() {
            return;
        }
        let key = StyleKey::of(style);
        if let Some(known) = self.shaper.cache.get(&key, text) {
            known.add_to(base, runs, glyphs);
            return;
        }
        let items = self.itemize(text, style.group);
        if self.shaper.workers.is_empty() {
            self.shaper.workers.push(Worker::default());
        }
        let shaped = self.shaper.workers[0].shape(&self.faces, text, &key, style.n_features, &items);
        shaped.add_to(base, runs, glyphs);
        if text.len() <= CACHE_TEXT {
            self.shaper.cache.make_room(shaped.glyphs.len());
            self.shaper.cache.insert(key, text, shaped);
        }
    }

    /// Shapes many texts at once, so that [`Fonts::shape`] knows them right after; for large amounts, which several
    /// threads share. Returns how many from the start on it looked at: the others are for another call, when those have
    /// been fetched.
    pub fn prepare(&mut self, texts: &[(&str, ShapeStyle)]) -> usize {
        if texts.iter().map(|(text, _)| text.len()).sum::<usize>() < 2 * THREAD_TEXT {
            return texts.len();
        }
        let look = |cache: &ShapeCache| {
            let (mut bytes, mut new, mut seen, mut looked) = (0, Vec::new(), HashSet::new(), 0);
            for (text, style) in texts {
                if bytes >= CACHE_GLYPHS / 2 {
                    break;
                }
                looked += 1;
                let key = StyleKey::of(style);
                if !text.is_empty() && text.len() <= CACHE_TEXT && cache.get(&key, text).is_none() && seen.insert((key, *text)) {
                    bytes += text.len();
                    new.push((key, *text, style));
                }
            }
            (bytes, new, looked)
        };
        let (mut bytes, mut new, mut looked) = look(&self.shaper.cache);
        if self.shaper.cache.glyphs + bytes > CACHE_GLYPHS {
            self.shaper.cache = ShapeCache::default();
            (bytes, new, looked) = look(&self.shaper.cache);
        }
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let threads = (bytes / THREAD_TEXT).min(cores).min(MAX_THREADS).min(new.len());
        if threads < 2 {
            return looked;
        }
        let jobs: Vec<_> = new.iter().map(|(key, text, style)| (key, *text, style.n_features, self.itemize(text, style.group))).collect();
        self.shaper.workers.resize_with(threads.max(self.shaper.workers.len()), Worker::default);
        let (next, faces) = (AtomicUsize::new(0), &self.faces[..]);
        let work = |worker: &mut Worker| {
            let mut done = Vec::new();
            while let Some((i, (key, text, n, items))) = Some(next.fetch_add(1, Ordering::Relaxed)).and_then(|i| Some((i, jobs.get(i)?))) {
                done.push((i, worker.shape(faces, text, key, *n, items)));
            }
            done
        };
        let done: Vec<_> = std::thread::scope(|scope| {
            let (own, others) = self.shaper.workers[..threads].split_first_mut().expect("two at least");
            let others: Vec<_> = others.iter_mut().map(|worker| scope.spawn(|| work(worker))).collect();
            let mut done = work(own);
            // One that failed leaves its texts to `shape`.
            others.into_iter().for_each(|o| done.extend(o.join().unwrap_or_default()));
            done
        });
        for (i, shaped) in done {
            let (key, text, _) = &new[i];
            self.shaper.cache.insert(*key, text, shaped);
        }
        looked
    }

    /// Splits `text` by face and script.
    fn itemize(&mut self, text: &str, group: GroupId) -> Vec<Item> {
        let mut items: Vec<Item> = Vec::new();
        for (i, c) in text.char_indices() {
            let end = i + c.len_utf8();
            let CharKind { joins, script } = CharKind::of(c);
            if let Some(last) = items.last_mut() {
                if joins {
                    last.end = end;
                    continue;
                }
                let face = self.face_for_char(group, c);
                let same_script = script.is_none() || last.script.is_none() || script == last.script;
                if face == last.face && same_script {
                    last.end = end;
                    last.script = last.script.or(script);
                    continue;
                }
                items.push(Item { start: i, end, face, script });
            } else {
                let face = self.face_for_char(group, c);
                items.push(Item { start: i, end, face, script });
            }
        }
        items
    }
}

impl ShapeCache {
    fn get(&self, key: &StyleKey, text: &str) -> Option<&Shaped> {
        self.texts.get(key)?.get(text)
    }

    /// Drops everything if `more` glyphs are too many.
    fn make_room(&mut self, more: usize) {
        if self.glyphs + more > CACHE_GLYPHS {
            *self = ShapeCache::default();
        }
    }

    fn insert(&mut self, key: StyleKey, text: &str, shaped: Shaped) {
        self.glyphs += shaped.glyphs.len();
        self.texts.entry(key).or_default().insert(text.into(), shaped);
    }
}

impl Shaped {
    fn add_to(&self, base: u32, runs: &mut Vec<ShapedRun>, glyphs: &mut Vec<Glyph>) {
        let first = glyphs.len() as u32;
        glyphs.extend(self.glyphs.iter().map(|g| Glyph { cluster: g.cluster + base, ..*g }));
        runs.extend(self.runs.iter().map(|r| ShapedRun { start: r.start + base, end: r.end + base, glyphs: r.glyphs.start + first..r.glyphs.end + first, ..r.clone() }));
    }
}

impl Worker {
    fn shape(&mut self, faces: &[Face], text: &str, key: &StyleKey, n_features: u8, items: &[Item]) -> Shaped {
        let (mut runs, mut glyphs) = (Vec::with_capacity(items.len()), Vec::with_capacity(text.len()));
        let [size, letter, word] = [key.size, key.letter, key.word].map(f32::from_bits);
        for item in items {
            let first = glyphs.len() as u32;
            let (start, end) = (item.start as u32, item.end as u32);
            let rtl = self.shape_item(faces, &text[item.start..item.end], item.face, size, start, key.features, n_features, &mut glyphs);
            apply_spacing(text, 0, letter, word, &mut glyphs[first as usize..]);
            runs.push(ShapedRun { face: item.face, start, end, glyphs: first..glyphs.len() as u32, rtl });
        }
        Shaped { runs: runs.into(), glyphs: glyphs.into() }
    }

    /// Shapes one run; returns whether it is right-to-left.
    fn shape_item(
        &mut self,
        faces: &[Face],
        text: &str,
        face: FaceId,
        size: f32,
        base: u32,
        pairs: [u32; 16],
        n_features: u8,
        glyphs: &mut Vec<Glyph>,
    ) -> bool {
        let mut buffer = self.buffer.take().unwrap_or_else(UnicodeBuffer::new);
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let (script, direction) = (buffer.script(), buffer.direction());
        let font = &faces[face.0 as usize];
        let n = usize::from(n_features.min(8));
        let features: Vec<Feature> = (0..n)
            .map(|i| {
                let tag = rustybuzz::ttf_parser::Tag::from_bytes(&pairs[2 * i].to_be_bytes());
                Feature::new(tag, pairs[2 * i + 1], ..)
            })
            .collect();
        let mut key = 0xcbf2_9ce4_8422_2325u64;
        for i in 0..n {
            key ^= u64::from(pairs[2 * i]);
            key = key.wrapping_mul(0x100_0000_01b3);
            key ^= u64::from(pairs[2 * i + 1]);
            key = key.wrapping_mul(0x100_0000_01b3);
        }
        let plan = self
            .plans
            .entry((face, script, direction, key))
            .or_insert_with(|| ShapePlan::new(&font.face, direction, Some(script), None, &features));
        let output = rustybuzz::shape_with_plan(&font.face, plan, buffer);
        let scale = size / font.upem;
        let first = glyphs.len();
        for (info, pos) in output.glyph_infos().iter().zip(output.glyph_positions()) {
            glyphs.push(Glyph {
                id: u16::try_from(info.glyph_id).unwrap_or(0),
                cluster: base + info.cluster,
                advance: pos.x_advance as f32 * scale,
                x_offset: pos.x_offset as f32 * scale,
                y_offset: pos.y_offset as f32 * scale,
            });
        }
        let rtl = direction == Direction::RightToLeft;
        if rtl {
            glyphs[first..].reverse();
        }
        self.buffer = Some(output.clear());
        rtl
    }
}

/// Adds letter spacing after every cluster and word spacing after spaces. `glyphs` are in
/// logical order; spacing goes on the last glyph of each cluster.
fn apply_spacing(text: &str, base: u32, letter: f32, word: f32, glyphs: &mut [Glyph]) {
    if letter == 0.0 && word == 0.0 {
        return;
    }
    let mut i = 0;
    while i < glyphs.len() {
        let cluster = glyphs[i].cluster;
        let mut last = i;
        while last + 1 < glyphs.len() && glyphs[last + 1].cluster == cluster {
            last += 1;
        }
        let c = text[(cluster - base) as usize..].chars().next().unwrap_or(' ');
        if !is_default_ignorable(c) {
            let mut extra = letter;
            if c == ' ' || c == '\u{A0}' {
                extra += word;
            }
            glyphs[last].advance += extra;
        }
        i = last + 1;
    }
}
