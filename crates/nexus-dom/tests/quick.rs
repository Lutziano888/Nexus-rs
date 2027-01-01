//! What the quick reader takes comes out as the whole parser reads it. `NEXUS_FUZZ_SEEDS=100000` for a long run.

use nexus_dom::{parse_fragment, quick_fragment, Document, NodeData, NodeId};

fn show(doc: &Document, n: NodeId, out: &mut String) {
    match &doc.node(n).data {
        NodeData::Element(e) => {
            out.push_str(&format!("<{:?}", e.name));
            for a in &e.attrs {
                out.push_str(&format!(" {:?}={:?}", a.name, a.value));
            }
            out.push_str(if e.template_contents.is_some() { " held>" } else { ">" });
            doc.children(n).for_each(|c| show(doc, c, out));
            out.push_str("</>");
        }
        NodeData::Text(t) => out.push_str(&format!("{t:?}")),
        NodeData::Comment(t) => out.push_str(&format!("<!{t:?}>")),
        other => out.push_str(&format!("{other:?}")),
    }
}

fn whole(html: &str, context: &str) -> String {
    let doc = parse_fragment(html, context);
    let mut out = String::new();
    if let Some(root) = doc.element_children(doc.root()).next() {
        doc.children(root).for_each(|c| show(&doc, c, &mut out));
    }
    out
}

fn quick(html: &str, context: &str) -> Option<String> {
    let mut doc = Document::new();
    let nodes = quick_fragment(&mut doc, html, context)?;
    let mut out = String::new();
    nodes.into_iter().for_each(|n| show(&doc, n, &mut out));
    Some(out)
}

#[test]
fn plain_markup_is_read_quickly() {
    for html in [
        r#"<li data-id="17" class="completed"><div class="view"><input class="toggle" type="checkbox" checked><label>a &lt;b&gt; &amp; c</label><button class="destroy"></button></div><input class="edit" value='it&quot;s'></li>"#,
        "<div>\n  <p id=one>text<br/>more</p><hr><h2>x</h2>\n</div> tail",
        "<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>",
        "<!----><todo-item Title=X></todo-item><!--?lit$1$-->",
        "<a href=/x?a=1>x</a><a href=\"y\">y</a>",
        "<div><span>open at the end",
        "",
    ] {
        for context in ["div", "ul", "template", "p", "button"] {
            assert_eq!(quick(html, context).as_ref(), Some(&whole(html, context)), "{html} in {context}");
        }
    }
}

#[test]
fn what_needs_repair_is_left_to_the_parser() {
    for html in [
        "<p>a<div>b</div></p>", "<li>a<li>b", "<b><i>x</b></i>", "<a>x<a>y</a></a>", "<table><tr><td>x</table>", "<div/>x", "<svg><path/></svg>", "a &copy b", "&#0;", "<script>1</script>",
        "<option>x</option>", "a\r\nb", "<div a=1 a>x</div", "<h1><h2>x</h2></h1>", "</p>", "<br></br>", "<DIV></DIV>", "<li><div><li>x</li></div></li>", "<!-->x-->", "< b>",
        "<textarea>\nx</textarea>", "<pre>\nx</pre>", "<button><i><button></button></i></button>", "<div a='1'b=2></div>",
    ] {
        assert_eq!(quick(html, "div"), None, "{html}");
    }
    for context in ["table", "tr", "select", "textarea", "script", "svg", "noscript"] {
        assert_eq!(quick("<b>x</b>", context), None, "in {context}");
    }
}

#[test]
fn random_markup_comes_out_as_the_parser_reads_it() {
    const TAGS: &[&str] = &[
        "div", "div", "span", "span", "p", "li", "ul", "ol", "a", "b", "i", "em", "font", "button", "h1", "h2", "br", "img", "input", "hr", "label", "x-item", "font-face", "address", "section", "dialog",
        "menu", "summary", "details", "canvas", "slot", "picture", "progress", "output", "fieldset", "center", "dl", "wbr", "template", "table", "td", "option", "svg", "form", "pre", "title", "nobr", "dd",
    ];
    const ATTRS: &[&str] = &[
        "", "", " class=a", " class=\"a b\"", " id='x' id=y", " Checked", " data-x = 'a&amp;b'", " a=b/", " /", " x=\"<b>\"", " y='\"'", "\n z", " q=&lt;", " q=\"&copy;\"", " @click=\"f()\"", " :a.b=c",
        " a=b=c", " a='1'b", " ä=ö", " =x",
    ];
    const TEXTS: &[&str] = &["", "x", " ", "\n  ", "a &amp; b", "&nbsp;", "&#39;", "&lt;p&gt;", "&copy;", "& ", "a > b", "<!---->", "<!-- x -->", "<!-- a - b -->", "<!--?lit$-->", "<!-->", "<!--a--!>", "<!--<!-->", "ü€", "<", "</"];
    const CONTEXTS: &[&str] = &["body", "div", "ul", "li", "p", "span", "template", "button", "a", "h1", "form", "section", "b", "label"];
    let seeds: u64 = std::env::var("NEXUS_FUZZ_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    let mut taken = 0;
    for seed in 1..=seeds {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = |n: usize| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state % n as u64) as usize
        };
        // Some are all plain, some have every tag in them; most are closed in order.
        let (tags, attrs, texts) = if next(3) == 0 { (TAGS.len(), ATTRS.len(), TEXTS.len()) } else { (38, 14, 8) };
        let mut html = String::new();
        let mut open = Vec::new();
        for _ in 0..1 + next(14) {
            match next(5) {
                0 | 1 => {
                    let tag = TAGS[next(tags)];
                    html.push_str(&format!("<{tag}{}{}>", ATTRS[next(attrs)], ATTRS[next(attrs)]));
                    if !matches!(tag, "br" | "img" | "input" | "hr" | "wbr") {
                        open.push(tag);
                    }
                }
                2 => html.push_str(TEXTS[next(texts)]),
                _ if next(40) == 0 => html.push_str(&format!("</{}>", TAGS[next(tags)])),
                _ => {
                    if let Some(tag) = open.pop() {
                        html.push_str(&format!("</{tag}>"));
                    }
                }
            }
        }
        if next(5) != 0 {
            while let Some(tag) = open.pop() {
                html.push_str(&format!("</{tag}>"));
            }
        }
        let context = CONTEXTS[next(CONTEXTS.len())];
        if let Some(got) = quick(&html, context) {
            taken += 1;
            assert_eq!(got, whole(&html, context), "seed {seed} in {context}: {html}");
        }
    }
    assert!(taken * 5 > seeds, "only {taken} of {seeds} were plain");
}

#[test]
fn what_is_left_to_the_parser_leaves_nothing_behind() {
    let mut doc = nexus_dom::parse_html("<div id=a></div>");
    let before = doc.len();
    // All but the end is plain.
    assert_eq!(nexus_dom::quick_fragment(&mut doc, "<p class=x>one<b>two</b></p><ul><li>x</ul>", "div"), None);
    assert_eq!(nexus_dom::quick_fragment(&mut doc, "<p class=x>one</p><table></table>", "div"), None);
    assert_eq!(doc.len(), before);
    let made = nexus_dom::quick_fragment(&mut doc, "<p class=x>one<b>two</b></p><!--c-->", "div").unwrap();
    assert_eq!((made.len(), doc.len()), (2, before + 5));
    assert_eq!(doc.outer_html(made[0]), "<p class=\"x\">one<b>two</b></p>");
    let p = doc.node(made[0]);
    assert!(p.parent.is_none() && p.next_sibling.is_none() && p.first_child != p.last_child);
}
