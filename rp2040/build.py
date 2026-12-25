#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Build an isolated snapshot of pinned Vial-QMK Panda Sofle RP2040 sources."""
import argparse
from contextlib import ExitStack
import io
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zipfile

from release_io import (sha, canonical, files_digest, exclusive_lock, atomic_write,
                        recover_publication, publish_directory)

ROOT = Path(__file__).resolve().parent
BASE = 'dd43959ae5c08d8a28d38a1acf7b04e86b14a344'
GCC_VERSION = '12.2.0'
BUILD_ID = '0xC02012'
FILENAME = 'PandaKB_Sofle_RP2040_QMK_COLORS_RC1_1.uf2'
OVERLAYS = ('keyboards/pandakb/sofle', 'modules/kolbenhans/key_colors')


def run(*args, cwd=None, env=None):
    return subprocess.run(args, cwd=cwd, env=env, check=True)


def git(checkout, *args):
    return subprocess.check_output(['git', '-c', 'core.longpaths=true', *args], cwd=checkout)


def overlay_files(root=None):
    root = root or ROOT
    files = {}
    for folder in OVERLAYS:
        for path in (root / folder).rglob('*'):
            if not path.is_file():
                continue
            relative = path.relative_to(root).as_posix()
            board = path.relative_to(root / folder)
            if folder == OVERLAYS[0] and len(board.parts) > 1 and board.parts[0] not in ('lib', 'keymaps'):
                continue
            if folder == OVERLAYS[0] and board.parts[0] == 'keymaps' and (len(board.parts) < 2 or board.parts[1] != 'vial_colors'):
                continue
            files[relative] = canonical(path.read_bytes())
    return files


def recipe_files(root=None):
    root = root or ROOT
    files = overlay_files(root)
    for name in ('build.py', 'release_io.py', 'patches/vial-core-build.patch'):
        files[name] = canonical((root / name).read_bytes())
    return files


def expected_patch_files(checkout):
    patch = canonical((ROOT / 'patches/vial-core-build.patch').read_bytes())
    paths = [line[6:].decode('utf-8') for line in patch.splitlines() if line.startswith(b'+++ b/')]
    if not paths or len(paths) != len(set(paths)) or any('..' in Path(path).parts for path in paths):
        raise ValueError('Invalid reviewed QMK patch paths')
    with tempfile.TemporaryDirectory(prefix='pandakb-qmk-patch-') as directory:
        directory = Path(directory)
        for name in paths:
            path = directory / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(git(checkout, 'show', f'{BASE}:{name}'))
        subprocess.run(['git', 'apply', '--whitespace=nowarn', '-'], cwd=directory, input=patch, check=True)
        return {name: canonical((directory / name).read_bytes()) for name in paths}


def tree_gitlinks(repository, commit):
    links = {}
    for record in git(repository, 'ls-tree', '-r', '-z', commit).split(b'\0'):
        if not record:
            continue
        metadata, raw_name = record.split(b'\t', 1)
        mode, kind, object_id = metadata.decode('ascii').split()
        if mode == '160000':
            links[raw_name.decode('utf-8')] = object_id
    return links


def index_gitlinks(repository):
    links = {}
    for record in git(repository, 'ls-files', '--stage', '-z').split(b'\0'):
        if not record:
            continue
        metadata, raw_name = record.split(b'\t', 1)
        mode, object_id, stage = metadata.decode('ascii').split()
        if mode == '160000':
            if stage != '0':
                raise ValueError('Unmerged QMK submodule gitlink')
            links[raw_name.decode('utf-8')] = object_id
    return links


def submodules(checkout):
    result = {}

    def visit(repository, commit, prefix=''):
        # `git submodule status` follows the mutable index, not the pinned
        # parent commit. Compare both the index and actual HEAD to Git trees.
        expected = tree_gitlinks(repository, commit)
        if index_gitlinks(repository) != expected:
            raise ValueError(f'QMK submodule index differs from pinned gitlinks: {prefix or "."}')
        for name, pinned in sorted(expected.items()):
            if Path(name).is_absolute() or '..' in Path(name).parts:
                raise ValueError('Unsafe submodule path')
            module = repository / name
            full_name = prefix + name
            actual = git(module, 'rev-parse', 'HEAD').decode('ascii').strip()
            if actual != pinned:
                raise ValueError(f'QMK submodule differs from its pinned gitlink: {full_name}')
            if git(module, 'status', '--porcelain', '--untracked-files=no').strip():
                raise ValueError(f'Dirty QMK submodule: {full_name}')
            result[full_name] = pinned
            visit(module, pinned, full_name + '/')

    visit(checkout, BASE)
    return result


