//! Small questions to Windows: folders, theme, login, dialogs.

use crate::geom::{Pt, pt};
use crate::log;
use std::path::PathBuf;
use windows::ApplicationModel::{Package, StartupTask, StartupTaskState};
use windows::Graphics::Capture::{GraphicsCaptureAccess, GraphicsCaptureAccessKind};
use windows::Security::Authorization::AppCapabilityAccess::AppCapabilityAccessStatus;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

fn known_folder(id: &GUID, name: &str) -> PathBuf {
    unsafe {
        match SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default();
                CoTaskMemFree(Some(p.0 as _));
                PathBuf::from(s)
            }
            Err(_) => std::env::var_os("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_default()
                .join(name),
        }
    }
}
pub fn desktop() -> PathBuf {
    known_folder(&FOLDERID_Desktop, "Desktop")
}
pub fn documents() -> PathBuf {
    known_folder(&FOLDERID_Documents, "Documents")
}

/// Opens the picture in the default viewer.
pub fn shell_open(p: &std::path::Path) {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let file = HSTRING::from(p.as_os_str());
    let r = unsafe { ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL) };
    if r.0 as isize <= 32 {
        log(&format!("open failed: {}", r.0 as isize));
    }
}

pub fn dark_mode() -> bool {
    dark(w!("AppsUseLightTheme"))
}

/// Tells all our windows that the look changed, as Windows does after a change of its own.
pub fn new_look() {
    unsafe extern "system" fn tell(h: HWND, _: LPARAM) -> BOOL {
        let _ = unsafe { PostMessageW(Some(h), WM_THEMECHANGED, WPARAM(0), LPARAM(0)) };
        true.into()
    }
    let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(tell), LPARAM(0)) };
}

/// Reads one of the settings for colors.
fn look(setting: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            setting,
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        )
    };
    r.is_ok().then_some(v)
}

/// The size of the pointer that a person chose in Windows. 32 is normal.
pub fn pointer_size() -> u32 {
    let (mut v, mut n) = (0u32, 4u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Control Panel\\Cursors"),
            w!("CursorBaseSize"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut v as *mut u32 as _),
            Some(&mut n),
        )
    };
    if r.is_ok() { v.clamp(32, 256) } else { 32 }
}

/// Windows has one setting for apps and one for the taskbar.
pub fn dark(setting: PCWSTR) -> bool {
    // For tests: another look without a change to the Windows theme.
    match std::env::var("CORNERSHOT_DEBUG").as_deref() {
        Ok("dark") => return true,
        Ok("light") => return false,
        _ => {}
    }
    // This file changes the look while the program runs.
    if crate::debug()
        && let Ok(s) = std::fs::read_to_string(crate::files::temp_dir().join("look"))
    {
        return s.trim().starts_with("dark");
    }
    look(setting) == Some(0)
}

/// The accent color of Windows, in the tone that Windows uses for its own buttons.
pub fn accent(dark: bool) -> [f32; 4] {
    let color = |r: u8, g: u8, b: u8| [r, g, b, 255].map(|v| v as f32 / 255.0);
    // The file for tests can name a color after the look, as in "dark e5372c".
    if crate::debug()
        && let Ok(s) = std::fs::read_to_string(crate::files::temp_dir().join("look"))
        && let Some(c) = s.split_whitespace().nth(1)
        && let Ok(c) = u32::from_str_radix(c, 16)
    {
        return color((c >> 16) as u8, (c >> 8) as u8, c as u8);
    }
    // Eight tones of four bytes, from light to dark. The fourth is the color itself.
    let (mut v, mut n) = ([0u8; 32], 32u32);
    let r = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Accent"),
            w!("AccentPalette"),
            RRF_RT_REG_BINARY,
            None,
            Some(v.as_mut_ptr() as _),
            Some(&mut n),
        )
    };
    match (r.is_ok() && n == 32, dark) {
        (true, _) => {
            let i = if dark { 4 } else { 16 };
            color(v[i], v[i + 1], v[i + 2])
        }
        (_, true) => color(76, 194, 255),
        _ => color(0, 103, 192),
    }
}

