#!/usr/bin/env python3
"""Opt-in startup/RSS comparison with actual installed Nemo and Yazi."""
import argparse
import fcntl
import json
import os
from pathlib import Path
import pty
import select
import shutil
import signal
import statistics
import struct
import subprocess
import sys
import tempfile
import termios
import time

MARKER = "aa-tt-ready.txt"


def profile_env(path):
    path.mkdir()
    runtime = path / "runtime"
    runtime.mkdir(mode=0o700)
    env = dict(os.environ, HOME=str(path), XDG_CONFIG_HOME=str(path / "config"),
               XDG_DATA_HOME=str(path / "data"), XDG_CACHE_HOME=str(path / "cache"),
               XDG_STATE_HOME=str(path / "state"), XDG_RUNTIME_DIR=str(runtime),
               GSETTINGS_BACKEND="memory", YAZI_CONFIG_HOME=str(path / "yazi"),
               TERM="xterm-256color", NO_AT_BRIDGE="0")
    return env


def rss(pid):
    for line in Path(f"/proc/{pid}/status").read_text().splitlines():
        if line.startswith("VmRSS:"):
            return int(line.split()[1])
    raise RuntimeError("RSS unavailable")


def stop(process):
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()


def terminal_sample(command, env, timeout):
    master, slave = pty.openpty()
    process = None
    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 30, 120, 0, 0))
        start = time.perf_counter()
        process = subprocess.Popen(["setsid", "--ctty", "--wait", *command],
                                   stdin=slave, stdout=slave, stderr=slave, env=env)
        data = b""
        while time.perf_counter() - start < timeout:
            if process.poll() is not None:
                raise RuntimeError(f"terminal process exited: {process.returncode}")
            if select.select([master], [], [], 0.05)[0]:
                data = (data + os.read(master, 65536))[-262144:]
                if MARKER.encode() in data:
                    ready_ms = (time.perf_counter() - start) * 1000
                    until = time.monotonic() + 0.25
                    while time.monotonic() < until:
                        if select.select([master], [], [], 0.02)[0]:
                            os.read(master, 65536)
                    return dict(first_entry_ms=ready_ms, main_rss_kib=rss(process.pid))
        raise TimeoutError("fixture entry did not appear in terminal output")
    finally:
        if process is not None:
            stop(process)
        os.close(master)
        os.close(slave)


def nemo_ready(atspi, desktop, observed):
    for app in desktop:
        if app is None:
            continue
        if len(observed) < 80:
            observed.add(("application", app.name or ""))
        if "nemo" not in (app.name or "").lower():
            continue
        pending = [app]
        visited = 0
        while pending and visited < 4096:
            node = pending.pop()
            visited += 1
            if node is None:
                continue
            name = node.name or ""
            role = node.getRoleName()
            if len(observed) < 80:
                observed.add((role, name[:120]))
            if node.getState().contains(atspi.STATE_SHOWING):
                if MARKER in name:
                    return True
                # GtkTreeView may expose the filename via a cell text interface.
                if role in ("table cell", "text", "label", "icon"):
                    try:
                        if MARKER in node.queryText().getText(0, -1):
                            return True
                    except (NotImplementedError, RuntimeError):
                        pass
            count = max(0, min(node.childCount, 4096 - visited - len(pending)))
            pending.extend(node.getChildAtIndex(i) for i in reversed(range(count)))
    return False


