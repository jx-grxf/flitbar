//! Apps and git repositories, collected on a background thread.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP,
    ReleaseDC,
};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItemImageFactory, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF,
    SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::{HSTRING, Interface, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    App,
    Repository,
}

/// Something that can be opened. `target` is an app id of the AppsFolder or a path, and unique.
#[derive(Clone, Debug)]
pub struct Entry {
    pub kind: Kind,
    pub name: String,
    pub target: String,
}

impl Entry {
    /// What the shell knows it as.
    fn source(&self) -> String {
        match self.kind {
            Kind::App => format!(r"shell:AppsFolder\{}", self.target),
            Kind::Repository => self.target.clone(),
        }
    }
}

/// Premultiplied BGRA, top row first.
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub data: Vec<u8>,
}

pub enum Loaded {
    /// What is selected in Explorer, and which question it answers.
    Selection(u64, Vec<flitbar_core::tools::Item>),
    Entries(Vec<Entry>),
    Icon(String, Pixels),
    /// Results of the file search with this number.
    Files(usize, Vec<flitbar_index::Hit>),
    /// The open windows.
    Windows(Vec<crate::switcher::Open>),
    /// The state of the repository at a path.
    Project(String, flitbar_core::projects::Project),
    /// Who uses the selected files.
    Blockers(std::result::Result<Vec<crate::blockers::Blocker>, String>),
    /// What is inside the file of the preview with this number.
    Preview(u64, crate::preview::Content),
    /// Text that was just copied.
    Clip(String),
    /// There is a newer Flitbar.
    Update(flitbar_core::updates::Release),
    /// Something the user started did not work.
    Failed(String),
}

/// Collects everything and announces each part with `message` to the window.
pub fn load(window: isize, message: u32, icon_size: i32, known_icons: Vec<String>, sender: Sender<Loaded>) {
    std::thread::spawn(move || {
        // SAFETY: balanced by `CoUninitialize` below; every COM object is dropped before that.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return;
        }
        let send = |loaded| {
            let sent = sender.send(loaded).is_ok();
            // SAFETY: posting to a window that is gone fails without side effects.
            sent && unsafe { PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)) }.is_ok()
        };
        let mut entries = apps().unwrap_or_default();
        entries.extend(repositories());
        if send(Loaded::Entries(entries.clone())) {
            for entry in entries.into_iter().filter(|entry| !known_icons.contains(&entry.target)) {
                if let Ok(pixels) = icon(&entry.source(), icon_size)
                    && !send(Loaded::Icon(entry.target, pixels))
                {
                    break;
                }
            }
        }
        // SAFETY: matches the successful `CoInitializeEx` above.
        unsafe { CoUninitialize() };
    });
}

fn apps() -> Result<Vec<Entry>> {
    let mut apps = Vec::new();
    // SAFETY: COM is initialised on this thread, all out pointers live through their calls.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        loop {
            let (mut item, mut fetched) = ([None], 0);
            if items.Next(&mut item, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let [Some(item)] = item else { break };
            if let (Ok(name), Ok(target)) =
                (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING))
                && is_app(&target)
                // Finding Flitbar in Flitbar helps nobody.
                && !target.to_lowercase().ends_with(r"\flitbar.exe")
            {
                apps.push(Entry { kind: Kind::App, name, target });
            }
        }
    }
    Ok(apps)
}

/// The AppsFolder also lists links to websites, manuals and readme files from the Start menu.
fn is_app(target: &str) -> bool {
    let target = target.to_ascii_lowercase();
    !target.starts_with("http")
        && ![".url", ".chm", ".txt", ".html", ".htm", ".pdf", ".rtf"].iter().any(|ending| target.ends_with(ending))
}

fn display_name(item: &IShellItem, form: SIGDN) -> Result<String> {
    // SAFETY: the returned string is copied and then freed with the allocator the shell documents.
    unsafe {
        let text = item.GetDisplayName(form)?;
        let copy = text.to_string();
        CoTaskMemFree(Some(text.0.cast()));
        Ok(copy?)
    }
}

/// Repositories below the folders developers usually keep them in.
fn repositories() -> Vec<Entry> {
    let Some(home) = std::env::home_dir() else { return Vec::new() };
    let roots = [
        "Projects",
        "Developer",
        "dev",
        "code",
        "repos",
        "src",
        r"source\repos",
        "Desktop",
        r"Desktop\Projects",
        r"Documents\GitHub",
        "IdeaProjects",
    ];
    let mut paths: Vec<PathBuf> = Vec::new();
    for root in roots {
        find_repositories(&home.join(root), 3, &mut paths);
    }
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_string_lossy().into_owned();
            Some(Entry { kind: Kind::Repository, name, target: path.to_string_lossy().into_owned() })
        })
        .collect()
}