def describe_checkout(checkout):
    actual = git(checkout, 'rev-parse', 'HEAD').decode().strip()
    if actual != BASE:
        raise ValueError('Prepared checkout base mismatch')
    expected = expected_patch_files(checkout)
    changed = set(git(checkout, 'diff', 'HEAD', '--name-only', '--ignore-submodules=all').decode().splitlines())
    if changed != set(expected):
        raise ValueError('QMK core changes differ from the reviewed patch. Prepare a new checkout.')
    for name, data in expected.items():
        if canonical((checkout / name).read_bytes()) != data:
            raise ValueError(f'QMK patched core differs: {name}')
    overlays = overlay_files()
    actual_overlay = {p.relative_to(checkout).as_posix(): canonical(p.read_bytes())
                      for folder in OVERLAYS for p in (checkout / folder).rglob('*') if p.is_file()}
    if overlays != actual_overlay:
        raise ValueError('QMK overlay has missing, changed or extra files. Prepare a new checkout with the curated overlay.')
    return {'upstream': BASE, 'patch_sha256': sha(canonical((ROOT / 'patches/vial-core-build.patch').read_bytes())),
            'patched_core_sha256': {name: sha(data) for name, data in expected.items()},
            'submodules': submodules(checkout), 'overlay_sha256': files_digest(overlays),
            'source_tree_sha256': files_digest(recipe_files())}


class SourceSnapshot(dict):
    def __init__(self):
        super().__init__()
        self.modes = {}


def git_archive(checkout, commit):
    # Archive conversion otherwise inherits the host's core.autocrlf/core.eol
    # policy, including for non-UTF8 text which canonical() must not rewrite.
    raw = git(checkout, '-c', 'core.autocrlf=false', '-c', 'core.eol=lf',
              'archive', '--format=zip', commit)
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        files = SourceSnapshot()
        for item in archive.infolist():
            if item.is_dir():
                continue
            mode = (item.external_attr >> 16) or 0o100644
            if mode & 0o170000 == 0o120000:
                raise ValueError(f'Symbolic-link source requires an explicit reviewed extraction policy: {item.filename}')
            files[item.filename] = archive.read(item)
            files.modes[item.filename] = mode
        return files


def source_snapshot(checkout, provenance):
    # Committed Git objects, explicit reviewed patch and exact curated overlay:
    # no untracked checkout file can silently enter a build or source release.
    files = git_archive(checkout, provenance['upstream'])
    for folder, commit in provenance['submodules'].items():
        module_files = git_archive(checkout / folder, commit)
        for name, data in module_files.items():
            files[f'{folder}/{name}'] = data
            files.modes[f'{folder}/{name}'] = module_files.modes[name]
    files.update(expected_patch_files(checkout))
    files.update(overlay_files())
    for name in files:
        files.modes.setdefault(name, 0o100644)
    return files


def prepare(checkout, source):
    if checkout.exists():
        raise SystemExit('Choose a new --checkout directory. Existing source trees are preserved.')
    run('git', '-c', 'core.longpaths=true', 'clone', '--no-checkout', source, str(checkout))
    run('git', 'checkout', '--detach', BASE, cwd=checkout)
    run('git', '-c', 'core.longpaths=true', 'submodule', 'update', '--init', '--recursive', cwd=checkout)
    run('git', 'apply', '--check', str(ROOT / 'patches/vial-core-build.patch'), cwd=checkout)
    run('git', 'apply', str(ROOT / 'patches/vial-core-build.patch'), cwd=checkout)
    for name, data in overlay_files().items():
        path = checkout / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    provenance = describe_checkout(checkout)
    atomic_write(checkout / '.pandakb-prepared.json', (json.dumps(provenance, indent=2) + '\n').encode())


def validate_uf2(data):
    addresses = []
    for offset in range(0, len(data), 512):
        block = data[offset:offset + 512]
        if len(block) != 512:
            raise SystemExit('Truncated UF2 block')
        first, second, flags, address, size, index, total, family = struct.unpack_from('<8I', block)
        if (first, second, family) != (0x0A324655, 0x9E5D5157, 0xE48BFF56) or flags & 0x2000 == 0 or size != 256 or index != offset // 512 or total != len(data) // 512:
            raise SystemExit('Invalid RP2040 UF2 framing')
        if not 0x10000000 <= address < address + size <= 0x101F6000 or struct.unpack_from('<I', block, 508)[0] != 0x0AB16F30:
            raise SystemExit('Image overlaps storage or has invalid trailer')
        addresses.append(address)
    if not addresses or len(set(addresses)) != len(addresses):
        raise SystemExit('Empty or overlapping UF2')


