//! `<video>` and `<audio>` in the scripts: what the elements ask of the host (`__media`) and what they answer.

use std::sync::{Arc, Mutex};

use nexus_dom::parse_html;
use nexus_js::{set_media_host, MediaHost, VmScripting};

/// A host that records the calls and answers `state` with a fixed string.
struct Fake {
    log: Arc<Mutex<Vec<String>>>,
    state: String,
}

impl MediaHost for Fake {
    fn call(&mut self, node: usize, op: &str, arg: &str) -> String {
        self.log.lock().unwrap().push(format!("{op}({arg})"));
        match op {
            "can" => if arg.contains("mp4") { "probably".into() } else { String::new() },
            "state" => if node == usize::MAX { String::new() } else { self.state.clone() },
            _ => String::new(),
        }
    }
}

fn run(html: &str, script: &str, state: &str) -> (Vec<String>, Vec<String>) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let host: Arc<Mutex<dyn MediaHost>> = Arc::new(Mutex::new(Fake { log: log.clone(), state: state.to_owned() }));
    set_media_host(Some(host));
    let mut doc = parse_html(html);
    let mut js = VmScripting::new();
    js.set_location("https://example.com/dir/page.html");
    if let Err(e) = js.run(&mut doc, script) {
        panic!("{e}");
    }
    js.finish_loading(&mut doc);
    set_media_host(None);
    let calls = log.lock().unwrap().clone();
    (js.take_console(), calls)
}

#[test]
fn without_a_source_the_element_is_idle() {
    let (out, _) = run(
        "<video id=v></video>",
        "var v = document.getElementById('v'); console.log(v.paused, v.ended, v.currentTime, v.duration, v.readyState, v.networkState, v.videoWidth, v.volume, v.muted, v.error);",
        "",
    );
    assert_eq!(out, vec!["true false 0 NaN 0 0 0 1 false null"]);
}

#[test]
fn can_play_type_asks_the_host() {
    let (out, _) = run(
        "<video id=v></video>",
        "var v = document.getElementById('v'); console.log(JSON.stringify([v.canPlayType('video/mp4'), v.canPlayType('video/x-matroska'), MediaSource.isTypeSupported('video/mp4')]));",
        "",
    );
    assert_eq!(out, vec![r#"["probably","",true]"#]);
}

#[test]
fn state_comes_from_the_host() {
    // paused|ended|seeking|time|duration|ready|network|vw|vh|volume|muted|loop|rate|errCode|errMsg
    let (out, calls) = run(
        "<video id=v src='clip.mp4' controls></video>",
        "var v = document.getElementById('v'); console.log(v.paused, v.currentTime, v.duration, v.readyState, v.videoWidth, v.videoHeight, v.volume, v.muted, v.currentSrc);",
        "0|0|0|1.5|10|4|1|320|180|0.5|1|0|1|0|",
    );
    assert_eq!(out, vec!["false 1.5 10 4 320 180 0.5 true https://example.com/dir/clip.mp4"]);
    assert!(calls.iter().any(|c| c.starts_with("load(https://example.com/dir/clip.mp4\t")), "{calls:?}");
}

#[test]
fn methods_and_setters_reach_the_host() {
    let (out, calls) = run(
        "<video id=v src='clip.mp4'></video>",
        "var v = document.getElementById('v'); v.play().then(function () { console.log('played'); }); v.pause(); v.currentTime = 3; v.volume = 0.25; v.muted = true; v.loop = true; v.playbackRate = 2; try { v.volume = 2; } catch (e) { console.log(e.name); }",
        "1|0|0|0|10|4|1|320|180|1|0|0|1|0|",
    );
    assert!(out.contains(&"IndexSizeError".to_string()), "{out:?}");
    assert!(out.contains(&"played".to_string()), "{out:?}");
    for want in ["play()", "pause()", "seek(3)", "volume(0.25)", "muted(1)", "loop(1)", "rate(2)"] {
        assert!(calls.iter().any(|c| c == want), "{want} missing in {calls:?}");
    }
}

#[test]
fn an_error_shows_as_media_error() {
    let (out, _) = run(
        "<video id=v src='clip.mp4'></video>",
        "var v = document.getElementById('v'); var e = v.error; console.log(e.code, e.message, v.networkState);",
        "1|0|0|0|NaN|0|3|0|0|1|0|0|1|4|codec not supported",
    );
    assert_eq!(out, vec!["4 codec not supported 3"]);
}

#[test]
fn new_audio_loads_its_source() {
    let (_, calls) = run("<p></p>", "var a = new Audio('s.mp3'); a.play();", "1|0|0|0|NaN|0|2|0|0|1|0|0|1|0|");
    assert!(calls.iter().any(|c| c.starts_with("load(https://example.com/dir/s.mp3\t")), "{calls:?}");
    assert!(calls.iter().any(|c| c == "play()"), "{calls:?}");
}

#[test]
fn without_a_host_nothing_breaks() {
    set_media_host(None);
    let mut doc = parse_html("<video id=v src='a.mp4'></video>");
    let mut js = VmScripting::new();
    js.run(&mut doc, "var v = document.getElementById('v'); v.play(); v.pause(); console.log(v.paused, v.canPlayType('video/mp4') === '');").unwrap();
    assert_eq!(js.take_console(), vec!["true true"]);
}
