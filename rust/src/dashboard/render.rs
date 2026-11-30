//! Dashboard rendering and terminal status presentation.
use super::file_rows::{
    branch_budget, breadcrumb, list_heading, pad_cell, row_text, RowPresentation,
};
use super::geometry::{dual_split, Layout};
use super::markdown::PreviewStyle;
use super::view::{draw_reset_button, draw_toolbar, filter_bar, Cells, View};
use super::{DrawStatus, State};
use crate::ui_components::{readable_ink, surface, CellBand};
#[cfg(feature = "native-ops")]
use crossterm::style::Color;
use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Attribute, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor},
    terminal::{self, Clear, ClearType},
};
use std::io::{self, Write};
use terminal_tree::{display_name, Model};

impl State {
    fn draw_menu_bar(&self, out: &mut impl Write, width: u16) -> io::Result<()> {
        let panel = surface(self.prefs.background, self.prefs.foreground);
        CellBand { x: 0, y: 0, width }.paint(out, "", self.prefs.foreground, panel)?;
        let launcher = CellBand {
            x: 0,
            y: 0,
            width: 13.min(width),
        };
        launcher.paint(
            out,
            "TT Menu [F10]",
            self.prefs.foreground,
            self.prefs.selection,
        )?;
        for (i, (name, _)) in super::menus::MENUS.iter().enumerate() {
            let band = super::menus::menu_band(i);
            if band.fit(width) {
                band.paint(out, name, self.prefs.foreground, panel)?;
            }
        }
        queue!(out, SetBackgroundColor(self.prefs.background))
    }

    #[cfg(feature = "native-ops")]
    fn companion_buttons(&self, out: &mut impl Write, width: u16) -> io::Result<()> {
        if super::view::terminal_tab_hit(width, super::view::TERMINAL_TAB_X) {
            queue!(
                out,
                MoveTo(super::view::TERMINAL_TAB_X, 0),
                SetBackgroundColor(self.prefs.selection),
                SetForegroundColor(self.prefs.foreground),
                Print(super::view::TERMINAL_TAB_LABEL),
                SetBackgroundColor(self.prefs.background)
            )?;
        }
        if width >= 83 {
            queue!(
                out,
                MoveTo(78, 0),
                SetBackgroundColor(self.prefs.selection),
                SetForegroundColor(self.prefs.foreground),
                Print(if self.prefs.companions[1] {
                    "[Git]"
                } else {
                    "[git]"
                }),
                SetBackgroundColor(self.prefs.background)
            )?;
        }
        Ok(())
    }
    fn draw_menu_focus(&self, out: &mut impl Write, width: u16) -> io::Result<()> {
        if self.menu_focused {
            queue!(
                out,
                MoveTo(0, 0),
                SetBackgroundColor(self.prefs.accent),
                SetForegroundColor(self.prefs.background),
                Print(crate::clip("TT Menu [F10]", usize::from(width))),
                SetForegroundColor(self.prefs.foreground),
                SetBackgroundColor(self.prefs.background)
            )?;
        }
        Ok(())
    }

    pub(super) fn desktop_grid_controls(&self, searching: bool) -> bool {
        self.view == View::Grid
            && !self.dual
            && !searching
            && self.location.is_none()
            && !self.menu_focused
            && !self.preview_focused
            && !self.side_focus
    }

