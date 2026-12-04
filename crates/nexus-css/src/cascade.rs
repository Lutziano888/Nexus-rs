//! The cascade: rule index, selector matching, cascading, `var()` substitution and
//! computed values. The DOM is walked iteratively in tree order, so parents are always
//! styled before their children.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use cssparser::{Parser, Token};
use nexus_dom::{Document, NodeId};

use crate::computed::{
    ComputedStyle, ContentC, CustomProps, InheritedStyle, LineHeightC, MaxSizeC, ResetStyle, SizeC, VerticalAlignC,
    FONT_SIZE_TABLE, MEDIUM,
};
use crate::declarations::{parse_declaration_block, DeclarationBlock};
use crate::interner::Interner;
use crate::media::Device;
use crate::properties::{
    parse_property, BorderStyle, Content, ContentItem, CssWideKeyword, Display, Float, FontSize, FontWeight,
    LineHeight, LonghandId, MaxSize, Overflow, Position, PropertyDeclaration, Size, UnparsedValue, VerticalAlign,
};
use crate::selectors::{matches, PseudoElement, RuleKey, Selector};
use crate::stylesheet::{CssRule, Origin, Stylesheet};
use crate::values::{err, Context, Length, LengthPercentage, PErr, F32, LP};

/// Number of longhands.
const N: usize = LonghandId::ALL.len();
/// Upper bound for the text produced by `var()` substitution (guards against exponential growth).
const MAX_SUBSTITUTION: usize = 64 * 1024;
/// Upper bound for nested custom-property references.
const MAX_VAR_DEPTH: usize = 64;

/// Computed styles of one document, indexed by node.
pub struct StyleMap {
    styles: Vec<Option<ComputedStyle>>,
    before: HashMap<NodeId, ComputedStyle>,
    after: HashMap<NodeId, ComputedStyle>,
}

impl StyleMap {
    /// Style of an element; `None` for non-elements and elements inside `display: none`.
    pub fn get(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.styles.get(id.index()).and_then(Option::as_ref)
    }

    /// `::before` style, only present when it generates content.
    pub fn before(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.before.get(&id)
    }

    /// `::after` style, only present when it generates content.
    pub fn after(&self, id: NodeId) -> Option<&ComputedStyle> {
        self.after.get(&id)
    }

    /// Number of distinct (inherited, reset) style structs in use by elements.
    pub fn distinct(&self) -> (usize, usize) {
        let mut inherited = HashSet::new();
        let mut reset = HashSet::new();
        for s in self.styles.iter().flatten() {
            inherited.insert(Arc::as_ptr(&s.inherited));
            reset.insert(Arc::as_ptr(&s.reset));
        }
        (inherited.len(), reset.len())
    }
}

/// Computes the style of every rendered element of `doc`. `sheets` are in cascade order
/// (user-agent sheet first, then author sheets in document order).
pub fn compute_styles(doc: &Document, sheets: &[&Stylesheet], device: &Device) -> StyleMap {
    let index = RuleIndex::new(sheets, device);
    let mut styler = Styler::new(doc, device);
    let mut map = StyleMap { styles: vec![None; doc.len()], before: HashMap::new(), after: HashMap::new() };
    let (mut matched, mut main, mut before, mut after) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());

    for el in doc.descendants(doc.root()) {
        if doc.element(el).is_none() {
            continue;
        }
        let parent = match doc.parent_element(el) {
            Some(p) => match &map.styles[p.index()] {
                Some(s) if s.reset.display != Display::None => Some(s.clone()),
                _ => continue,
            },
            None => None,
        };
        let is_root = parent.is_none();

        matched.clear();
        main.clear();
        before.clear();
        after.clear();
        index.collect(doc, el, &mut matched);
        for &r in &matched {
            match r.selector.pseudo_element() {
                None => main.push(r),
                Some(PseudoElement::Before) => before.push(r),
                Some(PseudoElement::After) => after.push(r),
                Some(PseudoElement::Other) => {}
            }
        }

        let inline = doc.attr(el, "style").map(parse_declaration_block);
        let style = styler.compute(parent.as_ref(), &main, inline.as_ref(), el, is_root);
        if style.reset.display != Display::None {
            for (rules, target) in [(&before, &mut map.before), (&after, &mut map.after)] {
                if rules.is_empty() {
                    continue;
                }
                let pseudo = styler.compute(Some(&style), rules, None, el, false);
                if matches!(pseudo.reset.content, ContentC::Items(_)) && pseudo.reset.display != Display::None {
                    target.insert(el, pseudo);
                }
            }
        }
        map.styles[el.index()] = Some(style);
    }
    map
}

