//! H.264 through the decoder Windows brings (Media Foundation): several times as fast as the one of our own, and on
//! more than one processor core. The pictures are the same: decoding H.264 is defined to the bit.

use std::mem::ManuallyDrop;

use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};

use crate::video::{parse_avcc, to_annex_b};
use crate::yuv::i420_to_frame;
use crate::Frame;

pub(crate) struct MfH264 {
    decoder: IMFTransform,
    /// Annex-B parameter sets from `avcC`, sent ahead of the first sample.
    header: Vec<u8>,
    pub nal_len: usize,
    header_sent: bool,
    /// Presentation times of the samples fed whose pictures are not out yet, ascending. The pictures come out in
    /// display order, but the decoder stamps them with the times in the order the samples went in.
    times: Vec<f64>,
    /// Bytes of an output buffer; 0 when the decoder brings its own.
    out_bytes: u32,
    layout: Layout,
    /// The planes of the picture being taken out, kept for their memory.
    planes: (Vec<u8>, Vec<u8>, Vec<u8>),
}

/// Where the visible picture lies in an output buffer: rows of `stride` bytes, luma of `rows` rows and then the
/// colour rows, the picture itself `width` x `height` from (`x`, `y`).
#[derive(Clone, Copy, Default)]
struct Layout {
    stride: usize,
    rows: usize,
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

fn fail(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("H.264 (Windows), {what}: {e}")
}

impl MfH264 {
    pub fn new(avcc: &[u8]) -> Result<MfH264, String> {
        let (header, nal_len) = parse_avcc(avcc).ok_or("avcC unlesbar")?;
        // SAFETY: plain calls; a thread that already joined the other kind of apartment keeps it, which works too.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            // Stays up for the life of the program: players come and go.
            MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(fail("start"))?;
            let decoder: IMFTransform = CoCreateInstance(&CMSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).map_err(fail("decoder"))?;
            let input = MFCreateMediaType().map_err(fail("type"))?;
            input.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(fail("type"))?;
            input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(fail("type"))?;
            decoder.SetInputType(0, &input, 0).map_err(fail("input"))?;
            let mut this = MfH264 { decoder, header, nal_len, header_sent: false, times: Vec::new(), out_bytes: 0, layout: Layout::default(), planes: Default::default() };
            this.choose_output()?;
            this.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).map_err(fail("stream"))?;
            Ok(this)
        }
    }

    /// Takes NV12 as output, in the size the decoder offers it now.
    fn choose_output(&mut self) -> Result<(), String> {
        // SAFETY: calls on the live decoder; the blob is read into a struct of its size.
        unsafe {
            let mut index = 0;
            let output = loop {
                let kind = self.decoder.GetOutputAvailableType(0, index).map_err(fail("output types"))?;
                if kind.GetGUID(&MF_MT_SUBTYPE).map_err(fail("output types"))? == MFVideoFormat_NV12 {
                    break kind;
                }
                index += 1;
            };
            self.decoder.SetOutputType(0, &output, 0).map_err(fail("output"))?;
            let info = self.decoder.GetOutputStreamInfo(0).map_err(fail("output"))?;
            let brings = (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32) & info.dwFlags != 0;
            self.out_bytes = if brings { 0 } else { info.cbSize.max(1) };
            let size = output.GetUINT64(&MF_MT_FRAME_SIZE).map_err(fail("size"))?;
            let (width, height) = ((size >> 32) as usize, size as u32 as usize);
            let stride = output.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(width, |s| (s as i32).unsigned_abs() as usize);
            let mut layout = Layout { stride: stride.max(width), rows: height, x: 0, y: 0, width, height };
            let mut area = [0u8; std::mem::size_of::<MFVideoArea>()];
            if output.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None).is_ok() {
                let area: MFVideoArea = std::ptr::read_unaligned(area.as_ptr().cast());
                let (x, y) = (area.OffsetX.value.max(0) as usize, area.OffsetY.value.max(0) as usize);
                let (w, h) = (area.Area.cx.max(0) as usize, area.Area.cy.max(0) as usize);
                if w > 0 && h > 0 && x + w <= width && y + h <= height {
                    (layout.x, layout.y, layout.width, layout.height) = (x, y, w, h);
                }
            }
            self.layout = layout;
            Ok(())
        }
    }

    pub fn decode(&mut self, pts: f64, sample: &[u8], out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        let Some(mut data) = to_annex_b(sample, self.nal_len) else { return Ok(()) };
        if !self.header_sent {
            data.splice(0..0, self.header.iter().copied());
            self.header_sent = true;
        }
        // SAFETY: the buffer is as long as `data`, and locked while it is written.
        let input = unsafe {
            let length = u32::try_from(data.len()).map_err(|_| "H.264: Bild zu groß")?;
            let buffer = MFCreateMemoryBuffer(length).map_err(fail("buffer"))?;
            let mut at = std::ptr::null_mut();
            buffer.Lock(&mut at, None, None).map_err(fail("buffer"))?;
            std::ptr::copy_nonoverlapping(data.as_ptr(), at, data.len());
            buffer.Unlock().map_err(fail("buffer"))?;
            buffer.SetCurrentLength(length).map_err(fail("buffer"))?;
            let input = MFCreateSample().map_err(fail("sample"))?;
            input.AddBuffer(&buffer).map_err(fail("sample"))?;
            input.SetSampleTime((pts * 1e7).round() as i64).map_err(fail("sample"))?;
            input
        };
        // SAFETY: a call on the live decoder.
        let mut taken = unsafe { self.decoder.ProcessInput(0, &input, 0) };
        if taken.as_ref().is_err_and(|e| e.code() == MF_E_NOTACCEPTING) {
            // It is full: its pictures first.
            self.take(out)?;
            // SAFETY: as above.
            taken = unsafe { self.decoder.ProcessInput(0, &input, 0) };
        }
        taken.map_err(fail("decode"))?;
        self.times.insert(self.times.partition_point(|&t| t < pts), pts);
        self.take(out)
    }

    /// Appends the pictures that are ready, in display order.
    fn take(&mut self, out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        let mut changes = 0;
        loop {
            // SAFETY: the sample handed in is taken back out of the struct whatever the call says, and dropped once.
            let (result, sample) = unsafe {
                let sample = if self.out_bytes == 0 {
                    None
                } else {
                    let sample = MFCreateSample().map_err(fail("sample"))?;
                    sample.AddBuffer(&MFCreateMemoryBuffer(self.out_bytes).map_err(fail("buffer"))?).map_err(fail("sample"))?;
                    Some(sample)
                };
                let mut buffers = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(sample), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
                let mut status = 0;
                let result = self.decoder.ProcessOutput(0, &mut buffers, &mut status);
                drop(ManuallyDrop::take(&mut buffers[0].pEvents));
                (result, ManuallyDrop::take(&mut buffers[0].pSample))
            };
            match result {
                Ok(()) => {
                    if let Some(sample) = sample {
                        self.picture(&sample, out)?;
                    }
                }
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE && changes < 8 => {
                    changes += 1;
                    self.choose_output()?;
                }
                Err(e) => return Err(fail("picture")(e)),
            }
        }
    }

    fn picture(&mut self, sample: &IMFSample, out: &mut Vec<(f64, Frame)>) -> Result<(), String> {
        let l = self.layout;
        let pts = if self.times.is_empty() { 0.0 } else { self.times.remove(0) };
        // SAFETY: the buffer is read only while locked, and only within the length it reports.
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().map_err(fail("buffer"))?;
            let (mut at, mut length) = (std::ptr::null_mut(), 0);
            buffer.Lock(&mut at, None, Some(&mut length)).map_err(fail("buffer"))?;
            let data = std::slice::from_raw_parts(at as *const u8, length as usize);
            let (w, h) = (l.width, l.height);
            let (half, lines) = (w.div_ceil(2), h.div_ceil(2));
            let (luma, colour) = (&mut self.planes.0, (&mut self.planes.1, &mut self.planes.2));
            luma.clear();
            colour.0.clear();
            colour.1.clear();
            let fits = data.len() >= l.stride * (l.rows + l.rows.div_ceil(2));
            if fits {
                for row in data[l.stride * l.y..].chunks_exact(l.stride).take(h) {
                    luma.extend_from_slice(&row[l.x..l.x + w]);
                }
                // The colour plane holds U and V in turn, one pair for each two pixels of two rows.
                for row in data[l.stride * (l.rows + l.y / 2)..].chunks_exact(l.stride).take(lines) {
                    for pair in row[l.x / 2 * 2..].chunks_exact(2).take(half) {
                        colour.0.push(pair[0]);
                        colour.1.push(pair[1]);
                    }
                }
            }
            buffer.Unlock().map_err(fail("buffer"))?;
            if !fits {
                return Err("H.264 (Windows): Bild kürzer als erwartet".into());
            }
        }
        if let Some(frame) = i420_to_frame(l.width, l.height, &self.planes.0, &self.planes.1, &self.planes.2) {
            out.push((pts, frame));
        }
        Ok(())
    }

    /// The pictures still held back at the end of the stream.
    pub fn finish(&mut self, out: &mut Vec<(f64, Frame)>) {
        // SAFETY: calls on the live decoder.
        let told = unsafe {
            self.decoder.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0).and_then(|()| self.decoder.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0))
        };
        if told.is_ok() {
            let _ = self.take(out);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::demux::{Demux, Packet, VideoKind};
    use crate::video::VideoDecoder;

    /// Both decoders, the whole file: the same pictures at the same times.
    fn compare(file: &str) {
        let path = format!("{}/tests/data/{file}", env!("CARGO_MANIFEST_DIR"));
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).unwrap());
        let mut demux = Demux::open(bytes, Some("mp4"), None).unwrap();
        let VideoKind::H264 { avcc } = demux.video.as_ref().unwrap().kind.clone() else { panic!("not H.264") };
        let mut ours = VideoDecoder::software(&avcc).unwrap();
        let mut theirs = MfH264::new(&avcc).unwrap();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        while let Some(packet) = demux.next().unwrap() {
            if let Packet::Video { pts, data, .. } = packet {
                ours.decode(pts, &data, &mut a).unwrap();
                theirs.decode(pts, &data, &mut b).unwrap();
            }
        }
        ours.finish(&mut a);
        theirs.finish(&mut b);
        assert!(!a.is_empty(), "{file}");
        assert_eq!(a.len(), b.len(), "{file}");
        for (i, ((at, one), (bt, other))) in a.iter().zip(&b).enumerate() {
            assert!((at - bt).abs() < 1e-3, "{file} picture {i}: at {at} and {bt}");
            assert_eq!((one.width, one.height), (other.width, other.height), "{file} picture {i}");
            assert!(one.rgba == other.rgba, "{file} picture {i} differs");
        }
    }

    #[test]
    fn gives_the_pictures_our_own_decoder_gives() {
        for file in ["test_h264_aac.mp4", "test_long_v.mp4", "test_long_small_v.mp4", "test_frag_v.mp4"] {
            compare(file);
        }
    }
}
