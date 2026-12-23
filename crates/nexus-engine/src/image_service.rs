//! The image service: fetch workers get the bytes of a page's images and read their headers, decode workers turn
//! them into bitmaps of the size they are painted at. Results go to a callback, tagged with the page generation.
//!
//! The caller passes what [`crate::Page::image_requests`] returns to [`ImageService::request`] after every layout
//! and every scroll (it returns nothing before the first layout), each `Probed` to [`crate::Page::image_probed`]
//! and asks for the sizes of [`crate::Page::wanted_sizes`] with [`ImageService::decode`].

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Read;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Instant;

use nexus_image::{Bitmap, PackedCache, MAX_FILE, PACKED_BUDGET};
use nexus_net::{Client, Kind};
use url::Url;

use crate::{CorpusLoader, ImageRequest, Probe};

/// Fetch workers: as many as fetches may run at the same time. How many of them one server gets depends on it: see
/// [`Client::parallel_to`].
const FETCH_WORKERS: usize = nexus_net::MAX_PARALLEL_H2;
/// Most decode workers; there are `cores - 1` within 1 and this.
const MAX_DECODE_WORKERS: usize = 4;
/// Sources of more pixels than this are decoded one at a time: each needs its full size in RGBA (up to 400 MB at
/// [`nexus_image::MAX_PIXELS`]) before it is shrunk, and several at once would take gigabytes.
const LARGE_SOURCE: u64 = 16_000_000;

/// Where the images of a page come from. `data:` URLs need nothing; `file:` URLs need `files`; `http(s)` URLs come
/// from `corpus` if set (never from the network then), else over `client`. Without a way, an image is broken.
#[derive(Clone, Default)]
pub struct ImageSource {
    pub client: Option<Client>,
    pub corpus: Option<Arc<CorpusLoader>>,
    /// Whether `file:` images may be read (only for a page loaded from a plain file).
    pub files: bool,
    /// The pictures scripts made addresses for (`URL.createObjectURL`).
    pub blobs: Arc<Mutex<HashMap<String, Arc<[u8]>>>>,
    /// The files the image service has already, see [`ImageService::packed`].
    pub packed: Option<Arc<Mutex<PackedCache>>>,
}

/// A result of the service for the page `generation`; `key` is the image key of the request.
#[derive(Clone, Debug)]
pub enum ImageEvent {
    /// The header was read (or the image is broken: not fetched, not 2xx, too large, unknown or broken data). A
    /// decode that fails is reported this way too, with [`Probe::Broken`].
    Probed { generation: u64, key: Arc<str>, probe: Probe },
    Decoded { generation: u64, key: Arc<str>, bitmap: Bitmap },
}

/// Fetch `url`; with `then`, decode at that size afterwards instead of reporting the header (a refetch for a
/// decode whose bytes were evicted).
struct FetchJob {
    url: Url,
    key: Arc<str>,
    then: Option<(u32, u32)>,
    /// When it was asked for, for `NEXUS_PERF`.
    asked: Instant,
}

/// Decode `key` at `width` x `height`, from `bytes` or else from the packed cache.
struct DecodeJob {
    key: Arc<str>,
    width: u32,
    height: u32,
    bytes: Option<Arc<[u8]>>,
    asked: Instant,
}

/// The work of the current generation; jobs of older generations are dropped when a new one starts.
struct Queues {
    generation: u64,
    source: ImageSource,
    fetch: VecDeque<FetchJob>,
    decode: VecDeque<DecodeJob>,
    /// Fetches running now, by server.
    running: HashMap<String, usize>,
    stop: bool,
}

struct Shared {
    queues: Mutex<Queues>,
    fetch_ready: Condvar,
    decode_ready: Condvar,
    packed: Arc<Mutex<PackedCache>>,
    /// Held across the decode of a source over [`LARGE_SOURCE`] pixels.
    large: Mutex<()>,
    notify: Box<dyn Fn(ImageEvent) + Send + Sync>,
}

