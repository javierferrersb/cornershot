//! The editor for a picture: its state, its view, and what it needs from the shared window.

use super::bar::{Btn, Look, MIN_WIDTH, OPEN_WIDTH, is_small};
use super::crop::Grip;
use super::draw::{COPIED_IN, COPIED_OUT};
use super::flight::Flight;
use super::glow::Glow;
use super::mark::*;
use super::ocr::{self, Word};
use super::paint::{Painter, View};
use super::pipette::Pipette;
use super::pop::{self, Act, Choice, Menu, Model, Pop};
use super::prefs::Prefs;
use super::shell::*;
use super::subject::{self, Subject};
use super::words::Words;
use super::{Closed, Open, float};
use crate::geom::{Pt, Rect};
use crate::gfx::*;
use crate::image::Image;
use crate::msg::*;
use crate::worker::Shot;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const MAX_ZOOM: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Sketch,
    Marker,
}

/// What the pointer does while the button is down.
pub enum Drag {
    None,
    /// Marks move: the start, the marks at the start, and if they are copies.
    Move {
        from: P,
        start: Vec<Mark>,
        copied: bool,
    },
    Pull {
        handle: Handle,
        start: Mark,
    },
    /// The crop frame.
    Crop(Grip),
    Sketch {
        line: Vec<P>,
        base: usize,
    },
    Marker {
        from: P,
        base: usize,
    },
    /// Selects text of the picture, from this word.
    Read(usize),
    /// Selects text that a person types.
    Type,
    Pan {
        from: P,
        view: View,
    },
    Pad,
    /// A slider of a menu.
    Slide(Act),
}

pub struct Edit {
    pub mark: usize,
    pub words: Words,
}

pub struct Editor {
    pub shell: Shell,
    pub paint: Painter,
    pub prefs: Prefs,
    /// The drawing tools are open. Only the design "Cupertino" can hide them.
    pub tools: bool,
    pub base: Picture,
    pub ink: Picture,
    pub top: Picture,
    pub photo: ID2D1Bitmap1,
    /// The picture that `photo` shows.
    shown: Arc<Image>,
    pub shot: Shot,
    pub doc: Doc,
    /// One point in pixels of the picture. New marks get their size from it.
    pub unit: f32,
    pub view: View,
    aim: Option<(View, Instant)>,
    /// The last frame of a scroll of the font list.
    scrolled: Option<Instant>,
    /// The whole picture is visible, and stays so when the window changes its size.
    pub fits: bool,
    pub tool: Tool,
    pub sel: Vec<usize>,
    pub edit: Option<Edit>,
    pub frame: Option<Bx>,
    pub guides: (Option<f32>, Option<f32>),
    pub words: Vec<Word>,
    pub read: Option<(usize, usize)>,
    /// The button for text recognition is on.
    pub lit: bool,
    /// The button that copies the picture did its work.
    pub took: bool,
    /// When the button for all text did its work.
    pub copied: Option<Instant>,
    pub reading: usize,
    /// How fast the pointer goes: the time, the place, and points per second.
    pub pace: (Instant, P, f32),
    /// What the picture shows, when the search found something.
    pub subject: Option<Subject>,
    glow: Option<Glow>,
    pub drag: Drag,
    pub sketch: Option<(Mark, Mark, bool)>,
    pub pad: Vec<Vec<P>>,
    pub pipette: Option<Pipette>,
    pub caret: bool,
}

impl Deref for Editor {
    type Target = Shell;
    fn deref(&self) -> &Shell {
        &self.shell
    }
}
impl DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

