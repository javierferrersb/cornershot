//! The font list: which rows it has, which one is chosen, and how far it is scrolled.
//! No Windows calls. All sizes are for 100 % scale.

use std::ops::Range;
use std::rc::Rc;

pub const ROW: f32 = 27.0;
/// The space for the line between the useful fonts and all fonts.
pub const GAP: f32 = 11.0;
/// The height of the visible part of a long list.
pub const VIEW: f32 = 290.0;

/// The most useful ones come first.
const USEFUL: [&str; 11] = [
    "Segoe UI Variable Display",
    "Arial",
    "Calibri",
    "Cascadia Code",
    "Comic Sans MS",
    "Consolas",
    "Georgia",
    "Impact",
    "Segoe Print",
    "Times New Roman",
    "Verdana",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub name: String,
    /// It has pictures in place of letters, so its name cannot show in it.
    pub symbol: bool,
}

/// The name that a person reads.
pub fn short(name: &str) -> &str {
    name.trim_end_matches(" Variable Display")
}

#[derive(Clone, Debug)]
pub struct Faces {
    all: Rc<Vec<Face>>,
    /// Places in `all`.
    rows: Rc<Vec<usize>>,
    /// The number of useful fonts at the start of the rows.
    useful: usize,
    pub find: String,
    pub pick: Option<usize>,
    /// How far the list is scrolled, and where it goes.
    pub at: f32,
    aim: f32,
}

