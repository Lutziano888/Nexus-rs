//! The pages the user wants to find again: a list kept in one file of the browser's data, and taking over that of another
//! browser. Pure but for the files; nothing here knows the window.

use std::path::{Path, PathBuf};

use nexus_dom::{Document, NodeId};
use nexus_engine::Url;
use serde_json::{json, Value};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    /// The folder it is in, those around it before it (`A / B`); empty for none.
    pub folder: String,
    pub pinned: bool,
}

/// What stands in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Page(Bookmark),
    /// Its name, and its [`Bookmark::folder`].
    Folder { name: String, path: String },
}

/// What stands in `folder` itself, in its order; `""` is the bar, where what is pinned comes first.
pub fn inside(list: &[Bookmark], folder: &str) -> Vec<Entry> {
    let bar = folder.is_empty();
    let mut out: Vec<Entry> = list.iter().filter(|b| bar && b.pinned).cloned().map(Entry::Page).collect();
    let mut seen = std::collections::HashSet::new();
    for b in list {
        if b.folder == folder {
            if !(bar && b.pinned) {
                out.push(Entry::Page(b.clone()));
            }
            continue;
        }
        let deeper = if bar { Some(b.folder.as_str()) } else { b.folder.strip_prefix(folder).and_then(|rest| rest.strip_prefix(BETWEEN)) };
        let Some(name) = deeper.and_then(|d| d.split(BETWEEN).next()) else { continue };
        if seen.insert(name) {
            let path = if bar { name.to_owned() } else { format!("{folder}{BETWEEN}{name}") };
            out.push(Entry::Folder { name: name.to_owned(), path });
        }
    }
    out
}

/// What an import did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub added: usize,
    /// Were there before.
    pub known: usize,
}

/// The list. Another window may change it too, so it is read again before each change.
pub struct Bookmarks {
    file: Option<PathBuf>,
    list: Vec<Bookmark>,
    /// What was removed last, with its places.
    removed: Vec<(usize, Bookmark)>,
    version: u64,
}

impl Bookmarks {
    /// The list in `file`; without one it is gone when the window closes.
    pub fn open(file: Option<PathBuf>) -> Bookmarks {
        let mut all = Bookmarks { file, list: Vec::new(), removed: Vec::new(), version: 0 };
        all.read();
        all
    }

    pub fn list(&self) -> &[Bookmark] {
        &self.list
    }

    /// Another number after each change.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn holds(&self, url: &str) -> bool {
        self.list.iter().any(|b| b.url == url)
    }

    #[cfg(test)]
    fn can_undo(&self) -> bool {
        !self.removed.is_empty()
    }

    /// Takes over what another window changed.
    pub fn read(&mut self) {
        let Some(file) = &self.file else { return };
        match std::fs::read(file) {
            Ok(bytes) => match parse(&bytes) {
                Some(list) if list != self.list => {
                    self.list = list;
                    self.version += 1;
                }
                Some(_) => {}
                // The next change would write over it: whatever is in there stays beside it.
                None => _ = std::fs::rename(file, file.with_extension("broken")),
            },
            // Not there (yet), or somebody has it open.
            Err(_) => {}
        }
    }

    fn change<R>(&mut self, f: impl FnOnce(&mut Vec<Bookmark>) -> R) -> R {
        self.read();
        let r = f(&mut self.list);
        self.version += 1;
        if let Some(file) = &self.file {
            let new = file.with_extension("new");
            let _ = file.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(&new, text(&self.list)).and_then(|()| std::fs::rename(&new, file));
        }
        r
    }

    /// Remembers a page; one that is there already stays as it is.
    pub fn add(&mut self, title: &str, url: &str) {
        let new = Bookmark { title: title_for(title, url), url: url.to_owned(), ..Bookmark::default() };
        self.change(|list| {
            if !list.iter().any(|b| b.url == new.url) {
                list.push(new);
            }
        });
    }

    pub fn remove(&mut self, url: &str) {
        self.remove_where(|b| b.url == url);
    }

    /// Removes a folder with all in it, those in it included.
    pub fn remove_folder(&mut self, folder: &str) {
        self.remove_where(|b| b.folder == folder || b.folder.strip_prefix(folder).is_some_and(|rest| rest.starts_with(BETWEEN)));
    }

    fn remove_where(&mut self, gone: impl Fn(&Bookmark) -> bool) {
        let removed = self.change(|list| {
            let removed: Vec<_> = list.iter().cloned().enumerate().filter(|(_, b)| gone(b)).collect();
            list.retain(|b| !gone(b));
            removed
        });
        if !removed.is_empty() {
            self.removed = removed;
        }
    }

    /// Brings back what was removed last.
    pub fn undo(&mut self) {
        let removed = std::mem::take(&mut self.removed);
        self.change(|list| {
            for (i, b) in removed {
                if !list.iter().any(|have| have.url == b.url) {
                    list.insert(i.min(list.len()), b);
                }
            }
        });
    }

    pub fn pin(&mut self, url: &str, on: bool) {
        self.change(|list| list.iter_mut().filter(|b| b.url == url).for_each(|b| b.pinned = on));
    }

    pub fn rename(&mut self, url: &str, title: &str) {
        let title = title_for(title, url);
        self.change(|list| list.iter_mut().filter(|b| b.url == url).for_each(|b| b.title.clone_from(&title)));
    }

    /// Takes over the bookmarks of another browser; pages that are there already stay as they are.
    pub fn import(&mut self, new: Vec<Bookmark>) -> Report {
        self.change(|list| {
            let mut have: std::collections::HashSet<String> = list.iter().map(|b| b.url.clone()).collect();
            let mut report = Report::default();
            for b in new {
                if have.insert(b.url.clone()) {
                    list.push(b);
                    report.added += 1;
                } else {
                    report.known += 1;
                }
            }
            report
        })
    }
}

