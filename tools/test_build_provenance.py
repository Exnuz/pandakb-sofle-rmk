#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Regression tests for stale ELF source attribution during package-only runs."""
import hashlib
from pathlib import Path
import tempfile
import unittest

from build_firmware import (check_provenance, source_hash, source_hash_bytes, source_files,
    exclusive_lock, approved_source_snapshot, publish_directory, recover_publication,
    verify_publication, make_uf2, validate_artifacts, RELEASE, EXPECTED_ROLES, sha, release_environment, select_compiler, REVIEWED_STABLE_IDENTITY)
from package_release import zip_bytes, verify_zip
import subprocess
import json
from unittest import mock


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


    def test_target_named_parent_does_not_hide_sources(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory) / 'target/project'
            (root / 'firmware').mkdir(parents=True)
            before = source_hash(root)
            (root / 'firmware/main.rs').write_bytes(b'fn main() {}')
            self.assertNotEqual(before, source_hash(root))

    def test_git_lf_hash_matches_crlf_checkout(self):
        self.assertEqual(source_hash_bytes({'firmware/a.rs': b'a\r\nb\r\n'}),
                         source_hash_bytes({'firmware/a.rs': b'a\nb\n'}))
        self.assertNotEqual(source_hash_bytes({'firmware/a.bin': b'a\0\r\n'}),
                            source_hash_bytes({'firmware/a.bin': b'a\0\n'}))

    def test_approved_commit_excludes_untracked_and_rejects_dirty(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(['git', 'init', '-q', str(root)], check=True)
            (root / 'firmware').mkdir()
            (root / 'firmware/main.rs').write_text('first')
            subprocess.run(['git', 'add', '.'], cwd=root, check=True)
            subprocess.run(['git', '-c', 'user.name=Test', '-c', 'user.email=test@example.com', 'commit', '-qm', 'test'], cwd=root, check=True)
            (root / '.env').write_text('secret')
            commit, files = approved_source_snapshot(root)
            self.assertEqual(len(commit), 40)
            self.assertEqual(set(files), {'firmware/main.rs'})
            (root / 'firmware/main.rs').write_text('dirty')
            with self.assertRaisesRegex(ValueError, 'Tracked files differ'):
                approved_source_snapshot(root)

    def test_lock_excludes_another_writer(self):
        with tempfile.TemporaryDirectory() as directory:
            lock = Path(directory) / '.lock'
            with exclusive_lock(lock):
                with self.assertRaisesRegex(RuntimeError, 'Another build'):
                    with exclusive_lock(lock):
                        pass
            self.assertFalse(lock.exists())

    def test_publication_marker_and_previous_generation(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            destination = root / 'release'
            for version in (b'old', b'new'):
                stage = root / ('.release.stage-' + version.decode())
                stage.mkdir()
                (stage / 'output.zip').write_bytes(version)
                publish_directory(stage, destination)
                verify_publication(destination)
            self.assertEqual((destination / 'output.zip').read_bytes(), b'new')
            backups = list(root.glob('.release.backup-*'))
            self.assertEqual(len(backups), 1)
            self.assertEqual((backups[0] / 'output.zip').read_bytes(), b'old')
            (destination / 'output.zip').write_bytes(b'corrupted')
            with self.assertRaisesRegex(ValueError, 'checksum'):
                verify_publication(destination)

    def test_interrupted_rename_restores_previous_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            destination, backup, stage = root / 'release', root / '.release.backup-token', root / '.release.stage-token'
            backup.mkdir()
            (backup / 'file').write_bytes(b'previous')
            stage.mkdir()
            (root / '.release.transaction.json').write_text(json.dumps({'token': 'token', 'backup': str(backup), 'stage': str(stage)}))
            recover_publication(destination)
            self.assertEqual((destination / 'file').read_bytes(), b'previous')
            self.assertFalse((root / '.release.transaction.json').exists())

    def test_exact_three_roles_rejects_stale_fourth_image(self):
        data = make_uf2({0x1000: 1})
        files = {f'PandaKB_Sofle_{role}_{RELEASE}.uf2': data for role in EXPECTED_ROLES}
        artifacts = [{'file': name, 'sha256': sha(data), 'bytes': len(data)} for name in files]
        manifest = {'roles': list(EXPECTED_ROLES), 'artifacts': artifacts}
        validate_artifacts(manifest, files)
        manifest['artifacts'] = artifacts + [artifacts[0]]
        with self.assertRaisesRegex(ValueError, 'exactly'):
            validate_artifacts(manifest, files)

    def test_stats_journal_is_outside_every_uf2(self):
        from build_firmware import APP_START, APP_END
        self.assertEqual(APP_START + 876 * 1024, APP_END)
        self.assertEqual(APP_END + 4 * 4096, 0xE0000)
        files = {f'PandaKB_Sofle_{role}_{RELEASE}.uf2': make_uf2({APP_START: 1, APP_END: 7})
                 for role in EXPECTED_ROLES}
        artifacts = [{'file': name, 'sha256': sha(data), 'bytes': len(data)} for name, data in files.items()]
        with self.assertRaisesRegex(ValueError, 'address'):
            validate_artifacts({'roles': list(EXPECTED_ROLES), 'artifacts': artifacts}, files)

    def test_custom_keycode_order_preserves_existing_layouts(self):
        keys = json.loads((Path(__file__).resolve().parents[1] / 'firmware/vial.json').read_text(encoding='utf-8'))['customKeycodes']
        self.assertEqual(len(keys), 35)
        self.assertEqual(keys[34]['name'], 'OLED Next')
        self.assertEqual([keys[i]['name'] for i in [0, 8, 16, 26, 30, 31, 32, 33]],
                         ['BT1', 'Dongle', 'Menu', 'Reserved 26', 'Profile +', 'Profile -', 'Stat Next', 'Stat Prev'])

    def test_zip_uses_captured_bytes_and_checks_contents(self):
        files = {'source/file.txt': b'captured'}
        data = zip_bytes(files)
        self.assertEqual(data, zip_bytes(files))
        verify_zip(data, files)
        with self.assertRaisesRegex(ValueError, 'content mismatch'):
            verify_zip(data, {'source/file.txt': b'changed'})
        with self.assertRaisesRegex(ValueError, 'Unsafe'):
            zip_bytes({'../secret': b'no'})


    def test_release_environment_rejects_hidden_profile_and_tool_overrides(self):
        for name in ('CARGO_PROFILE_RELEASE_OPT_LEVEL', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_TARGET_THUMBV7EM_NONE_EABIHF_LINKER', 'RUSTC_WRAPPER', 'KEYBOARD_TOML_PATH'):
            with self.subTest(name=name), self.assertRaisesRegex(RuntimeError, name):
                release_environment({name: 'override'})
        env = release_environment({'PATH': 'path', 'CARGO_TARGET_DIR': 'build', 'DEFMT_LOG': 'trace', 'DEFMT_RTT_BUFFER_SIZE': '4096'})
        self.assertEqual(env['DEFMT_LOG'], 'off')
        self.assertEqual(env['DEFMT_RTT_BUFFER_SIZE'], '128')
        self.assertEqual(env['RUSTC_WRAPPER'], '')
        self.assertEqual(env['RUSTC_WORKSPACE_WRAPPER'], '')
        self.assertEqual(env['CARGO_TARGET_DIR'], 'build')

    def test_stable_alias_is_only_accepted_for_reviewed_full_identity(self):
        outputs = ['stable-x86_64-pc-windows-gnu (default)\n', 'compiler', 'cargo', REVIEWED_STABLE_IDENTITY]
        with mock.patch('build_firmware.shutil.which', return_value='rustup'), mock.patch('build_firmware.subprocess.check_output', side_effect=outputs):
            env, compiler, cargo, identity, selection, toolchain = select_compiler(Path('.'), {'PATH': ''})
            self.assertEqual(selection, 'reviewed-stable-alias')
            self.assertEqual(env['RUSTC'], compiler)
            self.assertEqual(env['RUSTUP_TOOLCHAIN'], toolchain)
        for bad in (REVIEWED_STABLE_IDENTITY.replace('release: 1.99.1', 'release: 1.99.2'), REVIEWED_STABLE_IDENTITY.replace('LLVM version: 23.1.1', 'LLVM version: other')):
            with self.subTest(identity=bad), mock.patch('build_firmware.shutil.which', return_value='rustup'), mock.patch('build_firmware.subprocess.check_output', side_effect=outputs[:-1] + [bad]), self.assertRaises(RuntimeError):
                select_compiler(Path('.'), {'PATH': ''})


if __name__ == '__main__':
    unittest.main()