impl Editor {
    /// `stay` = the windows that a person must still find.
    pub fn open(o: Open, stay: &[Rect]) -> Result<Editor> {
        let t = Instant::now();
        let img = o.shot.img.clone();
        let (shell, to) = Shell::new(&Plan {
            gfx: o.gfx,
            main: o.main,
            file: &o.shot.file,
            screen: o.screen,
            picture: &img,
            wide: OPEN_WIDTH,
            below: 0.0,
            stay,
        })?;
        let g = o.gfx;
        let (w, h) = shell.size;
        let paint = Painter::new(g)?;
        let photo = paint.photo(&img)?;
        let (base, ink, top) = (g.picture(w, h)?, g.picture(w, h)?, g.picture(w, h)?);
        for p in [&base, &ink, &top] {
            shell.add_layer(&p.sprite.cast()?)?;
        }
        let prefs = Prefs::load();
        let mut e = Editor {
            shell,
            paint,
            base,
            ink,
            top,
            photo,
            shown: img.clone(),
            doc: Doc::new(img),
            shot: o.shot,
            unit: 1.0,
            view: View {
                k: 1.0,
                at: p(0.0, 0.0),
            },
            aim: None,
            scrolled: None,
            fits: true,
            tool: Tool::Select,
            sel: Vec::new(),
            edit: None,
            frame: None,
            guides: (None, None),
            words: Vec::new(),
            read: None,
            lit: false,
            took: false,
            copied: None,
            reading: 0,
            pace: (t, p(0.0, 0.0), 0.0),
            subject: None,
            glow: None,
            drag: Drag::None,
            sketch: None,
            pad: Vec::new(),
            pipette: None,
            caret: false,
            tools: o.tools || prefs.tools,
            prefs,
        };
        e.layout()?;
        e.unit = e.k / e.view.k;
        e.refresh();
        // The thumbnail stays until this window covers it, so nothing blinks.
        e.take_off(o.from, to)?;
        crate::log(&format!("editor open after {} ms", t.elapsed().as_millis()));
        Ok(e)
    }

    /// Opens the menu of a right click at a point of the window.
    pub fn open_rows(&mut self, at: P) {
        let rows = if !self.sel.is_empty() {
            pop::MARK_ROWS
        } else if self.read.is_some() {
            pop::TEXT_ROWS
        } else if self.subject.is_some() {
            pop::SUBJECT_ROWS
        } else {
            pop::PICTURE_ROWS
        };
        self.choice = Choice {
            rows,
            at,
            ..Default::default()
        };
        self.open_pop(Menu::Rows);
        if rows == pop::SUBJECT_ROWS {
            ok(self.fit_glow());
            if let Some(l) = &self.glow {
                ok(l.once(&self.g));
            }
        }
    }
    // ------------------------------------------------------------ view

