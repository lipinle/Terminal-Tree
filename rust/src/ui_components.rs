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

/// Resolve readable ink for an RGB surface without discarding a custom
/// foreground when it already meets normal-text contrast.
pub(crate) fn readable_ink(foreground: Color, background: Color) -> Color {
    fn luminance(color: Color) -> Option<f64> {
        let Color::Rgb { r, g, b } = color else {
            return None;
        };
        let linear = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        Some(0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b))
    }
    let (Some(fg), Some(bg)) = (luminance(foreground), luminance(background)) else {
        return foreground;
    };
    if (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05) >= 4.5 {
        foreground
    } else if (bg + 0.05) / 0.05 >= 1.05 / (bg + 0.05) {
        Color::Black
    } else {
        Color::White
    }
}

type DialogPalette = (Color, Color, Color, Color);

thread_local! {
    static ACTIVE_PALETTE: std::cell::Cell<Option<DialogPalette>> = const { std::cell::Cell::new(None) };
}

fn palette_for(prefs: &crate::app_settings::Preferences) -> DialogPalette {
    let panel = surface(prefs.background, prefs.foreground);
    (prefs.foreground, panel, prefs.selection, prefs.accent)
}

pub(crate) fn set_dialog_palette(prefs: &crate::app_settings::Preferences) {
    ACTIVE_PALETTE.with(|value| value.set(Some(palette_for(prefs))));
}

pub(crate) fn dialog_palette() -> DialogPalette {
    ACTIVE_PALETTE
        .with(std::cell::Cell::get)
        .unwrap_or_else(|| palette_for(&crate::app_settings::Preferences::default()))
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
    fn modal_palette_follows_preferences_on_the_ui_thread() {
        let original = dialog_palette();
        let prefs = crate::app_settings::Preferences {
            foreground: Color::Rgb { r: 5, g: 5, b: 5 },
            ..Default::default()
        };
        set_dialog_palette(&prefs);
        assert_eq!(dialog_palette(), palette_for(&prefs));
        ACTIVE_PALETTE.with(|value| value.set(Some(original)));
    }

    #[test]
    fn readable_ink_preserves_contrast_and_repairs_low_contrast() {
        let dark = Color::Rgb { r: 0, g: 0, b: 0 };
        let light = Color::Rgb {
            r: 255,
            g: 255,
            b: 255,
        };
        assert_eq!(readable_ink(light, dark), light);
        assert_eq!(readable_ink(dark, dark), Color::White);
        assert_eq!(readable_ink(light, light), Color::Black);
        assert_eq!(readable_ink(Color::Reset, dark), Color::Reset);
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
