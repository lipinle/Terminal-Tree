#!/usr/bin/env python3
"""Collect original registry-crate notices for one locked Linux build.

This is an evidence bundle, not a legal opinion or a complete asset audit.
"""
import argparse
import json
from pathlib import Path
import re
import shutil


def collect(metadata, out):
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    pending = [metadata["resolve"]["root"]]
    seen = set()
    while pending:
        ident = pending.pop()
        if ident in seen:
            continue
        seen.add(ident)
        pending.extend(d["pkg"] for d in nodes[ident]["deps"])

    out.mkdir(parents=True, exist_ok=False)
    inventory = []
    for ident in sorted(seen, key=lambda x: (packages[x]["name"], packages[x]["version"], x)):
        package = packages[ident]
        if package["source"] is None:
            continue
        if not package["source"].startswith("registry+"):
            raise ValueError("Non-registry dependency requires separate review")
        name, version = package["name"], package["version"]
        if not re.fullmatch(r"[A-Za-z0-9_-]+", name) or not re.fullmatch(r"[A-Za-z0-9.+-]+", version):
            raise ValueError("Unexpected package identifier")
        root = Path(package["manifest_path"]).parent.resolve()
        candidates = {p for p in root.iterdir() if p.name.upper().startswith(
            ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE", "THIRD-PARTY"))}
        if package.get("license_file"):
            candidates.add(root / package["license_file"])
        copied = []
        dest = out / "licenses" / f"{name}-{version}"
        for path in sorted(candidates):
            if path.is_symlink() or not path.is_file():
                continue
            resolved = path.resolve()
            relative = resolved.relative_to(root)
            target = dest / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(resolved, target)
            copied.append(str(relative))
        if not copied or not (package.get("license") or package.get("license_file")):
            raise ValueError(f"Missing license evidence: {name} {version}")
        inventory.append({"name": name, "version": version, "license": package["license"],
                          "license_file": package["license_file"], "collected_files": copied})
    if not inventory:
        raise ValueError("No registry packages found")
    (out / "inventory.json").write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")
    print(f"TT_LINUX_LICENSE_EVIDENCE {len(inventory)} registry package records")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("metadata", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    collect(json.loads(args.metadata.read_text(encoding="utf-8")), args.output)
