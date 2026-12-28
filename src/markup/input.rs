//! Mouse and keyboard of the editor.

use super::bar::Btn;
use super::crop;
use super::draw::KNOB;
use super::editor::*;
use super::faces::{ROW, VIEW};
use super::flight::Flight;
use super::mark::*;
use super::ocr;
use super::pop::{Act, Menu, SHAPES};
use super::shell::*;
use super::tint;
use super::words::Step;
use crate::cursor;
use crate::geom::Pt;
use crate::gfx::ok;
use crate::msg::*;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const WM_MOUSELEAVE: u32 = 0x02A3;
/// One step of the wheel moves the font list this far, in points.
const WHEEL: f32 = 81.0;

fn notches(w: WPARAM) -> f32 {
    (w.0 >> 16) as i16 as f32 / 120.0
}
impl Editor {
    /// Answers a message, or gives None for the standard answer of Windows.
    pub fn answer(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let r = if h == self.hwnd {
            self.own_message(msg, w, l)
        } else if self.pipette.as_ref().is_some_and(|p| p.hwnd == h) {
            self.pipette_message(msg, l)
        } else {
            self.pop_message(msg, w, l)
        };
        // A mouse can report 1000 times per second. During a drag, the clock of the display
        // draws, so each frame shows one even step.
        if msg == WM_MOUSEMOVE && h == self.hwnd && !matches!(self.drag, Drag::None) {
            self.tick();
        } else {
            self.refresh();
        }
        r
    }

