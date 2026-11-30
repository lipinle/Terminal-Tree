#![forbid(unsafe_code)]
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEvent, KeyEventKind,
        KeyModifiers, MouseButton, MouseEventKind,
    },
    execute, queue,
    style::{Color, Print, ResetColor, SetBackgroundColor, SetForegroundColor},
    terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen},
};
#[cfg(feature = "native-ops")]
use std::env;
mod cli;
use std::io::{self, IsTerminal, Write};
#[cfg(feature = "native-ops")]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use terminal_tree::{display_name, scan, KindFilter, Model, Order};
use unicode_width::UnicodeWidthChar;
#[cfg(feature = "native-ops")]
mod addons_ui;
mod app_settings;
mod command_palette;
mod dashboard;
mod dashboard_frame;
mod dialog_controls;
mod edition;
mod file_icons;
#[cfg(feature = "native-ops")]
mod git_ui;
mod help;
mod line_edit;
mod mouse_keyboard;
#[cfg(feature = "native-ops")]
mod native_graphics;
mod panes_ui;
mod places;
mod platform;
#[cfg(feature = "native-ops")]
mod preview_worker;
#[cfg(feature = "native-ops")]
mod recovery;
#[cfg(feature = "native-ops")]
mod settings;
mod settings_ui;
#[cfg(feature = "native-ops")]
mod sixel;
mod text_prompt;
#[cfg(feature = "native-ops")]
mod tools_ui;
mod tree_ui;
mod ui_components;
#[cfg(feature = "native-ops")]
mod visual_ui;
#[cfg(feature = "native-ops")]
mod worker;
#[cfg(feature = "native-ops")]
mod workspace;
#[cfg(feature = "native-ops")]
mod x11_overlay;

fn clip(text: &str, limit: usize) -> String {
    let mut width = 0;
    text.chars()
        .take_while(|c| {
            let n = c.width().unwrap_or(0);
            if width + n > limit {
                return false;
            }
            width += n;
            true
        })
        .collect()
}

fn icon(directory: bool, symlink: bool) -> (&'static str, Color) {
    if symlink {
        ("↗", Color::Cyan)
    } else if directory {
        ("▸", Color::Blue)
    } else {
        ("·", Color::White)
    }
}

fn list(path: &Path, hidden: bool) -> io::Result<()> {
    let entries = scan(path, hidden, Order::Name, "")?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    writeln!(out, "Location: {}", display_name(path.as_os_str()))?;
    writeln!(out, "My Computer")?;
    let limit = terminal::size().map_or(20, |(_, h)| usize::from(h).saturating_sub(4).max(10));
    for (i, e) in entries.iter().take(limit).enumerate() {
        let branch = if i + 1 == entries.len() {
            "└──"
        } else {
            "├──"
        };
        writeln!(
            out,
            "{branch} {} {}",
            icon(e.directory, e.symlink).0,
            e.name
        )?;
    }
    if entries.len() > limit {
        writeln!(out, "└── … {} more", entries.len() - limit)?;
    }
    out.flush()
}

