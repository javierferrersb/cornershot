//! Reads pixels. GDI takes the screen: it is the fastest, most of all when other programs
//! use every core. Windows.Graphics.Capture takes what GDI cannot: covered windows and HDR
//! light.

use crate::geom::{Pt, Rect};
use crate::image::{Image, Light, ROUND};
use crate::log;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::WinRT::Direct3D11::*;
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

impl From<POINT> for Pt {
    fn from(p: POINT) -> Pt {
        Pt { x: p.x, y: p.y }
    }
}
impl From<RECT> for Rect {
    fn from(r: RECT) -> Rect {
        Rect::new(r.left, r.top, r.right, r.bottom)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub rect: Rect,
    /// Without the taskbar.
    pub work: Rect,
    pub scale: f32,
}

/// All displays, the main one first.
pub fn screens() -> Vec<Screen> {
    unsafe extern "system" fn add(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
        unsafe {
            let out = &mut *(l.0 as *mut Vec<(bool, Screen)>);
            let mut i = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(m, &mut i).as_bool() {
                let (mut x, mut y) = (96, 96);
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
                let s = Screen {
                    rect: i.rcMonitor.into(),
                    work: i.rcWork.into(),
                    scale: x as f32 / 96.0,
                };
                out.push((i.dwFlags & MONITORINFOF_PRIMARY == 0, s));
            }
        }
        true.into()
    }
    let mut v: Vec<(bool, Screen)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut v as *mut _ as isize));
    }
    v.sort_by_key(|s| s.0);
    let real = v.into_iter().map(|s| s.1).collect();
    if crate::debug() { pretend(real) } else { real }
}

/// For tests: CORNERSHOT_SCREENS=1,2 divides the main display into two displays side by
/// side, with the scales 100 % and 200 %. No setting of Windows must change for it.
fn pretend(real: Vec<Screen>) -> Vec<Screen> {
    let set = std::env::var("CORNERSHOT_SCREENS").unwrap_or_default();
    let scales: Vec<f32> = set.split(',').filter_map(|s| s.parse().ok()).collect();
    let (Some(main), false) = (real.first(), scales.is_empty()) else {
        return real;
    };
    let w = main.rect.w() / scales.len() as i32;
    let part = |(i, scale): (usize, &f32)| {
        let l = main.rect.l + i as i32 * w;
        let side = Rect::new(l, main.rect.t, l + w, main.rect.b);
        Screen {
            rect: side,
            work: main.work.clip(&side),
            scale: *scale,
        }
    };
    scales.iter().enumerate().map(part).collect()
}

pub fn screen_at(p: Pt) -> Screen {
    let all = screens();
    all.iter()
        .find(|s| s.rect.has(p))
        .or(all.first())
        .copied()
        .unwrap_or(Screen {
            rect: Rect::new(0, 0, 1, 1),
            work: Rect::new(0, 0, 1, 1),
            scale: 1.0,
        })
}

/// Notifications (also Start and Search), and the quick settings panel (Win+A).
const PANELS: [PCWSTR; 2] = [w!("Windows.UI.Core.CoreWindow"), w!("ControlCenterWindow")];

pub fn is_panel(h: HWND) -> bool {
    let name = class_name(h);
    PANELS.iter().any(|c| {
        unsafe { c.as_wide() }
            .iter()
            .copied()
            .eq(name.encode_utf16())
    })
}

/// The small Windows panels in front of all apps, such as notifications. Our window
/// cannot go in front of these. The normal window list leaves them out, so this asks
/// by class.
pub fn notifications(work: &Rect) -> Vec<Rect> {
    let mut out = Vec::new();
    for class in PANELS {
        let mut last = None;
        while let Ok(h) = unsafe { FindWindowExW(None, last, class, None) } {
            if h.is_invalid() {
                break;
            }
            last = Some(h);
            let (mut r, mut hidden) = (RECT::default(), 0u32);
            unsafe {
                let _ = GetWindowRect(h, &mut r);
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hidden as *mut u32 as _, 4);
            }
            let r: Rect = r.into();
            // Start and Search use the first class too, but they are as wide as the screen.
            let small = r.h() > 0 && r.w() > 1 && r.w() < work.w() * 9 / 10;
            let seen = hidden == 0 && unsafe { IsWindowVisible(h) }.as_bool();
            if small && seen && !r.clip(work).empty() {
                out.push(r);
            }
        }
    }
    out
}

