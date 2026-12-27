//! The mouse pointer in a picture ("Show Mouse Pointer").
//!
//! During a selection the pointer is a crosshair, and the end of a drag is at the corner of the
//! area. So a picture shows the pointer of the moment when the capture started, for example on
//! the button that a person wants to show.

use crate::capture;
use crate::cursor;
use crate::geom::{Pt, Rect, pt};
use crate::image::Image;
use crate::system;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

/// A copy of a pointer and its place on the desktop.
pub struct Pointer {
    at: Pt,
    /// An HCURSOR that belongs to this copy. Every thread can use it.
    icon: isize,
}

impl Drop for Pointer {
    fn drop(&mut self) {
        let _ = unsafe { DestroyCursor(HCURSOR(self.icon as _)) };
    }
}

/// The pixels of a pointer: over black and over white, which also gives its opacity.
struct Art {
    w: i32,
    h: i32,
    hot: Pt,
    black: Vec<u8>,
    white: Vec<u8>,
}

impl Pointer {
    /// The pointer as it is now. None if it is hidden.
    pub fn now() -> Option<Pointer> {
        let mut c = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        unsafe { GetCursorInfo(&mut c) }.ok()?;
        let seen = c.flags.0 & CURSOR_SHOWING.0 != 0;
        seen.then(|| Pointer::copy(c.hCursor, pt(c.ptScreenPos.x, c.ptScreenPos.y)))?
    }

    /// The normal arrow at the place of the pointer.
    pub fn arrow() -> Option<Pointer> {
        Pointer::copy(cursor::system(IDC_ARROW), system::mouse())
    }

    fn copy(from: HCURSOR, at: Pt) -> Option<Pointer> {
        let own = [
            IDC_ARROW,
            IDC_IBEAM,
            IDC_HAND,
            IDC_WAIT,
            IDC_APPSTARTING,
            IDC_CROSS,
            IDC_HELP,
            IDC_NO,
            IDC_SIZEALL,
            IDC_SIZENS,
            IDC_SIZEWE,
            IDC_SIZENESW,
            IDC_SIZENWSE,
        ];
        let handle = HANDLE(from.0);
        let sized = |n: i32, how| unsafe { CopyImage(handle, IMAGE_CURSOR, n, n, how) };
        // Windows shows its own pointers in the size for the display. Apps make theirs so.
        let copy = if own.iter().any(|i| cursor::system(*i) == from) {
            let dpi = (capture::screen_at(at).scale * 96.0) as u32;
            let side = unsafe { GetSystemMetricsForDpi(SM_CXCURSOR, dpi) };
            let side = side * system::pointer_size() as i32 / 32;
            sized(side, LR_COPYFROMRESOURCE).or_else(|_| sized(0, IMAGE_FLAGS(0)))
        } else {
            sized(0, IMAGE_FLAGS(0))
        };
        let icon = copy.ok()?.0 as isize;
        Some(Pointer { at, icon })
    }

    fn art(&self) -> Option<Art> {
        let icon = HICON(self.icon as _);
        let (mut i, mut b) = (ICONINFO::default(), BITMAP::default());
        unsafe {
            GetIconInfo(icon, &mut i).ok()?;
            let size = size_of::<BITMAP>() as i32;
            GetObjectW(i.hbmMask.into(), size, Some(&mut b as *mut BITMAP as _));
            let _ = DeleteObject(i.hbmMask.into());
            let _ = DeleteObject(i.hbmColor.into());
        }
        // A pointer without colors has two masks, one above the other.
        let two = i.hbmColor.is_invalid();
        let (w, h) = (b.bmWidth, b.bmHeight / if two { 2 } else { 1 });
        let over = |back: ROP_CODE| {
            let img = capture::paint(w, h, 1.0, |dc, _| unsafe {
                let r: Result<()> = PatBlt(dc, 0, 0, w, h, back)
                    .ok()
                    .and_then(|_| DrawIconEx(dc, 0, 0, icon, w, h, 0, None, DI_NORMAL));
                r.is_ok()
            });
            img.map(|i| i.px)
        };
        Some(Art {
            w,
            h,
            hot: pt(i.xHotspot as i32, i.yHotspot as i32),
            black: over(BLACKNESS)?,
            white: over(WHITENESS)?,
        })
    }
}

