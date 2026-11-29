#!/usr/bin/env python3
"""Boot a fresh ext4 disk for each case, kill QEMU, then replay and verify."""
import argparse
import os
from pathlib import Path
import selectors
import subprocess
import tempfile
import time

CASES = (
    "copy-partial", "copy-before-publish", "copy-before-sync",
    "copy-after-sync", "copy-done",
    "move-before-sync", "move-after-sync", "move-done",
)
ARCHIVE_CASES = (
    "extract-journal",
    "extract-directory",
    "extract-data",
    "extract-before-verify",
    "extract-before-publish",
    "extract-commit",
    "extract-before-sync",
    "extract-after-sync",
    "extract-done",
)
RETAINED_CASES = (
    "retained-prepare",
    "retained-verify",
    "retained-before-publish",
    "retained-commit",
    "retained-before-sync",
    "retained-after-sync",
    "retained-done",
)
SCOPED_CASES = (
    "scoped-trash-journal",
    "scoped-trash-info-synced",
    "scoped-trash-commit",
    "scoped-trash-before-sync",
    "scoped-trash-after-sync",
    "scoped-trash-done",
    "scoped-first-trash-journal",
    "scoped-first-trash-done",
    "scoped-restore-journal",
    "scoped-restore-transfer-prepare",
    "scoped-restore-transfer-commit",
    "scoped-restore-move-before-sync",
    "scoped-restore-move-after-sync",
    "scoped-restore-move-done",
    "scoped-restore-info-before-sync",
    "scoped-restore-info-after-sync",
    "scoped-restore-done",
    "scoped-purge-journal",
    "scoped-purge-commit",
    "scoped-purge-entry-before-sync",
    "scoped-purge-entry-after-sync",
    "scoped-purge-data-synced",
    "scoped-purge-info-before-sync",
    "scoped-purge-info-after-sync",
    "scoped-purge-done",
)
PERSONAL_CASES = (
    "trash-journal",
    "trash-info-synced",
    "trash-before-sync",
    "trash-after-sync",
    "trash-done",
    "restore-journal",
    "restore-before-sync",
    "restore-after-sync",
    "restore-info-before-sync",
    "restore-info-after-sync",
    "restore-done",
    "purge-journal",
    "purge-entry-before-sync",
    "purge-entry-after-sync",
    "purge-data-synced",
    "purge-info-before-sync",
    "purge-info-after-sync",
    "purge-done",
)


def boot(kernel, initrd, disk, case, phase, log, timeout, engine="rust", fixture="file", second=None):
    expected = ("TT_CUT_READY " if phase == "execute" else "TT_PASS ") + case
    args = [
        "qemu-system-x86_64", "-machine", "q35", "-accel", "tcg",
        "-cpu", "max", "-m", "768", "-smp", "2",
        "-nodefaults", "-no-reboot", "-display", "none",
        "-serial", "stdio", "-monitor", "none", "-net", "none",
        "-kernel", str(kernel), "-initrd", str(initrd),
        "-append", f"console=ttyS0 quiet rdinit=/tt/init panic=1 tt_case={case} tt_phase={phase} tt_engine={engine} tt_fixture={fixture}",
        "-drive", f"file={disk},format=raw,if=none,id=data,cache=none,aio=threads",
        "-device", "virtio-blk-pci,drive=data",
    ]
    if second is not None:
        args.extend(["-drive", f"file={second},format=raw,if=none,id=target,cache=none,aio=threads",
                     "-device", "virtio-blk-pci,drive=target"])
    with log.open("wb") as transcript, subprocess.Popen(
            args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT) as vm, selectors.DefaultSelector() as selector:
        selector.register(vm.stdout, selectors.EVENT_READ)
        deadline = time.monotonic() + timeout
        pending = b""
        try:
            while time.monotonic() < deadline:
                for key, _ in selector.select(max(0, deadline-time.monotonic())):
                    chunk = os.read(key.fileobj.fileno(), 65536)
                    if not chunk:
                        raise RuntimeError(f"VM exited before {expected}")
                    transcript.write(chunk)
                    transcript.flush()
                    pending += chunk
                    while b"\n" in pending:
                        line, pending = pending.split(b"\n", 1)
                        line = line.decode("utf-8", errors="replace").strip()
                        if line.startswith("TT_FAIL"):
                            raise RuntimeError(line)
                        if line == expected or line.startswith(expected + " "):
                            # SIGKILL is directed only at the QEMU child process.
                            vm.kill()
                            vm.wait(timeout=15)
                            print(line, flush=True)
                            return
            raise TimeoutError(f"VM did not reach {expected}")
        finally:
            if vm.poll() is None:
                vm.kill()
                vm.wait(timeout=15)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--kernel", required=True, type=Path)
    parser.add_argument("--initrd", required=True, type=Path)
    parser.add_argument("--logs", required=True, type=Path)
    parser.add_argument("--timeout", type=int, default=120)
    parser.add_argument("--engine", choices=("rust",), default="rust")
    parser.add_argument("--fixture", choices=("file", "tree"), action="append")
    parser.add_argument("--case", choices=CASES + PERSONAL_CASES + ARCHIVE_CASES + RETAINED_CASES + SCOPED_CASES, action="append")
    args = parser.parse_args()
    args.logs.mkdir(parents=True, exist_ok=True)
    cases = args.case or (CASES + PERSONAL_CASES + ARCHIVE_CASES + RETAINED_CASES + SCOPED_CASES)
    fixtures = args.fixture or ("file", "tree")
    total = 0
    for fixture in fixtures:
      for case in cases:
        if case in RETAINED_CASES and fixture != "file":
            if args.case:
                parser.error("retained cases require file fixture")
            continue
        with tempfile.TemporaryDirectory(prefix="tt-crash-") as temp:
            disk = Path(temp) / "disposable.raw"
            with disk.open("xb") as f:
                f.truncate(256 * 1024 * 1024)
            subprocess.run(["mkfs.ext4", "-F", "-q", "-E",
                            "lazy_itable_init=0,lazy_journal_init=0", str(disk)], check=True)
            second = None
            if case in RETAINED_CASES:
                second = Path(temp) / "second.raw"
                with second.open("xb") as f:
                    f.truncate(256 * 1024 * 1024)
                subprocess.run(["mkfs.ext4", "-F", "-q", "-E",
                                "lazy_itable_init=0,lazy_journal_init=0", str(second)], check=True)
            for phase in ("execute", "verify"):
                log = args.logs / f"{fixture}-{case}-{phase}.log"
                try:
                    boot(args.kernel.resolve(), args.initrd.resolve(), disk, case,
                         phase, log, args.timeout, args.engine, fixture, second)
                except BaseException:
                    if log.exists():
                        print(log.read_bytes()[-24000:].decode(errors="replace"), flush=True)
                    raise
            total += 1
    print(f"VM crash/reboot checks passed: {total}/{total} (engine={args.engine})", flush=True)


if __name__ == "__main__":
    main()