pub fn desktop_bounds() -> Rect {
    unsafe {
        let (x, y) = (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
        );
        Rect::new(
            x,
            y,
            x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    }
}

pub fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Draws into a memory bitmap and returns its pixels as opaque.
pub fn paint(w: i32, h: i32, scale: f32, f: impl FnOnce(HDC, HDC) -> bool) -> Option<Image> {
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(
            Some(screen),
            &header(w, h),
            DIB_RGB_COLORS,
            &mut bits,
            None,
            0,
        );
        let mut out = None;
        if let Ok(bmp) = bmp {
            let old = SelectObject(dc, bmp.into());
            if f(dc, screen) {
                let _ = GdiFlush();
                let mut px =
                    std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
                px.as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|p| p[3] = 255);
                out = Some(Image {
                    w,
                    h,
                    px,
                    scale,
                    light: Vec::new(),
                });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
        }
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out
    }
}

pub fn area(cam: Option<&Camera>, r: Rect) -> Option<Image> {
    if r.empty() {
        return None;
    }
    let scale = screen_at(Pt {
        x: (r.l + r.r) / 2,
        y: (r.t + r.b) / 2,
    })
    .scale;
    // On an HDR display, GDI makes the light of HDR apps too bright.
    cam.filter(|_| has_hdr(&r))
        .and_then(|c| {
            c.screens(r, scale)
                .map_err(|e| log(&format!("screen capture: {e}")))
                .ok()
        })
        .or_else(|| old_area(r, scale))
}

/// Is a part of `r` on an HDR display?
fn has_hdr(r: &Rect) -> bool {
    screens()
        .iter()
        .any(|s| !s.rect.clip(r).empty() && hdr_white(monitor(&s.rect)).is_some())
}

pub fn monitor(r: &Rect) -> HMONITOR {
    unsafe {
        MonitorFromRect(
            &RECT {
                left: r.l,
                top: r.t,
                right: r.r,
                bottom: r.b,
            },
            MONITOR_DEFAULTTONEAREST,
        )
    }
}

fn old_area(r: Rect, scale: f32) -> Option<Image> {
    paint(r.w(), r.h(), scale, |dc, screen| unsafe {
        BitBlt(
            dc,
            0,
            0,
            r.w(),
            r.h(),
            Some(screen),
            r.l,
            r.t,
            SRCCOPY | CAPTUREBLT,
        )
        .is_ok()
    })
}

// ---------------------------------------------------------------- windows

fn attribute<T: Default>(h: HWND, a: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut v = T::default();
    unsafe { DwmGetWindowAttribute(h, a, &mut v as *mut T as _, size_of::<T>() as u32) }
        .ok()
        .map(|_| v)
}

/// The visible edge of a window, without the invisible resize border.
pub fn frame(h: HWND) -> Rect {
    if let Some(r) = attribute::<RECT>(h, DWMWA_EXTENDED_FRAME_BOUNDS) {
        return r.into();
    }
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(h, &mut r) };
    r.into()
}

pub fn class_name(h: HWND) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}

pub fn is_desktop(h: HWND) -> bool {
    matches!(class_name(h).as_str(), "Progman" | "WorkerW")
}

/// The windows that a person can see, from front to back, until `f` says that it is enough.
fn each_window(mut f: impl FnMut(HWND) -> bool) {
    unsafe extern "system" fn look(h: HWND, l: LPARAM) -> BOOL {
        unsafe {
            let f = &mut *(l.0 as *mut &mut dyn FnMut(HWND) -> bool);
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let skip = !IsWindowVisible(h).as_bool()
                || IsIconic(h).as_bool()
                || pid == GetCurrentProcessId()
                || ex & WS_EX_TRANSPARENT.0 != 0
                || attribute::<u32>(h, DWMWA_CLOAKED).unwrap_or(0) != 0;
            (skip || f(h)).into()
        }
    }
    let mut f: &mut dyn FnMut(HWND) -> bool = &mut f;
    // EnumWindows also reports an "error" when the callback stops it.
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&mut f as *mut _ as isize)) };
}

/// The top window under the pointer.
pub fn window_at(p: Pt) -> Option<HWND> {
    let mut found = None;
    each_window(|h| {
        if frame(h).has(p) {
            found = Some(h);
        }
        found.is_none()
    });
    found
}

/// The windows of which at least a part is not behind others. The desktop and the taskbar
/// are not in the list: their pictures come from the screen.
fn seen_windows() -> Vec<HWND> {
    let (mut out, mut front) = (Vec::new(), Vec::new());
    let all = desktop_bounds();
    each_window(|h| {
        let r = frame(h).clip(&all);
        let layered = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & WS_EX_LAYERED.0 != 0;
        if !r.empty() && !is_desktop(h) && !r.is_covered(&front) {
            if class_name(h) != "Shell_TrayWnd" {
                out.push(h);
            }
            // A layered window can be clear.
            if !layered {
                front.push(r);
            }
        }
        true
    });
    out
}

