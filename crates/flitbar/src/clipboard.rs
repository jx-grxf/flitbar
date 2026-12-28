//! Remembers copied text while Flitbar runs. Nothing is written to the disk.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, IsClipboardFormatAvailable, RegisterClipboardFormatW, RemoveClipboardFormatListener,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL,
    VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::w;

use crate::open;

const MOST: usize = 100;
/// Longer text is hardly meant to be pasted again, and would add up.
const LONGEST: usize = 100_000;

/// The newest first.
#[derive(Default)]
pub struct Clips(Vec<String>);

impl Clips {
    pub fn add(&mut self, text: String) {
        self.0.retain(|known| *known != text);
        self.0.insert(0, text);
        self.0.truncate(MOST);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// Those that contain every word.
    pub fn find(&self, words: &str) -> impl Iterator<Item = &String> {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        self.0.iter().filter(move |text| {
            let text = text.to_lowercase();
            words.iter().all(|word| text.contains(word.as_str()))
        })
    }
}

/// Windows then sends `WM_CLIPBOARDUPDATE` after every copy.
pub fn listen(window: HWND, on: bool) {
    // SAFETY: our own window. Removing a listener that is not there fails harmlessly.
    unsafe {
        let _ = RemoveClipboardFormatListener(window);
        if on {
            let _ = AddClipboardFormatListener(window);
        }
    }
}

/// The text that was just copied. The program it comes from may answer slowly, so call this off the UI thread.
pub fn read() -> Option<String> {
    // Another program may have the clipboard open for a moment.
    for _ in 0..5 {
        if is_secret() {
            return None;
        }
        if let Some(text) = open::paste(None) {
            return Some(text).filter(|text| !text.trim().is_empty() && text.len() <= LONGEST);
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    None
}

/// Password managers mark what nobody should remember.
fn is_secret() -> bool {
    // SAFETY: constant strings, and the clipboard need not be open for this question.
    let has = |name| unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(name)) }.is_ok();
    has(w!("ExcludeClipboardContentFromMonitorProcessing"))
        || has(w!("Clipboard Viewer Ignore"))
        || open::clipboard_number(w!("CanIncludeInClipboardHistory")) == Some(0)
}

/// Presses Ctrl+V as soon as `window` is in front again.
pub fn paste_into(window: isize) {
    let start = Instant::now();
    // SAFETY: only asks for the window in front.
    while unsafe { GetForegroundWindow() }.0 as isize != window {
        if start.elapsed() > Duration::from_millis(800) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(30));
    let key = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, dwFlags: flags, ..Default::default() } },
    };
    let down = KEYBD_EVENT_FLAGS(0);
    let keys = [key(VK_CONTROL, down), key(VK_V, down), key(VK_V, KEYEVENTF_KEYUP), key(VK_CONTROL, KEYEVENTF_KEYUP)];
    // SAFETY: the size is that of the array elements.
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_text_comes_first_and_only_once() {
        let mut clips = Clips::default();
        for text in ["eins", "Zwei Wörter", "eins"] {
            clips.add(text.into());
        }
        assert_eq!(clips.find("").collect::<Vec<_>>(), ["eins", "Zwei Wörter"]);
        assert_eq!(clips.find("WÖRTER zwei").collect::<Vec<_>>(), ["Zwei Wörter"]);
        (0..200).for_each(|number| clips.add(number.to_string()));
        assert_eq!(clips.find("").count(), MOST);
    }
}
