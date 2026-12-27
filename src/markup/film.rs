//! The editor for a video: it plays, and a person cuts its time and its picture. The window
//! is the same as for a picture; `reel` is the model, `player` and `strip` are its parts.

use super::bar::{self, Btn, Look};
use super::crop::{self, Grip};
use super::flight::Flight;
use super::mark::{Bx, P, p};
use super::paint::{Painter, View};
use super::player::{self, Player};
use super::pop::{self, Act, Choice, Menu, Model, Row as Line};
use super::prefs::Prefs;
use super::reel::{self, Cut, Reel};
use super::shell::*;
use super::strip::{self, BELOW, Row, Spot};
use super::{Closed, Open};
use crate::clipboard;
use crate::cursor;
use crate::files;
use crate::geom::Rect;
use crate::gfx::*;
use crate::image::Image;
use crate::msg::*;
use crate::record::cut::{Order, Pictures, Work};
use crate::record::mp4;
use crate::record::plan::Compression;
use crate::worker::Shot;
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use windows::UI::Composition::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

/// The least width of the window, in points.
const WIDE: f32 = 520.0;
/// How many small pictures the strip has at most, and their height in pixels.
const PICTURES: i64 = 32;
const SMALL: f32 = 96.0;
/// Shorter work shows no progress.
const PROGRESS_MS: u32 = 450;

#[derive(Clone, Copy, Debug)]
enum Drag {
    None,
    /// The button is down on the video. A click plays it.
    Click(P),
    Play,
    Time,
    /// The handle, how far from its edge the pointer took it, and the cut before that.
    Handle(Spot, f32, Cut),
    Crop(Grip),
}

/// What happens with a new file when it is complete.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    Save,
    Copy,
    Share,
}

/// A new file that is on its way.
struct Job {
    /// None for a copy without a change.
    work: Option<Work>,
    what: For,
    number: usize,
    /// It takes long enough to say so.
    shows: bool,
}

/// What comes back from the other thread.
pub type Made = std::result::Result<PathBuf, String>;

pub struct Film {
    shell: Shell,
    paint: Painter,
    prefs: Prefs,
    shot: Shot,
    compression: Compression,
    reel: Reel,
    player: Player,
    /// Holds the video and shows only its visible part.
    screen: ContainerVisual,
    still: Picture,
    top: Picture,
    strip: Picture,
    side: Picture,
    line: Picture,
    view: View,
    row: Row,
    /// The width of the two times, in pixels.
    words: f32,
    first: ID2D1Bitmap1,
    small: Vec<(i64, ID2D1Bitmap1)>,
    _pictures: Pictures,
    times: Vec<i64>,
    frame: Option<Bx>,
    drag: Drag,
    hot: Option<Spot>,
    /// The text that the row shows.
    said: String,
    took: bool,
    job: Option<Job>,
    jobs: usize,
    /// Steps that a person made before the video stood still.
    steps: isize,
    /// The complete new file.
    made: Option<PathBuf>,
}

impl Deref for Film {
    type Target = Shell;
    fn deref(&self) -> &Shell {
        &self.shell
    }
}
impl DerefMut for Film {
    fn deref_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
}

/// Sends a box to a window. The window must take it.
fn send<T>(h: isize, msg: u32, n: usize, what: T) {
    let b = Box::into_raw(Box::new(what));
    let l = LPARAM(b as isize);
    if unsafe { PostMessageW(Some(HWND(h as _)), msg, WPARAM(n), l) }.is_err() {
        drop(unsafe { Box::from_raw(b) });
    }
}

