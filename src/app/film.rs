//! A recording that runs: the small window with the time and the stop button, the frame
//! around an area, and the way of the video to the thumbnail.

use super::*;
use crate::gfx::*;
use crate::markup::{Bx, Glass, parts::plate, see_through};
use crate::record::{Film, Order, Recorder, Source, Warm, plan::time_text};
use crate::theme::Colors;
use crate::worker::Ready;
use windows::UI::Composition::ContainerVisual;
use windows::UI::Composition::Desktop::DesktopWindowTarget;

const RED: Rgba = [0.93, 0.22, 0.2, 1.0];
// In points.
const HIGH: f32 = 38.0;
const TIME: f32 = 30.0;
const STOP: f32 = 68.0;
const SIZE: f32 = 13.0;
/// The distance to the lower edge of the work area.
const LIFT: f32 = 24.0;

pub(super) struct Filming {
    recorder: Recorder,
    file: PathBuf,
    clip: bool,
    /// When the first picture came.
    from: Option<Instant>,
    /// The length, after the stop.
    long: Option<u64>,
    pill: Option<Pill>,
    edge: Option<Edge>,
}

impl App {
    pub(super) fn record(&mut self, what: What, clip: bool, warm: Option<Warm>) {
        if self.film.is_some() {
            return;
        }
        let (source, place) = match what {
            What::Area(r) => (Source::Area(r), r),
            What::Screen(r) => (Source::Screen(r), r),
            What::Window(h, _) => {
                let w = HWND(h as _);
                if capture::is_desktop(w) {
                    let r = capture::screen_at(mouse()).rect;
                    (Source::Screen(r), r)
                } else {
                    (Source::Window(h), capture::frame(w))
                }
            }
            What::Screens => {
                let r = capture::screen_at(mouse()).rect;
                (Source::Screen(r), r)
            }
        };
        let window = matches!(source, Source::Window(_));
        log("record: start");
        let s = &self.set;
        let name = files::film_name(&files::Stamp::now());
        let file = files::free_path(&files::temp_dir(), &name, "mp4");
        let order = Order {
            source,
            pointer: s.pointer,
            computer: s.computer_sound && !window,
            app: s.app_sound && window,
            microphone: s.microphone,
            fps: s.fps,
            compression: s.compression,
            file: file.clone(),
        };
        let main = self.main.0 as isize;
        let recorder = Recorder::start(order, warm, move |news| {
            let p = Box::into_raw(Box::new(news));
            let to = Some(HWND(main as _));
            if unsafe { PostMessageW(to, MSG_FILM, WPARAM(0), LPARAM(p as isize)) }.is_err() {
                drop(unsafe { Box::from_raw(p) });
            }
        });
        let screen = capture::screen_at(place.mid());
        // Without its small window, the taskbar icon still stops a recording.
        let pill = Pill::open(&self.gfx, &screen).inspect_err(|e| ok(Err(e.clone())));
        let edge =
            matches!(what, What::Area(_)).then(|| Edge::open(&self.gfx, place, screen.scale));
        self.film = Some(Filming {
            recorder,
            file,
            clip,
            from: None,
            long: None,
            pill: pill.ok(),
            edge: edge.and_then(|e| e.inspect_err(|e| ok(Err(e.clone()))).ok()),
        });
        self.fresh_icon();
        unsafe { SetTimer(Some(self.main), T_FILM, 200, None) };
    }

    pub(super) fn stop_film(&mut self) {
        if let Some(f) = &mut self.film {
            f.recorder.stop();
            f.long.get_or_insert(f.from.map_or(0, seconds));
            f.pill = None;
            f.edge = None;
        }
    }

    /// At the end of the program: waits for the file and saves it.
    pub(super) fn finish_film(&mut self) {
        let Some(f) = self.film.take() else { return };
        f.recorder.finish();
        if f.file.exists()
            && let Err(e) = files::deliver(&f.file, &self.save_dir())
        {
            log(&format!("video not saved at exit: {e}"));
        }
    }

    pub(super) fn film_news(&mut self, news: News) {
        match news {
            News::Started => {
                if let Some(f) = &mut self.film {
                    f.from = Some(Instant::now());
                }
                self.show_film();
            }
            News::NoMicrophone => {
                let text = "Windows gives no sound from a microphone. The recording goes on.";
                self.tray(NIM_MODIFY, Some(text));
            }
            News::Done(r) => {
                let Some(f) = self.film.take() else { return };
                let _ = unsafe { KillTimer(Some(self.main), T_FILM) };
                self.fresh_icon();
                match r {
                    Ok(film) => self.got_film(f, film),
                    Err(e) => {
                        log(&format!("recording: {e}"));
                        let text = if e.contains("Media Feature Pack") {
                            "A recording needs the Media Feature Pack of Windows."
                        } else {
                            "Windows did not allow this recording."
                        };
                        self.tray(NIM_MODIFY, Some(text));
                    }
                }
            }
        }
    }

