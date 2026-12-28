use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, PoisonError, RwLock};

use crate::{Exclusions, Index};

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
const DIRECTORY: u32 = 0x10;

/// Shared with whoever started a scan.
#[derive(Debug, Default)]
pub struct Progress {
    pub found: AtomicUsize,
    pub stop: AtomicBool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// Several threads, while someone waits for it.
    Fast,
    /// One thread, for scans nobody asked for.
    Gentle,
}

struct Child {
    name: String,
    folder: bool,
    /// Links are listed but not followed, so they cannot lead in circles.
    enter: bool,
}

fn list(folder: &Path, exclusions: &Exclusions) -> std::io::Result<Vec<Child>> {
    let mut children = Vec::new();
    for entry in fs::read_dir(folder)?.flatten() {
        // On Windows both come with the listing and never touch the file, so cloud files stay in the cloud.
        let (Ok(metadata), Ok(kind)) = (entry.metadata(), entry.file_type()) else { continue };
        let attributes = metadata.file_attributes();
        let Ok(name) = entry.file_name().into_string() else { continue };
        let is_folder = attributes & DIRECTORY != 0;
        // Hidden and system together is what Windows keeps for itself, like the recycle bin.
        if attributes & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM || (is_folder && exclusions.leaves_out(folder, &name)) {
            continue;
        }
        children.push(Child { name, folder: is_folder, enter: is_folder && !kind.is_symlink() });
    }
    Ok(children)
}

struct Queue {
    folders: Vec<(PathBuf, u32)>,
    /// Folders some thread is reading, which may add more.
    open: usize,
}

/// Reads the whole drive. `None` if it was stopped or the root cannot be read.
pub fn scan(root: &str, exclusions: &Exclusions, speed: Speed, progress: &Progress) -> Option<Index> {
    fs::read_dir(root).ok()?;
    let index = Mutex::new(Index::new(root));
    let queue = Mutex::new(Queue { folders: vec![(PathBuf::from(root), 0)], open: 0 });
    let more = Condvar::new();
    let work = || {
        loop {
            let (folder, id) = {
                let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
                loop {
                    if progress.stop.load(Ordering::Relaxed) {
                        more.notify_all();
                        return;
                    }
                    if let Some(next) = queue.folders.pop() {
                        queue.open += 1;
                        break next;
                    }
                    if queue.open == 0 {
                        more.notify_all();
                        return;
                    }
                    queue = more.wait(queue).unwrap_or_else(PoisonError::into_inner);
                }
            };
            // Folders we may not read are left out, like in Explorer.
            let children = list(&folder, exclusions).unwrap_or_default();
            let mut enter = Vec::new();
            {
                let mut index = index.lock().unwrap_or_else(PoisonError::into_inner);
                for child in &children {
                    let Some(id) = index.add(id, &child.name, child.folder) else { break };
                    if child.enter {
                        enter.push((folder.join(&child.name), id));
                    }
                }
            }
            progress.found.fetch_add(children.len(), Ordering::Relaxed);
            let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
            queue.folders.extend(enter);
            queue.open -= 1;
            more.notify_all();
        }
    };
    let threads = match speed {
        Speed::Gentle => 1,
        Speed::Fast => std::thread::available_parallelism().map_or(4, |count| count.get().clamp(2, 8)),
    };
    std::thread::scope(|scope| {
        for _ in 1..threads {
            scope.spawn(work);
        }
        work();
    });
    if progress.stop.load(Ordering::Relaxed) {
        return None;
    }
    let mut index = index.into_inner().unwrap_or_else(PoisonError::into_inner);
    index.shrink();
    Some(index)
}

