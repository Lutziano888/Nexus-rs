//! CSS transitions: when a restyle changes an animatable value of an element whose style has a `transition` for
//! it, the value moves from the old to the new one over time. The cascade always yields the final values; this
//! module overwrites the animated ones in the [`StyleMap`] while a transition runs.

use std::collections::BTreeSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::time::Instant;

use nexus_css::{apply_declarations, AnimationC, ComputedStyle, Device, Display, LonghandId, MaxSizeC, PropertyDeclaration, Rgba, SizeC, StyleMap, StyleTable, Stylesheet, Timing, TransformOpC, F32, LP};
use nexus_dom::{Document, NodeId};
use nexus_js::Js;

use crate::Update;

/// Rounding of the clock in seconds: a transition at its exact end counts as ended.
const EPS: f64 = 1e-9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prop {
    Opacity,
    Color,
    Background,
    Width,
    Height,
    Transform,
    /// One of [`WAITED`]: it takes its new value at once, but the page hears of its transition as of any other.
    Waited(u8),
}

/// A property whose value is not moved here: its name and its value, `None` for one there is no way from or to (`auto`).
type Waited = (&'static str, fn(&ComputedStyle) -> Option<u64>);

fn digest(v: &impl Hash) -> Option<u64> {
    let mut h = std::hash::DefaultHasher::new();
    v.hash(&mut h);
    Some(h.finish())
}

fn size(s: &SizeC) -> Option<u64> {
    if *s == SizeC::Auto { None } else { digest(s) }
}

fn max_size(s: &MaxSizeC) -> Option<u64> {
    if *s == MaxSizeC::None { None } else { digest(s) }
}

const WAITED: &[Waited] = &[
    ("backdrop-filter", |s| digest(&s.reset.backdrop_filter)),
    ("background-position", |s| digest(&s.reset.background_position)),
    ("border-bottom-color", |s| digest(&s.reset.border_color[2])),
    ("border-bottom-left-radius", |s| digest(&s.reset.border_radius[3])),
    ("border-bottom-right-radius", |s| digest(&s.reset.border_radius[2])),
    ("border-bottom-width", |s| digest(&s.reset.border_width[2])),
    ("border-left-color", |s| digest(&s.reset.border_color[3])),
    ("border-left-width", |s| digest(&s.reset.border_width[3])),
    ("border-right-color", |s| digest(&s.reset.border_color[1])),
    ("border-right-width", |s| digest(&s.reset.border_width[1])),
    ("border-top-color", |s| digest(&s.reset.border_color[0])),
    ("border-top-left-radius", |s| digest(&s.reset.border_radius[0])),
    ("border-top-right-radius", |s| digest(&s.reset.border_radius[1])),
    ("border-top-width", |s| digest(&s.reset.border_width[0])),
    ("bottom", |s| size(&s.reset.inset[2])),
    ("box-shadow", |s| digest(&s.reset.box_shadow)),
    ("column-gap", |s| digest(&s.reset.column_gap)),
    ("filter", |s| digest(&s.reset.filter)),
    ("flex-basis", |s| size(&s.reset.flex_basis)),
    ("flex-grow", |s| digest(&s.reset.flex_grow)),
    ("flex-shrink", |s| digest(&s.reset.flex_shrink)),
    ("font-size", |s| digest(&s.inherited.font_size)),
    ("font-weight", |s| digest(&s.inherited.font_weight)),
    ("left", |s| size(&s.reset.inset[3])),
    ("letter-spacing", |s| digest(&s.inherited.letter_spacing)),
    ("margin-bottom", |s| size(&s.reset.margin[2])),
    ("margin-left", |s| size(&s.reset.margin[3])),
    ("margin-right", |s| size(&s.reset.margin[1])),
    ("margin-top", |s| size(&s.reset.margin[0])),
    ("max-height", |s| max_size(&s.reset.max_height)),
    ("max-width", |s| max_size(&s.reset.max_width)),
    ("min-height", |s| size(&s.reset.min_height)),
    ("min-width", |s| size(&s.reset.min_width)),
    ("outline-color", |s| digest(&s.reset.outline_color)),
    ("outline-offset", |s| digest(&s.reset.outline_offset)),
    ("outline-width", |s| digest(&s.reset.outline_width)),
    ("padding-bottom", |s| digest(&s.reset.padding[2])),
    ("padding-left", |s| digest(&s.reset.padding[3])),
    ("padding-right", |s| digest(&s.reset.padding[1])),
    ("padding-top", |s| digest(&s.reset.padding[0])),
    ("right", |s| size(&s.reset.inset[1])),
    ("row-gap", |s| digest(&s.reset.row_gap)),
    ("text-indent", |s| digest(&s.inherited.text_indent)),
    ("text-shadow", |s| digest(&s.inherited.text_shadow)),
    ("top", |s| size(&s.reset.inset[0])),
    ("transform-origin", |s| digest(&s.reset.transform_origin)),
    ("visibility", |s| digest(&s.inherited.visibility)),
    ("word-spacing", |s| digest(&s.inherited.word_spacing)),
];

impl Prop {
    /// All with a transition: those that move and those that are waited for.
    fn every() -> impl Iterator<Item = Prop> {
        Prop::ALL.into_iter().chain((0..WAITED.len()).map(|i| Prop::Waited(i as u8)))
    }

    fn moves(self) -> bool {
        !matches!(self, Prop::Waited(_))
    }

    const ALL: [Prop; 6] = [Prop::Opacity, Prop::Color, Prop::Background, Prop::Width, Prop::Height, Prop::Transform];

    fn name(self) -> &'static str {
        match self {
            Prop::Opacity => "opacity",
            Prop::Color => "color",
            Prop::Background => "background-color",
            Prop::Width => "width",
            Prop::Height => "height",
            Prop::Transform => "transform",
            Prop::Waited(i) => WAITED[i as usize].0,
        }
    }

    fn longhand(self) -> Option<LonghandId> {
        Some(match self {
            Prop::Opacity => LonghandId::Opacity,
            Prop::Color => LonghandId::Color,
            Prop::Background => LonghandId::BackgroundColor,
            Prop::Width => LonghandId::Width,
            Prop::Height => LonghandId::Height,
            Prop::Transform => LonghandId::Transform,
            Prop::Waited(_) => return None,
        })
    }

    /// Changing it moves boxes: every step needs a layout.
    fn lays_out(self) -> bool {
        matches!(self, Prop::Width | Prop::Height)
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Val {
    Num(f32),
    Color(Rgba),
    Size(SizeC),
    Transform(Arc<[TransformOpC]>),
    Waited(Option<u64>),
}

impl Val {
    /// There is a way from and to it, unlike `auto`.
    fn has_way(&self) -> bool {
        !matches!(self, Val::Size(SizeC::Auto) | Val::Waited(None))
    }
}

fn canonical_transform(st: &ComputedStyle) -> Arc<[TransformOpC]> {
    let r = &st.reset;
    if !r.transform.is_empty() {
        r.transform.clone()
    } else if r.translate != [LP::ZERO; 2] {
        Arc::from([TransformOpC::Translate(r.translate)])
    } else {
        Arc::from([])
    }
}

fn get(st: &ComputedStyle, p: Prop) -> Val {
    match p {
        Prop::Opacity => Val::Num(st.reset.opacity.0),
        Prop::Color => Val::Color(st.inherited.color),
        Prop::Background => Val::Color(st.reset.background_color),
        Prop::Width => Val::Size(st.reset.width),
        Prop::Height => Val::Size(st.reset.height),
        Prop::Transform => Val::Transform(canonical_transform(st)),
        Prop::Waited(i) => Val::Waited(WAITED[i as usize].1(st)),
    }
}

fn set(st: &mut ComputedStyle, p: Prop, v: &Val) {
    match (p, v) {
        (Prop::Opacity, Val::Num(n)) => Arc::make_mut(&mut st.reset).opacity = F32(*n),
        (Prop::Color, Val::Color(c)) => Arc::make_mut(&mut st.inherited).color = *c,
        (Prop::Background, Val::Color(c)) => Arc::make_mut(&mut st.reset).background_color = *c,
        (Prop::Width, Val::Size(s)) => Arc::make_mut(&mut st.reset).width = *s,
        (Prop::Height, Val::Size(s)) => Arc::make_mut(&mut st.reset).height = *s,
        (Prop::Transform, Val::Transform(ops)) => {
            // While it moves, the transform is applied when painting, as one matrix: the layout has no part in it.
            let r = Arc::make_mut(&mut st.reset);
            r.translate = [LP::ZERO; 2];
            r.transform = ops.clone();
            r.transformed = r.transformed || !ops.is_empty();
        }
        _ => {}
    }
}

struct Run {
    node: NodeId,
    prop: Prop,
    from: Val,
    to: Val,
    /// Seconds since the animator's epoch.
    start: f64,
    dur: f64,
    delay: f64,
    timing: Timing,
    /// Where it would go back to, and how much of the way there it had come: going back takes only as long as it took
    /// to get here (CSS Transitions 1, "faster reversing of interrupted transitions").
    back: Val,
    share: f64,
    /// The page heard of its start.
    heard: bool,
}

impl Run {
    /// Progress 0 ..= 1 at `now` (seconds); 0 while in the delay.
    fn progress(&self, now: f64) -> f64 {
        if self.dur <= 0.0 {
            return if self.done(now) { 1.0 } else { 0.0 };
        }
        ((now - self.start - self.delay) / self.dur).clamp(0.0, 1.0)
    }

    fn done(&self, now: f64) -> bool {
        now - self.start - self.delay >= self.dur - EPS
    }

    fn value(&self, now: f64) -> Val {
        let t = self.timing.at(self.progress(now) as f32);
        lerp(&self.from, &self.to, t)
    }

    /// `transitionrun` and its kin, `elapsed` seconds after the delay.
    /// (Adding 0 makes a negative zero, which a script could tell apart, a plain one.)
    fn event(&self, kind: &'static str, elapsed: f64) -> AnimationEvent {
        AnimationEvent { node: self.node, kind, name: self.prop.name().into(), elapsed: elapsed.clamp(0.0, self.dur) + 0.0 }
    }

    fn cancelled(&self, now: f64) -> AnimationEvent {
        self.event("transitioncancel", now - self.start - self.delay)
    }
}

/// Whether `node` and all around it are displayed, by the styles that `style` gives.
fn displayed<'a>(doc: &Document, node: NodeId, style: impl Fn(NodeId) -> Option<&'a ComputedStyle>) -> bool {
    let flat = doc.flat();
    std::iter::successors(Some(node), |&n| flat.parent_element(n)).all(|n| style(n).is_some_and(|st| st.reset.display != Display::None))
}

/// The values one property takes at the offsets of a `@keyframes` rule, by offset.
struct Track {
    prop: Prop,
    frames: Vec<(f32, Val)>,
}

/// One running `animation` of an element.
struct Anim {
    node: NodeId,
    def: AnimationC,
    tracks: Vec<Track>,
    /// Seconds since the epoch; `None` until the first frame (an animation of the page as loaded starts then).
    start: Option<f64>,
    /// The end was reached and its last frame handled.
    over: bool,
    /// It is over and left nothing behind (no `forwards`). It stays as long as the style names it: otherwise the next
    /// restyle would take it for a new one and begin again.
    spent: bool,
    /// The last iteration the page heard of; `None` before the start.
    heard: Option<f64>,
    /// It heard of the end.
    heard_end: bool,
}

/// `animationstart`, `animationiteration`, `animationend` or `animationcancel` at `node`; `transitionrun`,
/// `transitionstart`, `transitionend` or `transitioncancel`.
#[derive(Clone, PartialEq, Debug)]
pub struct AnimationEvent {
    pub node: NodeId,
    pub kind: &'static str,
    /// Of the animation, or of the property.
    pub name: Arc<str>,
    /// Seconds it had been running, without the delay.
    pub elapsed: f64,
}

impl Anim {
    /// The (iteration progress 0 ..= 1 along the direction, whether it is still going) at `t` seconds; `None`
    /// while it has no effect (before the delay without `backwards`, after the end without `forwards`).
    fn progress(&self, t: f64) -> Option<(f32, bool)> {
        let d = &self.def;
        let el = t - self.start.unwrap_or(t) - d.delay as f64;
        let dur = d.duration as f64;
        let total = dur * d.iterations as f64;
        let forward = |iter: f64| !(d.reverse ^ (d.alternate && (iter as i64) % 2 == 1));
        let at = |iter: f64, frac: f64| (if forward(iter) { frac } else { 1.0 - frac }) as f32;
        if el < 0.0 {
            return d.fill_backwards.then(|| (at(0.0, 0.0), true));
        }
        if dur <= 0.0 || el >= total - EPS {
            // The end: the last iteration at its last moment.
            let iters = d.iterations as f64;
            let last = (iters.ceil() - 1.0).max(0.0);
            let frac = if iters.fract() == 0.0 { 1.0 } else { iters.fract() };
            return d.fill_forwards.then(|| (at(last, frac), false));
        }
        let iter = (el / dur).floor();
        Some((at(iter, el / dur - iter), true))
    }

    /// What there is to tell about it at `t` seconds.
    fn tell(&mut self, t: f64, events: &mut Vec<AnimationEvent>) {
        let d = &self.def;
        let (delay, dur) = (d.delay as f64, d.duration as f64);
        let el = t - self.start.unwrap_or(t) - delay;
        if self.heard_end || el < 0.0 {
            return;
        }
        let total = if dur > 0.0 { dur * d.iterations as f64 } else { 0.0 };
        let over = self.over(t);
        let mut tell = |kind, elapsed| events.push(AnimationEvent { node: self.node, kind, name: d.name.clone(), elapsed });
        let round = if dur > 0.0 { ((el.min(total) + EPS) / dur).floor() } else { 0.0 };
        match self.heard {
            None => tell("animationstart", (0.0 - delay).clamp(0.0, total)),
            Some(before) if round > before && !over => tell("animationiteration", round * dur),
            _ => {}
        }
        self.heard = Some(round);
        if over {
            tell("animationend", total);
            self.heard_end = true;
        }
    }

    fn over(&self, t: f64) -> bool {
        let d = &self.def;
        let Some(start) = self.start else { return false };
        d.iterations.is_finite() && (d.duration <= 0.0 || t - start - d.delay as f64 >= (d.duration * d.iterations) as f64 - EPS)
    }

    fn value(&self, track: &Track, p: f32) -> Val {
        let f = &track.frames;
        if f.is_empty() {
            return Val::Num(0.0);
        }
        let i = f.iter().rposition(|k| k.0 <= p).unwrap_or(0);
        let Some(next) = f.get(i + 1) else { return f[i].1.clone() };
        let span = next.0 - f[i].0;
        if span <= 0.0 {
            return next.1.clone();
        }
        lerp(&f[i].1, &next.1, self.def.timing.at((p - f[i].0) / span))
    }
}

pub(crate) struct Animator {
    epoch: Instant,
    /// What the cascade gave each element the last time.
    prev: StyleTable,
    /// The elements whose styles name an animation.
    named: BTreeSet<usize>,
    active: Vec<Run>,
    anims: Vec<Anim>,
    /// What the page has not heard of yet.
    pub(crate) events: Vec<AnimationEvent>,
}

impl Animator {
    pub(crate) fn new() -> Animator {
        Animator { epoch: Instant::now(), prev: StyleTable::default(), named: BTreeSet::new(), active: Vec::new(), anims: Vec::new(), events: Vec::new() }
    }

    fn secs(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.epoch).as_secs_f64()
    }

    /// The elements that have a transition or an animation, running or holding its last frame: `styles` holds
    /// their animated values, not what the cascade gives.
    pub(crate) fn nodes(&self) -> Vec<NodeId> {
        let moving = self.active.iter().filter(|r| r.prop.moves()).map(|r| r.node);
        moving.chain(self.anims.iter().filter(|a| !a.spent).map(|a| a.node)).collect()
    }

    /// A transition or an animation is going (one that only holds its last frame is not).
    pub(crate) fn animating(&self) -> bool {
        !self.active.is_empty() || self.anims.iter().any(|a| !a.over && !a.spent)
    }

    /// Takes the values of the freshly computed `styles` as what the elements show now. With `start`, an element
    /// whose value changed and that has a `transition` for it begins one; running transitions are written into
    /// `styles` either way.
    pub(crate) fn update(&mut self, styles: &mut StyleMap, now: Instant, start: bool, doc: &Document, sheets: &[&[Stylesheet]], device: &Device) {
        let t = self.secs(now);
        let now = styles.table().clone();
        // Most styles are the very ones of the last time.
        let changed: Vec<NodeId> = now.unlike(&self.prev).collect();
        for node in changed {
            let Some(st) = now.get(node) else {
                self.named.remove(&node.index());
                continue;
            };
            if self.prev.get(node).is_some_and(|old| Arc::ptr_eq(&old.inherited, &st.inherited) && Arc::ptr_eq(&old.reset, &st.reset)) {
                continue;
            }
            if !st.reset.animations().is_empty() {
                self.named.insert(node.index());
            } else {
                self.named.remove(&node.index());
            }
            if start {
                self.begin(node, st, styles, doc, t);
            }
        }
        self.prev = now;
        // One whose element is gone or not displayed, whose property is no longer to transition, or whose target is
        // another now, ends.
        let (prev, events) = (&self.prev, &mut self.events);
        self.active.retain(|r| {
            // Below what is not displayed there are no styles at all.
            let keep = styles.get(r.node).is_some_and(|st| {
                let same = get(st, r.prop) == r.to || prev.get(r.node).is_some_and(|s| get(s, r.prop) == r.to);
                same && st.reset.names_transition(r.prop.name()) && displayed(doc, r.node, |n| styles.get(n))
            });
            if !keep && doc.is_connected(r.node) {
                events.push(r.cancelled(t));
            }
            keep
        });
        self.sync_animations(styles, doc, sheets, device, if start { Some(t) } else { None }, t);
        self.write(styles, t);
    }

    /// Starts the transitions of `node`, whose style is `st` now. Its running ones to other targets end.
    fn begin(&mut self, node: NodeId, st: &ComputedStyle, styles: &StyleMap, doc: &Document, t: f64) {
        let Some(old) = self.prev.get(node).filter(|_| st.reset.transitions()) else { return };
        let mut new = Vec::new();
        for p in Prop::every() {
            let Some((dur, delay, timing)) = st.reset.transition_for(p.name()) else { continue };
            let (was, to) = (get(old, p), get(st, p));
            if was == to || !was.has_way() || !to.has_way() {
                continue;
            }
            let (mut dur, mut delay) = (dur as f64, delay as f64);
            let (mut from, mut share) = (was.clone(), 1.0);
            let mut back = was;
            if let Some(i) = self.active.iter().position(|r| r.node == node && r.prop == p) {
                let r = self.active.remove(i);
                self.events.push(r.cancelled(t));
                from = r.value(t);
                back = from.clone();
                if r.back == to {
                    share = (r.timing.at(r.progress(t) as f32) as f64 * r.share + 1.0 - r.share).abs().min(1.0);
                    back = r.to;
                    dur *= share;
                    delay = if delay < 0.0 { delay * share } else { delay };
                }
                if from == to && p.moves() {
                    continue;
                }
            }
            new.push(Run { node, prop: p, from, to, start: t, dur, delay, timing, back, share, heard: false });
        }
        // What is not displayed, or was not until now, has nothing to move from.
        if new.is_empty() || !displayed(doc, node, |n| styles.get(n)) || !displayed(doc, node, |n| self.prev.get(n)) {
            return;
        }
        new.sort_by_key(|r| r.prop.name());
        self.events.extend(new.iter().map(|r| r.event("transitionrun", -r.delay)));
        self.active.append(&mut new);
    }

    /// Starts the animations the styles name and ends those they no longer name, or whose element is not shown: they
    /// begin anew when it is again.
    fn sync_animations(&mut self, styles: &StyleMap, doc: &Document, sheets: &[&[Stylesheet]], device: &Device, start: Option<f64>, now: f64) {
        let mut kept = vec![false; self.anims.len()];
        for &i in &self.named {
            let node = NodeId::from_index(i);
            let Some(st) = styles.get(node) else { continue };
            let mut defs = st.reset.animations().into_iter().peekable();
            if defs.peek().is_none() || !displayed(doc, node, |n| styles.get(n)) {
                continue;
            }
            for def in defs {
                if let Some(k) = self.anims.iter().position(|a| a.node == node && a.def.name == def.name) {
                    kept[k] = true;
                    let a = &mut self.anims[k];
                    // Other times may set it going again from where it would be by now.
                    a.spent &= a.def == def;
                    a.def = def;
                    continue;
                }
                let Some(kf) = sheets.iter().flat_map(|l| l.iter()).rev().find_map(|s| s.keyframes(&def.name)) else { continue };
                let tracks = tracks_of(kf, st, device);
                // One that moves nothing known here is only waited for: the page may do so too (`animationend`).
                if tracks.is_empty() && !def.iterations.is_finite() {
                    continue;
                }
                self.anims.push(Anim { node, def, tracks, start, over: false, spent: false, heard: None, heard_end: false });
                kept.push(true);
            }
        }
        let mut k = 0;
        let events = &mut self.events;
        self.anims.retain(|a| {
            k += 1;
            if !kept[k - 1] && a.heard.is_some() && !a.heard_end && doc.is_connected(a.node) {
                let elapsed = now - a.start.unwrap_or(now) - a.def.delay as f64;
                events.push(AnimationEvent { node: a.node, kind: "animationcancel", name: a.def.name.clone(), elapsed });
            }
            kept[k - 1]
        });
    }

    fn write(&mut self, styles: &mut StyleMap, t: f64) {
        for r in &self.active {
            if let Some(st) = styles.get_mut(r.node) {
                set(st, r.prop, &r.value(t));
            }
        }
        for a in self.anims.iter_mut().filter(|a| !a.spent) {
            let Some((p, going)) = a.progress(t) else { continue };
            a.over = !going;
            let Some(st) = styles.get_mut(a.node) else { continue };
            for tr in &a.tracks {
                set(st, tr.prop, &a.value(tr, p));
            }
        }
    }

    /// Moves the running transitions and animations to `now`; what the page has to do for them.
    pub(crate) fn tick(&mut self, styles: &mut StyleMap, now: Instant) -> (Update, Vec<NodeId>) {
        if self.active.is_empty() && self.anims.iter().all(|a| a.spent) {
            return (Update::None, Vec::new());
        }
        let t = self.secs(now);
        let mut update = Update::None;
        let mut nodes = self.nodes();
        nodes.sort_by_key(|n| n.index());
        nodes.dedup();
        if self.active.iter().any(|r| r.prop.moves()) {
            update = Update::Repaint;
        }
        for r in self.active.iter_mut().filter(|r| !r.heard && t - r.start - r.delay >= -EPS) {
            r.heard = true;
            self.events.push(r.event("transitionstart", -r.delay));
        }
        if self.active.iter().any(|r| r.prop.lays_out()) {
            update = Update::Relayout;
        }
        // The ones that ended get their final value (the cascade's) and one layout: a transform that is a plain
        // translation goes back to the layout.
        let mut ended: Vec<Run> = self.active.extract_if(.., |r| r.done(t)).collect();
        ended.sort_by(|a, b| (a.start + a.delay + a.dur).total_cmp(&(b.start + b.delay + b.dur)).then(a.prop.name().cmp(b.prop.name())));
        for r in ended {
            self.events.push(r.event("transitionend", r.dur));
            if !r.prop.moves() {
                continue;
            }
            if let Some(st) = styles.get_mut(r.node) {
                set(st, r.prop, &r.to);
                if r.prop == Prop::Transform {
                    restore_translate(st, &r.to);
                }
            }
            update = Update::Relayout;
        }
        // Animations: the values they give; an animation that has ended without `forwards` hands back the
        // cascade's values.
        for a in self.anims.iter_mut().filter(|a| !a.spent) {
            let was_over = a.over;
            a.start.get_or_insert(t);
            a.tell(t, &mut self.events);
            if a.tracks.is_empty() {
                continue;
            }
            if !was_over || a.over(t) != was_over {
                update = update.max(if a.tracks.iter().any(|tr| tr.prop.lays_out()) { Update::Relayout } else { Update::Repaint });
            }
        }
        self.write(styles, t);
        let prev = &self.prev;
        for a in self.anims.iter_mut().filter(|a| !a.spent) {
            if a.def.fill_forwards || !a.over(t) {
                continue;
            }
            a.spent = true;
            if a.tracks.is_empty() {
                continue;
            }
            if let Some(st) = styles.get_mut(a.node) {
                let base = prev.get(a.node);
                for tr in &a.tracks {
                    if let Some(b) = base {
                        let value = get(b, tr.prop);
                        set(st, tr.prop, &value);
                        if tr.prop == Prop::Transform {
                            restore_translate(st, &value);
                        }
                    }
                }
            }
            update = Update::Relayout;
        }
        (update, nodes)
    }
}

