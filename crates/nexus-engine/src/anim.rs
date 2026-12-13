//! CSS transitions: when a restyle changes an animatable value of an element whose style has a `transition` for
//! it, the value moves from the old to the new one over time. The cascade always yields the final values; this
//! module overwrites the animated ones in the [`StyleMap`] while a transition runs.

use std::sync::Arc;
use std::time::Instant;

use nexus_css::{ComputedStyle, Rgba, SizeC, StyleMap, Timing, TransformOpC, F32, LP};
use nexus_dom::NodeId;

use crate::Update;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Prop {
    Opacity,
    Color,
    Background,
    Width,
    Height,
    Transform,
}

impl Prop {
    const ALL: [Prop; 6] = [Prop::Opacity, Prop::Color, Prop::Background, Prop::Width, Prop::Height, Prop::Transform];

    fn name(self) -> &'static str {
        match self {
            Prop::Opacity => "opacity",
            Prop::Color => "color",
            Prop::Background => "background-color",
            Prop::Width => "width",
            Prop::Height => "height",
            Prop::Transform => "transform",
        }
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
}

/// The animatable values of one element.
#[derive(Clone, PartialEq)]
struct Snap {
    vals: [Val; 6],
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

fn snap_of(st: &ComputedStyle) -> Snap {
    Snap { vals: Prop::ALL.map(|p| get(st, p)) }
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
}

impl Run {
    /// Progress 0 ..= 1 at `now` (seconds); 0 while in the delay.
    fn progress(&self, now: f64) -> f64 {
        ((now - self.start - self.delay) / self.dur).clamp(0.0, 1.0)
    }

    fn done(&self, now: f64) -> bool {
        now - self.start - self.delay >= self.dur
    }

    fn value(&self, now: f64) -> Val {
        let t = self.timing.at(self.progress(now) as f32);
        lerp(&self.from, &self.to, t)
    }
}

pub(crate) struct Animator {
    epoch: Instant,
    prev: Vec<Option<Snap>>,
    active: Vec<Run>,
}

impl Animator {
    pub(crate) fn new() -> Animator {
        Animator { epoch: Instant::now(), prev: Vec::new(), active: Vec::new() }
    }

    fn secs(&self, now: Instant) -> f64 {
        now.saturating_duration_since(self.epoch).as_secs_f64()
    }

    pub(crate) fn animating(&self) -> bool {
        !self.active.is_empty()
    }

    /// Takes the values of the freshly computed `styles` as what the elements show now. With `start`, an element
    /// whose value changed and that has a `transition` for it begins one; running transitions are written into
    /// `styles` either way.
    pub(crate) fn update(&mut self, styles: &mut StyleMap, now: Instant, start: bool) {
        let t = self.secs(now);
        // What is shown now, before the new target replaces it: where a new transition starts from.
        let shown: Vec<(NodeId, Prop, Val)> = self.active.iter().map(|r| (r.node, r.prop, r.value(t))).collect();
        let n = styles.len();
        self.prev.resize(n, None);
        for i in 0..n {
            let node = NodeId::from_index(i);
            let Some(st) = styles.get(node) else {
                self.prev[i] = None;
                continue;
            };
            let cur = snap_of(st);
            if start && let Some(old) = &self.prev[i] && *old != cur {
                for (k, p) in Prop::ALL.into_iter().enumerate() {
                    if old.vals[k] == cur.vals[k] {
                        continue;
                    }
                    let Some((dur, delay, timing)) = st.reset.transition_for(p.name()) else { continue };
                    let from = shown
                        .iter()
                        .find(|(nd, pr, _)| *nd == node && *pr == p)
                        .map_or_else(|| old.vals[k].clone(), |s| s.2.clone());
                    self.active.retain(|r| !(r.node == node && r.prop == p));
                    if from == cur.vals[k] {
                        continue;
                    }
                    self.active.push(Run {
                        node,
                        prop: p,
                        from,
                        to: cur.vals[k].clone(),
                        start: t,
                        dur: dur as f64,
                        delay: delay as f64,
                        timing,
                    });
                }
            }
            self.prev[i] = Some(cur);
        }
        // A transition of an element that is gone, or whose target is back where the value is, ends.
        self.active.retain(|r| {
            styles.get(r.node).is_some_and(|st| {
                let k = Prop::ALL.iter().position(|&p| p == r.prop).unwrap_or(0);
                get(st, r.prop) == r.to || self.prev.get(r.node.index()).and_then(Option::as_ref).is_some_and(|s| s.vals[k] == r.to)
            })
        });
        self.write(styles, t);
    }

    fn write(&self, styles: &mut StyleMap, t: f64) {
        for r in &self.active {
            if let Some(st) = styles.get_mut(r.node) {
                set(st, r.prop, &r.value(t));
            }
        }
    }

    /// Moves the running transitions to `now`; what the page has to do for them.
    pub(crate) fn tick(&mut self, styles: &mut StyleMap, now: Instant) -> (Update, Vec<NodeId>) {
        if self.active.is_empty() {
            return (Update::None, Vec::new());
        }
        let t = self.secs(now);
        let mut update = Update::Repaint;
        let mut nodes: Vec<NodeId> = self.active.iter().map(|r| r.node).collect();
        nodes.dedup();
        if self.active.iter().any(|r| r.prop.lays_out()) {
            update = Update::Relayout;
        }
        // The ones that ended get their final value (the cascade's) and one layout: a transform that is a plain
        // translation goes back to the layout.
        let ended: Vec<usize> = (0..self.active.len()).filter(|&i| self.active[i].done(t)).collect();
        for &i in ended.iter().rev() {
            let r = self.active.remove(i);
            if let Some(st) = styles.get_mut(r.node) {
                set(st, r.prop, &r.to);
                if r.prop == Prop::Transform {
                    restore_translate(st, &r.to);
                }
            }
            update = Update::Relayout;
        }
        self.write(styles, t);
        (update, nodes)
    }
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
