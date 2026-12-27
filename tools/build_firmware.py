"""Build the three nRF roles and package nRF52840 Adafruit UF2 images."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
from contextlib import contextmanager, ExitStack
import io
import shutil
import tempfile
import uuid
import zipfile


ROOT = Path(__file__).resolve().parents[1]
APP_START = 0x1000
APP_END = 0xDC000
UF2_FAMILY = 0xADA52840
_system = (ROOT / 'rmk-ui-core/rmk/src/panda_system.rs').read_text(encoding='utf-8')
_version = int(_system.split('pub const VERSION: u16 = ', 1)[1].split(';', 1)[0], 0)
RELEASE = f"UI_RC{_version >> 8}_{_version & 255}"
DISPLAY_VERSION = f"RC{_version >> 8}.{_version & 255}".encode()
RUST_VERSION = "1.99.1"
RUST_COMMIT = "58cf8f9c35b355199727627d07ae34a4e2846d67"
TARGET = "thumbv7em-none-eabihf"
JOBS = [
    ("0x5aca212f", [("left", "LEFT"), ("right", "RIGHT")]),
    ("0x60ebba71", [("dongle", "RECEIVER")]),
]
EXPECTED_ROLES = ("LEFT", "RIGHT", "RECEIVER")
REVIEWED_STABLE_IDENTITY = (
    "rustc 1.99.1 (58cf8f9c3 2026-10-13)\n"
    "binary: rustc\ncommit-hash: 58cf8f9c35b355199727627d07ae34a4e2846d67\n"
    "commit-date: 2026-10-13\nhost: x86_64-pc-windows-gnu\n"
    "release: 1.99.1\nLLVM version: 23.1.1"
)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def source_files(root):
    files = {}
    for folder in ('firmware', 'rmk-ui-core', 'tools'):
        for directory, folders, names in os.walk(root / folder):
            folders[:] = [name for name in folders if name not in ('target', '__pycache__', '.git')]
            for name in names:
                path = Path(directory) / name
                if path.suffix not in ('.hex', '.uf2', '.pyc'):
                    files[path.relative_to(root).as_posix()] = path.read_bytes()
    return files


def canonical(data):
    if b'\0' not in data:
        try:
            data.decode('utf-8')
        except UnicodeDecodeError:
            pass
        else:
            return data.replace(b'\r\n', b'\n')
    return data


def files_digest(files):
    digest = hashlib.sha256()
    for name, data in sorted(files.items()):
        name, data = name.encode('utf-8'), canonical(data)
        digest.update(struct.pack('<QQ', len(name), len(data)) + name + data)
    return digest.hexdigest()


def licensing_files(files):
    return {name: data for name, data in files.items() if name == 'LICENSE' or name.startswith('licenses/')}


def source_hash_bytes(files):
    digest = hashlib.sha256()
    for name, data in sorted(files.items()):
        parts = Path(name).parts
        if not parts or parts[0] not in ('firmware', 'rmk-ui-core', 'tools'):
            continue
        if any(part in ('target', '__pycache__', '.git') for part in parts) or Path(name).suffix in ('.hex', '.uf2', '.pyc'):
            continue
        # Match the repository's text=auto/eol=lf checkout policy. Binary inputs
        # remain byte-exact. The format is recorded in stamps and manifests.
        if b'\0' not in data:
            try:
                data.decode('utf-8')
            except UnicodeDecodeError:
                pass
            else:
                data = data.replace(b'\r\n', b'\n')
        encoded = name.encode('utf-8')
        digest.update(struct.pack('<QQ', len(encoded), len(data)) + encoded + data)
    return digest.hexdigest()


def source_hash(root):
    return source_hash_bytes(source_files(root))


def check_provenance(stamp, source, compiler, images):
    if stamp.get('source_tree_sha256') != source or stamp.get('compiler') != compiler:
        raise ValueError('ELF provenance differs from current sources/compiler. Run a normal build.')
    for name, path in images.items():
        data = path if isinstance(path, bytes) else path.read_bytes()
        if stamp.get('elf_sha256', {}).get(name) != sha(data):
            raise ValueError(f'ELF changed since the recorded build: {name}. Run a normal build.')


@contextmanager
def exclusive_lock(path):
    path = path.resolve()
    path.parent.mkdir(parents=True, exist_ok=True)
    token = f'{os.getpid()}:{uuid.uuid4()}'
    try:
        descriptor = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    except FileExistsError:
        raise RuntimeError(f'Another build/package operation owns {path}. If it crashed, confirm it has stopped before removing the lock.') from None
    try:
        with os.fdopen(descriptor, 'w', encoding='ascii') as handle:
            handle.write(token)
            handle.flush()
            os.fsync(handle.fileno())
        yield
    finally:
        if path.is_file() and path.read_text(encoding='ascii') == token:
            path.unlink()


def atomic_write(path, data):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(f'.{path.name}.{uuid.uuid4().hex}.tmp')
    try:
        with temporary.open('xb') as handle:
            handle.write(data)
            handle.flush()
            os.fsync(handle.fileno())
        os.replace(temporary, path)
    finally:
        if temporary.exists():
            temporary.unlink()


def verify_publication(directory, token=None):
    marker = json.loads((directory / '.publication.json').read_text(encoding='utf-8'))
    if marker.get('format') != 'pandakb-publication-v1' or token is not None and marker.get('token') != token:
        raise ValueError('Publication commit marker mismatch')
    actual = {p.relative_to(directory).as_posix(): sha(p.read_bytes())
              for p in directory.rglob('*') if p.is_file() and p.name != '.publication.json'}
    if actual != marker['files']:
        raise ValueError('Publication snapshot checksum mismatch')


def recover_publication(destination):
    destination = destination.resolve()
    journal = destination.with_name(f'.{destination.name}.transaction.json')
    if not journal.exists():
        return
    transaction = json.loads(journal.read_text(encoding='utf-8'))
    backup = Path(transaction['backup']).resolve()
    stage = Path(transaction['stage']).resolve()
    parent = destination.parent
    if backup.parent != parent or stage.parent != parent or not backup.name.startswith(f'.{destination.name}.backup-') or not stage.name.startswith(f'.{destination.name}.stage-'):
        raise ValueError('Invalid publication recovery paths')
    if destination.exists():
        try:
            verify_publication(destination, transaction['token'])
        except (ValueError, FileNotFoundError):
            # The old directory still exists if interruption preceded its move.
            if backup.exists():
                raise ValueError('Publication recovery needs inspection: destination and backup both exist')
        journal.unlink()
        return
    if backup.exists():
        backup.rename(destination)
    elif stage.exists():
        verify_publication(stage, transaction['token'])
        stage.rename(destination)
    else:
        raise ValueError('Publication recovery cannot find either snapshot')
    journal.unlink()


def publish_directory(stage, destination):
    """Publish under a cooperative lock, with a durable recovery journal.

    Windows cannot replace a nonempty directory in one atomic operation. A
    complete marker and journal make the rename transaction recoverable. The
    previous directory is retained, so unrelated legacy output is never erased.
    """
    destination = destination.resolve()
    stage = stage.resolve()
    if stage.parent != destination.parent or not stage.name.startswith(f'.{destination.name}.stage-'):
        raise ValueError('Publication staging directory must be a named sibling')
    recover_publication(destination)
    token = uuid.uuid4().hex
    marker = {'format': 'pandakb-publication-v1', 'token': token,
              'files': {p.relative_to(stage).as_posix(): sha(p.read_bytes()) for p in stage.rglob('*') if p.is_file()}}
    atomic_write(stage / '.publication.json', (json.dumps(marker, indent=2) + '\n').encode())
    verify_publication(stage, token)
    backup = destination.with_name(f'.{destination.name}.backup-{token}')
    journal = destination.with_name(f'.{destination.name}.transaction.json')
    atomic_write(journal, json.dumps({'backup': str(backup), 'stage': str(stage), 'token': token}).encode())
    try:
        if destination.exists():
            destination.rename(backup)
        stage.rename(destination)
        verify_publication(destination, token)
    except BaseException:
        if not destination.exists() and backup.exists():
            backup.rename(destination)
            journal.unlink()
        raise
    journal.unlink()


def approved_source_snapshot(root, ref='HEAD'):
    commit = subprocess.check_output(['git', 'rev-parse', '--verify', f'{ref}^{{commit}}'], cwd=root, text=True).strip()
    if subprocess.run(['git', 'diff', '--quiet', commit, '--'], cwd=root).returncode:
        raise ValueError('Tracked files differ from the approved source commit. Commit/review changes before packaging.')
    raw = subprocess.check_output(['git', 'archive', '--format=zip', commit], cwd=root)
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        files = {item.filename: archive.read(item) for item in archive.infolist() if not item.is_dir()}
    return commit, files


def release_environment(environ):
    env = dict(environ)
    overrides = ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'KEYBOARD_TOML_PATH', 'RUSTC_WRAPPER', 'RUSTC_WORKSPACE_WRAPPER')
    for key, value in env.items():
        if value and (key in overrides or key.startswith(('CARGO_PROFILE_', 'CARGO_BUILD_', 'CARGO_TARGET_')) and key != 'CARGO_TARGET_DIR'):
            raise RuntimeError(f'Remove inherited {key}; release inputs must come from the captured project configuration.')
    # Empty overrides also disable wrappers configured in CARGO_HOME/config.toml.
    env['RUSTC_WRAPPER'] = env['RUSTC_WORKSPACE_WRAPPER'] = ''
    env['DEFMT_LOG'] = 'off'
    env['DEFMT_RTT_BUFFER_SIZE'] = '128'
    return env


def select_compiler(firmware, environ):
    env = release_environment(environ)
    rustup = shutil.which('rustup', path=env.get('PATH'))
    if rustup is None:
        conventional = Path.home() / '.cargo/bin' / ('rustup.exe' if os.name == 'nt' else 'rustup')
        if conventional.is_file():
            rustup = str(conventional)
    if rustup is None:
        raise RuntimeError('Install rustup and the Rust 1.99.1 toolchain before building.')
    installed = subprocess.check_output([rustup, 'toolchain', 'list'], cwd=firmware, env=env, text=True).splitlines()
    toolchain = next((line.split()[0] for line in installed if line.startswith(RUST_VERSION + '-')), None)
    selection = 'pinned'
    if toolchain is None:
        toolchain = next((line.split()[0] for line in installed if line.startswith('stable-')), None)
        selection = 'reviewed-stable-alias'
    if toolchain is None:
        raise RuntimeError('Install the Rust 1.99.1 toolchain.')
    env['RUSTUP_TOOLCHAIN'] = toolchain
    compiler = subprocess.check_output([rustup, 'which', '--toolchain', toolchain, 'rustc'], cwd=firmware, env=env, text=True).strip()
    cargo = subprocess.check_output([rustup, 'which', '--toolchain', toolchain, 'cargo'], cwd=firmware, env=env, text=True).strip()
    identity = subprocess.check_output([compiler, '-vV'], cwd=firmware, env=env, text=True).strip()
    fields = dict(line.split(': ', 1) for line in identity.splitlines()[1:] if ': ' in line)
    if fields.get('release') != RUST_VERSION or fields.get('commit-hash') != RUST_COMMIT:
        raise RuntimeError('Compiler identity does not match the reviewed Rust 1.99.1 release.')
    if selection == 'reviewed-stable-alias' and identity != REVIEWED_STABLE_IDENTITY:
        raise RuntimeError('The installed stable alias is not the reviewed pinned compiler. Install Rust 1.99.1.')
    if env.get('RUSTC_WRAPPER') or env.get('RUSTC_WORKSPACE_WRAPPER'):
        raise RuntimeError('Release provenance requires building without compiler wrappers.')
    env['RUSTC'] = compiler
    env['PATH'] = str(Path(cargo).parent) + os.pathsep + env.get('PATH', '')
    return env, compiler, cargo, identity, selection, toolchain


def load_hex(path):
    memory = {}
    base = 0
    eof = False
    for line in path.read_text(encoding="ascii").splitlines():
        if eof or not line.startswith(":"):
            raise ValueError("Malformed Intel HEX")
        record = bytes.fromhex(line[1:])
        if len(record) < 5 or record[0] != len(record) - 5 or sum(record) % 256:
            raise ValueError("Invalid Intel HEX length or checksum")
        address = int.from_bytes(record[1:3], "big")
        kind = record[3]
        data = record[4:-1]
        if kind == 0:
            for offset, byte in enumerate(data):
                target = base + address + offset
                if target in memory or not APP_START <= target < APP_END:
                    raise ValueError(f"Unsafe or duplicate application address {target:#x}")
                memory[target] = byte
        elif kind in (2, 4):
            if len(data) != 2:
                raise ValueError("Malformed extended address")
            base = int.from_bytes(data, "big") << (4 if kind == 2 else 16)
        elif kind == 1:
            eof = True
        elif kind not in (3, 5):
            raise ValueError(f"Unsupported Intel HEX record {kind}")
    if not eof or not memory or min(memory) != APP_START:
        raise ValueError("Missing Intel HEX application data")
    vector = bytes(memory[address] for address in range(APP_START, APP_START + 8))
    stack, reset = struct.unpack("<II", vector)
    if not 0x20000000 < stack <= 0x20040000 or not reset & 1 or not APP_START <= (reset & ~1) < max(memory):
        raise ValueError("Invalid Cortex-M application vectors")
    return memory


def make_uf2(memory):
    addresses = sorted({address & ~255 for address in memory})
    blocks = []
    for index, address in enumerate(addresses):
        header = struct.pack(
            "<8I", 0x0A324655, 0x9E5D5157, 0x2000, address, 256, index, len(addresses), UF2_FAMILY
        )
        payload = bytes(memory.get(address + i, 255) for i in range(256))
        blocks.append(header + payload + bytes(220) + struct.pack("<I", 0x0AB16F30))
    return b"".join(blocks)


def validate_artifacts(manifest, files):
    expected = {f"PandaKB_Sofle_{role}_{RELEASE}.uf2" for role in EXPECTED_ROLES}
    artifacts = manifest.get('artifacts', [])
    names = [entry['file'] for entry in artifacts]
    if manifest.get('roles') != list(EXPECTED_ROLES) or len(names) != 3 or set(names) != expected:
        raise ValueError('A release must contain exactly LEFT, RIGHT and RECEIVER images.')
    for entry in artifacts:
        data = files[entry['file']]
        if sha(data) != entry['sha256'] or len(data) != entry['bytes']:
            raise ValueError(f"Firmware checksum/size mismatch: {entry['file']}")
        if not data or len(data) % 512:
            raise ValueError('Invalid nRF UF2 length')
        addresses = set()
        for offset in range(0, len(data), 512):
            header = struct.unpack_from('<8I', data, offset)
            first, second, flags, address, size, index, total, family = header
            if (first, second, flags, size, index, total, family) != (0x0A324655, 0x9E5D5157, 0x2000, 256, offset // 512, len(data) // 512, UF2_FAMILY):
                raise ValueError('Invalid nRF UF2 framing')
            if address % 256 or not APP_START <= address < address + size <= APP_END or address in addresses:
                raise ValueError('Unsafe nRF UF2 address')
            if struct.unpack_from('<I', data, offset + 508)[0] != 0x0AB16F30:
                raise ValueError('Invalid nRF UF2 trailer')
            addresses.add(address)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--objcopy', default='arm-none-eabi-objcopy')
    parser.add_argument('--target-dir', type=Path, default=ROOT / 'build/target')
    parser.add_argument('--out', type=Path, default=ROOT / 'build/uf2')
    parser.add_argument('--package-only', action='store_true', help='use previously built, matching ELF files')
    args = parser.parse_args()
    firmware = ROOT / 'firmware'
    target, out = args.target_dir.resolve(), args.out.resolve()
    env, compiler, cargo, identity, selection, toolchain = select_compiler(firmware, os.environ)
    env['CARGO_TARGET_DIR'] = str(target)
    locks = {ROOT / 'build/.firmware-release.lock', target / '.pandakb-build.lock', out.with_name(f'.{out.name}.lock')}
    with ExitStack() as stack:
        for lock in sorted(locks, key=str):
            stack.enter_context(exclusive_lock(lock))
        recover_publication(out)
        captured_sources = source_files(ROOT)
        source = source_hash_bytes(captured_sources)
        captured_licensing = {'LICENSE': (ROOT / 'LICENSE').read_bytes()}
        captured_licensing.update({p.relative_to(ROOT).as_posix(): p.read_bytes() for p in (ROOT / 'licenses').rglob('*') if p.is_file()})
        snapshot = Path(stack.enter_context(tempfile.TemporaryDirectory(prefix='pandakb-source-')))
        for name, data in {**captured_sources, **captured_licensing}.items():
            data = canonical(data)
            path = snapshot / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        build_cwd = snapshot / 'firmware'
        # The macro's path is fixed to the captured config, never an inherited override.
        env['KEYBOARD_TOML_PATH'] = str(build_cwd / 'keyboard.toml')
        env['CARGO_ENCODED_RUSTFLAGS'] = '--remap-path-prefix=' + str(snapshot) + '=/pandakb'
        subprocess.run([sys.executable, str(snapshot / 'tools/license_inventory.py')], cwd=build_cwd, env=env, check=True)
        license_bytes = (snapshot / 'build/license-inventory.json').read_bytes()
        license_report = json.loads(license_bytes)
        if license_report['packages_without_license_evidence']:
            raise ValueError('Unresolved dependency licensing')
        notice_bytes = (snapshot / 'build/THIRD-PARTY-LICENSES.zip').read_bytes()
        if sha(notice_bytes) != license_report['notice_bundle_sha256']:
            raise ValueError('Notice bundle changed during inventory generation')
        images = {name: target / TARGET / 'release' / name for _, roles in JOBS for name, _ in roles}
        stamp_path = target / 'pandakb-build-provenance.json'
        if args.package_only:
            stamp = json.loads(stamp_path.read_bytes())
            if stamp.get('source_hash_format') != 'git-lf-v2':
                raise ValueError('Old provenance format. Run a normal build.')
        else:
            for build_hash, roles in JOBS:
                bins = [argument for name, _ in roles for argument in ('--bin', name)]
                subprocess.run([cargo, 'build', '--release', '--locked', '--target', TARGET, *bins],
                               cwd=build_cwd, env={**env, 'PANDA_BUILD_HASH': build_hash}, check=True)
        elf_bytes = {name: path.read_bytes() for name, path in images.items()}
        if args.package_only:
            check_provenance(stamp, source, identity, elf_bytes)
        else:
            stamp = {'source_tree_sha256': source, 'source_hash_format': 'git-lf-v2', 'compiler': identity,
                     'toolchain': toolchain, 'toolchain_selection': selection,
                     'elf_sha256': {name: sha(data) for name, data in elf_bytes.items()}}
        if source_hash(ROOT) != source or subprocess.check_output([compiler, '-vV'], cwd=firmware, env=env, text=True).strip() != identity:
            raise ValueError('Source/compiler changed during build. Retry after finishing edits.')
        out.parent.mkdir(parents=True, exist_ok=True)
        stage = Path(tempfile.mkdtemp(prefix=f'.{out.name}.stage-', dir=out.parent))
        artifacts = []
        uf2_files = {}
        # objcopy consumes the same immutable bytes recorded by the stamp.
        with tempfile.TemporaryDirectory(prefix='pandakb-elf-') as temporary:
            temporary = Path(temporary)
            for build_hash, roles in JOBS:
                for binary, role in roles:
                    image, hex_file = temporary / binary, temporary / f'{binary}.hex'
                    image.write_bytes(elf_bytes[binary])
                    subprocess.run([args.objcopy, '-O', 'ihex', str(image), str(hex_file)], cwd=firmware, env=env, check=True)
                    memory = load_hex(hex_file)
                    data = bytes(memory.get(address, 255) for address in range(APP_START, max(memory) + 1))
                    if struct.pack('<I', int(build_hash, 16)) not in data:
                        raise ValueError(f'Unexpected storage build hash for {role}')
                    if role != 'RECEIVER' and DISPLAY_VERSION not in data:
                        raise ValueError(f'Unexpected display version for {role}')
                    name = f'PandaKB_Sofle_{role}_{RELEASE}.uf2'
                    uf2_files[name] = make_uf2(memory)
                    artifacts.append({'file': name, 'sha256': sha(uf2_files[name]), 'bytes': len(uf2_files[name])})
        manifest = {'release': RELEASE, 'platform': 'nrf52840-rmk', 'source_tree_sha256': source,
                    'source_hash_format': 'git-lf-v2', 'elf_sha256': stamp['elf_sha256'],
                    'compiler': identity, 'toolchain': toolchain, 'toolchain_selection': selection,
                    'roles': list(EXPECTED_ROLES), 'color_capabilities': 1, 'hardware_tested': False,
                    'licensing': 'MIT application with separately licensed Nordic components',
                    'licensing_inputs_sha256': files_digest(captured_licensing),
                    'license_inventory_sha256': sha(license_bytes), 'notice_bundle_sha256': sha(notice_bytes),
                    'artifacts': artifacts}
        validate_artifacts(manifest, uf2_files)
        for name, data in uf2_files.items():
            atomic_write(stage / name, data)
        atomic_write(stage / 'manifest.json', (json.dumps(manifest, indent=2) + '\n').encode())
        atomic_write(stage / 'SHA256SUMS', ''.join(f"{a['sha256']}  {a['file']}\n" for a in artifacts).encode('ascii'))
        if source_hash(ROOT) != source:
            raise ValueError('Source changed during conversion; staged output was not published.')
        atomic_write(ROOT / 'build/license-inventory.json', license_bytes)
        atomic_write(ROOT / 'build/THIRD-PARTY-LICENSES.zip', notice_bytes)
        atomic_write(stamp_path, (json.dumps(stamp, indent=2) + '\n').encode())
        publish_directory(stage, out)
        for entry in artifacts:
            print(f"{entry['sha256']}  {out / entry['file']}")


if __name__ == '__main__':
    main()
