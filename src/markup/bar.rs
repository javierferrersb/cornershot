//! The one line at the top of the editor: the tools, the colors, and the buttons of the
//! window. This file says which buttons there are, where they are, and how they look.
//! All sizes here are for 100 % scale.

use super::mark::*;
use super::parts::*;
use super::{cupertino, icons};
use crate::gfx::*;
use crate::theme::{Colors, part};
use windows::core::Result;

pub const HEIGHT: f32 = 44.0;
/// The buttons need this width. With less than `FULL`, some of them go into one.
pub const MIN_WIDTH: f32 = 800.0;
pub const FULL: f32 = 1027.0;
/// The window never gets this narrow by hand, but a small display at a high scale can be.
/// With less than `MIN_WIDTH`, some buttons go into the menu "More".
#[cfg(test)]
const SMALL: f32 = 620.0;
/// An empty part of the line, to move the window.
const FREE: f32 = 36.0;

/// The width of a button, of one with a menu, and the space between two.
const SIDE: f32 = 34.0;
const WIDE: f32 = 48.0;
const GAP: f32 = 5.0;
/// The space for the thin line between two groups.
const RULE: f32 = 13.0;
const INK: f32 = 24.0;
const LINE: f32 = 28.0;
const LINES_WIDTH: f32 = LINE * 3.0 + 3.0;
/// A window for a small picture has this width: all colors, and the line widths in a menu.
pub const OPEN_WIDTH: f32 = FULL - LINES_WIDTH;

/// The colors with a button of their own.
pub const INKS: [(Rgba, &str); 7] = [
    ([0.898, 0.216, 0.173, 1.0], "Red"),
    ([0.961, 0.604, 0.043, 1.0], "Orange"),
    ([0.969, 0.824, 0.118, 1.0], "Yellow"),
    ([0.184, 0.682, 0.306, 1.0], "Green"),
    ([0.184, 0.435, 0.816, 1.0], "Blue"),
    ([0.11, 0.11, 0.118, 1.0], "Black"),
    ([1.0, 1.0, 1.0, 1.0], "White"),
];
/// The line widths with a button of their own, and how thick they look on it.
pub const LINES: [(f32, f32, &str); 3] = [
    (2.0, 1.5, "Thin Line"),
    (4.0, 3.0, "Medium Line"),
    (8.0, 5.0, "Thick Line"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Sketch,
    Shapes,
    Text,
    Marker,
    Sign,
    /// One of `INKS`.
    Ink(usize),
    /// All other colors.
    Palette,
    /// One of `LINES`.
    Line(usize),
    Lines,
    Fill,
    Type,
    Crop,
    Rotate,
    Copy,
    Share,
    More,
    Save,
    /// Only in the design "Cupertino". This one shows or hides the drawing tools.
    Markup,
    Trash,
    Revert,
    Undo,
    Redo,
    /// While the crop frame is open.
    Cancel,
    Apply,
    // The buttons of each window.
    Min,
    Max,
    Close,
}

impl Btn {
    pub fn has_menu(self) -> bool {
        matches!(
            self,
            Btn::Shapes | Btn::Sign | Btn::Palette | Btn::Lines | Btn::Fill | Btn::Type | Btn::More
        )
    }
    fn of_window(self) -> bool {
        matches!(self, Btn::Min | Btn::Max | Btn::Close)
    }
    /// The name, with the key.
    pub fn tip(self) -> &'static str {
        match self {
            Btn::Sketch => "Sketch  S",
            Btn::Shapes => "Shapes",
            Btn::Text => "Text  T",
            Btn::Marker => "Text Marker  H",
            Btn::Sign => "Signature",
            Btn::Ink(i) => INKS[i].1,
            Btn::Palette => "All Colors",
            Btn::Line(i) => LINES[i].2,
            Btn::Lines => "Line Style",
            Btn::Fill => "Fill Color",
            Btn::Type => "Font",
            Btn::Crop => "Crop  C",
            Btn::Rotate => "Rotate Left  Ctrl+L  (Alt: right)",
            Btn::Copy => "Copy the Picture  Ctrl+C",
            Btn::Share => "Share",
            Btn::More => "More",
            Btn::Save => "Save and Close  Ctrl+S",
            Btn::Markup => "Show or Hide the Tools  Ctrl+M",
            Btn::Trash => "Delete",
            Btn::Revert => "Revert to the Original",
            Btn::Cancel => "Cancel  Esc",
            Btn::Apply => "Crop  Enter",
            Btn::Undo => "Undo  Ctrl+Z",
            Btn::Redo => "Redo  Ctrl+Y",
            Btn::Min => "Minimize",
            Btn::Max => "Maximize",
            Btn::Close => "Close  Esc",
        }
    }
}

