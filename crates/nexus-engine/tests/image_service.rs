use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use nexus_engine::*;
use nexus_net::{Reply, TestServer};

/// Longest wait for one event.
const WAIT: Duration = Duration::from_secs(5);

fn png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn reply(status: u16, body: &[u8]) -> Reply {
    Reply::Normal { status, headers: vec![("content-type".into(), "image/png".into())], body: body.to_vec() }
}

fn service() -> (ImageService, Receiver<ImageEvent>) {
    let (tx, rx) = channel();
    (ImageService::new(Box::new(move |e| { let _ = tx.send(e); })), rx)
}

fn req(url: Url) -> ImageRequest {
    let key: Arc<str> = Arc::from(url.as_str());
    ImageRequest { url, key }
}

fn next(rx: &Receiver<ImageEvent>) -> ImageEvent {
    rx.recv_timeout(WAIT).expect("an image event within 5 s")
}

/// The next event, which must be `Probed`: generation, key and probe.
fn probed(rx: &Receiver<ImageEvent>) -> (u64, String, Probe) {
    match next(rx) {
        ImageEvent::Probed { generation, key, probe } => (generation, key.to_string(), probe),
        e => panic!("expected Probed, got {e:?}"),
    }
}

/// The next event, which must be `Decoded`: generation, key and bitmap size.
fn decoded(rx: &Receiver<ImageEvent>) -> (u64, String, u32, u32) {
    match next(rx) {
        ImageEvent::Decoded { generation, key, bitmap } => {
            (generation, key.to_string(), bitmap.width(), bitmap.height())
        }
        e => panic!("expected Decoded, got {e:?}"),
    }
}

/// A server for `body` at every path that counts its requests.
fn counting(status: u16, body: Vec<u8>) -> (TestServer, Arc<AtomicUsize>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let count = hits.clone();
    let server = TestServer::start(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        reply(status, &body)
    });
    (server, hits)
}

