use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::Index;

/// Fewer characters would match almost everything.
const SHORTEST: usize = 2;
/// The most `place` can add to a score.
const BEST_PLACE: i32 = 130;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub path: String,
    pub folder: bool,
    pub score: i32,
}

/// The words of a search. One has to be in the name, the others may be in a folder above it.
#[derive(Clone, Debug)]
pub struct FileQuery {
    whole: String,
    words: Vec<String>,
    /// In lower case, with a trailing backslash. Files of the user come first.
    home: String,
}

impl FileQuery {
    pub fn new(text: &str, home: &str) -> Option<Self> {
        // People used to other searches write `*.pdf`.
        let whole = text.replace('*', " ").trim().to_lowercase();
        let words: Vec<String> = whole.split_whitespace().map(str::to_owned).collect();
        let long_enough = words.iter().any(|word| word.chars().count() >= SHORTEST);
        long_enough.then(|| Self { whole, words, home: format!("{}\\", home.trim_end_matches('\\').to_lowercase()) })
    }

    /// Whether a name can be a result, to filter old results while new ones are on their way.
    pub fn may_match(&self, path: &str) -> bool {
        let path = path.to_lowercase();
        self.words.iter().all(|word| path.contains(word.as_str()))
    }
}

/// Position of `needle`, which is in lower case, ignoring case.
fn find(name: &str, needle: &str) -> Option<usize> {
    if !name.is_ascii() {
        return name.to_lowercase().find(needle);
    }
    let (name, needle) = (name.as_bytes(), needle.as_bytes());
    let (&first, rest) = needle.split_first()?;
    let last = name.len().checked_sub(needle.len())?;
    (0..=last).find(|&at| {
        name[at].to_ascii_lowercase() == first && name[at + 1..at + needle.len()].eq_ignore_ascii_case(rest)
    })
}

/// How well one word fits a name.
fn fit(name: &str, needle: &str) -> Option<i32> {
    let at = find(name, needle)?;
    let stem = name.rfind('.').filter(|&dot| dot > 0).unwrap_or(name.len());
    let kind = if at == 0 && needle.len() == name.len() {
        1000
    } else if at == 0 && needle.len() == stem {
        900
    } else if at == 0 {
        700
    } else if name.as_bytes().get(at - 1).is_some_and(|byte| !byte.is_ascii_alphanumeric()) {
        500
    } else {
        300
    };
    Some(kind - (name.len().abs_diff(needle.len())).min(100) as i32)
}

impl Index {
    /// The best results, best first.
    pub fn search(&self, query: &FileQuery, limit: usize) -> Vec<Hit> {
        let threads = if self.slots() < 50_000 { 1 } else { 4 };
        let part = self.slots().div_ceil(threads);
        let mut found: Vec<(i32, u32)> = std::thread::scope(|scope| {
            let workers: Vec<_> = (1..threads)
                .map(|n| scope.spawn(move || self.search_part(query, limit, n * part, (n + 1) * part)))
                .collect();
            let mut found = self.search_part(query, limit, 1, part);
            found.extend(workers.into_iter().flat_map(|worker| worker.join().unwrap_or_default()));
            found
        });
        found.sort_by_key(|&(score, id)| (Reverse(score), id));
        found.truncate(limit);
        let hits = found.into_iter().filter_map(|(score, id)| {
            Some(Hit { path: self.path(&self.ancestors(id)?), folder: self.is_folder(id), score })
        });
        hits.collect()
    }

