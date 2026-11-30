//! Responsive settings pages, shared by preferences and integrations.
use crate::dialog_controls::{choice_visible, hit, navigate, plain_click, viewport};
use crate::ui_components::CellBand;
use crossterm::{
    cursor::MoveTo,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers, MouseEventKind},
    queue,
    style::{Attribute, Color, Print, ResetColor, SetAttribute},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

const FOOTER: &str = "[Back] [Up] [Down] | Enter/Right select";

#[derive(Debug, PartialEq, Eq)]
struct Layout {
    width: usize,
    height: u16,
    list_width: usize,
    capacity: usize,
    detail: Option<(usize, usize, usize)>,
}

impl Layout {
    fn new(width: usize, height: u16, count: usize, longest: usize) -> Self {
        let capacity = usize::from(height.saturating_sub(2));
        let side = width >= 90 && longest.max(36) + 34 <= width;
        let list_width = if side { longest.max(36) + 2 } else { width };
        let detail = if side {
            Some((list_width + 2, 1, capacity))
        } else if capacity >= count + 4 {
            Some((0, count + 2, capacity - count - 1))
        } else {
            None
        };
        Self {
            width,
            height,
            list_width,
            capacity,
            detail,
        }
    }

    fn row(&self, column: u16, row: u16, top: usize, count: usize) -> Option<usize> {
        let item = CellBand {
            x: 0,
            y: row,
            width: self.list_width as u16,
        };
        if row == 0 || usize::from(row) > self.capacity || !item.contains(column, row) {
            return None;
        }
        let index = top + usize::from(row - 1);
        (index < count).then_some(index)
    }

    fn can_select(&self, label: &str) -> bool {
        choice_visible(label, self.list_width, self.height, true)
    }
}

// Only split known setting values. Arbitrary paths, command labels and the
// integrations status table retain their original text and action semantics.
fn setting_columns(label: &str, width: usize) -> Option<(&str, &str, u16)> {
    let (name, value) = label.rsplit_once(": ")?;
    if !matches!(
        value,
        "Enabled" | "Disabled" | "Tree" | "Grid" | "List" | "1" | "2" | "3"
    ) {
        return None;
    }
    let column = width.checked_sub(10)?;
    (name.width() + 2 <= column && value.width() <= 10)
        .then_some((name, value, column as u16))
}

pub fn status(value: bool) -> &'static str {
    if value {
        "Enabled"
    } else {
        "Disabled"
    }
}

/// Preferences that are changed in memory remain separate from explicit save.
pub fn choose(
    title: &str,
    labels: &[String],
    descriptions: &[&str],
    selected: &mut usize,
) -> io::Result<Option<usize>> {
    choose_with_details(title, labels, descriptions, selected, &[], None)
}