fn find_repositories(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let Ok(children) = folder.read_dir() else { return };
    for child in children.flatten() {
        let name = child.file_name();
        // `file_type` does not follow links, so a junction cannot lead in circles.
        if !child.file_type().is_ok_and(|kind| kind.is_dir()) || name == "node_modules" || name == "target" {
            continue;
        }
        let path = child.path();
        if path.join(".git").exists() {
            found.push(path);
        } else if depth > 1 && !name.to_string_lossy().starts_with('.') {
            find_repositories(&path, depth - 1, found);
        }
    }
}

/// Under which name the icon of a file is kept. Programs have their own, other files share one per type.
pub fn icon_key(path: &str, folder: bool) -> String {
    let name = path.rsplit('\\').next().unwrap_or(path);
    match name.rsplit_once('.') {
        _ if folder => "folder".to_owned(),
        Some((_, kind)) if ["exe", "lnk", "ico", "url"].contains(&kind.to_lowercase().as_str()) => path.to_owned(),
        Some((_, kind)) => format!("*.{}", kind.to_lowercase()),
        None => "*".to_owned(),
    }
}

/// Loads the icons of files, given as key and path.
pub fn load_icons(window: isize, message: u32, icon_size: i32, wanted: Vec<(String, String)>, sender: Sender<Loaded>) {
    std::thread::spawn(move || {
        // SAFETY: balanced by `CoUninitialize` below; every COM object is dropped before that.
        if unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_err() {
            return;
        }
        for (key, path) in wanted {
            if let Ok(pixels) = icon(&path, icon_size)
                && sender.send(Loaded::Icon(key, pixels)).is_ok()
            {
                // SAFETY: posting to a window that is gone fails without side effects.
                let _ = unsafe { PostMessageW(Some(HWND(window as _)), message, WPARAM(0), LPARAM(0)) };
            }
        }
        // SAFETY: matches the successful `CoInitializeEx` above.
        unsafe { CoUninitialize() };
    });
}

fn icon(path: &str, size: i32) -> Result<Pixels> {
    picture(path, size, SIIGBF_ICONONLY)
}

/// A small picture of what is in the file, if Windows knows how to make one.
pub fn thumbnail(path: &str, size: i32) -> Result<Pixels> {
    picture(path, size, SIIGBF_THUMBNAILONLY)
}

fn picture(path: &str, size: i32, what: SIIGBF) -> Result<Pixels> {
    // SAFETY: COM is initialised on this thread. The bitmap belongs to us and is deleted after copying.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let bitmap = item.cast::<IShellItemImageFactory>()?.GetImage(SIZE { cx: size, cy: size }, what)?;
        let pixels = copy_pixels(bitmap);
        let _ = DeleteObject(bitmap.into());
        pixels.ok_or_else(windows::core::Error::from_thread)
    }
}

/// Drawing expects colours multiplied by their alpha. A colour above its alpha gives away that they are not.
fn premultiply(data: &mut [u8]) {
    let pixels = data.as_chunks_mut::<4>().0;
    if pixels.iter().any(|[b, g, r, a]| b > a || g > a || r > a) {
        for [b, g, r, a] in pixels {
            for color in [b, g, r] {
                *color = (u16::from(*color) * u16::from(*a) / 255) as u8;
            }
        }
    }
}

fn copy_pixels(bitmap: HBITMAP) -> Option<Pixels> {
    let mut info = BITMAP::default();
    // SAFETY: `info` has the size passed along; `data` holds width * height * 4 bytes, which is what
    // a 32 bit image of that size needs. The device context is released again.
    unsafe {
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast())) == 0 {
            return None;
        }
        let (width, height) = (info.bmWidth.unsigned_abs(), info.bmHeight.unsigned_abs());
        let mut data = vec![0u8; width as usize * height as usize * 4];
        let mut header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, height, Some(data.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        if lines as u32 != height {
            return None;
        }
        // Some old icons come without an alpha channel and would be invisible.
        if data.as_chunks::<4>().0.iter().all(|pixel| pixel[3] == 0) {
            data.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel[3] = 255);
        }
        premultiply(&mut data);
        Some(Pixels { width, height, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_of_one_type_share_an_icon() {
        let keys = [(r"C:\a.PDF", false), (r"C:\x.y\b", false), (r"C:\c.d", true), (r"C:\t.exe", false)];
        let keys = keys.map(|(path, folder)| icon_key(path, folder));
        assert_eq!(keys, ["*.pdf", "*", "folder", r"C:\t.exe"]);
    }

    #[test]
    fn only_straight_alpha_is_multiplied() {
        let mut straight = [255, 0, 0, 128];
        premultiply(&mut straight);
        assert_eq!(straight, [128, 0, 0, 128]);
        premultiply(&mut straight);
        assert_eq!(straight, [128, 0, 0, 128]);
    }

    #[test]
    fn websites_and_manuals_are_no_apps() {
        assert!(is_app("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"));
        assert!(is_app(r"{6D809377-6AF0-444B-8957-A3773F02200E}\7-Zip\7zFM.exe"));
        assert!(!is_app("https://example.com/"));
        assert!(!is_app(r"C:\Tools\Manual.CHM"));
    }
}
