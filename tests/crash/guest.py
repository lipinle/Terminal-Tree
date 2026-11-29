"""Guest-only test harness, run on a disposable ext4 virtual disk."""
import hashlib
import io
import tarfile
import json
import os
from pathlib import Path
import stat
import subprocess
import traceback
import urllib.parse

ROOT = Path("/mnt/data")
WORK = ROOT / "work"
SOURCE = WORK / "source.bin"
DEST = WORK / "destination.bin"
SENTINEL = WORK / "unrelated.txt"
DATA = bytes(range(256)) * 16384
EXPECTED = hashlib.sha256(DATA).hexdigest()
CASES = (
    "copy-partial", "copy-before-publish", "copy-before-sync",
    "copy-after-sync", "copy-done",
    "move-before-sync", "move-after-sync", "move-done",
)
ARCHIVE_CASES = (
    "extract-journal",
    "extract-directory",
    "extract-data",
    "extract-before-verify",
    "extract-before-publish",
    "extract-commit",
    "extract-before-sync",
    "extract-after-sync",
    "extract-done",
)
RETAINED_CASES = (
    "retained-prepare",
    "retained-verify",
    "retained-before-publish",
    "retained-commit",
    "retained-before-sync",
    "retained-after-sync",
    "retained-done",
)
SCOPED_CASES = (
    "scoped-trash-journal",
    "scoped-trash-info-synced",
    "scoped-trash-commit",
    "scoped-trash-before-sync",
    "scoped-trash-after-sync",
    "scoped-trash-done",
    "scoped-first-trash-journal",
    "scoped-first-trash-done",
    "scoped-restore-journal",
    "scoped-restore-transfer-prepare",
    "scoped-restore-transfer-commit",
    "scoped-restore-move-before-sync",
    "scoped-restore-move-after-sync",
    "scoped-restore-move-done",
    "scoped-restore-info-before-sync",
    "scoped-restore-info-after-sync",
    "scoped-restore-done",
    "scoped-purge-journal",
    "scoped-purge-commit",
    "scoped-purge-entry-before-sync",
    "scoped-purge-entry-after-sync",
    "scoped-purge-data-synced",
    "scoped-purge-info-before-sync",
    "scoped-purge-info-after-sync",
    "scoped-purge-done",
)
PERSONAL_CASES = (
    "trash-journal",
    "trash-info-synced",
    "trash-before-sync",
    "trash-after-sync",
    "trash-done",
    "restore-journal",
    "restore-before-sync",
    "restore-after-sync",
    "restore-info-before-sync",
    "restore-info-after-sync",
    "restore-done",
    "purge-journal",
    "purge-entry-before-sync",
    "purge-entry-after-sync",
    "purge-data-synced",
    "purge-info-before-sync",
    "purge-info-after-sync",
    "purge-done",
)
TRASH = WORK / ".local/share/Trash"
JOURNAL = ROOT / "state/terminal-tree/operations"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def tree_manifest(path):
    """Independent, no-follow snapshot of data, metadata and hard-link topology."""
    entries = {}
    groups = {}
    pending = [path]
    directories = []

    def signature(st):
        return (st.st_dev, st.st_ino, st.st_mode, st.st_size,
                st.st_uid, st.st_gid, st.st_mtime_ns, st.st_ctime_ns)

    while pending:
        p = pending.pop()
        rel = os.fsencode(p.relative_to(path)).hex()
        st = p.lstat()
        sig = signature(st)
        record = dict(mode=st.st_mode, uid=st.st_uid, gid=st.st_gid,
                      mtime=st.st_mtime_ns,
                      attrs={os.fsencode(k).hex(): os.getxattr(p, k, follow_symlinks=False).hex()
                             for k in os.listxattr(p, follow_symlinks=False)})
        if stat.S_ISDIR(st.st_mode):
            directories.append((p, sig))
            pending.extend(p.iterdir())
        elif stat.S_ISLNK(st.st_mode):
            record["target"] = os.fsencode(os.readlink(p)).hex()
        elif stat.S_ISREG(st.st_mode):
            fd = os.open(p, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
            with os.fdopen(fd, "rb") as stream:
                require(signature(os.fstat(stream.fileno())) == sig, "file replaced before read")
                checksum = hashlib.sha256()
                for block in iter(lambda: stream.read(1024 * 1024), b""):
                    checksum.update(block)
                require(signature(os.fstat(stream.fileno())) == sig, "file changed during read")
            record.update(size=st.st_size, hash=checksum.hexdigest())
            groups.setdefault((st.st_dev, st.st_ino), []).append(rel)
        else:
            raise AssertionError("unsupported fixture entry")
        require(signature(p.lstat()) == sig, "entry changed during snapshot")
        entries[rel] = record
    for p, sig in directories:
        require(signature(p.lstat()) == sig, "directory changed during snapshot")
    links = sorted(sorted(group) for group in groups.values() if len(group) > 1)
    return json.dumps([entries, links], sort_keys=True, ensure_ascii=True)


def read_record(path, owner=None):
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "r", encoding="utf-8") as stream:
        st = os.fstat(stream.fileno())
        require(stat.S_ISREG(st.st_mode) and st.st_uid == (os.getuid() if owner is None else owner)
                and st.st_size <= 1024 * 1024, "invalid journal record")
        record = json.loads(stream.read(1024 * 1024 + 1))
        require(isinstance(record, dict), "journal record must be an object")
        return record