impl AnimationEvent {
    /// Tells the scripts of the page.
    pub fn dispatch(&self, js: &mut Js, doc: &mut Document) {
        let (class, name) = if self.kind.starts_with("transition") { ("TransitionEvent", "propertyName") } else { ("AnimationEvent", "animationName") };
        js.dispatch_ex(doc, Some(self.node), self.kind, true, class, &[("elapsedTime", self.elapsed)], &[(name, &self.name)]);
    }
}

/// The tracks of a `@keyframes` rule for an element with style `base`: per animatable property the values at the
/// offsets that set it, with the element's own value standing in for a missing 0% or 100% frame.
fn tracks_of(kf: &nexus_css::Keyframes, base: &ComputedStyle, device: &Device) -> Vec<Track> {
    let mut out = Vec::new();
    for prop in Prop::ALL {
        let id = prop.longhand();
        let mut frames: Vec<(f32, Val)> = Vec::new();
        for (offset, block) in &kf.frames {
            let decls: Vec<&PropertyDeclaration> =
                block.decls.iter().filter(|d| !d.important).map(|d| &d.decl).collect();
            if id.is_none() || !decls.iter().any(|d| d.id() == id) {
                continue;
            }
            let st = apply_declarations(base, &decls, device);
            frames.push((*offset, get(&st, prop)));
        }
        if frames.is_empty() {
            continue;
        }
        if frames[0].0 > 0.0 {
            frames.insert(0, (0.0, get(base, prop)));
        }
        if frames[frames.len() - 1].0 < 1.0 {
            frames.push((1.0, get(base, prop)));
        }
        out.push(Track { prop, frames });
    }
    out
}