/// What the toolbar shows now.
#[derive(Clone, PartialEq)]
pub struct Look {
    pub width: f32,
    pub theme: Colors,
    pub crop: bool,
    /// There are changes.
    pub edited: bool,
    /// The drawing tools are open. The design "Redmond" always shows them.
    pub tools: bool,
    pub active: Option<Btn>,
    pub hover: Option<Btn>,
    pub down: bool,
    /// The color that the squares change.
    pub ink: Option<Rgba>,
    pub fill: Option<Rgba>,
    pub line: f32,
    /// The menu that fits to the selected mark: `Lines`, `Fill` or `Type`.
    pub style: Btn,
    /// The icon of the selected shape.
    pub shape: Option<&'static str>,
    /// The copy worked a moment ago.
    pub copied: bool,
    /// The window fills the display.
    pub full: bool,
    /// The toolbar of a video has other tools.
    pub film: Option<Film>,
}

/// What the toolbar of a video shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Film {
    pub undo: bool,
    pub redo: bool,
    /// How much of the new file is done, from 0 to 1.
    pub work: Option<f32>,
}

/// Where the buttons are, and the thin lines between the groups.
pub(super) struct Plan {
    pub places: Vec<(Btn, Bx)>,
    pub rules: Vec<f32>,
}

/// The line is too short for all buttons.
pub fn is_small(width: f32) -> bool {
    // Rounding at another scale can take a part of a point.
    width < MIN_WIDTH - 1.0
}

