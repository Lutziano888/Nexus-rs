//! The cascade: rule index, selector matching, cascading, `var()` substitution and
//! computed values. The DOM is walked iteratively in tree order, so parents are always
//! styled before their children.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use cssparser::{Parser, Token};
use nexus_dom::{Change, Document, LocalName, NodeId, NodeMap, NodeSet};

use crate::{ShadowC, TransformOp, TransformOpC};
use crate::bloom::AncestorFilter;
use crate::computed::{
    BgSizeC, ComputedStyle, ContentC, ContentPart, CustomProps, InheritedStyle, LineHeightC, MaxSizeC, ResetStyle, SizeC, VerticalAlignC,
    FONT_SIZE_TABLE, MEDIUM,
};
use crate::declarations::{parse_declaration_block, DeclarationBlock};
use crate::selectors::{Extent, Places, Reach, SelectorList};
use crate::font_units::{FontMeasure, FontUnits, KnownFonts};
use crate::counters;
use crate::hash::{FastBuild, FastMap};
use crate::hints::presentational_hints;
use crate::values::take_font_units_used;
use crate::computed::{DecoThicknessC, TrackBoundC, TrackEntryC, TrackSizeC, UnderlineOffsetC};
use crate::properties::{TrackBound, TrackEntry, TrackSize};
use crate::interner::Interner;
use crate::media::Device;
use crate::properties::{
    parse_property, AccentColor, CaretColor, AspectRatio, SvgFill, BgPos, BgSize, BorderStyle, Content, ContentItem,
    CssWideKeyword, Display, Float, FontSize, FontWeight,
    LineHeight, LonghandId, MaxSize, Overflow, Position, PropertyDeclaration, Quotes, Size, TextDecorationThickness,
    TextUnderlineOffset, UnparsedValue, VerticalAlign,
};
use crate::selectors::{flat_chain, matches_in, Bucket, HasMemo, MatchContext, PseudoElement, RuleKey, Selector};
use crate::table::StyleTable;
use crate::stylesheet::{CssRule, Origin, Stylesheet};
use crate::values::{err, Color, Context, Ink, Length, LengthPercentage, PErr, F32, LP};

/// Number of longhands.
const N: usize = LonghandId::ALL.len();
/// Upper bound for the text one `var()` substitution may produce.
const MAX_SUBSTITUTION: usize = 64 * 1024;
/// Upper bound for the text all `var()` substitutions of one document may produce, custom
/// properties included; past it they fail as invalid. Bounds time and memory on hostile
/// pages; real pages use a small fraction (see corpus/BASELINE.md).
const PAGE_SUBSTITUTION_BUDGET: usize = 16 << 20;
/// Upper bound for nesting while substituting (blocks plus custom-property references);
/// every level is a few stack frames.
const MAX_NESTING: usize = 100;
/// Bytes charged to the page budget per stored custom-property entry.
const ENTRY_BYTES: usize = std::mem::size_of::<(Arc<str>, Option<Arc<str>>)>() + 8;
/// A map with more own changes than this is flattened (once, shared) before other maps
/// derive from it, so deriving never copies more than this many entries.
const MAX_OWN: usize = 64;

/// The styles of one kind of pseudo-element, by element; shared as long as they stay the same.
type Pseudos = Arc<NodeMap<ComputedStyle>>;

/// Computed styles of one document, indexed by node.
#[derive(Clone)]
pub struct StyleMap {
    styles: StyleTable,
    before: Pseudos,
    after: Pseudos,
    placeholder: Pseudos,
    /// `::selection` styles, only present when a rule sets one.
    selection: Pseudos,
    /// What each `:has()` said when these styles were computed (see [`has_changed_nodes`]).
    has: HasMemo,
    /// The counters that texts in these styles (or earlier ones) ask for.
    counted: counters::Asked,
    /// What the user was doing when these styles were computed.
    state: State,
}

/// An interaction with the elements it is about: each one and those it was shown in at the time, which another place in
/// the tree changes.
#[derive(Clone, Default, PartialEq)]
struct State {
    ix: Interaction,
    /// Of the focus, the mouse and the press.
    chains: [Vec<NodeId>; 3],
}

impl State {
    fn new(doc: &Document, ix: Interaction) -> State {
        State { ix, chains: [ix.focus, ix.hover, ix.active].map(|n| n.map(|n| flat_chain(doc, n)).unwrap_or_default()) }
    }

    fn context(&self) -> MatchContext {
        let mut cx = self.ix.context();
        cx.set_chains(&self.chains);
        cx
    }
}

/// The rules of the shadow trees of a document, by shadow root. A tree without an entry has only the browser's own.
#[derive(Default)]
pub struct Scopes {
    /// The browser's rules alone: they hold in every shadow tree.
    browser: Option<Arc<RuleIndex>>,
    trees: HashMap<NodeId, Arc<RuleIndex>>,
    /// What all these rules can look at.
    reach: Reach,
    /// The fonts that `ch` and `ex` refer to.
    pub units: Arc<FontUnits>,
    /// What one computation of the page's styles leaves for the next.
    pub memory: Arc<StyleMemory>,
}

/// Holds the styles computed for a page, by the rules they come from: the next elements with the same rules in the same
/// surroundings get them again. For one page; it only saves time.
#[derive(Default)]
pub struct StyleMemory(std::sync::Mutex<Option<Box<Memory>>>);

impl StyleMemory {
    /// The next computation starts with nothing (to compare against).
    pub fn forget(&self) {
        self.take();
    }

    fn take(&self) -> Option<Box<Memory>> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
    }

    fn put(&self, memory: Box<Memory>) {
        *self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(memory);
    }
}

impl Scopes {
    /// `browser` is the index of the user-agent sheets, `trees` the rules of each shadow root's own sheets.
    pub fn new(browser: Arc<RuleIndex>, trees: HashMap<NodeId, Arc<RuleIndex>>) -> Self {
        let mut reach = Reach::default();
        let mut seen = HashSet::new();
        for t in trees.values() {
            if seen.insert(Arc::as_ptr(t)) {
                reach.merge(&t.reach);
            }
        }
        Scopes { browser: Some(browser), trees, reach, units: Arc::default(), memory: Arc::default() }
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    fn browser_only(device: &Device) -> Self {
        Scopes { browser: Some(Arc::new(RuleIndex::new(&[crate::ua_stylesheet()], device))), ..Scopes::default() }
    }
}

/// The styles that boxes are made from, as they were at some time.
#[derive(Clone)]
pub struct StyleShot {
    styles: StyleTable,
    pseudos: [Pseudos; 3],
}

impl StyleMap {
    /// See [`StyleMap::unlike`].
    pub fn shot(&self) -> StyleShot {
        StyleShot { styles: self.styles.clone(), pseudos: [&self.before, &self.after, &self.placeholder].map(Arc::clone) }
    }

    /// The elements that have another style now than in `old`, or a pseudo-element of theirs has.
    pub fn unlike(&self, old: &StyleShot) -> Vec<NodeId> {
        let mut equal = FastMap::default();
        let mut other = |a: Option<&ComputedStyle>, b: Option<&ComputedStyle>| match (a, b) {
            (Some(a), Some(b)) => !same_style(a, b, &mut equal),
            (a, b) => a.is_some() || b.is_some(),
        };
        let mut out: Vec<NodeId> = self.styles.unlike(&old.styles).filter(|&n| other(self.styles.get(n), old.styles.get(n))).collect();
        for (new, old) in [&self.before, &self.after, &self.placeholder].into_iter().zip(&old.pseudos) {
            if !Arc::ptr_eq(new, old) {
                out.extend(new.iter().filter(|(n, s)| other(Some(s), old.get(n))).map(|(&n, _)| n));
                out.extend(old.keys().filter(|n| !new.contains_key(n)));
            }
        }
        out
    }

    /// Style of an element; `None` for non-elements and elements inside `display: none`.
    pub fn get(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(id)
    }

    /// The style of an element for changing it (animations).
    pub fn get_mut(&mut self, id: NodeId) -> Option<&mut ComputedStyle> {
        self.styles.get_mut(id)
    }

    fn forget_pseudos(&mut self, id: NodeId) {
        for pseudo in self.pseudos() {
            if pseudo.contains_key(&id) {
                Arc::make_mut(pseudo).remove(&id);
            }
        }
    }

    fn pseudos(&mut self) -> [&mut Pseudos; 4] {
        [&mut self.before, &mut self.after, &mut self.placeholder, &mut self.selection]
    }

    /// The element is not shown any more.
    fn forget(&mut self, id: NodeId) {
        self.styles.set(id, None);
        self.forget_pseudos(id);
    }

    /// Number of node slots (the arena size when the styles were computed).
    pub fn len(&self) -> usize {
        self.styles.len()
    }

    pub fn is_empty(&self) -> bool {
        self.styles.is_empty()
    }

    /// The styles of the elements by themselves.
    pub fn table(&self) -> &StyleTable {
        &self.styles
    }

    /// Whether the styles of all pseudo-elements (`::before`, `::after`, `::placeholder`, `::selection`) are the same.
    pub fn same_pseudos(&self, other: &StyleMap) -> bool {
        let pairs = [(&self.before, &other.before), (&self.after, &other.after), (&self.placeholder, &other.placeholder), (&self.selection, &other.selection)];
        pairs.iter().all(|(a, b)| Arc::ptr_eq(a, b) || a == b)
    }

    /// `::before` style, only present when it generates content.

    pub fn before(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.before.get(&id)
    }

    /// `::after` style, only present when it generates content.
    pub fn after(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.after.get(&id)
    }

    /// `::placeholder` style, only present when a rule sets one.
    pub fn placeholder(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.placeholder.get(&id)
    }

    /// `::selection` style, only present when a rule sets one. It becomes visible with text selection.
    pub fn selection(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.selection.get(&id)
    }

    /// Number of distinct (inherited, reset) style structs in use by elements.
    pub fn distinct(&self) -> (usize, usize) {
        let mut inherited = HashSet::new();
        let mut reset = HashSet::new();
        for s in self.styles.iter() {
            inherited.insert(Arc::as_ptr(&s.inherited));
            reset.insert(Arc::as_ptr(&s.reset));
        }
        (inherited.len(), reset.len())
    }

    /// Entries stored by the distinct custom-property maps in use (a measure of their memory).
    pub fn custom_entries(&self) -> usize {
        let mut seen = HashSet::new();
        let mut n = 0;
        for s in self.styles.iter() {
            let mut map = s.custom.as_ref();
            while let Some(c) = map {
                if !seen.insert(Arc::as_ptr(c)) {
                    break;
                }
                n += c.stored();
                map = c.base();
            }
        }
        n
    }
}

/// Computes the style of every rendered element of `doc`. `sheets` are in cascade order
/// (user-agent sheet first, then author sheets in document order).
pub fn compute_styles(doc: &Document, sheets: &[&Stylesheet], device: &Device) -> StyleMap {
    compute_styles_with(doc, sheets, device, None)
}

/// Like [`compute_styles`], with `focused` as the element that has the focus (`:focus`,
/// `:focus-visible`, `:focus-within`).
pub fn compute_styles_with(
    doc: &Document,
    sheets: &[&Stylesheet],
    device: &Device,
    focused: Option<NodeId>,
) -> StyleMap {
    compute_styles_in(doc, sheets, device, Interaction { focus: focused, ..Interaction::default() })
}

/// What the user is doing with the page: the elements that `:focus`, `:hover` and `:active` refer to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Interaction {
    pub focus: Option<NodeId>,
    /// The element under the mouse; `:hover` matches it and its ancestors.
    pub hover: Option<NodeId>,
    /// The element being pressed; `:active` matches it and its ancestors.
    pub active: Option<NodeId>,
}

impl Interaction {
    fn context(self) -> MatchContext {
        MatchContext::with_state(self.focus, self.hover, self.active)
    }
}

/// Computes the styles of all elements.
pub fn compute_styles_in(doc: &Document, sheets: &[&Stylesheet], device: &Device, ix: Interaction) -> StyleMap {
    compute_impl(doc, &RuleIndex::new(sheets, device), &Scopes::default(), device, ix, None)
}

/// [`compute_styles_in`] with an index built before from the same sheets and device.
pub fn compute_styles_indexed(doc: &Document, index: &RuleIndex, scopes: &Scopes, device: &Device, ix: Interaction) -> StyleMap {
    compute_impl(doc, index, scopes, device, ix, None)
}

/// The styles of `old` with those of the `dirty` elements computed again for `ix`, and of the elements below them
/// as far as a changed style reaches them by inheritance. The same as [`compute_styles_in`] if `dirty` holds every
/// element whose own rules match differently (see [`state_changed_nodes`]).
pub fn recompute_styles(
    doc: &Document,
    index: &RuleIndex,
    scopes: &Scopes,
    device: &Device,
    ix: Interaction,
    old: &StyleMap,
    dirty: &[NodeId],
) -> StyleMap {
    let set: NodeSet = dirty.iter().copied().collect();
    compute_impl(doc, index, scopes, device, ix, Some((old, &set)))
}

/// [`recompute_styles`] for when it is known which nodes were taken out of the document since `old` was computed: `gone`
/// (see [`gone_nodes`]). Only the `dirty` elements and what a changed style reaches are looked at, so it takes as long as
/// the change is large, however large the page is.
#[allow(clippy::too_many_arguments)]
pub fn recompute_changed(
    doc: &Document,
    index: &RuleIndex,
    scopes: &Scopes,
    device: &Device,
    ix: Interaction,
    old: &StyleMap,
    dirty: &[NodeId],
    gone: &[NodeId],
) -> StyleMap {
    let browser_only;
    let scopes = if doc.has_shadows() && scopes.browser.is_none() {
        browser_only = Scopes::browser_only(device);
        &browser_only
    } else {
        scopes
    };
    let mut pass = Pass::new(doc, index, scopes, device, ix);
    pass.go_on_from(old);
    for &n in gone.iter().filter(|&&n| !doc.is_connected(n)) {
        for d in doc.descendants_deep(n) {
            if pass.map.styles.get(d).is_some() {
                pass.map.forget(d);
            }
        }
    }
    // Parents before children: what is above an element is final when its turn comes.
    let mut depths: NodeMap<Option<u32>> = NodeMap::from_iter([(doc.root(), Some(0))]);
    let mut due: Vec<(u32, NodeId)> = dirty.iter().filter_map(|&n| Some((depth(&pass.flat, n, &mut depths)?, n))).collect();
    due.sort_unstable_by_key(|&(depth, n)| (depth, n.index()));
    let mut done = NodeBits::of(doc);
    let mut below = Vec::new();
    for (_, n) in due {
        below.push(n);
        while let Some(el) = below.pop() {
            if doc.element(el).is_none() || !done.insert(el) {
                continue;
            }
            let was = old.get(el);
            let parent = pass.flat.parent_element(el);
            if parent.is_some_and(|p| pass.map.styles.get(p).is_none_or(|s| s.reset.display == Display::None)) {
                // In something that is not shown.
                if was.is_some() {
                    pass.map.forget(el);
                    pass.push_children(el, &mut below);
                }
                continue;
            }
            let item = parent.is_some_and(|p| holds_items(&pass.flat, &pass.map, p));
            let was_item = parent.is_some_and(|p| holds_items(&pass.flat, old, p));
            pass.map.forget_pseudos(el);
            let items = pass.one(el, parent, item);
            let same = was.is_some_and(|o| {
                items == makes_items(o, was_item) && pass.map.styles.get(el).is_some_and(|s| same_style(o, s, &mut pass.equal))
            });
            if !same {
                pass.push_children(el, &mut below);
            }
        }
    }
    pass.finish(Some(old))
}

/// A set of nodes of one document, for passes that ask about many of them.
struct NodeBits(Vec<u64>);

