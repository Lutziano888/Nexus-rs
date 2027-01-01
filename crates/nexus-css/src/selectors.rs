//! Own selector engine: parsing, specificity and right-to-left matching.

use std::sync::Arc;

use cssparser::{Parser, Token};
use nexus_dom::{local_name, ns, Document, LocalName, NodeData, NodeId, NodeMap};

use crate::bloom;
use crate::hash::FastMap;
use crate::values::{err, PErr};

/// Selectors with more compounds than this are rejected (bounds matcher recursion).
const MAX_COMPOUNDS: usize = 256;

#[derive(Clone, Debug, PartialEq)]
pub struct SelectorList(pub Vec<Selector>);

impl SelectorList {
    /// `x` if this is nothing but `#x`: a query for it needs no selector matching.
    pub fn single_id(&self) -> Option<&str> {
        let [only] = self.0.as_slice() else { return None };
        match (only.pseudo, only.compounds.as_slice()) {
            (None, [compound]) => match compound.as_slice() {
                [Simple::Id(id)] => Some(id),
                _ => None,
            },
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PseudoElement {
    Before,
    After,
    /// `::placeholder` (also the `-webkit-`/`-moz-`/`-ms-` spellings).
    Placeholder,
    /// `::selection`: the style of selected text, visible once text can be selected.
    Selection,
    Other,
}

/// Bucket key for the rule index: taken from the rightmost compound.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RuleKey {
    Id(LocalName),
    Class(LocalName),
    Tag(LocalName),
    Universal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Combinator {
    Descendant,
    Child,
    NextSibling,
    SubsequentSibling,
    /// From what `::slotted()` styles to its `<slot>`.
    Slotted,
    /// From what `::part()` styles to the host of its shadow tree.
    Part,
}

/// The argument of `:has()`: selectors that start at the element itself (`Simple::Scope` is their leftmost compound).
#[derive(Debug, PartialEq)]
pub(crate) struct Has(Vec<Selector>);

impl Has {
    /// Whether it looks at the siblings after the element (`:has(+ …)`).
    pub(crate) fn looks_beside(&self) -> bool {
        self.0.iter().any(|s| matches!(s.combinators.last(), Some(Combinator::NextSibling | Combinator::SubsequentSibling)))
    }

    pub(crate) fn is_stateful(&self) -> bool {
        self.0.iter().any(Selector::is_stateful)
    }

    pub(crate) fn answer(&self, doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
        has(self, doc, el, cx)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AttrOp {
    Exists,
    Equals,
    Includes,
    DashMatch,
    Prefix,
    Suffix,
    Substring,
}

#[derive(Clone, Debug, PartialEq)]
enum Simple {
    Tag(LocalName),
    Universal,
    Id(LocalName),
    Class(LocalName),
    Attr { name: LocalName, op: AttrOp, value: String, ci: bool },
    Root,
    Empty,
    Nth { a: i32, b: i32, from_end: bool, of_type: bool },
    Not(Vec<Selector>),
    Is(Vec<Selector>),
    Link,
    Checked,
    Disabled,
    Enabled,
    Defined,
    /// `:host`, `:host(…)`: the host of the shadow tree the sheet belongs to.
    Host(Option<Vec<Selector>>),
    /// `:host-context(…)`: that host, if it or something around it matches.
    HostContext(Vec<Selector>),
    Has(Arc<Has>),
    /// `:scope`: the element a query or `:has()` starts from, else the root.
    Scope,
    Lang(Vec<String>),
    /// `:dir(rtl)` (`true`) or `:dir(ltr)`.
    Dir(bool),
    PlaceholderShown,
    Required,
    Optional,
    /// The names in `::part()`.
    Part(Vec<String>),
    Focus,
    FocusVisible,
    FocusWithin,
    Hover,
    Active,
    Never,
}

/// A complex selector, stored right-to-left: `compounds[0]` is the subject.
/// `combinators[i]` links `compounds[i]` to `compounds[i + 1]` (to its left).
#[derive(Clone, Debug, PartialEq)]
pub struct Selector {
    compounds: Vec<Vec<Simple>>,
    combinators: Vec<Combinator>,
    specificity: u32,
    pseudo: Option<PseudoElement>,
}

impl Selector {
    /// What an element it matches must have, for [`Document::may_have`].
    pub fn marks(&self) -> u64 {
        self.compounds[0].iter().fold(0, |m, s| {
            m | match s {
                Simple::Class(c) => nexus_dom::mark_of_class(c),
                Simple::Id(_) => nexus_dom::mark_of_attr(&local_name!("id")),
                Simple::Attr { name, op: AttrOp::Equals, value, ci: false } => nexus_dom::mark_of_attr(name) | nexus_dom::mark_of_value(name, value),
                Simple::Attr { name, .. } => nexus_dom::mark_of_attr(name),
                _ => 0,
            }
        })
    }
}

impl Selector {
    /// The name and value of an attribute that whatever it matches must have (`[data-id="3"]`), of one starting with
    /// `data-`, see [`nexus_dom::Document::one_with_value`].
    pub fn data_value(&self) -> Option<(&str, &str)> {
        self.compounds[0].iter().find_map(|s| match s {
            Simple::Attr { name, op: AttrOp::Equals, value, ci: false } if name.starts_with("data-") => Some((&**name, value.as_str())),
            _ => None,
        })
    }
}

/// How far a change in the document reaches the elements that selectors match (see [`Selector::note_reach`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reach {
    /// The attributes (`class`, `id` and the names in `[…]`) that selectors ask about on an element that is not
    /// the one they style: when one of these changes, the elements below and beside it can match differently.
    pub ancestor_attrs: std::collections::HashSet<String>,
    /// `+` or `~`: an element's class or attributes decide what follows it.
    pub sibling_combinator: bool,
    /// `:nth-child`, `:first-child` …: the place among the siblings counted from the start.
    pub nth_from_start: bool,
    /// `:last-child`, `:only-child`: only the sibling right before an inserted or removed element can change.
    pub last_child: bool,
    /// `:nth-last-child`, `:last-of-type` …: any sibling before an inserted or removed element can change.
    pub nth_from_end: bool,
    /// `:empty`: the parent of an inserted or removed node, or of changed text.
    pub empty: bool,
    /// `:has()`: a change below or beside an element decides what it matches (see [`crate::has_changed_nodes`]).
    pub has: bool,
    /// The `:has()`s asked about on another element than the styled one: their address.
    pub(crate) has_elsewhere: std::collections::HashSet<usize>,
    /// The attributes asked about inside `:has()`.
    pub(crate) has_attrs: std::collections::HashSet<String>,
    /// The elements right of a `+` or `~`: a sibling before them decides.
    pub(crate) after_sibling: Places,
    /// Those whose place is counted from the start.
    pub(crate) from_start: Places,
    /// Those that ask whether they are the last child.
    pub(crate) at_end: Places,
    /// Those whose place is counted from the end in another way.
    pub(crate) from_end: Places,
    /// Those that ask whether they are empty.
    pub(crate) if_empty: Places,
}

/// Elements that selectors ask something about, by what they must be called to be meant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Places {
    /// The styled element itself.
    subject: Names,
    /// An element that decides about others below it.
    above: Names,
}

/// How much a changed answer about an element changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Extent {
    Nothing,
    Itself,
    Below,
}

impl Places {
    /// What can match differently if the answer for `el` is another one now.
    pub(crate) fn extent(&self, doc: &Document, el: NodeId) -> Extent {
        if self.above.name(doc, el) {
            Extent::Below
        } else if self.subject.name(doc, el) {
            Extent::Itself
        } else {
            Extent::Nothing
        }
    }

    fn add(&mut self, above: bool, name: Option<&Simple>) {
        if above { &mut self.above } else { &mut self.subject }.add(name);
    }

    fn merge(&mut self, other: &Places) {
        self.subject.merge(&other.subject);
        self.above.merge(&other.above);
    }
}

/// Ids, classes and tags (in lower case), or every element.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Names {
    all: bool,
    ids: std::collections::HashSet<String>,
    classes: std::collections::HashSet<String>,
    tags: std::collections::HashSet<String>,
}

impl Names {
    fn add(&mut self, name: Option<&Simple>) {
        match name {
            Some(Simple::Id(v)) => self.ids.insert(v.to_string()),
            Some(Simple::Class(v)) => self.classes.insert(v.to_string()),
            Some(Simple::Tag(v)) => self.tags.insert(v.to_string().to_ascii_lowercase()),
            _ => !std::mem::replace(&mut self.all, true),
        };
    }