def prepare(fixture="file"):
    WORK.mkdir()
    (ROOT / "home").mkdir()
    if fixture == "tree":
        SOURCE.mkdir()
        (SOURCE / "nested").mkdir()
        (SOURCE / "nested" / "empty").mkdir()
        (SOURCE / "large.bin").write_bytes(DATA)
        os.link(SOURCE / "large.bin", SOURCE / "nested" / "hard-link")
        (SOURCE / "nested" / "relative-link").symlink_to("../large.bin")
        (SOURCE / "external-link").symlink_to("../unrelated.txt")
        (SOURCE / "dangling-link").symlink_to("missing")
        raw = os.fsencode(SOURCE) + b"/raw-\xff"
        with open(raw, "wb") as f:
            f.write(b"raw path")
        os.chmod(SOURCE / "large.bin", 0o640)
        os.chmod(SOURCE / "nested", 0o750)
        os.setxattr(SOURCE / "large.bin", "user.tt-test", b"file-attr")
        os.setxattr(SOURCE / "nested", "user.tt-test", b"dir-attr")
        os.setxattr(SOURCE, "user.tt-test", b"root-attr")
        for p in [*SOURCE.rglob("*"), SOURCE]:
            os.utime(p, ns=(1700000000123456789, 1700000000123456789), follow_symlinks=False)
        (ROOT / "baseline.json").write_text(tree_manifest(SOURCE), encoding="ascii")
    else:
        SOURCE.write_bytes(DATA)
    if fixture == "file":
        os.chmod(SOURCE, 0o640)
        os.setxattr(SOURCE, "user.tt-test", b"preserve-xattr")
        os.utime(SOURCE, ns=(1700000000123456789, 1700000000123456789))
    SENTINEL.write_text("do not modify", encoding="utf-8")
    # Make the baseline durable before the tested operation. The journal is
    # intentionally absent so the first-use directory creation is exercised.
    os.sync()


