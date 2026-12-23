//! CSS properties: longhand ids, specified value types, value parsers and shorthands.

use std::sync::Arc;

use cssparser::{Delimiter, Parser, Token};
use nexus_dom::LocalName;

use crate::computed::Timing;
use crate::values::F32;
use crate::values::{
    err, parse_color, parse_length, parse_length_percentage, AllowNegative, Color, Context, Length, LengthPercentage, PErr,
    Rgba,
};

/// Defines a keyword-only enum with `from_ident`, `as_str` (first keyword) and `parse`.
macro_rules! keywords {
    ($name:ident { $($var:ident = $first:literal $(| $alias:literal)*),* $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum $name { $($var),* }

        impl $name {
            pub fn from_ident(s: &str) -> Option<Self> {
                $( if s.eq_ignore_ascii_case($first) $(|| s.eq_ignore_ascii_case($alias))* {
                    return Some($name::$var);
                } )*
                None
            }

            /// CSS keyword (kebab-case).
            pub fn as_str(self) -> &'static str {
                match self { $($name::$var => $first),* }
            }

            #[allow(dead_code)]
            pub(crate) fn parse<'i>(input: &mut Parser<'i>) -> Result<Self, PErr> {
                let ident = input.expect_ident()?.clone();
                Self::from_ident(&ident).ok_or_else(|| err(input))
            }
        }
    };
}

keywords!(FontStyle { Normal = "normal", Italic = "italic" | "oblique" });
keywords!(TextAlign {
    Start = "start" | "match-parent" | "-webkit-auto",
    End = "end",
    Left = "left" | "-webkit-left",
    Right = "right" | "-webkit-right",
    Center = "center",
    // Like `center`, and block children with a smaller width are centered too (`<center>` uses it).
    WebkitCenter = "-webkit-center" | "-moz-center",
    Justify = "justify"
});
keywords!(BlendMode {
    Normal = "normal",
    Multiply = "multiply",
    Screen = "screen",
    Overlay = "overlay",
    Darken = "darken",
    Lighten = "lighten",
    ColorDodge = "color-dodge",
    ColorBurn = "color-burn",
    HardLight = "hard-light",
    SoftLight = "soft-light",
    Difference = "difference",
    Exclusion = "exclusion"
});
keywords!(TextTransform { None = "none", Uppercase = "uppercase", Lowercase = "lowercase", Capitalize = "capitalize" });
keywords!(WhiteSpace {
    Normal = "normal",
    Pre = "pre",
    Nowrap = "nowrap",
    PreWrap = "pre-wrap",
    PreLine = "pre-line",
    BreakSpaces = "break-spaces"
});
keywords!(WordBreak {
    Normal = "normal" | "auto-phrase",
    BreakAll = "break-all",
    KeepAll = "keep-all",
    // The old name of `overflow-wrap: anywhere`.
    BreakWord = "break-word"
});
keywords!(OverflowWrap { Normal = "normal", BreakWord = "break-word", Anywhere = "anywhere" });
keywords!(TextWrap { Wrap = "wrap", Nowrap = "nowrap", Balance = "balance", Pretty = "pretty" });
keywords!(Hyphens { None = "none", Manual = "manual", Auto = "auto" });
keywords!(FontVariantCaps {
    Normal = "normal",
    SmallCaps = "small-caps",
    AllSmallCaps = "all-small-caps",
    PetiteCaps = "petite-caps",
    AllPetiteCaps = "all-petite-caps",
    Unicase = "unicase",
    TitlingCaps = "titling-caps"
});
keywords!(TextDecorationStyle { Solid = "solid", Double = "double", Dotted = "dotted", Dashed = "dashed", Wavy = "wavy" });
keywords!(ListStylePosition { Outside = "outside", Inside = "inside" });
keywords!(Visibility { Visible = "visible", Hidden = "hidden", Collapse = "collapse" });
keywords!(Display {
    None = "none",
    Contents = "contents",
    Block = "block" | "-webkit-box",
    Inline = "inline",
    InlineBlock = "inline-block" | "-webkit-inline-box",
    FlowRoot = "flow-root",
    ListItem = "list-item",
    Flex = "flex" | "-webkit-flex" | "-ms-flexbox",
    InlineFlex = "inline-flex" | "-webkit-inline-flex" | "-ms-inline-flexbox",
    Grid = "grid" | "-ms-grid",
    InlineGrid = "inline-grid" | "-ms-inline-grid",
    Table = "table",
    InlineTable = "inline-table",
    TableRowGroup = "table-row-group",
    TableHeaderGroup = "table-header-group",
    TableFooterGroup = "table-footer-group",
    TableRow = "table-row",
    TableCell = "table-cell",
    TableColumn = "table-column",
    TableColumnGroup = "table-column-group",
    TableCaption = "table-caption"
});
keywords!(Position { Static = "static", Relative = "relative", Absolute = "absolute", Fixed = "fixed", Sticky = "sticky" | "-webkit-sticky" });
keywords!(Float { None = "none", Left = "left" | "inline-start", Right = "right" | "inline-end" });
keywords!(Clear { None = "none", Left = "left" | "inline-start", Right = "right" | "inline-end", Both = "both" });
keywords!(BoxSizing { ContentBox = "content-box", BorderBox = "border-box" });
keywords!(BorderStyle {
    None = "none",
    Hidden = "hidden",
    Solid = "solid",
    Dashed = "dashed",
    Dotted = "dotted",
    Double = "double",
    Groove = "groove",
    Ridge = "ridge",
    Inset = "inset",
    Outset = "outset"
});
keywords!(BorderCollapse { Separate = "separate", Collapse = "collapse" });
keywords!(PointerEvents {
    Auto = "auto" | "all" | "painted" | "fill" | "stroke" | "visiblepainted" | "visiblefill" | "visiblestroke",
    None = "none"
});
keywords!(UserSelect { Auto = "auto", None = "none", Text = "text", All = "all", Contain = "contain" | "element" });
keywords!(Appearance {
    // The names of single controls mean `auto` (CSS UI 4 §7.2).
    Auto = "auto" | "textfield" | "button" | "searchfield" | "textarea" | "checkbox" | "radio" | "menulist" | "menulist-button" | "listbox" | "meter" | "progress-bar" | "push-button" | "square-button" | "slider-horizontal",
    None = "none"
});
keywords!(Cursor {
    Auto = "auto",
    Default = "default",
    None = "none",
    ContextMenu = "context-menu",
    Help = "help",
    Pointer = "pointer",
    Progress = "progress",
    Wait = "wait",
    Cell = "cell",
    Crosshair = "crosshair",
    Text = "text",
    VerticalText = "vertical-text",
    Alias = "alias",
    Copy = "copy",
    Move = "move",
    NoDrop = "no-drop",
    NotAllowed = "not-allowed",
    Grab = "grab" | "-webkit-grab",
    Grabbing = "grabbing" | "-webkit-grabbing",
    EResize = "e-resize",
    NResize = "n-resize",
    NeResize = "ne-resize",
    NwResize = "nw-resize",
    SResize = "s-resize",
    SeResize = "se-resize",
    SwResize = "sw-resize",
    WResize = "w-resize",
    EwResize = "ew-resize",
    NsResize = "ns-resize",
    NeswResize = "nesw-resize",
    NwseResize = "nwse-resize",
    ColResize = "col-resize",
    RowResize = "row-resize",
    AllScroll = "all-scroll",
    ZoomIn = "zoom-in",
    ZoomOut = "zoom-out"
});
keywords!(TextOverflow { Clip = "clip", Ellipsis = "ellipsis" });
keywords!(FlexDirection { Row = "row", RowReverse = "row-reverse", Column = "column", ColumnReverse = "column-reverse" });
keywords!(FlexWrap { Nowrap = "nowrap", Wrap = "wrap", WrapReverse = "wrap-reverse" });
keywords!(JustifyContent {
    FlexStart = "flex-start" | "start" | "left" | "normal" | "stretch",
    FlexEnd = "flex-end" | "end" | "right",
    Center = "center",
    SpaceBetween = "space-between",
    SpaceAround = "space-around",
    SpaceEvenly = "space-evenly",
});

/// A position with what may stand before it: `first`/`last baseline`, `safe center`, `unsafe center`, `legacy center`.
fn position<T>(input: &mut Parser<'_>, of: impl Fn(&str) -> Option<T>) -> Result<T, PErr> {
    let word = input.expect_ident()?.clone();
    if ["first", "last", "safe", "unsafe", "legacy"].iter().any(|k| word.eq_ignore_ascii_case(k)) {
        if let Ok(v) = input.try_parse(|i| {
            let id = i.expect_ident()?.clone();
            of(&id).ok_or_else(|| err(i))
        }) {
            return Ok(v);
        }
        return if word.eq_ignore_ascii_case("legacy") { of("normal").ok_or_else(|| err(input)) } else { Err(err(input)) };
    }
    of(&word).ok_or_else(|| err(input))
}
fn parse_justify_content(input: &mut Parser<'_>) -> Result<JustifyContent, PErr> {
    position(input, JustifyContent::from_ident)
}
fn parse_align_items(input: &mut Parser<'_>) -> Result<AlignItems, PErr> {
    position(input, AlignItems::from_ident)
}
fn parse_align_self(input: &mut Parser<'_>) -> Result<AlignSelf, PErr> {
    position(input, AlignSelf::from_ident)
}
fn parse_align_content(input: &mut Parser<'_>) -> Result<AlignContent, PErr> {
    position(input, AlignContent::from_ident)
}
/// `row-gap`/`column-gap`: `normal` is no gap (multi-column layout, which has one of 1em, asks for the used value).
fn parse_gap(input: &mut Parser<'_>) -> Result<LengthPercentage, PErr> {
    if try_ident(input, "normal") { Ok(LengthPercentage::ZERO) } else { parse_lp_nonneg(input) }
}
keywords!(AlignItems {
    Stretch = "stretch" | "normal",
    FlexStart = "flex-start" | "start" | "self-start" | "baseline",
    FlexEnd = "flex-end" | "end" | "self-end",
    Center = "center",
});
keywords!(AlignSelf {
    Auto = "auto",
    Stretch = "stretch" | "normal",
    FlexStart = "flex-start" | "start" | "self-start" | "baseline",
    FlexEnd = "flex-end" | "end" | "self-end",
    Center = "center",
});
keywords!(AlignContent {
    Stretch = "stretch" | "normal",
    FlexStart = "flex-start" | "start",
    FlexEnd = "flex-end" | "end",
    Center = "center",
    SpaceBetween = "space-between",
    SpaceAround = "space-around",
    SpaceEvenly = "space-evenly",
});
keywords!(GridAutoFlow { Row = "row" | "dense", Column = "column" });

/// A grid track bound as written (`minmax()` takes two).
#[derive(Clone, Debug, PartialEq)]
pub enum TrackBound {
    Auto,
    MinContent,
    MaxContent,
    Lp(LengthPercentage),
    /// A flexible length in `fr`.
    Fr(f32),
}

/// The size of one grid track: its minimum and its maximum.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackSize {
    pub min: TrackBound,
    pub max: TrackBound,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RepeatCount {
    Count(u32),
    AutoFill,
    AutoFit,
}

/// An entry of a track list: a track or `repeat()` of some.
#[derive(Clone, Debug, PartialEq)]
pub enum TrackEntry {
    Track(TrackSize),
    Repeat(RepeatCount, Vec<TrackSize>),
}

/// A grid line of an item: `auto`, a line number (negative counts from the end) or `span n`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GridLine {
    Auto,
    Line(i32),
    Span(u32),
}

keywords!(TableLayout { Auto = "auto", Fixed = "fixed" });
keywords!(Overflow { Visible = "visible", Hidden = "hidden", Clip = "clip", Scroll = "scroll", Auto = "auto" | "overlay" });
keywords!(ListStyleType {
    None = "none",
    Disc = "disc",
    Circle = "circle",
    Square = "square",
    Decimal = "decimal",
    LowerAlpha = "lower-alpha" | "lower-latin",
    UpperAlpha = "upper-alpha" | "upper-latin",
    LowerRoman = "lower-roman",
    UpperRoman = "upper-roman"
});
keywords!(GenericFamily {
    Serif = "serif",
    SansSerif = "sans-serif",
    Monospace = "monospace",
    Cursive = "cursive",
    Fantasy = "fantasy",
    SystemUi = "system-ui" | "-apple-system" | "ui-sans-serif"
});
keywords!(ObjectFit { Fill = "fill", Contain = "contain", Cover = "cover", None = "none", ScaleDown = "scale-down" });
keywords!(CssWideKeyword { Initial = "initial", Inherit = "inherit", Unset = "unset", Revert = "revert" | "revert-layer" });

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FontFamily {
    Named(Arc<str>),
    Generic(GenericFamily),
}

#[derive(Clone, Debug, PartialEq)]
pub enum FontSize {
    /// 0 = xx-small … 3 = medium … 7 = xxx-large.
    Keyword(u8),
    Larger,
    Smaller,
    Lp(LengthPercentage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Absolute(u16),
    Bolder,
    Lighter,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LineHeight {
    Normal,
    Number(f32),
    Lp(LengthPercentage),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Size {
    Auto,
    Lp(LengthPercentage),
    /// `min-content`, `max-content` or `fit-content` (1, 2, 3); only `width` keeps it, the rest read it as `auto`.
    Intrinsic(u8),
}

#[derive(Clone, Debug, PartialEq)]
pub enum MaxSize {
    None,
    Lp(LengthPercentage),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ZIndex {
    Auto,
    Value(i32),
}

#[derive(Clone, Debug, PartialEq)]
pub enum VerticalAlign {
    Baseline,
    Sub,
    Super,
    Top,
    TextTop,
    Middle,
    Bottom,
    TextBottom,
    Lp(LengthPercentage),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextDecorationThickness {
    Auto,
    FromFont,
    Lp(LengthPercentage),
}

#[derive(Clone, Debug, PartialEq)]
pub enum TextUnderlineOffset {
    Auto,
    Lp(LengthPercentage),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Quotes {
    None,
    Pairs(Arc<[(Arc<str>, Arc<str>)]>),
}

/// `font-variant-ligatures`: 1 on, -1 off, 0 the font's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LigatureVariant {
    pub common: i8,
    pub discretionary: i8,
    pub historical: i8,
    pub contextual: i8,
}

/// `font-variant-numeric`: 1 the first choice, -1 the second, 0 the font's default.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct NumericVariant {
    /// 1 lining, -1 oldstyle.
    pub lining: i8,
    /// 1 proportional, -1 tabular.
    pub proportional: i8,
    /// 1 diagonal, -1 stacked.
    pub fractions: i8,
    pub ordinal: bool,
    pub slashed_zero: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CounterStyle {
    Decimal,
    DecimalLeadingZero,
    LowerAlpha,
    UpperAlpha,
    LowerRoman,
    UpperRoman,
}

impl CounterStyle {
    fn from_ident(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "decimal" => CounterStyle::Decimal,
            "decimal-leading-zero" => CounterStyle::DecimalLeadingZero,
            "lower-alpha" | "lower-latin" => CounterStyle::LowerAlpha,
            "upper-alpha" | "upper-latin" => CounterStyle::UpperAlpha,
            "lower-roman" => CounterStyle::LowerRoman,
            "upper-roman" => CounterStyle::UpperRoman,
            _ => return None,
        })
    }
}

impl CounterStyle {
    pub(crate) fn name(self) -> &'static str {
        match self {
            CounterStyle::Decimal => "decimal",
            CounterStyle::DecimalLeadingZero => "decimal-leading-zero",
            CounterStyle::LowerAlpha => "lower-alpha",
            CounterStyle::UpperAlpha => "upper-alpha",
            CounterStyle::LowerRoman => "lower-roman",
            CounterStyle::UpperRoman => "upper-roman",
        }
    }
}

/// Counter value `value` written in `style`; an unsupported range falls back to decimal.
pub fn format_counter(value: i64, style: CounterStyle) -> String {
    match style {
        CounterStyle::Decimal => value.to_string(),
        CounterStyle::DecimalLeadingZero => {
            if (0..10).contains(&value) {
                format!("0{value}")
            } else {
                value.to_string()
            }
        }
        CounterStyle::LowerAlpha => alphabetic(value).unwrap_or_else(|| value.to_string()),
        CounterStyle::UpperAlpha => alphabetic(value).map_or_else(|| value.to_string(), |s| s.to_ascii_uppercase()),
        CounterStyle::LowerRoman => roman(value).unwrap_or_else(|| value.to_string()),
        CounterStyle::UpperRoman => roman(value).map_or_else(|| value.to_string(), |s| s.to_ascii_uppercase()),
    }
}

/// Bijective base 26 (a … z, aa …); `None` below 1.
fn alphabetic(value: i64) -> Option<String> {
    if value < 1 {
        return None;
    }
    let mut n = value;
    let mut letters = Vec::new();
    while n > 0 {
        n -= 1;
        letters.push(b'a' + (n % 26) as u8);
        n /= 26;
    }
    letters.reverse();
    String::from_utf8(letters).ok()
}

/// Lowercase roman numeral for 1 … 3999.
fn roman(value: i64) -> Option<String> {
    if !(1..=3999).contains(&value) {
        return None;
    }
    const TABLE: [(i64, &str); 13] = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut n = value;
    let mut out = String::new();
    for (v, s) in TABLE {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    Some(out)
}

#[derive(Clone, Debug, PartialEq)]
pub enum ContentItem {
    Text(Arc<str>),
    Attr(LocalName),
    Counter(Arc<str>, CounterStyle),
    /// `counters()`: the values of all counters of that name in scope, with this text between them.
    Counters(Arc<str>, Arc<str>, CounterStyle),
    /// A picture, by its address.
    Image(Arc<str>),
    OpenQuote,
    CloseQuote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Normal,
    None,
    Items(Arc<[ContentItem]>),
}

/// One axis of a `background-position` / `object-position` value: `offset` from the near edge, or
/// (`far`) from the far edge, as in `right 10px`.
#[derive(Clone, Debug, PartialEq)]
pub struct BgPos {
    pub offset: LengthPercentage,
    pub far: bool,
}

/// One `background-size` layer; `None` sides are `auto`.
#[derive(Clone, Debug, PartialEq)]
pub enum BgSize {
    Cover,
    Contain,
    Explicit(Option<LengthPercentage>, Option<LengthPercentage>),
}

/// `text-decoration-line` bits.
pub mod text_decoration {
    pub const UNDERLINE: u8 = 1;
    pub const OVERLINE: u8 = 2;
    pub const LINE_THROUGH: u8 = 4;
}

/// `accent-color`: `auto` (the browser's color) or a color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AccentColor {
    Auto,
    Color(Color),
}

fn parse_accent_color<'i>(input: &mut Parser<'i>) -> Result<AccentColor, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(AccentColor::Auto);
    }
    parse_color(input).map(AccentColor::Color)
}

