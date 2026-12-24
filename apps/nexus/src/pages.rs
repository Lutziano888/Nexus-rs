//! The pages of the browser itself: settings (`lazuli://settings`) and bookmarks (`lazuli://bookmarks`). They are plain HTML
//! without scripts, so they look the same in both designs. What a click there does is in the address of its link, which
//! only counts on such a page ([`Act::of`]); pages of the web cannot link there. Pure, no window.

use nexus_block::Choice;
use nexus_engine::{escape, Search, Url, OWN};

use crate::bookmarks::{Bookmark, Report, Source};

pub const SETTINGS: &str = "lazuli://settings";
pub const BOOKMARKS: &str = "lazuli://bookmarks";

/// The id of the line whose title is being changed.
pub const EDIT: &str = "edit";

const CSS: &str = include_str!("pages.css");

/// Something a click on one of these pages asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Dark or light; `None`: as the system.
    Look(Option<bool>),
    Search(Search),
    /// Whether the bookmarks bar shows.
    Shelf(bool),
    /// Whether advertising is left out.
    LeaveOut(bool),
    /// Advertising is left out on this site again.
    NoException(String),
    /// Pages go by their address.
    Pin(String, bool),
    Remove(String),
    RemoveFolder(String),
    Undo,
    /// Shows a field for the title.
    Edit(String),
    Rename(String, String),
    /// Takes over the bookmarks of the browser with this [`Source::name`].
    Import(String),
    /// Takes over those of a file the user picks.
    ImportFile,
}

impl Act {
    /// What the link to `url` on a page of the browser asks for; `None`: only to go there.
    pub fn of(url: &Url) -> Option<Act> {
        if url.scheme() != OWN {
            return None;
        }
        let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
        let (name, value) = pairs.first()?.clone();
        Some(match (url.host_str()?, name.as_str()) {
            ("settings", "look") => Act::Look(match value.as_str() {
                "dark" => Some(true),
                "light" => Some(false),
                _ => None,
            }),
            ("settings", "search") => Act::Search(Search::named(&value)?),
            ("settings", "shelf") => Act::Shelf(value != "hide"),
            ("settings", "ads") => Act::LeaveOut(value != "show"),
            ("settings", "noexception") => Act::NoException(value),
            ("bookmarks", "pin") => Act::Pin(value, true),
            ("bookmarks", "unpin") => Act::Pin(value, false),
            ("bookmarks", "remove") => Act::Remove(value),
            ("bookmarks", "removefolder") => Act::RemoveFolder(value),
            ("bookmarks", "undo") => Act::Undo,
            ("bookmarks", "edit") => Act::Edit(value),
            ("bookmarks", "rename") => Act::Rename(value, pairs.get(1).filter(|p| p.0 == "title")?.1.clone()),
            ("bookmarks", "import") => Act::Import(value),
            ("bookmarks", "importfile") => Act::ImportFile,
            _ => return None,
        })
    }
}

/// The address that asks for something on `page`, for an attribute.
fn link(page: &str, name: &str, value: &str) -> String {
    let mut url = Url::parse(page).expect("constant URL");
    url.query_pairs_mut().append_pair(name, value);
    escape(url.as_str())
}

fn page(title: &str, notice: &str, body: &str) -> String {
    let notice = if notice.is_empty() { String::new() } else { format!("<p class=notice>{notice}</p>") };
    format!(
        "<!DOCTYPE html><html lang=de><meta charset=utf-8><title>{title}</title><style>{CSS}</style><main><h1>{title}</h1>\
         <nav><a href={SETTINGS}>Einstellungen</a><a href={BOOKMARKS}>Lesezeichen</a></nav>{notice}{body}</main></html>"
    )
}

