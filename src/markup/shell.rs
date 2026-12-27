//! The window of an editor: glass, shadow, toolbar, menus, names and its end. The picture
//! editor and the video editor are both a `Shell` with their own content in it.

use super::bar::{Btn, HEIGHT, Look};
use super::editor::Editor;
use super::film::Film;
use super::flight::{Flight, Stage};
use super::glass::{Glass, Shade, see_through};
use super::mark::{Bx, P, p};
use super::pop::{Act, Ask, Choice, Menu, Model, Place, Pop};
use super::sizing::{Resize, Sizing, side_of};
use super::tip::Tip;
use super::{Closed, fade_pop, float, frame_window};
use crate::capture::{self, Screen};
use crate::clock::Clock;
use crate::cursor;
use crate::geom::{Pt, Rect, beside, pt};
use crate::gfx::*;
use crate::image::Image;
use crate::msg::*;
use crate::system;
use crate::theme::{self, Colors, Edge};
use std::ops::DerefMut;
use std::path::Path;
use std::sync::Arc;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_NCMOUSELEAVE: u32 = 0x02A2;
/// The pointer rests this long before a button shows its name.
pub const TIP_MS: u32 = 650;
const LEAVE_MS: u32 = 150;

/// What must be drawn again.
pub const PHOTO: u8 = 1;
pub const INK: u8 = 2;
pub const TOP: u8 = 4;
pub const BAR: u8 = 8;
pub const ALL: u8 = 15;

/// How the window closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Save,
    /// The first picture stays, without the changes.
    Original,
    Trash,
}

/// Work that opens a window of Windows, or that sends us messages. It must start after the
/// state is free.
#[derive(Clone, Debug)]
pub enum After {
    /// Minimize, maximize or restore the window.
    Show(SHOW_WINDOW_CMD),
    /// True for only the subject.
    Share(bool),
    Gone(End),
}

pub struct Shell {
    pub hwnd: HWND,
    pub main: HWND,
    pub shade: HWND,
    pub g: Gfx,
    _targets: [DesktopWindowTarget; 2],
    pub root: ContainerVisual,
    pub shade_root: ContainerVisual,
    pub panel: ContainerVisual,
    pub body: ContainerVisual,
    pub glass: Glass,
    pub shadow: Shade,
    clip: CompositionRoundedRectangleGeometry,
    /// Makes the window pale behind a question.
    veil: ContainerVisual,
    pub bar: Picture,
    /// The scale of the display.
    pub k: f32,
    pub theme: Colors,
    /// The window fills the display.
    pub full: bool,
    pub size: (f32, f32),
    pub clock: Option<Clock>,
    pub hover: Option<Btn>,
    pub down: Option<Btn>,
    pub pop: Option<Pop>,
    pub choice: Choice,
    pub tip: Option<Tip>,
    dirty: u8,
    pub todo: Vec<After>,
    /// The window for the movements of the whole panel.
    pub stage: Option<Stage>,
    pub sizing: Option<Sizing>,
    /// The flight from the thumbnail is over.
    pub arrived: bool,
    pub closing: Option<End>,
}

/// What a new window needs.
pub struct Plan<'a> {
    pub gfx: &'a Gfx,
    pub main: HWND,
    pub file: &'a Path,
    pub screen: Screen,
    /// The picture that the window goes around.
    pub picture: &'a Image,
    /// The width that the toolbar needs, and the height below the picture, in points.
    pub wide: f32,
    pub below: f32,
    /// The windows that a person must still find.
    pub stay: &'a [Rect],
}

/// Windows animates the window when it changes to or from the taskbar and the full size.
/// Our own animations open and close it.
pub fn animate(h: HWND, on: bool) {
    let off = i32::from(!on);
    let what = DWMWA_TRANSITIONS_FORCEDISABLED;
    let _ = unsafe { DwmSetWindowAttribute(h, what, &off as *const _ as _, 4) };
}

