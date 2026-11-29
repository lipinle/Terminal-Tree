//! Bounded UTF-8 line editor shared by path and text dialogs.
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Default)]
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

    // Keep escaped characters intact when horizontally scrolling.
    fn visible_start(&self, width: usize) -> usize {
        let mut start = self.cursor;
        let mut used = 1;
        for (index, c) in self.text[..self.cursor].char_indices().rev() {
            let mut buf = [0; 4];
            let escaped =
                terminal_tree::display_name(std::ffi::OsStr::new(c.encode_utf8(&mut buf)));
            let cells = escaped.width();
            if used + cells > width {
                break;
            }
            used += cells;
            start = index;
        }
        start
    }

    pub fn click(&mut self, column: usize, width: usize) {
        if column >= width || width == 0 {
            return;
        }
        let start = self.visible_start(width);
        let mut x = 0;
        let mut target = self.text.len();
        for (offset, c) in self.text[start..].char_indices() {
            let index = start + offset;
            if index == self.cursor {
                if column == x {
                    target = index;
                    break;
                }
                x += 1;
            }
            let mut buf = [0; 4];
            let escaped =
                terminal_tree::display_name(std::ffi::OsStr::new(c.encode_utf8(&mut buf)));
            let cells = escaped.width();
            if column < x + cells {
                target = index;
                break;
            }
            x += cells;
        }
        self.cursor = target;
    }

    // Escape untrusted content, keep the cursor visible on narrow terminals.
    pub fn display(&self, width: usize) -> String {
        if width == 0 {
            return String::new();
        }
        let start = self.visible_start(width);
        let before =
            terminal_tree::display_name(std::ffi::OsStr::new(&self.text[start..self.cursor]));
        let after = terminal_tree::display_name(std::ffi::OsStr::new(&self.text[self.cursor..]));
        let marker = if self.cursor == self.text.len() {
            "_"
        } else {
            "│"
        };
        crate::clip(&format!("{before}{marker}{after}"), width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_use_visible_cells_and_utf8_boundaries() {
        let mut edit = LineEdit::new("abไทย".into());
        edit.click(2, 20);
        edit.edit(KeyEvent::new(KeyCode::Char('X'), KeyModifiers::NONE), 4096);
        assert_eq!(edit.as_str(), "abXไทย");
        let mut edit = LineEdit::new("abcdef".into());
        assert_eq!(edit.display(4), "def_");
        edit.click(0, 4);
        edit.edit(KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE), 4096);
        assert_eq!(edit.as_str(), "abcef");
    }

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
