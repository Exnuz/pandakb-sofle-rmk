#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Run software acceptance without opening HID interfaces or flashing devices."""
from pathlib import Path
import os
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


def main():
    commands = [
        [sys.executable, 'tools/test_build_provenance.py'],
        [sys.executable, 'tools/test_firmware_metrics.py'],
        [sys.executable, 'tools/test_package_candidates.py'],
        [sys.executable, 'rp2040/test_build.py'],
        [sys.executable, 'tools/test_dfu.py'],
        [sys.executable, 'tools/colors/tests/test_server.py'],
        ['cargo', '+1.99.1', 'test', '--locked', '--manifest-path', 'firmware/tests/Cargo.toml', '--tests'],
        ['cargo', '+1.99.1', 'test', '--locked', '--manifest-path', 'firmware/tests/Cargo.toml', '--features', 'fast-wire', '--test', 'wire'],
        ['cargo', '+1.99.1', 'run', '--locked', '--manifest-path', 'firmware/tests/Cargo.toml', '--bin', 'verify'],
        ['node', '--test', *[str(p.relative_to(ROOT)) for p in sorted((ROOT / 'tools/colors/tests').glob('*.test.mjs'))]],
    ]
    if os.environ.get('COLORS_BROWSER_TEST') == '1':
        commands.append(['node', 'tools/colors/tests/browser.cjs'])
    for command in commands:
        print('Running: ' + ' '.join(command), flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
    vectors = subprocess.check_output([
        'cargo', '+1.99.1', 'run', '--locked', '--manifest-path', 'firmware/tests/Cargo.toml',
        '--bin', 'verify', '--', '--rgb-vectors',
    ], cwd=ROOT)
    subprocess.run(['node', 'tools/check_rgb_vectors.mjs'], cwd=ROOT, input=vectors, check=True)
    print('Software checks passed. Hardware and browser/HID acceptance are separate.')


if __name__ == '__main__':
    main()
