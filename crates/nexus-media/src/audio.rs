//! Audio: decoding to f32, conversion to the output format, and the output device.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder as SymDecoder, AudioDecoderOptions};

/// Whether a [`crate::Player`] opens the audio device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioMode {
    /// Sound through the default output device; without one (or without support on this system) the player runs
    /// silently with the clock of the system.
    Device,
    /// Never opens a device: tests and silent playback.
    Silent,
}

/// The queue the output device plays from and the clock that follows from it.
pub(crate) struct AudioShared {
    q: Mutex<Queue>,
    /// The device plays the queue (else it outputs silence and takes nothing).
    pub playing: AtomicBool,
    /// Volume times 1 or 0 (muted), as `f32` bits.
    gain: AtomicU32,
}

pub(crate) struct Queue {
    samples: VecDeque<f32>,
    /// Media time of the first frame played since the last reset; `None` until the first samples arrive.
    origin: Option<f64>,
    /// Frames handed to the device since the last reset.
    consumed: u64,
    /// While the device takes sound: when the clock was last set, its value then (seconds after `origin`) and how far
    /// it may run without another block.
    anchor: Option<(Instant, f64, f64)>,
    pub channels: usize,
    pub rate: u32,
}

impl AudioShared {
    pub fn new(rate: u32, channels: usize) -> Arc<AudioShared> {
        Arc::new(AudioShared {
            q: Mutex::new(Queue { samples: VecDeque::new(), origin: None, consumed: 0, anchor: None, channels: channels.max(1), rate: rate.max(1) }),
            playing: AtomicBool::new(false),
            gain: AtomicU32::new(1.0f32.to_bits()),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.q.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set_gain(&self, volume: f64, muted: bool) {
        let g = if muted { 0.0 } else { volume.clamp(0.0, 1.0) as f32 };
        self.gain.store(g.to_bits(), Ordering::Relaxed);
    }

    /// Appends samples (interleaved, in the format of the device) that start at media time `pts`.
    pub fn push(&self, pts: f64, samples: &[f32]) {
        let mut q = self.lock();
        if q.origin.is_none() {
            q.origin = Some(pts);
        }
        q.samples.extend(samples.iter().copied());
    }

    /// The sample rate and channel count of the queue.
    pub fn queue_format(&self) -> (u32, usize) {
        let q = self.lock();
        (q.rate, q.channels)
    }

    /// Seconds of sound waiting in the queue.
    pub fn queued_secs(&self) -> f64 {
        let q = self.lock();
        (q.samples.len() / q.channels) as f64 / q.rate as f64
    }

    /// Empties the queue; the next samples start the clock again.
    pub fn reset(&self) {
        let mut q = self.lock();
        q.samples.clear();
        q.origin = None;
        q.consumed = 0;
        q.anchor = None;
    }

    /// The media time of what is being played now; `None` before the first samples arrived after a reset.
    pub fn clock(&self) -> Option<f64> {
        self.clock_at(Instant::now())
    }

    fn clock_at(&self, now: Instant) -> Option<f64> {
        let q = self.lock();
        q.origin.map(|o| o + q.played(now))
    }

    /// Fills `out` from the queue (silence where it is empty or while not playing); counts what it took.
    #[cfg_attr(not(any(windows, target_os = "macos", test)), allow(dead_code))]
    fn fill(&self, out: &mut [f32]) {
        self.fill_at(out, Instant::now());
    }

    fn fill_at(&self, out: &mut [f32], now: Instant) {
        let gain = f32::from_bits(self.gain.load(Ordering::Relaxed));
        let mut q = self.lock();
        let ch = q.channels;
        let mut n = 0;
        if self.playing.load(Ordering::Relaxed) {
            n = out.len().min(q.samples.len()) / ch * ch;
            for (o, s) in out.iter_mut().zip(q.samples.drain(..n)) {
                *o = s * gain;
            }
        }
        q.took((n / ch) as u64, now);
        out[n..].fill(0.0);
    }
}

impl Queue {
    /// Seconds of sound after `origin` that are being heard at `now`.
    fn played(&self, now: Instant) -> f64 {
        let handed = self.consumed as f64 / self.rate as f64;
        self.anchor.map_or(handed, |(at, value, limit)| (value + now.saturating_duration_since(at).as_secs_f64()).min(limit))
    }

    /// The device took `frames` at `now`. It asks in blocks (10 ms with Windows) and not quite on time, so the clock
    /// runs by itself and is only nudged towards the start of the newest block.
    fn took(&mut self, frames: u64, now: Instant) {
        if frames == 0 {
            self.anchor = None;
            return;
        }
        let start = self.consumed as f64 / self.rate as f64;
        let value = match self.anchor {
            Some((at, value, limit)) => {
                let ran = (value + now.saturating_duration_since(at).as_secs_f64()).min(limit);
                if (start - ran).abs() > 0.05 { start } else { ran + (start - ran) * 0.1 }
            }
            None => start,
        };
        self.consumed += frames;
        // The next block may be late: the clock runs on into it for a moment, and stops if none comes.
        let limit = self.consumed as f64 / self.rate as f64 + (frames as f64 / self.rate as f64).min(0.02);
        self.anchor = Some((now, value, limit));
    }
}

/// An open output stream; playing stops when it is dropped. Not `Send` on every system: keep it on the thread that
/// made it.
pub(crate) struct AudioOut {
    pub shared: Arc<AudioShared>,
    _stream: Box<dyn std::any::Any>,
}

/// Opens the default output device and starts its stream (silent until `shared.playing`).
pub(crate) fn open_device() -> Option<AudioOut> {
    device::open()
}

#[cfg(any(windows, target_os = "macos"))]
mod device {
    use super::*;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample};

    fn build<T: SizedSample + FromSample<f32> + 'static>(dev: &cpal::Device, config: cpal::StreamConfig, shared: Arc<AudioShared>) -> Option<cpal::Stream> {
        let mut scratch: Vec<f32> = Vec::new();
        let s = shared.clone();
        let stream = dev
            .build_output_stream(
                config,
                move |data: &mut [T], _| {
                    scratch.resize(data.len(), 0.0);
                    s.fill(&mut scratch);
                    for (d, v) in data.iter_mut().zip(&scratch) {
                        *d = T::from_sample(*v);
                    }
                },
                |_e| {},
                None,
            )
            .ok()?;
        stream.play().ok()?;
        Some(stream)
    }

    pub fn open() -> Option<AudioOut> {
        let host = cpal::default_host();
        let dev = host.default_output_device()?;
        let cfg = dev.default_output_config().ok()?;
        let format = cfg.sample_format();
        let config: cpal::StreamConfig = cfg.into();
        let shared = AudioShared::new(config.sample_rate, config.channels as usize);
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&dev, config, shared.clone())?,
            SampleFormat::I16 => build::<i16>(&dev, config, shared.clone())?,
            SampleFormat::I32 => build::<i32>(&dev, config, shared.clone())?,
            SampleFormat::U16 => build::<u16>(&dev, config, shared.clone())?,
            _ => return None,
        };
        Some(AudioOut { shared, _stream: Box::new(stream) })
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod device {
    use super::*;

    pub fn open() -> Option<AudioOut> {
        None
    }
}

/// Sound decoder of one track.
pub(crate) struct AudioDecoder {
    dec: Box<dyn SymDecoder>,
    buf: Vec<f32>,
}

impl AudioDecoder {
    pub fn new(params: &AudioCodecParameters) -> Result<AudioDecoder, String> {
        let dec = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|e| e.to_string())?;
        Ok(AudioDecoder { dec, buf: Vec::new() })
    }

