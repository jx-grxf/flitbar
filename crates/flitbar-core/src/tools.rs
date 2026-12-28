//! What can be done with selected files. Everything here only decides and calculates.

use crate::language::fill;

/// Something selected in Explorer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: String,
    pub folder: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Smaller,
    Jpeg,
    Png,
    Pdf,
    Extract,
    Shelf,
    Zip,
    CopyPath,
    /// Who uses the file, so it cannot be deleted or renamed.
    Blockers,
}

const IMAGES: [&str; 11] = ["jpg", "jpeg", "png", "heic", "heif", "webp", "avif", "bmp", "gif", "tif", "tiff"];
const ARCHIVES: [&str; 6] = ["zip", "7z", "rar", "tar", "gz", "tgz"];

const ALL: [Tool; 9] = [
    Tool::Smaller,
    Tool::Jpeg,
    Tool::Png,
    Tool::Pdf,
    Tool::Extract,
    Tool::Shelf,
    Tool::Zip,
    Tool::CopyPath,
    Tool::Blockers,
];

/// A job as text, for the process that does it. Windows allows no line breaks in paths.
pub fn write_job(tool: Tool, items: &[Item]) -> String {
    let lines = items.iter().map(|item| format!("{}{}\n", if item.folder { 'd' } else { 'f' }, item.path));
    std::iter::once(format!("{}\n", tool.name())).chain(lines).collect()
}

pub fn read_job(text: &str) -> Option<(Tool, Vec<Item>)> {
    let mut lines = text.lines();
    let name = lines.next()?;
    let tool = ALL.into_iter().find(|tool| tool.name() == name)?;
    let item = |line: &str| {
        let folder = line.starts_with('d');
        let path = line.strip_prefix(['d', 'f'])?.to_owned();
        Some(Item { path, folder })
    };
    Some((tool, lines.map(item).collect::<Option<_>>()?))
}

impl Tool {
    pub fn name(self) -> &'static str {
        match self {
            Self::Smaller => "Make smaller",
            Self::Jpeg => "Convert to JPG",
            Self::Png => "Convert to PNG",
            Self::Pdf => "Save as PDF",
            Self::Extract => "Extract",
            Self::Shelf => "Put on shelf",
            Self::Zip => "Compress to ZIP",
            Self::CopyPath => "Copy path",
            Self::Blockers => "Who uses this?",
        }
    }

    /// Other words people try, in English and German.
    pub fn words(self) -> &'static str {
        match self {
            Self::Smaller => "kleiner machen verkleinern resize shrink",
            Self::Jpeg => "als jpg jpeg umwandeln",
            Self::Png => "als png umwandeln",
            Self::Pdf => "als pdf speichern",
            Self::Extract => "entpacken unzip",
            Self::Shelf => "in ablage legen merken",
            Self::Zip => "zippen komprimieren archiv",
            Self::CopyPath => "pfad kopieren",
            Self::Blockers => "wer blockiert benutzt gesperrt locked blocked löschen",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Smaller => "Good for sending",
            Self::Jpeg => "Opens everywhere",
            Self::Png => "Without loss",
            Self::Pdf => "One page per picture",
            Self::Extract => "Into a new folder",
            Self::Shelf => "To drag it out elsewhere",
            Self::Blockers => "If it cannot be deleted or renamed",
            Self::Zip | Self::CopyPath => "",
        }
    }
}

/// The tools that make sense for all of the items, the most likely first.
pub fn fitting(items: &[Item]) -> Vec<Tool> {
    if items.is_empty() {
        return Vec::new();
    }
    let all = |known: &[&str]| items.iter().all(|item| !item.folder && known.contains(&extension(&item.path).as_str()));
    let mut tools = Vec::new();
    if all(&IMAGES) {
        tools.push(Tool::Smaller);
        if !all(&["jpg", "jpeg"]) {
            tools.push(Tool::Jpeg);
        }
        if !all(&["png"]) {
            tools.push(Tool::Png);
        }
        tools.push(Tool::Pdf);
    }
    if all(&ARCHIVES) {
        tools.push(Tool::Extract);
    }
    tools.extend([Tool::Shelf, Tool::Zip, Tool::CopyPath]);
    // Windows can only answer this for files.
    if items.iter().all(|item| !item.folder) {
        tools.push(Tool::Blockers);
    }
    tools
}