// Guard always restores terminal state on ordinary error or unwind.
struct Terminal;
impl Terminal {
    fn enter() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture, Hide)?;
        #[cfg(feature = "native-ops")]
        if x11_overlay::requested() {
            let _ = x11_overlay::supported();
            execute!(io::stdout(), crossterm::event::EnableFocusChange)?;
        }
        Ok(guard)
    }
}
impl Drop for Terminal {
    fn drop(&mut self) {
        #[cfg(feature = "native-ops")]
        if x11_overlay::requested() {
            let _ = execute!(io::stdout(), crossterm::event::DisableFocusChange);
        }
        let _ = execute!(
            io::stdout(),
            ResetColor,
            DisableMouseCapture,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

const FILTER_CONTROLS: &str = "[Accept] [Cancel] [Keys] | Filter: type text | Up: Keys";
const BROWSE_CONTROLS: &str = "[Menu] | Up at top: menu | F10 menu | Arrows navigate | q exit";

fn browse_menu(writable: bool) -> io::Result<Option<Event>> {
    let plain = KeyModifiers::NONE;
    let mut actions = vec![
        ("Open selected", KeyCode::Enter, plain),
        ("Parent directory", KeyCode::Left, plain),
        ("Back", KeyCode::Char('['), plain),
        ("Forward", KeyCode::Char(']'), plain),
        ("Toggle hidden entries", KeyCode::Char('h'), plain),
        ("Change sort order", KeyCode::Char('s'), plain),
        ("Filter by name", KeyCode::Char('/'), plain),
        ("Filter entry type", KeyCode::F(7), plain),
        ("Go to path", KeyCode::Char('g'), plain),
        ("Places", KeyCode::F(4), plain),
        ("Refresh", KeyCode::F(5), plain),
        ("Properties", KeyCode::Char('i'), plain),
        ("Help", KeyCode::F(1), plain),
    ];
    #[cfg(feature = "native-ops")]
    actions.extend([
        ("File preview", KeyCode::F(3), plain),
        ("Hex preview", KeyCode::F(8), plain),
        ("Companion tools", KeyCode::Char('p'), KeyModifiers::CONTROL),
    ]);
    if writable {
        actions.extend([
            ("File actions (review required)", KeyCode::F(6), plain),
            ("Toggle selected mark", KeyCode::Char(' '), plain),
            ("Mark all", KeyCode::Char('a'), plain),
            ("Clear marks", KeyCode::Char('A'), plain),
        ]);
    }
    actions.push(("Exit", KeyCode::Char('q'), plain));
    let labels: Vec<_> = actions
        .iter()
        .map(|(label, _, _)| label.to_string())
        .collect();
    Ok(choose_menu("Browse actions", &labels)?.map(|i| {
        let (_, code, modifiers) = actions[i];
        Event::Key(KeyEvent::new(code, modifiers))
    }))
}

fn draw(
    model: &mut Model,
    message: &str,
    searching: bool,
    writable: bool,
    #[cfg(feature = "native-ops")] workspace: Option<&workspace::Workspace>,
) -> io::Result<(u16, u16)> {
    let (w, h) = terminal::size()?;
    let width = usize::from(w).saturating_sub(1);
    let mut out = io::stdout().lock();
    queue!(
        out,
        MoveTo(0, 0),
        Clear(ClearType::All),
        SetForegroundColor(Color::Cyan),
        Print(clip(
            &format!(
                "Terminal Tree [Rust / {}] | {}",
                if writable { "workspace" } else { "read-only" },
                display_name(model.directory.as_os_str())
            ),
            width
        )),
        ResetColor
    )?;
    if h < 5 {
        out.flush()?;
        return Ok((w, h));
    }
    let capacity = usize::from(h - 4);
    let (start, end) = model.viewport(capacity);
    for (row, index) in (start..end).enumerate() {
        let e = &model.entries[index];
        let (glyph, color) = icon(e.directory, e.symlink);
        #[cfg(feature = "native-ops")]
        let marked = workspace.is_some_and(|w| w.marked(&e.path));
        #[cfg(not(feature = "native-ops"))]
        let marked = false;
        queue!(out, MoveTo(0, (row + 1) as u16))?;
        if index == model.selected {
            queue!(out, SetBackgroundColor(Color::DarkGrey))?;
        }
        queue!(
            out,
            SetForegroundColor(color),
            Print(clip(
                &format!(
                    "{} {} {} {}",
                    if index + 1 == model.entries.len() {
                        "└──"
                    } else {
                        "├──"
                    },
                    if marked { "[x]" } else { "   " },
                    glyph,
                    e.name
                ),
                width
            )),
            ResetColor
        )?;
    }
    #[cfg(feature = "native-ops")]
    let marked_count = workspace.map_or(0, |w| w.marked_count());
    #[cfg(not(feature = "native-ops"))]
    let marked_count = 0;
    queue!(
        out,
        MoveTo(0, h - 3),
        Print(clip(
            &format!(
                "{}/{} | marked {} | sort {:?} | hidden {} | kind {:?} | filter: {}",
                if model.entries.is_empty() {
                    0
                } else {
                    model.selected + 1
                },
                model.entries.len(),
                marked_count,
                model.order,
                model.hidden,
                model.kind_filter,
                display_name(std::ffi::OsStr::new(&model.query))
            ),
            width
        )),
        MoveTo(0, h - 2),
        Print(clip(message, width)),
        MoveTo(0, h - 1),
        Print(clip(
            if searching {
                FILTER_CONTROLS
            } else {
                BROWSE_CONTROLS
            },
            width
        ))
    )?;
    out.flush()?;
    Ok((w, h))
}

fn page(title: &str, lines: &[String]) -> io::Result<()> {
    page_with_interrupt(title, lines, false).map(|_| ())
}

// True means Ctrl+C requested leaving the enclosing navigator.
fn page_with_interrupt(title: &str, lines: &[String], interrupt_exits: bool) -> io::Result<bool> {
    const FOOTER: &str = "[Close] [Up] [Down] | PgUp/PgDn | q/Esc close";
    let mut top = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w).saturating_sub(1);
        let cap = usize::from(h).saturating_sub(2).max(1);
        top = top.min(lines.len().saturating_sub(cap));
        let mut out = io::stdout().lock();
        queue!(out, ResetColor, MoveTo(0, 0), Clear(ClearType::All))?;
        let (foreground, _panel, selection, _) = ui_components::dialog_palette();
        ui_components::CellBand {
            x: 0,
            y: 0,
            width: w.saturating_sub(1),
        }
        .paint(
            &mut out,
            title,
            ui_components::readable_ink(foreground, selection),
            selection,
        )?;
        queue!(out, ResetColor)?;
        if h >= 3 {
            for (i, line) in lines.iter().skip(top).take(cap).enumerate() {
                queue!(out, MoveTo(0, (i + 1) as u16), Print(clip(line, width)))?;
            }
            ui_components::CellBand {
                x: 0,
                y: h - 1,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                FOOTER,
                ui_components::readable_ink(foreground, selection),
                selection,
            )?;
            queue!(out, ResetColor)?;
        }
        out.flush()?;
        drop(out);
        let input = event::read()?;
        if let Event::Mouse(mouse) = input {
            if terminal::size()? != (w, h) {
                continue;
            }
            match mouse.kind {
                MouseEventKind::ScrollUp => top = top.saturating_sub(1),
                MouseEventKind::ScrollDown => top = top.saturating_add(1),
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 3 && mouse.row == h - 1 && dialog_controls::plain_click(&mouse) =>
                {
                    if dialog_controls::hit(width, mouse.column, FOOTER, "[Close]") {
                        return Ok(false);
                    }
                    if dialog_controls::hit(width, mouse.column, FOOTER, "[Up]") {
                        top = top.saturating_sub(cap);
                    } else if dialog_controls::hit(width, mouse.column, FOOTER, "[Down]") {
                        top = top.saturating_add(cap);
                    }
                }
                _ => (),
            }
        } else if let Event::Key(k) = input {
            if !matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            match k.code {
                KeyCode::Char('c')
                    if interrupt_exits && k.modifiers.contains(KeyModifiers::CONTROL) =>
                {
                    return Ok(true);
                }
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter | KeyCode::Left => {
                    return Ok(false)
                }
                KeyCode::Up => top = top.saturating_sub(1),
                KeyCode::Down => top = top.saturating_add(1),
                KeyCode::PageUp => top = top.saturating_sub(cap),
                KeyCode::PageDown => top = top.saturating_add(cap),
                KeyCode::Home => top = 0,
                KeyCode::End => top = lines.len(),
                _ => (),
            }
        }
    }
}
fn choose(title: &str, lines: &[String]) -> io::Result<Option<usize>> {
    choose_with_navigation(title, lines, false, false)
}

fn choose_menu(title: &str, lines: &[String]) -> io::Result<Option<usize>> {
    choose_with_navigation(title, lines, true, true)
}

fn choose_with_navigation(
    title: &str,
    lines: &[String],
    arrow_select: bool,
    full_label: bool,
) -> io::Result<Option<usize>> {
    let footer = if arrow_select {
        "[Back] [Up] [Down] | Up/Down | Enter/Right select | Esc/Left back"
    } else {
        "[Back] [Up] [Down] | Up/Down | Enter select | Esc/Left back"
    };
    if lines.is_empty() {
        return Ok(None);
    }
    let mut selected = 0usize;
    let mut top = 0usize;
    loop {
        let (w, h) = terminal::size()?;
        let width = usize::from(w).saturating_sub(1);
        let cap = usize::from(h).saturating_sub(2).max(1);
        dialog_controls::viewport(&mut selected, &mut top, lines.len(), cap);
        let mut out = io::stdout().lock();
        queue!(out, ResetColor, MoveTo(0, 0), Clear(ClearType::All))?;
        let (foreground, panel, selection, _) = ui_components::dialog_palette();
        ui_components::CellBand {
            x: 0,
            y: 0,
            width: w.saturating_sub(1),
        }
        .paint(
            &mut out,
            title,
            ui_components::readable_ink(foreground, selection),
            selection,
        )?;
        queue!(out, ResetColor)?;
        if h >= 3 {
            for (i, line) in lines.iter().enumerate().skip(top).take(cap) {
                let background = if i == selected { selection } else { panel };
                ui_components::CellBand {
                    x: 0,
                    y: (i - top + 1) as u16,
                    width: w.saturating_sub(1),
                }
                .paint(
                    &mut out,
                    line,
                    ui_components::readable_ink(foreground, background),
                    background,
                )?;
                queue!(out, ResetColor)?;
            }
            ui_components::CellBand {
                x: 0,
                y: h - 1,
                width: w.saturating_sub(1),
            }
            .paint(
                &mut out,
                footer,
                ui_components::readable_ink(foreground, selection),
                selection,
            )?;
            queue!(out, ResetColor)?;
        }
        out.flush()?;
        drop(out);
        let input = event::read()?;
        if terminal::size()? != (w, h) || matches!(input, Event::Resize(_, _)) {
            continue;
        }
        if let Event::Mouse(mouse) = input {
            match mouse.kind {
                MouseEventKind::ScrollUp => selected = selected.saturating_sub(1),
                MouseEventKind::ScrollDown => selected = (selected + 1).min(lines.len() - 1),
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 3 && mouse.row == h - 1 && dialog_controls::plain_click(&mouse) =>
                {
                    if dialog_controls::hit(width, mouse.column, footer, "[Back]") {
                        return Ok(None);
                    }
                    if dialog_controls::hit(width, mouse.column, footer, "[Up]") {
                        selected = selected.saturating_sub(cap);
                    } else if dialog_controls::hit(width, mouse.column, footer, "[Down]") {
                        selected = (selected + cap).min(lines.len() - 1);
                    }
                }
                MouseEventKind::Down(MouseButton::Left)
                    if h >= 3
                        && mouse.row > 0
                        && mouse.row < h - 1
                        && dialog_controls::plain_click(&mouse)
                        && usize::from(mouse.column) < width =>
                {
                    let index = top + usize::from(mouse.row - 1);
                    if let Some(label) = lines.get(index) {
                        if dialog_controls::choice_visible(label, width, h, full_label) {
                            return Ok(Some(index));
                        }
                    }
                }
                _ => (),
            }
        } else if let Event::Key(k) = input {
            if !matches!(k.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
                continue;
            }
            if k.modifiers.contains(KeyModifiers::CONTROL) && k.code == KeyCode::Char('c') {
                return Ok(None);
            }
            if k.modifiers != KeyModifiers::NONE {
                continue;
            }
            match k.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Left => return Ok(None),
                KeyCode::Right | KeyCode::Enter if k.kind == KeyEventKind::Press => {
                    if (k.code == KeyCode::Enter || arrow_select)
                        && dialog_controls::choice_visible(&lines[selected], width, h, full_label)
                    {
                        return Ok(Some(selected));
                    }
                }
                code => selected = dialog_controls::navigate(selected, lines.len(), cap, code),
            }
        }
    }
}
#[cfg(feature = "native-ops")]
fn actions_menu(w: &mut workspace::Workspace, model: &mut Model) -> io::Result<Option<String>> {
    let actions = [
        ('c', "Copy"),
        ('x', "Cut"),
        ('v', "Paste"),
        ('r', "Rename"),
        ('n', "New directory"),
        ('t', "New file"),
        ('d', "Move to Trash"),
        ('R', "Restore"),
        ('D', "Permanent Delete"),
        ('u', "Undo move"),
        ('j', "Recovery"),
        ('S', "Save Rust view settings"),
        ('E', "Extract archive to new directory"),
        ('M', "Move one file across devices (retain original)"),
        ('N', "Bulk rename marked items"),
        ('V', "Paste one item (keep both)"),
        #[cfg(feature = "paranoid-preview")]
        ('O', "Recover verified retained copy to new path"),
    ];
    let labels: Vec<_> = actions.iter().map(|(_, label)| label.to_string()).collect();
    if let Some(i) =
        choose_with_navigation("Actions - writes require review", &labels, false, true)?
    {
        w.operate(actions[i].0, model).map(Some)
    } else {
        Ok(None)
    }
}
fn properties(path: &Path) -> io::Result<()> {
    page("Properties", &platform::properties(path)?)
}
#[cfg(feature = "native-ops")]
fn preview(path: &Path, mode: terminal_tree::preview::Mode) -> io::Result<()> {
    let lines = terminal_tree::preview::read_lines(path, mode)?;
    page("File preview", &lines)
}

