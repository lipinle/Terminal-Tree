#!/usr/bin/env python3
"""Exercise Bash Ctrl+Down with a disposable stand-in executable."""
import os
from pathlib import Path
import pty
import select
import subprocess
import tempfile
import time


def wait_for(master, marker):
    output = b""
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if select.select([master], [], [], 0.1)[0]:
            output += os.read(master, 65536)
            if marker in output:
                return output
    raise AssertionError(f"missing {marker!r}: {output!r}")


def exercise(integration, mode):
    with tempfile.TemporaryDirectory(prefix="tt-ctrl-down-") as tmp:
        root = Path(tmp)
        install = root / "installation with spaces"
        install.mkdir()
        cwd = root / "working directory"
        cwd.mkdir()
        (install / "integration.sh").write_bytes(integration.read_bytes())
        binary = install / "terminal-tree"
        binary.write_text(
            '#!/bin/bash\n'
            '[[ $# == 2 && $1 == --app && $2 == "$PWD" ]] || exit 42\n'
            'printf "%s\\0" "$@" >> "$TT_TEST_ARGS"\n'
            'printf "%s\\n" "APP-LAUNCHED"\n'
        )
        binary.chmod(0o700)
        args = root / "args"
        env = dict(os.environ, TERM="xterm-256color", HOME=str(root),
                   PS1="TT-PROMPT> ", INPUTRC="/dev/null",
                   TT_TEST_INTEGRATION=str(install / "integration.sh"), TT_TEST_ARGS=str(args))
        env.pop("TT_CTRL_DOWN", None)
        master, slave = pty.openpty()
        process = subprocess.Popen(["bash", "--noprofile", "--norc", "-i"],
                                   cwd=cwd, env=env, stdin=slave, stdout=slave, stderr=slave)
        os.close(slave)
        try:
            wait_for(master, b"TT-PROMPT> ")
            # Reproduce the existing managed adapter's binding, then source
            # the canonical integration twice as in a shell reload.
            os.write(master, f"set -o {mode}; tt() {{ printf 'OLD-LAUNCH\\n'; }}; ".encode()
                     + b"bind -x '\"\\e[1;5B\":tt'; "
                     + b'source "$TT_TEST_INTEGRATION"; source "$TT_TEST_INTEGRATION"\n')
            wait_for(master, b"TT-PROMPT> ")
            assert not args.exists(), "application launched during sourcing"
            # An unfinished shell command must survive the launch and run only
            # when the user subsequently presses Enter.
            os.write(master, b"printf 'BUFFER-%s\\n' preserved")
            os.write(master, b"\x1b[1;5B")
            wait_for(master, b"APP-LAUNCHED")
            assert args.read_bytes() == b"--app\0" + os.fsencode(cwd) + b"\0"
            os.write(master, b"\n")
            wait_for(master, b"BUFFER-preserved")
            os.write(master, b"tt_rust_app\n")
            wait_for(master, b"APP-LAUNCHED")
            assert args.read_bytes() == (b"--app\0" + os.fsencode(cwd) + b"\0") * 2
            os.write(master, b"exit\n")
            assert process.wait(timeout=5) == 0
        finally:
            if process.poll() is None:
                process.kill()
                process.wait(timeout=5)
            os.close(master)


if __name__ == "__main__":
    source = Path(__file__).resolve().parents[2] / "rust/integration-preview.sh"
    for mode in ("emacs", "vi"):
        exercise(source, mode)
    print("TT_CTRL_DOWN Bash Emacs/Vi launch and input preservation passed")