impl NodeBits {
    /// The empty set.
    fn of(doc: &Document) -> NodeBits {
        NodeBits(vec![0; doc.len() / 64 + 1])
    }

    /// Whether `n` was not in it.
    fn insert(&mut self, n: NodeId) -> bool {
        let (word, bit) = (&mut self.0[n.index() / 64], 1 << (n.index() % 64));
        let new = *word & bit == 0;
        *word |= bit;
        new
    }
}

/// How deep in the document `n` is shown; `None` if it is not. `known` has what was found so far, the root to begin with.
fn depth(flat: &nexus_dom::Flat, n: NodeId, known: &mut NodeMap<Option<u32>>) -> Option<u32> {
    let mut way = Vec::new();
    let mut at = Some(n);
    let mut depth = None;
    while let Some(n) = at {
        if let Some(&d) = known.get(&n) {
            depth = d;
            break;
        }
        way.push(n);
        at = flat.parent(n);
    }
    for n in way.into_iter().rev() {
        depth = depth.map(|d| d + 1);
        known.insert(n, depth);
    }
    depth
}

/// Whether the children of `el` are items of a flex or grid container with the styles `map`.
fn holds_items(flat: &nexus_dom::Flat, map: &StyleMap, el: NodeId) -> bool {
    let mut at = Some(el);
    while let Some(style) = at.and_then(|n| map.get(n)) {
        if style.reset.display != Display::Contents {
            return is_flex_or_grid(style.reset.display);
        }
        at = at.and_then(|n| flat.parent_element(n));
    }
    false
}

/// The nodes that `changes` (with `loose`, see `Document::take_loose`) may have taken out of the document, for
/// [`recompute_changed`]. `None`: other nodes than the changed ones may be shown now, or no longer be.
pub fn gone_nodes(doc: &Document, changes: &[Change], loose: Vec<NodeId>) -> Option<Vec<NodeId>> {
    let mut gone = loose;
    let shadows = doc.has_shadows();
    let slots = |n: NodeId| doc.descendants(n).any(|n| doc.local_name(n) == Some("slot"));
    if shadows && gone.iter().any(|&n| slots(n)) {
        return None;
    }
    // (A host without children has nothing to show in its slots.)
    let shows = |host: Option<NodeId>| host.is_some_and(|host| doc.node(host).first_child.is_some());
    for change in changes {
        // What a slot shows depends on the other slots and on the children of the host.
        let slotting = shadows
            && match *change {
                Change::Attr(n, ref name) => &**name == "slot" || (&**name == "name" && doc.local_name(n) == Some("slot")),
                Change::Added(n) => doc.node(n).parent.is_some_and(|p| doc.shadow_root(p).is_some()) || (shows(doc.containing_shadow(n).and_then(|root| doc.shadow_host(root))) && slots(n)),
                Change::Removed { parent, node, .. } => doc.shadow_root(parent).is_some() || slots(node),
                Change::Shadow(host) => shows(Some(host)),
                Change::Text(_) => false,
            };
        if slotting {
            return None;
        }
        if let Change::Removed { node, .. } = *change {
            gone.push(node);
        }
    }
    Some(gone)
}

/// The elements whose rules may match differently after `changes` (see `Document::take_changes`): the changed
/// element and what is below it (descendant and child selectors), and as far as the rules of `reach` look at
/// siblings and parents, those too. Give it to [`recompute_styles`].
pub fn dirty_for_changes(doc: &Document, changes: &[Change], reach: &Reach) -> Vec<NodeId> {
    struct Dirty<'d> {
        doc: &'d Document,
        flat: nexus_dom::Flat<'d>,
        seen: NodeBits,
        /// What is below these is `seen` too.
        whole: NodeBits,
        out: Vec<NodeId>,
    }
    impl Dirty<'_> {
        fn one(&mut self, n: NodeId) {
            if self.doc.element(n).is_some() && self.seen.insert(n) {
                self.out.push(n);
            }
        }
        /// `n` and what is below it.
        fn subtree(&mut self, n: NodeId) {
            if !self.whole.insert(n) {
                return;
            }
            for d in self.flat.descendants(n) {
                self.one(d);
                self.whole.insert(d);
            }
        }
        /// What the answers to `asked` about `n` reach.
        fn place(&mut self, n: NodeId, asked: &[&Places]) {
            if self.doc.element(n).is_none() {
                return;
            }
            match asked.iter().map(|p| p.extent(self.doc, n)).fold(Extent::Nothing, |a, b| if a == Extent::Below || b == Extent::Nothing { a } else { b }) {
                Extent::Nothing => {}
                Extent::Itself => self.one(n),
                Extent::Below => self.subtree(n),
            }
        }
        /// The siblings from `first` on, as far as `asked` is about them.
        fn following(&mut self, first: Option<NodeId>, asked: &[&Places]) {
            let mut cur = first;
            while let Some(s) = cur {
                self.place(s, asked);
                cur = self.doc.node(s).next_sibling;
            }
        }
        /// `p` may have become empty or not empty (`:empty`), unless it has a child that was there before and is
        /// not empty: then it matches as it did. If it may have, what it matches reaches below it and, with `+`
        /// and `~`, after it.
        fn emptiness(&mut self, p: NodeId, touched: &NodeSet, reach: &Reach) {
            if self.doc.element(p).is_none() || reach.if_empty.extent(self.doc, p) == Extent::Nothing {
                return;
            }
            let steady = self.doc.children(p).any(|c| {
                !touched.contains(&c)
                    && match &self.doc.node(c).data {
                        nexus_dom::NodeData::Comment(_) => false,
                        nexus_dom::NodeData::Text(t) => !t.is_empty(),
                        _ => true,
                    }
            });
            if !steady {
                self.place(p, &[&reach.if_empty]);
                if reach.sibling_combinator {
                    self.following(self.doc.node(p).next_sibling, &[&reach.after_sibling]);
                }
            }
        }
        /// The siblings before `from` (walking back): all of them, or only the nearest element.
        fn preceding(&mut self, from: Option<NodeId>, reach: &Reach) {
            let mut cur = from;
            let mut nearest = true;
            while let Some(s) = cur {
                if self.doc.element(s).is_some() {
                    if nearest {
                        self.place(s, &[&reach.at_end, &reach.from_end, &reach.after_sibling]);
                    } else {
                        // One further up may have decided about it.
                        self.place(s, &[&reach.from_end, &reach.after_sibling]);
                    }
                    nearest = false;
                    if !reach.nth_from_end {
                        break;
                    }
                }
                cur = self.doc.node(s).prev_sibling;
            }
        }
    }
    let mut d = Dirty { doc, flat: doc.flat(), seen: NodeBits::of(doc), whole: NodeBits::of(doc), out: Vec::new() };
    // What was added or had its text changed: these are not what a parent's emptiness stood on before.
    let touched: NodeSet = if reach.empty {
        changes
            .iter()
            .filter_map(|c| match *c {
                Change::Added(n) | Change::Text(n) => Some(n),
                _ => None,
            })
            .collect()
    } else {
        NodeSet::default()
    };
    let siblings_after = reach.sibling_combinator || reach.nth_from_start;
    let after = [&reach.after_sibling, &reach.from_start];
    let siblings_before = reach.nth_from_end || reach.last_child;
    for change in changes {
        match *change {
            Change::Attr(n, ref name) => {
                if !doc.is_connected(n) {
                    continue;
                }
                // Only a name that rules ask about on other elements (and the table attributes the cells take
                // their padding and border from) reaches below and beside the element.
                let wide = reach.ancestor_attrs.contains(&**name) || matches!(&**name, "cellpadding" | "border" | "slot");
                // Another name for a slot: other children of the host are shown in it, and what they inherit.
                if &**name == "name" && doc.local_name(n) == Some("slot") {
                    if let Some(host) = doc.containing_shadow(n).and_then(|r| doc.shadow_host(r)) {
                        d.subtree(host);
                    }
                }
                if wide {
                    d.subtree(n);
                    if reach.sibling_combinator {
                        d.following(doc.node(n).next_sibling, &[&reach.after_sibling]);
                    }
                } else {
                    d.one(n);
                }
            }
            Change::Added(n) => {
                if !doc.is_connected(n) {
                    continue;
                }
                d.subtree(n);
                if siblings_after {
                    d.following(doc.node(n).next_sibling, &after);
                }
                if siblings_before {
                    d.preceding(doc.node(n).prev_sibling, reach);
                }
                if reach.empty {
                    if let Some(p) = doc.node(n).parent {
                        d.emptiness(p, &touched, reach);
                    }
                }
            }
            Change::Shadow(host) => {
                if doc.is_connected(host) {
                    d.subtree(host);
                }
            }
            Change::Removed { parent, next, node } => {
                if !doc.is_connected(parent) {
                    continue;
                }
                // What a slot showed may be shown in another one now.
                if let Some(host) = doc.containing_shadow(parent).and_then(|r| doc.shadow_host(r)) {
                    if doc.descendants(node).any(|n| doc.local_name(n) == Some("slot")) {
                        d.subtree(host);
                    }
                }
                let next = next.filter(|&x| doc.node(x).parent == Some(parent));
                if siblings_after {
                    d.following(next, &after);
                }
                if siblings_before {
                    let before = match next {
                        Some(x) => doc.node(x).prev_sibling,
                        None => doc.node(parent).last_child,
                    };
                    d.preceding(before, reach);
                }
                if reach.empty {
                    d.emptiness(parent, &touched, reach);
                }
            }
            Change::Text(n) => {
                if reach.empty && doc.is_connected(n) {
                    if let Some(p) = doc.node(n).parent {
                        d.emptiness(p, &touched, reach);
                    }
                }
            }
        }
    }
    d.out
}

/// The elements whose rules match differently for `before` and for `after`, among those a change of the focus,
/// hover or press can reach: the elements that changed state, what is below them and what follows them among
/// their siblings. Only rules that name such a state (`:hover` …) are looked at.
pub fn state_changed_nodes(
    doc: &Document,
    sheets: &[&Stylesheet],
    scopes: &Scopes,
    device: &Device,
    before: Interaction,
    after: Interaction,
) -> Vec<NodeId> {
    state_changed(doc, sheets, scopes, device, &State::new(doc, before), &State::new(doc, after))
}

/// [`state_changed_nodes`] from what was so when `styles` were computed to `now`. That differs too when the element
/// under the mouse (or with the focus) is in another place of the document, or out of it.
pub fn state_changed_since(doc: &Document, sheets: &[&Stylesheet], scopes: &Scopes, device: &Device, styles: &StyleMap, now: Interaction) -> Vec<NodeId> {
    state_changed(doc, sheets, scopes, device, &styles.state, &State::new(doc, now))
}

fn state_changed(doc: &Document, sheets: &[&Stylesheet], scopes: &Scopes, device: &Device, before: &State, after: &State) -> Vec<NodeId> {
    if before == after {
        return Vec::new();
    }
    let mut stateful = Vec::new();
    for sheet in sheets {
        stateful_selectors(&sheet.rules, device, &mut stateful);
    }
    let scoped = doc.has_shadows() && scopes.trees.values().any(|t| t.stateful);
    if stateful.is_empty() && !scoped {
        return Vec::new();
    }
    // The elements whose own state flips: the chains from each changed element up.
    let mut flipped: NodeSet = NodeSet::default();
    for (ca, cb) in before.chains.iter().zip(&after.chains) {
        if ca != cb {
            flipped.extend(ca.iter().filter(|n| !cb.contains(n)));
            flipped.extend(cb.iter().filter(|n| !ca.contains(n)));
        }
    }
    // Most state rules are for other elements than these: drop them before looking at the document. The focused
    // element stays on the chain when the focus moves below it, so it counts as well.
    let mut names = AncestorFilter::default();
    for &n in flipped.iter().chain(before.ix.focus.iter()).chain(after.ix.focus.iter()) {
        names.add(doc, n);
    }
    let mut live: NameMap<Vec<&Selector>> = NameMap::default();
    let mut live_universal: Vec<&Selector> = Vec::new();
    // A name may be an id in one selector and a class in another: the key carries which.
    let key = |kind: char, name: &str| format!("{kind}{name}").into_boxed_str();
    for sel in stateful.into_iter().filter(|s| s.state_may_change(&names)) {
        let k = match sel.key() {
            RuleKey::Id(k) => key('#', &k),
            RuleKey::Class(k) => key('.', &k),
            RuleKey::Tag(k) => key('<', &k),
            RuleKey::Universal => {
                live_universal.push(sel);
                continue;
            }
        };
        live.entry(k).or_default().push(sel);
    }
    if live.is_empty() && live_universal.is_empty() && !scoped {
        return Vec::new();
    }
    // Candidates: each flipped element and what is below it; with `+` or `~` also the siblings after it with what is
    // below them (in a list of videos those are all the videos further down).
    let beside = scoped || live.values().flatten().chain(&live_universal).any(|s| s.looks_at_siblings());
    let mut candidates: Vec<NodeId> = Vec::new();
    let mut seen: NodeSet = NodeSet::default();
    let flat = doc.flat();
    let mut add_subtree = |root: NodeId, out: &mut Vec<NodeId>| {
        for n in flat.descendants(root) {
            if doc.element(n).is_some() && seen.insert(n) {
                out.push(n);
            }
        }
    };
    for &f in &flipped {
        add_subtree(f, &mut candidates);
        let mut next = doc.node(f).next_sibling.filter(|_| beside);
        while let Some(s) = next {
            add_subtree(s, &mut candidates);
            next = doc.node(s).next_sibling;
        }
    }
    let (mut a, mut b) = (before.context(), after.context());
    let anything = AncestorFilter::anything();
    candidates
        .into_iter()
        .filter(|&el| {
            if scoped {
                let (mut x, mut y) = (Vec::new(), Vec::new());
                scopes.collect(doc, &flat, el, &anything, &mut a, &mut x);
                scopes.collect(doc, &flat, el, &anything, &mut b, &mut y);
                if x.len() != y.len() || x.iter().zip(&y).any(|(x, y)| !std::ptr::eq(*x, *y)) {
                    return true;
                }
            }
            let mut differs = |sel: &&Selector| matches_in(sel, doc, el, &mut a) != matches_in(sel, doc, el, &mut b);
            let mut in_bucket = |kind: char, name: &str| live.get(&key(kind, name)).is_some_and(|l| l.iter().any(&mut differs));
            doc.id_of(el).is_some_and(|id| in_bucket('#', id))
                || doc.class_of(el).is_some_and(|c| c.split_ascii_whitespace().any(|c| in_bucket('.', c)))
                || doc.local_name(el).is_some_and(|t| in_bucket('<', &t.to_ascii_lowercase()))
                || live_universal.iter().any(differs)
        })
        .collect()
}

