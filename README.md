<p align="center"><img src="docs/icon.png" width="96" alt=""></p>
<h1 align="center">Cornershot</h1>
<p align="center">macOS screenshot experience for Windows.</p>
<p align="center">
  <a href="https://apps.microsoft.com/detail/9NV6CB3B7097">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="https://get.microsoft.com/images/en-us%20light.svg">
      <img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get Cornershot from the Microsoft Store">
    </picture>
  </a>
</p>

![On the left, a new screenshot floats in the corner of the screen. On the right, the same screenshot is open in the Markup editor.](docs/main.png)

Press a shortcut and drag. The picture floats in the corner of the screen. Drag it into an app, click it to mark it up, or ignore it and it goes to your folder.

## Install

Get Cornershot from the [Microsoft Store](https://apps.microsoft.com/detail/9NV6CB3B7097). It is free, and the Store keeps it up to date.

You can also download the zip file from [Releases](https://github.com/javierferrersb/cornershot/releases), unpack it and start `cornershot.exe`. There is no installer. The app lives in the tray.

The program on GitHub has no signature, so Windows can show a warning at the first start.

Cornershot needs Windows 11.

## Shortcuts

| Keys | What happens |
| --- | --- |
| <kbd>Win</kbd> <kbd>Shift</kbd> <kbd>3</kbd> | Captures each screen |
| <kbd>Win</kbd> <kbd>Shift</kbd> <kbd>4</kbd> | Captures the area that you drag |
| <kbd>Win</kbd> <kbd>Shift</kbd> <kbd>4</kbd>, then <kbd>Space</kbd> | Captures the window that you click |
| <kbd>Win</kbd> <kbd>Shift</kbd> <kbd>5</kbd> | Opens the toolbar for pictures and videos |

Add <kbd>Ctrl</kbd> to copy and save no file. You can change all shortcuts in Settings, and choose what Print Screen does.

## What it does

![Cornershot captures an area, marks it up, captures a window, records a video and shows its two themes](docs/demo.webp)

[Open it as a video](docs/cornershot.mp4) to pause it or to see it in full quality (39 seconds, no sound).

### Mark up

Arrows, shapes, text, a text marker, signatures, crop and rotate. Text in the picture is selectable. If the picture shows a person or an object, a right click can copy only that.

![The editor with an arrow and a text on a picture](docs/markup.png)

### Capture a window

A window picture has round corners, a shadow and a clear background. It works when other windows cover it.

![A captured window with its shadow in the editor](docs/window.png)

### Record

Record an area, a window or the entire screen, with the sound of the computer and the microphone if you want them. Then cut the start and the end, or crop the video.

![The video editor with the strip to cut a video](docs/video.png)

### Dark mode and two themes

Cornershot follows the light or dark mode of Windows. **Cupertino** is the normal theme. **Redmond** has the look of Windows.

| Cupertino, dark | Redmond, light |
| --- | --- |
| ![The editor in the Cupertino theme](docs/dark.png) | ![The editor in the Redmond theme](docs/redmond.png) |

### Every display

Cornershot adapts to the scale, the refresh rate and HDR of each display, also when they change while it runs.

## Privacy

Your pictures and videos stay on your computer. Cornershot has no account, no ads and no statistics, and it sends nothing to the internet. Read the [privacy policy](PRIVACY.md).

## More

- [Guide](docs/guide.md): all keys and options
- [Development](docs/development.md): the build, the parts of the code and the known limits
- [Report a problem](https://github.com/javierferrersb/cornershot/issues)

## License

[MIT](LICENSE). [THIRD-PARTY.md](THIRD-PARTY.md) lists the work of other people in the app, for example the small [U-2-Net](https://github.com/xuebinqin/U-2-Net) model that finds the subject of a picture.
