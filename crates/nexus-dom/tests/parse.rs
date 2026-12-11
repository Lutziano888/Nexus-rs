use nexus_dom::*;

fn body_children(d: &Document) -> Vec<String> {
    let body = d.find_first("body").expect("body exists");
    d.children(body)
        .map(|c| d.local_name(c).unwrap_or("#text").to_string())
        .collect()
}

#[test]
fn parses_simple_document() {
    let d = parse_html(
        "<!DOCTYPE html><html><head><title>T</title></head><body><p class=\"a\">Hi</p></body></html>",
    );
    assert_eq!(
        d.dump(),
        "#document\n  <!DOCTYPE html>\n  <html>\n    <head>\n      <title>\n        \"T\"\n    <body>\n      <p class=\"a\">\n        \"Hi\""
    );
}

#[test]
fn empty_input_gives_html_head_body() {
    assert_eq!(parse_html("").dump(), "#document\n  <html>\n    <head>\n    <body>");
}

#[test]
fn implied_end_tags() {
    let d = parse_html("<p>a<p>b");
    assert_eq!(body_children(&d), ["p", "p"]);
}

#[test]
fn adjacent_text_is_merged() {
    let d = parse_html("<b>x</b>a&amp;b");
    assert_eq!(body_children(&d), ["b", "#text"]);
    let body = d.find_first("body").unwrap();
    assert_eq!(d.text_content(body), "xa&b");
}

#[test]
fn table_text_is_foster_parented() {
    let d = parse_html("<table>x<tr><td>y</td></tr></table>");
    assert_eq!(body_children(&d), ["#text", "table"]);
    let t = d.find_first("table").unwrap();
    assert_eq!(d.text_content(t), "y");
}

#[test]
fn template_content_is_kept() {
    let d = parse_html("<template><p>t</p></template>");
    let t = d.find_first("template").unwrap();
    let c = d.element(t).unwrap().template_contents.unwrap();
    assert_eq!(d.text_content(c), "t");
}

#[test]
fn quirks_mode_without_doctype() {
    assert_eq!(parse_html("<p>x").quirks_mode, QuirksMode::Quirks);
}

#[test]
fn comments_and_escapes_in_dump() {
    let d = parse_html("<!DOCTYPE html><body><!-- c -->a\nb");
    assert!(d.dump().ends_with("    <body>\n      <!-- c -->\n      \"a\\nb\""), "{}", d.dump());
}

#[test]
fn deep_nesting_does_not_overflow() {
    // 5000 levels on a 256 KB stack leaves ~50 bytes per level: any recursive walk would overflow.
    let html = "<div>".repeat(5_000);
    let n = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            let d = parse_html(&html);
            let _ = d.dump();
            d.len()
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(n > 1000);
}

#[test]
fn noscript_content_is_markup_because_scripting_is_off() {
    let doc = parse_html("<body><noscript><p>x</p></noscript>");
    let noscript = doc.find_first("noscript").unwrap();
    assert_eq!(doc.element_children(noscript).count(), 1, "{}", doc.dump());
}

#[test]
fn declarative_shadow_roots_are_flattened_with_slotted_children() {
    let mut doc = parse_html(
        "<body><my-box id=h><template shadowrootmode=open><b id=s>x</b><div id=d><slot></slot></div><i id=n><slot name=n></slot></i></template>\
         <span id=l>light</span><u slot=n id=u>named</u><p id=lost slot=zzz>gone</p></my-box>",
    );
    assert_eq!(doc.flatten_shadow_roots(), 1);
    let id = |doc: &nexus_dom::Document, name: &str| doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some(name));
    let h = id(&doc, "h").unwrap();
    let kids: Vec<_> = doc.children(h).filter_map(|c| doc.attr(c, "id").map(str::to_owned)).collect();
    assert_eq!(kids, ["s", "d", "n"]);
    let d = id(&doc, "d").unwrap();
    assert_eq!(doc.text_content(d), "light");
    assert_eq!(doc.text_content(id(&doc, "n").unwrap()), "named");
    assert!(id(&doc, "lost").is_none() || doc.node(id(&doc, "lost").unwrap()).parent.is_none());
    assert!(doc.find_first("template").is_none());
}
