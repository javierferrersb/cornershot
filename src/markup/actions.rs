//! What the buttons, the menus and the shortcuts do.

use super::bar::{Btn, INKS, LINES};
use super::editor::*;
use super::faces::{Face, Faces};
use super::mark::*;
use super::ocr;
use super::pop::{Act, Choice, Menu, Row, SHAPES};
use super::prefs::Sign;
use super::shell::*;
use super::tint::{self, Tint};
use super::words::Words;
use crate::clipboard;
use crate::gfx::ok;
use crate::msg::{T_CARET, T_TOOK};
use std::cell::RefCell;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The width of a signature on the picture, in points.
const SIGN_WIDTH: f32 = 190.0;

thread_local! {
    /// Copied marks, with the number of the clipboard at that moment. A later change of the
    /// clipboard is newer than the marks.
    static COPIED: RefCell<(u32, Vec<Mark>)> = const { RefCell::new((0, Vec::new())) };
}

impl Editor {
    pub fn press_button(&mut self, b: Btn, alt: bool) {
        // A color or a font for text that is open must not close it.
        let style = matches!(
            b,
            Btn::Ink(_) | Btn::Palette | Btn::Type | Btn::Min | Btn::Max
        );
        if !style {
            self.end_edit();
        }
        match b {
            Btn::Close => self.leave(),
            Btn::Save => self.close(End::Save),
            Btn::Markup => {
                self.rest();
                self.tools ^= true;
                self.prefs.tools = self.tools;
            }
            Btn::Trash => self.close(End::Trash),
            Btn::Revert => self.do_row(Row::Revert),
            Btn::Min | Btn::Max => self.press_window(b),
            Btn::Undo | Btn::Redo => {}
            Btn::Copy => self.copy_picture(),
            Btn::Ink(i) => self.use_ink(self.inks(), Some(INKS[i].0)),
            Btn::Line(i) => self.act(Act::Width(LINES[i].0)),
            Btn::Palette if self.inks() == Btn::Type => self.open_colors(Btn::Type),
            Btn::Palette => self.open_pop(Menu::Tones(self.inks())),
            Btn::Fill => self.open_pop(Menu::Tones(Btn::Fill)),
            Btn::Share => self.todo.push(After::Share(false)),
            Btn::Sketch => self.take(Tool::Sketch),
            Btn::Marker if self.read.is_some() => {
                self.doc.note();
                if let Some((a, z)) = self.read.take() {
                    self.mark_words(a, z);
                }
            }
            Btn::Marker => self.take(Tool::Marker),
            Btn::Text => self.add_text("Text", None),
            Btn::Sign if self.prefs.signs.is_empty() => self.open_pad(),
            Btn::Shapes | Btn::Sign | Btn::Lines | Btn::Type | Btn::More => {
                self.open_pop(Menu::Of(b));
            }
            Btn::Rotate => {
                self.rest();
                self.doc.turn(!alt);
            }
            Btn::Crop => {
                let open = self.frame.is_none();
                self.rest();
                self.frame = open.then(|| self.doc.size());
            }
            Btn::Cancel => self.frame = None,
            Btn::Apply => {
                if let Some(f) = self.frame.take() {
                    self.doc.crop(&f);
                }
            }
        }
        self.dirt(INK | TOP | BAR);
    }

    /// No tool, no selection, no frame.
    pub fn rest(&mut self) {
        self.end_edit();
        self.close_pop();
        self.tool = Tool::Select;
        self.sel.clear();
        self.frame = None;
        self.read = None;
        self.lit = false;
        self.dirt(INK | TOP | BAR);
    }

    fn take(&mut self, t: Tool) {
        let again = self.tool == t;
        self.rest();
        self.tools = true;
        if !again {
            self.tool = t;
        }
    }

    /// The middle of what is visible: the place for new marks.
    fn middle(&self) -> P {
        self.view.from(self.visible().mid())
    }

    pub fn add(&mut self, m: Mark) {
        self.end_edit();
        self.doc.note();
        self.doc.marks.push(m);
        self.tool = Tool::Select;
        self.sel = vec![self.doc.marks.len() - 1];
        self.dirt(INK | TOP | BAR);
    }

