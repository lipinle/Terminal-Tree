#!/usr/bin/env python3
"""Focused real-decoder integration, with no unrestricted fallback."""
import shutil
import sys
import tempfile
from pathlib import Path

from app import visual_cases

if __name__ == "__main__":
    binary = str(Path(sys.argv[1]).resolve())
    helper = Path(sys.argv[2]).resolve()
    mode = sys.argv[3]
    assert mode in ("isolated", "blocked")
    with tempfile.TemporaryDirectory(prefix="tt-visual-ui-") as tmp:
        root = Path(tmp)
        directory = root / ".local" / "bin"
        directory.mkdir(mode=0o700, parents=True)
        directory.parent.chmod(0o700)
        shutil.copyfile(helper, directory / "tt-visual-preview")
        (directory / "tt-visual-preview").chmod(0o700)
        visual_cases(binary, root, blocked=(mode == "blocked"))
