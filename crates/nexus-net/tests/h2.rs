//! HTTP/2: a local TLS server that offers `h2`. Checks that bodies (also gzip) arrive, that many parallel requests
//! share ONE connection, that cookies still travel, and that `NEXUS_H2=0` goes the old way (no ALPN `h2`, so the
//! server sees no HTTP/2 session at all).

use std::io::Write;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bytes::Bytes;
use nexus_net::{Client, Kind};
use url::Url;

struct Server {
    port: u16,
    connections: Arc<AtomicUsize>,
    requests: Arc<AtomicUsize>,
    _rt: tokio::runtime::Runtime,
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    e.write_all(data).unwrap();
    e.finish().unwrap()
}

fn start(dir: &std::path::Path) -> Server {
    let cert = rcgen::generate_simple_self_signed(vec!["localhost".to_owned()]).unwrap();
    let pem_path = dir.join("ca.pem");
    std::fs::write(&pem_path, cert.cert.pem()).unwrap();
    let key = rustls::pki_types::PrivateKeyDer::try_from(cert.key_pair.serialize_der()).unwrap();
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let mut cfg = rustls::ServerConfig::builder_with_provider(Arc::new(provider))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![cert.cert.der().clone()], key)
        .unwrap();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(cfg));
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let connections = Arc::new(AtomicUsize::new(0));
    let requests = Arc::new(AtomicUsize::new(0));
    let (c, r) = (connections.clone(), requests.clone());
    rt.spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else { return };
            let acceptor = acceptor.clone();
            let (c, r) = (c.clone(), r.clone());
            tokio::spawn(async move {
                let Ok(tls) = acceptor.accept(tcp).await else { return };
                c.fetch_add(1, Ordering::SeqCst);
                let Ok(mut conn) = h2::server::handshake(tls).await else { return };
                while let Some(Ok((req, mut respond))) = conn.accept().await {
                    r.fetch_add(1, Ordering::SeqCst);
                    tokio::spawn(async move {
                        let path = req.uri().path().to_owned();
                        let cookie = req.headers().get("cookie").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
                        let (body, enc): (Vec<u8>, Option<&str>) = match path.as_str() {
                            "/gz" => (gzip(&b"zip ".repeat(5000)), Some("gzip")),
                            "/big" => (vec![b'x'; 3_000_000], None),
                            "/cookie" => (cookie.into_bytes(), None),
                            p => (format!("hello {p}").into_bytes(), None),
                        };
                        let mut b = http::Response::builder().status(200).header("content-type", "text/plain");
                        if let Some(e) = enc {
                            b = b.header("content-encoding", e);
                        }
                        if path == "/setcookie" {
                            b = b.header("set-cookie", "a=b; Path=/");
                        }
                        // Answer slowly enough that parallel requests overlap.
                        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                        let mut send = respond.send_response(b.body(()).unwrap(), false).unwrap();
                        let data = Bytes::from(body);
                        let _ = send.send_data(data, true);
                    });
                }
            });
        }
    });
    // Both the HTTP/2 path and the ureq path read the extra root from here.
    unsafe {
        std::env::set_var("NEXUS_CA_BUNDLE", &pem_path);
        std::env::remove_var("SSL_CERT_FILE");
        for v in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy", "HTTP_PROXY", "http_proxy"] {
            std::env::remove_var(v);
        }
    }
    Server { port, connections, requests, _rt: rt }
}

#[test]
fn h2_multiplexes_decodes_and_keeps_cookies() {
    let dir = std::env::temp_dir().join(format!("nexus-h2-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let srv = start(&dir);
    let base = format!("https://localhost:{}", srv.port);
    let client = Client::new();

    // plain body
    let r = client.fetch(&Url::parse(&format!("{base}/a")).unwrap(), Kind::Script).unwrap();
    assert_eq!((r.status, String::from_utf8_lossy(&r.body).into_owned()), (200, "hello /a".to_owned()));

    // gzip is decoded
    let r = client.fetch(&Url::parse(&format!("{base}/gz")).unwrap(), Kind::Document).unwrap();
    assert_eq!(r.body, b"zip ".repeat(5000));

    // 3 MB body (more than the first flow-control window of 64 KB)
    let r = client.fetch(&Url::parse(&format!("{base}/big")).unwrap(), Kind::Document).unwrap();
    assert_eq!(r.body.len(), 3_000_000);

    // 12 requests at once use one connection
    let urls: Vec<Url> = (0..12).map(|i| Url::parse(&format!("{base}/p{i}")).unwrap()).collect();
    let all = client.fetch_many(&urls, Kind::Script);
    for (i, r) in all.iter().enumerate() {
        assert_eq!(String::from_utf8_lossy(&r.as_ref().unwrap().body), format!("hello /p{i}"));
    }
    assert_eq!(srv.connections.load(Ordering::SeqCst), 1, "all requests share one TLS connection");
    assert_eq!(srv.requests.load(Ordering::SeqCst), 3 + 12);

    // cookies from Set-Cookie come back
    client.fetch(&Url::parse(&format!("{base}/setcookie")).unwrap(), Kind::Document).unwrap();
    let r = client.fetch(&Url::parse(&format!("{base}/cookie")).unwrap(), Kind::Document).unwrap();
    assert_eq!(String::from_utf8_lossy(&r.body), "a=b");

    // preconnect opens the connection before the first request
    let early = Client::new();
    let before = srv.connections.load(Ordering::SeqCst);
    early.preconnect(&Url::parse(&base).unwrap());
    // `localhost` is `::1` first, where nobody listens: Windows takes two seconds to say so.
    for _ in 0..500 {
        if srv.connections.load(Ordering::SeqCst) > before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(srv.connections.load(Ordering::SeqCst), before + 1, "connection opened by preconnect");
    early.fetch(&Url::parse(&format!("{base}/a")).unwrap(), Kind::Script).unwrap();
    assert_eq!(srv.connections.load(Ordering::SeqCst), before + 1, "the request used it");

    // NEXUS_H2=0 -> ureq, which offers no h2 -> the server's handshake never completes, the request fails
    unsafe { std::env::set_var("NEXUS_H2", "0") };
    let old = Client::new();
    let before = srv.requests.load(Ordering::SeqCst);
    assert!(old.fetch(&Url::parse(&format!("{base}/a")).unwrap(), Kind::Script).is_err());
    assert_eq!(srv.requests.load(Ordering::SeqCst), before);
    unsafe { std::env::remove_var("NEXUS_H2") };
    let _ = std::fs::remove_dir_all(&dir);
}