/// The elements a `:has()` now answers differently for than when `styles` were computed (with what depends on that),
/// after `changes` in the document or, without them, after a change of the focus, hover or press to `ix`. The answers
/// in `styles` are brought up to date. Add them to the elements for [`recompute_styles`].
pub fn has_changed_nodes(doc: &Document, styles: &mut StyleMap, reaches: &[&Reach], ix: Interaction, changes: Option<&[Change]>) -> Vec<NodeId> {
    if styles.has.is_empty() {
        return Vec::new();
    }
    // Everything around what changed: only there can an answer be another one.
    let mut around: NodeSet = NodeSet::default();
    for change in changes.unwrap_or_default() {
        let from = match *change {
            Change::Attr(n, ref name) => {
                if !reaches.iter().any(|r| r.has_attrs.contains(&**name)) {
                    continue;
                }
                n
            }
            Change::Added(n) | Change::Text(n) | Change::Shadow(n) => n,
            Change::Removed { parent, .. } => parent,
        };
        let mut cur = Some(from);
        while let Some(n) = cur.filter(|&n| around.insert(n)) {
            cur = doc.node(n).parent;
        }
    }
    let mut cx = ix.context();
    let mut out = Vec::new();
    let flat = doc.flat();
    for ((at, el), (has, was)) in &mut styles.has {
        // Below it, or with `+` and `~` beside it.
        let near = |n: &NodeId| around.contains(n) || (has.looks_beside() && doc.node(*n).parent.is_some_and(|p| around.contains(&p)));
        if (changes.is_some() && !near(el)) || (changes.is_none() && !has.is_stateful()) {
            continue;
        }
        cx.clear_memo();
        let now = has.answer(doc, *el, &mut cx);
        if std::mem::replace(was, now) == now {
            continue;
        }
        if reaches.iter().any(|r| r.has_elsewhere.contains(at)) {
            out.extend(flat.descendants(*el));
            if reaches.iter().any(|r| r.sibling_combinator) {
                let after = std::iter::successors(doc.node(*el).next_sibling, |&n| doc.node(n).next_sibling);
                out.extend(after.flat_map(|n| flat.descendants(n)));
            }
        } else {
            out.push(*el);
        }
    }
    out.retain(|&n| doc.element(n).is_some());
    out
}

/// The selectors that name `:hover`, `:active` or a focus state, in the rules that apply on `device`.
fn stateful_selectors<'a>(rules: &'a [CssRule], device: &Device, out: &mut Vec<&'a Selector>) {
    for rule in rules {
        match rule {
            CssRule::Style(r) => out.extend(r.selectors.0.iter().filter(|s| s.pseudo_element() != Some(PseudoElement::Other) && s.is_stateful())),
            CssRule::Media(query, inner) => {
                if query.evaluate(device) {
                    stateful_selectors(inner, device, out);
                }
            }
            CssRule::Import(..) | CssRule::FontFace(_) | CssRule::Keyframes(_) => {}
        }
    }
}

/// `a == b`, remembering how two sets of custom properties compared (they are `Arc`s kept alive by the caller).
fn same_style(a: &ComputedStyle, b: &ComputedStyle, equal: &mut FastMap<(usize, usize), bool>) -> bool {
    (Arc::ptr_eq(&a.inherited, &b.inherited) || a.inherited == b.inherited)
        && (Arc::ptr_eq(&a.reset, &b.reset) || a.reset == b.reset)
        && match (&a.custom, &b.custom) {
            (None, None) => true,
            (Some(x), Some(y)) => {
                Arc::ptr_eq(x, y) || *equal.entry((Arc::as_ptr(x) as usize, Arc::as_ptr(y) as usize)).or_insert_with(|| x.same_as(y))
            }
            _ => false,
        }
}

/// One computation of styles, element by element.
struct Pass<'a> {
    doc: &'a Document,
    index: &'a RuleIndex,
    scopes: &'a Scopes,
    shadows: bool,
    flat: nexus_dom::Flat<'a>,
    styler: Styler<'a>,
    cx: MatchContext,
    /// What is computed so far.
    map: StyleMap,
    /// The names on each element and its ancestors, to reject selectors for its children early.
    filters: Filters,
    /// Custom property sets already compared (a page has a thousand of them on most elements, shared by many).
    equal: FastMap<(usize, usize), bool>,
    matched: Vec<&'a IndexedRule>,
    /// Those for the element itself and for its pseudo-elements.
    main: Vec<&'a IndexedRule>,
    before: Vec<&'a IndexedRule>,
    after: Vec<&'a IndexedRule>,
    placeholder: Vec<&'a IndexedRule>,
    selection: Vec<&'a IndexedRule>,
    hints: Vec<PropertyDeclaration>,
}

impl<'a> Pass<'a> {
    fn new(doc: &'a Document, index: &'a RuleIndex, scopes: &'a Scopes, device: &Device, ix: Interaction) -> Pass<'a> {
        let mut styles = StyleTable::default();
        styles.grow(doc.len());
        Pass {
            doc,
            index,
            scopes,
            shadows: doc.has_shadows(),
            flat: doc.flat(),
            styler: Styler::new(doc, device, scopes),
            cx: ix.context(),
            map: StyleMap {
                styles,
                before: Pseudos::default(),
                after: Pseudos::default(),
                placeholder: Pseudos::default(),
                selection: Pseudos::default(),
                has: HasMemo::default(),
                counted: counters::Asked::default(),
                state: State::new(doc, ix),
            },
            filters: Filters { made: Vec::new(), at: NodeMap::default() },
            equal: FastMap::default(),
            matched: Vec::new(),
            main: Vec::new(),
            before: Vec::new(),
            after: Vec::new(),
            placeholder: Vec::new(),
            selection: Vec::new(),
            hints: Vec::new(),
        }
    }

    /// Starts with the styles of `old`: what is computed anew or no longer shown is replaced or taken out.
    fn go_on_from(&mut self, old: &StyleMap) {
        self.cx.has = old.has.clone();
        let map = &mut self.map;
        map.styles = old.styles.clone();
        map.styles.grow(self.doc.len());
        (map.before, map.after) = (old.before.clone(), old.after.clone());
        (map.placeholder, map.selection) = (old.placeholder.clone(), old.selection.clone());
        let root = self.doc.element_children(self.doc.root()).next();
        self.styler.root_font_size = root.and_then(|r| old.get(r)).map(|s| s.inherited.font_size.0);
    }

    fn push_children(&self, el: NodeId, out: &mut Vec<NodeId>) {
        out.extend(std::iter::successors(self.flat.first_child(el), |&n| self.flat.next_sibling(n)));
    }

    /// Computes the style of `el`, shown in `parent_node`, whose style is known; `item`: `el` is a flex or grid item.
    /// Returns whether its children are.
    fn one(&mut self, el: NodeId, parent_node: Option<NodeId>, item: bool) -> bool {
        let Pass { doc, index, scopes, flat, styler, cx, map, filters, matched, main, before, after, placeholder, selection, hints, .. } = self;
        let (doc, index, scopes) = (*doc, *index, *scopes);
        let parent = parent_node.and_then(|p| map.styles.get(p)).cloned();
        for list in [&mut *matched, main, before, after, placeholder, selection] {
            list.clear();
        }
        cx.clear_memo();
        let filter = parent_node.map(|p| filters.below(doc, flat, p)).unwrap_or_default();
        if self.shadows {
            // The rules of the element's own tree are stronger than those of the shadow trees it is a host or a slotted
            // child in.
            scopes.collect(doc, flat, el, &filter, cx, matched);
            if doc.containing_shadow(el).is_none() {
                index.collect(doc, el, &filter, cx, matched);
            }
            index.collect_part(doc, el, &filter, cx, matched, None);
        } else {
            index.collect(doc, el, &filter, cx, matched);
        }
        for &r in matched.iter() {
            match r.selector().pseudo_element() {
                None => main.push(r),
                Some(PseudoElement::Before) => before.push(r),
                Some(PseudoElement::After) => after.push(r),
                Some(PseudoElement::Placeholder) => placeholder.push(r),
                Some(PseudoElement::Selection) => selection.push(r),
                Some(PseudoElement::Other) => {}
            }
        }

        let inline = doc.attr(el, "style").map(parse_declaration_block);
        hints.clear();
        presentational_hints(doc, el, hints);
        let style = styler.compute(parent.as_ref(), item, main, hints, inline.as_ref(), el, parent_node.is_none());
        let items = makes_items(&style, item);
        if style.reset.display != Display::None {
            for (rules, target) in [(&*before, &mut map.before), (&*after, &mut map.after)] {
                if rules.is_empty() {
                    continue;
                }
                let pseudo = styler.compute(Some(&style), items, rules, &[], None, el, false);
                if matches!(pseudo.reset.content, ContentC::Items(_)) && pseudo.reset.display != Display::None {
                    Arc::make_mut(target).insert(el, pseudo);
                }
            }
            for (rules, target) in [(&*placeholder, &mut map.placeholder), (&*selection, &mut map.selection)] {
                if !rules.is_empty() {
                    let pseudo = styler.compute(Some(&style), false, rules, &[], None, el, false);
                    Arc::make_mut(target).insert(el, pseudo);
                }
            }
        }
        map.styles.set(el, Some(style));
        items
    }

    /// What concerns the document as a whole, at the end.
    fn finish(mut self, old: Option<&StyleMap>) -> StyleMap {
        self.styler.memory.rest();
        if self.styler.memory.is_worth_keeping() {
            self.scopes.memory.put(self.styler.memory);
        }
        let mut map = self.map;
        map.has = self.cx.has;
        map.counted = self.styler.counted;
        if let Some(old) = old {
            map.counted.merge(old.counted);
        }
        counters::number(self.doc, &mut map.styles, &mut map.before, &mut map.after, map.counted);
        map
    }
}

fn compute_impl(
    doc: &Document,
    index: &RuleIndex,
    scopes: &Scopes,
    device: &Device,
    ix: Interaction,
    partial: Option<(&StyleMap, &NodeSet)>,
) -> StyleMap {
    let browser_only;
    let scopes = if doc.has_shadows() && scopes.browser.is_none() {
        browser_only = Scopes::browser_only(device);
        &browser_only
    } else {
        scopes
    };
    let mut pass = Pass::new(doc, index, scopes, device, ix);
    if let Some((old, _)) = partial {
        pass.go_on_from(old);
    }
    // Whether the children of each element are items of a flex or grid container (`display: contents` passes it on).
    let mut items = vec![false; doc.len()];
    // Partial: the same as it was before.
    let mut were_items = vec![false; if partial.is_some() { doc.len() } else { 0 }];
    // Partial: how many of the elements that had a style are still in the tree.
    let mut still_there = 0;
    // Partial: which elements got another style than before (their children inherit it).
    let mut changed = vec![false; doc.len()];
    let flat = doc.flat();
    for el in flat.descendants(doc.root()) {
        if doc.element(el).is_none() {
            continue;
        }
        let parent_node = flat.parent_element(el);
        let was = partial.and_then(|(old, _)| old.get(el));
        still_there += usize::from(was.is_some());
        if parent_node.is_some_and(|p| pass.map.styles.get(p).is_none_or(|s| s.reset.display == Display::None)) {
            // In something that is not shown.
            if was.is_some() {
                pass.map.forget(el);
            }
            continue;
        }
        if let Some((_, dirty)) = partial {
            were_items[el.index()] = was.is_some_and(|s| makes_items(s, parent_node.is_some_and(|p| were_items[p.index()])));
            let parent_changed = parent_node.is_some_and(|p| changed[p.index()]);
            // Not shown before (in no slot, say): it has no style to keep.
            let new = pass.shadows && was.is_none();
            if !(dirty.contains(&el) || parent_changed || new) {
                // Not touched: as it was.
                items[el.index()] = was.is_some_and(|s| makes_items(s, parent_node.is_some_and(|p| items[p.index()])));
                continue;
            }
            pass.map.forget_pseudos(el);
        }
        let item = parent_node.is_some_and(|p| items[p.index()]);
        items[el.index()] = pass.one(el, parent_node, item);
        if partial.is_some() {
            // With `display: contents` the children can become items of another container, or no longer be any, while
            // the style between stays the same.
            let same = was.is_some_and(|o| pass.map.styles.get(el).is_some_and(|s| same_style(o, s, &mut pass.equal)));
            changed[el.index()] = items[el.index()] != were_items[el.index()] || !same;
        }
    }
    if let Some((old, _)) = partial.filter(|(old, _)| old.styles.styled() != still_there) {
        // Some are no longer in the tree.
        let there: NodeSet = flat.descendants(doc.root()).collect();
        for gone in old.styles.nodes().filter(|n| !there.contains(n)) {
            pass.map.forget(gone);
        }
    }
    pass.finish(partial.map(|(old, _)| old))
}

/// The names above each element, made when they are first asked for: few are when little changed.
struct Filters {
    made: Vec<AncestorFilter>,
    /// The place of each node in `made`, if they are made.
    at: NodeMap<u32>,
}

impl Filters {
    /// The names of `el` and all that is above it.
    fn below(&mut self, doc: &Document, flat: &nexus_dom::Flat, el: NodeId) -> AncestorFilter {
        let mut missing = Vec::new();
        let mut cur = Some(el);
        while let Some(n) = cur.filter(|n| !self.at.contains_key(n)) {
            missing.push(n);
            cur = flat.parent_element(n);
        }
        let mut filter = cur.map(|n| self.made[self.at[&n] as usize]).unwrap_or_default();
        for n in missing.into_iter().rev() {
            filter.add(doc, n);
            self.at.insert(n, self.made.len() as u32);
            self.made.push(filter);
        }
        filter
    }
}

/// Whether the children of an element with `style` are flex or grid items; `outer`: it is itself where such are.
fn makes_items(style: &ComputedStyle, outer: bool) -> bool {
    is_flex_or_grid(style.reset.display) || (style.reset.display == Display::Contents && outer)
}

// ---------- rule index ----------

struct IndexedRule {
    /// Names the rule: no other rule of any index ever has the same.
    key: u64,
    /// The rule's selectors; this entry is the one at `at`.
    selectors: Arc<SelectorList>,
    at: u32,
    block: Arc<DeclarationBlock>,
    origin: Origin,
    specificity: u32,
    order: u32,
}

/// A rule in a bucket of the index.
struct Slot {
    /// Its place in `RuleIndex::rules`.
    rule: u32,
    /// Names the selector needs on ancestors: most rules are rejected by them, without a look at the rule itself.
    ancestors: [u32; 4],
    /// Names it needs on the element itself, beside that of the bucket.
    own: [u32; 2],
}

type NameMap<V> = FastMap<Box<str>, V>;

impl IndexedRule {
    fn selector(&self) -> &Selector {
        &self.selectors.0[self.at as usize]
    }
}

/// Style rules bucketed by what the rightmost compound asks of the element: an id, a class, an attribute, a tag, being
/// the root, or none of these. `:is(.a, .b)` is in the bucket of each name. The index only depends on the sheets and
/// the device, so a page builds it once for many stylings.
#[derive(Default)]
pub struct RuleIndex {
    rules: Vec<IndexedRule>,
    ids: NameMap<Vec<Slot>>,
    classes: NameMap<Vec<Slot>>,
    attrs: FastMap<LocalName, Vec<Slot>>,
    tags: FastMap<LocalName, Vec<Slot>>,
    root: Vec<Slot>,
    universal: Vec<Slot>,
    /// `:host`, `::slotted()` and `::part()` rules: for elements outside the tree of the sheet.
    hosts: Vec<Slot>,
    slotted: Vec<Slot>,
    parts: Vec<Slot>,
    /// The upper half of the keys of the rules.
    number: u64,
    reach: Reach,
    /// Whether a rule asks for the focus, the mouse or a press.
    stateful: bool,
}

impl Scopes {
    /// What matches `el` in the rules of the shadow trees: its own if it is in one, and those it is the host of, is
    /// shown in a slot of or a named part in; the strongest last.
    fn collect<'s>(&'s self, doc: &Document, flat: &nexus_dom::Flat<'_>, el: NodeId, ancestors: &AncestorFilter, cx: &mut MatchContext, out: &mut Vec<&'s IndexedRule>) {
        let tree = |n: NodeId| doc.containing_shadow(n).and_then(|r| self.trees.get(&r));
        let host_of = |n: NodeId| doc.containing_shadow(n).and_then(|r| doc.shadow_host(r));
        // The slot it is given to may itself be given to a slot further in.
        let slots: Vec<NodeId> = std::iter::successors(flat.slot(el), |&s| flat.slot(s)).collect();
        for &slot in slots.iter().rev() {
            if let Some(rules) = tree(slot) {
                cx.slot = Some(slot);
                cx.host = host_of(slot);
                rules.pick(&rules.slotted, doc, el, ancestors, cx, out);
            }
        }
        cx.slot = None;
        if let Some(rules) = doc.shadow_root(el).and_then(|r| self.trees.get(&r)) {
            cx.host = Some(el);
            rules.pick(&rules.hosts, doc, el, ancestors, cx, out);
        }
        cx.host = None;
        let Some(root) = doc.containing_shadow(el) else { return };
        cx.host = doc.shadow_host(root);
        cx.clear_memo();
        if let Some(rules) = &self.browser {
            rules.collect(doc, el, ancestors, cx, out);
        }
        if let Some(rules) = self.trees.get(&root) {
            rules.collect(doc, el, ancestors, cx, out);
        }
        if let Some(outer) = cx.host {
            if let Some(rules) = tree(outer) {
                rules.collect_part(doc, el, ancestors, cx, out, host_of(outer));
            }
        }
        cx.host = None;
    }
}