    pub(super) fn controls(&self, searching: bool, _writable: bool, width: u16) -> &'static str {
        if searching {
            return if width < 54 {
                "[Keys] [Accept] [Cancel] | Filter"
            } else {
                "Filter: type text | [Accept] [Cancel] [Keys] | Up: Keys | Enter/Esc"
            };
        }
        if self.location.is_some() {
            return if width < 54 {
                "[Keys] [Go] [Cancel] | Location"
            } else {
                "Location: type path | [Go] [Cancel] [Keys] | Up: Keys | Enter/Esc"
            };
        }
        if self.menu_focused {
            return "MENU ACTIVE | Right/Enter open | Down/Left return to files";
        }
        if self.preview_focused {
            return "PREVIEW ACTIVE | Up/Down scroll | Left/Esc files | Ctrl+O focus";
        }
        if self.side_focus {
            return "PLACES ACTIVE | Up/Down select | Right/Enter open | Left files";
        }
        if self.expanded_tree.is_some() {
            return "TREE | Right expand / child | Left collapse / parent | Enter open | Esc back";
        }
        if self.dual {
            "FILES ACTIVE | 0 Reset | F8 Single | Up at top: Menu"
        } else {
            "FILES ACTIVE | 1 Grid 2 List 3 Tree 0 Reset | Up at top: Menu"
        }
    }

    fn disk_status(&mut self, path: &std::path::Path) -> String {
        #[cfg(feature = "native-ops")]
        {
            if let Some((cached, when, label)) = &self.disk_cache {
                if cached == path && when.elapsed() < std::time::Duration::from_secs(2) {
                    return label.clone();
                }
            }
            let label = match rustix::fs::statvfs(path) {
                Ok(s) => format!(
                    "Free: {}",
                    super::file_rows::human_size(s.f_bavail.saturating_mul(s.f_frsize))
                ),
                Err(_) => "Free: unavailable".into(),
            };
            self.disk_cache = Some((path.to_path_buf(), std::time::Instant::now(), label.clone()));
            label
        }
        #[cfg(not(feature = "native-ops"))]
        {
            let _ = path;
            String::new()
        }
    }
    fn task_label(&self) -> &'static str {
        #[cfg(feature = "native-ops")]
        if self.preview_worker.busy() || self.content_worker.busy() {
            return "Preview loading";
        }
        "idle"
    }

    fn draw_dual(
        &mut self,
        model: &mut Model,
        status: DrawStatus<'_>,
        marked: &impl Fn(&std::path::Path) -> bool,
    ) -> io::Result<()> {
        let DrawStatus {
            message,
            searching,
            writable,
            personal,
            clipboard,
            marked_count,
        } = status;
        let (w, h) = terminal::size()?;
        let width = w.saturating_sub(1);
        let mut out = Vec::new();
        queue!(
            out,
            MoveTo(0, 0),
            SetForegroundColor(self.prefs.foreground),
            SetBackgroundColor(self.prefs.background),
            Clear(ClearType::All)
        )?;
        self.draw_menu_bar(&mut out, width)?;
        #[cfg(feature = "native-ops")]
        self.companion_buttons(&mut out, width)?;
        draw_reset_button(&mut out, width, &self.prefs)?;
        self.draw_menu_focus(&mut out, width)?;
        if h < 8 {
            if h > 1 {
                queue!(
                    out,
                    MoveTo(0, 1),
                    Print(crate::clip(
                        "Enlarge terminal to browse",
                        usize::from(width)
                    ))
                )?;
            }
            queue!(out, ResetColor)?;
            return self.frame_cache.present(out, w, h, self.prefs.background);
        }
        let side = if self.active_right { "Right" } else { "Left" };
        let mode = if personal {
            "Personal"
        } else if writable {
            "Workspace"
        } else {
            "Read-only"
        };
        let header = format!(
            "Dual Pane | Active: {side} | [{} / {mode}]",
            crate::edition::NAME
        );
        let header = if searching || !model.query.is_empty() {
            filter_bar(&model.query, model.entries.len(), searching, width)
        } else {
            crate::clip(&header, usize::from(width))
        };
        queue!(out, MoveTo(0, 1), Print(header))?;
        self.draw_tabs(&mut out, model, width)?;
        let cap = usize::from(h - 7);
        if width >= 54 {
            let split = dual_split(width, self.prefs.dual_percent);
            let other = self
                .other
                .as_mut()
                .ok_or_else(|| io::Error::other("second pane unavailable"))?;
            if self.active_right {
                draw_column(
                    &mut out,
                    other,
                    Column {
                        label: "Left",
                        active: false,
                        x: 0,
                        width: split,
                        cap,
                    },
                    marked,
                    self.icons,
                    &self.prefs,
                )?;
                draw_column(
                    &mut out,
                    model,
                    Column {
                        label: "Right",
                        active: true,
                        x: split + 1,
                        width: width - split - 1,
                        cap,
                    },
                    marked,
                    self.icons,
                    &self.prefs,
                )?;
            } else {
                draw_column(
                    &mut out,
                    model,
                    Column {
                        label: "Left",
                        active: true,
                        x: 0,
                        width: split,
                        cap,
                    },
                    marked,
                    self.icons,
                    &self.prefs,
                )?;
                draw_column(
                    &mut out,
                    other,
                    Column {
                        label: "Right",
                        active: false,
                        x: split + 1,
                        width: width - split - 1,
                        cap,
                    },
                    marked,
                    self.icons,
                    &self.prefs,
                )?;
            }
            for row in 3..h - 3 {
                queue!(out, MoveTo(split, row), Print("│"))?;
            }
        } else {
            draw_column(
                &mut out,
                model,
                Column {
                    label: side,
                    active: true,
                    x: 0,
                    width,
                    cap,
                },
                marked,
                self.icons,
                &self.prefs,
            )?;
        }
        let safety = mode;
        let disk = if self.prefs.status_details {
            self.disk_status(&model.directory)
        } else {
            String::new()
        };
        let status = if self.prefs.status_details && width >= 60 {
            format!(
                "Clipboard: {clipboard} files | {} items | Safety: {safety} | {disk} | Marked: {marked_count}",
                model.entries.len()
            )
        } else {
            format!("Safety: {safety} | {} items", model.entries.len())
        };
        let detail = message;
        queue!(
            out,
            MoveTo(0, h - 3),
            Print(crate::clip(&status, usize::from(width))),
            MoveTo(0, h - 2),
            Print(crate::clip(detail, usize::from(width))),
            MoveTo(0, h - 1),
            Print(crate::clip(
                self.controls(searching, writable, width),
                usize::from(width)
            ))
        )?;
        queue!(out, ResetColor)?;
        self.frame_cache.present(out, w, h, self.prefs.background)
    }

    pub fn draw(
        &mut self,
        model: &mut Model,
        status: DrawStatus<'_>,
        marked: impl Fn(&std::path::Path) -> bool,
    ) -> io::Result<()> {
        crate::ui_components::set_dialog_palette(&self.prefs);
        if self.dual {
            #[cfg(feature = "native-ops")]
            {
                self.grid_icons.clear()?;
                self.suspend_visual_preview();
                self.graphics_slot.clear()?;
                self.graphics_placed = false;
            }
            return self.draw_dual(model, status, &marked);
        }
        let DrawStatus {
            message,
            searching,
            writable,
            personal,
            clipboard,
            marked_count,
        } = status;
        let (w, h) = terminal::size()?;
        let l = self.layout(w, h);
        if l.sidebar == 0 {
            self.side_focus = false;
        }
        if l.preview == 0 {
            self.preview_focused = false;
        }
        let mut out = Vec::new();
        queue!(
            out,
            MoveTo(0, 0),
            SetForegroundColor(self.prefs.foreground),
            SetBackgroundColor(self.prefs.background),
            Clear(ClearType::All)
        )?;
        self.draw_menu_bar(&mut out, l.width)?;
        #[cfg(feature = "native-ops")]
        self.companion_buttons(&mut out, l.width)?;
        draw_reset_button(&mut out, l.width, &self.prefs)?;
        self.draw_menu_focus(&mut out, l.width)?;
        if h < 8 {
            if h > 1 {
                queue!(
                    out,
                    MoveTo(0, 1),
                    Print(crate::clip(
                        "Enlarge terminal to browse",
                        usize::from(l.width)
                    ))
                )?;
            }
            #[cfg(feature = "native-ops")]
            {
                self.grid_icons.clear()?;
                self.suspend_visual_preview();
                self.graphics_slot.clear()?;
                self.graphics_placed = false;
            }
            queue!(out, ResetColor)?;
            return self.frame_cache.present(out, w, h, self.prefs.background);
        }
        self.ensure_auto_tree(model, searching, writable);
        let mode = if personal {
            "Personal"
        } else if writable {
            "Workspace"
        } else {
            "Read-only"
        };
        let nav_surface = surface(self.prefs.background, self.prefs.foreground);
        CellBand {
            x: 0,
            y: 1,
            width: l.width,
        }
        .paint(&mut out, "", self.prefs.foreground, nav_surface)?;
        let path_width = if self.prefs.toolbar {
            draw_toolbar(&mut out, l.width, self.view, &self.prefs)?
        } else {
            l.width
        };
        let nav = if self.location.is_none() && path_width >= 52 {
            12
        } else {
            0
        };
        let path = if let Some(input) = &self.location {
            format!(
                "Location: {}",
                input.display(usize::from(path_width.saturating_sub(10)))
            )
        } else {
            breadcrumb(&model.directory, path_width.saturating_sub(nav))
        };
        if nav > 0 {
            queue!(
                out,
                MoveTo(0, 1),
                SetBackgroundColor(nav_surface),
                SetForegroundColor(self.prefs.accent),
                Print("[←] [→] [↑] "),
                SetForegroundColor(self.prefs.foreground)
            )?;
        }
        queue!(
            out,
            MoveTo(nav, 1),
            SetBackgroundColor(nav_surface),
            Print(crate::clip(
                &path,
                usize::from(path_width.saturating_sub(nav))
            )),
            SetBackgroundColor(self.prefs.background)
        )?;
        self.draw_tabs(&mut out, model, l.width)?;
        if l.sidebar > 0 {
            queue!(
                out,
                MoveTo(0, 3),
                SetForegroundColor(self.prefs.accent),
                Print(crate::clip(
                    if self.side_focus {
                        "Navigation *"
                    } else {
                        "Navigation"
                    },
                    usize::from(l.sidebar)
                )),
                SetForegroundColor(self.prefs.foreground),
                SetBackgroundColor(self.prefs.background)
            )?;
        }
        queue!(
            out,
            MoveTo(l.first(), 3),
            SetForegroundColor(self.prefs.accent),
            Print(if searching || !model.query.is_empty() {
                filter_bar(
                    &model.query,
                    model.entries.len(),
                    searching,
                    l.end() - l.first(),
                )
            } else if self.expanded_tree.is_some() {
                "Tree / Name".into()
            } else if self.view == View::List
                || (self.view == View::Tree && l.end() - l.first() >= 48)
            {
                list_heading(
                    model.order,
                    !self.side_focus,
                    l.end() - l.first(),
                    self.prefs.list_details,
                )
            } else if self.side_focus {
                "Files".into()
            } else {
                "Files *".into()
            }),
            SetForegroundColor(self.prefs.foreground),
            SetBackgroundColor(self.prefs.background)
        )?;
        if l.preview > 0 {
            queue!(
                out,
                MoveTo(l.end() + 1, 3),
                SetForegroundColor(self.prefs.accent),
                Print(crate::clip(
                    match (self.preview_focused, self.preview_mode) {
                        (true, 1) => "Preview* [Info]",
                        (true, 2) => "Preview* [Hex]",
                        (true, _) => "Preview* [Auto]",
                        (false, 1) => "Preview [Info]",
                        (false, 2) => "Preview [Hex]",
                        (false, _) => "Preview [Auto]",
                    },
                    usize::from(l.preview)
                )),
                SetForegroundColor(self.prefs.foreground),
                SetBackgroundColor(self.prefs.background)
            )?;
            if l.preview >= 46 {
                queue!(
                    out,
                    MoveTo(l.end() + 17, 3),
                    SetForegroundColor(self.prefs.foreground),
                    Print("[Auto] [Info] [Hex] [↗]")
                )?;
            }
            let entry = if let Some(tree) = &self.expanded_tree {
                tree.rows().get(tree.selected()).map(|r| r.entry.clone())
            } else {
                model.entries.get(model.selected).cloned()
            };
            self.preview(entry.as_ref(), l.preview, l.capacity());
            #[cfg(feature = "native-ops")]
            {
                self.poll_visual_preview();
                if self.graphics_slot.overlay_expired() {
                    self.graphics_placed = false;
                    self.graphics_focused = false;
                }
            }
        } else {
            #[cfg(feature = "native-ops")]
            self.suspend_visual_preview();
        }
        let cap = l.capacity();
        let cells = Cells::new(l.end() - l.first(), cap, self.view, self.zoom);
        let (start, end) = if let Some(tree) = &mut self.expanded_tree {
            tree.viewport(cells.capacity())
        } else {
            model.viewport(cells.capacity())
        };
        self.draw_sidebar(&mut out, model, h, l)?;
        self.draw_preview_rows(&mut out, l, cap)?;
        self.draw_file_rows(&mut out, model, l, cells, start..end, &marked)?;
        let safety = if self.expanded_tree.is_some() {
            "Tree inspection"
        } else {
            mode
        };
        let disk = if self.prefs.status_details {
            self.disk_status(&model.directory)
        } else {
            String::new()
        };
        let primary = format!(
            "Safety: {safety} | {} View | Zoom {}",
            self.view.name(),
            self.zoom
        );
        let count = self
            .expanded_tree
            .as_ref()
            .map_or(model.entries.len(), |tree| tree.rows().len());
        let storage = if disk.is_empty() {
            format!("{count} items")
        } else {
            format!("{count} items | {disk}")
        };
        let selection =
            if self.view == View::Grid && !writable && clipboard == 0 && marked_count == 0 {
                String::new()
            } else {
                format!("Clipboard: {clipboard} files | Marked: {marked_count}")
            };
        let segments = if self.prefs.status_details {
            super::view::status_segments(l.width, &primary, &storage, &selection)
        } else {
            super::view::status_segments(l.width, &primary, "", "")
        };
        let detail = if self.expanded_tree.is_some() {
            format!("Expanded tree: {message}")
        } else if self.task_label() != "idle" && message.is_empty() {
            self.task_label().to_owned()
        } else {
            message.to_owned()
        };
        let zoom_control = self
            .desktop_grid_controls(searching)
            .then(|| super::view::zoom_control(l.width, self.zoom))
            .flatten();
        let control_width = zoom_control.as_ref().map_or(l.width, |(x, _)| *x);
        let panel = surface(self.prefs.background, self.prefs.foreground);
        CellBand {
            x: 0,
            y: h - 3,
            width: l.width,
        }
        .paint(&mut out, "", self.prefs.foreground, panel)?;
        for (x, text) in segments {
            queue!(out, MoveTo(x, h - 3), Print(text))?;
        }
        CellBand {
            x: 0,
            y: h - 2,
            width: l.width,
        }
        .paint(
            &mut out,
            &detail,
            self.prefs.foreground,
            self.prefs.background,
        )?;
        queue!(
            out,
            MoveTo(0, h - 1),
            SetForegroundColor(self.prefs.accent),
            Print(crate::clip(
                self.controls(searching, writable, l.width),
                usize::from(control_width.saturating_sub(u16::from(zoom_control.is_some())))
            ))
        )?;
        if let Some((x, label)) = zoom_control {
            queue!(
                out,
                MoveTo(x, h - 1),
                SetForegroundColor(self.prefs.accent),
                Print(label)
            )?;
        }
        queue!(out, ResetColor)?;
        #[cfg(feature = "native-ops")]
        if l.preview == 0
            || !self.visual_bitmap
            || self.visual_frame.is_none()
            || !self.graphics_placed
        {
            self.graphics_slot.clear()?;
            self.graphics_placed = false;
        }
        self.frame_cache.present(out, w, h, self.prefs.background)?;
        #[cfg(feature = "native-ops")]
        {
            let icons = self.bitmap_grid(model, l, cells, start..end);
            self.grid_icons.present(&icons)?;
        }
        #[cfg(feature = "native-ops")]
        if l.preview > 0
            && self.visual_bitmap
            && !self.graphics_placed
            && self.graphics_focused
            && cap > 2
        {
            if let Some(frame) = &self.visual_frame {
                let area = (l.preview, (cap - 2).min(u16::MAX as usize) as u16);
                let (cols, rows) = if crate::x11_overlay::requested() {
                    area
                } else {
                    crate::native_graphics::fit(frame, area.0, area.1)
                };
                match self.graphics_slot.show(
                    frame,
                    l.end() + 1 + (l.preview - cols) / 2,
                    6,
                    cols,
                    rows,
                ) {
                    Ok(()) => self.graphics_placed = true,
                    Err(_) if crate::x11_overlay::requested() => {
                        self.graphics_failed = true;
                        self.visual_bitmap = false;
                        self.visual_frame = None;
                        self.preview_key = None;
                        self.preview_lines =
                            vec!["X11 placement unavailable; using Unicode".into()];
                        // Queue the fallback now so the idle event loop will poll it.
                        let e = if let Some(tree) = &self.expanded_tree {
                            tree.rows().get(tree.selected()).map(|r| r.entry.clone())
                        } else {
                            model.entries.get(model.selected).cloned()
                        };
                        self.preview(e.as_ref(), l.preview, cap);
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        Ok(())
    }

    #[cfg(feature = "native-ops")]
    fn bitmap_grid(
        &self,
        model: &Model,
        layout: Layout,
        cells: Cells,
        range: std::ops::Range<usize>,
    ) -> Vec<crate::native_graphics::GridIcon> {
        use crate::native_graphics::{grid_enabled, FolderMark, GridIcon, MAX_GRID_ICONS};
        if self.view != View::Grid
            || !grid_enabled()
            || !self.prefs.show_icons
            || !self.prefs.file_colors
            || self.icons != crate::file_icons::Style::Unicode
            || cells.width < 9
            || cells.stride < 4
        {
            return Vec::new();
        }
        let start = range.start;
        range
            .enumerate()
            .filter_map(|(offset, index)| {
                let entry = model.entries.get(index)?;
                if entry.symlink {
                    return None;
                }
                let bg = if index == model.selected {
                    self.prefs.selection
                } else {
                    self.prefs.background
                };
                let Color::Rgb { r, g, b } = bg else {
                    return None;
                };
                let x = layout.first()
                    + (offset % cells.columns) as u16 * cells.width
                    + (cells.width - 1 - 6) / 2;
                let y = 4 + ((index - start) / cells.columns * cells.stride) as u16;
                if y.saturating_add(4) > layout.height.saturating_sub(3) {
                    return None;
                }
                let tint = if entry.directory {
                    match entry.path.file_name().and_then(|name| name.to_str()) {
                        Some("Downloads") => [38, 170, 156],
                        Some("Desktop" | "Pictures") => [42, 133, 202],
                        Some("Documents") => [113, 144, 167],
                        Some("Music") => [192, 103, 152],
                        Some("Videos") => [155, 100, 218],
                        Some("Templates") => [78, 144, 188],
                        _ => [246, 190, 66],
                    }
                } else {
                    [176, 194, 208]
                };
                Some(GridIcon {
                    x,
                    y,
                    folder: entry.directory,
                    mark: FolderMark::for_name(
                        entry
                            .path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or(""),
                    ),
                    tint,
                    background: [r, g, b],
                })
            })
            .take(MAX_GRID_ICONS)
            .collect()
    }

    fn draw_sidebar(
        &mut self,
        out: &mut impl Write,
        model: &Model,
        h: u16,
        l: Layout,
    ) -> io::Result<()> {
        let side_cap = usize::from(h.saturating_sub(7)).max(1);
        if self.side_cursor < self.side_top {
            self.side_top = self.side_cursor;
        }
        if self.side_cursor >= self.side_top + side_cap {
            self.side_top = self.side_cursor + 1 - side_cap;
        }
        self.side_top = self
            .side_top
            .min(self.places.len().saturating_sub(side_cap));
        let panel = surface(self.prefs.background, self.prefs.foreground);
        for row in 0..side_cap {
            let y = row as u16 + 4;
            if l.sidebar > 0 {
                CellBand {
                    x: 0,
                    y,
                    width: l.sidebar,
                }
                .paint(out, "", self.prefs.foreground, panel)?;
                if let Some((label, path)) = self.places.get(self.side_top + row) {
                    queue!(out, MoveTo(0, y))?;
                    if path.is_none() {
                        queue!(
                            out,
                            SetForegroundColor(self.prefs.accent),
                            SetAttribute(Attribute::Bold)
                        )?;
                    } else if self.side_focus && self.side_top + row == self.side_cursor {
                        queue!(
                            out,
                            SetBackgroundColor(self.prefs.selection),
                            SetForegroundColor(readable_ink(
                                self.prefs.foreground,
                                self.prefs.selection
                            ))
                        )?;
                    } else if path.as_ref() == Some(&model.directory) {
                        queue!(
                            out,
                            SetBackgroundColor(surface(panel, self.prefs.foreground)),
                            SetAttribute(Attribute::Bold)
                        )?;
                    }
                    let text = if let Some(path) = path {
                        let (builtin, _) = self.prefs.icon(path, true, false, self.icons);
                        let glyph = if self.prefs.show_icons
                            && self.icons == crate::file_icons::Style::Unicode
                        {
                            match label.as_str() {
                                "Home" => "⌂",
                                "Desktop" => "▣",
                                "Documents" => "▤",
                                "Downloads" => "↓",
                                "Pictures" => "▧",
                                "Music" => "♫",
                                "Videos" => "▶",
                                "Trash" => "♲",
                                "File System" => "▥",
                                _ => builtin,
                            }
                        } else if self.prefs.show_icons
                            && self.icons == crate::file_icons::Style::Fluent
                        {
                            crate::file_icons::fluent_place_icon(label)
                                .map_or(builtin, |(glyph, _)| glyph)
                        } else if self.prefs.show_icons
                            && self.icons == crate::file_icons::Style::Seti
                        {
                            crate::file_icons::nerd_place_icon(label)
                                .map_or(builtin, |(glyph, _)| glyph)
                        } else {
                            builtin
                        };
                        let focus = if self.side_focus && self.side_top + row == self.side_cursor {
                            if self.icons == crate::file_icons::Style::Fluent {
                                crate::file_icons::FLUENT_FOCUS
                            } else {
                                "›"
                            }
                        } else if path == &model.directory {
                            "•"
                        } else {
                            " "
                        };
                        format!("{focus}{glyph} {label}")
                    } else {
                        format!(" {label}")
                    };
                    queue!(
                        out,
                        Print(pad_cell(&text, usize::from(l.sidebar))),
                        SetAttribute(Attribute::Reset),
                        SetForegroundColor(self.prefs.foreground),
                        SetBackgroundColor(self.prefs.background)
                    )?;
                }
                queue!(out, MoveTo(l.sidebar, y), Print("│"))?;
            }
        }
        Ok(())
    }

    fn draw_preview_rows(&self, out: &mut impl Write, l: Layout, cap: usize) -> io::Result<()> {
        for row in 0..cap {
            let y = row as u16 + 4;
            if l.preview > 0 {
                queue!(out, MoveTo(l.end(), y), Print("│"))?;
                if let Some(line) = self.preview_lines.get(row + self.preview_scroll) {
                    let style = self
                        .preview_styles
                        .get(row + self.preview_scroll)
                        .copied()
                        .unwrap_or_default();
                    queue!(out, MoveTo(l.end() + 1, y))?;
                    match style {
                        #[cfg(feature = "native-ops")]
                        PreviewStyle::Heading => queue!(
                            out,
                            SetAttribute(Attribute::Bold),
                            SetForegroundColor(self.prefs.accent)
                        )?,
                        #[cfg(feature = "native-ops")]
                        PreviewStyle::Code => queue!(out, SetForegroundColor(Color::Yellow))?,
                        #[cfg(feature = "native-ops")]
                        PreviewStyle::Quote => queue!(out, SetForegroundColor(self.prefs.accent))?,
                        PreviewStyle::Plain => (),
                    }
                    queue!(
                        out,
                        Print(crate::clip(line, usize::from(l.preview))),
                        SetAttribute(Attribute::NormalIntensity),
                        SetForegroundColor(self.prefs.foreground)
                    )?;
                } else {
                    #[cfg(feature = "native-ops")]
                    if let Some(frame) = self.visual_frame.as_ref().filter(|_| !self.visual_bitmap)
                    {
                        let py = row.saturating_sub(2) * 2;
                        if py < frame.height {
                            queue!(out, MoveTo(l.end() + 1, y))?;
                            for x in 0..frame.width.min(usize::from(l.preview)) {
                                let [r, g, b] = frame.pixel(x, py);
                                let [r2, g2, b2] = frame.pixel(x, py + 1);
                                queue!(
                                    out,
                                    SetForegroundColor(Color::Rgb { r, g, b }),
                                    SetBackgroundColor(Color::Rgb {
                                        r: r2,
                                        g: g2,
                                        b: b2
                                    }),
                                    Print("▀")
                                )?;
                            }
                            queue!(
                                out,
                                SetForegroundColor(self.prefs.foreground),
                                SetBackgroundColor(self.prefs.background)
                            )?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn draw_file_rows(
        &self,
        out: &mut impl Write,
        model: &Model,
        l: Layout,
        cells: Cells,
        range: std::ops::Range<usize>,
        marked: &impl Fn(&std::path::Path) -> bool,
    ) -> io::Result<()> {
        let h = l.height;
        let start = range.start;
        for index in range {
            let offset = index - start;
            let x = l.first() + (offset % cells.columns) as u16 * cells.width;
            let y = 4 + ((offset / cells.columns) * cells.stride) as u16;
            if y >= h - 3 {
                break;
            }
            let (e, selected, branch) = if let Some(tree) = &self.expanded_tree {
                let row = &tree.rows()[index];
                (
                    &row.entry,
                    tree.selected() == index,
                    Some(row.branch_prefix(branch_budget(cells.width))),
                )
            } else {
                (&model.entries[index], model.selected == index, None)
            };
            let (glyph, color) = self.prefs.icon(&e.path, e.directory, e.symlink, self.icons);
            queue!(out, MoveTo(x, y))?;
            if selected {
                queue!(out, SetBackgroundColor(self.prefs.selection))?;
            }
            queue!(
                out,
                SetForegroundColor(if selected || self.view != View::Grid {
                    self.prefs.foreground
                } else {
                    color
                })
            )?;
            if self.view == View::Grid {
                let mark = if marked(&e.path) { "[x] " } else { "" };
                let width = usize::from(cells.width.saturating_sub(1));
                let rows = cells.stride.min(usize::from(h - 3 - y));
                if selected {
                    // Paint the entire clickable tile, including blank name rows.
                    for row in 0..rows {
                        CellBand {
                            x,
                            y: y + row as u16,
                            width: width as u16,
                        }
                        .paint(
                            out,
                            "",
                            self.prefs.foreground,
                            self.prefs.selection,
                        )?;
                    }
                    queue!(out, MoveTo(x, y), SetForegroundColor(self.prefs.foreground))?;
                }
                if rows <= 1 {
                    queue!(
                        out,
                        Print(super::view::center_cell(
                            &format!("{mark}{glyph} {}", e.name),
                            width
                        ))
                    )?;
                } else {
                    let large_icon = rows >= 4
                        && width >= 8
                        && !e.symlink
                        && self.prefs.show_icons
                        && self.icons == crate::file_icons::Style::Unicode;
                    let icon_rows = if large_icon && e.directory {
                        let (art, palette) = crate::file_icons::grid_folder_art(&e.path);
                        for (row, (shape, color)) in art.iter().zip(palette).enumerate() {
                            queue!(
                                out,
                                MoveTo(x, y + row as u16),
                                SetForegroundColor(if self.prefs.file_colors {
                                    color
                                } else {
                                    self.prefs.foreground
                                }),
                                Print(super::view::center_cell(shape, width))
                            )?;
                        }
                        2
                    } else if large_icon {
                        queue!(
                            out,
                            SetForegroundColor(color),
                            Print(super::view::center_cell("▛▀▀▜", width)),
                            MoveTo(x, y + 1),
                            Print(super::view::center_cell(&format!("▌{glyph}▐"), width))
                        )?;
                        2
                    } else {
                        queue!(
                            out,
                            SetForegroundColor(color),
                            Print(super::view::center_cell(glyph, width))
                        )?;
                        1
                    };
                    queue!(out, SetForegroundColor(self.prefs.foreground))?;
                    let name = format!("{mark}{}", e.name);
                    let name_rows = (rows - icon_rows).min(2);
                    for (line, text) in super::view::grid_name_lines(&name, width, name_rows)
                        .iter()
                        .enumerate()
                    {
                        queue!(
                            out,
                            MoveTo(x, y + icon_rows as u16 + line as u16),
                            Print(super::view::center_cell(text, width))
                        )?;
                    }
                }
            } else {
                let text = if let Some(prefix) = &branch {
                    let mark = if marked(&e.path) { "[x]" } else { "   " };
                    format!("{prefix}{mark} {glyph} {}", e.name)
                } else {
                    row_text(
                        e,
                        index,
                        model.entries.len(),
                        glyph,
                        marked(&e.path),
                        RowPresentation {
                            view: self.view,
                            width: cells.width,
                            details: self.prefs.list_details,
                            metadata: if self.view == View::List || cells.width >= 48 {
                                self.metadata_cache.borrow_mut().get(e)
                            } else {
                                (None, None)
                            },
                        },
                    )
                };
                let label = if selected {
                    pad_cell(&text, usize::from(cells.width))
                } else {
                    crate::clip(&text, usize::from(cells.width))
                };
                queue!(out, Print(label))?;
                // Color just the icon, keeping names and metadata neutral.
                use unicode_width::UnicodeWidthStr;
                let prefix = if let Some(branch) = &branch {
                    branch.width() + 4
                } else if self.view == View::Tree {
                    8
                } else {
                    4
                };
                if !glyph.is_empty() && prefix + glyph.width() <= usize::from(cells.width) {
                    queue!(
                        out,
                        MoveTo(x + prefix as u16, y),
                        SetForegroundColor(color),
                        Print(glyph)
                    )?;
                }
            }
            queue!(
                out,
                SetForegroundColor(self.prefs.foreground),
                SetBackgroundColor(self.prefs.background)
            )?;
        }
        Ok(())
    }
}

struct Column<'a> {
    label: &'a str,
    active: bool,
    x: u16,
    width: u16,
    cap: usize,
}

fn draw_column(
    out: &mut impl Write,
    model: &mut Model,
    column: Column<'_>,
    marked: &impl Fn(&std::path::Path) -> bool,
    icons: crate::file_icons::Style,
    prefs: &crate::app_settings::Preferences,
) -> io::Result<()> {
    let Column {
        label,
        active,
        x,
        width,
        cap,
    } = column;
    let path = display_name(model.directory.as_os_str());
    let header = format!("{label}{} | {path}", if active { " *" } else { "" });
    let panel = if active {
        prefs.selection
    } else {
        surface(prefs.background, prefs.foreground)
    };
    CellBand { x, y: 3, width }.paint(
        out,
        &header,
        readable_ink(prefs.foreground, panel),
        panel,
    )?;
    queue!(
        out,
        SetForegroundColor(prefs.foreground),
        SetBackgroundColor(prefs.background)
    )?;
    let (start, end) = model.viewport(cap);
    for (row, index) in (start..end).enumerate() {
        let entry = &model.entries[index];
        let (glyph, color) = prefs.icon(&entry.path, entry.directory, entry.symlink, icons);
        let text = format!(
            "{} {} {}",
            if active && marked(&entry.path) {
                "[x]"
            } else {
                "   "
            },
            glyph,
            entry.name
        );
        let background = if active && index == model.selected {
            prefs.selection
        } else {
            prefs.background
        };
        let y = row as u16 + 4;
        CellBand { x, y, width }.paint(
            out,
            &text,
            readable_ink(prefs.foreground, background),
            background,
        )?;
        if !glyph.is_empty() && width >= 6 {
            queue!(
                out,
                MoveTo(x + 4, y),
                SetForegroundColor(readable_ink(color, background)),
                Print(crate::clip(glyph, usize::from(width - 4)))
            )?;
        }
        queue!(
            out,
            SetForegroundColor(prefs.foreground),
            SetBackgroundColor(prefs.background)
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::tests::Fixture;

    #[test]
    fn file_rows_render_visible_entries_and_marks() {
        let f = Fixture::new();
        std::fs::write(f.0.join("alpha.txt"), b"a").unwrap();
        std::fs::write(f.0.join("beta.txt"), b"b").unwrap();
        let model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        state.view = View::List;
        let l = Layout::new(120, 26, true);
        let cells = Cells::new(l.end() - l.first(), l.capacity(), state.view, state.zoom);
        let mut out = Vec::new();
        state
            .draw_file_rows(&mut out, &model, l, cells, 0..1, &|_| true)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("alpha.txt"));
        assert!(text.contains("[x]"));
        assert!(!text.contains("beta.txt"));
    }

    #[test]
    fn nerd_grid_uses_file_type_glyphs_not_pixel_art() {
        if std::env::var_os("NO_COLOR").is_some() {
            return;
        }
        let f = Fixture::new();
        std::fs::create_dir(f.0.join("Downloads")).unwrap();
        std::fs::write(f.0.join("main.kt"), b"x").unwrap();
        std::fs::write(f.0.join("report.pdf"), b"x").unwrap();
        let model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        state.choose_view(View::Grid);
        state.icons = crate::file_icons::Style::Seti;
        state.prefs.show_icons = true;
        state.prefs.file_colors = true;
        let l = state.layout(120, 26);
        let cells = Cells::new(l.end() - l.first(), l.capacity(), state.view, state.zoom);
        #[cfg(feature = "native-ops")]
        assert!(state
            .bitmap_grid(&model, l, cells, 0..model.entries.len())
            .is_empty());
        let mut out = Vec::new();
        state
            .draw_file_rows(&mut out, &model, l, cells, 0..model.entries.len(), &|_| {
                false
            })
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        for glyph in ['\u{f019}', '\u{e634}', '\u{f1c1}'] {
            assert!(text.contains(glyph));
        }
        assert!(!text.contains('▀'));
    }

    #[test]
    fn nerd_sidebar_uses_place_glyphs_and_respects_hidden_icons() {
        let f = Fixture::new();
        let model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        state.icons = crate::file_icons::Style::Seti;
        state.places = vec![("Downloads".into(), Some(f.0.clone()))];
        state.prefs.show_icons = true;
        let layout = Layout::new(120, 26, true);
        let mut out = Vec::new();
        state.draw_sidebar(&mut out, &model, 26, layout).unwrap();
        assert!(String::from_utf8(out).unwrap().contains('\u{f019}'));
        state.prefs.show_icons = false;
        let mut out = Vec::new();
        state.draw_sidebar(&mut out, &model, 26, layout).unwrap();
        assert!(!String::from_utf8(out).unwrap().contains('\u{f019}'));
    }

    #[test]
    fn desktop_grid_draws_folder_art_and_preserves_ascii() {
        let f = Fixture::new();
        std::fs::create_dir(f.0.join("Downloads")).unwrap();
        let model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        state.choose_view(View::Grid);
        assert!(!state.preview_enabled);
        state.icons = crate::file_icons::Style::Unicode;
        let l = state.layout(120, 26);
        assert_eq!(l.preview, 0);
        let cells = Cells::new(l.end() - l.first(), l.capacity(), state.view, state.zoom);
        let mut out = Vec::new();
        state
            .draw_file_rows(&mut out, &model, l, cells, 0..1, &|_| false)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("▆▆▁▁▁▁"));
        assert!(text.contains("Downloads"));
        state.icons = crate::file_icons::Style::Ascii;
        let mut out = Vec::new();
        state
            .draw_file_rows(&mut out, &model, l, cells, 0..1, &|_| false)
            .unwrap();
        assert!(!String::from_utf8(out).unwrap().contains("▆▆▁▁▁▁"));
        state.choose_view(View::Tree);
        assert!(state.preview_enabled);
    }

    #[test]
    fn preview_rows_respect_scroll_and_hidden_panel() {
        let mut state = State::new(None);
        state.preview_lines = vec!["first-marker".into(), "second-marker".into()];
        state.preview_scroll = 1;
        let l = Layout::new(120, 26, true);
        let mut out = Vec::new();
        state.draw_preview_rows(&mut out, l, 1).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("second-marker"));
        assert!(!text.contains("first-marker"));
        let mut out = Vec::new();
        state
            .draw_preview_rows(&mut out, Layout::new(45, 26, true), 1)
            .unwrap();
        assert!(out.is_empty());
    }

    #[test]
    fn sidebar_respects_hidden_panel() {
        let f = Fixture::new();
        let model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        state.places = vec![("fixture-marker".into(), Some(f.0.clone()))];
        state.side_cursor = 0;
        state.side_top = 0;
        let mut out = Vec::new();
        state
            .draw_sidebar(&mut out, &model, 26, Layout::new(120, 26, true))
            .unwrap();
        assert!(String::from_utf8(out).unwrap().contains("fixture-marker"));
        let mut out = Vec::new();
        state
            .draw_sidebar(&mut out, &model, 26, Layout::new(45, 26, true))
            .unwrap();
        assert!(out.is_empty());
    }
}
