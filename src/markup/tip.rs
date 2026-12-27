//! The small label that names a button after the pointer rests on it.

use super::pop::Place;
use crate::gfx::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

pub struct Tip {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    _pic: Picture,
}

impl Tip {
    /// In points.
    pub const HEIGHT: f32 = 25.0;

    /// It stands below the point of `place`.
    pub fn open(g: &Gfx, hwnd: HWND, text: &str, place: &Place) -> Result<Tip> {
        let Place {
            at,
            k,
            work,
            theme: c,
        } = *place;
        let size = 12.0 * k;
        let w = (g.text_width(text, size)? + 18.0 * k).ceil();
        let h = (Self::HEIGHT * k).round();
        let (target, root) = g.attach(hwnd)?;
        let pic = g.picture(w, h)?;
        pic.draw(|p| {
            let (r, line) = if c.cupertino() {
                (6.0 * k, c.line)
            } else {
                (4.0 * k, c.ring)
            };
            p.fill(0.0, 0.0, w, h, r, c.solid())?;
            p.frame(0.5, 0.5, w - 1.0, h - 1.0, r, 1.0, line)?;
            p.text(text, 0.0, 0.0, w, h, size, true, c.ink)
        })?;
        root.Children()?.InsertAtTop(&pic.sprite)?;
        let (wi, hi) = (w as i32, h as i32);
        let l = (at.x - wi / 2).clamp(work.l + 4, (work.r - wi - 4).max(work.l + 4));
        let t = at.y.min(work.b - hi - 4);
        unsafe {
            let how = SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(hwnd, Some(HWND_TOP), l, t, wi, hi, how)?;
        }
        root.SetOpacity(0.0)?;
        g.fade(&root, 1.0, 110)?;
        Ok(Tip {
            hwnd,
            _target: target,
            _pic: pic,
        })
    }
}

impl Drop for Tip {
    fn drop(&mut self) {
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}