    /// The place for the picture when all of it is visible.
    fn room(&self) -> Bx {
        let d = self.theme.design;
        let (m, top) = (d.margin() * self.k, (d.toolbar() + d.below_bar()) * self.k);
        Bx::new(m, top, self.size.0 - m, self.size.1 - m)
    }
    fn fit_view(&self) -> View {
        let (r, s) = (self.room(), self.doc.size());
        let k = (r.w() / s.r)
            .min(r.h() / s.b)
            .min(self.k / self.doc.img.scale);
        let at = r.mid() - p(s.r, s.b) * (k / 2.0);
        View {
            k,
            // Whole pixels are sharp, but in a movement they would tremble.
            at: if self.sizing.is_some() {
                at
            } else {
                p(at.x.round(), at.y.round())
            },
        }
    }
    /// The same view, but without empty space that it does not need.
    fn held(&self, mut v: View) -> View {
        let s = self.doc.size();
        let all = Bx::new(
            0.0,
            self.theme.design.toolbar() * self.k,
            self.size.0,
            self.size.1,
        );
        let hold = |at: f32, size: f32, a: f32, b: f32| {
            if size <= b - a {
                (a + b - size) / 2.0
            } else {
                at.clamp(b - size, a)
            }
        };
        v.at.x = hold(v.at.x, s.r * v.k, all.l, all.r);
        v.at.y = hold(v.at.y, s.b * v.k, all.t, all.b);
        v
    }
    pub fn target(&self) -> View {
        self.aim.map_or(self.view, |a| a.0)
    }
    /// Zooms to a scale; the point `q` of the window keeps its place.
    pub fn zoom(&mut self, k: f32, q: P) {
        let fit = self.fit_view();
        let k = k.clamp(fit.k, MAX_ZOOM * self.k);
        self.fits = k <= fit.k * 1.001;
        let v = self.target();
        let v = View {
            k,
            at: q - (q - v.at) * (k / v.k),
        };
        self.go(if self.fits { fit } else { self.held(v) });
    }
    pub fn pan(&mut self, d: P) {
        if !self.fits {
            let mut v = self.target();
            v.at = v.at + d;
            self.go(self.held(v));
        }
    }
    pub fn jump(&mut self, v: View) {
        (self.aim, self.view) = (None, self.held(v));
        self.dirt(PHOTO | INK | TOP);
    }
    fn go(&mut self, v: View) {
        let last = self.aim.map_or_else(Instant::now, |a| a.1);
        self.aim = Some((v, last));
        self.tick();
    }
    /// Scrolls the font list, in points.
    pub fn scroll_fonts(&mut self, by: f32) {
        if let Some(f) = &mut self.choice.faces {
            f.scroll(by);
            self.show_scroll();
        }
    }
    /// Starts the movement of the font list to its new place.
    pub fn show_scroll(&mut self) {
        self.scrolled = Some(Instant::now());
        self.tick();
    }
    /// The button for all text says that it worked.
    pub fn show_copied(&mut self) {
        self.copied = Some(Instant::now());
        self.tick();
        self.dirt(TOP);
    }
    fn frame_of_tick(&mut self) {
        let Some(from) = self.copied else { return };
        let t = from.elapsed().as_secs_f32();
        if t > COPIED_IN && t < COPIED_OUT {
            return;
        }
        if t > COPIED_OUT + COPIED_IN || !self.lit {
            self.copied = None;
        }
        self.dirt(TOP);
    }
    fn frame_of_fonts(&mut self) {
        let Some(last) = self.scrolled else { return };
        let now = Instant::now();
        let open = self.pop.as_ref().is_some_and(|p| p.menu == Menu::Fonts);
        let Some(f) = self.choice.faces.as_mut().filter(|_| open) else {
            self.scrolled = None;
            return;
        };
        let more = f.glide(part_of_way(now - last));
        self.scrolled = more.then_some(now);
        self.paint_pop();
        // Another row can be below the pointer now.
        let hit = |p: &Pop| p.mouse.and_then(|q| p.hit(q));
        if let Some(Act::Font(i)) = self.pop.as_ref().and_then(hit) {
            self.pick_font(i);
        }
    }
    pub fn pick_font(&mut self, i: usize) {
        if let Some(f) = &mut self.choice.faces
            && f.pick != Some(i)
        {
            f.pick = Some(i);
            self.paint_pop();
        }
    }
    /// One frame of a zoom or a pan.
    fn frame_of_view(&mut self) {
        let Some((to, last)) = self.aim else { return };
        let now = Instant::now();
        let f = part_of_way(now - last);
        let v = &mut self.view;
        let k = v.k * (to.k / v.k).powf(f);
        // The place follows the scale, so the point below the pointer does not move.
        let part = if (to.k - v.k).abs() > 1e-5 {
            (k - v.k) / (to.k - v.k)
        } else {
            f
        };
        v.at = v.at + (to.at - v.at) * part;
        v.k = k;
        let near = (to.at - v.at).len() < 0.4 && (to.k / v.k - 1.0).abs() < 0.0008;
        self.aim = Some((to, now));
        if near {
            self.view = to;
            self.aim = None;
        }
        self.dirt(PHOTO | INK | TOP);
    }
    pub fn moving(&self) -> bool {
        self.aim.is_some() || self.sizing.is_some()
    }

    // ------------------------------------------------------------ state

