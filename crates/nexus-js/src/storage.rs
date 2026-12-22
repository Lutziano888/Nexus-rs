//! What pages keep in `localStorage` and `sessionStorage`, by origin. The session part lives as long as the browser
//! runs; the local part goes to a file per origin when the browser names a directory.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg_attr(not(feature = "v8"), allow(dead_code))]
static KEPT: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);
static DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Where `localStorage` is kept between runs; without it, it ends with the process.
pub(crate) fn set_storage_dir(dir: PathBuf) {
    if let Ok(mut d) = DIR.lock() {
        *d = Some(dir);
    }
}

/// The file of an origin: its name with everything but letters, digits, dots and dashes written as `_`. The first line
/// of the file repeats the origin, so two that end up with the same name never read each other's data.
#[cfg_attr(not(feature = "v8"), allow(dead_code))]
fn file(origin: &str) -> Option<PathBuf> {
    let name: String = origin.chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    Some(DIR.lock().ok()?.as_ref()?.join(format!("{name}.json")))
}

#[cfg_attr(not(feature = "v8"), allow(dead_code))]
pub(crate) fn get(kind: &str, origin: &str) -> Option<String> {
    let mut kept = KEPT.lock().ok()?;
    let kept = kept.get_or_insert_with(HashMap::new);
    let key = format!("{kind} {origin}");
    if let Some(v) = kept.get(&key) {
        return Some(v.clone());
    }
    if kind != "local" {
        return None;
    }
    let text = std::fs::read_to_string(file(origin)?).ok()?;
    let body = text.strip_prefix(origin)?.strip_prefix('\n')?.to_owned();
    kept.insert(key, body.clone());
    Some(body)
}

#[cfg_attr(not(feature = "v8"), allow(dead_code))]
pub(crate) fn set(kind: &str, origin: &str, text: String) {
    if kind == "local" && let Some(path) = file(origin) {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("tmp");
        if text == "[]" {
            let _ = std::fs::remove_file(&path);
        } else if std::fs::write(&tmp, format!("{origin}\n{text}")).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    if let Ok(mut kept) = KEPT.lock() {
        kept.get_or_insert_with(HashMap::new).insert(format!("{kind} {origin}"), text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_data_is_kept_in_a_file_per_origin_and_session_data_is_not() {
        let dir = std::env::temp_dir().join(format!("nexus-storage-{}", std::process::id()));
        set_storage_dir(dir.clone());
        set("local", "https://a.test", "[[\"k\",\"v\"]]".into());
        set("session", "https://a.test", "[[\"s\",\"1\"]]".into());
        assert_eq!(std::fs::read_dir(&dir).expect("dir").count(), 1);
        *KEPT.lock().expect("kept") = None;
        assert_eq!(get("local", "https://a.test").as_deref(), Some("[[\"k\",\"v\"]]"));
        assert_eq!(get("session", "https://a.test"), None);
        assert_eq!(get("local", "https://b.test"), None);
        // An origin whose file name is the same.
        std::fs::copy(dir.join("https___a.test.json"), dir.join("https___a_test.json")).expect("copy");
        assert_eq!(get("local", "https://a_test"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
