//! Starting with Windows, through the same entry the installer writes.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows::core::{PCWSTR, w};

const KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where the task manager keeps what the user switched off there.
const APPROVED: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("Flitbar");

pub fn is_on() -> bool {
    let (mut approved, mut size) = ([0u8; 12], 12);
    // SAFETY: `size` is the length of the buffer. Asking without a buffer only tells whether the value exists.
    unsafe {
        let exists = RegGetValueW(HKEY_CURRENT_USER, KEY, NAME, RRF_RT_REG_SZ, None, None, None).is_ok();
        let buffer = Some(approved.as_mut_ptr().cast());
        let known = RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, buffer, Some(&mut size));
        // An odd first byte means switched off.
        exists && !(known.is_ok() && approved[0] & 1 == 1)
    }
}

pub fn set(on: bool) -> Result<(), String> {
    let result = if on {
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let command: Vec<u16> = format!("\"{}\"", program.display()).encode_utf16().chain([0]).collect();
        let size = size_of_val(command.as_slice()) as u32;
        // SAFETY: `size` is the length of `command` in bytes, including the final zero.
        unsafe {
            // Switching it on here also overrules the task manager.
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
            RegSetKeyValueW(HKEY_CURRENT_USER, KEY, NAME, REG_SZ.0, Some(command.as_ptr().cast()), size)
        }
    } else {
        // SAFETY: only constant strings are passed.
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, KEY, NAME) }
    };
    if !on && result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok().map_err(|error| error.message()) }
}
