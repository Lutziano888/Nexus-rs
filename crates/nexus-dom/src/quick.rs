//! Reads the plain markup that scripts write into elements all the time, without the machinery that broken HTML and the
//! special cases of the standard need. It only takes what every rule of the standard leaves as it is written: known
//! elements, closed in order, none in a place that would close or move another. Anything else is for
//! [`crate::parse_fragment`]; what both take comes out the same.

use html5ever::{local_name, ns, LocalName, QualName};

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

/// How the parser treats `name`, with the name as the tree has it: the known ones need no look into a table.
fn kind(name: &str) -> Option<(LocalName, Kind)> {
    macro_rules! known {
        ($($kind:ident: [$($tag:tt)*])*) => {
            match name {
                $($($tag => (local_name!($tag), Kind::$kind),)*)*
                _ if name.contains('-') && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') => (LocalName::from(name), Kind::Plain),
                _ => return None,
            }
        };
    }
    Some(known! {
        Plain: ["span" "label" "b" "big" "code" "em" "font" "i" "s" "small" "strike" "strong" "tt" "u" "abbr" "bdi" "bdo" "cite" "data" "del" "dfn"
            "ins" "kbd" "mark" "output" "q" "samp" "sub" "sup" "time" "var" "canvas" "slot" "picture" "progress" "meter"]
        Block: ["address" "article" "aside" "blockquote" "center" "details" "dialog" "div" "dl" "fieldset" "figcaption" "figure" "footer" "header"
            "hgroup" "main" "menu" "nav" "ol" "p" "section" "summary" "ul"]
        Heading: ["h1" "h2" "h3" "h4" "h5" "h6"]
        Item: ["li"]
        Lone: ["a" "button"]
        Void: ["br" "img" "input" "wbr"]
        Rule: ["hr"]
    })
}

/// The name of an attribute, the common ones without a look into the table.
fn attribute_name(name: &str) -> LocalName {
    match name {
        "class" => local_name!("class"),
        "id" => local_name!("id"),
        "type" => local_name!("type"),
        "value" => local_name!("value"),
        "href" => local_name!("href"),
        "src" => local_name!("src"),
        "style" => local_name!("style"),
        "for" => local_name!("for"),
        "name" => local_name!("name"),
        "checked" => local_name!("checked"),
        "title" => local_name!("title"),
        _ if name.bytes().any(|b| b.is_ascii_uppercase()) => LocalName::from(name.to_ascii_lowercase()),
        _ => LocalName::from(name),
    }
}

/// The nodes that `html` gives in a `context` element, made in `doc` and attached to nothing yet; `None` if it takes the
/// whole parser to say.
pub fn quick_fragment(doc: &mut Document, html: &str, context: &str) -> Option<Vec<NodeId>> {
    // The first two are replaced on the way in.
    if !CONTEXTS.contains(&context) || html.as_bytes().contains(&b'\r') || html.as_bytes().contains(&0) {
        return None;
    }
    let before = doc.len();
    let mut reader = Reader { doc, top: Vec::new(), open: Vec::new() };
    if reader.read(html).is_some() {
        return Some(reader.top);
    }
    doc.forget_new(before);
    None
}

/// An element whose end tag has yet to come.
struct Open<'h> {
    name: &'h str,
    kind: Kind,
    node: NodeId,
    last: Option<NodeId>,
}

struct Reader<'d, 'h> {
    doc: &'d mut Document,
    top: Vec<NodeId>,
    open: Vec<Open<'h>>,
}