    fn merge(&mut self, other: &Names) {
        self.all |= other.all;
        self.ids.extend(other.ids.iter().cloned());
        self.classes.extend(other.classes.iter().cloned());
        self.tags.extend(other.tags.iter().cloned());
    }

    /// Whether `el` has one of the names.
    fn name(&self, doc: &Document, el: NodeId) -> bool {
        let tag = |t: &str| self.tags.contains::<str>(t) || (t.bytes().any(|c| c.is_ascii_uppercase()) && self.tags.contains(t.to_ascii_lowercase().as_str()));
        self.all
            || (!self.tags.is_empty() && doc.local_name(el).is_some_and(tag))
            || (!self.ids.is_empty() && doc.id_of(el).is_some_and(|v| self.ids.contains::<str>(v)))
            || (!self.classes.is_empty() && doc.class_of(el).is_some_and(|v| v.split_ascii_whitespace().any(|c| self.classes.contains::<str>(c))))
    }
}

impl Reach {
    /// Adds what `other` reaches.
    pub fn merge(&mut self, other: &Reach) {
        self.ancestor_attrs.extend(other.ancestor_attrs.iter().cloned());
        self.has_elsewhere.extend(&other.has_elsewhere);
        self.has_attrs.extend(other.has_attrs.iter().cloned());
        self.sibling_combinator |= other.sibling_combinator;
        self.nth_from_start |= other.nth_from_start;
        self.last_child |= other.last_child;
        self.nth_from_end |= other.nth_from_end;
        self.empty |= other.empty;
        self.has |= other.has;
        self.after_sibling.merge(&other.after_sibling);
        self.from_start.merge(&other.from_start);
        self.at_end.merge(&other.at_end);
        self.from_end.merge(&other.from_end);
        self.if_empty.merge(&other.if_empty);
    }
}

impl Selector {
    /// The attribute names asked about on elements other than the subject (`beside`: this selector is itself one
    /// of those, inside a `:not()` or `:is()` of such an element).
    fn note_attrs(&self, beside: bool, out: &mut std::collections::HashSet<String>) {
        for (i, compound) in self.compounds.iter().enumerate() {
            let other = beside || i > 0;
            for simple in compound {
                match simple {
                    // See `Document::set_defined`.
                    Simple::Defined if other => {
                        out.insert("defined".into());
                    }
                    // What a host is decides about its whole shadow tree.
                    Simple::Host(Some(l)) | Simple::HostContext(l) => l.iter().for_each(|s| s.note_attrs(true, out)),
                    Simple::Lang(_) => {
                        out.insert("lang".into());
                    }
                    Simple::Dir(_) => {
                        out.insert("dir".into());
                    }
                    Simple::Checked if other => out.extend(["checked".into(), "selected".into()]),
                    Simple::Disabled | Simple::Enabled if other => {
                        out.insert("disabled".into());
                    }
                    Simple::Required | Simple::Optional if other => {
                        out.insert("required".into());
                    }
                    Simple::PlaceholderShown if other => out.extend(["value".into(), "placeholder".into()]),
                    Simple::Link if other => {
                        out.insert("href".into());
                    }
                    Simple::Class(_) if other => {
                        out.insert("class".into());
                    }
                    Simple::Id(_) if other => {
                        out.insert("id".into());
                    }
                    Simple::Attr { name, .. } if other => {
                        out.insert(name.to_string());
                    }
                    Simple::Not(l) | Simple::Is(l) => l.iter().for_each(|s| s.note_attrs(other, out)),
                    _ => {}
                }
            }
        }
    }

    /// Records in `r` what a change next to an element can do to what this matches.
    pub(crate) fn note_reach(&self, r: &mut Reach) {
        self.note_places(false, None, r);
        self.note_kinds(r);
    }

    /// Records which elements are asked about their siblings or their place (`beside`: this selector is itself
    /// about another element than the styled one; `outer`: the name the element of its rightmost compound has to
    /// have anyway, if this is inside a `:not()` or `:is()`).
    fn note_places(&self, beside: bool, outer: Option<&Simple>, r: &mut Reach) {
        for (i, compound) in self.compounds.iter().enumerate() {
            let above = beside || i > 0;
            // The rarest kind of name says most.
            let name = [|s: &Simple| matches!(s, Simple::Id(_)), |s: &Simple| matches!(s, Simple::Class(_)), |s: &Simple| matches!(s, Simple::Tag(_))]
                .into_iter()
                .find_map(|kind| compound.iter().find(|s| kind(s)))
                .or(if i == 0 { outer } else { None });
            if matches!(self.combinators.get(i), Some(Combinator::NextSibling | Combinator::SubsequentSibling)) {
                r.after_sibling.add(above, name);
            }
            for simple in compound {
                match simple {
                    Simple::Empty => r.if_empty.add(above, name),
                    Simple::Nth { from_end: false, .. } => r.from_start.add(above, name),
                    Simple::Nth { a: 0, b: 1, of_type: false, .. } => r.at_end.add(above, name),
                    Simple::Nth { .. } => r.from_end.add(above, name),
                    // The host and what is around it decide about the whole shadow tree.
                    Simple::Host(Some(l)) | Simple::HostContext(l) => l.iter().for_each(|s| s.note_places(true, None, r)),
                    Simple::Not(l) | Simple::Is(l) => l.iter().for_each(|s| s.note_places(above, name, r)),
                    _ => {}
                }
            }
        }
    }

    /// Whether an element this matches may be decided by one before it (`+`, `~`), here or in `:not()` and `:is()`.
    pub(crate) fn looks_at_siblings(&self) -> bool {
        self.combinators.iter().any(|c| matches!(c, Combinator::NextSibling | Combinator::SubsequentSibling))
            || self.compounds.iter().flatten().any(|s| match s {
                Simple::Not(l) | Simple::Is(l) => l.iter().any(Selector::looks_at_siblings),
                _ => false,
            })
    }

