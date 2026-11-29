//! Bounded virtual terminal screen. Interpret selected controls as local
//! display data; never forward child escape sequences to the host.
use crossterm::{
    queue,
    style::{Attribute, Color, Print, SetAttribute, SetBackgroundColor, SetForegroundColor},
};
use std::collections::VecDeque;
use std::{
    ffi::OsStr,
    io::{self, Write},
    os::unix::ffi::OsStrExt,
};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Style {
    fg: Option<Color>,
    bg: Option<Color>,
    bold: bool,
    inverse: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Line {
    spans: Vec<(Style, String)>,
}
impl Line {
    pub fn plain(text: String) -> Self {
        Self {
            spans: vec![(Style::default(), text)],
        }
    }
    pub fn len(&self) -> usize {
        self.spans.iter().map(|(_, s)| s.len()).sum()
    }
    #[cfg(test)]
    pub fn text(&self) -> String {
        self.spans.iter().map(|(_, s)| s.as_str()).collect()
    }
    fn append_text(&mut self, style: Style, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some((last, s)) = self.spans.last_mut() {
            if *last == style {
                s.push_str(text);
                return;
            }
        }
        self.spans.push((style, text.to_owned()));
    }
    pub fn draw(&self, out: &mut impl Write, width: usize, fg: Color, bg: Color) -> io::Result<()> {
        let mut room = width;
        for (style, text) in &self.spans {
            if room == 0 {
                break;
            }
            let clipped = super::clip(text, room);
            let cells = clipped.width();
            if clipped.is_empty() && !text.is_empty() {
                break;
            }
            let colors = (style.fg.unwrap_or(fg), style.bg.unwrap_or(bg));
            let (fg, bg) = if style.inverse {
                (colors.1, colors.0)
            } else {
                colors
            };
            queue!(
                out,
                SetForegroundColor(fg),
                SetBackgroundColor(bg),
                SetAttribute(if style.bold {
                    Attribute::Bold
                } else {
                    Attribute::NormalIntensity
                }),
                Print(&clipped)
            )?;
            room = room.saturating_sub(cells);
            if clipped.len() != text.len() {
                break;
            }
        }
        queue!(
            out,
            SetAttribute(Attribute::NormalIntensity),
            SetForegroundColor(fg),
            SetBackgroundColor(bg)
        )?;
        Ok(())
    }
}
fn apply(style: &mut Style, params: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(params) else {
        return false;
    };
    let Some(nums) = s
        .split(';')
        .map(|p| {
            if p.is_empty() {
                Some(0)
            } else {
                p.parse::<u16>().ok()
            }
        })
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let mut next = *style;
    let mut i = 0;
    while i < nums.len() {
        let n = nums[i];
        i += 1;
        match n {
            0 => next = Style::default(),
            1 => next.bold = true,
            22 => next.bold = false,
            7 => next.inverse = true,
            27 => next.inverse = false,
            30..=37 => next.fg = Some(Color::AnsiValue((n - 30) as u8)),
            90..=97 => next.fg = Some(Color::AnsiValue((n - 90 + 8) as u8)),
            40..=47 => next.bg = Some(Color::AnsiValue((n - 40) as u8)),
            100..=107 => next.bg = Some(Color::AnsiValue((n - 100 + 8) as u8)),
            39 => next.fg = None,
            49 => next.bg = None,
            38 | 48 => {
                let color = match nums.get(i) {
                    Some(5) if nums.get(i + 1).is_some_and(|v| *v <= 255) => {
                        let c = Color::AnsiValue(nums[i + 1] as u8);
                        i += 2;
                        c
                    }
                    Some(2)
                        if nums
                            .get(i + 1..i + 4)
                            .is_some_and(|v| v.iter().all(|n| *n <= 255)) =>
                    {
                        let c = Color::Rgb {
                            r: nums[i + 1] as u8,
                            g: nums[i + 2] as u8,
                            b: nums[i + 3] as u8,
                        };
                        i += 4;
                        c
                    }
                    _ => return false,
                };
                if n == 38 {
                    next.fg = Some(color);
                } else {
                    next.bg = Some(color);
                }
            }
            // Other SGR attributes are intentionally not rendered.
            _ => (),
        }
    }
    *style = next;
    true
}
// Fixed screen dimensions and bounded scrollback. A malicious CSI parameter
// cannot allocate rows or columns. Keep UTF-8 and CSI state between reads.
const MAX_COLS: u16 = 512;
const MAX_ROWS: u16 = 128;
const HISTORY_ROWS: usize = 512;
const HISTORY_BYTES: usize = 128 * 1024;
#[derive(Clone, Default)]
struct Cell {
    text: String,
    style: Style,
    wide: u8,
} // 0 blank, 1 normal, 2 lead, 3 continuation
#[derive(Default)]
enum Input {
    #[default]
    Ground,
    Escape,
    Charset,
    Csi(Vec<u8>),
    DiscardCsi,
    ControlString(bool),
    Utf8(Vec<u8>, usize),
}
pub fn bounds(cols: u16, rows: u16) -> (u16, u16) {
    (cols.clamp(1, MAX_COLS), rows.clamp(1, MAX_ROWS))
}
struct Primary {
    grid: Vec<Vec<Cell>>,
    x: usize,
    y: usize,
    saved: (usize, usize),
    style: Style,
    cursor_visible: bool,
    region: (usize, usize),
    origin: bool,
    wrap: bool,
    insert: bool,
}
pub struct Screen {
    cols: usize,
    rows: usize,
    grid: Vec<Vec<Cell>>,
    x: usize,
    y: usize,
    saved: (usize, usize),
    style: Style,
    input: Input,
    history: VecDeque<Line>,
    history_bytes: usize,
    primary: Option<Primary>,
    cursor_visible: bool,
    application_cursor: bool,
    region: (usize, usize),
    origin: bool,
    wrap: bool,
    insert: bool,
}
impl Screen {
    pub fn new(cols: u16, rows: u16) -> Self {
        let (cols, rows) = bounds(cols, rows);
        let (cols, rows) = (usize::from(cols), usize::from(rows));
        Self {
            cols,
            rows,
            grid: vec![vec![Cell::default(); cols]; rows],
            x: 0,
            y: 0,
            saved: (0, 0),
            style: Style::default(),
            input: Input::Ground,
            history: VecDeque::new(),
            history_bytes: 0,
            primary: None,
            cursor_visible: true,
            application_cursor: false,
            region: (0, rows - 1),
            origin: false,
            wrap: true,
            insert: false,
        }
    }
    fn line(cells: &[Cell]) -> Line {
        let mut line = Line::default();
        let end = cells
            .iter()
            .rposition(|c| c.wide != 0 || c.style.bg.is_some())
            .map_or(0, |n| n + 1);
        for c in &cells[..end] {
            if c.wide == 3 {
                continue;
            }
            if c.text.is_empty() {
                line.append_text(c.style, " ");
            } else {
                line.append_text(c.style, &c.text);
            }
        }
        line
    }
    fn remember(&mut self, row: Vec<Cell>) {
        self.remember_line(Self::line(&row));
    }
    fn remember_line(&mut self, line: Line) {
        self.history_bytes += line.len();
        self.history.push_back(line);
        while self.history.len() > HISTORY_ROWS || self.history_bytes > HISTORY_BYTES {
            if let Some(old) = self.history.pop_front() {
                self.history_bytes -= old.len();
            } else {
                break;
            }
        }
    }
    // Recycle existing row and cell allocations. Rotate the region once,
    // rather than shifting the entire grid and allocating rows per step.
    fn clear_rows(rows: &mut [Vec<Cell>], style: Style) {
        for row in rows {
            for cell in row {
                cell.text.clear();
                cell.style = style;
                cell.wide = 0;
            }
        }
    }
    fn scroll_up(&mut self, top: usize, bottom: usize, count: usize, history: bool) {
        let count = count.min(bottom - top + 1);
        if count == 0 {
            return;
        }
        if history && top == 0 && bottom == self.rows - 1 && self.primary.is_none() {
            for index in top..top + count {
                let line = Self::line(&self.grid[index]);
                self.remember_line(line);
            }
        }
        self.grid[top..=bottom].rotate_left(count);
        Self::clear_rows(&mut self.grid[bottom + 1 - count..=bottom], self.style);
    }
    fn scroll_down(&mut self, top: usize, bottom: usize, count: usize) {
        let count = count.min(bottom - top + 1);
        if count == 0 {
            return;
        }
        self.grid[top..=bottom].rotate_right(count);
        Self::clear_rows(&mut self.grid[top..top + count], self.style);
    }
    fn index(&mut self) {
        if self.y == self.region.1 {
            self.scroll_up(self.region.0, self.region.1, 1, true);
        } else if self.y + 1 < self.rows {
            self.y += 1;
        }
    }
    fn reverse_index(&mut self) {
        if self.y == self.region.0 {
            self.scroll_down(self.region.0, self.region.1, 1);
        } else {
            self.y = self.y.saturating_sub(1);
        }
    }
    fn newline(&mut self) {
        self.x = 0;
        self.index();
    }
    fn repair(row: &mut [Cell]) {
        for x in 0..row.len() {
            if (row[x].wide == 2 && (x + 1 == row.len() || row[x + 1].wide != 3))
                || (row[x].wide == 3 && (x == 0 || row[x - 1].wide != 2))
            {
                row[x] = Cell::default();
            }
        }
    }
    fn shift_cells(&mut self, insert: bool, count: usize) {
        let x = self.x.min(self.cols - 1);
        let count = count.min(self.cols - x);
        let row = &mut self.grid[self.y];
        if row[x].wide == 3 {
            Self::clear_cell(row, x);
        }
        let tail = &mut row[x..];
        if insert {
            tail.rotate_right(count);
            for c in &mut tail[..count] {
                *c = Cell {
                    style: self.style,
                    ..Cell::default()
                };
            }
        } else {
            tail.rotate_left(count);
            let end = tail.len();
            for c in &mut tail[end - count..] {
                *c = Cell {
                    style: self.style,
                    ..Cell::default()
                };
            }
        }
        Self::repair(row);
    }
    fn clear_cell(row: &mut [Cell], x: usize) {
        if x >= row.len() {
            return;
        }
        match row[x].wide {
            2 if x + 1 < row.len() => row[x + 1] = Cell::default(),
            3 if x > 0 => row[x - 1] = Cell::default(),
            _ => (),
        }
        row[x] = Cell::default();
    }
    fn erase(&mut self, y: usize, start: usize, end: usize) {
        let row = &mut self.grid[y];
        for x in start.min(self.cols)..end.min(self.cols) {
            Self::clear_cell(row, x);
            row[x].style = self.style;
        }
    }
    fn printable(&mut self, c: char) {
        let text = if c == '\\' {
            "\\".to_owned()
        } else {
            terminal_tree::display_name(OsStr::new(&c.to_string()))
        };
        // Escape invisible format/control characters into ordinary visible
        // characters; do not let them alter host text direction or controls.
        if text != c.to_string() {
            for ch in text.chars() {
                self.put(ch);
            }
        } else {
            self.put(c);
        }
    }
    fn invalid(&mut self, bytes: &[u8]) {
        for ch in terminal_tree::display_name(OsStr::from_bytes(bytes)).chars() {
            self.put(ch);
        }
    }
    fn put(&mut self, c: char) {
        let width = c.width().unwrap_or(0);
        if width == 0 {
            if self.x > 0 {
                let row = &mut self.grid[self.y];
                let mut x = (self.x - 1).min(self.cols - 1);
                if row[x].wide == 3 && x > 0 {
                    x -= 1;
                }
                if row[x].wide != 0 && row[x].text.len() + c.len_utf8() <= 32 {
                    row[x].text.push(c);
                }
            }
            return;
        }
        if width > self.cols {
            return;
        }
        if self.x + width > self.cols {
            if self.wrap {
                self.newline();
            } else {
                self.x = self.cols - width;
            }
        }
        if self.insert {
            self.shift_cells(true, width);
        }
        let row = &mut self.grid[self.y];
        Self::clear_cell(row, self.x);
        if width == 2 {
            Self::clear_cell(row, self.x + 1);
        }
        row[self.x] = Cell {
            text: c.to_string(),
            style: self.style,
            wide: width as u8,
        };
        if width == 2 {
            row[self.x + 1] = Cell {
                text: String::new(),
                style: self.style,
                wide: 3,
            };
        }
        self.x += width;
    }
    fn cursor(&mut self, x: usize, y: usize) {
        self.x = x.min(self.cols - 1);
        self.y = y.min(self.rows - 1);
    }
    pub fn alternate(&self) -> bool {
        self.primary.is_some()
    }
    pub fn application_cursor(&self) -> bool {
        self.application_cursor
    }
    fn switch_screen(&mut self, on: bool) {
        if on && self.primary.is_none() {
            let grid = std::mem::replace(
                &mut self.grid,
                vec![vec![Cell::default(); self.cols]; self.rows],
            );
            self.primary = Some(Primary {
                grid,
                x: self.x,
                y: self.y,
                saved: self.saved,
                style: self.style,
                cursor_visible: self.cursor_visible,
                region: self.region,
                origin: self.origin,
                wrap: self.wrap,
                insert: self.insert,
            });
            self.x = 0;
            self.y = 0;
            self.saved = (0, 0);
            self.style = Style::default();
            self.region = (0, self.rows - 1);
            self.origin = false;
            self.wrap = true;
            self.insert = false;
        } else if !on {
            if let Some(p) = self.primary.take() {
                self.grid = p.grid;
                self.saved = p.saved;
                self.style = p.style;
                self.cursor_visible = p.cursor_visible;
                self.region = p.region;
                self.origin = p.origin;
                self.wrap = p.wrap;
                self.insert = p.insert;
                self.cursor(p.x, p.y);
            }
        }
    }
    fn csi(&mut self, params: &[u8], cmd: u8) {
        if matches!(cmd, b'h' | b'l') && params.first() == Some(&b'?') {
            if let Ok(s) = std::str::from_utf8(&params[1..]) {
                for mode in s.split(';') {
                    let on = cmd == b'h';
                    match mode {
                        "1" => self.application_cursor = on,
                        "25" => self.cursor_visible = on,
                        "6" => {
                            self.origin = on;
                            self.cursor(0, if on { self.region.0 } else { 0 });
                        }
                        "7" => self.wrap = on,
                        // Treat all three alternate-buffer modes as a fresh
                        // isolated buffer; never mix alternate output into history.
                        "47" | "1047" | "1049" => self.switch_screen(on),
                        _ => (),
                    }
                }
            }
            return;
        }
        if cmd == b'm' {
            let _ = apply(&mut self.style, params);
            return;
        }
        let Ok(s) = std::str::from_utf8(params) else {
            return;
        };
        let Some(n) = s
            .split(';')
            .map(|p| {
                if p.is_empty() {
                    Some(0)
                } else {
                    p.parse::<u16>().ok().map(usize::from)
                }
            })
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let raw = n.first().copied().unwrap_or(0);
        let a = raw.max(1);
        let b = n.get(1).copied().unwrap_or(0).max(1);
        let top = if self.origin { self.region.0 } else { 0 };
        let bottom = if self.origin {
            self.region.1
        } else {
            self.rows - 1
        };
        match cmd {
            b'r' => {
                let end = n.get(1).copied().unwrap_or(0);
                let end = if end == 0 { self.rows } else { end };
                if a < end && end <= self.rows {
                    self.region = (a - 1, end - 1);
                    self.cursor(0, if self.origin { a - 1 } else { 0 });
                }
            }
            b'h' | b'l' if raw == 4 => self.insert = cmd == b'h',
            b'L' if (self.region.0..=self.region.1).contains(&self.y) => {
                self.scroll_down(self.y, self.region.1, a)
            }
            b'M' if (self.region.0..=self.region.1).contains(&self.y) => {
                self.scroll_up(self.y, self.region.1, a, false)
            }
            b'S' => self.scroll_up(self.region.0, self.region.1, a, false),
            b'T' => self.scroll_down(self.region.0, self.region.1, a),
            b'@' => self.shift_cells(true, a),
            b'P' => self.shift_cells(false, a),
            b'X' => self.erase(self.y, self.x, self.x.saturating_add(a)),
            b'A' => self.cursor(self.x, self.y.saturating_sub(a).max(top)),
            b'B' => self.cursor(self.x, self.y.saturating_add(a).min(bottom)),
            b'C' => self.cursor(self.x.saturating_add(a), self.y),
            b'D' => self.cursor(self.x.saturating_sub(a), self.y),
            b'E' => self.cursor(0, self.y.saturating_add(a).min(bottom)),
            b'F' => self.cursor(0, self.y.saturating_sub(a).max(top)),
            b'G' | b'\x60' => self.cursor(a - 1, self.y),
            b'd' => self.cursor(self.x, (top + a - 1).min(bottom)),
            b'H' | b'f' => self.cursor(b - 1, (top + a - 1).min(bottom)),
            b's' => self.saved = (self.x, self.y),
            b'u' => self.cursor(self.saved.0, self.saved.1),
            b'K' => match raw {
                0 => self.erase(self.y, self.x, self.cols),
                1 => self.erase(self.y, 0, self.x + 1),
                2 => self.erase(self.y, 0, self.cols),
                _ => (),
            },
            b'J' => match raw {
                0 => {
                    self.erase(self.y, self.x, self.cols);
                    for y in self.y + 1..self.rows {
                        self.erase(y, 0, self.cols);
                    }
                }
                1 => {
                    for y in 0..self.y {
                        self.erase(y, 0, self.cols);
                    }
                    self.erase(self.y, 0, self.x + 1);
                }
                2 => {
                    for y in 0..self.rows {
                        self.erase(y, 0, self.cols);
                    }
                }
                _ => (), // never erase scrollback on behalf of a child
            },
            _ => (),
        }
    }
    fn byte(&mut self, b: u8) {
        match std::mem::take(&mut self.input) {
            Input::Ground => match b {
                27 => self.input = Input::Escape,
                b'\r' => self.x = 0,
                b'\n' => self.newline(),
                8 => self.x = self.x.saturating_sub(1),
                b'\t' => self.x = ((self.x / 8 + 1) * 8).min(self.cols - 1),
                32..=126 => self.put(char::from(b)),
                0xc2..=0xf4 => {
                    let n = if b < 0xe0 {
                        2
                    } else if b < 0xf0 {
                        3
                    } else {
                        4
                    };
                    self.input = Input::Utf8(vec![b], n);
                }
                0x80..=0xff => self.invalid(&[b]),
                _ => (), // BEL, NUL and other C0 controls have no host effect
            },
            Input::Escape => match b {
                b'[' => self.input = Input::Csi(Vec::new()),
                b'(' | b')' | b'*' | b'+' => self.input = Input::Charset,
                b']' | b'P' | b'_' | b'^' | b'X' => self.input = Input::ControlString(false),
                b'D' => self.index(),
                b'M' => self.reverse_index(),
                b'E' => self.newline(),
                b'7' => self.saved = (self.x, self.y),
                b'8' => self.cursor(self.saved.0, self.saved.1),
                27 => self.input = Input::Escape,
                _ => (),
            },
            Input::Charset => {
                if b == 27 {
                    self.input = Input::Escape;
                }
            }
            Input::Csi(mut p) => {
                if (0x40..=0x7e).contains(&b) {
                    self.csi(&p, b);
                } else if b == 27 {
                    self.input = Input::Escape;
                } else if p.len() < 96 && (0x20..=0x3f).contains(&b) {
                    p.push(b);
                    self.input = Input::Csi(p);
                } else {
                    self.input = Input::DiscardCsi;
                }
            }
            Input::DiscardCsi => {
                if b == 27 {
                    self.input = Input::Escape;
                } else if !(0x40..=0x7e).contains(&b) {
                    self.input = Input::DiscardCsi;
                }
            }
            Input::ControlString(esc) => {
                // OSC/DCS/APC/PM/SOS are ignored, even across read chunks.
                if b != 7 && !(esc && b == b'\\') {
                    self.input = Input::ControlString(b == 27);
                }
            }
            Input::Utf8(mut bytes, n) => {
                if (0x80..=0xbf).contains(&b) {
                    bytes.push(b);
                    if bytes.len() == n {
                        match std::str::from_utf8(&bytes) {
                            Ok(s) => {
                                for c in s.chars() {
                                    self.printable(c);
                                }
                            }
                            Err(_) => self.invalid(&bytes),
                        }
                    } else {
                        self.input = Input::Utf8(bytes, n);
                    }
                } else {
                    self.invalid(&bytes);
                    self.byte(b);
                }
            }
        }
    }
    pub fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.byte(b);
        }
    }
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let (cols, rows) = bounds(cols, rows);
        let (cols, rows) = (usize::from(cols), usize::from(rows));
        while self.grid.len() > rows {
            if self.y >= rows {
                let row = self.grid.remove(0);
                if self.primary.is_none() {
                    self.remember(row);
                }
                self.y -= 1;
            } else {
                self.grid.pop();
            }
        }
        for row in &mut self.grid {
            row.resize(cols, Cell::default());
            if row.last().is_some_and(|c| c.wide == 2) {
                row[cols - 1] = Cell::default();
            }
        }
        self.grid.resize_with(rows, || vec![Cell::default(); cols]);
        if let Some(p) = &mut self.primary {
            while p.grid.len() > rows {
                if p.y >= rows {
                    p.grid.remove(0);
                    p.y -= 1;
                } else {
                    p.grid.pop();
                }
            }
            for row in &mut p.grid {
                row.resize(cols, Cell::default());
                if row.last().is_some_and(|c| c.wide == 2) {
                    row[cols - 1] = Cell::default();
                }
            }
            p.grid.resize_with(rows, || vec![Cell::default(); cols]);
            p.x = p.x.min(cols - 1);
            p.y = p.y.min(rows - 1);
            p.region = (0, rows - 1);
            p.origin = false;
        }
        self.cols = cols;
        self.rows = rows;
        self.region = (0, rows - 1);
        self.origin = false;
        self.cursor(self.x, self.y);
    }
    pub fn lines(&self) -> Vec<Line> {
        self.display_lines(None)
    }
    pub fn display_lines(&self, cursor: Option<(Color, Color)>) -> Vec<Line> {
        let mut lines: Vec<_> = if self.alternate() {
            Vec::new()
        } else {
            self.history.iter().cloned().collect()
        };
        let last = if self.alternate() {
            self.rows - 1
        } else {
            self.grid
                .iter()
                .rposition(|row| row.iter().any(|c| c.wide != 0 || c.style.bg.is_some()))
                .unwrap_or(0)
                .max(self.y)
        };
        for (y, row) in self.grid[..=last].iter().enumerate() {
            if let Some((fg, bg)) = cursor.filter(|_| self.cursor_visible && self.y == y) {
                let mut row = row.clone();
                let mut x = self.x.min(self.cols - 1);
                if row[x].wide == 3 && x > 0 {
                    x -= 1;
                }
                row[x].style.fg = Some(fg);
                row[x].style.bg = Some(bg);
                if row[x].wide == 0 {
                    row[x].wide = 1;
                    row[x].text = " ".into();
                }
                lines.push(Self::line(&row));
            } else {
                lines.push(Self::line(row));
            }
        }
        lines
    }
}
pub fn parse(bytes: &[u8]) -> Vec<Line> {
    // Command console has no interactive tty width. Use the same bounded
    // virtual screen to support carriage-return progress and ANSI colors.
    let mut screen = Screen::new(512, 32);
    screen.feed(bytes);
    screen.lines()
}
#[cfg(test)]
#[path = "shell_text_validation.rs"]
mod validation;
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sgr_is_data_not_host_control() {
        let lines = parse(
            b"\x1b[1;31mred\nstill red\x1b[0m plain \x1b]52;c;payload\x07\n\x1b[38;2;1;2;3mRGB",
        );
        assert_eq!(lines[0].text(), "red");
        assert_eq!(lines[0].spans[0].0.fg, Some(Color::AnsiValue(1)));
        assert!(lines[0].spans[0].0.bold);
        assert_eq!(lines[1].spans[0].0, lines[0].spans[0].0);
        assert!(lines[1].text().contains("plain"));
        assert!(!lines[1].text().contains('\x1b'));
        assert_eq!(
            lines[2].spans[0].0.fg,
            Some(Color::Rgb { r: 1, g: 2, b: 3 })
        );
        let mut output = Vec::new();
        lines[1]
            .draw(&mut output, 80, Color::White, Color::Black)
            .unwrap();
        assert!(!output.windows(4).any(|w| w == b"\x1b]52"));
        assert_eq!(
            parse(b"\x1b[38;2;999;0;0mX")[0].spans[0].0,
            Style::default()
        );
    }
    #[test]
    fn progress_cursor_erase_and_chunked_input() {
        let mut s = Screen::new(20, 4);
        s.feed(b"progress 10%\rprogress 100%\x1b[K\nsecond");
        assert_eq!(s.lines()[0].text(), "progress 100%");
        s.feed(b"\x1b[1;1Hdone\x1b[K\x1b[2;");
        s.feed(b"1Hupdated\x1b[K");
        assert_eq!(s.lines()[0].text(), "done");
        assert_eq!(s.lines()[1].text(), "updated");
        s.feed(b"\x1b]52;c;ignored");
        s.feed(b"\x1b\\");
        assert_eq!(s.lines()[1].text(), "updated");
        s.feed(b"\n");
        let thai = "ไทย".as_bytes();
        s.feed(&thai[..2]);
        s.feed(&thai[2..]);
        assert_eq!(s.lines()[2].text(), "ไทย");
        s.feed(b"\x1b[65535;65535H!");
        assert_eq!(s.x, 20);
        assert_eq!(s.y, 3);
        s.resize(8, 2);
        assert_eq!((s.cols, s.rows), (8, 2));
    }
    #[test]
    fn scrollback_and_wide_overwrite_are_bounded() {
        let mut s = Screen::new(8, 2);
        s.feed("日A\rX".as_bytes());
        assert_eq!(s.lines()[0].text(), "X A");
        for _ in 0..800 {
            s.feed(b"\nline");
        }
        assert!(s.history.len() <= HISTORY_ROWS);
        assert!(s.history_bytes <= HISTORY_BYTES);
    }
    #[test]
    fn alternate_isolated_and_cursor_local() {
        let mut s = Screen::new(16, 4);
        s.feed(b"primary\x1b[?1049h\x1b[?1h\x1b[?25lALT");
        assert!(s.alternate() && s.application_cursor() && !s.cursor_visible);
        assert_eq!(s.lines().len(), 4);
        assert_eq!(s.lines()[0].text(), "ALT");
        assert!(s.display_lines(Some((Color::Black, Color::White)))[0]
            .spans
            .iter()
            .all(|(st, _)| st.bg.is_none()));
        s.feed(b"\n\n\n\nnew");
        assert!(s.history.is_empty());
        s.resize(12, 3);
        s.feed(b"\x1b[?1049l\x1b[?1l");
        assert!(!s.alternate() && !s.application_cursor() && s.cursor_visible);
        assert_eq!(s.lines()[0].text(), "primary");
        let line = s.display_lines(Some((Color::Black, Color::White)));
        assert!(line[0]
            .spans
            .iter()
            .any(|(st, _)| st.bg == Some(Color::White)));
        assert_eq!(s.lines()[0].text(), "primary");
    }
    #[test]
    fn scroll_flood_reuses_rows_and_preserves_region() {
        let mut s = Screen::new(512, 128);
        s.feed(b"header\x1b[128;1Hfooter\x1b[2;127r\x1b[44m");
        let allocations = |screen: &Screen| {
            let mut pointers: Vec<_> = screen.grid.iter().map(|r| r.as_ptr()).collect();
            pointers.sort_unstable();
            pointers
        };
        let before = allocations(&s);
        for _ in 0..256 {
            s.feed(b"\x1b[65535S\x1b[65535T");
        }
        assert_eq!(allocations(&s), before);
        assert_eq!(Screen::line(&s.grid[0]).text(), "header");
        assert_eq!(Screen::line(&s.grid[127]).text(), "footer");
        assert!(s.history.is_empty());
        assert!(s.grid[1..127].iter().flatten().all(|cell| {
            cell.wide == 0 && cell.text.is_empty() && cell.style.bg == Some(Color::AnsiValue(4))
        }));
    }
    #[test]
    fn batched_scroll_preserves_history_order_and_style() {
        let mut s = Screen::new(8, 4);
        s.feed(b"one\ntwo\nthree\nfour\x1b[44m");
        s.scroll_up(0, 3, 2, true);
        assert_eq!(
            s.history.iter().map(Line::text).collect::<Vec<_>>(),
            ["one", "two"]
        );
        assert_eq!(Screen::line(&s.grid[0]).text(), "three");
        assert_eq!(Screen::line(&s.grid[1]).text(), "four");
        assert!(s.grid[2..]
            .iter()
            .flatten()
            .all(|c| c.style.bg == Some(Color::AnsiValue(4))));
        s.scroll_down(0, 3, 2);
        assert_eq!(Screen::line(&s.grid[2]).text(), "three");
        assert_eq!(Screen::line(&s.grid[3]).text(), "four");
        assert_eq!(s.history.len(), 2);
    }
    #[test]
    fn scroll_region_and_line_edits_preserve_fixed_rows() {
        let mut s = Screen::new(12, 5);
        s.feed(b"header\none\ntwo\nthree\nfooter\x1b[2;4r\x1b[4;1H\nnew");
        let text: Vec<_> = s.lines().iter().map(Line::text).collect();
        assert_eq!(text, ["header", "two", "three", "new", "footer"]);
        s.feed(b"\x1b[2;1H\x1b[Linsert");
        let text: Vec<_> = s.lines().iter().map(Line::text).collect();
        assert_eq!(text, ["header", "insert", "two", "three", "footer"]);
        s.feed(b"\x1b[2;1H\x1b[M");
        assert_eq!(s.lines()[1].text(), "two");
        assert_eq!(s.lines()[4].text(), "footer");
        assert!(s.history.is_empty());
        s.feed(b"\x1b[?6h\x1b[1;1Horigin");
        assert_eq!(s.lines()[1].text(), "origin");
        assert_eq!(s.lines()[0].text(), "header");
    }
    #[test]
    fn character_edits_inverse_and_wide_integrity() {
        let mut s = Screen::new(10, 3);
        s.feed(b"abcd\x1b[1;2H\x1b[2@XY");
        assert_eq!(s.lines()[0].text(), "aXYbcd");
        s.feed(b"\x1b[1;2H\x1b[2P");
        assert_eq!(s.lines()[0].text(), "abcd");
        s.feed(b"\x1b[1;2H\x1b[2X");
        assert_eq!(s.lines()[0].text(), "a  d");
        s.feed(b"\x1b[2;1H\x1b[7mreverse\x1b[27m");
        assert!(s.lines()[1].spans[0].0.inverse);
        s.feed("\x1b[3;1H日Z\x1b[3;2H\x1b[P".as_bytes());
        assert!(s.grid[2].iter().all(|c| c.wide != 2 && c.wide != 3));
    }
    #[test]
    fn adversarial_sequences_and_repeated_resize_keep_screen_invariants() {
        let mut screen = Screen::new(80, 24);
        let sequences: &[&[u8]] = &[
            b"\x1b[65535;65535H\x1b[65535P\x1b[65535@",
            b"\x1b[65535S\x1b[65535T\x1b[65535X",
            b"\x1b[?1049h\x1b[1;2r\x1b[?6h\x1b[999999999999H",
            b"\x1b[?1049l\x1b[?7l\x1b[4h\xff\xf0\x80\x1b[2J",
            "ไทย界🙂".as_bytes(),
        ];
        for (cols, rows) in [(0, 0), (1, 1), (2, 2), (80, 24), (512, 128), (1, 1)] {
            screen.resize(cols, rows);
            for sequence in sequences {
                for byte in *sequence {
                    screen.feed(&[*byte]);
                }
                assert_eq!(screen.grid.len(), screen.rows);
                assert!(screen.grid.iter().all(|r| r.len() == screen.cols));
                assert!(screen.x <= screen.cols && screen.y < screen.rows);
                let _ = screen.display_lines(Some((Color::White, Color::Black)));
            }
        }
    }
    #[test]
    fn malformed_and_wide_text_are_bounded() {
        let lines = parse("ไทย\x1b[32m日\x1b[0mZ".as_bytes());
        let mut out = Vec::new();
        lines[0]
            .draw(&mut out, 2, Color::White, Color::Black)
            .unwrap();
        assert!(!String::from_utf8(out).unwrap().contains("Z"));
    }
}
