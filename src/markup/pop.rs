//! The small menus below the toolbar: shapes, lines, colors, text and signatures.
//! This file says what is in them and how it looks. `editor.rs` does the work.

use super::bar::{Btn, HEIGHT, same};
use super::faces::{self, Faces};
use super::glass::{Glass, Shade, see_through};
use super::icons;
use super::mark::*;
use super::paint::geometry;
use super::parts::*;
use super::prefs::{RECENT, Sign};
use super::tint::{self, Tint};
use crate::geom::{Moves, Pt, Rect};
use crate::gfx::*;
use crate::theme::{Colors, Design, part};
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const FADE_MS: u32 = 110;
/// The height of a line between two groups of a menu.
const ROW_GAP: f32 = 9.0;
const SOFT_GAP: f32 = 11.0;
const ROW: f32 = 28.0;
/// The space around the lines of a menu.
const PAD: f32 = 4.0;
/// The same space in the design "Cupertino", which also has other shapes for some menus.
const SOFT_PAD: f32 = 7.0;
const UI_FONT: &str = "Segoe UI Variable Text";
const WIDTHS: [f32; 7] = [1.0, 2.0, 4.0, 6.0, 8.0, 14.0, 22.0];

/// What a click in a menu does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// One of `SHAPES`.
    Shape(usize),
    /// Choice for a sketch: the free line (false) or the found shape (true).
    Sketch(bool),
    Dismiss,
    Width(f32),
    Dash,
    Rough,
    Heads(bool, bool),
    Shadow,
    Color(Option<Rgba>),
    MoreColors,
    /// A place on the opacity slider, 0..1.
    Opacity,
    /// The field for saturation and brightness.
    Tone,
    Hue,
    /// The color as text.
    Hex,
    /// Takes a color from the screen.
    Pipette,
    /// One of the last colors.
    Recent(usize),
    Fonts,
    /// The text to look for in the font list.
    Find,
    /// A row of the font list.
    Font(usize),
    /// The scroll bar of the font list.
    Bar,
    Size(f32),
    Bold,
    Italic,
    Underline,
    Align(u8),
    UseSign(usize),
    DropSign(usize),
    NewSign,
    Pad,
    PadClear,
    PadDone,
    Save,
    DontSave,
    Row(Row),
}

/// A shape with its key.
pub struct Shape {
    pub key: char,
    pub kind: Kind,
    pub arrow: bool,
    pub icon: &'static str,
    name: &'static str,
}
const fn shape(key: char, kind: Kind, icon: &'static str, name: &'static str) -> Shape {
    let arrow = key == 'A';
    Shape {
        key,
        kind,
        arrow,
        icon,
        name,
    }
}
pub const SHAPES: [Shape; 10] = [
    shape('A', Kind::Line, icons::ARROW, "Arrow"),
    shape('L', Kind::Line, icons::LINE, "Line"),
    shape('R', Kind::Rect, icons::RECT, "Box"),
    shape('U', Kind::Round, icons::ROUND, "Round Box"),
    shape('O', Kind::Oval, icons::OVAL, "Oval"),
    shape('B', Kind::Bubble, icons::BUBBLE, "Bubble"),
    shape('G', Kind::Star, icons::STAR, "Star"),
    shape('P', Kind::Polygon, icons::POLYGON, "Polygon"),
    // These two change the picture below them.
    shape('K', Kind::Highlight, icons::HIGHLIGHT, "Spotlight"),
    shape('Z', Kind::Loupe, icons::LOUPE, "Loupe"),
];
const FIRST_SPECIAL: usize = 8;

/// A line of the menu of a right click, or of the menu "More".
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Cut,
    Copy,
    Duplicate,
    Delete,
    Front,
    Back,
    CopyText,
    CopyImage,
    ShareImage,
    CopySubject,
    ShareSubject,
    Undo,
    Redo,
    FillColor,
    LineStyle,
    Font,
    Rotate,
    Revert,
    DeletePicture,
    CopyVideo,
    ShareVideo,
    DeleteVideo,
}

/// None is a line between two groups.
pub type Rows = &'static [Option<Row>];
pub const MARK_ROWS: Rows = &[
    Some(Row::Cut),
    Some(Row::Copy),
    Some(Row::Duplicate),
    Some(Row::Delete),
    None,
    Some(Row::Front),
    Some(Row::Back),
];
pub const PICTURE_ROWS: Rows = &[Some(Row::CopyImage), Some(Row::ShareImage)];
pub const SUBJECT_ROWS: Rows = &[
    Some(Row::CopySubject),
    Some(Row::ShareSubject),
    None,
    Some(Row::CopyImage),
    Some(Row::ShareImage),
];
pub const VIDEO_ROWS: Rows = &[Some(Row::CopyVideo), Some(Row::ShareVideo)];
pub const TEXT_ROWS: Rows = &[
    Some(Row::CopyText),
    None,
    Some(Row::CopyImage),
    Some(Row::ShareImage),
];

impl Row {
    /// The icon, the name and the key.
    fn look(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Row::Cut => (icons::CUT, "Cut", "Ctrl X"),
            Row::Copy => (icons::COPY, "Copy", "Ctrl C"),
            Row::Duplicate => (icons::TWICE, "Duplicate", "Ctrl D"),
            Row::Delete => (icons::TRASH, "Delete", "Del"),
            Row::Front => (icons::FRONT, "Bring to Front", ""),
            Row::Back => (icons::BACK, "Send to Back", ""),
            Row::CopyText => (icons::LIVE_TEXT, "Copy Text", "Ctrl C"),
            Row::CopyImage => (icons::COPY, "Copy Image", ""),
            Row::ShareImage => (icons::SHARE, "Share Image…", ""),
            Row::CopySubject => (icons::COPY, "Copy Subject", ""),
            Row::ShareSubject => (icons::SHARE, "Share Subject…", ""),
            Row::Undo => (icons::UNDO, "Undo", "Ctrl Z"),
            Row::Redo => (icons::REDO, "Redo", "Ctrl Y"),
            Row::FillColor => (icons::FILL, "Fill Color", ""),
            Row::LineStyle => (icons::LINES, "Line Style", ""),
            Row::Font => (icons::TYPE, "Font", ""),
            Row::Rotate => (icons::ROTATE, "Rotate Left", "Ctrl L"),
            Row::Revert => (icons::REVERT, "Revert to Original", ""),
            Row::DeletePicture => (icons::TRASH, "Delete Screenshot", ""),
            Row::CopyVideo => (icons::COPY, "Copy Video", "Ctrl C"),
            Row::ShareVideo => (icons::SHARE, "Share Video…", ""),
            Row::DeleteVideo => (icons::TRASH, "Delete Recording", ""),
        }
    }
}

impl Row {
    /// In the design "Cupertino", only the lines for a whole picture have an icon.
    fn shows_icon(self) -> bool {
        matches!(
            self,
            Row::CopyText | Row::CopyImage | Row::ShareImage | Row::CopyVideo | Row::ShareVideo
        )
    }
}

