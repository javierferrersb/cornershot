//! The editors that open from the thumbnail: a window with the picture, one line of drawing
//! tools and text recognition, or a window with the video and the tools to cut it.
//!
//! - `mark`, `words`: the model, without Windows calls
//! - `paint`: draws the marks, for the screen and for the file
//! - `shell`: the window, the same for both
//! - `editor`: the picture in it; `draw`, `input` and `actions` are its three sides
//! - `film`: the video in it; `reel` is its model; `player`, `frames` and `strip` are its parts
//! - `crop`: the crop frame, for both
//! - `flight`, `sizing`: the way from the thumbnail, and a new size, on a clear stage
//! - `bar`, `pop`, `tip`, `glass`: the toolbar, the menus, the names and the material
//! - `parts`, `icons`: buttons and icons, also for the capture toolbar
//! - `tint`, `pipette`, `faces`: the color panel and the font list

mod actions;
mod bar;
mod crop;
mod cupertino;
mod draw;
mod editor;
mod faces;
mod film;
mod flight;
mod frames;
pub mod glass;
mod glow;
pub mod icons;
mod input;
mod mark;
mod ocr;
mod paint;
pub mod parts;
mod pipette;
mod player;
mod pop;
mod prefs;
mod reel;
mod shell;
mod sizing;
mod strip;
mod subject;
mod tint;
mod tip;
mod words;

use crate::capture::{self, Screen};
use crate::files;
use crate::geom::{Rect, pt};
use crate::gfx::{Gfx, ok};
use crate::image::Image;
use crate::msg::*;
use crate::record::cut::Order;
use crate::record::plan::Compression;
use crate::worker::{self, Shot};
use crate::{log, share};
use editor::Editor;
use film::Film;
use shell::{After, Window};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::{Arc, Once};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

pub use bar::HEIGHT;
pub use glass::{Glass, Shade, see_through};
pub use mark::{Bx, p};
pub use pop::{FADE_MS, Place};
pub use shell::{End, TIP_MS, window_icon};
pub use tip::Tip;

/// What a new editor needs.
pub struct Open<'a> {
    pub gfx: &'a Gfx,
    /// The window that gets MSG_EDITED.
    pub main: HWND,
    pub shot: Shot,
    /// The place of the thumbnail on the screen.
    pub from: Option<Rect>,
    /// Show the drawing tools, also if the last window closed without them.
    pub tools: bool,
    pub screen: Screen,
    /// For a video with changes.
    pub compression: Compression,
}

/// A finished edit.
pub struct Closed {
    pub shot: Shot,
    /// The new picture, if there is a change.
    pub image: Option<Arc<Image>>,
    /// The new video, which must replace the old one.
    pub film: Option<PathBuf>,
    /// A changed video that is not written yet. Only at the end of the program.
    pub order: Option<Order>,
    pub end: End,
}