    /// Decodes a packet: (interleaved samples, rate, channels).
    pub fn decode(&mut self, packet: &symphonia::core::packet::Packet) -> Result<(&[f32], u32, usize), String> {
        let decoded = self.dec.decode(packet).map_err(|e| e.to_string())?;
        let (rate, ch) = (decoded.spec().rate(), decoded.spec().channels().count());
        self.buf.clear();
        decoded.copy_to_vec_interleaved::<f32>(&mut self.buf);
        Ok((&self.buf, rate, ch))
    }

    pub fn reset(&mut self) {
        self.dec.reset();
    }
}

/// Converts decoded sound to the channels and rate of the device (linear interpolation).
pub(crate) struct Converter {
    in_rate: u32,
    in_ch: usize,
    out_rate: u32,
    out_ch: usize,
    /// Position in input frames, relative to the first frame of the next chunk (may be -1: the carried frame).
    pos: f64,
    carry: Option<Vec<f32>>,
}

impl Converter {
    pub fn new(out_rate: u32, out_ch: usize) -> Converter {
        Converter { in_rate: out_rate, in_ch: out_ch, out_rate, out_ch, pos: 0.0, carry: None }
    }

    pub fn reset(&mut self) {
        self.pos = 0.0;
        self.carry = None;
    }

