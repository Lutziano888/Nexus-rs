//! Cookies exported from another browser, as a `cookies.txt` (Netscape format) or a JSON array (Cookie-Editor).

use std::time::{SystemTime, UNIX_EPOCH};

use url::Url;

use crate::Client;

/// What [`Client::import_cookies`] did. It carries no names or values: they are secrets.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Imported {
    pub added: usize,
    pub expired: usize,
    /// Cookies without an expiry date: they end with the browser session and would not be saved.
    pub session: usize,
    /// Entries that could not be read: line numbers of a `cookies.txt`, positions in a JSON array (from 1).
    pub unreadable: Vec<usize>,
}

struct Entry {
    domain: String,
    host_only: bool,
    path: String,
    secure: bool,
    http_only: bool,
    /// Seconds since 1970; `None` for a session cookie.
    expires: Option<u64>,
    name: String,
    value: String,
}

/// One line of a `cookies.txt`: `domain, subdomains, path, secure, expiry, name, value`, separated by tabs.
fn netscape(line: &str) -> Option<Entry> {
    // Exporters mark HttpOnly cookies, the sign-in ones among them, with what looks like a comment.
    let (line, http_only) = match line.strip_prefix("#HttpOnly_") {
        Some(rest) => (rest, true),
        None => (line, false),
    };
    let [domain, subdomains, path, secure, expires, name, value]: [&str; 7] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
    let expires: f64 = expires.parse().ok()?;
    Some(Entry {
        host_only: !subdomains.eq_ignore_ascii_case("TRUE") && !domain.starts_with('.'),
        domain: domain.into(),
        path: path.into(),
        secure: secure.eq_ignore_ascii_case("TRUE"),
        http_only,
        expires: (expires > 0.0).then_some(expires as u64),
        name: name.into(),
        value: value.into(),
    })
}

/// One object of a Cookie-Editor export.
fn json(c: &serde_json::Value) -> Option<Entry> {
    let text = |key: &str| c.get(key).and_then(|v| v.as_str());
    let flag = |key: &str| c.get(key).and_then(|v| v.as_bool());
    let domain = text("domain")?;
    let expires = c.get("expirationDate").and_then(|v| v.as_f64()).filter(|_| flag("session") != Some(true));
    Some(Entry {
        host_only: flag("hostOnly").unwrap_or_else(|| !domain.starts_with('.')),
        domain: domain.into(),
        path: text("path").unwrap_or("/").into(),
        secure: flag("secure").unwrap_or(false),
        http_only: flag("httpOnly").unwrap_or(false),
        expires: expires.map(|e| e as u64),
        name: text("name")?.into(),
        value: text("value")?.into(),
    })
}

/// The `Set-Cookie` line and the URL it would have come from, `None` if a part of `e` could pose as another.
fn set_cookie(mut e: Entry, max_age: u64) -> Option<(String, Url)> {
    let breaks = |s: &str| s.chars().any(|c| c == ';' || c.is_control());
    let host = e.domain.trim_start_matches('.');
    if e.name.is_empty() || e.name.contains('=') || [&e.name, &e.value, &e.path].iter().any(|s| breaks(s)) {
        return None;
    }
    if host.is_empty() || !host.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | '_')) {
        return None;
    }
    let url = Url::parse(&format!("https://{host}/")).ok()?;
    // The name prefixes promise these.
    if e.name.starts_with("__Host-") {
        (e.host_only, e.secure, e.path) = (true, true, "/".into());
    } else if e.name.starts_with("__Secure-") {
        e.secure = true;
    }
    let mut line = format!("{}={}; Path={}; Max-Age={max_age}", e.name, e.value, e.path);
    if !e.host_only {
        line += &format!("; Domain={}", url.host_str()?);
    }
    if e.secure {
        line += "; Secure";
    }
    if e.http_only {
        line += "; HttpOnly";
    }
    Some((line, url))
}

impl Client {
    /// Adds the cookies of an export to the jar (a cookie already there under the same name is replaced).
    pub fn import_cookies(&self, text: &str) -> Imported {
        let text = text.trim_start_matches('\u{feff}');
        let entries: Vec<(usize, Option<Entry>)> = if text.trim_start().starts_with('[') {
            match serde_json::from_str::<Vec<serde_json::Value>>(text) {
                Ok(list) => list.iter().enumerate().map(|(i, c)| (i + 1, json(c))).collect(),
                Err(e) => vec![(e.line(), None)],
            }
        } else {
            text.lines()
                .enumerate()
                .filter(|(_, l)| !l.trim().is_empty() && (l.starts_with("#HttpOnly_") || !l.starts_with('#')))
                .map(|(i, l)| (i + 1, netscape(l)))
                .collect()
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut out = Imported::default();
        let mut jar = self.jar.lock().unwrap_or_else(|e| e.into_inner());
        for (at, entry) in entries {
            let Some(entry) = entry else {
                out.unreadable.push(at);
                continue;
            };
            match entry.expires {
                None => out.session += 1,
                Some(t) if t <= now => out.expired += 1,
                Some(t) => match set_cookie(entry, t - now) {
                    Some((line, url)) if jar.parse(&line, &url).is_ok() => out.added += 1,
                    _ => out.unreadable.push(at),
                },
            }
        }
        out
    }
}