/// Corner radius on screen, in pixels. Maximized windows and the taskbar are square.
pub fn radius(h: HWND, scale: f32) -> f32 {
    let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
    let f = frame(h);
    let fills_screen = screen_at(Pt {
        x: (f.l + f.r) / 2,
        y: (f.t + f.b) / 2,
    })
    .rect
    .w() <= f.w();
    let rounded = style & (WS_THICKFRAME.0 | WS_CAPTION.0) != 0 || class_name(h) == "#32768";
    if rounded && !fills_screen && !unsafe { IsZoomed(h) }.as_bool() {
        ROUND * scale
    } else {
        0.0
    }
}

/// On an HDR display: the value of normal white, where 1.0 is 80 nits. None on others.
pub fn hdr_white(m: HMONITOR) -> Option<f32> {
    unsafe {
        let mut i = MONITORINFOEXW::default();
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(m, &mut i as *mut _ as *mut MONITORINFO).as_bool() {
            return None;
        }
        let (mut np, mut nm) = (0, 0);
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut np, &mut nm)
            .ok()
            .ok()?;
        let mut paths = vec![DISPLAYCONFIG_PATH_INFO::default(); np as usize];
        let mut modes = vec![DISPLAYCONFIG_MODE_INFO::default(); nm as usize];
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut np,
            paths.as_mut_ptr(),
            &mut nm,
            modes.as_mut_ptr(),
            None,
        )
        .ok()
        .ok()?;
        for p in &paths[..np as usize] {
            let mut name = DISPLAYCONFIG_SOURCE_DEVICE_NAME::default();
            name.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            name.header.size = size_of_val(&name) as u32;
            name.header.adapterId = p.sourceInfo.adapterId;
            name.header.id = p.sourceInfo.id;
            if DisplayConfigGetDeviceInfo(&mut name.header) != 0
                || name.viewGdiDeviceName != i.szDevice
            {
                continue;
            }
            let mut color = DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO::default();
            color.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
            color.header.size = size_of_val(&color) as u32;
            color.header.adapterId = p.targetInfo.adapterId;
            color.header.id = p.targetInfo.id;
            // Bit 1: advanced color is on.
            if DisplayConfigGetDeviceInfo(&mut color.header) != 0 || color.Anonymous.value & 2 == 0
            {
                return None;
            }
            let mut white = DISPLAYCONFIG_SDR_WHITE_LEVEL::default();
            white.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SDR_WHITE_LEVEL;
            white.header.size = size_of_val(&white) as u32;
            white.header.adapterId = p.targetInfo.adapterId;
            white.header.id = p.targetInfo.id;
            let ok = DisplayConfigGetDeviceInfo(&mut white.header) == 0 && white.SDRWhiteLevel > 0;
            return Some(if ok {
                white.SDRWhiteLevel as f32 / 1000.0
            } else {
                1.0
            });
        }
        None
    }
}

/// Holds the capture device, so that only the first use pays for its creation.
pub struct Camera {
    d3d: ID3D11Device,
    rt: IDirect3DDevice,
}

impl Camera {
    pub fn new() -> Result<Self> {
        let d3d = crate::gfx::d3d_device()?;
        let rt =
            unsafe { CreateDirect3D11DeviceFromDXGIDevice(&d3d.cast::<IDXGIDevice>()?)? }.cast()?;
        Ok(Camera { d3d, rt })
    }

    /// The part `r` of the desktop, which can be on more than one display.
    fn screens(&self, r: Rect, scale: f32) -> Result<Image> {
        let mut out: Option<Image> = None;
        for s in screens() {
            let part = s.rect.clip(&r);
            if part.empty() {
                continue;
            }
            let m = monitor(&s.rect);
            let item = unsafe {
                factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?
                    .CreateForMonitor(m)?
            };
            let from = part.shift(-s.rect.l, -s.rect.t);
            let img = self.grab(&item, Some(from), hdr_white(m), scale)?;
            if (img.w, img.h) != (part.w(), part.h()) {
                return Err(Error::new(E_FAIL, "the display changed"));
            }
            if part == r {
                return Ok(img);
            }
            out.get_or_insert_with(|| Image::black(r.w(), r.h(), scale))
                .put(&img, part.l - r.l, part.t - r.t);
        }
        out.ok_or(Error::new(E_FAIL, "no display there"))
    }

