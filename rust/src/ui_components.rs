//! Shared cell UI primitives. A component's draw bounds also define its hit area.
use crossterm::{
    cursor::MoveTo,
    queue,
    style::{Color, Print, SetBackgroundColor, SetForegroundColor},
};
use std::io::{self, Write};
use unicode_width::UnicodeWidthStr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellBand {
    pub x: u16,
    pub y: u16,
    pub width: u16,
}

impl CellBand {
    pub(crate) fn contains(self, x: u16, y: u16) -> bool {
        y == self.y && x.checked_sub(self.x).is_some_and(|dx| dx < self.width)
    }

    pub(crate) fn fit(self, available: u16) -> bool {
        self.width > 0 && self.x <= available && self.width <= available - self.x
    }

    pub(crate) fn paint(
        self,
        out: &mut impl Write,
        text: &str,
        foreground: Color,
        background: Color,
    ) -> io::Result<()> {
        if self.width == 0 {
            return Ok(());
        }
        let text = crate::clip(text, usize::from(self.width));
        let padding = usize::from(self.width).saturating_sub(text.width());
        queue!(
            out,
            MoveTo(self.x, self.y),
            SetForegroundColor(foreground),
            SetBackgroundColor(background),
            Print(text),
            Print(" ".repeat(padding))
        )
    }
}

/// A subtle surface distinct from the canvas, respecting custom themes.
pub(crate) fn surface(background: Color, foreground: Color) -> Color {
    match (background, foreground) {
        (
            Color::Rgb { r, g, b },
            Color::Rgb {
                r: fr,
                g: fg,
                b: fb,
            },
        ) => {
            let mix = |base: u8, text: u8| ((u16::from(base) * 15 + u16::from(text)) / 16) as u8;
            Color::Rgb {
                r: mix(r, fr),
                g: mix(g, fg),
                b: mix(b, fb),
            }
        }
        _ => background,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_and_hits_agree_at_every_width() {
        for width in 0..120 {
            let item = CellBand {
                x: 15,
                y: 0,
                width: 4,
            };
            for x in 0..120 {
                assert_eq!(
                    item.fit(width) && item.contains(x, 0),
                    width >= 19 && (15..19).contains(&x)
                );
                assert!(!item.contains(x, 1));
            }
        }
        assert!(!CellBand {
            x: u16::MAX,
            y: 0,
            width: 2,
        }
        .fit(u16::MAX));
    }

    #[test]
    fn theme_surface_is_bounded_and_distinct() {
        let bg = Color::Rgb {
            r: 16,
            g: 32,
            b: 48,
        };
        let fg = Color::Rgb {
            r: 240,
            g: 224,
            b: 208,
        };
        assert_eq!(
            surface(bg, fg),
            Color::Rgb {
                r: 30,
                g: 44,
                b: 58
            }
        );
        assert_eq!(surface(Color::Black, Color::White), Color::Black);
    }
}
