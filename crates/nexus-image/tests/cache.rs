use nexus_image::{Bitmap, DecodedCache, PackedCache};
use std::sync::Arc;

fn bmp(w: u32, h: u32) -> Bitmap {
    Bitmap::new(w, h, vec![0u8; (w * h * 4) as usize].into()).unwrap()
}

fn key(s: &str) -> Arc<str> {
    Arc::from(s)
}

fn blob(n: usize) -> Arc<[u8]> {
    vec![1u8; n].into()
}

#[test]
fn decoded_cache_holds_its_budget() {
    let mut c = DecodedCache::new(1000);
    for k in ["a", "b", "c"] {
        c.insert(key(k), bmp(10, 10)); // 400 bytes
    }
    assert!(c.bytes() <= 1000);
    assert_eq!(c.bytes(), 800);
    assert!(c.get("a").is_none());
    assert!(c.get("b").is_some() && c.get("c").is_some());
}

#[test]
fn lru_keeps_the_recently_used() {
    let mut c = DecodedCache::new(1000);
    c.insert(key("a"), bmp(10, 10));
    c.insert(key("b"), bmp(10, 10));
    assert!(c.get("a").is_some());
    c.insert(key("c"), bmp(10, 10));
    assert!(c.get("b").is_none());
    assert!(c.get("a").is_some() && c.get("c").is_some());
}

#[test]
fn size_of_does_not_mark() {
    let mut c = DecodedCache::new(1000);
    c.insert(key("a"), bmp(10, 10));
    c.insert(key("b"), bmp(10, 10));
    assert_eq!(c.size_of("a"), Some((10, 10)));
    assert_eq!(c.size_of("zz"), None);
    c.insert(key("c"), bmp(10, 10));
    assert!(c.get("a").is_none());
}

#[test]
fn replace_counts_once() {
    let mut c = DecodedCache::new(1000);
    c.insert(key("a"), bmp(10, 10));
    c.insert(key("a"), bmp(5, 5));
    assert_eq!(c.bytes(), 100);
    assert_eq!(c.size_of("a"), Some((5, 5)));
}

#[test]
fn too_big_is_not_kept() {
    let mut c = DecodedCache::new(1000);
    c.insert(key("a"), bmp(10, 10));
    c.insert(key("big"), bmp(20, 20)); // 1600
    assert!(c.get("big").is_none());
    assert!(c.get("a").is_some());
    assert_eq!(c.bytes(), 400);
    // A too-big replacement drops the stale entry rather than serving old data.
    c.insert(key("a"), bmp(20, 20));
    assert!(c.get("a").is_none());
    assert_eq!(c.bytes(), 0);
}

#[test]
fn packed_cache_holds_its_budget() {
    let mut c = PackedCache::new(1000);
    for k in ["a", "b", "c"] {
        c.insert(key(k), blob(400));
    }
    assert!(c.bytes() <= 1000);
    assert!(c.get("a").is_none());
    assert!(c.get("b").is_some() && c.get("c").is_some());
}

#[test]
fn packed_lru_keeps_the_recently_used() {
    let mut c = PackedCache::new(1000);
    c.insert(key("a"), blob(400));
    c.insert(key("b"), blob(400));
    assert!(c.get("a").is_some());
    c.insert(key("c"), blob(400));
    assert!(c.get("b").is_none());
    assert!(c.get("a").is_some() && c.get("c").is_some());
}

#[test]
fn packed_replace_counts_once() {
    let mut c = PackedCache::new(1000);
    c.insert(key("a"), blob(400));
    c.insert(key("a"), blob(100));
    assert_eq!(c.bytes(), 100);
}

#[test]
fn packed_too_big_is_not_kept() {
    let mut c = PackedCache::new(1000);
    c.insert(key("big"), blob(1001));
    assert!(c.get("big").is_none());
    assert_eq!(c.bytes(), 0);
}

#[test]
fn packed_is_send() {
    fn send<T: Send>() {}
    send::<PackedCache>();
}
