//! Style sheets that are no text in the document: those of a `<link>` loaded after the page, and adopted ones.

use std::collections::HashMap;
use std::sync::Arc;

use crate::{Document, NodeId};

/// What became of the sheet of a `<link>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkState {
    Loaded,
    Failed,
}

#[derive(Debug, Default)]
pub(crate) struct Sheets {
    /// Every `<link>` ever made here, in the document or not.
    pub(crate) links: Vec<NodeId>,
    /// Those loaded with the page: how it went.
    first: HashMap<NodeId, LinkState>,
    /// Those loaded since: the address asked for, then each sheet with its own address, imports first.
    later: HashMap<NodeId, (String, Vec<(String, Arc<str>)>)>,
    adopted: HashMap<NodeId, Vec<u32>>,
    /// The constructed sheets by their number.
    texts: HashMap<u32, Arc<str>>,
    /// The `rel` and `href` each `<link>` in the document had when a script last heard of it.
    told: HashMap<NodeId, String>,
}

impl Document {
    /// The `<link>`s of this document, those outside the tree included.
    pub fn links(&self) -> &[NodeId] {
        &self.sheets.links
    }

    /// Notes how loading the sheet of `link` went while the page itself was loaded.
    pub fn set_link_state(&mut self, link: NodeId, state: LinkState) {
        self.sheets.first.insert(link, state);
    }

    /// What [`Document::set_link_state`] noted, once.
    pub fn take_link_state(&mut self, link: NodeId) -> Option<LinkState> {
        self.sheets.first.remove(&link)
    }

    /// The `<link>`s in the document that are new since the last call, or are about something else now.
    pub fn links_due(&mut self) -> Vec<NodeId> {
        let mut due = Vec::new();
        for i in 0..self.sheets.links.len() {
            let n = self.sheets.links[i];
            let Some(href) = self.attr(n, "href").filter(|h| !h.is_empty()) else { continue };
            let rel = self.attr(n, "rel").unwrap_or("");
            let same = self.sheets.told.get(&n).is_some_and(|t| t.strip_prefix(rel).and_then(|t| t.strip_prefix('\0')) == Some(href));
            if same || !self.is_connected(n) {
                continue;
            }
            let now = format!("{rel}\0{href}");
            self.sheets.told.insert(n, now);
            due.push(n);
        }
        due
    }

    /// Gives `link` the sheets loaded from `url`.
    pub fn set_link_sheets(&mut self, link: NodeId, url: &str, sheets: Vec<(String, Arc<str>)>) {
        self.sheets.later.insert(link, (url.to_owned(), sheets));
    }

    /// The sheets given to `link`, if they are those of `url`.
    pub fn link_sheets(&self, link: NodeId, url: &str) -> &[(String, Arc<str>)] {
        match self.sheets.later.get(&link) {
            Some((from, sheets)) if from == url => sheets,
            _ => &[],
        }
    }

    /// The sheets scripts gave to the document or shadow root `root` (`adoptedStyleSheets`), in place of earlier ones.
    pub fn adopt_sheets(&mut self, root: NodeId, sheets: Vec<u32>) {
        self.sheets.adopted.insert(root, sheets);
    }

    /// The text of the constructed sheet `id`.
    pub fn set_sheet_text(&mut self, id: u32, css: &str) {
        self.sheets.texts.insert(id, Arc::from(css));
    }

    pub fn adopted_sheets(&self, root: NodeId) -> impl Iterator<Item = &Arc<str>> {
        self.sheets.adopted.get(&root).into_iter().flatten().filter_map(|id| self.sheets.texts.get(id))
    }
}
