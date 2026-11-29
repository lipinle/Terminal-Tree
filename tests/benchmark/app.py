#!/usr/bin/env python3
"""PTY acceptance for the application shell and its shared scoped engine."""
import fcntl
import json
import io
import tarfile
import os
from pathlib import Path
import pty
import select
import struct
import shutil
import subprocess
import sys
import tempfile
import termios
import time

from parity import wait_output
from visual_preview import pdf, png


def session(binary, args, root, marker, steps, width=120, complete_frame=False):
    master, slave = pty.openpty()
    process = None
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 26, width, 0, 0))
        before = termios.tcgetattr(slave)
        env = dict(os.environ, TERM="xterm-256color", HOME=str(root),
                   XDG_CONFIG_HOME=str(root / ".config"),
                   TT_APP_CONFIG_DIR=str(root / ".config" / "terminal-tree"))
        env.pop("TT_ICON_STYLE", None)
        process = subprocess.Popen([binary, *args], cwd=root, stdin=slave,
                                   stdout=slave, stderr=slave, env=env)
        def await_marker(expected):
            if not complete_frame:
                return wait_output(master, process, expected)
            data = b""
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                if process.poll() is not None:
                    raise AssertionError(f"navigator exited: {process.returncode}")
                if select.select([master], [], [], 0.1)[0]:
                    data += os.read(master, 65536)
                    index = data.find(expected)
                    if index >= 0 and b"\x1b[?2026l" in data[index:]:
                        return
            raise AssertionError(f"completed frame missing {expected!r}: {data[-4096:]!r}")

        await_marker(marker)
        for keys, expected in steps:
            if isinstance(keys, tuple):
                import signal

                height, width = keys
                fcntl.ioctl(slave, termios.TIOCSWINSZ,
                            struct.pack("HHHH", height, width, 0, 0))
                os.kill(process.pid, signal.SIGWINCH)
            else:
                os.write(master, keys)
            await_marker(expected)
        os.write(master, b"q")
        # Keep draining the PTY: a fast render can fill its output buffer
        # after wait_output has already found the expected marker.
        deadline = time.monotonic() + 8
        tail = b""
        while process.poll() is None and time.monotonic() < deadline:
            if select.select([master], [], [], 0.1)[0]:
                tail = (tail + os.read(master, 65536))[-4096:]
        assert process.poll() == 0, f"navigator did not exit cleanly: {tail!r}"
        assert termios.tcgetattr(slave) == before
    finally:
        if process is not None and process.poll() is None:
            process.kill()
            process.wait()
        os.close(master)
        os.close(slave)


def advanced_command_entry(binary):
    """Independent entry paths; refusal/cancel tests, not commit equivalence."""
    for route in ("shortcut", "mouse", "arrow"):
        for key, index, marker in (
            (b"N", 17, b"mark files before bulk rename"),
            (b"M", 16, b"cut one regular file first"),
            (b"V", 18, b"clipboard empty"),
        ):
            with tempfile.TemporaryDirectory(prefix="tt-command-entry-") as tmp:
                root = Path(tmp)
                work, journal = root / "work", root / "journal"
                work.mkdir(mode=0o700)
                journal.mkdir(mode=0o700)
                data = work / ".data"
                data.mkdir(mode=0o700)
                source = work / "source"
                source.write_bytes(b"untouched")
                if route == "shortcut":
                    steps = [(key, marker)]
                elif route == "mouse":
                    steps = [
                        (b"\x1b[<0;2;1M", b"Menu"),
                        (b"\x1b[<0;2;3M", b"Bulk rename (N)"),
                        (f"\x1b[<0;2;{index + 2}M".encode(), marker),
                    ]
                else:
                    steps = [
                        (b"\x1b[A", b"MENU ACTIVE"),
                        (b"\x1b[C", b"Enter/Right select"),
                        (b"\x1b[B\x1b[C", b"Bulk rename (N)"),
                        (b"\x1b[B" * index + b"\x1b[C", marker),
                    ]
                session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                        root, b"Clipboard: 0 files", steps)
                assert source.read_bytes() == b"untouched"
                assert set(work.iterdir()) == {source, data}
                assert not list(journal.glob("*.pending.json"))
    print("TT_ADVANCED_ENTRY 9 independent shortcut/mouse/arrow refusal checks passed")


def edit_entry(route, key, index, marker):
    """Select an existing Edit action with only the requested input type."""
    if route == "shortcut":
        return [(key, marker)]
    if route == "mouse":
        return [
            (b"\x1b[<0;2;1M", b"Menu"),
            (b"\x1b[<0;2;3M", b"New folder"),
            (f"\x1b[<0;2;{index + 2}M".encode(), marker),
        ]
    assert route == "arrow"
    return [
        (b"\x1b[A", b"MENU ACTIVE"),
        (b"\x1b[C", b"Enter/Right select"),
        (b"\x1b[B\x1b[C", b"New folder"),
        (b"\x1b[B" * index + b"\x1b[C", marker),
    ]


def create_and_settings_parity(binary):
    """Verify successful creation, review cancellation and settings writes."""
    for route in ("shortcut", "mouse", "arrow"):
        for key, index, directory in ((b"n", 5, True), (b"t", 6, False)):
            for cancel in (False, True):
                with tempfile.TemporaryDirectory(prefix="tt-create-parity-") as tmp:
                    root = Path(tmp)
                    work, journal = root / "work", root / "journal"
                    work.mkdir(mode=0o700)
                    journal.mkdir(mode=0o700)
                    data = work / ".data"
                    data.mkdir(mode=0o700)
                    source = work / "source"
                    source.write_bytes(b"untouched")
                    steps = edit_entry(route, key, index, b"Name:")
                    if route == "shortcut":
                        steps += [(b"a\r", b"Create item")]
                    elif route == "mouse":
                        steps += [
                            (b"\x1b[<0;109;26M", b"Mouse keyboard"),
                            (b"\x1b[<0;2;5M", b"a_"),
                            (b"\x1b[<0;2;3M", b"Name: a_"),
                            (b"\x1b[<0;116;26M", b"Create item"),
                        ]
                    else:
                        steps += [
                            (b"\x1b[A", b"Mouse keyboard"),
                            (b"\x1b[B\x1b[B\r", b"a_"),
                            (b"\x1b[A\x1b[A\r", b"Name: a_"),
                            (b"\r", b"Create item"),
                        ]
                    if route == "mouse":
                        # Review footer: [Confirm] [Cancel] [Up].
                        finish = b"\x1b[<0;13;26M" if cancel else b"\x1b[<0;2;26M"
                    else:
                        finish = b"\x1b" if cancel else b"\r"
                    steps.append((finish, b"Cancelled" if cancel else b"Created"))
                    session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                            root, b"Clipboard: 0 files", steps)
                    target = work / "a"
                    if cancel:
                        assert not target.exists()
                        assert not list(journal.glob("*.done.json"))
                    elif directory:
                        assert target.is_dir() and not list(target.iterdir())
                    else:
                        assert target.is_file() and target.read_bytes() == b""
                    assert source.read_bytes() == b"untouched"
                    assert set(work.iterdir()) == ({source, data} if cancel else {source, data, target})
                    assert not list(journal.glob("*.pending.json"))

        with tempfile.TemporaryDirectory(prefix="tt-save-parity-") as tmp:
            root = Path(tmp)
            work, journal = root / "work", root / "journal"
            work.mkdir(mode=0o700)
            journal.mkdir(mode=0o700)
            data = work / ".data"
            data.mkdir(mode=0o700)
            source = work / "source"
            source.write_bytes(b"untouched")
            steps = edit_entry(route, b"S", 14, b"Rust view settings saved")
            session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                    root, b"Clipboard: 0 files", steps)
            settings = journal / "rust-view-settings.json"
            saved = json.loads(settings.read_text())
            assert saved["version"] == 1 and isinstance(saved["hidden"], bool)
            assert saved["order"] in ("Name", "Size", "Date", "Type")
            assert saved["kind"] in ("All", "Directories", "Files", "Links")
            assert settings.stat().st_mode & 0o077 == 0
            assert source.read_bytes() == b"untouched"
            assert set(work.iterdir()) == {source, data}
            assert not list(journal.glob("*.pending.json"))
    print("TT_CREATE_PARITY 12 create/cancel and 3 settings action checks passed")


