//! Keyboard and mouse event dispatch for the dashboard shell.
use super::file_rows::{breadcrumb_hit, list_sort_hit};
use super::geometry::{dual_split, Divider, Layout};
use super::menus::MENUS;
use super::view::{preview_hit_row, reset_button_hit, toolbar_hit, toolbar_start, Cells, View};
use super::State;
use crossterm::{
    event::{
        Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
        MouseEventKind,
    },
    terminal,
};
use std::io;
use terminal_tree::{display_name, Model};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuNavigation {
    Pass,
    Consumed,
    Open,
}

pub(super) struct FileClick {
    path: std::path::PathBuf,
    directory: std::path::PathBuf,
    column: u16,
    row: u16,
    at: std::time::Instant,
}

impl State {
    fn file_double_click(&mut self, mouse: MouseEvent, model: &Model) -> bool {
        let Some(entry) = model.entries.get(model.selected) else {
            self.last_file_click = None;
            return false;
        };
        self.path_double_click(mouse, &entry.path, &model.directory)
    }

    pub(super) fn path_double_click(
        &mut self,
        mouse: MouseEvent,
        path: &std::path::Path,
        directory: &std::path::Path,
    ) -> bool {
        let now = std::time::Instant::now();
        let previous = self.last_file_click.take();
        if previous.is_some_and(|click| {
            click.path == path
                && click.directory == directory
                && click.column == mouse.column
                && click.row == mouse.row
                && now.duration_since(click.at) <= std::time::Duration::from_millis(400)
        }) {
            return true;
        }
        self.last_file_click = Some(FileClick {
            path: path.to_path_buf(),
            directory: directory.to_path_buf(),
            column: mouse.column,
            row: mouse.row,
            at: now,
        });
        false
    }

    fn menu_navigation(&mut self, key: KeyEvent, at_top: bool) -> MenuNavigation {
        if key.kind == KeyEventKind::Release {
            return MenuNavigation::Pass;
        }
        if self.menu_focused {
            if key.modifiers == KeyModifiers::NONE {
                match key.code {
                    KeyCode::Right | KeyCode::Enter if key.kind == KeyEventKind::Press => {
                        self.menu_focused = false;
                        return MenuNavigation::Open;
                    }
                    KeyCode::Left | KeyCode::Down | KeyCode::Esc => {
                        self.menu_focused = false;
                        return MenuNavigation::Consumed;
                    }
                    KeyCode::Up | KeyCode::Right | KeyCode::Enter => {
                        return MenuNavigation::Consumed;
                    }
                    _ => (),
                }
            }
            self.menu_focused = false;
            return MenuNavigation::Pass;
        }
        if at_top
            && key.kind == KeyEventKind::Press
            && key.modifiers == KeyModifiers::NONE
            && key.code == KeyCode::Up
        {
            self.menu_focused = true;
            return MenuNavigation::Consumed;
        }
        MenuNavigation::Pass
    }

