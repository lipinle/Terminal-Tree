#!/usr/bin/env python3
"""Real Kitty/Ghostty desktop smoke, with transcript oracle; not a pixel test."""
import os
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile
import time


def wait(predicate, label, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        value = predicate()
        if value:
            return value
        time.sleep(0.1)
    raise TimeoutError(label)


def xdo(*args):
    return subprocess.check_output(["xdotool", *args], text=True).strip()


def smoke(binary, name):
    with tempfile.TemporaryDirectory(prefix=f"tt-{name}-") as tmp:
        base = Path(tmp)
        fixture = base / "fixture"
        fixture.mkdir()
        (fixture / "child").mkdir()
        (fixture / "child" / "nested.txt").write_bytes(b"nested")
        sentinel = fixture / "sentinel.txt"
        sentinel.write_bytes(b"preserve")
        transcript = base / "transcript"
        status = base / "exit"
        title = f"TT-primary-{name}-{os.getpid()}"
        # Test-only shell wrapper; all fixture paths are quoted, no user data.
        script = " ".join(map(shlex.quote, [binary, "--app", str(fixture)]))
        script += "; rc=$?; printf '%s' \"$rc\" > " + shlex.quote(str(status))
        script += "; exit \"$rc\""
        runner = ["/usr/bin/script", "-q", "-e", "-f", "-c", script, str(transcript)]
        env = dict(os.environ, HOME=str(base), XDG_CONFIG_HOME=str(base / "config"),
                   XDG_DATA_HOME=str(base / "data"), XDG_STATE_HOME=str(base / "state"),
                   GDK_BACKEND="x11", LIBGL_ALWAYS_SOFTWARE="1", TT_GRAPHICS="auto")
        for key in ("TMUX", "STY", "KITTY_WINDOW_ID", "KITTY_LISTEN_ON",
                    "TERM_PROGRAM", "SSH_CONNECTION", "SSH_TTY"):
            env.pop(key, None)
        if name == "kitty":
            command = ["kitty", "--config", "NONE", "--title", title,
                       "-o", "linux_display_server=x11", *runner]
        else:
            command = ["ghostty", "--gtk-single-instance=false", f"--title={title}",
                       "-e", *runner]
        log = base / "emulator.log"
        with log.open("wb") as output:
            process = subprocess.Popen(command, env=env, stdout=output, stderr=output)
            try:
                def contains(marker, offset=0):
                    return transcript.exists() and marker in transcript.read_bytes()[offset:]

                def window_id():
                    try:
                        return xdo("search", "--onlyvisible", "--name", title).splitlines()[0]
                    except (subprocess.CalledProcessError, IndexError):
                        return None

                window = wait(window_id, f"{name} window missing")
                xdo("windowsize", window, "1400", "850")
                xdo("windowfocus", "--sync", window)
                wait(lambda: contains(b"Tree View"), f"{name}: tree not drawn")

                def step(key, marker):
                    offset = transcript.stat().st_size
                    xdo("key", "--clearmodifiers", key)
                    wait(lambda: contains(marker, offset), f"{name}: {key} did not draw {marker!r}")

                step("Right", b"Expanded tree:")
                step("Escape", "├─▸".encode())
                step("1", b"Grid View")
                step("2", b"List View")
                xdo("windowsize", window, "650", "450")
                time.sleep(0.5)
                step("3", b"Tree View")
                xdo("windowsize", window, "1400", "850")
                time.sleep(0.5)
                xdo("key", "--clearmodifiers", "q")
                wait(status.exists, f"{name}: app did not exit")
                assert status.read_text() == "0"
                assert sentinel.read_bytes() == b"preserve"
                assert (fixture / "child" / "nested.txt").read_bytes() == b"nested"
                assert sorted(p.name for p in fixture.iterdir()) == ["child", "sentinel.txt"]
                print(f"TT_PRIMARY_TERMINAL {name}: real navigation, resize and exit passed")
            except Exception:
                print(log.read_text(errors="replace")[-6000:], file=sys.stderr)
                if transcript.exists():
                    print(repr(transcript.read_bytes()[-6000:]), file=sys.stderr)
                raise
            finally:
                if process.poll() is None:
                    process.terminate()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()


if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    for name in ("kitty", "ghostty"):
        smoke(binary, name)
