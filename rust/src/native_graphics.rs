//! Kitty direct RGB graphics. Only locally encoded, validated pixel data.
//! No terminal queries, no filenames, no raw helper control sequences.
use crossterm::{cursor::MoveTo, queue};
use std::io::{self, Write};
use terminal_tree::visual_preview::Frame;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Unicode,
    Kitty,
    X11,
    Sixel,
}
impl Backend {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unicode => "Unicode",
            Self::Kitty => "Kitty RGB",
            Self::X11 => "X11 RGB",
            Self::Sixel => "Sixel (expanded only)",
        }
    }
}
fn select(
    mode: &str,
    term: &str,
    program: &str,
    kitty: bool,
    x11: bool,
    multiplexed: bool,
) -> Backend {
    if multiplexed {
        return Backend::Unicode;
    }
    match mode {
        "unicode" => Backend::Unicode,
        "kitty" | "ghostty" | "wezterm" | "konsole" => Backend::Kitty,
        "sixel" => Backend::Sixel,
        "alacritty" | "ptyxis" | "cosmic-term" => Backend::Unicode,
        "x11" => {
            if x11 {
                Backend::X11
            } else {
                Backend::Unicode
            }
        }
        "" | "auto" => {
            if (term == "xterm-kitty" && kitty)
                || term == "xterm-ghostty"
                || program == "ghostty"
                || term == "wezterm"
                || matches!(program, "WezTerm" | "wezterm")
            {
                Backend::Kitty
            } else if term == "foot" || term == "foot-extra" || term == "mlterm" {
                Backend::Sixel
            } else {
                Backend::Unicode
            }
        }
        _ => Backend::Unicode,
    }
}
pub fn backend() -> Backend {
    select(
        &std::env::var("TT_GRAPHICS").unwrap_or_default(),
        &std::env::var("TERM").unwrap_or_default(),
        &std::env::var("TERM_PROGRAM").unwrap_or_default(),
        std::env::var_os("KITTY_WINDOW_ID").is_some(),
        super::x11_overlay::supported(),
        std::env::var_os("TMUX").is_some() || std::env::var_os("STY").is_some(),
    )
}
pub fn supported() -> bool {
    matches!(backend(), Backend::Kitty | Backend::X11)
}
pub fn expanded_supported() -> bool {
    backend() != Backend::Unicode
}
fn cell_dimensions() -> (u32, u32) {
    // Actual window pixel dimensions when available; conservative estimate otherwise.
    super::x11_overlay::cell_size().unwrap_or_else(|| {
        crossterm::terminal::window_size()
            .ok()
            .filter(|s| s.width > 0 && s.height > 0 && s.columns > 0 && s.rows > 0)
            .map(|s| {
                (
                    (u32::from(s.width) / u32::from(s.columns)).clamp(1, 64),
                    (u32::from(s.height) / u32::from(s.rows)).clamp(1, 128),
                )
            })
            .unwrap_or((10, 20))
    })
}
pub fn pixel_bounds(cols: u16, rows: u16) -> (u32, u32) {
    let (cw, ch) = cell_dimensions();
    (
        (u32::from(cols) * cw).clamp(1, 1024),
        (u32::from(rows) * ch).clamp(1, 1024),
    )
}
fn b64(input: &[u8]) -> Vec<u8> {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = Vec::with_capacity(input.len().div_ceil(3) * 4);
    for b in input.chunks(3) {
        let a = b[0];
        let c = *b.get(1).unwrap_or(&0);
        let d = *b.get(2).unwrap_or(&0);
        out.extend([
            A[(a >> 2) as usize],
            A[((a & 3) << 4 | c >> 4) as usize],
            if b.len() > 1 {
                A[((c & 15) << 2 | d >> 6) as usize]
            } else {
                b'='
            },
            if b.len() > 2 {
                A[(d & 63) as usize]
            } else {
                b'='
            },
        ]);
    }
    out
}
fn encode(
    out: &mut impl Write,
    id: u32,
    w: usize,
    h: usize,
    pixels: &[u8],
    cols: u16,
    rows: u16,
) -> io::Result<()> {
    if w == 0
        || h == 0
        || w > 1024
        || h > 1024
        || pixels.len() != w * h * 3
        || cols == 0
        || rows == 0
    {
        return Err(io::Error::other("invalid native graphics frame"));
    }
    // 3072 raw bytes => at most 4096 base64 bytes, no padding except final chunk.
    let total = pixels.len().div_ceil(3072);
    for (i, chunk) in pixels.chunks(3072).enumerate() {
        let more = u8::from(i + 1 < total);
        if i == 0 {
            write!(
                out,
                "\x1b_Ga=T,t=d,f=24,s={w},v={h},i={id},c={cols},r={rows},C=1,q=2,m={more};"
            )?;
        } else {
            write!(out, "\x1b_Gq=2,m={more};")?;
        }
        out.write_all(&b64(chunk))?;
        out.write_all(b"\x1b\\")?;
    }
    Ok(())
}
fn fit_cells(image: (usize, usize), area: (u16, u16), cell: (u32, u32)) -> (u16, u16) {
    let (cols, rows) = (area.0.max(1), area.1.max(1));
    let (cw, ch) = (f64::from(cell.0.max(1)), f64::from(cell.1.max(1)));
    let (iw, ih) = (image.0.max(1) as f64, image.1.max(1) as f64);
    let scale = (f64::from(cols) * cw / iw).min(f64::from(rows) * ch / ih);
    let c = (iw * scale / cw).round() as u16;
    let r = (ih * scale / ch).round() as u16;
    (c.clamp(1, cols), r.clamp(1, rows))
}

