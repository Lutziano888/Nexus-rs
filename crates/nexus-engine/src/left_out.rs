//! What a page gets from the [`nexus_net::Gate`] of its client, which leaves advertising out: a stylesheet that hides
//! elements and a script that runs before those of the page. Rules about classes and ids are only asked for once an
//! element has such a name: there are ten thousands of them, and a page uses a handful.

use std::collections::HashSet;

use nexus_css::{parse_stylesheet, Origin, Stylesheet};
use nexus_dom::{Change, Document, NodeId};
use nexus_net::Client;

/// Set on a frame whose document was not loaded: it takes no room (see the stylesheet of the browser).
pub(crate) const BLOCKED: &str = "data-nexus-blocked";

#[derive(Default)]
pub(crate) struct LeftOut {
    client: Option<Client>,
    /// Last in the cascade, and as strong as the browser's own.
    pub(crate) sheets: Vec<Stylesheet>,
    pub(crate) script: String,
    /// Classes (`.a`) and ids (`#a`) that were asked about already; `None` if names do not matter here.
    seen: Option<HashSet<String>>,
}

fn sheet(css: &str) -> Option<Stylesheet> {
    (!css.is_empty()).then(|| parse_stylesheet(css, Origin::UserAgent))
}

impl LeftOut {
    pub(crate) fn new(client: Option<Client>, doc: &Document) -> LeftOut {
        let Some(client) = client else { return LeftOut::default() };
        let extras = client.extras();
        let seen = extras.by_name.then(HashSet::new);
        let mut out = LeftOut { client: Some(client), sheets: sheet(&extras.css).into_iter().collect(), script: extras.script, seen };
        out.look(doc, None);
        out
    }

    /// Asks about the names that came with `changes` (`None`: any part of the document may be new). True if there are new
    /// sheets.
    pub(crate) fn look(&mut self, doc: &Document, changes: Option<&[Change]>) -> bool {
        let (Some(client), Some(seen)) = (&self.client, &mut self.seen) else { return false };
        let mut new = Vec::new();
        let mut names = |n: NodeId| {
            let id = doc.attr(n, "id").map(|id| ('#', id));
            let classes = doc.attr(n, "class").into_iter().flat_map(str::split_ascii_whitespace).map(|c| ('.', c));
            for (kind, name) in id.into_iter().chain(classes) {
                let key = format!("{kind}{name}");
                if !seen.contains(&key) {
                    seen.insert(key.clone());
                    new.push(key);
                }
            }
        };
        match changes {
            None => doc.descendants(doc.root()).for_each(&mut names),
            Some(changes) => {
                for change in changes {
                    match change {
                        Change::Added(n) => doc.descendants(*n).chain([*n]).for_each(&mut names),
                        Change::Attr(n, name) if matches!(&**name, "id" | "class") => names(*n),
                        _ => {}
                    }
                }
            }
        }
        if new.is_empty() {
            return false;
        }
        let of = |kind: char| new.iter().filter_map(|n| n.strip_prefix(kind)).collect::<Vec<_>>();
        let more = sheet(&client.hidden_names(&of('.'), &of('#')));
        let found = more.is_some();
        self.sheets.extend(more);
        found
    }
}
