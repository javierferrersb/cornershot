//! What you see during a capture. DWM composes the shapes, so a drag only moves them.

use crate::capture::{self, Screen};
use crate::geom::{Pt, Rect};
use crate::gfx::*;
use crate::markup::{Bx, Tip, icons, p, parts::*};
use crate::theme::{self, Colors, Design, part};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Screen,
    Window,
    Area,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Close,
    /// What to capture, and if it is a recording.
    Tool(Tool, bool),
    Timer,
    Options,
    Capture,
}

impl Item {
    /// The name that appears above the button. `film` = the toolbar records videos.
    pub fn name(self, film: bool) -> &'static str {
        match self {
            Item::Tool(Tool::Area, false) => "Capture Area",
            Item::Tool(Tool::Window, false) => "Capture Window",
            Item::Tool(Tool::Screen, false) => "Capture Entire Screen",
            Item::Tool(Tool::Area, true) => "Record Area",
            Item::Tool(Tool::Window, true) => "Record Window",
            Item::Tool(Tool::Screen, true) => "Record Entire Screen",
            Item::Timer => "Timer",
            Item::Options => "Options",
            Item::Close => "Close  Esc",
            Item::Capture if film => "Record  Enter",
            Item::Capture => "Capture  Enter",
        }
    }
}

// Toolbar measures, in points.
const BAR_H: f32 = 52.0;
/// The space above and below the buttons.
const PAD: f32 = 8.0;

/// The buttons with their left edges and widths, the lines between the groups, and the
/// width of all.
struct Plan {
    items: &'static [(Item, f32, f32)],
    rules: [f32; 2],
    wide: f32,
}

fn plan(d: Design) -> &'static Plan {
    match d {
        Design::Redmond => &REDMOND,
        Design::Cupertino => &CUPERTINO,
    }
}

const REDMOND: Plan = Plan {
    items: &[
        (Item::Tool(Tool::Area, false), 8.0, 44.0),
        (Item::Tool(Tool::Window, false), 54.0, 44.0),
        (Item::Tool(Tool::Screen, false), 100.0, 44.0),
        (Item::Tool(Tool::Area, true), 157.0, 44.0),
        (Item::Tool(Tool::Window, true), 203.0, 44.0),
        (Item::Tool(Tool::Screen, true), 249.0, 44.0),
        (Item::Timer, 306.0, 56.0),
        (Item::Options, 364.0, 44.0),
        (Item::Capture, 416.0, 82.0),
        (Item::Close, 504.0, 36.0),
    ],
    rules: [150.0, 299.0],
    wide: 548.0,
};
/// The button to close is at the left. The timer is in the menu "Options".
const CUPERTINO: Plan = Plan {
    items: &[
        (Item::Close, 10.0, 28.0),
        (Item::Tool(Tool::Screen, false), 50.0, 44.0),
        (Item::Tool(Tool::Window, false), 96.0, 44.0),
        (Item::Tool(Tool::Area, false), 142.0, 44.0),
        (Item::Tool(Tool::Screen, true), 200.0, 44.0),
        (Item::Tool(Tool::Window, true), 246.0, 44.0),
        (Item::Tool(Tool::Area, true), 292.0, 44.0),
        (Item::Options, 350.0, 84.0),
        (Item::Capture, 438.0, 82.0),
    ],
    rules: [193.0, 343.0],
    wide: 530.0,
};

pub struct Bar {
    root: ContainerVisual,
    pic: Picture,
    pub at: Rect,
    pub scale: f32,
    pub theme: Colors,
}