impl Film {
    pub fn open(o: Open, stay: &[Rect]) -> Result<Film> {
        let t = Instant::now();
        let table = mp4::read(&o.shot.file).map_err(|e| Error::new(E_FAIL, e.to_string()))?;
        let reel = Reel::new(&table);
        let img = o.shot.img.clone();
        let (shell, to) = Shell::new(&Plan {
            gfx: o.gfx,
            main: o.main,
            file: &o.shot.file,
            screen: o.screen,
            picture: &img,
            wide: WIDE,
            below: BELOW,
            stay,
        })?;
        let g = o.gfx;
        let paint = Painter::new(g)?;
        let first = paint.photo(&img)?;
        let player = Player::open(g, shell.hwnd, &o.shot.file)?;
        let screen = g.comp.CreateContainerVisual()?;
        screen.SetClip(&g.comp.CreateInsetClip()?)?;
        let one = || g.picture(1.0, 1.0);
        let (still, top, strip, side, line) = (one()?, one()?, one()?, one()?, one()?);
        let c = screen.Children()?;
        c.InsertAtTop(&still.sprite)?;
        c.InsertAtTop(&player.sprite)?;
        shell.add_layer(&screen.cast()?)?;
        for p in [&top, &strip, &line, &side] {
            shell.add_layer(&p.sprite.cast()?)?;
        }

        let n = (reel.long / (crate::record::plan::SECOND / 4)).clamp(1, PICTURES);
        let times: Vec<i64> = (0..n).map(|i| reel.long * (2 * i + 1) / (2 * n)).collect();
        let times: Vec<i64> = times.into_iter().map(|t| reel.frame(t)).collect();
        let form = reel.size.0 as f32 / reel.size.1 as f32;
        let small = ((SMALL * form.clamp(0.2, 5.0)) as i32 & !1, SMALL as i32);
        let h = shell.hwnd.0 as isize;
        let tell = move |i, img: Image| send(h, MSG_STILL, i, img);
        let pictures = Pictures::start(o.shot.file.clone(), times.clone(), small, tell);

        let row = Row::new(shell.size.0, shell.size.1, shell.k, 0.0, reel.long);
        let mut f = Film {
            shell,
            paint,
            prefs: Prefs::default(),
            shot: o.shot,
            compression: o.compression,
            reel,
            player,
            screen,
            still,
            top,
            strip,
            side,
            line,
            view: View {
                k: 1.0,
                at: p(0.0, 0.0),
            },
            row,
            words: 0.0,
            first,
            small: Vec::new(),
            _pictures: pictures,
            times,
            frame: None,
            drag: Drag::None,
            hot: None,
            said: String::new(),
            took: false,
            job: None,
            jobs: 0,
            steps: 0,
            made: None,
        };
        f.player.seek(f.reel.now.from);
        f.layout()?;
        f.refresh();
        f.take_off(o.from, to)?;
        let ms = t.elapsed().as_millis();
        crate::log(&format!("video editor open after {ms} ms"));
        Ok(f)
    }

    // ------------------------------------------------------------ view

    /// The part of the video that the window shows.
    fn shown(&self) -> Bx {
        if self.frame.is_some() {
            self.reel.all()
        } else {
            self.reel.area()
        }
    }
    fn visible(&self) -> Bx {
        self.view.boxed(&self.shown())
    }
    /// Puts the video in the middle of its room, with its corner on a whole pixel.
    fn place_video(&mut self) -> Result<()> {
        let d = self.theme.design;
        let (m, (w, h)) = (d.margin() * self.k, self.size);
        let bottom = h - BELOW * self.k - m;
        let room = Bx::new(m, (d.toolbar() + d.below_bar()) * self.k, w - m, bottom);
        let (s, all) = (self.shown(), self.reel.all());
        // The size on the screen when it was recorded.
        let full = self.k / self.shot.img.scale * self.shot.img.w as f32 / all.r;
        let k = (room.w() / s.w())
            .min(room.h() / s.h())
            .min(full)
            .max(0.001);
        let mid = room.mid();
        let corner = p(
            (mid.x - s.w() * k / 2.0).round(),
            (mid.y - s.h() * k / 2.0).round(),
        );
        self.view = View {
            k,
            at: corner - p(s.l, s.t) * k,
        };
        let (w, h) = ((s.w() * k).round(), (s.h() * k).round());
        self.screen.SetOffset(v3(corner.x, corner.y))?;
        self.screen.SetSize(v2(w, h))?;
        let (vw, vh) = (all.r * k, all.b * k);
        for v in [&self.still.sprite, &self.player.sprite] {
            v.SetOffset(v3(-s.l * k, -s.t * k))?;
            v.SetSize(v2(vw, vh))?;
        }
        if self.sizing.is_none() {
            // Never more pixels than the video has.
            let part = (all.r / vw).min(1.0);
            self.player.sharp(vw * part, vh * part)?;
        }
        Ok(())
    }