impl RuleIndex {
    /// What the rules can look at beyond an element itself (see [`dirty_for_changes`]).
    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    pub fn new(sheets: &[&Stylesheet], device: &Device) -> Self {
        static INDEXES: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        let number = u64::from(INDEXES.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) << 32;
        let mut index = RuleIndex { number, ..RuleIndex::default() };
        let mut order = 0;
        for sheet in sheets {
            index.add(&sheet.rules, sheet.origin, device, &mut order);
        }
        index
    }

    fn add(&mut self, rules: &[CssRule], origin: Origin, device: &Device, order: &mut u32) {
        for rule in rules {
            match rule {
                CssRule::Style(r) => {
                    for (at, selector) in r.selectors.0.iter().enumerate() {
                        if selector.pseudo_element() == Some(PseudoElement::Other) {
                            continue;
                        }
                        selector.note_reach(&mut self.reach);
                        self.stateful |= selector.is_stateful();
                        let at_rules = self.rules.len() as u32;
                        self.rules.push(IndexedRule {
                            key: self.number | u64::from(at_rules),
                            selectors: r.selectors.clone(),
                            at: at as u32,
                            block: r.block.clone(),
                            origin,
                            specificity: selector.specificity(),
                            order: *order,
                        });
                        let ancestors = selector.ancestor_hashes();
                        let slot = |known: Option<&Bucket>| Slot { rule: at_rules, ancestors, own: selector.own_hashes(known) };
                        // `get_mut` first: most keys exist already, and `entry` would allocate a new key each time.
                        let push = |map: &mut NameMap<Vec<Slot>>, k: &str, slot: Slot| match map.get_mut(k) {
                            Some(v) => v.push(slot),
                            None => {
                                map.insert(Box::from(k), vec![slot]);
                            }
                        };
                        if selector.is_for_host() {
                            self.hosts.push(slot(None));
                            continue;
                        }
                        if selector.is_for_slotted() {
                            self.slotted.push(slot(None));
                            continue;
                        }
                        if selector.is_for_part() {
                            self.parts.push(slot(None));
                            continue;
                        }
                        let Some(buckets) = selector.buckets() else {
                            self.universal.push(slot(None));
                            continue;
                        };
                        for bucket in &buckets {
                            let slot = slot(Some(bucket));
                            match bucket {
                                Bucket::Id(k) => push(&mut self.ids, k, slot),
                                Bucket::Class(k) => push(&mut self.classes, k, slot),
                                Bucket::Attr(k) => self.attrs.entry(k.clone()).or_default().push(slot),
                                Bucket::Tag(k) => self.tags.entry(k.clone()).or_default().push(slot),
                                Bucket::Root => self.root.push(slot),
                            }
                        }
                    }
                    *order += 1;
                }
                CssRule::Media(query, inner) => {
                    if query.evaluate(device) {
                        self.add(inner, origin, device, order);
                    }
                }
                CssRule::Import(..) | CssRule::FontFace(_) | CssRule::Keyframes(_) => {}
            }
        }
    }

    /// Those of `list` that match `el`, weakest first.
    fn pick<'s>(&'s self, list: &[Slot], doc: &Document, el: NodeId, ancestors: &AncestorFilter, cx: &mut MatchContext, out: &mut Vec<&'s IndexedRule>) {
        cx.clear_memo();
        let from = out.len();
        let may = list.iter().filter(|r| ancestors.may_contain(&r.ancestors)).map(|r| &self.rules[r.rule as usize]);
        out.extend(may.filter(|r| matches_in(r.selector(), doc, el, cx)));
        out[from..].sort_by_key(|r| (r.specificity, r.order));
    }

    /// The `::part()` rules for `el`, a part of the shadow tree of an element these rules are for; `host`: of the tree
    /// these rules belong to.
    fn collect_part<'s>(&'s self, doc: &Document, el: NodeId, ancestors: &AncestorFilter, cx: &mut MatchContext, out: &mut Vec<&'s IndexedRule>, host: Option<NodeId>) {
        if self.parts.is_empty() || doc.attr(el, "part").is_none() {
            return;
        }
        let Some(part_host) = doc.containing_shadow(el).and_then(|r| doc.shadow_host(r)) else { return };
        // Only the tree around the host reaches its parts.
        if doc.containing_shadow(part_host).and_then(|r| doc.shadow_host(r)) != host {
            return;
        }
        let inner = std::mem::replace(&mut cx.host, host);
        cx.part_host = Some(part_host);
        self.pick(&self.parts, doc, el, ancestors, cx, out);
        cx.part_host = None;
        cx.host = inner;
    }

    /// All rules matching `el`, sorted by (specificity, source order).
    fn collect<'s>(
        &'s self,
        doc: &Document,
        el: NodeId,
        ancestors: &AncestorFilter,
        cx: &mut MatchContext,
        out: &mut Vec<&'s IndexedRule>,
    ) {
        let from = out.len();
        let own = AncestorFilter::of(doc, el);
        let mut consider = |list: Option<&Vec<Slot>>| {
            for r in list.into_iter().flatten().filter(|r| ancestors.may_contain(&r.ancestors) && own.may_contain(&r.own)) {
                let rule = &self.rules[r.rule as usize];
                if matches_in(rule.selector(), doc, el, cx) {
                    out.push(rule);
                }
            }
        };
        let Some(data) = doc.element(el) else { return };
        for a in &data.attrs {
            consider(self.attrs.get(&a.name.local));
        }
        if let Some(id) = doc.id_of(el) {
            consider(self.ids.get(id));
        }
        if !self.root.is_empty() && doc.parent_element(el).is_none() {
            consider(Some(&self.root));
        }
        if let Some(class) = doc.class_of(el) {
            for (i, c) in class.split_ascii_whitespace().enumerate() {
                if !class.split_ascii_whitespace().take(i).any(|p| p == c) {
                    consider(self.classes.get(c));
                }
            }
        }
        consider(self.tags.get(&*data.tag()));
        consider(Some(&self.universal));
        out[from..].sort_by_key(|r| (r.specificity, r.order));
        // `:is(.a, .b)` is found twice for an element with both classes.
        let mut kept = from;
        for i in from..out.len() {
            if kept == from || !std::ptr::eq(out[kept - 1], out[i]) {
                out[kept] = out[i];
                kept += 1;
            }
        }
        out.truncate(kept);
    }
}

// ---------- cascading ----------

/// Records presentational hints; later calls win.
fn apply_decls<'x>(decls: &mut [Option<&'x PropertyDeclaration>; N], hints: &'x [PropertyDeclaration]) {
    for d in hints {
        if let Some(id) = d.id() {
            decls[id as usize] = Some(d);
        }
    }
}

/// Records the declarations of `block` with the given importance; later calls win.
fn apply_block<'x>(
    decls: &mut [Option<&'x PropertyDeclaration>; N],
    customs: &mut Vec<(&'x Arc<str>, &'x Arc<str>)>,
    block: &'x DeclarationBlock,
    important: bool,
) {
    for d in block.decls.iter().filter(|d| d.important == important) {
        match &d.decl {
            PropertyDeclaration::Custom(name, value) => customs.push((name, value)),
            other => {
                if let Some(id) = other.id() {
                    decls[id as usize] = Some(other);
                }
            }
        }
    }
}

/// The cascaded value of one longhand, after `var()` substitution.
enum Val<'x> {
    Unspecified,
    Inherit,
    Initial,
    Decl(&'x PropertyDeclaration),
    Owned(PropertyDeclaration),
}

impl Val<'_> {
    fn decl(&self) -> Option<&PropertyDeclaration> {
        match self {
            Val::Decl(d) => Some(d),
            Val::Owned(d) => Some(d),
            _ => None,
        }
    }
}

fn wide(kw: CssWideKeyword, id: LonghandId) -> Val<'static> {
    match kw {
        CssWideKeyword::Inherit => Val::Inherit,
        CssWideKeyword::Initial => Val::Initial,
        // `revert` with no user-agent value to roll back to.
        CssWideKeyword::Unset | CssWideKeyword::Revert => {
            if id.inherited() {
                Val::Inherit
            } else {
                Val::Initial
            }
        }
    }
}

/// The value of the winning declaration `d`; `ua` is the user-agent declaration that
/// `revert` rolls back to.
fn resolve_value<'x>(
    d: Option<&'x PropertyDeclaration>,
    ua: Option<&'x PropertyDeclaration>,
    id: LonghandId,
    custom: Option<&Arc<CustomProps>>,
    vars: &mut Vars,
) -> Val<'x> {
    let Some(d) = d else { return Val::Unspecified };
    let kw = match d {
        PropertyDeclaration::CssWide(_, kw) => *kw,
        PropertyDeclaration::Unparsed(_, u) => match vars.substituted(u, id, custom) {
            Some(PropertyDeclaration::CssWide(_, kw)) => kw,
            Some(x) => return Val::Owned(x),
            // Invalid at computed-value time: behaves as `unset`.
            None => CssWideKeyword::Unset,
        },
        other => return Val::Decl(other),
    };
    match ua {
        // `revert` in an author or inline declaration rolls back to the user-agent value
        // (in the user-agent sheet itself it is `unset`).
        Some(u) if matches!(kw, CssWideKeyword::Revert) && !std::ptr::eq(u, d) => {
            resolve_value(Some(u), None, id, custom, vars)
        }
        _ => wide(kw, id),
    }
}

fn substitute_and_parse(
    u: &UnparsedValue,
    id: LonghandId,
    custom: Option<&CustomProps>,
    limits: &mut Limits,
) -> Option<Vec<PropertyDeclaration>> {
    let mut text = String::new();
    substitute_str(&u.css, &mut MapLookup { map: custom, limits }, &mut text)?;
    let name = u.shorthand.map_or(id.name(), |s| s.name());
    let mut input = Parser::new(&text);
    let mut out = Vec::new();
    parse_property(name, &mut input, &mut out).ok()?;
    input.expect_exhausted().ok()?;
    Some(out)
}

// ---------- var() substitution ----------

/// Limits shared by all `var()` substitutions of one document.
struct Limits {
    /// Bytes of substituted text the document may still produce.
    budget: usize,
    /// Current nesting: blocks plus custom-property references, across nested parsers
    /// (each of which restarts cssparser's own block count).
    depth: usize,
}

impl Limits {
    fn new() -> Self {
        Limits { budget: PAGE_SUBSTITUTION_BUDGET, depth: 0 }
    }

    /// Takes `bytes` from the budget; `false`, taking nothing, if they are not left.
    fn charge(&mut self, bytes: usize) -> bool {
        match self.budget.checked_sub(bytes) {
            Some(left) => {
                self.budget = left;
                true
            }
            None => false,
        }
    }
}

/// An `Arc` hashed and compared by address. Holding it keeps the address from being
/// reused (inline `style` blocks are dropped after their element), so it can key caches.
struct ByPtr<T: ?Sized>(Arc<T>);

impl<T: ?Sized> PartialEq for ByPtr<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl<T: ?Sized> Eq for ByPtr<T> {}

impl<T: ?Sized> Hash for ByPtr<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).cast::<()>().hash(state);
    }
}

/// (inherited custom properties, custom declarations in cascade order).
type CustomKey = (Option<ByPtr<CustomProps>>, Vec<(ByPtr<str>, ByPtr<str>)>);
/// (value with `var()`, custom properties it is substituted with).
type ValueKey = (ByPtr<UnparsedValue>, Option<ByPtr<CustomProps>>);

/// `var()` state shared by all elements of one document.
struct Vars {
    limits: Limits,
    /// Computed custom properties per (inherited map, declarations): elements that declare
    /// the same custom properties under the same parent map share one map.
    customs: FastMap<CustomKey, Option<Arc<CustomProps>>>,
    /// Substituted-and-parsed values (all longhands of a shorthand) per (value, map).
    values: FastMap<ValueKey, Option<Vec<PropertyDeclaration>>>,
    /// Flattened copies of maps with many own changes, shared by the maps derived from them.
    flat: FastMap<ByPtr<CustomProps>, Arc<CustomProps>>,
}

impl Vars {
    fn new() -> Self {
        Vars { limits: Limits::new(), customs: FastMap::default(), values: FastMap::default(), flat: FastMap::default() }
    }

    fn customs(
        &mut self,
        declared: &[(&Arc<str>, &Arc<str>)],
        inherited: Option<Arc<CustomProps>>,
    ) -> Option<Arc<CustomProps>> {
        let key: CustomKey = (
            inherited.clone().map(ByPtr),
            declared.iter().map(|&(n, v)| (ByPtr(n.clone()), ByPtr(v.clone()))).collect(),
        );
        if let Some(hit) = self.customs.get(&key) {
            return hit.clone();
        }
        let changes = resolve_customs(declared, inherited.as_deref(), &mut self.limits);
        let result = if changes.is_empty() { inherited } else { self.derive(inherited, changes) };
        self.customs.insert(key, result.clone());
        result
    }

    /// A new map: `parent` with `changes`. Its stored entries are charged to the page
    /// budget; past it the changes are dropped.
    fn derive(
        &mut self,
        parent: Option<Arc<CustomProps>>,
        changes: Vec<(Arc<str>, Option<Arc<str>>)>,
    ) -> Option<Arc<CustomProps>> {
        let mut base = parent.clone();
        if let Some(p) = parent.as_ref().filter(|p| p.base().is_some() && p.stored() > MAX_OWN) {
            let flat = match self.flat.get(&ByPtr(p.clone())) {
                Some(f) => f.clone(),
                None => {
                    let f = Arc::new(p.flatten());
                    if !self.limits.charge(f.stored() * ENTRY_BYTES) {
                        return parent;
                    }
                    self.flat.insert(ByPtr(p.clone()), f.clone());
                    f
                }
            };
            base = Some(flat);
        }
        let copied = base.as_ref().filter(|b| b.base().is_some()).map_or(0, |b| b.stored());
        if !self.limits.charge((copied + changes.len()) * ENTRY_BYTES) {
            return parent;
        }
        let map = CustomProps::derive(base.as_ref(), changes);
        if map.is_empty() { None } else { Some(Arc::new(map)) }
    }

    /// Longhand `id` of `u` after substituting its `var()`s; `None` if that makes it invalid.
    fn substituted(
        &mut self,
        u: &Arc<UnparsedValue>,
        id: LonghandId,
        custom: Option<&Arc<CustomProps>>,
    ) -> Option<PropertyDeclaration> {
        let limits = &mut self.limits;
        let list = self
            .values
            .entry((ByPtr(u.clone()), custom.cloned().map(ByPtr)))
            .or_insert_with(|| substitute_and_parse(u, id, custom.map(|c| &**c), limits));
        list.as_ref()?.iter().find(|x| x.id() == Some(id)).cloned()
    }
}

trait Lookup {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>>;
    fn limits(&mut self) -> &mut Limits;
}

/// Lookup in already-resolved custom properties.
struct MapLookup<'m> {
    map: Option<&'m CustomProps>,
    limits: &'m mut Limits,
}

