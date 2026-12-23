//! `<video>` in a page: the player starts from the document, the size and pictures reach layout and paint, a click
//! on the controls plays.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nexus_css::Device;
use nexus_engine::*;

fn test_fonts() -> nexus_text::Fonts {
    nexus_text::Fonts::from_static(
        &[nexus_text::testfont::test(), nexus_text::testfont::test_bold(), nexus_text::testfont::fallback()],
        "Test",
    )
}

fn data_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../nexus-media/tests/data")
}

fn page(html: &str) -> Page {
    let base = Url::from_file_path(data_dir().join("page.html")).unwrap();
    let mut page = Page::load(html.as_bytes(), None, Some(&base), &NoLoader, &Device::DESKTOP);
    page.set_media_source(ImageSource { files: true, ..ImageSource::default() });
    page.media_scan(true);
    let mut fonts = test_fonts();
    page.layout(&mut fonts);
    page.paint(&fonts);
    page
}

/// Ticks until `done` holds for what was collected; panics after 10 s.
fn wait(page: &Page, mut done: impl FnMut(&MediaTick) -> bool) -> Vec<MediaTick> {
    let start = Instant::now();
    let mut all = Vec::new();
    loop {
        let t = page.media_tick();
        let ok = done(&t);
        all.push(t);
        if ok {
            return all;
        }
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn rect_of(page: &Page, name: &str) -> [f32; 4] {
    let n = page.doc.find_first(name).expect("element");
    page.node_rects().into_iter().find(|(i, _)| *i == n.index()).map(|(_, r)| r).expect("box")
}

#[test]
fn a_video_gets_its_size_and_pictures() {
    let mut p = page("<p>x</p><video src=test_h264_aac.mp4 controls></video>");
    // Before the file is read the video is 300 x 150.
    let r = rect_of(&p, "video");
    assert_eq!((r[2], r[3]), (300.0, 150.0));
    let mut fonts = test_fonts();
    let mut got = Vec::new();
    let start = Instant::now();
    // Each relayout asked for is done; the size is that of the picture once the file's header is read.
    while rect_of(&p, "video")[2] != 320.0 {
        assert!(start.elapsed() < Duration::from_secs(10), "size never came");
        let t = p.media_tick();
        if t.relayout {
            p.layout(&mut fonts);
            p.paint(&fonts);
        }
        got.push(t);
        std::thread::sleep(Duration::from_millis(5));
    }
    let r = rect_of(&p, "video");
    assert_eq!((r[2], r[3]), (320.0, 180.0));
    // The picture comes to the cache under the key the display list paints.
    let mut frames: Vec<_> = got.into_iter().flat_map(|t| t.frames).collect();
    // (A paused video hands out its first picture once: wait only if it has not come yet.)
    if frames.is_empty() {
        frames = wait(&p, |t| !t.frames.is_empty()).into_iter().flat_map(|t| t.frames).collect();
    }
    let (key, bitmap) = frames.first().expect("a picture");
    assert_eq!((bitmap.width(), bitmap.height()), (320, 180));
    let list = p.display.as_ref().unwrap();
    assert!(list.items.iter().any(|i| matches!(i, nexus_paint::Item::Image { key: k, .. } if k == key)));
}

#[test]
fn a_click_on_the_play_button_starts_the_video() {
    let mut p = page("<video id=v src=test_h264_aac.mp4 controls></video>");
    wait(&p, |t| t.relayout);
    let mut fonts = test_fonts();
    p.layout(&mut fonts);
    p.paint(&fonts);
    wait(&p, |_| p.media_busy() == false);
    let v = p.doc.find_first("video").unwrap();
    let r = rect_of(&p, "video");
    // The play button: left end of the bar along the bottom edge.
    assert!(p.media_click(v, r[0] + 10.0, r[1] + r[3] - 10.0));
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "play"));
    assert!(ticks.iter().flat_map(|t| t.events.iter()).any(|(_, e)| *e == "play"));
    assert!(p.media_busy());
    // A click that is not for a player is not taken.
    let mut q = page("<p id=a>x</p>");
    let a = q.doc.find_first("p").unwrap();
    assert!(!q.media_click(a, 1.0, 1.0));
    q.layout(&mut fonts);
}

