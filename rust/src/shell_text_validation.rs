//! Reproducible parser stress tests and an opt-in scroll timing harness.
use super::*;
use std::hint::black_box;
use std::time::Instant;

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn assert_bounds(screen: &Screen) {
    assert_eq!(screen.grid.len(), screen.rows);
    assert!(screen.grid.iter().all(|row| row.len() == screen.cols));
    assert!(screen.x <= screen.cols && screen.y < screen.rows);
    assert!(screen.region.0 <= screen.region.1 && screen.region.1 < screen.rows);
    assert!(screen.history.len() <= HISTORY_ROWS);
    assert!(screen.history_bytes <= HISTORY_BYTES);
    assert_eq!(
        screen.history_bytes,
        screen.history.iter().map(Line::len).sum::<usize>()
    );
    if let Some(primary) = &screen.primary {
        assert_eq!(primary.grid.len(), screen.rows);
        assert!(primary.grid.iter().all(|row| row.len() == screen.cols));
    }
}

#[test]
fn seeded_parser_chunk_and_resize_stress() {
    let tokens: &[&[u8]] = &[
        b"\x1b[65535S\x1b[65535T",
        b"\x1b[2;4r\x1b[?6h",
        b"\x1b[?1049h",
        b"\x1b[?1049l",
        b"\x1b[4h\x1b[65535P\x1b[2@",
        b"\x1b[38;2;1;2;3m\x1b[44m",
        b"\x1b]52;c;blocked\x07",
        b"\x1bPignored\x1b\\",
        b"\x1b[999999999999H",
        b"\xff\xf0\x80\x1b[2J",
        "ไทย界🙂".as_bytes(),
        b"\r\nabc\x08\t",
        b"\x1b[1;1H\x1b[2K",
    ];
    let sizes = [(1, 1), (2, 2), (8, 4), (80, 24), (512, 128)];
    for seed in 1..=24 {
        let mut state = seed;
        let mut whole = Screen::new(8, 4);
        let mut split = Screen::new(8, 4);
        for round in 0..96 {
            if round % 12 == 0 {
                let (cols, rows) = sizes[(next(&mut state) % 5) as usize];
                whole.resize(cols, rows);
                split.resize(cols, rows);
            }
            let mut bytes = Vec::new();
            for _ in 0..8 {
                let choice = next(&mut state);
                if choice % 3 == 0 {
                    bytes.push((choice >> 8) as u8);
                } else {
                    bytes.extend_from_slice(tokens[(choice % tokens.len() as u64) as usize]);
                }
            }
            whole.feed(&bytes);
            let chunk = (next(&mut state) % 13 + 1) as usize;
            for part in bytes.chunks(chunk) {
                split.feed(part);
            }
            assert_bounds(&whole);
            assert_bounds(&split);
            assert_eq!(
                (whole.x, whole.y),
                (split.x, split.y),
                "seed {seed}, round {round}"
            );
            assert_eq!(whole.alternate(), split.alternate());
            assert_eq!(whole.application_cursor(), split.application_cursor());
            let a = whole.lines();
            let b = split.lines();
            assert_eq!(a.len(), b.len(), "seed {seed}, round {round}");
            for (left, right) in a.iter().zip(&b) {
                assert_eq!(left.spans, right.spans, "seed {seed}, round {round}");
                assert!(left
                    .spans
                    .iter()
                    .all(|(_, text)| !text.chars().any(char::is_control)));
            }
        }
    }
}

#[test]
#[ignore = "opt-in release-mode timing; no runner-dependent pass threshold"]
fn scroll_flood_benchmark() {
    let workloads: &[(&str, &[u8])] = &[
        ("single", b"\x1b[S\x1b[T"),
        ("burst", b"\x1b[65535S\x1b[65535T"),
        ("history", b"line\n"),
    ];
    for (cols, rows) in [(80, 24), (512, 128)] {
        for &(name, payload) in workloads {
            let iterations = if name == "burst" { 256 } else { 4096 };
            let mut samples = Vec::new();
            for _ in 0..5 {
                let mut screen = Screen::new(cols, rows);
                screen.feed(b"\x1b[44m");
                for _ in 0..32 {
                    screen.feed(payload);
                }
                let start = Instant::now();
                for _ in 0..iterations {
                    screen.feed(black_box(payload));
                }
                samples.push(start.elapsed().as_nanos());
                assert_bounds(&screen);
                black_box(screen.lines());
            }
            samples.sort_unstable();
            println!(
                "TT_SCROLL_BENCH {cols}x{rows} {name} iterations={iterations} median_ns={}",
                samples[2]
            );
        }
    }
}
