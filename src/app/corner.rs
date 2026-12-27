//! After a capture: the thumbnail, its drags, and the way of the picture to its folder.

use super::*;
use crate::image::Image;
use crate::worker::Ready;
use windows::Win32::UI::Accessibility::*;

/// What happens after the file is in its folder.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Then {
    Nothing,
    View,
    Reveal,
    Share,
    /// Put the file on the clipboard.
    Copy,
}

/// Asks Windows to report each window that appears, moves or goes away. Many windows do,
/// so this is on only while a thumbnail is on the screen.
pub(super) struct Panels(HWINEVENTHOOK);

impl Panels {
    pub(super) fn watch() -> Panels {
        Panels(unsafe {
            SetWinEventHook(
                EVENT_OBJECT_CREATE,
                EVENT_OBJECT_UNCLOAKED,
                None,
                Some(on_window),
                0,
                0,
                WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
            )
        })
    }
}

impl Drop for Panels {
    fn drop(&mut self) {
        let _ = unsafe { UnhookWinEvent(self.0) };
    }
}

unsafe extern "system" fn on_window(
    _: HWINEVENTHOOK,
    event: u32,
    h: HWND,
    object: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let change = matches!(
        event,
        EVENT_OBJECT_SHOW
            | EVENT_OBJECT_HIDE
            | EVENT_OBJECT_LOCATIONCHANGE
            | EVENT_OBJECT_CLOAKED
            | EVENT_OBJECT_UNCLOAKED
    );
    if change && object == OBJID_WINDOW.0 && capture::is_panel(h) {
        // Posted, because this can arrive while the state is in use.
        with(|a| unsafe { PostMessageW(Some(a.main), MSG_PANEL, WPARAM(0), LPARAM(0)) });
    }
}

impl App {
    pub(super) fn save_dir(&self) -> PathBuf {
        self.set.save_dir.clone().unwrap_or_else(desktop)
    }

    /// Moves the picture to `dir` in the background.
    pub(super) fn deliver(&self, shot: Shot, dir: PathBuf, then: Then) {
        let main = self.main.0 as isize;
        std::thread::spawn(move || {
            let post = |m, l| unsafe {
                PostMessageW(Some(HWND(main as _)), m, WPARAM(0), LPARAM(l)).is_ok()
            };
            // The cleanup can delete the file while its window stays open for days.
            let there = shot.ready.wait() && (shot.file.exists() || write(&shot).is_ok());
            let r = if there {
                files::deliver(&shot.file, &dir).map_err(|e| e.to_string())
            } else {
                Err("the file could not be written".into())
            };
            match r {
                Ok(p) => match then {
                    Then::Nothing => {}
                    Then::View => shell_open(&p),
                    Then::Reveal => {
                        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                        if let Err(e) = share::reveal(&p) {
                            log(&format!("show in Explorer: {e}"));
                        }
                    }
                    Then::Share | Then::Copy => {
                        let m = match then {
                            Then::Copy => MSG_COPY_FILE,
                            _ => MSG_SHARE,
                        };
                        let b = Box::into_raw(Box::new(p));
                        if !post(m, b as isize) {
                            drop(unsafe { Box::from_raw(b) });
                        }
                    }
                },
                Err(e) => {
                    log(&format!("not saved in {}: {e}", dir.display()));
                    post(MSG_NOT_SAVED, 0);
                }
            }
        });
    }

    pub(super) fn finish_now(&mut self) {
        let mut all: Vec<Shot> = Vec::new();
        self.finish_film();
        all.extend(self.thumb.as_mut().and_then(|t| t.shot.take()));
        let mut orders = Vec::new();
        for c in markup::finish_all() {
            match (c.end, c.image, c.film) {
                (markup::End::Trash, ..) => {}
                (_, Some(img), _) => all.push(rewrite(c.shot, img)),
                (_, _, Some(film)) => all.push(replace(c.shot, film)),
                _ => match c.order {
                    Some(o) => orders.push((c.shot, o)),
                    None => all.push(c.shot),
                },
            }
        }
        let save = |shot: &Shot| {
            let ready = shot.ready.wait();
            let r = ready.then(|| files::deliver(&shot.file, &self.save_dir()))?;
            r.inspect_err(|e| log(&format!("not saved at exit: {e}")))
                .ok()
        };
        for shot in &all {
            save(shot);
        }
        // A cut takes time, and Windows can stop the program. So the whole video is safe first.
        for (shot, mut order) in orders {
            let Some(file) = save(&shot) else { continue };
            order.file = file.clone();
            if let Ok(new) = order.run(&Default::default(), &Default::default())
                && let Err(e) = files::replace(&new, &file)
            {
                log(&format!("cut not saved at exit: {e}"));
            }
        }
    }

