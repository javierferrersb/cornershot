//! The numbers of a recording: sizes, places and times. No Windows calls.

use crate::geom::Rect;
use serde::{Deserialize, Serialize};

/// 100 nanoseconds, the unit of all times here.
pub const SECOND: i64 = 10_000_000;
/// The frame rates to choose from, below that of the display.
const RATES: [u32; 9] = [24, 30, 50, 60, 90, 120, 144, 165, 240];

/// The frame rates for a display with `hz`. The display itself (0) is always one more.
pub fn rates(hz: u32) -> impl Iterator<Item = u32> {
    // A display with 59.94 Hz calls itself one with 59 or 60 Hz.
    RATES.into_iter().filter(move |r| r + 1 < hz)
}

/// Does this choice follow the display? One above the display does so too.
pub fn follows(chosen: u32, hz: u32) -> bool {
    chosen == 0 || chosen + 1 >= hz
}

/// How fast a recording goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    /// Frames per second.
    pub fps: u32,
    /// The shortest time between two frames.
    pub gap: i64,
}

impl Rate {
    /// `chosen` = 0 follows the display. No choice goes above the display.
    pub fn new(chosen: u32, hz: u32) -> Rate {
        let hz = hz.max(1);
        if follows(chosen, hz) {
            // The true rate can be a little above its name, and no frame may get lost.
            let gap = SECOND * 20 / (hz as i64 * 21);
            Rate { fps: hz, gap }
        } else {
            let gap = SECOND / chosen as i64;
            Rate { fps: chosen, gap }
        }
    }
    /// The same, when no more than `most` frames per second are possible.
    pub fn up_to(most: u32, chosen: u32, hz: u32) -> Rate {
        let r = Rate::new(chosen, hz);
        if r.fps > most { Rate::new(most, hz) } else { r }
    }
    /// How long one frame stays.
    pub fn frame(&self) -> i64 {
        SECOND / self.fps as i64
    }
}

/// The frame rate of a video from the times of its frames. A still screen gives only some
/// frames, so the short steps count, not the mean. Two frames of one moment count as one.
pub fn fps_of(times: &[i64]) -> u32 {
    let mut moments: Vec<i64> = Vec::with_capacity(times.len());
    for t in times {
        if moments.last().is_none_or(|m| t - m > SECOND / 400) {
            moments.push(*t);
        }
    }
    let mut steps: Vec<i64> = moments.windows(2).map(|w| w[1] - w[0]).collect();
    steps.sort_unstable();
    let step = steps.get(steps.len() / 5).copied().unwrap_or(SECOND / 30);
    ((SECOND + step / 2) / step.max(1)).clamp(10, 240) as u32
}

/// How much of the picture may get lost for a smaller file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Compression {
    Light,
    #[default]
    Normal,
    Strong,
}

/// Graphics cards write H.264 only up to this size.
const MOST_SIDE: i32 = 4096;
const MOST_AREA: i64 = 4096 * 2304;
/// A smaller picture is not possible in H.264 of Windows.
const LEAST_SIDE: i32 = 64;
/// Below this side, some graphics cards refuse the work.
pub const LEAST_FOR_CARD: i32 = 192;

/// The size of the video for a picture of `w` x `h` pixels, with no side above `most`.
/// Normally each pixel stays one pixel. The sides are even, because H.264 needs that.
pub fn video_size(w: i32, h: i32, most: i32) -> (i32, i32) {
    let (w, h) = (w.max(2), h.max(2));
    let least = w.min(h);
    if least < LEAST_SIDE {
        // Whole steps keep the pixels of a tiny area sharp.
        let k = (LEAST_SIDE + least - 1) / least;
        let side = |n: i32| (n * k).min(MOST_SIDE) & !1;
        return (side(w).max(LEAST_SIDE), side(h).max(LEAST_SIDE));
    }
    let side = most.min(MOST_SIDE) as f64 / w.max(h) as f64;
    let area = (MOST_AREA as f64 / (w as f64 * h as f64)).sqrt();
    let k = side.min(area).min(1.0);
    let even = |n: i32| (((n as f64 * k + 1e-6) as i32) & !1).max(LEAST_SIDE);
    (even(w), even(h))
}

