//! Optional mouse keyboard for bounded text fields, never raw shell input.
use crate::line_edit::LineEdit;
use crossterm::{
    cursor::MoveTo,
    event::{
        self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
    },
    queue,
    style::{Color, Print, ResetColor, SetBackgroundColor},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

const FOOTER: &str = "[Apply] [Cancel] [Prev] [Next]";
const CELL: usize = 9;

#[derive(Clone, Copy)]
enum Mode {
    Lower,
    Upper,
    Symbols,
    Thai,
    Unicode,
}

#[derive(Clone, Copy)]
enum Action {
    Mode(Mode),
    Key(KeyCode),
    Clear,
    Hex(char),
    HexBack,
    Insert,
}

fn buttons(mode: Mode) -> Vec<(String, Action)> {
    let mut keys = [
        ("[abc]", Action::Mode(Mode::Lower)),
        ("[ABC]", Action::Mode(Mode::Upper)),
        ("[123]", Action::Mode(Mode::Symbols)),
        ("[Thai]", Action::Mode(Mode::Thai)),
        ("[Left]", Action::Key(KeyCode::Left)),
        ("[Right]", Action::Key(KeyCode::Right)),
        ("[Home]", Action::Key(KeyCode::Home)),
        ("[End]", Action::Key(KeyCode::End)),
        ("[Bksp]", Action::Key(KeyCode::Backspace)),
        ("[Del]", Action::Key(KeyCode::Delete)),
        ("[Clear]", Action::Clear),
        ("[Space]", Action::Key(KeyCode::Char(' '))),
        ("[U+]", Action::Mode(Mode::Unicode)),
    ]
    .into_iter()
    .map(|(name, action)| (name.to_owned(), action))
    .collect::<Vec<_>>();
    if matches!(mode, Mode::Unicode) {
        keys.extend(
            "0123456789ABCDEF"
                .chars()
                .map(|c| (format!("[{c}]"), Action::Hex(c))),
        );
        keys.push(("[HexDel]".into(), Action::HexBack));
        keys.push(("[Insert]".into(), Action::Insert));
        return keys;
    }
    let chars: Vec<char> = match mode {
        Mode::Lower => ('a'..='z').collect(),
        Mode::Upper => ('A'..='Z').collect(),
        Mode::Symbols => ('!'..='~').filter(|c| !c.is_ascii_alphabetic()).collect(),
        Mode::Thai => (0x0e01..=0x0e3a)
            .chain(0x0e3f..=0x0e5b)
            .filter_map(char::from_u32)
            .collect(),
        Mode::Unicode => Vec::new(),
    };
    keys.extend(chars.into_iter().map(|c| {
        let label = if unicode_width::UnicodeWidthChar::width(c) == Some(0) {
            format!("[◌{c}]")
        } else {
            format!("[{c}]")
        };
        (label, Action::Key(KeyCode::Char(c)))
    }));
    keys
}

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn unicode_scalar(hex: &str) -> Option<char> {
    u32::from_str_radix(hex, 16)
        .ok()
        .and_then(char::from_u32)
        .filter(|c| !c.is_control())
}

// The original input is unchanged on cancel. Apply only returns text;
// it never emits an Enter event to the parent or executes a command.
pub fn edit(original: &LineEdit, label: &str, limit: usize) -> io::Result<Option<LineEdit>> {
    let mut input = original.clone();
    let mut mode = Mode::Lower;
    let mut hex = String::new();
    let mut page = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(1));
        let usable = width >= FOOTER.len() && h >= 6;
        let columns = (width / CELL).max(1);
        let capacity = usize::from(h.saturating_sub(3)).max(1) * columns;
        let keys = buttons(mode);
        let last = keys.len().saturating_sub(1) / capacity;
        page = page.min(last);
        let title = if matches!(mode, Mode::Unicode) {
            format!("U+{hex} | Mouse keyboard | {label}")
        } else {
            format!("Mouse keyboard | {label}")
        };
        let mut out = io::stdout().lock();
        queue!(
            out,
            ResetColor,
            MoveTo(0, 0),
            Clear(ClearType::All),
            Print(crate::clip(&title, width))
        )?;
        if h >= 2 {
            queue!(out, MoveTo(0, 1), Print(input.display(width)))?;
        }
        if usable {
            let footer = format!("{FOOTER} | {}/{}", page + 1, last + 1);
            queue!(out, MoveTo(0, 2), Print(crate::clip(&footer, width)))?;
            let visible = keys.iter().skip(page * capacity).take(capacity);
            for (index, (name, _)) in visible.enumerate() {
                let padding = " ".repeat(CELL.saturating_sub(name.width()));
                queue!(
                    out,
                    MoveTo(
                        ((index % columns) * CELL) as u16,
                        (3 + index / columns) as u16
                    ),
                    SetBackgroundColor(Color::DarkGrey),
                    Print(name),
                    Print(padding),
                    ResetColor
                )?;
            }
        } else if h >= 3 {
            queue!(
                out,
                MoveTo(0, 2),
                Print(crate::clip("[Cancel] Resize terminal", width))
            )?;
        }
        out.flush()?;
        drop(out);
        match event::read()? {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if k.code == KeyCode::Esc
                    || (k.code == KeyCode::Char('c') && k.modifiers == KeyModifiers::CONTROL)
                {
                    return Ok(None);
                }
                if k.code == KeyCode::Enter && k.kind == KeyEventKind::Press {
                    return Ok(Some(input));
                }
                input.edit(k, limit);
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE =>
            {
                if mouse.row == 2 && h >= 3 {
                    let footer = if usable { FOOTER } else { "[Cancel]" };
                    let hit = |name| crate::dialog_controls::hit(width, mouse.column, footer, name);
                    if hit("[Cancel]") {
                        return Ok(None);
                    }
                    if usable && hit("[Apply]") {
                        return Ok(Some(input));
                    }
                    if usable && hit("[Prev]") {
                        page = page.saturating_sub(1);
                    } else if usable && hit("[Next]") {
                        page = (page + 1).min(last);
                    }
                } else if mouse.row == 1 && h >= 2 {
                    input.click(usize::from(mouse.column), width);
                } else if usable && mouse.row >= 3 && mouse.row < h {
                    let column = usize::from(mouse.column);
                    if column >= columns * CELL {
                        continue;
                    }
                    let offset = usize::from(mouse.row - 3) * columns + column / CELL;
                    let index = page * capacity + offset;
                    if let Some((_, action)) = keys.get(index) {
                        match *action {
                            Action::Mode(next) => {
                                mode = next;
                                page = 0;
                                hex.clear();
                            }
                            Action::Key(code) => input.edit(key(code), limit),
                            Action::Clear => input.clear(),
                            Action::Hex(c) if hex.len() < 6 => hex.push(c),
                            Action::HexBack => {
                                hex.pop();
                            }
                            Action::Insert => {
                                if let Some(c) = unicode_scalar(&hex) {
                                    input.edit(key(KeyCode::Char(c)), limit);
                                    hex.clear();
                                }
                            }
                            Action::Hex(_) => (),
                        }
                    }
                }
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::ScrollDown => {
                page = (page + 1).min(last);
            }
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::ScrollUp => {
                page = page.saturating_sub(1);
            }
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyboards_cover_latin_thai_punctuation_and_valid_scalars() {
        let contains = |mode, c| {
            let keys = buttons(mode);
            keys.iter().any(
                |(_, action)| matches!(action, Action::Key(KeyCode::Char(value)) if *value == c),
            )
        };
        assert!(contains(Mode::Lower, 'a'));
        assert!(contains(Mode::Upper, 'Z'));
        assert!(contains(Mode::Symbols, '/'));
        assert!(contains(Mode::Thai, 'ก'));
        assert!(contains(Mode::Thai, '่'));
        assert_eq!(unicode_scalar("1F642"), Some('🙂'));
        assert_eq!(unicode_scalar("D800"), None);
        assert_eq!(unicode_scalar("1B"), None);
        assert_eq!(unicode_scalar("110000"), None);
        for mode in [
            Mode::Lower,
            Mode::Upper,
            Mode::Symbols,
            Mode::Thai,
            Mode::Unicode,
        ] {
            assert!(buttons(mode).iter().all(|(name, _)| name.width() <= CELL));
        }
    }
}
