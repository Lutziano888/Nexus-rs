//! Computed styles: the per-element result of the cascade, split into an inherited and
//! a non-inherited ("reset") part so identical parts can be shared.

use std::collections::HashMap;
use std::fmt::Write;
use std::sync::Arc;

use crate::hash::FastMap;
use crate::properties::{
    BorderCollapse, BorderStyle, BoxSizing, Clear, CounterStyle, Display, Float, FontFamily, FontStyle, GenericFamily, ListStylePosition,
    FontVariantCaps, Hyphens, LigatureVariant, ListStyleType, NumericVariant, ObjectFit, Overflow, OverflowWrap, Position, TextAlign,
    TextDecorationStyle, TextWrap, TextTransform, Visibility,
    WhiteSpace, WordBreak, ZIndex, TableLayout, TextOverflow, GridAutoFlow, GridLine, RepeatCount, FlexDirection, FlexWrap, JustifyContent, AlignItems, AlignSelf, AlignContent,
    Cursor, PointerEvents, UserSelect, Appearance, ColorScheme,
};
use crate::values::{Color, Rgba, F32, LP};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DecoThicknessC {
    Auto,
    FromFont,
    Lp(LP),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UnderlineOffsetC {
    Auto,
    Lp(LP),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeC {
    Auto,
    Lp(LP),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MaxSizeC {
    None,
    Lp(LP),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineHeightC {
    Normal,
    Number(F32),
    Px(F32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VerticalAlignC {
    Baseline,
    Sub,
    Super,
    Top,
    TextTop,
    Middle,
    Bottom,
    TextBottom,
    Lp(LP),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ContentC {
    Normal,
    None,
    Items(Arc<[ContentPart]>),
}

/// One part of the `content` of a pseudo-element.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ContentPart {
    Text(Arc<str>),
    /// A picture, by its address.
    Image(Arc<str>),
    /// `counter(name)`, or `counters(name, between)`, with what it says at this place (see `counters.rs`).
    Counter { name: Arc<str>, between: Option<Arc<str>>, style: CounterStyle, text: Arc<str> },
}

impl ContentPart {
    /// What it writes; `None` for a picture.
    pub fn text(&self) -> Option<&Arc<str>> {
        match self {
            ContentPart::Text(text) | ContentPart::Counter { text, .. } => Some(text),
            ContentPart::Image(_) => None,
        }
    }
}

/// Inherited properties.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct InheritedStyle {
    pub color: Rgba,
    pub font_family: Arc<[FontFamily]>,
    pub font_size: F32,
    /// Set when the font size came from a keyword (0–7); needed for the monospace rule.
    pub font_size_keyword: Option<u8>,
    pub font_weight: u16,
    pub font_style: FontStyle,
    pub line_height: LineHeightC,
    pub text_align: TextAlign,
    pub text_indent: LP,
    pub border_collapse: BorderCollapse,
    /// `border-spacing` (horizontal, vertical) in px, 0 or more.
    pub border_spacing: [F32; 2],
    pub text_transform: TextTransform,
    pub white_space: WhiteSpace,
    /// `tab-size` in space widths, 0 or more.
    pub tab_size: F32,
    pub word_break: WordBreak,
    pub overflow_wrap: OverflowWrap,
    pub text_wrap: TextWrap,
    /// `hyphens`: `manual` is the default; `auto` works like `manual` (no dictionary).
    pub hyphens: Hyphens,
    pub font_variant_caps: FontVariantCaps,
    pub font_variant_ligatures: LigatureVariant,
    pub font_variant_numeric: NumericVariant,
    /// `font-feature-settings`: OpenType tags with their values (0 off, 1 on).
    pub font_feature_settings: Arc<[(Arc<str>, u32)]>,
    /// Quote pairs for `open-quote` and `close-quote`; `none` is an empty list.
    pub quotes: Arc<[(Arc<str>, Arc<str>)]>,
    pub letter_spacing: F32,
    /// `text-shadow` layers (the `inset` and `spread` of a [`ShadowC`] are not used), first on top.
    pub text_shadow: Arc<[ShadowC]>,
    pub word_spacing: F32,
    pub list_style_type: ListStyleType,
    pub list_style_position: ListStylePosition,
    pub visibility: Visibility,
    /// `cursor` of the mouse over the element.
    pub cursor: Cursor,
    /// `pointer-events`: `none` makes the element and what is in it ignore the mouse.
    pub pointer_events: PointerEvents,
    pub user_select: UserSelect,
    /// `accent-color`; `None` is `auto` (the browser's color).
    pub accent_color: Option<Rgba>,
    /// `caret-color`; `None` is `auto` (the text color).
    pub caret_color: Option<Rgba>,
    /// `fill` of SVG shapes; `None` when nothing sets it (their own attributes decide, black without one).
    pub fill: Option<crate::SvgFill>,
    /// `color-scheme`: which schemes the element supports.
    pub color_scheme: ColorScheme,
}

/// One `background-size` value; `None` sides are `auto`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BgSizeC {
    Cover,
    Contain,
    Explicit(Option<LP>, Option<LP>),
}

/// Value of layer `i` of a background list: layers pair up cyclically (`list[i % len]`),
/// an empty list gives `initial`.
pub fn bg_layer<T: Copy>(list: &[T], i: usize, initial: T) -> T {
    if list.is_empty() { initial } else { list[i % list.len()] }
}

/// A shared empty list, so that `ResetStyle::initial()` allocates nothing.
fn empty_list<T: Send + Sync + 'static>() -> Arc<[T]> {
    use std::any::{Any, TypeId};
    use std::sync::{Mutex, OnceLock};
    static LISTS: OnceLock<Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>> = OnceLock::new();
    let mut map = LISTS.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    let any = map.entry(TypeId::of::<T>()).or_insert_with(|| Arc::new(Arc::<[T]>::from(Vec::new())));
    // The entry for `TypeId::of::<T>()` is always an `Arc<[T]>`.
    any.downcast_ref::<Arc<[T]>>().cloned().unwrap_or_else(|| Vec::new().into())
}

/// A grid track bound, computed.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TrackBoundC {
    Auto,
    MinContent,
    MaxContent,
    Lp(LP),
    Fr(F32),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TrackSizeC {
    pub min: TrackBoundC,
    pub max: TrackBoundC,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum TrackEntryC {
    Track(TrackSizeC),
    Repeat(RepeatCount, Vec<TrackSizeC>),
}

/// Non-inherited properties. Box arrays are top, right, bottom, left
/// (radii: top-left, top-right, bottom-right, bottom-left).
/// A computed `box-shadow` layer (px).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShadowC {
    pub inset: bool,
    pub x: F32,
    pub y: F32,
    pub blur: F32,
    pub spread: F32,
    pub color: Rgba,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ResetStyle {
    pub display: Display,
    pub position: Position,
    pub float: Float,
    pub clear: Clear,
    pub box_sizing: BoxSizing,
    pub table_layout: TableLayout,
    pub text_overflow: TextOverflow,
    pub grid_template_columns: Arc<[TrackEntryC]>,
    pub grid_template_rows: Arc<[TrackEntryC]>,
    pub grid_auto_columns: Arc<[TrackSizeC]>,
    pub grid_auto_rows: Arc<[TrackSizeC]>,
    pub grid_template_areas: Arc<Vec<Vec<Option<Arc<str>>>>>,
    pub grid_area_name: Option<Arc<str>>,
    pub grid_auto_flow: GridAutoFlow,
    pub grid_column_start: GridLine,
    pub grid_column_end: GridLine,
    pub grid_row_start: GridLine,
    pub grid_row_end: GridLine,
    pub justify_items: AlignItems,
    pub justify_self: AlignSelf,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
    pub align_self: AlignSelf,
    pub align_content: AlignContent,
    pub flex_grow: F32,
    pub flex_shrink: F32,
    pub flex_basis: SizeC,
    /// `flex-basis` is a percentage: 0% is not 0px where there is nothing to take it of.
    pub flex_basis_pct: bool,
    pub order: i32,
    pub row_gap: LP,
    pub column_gap: LP,
    /// `column-count`: 0 = `auto`.
    pub column_count: u16,
    /// `column-width`; `None` = `auto`.
    pub column_width: Option<LP>,
    pub width: SizeC,
    /// `width: min-content | max-content | fit-content` as 1 | 2 | 3 (`width` itself is `auto` then); 0 otherwise.
    pub width_intrinsic: u8,
    pub height: SizeC,
    pub min_width: SizeC,
    pub min_height: SizeC,
    pub max_width: MaxSizeC,
    pub max_height: MaxSizeC,
    pub margin: [SizeC; 4],
    pub padding: [LP; 4],
    pub border_width: [F32; 4],
    pub border_style: [BorderStyle; 4],
    /// Kept as specified (`currentcolor` stays a keyword); see [`ComputedStyle::border_color`].
    pub border_color: [Color; 4],
    /// Horizontal and vertical radius of each corner: top left, top right, bottom right, bottom left.
    pub border_radius: [[LP; 2]; 4],
    pub background_color: Rgba,
    /// `appearance`: `none` turns off the browser's own look of a form control.
    pub appearance: Appearance,
    /// Background layer lists; an empty list is the initial value (see [`bg_layer`]).
    /// The image URL is kept as written; layers without an image (`none`, gradients) are `None`.
    pub background_image: Arc<[Option<Arc<str>>]>,
    /// Gradient layers, parallel to `background_image` (whose entry is `None` for them).
    pub background_gradient: Arc<[Option<Arc<crate::Gradient>>]>,
    pub background_position: Arc<[[LP; 2]]>,
    pub background_size: Arc<[BgSizeC]>,
    /// (x, y) repeats.
    pub background_repeat: Arc<[[bool; 2]]>,
    /// `mask-image` and its layer lists, like the background ones: the alpha of the image masks the box's
    /// background color.
    pub mask_image: Arc<[Option<Arc<str>>]>,
    /// `box-shadow` layers, first on top.
    pub box_shadow: Arc<[ShadowC]>,
    /// `outline-style`, `outline-width`, `outline-color` (kept as specified) and `outline-offset`: a ring drawn
    /// outside the border box, over the page, without taking space.
    pub outline_style: BorderStyle,
    pub outline_width: F32,
    pub outline_color: Color,
    pub outline_offset: F32,
    /// `aspect-ratio`, width divided by height; `None` for `auto`.
    pub aspect_ratio: Option<F32>,
    pub mask_position: Arc<[[LP; 2]]>,
    pub mask_size: Arc<[BgSizeC]>,
    pub mask_repeat: Arc<[[bool; 2]]>,
    /// Initial `fill`.
    pub object_fit: ObjectFit,
    /// Initial `50% 50%`.
    pub object_position: [LP; 2],
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub inset: [SizeC; 4],
    pub z_index: ZIndex,
    pub opacity: F32,
    pub vertical_align: VerticalAlignC,
    pub text_decoration_line: u8,
    pub text_decoration_color: Color,
    pub text_decoration_style: TextDecorationStyle,
    pub text_decoration_thickness: DecoThicknessC,
    pub text_underline_offset: UnderlineOffsetC,
    /// `line-clamp`: 0 = none, else the number of lines the block shows.
    pub line_clamp: u16,
    /// `counter-reset`, `counter-increment`, `counter-set`: counter names with their values.
    pub counter_reset: Arc<[(Arc<str>, i64)]>,
    pub counter_increment: Arc<[(Arc<str>, i64)]>,
    pub counter_set: Arc<[(Arc<str>, i64)]>,
    pub content: ContentC,
    /// `transform: translate…` as (x, y); other transforms are not applied.
    pub translate: [LP; 2],
    /// A `transform` with more than translations, to apply when painting (see [`transform_matrix`]); empty else.
    pub transform: Arc<[TransformOpC]>,
    /// `transform-origin` as (x, y) in the border box.
    pub transform_origin: [LP; 2],
    /// `filter` and `backdrop-filter`, applied when painting; empty for `none`.
    pub filter: Arc<[FilterOpC]>,
    pub backdrop_filter: Arc<[FilterOpC]>,
    pub mix_blend_mode: crate::properties::BlendMode,
    pub clip_path: Option<Arc<ClipShapeC>>,
    /// `clip`; see [`ResetStyle::clip_shape`].
    pub clip: Option<Arc<ClipShapeC>>,
    /// `transform` is not `none` (even if it has no visible effect here): a containing block for
    /// absolute and fixed descendants.
    pub transformed: bool,
    /// `transition-property`: names, `all` among them; empty for `none`.
    pub transition_property: Arc<[Arc<str>]>,
    /// `transition-duration` and `transition-delay` in seconds, `transition-timing-function`: each a list that
    /// repeats to the length of the property list.
    pub transition_duration: Arc<[F32]>,
    pub transition_delay: Arc<[F32]>,
    pub transition_timing: Arc<[Timing]>,
    /// The `animation-*` lists; each repeats to the length of `animation_name` (see [`ResetStyle::animations`]).
    pub animation_name: Arc<[Arc<str>]>,
    pub animation_duration: Arc<[F32]>,
    pub animation_timing: Arc<[Timing]>,
    pub animation_delay: Arc<[F32]>,
    pub animation_iterations: Arc<[F32]>,
    pub animation_direction: Arc<[u8]>,
    pub animation_fill: Arc<[u8]>,
}

/// One entry of the `animation` lists of a style.
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationC {
    pub name: Arc<str>,
    /// Seconds.
    pub duration: f32,
    pub delay: f32,
    pub timing: Timing,
    /// Infinity for `infinite`.
    pub iterations: f32,
    /// `alternate` or `alternate-reverse`: every other iteration runs backwards.
    pub alternate: bool,
    /// `reverse` or `alternate-reverse`: the first iteration runs backwards.
    pub reverse: bool,
    pub fill_forwards: bool,
    pub fill_backwards: bool,
}

/// A timing function: the cubic Bézier through (0, 0), (x1, y1), (x2, y2), (1, 1), or a staircase of `n` steps
/// that jumps at the start of each step (`true`) or at its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Timing {
    Bezier([F32; 4]),
    Steps(u32, bool),
}

impl Timing {
    pub const EASE: Timing = Timing::Bezier([F32(0.25), F32(0.1), F32(0.25), F32(1.0)]);

    /// The progress for the elapsed fraction `x` of the duration: 0 at 0, 1 at 1, outside that clamped.
    pub fn at(&self, x: f32) -> f32 {
        let x = if x.is_nan() { 0.0 } else { x.clamp(0.0, 1.0) };
        match *self {
            Timing::Steps(n, start) => {
                let n = n.max(1) as f32;
                let k = (x * n).floor() + if start { 1.0 } else { 0.0 };
                if x >= 1.0 { 1.0 } else { (k / n).clamp(0.0, 1.0) }
            }
            Timing::Bezier(_) if x <= 0.0 => 0.0,
            Timing::Bezier(_) if x >= 1.0 => 1.0,
            Timing::Bezier([x1, y1, x2, y2]) => {
                let (x1, y1, x2, y2) = (x1.0 as f64, y1.0 as f64, x2.0 as f64, y2.0 as f64);
                let bez = |a: f64, b: f64, t: f64| 3.0 * a * (1.0 - t) * (1.0 - t) * t + 3.0 * b * (1.0 - t) * t * t + t * t * t;
                // Solve bezier_x(t) = x by bisection: x1 and x2 are in 0 ..= 1, so it grows with t.
                let (mut lo, mut hi) = (0.0f64, 1.0f64);
                for _ in 0..40 {
                    let mid = (lo + hi) / 2.0;
                    if bez(x1, x2, mid) < x as f64 { lo = mid } else { hi = mid }
                }
                bez(y1, y2, (lo + hi) / 2.0) as f32
            }
        }
    }
}

impl ResetStyle {
    /// The animations of this style, one per name (an empty name animates nothing and is left out).
    pub fn animations(&self) -> Vec<AnimationC> {
        let n = self.animation_name.len();
        let at = |len: usize, i: usize| i % len.max(1);
        (0..n)
            .filter(|&i| !self.animation_name[i].is_empty())
            .map(|i| {
                let dir = self.animation_direction.get(at(self.animation_direction.len(), i)).copied().unwrap_or(0);
                let fill = self.animation_fill.get(at(self.animation_fill.len(), i)).copied().unwrap_or(0);
                AnimationC {
                    name: self.animation_name[i].clone(),
                    duration: self.animation_duration.get(at(self.animation_duration.len(), i)).map_or(0.0, |v| v.0),
                    delay: self.animation_delay.get(at(self.animation_delay.len(), i)).map_or(0.0, |v| v.0),
                    timing: self.animation_timing.get(at(self.animation_timing.len(), i)).copied().unwrap_or(Timing::EASE),
                    iterations: self.animation_iterations.get(at(self.animation_iterations.len(), i)).map_or(1.0, |v| v.0),
                    alternate: dir >= 2,
                    reverse: dir == 1 || dir == 3,
                    fill_forwards: fill & 1 != 0,
                    fill_backwards: fill & 2 != 0,
                }
            })
            .collect()
    }

    /// How `prop` (a lowercase property name) transitions: duration and delay in seconds and the timing function;
    /// `None` if it does not (not listed, or over at once: duration and delay together are not positive).
    pub fn transition_for(&self, prop: &str) -> Option<(f32, f32, Timing)> {
        let n = self.transition_property.len();
        let i = (0..n).rev().find(|&i| matches!(&*self.transition_property[i], "all") || &*self.transition_property[i] == prop)?;
        let at = |len: usize| i % len.max(1);
        let dur = self.transition_duration.get(at(self.transition_duration.len())).map_or(0.0, |v| v.0);
        let delay = self.transition_delay.get(at(self.transition_delay.len())).map_or(0.0, |v| v.0);
        let timing = self.transition_timing.get(at(self.transition_timing.len())).copied().unwrap_or(Timing::EASE);
        (dur.max(0.0) + delay > 0.0).then_some((dur.max(0.0), delay, timing))
    }

    /// Whether any property can transition: most styles have no `transition` at all.
    pub fn transitions(&self) -> bool {
        self.transition_duration.iter().chain(&*self.transition_delay).any(|v| v.0 > 0.0)
    }

    /// Whether `transition-property` names `prop`: a transition of a property it no longer names is cancelled.
    pub fn names_transition(&self, prop: &str) -> bool {
        self.transition_property.iter().any(|p| matches!(&**p, "all") || &**p == prop)
    }
}

/// OpenType features of an inherited style, as (tag, value) pairs; at most 8 pairs.
pub fn font_features(s: &InheritedStyle) -> ([u32; 16], u8) {
    let mut features = [0u32; 16];
    let mut n = 0u8;
    let tag = |b: &[u8; 4]| u32::from_be_bytes(*b);
    match s.font_variant_caps {
        FontVariantCaps::Normal => {}
        FontVariantCaps::SmallCaps => set_feature(&mut features, &mut n, tag(b"smcp"), 1),
        FontVariantCaps::AllSmallCaps => {
            set_feature(&mut features, &mut n, tag(b"smcp"), 1);
            set_feature(&mut features, &mut n, tag(b"c2sc"), 1);
        }
        FontVariantCaps::PetiteCaps => set_feature(&mut features, &mut n, tag(b"pcap"), 1),
        FontVariantCaps::AllPetiteCaps => {
            set_feature(&mut features, &mut n, tag(b"pcap"), 1);
            set_feature(&mut features, &mut n, tag(b"c2pc"), 1);
        }
        FontVariantCaps::Unicase => set_feature(&mut features, &mut n, tag(b"unic"), 1),
        FontVariantCaps::TitlingCaps => set_feature(&mut features, &mut n, tag(b"titl"), 1),
    }
    let l = &s.font_variant_ligatures;
    let on = |v: i8| if v > 0 { Some(1) } else if v < 0 { Some(0) } else { None };
    if let Some(v) = on(l.common) {
        set_feature(&mut features, &mut n, tag(b"liga"), v);
        set_feature(&mut features, &mut n, tag(b"clig"), v);
    }
    if let Some(v) = on(l.discretionary) {
        set_feature(&mut features, &mut n, tag(b"dlig"), v);
    }
    if let Some(v) = on(l.historical) {
        set_feature(&mut features, &mut n, tag(b"hlig"), v);
    }
    if let Some(v) = on(l.contextual) {
        set_feature(&mut features, &mut n, tag(b"calt"), v);
    }
    let nu = &s.font_variant_numeric;
    if nu.lining > 0 {
        set_feature(&mut features, &mut n, tag(b"lnum"), 1);
    } else if nu.lining < 0 {
        set_feature(&mut features, &mut n, tag(b"onum"), 1);
    }
    if nu.proportional > 0 {
        set_feature(&mut features, &mut n, tag(b"pnum"), 1);
    } else if nu.proportional < 0 {
        set_feature(&mut features, &mut n, tag(b"tnum"), 1);
    }
    if nu.fractions > 0 {
        set_feature(&mut features, &mut n, tag(b"frac"), 1);
    } else if nu.fractions < 0 {
        set_feature(&mut features, &mut n, tag(b"afrc"), 1);
    }
    if nu.ordinal {
        set_feature(&mut features, &mut n, tag(b"ordn"), 1);
    }
    if nu.slashed_zero {
        set_feature(&mut features, &mut n, tag(b"zero"), 1);
    }
    // `font-feature-settings` overrides the variant properties.
    for (name, value) in s.font_feature_settings.iter() {
        if let Ok(bytes) = <[u8; 4]>::try_from(name.as_bytes()) {
            set_feature(&mut features, &mut n, u32::from_be_bytes(bytes), *value);
        }
    }
    (features, n)
}

/// Adds (tag, value) to the pairs; an earlier pair with the same tag is replaced.
fn set_feature(features: &mut [u32; 16], n: &mut u8, tag: u32, value: u32) {
    let mut i = 0;
    while i < *n as usize {
        if features[2 * i] == tag {
            features[2 * i] = features[2 * (*n as usize - 1)];
            features[2 * i + 1] = features[2 * (*n as usize - 1) + 1];
            *n -= 1;
        } else {
            i += 1;
        }
    }
    if (*n as usize) < 8 {
        features[2 * *n as usize] = tag;
        features[2 * *n as usize + 1] = value;
        *n += 1;
    }
}

/// Font sizes for the keywords xx-small … xxx-large.
pub(crate) const FONT_SIZE_TABLE: [f32; 8] = [9.0, 10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
pub(crate) const MEDIUM: u8 = 3;

impl InheritedStyle {
    pub fn initial() -> Self {
        InheritedStyle {
            color: Rgba::BLACK,
            font_family: vec![FontFamily::Generic(GenericFamily::Serif)].into(),
            font_size: F32(16.0),
            font_size_keyword: Some(MEDIUM),
            font_weight: 400,
            font_style: FontStyle::Normal,
            line_height: LineHeightC::Normal,
            text_align: TextAlign::Start,
            text_indent: LP::ZERO,
            border_collapse: BorderCollapse::Separate,
            border_spacing: [F32(0.0); 2],
            text_transform: TextTransform::None,
            white_space: WhiteSpace::Normal,
            tab_size: F32(8.0),
            word_break: WordBreak::Normal,
            overflow_wrap: OverflowWrap::Normal,
            text_wrap: TextWrap::Wrap,
            hyphens: Hyphens::Manual,
            font_variant_caps: FontVariantCaps::Normal,
            font_variant_ligatures: LigatureVariant::default(),
            font_variant_numeric: NumericVariant::default(),
            font_feature_settings: empty_list(),
            quotes: vec![(Arc::<str>::from("\u{201c}"), Arc::<str>::from("\u{201d}"))].into(),
            letter_spacing: F32(0.0),
            text_shadow: empty_list(),
            word_spacing: F32(0.0),
            list_style_type: ListStyleType::Disc,
            list_style_position: ListStylePosition::Outside,
            visibility: Visibility::Visible,
            cursor: Cursor::Auto,
            pointer_events: PointerEvents::Auto,
            user_select: UserSelect::Auto,
            accent_color: None,
            caret_color: None,
            fill: None,
            color_scheme: ColorScheme { light: true, dark: false },
        }
    }

    /// True if the family list is exactly the generic `monospace`.
    pub fn is_monospace_only(&self) -> bool {
        matches!(&*self.font_family, [FontFamily::Generic(GenericFamily::Monospace)])
    }
}

impl ResetStyle {
    pub fn initial() -> Self {
        let zero = SizeC::Lp(LP::ZERO);
        ResetStyle {
            display: Display::Inline,
            position: Position::Static,
            float: Float::None,
            clear: Clear::None,
            box_sizing: BoxSizing::ContentBox,
            table_layout: TableLayout::Auto,
            text_overflow: TextOverflow::Clip,
            grid_template_columns: Arc::from(Vec::new()),
            grid_template_rows: Arc::from(Vec::new()),
            grid_auto_columns: Arc::from(vec![TrackSizeC { min: TrackBoundC::Auto, max: TrackBoundC::Auto }]),
            grid_auto_rows: Arc::from(vec![TrackSizeC { min: TrackBoundC::Auto, max: TrackBoundC::Auto }]),
            grid_template_areas: Arc::new(Vec::new()),
            grid_area_name: None,
            grid_auto_flow: GridAutoFlow::Row,
            grid_column_start: GridLine::Auto,
            grid_column_end: GridLine::Auto,
            grid_row_start: GridLine::Auto,
            grid_row_end: GridLine::Auto,
            justify_items: AlignItems::Stretch,
            justify_self: AlignSelf::Auto,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Nowrap,
            justify_content: JustifyContent::FlexStart,
            align_items: AlignItems::Stretch,
            align_self: AlignSelf::Auto,
            align_content: AlignContent::Stretch,
            flex_grow: F32(0.0),
            flex_shrink: F32(1.0),
            flex_basis: SizeC::Auto,
            flex_basis_pct: false,
            order: 0,
            row_gap: LP::ZERO,
            column_gap: LP::ZERO,
            column_count: 0,
            column_width: None,
            width: SizeC::Auto,
            width_intrinsic: 0,
            height: SizeC::Auto,
            min_width: SizeC::Auto,
            min_height: SizeC::Auto,
            max_width: MaxSizeC::None,
            max_height: MaxSizeC::None,
            margin: [zero; 4],
            padding: [LP::ZERO; 4],
            border_width: [F32(3.0); 4],
            border_style: [BorderStyle::None; 4],
            border_color: [Color::CurrentColor; 4],
            border_radius: [[LP::ZERO; 2]; 4],
            background_color: Rgba::TRANSPARENT,
            line_clamp: 0,
            text_decoration_color: Color::CurrentColor,
            text_decoration_style: TextDecorationStyle::Solid,
            text_decoration_thickness: DecoThicknessC::Auto,
            text_underline_offset: UnderlineOffsetC::Auto,
            appearance: Appearance::Auto,
            background_image: empty_list(),
            background_gradient: empty_list(),
            background_position: empty_list(),
            background_size: empty_list(),
            background_repeat: empty_list(),
            mask_image: empty_list(),
            box_shadow: empty_list(),
            outline_style: BorderStyle::None,
            outline_width: F32(3.0),
            outline_color: Color::CurrentColor,
            outline_offset: F32(0.0),
            aspect_ratio: None,
            mask_position: empty_list(),
            mask_size: empty_list(),
            mask_repeat: empty_list(),
            object_fit: ObjectFit::Fill,
            object_position: [LP { px: F32(0.0), pct: F32(50.0) }; 2],
            overflow_x: Overflow::Visible,
            overflow_y: Overflow::Visible,
            inset: [SizeC::Auto; 4],
            z_index: ZIndex::Auto,
            opacity: F32(1.0),
            vertical_align: VerticalAlignC::Baseline,
            text_decoration_line: 0,
            counter_reset: empty_list(),
            counter_increment: empty_list(),
            counter_set: empty_list(),
            content: ContentC::Normal,
            translate: [LP::ZERO; 2],
            transform: empty_list(),
            transform_origin: [LP { px: F32(0.0), pct: F32(50.0) }; 2],
            filter: empty_list(),
            backdrop_filter: empty_list(),
            mix_blend_mode: crate::properties::BlendMode::Normal,
            clip_path: None,
            clip: None,
            transformed: false,
            transition_property: empty_list(),
            transition_duration: Arc::from([F32(0.0)]),
            transition_delay: Arc::from([F32(0.0)]),
            transition_timing: Arc::from([Timing::EASE]),
            animation_name: empty_list(),
            animation_duration: Arc::from([F32(0.0)]),
            animation_timing: Arc::from([Timing::EASE]),
            animation_delay: Arc::from([F32(0.0)]),
            animation_iterations: Arc::from([F32(1.0)]),
            animation_direction: Arc::from([0u8]),
            animation_fill: Arc::from([0u8]),
        }
    }
}

/// Resolved custom properties (`--name` → value text), inherited. A map derived from a
/// shared base stores only its own changes, so the many slightly different maps of a page
/// (an inline `--x` on many elements, say) do not each copy every inherited property.
#[derive(Debug, Default)]
pub struct CustomProps {
    /// Shared properties; a base has no base itself, so a lookup takes at most two steps.
    base: Option<Arc<CustomProps>>,
    /// Changes on top of `base`; `None` unsets a property.
    own: FastMap<Arc<str>, Option<Arc<str>>>,
}

impl CustomProps {
    /// Value of the custom property `name`.
    pub fn get(&self, name: &str) -> Option<&Arc<str>> {
        match self.own.get(name) {
            Some(v) => v.as_ref(),
            None => self.base.as_deref()?.own.get(name)?.as_ref(),
        }
    }

    /// Whether both have the same properties with the same values (the order of a map says nothing).
    pub fn same_as(&self, other: &CustomProps) -> bool {
        // On the same base only what is on top can differ.
        let same_base = match (&self.base, &other.base) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        if same_base {
            return self.own == other.own;
        }
        let mut n = 0;
        for (k, v) in self.iter() {
            if other.get(k) != Some(v) {
                return false;
            }
            n += 1;
        }
        n == other.iter().count()
    }

    /// Every property that has a value, in no particular order.
    pub fn iter(&self) -> impl Iterator<Item = (&Arc<str>, &Arc<str>)> + '_ {
        let base = self.base.iter().flat_map(|b| b.own.iter()).filter(|(k, _)| !self.own.contains_key(&***k));
        self.own.iter().chain(base).filter_map(|(k, v)| Some((k, v.as_ref()?)))
    }

    /// Every property value, in no particular order.
    pub fn values(&self) -> impl Iterator<Item = &Arc<str>> + '_ {
        self.iter().map(|(_, v)| v)
    }

    pub fn is_empty(&self) -> bool {
        self.iter().next().is_none()
    }

    /// Entries stored by this map itself, not counting its base.
    pub fn stored(&self) -> usize {
        self.own.len()
    }

    /// The shared map this one is derived from.
    pub fn base(&self) -> Option<&Arc<CustomProps>> {
        self.base.as_ref()
    }

    /// `parent` with `changes` applied (`None` unsets).
    pub(crate) fn derive(parent: Option<&Arc<CustomProps>>, changes: Vec<(Arc<str>, Option<Arc<str>>)>) -> CustomProps {
        match parent {
            None => CustomProps { base: None, own: changes.into_iter().filter(|(_, v)| v.is_some()).collect() },
            Some(p) if p.base.is_none() => CustomProps { base: Some(p.clone()), own: changes.into_iter().collect() },
            Some(p) => {
                let mut own = p.own.clone();
                own.extend(changes);
                CustomProps { base: p.base.clone(), own }
            }
        }
    }

    /// The same properties, stored without a base.
    pub(crate) fn flatten(&self) -> CustomProps {
        CustomProps { base: None, own: self.iter().map(|(k, v)| (k.clone(), Some(v.clone()))).collect() }
    }
}

#[derive(Clone, Debug)]
pub struct ComputedStyle {
    pub inherited: Arc<InheritedStyle>,
    pub reset: Arc<ResetStyle>,
    pub custom: Option<Arc<CustomProps>>,
}

impl PartialEq for ComputedStyle {
    fn eq(&self, other: &Self) -> bool {
        (Arc::ptr_eq(&self.inherited, &other.inherited) || self.inherited == other.inherited)
            && (Arc::ptr_eq(&self.reset, &other.reset) || self.reset == other.reset)
            && match (&self.custom, &other.custom) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b) || a.same_as(b),
                _ => false,
            }
    }
}

