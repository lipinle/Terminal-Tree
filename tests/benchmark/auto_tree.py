#!/usr/bin/env python3
"""Exercise the default expanded dashboard, without the legacy override."""
import os
import sys
import tempfile
from pathlib import Path
from app import session


def main(binary):
    os.environ.pop("TT_TREE_AUTO_EXPAND", None)
    with tempfile.TemporaryDirectory(prefix="tt-auto-tree-") as tmp:
        root = Path(tmp)
        fixture = root / "fixture"
        (fixture / "a" / "deep").mkdir(parents=True)
        (fixture / "b").mkdir()
        (fixture / "a" / "visible-child.txt").write_text("fixture")
        (fixture / "a" / "deep" / "deeper-leaf.txt").write_text("fixture")
        (fixture / "b" / "other-child.txt").write_text("fixture")
        session(binary, ["--app", str(fixture)], root, b"other-child.txt", [
            (b"2", b"List View"),
            (b"3", b"other-child.txt"),
            (b"\x1b", b"FILES ACTIVE"),
            (b"3", b"visible-child.txt"),
        ], complete_frame=True)
    print("TT_AUTO_TREE default one-layer dashboard and manual escape passed")


if __name__ == "__main__":
    main(str(Path(sys.argv[1]).resolve()))