impl Lookup for MapLookup<'_> {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>> {
        self.map?.get(name).cloned()
    }

    fn limits(&mut self) -> &mut Limits {
        self.limits
    }
}

fn contains_var(s: &str) -> bool {
    s.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"var(") || w.eq_ignore_ascii_case(b"env("))
}

/// Copies `css` into `out` with every `var()` replaced. `None` if a reference is missing
/// (and has no fallback) or a limit is reached: [`MAX_SUBSTITUTION`] for this value,
/// [`MAX_NESTING`], or the page budget.
fn substitute_str(css: &str, lookup: &mut dyn Lookup, out: &mut String) -> Option<()> {
    let depth = lookup.limits().depth;
    let mut input = Parser::new(css);
    let result = substitute(&mut input, lookup, out);
    lookup.limits().depth = depth;
    result.ok()
}

fn substitute(input: &mut Parser<'_>, lookup: &mut dyn Lookup, out: &mut String) -> Result<(), PErr> {
    loop {
        let start = input.position();
        let token = match input.next_including_whitespace_and_comments() {
            Ok(t) => t.clone(),
            Err(_) => return Ok(()),
        };
        match token {
            Token::Function(ref name) if name.eq_ignore_ascii_case("var") => block(input, lookup, out, true)?,
            Token::Function(ref name) if name.eq_ignore_ascii_case("env") => env(input, lookup, out)?,
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                push(input.slice_from(start), input, lookup, out)?;
                block(input, lookup, out, false)?;
                let close = match token {
                    Token::SquareBracketBlock => "]",
                    Token::CurlyBracketBlock => "}",
                    _ => ")",
                };
                push(close, input, lookup, out)?;
            }
            _ => push(input.slice_from(start), input, lookup, out)?,
        }
    }
}

/// Substitutes the contents of the block just consumed, one nesting level deeper.
fn block(input: &mut Parser<'_>, lookup: &mut dyn Lookup, out: &mut String, is_var: bool) -> Result<(), PErr> {
    let limits = lookup.limits();
    if limits.depth >= MAX_NESTING {
        return Err(err(input));
    }
    limits.depth += 1;
    let result = input.parse_nested_block(|i| if is_var { substitute_var(i, lookup, out) } else { substitute(i, lookup, out) });
    lookup.limits().depth -= 1;
    result
}

/// Appends `text`, charging it to this value's cap and the page budget.
fn push(text: &str, input: &Parser<'_>, lookup: &mut dyn Lookup, out: &mut String) -> Result<(), PErr> {
    if out.len() + text.len() > MAX_SUBSTITUTION || !lookup.limits().charge(text.len()) {
        return Err(err(input));
    }
    out.push_str(text);
    Ok(())
}

/// `env(name [, fallback])`, its name just read: a window has no notches and no keyboard over it; what else is asked
/// for is unknown and gives the fallback.
fn env(input: &mut Parser<'_>, lookup: &mut dyn Lookup, out: &mut String) -> Result<(), PErr> {
    let known = input.try_parse(|input| {
        input.parse_nested_block(|i| {
            let name = i.expect_ident()?.to_ascii_lowercase();
            while i.next().is_ok() {}
            if name.starts_with("safe-area-") || name.starts_with("keyboard-inset-") { Ok(()) } else { Err(err(i)) }
        })
    });
    if known.is_ok() {
        return push("0px", input, lookup, out);
    }
    if lookup.limits().depth >= MAX_NESTING {
        return Err(err(input));
    }
    lookup.limits().depth += 1;
    let result = input.parse_nested_block(|i| {
        i.expect_ident()?;
        while i.try_parse(|i| i.expect_integer()).is_ok() {}
        i.expect_comma()?;
        substitute(i, lookup, out)
    });
    lookup.limits().depth -= 1;
    result
}

/// The inside of `var(--name [, fallback])`.
fn substitute_var(input: &mut Parser<'_>, lookup: &mut dyn Lookup, out: &mut String) -> Result<(), PErr> {
    let name = input.expect_ident()?.clone();
    if !name.starts_with("--") {
        return Err(err(input));
    }
    let value = lookup.lookup(&name);
    let has_fallback = input.try_parse(|i| i.expect_comma()).is_ok();
    match value {
        Some(v) => {
            push(&v, input, lookup, out)?;
            while input.next_including_whitespace_and_comments().is_ok() {}
            Ok(())
        }
        None if has_fallback => substitute(input, lookup, out),
        None => Err(err(input)),
    }
}

enum CustomState {
    InProgress,
    Done(Option<Arc<str>>),
}

/// Resolves the custom properties declared on one element (memoized, cycle-safe).
struct CustomResolver<'c> {
    /// name → raw value; later declarations already won.
    declared: FastMap<&'c str, &'c Arc<str>>,
    inherited: Option<&'c CustomProps>,
    state: FastMap<&'c str, CustomState>,
    limits: &'c mut Limits,
}

impl CustomResolver<'_> {
    fn resolve(&mut self, name: &str) -> Option<Arc<str>> {
        let Some((&key, &raw)) = self.declared.get_key_value(name) else {
            return self.inherited?.get(name).cloned();
        };
        let trimmed = raw.trim();
        if ["inherit", "unset", "revert", "revert-layer"].iter().any(|k| trimmed.eq_ignore_ascii_case(k)) {
            return self.inherited?.get(name).cloned();
        }
        if trimmed.eq_ignore_ascii_case("initial") {
            return None;
        }
        if !contains_var(raw) {
            return Some(raw.clone());
        }
        match self.state.get(key) {
            Some(CustomState::Done(v)) => return v.clone(),
            // A reference cycle: every member is invalid.
            Some(CustomState::InProgress) => return None,
            None => {}
        }
        if self.limits.depth >= MAX_NESTING {
            return None;
        }
        self.state.insert(key, CustomState::InProgress);
        self.limits.depth += 1;
        let mut out = String::new();
        let result = substitute_str(raw, self, &mut out).map(|()| Arc::<str>::from(out));
        self.limits.depth -= 1;
        self.state.insert(key, CustomState::Done(result.clone()));
        result
    }
}

impl Lookup for CustomResolver<'_> {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>> {
        self.resolve(name)
    }

    fn limits(&mut self) -> &mut Limits {
        self.limits
    }
}

/// What the custom declarations `declared` (cascade order) change about `inherited`:
/// (name, new value or `None` to unset). Empty when nothing changes.
fn resolve_customs(
    declared: &[(&Arc<str>, &Arc<str>)],
    inherited: Option<&CustomProps>,
    limits: &mut Limits,
) -> Vec<(Arc<str>, Option<Arc<str>>)> {
    let mut resolver = CustomResolver {
        declared: declared.iter().map(|&(n, v)| (&**n, v)).collect(),
        inherited,
        state: FastMap::default(),
        limits,
    };
    // Declaration order, so that reference cycles resolve the same way every time.
    let mut seen = HashSet::with_hasher(FastBuild::default());
    let mut changes = Vec::new();
    for &(name, _) in declared {
        if !seen.insert(&**name) {
            continue;
        }
        let value = resolver.resolve(name);
        let same = match (&value, inherited.and_then(|m| m.get(&**name))) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old) || new == old,
            (None, None) => true,
            _ => false,
        };
        if !same {
            changes.push((name.clone(), value));
        }
    }
    changes
}

// ---------- computed values ----------

struct Styler<'d> {
    doc: &'d Document,
    units: &'d FontUnits,
    fonts: KnownFonts,
    viewport_w: f32,
    /// The user prefers the dark color scheme.
    prefers_dark: bool,
    viewport_h: f32,
    root_font_size: Option<f32>,
    memory: Box<Memory>,
    key: Vec<u64>,
    counted: counters::Asked,
}

/// What a [`Styler`] knows that holds for the next one as well.
struct Memory {
    /// The device it holds for.
    device: (u32, u32, bool),
    inherited: Interner<InheritedStyle>,
    resets: Interner<ResetStyle>,
    initial_inh: Arc<InheritedStyle>,
    initial_reset: Arc<ResetStyle>,
    /// Computed initial values with `display: block` (root, flex/grid items).
    initial_reset_block: Arc<ResetStyle>,
    /// Computed initial values: the style of elements no declaration applies to.
    unstyled_reset: Arc<ResetStyle>,
    vars: Vars,
    /// The styles that rules alone gave under a parent, to be given again (see [`Styler::compute`]).
    shared: FastMap<Vec<u64>, Shared>,
    /// Whether one of them is for the computation under way only.
    passing: bool,
    /// How much of the budget for `var()` went into it.
    spent: usize,
}

impl Memory {
    fn new(device: (u32, u32, bool)) -> Memory {
        let mut inherited = Interner::new();
        let mut resets = Interner::new();
        let initial_inh = inherited.intern(InheritedStyle::initial());
        let initial_reset = resets.intern(ResetStyle::initial());
        // What elements without declarations get: the initial values after the
        // computed-value fixups (border style none, so no border width).
        let unstyled = ResetStyle { border_width: [F32(0.0); 4], ..ResetStyle::initial() };
        let initial_reset_block = resets.intern(ResetStyle { display: Display::Block, ..unstyled.clone() });
        let unstyled_reset = resets.intern(unstyled);
        Memory {
            device,
            inherited,
            resets,
            initial_inh,
            initial_reset,
            initial_reset_block,
            unstyled_reset,
            vars: Vars::new(),
            shared: FastMap::default(),
            passing: false,
            spent: 0,
        }
    }

    /// A computation is over: every one has the whole budget.
    fn rest(&mut self) {
        self.spent += PAGE_SUBSTITUTION_BUDGET - self.vars.limits.budget;
        self.vars.limits = Limits::new();
        if std::mem::take(&mut self.passing) {
            self.shared.retain(|_, s| s.lasts);
        }
    }

    /// Whether it is not too large. What a used up budget left out is not to be remembered either.
    fn is_worth_keeping(&self) -> bool {
        self.spent < PAGE_SUBSTITUTION_BUDGET / 4
            && self.shared.len() < 4096
            && self.resets.len() < 4096
            && self.inherited.len() < 4096
            && self.vars.values.len() + self.vars.customs.len() < 16384
    }
}

/// A computed style that the next element with the same rules and the same inherited values gets as well.
struct Shared {
    style: ComputedStyle,
    /// What the key names by address, kept so that no other can take the place.
    _inherited: Arc<InheritedStyle>,
    _custom: Option<Arc<CustomProps>>,
    /// It asks for no counter: those are noted by every computation anew.
    lasts: bool,
}

fn is_flex_or_grid(d: Display) -> bool {
    matches!(d, Display::Flex | Display::InlineFlex | Display::Grid | Display::InlineGrid)
}

fn blockify(d: Display, is_root: bool) -> Display {
    match d {
        Display::Inline
        | Display::InlineBlock
        | Display::TableRowGroup
        | Display::TableHeaderGroup
        | Display::TableFooterGroup
        | Display::TableRow
        | Display::TableCell
        | Display::TableColumn
        | Display::TableColumnGroup
        | Display::TableCaption => Display::Block,
        Display::InlineFlex => Display::Flex,
        Display::InlineGrid => Display::Grid,
        Display::InlineTable => Display::Table,
        Display::Contents if is_root => Display::Block,
        other => other,
    }
}

impl<'d> Styler<'d> {
    fn new(doc: &'d Document, device: &Device, scopes: &'d Scopes) -> Self {
        let units = &*scopes.units;
        let now = (device.width.to_bits(), device.height.to_bits(), device.dark);
        let memory = scopes.memory.take().filter(|m| m.device == now).unwrap_or_else(|| Box::new(Memory::new(now)));
        Styler {
            doc,
            units,
            fonts: units.lookup(),
            viewport_w: device.width,
            prefers_dark: device.dark,
            viewport_h: device.height,
            root_font_size: None,
            memory,
            key: Vec::new(),
            counted: counters::Asked::default(),
        }
    }

