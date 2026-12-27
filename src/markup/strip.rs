//! The row below a video: the button that plays, a strip of small pictures with a handle at
//! each end, and the time. All places are in pixels of the window.

use super::icons;
use super::mark::{Bx, P, p};
use super::parts::{ROUND, STRONG, TOOL, icon, plate, solid};
use super::reel::{Cut, Track};
use crate::gfx::*;
use crate::theme::Colors;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::core::*;

/// The height of the row, in points. The margin of the window is above it.
pub const BELOW: f32 = 56.0;
const HIGH: f32 = 44.0;
const EDGE: f32 = 12.0;
const BUTTON: f32 = 36.0;
/// The width of a handle.
const GRIP: f32 = 11.0;
const TEXT: f32 = 12.5;
/// The bar for the present time, with its shadow.
pub const LINE: (f32, f32) = (9.0, HIGH + 12.0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Play,
    Start,
    End,
    /// The strip between the handles, and beside them.
    Time,
}

#[derive(Clone, Copy, Debug)]
pub struct Row {
    pub k: f32,
    pub play: Bx,
    /// The strip with its handles.
    pub strip: Bx,
    pub track: Track,
    text: P,
}

impl Row {
    /// `words` is the width of the longest time, in pixels.
    pub fn new(w: f32, h: f32, k: f32, words: f32, long: i64) -> Row {
        let t = (h - BELOW * k).round();
        let mid = t + HIGH * k / 2.0;
        let play = Bx::around(p((EDGE + BUTTON / 2.0) * k, mid), BUTTON * k, BUTTON * k);
        let l = (play.r + 10.0 * k).round();
        let r = (w - words - (EDGE + 16.0) * k).round();
        let strip = Bx::new(l, t, r, t + (HIGH * k).round());
        let g = (GRIP * k).round();
        Row {
            k,
            play,
            strip,
            track: Track {
                l: l + g,
                r: r - g,
                long,
            },
            text: p(r + 14.0 * k, mid - TEXT * 0.67 * k),
        }
    }

    pub fn hit(&self, q: P, c: &Cut) -> Option<Spot> {
        if self.play.has(q) {
            return Some(Spot::Play);
        }
        if !self.strip.grow(4.0 * self.k).has(q) {
            return None;
        }
        // A handle is easier to take than it looks, and the nearer one wins.
        let (a, z) = (self.track.to(c.from), self.track.to(c.until));
        let (g, more) = (GRIP * self.k, 5.0 * self.k);
        let start = q.x > a - g - more && q.x < a + more;
        let end = q.x > z - more && q.x < z + g + more;
        Some(match (start, end) {
            (true, true) if q.x < (a + z) / 2.0 => Spot::Start,
            (_, true) => Spot::End,
            (true, _) => Spot::Start,
            _ => Spot::Time,
        })
    }

    /// The place of the bar for the present time.
    pub fn line_at(&self, t: i64) -> (f32, f32) {
        let (w, h) = (LINE.0 * self.k, LINE.1 * self.k);
        let x = self.track.to(t) - w / 2.0;
        (x, self.strip.mid().y - h / 2.0)
    }

    pub fn paint_line(pen: &Pen, k: f32) -> Result<()> {
        let (w, h) = (LINE.0 * k, LINE.1 * k);
        let bar = |n: f32, c| {
            let (l, t) = (w / 2.0 - n, 2.0 * k - n + 1.5 * k);
            pen.fill(l, t, 2.0 * n, h - 2.0 * t, n, c)
        };
        bar(2.6 * k, [0.0, 0.0, 0.0, 0.35])?;
        bar(1.5 * k, [1.0; 4])
    }

