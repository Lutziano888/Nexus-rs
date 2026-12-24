//! Where two display lists paint differently: what a frame that shows the one has to paint again for the other.
//!
//! Pages get new pictures and texts all the time, mostly where nobody looks. The items of both lists are walked side by
//! side; where they differ, the walk looks for the next place where they agree again. What lies between has come, gone
//! or changed, and its rows are painted again. Which items are paired is only a matter of how much that is: every item
//! without an equal partner counts, whatever partner it could have had.

use nexus_layout::Rect;

use crate::list::{DisplayList, Item, PlacedGlyph};

/// So many equal items in a row are taken for the place where the lists agree again.
const AGREE: usize = 3;
/// How far that place is looked for, in items of both lists together.
const LOOK: usize = 48;
/// Stretches of rows closer than this (CSS px) are painted as one.
const NEAR: f32 = 8.0;

/// A group both lists have around the place of the walk.
struct Group {
    /// Its first and its last item in the list before and in the list now.
    before: (usize, usize),
    now: (usize, usize),
    transform: bool,
}

struct Walk<'a> {
    before: &'a DisplayList,
    now: &'a DisplayList,
    groups: Vec<Group>,
    rows: Vec<(f32, f32)>,
}

/// The rows (document px, from and to; apart from each other, from top to bottom) in which `now` paints its items
/// differently than `before` did; `None` when that cannot be told apart from everything.
pub(crate) fn rows(before: &DisplayList, now: &DisplayList) -> Option<Vec<(f32, f32)>> {
    if !sound(before) || !sound(now) {
        return None;
    }
    let mut walk = Walk { before, now, groups: Vec::new(), rows: Vec::new() };
    walk.all()?;
    let mut rows = walk.rows;
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.dedup_by(|next, last| {
        let near = next.0 <= last.1 + NEAR;
        if near {
            last.1 = last.1.max(next.1);
        }
        near
    });
    Some(rows)
}

impl Walk<'_> {
    fn all(&mut self) -> Option<()> {
        let (mut i, mut j) = (0, 0);
        while i < self.before.items.len() || j < self.now.items.len() {
            // Not beyond the group both lists are in: it ends in both at once.
            let ends = self.ends();
            if (i, j) != ends && (i == ends.0) == (j == ends.1) && self.same(i, j) {
                self.pair(i, j, false);
                (i, j) = (i + 1, j + 1);
                continue;
            }
            if (i, j) == ends {
                // The end of the group.
                self.groups.pop()?;
                (i, j) = (i + 1, j + 1);
                continue;
            }
            let next = self.agree_again((i, j), ends).or_else(|| {
                let tail = self.tail((i, j), ends);
                Some((ends.0 - tail, ends.1 - tail)).filter(|&(a, b)| whole(self.before, i, a) && whole(self.now, j, b))
            });
            if let Some((a, b)) = next {
                self.skip((i, a), (j, b));
                (i, j) = (a, b);
            } else if i < ends.0 && j < ends.1 && self.alike(i, j) && end(&self.before.items[i]).is_some() {
                // Another group of the same kind in this place: its items are looked at one by one.
                self.pair(i, j, true);
                (i, j) = (i + 1, j + 1);
            } else if whole(self.before, i, ends.0) && whole(self.now, j, ends.1) {
                self.skip((i, ends.0), (j, ends.1));
                (i, j) = ends;
            } else {
                return None;
            }
        }
        self.groups.is_empty().then_some(())
    }

    /// Where the innermost group both lists are in ends, or the lists do.
    fn ends(&self) -> (usize, usize) {
        self.groups.last().map_or((self.before.items.len(), self.now.items.len()), |g| (g.before.1, g.now.1))
    }

    /// Both lists have the same item there (its rows are the same, too).
    fn same(&self, i: usize, j: usize) -> bool {
        let (Some(a), Some(b)) = (self.before.items.get(i), self.now.items.get(j)) else { return false };
        match (a, b) {
            // The bounds of a group say what is in it, not how it looks.
            (Item::PushOpacity { alpha: a, .. }, Item::PushOpacity { alpha: b, .. }) => a == b,
            (Item::PushClip { rect: a, radii: p, .. }, Item::PushClip { rect: b, radii: q, .. }) => a == b && p == q,
            (Item::PushTransform { m: a, src: p, fx: f, .. }, Item::PushTransform { m: b, src: q, fx: g, .. }) => a == b && p == q && f == g,
            (
                Item::Text { x, y, face, size, color, glyphs },
                Item::Text { x: x2, y: y2, face: face2, size: size2, color: color2, glyphs: glyphs2 },
            ) => (x, y, face, size, color) == (x2, y2, face2, size2, color2) && self.same_glyphs(glyphs, glyphs2) && self.same_bounds(i, j),
            (
                Item::TextShadow { x, y, face, size, color, glyphs, blur },
                Item::TextShadow { x: x2, y: y2, face: face2, size: size2, color: color2, glyphs: glyphs2, blur: blur2 },
            ) => (x, y, face, size, color, blur) == (x2, y2, face2, size2, color2, blur2) && self.same_glyphs(glyphs, glyphs2) && self.same_bounds(i, j),
            (Item::PopOpacity, Item::PopOpacity) | (Item::PopClip, Item::PopClip) | (Item::PopTransform, Item::PopTransform) => true,
            _ => a == b && self.same_bounds(i, j),
        }
    }

    fn same_bounds(&self, i: usize, j: usize) -> bool {
        self.before.bounds[i] == self.now.bounds[j]
    }

    fn same_glyphs(&self, a: &std::ops::Range<u32>, b: &std::ops::Range<u32>) -> bool {
        fn of<'a>(l: &'a DisplayList, r: &std::ops::Range<u32>) -> Option<&'a [PlacedGlyph]> {
            l.glyphs.get(r.start as usize..r.end as usize)
        }
        of(self.before, a) == of(self.now, b)
    }

    /// Both have an item of the same kind there.
    fn alike(&self, i: usize, j: usize) -> bool {
        matches!((self.before.items.get(i), self.now.items.get(j)), (Some(a), Some(b)) if std::mem::discriminant(a) == std::mem::discriminant(b))
    }

    /// The next place after `i` and `j` where the lists agree for a while, or to the `ends`, and nothing but whole items and
    /// groups lies before it.
    fn agree_again(&self, (i, j): (usize, usize), ends: (usize, usize)) -> Option<(usize, usize)> {
        for far in 1..=LOOK {
            for a in 0..=far {
                let (a, b) = (i + a, j + far - a);
                if a > ends.0 || b > ends.1 {
                    continue;
                }
                let (left, other) = (ends.0 - a, ends.1 - b);
                if left != other && left.min(other) < AGREE {
                    continue;
                }
                if (0..left.min(AGREE)).all(|k| self.same(a + k, b + k)) && whole(self.before, i, a) && whole(self.now, j, b) {
                    return Some((a, b));
                }
            }
        }
        None
    }

    /// How many items before the `ends` are the same, without going back before `i` and `j`.
    fn tail(&self, (i, j): (usize, usize), ends: (usize, usize)) -> usize {
        (0..(ends.0 - i).min(ends.1 - j)).take_while(|k| self.same(ends.0 - 1 - k, ends.1 - 1 - k)).count()
    }

    /// Goes past an item both lists have; `changed`: they have different groups there.
    fn pair(&mut self, i: usize, j: usize, changed: bool) {
        if changed {
            self.mark(self.before.bounds[i], self.now.bounds[j]);
        }
        let (a, b) = (end(&self.before.items[i]), end(&self.now.items[j]));
        if let (Some(a), Some(b)) = (a, b) {
            let transform = matches!(self.now.items[j], Item::PushTransform { .. });
            self.groups.push(Group { before: (i, a), now: (j, b), transform });
        }
    }

    /// Goes past the items from `a.0` to before `a.1` of the list before and those of the list now: they are not the same.
    fn skip(&mut self, a: (usize, usize), b: (usize, usize)) {
        for (list, (mut at, until)) in [(self.before, a), (self.now, b)] {
            while at < until {
                self.mark(list.bounds[at], list.bounds[at]);
                // The bounds of a group are those of all that is in it.
                at = end(&list.items[at]).unwrap_or(at) + 1;
            }
        }
    }

    /// What was at `a` or is at `b` is painted again. In a transformed group it may show anywhere in the group's box.
    fn mark(&mut self, a: Rect, b: Rect) {
        let (a, b) = match self.groups.iter().find(|g| g.transform) {
            Some(g) => (self.before.bounds[g.before.0], self.now.bounds[g.now.0]),
            None => (a, b),
        };
        for r in [a, b] {
            // What paints nothing has no place.
            if r.width > 0.0 && r.height > 0.0 {
                self.rows.push((r.y, r.y + r.height));
            }
        }
    }
}

