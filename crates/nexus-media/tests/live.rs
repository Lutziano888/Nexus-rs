//! A growing stream (`SourceBuffer`): what a page does while it plays — seeking into data that comes later, appending
//! out of order, `abort()` in the middle of a segment, another quality, more data after `endOfStream`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_media::{AudioMode, Demux, Frame, Live, Player};

/// The initialisation segment of a fragmented mp4 file, then each segment (`moof` + `mdat`).
fn segments(name: &str) -> Vec<Vec<u8>> {
    let d = std::fs::read(format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let (mut init, mut frags, mut i) = (Vec::new(), Vec::<Vec<u8>>::new(), 0);
    while i + 8 <= d.len() {
        let n = u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize;
        let b = &d[i..i + n];
        match &d[i + 4..i + 8] {
            b"ftyp" | b"moov" => init.extend_from_slice(b),
            b"moof" => frags.push(b.to_vec()),
            b"mdat" => frags.last_mut().unwrap().extend_from_slice(b),
            _ => {}
        }
        i += n;
    }
    frags.insert(0, init);
    frags
}

fn push(live: &Live, bytes: &[u8]) {
    live.push(bytes.iter().copied());
}

fn player(live: &Arc<Live>) -> Player {
    let l = live.clone();
    Player::start_with(Box::new(move || Demux::open_live(l)), AudioMode::Silent, 1.0, false, false)
}

#[derive(Default)]
struct Seen {
    events: Vec<&'static str>,
    frames: Vec<(f64, Frame)>,
}

/// Polls until `until` holds; panics after `secs`.
fn drive(p: &Player, seen: &mut Seen, secs: f64, mut until: impl FnMut(&Seen) -> bool) {
    let end = Instant::now() + Duration::from_secs_f64(secs);
    loop {
        let poll = p.poll();
        seen.events.extend(poll.events);
        if let Some(f) = poll.frame {
            seen.frames.push((poll.frame_time, f));
        }
        if until(seen) {
            return;
        }
        assert!(Instant::now() < end, "timed out; events {:?}, {} pictures up to {:?}, state {:?}", seen.events, seen.frames.len(), seen.frames.last().map(|f| f.0), p.snapshot());
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn has(s: &Seen, e: &str) -> bool {
    s.events.contains(&e)
}

fn count(s: &Seen, e: &str) -> usize {
    s.events.iter().filter(|x| **x == e).count()
}

#[test]
fn a_half_segment_dropped_by_abort_does_not_stop_the_stream() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    push(&live, &s[0]);
    push(&live, &s[1]);
    // Half a segment, then `abort()`, then the segment again (what a page does after a seek).
    push(&live, &s[2][..s[2].len() / 2]);
    live.abort();
    push(&live, &s[2]);
    live.end();
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    assert!((p.snapshot().current_time - 2.0).abs() < 0.2, "{:?}", p.snapshot());
    assert!(seen.frames.len() >= 45, "{} pictures", seen.frames.len());
}

#[test]
fn a_seek_into_data_that_comes_later_waits_and_goes_on_there() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    live.set_duration(6.0);
    push(&live, &s[0]);
    push(&live, &s[1]);
    push(&live, &s[2]);
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    p.seek(4.2);
    drive(&p, &mut seen, 10.0, |e| has(e, "waiting"));
    let snap = p.snapshot();
    assert!(snap.seeking && snap.ready_state < 3, "{snap:?}");
    push(&live, &s[5]);
    push(&live, &s[6]);
    live.end();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    assert!(has(&seen, "seeked"));
    let late: Vec<f64> = seen.frames.iter().map(|f| f.0).filter(|t| *t > 2.5).collect();
    assert!(late.first().is_some_and(|t| (4.1..4.4).contains(t)), "{late:?}");
    assert!((p.snapshot().current_time - 6.0).abs() < 0.2, "{:?}", p.snapshot());
}

#[test]
fn data_appended_out_of_order_is_played_in_time_order_and_waits_at_a_gap() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    live.set_duration(6.0);
    // The end first (after a seek there), then the start.
    push(&live, &s[0]);
    push(&live, &s[5]);
    push(&live, &s[6]);
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.seek(0.5);
    push(&live, &s[1]);
    push(&live, &s[2]);
    p.play();
    // Plays 0.5 to 2 s, then there is a hole up to 4 s.
    drive(&p, &mut seen, 10.0, |e| has(e, "waiting"));
    let at = p.snapshot().current_time;
    assert!((1.8..2.1).contains(&at), "stopped at {at}");
    seen.frames.clear();
    push(&live, &s[3]);
    push(&live, &s[4]);
    live.end();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    let times: Vec<f64> = seen.frames.iter().map(|f| f.0).collect();
    assert!(times.windows(2).all(|w| w[1] > w[0]), "{times:?}");
    assert!(times.iter().any(|t| (3.0..4.0).contains(t)) && times.iter().any(|t| (5.0..6.0).contains(t)), "{times:?}");
}

