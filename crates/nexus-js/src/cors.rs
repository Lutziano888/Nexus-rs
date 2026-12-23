//! The same-origin policy for `fetch` and `XMLHttpRequest`: what a page may send to another origin, whether the
//! browser's cookies go along, and whether the page may read the answer (Fetch standard, "CORS protocol").
//!
//! It lives behind the natives, not in the page's scripts: a page can call every native itself.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use url::Url;

/// Status, headers (lower case names) and body of an exchange.
pub(crate) type Reply = (u16, Vec<(String, String)>, Vec<u8>);
type Headers = [(String, String)];

/// Tells the network not to send (or take) cookies with this request.
pub(crate) const NO_COOKIES: &str = "x-nexus-omit-cookies";
/// The address the answer came from after redirects; the network sets it.
const FINAL_URL: &str = "x-nexus-url";
/// How the page sees the answer: `basic`, `cors` or `opaque`.
const KIND: &str = "x-nexus-type";

/// What the page asked for (`fetch(url, {mode, credentials})`).
#[derive(Clone, Debug)]
pub(crate) struct How {
    /// The address of the page.
    pub page: String,
    pub mode: String,
    pub credentials: String,
}

/// Preflights that were allowed, by origin, address, method and header names, until they expire.
static ALLOWED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);

fn header<'a>(hs: &'a Headers, name: &str) -> Option<&'a str> {
    hs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
}

/// The scheme of the address that stands for an origin like no other (a sandboxed frame): `null:<number>`.
pub(crate) const OPAQUE: &str = "null";

/// Headers a page may set on a request to another origin without asking first.
fn plain_header(name: &str, value: &str) -> bool {
    match name.to_ascii_lowercase().as_str() {
        "accept" | "accept-language" | "content-language" => value.len() <= 128,
        "content-type" => {
            let kind = value.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
            value.len() <= 128 && ["application/x-www-form-urlencoded", "multipart/form-data", "text/plain"].contains(&kind.as_str())
        }
        "range" => value.starts_with("bytes=") && value.len() <= 128,
        _ => false,
    }
}

/// Headers only the browser itself sets.
fn forbidden_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("sec-")
        || n.starts_with("proxy-")
        || n.starts_with("x-nexus-")
        || [
            "accept-charset", "accept-encoding", "access-control-request-headers", "access-control-request-method", "connection", "content-length", "cookie", "cookie2", "date", "dnt", "expect", "host",
            "keep-alive", "origin", "referer", "set-cookie", "te", "trailer", "transfer-encoding", "upgrade", "via",
        ]
        .contains(&n.as_str())
}

/// Whether the answer `hs` lets `origin` read it.
fn readable(hs: &Headers, origin: &str, with_cookies: bool) -> bool {
    match header(hs, "access-control-allow-origin").map(str::trim) {
        Some("*") => !with_cookies,
        Some(o) => o == origin && (!with_cookies || header(hs, "access-control-allow-credentials").is_some_and(|v| v.trim() == "true")),
        None => false,
    }
}

/// Whether a comma separated list names `item`; `*` stands for everything on requests without cookies.
fn lists(list: Option<&str>, item: &str, with_cookies: bool) -> bool {
    list.is_some_and(|l| l.split(',').map(str::trim).any(|x| x.eq_ignore_ascii_case(item) || (x == "*" && !with_cookies)))
}

