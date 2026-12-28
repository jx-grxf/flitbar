<div align="center">

<img src="assets/logo.svg" alt="" width="112">

# Flitbar

**Press a key, type two letters, you're there.**
A launcher and file search for Windows 11, native and written in Rust.

[![CI](https://github.com/jx-grxf/flitbar/actions/workflows/ci.yml/badge.svg)](https://github.com/jx-grxf/flitbar/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/platform-Windows%2011-111111)
![Rust](https://img.shields.io/badge/Rust-2024-ff7a45)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[Why](#why) · [Install](#install) · [Features](#features) · [Goals](#goals) · [Roadmap](#roadmap) · [Build](#build)

</div>

> [!NOTE]
> Flitbar is in beta. A ticked box works today, the rest are plans.

<div align="center">
<img src="assets/calculator.png" alt="Flitbar with the calculation (3,5+2)*12 and the result 66" width="720">
</div>

## Why

Windows search is slow, and it mixes web results into a search for your own files. Several good launchers fix that, but many of them draw their window with a browser engine or a large UI framework.

Flitbar takes the Spotlight idea and builds it directly on Windows: Win32 for the window, Direct2D for drawing, no web view.

<div align="center">
<img src="assets/welcome.png" alt="The first start asks whether to index files now, in the background or not at all" width="620">
</div>

File search is off until you say yes. Flitbar then remembers the names of your files, not what is in them, and the list never leaves your PC.

## Install

Download `flitbar-…-setup.exe` from the [releases](https://github.com/jx-grxf/flitbar/releases) and start it. It needs Windows 11 and no administrator rights. The installer is not signed yet, so Windows may warn: choose **More info**, then **Run anyway**.

There are two channels, and you can switch in the settings under **About**:

- **Stable** for everyone
- **Beta** gets new things first, built from the `dev` branch

Once a day Flitbar asks GitHub whether there is a newer version. It never installs one without your click, and you can switch the check off. Nothing else is sent anywhere, except a web search you start yourself.

<div align="center">
<img src="assets/about.png" alt="The About page with the version, the update channel and links" width="620">
</div>

## Features

<div align="center">
<img src="assets/features.png" alt="The features page: a small Flitbar shows each feature, with a switch for every one below" width="620">
</div>

The settings show everything Flitbar can do, act it out, and let you switch off what you do not need. Type `what flitbar can do` to get there.

<div align="center">
<img src="assets/filters.png" alt="Below the bar are apps, files, settings, commands, copied things, windows, projects and conversions, with conversions chosen" width="620">
</div>

Just type to search everywhere. To search only one kind of thing, click it or press <kbd>Tab</kbd>. Right click one to choose which are shown.

## Goals

| | Target | Measured |
|---|---|---|
| Hotkey to visible window | under 16 ms | 16 ms median, 21 ms p95 |
| Results after a keystroke | under 10 ms | 3.4 ms median, 6.7 ms p95 |
| File results | under 20 ms | 6 to 16 ms among 446,000 files, drawn as soon as they are there |
| Private memory | under 50 MB | 33 to 50 MB with 512,000 files indexed |
| CPU while hidden | 0 % | 0 % over 5 s |
| Telemetry | none | none |

Measured with `flitbar --bench` on a Ryzen 5 5600G and an RTX 2060 at 144 Hz with 100 % scaling, the file rows with `--example measure` and the real drives of that PC. The first row runs from a real key press until Windows has composed the window; the screen adds its own delay, and the window fades in over about a tenth of a second. You can type from the first moment.

## Roadmap

**0.1: the launcher**

- [x] Search window on a global hotkey, <kbd>Alt</kbd>+<kbd>Space</kbd> by default
- [x] Apps from the Start menu and the Microsoft Store, with fuzzy matching (`vsc` finds Visual Studio Code)
- [x] Ranking that learns what you open
- [x] Calculator, and units such as `10 km in miles`
- [x] Search only apps, files, settings and more with <kbd>Tab</kbd> or a click
- [x] Three looks: glass, neutral and compact
- [x] Installer without administrator rights, start with Windows
- [x] A welcome for the first start, a settings window and an icon next to the clock
- [x] Tools for the files selected in Explorer: smaller pictures, JPG, PNG, PDF, ZIP, extract, copy path
- [x] An entry in the right click menu of Explorer, off until you switch it on
- [x] A shelf for files: collect them from several folders, drag them out anywhere
- [x] Windows settings such as Bluetooth or sound, dark mode, lock, restart and shut down
- [x] Takes the place of the Windows search in the taskbar and on <kbd>Win</kbd>+<kbd>S</kbd>, and gives it back when you switch it off or uninstall
- [x] Smooth motion that follows the animation switch of Windows
- [x] Updates from inside Flitbar, with a stable and a beta channel
- [ ] Screen reader support

**0.2: files**

- [x] File names of all built-in drives, kept current while you work
- [x] Drives and folders you can switch off or leave out
- [ ] USB sticks and external disks (built, not tested with a real one yet)
- [x] Preview of pictures, PDFs, text and folders with <kbd>→</kbd>, and small pictures in the list
- [x] See which program uses a file that cannot be deleted, and close it

**0.3: for developers**

- [x] Find git repositories and open them in VS Code, with <kbd>Shift</kbd>+<kbd>Enter</kbd> in Explorer or with <kbd>Ctrl</kbd>+<kbd>Enter</kbd> in a terminal
- [x] See which process holds a port with `:3000`, and end it
- [x] `b64`, `json`, `hex` and `ts` convert in place
- [x] `uuid`, `sha256`, `url` and colours such as `#ff8a45`
- [x] Branch, changes and unpushed commits of a repository, and `run flitbar` starts the project

**0.4: yours**

- [ ] Plugins in any language
- [ ] Themes
- [x] Clipboard history for text, links, files and pictures with `clip`, off until you switch it on, never written to the disk
- [x] Go to an open window, or put it on one half of the screen
- [x] A switch for every feature, and a showcase of what it does
- [x] English and German

## Build

You need Windows 11, [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/jx-grxf/flitbar
cd flitbar
cargo run --release
```

Flitbar then waits in the background for <kbd>Alt</kbd>+<kbd>Space</kbd>. Click the gear or type `settings` for the hotkey, the look and the drives, or `quit` to end it. `packaging\build.ps1` builds the installer, it needs [Inno Setup 6](https://jrsoftware.org/isinfo.php).

Ideas and bug reports are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