    pub(super) fn got(&mut self, shot: Shot) {
        if shot.clip && shot.film.is_some() {
            // The clipboard holds only the place of a file, so a video needs its folder.
            return self.deliver(shot, self.save_dir(), Then::Copy);
        }
        if shot.clip {
            if shot.first
                && let Err(e) = clipboard::copy(self.main, &shot.img)
            {
                log(&format!("clipboard: {e}"));
                self.tray(NIM_MODIFY, Some("Could not copy the screenshot."));
            }
            return throw_away(shot);
        }
        if !self.set.thumbnail || !shot.first {
            return self.deliver(shot, self.save_dir(), Then::Nothing);
        }
        // A new picture sends the old one to its folder at once.
        if let Some(old) = self.thumb.take() {
            if let Some(s) = old.shot.clone() {
                self.deliver(s, self.save_dir(), Then::Nothing);
            }
            self.sky.hide();
            let _ = unsafe { DestroyWindow(old.hwnd) };
        }
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let screen = capture::screen_at(pt(p.x, p.y));
        self.show_thumb(shot, &screen, true);
    }

    pub(super) fn show_thumb(&mut self, shot: Shot, screen: &Screen, slide: bool) {
        let made = window(w!("CornershotWindow"), FLOAT).and_then(|h| {
            Thumb::new(&self.gfx, h, shot.clone(), screen, slide).inspect_err(|_| {
                let _ = unsafe { DestroyWindow(h) };
            })
        });
        match made {
            Ok(t) => {
                unsafe {
                    SetTimer(Some(t.hwnd), T_STAY, STAY_MS, None);
                    SetTimer(Some(t.hwnd), T_AVOID, AVOID_MS, None);
                }
                self.thumb = Some(t);
                ok(self.sky.show());
                if self.panels.is_none() {
                    self.panels = Some(Panels::watch());
                }
            }
            Err(e) => {
                self.deliver(shot, self.save_dir(), Then::Nothing);
                ok(Err(e));
            }
        }
    }

    /// Keeps the thumbnail visible: away from notifications, and at the right size and
    /// place after a change of the displays or their scale.
    pub(super) fn check_thumb(&mut self) {
        let Some(t) = &mut self.thumb else { return };
        if t.shot.is_none() || t.busy() {
            return;
        }
        let r = t.screen.rect;
        let s = capture::screen_at(pt((r.l + r.r) / 2, (r.t + r.b) / 2));
        if s == t.screen {
            match t.avoid(&self.gfx, &mut self.sky) {
                Ok(Some(ms)) => unsafe {
                    SetTimer(Some(t.hwnd), T_LAND, ms + 20, None);
                },
                r => ok(r.map(|_| ())),
            }
            return;
        }
        if let Some(old) = self.thumb.take() {
            self.sky.hide();
            if let Some(shot) = old.shot.clone() {
                self.show_thumb(shot, &s, false);
            }
            let _ = unsafe { DestroyWindow(old.hwnd) };
        }
    }

    /// Saves the picture in `dir` (None = the chosen folder) and slides the thumbnail away.
    pub(super) fn dismiss(&mut self, dir: Option<PathBuf>, then: Then) {
        if let Some(s) = self.slide_away() {
            self.deliver(s, dir.unwrap_or_else(|| self.save_dir()), then);
        }
    }

    /// Slides the thumbnail away and gives back its picture.
    pub(super) fn slide_away(&mut self) -> Option<Shot> {
        let t = self.thumb.as_mut()?;
        ok(t.land(&self.sky));
        let shot = t.shot.take();
        unsafe {
            let _ = KillTimer(Some(t.hwnd), T_STAY);
            SetTimer(Some(t.hwnd), T_LEAVE, LEAVE_MS, None);
        }
        ok(t.leave(&self.gfx));
        shot
    }

    /// Opens the editor. It starts at the thumbnail and covers it, so the thumbnail goes
    /// without its own movement.
    pub(super) fn edit(&mut self, tools: bool) {
        let Some(t) = self.thumb.as_mut() else { return };
        ok(t.land(&self.sky));
        let Some(shot) = t.shot.take() else { return };
        let made = markup::open(markup::Open {
            gfx: &self.gfx,
            main: self.main,
            shot: shot.clone(),
            from: Some(t.picture_rect()),
            tools,
            screen: t.screen,
            compression: self.set.compression,
        });
        ok(t.hand_over(&self.gfx));
        unsafe {
            let _ = KillTimer(Some(t.hwnd), T_STAY);
            SetTimer(Some(t.hwnd), T_LEAVE, HAND_OVER_MS, None);
        }
        if let Err(e) = made {
            // Some editions of Windows have no player for us. Another app can show the video.
            let then = match shot.film {
                Some(_) => Then::View,
                None => Then::Nothing,
            };
            self.deliver(shot, self.save_dir(), then);
            ok(Err(e));
        }
    }

    /// An editor closed: writes the new picture if there is one, then saves the file.
    pub(super) fn edited(&self, c: markup::Closed) {
        if c.end == markup::End::Trash {
            return throw_away(c.shot);
        }
        let shot = match (c.image, c.film) {
            (Some(img), _) => rewrite(c.shot, img),
            (_, Some(film)) => replace(c.shot, film),
            _ => c.shot,
        };
        self.deliver(shot, self.save_dir(), Then::Nothing);
    }

