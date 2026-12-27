//! Puts the sound of the computer and of the microphone on one line of time. No Windows
//! calls.

use super::plan::SECOND;
use std::collections::VecDeque;

pub const RATE: i64 = 48_000;
/// Left and right.
pub type Frame = [f32; 2];

/// A packet this near to its place goes directly after the one before it: a gap of one
/// sample is a click.
const NEAR: i64 = RATE / 20;
/// From here on, one sample per packet more or less brings a slow or fast clock back.
const DRIFT: i64 = RATE / 200;
/// More than this is never kept.
const MOST: i64 = RATE * 10;

pub struct Mix {
    /// The time of the first sample.
    zero: i64,
    /// Samples that went out.
    gone: i64,
    sum: VecDeque<Frame>,
    /// Where the next packet of each source goes.
    heads: [Option<i64>; 2],
}

impl Mix {
    pub fn new(zero: i64) -> Mix {
        Mix {
            zero,
            gone: 0,
            sum: VecDeque::new(),
            heads: [None; 2],
        }
    }

    fn place(&self, time: i64) -> i64 {
        ((time - self.zero) as i128 * RATE as i128 / SECOND as i128) as i64
    }

    /// Adds a packet of `source` (0 or 1) whose first sample is from `time`.
    pub fn add(&mut self, source: usize, time: i64, packet: &[Frame]) {
        let want = self.place(time);
        let (mut at, mut skip, mut twice) = (want, 0, false);
        if let Some(head) = self.heads[source].filter(|h| (want - h).abs() < NEAR) {
            at = head;
            skip = (head - want > DRIFT) as usize;
            twice = want - head > DRIFT;
        }
        let packet = &packet[skip.min(packet.len())..];
        for f in packet.iter().chain(packet.last().filter(|_| twice)) {
            let i = at - self.gone;
            at += 1;
            if !(0..MOST).contains(&i) {
                continue;
            }
            let i = i as usize;
            if self.sum.len() <= i {
                self.sum.resize(i + 1, [0.0; 2]);
            }
            self.sum[i][0] += f[0];
            self.sum[i][1] += f[1];
        }
        self.heads[source] = Some(at);
    }

    /// All sound up to `time` that did not go out before, with silence where nothing
    /// played: the time of its first sample from zero, and the samples.
    pub fn take(&mut self, time: i64) -> Option<(i64, Vec<i16>)> {
        let n = (self.place(time) - self.gone).min(MOST);
        if n <= 0 {
            return None;
        }
        let at = self.gone as i128 * SECOND as i128 / RATE as i128;
        let mut out = Vec::with_capacity(n as usize * 2);
        for _ in 0..n {
            let f = self.sum.pop_front().unwrap_or_default();
            out.extend(f.map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16));
        }
        self.gone += n;
        Some((at as i64, out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: i64 = SECOND / 1000;

    #[test]
    fn silence_where_nothing_plays() {
        let mut m = Mix::new(5 * SECOND);
        let (at, s) = m.take(5 * SECOND + 10 * MS).unwrap();
        assert!(at == 0 && s == vec![0; 960]);
        assert!(m.take(5 * SECOND + 10 * MS).is_none());
        m.add(0, 5 * SECOND + 15 * MS, &[[0.5, -0.5]; 48]);
        let (at, s) = m.take(5 * SECOND + 20 * MS).unwrap();
        assert_eq!(at, 10 * MS);
        assert_eq!((s[478], s[480], s[481]), (0, 16383, -16383));
        assert_eq!(s[480 + 96], 0);
    }

    #[test]
    fn both_sources_add_up_without_an_overflow() {
        let mut m = Mix::new(0);
        m.add(0, 0, &[[0.25, 0.9]; 10]);
        m.add(1, 0, &[[0.25, 0.9]; 10]);
        let (_, s) = m.take(MS).unwrap();
        assert_eq!((s[0], s[1]), (16383, 32767));
    }

    #[test]
    fn packets_with_uneven_times_leave_no_gap() {
        let mut m = Mix::new(0);
        for n in 0..100 {
            let late = [0, 3000, -2500, 1000][n as usize % 4];
            m.add(0, n * 10 * MS + 100_000 + late, &[[0.5; 2]; 480]);
        }
        let (_, s) = m.take(SECOND).unwrap();
        let first = s.iter().position(|v| *v != 0).unwrap();
        assert!(first / 2 < 500, "{first}");
        assert!(s[first..].iter().all(|v| *v == 16383));
    }

    #[test]
    fn a_wrong_clock_never_goes_far() {
        // The device gives 480 samples for each 9.99 or 10.01 ms, for ten minutes.
        for step in [99_900, 100_100] {
            let mut m = Mix::new(0);
            for n in 0..60_000 {
                m.add(0, n * step, &[[0.1; 2]; 480]);
                m.take(n * step - 100 * MS);
                let far = m.heads[0].unwrap() - m.place((n + 1) * step);
                assert!(far.abs() < DRIFT + 20, "{step}: {far}");
            }
        }
    }

    #[test]
    fn late_and_very_early_sound_is_left_out() {
        let mut m = Mix::new(0);
        m.take(SECOND);
        m.add(0, 0, &[[1.0; 2]; 480]);
        m.add(1, 60 * SECOND, &[[1.0; 2]; 480]);
        assert!(m.sum.len() < 10);
        assert!(m.take(2 * SECOND).unwrap().1.iter().all(|v| *v == 0));
    }
}