    fn note_kinds(&self, r: &mut Reach) {
        self.note_attrs(false, &mut r.ancestor_attrs);
        if self.combinators.iter().any(|c| matches!(c, Combinator::NextSibling | Combinator::SubsequentSibling)) {
            r.sibling_combinator = true;
        }
        self.note_has(false, r);
        for simple in self.compounds.iter().flatten() {
            match simple {
                Simple::Host(Some(l)) | Simple::HostContext(l) => l.iter().for_each(|s| s.note_kinds(r)),
                Simple::Empty => r.empty = true,
                Simple::Nth { a, b, from_end, of_type } => {
                    if !*from_end {
                        r.nth_from_start = true;
                    } else if *a == 0 && *b == 1 && !*of_type {
                        r.last_child = true;
                    } else {
                        r.nth_from_end = true;
                    }
                }
                Simple::Not(l) | Simple::Is(l) => l.iter().for_each(|s| s.note_kinds(r)),
                _ => {}
            }
        }
    }

    /// Records the `:has()`s of this selector (`beside`: it is itself about another element than the styled one).
    fn note_has(&self, beside: bool, r: &mut Reach) {
        for (i, compound) in self.compounds.iter().enumerate() {
            let other = beside || i > 0;
            for simple in compound {
                match simple {
                    Simple::Has(h) => {
                        r.has = true;
                        if other {
                            r.has_elsewhere.insert(Arc::as_ptr(h) as usize);
                        }
                        h.0.iter().for_each(|s| s.note_attrs(true, &mut r.has_attrs));
                    }
                    Simple::Host(Some(l)) | Simple::HostContext(l) => l.iter().for_each(|s| s.note_has(true, r)),
                    Simple::Not(l) | Simple::Is(l) => l.iter().for_each(|s| s.note_has(other, r)),
                    _ => {}
                }
            }
        }
    }

    /// Whether this is for the host of the shadow tree its sheet belongs to (`:host`).
    pub(crate) fn is_for_host(&self) -> bool {
        self.compounds[0].iter().any(|s| matches!(s, Simple::Host(_) | Simple::HostContext(_)))
    }

    /// Whether this styles what a slot shows (`::slotted()`).
    pub(crate) fn is_for_slotted(&self) -> bool {
        self.combinators.first() == Some(&Combinator::Slotted)
    }

    /// Whether this styles a named part of a shadow tree (`::part()`).
    pub(crate) fn is_for_part(&self) -> bool {
        self.combinators.first() == Some(&Combinator::Part)
    }

    /// Whether what it matches can change with the focus, the mouse or a press (`:hover`, `:active`, `:focus…`).
    pub fn is_stateful(&self) -> bool {
        fn simple(s: &Simple) -> bool {
            match s {
                Simple::Hover | Simple::Active | Simple::Focus | Simple::FocusVisible | Simple::FocusWithin => true,
                Simple::Not(l) | Simple::Is(l) | Simple::Host(Some(l)) | Simple::HostContext(l) => l.iter().any(Selector::is_stateful),
                Simple::Has(h) => h.0.iter().any(Selector::is_stateful),
                _ => false,
            }
        }
        self.compounds.iter().flatten().any(simple)
    }

    /// `false` if a change of the state of the elements in `changed` certainly leaves what this matches as it was:
    /// no compound that asks for a state could be one of them, judged by its id, classes and tag.
    pub(crate) fn state_may_change(&self, changed: &bloom::AncestorFilter) -> bool {
        self.compounds.iter().any(|compound| {
            let mut asks = false;
            for simple in compound {
                match simple {
                    Simple::Hover | Simple::Active | Simple::Focus | Simple::FocusVisible | Simple::FocusWithin => asks = true,
                    // Looked at for themselves (`has_changed_nodes`), or about elements in other trees.
                    Simple::Host(_) | Simple::HostContext(_) => return true,
                    Simple::Not(l) | Simple::Is(l) => {
                        // A state further up or aside inside the brackets is on another element than this one.
                        if l.iter().any(|s| s.compounds.len() > 1 && s.is_stateful()) {
                            return true;
                        }
                        asks |= l.iter().any(Selector::is_stateful);
                    }
                    _ => {}
                }
            }
            let mut names = [0; 4];
            let hashes = compound.iter().filter_map(|s| match s {
                Simple::Id(v) => Some(bloom::hash(bloom::Name::Id, v)),
                Simple::Class(v) => Some(bloom::hash(bloom::Name::Class, v)),
                Simple::Tag(v) => Some(bloom::hash_atom(bloom::Name::Tag, v)),
                _ => None,
            });
            for (slot, h) in names.iter_mut().zip(hashes) {
                *slot = h;
            }
            asks && changed.may_contain(&names)
        })
    }

    /// Packed specificity `a << 20 | b << 10 | c`, each part saturating at 1023.
    pub fn specificity(&self) -> u32 {
        self.specificity
    }

    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.pseudo
    }

    /// Hashes of names some ancestor of the subject must have, for the [`AncestorFilter`].
    pub(crate) fn ancestor_hashes(&self) -> [u32; 4] {
        // A compound reached by `+`/`~` is a sibling, not on the ancestor chain; compounds further left can be.
        let ancestors = || {
            self.combinators
                .iter()
                .zip(self.compounds.iter().skip(1))
                .filter(|(c, _)| matches!(c, Combinator::Child | Combinator::Descendant))
                .flat_map(|(_, compound)| compound)
        };
        // `:where(.x)` with nothing beside it asks for the same as `.x`.
        fn named(s: &Simple) -> &Simple {
            match s {
                Simple::Is(list) => match list.as_slice() {
                    [only] => match only.compounds[0].as_slice() {
                        [one] => named(one),
                        _ => s,
                    },
                    _ => s,
                },
                _ => s,
            }
        }
        // Ids and classes first: they reject far more often than tags.
        let names = ancestors().map(named).filter_map(|s| match s {
            Simple::Id(v) => Some(bloom::hash(bloom::Name::Id, v)),
            Simple::Class(v) => Some(bloom::hash(bloom::Name::Class, v)),
            _ => None,
        });
        let tags = ancestors().map(named).filter_map(|s| match s {
            Simple::Tag(v) => Some(bloom::hash_atom(bloom::Name::Tag, v)),
            _ => None,
        });
        let mut out = [0; 4];
        for (slot, h) in out.iter_mut().zip(names.chain(tags)) {
            *slot = h;
        }
        out
    }

    /// Hashes of names the subject itself must have, for [`bloom::AncestorFilter::of`]; `known`: the one its bucket
    /// has seen to already.
    pub(crate) fn own_hashes(&self, known: Option<&Bucket>) -> [u32; 2] {
        let name = |s: &Simple| match s {
            Simple::Id(v) if !matches!(known, Some(Bucket::Id(k)) if k == v) => Some(bloom::hash(bloom::Name::Id, v)),
            Simple::Class(v) if !matches!(known, Some(Bucket::Class(k)) if k == v) => Some(bloom::hash(bloom::Name::Class, v)),
            Simple::Attr { name, .. } if !matches!(known, Some(Bucket::Attr(k)) if k == name) => Some(bloom::hash_atom(bloom::Name::Attr, name)),
            _ => None,
        };
        let tag = |s: &Simple| match s {
            Simple::Tag(v) if !matches!(known, Some(Bucket::Tag(k)) if k == v) => Some(bloom::hash_atom(bloom::Name::Tag, v)),
            _ => None,
        };
        let subject = &self.compounds[0];
        let mut out = [0; 2];
        for (slot, h) in out.iter_mut().zip(subject.iter().filter_map(name).chain(subject.iter().filter_map(tag))) {
            *slot = h;
        }
        out
    }

