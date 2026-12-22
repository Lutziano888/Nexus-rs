//! HTTP/2 for `https` URLs.
//!
//! `ureq` only speaks HTTP/1.1: every parallel request needs its own TLS connection (about 3 round trips each), and
//! a page such as YouTube's loads dozens of small files from the same few hosts. Here one TLS connection per origin
//! carries all requests at once (multiplexing), like a browser does.
//!
//! Only the connection is ours; cookies, redirects and the cache stay in `lib.rs`. Whenever something is not
//! possible (server does not offer `h2`, proxy that is not plain `http://`, a connection that breaks, `NEXUS_H2=0`),
//! [`H2Pool::request`] returns `None` and the caller uses `ureq` as before.
//!
//! The pool owns a small tokio runtime on its own threads. Callers are plain threads and block on it.

use std::collections::HashMap;
use std::io::{self, Read};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use h2::client::SendRequest;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::{Handle, Runtime};
use tokio::sync::OnceCell;

/// A response whose body has not been read yet.
pub(crate) struct Raw {
    pub status: u16,
    pub headers: http::HeaderMap,
    pub body: Box<dyn Read + Send>,
}

type Origin = Arc<OnceCell<Option<SendRequest<Bytes>>>>;

pub(crate) struct H2Pool {
    rt: Runtime,
    origins: Mutex<HashMap<String, Origin>>,
    tls: Arc<rustls::ClientConfig>,
    /// `host:port` of a plain `http://` proxy (`HTTPS_PROXY`), if one is set.
    proxy: Option<String>,
    /// Set when the proxy variable is there but not usable here (other scheme, passwords): then there is no HTTP/2.
    disabled: bool,
    connect: Duration,
    total: Duration,
    user_agent: &'static str,
}

/// `NEXUS_H2=0` switches HTTP/2 off.
pub(crate) fn enabled() -> bool {
    std::env::var("NEXUS_H2").map_or(true, |v| v != "0")
}

fn root_store() -> rustls::RootCertStore {
    let mut roots = rustls::RootCertStore::empty();
    // Same rule as `tls_config` in lib.rs: a bundle from the environment replaces the built-in roots.
    for var in ["NEXUS_CA_BUNDLE", "SSL_CERT_FILE"] {
        let Ok(path) = std::env::var(var) else { continue };
        let Ok(data) = std::fs::read(&path) else { continue };
        let mut any = false;
        for cert in rustls::pki_types::pem::PemObject::pem_slice_iter(&data).flatten() {
            if roots.add(cert).is_ok() {
                any = true;
            }
        }
        if any {
            return roots;
        }
    }
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    roots
}

fn proxy_from_env() -> (Option<String>, bool) {
    for var in ["ALL_PROXY", "all_proxy", "HTTPS_PROXY", "https_proxy"] {
        let Ok(v) = std::env::var(var) else { continue };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        let rest = v.strip_prefix("http://").unwrap_or(v);
        let rest = rest.trim_end_matches('/');
        if rest.contains("://") || rest.contains('@') || rest.contains('/') {
            return (None, true);
        }
        let hostport = if rest.contains(':') { rest.to_owned() } else { format!("{rest}:80") };
        return (Some(hostport), false);
    }
    (None, false)
}

impl H2Pool {
    pub(crate) fn new(connect: Duration, total: Duration, user_agent: &'static str) -> Option<H2Pool> {
        if !enabled() {
            return None;
        }
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("nexus-h2").enable_all().build().ok()?;
        #[allow(deprecated)]
        let provider = rustls::crypto::ring::default_provider();
        let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .ok()?
            .with_root_certificates(root_store())
            .with_no_client_auth();
        cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        let (proxy, disabled) = proxy_from_env();
        Some(H2Pool { rt, origins: Mutex::new(HashMap::new()), tls: Arc::new(cfg), proxy, disabled, connect, total, user_agent })
    }