/// Runs one request of a page through `net` by the rules. `None` is a network error for the page: refused, not
/// answered, or an answer it may not read.
pub(crate) fn exchange(how: &How, method: &str, url: &str, headers: &Headers, body: &[u8], net: &dyn Fn(&str, &str, &Headers, &[u8]) -> Option<Reply>) -> Option<Reply> {
    let mut sent: Vec<(String, String)> = headers.iter().filter(|(k, _)| !forbidden_header(k)).cloned().collect();
    let target = Url::parse(url).ok()?;
    let page = Url::parse(&how.page).ok().filter(|p| matches!(p.scheme(), "http" | "https" | OPAQUE));
    // Without a web page behind it (a local file, a test) there is no origin to protect the answer from.
    let Some(page) = page else { return net(method, url, &sent, body) };
    let origin = page.origin();
    let name = origin.ascii_serialization();
    let safe = matches!(method, "GET" | "HEAD");

    if target.origin() == origin {
        if how.credentials == "omit" {
            sent.push((NO_COOKIES.into(), "1".into()));
        }
        if !safe {
            sent.push(("origin".into(), name.clone()));
        }
        let mut reply = net(method, url, &sent, body)?;
        let at = header(&reply.1, FINAL_URL).and_then(|u| Url::parse(u).ok());
        match at {
            // Sent on to another origin: that one has to be asked as such.
            Some(at) if at.origin() != origin && safe => return exchange(how, method, at.as_str(), headers, body, net),
            Some(at) if at.origin() != origin => {
                if !readable(&reply.1, &name, how.credentials == "include") {
                    return None;
                }
                mark(&mut reply, "cors", how.credentials == "include");
            }
            _ => mark(&mut reply, "basic", false),
        }
        return Some(reply);
    }

    if how.mode == "same-origin" || !matches!(target.scheme(), "http" | "https") {
        return None;
    }
    // A page over `https` may not read or send in the clear.
    if page.scheme() == "https" && target.scheme() == "http" && !local(&target) {
        return None;
    }
    let with_cookies = how.credentials == "include";
    if how.mode == "no-cors" {
        if !matches!(method, "GET" | "HEAD" | "POST") {
            return None;
        }
        sent.retain(|(k, v)| plain_header(k, v));
        if !with_cookies {
            sent.push((NO_COOKIES.into(), "1".into()));
        }
        if !safe {
            sent.push(("origin".into(), name));
        }
        let (_, hs, _) = net(method, url, &sent, body)?;
        let mut kept: Vec<(String, String)> = hs.into_iter().filter(|(k, _)| k == FINAL_URL).collect();
        kept.push((KIND.into(), "opaque".into()));
        return Some((0, kept, Vec::new()));
    }

    let mut asked: Vec<String> = sent.iter().filter(|(k, v)| !plain_header(k, v)).map(|(k, _)| k.to_ascii_lowercase()).collect();
    asked.sort();
    asked.dedup();
    if (!matches!(method, "GET" | "HEAD" | "POST") || !asked.is_empty()) && !preflight(&name, method, url, &asked, with_cookies, net) {
        return None;
    }
    if !with_cookies {
        sent.push((NO_COOKIES.into(), "1".into()));
    }
    sent.push(("origin".into(), name.clone()));
    let mut reply = net(method, url, &sent, body)?;
    let back_home = header(&reply.1, FINAL_URL).and_then(|u| Url::parse(u).ok()).is_some_and(|u| u.origin() == origin);
    if !back_home && !readable(&reply.1, &name, with_cookies) {
        return None;
    }
    mark(&mut reply, "cors", with_cookies);
    Some(reply)
}