    /// Adds one of `SHAPES` in the middle.
    pub fn add_shape(&mut self, i: usize) {
        self.tools = true;
        self.prefs.shape = i;
        let (kind, arrow) = (SHAPES[i].kind, SHAPES[i].arrow);
        let mut at = self.middle();
        // A second one does not hide the first one.
        let step = p(14.0, 14.0) * self.unit;
        while self
            .doc
            .marks
            .iter()
            .any(|m| (m.bounds().mid() - at).len() < step.len() / 3.0)
        {
            at = at + step;
        }
        let mut m = Mark::new(kind, at, self.unit, &self.prefs.style, &self.prefs.font);
        if kind == Kind::Line {
            m.style.heads = (false, arrow);
        }
        if matches!(kind, Kind::Loupe | Kind::Highlight) {
            // A thin gray edge, until a person chooses another one.
            m.style.line = match kind {
                Kind::Loupe => Some([0.86, 0.86, 0.88, 1.0]),
                _ => None,
            };
            m.style.width = 3.0 * self.unit;
            m.style.shadow = kind == Kind::Loupe;
            (m.style.dash, m.style.rough) = (false, false);
        }
        self.add(m);
    }

    pub fn add_text(&mut self, text: &str, at: Option<P>) {
        self.tools = true;
        let at = at.unwrap_or_else(|| self.middle());
        let mut m = Mark::new(
            Kind::Text,
            at,
            self.unit,
            &self.prefs.style,
            &self.prefs.font,
        );
        // The fill of the last box is not for text.
        m.style.fill = None;
        m.bx = Bx::around(at, 1.0, m.font.size * 1.3);
        m.text = text.into();
        ok(self.paint.fit(&mut m));
        m.bx = Bx::around(at, m.bx.w(), m.bx.h());
        self.add(m);
        self.start_edit(self.doc.marks.len() - 1, false);
    }

    // ------------------------------------------------------------ words in marks

    pub fn start_edit(&mut self, mark: usize, note: bool) {
        self.end_edit();
        if note {
            self.doc.note();
        }
        self.sel = vec![mark];
        self.edit = Some(Edit {
            mark,
            words: Words::new(&self.doc.marks[mark].text),
        });
        self.show_caret();
        self.dirt(INK | TOP | BAR);
    }
    /// The caret is visible after each key, then it blinks.
    pub fn show_caret(&mut self) {
        self.caret = true;
        unsafe { SetTimer(Some(self.hwnd), T_CARET, 530, None) };
        self.dirt(TOP);
    }
    pub fn end_edit(&mut self) {
        let Some(e) = self.edit.take() else { return };
        let _ = unsafe { KillTimer(Some(self.hwnd), T_CARET) };
        let m = &self.doc.marks[e.mark];
        if m.kind == Kind::Text && m.text.trim().is_empty() {
            self.doc.marks.remove(e.mark);
            self.sel.clear();
        }
        self.doc.tidy();
        self.dirt(INK | TOP | BAR);
    }
    /// Changes the words, then the mark.
    pub fn type_in(&mut self, f: impl FnOnce(&mut Words)) {
        let Some(e) = &mut self.edit else { return };
        f(&mut e.words);
        let m = &mut self.doc.marks[e.mark];
        let new = e.words.string();
        if m.text != new {
            m.text = new;
            ok(self.paint.fit(m));
            self.dirt(INK | BAR);
        }
        self.show_caret();
    }

    // ------------------------------------------------------------ styles

    fn restyle(&mut self, f: impl Fn(&mut Style)) {
        f(&mut self.prefs.style);
        for i in &self.sel {
            let Some(m) = self.doc.marks.get_mut(*i) else {
                continue;
            };
            m.style.width /= self.unit;
            f(&mut m.style);
            m.style.width *= self.unit;
            if !m.is_line() {
                m.style.heads = (false, false);
            }
        }
    }
    fn refont(&mut self, f: impl Fn(&mut Font)) {
        f(&mut self.prefs.font);
        for i in &self.sel {
            let Some(m) = self.doc.marks.get_mut(*i) else {
                continue;
            };
            m.font.size /= self.unit;
            f(&mut m.font);
            m.font.size *= self.unit;
            ok(self.paint.fit(m));
        }
    }
    /// Text that is open keeps the note from its start.
    pub fn note_style(&mut self) {
        if !self.sel.is_empty() && self.edit.is_none() {
            self.doc.note();
        }
    }
    pub fn set_font(&mut self, name: &str) {
        self.note_style();
        self.refont(|f| f.name = name.into());
        self.styled();
    }
    fn styled(&mut self) {
        self.dirt(INK | TOP | BAR);
        self.paint_pop();
    }