    /// Handle shell-only interactions; translate file-list coordinates back to
    /// the existing navigator so the original review and write engine is used.
    pub fn input(
        &mut self,
        event: Event,
        model: &mut Model,
        searching: bool,
        writable: bool,
    ) -> io::Result<Option<Event>> {
        if matches!(event, Event::Mouse(_)) {
            if let Some(size) = self.frame_cache.dimensions() {
                if terminal::size()? != size {
                    self.last_file_click = None;
                    self.frame_cache.invalidate();
                    return Ok(None);
                }
            }
        }
        // Preserve a candidate only across passive motion/release or a plain
        // click on the same cell. All other input breaks the pair.
        if !matches!(&event, Event::Mouse(mouse)
            if matches!(mouse.kind, MouseEventKind::Moved | MouseEventKind::Up(MouseButton::Left))
                || (mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE
                    && self.last_file_click.as_ref().is_some_and(|click|
                        click.column == mouse.column && click.row == mouse.row)))
        {
            self.last_file_click = None;
        }
        #[cfg(feature = "native-ops")]
        if crate::x11_overlay::requested() {
            match &event {
                Event::FocusLost => {
                    self.graphics_slot.clear()?;
                    self.graphics_placed = false;
                    self.graphics_focused = false;
                    return Ok(None);
                }
                Event::FocusGained => {
                    crate::x11_overlay::refresh();
                    self.graphics_focused = true;
                    self.graphics_placed = false;
                    self.graphics_failed = false;
                    self.preview_key = None;
                    return Ok(None);
                }
                Event::Resize(_, _) => {
                    crate::x11_overlay::refresh();
                    self.graphics_focused = true;
                    self.graphics_failed = false;
                    self.preview_key = None;
                }
                Event::Key(_) | Event::Mouse(_) => {
                    self.graphics_focused = true;
                }
                _ => (),
            }
        }
        // Modal actions can repaint the physical screen. Plain navigation and
        // passive mouse events cannot, so keep the row cache for those.
        let passive = matches!(&event,Event::Mouse(mouse) if matches!(mouse.kind,MouseEventKind::Moved|MouseEventKind::Up(_)));
        let arrow = matches!(&event,Event::Key(k) if k.modifiers==KeyModifiers::NONE && matches!(k.code,KeyCode::Up|KeyCode::Down));
        if !passive
            && !(arrow
                && !self.dual
                && !searching
                && self.location.is_none()
                && self.expanded_tree.is_none())
        {
            self.frame_cache.invalidate();
            #[cfg(feature = "native-ops")]
            {
                self.graphics_slot.clear()?;
                self.graphics_placed = false;
            }
        }
        let (w, full_h) = terminal::size()?;
        let h = full_h - self.panel_rows(full_h);
        let l = self.layout(w, h);
        if searching || self.location.is_some() {
            let row = if self.dual { h } else { full_h }.saturating_sub(1);
            if matches!(&event, Event::Key(k)
                if k.code == KeyCode::Up
                    && k.modifiers == KeyModifiers::NONE
                    && k.kind == KeyEventKind::Press)
            {
                self.edit_text_keys(model, searching)?;
                return Ok(None);
            }
            if let Event::Mouse(mouse) = &event {
                if mouse.row == row
                    && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE
                {
                    let footer = self.controls(searching, writable, l.width);
                    let width = usize::from(l.width);
                    if crate::dialog_controls::hit(width, mouse.column, footer, "[Keys]") {
                        self.edit_text_keys(model, searching)?;
                        return Ok(None);
                    }
                    let code =
                        if crate::dialog_controls::hit(width, mouse.column, footer, "[Cancel]") {
                            Some(KeyCode::Esc)
                        } else if crate::dialog_controls::hit(
                            width,
                            mouse.column,
                            footer,
                            "[Accept]",
                        ) || crate::dialog_controls::hit(
                            width,
                            mouse.column,
                            footer,
                            "[Go]",
                        ) {
                            Some(KeyCode::Enter)
                        } else {
                            None
                        };
                    if let Some(code) = code {
                        let event = Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
                        if searching {
                            return Ok(Some(event));
                        }
                        self.handle_location_input(&event, model, l)?;
                        return Ok(None);
                    }
                }
            }
        }
        if searching {
            self.menu_focused = false;
            return Ok(Some(event));
        }
        if let Event::Mouse(mouse) = &event {
            if matches!(mouse.kind, MouseEventKind::Down(_)) {
                self.menu_focused = false;
                self.preview_focused = false;
            }
        }
        if let Event::Mouse(mouse) = &event {
            if mouse.row == 0
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
                && reset_button_hit(l.width, mouse.column)
            {
                self.reset_layout();
                return Ok(None);
            }
        }
        #[cfg(feature = "native-ops")]
        if self.handle_terminal_input(&event, model, w, full_h, l)? {
            return Ok(None);
        }
        if self.handle_location_input(&event, model, l)? {
            return Ok(None);
        }
        if self.dual || l.preview == 0 {
            self.preview_focused = false;
        }
        if let Event::Key(key) = &event {
            if key.kind == KeyEventKind::Press
                && key.modifiers == KeyModifiers::CONTROL
                && key.code == KeyCode::Char('o')
            {
                self.choose_panel(model, l)?;
                return Ok(None);
            }
            if key.kind == KeyEventKind::Press
                && key.modifiers == KeyModifiers::CONTROL
                && key.code == KeyCode::Char('r')
            {
                self.resize_panels()?;
                return Ok(None);
            }
            if self.preview_focused && self.preview_keys(*key, l) {
                return Ok(None);
            }
            let columns = if self.view == View::Grid && !self.dual {
                Cells::new(l.end() - l.first(), l.capacity(), self.view, self.zoom).columns
            } else {
                1
            };
            let at_top =
                !self.side_focus && self.expanded_tree.is_none() && model.selected < columns;
            match self.menu_navigation(*key, at_top) {
                MenuNavigation::Pass => (),
                MenuNavigation::Consumed => return Ok(None),
                MenuNavigation::Open => {
                    self.side_focus = false;
                    let Some(selected) = self.menu(None, writable)? else {
                        return Ok(None);
                    };
                    return self.input(selected, model, false, writable);
                }
            }
            if self.handle_view_shortcut(*key) {
                return Ok(None);
            }
        }
        if let Event::Mouse(mouse) = &event {
            if !self.dual && mouse.modifiers == KeyModifiers::CONTROL {
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        self.zoom = (self.zoom + 1).min(3);
                        return Ok(None);
                    }
                    MouseEventKind::ScrollDown => {
                        self.zoom = self.zoom.saturating_sub(1).max(1);
                        return Ok(None);
                    }
                    _ => (),
                }
            }
            if !self.dual
                && mouse.row == 1
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
            {
                let path_width = if self.prefs.toolbar {
                    toolbar_start(l.width).unwrap_or(l.width)
                } else {
                    l.width
                };
                if mouse.column < path_width {
                    let nav = if path_width.saturating_sub(1) >= 52 {
                        12
                    } else {
                        0
                    };
                    if mouse.column < nav {
                        let key = match mouse.column / 4 {
                            0 => KeyCode::Char('['),
                            1 => KeyCode::Char(']'),
                            _ => KeyCode::Left,
                        };
                        return Ok(Some(Event::Key(KeyEvent::new(key, KeyModifiers::NONE))));
                    }
                    if let Some(target) = breadcrumb_hit(
                        &model.directory,
                        mouse.column - nav,
                        path_width.saturating_sub(nav),
                    ) {
                        if target != model.directory {
                            model.go(target)?;
                            self.clear_tab_transients();
                        }
                    }
                    return Ok(None);
                }
                if !self.prefs.toolbar {
                    return Ok(None);
                }
                match toolbar_hit(l.width, mouse.column) {
                    Some(0) => self.start_location(model),
                    Some(1) => {
                        self.expanded_tree = None;
                        self.side_focus = false;
                        return Ok(Some(Event::Key(KeyEvent::new(
                            KeyCode::Char('/'),
                            KeyModifiers::NONE,
                        ))));
                    }
                    Some(2) => self.choose_view(View::Grid),
                    Some(3) => self.choose_view(View::List),
                    Some(4) => self.choose_view(View::Tree),
                    _ => (),
                }
                return Ok(None);
            }
        }
        if let Event::Key(k) = &event {
            if k.modifiers == KeyModifiers::CONTROL
                && matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat)
            {
                match k.code {
                    KeyCode::Char('l') if !self.dual => {
                        self.start_location(model);
                        return Ok(None);
                    }
                    KeyCode::Char('+' | '=') if !self.dual => {
                        self.zoom = (self.zoom + 1).min(3);
                        return Ok(None);
                    }
                    KeyCode::Char('-') if !self.dual => {
                        self.zoom = self.zoom.saturating_sub(1).max(1);
                        return Ok(None);
                    }
                    KeyCode::Char('0') if !self.dual => {
                        self.zoom = 1;
                        return Ok(None);
                    }
                    _ => (),
                }
            }
        }
        if let Event::Key(k) = &event {
            if k.code == KeyCode::F(11)
                && k.modifiers == KeyModifiers::NONE
                && k.kind == KeyEventKind::Press
            {
                self.choose_icons()?;
                return Ok(None);
            }
        }
        if let Event::Key(k) = &event {
            if k.kind == KeyEventKind::Press {
                if k.code == KeyCode::Char('k') && k.modifiers == KeyModifiers::CONTROL {
                    self.expanded_tree = None;
                    self.side_focus = false;
                    let Some(selected) = self.palette(writable)? else {
                        return Ok(None);
                    };
                    return self.input(selected, model, false, writable);
                }
                if k.code == KeyCode::Char(',') && k.modifiers == KeyModifiers::CONTROL {
                    self.expanded_tree = None;
                    self.settings_center(model)?;
                    return Ok(None);
                }
                if k.code == KeyCode::F(11) && k.modifiers == KeyModifiers::SHIFT {
                    self.integrations()?;
                    return Ok(None);
                }
                #[cfg(feature = "native-ops")]
                if k.code == KeyCode::Char('v') && k.modifiers == KeyModifiers::ALT {
                    if !self.prefs.visual_preview {
                        return Err(io::Error::other("Enable Visual Preview in Add-ons first"));
                    }
                    let entry = if let Some(tree) = &self.expanded_tree {
                        tree.rows().get(tree.selected()).map(|r| &r.entry)
                    } else {
                        model.entries.get(model.selected)
                    };
                    if let Some(path) = entry
                        .filter(|e| {
                            !e.directory
                                && !e.symlink
                                && terminal_tree::visual_preview::format(&e.path).is_some()
                        })
                        .map(|e| e.path.clone())
                    {
                        self.suspend_visual_preview();
                        if self.preview_worker.busy() {
                            return Err(io::Error::other("Preview finishing; press Alt+V again"));
                        }
                        crate::visual_ui::show(&path)?;
                    }
                    return Ok(None);
                }
                #[cfg(feature = "native-ops")]
                if k.code == KeyCode::Char('g') && k.modifiers == KeyModifiers::ALT {
                    self.expanded_tree = None;
                    self.side_focus = false;
                    crate::git_ui::show(&model.directory, self.prefs.companions[2])?;
                    model.reload()?;
                    self.pane_switched = true;
                    self.preview_key = None;
                    return Ok(None);
                }
                #[cfg(feature = "native-ops")]
                if k.modifiers == KeyModifiers::ALT
                    && matches!(k.code, KeyCode::Char('e' | 'z'))
                {
                    use terminal_tree::external_tools::Tool;
                    let selected = if let Some(tree) = &self.expanded_tree {
                        tree.rows().get(tree.selected()).map(|r| r.entry.path.clone())
                    } else {
                        model.entries.get(model.selected).map(|e| e.path.clone())
                    };
                    let tool = if k.code == KeyCode::Char('e') {
                        Tool::Eza
                    } else {
                        Tool::SevenZip
                    };
                    self.side_focus = false;
                    crate::tools_ui::show_tool(
                        tool,
                        &model.directory,
                        selected.as_deref(),
                        self.prefs.companions,
                        &mut self.last_tool,
                        self.prefs.show_icons && self.icons == crate::file_icons::Style::Seti,
                    )?;
                    return Ok(None);
                }
                #[cfg(feature = "native-ops")]
                if k.code == KeyCode::Char('p') && k.modifiers == KeyModifiers::CONTROL {
                    self.expanded_tree = None;
                    crate::tools_ui::show_filtered(
                        &model.directory,
                        model.entries.get(model.selected).map(|e| e.path.as_path()),
                        self.prefs.companions,
                        &mut self.last_tool,
                        self.prefs.show_icons && self.icons == crate::file_icons::Style::Seti,
                    )?;
                    return Ok(None);
                }
            }
        }
        if let Event::Key(k) = &event {
            if k.kind == KeyEventKind::Press && k.modifiers.contains(KeyModifiers::CONTROL) {
                match k.code {
                    KeyCode::Char('t') if k.modifiers == KeyModifiers::CONTROL => {
                        self.new_tab(model)?;
                        return Ok(None);
                    }
                    KeyCode::Char('w') if k.modifiers == KeyModifiers::CONTROL => {
                        self.close_tab(model)?;
                        return Ok(None);
                    }
                    KeyCode::Tab | KeyCode::BackTab
                        if k.modifiers == KeyModifiers::CONTROL
                            || k.modifiers == (KeyModifiers::CONTROL | KeyModifiers::SHIFT) =>
                    {
                        let n = self.tabs.len();
                        let index = if k.modifiers.contains(KeyModifiers::SHIFT)
                            || k.code == KeyCode::BackTab
                        {
                            (self.active_tab + n - 1) % n
                        } else {
                            (self.active_tab + 1) % n
                        };
                        self.switch_tab(model, index)?;
                        return Ok(None);
                    }
                    _ => (),
                }
            }
        }
        if let Event::Mouse(mouse) = &event {
            if let Some(divider) = self.dragging {
                match mouse.kind {
                    MouseEventKind::Drag(MouseButton::Left) => {
                        self.resize_drag(divider, mouse.column, l.width, mouse.row, full_h)
                    }
                    MouseEventKind::Up(MouseButton::Left) => {
                        self.resize_drag(divider, mouse.column, l.width, mouse.row, full_h);
                        self.dragging = None;
                    }
                    _ => self.dragging = None,
                }
                return Ok(None);
            }
            if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
            {
                if mouse.row == 2 && l.width >= 8 {
                    let (first, cell, count) = self.tab_slots(l.width);
                    let slot = usize::from(mouse.column / cell);
                    if slot < count {
                        let index = first + slot;
                        if cell >= 12 && self.tabs.len() > 1 && mouse.column % cell >= cell - 3 {
                            if index == self.active_tab {
                                self.close_tab(model)?;
                            } else {
                                self.tabs.remove(index);
                                if index < self.active_tab {
                                    self.active_tab -= 1;
                                }
                            }
                        } else {
                            self.switch_tab(model, index)?;
                        }
                    } else if mouse.column >= count as u16 * cell
                        && mouse.column < count as u16 * cell + 3
                    {
                        self.new_tab(model)?;
                    }
                    return Ok(None);
                }
                if h >= 8 && mouse.row >= 3 && mouse.row < h - 3 {
                    self.dragging = if self.dual {
                        (l.width >= 54
                            && mouse.column == dual_split(l.width, self.prefs.dual_percent))
                        .then_some(Divider::Dual)
                    } else if l.sidebar > 0 && mouse.column == l.sidebar {
                        Some(Divider::Sidebar)
                    } else if l.preview > 0 && mouse.column == l.end() {
                        Some(Divider::Preview)
                    } else {
                        None
                    };
                    if self.dragging.is_some() {
                        return Ok(None);
                    }
                }
            }
        }
        if !self.dual
            && self.expanded_tree.is_none()
            && (self.view == View::List || (self.view == View::Tree && l.end() - l.first() >= 48))
        {
            if let Event::Mouse(mouse) = &event {
                if h >= 8
                    && mouse.row == 3
                    && (l.first()..l.end()).contains(&mouse.column)
                    && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE
                {
                    let order = list_sort_hit(
                        mouse.column - l.first(),
                        l.end() - l.first(),
                        self.prefs.list_details,
                    );
                    model.set_view(model.hidden, order, model.kind_filter, model.query.clone())?;
                    self.pane_switched = true;
                    self.side_focus = false;
                    self.expanded_tree = None;
                    self.preview_key = None;
                    return Ok(None);
                }
            }
        }
        if !self.dual && l.preview > 0 {
            if let Event::Key(k) = &event {
                if k.kind == KeyEventKind::Press
                    && k.modifiers == KeyModifiers::ALT
                    && k.code == KeyCode::Char('p')
                {
                    self.preview_mode = (self.preview_mode + 1) % 3;
                    self.preview_key = None;
                    self.preview_scroll = 0;
                    return Ok(None);
                }
            }
            if let Event::Mouse(mouse) = &event {
                if mouse.column > l.end() && mouse.column < l.width && preview_hit_row(h, mouse.row)
                {
                    if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                        self.preview_focused = true;
                        self.side_focus = false;
                    }
                    if mouse.row == 3
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && mouse.modifiers == KeyModifiers::NONE
                    {
                        let pos = mouse.column.saturating_sub(l.end() + 1);
                        if l.preview >= 46 && pos >= 37 {
                            #[cfg(feature = "native-ops")]
                            return self.input(
                                Event::Key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::ALT)),
                                model,
                                searching,
                                writable,
                            );
                        }
                        self.preview_mode = if l.preview >= 46 && (16..37).contains(&pos) {
                            ((pos - 16) / 7).min(2) as u8
                        } else {
                            (self.preview_mode + 1) % 3
                        };
                        self.preview_key = None;
                        self.preview_scroll = 0;
                        return Ok(None);
                    }
                    #[cfg(feature = "native-ops")]
                    if let Some(frame) = &self.visual_frame {
                        let page = match mouse.kind {
                            MouseEventKind::ScrollDown => {
                                self.visual_page.saturating_add(1).min(frame.pages)
                            }
                            MouseEventKind::ScrollUp => self.visual_page.saturating_sub(1).max(1),
                            _ => self.visual_page,
                        };
                        if page != self.visual_page {
                            self.visual_page = page;
                            self.preview_lines.clear();
                        }
                        return Ok(None);
                    }
                    match mouse.kind {
                        MouseEventKind::ScrollDown => {
                            self.preview_scroll = (self.preview_scroll + 3)
                                .min(self.preview_lines.len().saturating_sub(l.capacity()))
                        }
                        MouseEventKind::ScrollUp => {
                            self.preview_scroll = self.preview_scroll.saturating_sub(3)
                        }
                        _ => (),
                    }
                    return Ok(None);
                }
            }
        }
        if self.expanded_input(&event, model, l)? {
            return Ok(None);
        }
        match event {
            Event::Mouse(mouse) => self.handle_mouse_input(mouse, model, full_h, l, writable),
            Event::Key(key) => self.handle_key_input(key, model, l, writable),
            other => Ok(Some(other)),
        }
    }

    fn choose_panel(&mut self, model: &mut Model, l: Layout) -> io::Result<()> {
        let mut labels = vec!["Files".to_owned()];
        if self.dual {
            labels.push("Other file pane".into());
        } else {
            if l.sidebar > 0 {
                labels.push("Places / sidebar".into());
            }
            if l.preview > 0 {
                labels.push("Preview".into());
            }
        }
        let Some(index) = crate::choose_menu("Focus panel", &labels)? else {
            return Ok(());
        };
        self.menu_focused = false;
        self.side_focus = false;
        self.preview_focused = false;
        self.expanded_tree = None;
        self.last_file_click = None;
        match labels[index].as_str() {
            "Places / sidebar" => self.side_focus = true,
            "Preview" => self.preview_focused = true,
            "Other file pane" => self.switch_pane(model)?,
            _ => (),
        }
        Ok(())
    }

    fn preview_keys(&mut self, key: KeyEvent, l: Layout) -> bool {
        if key.modifiers != KeyModifiers::NONE || key.kind == KeyEventKind::Release {
            return false;
        }
        let max = self.preview_lines.len().saturating_sub(l.capacity());
        match key.code {
            KeyCode::Left | KeyCode::Esc => self.preview_focused = false,
            KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown => {
                let forward = matches!(key.code, KeyCode::Down | KeyCode::PageDown);
                #[cfg(feature = "native-ops")]
                if let Some(frame) = &self.visual_frame {
                    let page = if forward {
                        self.visual_page.saturating_add(1).min(frame.pages)
                    } else {
                        self.visual_page.saturating_sub(1).max(1)
                    };
                    if page != self.visual_page {
                        self.visual_page = page;
                        self.preview_lines.clear();
                    }
                    return true;
                }
                let step = if matches!(key.code, KeyCode::PageUp | KeyCode::PageDown) {
                    l.capacity()
                } else {
                    1
                };
                self.preview_scroll = if forward {
                    self.preview_scroll.saturating_add(step).min(max)
                } else {
                    self.preview_scroll.saturating_sub(step)
                };
            }
            KeyCode::Home => self.preview_scroll = 0,
            KeyCode::End => self.preview_scroll = max,
            _ => {
                self.preview_focused = false;
                return false;
            }
        }
        true
    }

    fn handle_view_shortcut(&mut self, key: KeyEvent) -> bool {
        if key.kind == KeyEventKind::Press && key.modifiers == KeyModifiers::ALT && !self.dual {
            match key.code {
                KeyCode::Char('=') => self.zoom = (self.zoom + 1).min(3),
                KeyCode::Char('-') => self.zoom = self.zoom.saturating_sub(1).max(1),
                _ => return false,
            }
            return true;
        }
        if key.kind != KeyEventKind::Press
            || (key.modifiers != KeyModifiers::NONE && key.modifiers != KeyModifiers::CONTROL)
        {
            return false;
        }
        match key.code {
            KeyCode::Char('1') => self.choose_view(View::Grid),
            KeyCode::Char('2') => self.choose_view(View::List),
            KeyCode::Char('3') => self.choose_view(View::Tree),
            KeyCode::Char('0') if key.modifiers == KeyModifiers::NONE => self.reset_layout(),
            _ => return false,
        }
        true
    }

    // Guided controls leave focus in the file manager. No raw shell key is
    // repurposed as menu navigation while the shell has keyboard focus.
    #[cfg(feature = "native-ops")]
    fn terminal_controls(
        &mut self,
        model: &mut Model,
        w: u16,
        full_h: u16,
        l: Layout,
    ) -> io::Result<()> {
        let labels = [
            "Insert text (does not send Enter)".into(),
            "Send Enter / run input".into(),
            "Send Backspace".into(),
            "Send Up (history / application)".into(),
            "Send Down (history / application)".into(),
            "Send Left".into(),
            "Send Right".into(),
            "Send Escape".into(),
            "Send Ctrl+C (interrupt)".into(),
            "Scroll output up".into(),
            "Scroll output down".into(),
            "Start or close interactive shell".into(),
        ];
        if full_h < 16 {
            return Err(io::Error::other("terminal panel needs at least 16 rows"));
        }
        let Some(index) = crate::choose_menu("Terminal controls | Esc returns to files", &labels)?
        else {
            return Ok(());
        };
        self.prefs.terminal_visible = true;
        match index {
            0 => {
                if let Some(text) = crate::text_prompt::prompt("Insert terminal text:")? {
                    self.terminal_panel.insert_text(&text)?;
                }
            }
            1..=8 => {
                let code = [
                    KeyCode::Enter,
                    KeyCode::Backspace,
                    KeyCode::Up,
                    KeyCode::Down,
                    KeyCode::Left,
                    KeyCode::Right,
                    KeyCode::Esc,
                    KeyCode::Char('c'),
                ][index - 1];
                let mods = if index == 8 {
                    KeyModifiers::CONTROL
                } else {
                    KeyModifiers::NONE
                };
                self.terminal_panel
                    .input(KeyEvent::new(code, mods), &model.directory)?;
            }
            9 | 10 => self.terminal_panel.scroll(index == 9),
            11 => {
                let event = Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::ALT));
                self.handle_terminal_input(&event, model, w, full_h, l)?;
            }
            _ => (),
        }
        self.terminal_panel.focused = false;
        self.frame_cache.invalidate();
        Ok(())
    }

    #[cfg(feature = "native-ops")]
    fn handle_terminal_input(
        &mut self,
        event: &Event,
        model: &mut Model,
        w: u16,
        full_h: u16,
        l: Layout,
    ) -> io::Result<bool> {
        let (terminal_left, terminal_top, terminal_width, terminal_rows) =
            self.terminal_rect(full_h, l);
        if terminal_rows == 0 || terminal_width < 4 {
            self.terminal_panel.focused = false;
        }
        if let Event::Mouse(mouse) = event {
            if self.location.is_none()
                && mouse.row == 0
                && l.width >= 83
                && (78..83).contains(&mouse.column)
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
            {
                self.terminal_panel.focused = false;
                self.expanded_tree = None;
                self.side_focus = false;
                crate::git_ui::show(&model.directory, self.prefs.companions[2])?;
                model.reload()?;
                self.pane_switched = true;
                self.preview_key = None;
                return Ok(true);
            }
            if matches!(self.dragging, Some(Divider::Terminal)) {
                match mouse.kind {
                    MouseEventKind::Drag(MouseButton::Left) => self.resize_drag(
                        Divider::Terminal,
                        mouse.column,
                        l.width,
                        mouse.row,
                        full_h,
                    ),
                    MouseEventKind::Up(MouseButton::Left) => {
                        self.resize_drag(
                            Divider::Terminal,
                            mouse.column,
                            l.width,
                            mouse.row,
                            full_h,
                        );
                        self.dragging = None;
                    }
                    _ => self.dragging = None,
                }
                return Ok(true);
            }
            if self.location.is_none()
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.modifiers == KeyModifiers::NONE
            {
                if mouse.row == 0 && l.width >= 75 && mouse.column >= 63 && mouse.column < 75 {
                    self.prefs.terminal_visible = !self.prefs.terminal_visible;
                    self.terminal_panel.focused = false;
                    return Ok(true);
                }
                if terminal_rows > 0
                    && mouse.row == terminal_top
                    && terminal_width >= 60
                    && (l.width - 17..l.width - 10).contains(&mouse.column)
                {
                    self.terminal_panel.focused = !self.terminal_panel.focused;
                    self.side_focus = false;
                    self.menu_focused = false;
                    self.preview_focused = false;
                    return Ok(true);
                }
                if terminal_rows > 0
                    && mouse.row == terminal_top
                    && terminal_width >= 48
                    && mouse.column >= l.width - 9
                    && mouse.column < l.width - 1
                {
                    self.dragging = Some(Divider::Terminal);
                    return Ok(true);
                }
            }
        }
        if self.location.is_none() {
            if let Event::Key(k) = event {
                if k.modifiers == KeyModifiers::ALT
                    && matches!(k.code, KeyCode::Char('s' | 'h' | 't'))
                    && k.kind != KeyEventKind::Press
                {
                    return Ok(true);
                }
                if k.kind == KeyEventKind::Press && k.modifiers == KeyModifiers::ALT {
                    match k.code {
                        KeyCode::Char('m') if !self.terminal_panel.focused => {
                            self.terminal_controls(model, w, full_h, l)?;
                            return Ok(true);
                        }
                        KeyCode::Char('s') => {
                            if self.terminal_panel.interactive() {
                                if crate::choose(
                                    "Close interactive shell? Running jobs may be interrupted",
                                    &["Cancel".into(), "Close shell".into()],
                                )? == Some(1)
                                {
                                    self.terminal_panel.close_shell();
                                    model.reload()?;
                                    self.pane_switched = true;
                                    self.preview_key = None;
                                }
                            } else {
                                if full_h < 16 {
                                    return Err(io::Error::other(
                                        "terminal panel needs at least 16 rows",
                                    ));
                                }
                                if crate::choose(
                                    "Interactive shell uses OS permissions, outside file journal",
                                    &["Cancel".into(), "Start Bash PTY".into()],
                                )? == Some(1)
                                {
                                    self.prefs.terminal_visible = true;
                                    let (_, _, width, rows) = self.terminal_rect(
                                        full_h,
                                        self.layout(w, full_h - self.panel_rows(full_h)),
                                    );
                                    self.terminal_panel.start_shell(
                                        &model.directory,
                                        crate::terminal_panel::content_width(width),
                                        rows.saturating_sub(3),
                                    )?;
                                    self.side_focus = false;
                                }
                            }
                            return Ok(true);
                        }
                        KeyCode::Char('h') => {
                            self.prefs.terminal_visible = !self.prefs.terminal_visible;
                            self.terminal_panel.focused = false;
                            return Ok(true);
                        }
                        KeyCode::Char('t') => {
                            self.prefs.terminal_visible = true;
                            if self.panel_rows(full_h) == 0 {
                                return Err(io::Error::other(
                                    "terminal panel needs at least 16 rows",
                                ));
                            }
                            self.terminal_panel.focused = !self.terminal_panel.focused;
                            self.side_focus = false;
                            return Ok(true);
                        }
                        _ => (),
                    }
                }
                if self.terminal_panel.focused {
                    self.terminal_panel.input(*k, &model.directory)?;
                    return Ok(true);
                }
            }
            if let Event::Mouse(mouse) = event {
                if terminal_rows > 0
                    && mouse.column >= terminal_left
                    && mouse.column < terminal_left + terminal_width
                    && mouse.row >= terminal_top
                    && mouse.row < terminal_top + terminal_rows
                {
                    match mouse.kind {
                        MouseEventKind::Down(MouseButton::Left)
                            if mouse.row == terminal_top
                                && mouse.column > terminal_left
                                && mouse.column - terminal_left < 7 =>
                        {
                            self.prefs.terminal_visible = false;
                            self.terminal_panel.focused = false;
                        }
                        MouseEventKind::Down(MouseButton::Left) => {
                            self.terminal_panel.focused = true;
                            self.side_focus = false;
                        }
                        MouseEventKind::ScrollUp => self.terminal_panel.scroll(true),
                        MouseEventKind::ScrollDown => self.terminal_panel.scroll(false),
                        _ => (),
                    }
                    return Ok(true);
                }
                if self.terminal_panel.focused && matches!(mouse.kind, MouseEventKind::Down(_)) {
                    self.terminal_panel.focused = false;
                }
            }
        }
        Ok(false)
    }

    fn edit_text_keys(&mut self, model: &mut Model, searching: bool) -> io::Result<()> {
        if searching {
            let original = crate::line_edit::LineEdit::new(model.query.clone());
            if let Some(edit) = crate::mouse_keyboard::edit(&original, "Filter", 4096)? {
                model.set_view(
                    model.hidden,
                    model.order,
                    model.kind_filter,
                    edit.into_string(),
                )?;
            }
        } else if let Some(original) = &self.location {
            if let Some(edit) = crate::mouse_keyboard::edit(original, "Location", 4096)? {
                self.location = Some(edit);
            }
        }
        self.frame_cache.invalidate();
        Ok(())
    }

    fn handle_location_input(
        &mut self,
        event: &Event,
        model: &mut Model,
        l: Layout,
    ) -> io::Result<bool> {
        if let Some(input) = &mut self.location {
            match event {
                Event::Key(k) if matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                    match k.code {
                        KeyCode::Esc => self.location = None,
                        KeyCode::Char('l' | 'c') if k.modifiers == KeyModifiers::CONTROL => {
                            self.location = None
                        }
                        KeyCode::Enter if k.kind == KeyEventKind::Press => {
                            if input.as_str().is_empty() {
                                return Ok(true);
                            }
                            let input = input.as_str();
                            let path = if input == "~" || input.starts_with("~/") {
                                crate::platform::home_dir()
                                    .ok_or_else(|| io::Error::other("home unavailable"))?
                                    .join(input.strip_prefix("~/").unwrap_or(""))
                            } else {
                                model.directory.join(input)
                            };
                            model.go(path.canonicalize()?)?;
                            self.location = None;
                            self.preview_key = None;
                        }
                        _ => input.edit(*k, 4096),
                    }
                }
                Event::Mouse(mouse)
                    if mouse.row == 1
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && toolbar_hit(l.width, mouse.column) == Some(0) =>
                {
                    self.location = None
                }
                Event::Mouse(mouse)
                    if mouse.row == 1
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && mouse.modifiers == KeyModifiers::NONE =>
                {
                    let path_width = if self.prefs.toolbar {
                        toolbar_start(l.width).unwrap_or(l.width)
                    } else {
                        l.width
                    };
                    if (10..path_width).contains(&mouse.column) {
                        input.click(
                            usize::from(mouse.column - 10),
                            usize::from(path_width.saturating_sub(10)),
                        );
                    }
                }
                _ => (),
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn handle_mouse_input(
        &mut self,
        mouse: MouseEvent,
        model: &mut Model,
        full_h: u16,
        l: Layout,
        writable: bool,
    ) -> io::Result<Option<Event>> {
        let h = l.height;
        if mouse.kind == MouseEventKind::Down(MouseButton::Left)
            && mouse.row == 0
            && mouse.modifiers == KeyModifiers::NONE
        {
            if mouse.column < 13 && mouse.modifiers == KeyModifiers::NONE {
                self.side_focus = false;
                let Some(selected) = self.menu(None, writable)? else {
                    return Ok(None);
                };
                return self.input(selected, model, false, writable);
            }
            if let Some((i, _)) = MENUS
                .iter()
                .enumerate()
                .find(|(_, (name, x))| mouse.column >= *x && mouse.column < *x + name.len() as u16)
            {
                self.side_focus = false;
                let Some(selected) = self.menu(Some(i), writable)? else {
                    return Ok(None);
                };
                return self.input(selected, model, false, writable);
            }
            return Ok(None);
        }
        if self.dual {
            let width = l.width;
            if h < 8 || mouse.row < 3 || mouse.row >= h - 3 || mouse.column >= width {
                return Ok(None);
            }
            if width >= 54 {
                let split = dual_split(width, self.prefs.dual_percent);
                if mouse.column == split {
                    return Ok(None);
                }
                let right = mouse.column > split;
                if right != self.active_right {
                    if matches!(
                        mouse.kind,
                        MouseEventKind::Down(MouseButton::Left | MouseButton::Right)
                    ) {
                        // Focus first; never dispatch an action against rows that
                        // may change when the inactive pane is refreshed.
                        self.switch_pane(model)?;
                    }
                    return Ok(None);
                }
            }
            if mouse.row == 3 {
                return Ok(None);
            }
            let index = model.top + usize::from(mouse.row - 4);
            match mouse.kind {
                MouseEventKind::ScrollUp => model.shift(-1),
                MouseEventKind::ScrollDown => model.shift(1),
                MouseEventKind::Down(MouseButton::Left | MouseButton::Right)
                    if index < model.entries.len() =>
                {
                    model.selected = index;
                    if mouse.kind == MouseEventKind::Down(MouseButton::Right)
                        && mouse.modifiers == KeyModifiers::NONE
                    {
                        return self.context_menu(writable);
                    }
                    if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && mouse.modifiers == KeyModifiers::NONE
                        && self.file_double_click(mouse, model)
                    {
                        return Ok(Some(Event::Key(KeyEvent::new(
                            KeyCode::Enter,
                            KeyModifiers::NONE,
                        ))));
                    }
                    if writable
                        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                        && mouse.modifiers == KeyModifiers::CONTROL
                    {
                        return Ok(Some(Event::Key(KeyEvent::new(
                            KeyCode::Char(' '),
                            KeyModifiers::NONE,
                        ))));
                    }
                }
                _ => (),
            }
            return Ok(None);
        }
        if l.sidebar > 0
            && mouse.column < l.sidebar
            && mouse.row >= 4
            && h >= 8
            && mouse.row < full_h - 3
        {
            self.side_focus = true;
            match mouse.kind {
                MouseEventKind::ScrollUp => self.move_side(false),
                MouseEventKind::ScrollDown => self.move_side(true),
                MouseEventKind::Down(MouseButton::Left)
                    if mouse.modifiers == KeyModifiers::NONE =>
                {
                    let i = self.side_top + usize::from(mouse.row - 4);
                    if self.places.get(i).is_some_and(|p| p.1.is_some()) {
                        self.side_cursor = i;
                        self.open_side(model)?;
                    }
                }
                _ => (),
            }
            return Ok(None);
        }
        if l.file_row(mouse.column, mouse.row).is_some() {
            self.side_focus = false;
            let cells = Cells::new(l.end() - l.first(), l.capacity(), self.view, self.zoom);
            match mouse.kind {
                MouseEventKind::ScrollUp => model.shift(-(cells.columns as isize)),
                MouseEventKind::ScrollDown => model.shift(cells.columns as isize),
                MouseEventKind::Down(MouseButton::Left | MouseButton::Right) => {
                    if let Some(offset) =
                        cells.hit(mouse.column - l.first(), usize::from(mouse.row - 4))
                    {
                        let index = model.top + offset;
                        if index < model.entries.len() {
                            model.selected = index;
                            if mouse.kind == MouseEventKind::Down(MouseButton::Right)
                                && mouse.modifiers == KeyModifiers::NONE
                            {
                                return self.context_menu(writable);
                            }
                            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                                if writable && mouse.modifiers == KeyModifiers::CONTROL {
                                    return Ok(Some(Event::Key(KeyEvent::new(
                                        KeyCode::Char(' '),
                                        KeyModifiers::NONE,
                                    ))));
                                }
                                if mouse.modifiers == KeyModifiers::NONE
                                    && self.view == View::Tree
                                    && mouse.column < l.first() + 4
                                {
                                    self.last_file_click = None;
                                    self.expand_current(model)?;
                                } else if mouse.modifiers == KeyModifiers::NONE
                                    && self.file_double_click(mouse, model)
                                {
                                    return Ok(Some(Event::Key(KeyEvent::new(
                                        KeyCode::Enter,
                                        KeyModifiers::NONE,
                                    ))));
                                }
                            }
                        }
                    }
                }
                _ => (),
            }
            return Ok(None);
        }
        Ok(None)
    }

    fn handle_key_input(
        &mut self,
        key: KeyEvent,
        model: &mut Model,
        l: Layout,
        writable: bool,
    ) -> io::Result<Option<Event>> {
        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return Ok(None);
        }
        let code = key.code;
        // Modified keys must never accidentally dispatch a plain destructive shortcut.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            if key.modifiers != KeyModifiers::CONTROL || key.kind != KeyEventKind::Press {
                return Ok(None);
            }
            let mapped = match code {
                KeyCode::Char('q') => Some(KeyCode::Char('q')),
                KeyCode::Char('c') if writable => Some(KeyCode::Char('c')),
                KeyCode::Char('x') if writable => Some(KeyCode::Char('x')),
                KeyCode::Char('v') if writable => Some(KeyCode::Char('v')),
                KeyCode::Char('a') if writable => Some(KeyCode::Char('a')),
                KeyCode::Char('z') if writable => Some(KeyCode::Char('u')),
                KeyCode::Char('f') => Some(KeyCode::Char('/')),
                KeyCode::Char('l') => Some(KeyCode::Char('g')),
                KeyCode::Char('c') | KeyCode::Char('p') => {
                    self.side_focus = false;
                    return Ok(Some(Event::Key(key)));
                }
                _ => None,
            };
            if let Some(code) = mapped {
                self.side_focus = false;
                return Ok(Some(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
            }
            return Ok(None);
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            if key.modifiers != KeyModifiers::ALT || key.kind != KeyEventKind::Press {
                return Ok(None);
            }
            let mapped = match code {
                KeyCode::Left => Some(KeyCode::Char('[')),
                KeyCode::Right => Some(KeyCode::Char(']')),
                _ => None,
            };
            self.side_focus = false;
            return Ok(mapped.map(|code| Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
        }
        // Modal and state-changing actions are press-only, including aliases
        // that would otherwise turn a repeated input into a fresh key press.
        if key.kind == KeyEventKind::Repeat
            && !matches!(
                code,
                KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
            )
        {
            return Ok(None);
        }
        let supported = key.modifiers == KeyModifiers::NONE
            || (key.modifiers == KeyModifiers::SHIFT
                && (matches!(code, KeyCode::F(8) | KeyCode::F(10) | KeyCode::BackTab)
                    || matches!(code, KeyCode::Char(c) if c.is_ascii_uppercase() || c == '?')));
        if !supported {
            return Ok(None);
        }
        if code == KeyCode::F(10) && key.kind == KeyEventKind::Press {
            self.side_focus = false;
            let selected = match key.modifiers {
                KeyModifiers::SHIFT => self.context_menu(writable)?,
                KeyModifiers::NONE => self.menu(None, writable)?,
                _ => None,
            };
            let Some(selected) = selected else {
                return Ok(None);
            };
            return self.input(selected, model, false, writable);
        }
        if code == KeyCode::F(8) && key.modifiers == KeyModifiers::NONE {
            if key.kind == KeyEventKind::Press {
                self.toggle_dual(model)?;
            }
            return Ok(None);
        }
        if code == KeyCode::F(8) && key.modifiers == KeyModifiers::SHIFT {
            self.side_focus = false;
            if cfg!(feature = "native-ops") {
                return Ok(Some(Event::Key(KeyEvent::new(
                    KeyCode::F(8),
                    KeyModifiers::NONE,
                ))));
            }
            return Ok(None);
        }
        if code == KeyCode::Tab || code == KeyCode::BackTab {
            if self.dual {
                if key.kind == KeyEventKind::Press {
                    self.switch_pane(model)?;
                }
            } else {
                self.side_focus = l.sidebar > 0 && !self.side_focus;
            }
            return Ok(None);
        }
        if code == KeyCode::F(9) {
            if self.dual {
                self.dual = false;
                self.preview_enabled = true;
            } else {
                self.preview_enabled = !self.preview_enabled;
            }
            self.preview_key = None;
            return Ok(None);
        }
        if code == KeyCode::F(5) {
            self.metadata_cache.borrow_mut().clear();
            self.preview_key = None;
            self.refresh_places();
        }
        if self.side_focus {
            match code {
                KeyCode::Up => {
                    let before = self.side_cursor;
                    self.move_side(false);
                    if self.side_cursor == before && key.kind == KeyEventKind::Press {
                        self.side_focus = false;
                        self.menu_focused = true;
                    }
                }
                KeyCode::Down => self.move_side(true),
                KeyCode::Enter | KeyCode::Right => self.open_side(model)?,
                KeyCode::Esc | KeyCode::Left => self.side_focus = false,
                KeyCode::Char('q') => return Ok(Some(Event::Key(key))),
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Ok(Some(Event::Key(key)))
                }
                _ => (),
            }
            return Ok(None);
        }
        if key.modifiers == KeyModifiers::NONE && code == KeyCode::Char('b') {
            if !self.bookmarks.contains(&model.directory) && self.bookmarks.len() < 64 {
                self.bookmarks.push(model.directory.clone());
                self.refresh_places();
            }
            return Ok(None);
        }
        if code == KeyCode::Char('B') {
            let labels: Vec<_> = self
                .bookmarks
                .iter()
                .map(|p| display_name(p.as_os_str()))
                .collect();
            if let Some(i) = crate::choose("Session bookmarks / Saved locations", &labels)? {
                model.go(self.bookmarks[i].clone())?;
            }
            return Ok(None);
        }
        if !self.dual && key.modifiers == KeyModifiers::NONE {
            let cells = Cells::new(l.end() - l.first(), l.capacity(), self.view, self.zoom);
            match code {
                KeyCode::Right if self.view == View::Tree => {
                    self.expand_current(model)?;
                    return Ok(None);
                }
                KeyCode::Up if self.view == View::Grid => {
                    model.shift(-(cells.columns as isize));
                    return Ok(None);
                }
                KeyCode::Down if self.view == View::Grid => {
                    model.shift(cells.columns as isize);
                    return Ok(None);
                }
                KeyCode::Left if self.view == View::Grid => {
                    model.shift(-1);
                    return Ok(None);
                }
                KeyCode::Right if self.view == View::Grid => {
                    model.shift(1);
                    return Ok(None);
                }
                KeyCode::PageUp => {
                    model.shift(-(cells.capacity() as isize));
                    return Ok(None);
                }
                KeyCode::PageDown => {
                    model.shift(cells.capacity() as isize);
                    return Ok(None);
                }
                _ => (),
            }
        }
        let replacement = match code {
            KeyCode::F(4) if writable => Some(KeyCode::F(6)),
            KeyCode::Backspace => Some(KeyCode::Left),
            KeyCode::Null => return Ok(None),
            _ => None,
        };
        if let Some(code) = replacement {
            return Ok(Some(Event::Key(KeyEvent::new(code, KeyModifiers::NONE))));
        }
        Ok(Some(Event::Key(key)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::tests::Fixture;

    #[test]
    fn arrow_menu_focus_does_not_open_on_repeat_or_trap_navigation() {
        let mut state = State::new(None);
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        let repeat = KeyEvent::new_with_kind(KeyCode::Up, KeyModifiers::NONE, KeyEventKind::Repeat);
        assert_eq!(state.menu_navigation(repeat, true), MenuNavigation::Pass);
        assert_eq!(
            state.menu_navigation(key(KeyCode::Up), false),
            MenuNavigation::Pass
        );
        assert_eq!(
            state.menu_navigation(key(KeyCode::Up), true),
            MenuNavigation::Consumed
        );
        assert!(state.menu_focused);
        assert_eq!(
            state.menu_navigation(repeat, true),
            MenuNavigation::Consumed
        );
        assert_eq!(
            state.menu_navigation(key(KeyCode::Down), true),
            MenuNavigation::Consumed
        );
        assert!(!state.menu_focused);
        assert_eq!(
            state.menu_navigation(key(KeyCode::Up), true),
            MenuNavigation::Consumed
        );
        assert_eq!(
            state.menu_navigation(key(KeyCode::Right), true),
            MenuNavigation::Open
        );
        assert!(!state.menu_focused);
    }

    #[test]
    fn terminal_compatible_view_keys_and_reset() {
        let mut state = State::new(None);
        for (digit, view) in [('1', View::Grid), ('2', View::List), ('3', View::Tree)] {
            assert!(
                state.handle_view_shortcut(KeyEvent::new(KeyCode::Char(digit), KeyModifiers::NONE))
            );
            assert_eq!(state.view, view);
        }
        state.zoom = 3;
        state.prefs.sidebar = false;
        state.dual = true;
        state.dragging = Some(Divider::Dual);
        assert!(state.handle_view_shortcut(KeyEvent::new(KeyCode::Char('0'), KeyModifiers::NONE)));
        assert_eq!(state.zoom, 1);
        assert_eq!(state.view, View::Tree);
        assert!(!state.dual);
        assert!(state.dragging.is_none());
        assert!(state.prefs.sidebar);
        assert!(!state.preview_enabled);
        assert!(!state.prefs.terminal_visible);
    }

    #[test]
    fn modified_write_shortcuts_remain_scoped() {
        let f = Fixture::new();
        let mut model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        let l = Layout::new(120, 26, true);
        let cut = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
        for mods in [
            KeyModifiers::CONTROL | KeyModifiers::ALT,
            KeyModifiers::CONTROL | KeyModifiers::SHIFT,
        ] {
            assert_eq!(
                state
                    .handle_key_input(KeyEvent::new(KeyCode::Char('x'), mods), &mut model, l, true)
                    .unwrap(),
                None
            );
        }
        let repeat = KeyEvent::new_with_kind(
            KeyCode::Char('x'),
            KeyModifiers::CONTROL,
            KeyEventKind::Repeat,
        );
        assert_eq!(
            state.handle_key_input(repeat, &mut model, l, true).unwrap(),
            None
        );
        assert_eq!(
            state.handle_key_input(cut, &mut model, l, false).unwrap(),
            None
        );
        assert_eq!(
            state.handle_key_input(cut, &mut model, l, true).unwrap(),
            Some(Event::Key(KeyEvent::new(
                KeyCode::Char('x'),
                KeyModifiers::NONE
            )))
        );
        let delete = KeyEvent::new(KeyCode::Delete, KeyModifiers::ALT);
        assert_eq!(
            state.handle_key_input(delete, &mut model, l, true).unwrap(),
            None
        );
        let release =
            KeyEvent::new_with_kind(KeyCode::Delete, KeyModifiers::NONE, KeyEventKind::Release);
        assert_eq!(
            state
                .handle_key_input(release, &mut model, l, true)
                .unwrap(),
            None
        );
    }

    #[test]
    fn modal_aliases_and_view_toggles_require_intended_key_presses() {
        let f = Fixture::new();
        let mut model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        let l = Layout::new(120, 26, true);
        let preview = state.preview_enabled;
        for code in [
            KeyCode::F(4),
            KeyCode::F(5),
            KeyCode::F(8),
            KeyCode::F(9),
            KeyCode::F(10),
            KeyCode::Tab,
            KeyCode::Backspace,
            KeyCode::Char('B'),
            KeyCode::Char('D'),
        ] {
            let key = KeyEvent::new_with_kind(code, KeyModifiers::NONE, KeyEventKind::Repeat);
            assert_eq!(
                state.handle_key_input(key, &mut model, l, true).unwrap(),
                None
            );
        }
        for code in [
            KeyCode::F(4),
            KeyCode::F(5),
            KeyCode::F(9),
            KeyCode::Tab,
            KeyCode::Backspace,
            KeyCode::Char('x'),
        ] {
            let key = KeyEvent::new(code, KeyModifiers::SHIFT);
            assert_eq!(
                state.handle_key_input(key, &mut model, l, true).unwrap(),
                None
            );
        }
        assert_eq!(state.preview_enabled, preview);
        assert!(!state.side_focus);
        let key = KeyEvent::new(KeyCode::F(4), KeyModifiers::NONE);
        assert_eq!(
            state.handle_key_input(key, &mut model, l, true).unwrap(),
            Some(Event::Key(KeyEvent::new(KeyCode::F(6), KeyModifiers::NONE)))
        );
        let key = KeyEvent::new(KeyCode::Char('D'), KeyModifiers::SHIFT);
        assert_eq!(
            state.handle_key_input(key, &mut model, l, true).unwrap(),
            Some(Event::Key(key))
        );
    }

    #[test]
    fn zoom_shortcuts_are_bounded_and_ignore_repeat() {
        let mut state = State::new(None);
        let increase = KeyEvent::new(KeyCode::Char('='), KeyModifiers::ALT);
        let decrease = KeyEvent::new(KeyCode::Char('-'), KeyModifiers::ALT);
        for _ in 0..5 {
            assert!(state.handle_view_shortcut(increase));
        }
        assert_eq!(state.zoom, 3);
        for _ in 0..5 {
            assert!(state.handle_view_shortcut(decrease));
        }
        assert_eq!(state.zoom, 1);
        let repeat =
            KeyEvent::new_with_kind(KeyCode::Char('='), KeyModifiers::ALT, KeyEventKind::Repeat);
        assert!(!state.handle_view_shortcut(repeat));
        assert_eq!(state.zoom, 1);
    }

    #[test]
    fn location_consumes_keys_until_cancelled() {
        let f = Fixture::new();
        let mut model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        let l = Layout::new(120, 26, true);
        state.location = Some(crate::line_edit::LineEdit::default());
        let key = Event::Key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(state.handle_location_input(&key, &mut model, l).unwrap());
        assert_eq!(
            state.location.as_ref().map(|input| input.as_str()),
            Some("q")
        );
        let cancel = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(state.handle_location_input(&cancel, &mut model, l).unwrap());
        assert!(state.location.is_none());
        assert!(!state.handle_location_input(&key, &mut model, l).unwrap());
        assert_eq!(model.directory, f.0);
    }

    #[test]
    fn preview_focus_scrolls_without_changing_file_selection() {
        let mut state = State::new(None);
        let l = Layout::new(120, 26, true);
        state.preview_focused = true;
        state.preview_lines = vec!["line".into(); 50];
        let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert!(state.preview_keys(key(KeyCode::Down), l));
        assert_eq!(state.preview_scroll, 1);
        assert!(state.preview_keys(key(KeyCode::End), l));
        assert_eq!(state.preview_scroll, 50 - l.capacity());
        assert!(state.preview_keys(key(KeyCode::Left), l));
        assert!(!state.preview_focused);
    }

    #[test]
    fn double_click_requires_same_file_and_cell() {
        let f = Fixture::new();
        std::fs::write(f.0.join("first"), b"a").unwrap();
        std::fs::write(f.0.join("second"), b"b").unwrap();
        let mut model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        let mut mouse = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 24,
            row: 4,
            modifiers: KeyModifiers::NONE,
        };
        assert!(!state.file_double_click(mouse, &model));
        assert!(state.file_double_click(mouse, &model));
        assert!(!state.file_double_click(mouse, &model));
        mouse.column += 1;
        assert!(!state.file_double_click(mouse, &model));
        model.selected = 1;
        assert!(!state.file_double_click(mouse, &model));
        assert!(state.file_double_click(mouse, &model));
    }

    #[test]
    fn mouse_selection_respects_bounds_and_write_permission() {
        let f = Fixture::new();
        std::fs::write(f.0.join("first"), b"a").unwrap();
        std::fs::write(f.0.join("second"), b"b").unwrap();
        let mut model = Model::new(f.0.clone()).unwrap();
        let mut state = State::new(None);
        let l = Layout::new(120, 26, true);
        let mut click = MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: u16::MAX,
            row: u16::MAX,
            modifiers: KeyModifiers::CONTROL,
        };
        assert_eq!(
            state
                .handle_mouse_input(click, &mut model, 26, l, true)
                .unwrap(),
            None
        );
        assert_eq!(model.selected, 0);
        click.column = l.first();
        click.row = 5;
        assert_eq!(
            state
                .handle_mouse_input(click, &mut model, 26, l, false)
                .unwrap(),
            None
        );
        assert_eq!(model.selected, 1);
        assert_eq!(
            state
                .handle_mouse_input(click, &mut model, 26, l, true)
                .unwrap(),
            Some(Event::Key(KeyEvent::new(
                KeyCode::Char(' '),
                KeyModifiers::NONE
            )))
        );
        assert_eq!(std::fs::read(f.0.join("second")).unwrap(), b"b");
    }
}
