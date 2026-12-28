use std::path::Path;

/// Folders that are left out of the index, with everything below them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exclusions {
    names: Vec<String>,
    paths: Vec<String>,
}

impl Exclusions {
    /// An entry without a backslash is a folder name anywhere, one with a backslash is a full path.
    pub fn new<T: AsRef<str>>(entries: &[T]) -> Self {
        let mut exclusions = Self::default();
        for entry in entries {
            let entry = entry.as_ref().trim().replace('/', "\\").trim_end_matches('\\').to_lowercase();
            match entry.as_str() {
                "" => {}
                _ if entry.contains('\\') || entry.ends_with(':') => exclusions.paths.push(entry),
                _ => exclusions.names.push(entry),
            }
        }
        exclusions
    }

    /// Whether the folder `name` in `parent` is left out.
    pub fn leaves_out(&self, parent: &Path, name: &str) -> bool {
        let name = name.to_lowercase();
        self.names.contains(&name)
            || (!self.paths.is_empty() && {
                let path = parent.join(&name).to_string_lossy().to_lowercase();
                self.paths.contains(&path)
            })
    }

    /// Whether any folder on the way from `root` to `path` is left out.
    pub fn cover(&self, root: &Path, path: &Path) -> bool {
        let Ok(inside) = path.strip_prefix(root) else { return true };
        let mut parent = root.to_path_buf();
        for part in inside {
            if self.leaves_out(&parent, &part.to_string_lossy()) {
                return true;
            }
            parent.push(part);
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_anywhere_and_paths_only_there() {
        let exclusions = Exclusions::new(&["node_modules", r"C:\Windows\", " "]);
        let root = Path::new(r"C:\");
        for (path, covered) in [
            (r"C:\code\Node_Modules\left-pad", true),
            (r"C:\WINDOWS", true),
            (r"C:\code\Windows", false),
            (r"C:\node_modules_old", false),
            (r"C:\", false),
        ] {
            assert_eq!(exclusions.cover(root, Path::new(path)), covered, "{path}");
        }
    }
}
