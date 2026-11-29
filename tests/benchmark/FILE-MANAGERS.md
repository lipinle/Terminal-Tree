# Nemo / Yazi comparison

Run on Linux Mint with actual installed Nemo and Yazi. Install benchmark-only dependencies if missing:

```bash
sudo apt install nemo xvfb xauth dbus-x11 python3-pyatspi util-linux
cargo build --locked --release --manifest-path rust/Cargo.toml --features native-ops --bin terminal-tree
/usr/bin/python3 tests/benchmark/compare_file_managers.py --binary rust/target/release/terminal-tree --entries 1000 --rounds 6
```

Install Yazi from its official package or release first. For a larger fixture use `--entries 10000`. The script creates an isolated Xvfb and D-Bus session, temporary profiles, a shared synthetic fixture and rotated launch order. It records installed versions, first observed fixture entry latency (AT-SPI for Nemo in a private list-view profile, PTY output for the terminal applications), main-process RSS 250 ms later, individual samples and medians. The two readiness probes differ in overhead; this is an indicative startup comparison, not identical rendering throughput. RSS excludes subprocesses and desktop infrastructure. No cold-cache claim or performance threshold. Missing tools and readiness failures are errors, not estimated scores.

Native scan and correctness tests remain separate; external applications are not an oracle for safety or ordering semantics. The crash verification harness now uses independent content, metadata, hard-link and journal assertions; no historical runtime is fetched. The full VM matrix must pass before this migration is considered validated. No new runtime dependency for Terminal Tree.

The native resource benchmark also measures Dashboard filter and clear latency on 10,000 entries (five samples each), startup to the first Tree View status, and idle/peak RSS. It checks result counts, terminal restoration and fixture integrity. These measurements run within the existing native job; they complement the scan CLI and pane navigation results without adding a workflow or changing filesystem safety checks.