/// What stands between the names of folders.
const BETWEEN: &str = " / ";

/// Of the file. Before 2 the bar of another browser was taken over as a folder of its own with one of the names [`BARS`].
const VERSION: u64 = 2;
const BARS: [&str; 7] = ["Lesezeichenleiste", "Favoritenleiste", "Lesezeichen", "Bookmarks bar", "Bookmarks Bar", "Favorites bar", "Bookmarks"];

fn title_for(title: &str, url: &str) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() { url.to_owned() } else { title }
}

fn parse(bytes: &[u8]) -> Option<Vec<Bookmark>> {
    let all: Value = serde_json::from_slice(bytes).ok()?;
    let text = |b: &Value, key: &str| b[key].as_str().unwrap_or_default().to_owned();
    let one = |b: &Value| Bookmark { title: text(b, "title"), url: text(b, "url"), folder: text(b, "folder"), pinned: b["pinned"] == true };
    let mut list: Vec<Bookmark> = all["bookmarks"].as_array()?.iter().map(one).filter(|b| of_the_web(&b.url)).collect();
    if all["version"].as_u64().is_none_or(|v| v < VERSION) {
        for b in &mut list {
            let (first, rest) = b.folder.split_once(BETWEEN).unwrap_or((&b.folder, ""));
            if BARS.contains(&first) {
                b.folder = rest.to_owned();
            }
        }
    }
    Some(list)
}

fn text(list: &[Bookmark]) -> String {
    let one = |b: &Bookmark| json!({ "title": b.title, "url": b.url, "folder": b.folder, "pinned": b.pinned });
    format!("{:#}\n", json!({ "version": VERSION, "bookmarks": list.iter().map(one).collect::<Vec<_>>() }))
}

/// Pages of the web only: other browsers also keep scripts (`javascript:`) and pages of their own there.
pub fn of_the_web(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| matches!(u.scheme(), "http" | "https"))
}

fn found(title: &str, url: &str, path: &[String]) -> Option<Bookmark> {
    let url = of_the_web(url).then(|| Url::parse(url).ok()).flatten()?;
    Some(Bookmark { title: title_for(title, url.as_str()), url: url.into(), folder: path.join(BETWEEN), pinned: false })
}

/// The bookmarks of another browser on this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    /// `Brave`, or `Brave (Profile 1)` if it has several.
    pub name: String,
    pub file: PathBuf,
}

/// Browsers that keep their bookmarks the way Chromium does, and the folder with their profiles below that of the user's
/// programs: on Windows, elsewhere.
const BROWSERS: [(&str, &str, &str); 6] = [
    ("Brave", "BraveSoftware/Brave-Browser/User Data", "BraveSoftware/Brave-Browser"),
    ("Chrome", "Google/Chrome/User Data", "google-chrome"),
    ("Edge", "Microsoft/Edge/User Data", "microsoft-edge"),
    ("Vivaldi", "Vivaldi/User Data", "vivaldi"),
    ("Opera", "Opera Software/Opera Stable", "opera"),
    ("Chromium", "Chromium/User Data", "chromium"),
];

