//! What is selected in the Explorer window or on the desktop someone comes from.

use flitbar_core::tools::Item;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IDispatch,
    IServiceProvider,
};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    CSIDL_DESKTOP, IFolderView, IShellBrowser, IShellItemArray, IShellWindows, SID_STopLevelBrowser, SIGDN_FILESYSPATH,
    SVGIO_FLAG_VIEWORDER, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GW_HWNDNEXT, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetTopWindow, GetWindow,
    GetWindowLongPtrW, IsIconic, IsWindowVisible, WS_EX_TOPMOST,
};
use windows::core::{Interface, Result, w};

/// More than this is slow to read, and nobody means it.
const MOST: u32 = 1000;

/// A window that may have a selection.
#[derive(Clone, Copy)]
pub struct Source {
    window: isize,
    desktop: bool,
}

/// Call this before Flitbar takes the focus. Fast, asks no other program.
pub fn source() -> Option<Source> {
    // SAFETY: only asks for windows. One that is gone gives an empty class.
    let front = unsafe { GetForegroundWindow() };
    let class = class(front);
    match class.as_str() {
        "CabinetWClass" => Some(Source { window: front.0 as isize, desktop: false }),
        "Progman" | "WorkerW" => Some(Source { window: front.0 as isize, desktop: true }),
        // After a click in the taskbar the window before counts.
        "" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" => below_taskbar(),
        _ => None,
    }
}

fn below_taskbar() -> Option<Source> {
    // SAFETY: only asks for windows. If one closes in between, the walk ends.
    unsafe {
        let mut window = GetTopWindow(None).ok()?;
        loop {
            let topmost = GetWindowLongPtrW(window, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
            if IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() && !topmost {
                let normal = !class(window).is_empty() && !is_cloaked(window);
                if normal {
                    let explorer = class(window) == "CabinetWClass";
                    return explorer.then_some(Source { window: window.0 as isize, desktop: false });
                }
            }
            window = GetWindow(window, GW_HWNDNEXT).ok()?;
        }
    }
}

fn is_cloaked(window: HWND) -> bool {
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    let mut cloaked = 0u32;
    // SAFETY: the attribute is a 4 byte value.
    let known = unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4) };
    known.is_ok() && cloaked != 0
}

fn class(window: HWND) -> String {
    let mut name = [0u16; 64];
    // SAFETY: the buffer is valid for the call.
    let length = unsafe { GetClassNameW(window, &mut name) };
    String::from_utf16_lossy(&name[..length as usize])
}

/// Asks Explorer, which can take a while. Never call this on the UI thread.
pub fn read(source: Source) -> Vec<Item> {
    // SAFETY: COM is balanced on this thread, and all COM objects are dropped inside `ask`.
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return Vec::new();
        }
        // An empty selection comes as an error as well.
        let items = ask(source).unwrap_or_default();
        CoUninitialize();
        items
    }
}

/// # Safety
/// COM has to be initialised on this thread.
unsafe fn ask(source: Source) -> Result<Vec<Item>> {
    // SAFETY: the caller initialised COM, all out pointers are valid for their calls.
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        let browser = if source.desktop {
            let (place, empty, mut found) = (VARIANT::from(CSIDL_DESKTOP as i32), VARIANT::default(), 0);
            let desktop = windows.FindWindowSW(&place, &empty, SWC_DESKTOP, &mut found, SWFO_NEEDDISPATCH)?;
            browser(&desktop)?
        } else {
            // Every tab counts as a window of its own. The one in front is the first child.
            let tab = FindWindowExW(Some(HWND(source.window as _)), None, w!("ShellTabWindowClass"), None)?;
            let all = (0..windows.Count()?).filter_map(|index| windows.Item(&VARIANT::from(index)).ok());
            let mut browsers = all.filter_map(|window| browser(&window).ok());
            let Some(found) = browsers.find(|browser| browser.GetWindow().is_ok_and(|window| window == tab)) else {
                return Ok(Vec::new());
            };
            found
        };
        let view: IFolderView = browser.QueryActiveShellView()?.cast()?;
        let selected: IShellItemArray = view.Items(SVGIO_SELECTION | SVGIO_FLAG_VIEWORDER)?;
        let count = selected.GetCount()?;
        if count > MOST {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for index in 0..count {
            let item = selected.GetItemAt(index)?;
            // Things without a path, like a phone, are left out.
            let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) else { continue };
            let path = name.to_string();
            CoTaskMemFree(Some(name.0.cast()));
            // Explorer also calls a ZIP file a folder.
            let kind = item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM).unwrap_or_default();
            items.push(Item { path: path?, folder: kind & (SFGAO_FOLDER | SFGAO_STREAM) == SFGAO_FOLDER });
        }
        Ok(items)
    }
}

/// # Safety
/// COM has to be initialised on this thread.
unsafe fn browser(window: &IDispatch) -> Result<IShellBrowser> {
    // SAFETY: plain COM calls on a live object.
    unsafe { window.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser) }
}