fn browse(
    path: PathBuf,
    return_on_enter: bool,
    #[cfg(feature = "native-ops")] workspace: Option<workspace::Workspace>,
) -> io::Result<Option<PathBuf>> {
    browse_with_layout(
        path,
        return_on_enter,
        false,
        #[cfg(feature = "native-ops")]
        workspace,
    )
}

fn browse_with_layout(
    path: PathBuf,
    return_on_enter: bool,
    application: bool,
    #[cfg(feature = "native-ops")] mut workspace: Option<workspace::Workspace>,
) -> io::Result<Option<PathBuf>> {
    #[cfg(feature = "native-ops")]
    let writable = workspace.is_some();
    #[cfg(feature = "native-ops")]
    let personal = workspace.as_ref().is_some_and(|w| w.is_personal());
    #[cfg(not(feature = "native-ops"))]
    let writable = false;
    #[cfg(not(feature = "native-ops"))]
    let personal = false;
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Interactive terminal required",
        ));
    }
    let mut model = Model::new(path)?;
    #[cfg(feature = "native-ops")]
    if let Some(w) = &mut workspace {
        w.load_settings(&mut model)?;
        w.observe(&model);
        if application {
            w.enable_application_review();
        }
    }
    let _terminal = Terminal::enter()?;
    #[cfg(feature = "native-ops")]
    if let Some(w) = &workspace {
        w.warn_pending_at_startup()?;
    }
    let mut message = String::from(if personal {
        "Personal preview: approved roots; same-filesystem home Trash only."
    } else if writable {
        "Experimental scoped workspace. Review all operations."
    } else {
        "Experimental read-only build. File mutations disabled."
    });
    let mut searching = false;
    let mut previous_query = String::new();
    #[cfg(feature = "native-ops")]
    let trash = workspace.as_ref().map(|w| w.trash_path());
    #[cfg(not(feature = "native-ops"))]
    let trash = None;
    let mut dashboard = application.then(|| dashboard::State::new(trash));
    #[cfg(feature = "native-ops")]
    if let Some(ui) = &mut dashboard {
        if let Err(error) = ui.load_preferences(&mut model) {
            message = display_name(std::ffi::OsStr::new(&error.to_string()));
        }
    }
    #[cfg(feature = "native-ops")]
    if let Some(w) = &mut workspace {
        w.observe(&model);
    }
    loop {
        let browse_frame = if let Some(ui) = &mut dashboard {
            #[cfg(feature = "native-ops")]
            let clipboard = workspace.as_ref().map_or(0, |w| w.clipboard_count());
            #[cfg(not(feature = "native-ops"))]
            let clipboard = 0;
            #[cfg(feature = "native-ops")]
            let marked_count = workspace.as_ref().map_or(0, |w| w.marked_count());
            #[cfg(not(feature = "native-ops"))]
            let marked_count = 0;
            ui.draw(
                &mut model,
                dashboard::DrawStatus {
                    message: &message,
                    searching,
                    writable,
                    personal,
                    clipboard,
                    marked_count,
                },
                |path| {
                    #[cfg(feature = "native-ops")]
                    {
                        workspace.as_ref().is_some_and(|w| w.marked(path))
                    }
                    #[cfg(not(feature = "native-ops"))]
                    {
                        let _ = path;
                        false
                    }
                },
            )?;
            None
        } else {
            Some(draw(
                &mut model,
                &message,
                searching,
                writable,
                #[cfg(feature = "native-ops")]
                workspace.as_ref(),
            )?)
        };
        let next_event = loop {
            #[cfg(feature = "native-ops")]
            if dashboard.as_ref().is_some_and(|ui| ui.needs_poll())
                && !event::poll(std::time::Duration::from_millis(100))?
            {
                break None;
            }
            let input = event::read()?;
            // Mouse motion without a button does not alter the dashboard.
            // Drag, scroll, resize and all key events are still delivered.
            if dashboard.is_some()
                && matches!(&input,Event::Mouse(m) if m.kind==MouseEventKind::Moved)
            {
                continue;
            }
            break Some(input);
        };
        let Some(mut event) = next_event else {
            continue;
        };
        if let Some(ui) = &mut dashboard {
            let previous = model.directory.clone();
            event = ui.remap_input(event, searching);
            let input = ui.input(event, &mut model, searching, writable);
            let switched = ui.take_pane_switch();
            #[cfg(feature = "native-ops")]
            if let Some(w) = &mut workspace {
                if switched {
                    w.observe_pane(&model);
                } else if previous != model.directory {
                    w.observe(&model);
                }
            }
            #[cfg(not(feature = "native-ops"))]
            let _ = (previous, switched);
            match input {
                Ok(Some(next)) => event = next,
                Ok(None) => continue,
                Err(error) => {
                    message = display_name(std::ffi::OsStr::new(&error.to_string()));
                    continue;
                }
            }
        }
        if let Some((w, h)) = browse_frame {
            if matches!(event, Event::Mouse(_)) && terminal::size()? != (w, h) {
                continue;
            }
            if !searching {
                let open_menu = match &event {
                    Event::Key(k) => {
                        k.kind == KeyEventKind::Press
                            && k.modifiers == KeyModifiers::NONE
                            && (k.code == KeyCode::F(10)
                                || (k.code == KeyCode::Up && model.selected == 0))
                    }
                    Event::Mouse(m) => {
                        h >= 5
                            && m.row == h - 1
                            && dialog_controls::plain_click(m)
                            && dialog_controls::hit(
                                usize::from(w.saturating_sub(1)),
                                m.column,
                                BROWSE_CONTROLS,
                                "[Menu]",
                            )
                    }
                    _ => false,
                };
                if open_menu {
                    let Some(action) = browse_menu(writable)? else {
                        continue;
                    };
                    event = action;
                }
            }
        }
        if dashboard.is_none() && searching {
            if matches!(&event, Event::Key(k)
                if k.code == KeyCode::Up
                    && k.modifiers == KeyModifiers::NONE
                    && k.kind == KeyEventKind::Press)
            {
                let original = line_edit::LineEdit::new(model.query.clone());
                if let Some(edit) = mouse_keyboard::edit(&original, "Filter", 4096)? {
                    if let Err(error) = model.set_view(
                        model.hidden,
                        model.order,
                        model.kind_filter,
                        edit.into_string(),
                    ) {
                        message = display_name(std::ffi::OsStr::new(&error.to_string()));
                    }
                }
                continue;
            }
            if let Event::Mouse(mouse) = &event {
                let (w, h) = terminal::size()?;
                let width = usize::from(w.saturating_sub(1));
                if h >= 5
                    && mouse.row == h - 1
                    && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.modifiers == KeyModifiers::NONE
                {
                    let hit =
                        |label| dialog_controls::hit(width, mouse.column, FILTER_CONTROLS, label);
                    if hit("[Keys]") {
                        let original = line_edit::LineEdit::new(model.query.clone());
                        if let Some(edit) = mouse_keyboard::edit(&original, "Filter", 4096)? {
                            if let Err(error) = model.set_view(
                                model.hidden,
                                model.order,
                                model.kind_filter,
                                edit.as_str().to_owned(),
                            ) {
                                message = display_name(std::ffi::OsStr::new(&error.to_string()));
                            }
                        }
                        continue;
                    }
                    let code = if hit("[Accept]") {
                        Some(KeyCode::Enter)
                    } else if hit("[Cancel]") {
                        Some(KeyCode::Esc)
                    } else {
                        None
                    };
                    if let Some(code) = code {
                        event = Event::Key(KeyEvent::new(code, KeyModifiers::NONE));
                    }
                }
            }
        }
        #[cfg(feature = "native-ops")]
        let reload_event = match &event {
            Event::Key(k) => {
                searching
                    || matches!(
                        k.code,
                        KeyCode::Right
                            | KeyCode::Left
                            | KeyCode::Enter
                            | KeyCode::Char('h' | 's' | 'f' | 'g' | '[' | ']' | 'm')
                            | KeyCode::F(5)
                            | KeyCode::F(4)
                            | KeyCode::F(7)
                            | KeyCode::F(6)
                    )
            }
            Event::Mouse(m) => matches!(m.kind, MouseEventKind::Down(MouseButton::Left)),
            _ => false,
        };
        let result = match event {
            Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                if key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('c') {
                    break;
                }
                if key.modifiers != KeyModifiers::NONE
                    && !(key.modifiers == KeyModifiers::SHIFT
                        && matches!(key.code, KeyCode::Char(c) if searching || c.is_ascii_uppercase() || c == '?'))
                    && !(key.modifiers == KeyModifiers::CONTROL && key.code == KeyCode::Char('p'))
                {
                    continue;
                }
                if key.kind == KeyEventKind::Repeat
                    && !searching
                    && !matches!(
                        key.code,
                        KeyCode::Up | KeyCode::Down | KeyCode::PageUp | KeyCode::PageDown
                    )
                {
                    continue;
                }
                if searching {
                    match key.code {
                        KeyCode::Esc => {
                            searching = false;
                            model.set_view(
                                model.hidden,
                                model.order,
                                model.kind_filter,
                                previous_query.clone(),
                            )
                        }
                        KeyCode::Enter => {
                            searching = false;
                            Ok(())
                        }
                        KeyCode::Backspace => {
                            let mut query = model.query.clone();
                            query.pop();
                            model.set_view(model.hidden, model.order, model.kind_filter, query)
                        }
                        KeyCode::Char(c)
                            if !c.is_control()
                                && !key
                                    .modifiers
                                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                                && model.query.len() + c.len_utf8() <= 4096 =>
                        {
                            let mut query = model.query.clone();
                            query.push(c);
                            model.set_view(model.hidden, model.order, model.kind_filter, query)
                        }
                        _ => Ok(()),
                    }
                } else {
                    match key.code {
                        KeyCode::Esc | KeyCode::Char('q') => break,
                        KeyCode::Up => {
                            model.shift(-1);
                            Ok(())
                        }
                        KeyCode::Down => {
                            model.shift(1);
                            Ok(())
                        }
                        KeyCode::PageUp => {
                            model.shift(-(terminal::size()?.1.saturating_sub(4) as isize));
                            Ok(())
                        }
                        KeyCode::PageDown => {
                            model.shift(terminal::size()?.1.saturating_sub(4) as isize);
                            Ok(())
                        }
                        KeyCode::Home => {
                            model.selected = 0;
                            Ok(())
                        }
                        KeyCode::End => {
                            model.selected = model.entries.len().saturating_sub(1);
                            Ok(())
                        }
                        KeyCode::Enter
                            if return_on_enter
                                && model
                                    .entries
                                    .get(model.selected)
                                    .is_some_and(|e| e.directory) =>
                        {
                            match model.enter() {
                                Ok(()) => return Ok(Some(model.directory)),
                                Err(e) => Err(e),
                            }
                        }
                        KeyCode::Right => model.enter(),
                        KeyCode::Enter => {
                            if let Some(e) = model.entries.get(model.selected) {
                                if e.directory {
                                    model.enter()
                                } else if e.path.is_file() {
                                    // Explicit external open; the chosen application may edit a file.
                                    match platform::open_file(&e.path) {
                                        Ok(mut child) => {
                                            std::thread::spawn(move || {
                                                let _ = child.wait();
                                            });
                                            message = format!("Opening: {}", e.name);
                                            Ok(())
                                        }
                                        Err(err) => Err(err),
                                    }
                                } else {
                                    Err(io::Error::other("select a regular file or folder"))
                                }
                            } else {
                                Ok(())
                            }
                        }
                        KeyCode::Left => model.parent(),
                        KeyCode::Char('[') => model.history(false),
                        KeyCode::Char(']') => model.history(true),
                        KeyCode::Char('h') => model.set_view(
                            !model.hidden,
                            model.order,
                            model.kind_filter,
                            model.query.clone(),
                        ),
                        KeyCode::Char('s') => model.set_view(
                            model.hidden,
                            model.order.next(),
                            model.kind_filter,
                            model.query.clone(),
                        ),
                        KeyCode::F(5) | KeyCode::Char('f') => model.reload(),
                        KeyCode::Char('/') => {
                            previous_query = model.query.clone();
                            searching = true;
                            Ok(())
                        }
                        KeyCode::Char('g') => match text_prompt::prompt("Go to path:")? {
                            None => Ok(()),
                            Some(s) if s.is_empty() => Ok(()),
                            Some(s) => {
                                let path = if s == "~" || s.starts_with("~/") {
                                    platform::home_dir()
                                        .map(|home| home.join(s.strip_prefix("~/").unwrap_or("")))
                                        .ok_or_else(|| io::Error::other("HOME unavailable"))
                                } else {
                                    Ok(model.directory.join(s))
                                };
                                path.and_then(|p| p.canonicalize())
                                    .and_then(|p| model.go(p))
                            }
                        },
                        KeyCode::Char('m') | KeyCode::F(4) => match places::choose()? {
                            Some(p) => model.go(p),
                            None => Ok(()),
                        },
                        KeyCode::F(7) => {
                            let labels = [
                                "All entries",
                                "Directories (not links)",
                                "Non-directory entries (not links)",
                                "Symbolic links",
                            ]
                            .map(str::to_owned);
                            if let Some(i) = choose("Filter entry type", &labels)? {
                                let kind = [
                                    KindFilter::All,
                                    KindFilter::Directories,
                                    KindFilter::Files,
                                    KindFilter::Links,
                                ][i];
                                model.set_view(model.hidden, model.order, kind, model.query.clone())
                            } else {
                                Ok(())
                            }
                        }
                        #[cfg(feature = "native-ops")]
                        KeyCode::F(12) if application => {
                            let lines = workspace.as_ref().map_or_else(
                                || vec!["Clipboard unavailable in read-only mode".into()],
                                |w| w.clipboard_lines(),
                            );
                            page("Clipboard contents", &lines)
                        }
                        #[cfg(feature = "native-ops")]
                        KeyCode::F(6) => {
                            if let Some(w) = &mut workspace {
                                match actions_menu(w, &mut model) {
                                    Ok(Some(msg)) => {
                                        message = msg;
                                        Ok(())
                                    }
                                    Ok(None) => Ok(()),
                                    Err(error) => Err(error),
                                }
                            } else {
                                Ok(())
                            }
                        }
                        #[cfg(feature = "native-ops")]
                        KeyCode::Char('p') if key.modifiers == KeyModifiers::CONTROL => {
                            tools_ui::show(
                                &model.directory,
                                model.entries.get(model.selected).map(|e| e.path.as_path()),
                            )
                        }
                        KeyCode::Char('i') => match model.entries.get(model.selected) {
                            Some(e) => properties(&e.path),
                            None => Err(io::Error::other("select an item")),
                        },
                        #[cfg(feature = "native-ops")]
                        KeyCode::Char('p') | KeyCode::F(3) => {
                            match model.entries.get(model.selected) {
                                Some(e) => preview(&e.path, terminal_tree::preview::Mode::Auto),
                                None => Err(io::Error::other("select a file")),
                            }
                        }
                        #[cfg(feature = "native-ops")]
                        KeyCode::F(8) => match model.entries.get(model.selected) {
                            Some(e) => preview(&e.path, terminal_tree::preview::Mode::Hex),
                            None => Err(io::Error::other("select a file")),
                        },
                        KeyCode::F(1) | KeyCode::Char('?') => {
                            help::show(writable, personal, return_on_enter, application)
                        }
                        KeyCode::Char(
                            'x' | 'v' | 'c' | 'd' | 'D' | 'r' | 'n' | 't' | 'R' | 'u' | 'j' | ' '
                            | 'a' | 'A' | 'S' | 'O' | 'E' | 'M' | 'N' | 'V',
                        )
                        | KeyCode::Delete
                        | KeyCode::F(2) => {
                            #[cfg(feature = "native-ops")]
                            if let Some(w) = &mut workspace {
                                let code = match key.code {
                                    KeyCode::Char(c) => c,
                                    KeyCode::Delete => 'd',
                                    _ => 'r',
                                };
                                match w.operate(code, &mut model) {
                                    Ok(msg) => {
                                        message = msg;
                                        Ok(())
                                    }
                                    Err(e) => Err(e),
                                }
                            } else {
                                message = "Disabled: read-only navigator.".into();
                                Ok(())
                            }
                            #[cfg(not(feature = "native-ops"))]
                            {
                                message = "Disabled: read-only navigator.".into();
                                Ok(())
                            }
                        }
                        _ => Ok(()),
                    }
                }
            }
            Event::Mouse(mouse) if !searching => {
                let (w, h) = terminal::size()?;
                match mouse.kind {
                    MouseEventKind::ScrollUp => {
                        model.shift(-1);
                        Ok(())
                    }
                    MouseEventKind::ScrollDown => {
                        model.shift(1);
                        Ok(())
                    }
                    MouseEventKind::Down(MouseButton::Left | MouseButton::Right)
                        if h >= 5 && mouse.row > 0 && mouse.row <= h - 4 && mouse.column < w =>
                    {
                        let i = model.top + usize::from(mouse.row - 1);
                        if i < model.entries.len() {
                            model.selected = i;
                            #[cfg(feature = "native-ops")]
                            if let Some(w) = &mut workspace {
                                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                                    && mouse.modifiers == KeyModifiers::CONTROL
                                {
                                    match w.operate(' ', &mut model) {
                                        Ok(msg) => message = msg,
                                        Err(e) => {
                                            message =
                                                display_name(std::ffi::OsStr::new(&e.to_string()))
                                        }
                                    }
                                    continue;
                                }
                                if mouse.kind == MouseEventKind::Down(MouseButton::Right)
                                    && mouse.modifiers == KeyModifiers::SHIFT
                                {
                                    match actions_menu(w, &mut model) {
                                        Ok(Some(msg)) => message = msg,
                                        Ok(None) => (),
                                        Err(e) => {
                                            message =
                                                display_name(std::ffi::OsStr::new(&e.to_string()))
                                        }
                                    }
                                    continue;
                                }
                            }
                            if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                                && mouse.modifiers == KeyModifiers::NONE
                            {
                                model.enter()
                            } else {
                                Ok(())
                            }
                        } else {
                            Ok(())
                        }
                    }
                    _ => Ok(()),
                }
            }
            _ => Ok(()),
        };
        #[cfg(feature = "native-ops")]
        if reload_event && result.is_ok() {
            if let Some(w) = &mut workspace {
                w.observe(&model);
            }
        }
        if let Err(e) = result {
            message = display_name(std::ffi::OsStr::new(&e.to_string()));
        }
    }
    #[cfg(feature = "native-ops")]
    if let Some(ui) = &mut dashboard {
        ui.save_on_exit(&model)?;
    }
    Ok(None)
}