def check_build_environment(environ):
    for key in ('CFLAGS', 'LDFLAGS', 'OPT_DEFS', 'EXTRAFLAGS', 'QMK_USERSPACE', 'QMK_USERSPACE_PATH',
                'MAKEFLAGS', 'MFLAGS', 'MAKEOVERRIDES', 'MAKEFILES', 'GNUMAKEFLAGS'):
        if environ.get(key):
            raise ValueError(f'Remove inherited {key} before a release build; use --jobs for parallelism.')


def check_compiler(compiler_path):
    compiler = subprocess.check_output([compiler_path, '--version'], text=True).splitlines()[0]
    version = subprocess.check_output([compiler_path, '-dumpfullversion'], text=True).strip()
    if version != GCC_VERSION:
        raise SystemExit(f'This candidate is pinned to ARM GCC {GCC_VERSION}')
    return compiler, version


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--checkout', type=Path, default=ROOT / 'build/qmk')
    parser.add_argument('--source', default='https://github.com/vial-kb/vial-qmk.git')
    parser.add_argument('--prepare-only', action='store_true')
    parser.add_argument('--build-only', action='store_true')
    parser.add_argument('--jobs', default='4')
    args = parser.parse_args()
    if args.prepare_only and args.build_only:
        parser.error('--prepare-only and --build-only are mutually exclusive')
    checkout = args.checkout.resolve()
    lock = checkout.with_name(f'.{checkout.name}.pandakb.lock')
    out = ROOT / 'build/uf2'
    with ExitStack() as stack:
        for path in sorted({ROOT / 'build/.release.lock', lock}, key=str):
            stack.enter_context(exclusive_lock(path))
        recover_publication(out)
        if not args.build_only:
            prepare(checkout, args.source)
        provenance = describe_checkout(checkout)
        if args.prepare_only:
            return
        check_build_environment(os.environ)
        compiler_path = shutil.which('arm-none-eabi-gcc')
        if not compiler_path:
            raise ValueError('ARM GCC 12.2.0 is required')
        compiler, version = check_compiler(compiler_path)
        files = source_snapshot(checkout, provenance)
        snapshot_hash = files_digest(files)
        snapshot_modes_hash = files_digest({name: str(mode).encode('ascii') for name, mode in files.modes.items()})
        # Compile committed/captured bytes rather than a mutable user checkout.
        temporary = stack.enter_context(tempfile.TemporaryDirectory(prefix='pandakb-qmk-source-'))
        snapshot = Path(temporary)
        for name, data in files.items():
            path = snapshot / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
            path.chmod(files.modes[name] & 0o777)
        env = {**os.environ, 'PANDA_BUILD_ID': BUILD_ID, 'QMK_HOME': str(snapshot),
               'PATH': str(Path(compiler_path).parent) + os.pathsep + os.environ.get('PATH', '')}
        run('make', 'pandakb/sofle:vial_colors', f'-j{args.jobs}', 'SKIP_GIT=yes', cwd=snapshot, env=env)
        data = (snapshot / 'pandakb_sofle_vial_colors.uf2').read_bytes()
        validate_uf2(data)
        if describe_checkout(checkout) != provenance:
            raise ValueError('QMK inputs changed during build; output was not published.')
        if subprocess.check_output([compiler_path, '--version'], text=True).splitlines()[0] != compiler:
            raise ValueError('Compiler changed during build')
        manifest = {'platform': 'rp2040-qmk', 'release': 'COLORS_RC1_1', **provenance,
                    'source_snapshot_sha256': snapshot_hash, 'source_snapshot_modes_sha256': snapshot_modes_hash, 'compiler': compiler, 'compiler_version': version,
                    'build_id': BUILD_ID, 'hardware_tested': False, 'color_capabilities': 1,
                    'artifacts': [{'file': FILENAME, 'sha256': sha(data), 'bytes': len(data), 'roles': ['LEFT', 'RIGHT']}]}
        out.parent.mkdir(parents=True, exist_ok=True)
        stage = Path(tempfile.mkdtemp(prefix=f'.{out.name}.stage-', dir=out.parent))
        atomic_write(stage / FILENAME, data)
        atomic_write(stage / 'manifest.json', (json.dumps(manifest, indent=2) + '\n').encode())
        atomic_write(stage / 'SHA256SUMS', f'{sha(data)}  {FILENAME}\n'.encode('ascii'))
        publish_directory(stage, out)
        print(f'{sha(data)}  {out / FILENAME}')


if __name__ == '__main__':
    main()