thread_local! {
    static ALL: RefCell<Vec<Box<dyn Window>>> = const { RefCell::new(Vec::new()) };
    /// Menus that fade out. A timer of the main window of their editor would come too late
    /// if it closes, so each one has its own.
    static FADING: RefCell<Vec<pop::Pop>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` on the editor that owns the window. None if there is none, or if the state is
/// in use by a call of our own.
fn with<R>(h: HWND, f: impl FnOnce(&mut dyn Window) -> R) -> Option<R> {
    ALL.with(|a| {
        let mut a = a.try_borrow_mut().ok()?;
        a.iter_mut().find(|e| e.owns(h)).map(|e| f(e.as_mut()))
    })
}

/// Opens a window. The others stay open, and the new one leaves a part of them visible.
pub fn open(o: Open) -> Result<()> {
    ALL.with(|a| {
        let mut a = a.borrow_mut();
        let stay: Vec<Rect> = a
            .iter()
            .filter(|e| e.closing.is_none())
            .map(|e| e.rect())
            .collect();
        let e: Box<dyn Window> = if o.shot.film.is_some() {
            Box::new(Film::open(o, &stay)?)
        } else {
            Box::new(Editor::open(o, &stay)?)
        };
        a.push(e);
        Ok(())
    })
}

/// Ends all editors at once and gives back their pictures. For the end of the program.
pub fn finish_all() -> Vec<Closed> {
    let all = ALL.with(|a| std::mem::take(&mut *a.borrow_mut()));
    all.into_iter()
        .map(|mut e| {
            let end = e.closing.unwrap_or(End::Save);
            e.closed(end)
        })
        .collect()
}

// ---------------------------------------------------------------- windows

fn class() -> PCWSTR {
    static ONCE: Once = Once::new();
    let name = w!("CornershotEditor");
    ONCE.call_once(|| unsafe {
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: name,
            ..Default::default()
        };
        RegisterClassW(&wc);
    });
    name
}

fn create(
    ex: WINDOW_EX_STYLE,
    style: WINDOW_STYLE,
    name: &HSTRING,
    owner: Option<HWND>,
) -> Result<HWND> {
    let ex = ex | WS_EX_NOREDIRECTIONBITMAP;
    unsafe {
        CreateWindowExW(
            ex,
            class(),
            name,
            style,
            0,
            0,
            1,
            1,
            owner,
            None,
            None,
            None,
        )
    }
}

/// The window of an editor. Its style lets a person move it, resize it and find it in the
/// taskbar; all that is visible comes from us.
fn frame_window(name: &HSTRING) -> Result<HWND> {
    // Without a caption, Windows does not animate "Minimize" and "Maximize".
    let style = WS_OVERLAPPEDWINDOW;
    create(WS_EX_APPWINDOW, style, name, None)
}

/// A window without a place in the taskbar, for shadows, menus and names.
fn float(owner: Option<HWND>, ex: WINDOW_EX_STYLE) -> Result<HWND> {
    let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    create(ex, WS_POPUP, &HSTRING::new(), owner)
}

fn fade_pop(g: &Gfx, p: pop::Pop) {
    ok(p.close(g));
    unsafe { SetTimer(Some(p.hwnd), T_GONE, pop::FADE_MS, None) };
    FADING.with(|f| f.borrow_mut().push(p));
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        // The window is all content, without a frame of Windows.
        WM_NCCALCSIZE if w.0 != 0 => {
            // Windows puts the frame of a full window outside of the display.
            if unsafe { IsZoomed(h) }.as_bool() {
                let r = unsafe { &mut (*(l.0 as *mut NCCALCSIZE_PARAMS)).rgrc[0] };
                let mid = pt((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                let to = Rect::from(*r).clip(&capture::screen_at(mid).work);
                *r = RECT {
                    left: to.l,
                    top: to.t,
                    right: to.r,
                    bottom: to.b,
                };
            }
            return LRESULT(0);
        }
        WM_NCACTIVATE => return unsafe { DefWindowProcW(h, msg, w, LPARAM(-1)) },
        WM_NCPAINT => return LRESULT(0),
        WM_ERASEBKGND => return LRESULT(1),
        // The shadow of a menu covers buttons. It lets the mouse through, like a closed menu.
        WM_NCHITTEST
            if with(h, |e| {
                e.is_glass(h, pt(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32))
            }) != Some(true) =>
        {
            return LRESULT(HTTRANSPARENT as isize);
        }
        WM_MOUSEACTIVATE if with(h, |e| e.hwnd == h) != Some(true) => {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        MSG_WORDS => {
            let words = unsafe { Box::from_raw(l.0 as *mut Vec<ocr::Word>) };
            with(h, |e| {
                if let Some(e) = e.as_editor() {
                    e.got_words(w.0, *words);
                    e.refresh();
                }
            });
            return LRESULT(0);
        }
        MSG_SUBJECT => {
            let found = unsafe { Box::from_raw(l.0 as *mut Option<subject::Subject>) };
            with(h, |e| {
                if let Some(e) = e.as_editor() {
                    e.got_subject(w.0, *found);
                    e.refresh();
                }
            });
            return LRESULT(0);
        }
        MSG_STILL => {
            let img = unsafe { Box::from_raw(l.0 as *mut Image) };
            with(h, |e| {
                if let Some(e) = e.as_film() {
                    e.got_picture(w.0, &img);
                    e.refresh();
                }
            });
            return LRESULT(0);
        }
        MSG_CUT => {
            let made = unsafe { Box::from_raw(l.0 as *mut film::Made) };
            with(h, |e| {
                if let Some(e) = e.as_film() {
                    e.got_file(w.0, *made);
                    e.refresh();
                }
            });
            return LRESULT(0);
        }
        MSG_PLAYER => {
            with(h, |e| {
                if let Some(e) = e.as_film() {
                    e.news(w.0);
                    e.refresh();
                }
            });
            return LRESULT(0);
        }
        MSG_SHARE_FILE => {
            let file = unsafe { Box::from_raw(l.0 as *mut PathBuf) };
            ok(share::share_window(h, &file));
            return LRESULT(0);
        }
        WM_TIMER if w.0 == T_GONE => {
            let old = FADING.with(|f| {
                let mut f = f.borrow_mut();
                let i = f.iter().position(|p| p.hwnd == h)?;
                Some(f.remove(i))
            });
            if let Some(p) = old {
                let _ = unsafe { DestroyWindow(p.hwnd) };
                return LRESULT(0);
            }
        }
        _ => {}
    }
    // A click in a menu comes from the window of that menu, and the click can close it.
    let Some((r, todo, editor)) = with(h, |e| {
        let r = e.message(h, msg, w, l);
        (r, std::mem::take(&mut e.todo), e.hwnd)
    }) else {
        return unsafe { DefWindowProcW(h, msg, w, l) };
    };
    for a in todo {
        after(editor, a);
    }
    r.unwrap_or_else(|| unsafe { DefWindowProcW(h, msg, w, l) })
}

// ---------------------------------------------------------------- work outside of the state

/// Nothing here holds the state while a window of Windows is open.
fn after(h: HWND, a: After) {
    match a {
        After::Show(how) => {
            let _ = unsafe { ShowWindow(h, how) };
        }
        After::Share(subject) => share_file(h, subject),
        After::Gone(end) => {
            let e = ALL.with(|a| {
                let mut a = a.borrow_mut();
                let i = a.iter().position(|e| e.hwnd == h)?;
                Some(a.remove(i))
            });
            let Some(mut e) = e else { return };
            let b = Box::into_raw(Box::new(e.closed(end)));
            let l = LPARAM(b as isize);
            if unsafe { PostMessageW(Some(e.main), MSG_EDITED, WPARAM(0), l) }.is_err() {
                drop(unsafe { Box::from_raw(b) });
            }
        }
    }
}

/// Writes the picture as it is now, or only its subject, and gives it to the share window
/// of Windows.
fn share_file(h: HWND, subject: bool) {
    let get = |e: &mut dyn Window| {
        let e = e.as_editor()?;
        let cut = subject.then(|| e.cut_out()).flatten();
        Some((cut.unwrap_or_else(|| e.finished()), e.shot.clone()))
    };
    let Some(Some((img, shot))) = with(h, get) else {
        return;
    };
    let to = h.0 as isize;
    std::thread::spawn(move || {
        let name = shot.file.file_stem().unwrap_or_default().to_string_lossy();
        let file = files::free_path(&files::temp_dir(), &name, "png");
        let done = std::fs::File::create(&file)
            .map_err(|e| e.to_string())
            .and_then(|f| worker::write(&img, f, false));
        if let Err(e) = done {
            return log(&format!("file to share: {e}"));
        }
        let b = Box::into_raw(Box::new(file));
        let (h, l) = (HWND(to as _), LPARAM(b as isize));
        if unsafe { PostMessageW(Some(h), MSG_SHARE_FILE, WPARAM(0), l) }.is_err() {
            drop(unsafe { Box::from_raw(b) });
        }
    });
}