#[cfg(feature = "native-ops")]
fn result_channel(path: PathBuf) -> io::Result<()> {
    use rustix::fs::{self as rx, Mode, OFlags};
    use std::fs::{self, File};
    use std::os::unix::fs::MetadataExt;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing result parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("missing result filename"))?;
    let uid = rustix::process::getuid().as_raw();
    let directory: File = rx::open(
        parent,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?
    .into();
    let dm = directory.metadata()?;
    if dm.uid() != uid || dm.mode() & 0o077 != 0 {
        return Err(io::Error::other("private owned result directory required"));
    }
    let mut file: File = rx::openat(
        &directory,
        name,
        OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )?
    .into();
    let original = file.metadata()?;
    if !original.is_file()
        || original.uid() != uid
        || original.mode() & 0o077 != 0
        || original.nlink() != 1
        || original.len() != 0
    {
        return Err(io::Error::other(
            "private empty regular result file required",
        ));
    }
    let Some(selected) = browse(env::current_dir()?, true, None)? else {
        return Ok(());
    };
    let destination = selected.canonicalize()?;
    if !destination.is_dir() {
        return Err(io::Error::other("result directory no longer exists"));
    }
    let current = file.metadata()?;
    let named = fs::symlink_metadata(&path)?;
    let parent_now = fs::symlink_metadata(parent)?;
    let id = |m: &fs::Metadata| {
        (
            m.dev(),
            m.ino(),
            m.mode(),
            m.uid(),
            m.nlink(),
            m.len(),
            m.ctime(),
            m.ctime_nsec(),
            m.mtime(),
            m.mtime_nsec(),
        )
    };
    if id(&current) != id(&original)
        || id(&named) != id(&original)
        || (parent_now.dev(), parent_now.ino()) != (dm.dev(), dm.ino())
    {
        return Err(io::Error::other("result channel changed"));
    }
    file.write_all(destination.as_os_str().as_bytes())?;
    file.write_all(&[0])?;
    file.flush()
}

fn main() {
    if let Err(e) = cli::run() {
        eprintln!(
            "terminal-tree: {}",
            display_name(std::ffi::OsStr::new(&e.to_string()))
        );
        std::process::exit(1);
    }
}