/// The menus that are a list of names. None is a line between two groups.
fn list(menu: Menu, m: &Model) -> Option<(f32, Vec<Option<Act>>)> {
    let row = |r: Row| Some(Act::Row(r));
    match menu {
        Menu::Rows => Some((
            if m.cupertino() { 184.0 } else { 206.0 },
            m.choice.rows.iter().map(|r| r.map(Act::Row)).collect(),
        )),
        Menu::Of(Btn::Shapes) if !m.cupertino() => {
            let mut all: Vec<_> = (0..SHAPES.len()).map(|i| Some(Act::Shape(i))).collect();
            all.insert(FIRST_SPECIAL, None);
            Some((168.0, all))
        }
        Menu::Of(Btn::More) => {
            let mut all = vec![row(Row::Undo), row(Row::Redo), None];
            if m.small {
                all.extend([Row::CopyImage, Row::ShareImage, Row::Rotate].map(row));
                all.push(None);
            }
            if !m.film {
                all.extend([Row::FillColor, Row::LineStyle, Row::Font].map(row));
                all.push(None);
            }
            if m.edited {
                all.push(row(Row::Revert));
            }
            all.push(row(if m.film {
                Row::DeleteVideo
            } else {
                Row::DeletePicture
            }));
            Some((206.0, all))
        }
        _ => None,
    }
}

/// The question before a window with changes closes, with the heights of its two texts. In
/// the design "Cupertino", it is narrow and has the sign of the drawing tools at the top.
#[derive(Clone, Default)]
pub struct Ask {
    design: Design,
    title: String,
    high: (f32, f32),
}

impl Ask {
    pub fn about(g: &Gfx, file: &str, design: Design) -> Ask {
        let title = match design {
            Design::Redmond => format!("Save the changes to “{file}”?"),
            Design::Cupertino => {
                format!("Do you want to save the changes made to the document “{file}”?")
            }
        };
        let mut ask = Ask {
            design,
            title,
            high: (0.0, 0.0),
        };
        let high = |s: &str, size, bold| {
            // A little less wide, so that rounding can't add a line at another scale.
            let l = block(&g.dwrite, s, ask.wide() - 1.5, size, bold);
            l.and_then(|l| block_height(&l)).unwrap_or(60.0)
        };
        ask.high = (
            high(&ask.title, ask.size(), true),
            high(ask.text(), 13.0, false),
        );
        ask
    }
    fn soft(&self) -> bool {
        self.design == Design::Cupertino
    }
    fn text(&self) -> &'static str {
        if self.soft() {
            "Your changes will be lost if you don’t save them. You can’t undo this action."
        } else {
            "If you don’t save them, they are lost."
        }
    }
    /// The width of the texts.
    fn wide(&self) -> f32 {
        if self.soft() { 212.0 } else { 324.0 }
    }
    /// The size of the title.
    fn size(&self) -> f32 {
        if self.soft() { 13.5 } else { 15.0 }
    }
    /// The corner of the title.
    fn title_at(&self) -> P {
        if self.soft() {
            p(22.0, 94.0)
        } else {
            p(20.0, 18.0)
        }
    }
    fn text_at(&self) -> f32 {
        self.title_at().y + self.high.0 + 8.0
    }
}

