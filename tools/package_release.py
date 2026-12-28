#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Package an approved committed nRF source snapshot and its verified binaries."""
import argparse
import io
import json
from pathlib import Path
import tempfile
import zipfile

from build_firmware import (ROOT, RELEASE, source_hash, source_hash_bytes, sha,
    exclusive_lock, approved_source_snapshot, recover_publication,
    publish_directory, atomic_write, validate_artifacts, verify_publication, files_digest, licensing_files)


def zip_bytes(files):
    """Deterministic archive of already captured bytes; never reopens inputs."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name, data in sorted(files.items()):
            if name.startswith('/') or '\\' in name or any(part in ('..', '') for part in name.split('/')):
                raise ValueError(f'Unsafe archive name: {name}')
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, data)
    result = buffer.getvalue()
    verify_zip(result, files)
    return result


def verify_zip(data, expected):
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        names = archive.namelist()
        if len(names) != len(set(names)) or set(names) != set(expected) or archive.testzip():
            raise ValueError('Archive file list/CRC mismatch')
        if any(archive.read(name) != content for name, content in expected.items()):
            raise ValueError('Archive content mismatch')


def binary_snapshot(root, manifest, approved):
    if files_digest(licensing_files(approved)) != manifest.get('licensing_inputs_sha256'):
        raise ValueError('Licensing inputs differ from approved committed sources.')
    inventory = (root / 'build/license-inventory.json').read_bytes()
    notices = (root / 'build/THIRD-PARTY-LICENSES.zip').read_bytes()
    report = json.loads(inventory)
    if sha(inventory) != manifest['license_inventory_sha256'] or sha(notices) != manifest['notice_bundle_sha256']:
        raise ValueError('License bundle differs from the verified build.')
    if sha(approved['LICENSE']) != report['root_license_sha256'] or report['packages_without_license_evidence']:
        raise ValueError('Root license changed or dependency evidence is incomplete.')
    with zipfile.ZipFile(io.BytesIO(notices)) as archive:
        if archive.testzip():
            raise ValueError('Corrupt third-party notice archive')
    files = {'license-inventory.json': inventory, 'THIRD-PARTY-LICENSES.zip': notices}
    for artifact in manifest['artifacts']:
        name = artifact['file']
        # Never allow manifest-controlled paths to escape the output directory.
        if Path(name).name != name or '/' in name or '\\' in name:
            raise ValueError('Unsafe firmware filename')
        files[name] = (root / 'build/uf2' / name).read_bytes()
    validate_artifacts(manifest, files)
    for name in ['LICENSE', 'LICENSE-SCOPE.md', 'BINARY-LICENSE.txt', 'THIRD_PARTY_NOTICES.md',
                 'ACKNOWLEDGEMENTS.md', 'docs/COMPONENT-PROVENANCE.md', 'docs/MIGRATION.md',
                 'README.md', 'README.ru.md', 'CHANGELOG.md', 'docs/RC9_58.md','docs/RC9_58_RU.md','docs/RC9_57.md','docs/RC9_57_RU.md','docs/RC9_53.md','docs/RC9_53_RU.md','docs/RC9_49.md','docs/RC9_49_RU.md','docs/RC9_44.md','docs/RC9_44_RU.md','docs/RC9_43.md','docs/RC9_43_RU.md','docs/RC9_42.md','docs/RC9_42_RU.md','docs/RC9_41.md','docs/RC9_41_RU.md','docs/RC9_40.md','docs/RC9_40_RU.md','docs/RC9_39.md','docs/RC9_39_RU.md','docs/RC9_38.md','docs/RC9_38_RU.md','docs/RC9_37.md','docs/RC9_37_RU.md','docs/RC9_31.md','docs/RC9_31_RU.md','docs/RC9_26.md','docs/RC9_26_RU.md','docs/RC9_20.md','docs/RC9_20_RU.md','docs/RC9_14.md','docs/RC9_14_RU.md','docs/RC9_13.md','docs/RC9_13_RU.md','docs/RC9_9.md','docs/RC9_9_RU.md','docs/RC9_7.md', 'docs/RC9_7_RU.md', 'docs/LOCAL_RC8_8_RU.md', 'docs/RC9_5.md', 'docs/RC9_5_RU.md', 'docs/RC9_5_AUDIT.md',
                 'docs/SOFTWARE_AUDIT_RC8_4.md', 'docs/RECOVERY_EN.md', 'docs/RECOVERY_RU.md',
                 'docs/HARDWARE.md', 'docs/LICENSING.md', 'docs/rc95-preview.png']:
        files[name] = approved[name]
    for name, data in approved.items():
        if name.startswith('licenses/'):
            files[name] = data
    return files


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source-ref', default='HEAD', help='reviewed, committed source revision (default HEAD)')
    args = parser.parse_args()
    with exclusive_lock(ROOT / 'build/.firmware-release.lock'):
        images, out = ROOT / 'build/uf2', ROOT / 'build/release'
        recover_publication(images)
        recover_publication(out)
        # New builds always carry the transaction marker. Legacy files must be rebuilt.
        verify_publication(images)
        commit, approved = approved_source_snapshot(ROOT, args.source_ref)
        manifest_bytes = (images / 'manifest.json').read_bytes()
        manifest = json.loads(manifest_bytes)
        source = source_hash_bytes(approved)
        if manifest['release'] != RELEASE or manifest.get('source_hash_format') != 'git-lf-v2' or manifest['source_tree_sha256'] != source or source_hash(ROOT) != source:
            raise ValueError('Release/source mismatch. Build the approved committed sources first.')
        files = binary_snapshot(ROOT, manifest, approved)
        commit_bytes = (commit + '\n').encode('ascii')
        files['manifest.json'] = manifest_bytes
        files['source-commit.txt'] = commit_bytes
        files['SHA256SUMS'] = ''.join(f'{sha(data)}  {name}\n' for name, data in sorted(files.items())).encode('utf-8')
        source_files = {name: data for name, data in approved.items() if name != 'docs/oled-preview.png'}
        if 'source-commit.txt' in source_files:
            raise ValueError('Reserved source-commit.txt conflicts with approved source tree')
        source_files['source-commit.txt'] = commit_bytes
        label = RELEASE.replace('UI_RC', 'UI-RC').replace('_', '.')
        archives = {f'PandaKB-NRF-{label}-firmware.zip': zip_bytes(files),
                    f'PandaKB-NRF-{label}-source.zip': zip_bytes(source_files)}
        # Validate what users receive through the same manifest, not just ZIP CRC.
        with zipfile.ZipFile(io.BytesIO(next(data for name, data in archives.items() if name.endswith('-firmware.zip')))) as archive:
            validate_artifacts(json.loads(archive.read('manifest.json')), {name: archive.read(name) for name in archive.namelist()})
        archives['SHA256SUMS'] = ''.join(f'{sha(data)}  {name}\n' for name, data in sorted(archives.items())).encode('ascii')
        out.parent.mkdir(parents=True, exist_ok=True)
        stage = Path(tempfile.mkdtemp(prefix=f'.{out.name}.stage-', dir=out.parent))
        for name, data in archives.items():
            atomic_write(stage / name, data)
        # Revalidate captured sources and input generation immediately before publish.
        if source_hash(ROOT) != source:
            raise ValueError('Source changed during packaging; staged output not published.')
        verify_publication(images)
        if (images / 'manifest.json').read_bytes() != manifest_bytes:
            raise ValueError('Firmware generation changed during packaging.')
        publish_directory(stage, out)
        for name in archives:
            if name.endswith('.zip'):
                print(out / name)


if __name__ == '__main__':
    main()
