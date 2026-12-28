//! The windows, the capture session and all commands. Everything here is on one thread.
//!
//! Rule: menus, dialogs and drags run their own message loop, so they start from a posted
//! message and never while `with` holds the state.

mod corner;
mod film;
mod menus;
mod session;

use crate::capture::{self, Screen};
use crate::clock::{self, Clock};
use crate::cursor::{self, Cursors, Look, Shown};
use crate::files::{self, Settings};
use crate::geom::*;
use crate::gfx::{Gfx, ok};
use crate::hook;
use crate::markup;
use crate::menu::{self, Menu};
use crate::msg::*;
use crate::overlay::{Item, Overlay, Tool};
use crate::pointer::Pointers;
use crate::record::{self, News};
use crate::system::*;
use crate::theme;
use crate::thumb::{HAND_OVER_MS, LEAVE_MS, STAY_MS, Sky, Thumb};
use crate::worker::{self, Job, Order, Shot, What};
use crate::{ask, clipboard, debug, log, share, sheet};
use corner::{Panels, Then, drag_out, restart_stay, throw_away};
use film::Filming;
use menus::*;
use session::Session;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::OleInitialize;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// Only a second look: Windows reports each change of a panel at once.
const AVOID_MS: u32 = 80;
const WM_MOUSELEAVE: u32 = 0x02A3;

struct App {
    gfx: Gfx,
    set: Settings,
    main: HWND,
    ui: Overlay,
    /// The name of a toolbar button.
    tip: Option<markup::Tip>,
    cur: Cursors,
    session: Option<Session>,
    thumb: Option<Thumb>,
    sky: Sky,
    clock: Option<Clock>,
    panels: Option<Panels>,
    jobs: Sender<Order>,
    /// The recording that runs now.
    film: Option<Filming>,
    /// It helps with a question of Windows.
    card: Option<ask::Card>,
    icon: HICON,
    /// The size of the taskbar icon, if the taskbar is dark, and if a recording runs.
    icon_look: (i32, bool, bool),
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

/// Runs `f` on the state. Returns None when the state is in use, which happens only for
/// messages that Windows sends during our own calls; those need no answer from us.
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

/// Only in debug mode: captures can see the interface, unless the mode is "hidden".
fn visible() -> bool {
    debug() && std::env::var_os("CORNERSHOT_DEBUG").is_none_or(|v| v != "hidden")
}

fn window(class: PCWSTR, ex: WINDOW_EX_STYLE) -> Result<HWND> {
    unsafe {
        let h = CreateWindowExW(
            ex,
            class,
            w!("Cornershot"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        )?;
        if !visible() {
            // Our own interface is never part of a picture.
            if let Err(e) = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE) {
                log(&format!("window not hidden from captures: {e}"));
            }
        }
        Ok(h)
    }
}

/// A window for a menu. It takes clicks but never the focus.
pub fn menu_window() -> Result<HWND> {
    window(w!("CornershotWindow"), FLOAT)
}

const FLOAT: WINDOW_EX_STYLE = WINDOW_EX_STYLE(
    WS_EX_NOREDIRECTIONBITMAP.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0,
);

/// A window that the mouse goes through.
fn ghost_window() -> Result<HWND> {
    let ex = FLOAT | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    let h = window(w!("CornershotWindow"), ex)?;
    unsafe { SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)? };
    Ok(h)
}