pub fn fit(frame: &Frame, cols: u16, rows: u16) -> (u16, u16) {
    // The decoder's 1024-pixel cap is not the terminal's physical aspect ratio.
    fit_cells((frame.width, frame.height), (cols, rows), cell_dimensions())
}
pub struct Slot {
    id: u32,
    visible: bool,
    overlay: Option<super::x11_overlay::Overlay>,
}
impl Slot {
    pub fn new(salt: u32) -> Self {
        Self {
            id: (std::process::id().wrapping_mul(2654435761) ^ salt).max(1),
            visible: false,
            overlay: None,
        }
    }
    pub fn clear(&mut self) -> io::Result<()> {
        self.overlay = None;
        if self.visible {
            let mut out = io::stdout().lock();
            write!(out, "\x1b_Ga=d,d=I,i={},q=2;\x1b\\", self.id)?;
            out.flush()?;
            self.visible = false;
        }
        Ok(())
    }
    pub fn overlay_expired(&mut self) -> bool {
        if let Some(o) = &mut self.overlay {
            if !o.alive() {
                self.overlay = None;
                return true;
            }
        }
        false
    }
    pub fn show(&mut self, frame: &Frame, x: u16, y: u16, cols: u16, rows: u16) -> io::Result<()> {
        self.clear()?;
        match backend() {
            Backend::X11 => {
                self.overlay = Some(super::x11_overlay::Overlay::start(frame, x, y, cols, rows)?);
                return Ok(());
            }
            Backend::Kitty => (),
            _ => return Err(io::Error::other("native RGB graphics backend unavailable")),
        }
        let mut buf = Vec::new();
        queue!(buf, MoveTo(x, y))?;
        encode(
            &mut buf,
            self.id,
            frame.width,
            frame.height,
            frame.rgb(),
            cols,
            rows,
        )?;
        self.visible = true; // cleanup even on a partial write
        let mut out = io::stdout().lock();
        out.write_all(&buf)?;
        out.flush()
    }
}
/// Original pictograms for standard folders, independent of desktop icon packs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderMark {
    Plain,
    Desktop,
    Document,
    Download,
    Music,
    Picture,
    Video,
    Public,
    Template,
}

impl FolderMark {
    pub fn for_name(name: &str) -> Self {
        match name {
            "Desktop" => Self::Desktop,
            "Documents" => Self::Document,
            "Downloads" => Self::Download,
            "Music" => Self::Music,
            "Pictures" => Self::Picture,
            "Videos" => Self::Video,
            "Public" => Self::Public,
            "Templates" => Self::Template,
            _ => Self::Plain,
        }
    }

