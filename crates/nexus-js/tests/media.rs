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
            "mse_new" => "7".into(),
            "mse_buf" => "0".into(),
            "mse_ranges" => "0:2,4:5.5".into(),
            _ => String::new(),
        }
    }

    // V8 hands the bytes over here; the Nexus VM sends them in the argument of `call`. Both are logged alike.
    fn append(&mut self, arg: &str, bytes: Vec<u8>) {
        let data: String = bytes.iter().map(|&b| b as char).collect();
        self.log.lock().unwrap().push(format!("mse_append({arg}\t{data})"));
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
    // The `MediaSource` events come in timers.
    for _ in 0..20 {
        std::thread::sleep(std::time::Duration::from_millis(2));
        js.run_due_timers(&mut doc);
    }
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

#[test]
fn a_media_source_reports_ranges_and_hands_on_abort_remove_and_offset() {
    let (out, calls) = run(
        "<video id=v></video>",
        "var v = document.getElementById('v'), ms = new MediaSource(), log = [];
         ms.addEventListener('sourceopen', function () {
           var sb = ms.addSourceBuffer('video/mp4');
           var r = sb.buffered; log.push(r.length, r.start(1), r.end(1), v.buffered.length);
           sb.timestampOffset = 10;
           sb.appendBuffer(new Uint8Array([1, 2]));
           try { sb.appendBuffer(new Uint8Array([3])); } catch (e) { log.push(e.name); }
           sb.abort();
           log.push(sb.updating);
           sb.addEventListener('updateend', function () { console.log(log.join(' ') + ' ' + sb.updating); });
           sb.remove(1, Infinity);
           ms.endOfStream();
           log.push(ms.readyState);
           sb.addEventListener('update', function () {});
         });
         v.src = URL.createObjectURL(ms);",
        "0|0|0|0|10|4|1|0|0|1|0|0|1|0|",
    );
    assert!(out.iter().any(|l| l.starts_with("2 4 5.5 2 InvalidStateError false ended")), "{out:?}");
    for want in ["mse_offset(7\t0\t10)", "mse_abort(7\t0)", "mse_remove(7\t0\t1\tInfinity)", "mse_end(7)"] {
        assert!(calls.iter().any(|c| c == want), "{want} missing in {calls:?}");
    }
}

#[test]
fn appending_after_end_of_stream_opens_the_media_source_again() {
    let (out, calls) = run(
        "<video id=v></video>",
        "var v = document.getElementById('v'), ms = new MediaSource(), opened = 0, sb;
         ms.addEventListener('sourceopen', function () {
           opened++;
           if (opened > 1) { console.log('open again', ms.readyState); return; }
           sb = ms.addSourceBuffer('video/mp4');
           ms.endOfStream();
           sb.appendBuffer(new Uint8Array([1]));
         });
         v.src = URL.createObjectURL(ms);",
        "0|0|0|0|10|4|1|0|0|1|0|0|1|0|",
    );
    assert!(out.contains(&"open again open".to_string()), "{out:?}");
    assert!(calls.iter().any(|c| c == "mse_reopen(7)"), "{calls:?}");
}

#[test]
fn a_new_source_closes_the_old_media_source_but_load_keeps_it() {
    let (out, calls) = run(
        "<video id=v></video>",
        "var v = document.getElementById('v'), ms = new MediaSource(), sb, opens = 0;
         ms.addEventListener('sourceopen', function () { opens++; sb = ms.addSourceBuffer('video/mp4'); });
         ms.addEventListener('sourceclose', function () {
           console.log('closed', ms.readyState, ms.sourceBuffers.length, opens);
           try { sb.appendBuffer(new Uint8Array([1])); } catch (e) { console.log(e.name); }
         });
         v.src = URL.createObjectURL(ms);
         v.load();
         setTimeout(function () { v.src = 'other.mp4'; }, 5);",
        "0|0|0|0|10|4|1|0|0|1|0|0|1|0|",
    );
    assert_eq!(out, vec!["closed closed 0 1", "InvalidStateError"], "{calls:?}");
    assert_eq!(calls.iter().filter(|c| c.as_str() == "mse_reset(7)").count(), 1, "{calls:?}");
}

#[test]
fn append_buffer_hands_on_exactly_the_bytes_of_the_view() {
    let (_, calls) = run(
        "<video id=v></video>",
        "var ms = new MediaSource(), v = document.getElementById('v'); v.src = URL.createObjectURL(ms);
         ms.addEventListener('sourceopen', function () {
           var sb = ms.addSourceBuffer('video/mp4; codecs=\"avc1.64001f\"');
           var all = new Uint8Array([65, 66, 200, 0, 255]);
           sb.appendBuffer(all);
           sb.addEventListener('updateend', function once() {
             sb.removeEventListener('updateend', once);
             sb.appendBuffer(all.subarray(1, 4));
           });
         });",
        "",
    );
    let appends: Vec<&str> = calls.iter().filter(|c| c.starts_with("mse_append")).map(String::as_str).collect();
    assert_eq!(appends, ["mse_append(7\t0\tAB\u{c8}\0\u{ff})", "mse_append(7\t0\tB\u{c8}\0)"]);
}

#[test]
fn a_video_the_document_started_can_be_paused() {
    // With `autoplay` it plays before a script has touched it: the script then takes that player over.
    let (_, calls) = run("<video id=v src=a.mp4 muted autoplay></video>", "document.getElementById('v').pause();", "");
    assert_eq!(calls.last().map(String::as_str), Some("pause()"), "{calls:?}");
    // Without a source there is nothing to pause, and nothing is loaded.
    let (_, calls) = run("<video id=v></video>", "document.getElementById('v').pause();", "");
    assert!(calls.is_empty(), "{calls:?}");
}