    /// After a change of the cut, of the crop tool or of the present time.
    fn changed(&mut self) {
        ok(self.place_video());
        self.dirt(ALL);
    }

    fn draw_still(&self) -> Result<()> {
        // The size of the layer is already the correct one, so only the drawing is new.
        let all = self.reel.all();
        let (w, h) = (all.r * self.view.k, all.b * self.view.k);
        self.still.resize(w, h)?;
        self.still.sprite.SetSize(v2(w, h))?;
        self.still.draw(|p| p.image(&self.shot.img, w, h))
    }
    fn draw_top(&self) -> Result<()> {
        self.top.draw(|pen| {
            let Some(f) = &self.frame else {
                return Ok(());
            };
            let v = self.visible();
            crop::draw(
                pen,
                &self.paint,
                f,
                &self.view,
                &v,
                self.k,
                self.theme.accent,
            )
        })
    }
    fn draw_strip(&self) -> Result<()> {
        let a = self.reel.area();
        let all = self.reel.all();
        let hot = match self.drag {
            Drag::Handle(s, ..) => Some(s),
            _ => self.hot,
        };
        self.strip.draw(|pen| {
            let o = v2(pen.corner.x, pen.corner.y - self.strip_top());
            unsafe { pen.ctx.SetTransform(&scaled(1.0, o)) };
            let form = a.w() / a.h();
            let cut = &self.reel.now;
            self.row.paint_strip(pen, &self.theme, cut, hot, form, |t| {
                let near = self.small.iter().min_by_key(|s| (s.0 - t).abs());
                let b = near.map_or(&self.first, |s| &s.1);
                let size = unsafe { b.GetPixelSize() };
                let (x, y) = (size.width as f32 / all.r, size.height as f32 / all.b);
                let part = Bx::new(a.l * x, a.t * y, a.r * x, a.b * y);
                (b.clone(), part)
            })
        })
    }
    /// The layers of the row are only as high as it is.
    fn strip_top(&self) -> f32 {
        (self.size.1 - BELOW * self.k).round() - (8.0 * self.k).round()
    }

    /// The time of the present frame and the new length. During a drag of a handle, the
    /// place of the handle in the whole video.
    fn times(&self, now: i64) -> (String, String) {
        let c = &self.reel.now;
        let long = reel::text(c.until - c.from);
        let now = match self.drag {
            Drag::Handle(Spot::Start, ..) => c.from,
            Drag::Handle(..) => c.until,
            _ => (now - c.from).max(0),
        };
        (reel::text(now), long)
    }
    fn draw_side(&mut self) -> Result<()> {
        let now = self.player.now();
        let (now, long) = self.times(now);
        let hot = self.hot == Some(Spot::Play);
        let down = matches!(self.drag, Drag::Play);
        let playing = self.player.playing;
        self.side.draw(|pen| {
            let o = v2(pen.corner.x, pen.corner.y - self.strip_top());
            unsafe { pen.ctx.SetTransform(&scaled(1.0, o)) };
            let c = &self.theme;
            self.row.paint_side(pen, c, playing, hot, down, &now, &long)
        })?;
        self.said = now + &long;
        Ok(())
    }
    /// Moves the bar for the present time, and the text if it is a new one.
    fn show_time(&mut self) {
        let now = self.player.now();
        let c = self.reel.now;
        // At its end, the video shows its last frame, but the bar is at the handle.
        let (x, y) = self.row.line_at(now.clamp(c.from, c.until));
        ok(self.line.sprite.SetOffset(v3(x.round(), y.round())));
        let (now, long) = self.times(now);
        if self.said != now + &long {
            ok(self.draw_side());
        }
    }

    pub fn got_picture(&mut self, i: usize, img: &Image) {
        match (self.times.get(i), self.paint.photo(img)) {
            (Some(t), Ok(b)) => self.small.push((*t, b)),
            (_, e) => ok(e.map(|_| ())),
        }
        self.dirt(INK);
    }

