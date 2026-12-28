//! The numbers of our own window messages and timers, in one place, so none is used twice.

use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// wparam = 3, 4 or 5; lparam = 1 with Ctrl.
pub const MSG_HOTKEY: u32 = WM_APP + 1;
/// wparam = key, lparam = 1 for a press.
pub const MSG_KEY: u32 = WM_APP + 2;
/// lparam = Box<Shot>.
pub const MSG_SHOT: u32 = WM_APP + 3;
/// The capture gave no picture.
pub const MSG_FAILED: u32 = WM_APP + 4;
pub const MSG_TRAY: u32 = WM_APP + 10;
pub const MSG_OPTIONS: u32 = WM_APP + 11;
pub const MSG_DRAG: u32 = WM_APP + 12;
pub const MSG_THUMB_MENU: u32 = WM_APP + 13;
pub const MSG_NOT_SAVED: u32 = WM_APP + 14;
/// lparam = Box<PathBuf>.
pub const MSG_SHARE: u32 = WM_APP + 15;
/// The clock of the display, during a capture and a drag.
pub const MSG_FRAME: u32 = WM_APP + 16;
pub const MSG_PANEL: u32 = WM_APP + 17;
/// The marks are done: lparam = Box<markup::Closed>.
pub const MSG_EDITED: u32 = WM_APP + 18;
/// Text was found: wparam = number of the search, lparam = Box<Vec<Word>>.
pub const MSG_WORDS: u32 = WM_APP + 19;
/// The file for the share window is ready: lparam = Box<PathBuf>.
pub const MSG_SHARE_FILE: u32 = WM_APP + 20;
/// The search for the subject ended: wparam = its number, lparam = Box<Option<Subject>>.
pub const MSG_SUBJECT: u32 = WM_APP + 21;
/// For the open menu: wparam = 0 for a new look of Windows, 1 to close.
pub const MSG_MENU: u32 = WM_APP + 22;
/// News of the recording: lparam = Box<record::News>.
pub const MSG_FILM: u32 = WM_APP + 23;
/// Copy a file: lparam = Box<PathBuf>.
pub const MSG_COPY_FILE: u32 = WM_APP + 24;
/// News of the player: wparam = one of the numbers in markup::player.
pub const MSG_PLAYER: u32 = WM_APP + 25;
/// A video file is complete: wparam = its number, lparam = Box<markup::film::Made>.
pub const MSG_CUT: u32 = WM_APP + 26;
/// A small picture of a video: wparam = its number, lparam = Box<Image>.
pub const MSG_STILL: u32 = WM_APP + 27;
/// A new setting: lparam = Box<sheet::Change>.
pub const MSG_CHANGED: u32 = WM_APP + 30;
/// Keys for a new shortcut: wparam = the packed shortcut. Without a key, only the keys that
/// a person holds changed.
pub const MSG_PRESSED: u32 = WM_APP + 31;
/// The question of Windows about captures: lparam = Box<Option<Rect>>, its place while it is
/// open.
pub const MSG_ASK: u32 = WM_APP + 32;

pub const T_COUNT: usize = 1;
pub const T_STAY: usize = 2;
pub const T_LEAVE: usize = 3;
pub const T_AVOID: usize = 5;
pub const T_LAND: usize = 6;
pub const T_GONE: usize = 7;
pub const T_CARET: usize = 8;
pub const T_TIP: usize = 9;
pub const T_TOOK: usize = 10;
pub const T_FILM: usize = 11;
pub const T_WORK: usize = 12;
pub const T_BLINK: usize = 13;

/// A chosen line of a menu in the design "Cupertino" is off and on again, this long each.
pub const BLINK_MS: u32 = 55;
