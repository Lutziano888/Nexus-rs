//! Updates of the installed program. They come from the releases of the project on GitHub: a release exists only for a
//! commit that was given a version tag, so ordinary commits are no updates. A release carries the installer and
//! [`INFO`], a small text that names its version and the SHA-256 of the installer.
//!
//! Nothing is asked for by itself: only when the user looks for updates, and with a client of its own, without cookies.

use std::path::{Path, PathBuf};
use std::time::Duration;

use nexus_engine::Url;
use nexus_net::{Client, Limits, NetError};

/// The version of this program: the one it was released as, else that of the source.
pub const VERSION: &str = match option_env!("NEXUS_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

/// Where the files of the newest release are (`NEXUS_UPDATE_URL` replaces it, for tests).
const SOURCE: &str = "https://github.com/Lutziano888/Nexus-rs/releases/latest/download/";
const INFO: &str = "update.txt";
const SETUP: &str = "Lazuli-Setup.exe";
const MAX_INFO: u64 = 16 << 10;
const MAX_SETUP: u64 = 400 << 20;
/// Written by the installer next to the program.
const UNINSTALLER: &str = "unins000.exe";

/// A version that can be installed.
#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    sha256: [u8; 32],
}

/// How far the search for an update is.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// This program was not installed, so there is nothing to update.
    NotInstalled,
    Idle,
    Searching,
    UpToDate,
    Found(Release),
    Loading,
    Failed(String),
}

/// What a thread that worked for the updater reports.
pub enum Done {
    Searched(Result<Option<Release>, String>),
    Loaded(Result<PathBuf, String>),
}

/// Whether the program `exe` was put there by the installer.
fn installed(exe: &Path) -> bool {
    exe.with_file_name(UNINSTALLER).is_file()
}

impl State {
    pub fn new() -> State {
        let here = std::env::current_exe().is_ok_and(|exe| installed(&exe));
        if here { State::Idle } else { State::NotInstalled }
    }

    /// What the menu says, and whether a click on it does something.
    pub fn label(&self) -> (String, bool) {
        match self {
            State::NotInstalled => ("Updates nur in der installierten App".to_owned(), false),
            State::Idle => ("Nach Updates suchen".to_owned(), true),
            State::Searching => ("Suche nach Updates …".to_owned(), false),
            State::UpToDate => ("Lazuli ist aktuell".to_owned(), true),
            State::Found(r) => (format!("Version {} installieren (Neustart)", r.version), true),
            State::Loading => ("Update wird geladen …".to_owned(), false),
            State::Failed(why) => (why.clone(), true),
        }
    }
}

/// `1.2.3` as numbers; `None` for anything else.
fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut parts = version.split('.');
    let mut next = || parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?.parse().ok();
    let v = [next()?, next()?, next()?];
    parts.next().is_none().then_some(v)
}

/// The release that `text` (an [`INFO`] file: `version 1.2.3` and `sha256 <hex>`, a line each) describes.
fn parse_info(text: &str) -> Option<Release> {
    let field = |name: &str| text.lines().find_map(|l| l.trim().strip_prefix(name)?.strip_prefix(' ')).map(str::trim);
    let version = field("version")?;
    numbers(version)?;
    let hex = field("sha256").filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let mut sha256 = [0; 32];
    for (i, byte) in sha256.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(Release { version: version.to_owned(), sha256 })
}

/// The address the files of the newest release start with.
pub fn source() -> Option<Url> {
    Url::parse(&std::env::var("NEXUS_UPDATE_URL").unwrap_or_else(|_| SOURCE.to_owned())).ok()
}

/// A client for the updater: no cookies, and time enough for the installer on a slow line.
pub fn client() -> Client {
    Client::with_limits(Limits { total: Duration::from_secs(20 * 60), ..Limits::default() })
}

fn get(client: &Client, source: &Url, file: &str, max: u64) -> Result<Vec<u8>, NetError> {
    let url = source.join(file).unwrap_or_else(|_| source.clone());
    client.fetch_media(&url, max).map(|(body, _)| body)
}

/// Looks whether there is a release newer than `current`.
pub fn search(client: &Client, source: &Url, current: &str) -> Result<Option<Release>, String> {
    let info = match get(client, source, INFO, MAX_INFO) {
        Ok(info) => info,
        // Nothing has been released yet.
        Err(e) if e.detail == "status 404" => return Ok(None),
        Err(e) => return Err(e.message().to_owned()),
    };
    let release = parse_info(&String::from_utf8_lossy(&info)).ok_or("Die Angaben zum Update sind fehlerhaft.")?;
    Ok((numbers(&release.version) > numbers(current)).then_some(release))
}

