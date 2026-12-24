//! Nexus CSS: values, properties, selectors, cascade.

mod bloom;
mod cascade;
mod color;
mod gradient;
mod computed;
mod counters;
mod declarations;
mod font_units;
pub mod hash;
mod hints;
mod interner;
mod media;
mod properties;
mod selectors;
mod stylesheet;
mod table;
mod ua;
mod values;

pub use gradient::{parse_gradient_text, Gradient, GradientKind, LinearDir, RadialSize, Stop};
pub use table::StyleTable;
pub use cascade::{apply_declarations, compute_styles_in, compute_styles_indexed, has_changed_nodes, RuleIndex, Scopes, dirty_for_changes, recompute_changed, gone_nodes, StyleMemory, StyleShot, recompute_styles, state_changed_nodes, state_changed_since, Interaction, compute_styles, compute_styles_with, StyleMap};
pub use computed::{transform_matrix, ClipShapeC, FilterOpC, AnimationC, Timing, TransformOpC, ShadowC, TrackBoundC, TrackEntryC, TrackSizeC, 
    bg_layer, font_features, BgSizeC, ComputedStyle, ContentC, ContentPart, CustomProps, DecoThicknessC, InheritedStyle, LineHeightC, MaxSizeC,
    ResetStyle, SizeC, UnderlineOffsetC, VerticalAlignC,
};
pub use counters::{list_start, parse_integer};
pub use declarations::{parse_declaration_block, Declaration, DeclarationBlock};
pub use font_units::{FontMeasure, FontUnits};
pub use hints::parse_legacy_color;
pub use properties::{BlendMode, ClipShape, FilterFn, GRADIENT_MARK, 
    text_decoration, format_counter, BgPos, BgSize, BorderCollapse, BorderStyle, BoxSizing, Clear, Content, ContentItem, CounterStyle,
    CssWideKeyword, Display, Float, FontFamily, FontVariantCaps, LigatureVariant, NumericVariant,
    FontSize, FontStyle, FontWeight, GenericFamily, LineHeight, ListStylePosition, ListStyleType, LonghandId, MaxSize,
    ObjectFit, Overflow, TransformOp, Position, PropertyDeclaration, ShadowSpec, ShorthandId, Size, TextAlign, TextDecorationThickness, TextTransform, UnparsedValue, VerticalAlign,
    GridAutoFlow, GridLine, RepeatCount, TrackBound, TrackEntry, TrackSize, AlignContent, AlignItems, AlignSelf, FlexDirection, FlexWrap, Hyphens, JustifyContent, OverflowWrap, TableLayout, TextDecorationStyle, TextOverflow, TextWrap, Visibility, WhiteSpace, WordBreak, ZIndex,
    AccentColor, Appearance, AspectRatio, CaretColor, SvgFill, ColorScheme, Cursor, PointerEvents, UserSelect,
};
pub use media::{supports_condition, parse_media_query_list, Device, MediaQueryList};
pub use selectors::{matches, matches_in, parse_selector_list, MatchContext, PseudoElement, RuleKey, Reach, Selector, SelectorList};
pub use stylesheet::{Keyframes, parse_stylesheet, CssRule, FontDisplay, FontFace, FontSource, Origin, StyleRule, Stylesheet};
pub use ua::{ua_quirks_stylesheet, ua_stylesheet};
pub use values::{
    parse_color, parse_length, parse_length_percentage, AllowNegative, Calc, CalcSum, Color, Context, Length,
    Ink, LengthPercentage, PErr, Rgba, F32, LP,
};
pub use color::{DARK_CANVAS, DARK_CANVAS_TEXT};