    /// The color that a menu changes.
    pub fn color(&self, b: Btn) -> Option<Rgba> {
        self.model().now(b)
    }
    pub fn set_color(&mut self, b: Btn, c: Option<Rgba>) {
        match (b, c) {
            (Btn::Marker, Some(c)) => {
                self.prefs.marker = c;
                for i in &self.sel {
                    if let Some(m) = self
                        .doc
                        .marks
                        .get_mut(*i)
                        .filter(|m| m.kind == Kind::Marker)
                    {
                        m.style.fill = Some(c);
                    }
                }
            }
            (Btn::Lines, _) => self.restyle(|s| s.line = c),
            (Btn::Fill, _) => self.restyle(|s| s.fill = c),
            (_, Some(c)) => self.refont(|f| f.color = c),
            _ => {}
        }
        self.styled();
    }
    /// A color from a square. It keeps the opacity.
    fn use_ink(&mut self, b: Btn, c: Option<Rgba>) {
        self.note_style();
        let old = self.color(b).map_or(1.0, |c| c[3]);
        let part = if old > 0.04 { old } else { 1.0 };
        self.set_color(b, c.map(|c| [c[0], c[1], c[2], part]));
        if self.edit.is_none() {
            self.doc.tidy();
        }
    }
    pub fn set_opacity(&mut self, v: f32) {
        let Some(b) = self.pop.as_ref().map(|p| p.menu.btn()) else {
            return;
        };
        if let Some(mut c) = self.color(b) {
            c[3] = (v * 100.0).round() / 100.0;
            self.set_color(b, Some(c));
        }
    }

    // ------------------------------------------------------------ color panel and font list

    fn open_colors(&mut self, b: Btn) {
        // Without a color, the panel starts with a red that a person sees at once.
        let now = self.color(b).unwrap_or([1.0, 0.23, 0.19, 1.0]);
        self.choice = Choice {
            tint: Tint::default().moved_to(now),
            ..Default::default()
        };
        self.open_pop(Menu::Colors(b));
    }
    /// Gives the color of the panel to the marks. The opacity stays.
    fn use_tint(&mut self, t: Tint) {
        (self.choice.tint, self.choice.used) = (t, true);
        if let Some(Menu::Colors(b)) = self.pop.as_ref().map(|p| p.menu) {
            let part = self.color(b).map_or(1.0, |c| c[3]);
            let part = if part > 0.04 { part } else { 1.0 };
            self.set_color(b, Some(t.color(part)));
        }
    }
    /// Takes a color as text. False if it is not one.
    pub fn use_hex(&mut self, s: &str) -> bool {
        let Some(c) = tint::parse(s) else {
            return false;
        };
        self.use_color(c);
        true
    }
    /// A color from the text field or from the screen. The opacity stays.
    pub fn use_color(&mut self, c: Rgba) {
        self.choice.typed = None;
        self.note_style();
        self.use_tint(self.choice.tint.moved_to(c));
    }
    pub fn type_hex(&mut self, c: char) {
        if !c.is_ascii_hexdigit() {
            return;
        }
        let mut s = self.choice.typed.take().unwrap_or_default();
        s.push(c.to_ascii_uppercase());
        if s.len() < 6 || !self.use_hex(&s) {
            self.choice.typed = Some(s);
            self.paint_pop();
        }
    }

    fn open_fonts(&mut self) {
        let all = self.g.fonts().unwrap_or_default();
        let face = |(name, symbol)| Face { name, symbol };
        let now = self.model().font.name;
        self.choice = Choice {
            faces: Some(Faces::new(all.into_iter().map(face).collect(), &now)),
            ..Default::default()
        };
        self.open_pop(Menu::Fonts);
    }
    /// Takes the chosen row of the font list and goes back to the text menu.
    pub fn use_font(&mut self) {
        if let Some(name) = self.choice.faces.as_ref().and_then(Faces::chosen) {
            self.set_font(&name);
            self.press(Btn::Type, false);
        }
    }

