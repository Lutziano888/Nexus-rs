//! The player on small generated files (`tests/data`): picture, clock, events, seeking, refusals.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nexus_media::{AudioMode, Frame, Next, Player};

fn open(name: &str) -> Player {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    let ext = name.rsplit('.').next().map(str::to_owned);
    let fetch = Box::new(move || std::fs::read(&path).map(|b| (Arc::<[u8]>::from(b), None)).map_err(|e| e.to_string()));
    Player::start(fetch, ext, AudioMode::Silent, 1.0, false, false)
}

/// Polls until `until` says stop or `secs` pass; returns the events (in order), the pictures and their times.
fn drive(p: &Player, secs: f64, mut until: impl FnMut(&[&'static str]) -> bool) -> (Vec<&'static str>, Vec<(f64, Frame)>) {
    let (mut events, mut frames) = (Vec::new(), Vec::new());
    let end = Instant::now() + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        let poll = p.poll();
        events.extend(poll.events);
        if let Some(f) = poll.frame {
            frames.push((poll.frame_time, f));
        }
        if until(&events) {
            break;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    (events, frames)
}

fn position(events: &[&str], name: &str) -> usize {
    events.iter().position(|e| *e == name).unwrap_or_else(|| panic!("no {name} in {events:?}"))
}

fn plays_through(name: &str, has_audio: bool) {
    let p = open(name);
    let (events, _) = drive(&p, 5.0, |e| e.contains(&"canplay"));
    let s = p.snapshot();
    assert_eq!(s.error, None, "{events:?}");
    assert_eq!((s.info.width, s.info.height), (320, 180));
    assert!((s.info.duration - 2.0).abs() < 0.15, "duration {}", s.info.duration);
    assert_eq!(s.info.has_audio, has_audio);
    assert!(s.paused && !s.ended && s.ready_state == 4);
    assert!(position(&events, "loadedmetadata") < position(&events, "canplay"));
    p.play();
    let (more, frames) = drive(&p, 8.0, |e| e.contains(&"ended"));
    let s = p.snapshot();
    assert!(s.ended && s.paused, "{more:?}");
    assert!((s.current_time - s.info.duration).abs() < 0.1, "time {}", s.current_time);
    for name in ["play", "playing", "timeupdate", "pause", "ended"] {
        assert!(more.contains(&name), "no {name} in {more:?}");
    }
    assert!(position(&more, "play") < position(&more, "ended"));
    // 25 pictures per second for 2 s; the clock may skip a few, and the first one came before `play`.
    assert!(frames.len() >= 35, "{} pictures", frames.len());
    // Times grow; pictures are not all the same.
    assert!(frames.windows(2).all(|w| w[1].0 > w[0].0));
    assert_ne!(frames[0].1.rgba, frames[frames.len() / 2].1.rgba);
    // A test picture is colourful.
    let f = &frames[frames.len() / 2].1;
    assert_eq!((f.width, f.height), (320, 180));
    let colours: std::collections::HashSet<[u8; 3]> = f.rgba.chunks(4 * 7).map(|p| [p[0] / 64, p[1] / 64, p[2] / 64]).collect();
    assert!(colours.len() > 6, "{} colours", colours.len());
}

#[test]
fn h264_aac_in_mp4_plays_to_the_end() {
    plays_through("test_h264_aac.mp4", true);
}

#[test]
fn vp8_vorbis_in_webm_plays_to_the_end() {
    plays_through("test_vp8_vorbis.webm", true);
}

#[test]
fn seeking_shows_the_picture_of_that_time() {
    for name in ["test_h264_aac.mp4", "test_vp8_vorbis.webm"] {
        let p = open(name);
        drive(&p, 5.0, |e| e.contains(&"canplay"));
        p.seek(1.2);
        let (events, frames) = drive(&p, 5.0, |e| e.contains(&"seeked"));
        assert!(events.contains(&"seeking") || p.snapshot().seeking || events.contains(&"seeked"), "{name}: {events:?}");
        assert!(events.contains(&"seeked"), "{name}: {events:?}");
        let s = p.snapshot();
        assert!(!s.seeking && (s.current_time - 1.2).abs() < 1e-6, "{name}: {s:?}");
        // The picture shown is the last one at or before 1.2 s: within one frame (40 ms) of it.
        let (t, _) = frames.last().unwrap_or_else(|| panic!("{name}: no picture after the seek"));
        assert!(*t <= 1.2 + 0.001 && *t > 1.2 - 0.081, "{name}: picture of {t}");
        // And playing goes on from there to the end.
        p.play();
        let (events, frames) = drive(&p, 6.0, |e| e.contains(&"ended"));
        assert!(events.contains(&"ended"), "{name}: {events:?}");
        assert!(frames.first().is_some_and(|f| f.0 >= 1.1), "{name}: first picture after seek {:?}", frames.first().map(|f| f.0));
        // Seeking back after the end plays again from there.
        p.seek(0.0);
        drive(&p, 5.0, |e| e.contains(&"seeked"));
        assert!(p.snapshot().current_time < 0.05 && !p.snapshot().ended, "{name}");
    }
}

#[test]
fn play_after_the_end_starts_again_and_loop_keeps_going() {
    let p = open("test_h264_aac.mp4");
    p.play();
    drive(&p, 8.0, |e| e.contains(&"ended"));
    assert!(p.snapshot().ended);
    p.play();
    let (events, _) = drive(&p, 3.0, |e| e.contains(&"play"));
    assert!(events.contains(&"play"));
    assert!(!p.snapshot().ended);
    let (_, frames) = drive(&p, 1.0, |_| false);
    assert!(!frames.is_empty());
    p.set_loop(true);
    let (events, _) = drive(&p, 6.0, |e| e.contains(&"ended"));
    assert!(!events.contains(&"ended"), "{events:?}");
    assert!(!p.snapshot().paused);
}

#[test]
fn volume_muted_and_pause_report_and_fire() {
    let p = open("test_h264_aac.mp4");
    drive(&p, 5.0, |e| e.contains(&"canplay"));
    p.set_volume(0.25);
    p.set_muted(true);
    p.play();
    std::thread::sleep(Duration::from_millis(300));
    p.pause();
    let (events, _) = drive(&p, 0.1, |_| false);
    let s = p.snapshot();
    assert!(s.paused && s.muted && (s.volume - 0.25).abs() < 1e-9);
    let t = s.current_time;
    assert!(t > 0.1 && t < 1.0, "time {t}");
    for name in ["volumechange", "play", "pause"] {
        assert!(events.contains(&name), "no {name} in {events:?}");
    }
    // Paused: the time stands still.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(p.snapshot().current_time, t);
}

#[test]
fn unsupported_and_broken_files_report_an_error() {
    // VP9 is not decoded: the file has no track we can play.
    let p = open("test_vp9.webm");
    let (events, _) = drive(&p, 5.0, |e| e.contains(&"error"));
    assert!(events.contains(&"error"), "{events:?}");
    let s = p.snapshot();
    assert_eq!(s.error.as_ref().map(|e| e.0), Some(4), "{s:?}");
    assert_eq!(s.network_state, 3);
    // Not media at all.
    let p = Player::start(Box::new(|| Ok((Arc::<[u8]>::from(&b"hello, this is not a video"[..]), None))), Some("mp4".into()), AudioMode::Silent, 1.0, false, false);
    let (events, _) = drive(&p, 5.0, |e| e.contains(&"error"));
    assert!(events.contains(&"error"));
    // A fetch that fails is a network error.
    let p = Player::start(Box::new(|| Err("404".into())), None, AudioMode::Silent, 1.0, false, false);
    drive(&p, 5.0, |e| e.contains(&"error"));
    assert_eq!(p.snapshot().error.map(|e| e.0), Some(2));
}

#[test]
fn the_clock_follows_the_audio_device_when_there_is_one() {
    // With a device the clock is what it has played; without one (this machine may have none) the system clock.
    // Either way one second of playing moves the time by about a second.
    let path = format!("{}/tests/data/test_h264_aac.mp4", env!("CARGO_MANIFEST_DIR"));
    let fetch = Box::new(move || std::fs::read(&path).map(|b| (Arc::<[u8]>::from(b), None)).map_err(|e| e.to_string()));
    let p = Player::start(fetch, Some("mp4".into()), AudioMode::Device, 0.0, true, false);
    drive(&p, 5.0, |e| e.contains(&"canplay"));
    p.play();
    let start = Instant::now();
    drive(&p, 0.2, |_| false);
    let t0 = p.snapshot().current_time;
    std::thread::sleep(Duration::from_millis(800));
    let t1 = p.snapshot().current_time;
    let wall = start.elapsed().as_secs_f64();
    assert!(t1 > t0 + 0.5 && t1 < wall + 0.2, "t0 {t0} t1 {t1} wall {wall}");
}

#[test]
fn fragmented_mp4_plays_to_the_end() {
    plays_through("test_frag.mp4", true);
}

/// Another thread takes the pictures while nobody polls for a while (scripts keep the window's thread busy): every one
/// of them comes, on time, and the events are still there afterwards.
#[test]
fn a_viewer_gets_the_pictures_while_nobody_polls() {
    let p = open("test_h264_aac.mp4");
    drive(&p, 5.0, |e| e.contains(&"canplay"));
    assert!(!p.shows_pictures(), "paused");
    let viewer = p.view();
    assert!(matches!(viewer.next(), Next::Rest));
    p.play();
    assert!(p.shows_pictures());
    let thread = std::thread::spawn(move || {
        let (mut times, mut late) = (Vec::new(), 0.0f64);
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end {
            match viewer.next() {
                Next::Gone => break,
                Next::Picture { time, wait, .. } if wait.is_zero() => {
                    let due = viewer.take(time).expect("it was due");
                    assert_eq!(due.time, time);
                    assert!(viewer.take(time).is_none(), "it is taken");
                    late = late.max(due.late);
                    times.push(due.time);
                }
                Next::Picture { wait, .. } => std::thread::sleep(wait),
                _ => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        (times, late)
    });
    std::thread::sleep(Duration::from_millis(1200));
    // The events since then, but none of the pictures.
    let (events, frames) = drive(&p, 5.0, |e| e.contains(&"ended"));
    assert!(frames.is_empty(), "{} pictures went to the wrong place", frames.len());
    for name in ["playing", "timeupdate", "ended"] {
        assert!(events.contains(&name), "no {name} in {events:?}");
    }
    let other = p.view();
    assert!(!other.gone());
    drop(p);
    assert!(other.gone(), "the element plays something else");
    let (times, late) = thread.join().unwrap();
    assert!(times.len() >= 45 && times.windows(2).all(|w| w[1] > w[0]), "{times:?}");
    assert!(late < 0.1, "late by {late}");
}

/// Without a viewer the pictures come from `poll` again.
#[test]
fn pictures_come_back_when_nobody_views() {
    let p = open("test_h264_aac.mp4");
    drive(&p, 5.0, |e| e.contains(&"canplay"));
    let viewer = p.view();
    p.play();
    assert!(drive(&p, 0.3, |_| false).1.is_empty());
    viewer.leave();
    assert!(drive(&p, 0.3, |_| false).1.len() > 2);
}