impl Bar {
    fn new(g: &Gfx, s: &Screen, theme: Colors) -> Result<Bar> {
        let k = s.scale;
        let (w, h) = ((plan(theme.design).wide * k).round(), (BAR_H * k).round());
        let root = g.comp.CreateContainerVisual()?;
        root.SetSize(v2(w, h))?;
        let shade = g.solid(argb(0, 0, 0, 0))?;
        shade.SetSize(v2(w, h))?;
        let drop = g.comp.CreateDropShadow()?;
        drop.SetBlurRadius(28.0 * k)?;
        drop.SetOffset(v3(0.0, 8.0 * k))?;
        drop.SetOpacity(0.35)?;
        shade.SetShadow(&drop)?;
        root.Children()?.InsertAtBottom(&shade)?;
        // The blurred desktop behind the bar; the tint above it also works alone.
        let glass = g.comp.CreateSpriteVisual()?;
        glass.SetSize(v2(w, h))?;
        glass.SetBrush(&g.comp.CreateHostBackdropBrush()?)?;
        glass.SetClip(&g.round_clip(w, h, theme.design.bar() * k)?)?;
        root.Children()?.InsertAtTop(&glass)?;
        let pic = g.picture(w, h)?;
        root.Children()?.InsertAtTop(&pic.sprite)?;
        let x = s.rect.l + (s.rect.w() - w as i32) / 2;
        let y = s.work.b - h as i32 - (72.0 * k) as i32;
        Ok(Bar {
            root,
            pic,
            at: Rect::new(x, y, x + w as i32, y + h as i32),
            scale: k,
            theme,
        })
    }

    pub fn hit(&self, p: Pt) -> Option<Item> {
        let (x, y) = (
            (p.x - self.at.l) as f32 / self.scale,
            (p.y - self.at.t) as f32 / self.scale,
        );
        plan(self.theme.design)
            .items
            .iter()
            .find(|(_, l, w)| x >= *l && x < l + w && (PAD - 2.0..BAR_H - PAD + 2.0).contains(&y))
            .map(|i| i.0)
    }

    /// Screen position for the menu of an item.
    pub fn anchor(&self, item: Item) -> Pt {
        let items = &plan(self.theme.design).items;
        let x = items.iter().find(|i| i.0 == item).map_or(0.0, |i| i.1);
        Pt {
            x: self.at.l + (x * self.scale) as i32,
            y: self.at.t - (4.0 * self.scale) as i32,
        }
    }

    /// The place for the name of an item.
    pub fn name_place(&self, item: Item) -> Pt {
        let items = &plan(self.theme.design).items;
        let x = items.iter().find(|i| i.0 == item);
        let x = x.map_or(0.0, |i| i.1 + i.2 / 2.0);
        let up = (6.0 + Tip::HEIGHT) * self.scale;
        Pt {
            x: self.at.l + (x * self.scale) as i32,
            y: self.at.t - up as i32,
        }
    }

