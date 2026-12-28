//! The pages as lists of parts, in points. Nothing here calls Windows.

use crate::keys::{NAMES, PrintKey, Shortcut, Shortcuts};
use crate::markup::{Bx, icons};
use crate::theme::Design;

/// The height of the part at the top that moves the window.
pub const BAR: f32 = 40.0;
const W: f32 = 520.0;
/// The space at the left and at the right.
const SIDE: f32 = 20.0;
const ROW: f32 = 46.0;
/// The space between the edge of a card and its content.
const PAD: f32 = 14.0;

const HOME: &str = "https://github.com/javierferrersb/cornershot";
const ISSUES: &str = "https://github.com/javierferrersb/cornershot/issues";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Welcome,
    /// Before the question of Windows about the line around captures.
    Question,
    Shortcuts,
    About,
}

/// What a click does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Close,
    Go(Page),
    Record(usize),
    Print(PrintKey),
    Login,
    /// Windows asks its question.
    Ask,
    Theme(Design),
    /// The usual shortcuts.
    Usual,
    Link(&'static str),
}

pub struct Model {
    pub page: Page,
    pub keys: Shortcuts,
    pub print: PrintKey,
    pub login: bool,
    pub design: Design,
    /// The shortcut that waits for new keys.
    pub record: Option<usize>,
    /// The keys that a person holds during this.
    pub held: Shortcut,
    /// Why the last keys were not possible.
    pub note: Option<String>,
}

