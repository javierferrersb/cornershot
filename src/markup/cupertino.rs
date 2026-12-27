//! The toolbar in the design "Cupertino": the button to close is at the left, words are on
//! gray buttons, and a chosen tool is blue. One button shows or hides the drawing tools.
//! The buttons do the same as those in `bar`.

use super::bar::{Btn, Look, Plan, is_small};
use super::icons;
use super::mark::*;
use super::parts::*;
use crate::gfx::*;
use crate::theme::{Colors, part};
use windows::core::Result;

const TOOLS: [&[Btn]; 3] = [
    &[Btn::Sketch, Btn::Shapes, Btn::Text, Btn::Marker, Btn::Sign],
    &[Btn::Lines, Btn::Palette, Btn::Fill, Btn::Type],
    &[Btn::Rotate, Btn::Crop],
];
const FILM_TOOLS: [&[Btn]; 2] = [&[Btn::Crop], &[Btn::Undo, Btn::Redo]];

/// The first tool starts here.
const LEFT: f32 = 46.0;
/// The space around the thin line between two groups.
const RULE: f32 = 6.0;
const SPACE: f32 = 5.0;
const EDGE: f32 = 10.0;
/// The upper and the lower side of the buttons, and their middle line.
const TOP: f32 = 8.0;
const END: f32 = 35.0;
const MID: f32 = 21.5;

fn width(b: Btn) -> f32 {
    match b {
        Btn::Close => 26.0,
        Btn::Save => 52.0,
        Btn::Apply => 54.0,
        Btn::Revert | Btn::Cancel => 60.0,
        Btn::More => 33.0,
        b if b.has_menu() => 47.0,
        _ => 33.0,
    }
}

fn word(b: Btn) -> Option<&'static str> {
    match b {
        Btn::Save => Some("Done"),
        Btn::Revert => Some("Revert"),
        Btn::Cancel => Some("Cancel"),
        Btn::Apply => Some("Crop"),
        _ => None,
    }
}

/// The names that are different here.
pub(super) fn tip(b: Btn) -> Option<&'static str> {
    Some(match b {
        Btn::Lines => "Shape Style",
        Btn::Palette => "Border Color",
        Btn::Type => "Text Style",
        Btn::Marker => "Highlight Text  H",
        Btn::Sign => "Sign",
        Btn::Save => "Done  Ctrl+S",
        _ => return None,
    })
}

/// The point below a button that its menu points to, from the left side of the button. It is
/// below the icon, and not below the small arrow beside it.
pub(super) fn below(b: Btn, place: &Bx) -> P {
    let x = if width(b) == 47.0 {
        16.0
    } else {
        place.w() / 2.0
    };
    p(place.l + x, END + 2.0)
}

impl Look {
    pub(super) fn cupertino_plan(&self) -> Plan {
        let (mut places, mut rules) = (Vec::new(), Vec::new());
        let at = |x: f32, w: f32| Bx::new(x, TOP, x + w, END);
        places.push((Btn::Close, at(EDGE, width(Btn::Close))));

        let film = self.film.is_some();
        let tools = film || self.tools;
        let small = tools && !film && is_small(self.width);
        let works = self.film.is_some_and(|f| f.work.is_some());
        let mut right: Vec<Btn> = match (works, self.crop) {
            (true, _) => vec![Btn::Cancel],
            (_, true) => vec![Btn::Cancel, Btn::Apply],
            _ if small => vec![Btn::Markup, Btn::More, Btn::Save],
            _ if film => vec![Btn::Trash, Btn::Share, Btn::Save],
            _ => vec![Btn::Markup, Btn::Trash, Btn::Share, Btn::Save],
        };
        if self.edited && !(works || self.crop || small) {
            right.insert(right.len() - 1, Btn::Revert);
        }
        let mut x = self.width - EDGE;
        for b in right.into_iter().rev() {
            x -= width(b);
            places.push((b, at(x, width(b))));
            x -= SPACE;
        }
        if works || !tools {
            return Plan { places, rules };
        }

        let groups: &[&[Btn]] = if film { &FILM_TOOLS } else { &TOOLS };
        // The same steps between all tools, also when the window is narrow. The buttons at
        // the right side can change, and the tools keep their places.
        let need: f32 = groups.concat().iter().map(|b| width(*b)).sum();
        let gap = ((self.width - need - LEFT - 250.0) / 13.0).clamp(0.0, 9.0);
        let mut x = LEFT;
        for (i, group) in groups.iter().enumerate() {
            if i > 0 {
                rules.push(x - 5.0);
            }
            for b in *group {
                if small && *b == Btn::Rotate {
                    continue;
                }
                places.push((*b, at(x, width(*b))));
                x += width(*b) + gap;
            }
            x += RULE + gap;
        }
        Plan { places, rules }
    }