/// `fill`, the paint of SVG shapes: `none` or a color (`currentcolor` stays a keyword until it is used).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SvgFill {
    None,
    /// `url(…)`: a gradient or pattern of the picture's own markup.
    Server,
    Color(Color),
}

fn parse_fill<'i>(input: &mut Parser<'i>) -> Result<SvgFill, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(SvgFill::None);
    }
    if input.try_parse(|i| i.expect_url().map(|_| ())).is_ok() {
        // What to use without it: the markup says so too.
        while input.next().is_ok() {}
        return Ok(SvgFill::Server);
    }
    parse_color(input).map(SvgFill::Color)
}

/// `caret-color`: `auto` (the text color) or a color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaretColor {
    Auto,
    Color(Color),
}

fn parse_caret_color<'i>(input: &mut Parser<'i>) -> Result<CaretColor, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("auto")).is_ok() {
        return Ok(CaretColor::Auto);
    }
    parse_color(input).map(CaretColor::Color)
}

/// `color-scheme`: the schemes the element supports. In a computed style: the one it uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorScheme {
    pub light: bool,
    pub dark: bool,
}

impl ColorScheme {
    /// The scheme an element that supports these uses, for a user who does or does not prefer the dark one.
    pub(crate) fn used(self, prefers_dark: bool) -> ColorScheme {
        let dark = self.dark && (prefers_dark || !self.light);
        ColorScheme { light: !dark, dark }
    }

    /// The `content` of a `<meta name="color-scheme">`.
    pub(crate) fn from_text(text: &str) -> Option<ColorScheme> {
        ColorScheme::parse(&mut Parser::new(text)).ok()
    }

    pub fn is_dark(self) -> bool {
        self.dark && !self.light
    }

    pub fn parse<'i>(input: &mut Parser<'i>) -> Result<Self, PErr> {
        // `only light` and `only dark` forbid the other scheme: the flags say the same, so `only` is dropped.
        let _ = input.try_parse(|i| i.expect_ident_matching("only"));
        let (mut light, mut dark) = (false, false);
        loop {
            if input.try_parse(|i| i.expect_ident_matching("normal")).is_ok() {
                light = true;
            } else if input.try_parse(|i| i.expect_ident_matching("light")).is_ok() {
                light = true;
            } else if input.try_parse(|i| i.expect_ident_matching("dark")).is_ok() {
                dark = true;
            } else {
                return Err(err(input));
            }
            if input.is_exhausted() {
                break;
            }
        }
        Ok(ColorScheme { light, dark })
    }
}

/// A value containing `var()`, kept as text until computed-value time.
#[derive(Clone, Debug, PartialEq)]
pub struct UnparsedValue {
    pub css: Arc<str>,
    /// Set when the declaration was a shorthand; the longhand is re-extracted after substitution.
    pub shorthand: Option<ShorthandId>,
}

macro_rules! longhands {
    ($($id:ident : $name:literal, $ty:ty, inherited = $inh:expr, $parse:expr;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum LonghandId { $($id),* }

        impl LonghandId {
            pub const ALL: &'static [LonghandId] = &[$(LonghandId::$id),*];

            pub fn name(self) -> &'static str {
                match self { $(LonghandId::$id => $name),* }
            }

            pub fn inherited(self) -> bool {
                match self { $(LonghandId::$id => $inh),* }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                // `-webkit-mask-*` is an alias of `mask-*`, `-webkit-appearance` of `appearance`.
                let name = match name.get(..13) {
                    Some(p) if p.eq_ignore_ascii_case("-webkit-mask-") => &name[8..],
                    _ => name,
                };
                let name = if name.eq_ignore_ascii_case("-webkit-appearance") { "appearance" } else { name };
                // `-webkit-line-clamp` is an alias of `line-clamp`, `word-wrap` of `overflow-wrap`.
                let name = if name.eq_ignore_ascii_case("-webkit-line-clamp") { "line-clamp" } else { name };
                let name = if name.eq_ignore_ascii_case("word-wrap") { "overflow-wrap" } else { name };
                // Prefixed forms that are still common: `-webkit-backdrop-filter`, `-webkit-filter`, `-webkit-clip-path`,
                // `-webkit-transform`, `-webkit-transform-origin`.
                let name = if name.as_bytes().first() == Some(&b'-') {
                    match name.to_ascii_lowercase().as_str() {
                        "-webkit-backdrop-filter" => "backdrop-filter",
                        "-webkit-filter" => "filter",
                        "-webkit-clip-path" => "clip-path",
                        "-webkit-transform" => "transform",
                        "-webkit-transform-origin" => "transform-origin",
                        _ => name,
                    }
                } else {
                    name
                };
                // One hash lookup instead of comparing against every property name (every declaration of every
                // stylesheet comes through here).
                static MAP: std::sync::OnceLock<std::collections::HashMap<&'static str, LonghandId>> = std::sync::OnceLock::new();
                let map = MAP.get_or_init(|| {
                    let mut m = std::collections::HashMap::new();
                    for id in Self::ALL.iter().copied() {
                        m.entry(id.name()).or_insert(id);
                    }
                    m
                });
                if name.bytes().any(|b| b.is_ascii_uppercase()) {
                    map.get(name.to_ascii_lowercase().as_str()).copied()
                } else {
                    map.get(name).copied()
                }
            }

            fn parse_value<'i>(self, input: &mut Parser<'i>) -> Result<PropertyDeclaration, PErr> {
                match self { $(LonghandId::$id => ($parse)(input).map(PropertyDeclaration::$id)),* }
            }
        }

        /// One longhand declaration with its specified value.
        #[derive(Clone, Debug, PartialEq)]
        pub enum PropertyDeclaration {
            $($id($ty),)*
            CssWide(LonghandId, CssWideKeyword),
            Unparsed(LonghandId, Arc<UnparsedValue>),
            /// `--name: raw value`
            Custom(Arc<str>, Arc<str>),
        }

        impl PropertyDeclaration {
            pub fn id(&self) -> Option<LonghandId> {
                match self {
                    $(PropertyDeclaration::$id(_) => Some(LonghandId::$id),)*
                    PropertyDeclaration::CssWide(id, _) | PropertyDeclaration::Unparsed(id, _) => Some(*id),
                    PropertyDeclaration::Custom(..) => None,
                }
            }
        }
    };
}

longhands! {
    Color: "color", Color, inherited = true, parse_color;
    FontFamily: "font-family", Arc<[FontFamily]>, inherited = true, parse_font_family;
    FontSize: "font-size", FontSize, inherited = true, parse_font_size;
    FontWeight: "font-weight", FontWeight, inherited = true, parse_font_weight;
    FontStyle: "font-style", FontStyle, inherited = true, parse_font_style;
    LineHeight: "line-height", LineHeight, inherited = true, parse_line_height;
    TextAlign: "text-align", TextAlign, inherited = true, TextAlign::parse;
    TextIndent: "text-indent", LengthPercentage, inherited = true, parse_lp_any;
    BorderCollapse: "border-collapse", BorderCollapse, inherited = true, BorderCollapse::parse;
    BorderSpacing: "border-spacing", [Length; 2], inherited = true, parse_border_spacing;
    TableLayout: "table-layout", TableLayout, inherited = false, TableLayout::parse;
    TextOverflow: "text-overflow", TextOverflow, inherited = false, TextOverflow::parse;
    FlexDirection: "flex-direction", FlexDirection, inherited = false, FlexDirection::parse;
    FlexWrap: "flex-wrap", FlexWrap, inherited = false, FlexWrap::parse;
    JustifyContent: "justify-content", JustifyContent, inherited = false, parse_justify_content;
    AlignItems: "align-items", AlignItems, inherited = false, parse_align_items;
    AlignSelf: "align-self", AlignSelf, inherited = false, parse_align_self;
    AlignContent: "align-content", AlignContent, inherited = false, parse_align_content;
    GridTemplateColumns: "grid-template-columns", Vec<TrackEntry>, inherited = false, parse_track_list;
    GridTemplateRows: "grid-template-rows", Vec<TrackEntry>, inherited = false, parse_track_list;
    GridAutoColumns: "grid-auto-columns", Vec<TrackSize>, inherited = false, parse_auto_tracks;
    GridAutoRows: "grid-auto-rows", Vec<TrackSize>, inherited = false, parse_auto_tracks;
    GridTemplateAreas: "grid-template-areas", Vec<Vec<Option<Arc<str>>>>, inherited = false, parse_template_areas;
    GridAreaName: "-nexus-grid-area-name", Option<Arc<str>>, inherited = false, parse_area_name;
    GridAutoFlow: "grid-auto-flow", GridAutoFlow, inherited = false, parse_auto_flow;
    GridColumnStart: "grid-column-start", GridLine, inherited = false, parse_grid_line;
    GridColumnEnd: "grid-column-end", GridLine, inherited = false, parse_grid_line;
    GridRowStart: "grid-row-start", GridLine, inherited = false, parse_grid_line;
    GridRowEnd: "grid-row-end", GridLine, inherited = false, parse_grid_line;
    JustifyItems: "justify-items", AlignItems, inherited = false, parse_align_items;
    JustifySelf: "justify-self", AlignSelf, inherited = false, parse_align_self;
    FlexGrow: "flex-grow", f32, inherited = false, parse_nonneg_number;
    FlexShrink: "flex-shrink", f32, inherited = false, parse_nonneg_number;
    FlexBasis: "flex-basis", Size, inherited = false, parse_flex_basis;
    Order: "order", i32, inherited = false, parse_integer;
    RowGap: "row-gap", LengthPercentage, inherited = false, parse_gap;
    ColumnGap: "column-gap", LengthPercentage, inherited = false, parse_gap;
    ColumnCount: "column-count", u16, inherited = false, parse_column_count;
    ColumnWidth: "column-width", Option<Length>, inherited = false, parse_column_width;
    TextTransform: "text-transform", TextTransform, inherited = true, TextTransform::parse;
    WhiteSpace: "white-space", WhiteSpace, inherited = true, WhiteSpace::parse;
    TabSize: "tab-size", f32, inherited = true, parse_tab_size;
    WordBreak: "word-break", WordBreak, inherited = true, WordBreak::parse;
    OverflowWrap: "overflow-wrap", OverflowWrap, inherited = true, OverflowWrap::parse;
    TextWrap: "text-wrap", TextWrap, inherited = true, TextWrap::parse;
    Hyphens: "hyphens", Hyphens, inherited = true, Hyphens::parse;
    FontVariantCaps: "font-variant-caps", FontVariantCaps, inherited = true, FontVariantCaps::parse;
    FontVariantLigatures: "font-variant-ligatures", LigatureVariant, inherited = true, parse_font_variant_ligatures;
    FontVariantNumeric: "font-variant-numeric", NumericVariant, inherited = true, parse_font_variant_numeric;
    FontFeatureSettings: "font-feature-settings", Vec<(Arc<str>, u32)>, inherited = true, parse_font_feature_settings;
    LetterSpacing: "letter-spacing", Option<Length>, inherited = true, parse_spacing;
    WordSpacing: "word-spacing", Option<Length>, inherited = true, parse_spacing;
    ListStyleType: "list-style-type", ListStyleType, inherited = true, parse_list_style_type;
    ListStylePosition: "list-style-position", ListStylePosition, inherited = true, ListStylePosition::parse;
    Visibility: "visibility", Visibility, inherited = true, Visibility::parse;
    Display: "display", Display, inherited = false, parse_display;
    Position: "position", Position, inherited = false, Position::parse;
    Float: "float", Float, inherited = false, Float::parse;
    Clear: "clear", Clear, inherited = false, Clear::parse;
    BoxSizing: "box-sizing", BoxSizing, inherited = false, BoxSizing::parse;
    Width: "width", Size, inherited = false, parse_size;
    Height: "height", Size, inherited = false, parse_size;
    MinWidth: "min-width", Size, inherited = false, parse_size;
    MinHeight: "min-height", Size, inherited = false, parse_size;
    MaxWidth: "max-width", MaxSize, inherited = false, parse_max_size;
    MaxHeight: "max-height", MaxSize, inherited = false, parse_max_size;
    MarginTop: "margin-top", Size, inherited = false, parse_margin;
    MarginRight: "margin-right", Size, inherited = false, parse_margin;
    MarginBottom: "margin-bottom", Size, inherited = false, parse_margin;
    MarginLeft: "margin-left", Size, inherited = false, parse_margin;
    PaddingTop: "padding-top", LengthPercentage, inherited = false, parse_lp_nonneg;
    PaddingRight: "padding-right", LengthPercentage, inherited = false, parse_lp_nonneg;
    PaddingBottom: "padding-bottom", LengthPercentage, inherited = false, parse_lp_nonneg;
    PaddingLeft: "padding-left", LengthPercentage, inherited = false, parse_lp_nonneg;
    BorderTopWidth: "border-top-width", Length, inherited = false, parse_border_width;
    BorderRightWidth: "border-right-width", Length, inherited = false, parse_border_width;
    BorderBottomWidth: "border-bottom-width", Length, inherited = false, parse_border_width;
    BorderLeftWidth: "border-left-width", Length, inherited = false, parse_border_width;
    BorderTopStyle: "border-top-style", BorderStyle, inherited = false, BorderStyle::parse;
    BorderRightStyle: "border-right-style", BorderStyle, inherited = false, BorderStyle::parse;
    BorderBottomStyle: "border-bottom-style", BorderStyle, inherited = false, BorderStyle::parse;
    BorderLeftStyle: "border-left-style", BorderStyle, inherited = false, BorderStyle::parse;
    BorderTopColor: "border-top-color", Color, inherited = false, parse_color;
    BorderRightColor: "border-right-color", Color, inherited = false, parse_color;
    BorderBottomColor: "border-bottom-color", Color, inherited = false, parse_color;
    BorderLeftColor: "border-left-color", Color, inherited = false, parse_color;
    BorderTopLeftRadius: "border-top-left-radius", Corner, inherited = false, parse_radius;
    BorderTopRightRadius: "border-top-right-radius", Corner, inherited = false, parse_radius;
    BorderBottomRightRadius: "border-bottom-right-radius", Corner, inherited = false, parse_radius;
    BorderBottomLeftRadius: "border-bottom-left-radius", Corner, inherited = false, parse_radius;
    BackgroundColor: "background-color", Color, inherited = false, parse_color;
    BackgroundImage: "background-image", Arc<[Option<Arc<str>>]>, inherited = false, parse_background_image;
    BackgroundPosition: "background-position", Vec<[BgPos; 2]>, inherited = false, parse_background_position;
    BackgroundSize: "background-size", Vec<BgSize>, inherited = false, parse_background_size;
    BackgroundRepeat: "background-repeat", Vec<[bool; 2]>, inherited = false, parse_background_repeat;
    TextShadow: "text-shadow", Arc<[ShadowSpec]>, inherited = true, parse_box_shadow;
    BoxShadow: "box-shadow", Arc<[ShadowSpec]>, inherited = false, parse_box_shadow;
    OutlineWidth: "outline-width", Length, inherited = false, parse_border_width;
    OutlineStyle: "outline-style", BorderStyle, inherited = false, parse_outline_style;
    OutlineColor: "outline-color", Color, inherited = false, parse_outline_color;
    OutlineOffset: "outline-offset", Length, inherited = false, parse_length;
    AspectRatio: "aspect-ratio", AspectRatio, inherited = false, parse_aspect_ratio;
    Cursor: "cursor", Cursor, inherited = true, parse_cursor;
    PointerEvents: "pointer-events", PointerEvents, inherited = true, PointerEvents::parse;
    UserSelect: "user-select", UserSelect, inherited = true, UserSelect::parse;
    Appearance: "appearance", Appearance, inherited = false, Appearance::parse;
    AccentColor: "accent-color", AccentColor, inherited = true, parse_accent_color;
    CaretColor: "caret-color", CaretColor, inherited = true, parse_caret_color;
    Fill: "fill", SvgFill, inherited = true, parse_fill;
    ColorScheme: "color-scheme", ColorScheme, inherited = true, ColorScheme::parse;
    MaskImage: "mask-image", Arc<[Option<Arc<str>>]>, inherited = false, parse_background_image;
    MaskPosition: "mask-position", Vec<[BgPos; 2]>, inherited = false, parse_background_position;
    MaskSize: "mask-size", Vec<BgSize>, inherited = false, parse_background_size;
    MaskRepeat: "mask-repeat", Vec<[bool; 2]>, inherited = false, parse_background_repeat;
    ObjectFit: "object-fit", ObjectFit, inherited = false, ObjectFit::parse;
    ObjectPosition: "object-position", [BgPos; 2], inherited = false, parse_position_pair;
    OverflowX: "overflow-x", Overflow, inherited = false, Overflow::parse;
    OverflowY: "overflow-y", Overflow, inherited = false, Overflow::parse;
    Top: "top", Size, inherited = false, parse_margin;
    Right: "right", Size, inherited = false, parse_margin;
    Bottom: "bottom", Size, inherited = false, parse_margin;
    Left: "left", Size, inherited = false, parse_margin;
    ZIndex: "z-index", ZIndex, inherited = false, parse_z_index;
    Opacity: "opacity", f32, inherited = false, parse_opacity;
    VerticalAlign: "vertical-align", VerticalAlign, inherited = false, parse_vertical_align;
    TextDecorationLine: "text-decoration-line", u8, inherited = false, parse_text_decoration_line;
    TextDecorationColor: "text-decoration-color", Color, inherited = false, parse_color;
    TextDecorationStyle: "text-decoration-style", TextDecorationStyle, inherited = false, TextDecorationStyle::parse;
    TextDecorationThickness: "text-decoration-thickness", TextDecorationThickness, inherited = false, parse_decoration_thickness;
    TextUnderlineOffset: "text-underline-offset", TextUnderlineOffset, inherited = false, parse_underline_offset;
    Quotes: "quotes", Quotes, inherited = true, parse_quotes;
    LineClamp: "line-clamp", u16, inherited = false, parse_line_clamp;
    CounterReset: "counter-reset", Vec<(Arc<str>, i64)>, inherited = false, parse_counter_reset;
    CounterIncrement: "counter-increment", Vec<(Arc<str>, i64)>, inherited = false, parse_counter_increment;
    CounterSet: "counter-set", Vec<(Arc<str>, i64)>, inherited = false, parse_counter_set;
    Content: "content", Content, inherited = false, parse_content;
    Transform: "transform", Vec<TransformOp>, inherited = false, parse_transform;
    Filter: "filter", Vec<FilterFn>, inherited = false, parse_filter;
    BackdropFilter: "backdrop-filter", Vec<FilterFn>, inherited = false, parse_filter;
    MixBlendMode: "mix-blend-mode", BlendMode, inherited = false, BlendMode::parse;
    ClipPath: "clip-path", Option<ClipShape>, inherited = false, parse_clip_path;
    Clip: "clip", Option<[Option<Length>; 4]>, inherited = false, parse_clip;
    TransformOrigin: "transform-origin", [LengthPercentage; 2], inherited = false, parse_transform_origin;
    AnimationName: "animation-name", Vec<Arc<str>>, inherited = false, parse_animation_names;
    AnimationDuration: "animation-duration", Vec<f32>, inherited = false, parse_transition_durations;
    AnimationTimingFunction: "animation-timing-function", Vec<Timing>, inherited = false, parse_transition_timings;
    AnimationDelay: "animation-delay", Vec<f32>, inherited = false, parse_transition_delays;
    AnimationIterationCount: "animation-iteration-count", Vec<f32>, inherited = false, parse_iteration_counts;
    AnimationDirection: "animation-direction", Vec<u8>, inherited = false, parse_animation_directions;
    AnimationFillMode: "animation-fill-mode", Vec<u8>, inherited = false, parse_animation_fills;
    AnimationPlayState: "animation-play-state", Vec<u8>, inherited = false, parse_animation_play_states;
    TransitionProperty: "transition-property", Vec<Arc<str>>, inherited = false, parse_transition_property;
    TransitionDuration: "transition-duration", Vec<f32>, inherited = false, parse_transition_durations;
    TransitionDelay: "transition-delay", Vec<f32>, inherited = false, parse_transition_delays;
    TransitionTimingFunction: "transition-timing-function", Vec<Timing>, inherited = false, parse_transition_timings;
}