    /// A person can draw and move marks. Without the tools, marks are only a picture.
    pub fn draws(&self) -> bool {
        self.tools || !self.theme.cupertino()
    }
    /// What the colors in the toolbar change: the text, the marker or the line.
    pub fn inks(&self) -> Btn {
        let one = self.sel.first().and_then(|i| self.doc.marks.get(*i));
        match (one.map(|m| m.kind), self.tool) {
            (Some(Kind::Text), _) => Btn::Type,
            (Some(Kind::Marker), _) | (None, Tool::Marker) => Btn::Marker,
            _ => Btn::Lines,
        }
    }

    /// The picture with its marks, in full size.
    pub fn finished(&self) -> Arc<Image> {
        if self.doc.marks.is_empty() {
            return self.doc.img.clone();
        }
        match self.paint.finish(&self.doc, self.unit) {
            Ok(i) => Arc::new(i),
            Err(e) => {
                crate::log(&format!("marks not drawn: {e}"));
                self.doc.img.clone()
            }
        }
    }

    // ------------------------------------------------------------ text recognition

    pub fn start_reading(&mut self) {
        self.words.clear();
        (self.read, self.lit) = (None, false);
        self.subject = None;
        if let Some(old) = self.glow.take() {
            ok(self.body.Children().and_then(|c| c.Remove(&old.root)));
        }
        self.reading += 1;
        let (to, n) = (self.hwnd.0 as isize, self.reading);
        ocr::start(self.doc.img.clone(), move |words| {
            let b = Box::into_raw(Box::new(words));
            let (h, l) = (HWND(to as _), LPARAM(b as isize));
            if unsafe { PostMessageW(Some(h), MSG_WORDS, WPARAM(n), l) }.is_err() {
                drop(unsafe { Box::from_raw(b) });
            }
        });
        subject::start(self.doc.img.clone(), move |found| {
            let b = Box::into_raw(Box::new(found));
            let (h, l) = (HWND(to as _), LPARAM(b as isize));
            if unsafe { PostMessageW(Some(h), MSG_SUBJECT, WPARAM(n), l) }.is_err() {
                drop(unsafe { Box::from_raw(b) });
            }
        });
    }
    pub fn got_subject(&mut self, n: usize, found: Option<Subject>) {
        if n == self.reading {
            self.subject = found;
            // An open menu gets the new options.
            if self.menu() == Some(Menu::Rows) && self.sel.is_empty() && self.read.is_none() {
                self.open_rows(self.choice.at);
            }
        }
    }
    /// Only the subject, with the marks that are on it.
    pub fn cut_out(&self) -> Option<Arc<Image>> {
        let s = self.subject.as_ref()?;
        Some(Arc::new(s.cut(&self.finished())))
    }
    /// Makes the light around the subject, for the present view.
    fn fit_glow(&mut self) -> Result<()> {
        let Some(s) = &self.subject else {
            return Ok(());
        };
        if self.glow.is_none() {
            let new = Glow::new(&self.g)?;
            // Below the toolbar.
            let bar = &self.bar.sprite;
            self.body.Children()?.InsertBelow(&new.root, bar)?;
            self.glow = Some(new);
        }
        match &mut self.glow {
            Some(l) => l.fit(
                &self.shell.g,
                &s.edge,
                self.view,
                self.shell.size,
                self.shell.k,
            ),
            None => Ok(()),
        }
    }
    /// The edge of the subject is white while the pointer is on one of its options.
    fn light_subject(&mut self) -> Result<()> {
        let on = self.pop.as_ref().is_some_and(|p| p.on_subject());
        if on {
            self.fit_glow()?;
        }
        match &mut self.glow {
            Some(l) => l.steady(&self.shell.g, on),
            None => Ok(()),
        }
    }
    pub fn got_words(&mut self, n: usize, words: Vec<Word>) {
        if n == self.reading {
            self.words = words;
            self.dirt(TOP);
        }
    }

    // ------------------------------------------------------------ small windows

