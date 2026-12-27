//! The color panel: a field for saturation and brightness, a slider for the hue, one for
//! the opacity, and the color as text.

use super::mark::*;
use crate::gfx::*;
use crate::theme::Colors;
use windows::core::Result;

/// The half width of a knob. A slider ends that far from its sides.
pub const KNOB: f32 = 8.0;

/// A color as hue, saturation and brightness, each from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tint {
    pub h: f32,
    pub s: f32,
    pub v: f32,
}

impl Tint {
    /// Gray has no hue, and black has no saturation. They stay as they are in `self`, so a
    /// knob does not jump when the color passes through black.
    pub fn moved_to(self, c: Rgba) -> Tint {
        let [r, g, b, _] = c;
        let (most, least) = (r.max(g).max(b), r.min(g).min(b));
        let d = most - least;
        let h = if d < 1e-4 {
            self.h
        } else if most == r {
            ((g - b) / d).rem_euclid(6.0) / 6.0
        } else if most == g {
            ((b - r) / d + 2.0) / 6.0
        } else {
            ((r - g) / d + 4.0) / 6.0
        };
        let s = if most < 1e-4 { self.s } else { d / most };
        Tint { h, s, v: most }
    }
    pub fn color(self, alpha: f32) -> Rgba {
        let f = |n: f32| {
            let t = (n + self.h * 6.0) % 6.0;
            self.v * (1.0 - self.s * t.min(4.0 - t).clamp(0.0, 1.0))
        };
        [f(5.0), f(3.0), f(1.0), alpha]
    }
}

pub fn hex(c: Rgba) -> String {
    let n = |i: usize| (c[i] * 255.0).round() as u8;
    format!("{:02X}{:02X}{:02X}", n(0), n(1), n(2))
}

/// Reads "FF9500", "#ff9500" or the short form "F90".
pub fn parse(s: &str) -> Option<Rgba> {
    let s = s.trim().trim_start_matches('#');
    let d: Vec<u32> = s.chars().map(|c| c.to_digit(16)).collect::<Option<_>>()?;
    let part = |i: usize| match d.len() {
        3 => d[i] as f32 / 15.0,
        _ => (d[2 * i] * 16 + d[2 * i + 1]) as f32 / 255.0,
    };
    matches!(d.len(), 3 | 6).then(|| [part(0), part(1), part(2), 1.0])
}

/// The field: white is at the top left, black is at the bottom.
pub fn field(pen: &Pen, b: &Bx, t: Tint, k: f32) -> Result<()> {
    let r = rf(b.l * k, b.t * k, b.w() * k, b.h() * k);
    let round = 5.0 * k;
    let full = Tint {
        s: 1.0,
        v: 1.0,
        ..t
    };
    pen.fill(r.left, r.top, b.w() * k, b.h() * k, round, full.color(1.0))?;
    let white = [[1.0; 4], [1.0, 1.0, 1.0, 0.0]];
    pen.sweep(&r, round, false, &white)?;
    pen.sweep(&r, round, true, &[[0.0; 4], [0.0, 0.0, 0.0, 1.0]])?;
    let at = b.at(p(t.s, 1.0 - t.v)) * k;
    knob(pen, at, t.color(1.0), k)
}

pub fn hues(pen: &Pen, b: &Bx, t: Tint, k: f32) -> Result<()> {
    let all: Vec<Rgba> = (0..=6)
        .map(|i| {
            let h = i as f32 / 6.0;
            Tint { h, s: 1.0, v: 1.0 }.color(1.0)
        })
        .collect();
    bar(pen, b, &all, k)?;
    let full = Tint {
        s: 1.0,
        v: 1.0,
        ..t
    };
    knob(pen, along(b, t.h) * k, full.color(1.0), k)
}

pub fn opacity(pen: &Pen, b: &Bx, now: Rgba, c: &Colors, k: f32) -> Result<()> {
    let clear = [now[0], now[1], now[2], 0.0];
    let full = [now[0], now[1], now[2], 1.0];
    bar(pen, b, &[c.button, c.button], k)?;
    bar(pen, b, &[clear, full], k)?;
    knob(pen, along(b, now[3]) * k, full, k)
}

/// The place of a value on a slider.
fn along(b: &Bx, v: f32) -> P {
    p(b.l + KNOB + (b.w() - 2.0 * KNOB) * v, b.mid().y)
}

fn bar(pen: &Pen, b: &Bx, stops: &[Rgba], k: f32) -> Result<()> {
    let h = 12.0;
    let r = rf(b.l * k, (b.mid().y - h / 2.0) * k, b.w() * k, h * k);
    pen.sweep(&r, h / 2.0 * k, false, stops)
}

fn knob(pen: &Pen, at: P, c: Rgba, k: f32) -> Result<()> {
    let r = KNOB * k;
    pen.disc(at.x, at.y + 0.6 * k, r + 1.0 * k, [0.0, 0.0, 0.0, 0.22])?;
    pen.disc(at.x, at.y, r, [1.0; 4])?;
    pen.disc(at.x, at.y, r - 2.4 * k, c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_survives_the_way_through_the_tint() {
        for h in [
            "FF9500", "0A54FF", "28CD41", "94279B", "808080", "FFFFFF", "000000",
        ] {
            let c = parse(h).unwrap();
            assert_eq!(hex(Tint::default().moved_to(c).color(1.0)), h);
        }
    }

    #[test]
    fn black_and_gray_keep_the_hue() {
        let t = Tint {
            h: 0.6,
            s: 0.8,
            v: 0.0,
        };
        assert_eq!(t.moved_to([0.0, 0.0, 0.0, 1.0]), t);
        assert_eq!(t.moved_to([0.5, 0.5, 0.5, 1.0]).h, 0.6);
    }

    #[test]
    fn reads_colors_from_text() {
        assert_eq!(parse(" #f90 "), parse("FF9900"));
        assert_eq!(parse("ff99"), None);
        assert_eq!(parse("ff99zz"), None);
        assert_eq!(parse(""), None);
    }
}
