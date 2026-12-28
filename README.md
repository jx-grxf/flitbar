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
> Flitbar is in early development. There is no download yet, but you can build it. A ticked box works today, the rest are plans.

<div align="center">
<img src="assets/calculator.png" alt="Flitbar with the calculation (3,5+2)*12 and the result 66" width="720">
</div>

## Why

Windows search is slow, and it mixes web results into a search for your own files. Several good launchers fix that, but many of them draw their window with a browser engine or a large UI framework.

Flitbar takes the Spotlight idea and builds it directly on Windows: Win32 for the window, Direct2D for drawing, no web view.

## Goals

| | Target | Measured |
|---|---|---|
| Hotkey to visible window | under 16 ms | 13.2 ms median, 17.9 ms p95 |
| Results after a keystroke | under 10 ms | 1.5 ms median, 2.2 ms p95 |
| Private memory | under 50 MB | 62 MB, not there yet |
| CPU while hidden | 0 % | about 0.3 % of one core over 5 s |
| Telemetry | none | none |

Measured with `flitbar --bench` on a Ryzen 5 5600G and an RTX 2060 at 144 Hz, without file search. The first row runs from a real key press until Windows has composed the window; the screen adds its own delay.

## Roadmap

**0.1: the launcher**

- [x] Search window on a global hotkey, <kbd>Alt</kbd>+<kbd>Space</kbd> by default
- [x] Apps from the Start menu and the Microsoft Store, with fuzzy matching (`vsc` finds Visual Studio Code)
- [x] Ranking that learns what you open
- [x] Calculator
- [x] Three looks: glass, neutral and compact
- [x] Installer without administrator rights, start with Windows
- [ ] Updates from inside Flitbar
- [ ] Screen reader support

**0.2: files**

- [ ] File index read straight from NTFS and kept current while you work
- [ ] Several drives and USB sticks, with drives and folders you can exclude
- [ ] Take the place of the Windows search icon and <kbd>Win</kbd>+<kbd>S</kbd>, optional and reversible

**0.3: for developers**

- [x] Find git repositories and open them in VS Code, with <kbd>Shift</kbd>+<kbd>Enter</kbd> in Explorer or with <kbd>Ctrl</kbd>+<kbd>Enter</kbd> in a terminal
- [x] See which process holds a port with `:3000`, and end it
- [x] `b64`, `json`, `hex` and `ts` convert in place
- [ ] UUIDs and hashes

**0.4: yours**

- [ ] Plugins in any language
- [ ] Themes
- [ ] Clipboard history

## Build

You need Windows 11, [Rust](https://rustup.rs) and the Visual Studio C++ build tools.

```powershell
git clone https://github.com/jx-grxf/flitbar
cd flitbar
cargo run --release
```

Flitbar then waits in the background for <kbd>Alt</kbd>+<kbd>Space</kbd>. Type `settings` to change the hotkey and the look, or `quit` to end it. `packaging\build.ps1` builds the installer, it needs [Inno Setup 6](https://jrsoftware.org/isinfo.php).

Ideas and bug reports are welcome, see [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE)