/// Brings the listed folders up to date. Reads the disk without holding the lock, so searches go on.
pub fn refresh(index: &RwLock<Index>, folders: &HashSet<PathBuf>, exclusions: &Exclusions) {
    let read = || index.read().unwrap_or_else(PoisonError::into_inner);
    let root = PathBuf::from(read().root());
    // The folder, its id and what the index has in it.
    let mut open: Vec<(PathBuf, u32, Vec<u32>)> = {
        let index = read();
        let mut known = HashMap::new();
        let mut found = Vec::new();
        for folder in folders {
            let Ok(inside) = folder.strip_prefix(&root) else { continue };
            let parts: Vec<String> = inside.iter().map(|part| part.to_string_lossy().into_owned()).collect();
            // A folder that is not known yet is found through its parent, which changed as well.
            if let Some(id) = index.folder(&parts, &mut known) {
                found.push((folder.clone(), id));
            }
        }
        let ids: Vec<u32> = found.iter().map(|(_, id)| *id).collect();
        let mut children = index.children(&ids);
        found.into_iter().map(|(path, id)| (path, id, children.remove(&id).unwrap_or_default())).collect()
    };
    while let Some((folder, id, old)) = open.pop() {
        if exclusions.cover(&root, &folder) {
            continue;
        }
        let Ok(children) = list(&folder, exclusions) else { continue };
        let mut index = index.write().unwrap_or_else(PoisonError::into_inner);
        let mut gone: HashMap<(String, bool), u32> =
            old.iter().map(|&id| ((index.name(id).to_owned(), index.is_folder(id)), id)).collect();
        for child in children {
            if gone.remove(&(child.name.clone(), child.folder)).is_none()
                && let Some(id) = index.add(id, &child.name, child.folder)
                && child.enter
            {
                open.push((folder.join(&child.name), id, Vec::new()));
            }
        }
        for id in gone.into_values() {
            index.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FileQuery;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("flitbar-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn root(&self) -> String {
            format!("{}\\", self.0.display())
        }

        fn write(&self, path: &str) {
            let path = self.0.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn names(index: &Index, text: &str) -> Vec<String> {
        let hits = index.search(&FileQuery::new(text, "").unwrap(), 10);
        let mut names: Vec<_> = hits.iter().map(|hit| hit.path[index.root().len()..].to_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_scan_finds_files_but_not_excluded_ones() {
        let folder = Folder::new("scan");
        for path in [r"a\b\deep.txt", "top.txt", r"node_modules\pad.txt"] {
            folder.write(path);
        }
        for speed in [Speed::Fast, Speed::Gentle] {
            let progress = Progress::default();
            let index = scan(&folder.root(), &Exclusions::new(&["node_modules"]), speed, &progress).unwrap();
            assert_eq!(names(&index, "txt"), [r"a\b\deep.txt", "top.txt"]);
            assert_eq!((index.len(), progress.found.into_inner()), (4, 4));
        }
    }

    #[test]
    fn a_stopped_scan_gives_nothing() {
        let folder = Folder::new("stop");
        let progress = Progress { stop: true.into(), ..Default::default() };
        assert!(scan(&folder.root(), &Exclusions::default(), Speed::Fast, &progress).is_none());
    }

    #[test]
    fn changes_reach_the_index() {
        let folder = Folder::new("refresh");
        for path in ["old.txt", r"moved\in.txt", r"kept\same.txt"] {
            folder.write(path);
        }
        let exclusions = Exclusions::new(&["target"]);
        let index = scan(&folder.root(), &exclusions, Speed::Fast, &Progress::default()).unwrap();
        let index = RwLock::new(index);
        fs::remove_file(folder.0.join("old.txt")).unwrap();
        fs::rename(folder.0.join("moved"), folder.0.join("renamed")).unwrap();
        folder.write(r"kept\new.txt");
        folder.write(r"target\skip.txt");
        let changed = ["", "kept", "renamed", "target", r"never\there"].map(|name| folder.0.join(name));
        refresh(&index, &changed.into(), &exclusions);
        let index = index.into_inner().unwrap();
        assert_eq!(names(&index, "txt"), [r"kept\new.txt", r"kept\same.txt", r"renamed\in.txt"]);
    }
}
