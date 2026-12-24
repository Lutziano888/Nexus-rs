//! Nexus paint: the display list (what to paint, in CSS px and document coordinates) and the
//! rasterizer that paints it into a band of device rows.

mod bands;
mod border;
pub mod canvas;
mod changes;
mod clip;
mod effects;
mod build;
mod frame;
mod hit;
mod image;
mod list;
mod media;
mod path;
mod raster;
mod scale;
mod text;
mod video;

pub use build::{build_display_list, build_display_list_with};
pub use frame::{device_scroll, paint_over, save_window, Frame, FrameStats};
pub use hit::{element_top, inline_rects, hit_test, hit_test_scrolled};
pub use image::{Bitmaps, ImageLookup, NoImages};
pub use media::{bar as media_bar, hit as media_hit, Bar as MediaBar, Hit as MediaHit, MediaView, BAR_HEIGHT as MEDIA_BAR_HEIGHT};
pub use list::{Clip, Effects, Deco, DecoStyle, DisplayList, Item, Overlay, PlacedGlyph, Radii};
pub use raster::{render, render_with, snap, RenderStats};
pub use video::{Before, VideoCut, VideoPicture, VideoPlace};
