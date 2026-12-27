//! What a recording shows: one window, or parts of one or more displays.

use super::gpu::{Canvas, Gpu};
use super::plan;
use crate::capture;
use crate::geom::{Rect, pt};
use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::ID3D11Texture2D;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::SetEvent;
use windows::Win32::System::WinRT::Direct3D11::IDirect3DDxgiInterfaceAccess;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Window(isize),
    Area(Rect),
    /// The display with this place.
    Screen(Rect),
}

/// The frames per second of a display.
pub fn hz(m: HMONITOR) -> u32 {
    let mut i = MONITORINFOEXW::default();
    i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut d = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    let name = PCWSTR(i.szDevice.as_ptr());
    let ok = unsafe {
        GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO).as_bool()
            && EnumDisplaySettingsW(name, ENUM_CURRENT_SETTINGS, &mut d).as_bool()
    };
    // 0 and 1 mean "the usual rate" of an old driver.
    if ok && d.dmDisplayFrequency > 1 {
        d.dmDisplayFrequency
    } else {
        60
    }
}

/// The process whose sound belongs to a window.
pub fn process(h: isize) -> u32 {
    let of = |h: HWND| {
        let mut id = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut id)) };
        id
    };
    // The frame of a store app belongs to Windows, and the app is a window in it.
    if capture::class_name(window(h)) == "ApplicationFrameWindow" {
        let class = w!("Windows.UI.Core.CoreWindow");
        if let Ok(app) = unsafe { FindWindowExW(Some(window(h)), None, class, None) } {
            return of(app);
        }
    }
    of(window(h))
}

/// The source in a form that stays true when displays move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Aim {
    Window(isize),
    Area(Rect),
    Screen(isize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Window(isize),
    Screen(isize),
}

/// A part of the canvas that comes from one window or one display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    kind: Kind,
    /// The box in the display. None = all that a person sees.
    from: Option<Rect>,
    /// The place on the canvas. None = in the middle.
    to: Option<Rect>,
    /// The value of normal white, only on an HDR display.
    pub white: Option<f32>,
}

impl Part {
    fn hz(&self) -> u32 {
        match self.kind {
            Kind::Screen(m) => hz(HMONITOR(m as _)),
            Kind::Window(h) => {
                hz(unsafe { MonitorFromWindow(window(h), MONITOR_DEFAULTTONEAREST) })
            }
        }
    }
}

fn monitor_rect(m: HMONITOR) -> Option<Rect> {
    let mut i = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    unsafe { GetMonitorInfoW(m, &mut i) }
        .as_bool()
        .then(|| i.rcMonitor.into())
}

fn window(h: isize) -> HWND {
    HWND(h as _)
}

/// The place of a window without the parts that nobody sees.
fn seen(h: HWND, size: (i32, i32)) -> Rect {
    let f = capture::frame(h);
    let s = capture::screen_at(pt((f.l + f.r) / 2, (f.t + f.b) / 2));
    let zoomed = unsafe { IsZoomed(h) }.as_bool();
    let edge = (capture::radius(h, s.scale) > 0.0) as i32;
    plan::window_part(size, f, zoomed.then_some(s.work), edge)
}

impl Aim {
    pub fn new(s: Source) -> Aim {
        match s {
            // Windows has no window to capture for the desktop and the taskbar.
            Source::Window(h) if capture::is_desktop(window(h)) => {
                let f = capture::frame(window(h));
                Aim::Area(capture::screen_at(pt(f.l, f.t)).rect)
            }
            Source::Window(h) if item(Kind::Window(h)).is_err() => {
                Aim::Area(capture::frame(window(h)))
            }
            Source::Window(h) => Aim::Window(h),
            Source::Area(r) => Aim::Area(r),
            Source::Screen(r) => {
                let m = capture::monitor(&r);
                // In a test, a "display" can be the half of a real one.
                match monitor_rect(m) {
                    Some(real) if real == r => Aim::Screen(m.0 as isize),
                    _ => Aim::Area(r),
                }
            }
        }
    }

    /// The size of the canvas. It stays the same for the whole recording.
    pub fn size(&self) -> Option<(i32, i32)> {
        let r = match *self {
            Aim::Window(h) => {
                let f = capture::frame(window(h));
                seen(window(h), (f.w(), f.h()))
            }
            Aim::Area(r) => r,
            Aim::Screen(m) => monitor_rect(HMONITOR(m as _))?,
        };
        (!r.empty()).then_some((r.w(), r.h()))
    }

    /// The scale of the display that shows most of it.
    pub fn scale(&self) -> f32 {
        let r = match *self {
            Aim::Window(h) => capture::frame(window(h)),
            Aim::Area(r) => r,
            Aim::Screen(m) => monitor_rect(HMONITOR(m as _)).unwrap_or_default(),
        };
        capture::screen_at(pt((r.l + r.r) / 2, (r.t + r.b) / 2)).scale
    }

    /// Where everything comes from now. This changes with the displays.
    pub fn parts(&self) -> Vec<Part> {
        match *self {
            Aim::Window(h) => {
                let m = unsafe { MonitorFromWindow(window(h), MONITOR_DEFAULTTONEAREST) };
                vec![Part {
                    kind: Kind::Window(h),
                    from: None,
                    to: None,
                    white: capture::hdr_white(m),
                }]
            }
            Aim::Screen(m) => vec![Part {
                kind: Kind::Screen(m),
                from: None,
                to: None,
                white: capture::hdr_white(HMONITOR(m as _)),
            }],
            Aim::Area(r) => {
                let mut out: Vec<Part> = Vec::new();
                for s in capture::screens() {
                    let m = capture::monitor(&s.rect);
                    let kind = Kind::Screen(m.0 as isize);
                    let Some(real) = monitor_rect(m) else {
                        continue;
                    };
                    let part = real.clip(&r);
                    if part.empty() || out.iter().any(|p| p.kind == kind) {
                        continue;
                    }
                    out.push(Part {
                        kind,
                        from: Some(part.shift(-real.l, -real.t)),
                        to: Some(part.shift(-r.l, -r.t)),
                        white: capture::hdr_white(m),
                    });
                }
                out
            }
        }
    }