pub fn run() -> Result<()> {
    unsafe {
        if std::env::args().any(|a| a == "--restart") {
            std::thread::sleep(std::time::Duration::from_millis(800));
        }
        let _one = CreateMutexW(
            None,
            true,
            if debug() {
                w!("Cornershot.Test")
            } else {
                w!("Cornershot.SingleInstance")
            },
        )?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        clock::urgent();
        clock::full_speed();
        OleInitialize(None)?;
        let class = w!("CornershotWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None)?.into(),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let main = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            w!("Cornershot"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            None,
            None,
        )?;
        let gfx = Gfx::new()?;
        menu::start(&gfx);
        let over = window(class, FLOAT)?;
        let tint = window(class, FLOAT | WS_EX_TRANSPARENT | WS_EX_LAYERED)?;
        SetLayeredWindowAttributes(tint, COLORREF(0), 255, LWA_ALPHA)?;
        let ui = Overlay::new(&gfx, over, tint)?;
        let sky = window(class, FLOAT | WS_EX_TRANSPARENT | WS_EX_LAYERED)?;
        SetLayeredWindowAttributes(sky, COLORREF(0), 255, LWA_ALPHA)?;
        let sky = Sky::new(&gfx, sky)?;
        let icon_look = icon_look(false);
        let icon = cursor::tray_icon(icon_look.0, icon_look.1, false);
        let scale = capture::screens().first().map_or(1.0, |s| s.scale);
        let jobs = worker::start(main);
        let set = Settings::load();
        theme::set_design(set.design);
        let app = App {
            cur: Cursors::new(&gfx, scale),
            gfx,
            set,
            main,
            ui,
            tip: None,
            session: None,
            thumb: None,
            sky,
            clock: None,
            panels: None,
            jobs,
            film: None,
            card: None,
            icon,
            icon_look,
        };
        app.tray(NIM_ADD, None);
        hook::set(&app.set.keys, app.set.print);
        let new = !app.set.welcomed;
        APP.with(|a| *a.borrow_mut() = Some(app));
        hook::start(main);
        if new {
            // A test copy must not change what opens at login.
            if from_store() || !debug() {
                at_login_by_default();
            }
            open_sheet(sheet::Page::Welcome);
        } else if ask::needed() {
            open_sheet(sheet::Page::Question);
        }

        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        with(|a| {
            a.tray(NIM_DELETE, None);
            a.finish_now();
        });
        Ok(())
    }
}

// ---------------------------------------------------------------- messages

