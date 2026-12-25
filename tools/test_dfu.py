# SPDX-License-Identifier: MIT
"""Mount detection checks without accessing a HID interface or resetting a board."""
import importlib.util
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('dfu', Path(__file__).parent / 'NRF-DFU/enter_dfu.py')
dfu = importlib.util.module_from_spec(spec)
spec.loader.exec_module(dfu)


class MountDetection(unittest.TestCase):
    def test_linux_mount_escapes(self):
        with patch.object(dfu.sys, 'platform', 'linux'), patch.object(Path, 'read_text',
                return_value='/dev/sdb /media/user/nice\\040nano vfat rw 0 0\ninvalid'):
            self.assertEqual(dfu.posix_mounts(), [Path('/media/user/nice nano')])

    def test_macos_volumes(self):
        with patch.object(dfu.sys, 'platform', 'darwin'), patch.object(Path, 'iterdir',
                return_value=iter([Path('/Volumes/NICENANO')])):
            self.assertEqual(dfu.posix_mounts(), [Path('/Volumes/NICENANO')])

    def test_detect_only_nrf_volume(self):
        with tempfile.TemporaryDirectory() as folder:
            nrf, other = Path(folder) / 'nrf', Path(folder) / 'other'
            nrf.mkdir(); other.mkdir()
            (nrf / 'INFO_UF2.TXT').write_text('Model: nice!nano nRF52840')
            (other / 'INFO_UF2.TXT').write_text('RP2040')
            with patch.object(dfu.sys, 'platform', 'linux'), patch.object(dfu, 'posix_mounts',
                    return_value=[nrf, other]):
                self.assertEqual(set(dfu.boot_drives()), {str(nrf)})


if __name__ == '__main__':
    unittest.main()