    pub fn key(&self) -> RuleKey {
        let subject = &self.compounds[0];
        if let Some(Simple::Id(id)) = subject.iter().find(|s| matches!(s, Simple::Id(_))) {
            return RuleKey::Id(id.clone());
        }
        if let Some(Simple::Class(c)) = subject.iter().find(|s| matches!(s, Simple::Class(_))) {
            return RuleKey::Class(c.clone());
        }
        if let Some(Simple::Tag(t)) = subject.iter().find(|s| matches!(s, Simple::Tag(_))) {
            return RuleKey::Tag(t.clone());
        }
        RuleKey::Universal
    }
}

/// Where the rule index keeps a selector: with what an element must have for it to match.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Bucket {
    Id(LocalName),
    /// The element has no parent element.
    Root,
    Class(LocalName),
    /// The name of an attribute.
    Attr(LocalName),
    Tag(LocalName),
}

impl Bucket {
    /// How many elements it is likely to be about.
    fn width(&self) -> u8 {
        match self {
            Bucket::Id(_) => 0,
            Bucket::Root => 1,
            Bucket::Class(_) => 2,
            Bucket::Attr(_) => 3,
            Bucket::Tag(_) => 4,
        }
    }
}

impl Selector {
    /// Every element this matches is in one of these; `None` if it can be any element.
    pub(crate) fn buckets(&self) -> Option<Vec<Bucket>> {
        self.compounds[0].iter().filter_map(simple_buckets).min_by_key(|l| l.iter().map(Bucket::width).max())
    }
}

fn simple_buckets(s: &Simple) -> Option<Vec<Bucket>> {
    let attr = |name: &str| Some(vec![Bucket::Attr(name.into())]);
    match s {
        Simple::Id(v) => Some(vec![Bucket::Id(v.clone())]),
        Simple::Class(v) => Some(vec![Bucket::Class(v.clone())]),
        Simple::Tag(v) => Some(vec![Bucket::Tag(v.clone())]),
        Simple::Attr { name, .. } => Some(vec![Bucket::Attr(name.clone())]),
        Simple::Root => Some(vec![Bucket::Root]),
        Simple::Link => attr("href"),
        Simple::Disabled => attr("disabled"),
        Simple::PlaceholderShown => attr("placeholder"),
        // One of the selectors in the brackets matches the element itself.
        Simple::Is(list) => {
            let mut all: Vec<Bucket> = Vec::new();
            let mut seen = std::collections::HashSet::new();
            for s in list {
                all.extend(s.buckets()?.into_iter().filter(|b| seen.insert(b.clone())));
            }
            Some(all)
        }
        _ => None,
    }
}

// ---------- specificity ----------

#[derive(Clone, Copy, Default)]
struct Spec {
    a: u32,
    b: u32,
    c: u32,
}

impl Spec {
    fn add(&mut self, o: Spec) {
        self.a += o.a;
        self.b += o.b;
        self.c += o.c;
    }

    fn packed(self) -> u32 {
        (self.a.min(1023) << 20) | (self.b.min(1023) << 10) | self.c.min(1023)
    }

    fn from_packed(p: u32) -> Spec {
        Spec { a: p >> 20, b: (p >> 10) & 1023, c: p & 1023 }
    }
}

fn max_spec(list: &[Selector]) -> Spec {
    Spec::from_packed(list.iter().map(|s| s.specificity).max().unwrap_or(0))
}

fn simple_spec(s: &Simple) -> Spec {
    match s {
        Simple::Id(_) => Spec { a: 1, ..Default::default() },
        Simple::Tag(_) => Spec { c: 1, ..Default::default() },
        Simple::Universal => Spec::default(),
        Simple::Not(list) => max_spec(list),
        // :where() is parsed into Is with an empty-specificity marker handled at parse time.
        Simple::Is(list) => max_spec(list),
        Simple::Has(h) => max_spec(&h.0),
        Simple::Host(list) => {
            let mut s = list.as_ref().map(|l| max_spec(l)).unwrap_or_default();
            s.b += 1;
            s
        }
        Simple::HostContext(list) => {
            let mut s = max_spec(list);
            s.b += 1;
            s
        }
        Simple::Part(_) => Spec { c: 1, ..Default::default() },
        _ => Spec { b: 1, ..Default::default() },
    }
}

// ---------- parsing ----------

pub fn parse_selector_list(css: &str) -> Result<SelectorList, ()> {
    let mut input = Parser::new(css);
    let list = parse_selector_list_from(&mut input)?;
    input.expect_exhausted().map_err(|_| ())?;
    Ok(list)
}

/// Strict selector list (any invalid selector invalidates the list).
pub(crate) fn parse_selector_list_from(input: &mut Parser<'_>) -> Result<SelectorList, ()> {
    input.parse_comma_separated(parse_complex).map(SelectorList).map_err(|_| ())
}

fn parse_complex<'i>(input: &mut Parser<'i>) -> Result<Selector, PErr> {
    input.skip_whitespace();
    let mut compounds = Vec::new();
    let mut combinators = Vec::new();
    let mut spec = Spec::default();
    let mut pseudo = None;
    loop {
        let (compound, tail, pe) = parse_compound(input)?;
        for s in compound.iter().chain(tail.iter().flat_map(|(_, c)| c)) {
            spec.add(simple_spec(s));
        }
        compounds.push(compound);
        if let Some((comb, inner)) = tail {
            // `::slotted()` counts as a pseudo-element beside its argument.
            spec.c += u32::from(comb == Combinator::Slotted);
            combinators.push(comb);
            compounds.push(inner);
            input.skip_whitespace();
            if pe.is_none() && !input.is_exhausted() {
                return Err(err(input));
            }
        }
        if let Some(pe) = pe {
            spec.c += 1;
            pseudo = Some(pe);
            input.skip_whitespace();
            if !input.is_exhausted() {
                return Err(err(input));
            }
            break;
        }
        // Combinator or end.
        let mut saw_space = false;
        let comb = loop {
            let state = input.state();
            match input.next_including_whitespace() {
                Err(_) => break None,
                Ok(Token::WhiteSpace(_)) => saw_space = true,
                Ok(Token::Delim('>')) => break Some(Combinator::Child),
                Ok(Token::Delim('+')) => break Some(Combinator::NextSibling),
                Ok(Token::Delim('~')) => break Some(Combinator::SubsequentSibling),
                Ok(_) => {
                    input.reset(&state);
                    if saw_space {
                        break Some(Combinator::Descendant);
                    }
                    return Err(err(input));
                }
            }
        };
        match comb {
            None => break,
            Some(c) => combinators.push(c),
        }
        if compounds.len() >= MAX_COMPOUNDS {
            return Err(err(input));
        }
        input.skip_whitespace();
    }
    compounds.reverse();
    combinators.reverse();
    Ok(Selector { compounds, combinators, specificity: spec.packed(), pseudo })
}