def rename_and_keep_both_parity(binary):
    """Exercise real rename and collision-safe copy independently by input route."""
    for route in ("shortcut", "mouse", "arrow"):
        for operation in ("rename", "keep-both"):
            for cancel in (False, True):
                with tempfile.TemporaryDirectory(prefix="tt-transfer-parity-") as tmp:
                    root = Path(tmp)
                    work, journal = root / "work", root / "journal"
                    work.mkdir(mode=0o700)
                    journal.mkdir(mode=0o700)
                    data = work / ".data"
                    data.mkdir(mode=0o700)
                    source = work / "source"
                    source.write_bytes(b"original payload")
                    sentinel = root / "untouched"
                    sentinel.write_bytes(b"outside workspace")
                    if operation == "rename":
                        steps = edit_entry(route, b"\x1bOQ", 4, b"Name:")
                        if route == "shortcut":
                            steps += [(b"a\r", b"Rename item")]
                        elif route == "mouse":
                            steps += [
                                (b"\x1b[<0;109;26M", b"Mouse keyboard"),
                                (b"\x1b[<0;2;5M", b"a_"),
                                (b"\x1b[<0;2;3M", b"Name: a_"),
                                (b"\x1b[<0;116;26M", b"Rename item"),
                            ]
                        else:
                            steps += [
                                (b"\x1b[A", b"Mouse keyboard"),
                                (b"\x1b[B\x1b[B\r", b"a_"),
                                (b"\x1b[A\x1b[A\r", b"Name: a_"),
                                (b"\r", b"Rename item"),
                            ]
                        target = work / "a"
                        final = b"Renamed"
                    else:
                        steps = edit_entry(route, b"\x03", 0, b"Clipboard: 1 files")
                        steps += edit_entry(route, b"V", 18, b"Copy item")
                        target = work / "source (1)"
                        final = b"Transfer completed"
                    if route == "mouse":
                        finish = b"\x1b[<0;13;26M" if cancel else b"\x1b[<0;2;26M"
                    else:
                        finish = b"\x1b" if cancel else b"\r"
                    steps.append((finish, b"Cancelled" if cancel else final))
                    session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                            root, b"Clipboard: 0 files", steps)
                    expected = {data}
                    if cancel or operation == "keep-both":
                        expected.add(source)
                        assert source.read_bytes() == b"original payload"
                    else:
                        assert not source.exists()
                    if not cancel:
                        expected.add(target)
                        assert target.read_bytes() == b"original payload"
                        records = [json.loads(p.read_text()) for p in journal.glob("*.done.json")]
                        assert len(records) == 1
                        assert records[0]["operation"] == ("move" if operation == "rename" else "copy")
                        assert records[0]["source"] == str(source)
                        assert records[0]["destination"] == str(target)
                    else:
                        assert not target.exists()
                        assert not list(journal.glob("*.done.json"))
                    assert set(work.iterdir()) == expected
                    assert sentinel.read_bytes() == b"outside workspace"
                    assert not list(journal.glob("*.pending.json"))
    print("TT_RENAME_KEEP_BOTH_PARITY 12 successful/cancel checks across three input routes passed")


def prompt_text(route, label, entered, final):
    """Submit text through the requested input route."""
    assert entered and entered.isascii() and entered.isalpha()
    assert entered.islower() or entered.isupper()
    if route == "shortcut":
        return [(entered.encode() + b"\r", final)]
    steps = [(b"\x1b[<0;109;26M" if route == "mouse" else b"\x1b[A",
              b"Mouse keyboard")]
    focus = 0

    def activate(index, marker):
        nonlocal focus
        if route == "mouse":
            col, row = 2 + (index % 13) * 9, 4 + index // 13
            steps.append((f"\x1b[<0;{col};{row}M".encode(), marker))
        else:
            target = index + 4
            delta = target - focus
            direction = b"\x1b[C" if delta >= 0 else b"\x1b[D"
            steps.append((direction * abs(delta) + b"\r", marker))
            focus = target

    if entered.isupper():
        activate(1, b"[A]")
    prefix = ""
    for char in entered:
        prefix += char
        activate(13 + ord(char.lower()) - ord("a"), (prefix + "_").encode())
    apply = b"\x1b[<0;2;3M" if route == "mouse" else b"\x1b[D" * focus + b"\r"
    steps.append((apply, f"{label} {entered}_".encode()))
    steps.append((b"\x1b[<0;116;26M" if route == "mouse" else b"\r", final))
    return steps


def confirmation_text(route, word, entered, final):
    return prompt_text(route, f"Type {word}:", entered, final)