    // ------------------------------------------------------------ time

    fn show(&mut self, t: i64) {
        let t = self.reel.frame(t);
        self.player.seek(t);
        self.show_time();
        self.tick();
    }
    fn pause(&mut self) {
        if self.player.playing {
            self.player.pause();
            self.tick();
            ok(self.draw_side());
        }
    }
    fn play(&mut self, on: bool) {
        if !on {
            return self.pause();
        }
        let now = self.player.now();
        if now >= self.reel.last() || now < self.reel.now.from {
            self.show(self.reel.now.from);
        }
        self.player.play();
        ok(self.draw_side());
        self.tick();
    }
    /// The player says something.
    pub fn news(&mut self, what: usize) {
        match what {
            player::OPENED => self.player.opened(),
            player::SOUGHT => self.player.sought(),
            player::TURNED => {
                if self.player.turned() {
                    self.stopped();
                }
            }
            player::ENDED => self.finish_play(),
            _ => {}
        }
    }
    fn finish_play(&mut self) {
        if self.player.playing {
            self.player.pause();
            self.tick();
            self.show(self.reel.last());
            ok(self.draw_side());
        }
    }
    /// A pause can stop between two frames. This makes the frame sure.
    fn stopped(&mut self) {
        match std::mem::take(&mut self.steps) {
            0 => {
                let now = self.player.now();
                self.show(now);
            }
            n => self.step(n),
        }
        self.show_time();
    }
    fn step(&mut self, n: isize) {
        self.pause();
        if self.player.stopping {
            self.steps += n;
            return;
        }
        let now = self.player.now();
        let to = self.reel.step(now, n);
        self.show(to);
    }

    /// The present time stays inside of the part that is left.
    fn time_fits(&mut self) {
        let now = self.player.now();
        let to = self.reel.frame(now);
        let c = &self.reel.now;
        if (now < c.from || now >= c.until) && !self.player.playing {
            self.show(to);
        }
    }
    fn set_edge(&mut self, spot: Spot, t: i64) {
        if spot == Spot::Start {
            self.reel.cut_start(t);
            self.player.seek(self.reel.now.from);
        } else {
            self.reel.cut_end(t);
            self.player.seek(self.reel.last());
        }
        self.show_time();
        self.tick();
        self.dirt(INK | BAR);
    }
    /// Cuts at the present frame, with the keyboard.
    fn cut_here(&mut self, spot: Spot) {
        self.pause();
        let (old, now) = (self.reel.now, self.player.now());
        // The present frame stays in the video.
        let t = if spot == Spot::Start {
            now
        } else {
            self.reel.step_end(now)
        };
        self.set_edge(spot, t);
        self.reel.changed_from(old);
    }

    // ------------------------------------------------------------ actions

    fn undo(&mut self, forward: bool) {
        self.close_pop();
        self.frame = None;
        self.reel.undo(forward);
        self.changed();
        self.time_fits();
    }
    fn apply_crop(&mut self) {
        if let Some(f) = self.frame.take() {
            let old = self.reel.now;
            self.reel.crop(&f);
            self.reel.changed_from(old);
            self.changed();
        }
    }
    fn open_rows(&mut self, at: P) {
        self.choice = Choice {
            rows: pop::VIDEO_ROWS,
            at,
            ..Default::default()
        };
        self.open_pop(Menu::Rows);
    }

