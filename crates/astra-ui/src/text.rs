//! Text editing: a bounded buffer with a cursor, and word wrapping.

use heapless::String;

/// The buffer has no room for another character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Full;

/// Editable text of at most `N` bytes with a cursor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextBuffer<const N: usize> {
    text: String<N>,
    /// Byte index, always on a character boundary.
    cursor: usize,
}

impl<const N: usize> TextBuffer<N> {
    /// Creates an empty buffer.
    pub const fn new() -> Self {
        Self {
            text: String::new(),
            cursor: 0,
        }
    }

    /// The whole text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text before the cursor.
    pub fn before_cursor(&self) -> &str {
        &self.text[..self.cursor]
    }

    /// Whether there is no text.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Creates a buffer with the cursor behind the text.
    pub fn from_text(text: &str) -> Result<Self, Full> {
        Ok(Self {
            text: String::try_from(text).map_err(|_| Full)?,
            cursor: text.len(),
        })
    }

    /// Removes all text.
    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Inserts a character at the cursor and moves behind it.
    pub fn insert(&mut self, c: char) -> Result<(), Full> {
        self.text.insert(self.cursor, c).map_err(|_| Full)?;
        self.cursor += c.len_utf8();
        Ok(())
    }

    /// Deletes the character before the cursor.
    pub fn backspace(&mut self) {
        if self.left() {
            self.delete();
        }
    }

    /// Deletes the character after the cursor.
    pub fn delete(&mut self) {
        if self.cursor < self.text.len() {
            self.text.remove(self.cursor);
        }
    }

    /// Moves back by one character. Returns whether the cursor moved.
    pub fn left(&mut self) -> bool {
        let previous = self.before_cursor().chars().next_back();
        self.cursor -= previous.map_or(0, char::len_utf8);
        previous.is_some()
    }

    /// Moves forward by one character. Returns whether the cursor moved.
    pub fn right(&mut self) -> bool {
        let next = self.text[self.cursor..].chars().next();
        self.cursor += next.map_or(0, char::len_utf8);
        next.is_some()
    }

    /// Moves behind the last character.
    pub fn move_to_end(&mut self) {
        self.cursor = self.text.len();
    }

    /// Row and column of the cursor when wrapped to `columns`.
    pub fn position(&self, columns: usize) -> (usize, usize) {
        let mut position = (0, 0);
        for (row, line) in wrap(&self.text, columns).enumerate() {
            if line.start > self.cursor {
                break;
            }
            let before = &self.text[line.start..self.cursor.min(line.end)];
            position = (row, before.chars().count());
        }
        position
    }

    /// Moves to the previous wrapped line, or to the start on the first one.
    pub fn up(&mut self, columns: usize) {
        match self.position(columns) {
            (0, _) => self.cursor = 0,
            (row, column) => self.move_to(row - 1, column, columns),
        }
    }

    /// Moves to the next wrapped line, or to the end on the last one.
    pub fn down(&mut self, columns: usize) {
        let (row, column) = self.position(columns);
        self.move_to(row + 1, column, columns);
    }

    fn move_to(&mut self, row: usize, column: usize, columns: usize) {
        let mut lines = wrap(&self.text, columns).skip(row);
        let Some(line) = lines.next() else {
            self.cursor = self.text.len();
            return;
        };
        let text = &self.text[line.start..line.end];
        // The end of a soft-wrapped line is the start of the next one, so the
        // last place on such a line is before its last character.
        let soft = lines.next().is_some_and(|next| next.start == line.end);
        let last = text.chars().count() - usize::from(soft);
        let offset = text.char_indices().nth(column.min(last));
        self.cursor = line.start + offset.map_or(text.len(), |(i, _)| i);
    }
}

/// Byte range of one wrapped line, without its line break.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    /// Index of the first byte.
    pub start: usize,
    /// Index behind the last byte.
    pub end: usize,
}

