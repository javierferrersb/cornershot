//! The capture session: the crosshair, the camera and the toolbar.

use super::*;
use crate::markup::TIP_MS;
use crate::pointer::{Pointer, Pointers};
use crate::record::Warm;

pub(super) enum Drag {
    None,
    /// The button is down for a click.
    Press,
    New(Selection),
    Adjust(Grip, Rect, Pt),
    Bar(Rect, Pt),
}

pub(super) struct Session {
    pub(super) tool: Tool,
    pub(super) bar: bool,
    /// Record a video (toolbar only).
    pub(super) film: bool,
    pub(super) clip: bool,
    pub(super) screen: Screen,
    pub(super) drag: Drag,
    /// The adjustable area (toolbar only).
    pub(super) area: Rect,
    pub(super) at: Pt,
    pub(super) space: bool,
    pub(super) alt: bool,
    pub(super) over: Option<HWND>,
    pub(super) hover: Option<Item>,
    pub(super) count: Option<(u32, What)>,
    /// The worker keeps the windows of the start.
    held: bool,
    /// The pointer before it became a crosshair.
    start: Option<Pointer>,
    clock: Clock,
    /// A part of the recorder that is ready before the start.
    pub(super) warm: Option<Warm>,
}

impl App {
    pub(super) fn begin(&mut self, tool: Tool, bar: bool, clip: bool) {
        let t = Instant::now();
        let start = match &mut self.session {
            Some(s) => s.start.take(),
            None => Pointer::now(),
        };
        self.stop();
        if bar {
            // A window from the toolbar shows what it was at the shortcut, not at the click.
            let _ = self.jobs.send(Order::Hold);
        }
        let _ = unsafe { ShowWindow(self.main, SW_HIDE) };
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let at = pt(p.x, p.y);
        let screen = capture::screen_at(at);
        if self.cur.scale != screen.scale {
            self.cur = Cursors::new(&self.gfx, screen.scale);
        }
        let all = capture::desktop_bounds();
        let s = screen.rect;
        let middle = Rect::new(
            s.l + s.w() / 4,
            s.t + s.h() / 4,
            s.r - s.w() / 4,
            s.b - s.h() / 4,
        );
        let last = self
            .set
            .last_area
            .filter(|r| self.set.remember && r.clip(&all) == *r && r.w() > 8 && r.h() > 8);
        self.session = Some(Session {
            tool,
            bar,
            film: bar && self.set.film,
            warm: None,
            clip,
            screen,
            drag: Drag::None,
            area: last.unwrap_or(middle),
            at,
            space: false,
            alt: hook::down(VK_MENU),
            over: None,
            hover: None,
            count: None,
            held: bar,
            start,
            clock: Clock::start(self.main, MSG_FRAME),
        });
        ok(self.ui.show(&self.gfx, &screen, bar));
        hook::grab(hook::ALL);
        self.warm_up();
        self.refresh();
        self.paint_bar();
        unsafe { SetCursor(Some(self.pointer())) };
        // A move to the same place makes Windows ask for the cursor now.
        let _ = unsafe { SetCursorPos(p.x, p.y) };
        log(&format!(
            "overlay after {:.1} ms",
            t.elapsed().as_secs_f32() * 1000.0
        ));
    }

    /// Gets the recorder ready while a video button is on.
    fn warm_up(&mut self) {
        if let Some(s) = &mut self.session {
            match s.film {
                true if s.warm.is_none() => s.warm = Some(Warm::up()),
                true => {}
                false => s.warm = None,
            }
        }
    }

    pub(super) fn stop(&mut self) {
        self.hide_tip();
        if let Some(s) = self.session.take() {
            hook::grab(hook::OFF);
            let _ = unsafe { KillTimer(Some(self.main), T_COUNT) };
            // A picture with the pointer must show the arrow, not the crosshair.
            unsafe { SetCursor(Some(cursor::system(IDC_ARROW))) };
            let _ = unsafe { ReleaseCapture() };
            self.ui.hide();
            if s.held {
                let _ = self.jobs.send(Order::Forget);
            }
            if s.bar && s.area != self.set.last_area.unwrap_or_default() {
                self.set.last_area = Some(s.area);
                self.set.save();
            }
        }
    }

    /// Gives the keyboard hook the mode for the present state, after a menu used it.
    pub(super) fn keys(&self) {
        hook::grab(match &self.session {
            None => hook::OFF,
            Some(s) if s.count.is_some() => hook::ESC_ONLY,
            _ => hook::ALL,
        });
    }

    /// The pointer for the present state.
    pub(super) fn pointer(&self) -> HCURSOR {
        self.cur.get(self.look())
    }