    /// `timer` = the seconds before a capture, `count` = those that are left now.
    pub fn paint(
        &self,
        tool: Tool,
        film: bool,
        hover: Option<Item>,
        count: Option<u32>,
        timer: u32,
    ) -> Result<()> {
        let (k, c) = (self.scale, &self.theme);
        let (all, cupertino) = (plan(c.design), c.cupertino());
        self.pic.draw(|pen| {
            let (w, h) = (all.wide * k, BAR_H * k);
            let r = c.design.bar() * k;
            pen.fill(0.0, 0.0, w, h, r, c.bar())?;
            let edge = match (cupertino, c.dark) {
                (false, _) => c.edge.line,
                (_, true) => [1.0, 1.0, 1.0, 0.18],
                _ => [0.0, 0.0, 0.0, 0.14],
            };
            pen.frame(0.5, 0.5, w - 1.0, h - 1.0, r - 0.5, 1.0, edge)?;
            if let Some(n) = count {
                let size = if cupertino { 26.0 } else { 20.0 };
                pen.text(&n.to_string(), 0.0, 0.0, w, h, size * k, true, c.ink)?;
                let (x, w) = (w - 104.0 * k, 96.0 * k);
                return pen.text("Esc to cancel", x, 0.0, w, h, 12.0 * k, true, c.dim);
            }
            for x in all.rules {
                let x = (x * k).round() + 0.5;
                pen.line((x, 14.0 * k), (x, h - 14.0 * k), 1.0, c.line)?;
            }
            // Icons are softer than words.
            let ink = part(c.ink, 0.8);
            for &(item, x, w) in all.items {
                let hot = hover == Some(item);
                let b = Bx::new(x, PAD, x + w, BAR_H - PAD);
                if cupertino {
                    let on = item == Item::Tool(tool, film);
                    cupertino_item(pen, item, &b, k, c, (hot, on, film))?;
                    continue;
                }
                if item == Item::Capture {
                    let name = if film { "Record" } else { "Capture" };
                    main_button(pen, &b, k, c, name, "", hot, false)?;
                    continue;
                }
                let on = item == Item::Tool(tool, film);
                plate(pen, &b, k, c, hot, false, on)?;
                let sign = match item {
                    Item::Tool(tool, true) => {
                        let sign = match tool {
                            Tool::Area => icons::FILM_AREA,
                            Tool::Window => icons::FILM_WINDOW,
                            Tool::Screen => icons::FILM_SCREEN,
                        };
                        icon_in(pen, sign, &b, k, ink)?;
                        let m = b.mid();
                        pen.disc((m.x + 5.6) * k, (m.y + 5.4) * k, 3.1 * k, ink)?;
                        continue;
                    }
                    Item::Tool(Tool::Area, _) => icons::AREA,
                    Item::Tool(Tool::Window, _) => icons::WINDOW,
                    Item::Tool(Tool::Screen, _) => icons::SCREEN,
                    Item::Timer => {
                        let left = Bx::new(b.l, b.t, b.r - 13.0, b.b);
                        icon_in(pen, icons::TIMER, &left, k, ink)?;
                        if timer == 0 {
                            let at = p(b.r - 11.0, b.mid().y);
                            chevron(pen, at, k, c.dim)?;
                        } else {
                            let (x, y, h) = ((b.r - 19.0) * k, b.t * k, b.h() * k);
                            pen.text(&timer.to_string(), x, y, 14.0 * k, h, 11.0 * k, true, ink)?;
                        }
                        continue;
                    }
                    Item::Options => icons::MORE,
                    _ => {
                        let (m, r) = (b.mid(), 4.6);
                        for d in [r, -r] {
                            let (a, z) = ((m.x - r) * k, (m.x + r) * k);
                            pen.line((a, (m.y - d) * k), (z, (m.y + d) * k), 1.3 * k, ink)?;
                        }
                        continue;
                    }
                };
                icon_in(pen, sign, &b, k, ink)?;
            }
            Ok(())
        })
    }
}

/// A button in the design "Cupertino". `state`: below the pointer, chosen, for a video.
fn cupertino_item(
    pen: &Pen,
    item: Item,
    b: &Bx,
    k: f32,
    c: &Colors,
    state: (bool, bool, bool),
) -> Result<()> {
    let (hot, on, film) = state;
    let (x, w, h) = (b.l * k, b.w() * k, BAR_H * k);
    if item != Item::Close && (hot || on) {
        pen.fill(x, 8.0 * k, w, h - 16.0 * k, 8.0 * k, c.chosen)?;
    }
    let (cx, cy, l) = (x + w / 2.0, h / 2.0, 1.5 * k);
    let word = |s: &str, w: f32| pen.text(s, x, 0.0, w, h, 13.0 * k, true, c.ink);
    match item {
        Item::Close => {
            let (back, cross) = if hot {
                ([c.ink[0], c.ink[1], c.ink[2], 0.55], c.bar())
            } else {
                (c.chosen, c.ink)
            };
            pen.disc(cx, cy, 8.5 * k, back)?;
            let r = 3.0 * k;
            pen.line((cx - r, cy - r), (cx + r, cy + r), l, cross)?;
            pen.line((cx - r, cy + r), (cx + r, cy - r), l, cross)
        }
        Item::Tool(tool, false) => cupertino_sign(pen, tool, (cx, cy), k, c.ink),
        Item::Tool(tool, true) => {
            // The dot is at the lower right corner, with a clear space around it.
            let (dx, dy, r) = (cx + 9.5 * k, cy + 6.5 * k, 3.6 * k);
            let gap = r + 1.8 * k;
            let all = rf(cx - 14.0 * k, cy - 12.0 * k, 28.0 * k, 24.0 * k);
            let (left, above) = (dx - gap - all.left, dy - gap - all.top);
            let sign = || cupertino_sign(pen, tool, (cx, cy), k, c.ink);
            pen.inside(&rf(all.left, all.top, left, 24.0 * k), sign)?;
            let rest = rf(all.left + left, all.top, 28.0 * k - left, above);
            pen.inside(&rest, sign)?;
            pen.disc(dx, dy, r, c.ink)
        }
        Item::Options => {
            word("Options", w - 14.0 * k)?;
            let (cx, r) = (x + w - 13.0 * k, 3.0 * k);
            pen.line((cx - r, cy - r / 2.0), (cx, cy + r / 2.0), l, c.ink)?;
            pen.line((cx, cy + r / 2.0), (cx + r, cy - r / 2.0), l, c.ink)
        }
        _ => word(if film { "Record" } else { "Capture" }, w),
    }
}

