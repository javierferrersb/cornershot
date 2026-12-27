//! The tray icon and all menus. A menu runs its own message loop, so nothing here holds the
//! state while a menu is open.

use super::*;
use crate::record::plan::{Compression, follows, rates};

impl App {
    pub(super) fn post(&self, msg: u32) {
        let _ = unsafe { PostMessageW(Some(self.main), msg, WPARAM(0), LPARAM(0)) };
    }

    /// Explorer started again, so the icon must come again too.
    pub(super) fn new_tray(&mut self) {
        self.tray(NIM_DELETE, None);
        self.fresh_icon();
        self.tray(NIM_ADD, None);
    }

    /// Follows the scale of the main display and the color of the taskbar.
    pub(super) fn fresh_icon(&mut self) {
        let look = icon_look(self.film.is_some());
        if look != self.icon_look {
            self.icon_look = look;
            let old = std::mem::replace(&mut self.icon, cursor::tray_icon(look.0, look.1, look.2));
            self.tray(NIM_MODIFY, None);
            let _ = unsafe { DestroyIcon(old) };
        }
    }

    pub(super) fn tray(&self, action: NOTIFY_ICON_MESSAGE, note: Option<&str>) {
        let mut d = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.main,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: MSG_TRAY,
            hIcon: self.icon,
            ..Default::default()
        };
        let fill = |to: &mut [u16], s: &str| {
            s.encode_utf16()
                .take(to.len() - 1)
                .enumerate()
                .for_each(|(i, c)| to[i] = c)
        };
        let tip = if self.film.is_some() {
            "Cornershot records. Click to stop.".into()
        } else {
            format!("Cornershot  ({})", self.set.keys[1].name())
        };
        fill(&mut d.szTip, &tip);
        if let Some(n) = note {
            d.uFlags |= NIF_INFO;
            fill(&mut d.szInfo, n);
            fill(&mut d.szInfoTitle, "Cornershot");
        }
        let _ = unsafe { Shell_NotifyIconW(action, &d) };
    }
}

impl App {
    pub(super) fn changed(&mut self, c: sheet::Change) {
        match c {
            sheet::Change::Keys(k) => self.set.keys = k,
            sheet::Change::Print(p) => self.set.print = p,
            sheet::Change::Theme(d) => {
                self.set.design = d;
                theme::set_design(d);
                new_look();
            }
        }
        self.set.save();
        hook::set(&self.set.keys, self.set.print);
        self.tray(NIM_MODIFY, None);
    }
}

/// Opens the welcome window or the settings.
pub(super) fn open_sheet(page: sheet::Page) {
    let get = |a: &mut App| {
        if page == sheet::Page::Welcome {
            a.set.welcomed = true;
            a.set.save();
        }
        (a.gfx.clone(), a.main, a.set.keys, a.set.print)
    };
    if let Some((g, main, keys, print)) = with(get) {
        ok(sheet::open(&g, main, page, keys, print));
    }
}

pub(super) fn icon_look(film: bool) -> (i32, bool, bool) {
    let scale = capture::screens().first().map_or(1.0, |s| s.scale);
    (
        (16.0 * scale).round() as i32,
        dark(w!("SystemUsesLightTheme")),
        film,
    )
}

/// Windows sends this message to every app when the taskbar appears. At login it can
/// appear after we start.
pub(super) fn taskbar_created() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

/// The name of a folder for a menu.
fn folder_name(d: &std::path::Path) -> String {
    d.file_name().map_or(d.display().to_string(), |n| {
        n.to_string_lossy().into_owned()
    })
}

// The lines that open another menu.
const TIMER: usize = 90;
const SAVE_TO: usize = 91;
const FORMAT: usize = 92;
const VIDEO: usize = 93;
const RATE: usize = 94;
const COMPRESSION: usize = 95;
/// The number of a frame rate is this one plus the rate.
const RATES: usize = 1000;

fn timer_name(seconds: u32) -> String {
    match seconds {
        0 => "No Timer".into(),
        n => format!("{n} Seconds"),
    }
}
fn compression_name(c: Compression) -> &'static str {
    match c {
        Compression::Light => "High Quality",
        Compression::Normal => "Balanced",
        Compression::Strong => "Small File",
    }
}

fn add_places(m: &mut Menu, s: &Settings) {
    let desk = desktop();
    m.item(10, "Desktop", !s.to_clipboard && s.save_dir.is_none());
    if let Some(d) = s.save_dir.as_ref().filter(|d| **d != desk) {
        m.item(11, &folder_name(d), !s.to_clipboard);
    }
    m.item(12, "Clipboard", s.to_clipboard);
    m.item(13, "Other Location…", false);
}
fn add_timer(m: &mut Menu, s: &Settings) {
    for (n, id) in [0, 5, 10].into_iter().zip(20..) {
        m.item(id, &timer_name(n), s.timer == n);
    }
}
fn add_formats(m: &mut Menu, s: &Settings) {
    m.item(50, "SDR (Most Compatible)", !s.hdr);
    m.item(51, "HDR", s.hdr);
}