impl Art {
    /// How much each pixel hides, 0 to 255.
    fn cover(&self, o: usize) -> i32 {
        // Pixels that turn the colors around (the text pointer) get a value of more than 255.
        // They become black.
        let c = |i: usize| 255 - (self.white[o + i] as i32 - self.black[o + i] as i32);
        c(0).max(c(1)).max(c(2)).clamp(0, 255)
    }
    fn is_turned(&self, o: usize) -> bool {
        self.white[o] < self.black[o]
    }

    /// The part with ink.
    fn ink(&self) -> Rect {
        let mut r = Rect::new(self.w, self.h, 0, 0);
        for i in (0..self.w * self.h).filter(|i| self.cover(*i as usize * 4) > 8) {
            let (x, y) = (i % self.w, i / self.w);
            r = Rect::new(r.l.min(x), r.t.min(y), r.r.max(x + 1), r.b.max(y + 1));
        }
        r
    }

    /// Draws with the active point at `at`.
    fn draw(&self, img: &mut Image, at: Pt) {
        let mut px = img.px.clone();
        let (l, t) = (at.x - self.hot.x, at.y - self.hot.y);
        for y in t.max(0)..(t + self.h).min(img.h) {
            for x in l.max(0)..(l + self.w).min(img.w) {
                let from = (((y - t) * self.w + x - l) * 4) as usize;
                let to = ((y * img.w + x) * 4) as usize;
                let a = self.cover(from);
                for c in 0..4 {
                    let ink = match c {
                        3 => a,
                        _ if self.is_turned(from) => 0,
                        _ => self.black[from + c] as i32,
                    };
                    let old = px[to + c] as i32;
                    px[to + c] = (ink + (old * (255 - a) + 127) / 255).min(255) as u8;
                }
            }
        }
        *img = img.drawn_over(px);
    }
}

/// The pointers that a picture can show.
pub struct Pointers {
    /// At the start of the capture.
    pub first: Option<Pointer>,
    /// At its end.
    pub last: Option<Pointer>,
}

impl Pointers {
    /// For a capture without a selection.
    pub fn now() -> Pointers {
        Pointers {
            first: None,
            last: Pointer::now(),
        }
    }

    /// Draws the pointer on a picture of the part `r` of the desktop. If the start is outside,
    /// it shows the end. `pull` moves the end into the picture.
    pub fn draw(&self, img: &mut Image, r: &Rect, pull: bool) {
        let first = self.first.as_ref().filter(|p| r.has(p.at));
        let pull = pull && first.is_none();
        let Some(p) = first.or(self.last.as_ref()) else {
            return;
        };
        let Some(art) = p.art() else { return };
        let mut at = pt(p.at.x - r.l, p.at.y - r.t);
        if pull {
            let (ink, hot) = (art.ink(), art.hot);
            at.x = at.x.min(img.w - (ink.r - hot.x)).max(hot.x - ink.l);
            at.y = at.y.min(img.h - (ink.b - hot.y)).max(hot.y - ink.t);
        }
        art.draw(img, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: i32, y: i32) -> Option<Pointer> {
        // A file, because another program can make the pointers of the system invisible.
        let file = windows::core::w!("C:\\Windows\\Cursors\\aero_arrow.cur");
        Pointer::copy(unsafe { LoadCursorFromFileW(file) }.ok()?, pt(x, y))
    }
    /// The part of a grey picture that changed.
    fn changed(p: &Pointers, pull: bool) -> Rect {
        let mut img = Image::black(200, 100, 1.0);
        img.px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| {
            *p = [90, 90, 90, 255];
        });
        p.draw(&mut img, &Rect::new(1000, 500, 1200, 600), pull);
        assert!(img.opaque());
        let mut r = Rect::new(200, 100, 0, 0);
        for (i, q) in img.px.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i as i32 % 200, i as i32 / 200);
            if *q != [90, 90, 90, 255] {
                r = Rect::new(r.l.min(x), r.t.min(y), r.r.max(x + 1), r.b.max(y + 1));
            }
        }
        r
    }

    #[test]
    fn a_picture_shows_the_pointer_of_the_start() {
        let p = |first, last| Pointers { first, last };
        let r = changed(&p(at(1050, 520), at(1200, 600)), true);
        assert!((r.l - 50).abs() < 4 && (r.t - 20).abs() < 4, "{r:?}");
        // The start is outside: the end moves in, and all of it is visible.
        let r = changed(&p(at(10, 10), at(1200, 600)), true);
        assert!(r.r > 196 && r.b > 96 && r.w() >= 8 && r.h() >= 14, "{r:?}");
        // A pointer on another display stays there.
        assert!(changed(&p(None, at(10, 10)), false).empty());
    }
}