    /// Makes the file for a purpose, on another thread. MSG_CUT comes at the end.
    fn start(&mut self, what: For) {
        self.apply_crop();
        self.close_pop();
        self.pause();
        self.jobs += 1;
        let (n, h) = (self.jobs, self.hwnd.0 as isize);
        let file = self.shot.file.clone();
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let to = files::free_path(&files::temp_dir(), &stem, "mp4");
        let done = move |r: Made| send(h, MSG_CUT, n, r);
        let work = if self.reel.changed() {
            Some(Work::start(self.order(to), done))
        } else {
            // The file of the thumbnail moves away later, so the other app gets its own.
            std::thread::spawn(move || {
                let r = std::fs::copy(&file, &to);
                done(r.map(|_| to).map_err(|e| e.to_string()));
            });
            None
        };
        self.job = Some(Job {
            work,
            what,
            number: n,
            shows: false,
        });
        unsafe { SetTimer(Some(self.hwnd), T_WORK, PROGRESS_MS, None) };
        self.dirt(BAR);
    }
    fn order(&self, to: PathBuf) -> Order {
        let c = self.reel.now;
        Order {
            file: self.shot.file.clone(),
            to,
            from: c.from,
            until: c.until,
            area: c.area,
            compression: self.compression,
        }
    }
    fn stop_job(&mut self) {
        let _ = unsafe { KillTimer(Some(self.hwnd), T_WORK) };
        self.job = None;
        self.dirt(BAR);
    }
    /// A file is complete, or it failed.
    pub fn got_file(&mut self, n: usize, r: Made) {
        if self.job.as_ref().is_none_or(|j| j.number != n) {
            // A person stopped this one.
            if let Ok(f) = r {
                let _ = std::fs::remove_file(f);
            }
            return;
        }
        let what = self.job.as_ref().map(|j| j.what);
        self.stop_job();
        match (r, what) {
            (Ok(f), Some(For::Save)) => {
                self.made = Some(f);
                self.close(End::Save);
            }
            (Ok(f), Some(For::Copy)) => {
                ok(clipboard::copy_file(self.main, &f));
                self.took = true;
                unsafe { SetTimer(Some(self.hwnd), T_TOOK, 1300, None) };
            }
            (Ok(f), _) => send(self.hwnd.0 as isize, MSG_SHARE_FILE, 0, f),
            (Err(e), _) => {
                crate::log(&format!("video not written: {e}"));
                self.tell_failed();
            }
        }
    }
    fn tell_failed(&self) {
        // The main window tells it, because this one has no place for a text.
        let _ = unsafe { PostMessageW(Some(self.main), MSG_NOT_SAVED, WPARAM(0), LPARAM(0)) };
    }
    fn save(&mut self) {
        self.apply_crop();
        if self.reel.changed() {
            self.start(For::Save);
        } else {
            self.close(End::Save);
        }
    }

    // ------------------------------------------------------------ mouse and keys

    fn spot_at(&self, q: P) -> Option<Spot> {
        self.row.hit(q, &self.reel.now)
    }
    fn cursor_at(&self, q: P) -> PCWSTR {
        match self.drag {
            Drag::Handle(..) => return IDC_SIZEWE,
            Drag::Time | Drag::Click(_) => return IDC_ARROW,
            _ => {}
        }
        if q.y >= self.theme.design.toolbar() * self.k && self.job.is_none() {
            if let Some(Spot::Start | Spot::End) = self.spot_at(q) {
                return IDC_SIZEWE;
            }
            if let (Some(f), None) = (&self.frame, self.spot_at(q)) {
                return crop::cursor(f, &self.reel.all(), &self.view, q, self.k);
            }
        }
        IDC_ARROW
    }

