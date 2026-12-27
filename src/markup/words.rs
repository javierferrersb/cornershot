//! Text while a person types it: the words, the caret and the selection. No Windows calls.
//! Places count UTF-16 units, as the text functions of Windows do.

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words {
    pub text: Vec<u16>,
    pub caret: usize,
    /// The other end of the selection.
    pub anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Left,
    Right,
    WordLeft,
    WordRight,
    Home,
    End,
    First,
    Last,
}

const BREAK: u16 = b'\n' as u16;

impl Words {
    /// All of the text is selected, so the first key replaces it.
    pub fn new(s: &str) -> Words {
        let text: Vec<u16> = s.encode_utf16().collect();
        Words {
            caret: text.len(),
            anchor: 0,
            text,
        }
    }
    pub fn string(&self) -> String {
        String::from_utf16_lossy(&self.text)
    }
    pub fn range(&self) -> (usize, usize) {
        (self.caret.min(self.anchor), self.caret.max(self.anchor))
    }
    pub fn selected(&self) -> String {
        let (a, b) = self.range();
        String::from_utf16_lossy(&self.text[a..b])
    }
    pub fn put(&mut self, s: &str) {
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.put_units(&s.encode_utf16().collect::<Vec<u16>>());
    }
    /// The keyboard sends an emoji as two units, one after the other.
    pub fn put_units(&mut self, new: &[u16]) {
        let (a, b) = self.range();
        self.caret = a + new.len();
        self.anchor = self.caret;
        self.text.splice(a..b, new.iter().copied());
    }
    pub fn place(&mut self, at: usize, keep: bool) {
        self.caret = at.min(self.text.len());
        if !keep {
            self.anchor = self.caret;
        }
    }
    pub fn all(&mut self) {
        (self.anchor, self.caret) = (0, self.text.len());
    }
    /// Selects the word at a place.
    pub fn word(&mut self, at: usize) {
        self.caret = at.min(self.text.len());
        if self.caret < self.text.len() {
            self.caret += 1;
        }
        self.anchor = self.target(Step::WordLeft);
        self.caret = self.anchor;
        while self.caret < self.text.len() && !gap(self.text[self.caret]) {
            self.caret += 1;
        }
    }
    fn target(&self, s: Step) -> usize {
        let (t, c) = (&self.text, self.caret);
        // An emoji is two units; the caret never stops between them.
        let back = |i: usize| match i {
            0 => 0,
            i if i > 1 && t[i - 1] & 0xFC00 == 0xDC00 => i - 2,
            i => i - 1,
        };
        let next = |i: usize| match i {
            i if i >= t.len() => t.len(),
            i if t[i] & 0xFC00 == 0xD800 => (i + 2).min(t.len()),
            i => i + 1,
        };
        match s {
            Step::Left => back(c),
            Step::Right => next(c),
            Step::WordLeft => {
                let mut i = c;
                while i > 0 && gap(t[i - 1]) {
                    i -= 1;
                }
                while i > 0 && !gap(t[i - 1]) {
                    i -= 1;
                }
                i
            }
            Step::WordRight => {
                let mut i = c;
                while i < t.len() && !gap(t[i]) {
                    i += 1;
                }
                while i < t.len() && gap(t[i]) {
                    i += 1;
                }
                i
            }
            Step::Home => t[..c]
                .iter()
                .rposition(|u| *u == BREAK)
                .map_or(0, |i| i + 1),
            Step::End => t[c..]
                .iter()
                .position(|u| *u == BREAK)
                .map_or(t.len(), |i| c + i),
            Step::First => 0,
            Step::Last => t.len(),
        }
    }
    pub fn go(&mut self, s: Step, keep: bool) {
        let (a, b) = self.range();
        if !keep && a != b && matches!(s, Step::Left | Step::Right) {
            // The first arrow key goes to the edge of the selection.
            return self.place(if s == Step::Left { a } else { b }, false);
        }
        self.place(self.target(s), keep);
    }
    pub fn delete(&mut self, s: Step) {
        if self.caret == self.anchor {
            self.anchor = self.target(s);
        }
        self.put("");
    }
}

fn gap(u: u16) -> bool {
    char::from_u32(u as u32).is_some_and(|c| c.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_replaces_the_selection() {
        let mut w = Words::new("Text");
        w.put("Hola");
        w.put("\r\nyou");
        assert_eq!(w.string(), "Hola\nyou");
        w.go(Step::Home, false);
        assert_eq!(w.caret, 5);
        w.go(Step::WordRight, true);
        assert_eq!(w.selected(), "you");
        w.go(Step::Left, false);
        assert_eq!((w.caret, w.anchor), (5, 5));
        w.delete(Step::Left);
        assert_eq!(w.string(), "Holayou");
    }

    #[test]
    fn emoji_stay_whole() {
        let mut w = Words::new("");
        w.put("a👉b");
        w.go(Step::Left, false);
        w.delete(Step::Left);
        assert_eq!(w.string(), "ab");
        w.word(0);
        assert_eq!(w.selected(), "ab");
    }
}
