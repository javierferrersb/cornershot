//! The model of the video editor: which part of the time and of the picture stays, and what
//! a person did before. No Windows calls. All times are in units of 100 nanoseconds.

use super::mark::Bx;
use crate::geom::Rect;
use crate::record::mp4::Table;
use crate::record::plan::{SECOND, fps_of};

/// A shorter video is not useful.
const LEAST: i64 = SECOND / 10;
/// The smallest side of a video of Windows.
const LEAST_SIDE: i32 = 64;

/// The part that stays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    pub from: i64,
    pub until: i64,
    /// In pixels of the video, with even sides.
    pub area: Rect,
}

pub struct Reel {
    /// The times where a cut is possible: each frame. A still screen gives no frames, so
    /// there are times in the pauses too.
    stops: Vec<i64>,
    pub long: i64,
    pub size: (i32, i32),
    first: Cut,
    pub now: Cut,
    past: Vec<Cut>,
    next: Vec<Cut>,
}

impl Reel {
    pub fn new(t: &Table) -> Reel {
        let step = SECOND / fps_of(&t.times) as i64;
        let mut stops = Vec::with_capacity(t.times.len());
        let ends = t.times.iter().skip(1).chain([&t.long]);
        for (from, to) in t.times.iter().zip(ends) {
            let mut at = *from;
            while at == *from || at < to - step / 2 {
                stops.push(at);
                at += step;
            }
        }
        let first = Cut {
            from: stops[0],
            until: t.long,
            area: Rect::new(0, 0, t.size.0, t.size.1),
        };
        Reel {
            stops,
            long: t.long,
            size: t.size,
            first,
            now: first,
            past: Vec::new(),
            next: Vec::new(),
        }
    }

    pub fn all(&self) -> Bx {
        Bx::new(0.0, 0.0, self.size.0 as f32, self.size.1 as f32)
    }
    pub fn area(&self) -> Bx {
        let a = self.now.area;
        Bx::new(a.l as f32, a.t as f32, a.r as f32, a.b as f32)
    }

    // ------------------------------------------------------------ time

    fn before(&self, t: i64) -> usize {
        self.stops.partition_point(|s| *s <= t).saturating_sub(1)
    }
    /// The nearest place for a cut. The end of the video is one too.
    fn near(&self, t: i64) -> i64 {
        let i = self.before(t);
        let a = self.stops[i];
        let b = self.stops.get(i + 1).copied().unwrap_or(self.long);
        if t - a <= b - t { a } else { b }
    }
    /// The last frame that stays.
    pub fn last(&self) -> i64 {
        self.stops[self.before(self.now.until - 1)]
    }
    /// The frame at a time, inside of the part that stays.
    pub fn frame(&self, t: i64) -> i64 {
        self.stops[self.before(t)].clamp(self.now.from, self.last())
    }
    /// The frame that is `n` frames away.
    pub fn step(&self, t: i64, n: isize) -> i64 {
        let i = self.before(t).saturating_add_signed(n);
        self.frame(self.stops[i.min(self.stops.len() - 1)])
    }
    /// When the frame of this time goes.
    pub fn step_end(&self, t: i64) -> i64 {
        let next = self.stops.get(self.before(t) + 1);
        next.copied().unwrap_or(self.long)
    }
    pub fn cut_start(&mut self, t: i64) {
        let most = self.stops[self.before((self.now.until - LEAST).max(0))];
        self.now.from = self.near(t).min(most).max(self.stops[0]);
    }
    pub fn cut_end(&mut self, t: i64) {
        let least = self.now.from + LEAST;
        let i = self.stops.partition_point(|s| *s < least);
        let least = self.stops.get(i).copied().unwrap_or(self.long);
        self.now.until = self.near(t).max(least).min(self.long);
    }

    // ------------------------------------------------------------ area

    /// Keeps only this part of the picture.
    pub fn crop(&mut self, f: &Bx) {
        self.now.area = even(f, self.size);
    }

    // ------------------------------------------------------------ changes

    /// Notes a change. `old` is what was there before it.
    pub fn changed_from(&mut self, old: Cut) {
        if old != self.now {
            self.past.push(old);
            self.next.clear();
        }
    }
    pub fn undo(&mut self, forward: bool) -> bool {
        let (from, to) = if forward {
            (&mut self.next, &mut self.past)
        } else {
            (&mut self.past, &mut self.next)
        };
        let Some(c) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.now, c));
        true
    }
    pub fn can_undo(&self) -> (bool, bool) {
        (!self.past.is_empty(), !self.next.is_empty())
    }
    pub fn revert(&mut self) {
        let old = std::mem::replace(&mut self.now, self.first);
        self.changed_from(old);
    }
    pub fn changed(&self) -> bool {
        self.now != self.first
    }
}

/// The nearest box with whole pixels and even sides, because the encoder needs them.
fn even(f: &Bx, size: (i32, i32)) -> Rect {
    let side = |a: f32, b: f32, all: i32| {
        let least = LEAST_SIDE.min(all);
        let long = (((b - a) / 2.0).round() as i32 * 2).clamp(least, all & !1);
        let from = (a.round() as i32).clamp(0, all - long);
        (from, from + long)
    };
    let f = f.norm();
    let ((l, r), (t, b)) = (side(f.l, f.r, size.0), side(f.t, f.b, size.1));
    Rect::new(l, t, r, b)
}