    /// The style of an element (or pseudo-element) from the declarations that apply to it. Most elements of a page have
    /// the same rules under the same inherited values as another one, and get its style.
    fn compute(
        &mut self,
        parent: Option<&ComputedStyle>,
        item: bool,
        rules: &[&IndexedRule],
        hints: &[PropertyDeclaration],
        inline: Option<&DeclarationBlock>,
        el: NodeId,
        is_root: bool,
    ) -> ComputedStyle {
        let blockify_ctx = is_root || item;
        let parent_custom = parent.and_then(|p| p.custom.clone());
        let pi = parent.map_or_else(|| self.memory.initial_inh.clone(), |p| p.inherited.clone());

        // Fast path: nothing applies, so everything inherits or is initial.
        if rules.is_empty() && hints.is_empty() && inline.is_none_or(|b| b.decls.is_empty()) {
            let reset = if blockify_ctx { self.memory.initial_reset_block.clone() } else { self.memory.unstyled_reset.clone() };
            if is_root {
                self.root_font_size = Some(pi.font_size.0);
            }
            return ComputedStyle { inherited: pi, reset, custom: parent_custom };
        }

        // The user-agent sheet makes a button a centering column (see below).
        let button = self.doc.local_name(el) == Some("button");
        // Only what the key says goes into the style. What else can (the parent's `reset` values, attributes in
        // `content`, the measures of a font) clears this on the way.
        let mut shareable = !is_root && hints.is_empty() && inline.is_none_or(|b| b.decls.is_empty());
        if shareable {
            self.key.clear();
            let custom = parent_custom.as_ref().map_or(0, |c| Arc::as_ptr(c) as u64);
            // `rem` is the root's font size.
            let rem = u64::from(self.root_font_size.unwrap_or(16.0).to_bits());
            self.key.extend([Arc::as_ptr(&pi) as u64, custom, rem << 2 | u64::from(item) | u64::from(button) << 1]);
            self.key.extend(rules.iter().map(|r| r.key));
            if let Some(hit) = self.memory.shared.get(&self.key) {
                return hit.style.clone();
            }
        }
        let inherited_custom = parent_custom.clone();

        // Cascade, lowest priority first.
        let mut raw_content: Option<Content> = None;
        let mut lasts = true;
        let mut decls: [Option<&PropertyDeclaration>; N] = [None; N];
        let mut customs = Vec::new();
        for r in rules.iter().filter(|r| r.origin == Origin::UserAgent) {
            apply_block(&mut decls, &mut customs, &r.block, false);
        }
        // What `revert` rolls back to.
        let ua_decls = decls;
        // Presentational hints: author level, specificity 0, before all author rules.
        apply_decls(&mut decls, hints);
        for r in rules.iter().filter(|r| r.origin == Origin::Author) {
            apply_block(&mut decls, &mut customs, &r.block, false);
        }
        if let Some(b) = inline {
            apply_block(&mut decls, &mut customs, b, false);
        }
        // `!important` turns the trees around: what a component insists on for its host or slotted children wins.
        let inner = |r: &&&IndexedRule| r.selector().is_for_host() || r.selector().is_for_slotted();
        let author = || rules.iter().filter(|r| r.origin == Origin::Author);
        for r in author().filter(|r| !inner(r)) {
            apply_block(&mut decls, &mut customs, &r.block, true);
        }
        if let Some(b) = inline {
            apply_block(&mut decls, &mut customs, b, true);
        }
        for r in author().filter(inner) {
            apply_block(&mut decls, &mut customs, &r.block, true);
        }
        for r in rules.iter().filter(|r| r.origin == Origin::UserAgent) {
            apply_block(&mut decls, &mut customs, &r.block, true);
        }

        let custom = if customs.is_empty() { parent_custom } else { self.memory.vars.customs(&customs, parent_custom) };
        let custom_ref = custom.as_ref();
        let pr = parent.map_or_else(|| self.memory.initial_reset.clone(), |p| p.reset.clone());
        let mut inh = (*pi).clone();
        let mut reset = (*self.memory.initial_reset).clone();
        let (viewport_w, viewport_h) = (self.viewport_w, self.viewport_h);
        let ctx_for = |font_size: f32, root_font_size: f32, font: FontMeasure| {
            Context { font_size, root_font_size, viewport_w, viewport_h, ch: font.ch, ex: font.ex }
        };
        take_font_units_used();

        // 1. font-family (the font-size keyword rule depends on it).
        let family = resolve_value(decls[LonghandId::FontFamily as usize], ua_decls[LonghandId::FontFamily as usize], LonghandId::FontFamily, custom_ref, &mut self.memory.vars);
        match family {
            Val::Initial => inh.font_family = self.memory.initial_inh.font_family.clone(),
            ref v => {
                if let Some(PropertyDeclaration::FontFamily(f)) = v.decl() {
                    inh.font_family = f.clone();
                }
            }
        }

        // 2. font-size, relative to the parent.
        let fs = resolve_value(decls[LonghandId::FontSize as usize], ua_decls[LonghandId::FontSize as usize], LonghandId::FontSize, custom_ref, &mut self.memory.vars);
        let scale = if inh.is_monospace_only() { 13.0 / 16.0 } else { 1.0 };
        let parent_size = pi.font_size.0;
        let keyword = |k: u8| (FONT_SIZE_TABLE[usize::from(k.min(7))] * scale, Some(k));
        let (size, kw) = match fs.decl() {
            Some(PropertyDeclaration::FontSize(f)) => match f {
                FontSize::Keyword(k) => keyword(*k),
                FontSize::Larger => (parent_size * 1.2, None),
                FontSize::Smaller => (parent_size / 1.2, None),
                FontSize::Lp(lp) => {
                    let ctx = ctx_for(parent_size, self.root_font_size.unwrap_or(16.0), self.fonts.get(&pi));
                    (lp.compute(&ctx).map_or(parent_size, |v| v.resolve(parent_size)), None)
                }
            },
            Some(_) => (parent_size, pi.font_size_keyword),
            None => match fs {
                Val::Initial => keyword(MEDIUM),
                _ => match pi.font_size_keyword {
                    Some(k) => keyword(k),
                    None => (parent_size, None),
                },
            },
        };
        inh.font_size = F32(size.max(0.0));
        inh.font_size_keyword = kw;
        let own_size = inh.font_size.0;
        let root_size = if is_root { own_size } else { self.root_font_size.unwrap_or(16.0) };
        if take_font_units_used() {
            self.fonts.used(el, &pi, self.units);
            shareable = false;
        }
        // `ch` and `ex` are measures of the element's own font, which its weight and style belong to.
        let font = if self.fonts.is_empty() {
            FontMeasure::UNKNOWN
        } else {
            let mut own = inh.clone();
            for id in [LonghandId::FontWeight, LonghandId::FontStyle] {
                match resolve_value(decls[id as usize], ua_decls[id as usize], id, custom_ref, &mut self.memory.vars) {
                    Val::Initial => copy_field(id, &self.memory.initial_inh, &self.memory.initial_reset, &mut own, &mut reset),
                    v => match v.decl() {
                        Some(PropertyDeclaration::FontWeight(w)) => own.font_weight = weight(w, &pi),
                        Some(PropertyDeclaration::FontStyle(s)) => own.font_style = *s,
                        _ => {}
                    },
                }
            }
            self.fonts.get(&own)
        };
        let ctx = ctx_for(own_size, root_size, font);

        // 3. The color scheme (system colors and `light-dark()` depend on it).
        match resolve_value(decls[LonghandId::ColorScheme as usize], ua_decls[LonghandId::ColorScheme as usize], LonghandId::ColorScheme, custom_ref, &mut self.memory.vars) {
            Val::Initial => inh.color_scheme = self.memory.initial_inh.color_scheme,
            v => {
                if let Some(PropertyDeclaration::ColorScheme(c)) = v.decl() {
                    inh.color_scheme = c.used(self.prefers_dark);
                }
            }
        }
        let dark = inh.color_scheme.is_dark();
        // The initial color is `canvastext`.
        let initial_color = if dark { crate::DARK_CANVAS_TEXT } else { self.memory.initial_inh.color };
        if is_root {
            inh.color = initial_color;
        }

        // 4. color (`currentcolor` elsewhere refers to it).
        match resolve_value(decls[LonghandId::Color as usize], ua_decls[LonghandId::Color as usize], LonghandId::Color, custom_ref, &mut self.memory.vars) {
            Val::Initial => inh.color = initial_color,
            v => {
                if let Some(PropertyDeclaration::Color(c)) = v.decl() {
                    inh.color = c.resolve(Ink { color: if is_root { initial_color } else { pi.color }, dark });
                }
            }
        }

        // 5. everything else.
        for &id in LonghandId::ALL {
            if decls[id as usize].is_none()
                || matches!(id, LonghandId::Color | LonghandId::ColorScheme | LonghandId::FontFamily | LonghandId::FontSize)
            {
                continue;
            }
            match resolve_value(decls[id as usize], ua_decls[id as usize], id, custom_ref, &mut self.memory.vars) {
                Val::Unspecified => {}
                Val::Inherit => {
                    shareable &= id.inherited();
                    copy_field(id, &pi, &pr, &mut inh, &mut reset);
                }
                Val::Initial => copy_field(id, &self.memory.initial_inh, &self.memory.initial_reset, &mut inh, &mut reset),
                Val::Decl(d) => set_value(d, &ctx, &pi, &mut inh, &mut reset, &mut raw_content),
                Val::Owned(d) => set_value(&d, &ctx, &pi, &mut inh, &mut reset, &mut raw_content),
            }
        }

        // The user-agent sheet makes a button a centering column to center its text vertically; a page that gives the
        // button its own `display: flex` means a plain flex container (a row, items stretched).
        let by_author = |id: LonghandId| match (decls[id as usize], ua_decls[id as usize]) {
            (Some(a), Some(u)) => !std::ptr::eq(a, u),
            (Some(_), None) => true,
            _ => false,
        };
        if button && by_author(LonghandId::Display) {
            if !by_author(LonghandId::FlexDirection) {
                reset.flex_direction = crate::FlexDirection::Row;
            }
            if !by_author(LonghandId::JustifyContent) {
                reset.justify_content = crate::JustifyContent::FlexStart;
            }
            if !by_author(LonghandId::AlignItems) {
                reset.align_items = crate::AlignItems::Stretch;
            }
        }

        // Computed-value fixups.
        for side in 0..4 {
            if matches!(reset.border_style[side], BorderStyle::None | BorderStyle::Hidden) {
                reset.border_width[side] = F32(0.0);
            }
        }
        let out_of_flow = matches!(reset.position, Position::Absolute | Position::Fixed);
        if out_of_flow {
            reset.float = Float::None;
        }
        if blockify_ctx || out_of_flow || reset.float != Float::None {
            reset.display = blockify(reset.display, is_root);
        }
        let visible_like = |o: Overflow| matches!(o, Overflow::Visible | Overflow::Clip);
        if visible_like(reset.overflow_x) != visible_like(reset.overflow_y) {
            let fix = |o: Overflow| match o {
                Overflow::Visible => Overflow::Auto,
                Overflow::Clip => Overflow::Hidden,
                o => o,
            };
            reset.overflow_x = fix(reset.overflow_x);
            reset.overflow_y = fix(reset.overflow_y);
        }

        if is_root {
            self.root_font_size = Some(own_size);
        }
        if let Some(c) = raw_content {
            shareable &= !matches!(&c, Content::Items(l) if l.iter().any(|i| matches!(i, ContentItem::Attr(_))));
            lasts = !matches!(&c, Content::Items(l) if l.iter().any(|i| matches!(i, ContentItem::Counter(..) | ContentItem::Counters(..))));
            reset.content = compute_content(&c, self.doc, el, &pi.quotes, &mut self.counted);
        }
        let inherited = if inh == *pi { pi.clone() } else { self.memory.inherited.intern(inh) };
        if take_font_units_used() {
            self.fonts.used(el, &inherited, self.units);
            shareable = false;
        }
        let reset = self.memory.resets.intern(reset);
        let style = ComputedStyle { inherited, reset, custom };
        if shareable {
            self.memory.passing |= !lasts;
            self.memory.shared.insert(self.key.clone(), Shared { style: style.clone(), _inherited: pi, _custom: inherited_custom, lasts });
        }
        style
    }
}

/// The computed `font-weight`.
fn weight(w: &FontWeight, parent: &InheritedStyle) -> u16 {
    match *w {
        FontWeight::Absolute(v) => v,
        FontWeight::Bolder => bolder(parent.font_weight),
        FontWeight::Lighter => lighter(parent.font_weight),
    }
}

fn bolder(w: u16) -> u16 {
    match w {
        0..350 => 400,
        350..550 => 700,
        550..900 => 900,
        w => w,
    }
}

fn lighter(w: u16) -> u16 {
    match w {
        0..100 => w,
        100..550 => 100,
        550..750 => 400,
        _ => 700,
    }
}

/// Border widths snap to whole pixels; non-zero widths are at least 1px.
fn snap_border(px: f32) -> F32 {
    F32(if px <= 0.0 {
        0.0
    } else if px < 1.0 {
        1.0
    } else {
        px.floor()
    })
}

fn compute_content(
    c: &Content,
    doc: &Document,
    el: NodeId,
    quotes: &[(Arc<str>, Arc<str>)],
    counted: &mut counters::Asked,
) -> ContentC {
    // What it says is found once all styles are there (see `counters.rs`).
    let mut counter = |name: &Arc<str>, between: Option<&Arc<str>>, style| {
        counted.note(name);
        ContentPart::Counter { name: name.clone(), between: between.cloned(), style, text: Arc::from("") }
    };
    match c {
        Content::Normal => ContentC::Normal,
        Content::None => ContentC::None,
        Content::Items(items) => ContentC::Items(
            items
                .iter()
                .map(|item| {
                    ContentPart::Text(match item {
                        ContentItem::Image(url) => return ContentPart::Image(url.clone()),
                        ContentItem::Text(s) => s.clone(),
                        ContentItem::Attr(name) => Arc::from(doc.attr(el, name).unwrap_or("")),
                        ContentItem::Counter(name, style) => return counter(name, None, *style),
                        ContentItem::Counters(name, between, style) => return counter(name, Some(between), *style),
                        ContentItem::OpenQuote => quotes.first().map_or_else(|| Arc::from(""), |p| p.0.clone()),
                        ContentItem::CloseQuote => quotes.first().map_or_else(|| Arc::from(""), |p| p.1.clone()),
                    })
                })
                .collect(),
        ),
    }
}