impl Act {
    /// A person holds the button down on it and moves.
    pub fn slides(self) -> bool {
        matches!(self, Act::Opacity | Act::Tone | Act::Hue | Act::Bar)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Menu {
    Of(Btn),
    /// The colors to choose from, for the line, the fill or a marker.
    Tones(Btn),
    /// The color panel for the color of this button.
    Colors(Btn),
    Fonts,
    /// Below the sketch button, after a drawing.
    Sketch,
    /// The field for a new signature.
    Pad,
    /// The question before a window with changes closes.
    Ask,
    /// The menu of a right click.
    Rows,
}

impl Menu {
    /// What it changes.
    pub fn btn(self) -> Btn {
        match self {
            Menu::Of(b) | Menu::Colors(b) | Menu::Tones(b) => b,
            Menu::Fonts => Btn::Type,
            Menu::Sketch => Btn::Sketch,
            Menu::Pad => Btn::Sign,
            Menu::Ask | Menu::Rows => Btn::Close,
        }
    }
    /// The button that it opens from.
    pub fn home(self) -> Btn {
        match self {
            Menu::Colors(b) | Menu::Tones(b) if b != Btn::Fill => Btn::Palette,
            m => m.btn(),
        }
    }
}

/// What the color panel and the font list remember while they are open.
#[derive(Clone, Default)]
pub struct Choice {
    pub tint: Tint,
    /// The start of a color that a person types.
    pub typed: Option<String>,
    /// The panel changed the color.
    pub used: bool,
    pub faces: Option<Faces>,
    pub ask: Ask,
    /// The lines for a right click, and its place in the window.
    pub rows: Rows,
    pub at: P,
}

/// The values that the menus show.
#[derive(Clone)]
pub struct Model {
    pub style: Style,
    pub font: Font,
    pub signs: Vec<Sign>,
    /// The free line and the found shape.
    pub sketch: Option<(Mark, Mark, bool)>,
    /// Lines on the field for a signature, 0..1.
    pub pad: Vec<Vec<P>>,
    pub choice: Choice,
    pub recent: Vec<Rgba>,
    /// The color of the text marker.
    pub marker: Rgba,
    /// The last shape, one of `SHAPES`.
    pub shape: usize,
    /// The picture has changes.
    pub edited: bool,
    /// It is a video.
    pub film: bool,
    /// The toolbar has no place for all buttons.
    pub small: bool,
    pub design: Design,
}

impl Model {
    fn cupertino(&self) -> bool {
        self.design == Design::Cupertino
    }
    /// The color that a button changes.
    pub fn now(&self, b: Btn) -> Option<Rgba> {
        match b {
            Btn::Lines => self.style.line,
            Btn::Fill => self.style.fill,
            Btn::Marker => Some(self.marker),
            _ => Some(self.font.color),
        }
    }
}

type Cell = (Act, Bx);

/// The colors of the menu: the clear ones, then grays, then a table of tones.
fn palette() -> Vec<Rgba> {
    let hex = |h: u32| {
        let c = |s: u32| (h >> s & 255) as f32 / 255.0;
        [c(16), c(8), c(0), 1.0]
    };
    let mut out: Vec<Rgba> = [
        0xFF3B30, 0xFF9500, 0xFFE600, 0x28CD41, 0x00D5E0, 0x0A54FF, 0xFF3CF0, 0x94279B, 0xA2703F,
        0xFFFFFF, 0x808080, 0x000000,
    ]
    .map(hex)
    .to_vec();
    out.extend((0..12).map(|i| {
        let v = 1.0 - i as f32 / 11.0;
        [v, v, v, 1.0]
    }));
    let hues = [
        195.0, 218.0, 256.0, 285.0, 336.0, 4.0, 17.0, 32.0, 43.0, 55.0, 66.0, 96.0,
    ];
    for light in [0.14, 0.21, 0.28, 0.36, 0.44, 0.54, 0.64, 0.75, 0.86f32] {
        for h in hues {
            // From hue and lightness to red, green and blue.
            let a = 0.94 * light.min(1.0 - light);
            let f = |n: f32| {
                let t = (n + h / 30.0) % 12.0;
                light - a * (t - 3.0).min(9.0 - t).clamp(-1.0, 1.0)
            };
            out.push([f(0.0), f(8.0), f(4.0), 1.0]);
        }
    }
    out
}

/// The size of a menu and its parts, at 100 %.
fn plan(menu: Menu, m: &Model) -> (f32, f32, Vec<Cell>) {
    let mut out: Vec<Cell> = Vec::new();
    let b = |x: f32, y: f32, w: f32, h: f32| Bx::new(x, y, x + w, y + h);
    if let Some((w, all)) = list(menu, m) {
        let (side, pad, gap) = if m.cupertino() {
            (6.0, SOFT_PAD, SOFT_GAP)
        } else {
            (PAD, PAD, ROW_GAP)
        };
        let mut y = pad;
        for a in all {
            if let Some(a) = a {
                out.push((a, b(side, y, w - 2.0 * side, ROW)));
            }
            y += if a.is_some() { ROW } else { gap };
        }
        return (w, y + pad, out);
    }
    let soft = m.cupertino();
    match menu {
        Menu::Of(Btn::Shapes) => {
            // The line comes before the arrow.
            for (i, shape) in [1, 0, 2, 3, 4, 5, 6, 7, 8, 9].into_iter().enumerate() {
                let (c, r) = ((i % 2) as f32, (i / 2) as f32);
                let y = 8.0 + r * 36.0 + if i >= FIRST_SPECIAL { 11.0 } else { 0.0 };
                out.push((Act::Shape(shape), b(8.0 + c * 36.0, y, 34.0, 34.0)));
            }
            (86.0, 205.0, out)
        }
        Menu::Sketch => {
            let e = if soft { 6.0 } else { 4.0 };
            let l = [Act::Dismiss, Act::Sketch(false), Act::Sketch(true)];
            for (i, a) in l.into_iter().enumerate() {
                out.push((a, b(e, e + i as f32 * 38.0, 36.0, 36.0)));
            }
            (36.0 + 2.0 * e, 112.0 + 2.0 * e, out)
        }
        Menu::Of(Btn::Lines) => {
            let (side, pad) = if soft { (6.0, SOFT_PAD) } else { (PAD, PAD) };
            let mut y = pad;
            let mut row = |a: Act, h: f32, space: f32| {
                out.push((a, b(side, y, 140.0 - 2.0 * side, h)));
                y += h + space;
            };
            for (i, w) in WIDTHS.into_iter().enumerate() {
                let last = i == WIDTHS.len() - 1;
                row(Act::Width(w), 27.0, if last { 9.0 } else { 0.0 });
            }
            row(Act::Dash, 27.0, 0.0);
            row(Act::Rough, 27.0, 9.0);
            for (a, z) in [(false, false), (true, false), (false, true), (true, true)] {
                row(Act::Heads(a, z), 25.0, if a && z { 9.0 } else { 0.0 });
            }
            row(Act::Shadow, 29.0, 0.0);
            (140.0, y + pad, out)
        }
        Menu::Tones(btn) => {
            // A marker needs a color, but a line and an area do not.
            let clear = matches!(btn, Btn::Fill | Btn::Lines);
            let name = clear && !soft;
            if name {
                out.push((Act::Color(None), b(10.0, 10.0, 216.0, 26.0)));
            }
            let end = tones(
                &mut out,
                10.0,
                if name { 44.0 } else { 10.0 },
                clear && soft,
            );
            out.push((Act::Opacity, b(74.0, end + 8.0, 118.0, 22.0)));
            out.push((Act::MoreColors, b(10.0, end + 36.0, 216.0, 26.0)));
            (236.0, end + 72.0, out)
        }
        Menu::Colors(_) => {
            out.push((Act::Tone, b(12.0, 12.0, 216.0, 144.0)));
            out.push((Act::Hue, b(12.0, 166.0, 216.0, 18.0)));
            out.push((Act::Opacity, b(12.0, 190.0, 216.0, 18.0)));
            out.push((Act::Hex, b(48.0, 218.0, 94.0, 28.0)));
            out.push((Act::Pipette, b(196.0, 218.0, 32.0, 28.0)));
            for i in 0..m.recent.len().min(RECENT) {
                out.push((Act::Recent(i), last_color(i)));
            }
            (240.0, 288.0, out)
        }
        Menu::Fonts => {
            let high = m.choice.faces.as_ref().map_or(faces::VIEW, Faces::view);
            let view = b(6.0, 46.0, 248.0, high);
            out.push((Act::Find, b(10.0, 10.0, 240.0, 28.0)));
            if let Some(f) = &m.choice.faces {
                if f.bar().is_some() {
                    out.push((Act::Bar, b(243.0, view.t, 11.0, view.h())));
                }
                for i in f.seen() {
                    let row = b(view.l, view.t + f.y(i), 248.0, faces::ROW).clip(&view);
                    if row.h() > 0.0 {
                        out.push((Act::Font(i), row));
                    }
                }
            }
            (260.0, view.b + 6.0, out)
        }
        Menu::Of(Btn::Type) => {
            out.push((Act::Fonts, b(10.0, 10.0, 150.0, 28.0)));
            out.push((Act::Size(-1.0), b(168.0, 10.0, 18.0, 28.0)));
            out.push((Act::Size(1.0), b(208.0, 10.0, 18.0, 28.0)));
            for (i, a) in [Act::Bold, Act::Italic, Act::Underline]
                .into_iter()
                .enumerate()
            {
                out.push((a, b(10.0 + i as f32 * 34.0, 46.0, 32.0, 28.0)));
            }
            for i in 0..3u8 {
                out.push((Act::Align(i), b(124.0 + i as f32 * 34.0, 46.0, 32.0, 28.0)));
            }
            let end = tones(&mut out, 10.0, 84.0, false);
            out.push((Act::MoreColors, b(10.0, end + 8.0, 216.0, 26.0)));
            (236.0, end + 44.0, out)
        }
        Menu::Of(Btn::Sign) => {
            let mut y = 8.0;
            for i in 0..m.signs.len() {
                out.push((Act::DropSign(i), b(176.0, y + 16.0, 24.0, 24.0)));
                out.push((Act::UseSign(i), b(8.0, y, 200.0, 56.0)));
                y += 58.0;
            }
            out.push((Act::NewSign, b(8.0, y, 200.0, 30.0)));
            (216.0, y + 38.0, out)
        }
        Menu::Pad => {
            out.push((Act::Pad, b(12.0, 34.0, 396.0, 170.0)));
            out.push((Act::PadClear, b(12.0, 214.0, 70.0, 28.0)));
            // Each system has its own order for these two.
            let (done, stop) = if soft { (338.0, 262.0) } else { (262.0, 338.0) };
            out.push((Act::PadDone, b(done, 214.0, 70.0, 28.0)));
            out.push((Act::Dismiss, b(stop, 214.0, 70.0, 28.0)));
            (420.0, 254.0, out)
        }
        Menu::Ask if m.choice.ask.soft() => {
            let mut y = m.choice.ask.text_at() + m.choice.ask.high.1 + 16.0;
            for a in [Act::Save, Act::DontSave, Act::Dismiss] {
                out.push((a, b(16.0, y, 224.0, 28.0)));
                y += 33.0;
            }
            (256.0, y + 11.0, out)
        }
        Menu::Ask => {
            let y = m.choice.ask.text_at() + m.choice.ask.high.1 + 20.0;
            for (i, a) in [Act::Save, Act::DontSave, Act::Dismiss].iter().enumerate() {
                out.push((*a, b(20.0 + i as f32 * 110.0, y, 102.0, 30.0)));
            }
            (362.0, y + 50.0, out)
        }
        Menu::Of(_) | Menu::Rows => (10.0, 10.0, out),
    }
}

/// The place of one of the last colors in the color panel.
fn last_color(i: usize) -> Bx {
    let x = 12.0 + i as f32 * 24.5;
    Bx::new(x, 256.0, x + 20.0, 276.0)
}

/// With `clear`, a square without a color comes before the grays.
fn tones(out: &mut Vec<Cell>, x: f32, y: f32, clear: bool) -> f32 {
    let mut end = y;
    let mut all: Vec<Option<Rgba>> = palette().into_iter().map(Some).collect();
    if clear {
        all[12] = None;
        for i in 0..11 {
            let v = 1.0 - i as f32 / 10.0;
            all[13 + i] = Some([v, v, v, 1.0]);
        }
    }
    for (i, c) in all.into_iter().enumerate() {
        let (cx, r) = ((i % 12) as f32, (i / 12) as f32);
        let y = y + r * 16.0 + if r > 0.0 { 6.0 } else { 0.0 };
        out.push((
            Act::Color(c),
            Bx::new(x + cx * 18.0, y, x + cx * 18.0 + 18.0, y + 16.0),
        ));
        end = y + 16.0;
    }
    end
}

/// Where a small window opens.
#[derive(Clone, Copy)]
pub struct Place {
    /// The point on the screen that it belongs to.
    pub at: Pt,
    pub k: f32,
    pub work: Rect,
    pub theme: Colors,
}

pub struct Pop {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    body: ContainerVisual,
    glass: Glass,
    shade: Shade,
    size: (f32, f32),
    /// It is above the toolbar.
    up: bool,
    pic: Picture,
    pub menu: Menu,
    cells: Vec<Cell>,
    hover: Option<Act>,
    /// The chosen line blinks before its work starts.
    blink: Option<Act>,
    /// The pointer, until a key moves the choice.
    pub mouse: Option<P>,
    pub moves: Moves<P>,
    k: f32,
    reach: f32,
    theme: Colors,
}

impl Pop {
    pub fn open(g: &Gfx, hwnd: HWND, menu: Menu, m: &Model, place: &Place) -> Result<Pop> {
        let Place { at, k, work, theme } = *place;
        let (w, h, cells) = plan(menu, m);
        let (w, h) = ((w * k).round(), (h * k).round());
        see_through(hwnd);
        let (target, root) = g.attach(hwnd)?;
        let soft = theme.cupertino();
        let r = if soft && menu == Menu::Ask {
            22.0 * k
        } else {
            theme.design.menu() * k
        };
        let shade = Shade::new(g, r, k, true)?;
        shade.size(w, h)?;
        let glass = Glass::new(g, r, theme.menu, theme.edge)?;
        glass.size(w, h)?;
        let pic = g.picture(w, h)?;
        let reach = shade.reach;
        let body = g.comp.CreateContainerVisual()?;
        let c = body.Children()?;
        for v in [
            &glass.root.cast()?,
            &pic.sprite.cast::<windows::UI::Composition::Visual>()?,
        ] {
            v.SetOffset(v3(reach, reach))?;
        }
        c.InsertAtTop(&shade.sprite)?;
        c.InsertAtTop(&glass.root)?;
        c.InsertAtTop(&pic.sprite)?;
        root.Children()?.InsertAtTop(&body)?;
        // Most menus open below the left side of their button, or below its middle.
        let (left, down) = match menu {
            Menu::Rows => (0.0, 0.0),
            Menu::Ask => (w / 2.0, -h / 2.0),
            _ if soft => (w / 2.0, 3.0 * k),
            _ => (0.0, 2.0 * k),
        };
        let l = (at.x - left as i32).clamp(work.l + 6, (work.r - w as i32 - 6).max(work.l + 6));
        let below = (at.y + down as i32).min(work.b - h as i32 - 6);
        // Without room below, a menu opens above the toolbar and not on its buttons.
        let high = if soft { HEIGHT - 4.0 } else { HEIGHT + 2.0 };
        let above = at.y - (high * k + h) as i32;
        let button = !matches!(menu, Menu::Rows | Menu::Ask);
        let up = button && below < at.y && above >= work.t + 6;
        let t = if up { above } else { below.max(work.t + 6) };
        let q = reach as i32;
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                l - q,
                t - q,
                w as i32 + 2 * q,
                h as i32 + 2 * q,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )?;
        }
        // It grows out of its button.
        let mid = match menu {
            Menu::Ask => h / 2.0,
            _ if up => h,
            _ => 0.0,
        };
        body.SetCenterPoint(v3((at.x - l) as f32 + reach, mid + reach))?;
        body.SetOpacity(0.0)?;
        let small = if soft { 0.9 } else { 0.95 };
        body.SetScale(v3s(small, small, 1.0))?;
        g.fade(&body, 1.0, FADE_MS)?;
        g.grow(&body, 1.0, 170)?;
        let mut pop = Pop {
            hwnd,
            _target: target,
            body,
            glass,
            shade,
            size: (w, h),
            up,
            pic,
            menu,
            cells,
            hover: None,
            blink: None,
            mouse: None,
            moves: Moves::default(),
            k,
            reach,
            theme,
        };
        pop.paint(m)?;
        Ok(pop)
    }
    pub fn close(&self, g: &Gfx) -> Result<()> {
        g.fade(&self.body, 0.0, FADE_MS - 30)
    }
    fn local(&self, q: P) -> P {
        (q - p(self.reach, self.reach)) * (1.0 / self.k)
    }
    /// A place on the screen is on the menu, not on its shadow.
    pub fn covers(&self, at: Pt) -> bool {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        let edge = self.reach as i32;
        Rect::new(r.left + edge, r.top + edge, r.right - edge, r.bottom - edge).has(at)
    }
    pub fn hit(&self, q: P) -> Option<Act> {
        // The choice is made.
        if self.blink.is_some() {
            return None;
        }
        let q = self.local(q);
        self.cells.iter().find(|c| c.1.has(q)).map(|c| c.0)
    }
    /// The pointer is on an option for the subject of the picture.
    pub fn on_subject(&self) -> bool {
        let of = |r| self.hover == Some(Act::Row(r));
        of(Row::CopySubject) || of(Row::ShareSubject)
    }
    /// The place in a part of the menu, from 0 to 1.
    pub fn part(&self, a: Act, q: P) -> P {
        let q = self.local(q);
        let b = self.cells.iter().find(|c| c.0 == a).map(|c| c.1);
        let mut b = b.unwrap_or_default();
        if matches!(a, Act::Hue | Act::Opacity) {
            (b.l, b.r) = (b.l + tint::KNOB, b.r - tint::KNOB);
        }
        let u = b.part(q);
        p(u.x.clamp(0.0, 1.0), u.y.clamp(0.0, 1.0))
    }
    pub fn point(&mut self, q: Option<P>, m: &Model) -> Result<()> {
        if self.blink.is_some() {
            return Ok(());
        }
        self.mouse = q;
        let now = q.and_then(|q| self.hit(q));
        if now != self.hover {
            self.hover = now;
            self.paint(m)?;
        }
        Ok(())
    }