#[test]
fn a_video_that_cannot_play_ends_in_an_error_event() {
    let p = page("<video src=test_vp9.webm></video>");
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "error"));
    assert!(ticks.iter().flat_map(|t| t.events.iter()).any(|(_, e)| *e == "error"));
}

#[test]
fn media_from_other_places_is_refused() {
    // Without `files` a `file:` page may not read files; and a script-less page needs no host at all.
    let base = Url::from_file_path(data_dir().join("page.html")).unwrap();
    let p = Page::load(b"<video src=test_h264_aac.mp4></video>", None, Some(&base), &NoLoader, &Device::DESKTOP);
    p.media_scan(true);
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "error"));
    assert!(ticks.iter().flat_map(|t| t.events.iter()).any(|(_, e)| *e == "error"));
}

/// The boxes of an mp4 file: (type, bytes).
fn boxes(d: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let (mut out, mut i) = (Vec::new(), 0);
    while i + 8 <= d.len() {
        let n = u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
        out.push((d[i + 4..i + 8].try_into().unwrap(), d[i..i + n].to_vec()));
        i += n;
    }
    out
}

/// Bytes as the scripts hand them over: code points 0 to 255.
fn binary(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

#[test]
fn a_media_source_plays_what_is_appended_to_it() {
    let p = page("<video id=v controls></video>");
    let v = p.doc.find_first("video").unwrap().index();
    let file = std::fs::read(data_dir().join("test_frag.mp4")).unwrap();
    let parts = boxes(&file);
    let init: Vec<u8> = parts.iter().filter(|(t, _)| t == b"ftyp" || t == b"moov").flat_map(|(_, b)| b.clone()).collect();
    let frags: Vec<&Vec<u8>> = parts.iter().filter(|(t, _)| t == b"moof" || t == b"mdat").map(|(_, b)| b).collect();
    let call = |op: &str, node: usize, arg: &str| p.media.lock().unwrap().call_host(node, op, arg);
    let id = call("mse_new", usize::MAX, "");
    call("load", v, &format!("blob:nexus-mse/{id}\t1\t0\t0\t0"));
    assert_eq!(call("mse_buf", usize::MAX, &format!("{id}\tvideo/mp4; codecs=\"avc1.42E01E, mp4a.40.2\"")), "0");
    call("mse_append", usize::MAX, &format!("{id}\t0\t{}", binary(&init)));
    call("mse_append", usize::MAX, &format!("{id}\t0\t{}{}", binary(frags[0]), binary(frags[1])));
    call("play", v, "");
    // Plays the first second, then the rest arrives (a second segment, if the file has one) and it goes on.
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "loadedmetadata"));
    assert!(!ticks.is_empty());
    call("mse_end", usize::MAX, &id);
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "ended"));
    assert!(ticks.iter().flat_map(|t| t.frames.iter()).count() > 0);
    let state = call("state", v, "");
    assert!(state.starts_with("1|1|"), "{state}");
}

/// The segments of a fragmented mp4 file: the initialisation segment, then the others (moof + mdat each).
fn segments(name: &str) -> Vec<Vec<u8>> {
    let parts = boxes(&std::fs::read(data_dir().join(name)).unwrap());
    let init: Vec<u8> = parts.iter().filter(|(t, _)| t == b"ftyp" || t == b"moov").flat_map(|(_, b)| b.clone()).collect();
    let frags: Vec<Vec<u8>> = parts.iter().filter(|(t, _)| t == b"moof" || t == b"mdat").map(|(_, b)| b.clone()).collect();
    let mut out = vec![init];
    out.extend(frags.chunks(2).map(|c| c.concat()));
    out
}

