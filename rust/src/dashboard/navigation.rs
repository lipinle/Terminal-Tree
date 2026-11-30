//! Tree navigation, location editing and dual-pane state transitions.
use super::geometry::Layout;
use super::view::{Cells, View};
use super::State;
use crossterm::event::{Event, KeyCode, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind};
use std::io;
use terminal_tree::{tree::TreeModel, KindFilter, Model};

impl State {
    pub(super) fn choose_view(&mut self, view: View) {
        self.menu_focused = false;
        self.preview_focused = false;
        self.last_file_click = None;
        if self.view != view {
            if view == View::Grid {
                self.grid_restore_preview = Some(self.preview_enabled);
                self.preview_enabled = false;
            } else if self.view == View::Grid {
                if let Some(previous) = self.grid_restore_preview.take() {
                    self.preview_enabled = previous;
                }
            }
            self.preview_key = None;
        }
        self.view = view;
        self.dual = false;
        self.expanded_tree = None;
        self.auto_tree_root = None;
        self.side_focus = false;
    }

    /// Automatically initialize the read-only hierarchy once per location.
    /// Escape intentionally leaves ordinary rows until the next view/location.
    pub(super) fn ensure_auto_tree(&mut self, model: &Model, searching: bool, writable: bool) {
        if self
            .expanded_tree
            .as_ref()
            .is_some_and(|tree| tree.root() != model.directory.as_path())
        {
            self.expanded_tree = None;
        }
        if writable
            || searching
            || self.dual
            || self.view != View::Tree
            || self.location.is_some()
            || self.side_focus
            || !model.query.is_empty()
            || model.kind_filter != KindFilter::All
            || std::env::var("TT_TREE_AUTO_EXPAND").as_deref() == Ok("0")
            || self.expanded_tree.is_some()
            || self.auto_tree_root.as_ref() == Some(&model.directory)
        {
            return;
        }
        self.auto_tree_root = Some(model.directory.clone());
        if let Ok(mut tree) = TreeModel::new(&model.directory, model.hidden, model.order) {
            if let Some(entry) = model.entries.get(model.selected) {
                if let Some(index) = tree.rows().iter().position(|r| r.entry.path == entry.path) {
                    tree.select(index);
                }
            }
            tree.expand_first_layer();
            if tree.rows().iter().any(|r| r.expanded) {
                self.expanded_tree = Some(tree);
            }
        }
    }

    // Restore a usable, lightweight view without touching files.
    pub(super) fn reset_layout(&mut self) {
        self.choose_view(View::Tree);
        self.zoom = 1;
        self.location = None;
        self.dragging = None;
        self.prefs.sidebar = true;
        self.prefs.toolbar = true;
        self.prefs.sidebar_width = 19;
        self.prefs.preview_percent = 33;
        self.prefs.dual_percent = 50;
        self.preview_enabled = false;
        self.preview_key = None;
        self.preview_scroll = 0;
        self.frame_cache.invalidate();
        #[cfg(feature = "native-ops")]
        self.suspend_visual_preview();
    }

    pub(super) fn start_location(&mut self, model: &Model) {
        self.expanded_tree = None;
        self.side_focus = false;
        self.location = Some(crate::line_edit::LineEdit::new(
            model.directory.to_str().unwrap_or("").to_owned(),
        ));
    }

    fn open_expanded(&mut self, model: &mut Model) -> io::Result<()> {
        let Some(tree) = &self.expanded_tree else {
            return Ok(());
        };
        let Some(row) = tree.rows().get(tree.selected()) else {
            return Ok(());
        };
        let path = row.entry.path.clone();
        let directory = row.entry.directory && !row.entry.symlink;
        let target = if directory {
            path.clone()
        } else {
            path.parent()
                .ok_or_else(|| io::Error::other("missing parent"))?
                .to_path_buf()
        };
        // Descendant rows are read-only. Navigate into their containing folder,
        // reload ordinary rows and select the exact native path before any write.
        model.go(target)?;
        if !directory {
            if let Some(index) = model.entries.iter().position(|e| e.path == path) {
                model.selected = index;
            }
        }
        self.expanded_tree = None;
        if !directory {
            self.auto_tree_root = Some(model.directory.clone());
        }
        self.preview_key = None;
        self.pane_switched = true;
        Ok(())
    }