def verify(case, fixture="file"):
    require(SENTINEL.read_text(encoding="utf-8") == "do not modify",
            "unrelated data changed")
    src, dst = SOURCE.exists(), DEST.exists()
    if fixture == "tree":
        baseline = (ROOT / "baseline.json").read_text(encoding="ascii")
        for p in (SOURCE, DEST):
            if p.exists():
                require(tree_manifest(p) == baseline, "published tree differs from durable baseline")
                require(os.path.samefile(p / "large.bin", p / "nested" / "hard-link"), "hard-link topology lost")
                require((p / "external-link").is_symlink() and os.readlink(p / "external-link") == "../unrelated.txt", "external link changed")
                require((p / "dangling-link").is_symlink(), "dangling link lost")
    else:
        if src:
            require(digest(SOURCE) == EXPECTED, "source checksum mismatch")
        if dst:
            require(digest(DEST) == EXPECTED, "published destination checksum mismatch")
    if case.startswith("copy"):
        require(src, "copy lost its source")
        if case in ("copy-partial", "copy-before-publish"):
            require(not dst, "unverified destination published")
        if case in ("copy-after-sync", "copy-done"):
            require(dst, "synced destination was lost")
    else:
        require(src != dst, "move must retain exactly one intact name")
        if case in ("move-after-sync", "move-done"):
            require(dst, "synced move was lost")
    if fixture == "file":
        for p in (SOURCE, DEST):
            if p.exists():
                st = p.stat()
                require(stat.S_IMODE(st.st_mode) == 0o640, "mode mismatch")
                require(st.st_uid == 0 and st.st_gid == 0, "ownership mismatch")
                require(st.st_mtime_ns == 1700000000123456789, "mtime mismatch")
                require(os.getxattr(p, "user.tt-test") == b"preserve-xattr", "xattr mismatch")
    pending = sorted(JOURNAL.glob("*.pending.json"))
    records = [read_record(p) for p in pending]
    done = sorted(JOURNAL.glob("*.done.json"))
    if case.endswith("-done"):
        require(not records and len(done) == 1, "completed journal missing or pending")
        record = read_record(done[0])
        require(not list(WORK.glob(".terminal-tree-copy-*")), "completed copy left staging")
    else:
        require(len(records) == 1 and not done, "pending journal missing or ambiguous")
        record = records[0]
    require(record.get("source") == str(SOURCE), "wrong source in journal")
    require(record.get("destination") == str(DEST), "wrong destination in journal")
    require(record.get("operation") == case.split("-")[0], "wrong journal operation")
    print("TT_PASS " + case + " source=" + str(src) + " destination=" + str(dst)
          + " pending=" + str(len(records)), flush=True)



def personal_entries(path):
    """Exact surviving non-directory data and metadata, without following links."""
    result = {}
    for p in [path, *path.rglob("*")]:
        s = p.lstat()
        record = {
            "mode": s.st_mode, "uid": s.st_uid, "gid": s.st_gid,
            "attrs": {k: os.getxattr(p, k, follow_symlinks=False).hex()
                      for k in os.listxattr(p, follow_symlinks=False)},
        }
        if not stat.S_ISDIR(s.st_mode):
            record["mtime"] = s.st_mtime_ns
            if stat.S_ISLNK(s.st_mode):
                record["target"] = os.readlink(p)
            else:
                require(stat.S_ISREG(s.st_mode), "unexpected special file")
                record["hash"] = digest(p)
        result[str(p.relative_to(path))] = record
    return result


def prepare_personal(case, fixture, first_use=False):
    prepare(fixture)
    # Purge intentionally refuses hard-linked payloads. Use independent files
    # for its recursive fixture, keeping the rest of the tree unchanged.
    if fixture == "tree" and case.startswith("purge-"):
        link = SOURCE / "nested/hard-link"
        link.unlink()
        link.write_bytes(DATA)
        os.chmod(link, 0o640)
    dirs = (TRASH.parent, JOURNAL) if first_use else (
        TRASH, TRASH / "files", TRASH / "info", JOURNAL)
    for p in dirs:
        p.mkdir(parents=True, exist_ok=True)
        p.chmod(0o700)
    # The actual production personal policy must run as a normal user.
    for p in [*WORK.rglob("*"), WORK, JOURNAL, JOURNAL.parent, JOURNAL.parent.parent]:
        os.chown(p, 1000, 1000, follow_symlinks=False)
    if fixture == "tree":
        for p in [*SOURCE.rglob("*"), SOURCE]:
            os.utime(p, ns=(1700000000123456789, 1700000000123456789), follow_symlinks=False)
        (ROOT / "baseline.json").write_text(tree_manifest(SOURCE), encoding="ascii")
    (ROOT / "personal-baseline.json").write_text(
        json.dumps(personal_entries(SOURCE), ensure_ascii=True), encoding="ascii")
    if not case.startswith("trash-"):
        SOURCE.rename(TRASH / "files/source.bin")
        info = TRASH / "info/source.bin.trashinfo"
        info.write_text("[Trash Info]\nPath=" + urllib.parse.quote(str(SOURCE), safe="/")
                        + "\nDeletionDate=2026-01-01T00:00:00\n", encoding="ascii")
        info.chmod(0o600)
        os.chown(info, 1000, 1000)
    # Additional Trash sentinel: purge must not touch other Trash entries.
    if not first_use:
        (TRASH / "files/unrelated").write_text("trash sentinel", encoding="ascii")
        (TRASH / "info/unrelated.trashinfo").write_text("sentinel metadata", encoding="ascii")
    else:
        require(not TRASH.exists(), "first-use fixture already has Trash")
    os.sync()