// ---------- rule index ----------

struct IndexedRule<'a> {
    selector: &'a Selector,
    block: &'a DeclarationBlock,
    origin: Origin,
    specificity: u32,
    order: u32,
}

/// Style rules bucketed by the rightmost compound's id, class, tag or none.
#[derive(Default)]
struct RuleIndex<'a> {
    ids: HashMap<Box<str>, Vec<IndexedRule<'a>>>,
    classes: HashMap<Box<str>, Vec<IndexedRule<'a>>>,
    tags: HashMap<Box<str>, Vec<IndexedRule<'a>>>,
    universal: Vec<IndexedRule<'a>>,
}

impl<'a> RuleIndex<'a> {
    fn new(sheets: &[&'a Stylesheet], device: &Device) -> Self {
        let mut index = RuleIndex::default();
        let mut order = 0;
        for sheet in sheets {
            index.add(&sheet.rules, sheet.origin, device, &mut order);
        }
        index
    }

    fn add(&mut self, rules: &'a [CssRule], origin: Origin, device: &Device, order: &mut u32) {
        for rule in rules {
            match rule {
                CssRule::Style(r) => {
                    for selector in &r.selectors.0 {
                        if selector.pseudo_element() == Some(PseudoElement::Other) {
                            continue;
                        }
                        let rule =
                            IndexedRule { selector, block: &r.block, origin, specificity: selector.specificity(), order: *order };
                        match selector.key() {
                            RuleKey::Id(k) => self.ids.entry(Box::from(&*k)).or_default().push(rule),
                            RuleKey::Class(k) => self.classes.entry(Box::from(&*k)).or_default().push(rule),
                            RuleKey::Tag(k) => self.tags.entry(Box::from(&*k)).or_default().push(rule),
                            RuleKey::Universal => self.universal.push(rule),
                        }
                    }
                    *order += 1;
                }
                CssRule::Media(query, inner) => {
                    if query.evaluate(device) {
                        self.add(inner, origin, device, order);
                    }
                }
                CssRule::Import(..) => {}
            }
        }
    }

    /// All rules matching `el`, sorted by (specificity, source order).
    fn collect<'s>(&'s self, doc: &Document, el: NodeId, out: &mut Vec<&'s IndexedRule<'a>>) {
        let mut consider = |list: Option<&'s Vec<IndexedRule<'a>>>| {
            for r in list.into_iter().flatten() {
                if matches(r.selector, doc, el) {
                    out.push(r);
                }
            }
        };
        if let Some(id) = doc.attr(el, "id") {
            consider(self.ids.get(id));
        }
        if let Some(class) = doc.attr(el, "class") {
            for (i, c) in class.split_ascii_whitespace().enumerate() {
                if !class.split_ascii_whitespace().take(i).any(|p| p == c) {
                    consider(self.classes.get(c));
                }
            }
        }
        if let Some(local) = doc.local_name(el) {
            if local.bytes().any(|b| b.is_ascii_uppercase()) {
                consider(self.tags.get(local.to_ascii_lowercase().as_str()));
            } else {
                consider(self.tags.get(local));
            }
        }
        consider(Some(&self.universal));
        out.sort_by_key(|r| (r.specificity, r.order));
    }
}

// ---------- cascading ----------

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
        // `revert` is treated like `unset` (no per-origin rollback).
        CssWideKeyword::Unset | CssWideKeyword::Revert => {
            if id.inherited() {
                Val::Inherit
            } else {
                Val::Initial
            }
        }
    }
}

/// Substituted-and-parsed `var()` values of one element, keyed by the shared value.
type SubstCache = Vec<(*const UnparsedValue, Option<Vec<PropertyDeclaration>>)>;

