use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::{ExtendedColorType, Frame, ImageEncoder, RgbaImage};
use nexus_image::{Format, MAX_BITMAP, decode, probe, sniff};

fn png_rgba(w: u32, h: u32, px: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    PngEncoder::new(&mut out).write_image(px, w, h, ExtendedColorType::Rgba8).unwrap();
    out
}

fn solid(w: u32, h: u32) -> Vec<u8> {
    png_rgba(w, h, &[10, 20, 30, 255].repeat((w * h) as usize))
}

fn jpeg(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let px = [200u8, 100, 50].repeat((w * h) as usize);
    JpegEncoder::new(&mut out).write_image(&px, w, h, ExtendedColorType::Rgb8).unwrap();
    out
}

fn gif(w: u32, h: u32, colors: &[[u8; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        enc.set_repeat(Repeat::Infinite).unwrap();
        for c in colors {
            let img = RgbaImage::from_pixel(w, h, image::Rgba(*c));
            enc.encode_frame(Frame::new(img)).unwrap();
        }
    }
    out
}

fn webp(w: u32, h: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let px = [1u8, 2, 3, 255].repeat((w * h) as usize);
    WebPEncoder::new_lossless(&mut out).write_image(&px, w, h, ExtendedColorType::Rgba8).unwrap();
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
        }
    }
    !c
}

fn png_header(w: u32, h: u32) -> Vec<u8> {
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = b"IHDR".to_vec();
    chunk.extend_from_slice(&w.to_be_bytes());
    chunk.extend_from_slice(&h.to_be_bytes());
    chunk.extend_from_slice(&[8, 6, 0, 0, 0]);
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&crc32(&chunk).to_be_bytes());
    // an empty IDAT, so the decoder reaches the end of the header info
    let idat = b"IDAT".to_vec();
    out.extend_from_slice(&0u32.to_be_bytes());
    out.extend_from_slice(&idat);
    out.extend_from_slice(&crc32(&idat).to_be_bytes());
    out
}

#[test]
fn sniffs_by_magic_bytes() {
    assert_eq!(sniff(&solid(2, 2)), Some(Format::Png));
    assert_eq!(sniff(&jpeg(8, 8)), Some(Format::Jpeg));
    assert_eq!(sniff(&gif(2, 2, &[[1, 2, 3, 255]])), Some(Format::Gif));
    assert_eq!(sniff(&webp(2, 2)), Some(Format::Webp));
    assert_eq!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), Some(Format::Svg));
    assert_eq!(sniff(b"GIF8"), None);
    assert_eq!(sniff(b""), None);
}

#[test]
fn probe_reads_sizes() {
    assert_eq!(probe(&solid(3, 2)), Some((Format::Png, 3, 2)));
    assert_eq!(probe(&jpeg(3, 2)), Some((Format::Jpeg, 3, 2)));
    assert_eq!(probe(&gif(3, 2, &[[1, 2, 3, 255]])), Some((Format::Gif, 3, 2)));
    assert_eq!(probe(&webp(3, 2)), Some((Format::Webp, 3, 2)));
}

#[test]
fn decode_keeps_pixels() {
    let b = decode(&png_rgba(2, 1, &[255, 0, 0, 255, 0, 0, 255, 128]), 2, 1).unwrap();
    assert_eq!((b.width(), b.height()), (2, 1));
    assert_eq!(b.data(), &[255, 0, 0, 255, 0, 0, 128, 128]);
    assert_eq!(b.bytes(), 8);
}

#[test]
fn decode_shrinks_but_never_grows() {
    let png = solid(100, 50);
    let b = decode(&png, 10, 5).unwrap();
    assert_eq!((b.width(), b.height()), (10, 5));
    let b = decode(&png, 400, 200).unwrap();
    assert_eq!((b.width(), b.height()), (100, 50));
}

#[test]
fn decode_caps_the_bitmap() {
    let b = decode(&solid(4000, 2000), 4000, 2000).unwrap();
    assert!(b.bytes() <= MAX_BITMAP);
    let ratio = b.width() as i64 - 2 * b.height() as i64;
    assert!(ratio.abs() <= 1, "{}x{}", b.width(), b.height());
    assert!(b.width() >= 1 && b.height() >= 1);
}

#[test]
fn oversized_headers_are_rejected() {
    for (w, h) in [(40_000, 1), (20_000, 20_000), (0, 0)] {
        let png = png_header(w, h);
        assert_eq!(probe(&png), None, "{w}x{h}");
        assert!(decode(&png, 100, 100).is_none(), "{w}x{h}");
    }
    // sanity: the hand-made header is accepted when small
    assert_eq!(probe(&png_header(5, 4)), Some((Format::Png, 5, 4)));
}

