#!/usr/bin/env python3
"""Host-only tests of the independent crash oracle; no VM or real journal writes."""
import json
import os
from pathlib import Path
import tempfile
import unittest

from guest import read_record, tree_manifest


class OracleTests(unittest.TestCase):
    def test_tree_metadata_content_and_hard_links(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            source = root / "source"
            source.mkdir()
            original = source / "original"
            original.write_bytes(b"fixture")
            hard = source / "hard"
            os.link(original, hard)
            (source / "dangling").symlink_to("absent")
            os.setxattr(original, "user.tt-oracle", b"one")
            baseline = tree_manifest(source)
            self.assertEqual(baseline, tree_manifest(source))
            entries, links = json.loads(baseline)
            self.assertEqual(len(entries), 4)
            self.assertEqual(len(links), 1)
            self.assertEqual(len(links[0]), 2)
            original.write_bytes(b"changed")
            self.assertNotEqual(baseline, tree_manifest(source))
            original.write_bytes(b"fixture")
            original.chmod(0o600)
            self.assertNotEqual(baseline, tree_manifest(source))
            hard.unlink()
            hard.write_bytes(b"fixture")
            self.assertEqual(json.loads(tree_manifest(source))[1], [])

    def test_record_type_and_symlink_rejected(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            record = root / "record.json"
            record.write_text('{"operation":"copy"}')
            self.assertEqual(read_record(record)["operation"], "copy")
            record.write_text("[]")
            with self.assertRaises(AssertionError):
                read_record(record)
            link = root / "link"
            link.symlink_to(record)
            with self.assertRaises(OSError):
                read_record(link)


if __name__ == "__main__":
    unittest.main()