fn resolve_value<'x>(
    d: Option<&'x PropertyDeclaration>,
    id: LonghandId,
    custom: Option<&CustomProps>,
    cache: &mut SubstCache,
) -> Val<'x> {
    let Some(d) = d else { return Val::Unspecified };
    match d {
        PropertyDeclaration::CssWide(_, kw) => wide(*kw, id),
        PropertyDeclaration::Unparsed(_, u) => {
            let key = Arc::as_ptr(u);
            let i = match cache.iter().position(|(k, _)| *k == key) {
                Some(i) => i,
                None => {
                    cache.push((key, substitute_and_parse(u, id, custom)));
                    cache.len() - 1
                }
            };
            // Invalid at computed-value time: behaves as `unset`.
            match cache[i].1.as_ref().and_then(|list| list.iter().find(|x| x.id() == Some(id))) {
                Some(PropertyDeclaration::CssWide(_, kw)) => wide(*kw, id),
                Some(x) => Val::Owned(x.clone()),
                None => wide(CssWideKeyword::Unset, id),
            }
        }
        other => Val::Decl(other),
    }
}

fn substitute_and_parse(u: &UnparsedValue, id: LonghandId, custom: Option<&CustomProps>) -> Option<Vec<PropertyDeclaration>> {
    let mut text = String::new();
    substitute_str(&u.css, &mut MapLookup(custom), &mut text)?;
    let name = u.shorthand.map_or(id.name(), |s| s.name());
    let mut input = Parser::new(&text);
    let mut out = Vec::new();
    parse_property(name, &mut input, &mut out).ok()?;
    input.expect_exhausted().ok()?;
    Some(out)
}

// ---------- var() substitution ----------

trait Lookup {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>>;
}

/// Lookup in already-resolved custom properties.
struct MapLookup<'m>(Option<&'m CustomProps>);

impl Lookup for MapLookup<'_> {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>> {
        self.0?.get(name).cloned()
    }
}

fn contains_var(s: &str) -> bool {
    s.as_bytes().windows(4).any(|w| w.eq_ignore_ascii_case(b"var("))
}

/// Copies `css` into `out` with every `var()` replaced. `None` if a reference is missing
/// (and has no fallback) or the result grows past [`MAX_SUBSTITUTION`].
fn substitute_str(css: &str, lookup: &mut dyn Lookup, out: &mut String) -> Option<()> {
    let mut input = Parser::new(css);
    substitute(&mut input, lookup, out).ok()
}

fn substitute(input: &mut Parser<'_>, lookup: &mut dyn Lookup, out: &mut String) -> Result<(), PErr> {
    loop {
        let start = input.position();
        let token = match input.next_including_whitespace_and_comments() {
            Ok(t) => t.clone(),
            Err(_) => return Ok(()),
        };
        match token {
            Token::Function(ref name) if name.eq_ignore_ascii_case("var") => {
                input.parse_nested_block(|i| substitute_var(i, lookup, out))?;
            }
            Token::Function(_) | Token::ParenthesisBlock | Token::SquareBracketBlock | Token::CurlyBracketBlock => {
                out.push_str(input.slice_from(start));
                input.parse_nested_block(|i| substitute(i, lookup, out))?;
                out.push(match token {
                    Token::SquareBracketBlock => ']',
                    Token::CurlyBracketBlock => '}',
                    _ => ')',
                });
            }
            _ => out.push_str(input.slice_from(start)),
        }
        if out.len() > MAX_SUBSTITUTION {
            return Err(err(input));
        }
    }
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
            out.push_str(&v);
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
    /// name → (shared name, raw value); later declarations already won.
    declared: HashMap<&'c str, (&'c Arc<str>, &'c Arc<str>)>,
    inherited: Option<&'c CustomProps>,
    state: HashMap<&'c str, CustomState>,
    depth: usize,
}

