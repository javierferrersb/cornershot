//! What the editor remembers: the last styles, colors and shape, and the signatures.

use super::bar::{INKS, LINES};
use super::mark::{Font, P, Style};
use super::pop::SHAPES;
use crate::files;
use crate::gfx::Rgba;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub style: Style,
    /// Show the drawing tools when a picture opens, in the design "Cupertino".
    pub tools: bool,
    pub font: Font,
    pub marker: Rgba,
    /// The last shape, one of `SHAPES`.
    pub shape: usize,
    /// The last colors of the color panel, the newest first.
    pub recent: Vec<Rgba>,
    /// Lines of each signature, in a box from 0 to 1 whose height is a part of its width.
    pub signs: Vec<Sign>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sign {
    pub lines: Vec<Vec<P>>,
    /// Height divided by width.
    pub form: f32,
}

impl Default for Prefs {
    fn default() -> Prefs {
        let red = INKS[0].0;
        Prefs {
            style: Style {
                line: Some(red),
                width: LINES[1].0,
                ..Default::default()
            },
            tools: false,
            font: Font {
                color: red,
                ..Default::default()
            },
            marker: [1.0, 0.84, 0.04, 0.45],
            shape: 0,
            recent: Vec::new(),
            signs: Vec::new(),
        }
    }
}

const FILE: &str = "markup.json";
/// The color panel has room for this many last colors.
pub const RECENT: usize = 9;

impl Prefs {
    pub fn load() -> Prefs {
        let mut p: Prefs = files::load(FILE);
        p.shape = p.shape.min(SHAPES.len() - 1);
        p
    }
    /// Puts a color at the start of the last colors, one time only.
    pub fn remember(&mut self, c: Rgba) {
        let near = |o: &Rgba| (0..4).all(|i| (o[i] - c[i]).abs() < 0.003);
        self.recent.retain(|o| !near(o));
        self.recent.insert(0, c);
        self.recent.truncate(RECENT);
    }
    pub fn save(&self) {
        files::store(FILE, self);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_color_comes_first_and_only_one_time() {
        let mut p = Prefs::default();
        let c = |i: usize| [i as f32 / 20.0, 0.0, 0.0, 1.0];
        (0..12).for_each(|i| p.remember(c(i)));
        p.remember(c(9));
        assert_eq!(p.recent.len(), RECENT);
        assert_eq!(p.recent[..3], [c(9), c(11), c(10)]);
    }
}