def verify_personal(case, fixture, marker=None, first_use=False):
    require(SENTINEL.read_text() == "do not modify", "unrelated home data changed")
    if not first_use:
        require((TRASH / "files/unrelated").read_text() == "trash sentinel", "unrelated Trash data changed")
        require((TRASH / "info/unrelated.trashinfo").read_text() == "sentinel metadata", "unrelated Trash metadata changed")
    for directory in (TRASH, TRASH / "files", TRASH / "info"):
        st = directory.lstat()
        require(stat.S_ISDIR(st.st_mode) and stat.S_IMODE(st.st_mode) == 0o700
                and st.st_uid == 1000, "Trash directory not private and owned")
    op = ("native-trash" if case.startswith("trash-") else
          "restore" if case.startswith("restore-") else "permanent-delete")
    pending = list(JOURNAL.glob("*.pending.json"))
    done = list(JOURNAL.glob("*.done.json"))
    completed = case in ("trash-done", "restore-done", "purge-done")
    scoped_restore = bool(marker and marker.startswith("scoped-restore-"))
    records = [(p, read_record(p, 1000)) for p in pending + done]
    expected = {op: "done" if completed else "pending"}
    if scoped_restore and case not in ("restore-journal", "restore-transfer-prepare"):
        expected["move"] = ("pending" if case in (
            "restore-transfer-commit", "restore-move-before-sync", "restore-move-after-sync")
            else "done")
    require(len(records) == len(expected), "incorrect durable journal count")
    actual = {r["operation"]: "done" if p in done else "pending" for p, r in records}
    require(actual == expected, "incorrect durable journal state")
    record = next(r for _, r in records if r["operation"] == op)
    if "move" in expected:
        move = next(r for _, r in records if r["operation"] == "move")
        require(move["source"] == str(TRASH / "files/source.bin")
                and move["destination"] == str(SOURCE) and move["stage"] is None,
                "incorrect nested move journal")
    item = Path(record["destination"]) if op == "native-trash" else TRASH / "files/source.bin"
    info = Path(record["stage"])
    require(item.parent == TRASH / "files" and info == TRASH / "info" / (item.name + ".trashinfo"),
            "journal paths outside expected Trash")
    require(record["source"] == str(SOURCE if op == "native-trash" else item), "wrong source")
    require(record["destination"] == (str(item) if op == "native-trash" else str(SOURCE) if op == "restore" else None), "wrong destination")
    src, dst, meta = SOURCE.exists(), item.exists(), info.exists()
    allowed_files = {item} if first_use else {item, TRASH / "files/unrelated"}
    allowed_info = {info} if first_use else {info, TRASH / "info/unrelated.trashinfo"}
    require(set((TRASH / "files").iterdir()) <= allowed_files, "unexpected Trash entries")
    require(set((TRASH / "info").iterdir()) <= allowed_info, "unexpected Trash metadata")
    if meta:
        raw = info.read_text(encoding="ascii").splitlines()
        paths = [x[5:] for x in raw if x.startswith("Path=")]
        require(raw[0] == "[Trash Info]" and len(paths) == 1 and
                urllib.parse.unquote_to_bytes(paths[0]) == os.fsencode(SOURCE), "invalid surviving Trash metadata")
    baseline = json.loads((ROOT / "personal-baseline.json").read_text(encoding="ascii"))
    if op != "permanent-delete":
        require(src != dst, "exactly one intact payload required")
        payload = SOURCE if src else item
        require(personal_entries(payload) == baseline, "payload or metadata changed")
        if fixture == "tree":
            require(tree_manifest(payload) == (ROOT / "baseline.json").read_text(encoding="ascii"),
                    "full tree or hard-link topology changed")
        if op == "native-trash":
            require(not dst or meta, "trashed payload has no restore metadata")
            if case == "trash-journal":
                require(src and not meta, "mutation before metadata publication")
            if case in ("trash-info-synced", "trash-commit"):
                require(src and meta, "synced metadata missing")
            if case in ("trash-after-sync", "trash-done"):
                require(dst and meta, "synced Trash data missing")
        else:
            require(not dst or meta, "unrestored payload has no restore metadata")
            if case in ("restore-journal", "restore-transfer-prepare", "restore-transfer-commit"):
                require(dst and meta, "restore changed before rename")
            if case in ("restore-after-sync", "restore-move-after-sync", "restore-move-done",
                        "restore-info-before-sync", "restore-info-after-sync", "restore-done"):
                require(src, "synced restored data missing")
            if case in ("restore-journal", "restore-before-sync", "restore-after-sync",
                        "restore-transfer-prepare", "restore-transfer-commit",
                        "restore-move-before-sync", "restore-move-after-sync", "restore-move-done"):
                require(meta, "metadata removed before data sync")
            if case in ("restore-info-after-sync", "restore-done"):
                require(not meta, "synced metadata removal lost")
    else:
        require(not src, "purge recreated original")
        if dst:
            survivors = personal_entries(item)
            require(all(k in baseline and v == baseline[k] for k, v in survivors.items()),
                    "unexpected or corrupted surviving purge entries")
            require(meta, "partial purge lost metadata")
            if case in ("purge-journal", "purge-commit"):
                require(survivors == baseline, "purge changed before deletion checkpoint")
            if case == "purge-entry-after-sync":
                require(len(survivors) < len(baseline), "synced entry removal lost")
        if case in ("purge-journal", "purge-commit"):
            require(dst and meta, "purge changed before deletion")
        if case in ("purge-data-synced", "purge-info-before-sync",
                    "purge-info-after-sync", "purge-done"):
            require(not dst, "synced purge resurrected data")
        if case in ("purge-info-after-sync", "purge-done"):
            require(not meta, "synced metadata removal lost")
        if case in ("purge-journal", "purge-commit", "purge-entry-before-sync",
                    "purge-entry-after-sync", "purge-data-synced"):
            require(meta, "purge metadata removed before data sync")
    print(f"TT_PASS {marker or case} source={src} trash={dst} info={meta} pending={len(pending)}", flush=True)