/// Bits per second. Text needs clean edges, so this is more than for a film.
pub fn bit_rate(w: i32, h: i32, fps: u32, c: Compression) -> u32 {
    let (part, least, most) = match c {
        Compression::Light => (0.22, 8e6, 160e6),
        Compression::Normal => (0.1, 3e6, 100e6),
        Compression::Strong => (0.035, 1e6, 40e6),
    };
    // Frames that are nearer to each other differ less.
    let fast = (fps as f64 / 60.0).powf(0.6);
    let bits = w as f64 * h as f64 * 60.0 * fast * part;
    bits.clamp(least, most) as u32
}

/// Where a picture of `w` x `h` goes on a canvas: in the middle, and smaller if it is too
/// large. It never grows, so a window that shrinks stays sharp.
pub fn fit(w: i32, h: i32, canvas: (i32, i32)) -> Rect {
    let (w, h) = (w.max(1), h.max(1));
    let k = (canvas.0 as f64 / w as f64)
        .min(canvas.1 as f64 / h as f64)
        .min(1.0);
    let side = |n: i32| ((n as f64 * k).round() as i32).max(1);
    let (tw, th) = (side(w), side(h));
    let (l, t) = ((canvas.0 - tw) / 2, (canvas.1 - th) / 2);
    Rect::new(l, t, l + tw, t + th)
}

/// The part of a captured window that a person sees. `edge` is the line around a window
/// with round corners. A maximized window hangs over the edge of the screen.
pub fn window_part(size: (i32, i32), frame: Rect, work: Option<Rect>, edge: i32) -> Rect {
    let all = Rect::new(0, 0, size.0, size.1);
    let part = match work {
        Some(work) => frame.clip(&work).shift(-frame.l, -frame.t).clip(&all),
        None => Rect::new(edge, edge, size.0 - edge, size.1 - edge),
    };
    if part.empty() { all } else { part }
}

/// Windows sometimes gives a frame too late: then it has the time of the next one, and that one
/// comes about 1 ms after it. `before` has the times of the two frames before both. The answer
/// is the time that the late frame should have, if one is missing there. A film with 30 frames
/// per second has such holes all the time, so the frames before must come at the full rate.
pub fn missed(before: [i64; 2], t: i64, frame: i64) -> Option<i64> {
    let (full, gap) = (before[1] - before[0], t - before[1]);
    let hole = gap > frame * 3 / 2 && gap < frame * 5 / 2;
    (hole && full < frame * 3 / 2).then_some(before[1] + gap / 2)
}

/// Lets only so many frames per second through, as even as the display allows.
pub struct Pace {
    /// The shortest time between two frames. 0 lets all through.
    pub gap: i64,
    next: i64,
}

impl Pace {
    pub fn new(gap: i64) -> Pace {
        Pace { gap, next: 0 }
    }
    /// How long a frame from the time `t` must wait. 0 = write it now.
    pub fn wait(&self, t: i64) -> i64 {
        // A frame of a fast display can be a little early.
        let early = self.gap / 5;
        if t + early >= self.next {
            0
        } else {
            self.next - t
        }
    }
    /// A frame from the time `t` was written.
    pub fn wrote(&mut self, t: i64) {
        // Windows can send a frame two times. The second one, written before its turn, must
        // not make the next real frame too early.
        let turn = if self.wait(t) > 0 { t } else { self.next };
        let due = turn + self.gap;
        // After a pause the steps start again from here.
        self.next = if due <= t { t + self.gap } else { due };
    }
}