/// Downloads the installer of `release` into `dir`; one that is not exactly the released one is not kept.
pub fn load(client: &Client, source: &Url, release: &Release, dir: &Path) -> Result<PathBuf, String> {
    let setup = get(client, source, SETUP, MAX_SETUP).map_err(|e| e.message().to_owned())?;
    if ring::digest::digest(&ring::digest::SHA256, &setup).as_ref() != release.sha256 {
        return Err("Das Update kam beschädigt an.".to_owned());
    }
    let path = dir.join(SETUP);
    let write = || {
        std::fs::create_dir_all(dir)?;
        std::fs::write(&path, &setup)
    };
    write().map_err(|_| "Das Update kann nicht gespeichert werden.".to_owned())?;
    Ok(path)
}

/// Starts the installer, which replaces this program (it has to end now) and starts the new one.
pub fn install(setup: &Path) -> Result<(), String> {
    let started = std::process::Command::new(setup).args(["/SILENT", "/NORESTART"]).spawn();
    started.map(drop).map_err(|_| "Das Update kann nicht gestartet werden.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_net::{Reply, TestServer};

    /// SHA-256 of "abc" (FIPS 180-2).
    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// A server with a release `version` whose installer is `setup`.
    fn release(version: &str, setup: &'static str) -> TestServer {
        let info = format!("version {version}\r\nsha256 {ABC}\r\n");
        TestServer::start(move |r| {
            let (status, body) = match r.path.as_str() {
                "/new/update.txt" => (200, info.clone().into_bytes()),
                "/new/Lazuli-Setup.exe" => (200, setup.as_bytes().to_vec()),
                _ => (404, Vec::new()),
            };
            Reply::Normal { status, headers: Vec::new(), body }
        })
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        assert!(numbers("1.0.0") > numbers("0.99.99"));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "v1.2.3", "1..3", "+1.2.3", "1.2.99999999999"] {
            assert_eq!(numbers(bad), None, "{bad}");
        }
        assert!(numbers(VERSION).is_some());
    }

    #[test]
    fn only_a_newer_release_is_an_update() {
        let server = release("0.10.0", "abc");
        let (client, source) = (client(), server.url("/new/"));
        let found = |current: &str| search(&client, &source, current).map(|r| r.map(|r| r.version));
        assert_eq!(found("0.9.0"), Ok(Some("0.10.0".to_owned())));
        assert_eq!(found("0.10.0"), Ok(None));
        assert_eq!(found("0.11.0"), Ok(None), "never back to an older one");
        // Without any release there is no update, and that is no error.
        assert_eq!(search(&client, &server.url("/none/"), "0.1.0"), Ok(None));
    }

    #[test]
    fn a_damaged_description_is_an_error() {
        for bad in ["", "version 1.2.3", "version 1.2\nsha256 00", "sha256 zz\nversion 1.2.3"] {
            assert_eq!(parse_info(bad), None, "{bad}");
        }
        let bad = format!("version 1.2.3\nsha256 {}é", &ABC[..62]);
        assert_eq!(parse_info(&bad), None);
    }

    #[test]
    fn only_the_released_installer_is_kept() {
        let dir = std::env::temp_dir().join(format!("nexus-update-test-{}", std::process::id()));
        let client = client();
        for (setup, ok) in [("abd", false), ("abc", true)] {
            let server = release("9.0.0", setup);
            let source = server.url("/new/");
            let found = search(&client, &source, "1.0.0").expect("answer").expect("newer");
            let loaded = load(&client, &source, &found, &dir);
            assert_eq!(loaded.is_ok(), ok, "{setup}: {loaded:?}");
            assert_eq!(dir.join(SETUP).exists(), ok, "{setup}");
        }
        assert_eq!(std::fs::read(dir.join(SETUP)).expect("installer"), b"abc");
        std::fs::remove_dir_all(&dir).expect("own directory");
    }

    #[test]
    fn a_program_is_installed_when_its_uninstaller_is_there() {
        let dir = std::env::temp_dir().join(format!("nexus-installed-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("directory");
        let exe = dir.join("nexus.exe");
        assert!(!installed(&exe));
        std::fs::write(dir.join(UNINSTALLER), b"").expect("file");
        assert!(installed(&exe));
        std::fs::remove_dir_all(&dir).expect("own directory");
    }
}
