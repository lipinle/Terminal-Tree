#![no_main]
#![forbid(unsafe_code)]

use crossterm::style::Color;
use libfuzzer_sys::fuzz_target;
use unicode_width::UnicodeWidthChar;

#[allow(dead_code)]
#[path = "../../src/shell_text.rs"]
mod shell_text;

// Same width clipping as the main binary; the parser itself is the actual
// production module, not a reimplementation.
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

fn render(screen: &shell_text::Screen) -> Vec<u8> {
    let lines = screen.display_lines(Some((Color::White, Color::Black)));
    assert!(lines.len() <= 512 + 128);
    assert!(lines.iter().map(|line| line.len()).sum::<usize>() <= 128 * 1024 + 512 * 128 * 32);
    let mut out = Vec::new();
    for line in lines {
        line.draw(&mut out, 512, Color::White, Color::Black)
            .expect("writing into a Vec cannot fail");
        out.push(b'\n');
    }
    out
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 || data.len() > 4096 {
        return;
    }
    let sizes = [(1, 1), (2, 2), (8, 4), (80, 24), (512, 128)];
    let (cols, rows) = sizes[usize::from(data[0]) % sizes.len()];
    let (new_cols, new_rows) = sizes[usize::from(data[1]) % sizes.len()];
    let chunk = usize::from(data[2]) % 32 + 1;
    let mut whole = shell_text::Screen::new(cols, rows);
    let mut split = shell_text::Screen::new(cols, rows);
    let payload = &data[3..];
    let midpoint = payload.len() / 2;
    for (index, part) in [&payload[..midpoint], &payload[midpoint..]].into_iter().enumerate() {
        if index == 1 {
            whole.resize(new_cols, new_rows);
            split.resize(new_cols, new_rows);
        }
        whole.feed(part);
        for fragment in part.chunks(chunk) {
            split.feed(fragment);
        }
        assert_eq!(whole.alternate(), split.alternate());
        assert_eq!(whole.application_cursor(), split.application_cursor());
        assert_eq!(render(&whole), render(&split));
    }
});
