//! The menus of the tray, the toolbar and the thumbnail, in the look of the app. A menu runs
//! its own message loop, so nothing may hold the state while it is open.
//!
//! The window of a menu is clear and covers all displays, so a click beside the menu closes
//! it. It never takes the focus: the keyboard hook gives it the keys.

use crate::geom::{Moves, Pt, Rect, pt};
use crate::gfx::*;
use crate::markup::parts::{ICON, ROUND, THIN, icon};
use crate::markup::{FADE_MS, Glass, Shade, icons, p, see_through};
use crate::msg::*;
use crate::theme::{self, Colors};
use crate::{capture, hook};
use std::cell::{Cell, RefCell};
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

// In points.
const ROW: f32 = 28.0;
const TITLE: f32 = 25.0;
const GAP: f32 = 9.0;
const PAD: f32 = 4.0;
const WIDE: f32 = 320.0;
/// Where the names start. The ticks are to their left.
const TEXT: f32 = 32.0;
const SIZE: f32 = 13.0;
const SMALL: f32 = 11.5;
const FONT: &str = "Segoe UI Variable Text";

thread_local! {
    static GFX: RefCell<Option<Gfx>> = const { RefCell::new(None) };
    /// The menu that is open now.
    static OPEN: Cell<Option<HWND>> = const { Cell::new(None) };
}

/// Call this one time, before the first menu.
pub fn start(g: &Gfx) {
    GFX.with(|to| *to.borrow_mut() = Some(g.clone()));
}