impl Faces {
    pub fn new(all: Vec<Face>, now: &str) -> Faces {
        let mut f = Faces {
            all: Rc::new(all),
            rows: Rc::default(),
            useful: 0,
            find: String::new(),
            pick: None,
            at: 0.0,
            aim: 0.0,
        };
        f.fill();
        f.pick = (0..f.rows.len()).find(|i| f.face(*i).name == now);
        if let Some(i) = f.pick {
            f.jump(f.top(i) - (VIEW - ROW) / 2.0);
        }
        f
    }
    /// Makes the rows for the text that a person looks for.
    fn fill(&mut self) {
        let find = self.find.trim().to_lowercase();
        let place = |n: &&str| self.all.iter().position(|a| a.name == **n);
        let mut rows: Vec<usize>;
        if find.is_empty() {
            rows = USEFUL.iter().filter_map(place).collect();
            self.useful = rows.len();
            rows.extend(0..self.all.len());
        } else {
            self.useful = 0;
            let found = |i: &usize| self.all[*i].name.to_lowercase().find(&find);
            rows = (0..self.all.len()).filter(|i| found(i).is_some()).collect();
            // Names that start with the text come first.
            rows.sort_by_key(|i| found(i) != Some(0));
        }
        self.pick = (!find.is_empty() && !rows.is_empty()).then_some(0);
        self.rows = Rc::new(rows);
        self.jump(0.0);
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub fn face(&self, row: usize) -> &Face {
        &self.all[self.rows[row]]
    }
    fn split(&self) -> bool {
        self.useful > 0 && self.useful < self.rows.len()
    }
    /// The top edge of a row in the whole list.
    fn top(&self, row: usize) -> f32 {
        let gap = self.split() && row >= self.useful;
        row as f32 * ROW + if gap { GAP } else { 0.0 }
    }
    /// The top edge of a row in the visible part.
    pub fn y(&self, row: usize) -> f32 {
        self.top(row) - self.at
    }
    /// The place of the line between the two groups in the visible part.
    pub fn rule(&self) -> Option<f32> {
        let y = self.useful as f32 * ROW + GAP / 2.0 - self.at;
        (self.split() && (0.0..VIEW).contains(&y)).then_some(y)
    }
    pub fn seen(&self) -> Range<usize> {
        let first = ((self.at - GAP) / ROW).max(0.0) as usize;
        let last = ((self.at + VIEW) / ROW).ceil() as usize;
        first.min(self.len())..last.min(self.len())
    }
    fn height(&self) -> f32 {
        self.len() as f32 * ROW + if self.split() { GAP } else { 0.0 }
    }
    /// The height of the visible part: a short list needs less.
    pub fn view(&self) -> f32 {
        if self.len() == 0 {
            return 48.0;
        }
        self.height().min(VIEW)
    }
    fn most(&self) -> f32 {
        (self.height() - VIEW).max(0.0)
    }
    /// The scroll bar: its start and its size as parts of the height. None if all is visible.
    pub fn bar(&self) -> Option<(f32, f32)> {
        let size = (VIEW / self.height().max(1.0)).max(0.1);
        (self.most() > 0.0).then(|| (self.at / self.most() * (1.0 - size), size))
    }

    fn jump(&mut self, at: f32) {
        self.at = at.clamp(0.0, self.most());
        self.aim = self.at;
    }
    /// Puts the middle of the scroll bar at a part of the height.
    pub fn drag(&mut self, part: f32) {
        if let Some((_, size)) = self.bar() {
            self.jump((part - size / 2.0) / (1.0 - size) * self.most());
        }
    }
    pub fn scroll(&mut self, by: f32) {
        self.aim = (self.aim + by).clamp(0.0, self.most());
    }
    /// One frame of a scroll, which goes a part of the rest of the way. False at its end.
    pub fn glide(&mut self, part: f32) -> bool {
        self.at += (self.aim - self.at) * part;
        if (self.aim - self.at).abs() < 0.3 {
            self.at = self.aim;
            return false;
        }
        true
    }
    /// Moves the choice, and scrolls as far as it must.
    pub fn step(&mut self, by: isize) {
        let last = self.len() as isize - 1;
        if last < 0 {
            return;
        }
        let now = self.pick.map_or(-1, |i| i as isize);
        let i = now.saturating_add(by).clamp(0, last) as usize;
        self.pick = Some(i);
        let t = self.top(i);
        self.aim = self.aim.clamp(t + ROW - VIEW, t).clamp(0.0, self.most());
    }
    pub fn put(&mut self, c: char) {
        self.find.push(c);
        self.fill();
    }
    /// Removes the last letter. False if there is none.
    pub fn back(&mut self) -> bool {
        let some = self.find.pop().is_some();
        if some {
            self.fill();
        }
        some
    }
    pub fn clear(&mut self) {
        self.find.clear();
        self.fill();
    }
    pub fn chosen(&self) -> Option<String> {
        self.pick.map(|i| self.face(i).name.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(now: &str) -> Faces {
        let mut names: Vec<String> = (0..40).map(|i| format!("Font {i:02}")).collect();
        names.extend(["Arial", "Georgia", "Bold Arial"].map(String::from));
        names.sort();
        let face = |name| Face {
            name,
            symbol: false,
        };
        Faces::new(names.into_iter().map(face).collect(), now)
    }

    #[test]
    fn useful_fonts_come_first_and_the_current_one_is_visible() {
        let f = list("Font 30");
        assert_eq!((f.face(0).name.as_str(), f.useful), ("Arial", 2));
        let y = f.y(f.pick.unwrap());
        assert!((0.0..=VIEW - ROW).contains(&y));
        assert!(f.seen().contains(&f.pick.unwrap()));
        assert_eq!(list("Georgia").pick, Some(1));
    }

    #[test]
    fn finds_names_and_starts_with_the_best() {
        let mut f = list("Arial");
        "ari".chars().for_each(|c| f.put(c));
        assert_eq!(f.len(), 2);
        assert_eq!(f.chosen().as_deref(), Some("Arial"));
        assert_eq!((f.view(), f.bar()), (2.0 * ROW, None));
        f.put('x');
        assert_eq!((f.len(), f.chosen(), f.seen()), (0, None, 0..0));
        f.step(1);
        f.clear();
        assert_eq!(f.len(), 45);
    }

    #[test]
    fn keys_keep_the_choice_visible() {
        let mut f = list("Arial");
        for by in [1, 5, 30, isize::MAX, -3, -20, isize::MIN] {
            f.step(by);
            while f.glide(0.5) {}
            let y = f.y(f.pick.unwrap());
            assert!((-0.5..=VIEW - ROW + 0.5).contains(&y), "{by}: {y}");
        }
        assert_eq!(f.pick, Some(0));
        f.drag(1.0);
        assert_eq!(f.at, f.most());
    }
}