/// `::slotted()` or `::part()` after a compound: what it styles, and how that relates to the compound.
type Tail = Option<(Combinator, Vec<Simple>)>;

/// One compound selector plus an optional trailing pseudo-element.
fn parse_compound<'i>(input: &mut Parser<'i>) -> Result<(Vec<Simple>, Tail, Option<PseudoElement>), PErr> {
    let mut simples = Vec::new();
    let mut tail: Tail = None;
    let mut pseudo = None;
    // Optional type selector.
    if let Ok(t) = input.try_parse(|i| match i.next_including_whitespace()?.clone() {
        Token::Ident(name) => Ok(Simple::Tag(LocalName::from(name.to_ascii_lowercase()))),
        Token::Delim('*') => Ok(Simple::Universal),
        _ => Err(err(i)),
    }) {
        simples.push(t);
    }
    loop {
        let state = input.state();
        let tok = match input.next_including_whitespace() {
            Ok(t) => t.clone(),
            Err(_) => break,
        };
        match tok {
            Token::IDHash(id) => simples.push(Simple::Id(LocalName::from(&*id))),
            Token::Delim('.') => match input.next_including_whitespace()?.clone() {
                Token::Ident(c) => simples.push(Simple::Class(LocalName::from(&*c))),
                _ => return Err(err(input)),
            },
            Token::SquareBracketBlock => simples.push(input.parse_nested_block(parse_attribute)?),
            Token::Colon => {
                if tail.is_none() {
                    if let Ok(t) = input.try_parse(parse_tail) {
                        tail = Some(t);
                        continue;
                    }
                }
                let (simple, pe) = parse_pseudo(input)?;
                if let Some(pe) = pe {
                    pseudo = Some(pe);
                    break;
                }
                if let Some((_, inner)) = &mut tail {
                    inner.push(simple);
                    continue;
                }
                simples.push(simple);
            }
            _ => {
                input.reset(&state);
                break;
            }
        }
    }
    if simples.is_empty() && pseudo.is_none() && tail.is_none() {
        return Err(err(input));
    }
    // The costly question last.
    simples.sort_by_key(|s| matches!(s, Simple::Has(_)));
    if simples.is_empty() {
        simples.push(Simple::Universal);
    }
    Ok((simples, tail, pseudo))
}

/// `:slotted(…)` or `:part(…)`, after the first colon.
fn parse_tail<'i>(input: &mut Parser<'i>) -> Result<(Combinator, Vec<Simple>), PErr> {
    let (Token::Colon, Token::Function(name)) = (input.next_including_whitespace()?.clone(), input.next_including_whitespace()?.clone()) else {
        return Err(err(input));
    };
    match name.to_ascii_lowercase().as_str() {
        "slotted" => input.parse_nested_block(|i| {
            i.skip_whitespace();
            let (simples, tail, pseudo) = parse_compound(i)?;
            i.skip_whitespace();
            if tail.is_some() || pseudo.is_some() || !i.is_exhausted() {
                return Err(err(i));
            }
            Ok((Combinator::Slotted, simples))
        }),
        "part" => input.parse_nested_block(|i| {
            let mut names = Vec::new();
            while let Ok(n) = i.expect_ident() {
                names.push(n.to_string());
            }
            Ok((Combinator::Part, vec![Simple::Part(names)]))
        }),
        _ => Err(err(input)),
    }
}

/// The argument of `:has()`: relative selectors.
fn parse_has<'i>(input: &mut Parser<'i>) -> Result<Has, PErr> {
    let list = input.parse_comma_separated(|i| {
        i.skip_whitespace();
        let lead = i
            .try_parse(|i| match i.next()?.clone() {
                Token::Delim('>') => Ok(Combinator::Child),
                Token::Delim('+') => Ok(Combinator::NextSibling),
                Token::Delim('~') => Ok(Combinator::SubsequentSibling),
                _ => Err(err(i)),
            })
            .unwrap_or(Combinator::Descendant);
        let mut s = parse_complex(i)?;
        if s.pseudo.is_some() || s.compounds.iter().flatten().any(|s| matches!(s, Simple::Has(_))) {
            return Err(err(i));
        }
        s.compounds.push(vec![Simple::Scope]);
        s.combinators.push(lead);
        Ok(s)
    })?;
    Ok(Has(list))
}

fn parse_attribute<'i>(input: &mut Parser<'i>) -> Result<Simple, PErr> {
    let name = LocalName::from(input.expect_ident()?.to_ascii_lowercase());
    if input.is_exhausted() {
        return Ok(Simple::Attr { name, op: AttrOp::Exists, value: String::new(), ci: false });
    }
    let op = match input.next()?.clone() {
        Token::Delim('=') => AttrOp::Equals,
        Token::IncludeMatch => AttrOp::Includes,
        Token::DashMatch => AttrOp::DashMatch,
        Token::PrefixMatch => AttrOp::Prefix,
        Token::SuffixMatch => AttrOp::Suffix,
        Token::SubstringMatch => AttrOp::Substring,
        _ => return Err(err(input)),
    };
    let value = match input.next()?.clone() {
        Token::Ident(v) | Token::QuotedString(v) => v.to_string(),
        _ => return Err(err(input)),
    };
    let ci = match input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
        Ok(f) if f == "i" => true,
        Ok(f) if f == "s" => false,
        Ok(_) => return Err(err(input)),
        Err(_) => false,
    };
    input.expect_exhausted()?;
    Ok(Simple::Attr { name, op, value, ci })
}

const NEVER_PSEUDO_CLASSES: &[&str] = &[
    "focus",
    "focus-visible",
    "focus-within",
    "target",
    "target-within",
    "visited",
    "autofill",
    "-webkit-autofill",
    "invalid",
    "user-invalid",
    "valid",
    "user-valid",
    "read-only",
    "read-write",
    "indeterminate",
    "in-range",
    "out-of-range",
    "default",
    "modal",
    "popover-open",
    "open",
    "closed",
    "playing",
    "paused",
    "local-link",
];

const OTHER_PSEUDO_ELEMENTS: &[&str] =
    &["placeholder", "selection", "marker", "first-line", "first-letter", "backdrop", "file-selector-button", "cue"];

/// `:fullscreen`: the attribute that the scripts give the element (webstd.js).
fn fullscreen() -> Simple {
    Simple::Attr { name: "data-nexus-fullscreen".into(), op: AttrOp::Exists, value: String::new(), ci: false }
}

