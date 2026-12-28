//! Starting things and the clipboard.

use std::path::{Path, PathBuf};
use std::process::Command;

use flitbar_core::convert::encode_url;
use flitbar_core::language::tr;
use windows::Win32::Foundation::{ERROR_CANCELLED, GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, Result, w};

/// Lets the shell open a file, an app or an address. Blocks, so call it off the UI thread.
pub fn shell(target: &str, elevated: bool) -> std::result::Result<(), String> {
    let target = HSTRING::from(target);
    let verb = if elevated { w!("runas") } else { PCWSTR::null() };
    // SAFETY: the strings live through the call and COM is balanced on this thread.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let code = ShellExecuteW(None, verb, &target, None, None, SW_SHOWNORMAL).0 as usize;
        let error = windows::core::Error::from_thread();
        if com {
            CoUninitialize();
        }
        // Up to 32 means failure. Cancelled is the user saying no to the administrator prompt.
        if code > 32 || error.code() == ERROR_CANCELLED.to_hresult() { Ok(()) } else { Err(error.message()) }
    }
}

/// Opens the folder something is in and selects it there.
pub fn reveal(path: &str) -> std::result::Result<(), String> {
    use std::os::windows::process::CommandExt;
    // Explorer reads its command line in its own way: only the path may be in quotes, not the whole argument.
    // Windows allows no quotes in file names.
    Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{path}\""))
        .spawn()
        .map(drop)
        .map_err(|error| error.to_string())
}

pub fn repository(path: &str, editor: Option<&str>) -> std::result::Result<(), String> {
    match editor.map(PathBuf::from).or_else(find_editor) {
        Some(editor) => Command::new(editor).arg(path).spawn().map(drop).map_err(|error| error.to_string()),
        None => shell(path, false),
    }
}

/// Windows Terminal, or PowerShell where it is not installed.
pub fn terminal(path: &str) -> std::result::Result<(), String> {
    Command::new("wt.exe")
        .args(["-d", path])
        .spawn()
        .or_else(|_| Command::new("powershell.exe").current_dir(path).spawn())
        .map(drop)
        .map_err(|error| error.to_string())
}

/// Starts a project in a terminal that stays open. `command` is one of the fixed ones from `run_command`.
pub fn run_project(path: &str, command: &str) -> std::result::Result<(), String> {
    Command::new("wt.exe")
        .args(["-d", path, "cmd.exe", "/k", command])
        .spawn()
        .or_else(|_| Command::new("cmd.exe").args(["/k", command]).current_dir(path).spawn())
        .map(drop)
        .map_err(|error| error.to_string())
}

/// What Enter does with a repository, in words.
pub fn repository_hint(editor: Option<&str>) -> &'static str {
    match editor {
        Some(_) => tr("Open in editor"),
        None if find_editor().is_some() => tr("Open in VS Code"),
        None => tr("Open folder"),
    }
}

fn find_editor() -> Option<PathBuf> {
    let programs = Path::new(&std::env::var_os("LOCALAPPDATA")?).join("Programs");
    let shared = PathBuf::from(std::env::var_os("ProgramFiles")?);
    [
        programs.join(r"Microsoft VS Code\Code.exe"),
        shared.join(r"Microsoft VS Code\Code.exe"),
        programs.join(r"Microsoft VS Code Insiders\Code - Insiders.exe"),
        shared.join(r"Microsoft VS Code Insiders\Code - Insiders.exe"),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

pub fn web_search(text: &str) -> String {
    format!("https://www.google.com/search?q={}", encode_url(text))
}

/// For bug reports, for example `11 25H2, build 26200`.
pub fn windows_version() -> String {
    let read = |name: PCWSTR| {
        let mut text = [0u16; 64];
        let mut size = size_of_val(&text) as u32;
        let key = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
        let buffer = Some(text.as_mut_ptr().cast());
        // SAFETY: `size` is the size of the buffer in bytes, and the text always ends with a zero.
        let result =
            unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, None, buffer, Some(&mut size)) };
        let end = text.iter().position(|&unit| unit == 0).unwrap_or(0);
        if result.is_ok() { String::from_utf16_lossy(&text[..end]) } else { "?".to_owned() }
    };
    format!("11 {}, build {}", read(w!("DisplayVersion")), read(w!("CurrentBuildNumber")))
}

/// Closes the clipboard again on every way out.
struct Clipboard;

impl Clipboard {
    fn open(window: Option<HWND>) -> Result<Self> {
        // SAFETY: `window` is ours or none, closing happens on drop.
        unsafe { OpenClipboard(window) }.map(|()| Self)
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful `OpenClipboard`.
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn copy(window: HWND, text: &str) -> Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let _clipboard = Clipboard::open(Some(window))?;
    // SAFETY: the block is large enough for `text`. After `SetClipboardData` succeeds it belongs to Windows,
    // otherwise it is freed here.
    unsafe {
        EmptyClipboard()?;
        let block = GlobalAlloc(GMEM_MOVEABLE, size_of_val(text.as_slice()))?;
        let target = GlobalLock(block).cast::<u16>();
        if !target.is_null() {
            target.copy_from_nonoverlapping(text.as_ptr(), text.len());
            let _ = GlobalUnlock(block);
            if SetClipboardData(CF_UNICODETEXT.0.into(), Some(HANDLE(block.0))).is_ok() {
                return Ok(());
            }
        }
        let error = windows::core::Error::from_thread();
        let _ = GlobalFree(Some(block));
        Err(error)
    }
}

/// A number some programs put next to what they copy.
pub fn clipboard_number(format: PCWSTR) -> Option<u32> {
    let _clipboard = Clipboard::open(None).ok()?;
    // SAFETY: the block stays valid while the clipboard is open, and is only read if it is large enough.
    unsafe {
        let block = HGLOBAL(GetClipboardData(RegisterClipboardFormatW(format)).ok()?.0);
        let source = GlobalLock(block).cast::<u32>();
        if source.is_null() {
            return None;
        }
        let number = (GlobalSize(block) >= 4).then(|| source.read_unaligned());
        let _ = GlobalUnlock(block);
        number
    }
}

/// The text of the clipboard. Reading needs no window.
pub fn paste(window: Option<HWND>) -> Option<String> {
    let _clipboard = Clipboard::open(window).ok()?;
    // SAFETY: the block stays valid while the clipboard is open, and its size bounds the slice.
    unsafe {
        let block = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0.into()).ok()?.0);
        let source = GlobalLock(block).cast::<u16>();
        if source.is_null() {
            return None;
        }
        let text = std::slice::from_raw_parts(source, GlobalSize(block) / 2);
        let end = text.iter().position(|&unit| unit == 0).unwrap_or(text.len());
        let text = String::from_utf16_lossy(&text[..end]);
        let _ = GlobalUnlock(block);
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_searches_are_escaped() {
        assert_eq!(super::web_search("c++ & ü"), "https://www.google.com/search?q=c%2B%2B%20%26%20%C3%BC");
    }
}
