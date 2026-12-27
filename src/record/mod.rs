//! The screen recorder. `sources.rs` gets the frames from Windows, `gpu.rs` puts them on
//! one canvas, and `writer.rs` makes the file. All of it runs on one thread of its own;
//! `sound.rs` has a second one. `cut.rs` makes a new file from a part of a video, and
//! `mp4.rs` reads the times of its frames.

pub mod cut;
mod gpu;
mod mix;
pub mod mp4;
pub mod plan;
mod sound;
mod sources;
mod writer;

pub use gpu::{Convert, raw_frame};
pub use sources::{Source, hz};

use crate::geom::Rect;
use crate::image::Image;
use crate::{clock, log};
use gpu::{Canvas, Gpu};
use mix::Mix;
use plan::{Compression, Pace, Rate, SECOND};
use sound::{Ear, Sound};
use sources::{Aim, Tap};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Performance::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::core::*;
use writer::Moved;

pub struct Order {
    pub source: Source,
    /// Show the mouse pointer.
    pub pointer: bool,
    /// Record what the computer plays.
    pub computer: bool,
    /// Record what the app of the window plays. Only for a window.
    pub app: bool,
    pub microphone: bool,
    /// Frames per second. 0 = as many as the display.
    pub fps: u32,
    pub compression: Compression,
    pub file: PathBuf,
}

/// A complete file.
pub struct Film {
    /// The first picture.
    pub picture: Image,
}

pub enum News {
    /// The first picture is in the file.
    Started,
    /// The recording goes on without the microphone.
    NoMicrophone,
    Done(std::result::Result<Film, String>),
}