use LonghandId as L;

/// Shorthand properties, expanded into longhands at parse time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShorthandId {
    Margin,
    Padding,
    Inset,
    BorderWidth,
    BorderStyle,
    BorderColor,
    Border,
    BorderTop,
    BorderRight,
    BorderBottom,
    BorderLeft,
    BorderRadius,
    Background,
    Mask,
    Font,
    FontVariant,
    ListStyle,
    Overflow,
    TextDecoration,
    Outline,
    Flex,
    FlexFlow,
    Gap,
    PlaceItems,
    PlaceSelf,
    PlaceContent,
    GridColumn,
    GridRow,
    GridArea,
    Columns,
    Transition,
    Animation,
}

impl ShorthandId {
    const ALL: &'static [ShorthandId] = &[
        ShorthandId::Margin,
        ShorthandId::Padding,
        ShorthandId::Inset,
        ShorthandId::BorderWidth,
        ShorthandId::BorderStyle,
        ShorthandId::BorderColor,
        ShorthandId::Border,
        ShorthandId::BorderTop,
        ShorthandId::BorderRight,
        ShorthandId::BorderBottom,
        ShorthandId::BorderLeft,
        ShorthandId::BorderRadius,
        ShorthandId::Background,
        ShorthandId::Mask,
        ShorthandId::Font,
        ShorthandId::FontVariant,
        ShorthandId::ListStyle,
        ShorthandId::Overflow,
        ShorthandId::TextDecoration,
        ShorthandId::Outline,
        ShorthandId::Flex,
        ShorthandId::FlexFlow,
        ShorthandId::Gap,
        ShorthandId::PlaceItems,
        ShorthandId::PlaceSelf,
        ShorthandId::PlaceContent,
        ShorthandId::GridColumn,
        ShorthandId::GridRow,
        ShorthandId::GridArea,
        ShorthandId::Columns,
        ShorthandId::Transition,
        ShorthandId::Animation,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ShorthandId::Margin => "margin",
            ShorthandId::Padding => "padding",
            ShorthandId::Inset => "inset",
            ShorthandId::BorderWidth => "border-width",
            ShorthandId::BorderStyle => "border-style",
            ShorthandId::BorderColor => "border-color",
            ShorthandId::Border => "border",
            ShorthandId::BorderTop => "border-top",
            ShorthandId::BorderRight => "border-right",
            ShorthandId::BorderBottom => "border-bottom",
            ShorthandId::BorderLeft => "border-left",
            ShorthandId::BorderRadius => "border-radius",
            ShorthandId::Background => "background",
            ShorthandId::Mask => "mask",
            ShorthandId::Font => "font",
            ShorthandId::FontVariant => "font-variant",
            ShorthandId::ListStyle => "list-style",
            ShorthandId::Overflow => "overflow",
            ShorthandId::TextDecoration => "text-decoration",
            ShorthandId::Outline => "outline",
            ShorthandId::Flex => "flex",
            ShorthandId::FlexFlow => "flex-flow",
            ShorthandId::Gap => "gap",
            ShorthandId::PlaceItems => "place-items",
            ShorthandId::PlaceSelf => "place-self",
            ShorthandId::PlaceContent => "place-content",
            ShorthandId::GridColumn => "grid-column",
            ShorthandId::GridRow => "grid-row",
            ShorthandId::GridArea => "grid-area",
            ShorthandId::Columns => "columns",
            ShorthandId::Transition => "transition",
            ShorthandId::Animation => "animation",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let name = if name.eq_ignore_ascii_case("-webkit-mask") { "mask" } else { name };
        static MAP: std::sync::OnceLock<std::collections::HashMap<&'static str, ShorthandId>> = std::sync::OnceLock::new();
        let map = MAP.get_or_init(|| {
            let mut m = std::collections::HashMap::new();
            for s in Self::ALL.iter().copied() {
                m.entry(s.name()).or_insert(s);
            }
            m
        });
        if name.bytes().any(|b| b.is_ascii_uppercase()) {
            map.get(name.to_ascii_lowercase().as_str()).copied()
        } else {
            map.get(name).copied()
        }
    }

    pub fn longhands(self) -> &'static [LonghandId] {
        match self {
            ShorthandId::Margin => &[L::MarginTop, L::MarginRight, L::MarginBottom, L::MarginLeft],
            ShorthandId::Padding => &[L::PaddingTop, L::PaddingRight, L::PaddingBottom, L::PaddingLeft],
            ShorthandId::Inset => &[L::Top, L::Right, L::Bottom, L::Left],
            ShorthandId::BorderWidth => &[L::BorderTopWidth, L::BorderRightWidth, L::BorderBottomWidth, L::BorderLeftWidth],
            ShorthandId::BorderStyle => &[L::BorderTopStyle, L::BorderRightStyle, L::BorderBottomStyle, L::BorderLeftStyle],
            ShorthandId::BorderColor => &[L::BorderTopColor, L::BorderRightColor, L::BorderBottomColor, L::BorderLeftColor],
            ShorthandId::Border => &[
                L::BorderTopWidth,
                L::BorderRightWidth,
                L::BorderBottomWidth,
                L::BorderLeftWidth,
                L::BorderTopStyle,
                L::BorderRightStyle,
                L::BorderBottomStyle,
                L::BorderLeftStyle,
                L::BorderTopColor,
                L::BorderRightColor,
                L::BorderBottomColor,
                L::BorderLeftColor,
            ],
            ShorthandId::BorderTop => &[L::BorderTopWidth, L::BorderTopStyle, L::BorderTopColor],
            ShorthandId::BorderRight => &[L::BorderRightWidth, L::BorderRightStyle, L::BorderRightColor],
            ShorthandId::BorderBottom => &[L::BorderBottomWidth, L::BorderBottomStyle, L::BorderBottomColor],
            ShorthandId::BorderLeft => &[L::BorderLeftWidth, L::BorderLeftStyle, L::BorderLeftColor],
            ShorthandId::BorderRadius => &[
                L::BorderTopLeftRadius,
                L::BorderTopRightRadius,
                L::BorderBottomRightRadius,
                L::BorderBottomLeftRadius,
            ],
            ShorthandId::Background => &[
                L::BackgroundColor,
                L::BackgroundImage,
                L::BackgroundPosition,
                L::BackgroundSize,
                L::BackgroundRepeat,
            ],
            ShorthandId::Mask => &[L::MaskImage, L::MaskPosition, L::MaskSize, L::MaskRepeat],
            ShorthandId::Font => &[L::FontStyle, L::FontVariantCaps, L::FontWeight, L::FontSize, L::LineHeight, L::FontFamily],
            ShorthandId::FontVariant => &[L::FontVariantCaps, L::FontVariantLigatures, L::FontVariantNumeric],
            ShorthandId::ListStyle => &[L::ListStyleType, L::ListStylePosition],
            ShorthandId::Overflow => &[L::OverflowX, L::OverflowY],
            ShorthandId::TextDecoration => &[
                L::TextDecorationLine,
                L::TextDecorationStyle,
                L::TextDecorationColor,
                L::TextDecorationThickness,
            ],
            ShorthandId::Outline => &[L::OutlineWidth, L::OutlineStyle, L::OutlineColor],
            ShorthandId::Flex => &[L::FlexGrow, L::FlexShrink, L::FlexBasis],
            ShorthandId::FlexFlow => &[L::FlexDirection, L::FlexWrap],
            ShorthandId::Gap => &[L::RowGap, L::ColumnGap],
            ShorthandId::PlaceItems => &[L::AlignItems, L::JustifyItems],
            ShorthandId::PlaceSelf => &[L::AlignSelf, L::JustifySelf],
            ShorthandId::PlaceContent => &[L::AlignContent, L::JustifyContent],
            ShorthandId::GridColumn => &[L::GridColumnStart, L::GridColumnEnd],
            ShorthandId::GridRow => &[L::GridRowStart, L::GridRowEnd],
            ShorthandId::GridArea => &[L::GridRowStart, L::GridColumnStart, L::GridRowEnd, L::GridColumnEnd, L::GridAreaName],
            ShorthandId::Columns => &[L::ColumnCount, L::ColumnWidth],
            ShorthandId::Animation => &[
                L::AnimationName,
                L::AnimationDuration,
                L::AnimationTimingFunction,
                L::AnimationDelay,
                L::AnimationIterationCount,
                L::AnimationDirection,
                L::AnimationFillMode,
                L::AnimationPlayState,
            ],
            ShorthandId::Transition => {
                &[L::TransitionProperty, L::TransitionDuration, L::TransitionTimingFunction, L::TransitionDelay]
            }
        }
    }
}

/// Parses the value of property `name` (longhand or shorthand) into longhand declarations.
/// The value must be fully consumed up to an optional `!important`. `out` is only extended
/// on success.
pub(crate) fn parse_property(name: &str, input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), ()> {
    let longhand = LonghandId::from_name(name);
    let shorthand = if longhand.is_none() { ShorthandId::from_name(name) } else { None };
    // `all` takes only a CSS-wide keyword and resets every property (not `direction`/`unicode-bidi`, not custom ones).
    let is_all = name.eq_ignore_ascii_case("all");
    if longhand.is_none() && shorthand.is_none() && !is_all {
        return Err(());
    }
    let mut decls = Vec::new();
    input
        .parse_until_before(Delimiter::Bang, |i| {
            if let Ok(kw) = i.try_parse(|i| {
                let k = CssWideKeyword::parse(i)?;
                i.expect_exhausted()?;
                Ok::<_, PErr>(k)
            }) {
                match (longhand, shorthand) {
                    (Some(l), _) => decls.push(PropertyDeclaration::CssWide(l, kw)),
                    (_, Some(s)) => decls.extend(s.longhands().iter().map(|&id| PropertyDeclaration::CssWide(id, kw))),
                    _ if is_all => decls.extend(
                        LonghandId::ALL.iter().filter(|l| !matches!(l.name(), "direction" | "unicode-bidi")).map(|&l| PropertyDeclaration::CssWide(l, kw)),
                    ),
                    _ => return Err(err(i)),
                }
                return Ok(());
            }
            match (longhand, shorthand) {
                (Some(l), _) => decls.push(l.parse_value(i)?),
                (_, Some(s)) => parse_shorthand(s, i, &mut decls)?,
                _ => return Err(err(i)),
            }
            i.expect_exhausted()?;
            Ok(())
        })
        .map_err(|_| ())?;
    out.extend(decls);
    Ok(())
}

// ---------- longhand value parsers ----------

fn parse_lp_any<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, PErr> {
    parse_length_percentage(input, AllowNegative::Yes)
}

fn parse_lp_nonneg<'i>(input: &mut Parser<'i>) -> Result<LengthPercentage, PErr> {
    parse_length_percentage(input, AllowNegative::No)
}

/// The radii of a corner: horizontal, vertical.
pub type Corner = [LengthPercentage; 2];

fn parse_radius<'i>(input: &mut Parser<'i>) -> Result<Corner, PErr> {
    let h = parse_lp_nonneg(input)?;
    let v = input.try_parse(parse_lp_nonneg).unwrap_or_else(|_| h.clone());
    Ok([h, v])
}

fn try_ident(input: &mut Parser<'_>, kw: &str) -> bool {
    input.try_parse(|i| i.expect_ident_matching(kw)).is_ok()
}

fn parse_intrinsic_keyword(input: &mut Parser<'_>) -> bool {
    input
        .try_parse(|i| {
            let id = i.expect_ident()?.clone();
            let ok = ["min-content", "max-content", "fit-content", "-webkit-fill-available", "-moz-available", "stretch"]
                .iter()
                .any(|k| id.eq_ignore_ascii_case(k));
            if ok { Ok(()) } else { Err(err(i)) }
        })
        .is_ok()
}

fn parse_size<'i>(input: &mut Parser<'i>) -> Result<Size, PErr> {
    for (k, v) in [("min-content", 1u8), ("max-content", 2), ("fit-content", 3)] {
        if try_ident(input, k) {
            return Ok(Size::Intrinsic(v));
        }
    }
    if try_ident(input, "auto") || parse_intrinsic_keyword(input) {
        return Ok(Size::Auto);
    }
    parse_lp_nonneg(input).map(Size::Lp)
}

/// `content` sizes like an `auto` item without a width.
fn parse_flex_basis<'i>(input: &mut Parser<'i>) -> Result<Size, PErr> {
    if try_ident(input, "content") { Ok(Size::Intrinsic(2)) } else { parse_size(input) }
}

fn parse_margin<'i>(input: &mut Parser<'i>) -> Result<Size, PErr> {
    if try_ident(input, "auto") {
        return Ok(Size::Auto);
    }
    parse_lp_any(input).map(Size::Lp)
}

fn parse_max_size<'i>(input: &mut Parser<'i>) -> Result<MaxSize, PErr> {
    if try_ident(input, "none") || parse_intrinsic_keyword(input) {
        return Ok(MaxSize::None);
    }
    parse_lp_nonneg(input).map(MaxSize::Lp)
}

fn parse_border_width<'i>(input: &mut Parser<'i>) -> Result<Length, PErr> {
    if let Ok(w) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        match id.to_ascii_lowercase().as_str() {
            "thin" => Ok(Length::Px(1.0)),
            "medium" => Ok(Length::Px(3.0)),
            "thick" => Ok(Length::Px(5.0)),
            _ => Err(err(i)),
        }
    }) {
        return Ok(w);
    }
    let l = parse_length(input)?;
    if !matches!(l, Length::Calc(_)) && l.to_px(&crate::values::Context { font_size: 1.0, root_font_size: 1.0, viewport_w: 1.0, viewport_h: 1.0, ch: 1.0, ex: 1.0 }) < 0.0 {
        return Err(err(input));
    }
    Ok(l)
}

/// `border-spacing`: one or two non-negative lengths (horizontal, then vertical).
fn parse_border_spacing<'i>(input: &mut Parser<'i>) -> Result<[Length; 2], PErr> {
    let h = parse_length(input)?;
    let v = input.try_parse(parse_length).unwrap_or_else(|_| h.clone());
    Ok([h, v])
}

fn parse_spacing<'i>(input: &mut Parser<'i>) -> Result<Option<Length>, PErr> {
    if try_ident(input, "normal") {
        return Ok(None);
    }
    parse_length(input).map(Some)
}

fn parse_font_family<'i>(input: &mut Parser<'i>) -> Result<Arc<[FontFamily]>, PErr> {
    let list = input.parse_comma_separated(|i| {
        if let Ok(s) = i.try_parse(|i| i.expect_string().map(|s| s.to_string())) {
            return Ok(FontFamily::Named(s.into()));
        }
        let mut words: Vec<String> = vec![i.expect_ident()?.to_string()];
        while let Ok(w) = i.try_parse(|i| i.expect_ident().map(|s| s.to_string())) {
            words.push(w);
        }
        if words.len() == 1 {
            if let Some(g) = GenericFamily::from_ident(&words[0]) {
                return Ok(FontFamily::Generic(g));
            }
        }
        Ok(FontFamily::Named(words.join(" ").into()))
    })?;
    Ok(list.into())
}

const FONT_SIZE_KEYWORDS: [&str; 8] = ["xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large"];

fn parse_font_size<'i>(input: &mut Parser<'i>) -> Result<FontSize, PErr> {
    if let Ok(fs) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        if id.eq_ignore_ascii_case("larger") {
            return Ok(FontSize::Larger);
        }
        if id.eq_ignore_ascii_case("smaller") {
            return Ok(FontSize::Smaller);
        }
        FONT_SIZE_KEYWORDS
            .iter()
            .position(|k| id.eq_ignore_ascii_case(k))
            .map(|n| FontSize::Keyword(n as u8))
            .ok_or_else(|| err(i))
    }) {
        return Ok(fs);
    }
    parse_lp_nonneg(input).map(FontSize::Lp)
}

