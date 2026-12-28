//! The icon next to the clock.

use flitbar_core::language::tr;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Choice {
    Open = 1,
    Settings,
    Quit,
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: 1, ..Default::default() }
}

/// Clicks arrive as `message`.
pub fn show(window: HWND, message: u32, tip: &str) {
    let mut data = data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = message;
    let length = data.szTip.len() - 1;
    for (target, unit) in data.szTip.iter_mut().zip(tip.encode_utf16().take(length)) {
        *target = unit;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `data` lives through the calls. 1 is the number `build.rs` gives the icon. The shell copies the
    // icon, so ours is freed again.
    unsafe {
        if let Ok(instance) = GetModuleHandleW(None)
            && let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON))
            && let Ok(icon) =
                LoadImageW(Some(instance.into()), PCWSTR(1 as _), IMAGE_ICON, width, height, LR_DEFAULTCOLOR)
        {
            data.hIcon = HICON(icon.0);
        }
        // Removing first makes this work both for a new icon and for a changed one.
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        let _ = DestroyIcon(data.hIcon);
    }
}

pub fn hide(window: HWND) {
    // SAFETY: the structure lives through the call.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(window)) };
}

/// Shows the menu and waits for a choice. Runs a message loop of its own.
pub fn menu(window: HWND, hotkey: &str) -> Option<Choice> {
    let open = HSTRING::from(format!("{}\t{hotkey}", tr("Open Flitbar")));
    let mut mouse = POINT::default();
    // SAFETY: all strings live through the calls and the menu is destroyed at the end.
    let chosen = unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, Choice::Open as usize, &open);
        let _ = AppendMenuW(menu, MF_STRING, Choice::Settings as usize, &HSTRING::from(tr("Settings")));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, Choice::Quit as usize, &HSTRING::from(tr("Quit")));
        let _ = SetMenuDefaultItem(menu, Choice::Open as u32, 0);
        let _ = GetCursorPos(&mut mouse);
        // Without the focus the menu would stay open when someone clicks elsewhere.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_BOTTOMALIGN;
        let chosen = TrackPopupMenuEx(menu, flags.0, mouse.x, mouse.y, window, None).0;
        let _ = DestroyMenu(menu);
        chosen as usize
    };
    [Choice::Open, Choice::Settings, Choice::Quit].into_iter().find(|&choice| choice as usize == chosen)
}
