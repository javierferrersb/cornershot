//! The keyboard hook. Windows keeps Win+Shift+number for the taskbar, so a normal hotkey
//! cannot take it, and also not the Print Screen key. The hook also lets Space, Esc and Alt work while another app keeps
//! the focus, so menus and active windows stay as they are.

use crate::keys::{self, PrintKey, Shortcut, Shortcuts};
use crate::log;
use crate::msg::*;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU8, AtomicU32, AtomicU64, Ordering::*};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// How much of the keyboard the capture owns now.
pub const OFF: u8 = 0;
pub const ALL: u8 = 1;
pub const ESC_ONLY: u8 = 2;
static MODE: AtomicU8 = AtomicU8::new(OFF);
/// Esc was pressed since the last `grab`.
static ESCAPED: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// The keys whose press was taken; their release must be taken too.
static TAKEN: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
const OURS: usize = 0x5646_4E44;
/// The packed shortcuts.
static KEYS: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
/// The command of the Print Screen key, or 0.
static PRINT: AtomicU8 = AtomicU8::new(0);
/// The window that waits for the keys of a new shortcut.
static RECORD: AtomicIsize = AtomicIsize::new(0);

/// The shortcuts from now on.
pub fn set(all: &Shortcuts, print: PrintKey) {
    for (to, s) in KEYS.iter().zip(all) {
        to.store(s.pack(), SeqCst);
    }
    let command = match print {
        PrintKey::Windows => 0,
        PrintKey::Screen => 3,
        PrintKey::Crosshair => 4,
        PrintKey::Toolbar => 5,
    };
    PRINT.store(command, SeqCst);
}

/// Sends all keys to this window as MSG_PRESSED, and nothing to other apps.
pub fn record(to: Option<HWND>) {
    RECORD.store(to.map_or(0, |h| h.0 as isize), SeqCst);
}

pub fn grab(mode: u8) {
    ESCAPED.store(false, SeqCst);
    MODE.store(mode, SeqCst);
}

pub fn escaped() -> bool {
    ESCAPED.load(SeqCst)
}

pub fn down(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

fn post(msg: u32, w: usize, l: isize) {
    post_to(TARGET.load(SeqCst), msg, w, l);
}
fn post_to(h: isize, msg: u32, w: usize, l: isize) {
    let _ = unsafe { PostMessageW(Some(HWND(h as _)), msg, WPARAM(w), LPARAM(l)) };
}

/// The key with all keys that a person holds.
fn with_held(vk: usize) -> Shortcut {
    // Windows reports the key "Alt Gr" as Ctrl and the right Alt. It writes signs.
    let sign = down(VK_RMENU) && down(VK_LCONTROL);
    Shortcut {
        win: down(VK_LWIN) || down(VK_RWIN),
        ctrl: down(VK_CONTROL) && !sign,
        alt: down(VK_MENU) && !sign,
        shift: down(VK_SHIFT),
        key: vk as u8,
    }
}

/// The held keys after this press or release. Windows changes them only after the hook.
fn held_after(vk: usize, on: bool) -> usize {
    let mut s = with_held(0);
    match vk {
        0x5B | 0x5C => s.win = on,
        0x11 | 0xA2 | 0xA3 => s.ctrl = on,
        0x12 | 0xA4 | 0xA5 => s.alt = on,
        0x10 | 0xA0 | 0xA1 => s.shift = on,
        _ => {}
    }
    s.pack() as usize
}

/// The command (3, 4 or 5) of a key, and if it copies the picture.
fn command(vk: usize) -> Option<(usize, bool)> {
    let now = with_held(vk);
    if vk == VK_SNAPSHOT.0 as usize {
        let n = PRINT.load(SeqCst) as usize;
        let free = !(now.win || now.alt || now.shift);
        return (n != 0 && free).then_some((n, now.ctrl));
    }
    let all = [0, 1, 2].map(|i: usize| Shortcut::unpack(KEYS[i].load(SeqCst)));
    keys::find(&all, now).map(|(i, clip)| (i + 3, clip))
}

/// Windows opens Start when Win goes up alone, and apps open a menu for Alt. This unused key
/// prevents that.
fn hide_press() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0xE8),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: OURS,
            },
        },
    };
    unsafe {
        SendInput(
            &[key(KEYBD_EVENT_FLAGS(0)), key(KEYEVENTF_KEYUP)],
            size_of::<INPUT>() as i32,
        )
    };
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let pass = || unsafe { CallNextHookEx(None, code, w, l) };
    if code != HC_ACTION as i32 {
        return pass();
    }
    let k = unsafe { &*(l.0 as *const KBDLLHOOKSTRUCT) };
    let vk = k.vkCode as usize & 0xFF;
    if k.dwExtraInfo == OURS {
        return pass();
    }
    let (slot, bit) = (&TAKEN[vk / 64], 1u64 << (vk % 64));
    let mode = MODE.load(SeqCst);
    let record = RECORD.load(SeqCst);
    let modifier = matches!(vk, 0x10 | 0x11 | 0x5B | 0x5C | 0xA0..=0xA3);
    if matches!(w.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
        if slot.fetch_and(!bit, SeqCst) & bit != 0 {
            if mode != OFF {
                post(MSG_KEY, vk, 0);
            }
            return LRESULT(1);
        }
        if mode == ALL {
            post(MSG_KEY, vk, 0);
        }
        if record != 0 {
            post_to(record, MSG_PRESSED, held_after(vk, false), 0);
        }
        return pass();
    }
    let repeat = slot.load(SeqCst) & bit != 0;
    if record != 0 {
        if modifier || matches!(vk, 0x12 | 0xA4 | 0xA5) {
            // Without this, Win alone would open Start.
            hide_press();
            post_to(record, MSG_PRESSED, held_after(vk, true), 0);
            return pass();
        }
        slot.fetch_or(bit, SeqCst);
        if !repeat {
            post_to(record, MSG_PRESSED, with_held(vk).pack() as usize, 0);
        }
        return LRESULT(1);
    }
    if let Some((n, clip)) = command(vk) {
        slot.fetch_or(bit, SeqCst);
        if !repeat {
            hide_press();
            post(MSG_HOTKEY, n, clip as isize);
        }
        return LRESULT(1);
    }
    if mode == ALL && modifier {
        post(MSG_KEY, vk, 1);
        return pass();
    }
    if mode == ALL || (mode == ESC_ONLY && vk == VK_ESCAPE.0 as usize) {
        slot.fetch_or(bit, SeqCst);
        if vk == VK_ESCAPE.0 as usize {
            ESCAPED.store(true, SeqCst);
        }
        if !repeat {
            post(MSG_KEY, vk, 1);
        }
        return LRESULT(1);
    }
    pass()
}

/// Runs on its own thread, so work in the interface never delays typing.
pub fn start(target: HWND) {
    TARGET.store(target.0 as isize, SeqCst);
    std::thread::spawn(|| unsafe {
        crate::clock::urgent();
        let module = GetModuleHandleW(None).unwrap_or_default();
        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0) {
            Err(e) => log(&format!("keyboard hook failed: {e}")),
            Ok(_) => {
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {}
            }
        }
    });
}