fn parse_font_weight<'i>(input: &mut Parser<'i>) -> Result<FontWeight, PErr> {
    let state = input.state();
    let tok = input.next()?.clone();
    match tok {
        Token::Ident(ref id) => match id.to_ascii_lowercase().as_str() {
            "normal" => Ok(FontWeight::Absolute(400)),
            "bold" => Ok(FontWeight::Absolute(700)),
            "bolder" => Ok(FontWeight::Bolder),
            "lighter" => Ok(FontWeight::Lighter),
            _ => Err(err(input)),
        },
        Token::Number { value, .. } if (1.0..=1000.0).contains(&value) => Ok(FontWeight::Absolute(value.round() as u16)),
        Token::Function(_) => {
            input.reset(&state);
            let v = crate::values::parse_number_or_math(input)?;
            if (1.0..=1000.0).contains(&v) { Ok(FontWeight::Absolute(v.round() as u16)) } else { Err(err(input)) }
        }
        _ => Err(err(input)),
    }
}

fn parse_font_style<'i>(input: &mut Parser<'i>) -> Result<FontStyle, PErr> {
    let s = FontStyle::parse(input)?;
    if s == FontStyle::Italic {
        // `oblique <angle>`: the angle is ignored.
        let _ = input.try_parse(|i| match *i.next()? {
            Token::Dimension { ref unit, .. } if ["deg", "grad", "rad", "turn"].iter().any(|u| unit.eq_ignore_ascii_case(u)) => Ok(()),
            _ => Err(err(i)),
        });
    }
    Ok(s)
}

fn parse_line_height<'i>(input: &mut Parser<'i>) -> Result<LineHeight, PErr> {
    if try_ident(input, "normal") {
        return Ok(LineHeight::Normal);
    }
    if let Ok(n) = input.try_parse(|i| match *i.next()? {
        Token::Number { value, .. } if value >= 0.0 => Ok(value),
        _ => Err(err(i)),
    }) {
        return Ok(LineHeight::Number(n));
    }
    if let Ok(n) = input.try_parse(|i| crate::values::parse_number_or_math(i).and_then(|v| if v >= 0.0 { Ok(v) } else { Err(err(i)) })) {
        return Ok(LineHeight::Number(n));
    }
    parse_lp_nonneg(input).map(LineHeight::Lp)
}

fn parse_list_style_type<'i>(input: &mut Parser<'i>) -> Result<ListStyleType, PErr> {
    let tok = input.next()?.clone();
    match tok {
        Token::Ident(ref id) => Ok(ListStyleType::from_ident(id).unwrap_or(ListStyleType::Disc)),
        Token::QuotedString(_) => Ok(ListStyleType::None),
        _ => Err(err(input)),
    }
}

fn parse_display<'i>(input: &mut Parser<'i>) -> Result<Display, PErr> {
    let first = input.expect_ident()?.clone();
    let mut words = vec![first.to_ascii_lowercase()];
    while let Ok(w) = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
        words.push(w);
    }
    if words.len() == 1 {
        return Display::from_ident(&words[0]).ok_or_else(|| err(input));
    }
    if words.len() > 3 {
        return Err(err(input));
    }
    let has = |w: &str| words.iter().any(|x| x == w);
    if has("list-item") {
        return Ok(Display::ListItem);
    }
    let inline = has("inline");
    let inner = words.iter().find(|w| !matches!(w.as_str(), "inline" | "block" | "run-in")).map(String::as_str);
    Ok(match (inline, inner) {
        (false, None | Some("flow")) => Display::Block,
        (true, None | Some("flow")) => Display::Inline,
        (false, Some("flow-root")) => Display::FlowRoot,
        (true, Some("flow-root")) => Display::InlineBlock,
        (false, Some("flex")) => Display::Flex,
        (true, Some("flex")) => Display::InlineFlex,
        (false, Some("grid")) => Display::Grid,
        (true, Some("grid")) => Display::InlineGrid,
        (false, Some("table")) => Display::Table,
        (true, Some("table")) => Display::InlineTable,
        _ => return Err(err(input)),
    })
}

fn parse_track_bound<'i>(input: &mut Parser<'i>) -> Result<TrackBound, PErr> {
    if let Ok(b) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        if id.eq_ignore_ascii_case("auto") {
            Ok(TrackBound::Auto)
        } else if id.eq_ignore_ascii_case("min-content") {
            Ok(TrackBound::MinContent)
        } else if id.eq_ignore_ascii_case("max-content") {
            Ok(TrackBound::MaxContent)
        } else {
            Err(err(i))
        }
    }) {
        return Ok(b);
    }
    if let Ok(f) = input.try_parse(|i| match i.next()? {
        Token::Dimension { value, unit, .. } if unit.eq_ignore_ascii_case("fr") && *value >= 0.0 => Ok(*value),
        _ => Err(err(i)),
    }) {
        return Ok(TrackBound::Fr(f));
    }
    parse_length_percentage(input, AllowNegative::No).map(TrackBound::Lp)
}

fn parse_track_size<'i>(input: &mut Parser<'i>) -> Result<TrackSize, PErr> {
    if let Ok(t) = input.try_parse(|i| {
        let f = i.expect_function()?.clone();
        if f.eq_ignore_ascii_case("minmax") {
            i.parse_nested_block(|i| {
                let min = parse_track_bound(i)?;
                i.expect_comma()?;
                let max = parse_track_bound(i)?;
                // A flexible minimum is not valid.
                if matches!(min, TrackBound::Fr(_)) { Err(err(i)) } else { Ok(TrackSize { min, max }) }
            })
        } else if f.eq_ignore_ascii_case("fit-content") {
            i.parse_nested_block(|i| {
                parse_length_percentage(i, AllowNegative::No)?;
                Ok(TrackSize { min: TrackBound::Auto, max: TrackBound::Auto })
            })
        } else {
            Err(err(i))
        }
    }) {
        return Ok(t);
    }
    Ok(match parse_track_bound(input)? {
        TrackBound::Fr(f) => TrackSize { min: TrackBound::Auto, max: TrackBound::Fr(f) },
        b => TrackSize { min: b.clone(), max: b },
    })
}

/// Skips the line names `[a b]` before the next track.
fn skip_line_names<'i>(input: &mut Parser<'i>) {
    while input
        .try_parse(|i| match i.next()? {
            Token::SquareBracketBlock => i.parse_nested_block(|i| {
                while i.next().is_ok() {}
                Ok::<(), PErr>(())
            }),
            _ => Err(err(i)),
        })
        .is_ok()
    {}
}

fn parse_track_list<'i>(input: &mut Parser<'i>) -> Result<Vec<TrackEntry>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    loop {
        skip_line_names(input);
        if input.is_exhausted() {
            break;
        }
        let repeat = input.try_parse(|i| {
            let f = i.expect_function()?.clone();
            if !f.eq_ignore_ascii_case("repeat") {
                return Err(err(i));
            }
            i.parse_nested_block(|i| {
                let count = if let Ok(n) = i.try_parse(|i| i.expect_integer()) {
                    if n < 1 { return Err(err(i)); }
                    RepeatCount::Count(n.min(1000) as u32)
                } else if try_ident(i, "auto-fill") {
                    RepeatCount::AutoFill
                } else if try_ident(i, "auto-fit") {
                    RepeatCount::AutoFit
                } else {
                    return Err(err(i));
                };
                i.expect_comma()?;
                let mut tracks = Vec::new();
                loop {
                    skip_line_names(i);
                    if i.is_exhausted() {
                        break;
                    }
                    tracks.push(parse_track_size(i)?);
                }
                if tracks.is_empty() { Err(err(i)) } else { Ok(TrackEntry::Repeat(count, tracks)) }
            })
        });
        match repeat {
            Ok(r) => out.push(r),
            Err(_) => out.push(TrackEntry::Track(parse_track_size(input)?)),
        }
        if out.len() > 1000 {
            return Err(err(input));
        }
    }
    if out.is_empty() { Err(err(input)) } else { Ok(out) }
}

fn parse_auto_tracks<'i>(input: &mut Parser<'i>) -> Result<Vec<TrackSize>, PErr> {
    let mut out = vec![parse_track_size(input)?];
    while !input.is_exhausted() {
        out.push(parse_track_size(input)?);
        if out.len() > 100 {
            return Err(err(input));
        }
    }
    Ok(out)
}

/// `grid-template-areas`: `none` or strings of names (`.` is an empty cell), all the same length.
fn parse_template_areas<'i>(input: &mut Parser<'i>) -> Result<Vec<Vec<Option<Arc<str>>>>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    let mut rows: Vec<Vec<Option<Arc<str>>>> = Vec::new();
    while !input.is_exhausted() {
        let s = input.expect_string()?.to_string();
        let cells: Vec<Option<Arc<str>>> = s
            .split_whitespace()
            .map(|w| if w.chars().all(|c| c == '.') { None } else { Some(Arc::from(w)) })
            .collect();
        if cells.is_empty() || rows.first().is_some_and(|r| r.len() != cells.len()) || rows.len() >= 1000 || cells.len() > 1000 {
            return Err(err(input));
        }
        rows.push(cells);
    }
    if rows.is_empty() { Err(err(input)) } else { Ok(rows) }
}

fn parse_area_name<'i>(input: &mut Parser<'i>) -> Result<Option<Arc<str>>, PErr> {
    if try_ident(input, "none") || try_ident(input, "auto") {
        return Ok(None);
    }
    Ok(Some(Arc::from(&*input.expect_ident()?.clone())))
}

fn parse_auto_flow<'i>(input: &mut Parser<'i>) -> Result<GridAutoFlow, PErr> {
    let first = GridAutoFlow::parse(input)?;
    // `row dense` / `column dense`.
    let _ = try_ident(input, "dense");
    Ok(first)
}

fn parse_grid_line<'i>(input: &mut Parser<'i>) -> Result<GridLine, PErr> {
    if try_ident(input, "auto") {
        return Ok(GridLine::Auto);
    }
    if try_ident(input, "span") {
        let n = input.expect_integer()?;
        return if n >= 1 { Ok(GridLine::Span(n.min(1000) as u32)) } else { Err(err(input)) };
    }
    if let Ok(n) = input.try_parse(|i| i.expect_integer()) {
        if n == 0 {
            return Err(err(input));
        }
        if try_ident(input, "span") {
            return Err(err(input));
        }
        return Ok(GridLine::Line(n.clamp(-1000, 1000)));
    }
    // A line name: not supported, as good as `auto`.
    input.expect_ident()?;
    Ok(GridLine::Auto)
}

fn parse_nonneg_number<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let v = crate::values::parse_number_or_math(input)?;
    if v < 0.0 || !v.is_finite() { Err(err(input)) } else { Ok(v) }
}

fn parse_integer<'i>(input: &mut Parser<'i>) -> Result<i32, PErr> {
    input.expect_integer().map_err(Into::into)
}

fn parse_z_index<'i>(input: &mut Parser<'i>) -> Result<ZIndex, PErr> {
    if try_ident(input, "auto") {
        return Ok(ZIndex::Auto);
    }
    input.expect_integer().map(ZIndex::Value).map_err(Into::into)
}

/// One function of a `transform` list: a translation (its percentages refer to the box) or any other 2D
/// transform as the matrix (a, b, c, d, e, f) of `matrix()`.
#[derive(Clone, Debug, PartialEq)]
pub enum TransformOp {
    Translate([LengthPercentage; 2]),
    Matrix([f32; 6]),
    /// A turn in degrees; kept as an angle so that full turns animate.
    Rotate(f32),
}

fn parse_transform_angle<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    let deg = match tok {
        Token::Dimension { value, ref unit, .. } => match unit.to_ascii_lowercase().as_str() {
            "deg" => value,
            "grad" => value * 0.9,
            "rad" => value.to_degrees(),
            "turn" => value * 360.0,
            _ => return Err(err(input)),
        },
        Token::Number { value, .. } if value == 0.0 => 0.0,
        _ => return Err(err(input)),
    };
    if deg.is_finite() { Ok(deg) } else { Err(err(input)) }
}

/// One function of a `filter` / `backdrop-filter` list.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterFn {
    Blur(LengthPercentage),
    Brightness(f32),
    Contrast(f32),
    Grayscale(f32),
    /// Degrees.
    HueRotate(f32),
    Invert(f32),
    Opacity(f32),
    Saturate(f32),
    Sepia(f32),
    DropShadow { dx: LengthPercentage, dy: LengthPercentage, blur: LengthPercentage, color: Color },
}

/// The shape of a `clip-path`; percentages refer to the border box.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipShape {
    Inset { sides: [LengthPercentage; 4], radius: LengthPercentage },
    Circle { r: Option<LengthPercentage>, at: [LengthPercentage; 2] },
    Ellipse { r: Option<[LengthPercentage; 2]>, at: [LengthPercentage; 2] },
    Polygon(Vec<[LengthPercentage; 2]>),
}

/// A number or a percentage as a factor (`150%` is 1.5); `default` when there is none.
fn parse_amount<'i>(input: &mut Parser<'i>, default: f32) -> Result<f32, PErr> {
    if input.is_exhausted() {
        return Ok(default);
    }
    let v = match *input.next()? {
        Token::Number { value, .. } => value,
        Token::Percentage { unit_value, .. } => unit_value,
        _ => return Err(err(input)),
    };
    if v.is_finite() && v >= 0.0 { Ok(v) } else { Err(err(input)) }
}

fn parse_filter<'i>(input: &mut Parser<'i>) -> Result<Vec<FilterFn>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    while !input.is_exhausted() {
        let name = input.expect_function()?.to_ascii_lowercase();
        let op = input.parse_nested_block(|i| {
            let op = match name.as_str() {
                "blur" => FilterFn::Blur(if i.is_exhausted() { LengthPercentage::ZERO } else { parse_lp_nonneg(i)? }),
                "brightness" => FilterFn::Brightness(parse_amount(i, 1.0)?),
                "contrast" => FilterFn::Contrast(parse_amount(i, 1.0)?),
                "grayscale" => FilterFn::Grayscale(parse_amount(i, 1.0)?.min(1.0)),
                "invert" => FilterFn::Invert(parse_amount(i, 1.0)?.min(1.0)),
                "opacity" => FilterFn::Opacity(parse_amount(i, 1.0)?.min(1.0)),
                "saturate" => FilterFn::Saturate(parse_amount(i, 1.0)?),
                "sepia" => FilterFn::Sepia(parse_amount(i, 1.0)?.min(1.0)),
                "hue-rotate" => FilterFn::HueRotate(if i.is_exhausted() { 0.0 } else { parse_transform_angle(i)? }),
                "drop-shadow" => {
                    let color_first = i.try_parse(parse_color).ok();
                    let dx = parse_lp_any(i)?;
                    let dy = parse_lp_any(i)?;
                    let blur = i.try_parse(parse_lp_nonneg).unwrap_or(LengthPercentage::ZERO);
                    let color = match color_first {
                        Some(c) => c,
                        None => i.try_parse(parse_color).unwrap_or(Color::CurrentColor),
                    };
                    FilterFn::DropShadow { dx, dy, blur, color }
                }
                _ => return Err(err(i)),
            };
            i.expect_exhausted()?;
            Ok::<_, PErr>(op)
        })?;
        out.push(op);
    }
    if out.is_empty() { Err(err(input)) } else { Ok(out) }
}

/// `clip-path`: `none` or one basic shape (`inset`, `circle`, `ellipse`, `polygon`); `url()` and boxes are not supported.
/// `clip`: `auto` or `rect(top, right, bottom, left)`, with or without commas, each measured from the top or left edge
/// of the border box (CSS Masking 1 §8).
fn parse_clip<'i>(input: &mut Parser<'i>) -> Result<Option<[Option<Length>; 4]>, PErr> {
    if try_ident(input, "auto") {
        return Ok(None);
    }
    input.expect_function_matching("rect")?;
    input.parse_nested_block(|i| {
        let mut sides = [None, None, None, None];
        for (k, side) in sides.iter_mut().enumerate() {
            if k > 0 {
                let _ = i.try_parse(|i| i.expect_comma());
            }
            *side = if try_ident(i, "auto") { None } else { Some(parse_length(i)?) };
        }
        Ok(Some(sides))
    })
}