    pub(super) fn thumb_mouse(&mut self, msg: u32, p: Pt) {
        let main = self.main;
        let Some(t) = &mut self.thumb else { return };
        if t.shot.is_none() {
            return;
        }
        match msg {
            WM_LBUTTONDOWN if t.on_card(p) => {
                ok(t.land(&self.sky));
                t.press = Some(p);
                t.swipe = false;
                unsafe { SetCapture(t.hwnd) };
            }
            WM_MOUSEMOVE => {
                if !t.hover {
                    t.hover = true;
                    let mut e = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: t.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut e);
                        let _ = KillTimer(Some(t.hwnd), T_STAY);
                    }
                }
                let Some(from) = t.press else { return };
                let (dx, dy) = (p.x - from.x, p.y - from.y);
                let slack = (6.0 * t.scale) as i32;
                if t.swipe {
                    ok(t.follow(dx));
                } else if dx.abs().max(dy.abs()) > slack {
                    // Towards the edge is a swipe; every other direction takes the file along.
                    if dx > 0 && dx > dy.abs() * 2 {
                        t.swipe = true;
                    } else {
                        let _ = unsafe { ReleaseCapture() };
                        let _ = unsafe { PostMessageW(Some(main), MSG_DRAG, WPARAM(0), LPARAM(0)) };
                    }
                }
            }
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                let Some(from) = t.press.take() else { return };
                if t.swipe {
                    t.swipe = false;
                    if (p.x - from.x) as f32 > t.size.0 * 0.25 {
                        self.dismiss(None, Then::Nothing);
                    } else {
                        ok(t.settle(&self.gfx));
                    }
                } else if t.on_card(p) {
                    self.edit(false);
                }
            }
            WM_RBUTTONUP if t.on_card(p) => self.post(MSG_THUMB_MENU),
            _ => {}
        }
    }

    pub(super) fn follow_drag(&mut self) {
        if let Some(t) = self.thumb.as_mut().filter(|t| t.lifted) {
            ok(t.follow_pointer(&self.sky, mouse()));
        }
    }
}

pub(super) fn throw_away(shot: Shot) {
    std::thread::spawn(move || {
        shot.ready.wait();
        let _ = std::fs::remove_file(&shot.file);
    });
}

fn write(s: &Shot) -> std::result::Result<(), String> {
    if s.film.is_some() {
        return Err("the video is gone".into());
    }
    let f = std::fs::File::create(&s.file).map_err(|e| e.to_string())?;
    worker::write(&s.img, f, s.hdr)
}

/// Writes a changed picture in the background. The new file has nothing of the old one.
fn rewrite(old: Shot, img: std::sync::Arc<Image>) -> Shot {
    let new = Shot {
        opaque: img.opaque(),
        img,
        ready: Ready::default(),
        ..old.clone()
    };
    let job = new.clone();
    std::thread::spawn(move || {
        old.ready.wait();
        let done = write(&job);
        if let Err(e) = &done {
            log(&format!("edited png: {e}"));
        }
        job.ready.set(done.is_ok());
    });
    new
}

/// Puts a changed video in the place of the old one, in the background.
fn replace(old: Shot, new: PathBuf) -> Shot {
    let shot = Shot {
        ready: Ready::default(),
        ..old.clone()
    };
    let job = shot.clone();
    std::thread::spawn(move || {
        if let Err(e) = files::replace(&new, &job.file) {
            log(&format!("changed video: {e}"));
        }
        // Without success, the old video is still there.
        job.ready.set(old.ready.wait());
    });
    shot
}

pub(super) fn restart_stay(a: &mut App) {
    if let Some(t) = &mut a.thumb {
        t.hover = false;
        t.press = None;
        unsafe { SetTimer(Some(t.hwnd), T_STAY, STAY_MS, None) };
    }
}

pub(super) fn drag_out() {
    let Some(Some((hwnd, shot))) = with(|a| {
        let t = a.thumb.as_ref()?;
        Some((t.hwnd, t.shot.clone()?))
    }) else {
        return;
    };
    // The file is normally complete before a hand can reach the thumbnail.
    let dropped = shot.ready.wait() && {
        with(|a| a.thumb.as_mut().map(|t| ok(t.lift(&mut a.sky))));
        with(|a| a.clock = Some(Clock::start(a.main, MSG_FRAME)));
        share::drag_file(&shot.file).unwrap_or_else(|e| {
            log(&format!("drag: {e}"));
            false
        })
    };
    with(|a| {
        a.clock = None;
        let Some(t) = a.thumb.as_mut().filter(|t| t.hwnd == hwnd) else {
            return;
        };
        if dropped {
            // The other app has the picture now, so it does not go to the folder too.
            t.shot = None;
            a.sky.hide();
            let _ = unsafe { DestroyWindow(hwnd) };
            a.thumb = None;
            a.panels = None;
        } else {
            match t.go_home(&a.gfx, &a.sky) {
                Ok(ms) => unsafe {
                    SetTimer(Some(hwnd), T_LAND, ms + 20, None);
                },
                Err(e) => ok(Err(e)),
            }
        }
    });
}
