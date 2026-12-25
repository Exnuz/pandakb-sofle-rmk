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
        with mock.patch.object(build, 'tree_gitlinks', side_effect=[{'lib/submodule': 'pinned'}]), mock.patch.object(build, 'index_gitlinks', return_value={'lib/submodule': 'pinned'}), mock.patch.object(build, 'git', return_value=b'different\n'):
            with self.assertRaisesRegex(ValueError, 'pinned gitlink'):
                build.submodules(Path('.'))

    def test_dirty_pinned_submodule_rejected(self):
        with mock.patch.object(build, 'tree_gitlinks', return_value={'lib/submodule': 'pinned'}), mock.patch.object(build, 'index_gitlinks', return_value={'lib/submodule': 'pinned'}), mock.patch.object(build, 'git', side_effect=[b'pinned\n', b' M source.c\n']):
            with self.assertRaisesRegex(ValueError, 'Dirty QMK submodule'):
                build.submodules(Path('.'))

    def test_staged_gitlink_drift_cannot_redefine_the_pinned_parent_tree(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            module, checkout = root / 'module', root / 'checkout'
            for path in (module, checkout):
                path.mkdir()
                subprocess.run(['git', 'init', '-q'], cwd=path, check=True)
                for key, value in (('user.name', 'Test'), ('user.email', 'test@example.com'), ('core.autocrlf', 'false')):
                    subprocess.run(['git', 'config', key, value], cwd=path, check=True)
            commits = []
            for content in ('first', 'second'):
                (module / 'source.c').write_text(content, encoding='utf-8')
                subprocess.run(['git', 'add', '.'], cwd=module, check=True)
                subprocess.run(['git', 'commit', '-qm', content], cwd=module, check=True)
                commits.append(build.git(module, 'rev-parse', 'HEAD').decode().strip())
            subprocess.run(['git', '-c', 'protocol.file.allow=always', 'submodule', 'add', '-q', str(module), 'lib/sub'], cwd=checkout, check=True)
            subprocess.run(['git', 'checkout', '-q', commits[0]], cwd=checkout / 'lib/sub', check=True)
            subprocess.run(['git', 'add', '.'], cwd=checkout, check=True)
            subprocess.run(['git', 'commit', '-qm', 'pinned module'], cwd=checkout, check=True)
            base = build.git(checkout, 'rev-parse', 'HEAD').decode().strip()
            with mock.patch.object(build, 'BASE', base):
                self.assertEqual(build.submodules(checkout), {'lib/sub': commits[0]})
                subprocess.run(['git', 'checkout', '-q', commits[1]], cwd=checkout / 'lib/sub', check=True)
                subprocess.run(['git', 'add', 'lib/sub'], cwd=checkout, check=True)
                # This fools the former status-prefix check: status follows index.
                self.assertTrue(build.git(checkout, 'submodule', 'status').startswith(b' '))
                with self.assertRaisesRegex(ValueError, 'index differs from pinned gitlinks'):
                    build.submodules(checkout)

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


    def test_inherited_make_flags_cannot_override_verified_compiler(self):
        build.check_build_environment({'PATH': 'toolchain', 'PANDA_BUILD_ID': 'caller value will be overridden'})
        for name in ('MAKEFLAGS', 'MFLAGS', 'MAKEOVERRIDES', 'MAKEFILES', 'GNUMAKEFLAGS'):
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, name):
                build.check_build_environment({name: 'CC=unverified-compiler OPT_DEFS=-DUNREVIEWED'})


    def test_archive_ignores_host_autocrlf_for_non_utf8_text(self):
        with tempfile.TemporaryDirectory() as directory:
            repository = Path(directory)
            subprocess.run(['git', 'init', '-q'], cwd=repository, check=True)
            subprocess.run(['git', 'config', 'core.autocrlf', 'false'], cwd=repository, check=True)
            text = b'/* caf\xe9 */\nint value;\n'
            binary = b'binary\0\r\n'
            (repository / '.gitattributes').write_bytes(b'*.c text\n*.bin -text\n')
            (repository / 'source.c').write_bytes(text)
            (repository / 'data.bin').write_bytes(binary)
            subprocess.run(['git', 'add', '.'], cwd=repository, check=True)
            subprocess.run(['git', '-c', 'user.name=Test', '-c', 'user.email=test@example.com', 'commit', '-qm', 'non UTF8 input'], cwd=repository, check=True)
            snapshots = []
            for setting in ('true', 'false'):
                subprocess.run(['git', 'config', 'core.autocrlf', setting], cwd=repository, check=True)
                snapshots.append(build.git_archive(repository, 'HEAD'))
            self.assertEqual(snapshots[0], snapshots[1])
            self.assertEqual(snapshots[0]['source.c'], text)
            self.assertEqual(snapshots[0]['data.bin'], binary)
            self.assertEqual(snapshots[0].modes, snapshots[1].modes)


if __name__ == '__main__':
    unittest.main()