fn parse_clip_path<'i>(input: &mut Parser<'i>) -> Result<Option<ClipShape>, PErr> {
    if try_ident(input, "none") {
        return Ok(None);
    }
    let name = input.expect_function()?.to_ascii_lowercase();
    let shape = input.parse_nested_block(|i| {
        // `at <x> <y>`, 50% 50% by default.
        let position = |i: &mut Parser<'i>| -> Result<[LengthPercentage; 2], PErr> {
            let half = || LengthPercentage::Percent(50.0);
            if !try_ident(i, "at") {
                return Ok([half(), half()]);
            }
            let mut axis = |i: &mut Parser<'i>| -> Result<LengthPercentage, PErr> {
                if try_ident(i, "left") || try_ident(i, "top") {
                    Ok(LengthPercentage::Percent(0.0))
                } else if try_ident(i, "right") || try_ident(i, "bottom") {
                    Ok(LengthPercentage::Percent(100.0))
                } else if try_ident(i, "center") {
                    Ok(half())
                } else {
                    parse_lp_any(i)
                }
            };
            let x = axis(i)?;
            let y = i.try_parse(&mut axis).unwrap_or_else(|_| half());
            Ok([x, y])
        };
        let shape = match name.as_str() {
            "inset" => {
                let mut v = Vec::new();
                while v.len() < 4 {
                    match i.try_parse(parse_lp_any) {
                        Ok(x) => v.push(x),
                        Err(_) => break,
                    }
                }
                if v.is_empty() {
                    return Err(err(i));
                }
                let get = |k: usize| v.get(k).cloned();
                let t = v[0].clone();
                let r = get(1).unwrap_or_else(|| t.clone());
                let b = get(2).unwrap_or_else(|| t.clone());
                let l = get(3).unwrap_or_else(|| r.clone());
                let radius = if try_ident(i, "round") { parse_lp_nonneg(i)? } else { LengthPercentage::ZERO };
                ClipShape::Inset { sides: [t, r, b, l], radius }
            }
            "circle" => {
                let r = i.try_parse(parse_lp_nonneg).ok();
                ClipShape::Circle { r, at: position(i)? }
            }
            "ellipse" => {
                let rx = i.try_parse(parse_lp_nonneg).ok();
                let r = match rx {
                    Some(rx) => Some([rx, parse_lp_nonneg(i)?]),
                    None => None,
                };
                ClipShape::Ellipse { r, at: position(i)? }
            }
            "polygon" => {
                // An optional fill rule, then comma separated points.
                let _ = i.try_parse(|i| {
                    let id = i.expect_ident()?.clone();
                    if id.eq_ignore_ascii_case("nonzero") || id.eq_ignore_ascii_case("evenodd") { i.expect_comma().map_err(PErr::from) } else { Err(err(i)) }
                });
                let mut pts = Vec::new();
                loop {
                    let x = parse_lp_any(i)?;
                    let y = parse_lp_any(i)?;
                    pts.push([x, y]);
                    if pts.len() > 256 || i.try_parse(|i| i.expect_comma()).is_err() {
                        break;
                    }
                }
                ClipShape::Polygon(pts)
            }
            _ => return Err(err(i)),
        };
        i.expect_exhausted()?;
        Ok::<_, PErr>(shape)
    })?;
    Ok(Some(shape))
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `transform`: translations stay as such, every other 2D function becomes a matrix; 3D functions count as their
/// 2D part (`translateZ`, `rotateX` … have none). `none` is the empty list. A function with bad arguments makes the
/// whole value invalid.
fn parse_transform<'i>(input: &mut Parser<'i>) -> Result<Vec<TransformOp>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    loop {
        let name = input.expect_function()?.to_ascii_lowercase();
        let op = input.parse_nested_block(|i| {
            let zero = || LengthPercentage::ZERO;
            let comma = |i: &mut Parser<'i>| i.expect_comma().map_err(PErr::from);
            let num = |i: &mut Parser<'i>| -> Result<f32, PErr> {
                let v = match i.try_parse(|i| i.expect_percentage()) {
                    Ok(p) if name.starts_with("scale") => p,
                    Ok(_) => return Err(err(i)),
                    Err(_) => crate::values::parse_number_or_math(i)?,
                };
                if v.is_finite() { Ok(v) } else { Err(err(i)) }
            };
            let op = match name.as_str() {
                "translate" => {
                    let x = parse_lp_any(i)?;
                    let y = if i.try_parse(|i| i.expect_comma()).is_ok() { parse_lp_any(i)? } else { zero() };
                    TransformOp::Translate([x, y])
                }
                "translatex" => TransformOp::Translate([parse_lp_any(i)?, zero()]),
                "translatey" => TransformOp::Translate([zero(), parse_lp_any(i)?]),
                "translatez" => {
                    parse_length(i)?;
                    TransformOp::Translate([zero(), zero()])
                }
                "translate3d" => {
                    let x = parse_lp_any(i)?;
                    comma(i)?;
                    let y = parse_lp_any(i)?;
                    comma(i)?;
                    parse_length(i)?;
                    TransformOp::Translate([x, y])
                }
                "scale" => {
                    let x = num(i)?;
                    let y = if i.try_parse(|i| i.expect_comma()).is_ok() { num(i)? } else { x };
                    TransformOp::Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
                }
                "scalex" => TransformOp::Matrix([num(i)?, 0.0, 0.0, 1.0, 0.0, 0.0]),
                "scaley" => TransformOp::Matrix([1.0, 0.0, 0.0, num(i)?, 0.0, 0.0]),
                "scalez" => {
                    num(i)?;
                    TransformOp::Matrix(IDENTITY)
                }
                "scale3d" => {
                    let x = num(i)?;
                    comma(i)?;
                    let y = num(i)?;
                    comma(i)?;
                    num(i)?;
                    TransformOp::Matrix([x, 0.0, 0.0, y, 0.0, 0.0])
                }
                "rotate" | "rotatez" => TransformOp::Rotate(parse_transform_angle(i)?),
                "rotatex" | "rotatey" => {
                    parse_transform_angle(i)?;
                    TransformOp::Matrix(IDENTITY)
                }
                "rotate3d" => {
                    let (x, y, z) = (num(i)?, { comma(i)?; num(i)? }, { comma(i)?; num(i)? });
                    comma(i)?;
                    let a = parse_transform_angle(i)?;
                    // Only a turn about the z axis shows in 2D.
                    if x == 0.0 && y == 0.0 && z != 0.0 { TransformOp::Rotate(a * z.signum()) } else { TransformOp::Matrix(IDENTITY) }
                }
                "skew" => {
                    let ax = parse_transform_angle(i)?;
                    let ay = if i.try_parse(|i| i.expect_comma()).is_ok() { parse_transform_angle(i)? } else { 0.0 };
                    TransformOp::Matrix([1.0, ay.to_radians().tan(), ax.to_radians().tan(), 1.0, 0.0, 0.0])
                }
                "skewx" => TransformOp::Matrix([1.0, 0.0, parse_transform_angle(i)?.to_radians().tan(), 1.0, 0.0, 0.0]),
                "skewy" => TransformOp::Matrix([1.0, parse_transform_angle(i)?.to_radians().tan(), 0.0, 1.0, 0.0, 0.0]),
                "matrix" => {
                    let mut m = [0.0; 6];
                    for (k, v) in m.iter_mut().enumerate() {
                        if k > 0 {
                            comma(i)?;
                        }
                        *v = num(i)?;
                    }
                    TransformOp::Matrix(m)
                }
                "matrix3d" => {
                    let mut m = [0.0; 16];
                    for (k, v) in m.iter_mut().enumerate() {
                        if k > 0 {
                            comma(i)?;
                        }
                        *v = num(i)?;
                    }
                    TransformOp::Matrix([m[0], m[1], m[4], m[5], m[12], m[13]])
                }
                "perspective" => {
                    parse_length(i)?;
                    TransformOp::Matrix(IDENTITY)
                }
                _ => return Err(err(i)),
            };
            i.expect_exhausted()?;
            Ok::<_, PErr>(op)
        })?;
        out.push(op);
        if input.is_exhausted() {
            break;
        }
    }
    Ok(out)
}

/// `transform-origin`: one to three of the keywords `left` `center` `right` `top` `bottom` and lengths or
/// percentages (the third, z, is ignored). Default `50% 50%`.
fn parse_transform_origin<'i>(input: &mut Parser<'i>) -> Result<[LengthPercentage; 2], PErr> {
    #[derive(PartialEq, Clone, Copy)]
    enum Kw {
        Left,
        Right,
        Top,
        Bottom,
        Center,
    }
    enum It {
        K(Kw),
        L(LengthPercentage),
    }
    let mut items = Vec::new();
    while items.len() < 3 {
        let it = input.try_parse(|i| -> Result<It, PErr> {
            if let Ok(id) = i.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
                return match id.as_str() {
                    "left" => Ok(It::K(Kw::Left)),
                    "right" => Ok(It::K(Kw::Right)),
                    "top" => Ok(It::K(Kw::Top)),
                    "bottom" => Ok(It::K(Kw::Bottom)),
                    "center" => Ok(It::K(Kw::Center)),
                    _ => Err(err(i)),
                };
            }
            parse_lp_any(i).map(It::L)
        });
        match it {
            Ok(it) => items.push(it),
            Err(_) => break,
        }
    }
    if items.is_empty() {
        return Err(err(input));
    }
    let pct = |p: f32| LengthPercentage::Percent(p);
    let kw_x = |k: Kw| match k {
        Kw::Left => Some(pct(0.0)),
        Kw::Right => Some(pct(100.0)),
        Kw::Center => Some(pct(50.0)),
        _ => None,
    };
    let kw_y = |k: Kw| match k {
        Kw::Top => Some(pct(0.0)),
        Kw::Bottom => Some(pct(100.0)),
        Kw::Center => Some(pct(50.0)),
        _ => None,
    };
    let mut it = items.into_iter();
    let (a, b) = (it.next(), it.next());
    // A third value is the z offset: it has to be a length and does not show in 2D.
    if let Some(z) = it.next() && !matches!(z, It::L(_)) {
        return Err(err(input));
    }
    let bad = || err(input);
    match (a, b) {
        (Some(It::L(x)), None) => Ok([x, pct(50.0)]),
        (Some(It::K(k)), None) => match k {
            Kw::Top | Kw::Bottom => Ok([pct(50.0), kw_y(k).ok_or_else(bad)?]),
            _ => Ok([kw_x(k).ok_or_else(bad)?, pct(50.0)]),
        },
        (Some(a), Some(b)) => {
            // Keywords of the vertical axis first: `top left`, `bottom center`.
            let swap = matches!(&a, It::K(Kw::Top | Kw::Bottom)) || matches!(&b, It::K(Kw::Left | Kw::Right));
            let (a, b) = if swap { (b, a) } else { (a, b) };
            let x = match a {
                It::L(l) => l,
                It::K(k) => kw_x(k).ok_or_else(bad)?,
            };
            let y = match b {
                It::L(l) => l,
                It::K(k) => kw_y(k).ok_or_else(bad)?,
            };
            Ok([x, y])
        }
        _ => Err(err(input)),
    }
}

/// A time: `<number>s` or `<number>ms`, in seconds.
fn parse_time<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let tok = input.next()?.clone();
    let secs = match tok {
        Token::Dimension { value, ref unit, .. } if unit.eq_ignore_ascii_case("s") => value,
        Token::Dimension { value, ref unit, .. } if unit.eq_ignore_ascii_case("ms") => value / 1000.0,
        _ => return Err(err(input)),
    };
    if secs.is_finite() { Ok(secs) } else { Err(err(input)) }
}

fn parse_transition_durations<'i>(input: &mut Parser<'i>) -> Result<Vec<f32>, PErr> {
    input.parse_comma_separated(|i| {
        let v = parse_time(i)?;
        if v < 0.0 { Err(err(i)) } else { Ok(v) }
    })
}

fn parse_transition_delays<'i>(input: &mut Parser<'i>) -> Result<Vec<f32>, PErr> {
    input.parse_comma_separated(parse_time)
}

fn bezier(a: f32, b: f32, c: f32, d: f32) -> Timing {
    Timing::Bezier([F32(a), F32(b), F32(c), F32(d)])
}

/// One timing function, `None` if the next token is not one.
fn parse_timing_function<'i>(input: &mut Parser<'i>) -> Result<Timing, PErr> {
    if let Ok(id) = input.try_parse(|i| i.expect_ident().map(|s| s.to_ascii_lowercase())) {
        return match id.as_str() {
            "linear" => Ok(bezier(0.0, 0.0, 1.0, 1.0)),
            "ease" => Ok(Timing::EASE),
            "ease-in" => Ok(bezier(0.42, 0.0, 1.0, 1.0)),
            "ease-out" => Ok(bezier(0.0, 0.0, 0.58, 1.0)),
            "ease-in-out" => Ok(bezier(0.42, 0.0, 0.58, 1.0)),
            "step-start" => Ok(Timing::Steps(1, true)),
            "step-end" => Ok(Timing::Steps(1, false)),
            _ => Err(err(input)),
        };
    }
    let name = input.expect_function()?.to_ascii_lowercase();
    input.parse_nested_block(|i| match name.as_str() {
        // A curve through points: only roughly, as the usual ease.
        "linear" => {
            i.parse_comma_separated(|i| {
                i.expect_number()?;
                while i.try_parse(|i| i.expect_percentage()).is_ok() {}
                Ok::<_, PErr>(())
            })?;
            Ok(Timing::EASE)
        }
        "cubic-bezier" => {
            let mut v = [0.0f32; 4];
            for (k, slot) in v.iter_mut().enumerate() {
                if k > 0 {
                    i.expect_comma()?;
                }
                *slot = i.expect_number()?;
            }
            i.expect_exhausted()?;
            if !(0.0..=1.0).contains(&v[0]) || !(0.0..=1.0).contains(&v[2]) || v.iter().any(|f| !f.is_finite()) {
                return Err(err(i));
            }
            Ok(bezier(v[0], v[1], v[2], v[3]))
        }
        "steps" => {
            let n = i.expect_integer()?;
            let start = if i.try_parse(|i| i.expect_comma()).is_ok() {
                let kw = i.expect_ident()?.to_ascii_lowercase();
                match kw.as_str() {
                    "start" | "jump-start" => true,
                    "end" | "jump-end" => false,
                    _ => return Err(err(i)),
                }
            } else {
                false
            };
            i.expect_exhausted()?;
            if n < 1 { Err(err(i)) } else { Ok(Timing::Steps(n as u32, start)) }
        }
        _ => Err(err(i)),
    })
}

fn parse_transition_timings<'i>(input: &mut Parser<'i>) -> Result<Vec<Timing>, PErr> {
    input.parse_comma_separated(parse_timing_function)
}

/// A property name for `transition-property`: `all` or an identifier, lowercase.
fn parse_transition_name<'i>(input: &mut Parser<'i>) -> Result<Arc<str>, PErr> {
    let id = input.expect_ident()?.to_ascii_lowercase();
    if matches!(id.as_str(), "none" | "inherit" | "initial" | "unset" | "revert") {
        return Err(err(input));
    }
    Ok(Arc::from(id.as_str()))
}

fn parse_transition_property<'i>(input: &mut Parser<'i>) -> Result<Vec<Arc<str>>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    input.parse_comma_separated(parse_transition_name)
}

/// `transition: <property> <duration> <timing> <delay>, …` in any order; the first time is the duration.
fn parse_transition_shorthand<'i>(input: &mut Parser<'i>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    use PropertyDeclaration as P;
    if try_ident(input, "none") && input.is_exhausted() {
        out.push(P::TransitionProperty(Vec::new()));
        out.push(P::TransitionDuration(vec![0.0]));
        out.push(P::TransitionTimingFunction(vec![Timing::EASE]));
        out.push(P::TransitionDelay(vec![0.0]));
        return Ok(());
    }
    let items = input.parse_comma_separated(|i| {
        let (mut prop, mut dur, mut timing, mut delay) = (None, None, None, None);
        let mut any = false;
        while !i.is_exhausted() {
            if let Ok(t) = i.try_parse(parse_time) {
                if dur.is_none() {
                    if t < 0.0 {
                        return Err(err(i));
                    }
                    dur = Some(t);
                } else if delay.is_none() {
                    delay = Some(t);
                } else {
                    return Err(err(i));
                }
            } else if timing.is_none() && let Ok(t) = i.try_parse(parse_timing_function) {
                timing = Some(t);
            } else if try_ident(i, "allow-discrete") || try_ident(i, "normal") {
                // `transition-behavior`: nothing here changes in between.
            } else if prop.is_none() && let Ok(p) = i.try_parse(parse_transition_name) {
                prop = Some(p);
            } else {
                return Err(err(i));
            }
            any = true;
        }
        if !any {
            return Err(err(i));
        }
        Ok((
            prop.unwrap_or_else(|| Arc::from("all")),
            dur.unwrap_or(0.0),
            timing.unwrap_or(Timing::EASE),
            delay.unwrap_or(0.0),
        ))
    })?;
    out.push(P::TransitionProperty(items.iter().map(|t| t.0.clone()).collect()));
    out.push(P::TransitionDuration(items.iter().map(|t| t.1).collect()));
    out.push(P::TransitionTimingFunction(items.iter().map(|t| t.2).collect()));
    out.push(P::TransitionDelay(items.iter().map(|t| t.3).collect()));
    Ok(())
}

fn parse_animation_names<'i>(input: &mut Parser<'i>) -> Result<Vec<Arc<str>>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    input.parse_comma_separated(|i| {
        let id = i.expect_ident()?.to_string();
        if matches!(id.to_ascii_lowercase().as_str(), "none" | "inherit" | "initial" | "unset" | "revert") {
            return Err(err(i));
        }
        Ok(Arc::from(id.as_str()))
    })
}

/// A number of iterations: a non-negative number or `infinite` (as infinity).
fn parse_iteration_count<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    if try_ident(input, "infinite") {
        return Ok(f32::INFINITY);
    }
    let n = input.expect_number()?;
    if n >= 0.0 && n.is_finite() { Ok(n) } else { Err(err(input)) }
}

fn parse_iteration_counts<'i>(input: &mut Parser<'i>) -> Result<Vec<f32>, PErr> {
    input.parse_comma_separated(parse_iteration_count)
}

/// `normal` 0, `reverse` 1, `alternate` 2, `alternate-reverse` 3.
fn parse_animation_direction<'i>(input: &mut Parser<'i>) -> Result<u8, PErr> {
    let id = input.expect_ident()?.to_ascii_lowercase();
    match id.as_str() {
        "normal" => Ok(0),
        "reverse" => Ok(1),
        "alternate" => Ok(2),
        "alternate-reverse" => Ok(3),
        _ => Err(err(input)),
    }
}

fn parse_animation_directions<'i>(input: &mut Parser<'i>) -> Result<Vec<u8>, PErr> {
    input.parse_comma_separated(parse_animation_direction)
}

/// `none` 0, `forwards` 1, `backwards` 2, `both` 3.
fn parse_animation_fill<'i>(input: &mut Parser<'i>) -> Result<u8, PErr> {
    let id = input.expect_ident()?.to_ascii_lowercase();
    match id.as_str() {
        "none" => Ok(0),
        "forwards" => Ok(1),
        "backwards" => Ok(2),
        "both" => Ok(3),
        _ => Err(err(input)),
    }
}

fn parse_animation_fills<'i>(input: &mut Parser<'i>) -> Result<Vec<u8>, PErr> {
    input.parse_comma_separated(parse_animation_fill)
}

/// `running` 0, `paused` 1.
fn parse_play_state<'i>(input: &mut Parser<'i>) -> Result<u8, PErr> {
    let id = input.expect_ident()?.to_ascii_lowercase();
    match id.as_str() {
        "running" => Ok(0),
        "paused" => Ok(1),
        _ => Err(err(input)),
    }
}

fn parse_animation_play_states<'i>(input: &mut Parser<'i>) -> Result<Vec<u8>, PErr> {
    input.parse_comma_separated(parse_play_state)
}

