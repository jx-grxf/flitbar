//! Runs the tools for selected files. They only ever create new files, next to the old ones.

use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use flitbar_core::language::{self, Language, fill, tr};
use flitbar_core::tools::{Item, Page, Tool, extension, free_path, pdf, read_job, split, stem, write_job};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Shell::{SHOpenFolderAndSelectItems, SHParseDisplayName};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::HSTRING;

use crate::images::{self, Encoded, Format};

const LANGUAGE: &str = "FLITBAR_LANGUAGE";

type Outcome<T> = Result<T, String>;

/// Large enough for a screen, small enough for a mail.
const SMALL: u32 = 2048;
/// Sharp on paper: A4 with about 240 dots per inch.
const PAPER: u32 = 2800;

/// Does the work in a process of its own and waits for it.
///
/// Windows keeps its picture codecs loaded, which would cost Flitbar more than 200 MB for good. A broken file
/// also cannot take Flitbar down with it.
///
/// `step` hears how many of the items are done.
pub fn run(tool: Tool, items: &[Item], step: &dyn Fn(usize)) -> Outcome<()> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let mut child = Command::new(program)
        .arg("--tool")
        // The other process does not read the settings.
        .env(LANGUAGE, if language::current() == Language::German { "de" } else { "en" })
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    // SAFETY: no pointers involved. Lets Explorer come to the front when the work is done.
    let _ = unsafe { AllowSetForegroundWindow(child.id()) };
    if let Some(mut input) = child.stdin.take() {
        // If the process is gone already, its exit code tells.
        let _ = input.write_all(write_job(tool, items).as_bytes());
    }
    if let Some(steps) = child.stdout.take() {
        let numbers = BufReader::new(steps).lines().map_while(Result::ok).filter_map(|line| line.parse().ok());
        numbers.for_each(step);
    }
    let output = child.wait_with_output().map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    Err(if message.is_empty() { fill("{} did not finish", &[&tr(tool.name())]) } else { message })
}

/// The other side of `run`. Shows the new files in Explorer at the end.
pub fn work_off() -> Outcome<()> {
    if std::env::var(LANGUAGE).is_ok_and(|language| language == "de") {
        language::choose(Language::German);
    }
    let job = std::io::read_to_string(std::io::stdin()).map_err(|error| error.to_string())?;
    let (tool, items) = read_job(&job).ok_or("This option is only for Flitbar itself")?;
    // SAFETY: COM is balanced on this thread, and all COM objects are dropped in between.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let mut created = Vec::new();
        let result = work(tool, &items, &mut created);
        // Also after a failure, some files may be done.
        show(&created);
        if com {
            CoUninitialize();
        }
        result
    }
}