    pub fn open_pipette(&mut self) {
        let made = float(Some(self.hwnd), WS_EX_TOPMOST).and_then(|h| {
            Pipette::open(h).inspect_err(|_| {
                let _ = unsafe { DestroyWindow(h) };
            })
        });
        match made {
            Ok(p) => self.pipette = Some(p),
            Err(e) => ok(Err(e)),
        }
    }
}

/// Each frame goes a part of the rest of the way, at each refresh rate in the same time.
fn part_of_way(t: Duration) -> f32 {
    1.0 - (-t.as_secs_f32().min(0.05) * 24.0).exp()
}

impl Drop for Editor {
    fn drop(&mut self) {
        self.pipette = None;
    }
}

impl Window for Editor {
    fn layout_inside(&mut self, w: f32, h: f32) -> Result<()> {
        for p in [&self.base, &self.ink, &self.top] {
            p.resize(w, h)?;
        }
        self.aim = None;
        self.view = if self.fits {
            self.fit_view()
        } else {
            self.held(self.view)
        };
        Ok(())
    }
    fn picture(&self) -> (Bx, Arc<Image>) {
        (self.view.boxed(&self.doc.size()), self.doc.img.clone())
    }
    fn least(&self) -> (f32, f32) {
        (MIN_WIDTH, 260.0)
    }
    fn refresh(&mut self) {
        if !Arc::ptr_eq(&self.shown, &self.doc.img) {
            self.shown = self.doc.img.clone();
            match self.paint.photo(&self.shown) {
                Ok(b) => self.photo = b,
                e => ok(e.map(|_| ())),
            }
            self.fits = true;
            self.aim = None;
            self.view = self.fit_view();
            self.start_reading();
            self.dirt(ALL);
        }
        ok(self.light_subject());
        let d = self.take_dirt();
        let t = Instant::now();
        for (part, draw) in [
            (PHOTO, Editor::draw_photo as fn(&Editor) -> Result<()>),
            (INK, Editor::draw_ink),
            (TOP, Editor::draw_top),
            (BAR, Editor::draw_bar),
        ] {
            if d & part != 0 {
                ok(draw(self));
            }
        }
        let ms = t.elapsed().as_secs_f32() * 1000.0;
        if ms > 4.0 {
            crate::log(&format!("slow drawing: {ms:.1} ms"));
        }
    }
    fn look(&self) -> Look {
        let m = self.model();
        let one = self.sel.first().and_then(|i| self.doc.marks.get(*i));
        let kind = one.map(|m| m.kind);
        let open = self.pop.as_ref().map(|p| p.menu);
        let open = open.filter(|m| !matches!(m, Menu::Ask | Menu::Rows));
        Look {
            width: self.size.0 / self.k,
            theme: self.theme,
            crop: self.frame.is_some(),
            edited: self.doc.changed(),
            tools: self.tools,
            active: match (open, self.tool, kind) {
                (Some(m), _, _) => Some(m.home()),
                _ if self.frame.is_some() => Some(Btn::Crop),
                (_, Tool::Sketch, _) => Some(Btn::Sketch),
                (_, Tool::Marker, _) => Some(Btn::Marker),
                (_, _, Some(Kind::Text)) => Some(Btn::Text),
                (_, _, Some(k)) if !matches!(k, Kind::Sketch | Kind::Marker) => Some(Btn::Shapes),
                _ => None,
            },
            hover: self.hover,
            down: self.down.is_some(),
            ink: m.now(self.inks()),
            fill: m.style.fill,
            line: m.style.width,
            shape: match kind {
                Some(k) => pop::SHAPES.iter().find(|s| s.kind == k).map(|s| s.icon),
                None => None,
            },
            style: match kind {
                Some(Kind::Text) => Btn::Type,
                Some(
                    Kind::Rect
                    | Kind::Round
                    | Kind::Oval
                    | Kind::Bubble
                    | Kind::Star
                    | Kind::Polygon,
                ) => Btn::Fill,
                _ => Btn::Lines,
            },
            copied: self.took,
            full: self.full,
            film: None,
        }
    }
    /// The styles of the selected mark, or those for the next one. Sizes are in points.
    fn model(&self) -> Model {
        let (mut style, mut font) = (self.prefs.style.clone(), self.prefs.font.clone());
        let mut marker = self.prefs.marker;
        if let Some(m) = self.sel.first().and_then(|i| self.doc.marks.get(*i)) {
            style = m.style.clone();
            style.width /= self.unit;
            font = m.font.clone();
            font.size /= self.unit;
            if let (Kind::Marker, Some(c)) = (m.kind, m.style.fill) {
                marker = c;
            }
        }
        Model {
            style,
            font,
            signs: self.prefs.signs.clone(),
            sketch: self.sketch.clone(),
            pad: self.pad.clone(),
            choice: self.choice.clone(),
            recent: self.prefs.recent.clone(),
            marker,
            shape: self.prefs.shape,
            edited: self.doc.changed(),
            film: false,
            small: is_small(self.size.0 / self.k),
            design: self.theme.design,
        }
    }
    fn frame(&mut self) -> bool {
        self.frame_of_fonts();
        self.frame_of_view();
        self.frame_of_tick();
        let drags = !matches!(self.drag, Drag::None);
        drags || self.aim.is_some() || self.scrolled.is_some() || self.copied.is_some()
    }
    fn press(&mut self, b: Btn, alt: bool) {
        self.press_button(b, alt);
    }
    fn act(&mut self, a: Act) {
        self.do_act(a);
    }
    fn message(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        self.answer(h, msg, w, l)
    }
    fn takes(&self, q: P) -> bool {
        self.visible().has(q) || self.side_at(q).is_some() || self.handle_at(q).is_some()
    }
    fn landed(&mut self) {
        self.start_reading();
    }
    fn let_go(&mut self) {
        self.end_edit();
        self.sel.clear();
        self.dirt(TOP | BAR);
    }
    fn leave(&mut self) {
        self.end_edit();
        if self.menu() == Some(Menu::Ask) {
            return;
        }
        if self.closing.is_some() || !self.doc.changed() {
            return self.close(End::Save);
        }
        let file = self.shot.file.clone();
        self.ask(&file);
    }
    fn closed(&mut self, end: End) -> Closed {
        self.end_edit();
        self.prefs.save();
        let new = self.doc.changed() && end == End::Save;
        Closed {
            shot: self.shot.clone(),
            image: new.then(|| self.finished()),
            film: None,
            order: None,
            end,
        }
    }
    fn as_editor(&mut self) -> Option<&mut Editor> {
        Some(self)
    }
    fn owns(&self, h: HWND) -> bool {
        h == self.hwnd
            || self.pop.as_ref().is_some_and(|p| p.hwnd == h)
            || self.pipette.as_ref().is_some_and(|p| p.hwnd == h)
    }
    fn is_glass(&self, h: HWND, at: Pt) -> bool {
        h == self.hwnd
            || self.pipette.as_ref().is_some_and(|p| p.hwnd == h)
            || self
                .pop
                .as_ref()
                .is_some_and(|p| p.hwnd == h && p.covers(at))
    }
    fn dress_again(&mut self, k: f32) -> Result<()> {
        let sketch = self.sketch.clone();
        if let Some(m) = self.redress(k)? {
            self.sketch = sketch;
            self.open_pop(m);
        }
        Ok(())
    }
    fn open_pop(&mut self, menu: Menu) {
        let sketch = self.sketch.take().filter(|_| menu == Menu::Sketch);
        self.close_pop();
        self.sketch = sketch;
        self.show_pop(menu);
    }
    fn close_pop(&mut self) {
        self.pipette = None;
        if let Some(menu) = self.menu() {
            if let (Menu::Colors(b), true) = (menu, std::mem::take(&mut self.choice.used))
                && let Some(c) = self.color(b)
            {
                self.prefs.remember(c);
            }
            self.sketch = None;
            self.hide_pop();
        }
    }
}