pub fn choose_with_details(
    title: &str,
    labels: &[String],
    descriptions: &[&str],
    selected: &mut usize,
    extra: &[String],
    help: Option<usize>,
) -> io::Result<Option<usize>> {
    if labels.is_empty() {
        return Ok(None);
    }
    let longest = labels.iter().map(|s| s.width()).max().unwrap_or(0);
    let mut top = 0;
    loop {
        let (w, h) = terminal::size()?;
        let l = Layout::new(usize::from(w.saturating_sub(1)), h, labels.len(), longest);
        viewport(selected, &mut top, labels.len(), l.capacity);
        let mut out = io::stdout().lock();
        queue!(
            out,
            ResetColor,
            Clear(ClearType::All),
            SetAttribute(Attribute::Bold)
        )?;
        let header = Color::Rgb {
            r: 31,
            g: 53,
            b: 79,
        };
        CellBand {
            x: 0,
            y: 0,
            width: l.width as u16,
        }
        .paint(&mut out, title, Color::White, header)?;
        queue!(out, ResetColor)?;
        for (index, label) in labels.iter().enumerate().skip(top).take(l.capacity) {
            let row = (index - top + 1) as u16;
            let background = if index == *selected {
                Color::Rgb {
                    r: 31,
                    g: 74,
                    b: 122,
                }
            } else {
                Color::Rgb {
                    r: 30,
                    g: 32,
                    b: 35,
                }
            };
            let band = CellBand {
                x: 0,
                y: row,
                width: l.list_width as u16,
            };
            if let Some((name, value, column)) = setting_columns(label, l.list_width) {
                band.paint(&mut out, name, Color::White, background)?;
                let ink = match value {
                    "Enabled" => Color::Green,
                    "Disabled" => Color::Grey,
                    _ => Color::White,
                };
                CellBand {
                    x: column,
                    y: row,
                    width: band.width - column,
                }
                .paint(&mut out, value, ink, background)?;
            } else {
                band.paint(&mut out, label, Color::White, background)?;
            }
            queue!(out, ResetColor)?;
        }
        if let Some((x, y, rows)) = l.detail {
            let width = l.width.saturating_sub(x);
            let name = labels[*selected]
                .split(" | ")
                .next()
                .unwrap_or("")
                .trim_end();
            let mut lines = crate::help::wrap(&format!("Selected: {name}"), width.max(1));
            if let Some(description) = descriptions.get(*selected) {
                lines.push(String::new());
                lines.extend(crate::help::wrap(description, width.max(1)));
            }
            for entry in extra {
                lines.extend(crate::help::wrap(entry, width.max(1)));
            }
            if x > 0 {
                queue!(
                    out,
                    MoveTo(x as u16, 0),
                    SetAttribute(Attribute::Bold),
                    Print(crate::clip("Details", width)),
                    SetAttribute(Attribute::Reset)
                )?;
                for row in 1..=l.capacity {
                    queue!(out, MoveTo((x - 2) as u16, row as u16), Print("│"))?;
                }
            }
            for (index, line) in lines.iter().take(rows).enumerate() {
                queue!(out, MoveTo(x as u16, (y + index) as u16))?;
                if index == 0 {
                    queue!(out, SetAttribute(Attribute::Bold))?;
                }
                queue!(
                    out,
                    Print(crate::clip(line, width)),
                    SetAttribute(Attribute::Reset)
                )?;
            }
        }
        if h > 1 {
            let footer = if !l.can_select(&labels[*selected]) {
                "[Back] | Enlarge to select"
            } else {
                FOOTER
            };
            CellBand {
                x: 0,
                y: h - 1,
                width: l.width as u16,
            }
            .paint(&mut out, footer, Color::White, header)?;
            queue!(out, ResetColor)?;
        }
        out.flush()?;
        drop(out);

        let input = event::read()?;
        if terminal::size()? != (w, h) || matches!(input, Event::Resize(_, _)) {
            continue;
        }
        match input {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if k.kind == KeyEventKind::Press
                    && k.code == KeyCode::Char('c')
                    && k.modifiers == KeyModifiers::CONTROL
                {
                    return Ok(None);
                }
                if k.kind == KeyEventKind::Press
                    && matches!(k.code, KeyCode::Char('h' | 'H'))
                    && (k.modifiers == KeyModifiers::NONE || k.modifiers == KeyModifiers::SHIFT)
                {
                    if let Some(index) = help {
                        return Ok(Some(index));
                    }
                }
                if k.modifiers != KeyModifiers::NONE {
                    continue;
                }
                match k.code {
                    KeyCode::Esc | KeyCode::Left | KeyCode::Char('q') => return Ok(None),
                    KeyCode::Enter | KeyCode::Right if k.kind == KeyEventKind::Press => {
                        if l.can_select(&labels[*selected]) {
                            return Ok(Some(*selected));
                        }
                    }
                    code => *selected = navigate(*selected, labels.len(), l.capacity, code),
                }
            }
            Event::Mouse(mouse) if plain_click(&mouse) => {
                if h > 1 && mouse.row == h - 1 {
                    let footer = if l.can_select(&labels[*selected]) {
                        FOOTER
                    } else {
                        "[Back] | Enlarge to select"
                    };
                    if hit(l.width, mouse.column, footer, "[Back]") {
                        return Ok(None);
                    }
                    if hit(l.width, mouse.column, footer, "[Up]") {
                        *selected = selected.saturating_sub(l.capacity);
                    } else if hit(l.width, mouse.column, footer, "[Down]") {
                        *selected = (*selected + l.capacity).min(labels.len() - 1);
                    }
                } else if let Some(index) = l.row(mouse.column, mouse.row, top, labels.len()) {
                    *selected = index;
                    if l.can_select(&labels[index]) {
                        return Ok(Some(index));
                    }
                }
            }
            Event::Mouse(mouse) if mouse.modifiers == KeyModifiers::NONE => match mouse.kind {
                MouseEventKind::ScrollUp => *selected = selected.saturating_sub(1),
                MouseEventKind::ScrollDown => *selected = (*selected + 1).min(labels.len() - 1),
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
    fn setting_value_columns_are_bounded_and_preserve_other_labels() {
        assert_eq!(
            setting_columns("Sidebar: Enabled", 40),
            Some(("Sidebar", "Enabled", 30))
        );
        assert_eq!(setting_columns("Sidebar: Enabled", 18), None);
        assert_eq!(
            setting_columns("File view: Tree", 40),
            Some(("File view", "Tree", 30))
        );
        assert_eq!(setting_columns("File: /tmp/demo", 40), None);
        assert_eq!(
            setting_columns("Visual Preview | Installed | Enabled", 40),
            None
        );
    }

    #[test]
    fn geometry_keeps_detail_and_selection_separate() {
        let wide = Layout::new(119, 26, 9, 40);
        assert_eq!(wide.detail, Some((44, 1, 24)));
        assert_eq!(wide.row(1, 5, 0, 9), Some(4));
        assert_eq!(wide.row(45, 5, 0, 9), None);
        let narrow = Layout::new(39, 6, 9, 40);
        assert_eq!(narrow.detail, None);
        assert_eq!(narrow.row(1, 4, 5, 9), Some(8));
        assert_eq!(narrow.row(1, 5, 5, 9), None);
        assert!(!narrow.can_select(&"x".repeat(40)));
        assert!(!Layout::new(80, 2, 9, 40).can_select("Short"));
    }
}
