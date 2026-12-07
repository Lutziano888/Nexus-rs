//! Generated TrueType fonts with simple, exact metrics: 1000 units per em, ascender 800,
//! descender -200, no line gap, x-height 500, every glyph the same width. Tests use them so
//! they do not depend on installed fonts; `test()` is also the last-resort font when a
//! system has no fonts at all. Every glyph except `.notdef`, U+0020 and U+00A0 is a filled box
//! from x = 100 to `advance - 100` and y = 0 to 700.

use std::sync::OnceLock;

const UPEM: u16 = 1000;
const ASCENT: i16 = 800;
const DESCENT: i16 = -200;
const X_HEIGHT: i16 = 500;
/// Left and right margin and height of the box of each glyph.
const BOX_X: i16 = 100;
const BOX_TOP: i16 = 700;

fn has_box(cp: u32) -> bool {
    cp != 0x20 && cp != 0xA0
}

/// "Test" / "Test-Regular": ASCII, Latin-1, • ▪ ◦, 1 em wide.
pub fn test() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| build("Test", "Test-Regular", 400, false, TEST_RANGES, 1.0))
}

/// "Test" / "Test-Bold": like [`test()`], weight 700.
pub fn test_bold() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| build("Test", "Test-Bold", 700, false, TEST_RANGES, 1.0))
}

/// "Fallback" / "Fallback-Regular": space, Cyrillic and Hebrew letters, 0.5 em wide.
pub fn fallback() -> &'static [u8] {
    static FONT: OnceLock<Vec<u8>> = OnceLock::new();
    FONT.get_or_init(|| build("Fallback", "Fallback-Regular", 400, false, &[(0x20, 0x20), (0x400, 0x4FF), (0x5D0, 0x5EA)], 0.5))
}

const TEST_RANGES: &[(u32, u32)] = &[(0x20, 0x7E), (0xA0, 0xFF), (0x2022, 0x2022), (0x25AA, 0x25AA), (0x25E6, 0x25E6)];

/// Builds a font covering the inclusive code point `ranges` (ascending, not overlapping).
/// Glyph 0 is `.notdef`, 1 em wide; every other glyph is `advance_em` wide.
pub fn build(family: &str, postscript: &str, weight: u16, italic: bool, ranges: &[(u32, u32)], advance_em: f32) -> Vec<u8> {
    let chars: u32 = ranges.iter().map(|&(a, b)| b - a + 1).sum();
    let num_glyphs = u16::try_from(chars + 1).expect("too many glyphs");
    let advance = (advance_em * UPEM as f32).round() as u16;
    let bold = weight >= 600;
    let (glyf, loca) = outlines(ranges, advance);

    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
        (*b"OS/2", os2(weight, bold, italic, advance)),
        (*b"cmap", cmap(ranges)),
        (*b"glyf", glyf),
        (*b"head", head(bold, italic)),
        (*b"hhea", hhea(num_glyphs, advance.max(UPEM))),
        (*b"hmtx", hmtx(ranges, advance)),
        (*b"loca", loca),
        (*b"maxp", maxp(num_glyphs)),
        (*b"name", name(family, if bold { "Bold" } else { "Regular" }, postscript)),
        (*b"post", post()),
    ];
    tables.sort_by_key(|(tag, _)| *tag);
    assemble(&tables)
}

struct W(Vec<u8>);

impl W {
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn i16(&mut self, v: i16) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend_from_slice(&v.to_be_bytes());
        self
    }
    fn bytes(&mut self, v: &[u8]) -> &mut Self {
        self.0.extend_from_slice(v);
        self
    }
}

fn head(bold: bool, italic: bool) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(1).u16(0).u32(0x0001_0000).u32(0).u32(0x5F0F_3CF5).u16(0b1011).u16(UPEM);
    w.bytes(&[0; 16]); // created, modified
    w.i16(0).i16(DESCENT).i16(UPEM as i16).i16(ASCENT);
    w.u16(u16::from(bold) | (u16::from(italic) << 1)).u16(8).i16(2).i16(1).i16(0); // long loca offsets
    w.0
}

fn hhea(num_glyphs: u16, advance_max: u16) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(1).u16(0).i16(ASCENT).i16(DESCENT).i16(0).u16(advance_max);
    w.i16(0).i16(0).i16(advance_max as i16).i16(1).i16(0).i16(0);
    w.bytes(&[0; 8]).i16(0).u16(num_glyphs);
    w.0
}

fn maxp(num_glyphs: u16) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u32(0x0001_0000).u16(num_glyphs).u16(4).u16(1); // maxPoints, maxContours
    w.bytes(&[0; 22]); // composites, zones, twilight points, storage, function defs, ...
    w.0
}

