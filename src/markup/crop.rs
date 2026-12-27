//! The crop frame: its handles, what a drag does with it, and how it looks. The picture
//! editor and the video editor share it. All boxes are in pixels of the picture.

use super::draw::{KNOB, knob, side_place, sides};
use super::mark::*;
use super::paint::{Painter, View};
use crate::gfx::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const WHITE: Rgba = [1.0; 4];

/// What a drag changes.
#[derive(Clone, Copy, Debug)]
pub enum Grip {
    /// A new frame from this point.
    New(P),
    Move {
        from: P,
        start: Bx,
    },
    Side {
        side: (i8, i8),
        start: Bx,
    },
}

/// The handle at a point of the window.
pub fn side_at(f: &Bx, v: &View, q: P, k: f32) -> Option<(i8, i8)> {
    let f = v.boxed(f);
    sides()
        .map(|s| (s, (side_place(&f, s) - q).len()))
        .filter(|s| s.1 < (KNOB + 7.0) * k)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|s| s.0)
}

/// The frame holds all of the picture, so a drag in it draws a new one.
pub fn is_all(f: &Bx, all: &Bx) -> bool {
    let f = f.norm();
    f.w() > all.w() - 1.0 && f.h() > all.h() - 1.0
}

/// The button goes down at a point of the window. None if a double click accepts the frame.
pub fn take(f: &Bx, all: &Bx, v: &View, q: P, k: f32, double: bool) -> Option<Grip> {
    let at = v.from(q);
    if let Some(side) = side_at(f, v, q, k) {
        return Some(Grip::Side { side, start: *f });
    }
    if f.norm().has(at) && (double || !is_all(f, all)) {
        let start = *f;
        return (!double).then_some(Grip::Move { from: at, start });
    }
    Some(Grip::New(at))
}

/// The new frame for the pointer at `at`.
pub fn pull(g: &Grip, at: P, all: &Bx, shift: bool, alt: bool) -> Bx {
    match *g {
        Grip::New(from) => {
            let mut to = p(at.x.clamp(0.0, all.r), at.y.clamp(0.0, all.b));
            let from = p(from.x.clamp(0.0, all.r), from.y.clamp(0.0, all.b));
            if shift {
                let d = to - from;
                let n = d.x.abs().min(d.y.abs());
                to = from + p(n * d.x.signum(), n * d.y.signum());
            }
            Bx::new(from.x, from.y, to.x, to.y).norm()
        }
        Grip::Move { from, start } => {
            let d = at - from;
            start.shift(p(
                d.x.clamp(-start.l, all.r - start.r),
                d.y.clamp(-start.t, all.b - start.b),
            ))
        }
        Grip::Side { side, start } => {
            // A frame changes its size in the same way as a mark.
            let (style, font) = (Style::default(), Font::default());
            let mut m = Mark::new(Kind::Rect, p(0.0, 0.0), 1.0, &style, &font);
            m.bx = start;
            let from = m.clone();
            m.pull(Handle::Side(side.0, side.1), &from, at, shift, alt);
            m.bx.norm().clip(all)
        }
    }
}

/// The frame after the button goes up. A tiny one was only a click.
pub fn settled(f: Bx, all: &Bx, v: &View, k: f32) -> Bx {
    let small = 6.0 * k / v.k;
    if f.w() < small || f.h() < small {
        *all
    } else {
        f
    }
}

/// The pointer on a side or a corner.
pub fn side_cursor(x: i8, y: i8) -> PCWSTR {
    match (x, y) {
        (0, _) => IDC_SIZENS,
        (_, 0) => IDC_SIZEWE,
        (x, y) if x == y => IDC_SIZENWSE,
        _ => IDC_SIZENESW,
    }
}
pub fn cursor(f: &Bx, all: &Bx, v: &View, q: P, k: f32) -> PCWSTR {
    if let Some((x, y)) = side_at(f, v, q, k) {
        return side_cursor(x, y);
    }
    if f.norm().has(v.from(q)) && !is_all(f, all) {
        IDC_SIZEALL
    } else {
        IDC_CROSS
    }
}

/// Draws the frame, and makes the picture around it darker. `seen` is the visible part of
/// the picture in the window.
pub fn draw(pen: &Pen, a: &Painter, f: &Bx, v: &View, seen: &Bx, k: f32, c: Rgba) -> Result<()> {
    let f = v.boxed(&f.norm());
    a.dim(pen.ctx, seen, &[f.clip(seen)], [0.0, 0.0, 0.0, 0.5])?;
    let (w, h) = (f.w() - 1.0, f.h() - 1.0);
    pen.frame(f.l + 0.5, f.t + 0.5, w, h, 0.0, k, WHITE)?;
    for s in sides() {
        knob(pen, side_place(&f, s), k, c)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: Bx = Bx {
        l: 0.0,
        t: 0.0,
        r: 100.0,
        b: 80.0,
    };

    #[test]
    fn a_frame_stays_in_the_picture() {
        let g = Grip::New(p(10.0, 10.0));
        let f = pull(&g, p(500.0, -40.0), &ALL, false, false);
        assert_eq!(f, Bx::new(10.0, 0.0, 100.0, 10.0));
        let start = Bx::new(10.0, 10.0, 40.0, 30.0);
        let g = Grip::Move {
            from: p(20.0, 20.0),
            start,
        };
        let f = pull(&g, p(900.0, -900.0), &ALL, false, false);
        assert_eq!(f, Bx::new(70.0, 0.0, 100.0, 20.0));
        let g = Grip::Side {
            side: (1, 1),
            start,
        };
        let f = pull(&g, p(60.0, 300.0), &ALL, false, false);
        assert_eq!(f, Bx::new(10.0, 10.0, 60.0, 80.0));
    }

    #[test]
    fn a_click_is_not_a_frame() {
        let v = View {
            k: 1.0,
            at: p(0.0, 0.0),
        };
        let f = settled(Bx::new(5.0, 5.0, 7.0, 60.0), &ALL, &v, 1.0);
        assert_eq!(f, ALL);
        let f = Bx::new(5.0, 5.0, 25.0, 60.0);
        assert_eq!(settled(f, &ALL, &v, 1.0), f);
    }
}
