//! Shared bounded text prompt, independent of native file operations.
use crate::ui_components::{dialog_palette, readable_ink, CellBand};
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind},
    queue,
    style::{Print, ResetColor},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

const BUTTONS: &str = "[Cancel] [Clear] [Keys] [OK]";

fn prompt_fits(label: &str, width: usize, height: u16) -> bool {
    height >= 3 && width >= label.width().max(BUTTONS.len())
}

pub(crate) fn prompt(label: &str) -> io::Result<Option<String>> {
    let mut input = crate::line_edit::LineEdit::default();
    let mut standalone = false;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w.saturating_sub(1));
        if !prompt_fits(label, width, h) {
            return Err(io::Error::other("terminal too small for text prompt"));
        }
        let stacked = width < label.width() + BUTTONS.len() + 10;
        let buttons = (width >= BUTTONS.len()).then(|| width - BUTTONS.len());
        let field_width = if stacked {
            width
        } else {
            buttons.map_or(width, |start| start.saturating_sub(1))
        };
        let prefix = if stacked { 0 } else { label.width() + 1 };
        let available = field_width.saturating_sub(prefix);
        let field_row = h.saturating_sub(if stacked { 2 } else { 1 });
        let mut out = io::stdout().lock();
        if standalone {
            queue!(
                out,
                MoveTo(0, 0),
                Clear(ClearType::All),
                Print(super::clip(
                    "Text input | Up: Keys | Enter: OK | Esc: Cancel",
                    width
                ))
            )?;
        }
        if stacked {
            queue!(
                out,
                MoveTo(0, h - 3),
                Clear(ClearType::CurrentLine),
                Print(super::clip(label, width)),
                MoveTo(0, h - 1),
                Clear(ClearType::CurrentLine)
            )?;
        }
        let field = if stacked {
            input.display(available)
        } else {
            format!("{label} {}", input.display(available))
        };
        let (foreground, panel, selection, _) = dialog_palette();
        queue!(out, MoveTo(0, field_row), Clear(ClearType::CurrentLine))?;
        CellBand {
            x: 0,
            y: field_row,
            width: field_width as u16,
        }
        .paint(&mut out, &field, readable_ink(foreground, panel), panel)?;
        if let Some(start) = buttons {
            CellBand {
                x: start as u16,
                y: h.saturating_sub(1),
                width: BUTTONS.len() as u16,
            }
            .paint(
                &mut out,
                BUTTONS,
                readable_ink(foreground, selection),
                selection,
            )?;
        }
        queue!(out, ResetColor)?;
        out.flush()?;
        drop(out);
        let event = event::read()?;
        // Never submit text against a frame that has changed size.
        if terminal::size()? != (w, h) || matches!(event, Event::Resize(_, _)) {
            standalone = true;
            continue;
        }
        let k = match event {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => k,
            Event::Mouse(mouse)
                if h > 0
                    && (mouse.row == h - 1 || mouse.row == field_row)
                    && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE =>
            {
                if terminal::size()? != (w, h) {
                    standalone = true;
                    continue;
                }
                let column = usize::from(mouse.column);
                if mouse.row == field_row && (prefix..field_width).contains(&column) {
                    input.click(column - prefix, available);
                }
                if mouse.row != h - 1 {
                    continue;
                }
                if let Some(column) =
                    buttons.and_then(|start| mouse.column.checked_sub(start as u16))
                {
                    if crate::dialog_controls::hit(BUTTONS.len(), column, BUTTONS, "[Cancel]") {
                        return Ok(None);
                    }
                    if crate::dialog_controls::hit(BUTTONS.len(), column, BUTTONS, "[Keys]") {
                        if let Some(edit) = crate::mouse_keyboard::edit(&input, label, 4096)? {
                            input = edit;
                        }
                        // The keyboard repaints the terminal. Restore a clean prompt,
                        // and require an independent submission even for typed confirmations.
                        standalone = true;
                        continue;
                    }
                    if crate::dialog_controls::hit(BUTTONS.len(), column, BUTTONS, "[Clear]") {
                        input.clear();
                    }
                    if crate::dialog_controls::hit(BUTTONS.len(), column, BUTTONS, "[OK]") {
                        return Ok(Some(input.into_string()));
                    }
                }
                continue;
            }
            _ => continue,
        };
        if k.code == KeyCode::Esc
            || (k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c'))
        {
            return Ok(None);
        }
        match k.code {
            KeyCode::Up if k.kind == KeyEventKind::Press && k.modifiers == KeyModifiers::NONE => {
                if let Some(edit) = crate::mouse_keyboard::edit(&input, label, 4096)? {
                    input = edit;
                }
                standalone = true;
            }
            KeyCode::Enter
                if k.kind == KeyEventKind::Press && k.modifiers == KeyModifiers::NONE =>
            {
                return Ok(Some(input.into_string()))
            }
            _ => input.edit(k, 4096),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_requires_visible_label_field_and_buttons() {
        let label = "Type DELETE:";
        assert!(prompt_fits(label, BUTTONS.len(), 3));
        assert!(!prompt_fits(label, BUTTONS.len() - 1, 3));
        assert!(!prompt_fits(label, 120, 2));
        let long = "Original absolute path from inspected journal:";
        assert!(!prompt_fits(long, long.width() - 1, 26));
        assert!(prompt_fits(long, long.width(), 26));
        assert!(prompt_fits(
            "ก".repeat(BUTTONS.len()).as_str(),
            BUTTONS.len(),
            3
        ));
    }
}
