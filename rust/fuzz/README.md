# Shell parser fuzzing

This test-only workspace compiles the production virtual screen parser from
`rust/src/shell_text.rs`. The input header selects initial dimensions, resize
dimensions and chunk size. The remaining bytes are fed before and after a
resize, in whole and fragmented forms. It checks display bounds, modes and
rendered equivalence, and uses libFuzzer coverage instrumentation with ASan.

From `rust/` on Linux x86-64:

```sh
rustup toolchain install nightly-2026-06-09 --profile minimal
cargo +stable install cargo-fuzz --version 0.13.2 --locked
cargo +nightly-2026-06-09 fuzz run shell_screen -- -max_total_time=120 -max_len=4096 -timeout=10 -rss_limit_mb=2048 -dict=fuzz/shell_screen.dict
```

The Parser fuzz validation workflow runs the same command on candidate pushes changing fuzz or parser files, and supports manual dispatch when registered on the default branch. Inspect
its logs for executed inputs and coverage, and retain minimized failures as
ordinary regression tests. The application lock and shipped binary are not
changed; the separate fuzz dependency lock still needs to be generated and
reviewed. This does not prove security or replace filesystem crash testing.
