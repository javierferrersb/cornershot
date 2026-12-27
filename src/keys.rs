//! The shortcuts that a person can change, and the choice for the Print Screen key.

use serde::{Deserialize, Serialize};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shortcut {
    pub win: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    /// The number that Windows gives to the key.
    pub key: u8,
}

/// The shortcuts for the entire screen, the crosshair and the toolbar.
pub type Shortcuts = [Shortcut; 3];

pub const USUAL: Shortcuts = [usual(b'3'), usual(b'4'), usual(b'5')];
pub const NAMES: [&str; 3] = ["Entire Screen", "Area or Window", "Toolbar"];

const fn usual(key: u8) -> Shortcut {
    Shortcut {
        win: true,
        ctrl: false,
        alt: false,
        shift: true,
        key,
    }
}

/// What the Print Screen key does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrintKey {
    /// The key stays with Windows.
    #[default]
    Windows,
    /// A picture of each display.
    Screen,
    Crosshair,
    Toolbar,
}

impl Shortcut {
    /// One number, for the hook and for messages.
    pub fn pack(self) -> u32 {
        let bit = |on: bool, n: u32| (on as u32) << n;
        self.key as u32
            | bit(self.win, 8)
            | bit(self.ctrl, 9)
            | bit(self.alt, 10)
            | bit(self.shift, 11)
    }
    pub fn unpack(n: u32) -> Shortcut {
        let on = |b: u32| n >> b & 1 == 1;
        Shortcut {
            win: on(8),
            ctrl: on(9),
            alt: on(10),
            shift: on(11),
            key: n as u8,
        }
    }

    /// The names of the keys, in the order in which people write them.
    pub fn parts(self) -> Vec<String> {
        let held = [
            (self.win, "Win"),
            (self.ctrl, "Ctrl"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ];
        let mut v: Vec<String> = held
            .iter()
            .filter(|h| h.0)
            .map(|h| h.1.to_string())
            .collect();
        if self.key != 0 {
            v.push(key_name(self.key));
        }
        v
    }
    /// "Win+Shift+4".
    pub fn name(self) -> String {
        self.parts().join("+")
    }

    /// Why this can not be a shortcut for all apps.
    pub fn problem(self) -> Option<&'static str> {
        let k = VIRTUAL_KEY(self.key as u16);
        let f_key = (VK_F1.0..=VK_F24.0).contains(&k.0);
        let held = [self.win, self.ctrl, self.alt, self.shift];
        let count = held.iter().filter(|h| **h).count();
        if k == VK_SNAPSHOT {
            return Some("Print Screen has its own setting below.");
        }
        let alone = self.win && count == 1 && k == VK_L;
        let switch = self.alt && [VK_TAB, VK_F4, VK_ESCAPE, VK_SPACE].contains(&k);
        if alone || switch || (self.win && k == VK_TAB) {
            return Some("Windows needs this shortcut. Choose another one.");
        }
        // Ctrl and one letter is a command in almost every app.
        if !(f_key || self.win || self.alt || count > 1) {
            return Some("Use Win or Alt, or two keys such as Ctrl and Shift.");
        }
        None
    }
}

/// Which shortcut this is, and if it has an extra Ctrl, which copies the picture.
pub fn find(all: &Shortcuts, pressed: Shortcut) -> Option<(usize, bool)> {
    // A shortcut that is exactly the same goes first.
    if let Some(i) = all.iter().position(|s| *s == pressed) {
        return Some((i, false));
    }
    let plain = Shortcut {
        ctrl: false,
        ..pressed
    };
    let i = all.iter().position(|s| *s == plain)?;
    Some((i, true))
}

/// Settings from a file that a person changed can be wrong.
pub fn checked(all: Shortcuts) -> Shortcuts {
    let same = all[0] == all[1] || all[1] == all[2] || all[0] == all[2];
    let bad = all.iter().any(|s| s.key == 0 || s.problem().is_some());
    if same || bad { USUAL } else { all }
}

fn key_name(key: u8) -> String {
    let k = VIRTUAL_KEY(key as u16);
    let known = match k {
        VK_SPACE => "Space",
        VK_RETURN => "Enter",
        VK_TAB => "Tab",
        VK_BACK => "Backspace",
        VK_ESCAPE => "Esc",
        VK_DELETE => "Delete",
        VK_INSERT => "Insert",
        VK_HOME => "Home",
        VK_END => "End",
        VK_PRIOR => "Page Up",
        VK_NEXT => "Page Down",
        VK_LEFT => "←",
        VK_UP => "↑",
        VK_RIGHT => "→",
        VK_DOWN => "↓",
        VK_PAUSE => "Pause",
        VK_SCROLL => "Scroll Lock",
        VK_CAPITAL => "Caps Lock",
        VK_APPS => "Menu",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    if (VK_F1.0..=VK_F24.0).contains(&k.0) {
        return format!("F{}", k.0 - VK_F1.0 + 1);
    }
    if (VK_NUMPAD0.0..=VK_NUMPAD9.0).contains(&k.0) {
        return format!("Num {}", k.0 - VK_NUMPAD0.0);
    }
    // The other keys have the sign of the keyboard layout. The top bit marks a dead key.
    let c = unsafe { MapVirtualKeyW(k.0 as u32, MAPVK_VK_TO_CHAR) } & 0x7FFF_FFFF;
    match char::from_u32(c).filter(|c| !c.is_control()) {
        Some(c) => c.to_uppercase().collect(),
        None => format!("Key {key}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(held: &str, key: u8) -> Shortcut {
        let on = |c: char| held.contains(c);
        Shortcut {
            win: on('w'),
            ctrl: on('c'),
            alt: on('a'),
            shift: on('s'),
            key,
        }
    }

    #[test]
    fn names_and_numbers() {
        assert_eq!(USUAL[1].name(), "Win+Shift+4");
        assert_eq!(cut("ca", VK_F5.0 as u8).name(), "Ctrl+Alt+F5");
        for s in [USUAL[0], cut("wcas", 200), cut("", 1)] {
            assert_eq!(Shortcut::unpack(s.pack()), s);
        }
    }

    #[test]
    fn extra_ctrl_copies() {
        assert_eq!(find(&USUAL, cut("ws", b'4')), Some((1, false)));
        assert_eq!(find(&USUAL, cut("wsc", b'4')), Some((1, true)));
        assert_eq!(find(&USUAL, cut("wsa", b'4')), None);
        assert_eq!(find(&USUAL, cut("w", b'4')), None);
        // A shortcut that has Ctrl itself wins.
        let all = [USUAL[0], USUAL[1], cut("wsc", b'4')];
        assert_eq!(find(&all, cut("wsc", b'4')), Some((2, false)));
    }

    #[test]
    fn shortcuts_that_would_break_other_apps() {
        for bad in [
            cut("c", b'C'),
            cut("s", b'A'),
            cut("", b'A'),
            cut("w", b'L'),
        ] {
            assert!(bad.problem().is_some(), "{}", bad.name());
        }
        for good in [cut("", VK_F9.0 as u8), cut("cs", b'4'), cut("a", b'4')] {
            assert!(good.problem().is_none(), "{}", good.name());
        }
        assert_eq!(checked([USUAL[0]; 3]), USUAL);
        assert_eq!(checked(USUAL), USUAL);
    }
}
