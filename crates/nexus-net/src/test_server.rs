//! A small HTTP/1.1 server on 127.0.0.1 for tests: one thread per connection, `Connection: close`.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use url::Url;

/// Most bytes of a request head the server reads.
const MAX_HEAD: usize = 64 * 1024;
/// How often waiting connection threads look at the stop flag.
const TICK: Duration = Duration::from_millis(50);

/// A request as the handler sees it.
#[derive(Clone, Debug)]
pub struct Request {
    /// Path with query, as sent.
    pub path: String,
    /// Header names in lower case, values as sent.
    pub headers: Vec<(String, String)>,
}

/// What the server does with a request.
#[derive(Clone, Debug)]
pub enum Reply {
    /// A normal response; `content-length` and `connection: close` are added.
    Normal { status: u16, headers: Vec<(String, String)>, body: Vec<u8> },
    /// Takes the request and never answers.
    Silent,
    /// Status 200, then chunked data without end.
    Endless,
}

type Handler = dyn Fn(&Request) -> Reply + Send + Sync + 'static;

/// A running test server; stops when dropped.
pub struct TestServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    accept: Option<JoinHandle<()>>,
}

impl TestServer {
    pub fn start(handler: impl Fn(&Request) -> Reply + Send + Sync + 'static) -> TestServer {
        let listener = TcpListener::bind("127.0.0.1:0").expect("test server: bind 127.0.0.1:0");
        let addr = listener.local_addr().expect("test server: local address");
        let stop = Arc::new(AtomicBool::new(false));
        let handler: Arc<Handler> = Arc::new(handler);
        let flag = stop.clone();
        let accept = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let (handler, flag) = (handler.clone(), flag.clone());
                std::thread::spawn(move || serve(stream, &*handler, &flag));
            }
        });
        TestServer { addr, stop, accept: Some(accept) }
    }

    /// The URL of `path` (starting with `/`) on this server.
    pub fn url(&self, path: &str) -> Url {
        let base = format!("http://{}", self.addr);
        Url::parse(&format!("{base}{path}")).or_else(|_| Url::parse(&base)).expect("test server: base URL")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the stop flag.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

fn serve(mut stream: TcpStream, handler: &Handler, stop: &AtomicBool) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let Some((request, body_read)) = read_head(&mut stream) else { return };
    // Windows answers a close with unread data with a reset, which can eat the response: read the body first.
    drain_body(&mut stream, &request.headers, body_read);
    match handler(&request) {
        Reply::Normal { status, headers, body } => {
            let mut head = format!("HTTP/1.1 {status} {}\r\n", reason(status));
            for (name, value) in &headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            if !headers.iter().any(|(n, _)| n.eq_ignore_ascii_case("content-length")) {
                head.push_str(&format!("content-length: {}\r\n", body.len()));
            }
            head.push_str("connection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body));
            let _ = stream.flush();
        }
        Reply::Silent => {
            // Keep the connection open until the client goes away or the server stops.
            let _ = stream.set_read_timeout(Some(TICK));
            let mut buf = [0u8; 256];
            while !stop.load(Ordering::SeqCst) {
                match stream.read(&mut buf) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                    Err(_) => break,
                }
            }
        }
        Reply::Endless => {
            let head = "HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ntransfer-encoding: chunked\r\n\
                        connection: close\r\n\r\n";
            if stream.write_all(head.as_bytes()).is_err() {
                return;
            }
            let mut chunk = b"400\r\n".to_vec();
            chunk.extend(std::iter::repeat_n(b'x', 0x400));
            chunk.extend_from_slice(b"\r\n");
            while !stop.load(Ordering::SeqCst) {
                if stream.write_all(&chunk).is_err() {
                    break;
                }
            }
        }
    }
}

/// Reads the request line and headers; `None` if the client sends something else. Also returns how many bytes
/// of the body came with them.
fn read_head(stream: &mut TcpStream) -> Option<(Request, usize)> {
    let mut head = Vec::new();
    let mut buf = [0u8; 1024];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        if head.len() > MAX_HEAD {
            return None;
        }
        let n = stream.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        head.extend_from_slice(&buf[..n]);
    }
    let end = head.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
    let body_read = head.len() - end;
    let text = String::from_utf8_lossy(&head);
    let mut lines = text.split("\r\n");
    let path = lines.next()?.split(' ').nth(1)?.to_string();
    let headers = lines
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    Some((Request { path, headers }, body_read))
}

/// Reads and drops the body the head announced (minus `already` bytes read with the head): the handler sees the
/// head only.
fn drain_body(stream: &mut TcpStream, headers: &[(String, String)], already: usize) {
    let len = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut left = len.saturating_sub(already);
    let mut buf = [0u8; 1024];
    while left > 0 {
        let want = left.min(buf.len());
        match stream.read(&mut buf[..want]) {
            Ok(0) => break,
            Ok(n) => left -= n,
            Err(_) => break,
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        404 => "Not Found",
        500 => "Internal Server Error",
        _ => "Status",
    }
}
