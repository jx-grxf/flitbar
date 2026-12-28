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
pub struct Clipboard;

impl Clipboard {
    pub fn open(window: Option<HWND>) -> Result<Self> {
        // SAFETY: `window` is ours or none, closing happens on drop.
        unsafe { OpenClipboard(window) }.map(|()| Self)
    }

    /// The bytes of a format, if there are not more than `most`.
    pub fn read(&self, format: u32, most: usize) -> Option<Vec<u8>> {
        // SAFETY: the block stays valid while the clipboard is open, and its size bounds the slice.
        unsafe {
            let block = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(block);
            let source = GlobalLock(block).cast::<u8>();
            if source.is_null() {
                return None;
            }
            let bytes = (size <= most).then(|| std::slice::from_raw_parts(source, size).to_vec());
            let _ = GlobalUnlock(block);
            bytes
        }
    }

    pub fn text(&self, most: usize) -> Option<String> {
        let bytes = self.read(CF_UNICODETEXT.0.into(), most)?;
        let units = bytes.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit));
        Some(String::from_utf16_lossy(&units.take_while(|&unit| unit != 0).collect::<Vec<_>>()))
    }

    /// Only after `EmptyClipboard`.
    fn write(&self, format: u32, bytes: &[u8]) -> Result<()> {
        // SAFETY: the block is large enough for `bytes`. After `SetClipboardData` succeeds it belongs to
        // Windows, otherwise it is freed here.
        unsafe {
            let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
            let target = GlobalLock(block).cast::<u8>();
            if !target.is_null() {
                target.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
                let _ = GlobalUnlock(block);
                if SetClipboardData(format, Some(HANDLE(block.0))).is_ok() {
                    return Ok(());
                }
            }
            let error = windows::core::Error::from_thread();
            let _ = GlobalFree(Some(block));
            Err(error)
        }
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful `OpenClipboard`.
        let _ = unsafe { CloseClipboard() };
    }
}

pub fn copy(window: HWND, text: &str) -> Result<()> {
    fill_clipboard(window, &[(CF_UNICODETEXT.0.into(), text_bytes(text))])
}

/// Text as the clipboard wants it.
pub fn text_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}

/// Puts the same thing on the clipboard in several formats, the best first.
pub fn fill_clipboard(window: HWND, formats: &[(u32, Vec<u8>)]) -> Result<()> {
    let clipboard = Clipboard::open(Some(window))?;
    // SAFETY: the clipboard is open and belongs to our window.
    unsafe { EmptyClipboard()? };
    formats.iter().try_for_each(|(format, bytes)| clipboard.write(*format, bytes))
}

/// The number of a format with a name.
pub fn format(name: PCWSTR) -> u32 {
    // SAFETY: a constant string.
    unsafe { RegisterClipboardFormatW(name) }
}

pub fn paste(window: HWND) -> Option<String> {
    Clipboard::open(Some(window)).ok()?.text(usize::MAX)
}

#[cfg(test)]
mod tests {
    #[test]
    fn web_searches_are_escaped() {
        assert_eq!(super::web_search("c++ & ü"), "https://www.google.com/search?q=c%2B%2B%20%26%20%C3%BC");
    }
}
