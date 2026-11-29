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
const FOOTER_BUTTONS: [(&str, u16); 4] = [
    ("[Apply]", 0),
    ("[Cancel]", 8),
    ("[Prev]", 17),
    ("[Next]", 24),
];

// Four footer buttons followed by all visible grid cells.
fn move_focus(focus: usize, code: KeyCode, columns: usize, visible: usize) -> usize {
    let end = visible + 3;
    match code {
        KeyCode::Left => focus.saturating_sub(1),
        KeyCode::Right => (focus + 1).min(end),
        KeyCode::Down if focus < 4 => (4 + focus).min(end),
        KeyCode::Down => (focus + columns).min(end),
        KeyCode::Up if focus < 4 => focus,
        KeyCode::Up if focus < 4 + columns => (focus - 4).min(3),
        KeyCode::Up => focus - columns,
        _ => focus,
    }
}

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
    let mut focus = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(1));
        let usable = width >= FOOTER.len() && h >= 6;
        let columns = (width / CELL).max(1);
        let capacity = usize::from(h.saturating_sub(3)).max(1) * columns;
        let keys = buttons(mode);
        let last = keys.len().saturating_sub(1) / capacity;
        page = page.min(last);
        let visible_count = (keys.len() - page * capacity).min(capacity);
        focus = focus.min(visible_count + 3);
        let title = if matches!(mode, Mode::Unicode) {
            format!("U+{hex} | Mouse keyboard | {label}")
        } else {
            format!("Mouse keyboard | {label} | Arrows select; Enter activates")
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
            if let Some((name, x)) = FOOTER_BUTTONS.get(focus) {
                queue!(
                    out,
                    MoveTo(*x, 2),
                    SetBackgroundColor(Color::Blue),
                    Print(name),
                    ResetColor
                )?;
            }
            let visible = keys.iter().skip(page * capacity).take(capacity);
            for (index, (name, _)) in visible.enumerate() {
                let padding = " ".repeat(CELL.saturating_sub(name.width()));
                queue!(
                    out,
                    MoveTo(
                        ((index % columns) * CELL) as u16,
                        (3 + index / columns) as u16
                    ),
                    SetBackgroundColor(if focus == index + 4 {
                        Color::Blue
                    } else {
                        Color::DarkGrey
                    }),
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
        let input_event = event::read()?;
        // Reject clicks and synthesized arrow activation from stale geometry.
        if terminal::size()? != (w, h) || matches!(input_event, Event::Resize(_, _)) {
            continue;
        }
        let event = match input_event {
            Event::Key(k)
                if usable
                    && k.modifiers == KeyModifiers::NONE
                    && matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat)
                    && matches!(
                        k.code,
                        KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down
                    ) =>
            {
                focus = move_focus(focus, k.code, columns, visible_count);
                continue;
            }
            Event::Key(k)
                if usable
                    && k.code == KeyCode::Enter
                    && k.modifiers == KeyModifiers::NONE
                    && k.kind == KeyEventKind::Press =>
            {
                let (column, row) = if let Some((_, x)) = FOOTER_BUTTONS.get(focus) {
                    (*x, 2)
                } else {
                    let index = focus - 4;
                    (
                        ((index % columns) * CELL) as u16,
                        (3 + index / columns) as u16,
                    )
                };
                Event::Mouse(crossterm::event::MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column,
                    row,
                    modifiers: KeyModifiers::NONE,
                })
            }
            other => other,
        };
        match event {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if k.code == KeyCode::Esc
                    || (k.code == KeyCode::Char('c') && k.modifiers == KeyModifiers::CONTROL)
                {
                    return Ok(None);
                }
                if k.code != KeyCode::Enter {
                    input.edit(k, limit);
                }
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
    fn arrow_focus_reaches_footer_and_every_grid_cell() {
        for columns in [1, 3, 13] {
            for visible in [1, 7, 39] {
                let mut focus = 0;
                for expected in 1..=visible + 3 {
                    focus = move_focus(focus, KeyCode::Right, columns, visible);
                    assert_eq!(focus, expected);
                }
                assert_eq!(move_focus(focus, KeyCode::Right, columns, visible), focus);
                for expected in (0..visible + 3).rev() {
                    focus = move_focus(focus, KeyCode::Left, columns, visible);
                    assert_eq!(focus, expected);
                }
            }
        }
        assert_eq!(move_focus(0, KeyCode::Down, 13, 39), 4);
        assert_eq!(move_focus(4, KeyCode::Down, 13, 39), 17);
        assert_eq!(move_focus(17, KeyCode::Up, 13, 39), 4);
        assert_eq!(move_focus(4, KeyCode::Up, 13, 39), 0);
        for (name, column) in FOOTER_BUTTONS {
            assert!(crate::dialog_controls::hit(
                FOOTER.len(),
                column,
                FOOTER,
                name
            ));
        }
    }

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
