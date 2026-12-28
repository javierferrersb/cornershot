#![windows_subsystem = "windows"]
//! Cornershot: a fast screenshot tool for Windows.

mod app;
mod ask;
mod capture;
mod clipboard;
mod clock;
mod cursor;
mod files;
mod geom;
mod gfx;
mod hook;
mod image;
mod keys;
mod markup;
mod menu;
mod msg;
mod overlay;
mod pointer;
mod record;
mod share;
mod sheet;
mod system;
mod theme;
mod thumb;
mod worker;

/// Set CORNERSHOT_DEBUG=1 to log timings and to let screen recorders see the interface.
pub fn debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("CORNERSHOT_DEBUG").is_some())
}

/// Problems go to cornershot.log in the temporary folder.
pub fn log(text: &str) {
    use std::io::Write;
    let timing = text.contains(" ms");
    if timing && !debug() {
        return;
    }
    let path = files::temp_dir().join("cornershot.log");
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{text}");
    }
}

fn main() {
    if debug() {
        match std::env::args().nth(1).as_deref() {
            Some("--record") => return record::try_out(),
            Some("--cut") => return record::cut::try_out(),
            _ => {}
        }
    }
    if let Err(e) = app::run() {
        log(&format!("stopped: {e}"));
        std::process::exit(1);
    }
}