def nemo_sample(command, env, timeout):
    import pyatspi
    # Use the accessible list view in a private profile, not the user's settings.
    env = dict(env, GSETTINGS_BACKEND="keyfile")
    subprocess.run(["gsettings", "set", "org.nemo.preferences", "default-folder-viewer",
                    "list-view"], env=env, check=True, timeout=10)
    view = subprocess.check_output(["gsettings", "get", "org.nemo.preferences",
                                    "default-folder-viewer"], env=env, text=True, timeout=10)
    if view.strip() != "'list-view'":
        raise RuntimeError("Nemo private list-view configuration not applied")
    desktop = pyatspi.Registry.getDesktop(0)
    observed = set()
    start = time.perf_counter()
    process = subprocess.Popen(command, env=env, start_new_session=True,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        while time.perf_counter() - start < timeout:
            if process.poll() is not None:
                raise RuntimeError(f"Nemo exited before readiness: {process.returncode}")
            try:
                ready = nemo_ready(pyatspi, desktop, observed)
            except (RuntimeError, LookupError):
                ready = False
            if ready:
                ready_ms = (time.perf_counter() - start) * 1000
                time.sleep(0.25)
                return dict(first_entry_ms=ready_ms, main_rss_kib=rss(process.pid))
            time.sleep(0.025)
        raise TimeoutError(f"fixture entry not found in Nemo accessibility tree; observed={sorted(observed)!r}")
    finally:
        stop(process)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument("--entries", type=int, default=1000)
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--timeout", type=float, default=20)
    parser.add_argument("--isolated", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    if not 1 <= args.entries <= 10000 or not 1 <= args.rounds <= 20 or not 1 <= args.timeout <= 120:
        parser.error("entries 1..10000, rounds 1..20, timeout 1..120")
    binary = str(args.binary.resolve(strict=True))
    tools = {name: shutil.which(name) for name in ("nemo", "yazi", "setsid", "xvfb-run", "dbus-run-session", "gsettings")}
    missing = [name for name, path in tools.items() if not path]
    if missing:
        parser.error("missing benchmark-only tools: " + ", ".join(missing))
    if not args.isolated:
        with tempfile.TemporaryDirectory(prefix="tt-benchmark-session-") as tmp:
            env = profile_env(Path(tmp) / "session")
            for key in ("AT_SPI_BUS_ADDRESS", "DBUS_SESSION_BUS_ADDRESS"):
                env.pop(key, None)
            subprocess.run([tools["xvfb-run"], "-a", "-s", "-screen 0 1280x800x24",
                            tools["dbus-run-session"], "--", sys.executable,
                            str(Path(__file__).resolve()), *sys.argv[1:], "--isolated"],
                           env=env, check=True, timeout=60 + args.rounds * 3 * (args.timeout + 5))
        return
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        parser.error("isolated X11 and D-Bus session required")
    versions = {name: subprocess.check_output([exe, "--version"], text=True, timeout=10).strip()
                for name, exe in (("terminal-tree", binary), ("nemo", tools["nemo"]), ("yazi", tools["yazi"]))}
    samples = {name: [] for name in versions}
    with tempfile.TemporaryDirectory(prefix="tt-file-managers-") as tmp:
        root = Path(tmp)
        fixture = root / "fixture"
        fixture.mkdir()
        (fixture / MARKER).write_text("readiness marker\n")
        for index in range(args.entries - 1):
            (fixture / f"entry-{index:06}.txt").write_text("sample\n")
        expected = sorted((p.name, p.read_bytes()) for p in fixture.iterdir())
        commands = {"terminal-tree": [binary, "--app", str(fixture)],
                    "nemo": [tools["nemo"], "--no-desktop", str(fixture)],
                    "yazi": [tools["yazi"], str(fixture)]}
        names = list(commands)
        for i in range(args.rounds):
            for name in names[i % 3:] + names[:i % 3]:
                env = profile_env(root / f"profile-{i}-{name}")
                # All profiles use the same isolated accessibility/session bus.
                env["XDG_RUNTIME_DIR"] = os.environ["XDG_RUNTIME_DIR"]
                measure = nemo_sample if name == "nemo" else terminal_sample
                samples[name].append(measure(commands[name], env, args.timeout))
        assert sorted((p.name, p.read_bytes()) for p in fixture.iterdir()) == expected
    report = {
        "entries": args.entries, "rounds": args.rounds, "versions": versions,
        "readiness": {"nemo": "AT-SPI visible fixture entry in list view",
                      "terminal-tree": "PTY output fixture entry", "yazi": "PTY output fixture entry"},
        "rss_scope": "main process only, excludes descendants and display infrastructure",
        "samples": samples,
        "medians": {name: {key: statistics.median(row[key] for row in rows)
                           for key in ("first_entry_ms", "main_rss_kib")}
                    for name, rows in samples.items()},
    }
    print("TT_FILE_MANAGER_BENCHMARK " + json.dumps(report, sort_keys=True))


if __name__ == "__main__":
    main()