def trash_restore_purge_parity(binary):
    """Exercise destructive review and exact confirmation through each input route."""
    actions = (
        ("trash", b"\x1b[3~", 7, b"Move to Trash", "yes", b"Trashed"),
        ("restore", b"R", 9, b"Restore item", "yes", b"Restored"),
        ("purge", b"D", 13, b"PERMANENT DELETE", "DELETE", b"Deleted"),
    )
    for route in ("shortcut", "mouse", "arrow"):
        for operation, key, index, title, word, success in actions:
            for outcome in ("approve", "cancel", "wrong-word"):
                with tempfile.TemporaryDirectory(prefix="tt-trash-parity-") as tmp:
                    root = Path(tmp)
                    work, journal = root / "work", root / "journal"
                    work.mkdir(mode=0o700)
                    journal.mkdir(mode=0o700)
                    data = work / ".data"
                    data.mkdir(mode=0o700)
                    trash = data / "Trash"
                    files, info = trash / "files", trash / "info"
                    for directory in (trash, files, info):
                        directory.mkdir(mode=0o700)
                    source = work / "source"
                    item = files / "source"
                    metadata = info / "source.trashinfo"
                    metadata_bytes = f"[Trash Info]\nPath={source}\n".encode()
                    payload = b"reviewed payload"
                    sentinel = root / "untouched"
                    sentinel.write_bytes(b"outside workspace")
                    if operation == "trash":
                        source.write_bytes(payload)
                        steps = []
                    else:
                        item.write_bytes(payload)
                        metadata.write_bytes(metadata_bytes)
                        metadata.chmod(0o600)
                        # Common fixture positioning only; the operation, review
                        # and confirmation below are route-specific.
                        steps = [
                            (b"\x0c", b"Location:"),
                            (b"/.data/Trash/files\r", b" > files"),
                        ]
                    steps += edit_entry(route, key, index, title)
                    if outcome == "cancel":
                        steps.append((b"\x1b[<0;13;26M" if route == "mouse" else b"\x1b",
                                      b"Cancelled"))
                    else:
                        steps.append((b"\x1b[<0;2;26M" if route == "mouse" else b"\r",
                                      f"Type {word}:".encode()))
                        steps += confirmation_text(route, word,
                                                   word if outcome == "approve" else "no",
                                                   success if outcome == "approve" else b"Cancelled")
                    session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                            root, b"Clipboard: 0 files", steps)
                    approved = outcome == "approve"
                    records = [json.loads(p.read_text()) for p in journal.glob("*.done.json")]
                    if not approved:
                        assert not records
                        assert source.exists() == (operation == "trash")
                        assert item.exists() == (operation != "trash")
                        if item.exists():
                            assert item.read_bytes() == payload
                            assert metadata.read_bytes() == metadata_bytes
                        else:
                            assert source.read_bytes() == payload
                            assert not list(info.iterdir())
                    elif operation == "trash":
                        assert not source.exists()
                        assert len(list(files.iterdir())) == len(list(info.iterdir())) == 1
                        published = next(files.iterdir())
                        assert published.read_bytes() == payload
                        assert (info / (published.name + ".trashinfo")).is_file()
                        assert len(records) == 1 and records[0]["operation"] == "native-trash", records
                        assert records[0]["stage"] == str(info / (published.name + ".trashinfo"))
                        assert records[0]["source"] == str(source)
                        assert records[0]["destination"] == str(published)
                    elif operation == "restore":
                        assert source.read_bytes() == payload
                        assert not list(files.iterdir()) and not list(info.iterdir())
                        assert sorted(r["operation"] for r in records) == ["move", "restore"]
                        assert all(r["source"] == str(item) and r["destination"] == str(source)
                                   for r in records)
                        assert next(r for r in records if r["operation"] == "restore")["stage"] == str(metadata)
                    else:
                        assert not source.exists()
                        assert not list(files.iterdir()) and not list(info.iterdir())
                        assert len(records) == 1 and records[0]["operation"] == "permanent-delete", records
                        assert records[0]["destination"] is None
                        assert records[0]["stage"] == str(metadata)
                        assert records[0]["source"] == str(item)
                    assert set(work.iterdir()) == ({data, source} if source.exists() else {data})
                    assert sentinel.read_bytes() == b"outside workspace"
                    assert not list(journal.glob("*.pending.json"))
    print("TT_TRASH_PARITY 27 approval/cancel/wrong-word checks across three input routes passed")


def review_finish(route, cancel, final, word=None):
    if cancel:
        return [(b"\x1b[<0;13;26M" if route == "mouse" else b"\x1b", b"Cancelled")]
    approve = b"\x1b[<0;2;26M" if route == "mouse" else b"\r"
    if word is None:
        return [(approve, final)]
    return [(approve, f"Type {word}:".encode())] + confirmation_text(route, word, word, final)


def transfer_and_undo_parity(binary):
    """Check ordinary cross-directory transfer and undo, not only Keep Both."""
    for route in ("shortcut", "mouse", "arrow"):
        for operation in ("copy", "move", "undo"):
            for cancel in (False, True):
                with tempfile.TemporaryDirectory(prefix="tt-move-parity-") as tmp:
                    root = Path(tmp)
                    work, journal = root / "work", root / "journal"
                    work.mkdir(mode=0o700)
                    journal.mkdir(mode=0o700)
                    data, folder = work / ".data", work / ".target"
                    data.mkdir(mode=0o700)
                    folder.mkdir(mode=0o700)
                    source, target = work / "source", folder / "source"
                    payload = b"original payload"
                    source.write_bytes(payload)
                    sentinel = root / "untouched"
                    sentinel.write_bytes(b"outside workspace")
                    is_copy = operation == "copy"
                    steps = edit_entry(route, b"\x03" if is_copy else b"\x18",
                                       0 if is_copy else 1, b"Clipboard: 1 files")
                    # Shared positioning only: keep the first visible row selected
                    # in both directories so arrow menu entry is deterministic.
                    steps += [(b"\x0c", b"Location:"),
                              (b"/.target\r", b" > .target")]
                    steps += edit_entry(route, b"\x16", 2,
                                        b"Copy item" if is_copy else b"Move item")
                    steps += review_finish(route, cancel and operation != "undo",
                                           b"Transfer completed", None if is_copy else "yes")
                    if operation == "undo":
                        steps += edit_entry(route, b"u", 8, b"Undo move")
                        steps += review_finish(route, cancel, b"Undone", "yes")
                    session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                            root, b"Clipboard: 0 files", steps)
                    expect_source = is_copy or (operation == "move" and cancel) or (
                        operation == "undo" and not cancel)
                    expect_target = (operation != "undo" and not cancel) or (
                        operation == "undo" and cancel)
                    assert source.exists() == expect_source
                    assert target.exists() == expect_target
                    if expect_source:
                        assert source.read_bytes() == payload
                    if expect_target:
                        assert target.read_bytes() == payload
                    assert set(work.iterdir()) == ({data, folder, source} if expect_source
                                                   else {data, folder})
                    assert set(folder.iterdir()) == ({target} if expect_target else set())
                    records = [json.loads(p.read_text()) for p in journal.glob("*.done.json")]
                    observed = {(r["operation"], r["source"], r["destination"]) for r in records}
                    expected = set()
                    if not cancel or operation == "undo":
                        expected.add(("copy" if is_copy else "move", str(source), str(target)))
                    if operation == "undo" and not cancel:
                        expected.add(("move", str(target), str(source)))
                    assert observed == expected and len(records) == len(expected)
                    assert sentinel.read_bytes() == b"outside workspace"
                    assert not list(journal.glob("*.pending.json"))
    print("TT_TRANSFER_UNDO_PARITY 18 approval/cancel checks across three input routes passed")


def advanced_write_parity(binary):
    """Exercise archive extraction and bulk rename, including cancel at review."""
    for route in ("shortcut", "mouse", "arrow"):
        for operation in ("archive", "bulk"):
            for cancel in (False, True):
                with tempfile.TemporaryDirectory(prefix="tt-advanced-write-") as tmp:
                    root = Path(tmp)
                    work, journal = root / "work", root / "journal"
                    work.mkdir(mode=0o700)
                    journal.mkdir(mode=0o700)
                    data = work / ".data"
                    data.mkdir(mode=0o700)
                    sentinel = root / "untouched"
                    sentinel.write_bytes(b"outside workspace")
                    if operation == "archive":
                        archive = work / "source.tar"
                        payload = b"archive payload"
                        with tarfile.open(archive, "w", format=tarfile.USTAR_FORMAT) as tar:
                            member = tarfile.TarInfo("sample.txt")
                            member.size = len(payload)
                            member.mode = 0o600
                            tar.addfile(member, io.BytesIO(payload))
                        original = archive.read_bytes()
                        target = work / "a"
                        steps = edit_entry(route, b"E", 15, b"Archive layout (review)")
                        close = b"\x1b[<0;2;26M" if route == "mouse" else b"\r"
                        steps.append((close, b"Name:"))
                        steps += prompt_text(route, "Name:", "a", b"Extract to new directory")
                        final = b"Archive extracted"
                    else:
                        originals = {"old-a": b"first payload", "old-b": b"second payload"}
                        for name, payload in originals.items():
                            (work / name).write_bytes(payload)
                        steps = edit_entry(route, b"a", 11, b"Marked: 2")
                        steps += edit_entry(route, b"N", 17, b"Replace text:")
                        steps += prompt_text(route, "Replace text:", "old", b"With text (empty removes):")
                        steps += prompt_text(route, "With text (empty removes):", "new",
                                             b"Rename 2 items")
                        final = b"Rename: 2/2 complete"
                    steps += review_finish(route, cancel, final, "yes")
                    session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                            root, b"Clipboard: 0 files", steps)
                    records = [json.loads(p.read_text()) for p in journal.glob("*.done.json")]
                    if operation == "archive":
                        assert archive.read_bytes() == original
                        assert set(work.iterdir()) == ({data, archive} if cancel else {data, archive, target})
                        if cancel:
                            assert not target.exists() and not records
                        else:
                            assert set(target.iterdir()) == {target / "sample.txt"}
                            assert (target / "sample.txt").read_bytes() == b"archive payload"
                            assert len(records) == 1 and records[0]["operation"] == "archive-extract"
                            assert records[0]["source"] is None and records[0]["destination"] == str(target)
                            assert records[0]["stage"] and not Path(records[0]["stage"]).exists()
                    else:
                        expected = {data}
                        directions = set()
                        for name, payload in originals.items():
                            old, new = work / name, work / name.replace("old", "new")
                            kept, absent = (old, new) if cancel else (new, old)
                            expected.add(kept)
                            assert kept.read_bytes() == payload and not absent.exists()
                            if not cancel:
                                directions.add(("move", str(old), str(new)))
                        assert set(work.iterdir()) == expected
                        assert len(records) == len(directions)
                        assert {(r["operation"], r["source"], r["destination"])
                                for r in records} == directions
                    assert sentinel.read_bytes() == b"outside workspace"
                    assert not list(journal.glob("*.pending.json"))
    print("TT_ADVANCED_WRITE_PARITY 12 archive/bulk-rename approval/cancel checks passed")


