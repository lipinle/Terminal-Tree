//! Searchable action menu; labels are display text, never shell commands.
use crate::ui_components::{dialog_palette, readable_ink, CellBand};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind},
    queue,
    style::ResetColor,
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

fn action_visible(label: &str, width: usize, height: u16) -> bool {
    height >= 4 && !label.is_empty() && label.width() <= width
}

fn matches(label: &str, query: &str) -> bool {
    let label = label.to_ascii_lowercase();
    query.split_whitespace().all(|word| {
        let word = word.to_ascii_lowercase();
        if label.contains(&word) {
            return true;
        }
        let mut chars = label.chars();
        word.chars().all(|c| chars.by_ref().any(|x| x == c))
    })
}

fn edit_query(query: &mut String) -> io::Result<()> {
    let original = crate::line_edit::LineEdit::new(query.clone());
    if let Some(edit) = crate::mouse_keyboard::edit(&original, "Command search", 128)? {
        *query = edit.into_string();
    }
    Ok(())
}

pub fn choose(labels: &[String]) -> io::Result<Option<usize>> {
    const FOOTER: &str = "[Back] [Up] [Down] [Keys] | Up at top: Keys | Enter/Right run";
    let mut query = String::new();
    let mut selected = 0usize;
    let mut top = 0usize;
    loop {
        let needle = query.trim().to_ascii_lowercase();
        let direct = labels
            .iter()
            .any(|label| label.to_ascii_lowercase().contains(&needle));
        let rows: Vec<_> = labels
            .iter()
            .enumerate()
            .filter(|(_, label)| {
                if direct {
                    label.to_ascii_lowercase().contains(&needle)
                } else {
                    matches(label, &query)
                }
            })
            .collect();
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(1));
        let capacity = usize::from(h.saturating_sub(3)).max(1);
        crate::dialog_controls::viewport(&mut selected, &mut top, rows.len(), capacity);
        let mut out = io::stdout().lock();
        queue!(out, ResetColor, MoveTo(0, 0), Clear(ClearType::All))?;
        let (foreground, panel, selection, _) = dialog_palette();
        CellBand {
            x: 0,
            y: 0,
            width: w.saturating_sub(1),
        }
        .paint(
            &mut out,
            "Command Palette | Type to search",
            readable_ink(foreground, selection),
            selection,
        )?;
        if h >= 2 {
            let safe = terminal_tree::display_name(std::ffi::OsStr::new(&query));
            CellBand {
                x: 0,
                y: 1,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                &format!("Search: {safe} | {} actions", rows.len()),
                readable_ink(foreground, panel),
                panel,
            )?;
        }
        if h >= 4 {
            for (row, (_, label)) in rows.iter().skip(top).take(capacity).enumerate() {
                let background = if top + row == selected {
                    selection
                } else {
                    panel
                };
                CellBand {
                    x: 0,
                    y: row as u16 + 2,
                    width: w.saturating_sub(1),
                }
                .paint(
                    &mut out,
                    label,
                    readable_ink(foreground, background),
                    background,
                )?;
            }
            if rows.is_empty() {
                CellBand {
                    x: 0,
                    y: 2,
                    width: w.saturating_sub(1),
                }
                .paint(&mut out, "No matching actions", foreground, panel)?;
            }
            CellBand {
                x: 0,
                y: h - 1,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                FOOTER,
                readable_ink(foreground, selection),
                selection,
            )?;
        }
        queue!(out, ResetColor)?;
        out.flush()?;
        drop(out);
        let input = event::read()?;
        // Discard both keyboard and pointer input against stale geometry.
        if terminal::size()? != (w, h) || matches!(input, Event::Resize(_, _)) {
            continue;
        }
        match input {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if matches!(k.code, KeyCode::Esc | KeyCode::Left)
                    || (k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL))
                {
                    return Ok(None);
                }
                match k.code {
                    KeyCode::Enter | KeyCode::Right
                        if k.kind == KeyEventKind::Press && k.modifiers == KeyModifiers::NONE =>
                    {
                        if let Some((index, label)) = rows.get(selected) {
                            if action_visible(label, width, h) {
                                return Ok(Some(*index));
                            }
                        }
                    }
                    KeyCode::Up
                        if selected == 0
                            && k.kind == KeyEventKind::Press
                            && k.modifiers == KeyModifiers::NONE =>
                    {
                        edit_query(&mut query)?;
                        selected = 0;
                        top = 0;
                    }
                    code @ (KeyCode::Up
                    | KeyCode::Down
                    | KeyCode::PageUp
                    | KeyCode::PageDown
                    | KeyCode::Home
                    | KeyCode::End) => {
                        selected =
                            crate::dialog_controls::navigate(selected, rows.len(), capacity, code);
                    }
                    KeyCode::Backspace => {
                        query.pop();
                        selected = 0;
                        top = 0;
                    }
                    KeyCode::Char('a') if k.modifiers == KeyModifiers::CONTROL => {
                        query.clear();
                        selected = 0;
                        top = 0;
                    }
                    KeyCode::Char(c)
                        if !c.is_control()
                            && !k
                                .modifiers
                                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                            && query.len() + c.len_utf8() <= 128 =>
                    {
                        query.push(c);
                        selected = 0;
                        top = 0;
                    }
                    _ => (),
                }
            }
            Event::Mouse(mouse) => match mouse.kind {
                MouseEventKind::ScrollUp => selected = selected.saturating_sub(1),
                MouseEventKind::ScrollDown => {
                    selected = (selected + 1).min(rows.len().saturating_sub(1))
                }
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 4 && mouse.row == h - 1 && mouse.modifiers == KeyModifiers::NONE =>
                {
                    if crate::dialog_controls::hit(width, mouse.column, FOOTER, "[Back]") {
                        return Ok(None);
                    }
                    if crate::dialog_controls::hit(width, mouse.column, FOOTER, "[Keys]") {
                        edit_query(&mut query)?;
                        selected = 0;
                        top = 0;
                        continue;
                    }
                    if crate::dialog_controls::hit(width, mouse.column, FOOTER, "[Up]") {
                        selected = selected.saturating_sub(capacity);
                    } else if crate::dialog_controls::hit(width, mouse.column, FOOTER, "[Down]") {
                        selected = (selected + capacity).min(rows.len().saturating_sub(1));
                    }
                }
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 4
                        && mouse.row >= 2
                        && mouse.row < h - 1
                        && mouse.modifiers == KeyModifiers::NONE
                        && usize::from(mouse.column) < width =>
                {
                    if let Some((index, label)) = rows.get(top + usize::from(mouse.row - 2)) {
                        if action_visible(label, width, h) {
                            return Ok(Some(*index));
                        }
                    }
                }
                _ => (),
            },
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn activation_requires_complete_visible_action() {
        assert!(action_visible("Edit / Copy", 11, 4));
        assert!(!action_visible("Edit / Copy", 10, 4));
        assert!(!action_visible("Edit / Copy", 80, 3));
        assert!(!action_visible("", 80, 24));
        assert!(action_visible("界", 2, 4));
        assert!(!action_visible("界", 1, 4));
    }

    #[test]
    fn search_matches_words_and_subsequences() {
        assert!(matches("View / Toggle live preview", "live prev"));
        assert!(matches("Settings / Preferences", "stng"));
        assert!(!matches("Edit / Copy", "delete"));
        assert!(matches("Go / Bookmarks", ""));
    }
}
