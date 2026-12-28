use std::collections::HashMap;
use std::io::{self, Read, Write};

/// Set in `parents` for folders.
const FOLDER: u32 = 1 << 31;
/// In `parents` for entries that no longer exist.
const DEAD: u32 = u32::MAX;
const MAGIC: &[u8; 8] = b"FLITIDX1";

/// Entry 0 is the root. A parent always comes before its children, so walking up ends.
#[derive(Debug, PartialEq, Eq)]
pub struct Index {
    /// All names back to back.
    names: String,
    /// Where each name starts, with one more at the end.
    starts: Vec<u32>,
    parents: Vec<u32>,
    dead: usize,
}

impl Index {
    /// `root` ends with a backslash, for example `C:\`.
    pub fn new(root: &str) -> Self {
        Self { names: root.into(), starts: vec![0, root.len() as u32], parents: vec![FOLDER], dead: 0 }
    }

    /// Files and folders, without the root.
    pub fn len(&self) -> usize {
        self.parents.len() - 1 - self.dead
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn slots(&self) -> usize {
        self.parents.len()
    }

    pub fn root(&self) -> &str {
        self.name(0)
    }

    /// The drive letter can change between two times a stick is plugged in.
    pub fn set_root(&mut self, root: &str) -> bool {
        let same = root.len() == self.root().len();
        if same {
            self.names.replace_range(..root.len(), root);
        }
        same
    }

    pub(crate) fn name(&self, id: u32) -> &str {
        let id = id as usize;
        &self.names[self.starts[id] as usize..self.starts[id + 1] as usize]
    }

    pub(crate) fn is_folder(&self, id: u32) -> bool {
        self.parents[id as usize] & FOLDER != 0
    }

    /// `None` for the root and for entries that are gone.
    pub(crate) fn parent(&self, id: u32) -> Option<u32> {
        let parent = self.parents[id as usize];
        (id != 0 && parent != DEAD).then_some(parent & !FOLDER)
    }

    pub(crate) fn is_dead(&self, id: u32) -> bool {
        self.parents[id as usize] == DEAD
    }

    /// The names from the entry up to below the root, `None` if a folder on the way is gone.
    pub(crate) fn ancestors(&self, id: u32) -> Option<Vec<u32>> {
        let mut way = Vec::new();
        let mut current = id;
        while current != 0 {
            way.push(current);
            current = self.parent(current)?;
        }
        Some(way)
    }

    pub(crate) fn path(&self, way: &[u32]) -> String {
        let names: Vec<&str> = way.iter().rev().map(|&id| self.name(id)).collect();
        format!("{}{}", self.root(), names.join("\\"))
    }

    /// `None` when the index is full: ids have 31 bits, name offsets 32.
    pub(crate) fn add(&mut self, parent: u32, name: &str, folder: bool) -> Option<u32> {
        let id = u32::try_from(self.parents.len()).ok().filter(|&id| id < FOLDER - 1)?;
        let end = u32::try_from(self.names.len() + name.len()).ok()?;
        self.names.push_str(name);
        self.starts.push(end);
        self.parents.push(parent | if folder { FOLDER } else { 0 });
        Some(id)
    }

    /// What is below a removed folder stays in place but can no longer be reached.
    pub(crate) fn remove(&mut self, id: u32) {
        if id != 0 && !self.is_dead(id) {
            self.parents[id as usize] = DEAD;
            self.dead += 1;
        }
    }

    pub(crate) fn children(&self, folders: &[u32]) -> HashMap<u32, Vec<u32>> {
        let mut children: HashMap<u32, Vec<u32>> = folders.iter().map(|&id| (id, Vec::new())).collect();
        for id in 1..self.parents.len() as u32 {
            if let Some(found) = self.parent(id).and_then(|parent| children.get_mut(&parent)) {
                found.push(id);
            }
        }
        children
    }

    /// Finds a folder by the names that lead to it.
    pub(crate) fn folder(&self, parts: &[String], known: &mut HashMap<(u32, String), u32>) -> Option<u32> {
        let mut current = 0;
        for part in parts {
            let key = (current, part.to_lowercase());
            current = match known.get(&key) {
                Some(&id) => id,
                None => {
                    let wanted = current | FOLDER;
                    let id = (1..self.parents.len())
                        .find(|&id| self.parents[id] == wanted && self.name(id as u32).to_lowercase() == key.1)?
                        as u32;
                    known.insert(key, id);
                    id
                }
            };
        }
        Some(current)
    }

    pub(crate) fn shrink(&mut self) {
        self.names.shrink_to_fit();
        self.starts.shrink_to_fit();
        self.parents.shrink_to_fit();
    }

    pub fn save(&self, to: &mut impl Write) -> io::Result<()> {
        to.write_all(MAGIC)?;
        to.write_all(&(self.names.len() as u32).to_le_bytes())?;
        to.write_all(&(self.parents.len() as u32).to_le_bytes())?;
        to.write_all(self.names.as_bytes())?;
        for number in self.starts.iter().chain(&self.parents) {
            to.write_all(&number.to_le_bytes())?;
        }
        to.flush()
    }

    /// The file may be damaged, so everything the other functions rely on is checked.
    pub fn load(from: &mut impl Read) -> io::Result<Self> {
        let damaged = || io::Error::new(io::ErrorKind::InvalidData, "the saved index is damaged");
        let mut head = [0; 16];
        from.read_exact(&mut head)?;
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let (length, count) = (u64::from(number(8)), u64::from(number(12)));
        if &head[..8] != MAGIC || count == 0 {
            return Err(damaged());
        }
        // Reading through `take` never reserves more than the file really has.
        let mut names = Vec::new();
        from.by_ref().take(length).read_to_end(&mut names)?;
        let names = String::from_utf8(names).map_err(|_| damaged())?;
        let mut numbers = |count: u64| -> io::Result<Vec<u32>> {
            let mut numbers = Vec::new();
            let mut part = Vec::with_capacity(1 << 16);
            let mut left = count * 4;
            while left > 0 {
                part.clear();
                let read = from.by_ref().take(left.min(1 << 16)).read_to_end(&mut part)?;
                if read == 0 || read % 4 != 0 {
                    return Err(damaged());
                }
                numbers.extend(part.as_chunks::<4>().0.iter().map(|&chunk| u32::from_le_bytes(chunk)));
                left -= read as u64;
            }
            Ok(numbers)
        };
        let (starts, parents) = (numbers(count + 1)?, numbers(count)?);
        let sound = names.len() as u64 == length
            && starts.len() as u64 == count + 1
            && parents.len() as u64 == count
            && starts[0] == 0
            && starts[starts.len() - 1] as usize == names.len()
            && starts.is_sorted()
            && starts.iter().all(|&start| names.is_char_boundary(start as usize))
            && parents[0] == FOLDER
            && parents.iter().enumerate().skip(1).all(|(id, &parent)| {
                let above = (parent & !FOLDER) as usize;
                parent == DEAD || (above < id && (parents[above] & FOLDER != 0))
            });
        if !sound {
            return Err(damaged());
        }
        let dead = parents.iter().filter(|&&parent| parent == DEAD).count();
        let mut index = Self { names, starts, parents, dead };
        index.shrink();
        Ok(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Index {
        let mut index = Index::new("C:\\");
        let code = index.add(0, "Code", true).unwrap();
        index.add(code, "übung.txt", false).unwrap();
        index
    }

    #[test]
    fn saving_and_loading_gives_the_same_index() {
        let mut index = sample();
        index.remove(2);
        let mut bytes = Vec::new();
        index.save(&mut bytes).unwrap();
        let loaded = Index::load(&mut bytes.as_slice()).unwrap();
        assert_eq!((&loaded, loaded.len()), (&index, 1));
    }

    #[test]
    fn a_damaged_file_never_panics() {
        let mut bytes = Vec::new();
        sample().save(&mut bytes).unwrap();
        for end in 0..bytes.len() {
            assert!(Index::load(&mut &bytes[..end]).is_err(), "cut at {end}");
        }
        for at in 0..bytes.len() {
            for value in [0, 1, 0x7F, 0x80, 0xFF] {
                let mut bytes = bytes.clone();
                bytes[at] = value;
                if let Ok(index) = Index::load(&mut bytes.as_slice()) {
                    for id in 0..index.slots() as u32 {
                        if let Some(way) = index.ancestors(id) {
                            index.path(&way);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn another_drive_letter_changes_every_path() {
        let mut index = sample();
        assert!(index.set_root("E:\\"));
        assert_eq!(index.path(&index.ancestors(2).unwrap()), r"E:\Code\übung.txt");
    }

    #[test]
    fn nothing_is_found_below_a_removed_folder() {
        let mut index = sample();
        index.remove(1);
        assert_eq!(index.ancestors(2), None);
    }
}
