//! Tells which folders of a drive changed. Costs nothing while nothing changes.

use std::path::{Path, PathBuf};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::core::{HSTRING, Result};

pub enum Change {
    /// Something was added to, removed from or renamed in these folders.
    Folders(Vec<PathBuf>),
    /// Too much happened at once, only a new scan helps.
    Lost,
}

struct Handle(HANDLE);

// SAFETY: a kernel handle may be used from any thread.
unsafe impl Send for Handle {}
// SAFETY: as above.
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and closed only here.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn event() -> Result<Handle> {
    // SAFETY: no pointers are passed.
    unsafe { CreateEventW(None, true, false, None) }.map(Handle)
}

/// Ends watching when dropped.
pub struct Watcher {
    stop: std::sync::Arc<Handle>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub fn new(root: &str, mut report: impl FnMut(Change) + Send + 'static) -> Result<Self> {
        let access = FILE_LIST_DIRECTORY.0;
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        // SAFETY: the path lives through the call.
        let folder =
            unsafe { CreateFileW(&HSTRING::from(root), access, share, None, OPEN_EXISTING, flags, None::<HANDLE>) }?;
        let (folder, stop, changed) = (Handle(folder), std::sync::Arc::new(event()?), event()?);
        let (root, stopped) = (PathBuf::from(root), stop.clone());
        let thread = std::thread::spawn(move || {
            // u32 because the records have to be aligned to 4 bytes.
            let mut buffer = vec![0u32; 16 * 1024];
            while let Some(size) = next(&folder, &changed, &stopped, &mut buffer) {
                report(if size == 0 {
                    Change::Lost
                } else {
                    let bytes: Vec<u8> = buffer.iter().flat_map(|part| part.to_le_bytes()).take(size).collect();
                    Change::Folders(folders(&root, &bytes))
                });
            }
        });
        Ok(Self { stop, thread: Some(thread) })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // SAFETY: the event lives as long as `self`.
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Waits for changes and gives the number of bytes Windows wrote, `None` when it is over.
fn next(folder: &Handle, changed: &Handle, stop: &Handle, buffer: &mut [u32]) -> Option<usize> {
    let mut pending = OVERLAPPED { hEvent: changed.0, ..Default::default() };
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
    let mut size = 0;
    // SAFETY: `buffer` and `pending` outlive the operation: it is either finished or cancelled and waited for
    // before this function returns.
    unsafe {
        let length = size_of_val(buffer) as u32;
        let target = buffer.as_mut_ptr().cast();
        ReadDirectoryChangesW(folder.0, target, length, true, what, None, Some(&mut pending), None).ok()?;
        let ready = WaitForMultipleObjects(&[stop.0, changed.0], false, INFINITE);
        if ready.0 != WAIT_OBJECT_0.0 + 1 {
            let _ = CancelIoEx(folder.0, Some(&pending));
            let _ = GetOverlappedResult(folder.0, &pending, &mut size, true);
            return None;
        }
        GetOverlappedResult(folder.0, &pending, &mut size, true).ok()?;
    }
    Some(size as usize)
}

/// Reads `FILE_NOTIFY_INFORMATION` records: next offset, action, name length, name.
fn folders(root: &Path, mut bytes: &[u8]) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    while let [a, b, c, d, _, _, _, _, e, f, g, h, rest @ ..] = bytes {
        let (next, length) = (u32::from_le_bytes([*a, *b, *c, *d]), u32::from_le_bytes([*e, *f, *g, *h]));
        let Some(name) = rest.get(..length as usize) else { break };
        let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
        let path = root.join(String::from_utf16_lossy(&name));
        if let Some(folder) = path.parent().filter(|&folder| folders.last().is_none_or(|last| last != folder)) {
            folders.push(folder.to_owned());
        }
        match bytes.get(next as usize..) {
            Some(more) if next > 0 => bytes = more,
            _ => break,
        }
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_new_file_reports_its_folder_and_dropping_ends_the_thread() {
        let root = std::env::temp_dir().join(format!("flitbar-watch-{}", std::process::id()));
        let inner = root.join("inner");
        std::fs::create_dir_all(&inner).unwrap();
        let (sender, changes) = std::sync::mpsc::channel();
        let watcher = Watcher::new(&root.to_string_lossy(), move |change| {
            let _ = sender.send(change);
        })
        .unwrap();
        // The thread may not be listening yet, so keep making changes.
        let seen = (0..50).any(|number| {
            std::fs::write(inner.join(format!("{number}.txt")), "").unwrap();
            matches!(changes.recv_timeout(Duration::from_millis(100)),
                Ok(Change::Folders(folders)) if folders == [inner.clone()])
        });
        drop(watcher);
        let _ = std::fs::remove_dir_all(&root);
        assert!(seen);
    }

    #[test]
    fn broken_records_end_the_list() {
        for bytes in [&[0u8; 5][..], &[0xFF; 12], &[0xFF; 64], &[4, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 65, 0]] {
            assert!(folders(Path::new("C:\\"), bytes).len() <= 1);
        }
    }
}