    /// Runs the request over HTTP/2. `None` means: use HTTP/1.1 (nothing was sent that could be sent twice).
    pub(crate) fn request(&self, method: &str, url: &url::Url, headers: &[(String, String)], body: &[u8]) -> Option<Result<Raw, io::Error>> {
        if self.disabled || url.scheme() != "https" {
            return None;
        }
        let host = url.host_str()?.to_owned();
        let port = url.port_or_known_default().unwrap_or(443);
        let key = format!("{host}:{port}");
        let deadline = Instant::now() + self.total;
        for attempt in 0..2 {
            let cell = {
                let mut map = self.origins.lock().unwrap_or_else(|e| e.into_inner());
                map.entry(key.clone()).or_default().clone()
            };
            let handle = self.rt.handle().clone();
            // `Ok(None)` (the server only speaks HTTP/1.1) is remembered; a failed connection is not, so that a
            // network that is down for a moment does not turn HTTP/2 off for good. Both go to `ureq`.
            let sender = handle.block_on(async {
                cell.get_or_try_init(|| async {
                    match tokio::time::timeout(self.connect, self.connect_h2(&host, port)).await {
                        Ok(r) => r,
                        Err(_) => Err(()),
                    }
                })
                .await
                .map(Clone::clone)
            });
            let Some(sender) = sender.ok().flatten() else { return None };
            let mut req = http::Request::builder().method(method).uri(url.as_str()).header("user-agent", self.user_agent).header("accept-encoding", "gzip, br");
            for (n, v) in headers {
                req = req.header(n.as_str(), v.as_str());
            }
            if !body.is_empty() || matches!(method, "POST" | "PUT" | "PATCH") {
                req = req.header("content-length", body.len());
            }
            let Ok(req) = req.body(()) else { return None };
            let sent = handle.block_on(async {
                let mut sender = sender.ready().await?;
                let (resp, mut stream) = sender.send_request(req, body.is_empty())?;
                if !body.is_empty() {
                    stream.send_data(Bytes::copy_from_slice(body), true)?;
                }
                Ok::<_, h2::Error>(resp)
            });
            let resp = match sent {
                Ok(r) => r,
                Err(_) => {
                    // The connection is gone (server closed an idle one): forget it and try once on a new one.
                    self.forget(&key, &cell);
                    if attempt == 0 {
                        continue;
                    }
                    return None;
                }
            };
            let left = deadline.saturating_duration_since(Instant::now());
            let got = handle.block_on(async { tokio::time::timeout(left, resp).await });
            return Some(match got {
                Ok(Ok(res)) => {
                    let (parts, recv) = res.into_parts();
                    let enc = parts.headers.get("content-encoding").and_then(|v| v.to_str().ok()).map(str::to_ascii_lowercase);
                    let reader = BodyReader { handle, recv, buf: Bytes::new(), done: false, deadline };
                    let body: Box<dyn Read + Send> = match enc.as_deref() {
                        Some("gzip" | "x-gzip") => Box::new(flate2::read::MultiGzDecoder::new(reader)),
                        Some("br") => Box::new(brotli_decompressor::Decompressor::new(reader, 32 * 1024)),
                        _ => Box::new(reader),
                    };
                    Ok(Raw { status: parts.status.as_u16(), headers: parts.headers, body })
                }
                Ok(Err(e)) => {
                    // Stream refused or connection reset before any answer: let HTTP/1.1 try (GET only is safe to
                    // repeat; for the others report the error).
                    if matches!(method, "GET" | "HEAD") {
                        self.forget(&key, &cell);
                        return None;
                    }
                    Err(io::Error::other(e.to_string()))
                }
                Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "timed out")),
            });
        }
        None
    }

    /// Starts opening the connection to `host:port` in the background (`<link rel=preconnect>`): the first real
    /// request then finds it ready. Does nothing when there already is one, or HTTP/2 is not usable.
    pub(crate) fn preconnect(self: &Arc<Self>, host: &str, port: u16) {
        if self.disabled {
            return;
        }
        let key = format!("{host}:{port}");
        let cell = {
            let mut map = self.origins.lock().unwrap_or_else(|e| e.into_inner());
            map.entry(key).or_default().clone()
        };
        if cell.initialized() {
            return;
        }
        let (me, host) = (self.clone(), host.to_owned());
        self.rt.spawn(async move {
            let _ = cell
                .get_or_try_init(|| async {
                    match tokio::time::timeout(me.connect, me.connect_h2(&host, port)).await {
                        Ok(r) => r,
                        Err(_) => Err(()),
                    }
                })
                .await;
        });
    }

    /// Whether there is an HTTP/2 connection to the origin of `url` now: many requests at once cost nothing there.
    pub(crate) fn connected(&self, url: &url::Url) -> bool {
        let Some(host) = url.host_str() else { return false };
        let key = format!("{host}:{}", url.port_or_known_default().unwrap_or(443));
        let map = self.origins.lock().unwrap_or_else(|e| e.into_inner());
        url.scheme() == "https" && map.get(&key).is_some_and(|cell| matches!(cell.get(), Some(Some(_))))
    }

    fn forget(&self, key: &str, cell: &Origin) {
        let mut map = self.origins.lock().unwrap_or_else(|e| e.into_inner());
        if map.get(key).is_some_and(|c| Arc::ptr_eq(c, cell)) {
            map.remove(key);
        }
    }

    /// Opens the TLS connection and the HTTP/2 session. `Ok(None)` when the server only offers HTTP/1.1.
    async fn connect_h2(&self, host: &str, port: u16) -> Result<Option<SendRequest<Bytes>>, ()> {
        let tcp = match &self.proxy {
            Some(p) => {
                let mut s = tokio::net::TcpStream::connect(p.as_str()).await.map_err(|_| ())?;
                let line = format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n");
                s.write_all(line.as_bytes()).await.map_err(|_| ())?;
                let mut head = Vec::new();
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") {
                    if s.read(&mut b).await.map_err(|_| ())? == 0 || head.len() > 16 * 1024 {
                        return Err(());
                    }
                    head.push(b[0]);
                }
                let first = String::from_utf8_lossy(&head);
                if !first.split_whitespace().nth(1).is_some_and(|c| c == "200") {
                    return Err(());
                }
                s
            }
            None => tokio::net::TcpStream::connect((host, port)).await.map_err(|_| ())?,
        };
        let _ = tcp.set_nodelay(true);
        let name = rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| ())?;
        let tls = tokio_rustls::TlsConnector::from(self.tls.clone()).connect(name, tcp).await.map_err(|_| ())?;
        if tls.get_ref().1.alpn_protocol() != Some(b"h2") {
            return Ok(None);
        }
        let (send, conn) = h2::client::Builder::new()
            .initial_window_size(2 * 1024 * 1024)
            .initial_connection_window_size(16 * 1024 * 1024)
            .max_concurrent_streams(256)
            .handshake::<_, Bytes>(tls)
            .await
            .map_err(|_| ())?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        Ok(Some(send))
    }
}

/// The body of one response as a blocking `Read`.
struct BodyReader {
    handle: Handle,
    recv: h2::RecvStream,
    buf: Bytes,
    done: bool,
    deadline: Instant,
}

impl Read for BodyReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        while self.buf.is_empty() {
            if self.done {
                return Ok(0);
            }
            let left = self.deadline.saturating_duration_since(Instant::now());
            let recv = &mut self.recv;
            let next = self.handle.block_on(async { tokio::time::timeout(left, recv.data()).await });
            match next {
                Err(_) => return Err(io::Error::new(io::ErrorKind::TimedOut, "timed out")),
                Ok(None) => {
                    self.done = true;
                }
                Ok(Some(Err(e))) => return Err(io::Error::other(e.to_string())),
                Ok(Some(Ok(chunk))) => {
                    let _ = self.recv.flow_control().release_capacity(chunk.len());
                    self.buf = chunk;
                }
            }
        }
        let n = out.len().min(self.buf.len());
        out[..n].copy_from_slice(&self.buf[..n]);
        bytes::Buf::advance(&mut self.buf, n);
        Ok(n)
    }
}
