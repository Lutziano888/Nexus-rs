//! Nexus CSS: values, properties, selectors, cascade.

mod declarations;
mod properties;
mod selectors;
mod values;

pub use declarations::{parse_declaration_block, Declaration, DeclarationBlock};
pub use properties::{
    text_decoration, BorderStyle, BoxSizing, Clear, Content, ContentItem, CssWideKeyword, Display, Float, FontFamily,
    FontSize, FontStyle, FontWeight, GenericFamily, LineHeight, ListStylePosition, ListStyleType, LonghandId, MaxSize,
    Overflow, Position, PropertyDeclaration, ShorthandId, Size, TextAlign, TextTransform, UnparsedValue, VerticalAlign,
    Visibility, WhiteSpace, ZIndex,
};
pub use selectors::{matches, parse_selector_list, PseudoElement, RuleKey, Selector, SelectorList};
pub use values::{
    parse_color, parse_length, parse_length_percentage, AllowNegative, Calc, CalcSum, Color, Context, Length,
    LengthPercentage, PErr, Rgba, F32, LP,
};