/// Stores the computed value of a specified declaration. `color`, `font-size` and
/// `font-family` are handled by the caller.
fn set_value(
    d: &PropertyDeclaration,
    ctx: &Context,
    parent: &InheritedStyle,
    inh: &mut InheritedStyle,
    reset: &mut ResetStyle,
    raw_content: &mut Option<Content>,
) {
    use PropertyDeclaration as P;
    // min()/max()/clamp() mixing lengths and percentages cannot be computed yet: they fall
    // back to 0 (lengths) or auto/none (sizes).
    let lp = |v: &LengthPercentage| v.compute(ctx).unwrap_or(LP::ZERO);
    let size = |v: &Size| match v {
        Size::Auto | Size::Intrinsic(_) => SizeC::Auto,
        Size::Lp(l) => l.compute(ctx).map_or(SizeC::Auto, SizeC::Lp),
    };
    let margin = |v: &Size| match v {
        Size::Auto | Size::Intrinsic(_) => SizeC::Auto,
        Size::Lp(l) => SizeC::Lp(lp(l)),
    };
    let max = |v: &MaxSize| match v {
        MaxSize::None => MaxSizeC::None,
        MaxSize::Lp(l) => l.compute(ctx).map_or(MaxSizeC::None, MaxSizeC::Lp),
    };
    let spacing = |v: &Option<Length>| F32(v.as_ref().map_or(0.0, |l| l.to_px(ctx)));
    let bound = |b: &TrackBound| match b {
        TrackBound::Auto => TrackBoundC::Auto,
        TrackBound::MinContent => TrackBoundC::MinContent,
        TrackBound::MaxContent => TrackBoundC::MaxContent,
        TrackBound::Lp(l) => l.compute(ctx).map_or(TrackBoundC::Auto, TrackBoundC::Lp),
        TrackBound::Fr(f) => TrackBoundC::Fr(F32(*f)),
    };
    let track_size = |t: &TrackSize| TrackSizeC { min: bound(&t.min), max: bound(&t.max) };
    let track_entries = |v: &Vec<TrackEntry>| -> std::sync::Arc<[TrackEntryC]> {
        v.iter()
            .map(|e| match e {
                TrackEntry::Track(t) => TrackEntryC::Track(track_size(t)),
                TrackEntry::Repeat(n, ts) => TrackEntryC::Repeat(*n, ts.iter().map(track_size).collect()),
            })
            .collect()
    };
    let border = |l: &Length| snap_border(l.to_px(ctx).max(0.0));
    let color = Ink { color: inh.color, dark: inh.color_scheme.is_dark() };
    // `right 10px` computes to `100% - 10px`.
    let bg_pos = |p: &[BgPos; 2]| {
        p.clone().map(|c| {
            let l = c.offset.compute(ctx).unwrap_or(LP::ZERO);
            if c.far { LP { px: F32(-l.px.0), pct: F32(100.0 - l.pct.0) } } else { l }
        })
    };
    match d {
        P::Color(_) | P::FontSize(_) => {}
        P::FontFamily(f) => inh.font_family = f.clone(),
        P::FontWeight(w) => {
            inh.font_weight = weight(w, parent);
        }
        P::FontStyle(v) => inh.font_style = *v,
        P::LineHeight(l) => {
            inh.line_height = match l {
                LineHeight::Normal => LineHeightC::Normal,
                LineHeight::Number(n) => LineHeightC::Number(F32(*n)),
                LineHeight::Lp(v) => {
                    v.compute(ctx).map_or(LineHeightC::Normal, |v| LineHeightC::Px(F32(v.resolve(ctx.font_size))))
                }
            }
        }
        P::TextAlign(v) => inh.text_align = *v,
        P::TextIndent(v) => inh.text_indent = lp(v),
        P::BorderCollapse(v) => inh.border_collapse = *v,
        P::BorderSpacing(v) => inh.border_spacing = v.each_ref().map(|l| F32(l.to_px(ctx).max(0.0))),
        P::TableLayout(v) => reset.table_layout = *v,
        P::TextOverflow(v) => reset.text_overflow = *v,
        P::GridTemplateColumns(v) => reset.grid_template_columns = track_entries(v),
        P::GridTemplateRows(v) => reset.grid_template_rows = track_entries(v),
        P::GridAutoColumns(v) => reset.grid_auto_columns = v.iter().map(track_size).collect(),
        P::GridAutoRows(v) => reset.grid_auto_rows = v.iter().map(track_size).collect(),
        P::GridTemplateAreas(v) => reset.grid_template_areas = std::sync::Arc::new(v.clone()),
        P::GridAreaName(v) => reset.grid_area_name = v.clone(),
        P::GridAutoFlow(v) => reset.grid_auto_flow = *v,
        P::GridColumnStart(v) => reset.grid_column_start = *v,
        P::GridColumnEnd(v) => reset.grid_column_end = *v,
        P::GridRowStart(v) => reset.grid_row_start = *v,
        P::GridRowEnd(v) => reset.grid_row_end = *v,
        P::JustifyItems(v) => reset.justify_items = *v,
        P::JustifySelf(v) => reset.justify_self = *v,
        P::FlexDirection(v) => reset.flex_direction = *v,
        P::FlexWrap(v) => reset.flex_wrap = *v,
        P::JustifyContent(v) => reset.justify_content = *v,
        P::AlignItems(v) => reset.align_items = *v,
        P::AlignSelf(v) => reset.align_self = *v,
        P::AlignContent(v) => reset.align_content = *v,
        P::FlexGrow(v) => reset.flex_grow = F32(*v),
        P::FlexShrink(v) => reset.flex_shrink = F32(*v),
        P::FlexBasis(v) => {
            reset.flex_basis = size(v);
            reset.flex_basis_pct = matches!(v, Size::Lp(LengthPercentage::Percent(_)));
        }
        P::Order(v) => reset.order = *v,
        P::RowGap(v) => reset.row_gap = lp(v),
        P::ColumnGap(v) => reset.column_gap = lp(v),
        P::ColumnCount(v) => reset.column_count = *v,
        P::ColumnWidth(v) => reset.column_width = v.as_ref().map(|l| LP { px: F32(l.to_px(ctx).max(0.0)), pct: F32(0.0) }),
        P::TextTransform(v) => inh.text_transform = *v,
        P::WhiteSpace(v) => inh.white_space = *v,
        P::TabSize(v) => inh.tab_size = F32(*v),
        P::WordBreak(v) => inh.word_break = *v,
        P::OverflowWrap(v) => inh.overflow_wrap = *v,
        P::TextWrap(v) => inh.text_wrap = *v,
        P::Hyphens(v) => inh.hyphens = *v,
        P::FontVariantCaps(v) => inh.font_variant_caps = *v,
        P::FontVariantLigatures(v) => inh.font_variant_ligatures = *v,
        P::FontVariantNumeric(v) => inh.font_variant_numeric = *v,
        P::FontFeatureSettings(v) => inh.font_feature_settings = v.iter().cloned().collect(),
        P::LetterSpacing(v) => inh.letter_spacing = spacing(v),
        P::TextShadow(v) => {
            inh.text_shadow = v
                .iter()
                .map(|sh| ShadowC {
                    inset: false,
                    x: F32(sh.x.to_px(ctx)),
                    y: F32(sh.y.to_px(ctx)),
                    blur: F32(sh.blur.to_px(ctx).max(0.0)),
                    spread: F32(0.0),
                    color: sh.color.map_or(color.color, |c| c.resolve(color)),
                })
                .collect()
        }
        P::WordSpacing(v) => inh.word_spacing = spacing(v),
        P::ListStyleType(v) => inh.list_style_type = *v,
        P::ListStylePosition(v) => inh.list_style_position = *v,
        P::Visibility(v) => inh.visibility = *v,
        P::Display(v) => reset.display = *v,
        P::Position(v) => reset.position = *v,
        P::Float(v) => reset.float = *v,
        P::Clear(v) => reset.clear = *v,
        P::BoxSizing(v) => reset.box_sizing = *v,
        P::Width(v) => {
            reset.width = size(v);
            reset.width_intrinsic = if let Size::Intrinsic(k) = v { *k } else { 0 };
        }
        P::Height(v) => reset.height = size(v),
        P::MinWidth(v) => reset.min_width = size(v),
        P::MinHeight(v) => reset.min_height = size(v),
        P::MaxWidth(v) => reset.max_width = max(v),
        P::MaxHeight(v) => reset.max_height = max(v),
        P::MarginTop(v) => reset.margin[0] = margin(v),
        P::MarginRight(v) => reset.margin[1] = margin(v),
        P::MarginBottom(v) => reset.margin[2] = margin(v),
        P::MarginLeft(v) => reset.margin[3] = margin(v),
        P::PaddingTop(v) => reset.padding[0] = lp(v),
        P::PaddingRight(v) => reset.padding[1] = lp(v),
        P::PaddingBottom(v) => reset.padding[2] = lp(v),
        P::PaddingLeft(v) => reset.padding[3] = lp(v),
        P::BorderTopWidth(v) => reset.border_width[0] = border(v),
        P::BorderRightWidth(v) => reset.border_width[1] = border(v),
        P::BorderBottomWidth(v) => reset.border_width[2] = border(v),
        P::BorderLeftWidth(v) => reset.border_width[3] = border(v),
        P::BorderTopStyle(v) => reset.border_style[0] = *v,
        P::BorderRightStyle(v) => reset.border_style[1] = *v,
        P::BorderBottomStyle(v) => reset.border_style[2] = *v,
        P::BorderLeftStyle(v) => reset.border_style[3] = *v,
        P::BorderTopColor(c) => reset.border_color[0] = c.in_scheme(color.dark),
        P::BorderRightColor(c) => reset.border_color[1] = c.in_scheme(color.dark),
        P::BorderBottomColor(c) => reset.border_color[2] = c.in_scheme(color.dark),
        P::BorderLeftColor(c) => reset.border_color[3] = c.in_scheme(color.dark),
        P::BorderTopLeftRadius(v) => reset.border_radius[0] = [lp(&v[0]), lp(&v[1])],
        P::BorderTopRightRadius(v) => reset.border_radius[1] = [lp(&v[0]), lp(&v[1])],
        P::BorderBottomRightRadius(v) => reset.border_radius[2] = [lp(&v[0]), lp(&v[1])],
        P::BorderBottomLeftRadius(v) => reset.border_radius[3] = [lp(&v[0]), lp(&v[1])],
        P::BackgroundColor(c) => reset.background_color = c.resolve(color),
        P::BackgroundImage(v) => {
            reset.background_image = v.iter().map(|l| l.clone().filter(|u| !u.starts_with(crate::GRADIENT_MARK))).collect();
            reset.background_gradient = v
                .iter()
                .map(|l| {
                    l.as_deref()
                        .and_then(|u| u.strip_prefix(crate::GRADIENT_MARK))
                        .and_then(|text| crate::parse_gradient_text(text, ctx, color))
                        .map(Arc::new)
                })
                .collect();
        }
        P::BackgroundPosition(v) => reset.background_position = v.iter().map(|p| bg_pos(p)).collect(),
        P::BackgroundSize(v) => {
            reset.background_size = v
                .iter()
                .map(|b| match b {
                    BgSize::Cover => BgSizeC::Cover,
                    BgSize::Contain => BgSizeC::Contain,
                    BgSize::Explicit(w, h) => BgSizeC::Explicit(
                        w.as_ref().and_then(|l| l.compute(ctx)),
                        h.as_ref().and_then(|l| l.compute(ctx)),
                    ),
                })
                .collect()
        }
        P::BackgroundRepeat(v) => reset.background_repeat = v.iter().copied().collect(),
        P::BoxShadow(v) => {
            reset.box_shadow = v
                .iter()
                .map(|sh| ShadowC {
                    inset: sh.inset,
                    x: F32(sh.x.to_px(ctx)),
                    y: F32(sh.y.to_px(ctx)),
                    blur: F32(sh.blur.to_px(ctx).max(0.0)),
                    spread: F32(sh.spread.to_px(ctx)),
                    color: sh.color.map_or(color.color, |c| c.resolve(color)),
                })
                .collect()
        }
        P::OutlineWidth(v) => reset.outline_width = F32(v.to_px(ctx).max(0.0)),
        P::OutlineStyle(v) => reset.outline_style = *v,
        P::OutlineColor(c) => reset.outline_color = c.in_scheme(color.dark),
        P::OutlineOffset(v) => reset.outline_offset = F32(v.to_px(ctx)),
        P::AspectRatio(v) => {
            reset.aspect_ratio = match v {
                AspectRatio::Auto => None,
                AspectRatio::Ratio(r) => Some(F32(*r)),
            }
        }
        P::Cursor(v) => inh.cursor = *v,
        P::PointerEvents(v) => inh.pointer_events = *v,
        P::UserSelect(v) => inh.user_select = *v,
        P::Appearance(v) => reset.appearance = *v,
        P::AccentColor(v) => {
            inh.accent_color = match v {
                AccentColor::Auto => None,
                AccentColor::Color(c) => Some(c.resolve(color)),
            }
        }
        P::CaretColor(v) => {
            inh.caret_color = match v {
                CaretColor::Auto => None,
                CaretColor::Color(c) => Some(c.resolve(color)),
            }
        }
        P::Fill(v) => {
            inh.fill = Some(match *v {
                SvgFill::Color(c) if c != Color::CurrentColor => SvgFill::Color(Color::Rgba(c.resolve(color))),
                keyword => keyword,
            })
        }
        // Used before the colors, see `compute`; nothing animates it.
        P::ColorScheme(_) => {}
        P::MaskImage(v) => reset.mask_image = v.clone(),
        P::MaskPosition(v) => reset.mask_position = v.iter().map(|p| bg_pos(p)).collect(),
        P::MaskSize(v) => {
            reset.mask_size = v
                .iter()
                .map(|b| match b {
                    BgSize::Cover => BgSizeC::Cover,
                    BgSize::Contain => BgSizeC::Contain,
                    BgSize::Explicit(w, h) => BgSizeC::Explicit(
                        w.as_ref().and_then(|l| l.compute(ctx)),
                        h.as_ref().and_then(|l| l.compute(ctx)),
                    ),
                })
                .collect()
        }
        P::MaskRepeat(v) => reset.mask_repeat = v.iter().copied().collect(),
        P::ObjectFit(v) => reset.object_fit = *v,
        P::ObjectPosition(v) => reset.object_position = bg_pos(v),
        P::OverflowX(v) => reset.overflow_x = *v,
        P::OverflowY(v) => reset.overflow_y = *v,
        P::Top(v) => reset.inset[0] = margin(v),
        P::Right(v) => reset.inset[1] = margin(v),
        P::Bottom(v) => reset.inset[2] = margin(v),
        P::Left(v) => reset.inset[3] = margin(v),
        P::ZIndex(v) => reset.z_index = *v,
        P::Opacity(v) => reset.opacity = F32(*v),
        P::VerticalAlign(v) => {
            reset.vertical_align = match v {
                VerticalAlign::Baseline => VerticalAlignC::Baseline,
                VerticalAlign::Sub => VerticalAlignC::Sub,
                VerticalAlign::Super => VerticalAlignC::Super,
                VerticalAlign::Top => VerticalAlignC::Top,
                VerticalAlign::TextTop => VerticalAlignC::TextTop,
                VerticalAlign::Middle => VerticalAlignC::Middle,
                VerticalAlign::Bottom => VerticalAlignC::Bottom,
                VerticalAlign::TextBottom => VerticalAlignC::TextBottom,
                VerticalAlign::Lp(l) => VerticalAlignC::Lp(lp(l)),
            }
        }
        P::TextDecorationLine(v) => reset.text_decoration_line = *v,
        P::TextDecorationColor(v) => reset.text_decoration_color = v.in_scheme(color.dark),
        P::TextDecorationStyle(v) => reset.text_decoration_style = *v,
        P::TextDecorationThickness(v) => {
            reset.text_decoration_thickness = match v {
                TextDecorationThickness::Auto => DecoThicknessC::Auto,
                TextDecorationThickness::FromFont => DecoThicknessC::FromFont,
                TextDecorationThickness::Lp(l) => DecoThicknessC::Lp(lp(l)),
            }
        }
        P::TextUnderlineOffset(v) => {
            reset.text_underline_offset = match v {
                TextUnderlineOffset::Auto => UnderlineOffsetC::Auto,
                TextUnderlineOffset::Lp(l) => UnderlineOffsetC::Lp(lp(l)),
            }
        }
        P::Content(c) => *raw_content = Some(c.clone()),
        P::CounterReset(v) => reset.counter_reset = v.iter().cloned().collect(),
        P::CounterIncrement(v) => reset.counter_increment = v.iter().cloned().collect(),
        P::CounterSet(v) => reset.counter_set = v.iter().cloned().collect(),
        P::LineClamp(n) => reset.line_clamp = *n,
        P::Quotes(q) => match q {
            Quotes::None => inh.quotes = Arc::from([]),
            Quotes::Pairs(p) => inh.quotes = p.clone(),
        },
        P::Transform(v) => {
            if v.iter().all(|op| matches!(op, TransformOp::Translate(_))) {
                // Only translations: the layout moves the box.
                let (mut x, mut y) = (LP::ZERO, LP::ZERO);
                for op in v {
                    let TransformOp::Translate([tx, ty]) = op else { continue };
                    let (tx, ty) = (lp(tx), lp(ty));
                    x = LP { px: F32(saturate(x.px.0 + tx.px.0)), pct: F32(saturate(x.pct.0 + tx.pct.0)) };
                    y = LP { px: F32(saturate(y.px.0 + ty.px.0)), pct: F32(saturate(y.pct.0 + ty.pct.0)) };
                }
                reset.translate = [x, y];
                reset.transform = Arc::from([]);
            } else {
                // Anything else is applied when painting, as one matrix over the box.
                reset.translate = [LP::ZERO; 2];
                reset.transform = v
                    .iter()
                    .map(|op| match op {
                        TransformOp::Translate([tx, ty]) => TransformOpC::Translate([lp(tx), lp(ty)]),
                        TransformOp::Matrix(m) => TransformOpC::Matrix(m.map(|f| F32(saturate(f)))),
                        TransformOp::Rotate(a) => TransformOpC::Rotate(F32(saturate(*a))),
                    })
                    .collect();
            }
            reset.transformed = !v.is_empty();
        }
        P::AnimationName(v) => reset.animation_name = v.iter().cloned().collect(),
        P::AnimationDuration(v) => reset.animation_duration = v.iter().map(|f| F32(*f)).collect(),
        P::AnimationTimingFunction(v) => reset.animation_timing = v.iter().copied().collect(),
        P::AnimationDelay(v) => reset.animation_delay = v.iter().map(|f| F32(*f)).collect(),
        P::AnimationIterationCount(v) => reset.animation_iterations = v.iter().map(|f| F32(*f)).collect(),
        P::AnimationDirection(v) => reset.animation_direction = v.iter().copied().collect(),
        P::AnimationFillMode(v) => reset.animation_fill = v.iter().copied().collect(),
        P::AnimationPlayState(_) => {}
        P::TransitionProperty(v) => reset.transition_property = v.iter().cloned().collect(),
        P::TransitionDuration(v) => reset.transition_duration = v.iter().map(|f| F32(*f)).collect(),
        P::TransitionDelay(v) => reset.transition_delay = v.iter().map(|f| F32(*f)).collect(),
        P::TransitionTimingFunction(v) => reset.transition_timing = v.iter().copied().collect(),
        P::TransformOrigin(v) => reset.transform_origin = [lp(&v[0]), lp(&v[1])],
        P::Filter(v) => reset.filter = v.iter().map(|f| filter_c(f, ctx, color.dark)).collect(),
        P::BackdropFilter(v) => reset.backdrop_filter = v.iter().map(|f| filter_c(f, ctx, color.dark)).collect(),
        P::MixBlendMode(v) => reset.mix_blend_mode = *v,
        P::Clip(v) => {
            reset.clip = v.as_ref().map(|sides| {
                let near = |k: usize| LP { px: F32(sides[k].as_ref().map_or(0.0, |l| l.to_px(ctx))), pct: F32(0.0) };
                // The right and bottom edges are measured from the left and top ones.
                let far = |k: usize| match &sides[k] {
                    Some(l) => LP { px: F32(-l.to_px(ctx)), pct: F32(100.0) },
                    None => LP { px: F32(0.0), pct: F32(0.0) },
                };
                Arc::new(crate::ClipShapeC::Inset { sides: [near(0), far(1), far(2), near(3)], radius: LP { px: F32(0.0), pct: F32(0.0) } })
            })
        }
        P::ClipPath(v) => reset.clip_path = v.as_ref().map(|s| Arc::new(clip_shape_c(s, ctx))),
        P::CssWide(..) | P::Unparsed(..) | P::Custom(..) => {}
    }
}

