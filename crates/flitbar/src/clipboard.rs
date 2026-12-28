//! Remembers what was copied while Flitbar runs: text, links, files and pictures. Nothing is written to the disk.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use flitbar_core::language::{fill, tr};
use flitbar_core::tools::split;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::HBITMAP;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardData, IsClipboardFormatAvailable, RemoveClipboardFormatListener,
};
use windows::Win32::System::Ole::{CF_BITMAP, CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL,
    VK_V,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{PCWSTR, Result, w};

use crate::catalog::{self, Pixels, copy_pixels, square};
use crate::images::{pack, unpack};
use crate::open::{self, Clipboard, fill_clipboard, format, text_bytes};

const MOST: usize = 200;
/// Of all together. The oldest go first.
const MOST_BYTES: usize = 48 << 20;
const LONGEST_TEXT: usize = 2 << 20;
const LARGEST_PICTURE: u64 = 40_000_000;
/// How text looked, so it can be pasted into a document as it was.
const STYLES: [PCWSTR; 2] = [w!("HTML Format"), w!("Rich Text Format")];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Text(String),
    Files(Vec<String>),
    Picture { png: Vec<u8>, width: u32, height: u32 },
}

/// Something that was copied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    pub id: u64,
    pub content: Content,
    /// Other formats of a text.
    styles: Vec<(u32, Vec<u8>)>,
}

/// What a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Link,
    Path,
}

impl Clip {
    pub fn new(content: Content) -> Self {
        static LAST: AtomicU64 = AtomicU64::new(0);
        Self { id: LAST.fetch_add(1, Ordering::Relaxed) + 1, content, styles: Vec::new() }
    }

    fn size(&self) -> usize {
        let content = match &self.content {
            Content::Text(text) => text.len(),
            Content::Files(paths) => paths.iter().map(String::len).sum(),
            Content::Picture { png, .. } => png.len(),
        };
        content + self.styles.iter().map(|(_, bytes)| bytes.len()).sum::<usize>()
    }

    pub fn only_file(&self) -> Option<&str> {
        match &self.content {
            Content::Files(paths) if paths.len() == 1 => paths.first().map(String::as_str),
            _ => None,
        }
    }

    /// One line that says what it is.
    pub fn title(&self) -> String {
        match &self.content {
            Content::Text(text) => {
                // Only the start is shown, so the rest of a long text is not looked at.
                let start: String = text.trim_start().chars().take(400).collect();
                start.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect()
            }
            Content::Files(paths) => {
                let names = paths.iter().take(4).map(|path| split(path).1);
                names.collect::<Vec<_>>().join(", ")
            }
            Content::Picture { width, height, .. } => fill("Picture, {} × {}", &[width, height]),
        }
    }

    pub fn detail(&self) -> String {
        match &self.content {
            Content::Text(text) => match kind(text) {
                Kind::Link => tr("Link").into(),
                Kind::Path => tr("Path").into(),
                Kind::Text => match text.trim().lines().count() {
                    0 | 1 => tr("Text").into(),
                    lines => fill("{} lines", &[&lines]),
                },
            },
            Content::Files(paths) if paths.len() == 1 => split(&paths[0]).0.into(),
            Content::Files(paths) => fill("{} items", &[&paths.len()]),
            Content::Picture { .. } => String::new(),
        }
    }

    /// Whether every word is in it or says what it is.
    fn fits(&self, words: &[String]) -> bool {
        if words.is_empty() {
            return true;
        }
        let text = match &self.content {
            Content::Text(text) => {
                let names = match kind(text) {
                    Kind::Text => "text",
                    Kind::Link => "link url adresse",
                    Kind::Path => "path pfad",
                };
                format!("{names} {}", text.to_lowercase())
            }
            Content::Files(paths) => format!("file files datei dateien {}", paths.join(" ").to_lowercase()),
            Content::Picture { .. } => "picture image screenshot bild foto".into(),
        };
        words.iter().all(|word| text.contains(word.as_str()))
    }

