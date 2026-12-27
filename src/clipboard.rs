//! The clipboard: pictures and text.

use crate::capture::header;
use crate::image::Image;
use std::os::windows::ffi::OsStrExt;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::*;
use windows::Win32::UI::Shell::DROPFILES;
use windows::core::*;

/// Another program can hold the clipboard for a moment, so this tries again.
fn open(hwnd: HWND, f: impl FnOnce() -> Result<()>) -> Result<()> {
    unsafe {
        let mut tries = 0;
        while let Err(e) = OpenClipboard(Some(hwnd)) {
            tries += 1;
            if tries > 20 {
                return Err(e);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let r = f();
        let _ = CloseClipboard();
        r
    }
}

unsafe fn put(format: u32, parts: &[&[u8]]) -> Result<()> {
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE, parts.iter().map(|p| p.len()).sum())?;
        let mut to = GlobalLock(mem) as *mut u8;
        if to.is_null() {
            return Err(Error::from_thread());
        }
        for p in parts {
            std::ptr::copy_nonoverlapping(p.as_ptr(), to, p.len());
            to = to.add(p.len());
        }
        let _ = GlobalUnlock(mem);
        SetClipboardData(format, Some(HANDLE(mem.0))).map(|_| ())
    }
}

/// Puts the picture on the clipboard as PNG (keeps the shadow) and as a plain bitmap.
pub fn copy(hwnd: HWND, img: &Image) -> Result<()> {
    let mut png = Vec::new();
    img.write_png(&mut png)
        .map_err(|e| Error::new(E_FAIL, e.to_string()))?;
    unsafe {
        open(hwnd, || {
            EmptyClipboard()?;
            put(RegisterClipboardFormatW(w!("PNG")), &[&png])?;
            let mut h = header(img.w, img.h).bmiHeader;
            h.biHeight = img.h;
            let head = std::slice::from_raw_parts(
                &h as *const _ as *const u8,
                size_of::<BITMAPINFOHEADER>(),
            );
            put(CF_DIB.0 as u32, &[head, &img.on_white_bottom_up()])
        })
    }
}

/// Copies a file, so that other programs can paste it.
pub fn copy_file(hwnd: HWND, file: &std::path::Path) -> Result<()> {
    let head = DROPFILES {
        pFiles: size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    // The list of names ends with an empty one.
    let names: Vec<u8> = file
        .as_os_str()
        .encode_wide()
        .chain([0, 0])
        .flat_map(u16::to_le_bytes)
        .collect();
    open(hwnd, || unsafe {
        EmptyClipboard()?;
        let head = std::slice::from_raw_parts(&raw const head as *const u8, size_of::<DROPFILES>());
        put(CF_HDROP.0 as u32, &[head, &names])
    })
}

pub fn copy_text(hwnd: HWND, text: &str) -> Result<()> {
    let wide: Vec<u8> = text
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect();
    open(hwnd, || unsafe {
        EmptyClipboard()?;
        put(CF_UNICODETEXT.0 as u32, &[&wide])
    })
}

pub fn text(hwnd: HWND) -> Option<String> {
    let mut out = None;
    let _ = open(hwnd, || unsafe {
        let h = GetClipboardData(CF_UNICODETEXT.0 as u32)?;
        let mem = HGLOBAL(h.0);
        let from = GlobalLock(mem) as *const u16;
        if !from.is_null() {
            let most = GlobalSize(mem) / 2;
            let all = std::slice::from_raw_parts(from, most);
            let n = all.iter().position(|u| *u == 0).unwrap_or(most);
            out = Some(String::from_utf16_lossy(&all[..n]));
            let _ = GlobalUnlock(mem);
        }
        Ok(())
    });
    out.filter(|t| !t.is_empty())
}

/// This number changes with each change of the clipboard.
pub fn number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