/// `animation: <name> <duration> <timing> <delay> <count> <direction> <fill> <play-state>, …` in any order.
fn parse_animation_shorthand<'i>(input: &mut Parser<'i>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    use PropertyDeclaration as P;
    if try_ident(input, "none") && input.is_exhausted() {
        for d in [
            P::AnimationName(Vec::new()),
            P::AnimationDuration(vec![0.0]),
            P::AnimationTimingFunction(vec![Timing::EASE]),
            P::AnimationDelay(vec![0.0]),
            P::AnimationIterationCount(vec![1.0]),
            P::AnimationDirection(vec![0]),
            P::AnimationFillMode(vec![0]),
            P::AnimationPlayState(vec![0]),
        ] {
            out.push(d);
        }
        return Ok(());
    }
    struct One {
        name: Option<Arc<str>>,
        dur: f32,
        timing: Timing,
        delay: f32,
        count: f32,
        dir: u8,
        fill: u8,
        state: u8,
    }
    let items = input.parse_comma_separated(|i| {
        let mut one = One { name: None, dur: 0.0, timing: Timing::EASE, delay: 0.0, count: 1.0, dir: 0, fill: 0, state: 0 };
        let (mut got_dur, mut got_delay, mut got_timing, mut got_count) = (false, false, false, false);
        let (mut got_dir, mut got_fill, mut got_state) = (false, false, false);
        let mut any = false;
        while !i.is_exhausted() {
            if let Ok(t) = i.try_parse(parse_time) {
                if !got_dur {
                    if t < 0.0 {
                        return Err(err(i));
                    }
                    (one.dur, got_dur) = (t, true);
                } else if !got_delay {
                    (one.delay, got_delay) = (t, true);
                } else {
                    return Err(err(i));
                }
            } else if !got_timing && let Ok(t) = i.try_parse(parse_timing_function) {
                (one.timing, got_timing) = (t, true);
            } else if !got_count && let Ok(c) = i.try_parse(parse_iteration_count) {
                (one.count, got_count) = (c, true);
            } else if !got_dir && let Ok(d) = i.try_parse(parse_animation_direction) {
                (one.dir, got_dir) = (d, true);
            } else if !got_fill && let Ok(f) = i.try_parse(parse_animation_fill) {
                (one.fill, got_fill) = (f, true);
            } else if !got_state && let Ok(p) = i.try_parse(parse_play_state) {
                (one.state, got_state) = (p, true);
            } else if one.name.is_none() {
                let id = i.expect_ident()?.to_string();
                if matches!(id.to_ascii_lowercase().as_str(), "none" | "inherit" | "initial" | "unset" | "revert") {
                    return Err(err(i));
                }
                one.name = Some(Arc::from(id.as_str()));
            } else {
                return Err(err(i));
            }
            any = true;
        }
        if any { Ok(one) } else { Err(err(i)) }
    })?;
    // An entry without a name animates nothing, but keeps the lists in step.
    out.push(P::AnimationName(items.iter().map(|o| o.name.clone().unwrap_or_else(|| Arc::from(""))).collect()));
    out.push(P::AnimationDuration(items.iter().map(|o| o.dur).collect()));
    out.push(P::AnimationTimingFunction(items.iter().map(|o| o.timing).collect()));
    out.push(P::AnimationDelay(items.iter().map(|o| o.delay).collect()));
    out.push(P::AnimationIterationCount(items.iter().map(|o| o.count).collect()));
    out.push(P::AnimationDirection(items.iter().map(|o| o.dir).collect()));
    out.push(P::AnimationFillMode(items.iter().map(|o| o.fill).collect()));
    out.push(P::AnimationPlayState(items.iter().map(|o| o.state).collect()));
    Ok(())
}

/// `tab-size`: a number of space widths, 0 or more; larger than 1000 counts as 1000 (as in Chrome).
fn parse_tab_size<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    match *input.next()? {
        Token::Number { value, .. } if value >= 0.0 => Ok(value.min(1000.0)),
        _ => Err(err(input)),
    }
}

fn parse_opacity<'i>(input: &mut Parser<'i>) -> Result<f32, PErr> {
    let state = input.state();
    match input.next()?.clone() {
        Token::Number { value, .. } => Ok(value.clamp(0.0, 1.0)),
        Token::Percentage { unit_value, .. } => Ok(unit_value.clamp(0.0, 1.0)),
        Token::Function(_) => {
            input.reset(&state);
            crate::values::parse_number_or_math(input).map(|v| v.clamp(0.0, 1.0))
        }
        _ => Err(err(input)),
    }
}

fn parse_vertical_align<'i>(input: &mut Parser<'i>) -> Result<VerticalAlign, PErr> {
    if let Ok(v) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        Ok(match id.to_ascii_lowercase().as_str() {
            "baseline" => VerticalAlign::Baseline,
            "sub" => VerticalAlign::Sub,
            "super" => VerticalAlign::Super,
            "top" => VerticalAlign::Top,
            "text-top" => VerticalAlign::TextTop,
            "middle" | "-webkit-baseline-middle" => VerticalAlign::Middle,
            "bottom" => VerticalAlign::Bottom,
            "text-bottom" => VerticalAlign::TextBottom,
            _ => return Err(err(i)),
        })
    }) {
        return Ok(v);
    }
    parse_lp_any(input).map(VerticalAlign::Lp)
}

fn decoration_bit(id: &str) -> Option<u8> {
    match id.to_ascii_lowercase().as_str() {
        "underline" => Some(text_decoration::UNDERLINE),
        "overline" => Some(text_decoration::OVERLINE),
        "line-through" => Some(text_decoration::LINE_THROUGH),
        "blink" | "spelling-error" | "grammar-error" => Some(0),
        _ => None,
    }
}

/// Skips the arguments of the function token just consumed.
fn skip_block(input: &mut Parser<'_>) -> Result<(), PErr> {
    input.parse_nested_block(|i| {
        while i.next().is_ok() {}
        Ok::<_, PErr>(())
    })
}

/// The parts of a `background` shorthand: color, then one entry per layer for the lists.
struct BackgroundParts {
    color: Color,
    images: Vec<Option<Arc<str>>>,
    positions: Vec<[BgPos; 2]>,
    sizes: Vec<BgSize>,
    repeats: Vec<[bool; 2]>,
}

/// `background`: color, image, position / size and repeat are kept per layer; attachment, origin and clip
/// keywords are checked and dropped. Garbage (or a hack like `red\9`) is an error, so the earlier
/// declaration stays in place.
fn parse_background(input: &mut Parser<'_>) -> Result<BackgroundParts, PErr> {
    const DROPPED: &[&str] = &["scroll", "fixed", "local", "border-box", "padding-box", "content-box", "text"];
    const OTHER_IMAGES: &[&str] = &["-webkit-cross-fade", "-moz-element", "src"];
    let mut parts = BackgroundParts {
        color: Color::Rgba(Rgba::TRANSPARENT),
        images: Vec::new(),
        positions: Vec::new(),
        sizes: Vec::new(),
        repeats: Vec::new(),
    };
    loop {
        // One layer: its parts in any order, each at most once.
        let (mut image, mut pos, mut size, mut repeat) = (None, None, None, None);
        let mut color = None;
        let mut any = false;
        while !input.is_exhausted() {
            // `/ <size>` directly after the position.
            if pos.is_some() && size.is_none() && input.try_parse(|i| i.expect_delim('/')).is_ok() {
                size = Some(parse_bg_size_layer(input)?);
                any = true;
                continue;
            }
            if image.is_none() {
                if let Ok(i) = input.try_parse(parse_image_layer) {
                    image = Some(i);
                    any = true;
                    continue;
                }
                let skipped = input.try_parse(|i| match i.next()?.clone() {
                    Token::Function(ref f) if OTHER_IMAGES.iter().any(|k| f.eq_ignore_ascii_case(k)) => {
                        skip_block(i)
                    }
                    _ => Err(err(i)),
                });
                if skipped.is_ok() {
                    image = Some(None);
                    any = true;
                    continue;
                }
            }
            if color.is_none() {
                if let Ok(c) = input.try_parse(parse_color) {
                    color = Some(c);
                    any = true;
                    continue;
                }
            }
            if pos.is_none() {
                if let Ok(p) = input.try_parse(parse_position_pair) {
                    pos = Some(p);
                    any = true;
                    continue;
                }
            }
            if repeat.is_none() {
                if let Ok(r) = input.try_parse(parse_repeat_layer) {
                    repeat = Some(r);
                    any = true;
                    continue;
                }
            }
            if input.try_parse(|i| {
                let id = i.expect_ident()?.clone();
                if DROPPED.iter().any(|k| id.eq_ignore_ascii_case(k)) { Ok(()) } else { Err(err(i)) }
            })
            .is_ok()
            {
                any = true;
                continue;
            }
            break;
        }
        let at_comma = input.try_parse(|i| i.expect_comma()).is_ok();
        if !any || (!at_comma && !input.is_exhausted()) {
            return Err(err(input));
        }
        parts.images.push(image.flatten());
        parts.positions.push(pos.unwrap_or([
            BgPos { offset: LengthPercentage::Percent(0.0), far: false },
            BgPos { offset: LengthPercentage::Percent(0.0), far: false },
        ]));
        parts.sizes.push(size.unwrap_or(BgSize::Explicit(None, None)));
        parts.repeats.push(repeat.unwrap_or([true, true]));
        if at_comma {
            // Only the last layer may have a color.
            if color.is_some() {
                return Err(err(input));
            }
            continue;
        }
        if let Some(c) = color {
            parts.color = c;
        }
        return Ok(parts);
    }
}

/// `text-decoration`: line, style, color and thickness; the parts not given get their initial value.
fn parse_text_decoration(input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    let (mut bits, mut lines, mut none) = (0u8, false, false);
    let (mut style, mut color, mut thickness) = (None, None, None);
    while !input.is_exhausted() {
        if color.is_none() {
            if let Ok(c) = input.try_parse(parse_color) {
                color = Some(c);
                continue;
            }
        }
        if thickness.is_none() {
            if let Ok(t) = input.try_parse(parse_decoration_thickness) {
                thickness = Some(t);
                continue;
            }
        }
        match input.next()?.clone() {
            Token::Ident(ref id) if id.eq_ignore_ascii_case("none") => none = true,
            Token::Ident(ref id) if decoration_bit(id).is_some() => {
                bits |= decoration_bit(id).unwrap_or(0);
                lines = true;
            }
            Token::Ident(ref id) => style = Some(TextDecorationStyle::from_ident(id).ok_or_else(|| err(input))?),
            _ => return Err(err(input)),
        }
    }
    if none && lines {
        return Err(err(input));
    }
    out.extend([
        PropertyDeclaration::TextDecorationLine(if none { 0 } else { bits }),
        PropertyDeclaration::TextDecorationStyle(style.unwrap_or(TextDecorationStyle::Solid)),
        PropertyDeclaration::TextDecorationColor(color.unwrap_or(Color::CurrentColor)),
        PropertyDeclaration::TextDecorationThickness(thickness.unwrap_or(TextDecorationThickness::Auto)),
    ]);
    Ok(())
}

fn parse_text_decoration_line<'i>(input: &mut Parser<'i>) -> Result<u8, PErr> {
    if try_ident(input, "none") {
        return Ok(0);
    }
    let mut bits = 0u8;
    let mut any = false;
    while let Ok(b) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        decoration_bit(&id).ok_or_else(|| err(i))
    }) {
        bits |= b;
        any = true;
    }
    if any { Ok(bits) } else { Err(err(input)) }
}

fn parse_decoration_thickness<'i>(input: &mut Parser<'i>) -> Result<TextDecorationThickness, PErr> {
    if try_ident(input, "auto") {
        return Ok(TextDecorationThickness::Auto);
    }
    if try_ident(input, "from-font") {
        return Ok(TextDecorationThickness::FromFont);
    }
    Ok(TextDecorationThickness::Lp(parse_lp_nonneg(input)?))
}

fn parse_underline_offset<'i>(input: &mut Parser<'i>) -> Result<TextUnderlineOffset, PErr> {
    if try_ident(input, "auto") {
        return Ok(TextUnderlineOffset::Auto);
    }
    Ok(TextUnderlineOffset::Lp(parse_lp_any(input)?))
}

fn parse_column_count<'i>(input: &mut Parser<'i>) -> Result<u16, PErr> {
    if try_ident(input, "auto") {
        return Ok(0);
    }
    let n = input.expect_integer()?;
    if n < 1 {
        return Err(err(input));
    }
    Ok(n.min(100) as u16)
}

fn parse_column_width<'i>(input: &mut Parser<'i>) -> Result<Option<Length>, PErr> {
    if try_ident(input, "auto") {
        return Ok(None);
    }
    let l = parse_length(input)?;
    if l.to_px(&Context { font_size: 16.0, root_font_size: 16.0, viewport_w: 1280.0, viewport_h: 720.0, ch: 0.5, ex: 0.5 }) < 0.0 {
        return Err(err(input));
    }
    Ok(Some(l))
}

fn parse_line_clamp<'i>(input: &mut Parser<'i>) -> Result<u16, PErr> {
    if try_ident(input, "none") {
        return Ok(0);
    }
    let n = input.expect_integer()?;
    if n < 1 {
        return Err(err(input));
    }
    Ok(n.min(1000) as u16)
}

fn parse_quotes<'i>(input: &mut Parser<'i>) -> Result<Quotes, PErr> {
    let pair = |a: &str, b: &str| (Arc::<str>::from(a), Arc::<str>::from(b));
    if try_ident(input, "auto") {
        return Ok(Quotes::Pairs(vec![pair("\u{201c}", "\u{201d}")].into()));
    }
    if try_ident(input, "none") {
        return Ok(Quotes::None);
    }
    let mut pairs = Vec::new();
    while !input.is_exhausted() {
        let open = match input.next()? {
            Token::QuotedString(s) => Arc::<str>::from(s.as_ref()),
            _ => return Err(err(input)),
        };
        let close = match input.next()? {
            Token::QuotedString(s) => Arc::<str>::from(s.as_ref()),
            _ => return Err(err(input)),
        };
        pairs.push((open, close));
    }
    if pairs.is_empty() {
        return Err(err(input));
    }
    Ok(Quotes::Pairs(pairs.into()))
}

fn parse_content<'i>(input: &mut Parser<'i>) -> Result<Content, PErr> {
    if try_ident(input, "normal") {
        return Ok(Content::Normal);
    }
    if try_ident(input, "none") {
        return Ok(Content::None);
    }
    let mut items = Vec::new();
    while !input.is_exhausted() {
        let tok = input.next()?.clone();
        let item = match tok {
            Token::QuotedString(ref s) => ContentItem::Text(s.as_ref().into()),
            Token::UnquotedUrl(ref s) => ContentItem::Image(s.as_ref().into()),
            Token::Function(ref f) if f.eq_ignore_ascii_case("url") => {
                let url = input.parse_nested_block(|i| Ok::<_, PErr>(i.expect_string()?.as_ref().into()))?;
                ContentItem::Image(url)
            }
            // `content: "x" / "alternative text"`: the text for assistive technology does not draw.
            Token::Delim('/') if !items.is_empty() => {
                while input.next().is_ok() {}
                break;
            }
            Token::Ident(ref id) if id.eq_ignore_ascii_case("open-quote") => ContentItem::OpenQuote,
            Token::Ident(ref id) if id.eq_ignore_ascii_case("close-quote") => ContentItem::CloseQuote,
            Token::Ident(ref id) if id.eq_ignore_ascii_case("no-open-quote") || id.eq_ignore_ascii_case("no-close-quote") => {
                continue;
            }
            Token::Function(ref f) if f.eq_ignore_ascii_case("attr") => {
                let name = input.parse_nested_block(|i| {
                    let n = i.expect_ident()?.to_ascii_lowercase();
                    Ok::<_, PErr>(n)
                })?;
                ContentItem::Attr(LocalName::from(name))
            }
            Token::Function(ref f) if f.eq_ignore_ascii_case("counter") || f.eq_ignore_ascii_case("counters") => {
                let all = f.len() > "counter".len();
                input.parse_nested_block(|i| {
                    let n: Arc<str> = Arc::from(&*i.expect_ident()?.clone());
                    let between: Option<Arc<str>> = if all {
                        i.expect_comma()?;
                        Some(i.expect_string()?.as_ref().into())
                    } else {
                        None
                    };
                    let style = if i.try_parse(|i| i.expect_comma()).is_ok() {
                        CounterStyle::from_ident(i.expect_ident()?).ok_or_else(|| err(i))?
                    } else {
                        CounterStyle::Decimal
                    };
                    Ok::<_, PErr>(match between {
                        Some(between) => ContentItem::Counters(n, between, style),
                        None => ContentItem::Counter(n, style),
                    })
                })?
            }
            _ => return Err(err(input)),
        };
        items.push(item);
    }
    if items.is_empty() {
        return Err(err(input));
    }
    Ok(Content::Items(items.into()))
}

/// `counter-reset`, `counter-increment`, `counter-set`: names with an optional integer.
fn parse_font_variant_ligatures<'i>(input: &mut Parser<'i>) -> Result<LigatureVariant, PErr> {
    let mut v = LigatureVariant::default();
    let mut any = false;
    while !input.is_exhausted() {
        let id = input.expect_ident()?.to_ascii_lowercase();
        if !any && (id == "normal" || id == "none") {
            if !input.is_exhausted() {
                return Err(err(input));
            }
            return Ok(if id == "none" {
                LigatureVariant { common: -1, discretionary: -1, historical: -1, contextual: -1 }
            } else {
                LigatureVariant::default()
            });
        }
        match id.as_str() {
            "common-ligatures" => v.common = 1,
            "no-common-ligatures" => v.common = -1,
            "discretionary-ligatures" => v.discretionary = 1,
            "no-discretionary-ligatures" => v.discretionary = -1,
            "historical-ligatures" => v.historical = 1,
            "no-historical-ligatures" => v.historical = -1,
            "contextual" => v.contextual = 1,
            "no-contextual" => v.contextual = -1,
            _ => return Err(err(input)),
        }
        any = true;
    }
    if any { Ok(v) } else { Err(err(input)) }
}

fn parse_font_variant_numeric<'i>(input: &mut Parser<'i>) -> Result<NumericVariant, PErr> {
    let mut v = NumericVariant::default();
    let mut any = false;
    while !input.is_exhausted() {
        let id = input.expect_ident()?.to_ascii_lowercase();
        match id.as_str() {
            "normal" if !any => return Ok(NumericVariant::default()),
            "ordinal" => v.ordinal = true,
            "slashed-zero" => v.slashed_zero = true,
            "lining-nums" => v.lining = 1,
            "oldstyle-nums" => v.lining = -1,
            "proportional-nums" => v.proportional = 1,
            "tabular-nums" => v.proportional = -1,
            "diagonal-fractions" => v.fractions = 1,
            "stacked-fractions" => v.fractions = -1,
            _ => return Err(err(input)),
        }
        any = true;
    }
    if any { Ok(v) } else { Err(err(input)) }
}

