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
const COMPACT_TOOLBAR: [(&str, &str); 5] = [
    ("Path", "[P]"),
    ("Search", "[/]"),
    ("Grid", "[1]"),
    ("List", "[2]"),
    ("Tree", "[3]"),
];

fn toolbar_labels(width: u16) -> &'static [(&'static str, &'static str); 5] {
    if width >= 48 {
        &TOOLBAR
    } else {
        &COMPACT_TOOLBAR
    }
}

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

const CLEAR_FILTER: &str = "[Clear]";

pub(super) fn clear_filter_hit(width: u16, column: u16) -> bool {
    width >= 48 && (width - CLEAR_FILTER.len() as u16..width).contains(&column)
}

/// A separate search field and result indicator, bounded to its own pane.
pub(super) fn filter_bar(query: &str, count: usize, editing: bool, width: u16) -> String {
    use unicode_width::UnicodeWidthStr;
    let clear = !editing && !query.is_empty() && width >= 48;
    let width = usize::from(width).saturating_sub(if clear { 8 } else { 0 });
    let noun = if count == 1 { "match" } else { "matches" };
    let status = if editing {
        format!("Editing | {count} {noun}")
    } else if count == 0 {
        "No matches".into()
    } else {
        format!("{count} {noun}")
    };
    let query = terminal_tree::display_name(std::ffi::OsStr::new(query));
    let label = format!("Search: {query}");
    let line = if width < status.width() + 12 {
        super::file_rows::pad_cell(&format!("{status} | {label}"), width)
    } else {
        let field = width - status.width() - 3;
        format!("{} | {status}", super::file_rows::pad_cell(&label, field))
    };
    if clear {
        format!("{line} {CLEAR_FILTER}")
    } else {
        line
    }
}

pub(super) fn preview_hit_row(height: u16, row: u16) -> bool {
    height >= 8 && row >= 3 && row < height.saturating_sub(3)
}

pub(super) fn toolbar_start(width: u16) -> Option<u16> {
    let length = toolbar_labels(width)
        .iter()
        .map(|(_, s)| s.len() + 1)
        .sum::<usize>() as u16;
    (width >= length + 10).then(|| width - length)
}