/// A screen, a window or an area of dashes.
fn cupertino_sign(pen: &Pen, t: Tool, (cx, cy): (f32, f32), k: f32, ink: Rgba) -> Result<()> {
    let (w, h, line) = (22.0 * k, 16.0 * k, 1.5 * k);
    let (l, t0) = (cx - w / 2.0, cy - h / 2.0);
    match t {
        Tool::Screen => {
            pen.frame(l, t0, w, h, 2.5 * k, line, ink)?;
            let y = t0 + h - 3.5 * k;
            pen.line((l + 3.0 * k, y), (l + w - 3.0 * k, y), line, ink)
        }
        Tool::Window => {
            pen.frame(l, t0, w, h, 2.5 * k, line, ink)?;
            let y = t0 + 4.5 * k;
            pen.line((l, y), (l + w, y), line, ink)
        }
        Tool::Area => {
            for i in 0..4 {
                let a = 6.26 * k * i as f32;
                let e = (a + 3.2 * k).min(w);
                for y in [t0, t0 + h] {
                    pen.line((l + a, y), (l + e, y), line, ink)?;
                }
            }
            for i in 0..3 {
                let a = 6.4 * k * i as f32;
                let e = (a + 3.2 * k).min(h);
                for x in [l, l + w] {
                    pen.line((x, t0 + a), (x, t0 + e), line, ink)?;
                }
            }
            Ok(())
        }
    }
}

pub struct Overlay {
    pub hwnd: HWND,
    pub origin: Pt,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    dim: Vec<SpriteVisual>,
    fill: SpriteVisual,
    edge: Vec<SpriteVisual>,
    grips: Vec<Picture>,
    scale: f32,
    pub bar: Option<Bar>,
    /// The blue sheet over the window that a click would capture.
    tint: HWND,
    _tint_target: DesktopWindowTarget,
    tint_fill: SpriteVisual,
}

impl Overlay {
    pub fn new(g: &Gfx, hwnd: HWND, tint: HWND) -> Result<Overlay> {
        let (target, root) = g.attach(hwnd)?;
        let (tint_target, tint_root) = g.attach(tint)?;
        let tint_fill = g.solid(argb(92, 60, 130, 230))?;
        tint_root.Children()?.InsertAtTop(&tint_fill)?;
        let kids = root.Children()?;
        let many =
            |n: usize, c| -> Result<Vec<SpriteVisual>> { (0..n).map(|_| g.solid(c)).collect() };
        let dim = many(4, argb(96, 0, 0, 0))?;
        let fill = g.solid(argb(58, 128, 128, 128))?;
        let edge = many(4, argb(190, 255, 255, 255))?;
        for v in dim.iter().chain([&fill]).chain(edge.iter()) {
            v.SetIsVisible(false)?;
            kids.InsertAtTop(v)?;
        }
        Ok(Overlay {
            hwnd,
            origin: Pt::default(),
            _target: target,
            root,
            dim,
            fill,
            edge,
            grips: Vec::new(),
            scale: 1.0,
            bar: None,
            tint,
            _tint_target: tint_target,
            tint_fill,
        })
    }