    fn window(&self, h: HWND, scale: f32) -> Result<Image> {
        let item = window_item(h)?;
        let m = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
        self.grab(&item, None, hdr_white(m), scale)
    }

    /// One frame of `item`, or only its part `part`.
    fn grab(
        &self,
        item: &GraphicsCaptureItem,
        part: Option<Rect>,
        white: Option<f32>,
        scale: f32,
    ) -> Result<Image> {
        let look = self.look_at(item, white)?;
        let (tex, size) = look.frame()?;
        self.read(&tex, size, part, white, scale)
    }

    fn look_at(&self, item: &GraphicsCaptureItem, white: Option<f32>) -> Result<Look> {
        let format = if white.is_some() {
            DirectXPixelFormat::R16G16B16A16Float
        } else {
            DirectXPixelFormat::B8G8R8A8UIntNormalized
        };
        let pool =
            Direct3D11CaptureFramePool::CreateFreeThreaded(&self.rt, format, 1, item.Size()?)?;
        let session = pool.CreateCaptureSession(item)?;
        let _ = session.SetIsCursorCaptureEnabled(false);
        let _ = session.SetIsBorderRequired(false);
        session.StartCapture()?;
        Ok(Look { pool, session })
    }

    /// Copies a frame, or a part of it, from the graphics card to the memory.
    fn read(
        &self,
        tex: &ID3D11Texture2D,
        size: (i32, i32),
        part: Option<Rect>,
        white: Option<f32>,
        scale: f32,
    ) -> Result<Image> {
        unsafe {
            let all = Rect::new(0, 0, size.0, size.1);
            let r = part.map_or(all, |p| p.clip(&all));
            if r.empty() {
                return Err(Error::new(E_FAIL, "empty frame"));
            }
            let (w, h) = (r.w(), r.h());
            let copy = self.copy(tex, &r, true)?;
            let ctx = self.d3d.GetImmediateContext()?;
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            let n = (w * h * 4) as usize;
            let row = |y: usize| (m.pData as *const u8).add(y * m.RowPitch as usize);
            let img = if let Some(white) = white {
                let mut px = Vec::<u16>::with_capacity(n);
                for y in 0..h as usize {
                    px.extend_from_slice(std::slice::from_raw_parts(row(y).cast(), w as usize * 4));
                }
                Image::from_light(Light::new(w, h, px, white), scale)
            } else {
                let mut px = Vec::<u8>::with_capacity(n);
                for y in 0..h as usize {
                    px.extend_from_slice(std::slice::from_raw_parts(row(y), w as usize * 4));
                }
                if part.is_some() {
                    px.as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .for_each(|p| p[3] = 255);
                }
                Image {
                    w,
                    h,
                    px,
                    scale,
                    light: Vec::new(),
                }
            };
            ctx.Unmap(&copy, 0);
            Ok(img)
        }
    }

    /// Our own copy of a part of a frame, for the processor (`read`) or for later.
    fn copy(&self, tex: &ID3D11Texture2D, r: &Rect, read: bool) -> Result<ID3D11Texture2D> {
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            tex.GetDesc(&mut d);
            d.Width = r.w() as u32;
            d.Height = r.h() as u32;
            (d.Usage, d.CPUAccessFlags) = if read {
                (D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32)
            } else {
                (D3D11_USAGE_DEFAULT, 0)
            };
            d.BindFlags = 0;
            d.MiscFlags = 0;
            let mut copy = None;
            self.d3d.CreateTexture2D(&d, None, Some(&mut copy))?;
            let copy = copy.ok_or(Error::from(E_FAIL))?;
            let from = D3D11_BOX {
                left: r.l as u32,
                top: r.t as u32,
                front: 0,
                right: r.r as u32,
                bottom: r.b as u32,
                back: 1,
            };
            let ctx = self.d3d.GetImmediateContext()?;
            ctx.CopySubresourceRegion(&copy, 0, 0, 0, 0, tex, 0, Some(&from));
            Ok(copy)
        }
    }

    /// Takes all windows that a person can see, as they are now. The pictures stay in the
    /// memory of the graphics card until one of them is necessary.
    pub fn hold(&self) -> Vec<Still> {
        let start = |h: HWND| -> Result<_> {
            let about = About::of(h);
            let item = window_item(h)?;
            let white = hdr_white(unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) });
            Ok((about, white, self.look_at(&item, white)?))
        };
        // All of them start first, and only then the first one must wait.
        let all: Vec<_> = seen_windows()
            .into_iter()
            .filter_map(|h| Some((h, start(h).ok()?)))
            .collect();
        let keep = |(h, (about, white, look)): (HWND, (About, Option<f32>, Look))| {
            let (tex, size) = look.frame().ok()?;
            let all = Rect::new(0, 0, size.0, size.1);
            Some(Still {
                hwnd: h.0 as isize,
                about,
                white,
                size,
                tex: self.copy(&tex, &all, false).ok()?,
            })
        };
        all.into_iter().filter_map(keep).collect()
    }
}

