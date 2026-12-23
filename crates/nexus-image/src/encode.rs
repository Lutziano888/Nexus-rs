/// Straight RGBA8 pixels as a JPEG file over black (JPEG has no transparency); `quality` from 0 to 1.
pub fn encode_jpeg(rgba: &[u8], width: u32, height: u32, quality: f32) -> Option<Vec<u8>> {
    let over = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
    let rgb: Vec<u8> = rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [r, g, b].map(|c| over(c, a))).collect();
    let mut out = Vec::new();
    let quality = (quality * 100.0).round().clamp(1.0, 100.0) as u8;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&rgb, width, height, image::ExtendedColorType::Rgb8).ok()?;
    Some(out)
}