    pub(super) fn cupertino_paint(&self, pen: &Pen, k: f32) -> Result<()> {
        let c = &self.theme;
        match self.film {
            Some(f) => {
                if let Some(done) = f.work {
                    self.progress(pen, k, LEFT, done)?;
                }
            }
            None if !self.tools => {
                let (x, y) = (43.0 * k, (MID - 9.5) * k);
                let (w, h) = (300.0 * k, 30.0 * k);
                pen.text("Screenshot", x, y, w, h, 13.5 * k, false, c.ink)?;
            }
            _ => {}
        }
        let plan = self.cupertino_plan();
        for x in &plan.rules {
            let x = (x * k).round() + 0.5;
            pen.line((x, 12.0 * k), (x, 31.0 * k), 1.0, c.line)?;
        }
        for (b, r) in &plan.places {
            let (b, hot) = (*b, self.hover == Some(*b));
            let can = !matches!(b, Btn::Undo | Btn::Redo) || self.can(b);
            let words = word(b);
            let main = b == Btn::Apply;
            if words.is_some() || (hot && can && b != Btn::Close) {
                let strong = match (hot, self.down) {
                    (true, true) => 2.0,
                    (true, _) => 1.5,
                    _ => 0.8,
                };
                let back = if main {
                    c.accent
                } else {
                    part(c.button, strong)
                };
                pen.fill(r.l * k, r.t * k, r.w() * k, r.h() * k, 7.0 * k, back)?;
            }
            if let Some(s) = words {
                let ink = if main { c.on } else { c.ink };
                let (y, h) = (7.0 * k, 28.0 * k);
                pen.text(s, r.l * k, y, r.w() * k, h, 13.0 * k, true, ink)?;
                continue;
            }
            if b == Btn::Close {
                self.close_dot(pen, p(r.mid().x, MID), k, hot, c)?;
                continue;
            }
            let on = self.active == Some(b) || (b == Btn::Markup && self.tools);
            let ink = match (can, on) {
                (false, _) => part(c.dim, 0.4),
                (_, true) => c.accent,
                _ => c.dim,
            };
            let menu = width(b) == 47.0;
            let l = if menu { 7.0 } else { (r.w() - 20.0) / 2.0 };
            let at = p(r.l + l, MID - 10.0);
            match b {
                Btn::Lines => {
                    for (y, h) in [(4.6, 1.2), (8.2, 2.4), (13.0, 3.6)] {
                        let (x, y) = ((at.x + 2.5) * k, (at.y + y) * k);
                        pen.fill(x, y, 15.0 * k, h * k, 0.4 * k, ink)?;
                    }
                }
                Btn::Palette => square(pen, at, k, self.ink, true, c)?,
                Btn::Fill => square(pen, at, k, self.fill, false, c)?,
                Btn::Type => {
                    let (x, y) = ((at.x - 2.0) * k, (MID - 14.0) * k);
                    pen.text("Aa", x, y, 25.0 * k, 28.0 * k, 14.5 * k, true, ink)?;
                }
                Btn::Shapes => icon(pen, icons::SHAPES, at, 20.0, k, ink, 1.25)?,
                _ => icon(pen, Self::symbol(b), at, 20.0, k, ink, 1.25)?,
            }
            if menu {
                let at = p(r.l + 29.0, MID - 8.0);
                icon(pen, icons::CHEVRON, at, 16.0, k, c.dim, 1.5)?;
            }
        }
        Ok(())
    }

    /// A dot in it says that there are changes.
    fn close_dot(&self, pen: &Pen, m: P, k: f32, hot: bool, c: &Colors) -> Result<()> {
        let back = c.solid();
        pen.disc(m.x * k, m.y * k, 7.0 * k, if hot { c.ink } else { c.dim })?;
        if self.edited && !hot {
            pen.disc(m.x * k, m.y * k, 2.2 * k, back)
        } else {
            icon(pen, icons::CROSS, m - p(9.0, 9.0), 18.0, k, back, 1.6)
        }
    }
}

/// A color button: a ring for the border color, a full square for the fill color.
fn square(pen: &Pen, at: P, k: f32, color: Option<Rgba>, ring: bool, c: &Colors) -> Result<()> {
    let (x, y, s, r) = ((at.x + 3.0) * k, (at.y + 3.0) * k, 14.0 * k, 3.0 * k);
    match color {
        Some(f) if ring => {
            let (w, e) = (3.4 * k, 4.0 * k);
            pen.frame(x + w / 2.0, y + w / 2.0, s - w, s - w, r, w, f)?;
            let i = s - e * 2.0;
            pen.frame(x + e, y + e, i, i, r / 3.0, k, c.dim)?;
        }
        Some(f) => pen.fill(x, y, s, s, r, f)?,
        None => {
            pen.fill(x, y, s, s, r, [1.0, 1.0, 1.0, 0.9])?;
            let e = 1.5 * k;
            let (a, z) = ((x + e, y + s - e), (x + s - e, y + e));
            pen.line(a, z, 1.3 * k, RED)?;
        }
    }
    pen.frame(x, y, s, s, r, 1.1 * k, c.dim)
}
