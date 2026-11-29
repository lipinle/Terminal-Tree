//! Explicit user-command console. Not a sandbox and not a PTY emulator.
//! Never execute file names, previews, imported settings, or history automatically.
use super::shell_text::{self, Line};
use crossterm::{
    cursor::MoveTo,
    event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    queue,
    style::{Color, Print, SetBackgroundColor, SetForegroundColor},
};
use rustix::{
    fs::{fcntl_getfl, fcntl_setfl, OFlags},
    process::{kill_process_group, Pid, Signal},
};
use std::os::unix::{ffi::OsStrExt, process::CommandExt};
use std::{
    io::{self, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

const OUTPUT_LIMIT: usize = 32 * 1024;
const HISTORY_LIMIT: usize = 32;
const SCROLLBACK_LIMIT: usize = 128 * 1024;
const SCROLLBACK_LINES: usize = 2048;

struct Job {
    child: Child,
    bytes: Vec<u8>,
    started: Instant,
    directory: std::path::PathBuf,
    command: String,
    truncated: bool,
    stopped: Option<&'static str>,
}

fn nonblocking(fd: impl std::os::fd::AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd)?;
    fcntl_setfl(&fd, flags | OFlags::NONBLOCK)?;
    Ok(())
}
fn drain(pipe: &mut impl Read, bytes: &mut Vec<u8>, truncated: &mut bool) -> io::Result<()> {
    let mut buffer = [0; 4096];
    // Budget per poll, including discarded output.
    for _ in 0..8 {
        match pipe.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => {
                let keep = n.min(OUTPUT_LIMIT.saturating_sub(bytes.len()));
                bytes.extend_from_slice(&buffer[..keep]);
                *truncated |= keep != n;
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

impl Job {
    fn start(command: &str, directory: &Path) -> io::Result<Self> {
        let mut child = Command::new("/bin/bash")
            .args(["--noprofile", "--norc", "-c", command])
            .env_remove("BASH_ENV")
            .env_remove("ENV")
            .env("TERM", "dumb")
            .current_dir(directory)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()?;
        let result = match (child.stdout.as_ref(), child.stderr.as_ref()) {
            (Some(stdout), Some(stderr)) => nonblocking(stdout).and_then(|_| nonblocking(stderr)),
            _ => Err(io::Error::other("command output pipe unavailable")),
        };
        if let Err(error) = result {
            if let Some(pid) = Pid::from_raw(child.id() as i32) {
                let _ = kill_process_group(pid, Signal::Kill);
            }
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            child,
            bytes: Vec::new(),
            started: Instant::now(),
            directory: directory.to_path_buf(),
            command: command.to_owned(),
            truncated: false,
            stopped: None,
        })
    }
    fn stop(&mut self, reason: &'static str) {
        if self.stopped.is_some() {
            return;
        }
        self.stopped = Some(reason);
        // The unreaped child owns the group ID. Never signal after reaping.
        if let Some(pid) = Pid::from_raw(self.child.id() as i32) {
            let _ = kill_process_group(pid, Signal::Kill);
        }
        let _ = self.child.kill();
    }
    fn collect(&mut self) -> io::Result<()> {
        if let Some(pipe) = &mut self.child.stdout {
            drain(pipe, &mut self.bytes, &mut self.truncated)?;
        }
        if let Some(pipe) = &mut self.child.stderr {
            drain(pipe, &mut self.bytes, &mut self.truncated)?;
        }
        Ok(())
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.stop("closed");
            let _ = self.child.wait();
        }
    }
}

pub struct PanelRect {
    pub left: u16,
    pub top: u16,
    pub rows: u16,
    pub width: u16,
}

// Keep the terminal emulator and painted content on the same interior width.
pub fn content_width(width: u16) -> u16 {
    width.saturating_sub(2).max(1)
}

fn panel_background(background: Color) -> Color {
    match background {
        Color::Rgb { r, g, b } => {
            let tint = |v: u8| {
                if u16::from(r) + u16::from(g) + u16::from(b) < 384 {
                    v.saturating_add(9)
                } else {
                    v.saturating_sub(12)
                }
            };
            Color::Rgb {
                r: tint(r),
                g: tint(g),
                b: tint(b),
            }
        }
        other => other,
    }
}

#[derive(Default)]
pub struct Panel {
    pub focused: bool,
    input: String,
    cursor: usize,
    history: Vec<String>,
    history_at: Option<usize>,
    job: Option<Job>,
    shell: Option<super::pty_shell::Shell>,
    output: Vec<super::shell_text::Line>,
    scroll: usize,
}
fn visible(bytes: &[u8]) -> String {
    terminal_tree::display_name(std::ffi::OsStr::from_bytes(bytes))
}
impl Panel {
    pub fn running(&self) -> bool {
        self.job.is_some() || self.shell.is_some()
    }
    pub fn interactive(&self) -> bool {
        self.shell.is_some()
    }
    pub fn start_shell(&mut self, directory: &Path, cols: u16, rows: u16) -> io::Result<()> {
        if self.running() {
            return Err(io::Error::other("stop the current command or shell first"));
        }
        self.shell = Some(super::pty_shell::Shell::start(directory, cols, rows)?);
        self.scroll = 0;
        self.focused = true;
        Ok(())
    }
    pub fn close_shell(&mut self) {
        self.shell = None;
        self.focused = false;
        self.scroll = 0;
    }
    pub fn resize_shell(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        if let Some(s) = &mut self.shell {
            s.resize(cols, rows)?;
        }
        Ok(())
    }
    fn previous_boundary(&self) -> usize {
        self.input[..self.cursor]
            .char_indices()
            .next_back()
            .map_or(0, |(i, _)| i)
    }
    fn next_boundary(&self) -> usize {
        self.input[self.cursor..]
            .chars()
            .next()
            .map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }
    fn trim_scrollback(&mut self) {
        let mut bytes = 0usize;
        let keep = self
            .output
            .iter()
            .rev()
            .take(SCROLLBACK_LINES)
            .take_while(|line| {
                bytes = bytes.saturating_add(line.len());
                bytes <= SCROLLBACK_LIMIT
            })
            .count();
        self.output.drain(..self.output.len() - keep);
    }
    fn replace_input(&mut self, text: String) {
        self.input = text;
        self.cursor = self.input.len();
    }
    fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
    }
    fn prompt_text(&self, width: usize) -> String {
        use unicode_width::UnicodeWidthStr;
        let mut left = visible(&self.input.as_bytes()[..self.cursor]);
        let right = visible(&self.input.as_bytes()[self.cursor..]);
        let room = width.saturating_sub(3);
        while left.width() > room.saturating_sub(1) && !left.is_empty() {
            let n = left.chars().next().map_or(0, char::len_utf8);
            left.drain(..n);
        }
        let tail = super::clip(&right, room.saturating_sub(left.width()));
        format!("$ {left}│{tail}")
    }
    pub fn tick(&mut self) -> io::Result<bool> {
        if let Some(shell) = &mut self.shell {
            match shell.tick() {
                Ok(false) => return Ok(false),
                Ok(true) => self.output.extend(shell.styled_lines()),
                Err(e) => self.output.push(Line::plain(format!(
                    "[PTY error: {}]",
                    visible(e.to_string().as_bytes())
                ))),
            }
            self.close_shell();
            self.output
                .push(Line::plain("[Interactive shell closed]".into()));
            self.trim_scrollback();
            return Ok(true);
        }
        let Some(job) = &mut self.job else {
            return Ok(false);
        };
        if job.started.elapsed() >= Duration::from_secs(60) {
            job.stop("60-second limit");
        }
        job.collect()?;
        let Some(status) = job.child.try_wait()? else {
            return Ok(false);
        };
        // Drain already queued data, without blocking on a detached writer.
        job.collect()?;
        let job = self
            .job
            .take()
            .ok_or_else(|| io::Error::other("running command state unavailable"))?;
        self.output.push(Line::plain(format!(
            "$ {}",
            visible(job.command.as_bytes())
        )));
        self.output.extend(shell_text::parse(&job.bytes));
        if job.truncated {
            self.output
                .push(Line::plain("[Output truncated at 32 KiB]".into()));
        }
        self.output.push(Line::plain(match job.stopped {
            Some(reason) => format!("[Stopped: {reason}]"),
            None => format!("[{status}]"),
        }));
        self.trim_scrollback();
        self.scroll = 0;
        Ok(true)
    }
    pub fn insert_text(&mut self, text: &str) -> io::Result<()> {
        if text.len() > 4096 || text.chars().any(char::is_control) {
            return Err(io::Error::other("invalid terminal text input"));
        }
        if let Some(shell) = &mut self.shell {
            shell.insert_text(text)?;
        } else {
            if self.running() || self.input.len() + text.len() > 4096 {
                return Err(io::Error::other("terminal input unavailable or full"));
            }
            self.input.insert_str(self.cursor, text);
            self.cursor += text.len();
        }
        self.scroll = 0;
        Ok(())
    }

    pub fn input(&mut self, key: KeyEvent, directory: &Path) -> io::Result<()> {
        if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
            return Ok(());
        }
        if let Some(shell) = &mut self.shell {
            self.scroll = 0;
            return shell.key(key);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('c') => {
                    if let Some(job) = &mut self.job {
                        job.stop("cancelled");
                    } else {
                        self.clear_input();
                        self.history_at = None;
                    }
                }
                KeyCode::Char('l') => {
                    self.output.clear();
                    self.scroll = 0;
                }
                KeyCode::Char('u') if !self.running() => {
                    self.input.drain(..self.cursor);
                    self.cursor = 0;
                }
                KeyCode::Char('a') if !self.running() => self.cursor = 0,
                KeyCode::Char('e') if !self.running() => self.cursor = self.input.len(),
                _ => (),
            }
            return Ok(());
        }
        if key.modifiers.contains(KeyModifiers::ALT) {
            return Ok(());
        }
        match key.code {
            KeyCode::Esc => self.focused = false,
            KeyCode::PageUp => {
                self.scroll = (self.scroll + 3).min(self.output.len().saturating_sub(1))
            }
            KeyCode::PageDown => self.scroll = self.scroll.saturating_sub(3),
            _ if self.running() => (),
            KeyCode::Left => self.cursor = self.previous_boundary(),
            KeyCode::Right => self.cursor = self.next_boundary(),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = self.input.len(),
            KeyCode::Backspace => {
                let start = self.previous_boundary();
                self.input.drain(start..self.cursor);
                self.cursor = start;
            }
            KeyCode::Delete => {
                let end = self.next_boundary();
                self.input.drain(self.cursor..end);
            }
            KeyCode::Up => {
                if !self.history.is_empty() {
                    let index = self
                        .history_at
                        .map_or(self.history.len() - 1, |n| n.saturating_sub(1));
                    self.history_at = Some(index);
                    self.replace_input(self.history[index].clone());
                }
            }
            KeyCode::Down => {
                if let Some(index) = self.history_at {
                    if index + 1 < self.history.len() {
                        self.history_at = Some(index + 1);
                        self.replace_input(self.history[index + 1].clone());
                    } else {
                        self.history_at = None;
                        self.clear_input();
                    }
                }
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press && !self.input.trim().is_empty() => {
                let command = self.input.clone();
                let job = Job::start(&command, directory)?;
                if self.history.last() != Some(&command) {
                    if self.history.len() == HISTORY_LIMIT {
                        self.history.remove(0);
                    }
                    self.history.push(command);
                }
                self.clear_input();
                self.history_at = None;
                self.scroll = 0;
                self.job = Some(job);
            }
            KeyCode::Char(c) if !c.is_control() && self.input.len() + c.len_utf8() <= 4096 => {
                self.input.insert(self.cursor, c);
                self.cursor += c.len_utf8();
            }
            _ => (),
        }
        Ok(())
    }
    pub fn scroll(&mut self, up: bool) {
        if self.shell.as_ref().is_some_and(|s| s.alternate()) {
            self.scroll = 0;
            return;
        }
        let len = self
            .shell
            .as_ref()
            .map_or(self.output.len(), |s| s.styled_lines().len());
        if up {
            self.scroll = (self.scroll + 1).min(len.saturating_sub(1));
        } else {
            self.scroll = self.scroll.saturating_sub(1);
        }
    }
    pub fn draw(
        &self,
        out: &mut impl Write,
        rect: PanelRect,
        directory: &Path,
        prefs: &super::app_settings::Preferences,
    ) -> io::Result<()> {
        let PanelRect {
            left,
            top,
            rows,
            width,
        } = rect;
        if rows < 3 || width < 4 {
            return Ok(());
        }
        if top.checked_add(rows - 1).is_none() || left.checked_add(width - 1).is_none() {
            return Err(io::Error::other("terminal panel coordinates out of bounds"));
        }
        let right = left + (width - 1);
        let inner = left + 1;
        let width = usize::from(content_width(width));
        let background = panel_background(prefs.background);
        let border = if self.focused {
            prefs.accent
        } else {
            prefs.foreground
        };
        let header_bg = if self.focused {
            prefs.selection
        } else {
            background
        };
        // Paint every row, including blank output, so the console never
        // blends into the file list or looks like unoccupied dashboard space.
        let blank = " ".repeat(width);
        for row in 0..rows {
            let (first, last) = if row == 0 {
                ("╭", "╮")
            } else if row == rows - 1 {
                ("╰", "╯")
            } else {
                ("│", "│")
            };
            let bg = if row == 0 || row == rows - 1 {
                header_bg
            } else {
                background
            };
            queue!(
                out,
                MoveTo(left, top + row),
                SetBackgroundColor(bg),
                SetForegroundColor(border),
                Print(first),
                Print(&blank),
                Print(last)
            )?;
        }
        let header = format!(
            "[Hide] Terminal / {}{} | {} | OS permissions",
            if self.interactive() { "PTY" } else { "Bash" },
            if self.focused { " *" } else { "" },
            if self.focused {
                "INPUT ACTIVE"
            } else {
                "Click to focus"
            }
        );
        queue!(
            out,
            MoveTo(inner, top),
            SetBackgroundColor(header_bg),
            SetForegroundColor(border),
            Print(super::clip(
                &header,
                width.saturating_sub(if width >= 58 {
                    17
                } else if width >= 46 {
                    9
                } else {
                    0
                })
            )),
            SetForegroundColor(prefs.foreground)
        )?;
        if width >= 58 {
            let label = if self.focused { "[Files]" } else { "[Focus]" };
            queue!(out, MoveTo(right - 16, top), Print(label))?;
        }
        if width >= 46 {
            queue!(
                out,
                MoveTo(right - 8, top),
                SetForegroundColor(border),
                Print("[Resize]"),
                SetForegroundColor(prefs.foreground)
            )?;
        }
        queue!(out, SetBackgroundColor(background))?;
        let directory = self
            .job
            .as_ref()
            .map_or(directory, |job| job.directory.as_path());
        let cwd = if let Some(shell) = &self.shell {
            format!(
                "Started in: {} | Alt+T focus | Alt+S close",
                terminal_tree::display_name(shell.initial_directory().as_os_str())
            )
        } else {
            format!(
                "cwd: {}",
                terminal_tree::display_name(directory.as_os_str())
            )
        };
        queue!(out, MoveTo(inner, top + 1), Print(super::clip(&cwd, width)))?;
        let live;
        let alternate = self.shell.as_ref().is_some_and(|s| s.alternate());
        let scroll = if alternate { 0 } else { self.scroll };
        let lines = if let Some(shell) = &self.shell {
            live = shell.display_lines(
                (self.focused && scroll == 0)
                    .then_some((crossterm::style::Color::Black, prefs.accent)),
            );
            &live
        } else if let Some(job) = &self.job {
            let mut current = self.output.clone();
            current.push(Line::plain(format!(
                "$ {}",
                visible(job.command.as_bytes())
            )));
            current.extend(shell_text::parse(&job.bytes));
            live = current;
            &live
        } else {
            &self.output
        };
        let capacity = usize::from(rows.saturating_sub(3));
        let end = lines.len().saturating_sub(scroll.min(lines.len()));
        let start = end.saturating_sub(capacity);
        for (row, line) in lines[start..end].iter().enumerate() {
            queue!(out, MoveTo(inner, top + 2 + row as u16))?;
            line.draw(out, width, prefs.foreground, background)?;
        }
        let prompt = if alternate {
            "Alternate screen | Alt+T file manager | Alt+S close".into()
        } else if self.interactive() {
            "Interactive Bash (TERM=dumb) | Alt+T file manager | Alt+S close".into()
        } else if self.running() {
            "Running Bash... Ctrl+C to stop".into()
        } else if self.focused {
            self.prompt_text(width)
        } else {
            "$ (click or Alt+T to type; Alt+S interactive; Alt+H hide)".into()
        };
        queue!(
            out,
            MoveTo(inner, top + (rows - 1)),
            SetBackgroundColor(header_bg),
            SetForegroundColor(prefs.foreground)
        )?;
        queue!(
            out,
            Print(super::clip(&prompt, width)),
            SetBackgroundColor(prefs.background)
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_frame_marks_bounds_and_focus() {
        let mut panel = Panel::default();
        let prefs = crate::app_settings::Preferences::default();
        let rect = || PanelRect {
            left: 20,
            top: 16,
            rows: 7,
            width: 90,
        };
        let mut out = Vec::new();
        panel
            .draw(&mut out, rect(), Path::new("/tmp"), &prefs)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("╭"));
        assert!(text.contains("╮"));
        assert!(text.contains("╰"));
        assert!(text.contains("╯"));
        assert!(text.contains("Click to focus"));
        assert!(text.contains("[Focus]"));
        panel.focused = true;
        let mut out = Vec::new();
        panel
            .draw(&mut out, rect(), Path::new("/tmp"), &prefs)
            .unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("INPUT ACTIVE"));
        assert!(text.contains("[Files]"));
        assert_eq!(content_width(90), 88);
    }

    #[test]
    fn edit_unicode_and_preserve_scrollback() {
        let mut panel = Panel::default();
        let dir = Path::new("/tmp");
        panel.replace_input("abไทย".into());
        for key in [
            KeyCode::Left,
            KeyCode::Backspace,
            KeyCode::Home,
            KeyCode::Char('X'),
            KeyCode::Delete,
        ] {
            panel
                .input(KeyEvent::new(key, KeyModifiers::NONE), dir)
                .unwrap();
        }
        assert_eq!(panel.input, "Xbไย");
        panel.output = vec![Line::plain("x".repeat(1000)); 3000];
        panel.trim_scrollback();
        assert!(panel.output.iter().map(Line::len).sum::<usize>() <= SCROLLBACK_LIMIT);
    }
    #[test]
    fn bash_runs_in_selected_directory_and_escapes_output() {
        let mut panel = Panel::default();
        panel.replace_input("printf 'panel-marker\\n\\033[31m'; pwd".into());
        panel
            .input(
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                Path::new("/tmp"),
            )
            .unwrap();
        for _ in 0..100 {
            if panel.tick().unwrap() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!panel.running());
        assert!(panel.output.iter().any(|s| s.text() == "panel-marker"));
        assert!(panel.output.iter().any(|s| s.text().contains("/tmp")));
        assert!(panel.output.iter().all(|s| !s.text().contains('\x1b')));
        panel.replace_input("printf second-marker".into());
        panel
            .input(
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                Path::new("/tmp"),
            )
            .unwrap();
        for _ in 0..100 {
            if panel.tick().unwrap() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(panel.output.iter().any(|s| s.text() == "panel-marker"));
        assert!(panel.output.iter().any(|s| s.text() == "second-marker"));
    }
}