    /// A slider of a menu moves to a place, from 0 to 1 in both directions.
    pub fn slide(&mut self, a: Act, to: P) {
        let t = self.choice.tint;
        self.choice.typed = None;
        match a {
            Act::Opacity => self.set_opacity(to.x),
            Act::Hue => self.use_tint(Tint { h: to.x, ..t }),
            Act::Tone => self.use_tint(Tint {
                s: to.x,
                v: 1.0 - to.y,
                ..t
            }),
            _ => {
                if let Some(f) = &mut self.choice.faces {
                    f.drag(to.y);
                    self.paint_pop();
                }
            }
        }
    }

    // ------------------------------------------------------------ menus

    pub fn do_act(&mut self, a: Act) {
        let menu = self.pop.as_ref().map(|p| p.menu);
        match a {
            Act::Shape(i) => {
                self.close_pop();
                self.add_shape(i);
            }
            Act::Sketch(shape) => {
                if let Some((free, found, now)) = &mut self.sketch {
                    *now = shape;
                    let m = if shape { found.clone() } else { free.clone() };
                    if let Some(last) = self.doc.marks.last_mut() {
                        *last = m;
                    }
                }
                self.styled();
            }
            Act::Dismiss => self.close_pop(),
            Act::MoreColors => {
                if let Some(m) = menu {
                    self.open_colors(m.btn());
                }
            }
            Act::Color(c) => {
                if let Some(m) = menu {
                    self.use_ink(m.btn(), c);
                }
            }
            Act::Hex => {
                self.choice.typed = Some(String::new());
                self.paint_pop();
            }
            Act::Pipette => self.open_pipette(),
            Act::Recent(i) => {
                if let (Some(c), Some(m)) = (self.prefs.recent.get(i).copied(), menu) {
                    self.choice.typed = None;
                    self.choice.tint = self.choice.tint.moved_to(c);
                    self.choice.used = true;
                    self.note_style();
                    self.set_color(m.btn(), Some(c));
                }
            }
            Act::Row(r) => {
                self.close_pop();
                self.do_row(r);
            }
            Act::Save => self.close(End::Save),
            Act::DontSave => self.close(End::Original),
            Act::Fonts => self.open_fonts(),
            Act::Font(i) => {
                self.pick_font(i);
                self.use_font();
            }
            Act::NewSign => self.open_pad(),
            Act::UseSign(i) => {
                self.close_pop();
                self.sign(i);
            }
            Act::DropSign(i) => {
                self.prefs.signs.remove(i);
                self.close_pop();
                if !self.prefs.signs.is_empty() {
                    self.press(Btn::Sign, false);
                }
            }
            Act::PadClear => {
                self.pad.clear();
                self.paint_pop();
            }
            Act::PadDone => {
                self.close_pop();
                self.keep_sign();
            }
            Act::Pad | Act::Find => {}
            a if a.slides() => {}
            _ => {
                self.note_style();
                match a {
                    Act::Width(w) => self.restyle(|s| s.width = w),
                    Act::Dash => self.restyle(|s| (s.dash, s.rough) = (!s.dash, false)),
                    Act::Rough => self.restyle(|s| (s.dash, s.rough) = (false, !s.rough)),
                    Act::Heads(l, r) => self.restyle(|s| s.heads = (l, r)),
                    Act::Shadow => self.restyle(|s| s.shadow = !s.shadow),
                    Act::Size(d) => self.refont(|f| {
                        // Larger letters need larger steps.
                        let step = if f.size + d / 2.0 >= 24.0 { 4.0 } else { 1.0 };
                        f.size = (f.size + d * step).clamp(6.0, 288.0);
                    }),
                    Act::Bold => self.refont(|f| f.bold = !f.bold),
                    Act::Italic => self.refont(|f| f.italic = !f.italic),
                    Act::Underline => self.refont(|f| f.underline = !f.underline),
                    Act::Align(i) => self.refont(|f| f.align = i),
                    _ => {}
                }
                if self.edit.is_none() {
                    self.doc.tidy();
                }
                self.styled();
            }
        }
    }

    // ------------------------------------------------------------ signatures

