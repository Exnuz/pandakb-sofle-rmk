# SPDX-License-Identifier: MIT
import io
import zipfile
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import package_candidates as package


class CandidateTests(unittest.TestCase):
    def test_committed_subtrees_are_explicit_allowlists(self):
        files = {'tools/colors/web/app.mjs': b'public', 'rp2040/build.py': b'build', '.env': b'secret', 'other/tools/colors/private': b'private'}
        self.assertEqual(package.approved_subtree(files, 'tools/colors'), {'web/app.mjs': b'public'})
        self.assertEqual(package.approved_subtree(files, 'rp2040'), {'build.py': b'build'})
        with self.assertRaisesRegex(ValueError, 'Integrate and commit'):
            package.approved_subtree(files, 'missing')

    def test_firmware_generation_without_commit_marker_is_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / 'build/uf2').mkdir(parents=True)
            (root / 'build/uf2/manifest.json').write_text('{}')
            with self.assertRaises(FileNotFoundError):
                package.firmware_snapshot(root)


    def test_rp2040_binary_includes_real_root_license_recovery_names(self):
        required = ('LICENSE-QMK', 'LICENSE-TOOLS', 'HARDWARE.md', 'RECOVERY_EN.md', 'RECOVERY_RU.md')
        recipe = {name: name.encode() for name in (*required, 'README.md', 'docs/notice.md', 'build.py')}
        notices = package.binary_notice_files(recipe)
        self.assertTrue(set(required).issubset(notices))
        self.assertNotIn('build.py', notices)
        self.assertIn('docs/notice.md', notices)
        del recipe['RECOVERY_RU.md']
        with self.assertRaisesRegex(ValueError, 'missing licence/hardware/recovery'):
            package.binary_notice_files(recipe)


    def test_complete_source_zip_declares_unix_and_preserves_executable_bits(self):
        files = package.qmk.SourceSnapshot()
        files['util/build.sh'] = b'#!/bin/sh\n'
        files.modes['util/build.sh'] = 0o100755
        files['pandakb-source-recipe/README.md'] = b'new metadata uses regular default mode'
        data = package.candidate_zip(files)
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            info = archive.getinfo('util/build.sh')
            self.assertEqual(info.create_system, 3)
            self.assertEqual(info.external_attr >> 16, 0o100755)
            self.assertEqual(archive.getinfo('pandakb-source-recipe/README.md').external_attr >> 16, 0o100644)
        plain = package.candidate_zip({'README.md': b'documentation'})
        with zipfile.ZipFile(io.BytesIO(plain)) as archive:
            self.assertEqual(archive.getinfo('README.md').create_system, 3)


if __name__ == '__main__':
    unittest.main()
