//! Shared modal list focus and fully visible ASCII footer buttons.
use crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use unicode_width::UnicodeWidthStr;

// Menus dispatch commands and must show their full labels. General selectors
// can contain long paths or other data, but still require a visible row.
pub fn choice_visible(label: &str, width: usize, height: u16, menu: bool) -> bool {
    height >= 3 && width > 0 && !label.is_empty() && (!menu || label.width() <= width)
}

pub fn plain_click(mouse: &MouseEvent) -> bool {
    mouse.kind == MouseEventKind::Down(MouseButton::Left) && mouse.modifiers == KeyModifiers::NONE
}

// Preserve focus when the result list shrinks or the terminal is resized.
pub fn viewport(selected: &mut usize, top: &mut usize, len: usize, capacity: usize) {
    let capacity = capacity.max(1);
    *selected = (*selected).min(len.saturating_sub(1));
    if *selected < *top {
        *top = *selected;
    } else if *selected >= top.saturating_add(capacity) {
        *top = selected.saturating_add(1).saturating_sub(capacity);
    }
    *top = (*top).min(len.saturating_sub(capacity));
}

pub fn navigate(selected: usize, len: usize, capacity: usize, code: KeyCode) -> usize {
    let end = len.saturating_sub(1);
    match code {
        KeyCode::Up => selected.saturating_sub(1),
        KeyCode::Down => selected.saturating_add(1).min(end),
        KeyCode::PageUp => selected.saturating_sub(capacity),
        KeyCode::PageDown => selected.saturating_add(capacity).min(end),
        KeyCode::Home => 0,
        KeyCode::End => end,
        _ => selected,
    }
    .min(end)
}

pub fn hit(width: usize, column: u16, footer: &str, label: &str) -> bool {
    let Some(start) = footer.find(label) else {
        return false;
    };
    let end = start + label.len();
    end <= width && (start..end).contains(&usize::from(column))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_stays_visible_after_resize_or_filter() {
        let (mut selected, mut top) = (19, 12);
        viewport(&mut selected, &mut top, 20, 4);
        assert_eq!((selected, top), (19, 16));
        viewport(&mut selected, &mut top, 2, 4);
        assert_eq!((selected, top), (1, 0));
        viewport(&mut selected, &mut top, 0, 1);
        assert_eq!((selected, top), (0, 0));
        assert_eq!(navigate(0, 0, 10, KeyCode::End), 0);
        assert_eq!(navigate(1, 5, 10, KeyCode::PageDown), 4);
        assert_eq!(navigate(3, 5, 10, KeyCode::PageUp), 0);
    }

    #[test]
    fn selection_requires_visible_row_and_full_menu_label() {
        assert!(!choice_visible("Copy", 80, 2, false));
        assert!(!choice_visible("Copy", 80, 2, true));
        assert!(!choice_visible("Copy", 0, 3, false));
        assert!(!choice_visible("", 80, 3, true));
        assert!(!choice_visible("界", 1, 3, true));
        assert!(choice_visible("界", 2, 3, true));
        assert!(!choice_visible("Long command", 4, 3, true));
        assert!(choice_visible("Long filename", 4, 3, false));
    }

    #[test]
    fn buttons_reject_clipped_and_adjacent_clicks() {
        let footer = "[Back] [Up] [Down]";
        assert!(hit(18, 0, footer, "[Back]"));
        assert!(!hit(18, 6, footer, "[Back]"));
        assert!(hit(18, 7, footer, "[Up]"));
        assert!(!hit(15, 13, footer, "[Down]"));
        assert!(!hit(18, u16::MAX, footer, "[Down]"));
    }
}