/// Without transparency, Windows gives no picture of what is behind a window.
pub fn transparency() -> bool {
    look(w!("EnableTransparency")) != Some(0)
}

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// Task Manager and Settings can turn a login program off; they note it here.
const APPROVED_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");

fn login_command() -> HSTRING {
    let exe = std::env::current_exe().unwrap_or_default();
    HSTRING::from(format!("\"{}\"", exe.display()))
}

/// True in the version from the Microsoft Store. The package of another program that started
/// us does not count.
pub fn from_store() -> bool {
    static YES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *YES.get_or_init(|| {
        let folder = || -> Result<PathBuf> {
            let p = Package::Current()?.InstalledPath()?;
            Ok(PathBuf::from(p.to_os_string()))
        };
        std::env::current_exe().is_ok_and(|exe| folder().is_ok_and(|f| exe.starts_with(f)))
    })
}

/// The entry of a Store app in the list of startup apps. Its name is in the package manifest.
fn startup_task() -> Result<StartupTask> {
    StartupTask::GetAsync(h!("CornershotLogin"))?.join()
}

/// Turns the entry on or off. Windows does not let an app turn on what the user turned off in
/// the list, so then the list opens.
fn set_startup_task(on: bool) -> Result<()> {
    let task = startup_task()?;
    if !on {
        return task.Disable();
    }
    let now = task.RequestEnableAsync()?.join()?;
    if now == StartupTaskState::DisabledByUser {
        shell_open("ms-settings:startupapps".as_ref());
    }
    Ok(())
}

/// Lets a Store app capture without the yellow line of Windows around the window or display.
/// Windows asks the user one time, and remembers the answer.
/// Other programs need no permission.
pub fn ask_for_captures() {
    if !from_store() {
        return;
    }
    let ask = || GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless);
    match ask().and_then(|a| a.join()) {
        Ok(AppCapabilityAccessStatus::Allowed) => {}
        r => log(&format!("capture without a line: {r:?}")),
    }
}

/// True if Windows starts exactly this program at login.
pub fn at_login() -> bool {
    if from_store() {
        use StartupTaskState as S;
        return startup_task()
            .and_then(|t| t.State())
            .is_ok_and(|s| s == S::Enabled || s == S::EnabledByPolicy);
    }
    let (mut v, mut off) = ([0u16; 600], [0u8; 12]);
    let (mut n, mut m) = (size_of_val(&v) as u32, 12u32);
    unsafe {
        let name = w!("Cornershot");
        let to = Some(v.as_mut_ptr() as _);
        let r = RegGetValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            name,
            RRF_RT_REG_SZ,
            None,
            to,
            Some(&mut n),
        );
        let to = Some(off.as_mut_ptr() as _);
        // An odd first byte means that the user turned it off there.
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            APPROVED_KEY,
            name,
            RRF_RT_REG_BINARY,
            None,
            to,
            Some(&mut m),
        );
        let end = v.iter().position(|c| *c == 0).unwrap_or(0);
        r.is_ok() && v[..end] == *login_command() && off[0] & 1 == 0
    }
}

pub fn set_at_login(on: bool) {
    if from_store() {
        if let Err(e) = set_startup_task(on) {
            log(&format!("open at login: {e}"));
        }
        return;
    }
    let r = unsafe {
        let name = w!("Cornershot");
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED_KEY, name);
        if on {
            let v = login_command();
            let bytes = (v.len() as u32 + 1) * 2;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                name,
                REG_SZ.0,
                Some(v.as_ptr() as _),
                bytes,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, name)
        }
    };
    if r.is_err() {
        log(&format!("open at login: {r:?}"));
    }
}

pub fn pick_folder(owner: HWND, start: PathBuf) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = d.SetTitle(w!("Save screenshots to"));
        if let Ok(i) =
            SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(start.as_os_str()), None)
        {
            let _ = d.SetFolder(&i);
        }
        d.Show(Some(owner)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}

pub fn mouse() -> Pt {
    let mut p = POINT::default();
    let _ = unsafe { GetCursorPos(&mut p) };
    pt(p.x, p.y)
}