    fn own_message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if let Some(answer) = self.window_message(msg, w, l) {
            return answer;
        }
        match msg {
            WM_TIMER => match w.0 {
                T_CARET => {
                    self.caret = !self.caret;
                    self.dirt(TOP);
                }
                T_TOOK => {
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_TOOK) };
                    self.took = false;
                    self.dirt(BAR);
                }
                _ => {}
            },
            WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
                let mut q = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut q);
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut q);
                    let c = self.cursor_at(p(q.x as f32, q.y as f32));
                    SetCursor(Some(cursor::system(c)));
                }
                return Some(LRESULT(1));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                ok(self.land());
                unsafe { SetCapture(self.hwnd) };
                self.mouse_down(point(l), msg == WM_LBUTTONDBLCLK);
            }
            WM_MBUTTONDOWN => {
                unsafe { SetCapture(self.hwnd) };
                self.drag = Drag::Pan {
                    from: point(l),
                    view: self.view,
                };
            }
            WM_MOUSEMOVE => {
                track_leave(self.hwnd, false);
                self.mouse_move(point(l));
            }
            WM_LBUTTONUP | WM_MBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                self.mouse_up(point(l));
            }
            WM_CAPTURECHANGED => {
                if !matches!(self.drag, Drag::None) {
                    self.mouse_up(p(-1.0, -1.0));
                }
            }
            WM_RBUTTONUP => {
                let q = point(l);
                if q.y > self.theme.design.toolbar() * self.k {
                    let i = self.mark_at(self.view.from(q));
                    if i.is_some_and(|i| !self.sel.contains(&i)) {
                        self.end_edit();
                        self.sel = i.into_iter().collect();
                        self.dirt(TOP | BAR);
                    }
                    if !self.sel.is_empty() || self.visible().has(q) {
                        self.open_rows(q);
                    }
                }
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let n = notches(w);
                let ctrl = w.0 & 0x0008 != 0;
                if self.menu() == Some(Menu::Fonts) {
                    self.scroll_fonts(-n * WHEEL);
                } else if ctrl {
                    let o = self.screen_point(p(0.0, 0.0));
                    let q = point(l) - p(o.x as f32, o.y as f32);
                    self.zoom(self.target().k * 1.25f32.powf(n), q);
                } else {
                    let far = n * 90.0 * self.k;
                    let side = msg == WM_MOUSEHWHEEL;
                    let d = match (side, held(VK_SHIFT)) {
                        (true, _) => p(-far, 0.0),
                        (_, true) => p(far, 0.0),
                        _ => p(0.0, far),
                    };
                    self.pan(d);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if !self.key(VIRTUAL_KEY(w.0 as u16)) {
                    return None;
                }
            }
            WM_CHAR => self.char(w.0 as u16),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ------------------------------------------------------------ what is where

    /// The handle of the frame at a point of the window.
    pub fn side_at(&self, q: P) -> Option<(i8, i8)> {
        crop::side_at(&self.frame?, &self.view, q, self.k)
    }
    pub fn handle_at(&self, q: P) -> Option<Handle> {
        let [i] = self.sel[..] else { return None };
        if self.frame.is_some() {
            return None;
        }
        self.doc.marks[i]
            .handles()
            .into_iter()
            .map(|(h, at, _)| (h, (self.view.to(at) - q).len()))
            .filter(|h| h.1 < (KNOB + 5.0) * self.k)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|h| h.0)
    }
    /// The top mark at a point of the picture.
    fn mark_at(&self, q: P) -> Option<usize> {
        if !self.draws() {
            return None;
        }
        let slop = 5.0 * self.k / self.view.k;
        let n = self.doc.marks.len();
        // The selected mark comes first, also where another one is above it.
        let first = self.sel.iter().copied().filter(|i| {
            let m = &self.doc.marks[*i];
            self.sel.len() == 1 && !m.is_line() && m.kind != Kind::Highlight && m.bounds().has(q)
        });
        first
            .chain((0..n).rev().filter(|i| self.doc.marks[*i].hit(q, slop)))
            .next()
    }
    fn word_at(&self, q: P) -> Option<usize> {
        ocr::word_at(&self.words, q, false)
    }
    fn on_live(&self, q: P) -> bool {
        !self.words.is_empty()
            && self.frame.is_none()
            && (q - self.live_spot()).len() < 16.0 * self.k
    }
    /// The place in the text that a person types.
    fn letter_at(&self, q: P) -> Option<usize> {
        let e = self.edit.as_ref()?;
        let (l, at) = self.paint.layout(&self.doc.marks[e.mark]).ok()?;
        let (mut after, mut inside) = Default::default();
        let mut m = Default::default();
        let q = q - at;
        unsafe {
            l.HitTestPoint(q.x, q.y, &mut after, &mut inside, &mut m)
                .ok()?;
        }
        let step = if after.as_bool() { m.length } else { 0 };
        Some((m.textPosition + step) as usize)
    }

    fn cursor_at(&self, q: P) -> PCWSTR {
        if q.y < self.theme.design.toolbar() * self.k || self.on_live(q) {
            return IDC_ARROW;
        }
        if self.copy_all_box().is_some_and(|b| b.has(q)) {
            return IDC_ARROW;
        }
        if let Some(f) = &self.frame {
            return crop::cursor(f, &self.doc.size(), &self.view, q, self.k);
        }
        match self.handle_at(q) {
            Some(Handle::Side(x, y)) => return crop::side_cursor(x, y),
            Some(_) => return IDC_HAND,
            None => {}
        }
        let at = self.view.from(q);
        if self.tool != Tool::Select {
            return IDC_CROSS;
        }
        if let Some(i) = self.mark_at(at) {
            let typing = self.edit.as_ref().is_some_and(|e| e.mark == i);
            return if typing { IDC_IBEAM } else { IDC_SIZEALL };
        }
        if self.word_at(at).is_some() {
            IDC_IBEAM
        } else {
            IDC_ARROW
        }
    }

    // ------------------------------------------------------------ mouse

    fn mouse_down(&mut self, q: P, double: bool) {
        let was = self.pop.as_ref().map(|p| p.menu);
        self.close_pop();
        self.tip = None;
        if q.y < self.theme.design.toolbar() * self.k {
            return self.bar_down(q, was);
        }
        if self.on_live(q) {
            let on = !self.lit;
            self.end_edit();
            (self.lit, self.read) = (on, None);
            self.sel.clear();
            return self.dirt(TOP | BAR);
        }
        if self.copy_all_box().is_some_and(|b| b.has(q)) {
            return self.copy_all_text();
        }
        let at = self.view.from(q);
        if let Some(f) = &self.frame {
            match crop::take(f, &self.doc.size(), &self.view, q, self.k, double) {
                Some(g) => self.drag = Drag::Crop(g),
                None => self.press(Btn::Apply, false),
            }
            return;
        }
        if let Some(handle) = self.handle_at(q) {
            if self.edit.is_none() {
                self.doc.note();
            }
            let start = self.doc.marks[self.sel[0]].clone();
            self.drag = Drag::Pull { handle, start };
            return;
        }
        let hit = self.mark_at(at);
        if let Some(e) = &self.edit {
            if hit == Some(e.mark) {
                if let Some(i) = self.letter_at(at) {
                    let shift = held(VK_SHIFT);
                    self.type_in(|w| if double { w.word(i) } else { w.place(i, shift) });
                    self.drag = if double { Drag::None } else { Drag::Type };
                }
                return;
            }
            self.end_edit();
        }
        // The end of a text can remove an empty mark, so look again.
        let hit = self.mark_at(at);
        self.dirt(TOP | BAR);
        let base = self.doc.marks.len();
        match self.tool {
            Tool::Sketch => {
                self.sel.clear();
                self.doc.note();
                let line = vec![at];
                self.drag = Drag::Sketch { line, base };
                return;
            }
            Tool::Marker => {
                self.sel.clear();
                self.doc.note();
                self.drag = Drag::Marker { from: at, base };
                return;
            }
            Tool::Select => {}
        }
        if let Some(i) = hit {
            (self.read, self.lit) = (None, false);
            if double && self.doc.marks[i].holds_text() {
                return self.start_edit(i, true);
            }
            if held(VK_SHIFT) {
                if let Some(n) = self.sel.iter().position(|s| *s == i) {
                    self.sel.remove(n);
                    return;
                }
                self.sel.push(i);
            } else if !self.sel.contains(&i) {
                self.sel = vec![i];
            }
            self.doc.note();
            let start = self.sel.iter().map(|i| self.doc.marks[*i].clone());
            self.drag = Drag::Move {
                from: at,
                start: start.collect(),
                copied: false,
            };
            return;
        }
        self.sel.clear();
        self.read = None;
        if let Some(i) = self.word_at(at) {
            self.drag = Drag::Read(i);
            if double {
                self.read = Some((i, i));
            }
        } else if !self.fits {
            self.drag = Drag::Pan {
                from: q,
                view: self.view,
            };
        }
    }

    /// Does the pointer go slowly enough to look for a place?
    fn is_slow(&mut self, q: P) -> bool {
        const SLOW: f32 = 350.0;
        let (last, at, _) = self.pace;
        let t = last.elapsed().as_secs_f32();
        if t > 0.008 {
            self.pace = (Instant::now(), q, (q - at).len() / self.k / t);
        }
        self.pace.2 < SLOW
    }

    fn mouse_move(&mut self, q: P) {
        let at = self.view.from(q);
        let (shift, alt, ctrl) = (held(VK_SHIFT), held(VK_MENU), held(VK_CONTROL));
        let slack = 3.0 * self.k / self.view.k;
        let all = self.doc.size();
        let slow = self.is_slow(q);
        let mut drag = std::mem::replace(&mut self.drag, Drag::None);
        match &mut drag {
            Drag::None => {
                self.bar_move(q);
            }
            Drag::Pan { from, view } => {
                let v = super::paint::View {
                    at: view.at + (q - *from),
                    ..*view
                };
                self.jump(v);
            }
            Drag::Move {
                from,
                start,
                copied,
            } => {
                let mut d = at - *from;
                if d.len() < slack && !*copied {
                    d = p(0.0, 0.0);
                } else if alt && !*copied {
                    // The marks stay, and copies of them move.
                    for (i, m) in self.sel.iter().zip(&*start) {
                        self.doc.marks[*i] = m.clone();
                    }
                    let n = self.doc.marks.len();
                    self.doc.marks.extend(start.iter().cloned());
                    self.sel = (n..n + start.len()).collect();
                    *copied = true;
                }
                if shift {
                    // Only along one axis.
                    if d.x.abs() > d.y.abs() {
                        d.y = 0.0
                    } else {
                        d.x = 0.0
                    }
                }
                let mut b = start[0].bounds();
                for m in &start[1..] {
                    let n = m.bounds();
                    b = Bx::new(b.l.min(n.l), b.t.min(n.t), b.r.max(n.r), b.b.max(n.b));
                }
                self.guides = (None, None);
                // Guides hold a mark at a line. In a fast movement that feels like a jerk.
                if slow && !ctrl && d != p(0.0, 0.0) {
                    let mut others = vec![all];
                    let rest = self.doc.marks.iter().enumerate();
                    others.extend(
                        rest.filter(|(i, _)| !self.sel.contains(i))
                            .map(|(_, m)| m.bounds()),
                    );
                    let (snap, x, y) = align(&b.shift(d), &others, slack * 1.3);
                    let lock = |on: bool, v: f32| if shift && on { 0.0 } else { v };
                    d = d + p(lock(d.x == 0.0, snap.x), lock(d.y == 0.0, snap.y));
                    self.guides = (x, y);
                }
                for (i, m) in self.sel.iter().zip(&*start) {
                    let mut m = m.clone();
                    m.shift(d);
                    self.doc.marks[*i] = m;
                }
                self.dirt(INK | TOP);
            }
            Drag::Pull { handle, start } => {
                let m = &mut self.doc.marks[self.sel[0]];
                if m.kind == Kind::Text {
                    // From now on, the person chooses the width.
                    m.amount = 1.0;
                }
                m.pull(*handle, start, at, shift, alt);
                ok(self.paint.fit(m));
                self.dirt(INK | TOP);
            }
            Drag::Crop(g) => {
                self.frame = Some(crop::pull(g, at, &all, shift, alt));
                self.dirt(TOP | BAR);
            }
            Drag::Sketch { line, base } => {
                line.push(at);
                let m = self.free_line(line);
                self.doc.marks.truncate(*base);
                self.doc.marks.push(m);
                self.dirt(INK);
            }
            Drag::Marker { from, base } => {
                self.doc.marks.truncate(*base);
                if (at - *from).len() > slack {
                    self.mark_from_to(*from, at);
                }
                self.dirt(INK);
            }
            Drag::Read(a) => {
                if let Some(z) = ocr::word_at(&self.words, at, true) {
                    self.read = Some(((*a).min(z), (*a).max(z)));
                    self.dirt(TOP);
                }
            }
            Drag::Type => {
                if let Some(i) = self.letter_at(at) {
                    self.type_in(|w| w.place(i, true));
                }
            }
            Drag::Pad | Drag::Slide(_) => {}
        }
        self.drag = drag;
    }

    fn free_line(&self, line: &[P]) -> Mark {
        let mut style = self.prefs.style.clone();
        style.width *= self.unit;
        let line = smooth(line, 2.0 * self.k / self.view.k);
        Mark::free(&[line], style, &self.prefs.font)
    }

    fn mouse_up(&mut self, q: P) {
        self.bar_up(q);
        self.guides = (None, None);
        self.dirt(TOP | BAR);
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Move { .. } | Drag::Pull { .. } | Drag::Marker { .. } => {
                if let (None, Some(m)) = (&self.edit, self.sel.first()) {
                    // A box that was pulled over its own side is in order again.
                    let m = &mut self.doc.marks[*m];
                    if !m.is_line() && m.kind != Kind::Sketch {
                        m.bx = m.bx.norm();
                    }
                }
                if self.edit.is_none() {
                    self.doc.tidy();
                }
            }
            Drag::Crop(_) => {
                let all = self.doc.size();
                self.frame = self
                    .frame
                    .map(|f| crop::settled(f, &all, &self.view, self.k));
                self.dirt(TOP | BAR);
            }
            Drag::Sketch { line, base } => self.end_sketch(line, base),
            _ => {}
        }
    }

    /// Changes the drawing into the shape that it looks like, and offers the original.
    fn end_sketch(&mut self, line: Vec<P>, base: usize) {
        self.doc.marks.truncate(base);
        let free = self.free_line(&line);
        let smooth = smooth(&line, 2.0 * self.k / self.view.k);
        let mut font = self.prefs.font.clone();
        font.size *= self.unit;
        let found = recognize(&smooth, &free.style, &font);
        self.doc.marks.push(found.clone().unwrap_or(free.clone()));
        if let Some(found) = found {
            self.sketch = Some((free, found, true));
            self.open_pop(Menu::Sketch);
        }
        self.dirt(INK | TOP | BAR);
    }

    fn pipette_message(&mut self, msg: u32, l: LPARAM) -> Option<LRESULT> {
        let q = point(l);
        let at = Pt {
            x: q.x as i32,
            y: q.y as i32,
        };
        let pipette = self.pipette.as_mut()?;
        match msg {
            WM_SETCURSOR => {
                pipette.show();
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => pipette.point(at),
            WM_LBUTTONUP => {
                let c = pipette.color(at);
                self.pipette = None;
                self.use_color(c);
            }
            WM_RBUTTONUP => self.pipette = None,
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn pop_message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let q = point(l);
        let m = self.model();
        let pop = self.shell.pop.as_mut()?;
        match msg {
            WM_MOUSEWHEEL => self.scroll_fonts(-notches(w) * WHEEL),
            WM_SETCURSOR => {
                let c = if pop.menu == Menu::Pad {
                    IDC_CROSS
                } else {
                    IDC_ARROW
                };
                unsafe { SetCursor(Some(cursor::system(c))) };
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => {
                track_leave(pop.hwnd, false);
                match self.drag {
                    Drag::Pad => {
                        let u = pop.part(Act::Pad, q);
                        if let Some(l) = self.pad.last_mut() {
                            l.push(u);
                        }
                        self.paint_pop();
                    }
                    Drag::Slide(a) => {
                        let to = pop.part(a, q);
                        self.slide(a, to);
                    }
                    _ if !pop.moves.new_place(q) => {}
                    _ => {
                        ok(pop.point(Some(q), &m));
                        if let Some(Act::Font(i)) = pop.hit(q) {
                            self.pick_font(i);
                        }
                    }
                }
            }
            WM_MOUSELEAVE => {
                pop.moves.left();
                ok(pop.point(None, &m));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => match pop.hit(q) {
                Some(Act::Pad) => {
                    unsafe { SetCapture(pop.hwnd) };
                    self.pad.push(vec![pop.part(Act::Pad, q)]);
                    self.drag = Drag::Pad;
                }
                Some(a) if a.slides() => {
                    unsafe { SetCapture(pop.hwnd) };
                    let to = pop.part(a, q);
                    if a != Act::Bar {
                        self.note_style();
                    }
                    self.drag = Drag::Slide(a);
                    self.slide(a, to);
                }
                _ => {}
            },
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                match std::mem::replace(&mut self.drag, Drag::None) {
                    Drag::Pad => {}
                    Drag::Slide(_) => {
                        if self.edit.is_none() {
                            self.doc.tidy();
                        }
                    }
                    _ => {
                        if let Some(a) = pop.hit(q) {
                            self.choose(a);
                        }
                    }
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    // ------------------------------------------------------------ keyboard

    fn char(&mut self, u: u16) {
        if u < 32 || u == 127 {
            return;
        }
        // AltGr is Ctrl and Alt together, and it makes letters.
        if held(VK_CONTROL) && !held(VK_MENU) {
            return;
        }
        match (self.menu(), char::from_u32(u as u32)) {
            (Some(Menu::Colors(_)), Some(c)) => return self.type_hex(c),
            (Some(Menu::Fonts), Some(c)) => {
                if let Some(f) = &mut self.choice.faces {
                    f.put(c);
                    self.paint_pop();
                }
                return;
            }
            _ => {}
        }
        if self.edit.is_none() {
            let c = char::from_u32(u as u32).unwrap_or(' ').to_ascii_uppercase();
            if self.menu() == Some(Menu::Of(Btn::Shapes)) {
                return self.letter(c);
            }
            // With a box selected, letters are its text. Without one, they are tools.
            let one = match self.sel[..] {
                [i] if self.doc.marks[i].holds_text() => Some(i),
                _ => None,
            };
            let Some(i) = one else { return self.letter(c) };
            self.start_edit(i, true);
        }
        self.type_in(|w| w.put_units(&[u]));
    }

    /// A letter chooses a tool or a shape.
    fn letter(&mut self, c: char) {
        if let Some(i) = SHAPES.iter().position(|s| s.key == c) {
            self.rest();
            return self.add_shape(i);
        }
        let b = match c {
            'S' => Btn::Sketch,
            'T' => Btn::Text,
            'H' => Btn::Marker,
            'C' => Btn::Crop,
            _ => return,
        };
        self.press(b, false);
    }

    /// Keys for the color panel. False if the key is not for it.
    fn color_key(&mut self, k: VIRTUAL_KEY) -> bool {
        let typed = self.choice.typed.take();
        match (k, typed) {
            (VK_RETURN, Some(s)) => {
                self.use_hex(&s);
            }
            (VK_ESCAPE, Some(_)) => {}
            (VK_RETURN, None) => self.close_pop(),
            (VK_BACK, s) => {
                let mut s = s.unwrap_or_else(|| tint::hex(self.choice.tint.color(1.0)));
                s.pop();
                self.choice.typed = Some(s);
            }
            (_, s) => {
                self.choice.typed = s;
                return false;
            }
        }
        self.paint_pop();
        true
    }

    /// Keys for the font list. It takes all of them.
    fn font_key(&mut self, k: VIRTUAL_KEY) {
        let Some(f) = &mut self.choice.faces else {
            return;
        };
        let page = (VIEW / ROW) as isize - 1;
        let by = match k {
            VK_UP => -1,
            VK_DOWN => 1,
            VK_PRIOR => -page,
            VK_NEXT => page,
            VK_HOME => isize::MIN,
            VK_END => isize::MAX,
            VK_RETURN => return self.use_font(),
            VK_ESCAPE if f.find.is_empty() => {
                return self.press(Btn::Type, false);
            }
            VK_ESCAPE => {
                f.clear();
                return self.paint_pop();
            }
            VK_BACK => {
                f.back();
                return self.paint_pop();
            }
            _ => return,
        };
        f.step(by);
        if let Some(p) = &mut self.pop {
            p.mouse = None;
        }
        self.paint_pop();
        self.show_scroll();
    }

    fn key(&mut self, k: VIRTUAL_KEY) -> bool {
        let (shift, alt, ctrl) = (held(VK_SHIFT), held(VK_MENU), held(VK_CONTROL));
        ok(self.land());
        if ctrl && !alt {
            return self.shortcut(k, shift);
        }
        if alt {
            return false;
        }
        if k == VK_ESCAPE && self.pipette.take().is_some() {
            return true;
        }
        match self.menu() {
            Some(Menu::Colors(_)) if self.color_key(k) => return true,
            Some(Menu::Fonts) => {
                self.font_key(k);
                return true;
            }
            _ => {}
        }
        if self.edit.is_some() {
            return self.edit_key(k, shift, false);
        }
        match k {
            VK_ESCAPE => {
                if self.pop.is_some() {
                    self.close_pop();
                } else if self.frame.is_some() || !self.sel.is_empty() || self.tool != Tool::Select
                {
                    self.rest();
                } else if self.read.is_some() || self.lit {
                    (self.read, self.lit) = (None, false);
                    self.dirt(TOP);
                } else {
                    self.leave();
                }
            }
            VK_RETURN if self.menu() == Some(Menu::Pad) => self.act(Act::PadDone),
            // A person who chooses in a menu does not want to close the window.
            VK_RETURN if self.menu().is_some_and(|m| m != Menu::Sketch) => self.close_pop(),
            VK_RETURN if self.frame.is_some() => self.press(Btn::Apply, false),
            VK_RETURN => match self.sel[..] {
                [i] if self.doc.marks[i].holds_text() => self.start_edit(i, true),
                _ => self.close(End::Save),
            },
            VK_DELETE | VK_BACK => self.delete(),
            VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN => {
                let far = if shift { 10.0 } else { 1.0 };
                let d = match k {
                    VK_LEFT => p(-far, 0.0),
                    VK_RIGHT => p(far, 0.0),
                    VK_UP => p(0.0, -far),
                    _ => p(0.0, far),
                };
                if self.sel.is_empty() {
                    self.pan(d * (-60.0 * self.k / far));
                } else {
                    self.doc.note();
                    for i in &self.sel {
                        self.doc.marks[*i].shift(d * self.unit.max(1.0));
                    }
                    self.dirt(INK | TOP);
                }
            }
            VK_TAB if !self.doc.marks.is_empty() => {
                let n = self.doc.marks.len();
                let step = if shift { n - 1 } else { 1 };
                let i = self.sel.first().map_or(0, |i| (i + step) % n);
                self.sel = vec![i];
                self.dirt(TOP | BAR);
            }
            _ => return false,
        }
        true
    }

    fn edit_key(&mut self, k: VIRTUAL_KEY, shift: bool, ctrl: bool) -> bool {
        let step = match (k, ctrl) {
            (VK_LEFT, false) => Step::Left,
            (VK_LEFT, true) => Step::WordLeft,
            (VK_RIGHT, false) => Step::Right,
            (VK_RIGHT, true) => Step::WordRight,
            (VK_HOME, false) => Step::Home,
            (VK_HOME, true) => Step::First,
            (VK_END, false) => Step::End,
            (VK_END, true) => Step::Last,
            (VK_UP | VK_DOWN, _) => {
                self.line_up_or_down(k == VK_UP, shift);
                return true;
            }
            (VK_BACK, _) => {
                let s = if ctrl { Step::WordLeft } else { Step::Left };
                self.type_in(|w| w.delete(s));
                return true;
            }
            (VK_DELETE, _) => {
                let s = if ctrl { Step::WordRight } else { Step::Right };
                self.type_in(|w| w.delete(s));
                return true;
            }
            (VK_ESCAPE, _) | (VK_RETURN, true) => {
                self.end_edit();
                return true;
            }
            (VK_RETURN, _) => {
                self.type_in(|w| w.put("\n"));
                return true;
            }
            _ => return false,
        };
        self.type_in(|w| w.go(step, shift));
        true
    }

    fn line_up_or_down(&mut self, up: bool, keep: bool) {
        let Some(e) = &self.edit else { return };
        let Ok((l, at)) = self.paint.layout(&self.doc.marks[e.mark]) else {
            return;
        };
        let (mut x, mut y) = (0.0, 0.0);
        let mut m = Default::default();
        let caret = e.words.caret as u32;
        if unsafe { l.HitTestTextPosition(caret, false, &mut x, &mut y, &mut m) }.is_ok() {
            let y = if up {
                y - m.height / 2.0
            } else {
                y + m.height * 1.5
            };
            if let Some(i) = self.letter_at(p(x, y) + at) {
                self.type_in(|w| w.place(i, keep));
            }
        }
    }

    fn shortcut(&mut self, k: VIRTUAL_KEY, shift: bool) -> bool {
        let middle = self.visible().mid();
        let editing = self.edit.is_some();
        // The same tools with Ctrl and Shift. They also work while a box is selected.
        let shape = match (shift, k) {
            (true, VK_A) => Some('A'),
            (true, VK_I) => Some('L'),
            (true, VK_R) => Some('R'),
            (true, VK_O) => Some('O'),
            (true, VK_B) => Some('B'),
            (true, VK_P) => Some('P'),
            (true, VK_G) => Some('G'),
            (true, VK_L) => Some('Z'),
            (true, VK_K) => Some('K'),
            _ => None,
        };
        if let Some(c) = shape {
            self.letter(c);
            return true;
        }
        let tool = match (shift, k) {
            (true, VK_S) => Some(Btn::Sketch),
            (true, VK_T) => Some(Btn::Text),
            (true, VK_H) => Some(Btn::Marker),
            _ => None,
        };
        if let Some(b) = tool {
            self.press(b, false);
            return true;
        }
        match k {
            VK_Z => self.undo(shift),
            VK_Y => self.undo(true),
            VK_C => self.copy(),
            VK_X => {
                self.copy();
                if editing {
                    self.type_in(|w| w.put(""));
                } else {
                    self.delete();
                }
            }
            VK_V if matches!(self.menu(), Some(Menu::Colors(_))) => {
                let text = crate::clipboard::text(self.main);
                self.use_hex(&text.unwrap_or_default());
            }
            VK_V => self.paste(),
            VK_A if editing => self.type_in(|w| w.all()),
            VK_A if !self.doc.marks.is_empty() && self.draws() => {
                self.sel = (0..self.doc.marks.len()).collect();
                self.dirt(TOP | BAR);
            }
            VK_A if !self.words.is_empty() => {
                self.read = Some((0, self.words.len() - 1));
                self.dirt(TOP);
            }
            VK_D => self.duplicate(),
            VK_S => self.close(End::Save),
            VK_W => self.leave(),
            VK_K => self.press(Btn::Crop, false),
            VK_M if self.theme.cupertino() => self.press(Btn::Markup, false),
            VK_L => self.press(Btn::Rotate, false),
            VK_R => self.press(Btn::Rotate, true),
            VK_B if !self.sel.is_empty() => self.act(Act::Bold),
            VK_I if !self.sel.is_empty() => self.act(Act::Italic),
            VK_U if !self.sel.is_empty() => self.act(Act::Underline),
            VK_OEM_PLUS | VK_ADD => self.zoom(self.target().k * 1.5, middle),
            VK_OEM_MINUS | VK_SUBTRACT => self.zoom(self.target().k / 1.5, middle),
            VK_0 | VK_NUMPAD0 => self.zoom(0.0, middle),
            _ if editing => return self.edit_key(k, shift, true),
            _ => return false,
        }
        true
    }
}