    fn look(&self) -> Shown {
        let Some(s) = &self.session else {
            return (Look::Arrow, None);
        };
        if s.count.is_some() || matches!(s.drag, Drag::Bar(..)) || self.on_bar(s.at) {
            return (Look::Arrow, None);
        }
        let place = [s.at.x - s.screen.rect.l, s.at.y - s.screen.rect.t];
        let size = |r: &Rect| Some([r.w(), r.h()]);
        match (s.tool, &s.drag) {
            (Tool::Screen | Tool::Window, _) => (Look::Camera, None),
            (Tool::Area, Drag::Adjust(g, ..)) => (Look::Grip(*g), size(&s.area)),
            (Tool::Area, Drag::New(_)) if s.bar => (Look::Cross, size(&s.area)),
            (Tool::Area, Drag::New(d)) => (Look::Cross, size(&d.rect())),
            (Tool::Area, _) if s.bar => {
                let g = Grip::at(&s.area, s.at, self.slop());
                (g.map_or(Look::Cross, Look::Grip), None)
            }
            (Tool::Area, _) => (Look::Cross, Some(place)),
        }
    }

    /// Shows new numbers beside the pointer, one time for each frame of the display.
    pub(super) fn show_pointer(&self) {
        if let Some(s) = &self.session {
            s.clock.seen();
            if s.count.is_none() {
                unsafe { SetCursor(Some(self.pointer())) };
            }
        }
    }

    pub(super) fn slop(&self) -> i32 {
        (8.0 * self.session.as_ref().map_or(1.0, |s| s.screen.scale)) as i32
    }
    pub(super) fn on_bar(&self, p: Pt) -> bool {
        self.ui.bar.as_ref().is_some_and(|b| b.at.has(p))
    }

    /// Makes the screen show the current state. Called after each change.
    pub(super) fn refresh(&mut self) {
        let over = match &self.session {
            Some(s) if s.tool == Tool::Window && s.count.is_none() && !self.on_bar(s.at) => {
                capture::window_at(s.at)
            }
            _ => None,
        };
        let Some(s) = &mut self.session else { return };
        if s.count.is_some() {
            return;
        }
        if over != s.over {
            s.over = over;
            ok(self.ui.highlight(&self.gfx, over));
        }
        let drawn = match &s.drag {
            Drag::New(d) => Some(d.rect()),
            _ => None,
        };
        let r = if s.tool != Tool::Area {
            self.ui.area(None, false)
        } else if s.bar {
            self.ui.area(Some(s.area), true)
        } else {
            self.ui.area(drawn, false)
        };
        ok(r);
    }

    pub(super) fn paint_bar(&self) {
        if let (Some(b), Some(s)) = (&self.ui.bar, &self.session) {
            let count = s.count.map(|c| c.0);
            ok(b.paint(s.tool, s.film, s.hover, count, self.set.timer));
        }
    }

    /// After a change of the look of Windows.
    pub(super) fn fresh_bar(&mut self) {
        let Some(b) = self.ui.bar.as_ref().filter(|b| b.theme != theme::now()) else {
            return;
        };
        let at = pt(b.at.l, b.at.t);
        let Some(s) = &self.session else { return };
        ok(self.ui.resize_bar(&self.gfx, &s.screen, at));
        ok(self.ui.place_bar());
        self.paint_bar();
    }

    pub(super) fn set_tool(&mut self, t: Tool) {
        if let Some(s) = &mut self.session {
            s.tool = t;
            s.drag = Drag::None;
        }
        self.refresh();
        self.paint_bar();
        unsafe { SetCursor(Some(self.pointer())) };
    }

    pub(super) fn mods(&self) -> Mods {
        let s = self.session.as_ref();
        Mods {
            space: s.is_some_and(|s| s.space),
            shift: hook::down(VK_SHIFT),
            alt: s.is_some_and(|s| s.alt),
        }
    }

    pub(super) fn key(&mut self, vk: usize, press: bool) {
        let Some(s) = &mut self.session else { return };
        let vk = VIRTUAL_KEY(vk as u16);
        let dragging = matches!(s.drag, Drag::New(_));
        match vk {
            VK_ESCAPE if press => return self.stop(),
            VK_RETURN if press && s.bar => return self.capture_button(),
            VK_SPACE => {
                s.space = press && dragging;
                if press && !dragging && !s.bar {
                    let t = if s.tool == Tool::Area {
                        Tool::Window
                    } else {
                        Tool::Area
                    };
                    return self.set_tool(t);
                }
            }
            VK_MENU | VK_LMENU | VK_RMENU => s.alt = press,
            _ => {}
        }
        // Shift and Alt change the selection also while the mouse is still.
        self.drag_to(None);
    }