/// Splits text into lines of at most `columns` characters.
///
/// Lines break after a space if possible and inside a word otherwise. One
/// space may hang over the edge. There is always at least one line, and a
/// final line break is followed by an empty line.
pub fn wrap(text: &str, columns: usize) -> impl Iterator<Item = Line> {
    let columns = columns.max(1);
    let mut next = Some(0);
    core::iter::from_fn(move || {
        let start = next?;
        let mut after_space = None;
        for (count, (offset, c)) in text[start..].char_indices().enumerate() {
            let index = start + offset;
            if c == '\n' {
                next = Some(index + 1);
                return Some(Line { start, end: index });
            }
            if c == ' ' {
                after_space = Some(index + 1);
            }
            if count == columns {
                let end = after_space.unwrap_or(index);
                next = Some(end);
                return Some(Line { start, end });
            }
        }
        next = None;
        let end = text.len();
        Some(Line { start, end })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> TextBuffer<64> {
        let mut buffer = TextBuffer::new();
        text.chars().for_each(|c| buffer.insert(c).unwrap());
        buffer
    }

    fn lines(text: &str, columns: usize) -> Vec<&str> {
        wrap(text, columns).map(|l| &text[l.start..l.end]).collect()
    }

    #[test]
    fn edits_at_the_cursor() {
        let mut b = buffer("ac");
        b.left();
        b.insert('b').unwrap();
        assert_eq!((b.text(), b.before_cursor()), ("abc", "ab"));
        b.backspace();
        b.delete();
        assert_eq!(b.text(), "a");
        b.delete();
        b.backspace();
        b.backspace();
        assert!(b.is_empty());
        assert!(!b.left() && !b.right());
    }

    #[test]
    fn handles_multi_byte_characters() {
        let mut b = buffer("жяé");
        b.left();
        b.backspace();
        assert_eq!((b.text(), b.before_cursor()), ("жé", "ж"));
        assert_eq!(b.position(1), (1, 0));
    }

    #[test]
    fn a_full_buffer_stays_unchanged() {
        let mut b = TextBuffer::<3>::new();
        "ab".chars().for_each(|c| b.insert(c).unwrap());
        assert_eq!(b.insert('ж'), Err(Full));
        assert_eq!((b.text(), b.before_cursor()), ("ab", "ab"));
    }

    #[test]
    fn wraps_at_words_and_line_breaks() {
        assert_eq!(lines("", 5), [""]);
        assert_eq!(lines("one two", 5), ["one ", "two"]);
        assert_eq!(lines("three four", 5), ["three ", "four"]);
        assert_eq!(lines("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(lines("a\n\nb\n", 5), ["a", "", "b", ""]);
        assert_eq!(lines("abc", 0), ["a", "b", "c"]);
    }

    #[test]
    fn cursor_position_follows_the_wrapping() {
        assert_eq!(buffer("one two").position(5), (1, 3));
        assert_eq!(buffer("one ").position(5), (0, 4));
        assert_eq!(buffer("a\n").position(5), (1, 0));
        assert_eq!(buffer("").position(5), (0, 0));
    }

    #[test]
    fn moves_between_lines() {
        let mut b = buffer("first\nab\nthird");
        b.up(10);
        assert_eq!(b.before_cursor(), "first\nab");
        b.up(10);
        assert_eq!(b.before_cursor(), "fi");
        b.up(10);
        assert_eq!(b.before_cursor(), "");
        (0..3).for_each(|_| b.down(10));
        assert_eq!(b.before_cursor(), b.text());
    }

    #[test]
    fn vertical_moves_change_the_row_by_one() {
        let text = "a long text  with words\nand abcdefghijklmnop breaks\n\nend";
        for columns in 1..12 {
            for start in 0..=text.len() {
                let mut b = buffer(text);
                (start..text.len()).for_each(|_| {
                    b.left();
                });
                let row = b.position(columns).0;
                let rows = wrap(text, columns).count();
                let mut up = b.clone();
                up.up(columns);
                assert_eq!(up.position(columns).0, row.saturating_sub(1));
                b.down(columns);
                assert_eq!(b.position(columns).0, (row + 1).min(rows - 1));
            }
        }
    }
}