    fn got_film(&mut self, f: Filming, film: Film) {
        let ready = Ready::default();
        ready.set(true);
        let long = f.long.unwrap_or_else(|| f.from.map_or(0, seconds));
        self.got(Shot {
            opaque: film.picture.opaque(),
            img: std::sync::Arc::new(film.picture),
            file: f.file,
            ready,
            clip: f.clip || self.set.to_clipboard,
            first: true,
            hdr: false,
            film: Some(long.max(1)),
        });
    }

    /// Shows the new time, a few times each second. Also follows the displays.
    pub(super) fn show_film(&mut self) {
        let Some(f) = &mut self.film else { return };
        let Some(p) = &mut f.pill else { return };
        let time = time_text(f.from.map_or(0, |t| t.elapsed().as_secs()));
        ok(p.show(&self.gfx, &time, f.from.is_some()));
        let s = capture::screen_at(p.rect().mid());
        if !p.moving && (s.scale != p.k || p.rect().keep_in(&s.rect) != p.rect()) {
            ok(p.renew(&self.gfx, s.scale, &s.rect));
        }
    }

    /// After a change of the look of Windows.
    pub(super) fn fresh_film(&mut self) {
        if let Some(p) = self.film.as_mut().and_then(|f| f.pill.as_mut())
            && p.c != theme::now()
        {
            let all = capture::desktop_bounds();
            ok(p.renew(&self.gfx, p.k, &all));
        }
    }

    fn pill(&mut self, h: HWND) -> Option<&mut Pill> {
        let p = self.film.as_mut()?.pill.as_mut()?;
        (p.hwnd == h).then_some(p)
    }

    /// All but the stop button moves the small window. `at` is on the screen.
    pub(super) fn film_hit(&mut self, h: HWND, at: Pt) -> Option<u32> {
        let p = self.pill(h)?;
        let r = p.rect();
        let on = p.on_stop(pt(at.x - r.l, at.y - r.t));
        Some(if on || p.down { HTCLIENT } else { HTCAPTION })
    }
    pub(super) fn film_moves(&mut self, h: HWND, on: bool) {
        if let Some(p) = self.pill(h) {
            p.moving = on;
        }
    }

    /// The mouse on the stop button, in pixels of the window.
    pub(super) fn film_mouse(&mut self, h: HWND, msg: u32, at: Pt) {
        let Some(p) = self.pill(h) else { return };
        let on = p.on_stop(at);
        let old = (p.hot, p.down);
        match msg {
            WM_MOUSEMOVE => {
                if !p.hot {
                    let mut e = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    let _ = unsafe { TrackMouseEvent(&mut e) };
                }
                p.hot = on;
            }
            WM_LBUTTONDOWN if on => {
                p.down = true;
                unsafe { SetCapture(h) };
            }
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                if std::mem::take(&mut p.down) && on {
                    return self.stop_film();
                }
            }
            WM_MOUSELEAVE => p.hot = false,
            _ => {}
        }
        if old != (p.hot, p.down) {
            ok(p.paint());
        }
    }
}

fn seconds(from: Instant) -> u64 {
    from.elapsed().as_secs_f32().round() as u64
}

/// The small window with the time and the stop button.
struct Pill {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    face: Option<(Glass, Picture)>,
    k: f32,
    c: Colors,
    /// The width in points. It grows after one hour.
    wide: f32,
    time: String,
    /// The recording has its first picture.
    live: bool,
    hot: bool,
    down: bool,
    moving: bool,
}

