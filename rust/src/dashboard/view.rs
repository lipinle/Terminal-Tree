//! View modes, cell geometry and toolbar rendering.
use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Print, SetBackgroundColor, SetForegroundColor},
};
use std::io::{self, Write};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum View {
    #[default]
    Tree,
    Grid,
    List,
}

impl View {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Tree => "Tree",
            Self::Grid => "Grid",
            Self::List => "List",
        }
    }
}

const TOOLBAR: [(&str, &str); 5] = [
    ("Path", "[Path]"),
    ("Search", "[Search]"),
    ("Grid", "[Grid]"),
    ("List", "[List]"),
    ("Tree", "[Tree]"),
];

#[cfg(feature = "native-ops")]
pub(super) const TERMINAL_TAB_X: u16 = 63;
#[cfg(feature = "native-ops")]
pub(super) const TERMINAL_TAB_LABEL: &str = "[>_ Terminal]";

#[cfg(feature = "native-ops")]
pub(super) fn terminal_tab_hit(width: u16, column: u16) -> bool {
    let end = TERMINAL_TAB_X + TERMINAL_TAB_LABEL.len() as u16;
    width >= end && (TERMINAL_TAB_X..end).contains(&column)
}

const RESET_X: u16 = 85;
const RESET_LABEL: &str = "[Reset]";

pub(super) fn reset_button_hit(width: u16, column: u16) -> bool {
    let end = RESET_X + RESET_LABEL.len() as u16;
    width >= end && (RESET_X..end).contains(&column)
}

pub(super) fn draw_reset_button(
    out: &mut impl Write,
    width: u16,
    prefs: &crate::app_settings::Preferences,
) -> io::Result<()> {
    if reset_button_hit(width, RESET_X) {
        queue!(
            out,
            MoveTo(RESET_X, 0),
            SetBackgroundColor(prefs.selection),
            SetForegroundColor(prefs.foreground),
            Print(RESET_LABEL),
            SetBackgroundColor(prefs.background)
        )?;
    }
    Ok(())
}

/// A separate search field and result indicator, bounded to its own pane.
pub(super) fn filter_bar(query: &str, count: usize, editing: bool, width: u16) -> String {
    use unicode_width::UnicodeWidthStr;
    let width = usize::from(width);
    let status = if editing {
        format!("Editing | {count} matches")
    } else if count == 0 {
        "No matches".into()
    } else {
        format!("{count} matches")
    };
    let query = terminal_tree::display_name(std::ffi::OsStr::new(query));
    let label = format!("Search: {query}");
    if width < status.width() + 12 {
        return crate::clip(&format!("{status} | {label}"), width);
    }
    let field = width - status.width() - 3;
    format!(
        "{} | {status}",
        super::file_rows::pad_cell(&label, field)
    )
}

pub(super) fn preview_hit_row(height: u16, row: u16) -> bool {
    height >= 8 && row >= 3 && row < height.saturating_sub(3)
}

pub(super) fn toolbar_start(width: u16) -> Option<u16> {
    let length = TOOLBAR.iter().map(|(_, s)| s.len() + 1).sum::<usize>() as u16;
    (width >= length + 10).then(|| width - length)
}

pub(super) fn toolbar_hit(width: u16, column: u16) -> Option<usize> {
    let mut x = toolbar_start(width)?;
    for (i, (_, label)) in TOOLBAR.iter().enumerate() {
        let end = x + label.len() as u16;
        if column >= x && column < end {
            return Some(i);
        }
        x = end + 1;
    }
    None
}

pub(super) fn center_cell(text: &str, width: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    let text = crate::clip(text, width);
    let remaining = width.saturating_sub(text.width());
    format!(
        "{}{text}{}",
        " ".repeat(remaining / 2),
        " ".repeat(remaining - remaining / 2)
    )
}

/// Wrap at character boundaries without changing the escaped filename.
pub(super) fn grid_name_lines(name: &str, width: usize, rows: usize) -> Vec<String> {
    use unicode_width::UnicodeWidthStr;
    let mut rest = name;
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    for row in 0..rows {
        if rest.is_empty() {
            break;
        }
        let mut line = crate::clip(rest, width);
        if row + 1 == rows && line.len() < rest.len() {
            line = crate::clip(rest, width.saturating_sub(1));
            line.push('…');
        } else if line.is_empty() {
            break;
        } else {
            rest = &rest[line.len()..];
        }
        debug_assert!(line.width() <= width);
        lines.push(line);
    }
    lines
}

#[derive(Clone, Copy)]
pub(super) struct Cells {
    pub(super) columns: usize,
    pub(super) width: u16,
    pub(super) stride: usize,
    pub(super) groups: usize,
}

impl Cells {
    pub(super) fn new(width: u16, height: usize, view: View, zoom: usize) -> Self {
        let stride = if view == View::Grid {
            (zoom + 2).min(height.max(1))
        } else {
            zoom.max(1).min(height.max(1))
        };
        let columns = if view == View::Grid {
            (usize::from(width) / (12 + zoom * 5)).max(1)
        } else {
            1
        };
        Self {
            columns,
            width: width / columns as u16,
            stride,
            groups: (height / stride).max(1),
        }
    }
    pub(super) fn capacity(self) -> usize {
        self.columns * self.groups
    }
    pub(super) fn hit(self, x: u16, y: usize) -> Option<usize> {
        if self.width == 0 {
            return None;
        }
        let col = usize::from(x / self.width);
        let row = y / self.stride;
        if col < self.columns && row < self.groups {
            row.checked_mul(self.columns)?.checked_add(col)
        } else {
            None
        }
    }
}

pub(super) fn draw_toolbar(
    out: &mut impl Write,
    width: u16,
    view: View,
    prefs: &crate::app_settings::Preferences,
) -> io::Result<u16> {
    let Some(start) = toolbar_start(width) else {
        return Ok(width);
    };
    let mut x = start;
    for (name, label) in TOOLBAR {
        queue!(out, MoveTo(x, 1))?;
        if name == view.name() {
            queue!(
                out,
                SetBackgroundColor(prefs.selection),
                SetForegroundColor(prefs.accent)
            )?;
        }
        queue!(
            out,
            Print(label),
            SetForegroundColor(prefs.foreground),
            SetBackgroundColor(prefs.background)
        )?;
        x += label.len() as u16 + 1;
    }
    Ok(start.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_button_requires_visible_exact_bounds() {
        for width in 0..92 {
            assert!(!reset_button_hit(width, 85));
        }
        for column in 0..120 {
            assert_eq!(reset_button_hit(119, column), (85..92).contains(&column));
        }
    }
}

#[cfg(all(test, feature = "native-ops"))]
mod terminal_tab_tests {
    use super::*;

    #[test]
    fn external_tab_button_only_accepts_visible_cells() {
        let end = TERMINAL_TAB_X + TERMINAL_TAB_LABEL.len() as u16;
        assert!(!terminal_tab_hit(end - 1, TERMINAL_TAB_X));
        assert!(terminal_tab_hit(end, TERMINAL_TAB_X));
        assert!(terminal_tab_hit(end, end - 1));
        assert!(!terminal_tab_hit(end, end));
    }
}