/// Folder and name of a path.
pub fn split(path: &str) -> (&str, &str) {
    path.rsplit_once('\\').unwrap_or(("", path))
}

/// The name without its extension.
pub fn stem(path: &str) -> &str {
    let name = split(path).1;
    name.rsplit_once('.').map_or(name, |(stem, _)| if stem.is_empty() { name } else { stem })
}

/// In small letters and without the dot.
pub fn extension(path: &str) -> String {
    split(path).1.rsplit_once('.').map_or(String::new(), |(_, extension)| extension.to_lowercase())
}

/// The first path that does not exist yet: `name.jpg`, `name (2).jpg` and so on.
pub fn free_path(folder: &str, name: &str, extension: &str, exists: impl Fn(&str) -> bool) -> String {
    let end = if extension.is_empty() { String::new() } else { format!(".{extension}") };
    let folder = folder.trim_end_matches('\\');
    let mut path = format!(r"{folder}\{name}{end}");
    let mut number = 2;
    while exists(&path) {
        path = format!(r"{folder}\{name} ({number}){end}");
        number += 1;
    }
    path
}

/// How the selection is called in the search bar.
pub fn describe(items: &[Item]) -> Option<String> {
    const LONGEST: usize = 30;
    match items {
        [] => None,
        [item] => {
            let name = split(&item.path).1;
            let count = name.chars().count();
            if count <= LONGEST {
                return Some(name.to_owned());
            }
            // The end stays, it tells the kind of file.
            let start: String = name.chars().take(LONGEST - 11).collect();
            let end: String = name.chars().skip(count - 10).collect();
            Some(format!("{start}\u{2026}{end}"))
        }
        items => Some(fill("{} items", &[&items.len()])),
    }
}

/// A size that fits into a square of `most`, never larger than before.
pub fn fit(width: u32, height: u32, most: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= most {
        return (width, height);
    }
    let scale = |side: u32| ((u64::from(side) * u64::from(most) + u64::from(longest) / 2) / u64::from(longest)) as u32;
    (scale(width).max(1), scale(height).max(1))
}