impl<'c> CustomResolver<'c> {
    fn resolve(&mut self, name: &str) -> Option<Arc<str>> {
        let Some((&key, &(_, raw))) = self.declared.get_key_value(name) else {
            return self.inherited?.get(name).cloned();
        };
        match self.state.get(key) {
            Some(CustomState::Done(v)) => return v.clone(),
            // A reference cycle: every member is invalid.
            Some(CustomState::InProgress) => return None,
            None => {}
        }
        let trimmed = raw.trim();
        if ["inherit", "unset", "revert", "revert-layer"].iter().any(|k| trimmed.eq_ignore_ascii_case(k)) {
            return self.inherited?.get(name).cloned();
        }
        if trimmed.eq_ignore_ascii_case("initial") || self.depth >= MAX_VAR_DEPTH {
            return None;
        }
        self.state.insert(key, CustomState::InProgress);
        self.depth += 1;
        let result = if contains_var(raw) {
            let mut out = String::new();
            substitute_str(raw, self, &mut out).map(|()| Arc::from(out))
        } else {
            Some(raw.clone())
        };
        self.depth -= 1;
        self.state.insert(key, CustomState::Done(result.clone()));
        result
    }
}

impl Lookup for CustomResolver<'_> {
    fn lookup(&mut self, name: &str) -> Option<Arc<str>> {
        self.resolve(name)
    }
}

fn resolve_customs(declared: &[(&Arc<str>, &Arc<str>)], inherited: Option<&CustomProps>) -> Option<Arc<CustomProps>> {
    let mut resolver = CustomResolver {
        declared: declared.iter().map(|&(n, v)| (&**n, (n, v))).collect(),
        inherited,
        state: HashMap::new(),
        depth: 0,
    };
    let mut map: CustomProps = inherited.cloned().unwrap_or_default();
    let names: Vec<(&str, &Arc<str>)> = resolver.declared.iter().map(|(&k, &(n, _))| (k, n)).collect();
    for (key, name) in names {
        match resolver.resolve(key) {
            Some(v) => {
                map.insert(name.clone(), v);
            }
            None => {
                map.remove(key);
            }
        }
    }
    if map.is_empty() { None } else { Some(Arc::new(map)) }
}

// ---------- computed values ----------

