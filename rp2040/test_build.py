# SPDX-License-Identifier: MIT
"""Targeted provenance tests; no firmware compilation or hardware access."""
from contextlib import contextmanager
import io
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unittest import mock
import zipfile

import build


@contextmanager
def example_checkout():
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        checkout, recipe = root / 'checkout', root / 'recipe'
        checkout.mkdir()
        recipe.mkdir()
        subprocess.run(['git', 'init', '-q'], cwd=checkout, check=True)
        subprocess.run(['git', 'config', 'core.autocrlf', 'false'], cwd=checkout, check=True)
        (checkout / 'core.txt').write_bytes(b'original\n')
        subprocess.run(['git', 'add', '.'], cwd=checkout, check=True)
        subprocess.run(['git', '-c', 'user.name=Test', '-c', 'user.email=test@example.com', 'commit', '-qm', 'base'], cwd=checkout, check=True)
        base = build.git(checkout, 'rev-parse', 'HEAD').decode().strip()
        (checkout / 'core.txt').write_bytes(b'patched\n')
        patch = build.git(checkout, 'diff', '--binary')
        (recipe / 'patches').mkdir()
        (recipe / 'patches/vial-core-build.patch').write_bytes(patch)
        for name in ('build.py', 'release_io.py'):
            (recipe / name).write_bytes(b'recipe')
        for folder in build.OVERLAYS:
            for parent in (recipe, checkout):
                path = parent / folder / 'source.c'
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_bytes(b'overlay\n')
        with mock.patch.object(build, 'ROOT', recipe), mock.patch.object(build, 'BASE', base):
            yield checkout, recipe


class QmkProvenanceTests(unittest.TestCase):
    def test_patched_core_is_reconstructed_from_base(self):
        with example_checkout() as (checkout, recipe):
            provenance = build.describe_checkout(checkout)
            self.assertEqual(provenance['patched_core_sha256'], {'core.txt': build.sha(b'patched\n')})
            (checkout / 'core.txt').write_bytes(b'additional unreviewed patch\n')
            with self.assertRaisesRegex(ValueError, 'patched core differs'):
                build.describe_checkout(checkout)

    def test_dirty_other_tracked_core_is_rejected(self):
        with example_checkout() as (checkout, recipe):
            # Restoring the patch is also a provenance mismatch, even with HEAD unchanged.
            (checkout / 'core.txt').write_bytes(b'original\n')
            with self.assertRaisesRegex(ValueError, 'core changes differ'):
                build.describe_checkout(checkout)

    def test_extra_overlay_is_rejected(self):
        with example_checkout() as (checkout, recipe):
            (checkout / build.OVERLAYS[0] / 'unexpected.c').write_bytes(b'extra')
            with self.assertRaisesRegex(ValueError, 'extra files'):
                build.describe_checkout(checkout)

    def test_untracked_file_cannot_enter_source_snapshot(self):
        with example_checkout() as (checkout, recipe):
            (checkout / '.env').write_bytes(b'secret')
            provenance = build.describe_checkout(checkout)
            files = build.source_snapshot(checkout, provenance)
            self.assertNotIn('.env', files)
            self.assertEqual(files['core.txt'], b'patched\n')
            self.assertIn(build.OVERLAYS[0] + '/source.c', files)

    def test_submodule_commit_mismatch_rejected(self):
        with mock.patch.object(build, 'git', return_value=b'+abcdef lib/submodule (heads/test)\n'):
            with self.assertRaisesRegex(ValueError, 'pinned gitlink'):
                build.submodules(Path('.'))

    def test_dirty_pinned_submodule_rejected(self):
        with mock.patch.object(build, 'git', side_effect=[b' abcdef lib/submodule (heads/test)\n', b' M source.c\n']):
            with self.assertRaisesRegex(ValueError, 'Dirty QMK submodule'):
                build.submodules(Path('.'))

    def test_uf2_storage_boundary_is_preserved(self):
        def block(address):
            return struct.pack('<8I', 0x0A324655, 0x9E5D5157, 0x2000, address, 256, 0, 1, 0xE48BFF56) + bytes(476) + struct.pack('<I', 0x0AB16F30)
        build.validate_uf2(block(0x10000000))
        with self.assertRaisesRegex(SystemExit, 'overlaps storage'):
            build.validate_uf2(block(0x101F6000))


    def test_exact_reviewed_compiler_version_is_required(self):
        identity = 'arm-none-eabi-gcc (MSYS2) 12.2.0'
        with mock.patch.object(build.subprocess, 'check_output', side_effect=[identity + '\n', '12.2.0\n']):
            self.assertEqual(build.check_compiler('gcc'), (identity, '12.2.0'))
        for version in ('12.2.1', '12.3.0', '13.2.0'):
            with self.subTest(version=version), mock.patch.object(build.subprocess, 'check_output', side_effect=[identity + '\n', version + '\n']), self.assertRaisesRegex(SystemExit, 'ARM GCC 12.2.0'):
                build.check_compiler('gcc')


if __name__ == '__main__':
    unittest.main()
