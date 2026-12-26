//! One text being typed, with a cursor that moves inside it.
use super::terminal::Key;
use unicode_width::UnicodeWidthChar;

pub(super) struct Field {
    text: Vec<char>,
    /// Index of the character under the cursor, or the end of the text.
    cursor: usize,
}

impl Field {
    pub(super) fn new(text: &str) -> Self {
        let text = text.chars().collect::<Vec<_>>();
        Self {
            cursor: text.len(),
            text,
        }
    }

    pub(super) fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub(super) fn press(&mut self, key: &Key) {
        match key {
            Key::Text(letter) => self.insert(*letter),
            Key::Help => self.insert('?'),
            Key::Left => self.cursor = self.cursor.saturating_sub(1),
            Key::Right => self.cursor = (self.cursor + 1).min(self.text.len()),
            Key::Home => self.cursor = 0,
            Key::End => self.cursor = self.text.len(),
            Key::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.text.remove(self.cursor);
            }
            Key::Delete if self.cursor < self.text.len() => {
                self.text.remove(self.cursor);
            }
            Key::Clear => {
                self.text.clear();
                self.cursor = 0;
            }
            _ => {}
        }
    }

    fn insert(&mut self, letter: char) {
        self.text.insert(self.cursor, letter);
        self.cursor += 1;
    }

    /// The text on lines of the given width, with the line and column of the cursor.
    pub(super) fn lines(&self, columns: usize) -> (Vec<String>, (usize, usize)) {
        let mut lines = vec!["> ".to_owned()];
        let mut width = 2;
        let mut cursor = (0, 0);
        // The space after the text has a place for the cursor.
        for (index, letter) in self.text.iter().copied().chain([' ']).enumerate() {
            let letter = if letter.is_control() { '?' } else { letter };
            let size = letter.width().unwrap_or(1);
            if width + size > columns.max(1) {
                lines.push(String::new());
                width = 0;
            }
            if index == self.cursor {
                cursor = (lines.len() - 1, width);
            }
            if let Some(line) = lines.last_mut() {
                line.push(letter);
            }
            width += size;
        }
        (lines, cursor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_is_edited_where_the_cursor_is() {
        let mut field = Field::new("~/wrk");
        for key in [Key::Left, Key::Left, Key::Text('o')] {
            field.press(&key);
        }
        assert_eq!(field.text(), "~/work");
        for key in [Key::Home, Key::Left, Key::Delete, Key::Text('è')] {
            field.press(&key);
        }
        assert_eq!(field.text(), "è/work");
        for key in [Key::End, Key::Right, Key::Delete, Key::Backspace] {
            field.press(&key);
        }
        assert_eq!(field.text(), "è/wor");
        field.press(&Key::Clear);
        field.press(&Key::Backspace);
        field.press(&Key::Help);
        assert_eq!(field.text(), "?");
    }

    #[test]
    fn the_cursor_follows_long_and_wide_texts() {
        let mut field = Field::new("abcdef");
        assert_eq!(field.lines(20), (vec!["> abcdef ".into()], (0, 8)));
        assert_eq!(
            field.lines(5),
            (vec!["> abc".into(), "def ".into()], (1, 3))
        );
        // A full line leaves the cursor at the start of the next one.
        assert_eq!(field.lines(8).1, (1, 0));
        field.press(&Key::Home);
        assert_eq!(field.lines(5).1, (0, 2));
        assert_eq!(Field::new("日本").lines(5).1, (1, 2));
    }
}