/// `glyf` and long-format `loca`: glyph 0 (`.notdef`), space and no-break space are empty,
/// every other glyph is its own copy of a box from x = 100 to `advance - 100`, y = 0 to 700.
fn outlines(ranges: &[(u32, u32)], advance: u16) -> (Vec<u8>, Vec<u8>) {
    let (x0, x1, y1) = (BOX_X, advance as i16 - BOX_X, BOX_TOP);
    let mut glyf = W(Vec::new());
    let mut loca = W(Vec::new());
    loca.u32(0).u32(0); // .notdef is empty
    for &(start, end) in ranges {
        for cp in start..=end {
            if has_box(cp) {
                glyf.i16(1).i16(x0).i16(0).i16(x1).i16(y1); // one contour, bounding box
                glyf.u16(3).u16(0); // endPtsOfContours, instructionLength
                glyf.bytes(&[0x01; 4]); // on-curve, 16-bit deltas
                glyf.i16(x0).i16(0).i16(x1 - x0).i16(0); // x deltas, clockwise: up, right, down
                glyf.i16(0).i16(y1).i16(0).i16(-y1); // y deltas
            }
            loca.u32(glyf.0.len() as u32);
        }
    }
    (glyf.0, loca.0)
}

/// Glyphs with a box have a left side bearing of 100 (rasterizers shift the outline to it).
fn hmtx(ranges: &[(u32, u32)], advance: u16) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(UPEM).i16(0);
    for cp in ranges.iter().flat_map(|&(start, end)| start..=end) {
        w.u16(advance).i16(if has_box(cp) { BOX_X } else { 0 });
    }
    w.0
}

fn cmap(ranges: &[(u32, u32)]) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(0).u16(1).u16(3).u16(10).u32(12);
    w.u16(12).u16(0).u32(16 + 12 * ranges.len() as u32).u32(0).u32(ranges.len() as u32);
    let mut glyph = 1;
    for &(start, end) in ranges {
        w.u32(start).u32(end).u32(glyph);
        glyph += end - start + 1;
    }
    w.0
}

fn os2(weight: u16, bold: bool, italic: bool, advance: u16) -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u16(4).i16(advance as i16).u16(weight).u16(5).u16(0);
    w.bytes(&[0; 20]); // sub-/superscript, strikeout
    w.i16(0).bytes(&[0; 10]).bytes(&[0; 16]).bytes(b"NXUS");
    let selection = if italic { 0x01 } else { 0 } | if bold { 0x20 } else { 0 } | if !italic && !bold { 0x40 } else { 0 };
    w.u16(selection).u16(0x20).u16(0xFFFF);
    w.i16(ASCENT).i16(DESCENT).i16(0).u16(ASCENT as u16).u16((-DESCENT) as u16);
    w.u32(1).u32(0);
    w.i16(X_HEIGHT).i16(700).u16(0).u16(0x20).u16(1);
    w.0
}

fn name(family: &str, subfamily: &str, postscript: &str) -> Vec<u8> {
    let full = format!("{family} {subfamily}");
    let records: [(u16, &str); 4] = [(1, family), (2, subfamily), (4, &full), (6, postscript)];
    let mut storage = Vec::new();
    let mut w = W(Vec::new());
    w.u16(0).u16(records.len() as u16).u16(6 + 12 * records.len() as u16);
    for (id, text) in records {
        let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        w.u16(3).u16(1).u16(0x0409).u16(id).u16(utf16.len() as u16).u16(storage.len() as u16);
        storage.extend(utf16);
    }
    w.bytes(&storage);
    w.0
}

fn post() -> Vec<u8> {
    let mut w = W(Vec::new());
    w.u32(0x0003_0000).u32(0).i16(-100).i16(50).u32(0).bytes(&[0; 16]);
    w.0
}

/// The font file: offset table, table records, then each table padded to 4 bytes.
fn assemble(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let n = tables.len() as u16;
    let entry_selector = 15 - n.leading_zeros() as u16;
    let search_range = (1u16 << entry_selector) * 16;
    let mut w = W(Vec::new());
    w.u32(0x0001_0000).u16(n).u16(search_range).u16(entry_selector).u16(n * 16 - search_range);
    let mut offset = 12 + 16 * tables.len() as u32;
    for (tag, data) in tables {
        w.bytes(tag).u32(checksum(data)).u32(offset).u32(data.len() as u32);
        offset += (data.len() as u32).next_multiple_of(4);
    }
    for (_, data) in tables {
        w.bytes(data);
        w.bytes(&[0; 3][..data.len().next_multiple_of(4) - data.len()]);
    }
    w.0
}

fn checksum(data: &[u8]) -> u32 {
    data.chunks(4).fold(0u32, |sum, c| {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        sum.wrapping_add(u32::from_be_bytes(b))
    })
}