/// "0:07", "12:30", "1:02:03".
pub fn time_text(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_that_comes_two_times_costs_no_other() {
        let mut p = Pace::new(Rate::new(60, 60).gap);
        for i in 0..200 {
            let t = SECOND + i * SECOND / 60;
            assert_eq!(p.wait(t), 0, "frame {i}");
            p.wrote(t);
            if i % 3 == 0 {
                p.wrote(t);
            }
        }
    }

    #[test]
    fn a_late_frame_gets_its_time_back() {
        let frame = SECOND / 120;
        let at = |a: i64, b: i64, c: i64| missed([a, b].map(|n| n * frame), c * frame, frame);
        assert_eq!(at(1, 2, 4), Some(3 * frame));
        assert_eq!(at(1, 2, 3), None);
        assert_eq!(at(1, 2, 9), None);
        // Each second frame is new: no hole.
        assert_eq!(at(0, 2, 4), None);
    }

    #[test]
    fn two_frames_of_one_moment_do_not_change_the_rate() {
        let mut times = Vec::new();
        for i in 0..100 {
            times.push(i * SECOND / 60);
            if i % 4 == 0 {
                times.push(i * SECOND / 60 + SECOND / 1000);
            }
        }
        assert_eq!(fps_of(&times), 60);
    }

    #[test]
    fn no_gap_lets_all_through() {
        let mut p = Pace::new(0);
        for t in [5, 6, 6, 7] {
            assert_eq!(p.wait(t), 0);
            p.wrote(t);
        }
    }

    #[test]
    fn a_limit_keeps_the_steps_of_the_display() {
        // 60 on a display with 120 Hz takes each second frame, not a little more.
        assert_eq!(Rate::up_to(60, 60, 120).gap, SECOND / 60);
        assert_eq!(Rate::up_to(60, 0, 165).gap, SECOND / 60);
        assert_eq!(Rate::up_to(60, 0, 60), Rate::new(0, 60));
        assert_eq!(Rate::up_to(120, 0, 120), Rate::new(0, 120));
        assert_eq!(Rate::up_to(60, 30, 120), Rate::new(30, 120));
    }

    const GAP: i64 = SECOND / 60;

    #[test]
    fn video_has_a_size_that_h264_allows() {
        assert_eq!(video_size(1920, 1080, 4096), (1920, 1080));
        assert_eq!(video_size(1281, 721, 4096), (1280, 720));
        assert_eq!(video_size(2560, 1440, 1920), (1920, 1080));
        // An ultrawide display, a 5K and an 8K one, and a portrait one.
        assert_eq!(video_size(5120, 1440, 4096), (4096, 1152));
        for (w, h) in [
            (5120, 2880),
            (7680, 4320),
            (2160, 3840),
            (4000, 3999),
            (1, 1),
            (3, 5000),
            (300, 65),
            (9000, 70),
        ] {
            let (a, b) = video_size(w, h, 4096);
            assert!(a % 2 == 0 && b % 2 == 0, "{w}x{h}: {a}x{b}");
            assert!(a.min(b) >= LEAST_SIDE && a.max(b) <= MOST_SIDE);
            assert!(a as i64 * b as i64 <= MOST_AREA);
        }
        assert_eq!(video_size(40, 20, 4096), (160, 80));
    }

    #[test]
    fn a_window_that_changes_its_size_stays_complete() {
        assert_eq!(fit(800, 600, (800, 600)), Rect::new(0, 0, 800, 600));
        assert_eq!(fit(400, 300, (800, 600)), Rect::new(200, 150, 600, 450));
        assert_eq!(fit(1600, 600, (800, 600)), Rect::new(0, 150, 800, 450));
        let r = fit(5, 9000, (800, 600));
        assert!(r.w() == 1 && r.h() == 600);
    }

    #[test]
    fn window_without_its_edge() {
        let f = Rect::new(100, 100, 500, 400);
        assert_eq!(
            window_part((400, 300), f, None, 1),
            Rect::new(1, 1, 399, 299)
        );
        // Maximized: 8 pixels are outside the screen on each side.
        let (f, work) = (Rect::new(-8, -8, 1928, 1048), Rect::new(0, 0, 1920, 1040));
        assert_eq!(
            window_part((1936, 1056), f, Some(work), 1),
            Rect::new(8, 8, 1928, 1048)
        );
        assert_eq!(window_part((2, 2), f, None, 1), Rect::new(0, 0, 2, 2));
    }

    /// The frames that go into the video from a display with this rate, in one second.
    fn written(chosen: u32, hz: u32) -> Vec<i64> {
        let mut p = Pace::new(Rate::new(chosen, hz).gap);
        let all = (0..hz as i64).map(|n| n * SECOND / hz as i64);
        all.filter(|t| {
            let ok = p.wait(*t) == 0;
            if ok {
                p.wrote(*t);
            }
            ok
        })
        .collect()
    }

    #[test]
    fn frames_follow_the_choice_and_the_display() {
        for hz in [24, 30, 48, 50, 59, 60, 61] {
            assert_eq!(written(60, hz).len(), hz as usize, "{hz} Hz");
        }
        for hz in [59, 60, 75, 120, 144, 165, 240, 360, 500] {
            assert_eq!(written(0, hz).len(), hz as usize, "{hz} Hz");
            for fps in rates(hz) {
                let n = written(fps, hz).len() as i32;
                assert!((n - fps as i32).abs() <= 1, "{fps} at {hz} Hz gives {n}");
            }
        }
        // At 120 and 240 Hz the steps are all equal.
        for hz in [120, 240] {
            let t = written(60, hz);
            assert!(t.windows(2).all(|w| (w[1] - w[0] - SECOND / 60).abs() < 10));
        }
    }

    #[test]
    fn a_display_with_59_94_hz_loses_no_frame() {
        let mut p = Pace::new(Rate::new(60, 59).gap);
        for n in 0..6000 {
            let t = n * SECOND * 1001 / 60_000;
            assert_eq!(p.wait(t), 0);
            p.wrote(t);
        }
    }

    #[test]
    fn choices_stay_below_the_display() {
        assert_eq!(rates(60).collect::<Vec<_>>(), [24, 30, 50]);
        assert_eq!(rates(59).collect::<Vec<_>>(), [24, 30, 50]);
        assert_eq!(rates(120).collect::<Vec<_>>(), [24, 30, 50, 60, 90]);
        assert_eq!(Rate::new(240, 144).fps, 144);
        assert_eq!(Rate::new(0, 0).fps, 1);
    }

    #[test]
    fn stronger_compression_gives_a_smaller_file() {
        use Compression::*;
        for (w, h) in [(200, 100), (1920, 1080), (3840, 2160)] {
            for fps in [24, 60, 240] {
                let n = [Light, Normal, Strong].map(|c| bit_rate(w, h, fps, c));
                assert!(n[0] > n[1] && n[1] > n[2]);
            }
        }
    }

    #[test]
    fn a_pause_gives_no_burst_after_it() {
        let mut p = Pace::new(GAP);
        p.wrote(0);
        assert_eq!(p.wait(10 * SECOND), 0);
        p.wrote(10 * SECOND);
        assert!(p.wait(10 * SECOND + GAP / 2) > 0);
    }

    #[test]
    fn frame_rate_of_a_video() {
        let even = |fps: i64| (0..60).map(|n| n * SECOND / fps).collect::<Vec<_>>();
        for fps in [24, 30, 60, 144] {
            assert_eq!(fps_of(&even(fps)), fps as u32);
        }
        // Half of the time, nothing moves.
        let mut t = even(60);
        t.extend((2..20).map(|n| n * SECOND));
        assert_eq!(fps_of(&t), 60);
        assert_eq!(fps_of(&[0]), 30);
        assert_eq!(fps_of(&[0, 0, 0]), 30);
    }

    #[test]
    fn time_for_people() {
        let t = [0, 7, 65, 750, 3723, 36000].map(time_text);
        assert_eq!(t, ["0:00", "0:07", "1:05", "12:30", "1:02:03", "10:00:00"]);
    }
}