impl Look {
    /// The name of a button in this toolbar.
    pub fn tip(&self, b: Btn) -> &'static str {
        match b {
            Btn::Copy if self.film.is_some() => "Copy the Video  Ctrl+C",
            _ if self.theme.cupertino() => cupertino::tip(b).unwrap_or(b.tip()),
            _ => b.tip(),
        }
    }

    fn plan(&self) -> Plan {
        if self.theme.cupertino() {
            return self.cupertino_plan();
        }
        let small = self.film.is_none() && is_small(self.width);
        let (gap, free) = if small { (2.0, 20.0) } else { (GAP, FREE) };
        let (mut places, mut rules) = (Vec::new(), Vec::new());
        let high = |x: f32, w: f32| Bx::new(x, 7.0, x + w, HEIGHT - 7.0);
        // From the right side.
        let mut x = self.width;
        for b in [Btn::Close, Btn::Max, Btn::Min] {
            x -= 42.0;
            places.push((b, Bx::new(x, 0.0, x + 42.0, HEIGHT - 1.0)));
        }
        x -= 8.0;
        let main = |x: f32, w: f32| Bx::new(x, 8.0, x + w, HEIGHT - 8.0);
        if self.film.is_some_and(|f| f.work.is_some()) {
            x -= 66.0;
            places.push((Btn::Cancel, main(x, 66.0)));
            return Plan { places, rules };
        }
        if self.crop {
            x -= 60.0;
            places.push((Btn::Apply, main(x, 60.0)));
            x -= 72.0;
            places.push((Btn::Cancel, main(x, 66.0)));
        } else {
            x -= 60.0;
            places.push((Btn::Save, main(x, 60.0)));
            x -= 8.0;
            for b in [Btn::More, Btn::Share, Btn::Copy] {
                if small && b != Btn::More {
                    continue;
                }
                x -= SIDE;
                places.push((b, high(x, SIDE)));
                x -= gap;
            }
        }
        // From the left side. A narrow window shows the colors and lines as one button each.
        let right = x - free;
        let mut x = 8.0;
        let mut put = |b: Btn, w: f32, gap: f32, x: &mut f32| {
            places.push((b, high(*x, w)));
            *x += w + gap;
        };
        if self.film.is_some() {
            put(Btn::Crop, SIDE, GAP, &mut x);
            rules.push(x + 3.0);
            x += RULE;
            put(Btn::Undo, SIDE, GAP, &mut x);
            put(Btn::Redo, SIDE, GAP, &mut x);
            return Plan { places, rules };
        }
        for b in [Btn::Sketch, Btn::Shapes, Btn::Text, Btn::Marker, Btn::Sign] {
            put(b, if b.has_menu() { WIDE } else { SIDE }, gap, &mut x);
        }
        let mut rule = |x: &mut f32| {
            rules.push(*x + 3.0);
            *x += RULE;
        };
        rule(&mut x);
        // The rest: a menu, a rule, crop and rotate.
        let rest = WIDE + GAP + RULE + 2.0 * (SIDE + GAP);
        let (inks, lines) = (INK * 8.0 + GAP, LINES_WIDTH);
        let all_inks = x + inks + rest <= right;
        let all_lines = all_inks && x + inks + lines + rest <= right;
        if all_inks {
            for i in 0..INKS.len() {
                put(Btn::Ink(i), INK, 0.0, &mut x);
            }
            put(Btn::Palette, INK, GAP, &mut x);
        } else {
            put(Btn::Palette, WIDE, gap, &mut x);
        }
        // Text has no lines, but the next buttons keep their places.
        let after = x + if all_lines { lines } else { 0.0 } + WIDE + gap;
        if all_lines && self.style != Btn::Type {
            for i in 0..LINES.len() {
                put(Btn::Line(i), LINE, 0.0, &mut x);
            }
            x += 3.0;
        }
        // While the crop frame is open, "Cancel" needs this place.
        if !(small && self.crop) {
            put(self.style, WIDE, gap, &mut x);
            x = after;
        }
        rule(&mut x);
        put(Btn::Crop, SIDE, gap, &mut x);
        if !small {
            put(Btn::Rotate, SIDE, gap, &mut x);
        }
        Plan { places, rules }
    }

    pub fn hit(&self, q: P) -> Option<Btn> {
        let at = |(b, r): &(Btn, Bx)| {
            let r = if b.of_window() {
                *r
            } else {
                Bx {
                    t: 2.0,
                    b: HEIGHT - 2.0,
                    ..*r
                }
            };
            q.x >= r.l && q.x < r.r && q.y >= r.t && q.y < r.b
        };
        self.plan().places.iter().find(|i| at(i)).map(|i| i.0)
    }
    /// The place of a button. A menu without a button of its own belongs to "More".
    pub fn place(&self, b: Btn) -> Bx {
        let all = self.plan().places;
        let find = |b: Btn| all.iter().find(|i| i.0 == b).map(|i| i.1);
        find(b)
            .or(find(Btn::More))
            .or(find(Btn::Crop))
            .unwrap_or_default()
    }

    /// Where the menu of a button opens, and how far below the button its name stands.
    pub fn below(&self, b: Btn) -> (P, f32) {
        let r = self.place(b);
        if self.theme.cupertino() {
            (cupertino::below(b, &r), 4.0)
        } else {
            (p(r.l, HEIGHT), 5.0)
        }
    }

    /// The line that shows the width of the marks: the nearest one, if it is near.
    fn near_line(&self) -> Option<usize> {
        let far = |i: usize| (self.line.max(0.1) / LINES[i].0).ln().abs();
        (0..LINES.len())
            .min_by(|a, b| far(*a).total_cmp(&far(*b)))
            .filter(|i| far(*i) < 0.36)
    }

    pub fn paint(&self, pen: &Pen, k: f32) -> Result<()> {
        if self.theme.cupertino() {
            return self.cupertino_paint(pen, k);
        }
        let c = &self.theme;
        let mid = HEIGHT / 2.0;
        // Icons are softer than words.
        let ink = part(c.ink, 0.8);
        let plan = self.plan();
        // The edge between the line and the picture.
        let y = (HEIGHT * k).round() - 0.5;
        pen.line((0.0, y), (self.width * k, y), 1.0, c.line)?;
        if let Some(part) = self.film.and_then(|f| f.work) {
            self.progress(pen, k, 16.0, part)?;
        }
        for x in &plan.rules {
            let x = (x * k).round() + 0.5;
            pen.line((x, 11.0 * k), (x, (HEIGHT - 11.0) * k), 1.0, c.line)?;
        }
        let ink_of = INKS.iter().position(|i| same(Some(i.0), self.ink));
        for (b, r) in &plan.places {
            let (b, hot) = (*b, self.hover == Some(*b));
            let down = hot && self.down;
            if b.of_window() {
                self.window_button(pen, b, r, k, hot, down)?;
                continue;
            }
            match b {
                Btn::Save => {
                    main_button(pen, r, k, c, "Save", "", hot, down)?;
                    continue;
                }
                Btn::Apply => {
                    main_button(pen, r, k, c, "Crop", "", hot, down)?;
                    continue;
                }
                Btn::Cancel => {
                    let back = part(c.button, if hot { 1.7 } else { 1.0 });
                    let (x, y, w, h) = (r.l * k, r.t * k, r.w() * k, r.h() * k);
                    pen.fill(x, y, w, h, ROUND * k, back)?;
                    pen.text("Cancel", x, y, w, h, 13.0 * k, true, c.ink)?;
                    continue;
                }
                Btn::Ink(i) => {
                    let on = ink_of == Some(i);
                    if hot && !on {
                        self.lift(pen, r, k)?;
                    }
                    swatch(pen, r.mid(), k, Some(INKS[i].0), on, c)?;
                    continue;
                }
                // There is nothing to undo or to redo.
                Btn::Undo | Btn::Redo if !self.can(b) => {
                    icon_in(pen, Self::symbol(b), r, k, part(c.ink, 0.28))?;
                    continue;
                }
                _ => {}
            }
            let on = match b {
                Btn::Line(i) => self.near_line() == Some(i),
                _ => self.active == Some(b),
            };
            if let Btn::Line(i) = b {
                // The line itself says enough, so there is no line in the accent color.
                if on || hot {
                    let back = if on { c.chosen } else { c.hover };
                    let (x, y) = (r.l * k, r.t * k);
                    pen.fill(x, y, r.w() * k, r.h() * k, ROUND * k, back)?;
                }
                let h = LINES[i].1 * k;
                let (x, y) = ((r.mid().x - 7.0) * k, mid * k - h / 2.0);
                pen.fill(x, y, 14.0 * k, h, h / 2.0, c.ink)?;
                continue;
            }
            let wide = r.w() > 40.0;
            if b == Btn::Palette && !wide {
                if hot {
                    self.lift(pen, r, k)?;
                }
                // A color without its own square shows here.
                match self.ink {
                    Some(f) if ink_of.is_none() => swatch(pen, r.mid(), k, Some(f), true, c)?,
                    _ => rainbow(pen, r.mid(), k, c)?,
                }
                continue;
            }
            plate(pen, r, k, c, hot, down, on)?;
            let mut place = *r;
            if wide {
                place.r -= 13.0;
                chevron(pen, p(r.r - 11.0, mid), k, c.dim)?;
            }
            let m = place.mid();
            match b {
                Btn::Palette => swatch(pen, m, k, self.ink, false, c)?,
                Btn::Fill => swatch(pen, m, k, self.fill, false, c)?,
                Btn::Copy if self.copied => icon_in(pen, icons::TICK, &place, k, c.accent)?,
                Btn::Lines => line_sign(pen, m, k, ink)?,
                Btn::Type => type_sign(pen, &place, k, ink)?,
                Btn::Shapes => icon_in(pen, self.shape.unwrap_or(icons::SHAPES), &place, k, ink)?,
                _ => icon_in(pen, Self::symbol(b), &place, k, ink)?,
            }
        }
        Ok(())
    }

    pub(super) fn can(&self, b: Btn) -> bool {
        self.film
            .is_none_or(|f| if b == Btn::Undo { f.undo } else { f.redo })
    }

    /// While a video is written: how much is done, and a line that grows.
    pub(super) fn progress(&self, pen: &Pen, k: f32, x: f32, done: f32) -> Result<()> {
        let c = &self.theme;
        let h = (2.0 * k).round();
        let y = (HEIGHT * k).round() - h;
        pen.fill(0.0, y, self.width * k * done, h, 0.0, c.accent)?;
        let s = format!("Preparing the video: {}%", (done * 100.0).floor());
        let size = 13.0 * k;
        let y = (HEIGHT * k - size * 1.33) / 2.0;
        pen.text(&s, x * k, y, 300.0 * k, size * 2.0, size, false, c.ink)
    }

    /// A soft back behind a color below the pointer.
    fn lift(&self, pen: &Pen, r: &Bx, k: f32) -> Result<()> {
        let m = r.mid();
        let (x, y, s) = ((m.x - 11.5) * k, (m.y - 11.5) * k, 23.0 * k);
        pen.fill(x, y, s, s, 6.0 * k, part(self.theme.hover, 1.5))
    }

    fn window_button(
        &self,
        pen: &Pen,
        b: Btn,
        r: &Bx,
        k: f32,
        hot: bool,
        down: bool,
    ) -> Result<()> {
        let c = &self.theme;
        let mut ink = c.ink;
        if hot {
            let mut back = part(c.hover, if down { 0.7 } else { 1.0 });
            if b == Btn::Close {
                back = [0.769, 0.169, 0.110, if down { 0.9 } else { 1.0 }];
                ink = [1.0; 4];
            }
            pen.fill(r.l * k, 0.0, r.w() * k, r.h() * k, 0.0, back)?;
        }
        // Lines of whole pixels, as in the other windows of Windows.
        let w = k.round().max(1.0);
        let s = (10.0 * k).round();
        let (x, y) = (
            (r.mid().x * k - s / 2.0).round(),
            (r.mid().y * k - s / 2.0).round(),
        );
        let h = w / 2.0;
        match b {
            Btn::Min => pen.fill(x, y + (s / 2.0).floor(), s, w, 0.0, ink),
            Btn::Max if self.full => {
                let e = (2.0 * k).round();
                let q = s - e - w;
                pen.frame(x + h, y + e + h, q, q, k, w, ink)?;
                let up = [
                    Seg::M(p(x + e + h, y + h)),
                    Seg::L(p(x + s - h, y + h)),
                    Seg::L(p(x + s - h, y + s - e - h)),
                ];
                pen.path(&super::paint::geometry(pen.ctx, &up)?, w, ink)
            }
            Btn::Max => pen.frame(x + h, y + h, s - w, s - w, k, w, ink),
            _ => {
                pen.line((x, y), (x + s, y + s), 1.05 * k, ink)?;
                pen.line((x, y + s), (x + s, y), 1.05 * k, ink)
            }
        }
    }

    pub(super) fn symbol(b: Btn) -> &'static str {
        match b {
            Btn::Sketch => icons::SKETCH,
            Btn::Text => icons::TEXT,
            Btn::Marker => icons::MARKER,
            Btn::Sign => icons::SIGN,
            Btn::Rotate => icons::ROTATE,
            Btn::Crop => icons::CROP,
            Btn::Copy => icons::COPY,
            Btn::Share => icons::SHARE,
            Btn::Undo => icons::UNDO,
            Btn::Redo => icons::REDO,
            Btn::Markup => icons::MARKUP,
            Btn::Trash => icons::TRASH,
            _ => icons::MORE,
        }
    }
}

