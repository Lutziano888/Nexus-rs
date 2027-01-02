//! Where the rules come from: the filter lists are fetched from their makers, kept in a folder of the browser's data
//! and renewed every few days, as in other browsers. They have licences of their own, so they are not part of the
//! browser.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use adblock::Engine;
use nexus_net::{Client, Kind};
use url::Url;

use crate::{engine, scriptlets, Blocker, OWN};

/// The file each list is kept in and where it comes from.
pub const LISTS: [(&str, &str); 5] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easylistgermany.txt", "https://easylist.to/easylistgermany/easylistgermany.txt"),
    ("ublock-filters.txt", "https://ublockorigin.github.io/uAssets/filters/filters.min.txt"),
    ("ublock-quick-fixes.txt", "https://ublockorigin.github.io/uAssets/filters/quick-fixes.min.txt"),
    ("ublock-unbreak.txt", "https://ublockorigin.github.io/uAssets/filters/unbreak.min.txt"),
];

/// The file with the rules of all lists and the browser's own as the matcher holds them in memory: reading the lists
/// themselves takes much longer. Its name changes with the browser's own rules, so that new ones count at once after an
/// update.
fn ready(own: &str) -> String {
    let mut h = std::hash::DefaultHasher::new();
    own.hash(&mut h);
    format!("rules-{:016x}.dat", h.finish())
}
/// The lists themselves say 4 or 5 days.
const RENEW: Duration = Duration::from_secs(4 * 24 * 3600);
const LOOK_AGAIN: Duration = Duration::from_secs(6 * 3600);
const TRY_AGAIN: Duration = Duration::from_secs(10 * 60);

/// Gives `blocker` the rules kept in `dir`, then keeps them current for as long as the browser runs. Runs on a thread of
/// its own.
pub fn keep_current(blocker: Arc<Blocker>, dir: PathBuf, client: Client) {
    let spawned = std::thread::Builder::new().name("lists".into()).spawn({
        let blocker = blocker.clone();
        move || {
            match kept(&dir) {
                Some(engine) => blocker.set(engine),
                None => blocker.set_none(),
            }
            loop {
                let mut all = true;
                if blocker.choice().on {
                    let (changed, complete) = renew(&dir, &LISTS, &client);
                    all = complete;
                    if changed && let Some(engine) = read(&dir) {
                        blocker.set(engine);
                    }
                }
                std::thread::sleep(if all { LOOK_AGAIN } else { TRY_AGAIN });
            }
        }
    });
    if spawned.is_err() {
        blocker.set_none();
    }
}

/// The rules of the last time.
fn kept(dir: &Path) -> Option<Engine> {
    let kept = || {
        let mut engine = Engine::default();
        engine.deserialize(&std::fs::read(dir.join(ready(OWN))).ok()?).ok()?;
        engine.use_resources(scriptlets::resources());
        Some(engine)
    };
    kept().or_else(|| read(dir))
}

/// The rules of the lists in `dir`, which are kept ready for the next time; `None` without any list.
fn read(dir: &Path) -> Option<Engine> {
    let texts: Vec<String> = LISTS.iter().filter_map(|(file, _)| std::fs::read_to_string(dir.join(file)).ok()).collect();
    if texts.is_empty() {
        return None;
    }
    let engine = engine(texts);
    let name = ready(OWN);
    // Those of an earlier version.
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let other = file.file_name();
        if other.to_str().is_some_and(|n| n.starts_with("rules") && n.ends_with(".dat") && n != name) {
            let _ = std::fs::remove_file(file.path());
        }
    }
    write(&dir.join(name), &engine.serialize());
    Some(engine)
}

/// Fetches those of `lists` that are missing or old. Says whether one changed, and whether none is missing or old now.
fn renew(dir: &Path, lists: &[(&str, &str)], client: &Client) -> (bool, bool) {
    let (mut changed, mut all) = (false, true);
    for (file, address) in lists {
        let path = dir.join(file);
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
        if age.is_some_and(|a| a < RENEW) {
            continue;
        }
        let url = Url::parse(address).expect("constant URL");
        let text = client.fetch(&url, Kind::Script).ok().filter(|r| r.status == 200 && is_list(&r.body));
        let done = text.is_some_and(|r| write(&path, &r.body));
        changed |= done;
        all &= done;
    }
    (changed, all)
}

/// Not the page of a hotel's network that wants a login first.
fn is_list(body: &[u8]) -> bool {
    body.starts_with(b"!") || body.starts_with(b"[Adblock")
}

fn write(path: &Path, bytes: &[u8]) -> bool {
    let new = path.with_extension("new");
    let _ = path.parent().map(std::fs::create_dir_all);
    std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, path)).is_ok()
}

/// The lines of a list that are for a browser like this one. Lists have parts for some blockers only:
/// `!#if env_firefox`, `!#else`, `!#endif`.
pub(crate) fn for_us(text: &str) -> String {
    if !text.contains("!#if") {
        return text.to_owned();
    }
    let holds = |name: &str| matches!(name, "env_chromium" | "ext_ublock");
    let mut out = String::with_capacity(text.len());
    // For each `!#if` around the line whether its part counts.
    let mut open: Vec<bool> = Vec::new();
    for line in text.lines() {
        if let Some(condition) = line.strip_prefix("!#if ") {
            // Each side of an `||` holds if all of its names do.
            let holds = condition.split("||").any(|side| {
                side.split("&&").map(|n| n.trim().trim_matches(['(', ')'])).all(|n| n.strip_prefix('!').map_or_else(|| holds(n), |n| !holds(n)))
            });
            open.push(holds);
        } else if line.starts_with("!#else") {
            if let Some(last) = open.last_mut() {
                *last = !*last;
            }
        } else if line.starts_with("!#endif") {
            open.pop();
        } else if open.iter().all(|&o| o) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_for_other_blockers_are_left_out() {
        let text = "a\n!#if env_firefox\nb\n!#else\nc\n!#if !env_mobile && env_chromium\nd\n!#endif\n!#endif\n!#if (ext_ubol || env_safari)\ne\n!#endif\nf";
        assert_eq!(for_us(text), "a\nc\nd\nf\n");
        assert_eq!(for_us("a\nb"), "a\nb");
    }

    #[test]
    fn rules_kept_by_an_earlier_version_are_read_anew() {
        let dir = std::env::temp_dir().join(format!("nexus-block-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("easylist.txt"), "! Title: x\n||ads.example^\n").unwrap();
        // As 0.2.1 left it: without the browser's own rules.
        std::fs::write(dir.join("rules.dat"), Engine::default().serialize()).unwrap();
        let knows = || {
            let found = kept(&dir).unwrap().url_cosmetic_resources("https://www.youtube.com/");
            found.injected_script.contains("get_watch")
        };
        assert!(knows());
        assert!(!dir.join("rules.dat").exists() && dir.join(ready(OWN)).exists());
        assert!(knows(), "from the file");
        assert_ne!(ready("a"), ready("b"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_page_in_place_of_a_list_is_not_taken() {
        assert!(is_list(b"[Adblock Plus 2.0]\n") && is_list(b"! Title: x\n"));
        assert!(!is_list(b"<!DOCTYPE html>") && !is_list(b""));
    }
}