#[test]
fn garbage_is_none() {
    let png = solid(50, 50);
    assert!(decode(&png[..png.len() / 2], 50, 50).is_none());
    let noise: Vec<u8> = (0..500u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8).collect();
    assert!(decode(&noise, 10, 10).is_none());
    assert!(decode(&jpeg(16, 16)[..4], 16, 16).is_none());
    assert!(decode(&[0xFF, 0xD8, 0xFF, 0xE0], 16, 16).is_none());
    assert!(decode(&solid(4, 4), 0, 0).is_none());
}

#[test]
fn gif_and_webp_take_the_first_frame() {
    let g = gif(4, 4, &[[255, 0, 0, 255], [0, 255, 0, 255]]);
    let b = decode(&g, 4, 4).unwrap();
    assert_eq!(&b.data()[..4], &[255, 0, 0, 255]);
    let b = decode(&webp(4, 4), 4, 4).unwrap();
    assert_eq!(&b.data()[..4], &[1, 2, 3, 255]);
}

#[test]
fn downscaling_does_not_leave_dark_halos() {
    // transparent black next to opaque red, squeezed into one pixel
    let png = png_rgba(2, 1, &[0, 0, 0, 0, 255, 0, 0, 255]);
    let b = decode(&png, 1, 1).unwrap();
    assert_eq!((b.width(), b.height()), (1, 1));
    let d = b.data();
    assert!(d[3] > 0);
    assert!((d[0] as i32 - d[3] as i32).abs() <= 1, "premultiplied red {} vs alpha {}", d[0], d[3]);
}

const SVG: &[u8] = br##"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" width="20" height="10" viewBox="0 0 20 10"><rect width="10" height="10" fill="#f00"/></svg>"##;

#[test]
fn svg_is_sniffed_probed_and_rasterized_at_the_asked_size() {
    assert_eq!(sniff(SVG), Some(Format::Svg));
    assert_eq!(probe(SVG), Some((Format::Svg, 20, 10)));
    let bmp = decode(SVG, 40, 20).unwrap();
    assert_eq!((bmp.width(), bmp.height()), (40, 20));
    // Left half red and opaque, right half transparent (premultiplied RGBA).
    assert_eq!(&bmp.data()[..4], &[255, 0, 0, 255]);
    let right = ((5 * 40) + 30) * 4;
    assert_eq!(bmp.data()[right + 3], 0);
    assert_eq!(sniff(b"<html><body>hi</body></html>"), None);
}

#[test]
fn an_svg_keeps_its_shape_in_a_box_of_another_shape() {
    // A 10 x 10 black square rendered into a 40 x 20 box: centered 20 x 20, transparent on both sides.
    let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 10 10"><rect width="10" height="10"/></svg>"#;
    let b = decode(svg, 40, 20).expect("decodes");
    let px = |x: usize, y: usize| b.data()[(y * 40 + x) * 4 + 3];
    assert_eq!(px(2, 10), 0);
    assert_eq!(px(20, 10), 255);
    assert_eq!(px(37, 10), 0);
}

/// An icon file (`favicon.ico`) with a PNG picture for each side in `sides`, all of one color each.
fn ico(sides: &[(u32, [u8; 4])]) -> Vec<u8> {
    let pictures: Vec<Vec<u8>> = sides.iter().map(|&(n, c)| png_rgba(n, n, &c.repeat((n * n) as usize))).collect();
    let mut out = vec![0, 0, 1, 0, sides.len() as u8, 0];
    let mut at = 6 + 16 * sides.len();
    for (&(n, _), p) in sides.iter().zip(&pictures) {
        out.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        out.extend((p.len() as u32).to_le_bytes());
        out.extend((at as u32).to_le_bytes());
        at += p.len();
    }
    out.extend(pictures.concat());
    out
}

#[test]
fn an_icon_file_is_its_largest_picture() {
    let file = ico(&[(16, [255, 0, 0, 255]), (32, [0, 0, 255, 255])]);
    assert_eq!(sniff(&file), Some(Format::Ico));
    assert_eq!(probe(&file), Some((Format::Ico, 32, 32)));
    let b = decode(&file, 16, 16).unwrap();
    assert_eq!((b.width(), b.height(), &b.data()[..4]), (16, 16, &[0, 0, 255, 255][..]));
    assert_eq!(decode(&file[..40], 16, 16), None);
    assert_eq!(sniff(&[0, 0, 1, 0]), None, "no picture in it");
}
