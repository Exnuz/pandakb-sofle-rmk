#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Regression tests for stale ELF source attribution during package-only runs."""
import hashlib
from pathlib import Path
import tempfile
import unittest

from build_firmware import check_provenance, source_hash


class ProvenanceTests(unittest.TestCase):
    def test_source_and_elf_changes_require_build(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'firmware').mkdir()
            source = root / 'firmware/main.rs'
            source.write_text('first', encoding='utf-8')
            image = root / 'left'
            image.write_bytes(b'elf')
            images = {'left': image}
            stamp = {'source_tree_sha256': source_hash(root), 'compiler': 'compiler',
                     'elf_sha256': {'left': hashlib.sha256(image.read_bytes()).hexdigest()}}
            check_provenance(stamp, source_hash(root), 'compiler', images)
            source.write_text('changed', encoding='utf-8')
            with self.assertRaisesRegex(ValueError, 'sources/compiler'):
                check_provenance(stamp, source_hash(root), 'compiler', images)
            source.write_text('first', encoding='utf-8')
            with self.assertRaisesRegex(ValueError, 'sources/compiler'):
                check_provenance(stamp, source_hash(root), 'new compiler', images)
            image.write_bytes(b'changed elf')
            with self.assertRaisesRegex(ValueError, 'ELF changed'):
                check_provenance(stamp, source_hash(root), 'compiler', images)

    def test_generated_files_do_not_change_source_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'firmware/target').mkdir(parents=True)
            baseline = source_hash(root)
            (root / 'firmware/target/generated.rs').write_text('generated')
            (root / 'firmware/left.hex').write_text('hex')
            self.assertEqual(source_hash(root), baseline)
            (root / 'firmware/Cargo.lock').write_text('lock')
            self.assertNotEqual(source_hash(root), baseline)


if __name__ == '__main__':
    unittest.main()