    fn ink(self, x: usize, y: usize) -> bool {
        if !(16..32).contains(&x) || !(12..26).contains(&y) {
            return false;
        }
        let x = x - 16;
        let y = y - 12;
        match self {
            Self::Plain => false,
            Self::Desktop => {
                (y <= 8 && (x <= 1 || x >= 14 || y == 0 || y == 8))
                    || (y >= 9 && (7..=8).contains(&x))
                    || (y == 12 && (4..=11).contains(&x))
            }
            Self::Document => (2..14).contains(&x) && matches!(y, 2 | 5 | 8 | 11),
            Self::Download => {
                ((7..=8).contains(&x) && y < 9)
                    || ((5..=10).contains(&y) && x.abs_diff(7) == 10 - y)
                    || (y == 12 && (2..14).contains(&x))
            }
            Self::Music => {
                ((9..=10).contains(&x) && y < 11)
                    || (y <= 2 && (9..15).contains(&x))
                    || ((4..11).contains(&x) && (9..13).contains(&y))
            }
            Self::Picture => {
                (x.abs_diff(4) <= y.saturating_sub(6) && y >= 6)
                    || (x.abs_diff(11) <= y.saturating_sub(4) && y >= 4)
                    || ((2..=4).contains(&x) && (1..=3).contains(&y))
            }
            Self::Video => (4..=11).contains(&x) && y.abs_diff(6) <= 11 - x,
            Self::Public => {
                let head = (3..=5).contains(&x) || (10..=12).contains(&x);
                (head && y < 4)
                    || ((x.abs_diff(4) <= 3 || x.abs_diff(11) <= 3) && (5..12).contains(&y))
            }
            Self::Template => {
                (2..14).contains(&x)
                    && (2..12).contains(&y)
                    && (x <= 3 || x >= 12 || y <= 3 || y >= 10)
            }
        }
    }
}

/// Fixed-size original bitmap artwork. No image decoding or file IO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridIcon {
    pub x: u16,
    pub y: u16,
    pub folder: bool,
    pub mark: FolderMark,
    pub tint: [u8; 3],
    pub background: [u8; 3],
}

impl GridIcon {
    fn pixels(self) -> Vec<u8> {
        const WIDTH: usize = 48;
        const HEIGHT: usize = 32;
        let mut rgb = Vec::with_capacity(WIDTH * HEIGHT * 3);
        for y in 0..HEIGHT {
            for x in 0..WIDTH {
                let inside = if self.folder {
                    ((4..44).contains(&x) && (10..29).contains(&y))
                        || ((4..22).contains(&x) && (5..10).contains(&y))
                } else {
                    ((12..36).contains(&x) && (4..29).contains(&y))
                        && !(x >= 30 && y < 10 && x - 30 > y - 4)
                };
                let pixel = if inside {
                    let light = if self.folder {
                        if y < 10 {
                            -24
                        } else {
                            24 - (y as i16 - 10) * 2
                        }
                    } else {
                        16 - (y as i16 - 4)
                    };
                    if self.folder && self.mark.ink(x, y) {
                        let contrast = if self.tint[0] > 200 && self.tint[1] > 150 {
                            65
                        } else {
                            245
                        };
                        [contrast; 3]
                    } else {
                        self.tint
                            .map(|v| (i16::from(v) + light).clamp(0, 255) as u8)
                    }
                } else {
                    self.background
                };
                rgb.extend_from_slice(&pixel);
            }
        }
        rgb
    }
}

pub const MAX_GRID_ICONS: usize = 32;

pub fn grid_enabled() -> bool {
    std::env::var("TT_GRID_GRAPHICS").as_deref() != Ok("0")
        && backend() == Backend::Kitty
        && std::env::var_os("SSH_CONNECTION").is_none()
        && std::env::var_os("SSH_TTY").is_none()
}

/// Keep only a bounded visible tile set. Delete only our own image IDs.
#[derive(Default)]
pub struct GridIcons {
    placed: Vec<(GridIcon, Slot)>,
}

impl GridIcons {
    pub fn clear(&mut self) -> io::Result<()> {
        for (_, slot) in &mut self.placed {
            slot.clear()?;
        }
        self.placed.clear();
        Ok(())
    }