    fn mouse_down(&mut self, q: P, double: bool) {
        let was = self.menu();
        self.close_pop();
        self.tip = None;
        if q.y < self.theme.design.toolbar() * self.k {
            return self.bar_down(q, was);
        }
        if self.job.is_some() {
            return;
        }
        match self.spot_at(q) {
            Some(Spot::Play) => {
                self.drag = Drag::Play;
                ok(self.draw_side());
            }
            Some(Spot::Time) => {
                self.pause();
                self.drag = Drag::Time;
                self.show(self.row.track.from(q.x));
            }
            Some(s) => {
                self.pause();
                let c = self.reel.now;
                let edge = if s == Spot::Start { c.from } else { c.until };
                self.drag = Drag::Handle(s, q.x - self.row.track.to(edge), c);
                self.set_edge(s, edge);
            }
            None => {
                let all = self.reel.all();
                self.drag = match &self.frame {
                    Some(f) => match crop::take(f, &all, &self.view, q, self.k, double) {
                        Some(g) => Drag::Crop(g),
                        None => return self.apply_crop(),
                    },
                    None if self.visible().has(q) => Drag::Click(q),
                    None => Drag::None,
                };
            }
        }
    }
    fn mouse_move(&mut self, q: P) {
        match self.drag {
            Drag::Time => self.show(self.row.track.from(q.x)),
            Drag::Handle(s, off, _) => self.set_edge(s, self.row.track.from(q.x - off)),
            Drag::Crop(g) => {
                let (at, all) = (self.view.from(q), self.reel.all());
                self.frame = Some(crop::pull(&g, at, &all, held(VK_SHIFT), held(VK_MENU)));
                self.dirt(TOP);
            }
            Drag::Click(_) => {}
            Drag::None | Drag::Play => {
                self.bar_move(q);
                let hot = self.spot_at(q).filter(|_| self.job.is_none());
                self.set_hot(hot);
            }
        }
    }
    fn set_hot(&mut self, hot: Option<Spot>) {
        if hot != self.hot {
            self.hot = hot;
            self.dirt(INK);
            ok(self.draw_side());
        }
    }
    fn mouse_up(&mut self, q: P) {
        self.bar_up(q);
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::Click(from) if (q - from).len() < 6.0 * self.k => {
                self.play(!self.player.playing);
            }
            Drag::Play => {
                if self.spot_at(q) == Some(Spot::Play) {
                    self.play(!self.player.playing);
                }
                ok(self.draw_side());
            }
            Drag::Handle(_, _, old) => {
                self.reel.changed_from(old);
                self.show_time();
                self.dirt(INK | BAR);
            }
            Drag::Crop(_) => {
                let all = self.reel.all();
                let settle = |f| crop::settled(f, &all, &self.view, self.k);
                self.frame = self.frame.map(settle);
                self.dirt(TOP);
            }
            _ => {}
        }
    }

    fn key(&mut self, k: VIRTUAL_KEY, again: bool) -> bool {
        let (ctrl, shift) = (held(VK_CONTROL), held(VK_SHIFT));
        if self.job.is_some() {
            if k == VK_ESCAPE {
                self.stop_job();
            }
            return true;
        }
        if !matches!(self.drag, Drag::None) {
            return true;
        }
        if ctrl {
            match k {
                VK_Z => self.undo(shift),
                VK_Y => self.undo(true),
                VK_C => self.start(For::Copy),
                VK_S => self.save(),
                VK_W => self.leave(),
                VK_K => self.press(Btn::Crop, false),
                _ => return false,
            }
            return true;
        }
        match k {
            VK_SPACE | VK_K if !again => self.play(!self.player.playing),
            VK_SPACE | VK_K => {}
            VK_LEFT => self.step(if shift { -10 } else { -1 }),
            VK_RIGHT => self.step(if shift { 10 } else { 1 }),
            VK_HOME => {
                self.pause();
                self.show(self.reel.now.from);
            }
            VK_END => {
                self.pause();
                self.show(self.reel.last());
            }
            VK_I => self.cut_here(Spot::Start),
            VK_O => self.cut_here(Spot::End),
            VK_C => self.press(Btn::Crop, false),
            VK_RETURN if self.frame.is_some() => self.apply_crop(),
            VK_RETURN => self.save(),
            VK_ESCAPE if self.pop.is_some() => self.close_pop(),
            VK_ESCAPE if self.frame.is_some() => self.press(Btn::Cancel, false),
            VK_ESCAPE => self.leave(),
            _ => return false,
        }
        true
    }

    /// What `closed` cannot do without the state: a cut that a person did not save, for the
    /// end of the program.
    pub fn unsaved(&self) -> Option<Order> {
        let stem = self.shot.file.file_stem()?.to_string_lossy();
        let to = files::free_path(&files::temp_dir(), &stem, "mp4");
        let wanted = !matches!(self.closing, Some(End::Original | End::Trash));
        (wanted && self.made.is_none() && self.reel.changed()).then(|| self.order(to))
    }
}