/// The last item of the group that `item` begins.
fn end(item: &Item) -> Option<usize> {
    match item {
        Item::PushOpacity { end, .. } | Item::PushClip { end, .. } | Item::PushTransform { end, .. } => Some(*end as usize),
        _ => None,
    }
}

/// Whether every item has its bounds and every group its end, inside of the one around it.
fn sound(list: &DisplayList) -> bool {
    let mut open = Vec::new();
    list.bounds.len() == list.items.len()
        && list.items.iter().enumerate().all(|(i, item)| match item {
            Item::PopOpacity | Item::PopClip | Item::PopTransform => open.pop() == Some(i),
            _ => {
                open.extend(end(item));
                true
            }
        })
        && open.is_empty()
}

/// Whether the groups that begin from `from` to before `until` end there, and no others do.
fn whole(list: &DisplayList, from: usize, until: usize) -> bool {
    let mut at = from;
    while at < until {
        let item = &list.items[at];
        if matches!(item, Item::PopOpacity | Item::PopClip | Item::PopTransform) {
            return false;
        }
        at = match end(item) {
            Some(end) => end + 1,
            None => at + 1,
        };
    }
    at == until
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lists nobody should build are not walked, and a frame paints them in full.
    #[test]
    fn a_group_without_its_end_is_not_compared() {
        let rect = Rect { x: 0.0, y: 0.0, width: 10.0, height: 10.0 };
        let mut open = DisplayList::new();
        open.push_clip(rect, Default::default());
        assert_eq!(rows(&open, &open), None);
        let mut crossed = DisplayList::new();
        let (a, b) = (crossed.push_clip(rect, Default::default()), crossed.push_opacity(0.5));
        crossed.pop_clip(a);
        crossed.pop_opacity(b);
        assert_eq!((rows(&crossed, &crossed), rows(&DisplayList::new(), &crossed)), (None, None));
        let mut closed = DisplayList::new();
        let a = closed.push_clip(rect, Default::default());
        closed.pop_clip(a);
        assert_eq!(rows(&closed, &closed), Some(Vec::new()));
    }
}
