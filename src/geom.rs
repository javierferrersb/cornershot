//! Pixel geometry and the selection drag. No Windows calls, so all of it is tested directly.

use serde::{Deserialize, Serialize};

/// The last place of the mouse over a list. Windows also reports a move when only a window
/// behind the list moves. Such a report must not change the line that the keys chose.
#[derive(Default)]
pub struct Moves<T>(Option<T>);

impl<T: Copy + PartialEq> Moves<T> {
    /// True if the mouse is at a new place.
    pub fn new_place(&mut self, at: T) -> bool {
        self.0.replace(at) != Some(at)
    }
    /// The mouse left the list.
    pub fn left(&mut self) {
        self.0 = None;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}

pub fn pt(x: i32, y: i32) -> Pt {
    Pt { x, y }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub l: i32,
    pub t: i32,
    pub r: i32,
    pub b: i32,
}

impl Rect {
    pub fn new(l: i32, t: i32, r: i32, b: i32) -> Self {
        Rect { l, t, r, b }
    }
    pub fn from_points(a: Pt, b: Pt) -> Self {
        Rect::new(a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
    }
    pub fn w(&self) -> i32 {
        self.r - self.l
    }
    pub fn h(&self) -> i32 {
        self.b - self.t
    }
    pub fn empty(&self) -> bool {
        self.w() <= 0 || self.h() <= 0
    }
    pub fn has(&self, p: Pt) -> bool {
        p.x >= self.l && p.x < self.r && p.y >= self.t && p.y < self.b
    }
    pub fn clip(&self, o: &Rect) -> Rect {
        Rect::new(
            self.l.max(o.l),
            self.t.max(o.t),
            self.r.min(o.r),
            self.b.min(o.b),
        )
    }
    pub fn mid(&self) -> Pt {
        pt((self.l + self.r) / 2, (self.t + self.b) / 2)
    }
    /// Do the other boxes together cover all of this one?
    pub fn is_covered(&self, by: &[Rect]) -> bool {
        if self.empty() {
            return true;
        }
        let Some((o, rest)) = by.split_first() else {
            return false;
        };
        let c = self.clip(o);
        if c.empty() {
            return self.is_covered(rest);
        }
        // What is left above, below, left and right of the common part.
        [
            Rect::new(self.l, self.t, self.r, c.t),
            Rect::new(self.l, c.b, self.r, self.b),
            Rect::new(self.l, c.t, c.l, c.b),
            Rect::new(c.r, c.t, self.r, c.b),
        ]
        .iter()
        .all(|p| p.is_covered(rest))
    }
    pub fn shift(&self, dx: i32, dy: i32) -> Rect {
        Rect::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    /// Moves the rectangle inside `o` without a change of size.
    pub fn keep_in(&self, o: &Rect) -> Rect {
        let dx = (o.l - self.l).max(0) + (o.r - self.r).min(0);
        let dy = (o.t - self.t).max(0) + (o.b - self.b).min(0);
        self.shift(dx, dy)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub space: bool,
    pub shift: bool,
    pub alt: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

/// A drag with modifier keys: Space moves the selection, Shift changes
/// one axis only, Alt (Option) grows it from the centre.
#[derive(Clone, Debug)]
pub struct Selection {
    anchor: Pt,
    cur: Pt,
    last: Pt,
    shift_from: Option<Pt>,
    axis: Option<Axis>,
    alt: bool,
}

impl Selection {
    pub fn new(p: Pt) -> Self {
        Selection {
            anchor: p,
            cur: p,
            last: p,
            shift_from: None,
            axis: None,
            alt: false,
        }
    }

    pub fn update(&mut self, p: Pt, m: Mods) {
        let d = pt(p.x - self.last.x, p.y - self.last.y);
        self.last = p;
        self.alt = m.alt;
        if m.space {
            for q in [&mut self.anchor, &mut self.cur] {
                q.x += d.x;
                q.y += d.y;
            }
            if let Some(f) = &mut self.shift_from {
                f.x += d.x;
                f.y += d.y;
            }
            return;
        }
        if !m.shift {
            self.shift_from = None;
            self.axis = None;
            self.cur = p;
            return;
        }
        let from = *self.shift_from.get_or_insert(p);
        if self.axis.is_none() {
            let (dx, dy) = ((p.x - from.x).abs(), (p.y - from.y).abs());
            if dx.max(dy) >= 3 {
                self.axis = Some(if dx >= dy { Axis::X } else { Axis::Y });
            }
        }
        match self.axis {
            Some(Axis::X) => self.cur.x = p.x,
            Some(Axis::Y) => self.cur.y = p.y,
            None => {}
        }
    }

    pub fn rect(&self) -> Rect {
        let a = self.anchor;
        let c = self.cur;
        if self.alt {
            Rect::from_points(pt(2 * a.x - c.x, 2 * a.y - c.y), c)
        } else {
            Rect::from_points(a, c)
        }
    }
}

/// The part of the adjustable selection that the pointer holds (toolbar mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grip {
    pub l: bool,
    pub t: bool,
    pub r: bool,
    pub b: bool,
}

impl Grip {
    pub const MOVE: Grip = Grip {
        l: true,
        t: true,
        r: true,
        b: true,
    };

    pub fn at(rect: &Rect, p: Pt, slop: i32) -> Option<Grip> {
        let outer = Rect::new(rect.l - slop, rect.t - slop, rect.r + slop, rect.b + slop);
        if !outer.has(p) {
            return None;
        }
        let l = (p.x - rect.l).abs() <= slop;
        let r = !l && (p.x - rect.r).abs() <= slop;
        let t = (p.y - rect.t).abs() <= slop;
        let b = !t && (p.y - rect.b).abs() <= slop;
        if l || t || r || b {
            Some(Grip { l, t, r, b })
        } else {
            Some(Grip::MOVE)
        }
    }

    pub fn drag(&self, start: &Rect, dx: i32, dy: i32, bounds: &Rect) -> Rect {
        if *self == Grip::MOVE {
            return start.shift(dx, dy).keep_in(bounds);
        }
        let mut r = *start;
        if self.l {
            r.l += dx;
        }
        if self.r {
            r.r += dx;
        }
        if self.t {
            r.t += dy;
        }
        if self.b {
            r.b += dy;
        }
        Rect::from_points(pt(r.l, r.t), pt(r.r, r.b)).clip(bounds)
    }
}

/// The size of the floating thumbnail: the image fits in the box and keeps its shape.
pub fn thumb_size(w: i32, h: i32, scale: f32) -> (f32, f32) {
    let (mw, mh) = (192.0 * scale, 142.0 * scale);
    let k = (mw / w as f32).min(mh / h as f32).min(1.0);
    (
        (w as f32 * k).round().max(1.0),
        (h as f32 * k).round().max(1.0),
    )
}

/// A place for a new window near `r`, where it does not hide the windows that are open.
/// Without such a place, the answer is `r`.
pub fn beside(r: Rect, open: &[Rect], step: i32, work: &Rect) -> Rect {
    // An open window is easy to find if a strip of it looks out on one side.
    let good = |r: &Rect| {
        open.iter().all(|o| {
            o.l <= r.l - step || o.t <= r.t - step || o.r >= r.r + step || o.b >= r.b + step
        })
    };
    let far = work.w().max(work.h()) / step.max(1);
    let ways = [(1, 1), (-1, -1), (1, -1), (-1, 1)];
    ways.into_iter()
        .flat_map(|(x, y)| (0..=far).map(move |n| r.shift(x * n * step, y * n * step)))
        .find(|r| r.clip(work) == *r && good(r))
        .unwrap_or(r)
}

/// Where the thumbnail window (w x h) goes: the bottom right corner, or above the
/// notifications that are there, or to their left when there is no room above.
pub fn corner(work: Rect, w: i32, h: i32, busy: &[Rect]) -> Pt {
    let mut at = Pt {
        x: work.r - w,
        y: work.b - h,
    };
    let hit = |at: Pt| {
        let me = Rect::new(at.x, at.y, at.x + w, at.y + h);
        busy.iter().find(|b| !me.clip(b).empty())
    };
    // Each step clears one panel; a stack needs one step for each.
    for _ in 0..=busy.len() {
        match hit(at) {
            None => return at,
            Some(b) if b.t - h >= work.t => at.y = b.t - h,
            Some(_) => break,
        }
    }
    let left = busy.iter().map(|b| b.l).min().unwrap_or(work.r);
    Pt {
        x: (left - w).max(work.l),
        y: work.b - h,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_mouse_does_not_choose() {
        let mut m = Moves::default();
        assert!(m.new_place(pt(5, 5)));
        assert!(!m.new_place(pt(5, 5)));
        assert!(m.new_place(pt(5, 6)));
        m.left();
        assert!(m.new_place(pt(5, 6)));
    }

    const NONE: Mods = Mods {
        space: false,
        shift: false,
        alt: false,
    };
    const SPACE: Mods = Mods {
        space: true,
        ..NONE
    };
    const SHIFT: Mods = Mods {
        shift: true,
        ..NONE
    };
    const ALT: Mods = Mods { alt: true, ..NONE };

    #[test]
    fn a_new_window_hides_no_open_one() {
        let work = Rect::new(0, 0, 1920, 1040);
        let r = Rect::new(500, 200, 1400, 800);
        assert_eq!(beside(r, &[], 30, &work), r);
        // The second and the third go down and to the right.
        let two = beside(r, &[r], 30, &work);
        assert_eq!(two, r.shift(30, 30));
        assert_eq!(beside(r, &[r, two], 30, &work), r.shift(60, 60));
        // A small one in the middle of a large one: the large one must go far enough.
        let small = Rect::new(800, 400, 1100, 600);
        let far = beside(r, &[small], 30, &work);
        assert!(far.clip(&work) == far && (small.t <= far.t - 30 || small.b >= far.b + 30));
        // A window as large as the display has no other place.
        assert_eq!(beside(work, &[r], 30, &work), work);
    }

    #[test]
    fn drag_in_any_direction() {
        let mut s = Selection::new(pt(100, 100));
        s.update(pt(40, 160), NONE);
        assert_eq!(s.rect(), Rect::new(40, 100, 100, 160));
    }

    #[test]
    fn space_moves_and_then_resize_continues() {
        let mut s = Selection::new(pt(10, 10));
        s.update(pt(60, 40), NONE);
        s.update(pt(80, 50), SPACE);
        assert_eq!(s.rect(), Rect::new(30, 20, 80, 50));
        s.update(pt(100, 100), NONE);
        assert_eq!(s.rect(), Rect::new(30, 20, 100, 100));
    }

    #[test]
    fn shift_locks_the_first_axis() {
        let mut s = Selection::new(pt(0, 0));
        s.update(pt(50, 50), NONE);
        s.update(pt(50, 50), SHIFT);
        s.update(pt(90, 55), SHIFT);
        s.update(pt(120, 300), SHIFT);
        assert_eq!(s.rect(), Rect::new(0, 0, 120, 50));
        s.update(pt(120, 300), NONE);
        assert_eq!(s.rect(), Rect::new(0, 0, 120, 300));
    }

    #[test]
    fn alt_grows_from_the_centre() {
        let mut s = Selection::new(pt(100, 100));
        s.update(pt(130, 110), ALT);
        assert_eq!(s.rect(), Rect::new(70, 90, 130, 110));
        s.update(pt(130, 110), NONE);
        assert_eq!(s.rect(), Rect::new(100, 100, 130, 110));
    }

    #[test]
    fn grips() {
        let r = Rect::new(100, 100, 300, 200);
        let all = Rect::new(0, 0, 1000, 1000);
        assert_eq!(Grip::at(&r, pt(200, 150), 8), Some(Grip::MOVE));
        assert_eq!(Grip::at(&r, pt(50, 50), 8), None);
        let g = Grip::at(&r, pt(302, 198), 8).unwrap();
        assert_eq!(g.drag(&r, 10, 20, &all), Rect::new(100, 100, 310, 220));
        let g = Grip::at(&r, pt(99, 150), 8).unwrap();
        assert_eq!(g.drag(&r, 250, 9, &all), Rect::new(300, 100, 350, 200));
        assert_eq!(
            Grip::MOVE.drag(&r, -500, 0, &all),
            Rect::new(0, 100, 200, 200)
        );
    }

    #[test]
    fn boxes_cover_a_box_together() {
        let r = Rect::new(0, 0, 100, 100);
        let (left, right) = (Rect::new(-5, 0, 60, 100), Rect::new(50, -5, 200, 100));
        assert!(!r.is_covered(&[]) && !r.is_covered(&[left]));
        assert!(r.is_covered(&[left, right]) && r.is_covered(&[right, left]));
        // One line of pixels stays visible.
        assert!(!r.is_covered(&[left, Rect::new(61, 0, 100, 100)]));
    }

    #[test]
    fn thumbnail_keeps_shape() {
        assert_eq!(thumb_size(2560, 1440, 1.0), (192.0, 108.0));
        assert_eq!(thumb_size(3000, 2, 1.0), (192.0, 1.0));
        assert_eq!(thumb_size(100, 60, 1.0), (100.0, 60.0));
    }

    #[test]
    fn thumbnail_avoids_notifications() {
        let work = Rect::new(0, 0, 2560, 1392);
        let at = |busy: &[Rect]| {
            let p = corner(work, 246, 146, busy);
            (p.x, p.y)
        };
        let toast = Rect::new(2164, 1240, 2560, 1392);
        let second = Rect::new(2164, 1088, 2560, 1240);
        assert_eq!(at(&[]), (2314, 1246));
        assert_eq!(at(&[toast]), (2314, 1094));
        assert_eq!(at(&[toast, second]), (2314, 942));
        assert_eq!(at(&[second, toast]), (2314, 942));
        assert_eq!(at(&[Rect::new(2164, 100, 2560, 1392)]), (1918, 1246));
        assert_eq!(at(&[Rect::new(0, 0, 300, 300)]), (2314, 1246));
    }
}