impl Window for Film {
    fn layout_inside(&mut self, w: f32, h: f32) -> Result<()> {
        let k = self.k;
        self.top.resize(w, h)?;
        let high = (BELOW + 8.0) * k;
        self.strip.resize(w, high)?;
        self.side.resize(w, high)?;
        let y = self.strip_top();
        self.strip.sprite.SetOffset(v3(0.0, y))?;
        self.side.sprite.SetOffset(v3(0.0, y))?;
        let (lw, lh) = (strip::LINE.0 * k, strip::LINE.1 * k);
        self.line.resize(lw, lh)?;
        self.line.draw(|pen| Row::paint_line(pen, k))?;
        if self.sizing.is_none() || self.words == 0.0 {
            self.words = Row::words(&self.g, k, &reel::text(self.reel.long));
        }
        self.row = Row::new(self.size.0, self.size.1, k, self.words, self.reel.long);
        self.said.clear();
        self.place_video()
    }
    fn picture(&self) -> (Bx, Arc<Image>) {
        (self.view.boxed(&self.reel.all()), self.shot.img.clone())
    }
    fn least(&self) -> (f32, f32) {
        (WIDE, 300.0)
    }
    fn look(&self) -> Look {
        let (undo, redo) = self.reel.can_undo();
        let m = self.model();
        let open = self.menu().filter(|m| !matches!(m, Menu::Ask | Menu::Rows));
        Look {
            width: self.size.0 / self.k,
            theme: self.theme,
            crop: self.frame.is_some(),
            edited: self.reel.changed(),
            tools: true,
            active: match open {
                Some(m) => Some(m.home()),
                None => self.frame.is_some().then_some(Btn::Crop),
            },
            hover: self.hover,
            down: self.down.is_some(),
            ink: None,
            fill: None,
            line: m.style.width,
            shape: None,
            style: Btn::Lines,
            copied: self.took,
            full: self.full,
            film: Some(bar::Film {
                undo,
                redo,
                work: self
                    .job
                    .as_ref()
                    .filter(|j| j.shows)
                    .map(|j| j.work.as_ref().map_or(0.0, Work::part)),
            }),
        }
    }
    fn model(&self) -> Model {
        let p = &self.prefs;
        Model {
            style: p.style.clone(),
            font: p.font.clone(),
            signs: Vec::new(),
            sketch: None,
            pad: Vec::new(),
            choice: self.choice.clone(),
            recent: Vec::new(),
            marker: p.marker,
            shape: p.shape,
            edited: self.reel.changed(),
            film: true,
            small: false,
            design: self.theme.design,
        }
    }
    fn refresh(&mut self) {
        let d = self.take_dirt();
        for (part, draw) in [
            (PHOTO, Film::draw_still as fn(&Film) -> Result<()>),
            (INK, Film::draw_strip),
            (TOP, Film::draw_top),
        ] {
            if d & part != 0 {
                ok(draw(self));
            }
        }
        if d & BAR != 0 {
            ok(self.bar.draw(|pen| self.look().paint(pen, self.k)));
        }
        if d & (PHOTO | INK) != 0 {
            self.show_time();
        }
    }
    fn frame(&mut self) -> bool {
        if self.player.playing {
            let now = self.player.now();
            if now >= self.reel.now.until {
                self.finish_play();
            }
            self.show_time();
        }
        let shows = self.job.as_ref().is_some_and(|j| j.shows);
        if shows {
            self.dirt(BAR);
        }
        self.player.waits() || self.player.playing || shows
    }
    fn press(&mut self, b: Btn, _: bool) {
        if self.job.is_some() && !matches!(b, Btn::Min | Btn::Max | Btn::Close | Btn::Cancel) {
            return;
        }
        match b {
            Btn::Min | Btn::Max => self.press_window(b),
            Btn::Close => self.leave(),
            Btn::Cancel if self.job.is_some() => self.stop_job(),
            Btn::Undo | Btn::Redo => self.undo(b == Btn::Redo),
            Btn::Copy => self.start(For::Copy),
            Btn::Share => self.start(For::Share),
            Btn::Save => self.save(),
            Btn::Trash => self.close(End::Trash),
            Btn::Revert => self.act(Act::Row(Line::Revert)),
            Btn::More => self.open_pop(Menu::Of(b)),
            Btn::Crop => {
                self.close_pop();
                // The frame starts with the part that stays now, so nothing is lost.
                self.frame = match self.frame {
                    None => Some(self.reel.area()),
                    Some(_) => None,
                };
                self.changed();
            }
            Btn::Cancel => {
                self.frame = None;
                self.changed();
            }
            Btn::Apply => self.apply_crop(),
            _ => {}
        }
        self.dirt(BAR);
    }
    fn act(&mut self, a: Act) {
        match a {
            Act::Save => self.save(),
            Act::DontSave => self.close(End::Original),
            Act::Row(r) => {
                self.close_pop();
                match r {
                    Line::Undo => self.undo(false),
                    Line::Redo => self.undo(true),
                    Line::Revert => {
                        self.frame = None;
                        self.reel.revert();
                        self.changed();
                    }
                    Line::CopyVideo => self.start(For::Copy),
                    Line::ShareVideo => self.start(For::Share),
                    Line::DeleteVideo => self.close(End::Trash),
                    _ => {}
                }
            }
            _ => self.close_pop(),
        }
    }
    fn message(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let answer = self.answer(h, msg, w, l);
        self.refresh();
        answer
    }
    fn takes(&self, q: P) -> bool {
        let side = |f| crop::side_at(f, &self.view, q, self.k).is_some();
        self.visible().has(q) || self.spot_at(q).is_some() || self.frame.as_ref().is_some_and(side)
    }
    fn let_go(&mut self) {}
    fn leave(&mut self) {
        if self.menu() == Some(Menu::Ask) {
            return;
        }
        // The window closes, so the file is not necessary any more.
        self.stop_job();
        self.pause();
        if self.closing.is_some() || !self.reel.changed() {
            return self.close(End::Save);
        }
        let file = self.shot.file.clone();
        self.ask(&file);
    }
    fn closed(&mut self, end: End) -> Closed {
        Closed {
            shot: self.shot.clone(),
            image: None,
            film: self.made.take(),
            order: self.unsaved(),
            end,
        }
    }
    fn as_film(&mut self) -> Option<&mut Film> {
        Some(self)
    }
}

