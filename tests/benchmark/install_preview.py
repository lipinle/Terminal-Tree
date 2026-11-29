#!/usr/bin/env python3
"""Install into a fresh private directory; prove no modification to a fake existing Bashrc."""
import os, subprocess, tempfile, sys, tarfile
from pathlib import Path

ROOT=Path(__file__).resolve().parents[2]
with tempfile.TemporaryDirectory(prefix="tt-preview-install-") as tmp:
    base=Path(tmp); target=base/"native\n"
    rc=base/".bashrc"; rc.write_bytes(b"# untouched\n")
    stable = None
    if os.environ.get("TT_TEST_STABLE_ARCHIVE"):
        stable = base / "stable-3.0.0"
        stable.mkdir(mode=0o700)
        with tarfile.open(os.environ["TT_TEST_STABLE_ARCHIVE"], "r:gz") as archive:
            members = archive.getmembers()
            assert sorted(m.name for m in members) == ["LICENSE", "README.md", "integration.sh", "terminal-tree"]
            assert all(m.isfile() and m.size <= 64 * 1024 * 1024 for m in members)
            for member in members:
                (stable / member.name).write_bytes(archive.extractfile(member).read())
        (stable / "terminal-tree").chmod(0o700)
        assert subprocess.check_output([str(stable / "terminal-tree"), "--version"], text=True).strip() == "terminal-tree Rust 3.0.0"
        stable_before = {p.name: p.read_bytes() for p in stable.iterdir()}
    # Installer is passed an explicit target and must not read/write HOME's shell config.
    env=dict(os.environ,HOME=str(base),CARGO_HOME=os.environ.get("CARGO_HOME",str(Path.home()/".cargo")),RUSTUP_HOME=os.environ.get("RUSTUP_HOME",str(Path.home()/".rustup")))
    # The installer deliberately selects its own build directory.
    env["CARGO_TARGET_DIR"] = str(base / "unexpected-build")
    subprocess.run(["bash",str(ROOT/"rust/install-preview.sh"),str(target)],check=True,env=env,timeout=300)
    assert not (base / "unexpected-build").exists()
    empty = subprocess.run(
        ["bash",str(ROOT/"rust/install-preview.sh"),""],
        env=env,capture_output=True,timeout=15,
    )
    assert empty.returncode == 2
    assert rc.read_bytes()==b"# untouched\n"
    binary=target/"terminal-tree"; before=binary.read_bytes()
    integration=target/"integration.sh"
    original_integration=integration.read_bytes()
    assert binary.is_file() and not binary.is_symlink()
    assert integration.is_file() and not integration.is_symlink()
    assert target.stat().st_mode & 0o777 == 0o700
    assert binary.stat().st_mode & 0o777 == 0o700
    assert integration.stat().st_mode & 0o777 == 0o600
    manifest=target/"manifest.sha256"
    assert manifest.stat().st_mode & 0o777 == 0o600
    assert {p.name for p in target.iterdir()} == {"terminal-tree", "integration.sh", "manifest.sha256"}
    assert subprocess.run(["bash",str(ROOT/"rust/install-preview.sh"),str(target)],env=env,capture_output=True).returncode!=0
    assert binary.read_bytes()==before
    assert integration.read_bytes()==original_integration
    dangling=base/"dangling"
    absent=base/"absent"
    dangling.symlink_to(absent)
    refused=subprocess.run(
        ["bash",str(ROOT/"rust/install-preview.sh"),str(dangling)],
        env=env,capture_output=True,timeout=15,
    )
    assert refused.returncode!=0
    assert dangling.is_symlink() and dangling.readlink()==absent
    assert not absent.exists()
    alias=base/"alias"
    alias.symlink_to(target, target_is_directory=True)
    refused=subprocess.run(
        ["bash",str(ROOT/"rust/install-preview.sh"),str(alias)],
        env=env,capture_output=True,timeout=15,
    )
    assert refused.returncode!=0
    nested_alias = subprocess.run(
        ["bash", str(ROOT/"rust/install-preview.sh"), str(alias/"new")],
        env=env, capture_output=True, timeout=15,
    )
    assert nested_alias.returncode != 0 and not (target/"new").exists()
    shared = base / "shared-parent"
    shared.mkdir(mode=0o700)
    shared.chmod(0o777)
    refused = subprocess.run(["bash", str(ROOT/"rust/install-preview.sh"), str(shared/"new")],
                             env=env, capture_output=True, timeout=15)
    assert refused.returncode != 0 and not (shared/"new").exists()
    # Simulate replacement of the original parent while the build is running.
    # Test-only cargo shim: no real build or artifact modification occurs.
    race_parent = base / "race-parent"
    race_parent.mkdir(mode=0o700)
    saved_parent = base / "race-parent-original"
    race_sentinel = race_parent / "sentinel"
    race_sentinel.write_bytes(b"keep")
    shim = base / "test-bin"
    shim.mkdir(mode=0o700)
    fake_cargo = shim / "cargo"
    fake_cargo.write_text(
        '#!/bin/sh\nset -eu\n'
        'mv -- "$TT_TEST_PARENT" "$TT_TEST_SAVED_PARENT"\n'
        'mkdir -m 700 -- "$TT_TEST_PARENT"\n'
        'printf replacement > "$TT_TEST_PARENT/sentinel"\n'
    )
    fake_cargo.chmod(0o700)
    race_env = dict(env, PATH=str(shim) + os.pathsep + env["PATH"],
                    TT_TEST_PARENT=str(race_parent),
                    TT_TEST_SAVED_PARENT=str(saved_parent))
    replaced = subprocess.run(
        ["bash", str(ROOT/"rust/install-preview.sh"), str(race_parent/"new")],
        env=race_env, capture_output=True, timeout=15,
    )
    assert replaced.returncode != 0
    assert b"Installation parent changed during build." in replaced.stderr
    assert {p.name for p in race_parent.iterdir()} == {"sentinel"}
    assert {p.name for p in saved_parent.iterdir()} == {"sentinel"}
    assert (saved_parent / "sentinel").read_bytes() == b"keep"
    assert (race_parent / "sentinel").read_bytes() == b"replacement"
    print("TT_INSTALL_PARENT_REPLACEMENT build-time path swap refused")
    missing_args = subprocess.run(
        ["bash", str(ROOT/"rust/install-preview.sh"), "--update"],
        cwd=base, env=env, capture_output=True, timeout=15,
    )
    assert missing_args.returncode == 2 and not (base/"--update").exists()
    assert alias.is_symlink() and alias.readlink()==target
    assert binary.read_bytes()==before
    assert integration.read_bytes()==original_integration
    subprocess.run([str(binary),"--version"],check=True,timeout=15)
    assert rc.read_bytes()==b"# untouched\n"
    verify=ROOT/"rust/verify-preview-install.sh"
    uninstall=ROOT/"rust/uninstall-preview.sh"
    subprocess.run(["bash",str(verify),str(target)],check=True,env=env,timeout=15)
    updated=base/"native"
    subprocess.run(["bash",str(ROOT/"rust/install-preview.sh"),"--update",str(target),str(updated)],
                   check=True,env=env,timeout=300)
    assert binary.read_bytes()==before
    assert integration.read_bytes()==original_integration
    subprocess.run(["bash",str(verify),str(updated)],check=True,env=env,timeout=15)
    def refuse(*args):
        result=subprocess.run(["bash",str(uninstall),*map(str,args)],
                              capture_output=True,env=env,timeout=15)
        assert result.returncode!=0
    refuse(target)
    refuse(alias,"--yes")
    # Every refused uninstall must preserve all managed bytes and any
    # unrelated target of a link, including a hard link with valid contents.
    sentinel=base/"outside-sentinel"
    sentinel.write_bytes(original_integration)
    sentinel.chmod(0o600)
    integration.unlink()
    integration.symlink_to(sentinel)
    refuse(target,"--yes")
    assert integration.is_symlink() and sentinel.read_bytes()==original_integration
    assert binary.read_bytes()==before
    integration.unlink()
    os.link(sentinel,integration)
    refuse(target,"--yes")
    assert integration.samefile(sentinel) and sentinel.read_bytes()==original_integration
    integration.unlink()
    integration.write_bytes(original_integration)
    integration.chmod(0o600)
    integration.chmod(0o666)
    refuse(target,"--yes")
    assert integration.read_bytes()==original_integration
    integration.chmod(0o600)
    manifest_before=manifest.read_bytes()
    malformed=(b"0"*64+b"  "+os.fsencode(sentinel)+b"\n").ljust(len(manifest_before),b"0")
    assert len(malformed)==len(manifest_before)
    manifest.write_bytes(malformed)
    refuse(target,"--yes")
    assert sentinel.read_bytes()==original_integration and binary.read_bytes()==before
    manifest.write_bytes(manifest_before)
    target.chmod(0o755)
    refuse(target,"--yes")
    assert binary.read_bytes()==before and integration.read_bytes()==original_integration
    target.chmod(0o700)
    if stable is not None:
        refuse(stable,"--yes")
        assert {p.name: p.read_bytes() for p in stable.iterdir()} == stable_before
        invalid_update=base/"invalid-stable-update"
        result=subprocess.run(["bash",str(ROOT/"rust/install-preview.sh"),"--update",str(stable),str(invalid_update)],
                              env=env,capture_output=True,timeout=15)
        assert result.returncode!=0 and not invalid_update.exists()
        assert {p.name: p.read_bytes() for p in stable.iterdir()} == stable_before
    subprocess.run(["bash",str(verify),str(target)],check=True,env=env,timeout=15)
    print("TT_INSTALL_REFUSALS links, permissions, manifest and unmanaged stable archive passed")
    extra=target/"user-note"
    extra.write_bytes(b"keep")
    refuse(target,"--yes")
    assert extra.read_bytes()==b"keep"
    extra.unlink()
    integration.write_bytes(b"changed")
    refuse(target,"--yes")
    assert integration.read_bytes()==b"changed"
    integration.write_bytes(original_integration)
    subprocess.run(["bash",str(uninstall),str(target),"--yes"],check=True,env=env,timeout=15)
    assert target.is_dir() and not list(target.iterdir())
    assert rc.read_bytes()==b"# untouched\n"
    subprocess.run([str(updated/"terminal-tree"),"--version"],check=True,timeout=15)
    if stable is not None:
        assert {p.name: p.read_bytes() for p in stable.iterdir()} == stable_before
        assert subprocess.check_output([str(stable / "terminal-tree"), "--version"], text=True).strip() == "terminal-tree Rust 3.0.0"
        subprocess.run(["bash",str(uninstall),str(updated),"--yes"],check=True,env=env,timeout=15)
        assert updated.is_dir() and not list(updated.iterdir())
        assert {p.name: p.read_bytes() for p in stable.iterdir()} == stable_before
        assert sentinel.read_bytes()==original_integration and rc.read_bytes()==b"# untouched\n"
        assert subprocess.check_output([str(stable / "terminal-tree"), "--version"], text=True).strip() == "terminal-tree Rust 3.0.0"
        print("TT_STABLE_ROLLBACK preserved stable 3.0.0 after both preview uninstalls")
    print("TT_PREVIEW_INSTALL install, side-by-side update, guarded uninstall and untouched bashrc passed")