    fn open_pad(&mut self) {
        self.pad.clear();
        self.open_pop(Menu::Pad);
    }
    fn keep_sign(&mut self) {
        let lines: Vec<Vec<P>> = std::mem::take(&mut self.pad)
            .iter()
            .map(|l| {
                // The field is 396 x 170 points; its places go from 0 to 1.
                let l: Vec<P> = l.iter().map(|q| p(q.x * 396.0, q.y * 170.0)).collect();
                smooth(&l, 1.5)
            })
            .collect();
        let all = lines.concat();
        if all.len() < 3 {
            return;
        }
        let b = Bx::of(&all);
        self.prefs.signs.push(Sign {
            lines: lines
                .iter()
                .map(|l| l.iter().map(|q| b.part(*q)).collect())
                .collect(),
            form: b.h() / b.w().max(1.0),
        });
        self.prefs.save();
        self.sign(self.prefs.signs.len() - 1);
    }
    fn sign(&mut self, i: usize) {
        let s = &self.prefs.signs[i];
        let style = Style {
            width: 2.4 * self.unit,
            line: Some([0.0, 0.0, 0.0, 1.0]),
            ..Style::default()
        };
        let mut m = Mark::free(&s.lines, style, &self.prefs.font);
        let w = SIGN_WIDTH * self.unit;
        m.bx = Bx::around(self.middle(), w, (w * s.form).max(1.0));
        self.add(m);
    }

    // ------------------------------------------------------------ marker

    fn marker(&self, b: Bx) -> Mark {
        let mut m = Mark::new(
            Kind::Marker,
            b.mid(),
            1.0,
            &Style::default(),
            &self.prefs.font,
        );
        m.bx = b;
        m.style.fill = Some(self.prefs.marker);
        m
    }
    /// Marks words of the picture, one bar for each line.
    pub fn mark_words(&mut self, a: usize, z: usize) {
        for r in ocr::rows(&self.words[a..=z]) {
            let m = self.marker(r);
            self.doc.marks.push(m);
        }
    }
    /// Marks from one point to another: the words there, or a free bar.
    pub fn mark_from_to(&mut self, from: P, to: P) {
        match ocr::word_at(&self.words, from, false) {
            Some(a) => {
                let z = ocr::word_at(&self.words, to, true).unwrap_or(a);
                self.mark_words(a.min(z), a.max(z));
            }
            None => {
                let h = 20.0 * self.unit;
                let b = Bx::new(from.x, from.y - h / 2.0, to.x, from.y + h / 2.0).norm();
                if b.w() > self.unit * 3.0 {
                    self.doc.marks.push(self.marker(b));
                }
            }
        }
    }

    // ------------------------------------------------------------ clipboard and order

    pub fn delete(&mut self) {
        if self.sel.is_empty() {
            return;
        }
        self.end_edit();
        self.doc.note();
        self.sel.sort_unstable();
        for i in std::mem::take(&mut self.sel).into_iter().rev() {
            self.doc.marks.remove(i);
        }
        self.dirt(INK | TOP | BAR);
    }

    /// A click in a menu of names.
    fn do_row(&mut self, r: Row) {
        match r {
            Row::Cut => {
                self.copy();
                self.delete();
            }
            Row::Copy | Row::CopyText => self.copy(),
            Row::Duplicate => self.duplicate(),
            Row::Delete => self.delete(),
            Row::Front => self.restack(true),
            Row::Back => self.restack(false),
            Row::CopyImage | Row::CopyVideo => self.copy_picture(),
            Row::Undo => self.undo(false),
            Row::Redo => self.undo(true),
            Row::FillColor => self.open_pop(Menu::Tones(Btn::Fill)),
            Row::LineStyle => self.open_pop(Menu::Of(Btn::Lines)),
            Row::Font => self.open_pop(Menu::Of(Btn::Type)),
            Row::Rotate => self.press(Btn::Rotate, false),
            Row::Revert => {
                self.rest();
                self.doc.revert();
            }
            Row::DeletePicture | Row::DeleteVideo => self.close(End::Trash),
            Row::ShareImage | Row::ShareVideo => self.todo.push(After::Share(false)),
            Row::ShareSubject => self.todo.push(After::Share(true)),
            Row::CopySubject => {
                if let Some(i) = self.cut_out() {
                    ok(clipboard::copy(self.main, &i));
                }
            }
        }
    }

