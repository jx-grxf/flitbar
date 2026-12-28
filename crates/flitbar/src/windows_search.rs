//! Taking the place of the Windows search, and giving it back.
//!
//! Only values of the current user are changed. What was there before is written down first, in the registry and
//! not in a file, so it survives when someone deletes the settings of Flitbar.

use std::time::{Duration, Instant};

use flitbar_core::language::fill;
use flitbar_core::settings::Hotkey;
use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, FILETIME, HWND, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_EXPAND_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ,
    RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmRestart, RmShutdown, RmStartSession,
};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
use windows::core::{PCWSTR, PWSTR, w};

/// Where the old values are kept.
const SAVED_BUTTON: PCWSTR = w!(r"Software\Flitbar\WindowsSearch\Button");
const SAVED_KEYS: PCWSTR = w!(r"Software\Flitbar\WindowsSearch\Keys");
/// Written last. Without it nothing was changed.
const COMPLETE: PCWSTR = w!("Complete");
/// How the taskbar shows the search: 0 is not at all. Explorer notices a change at once.
const SEARCH: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Search");
const BUTTON: PCWSTR = w!("SearchboxTaskbarMode");
/// Letters Explorer leaves alone together with the Windows key. It reads them only when it starts.
const EXPLORER: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced");
const LETTERS: PCWSTR = w!("DisabledHotkeys");

const LETTER: char = 'S';
const HOTKEY: i32 = 2;
const TRY_HOTKEY: i32 = 3;
/// Win+Shift+S. Explorer gives up the letter as a whole, so the screenshots are up to Flitbar as well.
pub const SNIP: i32 = 4;

type Outcome = Result<(), String>;

pub fn hides_button() -> bool {
    number(SAVED_BUTTON, COMPLETE) == Some(1)
}

pub fn has_keys() -> bool {
    number(SAVED_KEYS, COMPLETE) == Some(1)
}

pub fn hide_button(on: bool) -> Outcome {
    if !on {
        return restore_button();
    }
    if !hides_button() {
        // Left over from an attempt that did not finish.
        forget(SAVED_BUTTON)?;
        if let Some(button) = number(SEARCH, BUTTON) {
            set_number(SAVED_BUTTON, BUTTON, button)?;
        }
        set_number(SAVED_BUTTON, COMPLETE, 1)?;
    }
    set_number(SEARCH, BUTTON, 0)
}

pub fn take_keys(on: bool) -> Outcome {
    if !on {
        return restore_keys();
    }
    if !has_keys() {
        forget(SAVED_KEYS)?;
        if let Some((letters, kind)) = text(EXPLORER, LETTERS) {
            set_text(SAVED_KEYS, LETTERS, &letters, kind)?;
        }
        set_number(SAVED_KEYS, COMPLETE, 1)?;
    }
    let (letters, kind) = text(EXPLORER, LETTERS).unwrap_or((String::new(), REG_EXPAND_SZ));
    if has_letter(&letters) { Ok(()) } else { set_text(EXPLORER, LETTERS, &format!("{letters}{LETTER}"), kind) }
}

/// Puts back what was there. What someone changed in the meantime stays.
pub fn restore() -> Outcome {
    // One failing must not keep the other from being tried.
    restore_button().and(restore_keys())
}

fn restore_button() -> Outcome {
    if !hides_button() {
        return Ok(());
    }
    if number(SEARCH, BUTTON) == Some(0) {
        match number(SAVED_BUTTON, BUTTON) {
            Some(button) => set_number(SEARCH, BUTTON, button)?,
            None => delete(SEARCH, BUTTON)?,
        }
    }
    // Only now, so a failure above can be tried again.
    forget(SAVED_BUTTON)
}

fn restore_keys() -> Outcome {
    if !has_keys() {
        return Ok(());
    }
    let saved = text(SAVED_KEYS, LETTERS).map(|(letters, _)| letters);
    if let Some((now, kind)) = text(EXPLORER, LETTERS) {
        match letters_back(&now, saved.as_deref()) {
            Some(letters) if letters != now => set_text(EXPLORER, LETTERS, &letters, kind)?,
            Some(_) => {}
            None => delete(EXPLORER, LETTERS)?,
        }
    }
    forget(SAVED_KEYS)
}

fn has_letter(letters: &str) -> bool {
    letters.chars().any(|letter| letter.eq_ignore_ascii_case(&LETTER))
}

/// `None` when the value was not there before and is not needed any more.
fn letters_back(now: &str, saved: Option<&str>) -> Option<String> {
    if saved.is_some_and(has_letter) {
        return Some(now.to_owned());
    }
    let letters: String = now.chars().filter(|letter| !letter.eq_ignore_ascii_case(&LETTER)).collect();
    if letters.is_empty() && saved.is_none() { None } else { Some(letters) }
}

/// Takes Win+S and Win+Shift+S if Flitbar has to answer them, and lets go of them if not.
pub fn claim_keys(window: HWND, hotkey: Hotkey) {
    release_keys(window);
    if !has_keys() {
        return;
    }
    // Both fail until Explorer has started again, `needs_restart` tells.
    // SAFETY: our own window and ids.
    unsafe {
        if !is_search(hotkey) {
            let _ = RegisterHotKey(Some(window), HOTKEY, MOD_WIN | MOD_NOREPEAT, LETTER as u32);
        }
        let _ = RegisterHotKey(Some(window), SNIP, MOD_WIN | MOD_SHIFT | MOD_NOREPEAT, LETTER as u32);
    }
}

pub fn release_keys(window: HWND) {
    for id in [HOTKEY, SNIP] {
        // SAFETY: our own window and ids. Without a registered hotkey this just fails.
        let _ = unsafe { UnregisterHotKey(Some(window), id) };
    }
}