    /// Lets a line of a menu blink. False if this menu does not do that.
    pub fn start_blink(&mut self, a: Act, m: &Model) -> Result<bool> {
        if !self.theme.cupertino() || !matches!(a, Act::Row(_)) {
            return Ok(false);
        }
        self.blink = Some(a);
        self.hover = None;
        self.paint(m)?;
        Ok(true)
    }
    /// The next step. True if there are more; else the choice is ready.
    pub fn step_blink(&mut self, m: &Model) -> Result<bool> {
        if self.blink.is_none() || self.hover.is_some() {
            return Ok(false);
        }
        self.hover = self.blink;
        self.paint(m)?;
        Ok(true)
    }
    pub fn blinked(&self) -> Option<Act> {
        self.blink
    }

    fn resize(&mut self, w: f32, h: f32) -> Result<()> {
        if self.size == (w, h) {
            return Ok(());
        }
        let less = self.size.1 - h;
        self.size = (w, h);
        self.shade.size(w, h)?;
        self.glass.size(w, h)?;
        self.pic.resize(w, h)?;
        let q = 2.0 * self.reach;
        let how = SWP_NOZORDER | SWP_NOACTIVATE;
        let (w, h) = ((w + q) as i32, (h + q) as i32);
        // Above the toolbar, the lower edge stays at its place.
        let down = if self.up { less as i32 } else { 0 };
        let mut r = RECT::default();
        unsafe {
            GetWindowRect(self.hwnd, &mut r)?;
            SetWindowPos(self.hwnd, None, r.left, r.top + down, w, h, how)
        }
    }

