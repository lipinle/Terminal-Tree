#!/usr/bin/env python3
"""Run the exact candidate in GNOME Terminal under an isolated X server."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

import pyatspi


def run(*args):
    return subprocess.check_output(args, text=True, timeout=10).strip()


def accessible_nodes(role):
    pending = [pyatspi.Registry.getDesktop(0)]
    visited = 0
    while pending and visited < 5000:
        node = pending.pop()
        visited += 1
        if node is None:
            continue
        if node.getRole() == role:
            yield node
        count = max(0, min(node.childCount, 5000 - visited - len(pending)))
        pending.extend(node.getChildAtIndex(i) for i in reversed(range(count)))


def terminal_nodes():
    return accessible_nodes(pyatspi.ROLE_TERMINAL)


def tab_count():
    return sum(1 for _ in accessible_nodes(pyatspi.ROLE_PAGE_TAB))


def wait_text(marker, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            for node in terminal_nodes():
                text = node.queryText()
                value = text.getText(0, -1)
                if marker in value:
                    return text, value
        except Exception:
            pass
        time.sleep(0.1)
    raise TimeoutError(f"GNOME Terminal did not expose {marker!r}")


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    with tempfile.TemporaryDirectory(prefix="tt-gnome-") as tmp:
        home = Path(tmp) / "home"
        home.mkdir()
        fixture = home / "fixture with spaces"
        fixture.mkdir()
        (fixture / "child").mkdir()
        (fixture / "sentinel.txt").write_text("preserve")
        env = dict(os.environ, HOME=str(home), XDG_CONFIG_HOME=str(home / "config"),
                   XDG_STATE_HOME=str(home / "state"), XDG_DATA_HOME=str(home / "data"),
                   NO_AT_BRIDGE="0", TT_GRAPHICS="unicode")
        process = subprocess.Popen(
            ["gnome-terminal", "--wait", "--geometry=120x30", "--title=TT GNOME verification",
             "--", "env", *[f"{k}={env[k]}" for k in ("HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME",
                                                        "XDG_DATA_HOME", "TT_GRAPHICS")],
             binary, "--browse", str(fixture)], env=env)
        try:
            text, value = wait_text("[Menu]")
            window = run("xdotool", "search", "--onlyvisible", "--name", "TT GNOME verification").splitlines()[0]
            run("xdotool", "windowfocus", "--sync", window)
            index = value.rfind("[Menu]") + 2
            x, y, width, height = text.getCharacterExtents(index, pyatspi.DESKTOP_COORDS)
            assert width > 0 and height > 0, "no visible menu geometry"
            run("xdotool", "mousemove", str(x + width // 2), str(y + height // 2), "click", "1")
            wait_text("Browse actions")
            run("xdotool", "key", "Escape")
            wait_text("[Menu]")
            run("xdotool", "key", "Up")
            wait_text("Browse actions")
            run("xdotool", "key", "Return")
            wait_text(str(fixture / "child"))
            run("xdotool", "key", "q")
            assert process.wait(timeout=10) == 0
            assert (fixture / "sentinel.txt").read_text() == "preserve"
            assert sorted(p.name for p in fixture.iterdir()) == ["child", "sentinel.txt"]
            print("TT_GNOME_TERMINAL mouse menu, arrow navigation, exit and fixture invariants passed")
        finally:
            if process.poll() is None:
                process.terminate()
                process.wait(timeout=5)

        # A separate real dashboard session exercises the external tab action.
        dashboard = subprocess.Popen(
            ["gnome-terminal", "--wait", "--geometry=120x30", "--title=TT GNOME dashboard",
             "--", "env", *[f"{k}={env[k]}" for k in ("HOME", "XDG_CONFIG_HOME", "XDG_STATE_HOME",
                                                        "XDG_DATA_HOME", "TT_GRAPHICS")],
             binary, "--app", str(fixture)], env=env)
        try:
            wait_text("[>_ Terminal]")
            window = run("xdotool", "search", "--onlyvisible", "--name", "TT GNOME dashboard").splitlines()[0]
            run("xdotool", "windowfocus", "--sync", window)
            for route in ("shortcut", "mouse"):
                text, value = wait_text("[>_ Terminal]")
                if route == "shortcut":
                    run("xdotool", "key", "ctrl+y")
                else:
                    index = value.rfind("[>_ Terminal]") + 4
                    x, y, width, height = text.getCharacterExtents(index, pyatspi.DESKTOP_COORDS)
                    assert width > 0 and height > 0
                    run("xdotool", "mousemove", str(x + width // 2), str(y + height // 2), "click", "1")
                # Wait for an accessible tab bar before sending text. A new
                # terminal may hide the original terminal accessibility node.
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    try:
                        if tab_count() >= 2:
                            break
                    except Exception:
                        pass
                    time.sleep(0.1)
                else:
                    raise TimeoutError("external GNOME Terminal tab not observed")
                assert run("xdotool", "getwindowfocus") == window
                run("xdotool", "type", "--clearmodifiers", "printf 'TT_TAB_CWD:%s\\n' \"$PWD\"")
                run("xdotool", "key", "Return")
                wait_text("TT_TAB_CWD:" + str(fixture))
                run("xdotool", "key", "ctrl+shift+w")
                deadline = time.monotonic() + 10
                while time.monotonic() < deadline:
                    try:
                        if tab_count() < 2:
                            break
                    except Exception:
                        pass
                    time.sleep(0.1)
                else:
                    raise TimeoutError("external tab did not close")
                wait_text("[>_ Terminal]")
                assert dashboard.poll() is None
            run("xdotool", "key", "q")
            assert dashboard.wait(timeout=10) == 0
            assert (fixture / "sentinel.txt").read_text() == "preserve"
            assert sorted(p.name for p in fixture.iterdir()) == ["child", "sentinel.txt"]
            print("TT_GNOME_EXTERNAL_TAB shortcut and mouse working directory passed")
        finally:
            if dashboard.poll() is None:
                dashboard.terminate()
                dashboard.wait(timeout=5)


if __name__ == "__main__":
    main()