/// An event of Windows.
struct Bell(HANDLE);
unsafe impl Send for Bell {}
unsafe impl Sync for Bell {}
impl Bell {
    fn new(stays: bool) -> Bell {
        Bell(unsafe { CreateEventW(None, stays, false, None) }.unwrap_or_default())
    }
    fn ring(&self) {
        let _ = unsafe { SetEvent(self.0) };
    }
}
impl Drop for Bell {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The graphics device of a recording. The toolbar asks for it when a video button is on, so
/// that a recording can start sooner.
pub struct Warm(std::thread::JoinHandle<Option<Moved<Gpu>>>);

impl Warm {
    pub fn up() -> Warm {
        Warm(std::thread::spawn(|| {
            for name in MEDIA {
                let _ = unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
            }
            let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
            let g = Gpu::new().ok()?;
            let _ = sources::load(&g);
            Some(Moved(g))
        }))
    }
    fn take(self) -> Option<Gpu> {
        let g = self.0.join().ok()??.0;
        // The device can be lost, for example after a new driver.
        unsafe { g.d3d.GetDeviceRemovedReason() }
            .is_ok()
            .then_some(g)
    }
}

pub struct Recorder {
    stop: std::sync::Arc<Bell>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Recorder {
    /// `tell` runs on other threads. `Done` always comes, and comes last.
    pub fn start(
        order: Order,
        warm: Option<Warm>,
        tell: impl Fn(News) + Send + Sync + 'static,
    ) -> Recorder {
        let stop = std::sync::Arc::new(Bell::new(true));
        let bell = stop.clone();
        let thread = std::thread::spawn(move || {
            let tell = std::sync::Arc::new(tell);
            let r = record(&order, warm, &bell, tell.clone());
            if r.is_err() {
                let _ = std::fs::remove_file(&order.file);
            }
            tell(News::Done(r.map_err(|e| e.to_string())));
        });
        Recorder {
            stop,
            thread: Some(thread),
        }
    }

    pub fn stop(&self) {
        self.stop.ring();
    }

    /// Stops, and waits until the file is complete.
    pub fn finish(mut self) {
        self.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// For tests without the interface, only with CORNERSHOT_DEBUG:
/// `cornershot --record <source> <seconds> <file.mp4> [option]...`. An option is `pointer`,
/// `computer`, `app`, `microphone`, `warm`, `light`, `strong` or a number of frames per second.
/// A source is `area=l,t,r,b`, `screen=l,t,r,b` or `window=<number of the window>`.
pub fn try_out() {
    let args: Vec<String> = std::env::args().skip(2).collect();
    let has = |name: &str| args.iter().skip(3).any(|a| a == name);
    let source = args.first().and_then(|a| {
        let (kind, n) = a.split_once('=')?;
        let n: Vec<i32> = n
            .split(',')
            .map(|n| n.parse().ok())
            .collect::<Option<_>>()?;
        match (kind, &n[..]) {
            ("window", [h]) => Some(Source::Window(*h as isize)),
            ("area", [l, t, r, b]) => Some(Source::Area(Rect::new(*l, *t, *r, *b))),
            ("screen", [l, t, r, b]) => Some(Source::Screen(Rect::new(*l, *t, *r, *b))),
            _ => None,
        }
    });
    let (Some(source), Some(seconds), Some(file)) = (
        source,
        args.get(1).and_then(|s| s.parse().ok()),
        args.get(2),
    ) else {
        return log("record: wrong words after --record");
    };
    let order = Order {
        source,
        pointer: has("pointer"),
        computer: has("computer"),
        app: has("app"),
        fps: args
            .iter()
            .skip(3)
            .find_map(|a| a.parse().ok())
            .unwrap_or(0),
        compression: match (has("light"), has("strong")) {
            (true, _) => Compression::Light,
            (_, true) => Compression::Strong,
            _ => Compression::Normal,
        },
        microphone: has("microphone"),
        file: file.into(),
    };
    let warm = has("warm").then(Warm::up);
    if warm.is_some() {
        std::thread::sleep(Duration::from_millis(500));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let r = Recorder::start(order, warm, move |n| drop(tx.send(n)));
    let end = Instant::now() + Duration::from_secs_f32(seconds);
    loop {
        match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
            Ok(News::Started) => log("record: started"),
            Ok(News::NoMicrophone) => log("record: no microphone"),
            Ok(News::Done(Ok(f))) => {
                log(&format!("record: done, {}x{}", f.picture.w, f.picture.h));
                break;
            }
            Ok(News::Done(Err(e))) => {
                log(&format!("record: failed: {e}"));
                break;
            }
            Err(_) => {
                r.stop();
                // The end always comes, so this waits for it.
                match rx.iter().last() {
                    Some(News::Done(Err(e))) => log(&format!("record: failed: {e}")),
                    _ => log("record: done"),
                }
                break;
            }
        }
    }
    r.finish();
}

/// The time now, on the clock that the frames and the sound use.
fn now() -> i64 {
    let (mut t, mut f) = (0, 1);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * SECOND as i128 / f.max(1) as i128) as i64
}

const MEDIA: [PCWSTR; 2] = [w!("mfplat.dll"), w!("mfreadwrite.dll")];

/// Some editions of Windows come without the media parts. The program loads them only
/// here, so it starts there too.
fn media() -> Result<()> {
    for name in MEDIA {
        unsafe { LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32) }
            .map_err(|_| Error::new(E_FAIL, "Windows has no Media Feature Pack"))?;
    }
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }
}

type Tell = std::sync::Arc<dyn Fn(News) + Send + Sync>;

fn record(order: &Order, warm: Option<Warm>, stop: &Bell, tell: Tell) -> Result<Film> {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
        clock::urgent();
        media()?;
        // The display must not turn off in the middle of a recording.
        SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED);
        let r = film(order, warm, stop, tell);
        SetThreadExecutionState(ES_CONTINUOUS);
        let _ = MFShutdown();
        r
    }
}

