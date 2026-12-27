//! Small parts that the toolbars and the menus share: icons, buttons and color squares.

use super::icons;
use super::mark::*;
use super::paint::geometry;
use crate::gfx::*;
use crate::theme::{Colors, part};
use windows::core::Result;

/// The line through a square without a color.
pub const RED: Rgba = [0.95, 0.2, 0.2, 1.0];
/// The corners of buttons.
pub const ROUND: f32 = 6.0;
/// The icons in menus, and their lines.
pub const ICON: f32 = 18.0;
pub const THIN: f32 = 1.2;
/// The icons on toolbars, and their lines.
pub const TOOL: f32 = 20.0;
pub const STRONG: f32 = 1.3;

/// The curves of an icon in pixels, with its corner at `at` and `size` wide.
fn curves(s: &str, at: P, size: f32, k: f32) -> Vec<Seg> {
    let f = size / 24.0 * k;
    let q = |a: P| a * f + at * k;
    icons::path(s)
        .into_iter()
        .map(|s| match s {
            Seg::M(a) => Seg::M(q(a)),
            Seg::L(a) => Seg::L(q(a)),
            Seg::C(a, b, d) => Seg::C(q(a), q(b), q(d)),
            Seg::Z => Seg::Z,
        })
        .collect()
}

/// Draws an icon with its corner at `at` and `size` wide.
pub fn icon(pen: &Pen, s: &str, at: P, size: f32, k: f32, c: Rgba, line: f32) -> Result<()> {
    pen.path(&geometry(pen.ctx, &curves(s, at, size, k))?, line * k, c)
}

/// The same, but filled. The line makes the corners round.
pub fn solid(pen: &Pen, s: &str, at: P, size: f32, k: f32, c: Rgba, line: f32) -> Result<()> {
    let g = geometry(pen.ctx, &curves(s, at, size, k))?;
    unsafe { pen.ctx.FillGeometry(&g, &pen.ink(c)?, None) };
    pen.path(&g, line * k, c)
}

/// An icon in the middle of a button.
pub fn icon_in(pen: &Pen, s: &str, b: &Bx, k: f32, c: Rgba) -> Result<()> {
    let at = b.mid() - p(TOOL / 2.0, TOOL / 2.0);
    icon(pen, s, at, TOOL, k, c, STRONG)
}

/// The small arrow of a button with a menu.
pub fn chevron(pen: &Pen, mid: P, k: f32, c: Rgba) -> Result<()> {
    let at = mid - p(7.0, 7.2);
    icon(pen, icons::CHEVRON, at, 14.0, k, c, 1.4)
}

/// The back of a button: nothing, or a soft fill below the pointer and for the chosen one.
/// In the design "Redmond", the chosen one also has a short line in the accent color.
pub fn plate(pen: &Pen, b: &Bx, k: f32, c: &Colors, hot: bool, down: bool, on: bool) -> Result<()> {
    let fill = match (on, hot) {
        (true, _) => part(c.chosen, if hot { 1.35 } else { 1.0 }),
        (_, true) => part(c.hover, if down { 1.6 } else { 1.0 }),
        _ => return Ok(()),
    };
    pen.fill(b.l * k, b.t * k, b.w() * k, b.h() * k, ROUND * k, fill)?;
    if on && !c.cupertino() {
        let w = b.w() - 18.0;
        let (x, y) = ((b.l + 9.0) * k, (b.b - 3.0) * k);
        pen.fill(x, y, w * k, 2.0 * k, k, c.accent)?;
    }
    Ok(())
}

/// The main button of a bar: a name, and its key if it is not empty, on the accent color.
#[allow(clippy::too_many_arguments)]
pub fn main_button(
    pen: &Pen,
    b: &Bx,
    k: f32,
    c: &Colors,
    name: &str,
    key: &str,
    hot: bool,
    down: bool,
) -> Result<()> {
    let strong = match (hot, down) {
        (true, true) => 0.8,
        (true, _) => 0.9,
        _ => 1.0,
    };
    let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k, b.h() * k);
    pen.fill(x, y, w, h, ROUND * k, part(c.accent, strong))?;
    let gap = if key.is_empty() { 0.0 } else { 7.0 * k };
    let (big, small) = (13.0 * k, 11.0 * k);
    let (a, z) = (pen.text_width(name, big)?, pen.text_width(key, small)?);
    let from = x + (w - a - z - gap) / 2.0;
    let line = |size: f32| y + (h - size * 1.33) / 2.0;
    let more = 40.0 * k;
    pen.text(name, from, line(big), a + more, h, big, false, c.on)?;
    let ink = part(c.on, 0.72);
    // Both words stand on the same line.
    let at = line(big) + (big - small) * 1.06;
    pen.text(key, from + a + gap, at, z + more, h, small, false, ink)
}

/// The sign for line styles: a thin, a medium and a thick line.
pub fn line_sign(pen: &Pen, mid: P, k: f32, c: Rgba) -> Result<()> {
    for (y, h) in [(-7.0, 1.2), (-3.2, 2.4), (1.8, 3.8)] {
        let (x, y) = ((mid.x - 7.5) * k, (mid.y + y) * k);
        pen.fill(x, y, 15.0 * k, h * k, 0.5 * k, c)?;
    }
    Ok(())
}

/// The sign for fonts.
pub fn type_sign(pen: &Pen, b: &Bx, k: f32, c: Rgba) -> Result<()> {
    let (x, w) = ((b.mid().x - 14.0) * k, 28.0 * k);
    pen.text("Aa", x, b.t * k, w, b.h() * k, 15.0 * k, true, c)
}

/// A square of a color. The chosen one has a ring in the accent color around it.
pub fn swatch(pen: &Pen, mid: P, k: f32, f: Option<Rgba>, on: bool, c: &Colors) -> Result<()> {
    let s = 15.0 * k;
    let (x, y) = ((mid.x * k - s / 2.0).round(), (mid.y * k - s / 2.0).round());
    let r = 4.0 * k;
    match f {
        Some(f) => pen.fill(x, y, s, s, r, f)?,
        None => {
            let e = 3.0 * k;
            let red = [0.90, 0.22, 0.17, 1.0];
            pen.line((x + e, y + s - e), (x + s - e, y + e), 1.4 * k, red)?;
        }
    }
    pen.frame(x + 0.5, y + 0.5, s - 1.0, s - 1.0, r - 0.5, 1.0, c.ring)?;
    if on {
        let e = 3.0 * k;
        let (w, r) = (s + 2.0 * e, r + 2.6 * k);
        pen.frame(x - e, y - e, w, w, r, 2.0 * k, c.accent)?;
    }
    Ok(())
}

/// A square with all colors.
pub fn rainbow(pen: &Pen, mid: P, k: f32, c: &Colors) -> Result<()> {
    let s = 15.0 * k;
    let (x, y) = ((mid.x * k - s / 2.0).round(), (mid.y * k - s / 2.0).round());
    let all = [
        [0.96, 0.33, 0.30, 1.0],
        [0.98, 0.77, 0.25, 1.0],
        [0.30, 0.78, 0.47, 1.0],
        [0.28, 0.56, 0.95, 1.0],
        [0.72, 0.38, 0.90, 1.0],
    ];
    pen.sweep(&rf(x, y, s, s), 4.0 * k, false, &all)?;
    pen.frame(x + 0.5, y + 0.5, s - 1.0, s - 1.0, 3.5 * k, 1.0, c.ring)
}