fn work(tool: Tool, items: &[Item], created: &mut Vec<String>) -> Outcome<()> {
    match tool {
        Tool::Smaller => each(items, |path| {
            let png = extension(path) == "png";
            let picture = images::convert(path, if png { Format::Png } else { Format::Jpeg }, SMALL)?;
            let before = std::fs::metadata(path).map_or(u64::MAX, |file| file.len());
            if picture.bytes.len() as u64 >= before {
                return Err(fill("{} is already small", &[&split(path).1]));
            }
            let name = fill("{} small", &[&stem(path)]);
            created.push(save(split(path).0, &name, if png { "png" } else { "jpg" }, &picture.bytes)?);
            Ok(())
        }),
        Tool::Jpeg | Tool::Png => {
            let (format, name) = if tool == Tool::Png { (Format::Png, "png") } else { (Format::Jpeg, "jpg") };
            each(items, |path| {
                let already = extension(path) == name || (name == "jpg" && extension(path) == "jpeg");
                if !already {
                    let picture = images::convert(path, format, u32::MAX)?;
                    created.push(save(split(path).0, stem(path), name, &picture.bytes)?);
                }
                Ok(())
            })
        }
        Tool::Pdf => {
            let pages: Outcome<Vec<Page>> = items
                .iter()
                .enumerate()
                .map(|(index, item)| {
                    let picture = images::convert(&item.path, Format::Jpeg, PAPER);
                    tell(index + 1);
                    picture
                })
                .map(|picture| picture.map(|Encoded { bytes, width, height }| Page { jpeg: bytes, width, height }))
                .collect();
            let (folder, name) = target(items, tr("Pictures"));
            created.push(save(folder, name, "pdf", &pdf(&pages?))?);
            Ok(())
        }
        Tool::Zip => {
            let (folder, name) = target(items, tr("Archive"));
            let archive = free_path(folder, name, "zip", |path| Path::new(path).exists());
            // Without the option umlauts only survive on computers with the same language.
            let mut arguments: Vec<String> =
                ["-a", "-c", "--options", "zip:hdrcharset=UTF-8", "-f", &archive].map(str::to_owned).into();
            for item in items {
                let (folder, name) = split(&item.path);
                // A drive needs its backslash, and tar reads names that start with these as something else.
                let special = name.starts_with(['-', '@']);
                arguments.extend(["-C".into(), format!(r"{folder}\")]);
                arguments.push(if special { format!("./{name}") } else { name.into() });
            }
            if let Err(error) = tar(&arguments) {
                // Half an archive is of no use, and nobody but us has made it.
                let _ = std::fs::remove_file(&archive);
                return Err(error);
            }
            created.push(archive);
            Ok(())
        }
        Tool::Extract => each(items, |path| {
            // `backup.tar.gz` goes into `backup`.
            let name = stem(path).trim_end_matches(".tar");
            let folder = free_path(split(path).0, name, "", |path| Path::new(path).exists());
            std::fs::create_dir(&folder).map_err(|error| format!("{name}: {error}"))?;
            if let Err(error) = tar(&["-x".into(), "-f".into(), path.into(), "-C".into(), folder.clone()]) {
                let _ = std::fs::remove_dir_all(&folder);
                return Err(error);
            }
            created.push(folder);
            Ok(())
        }),
        // The window does these itself.
        Tool::CopyPath | Tool::Shelf | Tool::Blockers => Ok(()),
    }
}

/// Goes on after a failure and tells about the first one.
fn each(items: &[Item], mut job: impl FnMut(&str) -> Outcome<()>) -> Outcome<()> {
    let mut result = Ok(());
    for (index, item) in items.iter().enumerate() {
        result = result.and(job(&item.path));
        tell(index + 1);
    }
    result
}

/// Reports to `run`. If Flitbar is gone nobody listens, but the work goes on.
fn tell(done: usize) {
    let _ = writeln!(std::io::stdout(), "{done}");
}

/// Where one new file for all items goes, and its name.
fn target<'a>(items: &'a [Item], many: &'a str) -> (&'a str, &'a str) {
    match items {
        [] => ("", many),
        [item] => (split(&item.path).0, if item.folder { split(&item.path).1 } else { stem(&item.path) }),
        [first, ..] => (split(&first.path).0, many),
    }
}

fn save(folder: &str, name: &str, extension: &str, bytes: &[u8]) -> Outcome<String> {
    let path = free_path(folder, name, extension, |path| Path::new(path).exists());
    // `create_new` fails if someone else took the name in the meantime.
    std::fs::File::create_new(&path)
        .and_then(|mut file| file.write_all(bytes))
        .map_err(|error| format!("{}: {error}", split(&path).1))?;
    Ok(path)
}

/// Part of Windows since 2018. Reads and writes ZIP, and reads 7z and RAR.
fn tar(arguments: &[String]) -> Outcome<()> {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let output = Command::new(format!(r"{windows}\System32\tar.exe"))
        .args(arguments)
        .creation_flags(CREATE_NO_WINDOW.0)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&output.stderr);
    let line = text.lines().next().unwrap_or("unknown error").trim_start_matches("tar.exe: ");
    Err(line.chars().take(120).collect())
}

/// Selects the new files in Explorer, in the window that is already open if there is one.
///
/// # Safety
/// COM has to be initialised on this thread.
unsafe fn show(paths: &[String]) {
    let Some(first) = paths.first() else { return };
    let parse = |path: &str| {
        let mut list = std::ptr::null_mut();
        // SAFETY: the out pointer is valid, the list is freed below.
        let parsed = unsafe { SHParseDisplayName(&HSTRING::from(path), None, &mut list, 0, None) };
        parsed.is_ok().then_some(list)
    };
    let folder = split(first).0;
    let Some(place) = parse(&format!(r"{folder}\")) else { return };
    let files: Vec<_> = paths.iter().filter(|path| split(path).0 == folder).filter_map(|path| parse(path)).collect();
    let lists: Vec<_> = files.iter().map(|list| list.cast_const()).collect();
    // SAFETY: all lists came from the shell and are freed once.
    unsafe {
        let _ = SHOpenFolderAndSelectItems(place, Some(&lists), 0);
        for list in files.into_iter().chain([place]) {
            CoTaskMemFree(Some(list.cast()));
        }
    }
}