/// The page with the settings.
pub fn settings(dark: Option<bool>, search: Search, ads: &Choice, shelf: bool) -> String {
    let one = |on: bool, name: &str, value: &str, text: &str| {
        format!("<a{} href=\"{}\">{text}</a>", if on { " class=on" } else { "" }, link(SETTINGS, name, value))
    };
    let looks = [(None, "system", "Wie das System"), (Some(false), "light", "Hell"), (Some(true), "dark", "Dunkel")];
    let looks: String = looks.iter().map(|(d, value, text)| one(*d == dark, "look", value, text)).collect();
    let engines: String = Search::ALL.iter().map(|&s| one(s == search, "search", s.name(), s.name())).collect();
    let leave_out = one(ads.on, "ads", "leaveout", "Weglassen") + &one(!ads.on, "ads", "show", "Zeigen");
    let shelf = one(shelf, "shelf", "show", "Immer") + &one(!shelf, "shelf", "hide", "Nie");
    let except: String = ads
        .except
        .iter()
        .map(|site| format!("<div class=row><span class=page>{}</span><a class=do href=\"{}\">Wieder weglassen</a></div>", escape(site), link(SETTINGS, "noexception", site)))
        .collect();
    let except = if except.is_empty() { except } else { format!("<p class=faint>Auf diesen Seiten wird Werbung gezeigt:</p>{except}") };
    page(
        "Einstellungen",
        "",
        &format!(
            "<section><h2>Aussehen</h2><p class=faint>Gilt für das Fenster und für Seiten, die beides können.</p><div class=choice>{looks}</div></section>\
             <section><h2>Suchmaschine</h2><p class=faint>Für alles, was du in das Adressfeld tippst und keine Adresse ist, und für neue Tabs.</p><div class=choice>{engines}</div></section>\
             <section><h2>Lesezeichenleiste</h2><p class=faint>Zeigt deine Lesezeichen unter dem Adressfeld, sobald es welche gibt. Auch mit Strg + Umschalt + B.</p><div class=choice>{shelf}</div></section>\
             <section><h2>Werbung</h2><p class=faint>Was als Werbung erkannt wird, wird nicht geladen. Fehlt auf einer Seite etwas oder will sie ohne Werbung nicht, \
             kannst du sie dort im Menü mit den drei Punkten wieder zeigen.</p><div class=choice>{leave_out}</div>{except}</section>"
        ),
    )
}

/// The page with the bookmarks. `edit` is the address of the one whose title is being changed.
pub fn bookmarks(list: &[Bookmark], sources: &[Source], edit: Option<&str>, notice: &str) -> String {
    let row = |b: &Bookmark| {
        let url = escape(&b.url);
        if edit == Some(b.url.as_str()) {
            return format!(
                "<form class=row id={EDIT} action={BOOKMARKS}><input type=hidden name=rename value=\"{url}\"><span class=page>\
                 <input name=title value=\"{}\"></span><button>Speichern</button><a class=do href={BOOKMARKS}>Abbrechen</a></form>",
                escape(&b.title)
            );
        }
        let host = Url::parse(&b.url).ok().and_then(|u| nexus_block::site_of(&u)).unwrap_or_default();
        let (pin, pin_text) = if b.pinned { ("unpin", "Lösen") } else { ("pin", "Anpinnen") };
        let act = |name: &str, text: &str| format!("<a class=do href=\"{}\">{text}</a>", link(BOOKMARKS, name, &b.url));
        format!(
            "<div class=row><span class=page><a href=\"{url}\" title=\"{url}\">{}</a><span class=\"host faint\">{}</span></span>{}{}{}</div>",
            escape(&b.title),
            escape(&host),
            act(pin, pin_text),
            act("edit", "Umbenennen"),
            act("remove", "Entfernen"),
        )
    };
    let mut body = String::new();
    let pinned: String = list.iter().filter(|b| b.pinned).map(row).collect();
    if !pinned.is_empty() {
        body += &format!("<section><h2>Angepinnt</h2>{pinned}</section>");
    }
    // The folders in the order in which they first come, those without one before them.
    let mut folders: Vec<&str> = vec![""];
    let mut by_folder: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    for b in list.iter().filter(|b| !b.pinned) {
        if !b.folder.is_empty() && !by_folder.contains_key(b.folder.as_str()) {
            folders.push(&b.folder);
        }
        *by_folder.entry(&b.folder).or_default() += &row(b);
    }
    for folder in folders {
        let Some(rows) = by_folder.get(folder) else { continue };
        let head = match folder {
            "" => String::from("<h2>Lesezeichenleiste</h2>"),
            _ => format!("<div class=head><h2>{}</h2><a class=do href=\"{}\">Ordner entfernen</a></div>", escape(folder), link(BOOKMARKS, "removefolder", folder)),
        };
        body += &format!("<section>{head}{rows}</section>");
    }
    if list.is_empty() {
        body += "<section><h2>Noch keine Lesezeichen</h2><p class=faint>Eine Seite merkst du dir mit Strg + D oder im Menü mit den drei Punkten.</p></section>";
    }
    let from: String = sources.iter().map(|s| format!("<a href=\"{}\">{}</a>", link(BOOKMARKS, "import", &s.name), escape(&s.name))).collect();
    body += &format!(
        "<section><h2>Aus einem anderen Browser übernehmen</h2><p class=faint>Es werden nur Lesezeichen gelesen, keine Passwörter und keine Cookies. \
         Jeder Browser kann seine Lesezeichen auch als HTML-Datei exportieren.</p><div class=choice>{from}<a href=\"{}\">HTML-Datei …</a></div></section>",
        link(BOOKMARKS, "importfile", "1")
    );
    page("Lesezeichen", notice, &body)
}