fn local(u: &Url) -> bool {
    matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// Asks the server whether the request itself may be sent.
fn preflight(origin: &str, method: &str, url: &str, asked: &[String], with_cookies: bool, net: &dyn Fn(&str, &str, &Headers, &[u8]) -> Option<Reply>) -> bool {
    let key = format!("{origin} {method} {url} {} {with_cookies}", asked.join(","));
    let now = Instant::now();
    if ALLOWED.lock().is_ok_and(|a| a.as_ref().and_then(|a| a.get(&key)).is_some_and(|until| *until > now)) {
        return true;
    }
    let mut hs = vec![("accept".to_string(), "*/*".to_string()), ("origin".into(), origin.into()), ("access-control-request-method".into(), method.into()), (NO_COOKIES.into(), "1".into())];
    if !asked.is_empty() {
        hs.push(("access-control-request-headers".into(), asked.join(",")));
    }
    let Some((status, answer, _)) = net("OPTIONS", url, &hs, &[]) else { return false };
    let methods = header(&answer, "access-control-allow-methods");
    let ok = (200..300).contains(&status)
        && readable(&answer, origin, with_cookies)
        && (matches!(method, "GET" | "HEAD" | "POST") || lists(methods, method, with_cookies))
        // `authorization` has to be named, a star does not cover it.
        && asked.iter().all(|h| lists(header(&answer, "access-control-allow-headers"), h, with_cookies || h == "authorization"));
    if ok {
        let age = header(&answer, "access-control-max-age").and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(5).min(7200);
        if let Ok(mut a) = ALLOWED.lock() {
            let a = a.get_or_insert_with(HashMap::new);
            if a.len() > 500 {
                a.retain(|_, until| *until > now);
            }
            a.insert(key, now + Duration::from_secs(age));
        }
    }
    ok
}

/// Says how the page got the answer; of another origin's headers it sees the harmless and the exposed ones.
fn mark(reply: &mut Reply, kind: &str, with_cookies: bool) {
    if kind == "cors" {
        let exposed = header(&reply.1, "access-control-expose-headers").map(str::to_owned);
        reply.1.retain(|(k, _)| {
            matches!(k.as_str(), "cache-control" | "content-language" | "content-length" | "content-type" | "expires" | "last-modified" | "pragma" | FINAL_URL) || lists(exposed.as_deref(), k, with_cookies)
        });
    }
    reply.1.push((KIND.into(), kind.into()));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    type Seen = RefCell<Vec<(String, String, Vec<(String, String)>)>>;

    fn how(mode: &str, credentials: &str) -> How {
        How { page: "https://page.test/a".into(), mode: mode.into(), credentials: credentials.into() }
    }

    /// Runs one request against a server that answers everything with `answer`; the requests it saw.
    fn ask(how: &How, method: &str, url: &str, headers: &[(&str, &str)], answer: &[(&str, &str)]) -> (Option<Reply>, Vec<(String, String, Vec<(String, String)>)>) {
        let own = |l: &[(&str, &str)]| l.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let (seen, answer): (Seen, _) = (RefCell::new(Vec::new()), own(answer));
        let r = exchange(how, method, url, &own(headers), b"", &|m, u, h, _| {
            seen.borrow_mut().push((m.into(), u.into(), h.to_vec()));
            Some((200, answer.clone(), b"secret".to_vec()))
        });
        (r, seen.into_inner())
    }

    #[test]
    fn an_answer_of_another_origin_is_read_only_when_it_allows_that() {
        let other = "https://other.test/x";
        assert!(ask(&how("cors", "same-origin"), "GET", other, &[], &[]).0.is_none(), "no permission");
        assert!(ask(&how("cors", "same-origin"), "GET", other, &[], &[("access-control-allow-origin", "https://evil.test")]).0.is_none());
        let (r, seen) = ask(&how("cors", "same-origin"), "GET", other, &[], &[("access-control-allow-origin", "*"), ("x-inner", "1"), ("content-type", "text/plain")]);
        let r = r.expect("allowed");
        assert_eq!(header(&r.1, "x-inner"), None, "not exposed");
        assert_eq!(header(&r.1, "content-type"), Some("text/plain"));
        assert_eq!(header(&seen[0].2, "origin"), Some("https://page.test"));
        assert_eq!(header(&seen[0].2, NO_COOKIES), Some("1"), "cookies stay home");
        // With cookies a star is not enough.
        assert!(ask(&how("cors", "include"), "GET", other, &[], &[("access-control-allow-origin", "*")]).0.is_none());
        let (r, seen) = ask(&how("cors", "include"), "GET", other, &[], &[("access-control-allow-origin", "https://page.test"), ("access-control-allow-credentials", "true")]);
        assert!(r.is_some());
        assert_eq!(header(&seen[0].2, NO_COOKIES), None);
    }

    #[test]
    fn unusual_requests_ask_first() {
        let other = "https://other.test/first";
        let (r, seen) = ask(&how("cors", "same-origin"), "DELETE", other, &[], &[("access-control-allow-origin", "*")]);
        assert!(r.is_none());
        assert_eq!(seen.len(), 1, "the request itself was not sent");
        assert_eq!(seen[0].0, "OPTIONS");
        let allow = [("access-control-allow-origin", "*"), ("access-control-allow-headers", "x-a"), ("access-control-allow-methods", "PUT")];
        let (r, seen) = ask(&how("cors", "same-origin"), "PUT", other, &[("x-a", "1")], &allow);
        assert!(r.is_some());
        assert_eq!(seen.iter().map(|s| s.0.as_str()).collect::<Vec<_>>(), ["OPTIONS", "PUT"]);
        assert_eq!(ask(&how("cors", "same-origin"), "PUT", other, &[("x-a", "1")], &allow).1.len(), 1, "the permission is remembered");
        assert!(ask(&how("cors", "same-origin"), "PUT", other, &[("x-b", "1")], &allow).0.is_none());
    }

    #[test]
    fn no_cors_answers_are_opaque_and_the_browsers_headers_are_its_own() {
        let (r, _) = ask(&how("no-cors", "include"), "GET", "https://other.test/x", &[], &[]);
        let (status, hs, body) = r.expect("sent");
        assert_eq!((status, body.len(), header(&hs, KIND)), (0, 0, Some("opaque")));
        let (_, seen) = ask(&how("cors", "same-origin"), "GET", "https://page.test/b", &[("Cookie", "a=1"), ("Origin", "https://evil.test"), ("x-ok", "1")], &[]);
        assert_eq!(seen[0].2, vec![("x-ok".to_string(), "1".to_string())]);
        assert!(ask(&how("same-origin", "same-origin"), "GET", "https://other.test/x", &[], &[]).0.is_none());
        assert!(ask(&how("cors", "same-origin"), "GET", "http://other.test/x", &[], &[("access-control-allow-origin", "*")]).0.is_none(), "mixed content");
    }

    #[test]
    fn a_redirect_to_another_origin_is_asked_for_again() {
        let seen: Seen = RefCell::new(Vec::new());
        let r = exchange(&how("cors", "same-origin"), "GET", "https://page.test/go", &[], b"", &|m, u, h, _| {
            seen.borrow_mut().push((m.into(), u.into(), h.to_vec()));
            Some((200, vec![(FINAL_URL.into(), "https://other.test/landed".into())], Vec::new()))
        });
        assert!(r.is_none());
        assert_eq!(seen.borrow()[1].1, "https://other.test/landed");
        assert_eq!(header(&seen.borrow()[1].2, NO_COOKIES), Some("1"));
    }
}