/// Fetches and decodes images on worker threads: 24 fetch workers (at most 6 for a server without HTTP/2) and `cores - 1` (1 to 4) decode workers, of which
/// only one at a time decodes a source over 16 million pixels. The still-encoded bytes stay in a [`PackedCache`]
/// across pages, so a decode at a new size needs no new fetch.
///
/// `notify` is called on a worker thread while the service holds its lock (so no result of an old page is sent
/// after [`ImageService::start_page`] returns): it must be quick and must not call the service.
///
/// Dropping the service stops its workers: each ends after the job it is running, without sending its result.
pub struct ImageService {
    shared: Arc<Shared>,
}

impl ImageService {
    pub fn new(notify: Box<dyn Fn(ImageEvent) + Send + Sync>) -> ImageService {
        ImageService::with_packed_budget(PACKED_BUDGET, notify)
    }

    /// [`ImageService::new`] with `budget` bytes for the packed cache instead of [`PACKED_BUDGET`].
    pub fn with_packed_budget(budget: usize, notify: Box<dyn Fn(ImageEvent) + Send + Sync>) -> ImageService {
        let queues = Queues {
            generation: 0,
            source: ImageSource::default(),
            fetch: VecDeque::new(),
            decode: VecDeque::new(),
            running: HashMap::new(),
            stop: false,
        };
        let shared = Arc::new(Shared {
            queues: Mutex::new(queues),
            fetch_ready: Condvar::new(),
            decode_ready: Condvar::new(),
            packed: Arc::new(Mutex::new(PackedCache::new(budget))),
            large: Mutex::new(()),
            notify,
        });
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let decoders = cores.saturating_sub(1).clamp(1, MAX_DECODE_WORKERS);
        for i in 0..FETCH_WORKERS {
            let s = shared.clone();
            // A worker that cannot start leaves fewer workers; the others take its jobs.
            let _ = std::thread::Builder::new().name(format!("image-fetch-{i}")).spawn(move || fetch_worker(&s));
        }
        for i in 0..decoders {
            let s = shared.clone();
            let _ = std::thread::Builder::new().name(format!("image-decode-{i}")).spawn(move || decode_worker(&s));
        }
        ImageService { shared }
    }

    /// The files as they came, for those who need a picture as well ([`ImageSource::packed`]).
    pub fn packed(&self) -> Arc<Mutex<PackedCache>> {
        self.shared.packed.clone()
    }

    /// From now on only `generation` counts: queued jobs of older ones are dropped, their results not sent.
    /// Images of the new page come from `source`.
    pub fn start_page(&self, generation: u64, source: ImageSource) {
        let mut q = self.shared.queues();
        q.generation = generation;
        q.source = source;
        q.fetch.clear();
        q.decode.clear();
    }

    /// Fetches `requests` and reports their headers as `Probed`, in their order and before what still waits from
    /// earlier calls: the page asks for what it shows now, while the others may have been scrolled past. Ignored
    /// unless `generation` is the current one; keys already waiting are not queued again.
    pub fn request(&self, generation: u64, requests: Vec<ImageRequest>) {
        let mut q = self.shared.queues();
        if q.generation != generation || requests.is_empty() {
            return;
        }
        let mut queued: HashSet<Arc<str>> = q.fetch.iter().map(|j| j.key.clone()).collect();
        let asked = Instant::now();
        let new: Vec<_> = requests.into_iter().filter(|r| queued.insert(r.key.clone())).collect();
        for r in new.into_iter().rev() {
            q.fetch.push_front(FetchJob { url: r.url, key: r.key, then: None, asked });
        }
        self.shared.fetch_ready.notify_all();
    }

    /// Decodes `key` at most `width` x `height` (never larger than the image) and reports it as `Decoded`, or as
    /// `Probed` broken. The bytes come from the packed cache, else they are fetched again. Ignored unless
    /// `generation` is the current one; a waiting decode of `key` gets the new size instead.
    pub fn decode(&self, generation: u64, key: Arc<str>, width: u32, height: u32) {
        let mut q = self.shared.queues();
        if q.generation != generation {
            return;
        }
        if let Some(job) = q.decode.iter_mut().find(|j| j.key == key) {
            (job.width, job.height) = (width, height);
            return;
        }
        q.decode.push_back(DecodeJob { key, width, height, bytes: None, asked: Instant::now() });
        self.shared.decode_ready.notify_one();
    }
}