    /// Everything a program may want to paste.
    fn formats(&self) -> Result<Vec<(u32, Vec<u8>)>> {
        Ok(match &self.content {
            Content::Text(text) => {
                let mut formats = vec![(CF_UNICODETEXT.0.into(), text_bytes(text))];
                formats.extend(self.styles.iter().cloned());
                formats
            }
            Content::Files(paths) => {
                const COPY: u32 = 1;
                let effect = format(w!("Preferred DropEffect"));
                vec![(CF_HDROP.0.into(), drop_list(paths)), (effect, COPY.to_le_bytes().into())]
            }
            Content::Picture { png, .. } => {
                // SAFETY: balanced below. On the UI thread COM may be there already in another way, which is fine.
                let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                let pixels = unpack(png);
                if ours {
                    // SAFETY: matches the successful call above.
                    unsafe { CoUninitialize() };
                }
                vec![(format(w!("PNG")), png.clone()), (CF_DIB.0.into(), device_picture(&pixels?))]
            }
        })
    }
}

/// Judged by its look alone. Asking whether a path exists could wait for a server.
pub fn kind(text: &str) -> Kind {
    let text = text.trim();
    let start: Vec<char> = text.chars().take(3).collect();
    let line = !text.contains('\n') && text.len() < 2000;
    if line && !text.contains(' ') && (text.starts_with("https://") || text.starts_with("http://")) {
        return Kind::Link;
    }
    let drive = matches!(start[..], [letter, ':', '\\' | '/'] if letter.is_ascii_alphabetic());
    if line && (drive || (text.starts_with(r"\\") && text.len() > 3)) { Kind::Path } else { Kind::Text }
}

/// Paths as Explorer puts them on the clipboard.
fn drop_list(paths: &[String]) -> Vec<u8> {
    // Where the paths begin, a point, a flag, and that they are UTF-16.
    let mut bytes: Vec<u8> = [20u32, 0, 0, 0, 1].iter().flat_map(|number| number.to_le_bytes()).collect();
    paths.iter().for_each(|path| bytes.extend(text_bytes(path)));
    bytes.extend([0, 0]);
    bytes
}

/// A picture without transparency, the last row first.
fn device_picture(pixels: &Pixels) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(40 + pixels.data.len());
    let numbers = [40, pixels.width, pixels.height, 1 | 32 << 16, 0, pixels.data.len() as u32, 0, 0, 0, 0];
    numbers.iter().for_each(|number: &u32| bytes.extend(number.to_le_bytes()));
    for row in pixels.data.chunks_exact(pixels.width.max(1) as usize * 4).rev() {
        for [blue, green, red, alpha] in row.as_chunks::<4>().0 {
            let on_white = |color: &u8| color.saturating_add(255 - alpha);
            bytes.extend([on_white(blue), on_white(green), on_white(red), 255]);
        }
    }
    bytes
}

/// The newest first.
#[derive(Default)]
pub struct Clips(Vec<Arc<Clip>>);

impl Clips {
    pub fn add(&mut self, clip: Clip) {
        self.0.retain(|known| known.content != clip.content);
        self.0.insert(0, Arc::new(clip));
        let mut left = MOST_BYTES;
        let fitting = self.0.iter().take(MOST).take_while(|clip| {
            let fits = clip.size() <= left;
            left = left.saturating_sub(clip.size());
            fits
        });
        let count = fitting.count();
        self.0.truncate(count.max(1));
    }

    pub fn remove(&mut self, id: u64) {
        self.0.retain(|clip| clip.id != id);
    }

