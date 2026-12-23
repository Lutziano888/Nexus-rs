//! Natives of webstd.js: addresses, random numbers, digests, `CSS.supports`, storage, the history.

use nexus_v8::v8;

use super::{arg_str, def, object_of, string, url_parts_of, Args, Ret};
use super::super::ST;

pub(super) fn install(scope: &mut v8::PinScope, g: v8::Local<v8::Object>) {
    def(scope, g, "__urlSet", url_set);
    def(scope, g, "__cssSupports", css_supports);
    def(scope, g, "__random", random);
    def(scope, g, "__digest", digest);
    def(scope, g, "__setUrl", set_url);
    def(scope, g, "__scrollTo", scroll_to);
    def(scope, g, "__fullscreen", fullscreen);
    def(scope, g, "__storeGet", store_get);
    def(scope, g, "__storeSet", store_set);
}

/// `__urlSet(href, part, value)`: the parts of the address after `url.part = value`.
fn url_set(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let (href, part, value) = (arg_str(scope, &a, 0), arg_str(scope, &a, 1), arg_str(scope, &a, 2));
    let Ok(mut u) = url::Url::parse(&href) else { return rv.set_null() };
    use url::quirks as q;
    // A value that does not fit leaves the address as it is.
    match part.as_str() {
        "protocol" => drop(q::set_protocol(&mut u, &value)),
        "username" => drop(q::set_username(&mut u, &value)),
        "password" => drop(q::set_password(&mut u, &value)),
        "host" => drop(q::set_host(&mut u, &value)),
        "hostname" => drop(q::set_hostname(&mut u, &value)),
        "port" => drop(q::set_port(&mut u, &value)),
        "pathname" => q::set_pathname(&mut u, &value),
        "search" => q::set_search(&mut u, &value),
        "hash" => q::set_hash(&mut u, &value),
        _ => {}
    }
    if let Some(p) = url_parts_of(u.as_str()) {
        rv.set(object_of(scope, &p).into());
    }
}

fn css_supports(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let text = arg_str(scope, &a, 0);
    rv.set_bool(nexus_css::supports_condition(&text));
}

fn bytes_of(v: v8::Local<v8::Value>) -> Option<Vec<u8>> {
    let view = v8::Local::<v8::ArrayBufferView>::try_from(v).ok()?;
    let mut bytes = vec![0; view.byte_length()];
    view.copy_contents(&mut bytes);
    Some(bytes)
}

fn bytes_array<'s>(scope: &mut v8::PinScope<'s, '_>, bytes: &[u8]) -> Option<v8::Local<'s, v8::Value>> {
    let store = v8::ArrayBuffer::new_backing_store_from_vec(bytes.to_vec()).make_shared();
    let buffer = v8::ArrayBuffer::with_backing_store(scope, &store);
    v8::Uint8Array::new(scope, buffer, 0, bytes.len()).map(Into::into)
}

/// `__random(bytes)`: fills the array from the system's random numbers.
fn random(_scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    use ring::rand::SecureRandom;
    let Ok(view) = v8::Local::<v8::Uint8Array>::try_from(a.get(0)) else { return };
    let len = view.byte_length();
    if len == 0 {
        return;
    }
    let mut bytes = vec![0u8; len];
    if ring::rand::SystemRandom::new().fill(&mut bytes).is_err() {
        return;
    }
    let data = view.data().cast::<u8>();
    // `data` points at the view's first byte and `len` bytes from there belong to it; no script runs meanwhile.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), data, len) };
}

/// `__digest("SHA-256", bytes, key?)`: the digest, with a key the HMAC; null for an algorithm it does not know.
fn digest(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    use ring::{digest as d, hmac};
    let name = arg_str(scope, &a, 0);
    let (alg, mac) = match name.as_str() {
        "SHA-1" => (&d::SHA1_FOR_LEGACY_USE_ONLY, hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY),
        "SHA-256" => (&d::SHA256, hmac::HMAC_SHA256),
        "SHA-384" => (&d::SHA384, hmac::HMAC_SHA384),
        "SHA-512" => (&d::SHA512, hmac::HMAC_SHA512),
        _ => return rv.set_null(),
    };
    let Some(data) = bytes_of(a.get(1)) else { return rv.set_null() };
    let out = match bytes_of(a.get(2)) {
        Some(key) => hmac::sign(&hmac::Key::new(mac, &key), &data).as_ref().to_vec(),
        None => d::digest(alg, &data).as_ref().to_vec(),
    };
    match bytes_array(scope, &out) {
        Some(v) => rv.set(v),
        None => rv.set_null(),
    }
}

/// The page changed its own address (`history.pushState`); only within its origin (webstd.js checks and so does this).
fn set_url(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let href = arg_str(scope, &a, 0);
    let Ok(to) = url::Url::parse(&href) else { return };
    ST.with(|s| {
        let mut s = s.borrow_mut();
        let same = url::Url::parse(&s.location).is_ok_and(|now| now.origin() == to.origin() || (now.scheme() == "file" && to.scheme() == "file" && now.path() == to.path()));
        if same {
            s.location = href.clone();
            s.address = Some(href);
        }
    });
}

fn scroll_to(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    if let Some(y) = a.get(0).number_value(scope).filter(|y| y.is_finite()) {
        ST.with(|s| s.borrow_mut().scroll_to = Some(y as f32));
    }
}

/// `__fullscreen(on)`: a script asks the window to show the page alone on the screen, or no longer.
fn fullscreen(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let on = a.get(0).boolean_value(scope);
    ST.with(|s| s.borrow_mut().fullscreen = Some(on));
}

fn store_get(scope: &mut v8::PinScope, a: Args, mut rv: Ret) {
    let (kind, origin) = (arg_str(scope, &a, 0), arg_str(scope, &a, 1));
    let text = own_origin(&origin).then(|| crate::storage::get(&kind, &origin)).flatten().unwrap_or_default();
    rv.set(string(scope, &text));
}

fn store_set(scope: &mut v8::PinScope, a: Args, _rv: Ret) {
    let (kind, origin, text) = (arg_str(scope, &a, 0), arg_str(scope, &a, 1), arg_str(scope, &a, 2));
    if own_origin(&origin) {
        crate::storage::set(&kind, &origin, text);
    }
}

/// A page reads and writes the storage of its own origin only.
fn own_origin(origin: &str) -> bool {
    ST.with(|s| { let s = s.borrow(); url::Url::parse(s.site.as_deref().unwrap_or(&s.location)).is_ok_and(|u| u.origin().ascii_serialization() == origin && u.origin().is_tuple()) })
}