    pub(super) fn expand_current(&mut self, model: &Model) -> io::Result<()> {
        if !model.query.is_empty() || model.kind_filter != KindFilter::All {
            return Err(io::Error::other("clear filters before expanding tree"));
        }
        let Some(entry) = model.entries.get(model.selected) else {
            return Ok(());
        };
        if !entry.directory || entry.symlink {
            return Ok(());
        }
        let mut tree = TreeModel::new(&model.directory, model.hidden, model.order)?;
        let index = tree
            .rows()
            .iter()
            .position(|r| r.entry.path.file_name() == entry.path.file_name())
            .ok_or_else(|| io::Error::other("tree selection changed; refresh first"))?;
        tree.select(index);
        tree.expand()?;
        self.expanded_tree = Some(tree);
        Ok(())
    }

    // Return to the ordinary directory model on the selected root branch,
    // never leave an invisible descendant as a write target.
    pub(super) fn leave_expanded(&mut self, model: &mut Model) {
        if let Some(tree) = self.expanded_tree.take() {
            let root = tree
                .rows()
                .get(..=tree.selected())
                .and_then(|rows| rows.iter().rfind(|row| row.depth == 1));
            if let Some(root) = root {
                if let Some(index) = model.entries.iter().position(|e| e.path == root.entry.path) {
                    model.selected = index;
                }
            }
        }
        self.last_file_click = None;
        self.preview_key = None;
    }