fn film(order: &Order, warm: Option<Warm>, stop: &Bell, tell: Tell) -> Result<Film> {
    let begin = Instant::now();
    let aim = Aim::new(order.source);
    let nothing = || Error::new(E_FAIL, "there is nothing to record");
    let size = aim.size().ok_or_else(nothing)?;
    let g = match warm.and_then(Warm::take) {
        Some(g) => g,
        None => Gpu::new()?,
    };
    let canvas = Canvas::new(&g, size)?;
    log(&format!("canvas after {} ms", begin.elapsed().as_millis()));
    let mut ears = Vec::new();
    match order.source {
        Source::Window(h) if order.app => ears.push(Ear::App(sources::process(h))),
        _ if order.computer => ears.push(Ear::Computer),
        _ => {}
    }
    if order.microphone {
        ears.push(Ear::Microphone);
    }
    let with_sound = !ears.is_empty();
    let sound = with_sound.then(|| {
        let tell = tell.clone();
        Sound::start(ears, move || tell(News::NoMicrophone))
    });

    let rate = Rate::new(order.fps, aim.hz());
    let mut last = nothing();
    for way in writer::ways(size, rate.fps) {
        let w =
            match writer::Writer::new(&g, &canvas, &order.file, with_sound, order.compression, way)
            {
                Ok(w) => w,
                Err(e) => {
                    log(&format!("record: {way:?} does not work: {e}"));
                    last = e;
                    continue;
                }
            };
        let mut run = Run {
            begin,
            g: &g,
            aim,
            canvas: &canvas,
            order,
            stop,
            sound: sound.as_ref(),
            writer: w,
            most_fps: way.fps,
            pace: Pace::new(0),
            zero: None,
            newest: 0,
            picture: None,
            tell: &*tell,
        };
        let r = run.go();
        let (mut writer, picture) = (run.writer, run.picture);
        // To read it at the start would stop the recording for some frames.
        let picture = picture.and_then(|p| p.picture(&g, aim.scale()).ok());
        let run_ready = matches!(writer.ready(), Ok(true));
        let frames = writer.frames;
        log(&format!(
            "record: {frames} frames, {} left out",
            writer.left_out
        ));
        // Some encoders say only at the first frames that they cannot do the work.
        let early = r.is_err() && (frames < 10 || !run_ready);
        let done = writer.finish();
        match (r, done, picture) {
            (r, Ok(()), Some(picture)) if !early => {
                // Better a film that ends too early than no film.
                if let Err(e) = r {
                    log(&format!("record: ended early: {e}"));
                }
                return Ok(Film { picture });
            }
            (Err(e), ..) | (_, Err(e), _) => {
                log(&format!("record: {way:?} failed: {e}"));
                last = e;
            }
            (Ok(()), Ok(()), _) => return Err(nothing()),
        }
    }
    Err(last)
}

/// Without a change on the screen, the last picture comes again after this time. Players
/// and the file format do not like long gaps.
const BEAT: i64 = SECOND;
/// Two frames with the same time come within this time.
const PAIR: i64 = SECOND / 400;
const LOOK: Duration = Duration::from_secs(1);

struct Run<'a> {
    begin: Instant,
    g: &'a Gpu,
    aim: Aim,
    canvas: &'a Canvas,
    order: &'a Order,
    stop: &'a Bell,
    sound: Option<&'a Sound>,
    writer: writer::Writer,
    pace: Pace,
    /// More is not possible with this encoder.
    most_fps: u32,
    /// The time of the first frame.
    zero: Option<i64>,
    /// The time of the newest frame in the file.
    newest: i64,
    /// The first frame, for the thumbnail.
    picture: Option<gpu::Kept>,
    tell: &'a (dyn Fn(News) + Send + Sync),
}