impl Drop for ImageService {
    fn drop(&mut self) {
        let mut q = self.shared.queues();
        q.stop = true;
        q.fetch.clear();
        q.decode.clear();
        self.shared.fetch_ready.notify_all();
        self.shared.decode_ready.notify_all();
    }
}

impl Shared {
    fn queues(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn packed(&self) -> MutexGuard<'_, PackedCache> {
        self.packed.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Sends `event` if `generation` is still the current one and the service lives.
    fn send(&self, generation: u64, event: ImageEvent) {
        let q = self.queues();
        if !q.stop && q.generation == generation {
            (self.notify)(event);
        }
    }

    fn broken(&self, generation: u64, key: Arc<str>) {
        self.send(generation, ImageEvent::Probed { generation, key, probe: Probe::Broken });
    }

    /// Fetches the bytes of `job` (or takes them from the packed cache), keeps them there and reports the header,
    /// or for a refetch queues the decode.
    fn fetch(&self, generation: u64, job: FetchJob, source: &ImageSource) {
        let (waited, started) = (job.asked.elapsed(), Instant::now());
        let cached = self.packed().get(&job.key);
        let from_cache = cached.is_some();
        let bytes = cached.or_else(|| fetch_bytes(&job.url, source).map(Arc::from));
        let Some((bytes, (width, height))) = bytes.and_then(|b| {
            let size = nexus_image::probe(&b).map(|(_, w, h)| (w, h))?;
            Some((b, size))
        }) else {
            return self.broken(generation, job.key);
        };
        crate::perf(started, format_args!("picture fetched: {} bytes, had waited {:.1} ms", bytes.len(), waited.as_secs_f64() * 1000.0));
        if !from_cache {
            self.packed().insert(job.key.clone(), bytes.clone());
        }
        match job.then {
            None => {
                let probe = Probe::Ready { width, height };
                self.send(generation, ImageEvent::Probed { generation, key: job.key, probe });
            }
            Some((width, height)) => {
                let mut q = self.queues();
                if !q.stop && q.generation == generation {
                    q.decode.push_back(DecodeJob { key: job.key, width, height, bytes: Some(bytes), asked: Instant::now() });
                    self.decode_ready.notify_one();
                }
            }
        }
    }

    /// Decodes `job` and reports the bitmap; without bytes, queues a refetch that decodes afterwards.
    fn decode(&self, generation: u64, job: DecodeJob) {
        let Some(bytes) = job.bytes.or_else(|| self.packed().get(&job.key)) else {
            let Ok(url) = Url::parse(&job.key) else { return self.broken(generation, job.key) };
            let mut q = self.queues();
            if !q.stop && q.generation == generation {
                // It is on the page now: before anything else.
                q.fetch.push_front(FetchJob { url, key: job.key, then: Some((job.width, job.height)), asked: Instant::now() });
                self.fetch_ready.notify_one();
            }
            return;
        };
        let large = nexus_image::probe(&bytes).is_some_and(|(_, w, h)| w as u64 * h as u64 > LARGE_SOURCE);
        // Small decodes run in parallel, large ones one after the other (see `LARGE_SOURCE`).
        let gate = large.then(|| self.large.lock().unwrap_or_else(|e| e.into_inner()));
        let (waited, started) = (job.asked.elapsed(), Instant::now());
        let bitmap = nexus_image::decode(&bytes, job.width, job.height);
        crate::perf(started, format_args!("picture decoded: {}x{}, had waited {:.1} ms", job.width, job.height, waited.as_secs_f64() * 1000.0));
        drop(gate);
        match bitmap {
            Some(bitmap) => self.send(generation, ImageEvent::Decoded { generation, key: job.key, bitmap }),
            None => self.broken(generation, job.key),
        }
    }
}

/// What counts as one server for the number of fetches at the same time.
fn server_of(url: &Url) -> &str {
    url.host_str().unwrap_or("")
}

/// Waits for the next fetch job of the current generation with the source to fetch it from; `None` once the
/// service is dropped.
fn next_fetch(shared: &Shared) -> Option<(u64, FetchJob, ImageSource)> {
    let mut q = shared.queues();
    loop {
        if q.stop {
            return None;
        }
        // The first whose server takes another request now.
        let at = q.fetch.iter().position(|job| {
            let limit = q.source.client.as_ref().map_or(usize::MAX, |c| c.parallel_to(&job.url));
            q.running.get(server_of(&job.url)).is_none_or(|&n| n < limit)
        });
        if let Some(job) = at.and_then(|at| q.fetch.remove(at)) {
            *q.running.entry(server_of(&job.url).to_owned()).or_default() += 1;
            return Some((q.generation, job, q.source.clone()));
        }
        q = shared.fetch_ready.wait(q).unwrap_or_else(|e| e.into_inner());
    }
}

fn next_decode(shared: &Shared) -> Option<(u64, DecodeJob)> {
    let mut q = shared.queues();
    loop {
        if q.stop {
            return None;
        }
        if let Some(job) = q.decode.pop_front() {
            return Some((q.generation, job));
        }
        q = shared.decode_ready.wait(q).unwrap_or_else(|e| e.into_inner());
    }
}

/// Runs `work`; a panic in it reports `key` broken and the worker goes on.
fn guarded(shared: &Shared, generation: u64, key: Arc<str>, work: impl FnOnce()) {
    if catch_unwind(AssertUnwindSafe(work)).is_err() {
        let _ = catch_unwind(AssertUnwindSafe(|| shared.broken(generation, key)));
    }
}

fn fetch_worker(shared: &Shared) {
    while let Some((generation, job, source)) = next_fetch(shared) {
        let key = job.key.clone();
        let server = server_of(&job.url).to_owned();
        guarded(shared, generation, key, || shared.fetch(generation, job, &source));
        let mut q = shared.queues();
        if let Some(n) = q.running.get_mut(&server) {
            *n -= 1;
            if *n == 0 {
                q.running.remove(&server);
            }
        }
        // Workers may have been waiting for this server, more than one if it turned out to speak HTTP/2.
        if !q.fetch.is_empty() {
            shared.fetch_ready.notify_all();
        }
    }
}

fn decode_worker(shared: &Shared) {
    while let Some((generation, job)) = next_decode(shared) {
        let key = job.key.clone();
        guarded(shared, generation, key, || shared.decode(generation, job));
    }
}

/// The bytes of `url` from `source`: at most [`MAX_FILE`], only 2xx responses; `None` when not allowed or failed.
pub(crate) fn fetch_bytes(url: &Url, source: &ImageSource) -> Option<Vec<u8>> {
    if let Some(packed) = &source.packed
        && let Some(bytes) = packed.lock().unwrap_or_else(|e| e.into_inner()).get(url.as_str())
    {
        return Some(bytes.to_vec());
    }
    let bytes = match url.scheme() {
        "data" => data_url(url.as_str())?,
        "blob" => source.blobs.lock().unwrap_or_else(|e| e.into_inner()).get(url.as_str())?.to_vec(),
        "file" if source.files => read_file(&url.to_file_path().ok()?)?,
        "http" | "https" => match (&source.corpus, &source.client) {
            (Some(corpus), _) => read_file(corpus.path(url)?)?,
            (None, Some(client)) => {
                let res = client.fetch(url, Kind::Image).ok()?;
                (200..300).contains(&res.status).then_some(res.body)?
            }
            (None, None) => return None,
        },
        _ => return None,
    };
    (bytes.len() <= MAX_FILE).then_some(bytes)
}

/// The file at `path`, reading at most one byte more than [`MAX_FILE`].
fn read_file(path: &Path) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    std::fs::File::open(path).ok()?.take(MAX_FILE as u64 + 1).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The bytes of a `data:` URL of type `image/png`, `image/jpeg`, `image/gif`, `image/webp` or `image/svg+xml` (any case, parameters
/// allowed), base64 (ASCII whitespace ignored, padding optional) or percent-encoded. `None` for other types, bad
/// base64, anything not a `data:` URL and data clearly over [`MAX_FILE`].
pub fn data_url(url: &str) -> Option<Vec<u8>> {
    let rest = url.get(..5).filter(|s| s.eq_ignore_ascii_case("data:")).map(|_| &url[5..])?;
    let rest = rest.split('#').next().unwrap_or(rest);
    let (meta, data) = rest.split_once(',')?;
    // Percent-encoding takes at most 3 bytes per byte.
    if data.len() > MAX_FILE.saturating_mul(3) {
        return None;
    }
    let mime = meta.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if !matches!(mime.as_str(), "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml") {
        return None;
    }
    let is_base64 =
        meta.contains(';') && meta.rsplit(';').next().is_some_and(|p| p.trim().eq_ignore_ascii_case("base64"));
    let bytes = percent_bytes(data);
    if is_base64 { base64_decode(&bytes) } else { Some(bytes) }
}

/// `s` with every `%` and two hex digits replaced by that byte; a `%` without two hex digits stays.
fn percent_bytes(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |k: usize| bytes.get(k).and_then(|&b| (b as char).to_digit(16));
        match (bytes[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

/// Forgiving base64 (WHATWG): ASCII whitespace ignored, up to two `=` at the end of a multiple of 4; `None` for
/// anything else that is not in the alphabet or a length that leaves a single character.
fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
    let mut chars: Vec<u8> = input.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    if chars.len() % 4 == 0 {
        for _ in 0..2 {
            if chars.last() == Some(&b'=') {
                chars.pop();
            }
        }
    }
    if chars.len() % 4 == 1 {
        return None;
    }
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let mut out = Vec::with_capacity(chars.len() / 4 * 3 + 2);
    for group in chars.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in group.iter().enumerate() {
            n |= value(c)? << (18 - 6 * i);
        }
        out.extend_from_slice(&n.to_be_bytes()[1..group.len()]);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
            crc ^= b as u32;
            for _ in 0..8 {
                crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([200, 30, 30, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    /// A PNG whose header says `w` x `h` (its data is for 1 x 1, so the decode fails after the header).
    fn png_header(w: u32, h: u32) -> Vec<u8> {
        let mut b = png(1, 1);
        b[16..20].copy_from_slice(&w.to_be_bytes());
        b[20..24].copy_from_slice(&h.to_be_bytes());
        let crc = crc32(&b[12..29]);
        b[29..33].copy_from_slice(&crc.to_be_bytes());
        b
    }

    #[test]
    fn large_sources_are_decoded_one_at_a_time_small_ones_alongside() {
        let (tx, rx) = channel();
        let service = ImageService::new(Box::new(move |e| {
            let _ = tx.send(e);
        }));
        service.start_page(1, ImageSource::default());
        let (large, small): (Arc<str>, Arc<str>) = ("https://h/large.png".into(), "https://h/small.png".into());
        let bytes = png_header(5000, 4000);
        assert_eq!(nexus_image::probe(&bytes).map(|(_, w, h)| (w, h)), Some((5000, 4000)));
        service.shared.packed().insert(large.clone(), Arc::from(bytes));
        service.shared.packed().insert(small.clone(), Arc::from(png(4, 4)));
        // As if another large decode were running.
        let gate = service.shared.large.lock().unwrap();
        service.decode(1, large.clone(), 100, 100);
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "the large decode waits for the other");
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        if cores.saturating_sub(1).clamp(1, MAX_DECODE_WORKERS) > 1 {
            service.decode(1, small.clone(), 4, 4);
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(ImageEvent::Decoded { key, .. }) => assert_eq!(key, small),
                e => panic!("the small decode runs alongside: {e:?}"),
            }
        }
        drop(gate);
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(ImageEvent::Probed { key, probe: Probe::Broken, .. }) => assert_eq!(key, large),
            e => panic!("the large decode runs once the gate is free: {e:?}"),
        }
    }
}