    pub(super) fn drag_to(&mut self, p: Option<Pt>) {
        let m = self.mods();
        let Some(s) = &mut self.session else { return };
        let p = p.unwrap_or(s.at);
        s.at = p;
        let all = capture::desktop_bounds();
        if !s.screen.rect.has(p) {
            // The pointer is on another display, which can have another scale.
            s.screen = capture::screen_at(p);
            ok(self.ui.rescale(&self.gfx, s.screen.scale));
            if self.cur.scale != s.screen.scale {
                self.cur = Cursors::new(&self.gfx, s.screen.scale);
            }
        }
        match &mut s.drag {
            Drag::New(d) => {
                d.update(p, m);
                if s.bar {
                    s.area = d.rect().clip(&all);
                }
            }
            Drag::Adjust(g, start, from) => {
                let r = g.drag(start, p.x - from.x, p.y - from.y, &all);
                if r.w() >= 4 && r.h() >= 4 {
                    s.area = r;
                }
            }
            Drag::Bar(start, from) => {
                if let Some(b) = &mut self.ui.bar {
                    b.at = start.shift(p.x - from.x, p.y - from.y).keep_in(&all);
                    if b.scale != s.screen.scale {
                        let f = s.screen.scale / b.scale;
                        let far = |a: i32, b: i32| ((b - a) as f32 * f) as i32;
                        let hold = pt(far(b.at.l, p.x), far(b.at.t, p.y));
                        ok(self.ui.resize_bar(
                            &self.gfx,
                            &s.screen,
                            pt(p.x - hold.x, p.y - hold.y),
                        ));
                        if let Some(b) = &self.ui.bar {
                            (*start, *from) = (b.at, p);
                            ok(b.paint(s.tool, s.film, s.hover, None, self.set.timer));
                        }
                    }
                }
                return ok(self.ui.place_bar());
            }
            _ => {}
        }
        self.refresh();
    }

    pub(super) fn mouse_move(&mut self, p: Pt) {
        let hover = self.ui.bar.as_ref().and_then(|b| b.hit(p));
        if let Some(s) = &mut self.session
            && s.hover != hover
            && s.count.is_none()
        {
            s.hover = hover;
            // After the first name, the next ones come at once.
            let wait = if self.tip.is_some() { 60 } else { TIP_MS };
            self.hide_tip();
            if hover.is_some() {
                unsafe { SetTimer(Some(self.main), T_TIP, wait, None) };
            }
            self.paint_bar();
        }
        self.drag_to(Some(p));
    }

    fn hide_tip(&mut self) {
        self.tip = None;
        let _ = unsafe { KillTimer(Some(self.main), T_TIP) };
    }
    /// The pointer rests on a button: its name appears above it.
    pub(super) fn show_tip(&mut self) {
        self.hide_tip();
        let (Some(s), Some(b)) = (&self.session, &self.ui.bar) else {
            return;
        };
        let Some((item, name)) = s.hover.map(|i| (i, i.name(s.film))) else {
            return;
        };
        let place = markup::Place {
            at: b.name_place(item),
            k: b.scale,
            work: s.screen.work,
            theme: b.theme,
        };
        let made = ghost_window().and_then(|h| {
            markup::Tip::open(&self.gfx, h, name, &place).inspect_err(|_| {
                let _ = unsafe { DestroyWindow(h) };
            })
        });
        self.tip = made.ok();
    }

    pub(super) fn mouse_down(&mut self, p: Pt) {
        self.hide_tip();
        let (on_bar, slop) = (self.on_bar(p), self.slop());
        let item = self.ui.bar.as_ref().and_then(|b| b.hit(p));
        let bar_at = self.ui.bar.as_ref().map(|b| b.at);
        unsafe { SetCapture(self.ui.hwnd) };
        let Some(s) = &mut self.session else { return };
        s.at = p;
        s.drag = match (on_bar, item, bar_at, s.tool) {
            (true, None, Some(at), _) => Drag::Bar(at, p),
            (true, ..) => Drag::Press,
            (_, _, _, Tool::Area) => match Grip::at(&s.area, p, slop).filter(|_| s.bar) {
                Some(g) => Drag::Adjust(g, s.area, p),
                None => Drag::New(Selection::new(p)),
            },
            _ => Drag::Press,
        };
        if s.bar && matches!(s.drag, Drag::New(_)) {
            return; // The old area stays until the pointer moves.
        }
        self.refresh();
    }