/// A picture for a page of its own.
pub struct Page {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Puts JPEG pictures into a PDF as they are. The long side of every page is that of A4.
pub fn pdf(pages: &[Page]) -> Vec<u8> {
    const LONG: f64 = 841.89;
    let mut file = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut starts = Vec::new();
    let mut object = |file: &mut Vec<u8>, head: String, stream: Option<&[u8]>| {
        starts.push(file.len());
        file.extend(format!("{} 0 obj\n{head}\n", starts.len()).bytes());
        if let Some(stream) = stream {
            file.extend(b"stream\n");
            file.extend(stream);
            file.extend(b"\nendstream\n");
        }
        file.extend(b"endobj\n");
    };
    // Every page has three objects after the first two: the page, what is on it, and the picture.
    let kids: Vec<String> = (0..pages.len()).map(|index| format!("{} 0 R", 3 + index * 3)).collect();
    object(&mut file, "<< /Type /Catalog /Pages 2 0 R >>".into(), None);
    object(&mut file, format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")), None);
    for (index, page) in pages.iter().enumerate() {
        let id = 3 + index * 3;
        let scale = LONG / f64::from(page.width.max(page.height).max(1));
        let (width, height) = (f64::from(page.width) * scale, f64::from(page.height) * scale);
        let head = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] /Contents {} 0 R \
             /Resources << /XObject << /P {} 0 R >> >> >>",
            id + 1,
            id + 2
        );
        object(&mut file, head, None);
        let draw = format!("q {width:.2} 0 0 {height:.2} 0 0 cm /P Do Q");
        object(&mut file, format!("<< /Length {} >>", draw.len()), Some(draw.as_bytes()));
        let head = format!(
            "<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 \
             /Filter /DCTDecode /Length {} >>",
            page.width,
            page.height,
            page.jpeg.len()
        );
        object(&mut file, head, Some(&page.jpeg));
    }
    let table = file.len();
    file.extend(format!("xref\n0 {}\n0000000000 65535 f \n", starts.len() + 1).bytes());
    for start in &starts {
        file.extend(format!("{start:010} 00000 n \n").bytes());
    }
    let size = starts.len() + 1;
    file.extend(format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{table}\n%%EOF\n").bytes());
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(paths: &[&str]) -> Vec<Item> {
        paths.iter().map(|path| Item { path: (*path).into(), folder: path.ends_with("dir") }).collect()
    }

    #[test]
    fn every_tool_is_translated() {
        for text in ALL.iter().flat_map(|tool| [tool.name(), tool.detail()]).filter(|text| !text.is_empty()) {
            assert!(crate::language::german(text).is_some(), "{text}");
        }
    }

    #[test]
    fn only_tools_that_fit_all_items_are_offered() {
        use Tool::*;
        assert_eq!(fitting(&items(&[r"C:\a.HEIC"])), [Smaller, Jpeg, Png, Pdf, Shelf, Zip, CopyPath, Blockers]);
        assert_eq!(fitting(&items(&[r"C:\a.jpg", r"C:\b.JPEG"])), [Smaller, Png, Pdf, Shelf, Zip, CopyPath, Blockers]);
        assert_eq!(fitting(&items(&[r"C:\a.jpg", r"C:\b.txt"])), [Shelf, Zip, CopyPath, Blockers]);
        assert_eq!(fitting(&items(&[r"C:\a.jpg", r"C:\dir"])), [Shelf, Zip, CopyPath]);
        assert_eq!(fitting(&items(&[r"C:\a.7z"])), [Extract, Shelf, Zip, CopyPath, Blockers]);
        assert!(fitting(&[]).is_empty());
    }

    #[test]
    fn jobs_survive_the_way_to_the_other_process() {
        let items = items(&[r"C:\größe dir", r"C:\f\d.jpg"]);
        for tool in ALL {
            assert_eq!(read_job(&write_job(tool, &items)), Some((tool, items.clone())));
        }
        assert_eq!(read_job("Format C:\nfC:\\"), None);
    }

    #[test]
    fn names_are_taken_apart() {
        assert_eq!((split(r"C:\x\a.b.txt"), stem(r"C:\x\a.b.txt")), ((r"C:\x", "a.b.txt"), "a.b"));
        assert_eq!((stem(r"C:\.env"), extension(r"C:\x.y\file")), (".env", String::new()));
    }

    #[test]
    fn nothing_is_ever_overwritten() {
        let taken = [r"C:\x\a.jpg", r"C:\x\a (2).jpg"];
        assert_eq!(free_path(r"C:\x", "a", "jpg", |path| taken.contains(&path)), r"C:\x\a (3).jpg");
        assert_eq!(free_path(r"C:\", "a", "", |_| false), r"C:\a");
    }

    #[test]
    fn pictures_only_shrink() {
        assert_eq!(fit(4000, 3000, 2000), (2000, 1500));
        assert_eq!(fit(3000, 4000, 2000), (1500, 2000));
        assert_eq!(fit(800, 600, 2000), (800, 600));
        assert_eq!(fit(10_000, 1, 100), (100, 1));
    }

    #[test]
    fn long_names_keep_their_end() {
        let name = describe(&items(&[r"C:\MedalTVFortnite20261220142400498_klein.mp4"])).unwrap();
        assert!(name.ends_with("_klein.mp4") && name.chars().count() == 30, "{name}");
        assert_eq!(describe(&items(&["a", "b"])).unwrap(), "2 items");
    }

    #[test]
    fn the_table_of_a_pdf_points_at_its_objects() {
        let page = || Page { jpeg: vec![0xFF, 0xD8, 0xFF, 0xD9], width: 40, height: 30 };
        let file = pdf(&[page(), page()]);
        let find = |text: &[u8], from: usize| file[from..].windows(text.len()).position(|part| part == text).unwrap();
        let table = find(b"xref\n", 0);
        let text = String::from_utf8_lossy(&file[table..]);
        let starts: Vec<usize> = text.lines().skip(3).take(8).map(|line| line[..10].parse().unwrap()).collect();
        for (index, start) in starts.iter().enumerate() {
            assert!(file[*start..].starts_with(format!("{} 0 obj", index + 1).as_bytes()));
        }
        assert!(text.ends_with(&format!("startxref\n{table}\n%%EOF\n")));
    }
}