def startup_pending_notice(binary):
    """Both editions warn without replaying or modifying pending evidence."""
    with tempfile.TemporaryDirectory(prefix="tt-startup-pending-") as tmp:
        root = Path(tmp)
        work, journal = root / "work", root / "journal"
        work.mkdir(mode=0o700)
        journal.mkdir(mode=0o700)
        data = work / ".data"
        data.mkdir(mode=0o700)
        source = work / "source"
        source.write_bytes(b"preserved")
        record = journal / "fixture.pending.json"
        original = json.dumps({"id": "fixture", "operation": "retained-move",
                               "source": str(source), "destination": str(work / "target"),
                               "stage": str(work / ".terminal-tree-copy-fixture/original")}).encode()
        record.write_bytes(original)
        record.chmod(0o600)
        edition = subprocess.check_output([binary, "--edition"]).strip()
        steps = [(b"\x1b", b"Clipboard: 0 files")]
        if edition == b"standard":
            steps.append((b"O", b"Retained recovery copy requires Paranoid Edition"))
        session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                root, b"Recovery - pending journal", steps)
        assert record.read_bytes() == original
        assert source.read_bytes() == b"preserved"
        assert set(work.iterdir()) == {data, source}
        assert set(journal.iterdir()) == {record}
    print("TT_PENDING_STARTUP read-only warning and edition guard passed")


def visual_cases(binary, root, blocked=False):
    if blocked:
        image_dir=root/"visual-blocked"
        image_dir.mkdir()
        (image_dir/"image.png").write_bytes(png)
        session(binary,["--app",str(image_dir)],root,b"Tree View",[
            (b"\x1b[<0;55;1M",b"Add-ons / Integrations"),
            (b"\x1b[<0;2;5M",b"Visual Preview   | Installed     | Enabled"),
            (b"\x1b",b"Visual Preview sandbox"),
        ])
        assert (image_dir/"image.png").read_bytes()==png
        print("TT_VISUAL_UI_FAIL_CLOSED")
        return
    image_dir=root/"visual-ui"
    image_dir.mkdir()
    (image_dir/"document.pdf").write_bytes(pdf)
    (image_dir/"image.png").write_bytes(png)
    session(binary,["--app",str(image_dir)],root,b"Tree View",[
        (b"\x1b[<0;55;1M",b"Add-ons / Integrations"),
        (b"\x1b[<0;2;5M",b"Visual Preview   | Installed     | Enabled"),
        (b"\x1b",b"Page 1/2"),
        (b"\x1b[B\x1b[A",b"Page 1/2"),
        (b"\x1b[<65;100;8M",b"Page 2/2"),
        (b"\x1b[<64;100;8M",b"Page 1/2"),
        (b"\x1b[B",b"Thumbnail"),
        (b"\x1bv",b"Expanded Preview"),
        (b"\x1b[<0;23;26M",b"Open this file in your configured desktop application?"),
        (b"\x1b",b"Expanded Preview"),
        (b"\r",b"Open this file in your configured desktop application?"),
        (b"\x1b",b"Expanded Preview"),
        (b"\x1b[<0;2;26M",b"Thumbnail"),
    ])
    print("TT_VISUAL_UI_ISOLATED")


def palette_resize_parity(binary):
    """Hidden and clipped actions must not execute; restore geometry to run."""
    import signal

    routes = (b"\r", b"\x1b[C", b"\x1b[<0;2;3M")
    for height, width in ((3, 120), (26, 18)):
        for action in routes:
            with tempfile.TemporaryDirectory(prefix="tt-palette-resize-") as tmp:
                root = Path(tmp)
                sentinel = root / "file"
                sentinel.write_bytes(b"unchanged")
                master, slave = pty.openpty()
                process = None
                try:
                    def resize(h, w):
                        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                                    struct.pack("HHHH", h, w, 0, 0))
                        if process is not None:
                            os.kill(process.pid, signal.SIGWINCH)

                    def step(keys, marker):
                        os.write(master, keys)
                        wait_output(master, process, marker)

                    def drain():
                        end = time.monotonic() + 0.2
                        while time.monotonic() < end:
                            if select.select([master], [], [], 0.02)[0]:
                                os.read(master, 65536)

                    resize(26, 120)
                    before = termios.tcgetattr(slave)
                    env = dict(os.environ, TERM="xterm-256color", HOME=str(root),
                               XDG_CONFIG_HOME=str(root / ".config"),
                               TT_APP_CONFIG_DIR=str(root / ".config" / "terminal-tree"))
                    process = subprocess.Popen([binary, "--app", str(root)], cwd=root,
                                               stdin=slave, stdout=slave, stderr=slave,
                                               env=env)
                    wait_output(master, process, b"Tree View")
                    step(b"\x0b", b"Command Palette")
                    step(b"grid", b"Search: grid | 1 actions")
                    drain()
                    resize(height, width)
                    wait_output(master, process, b"Command Palette")
                    drain()
                    step(action, b"Command Palette")
                    drain()
                    # Escape/cancel was not necessary: the same filtered
                    # palette is still active after the terminal grows.
                    resize(26, 120)
                    wait_output(master, process, b"Search: grid | 1 actions")
                    drain()
                    step(action, b"Grid View")
                    os.write(master, b"q")
                    deadline = time.monotonic() + 8
                    while process.poll() is None and time.monotonic() < deadline:
                        if select.select([master], [], [], 0.1)[0]:
                            os.read(master, 65536)
                    assert process.poll() == 0
                    assert termios.tcgetattr(slave) == before
                    assert sentinel.read_bytes() == b"unchanged"
                finally:
                    if process is not None and process.poll() is None:
                        process.kill()
                        process.wait()
                    os.close(master)
                    os.close(slave)
    print("TT_PALETTE_RESIZE six hidden/clipped refusal and restored activation cases passed")


