//! Reads the plain markup that scripts write into elements all the time, without the machinery that broken HTML and the
//! special cases of the standard need. It only takes what every rule of the standard leaves as it is written: known
//! elements, closed in order, none in a place that would close or move another. Anything else is for
//! [`crate::parse_fragment`]; what both take comes out the same.

use html5ever::{ns, LocalName, QualName};

use crate::arena::{Attr, Document, ElementData, NodeData, NodeId};

/// Elements inside which markup is read as in the body. (The parser does not look at them otherwise.)
const CONTEXTS: &[&str] = &[
    "a", "article", "aside", "b", "body", "button", "center", "details", "dialog", "div", "em", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2",
    "h3", "h4", "h5", "h6", "header", "i", "label", "li", "main", "nav", "ol", "p", "section", "small", "span", "strong", "summary", "template", "ul",
];

/// How the parser treats a start tag.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// Just goes where it is written.
    Plain,
    /// Closes an open `<p>`.
    Block,
    Heading,
    Item,
    /// Must not be in another one of its name.
    Lone,
    Void,
    /// Closes an open `<p>`, too.
    Rule,
}

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "span" | "label" | "b" | "big" | "code" | "em" | "font" | "i" | "s" | "small" | "strike" | "strong" | "tt" | "u" | "abbr" | "bdi" | "bdo" | "cite"
        | "data" | "del" | "dfn" | "ins" | "kbd" | "mark" | "output" | "q" | "samp" | "sub" | "sup" | "time" | "var" | "canvas" | "slot" | "picture"
        | "progress" | "meter" => Kind::Plain,
        "address" | "article" | "aside" | "blockquote" | "center" | "details" | "dialog" | "div" | "dl" | "fieldset" | "figcaption" | "figure" | "footer"
        | "header" | "hgroup" | "main" | "menu" | "nav" | "ol" | "p" | "section" | "summary" | "ul" => Kind::Block,
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Kind::Heading,
        "li" => Kind::Item,
        "a" | "button" => Kind::Lone,
        "br" | "img" | "input" | "wbr" => Kind::Void,
        "hr" => Kind::Rule,
        _ if name.contains('-') && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') => Kind::Plain,
        _ => return None,
    })
}

enum Piece {
    Open(LocalName, Vec<Attr>, bool),
    Close,
    Text(String),
    Comment(String),
}

/// The nodes that `html` gives in a `context` element, made in `doc` and attached to nothing yet; `None` if it takes the
/// whole parser to say.
pub fn quick_fragment(doc: &mut Document, html: &str, context: &str) -> Option<Vec<NodeId>> {
    if !CONTEXTS.contains(&context) {
        return None;
    }
    let pieces = read(html)?;
    let mut top = Vec::new();
    let mut open: Vec<NodeId> = Vec::new();
    for piece in pieces {
        let (data, enter) = match piece {
            Piece::Close => {
                open.pop();
                continue;
            }
            Piece::Open(name, attrs, enter) => (NodeData::Element(Box::new(ElementData { name: QualName::new(None, ns!(html), name), attrs, template_contents: None })), enter),
            Piece::Text(text) => (NodeData::Text(text), false),
            Piece::Comment(text) => (NodeData::Comment(text), false),
        };
        let node = doc.create(data);
        match open.last() {
            Some(&parent) => doc.append(parent, node),
            None => top.push(node),
        }
        if enter {
            open.push(node);
        }
    }
    Some(top)
}

fn read(html: &str) -> Option<Vec<Piece>> {
    // Both are replaced on the way in.
    if html.bytes().any(|b| b == b'\r' || b == 0) {
        return None;
    }
    let mut out = Vec::with_capacity(html.len() / 16 + 4);
    let mut open: Vec<(&str, Kind)> = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let text = rest.find('<').unwrap_or(rest.len());
        if text > 0 {
            out.push(Piece::Text(decode(&rest[..text])?));
            rest = &rest[text..];
            continue;
        }
        if let Some(tag) = rest.strip_prefix("</") {
            let end = tag.find('>')?;
            if open.pop()?.0 != &tag[..end] {
                return None;
            }
            out.push(Piece::Close);
            rest = &tag[end + 1..];
        } else if let Some(comment) = rest.strip_prefix("<!--") {
            let end = comment.find("--")?;
            if comment.starts_with(['>', '-']) && end > 0 || !comment[end..].starts_with("-->") || comment[..end].contains("<!") || comment[..end].ends_with(['-', '!']) {
                return None;
            }
            out.push(Piece::Comment(comment[..end].to_owned()));
            rest = &comment[end + 3..];
        } else {
            rest = start(&rest[1..], &mut open, &mut out)?;
        }
    }
    Some(out)
}