struct Styler<'d> {
    doc: &'d Document,
    viewport_w: f32,
    viewport_h: f32,
    inherited: Interner<InheritedStyle>,
    resets: Interner<ResetStyle>,
    initial_inh: Arc<InheritedStyle>,
    initial_reset: Arc<ResetStyle>,
    /// Initial values with `display: block` (root, flex/grid items).
    initial_reset_block: Arc<ResetStyle>,
    root_font_size: Option<f32>,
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
    fn new(doc: &'d Document, device: &Device) -> Self {
        let mut inherited = Interner::new();
        let mut resets = Interner::new();
        let initial_inh = inherited.intern(InheritedStyle::initial());
        let initial_reset = resets.intern(ResetStyle::initial());
        let initial_reset_block = resets.intern(ResetStyle { display: Display::Block, ..ResetStyle::initial() });
        Styler {
            doc,
            viewport_w: device.width,
            viewport_h: device.height,
            inherited,
            resets,
            initial_inh,
            initial_reset,
            initial_reset_block,
            root_font_size: None,
        }
    }

    fn compute(
        &mut self,
        parent: Option<&ComputedStyle>,
        rules: &[&IndexedRule<'_>],
        inline: Option<&DeclarationBlock>,
        el: NodeId,
        is_root: bool,
    ) -> ComputedStyle {
        let blockify_ctx = is_root || parent.is_some_and(|p| is_flex_or_grid(p.reset.display));
        let parent_custom = parent.and_then(|p| p.custom.clone());
        let pi = parent.map_or_else(|| self.initial_inh.clone(), |p| p.inherited.clone());

        // Fast path: nothing applies, so everything inherits or is initial.
        if rules.is_empty() && inline.is_none_or(|b| b.decls.is_empty()) {
            let reset = if blockify_ctx { self.initial_reset_block.clone() } else { self.initial_reset.clone() };
            if is_root {
                self.root_font_size = Some(pi.font_size.0);
            }
            return ComputedStyle { inherited: pi, reset, custom: parent_custom };
        }

        // Cascade, lowest priority first.
        let mut decls: [Option<&PropertyDeclaration>; N] = [None; N];
        let mut customs = Vec::new();
        for r in rules.iter().filter(|r| r.origin == Origin::UserAgent) {
            apply_block(&mut decls, &mut customs, r.block, false);
        }
        for r in rules.iter().filter(|r| r.origin == Origin::Author) {
            apply_block(&mut decls, &mut customs, r.block, false);
        }
        if let Some(b) = inline {
            apply_block(&mut decls, &mut customs, b, false);
        }
        for r in rules.iter().filter(|r| r.origin == Origin::Author) {
            apply_block(&mut decls, &mut customs, r.block, true);
        }
        if let Some(b) = inline {
            apply_block(&mut decls, &mut customs, b, true);
        }
        for r in rules.iter().filter(|r| r.origin == Origin::UserAgent) {
            apply_block(&mut decls, &mut customs, r.block, true);
        }

        let custom = if customs.is_empty() { parent_custom } else { resolve_customs(&customs, parent_custom.as_deref()) };
        let custom_ref = custom.as_deref();
        let pr = parent.map_or_else(|| self.initial_reset.clone(), |p| p.reset.clone());
        let mut inh = (*pi).clone();
        let mut reset = (*self.initial_reset).clone();
        let mut cache = SubstCache::new();
        let ctx_for = |font_size: f32, root: f32| Context {
            font_size,
            root_font_size: root,
            viewport_w: self.viewport_w,
            viewport_h: self.viewport_h,
        };

        // 1. font-family (the font-size keyword rule depends on it).
        let family = resolve_value(decls[LonghandId::FontFamily as usize], LonghandId::FontFamily, custom_ref, &mut cache);
        match family {
            Val::Initial => inh.font_family = self.initial_inh.font_family.clone(),
            ref v => {
                if let Some(PropertyDeclaration::FontFamily(f)) = v.decl() {
                    inh.font_family = f.clone();
                }
            }
        }

        // 2. font-size, relative to the parent.
        let fs = resolve_value(decls[LonghandId::FontSize as usize], LonghandId::FontSize, custom_ref, &mut cache);
        let scale = if inh.is_monospace_only() { 13.0 / 16.0 } else { 1.0 };
        let parent_size = pi.font_size.0;
        let keyword = |k: u8| (FONT_SIZE_TABLE[usize::from(k.min(7))] * scale, Some(k));
        let (size, kw) = match fs.decl() {
            Some(PropertyDeclaration::FontSize(f)) => match f {
                FontSize::Keyword(k) => keyword(*k),
                FontSize::Larger => (parent_size * 1.2, None),
                FontSize::Smaller => (parent_size / 1.2, None),
                FontSize::Lp(lp) => {
                    let ctx = ctx_for(parent_size, self.root_font_size.unwrap_or(16.0));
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
        let ctx = ctx_for(own_size, root_size);

        // 3. color (`currentcolor` elsewhere refers to it).
        match resolve_value(decls[LonghandId::Color as usize], LonghandId::Color, custom_ref, &mut cache) {
            Val::Initial => inh.color = self.initial_inh.color,
            v => {
                if let Some(PropertyDeclaration::Color(c)) = v.decl() {
                    inh.color = c.resolve(pi.color);
                }
            }
        }

        // 4. everything else.
        for &id in LonghandId::ALL {
            if decls[id as usize].is_none()
                || matches!(id, LonghandId::Color | LonghandId::FontFamily | LonghandId::FontSize)
            {
                continue;
            }
            match resolve_value(decls[id as usize], id, custom_ref, &mut cache) {
                Val::Unspecified => {}
                Val::Inherit => copy_field(id, &pi, &pr, &mut inh, &mut reset),
                Val::Initial => copy_field(id, &self.initial_inh, &self.initial_reset, &mut inh, &mut reset),
                Val::Decl(d) => set_value(d, &ctx, &pi, &mut inh, &mut reset, self.doc, el),
                Val::Owned(d) => set_value(&d, &ctx, &pi, &mut inh, &mut reset, self.doc, el),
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
        let inherited = if inh == *pi { pi } else { self.inherited.intern(inh) };
        let reset = self.resets.intern(reset);
        ComputedStyle { inherited, reset, custom }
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

fn compute_content(c: &Content, doc: &Document, el: NodeId) -> ContentC {
    match c {
        Content::Normal => ContentC::Normal,
        Content::None => ContentC::None,
        Content::Items(items) => ContentC::Items(
            items
                .iter()
                .map(|item| match item {
                    ContentItem::Text(s) => s.clone(),
                    ContentItem::Attr(name) => Arc::from(doc.attr(el, name).unwrap_or("")),
                    ContentItem::OpenQuote => Arc::from("\u{201c}"),
                    ContentItem::CloseQuote => Arc::from("\u{201d}"),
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
    doc: &Document,
    el: NodeId,
) {
    use PropertyDeclaration as P;
    // min()/max()/clamp() mixing lengths and percentages cannot be computed yet: they fall
    // back to 0 (lengths) or auto/none (sizes).
    let lp = |v: &LengthPercentage| v.compute(ctx).unwrap_or(LP::ZERO);
    let size = |v: &Size| match v {
        Size::Auto => SizeC::Auto,
        Size::Lp(l) => l.compute(ctx).map_or(SizeC::Auto, SizeC::Lp),
    };
    let margin = |v: &Size| match v {
        Size::Auto => SizeC::Auto,
        Size::Lp(l) => SizeC::Lp(lp(l)),
    };
    let max = |v: &MaxSize| match v {
        MaxSize::None => MaxSizeC::None,
        MaxSize::Lp(l) => l.compute(ctx).map_or(MaxSizeC::None, MaxSizeC::Lp),
    };
    let spacing = |v: &Option<Length>| F32(v.as_ref().map_or(0.0, |l| l.to_px(ctx)));
    let border = |l: &Length| snap_border(l.to_px(ctx));
    let color = inh.color;
    match d {
        P::Color(_) | P::FontSize(_) => {}
        P::FontFamily(f) => inh.font_family = f.clone(),
        P::FontWeight(w) => {
            inh.font_weight = match *w {
                FontWeight::Absolute(v) => v,
                FontWeight::Bolder => bolder(parent.font_weight),
                FontWeight::Lighter => lighter(parent.font_weight),
            }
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
        P::TextTransform(v) => inh.text_transform = *v,
        P::WhiteSpace(v) => inh.white_space = *v,
        P::LetterSpacing(v) => inh.letter_spacing = spacing(v),
        P::WordSpacing(v) => inh.word_spacing = spacing(v),
        P::ListStyleType(v) => inh.list_style_type = *v,
        P::ListStylePosition(v) => inh.list_style_position = *v,
        P::Visibility(v) => inh.visibility = *v,
        P::Display(v) => reset.display = *v,
        P::Position(v) => reset.position = *v,
        P::Float(v) => reset.float = *v,
        P::Clear(v) => reset.clear = *v,
        P::BoxSizing(v) => reset.box_sizing = *v,
        P::Width(v) => reset.width = size(v),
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
        P::BorderTopColor(c) => reset.border_color[0] = c.resolve(color),
        P::BorderRightColor(c) => reset.border_color[1] = c.resolve(color),
        P::BorderBottomColor(c) => reset.border_color[2] = c.resolve(color),
        P::BorderLeftColor(c) => reset.border_color[3] = c.resolve(color),
        P::BorderTopLeftRadius(v) => reset.border_radius[0] = lp(v),
        P::BorderTopRightRadius(v) => reset.border_radius[1] = lp(v),
        P::BorderBottomRightRadius(v) => reset.border_radius[2] = lp(v),
        P::BorderBottomLeftRadius(v) => reset.border_radius[3] = lp(v),
        P::BackgroundColor(c) => reset.background_color = c.resolve(color),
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
        P::Content(c) => reset.content = compute_content(c, doc, el),
        P::CssWide(..) | P::Unparsed(..) | P::Custom(..) => {}
    }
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
        L::TextTransform => di.text_transform = si.text_transform,
        L::WhiteSpace => di.white_space = si.white_space,
        L::LetterSpacing => di.letter_spacing = si.letter_spacing,
        L::WordSpacing => di.word_spacing = si.word_spacing,
        L::ListStyleType => di.list_style_type = si.list_style_type,
        L::ListStylePosition => di.list_style_position = si.list_style_position,
        L::Visibility => di.visibility = si.visibility,
        L::Display => dr.display = sr.display,
        L::Position => dr.position = sr.position,
        L::Float => dr.float = sr.float,
        L::Clear => dr.clear = sr.clear,
        L::BoxSizing => dr.box_sizing = sr.box_sizing,
        L::Width => dr.width = sr.width,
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
        L::Content => dr.content = sr.content.clone(),
    }
}