def menu_resize_parity(binary):
    """Shared menu chooser refuses hidden rows and clipped command labels."""
    import signal

    routes = (b"\r", b"\x1b[C", b"\x1b[<0;2;2M")
    for height, width in ((2, 120), (26, 18)):
        for action in routes:
            with tempfile.TemporaryDirectory(prefix="tt-menu-resize-") as tmp:
                root = Path(tmp)
                sentinel = root / "file"
                sentinel.write_bytes(b"unchanged")
                master, slave = pty.openpty()
                process = None
                try:
                    def resize(h, w):
                        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                                    struct.pack("HHHH", h, w, 0, 0))
                        if process is not None:
                            os.kill(process.pid, signal.SIGWINCH)

                    def step(keys, marker):
                        os.write(master, keys)
                        wait_output(master, process, marker)

                    def drain():
                        end = time.monotonic() + 0.2
                        while time.monotonic() < end:
                            if select.select([master], [], [], 0.02)[0]:
                                os.read(master, 65536)

                    resize(26, 120)
                    before = termios.tcgetattr(slave)
                    env = dict(os.environ, TERM="xterm-256color", HOME=str(root),
                               XDG_CONFIG_HOME=str(root / ".config"),
                               TT_APP_CONFIG_DIR=str(root / ".config" / "terminal-tree"))
                    process = subprocess.Popen([binary, "--app", str(root)], cwd=root,
                                               stdin=slave, stdout=slave, stderr=slave,
                                               env=env)
                    wait_output(master, process, b"Tree View")
                    step(b"\x1b[<0;28;1M", b"Cycle preview mode (Alt+P)")
                    drain()
                    resize(height, width)
                    wait_output(master, process, b"View")
                    drain()
                    step(action, b"View")
                    drain()
                    # The same menu remains active after the terminal grows.
                    resize(26, 120)
                    wait_output(master, process, b"Cycle preview mode (Alt+P)")
                    drain()
                    step(action, b"Preview [Info]")
                    os.write(master, b"q")
                    deadline = time.monotonic() + 8
                    while process.poll() is None and time.monotonic() < deadline:
                        if select.select([master], [], [], 0.1)[0]:
                            os.read(master, 65536)
                    assert process.poll() == 0
                    assert termios.tcgetattr(slave) == before
                    assert sentinel.read_bytes() == b"unchanged"
                finally:
                    if process is not None and process.poll() is None:
                        process.kill()
                        process.wait()
                    os.close(master)
                    os.close(slave)
    print("TT_MENU_RESIZE six hidden/clipped refusal and restored activation cases passed")


def f6_resize_parity(binary):
    """F6 refuses hidden/clipped write actions and keeps Right non-activating."""
    import signal

    routes = (b"\r", b"\x1b[<0;2;17M")
    for height, width in ((2, 120), (26, 18)):
        for action in routes:
            with tempfile.TemporaryDirectory(prefix="tt-f6-resize-") as tmp:
                root = Path(tmp)
                work, journal = root / "work", root / "journal"
                work.mkdir(mode=0o700)
                journal.mkdir(mode=0o700)
                data = work / ".data"
                data.mkdir(mode=0o700)
                sentinel = work / "file"
                sentinel.write_bytes(b"unchanged")
                master, slave = pty.openpty()
                process = None
                try:
                    def resize(h, w):
                        fcntl.ioctl(slave, termios.TIOCSWINSZ,
                                    struct.pack("HHHH", h, w, 0, 0))
                        if process is not None:
                            os.kill(process.pid, signal.SIGWINCH)

                    def step(keys, marker):
                        os.write(master, keys)
                        wait_output(master, process, marker)

                    def drain():
                        end = time.monotonic() + 0.2
                        while time.monotonic() < end:
                            if select.select([master], [], [], 0.02)[0]:
                                os.read(master, 65536)

                    resize(26, 120)
                    before = termios.tcgetattr(slave)
                    env = dict(os.environ, TERM="xterm-256color", HOME=str(root),
                               XDG_CONFIG_HOME=str(root / ".config"),
                               TT_APP_CONFIG_DIR=str(root / ".config" / "terminal-tree"))
                    process = subprocess.Popen([binary, "--workspace", str(work), str(journal), str(data)], cwd=root,
                                               stdin=slave, stdout=slave, stderr=slave,
                                               env=env)
                    wait_output(master, process, b"Rust / workspace")
                    step(b"\x1b[17~", b"Actions - writes require review")
                    drain()
                    step(b"\x1b[B" * 15, b"Paste one item (keep both)")
                    drain()
                    resize(height, width)
                    wait_output(master, process, b"Actions - writes")
                    drain()
                    step(action, b"Actions - writes")
                    drain()
                    # The same menu remains active after the terminal grows.
                    resize(26, 120)
                    wait_output(master, process, b"Paste one item (keep both)")
                    drain()
                    step(b"\x1b[C", b"Actions - writes require review")
                    drain()
                    step(action, b"clipboard empty")
                    os.write(master, b"q")
                    deadline = time.monotonic() + 8
                    while process.poll() is None and time.monotonic() < deadline:
                        if select.select([master], [], [], 0.1)[0]:
                            os.read(master, 65536)
                    assert process.poll() == 0
                    assert termios.tcgetattr(slave) == before
                    assert sentinel.read_bytes() == b"unchanged"
                    assert set(work.iterdir()) == {data, sentinel}
                    assert not list(journal.glob("*.pending.json"))
                finally:
                    if process is not None and process.poll() is None:
                        process.kill()
                        process.wait()
                    os.close(master)
                    os.close(slave)
    print("TT_F6_RESIZE four hidden/clipped refusal, Right refusal and restored activation cases passed")


def review_warning_resize_parity(binary):
    """The irreversible warning stays complete above long paths; cancel safely."""
    for cancel in (b"\x1b", b"\x1b[<0;13;26M", None):
        with tempfile.TemporaryDirectory(prefix="tt-review-warning-") as tmp:
            root = Path(tmp)
            work, journal = root / "work", root / "journal"
            work.mkdir(mode=0o700)
            journal.mkdir(mode=0o700)
            data = work / ".data"
            data.mkdir(mode=0o700)
            trash = data / "Trash"
            files, info = trash / "files", trash / "info"
            for directory in (trash, files, info):
                directory.mkdir(mode=0o700)
            name = "long-reviewed-" + "x" * 100
            item = files / name
            metadata = info / (name + ".trashinfo")
            payload = b"must remain intact"
            metadata_bytes = f"[Trash Info]\nPath={work / name}\n".encode()
            item.write_bytes(payload)
            metadata.write_bytes(metadata_bytes)
            metadata.chmod(0o600)
            sentinel = root / "untouched"
            sentinel.write_bytes(b"outside workspace")
            steps = [
                (b"\x0c", b"Location:"),
                (b"/.data/Trash/files\r", b" > files"),
                (b"D", b"PERMANENT DELETE - cannot undo"),
            ]
            if cancel is None:
                # The complete warning plus minimum review rows cannot fit.
                # Refuse rather than accept an unseen confirmation.
                steps += [
                    # At six rows the dashboard hides its status line. Wait
                    # for its menu (proof the review exited), then restore
                    # geometry and require the actual refusal message.
                    ((6, 24), b"TT Menu [F10]"),
                    ((26, 120), b"terminal too small for full review warning"),
                ]
            else:
                steps += [
                    ((7, 24), b"PERMANENT DELETE - cann\x1b[2;1Hot undo"),
                    (b"\x1b[6~", b"PERMANENT DELETE - cann\x1b[2;1Hot undo"),
                    ((26, 120), b"PERMANENT DELETE - cannot undo"),
                    (cancel, b"Cancelled"),
                ]
            session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                    root, b"Clipboard: 0 files", steps)
            assert item.read_bytes() == payload
            assert metadata.read_bytes() == metadata_bytes
            assert sentinel.read_bytes() == b"outside workspace"
            assert set(files.iterdir()) == {item}
            assert set(info.iterdir()) == {metadata}
            assert not list(journal.glob("*.pending.json"))
            assert not list(journal.glob("*.done.json"))
    print("TT_REVIEW_WARNING_RESIZE three pinned warning, cancellation and insufficient geometry refusal cases passed")