fn is_search(hotkey: Hotkey) -> bool {
    hotkey.win && !hotkey.ctrl && !hotkey.alt && !hotkey.shift && u32::from(hotkey.key) == LETTER as u32
}

/// Whether Explorer still has Win+S although it should not, or does not have it although it should.
///
/// `window` is the one given to `claim_keys`.
pub fn needs_restart(window: HWND, hotkey: Hotkey) -> bool {
    if is_search(hotkey) {
        return false;
    }
    release_keys(window);
    // SAFETY: our own window and id, given back at once.
    let free = unsafe {
        let free = RegisterHotKey(Some(window), TRY_HOTKEY, MOD_WIN | MOD_NOREPEAT, LETTER as u32).is_ok();
        let _ = UnregisterHotKey(Some(window), TRY_HOTKEY);
        free
    };
    claim_keys(window, hotkey);
    free != has_keys()
}

/// Ends Explorer the way installers do and starts it again. Takes a few seconds.
pub fn restart_explorer() -> Outcome {
    let result = restart();
    // Whatever went wrong, nobody may be left without a taskbar.
    let begin = Instant::now();
    while !has_taskbar() {
        if begin.elapsed() > Duration::from_secs(6) {
            let folder = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            std::process::Command::new(format!(r"{folder}\explorer.exe"))
                .spawn()
                .map_err(|error| fill("Explorer does not start: {}", &[&error]))?;
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    result.map_err(|error| fill("The taskbar could not restart: {}. Signing out and in does the same", &[&error]))
}

fn has_taskbar() -> bool {
    // SAFETY: constant strings.
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.is_ok()
}

fn restart() -> Outcome {
    let (mut id, mut start) = (0, FILETIME::default());
    let (mut session, mut key) = (0, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    // SAFETY: all out pointers are valid for their calls, the key has the documented length, the process handle is
    // closed once and the session ended once.
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), None).map_err(|error| error.message())?;
        GetWindowThreadProcessId(taskbar, Some(&mut id));
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).map_err(|error| error.message())?;
        let (mut exit, mut kernel, mut user) = Default::default();
        let times = GetProcessTimes(process, &mut start, &mut exit, &mut kernel, &mut user);
        let _ = CloseHandle(process);
        times.map_err(|error| error.message())?;

        check(RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())))?;
        let explorer = [RM_UNIQUE_PROCESS { dwProcessId: id, ProcessStartTime: start }];
        let ended = check(RmRegisterResources(session, None, Some(&explorer), None))
            .and_then(|()| check(RmShutdown(session, 0, None)));
        // Also after a failure, in case Explorer went away late.
        let started = check(RmRestart(session, None, None));
        let _ = RmEndSession(session);
        ended.and(started)
    }
}

fn check(result: WIN32_ERROR) -> Outcome {
    result.ok().map_err(|error| error.message())
}

fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, 4);
    let buffer = Some((&raw mut value).cast());
    // SAFETY: `size` is the length of the buffer.
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, buffer, Some(&mut size)) };
    result.is_ok().then_some(value)
}

pub fn text(key: PCWSTR, name: PCWSTR) -> Option<(String, REG_VALUE_TYPE)> {
    let (mut value, mut kind) = ([0u16; 256], REG_VALUE_TYPE::default());
    let mut size = size_of_val(&value) as u32;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let buffer = Some(value.as_mut_ptr().cast());
    // SAFETY: `size` is the length of the buffer in bytes.
    let result = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, flags, Some(&mut kind), buffer, Some(&mut size)) };
    let length = value.iter().position(|&unit| unit == 0)?;
    result.is_ok().then(|| (String::from_utf16_lossy(&value[..length]), kind))
}

fn set_number(key: PCWSTR, name: PCWSTR, value: u32) -> Outcome {
    // SAFETY: the value is 4 bytes long.
    check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some((&raw const value).cast()), 4) })
}

pub fn set_text(key: PCWSTR, name: PCWSTR, value: &str, kind: REG_VALUE_TYPE) -> Outcome {
    let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let size = size_of_val(value.as_slice()) as u32;
    // SAFETY: `size` is the length of `value` in bytes, including the final zero.
    check(unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, name, kind.0, Some(value.as_ptr().cast()), size) })
}

fn delete(key: PCWSTR, name: PCWSTR) -> Outcome {
    // SAFETY: constant strings.
    gone(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name) })
}

pub fn forget(saved: PCWSTR) -> Outcome {
    // SAFETY: only constant strings are passed.
    gone(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, saved) })
}

fn gone(result: WIN32_ERROR) -> Outcome {
    if [ERROR_SUCCESS, ERROR_FILE_NOT_FOUND].contains(&result) { Ok(()) } else { check(result) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_letters_come_back_as_they_were() {
        for saved in [None, Some(""), Some("X"), Some("XS"), Some("s")] {
            let before = saved.unwrap_or_default();
            let ours = if has_letter(before) { before.to_owned() } else { format!("{before}{LETTER}") };
            assert_eq!(letters_back(&ours, saved).as_deref(), saved);
        }
    }

    #[test]
    fn letters_added_in_the_meantime_stay() {
        assert_eq!(letters_back("SF", None).as_deref(), Some("F"));
        assert_eq!(letters_back("XSF", Some("X")).as_deref(), Some("XF"));
    }

    #[test]
    fn only_the_plain_keys_are_the_ones_of_the_search() {
        assert!(is_search("Win+S".parse().unwrap()));
        for other in ["Win+Shift+S", "Alt+Space", "Win+Q"] {
            assert!(!is_search(other.parse().unwrap()), "{other}");
        }
    }
}