/// Infinity becomes the largest finite value of its sign, NaN becomes 0 (a sum of huge lengths must not vanish).
/// The style an element with style `base` has when `decls` (the declarations of a keyframe) are applied to it:
/// for reading the values a keyframe gives. Relative units refer to the element's font size.
pub fn apply_declarations(base: &ComputedStyle, decls: &[&PropertyDeclaration], device: &Device) -> ComputedStyle {
    let mut st = base.clone();
    let ctx = Context { font_size: base.inherited.font_size.0, root_font_size: 16.0, viewport_w: device.width, viewport_h: device.height, ch: 0.5, ex: 0.5 };
    let parent = (*base.inherited).clone();
    let (inh, reset) = (Arc::make_mut(&mut st.inherited), Arc::make_mut(&mut st.reset));
    let mut raw = None;
    for d in decls {
        match d {
            PropertyDeclaration::Color(c) => inh.color = c.resolve(Ink { color: parent.color, dark: inh.color_scheme.is_dark() }),
            PropertyDeclaration::FontSize(f) => {
                let size = parent.font_size.0;
                inh.font_size = F32(match f {
                    FontSize::Keyword(k) => FONT_SIZE_TABLE[usize::from((*k).min(7))],
                    FontSize::Larger => size * 1.2,
                    FontSize::Smaller => size / 1.2,
                    FontSize::Lp(lp) => lp.compute(&ctx).map_or(size, |v| v.resolve(size)).max(0.0),
                });
                inh.font_size_keyword = None;
            }
            PropertyDeclaration::CssWide(..) | PropertyDeclaration::Unparsed(..) | PropertyDeclaration::Custom(..) => {}
            d => set_value(d, &ctx, &parent, inh, reset, &mut raw),
        }
    }
    st
}

fn saturate(v: f32) -> f32 {
    if v.is_nan() { 0.0 } else { v.clamp(f32::MIN, f32::MAX) }
}

/// Copies one longhand's computed value from `(si, sr)` to `(di, dr)` (for `inherit`/`initial`).
fn copy_field(id: LonghandId, si: &InheritedStyle, sr: &ResetStyle, di: &mut InheritedStyle, dr: &mut ResetStyle) {
    use LonghandId as L;
    match id {
        L::Color => di.color = si.color,
        L::FontFamily => di.font_family = si.font_family.clone(),
        L::FontSize => {
            di.font_size = si.font_size;
            di.font_size_keyword = si.font_size_keyword;
        }
        L::FontWeight => di.font_weight = si.font_weight,
        L::FontStyle => di.font_style = si.font_style,
        L::LineHeight => di.line_height = si.line_height,
        L::TextAlign => di.text_align = si.text_align,
        L::TextIndent => di.text_indent = si.text_indent,
        L::BorderCollapse => di.border_collapse = si.border_collapse,
        L::BorderSpacing => di.border_spacing = si.border_spacing,
        L::TableLayout => dr.table_layout = sr.table_layout,
        L::TextOverflow => dr.text_overflow = sr.text_overflow,
        L::TextDecorationColor => dr.text_decoration_color = sr.text_decoration_color,
        L::TextDecorationStyle => dr.text_decoration_style = sr.text_decoration_style,
        L::TextDecorationThickness => dr.text_decoration_thickness = sr.text_decoration_thickness,
        L::TextUnderlineOffset => dr.text_underline_offset = sr.text_underline_offset,
        L::LineClamp => dr.line_clamp = sr.line_clamp,
        L::GridTemplateColumns => dr.grid_template_columns = sr.grid_template_columns.clone(),
        L::GridTemplateRows => dr.grid_template_rows = sr.grid_template_rows.clone(),
        L::GridAutoColumns => dr.grid_auto_columns = sr.grid_auto_columns.clone(),
        L::GridAutoRows => dr.grid_auto_rows = sr.grid_auto_rows.clone(),
        L::GridTemplateAreas => dr.grid_template_areas = sr.grid_template_areas.clone(),
        L::GridAreaName => dr.grid_area_name = sr.grid_area_name.clone(),
        L::GridAutoFlow => dr.grid_auto_flow = sr.grid_auto_flow,
        L::GridColumnStart => dr.grid_column_start = sr.grid_column_start,
        L::GridColumnEnd => dr.grid_column_end = sr.grid_column_end,
        L::GridRowStart => dr.grid_row_start = sr.grid_row_start,
        L::GridRowEnd => dr.grid_row_end = sr.grid_row_end,
        L::JustifyItems => dr.justify_items = sr.justify_items,
        L::JustifySelf => dr.justify_self = sr.justify_self,
        L::FlexDirection => dr.flex_direction = sr.flex_direction,
        L::FlexWrap => dr.flex_wrap = sr.flex_wrap,
        L::JustifyContent => dr.justify_content = sr.justify_content,
        L::AlignItems => dr.align_items = sr.align_items,
        L::AlignSelf => dr.align_self = sr.align_self,
        L::AlignContent => dr.align_content = sr.align_content,
        L::FlexGrow => dr.flex_grow = sr.flex_grow,
        L::FlexShrink => dr.flex_shrink = sr.flex_shrink,
        L::FlexBasis => (dr.flex_basis, dr.flex_basis_pct) = (sr.flex_basis, sr.flex_basis_pct),
        L::Order => dr.order = sr.order,
        L::RowGap => dr.row_gap = sr.row_gap,
        L::ColumnGap => dr.column_gap = sr.column_gap,
        L::ColumnCount => dr.column_count = sr.column_count,
        L::ColumnWidth => dr.column_width = sr.column_width,
        L::TextTransform => di.text_transform = si.text_transform,
        L::WhiteSpace => di.white_space = si.white_space,
        L::TabSize => di.tab_size = si.tab_size,
        L::WordBreak => di.word_break = si.word_break,
        L::Quotes => di.quotes = si.quotes.clone(),
        L::OverflowWrap => di.overflow_wrap = si.overflow_wrap,
        L::TextWrap => di.text_wrap = si.text_wrap,
        L::Hyphens => di.hyphens = si.hyphens,
        L::FontVariantCaps => di.font_variant_caps = si.font_variant_caps,
        L::FontVariantLigatures => di.font_variant_ligatures = si.font_variant_ligatures,
        L::FontVariantNumeric => di.font_variant_numeric = si.font_variant_numeric,
        L::FontFeatureSettings => di.font_feature_settings = si.font_feature_settings.clone(),
        L::LetterSpacing => di.letter_spacing = si.letter_spacing,
        L::TextShadow => di.text_shadow = si.text_shadow.clone(),
        L::WordSpacing => di.word_spacing = si.word_spacing,
        L::ListStyleType => di.list_style_type = si.list_style_type,
        L::ListStylePosition => di.list_style_position = si.list_style_position,
        L::Visibility => di.visibility = si.visibility,
        L::Display => dr.display = sr.display,
        L::Position => dr.position = sr.position,
        L::Float => dr.float = sr.float,
        L::Clear => dr.clear = sr.clear,
        L::BoxSizing => dr.box_sizing = sr.box_sizing,
        L::Width => {
            dr.width = sr.width;
            dr.width_intrinsic = sr.width_intrinsic;
        }
        L::Height => dr.height = sr.height,
        L::MinWidth => dr.min_width = sr.min_width,
        L::MinHeight => dr.min_height = sr.min_height,
        L::MaxWidth => dr.max_width = sr.max_width,
        L::MaxHeight => dr.max_height = sr.max_height,
        L::MarginTop => dr.margin[0] = sr.margin[0],
        L::MarginRight => dr.margin[1] = sr.margin[1],
        L::MarginBottom => dr.margin[2] = sr.margin[2],
        L::MarginLeft => dr.margin[3] = sr.margin[3],
        L::PaddingTop => dr.padding[0] = sr.padding[0],
        L::PaddingRight => dr.padding[1] = sr.padding[1],
        L::PaddingBottom => dr.padding[2] = sr.padding[2],
        L::PaddingLeft => dr.padding[3] = sr.padding[3],
        L::BorderTopWidth => dr.border_width[0] = sr.border_width[0],
        L::BorderRightWidth => dr.border_width[1] = sr.border_width[1],
        L::BorderBottomWidth => dr.border_width[2] = sr.border_width[2],
        L::BorderLeftWidth => dr.border_width[3] = sr.border_width[3],
        L::BorderTopStyle => dr.border_style[0] = sr.border_style[0],
        L::BorderRightStyle => dr.border_style[1] = sr.border_style[1],
        L::BorderBottomStyle => dr.border_style[2] = sr.border_style[2],
        L::BorderLeftStyle => dr.border_style[3] = sr.border_style[3],
        L::BorderTopColor => dr.border_color[0] = sr.border_color[0],
        L::BorderRightColor => dr.border_color[1] = sr.border_color[1],
        L::BorderBottomColor => dr.border_color[2] = sr.border_color[2],
        L::BorderLeftColor => dr.border_color[3] = sr.border_color[3],
        L::BorderTopLeftRadius => dr.border_radius[0] = sr.border_radius[0],
        L::BorderTopRightRadius => dr.border_radius[1] = sr.border_radius[1],
        L::BorderBottomRightRadius => dr.border_radius[2] = sr.border_radius[2],
        L::BorderBottomLeftRadius => dr.border_radius[3] = sr.border_radius[3],
        L::BackgroundColor => dr.background_color = sr.background_color,
        L::BackgroundImage => {
            dr.background_image = sr.background_image.clone();
            dr.background_gradient = sr.background_gradient.clone();
        }
        L::BackgroundPosition => dr.background_position = sr.background_position.clone(),
        L::BackgroundSize => dr.background_size = sr.background_size.clone(),
        L::BackgroundRepeat => dr.background_repeat = sr.background_repeat.clone(),
        L::BoxShadow => dr.box_shadow = sr.box_shadow.clone(),
        L::OutlineWidth => dr.outline_width = sr.outline_width,
        L::OutlineStyle => dr.outline_style = sr.outline_style,
        L::OutlineColor => dr.outline_color = sr.outline_color,
        L::OutlineOffset => dr.outline_offset = sr.outline_offset,
        L::AspectRatio => dr.aspect_ratio = sr.aspect_ratio,
        L::Cursor => di.cursor = si.cursor,
        L::PointerEvents => di.pointer_events = si.pointer_events,
        L::UserSelect => di.user_select = si.user_select,
        L::Appearance => dr.appearance = sr.appearance,
        L::AccentColor => di.accent_color = si.accent_color,
        L::CaretColor => di.caret_color = si.caret_color,
        L::Fill => di.fill = si.fill,
        L::ColorScheme => di.color_scheme = si.color_scheme,
        L::MaskImage => dr.mask_image = sr.mask_image.clone(),
        L::MaskPosition => dr.mask_position = sr.mask_position.clone(),
        L::MaskSize => dr.mask_size = sr.mask_size.clone(),
        L::MaskRepeat => dr.mask_repeat = sr.mask_repeat.clone(),
        L::ObjectFit => dr.object_fit = sr.object_fit,
        L::ObjectPosition => dr.object_position = sr.object_position,
        L::OverflowX => dr.overflow_x = sr.overflow_x,
        L::OverflowY => dr.overflow_y = sr.overflow_y,
        L::Top => dr.inset[0] = sr.inset[0],
        L::Right => dr.inset[1] = sr.inset[1],
        L::Bottom => dr.inset[2] = sr.inset[2],
        L::Left => dr.inset[3] = sr.inset[3],
        L::ZIndex => dr.z_index = sr.z_index,
        L::Opacity => dr.opacity = sr.opacity,
        L::VerticalAlign => dr.vertical_align = sr.vertical_align,
        L::TextDecorationLine => dr.text_decoration_line = sr.text_decoration_line,
        L::CounterReset => dr.counter_reset = sr.counter_reset.clone(),
        L::CounterIncrement => dr.counter_increment = sr.counter_increment.clone(),
        L::CounterSet => dr.counter_set = sr.counter_set.clone(),
        L::Content => dr.content = sr.content.clone(),
        L::Transform => {
            dr.translate = sr.translate;
            dr.transform = sr.transform.clone();
            dr.transformed = sr.transformed;
        }
        L::TransformOrigin => dr.transform_origin = sr.transform_origin,
        L::Filter => dr.filter = sr.filter.clone(),
        L::BackdropFilter => dr.backdrop_filter = sr.backdrop_filter.clone(),
        L::MixBlendMode => dr.mix_blend_mode = sr.mix_blend_mode,
        L::ClipPath => dr.clip_path = sr.clip_path.clone(),
        L::Clip => dr.clip = sr.clip.clone(),
        L::AnimationName => dr.animation_name = sr.animation_name.clone(),
        L::AnimationDuration => dr.animation_duration = sr.animation_duration.clone(),
        L::AnimationTimingFunction => dr.animation_timing = sr.animation_timing.clone(),
        L::AnimationDelay => dr.animation_delay = sr.animation_delay.clone(),
        L::AnimationIterationCount => dr.animation_iterations = sr.animation_iterations.clone(),
        L::AnimationDirection => dr.animation_direction = sr.animation_direction.clone(),
        L::AnimationFillMode => dr.animation_fill = sr.animation_fill.clone(),
        L::AnimationPlayState => {}
        L::TransitionProperty => dr.transition_property = sr.transition_property.clone(),
        L::TransitionDuration => dr.transition_duration = sr.transition_duration.clone(),
        L::TransitionDelay => dr.transition_delay = sr.transition_delay.clone(),
        L::TransitionTimingFunction => dr.transition_timing = sr.transition_timing.clone(),
    }
}

/// The computed form of one `filter` function.
fn filter_c(f: &crate::FilterFn, ctx: &Context, dark: bool) -> crate::FilterOpC {
    use crate::{FilterFn as S, FilterOpC as C};
    let px = |l: &LengthPercentage| F32(l.compute(ctx).map_or(0.0, |v| v.px.0).clamp(-1e6, 1e6));
    let n = |v: f32| F32(if v.is_finite() { v.clamp(0.0, 1e6) } else { 0.0 });
    match f {
        S::Blur(l) => C::Blur(F32(px(l).0.max(0.0))),
        S::Brightness(v) => C::Brightness(n(*v)),
        S::Contrast(v) => C::Contrast(n(*v)),
        S::Grayscale(v) => C::Grayscale(n(*v)),
        S::HueRotate(v) => C::HueRotate(F32(if v.is_finite() { *v } else { 0.0 })),
        S::Invert(v) => C::Invert(n(*v)),
        S::Opacity(v) => C::Opacity(n(*v)),
        S::Saturate(v) => C::Saturate(n(*v)),
        S::Sepia(v) => C::Sepia(n(*v)),
        S::DropShadow { dx, dy, blur, color } => C::DropShadow { dx: px(dx), dy: px(dy), blur: F32(px(blur).0.max(0.0)), color: color.in_scheme(dark) },
    }
}

/// The computed form of a `clip-path` shape.
fn clip_shape_c(s: &crate::ClipShape, ctx: &Context) -> crate::ClipShapeC {
    use crate::{ClipShape as S, ClipShapeC as C};
    let lp = |v: &LengthPercentage| v.compute(ctx).unwrap_or(LP::ZERO);
    match s {
        S::Inset { sides, radius } => C::Inset { sides: [lp(&sides[0]), lp(&sides[1]), lp(&sides[2]), lp(&sides[3])], radius: lp(radius) },
        S::Circle { r, at } => C::Circle { r: r.as_ref().map(lp), at: [lp(&at[0]), lp(&at[1])] },
        S::Ellipse { r, at } => C::Ellipse { r: r.as_ref().map(|r| [lp(&r[0]), lp(&r[1])]), at: [lp(&at[0]), lp(&at[1])] },
        S::Polygon(p) => C::Polygon(p.iter().map(|q| [lp(&q[0]), lp(&q[1])]).collect()),
    }
}