/// After a `:`. Returns a simple selector, or a pseudo-element.
fn parse_pseudo<'i>(input: &mut Parser<'i>) -> Result<(Simple, Option<PseudoElement>), PErr> {
    match input.next_including_whitespace()?.clone() {
        Token::Colon => {
            let pe = match input.next_including_whitespace()?.clone() {
                Token::Ident(name) => pseudo_element_from(&name).ok_or_else(|| err(input))?,
                Token::Function(name) => {
                    let lower = name.to_ascii_lowercase();
                    if !matches!(lower.as_str(), "highlight" | "cue") && !lower.starts_with("-webkit-") {
                        return Err(err(input));
                    }
                    input.parse_nested_block(|i| {
                        while i.next().is_ok() {}
                        Ok::<_, PErr>(())
                    })?;
                    PseudoElement::Other
                }
                _ => return Err(err(input)),
            };
            Ok((Simple::Never, Some(pe)))
        }
        Token::Ident(name) => {
            let lower = name.to_ascii_lowercase();
            let simple = match lower.as_str() {
                "before" => return Ok((Simple::Never, Some(PseudoElement::Before))),
                "after" => return Ok((Simple::Never, Some(PseudoElement::After))),
                "first-line" | "first-letter" => return Ok((Simple::Never, Some(PseudoElement::Other))),
                "root" => Simple::Root,
                "empty" => Simple::Empty,
                "first-child" => Simple::Nth { a: 0, b: 1, from_end: false, of_type: false },
                "last-child" => Simple::Nth { a: 0, b: 1, from_end: true, of_type: false },
                "first-of-type" => Simple::Nth { a: 0, b: 1, from_end: false, of_type: true },
                "last-of-type" => Simple::Nth { a: 0, b: 1, from_end: true, of_type: true },
                "only-child" => Simple::Is(vec![only("first-child", "last-child")]),
                "only-of-type" => Simple::Is(vec![only("first-of-type", "last-of-type")]),
                "link" | "any-link" | "-webkit-any-link" => Simple::Link,
                "checked" => Simple::Checked,
                "disabled" => Simple::Disabled,
                "enabled" => Simple::Enabled,
                "defined" => Simple::Defined,
                "hover" => Simple::Hover,
                "active" => Simple::Active,
                "focus" => Simple::Focus,
                "focus-visible" => Simple::FocusVisible,
                "focus-within" => Simple::FocusWithin,
                "host" => Simple::Host(None),
                "scope" => Simple::Scope,
                // The scripts mark the element (webstd.js).
                "fullscreen" | "-webkit-full-screen" => fullscreen(),
                "placeholder-shown" => Simple::PlaceholderShown,
                "required" => Simple::Required,
                "optional" => Simple::Optional,
                n if NEVER_PSEUDO_CLASSES.contains(&n) => Simple::Never,
                _ => return Err(err(input)),
            };
            Ok((simple, None))
        }
        Token::Function(name) => {
            let lower = name.to_ascii_lowercase();
            let simple = input.parse_nested_block(|i| -> Result<Simple, PErr> {
                Ok(match lower.as_str() {
                    "not" => Simple::Not(i.parse_comma_separated(parse_complex)?),
                    "is" | "matches" | "-webkit-any" | "-moz-any" => Simple::Is(parse_forgiving(i)),
                    "where" => {
                        let mut list = parse_forgiving(i);
                        for s in &mut list {
                            s.specificity = 0;
                        }
                        Simple::Is(list)
                    }
                    "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                        let (a, b) = cssparser::parse_nth(i)?;
                        i.expect_exhausted()?;
                        Simple::Nth { a, b, from_end: lower.contains("last"), of_type: lower.ends_with("of-type") }
                    }
                    "has" => Simple::Has(Arc::new(parse_has(i)?)),
                    "host" => Simple::Host(Some(vec![parse_complex(i)?])),
                    "host-context" => Simple::HostContext(vec![parse_complex(i)?]),
                    "lang" => Simple::Lang(i.parse_comma_separated(|i| Ok(i.expect_ident_or_string()?.to_ascii_lowercase()))?),
                    "dir" => Simple::Dir(i.expect_ident()?.eq_ignore_ascii_case("rtl")),
                    "state" => {
                        while i.next().is_ok() {}
                        Simple::Never
                    }
                    _ => return Err(err(i)),
                })
            })?;
            Ok((simple, None))
        }
        _ => Err(err(input)),
    }
}

/// Builds `:first-child:last-child`-style selectors used for `:only-*`.
fn only(first: &str, last: &str) -> Selector {
    let mut s = parse_selector_list(&format!(":{first}:{last}")).expect("static selector").0.remove(0);
    s.specificity = Spec { b: 1, ..Default::default() }.packed();
    s
}

fn pseudo_element_from(name: &str) -> Option<PseudoElement> {
    let lower = name.to_ascii_lowercase();
    match lower.as_str() {
        "before" => Some(PseudoElement::Before),
        "after" => Some(PseudoElement::After),
        "placeholder" | "-webkit-input-placeholder" | "-moz-placeholder" | "-ms-input-placeholder" => {
            Some(PseudoElement::Placeholder)
        }
        "selection" => Some(PseudoElement::Selection),
        n if OTHER_PSEUDO_ELEMENTS.contains(&n) || n.starts_with("-webkit-") => Some(PseudoElement::Other),
        _ => None,
    }
}

/// Forgiving list for `:is()`/`:where()`: invalid entries are dropped.
fn parse_forgiving(input: &mut Parser<'_>) -> Vec<Selector> {
    let list = input.parse_comma_separated_ignoring_errors(|i| parse_complex(i));
    list
}

// ---------- matching ----------

#[derive(Clone, Copy, PartialEq, Eq)]
enum MatchResult {
    Matched,
    RestartFromClosestLaterSibling,
    RestartFromClosestDescendant,
    NotMatchedGlobally,
}

/// Caches for matching many selectors against one unchanging document. Use one context
/// per document, and clear the memo before the selectors it has seen are dropped.
#[derive(Default)]
pub struct MatchContext {
    /// Results of `:is()`/`:not()` arguments that contain combinators, per
    /// (selector address, element). Without it, nested `:is(… *)` is exponential.
    memo: FastMap<(usize, NodeId), bool>,
    /// 1-based positions among element siblings; place in the list: bit 0 = from the end, bit 1 = of the same type.
    /// Filled for all siblings at once, so `:nth-*` is linear.
    nth: NodeMap<[i32; 4]>,
    /// The element with the focus (`:focus`, `:focus-visible`, `:focus-within`).
    focused: Option<NodeId>,
    /// The element under the mouse (`:hover`, for it and its ancestors) and the one being pressed (`:active`).
    hovered: Option<NodeId>,
    pressed: Option<NodeId>,
    /// The three above with everything around them in the flat tree, once asked for.
    chains: [Option<Vec<NodeId>>; 3],
    /// The host of the shadow tree whose rules are matched (`:host`).
    pub(crate) host: Option<NodeId>,
    /// The slot that shows the element (`::slotted()`), and the host of the tree it is in (`::part()`).
    pub(crate) slot: Option<NodeId>,
    pub(crate) part_host: Option<NodeId>,
    /// What `:scope` is.
    pub(crate) scope: Option<NodeId>,
    /// Every `:has()` answered so far.
    pub(crate) has: HasMemo,
}

/// Answers of `:has()` by its address and the element. The `Arc` keeps the address from being used again.
pub(crate) type HasMemo = FastMap<(usize, NodeId), (Arc<Has>, bool)>;

impl MatchContext {
    pub fn new() -> Self {
        Self::default()
    }

