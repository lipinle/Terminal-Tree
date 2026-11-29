#!/usr/bin/env python3
"""Measure native name-sorted directory scans and process startup.
No timing assertion: CI machines and filesystem caches vary.
"""
import argparse
import json
import math
from pathlib import Path
import statistics
import subprocess
import tempfile
import time

def timed(cmd, expected, rounds, timeout=120):
    samples = []
    for _ in range(rounds):
        start = time.perf_counter()
        result = subprocess.run(
            cmd, check=True, capture_output=True, text=True, timeout=timeout,
        )
        samples.append((time.perf_counter() - start) * 1000)
        if result.stdout.strip() != str(expected):
            raise AssertionError(f"count mismatch: {cmd!r}: {result.stdout!r}")
    median = statistics.median(samples)
    if not math.isfinite(median) or median <= 0:
        raise ValueError("invalid elapsed time")
    return median


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, required=True)
    parser.add_argument("--entries", type=int, default=10000)
    parser.add_argument("--rounds", type=int, default=5)
    parser.add_argument("--timeout", type=float, default=120)
    args = parser.parse_args()
    if not 1 <= args.entries <= 100000 or not 1 <= args.rounds <= 100:
        parser.error("entries must be 1..100000 and rounds 1..100")
    if not 0 < args.timeout <= 3600:
        parser.error("timeout must be greater than 0 and at most 3600 seconds")
    binary = str(args.binary.resolve())
    result = {}
    with tempfile.TemporaryDirectory(prefix="tt-native-benchmark-") as tmp:
        p = Path(tmp)
        empty = p / "empty"
        empty.mkdir()
        fixture = p / "fixture"
        fixture.mkdir()
        for i in range(args.entries):
            name = fixture / f"entry-{i:06}.txt"
            if i % 20 == 0:
                name.mkdir()
            else:
                name.touch()
        for label, directory, entries, repeats in [
            ("empty_scan_startup", empty, 0, 1),
            ("large_scan_startup", fixture, args.entries, 1),
            ("large_scan_10_repeats", fixture, args.entries, 10),
        ]:
            rust = [binary, "--scan-count", str(directory), str(repeats)]
            timed(rust, entries * repeats, 1, args.timeout)
            samples = [timed(rust, entries * repeats, 1, args.timeout)
                       for _ in range(args.rounds)]
            result[label] = {"rust_ms": statistics.median(samples),
                             "rust_samples_ms": samples}
    print("TT_NATIVE_BENCHMARK " + json.dumps(result, sort_keys=True))


if __name__ == "__main__":
    main()
