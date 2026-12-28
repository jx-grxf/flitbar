//! What a file looks like: a picture, the first page, the first lines, or what a folder contains.

use std::fs::File;
use std::io::Read;
use std::os::windows::fs::MetadataExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flitbar_core::language::tr;
use flitbar_core::tools::extension;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Storage::StorageFile;
use windows::Storage::Streams::InMemoryRandomAccessStream;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize, IStream,
};
use windows::Win32::System::WinRT::CreateStreamOverRandomAccessStream;
use windows::core::{HSTRING, Result};

use crate::catalog::{self, Pixels};

pub enum Content {
    Picture(Pixels),
    Text(String),
    Nothing(&'static str),
}

/// The preview on the screen.
pub struct Preview {
    pub number: u64,
    /// Nothing until it is loaded.
    pub content: Option<Content>,
    /// From 0 when the content appears to 1.
    pub shown: flitbar_core::motion::Motion,
}

static NEWEST: AtomicU64 = AtomicU64::new(0);

impl Preview {
    pub fn new() -> Self {
        let number = NEWEST.fetch_add(1, Ordering::Relaxed) + 1;
        Self { number, content: None, shown: Default::default() }
    }
}

const LINES: usize = 60;
const BYTES: u64 = 32 * 1024;

/// Loads what is inside, up to `size` pixels wide or high. Slow, so call it on a thread of its own.
pub fn load(number: u64, path: &str, size: i32) -> Option<Content> {
    // With a held arrow key most files are only passed.
    std::thread::sleep(Duration::from_millis(50));
    if NEWEST.load(Ordering::Relaxed) != number {
        return None;
    }
    let pdf = extension(path) == "pdf";
    // SAFETY: balanced below, and every COM object is gone by then.
    if unsafe { CoInitializeEx(None, if pdf { COINIT_MULTITHREADED } else { COINIT_APARTMENTTHREADED }) }.is_err() {
        return None;
    }
    let content = look(path, size, pdf);
    // SAFETY: matches the successful `CoInitializeEx` above.
    unsafe { CoUninitialize() };
    Some(content)
}

fn look(path: &str, size: i32, pdf: bool) -> Content {
    let Ok(about) = std::fs::metadata(path) else { return Content::Nothing(tr("This file cannot be read")) };
    if about.is_dir() {
        return folder(path);
    }
    // Reading it would download it.
    if about.file_attributes() & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0 {
        return Content::Nothing(tr("This file is only in the cloud"));
    }
    if pdf && let Ok(page) = first_page(path, size) {
        return Content::Picture(page);
    }
    if let Some(text) = first_lines(path) {
        return Content::Text(text);
    }
    match catalog::thumbnail(path, size) {
        Ok(pixels) => Content::Picture(pixels),
        Err(_) => Content::Nothing(tr("No preview for this kind of file")),
    }
}

fn folder(path: &str) -> Content {
    let Ok(entries) = std::fs::read_dir(path) else { return Content::Nothing(tr("This folder cannot be read")) };
    let mut names: Vec<(bool, String)> = entries
        .flatten()
        .take(5000)
        .map(|entry| {
            let file = !entry.file_type().is_ok_and(|kind| kind.is_dir());
            (file, entry.file_name().to_string_lossy().into_owned())
        })
        .collect();
    if names.is_empty() {
        return Content::Nothing(tr("This folder is empty"));
    }
    names.sort_by_cached_key(|(file, name)| (*file, name.to_lowercase()));
    let lines = names.into_iter().take(LINES).map(|(file, name)| if file { name } else { name + "\\" });
    Content::Text(lines.collect::<Vec<_>>().join("\n"))
}

fn first_lines(path: &str) -> Option<String> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(BYTES).read_to_end(&mut bytes).ok()?;
    text(&bytes)
}

fn text(bytes: &[u8]) -> Option<String> {
    let text = if let Some(units) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let units: Vec<u16> = units.as_chunks::<2>().0.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        String::from_utf16_lossy(&units)
    } else if bytes.is_empty() || bytes.contains(&0) {
        return None;
    } else {
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        match std::str::from_utf8(bytes) {
            Ok(text) => text.to_owned(),
            // The end was cut off in the middle of a character.
            Err(error) if error.error_len().is_none() => {
                String::from_utf8_lossy(&bytes[..error.valid_up_to()]).into_owned()
            }
            // Old text files hold one byte for each character. Other files are full of control characters.
            Err(_) if bytes.iter().any(|&byte| byte < 9) => return None,
            Err(_) => bytes.iter().map(|&byte| byte as char).collect(),
        }
    };
    // Very long lines cost time and are cut off anyway.
    let lines = text.lines().take(LINES).map(|line| line.replace('\t', "    ").chars().take(300).collect::<String>());
    Some(lines.collect::<Vec<_>>().join("\n"))
}

fn first_page(path: &str, size: i32) -> Result<Pixels> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?;
    let page = PdfDocument::LoadFromFileAsync(&file)?.join()?.GetPage(0)?;
    let (stream, options) = (InMemoryRandomAccessStream::new()?, PdfPageRenderOptions::new()?);
    let area = page.Size()?;
    let scale = size as f32 / area.Width.max(area.Height).max(1.0);
    options.SetDestinationWidth((area.Width * scale).round().max(1.0) as u32)?;
    options.SetDestinationHeight((area.Height * scale).round().max(1.0) as u32)?;
    page.RenderWithOptionsToStreamAsync(&stream, &options)?.join()?;
    // SAFETY: COM is initialised on this thread, and the buffer has the size of the picture.
    unsafe {
        let stream: IStream = CreateStreamOverRandomAccessStream(&stream)?;
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &decoder.GetFrame(0)?,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let (mut width, mut height) = (0, 0);
        converter.GetSize(&mut width, &mut height)?;
        let mut data = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok(Pixels { width, height, data })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_other_files() {
        assert_eq!(text("a\tb\r\nü".as_bytes()).as_deref(), Some("a    b\nü"));
        assert_eq!(text(b"\xEF\xBB\xBFx").as_deref(), Some("x"));
        assert_eq!(text(b"\xFF\xFEh\0i\0").as_deref(), Some("hi"));
        assert_eq!(text(b"gr\xFC\xDFe").as_deref(), Some("grüße"));
        // Cut off within the last character.
        assert_eq!(text(&"abü".as_bytes()[..3]).as_deref(), Some("ab"));
        assert_eq!(text(b"MZ\x90\0\x03"), None);
        assert_eq!(text(b"\xFF\xD8\xFF\xE0\x01\x02"), None);
        assert_eq!(text(b""), None);
        assert_eq!(text("x\n".repeat(500).as_bytes()).unwrap().lines().count(), LINES);
    }

    #[test]
    fn a_page_of_a_pdf_becomes_a_picture() {
        let path = std::env::temp_dir().join(format!("flitbar preview {}.pdf", std::process::id()));
        let page = flitbar_core::tools::Page { width: 1, height: 2, jpeg: Vec::new() };
        std::fs::write(&path, flitbar_core::tools::pdf(&[page])).unwrap();
        let shown = Preview::new();
        let content = load(shown.number, path.to_str().unwrap(), 400);
        std::fs::remove_file(&path).unwrap();
        let Some(Content::Picture(pixels)) = content else { panic!("no picture") };
        assert_eq!(pixels.height, 400);
        assert_eq!(pixels.data.len(), (pixels.width * 400 * 4) as usize);
        // Whoever moved on in the meantime needs no answer.
        let _newer = Preview::new();
        assert!(load(shown.number, path.to_str().unwrap(), 400).is_none());
    }
}