/// The browsers on this computer that have bookmarks. Only looks for the files.
pub fn sources() -> Vec<Source> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let dirs: Vec<PathBuf> = match cfg!(windows) {
        true => ["LOCALAPPDATA", "APPDATA"].into_iter().filter_map(var).collect(),
        false => var("XDG_CONFIG_HOME").or_else(|| var("HOME").map(|h| h.join(".config"))).into_iter().collect(),
    };
    dirs.iter().flat_map(|d| sources_in(d, cfg!(windows))).collect()
}

fn sources_in(dir: &Path, windows: bool) -> Vec<Source> {
    let mut all = Vec::new();
    for (name, there, elsewhere) in BROWSERS {
        let data = dir.join(if windows { there } else { elsewhere });
        // Opera keeps them in the folder itself.
        let mut profiles: Vec<(String, PathBuf)> = vec![(String::new(), data.join("Bookmarks"))];
        let inside = std::fs::read_dir(&data).into_iter().flatten().flatten();
        profiles.extend(inside.map(|e| (e.file_name().to_string_lossy().into_owned(), e.path().join("Bookmarks"))));
        profiles.retain(|(_, file)| file.is_file());
        profiles.sort();
        let several = profiles.len() > 1;
        all.extend(profiles.into_iter().map(|(profile, file)| {
            let name = if several && !profile.is_empty() { format!("{name} ({profile})") } else { name.to_owned() };
            Source { name, file }
        }));
    }
    all
}

/// The bookmarks in the file `bytes`: Chromium's own (JSON), or what every browser exports (HTML). `None` if it is neither.
pub fn read_foreign(bytes: &[u8]) -> Option<Vec<Bookmark>> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(all) => chromium(&all),
        Err(_) => exported(bytes),
    }
}

fn chromium(all: &Value) -> Option<Vec<Bookmark>> {
    let roots = all["roots"].as_object()?;
    let mut out = Vec::new();
    // The bar comes first, and what is on it is on ours; then what is not on it, then that of the phone.
    for child in roots.get("bookmark_bar").and_then(|bar| bar["children"].as_array()).into_iter().flatten() {
        chromium_node(child, &mut Vec::new(), &mut out);
    }
    for root in ["other", "synced"].iter().filter_map(|name| roots.get(*name)) {
        chromium_node(root, &mut Vec::new(), &mut out);
    }
    Some(out)
}

fn chromium_node(node: &Value, path: &mut Vec<String>, out: &mut Vec<Bookmark>) {
    let name = node["name"].as_str().unwrap_or_default();
    if let Some(url) = node["url"].as_str() {
        out.extend(found(name, url, path));
        return;
    }
    path.push(title_for(name, "Ordner"));
    for child in node["children"].as_array().into_iter().flatten() {
        chromium_node(child, path, out);
    }
    path.pop();
}

/// `<DL>` lists of `<A HREF>`; the name of a list stands before it in an `<H3>`.
fn exported(bytes: &[u8]) -> Option<Vec<Bookmark>> {
    let doc = nexus_dom::parse_html_bytes(bytes, None);
    let is_export = doc.descendants(doc.root()).any(|n| doc.local_name(n) == Some("dl"));
    if !is_export {
        return None;
    }
    let mut out = Vec::new();
    exported_node(&doc, doc.root(), &mut Vec::new(), &mut None, &mut out);
    Some(out)
}