    fn search_part(&self, query: &FileQuery, limit: usize, from: usize, to: usize) -> Vec<(i32, u32)> {
        let mut best: BinaryHeap<Reverse<(i32, Reverse<u32>)>> = BinaryHeap::with_capacity(limit + 1);
        for id in from as u32..to.min(self.slots()) as u32 {
            let name = self.name(id);
            let whole = fit(name, &query.whole);
            // The cheap part first: most names stop here.
            let score = match whole {
                Some(score) => score,
                None if query.words.len() == 1 => continue,
                None => match query.words.iter().filter_map(|word| fit(name, word)).max() {
                    Some(score) => score - 150,
                    None => continue,
                },
            };
            let worst = if best.len() < limit { i32::MIN } else { best.peek().map_or(i32::MIN, |worst| worst.0.0) };
            if self.is_dead(id) || score + BEST_PLACE <= worst {
                continue;
            }
            let Some(way) = self.ancestors(id) else { continue };
            let elsewhere = |word: &String| way.iter().any(|&id| find(self.name(id), word).is_some());
            if whole.is_none() && !query.words.iter().all(elsewhere) {
                continue;
            }
            let score = score + self.place(id, &way, &query.home);
            if score > worst {
                best.push(Reverse((score, Reverse(id))));
                if best.len() > limit {
                    best.pop();
                }
            }
        }
        best.into_iter().map(|Reverse((score, Reverse(id)))| (score, id)).collect()
    }

    /// Where something is says a lot about whether anyone looks for it.
    fn place(&self, id: u32, way: &[u32], home: &str) -> i32 {
        let mut score = if self.is_folder(id) { 30 } else { 0 };
        let path = self.path(way).to_lowercase();
        if path.starts_with(home) {
            score += 100;
        }
        let above = &way[1..];
        if above.iter().any(|&id| self.name(id).starts_with('.')) {
            score -= 150;
        }
        if above.last().is_some_and(|&top| {
            let top = self.name(top).to_lowercase();
            top.starts_with("program") || top == "windows"
        }) {
            score -= 200;
        }
        score - 8 * above.len().min(12) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(paths: &[&str]) -> Index {
        let mut index = Index::new("C:\\");
        for path in paths {
            let mut parent = 0;
            let parts: Vec<String> = path.split('\\').map(str::to_owned).collect();
            for (at, part) in parts.iter().enumerate() {
                let known = index.folder(&parts[..=at], &mut Default::default());
                parent = known.unwrap_or_else(|| index.add(parent, part, at + 1 < parts.len()).unwrap());
            }
        }
        index
    }

    fn search(index: &Index, text: &str) -> Vec<String> {
        let Some(query) = FileQuery::new(text, r"C:\Users\me") else { return Vec::new() };
        index.search(&query, 5).into_iter().map(|hit| hit.path).collect()
    }

    #[test]
    fn a_name_is_found_whatever_its_case() {
        let index = index(&[r"Users\me\Rechnung März.PDF", r"Users\me\ÜBUNG.txt"]);
        assert_eq!(search(&index, "rechnung"), [r"C:\Users\me\Rechnung März.PDF"]);
        assert_eq!(search(&index, "MÄRZ"), [r"C:\Users\me\Rechnung März.PDF"]);
        assert_eq!(search(&index, "übung"), [r"C:\Users\me\ÜBUNG.txt"]);
        assert_eq!(search(&index, "*.pdf"), [r"C:\Users\me\Rechnung März.PDF"]);
    }

    #[test]
    fn words_may_name_a_folder_above() {
        let index = index(&[r"code\flitbar\README.md", r"code\other\README.md"]);
        assert_eq!(search(&index, "flitbar readme"), [r"C:\code\flitbar\README.md"]);
        assert!(search(&index, "flitbar license").is_empty());
    }

    #[test]
    fn the_file_of_the_user_beats_the_one_of_a_program() {
        let index = index(&[r"Program Files\Tool\notes.txt", r"Users\me\Documents\notes.txt", r"x\my notes old.txt"]);
        assert_eq!(search(&index, "notes")[0], r"C:\Users\me\Documents\notes.txt");
    }

    #[test]
    fn a_single_letter_finds_nothing() {
        assert!(search(&index(&["a.txt"]), "a").is_empty());
        assert!(search(&index(&["a.txt"]), " * ").is_empty());
    }

    #[test]
    fn several_threads_find_the_same_as_one() {
        let mut index = Index::new("C:\\");
        for number in 0..60_000 {
            index.add(0, &format!("file {number}.txt"), false).unwrap();
        }
        assert_eq!(search(&index, "file 59999"), [r"C:\file 59999.txt"]);
        let query = FileQuery::new("file", "").unwrap();
        assert_eq!(index.search(&query, 5), index.search(&query, 50)[..5]);
    }
}
