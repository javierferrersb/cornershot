//! The welcome window and the settings window. Both are one window with a page.

mod pages;
mod paint;

use crate::ask;
use crate::capture;
use crate::geom::Pt;
use crate::gfx::*;
use crate::hook;
use crate::keys::{self, PrintKey, Shortcut, Shortcuts};
use crate::markup::{glass::*, window_icon};
use crate::msg::*;
use crate::system;
use crate::theme::{self, Design, Edge};
use pages::*;
use std::cell::RefCell;
use std::sync::Once;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub use pages::Page;

/// A new setting, for the owner of the settings.
pub enum Change {
    Keys(Shortcuts),
    Print(PrintKey),
    Theme(Design),
}

const WM_MOUSELEAVE: u32 = 0x02A3;

struct Sheet {
    hwnd: HWND,
    main: HWND,
    g: Gfx,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    glass: Glass,
    pic: Picture,
    k: f32,
    model: Model,
    page: Laid,
    hover: Option<Act>,
    press: Option<Act>,
    /// The part that Enter uses, after the Tab key.
    focus: Option<Act>,
}

thread_local! {
    static SHEET: RefCell<Option<Sheet>> = const { RefCell::new(None) };
}

/// None if there is no window, or if the state is in use by a call of our own.
fn with<R>(f: impl FnOnce(&mut Sheet) -> R) -> Option<R> {
    SHEET.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Opens the window, or shows another page in the open one.
pub fn open(g: &Gfx, main: HWND, page: Page, keys: Shortcuts, print: PrintKey) -> Result<()> {
    let again = with(|s| {
        s.go(page);
        s.hwnd
    });
    let hwnd = match again {
        Some(h) => h,
        None => {
            let model = Model::new(page, keys, print, system::at_login(), theme::design());
            let s = Sheet::new(g, main, model)?;
            let h = s.hwnd;
            SHEET.with(|a| *a.borrow_mut() = Some(s));
            h
        }
    };
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        // Windows does not always give us the focus. The window goes to the top in any case.
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        for place in [HWND_TOPMOST, HWND_NOTOPMOST] {
            let _ = SetWindowPos(hwnd, Some(place), 0, 0, 0, 0, how);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

fn close() {
    hook::record(None);
    let old = SHEET.with(|s| s.borrow_mut().take());
    if let Some(s) = old {
        let _ = unsafe { DestroyWindow(s.hwnd) };
    }
}

fn class() -> PCWSTR {
    static ONCE: Once = Once::new();
    let name = w!("CornershotSheet");
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
    name
}

impl Sheet {
    fn new(g: &Gfx, main: HWND, model: Model) -> Result<Sheet> {
        let s = capture::screen_at(system::mouse());
        let (k, page) = (s.scale, pages::lay(&model));
        let (w, h) = ((page.w * k).round() as i32, (page.h * k).round() as i32);
        let at = (
            s.work.l + (s.work.w() - w) / 2,
            s.work.t + (s.work.h() - h) / 2,
        );
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_NOREDIRECTIONBITMAP,
                class(),
                w!("Cornershot"),
                WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX,
                at.0,
                at.1,
                w,
                h,
                None,
                None,
                None,
                None,
            )?
        };
        // Windows draws the round corners, the edge and the shadow.
        unsafe {
            let round = DWMWCP_ROUND.0;
            let a = DWMWA_WINDOW_CORNER_PREFERENCE;
            let _ = DwmSetWindowAttribute(hwnd, a, &round as *const _ as _, 4);
            let one = MARGINS {
                cyTopHeight: 1,
                ..Default::default()
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &one);
            // The window gets its size without a frame only after this.
            let how = SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, how);
        }
        window_icon(hwnd, k);
        see_through(hwnd);
        let (target, root) = g.attach(hwnd)?;
        let c = theme::now();
        let glass = Glass::new(g, 0.0, c.pane, Edge::NONE)?;
        let pic = g.picture(w as f32, h as f32)?;
        root.Children()?.InsertAtTop(&glass.root)?;
        root.Children()?.InsertAtTop(&pic.sprite)?;
        glass.size(w as f32, h as f32)?;
        let s = Sheet {
            hwnd,
            main,
            g: g.clone(),
            _target: target,
            root,
            glass,
            pic,
            k,
            model,
            page,
            hover: None,
            press: None,
            focus: None,
        };
        s.dress();
        s.paint();
        Ok(s)
    }

    /// The edge that Windows draws has a dark and a light look.
    fn dress(&self) {
        let dark = BOOL::from(system::dark_mode());
        let a = DWMWA_USE_IMMERSIVE_DARK_MODE;
        let _ = unsafe { DwmSetWindowAttribute(self.hwnd, a, &dark as *const _ as _, 4) };
    }

    fn paint(&self) {
        let look = paint::Look {
            hover: self.hover,
            down: self.press.is_some() && self.press == self.hover,
            focus: self.focus,
        };
        let c = theme::now();
        ok(self
            .pic
            .draw(|p| paint::page(p, &self.page, self.k, &c, &look)));
    }

    fn fresh(&mut self) {
        self.page = pages::lay(&self.model);
        self.paint();
    }

    /// After a change of the scale or of the look of Windows.
    fn dress_again(&mut self, k: f32) -> Result<()> {
        self.k = k;
        self.dress();
        let (w, h) = ((self.page.w * k).round(), (self.page.h * k).round());
        self.pic.resize(w, h)?;
        let glass = Glass::new(&self.g, 0.0, theme::now().pane, Edge::NONE)?;
        glass.size(w, h)?;
        self.root.Children()?.Remove(&self.glass.root)?;
        self.root.Children()?.InsertAtBottom(&glass.root)?;
        self.glass = glass;
        self.paint();
        Ok(())
    }

    fn go(&mut self, page: Page) {
        self.record(None);
        self.model.page = page;
        self.focus = None;
        let old = (self.page.w, self.page.h);
        self.page = pages::lay(&self.model);
        let new = (self.page.w, self.page.h);
        if old == new {
            return self.paint();
        }
        let (w, h) = ((new.0 * self.k).round(), (new.1 * self.k).round());
        let mut r = RECT::default();
        unsafe {
            let _ = GetWindowRect(self.hwnd, &mut r);
            let how = SWP_NOZORDER | SWP_NOACTIVATE;
            let l = (r.left + r.right - w as i32) / 2;
            let t = (r.top + r.bottom - h as i32) / 2;
            let _ = SetWindowPos(self.hwnd, None, l, t, w as i32, h as i32, how);
        }
        ok(self.dress_again(self.k));
    }

    /// Waits for the keys of a new shortcut.
    fn record(&mut self, which: Option<usize>) {
        self.model.record = which;
        self.model.held = Shortcut::default();
        self.model.note = None;
        hook::record(which.map(|_| self.hwnd));
    }

    fn tell(&self, c: Change) {
        let b = Box::into_raw(Box::new(c));
        let l = LPARAM(b as isize);
        if unsafe { PostMessageW(Some(self.main), MSG_CHANGED, WPARAM(0), l) }.is_err() {
            drop(unsafe { Box::from_raw(b) });
        }
    }

    fn pressed(&mut self, s: Shortcut) {
        let Some(i) = self.model.record else { return };
        if s.key == 0 {
            self.model.held = s;
            return self.fresh();
        }
        if s.pack() == VK_ESCAPE.0 as u32 {
            self.record(None);
            return self.fresh();
        }
        let same = (0..3).find(|n| *n != i && self.model.keys[*n] == s);
        let note = match (s.problem(), same) {
            (Some(p), _) => Some(p.to_string()),
            (_, Some(n)) => Some(format!("“{}” has this shortcut.", keys::NAMES[n])),
            _ => None,
        };
        if note.is_some() {
            self.model.note = note;
        } else {
            self.model.keys[i] = s;
            self.record(None);
            self.tell(Change::Keys(self.model.keys));
        }
        self.fresh();
    }

    /// Returns true if the window must close.
    fn act(&mut self, a: Act) -> bool {
        // Each click ends the wait for a shortcut; a second click on the same row too.
        let was = self.model.record;
        self.record(None);
        match a {
            // The question of Windows does not come without a warning.
            Act::Close if self.model.page != Page::Question && ask::needed() => {
                self.go(Page::Question);
            }
            Act::Close => return true,
            Act::Ask => {
                ask::for_captures(self.main);
                return true;
            }
            Act::Go(p) => self.go(p),
            Act::Record(i) if was != Some(i) => self.record(Some(i)),
            Act::Record(_) => {}
            Act::Print(p) => {
                self.model.print = p;
                self.tell(Change::Print(p));
            }
            Act::Login => {
                system::set_at_login(!self.model.login);
                self.model.login = system::at_login();
            }
            Act::Theme(d) => {
                // The new look comes with a message to all windows.
                self.model.design = d;
                self.tell(Change::Theme(d));
            }
            Act::Usual => {
                self.model.keys = keys::USUAL;
                self.tell(Change::Keys(keys::USUAL));
            }
            Act::Link(to) => {
                std::thread::spawn(move || system::shell_open(std::path::Path::new(to)));
            }
        }
        self.fresh();
        false
    }

    fn hit(&self, q: Pt) -> Option<Act> {
        self.page.hit(q.x as f32 / self.k, q.y as f32 / self.k)
    }

    fn message(&mut self, msg: u32, w: WPARAM, l: LPARAM) -> Answer {
        let at = Pt {
            x: l.0 as i16 as i32,
            y: (l.0 >> 16) as i16 as i32,
        };
        let done = Answer::Done(LRESULT(0));
        match msg {
            WM_NCHITTEST => {
                let mut p = POINT { x: at.x, y: at.y };
                let _ = unsafe { ScreenToClient(self.hwnd, &mut p) };
                let bar = (p.y as f32) < BAR * self.k;
                let free = bar && self.hit(Pt { x: p.x, y: p.y }).is_none();
                Answer::Done(LRESULT(if free { HTCAPTION } else { HTCLIENT } as isize))
            }
            WM_MOUSEMOVE => {
                let hover = self.hit(at);
                if hover != self.hover {
                    self.hover = hover;
                    self.paint();
                    let mut t = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut t) };
                }
                done
            }
            WM_MOUSELEAVE => {
                self.hover = None;
                self.paint();
                done
            }
            WM_LBUTTONDOWN => {
                self.press = self.hit(at);
                self.focus = None;
                if self.press.is_none() && self.model.record.is_some() {
                    self.record(None);
                    self.fresh();
                } else {
                    self.paint();
                }
                done
            }
            WM_LBUTTONUP => {
                let a = self.press.take().filter(|a| self.hit(at) == Some(*a));
                match a {
                    Some(a) if self.act(a) => return Answer::Close,
                    Some(_) => {}
                    None => self.paint(),
                }
                done
            }
            WM_KEYDOWN => {
                let all = self.page.acts();
                match VIRTUAL_KEY(w.0 as u16) {
                    VK_ESCAPE => return Answer::Close,
                    VK_TAB => {
                        let n = all.len();
                        let now = all.iter().position(|a| Some(*a) == self.focus);
                        let next = match (now, hook::down(VK_SHIFT)) {
                            (Some(i), true) => (i + n - 1) % n,
                            (Some(i), false) => (i + 1) % n,
                            (None, true) => n - 1,
                            (None, false) => 0,
                        };
                        self.focus = all.get(next).copied();
                        self.paint();
                    }
                    k @ (VK_RETURN | VK_SPACE) => {
                        let usual = (k == VK_RETURN).then_some(self.page.main).flatten();
                        if let Some(a) = self.focus.or(usual)
                            && self.act(a)
                        {
                            return Answer::Close;
                        }
                    }
                    _ => {}
                }
                done
            }
            MSG_PRESSED => {
                self.pressed(Shortcut::unpack(w.0 as u32));
                done
            }
            WM_ACTIVATE if w.0 & 0xFFFF == WA_INACTIVE as usize => {
                if self.model.record.is_some() {
                    self.record(None);
                    self.fresh();
                }
                Answer::Usual
            }
            WM_ACTIVATE => {
                // Task Manager or the tray menu can change this while the window is open.
                self.model.login = system::at_login();
                self.fresh();
                Answer::Usual
            }
            WM_DPICHANGED => {
                let r = unsafe { *(l.0 as *const RECT) };
                let mid = Pt {
                    x: (r.left + r.right) / 2,
                    y: (r.top + r.bottom) / 2,
                };
                let k = capture::screen_at(mid).scale;
                let (w, h) = ((self.page.w * k).round(), (self.page.h * k).round());
                let how = SWP_NOZORDER | SWP_NOACTIVATE;
                let at = (r.left, r.top);
                unsafe {
                    let _ = SetWindowPos(self.hwnd, None, at.0, at.1, w as i32, h as i32, how);
                }
                ok(self.dress_again(k));
                done
            }
            WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DWMCOLORIZATIONCOLORCHANGED => {
                ok(self.dress_again(self.k));
                done
            }
            _ => Answer::Usual,
        }
    }
}

enum Answer {
    Done(LRESULT),
    Close,
    /// The answer of Windows.
    Usual,
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // The window is all content, without a frame of Windows.
        WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => unsafe {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            return LRESULT(1);
        },
        WM_CLOSE => {
            close();
            return LRESULT(0);
        }
        _ => {}
    }
    match with(|s| (s.hwnd == h).then(|| s.message(msg, w, l))).flatten() {
        Some(Answer::Done(r)) => r,
        Some(Answer::Close) => {
            close();
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}