    /// Maps one input frame to `out_ch` channels.
    fn map(&self, f: &[f32], out: &mut Vec<f32>) {
        let (i, o) = (self.in_ch, self.out_ch);
        if i == o {
            out.extend_from_slice(f);
        } else if i == 1 {
            out.extend(std::iter::repeat_n(f[0], o));
        } else if o == 1 {
            out.push(f.iter().sum::<f32>() / i as f32);
        } else if o == 2 && i >= 3 {
            // Layout L R C LFE (Ls Rs …): the centre and the surrounds go to both sides.
            let c = f.get(2).copied().unwrap_or(0.0) * 0.707;
            let ls = f.get(4).copied().unwrap_or(0.0) * 0.707;
            let rs = f.get(5).copied().unwrap_or(0.0) * 0.707;
            out.push((f[0] + c + ls) * 0.6);
            out.push((f[1] + c + rs) * 0.6);
        } else {
            for c in 0..o {
                out.push(f.get(c).copied().unwrap_or(0.0));
            }
        }
    }

    /// Appends the converted `input` (interleaved, `rate` and `ch` as decoded) to `out`.
    pub fn push(&mut self, input: &[f32], rate: u32, ch: usize, out: &mut Vec<f32>) {
        if ch == 0 || rate == 0 {
            return;
        }
        if (rate, ch) != (self.in_rate, self.in_ch) {
            self.in_rate = rate;
            self.in_ch = ch;
            self.reset();
        }
        let n = input.len() / ch;
        if n == 0 {
            return;
        }
        let mut mapped = Vec::with_capacity(n * self.out_ch);
        for f in input.chunks_exact(ch) {
            self.map(f, &mut mapped);
        }
        let oc = self.out_ch;
        if rate == self.out_rate {
            out.extend_from_slice(&mapped);
            return;
        }
        let step = rate as f64 / self.out_rate as f64;
        let frame = |i: isize, carry: &Option<Vec<f32>>| -> Option<Vec<f32>> {
            if i < 0 { carry.clone() } else { mapped.get(i as usize * oc..i as usize * oc + oc).map(|s| s.to_vec()) }
        };
        while self.pos < (n - 1) as f64 {
            let idx = self.pos.floor() as isize;
            let frac = (self.pos - idx as f64) as f32;
            let (Some(a), Some(b)) = (frame(idx, &self.carry), frame(idx + 1, &self.carry)) else {
                // No carried frame (start of the stream): begin at the first frame.
                self.pos = 0.0;
                if idx < 0 {
                    continue;
                }
                break;
            };
            for c in 0..oc {
                out.push(a[c] + (b[c] - a[c]) * frac);
            }
            self.pos += step;
        }
        self.carry = Some(mapped[(n - 1) * oc..].to_vec());
        self.pos -= n as f64;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn same_rate_maps_channels_only() {
        let mut c = Converter::new(48_000, 2);
        let mut out = Vec::new();
        c.push(&[0.5, -0.5, 0.25], 48_000, 1, &mut out);
        assert_eq!(out, vec![0.5, 0.5, -0.5, -0.5, 0.25, 0.25]);
    }

    #[test]
    fn resampling_keeps_the_duration() {
        let mut c = Converter::new(48_000, 2);
        let mut out = Vec::new();
        // One second of 44.1 kHz mono ramp in chunks of 1000 frames.
        let ramp: Vec<f32> = (0..44_100).map(|i| i as f32 / 44_100.0).collect();
        for chunk in ramp.chunks(1000) {
            c.push(chunk, 44_100, 1, &mut out);
        }
        let frames = out.len() / 2;
        assert!((frames as i64 - 48_000).abs() <= 3, "{frames}");
        // The ramp stays monotonic across chunk borders.
        assert!(out.chunks(2).collect::<Vec<_>>().windows(2).all(|w| w[1][0] >= w[0][0] - 1e-6));
    }

    #[test]
    fn queue_clock_counts_what_was_played() {
        let a = AudioShared::new(100, 2);
        assert_eq!(a.clock(), None);
        a.push(5.0, &[0.1; 400]);
        assert!((a.queued_secs() - 2.0).abs() < 1e-9);
        a.playing.store(true, Ordering::Relaxed);
        let mut out = [0.0f32; 100];
        let t = Instant::now();
        a.fill_at(&mut out, t);
        // Half a second was handed to the device; it is heard during the next half second.
        assert!((a.clock_at(t).unwrap() - 5.0).abs() < 1e-9);
        assert!((a.clock_at(t + Duration::from_millis(200)).unwrap() - 5.2).abs() < 1e-9);
        // Without another block it stops shortly after what was handed over.
        assert!((a.clock_at(t + Duration::from_secs(3)).unwrap() - 5.52).abs() < 1e-9);
        a.playing.store(false, Ordering::Relaxed);
        a.fill(&mut out);
        assert!((a.clock().unwrap() - 5.5).abs() < 1e-9);
        assert!(out.iter().all(|&s| s == 0.0));
        a.reset();
        assert_eq!(a.clock(), None);
    }

    /// The device takes sound in blocks of 10 ms and not quite on time; the clock the pictures are shown by runs on
    /// evenly between the blocks, or pictures would stay on the screen for unequal times.
    #[test]
    fn the_clock_runs_evenly_between_the_blocks_the_device_takes() {
        let a = AudioShared::new(48_000, 2);
        a.push(0.0, &vec![0.1; 48_000 * 2 * 3]);
        a.playing.store(true, Ordering::Relaxed);
        let mut out = vec![0.0f32; 480 * 2];
        let start = Instant::now();
        let late = [0.0, 2.5, 0.5, 3.0, 1.0, 0.0, 2.0];
        let mut block = 0;
        let mut last = None::<f64>;
        for ms in 0..2000 {
            let now = start + Duration::from_millis(ms);
            while ms as f64 >= block as f64 * 10.0 + late[block % late.len()] {
                a.fill_at(&mut out, now);
                block += 1;
            }
            let t = a.clock_at(now).unwrap();
            assert!(t <= (block + 1) as f64 * 0.010 + 1e-9, "ahead of the sound handed over at {ms} ms: {t}");
            if let Some(last) = last.filter(|_| ms > 100) {
                let step = (t - last) * 1000.0;
                assert!((0.5..=1.6).contains(&step), "step of {step:.2} ms at {ms} ms");
            }
            assert!(ms <= 100 || (t - ms as f64 / 1000.0).abs() < 0.008, "drifted at {ms} ms: {t}");
            last = Some(t);
        }
    }
}