/// `tool` = None shows the sounds for all of them. `hz` belongs to the display.
fn add_video(m: &mut Menu, s: &Settings, tool: Option<Tool>, hz: u32) {
    let rate = if follows(s.fps, hz) { hz } else { s.fps };
    m.more(RATE, "Frame Rate", &format!("{rate} fps"));
    m.more(COMPRESSION, "Compression", compression_name(s.compression));
    m.line();
    m.title("Sound");
    match tool {
        Some(Tool::Window) => m.item(63, "Record App Sound", s.app_sound),
        Some(_) => m.item(62, "Record Computer Sound", s.computer_sound),
        None => {
            m.item(62, "Computer Sound with Area and Screen", s.computer_sound);
            m.item(63, "App Sound with Window", s.app_sound);
        }
    }
    m.item(64, "Record Microphone", s.microphone);
}

/// The menu behind one line of another menu.
fn inner_menu(id: usize, s: &Settings, hz: u32) -> Option<Menu> {
    let mut m = Menu::new();
    match id {
        TIMER => add_timer(&mut m, s),
        SAVE_TO => add_places(&mut m, s),
        FORMAT => add_formats(&mut m, s),
        VIDEO => add_video(&mut m, s, None, hz),
        RATE => {
            let most = follows(s.fps, hz);
            for r in rates(hz) {
                m.item(RATES + r as usize, &format!("{r} fps"), !most && r == s.fps);
            }
            m.line();
            m.item(RATES, &format!("Same as Display\t{hz} fps"), most);
        }
        COMPRESSION => {
            let all = [Compression::Light, Compression::Normal, Compression::Strong];
            for (c, id) in all.into_iter().zip(70..) {
                m.item(id, compression_name(c), s.compression == c);
            }
        }
        _ => return None,
    }
    Some(m)
}

/// Shows a menu, and then the menus behind its lines, until there is a choice.
fn ask(m: Menu, at: Pt, s: &Settings, hz: u32) -> usize {
    let mut id = m.ask(at, true);
    while let Some(m) = inner_menu(id, s, hz) {
        id = m.ask(at, true);
    }
    with(|a| a.keys());
    id
}

fn choose_option(id: usize) {
    if id == 13 {
        let Some((main, dir)) = with(|a| (a.main, a.save_dir())) else {
            return;
        };
        if let Some(d) = pick_folder(main, dir) {
            with(|a| {
                a.set.save_dir = Some(d);
                a.set.to_clipboard = false;
                a.set.save();
            });
        }
        return;
    }
    with(|a| {
        let s = &mut a.set;
        match id {
            10 => (s.save_dir, s.to_clipboard) = (None, false),
            11 => s.to_clipboard = false,
            12 => s.to_clipboard = true,
            20 => s.timer = 0,
            21 => s.timer = 5,
            22 => s.timer = 10,
            30 => s.thumbnail ^= true,
            31 => s.remember ^= true,
            32 => s.pointer ^= true,
            33 => s.sound ^= true,
            50 => s.hdr = false,
            51 => s.hdr = true,
            62 => s.computer_sound ^= true,
            63 => s.app_sound ^= true,
            64 => s.microphone ^= true,
            70 => s.compression = Compression::Light,
            71 => s.compression = Compression::Normal,
            72 => s.compression = Compression::Strong,
            RATES.. => s.fps = (id - RATES) as u32,
            _ => return,
        }
        s.save();
    });
}

/// The menu of the toolbar button "Timer" or "Options".
pub(super) fn options_menu(item: Item) {
    let Some(Some((set, at, tool, film, screen))) = with(|a| {
        let (b, s) = (a.ui.bar.as_ref()?, a.session.as_ref()?);
        // The frame rate belongs to the display that a recording would show.
        let from = match s.tool {
            Tool::Area => s.area.mid(),
            _ => b.at.mid(),
        };
        let screen = capture::screen_at(from).rect;
        Some((a.set.clone(), b.anchor(item), s.tool, s.film, screen))
    }) else {
        return;
    };
    let hz = record::hz(capture::monitor(&screen));
    let m = if item == Item::Timer {
        inner_menu(TIMER, &set, hz).unwrap_or_default()
    } else {
        let mut m = Menu::new();
        m.title("Save to");
        add_places(&mut m, &set);
        m.line();
        if theme::design() == theme::Design::Cupertino {
            // The toolbar has no button for it.
            m.title("Timer");
            add_timer(&mut m, &set);
            m.line();
        }
        if film {
            m.title("Video");
            add_video(&mut m, &set, Some(tool), hz);
        } else {
            m.title("Format");
            add_formats(&mut m, &set);
        }
        m.line();
        m.title("Options");
        m.item(30, "Show Floating Thumbnail", set.thumbnail);
        m.item(31, "Remember Last Selection", set.remember);
        m.item(32, "Show Mouse Pointer", set.pointer);
        if !film {
            m.item(33, "Play Sound", set.sound);
        }
        m
    };
    let id = ask(m, at, &set, hz);
    if id == 13 {
        // The folder window would open behind the overlay.
        with(|a| a.stop());
        choose_option(id);
        with(|a| a.begin(tool, true, false));
        return;
    }
    choose_option(id);
    with(|a| {
        if let Some(s) = &mut a.session {
            s.hover = None;
        }
        a.paint_bar();
    });
}