/// A transform that is only translations goes back to the layout's `translate`.
fn restore_translate(st: &mut ComputedStyle, to: &Val) {
    let Val::Transform(ops) = to else { return };
    if ops.iter().all(|o| matches!(o, TransformOpC::Translate(_))) {
        let (mut x, mut y) = (LP::ZERO, LP::ZERO);
        for o in ops.iter() {
            if let TransformOpC::Translate([a, b]) = o {
                x = LP { px: F32(x.px.0 + a.px.0), pct: F32(x.pct.0 + a.pct.0) };
                y = LP { px: F32(y.px.0 + b.px.0), pct: F32(y.pct.0 + b.pct.0) };
            }
        }
        let r = Arc::make_mut(&mut st.reset);
        r.translate = [x, y];
        r.transform = Arc::from([]);
    }
}

fn lerp_f(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_lp(a: LP, b: LP, t: f32) -> LP {
    LP { px: F32(lerp_f(a.px.0, b.px.0, t)), pct: F32(lerp_f(a.pct.0, b.pct.0, t)) }
}

fn lerp(a: &Val, b: &Val, t: f32) -> Val {
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => Val::Num(lerp_f(*x, *y, t)),
        (Val::Color(x), Val::Color(y)) => {
            let c = |p: u8, q: u8| lerp_f(p as f32, q as f32, t).round().clamp(0.0, 255.0) as u8;
            Val::Color(Rgba { r: c(x.r, y.r), g: c(x.g, y.g), b: c(x.b, y.b), a: c(x.a, y.a) })
        }
        (Val::Size(SizeC::Lp(x)), Val::Size(SizeC::Lp(y))) => Val::Size(SizeC::Lp(lerp_lp(*x, *y, t))),
        (Val::Transform(x), Val::Transform(y)) => lerp_transform(x, y, t).map_or_else(
            || if t < 0.5 { a.clone() } else { b.clone() },
            Val::Transform,
        ),
        // Not animatable between these (`auto` to a length …): flips half way.
        _ => if t < 0.5 { a.clone() } else { b.clone() },
    }
}