/// The same color; the opacity can be another one.
pub fn same(a: Option<Rgba>, b: Option<Rgba>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (0..3).all(|i| (a[i] - b[i]).abs() < 0.004),
        (a, b) => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In the design "Redmond".
    fn look(width: f32, crop: bool, style: Btn) -> Look {
        let mut theme = crate::theme::now();
        theme.design = crate::theme::Design::Redmond;
        Look {
            width,
            theme,
            crop,
            edited: true,
            tools: true,
            active: None,
            hover: None,
            down: false,
            ink: None,
            fill: None,
            line: 4.0,
            style,
            shape: None,
            copied: false,
            full: false,
            film: None,
        }
    }

    #[test]
    fn cupertino_buttons_never_overlap() {
        for width in [SMALL, 640.0, MIN_WIDTH, FULL, 1800.0] {
            for (crop, edited) in [(false, false), (false, true), (true, true)] {
                let mut l = look(width, crop, Btn::Lines);
                l.edited = edited;
                l.theme.design = crate::theme::Design::Cupertino;
                for (film, tools) in [(None, true), (None, false), (Some(Film::default()), false)] {
                    (l.film, l.tools) = (film, tools);
                    let mut b = l.plan().places;
                    b.sort_by(|a, b| a.1.l.total_cmp(&b.1.l));
                    assert_eq!(b[0].0, Btn::Close);
                    assert!(b.windows(2).all(|w| w[0].1.r <= w[1].1.l), "{width} {b:?}");
                    for (b, r) in b {
                        assert_eq!(l.hit(p(r.l + 3.0, 20.0)), Some(b));
                    }
                }
            }
        }
    }

    #[test]
    fn buttons_never_overlap() {
        for width in [SMALL, 640.0, MIN_WIDTH, 870.0, 940.0, FULL, 1800.0] {
            for crop in [false, true] {
                for style in [Btn::Lines, Btn::Fill, Btn::Type] {
                    let l = look(width, crop, style);
                    let mut b = l.plan().places;
                    b.sort_by(|a, b| a.1.l.total_cmp(&b.1.l));
                    assert!(b.windows(2).all(|w| w[0].1.r <= w[1].1.l), "{width}");
                    for (b, r) in b {
                        assert_eq!(l.hit(p(r.l + 3.0, 20.0)), Some(b));
                    }
                }
            }
        }
    }

    #[test]
    fn a_video_has_its_own_tools() {
        let mut l = look(520.0, false, Btn::Lines);
        for (crop, work) in [(false, None), (true, None), (false, Some(0.5))] {
            l.crop = crop;
            l.film = Some(Film {
                work,
                ..Default::default()
            });
            let mut b = l.plan().places;
            b.sort_by(|a, b| a.1.l.total_cmp(&b.1.l));
            assert!(b.windows(2).all(|w| w[0].1.r <= w[1].1.l));
            assert!(b.iter().all(|b| b.0 != Btn::Sketch));
            assert_eq!(b.iter().any(|b| b.0 == Btn::Crop), work.is_none());
        }
    }

    #[test]
    fn a_narrow_window_has_fewer_buttons() {
        let has = |w: f32, b: Btn| {
            look(w, false, Btn::Lines)
                .plan()
                .places
                .iter()
                .any(|i| i.0 == b)
        };
        assert!(!has(FULL - 1.0, Btn::Line(0)));
        assert!(has(FULL, Btn::Ink(0)) && has(FULL, Btn::Line(0)));
        assert!(has(OPEN_WIDTH, Btn::Ink(0)) && !has(OPEN_WIDTH, Btn::Line(0)));
        assert!(!has(MIN_WIDTH, Btn::Ink(0)) && has(MIN_WIDTH, Btn::Palette));
        assert!(!has(MIN_WIDTH, Btn::Line(0)) && has(MIN_WIDTH, Btn::Lines));
        for b in [Btn::Copy, Btn::Share, Btn::Rotate] {
            assert!(has(MIN_WIDTH, b) && !has(SMALL, b));
        }
        assert!(has(SMALL, Btn::More) && has(SMALL, Btn::Crop));
    }

    #[test]
    fn crop_keeps_its_place_for_each_kind_of_mark() {
        let x = |s: Btn| look(FULL, false, s).place(Btn::Crop).l;
        assert_eq!(x(Btn::Lines), x(Btn::Type));
        assert_eq!(x(Btn::Lines), x(Btn::Fill));
    }
}
