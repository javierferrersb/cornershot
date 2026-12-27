//! The two designs of the interface, and their colors. In the design "Redmond", the strong
//! color is the accent color of Windows, so the app fits to the rest of the desktop.

use crate::gfx::Rgba;
use crate::markup::HEIGHT;
use crate::system;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Design {
    /// Clear glass, round corners, and the button to close at the left.
    #[default]
    Cupertino,
    /// One line of tools with the window buttons of Windows.
    Redmond,
}

static CUPERTINO: AtomicBool = AtomicBool::new(true);

pub fn design() -> Design {
    if CUPERTINO.load(Ordering::Relaxed) {
        Design::Cupertino
    } else {
        Design::Redmond
    }
}
pub fn set_design(d: Design) {
    CUPERTINO.store(d == Design::Cupertino, Ordering::Relaxed);
}

/// Measures in points.
impl Design {
    fn pick(self, redmond: f32, cupertino: f32) -> f32 {
        match self {
            Design::Redmond => redmond,
            Design::Cupertino => cupertino,
        }
    }
    /// The corners of the editor.
    pub fn window(self) -> f32 {
        self.pick(8.0, 17.0)
    }
    /// The corners of menus.
    pub fn menu(self) -> f32 {
        self.pick(8.0, 12.0)
    }
    /// The corners of the capture toolbar.
    pub fn bar(self) -> f32 {
        self.pick(8.0, 14.0)
    }
    /// The space between a picture and the edge of its window.
    pub fn margin(self) -> f32 {
        self.pick(20.0, 16.0)
    }
    /// The height of the toolbar of the editor.
    pub fn toolbar(self) -> f32 {
        self.pick(HEIGHT, 42.0)
    }
    /// The space between a picture and the toolbar above it.
    pub fn below_bar(self) -> f32 {
        self.pick(20.0, 0.0)
    }
}

/// The edge of windows and menus: a line, and a second one inside it, like light on glass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub line: Rgba,
    pub rim: Rgba,
}