def archive_entries(fixture):
    entries = {"folder/file.bin": DATA}
    directories = {"folder"}
    if fixture == "tree":
        directories.update(("folder/nested", "empty"))
        entries["folder/nested/second.txt"] = b"second file"
    return directories, entries


def prepare_archive(fixture):
    WORK.mkdir()
    dirs, entries = archive_entries(fixture)
    with tarfile.open(WORK / "archive.tar", "w", format=tarfile.USTAR_FORMAT) as archive:
        for name in sorted(dirs):
            member = tarfile.TarInfo(name + "/")
            member.type = tarfile.DIRTYPE
            archive.addfile(member)
        for name, data in sorted(entries.items()):
            member = tarfile.TarInfo(name)
            member.size = len(data)
            archive.addfile(member, io.BytesIO(data))
    (ROOT / "archive.sha256").write_text(digest(WORK / "archive.tar"))
    SENTINEL.write_text("do not modify")
    os.sync()


def verify_archive(case, fixture):
    require(digest(WORK / "archive.tar") == (ROOT / "archive.sha256").read_text(),
            "archive source changed")
    require(SENTINEL.read_text() == "do not modify", "unrelated data changed")
    published = DEST.exists()
    if case not in ("extract-before-sync", "extract-after-sync", "extract-done"):
        require(not published, "unverified extraction published")
    if case in ("extract-after-sync", "extract-done"):
        require(published, "durable extraction missing")
    if published:
        dirs, entries = archive_entries(fixture)
        require(DEST.is_dir() and not DEST.is_symlink(), "wrong destination type")
        found = {p.relative_to(DEST).as_posix() for p in DEST.rglob("*")}
        require(found == dirs | entries.keys(), "extracted layout differs")
        for name in dirs:
            p = DEST / name
            require(p.is_dir() and not p.is_symlink() and stat.S_IMODE(p.stat().st_mode) == 0o700,
                    "wrong extracted directory")
        for name, data in entries.items():
            p = DEST / name
            require(p.is_file() and not p.is_symlink() and p.read_bytes() == data
                    and stat.S_IMODE(p.stat().st_mode) == 0o600, "extracted payload differs")
    pending = list(JOURNAL.glob("*.pending.json"))
    done = list(JOURNAL.glob("*.done.json"))
    completed = case == "extract-done"
    require(len(pending) == int(not completed) and len(done) == int(completed),
            "extraction journal state mismatch")
    record = read_record((done if completed else pending)[0])
    require(record.get("operation") == "archive-extract" and record.get("destination") == str(DEST),
            "wrong extraction journal")
    if completed:
        require(not list(WORK.glob(".terminal-tree-copy-*")), "completed extraction left staging")
    print("TT_PASS " + case, flush=True)