/// Gives the window its icon in the color for the taskbar.
pub fn window_icon(h: HWND, k: f32) {
    let dark = system::dark(w!("SystemUsesLightTheme"));
    for (kind, side) in [(ICON_BIG, 32.0), (ICON_SMALL, 16.0)] {
        let i = cursor::tray_icon((side * k) as i32, dark, false);
        let (w, l) = (WPARAM(kind as usize), LPARAM(i.0 as isize));
        unsafe {
            let old = SendMessageW(h, WM_SETICON, Some(w), Some(l));
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as _));
            }
        }
    }
}

pub fn point(l: LPARAM) -> P {
    p(
        (l.0 & 0xFFFF) as i16 as f32,
        ((l.0 >> 16) & 0xFFFF) as i16 as f32,
    )
}
pub fn held(k: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(k.0 as i32) < 0 }
}
/// Asks for a message when the pointer leaves the window, or its button "Maximize".
pub fn track_leave(h: HWND, max: bool) {
    let mut e = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: if max {
            TME_LEAVE | TME_NONCLIENT
        } else {
            TME_LEAVE
        },
        hwndTrack: h,
        dwHoverTime: 0,
    };
    let _ = unsafe { TrackMouseEvent(&mut e) };
}

impl Shell {
    /// The hidden window, and its place on the screen.
    pub fn new(o: &Plan) -> Result<(Shell, Rect)> {
        let g = o.gfx.clone();
        let (k, img) = (o.screen.scale, o.picture);
        let title = o.file.file_stem().unwrap_or_default();
        let hwnd = frame_window(&HSTRING::from(title))?;
        let shade = float(None, WS_EX_TRANSPARENT | WS_EX_LAYERED)?;
        let theme = theme::now();
        unsafe {
            SetLayeredWindowAttributes(shade, COLORREF(0), 255, LWA_ALPHA)?;
            let set = |a: DWMWINDOWATTRIBUTE, v: i32| {
                let _ = DwmSetWindowAttribute(hwnd, a, &v as *const _ as _, 4);
            };
            set(DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED.0);
            set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0);
        }
        window_icon(hwnd, k);
        animate(hwnd, false);
        see_through(hwnd);
        let (target, root) = g.attach(hwnd)?;
        let (shade_target, shade_root) = g.attach(shade)?;

        // The window goes around the picture, in the middle of the display.
        let (work, m) = (o.screen.work, theme.design.margin() * k);
        let (iw, ih) = (img.w as f32, img.h as f32);
        let (most_w, most_h) = (work.w() as f32 * 0.88, work.h() as f32 * 0.88);
        let d = theme.design;
        let more = m + (d.toolbar() + d.below_bar() + o.below) * k;
        let fit = (k / img.scale)
            .min((most_w - 2.0 * m) / iw)
            .min((most_h - more) / ih);
        let part = |want: f32, least: f32, have: i32| {
            want.max((least * k).min(have as f32 - 12.0)).round()
        };
        let w = part(iw * fit + 2.0 * m, o.wide, work.w());
        let h = part(ih * fit + more, 340.0, work.h());
        let l = work.l + (work.w() - w as i32) / 2;
        let t = work.t + (work.h() - h as i32) / 2;
        let middle = Rect::new(l, t, l + w as i32, t + h as i32);
        let to = beside(middle, o.stay, (theme.design.toolbar() * k) as i32, &work);

