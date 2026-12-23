//! Images in the display list: what the builder asks to know about them, and the geometry of background tiles
//! and of `object-fit`.

use std::sync::Arc;

use nexus_css::{BgSizeC, ObjectFit, LP};
use nexus_image::{Bitmap, DecodedCache};

use crate::list::Radii;

/// What the display list builder knows about decoded images.
pub trait ImageLookup {
    /// Key and pixel size of the background image `url` as written in the style; `None`: not (yet) known.
    fn background(&self, url: &str) -> Option<(Arc<str>, u32, u32)>;

    /// What the controls of the `<video>` or `<audio>` element `node` show; `None`: nothing is known (not loaded).
    fn media(&self, _node: nexus_dom::NodeId) -> Option<crate::media::MediaView> {
        None
    }

    /// What the `<iframe>` `node` shows, with its top left corner at the origin; `None`: nothing (yet).
    fn frame(&self, _node: nexus_dom::NodeId) -> Option<Arc<crate::DisplayList>> {
        None
    }
}

/// No images: every background image is unknown.
pub struct NoImages;

impl ImageLookup for NoImages {
    fn background(&self, _url: &str) -> Option<(Arc<str>, u32, u32)> {
        None
    }
}

/// What the rasterizer paints [`crate::Item::Image`]s from: decoded bitmaps by key.
pub trait Bitmaps {
    /// The bitmap of `key`; `None`: not decoded (the image paints nothing).
    fn bitmap(&self, key: &str) -> Option<&Bitmap>;
}

impl Bitmaps for NoImages {
    fn bitmap(&self, _key: &str) -> Option<&Bitmap> {
        None
    }
}

impl Bitmaps for DecodedCache {
    /// Marks the entry as used.
    fn bitmap(&self, key: &str) -> Option<&Bitmap> {
        self.get(key)
    }
}

/// A size that can be used: finite and above 0.
fn usable(v: f32) -> bool {
    v.is_finite() && v > 0.0
}

/// The size of one copy of an image of natural size `nat` for `background-size` `size` in a padding box `area`.
/// (0, 0) for an image or box without area.
pub(crate) fn tile_size(size: BgSizeC, nat: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    if !usable(nat.0) || !usable(nat.1) {
        return (0.0, 0.0);
    }
    let fit = |pick: fn(f32, f32) -> f32| {
        if !usable(area.0) || !usable(area.1) {
            return (0.0, 0.0);
        }
        let k = pick(area.0 / nat.0, area.1 / nat.1);
        (nat.0 * k, nat.1 * k)
    };
    match size {
        BgSizeC::Cover => fit(f32::max),
        BgSizeC::Contain => fit(f32::min),
        BgSizeC::Explicit(w, h) => {
            let w = w.map(|v| v.resolve(area.0).max(0.0));
            let h = h.map(|v| v.resolve(area.1).max(0.0));
            match (w, h) {
                (None, None) => nat,
                (Some(w), None) => (w, w * nat.1 / nat.0),
                (None, Some(h)) => (h * nat.0 / nat.1, h),
                (Some(w), Some(h)) => (w, h),
            }
        }
    }
}

/// The top left corner of a `tile`-sized image positioned by `pos` in `area` (x, y, width, height).
pub(crate) fn place(pos: [LP; 2], area: (f32, f32, f32, f32), tile: (f32, f32)) -> (f32, f32) {
    (area.0 + pos[0].resolve(area.2 - tile.0), area.1 + pos[1].resolve(area.3 - tile.1))
}

/// The size of an `<img>` of natural size `nat` in a content box of `area` with `object-fit` `fit`.
pub(crate) fn object_size(fit: ObjectFit, nat: (f32, f32), area: (f32, f32)) -> (f32, f32) {
    if !usable(nat.0) || !usable(nat.1) {
        return (0.0, 0.0);
    }
    let contain = || {
        let k = (area.0 / nat.0).min(area.1 / nat.1);
        (nat.0 * k, nat.1 * k)
    };
    match fit {
        ObjectFit::Fill => area,
        ObjectFit::Contain => contain(),
        ObjectFit::Cover => {
            let k = (area.0 / nat.0).max(area.1 / nat.1);
            (nat.0 * k, nat.1 * k)
        }
        ObjectFit::None => nat,
        ObjectFit::ScaleDown => {
            let c = contain();
            if c.0 < nat.0 { c } else { nat }
        }
    }
}

/// The corner radii of a box with `radii` inset by `d` (top, right, bottom, left): each axis shrinks by the inset
/// of its side, at least to 0.
pub(crate) fn inset(radii: Radii, d: [f32; 4]) -> Radii {
    let [t, r, b, l] = d;
    let sides = [(l, t), (r, t), (r, b), (l, b)];
    Radii(std::array::from_fn(|i| [(radii.0[i][0] - sides[i].0).max(0.0), (radii.0[i][1] - sides[i].1).max(0.0)]))
}