impl<'h> Reader<'_, 'h> {
    /// Makes a node at the end of the innermost open element.
    fn add(&mut self, data: NodeData) -> NodeId {
        match self.open.last_mut() {
            Some(parent) => {
                let node = self.doc.create_in(data, parent.node, parent.last);
                parent.last = Some(node);
                node
            }
            None => {
                let node = self.doc.create(data);
                self.top.push(node);
                node
            }
        }
    }

    fn read(&mut self, html: &'h str) -> Option<()> {
        let mut rest = html;
        while !rest.is_empty() {
            let text = rest.find('<').unwrap_or(rest.len());
            if text > 0 {
                self.add(NodeData::Text(decode(&rest[..text])?));
                rest = &rest[text..];
                continue;
            }
            if let Some(tag) = rest.strip_prefix("</") {
                let end = tag.find('>')?;
                if self.open.pop()?.name != &tag[..end] {
                    return None;
                }
                rest = &tag[end + 1..];
            } else if let Some(comment) = rest.strip_prefix("<!--") {
                let end = comment.find("--")?;
                if comment.starts_with(['>', '-']) && end > 0 || !comment[end..].starts_with("-->") || comment[..end].contains("<!") || comment[..end].ends_with(['-', '!']) {
                    return None;
                }
                self.add(NodeData::Comment(comment[..end].to_owned()));
                rest = &comment[end + 3..];
            } else {
                rest = self.start(&rest[1..])?;
            }
        }
        Some(())
    }

    /// Reads a start tag from behind its `<`; what comes after it.
    fn start(&mut self, tag: &'h str) -> Option<&'h str> {
        let end = tag.bytes().position(|c| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'))?;
        let name = &tag[..end];
        if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
            return None;
        }
        let (local, kind) = kind(name)?;
        let open = &self.open;
        let in_p = || open.iter().any(|o| o.name == "p");
        let fits = match kind {
            Kind::Plain | Kind::Void => true,
            Kind::Block | Kind::Rule => !in_p(),
            Kind::Heading => !in_p() && open.last().is_none_or(|o| o.kind != Kind::Heading),
            // An open item ends here, unless a list is between.
            Kind::Item => !in_p() && open.iter().rev().take_while(|o| !matches!(o.name, "ul" | "ol")).all(|o| o.kind != Kind::Item),
            Kind::Lone => open.iter().all(|o| o.name != name),
        };
        if !fits {
            return None;
        }
        let (attrs, closed, rest) = attributes(&tag[end..])?;
        let void = matches!(kind, Kind::Void | Kind::Rule);
        if closed && !void {
            return None;
        }
        let node = self.add(NodeData::Element(Box::new(ElementData { name: QualName::new(None, ns!(html), local), attrs, template_contents: None })));
        if !void {
            self.open.push(Open { name, kind, node, last: None });
        }
        Some(rest)
    }
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\n' | b'\t' | 0x0C)
}

/// `s` from its first byte on that is no space.
fn after_space(s: &str) -> &str {
    // Before an ASCII byte or the first one of a character is always a place to cut.
    &s[s.bytes().position(|b| !is_space(b)).unwrap_or(s.len())..]
}

/// The attributes up to the end of the tag, whether it ends in `/>`, and what comes after it.
fn attributes(mut rest: &str) -> Option<(Vec<Attr>, bool, &str)> {
    let mut attrs: Vec<Attr> = Vec::new();
    loop {
        let next = after_space(rest);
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
        let end = next.bytes().position(|b| is_space(b) || matches!(b, b'/' | b'>' | b'=' | b'"' | b'\'' | b'<'))?;
        if end == 0 || matches!(next.as_bytes()[end], b'"' | b'\'' | b'<') {
            return None;
        }
        let (name, after) = next.split_at(end);
        let name = attribute_name(name);
        let mut value = String::new();
        rest = after;
        if let Some(v) = after_space(after).strip_prefix('=') {
            let v = after_space(v);
            let quote = v.chars().next()?;
            let (raw, after) = if matches!(quote, '"' | '\'') {
                let end = v[1..].find(quote)?;
                (&v[1..1 + end], &v[end + 2..])
            } else {
                let end = v.bytes().position(|b| is_space(b) || matches!(b, b'>' | b'"' | b'\'' | b'<' | b'`'))?;
                if end == 0 || quote == '=' || !(v[end..].starts_with('>') || v.as_bytes().get(end).is_some_and(|&b| is_space(b))) {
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
