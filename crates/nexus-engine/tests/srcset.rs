use nexus_css::Device;
use nexus_dom::parse_html;
use nexus_engine::{parse_srcset, select_image, source_size, Candidate, Descriptor};

fn dev(w: f32, scale: f32) -> Device {
    Device { width: w, height: 800.0, scale, dark: false }
}

fn pick(html: &str, device: &Device) -> Option<(String, f32)> {
    let doc = parse_html(html);
    let img = doc.find_first("img").unwrap();
    select_image(&doc, img, device)
}

fn s(u: &str, d: f32) -> Option<(String, f32)> {
    Some((u.to_string(), d))
}

#[test]
fn x_descriptors() {
    let h = r#"<img srcset="a.png 1x, b.png 2x" src="c.png">"#;
    assert_eq!(pick(h, &dev(1280.0, 1.0)), s("a.png", 1.0));
    assert_eq!(pick(h, &dev(1280.0, 2.0)), s("b.png", 2.0));
    assert_eq!(pick(h, &dev(1280.0, 3.0)), s("b.png", 2.0));
}

#[test]
fn w_descriptors_with_sizes() {
    let h = r#"<img srcset="s.png 400w, l.png 1200w" sizes="(max-width: 600px) 100vw, 600px">"#;
    let (u, d) = pick(h, &dev(1280.0, 1.0)).unwrap();
    assert_eq!(u, "l.png");
    assert!((d - 2.0).abs() < 1e-4);
    let (u, d) = pick(h, &dev(500.0, 1.0)).unwrap();
    assert_eq!(u, "l.png");
    assert!((d - 2.4).abs() < 1e-4);
    assert_eq!(source_size(Some("(max-width: 600px) 100vw, 600px"), &dev(500.0, 1.0)), 500.0);
    assert_eq!(source_size(Some("(max-width: 600px) 100vw, 600px"), &dev(1280.0, 1.0)), 600.0);
}

#[test]
fn w_without_sizes_is_100vw() {
    let h = r#"<img srcset="s.png 640w, l.png 1280w">"#;
    assert_eq!(pick(h, &dev(1280.0, 1.0)), s("l.png", 1.0));
    assert_eq!(pick(h, &dev(640.0, 1.0)), s("s.png", 1.0));
}

#[test]
fn src_only() {
    assert_eq!(pick(r#"<img src="a.png">"#, &dev(1280.0, 2.0)), s("a.png", 1.0));
}

#[test]
fn no_src_no_srcset_is_none() {
    assert_eq!(pick("<img>", &Device::DESKTOP), None);
}

#[test]
fn picture_sources() {
    let h = r#"<picture>
        <source type="image/avif" srcset="a.avif">
        <source media="(max-width: 100px)" srcset="b.png">
        <source type="IMAGE/WebP" srcset="c.webp 2x">
        <img src="d.png"></picture>"#;
    assert_eq!(pick(h, &dev(1280.0, 2.0)), s("c.webp", 2.0));
    let h = r#"<picture><source type="image/avif" srcset="a.avif"><img src="d.png"></picture>"#;
    assert_eq!(pick(h, &Device::DESKTOP), s("d.png", 1.0));
    // a <source> after the <img>, or outside <picture>, does not count
    let h = r#"<picture><img src="d.png"><source srcset="e.png"></picture>"#;
    assert_eq!(pick(h, &Device::DESKTOP), s("d.png", 1.0));
    let h = r#"<div><source srcset="e.png"><img src="d.png"></div>"#;
    assert_eq!(pick(h, &Device::DESKTOP), s("d.png", 1.0));
}

#[test]
fn garbage_falls_back() {
    assert_eq!(pick(r#"<img srcset=", ," src="a.png">"#, &Device::DESKTOP), s("a.png", 1.0));
    assert_eq!(parse_srcset("a.png 1x 2x"), vec![]);
    assert_eq!(parse_srcset("a.png 0x"), vec![]);
    assert_eq!(source_size(Some("garbage"), &dev(700.0, 1.0)), 700.0);
    assert_eq!(source_size(Some("50%"), &dev(700.0, 1.0)), 700.0);
    assert_eq!(source_size(Some("auto"), &dev(700.0, 1.0)), 700.0);
    assert_eq!(source_size(None, &dev(700.0, 1.0)), 700.0);
}

#[test]
fn urls_with_commas() {
    let c = parse_srcset("data:image/png;base64,AAA= 1x");
    assert_eq!(c, vec![Candidate { url: "data:image/png;base64,AAA=".into(), descriptor: Descriptor::X(1.0) }]);
    let c = parse_srcset("a.png, b.png 2x");
    assert_eq!(c.len(), 2);
    assert_eq!(c[0].descriptor, Descriptor::X(1.0));
    assert_eq!(c[1].descriptor, Descriptor::X(2.0));
}

#[test]
fn sizes_calc() {
    assert_eq!(source_size(Some("calc(100vw - 32px)"), &dev(1280.0, 1.0)), 1248.0);
    assert_eq!(source_size(Some("(max-width: 600px) calc(50vw + 10px), 300px"), &dev(500.0, 1.0)), 260.0);
    assert_eq!(source_size(Some("calc(50% + 10px)"), &dev(500.0, 1.0)), 500.0);
    assert_eq!(source_size(Some("50%"), &dev(500.0, 1.0)), 500.0);
}

#[test]
fn hostile_inputs() {
    let h = r#"<img srcset="a.png 0w, b.png 99999999999w, c.png 1e39x" src="d.png">"#;
    assert_eq!(pick(h, &Device::DESKTOP), s("d.png", 1.0));
    let h = r#"<img srcset="s.png 400w" sizes="0px" src="d.png">"#;
    assert_eq!(pick(h, &Device::DESKTOP), s("d.png", 1.0));
}