const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

fn identity_like(op: &TransformOpC) -> TransformOpC {
    match op {
        TransformOpC::Translate(_) => TransformOpC::Translate([LP::ZERO; 2]),
        TransformOpC::Matrix(_) => TransformOpC::Matrix(IDENTITY.map(F32)),
        TransformOpC::Rotate(_) => TransformOpC::Rotate(F32(0.0)),
    }
}

/// Function by function, the shorter list padded with identities; `None` if the kinds do not match.
fn lerp_transform(a: &[TransformOpC], b: &[TransformOpC], t: f32) -> Option<Arc<[TransformOpC]>> {
    let n = a.len().max(b.len());
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let (x, y) = match (a.get(i), b.get(i)) {
            (Some(x), Some(y)) => (*x, *y),
            (Some(x), None) => (*x, identity_like(x)),
            (None, Some(y)) => (identity_like(y), *y),
            (None, None) => unreachable!(),
        };
        out.push(match (x, y) {
            (TransformOpC::Translate([ax, ay]), TransformOpC::Translate([bx, by])) => {
                TransformOpC::Translate([lerp_lp(ax, bx, t), lerp_lp(ay, by, t)])
            }
            (TransformOpC::Rotate(p), TransformOpC::Rotate(q)) => TransformOpC::Rotate(F32(lerp_f(p.0, q.0, t))),
            // A turn next to another kind of matrix: through the matrices.
            (TransformOpC::Rotate(_), TransformOpC::Matrix(_)) | (TransformOpC::Matrix(_), TransformOpC::Rotate(_)) => {
                let m = |o: TransformOpC| match o {
                    TransformOpC::Matrix(a) => a.map(|f| f.0),
                    TransformOpC::Rotate(d) => {
                        let (s, c) = d.0.to_radians().sin_cos();
                        [c, s, -s, c, 0.0, 0.0]
                    }
                    TransformOpC::Translate(_) => IDENTITY,
                };
                TransformOpC::Matrix(lerp_matrix(m(x), m(y), t).map(F32))
            }
            (TransformOpC::Matrix(p), TransformOpC::Matrix(q)) => {
                TransformOpC::Matrix(lerp_matrix(p.map(|f| f.0), q.map(|f| f.0), t).map(F32))
            }
            _ => return None,
        });
    }
    Some(out.into())
}

