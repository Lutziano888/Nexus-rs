//! `canPlayType`: honest answers for what this crate can decode.

/// What `HTMLMediaElement.canPlayType(mime)` answers: `"probably"` (container and every codec listed are
/// supported), `"maybe"` (the container is, no codecs listed) or `""`.
pub fn can_play_type(mime: &str) -> &'static str {
    let mime = mime.trim();
    let (kind, params) = match mime.split_once(';') {
        Some((k, p)) => (k.trim().to_ascii_lowercase(), p),
        None => (mime.to_ascii_lowercase(), ""),
    };
    let video = matches!(kind.as_str(), "video/mp4" | "video/webm" | "video/x-m4v" | "video/m4v");
    let audio = matches!(
        kind.as_str(),
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" | "audio/aac" | "audio/mpeg" | "audio/mp3" | "audio/ogg" | "audio/wav" | "audio/wave" | "audio/x-wav" | "audio/flac" | "audio/x-flac" | "audio/webm" | "application/ogg"
    );
    if !video && !audio {
        return "";
    }
    let Some(list) = codecs_of(params) else { return "maybe" };
    let webm = kind.ends_with("/webm");
    let ogg = kind.ends_with("/ogg");
    let ok = |c: &str| {
        let c = c.trim().to_ascii_lowercase();
        let known = c.starts_with("avc1.") || c.starts_with("avc3.") || c == "vp8" || c == "vp8.0" || c == "mp4a.40.2" || c == "mp4a.40.02" || c == "mp4a.69" || c == "mp4a.6b" || c == "mp3" || c == "vorbis" || c == "flac" || c == "pcm";
        // H.264 and AAC are not put in webm or ogg; VP8 and Vorbis not in mp4 here (the container would take them, but pages never do).
        let fits = if webm { c == "vp8" || c == "vp8.0" || c == "vorbis" } else if ogg { c == "vorbis" || c == "flac" } else { !(c == "vp8" || c == "vp8.0" || c == "vorbis") || kind == "audio/ogg" };
        known && fits
    };
    if list.is_empty() || !list.iter().all(|c| ok(c)) {
        return "";
    }
    "probably"
}

/// The codec names of `codecs="a, b"` in a MIME parameter list; `None` without such a parameter.
fn codecs_of(params: &str) -> Option<Vec<String>> {
    for p in params.split(';') {
        let p = p.trim();
        let Some((k, v)) = p.split_once('=') else { continue };
        if k.trim().eq_ignore_ascii_case("codecs") {
            let v = v.trim().trim_matches(|c| c == '"' || c == '\'');
            return Some(v.split(',').map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::can_play_type as c;

    #[test]
    fn answers_by_what_can_be_decoded() {
        assert_eq!(c("video/mp4"), "maybe");
        assert_eq!(c("video/mp4; codecs=\"avc1.42E01E, mp4a.40.2\""), "probably");
        assert_eq!(c("video/mp4; codecs=\"avc1.64001f\""), "probably");
        assert_eq!(c("video/webm; codecs=\"vp8, vorbis\""), "probably");
        assert_eq!(c("video/webm; codecs=\"vp9\""), "");
        assert_eq!(c("video/webm; codecs=\"vp9, opus\""), "");
        assert_eq!(c("video/mp4; codecs=\"av01.0.05M.08\""), "");
        assert_eq!(c("video/mp4; codecs=\"hvc1.1.6.L93.B0\""), "");
        assert_eq!(c("audio/mpeg"), "maybe");
        assert_eq!(c("audio/ogg; codecs=\"vorbis\""), "probably");
        assert_eq!(c("audio/ogg; codecs=\"opus\""), "");
        assert_eq!(c("video/x-matroska"), "");
        assert_eq!(c("text/plain"), "");
        assert_eq!(c(""), "");
    }
}