    /// Copies all of the picture, also if a part is selected. The button shows a tick.
    fn copy_picture(&mut self) {
        self.end_edit();
        ok(clipboard::copy(self.main, &self.finished()));
        self.took = true;
        unsafe { SetTimer(Some(self.hwnd), T_TOOK, 1300, None) };
        self.dirt(BAR);
    }
    pub fn copy(&mut self) {
        let r = if let Some(e) = &self.edit {
            clipboard::copy_text(self.main, &e.words.selected())
        } else if !self.sel.is_empty() {
            let marks = self.sel.iter().map(|i| self.doc.marks[*i].clone());
            COPIED.with(|c| *c.borrow_mut() = (clipboard::number(), marks.collect()));
            Ok(())
        } else if let Some((a, z)) = self.read {
            clipboard::copy_text(self.main, &ocr::text(&self.words[a..=z]))
        } else {
            let all = self.finished();
            match self.frame.map(|f| f.norm().clip(&self.doc.size())) {
                Some(f) if f.w() >= 1.0 && f.h() >= 1.0 => {
                    let n = |v: f32| v.round() as i32;
                    let part = all.crop(n(f.l), n(f.t), n(f.r) - n(f.l), n(f.b) - n(f.t));
                    clipboard::copy(self.main, &part)
                }
                _ => clipboard::copy(self.main, &all),
            }
        };
        ok(r);
    }
    pub fn copy_all_text(&mut self) {
        ok(clipboard::copy_text(self.main, &ocr::text(&self.words)));
        self.read = (!self.words.is_empty()).then(|| (0, self.words.len() - 1));
        self.show_copied();
    }

    pub fn paste(&mut self) {
        if self.edit.is_some() {
            if let Some(t) = clipboard::text(self.main) {
                self.type_in(|w| w.put(&t));
            }
            return;
        }
        let marks = COPIED.with(|c| {
            let c = c.borrow();
            (c.0 == clipboard::number()).then(|| c.1.clone())
        });
        if let Some(m) = marks.filter(|m| !m.is_empty()) {
            self.add_copies(m);
        } else if let Some(t) = clipboard::text(self.main) {
            self.add_text(&t, None);
            self.end_edit();
        }
    }
    fn add_copies(&mut self, mut marks: Vec<Mark>) {
        self.tools = true;
        let step = p(14.0, 14.0) * self.unit;
        let taken = |m: &Mark| {
            self.doc
                .marks
                .iter()
                .any(|o| (o.bounds().mid() - m.bounds().mid()).len() < 1.0)
        };
        while marks.iter().any(taken) {
            marks.iter_mut().for_each(|m| m.shift(step));
        }
        self.doc.note();
        let from = self.doc.marks.len();
        self.doc.marks.extend(marks);
        self.sel = (from..self.doc.marks.len()).collect();
        self.dirt(INK | TOP | BAR);
    }
    pub fn duplicate(&mut self) {
        let marks: Vec<Mark> = self
            .sel
            .iter()
            .map(|i| self.doc.marks[*i].clone())
            .collect();
        if !marks.is_empty() {
            self.add_copies(marks);
        }
    }
    /// Puts the selected marks above or below all others.
    pub fn restack(&mut self, front: bool) {
        if self.sel.is_empty() {
            return;
        }
        self.doc.note();
        self.sel.sort_unstable();
        let mut picked: Vec<Mark> = Vec::new();
        for i in self.sel.iter().rev() {
            picked.insert(0, self.doc.marks.remove(*i));
        }
        let (n, rest) = (picked.len(), self.doc.marks.len());
        if front {
            self.doc.marks.extend(picked);
            self.sel = (rest..rest + n).collect();
        } else {
            self.doc.marks.splice(0..0, picked);
            self.sel = (0..n).collect();
        }
        self.dirt(INK | TOP);
    }

    pub fn undo(&mut self, forward: bool) {
        self.end_edit();
        self.close_pop();
        self.frame = None;
        if self.doc.undo(forward) {
            self.sel.clear();
            self.dirt(INK | TOP | BAR);
        }
    }
}