    pub fn paint(&mut self, m: &Model) -> Result<()> {
        if self.menu == Menu::Fonts {
            // The rows move.
            let (w, h, cells) = plan(self.menu, m);
            self.cells = cells;
            self.resize((w * self.k).round(), (h * self.k).round())?;
        }
        let (c, k) = (self.theme, self.k);
        self.pic.draw(|pen| {
            for (a, b) in &self.cells {
                self.cell(pen, *a, b, m, &c)?;
            }
            let rule = |y: f32, w: f32| {
                let y = (y * k).round() + 0.5;
                pen.line((10.0 * k, y), ((w - 10.0) * k, y), 1.0, c.line)
            };
            if let Some((w, all)) = list(self.menu, m) {
                let (mut y, gap) = if c.cupertino() {
                    (SOFT_PAD, SOFT_GAP)
                } else {
                    (PAD, ROW_GAP)
                };
                for a in all {
                    if a.is_none() {
                        rule(y + gap / 2.0, w)?;
                    }
                    y += if a.is_some() { ROW } else { gap };
                }
                return Ok(());
            }
            match self.menu {
                Menu::Of(Btn::Shapes) => rule(157.0, 86.0)?,
                Menu::Of(Btn::Lines) => {
                    let down = if c.cupertino() { SOFT_PAD - PAD } else { 0.0 };
                    for y in [197.5, 260.5, 369.5] {
                        rule(y + down, 140.0)?;
                    }
                }
                Menu::Tones(_) => {
                    let y = self
                        .cells
                        .iter()
                        .find(|c| c.0 == Act::Opacity)
                        .map_or(0.0, |c| c.1.t);
                    let size = 12.0 * k;
                    pen.text(
                        "Opacity",
                        12.0 * k,
                        (y + 2.5) * k,
                        60.0 * k,
                        20.0 * k,
                        size,
                        false,
                        c.dim,
                    )?;
                }
                Menu::Colors(btn) => {
                    let now = m.now(btn);
                    let (x, y, side) = (12.0 * k, 218.0 * k, 28.0 * k);
                    match now {
                        Some(f) => pen.fill(x, y, side, side, 6.0 * k, f)?,
                        None => pen.line((x, y + side), (x + side, y), k, c.dim)?,
                    }
                    let h = 0.5;
                    pen.frame(x + h, y + h, side - 1.0, side - 1.0, 6.0 * k, 1.0, c.line)?;
                    let s = format!("{}%", (now.map_or(1.0, |c| c[3]) * 100.0).round());
                    pen.text(&s, 144.0 * k, y, 50.0 * k, side, 12.5 * k, true, c.dim)?;
                    for i in m.recent.len()..RECENT {
                        let b = last_color(i);
                        let (x, y, s) = (b.l * k + h, b.t * k + h, b.w() * k - 1.0);
                        pen.frame(x, y, s, s, 5.0 * k, 1.0, c.line)?;
                    }
                }
                Menu::Fonts => {
                    let Some(f) = &m.choice.faces else {
                        return Ok(());
                    };
                    let top = 46.0;
                    if let Some(y) = f.rule() {
                        rule(top + y, 260.0)?;
                    }
                    if f.len() == 0 {
                        let (y, h) = ((top + 20.0) * k, 28.0 * k);
                        let s = "No fonts found";
                        pen.text(s, 0.0, y, 260.0 * k, h, 12.5 * k, true, c.dim)?;
                    }
                    if let Some((at, size)) = f.bar() {
                        let hot = self.hover == Some(Act::Bar);
                        let w = if hot { 6.0 } else { 4.0 };
                        let (y, h) = (top + at * faces::VIEW, size * faces::VIEW);
                        let mut ink = c.dim;
                        ink[3] *= if hot { 0.75 } else { 0.45 };
                        pen.fill((252.0 - w) * k, y * k, w * k, h * k, w / 2.0 * k, ink)?;
                    }
                }
                Menu::Of(Btn::Type) => {
                    let s = format!("{}", m.font.size.round());
                    pen.text(
                        &s,
                        186.0 * k,
                        10.0 * k,
                        22.0 * k,
                        28.0 * k,
                        12.5 * k,
                        true,
                        c.ink,
                    )?;
                }
                Menu::Ask => {
                    let ask = &m.choice.ask;
                    if ask.soft() {
                        // A white button with the sign of the drawing tools.
                        let (x, y, r) = (46.0 * k, 50.0 * k, 27.0 * k);
                        pen.disc(x, y + k, r + k, [0.0, 0.0, 0.0, 0.16])?;
                        pen.disc(x, y, r, [1.0; 4])?;
                        icon(pen, icons::MARKUP, p(24.0, 28.0), 44.0, k, c.accent, 2.6)?;
                    }
                    let left = ask.title_at().x * k;
                    let text = |s: &str, y: f32, size: f32, bold, ink| -> Result<()> {
                        let l = block(pen.dwrite, s, ask.wide() * k, size * k, bold)?;
                        let (at, ink) = (v2(left, y * k), pen.ink(ink)?);
                        unsafe { pen.ctx.DrawTextLayout(at, &l, &ink, Default::default()) };
                        Ok(())
                    };
                    let dim = if ask.soft() { c.ink } else { c.dim };
                    text(&ask.title, ask.title_at().y, ask.size(), true, c.ink)?;
                    text(ask.text(), ask.text_at(), 13.0, false, dim)?;
                }
                Menu::Pad => {
                    let s = "Draw your signature with the mouse, a pen or a finger";
                    pen.text(s, 0.0, 6.0 * k, 420.0 * k, 26.0 * k, 12.5 * k, true, c.dim)?;
                }
                _ => {}
            }
            Ok(())
        })
    }