fn net() -> ImageSource {
    ImageSource { client: Some(Client::new()), ..ImageSource::default() }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("nexus-engine-images-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn base64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn percent(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("%{b:02X}")).collect()
}

#[test]
fn probes_then_decodes() {
    let (server, hits) = counting(200, png(30, 20));
    let (svc, rx) = service();
    svc.start_page(1, net());
    let url = server.url("/a.png");
    svc.request(1, vec![req(url.clone())]);
    assert_eq!(probed(&rx), (1, url.to_string(), Probe::Ready { width: 30, height: 20 }));
    svc.decode(1, Arc::from(url.as_str()), 15, 10);
    assert_eq!(decoded(&rx), (1, url.to_string(), 15, 10));
    // The bytes came from the packed cache: one fetch only.
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[test]
fn non_2xx_is_broken() {
    let (server, _) = counting(404, png(4, 4));
    let (svc, rx) = service();
    svc.start_page(3, net());
    svc.request(3, vec![req(server.url("/missing.png"))]);
    assert_eq!(probed(&rx).2, Probe::Broken);
}

#[test]
fn data_urls_need_no_source() {
    let bytes = png(3, 2);
    let b64 = Url::parse(&format!("data:image/png;base64,{}", base64(&bytes))).unwrap();
    let pct = Url::parse(&format!("data:image/png,{}", percent(&bytes))).unwrap();
    let text = Url::parse(&format!("data:text/plain;base64,{}", base64(&bytes))).unwrap();
    assert_eq!(data_url(b64.as_str()), Some(bytes.clone()));
    assert_eq!(data_url(pct.as_str()), Some(bytes.clone()));
    assert_eq!(data_url(&format!("DATA:Image/WebP;charset=x;BASE64,{}", base64(b"RIFF"))), Some(b"RIFF".to_vec()));
    assert_eq!(data_url(&format!("data:image/gif;base64,{}", base64(b"GIF89a"))), Some(b"GIF89a".to_vec()));
    assert_eq!(data_url(text.as_str()), None);
    assert_eq!(data_url("data:image/svg+xml,<svg/>"), Some(b"<svg/>".to_vec()));
    assert_eq!(data_url("data:text/html,<svg/>"), None);
    assert_eq!(data_url("data:image/png;base64,@@@@"), None);
    assert_eq!(data_url("data:image/png"), None);
    assert_eq!(data_url("https://h/a.png"), None);

    let (svc, rx) = service();
    svc.start_page(1, ImageSource::default());
    svc.request(1, vec![req(b64.clone())]);
    assert_eq!(probed(&rx), (1, b64.to_string(), Probe::Ready { width: 3, height: 2 }));
    svc.request(1, vec![req(pct.clone())]);
    assert_eq!(probed(&rx), (1, pct.to_string(), Probe::Ready { width: 3, height: 2 }));
    svc.request(1, vec![req(text)]);
    assert_eq!(probed(&rx).2, Probe::Broken);
    // Without a source anything else is broken.
    svc.request(1, vec![req(Url::parse("https://h/a.png").unwrap())]);
    assert_eq!(probed(&rx).2, Probe::Broken);
}

#[test]
fn file_urls_only_with_files() {
    let dir = temp_dir("files");
    let path = dir.join("a.png");
    std::fs::write(&path, png(5, 6)).unwrap();
    let url = Url::from_file_path(&path).unwrap();
    let (svc, rx) = service();
    svc.start_page(1, net());
    svc.request(1, vec![req(url.clone())]);
    assert_eq!(probed(&rx), (1, url.to_string(), Probe::Broken));
    svc.start_page(2, ImageSource { files: true, ..ImageSource::default() });
    svc.request(2, vec![req(url.clone())]);
    assert_eq!(probed(&rx), (2, url.to_string(), Probe::Ready { width: 5, height: 6 }));
    svc.decode(2, Arc::from(url.as_str()), 5, 6);
    assert_eq!(decoded(&rx), (2, url.to_string(), 5, 6));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn corpus_source_serves_local_files() {
    let dir = temp_dir("corpus");
    std::fs::create_dir_all(dir.join("img")).unwrap();
    std::fs::write(dir.join("url.txt"), "https://x.test/\n").unwrap();
    std::fs::write(dir.join("resources.txt"), "https://x.test/a.png\timg/00.png\n").unwrap();
    std::fs::write(dir.join("img/00.png"), png(7, 8)).unwrap();
    let (corpus, _) = CorpusLoader::open(&dir).unwrap();
    let (svc, rx) = service();
    // A corpus page never goes to the network, even with a client.
    svc.start_page(1, ImageSource { corpus: Some(Arc::new(corpus)), ..net() });
    svc.request(1, vec![req(Url::parse("https://x.test/a.png").unwrap())]);
    assert_eq!(probed(&rx), (1, "https://x.test/a.png".to_string(), Probe::Ready { width: 7, height: 8 }));
    svc.request(1, vec![req(Url::parse("https://x.test/b.png").unwrap())]);
    assert_eq!(probed(&rx), (1, "https://x.test/b.png".to_string(), Probe::Broken));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn old_generation_is_dropped() {
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let old_hits = Arc::new(AtomicUsize::new(0));
    let body = png(2, 2);
    let (g, count) = (gate.clone(), old_hits.clone());
    let server = TestServer::start(move |r| {
        if r.path.starts_with("/old/") {
            count.fetch_add(1, Ordering::SeqCst);
            let (open, cv) = &*g;
            let guard = open.lock().unwrap();
            let _ = cv.wait_timeout_while(guard, WAIT, |open| !*open).unwrap();
        }
        reply(200, &body)
    });
    let (svc, rx) = service();
    svc.start_page(1, net());
    svc.request(1, (0..20).map(|i| req(server.url(&format!("/old/{i}.png")))).collect());
    svc.start_page(2, net());
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    // Requests of a generation that is not the current one are ignored.
    svc.request(1, vec![req(server.url("/old/late.png"))]);
    let new = server.url("/new.png");
    svc.request(2, vec![req(new.clone())]);
    assert_eq!(probed(&rx), (2, new.to_string(), Probe::Ready { width: 2, height: 2 }));
    // The fetches already running end, but their results are not sent.
    if let Ok(e) = rx.recv_timeout(Duration::from_millis(300)) {
        panic!("event after the switch: {e:?}");
    }
    let n = old_hits.load(Ordering::SeqCst);
    assert!(n <= 6, "{n} fetches of the old page");
}

#[test]
fn decode_refetches_when_packed_was_evicted() {
    let (server, hits) = counting(200, png(30, 20));
    let (tx, rx) = channel();
    // A packed budget of 0 keeps no bytes.
    let svc = ImageService::with_packed_budget(0, Box::new(move |e| { let _ = tx.send(e); }));
    svc.start_page(1, net());
    let url = server.url("/a.png");
    svc.request(1, vec![req(url.clone())]);
    assert_eq!(probed(&rx).2, Probe::Ready { width: 30, height: 20 });
    svc.decode(1, Arc::from(url.as_str()), 30, 20);
    assert_eq!(decoded(&rx), (1, url.to_string(), 30, 20));
    assert_eq!(hits.load(Ordering::SeqCst), 2);
}

#[test]
fn garbage_bytes_are_broken() {
    let mut truncated = png(64, 64);
    truncated.truncate(truncated.len() - 20);
    let server = TestServer::start(move |r| match r.path.as_str() {
        "/cut.png" => reply(200, &truncated),
        _ => reply(200, b"this is not an image"),
    });
    let (svc, rx) = service();
    svc.start_page(1, net());
    svc.request(1, vec![req(server.url("/junk.png"))]);
    assert_eq!(probed(&rx).2, Probe::Broken);
    // The header alone is fine, the pixels are missing: decoding reports it broken.
    let cut = server.url("/cut.png");
    svc.request(1, vec![req(cut.clone())]);
    assert_eq!(probed(&rx).2, Probe::Ready { width: 64, height: 64 });
    svc.decode(1, Arc::from(cut.as_str()), 64, 64);
    assert_eq!(probed(&rx), (1, cut.to_string(), Probe::Broken));
}

#[test]
fn loads_name_their_image_source() {
    let server = TestServer::start(|_| Reply::Normal {
        status: 200,
        headers: vec![("content-type".into(), "text/html".into())],
        body: b"<p>x".to_vec(),
    });
    let load = |t: &Target| load_target(t, &nexus_css::Device::DESKTOP, &Client::new()).unwrap().images;
    let net = load(&Target::Url(server.url("/")));
    assert!(net.client.is_some() && net.corpus.is_none() && !net.files);

    let dir = temp_dir("load");
    std::fs::write(dir.join("a.html"), "<p>x").unwrap();
    let plain = load(&Target::File(dir.join("a.html")));
    assert!(plain.client.is_some() && plain.corpus.is_none() && plain.files);

    std::fs::write(dir.join("url.txt"), "https://x.test/\n").unwrap();
    std::fs::write(dir.join("resources.txt"), "").unwrap();
    let corpus = load(&Target::File(dir.join("a.html")));
    assert!(corpus.client.is_none() && corpus.corpus.is_some() && !corpus.files);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// After a scroll the page asks for what it shows now: that comes before what still waits, and a server without HTTP/2
/// gets no more than six requests at a time.
#[test]
fn the_latest_requests_come_first_and_a_server_is_not_flooded() {
    let open = Arc::new((Mutex::new(false), Condvar::new()));
    let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let order = Arc::new(Mutex::new(Vec::new()));
    let (gate, now, max, seen, body) = (open.clone(), running.clone(), most.clone(), order.clone(), png(2, 2));
    let server = TestServer::start(move |r| {
        max.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
        seen.lock().unwrap().push(r.path.clone());
        let mut free = gate.0.lock().unwrap();
        while !*free {
            free = gate.1.wait(free).unwrap();
        }
        now.fetch_sub(1, Ordering::SeqCst);
        reply(200, &body)
    });
    let (svc, rx) = service();
    svc.start_page(1, net());
    svc.request(1, (0..20).map(|i| req(server.url(&format!("/old{i}.png")))).collect());
    let start = std::time::Instant::now();
    while order.lock().unwrap().len() < nexus_net::MAX_PARALLEL && start.elapsed() < WAIT {
        std::thread::sleep(Duration::from_millis(5));
    }
    // The rest of the workers had time to ask for more, too.
    std::thread::sleep(Duration::from_millis(100));
    svc.request(1, (0..4).map(|i| req(server.url(&format!("/new{i}.png")))).collect());
    *open.0.lock().unwrap() = true;
    open.1.notify_all();
    for _ in 0..24 {
        assert!(matches!(probed(&rx).2, Probe::Ready { .. }));
    }
    assert_eq!(most.load(Ordering::SeqCst), nexus_net::MAX_PARALLEL);
    let order = order.lock().unwrap();
    // Six were on their way; the new ones are among the next (six run side by side, so their order may vary a little).
    let last_new = order.iter().rposition(|p| p.starts_with("/new")).unwrap();
    assert!(last_new < 6 + 4 + 5, "{order:?}");
}
