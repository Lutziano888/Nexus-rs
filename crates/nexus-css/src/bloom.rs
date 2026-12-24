//! Ancestor Bloom filter: a selector like `.a p` is rejected without walking up the tree when no
//! ancestor can have the class `a`. False positives are fine (the matcher decides), false negatives are not.

use nexus_dom::{Document, LocalName, NodeId};

/// What a name is: the same text as id, class and tag hashes differently.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Name {
    Id,
    Class,
    Tag,
    /// The name of an attribute.
    Attr,
}

/// FNV-1a of an id or a class, never 0.
pub(crate) fn hash(kind: Name, name: &str) -> u32 {
    let mut h = 0x811c_9dc5u32 ^ kind as u32;
    for b in name.bytes() {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h | 0x8000_0000
}

/// The same for a tag (in lower case) or the name of an attribute, which carry a hash already.
pub(crate) fn hash_atom(kind: Name, name: &LocalName) -> u32 {
    let h = u64::from(name.get_hash());
    ((h ^ (h >> 32)) as u32 ^ kind as u32).wrapping_mul(0x9e37_79b1) | 0x8000_0000
}

/// Word and bit of a hash in the filter.
fn slot(h: u32) -> (usize, u64) {
    let bit = (h ^ (h >> 15)) & 511;
    ((bit >> 6) as usize, 1 << (bit & 63))
}

/// The ids, classes and tags of a chain of ancestors, as bits.
#[derive(Clone, Copy, Default)]
pub(crate) struct AncestorFilter([u64; 8]);

impl AncestorFilter {
    /// A filter that rejects nothing.
    pub(crate) fn anything() -> Self {
        AncestorFilter([!0; 8])
    }

    /// Adds the names of `el`: the filter then holds for the children of `el`.
    pub(crate) fn add(&mut self, doc: &Document, el: NodeId) {
        let id = doc.id_of(el).map(|v| hash(Name::Id, v));
        let tag = doc.element(el).map(|e| hash_atom(Name::Tag, &e.tag()));
        let classes = doc.class_of(el).unwrap_or("").split_ascii_whitespace().map(|v| hash(Name::Class, v));
        for h in id.into_iter().chain(tag).chain(classes) {
            let (word, bit) = slot(h);
            self.0[word] |= bit;
        }
    }

    /// The names of `el` alone, with those of its attributes.
    pub(crate) fn of(doc: &Document, el: NodeId) -> Self {
        let mut own = AncestorFilter::default();
        own.add(doc, el);
        for a in doc.element(el).iter().flat_map(|d| &d.attrs) {
            let (word, bit) = slot(hash_atom(Name::Attr, &a.name.local));
            own.0[word] |= bit;
        }
        own
    }

    /// `false` only if one of `hashes` was certainly never added; 0 marks an unused slot.
    pub(crate) fn may_contain(&self, hashes: &[u32]) -> bool {
        hashes.iter().take_while(|&&h| h != 0).all(|&h| {
            let (word, bit) = slot(h);
            self.0[word] & bit != 0
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::selectors::parse_selector_list;
    use nexus_dom::parse_html;

    #[test]
    fn rejects_only_selectors_whose_ancestor_names_are_missing() {
        let doc = parse_html(r#"<DIV class="a b" id=i><p id=t></p></DIV>"#);
        let p = doc.descendants(doc.root()).find(|&n| doc.attr(n, "id") == Some("t")).unwrap();
        let mut filter = AncestorFilter::default();
        let mut cur = doc.parent_element(p);
        while let Some(el) = cur {
            filter.add(&doc, el);
            cur = doc.parent_element(el);
        }
        let may = |css: &str| filter.may_contain(&parse_selector_list(css).unwrap().0[0].ancestor_hashes());
        // Names only the subject, a sibling or the inside of `:is()`/`:not()` must have are not required of ancestors.
        for css in [
            "p", ".zzz", ".a p", ".b > p", "#i p", "DIV p", "body div.a.b > p", ".zzz + p", "#zzz ~ p", ".zzz + .a p",
            ".a h2 + p", ":not(.zzz) p", ":is(.zzz, .a) p", "[zzz] p", ".zzz.yyy:first-child",
        ] {
            assert!(may(css), "{css}");
        }
        for css in [
            ".zzz p", ".A p", "#I p", "span > p", ".zzz h2 + p", ".zzz h2 ~ p", ".a .zzz > p", ".zzz > .a p",
            "div.a .b.zzz p",
        ] {
            assert!(!may(css), "{css}");
        }
    }
}