def prepare_retained():
    WORK.mkdir(mode=0o700)
    JOURNAL.mkdir(parents=True, mode=0o700)
    target = Path("/mnt/target")
    os.chown(target, 1000, 1000)
    target.chmod(0o700)
    SOURCE.write_bytes(DATA)
    SOURCE.chmod(0o600)
    os.utime(SOURCE, ns=(1700000000123456789, 1700000000123456789))
    SENTINEL.write_text("do not modify")
    for p in (WORK, SOURCE, SENTINEL, JOURNAL, JOURNAL.parent, JOURNAL.parent.parent):
        os.chown(p, 1000, 1000)
    (target / "sentinel").write_text("other disk")
    os.sync()


def verify_retained(case):
    target = Path("/mnt/target")
    dst = target / "destination.bin"
    retained = list(WORK.glob(".terminal-tree-copy-*/original"))
    require(SENTINEL.read_text() == "do not modify" and
            (target / "sentinel").read_text() == "other disk", "unrelated data changed")
    require(int(SOURCE.exists()) + len(retained) == 1, "original lost or duplicated")
    if case in ("retained-prepare", "retained-verify", "retained-before-publish", "retained-commit"):
        require(SOURCE.exists(), "original moved too early")
    if case in ("retained-after-sync", "retained-done"):
        require(not SOURCE.exists() and len(retained) == 1, "durable retention missing")
    require(dst.exists() == (case != "retained-prepare"), "published copy state mismatch")
    for p in ([SOURCE] if SOURCE.exists() else retained) + ([dst] if dst.exists() else []):
        st = p.lstat()
        require(stat.S_ISREG(st.st_mode) and digest(p) == EXPECTED
                and stat.S_IMODE(st.st_mode) == 0o600 and st.st_uid == 1000
                and st.st_gid == 1000 and st.st_mtime_ns == 1700000000123456789
                and not os.listxattr(p), "retained/copy data or metadata differs")
    pending = list(JOURNAL.glob("*.pending.json"))
    done = list(JOURNAL.glob("*.done.json"))
    if case == "retained-prepare":
        require(not pending and not done, "journal created before prepare")
    else:
        completed = case == "retained-done"
        require(len(pending) == int(not completed) and len(done) == 1 + int(completed),
                "retained journal state mismatch")
        records = [read_record(p, 1000) for p in pending + done]
        require(sorted(r.get("operation") for r in records) == ["copy", "retained-move"],
                "wrong retained journal operations")
        require(all(r.get("source") == str(SOURCE) and r.get("destination") == str(dst)
                    for r in records), "wrong retained journal paths")
        record = next(r for r in records if r["operation"] == "retained-move")
        if retained:
            require(record.get("stage") == str(retained[0]), "wrong retained evidence path")
    print("TT_PASS " + case, flush=True)