#[test]
fn another_quality_in_the_middle_keeps_every_picture_and_reports_the_size() {
    let (big, small) = (segments("test_long_v.mp4"), segments("test_long_small_v.mp4"));
    let live = Arc::new(Live::default());
    push(&live, &big[0]);
    push(&live, &big[1]);
    push(&live, &big[2]);
    push(&live, &small[0]);
    push(&live, &small[3]);
    live.end();
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    assert!(has(&seen, "resize"), "{:?}", seen.events);
    let snap = p.snapshot();
    assert_eq!((snap.info.width, snap.info.height), (160, 90));
    // 75 pictures; none of the last ones of the first quality gets lost in the decoder.
    let times: Vec<f64> = seen.frames.iter().map(|f| f.0).collect();
    let around = times.iter().filter(|t| (1.75..2.0).contains(*t)).count();
    assert!(around >= 5, "{around} pictures just before the change: {times:?}");
}

#[test]
fn a_repeated_segment_is_not_played_twice() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    push(&live, &s[0]);
    push(&live, &s[1]);
    push(&live, &s[2]);
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    drive(&p, &mut seen, 10.0, |e| e.frames.last().is_some_and(|f| f.0 > 0.5));
    // The first two again (a page may re-append after a quality switch), then the next.
    push(&live, &s[1]);
    push(&live, &s[2]);
    push(&live, &s[3]);
    live.end();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    let times: Vec<f64> = seen.frames.iter().map(|f| f.0).collect();
    assert!(times.windows(2).all(|w| w[1] > w[0]), "{times:?}");
    assert!((p.snapshot().current_time - 3.0).abs() < 0.2, "{:?}", p.snapshot());
}

#[test]
fn more_data_after_end_of_stream_is_played() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    push(&live, &s[0]);
    push(&live, &s[1]);
    live.end();
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    // The page appends again before the video ran to the end (the `MediaSource` opens again).
    std::thread::sleep(Duration::from_millis(100));
    live.reopen();
    push(&live, &s[2]);
    live.end();
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    assert!((p.snapshot().current_time - 2.0).abs() < 0.2, "{:?}", p.snapshot());
    assert_eq!(count(&seen, "ended"), 1);
}

#[test]
fn running_out_of_data_says_waiting_and_playing_again() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    push(&live, &s[0]);
    push(&live, &s[1]);
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "waiting"));
    assert!(p.snapshot().ready_state < 3);
    assert!(p.busy(), "waiting data still keeps the window ticking");
    seen.events.clear();
    push(&live, &s[2]);
    drive(&p, &mut seen, 10.0, |e| has(e, "playing"));
    assert_eq!(p.snapshot().ready_state, 4);
    assert!(!has(&seen, "ended") && !has(&seen, "loadedmetadata"));
}

#[test]
fn dropping_the_player_while_it_waits_for_data_ends_its_thread() {
    let live = Arc::new(Live::default());
    let p = player(&live);
    std::thread::sleep(Duration::from_millis(20));
    live.close();
    drop(p);
    // The open call returns at once; nothing to assert beyond not hanging.
}

#[test]
fn a_pair_goes_on_after_end_of_stream_too() {
    let (v, a) = (segments("test_long_v.mp4"), segments("test_long_a.mp4"));
    let (video, audio) = (Arc::new(Live::default()), Arc::new(Live::default()));
    for (l, s) in [(&video, &v), (&audio, &a)] {
        push(l, &s[0]);
        push(l, &s[1]);
        l.end();
    }
    let (vl, al) = (video.clone(), audio.clone());
    let p = Player::start_with(Box::new(move || Demux::join(Demux::open_live(vl)?, Demux::open_live(al)?)), AudioMode::Silent, 1.0, false, false);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    std::thread::sleep(Duration::from_millis(100));
    for (l, s) in [(&video, &v), (&audio, &a)] {
        l.reopen();
        push(l, &s[2]);
        l.end();
    }
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    assert!((p.snapshot().current_time - 2.0).abs() < 0.2, "{:?}", p.snapshot());
    assert!(seen.frames.len() >= 45, "{} pictures", seen.frames.len());
}

#[test]
fn data_appended_and_ended_again_at_once_after_the_end_is_read() {
    let s = segments("test_long_v.mp4");
    let live = Arc::new(Live::default());
    push(&live, &s[0]);
    push(&live, &s[1]);
    live.end();
    let p = player(&live);
    let mut seen = Seen::default();
    drive(&p, &mut seen, 10.0, |e| has(e, "canplay"));
    p.play();
    drive(&p, &mut seen, 10.0, |e| has(e, "ended"));
    // Open and ended again before the player looks: it must notice all the same.
    live.reopen();
    push(&live, &s[2]);
    live.end();
    drive(&p, &mut Seen::default(), 5.0, |_| (p.snapshot().info.duration - 2.0).abs() < 0.2);
}