    pub fn remove_pictures(&mut self) {
        self.0.retain(|clip| !matches!(clip.content, Content::Picture { .. }));
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    pub fn find(&self, words: &str) -> impl Iterator<Item = &Arc<Clip>> {
        let words: Vec<String> = words.split_whitespace().map(str::to_lowercase).collect();
        self.0.iter().filter(move |clip| clip.fits(&words))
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

/// What was just copied. The program it comes from may answer slowly, so call this off the UI thread.
pub fn read() -> Option<Clip> {
    // SAFETY: balanced below. Pictures need it.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return None;
    }
    let mut clip = None;
    // Another program may have the clipboard open for a moment.
    for _ in 0..8 {
        if let Ok(clipboard) = Clipboard::open(None) {
            clip = take(&clipboard);
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let clip = clip.and_then(|taken| match taken {
        Taken::Ready(clip) => Some(clip),
        // Packing takes a while, so the clipboard is free again by now.
        Taken::Picture(pixels) => {
            let png = pack(&pixels).ok().filter(|png| png.len() <= MOST_BYTES / 2)?;
            Some(Clip::new(Content::Picture { png, width: pixels.width, height: pixels.height }))
        }
    });
    // SAFETY: matches the successful `CoInitializeEx` above.
    unsafe { CoUninitialize() };
    clip
}

enum Taken {
    Ready(Clip),
    Picture(Pixels),
}

fn take(clipboard: &Clipboard) -> Option<Taken> {
    if is_secret(clipboard) {
        return None;
    }
    let files = files(clipboard);
    if !files.is_empty() {
        return Some(Taken::Ready(Clip::new(Content::Files(files))));
    }
    // Excel, for example, also gives a picture of its cells.
    if let Some(text) = clipboard.text(LONGEST_TEXT).filter(|text| !text.trim().is_empty()) {
        let mut clip = Clip::new(Content::Text(text));
        clip.styles = STYLES
            .into_iter()
            .filter_map(|name| Some((format(name), clipboard.read(format(name), LONGEST_TEXT)?)))
            .collect();
        return Some(Taken::Ready(clip));
    }
    // SAFETY: the bitmap belongs to the clipboard, which is open.
    let bitmap = unsafe { GetClipboardData(CF_BITMAP.0.into()) }.ok()?;
    let pixels = copy_pixels(HBITMAP(bitmap.0))?;
    let count = u64::from(pixels.width) * u64::from(pixels.height);
    (1..=LARGEST_PICTURE).contains(&count).then_some(Taken::Picture(pixels))
}

fn files(_open: &Clipboard) -> Vec<String> {
    // SAFETY: the list belongs to the clipboard, which is open. Every buffer has the length that is asked for.
    unsafe {
        let Ok(list) = GetClipboardData(CF_HDROP.0.into()) else { return Vec::new() };
        let list = HDROP(list.0);
        let count = DragQueryFileW(list, u32::MAX, None);
        let path = |index| {
            let mut path = vec![0u16; DragQueryFileW(list, index, None) as usize + 1];
            let length = DragQueryFileW(list, index, Some(&mut path)) as usize;
            String::from_utf16_lossy(&path[..length])
        };
        (0..count.min(1000)).map(path).collect()
    }
}

/// Password managers mark what nobody should remember.
fn is_secret(clipboard: &Clipboard) -> bool {
    // SAFETY: only asks whether a format is there.
    let has = |name| unsafe { IsClipboardFormatAvailable(format(name)) }.is_ok();
    has(w!("ExcludeClipboardContentFromMonitorProcessing"))
        || has(w!("Clipboard Viewer Ignore"))
        || clipboard
            .read(format(w!("CanIncludeInClipboardHistory")), 64)
            .is_some_and(|bytes| bytes.starts_with(&[0; 4]))
}

/// Puts something from the history on the clipboard again.
pub fn put(window: HWND, clip: &Clip) -> Result<()> {
    fill_clipboard(window, &clip.formats()?)
}

/// The paths of files as text, one in each line.
pub fn put_paths(window: HWND, paths: &[String]) -> Result<()> {
    open::copy(window, &paths.join("\r\n"))
}

/// The small picture for a row.
pub fn small(clip: &Clip, size: u32) -> Option<Pixels> {
    let Content::Picture { png, .. } = &clip.content else { return None };
    // SAFETY: balanced below.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        return None;
    }
    let pixels = unpack(png).ok().map(|pixels| square(&pixels, size));
    // SAFETY: matches the successful `CoInitializeEx` above.
    unsafe { CoUninitialize() };
    pixels
}

/// Where the small picture is kept.
pub fn picture_key(clip: &Clip) -> String {
    format!("{}{}", catalog::PICTURE, clip.id)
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

    fn text(text: &str) -> Clip {
        Clip::new(Content::Text(text.into()))
    }

    fn titles(clips: &Clips, words: &str) -> Vec<String> {
        clips.find(words).map(|clip| clip.title()).collect()
    }

    #[test]
    fn the_newest_comes_first_and_only_once() {
        let mut clips = Clips::default();
        for copied in ["eins", "Zwei Wörter", "eins"] {
            clips.add(text(copied));
        }
        assert_eq!(titles(&clips, ""), ["eins", "Zwei Wörter"]);
        assert_eq!(titles(&clips, "WÖRTER zwei"), ["Zwei Wörter"]);
        let id = clips.find("eins").next().unwrap().id;
        clips.remove(id);
        assert_eq!(titles(&clips, ""), ["Zwei Wörter"]);
        (0..300).for_each(|number| clips.add(text(&number.to_string())));
        assert_eq!(clips.find("").count(), MOST);
    }

    #[test]
    fn large_things_push_out_the_oldest() {
        let mut clips = Clips::default();
        let picture = |byte| Content::Picture { png: vec![byte; MOST_BYTES / 3], width: 4, height: 3 };
        clips.add(text("old"));
        (0..5).for_each(|byte| clips.add(Clip::new(picture(byte))));
        assert_eq!(clips.find("").count(), 3);
        assert_eq!(titles(&clips, "bild").len(), 3);
        assert_eq!(titles(&clips, "old").len(), 0);
        clips.add(text("new"));
        clips.remove_pictures();
        assert_eq!(titles(&clips, ""), ["new"]);
    }

    #[test]
    fn links_and_paths_are_recognised() {
        assert_eq!(kind(" https://example.com/a?b=c \n"), Kind::Link);
        assert_eq!(kind("https://example.com is nice"), Kind::Text);
        assert_eq!(kind(r"C:\Program Files\x.txt"), Kind::Path);
        assert_eq!(kind(r"\\server\share"), Kind::Path);
        assert_eq!(kind("C: is full"), Kind::Text);
        assert_eq!(kind("a\nb"), Kind::Text);
    }

    #[test]
    fn files_are_found_by_name_and_kind() {
        let mut clips = Clips::default();
        clips.add(Clip::new(Content::Files(vec![r"C:\a\Rechnung.pdf".into(), r"C:\a\b.txt".into()])));
        clips.add(text("Rechnung"));
        assert_eq!(titles(&clips, "datei rechnung"), ["Rechnung.pdf, b.txt"]);
        assert_eq!(titles(&clips, "rechnung").len(), 2);
    }

    #[test]
    fn a_picture_survives_packing() {
        // SAFETY: this thread belongs to the test and ends with it.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let data: Vec<u8> = [[1, 2, 3, 255], [4, 5, 6, 255]].concat();
        let pixels = unpack(&pack(&Pixels { width: 1, height: 2, data: data.clone() }).unwrap()).unwrap();
        assert_eq!((pixels.width, pixels.height, &pixels.data), (1, 2, &data));
        let picture = device_picture(&pixels);
        assert_eq!((picture.len(), &picture[40..44]), (48, &[4, 5, 6, 255][..]));
    }

    #[test]
    fn a_list_of_files_has_the_form_windows_reads() {
        let list = drop_list(&["C:\\ä".to_owned()]);
        // SAFETY: the list lives through the call. Windows also takes a plain pointer here.
        let count = unsafe { DragQueryFileW(HDROP(list.as_ptr() as _), u32::MAX, None) };
        assert_eq!(count, 1);
    }
}