fn tell(what: usize) {
    if let Some(h) = OPEN.get() {
        let _ = unsafe { PostMessageW(Some(h), MSG_MENU, WPARAM(what), LPARAM(0)) };
    }
}
/// Gives the present look of Windows to a menu that is open now.
pub fn fresh() {
    tell(0);
}
/// Closes a menu that is open now, for example after a change of the displays.
pub fn close() {
    tell(1);
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Title,
    Line,
    Item {
        id: usize,
        tick: bool,
        /// It opens another menu.
        more: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
struct Row {
    kind: Kind,
    name: String,
    /// The text at the right side: keys, or the present value.
    note: String,
}

impl Row {
    fn high(&self) -> f32 {
        match self.kind {
            Kind::Title => TITLE,
            Kind::Line => GAP,
            Kind::Item { .. } => ROW,
        }
    }
    fn id(&self) -> Option<usize> {
        match self.kind {
            Kind::Item { id, .. } => Some(id),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Menu(Vec<Row>);

impl Menu {
    pub fn new() -> Menu {
        Menu::default()
    }
    fn add(&mut self, kind: Kind, name: &str, note: &str) {
        self.0.push(Row {
            kind,
            name: name.into(),
            note: note.into(),
        });
    }
    /// A text after a tab goes to the right side.
    pub fn item(&mut self, id: usize, text: &str, tick: bool) {
        let (name, note) = text.split_once('\t').unwrap_or((text, ""));
        let more = false;
        self.add(Kind::Item { id, tick, more }, name, note);
    }
    /// A line that opens another menu, with the value that is chosen there.
    pub fn more(&mut self, id: usize, name: &str, value: &str) {
        let (tick, more) = (false, true);
        self.add(Kind::Item { id, tick, more }, name, value);
    }
    pub fn title(&mut self, text: &str) {
        self.add(Kind::Title, text, "");
    }
    pub fn line(&mut self) {
        self.add(Kind::Line, "", "");
    }

    /// Shows the menu and returns the choice, or 0. `up` = above the point if possible.
    /// After it, the keyboard hook is off.
    pub fn ask(self, at: Pt, up: bool) -> usize {
        if OPEN.get().is_some() {
            return 0;
        }
        let Some(g) = GFX.with(|g| g.borrow().clone()) else {
            return 0;
        };
        match Shown::open(&g, self.0, at, up) {
            Ok(mut s) => s.run(),
            Err(e) => {
                ok(Err(e));
                0
            }
        }
    }
}

/// Where a menu of this size opens for the point `at`.
fn place(at: Pt, (w, h): (i32, i32), up: bool, work: &Rect, edge: i32) -> Rect {
    let work = Rect::new(work.l + edge, work.t + edge, work.r - edge, work.b - edge);
    let (above, below) = (at.y - h >= work.t, at.y + h <= work.b);
    let t = if (up && above) || !below {
        at.y - h
    } else {
        at.y
    };
    // Without room on both sides, it goes over the point, but never off the screen.
    let t = t.min(work.b - h).max(work.t);
    let l = at.x.min(work.r - w).max(work.l);
    Rect::new(l, t, l + w, t + h)
}

/// The next line that a person can choose, from line `from` in the direction `step`.
fn next(rows: &[Row], from: Option<usize>, step: i32) -> Option<usize> {
    let n = rows.len() as i32;
    let start = from.map_or(if step > 0 { -1 } else { n }, |f| f as i32);
    (1..=n)
        .map(|i| (start + i * step).rem_euclid(n.max(1)) as usize)
        .find(|i| rows[*i].id().is_some())
}

/// All that depends on the look of Windows.
struct Face {
    body: ContainerVisual,
    _glass: Glass,
    _shade: Shade,
    pic: Picture,
    c: Colors,
}

impl Face {
    fn new(g: &Gfx, w: f32, h: f32, k: f32) -> Result<Face> {
        let c = theme::now();
        let r = c.design.menu() * k;
        let shade = Shade::new(g, r, k, true)?;
        shade.size(w, h)?;
        shade.sprite.SetOffset(v3(-shade.reach, -shade.reach))?;
        let glass = Glass::new(g, r, c.menu, c.edge)?;
        glass.size(w, h)?;
        let pic = g.picture(w, h)?;
        let body = g.comp.CreateContainerVisual()?;
        let all = body.Children()?;
        all.InsertAtTop(&shade.sprite)?;
        all.InsertAtTop(&glass.root)?;
        all.InsertAtTop(&pic.sprite)?;
        Ok(Face {
            body,
            _glass: glass,
            _shade: shade,
            pic,
            c,
        })
    }
}

struct Shown {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    g: Gfx,
    face: Face,
    rows: Vec<Row>,
    at: Rect,
    origin: Pt,
    k: f32,
    /// The height of all lines, in pixels. More than the window on a small screen.
    long: f32,
    /// How far the lines moved up.
    scroll: f32,
    hot: Option<usize>,
    /// The chosen line blinks before the menu closes.
    blink: Option<usize>,
}

impl Drop for Shown {
    fn drop(&mut self) {
        OPEN.set(None);
        hook::grab(hook::OFF);
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Shown {
    fn open(g: &Gfx, rows: Vec<Row>, at: Pt, up: bool) -> Result<Shown> {
        let s = capture::screen_at(at);
        let k = s.scale;
        let (mut wide, mut long) = (0.0f32, 2.0 * PAD);
        for r in &rows {
            let mut w = TEXT + 14.0 + g.text_width(&r.name, SIZE)?;
            if !r.note.is_empty() {
                w += 28.0 + g.text_width(&r.note, SMALL)?;
            }
            if matches!(r.kind, Kind::Item { more: true, .. }) {
                w += 16.0;
            }
            wide = wide.max(w);
            long += r.high();
        }
        let edge = (6.0 * k) as i32;
        let w = ((wide + 2.0 * PAD).min(WIDE) * k).round();
        let long = (long * k).round();
        let h = long.min((s.work.h() - 2 * edge) as f32);
        let at = place(at, (w as i32, h as i32), up, &s.work, edge);
        let all = capture::desktop_bounds();
        let hwnd = crate::app::menu_window()?;
        // From here on, `Drop` closes the window.
        let made = (|| {
            see_through(hwnd);
            let (target, root) = g.attach(hwnd)?;
            Ok((target, root, Face::new(g, w, h, k)?))
        })();
        let (target, root, face) = match made {
            Ok(m) => m,
            Err(e) => {
                let _ = unsafe { DestroyWindow(hwnd) };
                return Err(e);
            }
        };
        let shown = Shown {
            hwnd,
            _target: target,
            root,
            g: g.clone(),
            face,
            rows,
            at,
            origin: pt(all.l, all.t),
            k,
            long,
            scroll: 0.0,
            hot: None,
            blink: None,
        };
        OPEN.set(Some(hwnd));
        hook::grab(hook::ALL);
        shown.put_face()?;
        let body = &shown.face.body;
        // It grows out of the point where it belongs.
        let from = if up { h } else { 0.0 };
        body.SetCenterPoint(v3(0.0, from))?;
        body.SetOpacity(0.0)?;
        body.SetScale(v3s(0.96, 0.96, 1.0))?;
        g.fade(body, 1.0, FADE_MS)?;
        g.grow(body, 1.0, 170)?;
        unsafe {
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let (w, h) = (all.w(), all.h());
            SetWindowPos(hwnd, Some(HWND_TOPMOST), all.l, all.t, w, h, how)?;
        }
        Ok(shown)
    }

    fn put_face(&self) -> Result<()> {
        let (x, y) = (self.at.l - self.origin.x, self.at.t - self.origin.y);
        self.face.body.SetOffset(v3(x as f32, y as f32))?;
        let all = self.root.Children()?;
        all.RemoveAll()?;
        all.InsertAtTop(&self.face.body)?;
        self.paint()
    }

    /// The upper and lower edge of each line, in pixels of the menu.
    fn spans(&self) -> impl Iterator<Item = (usize, f32, f32)> {
        let mut y = PAD * self.k - self.scroll;
        self.rows.iter().enumerate().map(move |(i, r)| {
            let t = y;
            y += r.high() * self.k;
            (i, t, y)
        })
    }

    fn hit(&self, at: Pt) -> Option<usize> {
        if !self.at.has(at) {
            return None;
        }
        let y = (at.y - self.at.t) as f32;
        let row = self.spans().find(|(_, t, b)| y >= *t && y < *b)?.0;
        self.rows[row].id().map(|_| row)
    }

    fn paint(&self) -> Result<()> {
        let (k, c) = (self.k, &self.face.c);
        let w = self.at.w() as f32;
        self.face.pic.draw(|pen| {
            for (i, t, b) in self.spans() {
                let row = &self.rows[i];
                let (h, mid) = (b - t, (t + b) / 2.0);
                let Kind::Item { tick, more, .. } = row.kind else {
                    if row.kind == Kind::Line {
                        let y = mid.floor() + 0.5;
                        pen.line((10.0 * k, y), (w - 10.0 * k, y), 1.0, c.line)?;
                    } else {
                        let r = rf(12.0 * k, t + 2.0 * k, w - 20.0 * k, h - 2.0 * k);
                        pen.text_in(FONT, &row.name, &r, SMALL * k, c.dim)?;
                    }
                    continue;
                };
                let hot = self.hot == Some(i);
                let (back, ink, dim) = if hot {
                    c.hot_row()
                } else {
                    (c.hover, c.ink, c.dim)
                };
                if hot {
                    let x = PAD * k;
                    pen.fill(x, t, w - 2.0 * x, h, ROUND * k, back)?;
                }
                let sign = |s, x: f32, size: f32, ink, line| {
                    let at = p(x, mid / k - size / 2.0);
                    icon(pen, s, at, size, k, ink, line)
                };
                if tick {
                    sign(
                        icons::TICK,
                        10.0,
                        ICON - 2.0,
                        if hot && c.cupertino() { ink } else { c.accent },
                        THIN + 0.4,
                    )?;
                }
                let mut right = w - 14.0 * k;
                if more {
                    sign(icons::NEXT, w / k - 23.0, 13.0, dim, 1.1)?;
                    right -= 13.0 * k;
                }
                let note = pen.text_width(&row.note, SMALL * k)?;
                if note > 0.0 {
                    let x = (right - note).max(w / 2.0);
                    let r = rf(x, t, right - x + 2.0 * k, h);
                    pen.text_in(FONT, &row.note, &r, SMALL * k, dim)?;
                    right = x - 10.0 * k;
                }
                let r = rf(TEXT * k, t, right - TEXT * k + 2.0 * k, h);
                pen.text_in(FONT, &row.name, &r, SIZE * k, ink)?;
            }
            Ok(())
        })
    }

    fn point(&mut self, hot: Option<usize>) {
        if self.hot != hot {
            self.hot = hot;
            ok(self.paint());
        }
    }

    fn roll(&mut self, by: f32) {
        let most = (self.long - self.at.h() as f32).max(0.0);
        let to = (self.scroll + by).clamp(0.0, most);
        if to != self.scroll {
            self.scroll = to;
            ok(self.paint());
        }
    }

    /// Moves the choice with the keys, and makes it visible.
    fn step(&mut self, from: Option<usize>, step: i32) {
        self.point(next(&self.rows, from, step));
        let row = self.spans().find(|s| Some(s.0) == self.hot);
        if let Some((_, t, b)) = row {
            let (edge, h) = (PAD * self.k, self.at.h() as f32);
            self.roll((t - edge).min(0.0) + (b + edge - h).max(0.0));
        }
    }

    /// Ends the menu with this choice, or lets the line blink first. A line that opens
    /// another menu does not blink.
    fn choose(&mut self) -> Option<usize> {
        let row = self.hot?;
        let id = self.rows[row].id()?;
        let more = matches!(self.rows[row].kind, Kind::Item { more: true, .. });
        if more || !self.face.c.cupertino() {
            return Some(id);
        }
        self.blink = Some(row);
        self.point(None);
        unsafe { SetTimer(Some(self.hwnd), T_BLINK, BLINK_MS, None) };
        None
    }

    fn run(&mut self) -> usize {
        let mut m = MSG::default();
        let mut moves = Moves::default();
        while unsafe { GetMessageW(&mut m, None, 0, 0) }.as_bool() {
            let ours = m.hwnd == self.hwnd;
            match m.message {
                WM_TIMER if ours && m.wParam.0 == T_BLINK => match (self.blink, self.hot) {
                    (Some(row), None) => self.point(Some(row)),
                    (Some(row), _) => return self.rows[row].id().unwrap_or(0),
                    _ => {}
                },
                // The choice is made, so the mouse and the keys can't change it.
                WM_MOUSEFIRST..=WM_MOUSELAST | MSG_KEY if self.blink.is_some() => {}
                WM_MOUSEMOVE if ours => {
                    let at: Pt = m.pt.into();
                    if moves.new_place(at) {
                        let hot = self.hit(at);
                        self.point(hot);
                    }
                }
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN if ours => {
                    if !self.at.has(m.pt.into()) {
                        return 0;
                    }
                }
                WM_LBUTTONUP | WM_RBUTTONUP if ours => {
                    let hot = self.hit(m.pt.into());
                    self.point(hot);
                    if let Some(id) = self.choose() {
                        return id;
                    }
                }
                WM_MOUSEWHEEL if ours => {
                    let turn = (m.wParam.0 >> 16) as i16 as f32 / 120.0;
                    self.roll(-turn * 2.0 * ROW * self.k);
                }
                MSG_MENU if ours && m.wParam.0 == 1 => return 0,
                MSG_MENU if ours => {
                    let (w, h) = (self.at.w() as f32, self.at.h() as f32);
                    match Face::new(&self.g, w, h, self.k) {
                        Ok(f) => {
                            self.face = f;
                            ok(self.put_face());
                        }
                        Err(e) => ok(Err(e)),
                    }
                }
                MSG_KEY if m.lParam.0 != 0 => match VIRTUAL_KEY(m.wParam.0 as u16) {
                    VK_DOWN => self.step(self.hot, 1),
                    VK_UP => self.step(self.hot, -1),
                    VK_HOME => self.step(None, 1),
                    VK_END => self.step(None, -1),
                    VK_RETURN | VK_SPACE | VK_RIGHT => {
                        if let Some(id) = self.choose() {
                            return id;
                        }
                    }
                    VK_ESCAPE | VK_LEFT | VK_TAB | VK_LWIN | VK_RWIN | VK_MENU | VK_LMENU
                    | VK_RMENU => return 0,
                    _ => {}
                },
                MSG_KEY => {}
                // A shortcut closes the menu and then does its work.
                MSG_HOTKEY => {
                    let _ = unsafe { PostMessageW(Some(m.hwnd), m.message, m.wParam, m.lParam) };
                    return 0;
                }
                _ => unsafe {
                    let _ = TranslateMessage(&m);
                    DispatchMessageW(&m);
                },
            }
        }
        // The program ends: the main loop must see this too.
        unsafe { PostQuitMessage(m.wParam.0 as i32) };
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_stays_on_the_screen() {
        let work = Rect::new(-1920, 0, 0, 1040);
        let size = (300, 400);
        let r = place(pt(-1000, 900), size, true, &work, 6);
        assert_eq!(r, Rect::new(-1000, 500, -700, 900));
        // No room above: below the point.
        let r = place(pt(-1000, 100), size, true, &work, 6);
        assert_eq!(r.t, 100);
        // The tray is in the corner, below the work area.
        let r = place(pt(-10, 1070), size, true, &work, 6);
        assert_eq!((r.r, r.b), (-6, 1034));
        let r = place(pt(-3000, 500), (300, 1028), true, &work, 6);
        assert_eq!((r.l, r.t, r.b), (-1914, 6, 1034));
    }

    #[test]
    fn keys_jump_over_titles_and_lines() {
        let mut m = Menu::new();
        m.title("Save to");
        m.item(1, "Desktop", true);
        m.line();
        m.item(2, "Quit\tCtrl Q", false);
        assert_eq!(m.0[3].note, "Ctrl Q");
        assert_eq!(next(&m.0, None, 1), Some(1));
        assert_eq!(next(&m.0, Some(1), 1), Some(3));
        assert_eq!(next(&m.0, Some(3), 1), Some(1));
        assert_eq!(next(&m.0, Some(1), -1), Some(3));
        assert_eq!(next(&m.0, None, -1), Some(3));
        assert_eq!(next(&[], None, 1), None);
    }
}
