//! Shaping: text is split into runs by font (per-character fallback) and script, and each
//! run is shaped with rustybuzz. Glyphs are stored in logical order, also for RTL runs.

use std::collections::HashMap;
use std::ops::Range;

use rustybuzz::{Direction, Feature, Script, ShapePlan, UnicodeBuffer};
use unicode_script::{Script as UScript, UnicodeScript};

use crate::fonts::{sanitize_size, FaceId, Fonts, GroupId};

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

/// Reusable shaping state: plans per (face, script, direction), a buffer, and what was shaped before.
#[derive(Default)]
pub(crate) struct Shaper {
    plans: HashMap<(FaceId, Script, Direction, u64), ShapePlan>,
    buffer: Option<UnicodeBuffer>,
    cache: ShapeCache,
}

impl Shaper {
    /// Which face a character gets may be another now.
    pub(crate) fn forget(&mut self) {
        self.cache = ShapeCache::default();
    }
}

/// Glyphs kept at most (about 4 MiB); when there are more, all are dropped.
const CACHE_GLYPHS: usize = 200_000;
/// Longer texts are not kept: they are rare and would push out everything else.
const CACHE_TEXT: usize = 4_000;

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

/// Characters that never pick a font of their own: they stay with the previous character.
fn joins_previous(c: char) -> bool {
    is_default_ignorable(c) || matches!(c.script(), UScript::Inherited)
}

fn is_default_ignorable(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F..=0x1160 | 0x17B4..=0x17B5 | 0x180B..=0x180F
        | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164 | 0xFE00..=0xFE0F
        | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFF8 | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF)
}

/// A real script, or `None` for Common, Inherited and Unknown, which never split runs.
fn real_script(c: char) -> Option<UScript> {
    match c.script() {
        UScript::Common | UScript::Inherited | UScript::Unknown => None,
        s => Some(s),
    }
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
        let size = sanitize_size(style.size);
        let letter = clamp_spacing(style.letter_spacing);
        let word = clamp_spacing(style.word_spacing);
        let n = usize::from(style.n_features.min(8));
        let mut features = [0; 16];
        features[..2 * n].copy_from_slice(&style.features[..2 * n]);
        let key = StyleKey { group: style.group, size: size.to_bits(), letter: letter.to_bits(), word: word.to_bits(), features };

        let (first_run, first_glyph) = (runs.len(), glyphs.len() as u32);
        if let Some(known) = self.shaper.cache.texts.get(&key).and_then(|t| t.get(text)) {
            glyphs.extend(known.glyphs.iter().map(|g| Glyph { cluster: g.cluster + base, ..*g }));
            runs.extend(known.runs.iter().map(|r| ShapedRun {
                start: r.start + base,
                end: r.end + base,
                glyphs: r.glyphs.start + first_glyph..r.glyphs.end + first_glyph,
                ..r.clone()
            }));
            return;
        }

        // Itemize by face and script.
        let mut items: Vec<Item> = Vec::new();
        for (i, c) in text.char_indices() {
            let end = i + c.len_utf8();
            if let Some(last) = items.last_mut() {
                if joins_previous(c) {
                    last.end = end;
                    continue;
                }
                let face = self.face_for_char(style.group, c);
                let script = real_script(c);
                let same_script = script.is_none() || last.script.is_none() || script == last.script;
                if face == last.face && same_script {
                    last.end = end;
                    last.script = last.script.or(script);
                    continue;
                }
                items.push(Item { start: i, end, face, script });
            } else {
                let face = self.face_for_char(style.group, c);
                items.push(Item { start: i, end, face, script: real_script(c) });
            }
        }

        for item in items {
            let first = glyphs.len() as u32;
            let rtl = self.shape_item(
                &text[item.start..item.end],
                item.face,
                size,
                base + item.start as u32,
                style.features,
                style.n_features,
                glyphs,
            );
            apply_spacing(text, base, letter, word, &mut glyphs[first as usize..]);
            runs.push(ShapedRun {
                face: item.face,
                start: base + item.start as u32,
                end: base + item.end as u32,
                glyphs: first..glyphs.len() as u32,
                rtl,
            });
        }

        if text.len() > CACHE_TEXT {
            return;
        }
        let shaped = Shaped {
            runs: runs[first_run..]
                .iter()
                .map(|r| ShapedRun {
                    start: r.start - base,
                    end: r.end - base,
                    glyphs: r.glyphs.start - first_glyph..r.glyphs.end - first_glyph,
                    ..r.clone()
                })
                .collect(),
            glyphs: glyphs[first_glyph as usize..].iter().map(|g| Glyph { cluster: g.cluster - base, ..*g }).collect(),
        };
        let cache = &mut self.shaper.cache;
        if cache.glyphs + shaped.glyphs.len() > CACHE_GLYPHS {
            *cache = ShapeCache::default();
        }
        cache.glyphs += shaped.glyphs.len();
        cache.texts.entry(key).or_default().insert(text.into(), shaped);
    }

    /// Shapes one run; returns whether it is right-to-left.
    fn shape_item(
        &mut self,
        text: &str,
        face: FaceId,
        size: f32,
        base: u32,
        pairs: [u32; 16],
        n_features: u8,
        glyphs: &mut Vec<Glyph>,
    ) -> bool {
        let mut buffer = self.shaper.buffer.take().unwrap_or_else(UnicodeBuffer::new);
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let (script, direction) = (buffer.script(), buffer.direction());
        let font = &self.faces[face.0 as usize];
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
            .shaper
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
        self.shaper.buffer = Some(output.clear());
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