    /// The rate of the fastest display that shows a part of it.
    pub fn hz(&self) -> u32 {
        self.parts().iter().map(Part::hz).max().unwrap_or(60)
    }

    pub fn gone(&self) -> bool {
        matches!(*self, Aim::Window(h) if !unsafe { IsWindow(Some(window(h))) }.as_bool())
    }
}

fn item(k: Kind) -> Result<GraphicsCaptureItem> {
    unsafe {
        let f = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        match k {
            Kind::Window(h) => f.CreateForWindow(window(h)),
            Kind::Screen(m) => f.CreateForMonitor(HMONITOR(m as _)),
        }
    }
}

/// Loads the parts of Windows that a capture needs. It captures nothing.
pub fn load(g: &Gpu) -> Result<()> {
    let m = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let item = item(Kind::Screen(m.0 as isize))?;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
        &g.rt,
        DirectXPixelFormat::B8G8R8A8UIntNormalized,
        1,
        item.Size()?,
    )?;
    pool.CreateCaptureSession(&item)?.Close()?;
    pool.Close()
}

/// Frames of a pool that Windows fills: one that we hold, one that waits, one in work. A fast
/// display needs more, because the start of the encoder can stop us for 20 ms.
fn buffers(part: &Part) -> i32 {
    if part.hz() > 75 { 5 } else { 3 }
}

/// The running capture of one part.
pub struct Tap<'a> {
    g: &'a Gpu,
    part: Part,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    /// The frames that are not on the canvas yet, with their times. The oldest is the first.
    pub held: VecDeque<(Direct3D11CaptureFrame, i64)>,
    closed: Arc<AtomicBool>,
}

impl<'a> Tap<'a> {
    /// `wake` is an event of Windows that each new frame sets.
    pub fn open(g: &'a Gpu, part: Part, pointer: bool, wake: HANDLE) -> Result<Tap<'a>> {
        let item = item(part.kind)?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &g.rt,
            Self::format(&part),
            buffers(&part),
            size,
        )?;
        let wake = wake.0 as isize;
        let ring = move || {
            let _ = unsafe { SetEvent(HANDLE(wake as _)) };
        };
        pool.FrameArrived(&TypedEventHandler::new(move |_, _| {
            ring();
            Ok(())
        }))?;
        let closed = Arc::new(AtomicBool::new(false));
        let mark = closed.clone();
        item.Closed(&TypedEventHandler::new(move |_, _| {
            mark.store(true, SeqCst);
            ring();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        session.SetIsCursorCaptureEnabled(pointer)?;
        let _ = session.SetIsBorderRequired(false);
        // Newer versions of Windows stop at 60 frames per second without this.
        let _ = session.SetMinUpdateInterval(crate::gfx::time(1));
        session.StartCapture()?;
        Ok(Tap {
            g,
            part,
            pool,
            session,
            size,
            held: VecDeque::new(),
            closed,
        })
    }

    fn format(part: &Part) -> DirectXPixelFormat {
        if part.white.is_some() {
            DirectXPixelFormat::R16G16B16A16Float
        } else {
            DirectXPixelFormat::B8G8R8A8UIntNormalized
        }
    }

    pub fn closed(&self) -> bool {
        self.closed.load(SeqCst)
    }

    /// Takes the new frames. With `newest`, all older ones go back.
    pub fn fetch(&mut self, newest: bool) -> Result<()> {
        while let Ok(f) = self.pool.TryGetNextFrame() {
            let size = f.ContentSize()?;
            if size != self.size && size.Width > 0 && size.Height > 0 {
                // The window or the display has a new size; this frame is cut off.
                self.size = size;
                self.held.clear();
                drop(f);
                let n = buffers(&self.part);
                self.pool
                    .Recreate(&self.g.rt, Self::format(&self.part), n, size)?;
                continue;
            }
            let time = f.SystemRelativeTime()?.duration;
            if newest {
                self.held.clear();
            }
            self.held.push_back((f, time));
        }
        Ok(())
    }

    /// Draws the first frame that waits, if there is one.
    pub fn draw(&mut self, canvas: &Canvas) -> Result<()> {
        let Some((f, _)) = self.held.pop_front() else {
            return Ok(());
        };
        let tex: ID3D11Texture2D = unsafe {
            f.Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?
        };
        let size = (self.size.Width, self.size.Height);
        let from = self.part.from.unwrap_or_else(|| match self.part.kind {
            Kind::Window(h) => seen(window(h), size),
            Kind::Screen(_) => Rect::new(0, 0, size.0, size.1),
        });
        let to = self
            .part
            .to
            .unwrap_or_else(|| plan::fit(from.w(), from.h(), canvas.size));
        if self.part.to.is_none() && to != Rect::new(0, 0, canvas.size.0, canvas.size.1) {
            // A window that got smaller leaves its old picture around it.
            canvas.clear(self.g);
        }
        let white = self.part.white.unwrap_or(0.0);
        canvas.draw(self.g, &tex, white, from, to)
    }
}

impl Drop for Tap<'_> {
    fn drop(&mut self) {
        self.held.clear();
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