    /// A context in which `:scope` is `el` (queries that start there).
    pub fn scoped(el: NodeId) -> Self {
        Self { scope: Some(el), ..Self::default() }
    }

    /// A context in which `focused` has the focus.
    pub fn with_focus(focused: Option<NodeId>) -> Self {
        Self { focused, ..Self::default() }
    }

    /// A context with the focused, hovered and pressed element.
    pub fn with_state(focused: Option<NodeId>, hovered: Option<NodeId>, pressed: Option<NodeId>) -> Self {
        Self { focused, hovered, pressed, ..Self::default() }
    }

    /// The chains around the focused, hovered and pressed element as they were, not as the document has them now.
    pub(crate) fn set_chains(&mut self, chains: &[Vec<NodeId>; 3]) {
        self.chains = chains.each_ref().map(|c| Some(c.clone()));
    }

    /// Forgets the `:is()`/`:not()` results (bounds memory; call between elements).
    pub fn clear_memo(&mut self) {
        self.memo.clear();
    }
}

/// Does `el` match `sel` (ignoring any pseudo-element part)?
pub fn matches(sel: &Selector, doc: &Document, el: NodeId) -> bool {
    matches_in(sel, doc, el, &mut MatchContext::new())
}

/// [`matches`] with caches shared across calls.
pub fn matches_in(sel: &Selector, doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    compound_matches(&sel.compounds[0], doc, el, cx) && match_from(sel, 0, doc, el, cx) == MatchResult::Matched
}

/// Memoized match for selectors inside `:is()`/`:not()`.
fn matches_memo(sel: &Selector, doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    if sel.compounds.len() == 1 {
        return matches_in(sel, doc, el, cx);
    }
    let key = (sel as *const Selector as usize, el);
    if let Some(&r) = cx.memo.get(&key) {
        return r;
    }
    let r = matches_in(sel, doc, el, cx);
    cx.memo.insert(key, r);
    r
}

/// 1-based index of `el` among its element siblings (optionally only those of its type,
/// optionally counted from the end).
fn nth_index(doc: &Document, el: NodeId, from_end: bool, of_type: bool, cx: &mut MatchContext) -> i32 {
    let kind = usize::from(from_end) | (usize::from(of_type) << 1);
    if let Some(places) = cx.nth.get(&el) {
        return places[kind];
    }
    let siblings: Vec<NodeId> = match doc.node(el).parent {
        Some(p) => doc.element_children(p).collect(),
        None => vec![el],
    };
    let mut type_total: FastMap<&str, i32> = FastMap::default();
    for &s in &siblings {
        *type_total.entry(doc.local_name(s).unwrap_or("")).or_default() += 1;
    }
    let total = siblings.len() as i32;
    let mut type_seen: FastMap<&str, i32> = FastMap::default();
    for (pos, &s) in siblings.iter().enumerate() {
        let name = doc.local_name(s).unwrap_or("");
        let seen = type_seen.entry(name).or_default();
        *seen += 1;
        let pos = pos as i32;
        cx.nth.insert(s, [pos + 1, total - pos, *seen, type_total[name] - *seen + 1]);
    }
    cx.nth.get(&el).map_or(1, |places| places[kind])
}

/// `compounds[i]` already matched `el`; match the rest to the left.
fn match_from(sel: &Selector, i: usize, doc: &Document, el: NodeId, cx: &mut MatchContext) -> MatchResult {
    if i + 1 == sel.compounds.len() {
        return MatchResult::Matched;
    }
    let comb = sel.combinators[i];
    let not_found = match comb {
        Combinator::NextSibling | Combinator::SubsequentSibling => MatchResult::RestartFromClosestDescendant,
        _ => MatchResult::NotMatchedGlobally,
    };
    // `:host` is the one thing of a sheet that is not in its shadow tree.
    let to_host = cx.host.is_some() && sel.compounds[i + 1].iter().any(|s| matches!(s, Simple::Host(_) | Simple::HostContext(_)));
    let step = |el: NodeId, cx: &MatchContext| step(doc, el, comb, to_host, cx);
    let mut next = step(el, cx);
    loop {
        let Some(candidate) = next else { return not_found };
        let result = if compound_matches(&sel.compounds[i + 1], doc, candidate, cx) {
            match_from(sel, i + 1, doc, candidate, cx)
        } else {
            MatchResult::RestartFromClosestLaterSibling
        };
        match (result, comb) {
            (MatchResult::Matched, _) | (MatchResult::NotMatchedGlobally, _) | (_, Combinator::NextSibling | Combinator::Slotted | Combinator::Part) => {
                return result;
            }
            (_, Combinator::Child) => return MatchResult::RestartFromClosestDescendant,
            (MatchResult::RestartFromClosestDescendant, Combinator::SubsequentSibling) => return result,
            _ => {}
        }
        next = step(candidate, cx);
    }
}

fn step(doc: &Document, el: NodeId, comb: Combinator, to_host: bool, cx: &MatchContext) -> Option<NodeId> {
    match comb {
        Combinator::Descendant | Combinator::Child => {
            if cx.host == Some(el) {
                return None;
            }
            let up = doc.parent_element(el);
            if up.is_none() && to_host {
                return cx.host.filter(|&h| doc.shadow_root(h) == doc.node(el).parent);
            }
            up
        }
        Combinator::Slotted => cx.slot,
        Combinator::Part => cx.part_host,
        Combinator::NextSibling | Combinator::SubsequentSibling => prev_element_sibling(doc, el),
    }
}

fn prev_element_sibling(doc: &Document, el: NodeId) -> Option<NodeId> {
    let mut cur = doc.node(el).prev_sibling;
    while let Some(c) = cur {
        if doc.element(c).is_some() {
            return Some(c);
        }
        cur = doc.node(c).prev_sibling;
    }
    None
}

fn compound_matches(compound: &[Simple], doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    compound.iter().all(|s| simple_matches(s, doc, el, cx))
}

/// Whether the `class` attribute `of` has the word `class` in it.
fn has_class(of: &str, class: &str) -> bool {
    match of.len().cmp(&class.len()) {
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => of == class,
        std::cmp::Ordering::Greater => of.as_bytes().split(u8::is_ascii_whitespace).any(|c| c == class.as_bytes()),
    }
}