def resize_suite(binary):
    review_warning_resize_parity(binary)
    palette_resize_parity(binary)
    menu_resize_parity(binary)
    f6_resize_parity(binary)


def companion_actions(binary):
    """Real companion success/refusal routes in an isolated read-only fixture."""
    import zipfile

    if not (Path("/usr/bin/eza").is_file() and
            any(Path(path).is_file() for path in ("/usr/bin/7zz", "/usr/bin/7z"))):
        print("TT_COMPANION_ACTIONS skipped: distribution tools unavailable")
        return
    with tempfile.TemporaryDirectory(prefix="tt-companion-ui-") as tmp:
        root = Path(tmp)
        archive = root / "a.zip"
        with zipfile.ZipFile(archive, "w") as fixture:
            fixture.writestr("member.txt", "preserve me")
        original = archive.read_bytes()
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1be", b"eza directory listing"),
            (b"\x1b", b"Tree View"),
            (b"\x1bz", b"member.txt"),
            (b"\x1b", b"Tree View"),
            (b"\x0b", b"Command Palette"),
            (b"eza", b"eza: detailed listing"),
            (b"\r", b"eza directory listing"),
            (b"\x1b", b"Tree View"),
        ])
        assert archive.read_bytes() == original
        assert not (root / "member.txt").exists()
    print("TT_COMPANION_ACTIONS real eza and ZIP inspection passed")


def settings_layout(binary):
    """Keep the selected setting visible and reject clipped actions after resize."""
    with tempfile.TemporaryDirectory(prefix="tt-settings-layout-") as tmp:
        root = Path(tmp)
        sentinel = root / "sentinel"
        sentinel.write_bytes(b"preserve")
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[<0;45;1M", b"Selected: Appearance / text and colors"),
            ((5, 18), b"[Back] | Enlarge"),
            (b"\r", b"[Back] | Enlarge"),
            ((26, 120), b"Selected: Appearance / text and colors"),
            (b"\r", b"Settings / Appearance"),
            (b"\x1b", b"Selected: Appearance / text and colors"),
            (b"\x1b[B\x1b[B\r", b"Settings / Display"),
            (b"\x1b", b"Selected: Display / panels and view"),
            (b"\x1b[F", b"Selected: Reset application preferences"),
            ((5, 45), b"Reset application preferences (session)"),
            ((26, 120), b"Selected: Reset application preferences"),
            (b"\x1b[<0;2;26M", b"Tree View"),
        ])
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[<0;55;1M", b"Selected: eza"),
            ((5, 18), b"[Back] | Enlarge"),
            (b"\r", b"[Back] | Enlarge"),
            ((26, 120), b"Selected: eza"),
            (b"\x1b[B", b"Selected: 7-Zip"),
            (b"\x1b", b"Tree View"),
        ])
        assert sentinel.read_bytes() == b"preserve"
        assert not (root / ".config").exists()
    print("TT_SETTINGS_LAYOUT resize, visible focus and refusal passed")


def dashboard_search_layout(binary):
    """Search state is in the file header, with a bounded clear button."""
    with tempfile.TemporaryDirectory(prefix="tt-search-layout-") as tmp:
        root = Path(tmp)
        alpha = root / "alpha.txt"
        beta = root / "beta.txt"
        alpha.write_bytes(b"alpha")
        beta.write_bytes(b"beta")
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"/", b"Editing | 2 matches"),
            (b"alpha", b"Search: alpha"),
            (b"\r", b"[Clear]"),
            (b"\x1b[<0;73;4M", b"Files * / Name"),
            (b"/", b"Editing | 2 matches"),
            (b"missing", b"Search: missing"),
            ((12, 26), b"Editing | 0 matches |"),
            ((26, 120), b"Search: missing"),
            (b"\r", b"No matches"),
            (b"\x1b[<0;73;4M", b"Files * / Name"),
            (b"1", b"Grid View"),
            ((10, 40), b"Grid View"),
            ((26, 120), b"Grid View"),
        ], complete_frame=True)
        assert alpha.read_bytes() == b"alpha"
        assert beta.read_bytes() == b"beta"
        assert set(root.iterdir()) == {alpha, beta}
    print("TT_DASHBOARD_SEARCH_LAYOUT result count, clear and resize passed")


def tree_hierarchy_layout(binary):
    """Nested expansion stays in the same dashboard and retains real branches."""
    with tempfile.TemporaryDirectory(prefix="tt-tree-layout-") as tmp:
        root = Path(tmp)
        (root / "a" / "child").mkdir(parents=True)
        (root / "a" / "child" / "leaf.txt").write_bytes(b"preserve")
        (root / "a" / "sibling.txt").write_bytes(b"sibling")
        (root / "z").mkdir()
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[C", "│   ├─▸".encode()),
            (b"\x0b", b"press Esc before opening the command palette"),
            (b"\x1b[<0;27;6M", "│   │   └──".encode()),
            (b"\x1b[C", b"leaf.txt"),
            (b"\x1b[D", b"child"),
            (b"\x1b[D", "│   ├─▸".encode()),
            (b"\x1b[D", b"Expanded tree:"),
            (b"\x1b[D", "├─▸".encode()),
        ])
        assert (root / "a" / "child" / "leaf.txt").read_bytes() == b"preserve"
        assert (root / "a" / "sibling.txt").read_bytes() == b"sibling"
        assert sorted(p.name for p in root.iterdir()) == ["a", "z"]
    print("TT_TREE_HIERARCHY nested branch lines, mouse and keyboard passed")


def desktop_icon_grid(binary):
    with tempfile.TemporaryDirectory(prefix="tt-desktop-grid-") as tmp:
        root = Path(tmp)
        (root / "Downloads").mkdir()
        (root / "Documents").mkdir()
        (root / "sentinel.txt").write_bytes(b"preserve")
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"1", "▆▆▁▁▁▁".encode()),
            (b"\x1b[<0;118;26M", b"Zoom 2"),
            (b"\x1b[<0;110;26M", b"Zoom 1"),
            (b"\x1b[20~", b"Preview [Auto]"),
            (b"3", b"Tree View"),
        ])
        assert (root / "sentinel.txt").read_bytes() == b"preserve"
    print("TT_DESKTOP_ICON_GRID artwork, zoom and preview passed")