#[test]
fn separate_video_and_audio_buffers_play_together() {
    let p = page("<video id=v></video>");
    let v = p.doc.find_first("video").unwrap().index();
    let call = |op: &str, node: usize, arg: &str| p.media.lock().unwrap().call_host(node, op, arg);
    let id = call("mse_new", usize::MAX, "");
    call("load", v, &format!("blob:nexus-mse/{id}\t1\t0\t0\t0"));
    // As a page does: a buffer for each track, appended in turns.
    assert_eq!(call("mse_buf", usize::MAX, &format!("{id}\taudio/mp4; codecs=\"mp4a.40.2\"")), "0");
    assert_eq!(call("mse_buf", usize::MAX, &format!("{id}\tvideo/mp4; codecs=\"avc1.42E01E\"")), "1");
    let (a, vid) = (segments("test_frag_a.mp4"), segments("test_frag_v.mp4"));
    for k in 0..a.len().max(vid.len()) {
        if let Some(s) = a.get(k) {
            call("mse_append", usize::MAX, &format!("{id}\t0\t{}", binary(s)));
        }
        if let Some(s) = vid.get(k) {
            call("mse_append", usize::MAX, &format!("{id}\t1\t{}", binary(s)));
        }
    }
    call("mse_end", usize::MAX, &id);
    call("play", v, "");
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "ended"));
    let frames = ticks.iter().flat_map(|t| t.frames.iter()).count();
    assert!(frames >= 20, "{frames} pictures");
    let state = call("state", v, "");
    let f: Vec<&str> = state.split('|').collect();
    // ended, 320 x 180, about 2 s long.
    assert_eq!((f[1], f[7], f[8]), ("1", "320", "180"), "{state}");
    assert!((f[4].parse::<f64>().unwrap() - 2.0).abs() < 0.2, "{state}");
}

#[test]
fn segments_appended_while_playing_go_on_without_a_restart() {
    let p = page("<video id=v></video>");
    let v = p.doc.find_first("video").unwrap().index();
    let call = |op: &str, node: usize, arg: &str| p.media.lock().unwrap().call_host(node, op, arg);
    let id = call("mse_new", usize::MAX, "");
    call("load", v, &format!("blob:nexus-mse/{id}\t1\t0\t0\t0"));
    call("mse_buf", usize::MAX, &format!("{id}\tvideo/mp4; codecs=\"avc1.42E01E\""));
    let s = segments("test_frag_v.mp4");
    assert!(s.len() > 2, "the file needs several fragments");
    let append = |k: usize| call("mse_append", usize::MAX, &format!("{id}\t0\t{}", binary(&s[k])));
    append(0);
    append(1);
    call("play", v, "");
    let mut ticks = wait(&p, |t| !t.frames.is_empty());
    // The player runs dry and waits: no end, no new start.
    let until = std::time::Instant::now() + std::time::Duration::from_millis(1500);
    ticks.extend(wait(&p, |_| std::time::Instant::now() > until));
    assert!(!ticks.iter().any(|t| t.events.iter().any(|(_, e)| *e == "ended")), "ended while waiting");
    for k in 2..s.len() {
        append(k);
    }
    call("mse_end", usize::MAX, &id);
    ticks.extend(wait(&p, |t| t.events.iter().any(|(_, e)| *e == "ended")));
    let loaded = ticks.iter().flat_map(|t| t.events.iter()).filter(|(_, e)| *e == "loadedmetadata").count();
    assert_eq!(loaded, 1);
    let frames = ticks.iter().flat_map(|t| t.frames.iter()).count();
    assert!(frames >= 20, "{frames} pictures");
    let state = call("state", v, "");
    let f: Vec<&str> = state.split('|').collect();
    assert!((f[3].parse::<f64>().unwrap() - 2.0).abs() < 0.3, "{state}");
}