impl Drop for Pill {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Pill {
    fn open(g: &Gfx, s: &Screen) -> Result<Pill> {
        let hwnd = window(w!("CornershotWindow"), FLOAT)?;
        see_through(hwnd);
        let (target, root) = g.attach(hwnd).inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        let mut p = Pill {
            hwnd,
            _target: target,
            root,
            face: None,
            k: s.scale,
            c: theme::now(),
            wide: 0.0,
            time: String::new(),
            live: false,
            hot: false,
            down: false,
            moving: false,
        };
        p.show(g, "0:00", false)?;
        let (w, h) = (p.rect().w(), p.rect().h());
        let x = s.rect.mid().x - w / 2;
        let y = s.work.b - h - (LIFT * s.scale) as i32;
        let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, how)? };
        Ok(p)
    }

    fn rect(&self) -> Rect {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.hwnd, &mut r) };
        r.into()
    }

    fn show(&mut self, g: &Gfx, time: &str, live: bool) -> Result<()> {
        // All digits are equally wide, so only a new digit changes the width.
        let wider = self.time.len() != time.len();
        let same = self.time == time && self.live == live;
        (self.time, self.live) = (time.into(), live);
        if wider {
            let r = self.rect();
            let all = Rect::new(r.l, r.t, i32::MAX, i32::MAX);
            self.renew(g, self.k, &all)
        } else if same {
            Ok(())
        } else {
            self.paint()
        }
    }

    /// Makes the picture again, for another width, scale or look.
    fn renew(&mut self, g: &Gfx, k: f32, on: &Rect) -> Result<()> {
        (self.k, self.c) = (k, theme::now());
        let long = "0".repeat(self.time.len());
        self.wide = TIME + g.text_width(&long, SIZE)?.ceil() + 8.0 + STOP + 5.0;
        let (w, h) = ((self.wide * k).round(), (HIGH * k).round());
        let glass = Glass::new(g, self.c.design.menu() * k, self.c.bar(), self.c.edge)?;
        glass.size(w, h)?;
        let pic = g.picture(w, h)?;
        let all = self.root.Children()?;
        all.RemoveAll()?;
        all.InsertAtTop(&glass.root)?;
        all.InsertAtTop(&pic.sprite)?;
        self.face = Some((glass, pic));
        self.paint()?;
        let r = self.rect();
        let r = Rect::new(r.l, r.t, r.l + w as i32, r.t + h as i32).keep_in(on);
        let how = SWP_NOACTIVATE | SWP_NOZORDER;
        unsafe { SetWindowPos(self.hwnd, None, r.l, r.t, r.w(), r.h(), how) }
    }

    fn stop(&self) -> Bx {
        Bx::new(self.wide - 5.0 - STOP, 5.0, self.wide - 5.0, HIGH - 5.0)
    }
    fn on_stop(&self, at: Pt) -> bool {
        let (b, x, y) = (self.stop(), at.x as f32 / self.k, at.y as f32 / self.k);
        x >= b.l && x < b.r && y >= b.t && y < b.b
    }

    fn paint(&self) -> Result<()> {
        let Some((_, pic)) = &self.face else {
            return Ok(());
        };
        let (k, c, b) = (self.k, &self.c, self.stop());
        pic.draw(|p| {
            let mid = HIGH / 2.0 * k;
            let red = if self.live { RED } else { c.dim };
            p.disc(17.0 * k, mid, 4.6 * k, red)?;
            let line = |s: &str, x: f32, ink| {
                let y = mid - SIZE * k * 0.665;
                p.text(s, x * k, y, 90.0 * k, 30.0 * k, SIZE * k, false, ink)
            };
            line(&self.time, TIME, if self.live { c.ink } else { c.dim })?;
            p.fill(b.l * k, b.t * k, b.w() * k, b.h() * k, 5.0 * k, c.button)?;
            plate(p, &b, k, c, self.hot, self.down, false)?;
            let side = 9.0 * k;
            let (x, y) = ((b.l + 13.0) * k, mid - side / 2.0);
            p.fill(x, y, side, side, 2.0 * k, RED)?;
            line("Stop", b.l + 28.0, c.ink)
        })
    }
}

/// The thin frame around a recorded area. It is outside the area.
struct Edge {
    hwnd: HWND,
    _target: DesktopWindowTarget,
}

impl Drop for Edge {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Edge {
    fn open(g: &Gfx, r: Rect, k: f32) -> Result<Edge> {
        let hwnd = ghost_window()?;
        let (target, root) = g.attach(hwnd).inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) };
        })?;
        let e = Edge {
            hwnd,
            _target: target,
        };
        let n = (2.0 * k).round();
        let (w, h) = (r.w() as f32 + 2.0 * n, r.h() as f32 + 2.0 * n);
        let [red, green, blue, _] = RED.map(|v| (v * 255.0) as u8);
        for (x, y, sw, sh) in [
            (0.0, 0.0, w, n),
            (0.0, h - n, w, n),
            (0.0, n, n, h - 2.0 * n),
            (w - n, n, n, h - 2.0 * n),
        ] {
            let s = g.solid(argb(230, red, green, blue))?;
            s.SetOffset(v3(x, y))?;
            s.SetSize(v2(sw, sh))?;
            root.Children()?.InsertAtTop(&s)?;
        }
        let (n, how) = (n as i32, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let (x, y, w, h) = (r.l - n, r.t - n, w as i32, h as i32);
        unsafe { SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, how)? };
        Ok(e)
    }
}
