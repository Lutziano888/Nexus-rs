//! Nexus paint: the display list (what to paint, in CSS px and document coordinates) and the
//! rasterizer that paints it into a band of device rows.

mod border;
mod build;
mod frame;
mod hit;
mod list;
mod path;
mod raster;
mod text;

pub use build::build_display_list;
pub use frame::{device_scroll, Frame, FrameStats};
pub use hit::{element_top, hit_test};
pub use list::{Deco, DisplayList, Item, PlacedGlyph, Radii};
pub use raster::{render, snap, RenderStats};