/// Like Chrome: six significant digits, large and tiny values with an exponent (`%g` of C).
fn fmt_num(v: f32) -> String {
    if v == 0.0 || !v.is_finite() {
        return format!("{v}");
    }
    let sci = format!("{v:.5e}");
    let (mantissa, exp) = sci.split_once('e').unwrap_or((&sci, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let trim = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s.to_owned() };
    if (-4..6).contains(&exp) {
        trim(&format!("{v:.*}", (5 - exp) as usize))
    } else {
        format!("{}e{}{:02}", trim(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

/// An alpha value with as few digits as give the same byte again.
fn fmt_alpha(a: u8) -> String {
    let v = f32::from(a) / 255.0;
    let short = [100.0, 1000.0].map(|k: f32| (v * k).round() / k);
    fmt_num(if (short[0] * 255.0).round() as u8 == a { short[0] } else { short[1] })
}

fn fmt_max(s: MaxSizeC) -> String {
    match s {
        MaxSizeC::None => "none".into(),
        MaxSizeC::Lp(lp) => fmt_lp(lp),
    }
}

fn fmt_lp(lp: LP) -> String {
    if lp.pct.0 == 0.0 {
        format!("{}px", fmt_num(lp.px.0))
    } else if lp.px.0 == 0.0 {
        format!("{}%", fmt_num(lp.pct.0))
    } else {
        format!("calc({}px+{}%)", fmt_num(lp.px.0), fmt_num(lp.pct.0))
    }
}

/// One value for a round corner, two for an elliptical one.
fn fmt_corner([h, v]: [LP; 2]) -> String {
    if h == v { fmt_lp(h) } else { format!("{} {}", fmt_lp(h), fmt_lp(v)) }
}

fn fmt_size(s: SizeC) -> String {
    match s {
        SizeC::Auto => "auto".into(),
        SizeC::Lp(lp) => fmt_lp(lp),
    }
}

fn fmt_color(c: Rgba) -> String {
    format!("#{:02x}{:02x}{:02x}{:02x}", c.r, c.g, c.b, c.a)
}

impl ComputedStyle {
    pub fn initial() -> Self {
        ComputedStyle { inherited: Arc::new(InheritedStyle::initial()), reset: Arc::new(ResetStyle::initial()), custom: None }
    }

    /// Used border color of `side` (0 = top, 1 = right, 2 = bottom, 3 = left).
    pub fn border_color(&self, side: usize) -> Rgba {
        self.reset.border_color[side].resolve(self.inherited.color)
    }

    /// Used `outline-color`.
    pub fn outline_color(&self) -> Rgba {
        self.reset.outline_color.resolve(self.inherited.color)
    }

    /// Computed value of the CSS property `name` as script-visible text; `None` for properties not covered.
    pub fn property(&self, name: &str) -> Option<String> {
        let r = &self.reset;
        let i = &self.inherited;
        let rgb = |c: Rgba| {
            if c.a == 255 { format!("rgb({}, {}, {})", c.r, c.g, c.b) } else { format!("rgba({}, {}, {}, {})", c.r, c.g, c.b, fmt_alpha(c.a)) }
        };
        let px = |v: F32| format!("{}px", fmt_num(v.0));
        let gap = |v: LP| if v == LP::ZERO { "normal".to_string() } else { fmt_lp(v) };
        let shadows = |list: &[ShadowC], of_box: bool| {
            let one = |s: &ShadowC| {
                let spread = if of_box { format!(" {}", px(s.spread)) } else { String::new() };
                format!("{} {} {} {}{spread}{}", rgb(s.color), px(s.x), px(s.y), px(s.blur), if s.inset { " inset" } else { "" })
            };
            if list.is_empty() { "none".to_string() } else { list.iter().map(one).collect::<Vec<_>>().join(", ") }
        };
        let seconds = |list: &[F32]| if list.is_empty() { "0s".to_string() } else { list.iter().map(|s| format!("{}s", fmt_num(s.0))).collect::<Vec<_>>().join(", ") };
        let timings = |list: &[Timing]| {
            let one = |t: &Timing| match t {
                t if *t == Timing::EASE => "ease".to_string(),
                Timing::Bezier([a, b, c, d]) if [a.0, b.0, c.0, d.0] == [0.0, 0.0, 1.0, 1.0] => "linear".into(),
                Timing::Bezier(p) => format!("cubic-bezier({})", p.iter().map(|v| fmt_num(v.0)).collect::<Vec<_>>().join(", ")),
                Timing::Steps(n, start) => format!("steps({n}{})", if *start { ", start" } else { "" }),
            };
            if list.is_empty() { "ease".to_string() } else { list.iter().map(one).collect::<Vec<_>>().join(", ") }
        };
        Some(match name {
            "display" => r.display.as_str().into(),
            "position" => r.position.as_str().into(),
            "float" => r.float.as_str().into(),
            "visibility" => i.visibility.as_str().into(),
            "overflow-x" => r.overflow_x.as_str().into(),
            "overflow-y" => r.overflow_y.as_str().into(),
            "text-align" => i.text_align.as_str().into(),
            "opacity" => fmt_num(r.opacity.0),
            "width" => fmt_size(r.width),
            "height" => fmt_size(r.height),
            "margin-top" => fmt_size(r.margin[0]),
            "margin-right" => fmt_size(r.margin[1]),
            "margin-bottom" => fmt_size(r.margin[2]),
            "margin-left" => fmt_size(r.margin[3]),
            "padding-top" => fmt_lp(r.padding[0]),
            "padding-right" => fmt_lp(r.padding[1]),
            "padding-bottom" => fmt_lp(r.padding[2]),
            "padding-left" => fmt_lp(r.padding[3]),
            "font-size" => format!("{}px", fmt_num(i.font_size.0)),
            "font-weight" => i.font_weight.to_string(),
            "color" => rgb(i.color),
            "background-color" => rgb(r.background_color),
            "content" => match &r.content {
                ContentC::Normal => "normal".into(),
                ContentC::None => "none".into(),
                ContentC::Items(items) => {
                    let text = |part: &ContentPart| match part {
                        ContentPart::Text(t) => format!("\"{t}\""),
                        ContentPart::Image(url) => format!("url(\"{url}\")"),
                        ContentPart::Counter { name, between, style, .. } => {
                            let kind = if between.is_some() { "counters" } else { "counter" };
                            let between = between.as_ref().map(|b| format!(", \"{b}\"")).unwrap_or_default();
                            let style = if *style == CounterStyle::Decimal { String::new() } else { format!(", {}", style.name()) };
                            format!("{kind}({name}{between}{style})")
                        }
                    };
                    items.iter().map(text).collect::<Vec<_>>().join(" ")
                }
            },
            "z-index" => match r.z_index {
                ZIndex::Auto => "auto".into(),
                ZIndex::Value(n) => n.to_string(),
            },
            "top" => fmt_size(r.inset[0]),
            "right" => fmt_size(r.inset[1]),
            "bottom" => fmt_size(r.inset[2]),
            "left" => fmt_size(r.inset[3]),
            "min-width" => fmt_size(r.min_width),
            "min-height" => fmt_size(r.min_height),
            "box-sizing" => if r.box_sizing == BoxSizing::BorderBox { "border-box".into() } else { "content-box".into() },
            "line-height" => match i.line_height {
                LineHeightC::Normal => "normal".into(),
                LineHeightC::Px(v) => format!("{}px", fmt_num(v.0)),
                LineHeightC::Number(v) => format!("{}px", fmt_num(v.0 * i.font_size.0)),
            },
            "font-family" => i.font_family.iter().map(|f| match f {
                crate::FontFamily::Named(n) if n.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') => n.to_string(),
                crate::FontFamily::Named(n) => format!("\"{n}\""),
                crate::FontFamily::Generic(g) => g.as_str().into(),
            }).collect::<Vec<_>>().join(", "),
            "font-style" => i.font_style.as_str().into(),
            "font-variant-caps" => i.font_variant_caps.as_str().into(),
            "text-transform" => i.text_transform.as_str().into(),
            "text-indent" => fmt_lp(i.text_indent),
            "white-space" => i.white_space.as_str().into(),
            "word-break" => i.word_break.as_str().into(),
            "overflow-wrap" | "word-wrap" => i.overflow_wrap.as_str().into(),
            "hyphens" => i.hyphens.as_str().into(),
            "tab-size" => fmt_num(i.tab_size.0),
            "letter-spacing" => if i.letter_spacing.0 == 0.0 { "normal".into() } else { px(i.letter_spacing) },
            "word-spacing" => px(i.word_spacing),
            "list-style-type" => i.list_style_type.as_str().into(),
            "list-style-position" => i.list_style_position.as_str().into(),
            "cursor" => i.cursor.as_str().into(),
            "pointer-events" => i.pointer_events.as_str().into(),
            "user-select" | "-webkit-user-select" => i.user_select.as_str().into(),
            "accent-color" => i.accent_color.map_or("auto".into(), rgb),
            "caret-color" => rgb(i.caret_color.unwrap_or(i.color)),
            "border-collapse" => i.border_collapse.as_str().into(),
            "border-spacing" => format!("{} {}", px(i.border_spacing[0]), px(i.border_spacing[1])),
            "text-shadow" => shadows(&i.text_shadow, false),
            "box-shadow" => shadows(&r.box_shadow, true),
            "clear" => r.clear.as_str().into(),
            "table-layout" => r.table_layout.as_str().into(),
            "text-overflow" => r.text_overflow.as_str().into(),
            "flex-direction" => r.flex_direction.as_str().into(),
            "flex-wrap" => r.flex_wrap.as_str().into(),
            "flex-grow" => fmt_num(r.flex_grow.0),
            "flex-shrink" => fmt_num(r.flex_shrink.0),
            "flex-basis" if r.flex_basis_pct && fmt_size(r.flex_basis) == "0px" => "0%".into(),
            "flex-basis" => fmt_size(r.flex_basis),
            "order" => r.order.to_string(),
            "justify-content" => r.justify_content.as_str().into(),
            "justify-items" => r.justify_items.as_str().into(),
            "justify-self" => r.justify_self.as_str().into(),
            "align-items" => r.align_items.as_str().into(),
            "align-self" => r.align_self.as_str().into(),
            "align-content" => r.align_content.as_str().into(),
            "row-gap" => gap(r.row_gap),
            "column-gap" => gap(r.column_gap),
            "grid-auto-flow" => r.grid_auto_flow.as_str().into(),
            "max-width" => fmt_max(r.max_width),
            "max-height" => fmt_max(r.max_height),
            "border-top-width" => px(r.border_width[0]),
            "border-right-width" => px(r.border_width[1]),
            "border-bottom-width" => px(r.border_width[2]),
            "border-left-width" => px(r.border_width[3]),
            "border-top-style" => r.border_style[0].as_str().into(),
            "border-right-style" => r.border_style[1].as_str().into(),
            "border-bottom-style" => r.border_style[2].as_str().into(),
            "border-left-style" => r.border_style[3].as_str().into(),
            "border-top-color" => rgb(self.border_color(0)),
            "border-right-color" => rgb(self.border_color(1)),
            "border-bottom-color" => rgb(self.border_color(2)),
            "border-left-color" => rgb(self.border_color(3)),
            "border-top-left-radius" => fmt_corner(r.border_radius[0]),
            "border-top-right-radius" => fmt_corner(r.border_radius[1]),
            "border-bottom-right-radius" => fmt_corner(r.border_radius[2]),
            "border-bottom-left-radius" => fmt_corner(r.border_radius[3]),
            "outline-style" => r.outline_style.as_str().into(),
            "outline-width" => px(r.outline_width),
            "outline-color" => rgb(self.outline_color()),
            "outline-offset" => px(r.outline_offset),
            "background-image" => {
                let layer = |k: usize| match (r.background_image.get(k), r.background_gradient.get(k)) {
                    (Some(Some(url)), _) => format!("url(\"{url}\")"),
                    // Its exact text is not kept; that there is one is what scripts look for.
                    (_, Some(Some(_))) => "linear-gradient()".into(),
                    _ => "none".to_string(),
                };
                (0..r.background_image.len().max(r.background_gradient.len()).max(1)).map(layer).collect::<Vec<_>>().join(", ")
            }
            "object-fit" => r.object_fit.as_str().into(),
            "object-position" => format!("{} {}", fmt_lp(r.object_position[0]), fmt_lp(r.object_position[1])),
            "appearance" | "-webkit-appearance" => r.appearance.as_str().into(),
            "mix-blend-mode" => r.mix_blend_mode.as_str().into(),
            "aspect-ratio" => r.aspect_ratio.map_or("auto".into(), |v| format!("{} / 1", fmt_num(v.0))),
            "column-count" => if r.column_count == 0 { "auto".into() } else { r.column_count.to_string() },
            "vertical-align" => match r.vertical_align {
                VerticalAlignC::Baseline => "baseline".into(),
                VerticalAlignC::Sub => "sub".into(),
                VerticalAlignC::Super => "super".into(),
                VerticalAlignC::Top => "top".into(),
                VerticalAlignC::TextTop => "text-top".into(),
                VerticalAlignC::Middle => "middle".into(),
                VerticalAlignC::Bottom => "bottom".into(),
                VerticalAlignC::TextBottom => "text-bottom".into(),
                VerticalAlignC::Lp(lp) => fmt_lp(lp),
            },
            "text-decoration-line" => {
                let on = [(1, "underline"), (2, "overline"), (4, "line-through")];
                let on: Vec<_> = on.iter().filter(|(bit, _)| r.text_decoration_line & bit != 0).map(|(_, n)| *n).collect();
                if on.is_empty() { "none".into() } else { on.join(" ") }
            }
            "text-decoration-style" => r.text_decoration_style.as_str().into(),
            "text-decoration-color" => rgb(r.text_decoration_color.resolve(i.color)),
            "transition-property" => if r.transition_property.is_empty() { "none".into() } else { r.transition_property.join(", ") },
            "transition-duration" => seconds(&r.transition_duration),
            "transition-delay" => seconds(&r.transition_delay),
            "transition-timing-function" => timings(&r.transition_timing),
            "animation-name" => {
                let names: Vec<&str> = r.animation_name.iter().map(|n| if n.is_empty() { "none" } else { n }).collect();
                if names.is_empty() { "none".into() } else { names.join(", ") }
            }
            "animation-duration" => seconds(&r.animation_duration),
            "animation-delay" => seconds(&r.animation_delay),
            "animation-timing-function" => timings(&r.animation_timing),
            "animation-iteration-count" => if r.animation_iterations.is_empty() { "1".into() } else {
                r.animation_iterations.iter().map(|n| if n.0.is_infinite() { "infinite".into() } else { fmt_num(n.0) }).collect::<Vec<_>>().join(", ")
            },
            _ if name.starts_with("--") => self.custom.as_ref()?.get(name)?.trim().to_string(),
            _ => return None,
        })
    }

    /// `transform` as scripts see it, for a border box of this size.
    pub fn transform_text(&self, w: f32, h: f32) -> String {
        let r = &self.reset;
        if !r.transformed {
            return "none".into();
        }
        let shift = |lp: LP, size: f32| lp.px.0 + lp.pct.0 / 100.0 * size;
        let mut m = transform_matrix(&r.transform, [LP::ZERO; 2], (0.0, 0.0, w, h));
        m[4] += shift(r.translate[0], w);
        m[5] += shift(r.translate[1], h);
        format!("matrix({})", m.iter().map(|v| fmt_num((v * 1e6).round() / 1e6 + 0.0)).collect::<Vec<_>>().join(", "))
    }

    /// One-line summary for `nexus-shot --styles`.
    pub fn summary(&self) -> String {
        let r = &self.reset;
        let i = &self.inherited;
        let mut s = String::new();
        let _ = write!(
            s,
            "display={} position={} float={} width={} height={} margin={} {} {} {} padding={} {} {} {} font-size={}px font-weight={} color={} background={}",
            r.display.as_str(),
            r.position.as_str(),
            r.float.as_str(),
            fmt_size(r.width),
            fmt_size(r.height),
            fmt_size(r.margin[0]),
            fmt_size(r.margin[1]),
            fmt_size(r.margin[2]),
            fmt_size(r.margin[3]),
            fmt_lp(r.padding[0]),
            fmt_lp(r.padding[1]),
            fmt_lp(r.padding[2]),
            fmt_lp(r.padding[3]),
            fmt_num(i.font_size.0),
            i.font_weight,
            fmt_color(i.color),
            fmt_color(r.background_color),
        );
        s
    }
}

/// One function of a computed `filter` list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FilterOpC {
    /// Standard deviation in px.
    Blur(F32),
    Brightness(F32),
    Contrast(F32),
    Grayscale(F32),
    /// Degrees.
    HueRotate(F32),
    Invert(F32),
    Opacity(F32),
    Saturate(F32),
    Sepia(F32),
    DropShadow { dx: F32, dy: F32, blur: F32, color: Color },
}

/// A computed `clip-path` shape; percentages refer to the border box.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClipShapeC {
    Inset { sides: [LP; 4], radius: LP },
    /// `None`: `closest-side`.
    Circle { r: Option<LP>, at: [LP; 2] },
    Ellipse { r: Option<[LP; 2]>, at: [LP; 2] },
    Polygon(Vec<[LP; 2]>),
}

/// One function of a computed `transform` list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransformOpC {
    Translate([LP; 2]),
    /// The matrix (a, b, c, d, e, f) of `matrix()`.
    Matrix([F32; 6]),
    /// A turn by this many degrees.
    Rotate(F32),
}

/// The matrix (a, b, c, d, e, f) that maps a point of the page to where `ops` put it, for the border box
/// `(x, y, width, height)` whose `transform-origin` is `origin`: x' = a·x + c·y + e, y' = b·x + d·y + f.
pub fn transform_matrix(ops: &[TransformOpC], origin: [LP; 2], bx: (f32, f32, f32, f32)) -> [f32; 6] {
    let (x, y, w, h) = bx;
    let ox = x + origin[0].px.0 + origin[0].pct.0 / 100.0 * w;
    let oy = y + origin[1].px.0 + origin[1].pct.0 / 100.0 * h;
    // m = T(origin) · op1 · op2 … · T(-origin), as a 3×3 affine matrix in column form (a b c d e f).
    let mul = |p: [f32; 6], q: [f32; 6]| {
        [
            p[0] * q[0] + p[2] * q[1],
            p[1] * q[0] + p[3] * q[1],
            p[0] * q[2] + p[2] * q[3],
            p[1] * q[2] + p[3] * q[3],
            p[0] * q[4] + p[2] * q[5] + p[4],
            p[1] * q[4] + p[3] * q[5] + p[5],
        ]
    };
    let mut m = [1.0, 0.0, 0.0, 1.0, ox, oy];
    for op in ops {
        let o = match op {
            TransformOpC::Translate([tx, ty]) => {
                [1.0, 0.0, 0.0, 1.0, tx.px.0 + tx.pct.0 / 100.0 * w, ty.px.0 + ty.pct.0 / 100.0 * h]
            }
            TransformOpC::Matrix(a) => a.map(|f| f.0),
            TransformOpC::Rotate(deg) => {
                let (s, c) = deg.0.to_radians().sin_cos();
                [c, s, -s, c, 0.0, 0.0]
            }
        };
        m = mul(m, o);
    }
    mul(m, [1.0, 0.0, 0.0, 1.0, -ox, -oy])
}

impl ResetStyle {
    /// What the box is cut to: its `clip-path`, or the `clip` of an absolutely positioned one.
    pub fn clip_shape(&self) -> Option<&ClipShapeC> {
        let positioned = matches!(self.position, Position::Absolute | Position::Fixed);
        self.clip_path.as_deref().or(self.clip.as_deref().filter(|_| positioned))
    }
}