impl Model {
    pub fn new(page: Page, keys: Shortcuts, print: PrintKey, login: bool, design: Design) -> Model {
        Model {
            page,
            keys,
            print,
            login,
            design,
            record: None,
            held: Shortcut::default(),
            note: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Ink {
    Strong,
    Dim,
    /// Something is wrong.
    Alarm,
}

pub enum Show {
    Logo,
    Cross,
    /// The back of a group of rows.
    Card,
    /// Between two rows.
    Rule,
    Icon(&'static str),
    Text {
        s: String,
        size: f32,
        bold: bool,
        middle: bool,
        ink: Ink,
    },
    /// Keys, from the right side. `live` is true while the row waits for new ones.
    Caps {
        keys: Vec<String>,
        live: bool,
    },
    /// Words and keys in one line. A name in brackets is a key.
    Hint(&'static str),
    Button {
        name: &'static str,
        main: bool,
    },
    Tab {
        name: &'static str,
        on: bool,
    },
    /// The back of a choice of a few names.
    Track,
    Pick {
        name: &'static str,
        on: bool,
    },
    Switch(bool),
    /// A row that opens a page in the browser.
    Link,
}

pub struct Part {
    pub at: Bx,
    pub show: Show,
    pub act: Option<Act>,
}

/// A page with the places of all its parts.
pub struct Laid {
    pub w: f32,
    pub h: f32,
    pub parts: Vec<Part>,
    /// What Enter does.
    pub main: Option<Act>,
}

impl Laid {
    fn put(&mut self, at: Bx, show: Show, act: Option<Act>) {
        self.parts.push(Part { at, show, act });
    }
    fn text(&mut self, at: Bx, s: impl Into<String>, size: f32, ink: Ink) {
        self.write(at, s, size, false, false, ink);
    }
    fn write(
        &mut self,
        at: Bx,
        s: impl Into<String>,
        size: f32,
        bold: bool,
        middle: bool,
        ink: Ink,
    ) {
        let s = s.into();
        let show = Show::Text {
            s,
            size,
            bold,
            middle,
            ink,
        };
        self.put(at, show, None);
    }

    /// The top part at a place, and all parts that a click can use.
    pub fn hit(&self, x: f32, y: f32) -> Option<Act> {
        let on = |b: &Bx| x >= b.l && x < b.r && y >= b.t && y < b.b;
        let part = self.parts.iter().rev();
        part.filter(|p| p.act.is_some())
            .find(|p| on(&p.at))
            .and_then(|p| p.act)
    }
    pub fn acts(&self) -> Vec<Act> {
        self.parts.iter().filter_map(|p| p.act).collect()
    }

    /// The back for `n` rows, with lines between them. Gives the box of each row.
    fn card(&mut self, t: f32, n: usize, row: f32) -> Vec<Bx> {
        let all = Bx::new(SIDE, t, W - SIDE, t + row * n as f32);
        self.put(all, Show::Card, None);
        let rows: Vec<Bx> = (0..n)
            .map(|i| Bx::new(all.l, t + row * i as f32, all.r, t + row * (i + 1) as f32))
            .collect();
        for r in &rows[1..] {
            let line = Bx::new(r.l + PAD, r.t, r.r - PAD, r.t);
            self.put(line, Show::Rule, None);
        }
        rows
    }
    /// The name of a row, and a second line if it is not empty.
    fn name(&mut self, r: &Bx, icon: &'static str, name: &str, more: &str) {
        let mut l = r.l + PAD;
        if !icon.is_empty() {
            let at = Bx::new(l, r.mid().y - 10.0, l + 20.0, r.mid().y + 10.0);
            self.put(at, Show::Icon(icon), None);
            l += 32.0;
        }
        let to = r.r - PAD;
        let y = r.mid().y;
        if more.is_empty() {
            self.text(Bx::new(l, y - 9.0, to, y + 9.0), name, 13.0, Ink::Strong);
        } else {
            self.text(Bx::new(l, y - 17.0, to, y), name, 13.0, Ink::Strong);
            self.text(Bx::new(l, y, to, y + 16.0), more, 11.5, Ink::Dim);
        }
    }
    fn print_row(&mut self, r: &Bx, now: PrintKey) {
        self.name(r, "", "Print Screen Key", "");
        let all = [
            ("Windows default", PrintKey::Windows, 108.0),
            ("Entire Screen", PrintKey::Screen, 94.0),
            ("Crosshair", PrintKey::Crosshair, 74.0),
            ("Toolbar", PrintKey::Toolbar, 64.0),
        ];
        self.choice(r, &all.map(|(n, p, w)| (n, Act::Print(p), p == now, w)));
    }
    fn theme_row(&mut self, r: &Bx, now: Design) {
        self.name(r, "", "Theme", "");
        let all = [
            ("Cupertino", Design::Cupertino),
            ("Redmond", Design::Redmond),
        ];
        self.choice(r, &all.map(|(n, d)| (n, Act::Theme(d), d == now, 74.0)));
    }
    fn login_row(&mut self, r: &Bx, on: bool) {
        self.name(r, "", "Open at Login", "");
        let (r, y) = (r.r - PAD, r.mid().y);
        let at = Bx::new(r - 38.0, y - 10.0, r, y + 10.0);
        self.put(at, Show::Switch(on), Some(Act::Login));
    }
    /// A few names at the right of a row, of which one is on: the name, what a click does, if
    /// it is on, the width.
    fn choice(&mut self, row: &Bx, all: &[(&'static str, Act, bool, f32)]) {
        let (y, r) = (row.mid().y, row.r - 10.0);
        let (t, b) = (y - 14.0, y + 14.0);
        let l = r - all.iter().map(|a| a.3).sum::<f32>();
        let back = Bx::new(l, t, r, b);
        self.put(back, Show::Track, None);
        let mut l = l;
        for &(name, act, on, w) in all {
            let at = Bx::new(l, t, l + w, b);
            self.put(at, Show::Pick { name, on }, Some(act));
            l += w;
        }
    }
}

const ICONS: [&str; 3] = [icons::SCREEN, icons::AREA, icons::WINDOW];
pub fn lay(m: &Model) -> Laid {
    let mut p = Laid {
        w: W,
        h: 0.0,
        parts: Vec::new(),
        main: None,
    };
    match m.page {
        Page::Welcome => welcome(&mut p, m),
        Page::Question => question(&mut p),
        Page::Shortcuts => shortcuts(&mut p, m),
        Page::About => about(&mut p),
    }
    let cross = Bx::new(p.w - 38.0, 6.0, p.w - 8.0, 36.0);
    p.put(cross, Show::Cross, Some(Act::Close));
    p
}

/// The shortcuts, and the choices that a person makes one time.
fn welcome(p: &mut Laid, m: &Model) {
    let l = SIDE + 2.0;
    let title = Bx::new(l, 24.0, W - 50.0, 52.0);
    let s = "Welcome to Cornershot";
    p.write(title, s, 21.0, true, false, Ink::Strong);
    let rows = p.card(68.0, 3, ROW);
    for (i, r) in rows.iter().enumerate() {
        let more = if i == 2 { "Records video too" } else { "" };
        p.name(r, ICONS[i], NAMES[i], more);
        let keys = m.keys[i].parts();
        let at = Bx::new(r.l + 190.0, r.t + 6.0, r.r - PAD, r.b - 6.0);
        p.put(at, Show::Caps { keys, live: false }, None);
    }
    let hint = "Add [Ctrl] to copy the picture.  With the crosshair, [Space] picks a window.";
    p.put(Bx::new(l, 216.0, W - SIDE, 240.0), Show::Hint(hint), None);
    let rows = p.card(254.0, 3, ROW);
    p.theme_row(&rows[0], m.design);
    p.print_row(&rows[1], m.print);
    p.login_row(&rows[2], m.login);
    let button = |name, main| Show::Button { name, main };
    let done = Bx::new(W - SIDE - 68.0, 410.0, W - SIDE, 440.0);
    let more = Bx::new(done.l - 90.0, done.t, done.l - 8.0, done.b);
    let go = Some(Act::Go(Page::Shortcuts));
    p.put(more, button("Settings…", false), go);
    p.main = Some(Act::Close);
    p.put(done, button("Done", true), p.main);
    p.h = 460.0;
}

fn question(p: &mut Laid) {
    let l = SIDE + 2.0;
    let title = Bx::new(l, 24.0, W - 50.0, 52.0);
    let s = "One last step";
    p.write(title, s, 21.0, true, false, Ink::Strong);
    for (y, s, ink) in [
        (
            64.0,
            "Please accept the popup that will appear now.",
            Ink::Strong,
        ),
        (
            86.0,
            "It lets you record without a border around the screen.",
            Ink::Dim,
        ),
    ] {
        p.text(Bx::new(l, y, W - SIDE, y + 20.0), s, 13.5, ink);
    }
    p.main = Some(Act::Ask);
    let (name, main) = ("Continue", true);
    let at = Bx::new(W - SIDE - 90.0, 126.0, W - SIDE, 156.0);
    p.put(at, Show::Button { name, main }, p.main);
    p.h = 176.0;
}

/// Both pages of the settings have the same height, so that the window stays still.
const SETTINGS_H: f32 = 442.0;

fn tabs(p: &mut Laid, now: Page) {
    p.h = SETTINGS_H;
    let mut l = SIDE - 6.0;
    for (name, page, w) in [
        ("Shortcuts", Page::Shortcuts, 82.0),
        ("About", Page::About, 62.0),
    ] {
        let at = Bx::new(l, 7.0, l + w, 35.0);
        let on = page == now;
        p.put(at, Show::Tab { name, on }, Some(Act::Go(page)));
        l += w + 4.0;
    }
}

fn shortcuts(p: &mut Laid, m: &Model) {
    tabs(p, Page::Shortcuts);
    let (line, ink) = match (&m.note, m.record) {
        (Some(n), _) => (n.as_str(), Ink::Alarm),
        (_, Some(_)) => ("", Ink::Dim),
        _ => ("Click a shortcut to change it.", Ink::Dim),
    };
    p.text(Bx::new(SIDE + 2.0, 50.0, W - SIDE, 68.0), line, 12.0, ink);
    let rows = p.card(76.0, 3, ROW);
    for (i, r) in rows.iter().enumerate() {
        p.name(r, ICONS[i], NAMES[i], "");
        let live = m.record == Some(i);
        let keys = if live { m.held } else { m.keys[i] }.parts();
        let at = Bx::new(r.l + 190.0, r.t + 6.0, r.r - 7.0, r.b - 6.0);
        p.put(at, Show::Caps { keys, live }, Some(Act::Record(i)));
    }
    p.text(
        Bx::new(SIDE + 2.0, 221.0, W - SIDE, 239.0),
        "Add Ctrl to a shortcut to copy the picture and save no file.",
        12.0,
        Ink::Dim,
    );
    let rows = p.card(250.0, 3, ROW);
    p.print_row(&rows[0], m.print);
    p.theme_row(&rows[1], m.design);
    p.login_row(&rows[2], m.login);
    let usual = Show::Button {
        name: "Restore Shortcuts",
        main: false,
    };
    let at = Bx::new(W - SIDE - 140.0, 399.0, W - SIDE, 428.0);
    p.put(at, usual, Some(Act::Usual));
}

fn about(p: &mut Laid) {
    tabs(p, Page::About);
    let l = SIDE + 2.0;
    p.put(Bx::new(l, 62.0, l + 52.0, 114.0), Show::Logo, None);
    let name = Bx::new(l + 68.0, 66.0, W - SIDE, 91.0);
    p.write(name, "Cornershot", 19.0, true, false, Ink::Strong);
    let version = concat!("Version ", env!("CARGO_PKG_VERSION"));
    p.text(
        Bx::new(name.l, 91.0, name.r, 109.0),
        version,
        12.5,
        Ink::Dim,
    );
    let rows = p.card(138.0, 2, ROW);
    for (r, name, to) in [
        (&rows[0], "Cornershot on GitHub", HOME),
        (&rows[1], "Report a Problem", ISSUES),
    ] {
        p.put(*r, Show::Link, Some(Act::Link(to)));
        p.name(r, "", name, "");
    }
    let line = "Copy Subject uses U-2-Net, under the Apache License 2.0.";
    p.text(Bx::new(l, 242.0, W - SIDE, 259.0), line, 11.5, Ink::Dim);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::USUAL;

    fn page(p: Page) -> Laid {
        lay(&Model::new(
            p,
            USUAL,
            PrintKey::Windows,
            false,
            Design::Redmond,
        ))
    }

    #[test]
    fn everything_is_inside_and_fits_a_small_display() {
        for which in [Page::Welcome, Page::Question, Page::Shortcuts, Page::About] {
            let p = page(which);
            for a in &p.parts {
                let b = a.at;
                assert!(b.l >= 0.0 && b.t >= 0.0 && b.r <= p.w && b.b <= p.h);
            }
            // 1080 lines at 200 %, without the taskbar.
            assert!(p.h <= 540.0 - 48.0 + 2.0, "{which:?} is {} high", p.h);
        }
    }

    #[test]
    fn each_button_gets_its_own_click() {
        for which in [Page::Welcome, Page::Question, Page::Shortcuts, Page::About] {
            let p = page(which);
            for a in p.parts.iter().filter(|a| a.act.is_some()) {
                let m = a.at.mid();
                assert_eq!(p.hit(m.x, m.y), a.act);
            }
        }
    }

    #[test]
    fn a_row_that_waits_shows_the_keys_of_now() {
        let mut m = Model::new(
            Page::Shortcuts,
            USUAL,
            PrintKey::Windows,
            false,
            Design::Redmond,
        );
        m.record = Some(1);
        m.held.alt = true;
        let shown = lay(&m).parts.into_iter().find_map(|p| match p.show {
            Show::Caps { keys, live: true } => Some(keys),
            _ => None,
        });
        assert_eq!(shown, Some(vec!["Alt".to_string()]));
    }
}
