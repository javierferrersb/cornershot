//! A drag of an edge of the window. The panel gets its new size on the stage, one time for
//! each frame of the display. The real window changes only at the end, because Windows would
//! show its new size and our new drawing in different frames.

use super::flight::Flight;
use super::mark::p;
use super::shell::Window;
use crate::geom::{Pt, Rect};
use crate::gfx::*;
use crate::system::mouse;
use std::time::Instant;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct Sizing {
    /// Which edges move: -1 is left or top, 1 is right or bottom.
    side: (i32, i32),
    from: Pt,
    start: Rect,
    now: Rect,
    least: (i32, i32),
    room: (f32, f32),
    frames: u32,
    begin: Instant,
}

/// The edges for an answer to WM_NCHITTEST. None for all other places.
pub fn side_of(hit: u32) -> Option<(i32, i32)> {
    Some(match hit {
        HTLEFT => (-1, 0),
        HTRIGHT => (1, 0),
        HTTOP => (0, -1),
        HTBOTTOM => (0, 1),
        HTTOPLEFT => (-1, -1),
        HTTOPRIGHT => (1, -1),
        HTBOTTOMLEFT => (-1, 1),
        HTBOTTOMRIGHT => (1, 1),
        _ => return None,
    })
}

/// The box after its edges moved by `d`. The other edges stay.
fn pulled(r: &Rect, side: (i32, i32), d: Pt, least: (i32, i32)) -> Rect {
    let axis = |a: i32, b: i32, side: i32, d: i32, least: i32| match side {
        -1 => ((a + d).min(b - least), b),
        1 => (a, (b + d).max(a + least)),
        _ => (a, b),
    };
    let (l, right) = axis(r.l, r.r, side.0, d.x, least.0);
    let (t, bottom) = axis(r.t, r.b, side.1, d.y, least.1);
    Rect::new(l, t, right, bottom)
}

impl Sizing {
    /// The size of the drawing surfaces, for a panel of this size.
    pub fn surface(&self, w: f32, h: f32) -> (f32, f32) {
        (self.room.0.max(w), self.room.1.max(h))
    }
}

/// A drag of an edge, for each editor.
pub trait Resize: Window {
    fn start_size(&mut self, side: (i32, i32)) {
        ok(self.land());
        if let Err(e) = self.open_stage() {
            return ok(Err(e));
        }
        let (r, work) = (self.rect(), self.work());
        self.sizing = Some(Sizing {
            side,
            from: mouse(),
            start: r,
            now: r,
            least: self.least_size(),
            room: (work.w() as f32, work.h() as f32),
            frames: 0,
            begin: Instant::now(),
        });
        unsafe { SetCapture(self.hwnd) };
        self.tick();
    }

    fn frame_of_size(&mut self) {
        let Some(s) = &mut self.sizing else { return };
        s.frames += 1;
        let m = mouse();
        let d = Pt {
            x: m.x - s.from.x,
            y: m.y - s.from.y,
        };
        let (now, last) = (pulled(&s.start, s.side, d, s.least), s.now);
        // The stage needs a moment until it shows.
        if s.frames < 3 || now == last {
            return;
        }
        s.now = now;
        if last == s.start {
            ok(self.go_on_stage(&now));
        }
        self.show_size(&now);
    }

    fn show_size(&mut self, r: &Rect) {
        self.size = (r.w() as f32, r.h() as f32);
        ok(self.layout());
        if let Some(s) = &self.stage {
            let (x, y) = s.spot(r);
            ok(s.carrier.SetOffset(v3(x, y)));
        }
    }

    /// The button is up. `keep` = false goes back to the size of the start.
    fn end_size(&mut self, keep: bool) {
        let Some(s) = self.sizing.take() else { return };
        let _ = unsafe { ReleaseCapture() };
        let ms = s.begin.elapsed().as_millis();
        crate::log(&format!("new size: {} frames in {ms} ms", s.frames));
        let r = if keep { s.now } else { s.start };
        // Without the drag, the picture is sharp again.
        self.show_size(&r);
        let how = SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.hwnd, None, r.l, r.t, r.w(), r.h(), how) };
        self.follow();
        let moved = self.stage.as_ref().map(|s| s.carrier.Children());
        if let Some(Ok(c)) = moved
            && c.Count().unwrap_or(0) == 0
        {
            return self.drop_stage();
        }
        ok(self.land());
        let k = self.scale_here();
        if k != self.k {
            let q = self.screen_point(p(0.0, 0.0));
            let side = |n: i32| (n as f32 * k / self.k) as i32;
            self.rescale(k, Rect::new(q.x, q.y, q.x + side(r.w()), q.y + side(r.h())));
        }
    }
}

impl<T: Window + ?Sized> Resize for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_edges_stay() {
        let r = Rect::new(100, 100, 500, 400);
        let d = |x, y| Pt { x, y };
        let least = (200, 150);
        assert_eq!(
            pulled(&r, (-1, 0), d(-50, 9), least),
            Rect::new(50, 100, 500, 400)
        );
        assert_eq!(
            pulled(&r, (1, 1), d(20, 30), least),
            Rect::new(100, 100, 520, 430)
        );
        // It stops at the least size, and does not push the other edge.
        assert_eq!(
            pulled(&r, (-1, -1), d(900, 900), least),
            Rect::new(300, 250, 500, 400)
        );
        assert_eq!(
            pulled(&r, (1, 0), d(-900, 0), least),
            Rect::new(100, 100, 300, 400)
        );
    }
}