    fn cell(&self, pen: &Pen, a: Act, b: &Bx, m: &Model, c: &Colors) -> Result<()> {
        let k = self.k;
        let (hot, soft) = (self.hover == Some(a), c.cupertino());
        let round = if soft && self.menu == Menu::Ask {
            14.0
        } else {
            ROUND
        };
        let back = |c: Rgba| pen.fill(b.l * k, b.t * k, b.w() * k, b.h() * k, round * k, c);
        let on = match a {
            Act::Width(w) => (m.style.width - w).abs() < 0.05,
            Act::Dash => m.style.dash,
            Act::Rough => m.style.rough,
            Act::Heads(x, y) => m.style.heads == (x, y),
            Act::Shadow => m.style.shadow,
            Act::Bold => m.font.bold,
            Act::Italic => m.font.italic,
            Act::Underline => m.font.underline,
            Act::Align(i) => m.font.align == i,
            Act::Sketch(shape) => m.sketch.as_ref().is_some_and(|s| s.2 == shape),
            Act::Shape(i) => m.shape == i && !soft,
            Act::Color(None) if !soft => m.now(self.menu.btn()).is_none(),
            _ => false,
        };
        // A button with the word Cancel, not the small cross.
        let words = matches!(self.menu, Menu::Pad | Menu::Ask);
        let button = matches!(
            a,
            Act::MoreColors
                | Act::NewSign
                | Act::PadClear
                | Act::PadDone
                | Act::Fonts
                | Act::Pipette
                | Act::Save
                | Act::DontSave
        ) || (a == Act::Dismiss && words)
            || (a == Act::Color(None) && !soft);
        // These draw their own back.
        let own = a.slides()
            || matches!(a, Act::Hex | Act::Find | Act::Font(_) | Act::Recent(_))
            || matches!(a, Act::Color(Some(_)) | Act::Pad)
            || (a == Act::Color(None) && soft);
        // The chosen one of the two sketches.
        let sketch = soft && on && matches!(a, Act::Sketch(_));
        if matches!(a, Act::PadDone | Act::Save) {
            back(part(c.accent, if hot { 0.9 } else { 1.0 }))?;
        } else if sketch {
            back(c.accent)?;
        } else if soft && hot && matches!(a, Act::Row(_)) {
            back(c.hot_row().0)?;
        } else if soft {
            // The others that are on have a blue sign or a tick.
            if button || (hot && !own) {
                back(part(c.hover, if hot && button { 1.6 } else { 1.0 }))?;
            }
        } else if on && b.w() < 40.0 {
            plate(pen, b, k, c, hot, false, true)?;
        } else if on {
            back(part(c.chosen, if hot { 1.35 } else { 1.0 }))?;
            // The chosen line of a menu has a mark in the accent color at its side.
            let e = (b.h() * 0.24).round();
            let (x, h) = (b.l * k, (b.h() - 2.0 * e) * k);
            pen.fill(x, (b.t + e) * k, 3.0 * k, h, 1.5 * k, c.accent)?;
        } else if button {
            back(part(c.button, if hot { 1.7 } else { 1.0 }))?;
        } else if hot && !own {
            back(c.hover)?;
        }
        let label = |s: &str, ink: Rgba| {
            let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k, b.h() * k);
            pen.text(s, x, y, w, h, 13.0 * k, true, ink)
        };
        let sign = |i: &str| icon_in(pen, i, b, k, if soft && on { c.accent } else { c.ink });
        let row = |sign: &str, name: &str, key: &str| {
            let at = p(b.l + 9.0, b.mid().y - ICON / 2.0);
            icon(pen, sign, at, ICON, k, c.ink, THIN)?;
            let x = b.l + 36.0;
            let r = rf(x * k, b.t * k, (b.r - x) * k, b.h() * k);
            pen.text_in(UI_FONT, name, &r, 13.0 * k, c.ink)?;
            let w = pen.text_width(key, 11.0 * k)?;
            let r = rf(b.r * k - w - 10.0 * k, b.t * k, w + 6.0 * k, b.h() * k);
            pen.text_in(UI_FONT, key, &r, 11.0 * k, c.dim)
        };
        match a {
            Act::Row(r) if soft => {
                let (sign, name, _) = r.look();
                let (_, ink, _) = if hot {
                    c.hot_row()
                } else {
                    (c.hover, c.ink, c.dim)
                };
                let mut x = b.l + 12.0;
                if r.shows_icon() {
                    icon(pen, sign, p(x - 2.0, b.t + 5.5), 17.0, k, ink, 1.2)?;
                    x += 23.0;
                }
                let at = rf(x * k, b.t * k, (b.r - x) * k, b.h() * k);
                pen.text_in(UI_FONT, name, &at, 13.5 * k, ink)
            }
            Act::Row(r) => {
                let (sign, name, key) = r.look();
                row(sign, name, key)
            }
            Act::Shape(i) if soft => sign(SHAPES[i].icon),
            Act::Shape(i) => row(SHAPES[i].icon, SHAPES[i].name, &SHAPES[i].key.to_string()),
            Act::Dismiss if words => label("Cancel", c.ink),
            Act::Dismiss if soft => {
                pen.disc(b.mid().x * k, b.mid().y * k, 7.5 * k, c.dim)?;
                let at = b.mid() - p(9.0, 9.0);
                icon(pen, icons::CROSS, at, 18.0, k, c.solid(), 1.6)
            }
            Act::Dismiss => sign(icons::CROSS),
            Act::Sketch(shape) => {
                let Some((free, found, _)) = &m.sketch else {
                    return Ok(());
                };
                let mut s = if shape { found.clone() } else { free.clone() };
                small(
                    pen,
                    &mut s,
                    &b.grow(-9.0),
                    k,
                    if sketch { c.on } else { c.ink },
                )
            }
            Act::Width(_) | Act::Dash | Act::Rough | Act::Heads(..) | Act::Shadow => {
                self.line(pen, a, on, b, c)
            }
            Act::Color(None) if soft => {
                let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k - k, b.h() * k - k);
                pen.fill(x, y, w, h, 1.5 * k, [1.0; 4])?;
                pen.line((x + k, y + h - k), (x + w - k, y + k), 1.4 * k, RED)?;
                if hot || m.now(self.menu.btn()).is_none() {
                    let line = if hot { c.ink } else { c.accent };
                    pen.frame(x, y, w, h, 2.0 * k, 2.0 * k, line)?;
                }
                Ok(())
            }
            Act::Color(None) => label(
                if self.menu.btn() == Btn::Fill {
                    "No Fill"
                } else {
                    "No Line"
                },
                c.ink,
            ),
            Act::Color(Some(f)) => {
                let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k - k, b.h() * k - k);
                pen.fill(x, y, w, h, 1.5 * k, f)?;
                // White stays visible on a white menu, and black on a dark one.
                if !soft {
                    pen.frame(x + 0.5, y + 0.5, w - 1.0, h - 1.0, k, 1.0, c.line)?;
                }
                // White, gray and black are in two rows; one of them gets the frame.
                let tone = |c: &&Cell| matches!(c.0, Act::Color(Some(_)));
                let first = self.cells.iter().find(tone).map_or(0.0, |c| c.1.t);
                let twice = b.t == first && f[0] == f[1] && f[1] == f[2];
                if hot || (same(Some(f), m.now(self.menu.btn())) && !twice) {
                    let line = if hot { c.ink } else { c.accent };
                    pen.frame(x, y, w, h, 2.0 * k, 2.0 * k, line)?;
                }
                Ok(())
            }
            Act::MoreColors if soft => label("Show Colors…", c.ink),
            Act::MoreColors => label("More Colors…", c.ink),
            Act::Tone => tint::field(pen, b, m.choice.tint, k),
            Act::Hue => tint::hues(pen, b, m.choice.tint, k),
            Act::Opacity if matches!(self.menu, Menu::Colors(_)) => {
                let alpha = m.now(self.menu.btn()).map_or(1.0, |c| c[3]);
                tint::opacity(pen, b, m.choice.tint.color(alpha), c, k)
            }
            Act::Hex => {
                let s = match &m.choice.typed {
                    Some(t) => t.clone(),
                    None => tint::hex(m.choice.tint.color(1.0)),
                };
                let on = m.choice.typed.is_some();
                self.field(pen, b, "#", &s, on, "", c)
            }
            Act::Find => {
                let s = m.choice.faces.as_ref().map_or("", |f| &f.find);
                self.field(pen, b, icons::FIND, s, true, "Search", c)
            }
            Act::Bar => Ok(()),
            Act::Font(i) => {
                let Some(f) = &m.choice.faces else {
                    return Ok(());
                };
                let face = f.face(i);
                let y = (46.0 + f.y(i)) * k;
                let hot = f.pick == Some(i);
                pen.inside(&rf(b.l * k, b.t * k, b.w() * k, b.h() * k), || {
                    // The scroll bar needs a place, but a short list has none.
                    let wide = if f.bar().is_some() { 234.0 } else { 248.0 };
                    let (x, w, h) = (b.l * k, wide * k, faces::ROW * k);
                    let (back, ink) = match c.hot_row() {
                        (back, ink, _) if hot && soft => (back, ink),
                        _ => (c.chosen, c.ink),
                    };
                    if hot {
                        pen.fill(x, y, w, h, ROUND * k, back)?;
                    }
                    if face.name == m.font.name && soft {
                        let at = p(b.l + 5.0, y / k + faces::ROW / 2.0 - 7.0);
                        icon(pen, icons::TICK, at, 14.0, k, ink, 1.7)?;
                    } else if face.name == m.font.name {
                        let e = 7.0 * k;
                        let h = h - 2.0 * e;
                        pen.fill(x, y + e, 3.0 * k, h, 1.5 * k, c.accent)?;
                    }
                    let name = faces::short(&face.name);
                    let font = if face.symbol { UI_FONT } else { &face.name };
                    let l = if soft { 24.0 } else { 14.0 };
                    let r = rf(x + l * k, y, w - (l + 8.0) * k, h);
                    pen.text_in(font, name, &r, 13.5 * k, ink)
                })
            }
            Act::Opacity => {
                let v = m.now(self.menu.btn()).map_or(0.0, |c| c[3]);
                let (y, w) = (b.mid().y * k, b.w() * k);
                pen.fill(
                    b.l * k,
                    y - 2.0 * k,
                    w,
                    4.0 * k,
                    2.0 * k,
                    part(c.button, 1.6),
                )?;
                pen.fill(b.l * k, y - 2.0 * k, w * v, 4.0 * k, 2.0 * k, c.accent)?;
                let r = 7.0 * k;
                let e = tint::KNOB * k;
                let x = b.l * k + e + (w - 2.0 * e) * v;
                pen.disc(x, y + 0.5 * k, r + 0.8, [0.0, 0.0, 0.0, 0.28])?;
                pen.disc(x, y, r, [1.0; 4])?;
                let s = format!("{}%", (v * 100.0).round());
                let (x, y) = ((b.r + 2.0) * k, b.t * k);
                pen.text(&s, x, y, 36.0 * k, b.h() * k, 11.5 * k, true, c.dim)
            }
            Act::Fonts => {
                let name = faces::short(&m.font.name);
                let (x, y) = ((b.l + 10.0) * k, (b.t + 5.0) * k);
                pen.text(name, x, y, 120.0 * k, 20.0 * k, 12.5 * k, false, c.ink)?;
                chevron(pen, p(b.r - 12.0, b.mid().y), k, c.dim)
            }
            Act::Size(d) => label(if d < 0.0 { "−" } else { "+" }, c.ink),
            Act::Bold => sign(icons::BOLD),
            Act::Italic => sign(icons::ITALIC),
            Act::Underline => sign(icons::UNDERLINE),
            Act::Align(i) => {
                let all = [icons::LEFT, icons::MIDDLE, icons::RIGHT];
                sign(all[i as usize])
            }
            Act::NewSign => label("Create Signature…", c.ink),
            Act::UseSign(i) => {
                let mut s = Mark::free(&m.signs[i].lines, Style::default(), &m.font);
                (s.bx.b, s.style.width) = (s.bx.t + s.bx.w() * m.signs[i].form, 1.0);
                small(
                    pen,
                    &mut s,
                    &Bx::new(b.l + 14.0, b.t + 8.0, b.l + 160.0, b.b - 8.0),
                    k,
                    c.ink,
                )
            }
            Act::DropSign(_) => {
                let at = b.mid() - p(8.0, 8.0);
                icon(
                    pen,
                    icons::CROSS,
                    at,
                    16.0,
                    k,
                    if hot { c.ink } else { c.dim },
                    1.5,
                )
            }
            Act::Save => label("Save", c.on),
            Act::DontSave => label("Don’t Save", c.ink),
            Act::Pipette => sign(icons::PIPETTE),
            Act::Recent(i) => {
                let (x, y, s) = (b.l * k, b.t * k, b.w() * k);
                pen.fill(x, y, s, s, 5.0 * k, m.recent[i])?;
                let line = if hot { c.ink } else { c.line };
                pen.frame(x + 0.5, y + 0.5, s - 1.0, s - 1.0, 5.0 * k, 1.0, line)
            }
            Act::PadClear => label("Clear", c.ink),
            Act::PadDone => label("Done", c.on),
            Act::Pad => {
                let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k, b.h() * k);
                pen.fill(x, y, w, h, ROUND * k, c.button)?;
                let base = y + h * 0.76;
                pen.line((x + 24.0 * k, base), (x + w - 24.0 * k, base), 1.0, c.dim)?;
                for l in &m.pad {
                    let pts: Vec<P> = l.iter().map(|q| b.at(*q) * k).collect();
                    let mut path = Vec::new();
                    curve(&pts, &mut path);
                    pen.path(&geometry(pen.ctx, &path)?, 2.6 * k, c.ink)?;
                }
                Ok(())
            }
        }
    }

    /// A field for text: a sign, then the words and the caret.
    #[allow(clippy::too_many_arguments)]
    fn field(
        &self,
        pen: &Pen,
        b: &Bx,
        sign: &str,
        s: &str,
        on: bool,
        empty: &str,
        c: &Colors,
    ) -> Result<()> {
        let k = self.k;
        let (x, y, w, h) = (b.l * k, b.t * k, b.w() * k, b.h() * k);
        pen.fill(x, y, w, h, ROUND * k, c.button)?;
        if on {
            let e = 1.5 * k;
            let (w, h) = (w - e, h - e);
            pen.frame(x + e / 2.0, y + e / 2.0, w, h, 4.5 * k, e, c.accent)?;
        }
        let size = 13.0 * k;
        let from = x + if sign == "#" { 22.0 } else { 27.0 } * k;
        if sign == "#" {
            let r = rf(x + 10.0 * k, y, 14.0 * k, h);
            pen.text_in(UI_FONT, sign, &r, size, c.dim)?;
        } else {
            let at = p(b.l + 7.0, b.mid().y - 8.0);
            icon(pen, sign, at, 16.0, k, c.dim, 1.4)?;
        }
        let r = rf(from, y, x + w - 8.0 * k - from, h);
        if s.is_empty() {
            pen.text_in(UI_FONT, empty, &r, size, c.dim)?;
        } else {
            pen.text_in(UI_FONT, s, &r, size, c.ink)?;
        }
        if on {
            let at = (from + pen.text_width(s, size)?).min(r.right).round() + 0.5;
            let (a, z) = (y + 7.0 * k, y + h - 7.0 * k);
            pen.line((at, a), (at, z), k.max(1.0), c.accent)?;
        }
        Ok(())
    }

    fn line(&self, pen: &Pen, a: Act, on: bool, b: &Bx, c: &Colors) -> Result<()> {
        let k = self.k;
        let (left, right) = if c.cupertino() {
            (32.0, 12.0)
        } else {
            (16.0, 14.0)
        };
        if on && c.cupertino() {
            let at = p(b.l + 6.0, b.mid().y - 7.0);
            icon(pen, icons::TICK, at, 14.0, k, c.ink, 1.7)?;
        }
        let y = b.mid().y * k;
        let (x, z) = ((b.l + left) * k, (b.r - right) * k);
        let bar = |x: f32, z: f32, h: f32| pen.fill(x, y - h * k / 2.0, z - x, h * k, 0.0, c.dim);
        let head = |x: f32, d: f32| {
            let path = [
                Seg::M(p(x, y)),
                Seg::L(p(x + d * 10.0 * k, y - 4.6 * k)),
                Seg::L(p(x + d * 10.0 * k, y + 4.6 * k)),
                Seg::Z,
            ];
            unsafe {
                let ink = pen.ink(c.dim)?;
                pen.ctx.FillGeometry(&geometry(pen.ctx, &path)?, &ink, None);
            }
            Result::Ok(())
        };
        match a {
            Act::Width(w) => bar(x, z, w.clamp(1.0, 19.0)),
            Act::Dash => {
                let n = (z - x) / 5.0;
                (0..3).try_for_each(|i| {
                    let x = x + n * 2.0 * i as f32;
                    bar(x, x + n, 4.0)
                })
            }
            Act::Rough => {
                let mut m = Mark::new(
                    Kind::Line,
                    p(0.0, 0.0),
                    1.0,
                    &Style::default(),
                    &Font::default(),
                );
                m.ends = [p(x, y), p(z, y), p((x + z) / 2.0, y)];
                for i in 0..26 {
                    let u = |s: i32| ((i * s) % 11) as f32 / 11.0;
                    let q = p(x + (z - x) * i as f32 / 27.0, y + (u(7) - 0.5) * 5.0 * k);
                    let to = p(q.x + 8.0 * k, y + (u(5) - 0.5) * 5.0 * k);
                    pen.line((q.x, q.y), (to.x.min(z), to.y), 0.8 * k, c.dim)?;
                }
                Ok(())
            }
            Act::Heads(l, r) => {
                if l {
                    head(x, 1.0)?;
                }
                if r {
                    head(z, -1.0)?;
                }
                let step = |h: bool| if h { 8.0 * k } else { 0.0 };
                bar(x + step(l), z - step(r), 2.0)
            }
            _ => {
                for i in 0..4 {
                    let i = i as f32;
                    let ink = [0.0, 0.0, 0.0, 0.10];
                    pen.fill(
                        x - i * k,
                        y - (i - 2.0) * k,
                        z - x + 2.0 * i * k,
                        (2.0 + 2.0 * i) * k,
                        i * k,
                        ink,
                    )?;
                }
                bar(x, z, 3.0)
            }
        }
    }
}

