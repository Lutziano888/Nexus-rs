//! Clips of boxes with `overflow` other than `visible`: which box clips, to what, and which clips apply to a box.

use nexus_css::{Overflow, Position};
use nexus_layout::{BoxId, BoxTree, Children, ItemKind, Rect};

use crate::build::radii;
use crate::image::inset;
use crate::list::{clamp_len, Radii};

/// The clip of box `id` (padding box, inner radii) if it clips: `overflow` other than `visible` and not the root
/// or the box in it (their `overflow` belongs to the viewport).
pub(crate) fn clip_of(tree: &BoxTree, parents: &[Option<BoxId>], id: BoxId) -> Option<(Rect, Radii)> {
    let b = tree.get(id);
    let r = &b.style.reset;
    if (r.overflow_x == Overflow::Visible && r.overflow_y == Overflow::Visible)
        || Some(id) == tree.root
        || parents.get(id.0 as usize).copied().flatten() == tree.root
    {
        return None;
    }
    let rect = b.geo.border_box();
    let border = b.geo.border;
    let radii = inset(radii(&b.style, rect.width, rect.height, [true; 4]), border);
    let padding = Rect {
        x: rect.x + border[3],
        y: rect.y + border[0],
        width: clamp_len(rect.width - border[1] - border[3]).max(0.0),
        height: clamp_len(rect.height - border[0] - border[2]).max(0.0),
    };
    Some((padding, radii))
}


/// The clips of the boxes box `id` is contained in, outermost first: its containing block, that one's, and so on.
/// For `absolute` that is the nearest positioned or transformed ancestor, for `fixed` the nearest transformed
/// one, else the parent.
pub(crate) fn containing_clips(tree: &BoxTree, parents: &[Option<BoxId>], id: BoxId) -> Vec<(Rect, Radii)> {
    let mut clips = Vec::new();
    let mut at = id;
    for _ in 0..64 {
        let position = tree.get(at).style.reset.position;
        let mut up = parents.get(at.0 as usize).copied().flatten();
        if matches!(position, Position::Absolute | Position::Fixed) {
            while let Some(p) = up {
                let r = &tree.get(p).style.reset;
                if r.transformed || (position == Position::Absolute && r.position != Position::Static) {
                    break;
                }
                up = parents.get(p.0 as usize).copied().flatten();
            }
        }
        let Some(cb) = up else { break };
        if let Some(c) = clip_of(tree, parents, cb) {
            clips.push(c);
        }
        // An anchored box moves as a whole: what is outside it does not clip it.
        if tree.get(cb).anchor.is_some() {
            break;
        }
        at = cb;
    }
    clips.reverse();
    clips
}

/// Per box: the box it is in; `None` for the root and for boxes that are in none (a marker belongs to its list item).
/// Whether the point (`x`, `y`) is inside `rect` rounded by `radii`.
pub(crate) fn clip_contains(rect: Rect, radii: Radii, x: f32, y: f32) -> bool {
    if !(x >= rect.x && x < rect.x + rect.width && y >= rect.y && y < rect.y + rect.height) {
        return false;
    }
    let [tl, tr, br, bl] = radii.0;
    // (radii, center of the corner's ellipse, whether the point is in the corner's square)
    let corners = [
        (tl, (rect.x + tl[0], rect.y + tl[1]), x < rect.x + tl[0] && y < rect.y + tl[1]),
        (tr, (rect.x + rect.width - tr[0], rect.y + tr[1]), x >= rect.x + rect.width - tr[0] && y < rect.y + tr[1]),
        (br, (rect.x + rect.width - br[0], rect.y + rect.height - br[1]), x >= rect.x + rect.width - br[0] && y >= rect.y + rect.height - br[1]),
        (bl, (rect.x + bl[0], rect.y + rect.height - bl[1]), x < rect.x + bl[0] && y >= rect.y + rect.height - bl[1]),
    ];
    corners.iter().all(|(r, (cx, cy), inside)| {
        !*inside || r[0] <= 0.0 || r[1] <= 0.0 || ((x - cx) / r[0]).powi(2) + ((y - cy) / r[1]).powi(2) <= 1.0
    })
}

pub(crate) fn parents(tree: &BoxTree) -> Vec<Option<BoxId>> {
    let mut out = vec![None; tree.boxes.len()];
    for (i, b) in tree.boxes.iter().enumerate() {
        let id = BoxId(i as u32);
        let mut kids: Vec<BoxId> = Vec::new();
        match &b.children {
            Children::Empty => {}
            Children::Blocks(list) => kids.extend(list),
            Children::Inline(c) => {
                if let Some(ifc) = tree.inlines.get(*c as usize) {
                    kids.extend(ifc.items.iter().filter_map(|item| match item.kind {
                        ItemKind::Atomic(k) | ItemKind::Float(k) | ItemKind::OutOfFlow(k) => Some(k),
                        _ => None,
                    }));
                }
            }
        }
        kids.extend(b.marker);
        for k in kids {
            if let Some(slot) = out.get_mut(k.0 as usize) {
                *slot = Some(id);
            }
        }
    }
    out
}