pub(super) fn tray_menu() {
    let Some((set, film)) = with(|a| (a.set.clone(), a.film.is_some())) else {
        return;
    };
    let at = mouse();
    let hz = record::hz(capture::monitor(&capture::screen_at(at).rect));
    let mut m = Menu::new();
    let keys = |name: &str, i: usize| format!("{name}\t{}", set.keys[i].name());
    if film {
        m.item(5, &keys("Stop Recording", 2), false);
        m.line();
    }
    m.item(1, &keys("Capture Entire Screen", 0), false);
    m.item(2, &keys("Capture Portion or Window", 1), false);
    if !film {
        m.item(3, &keys("Capture Toolbar", 2), false);
        m.item(4, "Record Screen…", false);
    }
    m.line();
    m.title("Options");
    let place = match (&set.save_dir, set.to_clipboard) {
        (_, true) => "Clipboard".into(),
        (Some(d), _) => folder_name(d),
        _ => "Desktop".into(),
    };
    m.more(SAVE_TO, "Save to", &place);
    m.more(TIMER, "Timer", &timer_name(set.timer));
    m.more(
        FORMAT,
        "Picture Format",
        if set.hdr { "HDR" } else { "SDR" },
    );
    m.more(VIDEO, "Video", "");
    m.item(30, "Show Floating Thumbnail", set.thumbnail);
    m.item(31, "Remember Last Selection", set.remember);
    m.item(32, "Show Mouse Pointer", set.pointer);
    m.item(33, "Play Sound", set.sound);
    m.item(40, "Open at Login", at_login());
    m.line();
    m.item(42, "Settings…", false);
    m.item(41, "Quit Cornershot", false);
    match ask(m, at, &set, hz) {
        1 => drop(with(|a| {
            a.shoot(What::Screens, false, Pointers::now(), false)
        })),
        2 => drop(with(|a| a.begin(Tool::Area, false, false))),
        3 => drop(with(|a| a.begin(Tool::Area, true, false))),
        4 => drop(with(|a| {
            a.set.film = true;
            a.set.save();
            a.begin(Tool::Area, true, false)
        })),
        5 => drop(with(|a| a.stop_film())),
        40 => set_at_login(!at_login()),
        41 => unsafe { PostQuitMessage(0) },
        42 => open_sheet(sheet::Page::Shortcuts),
        id => choose_option(id),
    }
}

pub(super) fn thumb_menu() {
    let Some(Some((shot, dir))) = with(|a| {
        let shot = a.thumb.as_ref().and_then(|t| t.shot.clone());
        shot.map(|s| (s, a.save_dir()))
    }) else {
        return;
    };
    let film = shot.film.is_some();
    // First the places to save, then other apps, then the file itself.
    let mut m = Menu::new();
    m.item(1, "Save to Desktop", false);
    m.item(2, "Save to Documents", false);
    if dir != desktop() && dir != documents() {
        m.item(3, &format!("Save to {}", folder_name(&dir)), false);
    }
    // The clipboard holds a video only as a file, so it is also in the folder.
    let copy = if film {
        "Save and Copy"
    } else {
        "Save to Clipboard"
    };
    m.item(4, copy, false);
    m.line();
    m.item(5, "Open in Mail or Messages…", false);
    let viewer = share::viewer_name(if film { ".mp4" } else { ".png" });
    let viewer = viewer.unwrap_or("Viewer".into());
    m.item(6, &format!("Open in {viewer}"), false);
    m.line();
    m.item(7, "Show in Explorer", false);
    m.item(8, "Delete", false);
    m.item(9, if film { "Cut and Crop" } else { "Markup" }, false);
    m.item(10, "Close", false);
    let _ = with(|a| {
        a.thumb
            .as_ref()
            .map(|t| unsafe { KillTimer(Some(t.hwnd), T_STAY) })
    });
    let id = m.ask(mouse(), true);
    with(|a| {
        a.keys();
        // A new capture can replace the thumbnail while the menu is open.
        if a.thumb
            .as_ref()
            .and_then(|t| t.shot.as_ref())
            .is_none_or(|s| s.file != shot.file)
        {
            return;
        }
        match id {
            1 => a.dismiss(Some(desktop()), Then::Nothing),
            2 => a.dismiss(Some(documents()), Then::Nothing),
            3 | 10 => a.dismiss(None, Then::Nothing),
            4 if film => a.dismiss(None, Then::Copy),
            4 => {
                a.slide_away();
                a.got(Shot {
                    clip: true,
                    first: true,
                    ..shot
                });
            }
            5 => a.dismiss(None, Then::Share),
            6 => a.dismiss(None, Then::View),
            7 => a.dismiss(None, Then::Reveal),
            8 => {
                a.slide_away();
                throw_away(shot);
            }
            9 => a.edit(true),
            _ => restart_stay(a),
        }
    });
}