def main():
    args = dict(token.split("=", 1) for token in Path("/proc/cmdline").read_text().split()
                if "=" in token)
    case = args.get("tt_case")
    require(case in CASES + PERSONAL_CASES + ARCHIVE_CASES + RETAINED_CASES + SCOPED_CASES, "invalid case")
    require(args.get("tt_engine") == "rust", "native crash-test engine required")
    fixture = args.get("tt_fixture", "file")
    require(fixture in ("file", "tree"), "invalid fixture")
    if case in ARCHIVE_CASES:
        if args.get("tt_phase") == "verify":
            verify_archive(case, fixture)
            return
        require(args.get("tt_phase") == "execute", "invalid phase")
        prepare_archive(fixture)
        subprocess.run(["/tt/tt-crash-probe", case, fixture], check=True)
        raise RuntimeError("archive probe unexpectedly returned")
    if case in RETAINED_CASES:
        require(fixture == "file", "retained move needs file fixture")
        if args.get("tt_phase") == "verify":
            verify_retained(case)
            return
        require(args.get("tt_phase") == "execute", "invalid phase")
        prepare_retained()
        env = dict(os.environ, HOME=str(WORK), XDG_DATA_HOME=str(WORK / ".local/share"))
        subprocess.run(["/tt/tt-crash-probe", case, fixture], env=env,
                       user=1000, group=1000, extra_groups=[], check=True)
        raise RuntimeError("retained probe unexpectedly returned")
    if case in SCOPED_CASES:
        first = case.startswith("scoped-first-")
        operation = case.removeprefix("scoped-first-" if first else "scoped-")
        if args.get("tt_phase") == "verify":
            verify_personal(operation, fixture, marker=case, first_use=first)
            return
        require(args.get("tt_phase") == "execute", "invalid phase")
        prepare_personal(operation, fixture, first_use=first)
        env = dict(os.environ, HOME=str(WORK), XDG_DATA_HOME=str(TRASH.parent))
        subprocess.run(["/tt/tt-crash-probe", case, fixture], env=env,
                       user=1000, group=1000, extra_groups=[], check=True)
        raise RuntimeError("native scoped Trash probe unexpectedly returned")
    if case in PERSONAL_CASES:
        if args.get("tt_phase") == "execute":
            prepare_personal(case, fixture)
            env = dict(os.environ, HOME=str(WORK), XDG_DATA_HOME=str(TRASH.parent))
            subprocess.run(["/tt/tt-crash-probe", case, fixture], env=env,
                           user=1000, group=1000, extra_groups=[], check=True)
            raise RuntimeError("native personal probe unexpectedly returned")
        if args.get("tt_phase") == "verify":
            verify_personal(case, fixture)
            return
        raise ValueError("invalid phase")
    if args.get("tt_phase") == "execute":
        prepare(fixture)
        subprocess.run(["/tt/tt-crash-probe", case, fixture], check=True)
        raise RuntimeError("native probe unexpectedly returned")
    elif args.get("tt_phase") == "verify":
        verify(case, fixture)
    else:
        raise ValueError("invalid phase")


if __name__ == "__main__":
    try:
        main()
    except BaseException:
        traceback.print_exc()
        print("TT_FAIL guest assertion or runtime error", flush=True)
        raise