/// What the page says after an import.
pub fn imported(report: Report) -> String {
    let known = match report.known {
        0 => String::new(),
        n => format!(" {n} {} schon da.", if n == 1 { "war" } else { "waren" }),
    };
    format!("{} Lesezeichen übernommen.{known}", report.added)
}

/// What the page says after something was removed.
pub fn removed(what: &str) -> String {
    format!("{} entfernt. <a href=\"{}\">Rückgängig</a>", escape(what), link(BOOKMARKS, "undo", "1"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nexus_dom::{parse_html, Document, NodeId};

    /// What each link on the page asks for, with its text.
    fn acts(html: &str) -> Vec<(String, Option<Act>)> {
        let doc = parse_html(html);
        let links = doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some("a"));
        links.map(|n| (doc.text_content(n), Act::of(&Url::parse(doc.attr(n, "href").unwrap()).unwrap()))).collect()
    }

    fn act(html: &str, text: &str) -> Act {
        acts(html).into_iter().find(|a| a.0 == text).unwrap_or_else(|| panic!("{text}")).1.unwrap()
    }

    #[test]
    fn a_click_on_a_setting_asks_for_it_and_the_chosen_ones_are_marked() {
        let mut ads = Choice::default();
        ads.except.insert("a.de".into());
        let html = settings(Some(true), Search::Google, &ads, false);
        for (text, want) in [
            ("Wie das System", Act::Look(None)),
            ("Hell", Act::Look(Some(false))),
            ("Dunkel", Act::Look(Some(true))),
            ("Yahoo", Act::Search(Search::Yahoo)),
            ("Weglassen", Act::LeaveOut(true)),
            ("Zeigen", Act::LeaveOut(false)),
            ("Wieder weglassen", Act::NoException("a.de".into())),
            ("Immer", Act::Shelf(true)),
            ("Nie", Act::Shelf(false)),
        ] {
            assert_eq!(act(&html, text), want);
        }
        let doc = parse_html(&html);
        let on: Vec<_> = doc.descendants(doc.root()).filter(|&n| doc.attr(n, "class") == Some("on")).map(|n| doc.text_content(n)).collect();
        assert_eq!(on, ["Dunkel", "Google", "Nie", "Weglassen"]);
    }

    #[test]
    fn only_addresses_of_the_browser_ask_for_something() {
        let of = |url: &str| Act::of(&Url::parse(url).unwrap());
        assert_eq!(of("https://settings/?look=dark"), None);
        assert_eq!(of("lazuli://settings"), None);
        assert_eq!(of("lazuli://settings?search=else"), None);
        assert_eq!(of("lazuli://bookmarks?look=dark"), None);
        assert_eq!(of("lazuli://bookmarks?rename=https://a.de/"), None);
        assert_eq!(of("lazuli://bookmarks?rename=https%3A%2F%2Fa.de%2F&title=A+%26"), Some(Act::Rename("https://a.de/".into(), "A &".into())));
    }

    fn find(doc: &Document, name: &str) -> Vec<NodeId> {
        doc.descendants(doc.root()).filter(|&n| doc.local_name(n) == Some(name)).collect()
    }

    #[test]
    fn bookmarks_are_listed_by_folder_and_their_names_are_only_text() {
        let url = "https://a.de/?x=\"1\"&y=<b>";
        let one = |title: &str, url: &str, folder: &str, pinned| Bookmark { title: title.into(), url: url.into(), folder: folder.into(), pinned };
        let list = [
            one("<script>x</script>", url, "", false),
            one("in", "https://b.de/", "F & G", false),
            one("up", "https://c.de/", "F & G", true),
            one("last", "https://d.de/", "", false),
        ];
        let html = bookmarks(&list, &[Source { name: "Brave (Profile 1)".into(), file: "x".into() }], None, &removed("„<i>“"));
        let doc = parse_html(&html);
        assert!(find(&doc, "script").is_empty() && find(&doc, "i").is_empty() && find(&doc, "form").is_empty());
        let heads: Vec<_> = find(&doc, "h2").into_iter().map(|n| doc.text_content(n)).collect();
        assert_eq!(heads, ["Angepinnt", "Lesezeichenleiste", "F & G", "Aus einem anderen Browser übernehmen"]);
        let names: Vec<_> = acts(&html).into_iter().filter(|a| a.1.is_none()).map(|a| a.0).collect();
        assert_eq!(names, ["Einstellungen", "Lesezeichen", "up", "<script>x</script>", "last", "in"]);
        assert_eq!(act(&html, "Lösen"), Act::Pin("https://c.de/".into(), false));
        assert_eq!(act(&html, "Anpinnen"), Act::Pin(url.into(), true));
        assert_eq!(act(&html, "Ordner entfernen"), Act::RemoveFolder("F & G".into()));
        assert_eq!(act(&html, "Brave (Profile 1)"), Act::Import("Brave (Profile 1)".into()));
        assert_eq!(act(&html, "HTML-Datei …"), Act::ImportFile);
        assert_eq!(act(&html, "Rückgängig"), Act::Undo);
        // The one being renamed is a form.
        let html = bookmarks(&list, &[], Some(url), "");
        let doc = parse_html(&html);
        assert_eq!(find(&doc, "form").len(), 1);
        let values: Vec<_> = find(&doc, "input").into_iter().map(|n| doc.attr(n, "value").unwrap().to_owned()).collect();
        assert_eq!(values, [url, "<script>x</script>"]);
    }

    #[test]
    fn what_a_click_did_is_said_where_the_user_is() {
        let one = |i: u32| Bookmark { title: format!("{i}"), url: format!("https://a.de/{i}"), folder: String::new(), pinned: false };
        let list: Vec<_> = (0..60).map(one).collect();
        let html = bookmarks(&list, &[], None, "said");
        let device = nexus_css::Device { width: 800.0, height: 400.0, scale: 1.0, dark: false };
        let mut fonts = crate::tests::test_fonts();
        let mut page = nexus_engine::Page::load(html.as_bytes(), None, None, &nexus_engine::NoLoader, &device);
        page.layout(&mut fonts);
        page.paint(&fonts);
        // The buttons that take over from another browser are at the very end of the page.
        let end = page.content_height() - device.height;
        let mut seen = (0..40).filter_map(|y| page.element_at_scrolled(400.0, end + y as f32, end, device.height));
        assert!(seen.any(|n| page.doc.attr(n, "class") == Some("notice")));
    }

    #[test]
    fn a_page_without_bookmarks_says_how_to_make_one() {
        assert!(bookmarks(&[], &[], None, "").contains("Strg + D"));
    }
}
