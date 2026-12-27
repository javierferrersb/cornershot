//! Takes the pictures and writes the files on one background thread.

use crate::capture::{self, Camera, Still};
use crate::clock;
use crate::files::{self, Stamp};
use crate::geom::Rect;
use crate::image::Image;
use crate::log;
use crate::msg::*;
use crate::pointer::Pointers;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, mpsc};
use windows::Win32::Foundation::*;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Copy, Debug)]
pub enum What {
    Screens,
    Screen(Rect),
    Area(Rect),
    Window(isize, bool),
}

/// Orders for the thread.
pub enum Order {
    Shoot(Job),
    /// Take all visible windows now, for a job that comes later.
    Hold,
    /// The pictures of `Hold` are not necessary any more.
    Forget,
}

pub struct Job {
    pub what: What,
    pub clip: bool,
    /// None if the picture must not show the pointer.
    pub pointer: Option<Pointers>,
    /// Save parts that are brighter than white in an HDR file.
    pub hdr: bool,
    /// The window as it was at `Order::Hold`.
    pub still: bool,
}

/// Set when the PNG file is complete (true) or could not be written (false).
#[derive(Clone, Default)]
pub struct Ready(Arc<(Mutex<Option<bool>>, Condvar)>);

impl Ready {
    pub fn set(&self, ok: bool) {
        *self.0.0.lock().unwrap() = Some(ok);
        self.0.1.notify_all();
    }
    pub fn wait(&self) -> bool {
        let g = self.0.0.lock().unwrap();
        self.0
            .1
            .wait_while(g, |v| v.is_none())
            .unwrap()
            .unwrap_or(false)
    }
}

#[derive(Clone)]
pub struct Shot {
    pub img: Arc<Image>,
    pub file: PathBuf,
    pub ready: Ready,
    pub clip: bool,
    /// Only the first picture of a capture gets the thumbnail.
    pub first: bool,
    pub opaque: bool,
    pub hdr: bool,
    /// The file is a video of so many seconds, and `img` is its first picture.
    pub film: Option<u64>,
}

/// Writes a complete new PNG file.
pub fn write(img: &Image, f: std::fs::File, hdr: bool) -> Result<(), String> {
    let mut f = std::io::BufWriter::new(f);
    if hdr && !img.light.is_empty() {
        img.write_hdr_png(&mut f)
    } else {
        img.write_png(&mut f)
    }
    .map_err(|e| e.to_string())?;
    std::io::Write::flush(&mut f).map_err(|e| e.to_string())
}

pub fn start(target: HWND) -> mpsc::Sender<Order> {
    let (tx, rx) = mpsc::channel::<Order>();
    let target = target.0 as isize;
    std::thread::spawn(move || {
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        files::keep_temp_clean();
        let cam = Camera::new()
            .map_err(|e| log(&format!("no capture device: {e}")))
            .ok();
        let post = |m, l| unsafe {
            PostMessageW(Some(HWND(target as _)), m, WPARAM(0), LPARAM(l)).is_ok()
        };
        let mut stills: Vec<Still> = Vec::new();
        for order in rx {
            let t = std::time::Instant::now();
            let job = match order {
                Order::Shoot(job) => job,
                Order::Hold => {
                    clock::urgent();
                    stills = cam.as_ref().map(Camera::hold).unwrap_or_default();
                    clock::normal();
                    let ms = t.elapsed().as_millis();
                    log(&format!("{} windows held after {ms} ms", stills.len()));
                    continue;
                }
                Order::Forget => {
                    stills.clear();
                    continue;
                }
            };
            // The capture runs before other programs; the slow file work does not.
            clock::urgent();
            let point = |img: &mut Image, r: &Rect, pull| {
                if let Some(p) = &job.pointer {
                    p.draw(img, r, pull);
                }
            };
            let area = |r: Rect, pull| {
                let mut img = capture::area(cam.as_ref(), r)?;
                point(&mut img, &r, pull);
                Some(img)
            };
            let images: Vec<Image> = match job.what {
                What::Screens => capture::screens()
                    .iter()
                    .filter_map(|s| area(s.rect, false))
                    .collect(),
                What::Screen(r) => area(r, false).into_iter().collect(),
                What::Area(r) => area(r, true).into_iter().collect(),
                What::Window(h, shadow) => {
                    let still = stills.iter().find(|s| s.hwnd == h && job.still);
                    let more = |img: &mut Image, r: &Rect| point(img, r, false);
                    capture::window(cam.as_ref(), HWND(h as _), still, shadow, more)
                        .into_iter()
                        .collect()
                }
            };
            log(&format!(
                "{:?}: pixels after {} ms",
                job.what,
                t.elapsed().as_millis()
            ));
            stills.clear();
            clock::normal();
            if images.is_empty() {
                post(MSG_FAILED, 0);
            }
            let stem = files::shot_name(&Stamp::now());
            for (i, img) in images.into_iter().enumerate() {
                let file = files::free_path(&files::temp_dir(), &stem, "png");
                // Take the name now, so that a second shot in the same second gets another one.
                let out = std::fs::File::create(&file);
                let shot = Shot {
                    opaque: img.opaque(),
                    hdr: job.hdr,
                    img: Arc::new(img),
                    file,
                    ready: Ready::default(),
                    clip: job.clip,
                    first: i == 0,
                    film: None,
                };
                let p = Box::into_raw(Box::new(shot.clone()));
                if !post(MSG_SHOT, p as isize) {
                    drop(unsafe { Box::from_raw(p) });
                }
                let done = out
                    .map_err(|e| e.to_string())
                    .and_then(|f| write(&shot.img, f, job.hdr));
                if let Err(e) = &done {
                    log(&format!("png: {e}"));
                }
                shot.ready.set(done.is_ok());
                log(&format!("file after {} ms", t.elapsed().as_millis()));
            }
        }
    });
    tx
}