    /// The small pictures and the handles. `picture` gives the one for a time, with the part
    /// of it that stays; `form` is the width of that part divided by its height.
    pub fn paint_strip(
        &self,
        pen: &Pen,
        c: &Colors,
        cut: &Cut,
        hot: Option<Spot>,
        form: f32,
        picture: impl Fn(i64) -> (ID2D1Bitmap1, Bx),
    ) -> Result<()> {
        let (s, k, t) = (self.strip, self.k, self.track);
        let (w, h) = (s.w(), s.h());
        pen.fill(s.l, s.t, w, h, ROUND * k, c.button)?;
        // Whole tiles, as near to the form of the video as they can be.
        let n = ((t.r - t.l) / (h * form).max(8.0 * k)).round().max(1.0);
        let wide = (t.r - t.l) / n;
        let all = rf(t.l, s.t, t.r - t.l, h);
        pen.inside(&all, || {
            for i in 0..n as i32 {
                let l = t.l + wide * i as f32;
                let (b, from) = picture(t.from(l + wide / 2.0));
                // The picture fills its tile; what is too much goes.
                let part = (wide / h) / (from.w() / from.h());
                let (fw, fh) = (from.w() * part.min(1.0), from.h() / part.max(1.0));
                let f = Bx::around(from.mid(), fw, fh);
                let from = rf(f.l, f.t, f.w(), f.h());
                let to = rf(l, s.t, wide + 0.5, h);
                let how = windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_LINEAR;
                unsafe {
                    pen.ctx
                        .DrawBitmap(&b, Some(&to), 1.0, how, Some(&from), None)
                };
            }
            Ok(())
        })?;
        // What goes away is pale.
        let g = (GRIP * k).round();
        let (a, z) = (t.to(cut.from).round(), t.to(cut.until).round());
        let mut pale = c.pane;
        pale[3] = 0.72;
        for (l, r) in [(t.l, a - g), (z + g, t.r)] {
            if r > l {
                pen.fill(l, s.t, r - l, h, 0.0, pale)?;
            }
        }
        // The frame and its handles are one shape.
        let line = (2.0 * k).round();
        for y in [s.t, s.b - line] {
            pen.fill(a, y, z - a, line, 0.0, c.accent)?;
        }
        for (l, spot) in [(a - g, Spot::Start), (z, Spot::End)] {
            let r = 4.0 * k;
            pen.fill(l, s.t, g, h, r, c.accent)?;
            // The inner side has no round corners.
            let inner = if spot == Spot::Start { l + g - r } else { l };
            pen.fill(inner, s.t, r, h, 0.0, c.accent)?;
            let wide = if hot == Some(spot) { 3.0 } else { 2.0 } * k;
            let high = 14.0 * k;
            let (x, y) = (l + (g - wide) / 2.0, s.mid().y - high / 2.0);
            pen.fill(x, y, wide, high, wide / 2.0, c.on)?;
        }
        Ok(())
    }

    /// The button and the two times.
    #[allow(clippy::too_many_arguments)]
    pub fn paint_side(
        &self,
        pen: &Pen,
        c: &Colors,
        playing: bool,
        hot: bool,
        down: bool,
        now: &str,
        long: &str,
    ) -> Result<()> {
        let k = self.k;
        let b = self.play;
        let b = Bx::new(b.l / k, b.t / k, b.r / k, b.b / k);
        plate(pen, &b, k, c, hot, down, false)?;
        // These two signs are small in their box, so that box is larger than for a tool.
        let size = TOOL * 1.35;
        let at = b.mid() - p(size / 2.0, size / 2.0);
        if playing {
            icon(pen, icons::PAUSE, at, size, k, c.ink, 2.6)?;
        } else {
            solid(pen, icons::PLAY, at, size, k, c.ink, STRONG)?;
        }
        let (size, at) = (TEXT * k, self.text);
        let w = pen.text_width(now, size)?;
        let more = 60.0 * k;
        pen.text(now, at.x, at.y, w + more, size * 2.0, size, false, c.ink)?;
        let long = format!(" / {long}");
        pen.text(
            &long,
            at.x + w,
            at.y,
            w + more,
            size * 2.0,
            size,
            false,
            c.dim,
        )
    }

    /// The width of the two times, for a video of this length.
    pub fn words(g: &Gfx, k: f32, long: &str) -> f32 {
        let s = format!("{long} / {long}");
        g.text_width(&s, TEXT * k).unwrap_or(96.0 * k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Rect;

    #[test]
    fn places_in_the_row() {
        for k in [1.0, 1.25, 2.0, 3.0] {
            let row = Row::new(520.0 * k, 400.0 * k, k, 96.0 * k, 1000);
            let mut c = Cut {
                from: 0,
                until: 1000,
                area: Rect::new(0, 0, 2, 2),
            };
            let y = row.strip.mid().y;
            let at = |x: f32, c: &Cut| row.hit(p(x, y), c);
            assert_eq!(row.hit(row.play.mid(), &c), Some(Spot::Play));
            assert!(row.play.r < row.strip.l && row.strip.b < 400.0 * k);
            assert_eq!(at(row.strip.l + 1.0, &c), Some(Spot::Start));
            assert_eq!(at(row.strip.r - 1.0, &c), Some(Spot::End));
            assert_eq!(at(row.strip.mid().x, &c), Some(Spot::Time));
            assert_eq!(at(row.strip.r + 20.0 * k, &c), None);
            // Both handles stay possible when they are very near.
            (c.from, c.until) = (500, 501);
            let x = row.track.to(500);
            assert_eq!(at(x - 6.0 * k, &c), Some(Spot::Start));
            assert_eq!(at(x + 7.0 * k, &c), Some(Spot::End));
        }
    }
}