fn exported_node(doc: &Document, node: NodeId, path: &mut Vec<String>, name: &mut Option<String>, out: &mut Vec<Bookmark>) {
    for child in doc.children(node) {
        match doc.local_name(child) {
            // What is on the bar there is on ours.
            Some("h3") if doc.attr(child, "personal_toolbar_folder").is_some() => *name = None,
            Some("h3") => *name = Some(title_for(&doc.text_content(child), "Ordner")),
            Some("a") => out.extend(found(&doc.text_content(child), doc.attr(child, "href").unwrap_or_default(), path)),
            Some("dl") => {
                let inside = name.take();
                let named = inside.is_some();
                path.extend(inside);
                exported_node(doc, child, path, &mut None, out);
                if named {
                    path.pop();
                }
            }
            _ => exported_node(doc, child, path, name, out),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nexus-bookmarks-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn urls(all: &Bookmarks) -> Vec<&str> {
        all.list().iter().map(|b| b.url.as_str()).collect()
    }

    fn entry(title: &str, url: &str, folder: &str) -> Bookmark {
        Bookmark { title: title.into(), url: url.into(), folder: folder.into(), pinned: false }
    }

    #[test]
    fn the_list_is_kept_in_its_file() {
        let file = dir("kept").join("sub/bookmarks.json");
        let mut all = Bookmarks::open(Some(file.clone()));
        all.add(" Größe \"1\"\n ", "https://a.de/");
        all.add("", "https://b.de/");
        all.add("again", "https://a.de/");
        all.pin("https://b.de/", true);
        all.rename("https://b.de/", "B");
        let again = Bookmarks::open(Some(file));
        assert_eq!(again.list(), all.list());
        assert_eq!(again.list(), [entry("Größe \"1\"", "https://a.de/", ""), Bookmark { pinned: true, ..entry("B", "https://b.de/", "") }]);
        assert!(again.holds("https://a.de/") && !again.holds("https://a.de"));
    }

    #[test]
    fn two_windows_do_not_undo_each_other() {
        let file = dir("two").join("bookmarks.json");
        let (mut one, mut two) = (Bookmarks::open(Some(file.clone())), Bookmarks::open(Some(file)));
        one.add("a", "https://a.de/");
        two.add("b", "https://b.de/");
        one.add("c", "https://c.de/");
        assert_eq!(urls(&one), ["https://a.de/", "https://b.de/", "https://c.de/"]);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_written_over() {
        let dir = dir("broken");
        let file = dir.join("bookmarks.json");
        std::fs::write(&file, "{\"bookmarks\": [").unwrap();
        let mut all = Bookmarks::open(Some(file));
        all.add("a", "https://a.de/");
        assert_eq!(std::fs::read_to_string(dir.join("bookmarks.broken")).unwrap(), "{\"bookmarks\": [");
        assert_eq!(urls(&all), ["https://a.de/"]);
    }

    #[test]
    fn what_was_removed_comes_back_to_its_place() {
        let mut all = Bookmarks::open(None);
        let list = ["1", "2", "3"].map(|n| entry(n, &format!("https://{n}.de/"), ""));
        let inner = [entry("x", "https://x.de/", "A"), entry("y", "https://y.de/", "A / B"), entry("z", "https://z.de/", "AB")];
        all.import(list.into_iter().chain(inner).collect());
        let before = all.list().to_vec();
        assert!(!all.can_undo());
        all.remove("https://2.de/");
        assert_eq!(all.list().len(), 5);
        all.undo();
        assert_eq!(all.list(), before);
        assert!(!all.can_undo());
        all.remove_folder("A");
        assert_eq!(urls(&all), ["https://1.de/", "https://2.de/", "https://3.de/", "https://z.de/"]);
        all.undo();
        assert_eq!(all.list(), before);
    }

    const CHROMIUM: &str = r#"{ "checksum": "0", "roots": {
        "other": { "children": [ { "name": "O", "type": "url", "url": "http://o.de" } ], "name": "Weitere", "type": "folder" },
        "bookmark_bar": { "name": "Leiste", "type": "folder", "children": [
            { "name": "A", "type": "url", "url": "https://a.de/x?y=1#z", "meta_info": { "power_bookmark_meta": "" } },
            { "name": "F", "type": "folder", "children": [ { "name": "", "type": "url", "url": "https://b.de/" }, { "name": "S", "type": "url", "url": "javascript:alert(1)" } ] },
            { "name": "E", "type": "url", "url": "chrome://settings/" } ] },
        "synced": { "children": [], "name": "Mobil", "type": "folder" } }, "version": 1 }"#;

    #[test]
    fn chromiums_file_is_read() {
        let want = [entry("A", "https://a.de/x?y=1#z", ""), entry("https://b.de/", "https://b.de/", "F"), entry("O", "http://o.de/", "Weitere")];
        assert_eq!(read_foreign(CHROMIUM.as_bytes()).unwrap(), want);
        assert_eq!(read_foreign(b"{\"a\": 1}"), None);
        assert_eq!(read_foreign(b"[]"), None);
    }

    #[test]
    fn an_exported_file_is_read() {
        let html = "<!DOCTYPE NETSCAPE-Bookmark-file-1>\n<!-- x -->\n<META HTTP-EQUIV=\"Content-Type\" CONTENT=\"text/html; charset=UTF-8\">\n<TITLE>Bookmarks</TITLE>\n<H1>Bookmarks</H1>\n<DL><p>\n\
            <DT><H3 ADD_DATE=\"1\" PERSONAL_TOOLBAR_FOLDER=\"true\">Leiste</H3>\n<DL><p>\n<DT><A HREF=\"https://a.de/?a=1&amp;b=2\" ICON=\"data:x\">Ä &amp; B</A>\n\
            <DT><H3>F</H3>\n<DL><p>\n<DT><A HREF=\"https://b.de/\">b</A>\n</DL><p>\n<DT><H3>Leer</H3>\n<DL><p>\n</DL><p>\n<DT><A HREF=\"https://c.de/\">c</A>\n</DL><p>\n\
            <DT><A HREF=\"javascript:x()\">s</A>\n<DT><A HREF=\"https://d.de/\">d</A>\n</DL><p>\n";
        let want = [entry("Ä & B", "https://a.de/?a=1&b=2", ""), entry("b", "https://b.de/", "F"), entry("c", "https://c.de/", ""), entry("d", "https://d.de/", "")];
        assert_eq!(read_foreign(html.as_bytes()).unwrap(), want);
        assert_eq!(read_foreign(b"<p>something else"), None);
    }

    #[test]
    fn what_an_older_version_took_over_moves_to_the_bar_once() {
        let file = dir("older").join("bookmarks.json");
        let one = |n: &str, folder: &str| format!(r#"{{"title": "{n}", "url": "https://{n}.de/", "folder": "{folder}", "pinned": false}}"#);
        let old = [one("a", "Lesezeichenleiste"), one("b", "Lesezeichen / F"), one("c", "Weitere Lesezeichen"), one("d", "Lesezeichenliste / G")].join(",");
        std::fs::write(&file, format!(r#"{{"bookmarks": [{old}]}}"#)).unwrap();
        let mut all = Bookmarks::open(Some(file.clone()));
        let folders = |all: &Bookmarks| all.list().iter().map(|b| b.folder.clone()).collect::<Vec<_>>();
        assert_eq!(folders(&all), ["", "F", "Weitere Lesezeichen", "Lesezeichenliste / G"]);
        // From now on the user may have a folder of that name.
        all.import(vec![entry("e", "https://e.de/", "Lesezeichen / F")]);
        assert_eq!(folders(&Bookmarks::open(Some(file)))[4], "Lesezeichen / F");
    }

    #[test]
    fn a_folder_holds_its_pages_and_folders_in_their_order() {
        let list = [
            entry("a", "https://a.de/", ""),
            entry("b", "https://b.de/", "F / G"),
            entry("c", "https://c.de/", ""),
            entry("d", "https://d.de/", "F"),
            entry("e", "https://e.de/", "FF"),
            Bookmark { pinned: true, ..entry("p", "https://p.de/", "F") },
        ];
        let names = |folder: &str| {
            let of = |e: Entry| match e {
                Entry::Page(b) => b.title,
                Entry::Folder { name, path } => format!("{name}={path}"),
            };
            inside(&list, folder).into_iter().map(of).collect::<Vec<_>>()
        };
        // What is pinned comes first on the bar, and stays in its folder.
        assert_eq!(names(""), ["p", "a", "F=F", "c", "FF=FF"]);
        assert_eq!(names("F"), ["G=F / G", "d", "p"]);
        assert_eq!(names("F / G"), ["b"]);
        assert!(names("G").is_empty());
    }

    #[test]
    fn a_change_is_noticed() {
        let mut all = Bookmarks::open(None);
        let before = all.version();
        all.add("a", "https://a.de/");
        assert_ne!(all.version(), before);
    }

    #[test]
    fn an_import_leaves_alone_what_is_there() {
        let mut all = Bookmarks::open(None);
        all.add("mine", "https://b.de/");
        let new = read_foreign(CHROMIUM.as_bytes()).unwrap();
        assert_eq!(all.import(new.clone()), Report { added: 2, known: 1 });
        assert_eq!(all.import(new), Report { added: 0, known: 3 });
        assert_eq!(all.list()[0], entry("mine", "https://b.de/", ""));
    }

    #[test]
    fn the_browsers_of_this_computer_are_found_by_their_files() {
        let dir = dir("sources");
        for file in ["Google/Chrome/User Data/Default/Bookmarks", "Google/Chrome/User Data/Profile 1/Bookmarks", "Microsoft/Edge/User Data/Default/Bookmarks", "Opera Software/Opera Stable/Bookmarks", "Google/Chrome/User Data/Default/Login Data"] {
            let file = dir.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "{}").unwrap();
        }
        std::fs::create_dir_all(dir.join("BraveSoftware/Brave-Browser/User Data/Default")).unwrap();
        let names: Vec<_> = sources_in(&dir, true).into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["Chrome (Default)", "Chrome (Profile 1)", "Edge", "Opera"]);
        assert!(sources_in(&dir.join("none"), true).is_empty());
    }
}