fn parse_font_feature_settings<'i>(input: &mut Parser<'i>) -> Result<Vec<(Arc<str>, u32)>, PErr> {
    if try_ident(input, "normal") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    while !input.is_exhausted() {
        let tag = match input.next()? {
            Token::QuotedString(s) if s.len() == 4 && s.is_ascii() => s.clone(),
            _ => return Err(err(input)),
        };
        let value = input.try_parse(|i| i.expect_integer()).map(i64::from).unwrap_or(1).max(0) as u32;
        out.push((Arc::from(tag.as_ref()), value));
        let _ = input.try_parse(|i| i.expect_comma());
    }
    if out.is_empty() { Err(err(input)) } else { Ok(out) }
}

fn parse_counter_list<'i>(input: &mut Parser<'i>, initial: i64) -> Result<Vec<(Arc<str>, i64)>, PErr> {
    if try_ident(input, "none") {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    while !input.is_exhausted() {
        let name = input.expect_ident()?.clone();
        if matches!(
            name.to_ascii_lowercase().as_str(),
            "inherit" | "initial" | "unset" | "revert" | "revert-layer" | "default" | "none"
        ) {
            return Err(err(input));
        }
        let value = input.try_parse(|i| i.expect_integer()).map(i64::from).unwrap_or(initial);
        out.push((Arc::from(&*name), value));
    }
    if out.is_empty() {
        return Err(err(input));
    }
    Ok(out)
}

fn parse_counter_reset<'i>(input: &mut Parser<'i>) -> Result<Vec<(Arc<str>, i64)>, PErr> {
    parse_counter_list(input, 0)
}

fn parse_counter_increment<'i>(input: &mut Parser<'i>) -> Result<Vec<(Arc<str>, i64)>, PErr> {
    parse_counter_list(input, 1)
}

fn parse_counter_set<'i>(input: &mut Parser<'i>) -> Result<Vec<(Arc<str>, i64)>, PErr> {
    parse_counter_list(input, 0)
}

// ---------- shorthands ----------

/// Expands `n` (1–4) box values to top, right, bottom, left.
fn expand_box<T: Clone>(v: Vec<T>) -> Option<[T; 4]> {
    Some(match v.len() {
        1 => [v[0].clone(), v[0].clone(), v[0].clone(), v[0].clone()],
        2 => [v[0].clone(), v[1].clone(), v[0].clone(), v[1].clone()],
        3 => [v[0].clone(), v[1].clone(), v[2].clone(), v[1].clone()],
        4 => [v[0].clone(), v[1].clone(), v[2].clone(), v[3].clone()],
        _ => return None,
    })
}

/// `border-radius`: the horizontal radii of the corners and, after a slash, the vertical ones (else the same).
fn parse_radii(input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    let four = |input: &mut Parser<'_>| -> Result<[LengthPercentage; 4], PErr> {
        let mut v = vec![parse_lp_nonneg(input)?];
        while v.len() < 4 {
            let Ok(next) = input.try_parse(parse_lp_nonneg) else { break };
            v.push(next);
        }
        expand_box(v).ok_or_else(|| err(input))
    };
    let h = four(input)?;
    let v = if input.try_parse(|i| i.expect_delim('/')).is_ok() { four(input)? } else { h.clone() };
    for ((id, h), v) in ShorthandId::BorderRadius.longhands().iter().zip(h).zip(v) {
        out.push(retarget(PropertyDeclaration::BorderTopLeftRadius([h, v]), *id));
    }
    Ok(())
}

fn parse_box(shorthand: ShorthandId, input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    let ids = shorthand.longhands();
    let mut vals = Vec::new();
    while !input.is_exhausted() && vals.len() < 5 {
        vals.push(ids[0].parse_value(input)?);
    }
    let vals = expand_box(vals).ok_or_else(|| err(input))?;
    for (id, v) in ids.iter().zip(vals) {
        out.push(retarget(v, *id));
    }
    Ok(())
}

/// Moves a parsed value to a sibling longhand of the same type (e.g. MarginTop → MarginLeft).
fn retarget(d: PropertyDeclaration, id: LonghandId) -> PropertyDeclaration {
    use PropertyDeclaration as P;
    match d {
        P::MarginTop(v) | P::MarginRight(v) | P::MarginBottom(v) | P::MarginLeft(v) | P::Top(v) | P::Right(v)
        | P::Bottom(v) | P::Left(v) => match id {
            L::MarginTop => P::MarginTop(v),
            L::MarginRight => P::MarginRight(v),
            L::MarginBottom => P::MarginBottom(v),
            L::MarginLeft => P::MarginLeft(v),
            L::Top => P::Top(v),
            L::Right => P::Right(v),
            L::Bottom => P::Bottom(v),
            _ => P::Left(v),
        },
        P::PaddingTop(v) | P::PaddingRight(v) | P::PaddingBottom(v) | P::PaddingLeft(v) => match id {
            L::PaddingTop => P::PaddingTop(v),
            L::PaddingRight => P::PaddingRight(v),
            L::PaddingBottom => P::PaddingBottom(v),
            _ => P::PaddingLeft(v),
        },
        P::BorderTopWidth(v) | P::BorderRightWidth(v) | P::BorderBottomWidth(v) | P::BorderLeftWidth(v) => match id {
            L::BorderTopWidth => P::BorderTopWidth(v),
            L::BorderRightWidth => P::BorderRightWidth(v),
            L::BorderBottomWidth => P::BorderBottomWidth(v),
            _ => P::BorderLeftWidth(v),
        },
        P::BorderTopStyle(v) | P::BorderRightStyle(v) | P::BorderBottomStyle(v) | P::BorderLeftStyle(v) => match id {
            L::BorderTopStyle => P::BorderTopStyle(v),
            L::BorderRightStyle => P::BorderRightStyle(v),
            L::BorderBottomStyle => P::BorderBottomStyle(v),
            _ => P::BorderLeftStyle(v),
        },
        P::BorderTopColor(v) | P::BorderRightColor(v) | P::BorderBottomColor(v) | P::BorderLeftColor(v) => match id {
            L::BorderTopColor => P::BorderTopColor(v),
            L::BorderRightColor => P::BorderRightColor(v),
            L::BorderBottomColor => P::BorderBottomColor(v),
            _ => P::BorderLeftColor(v),
        },
        P::BorderTopLeftRadius(v) | P::BorderTopRightRadius(v) | P::BorderBottomRightRadius(v) | P::BorderBottomLeftRadius(v) => {
            match id {
                L::BorderTopLeftRadius => P::BorderTopLeftRadius(v),
                L::BorderTopRightRadius => P::BorderTopRightRadius(v),
                L::BorderBottomRightRadius => P::BorderBottomRightRadius(v),
                _ => P::BorderBottomLeftRadius(v),
            }
        }
        P::OverflowX(v) | P::OverflowY(v) => {
            if id == L::OverflowX { P::OverflowX(v) } else { P::OverflowY(v) }
        }
        other => other,
    }
}

/// `width || style || color` for border and border-<side>.
fn parse_border_parts(input: &mut Parser<'_>) -> Result<(Length, BorderStyle, Color), PErr> {
    let (mut w, mut s, mut c) = (None, None, None);
    while !input.is_exhausted() {
        if w.is_none() {
            if let Ok(v) = input.try_parse(parse_border_width) {
                w = Some(v);
                continue;
            }
        }
        if s.is_none() {
            if let Ok(v) = input.try_parse(BorderStyle::parse) {
                s = Some(v);
                continue;
            }
        }
        if c.is_none() {
            if let Ok(v) = input.try_parse(parse_color) {
                c = Some(v);
                continue;
            }
        }
        return Err(err(input));
    }
    if w.is_none() && s.is_none() && c.is_none() {
        return Err(err(input));
    }
    Ok((w.unwrap_or(Length::Px(3.0)), s.unwrap_or(BorderStyle::None), c.unwrap_or(Color::CurrentColor)))
}

fn parse_shorthand(s: ShorthandId, input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    use PropertyDeclaration as P;
    match s {
        ShorthandId::Margin
        | ShorthandId::Padding
        | ShorthandId::Inset
        | ShorthandId::BorderWidth
        | ShorthandId::BorderStyle
        | ShorthandId::BorderColor => parse_box(s, input, out),
        ShorthandId::BorderRadius => parse_radii(input, out),
        ShorthandId::Border => {
            let (w, st, c) = parse_border_parts(input)?;
            let ids = s.longhands();
            for id in &ids[0..4] {
                out.push(retarget(P::BorderTopWidth(w.clone()), *id));
            }
            for id in &ids[4..8] {
                out.push(retarget(P::BorderTopStyle(st), *id));
            }
            for id in &ids[8..12] {
                out.push(retarget(P::BorderTopColor(c), *id));
            }
            Ok(())
        }
        ShorthandId::BorderTop | ShorthandId::BorderRight | ShorthandId::BorderBottom | ShorthandId::BorderLeft => {
            let (w, st, c) = parse_border_parts(input)?;
            let ids = s.longhands();
            out.push(retarget(P::BorderTopWidth(w), ids[0]));
            out.push(retarget(P::BorderTopStyle(st), ids[1]));
            out.push(retarget(P::BorderTopColor(c), ids[2]));
            Ok(())
        }
        ShorthandId::Background => {
            let b = parse_background(input)?;
            out.push(P::BackgroundColor(b.color));
            out.push(P::BackgroundImage(b.images.into()));
            out.push(P::BackgroundPosition(b.positions));
            out.push(P::BackgroundSize(b.sizes));
            out.push(P::BackgroundRepeat(b.repeats));
            Ok(())
        }
        ShorthandId::Mask => {
            let b = parse_background(input)?;
            out.push(P::MaskImage(b.images.into()));
            out.push(P::MaskPosition(b.positions));
            out.push(P::MaskSize(b.sizes));
            out.push(P::MaskRepeat(b.repeats));
            Ok(())
        }
        ShorthandId::Font => parse_font_shorthand(input, out),
        ShorthandId::ListStyle => {
            let (mut ty, mut pos) = (None, None);
            let mut nones = 0;
            while !input.is_exhausted() {
                if try_ident(input, "none") {
                    nones += 1;
                    continue;
                }
                if pos.is_none() {
                    if let Ok(p) = input.try_parse(ListStylePosition::parse) {
                        pos = Some(p);
                        continue;
                    }
                }
                if let Ok(()) = input.try_parse(|i| {
                    let t = i.next()?.clone();
                    match t {
                        Token::UnquotedUrl(_) => Ok(()),
                        Token::Function(ref f) if f.eq_ignore_ascii_case("url") || f.to_ascii_lowercase().contains("gradient") => {
                            i.parse_nested_block(|i| {
                                while i.next().is_ok() {}
                                Ok::<_, PErr>(())
                            })
                        }
                        _ => Err(err(i)),
                    }
                }) {
                    continue;
                }
                if ty.is_none() {
                    ty = Some(parse_list_style_type(input)?);
                    continue;
                }
                return Err(err(input));
            }
            let ty = match (ty, nones) {
                (Some(t), _) => t,
                (None, n) if n > 0 => ListStyleType::None,
                (None, _) => ListStyleType::Disc,
            };
            out.push(P::ListStyleType(ty));
            out.push(P::ListStylePosition(pos.unwrap_or(ListStylePosition::Outside)));
            Ok(())
        }
        ShorthandId::Overflow => {
            let x = Overflow::parse(input)?;
            let y = input.try_parse(Overflow::parse).unwrap_or(x);
            out.push(P::OverflowX(x));
            out.push(P::OverflowY(y));
            Ok(())
        }
        ShorthandId::FontVariant => {
            let (mut caps, mut ligatures, mut numeric) = (None, None, None);
            while !input.is_exhausted() {
                if caps.is_none() {
                    if let Ok(v) = input.try_parse(FontVariantCaps::parse) {
                        caps = Some(v);
                        continue;
                    }
                }
                if numeric.is_none() {
                    if let Ok(v) = input.try_parse(parse_font_variant_numeric) {
                        numeric = Some(v);
                        continue;
                    }
                }
                if ligatures.is_none() {
                    if let Ok(v) = input.try_parse(parse_font_variant_ligatures) {
                        ligatures = Some(v);
                        continue;
                    }
                }
                return Err(err(input));
            }
            out.extend([
                P::FontVariantCaps(caps.unwrap_or(FontVariantCaps::Normal)),
                P::FontVariantLigatures(ligatures.unwrap_or_default()),
                P::FontVariantNumeric(numeric.unwrap_or_default()),
            ]);
            Ok(())
        }
        ShorthandId::TextDecoration => parse_text_decoration(input, out),
        ShorthandId::Transition => parse_transition_shorthand(input, out),
        ShorthandId::Animation => parse_animation_shorthand(input, out),
        ShorthandId::Outline => parse_outline_shorthand(input, out),
        ShorthandId::GridColumn | ShorthandId::GridRow | ShorthandId::GridArea => {
            // `a / b / c / d`; missing ones are `auto`, except that a missing end is `span 1` when the start is
            // `span`-less is the same as `auto`.
            // `grid-area: name`
            if s == ShorthandId::GridArea {
                if let Ok(name) = input.try_parse(|i| {
                    let id = i.expect_ident()?.clone();
                    if id.eq_ignore_ascii_case("auto") || id.eq_ignore_ascii_case("span") || !i.is_exhausted() {
                        return Err(err(i));
                    }
                    Ok(Arc::<str>::from(&*id))
                }) {
                    out.extend([
                        P::GridAreaName(Some(name)),
                        P::GridRowStart(GridLine::Auto),
                        P::GridColumnStart(GridLine::Auto),
                        P::GridRowEnd(GridLine::Auto),
                        P::GridColumnEnd(GridLine::Auto),
                    ]);
                    return Ok(());
                }
            }
            let mut lines = vec![parse_grid_line(input)?];
            while input.try_parse(|i| i.expect_delim('/')).is_ok() {
                lines.push(parse_grid_line(input)?);
            }
            let need = if s == ShorthandId::GridArea { 4 } else { 2 };
            if lines.len() > need {
                return Err(err(input));
            }
            lines.resize(need, GridLine::Auto);
            match s {
                ShorthandId::GridColumn => out.extend([P::GridColumnStart(lines[0]), P::GridColumnEnd(lines[1])]),
                ShorthandId::GridRow => out.extend([P::GridRowStart(lines[0]), P::GridRowEnd(lines[1])]),
                _ => out.extend([
                    P::GridAreaName(None),
                    P::GridRowStart(lines[0]),
                    P::GridColumnStart(lines[1]),
                    P::GridRowEnd(lines[2]),
                    P::GridColumnEnd(lines[3]),
                ]),
            }
            Ok(())
        }
        ShorthandId::Gap => {
            let row = parse_gap(input)?;
            let column = input.try_parse(parse_gap).unwrap_or_else(|_| row.clone());
            out.extend([P::RowGap(row), P::ColumnGap(column)]);
            Ok(())
        }
        ShorthandId::PlaceItems => {
            let a = parse_align_items(input)?;
            let j = input.try_parse(parse_align_items).unwrap_or(a);
            out.extend([P::AlignItems(a), P::JustifyItems(j)]);
            Ok(())
        }
        ShorthandId::PlaceSelf => {
            let a = parse_align_self(input)?;
            let j = input.try_parse(parse_align_self).unwrap_or(a);
            out.extend([P::AlignSelf(a), P::JustifySelf(j)]);
            Ok(())
        }
        ShorthandId::PlaceContent => {
            let a = parse_align_content(input)?;
            let j = input.try_parse(parse_justify_content).unwrap_or_else(|_| match a {
                AlignContent::Stretch => JustifyContent::FlexStart,
                AlignContent::FlexStart => JustifyContent::FlexStart,
                AlignContent::FlexEnd => JustifyContent::FlexEnd,
                AlignContent::Center => JustifyContent::Center,
                AlignContent::SpaceBetween => JustifyContent::SpaceBetween,
                AlignContent::SpaceAround => JustifyContent::SpaceAround,
                #[allow(unreachable_patterns)]
                _ => JustifyContent::FlexStart,
            });
            out.extend([P::AlignContent(a), P::JustifyContent(j)]);
            Ok(())
        }
        ShorthandId::Columns => {
            let (mut count, mut width) = (None, None);
            while !input.is_exhausted() {
                if count.is_none() {
                    if let Ok(c) = input.try_parse(parse_column_count) {
                        count = Some(c);
                        continue;
                    }
                }
                if width.is_none() {
                    if let Ok(w) = input.try_parse(parse_column_width) {
                        width = Some(w);
                        continue;
                    }
                }
                return Err(err(input));
            }
            if count.is_none() && width.is_none() {
                return Err(err(input));
            }
            out.extend([P::ColumnCount(count.unwrap_or(0)), P::ColumnWidth(width.unwrap_or(None))]);
            Ok(())
        }
        ShorthandId::FlexFlow => {
            let (mut dir, mut wrap) = (None, None);
            while !input.is_exhausted() {
                if let Ok(d) = input.try_parse(FlexDirection::parse) {
                    dir = Some(d);
                } else if let Ok(w) = input.try_parse(FlexWrap::parse) {
                    wrap = Some(w);
                } else {
                    return Err(err(input));
                }
            }
            out.push(P::FlexDirection(dir.unwrap_or(FlexDirection::Row)));
            out.push(P::FlexWrap(wrap.unwrap_or(FlexWrap::Nowrap)));
            Ok(())
        }
        ShorthandId::Flex => {
            // `none` | `auto` | [ <grow> <shrink>? || <basis> ]
            let pct0 = || Size::Lp(LengthPercentage::Percent(0.0));
            let (grow, shrink, basis) = if try_ident(input, "none") {
                (0.0, 0.0, Size::Auto)
            } else if try_ident(input, "initial") {
                (0.0, 1.0, Size::Auto)
            } else {
                let (mut grow, mut shrink, mut basis) = (None, None, None);
                while !input.is_exhausted() {
                    if let Ok(n) = input.try_parse(parse_nonneg_number) {
                        if grow.is_none() {
                            grow = Some(n);
                        } else if shrink.is_none() {
                            shrink = Some(n);
                        } else if n == 0.0 && basis.is_none() {
                            // A unitless 0 as the basis: `flex: 1 1 0`.
                            basis = Some(Size::Lp(LengthPercentage::Length(Length::Px(0.0))));
                        } else {
                            return Err(err(input));
                        }
                    } else if let Ok(b) = input.try_parse(parse_size) {
                        if basis.is_some() {
                            return Err(err(input));
                        }
                        basis = Some(b);
                    } else {
                        return Err(err(input));
                    }
                }
                if grow.is_none() && basis.is_none() {
                    return Err(err(input));
                }
                // What is left out is 1, and the basis 0% (CSS Flexbox 1 §7.1.1).
                (grow.unwrap_or(1.0), shrink.unwrap_or(1.0), basis.unwrap_or_else(pct0))
            };
            out.extend([P::FlexGrow(grow), P::FlexShrink(shrink), P::FlexBasis(basis)]);
            Ok(())
        }
    }
}