    pub fn present(&mut self, icons: &[GridIcon]) -> io::Result<()> {
        if icons.len() > MAX_GRID_ICONS {
            return Err(io::Error::other("grid image limit exceeded"));
        }
        while self.placed.len() > icons.len() {
            if let Some((_, mut slot)) = self.placed.pop() {
                slot.clear()?;
            }
        }
        for (index, icon) in icons.iter().enumerate() {
            if self
                .placed
                .get(index)
                .is_some_and(|(old, slot)| old == icon && slot.visible)
            {
                continue;
            }
            if index == self.placed.len() {
                self.placed.push((*icon, Slot::new(256 + index as u32)));
            }
            let (old, slot) = &mut self.placed[index];
            slot.clear()?;
            let mut buf = Vec::new();
            queue!(buf, MoveTo(icon.x, icon.y))?;
            encode(&mut buf, slot.id, 48, 32, &icon.pixels(), 6, 2)?;
            slot.visible = true;
            let mut out = io::stdout().lock();
            out.write_all(&buf)?;
            out.flush()?;
            *old = *icon;
        }
        Ok(())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let _ = self.clear();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generated_grid_pixels_are_bounded_and_deterministic() {
        for folder in [false, true] {
            let icon = GridIcon {
                x: 20,
                y: 4,
                folder,
                mark: FolderMark::Plain,
                tint: [220, 160, 40],
                background: [24, 25, 27],
            };
            let rgb = icon.pixels();
            assert_eq!(rgb.len(), 48 * 32 * 3);
            assert_eq!(&rgb[..3], &icon.background);
            assert!(rgb.chunks_exact(3).any(|p| p == icon.tint));
            assert_eq!(rgb, icon.pixels());
        }
    }

    #[test]
    fn special_folder_art_is_distinct() {
        let plain = GridIcon {
            x: 0,
            y: 0,
            folder: true,
            mark: FolderMark::Plain,
            tint: [38, 170, 156],
            background: [24, 25, 27],
        };
        let marks = [
            "Desktop",
            "Documents",
            "Downloads",
            "Music",
            "Pictures",
            "Videos",
            "Public",
            "Templates",
        ];
        for name in marks {
            let marked = GridIcon {
                mark: FolderMark::for_name(name),
                ..plain
            };
            assert_ne!(marked.pixels(), plain.pixels());
        }
    }

    #[test]
    fn conservative_backend_selection() {
        use Backend::*;
        assert_eq!(
            select("", "xterm-256color", "", false, false, false),
            Unicode
        );
        assert_eq!(select("", "xterm-kitty", "", true, false, false), Kitty);
        assert_eq!(select("", "xterm-ghostty", "", false, false, false), Kitty);
        assert_eq!(
            select("", "xterm-256color", "ghostty", false, false, false),
            Kitty
        );
        assert_eq!(
            select("ghostty", "xterm-ghostty", "", false, false, false),
            Kitty
        );
        assert_eq!(
            select("ghostty", "xterm-ghostty", "", false, false, true),
            Unicode
        );
        assert_eq!(
            select("", "xterm-256color", "WezTerm", false, false, false),
            Kitty
        );
        assert_eq!(select("", "wezterm", "", false, false, false), Kitty);
        assert_eq!(
            select("wezterm", "wezterm", "", false, false, true),
            Unicode
        );
        assert_eq!(
            select("konsole", "xterm-256color", "konsole", false, false, false),
            Kitty
        );
        for terminal in ["alacritty", "ptyxis", "cosmic-term"] {
            assert_eq!(
                select(terminal, "xterm-256color", "", false, false, false),
                Unicode
            );
        }
        assert_eq!(select("", "foot", "", false, false, false), Sixel);
        assert_eq!(select("sixel", "xterm", "", false, false, false), Sixel);
        assert_eq!(select("x11", "xterm", "", false, false, false), Unicode);
        assert_eq!(select("x11", "xterm", "", false, true, false), X11);
        assert_eq!(select("kitty", "xterm", "", false, false, true), Unicode);
        assert_eq!(
            select("unknown", "xterm-kitty", "", true, false, false),
            Unicode
        );
    }
    #[test]
    fn placement_preserves_physical_aspect_above_decoder_limit() {
        assert_eq!(fit_cells((512, 512), (160, 40), (10, 20)), (80, 40));
        assert_eq!(fit_cells((512, 512), (80, 80), (10, 20)), (80, 40));
        assert_eq!(fit_cells((640, 320), (100, 60), (10, 20)), (100, 25));
        assert_eq!(fit_cells((320, 640), (100, 60), (10, 20)), (60, 60));
        assert_eq!(fit_cells((1, 1), (0, 0), (0, 0)), (1, 1));
    }

    #[test]
    fn base64_and_chunk_bounds() {
        assert_eq!(b64(b"f"), b"Zg==");
        assert_eq!(b64(b"foo"), b"Zm9v");
        let mut out = Vec::new();
        encode(&mut out, 42, 40, 40, &vec![0; 4800], 4, 4).unwrap();
        let s = std::str::from_utf8(&out).unwrap();
        let chunks: Vec<_> = s.split("\x1b\\").filter(|s| !s.is_empty()).collect();
        assert_eq!(chunks.len(), 2);
        assert!(chunks[0].contains("m=1;"));
        assert!(chunks[1].contains("m=0;"));
        assert!(chunks
            .iter()
            .all(|s| s.split_once(';').unwrap().1.len() <= 4096));
        assert!(encode(&mut out, 1, 1025, 1, &[], 1, 1).is_err());
    }
}