impl Edge {
    pub const NONE: Edge = Edge {
        line: [0.0; 4],
        rim: [0.0; 4],
    };
    const fn one(line: Rgba) -> Edge {
        Edge {
            line,
            rim: [0.0; 4],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub design: Design,
    pub dark: bool,
    /// Text and icons.
    pub ink: Rgba,
    /// Text and icons of less importance.
    pub dim: Rgba,
    /// Behind a button below the pointer.
    pub hover: Rgba,
    /// Behind the chosen button.
    pub chosen: Rgba,
    /// Behind a button that always has a back.
    pub button: Rgba,
    /// Between groups.
    pub line: Rgba,
    /// Around windows.
    pub edge: Edge,
    /// Around a color, so that black and white stay visible.
    pub ring: Rgba,
    /// The material of windows and bars.
    pub pane: Rgba,
    /// The material of menus.
    pub menu: Rgba,
    pub accent: Rgba,
    /// Text on the accent color.
    pub on: Rgba,
}

/// The colors for the present look of Windows.
pub fn now() -> Colors {
    let dark = system::dark_mode();
    if design() == Design::Cupertino {
        return if dark {
            CUPERTINO_DARK
        } else {
            CUPERTINO_LIGHT
        };
    }
    let accent = system::accent(dark);
    let mut c = if dark { DARK } else { LIGHT };
    c.accent = accent;
    c.on = ink_on(accent);
    c
}

impl Colors {
    pub fn cupertino(&self) -> bool {
        self.design == Design::Cupertino
    }
    /// A line of a menu below the pointer: its back, its text, and its less important text.
    pub fn hot_row(&self) -> (Rgba, Rgba, Rgba) {
        if self.cupertino() {
            (self.accent, self.on, part(self.on, 0.8))
        } else {
            (self.hover, self.ink, self.dim)
        }
    }
    /// The material of the capture toolbar. It must be readable above all apps.
    pub fn bar(&self) -> Rgba {
        match (self.cupertino(), self.dark) {
            (false, _) => self.pane,
            (_, true) => [0.13, 0.13, 0.14, 0.86],
            _ => [0.97, 0.97, 0.98, 0.90],
        }
    }
    /// The color of the window, but not clear.
    pub fn solid(&self) -> Rgba {
        match (self.cupertino(), self.dark) {
            (false, _) => [self.menu[0], self.menu[1], self.menu[2], 1.0],
            (_, true) => [0.15, 0.15, 0.16, 1.0],
            _ => [0.97, 0.97, 0.98, 1.0],
        }
    }
}

const fn gray(v: f32, a: f32) -> Rgba {
    [v, v, v, a]
}

const LIGHT: Colors = Colors {
    design: Design::Redmond,
    dark: false,
    ink: [0.11, 0.11, 0.118, 1.0],
    dim: [0.37, 0.376, 0.40, 1.0],
    hover: gray(0.0, 0.055),
    chosen: gray(0.0, 0.08),
    button: gray(0.0, 0.055),
    line: gray(0.0, 0.10),
    edge: Edge::one(gray(0.0, 0.20)),
    ring: gray(0.0, 0.20),
    pane: [0.953, 0.957, 0.969, 0.94],
    menu: [0.984, 0.984, 0.988, 0.90],
    accent: [0.0; 4],
    on: [0.0; 4],
};
const DARK: Colors = Colors {
    design: Design::Redmond,
    dark: true,
    ink: [0.953, 0.953, 0.961, 1.0],
    dim: [0.65, 0.66, 0.69, 1.0],
    hover: gray(1.0, 0.075),
    chosen: gray(1.0, 0.115),
    button: gray(1.0, 0.08),
    line: gray(1.0, 0.11),
    edge: Edge::one(gray(0.0, 0.63)),
    ring: gray(1.0, 0.35),
    pane: [0.122, 0.125, 0.145, 0.95],
    menu: [0.165, 0.169, 0.188, 0.92],
    accent: [0.0; 4],
    on: [0.0; 4],
};

const CUPERTINO_LIGHT: Colors = Colors {
    design: Design::Cupertino,
    dark: false,
    ink: gray(0.0, 0.82),
    dim: gray(0.0, 0.62),
    hover: gray(0.0, 0.0825),
    chosen: gray(0.0, 0.09),
    button: gray(0.0, 0.055),
    line: gray(0.0, 0.14),
    edge: Edge {
        line: gray(0.0, 0.16),
        rim: gray(1.0, 0.75),
    },
    ring: gray(0.0, 0.35),
    pane: [0.965, 0.965, 0.973, 0.72],
    menu: [0.965, 0.965, 0.973, 0.82],
    accent: [0.0, 0.478, 1.0, 1.0],
    on: [1.0; 4],
};
const CUPERTINO_DARK: Colors = Colors {
    design: Design::Cupertino,
    dark: true,
    ink: gray(1.0, 0.92),
    dim: gray(1.0, 0.72),
    hover: gray(1.0, 0.1275),
    chosen: gray(1.0, 0.14),
    button: gray(1.0, 0.085),
    line: gray(1.0, 0.16),
    edge: Edge {
        line: gray(0.0, 0.55),
        rim: gray(1.0, 0.22),
    },
    ring: gray(1.0, 0.45),
    pane: [0.125, 0.125, 0.133, 0.72],
    menu: [0.125, 0.125, 0.133, 0.82],
    accent: [0.04, 0.52, 1.0, 1.0],
    on: [1.0; 4],
};

/// Black or white, whichever is easier to read on a color.
fn ink_on(c: Rgba) -> Rgba {
    let part = |v: f32| {
        if v <= 0.04 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let light = 0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2]);
    if 1.05 / (light + 0.05) >= 4.0 {
        [1.0; 4]
    } else {
        [0.0, 0.0, 0.0, 0.9]
    }
}

/// The same color with a part of its opacity.
pub fn part(c: Rgba, a: f32) -> Rgba {
    [c[0], c[1], c[2], c[3] * a]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_on_the_accent_color_is_readable() {
        // The normal blue of Windows, for the light and for the dark look.
        assert_eq!(ink_on([0.0, 0.404, 0.753, 1.0]), [1.0; 4]);
        assert!(ink_on([0.298, 0.761, 1.0, 1.0])[0] < 0.1);
        // Yellow needs dark text, dark red needs white text.
        assert!(ink_on([1.0, 0.85, 0.0, 1.0])[0] < 0.1);
        assert_eq!(ink_on([0.6, 0.0, 0.1, 1.0]), [1.0; 4]);
    }
}
