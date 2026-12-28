use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

/// A parsed query that can be matched against many names without allocating per name.
pub struct Query {
    pattern: Pattern,
    text: String,
}

impl Query {
    pub fn new(text: &str) -> Self {
        let text = text.trim();
        // `Pattern::new` takes the text literally, so `^` or `!` in a query are ordinary characters.
        Self {
            pattern: Pattern::new(text, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy),
            text: text.to_lowercase(),
        }
    }
}

pub struct Scorer {
    matcher: Matcher,
    buffer: Vec<char>,
}

impl Default for Scorer {
    fn default() -> Self {
        let mut config = Config::DEFAULT;
        config.prefer_prefix = true;
        Self { matcher: Matcher::new(config), buffer: Vec::new() }
    }
}

impl Scorer {
    /// Higher is better, `None` means no match. Between equal matches the shorter name wins.
    pub fn score(&mut self, query: &Query, name: &str) -> Option<i32> {
        let haystack = Utf32Str::new(name, &mut self.buffer);
        let length = haystack.len() as i32;
        let score = query.pattern.score(haystack, &mut self.matcher)? as i32;
        // "code" means Visual Studio Code rather than codex.
        let whole_word = name.split(|c: char| !c.is_alphanumeric()).any(|word| word.to_lowercase() == query.text);
        Some(score * 4 - length.min(60) + if whole_word { 80 } else { 0 })
    }

    /// Character positions in `name` that matched, sorted, for highlighting.
    pub fn positions(&mut self, query: &Query, name: &str) -> Vec<u32> {
        let mut positions = Vec::new();
        query.pattern.indices(Utf32Str::new(name, &mut self.buffer), &mut self.matcher, &mut positions);
        positions.sort_unstable();
        positions.dedup();
        positions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn best<'a>(query: &str, names: &[&'a str]) -> Option<&'a str> {
        let (query, mut scorer) = (Query::new(query), Scorer::default());
        names.iter().filter_map(|name| Some((scorer.score(&query, name)?, *name))).max().map(|(_, name)| name)
    }

    #[test]
    fn initials_find_the_app() {
        let names = ["Visual Studio Installer", "Visual Studio Code", "OBS Classic", "Services"];
        assert_eq!(best("vsc", &names), Some("Visual Studio Code"));
    }

    #[test]
    fn a_prefix_beats_letters_in_the_middle() {
        assert_eq!(best("spo", &["Transport Tool", "Spotify", "Aspose"]), Some("Spotify"));
    }

    #[test]
    fn a_whole_word_beats_a_prefix() {
        assert_eq!(best("code", &["codex-brain", "Visual Studio Code"]), Some("Visual Studio Code"));
    }

    #[test]
    fn the_shorter_name_wins_a_tie() {
        assert_eq!(best("word", &["Word Classic Edition", "Word"]), Some("Word"));
    }

    #[test]
    fn umlauts_are_optional() {
        assert_eq!(best("ubersicht", &["Übersicht"]), Some("Übersicht"));
    }

    #[test]
    fn other_names_do_not_match() {
        assert_eq!(best("xyz", &["Spotify", "Word"]), None);
    }

    #[test]
    fn positions_count_characters_not_bytes() {
        assert_eq!(Scorer::default().positions(&Query::new("fo"), "Öfi Go"), vec![1, 5]);
    }
}
