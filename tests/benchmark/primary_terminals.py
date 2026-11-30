#!/usr/bin/env python3
"""Real primary desktop terminal smoke, with transcript oracle; not a pixel test."""
import json
import os
import re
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
        identity = base / "terminal-identity"
        script = " ".join(map(shlex.quote, [binary, "--app", str(fixture)]))
        if name == "wezterm":
            script = ('printf "%s\\n" "$TERM_PROGRAM" "$TERM" "$WEZTERM_PANE" '
                      '"$WEZTERM_UNIX_SOCKET" > ' + shlex.quote(str(identity)) + "; " + script)
        script += "; rc=$?; printf '%s' \"$rc\" > " + shlex.quote(str(status))
        script += "; exit \"$rc\""
        runner = ["/usr/bin/script", "-q", "-e", "-f", "-c", script, str(transcript)]
        env = dict(os.environ, HOME=str(base), XDG_CONFIG_HOME=str(base / "config"),
                   XDG_DATA_HOME=str(base / "data"), XDG_STATE_HOME=str(base / "state"),
                   GDK_BACKEND="x11", LIBGL_ALWAYS_SOFTWARE="1", TT_GRAPHICS="auto",
                   TT_GRID_GRAPHICS="1", TT_ICON_STYLE="unicode",
                   TT_APP_CONFIG_DIR=str(base / "config" / "terminal-tree"))
        for key in ("TMUX", "STY", "KITTY_WINDOW_ID", "KITTY_LISTEN_ON",
                    "TERM_PROGRAM", "SSH_CONNECTION", "SSH_TTY",
                    "WEZTERM_PANE", "WEZTERM_UNIX_SOCKET"):
            env.pop(key, None)
        env.pop("TT_TERMINAL", None)
        if name == "ghostty":
            env.pop("TT_TREE_AUTO_EXPAND", None)
        if name == "ptyxis":
            env["TT_TERMINAL"] = name
        socket = f"unix:{base / 'kitty.sock'}"
        if name == "kitty":
            # Private, disposable CI socket only. Production never enables RC.
            command = ["kitty", "--config", "NONE", "--title", title,
                       "-o", "linux_display_server=x11",
                       "-o", "allow_remote_control=socket-only",
                       "--listen-on", socket, *runner]
        elif name == "wezterm":
            config = base / "wezterm.lua"
            config.write_text(
                'local wezterm = require("wezterm")\n'
                'wezterm.on("format-window-title", function() return "' + title + '" end)\n'
                'return {enable_wayland=false, front_end="Software"}\n'
            )
            command = ["wezterm", "--config-file", str(config), "start",
                       "--always-new-process", "--", *runner]
        elif name == "alacritty":
            command = ["alacritty", "--title", title, "-e", *runner]
        elif name == "ptyxis":
            command = ["ptyxis", "--standalone", "--title", title, "--", *runner]
        elif name == "konsole":
            env["QT_QPA_PLATFORM"] = "xcb"
            command = ["konsole", "--separate", "-p", f"tabtitle={title}", "-e", *runner]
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
                        if name in ("alacritty", "ptyxis", "konsole"):
                            try:
                                return xdo("search", "--onlyvisible", "--pid", str(process.pid)).splitlines()[0]
                            except (subprocess.CalledProcessError, IndexError):
                                pass
                        return None

                window = wait(window_id, f"{name} window missing")
                xdo("windowsize", window, "1400", "850")
                xdo("windowfocus", "--sync", window)
                wait(lambda: contains(b"Tree View"), f"{name}: tree not drawn")

                def step(key, marker):
                    offset = transcript.stat().st_size
                    xdo("key", "--clearmodifiers", key)
                    wait(lambda: contains(marker, offset), f"{name}: {key} did not draw {marker!r}")

                if name == "ghostty":
                    wait(lambda: contains(b"nested.txt"), "Ghostty: initial child missing")
                else:
                    step("Right", b"Expanded tree:")
                step("Escape", "├─▸".encode())
                grid_offset = transcript.stat().st_size
                step("1", b"Grid View")
                rgb_terminals = ("kitty", "ghostty", "wezterm")
                image_id = re.compile(rb"\x1b_Ga=T,t=d,f=24,s=48,v=32,i=(\d+),c=6,r=2,")
                delete_id = re.compile(rb"\x1b_Ga=d,d=I,i=(\d+),q=2;")
                if name in rgb_terminals:
                    placed = wait(
                        lambda: set(image_id.findall(transcript.read_bytes()[grid_offset:])),
                        f"{name}: native grid RGB transmission missing")
                    assert 1 <= len(placed) <= 32
                step("2", b"List View")
                traffic = transcript.read_bytes()[grid_offset:]
                if name in rgb_terminals:
                    # This checks owned-ID protocol lifecycle, not rendered pixels.
                    assert set(image_id.findall(traffic)) <= set(delete_id.findall(traffic))
                    print(f"TT_PRIMARY_RGB {name}: transmit and delete protocol passed")
                else:
                    assert not image_id.search(traffic), f"{name}: unexpected native grid"
                    print(f"TT_PRIMARY_RGB {name}: Unicode fallback passed")
                xdo("windowsize", window, "650", "450")
                time.sleep(0.5)
                step("3", b"Tree View")
                xdo("windowsize", window, "1400", "850")
                time.sleep(0.5)
                if name == "kitty":
                    def remote(*args):
                        return subprocess.check_output(
                            ["kitty", "@", "--to", socket, *args],
                            env=env, text=True, timeout=5)

                    def tabs():
                        return [tab for os_window in json.loads(remote("ls"))
                                for tab in os_window["tabs"]]

                    initial = tabs()
                    assert len(initial) == 1
                    initial_ids = {tab["id"] for tab in initial}
                    xdo("key", "--clearmodifiers", "ctrl+y")
                    opened = wait(lambda: tabs() if len(tabs()) == 2 else None,
                                  "Kitty external tab not created")
                    children = [w for tab in opened if tab["id"] not in initial_ids
                                for w in tab["windows"]]
                    assert len(children) == 1
                    assert Path(children[0]["cwd"]) == fixture
                    remote("close-tab", "--match", f"window_id:{children[0]['id']}")
                    wait(lambda: len(tabs()) == 1, "Kitty external tab did not close")
                    print("TT_PRIMARY_KITTY_TAB current directory passed")
                if name == "wezterm":
                    # Use the exact GUI socket inherited by the application.
                    program, term, pane, wez_socket = identity.read_text().splitlines()
                    assert pane.isdigit() and Path(wez_socket).is_socket()
                    print(f"TT_WEZTERM_IDENTITY program={program!r} term={term!r} pane={pane}")
                    cli_env = dict(env, WEZTERM_UNIX_SOCKET=wez_socket)

                    def panes():
                        return json.loads(subprocess.check_output(
                            ["wezterm", "--config-file", str(config), "cli", "list",
                             "--format", "json"], env=cli_env, text=True, timeout=5))

                    initial = panes()
                    assert len(initial) == 1
                    xdo("key", "--clearmodifiers", "ctrl+y")
                    try:
                        opened = wait(lambda: panes() if len(panes()) == 2 else None,
                                      "WezTerm external tab not created")
                    except TimeoutError:
                        # Diagnostic only: retain the visible error line without dumping environment.
                        cleaned = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b" ",
                                         transcript.read_bytes())
                        for marker in (b"WezTerm:", b"WezTerm refused", b"wezterm executable"):
                            if marker in cleaned:
                                print(repr(cleaned[cleaned.rfind(marker):][:160]), file=sys.stderr)
                        raise
                    child = next(p for p in opened if p["pane_id"] != initial[0]["pane_id"])
                    from urllib.parse import unquote, urlparse
                    assert Path(unquote(urlparse(child["cwd"]).path)) == fixture
                    subprocess.check_call(
                        ["wezterm", "--config-file", str(config), "cli", "kill-pane",
                         "--pane-id", str(child["pane_id"])], env=cli_env, timeout=5)
                    wait(lambda: len(panes()) == 1, "WezTerm external tab did not close")
                    print("TT_PRIMARY_WEZTERM_TAB current directory passed")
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
    failures = []
    names = sys.argv[2:] or ["kitty", "ghostty", "wezterm", "alacritty", "ptyxis", "konsole"]
    for name in names:
        try:
            smoke(binary, name)
        except Exception as error:
            failures.append(f"{name}: {error}")
            print(f"TT_PRIMARY_TERMINAL_FAIL {name}: {error}", file=sys.stderr)
    if failures:
        raise SystemExit("\n".join(failures))
