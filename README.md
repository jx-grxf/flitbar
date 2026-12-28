<div align="center">

<img src="assets/logo.svg" alt="" width="112">

# Flitbar

**Press a key, type two letters, you're there.**
A launcher and file search for Windows 11, native and written in Rust.

[![CI](https://github.com/jx-grxf/flitbar/actions/workflows/ci.yml/badge.svg)](https://github.com/jx-grxf/flitbar/actions/workflows/ci.yml)
![Platform](https://img.shields.io/badge/platform-Windows%2011-111111)
![Rust](https://img.shields.io/badge/Rust-2024-ff7a45)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

[Why](#why) · [Goals](#goals) · [Roadmap](#roadmap) · [Build](#build)

</div>

> [!NOTE]
> Flitbar has just started. There is nothing to download yet, and the features below are plans until their box is ticked.

## Why

Windows search is slow, and it mixes web results into a search for your own files. Several good launchers fix that, but many of them draw their window with a browser engine or a large UI framework.

Flitbar takes the Spotlight idea and builds it directly on Windows: Win32 for the window, Direct2D for drawing, no web view.

## Goals

These are targets, not measurements. Real numbers replace them once there is something to measure.

| | Target |
|---|---|
| Hotkey to visible window | under 16 ms |
| Results after a keystroke | under 10 ms |
| Memory of the search window's process | under 50 MB |
| CPU while hidden | 0 % |
| Telemetry | none |

## Roadmap

**0.1: the launcher**

- [ ] Search window on a global hotkey
- [ ] Apps from the Start menu and the Microsoft Store, with fuzzy matching (`vsc` finds Visual Studio Code)
- [ ] Ranking that learns what you open
- [ ] Calculator

**0.2: files**

- [ ] File index read straight from NTFS and kept current while you work
- [ ] Take the place of the Windows search icon and <kbd>Win</kbd>+<kbd>S</kbd>, optional and reversible

**0.3: for developers**

- [ ] Find git repositories and open them in an editor or terminal
- [ ] See which process holds a port, and end it
- [ ] Base64, JSON, UUID, hashes and timestamps in place

**0.4: yours**

- [ ] Plugins in any language
- [ ] Themes
- [ ] Clipboard history

## Build

You need Windows 11, [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/jx-grxf/flitbar
cd flitbar
cargo run
```

Ideas and bug reports are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