/// (angle, scale x, scale y, skew, translate x, translate y) of a 2D matrix (CSS Transforms 1, "decomposing a 2D
/// matrix").
fn decompose(m: [f32; 6]) -> [f32; 6] {
    let [mut a, mut b, mut c, mut d, e, f] = m;
    let mut sx = (a * a + b * b).sqrt();
    if sx != 0.0 {
        a /= sx;
        b /= sx;
    }
    let mut skew = a * c + b * d;
    c -= a * skew;
    d -= b * skew;
    let sy = (c * c + d * d).sqrt();
    if sy != 0.0 {
        c /= sy;
        d /= sy;
        skew /= sy;
    }
    let mut sy = sy;
    if a * d < b * c {
        a = -a;
        b = -b;
        skew = -skew;
        sx = -sx;
    }
    let _ = (c, d);
    let _ = &mut sy;
    [b.atan2(a), sx, sy, skew, e, f]
}

fn compose(p: [f32; 6]) -> [f32; 6] {
    let [angle, sx, sy, skew, e, f] = p;
    let (s, c) = angle.sin_cos();
    [c * sx, s * sx, c * skew * sy - s * sy, s * skew * sy + c * sy, e, f]
}

fn lerp_matrix(p: [f32; 6], q: [f32; 6], t: f32) -> [f32; 6] {
    let (mut x, mut y) = (decompose(p), decompose(q));
    // The short way round.
    let pi = std::f32::consts::PI;
    if y[0] - x[0] > pi {
        x[0] += 2.0 * pi;
    } else if x[0] - y[0] > pi {
        y[0] += 2.0 * pi;
    }
    compose([0, 1, 2, 3, 4, 5].map(|i| lerp_f(x[i], y[i], t)))
}