// ---------- background image / position / size / repeat ----------

/// `url(...)` (quoted or not) as its string, or any other image function (gradients, `image-set()`, …) as `None`.
fn parse_image_layer<'i>(input: &mut Parser<'i>) -> Result<Option<Arc<str>>, PErr> {
    if try_ident(input, "none") {
        return Ok(None);
    }
    let start = input.state();
    let tok = input.next()?.clone();
    match tok {
        Token::UnquotedUrl(u) => Ok(Some(Arc::from(&*u))),
        Token::Function(ref f) if f.eq_ignore_ascii_case("url") => {
            let u = input.parse_nested_block(|i| {
                let u = i.expect_string()?.to_string();
                // URL modifiers are ignored.
                while i.next().is_ok() {}
                Ok::<_, PErr>(u)
            })?;
            Ok(Some(Arc::from(u)))
        }
        Token::Function(ref f) => {
            let f = f.to_ascii_lowercase();
            let image_fn = f.ends_with("gradient")
                || matches!(f.as_str(), "image-set" | "-webkit-image-set" | "cross-fade" | "element" | "image" | "paint");
            if !image_fn {
                return Err(err(input));
            }
            input.parse_nested_block(|i| {
                while i.next().is_ok() {}
                Ok::<_, PErr>(())
            })?;
            // A gradient is kept as its text behind a marker; the cascade turns it into a `Gradient`.
            if matches!(f.trim_start_matches("-webkit-").trim_start_matches("repeating-"), "linear-gradient" | "radial-gradient" | "conic-gradient") {
                return Ok(Some(Arc::from(format!("{GRADIENT_MARK}{}", input.slice_from(start.position())).as_str())));
            }
            Ok(None)
        }
        _ => Err(err(input)),
    }
}

fn parse_background_image<'i>(input: &mut Parser<'i>) -> Result<Arc<[Option<Arc<str>>]>, PErr> {
    Ok(input.parse_comma_separated(parse_image_layer)?.into())
}

#[derive(Clone, Copy, PartialEq)]
enum PosKw {
    Center,
    Left,
    Right,
    Top,
    Bottom,
}

enum PosItem {
    Kw(PosKw),
    Lp(LengthPercentage),
}

fn parse_pos_item<'i>(input: &mut Parser<'i>) -> Result<PosItem, PErr> {
    if let Ok(kw) = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        match id.to_ascii_lowercase().as_str() {
            "center" => Ok(PosKw::Center),
            "left" => Ok(PosKw::Left),
            "right" => Ok(PosKw::Right),
            "top" => Ok(PosKw::Top),
            "bottom" => Ok(PosKw::Bottom),
            _ => Err(err(i)),
        }
    }) {
        return Ok(PosItem::Kw(kw));
    }
    parse_lp_any(input).map(PosItem::Lp)
}

fn kw_pos(kw: PosKw) -> BgPos {
    let pct = match kw {
        PosKw::Left | PosKw::Top => 0.0,
        PosKw::Center => 50.0,
        PosKw::Right | PosKw::Bottom => 100.0,
    };
    BgPos { offset: LengthPercentage::Percent(pct), far: false }
}

fn item_pos(item: PosItem) -> BgPos {
    match item {
        PosItem::Kw(kw) => kw_pos(kw),
        PosItem::Lp(l) => BgPos { offset: l, far: false },
    }
}

/// One `<position>`: 1 to 4 components, `[x, y]`.
fn parse_position_pair<'i>(input: &mut Parser<'i>) -> Result<[BgPos; 2], PErr> {
    use PosItem::{Kw, Lp};
    let mut items = Vec::new();
    while items.len() < 4 {
        match input.try_parse(parse_pos_item) {
            Ok(it) => items.push(it),
            Err(_) => break,
        }
    }
    let center = kw_pos(PosKw::Center);
    match items.len() {
        1 => {
            let it = items.pop().unwrap();
            if let Kw(PosKw::Top | PosKw::Bottom) = it {
                Ok([center, item_pos(it)])
            } else {
                Ok([item_pos(it), center])
            }
        }
        2 => {
            let b = items.pop().unwrap();
            let a = items.pop().unwrap();
            match (&a, &b) {
                (Kw(PosKw::Top | PosKw::Bottom), Kw(PosKw::Left | PosKw::Right | PosKw::Center)) => Ok([item_pos(b), item_pos(a)]),
                (Kw(PosKw::Top | PosKw::Bottom), _) => Err(err(input)),
                (Kw(PosKw::Center), Kw(PosKw::Left | PosKw::Right)) => Ok([item_pos(b), item_pos(a)]),
                (_, Kw(PosKw::Left | PosKw::Right)) => Err(err(input)),
                _ => Ok([item_pos(a), item_pos(b)]),
            }
        }
        3 | 4 => {
            // `<edge> <offset>? <edge> <offset>?`
            let n = items.len();
            let mut it = items.into_iter().peekable();
            let mut pairs: Vec<(PosKw, Option<LengthPercentage>)> = Vec::new();
            while let Some(first) = it.next() {
                let Kw(kw) = first else { return Err(err(input)) };
                let off = if let Some(Lp(_)) = it.peek() {
                    if kw == PosKw::Center {
                        return Err(err(input));
                    }
                    match it.next() {
                        Some(Lp(l)) => Some(l),
                        _ => None,
                    }
                } else {
                    None
                };
                pairs.push((kw, off));
            }
            if pairs.len() != 2 || n != 2 + pairs.iter().filter(|p| p.1.is_some()).count() {
                return Err(err(input));
            }
            let axis = |kw: PosKw| match kw {
                PosKw::Left | PosKw::Right => Some(true),
                PosKw::Top | PosKw::Bottom => Some(false),
                PosKw::Center => None,
            };
            let swap = match (axis(pairs[0].0), axis(pairs[1].0)) {
                (Some(a), Some(b)) if a == b => return Err(err(input)),
                (Some(true), _) | (_, Some(false)) => false,
                _ => true,
            };
            let conv = |(kw, off): (PosKw, Option<LengthPercentage>)| match off {
                Some(offset) => BgPos { offset, far: matches!(kw, PosKw::Right | PosKw::Bottom) },
                None => kw_pos(kw),
            };
            let mut it = pairs.into_iter().map(conv);
            let (p, q) = (it.next().unwrap(), it.next().unwrap());
            Ok(if swap { [q, p] } else { [p, q] })
        }
        _ => Err(err(input)),
    }
}

fn parse_background_position<'i>(input: &mut Parser<'i>) -> Result<Vec<[BgPos; 2]>, PErr> {
    input.parse_comma_separated(parse_position_pair)
}

fn parse_bg_size_layer<'i>(input: &mut Parser<'i>) -> Result<BgSize, PErr> {
    if try_ident(input, "cover") {
        return Ok(BgSize::Cover);
    }
    if try_ident(input, "contain") {
        return Ok(BgSize::Contain);
    }
    let side = |i: &mut Parser<'i>| -> Result<Option<LengthPercentage>, PErr> {
        if try_ident(i, "auto") { Ok(None) } else { parse_lp_nonneg(i).map(Some) }
    };
    let w = side(input)?;
    let h = input.try_parse(side).unwrap_or(None);
    Ok(BgSize::Explicit(w, h))
}

fn parse_background_size<'i>(input: &mut Parser<'i>) -> Result<Vec<BgSize>, PErr> {
    input.parse_comma_separated(parse_bg_size_layer)
}

fn parse_repeat_layer<'i>(input: &mut Parser<'i>) -> Result<[bool; 2], PErr> {
    if try_ident(input, "repeat-x") {
        return Ok([true, false]);
    }
    if try_ident(input, "repeat-y") {
        return Ok([false, true]);
    }
    // `repeat`, `space` and `round` repeat (spacing and rounding are not applied); `no-repeat` does not.
    let one = |i: &mut Parser<'i>| -> Result<bool, PErr> {
        let id = i.expect_ident()?.clone();
        match id.to_ascii_lowercase().as_str() {
            "repeat" | "space" | "round" => Ok(true),
            "no-repeat" => Ok(false),
            _ => Err(err(i)),
        }
    };
    let x = one(input)?;
    let y = input.try_parse(one).unwrap_or(x);
    Ok([x, y])
}

fn parse_background_repeat<'i>(input: &mut Parser<'i>) -> Result<Vec<[bool; 2]>, PErr> {
    input.parse_comma_separated(parse_repeat_layer)
}

fn parse_font_shorthand(input: &mut Parser<'_>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    use PropertyDeclaration as P;
    let system = input.try_parse(|i| {
        let id = i.expect_ident()?.clone();
        let sys = ["caption", "icon", "menu", "message-box", "small-caption", "status-bar"];
        if sys.iter().any(|k| id.eq_ignore_ascii_case(k)) { Ok(()) } else { Err(err(i)) }
    });
    if system.is_ok() {
        out.extend([
            P::FontStyle(FontStyle::Normal),
            P::FontWeight(FontWeight::Absolute(400)),
            P::FontSize(FontSize::Lp(LengthPercentage::Length(Length::Px(16.0)))),
            P::LineHeight(LineHeight::Normal),
            P::FontVariantCaps(FontVariantCaps::Normal),
            P::FontFamily(vec![FontFamily::Generic(GenericFamily::Serif)].into()),
        ]);
        return Ok(());
    }
    let (mut style, mut weight, mut caps) = (None, None, FontVariantCaps::Normal);
    for _ in 0..4 {
        if try_ident(input, "normal") {
            continue;
        }
        if style.is_none() {
            if let Ok(s) = input.try_parse(parse_font_style) {
                style = Some(s);
                continue;
            }
        }
        if weight.is_none() {
            if let Ok(w) = input.try_parse(parse_font_weight) {
                weight = Some(w);
                continue;
            }
        }
        if caps == FontVariantCaps::Normal && try_ident(input, "small-caps") {
            caps = FontVariantCaps::SmallCaps;
            continue;
        }
        // font-stretch keywords are accepted and ignored.
        let ignored = input.try_parse(|i| {
            let id = i.expect_ident()?.clone();
            let kws = [
                "ultra-condensed",
                "extra-condensed",
                "condensed",
                "semi-condensed",
                "semi-expanded",
                "expanded",
                "extra-expanded",
                "ultra-expanded",
            ];
            if kws.iter().any(|k| id.eq_ignore_ascii_case(k)) { Ok(()) } else { Err(err(i)) }
        });
        if ignored.is_ok() {
            continue;
        }
        break;
    }
    let size = parse_font_size(input)?;
    let line_height = if input.try_parse(|i| i.expect_delim('/')).is_ok() { parse_line_height(input)? } else { LineHeight::Normal };
    let family = parse_font_family(input)?;
    out.extend([
        P::FontStyle(style.unwrap_or(FontStyle::Normal)),
        P::FontWeight(weight.unwrap_or(FontWeight::Absolute(400))),
        P::FontSize(size),
        P::LineHeight(line_height),
        P::FontVariantCaps(caps),
        P::FontFamily(family),
    ]);
    Ok(())
}

/// `aspect-ratio` as written: `auto` or a width/height ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AspectRatio {
    Auto,
    /// Width divided by height, always > 0.
    Ratio(f32),
}

fn parse_aspect_ratio<'i>(input: &mut Parser<'i>) -> Result<AspectRatio, PErr> {
    let auto = try_ident(input, "auto");
    // `auto <ratio>`: the ratio is only a hint for boxes without a natural one; not used yet.
    if auto && !input.is_exhausted() {
        input.expect_number()?;
        if input.try_parse(|i| i.expect_delim('/')).is_ok() {
            input.expect_number()?;
        }
        return Ok(AspectRatio::Auto);
    }
    let num = input.try_parse(|i| match i.next()?.clone() {
        Token::Number { value, .. } if value > 0.0 && value.is_finite() => Ok(value),
        _ => Err(err(i)),
    });
    let Ok(num) = num else {
        return if auto { Ok(AspectRatio::Auto) } else { Err(err(input)) };
    };
    let den = if input.try_parse(|i| i.expect_delim('/')).is_ok() {
        match input.next()?.clone() {
            Token::Number { value, .. } if value > 0.0 && value.is_finite() => value,
            _ => return Err(err(input)),
        }
    } else {
        1.0
    };
    Ok(AspectRatio::Ratio(num / den))
}

fn parse_outline_style<'i>(input: &mut Parser<'i>) -> Result<BorderStyle, PErr> {
    // `auto` is Chrome's focus ring: painted as a solid line in the given color.
    if try_ident(input, "auto") {
        return Ok(BorderStyle::Solid);
    }
    BorderStyle::parse(input)
}

fn parse_outline_color<'i>(input: &mut Parser<'i>) -> Result<Color, PErr> {
    if try_ident(input, "invert") || try_ident(input, "auto") {
        return Ok(Color::CurrentColor);
    }
    parse_color(input)
}

/// A `cursor` value: keyword layers, custom images (`url(…)`) skipped; the last keyword counts.
fn parse_cursor<'i>(input: &mut Parser<'i>) -> Result<Cursor, PErr> {
    let mut found = None;
    while !input.is_exhausted() {
        if let Ok(c) = input.try_parse(Cursor::parse) {
            found = Some(c);
            continue;
        }
        input.try_parse(|i| {
            let t = i.next()?.clone();
            match t {
                Token::UnquotedUrl(_) => Ok(()),
                // The comma between fallback layers: the next layer follows.
                Token::Comma => Ok(()),
                Token::Function(ref f) if f.eq_ignore_ascii_case("url") => {
                    i.parse_nested_block(|i| {
                        while i.next().is_ok() {}
                        Ok::<_, PErr>(())
                    })
                }
                _ => Err(err(i)),
            }
        })?;
        // A number after the URL is the hot spot (`4 12`).
        while input.try_parse(|i| i.expect_number()).is_ok() {}
    }
    found.ok_or_else(|| err(input))
}

/// `outline: <width> || <style> || <color>`.
fn parse_outline_shorthand<'i>(input: &mut Parser<'i>, out: &mut Vec<PropertyDeclaration>) -> Result<(), PErr> {
    use PropertyDeclaration as P;
    let (mut w, mut st, mut c) = (None, None, None);
    while !input.is_exhausted() {
        if w.is_none() && let Ok(v) = input.try_parse(parse_border_width) {
            w = Some(v);
            continue;
        }
        if st.is_none() && let Ok(v) = input.try_parse(parse_outline_style) {
            st = Some(v);
            continue;
        }
        if c.is_none() && let Ok(v) = input.try_parse(parse_outline_color) {
            c = Some(v);
            continue;
        }
        return Err(err(input));
    }
    out.push(P::OutlineWidth(w.unwrap_or(Length::Px(3.0))));
    out.push(P::OutlineStyle(st.unwrap_or(BorderStyle::None)));
    out.push(P::OutlineColor(c.unwrap_or(Color::CurrentColor)));
    Ok(())
}

/// One `box-shadow` as written.
#[derive(Clone, Debug, PartialEq)]
pub struct ShadowSpec {
    pub inset: bool,
    pub x: Length,
    pub y: Length,
    pub blur: Length,
    pub spread: Length,
    /// `None`: `currentcolor`.
    pub color: Option<Color>,
}

fn parse_box_shadow<'i>(input: &mut Parser<'i>) -> Result<Arc<[ShadowSpec]>, PErr> {
    if input.try_parse(|i| i.expect_ident_matching("none")).is_ok() {
        return Ok(Arc::from(Vec::new()));
    }
    let list = input.parse_comma_separated(|i| {
        let (mut inset, mut lens, mut color) = (false, Vec::<Length>::new(), None);
        loop {
            if !inset && i.try_parse(|i| i.expect_ident_matching("inset")).is_ok() {
                inset = true;
            } else if lens.len() < 4 && let Ok(l) = i.try_parse(parse_length) {
                lens.push(l);
            } else if color.is_none() && let Ok(c) = i.try_parse(parse_color) {
                color = Some(c);
            } else {
                break;
            }
        }
        if lens.len() < 2 {
            return Err(err(i));
        }
        let zero = Length::Px(0.0);
        let at = |i: usize| lens.get(i).cloned().unwrap_or(zero.clone());
        Ok(ShadowSpec { inset, x: at(0), y: at(1), blur: at(2), spread: at(3), color })
    })?;
    Ok(list.into())
}

/// Starts the text of a gradient inside an image layer list (a URL never starts with it).
pub const GRADIENT_MARK: char = '\u{0}';

#[cfg(test)]
mod name_lookup_tests {
    use super::*;

    #[test]
    fn every_property_name_finds_itself_in_any_case_and_aliases_work() {
        for id in LonghandId::ALL.iter().copied() {
            assert_eq!(LonghandId::from_name(id.name()), Some(id), "{}", id.name());
            assert_eq!(LonghandId::from_name(&id.name().to_ascii_uppercase()), Some(id));
        }
        for s in ShorthandId::ALL.iter().copied() {
            assert_eq!(ShorthandId::from_name(s.name()), Some(s), "{}", s.name());
        }
        assert_eq!(LonghandId::from_name("-webkit-transform"), LonghandId::from_name("transform"));
        assert_eq!(LonghandId::from_name("word-wrap"), LonghandId::from_name("overflow-wrap"));
        assert_eq!(LonghandId::from_name("-WebKit-Filter"), LonghandId::from_name("filter"));
        assert!(LonghandId::from_name("transform").is_some());
        assert_eq!(LonghandId::from_name("not-a-property"), None);
        assert_eq!(ShorthandId::from_name("-webkit-mask"), ShorthandId::from_name("mask"));
    }
}