pub(super) fn toolbar_hit(width: u16, column: u16) -> Option<usize> {
    let mut x = toolbar_start(width)?;
    for (i, (_, label)) in toolbar_labels(width).iter().enumerate() {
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

/// Fit whole status groups; prefer safety/view, then selection, then storage.
pub(super) fn status_segments(
    width: u16,
    primary: &str,
    storage: &str,
    selection: &str,
) -> Vec<(u16, String)> {
    use unicode_width::UnicodeWidthStr;
    let width = usize::from(width);
    let primary = crate::clip(primary, width);
    let used = primary.width();
    let mut segments = vec![(0, primary)];
    let selection_width = selection.width();
    let has_selection = !selection.is_empty() && used + 2 + selection_width <= width;
    let right = if has_selection {
        let x = width - selection_width;
        segments.push((x as u16, selection.to_owned()));
        x
    } else {
        width
    };
    let storage_width = storage.width();
    if !storage.is_empty() && used + 2 + storage_width + 2 <= right {
        let x =
            ((width.saturating_sub(storage_width)) / 2).clamp(used + 2, right - storage_width - 2);
        segments.push((x as u16, storage.to_owned()));
    }
    segments.sort_unstable_by_key(|(x, _)| *x);
    segments
}

/// Three-stop zoom control, using the same bounds for drawing and input.
pub(super) fn zoom_control(width: u16, zoom: usize) -> Option<(u16, String)> {
    (width >= 60).then(|| {
        (
            width - 11,
            format!("[-] {} [+]", ["●··", "·●·", "··●"][zoom.clamp(1, 3) - 1]),
        )
    })
}

pub(super) fn zoom_hit(width: u16, column: u16) -> Option<i8> {
    let (start, _) = zoom_control(width, 1)?;
    match column.checked_sub(start)? {
        0..=2 => Some(-1),
        8..=10 => Some(1),
        _ => None,
    }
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
            (zoom + 4).min(height.max(1))
        } else {
            zoom.max(1).min(height.max(1))
        };
        let columns = if view == View::Grid {
            (usize::from(width) / (6 + zoom * 5)).max(1)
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
    for &(name, label) in toolbar_labels(width) {
        let band = crate::ui_components::CellBand {
            x,
            y: 1,
            width: label.len() as u16,
        };
        let background = if name == view.name() {
            prefs.selection
        } else {
            crate::ui_components::surface(prefs.background, prefs.foreground)
        };
        let active = name == view.name();
        let text = if active {
            format!("‹{}›", &label[1..label.len() - 1])
        } else {
            label.to_owned()
        };
        band.paint(
            out,
            &text,
            crate::ui_components::readable_ink(prefs.foreground, background),
            background,
        )?;
        x += band.width + 1;
    }
    queue!(out, SetBackgroundColor(prefs.background))?;
    Ok(start.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toolbar_bounds_and_compact_targets_are_consistent() {
        for width in 0..150 {
            if let Some(start) = toolbar_start(width) {
                let mut x = start;
                for (index, (_, label)) in toolbar_labels(width).iter().enumerate() {
                    for col in x..x + label.len() as u16 {
                        assert_eq!(toolbar_hit(width, col), Some(index));
                    }
                    x += label.len() as u16;
                    assert_eq!(toolbar_hit(width, x), None);
                    x += 1;
                }
                assert_eq!(x, width);
            }
        }
    }

    #[test]
    fn search_and_grid_fit_their_cells() {
        use unicode_width::UnicodeWidthStr;
        for width in 0..150 {
            for editing in [false, true] {
                let text = filter_bar("ภาษาไทย 日本語 file", 0, editing, width);
                assert!(text.width() <= usize::from(width));
                assert_eq!(text.contains("[Clear]"), width >= 48 && !editing);
            }
            for column in 0..width {
                assert_eq!(
                    clear_filter_hit(width, column),
                    width >= 48 && column >= width.saturating_sub(7)
                );
            }
        }
        assert!(filter_bar("none", 0, false, 80).contains("No matches"));
        assert!(filter_bar("one", 1, true, 80).contains("Editing | 1 match"));
        assert_eq!(grid_name_lines("alpha beta", 5, 2), ["alpha", " beta"]);
        assert_eq!(grid_name_lines("abcdefghijk", 5, 2), ["abcde", "fghi…"]);
        for width in 0..30 {
            for line in grid_name_lines("ภาษาไทย 日本語 long name", width, 2) {
                assert!(line.width() <= width);
                assert_eq!(center_cell(&line, width).width(), width);
            }
        }
    }

    #[test]
    fn status_groups_do_not_overlap_or_cut_safety_labels() {
        use unicode_width::UnicodeWidthStr;
        for width in 0..180 {
            let groups = status_segments(width, "Tree View | Read-only", "21 items", "Marked: 2");
            let mut end = 0;
            for (x, text) in groups {
                assert!(usize::from(x) >= end);
                end = usize::from(x) + text.width();
                assert!(end <= usize::from(width));
            }
        }
        assert_eq!(
            status_segments(120, "Tree View", "21 items", "Marked: 2").len(),
            3
        );
    }

    #[test]
    fn desktop_grid_geometry_and_zoom_targets() {
        use unicode_width::UnicodeWidthStr;
        for width in 0..150 {
            let cells = Cells::new(width, 20, View::Grid, 1);
            assert_eq!(cells.stride, 5);
            for i in 0..cells.capacity() {
                if cells.width > 0 {
                    let x = (i % cells.columns) as u16 * cells.width;
                    let y = i / cells.columns * cells.stride;
                    assert_eq!(cells.hit(x, y), Some(i));
                }
            }
            if let Some((start, label)) = zoom_control(width, 2) {
                assert_eq!(usize::from(start) + label.width(), usize::from(width));
                assert_eq!(zoom_hit(width, start), Some(-1));
                assert_eq!(zoom_hit(width, width - 1), Some(1));
                assert_eq!(zoom_hit(width, start + 5), None);
            } else {
                assert_eq!(zoom_hit(width, 0), None);
            }
        }
    }

    #[test]
    fn grid_density_has_a_spacer_and_scales_with_zoom() {
        let compact = Cells::new(143, 30, View::Grid, 1);
        let medium = Cells::new(143, 30, View::Grid, 2);
        let large = Cells::new(143, 30, View::Grid, 3);
        assert_eq!(compact.columns, 13);
        assert_eq!(compact.stride, 5);
        assert!(compact.columns > medium.columns);
        assert!(medium.columns > large.columns);
        assert!(compact.stride < medium.stride);
        assert!(medium.stride < large.stride);
    }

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