        let panel = g.comp.CreateContainerVisual()?;
        let body = g.comp.CreateContainerVisual()?;
        let clip = g.comp.CreateRoundedRectangleGeometry()?;
        body.SetClip(&g.comp.CreateGeometricClipWithGeometry(&clip)?)?;
        let bar = g.picture(w, HEIGHT * k)?;
        body.Children()?.InsertAtTop(&bar.sprite)?;
        let glass = Glass::new(&g, theme.design.window() * k, theme.pane, theme.edge)?;
        let shadow = Shade::new(&g, theme.design.window() * k, k, false)?;
        panel.Children()?.InsertAtTop(&glass.root)?;
        panel.Children()?.InsertAtTop(&body)?;
        let veil: ContainerVisual = g.solid(argb(96, 128, 128, 128))?.cast()?;
        veil.SetClip(&g.comp.CreateGeometricClipWithGeometry(&clip)?)?;
        veil.SetOpacity(0.0)?;
        panel.Children()?.InsertAtTop(&veil)?;
        let mut s = Shell {
            hwnd,
            main: o.main,
            shade,
            _targets: [target, shade_target],
            root,
            shade_root,
            panel,
            body,
            glass,
            shadow,
            clip,
            veil,
            bar,
            k,
            theme,
            full: false,
            size: (w, h),
            clock: None,
            hover: None,
            down: None,
            pop: None,
            choice: Choice::default(),
            tip: None,
            dirty: ALL,
            todo: Vec::new(),
            stage: None,
            sizing: None,
            arrived: false,
            closing: None,
            g,
        };
        s.dress()?;
        Ok((s, to))
    }

    /// Puts a layer of the content below the toolbar and above the layers before it.
    pub fn add_layer(&self, v: &Visual) -> Result<()> {
        self.body.Children()?.InsertBelow(v, &self.bar.sprite)
    }

    pub fn dirt(&mut self, what: u8) {
        self.dirty |= what;
    }
    pub fn take_dirt(&mut self) -> u8 {
        std::mem::take(&mut self.dirty)
    }

    /// The place of the window on the screen.
    pub fn rect(&self) -> Rect {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        r.into()
    }
    pub fn screen_point(&self, q: P) -> Pt {
        // The content of a full window does not start at the corner of the window.
        let mut o = POINT::default();
        let _ = unsafe { ClientToScreen(self.hwnd, &mut o) };
        pt(o.x + q.x as i32, o.y + q.y as i32)
    }
    pub fn screen(&self) -> Screen {
        capture::screen_at(self.screen_point(p(self.size.0 / 2.0, self.size.1 / 2.0)))
    }
    pub fn work(&self) -> Rect {
        self.screen().work
    }
    pub fn scale_here(&self) -> f32 {
        self.screen().scale
    }

    /// A window that fills the display has no round corners.
    fn radius(&self) -> f32 {
        if self.full {
            0.0
        } else {
            self.theme.design.window() * self.k
        }
    }
    /// The parts that depend on the scale and on the colors of Windows.
    fn dress(&mut self) -> Result<()> {
        let r = self.radius();
        self.clip.SetCornerRadius(v2(r, r))
    }

    /// Keeps the shadow directly below the window.
    pub fn follow(&self) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() || self.full {
                let _ = ShowWindow(self.shade, SW_HIDE);
                return;
            }
            if self.stage.is_none() && !IsWindowVisible(self.shade).as_bool() {
                // The window grows from the taskbar or shrinks from the full size now.
                ok(self.shade_late());
            }
            let mut r = RECT::default();
            let _ = GetWindowRect(self.hwnd, &mut r);
            let q = self.shadow.reach as i32;
            let _ = SetWindowPos(
                self.shade,
                Some(self.hwnd),
                r.left - q,
                r.top - q,
                r.right - r.left + 2 * q,
                r.bottom - r.top + 2 * q,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
    }
    /// The shadow comes when the animation of Windows is almost at its end.
    fn shade_late(&self) -> Result<()> {
        let a = self.g.comp.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 0.0)?;
        a.InsertKeyFrame(0.55, 0.0)?;
        a.InsertKeyFrame(1.0, 1.0)?;
        a.SetDuration(time(380))?;
        self.shade_root.StartAnimation(h!("Opacity"), &a)
    }
    fn fade_out(&self) -> Result<()> {
        let (w, h) = self.size;
        self.panel.SetCenterPoint(v3(w / 2.0, h / 2.0))?;
        self.g.fade(&self.panel, 0.0, LEAVE_MS - 20)?;
        self.g.grow(&self.panel, 0.95, LEAVE_MS)?;
        self.g.fade(&self.shade_root, 0.0, LEAVE_MS - 60)
    }

    pub fn tick(&mut self) {
        if self.clock.is_none() {
            self.clock = Some(Clock::start(self.hwnd, MSG_FRAME));
        }
    }

    pub fn menu(&self) -> Option<Menu> {
        self.pop.as_ref().map(|p| p.menu)
    }
    fn place(&self, at: P) -> Place {
        Place {
            at: self.screen_point(at),
            k: self.k,
            work: self.work(),
            theme: self.theme,
        }
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.drop_stage();
        self.tip = None;
        if let Some(p) = self.pop.take() {
            let _ = unsafe { DestroyWindow(p.hwnd) };
        }
        for h in [self.hwnd, self.shade] {
            let _ = unsafe { DestroyWindow(h) };
        }
    }
}