/// Reads a start tag from behind its `<`; what comes after it.
fn start<'h>(tag: &'h str, open: &mut Vec<(&'h str, Kind)>, out: &mut Vec<Piece>) -> Option<&'h str> {
    let end = tag.find(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'))?;
    let name = &tag[..end];
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        return None;
    }
    let kind = kind(name)?;
    let in_p = || open.iter().any(|o| o.0 == "p");
    let fits = match kind {
        Kind::Plain | Kind::Void => true,
        Kind::Block | Kind::Rule => !in_p(),
        Kind::Heading => !in_p() && open.last().is_none_or(|o| o.1 != Kind::Heading),
        // An open item ends here, unless a list is between.
        Kind::Item => !in_p() && open.iter().rev().take_while(|o| !matches!(o.0, "ul" | "ol")).all(|o| o.1 != Kind::Item),
        Kind::Lone => open.iter().all(|o| o.0 != name),
    };
    if !fits {
        return None;
    }
    let (attrs, closed, rest) = attributes(&tag[end..])?;
    let void = matches!(kind, Kind::Void | Kind::Rule);
    if closed && !void {
        return None;
    }
    out.push(Piece::Open(LocalName::from(name), attrs, !void));
    if !void {
        open.push((name, kind));
    }
    Some(rest)
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\n' | '\t' | '\x0C')
}

/// The attributes up to the end of the tag, whether it ends in `/>`, and what comes after it.
fn attributes(mut rest: &str) -> Option<(Vec<Attr>, bool, &str)> {
    let mut attrs: Vec<Attr> = Vec::new();
    loop {
        let next = rest.trim_start_matches(is_space);
        if let Some(rest) = next.strip_prefix('>') {
            return Some((attrs, false, rest));
        }
        if let Some(rest) = next.strip_prefix("/>") {
            return Some((attrs, true, rest));
        }
        // Something must be between two attributes.
        if next.len() == rest.len() {
            return None;
        }
        let end = next.find(|c: char| is_space(c) || matches!(c, '/' | '>' | '=' | '"' | '\'' | '<'))?;
        if end == 0 || matches!(next.as_bytes()[end], b'"' | b'\'' | b'<') {
            return None;
        }
        let (name, after) = next.split_at(end);
        let name = if name.bytes().any(|b| b.is_ascii_uppercase()) { LocalName::from(name.to_ascii_lowercase()) } else { LocalName::from(name) };
        let mut value = String::new();
        rest = after;
        if let Some(v) = after.trim_start_matches(is_space).strip_prefix('=') {
            let v = v.trim_start_matches(is_space);
            let quote = v.chars().next()?;
            let (raw, after) = if matches!(quote, '"' | '\'') {
                let end = v[1..].find(quote)?;
                (&v[1..1 + end], &v[end + 2..])
            } else {
                let end = v.find(|c: char| is_space(c) || matches!(c, '>' | '"' | '\'' | '<' | '`'))?;
                if end == 0 || quote == '=' || !(v[end..].starts_with('>') || v[end..].starts_with(is_space)) {
                    return None;
                }
                v.split_at(end)
            };
            value = decode(raw)?;
            rest = after;
        }
        // The first of its name counts.
        if attrs.iter().all(|a| a.name.local != name) {
            attrs.push(Attr { name: QualName::new(None, ns!(), name), value: value.into() });
        }
    }
}

/// `raw` with its character references read; only the usual ones.
fn decode(raw: &str) -> Option<String> {
    let Some(first) = raw.find('&') else { return Some(raw.to_owned()) };
    let mut out = String::with_capacity(raw.len());
    out.push_str(&raw[..first]);
    let mut rest = &raw[first..];
    while let Some(after) = rest.strip_prefix('&') {
        let end = after.find(';')?;
        out.push(match &after[..end] {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" | "#39" | "#x27" => '\'',
            "nbsp" => '\u{A0}',
            "#x2F" => '/',
            "#x60" => '`',
            "#x3D" => '=',
            _ => return None,
        });
        rest = &after[end + 1..];
        let next = rest.find('&').unwrap_or(rest.len());
        out.push_str(&rest[..next]);
        rest = &rest[next..];
    }
    Some(out)
}