impl Run<'_> {
    /// Records until the stop, or until the window or the display is gone.
    fn go(&mut self) -> Result<()> {
        let wake = Bell::new(false);
        // Not more frames than can wait for the encoder.
        let few = Rate::up_to(self.writer.first_fps, self.order.fps, self.aim.hz()).gap;
        let mut open_now = false;
        let g = self.g;
        let pointer = self.order.pointer;
        let open = |parts: &[sources::Part]| -> Result<Vec<Tap>> {
            parts
                .iter()
                .map(|p| Tap::open(g, *p, pointer, wake.0))
                .collect()
        };
        let mut parts = self.aim.parts();
        self.pace.gap = self.gap(parts.len());
        if few > self.rate().gap {
            self.pace.gap = few;
        }
        let mut taps = open(&parts)?;
        let mut looked = Instant::now();
        // When a frame that came too early must go into the file at last.
        let mut due: Option<i64> = None;
        // The times of the last two frames, and until when a frame waits for its other half.
        let mut last = [0; 2];
        let mut patience: Option<i64> = None;
        loop {
            let t = now();
            let mut until = t + SECOND / 10;
            if let Some(d) = due {
                until = until.min(d);
            }
            if let Some(p) = patience {
                until = until.min(p);
            }
            if let Some(wait) = self.writer.feed()? {
                until = until.min(t + (wait.as_nanos() / 100) as i64);
            }
            let ms = ((until - t).max(0) as u64).div_ceil(10_000) as u32;
            let bells = [self.stop.0, wake.0];
            let what = unsafe { WaitForMultipleObjects(&bells, false, ms) };
            if what == WAIT_OBJECT_0 || what == WAIT_FAILED {
                break;
            }
            // Frames of one display come one after the other, also when some had to wait. The
            // frames of several displays do not fit together, so only the newest ones count.
            let several = taps.len() > 1;
            for tap in &mut taps {
                tap.fetch(several)?;
            }
            // The last frame of a window that closes is already on the canvas.
            if self.aim.gone() || (parts.len() == 1 && taps.iter().any(Tap::closed)) {
                log("record: the window or the display is gone");
                break;
            }
            if !open_now && self.writer.ready()? {
                open_now = true;
                self.pace.gap = self.gap(parts.len());
            }
            let t = now();
            let first = |taps: &[Tap]| taps.iter().filter_map(|t| Some(t.held.front()?.1)).max();
            if first(&taps).is_none() && self.zero.is_some() && t - self.newest > BEAT {
                self.write(t)?;
            }
            while let Some(mut time) = first(&taps) {
                if self.pace.gap == 0 && taps[0].held.len() < 2 && self.zero.is_some() {
                    // After a hole, the frame can be the late one. The other one comes soon.
                    let hole = plan::missed(last, time, self.rate().frame());
                    if hole.is_some() && t < *patience.get_or_insert(t + PAIR) {
                        break;
                    }
                }
                patience = None;
                if self.pace.gap == 0 && taps[0].held.get(1).is_some_and(|n| n.1 == time) {
                    time = plan::missed(last, time, self.rate().frame()).unwrap_or(time);
                }
                let wait = self.pace.wait(time);
                if wait == 0 || due.is_some_and(|d| t >= d) {
                    due = None;
                    for tap in &mut taps {
                        tap.draw(self.canvas)?;
                    }
                    self.write(time)?;
                    // The second one of a pair is no step.
                    if time - last[1] > PAIR {
                        last = [last[1], time];
                    }
                } else if taps[0].held.len() > 1 {
                    // It came too early, and a newer one waits.
                    taps[0].held.pop_front();
                } else {
                    // The next frame of a fast display normally comes before this.
                    due = due.or(Some(t + wait + self.pace.gap / 2));
                    break;
                }
            }
            self.write_sound(t - sound::LATE)?;
            if open_now && looked.elapsed() > LOOK {
                looked = Instant::now();
                // The window can be on another display now, or the display got another rate.
                let new = self.aim.parts();
                self.pace.gap = self.gap(new.len());
                if new != parts && !new.is_empty() {
                    log("record: the displays changed");
                    taps.clear();
                    self.canvas.clear(self.g);
                    taps = open(&new)?;
                    parts = new;
                }
            }
        }
        if self.zero.is_some() {
            // The last picture stays until the moment of the stop.
            let (end, frame) = (now(), self.rate().frame());
            if end - self.newest > frame {
                self.write(end - frame)?;
            }
            // The end of the sound can still be on its way.
            if self.sound.is_some() {
                std::thread::sleep(Duration::from_millis(60));
            }
            self.write_sound(end)?;
        }
        Ok(())
    }

    /// The shortest time between two frames, or 0 for all frames of one display. Windows can
    /// give two frames with the same time, and the second one is often a new picture.
    fn gap(&self, displays: usize) -> i64 {
        let (rate, hz) = (self.rate(), self.aim.hz());
        if displays == 1 && rate == Rate::new(0, hz) {
            0
        } else {
            rate.gap
        }
    }

    fn rate(&self) -> Rate {
        Rate::up_to(self.most_fps, self.order.fps, self.aim.hz())
    }

    /// Writes the canvas as the picture of the time `t`.
    fn write(&mut self, t: i64) -> Result<()> {
        let zero = match self.zero {
            Some(z) => z,
            None => {
                // On a still screen the first frame can be older than the recording.
                let z = now();
                self.zero = Some(z);
                self.newest = z - SECOND / 1000;
                self.picture = Some(self.canvas.keep(self.g)?);
                if let Some(s) = self.sound {
                    *s.line.lock().unwrap() = Some(Mix::new(z));
                }
                log(&format!(
                    "first picture after {} ms",
                    self.begin.elapsed().as_millis()
                ));
                (self.tell)(News::Started);
                z
            }
        };
        self.pace.wrote(t);
        // Times only go forward, also after a picture that came again.
        let t = t.max(zero).max(self.newest + SECOND / 1000);
        if self.writer.picture(t - zero)? {
            self.newest = t;
        }
        Ok(())
    }

    fn write_sound(&mut self, t: i64) -> Result<()> {
        let Some(s) = self.sound else { return Ok(()) };
        let part = s.line.lock().unwrap().as_mut().and_then(|m| m.take(t));
        match part {
            Some((at, samples)) => self.writer.sound(at, &samples),
            None => Ok(()),
        }
    }
}
