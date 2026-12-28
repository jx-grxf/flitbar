// No console window when Flitbar starts from the Start menu.
#![windows_subsystem = "windows"]

mod autostart;
mod bench;
mod blockers;
mod canvas;
mod card;
mod catalog;
mod clipboard;
mod context_menu;
mod files;
mod images;
mod open;
mod panel;
mod ports;
mod preview;
mod project;
mod render;
mod search;
mod selection;
mod store;
mod switcher;
mod system;
mod theme;
mod tools;
mod tray;
mod update;
mod window;
mod windows_search;

use std::process::ExitCode;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, LPARAM, WPARAM};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
use windows::Win32::System::Threading::{CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, MB_ICONERROR, MessageBoxW, PostMessageW,
};
use windows::core::{HSTRING, w};

const HELP: &str = "\
A fast, native launcher for Windows 11

Usage: flitbar [OPTIONS]

Without options Flitbar starts in the background, or opens if it already runs.

Options:
      --bench    Measure speed and memory. Opens the window 30 times, takes about 20 seconds
      --quit     End the running Flitbar
      --restore  Give the taskbar button and Win+S back to the Windows search, and leave the
                 right click menu
  -h, --help     Print help
  -V, --version  Print version";

fn main() -> ExitCode {
    let option = std::env::args().nth(1);
    if option.as_deref().is_some_and(|option| option != "--tool") {
        // SAFETY: attaches to the terminal Flitbar was started from. Fails harmlessly without one.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    // SAFETY: called before the first window exists.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let result = match option.as_deref() {
        // Windows starts Flitbar with the second one for the right click menu.
        None | Some("-Embedding") => launch(),
        Some("--bench") => bench::bench(),
        Some("--quit") => quit(),
        // Not in the help, see `tools::run`.
        Some("--tool") => match tools::work_off() {
            Ok(()) => Ok(()),
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        },
        Some("--restore") => match windows_search::restore().and(context_menu::remove()) {
            Ok(()) => Ok(()),
            Err(error) => {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
        },
        Some("-h" | "--help") => {
            println!("{HELP}");
            Ok(())
        }
        Some("-V" | "--version") => {
            println!("flitbar {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(unknown) => {
            eprintln!("unknown option '{unknown}', try --help");
            return ExitCode::from(2);
        }
    };
    let Err(error) = result else { return ExitCode::SUCCESS };
    let text = HSTRING::from(format!("Flitbar could not start.\n\n{}", error.message()));
    // SAFETY: both strings live through the call.
    unsafe { MessageBoxW(None, &text, w!("Flitbar"), MB_ICONERROR) };
    ExitCode::FAILURE
}

/// Waits until the running Flitbar is gone, so its file can be replaced.
fn quit() -> windows::core::Result<()> {
    // SAFETY: `id` is valid for the call and the process handle is closed once.
    unsafe {
        let Ok(window) = FindWindowW(window::CLASS, None) else { return Ok(()) };
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let process = OpenProcess(PROCESS_SYNCHRONIZE, false, id)?;
        let posted = PostMessageW(Some(window), window::QUIT, WPARAM(0), LPARAM(0));
        if posted.is_ok() {
            WaitForSingleObject(process, 5000);
        }
        let _ = CloseHandle(process);
        posted
    }
}

/// One Flitbar per session: a second start opens the window of the first.
fn launch() -> windows::core::Result<()> {
    // SAFETY: the mutex is held until the process ends, `FindWindowW` only returns a handle to post to.
    unsafe {
        let _instance = CreateMutexW(None, false, w!("Local\\Flitbar.Instance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let window = FindWindowW(window::CLASS, None)?;
            return PostMessageW(Some(window), window::SHOW, WPARAM(window::BY_CLICK), LPARAM(0));
        }
        window::run(None)
    }
}