/// Draws a mark small, inside a box.
fn small(pen: &Pen, m: &mut Mark, b: &Bx, k: f32, ink: Rgba) -> Result<()> {
    let from = m.bounds();
    let f = (b.w() / from.w().max(1e-4)).min(b.h() / from.h().max(1e-4)) * k;
    let q = |a: P| (a - from.mid()) * f + b.mid() * k;
    let path: Vec<Seg> = m
        .outline()
        .into_iter()
        .map(|s| match s {
            Seg::M(a) => Seg::M(q(a)),
            Seg::L(a) => Seg::L(q(a)),
            Seg::C(a, b, c) => Seg::C(q(a), q(b), q(c)),
            Seg::Z => Seg::Z,
        })
        .collect();
    pen.path(&geometry(pen.ctx, &path)?, 1.4 * k, ink)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_each_menu_are_inside_it() {
        let sign = Sign {
            lines: vec![vec![p(0.0, 0.0), p(1.0, 1.0)]],
            form: 0.4,
        };
        let face = |i| faces::Face {
            name: format!("Font {i}"),
            symbol: false,
        };
        let fonts = (0..50).map(face).collect();
        let mut m = Model {
            style: Style::default(),
            font: Font::default(),
            signs: vec![sign; 3],
            sketch: None,
            pad: Vec::new(),
            choice: Choice {
                faces: Some(Faces::new(fonts, "Font 20")),
                ..Default::default()
            },
            recent: vec![[1.0; 4]; RECENT],
            marker: [1.0; 4],
            shape: 0,
            edited: true,
            film: false,
            small: true,
            design: Design::Redmond,
        };
        let menus = [
            Menu::Of(Btn::Shapes),
            Menu::Of(Btn::Lines),
            Menu::Of(Btn::More),
            Menu::Tones(Btn::Fill),
            Menu::Tones(Btn::Marker),
            Menu::Of(Btn::Type),
            Menu::Of(Btn::Sign),
            Menu::Colors(Btn::Fill),
            Menu::Fonts,
            Menu::Sketch,
            Menu::Pad,
            Menu::Ask,
        ];
        for (menu, soft) in menus.iter().flat_map(|m| [(*m, false), (*m, true)]) {
            if soft {
                m.design = Design::Cupertino;
                m.choice.ask.design = Design::Cupertino;
            } else {
                m.design = Design::Redmond;
                m.choice.ask.design = Design::Redmond;
            }
            let (w, h, cells) = plan(menu, &m);
            assert!(!cells.is_empty());
            for (a, b) in cells {
                let inside = b.l >= PAD && b.t >= PAD && b.r <= w - PAD && b.b <= h - PAD;
                assert!(inside, "{menu:?} {a:?}");
            }
        }
    }

    #[test]
    fn each_shape_has_its_own_key() {
        for (i, a) in SHAPES.iter().enumerate() {
            assert!(SHAPES[..i].iter().all(|b| b.key != a.key));
            // Sketch, text, text marker and crop.
            assert!(!"STHC".contains(a.key));
        }
    }

    #[test]
    fn palette_has_full_rows() {
        let c = palette();
        assert_eq!(c.len() % 12, 0);
        assert!(c.iter().flatten().all(|v| (0.0..=1.0).contains(v)));
    }
}