    pub(super) fn expanded_input(
        &mut self,
        event: &Event,
        model: &mut Model,
        l: Layout,
    ) -> io::Result<bool> {
        let Some(tree) = self.expanded_tree.as_mut() else {
            return Ok(false);
        };
        let cells = Cells::new(l.end() - l.first(), l.capacity(), View::Tree, self.zoom);
        // Holding Enter, Escape or a command key must not transition from a
        // read-only tree inspection into ordinary file actions repeatedly.
        if let Event::Key(key) = event {
            if key.kind == KeyEventKind::Repeat
                && (key.modifiers != KeyModifiers::NONE
                    || !matches!(
                        key.code,
                        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
                    ))
            {
                return Ok(true);
            }
        }
        match event {
            Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if k.modifiers == KeyModifiers::NONE {
                    match k.code {
                        KeyCode::Up => tree.shift(-1),
                        KeyCode::Down => tree.shift(1),
                        KeyCode::Home => tree.select(0),
                        KeyCode::End => tree.select(usize::MAX),
                        KeyCode::PageUp => tree.shift(-(cells.capacity() as isize)),
                        KeyCode::PageDown => tree.shift(cells.capacity() as isize),
                        KeyCode::Right => {
                            if tree.rows().get(tree.selected()).is_some_and(|row| row.expanded) {
                                let next = tree.selected() + 1;
                                if tree.rows().get(next).is_some_and(|row| {
                                    row.depth > tree.rows()[tree.selected()].depth
                                }) {
                                    tree.select(next);
                                }
                            } else {
                                tree.expand()?;
                            }
                        }
                        KeyCode::Left => tree.collapse_or_parent(),
                        KeyCode::Enter => self.open_expanded(model)?,
                        KeyCode::Esc => self.leave_expanded(model),
                        KeyCode::F(5) => {
                            tree.refresh()?;
                            if self.auto_tree_root.as_ref() == Some(&model.directory) {
                                tree.expand_first_layer();
                            }
                        },
                        KeyCode::F(8) | KeyCode::F(9) | KeyCode::Char('q') => {
                            self.leave_expanded(model);
                            return Ok(false);
                        }
                        _ if self.auto_tree_root.as_ref() == Some(&model.directory) => {
                            self.leave_expanded(model);
                            return Ok(false);
                        }
                        _ => return Err(io::Error::other("Expanded tree: Enter opens folder or selects file in its parent; Esc returns")),
                    }
                } else if k.modifiers == KeyModifiers::CONTROL
                    && matches!(k.code, KeyCode::Char('l' | 'f' | 'q'))
                {
                    self.leave_expanded(model);
                    return Ok(false);
                } else if k.modifiers == KeyModifiers::CONTROL
                    && matches!(k.code, KeyCode::Char('c' | 'x' | 'v' | 'a' | 'z'))
                {
                    return Err(io::Error::other("Tree inspection: Enter a folder or select a file in its parent before writing"));
                }
            }
            Event::Mouse(mouse)
                if mouse.modifiers == KeyModifiers::NONE
                    && l.file_row(mouse.column, mouse.row).is_some() =>
            {
                match mouse.kind {
                    MouseEventKind::ScrollUp => tree.shift(-1),
                    MouseEventKind::ScrollDown => tree.shift(1),
                    MouseEventKind::Down(MouseButton::Left)
                        if mouse.modifiers == KeyModifiers::NONE =>
                    {
                        let (start, end) = tree.viewport(cells.capacity());
                        if let Some(offset) =
                            cells.hit(mouse.column - l.first(), usize::from(mouse.row - 4))
                        {
                            let index = start + offset;
                            if index < end {
                                tree.select(index);
                                let row = &tree.rows()[index];
                                let prefix =
                                    row.branch_prefix(super::file_rows::branch_budget(cells.width));
                                let end = prefix.chars().count() as u16;
                                let start = end.saturating_sub(4);
                                let column = mouse.column - l.first();
                                if row.entry.directory
                                    && !row.entry.symlink
                                    && end <= cells.width
                                    && (start..end).contains(&column)
                                {
                                    self.last_file_click = None;
                                    if tree.rows()[index].expanded {
                                        tree.collapse_or_parent();
                                    } else {
                                        tree.expand()?;
                                    }
                                } else {
                                    let path = tree.rows()[index].entry.path.clone();
                                    if self.path_double_click(*mouse, &path, &model.directory) {
                                        self.open_expanded(model)?;
                                    }
                                }
                            }
                        }
                    }
                    _ => (),
                }
            }
            Event::Mouse(mouse)
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE =>
            {
                if mouse.row == 0 && self.auto_tree_root.as_ref() != Some(&model.directory) {
                    return Err(io::Error::other(
                        "Tree inspection: Esc returns to ordinary file actions",
                    ));
                }
                self.leave_expanded(model);
                return Ok(false);
            }
            _ => (),
        }
        if self
            .expanded_tree
            .as_ref()
            .is_some_and(|tree| !tree.rows().iter().any(|row| row.expanded))
        {
            self.leave_expanded(model);
        }
        Ok(true)
    }

    pub(super) fn toggle_dual(&mut self, model: &Model) -> io::Result<()> {
        if !self.dual && self.other.is_none() {
            let mut other = Model::new(model.directory.clone())?;
            other.set_view(model.hidden, model.order, model.kind_filter, String::new())?;
            self.other = Some(other);
        }
        self.expanded_tree = None;
        self.preview_focused = false;
        self.dual = !self.dual;
        self.side_focus = false;
        self.preview_key = None;
        Ok(())
    }

    pub(super) fn switch_pane(&mut self, model: &mut Model) -> io::Result<()> {
        let other = self
            .other
            .as_mut()
            .ok_or_else(|| io::Error::other("second pane unavailable"))?;
        // Refresh the incoming pane before making its rows actionable.
        // A failed refresh leaves the active model and selection unchanged.
        other.reload()?;
        std::mem::swap(model, other);
        self.active_right = !self.active_right;
        self.pane_switched = true;
        self.preview_key = None;
        Ok(())
    }

    pub fn take_pane_switch(&mut self) -> bool {
        std::mem::take(&mut self.pane_switched)
    }
}