def main(binary):
    resize_suite(binary)
    desktop_icon_grid(binary)
    tree_hierarchy_layout(binary)
    settings_layout(binary)
    dashboard_search_layout(binary)
    companion_actions(binary)
    startup_pending_notice(binary)
    advanced_command_entry(binary)
    create_and_settings_parity(binary)
    rename_and_keep_both_parity(binary)
    trash_restore_purge_parity(binary)
    transfer_and_undo_parity(binary)
    advanced_write_parity(binary)
    with tempfile.TemporaryDirectory(prefix="tt-app-") as tmp:
        root = Path(tmp)
        helper = os.environ.get("TT_TEST_VISUAL_HELPER")
        if helper:
            directory = root / ".local" / "bin"
            directory.mkdir(mode=0o700, parents=True)
            directory.parent.chmod(0o700)
            shutil.copyfile(helper, directory / "tt-visual-preview")
            (directory / "tt-visual-preview").chmod(0o700)
        (root / "file.txt").write_text("preview-content-marker\n")
        session(binary, [], root, b"preview-content-marker", [
            (b"\x1b[23~", b"Icon style"),
            (b"\x1b[B", b"Seti"),
            (b"\r", b"Icons: Seti"),
            (b"\x1b[23~", b"Icon style"),
            (b"\x1b[F", b"ASCII"),
            (b"\r", b"Icons: ASCII"),
            (b"\x1b[<0;99;2M", b"Grid View"),
            (b"\x1b[<80;25;5M", b"Zoom 2"),
            (b"\x1b[<81;25;5M", b"Zoom 1"),
            (b"\x1b=", b"Zoom 2"),
            (b"\x1b-", b"Zoom 1"),
            (b"\x1b[<0;106;2M", b"List View"),
            (b"\x1b[<0;63;4M", "Size ↑".encode()),
            (b"\x1bp", b"Preview [Info]"),
            (b"\x1bp", b"Preview [Hex]"),
            (b"\x1bp", b"Preview [Auto]"),
            (b"\x1b[<0;113;2M", b"Tree View"),
            (b"\x1b[<0;83;2M", b"Location:"),
            (b"\x1b", b" > " + root.name.encode()),
            (b"\x1b[<0;90;2M", b"Filter: type text"),
            (b"file", b"Search: file"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x1b[<0;55;1M", b"Add-ons / Integrations"),
            (b"\r", b"Disabled"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x10", b"disabled in application settings"),
            (b"\r", b"Companion disabled"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x1be", b"Companion disabled"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x1b[<0;55;1M", b"Add-ons / Integrations"),
            (b"\x1b[B", b"Selected: 7-Zip"),
            (b"\r", b"Disabled"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x1bz", b"Companion disabled"),
            (b"\x1b", b"Icons: ASCII"),
            (b"\x1b[<0;45;1M", b"Settings Center"),
            (b"\x1b[B", b"Icons / style and import"),
            (b"\x1b", b"Icons: ASCII"),
            (b"b", b"BOOKMARKS"),
            (b"B", b"Session bookmarks"),
            (b"\x1b", b"Clipboard: 0 files"),
            (b"\x1b[21~", b"Menu"),
            (b"\x1b", b"Clipboard: 0 files"),
            (b"\x0b", b"Command Palette"),
            (b"grid", b"Search: grid | 1 actions"),
            (b"\r", b"Grid View"),
            (b"\x0b", b"Command Palette"),
            (b"tree view", b"Search: tree view | 1 actions"),
            (b"\r", b"Tree View"),
            (b"\x14", b"[2 "),
            (b"\x17", b"[1 "),
        ])
        session(binary, ["--browse", str(root)], root, b"Rust / read-only", [
            (b"\x1b[A", b"Browse actions"),
            (b"\x1b[B" * 6 + b"\r", b"[Keys]"),
            (b"\x1b", b"[Menu]"),
            (b"\x1b[<0;2;26M", b"Browse actions"),
            (b"\x1b[<0;2;8M", b"[Keys]"),
            (b"\x1b[<0;10;26M", b"[Menu]"),
            (b"/", b"[Keys]"),
            (b"\x1b[<0;20;26M", b"Mouse keyboard"),
            (b"\x1b[<0;2;5M", b"a_"),
            (b"\x1b[<0;2;3M", b"filter: a"),
            (b"\x1b[<0;10;26M", b"filter: "),
            (b"g", b"Go to path:"),
            (b"\x1b[<0;109;26M", b"Mouse keyboard"),
            (b"\x1b[<0;10;3M", b"Go to path:"),
            (b"\x1b", b"Rust / read-only"),
        ])
        session(binary, ["--app", str(root)], root, b"Files *", [
            (b"/", b"[Keys] [Accept] [Cancel]"),
            (b"\x1b[<0;2;26M", b"Mouse keyboard"),
            (b"\x1b[<0;10;3M", b"[Keys] [Accept] [Cancel]"),
            (b"\x1b[<0;20;26M", b"FILES ACTIVE"),
        ], width=45)
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"1", b"Grid View"),
            (b"2", b"List View"),
            (b"3", b"Tree View"),
            (b"\x1b[19~", b"Dual Pane"),
            (b"0", b"Tree View"),
            (b"1", b"Grid View"),
            (b"\x1b[<0;86;1M", b"Tree View"),
            (b"1", b"Grid View"),
        ])
        # Exercise the same actions with mouse-only and arrow-driven menus.
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[<0;2;1M", b"Menu"),
            (b"\x1b[<0;2;4M", b"List view (2)"),
            (b"\x1b[<0;2;5M", b"List View"),
            (b"\x1b[21~", b"Menu"),
            (b"\x1b[B\x1b[B\r", b"Grid view (1)"),
            (b"\x1b[B\x1b[B\r", b"Grid View"),
            (b"\x0b", b"Command Palette"),
            (b"\x1b[<0;2;26M", b"Grid View"),
            (b"\x1b[<0;2;1M", b"Menu"),
            (b"\x1b[<0;2;26M", b"Grid View"),
        ])
        # Arrow-only entry from the file browser, with no function keys.
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[A", b"MENU ACTIVE"),
            (b"\x1b[B", b"FILES ACTIVE"),
            (b"\x1b[A", b"MENU ACTIVE"),
            (b"\x1b[C", b"Enter/Right select"),
            (b"\x1b[B\x1b[B\x1b[C", b"Grid view (1)"),
            (b"\x1b[B\x1b[B\x1b[C", b"Grid View"),
        ])
        # Context menu and palette search are reachable without text keys.
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[21;2~", b"File context menu"),
            (b"\x1b", b"Tree View"),
            (b"\x0b", b"Command Palette"),
            (b"\x1b[A", b"Mouse keyboard"),
            (b"\x1b[B\x1b[B\r", b"a_"),
            (b"\x1b[A\x1b[A\r", b"Search: a"),
            (b"\x1b", b"Tree View"),
        ])
        # All three input paths share the same bounded resize preferences.
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x12", b"Resize panels"),
            (b"\r", b"current 19"),
            (b"\x1b[B\r", b"Sidebar width (columns): 12"),
            (b"\x1b[<0;2;2M", b"current 12"),
            (b"\x1b[<0;2;3M", b"Sidebar width (columns): 13"),
            (b"\x1b", b"Tree View"),
        ])
        session(binary, ["--app", str(root)], root, b"Modified (UTC)", [
            (b"\x14",b"[2 "),
            (b"\x1b[<0;34;3M",b"[1 "),
        ],width=190)
        config = root / ".config"
        config.mkdir(mode=0o700)
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"b", b"BOOKMARKS"),
            (b"\x1b[<0;45;1M", b"Settings Center"),
            (b"\x1b[<0;2;6M", b"Save application preferences in this private directory?"),
            (b"\x1b[<0;2;3M", b"Preferences saved"),
            (b"\x1b", b"Settings Center"),
            (b"\x1b", b"Tree View"),
        ])
        assert (config / "terminal-tree" / "rust-app-settings.json").is_file()
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"B", b"Session bookmarks"),
            (b"\x1b", b"Tree View"),
        ])
        folder = root / "tree-folder"
        folder.mkdir()
        (folder / "nested.txt").write_text("nested")
        session(binary, ["--app", str(root)], root, b"Tree View", [
            (b"\x1b[C", b"Expanded tree:"),
            (b"\x1b[B", b"nested.txt"),
            (b"\r", b"Tree View"),
        ])
        click_root = root / "mouse-fixture"
        child = click_root / "child"
        child.mkdir(parents=True)
        (child / "double-click-marker.txt").write_text("test only")
        session(binary, ["--app", str(click_root)], root, b"Tree View", [
            (b"2", b"List View"),
            (b"\x1b[<0;30;5M\x1b[<0;30;5m\x1b[<0;30;5M",
             b"double-click-marker.txt"),
        ])
        session(binary, ["--app", str(click_root)], root, b"Tree View", [
            (b"\x1b[C", b"Expanded tree:"),
            (b"\x1b[<0;30;5M\x1b[<0;30;5m\x1b[<0;30;5M",
             b" > child"),
        ])
        session(binary, ["--app", str(click_root)], root, b"Tree View", [
            (b"\x0f", b"Focus panel"),
            (b"\x1b[B\x1b[B\r", b"PREVIEW ACTIVE"),
            (b"\x1b[D", b"FILES ACTIVE"),
        ])
        work, journal = root / "work", root / "journal"
        work.mkdir(mode=0o700)
        journal.mkdir(mode=0o700)
        data = work / ".data"
        data.mkdir(mode=0o700)
        (work / "source").write_text("preserve me")
        session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                root, b"Clipboard: 0 files", [
                    (b" ", b"Marked: 1"),
                    (b"A", b"Marked: 0"),
                    (b"\x03", b"Clipboard: 1 files"),
                    (b"\x1b[24~", b"Clipboard contents"),
                    (b"\x1b", b"Clipboard: 1 files"),
                    (b"n", b"Name:"),
                    (b"new-folder\r", b"Create item"),
                    (b"\r", b"Created"),
                ])
        assert (work / "source").read_text() == "preserve me"
        assert (work / "new-folder").is_dir()
        mouse_work = root / "mouse-text-work"
        mouse_journal = root / "mouse-text-journal"
        mouse_work.mkdir(mode=0o700)
        mouse_journal.mkdir(mode=0o700)
        mouse_data = mouse_work / ".data"
        mouse_data.mkdir(mode=0o700)
        session(binary, ["--app-workspace", str(mouse_work), str(mouse_journal), str(mouse_data)],
                root, b"Clipboard: 0 files", [
                    (b"n", b"[Keys]"),
                    (b"\x1b[<0;109;26M", b"Mouse keyboard"),
                    (b"\x1b[<0;2;5M", b"a_"),
                    (b"\x1b[<0;11;5M", b"ab_"),
                    (b"\x1b[<0;2;3M", b"Name: ab_"),
                    (b"\x1b[<0;109;26M", b"Mouse keyboard"),
                    (b"\x1b[<0;92;4M", b"\x1b[2;1H_"),
                    (b"\x1b[<0;10;3M", b"Name: ab_"),
                    (b"\x1b[<0;116;26M", b"Create item"),
                    (b"\x1b[<0;2;26M", b"Created"),
                ])
        assert (mouse_work / "ab").is_dir()
        session(binary, ["--app-workspace", str(mouse_work), str(mouse_journal), str(mouse_data)],
                root, b"Clipboard: 0 files", [
                    (b"n", b"[Keys]"),
                    (b"\x1b[<0;109;26M", b"Mouse keyboard"),
                    (b"\x1b[<0;29;4M", "[ก]".encode()),
                    (b"\x1b[<0;2;5M", "ก_".encode()),
                    (b"\x1b[<0;20;10M", "ก่_".encode()),
                    (b"\x1b[<0;2;3M", "Name: ก่_".encode()),
                    (b"\x1b[<0;116;26M", b"Create item"),
                    (b"\x1b[<0;2;26M", b"Created"),
                ])
        assert (mouse_work / "ก่").is_dir()
        session(binary, ["--app-workspace", str(mouse_work), str(mouse_journal), str(mouse_data)],
                root, b"Clipboard: 0 files", [
                    (b"\x1b[A", b"MENU ACTIVE"),
                    (b"\x1b[C", b"Enter/Right select"),
                    (b"\x1b[B\x1b[C", b"New folder"),
                    (b"\x1b[B" * 5 + b"\x1b[C", b"Name:"),
                    (b"\x1b[A", b"Mouse keyboard"),
                    (b"\x1b[B\x1b[B\r", b"a_"),
                    (b"\x1b[A\x1b[A\r", b"Name: a_"),
                    (b"\r", b"Create item"),
                    (b"\r", b"Created"),
                ])
        assert (mouse_work / "a").is_dir()
        session(binary, ["--app-workspace", str(work), str(journal), str(data)],
                root, b"Clipboard: 0 files", [
                    (b"\x1b[19~", b"Dual Pane | Active: Left"),
                    (b"\t", b"Dual Pane | Active: Right"),
                    (b"\r", b"Right * | " + os.fsencode(work / "new-folder")),
                    (b"\t", b"Dual Pane | Active: Left"),
                    (b"\x1b[F", b"Dual Pane | Active: Left"),
                    (b"\x03", b"Clipboard: 1 files"),
                    (b"\t", b"Dual Pane | Active: Right"),
                    (b"\x16", b"Review paths | Enter confirm"),
                    (b"\r", b"Transfer completed"),
                    (b"\x1b[19~", b"Files *"),
                    (b"\x1b[19~", b"Dual Pane | Active: Right"),
                    (b"\t", b"Left * | " + os.fsencode(work)),
                ])
        assert (work / "new-folder" / "source").read_text() == "preserve me"
        assert (work / "source").read_text() == "preserve me"
        assert not list(journal.glob("*.pending.json"))
        git = root / "git-ui-fixture"
        git.mkdir()
        subprocess.run(["/usr/bin/git","init","-b","main",str(git)],check=True,capture_output=True)
        (git / "new.txt").write_text("git UI marker")
        session(binary,["--app",str(git)],root,b"Tree View",[
            (b"\x1bg",b"Trusted repository only"),
            (b"\x1b[B\r",b"Git Manager |"),
            (b"\r",b"Changes | left=staged"),
            (b"\x1b",b"Git Manager |"),
            (b"\x1b",b"Tree View"),
        ])
        image_disabled=root/"visual-disabled"
        image_disabled.mkdir()
        (image_disabled/"image.png").write_bytes(png)
        session(binary,["--app",str(image_disabled)],root,b"Visual Preview:",[])
        if os.environ.get("TT_TEST_VISUAL_PREVIEW")=="1":
            visual_cases(binary,root)
    print("TT_APP dashboard, preview, menus, compact layout and shared clipboard passed")


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--resize-only", action="store_true",
                        help="run only the 19 geometry regression cases")
    parser.add_argument("--repeat", type=int, default=1,
                        help="repeat the selected suite (default: 1)")
    args = parser.parse_args()
    if args.repeat < 1:
        parser.error("--repeat must be positive")
    binary = str(args.binary.resolve())
    suite = resize_suite if args.resize_only else main
    for iteration in range(args.repeat):
        suite(binary)
        print(f"TT_APP_SUITE iteration {iteration + 1}/{args.repeat} passed", flush=True)