    pub fn show(&mut self, g: &Gfx, screen: &Screen, bar: bool) -> Result<()> {
        let all = capture::desktop_bounds();
        self.origin = Pt { x: all.l, y: all.t };
        self.rescale(g, screen.scale)?;
        self.area(None, false)?;
        self.drop_bar()?;
        if bar {
            let b = Bar::new(g, screen, theme::now())?;
            self.root.Children()?.InsertAtTop(&b.root)?;
            self.bar = Some(b);
            self.place_bar()?;
        }
        self.pass_clicks(false);
        unsafe {
            SetWindowPos(
                self.hwnd,
                Some(HWND_TOPMOST),
                all.l,
                all.t,
                all.w(),
                all.h(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }

    /// Makes the handles again for another display scale.
    pub fn rescale(&mut self, g: &Gfx, k: f32) -> Result<()> {
        if self.scale == k && !self.grips.is_empty() {
            return Ok(());
        }
        for old in self.grips.drain(..) {
            self.root.Children()?.Remove(&old.sprite)?;
        }
        for _ in 0..8 {
            let p = g.picture(14.0 * k, 14.0 * k)?;
            p.draw(|d| {
                d.disc(7.0 * k, 7.5 * k, 6.0 * k, [0.0, 0.0, 0.0, 0.28])?;
                d.disc(7.0 * k, 7.0 * k, 5.2 * k, [1.0, 1.0, 1.0, 1.0])
            })?;
            p.sprite.SetIsVisible(false)?;
            self.root.Children()?.InsertAtTop(&p.sprite)?;
            self.grips.push(p);
        }
        self.scale = k;
        Ok(())
    }

    /// Makes the toolbar again for the scale of another display, with its corner at `at`.
    pub fn resize_bar(&mut self, g: &Gfx, s: &Screen, at: Pt) -> Result<()> {
        if self.bar.is_none() {
            return Ok(());
        }
        let mut b = Bar::new(g, s, theme::now())?;
        b.at = b.at.shift(at.x - b.at.l, at.y - b.at.t);
        self.drop_bar()?;
        self.root.Children()?.InsertAtTop(&b.root)?;
        self.bar = Some(b);
        Ok(())
    }

    fn drop_bar(&mut self) -> Result<()> {
        if let Some(b) = self.bar.take() {
            self.root.Children()?.Remove(&b.root)?;
        }
        Ok(())
    }

    pub fn place_bar(&self) -> Result<()> {
        if let Some(b) = &self.bar {
            b.root.SetOffset(v3(
                (b.at.l - self.origin.x) as f32,
                (b.at.t - self.origin.y) as f32,
            ))?;
        }
        Ok(())
    }

    pub fn hide(&mut self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            let _ = ShowWindow(self.tint, SW_HIDE);
        }
        let _ = self.drop_bar();
        let _ = self.area(None, false);
    }

    /// During the countdown the other apps must get the clicks.
    pub fn pass_clicks(&self, on: bool) {
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) as u32;
            let bits = WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
            let new = if on { ex | bits } else { ex & !bits };
            if new != ex {
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new as isize);
                if on {
                    let _ = SetLayeredWindowAttributes(self.hwnd, COLORREF(0), 255, LWA_ALPHA);
                }
            }
        }
    }

    /// Draws the selection. `adjust` adds the dark surround and the eight handles.
    pub fn area(&self, r: Option<Rect>, adjust: bool) -> Result<()> {
        let on = r.is_some_and(|r| !r.empty());
        self.fill.SetIsVisible(on && !adjust)?;
        self.edge.iter().try_for_each(|v| v.SetIsVisible(on))?;
        self.dim
            .iter()
            .try_for_each(|v| v.SetIsVisible(on && adjust))?;
        self.grips
            .iter()
            .try_for_each(|v| v.sprite.SetIsVisible(on && adjust))?;
        let Some(r) = r.filter(|_| on) else {
            return Ok(());
        };
        let r = r.shift(-self.origin.x, -self.origin.y);
        let put = |v: &SpriteVisual, l: i32, t: i32, rr: i32, b: i32| -> Result<()> {
            v.SetOffset(v3(l as f32, t as f32))?;
            v.SetSize(v2((rr - l).max(0) as f32, (b - t).max(0) as f32))
        };
        put(&self.fill, r.l, r.t, r.r, r.b)?;
        // The line is outside the area, so the picture shows exactly what is inside.
        let n = self.scale.round().max(1.0) as i32;
        put(&self.edge[0], r.l - n, r.t - n, r.r + n, r.t)?;
        put(&self.edge[1], r.l - n, r.b, r.r + n, r.b + n)?;
        put(&self.edge[2], r.l - n, r.t, r.l, r.b)?;
        put(&self.edge[3], r.r, r.t, r.r + n, r.b)?;
        if adjust {
            let all = capture::desktop_bounds();
            let (w, h) = (all.w(), all.h());
            put(&self.dim[0], 0, 0, w, r.t)?;
            put(&self.dim[1], 0, r.b, w, h)?;
            put(&self.dim[2], 0, r.t, r.l, r.b)?;
            put(&self.dim[3], r.r, r.t, w, r.b)?;
            let half = 7.0 * self.scale;
            let (mx, my) = ((r.l + r.r) / 2, (r.t + r.b) / 2);
            let spots = [
                (r.l, r.t),
                (mx, r.t),
                (r.r, r.t),
                (r.r, my),
                (r.r, r.b),
                (mx, r.b),
                (r.l, r.b),
                (r.l, my),
            ];
            for (g, (x, y)) in self.grips.iter().zip(spots) {
                g.sprite.SetOffset(v3(x as f32 - half, y as f32 - half))?;
            }
        }
        Ok(())
    }

    /// Puts the blue sheet directly above `h`, so windows in front of it stay in front.
    pub fn highlight(&self, g: &Gfx, h: Option<HWND>) -> Result<()> {
        let Some(h) = h else {
            let _ = unsafe { ShowWindow(self.tint, SW_HIDE) };
            return Ok(());
        };
        let f = capture::frame(h);
        let s = capture::screen_at(Pt {
            x: (f.l + f.r) / 2,
            y: (f.t + f.b) / 2,
        });
        let r = if capture::is_desktop(h) { s.rect } else { f };
        self.tint_fill.SetSize(v2(r.w() as f32, r.h() as f32))?;
        self.tint_fill.SetClip(&g.round_clip(
            r.w() as f32,
            r.h() as f32,
            capture::radius(h, s.scale) * 0.8,
        )?)?;
        unsafe {
            let above = GetWindow(h, GW_HWNDPREV)
                .ok()
                .filter(|p| *p != self.tint)
                .unwrap_or(HWND_TOP);
            SetWindowPos(
                self.tint,
                Some(above),
                r.l,
                r.t,
                r.w(),
                r.h(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_designs_have_all_buttons_in_order() {
        let (a, b) = (&REDMOND, &CUPERTINO);
        let both = |i: &(Item, f32, f32)| b.items.iter().any(|j| i.0 == j.0);
        assert!(a.items.iter().all(|i| i.0 == Item::Timer || both(i)));
        for p in [a, b] {
            assert!(p.items.windows(2).all(|w| w[0].1 + w[0].2 <= w[1].1));
            let last = p.items[p.items.len() - 1];
            assert!(last.1 + last.2 < p.wide);
            for r in p.rules {
                assert!(p.items.iter().all(|i| r < i.1 || r > i.1 + i.2));
            }
        }
    }
}
