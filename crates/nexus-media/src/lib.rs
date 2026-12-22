//! Playback of plain media files (`<video>`/`<audio>` with mp4, webm, ogg, mp3, wav, flac): container reading,
//! decoding and audio output, in pure Rust. Decoding runs on a thread of its own per [`Player`]; the window thread
//! only asks for the current state and for new pictures (see [`Player::poll`]), so it never waits for a decoder.
//!
//! Video: H.264 (Constrained Baseline, Main, High) and VP8. Audio: AAC-LC, MP3, Vorbis, FLAC, PCM. Not covered:
//! VP9, AV1, HEVC, Opus, DRM, adaptive streaming (`MediaSource`). The whole file is fetched before playback starts.

mod audio;
#[cfg(test)]
mod bench;
mod codec;
mod demux;
mod live;
#[cfg(windows)]
mod mf;
mod player;
mod video;
mod yuv;

use std::sync::Arc;

pub use audio::AudioMode;
pub use codec::can_play_type;
pub use live::Live;
pub use demux::Demux;
pub use player::{Fetch, Info, Open, Player, Poll, Snapshot};

/// One decoded picture: RGBA, 8 bits per channel, row after row, opaque.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

/// Largest picture side that is decoded; larger videos fail with an error.
pub const MAX_SIDE: u32 = 8192;
/// Largest file that is loaded.
pub const MAX_FILE: usize = 512 << 20;
