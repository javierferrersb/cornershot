//! What a person draws on a picture: shapes, handles, hits, sketches and undo.
//! No Windows calls. All places are in pixels of the picture.

use crate::image::Image;
use serde::{Deserialize, Serialize};
use std::ops::{Add, Mul, Sub};
use std::sync::Arc;

pub use crate::gfx::Rgba;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct P {
    pub x: f32,
    pub y: f32,
}
pub const fn p(x: f32, y: f32) -> P {
    P { x, y }
}
impl Add for P {
    type Output = P;
    fn add(self, o: P) -> P {
        p(self.x + o.x, self.y + o.y)
    }
}
impl Sub for P {
    type Output = P;
    fn sub(self, o: P) -> P {
        p(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for P {
    type Output = P;
    fn mul(self, k: f32) -> P {
        p(self.x * k, self.y * k)
    }
}
impl P {
    pub fn len(self) -> f32 {
        self.x.hypot(self.y)
    }
    pub fn mid(self, o: P) -> P {
        (self + o) * 0.5
    }
}

/// A box. During a drag its sides can swap; `norm` puts them in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bx {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}
impl Bx {
    pub fn new(l: f32, t: f32, r: f32, b: f32) -> Bx {
        Bx { l, t, r, b }
    }
    pub fn around(c: P, w: f32, h: f32) -> Bx {
        Bx::new(c.x - w / 2.0, c.y - h / 2.0, c.x + w / 2.0, c.y + h / 2.0)
    }
    pub fn of(pts: &[P]) -> Bx {
        let mut b = Bx::new(f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for q in pts {
            b.l = b.l.min(q.x);
            b.t = b.t.min(q.y);
            b.r = b.r.max(q.x);
            b.b = b.b.max(q.y);
        }
        b
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn mid(&self) -> P {
        p((self.l + self.r) / 2.0, (self.t + self.b) / 2.0)
    }
    pub fn norm(&self) -> Bx {
        Bx::new(
            self.l.min(self.r),
            self.t.min(self.b),
            self.l.max(self.r),
            self.t.max(self.b),
        )
    }
    pub fn shift(&self, d: P) -> Bx {
        Bx::new(self.l + d.x, self.t + d.y, self.r + d.x, self.b + d.y)
    }
    pub fn grow(&self, n: f32) -> Bx {
        Bx::new(self.l - n, self.t - n, self.r + n, self.b + n)
    }
    pub fn has(&self, q: P) -> bool {
        q.x >= self.l && q.x < self.r && q.y >= self.t && q.y < self.b
    }
    pub fn clip(&self, o: &Bx) -> Bx {
        Bx::new(
            self.l.clamp(o.l, o.r),
            self.t.clamp(o.t, o.b),
            self.r.clamp(o.l, o.r),
            self.b.clamp(o.t, o.b),
        )
    }
    /// A place in the box, where 0..1 goes from side to side.
    pub fn at(&self, u: P) -> P {
        p(self.l + u.x * self.w(), self.t + u.y * self.h())
    }
    pub fn part(&self, q: P) -> P {
        let d = |n: f32| if n.abs() < 0.01 { 0.01 } else { n };
        p((q.x - self.l) / d(self.w()), (q.y - self.t) / d(self.h()))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A line or an arrow, straight or bent.
    Line,
    Rect,
    Round,
    Oval,
    Bubble,
    Star,
    Polygon,
    /// Makes everything outside it darker.
    Highlight,
    Loupe,
    Text,
    /// Free lines: a sketch or a signature.
    Sketch,
    /// A marker pen over text.
    Marker,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Style {
    pub width: f32,
    pub line: Option<Rgba>,
    pub fill: Option<Rgba>,
    pub dash: bool,
    pub rough: bool,
    /// Arrow heads at the start and at the end.
    pub heads: (bool, bool),
    pub shadow: bool,
}
impl Default for Style {
    fn default() -> Style {
        Style {
            width: 3.0,
            line: Some([0.0, 0.0, 0.0, 1.0]),
            fill: None,
            dash: false,
            rough: false,
            heads: (false, false),
            shadow: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Font {
    pub name: String,
    pub size: f32,
    pub color: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// 0 left, 1 middle, 2 right.
    pub align: u8,
}
impl Default for Font {
    fn default() -> Font {
        Font {
            name: "Segoe UI Variable Display".into(),
            size: 24.0,
            color: [0.0, 0.0, 0.0, 1.0],
            bold: false,
            italic: false,
            underline: false,
            align: 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    /// The sides that move: -1 left or top, 1 right or bottom, 0 none.
    Side(i8, i8),
    Start,
    End,
    Bend,
    /// Green: radius, points, sides, zoom.
    Green,
    /// Green: the depth of a star.
    Depth,
    Tail,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub kind: Kind,
    pub bx: Bx,
    /// The ends and the middle of a line.
    pub ends: [P; 3],
    /// Lines of a sketch, as parts of the box.
    pub strokes: Vec<Vec<P>>,
    /// Points of a star, sides of a polygon.
    pub count: u32,
    /// Depth of a star, radius of round corners, zoom of a loupe.
    pub amount: f32,
    /// The tip of a speech bubble, as a part of the box.
    pub tail: P,
    pub style: Style,
    pub text: String,
    pub font: Font,
}

/// Straight pieces and curves, ready for the graphics card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    M(P),
    L(P),
    C(P, P, P),
    Z,
}

/// The distance of a control point that makes a curve a quarter circle.
const ROUND: f32 = 0.552_28;

fn round_box(b: &Bx, rx: f32, ry: f32, out: &mut Vec<Seg>) {
    let (kx, ky) = (rx * (1.0 - ROUND), ry * (1.0 - ROUND));
    out.push(Seg::M(p(b.l + rx, b.t)));
    out.push(Seg::L(p(b.r - rx, b.t)));
    out.push(Seg::C(p(b.r - kx, b.t), p(b.r, b.t + ky), p(b.r, b.t + ry)));
    out.push(Seg::L(p(b.r, b.b - ry)));
    out.push(Seg::C(p(b.r, b.b - ky), p(b.r - kx, b.b), p(b.r - rx, b.b)));
    out.push(Seg::L(p(b.l + rx, b.b)));
    out.push(Seg::C(p(b.l + kx, b.b), p(b.l, b.b - ky), p(b.l, b.b - ry)));
    out.push(Seg::L(p(b.l, b.t + ry)));
    out.push(Seg::C(p(b.l, b.t + ky), p(b.l + kx, b.t), p(b.l + rx, b.t)));
    out.push(Seg::Z);
}

/// A soft curve through all points (Catmull-Rom).
pub fn curve(pts: &[P], out: &mut Vec<Seg>) {
    let Some(first) = pts.first() else { return };
    out.push(Seg::M(*first));
    if pts.len() == 1 {
        // A dot: a line that is too short to see, with round ends.
        out.push(Seg::L(*first + p(0.01, 0.0)));
    }
    for i in 1..pts.len() {
        let at = |n: isize| pts[n.clamp(0, pts.len() as isize - 1) as usize];
        let i = i as isize;
        let (a, b, c, d) = (at(i - 2), at(i - 1), at(i), at(i + 1));
        out.push(Seg::C(
            b + (c - a) * (1.0 / 6.0),
            c - (d - b) * (1.0 / 6.0),
            c,
        ));
    }
}

/// The curve as short straight pieces, one list for each part.
pub fn flat(path: &[Seg]) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = Vec::new();
    for s in path {
        match *s {
            Seg::M(a) => out.push(vec![a]),
            Seg::L(a) => out.last_mut().unwrap().push(a),
            Seg::C(b, c, d) => {
                let l = out.last_mut().unwrap();
                let a = *l.last().unwrap();
                let n = (((b - a).len() + (c - b).len() + (d - c).len()) / 6.0).clamp(4.0, 60.0);
                let n = n as usize;
                for i in 1..=n {
                    let t = i as f32 / n as f32;
                    let u = 1.0 - t;
                    l.push(
                        a * (u * u * u)
                            + b * (3.0 * u * u * t)
                            + c * (3.0 * u * t * t)
                            + d * (t * t * t),
                    );
                }
            }
            Seg::Z => {
                let l = out.last_mut().unwrap();
                l.push(l[0]);
            }
        }
    }
    out
}

fn far_from_line(q: P, a: P, b: P) -> f32 {
    let d = b - a;
    let n = d.x * d.x + d.y * d.y;
    let t = if n == 0.0 {
        0.0
    } else {
        (((q.x - a.x) * d.x + (q.y - a.y) * d.y) / n).clamp(0.0, 1.0)
    };
    (q - (a + d * t)).len()
}

impl Mark {
    /// A new mark in the middle of the view. `k` is the scale of the picture.
    pub fn new(kind: Kind, at: P, k: f32, style: &Style, font: &Font) -> Mark {
        let (w, h) = match kind {
            Kind::Line => (110.0, 0.0),
            Kind::Bubble => (150.0, 96.0),
            Kind::Highlight => (220.0, 130.0),
            Kind::Loupe => (130.0, 130.0),
            Kind::Star | Kind::Polygon => (110.0, 110.0),
            _ => (130.0, 90.0),
        };
        let bx = Bx::around(at, w * k, h * k);
        let mut style = style.clone();
        style.width *= k;
        let mut font = font.clone();
        font.size *= k;
        if kind != Kind::Line {
            style.heads = (false, false);
        }
        if kind == Kind::Loupe {
            style.fill = None;
        }
        if matches!(kind, Kind::Text | Kind::Marker) {
            (style.line, style.shadow) = (None, false);
        }
        Mark {
            kind,
            bx,
            ends: [p(bx.l, bx.t), p(bx.r, bx.b), bx.mid()],
            strokes: Vec::new(),
            count: if kind == Kind::Star { 5 } else { 6 },
            amount: match kind {
                Kind::Star => 0.45,
                Kind::Round => 12.0 * k,
                Kind::Loupe => 2.0,
                _ => 0.0,
            },
            tail: p(0.22, 1.35),
            style,
            text: String::new(),
            font,
        }
    }

    /// Free lines from points of the picture.
    pub fn free(lines: &[Vec<P>], style: Style, font: &Font) -> Mark {
        let all: Vec<P> = lines.concat();
        let bx = Bx::of(&all);
        let mut m = Mark::new(Kind::Sketch, p(0.0, 0.0), 1.0, &style, font);
        m.style = style;
        m.style.heads = (false, false);
        m.bx = bx;
        m.strokes = lines
            .iter()
            .map(|l| l.iter().map(|q| bx.part(*q)).collect())
            .collect();
        m
    }

    pub fn is_line(&self) -> bool {
        self.kind == Kind::Line
    }
    /// Can it hold words?
    pub fn holds_text(&self) -> bool {
        !matches!(
            self.kind,
            Kind::Line | Kind::Highlight | Kind::Loupe | Kind::Sketch | Kind::Marker
        )
    }

    pub fn bounds(&self) -> Bx {
        if self.is_line() {
            return Bx::of(&self.ends);
        }
        self.bx.norm()
    }

    /// The part of a circle that a regular form with `count` corners fills.
    fn ring_box(&self) -> Bx {
        let n = self.count as f32;
        let all: Vec<P> = (0..self.count)
            .map(|i| (i as f32 / n * std::f32::consts::TAU).sin_cos())
            .map(|(s, c)| p(s, -c))
            .collect();
        Bx::of(&all)
    }
    /// Corner `i` of a star or a polygon, `f` = 1 on the outside. The form fills its box.
    fn ring(&self, i: f32, f: f32) -> P {
        let (s, c) = (i / self.count as f32 * std::f32::consts::TAU).sin_cos();
        let u = self.ring_box().part(p(s * f, -c * f));
        self.bx.norm().at(u)
    }
    /// The way back: a point of the picture as a point of the circle.
    fn on_ring(&self, q: P) -> P {
        self.ring_box().at(self.bx.norm().part(q))
    }

    fn corners(&self, depth: Option<f32>) -> Vec<Seg> {
        let mut out = Vec::new();
        for i in 0..self.count {
            let q = self.ring(i as f32, 1.0);
            out.push(if i == 0 { Seg::M(q) } else { Seg::L(q) });
            if let Some(d) = depth {
                out.push(Seg::L(self.ring(i as f32 + 0.5, d)));
            }
        }
        out.push(Seg::Z);
        out
    }

    /// The control point of a bent line, which goes through the middle handle.
    fn control(&self) -> P {
        self.ends[2] * 2.0 - self.ends[0].mid(self.ends[1])
    }

    fn head(&self) -> f32 {
        self.style.width * 3.2 + 6.0
    }

    /// The line without its heads, and one triangle for each head.
    pub fn line(&self) -> (Vec<Seg>, Vec<[P; 3]>) {
        let [mut a, mut b, _] = self.ends;
        let c = self.control();
        let mut heads = Vec::new();
        let size = self.head();
        let mut head = |tip: &mut P, from: P| {
            let d = *tip - from;
            let n = d.len().max(0.01);
            let (d, side) = (d * (size / n), p(-d.y, d.x) * (size * 0.42 / n));
            let base = *tip - d;
            heads.push([*tip, base + side, base - side]);
            *tip = *tip - d * 0.8;
        };
        if self.style.heads.0 {
            head(&mut a, c);
        }
        if self.style.heads.1 {
            head(&mut b, c);
        }
        let k = 2.0 / 3.0;
        let bend = Seg::C(a + (c - a) * k, b + (c - b) * k, b);
        (vec![Seg::M(a), bend], heads)
    }

    pub fn outline(&self) -> Vec<Seg> {
        let b = self.bx.norm();
        let mut out = Vec::new();
        match self.kind {
            Kind::Line => return self.line().0,
            Kind::Rect | Kind::Text | Kind::Highlight | Kind::Marker => {
                out.extend([
                    Seg::M(p(b.l, b.t)),
                    Seg::L(p(b.r, b.t)),
                    Seg::L(p(b.r, b.b)),
                    Seg::L(p(b.l, b.b)),
                    Seg::Z,
                ]);
            }
            Kind::Round => {
                let r = self.amount.min(b.w() / 2.0).min(b.h() / 2.0);
                round_box(&b, r, r, &mut out);
            }
            Kind::Oval | Kind::Loupe => round_box(&b, b.w() / 2.0, b.h() / 2.0, &mut out),
            Kind::Star => return self.corners(Some(self.amount)),
            Kind::Polygon => return self.corners(None),
            Kind::Bubble => {
                // A round box whose edge opens to the tip, on the side of the tip.
                let r = (b.w().min(b.h()) * 0.22).max(1.0);
                let tip = b.at(self.tail);
                let mut edge = Vec::new();
                round_box(&b, r, r, &mut edge);
                let (dx, dy) = (
                    (b.l - tip.x).max(tip.x - b.r),
                    (b.t - tip.y).max(tip.y - b.b),
                );
                if dx <= 0.0 && dy <= 0.0 {
                    return edge;
                }
                // The straight sides are the lines 1, 3, 5 and 7 of the round box.
                let side = match (dy >= dx, tip.y < b.t, tip.x > b.r) {
                    (true, true, _) => 1,
                    (true, false, _) => 5,
                    (false, _, true) => 3,
                    _ => 7,
                };
                for (i, s) in edge.iter().enumerate() {
                    if i == side {
                        let from = match edge[i - 1] {
                            Seg::M(q) | Seg::L(q) | Seg::C(_, _, q) => q,
                            Seg::Z => tip,
                        };
                        let Seg::L(to) = *s else { continue };
                        let d = to - from;
                        let n = d.len().max(0.01);
                        let half = (n * 0.16).min(b.w().min(b.h()) * 0.2) / n;
                        let near = ((tip - from).x * d.x + (tip - from).y * d.y) / (n * n);
                        let m = near.clamp(half, 1.0 - half);
                        out.push(Seg::L(from + d * (m - half)));
                        out.push(Seg::L(tip));
                        out.push(Seg::L(from + d * (m + half)));
                    }
                    out.push(*s);
                }
            }
            Kind::Sketch => {
                for l in &self.strokes {
                    let pts: Vec<P> = l.iter().map(|q| self.bx.at(*q)).collect();
                    curve(&pts, &mut out);
                }
            }
        }
        out
    }

    pub fn hit(&self, q: P, slop: f32) -> bool {
        let near = slop + self.style.width / 2.0;
        let on_line = || {
            flat(&self.outline())
                .iter()
                .any(|l| l.windows(2).any(|w| far_from_line(q, w[0], w[1]) <= near))
        };
        match self.kind {
            Kind::Line | Kind::Sketch => on_line(),
            Kind::Loupe => {
                let b = self.bounds();
                (q - b.mid()).len() <= b.w() / 2.0 + near
            }
            // An empty form is only its line, so a person can reach what is inside it.
            Kind::Rect | Kind::Round | Kind::Oval | Kind::Bubble | Kind::Star | Kind::Polygon
                if self.style.fill.is_none() && self.text.is_empty() =>
            {
                on_line()
            }
            Kind::Highlight => on_line(),
            _ => self.bounds().grow(near).has(q),
        }
    }

    /// The handles with their places. True is a green one.
    pub fn handles(&self) -> Vec<(Handle, P, bool)> {
        let b = self.bx;
        let mut out = Vec::new();
        match self.kind {
            Kind::Line => {
                return vec![
                    (Handle::Start, self.ends[0], false),
                    (Handle::End, self.ends[1], false),
                    (Handle::Bend, self.ends[2], true),
                ];
            }
            Kind::Loupe => {
                let (c, r) = (b.mid(), b.w().abs() / 2.0);
                let at = |a: f32| c + p(a.cos(), a.sin()) * r;
                // The angle shows the zoom: from 1 (top) to 6 (right).
                let a = (self.amount - 1.0) / 5.0 * std::f32::consts::FRAC_PI_2;
                return vec![
                    (Handle::Side(1, 1), at(std::f32::consts::FRAC_PI_4), false),
                    (Handle::Green, at(a - std::f32::consts::FRAC_PI_2), true),
                ];
            }
            Kind::Marker => return out,
            // Only the width of a text box is free: the words give its height.
            Kind::Text => {
                for x in [-1, 1] {
                    let u = p((x + 1) as f32 / 2.0, 0.5);
                    out.push((Handle::Side(x, 0), b.at(u), false));
                }
                return out;
            }
            _ => {}
        }
        for y in [-1i8, 0, 1] {
            for x in [-1i8, 0, 1] {
                if (x, y) != (0, 0) {
                    let u = p((x + 1) as f32 / 2.0, (y + 1) as f32 / 2.0);
                    out.push((Handle::Side(x, y), b.at(u), false));
                }
            }
        }
        let n = b.norm();
        match self.kind {
            Kind::Round => {
                let r = self.amount.min(n.w() / 2.0).min(n.h() / 2.0);
                out.push((Handle::Green, p(n.l + r.max(n.w() * 0.08), n.t), true));
            }
            Kind::Star => {
                out.push((Handle::Depth, self.ring(0.5, self.amount), true));
                out.push((Handle::Green, self.ring(1.0, 1.0), true));
            }
            Kind::Polygon => out.push((Handle::Green, self.ring(1.0, 1.0), true)),
            Kind::Bubble => out.push((Handle::Tail, b.at(self.tail), true)),
            _ => {}
        }
        out
    }

    pub fn shift(&mut self, d: P) {
        self.bx = self.bx.shift(d);
        for e in &mut self.ends {
            *e = *e + d;
        }
    }

    /// Moves a handle to `q`. `keep` (Shift) keeps the form, or steps of 45 degrees for a
    /// line; `centre` (Alt) keeps the middle at its place.
    pub fn pull(&mut self, h: Handle, from: &Mark, q: P, keep: bool, centre: bool) {
        match h {
            Handle::Start | Handle::End => {
                let (me, other) = if h == Handle::Start { (0, 1) } else { (1, 0) };
                let fixed = from.ends[other];
                let mut q = q;
                if keep {
                    let d = q - fixed;
                    let step = std::f32::consts::FRAC_PI_4;
                    let a = (d.y.atan2(d.x) / step).round() * step;
                    q = fixed + p(a.cos(), a.sin()) * d.len();
                }
                // The bend stays the same part of the line.
                let (old, new) = (from.ends[me] - fixed, q - fixed);
                let n = (old.x * old.x + old.y * old.y).max(0.01);
                let bend = from.ends[2] - fixed;
                let along = (bend.x * old.x + bend.y * old.y) / n;
                let side = (bend.y * old.x - bend.x * old.y) / n;
                self.ends[me] = q;
                self.ends[2] = fixed + new * along + p(-new.y, new.x) * side;
            }
            Handle::Bend => {
                // Close to the straight line, it snaps to it.
                let m = self.ends[0].mid(self.ends[1]);
                let near = (self.ends[0] - self.ends[1]).len() * 0.03;
                self.ends[2] = if (q - m).len() < near { m } else { q };
            }
            Handle::Tail => self.tail = self.bx.part(q),
            Handle::Depth => {
                self.amount = self.on_ring(q).len().clamp(0.1, 0.95);
            }
            Handle::Green => {
                let b = self.bx.norm();
                match self.kind {
                    Kind::Round => {
                        let most = b.w().min(b.h()) / 2.0;
                        self.amount = (q.x - b.l).clamp(0.0, most);
                    }
                    Kind::Loupe => {
                        let d = q - b.mid();
                        let a = d.y.atan2(d.x) + std::f32::consts::FRAC_PI_2;
                        let part = (a / std::f32::consts::FRAC_PI_2).clamp(0.0, 1.0);
                        self.amount = 1.0 + part * 5.0;
                    }
                    _ => {
                        // The angle to the top point gives the number of points.
                        let u = self.on_ring(q);
                        let a = u.x.atan2(-u.y).abs().max(0.05);
                        let n = (std::f32::consts::TAU / a).round();
                        self.count = (n as u32).clamp(3, 20);
                    }
                }
            }
            Handle::Side(..) if self.kind == Kind::Loupe => {
                let c = from.bx.mid();
                let d = ((q - c).len() * 2.0).max(24.0);
                self.bx = Bx::around(c, d, d);
            }
            Handle::Side(x, y) => {
                let f = from.bx;
                let mut b = f;
                match x {
                    -1 => b.l = q.x,
                    1 => b.r = q.x,
                    _ => {}
                }
                match y {
                    -1 => b.t = q.y,
                    1 => b.b = q.y,
                    _ => {}
                }
                if keep && x != 0 && y != 0 && f.w() != 0.0 && f.h() != 0.0 {
                    let k = (b.w() / f.w()).abs().max((b.h() / f.h()).abs());
                    let (w, h) = (
                        f.w().abs() * k * b.w().signum(),
                        f.h().abs() * k * b.h().signum(),
                    );
                    if x < 0 {
                        b.l = b.r - w
                    } else {
                        b.r = b.l + w
                    }
                    if y < 0 { b.t = b.b - h } else { b.b = b.t + h }
                }
                if centre {
                    let c = f.mid();
                    if x != 0 {
                        let w = if x < 0 { c.x - b.l } else { b.r - c.x };
                        (b.l, b.r) = (c.x - w, c.x + w);
                    }
                    if y != 0 {
                        let h = if y < 0 { c.y - b.t } else { b.b - c.y };
                        (b.t, b.b) = (c.y - h, c.y + h);
                    }
                }
                self.bx = b;
            }
        }
    }

    /// The same mark after a quarter turn to the left of a picture that was `w` wide.
    fn turned(&self, w: f32) -> Mark {
        let t = |q: P| p(q.y, w - q.x);
        let mut m = self.clone();
        m.ends = self.ends.map(t);
        let (a, b) = (t(p(self.bx.l, self.bx.t)), t(p(self.bx.r, self.bx.b)));
        m.bx = Bx::new(a.x, b.y, b.x, a.y);
        if self.kind == Kind::Text {
            m.bx = Bx::around(m.bx.mid(), self.bx.w(), self.bx.h());
        }
        m.tail = p(self.tail.y, 1.0 - self.tail.x);
        for l in &mut m.strokes {
            for q in l {
                *q = p(q.y, 1.0 - q.x);
            }
        }
        m
    }
}

// ---------------------------------------------------------------- sketches

/// Removes the small steps of a mouse.
pub fn smooth(pts: &[P], step: f32) -> Vec<P> {
    let mut out: Vec<P> = Vec::new();
    for q in pts {
        if out.last().is_none_or(|l| (*q - *l).len() >= step) {
            out.push(*q);
        }
    }
    if let (Some(l), true) = (pts.last(), out.len() > 1) {
        *out.last_mut().unwrap() = *l;
    }
    for _ in 0..2 {
        let old = out.clone();
        for i in 1..old.len().saturating_sub(1) {
            out[i] = (old[i - 1] + old[i] * 2.0 + old[i + 1]) * 0.25;
        }
    }
    out
}

/// The points that matter for the form (Ramer-Douglas-Peucker).
fn corners(pts: &[P], slack: f32) -> Vec<P> {
    let (Some(&a), Some(&b)) = (pts.first(), pts.last()) else {
        return Vec::new();
    };
    let far = pts
        .iter()
        .enumerate()
        .map(|(i, q)| (i, far_from_line(*q, a, b)))
        .max_by(|x, y| x.1.total_cmp(&y.1));
    match far {
        Some((i, d)) if d > slack && i > 0 && i < pts.len() - 1 => {
            let mut l = corners(&pts[..=i], slack);
            l.pop();
            l.extend(corners(&pts[i..], slack));
            l
        }
        _ => vec![a, b],
    }
}

/// The standard shape that a single stroke looks like.
pub fn recognize(pts: &[P], style: &Style, font: &Font) -> Option<Mark> {
    if pts.len() < 3 {
        return None;
    }
    let b = Bx::of(pts);
    let size = b.w().hypot(b.h());
    let long: f32 = pts.windows(2).map(|w| (w[1] - w[0]).len()).sum();
    if size < 12.0 {
        return None;
    }
    let (a, z) = (pts[0], *pts.last()?);
    let make = |kind: Kind| {
        let mut m = Mark::new(kind, b.mid(), 1.0, style, font);
        m.style = style.clone();
        m.style.heads = (false, false);
        m.bx = b;
        m
    };
    let line = |to: P, arrow: bool| {
        let mut m = make(Kind::Line);
        m.ends = [a, to, a.mid(to)];
        m.style.heads.1 = arrow;
        Some(m)
    };
    let straight = |l: &[P], to: P| {
        let n = (to - a).len();
        l.iter().all(|q| far_from_line(*q, a, to) < n * 0.06)
    };
    if straight(pts, z) && (z - a).len() > long * 0.9 {
        return line(z, false);
    }
    // An arrow: a straight shaft, then a small zigzag near its end.
    // The pen can pass the tip more than once; the first time ends the shaft.
    let far = pts.iter().map(|q| (*q - a).len()).fold(0.0, f32::max);
    let tip = pts.iter().position(|q| (*q - a).len() > far * 0.975)?;
    let shaft = (pts[tip] - a).len();
    let rest: f32 = pts[tip..].windows(2).map(|w| (w[1] - w[0]).len()).sum();
    if tip > 2
        && straight(&pts[..=tip], pts[tip])
        && rest > shaft * 0.12
        && pts[tip..]
            .iter()
            .all(|q| (*q - pts[tip]).len() < shaft * 0.5)
    {
        return line(pts[tip], true);
    }
    if (z - a).len() > size * 0.25 {
        return None;
    }
    // Closed forms. First the star that is drawn without a lift: two full turns.
    let mut c = corners_closed(pts, size * 0.07);
    let turn: f32 = (0..c.len())
        .map(|i| {
            let n = c.len();
            let (u, v) = (c[(i + 1) % n] - c[i], c[(i + 2) % n] - c[(i + 1) % n]);
            (u.x * v.y - u.y * v.x).atan2(u.x * v.x + u.y * v.y)
        })
        .sum::<f32>()
        .abs();
    if c.len() == 5 && turn > 10.0 {
        return Some(make(Kind::Star));
    }
    let n = pts.len() as f32;
    let oval = pts
        .iter()
        .map(|q| {
            let u = b.part(*q) - p(0.5, 0.5);
            (u.len() * 2.0 - 1.0).abs()
        })
        .sum::<f32>()
        / n;
    let square = pts
        .iter()
        .map(|q| {
            let u = b.part(*q);
            u.x.min(1.0 - u.x).min(u.y).min(1.0 - u.y)
        })
        .sum::<f32>()
        / n;
    if square < 0.045 && square * 2.0 < oval {
        return Some(make(Kind::Rect));
    }
    if oval < 0.09 {
        return Some(make(Kind::Oval));
    }
    c.dedup_by(|x, y| (*x - *y).len() < size * 0.08);
    let mut m = make(Kind::Polygon);
    match c.len() {
        10 => Some(make(Kind::Star)),
        k @ (3..=6) => {
            m.count = k as u32;
            // Only if the regular form is close to what was drawn.
            let form = flat(&m.outline());
            let off = pts
                .iter()
                .map(|q| {
                    form[0]
                        .windows(2)
                        .map(|w| far_from_line(*q, w[0], w[1]))
                        .fold(f32::MAX, f32::min)
                })
                .sum::<f32>()
                / n;
            (off < size * 0.06).then_some(m)
        }
        _ => None,
    }
}

fn corners_closed(pts: &[P], slack: f32) -> Vec<P> {
    // Start at the point that is farthest from the middle: it is a real corner.
    let c = Bx::of(pts).mid();
    let i = (0..pts.len())
        .max_by(|x, y| (pts[*x] - c).len().total_cmp(&(pts[*y] - c).len()))
        .unwrap_or(0);
    let mut l: Vec<P> = pts[i..].iter().chain(&pts[..=i]).copied().collect();
    l = corners(&l, slack);
    l.pop();
    l
}

// ---------------------------------------------------------------- the document

#[derive(Clone)]
struct State {
    img: Arc<Image>,
    marks: Vec<Mark>,
}

/// A picture with its marks and its history.
pub struct Doc {
    pub img: Arc<Image>,
    pub marks: Vec<Mark>,
    first: Arc<Image>,
    past: Vec<State>,
    next: Vec<State>,
}

impl Doc {
    pub fn new(img: Arc<Image>) -> Doc {
        Doc {
            first: img.clone(),
            img,
            marks: Vec::new(),
            past: Vec::new(),
            next: Vec::new(),
        }
    }
    fn state(&self) -> State {
        State {
            img: self.img.clone(),
            marks: self.marks.clone(),
        }
    }
    /// Call this before each change that a person can undo.
    pub fn note(&mut self) {
        self.past.push(self.state());
        self.next.clear();
    }
    /// Removes the last note if nothing changed after it.
    pub fn tidy(&mut self) {
        if self
            .past
            .last()
            .is_some_and(|s| s.marks == self.marks && Arc::ptr_eq(&s.img, &self.img))
        {
            self.past.pop();
        }
    }
    pub fn undo(&mut self, forward: bool) -> bool {
        let now = self.state();
        let (from, to) = if forward {
            (&mut self.next, &mut self.past)
        } else {
            (&mut self.past, &mut self.next)
        };
        let Some(s) = from.pop() else { return false };
        to.push(now);
        (self.img, self.marks) = (s.img, s.marks);
        true
    }
    pub fn changed(&self) -> bool {
        !self.marks.is_empty() || !Arc::ptr_eq(&self.first, &self.img)
    }
    pub fn revert(&mut self) {
        self.note();
        self.img = self.first.clone();
        self.marks.clear();
    }
    pub fn size(&self) -> Bx {
        Bx::new(0.0, 0.0, self.img.w as f32, self.img.h as f32)
    }
    pub fn turn(&mut self, left: bool) {
        self.note();
        for _ in 0..if left { 1 } else { 3 } {
            let w = self.img.w as f32;
            self.marks = self.marks.iter().map(|m| m.turned(w)).collect();
            self.img = Arc::new(self.img.turned_left());
        }
    }
    pub fn crop(&mut self, r: &Bx) {
        let r = r.norm().clip(&self.size());
        let (l, t) = (r.l.round() as i32, r.t.round() as i32);
        let (w, h) = (r.r.round() as i32 - l, r.b.round() as i32 - t);
        if w < 1 || h < 1 || (w, h) == (self.img.w, self.img.h) {
            return;
        }
        self.note();
        self.img = Arc::new(self.img.crop(l, t, w, h));
        for m in &mut self.marks {
            m.shift(p(-l as f32, -t as f32));
        }
    }
}

/// The lines of other marks that a moving box can align with. Gives the shift, and the
/// guide lines (x or y in the picture).
pub fn align(b: &Bx, others: &[Bx], near: f32) -> (P, Option<f32>, Option<f32>) {
    let best = |mine: [f32; 3], pick: fn(&Bx) -> [f32; 3]| {
        let mut r: Option<(f32, f32)> = None;
        for o in others {
            for to in pick(o) {
                for m in mine {
                    let d = to - m;
                    if d.abs() < near && r.is_none_or(|x| d.abs() < x.0.abs()) {
                        r = Some((d, to));
                    }
                }
            }
        }
        r
    };
    let x = |b: &Bx| [b.l, b.mid().x, b.r];
    let y = |b: &Bx| [b.t, b.mid().y, b.b];
    let (dx, dy) = (best(x(b), x), best(y(b), y));
    (
        p(dx.map_or(0.0, |d| d.0), dy.map_or(0.0, |d| d.0)),
        dx.map(|d| d.1),
        dy.map(|d| d.1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn see(pts: &[P]) -> Option<Mark> {
        recognize(pts, &Style::default(), &Font::default())
    }
    /// A path with a hand that shakes a little.
    fn hand(corners: &[P]) -> Vec<P> {
        let mut out = Vec::new();
        for w in corners.windows(2) {
            for i in 0..30 {
                let t = i as f32 / 30.0;
                let shake = ((i * 7 % 5) as f32 - 2.0) * 0.6;
                out.push(w[0] + (w[1] - w[0]) * t + p(shake, -shake));
            }
        }
        out.push(*corners.last().unwrap());
        out
    }
    fn mark(kind: Kind) -> Mark {
        Mark::new(
            kind,
            p(200.0, 200.0),
            1.0,
            &Style::default(),
            &Font::default(),
        )
    }

    #[test]
    fn sketches_become_shapes() {
        let kind = |c: &[P]| see(&hand(c)).map(|m| m.kind);
        assert_eq!(kind(&[p(0., 0.), p(200., 80.)]), Some(Kind::Line));
        let boxed = [
            p(0., 0.),
            p(200., 2.),
            p(198., 120.),
            p(3., 118.),
            p(1., 4.),
        ];
        assert_eq!(kind(&boxed), Some(Kind::Rect));
        let oval: Vec<P> = (0..=60)
            .map(|i| i as f32 / 60.0 * 6.2)
            .map(|a| p(100.0 * a.cos(), 60.0 * a.sin()))
            .collect();
        assert_eq!(see(&oval).unwrap().kind, Kind::Oval);
        let tri = [p(100., 0.), p(187., 150.), p(13., 150.), p(100., 0.)];
        let m = see(&hand(&tri)).unwrap();
        assert_eq!((m.kind, m.count), (Kind::Polygon, 3));
        let star: Vec<P> = (0..=5)
            .map(|i| (i * 2 % 5) as f32 / 5.0 * std::f32::consts::TAU)
            .map(|a| p(100.0 * a.sin(), -100.0 * a.cos()))
            .collect();
        assert_eq!(kind(&star), Some(Kind::Star));
        let arrow = [
            p(0., 0.),
            p(200., 0.),
            p(170., -25.),
            p(200., 0.),
            p(170., 25.),
        ];
        let m = see(&hand(&arrow)).unwrap();
        assert!(m.is_line() && m.style.heads == (false, true));
        assert!((m.ends[1] - p(200., 0.)).len() < 6.0);
        // A question mark is no standard shape.
        let q = [
            p(0., 40.),
            p(40., 0.),
            p(80., 40.),
            p(40., 80.),
            p(40., 130.),
        ];
        assert_eq!(kind(&q), None);
    }

    #[test]
    fn handles_change_the_right_sides() {
        let from = mark(Kind::Rect);
        let mut m = from.clone();
        m.pull(Handle::Side(1, 1), &from, p(400., 300.), false, false);
        assert_eq!((m.bx.l, m.bx.t), (from.bx.l, from.bx.t));
        assert_eq!((m.bx.r, m.bx.b), (400., 300.));
        m.pull(Handle::Side(-1, 0), &from, p(100., 0.), false, true);
        assert_eq!((m.bx.l, m.bx.r), (100., 300.));
        assert_eq!((m.bx.t, m.bx.b), (from.bx.t, from.bx.b));
        m.pull(Handle::Side(1, 1), &from, p(500., 260.), true, false);
        let (a, b) = (m.bx.w() / m.bx.h(), from.bx.w() / from.bx.h());
        assert!((a - b).abs() < 0.01);
    }

    #[test]
    fn a_bent_line_goes_through_its_handle() {
        let from = mark(Kind::Line);
        let mut m = from.clone();
        m.pull(Handle::Bend, &from, p(200., 260.), false, false);
        let l = &flat(&m.outline())[0];
        assert!(l.iter().any(|q| (*q - p(200., 260.)).len() < 3.0));
        let bent = m.clone();
        // Half the length and a quarter turn: the bend turns and shrinks too.
        let to = bent.ends[0] + p(0., 55.);
        m.pull(Handle::End, &bent, to, false, false);
        assert!((m.ends[2] - (bent.ends[0] + p(-30., 27.5))).len() < 0.1);
    }

    #[test]
    fn green_handles_change_the_form() {
        let mut m = mark(Kind::Polygon);
        let from = m.clone();
        // A quarter turn from the top point: four sides.
        m.pull(Handle::Green, &from, p(300., 200.), false, false);
        assert_eq!(m.count, 4);
        let mut m = mark(Kind::Loupe);
        let from = m.clone();
        m.pull(Handle::Green, &from, p(300., 200.), false, false);
        assert_eq!(m.amount, 6.0);
        let g = m.handles().into_iter().find(|h| h.2).unwrap().1;
        assert!((g - p(265., 200.)).len() < 0.1);
    }

    #[test]
    fn bubble_has_its_tip_on_the_edge() {
        let mut m = mark(Kind::Bubble);
        for t in [p(0.5, -0.5), p(1.6, 0.5), p(0.2, 1.4), p(-0.4, 0.5)] {
            m.tail = t;
            let tip = m.bx.at(t);
            assert!(m.outline().contains(&Seg::L(tip)));
        }
    }

    #[test]
    fn four_turns_and_undo_give_the_same() {
        let mut img = Image::black(40, 20, 1.0);
        img.px[0] = 200;
        let mut d = Doc::new(Arc::new(img));
        let mut m = Mark::new(
            Kind::Bubble,
            p(10., 5.),
            0.1,
            &Style::default(),
            &Font::default(),
        );
        m.ends[0] = p(3., 4.);
        d.marks.push(m.clone());
        d.turn(true);
        assert_eq!((d.img.w, d.img.h), (20, 40));
        // The top left pixel is at the bottom left after a turn to the left.
        assert_eq!(d.img.px[39 * 20 * 4], 200);
        assert_eq!(d.marks[0].ends[0], p(4., 37.));
        d.turn(false);
        assert_eq!(d.img.px[0], 200);
        assert!((d.marks[0].bx.l - m.bx.l).abs() < 0.01);
        assert!(d.undo(false) && d.undo(false) && !d.undo(false));
        assert!(d.undo(true));
        assert_eq!(d.img.w, 20);
    }

    #[test]
    fn crop_moves_the_marks_and_revert_brings_all_back() {
        let mut d = Doc::new(Arc::new(Image::black(100, 80, 1.0)));
        d.note();
        d.marks.push(mark(Kind::Rect));
        d.crop(&Bx::new(90., 70., 10., 20.));
        assert_eq!((d.img.w, d.img.h), (80, 50));
        assert_eq!(d.marks[0].bx.mid(), p(190., 180.));
        assert!(d.changed());
        d.revert();
        assert!(!d.changed() && d.img.w == 100);
    }

    #[test]
    fn moving_marks_snap_to_others() {
        let other = Bx::new(100., 100., 200., 200.);
        let (d, x, y) = align(&Bx::new(103., 300., 153., 350.), &[other], 5.0);
        assert_eq!((d, x, y), (p(-3., 0.), Some(100.), None));
    }
}