/// An editor: a shell with its content. The first part is what each content must say; the
/// rest is the behavior of the window, the same for all.
pub trait Window: DerefMut<Target = Shell> {
    /// Gives the layers their sizes. They can be larger than the window.
    fn layout_inside(&mut self, w: f32, h: f32) -> Result<()>;
    /// The picture that flies from the thumbnail, and its place in the window.
    fn picture(&self) -> (Bx, Arc<Image>);
    /// The least size of the window, in points.
    fn least(&self) -> (f32, f32);
    fn look(&self) -> Look;
    fn model(&self) -> Model;
    /// Draws what changed. Each message ends with this.
    fn refresh(&mut self);
    /// Draws the next step of all movements. False if there are none.
    fn frame(&mut self) -> bool;
    fn press(&mut self, b: Btn, alt: bool);
    fn act(&mut self, a: Act);
    fn message(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT>;
    /// A point of the window below the toolbar belongs to the content. All other points
    /// move the window.
    fn takes(&self, q: P) -> bool;
    /// The window is at its place for the first time.
    fn landed(&mut self) {}
    /// A person takes the window to move it, or it closes.
    fn let_go(&mut self) {}
    /// Closes the window, but asks first if there are changes.
    fn leave(&mut self);
    /// What the program gets from this editor.
    fn closed(&mut self, end: End) -> Closed;
    fn as_editor(&mut self) -> Option<&mut Editor> {
        None
    }
    fn as_film(&mut self) -> Option<&mut Film> {
        None
    }

    fn owns(&self, h: HWND) -> bool {
        h == self.hwnd || self.pop.as_ref().is_some_and(|p| p.hwnd == h)
    }
    /// The mouse meets a window of this editor at a place of the screen, and not only its shadow.
    fn is_glass(&self, h: HWND, at: Pt) -> bool {
        h == self.hwnd
            || self
                .pop
                .as_ref()
                .is_some_and(|p| p.hwnd == h && p.covers(at))
    }

    // ------------------------------------------------------------ end

    /// The question about the changes.
    fn ask(&mut self, file: &Path) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                let _ = ShowWindow(self.hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(self.hwnd);
        }
        ok(self.land());
        let name = file.file_stem().unwrap_or_default();
        self.choice = Choice {
            ask: Ask::about(&self.g, &name.to_string_lossy(), self.theme.design),
            ..Default::default()
        };
        self.open_pop(Menu::Ask);
    }
    /// Fades the window out. The work comes after it, so that the end feels immediate.
    fn close(&mut self, end: End) {
        if self.closing.is_some() {
            return;
        }
        self.let_go();
        self.close_pop();
        self.tip = None;
        ok(self.land());
        animate(self.hwnd, false);
        self.closing = Some(end);
        ok(self.fade_out());
        unsafe { SetTimer(Some(self.hwnd), T_GONE, LEAVE_MS, None) };
    }

