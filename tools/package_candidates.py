#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Package committed review candidates separately, without publishing or flashing.

The nRF repository is the approved source authority. Its tools/colors and rp2040
subtrees are allowlisted explicitly; arbitrary sibling/untracked files are never
added. Complete QMK corresponding sources are optional only for local review.
"""
import argparse
from contextlib import ExitStack
import importlib.util
import io
import zipfile
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / 'build/candidates'
RMK = ROOT
QMK = ROOT / 'rp2040'
sys.path.insert(0, str(RMK / 'tools'))
from build_firmware import (approved_source_snapshot, exclusive_lock, recover_publication,
    verify_publication, publish_directory, atomic_write, files_digest, sha, RELEASE, source_hash_bytes, validate_artifacts)
from package_release import zip_bytes, verify_zip
sys.path.insert(0, str(QMK))
spec = importlib.util.spec_from_file_location('qmk_recipe', QMK / 'build.py')
qmk = importlib.util.module_from_spec(spec)
spec.loader.exec_module(qmk)


def approved_subtree(approved, prefix):
    prefix = prefix.rstrip('/') + '/'
    files = {name[len(prefix):]: data for name, data in approved.items() if name.startswith(prefix)}
    if not files:
        raise ValueError(f'Approved source commit has no {prefix} subtree. Integrate and commit it first.')
    return files


def firmware_snapshot(root):
    directory = root / 'build/uf2'
    recover_publication(directory)
    verify_publication(directory)
    raw = (directory / 'manifest.json').read_bytes()
    manifest = json.loads(raw)
    files = {'manifest.json': raw}
    for item in manifest['artifacts']:
        name = item['file']
        if Path(name).name != name or '/' in name or '\\' in name:
            raise ValueError('Unsafe firmware filename')
        if name in files:
            raise ValueError('Duplicate firmware artifact')
        data = (directory / name).read_bytes()
        if sha(data) != item['sha256'] or len(data) != item['bytes']:
            raise ValueError(f'Artifact checksum/size mismatch: {name}')
        files[name] = data
    files['SHA256SUMS'] = ''.join(f'{sha(data)}  {name}\n' for name, data in sorted(files.items())).encode('ascii')
    return manifest, files


def candidate_zip(files):
    if not hasattr(files, 'modes'):
        return zip_bytes(files)
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
        for name, content in sorted(files.items()):
            if name.startswith('/') or '\\' in name or any(part in ('..', '') for part in name.split('/')):
                raise ValueError(f'Unsafe archive name: {name}')
            info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
            info.create_system = 3  # Unix file modes must survive ZIP creation on Windows.
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = files.modes.get(name, 0o100644) << 16
            archive.writestr(info, content)
    data = buffer.getvalue()
    verify_zip(data, files)
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for info in archive.infolist():
            if info.create_system != 3 or info.external_attr >> 16 != files.modes.get(info.filename, 0o100644):
                raise ValueError('Source ZIP file modes differ from the captured snapshot')
    return data


def binary_notice_files(recipe):
    required = {'LICENSE-QMK', 'LICENSE-TOOLS', 'HARDWARE.md', 'RECOVERY_EN.md', 'RECOVERY_RU.md'}
    if not required.issubset(recipe):
        raise ValueError('RP2040 binary bundle is missing licence/hardware/recovery documents: ' + ', '.join(sorted(required - set(recipe))))
    return {name: data for name, data in recipe.items()
            if name in required or name in ('README.md', 'README_RU.md', 'CREDITS.md', 'ACKNOWLEDGMENTS.md')
            or name.startswith(('licenses/', 'docs/', 'LICENSE', 'COPYING', 'NOTICE', 'THIRD_PARTY'))}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output', type=Path, default=OUT, help='candidate output directory (prior generation retained)')
    parser.add_argument('--full-qmk-source', action='store_true')
    parser.add_argument('--source-ref', default='HEAD', help='approved integrated source commit')
    parser.add_argument('--qmk-checkout', type=Path, default=QMK / 'build/qmk')
    args = parser.parse_args()
    destination = args.output.resolve()
    # Child acquires the common nRF lock; do not hold it while launching it.
    subprocess.run([sys.executable, str(RMK / 'tools/package_release.py'), '--source-ref', args.source_ref], check=True)
    checkout = args.qmk_checkout.resolve()
    locks = {destination.with_name(f'.{destination.name}.lock'), RMK / 'build/.firmware-release.lock',
             QMK / 'build/.release.lock', checkout.with_name(f'.{checkout.name}.pandakb.lock')}
    with ExitStack() as stack:
        for lock in sorted(locks, key=str):
            stack.enter_context(exclusive_lock(lock))
        recover_publication(destination)
        commit, approved = approved_source_snapshot(RMK, args.source_ref)
        editor = approved_subtree(approved, 'tools/colors')
        recipe = approved_subtree(approved, 'rp2040')
        # The QMK builder must be the same recipe published in the approved repo.
        for name, data in qmk.recipe_files().items():
            if name not in recipe or qmk.canonical(recipe[name]) != data:
                raise ValueError(f'Committed rp2040 recipe differs from the active builder: {name}')
        outputs = {}
        records = []

        def add(name, files):
            data = candidate_zip(files)
            verify_zip(data, files)
            outputs[name] = data
            records.append({'file': name, 'sha256': sha(data), 'bytes': len(data)})

        add('PandaKB-Colors-0.1-development.zip', editor)
        add('PandaKB-RP2040-COLORS-RC1.1-source-recipe.zip', recipe)
        provenance = qmk.describe_checkout(checkout)
        manifest, firmware = firmware_snapshot(QMK)
        if manifest.get('platform') != 'rp2040-qmk' or any(manifest.get(key) != value for key, value in provenance.items()):
            raise ValueError('QMK manifest differs from the verified actual core/submodules/recipe. Rebuild.')
        artifacts = manifest['artifacts']
        if len(artifacts) != 1 or artifacts[0].get('roles') != ['LEFT', 'RIGHT'] or artifacts[0]['file'] != qmk.FILENAME:
            raise ValueError('QMK release must contain one shared LEFT/RIGHT image')
        qmk.validate_uf2(firmware[qmk.FILENAME])
        complete = qmk.source_snapshot(checkout, provenance)
        if files_digest({name: str(mode).encode('ascii') for name, mode in complete.modes.items()}) != manifest.get('source_snapshot_modes_sha256'):
            raise ValueError('QMK executable source modes differ from built snapshot')
        if files_digest(complete) != manifest.get('source_snapshot_sha256'):
            raise ValueError('QMK complete source snapshot differs from the built snapshot')
        # Binary candidates always include their licence and recovery documentation.
        firmware.update(binary_notice_files(recipe))
        firmware['source-commit.txt'] = (commit + '\n').encode('ascii')
        firmware['SHA256SUMS'] = ''.join(f'{sha(data)}  {name}\n' for name, data in sorted(firmware.items()) if name != 'SHA256SUMS').encode('utf-8')
        add('PandaKB-RP2040-COLORS-RC1.1-local-test.zip', firmware)
        if args.full_qmk_source:
            complete['pandakb-source-recipe/source-commit.txt'] = (commit + '\n').encode('ascii')
            for name, data in recipe.items():
                complete['pandakb-source-recipe/' + name] = data
            add('PandaKB-RP2040-COLORS-RC1.1-complete-qmk-source.zip', complete)
        release = RMK / 'build/release'
        recover_publication(release)
        verify_publication(release)
        label = RELEASE.replace('UI_RC', 'UI-RC').replace('_', '.')
        for kind in ('source', 'firmware'):
            name = f'PandaKB-NRF-{label}-{kind}.zip'
            data = (release / name).read_bytes()
            with zipfile.ZipFile(io.BytesIO(data)) as archive:
                if archive.read('source-commit.txt') != (commit + '\n').encode('ascii') or archive.testzip():
                    raise ValueError('nRF release ZIP has a different approved source commit or invalid CRC')
                if kind == 'firmware':
                    bundled = json.loads(archive.read('manifest.json'))
                    if bundled['source_tree_sha256'] != source_hash_bytes(approved):
                        raise ValueError('nRF binary bundle source identity mismatch')
                    validate_artifacts(bundled, {entry: archive.read(entry) for entry in archive.namelist()})
            outputs[name] = data
            records.append({'file': name, 'sha256': sha(data), 'bytes': len(data)})
        outputs['SHA256SUMS'] = ''.join(f"{r['sha256']}  {r['file']}\n" for r in records).encode('ascii')
        outputs['STATUS.json'] = (json.dumps({
            'stage': 'local review candidates', 'source_commit': commit, 'hardware_tested': False,
            'nrf_binary_publication': 'complete licensed bundle prepared; hardware validation pending',
            'qmk_binary_publication': 'corresponding source included; hardware validation pending' if args.full_qmk_source else 'local review only; include complete corresponding QMK source before public binary publication',
            'artifacts': records,
        }, indent=2) + '\n').encode()
        destination.parent.mkdir(parents=True, exist_ok=True)
        stage = Path(tempfile.mkdtemp(prefix=f'.{destination.name}.stage-', dir=destination.parent))
        for name, data in outputs.items():
            atomic_write(stage / name, data)
        # Source ZIPs and binaries were validated using captured bytes under the
        # same cooperative locks. The complete marker commits this generation.
        verify_publication(QMK / 'build/uf2')
        verify_publication(release)
        if approved_source_snapshot(RMK, args.source_ref)[0] != commit:
            raise ValueError('Approved source revision moved during packaging')
        publish_directory(stage, destination)
    print(destination)


if __name__ == '__main__':
    main()