fn simple_matches(s: &Simple, doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    let Some(data) = doc.element(el) else { return false };
    // What nearly all selectors ask for.
    match s {
        Simple::Tag(t) => return data.name.local == *t || (data.name.ns != ns!(html) && *data.tag() == *t),
        Simple::Universal => return true,
        Simple::Id(id) => return data.value_of(&local_name!("id")) == Some(&**id),
        Simple::Class(c) => return data.value_of(&local_name!("class")).is_some_and(|v| has_class(v, c)),
        Simple::Attr { name, op, value, ci } => return data.value_of(name).is_some_and(|v| attr_matches(*op, v, value, *ci)),
        _ => {}
    }
    let local = &*data.name.local;
    match s {
        Simple::Tag(_) | Simple::Universal | Simple::Id(_) | Simple::Class(_) | Simple::Attr { .. } => unreachable!("answered above"),
        Simple::Root => doc.parent_element(el).is_none() && doc.node(el).parent == Some(doc.root()),
        Simple::Empty => doc.children(el).all(|c| match &doc.node(c).data {
            NodeData::Comment(_) => true,
            NodeData::Text(t) => t.is_empty(),
            _ => false,
        }),
        Simple::Nth { a, b, from_end, of_type } => nth_matches(*a, *b, nth_index(doc, el, *from_end, *of_type, cx)),
        Simple::Not(list) => !list.iter().any(|sel| matches_memo(sel, doc, el, cx)),
        Simple::Is(list) => list.iter().any(|sel| matches_memo(sel, doc, el, cx)),
        Simple::Link => matches!(local, "a" | "area") && doc.attr(el, "href").is_some(),
        Simple::Checked => match local {
            "input" => doc.attr(el, "checked").is_some(),
            "option" => doc.attr(el, "selected").is_some(),
            _ => false,
        },
        Simple::Disabled => is_form_control(local) && doc.attr(el, "disabled").is_some(),
        Simple::Enabled => is_form_control(local) && doc.attr(el, "disabled").is_none(),
        Simple::Defined => doc.is_defined(el),
        Simple::Host(list) => cx.host == Some(el) && list.as_ref().is_none_or(|l| from_outside(l, doc, el, cx)),
        Simple::HostContext(list) => {
            cx.host == Some(el) && {
                let mut around = Some(el);
                while let Some(n) = around {
                    if doc.element(n).is_some() && from_outside(list, doc, n, cx) {
                        return true;
                    }
                    around = doc.parent_or_host(n);
                }
                false
            }
        }
        Simple::Has(h) => {
            let key = (Arc::as_ptr(h) as usize, el);
            if let Some((_, known)) = cx.has.get(&key) {
                return *known;
            }
            let found = has(h, doc, el, cx);
            cx.has.insert(key, (h.clone(), found));
            found
        }
        Simple::Scope => match cx.scope {
            Some(s) => s == el,
            None => doc.node(el).parent == Some(doc.root()),
        },
        Simple::Lang(wanted) => {
            let mut cur = Some(el);
            while let Some(n) = cur {
                if let Some(lang) = doc.attr(n, "lang") {
                    return wanted.iter().any(|w| attr_matches(AttrOp::DashMatch, lang, w, true));
                }
                cur = doc.parent_or_host(n);
            }
            false
        }
        Simple::Dir(rtl) => {
            let mut cur = Some(el);
            while let Some(n) = cur {
                match doc.attr(n, "dir") {
                    Some(d) if d.eq_ignore_ascii_case("rtl") => return *rtl,
                    Some(d) if d.eq_ignore_ascii_case("ltr") => return !*rtl,
                    _ => cur = doc.parent_or_host(n),
                }
            }
            !*rtl
        }
        Simple::PlaceholderShown => {
            let text = match local {
                "input" => doc.attr(el, "value").is_none_or(str::is_empty),
                "textarea" => doc.text_content(el).is_empty(),
                _ => false,
            };
            text && doc.attr(el, "placeholder").is_some()
        }
        Simple::Required => matches!(local, "input" | "select" | "textarea") && doc.attr(el, "required").is_some(),
        Simple::Optional => matches!(local, "input" | "select" | "textarea") && doc.attr(el, "required").is_none(),
        Simple::Part(names) => doc.attr(el, "part").is_some_and(|p| names.iter().all(|n| p.split_ascii_whitespace().any(|w| w == n))),
        Simple::Focus | Simple::FocusVisible => cx.focused == Some(el),
        Simple::FocusWithin => around(doc, el, cx.focused, &mut cx.chains[0]),
        Simple::Hover => around(doc, el, cx.hovered, &mut cx.chains[1]),
        Simple::Active => around(doc, el, cx.pressed, &mut cx.chains[2]),
        Simple::Never => false,
    }
}

/// `el` is `of` or something it is shown in; `chain` keeps those.
fn around(doc: &Document, el: NodeId, of: Option<NodeId>, chain: &mut Option<Vec<NodeId>>) -> bool {
    let Some(of) = of else { return false };
    chain.get_or_insert_with(|| flat_chain(doc, of)).contains(&el)
}

/// `n` and the elements it is shown in, innermost first.
pub(crate) fn flat_chain(doc: &Document, n: NodeId) -> Vec<NodeId> {
    let flat = doc.flat();
    std::iter::successors(Some(n), |&n| flat.parent_element(n)).collect()
}

/// Whether `el` matches one of `list` as seen from outside its shadow tree.
fn from_outside(list: &[Selector], doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    let host = cx.host.take();
    let r = list.iter().any(|s| matches_in(s, doc, el, cx));
    cx.host = host;
    r
}

/// `:has()` on `el`.
fn has(h: &Has, doc: &Document, el: NodeId, cx: &mut MatchContext) -> bool {
    let outer = cx.scope.replace(el);
    let r = h.0.iter().any(|s| {
        let lead = s.combinators.last().copied().unwrap_or(Combinator::Descendant);
        let mut hit = |n: NodeId| doc.element(n).is_some() && matches_in(s, doc, n, cx);
        match lead {
            // `> .a` alone needs only the children.
            Combinator::Child if s.compounds.len() == 2 => doc.children(el).any(&mut hit),
            Combinator::NextSibling | Combinator::SubsequentSibling => {
                std::iter::successors(doc.node(el).next_sibling, |&n| doc.node(n).next_sibling).any(|n| if s.compounds.len() == 2 { hit(n) } else { doc.descendants(n).any(&mut hit) })
            }
            _ => doc.descendants(el).skip(1).any(&mut hit),
        }
    });
    cx.scope = outer;
    r
}

fn is_form_control(local: &str) -> bool {
    matches!(local, "button" | "input" | "select" | "textarea" | "optgroup" | "option" | "fieldset")
}

fn nth_matches(a: i32, b: i32, index: i32) -> bool {
    if a == 0 {
        return index == b;
    }
    let diff = index - b;
    diff % a == 0 && diff / a >= 0
}

fn attr_matches(op: AttrOp, actual: &str, expected: &str, ci: bool) -> bool {
    let eq = |x: &str, y: &str| if ci { x.eq_ignore_ascii_case(y) } else { x == y };
    let lower;
    // Whole words are compared without a copy.
    let inside = matches!(op, AttrOp::Prefix | AttrOp::Suffix | AttrOp::Substring | AttrOp::DashMatch);
    let (actual, expected) = if ci && inside {
        lower = (actual.to_ascii_lowercase(), expected.to_ascii_lowercase());
        (lower.0.as_str(), lower.1.as_str())
    } else {
        (actual, expected)
    };
    match op {
        AttrOp::Exists => true,
        AttrOp::Equals => eq(actual, expected),
        AttrOp::Includes => !expected.is_empty() && actual.split_ascii_whitespace().any(|w| eq(w, expected)),
        AttrOp::DashMatch => eq(actual, expected) || actual.strip_prefix(expected).is_some_and(|rest| rest.starts_with('-')),
        AttrOp::Prefix => !expected.is_empty() && actual.starts_with(expected),
        AttrOp::Suffix => !expected.is_empty() && actual.ends_with(expected),
        AttrOp::Substring => !expected.is_empty() && actual.contains(expected),
    }
}