/// A line of time on the screen, from `l` to `r` in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track {
    pub l: f32,
    pub r: f32,
    pub long: i64,
}

impl Track {
    pub fn to(&self, t: i64) -> f32 {
        self.l + (self.r - self.l) * (t as f64 / self.long.max(1) as f64) as f32
    }
    pub fn from(&self, x: f32) -> i64 {
        let u = ((x - self.l) / (self.r - self.l).max(1.0)).clamp(0.0, 1.0);
        (u as f64 * self.long as f64) as i64
    }
}

/// A time for people, with tenths of a second.
pub fn text(t: i64) -> String {
    let n = (t.max(0) + SECOND / 20) / (SECOND / 10);
    let (h, m, s, d) = (n / 36_000, n / 600 % 60, n / 10 % 60, n % 10);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{d}")
    } else {
        format!("{m}:{s:02}.{d}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEP: i64 = SECOND / 60;

    /// Two seconds with 60 frames each, then a still screen for two seconds.
    fn reel() -> Reel {
        Reel::new(&Table {
            times: (0..120).map(|n| n * STEP).collect(),
            long: 4 * SECOND,
            size: (1280, 720),
        })
    }

    #[test]
    fn frames_step_one_by_one_also_in_a_pause() {
        let r = reel();
        assert_eq!(r.step(0, -1), 0);
        assert_eq!(r.step(5 * STEP, 1), 6 * STEP);
        assert_eq!(r.step(5 * STEP + 3, -1), 4 * STEP);
        assert_eq!(r.step(200 * STEP, 1), 201 * STEP);
        assert!((r.last() - (4 * SECOND - STEP)).abs() < STEP);
        assert_eq!(r.step(r.last(), 1), r.last());
    }

    #[test]
    fn cuts_have_limits() {
        let mut r = reel();
        r.cut_start(SECOND + 3);
        assert_eq!(r.now.from, 60 * STEP);
        r.cut_end(SECOND);
        assert!(r.now.until - r.now.from >= LEAST);
        assert!(r.now.until - r.now.from < LEAST + STEP);
        r.cut_start(3 * SECOND);
        assert!(r.now.until - r.now.from >= LEAST && r.now.from < 60 * STEP + STEP);
        r.cut_end(99 * SECOND);
        assert_eq!(r.now.until, 4 * SECOND);
        r.cut_start(-SECOND);
        assert_eq!(r.now.from, 0);
        // No frame outside of the cut.
        r.cut_start(SECOND);
        r.cut_end(2 * SECOND);
        assert_eq!(r.step(SECOND, -1), 60 * STEP);
        assert_eq!(r.frame(3 * SECOND), r.last());
        assert!(r.last() < r.now.until);
    }

    #[test]
    fn a_very_short_video_stays_whole() {
        let mut r = Reel::new(&Table {
            times: vec![0],
            long: STEP,
            size: (100, 100),
        });
        r.cut_start(STEP);
        r.cut_end(0);
        assert!(!r.changed());
    }

    #[test]
    fn an_area_has_even_sides_inside_of_the_video() {
        let size = (1280, 720);
        let e = |l, t, r, b| even(&Bx::new(l, t, r, b), size);
        assert_eq!(e(10.4, 11.0, 211.3, 111.9), Rect::new(10, 11, 210, 111));
        assert_eq!(e(0.0, 0.0, 1280.0, 720.0), Rect::new(0, 0, 1280, 720));
        // A tiny one grows to what is possible, also at the edge.
        assert_eq!(
            e(1270.0, 700.0, 1280.0, 720.0),
            Rect::new(1216, 656, 1280, 720)
        );
        assert_eq!(e(1179.6, 0.0, 1279.5, 720.0), Rect::new(1180, 0, 1280, 720));
    }

    #[test]
    fn undo_and_redo() {
        let mut r = reel();
        let old = r.now;
        r.cut_start(SECOND);
        r.changed_from(old);
        let old = r.now;
        r.crop(&Bx::new(0.0, 0.0, 640.0, 360.0));
        r.changed_from(old);
        r.changed_from(r.now);
        let done = r.now;
        assert!(r.undo(false) && r.now == old && r.undo(false));
        assert!(!r.changed() && !r.undo(false));
        assert!(r.undo(true) && r.undo(true) && r.now == done);
        r.revert();
        assert!(!r.changed() && r.undo(false) && r.now == done);
    }

    #[test]
    fn places_on_the_line_of_time() {
        let t = Track {
            l: 100.0,
            r: 500.0,
            long: 8 * SECOND,
        };
        assert_eq!((t.to(0), t.to(2 * SECOND)), (100.0, 200.0));
        assert_eq!(t.from(300.0), 4 * SECOND);
        assert_eq!((t.from(0.0), t.from(900.0)), (0, 8 * SECOND));
    }

    #[test]
    fn times_as_text() {
        assert_eq!(text(0), "0:00.0");
        assert_eq!(text(SECOND * 1234 / 100), "0:12.3");
        assert_eq!(text(SECOND * 5996 / 100), "1:00.0");
        assert_eq!(text(3723 * SECOND), "1:02:03.0");
    }
}