    pub(super) fn mouse_up(&mut self, p: Pt) {
        let m = self.mods();
        let _ = unsafe { ReleaseCapture() };
        let item = self.ui.bar.as_ref().and_then(|b| b.hit(p));
        let on_bar = self.on_bar(p);
        let all = capture::desktop_bounds();
        let Some(s) = &mut self.session else { return };
        s.at = p;
        match std::mem::replace(&mut s.drag, Drag::None) {
            Drag::Press if on_bar => match item {
                Some(Item::Close) => self.stop(),
                Some(Item::Tool(t, film)) => {
                    s.film = film;
                    if self.set.film != film {
                        self.set.film = film;
                        self.set.save();
                    }
                    self.warm_up();
                    self.set_tool(t)
                }
                Some(i @ (Item::Options | Item::Timer)) => {
                    let which = WPARAM((i == Item::Timer) as usize);
                    let _ = unsafe { PostMessageW(Some(self.main), MSG_OPTIONS, which, LPARAM(0)) };
                }
                Some(Item::Capture) => self.capture_button(),
                None => {}
            },
            Drag::Press => match s.tool {
                Tool::Screen => {
                    let r = capture::screen_at(p).rect;
                    self.fire(What::Screen(r));
                }
                Tool::Window => match capture::window_at(p) {
                    // Alt leaves out the shadow.
                    Some(h) => self.fire(What::Window(h.0 as isize, !m.alt)),
                    None => self.stop(),
                },
                Tool::Area => {}
            },
            Drag::New(mut d) => {
                d.update(p, m);
                let r = d.rect().clip(&all);
                if s.bar {
                    if r.w() >= 8 && r.h() >= 8 {
                        s.area = r;
                    }
                    self.refresh();
                } else if r.w() < 2 || r.h() < 2 {
                    self.stop(); // A click without a drag cancels.
                } else {
                    self.fire(What::Area(r));
                }
            }
            Drag::Bar(..) => {
                if let Some(b) = &mut self.ui.bar {
                    b.at = b.at.keep_in(&s.screen.rect);
                }
                ok(self.ui.place_bar());
            }
            _ => self.refresh(),
        }
    }

    pub(super) fn capture_button(&mut self) {
        let Some(s) = &self.session else { return };
        match s.tool {
            Tool::Area => self.fire(What::Area(s.area)),
            // One video shows one display: that of the toolbar.
            Tool::Screen if s.film => {
                let at = self.ui.bar.as_ref().map_or(s.at, |b| b.at.mid());
                self.fire(What::Screen(capture::screen_at(at).rect));
            }
            Tool::Screen => self.fire(What::Screens),
            // The front window; a click on another window is the usual way.
            Tool::Window => {
                let h = unsafe { GetForegroundWindow() };
                if !h.is_invalid() {
                    self.fire(What::Window(h.0 as isize, !s.alt));
                }
            }
        }
    }

    /// Captures now, or starts the countdown.
    pub(super) fn fire(&mut self, what: What) {
        self.hide_tip();
        let wait = self.set.timer;
        if let Some(s) = &mut self.session
            && s.bar
            && wait > 0
            && s.count.is_none()
        {
            s.count = Some((wait, what));
            s.over = None;
            hook::grab(hook::ESC_ONLY);
            ok(self.ui.area(None, false));
            ok(self.ui.highlight(&self.gfx, None));
            self.ui.pass_clicks(true);
            self.paint_bar();
            unsafe { SetTimer(Some(self.main), T_COUNT, 1000, None) };
            return;
        }
        let clip = self.session.as_ref().is_some_and(|s| s.clip) || hook::down(VK_CONTROL);
        if self.session.as_ref().is_some_and(|s| s.film) {
            let warm = self.session.as_mut().and_then(|s| s.warm.take());
            self.stop();
            return self.record(what, clip, warm);
        }
        // After a countdown the pointer is where the person put it.
        // The job takes the held windows. After a countdown, the picture shows that moment.
        let still = self.session.as_mut().is_some_and(|s| {
            let held = std::mem::take(&mut s.held);
            held && s.count.is_none()
        });
        let pointer = match &mut self.session {
            Some(s) if s.count.is_none() => Pointers {
                first: s.start.take(),
                last: Pointer::arrow(),
            },
            _ => Pointers::now(),
        };
        self.stop();
        self.shoot(what, clip, pointer, still);
    }

    pub(super) fn shoot(&mut self, what: What, clip: bool, pointer: Pointers, still: bool) {
        if visible() {
            // The interface is visible to captures in this mode, so wait until it is gone.
            for _ in 0..2 {
                let _ = unsafe { DwmFlush() };
            }
        }
        if self.set.sound {
            share::shutter();
        }
        let _ = self.jobs.send(Order::Shoot(Job {
            what,
            clip: clip || self.set.to_clipboard,
            pointer: self.set.pointer.then_some(pointer),
            hdr: self.set.hdr,
            still,
        }));
    }

    pub(super) fn tick(&mut self) {
        let Some(s) = &mut self.session else { return };
        let Some((n, what)) = s.count else { return };
        if n > 1 {
            s.count = Some((n - 1, what));
            self.paint_bar();
        } else {
            self.fire(what);
        }
    }
}
