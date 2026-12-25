#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Package the reviewed nRF binary release together with its exact license bundle."""
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile

from build_firmware import ROOT, RELEASE, source_hash


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    images = ROOT / 'build/uf2'
    manifest = json.loads((images / 'manifest.json').read_text(encoding='utf-8'))
    inventory = ROOT / 'build/license-inventory.json'
    notices = ROOT / 'build/THIRD-PARTY-LICENSES.zip'
    report = json.loads(inventory.read_text(encoding='utf-8'))
    if manifest['release'] != RELEASE or manifest['source_tree_sha256'] != source_hash(ROOT):
        raise SystemExit('Release/source mismatch. Build the current sources first.')
    if sha(inventory) != manifest['license_inventory_sha256'] or sha(notices) != manifest['notice_bundle_sha256']:
        raise SystemExit('License bundle differs from the verified build.')
    if sha(ROOT / 'LICENSE') != report['root_license_sha256'] or report['packages_without_license_evidence']:
        raise SystemExit('Root license changed or dependency evidence is incomplete.')
    files = {'manifest.json': images / 'manifest.json', 'license-inventory.json': inventory,
             'THIRD-PARTY-LICENSES.zip': notices}
    for artifact in manifest['artifacts']:
        path = images / artifact['file']
        if sha(path) != artifact['sha256']:
            raise SystemExit(f'Firmware checksum mismatch: {path.name}')
        files[path.name] = path
    for name in ['LICENSE', 'LICENSE-SCOPE.md', 'BINARY-LICENSE.txt', 'THIRD_PARTY_NOTICES.md',
                 'licenses/NORDIC-5-Clause.txt', 'licenses/MPSL-ATTRIBUTION.txt',
                 'docs/RECOVERY_EN.md', 'docs/RECOVERY_RU.md', 'docs/HARDWARE.md', 'docs/LICENSING.md']:
        files[name] = ROOT / name
    label = RELEASE.replace('UI_RC', 'UI-RC').replace('_', '.')
    out = ROOT / 'build/release'
    out.mkdir(parents=True, exist_ok=True)
    binary = out / f'PandaKB-NRF-{label}-firmware.zip'
    checksums = ''.join(f'{sha(path)}  {name}\n' for name, path in sorted(files.items()))
    with zipfile.ZipFile(binary, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name, path in sorted(files.items()):
            archive.write(path, name)
        archive.writestr('SHA256SUMS', checksums)
    names = subprocess.check_output(['git', 'ls-files', '-c', '-o', '--exclude-standard'], cwd=ROOT, text=True).splitlines()
    source = out / f'PandaKB-NRF-{label}-source.zip'
    with zipfile.ZipFile(source, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name in sorted(set(names)):
            path = ROOT / name
            if path.is_file() and name != 'docs/oled-preview.png':
                archive.write(path, name)
    for path in (binary, source):
        with zipfile.ZipFile(path) as archive:
            if archive.testzip() is not None:
                raise SystemExit(f'Corrupt archive: {path}')
    (out / 'SHA256SUMS').write_text(''.join(f'{sha(p)}  {p.name}\n' for p in (binary, source)), encoding='ascii')
    print(binary)
    print(source)


if __name__ == '__main__':
    main()