fn point(l: LPARAM) -> Pt {
    pt(
        (l.0 & 0xFFFF) as i16 as i32,
        ((l.0 >> 16) & 0xFFFF) as i16 as i32,
    )
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let done = LRESULT(0);
    match msg {
        MSG_HOTKEY => {
            let clip = l.0 != 0;
            with(|a| match w.0 {
                3 => {
                    a.stop();
                    a.shoot(What::Screens, clip, Pointers::now(), false)
                }
                4 => a.begin(Tool::Area, false, clip),
                _ if a.film.is_some() => a.stop_film(),
                _ => a.begin(Tool::Area, true, clip),
            });
            return done;
        }
        MSG_KEY => {
            with(|a| a.key(w.0, l.0 != 0));
            return done;
        }
        MSG_SHOT => {
            let shot = unsafe { Box::from_raw(l.0 as *mut Shot) };
            with(|a| a.got(*shot));
            return done;
        }
        MSG_EDITED => {
            let c = unsafe { Box::from_raw(l.0 as *mut markup::Closed) };
            with(|a| a.edited(*c));
            return done;
        }
        MSG_CHANGED => {
            let c = unsafe { Box::from_raw(l.0 as *mut sheet::Change) };
            with(|a| a.changed(*c));
            return done;
        }
        MSG_ASK => {
            let at = unsafe { Box::from_raw(l.0 as *mut Option<Rect>) };
            with(|a| {
                a.card = None;
                if let Some(q) = *at {
                    match ghost_window().and_then(|h| ask::Card::open(&a.gfx, h, q)) {
                        Ok(c) => a.card = Some(c),
                        Err(e) => log(&format!("card: {e}")),
                    }
                }
            });
            return done;
        }
        MSG_FAILED | MSG_NOT_SAVED => {
            let text = if msg == MSG_FAILED {
                "Windows did not allow this capture."
            } else {
                "Could not save the file. Choose another folder in Options."
            };
            with(|a| a.tray(NIM_MODIFY, Some(text)));
            return done;
        }
        MSG_FILM => {
            let news = unsafe { Box::from_raw(l.0 as *mut News) };
            with(|a| a.film_news(*news));
            return done;
        }
        MSG_COPY_FILE => {
            let p = unsafe { Box::from_raw(l.0 as *mut PathBuf) };
            if let Err(e) = clipboard::copy_file(h, &p) {
                log(&format!("clipboard: {e}"));
                with(|a| a.tray(NIM_MODIFY, Some("Could not copy the file.")));
            }
            return done;
        }
        MSG_TRAY => {
            match l.0 as u32 {
                WM_LBUTTONUP if with(|a| a.film.is_some()) == Some(true) => {
                    with(|a| a.stop_film());
                }
                WM_RBUTTONUP | WM_LBUTTONUP => tray_menu(),
                _ => {}
            }
            return done;
        }
        MSG_OPTIONS => {
            options_menu(if w.0 == 1 { Item::Timer } else { Item::Options });
            return done;
        }
        MSG_THUMB_MENU => {
            thumb_menu();
            return done;
        }
        MSG_SHARE => {
            let p = unsafe { Box::from_raw(l.0 as *mut PathBuf) };
            // The share window needs a visible owner, so the hidden main window becomes
            // one pixel in the corner until the next capture.
            let s = capture::screen_at(mouse()).work;
            unsafe {
                let _ = SetWindowPos(
                    h,
                    None,
                    s.r - 1,
                    s.b - 1,
                    1,
                    1,
                    SWP_SHOWWINDOW | SWP_NOZORDER,
                );
                let _ = SetForegroundWindow(h);
            }
            if let Err(e) = share::share_window(h, &p) {
                log(&format!("share window: {e}"));
            }
            return done;
        }
        MSG_PANEL => {
            with(|a| a.check_thumb());
            return done;
        }
        MSG_FRAME => {
            with(|a| {
                a.show_pointer();
                if let Some(c) = &a.clock {
                    c.seen();
                    a.follow_drag();
                }
            });
            return done;
        }
        MSG_DRAG => {
            drag_out();
            return done;
        }
        WM_TIMER => {
            with(|a| match w.0 {
                T_COUNT => a.tick(),
                T_TIP => a.show_tip(),
                T_FILM => a.show_film(),
                T_LAND => {
                    let _ = unsafe { KillTimer(Some(h), T_LAND) };
                    if let Some(t) = a.thumb.as_mut().filter(|t| t.hwnd == h) {
                        let after_drag = t.lifted;
                        ok(t.land(&a.sky));
                        if after_drag {
                            restart_stay(a);
                        }
                    }
                }
                T_AVOID => a.check_thumb(),
                T_STAY => a.dismiss(None, Then::Nothing),
                T_LEAVE => {
                    let _ = unsafe { DestroyWindow(h) };
                    if a.thumb.as_ref().is_some_and(|t| t.hwnd == h) {
                        a.panels = None;
                        a.sky.hide();
                        a.thumb = None;
                    }
                }
                _ => {}
            });
            return done;
        }
        // The selection would be at a wrong place on the new display layout.
        WM_DISPLAYCHANGE => {
            with(|a| {
                if a.main == h {
                    menu::close();
                    a.stop();
                    a.fresh_icon();
                }
            });
            return done;
        }
        // Windows sends one of these for a new scale, theme or taskbar color. The default
        // answer would resize the window, but every window here gets its size from us.
        WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED => {
            with(|a| {
                if a.main == h {
                    a.fresh_icon();
                    a.fresh_bar();
                    menu::fresh();
                    a.fresh_film();
                }
            });
            return done;
        }
        m if m == taskbar_created() => {
            with(|a| (a.main == h).then(|| a.new_tray()));
            return done;
        }
        WM_ENDSESSION if w.0 != 0 => {
            with(|a| a.finish_now());
            return done;
        }
        WM_POWERBROADCAST if w.0 as u32 == PBT_APMSUSPEND => {
            // The clock of the recording does not run while the computer sleeps.
            with(|a| (a.main == h).then(|| a.stop_film()));
        }
        WM_NCHITTEST => {
            if let Some(Some(r)) = with(|a| a.film_hit(h, point(l))) {
                return LRESULT(r as isize);
            }
        }
        WM_ENTERSIZEMOVE | WM_EXITSIZEMOVE => {
            with(|a| a.film_moves(h, msg == WM_ENTERSIZEMOVE));
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_SETCURSOR => {
            let c = with(|a| (a.ui.hwnd == h).then(|| a.pointer())).flatten();
            unsafe { SetCursor(Some(c.unwrap_or_else(|| cursor::system(IDC_ARROW)))) };
            return LRESULT(1);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP => {
            with(|a| {
                let p = point(l);
                if h != a.ui.hwnd {
                    if a.thumb.as_ref().is_some_and(|t| t.hwnd == h) {
                        a.thumb_mouse(msg, p);
                    } else {
                        a.film_mouse(h, msg, p);
                    }
                    return;
                }
                let p = pt(p.x + a.ui.origin.x, p.y + a.ui.origin.y);
                match msg {
                    WM_MOUSEMOVE => a.mouse_move(p),
                    WM_LBUTTONDOWN => a.mouse_down(p),
                    WM_LBUTTONUP => a.mouse_up(p),
                    _ => {}
                }
            });
            return done;
        }
        WM_MOUSELEAVE => {
            with(|a| {
                a.film_mouse(h, msg, pt(-1, -1));
                if a.thumb
                    .as_ref()
                    .is_some_and(|t| t.hwnd == h && t.shot.is_some() && t.press.is_none())
                {
                    restart_stay(a);
                }
            });
            return done;
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, msg, w, l) }
}
