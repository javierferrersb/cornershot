//! Settings, file names and the move from the temporary folder to the chosen one.

use crate::geom::Rect;
use crate::keys::{self, PrintKey, Shortcuts};
use crate::record::plan::Compression;
use crate::theme::Design;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// None = the desktop.
    pub save_dir: Option<PathBuf>,
    pub to_clipboard: bool,
    pub timer: u32,
    pub thumbnail: bool,
    pub remember: bool,
    pub pointer: bool,
    pub sound: bool,
    pub hdr: bool,
    pub last_area: Option<Rect>,
    /// The toolbar records a video.
    pub film: bool,
    /// Frames per second of a video. 0 = as many as the display.
    pub fps: u32,
    pub compression: Compression,
    /// The sound of the computer, in videos of an area or a screen.
    pub computer_sound: bool,
    /// The sound of the app, in videos of a window.
    pub app_sound: bool,
    pub microphone: bool,
    pub keys: Shortcuts,
    pub print: PrintKey,
    pub design: Design,
    /// The welcome window was open once.
    pub welcomed: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            save_dir: None,
            to_clipboard: false,
            timer: 0,
            thumbnail: true,
            remember: true,
            pointer: false,
            sound: true,
            hdr: false,
            last_area: None,
            film: false,
            fps: 60,
            compression: Compression::default(),
            computer_sound: false,
            app_sound: false,
            microphone: false,
            keys: keys::USUAL,
            print: PrintKey::Windows,
            design: Design::default(),
            welcomed: false,
        }
    }
}

/// A file of ours in the folder for settings.
fn own_file(name: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("Cornershot").join(name)
}

/// Reads a settings file. Without a good file, all values are the usual ones.
pub fn load<T: Default + serde::de::DeserializeOwned>(name: &str) -> T {
    std::fs::read(own_file(name))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn store(name: &str, value: &impl Serialize) {
    let f = own_file(name);
    let _ = std::fs::create_dir_all(f.parent().unwrap());
    if let Err(e) = std::fs::write(&f, serde_json::to_vec_pretty(value).unwrap()) {
        crate::log(&format!("{name} not saved: {e}"));
    }
}

const SETTINGS: &str = "settings.json";

impl Settings {
    pub fn load() -> Self {
        let mut s: Settings = load(SETTINGS);
        s.keys = keys::checked(s.keys);
        s
    }
    pub fn save(&self) {
        store(SETTINGS, self);
    }
}

pub struct Stamp {
    pub y: u16,
    pub mo: u16,
    pub d: u16,
    pub h: u16,
    pub mi: u16,
    pub s: u16,
}

impl Stamp {
    pub fn now() -> Stamp {
        let n = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        Stamp {
            y: n.wYear,
            mo: n.wMonth,
            d: n.wDay,
            h: n.wHour,
            mi: n.wMinute,
            s: n.wSecond,
        }
    }
}

/// "Screenshot 2026-12-27 at 14.03.22".
pub fn shot_name(t: &Stamp) -> String {
    stamped("Screenshot", t)
}
pub fn film_name(t: &Stamp) -> String {
    stamped("Screen Recording", t)
}

fn stamped(what: &str, t: &Stamp) -> String {
    format!(
        "{what} {:04}-{:02}-{:02} at {:02}.{:02}.{:02}",
        t.y, t.mo, t.d, t.h, t.mi, t.s
    )
}

/// The first free name: "name.png", "name (2).png", ...
pub fn free_path(dir: &Path, stem: &str, end: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.{end}"));
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}).{end}")))
        .find(|p| !p.exists())
        .unwrap()
}

/// Drops from other apps can still read these files, so they stay for one day.
pub fn temp_dir() -> PathBuf {
    let d = std::env::temp_dir().join("Cornershot");
    let _ = std::fs::create_dir_all(&d);
    d
}

/// Removes pictures older than one day, now and then each hour.
pub fn keep_temp_clean() {
    std::thread::spawn(|| {
        loop {
            clean(&temp_dir());
            std::thread::sleep(Duration::from_secs(3600));
        }
    });
}

fn clean(dir: &Path) {
    let day = Duration::from_secs(24 * 3600);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok());
        if old.is_some_and(|a| a > day) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Moves the shot to `dir`. The temporary file goes away only after the copy is complete.
pub fn deliver(temp: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let stem = temp
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let end = temp.extension().unwrap_or_default().to_string_lossy();
    let to = free_path(dir, &stem, &end);
    if std::fs::rename(temp, &to).is_err() {
        std::fs::copy(temp, &to)?;
        let _ = std::fs::remove_file(temp);
    }
    Ok(to)
}

/// Puts a complete file in the place of another one. A player can hold the old one for a
/// moment after it closed.
pub fn replace(new: &Path, old: &Path) -> std::io::Result<()> {
    let mut left = 100;
    loop {
        match std::fs::rename(new, old) {
            Err(_) if left > 0 => {
                left -= 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            // The other folder can be on another drive.
            Err(_) => {
                std::fs::copy(new, old)?;
                return std::fs::remove_file(new);
            }
            done => return done,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_with_date_and_time() {
        let t = Stamp {
            y: 2026,
            mo: 1,
            d: 7,
            h: 9,
            mi: 3,
            s: 5,
        };
        assert_eq!(shot_name(&t), "Screenshot 2026-01-07 at 09.03.05");
        assert_eq!(film_name(&t), "Screen Recording 2026-01-07 at 09.03.05");
    }

    #[test]
    fn deliver_never_overwrites() {
        let d = std::env::temp_dir().join(format!("cornershot-test-{}", std::process::id()));
        let (a, b) = (d.join("in"), d.join("out"));
        std::fs::create_dir_all(&a).unwrap();
        for body in ["one", "two"] {
            std::fs::write(a.join("s.png"), body).unwrap();
            deliver(&a.join("s.png"), &b).unwrap();
        }
        assert!(!a.join("s.png").exists());
        assert_eq!(std::fs::read_to_string(b.join("s.png")).unwrap(), "one");
        assert_eq!(std::fs::read_to_string(b.join("s (2).png")).unwrap(), "two");
        std::fs::write(a.join("s.mp4"), "film").unwrap();
        let to = deliver(&a.join("s.mp4"), &b).unwrap();
        assert_eq!(to, b.join("s.mp4"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn old_settings_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"timer":5}"#).unwrap();
        assert!(s.timer == 5 && s.thumbnail && s.save_dir.is_none() && s.fps == 60);
        assert_eq!(s.design, Design::Cupertino);
    }

    #[test]
    fn only_old_temporary_files_go() {
        let d = std::env::temp_dir().join(format!("cornershot-clean-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for (name, hours) in [("new.png", 23), ("old.png", 25)] {
            let f = std::fs::File::create(d.join(name)).unwrap();
            let age = Duration::from_secs(hours * 3600);
            f.set_modified(std::time::SystemTime::now() - age).unwrap();
        }
        clean(&d);
        assert!(d.join("new.png").exists() && !d.join("old.png").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