#[test]
fn a_seek_beyond_the_data_waits_and_buffered_says_what_is_there() {
    let p = page("<video id=v></video>");
    let v = p.doc.find_first("video").unwrap().index();
    let call = |op: &str, node: usize, arg: &str| p.media.lock().unwrap().call_host(node, op, arg);
    let id = call("mse_new", usize::MAX, "");
    call("load", v, &format!("blob:nexus-mse/{id}\t1\t0\t0\t0"));
    // The duration is set before there are buffers.
    call("mse_duration", usize::MAX, &format!("{id}\t6"));
    call("mse_buf", usize::MAX, &format!("{id}\taudio/mp4; codecs=\"mp4a.40.2\""));
    call("mse_buf", usize::MAX, &format!("{id}\tvideo/mp4; codecs=\"avc1.42E01E\""));
    let (a, vid) = (segments("test_long_a.mp4"), segments("test_long_v.mp4"));
    let append = |buf: usize, s: &Vec<u8>| call("mse_append", usize::MAX, &format!("{id}\t{buf}\t{}", binary(s)));
    append(0, &a[0]);
    append(1, &vid[0]);
    for k in 1..3 {
        append(0, &a[k]);
        append(1, &vid[k]);
    }
    let ranges = |buf: &str| call("mse_ranges", usize::MAX, &format!("{id}{buf}"));
    assert_eq!(ranges("\t1"), "0:2");
    assert!(ranges("").starts_with("0:1.9") || ranges("") == "0:2", "{}", ranges(""));
    wait(&p, |t| t.events.iter().any(|(_, e)| *e == "loadedmetadata"));
    assert_eq!(call("state", v, "").split('|').nth(4), Some("6"), "the page's duration");
    call("play", v, "");
    call("seek", v, "4.2");
    wait(&p, |t| t.events.iter().any(|(_, e)| *e == "waiting"));
    for k in 5..7 {
        append(0, &a[k]);
        append(1, &vid[k]);
    }
    call("mse_end", usize::MAX, &id);
    let ticks = wait(&p, |t| t.events.iter().any(|(_, e)| *e == "ended"));
    assert!(ticks.iter().flat_map(|t| t.events.iter()).any(|(_, e)| *e == "seeked"));
    let state = call("state", v, "");
    let time: f64 = state.split('|').nth(3).unwrap().parse().unwrap();
    assert!((time - 6.0).abs() < 0.3, "{state}");
    // Detached from its element the data goes.
    call("mse_reset", usize::MAX, &id);
    assert_eq!(ranges("\t1"), "");
}

/// The pictures of the one video that plays can be taken by another thread; the page then gives the events only.
#[test]
fn the_pictures_of_a_playing_video_go_to_who_views_it() {
    let page = page("<video src=test_h264_aac.mp4 muted autoplay></video>");
    assert!(page.media_moving().is_none(), "nothing was shown yet");
    let mut key = None;
    wait(&page, |t| {
        key = t.frames.first().map(|(k, _)| k.clone()).or(key.take());
        page.media_moving().is_some()
    });
    let key = key.unwrap();
    assert_eq!(page.media_moving(), Some(key.clone()));
    let viewer = page.media_view(&key).unwrap();
    let mut taken = 0;
    let all = wait(&page, |t| {
        if let NextPicture::Picture { time, wait, .. } = viewer.next() && wait.is_zero() {
            taken += usize::from(viewer.take(time).is_some());
        }
        t.events.iter().any(|e| e.1 == "ended")
    });
    assert!(all.iter().all(|t| t.frames.is_empty()) && taken > 20, "{taken}");
    assert!(page.media_moving().is_none(), "at its end");
    // Several at once are painted with the page.
    let two = self::page("<video src=test_h264_aac.mp4 muted autoplay></video><video src=test_vp8_vorbis.webm muted autoplay></video>");
    let mut keys = std::collections::HashSet::new();
    wait(&two, |t| {
        keys.extend(t.frames.iter().map(|(k, _)| k.clone()));
        keys.len() == 2
    });
    assert!(two.media_moving().is_none());
}
