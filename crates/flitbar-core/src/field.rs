/// A single line of text with a cursor and a selection. Positions are byte offsets on character boundaries.
#[derive(Debug, Default)]
pub struct TextField {
    text: String,
    cursor: usize,
    anchor: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    WordLeft,
    WordRight,
    Start,
    End,
}

impl TextField {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether the cursor is behind the last character and nothing is selected.
    pub fn at_end(&self) -> bool {
        self.cursor == self.text.len() && self.selected().is_empty()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn select_all(&mut self) {
        (self.anchor, self.cursor) = (0, self.text.len());
    }

    pub fn selected(&self) -> &str {
        let (start, end) = self.range();
        &self.text[start..end]
    }

    /// Replaces the selection. Control characters such as line breaks from the clipboard become spaces.
    pub fn insert(&mut self, text: &str) {
        let text: String =
            text.trim_matches(['\r', '\n']).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
        let (start, end) = self.range();
        self.text.replace_range(start..end, &text);
        self.cursor = start + text.len();
        self.anchor = self.cursor;
    }

    /// Deletes the selection, or everything between the cursor and where `to` leads.
    pub fn delete(&mut self, to: Move) {
        if self.anchor == self.cursor {
            self.go(to, true);
        }
        self.insert("");
    }

    pub fn go(&mut self, to: Move, select: bool) {
        let (start, end) = self.range();
        self.cursor = match to {
            Move::Left if !select && start != end => start,
            Move::Right if !select && start != end => end,
            Move::Left => self.text[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i),
            Move::Right => self.text[self.cursor..].chars().next().map_or(self.cursor, |c| self.cursor + c.len_utf8()),
            Move::WordLeft => {
                let before = self.text[..self.cursor].trim_end();
                before.char_indices().rfind(|(_, c)| c.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8())
            }
            Move::WordRight => {
                let after = &self.text[self.cursor..];
                let word = after.find(char::is_whitespace).unwrap_or(after.len());
                let gap = after[word..].len() - after[word..].trim_start().len();
                self.cursor + word + gap
            }
            Move::Start => 0,
            Move::End => self.text.len(),
        };
        if !select {
            self.anchor = self.cursor;
        }
    }

    /// Cursor and selection as UTF-16 offsets, which is what DirectWrite counts in.
    pub fn utf16(&self) -> (u32, (u32, u32)) {
        let units = |end: usize| self.text[..end].encode_utf16().count() as u32;
        let (start, end) = self.range();
        (units(self.cursor), (units(start), units(end)))
    }

    fn range(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(text: &str) -> TextField {
        let mut field = TextField::default();
        field.insert(text);
        field
    }

    #[test]
    fn typing_replaces_the_selection() {
        let mut field = field("hello");
        field.select_all();
        field.insert("ü");
        assert_eq!((field.text(), field.utf16()), ("ü", (1, (1, 1))));
    }

    #[test]
    fn deleting_respects_characters_and_words() {
        let mut field = field("open größe 🦀");
        field.delete(Move::Left);
        assert_eq!(field.text(), "open größe ");
        field.delete(Move::WordLeft);
        assert_eq!(field.text(), "open ");
        field.go(Move::Start, false);
        field.delete(Move::Left);
        field.delete(Move::Right);
        assert_eq!(field.text(), "pen ");
    }

    #[test]
    fn arrows_leave_a_selection_at_its_edge() {
        let mut field = field("ab cd");
        field.go(Move::WordLeft, true);
        assert_eq!(field.selected(), "cd");
        field.go(Move::Left, false);
        assert_eq!(field.utf16().0, 3);
        field.go(Move::Start, false);
        field.go(Move::WordRight, false);
        assert_eq!(field.utf16().0, 3);
    }

    #[test]
    fn pasted_lines_become_one() {
        assert_eq!(field("a\r\nb\tc\n").text(), "a  b c");
    }
}