fn window_item(h: HWND) -> Result<GraphicsCaptureItem> {
    unsafe { factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(h) }
}

/// A capture that runs, until it is dropped.
struct Look {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
}

impl Look {
    /// The first frame and its size.
    fn frame(&self) -> Result<(ID3D11Texture2D, (i32, i32))> {
        let t = std::time::Instant::now();
        let frame = loop {
            if let Ok(f) = self.pool.TryGetNextFrame() {
                break f;
            }
            if t.elapsed().as_millis() > 600 {
                return Err(Error::new(E_FAIL, "no frame"));
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        let size = frame.ContentSize()?;
        let mut d = D3D11_TEXTURE2D_DESC::default();
        let tex: ID3D11Texture2D = unsafe {
            frame
                .Surface()?
                .cast::<IDirect3DDxgiInterfaceAccess>()?
                .GetInterface()?
        };
        unsafe { tex.GetDesc(&mut d) };
        let (w, h) = (d.Width as i32, d.Height as i32);
        Ok((tex, (size.Width.min(w), size.Height.min(h))))
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// What the picture of a window needs to know about it.
#[derive(Clone, Copy)]
struct About {
    frame: Rect,
    screen: Screen,
    radius: f32,
    full: bool,
}

impl About {
    fn of(h: HWND) -> About {
        let frame = frame(h);
        let screen = screen_at(frame.mid());
        About {
            frame,
            screen,
            radius: radius(h, screen.scale),
            full: unsafe { IsZoomed(h) }.as_bool(),
        }
    }
}

/// A window as it was at one moment.
pub struct Still {
    pub hwnd: isize,
    about: About,
    white: Option<f32>,
    size: (i32, i32),
    tex: ID3D11Texture2D,
}

fn print_window(h: HWND, scale: f32) -> Option<Image> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    let (all, f) = (Rect::from(r), frame(h));
    if all.empty() {
        return None;
    }
    let i = paint(all.w(), all.h(), scale, |dc, _| unsafe {
        PrintWindow(h, dc, PRINT_WINDOW_FLAGS(2)).as_bool()
    })?;
    Some(i.crop(f.l - all.l, f.t - all.t, f.w(), f.h()))
}

/// A whole window, also the parts behind other windows, with round corners and a shadow. `still` is its
/// picture from an earlier moment. `more` draws on the picture of the place that it gets.
pub fn window(
    cam: Option<&Camera>,
    h: HWND,
    still: Option<&Still>,
    shadow: bool,
    more: impl FnOnce(&mut Image, &Rect),
) -> Option<Image> {
    let old = still.zip(cam).and_then(|(s, c)| {
        let k = s.about.screen.scale;
        let img = c.read(&s.tex, s.size, None, s.white, k);
        let img = img.map_err(|e| log(&format!("still picture: {e}"))).ok()?;
        Some((img, s.about))
    });
    let (mut img, about) = match old {
        Some(o) => o,
        None => {
            let about = About::of(h);
            let (f, k) = (about.frame, about.screen.scale);
            let desktop = is_desktop(h);
            if desktop || class_name(h) == "Shell_TrayWnd" {
                let r = if desktop { about.screen.rect } else { f };
                let mut img = area(cam, r)?;
                more(&mut img, &r);
                return Some(img);
            }
            let grabbed = cam.and_then(|c| {
                c.window(h, k)
                    .map_err(|e| log(&format!("window capture: {e}")))
                    .ok()
            });
            let img = grabbed
                .or_else(|| print_window(h, k))
                .or_else(|| area(cam, f))?;
            (img, about)
        }
    };
    let (f, r) = (about.frame, about.radius);
    more(&mut img, &f);
    if about.full {
        // A maximized window hangs over the screen edge by the width of its border.
        let v = f.clip(&about.screen.work);
        if v.w() < img.w || v.h() < img.h {
            img = img.crop((v.l - f.l).max(0), (v.t - f.t).max(0), v.w(), v.h());
        }
    } else if r > 0.0 {
        // The outer pixel is the Windows border line; our own line replaces it.
        img = img.crop(1, 1, img.w - 2, img.h - 2);
    }
    (img.w > 0 && img.h > 0).then(|| img.as_window(r, shadow))
}
