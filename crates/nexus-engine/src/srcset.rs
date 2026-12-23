//! `srcset`, `sizes` and `<picture>` source selection (HTML §4.8.4.2).

use cssparser::Parser;
use nexus_css::{parse_length_percentage, parse_media_query_list, AllowNegative, Context, Device};
use nexus_dom::{Document, NodeId};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Descriptor {
    X(f32),
    W(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub url: String,
    pub descriptor: Descriptor,
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\x0c')
}

/// Parses an `srcset` attribute; candidates with invalid or duplicate descriptors are dropped.
pub fn parse_srcset(s: &str) -> Vec<Candidate> {
    let mut out = Vec::new();
    let mut rest = s;
    loop {
        rest = rest.trim_start_matches(|c: char| is_ws(c) || c == ',');
        if rest.is_empty() {
            break;
        }
        let end = rest.find(is_ws).unwrap_or(rest.len());
        let mut url = &rest[..end];
        rest = &rest[end..];
        let mut tokens: Vec<&str> = Vec::new();
        if url.ends_with(',') {
            url = url.trim_end_matches(',');
        } else {
            // descriptor tokens up to the next top-level comma
            let mut depth = 0u32;
            let mut start: Option<usize> = None;
            let mut stop = rest.len();
            let mut skip_to = rest.len();
            for (i, c) in rest.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' => depth = depth.saturating_sub(1),
                    _ => {}
                }
                if depth == 0 && c == ',' {
                    stop = i;
                    skip_to = i + 1;
                    break;
                }
                if depth == 0 && is_ws(c) {
                    if let Some(st) = start.take() {
                        tokens.push(&rest[st..i]);
                    }
                } else if start.is_none() {
                    start = Some(i);
                }
            }
            if let Some(st) = start {
                tokens.push(&rest[st..stop]);
            }
            rest = &rest[skip_to..];
        }
        if let Some(d) = parse_descriptors(&tokens) {
            out.push(Candidate { url: url.to_string(), descriptor: d });
        }
    }
    out
}

fn parse_descriptors(tokens: &[&str]) -> Option<Descriptor> {
    let mut found: Option<Descriptor> = None;
    for t in tokens {
        let d = if let Some(n) = t.strip_suffix('w') {
            if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            match n.parse::<u32>() {
                Ok(v) if v > 0 => Descriptor::W(v),
                _ => return None,
            }
        } else if let Some(n) = t.strip_suffix('x') {
            let float_char = |b: u8| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E');
            if n.is_empty() || !n.bytes().all(float_char) {
                return None;
            }
            match n.parse::<f32>() {
                Ok(v) if v.is_finite() && v > 0.0 => Descriptor::X(v),
                _ => return None,
            }
        } else {
            return None;
        };
        if found.is_some() {
            return None;
        }
        found = Some(d);
    }
    Some(found.unwrap_or(Descriptor::X(1.0)))
}

/// Splits at top-level commas (outside parentheses).
fn split_top_level(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0u32;
    let mut start = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

/// The source size in px from a `sizes` attribute; `100vw` if absent or without a usable entry.
pub fn source_size(sizes: Option<&str>, device: &Device) -> f32 {
    let ctx = Context { font_size: 16.0, root_font_size: 16.0, viewport_w: device.width, viewport_h: device.height, ch: 0.5, ex: 0.5 };
    for entry in split_top_level(sizes.unwrap_or("")) {
        let entry = entry.trim_matches(is_ws);
        // the length is the last top-level token, the media condition everything before it
        let mut depth = 0u32;
        let mut split = 0;
        for (i, c) in entry.char_indices() {
            match c {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                c if is_ws(c) && depth == 0 => split = i,
                _ => {}
            }
        }
        let (media, len) = match split {
            0 => ("", entry),
            _ => (&entry[..split], entry[split..].trim_start_matches(is_ws)),
        };
        let px = if len.eq_ignore_ascii_case("auto") {
            Some(device.width)
        } else {
            let mut p = Parser::new(len);
            // a pure percentage has no basis in `sizes`; calc() with a percentage part neither
            parse_length_percentage(&mut p, AllowNegative::No)
                .ok()
                .filter(|_| p.is_exhausted())
                .and_then(|l| l.compute(&ctx))
                .filter(|lp| lp.pct.0 == 0.0)
                .map(|lp| lp.px.0)
        };
        let Some(px) = px.filter(|v| v.is_finite() && *v >= 0.0) else { continue };
        if media.is_empty() || parse_media_query_list(media).evaluate(device) {
            return px;
        }
    }
    device.width
}

fn type_supported(t: &str) -> bool {
    let t = t.trim_matches(is_ws);
    ["image/png", "image/jpeg", "image/gif", "image/webp"].iter().any(|m| t.eq_ignore_ascii_case(m))
}

/// Candidates with their densities, in source order.
fn densities(cands: Vec<Candidate>, size: f32) -> Vec<(String, f32)> {
    cands
        .into_iter()
        .map(|c| {
            let d = match c.descriptor {
                Descriptor::X(x) => x,
                Descriptor::W(w) => if size > 0.0 { w as f32 / size } else { 0.0 },
            };
            (c.url, d)
        })
        .filter(|(_, d)| d.is_finite() && *d > 0.0)
        .collect()
}

fn choose(list: Vec<(String, f32)>, scale: f32) -> Option<(String, f32)> {
    let mut best: Option<&(String, f32)> = None;
    for c in &list {
        best = match best {
            None => Some(c),
            Some(b) => {
                let better = if b.1 >= scale { c.1 >= scale && c.1 < b.1 } else { c.1 > b.1 };
                if better { Some(c) } else { Some(b) }
            }
        };
    }
    best.cloned()
}

/// The chosen source of `<img>` `img`: URL as written and its density.
pub fn select_image(doc: &Document, img: NodeId, device: &Device) -> Option<(String, f32)> {
    if let Some(pic) = doc.parent_element(img).filter(|&p| doc.local_name(p) == Some("picture")) {
        for src in doc.element_children(pic).take_while(|&c| c != img) {
            if doc.local_name(src) != Some("source") {
                continue;
            }
            if doc.attr(src, "type").is_some_and(|t| !type_supported(t)) {
                continue;
            }
            if doc.attr(src, "media").is_some_and(|m| !parse_media_query_list(m).evaluate(device)) {
                continue;
            }
            let cands = parse_srcset(doc.attr(src, "srcset").unwrap_or(""));
            if cands.is_empty() {
                continue;
            }
            let list = densities(cands, source_size(doc.attr(src, "sizes"), device));
            if let Some(r) = choose(list, device.scale) {
                return Some(r);
            }
        }
    }
    let size = source_size(doc.attr(img, "sizes"), device);
    let mut list = densities(parse_srcset(doc.attr(img, "srcset").unwrap_or("")), size);
    if let Some(src) = doc.attr(img, "src").map(|s| s.trim_matches(is_ws)).filter(|s| !s.is_empty()) {
        if !list.iter().any(|(_, d)| *d == 1.0) {
            list.push((src.to_string(), 1.0));
        }
    }
    choose(list, device.scale)
}
