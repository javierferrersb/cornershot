# Development

## Build

You need Rust and the Visual Studio C++ build tools. The Windows SDK (`rc.exe`) adds the icon and the version to the program. Without it, the build shows a warning and continues.

```powershell
cargo build --release
```

The program is `target\release\cornershot.exe`. The C++ runtime is part of it, so it runs on a computer without other installations.

## Check

```powershell
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Make a release

`store/package.ps1` makes two files in `target\release-files`: the package for the Microsoft Store and the zip file for GitHub. The version comes from `Cargo.toml`. `store/icons.ps1` draws all icons again.

## The parts

- `hook.rs`: a keyboard hook, because Windows keeps Win+Shift+number for the taskbar. It handles the shortcuts and Print Screen, and all keys only while a capture is open or while Settings waits for a new shortcut. It stores nothing.
- `keys.rs`: the shortcuts, their names, and which ones are not possible.
- `ask.rs`: the question of Windows about the line around captures (only in the Store version), and the card that points to "Yes".
- `sheet/`: the welcome window and the settings. `pages.rs` lists the parts and their places, `paint.rs` draws them.
- `overlay.rs`: one transparent window. DWM moves the shapes on the GPU, so a drag draws nothing again. The window never takes the focus.
- `cursor.rs`: the pointers. The numbers are a part of the pointer picture, so the display hardware moves them without a delay.
- `clock.rs`: one tick for each frame of the display (60, 120 Hz or more, also after a change), and priority under load.
- `capture.rs`: GDI for the screen, because it was the fastest in tests, also with all cores busy. Windows.Graphics.Capture for one window (also when other windows cover it), for all captures of an HDR display, and for the pointer.
- `image.rs`: the round corners, outline and shadow of a window picture, and the PNG file.
- `thumb.rs`, `share.rs`, `clipboard.rs`: the thumbnail, drag, share window and clipboard.
- `record/`: the screen recorder. Frames go from Windows.Graphics.Capture to the video encoder and stay on the graphics card. `plan.rs` and `mix.rs` have the numbers and the sound mix, without Windows calls. `cut.rs` writes a cut and cropped video, and `mp4.rs` reads the times of its frames. `mod.rs` lists the other parts. Without a hardware encoder, Windows encodes on the processor.
- `menu.rs`: the menus of the tray, the toolbar and the thumbnail.
- `app/`: the capture session (`session.rs`), what comes after it (`corner.rs`), a recording that runs (`film.rs`), menus and tray (`menus.rs`).
- `theme.rs`: the two themes with their measures, and the colors of the interface. `markup/bar.rs` has the toolbar of Redmond, and `markup/cupertino.rs` that of Cupertino. `markup/parts.rs` draws the buttons for the editor and the capture toolbar.
- `markup/`: the editors for pictures (`editor.rs`) and videos (`film.rs`). `shell.rs` has the window that both use, and `crop.rs` the crop tool. `mark.rs` is the model and has no Windows calls. `paint.rs` draws the marks, with the same code for the screen and for the file. `mod.rs` lists the other parts.
- `pointer.rs`: "Show Mouse Pointer". The pointer goes where it was when you pressed the shortcut. If that is outside the picture, it goes where the selection ended.
- `markup/subject.rs`, `markup/glow.rs`: find the subject of a picture, and the light around it.
- `msg.rs`: the numbers of all messages and timers.

Settings are in `%APPDATA%\Cornershot\settings.json`. The last styles and the signatures are in `markup.json` next to it. Problems go to `%TEMP%\Cornershot\cornershot.log`. With `CORNERSHOT_DEBUG=1`, the log also has timings, and screen recorders can see the interface. The value `hidden` keeps the interface out of captures, as in normal use. In this mode, `CORNERSHOT_SCREENS=1,1.5` divides the main display into two displays with the scales 100 % and 150 %, for tests of scales and of a second display. The file `%TEMP%\Cornershot\look` with the word `dark` or `light`, and if you want an accent color (`dark e5a72c`), then changes the look, for tests of a change while the program runs.

## Known limits

- In recordings: a pause, and the menus of a window in window mode
- Screen readers cannot read the menus
- In Markup: image descriptions
- The HDR format is a 16-bit PNG (BT.2020, PQ). Apps that do not know it, such as Paint, can show pale colors. It is used only when a part is brighter than normal white
- The shortcuts do not work while a window that runs as administrator has the focus