impl Film {
    fn answer(&mut self, h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if self.pop.as_ref().is_some_and(|p| p.hwnd == h) {
            return self.pop_mouse(msg, l);
        }
        if let Some(answer) = self.window_message(msg, w, l) {
            if msg == WM_MOUSELEAVE {
                self.set_hot(None);
            }
            return answer;
        }
        match msg {
            WM_TIMER => match w.0 {
                T_TOOK => {
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_TOOK) };
                    self.took = false;
                    self.dirt(BAR);
                }
                T_WORK => {
                    let _ = unsafe { KillTimer(Some(self.hwnd), T_WORK) };
                    if let Some(j) = &mut self.job {
                        j.shows = true;
                        self.tick();
                        self.dirt(BAR);
                    }
                }
                _ => {}
            },
            WM_SETCURSOR if l.0 as u32 & 0xFFFF == HTCLIENT => {
                let q = crate::system::mouse();
                let o = self.screen_point(p(0.0, 0.0));
                let q = p((q.x - o.x) as f32, (q.y - o.y) as f32);
                unsafe { SetCursor(Some(cursor::system(self.cursor_at(q)))) };
                return Some(LRESULT(1));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                ok(self.land());
                unsafe { SetCapture(self.hwnd) };
                self.mouse_down(point(l), msg == WM_LBUTTONDBLCLK);
            }
            WM_MOUSEMOVE => {
                track_leave(self.hwnd, false);
                self.mouse_move(point(l));
            }
            WM_LBUTTONUP => {
                let _ = unsafe { ReleaseCapture() };
                self.mouse_up(point(l));
            }
            WM_CAPTURECHANGED => {
                if !matches!(self.drag, Drag::None) {
                    self.mouse_up(p(-1e6, -1e6));
                }
            }
            WM_RBUTTONUP => {
                let q = point(l);
                let free = self.job.is_none() && matches!(self.drag, Drag::None);
                if q.y > self.theme.design.toolbar() * self.k && self.visible().has(q) && free {
                    self.open_rows(q);
                }
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let again = l.0 & (1 << 30) != 0;
                if !self.key(VIRTUAL_KEY(w.0 as u16), again) {
                    return None;
                }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }
}
