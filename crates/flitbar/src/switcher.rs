//! The open windows: finding them, going to one, and putting it on one half of the screen.

use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SW_RESTORE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindowAsync, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

use crate::ports::process_path;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub id: isize,
    pub title: String,
    pub program: String,
}

impl Open {
    /// The name of the program, unless it only hosts apps from the Store.
    pub fn app(&self) -> &str {
        let name = self.program.rsplit('\\').next().unwrap_or_default();
        let name = name.strip_suffix(".exe").unwrap_or(name);
        if name == "ApplicationFrameHost" { "" } else { name }
    }
}

/// What Alt+Tab would show, the last used first, without Flitbar.
pub fn all() -> Vec<Open> {
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the callback only runs during the call and gets a pointer to `found`.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut found) as isize)) };
    let own = std::process::id();
    let open = found.into_iter().filter_map(|window| {
        let (mut text, mut process) = ([0u16; 256], 0);
        // SAFETY: the buffers are valid for the calls. The title of a window of another program comes from
        // Windows, so a program that hangs cannot block this.
        let length = unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            GetWindowTextW(window, &mut text)
        };
        let title = String::from_utf16_lossy(&text[..length as usize]);
        (!title.trim().is_empty() && process != own).then(|| Open {
            id: window.0 as isize,
            title,
            program: process_path(process).unwrap_or_default(),
        })
    });
    open.collect()
}

extern "system" fn collect(window: HWND, found: LPARAM) -> BOOL {
    // SAFETY: `found` is the list from `all`, which lives through the enumeration. The rest only asks.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let own_button = style & WS_EX_APPWINDOW.0 != 0;
        let helper = style & WS_EX_TOOLWINDOW.0 != 0 || GetWindow(window, GW_OWNER).is_ok();
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if IsWindowVisible(window).as_bool() && cloaked == 0 && (own_button || !helper) {
            (*(found.0 as *mut Vec<HWND>)).push(window);
        }
    }
    true.into()
}

/// Works only while Flitbar itself is in front.
pub fn focus(id: isize) {
    let window = HWND(id as _);
    // SAFETY: a window that is gone makes the calls fail. None of them waits for the other program.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
        }
        let _ = SetForegroundWindow(window);
    }
}

/// Fills the left or right half of the screen the window is on.
pub fn half(id: isize, right: bool) -> Result<(), String> {
    let window = HWND(id as _);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: all out pointers are valid for their calls. A window that is gone makes them fail.
    unsafe {
        if IsZoomed(window).as_bool() || IsIconic(window).as_bool() {
            let _ = ShowWindowAsync(window, SW_RESTORE);
            // The other program restores the window when it gets to it.
            for _ in 0..20 {
                std::thread::sleep(Duration::from_millis(25));
                if !IsZoomed(window).as_bool() && !IsIconic(window).as_bool() {
                    break;
                }
            }
        }
        let _ = GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut info);
        let (mut outer, mut seen) = (RECT::default(), RECT::default());
        GetWindowRect(window, &mut outer).map_err(|error| error.message())?;
        let size = size_of::<RECT>() as u32;
        let known = DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size);
        if known.is_err() {
            seen = outer;
        }
        let RECT { left, top, right: end, bottom } = halved(info.rcWork, right);
        // Windows have a border nobody sees, which has to reach over the edge.
        let (x, y) = (left - (seen.left - outer.left), top - (seen.top - outer.top));
        let (width, height) = (end + (outer.right - seen.right) - x, bottom + (outer.bottom - seen.bottom) - y);
        let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        SetWindowPos(window, None, x, y, width, height, flags).map_err(|error| error.message())
    }
}

fn halved(work: RECT, right: bool) -> RECT {
    let middle = (work.left + work.right) / 2;
    if right { RECT { left: middle, ..work } } else { RECT { right: middle, ..work } }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_halves_fill_the_screen() {
        let work = RECT { left: -1921, top: 0, right: 0, bottom: 1040 };
        let (left, right) = (halved(work, false), halved(work, true));
        assert_eq!((left.left, left.right, right.right), (-1921, right.left, 0));
    }

    #[test]
    fn programs_have_short_names() {
        let open = |program: &str| Open { id: 1, title: "x".into(), program: program.into() };
        assert_eq!(open(r"C:\a\firefox.exe").app(), "firefox");
        assert_eq!(open(r"C:\Windows\System32\ApplicationFrameHost.exe").app(), "");
    }
}