    // ------------------------------------------------------------ size and scale

    /// After a change of the scale or of the look of Windows.
    fn dress_again(&mut self, k: f32) -> Result<()> {
        if let Some(m) = self.redress(k)? {
            self.open_pop(m);
        }
        Ok(())
    }
    /// Gives the menu that must open again.
    fn redress(&mut self, k: f32) -> Result<Option<Menu>> {
        ok(self.land());
        // A menu gets the new look too. On another display, its place would be wrong.
        let menu = self.menu().filter(|_| k == self.k);
        self.k = k;
        self.theme = theme::now();
        self.close_pop();
        self.tip = None;
        // A window that fills the display has no edge.
        let edge = if self.full {
            Edge::NONE
        } else {
            self.theme.edge
        };
        let glass = Glass::new(&self.g, self.radius(), self.theme.pane, edge)?;
        self.panel.Children()?.Remove(&self.glass.root)?;
        self.panel.Children()?.InsertAtBottom(&glass.root)?;
        self.glass = glass;
        let shadow = Shade::new(&self.g, self.theme.design.window() * k, k, false)?;
        self.shade_root.Children()?.RemoveAll()?;
        self.shade_root.Children()?.InsertAtTop(&shadow.sprite)?;
        self.shadow = shadow;
        self.dress()?;
        self.layout()?;
        Ok(menu)
    }
    /// The window is on a display with another scale, and gets this place there.
    fn rescale(&mut self, k: f32, r: Rect) {
        ok(self.dress_again(k));
        let how = SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.hwnd, None, r.l, r.t, r.w(), r.h(), how) };
        self.resized(r.w(), r.h());
        self.follow();
    }
    fn resized(&mut self, w: i32, h: i32) {
        unsafe {
            if IsIconic(self.hwnd).as_bool() {
                return;
            }
            let full = IsZoomed(self.hwnd).as_bool();
            if full != self.full {
                self.full = full;
                self.size = (w as f32, h as f32);
                return ok(self.dress_again(self.k));
            }
        }
        let size = (w as f32, h as f32);
        if w > 0 && h > 0 && size != self.size {
            self.size = size;
            ok(self.layout());
        }
    }
    fn layout(&mut self) -> Result<()> {
        let (w, h) = self.size;
        self.glass.size(w, h)?;
        self.shadow.size(w, h)?;
        self.clip.SetSize(v2(w, h))?;
        self.veil.SetSize(v2(w, h))?;
        self.body.SetSize(v2(w, h))?;
        // During a new size, the surfaces are larger than the window: no frame needs new memory.
        let (sw, sh) = self.sizing.as_ref().map_or((w, h), |s| s.surface(w, h));
        self.bar.resize(sw, HEIGHT * self.k)?;
        self.layout_inside(sw, sh)?;
        self.dirt(ALL);
        Ok(())
    }
    fn least_size(&self) -> (i32, i32) {
        let (work, k, least) = (self.work(), self.k, self.least());
        (
            ((least.0 * k) as i32).min(work.w()),
            ((least.1 * k) as i32).min(work.h()),
        )
    }

    // ------------------------------------------------------------ small windows

    /// Opens a menu below its button.
    fn open_pop(&mut self, menu: Menu) {
        self.show_pop(menu);
    }
    fn show_pop(&mut self, menu: Menu) {
        self.close_pop();
        self.tip = None;
        let at = match menu {
            Menu::Ask => p(self.size.0, self.size.1) * 0.5,
            Menu::Rows => self.choice.at,
            m => {
                let look = self.look();
                let b = if m == Menu::Tones(Btn::Fill) {
                    m.btn()
                } else {
                    m.home()
                };
                look.below(b).0 * self.k
            }
        };
        let (place, m) = (self.place(at), self.model());
        let made = float(Some(self.hwnd), WS_EX_LTRREADING).and_then(|h| {
            Pop::open(&self.g, h, menu, &m, &place).inspect_err(|_| {
                let _ = unsafe { DestroyWindow(h) };
            })
        });
        match made {
            Ok(p) => {
                self.pop = Some(p);
                if menu == Menu::Ask {
                    ok(self.g.fade(&self.veil, 1.0, 160));
                }
            }
            Err(e) => ok(Err(e)),
        }
        self.dirt(BAR);
    }
    fn close_pop(&mut self) {
        self.hide_pop();
    }
    fn hide_pop(&mut self) {
        if let Some(p) = self.pop.take() {
            if p.menu == Menu::Ask {
                ok(self.g.fade(&self.veil, 0.0, 120));
            }
            fade_pop(&self.g, p);
            self.dirt(BAR);
        }
    }
    fn paint_pop(&mut self) {
        let m = self.model();
        if let Some(p) = &mut self.pop {
            ok(p.paint(&m));
        }
    }
    /// A click on a part of a menu.
    fn choose(&mut self, a: Act) {
        let m = self.model();
        let blinks = self.pop.as_mut().map(|p| p.start_blink(a, &m));
        match blinks {
            Some(Ok(true)) => unsafe {
                SetTimer(Some(self.hwnd), T_BLINK, BLINK_MS, None);
            },
            _ => self.act(a),
        }
    }
    /// The mouse on a menu that is only a list or a question.
    fn pop_mouse(&mut self, msg: u32, l: LPARAM) -> Option<LRESULT> {
        let (q, m) = (point(l), self.model());
        let pop = self.pop.as_mut()?;
        match msg {
            WM_SETCURSOR => {
                unsafe { SetCursor(Some(cursor::system(IDC_ARROW))) };
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE => {
                track_leave(pop.hwnd, false);
                ok(pop.point(Some(q), &m));
            }
            WM_MOUSELEAVE => ok(pop.point(None, &m)),
            WM_LBUTTONUP => {
                if let Some(a) = pop.hit(q) {
                    self.choose(a);
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
    fn show_tip(&mut self) {
        let Some(b) = self.hover.filter(|_| self.pop.is_none()) else {
            return;
        };
        let look = self.look();
        let (at, more) = look.below(b);
        let at = p(look.place(b).mid().x, at.y + more) * self.k;
        let place = self.place(at);
        let made = float(Some(self.hwnd), WS_EX_TRANSPARENT).and_then(|h| {
            Tip::open(&self.g, h, look.tip(b), &place).inspect_err(|_| {
                let _ = unsafe { DestroyWindow(h) };
            })
        });
        self.tip = made.ok();
    }

    // ------------------------------------------------------------ toolbar

    fn set_hover(&mut self, b: Option<Btn>) {
        if b == self.hover {
            return;
        }
        self.hover = b;
        let shown = self.tip.take().is_some();
        unsafe {
            let _ = KillTimer(Some(self.hwnd), T_TIP);
            let named = !matches!(b, None | Some(Btn::Max));
            if named && self.down.is_none() {
                // After the first name, the next ones come at once.
                let wait = if shown { 60 } else { TIP_MS };
                SetTimer(Some(self.hwnd), T_TIP, wait, None);
            }
        }
        self.dirt(BAR);
    }
    fn bar_move(&mut self, q: P) {
        let b = (q.y < self.theme.design.toolbar() * self.k)
            .then(|| self.look().hit(q * (1.0 / self.k)))
            .flatten();
        let b = b.filter(|b| self.down.is_none_or(|d| d == *b));
        self.set_hover(b);
    }
    /// The button goes down on the toolbar. `was` is the menu that was open.
    fn bar_down(&mut self, q: P, was: Option<Menu>) {
        let b = self.look().hit(q * (1.0 / self.k));
        self.down = b;
        self.dirt(BAR);
        // A menu opens at once. A second click on its button only closes it.
        if let Some(b) = b.filter(|b| b.has_menu()) {
            self.down = None;
            let same = was.is_some_and(|m| m.home() == b || m == Menu::Of(b));
            if !same {
                self.press(b, false);
            }
        }
    }
    fn bar_up(&mut self, q: P) {
        if let Some(b) = self.down.take() {
            self.dirt(BAR);
            if self.look().hit(q * (1.0 / self.k)) == Some(b) {
                self.press(b, held(VK_MENU));
            }
        }
    }
    /// The buttons that each window has.
    fn press_window(&mut self, b: Btn) {
        let to = match b {
            Btn::Min => SW_MINIMIZE,
            _ if self.full => SW_RESTORE,
            _ => SW_MAXIMIZE,
        };
        self.todo.push(After::Show(to));
    }

    // ------------------------------------------------------------ messages

    /// One tick of the display.
    fn frame_tick(&mut self) {
        let Some(c) = &self.clock else { return };
        c.seen();
        self.frame_of_size();
        if !self.frame() && self.sizing.is_none() {
            self.clock = None;
        }
    }

    fn hit_test(&self, at: P) -> u32 {
        let o = self.screen_point(p(0.0, 0.0));
        let q = at - p(o.x as f32, o.y as f32);
        let (w, h) = self.size;
        let k = self.k;
        let edge = |a: f32, size: f32, e: f32| (a > size - e) as i32 - (a < e) as i32;
        let near = 5.0 * k;
        let on_edge = q.x < near || q.y < near || q.x > w - near || q.y > h - near;
        if on_edge && !self.full {
            let c = 16.0 * k;
            return match (edge(q.x, w, c), edge(q.y, h, c)) {
                (-1, -1) => HTTOPLEFT,
                (1, -1) => HTTOPRIGHT,
                (-1, 1) => HTBOTTOMLEFT,
                (1, 1) => HTBOTTOMRIGHT,
                (-1, _) => HTLEFT,
                (1, _) => HTRIGHT,
                (_, -1) => HTTOP,
                _ => HTBOTTOM,
            };
        }
        let mine = if q.y < self.theme.design.toolbar() * k {
            match self.look().hit(q * (1.0 / k)) {
                Some(Btn::Max) => return HTMAXBUTTON,
                b => b.is_some(),
            }
        } else {
            self.takes(q)
        };
        if mine { HTCLIENT } else { HTCAPTION }
    }

    /// The messages that are the same for each editor. None is for the content.
    fn window_message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Option<Option<LRESULT>> {
        let done = Some(Some(LRESULT(0)));
        // Windows also gives its own answer.
        let both = Some(None);
        let input = (WM_KEYFIRST..=WM_KEYLAST).contains(&msg)
            || (WM_MOUSEFIRST..=WM_MOUSELAST).contains(&msg);
        if self.closing.is_some() && input {
            return done;
        }
        // The question needs an answer first.
        if self.menu() == Some(Menu::Ask) && (input || msg == WM_NCLBUTTONDOWN) {
            match (msg, VIRTUAL_KEY(w.0 as u16)) {
                (WM_KEYDOWN, VK_RETURN) => self.act(Act::Save),
                (WM_KEYDOWN, VK_ESCAPE) => self.act(Act::Dismiss),
                _ => {}
            }
            return done;
        }
        match msg {
            WM_NCHITTEST => return Some(Some(LRESULT(self.hit_test(point(l)) as isize))),
            WM_WINDOWPOSCHANGED => {
                let pos = unsafe { &*(l.0 as *const WINDOWPOS) };
                if !pos.flags.contains(SWP_NOSIZE) {
                    let mut r = RECT::default();
                    let _ = unsafe { GetClientRect(self.hwnd, &mut r) };
                    self.resized(r.right, r.bottom);
                }
                if self.closing.is_none() {
                    self.follow();
                }
            }
            WM_GETMINMAXINFO => {
                let i = unsafe { &mut *(l.0 as *mut MINMAXINFO) };
                let (x, y) = self.least_size();
                i.ptMinTrackSize = POINT { x, y };
                // The largest size leaves the taskbar free.
                let s = self.screen();
                i.ptMaxPosition = POINT {
                    x: s.work.l - s.rect.l,
                    y: s.work.t - s.rect.t,
                };
                i.ptMaxSize = POINT {
                    x: s.work.w(),
                    y: s.work.h(),
                };
            }
            WM_DPICHANGED => {
                let r = unsafe { *(l.0 as *const RECT) };
                self.rescale((w.0 & 0xFFFF) as f32 / 96.0, r.into());
            }
            // The displays of a test send no message about their scale.
            WM_EXITSIZEMOVE if crate::debug() => {
                let (q, k) = (self.screen_point(p(0.0, 0.0)), self.scale_here());
                if k != self.k {
                    let side = |n: f32| (n * k / self.k) as i32;
                    let (w, h) = (side(self.size.0), side(self.size.1));
                    self.rescale(k, Rect::new(q.x, q.y, q.x + w, q.y + h));
                }
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                window_icon(self.hwnd, self.k);
                if theme::now() != self.theme {
                    ok(self.dress_again(self.k));
                }
                return both;
            }
            WM_ACTIVATE => {
                if w.0 & 0xFFFF == WA_INACTIVE as usize && self.menu() != Some(Menu::Ask) {
                    self.close_pop();
                    self.tip = None;
                }
                return both;
            }
            WM_CLOSE => self.leave(),
            WM_TIMER => match w.0 {
                T_LAND => ok(self.land()),
                T_LEAVE => self.drop_stage(),
                T_GONE => {
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_GONE) };
                    if let Some(end) = self.closing {
                        self.todo.push(After::Gone(end));
                    }
                }
                T_BLINK => {
                    let m = self.model();
                    let pop = self.pop.as_mut();
                    if pop.is_some_and(|p| matches!(p.step_blink(&m), Ok(true))) {
                        return done;
                    }
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_BLINK) };
                    if let Some(a) = self.pop.as_ref().and_then(|p| p.blinked()) {
                        self.act(a);
                    }
                }
                T_TIP => {
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_TIP) };
                    self.show_tip();
                }
                _ => return None,
            },
            MSG_FRAME => self.frame_tick(),
            // Windows shows its window layouts on this button, so it is not a normal one.
            WM_NCMOUSEMOVE => {
                let on = w.0 as u32 == HTMAXBUTTON;
                self.set_hover(on.then_some(Btn::Max));
                track_leave(self.hwnd, true);
                return both;
            }
            WM_NCMOUSELEAVE => {
                self.down = None;
                self.set_hover(None);
                return both;
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if w.0 as u32 == HTMAXBUTTON => {
                self.close_pop();
                self.down = Some(Btn::Max);
                self.dirt(BAR);
            }
            WM_NCLBUTTONUP if w.0 as u32 == HTMAXBUTTON => {
                if self.down.take() == Some(Btn::Max) {
                    self.press(Btn::Max, false);
                }
            }
            WM_NCLBUTTONDOWN => {
                self.close_pop();
                self.tip = None;
                if let Some(side) = side_of(w.0 as u32) {
                    self.start_size(side);
                    return done;
                }
                if w.0 as u32 == HTCAPTION {
                    self.let_go();
                }
                return both;
            }
            WM_MOUSELEAVE => self.set_hover(None),
            WM_MOUSEMOVE if self.sizing.is_some() => {}
            WM_LBUTTONUP | WM_CAPTURECHANGED if self.sizing.is_some() => self.end_size(true),
            WM_KEYDOWN if self.sizing.is_some() => {
                if VIRTUAL_KEY(w.0 as u16) == VK_ESCAPE {
                    self.end_size(false);
                }
            }
            _ => return None,
        }
        done
    }
}
