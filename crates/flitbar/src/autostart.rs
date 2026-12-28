//! Starting with Windows, through the same entry the installer writes.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegSetKeyValueW};
use windows::core::{PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const NAME: PCWSTR = w!("Flitbar");

pub fn set(on: bool) -> Result<(), String> {
    let result = if on {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let command: Vec<u16> = format!("\"{}\"", program.display()).encode_utf16().chain([0]).collect();
        let size = size_of_val(command.as_slice()) as u32;
        // SAFETY: `size` is the length of `command` in bytes, including the final zero.
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), size) }
    } else {
        // SAFETY: only constant strings are passed.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) }
    };
    if !on && result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok().map_err(|error| error.message()) }
}
