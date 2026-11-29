//! Bounded UTF-8 line editor shared by path and text dialogs.
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthStr;

#[derive(Default)]
pub struct LineEdit {
    text: String,
    cursor: usize,
}

impl LineEdit {
    pub fn new(text: String) -> Self {
        let cursor = text.len();
        Self { text, cursor }
    }

    pub fn as_str(&self) -> &str {
        &self.text
    }

    #[cfg(feature = "native-ops")]
    pub fn into_string(self) -> String {
        self.text
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    fn previous(&self) -> usize {
        self.text[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(index, _)| index)
    }

    fn next(&self) -> usize {
        self.text[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    pub fn edit(&mut self, key: KeyEvent, limit: usize) {
        if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('a') {
            self.clear();
            return;
        }
        if key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            return;
        }
        match key.code {
            KeyCode::Left => self.cursor = self.previous(),
            KeyCode::Right => self.cursor = self.next(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.text.len(),
            KeyCode::Backspace => {
                let previous = self.previous();
                self.text.drain(previous..self.cursor);
                self.cursor = previous;
            }
            KeyCode::Delete => {
                let next = self.next();
                self.text.drain(self.cursor..next);
            }
            KeyCode::Char(c) if !c.is_control() && self.text.len() + c.len_utf8() <= limit => {
                self.text.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => (),
        }
    }

    // Escape untrusted content, keep the cursor visible on narrow terminals.
    pub fn display(&self, width: usize) -> String {
        if width == 0 {
            return String::new();
        }
        let before = terminal_tree::display_name(std::ffi::OsStr::new(&self.text[..self.cursor]));
        let after = terminal_tree::display_name(std::ffi::OsStr::new(&self.text[self.cursor..]));
        let mut start = 0;
        let mut cells = before.width();
        for (index, c) in before.char_indices() {
            if cells < width {
                break;
            }
            start = index + c.len_utf8();
            cells = cells.saturating_sub(unicode_width::UnicodeWidthChar::width(c).unwrap_or(0));
        }
        let marker = if self.cursor == self.text.len() {
            "_"
        } else {
            "│"
        };
        crate::clip(&format!("{}{marker}{after}", &before[start..]), width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing_preserves_utf8_and_respects_limit() {
        let mut edit = LineEdit::new("aไทยz".into());
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        edit.edit(key(KeyCode::Left), 4096);
        edit.edit(key(KeyCode::Backspace), 4096);
        edit.edit(key(KeyCode::Char('X')), 4096);
        assert_eq!(edit.as_str(), "aไทXz");
        edit.edit(key(KeyCode::Home), 4096);
        edit.edit(key(KeyCode::Delete), 4096);
        assert_eq!(edit.as_str(), "ไทXz");
        edit.edit(key(KeyCode::Char('!')), 1);
        assert_eq!(edit.as_str(), "ไทXz");
        edit.edit(key(KeyCode::End), 4096);
        assert!(edit.display(4).ends_with('_'));
        assert!(edit.display(4).width() <= 4);
        edit.clear();
        assert_eq!(edit.as_str(), "");
    }
}
