"""Build the three RC8 roles and package nRF52840 Adafruit UF2 images."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
APP_START = 0x1000
APP_END = 0xE0000
UF2_FAMILY = 0xADA52840
RELEASE = "UI_RC8_3"


def source_hash(root):
    paths = sorted(p for directory in (root / 'firmware', root / 'rmk-ui-core', root / 'tools')
                   for p in directory.rglob('*') if p.is_file()
                   and not any(part in ('target', '__pycache__') for part in p.parts)
                   and p.suffix not in ('.hex', '.uf2', '.pyc'))
    digest = hashlib.sha256()
    for path in paths:
        digest.update(path.relative_to(root).as_posix().encode() + b'\0' + path.read_bytes())
    return digest.hexdigest()


def check_provenance(stamp, source, compiler, images):
    if stamp.get('source_tree_sha256') != source or stamp.get('compiler') != compiler:
        raise ValueError('ELF provenance differs from current sources/compiler. Run a normal build.')
    for name, path in images.items():
        if stamp.get('elf_sha256', {}).get(name) != hashlib.sha256(path.read_bytes()).hexdigest():
            raise ValueError(f'ELF changed since the recorded build: {name}. Run a normal build.')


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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--objcopy", default="arm-none-eabi-objcopy")
    parser.add_argument("--target-dir", type=Path, default=ROOT / "build" / "target")
    parser.add_argument("--out", type=Path, default=ROOT / "build" / "uf2")
    parser.add_argument("--package-only", action="store_true", help="use previously built ELF files")
    args = parser.parse_args()
    rust_version = subprocess.check_output(["rustc", "--version"], text=True).strip()
    if rust_version.split()[1] != "1.99.1":
        raise SystemExit("This candidate requires Rust 1.99.1. Install/select that compiler before building.")
    target = args.target_dir.resolve()
    subprocess.run([sys.executable, str(ROOT / 'tools/license_inventory.py')], check=True)
    license_path = ROOT / 'build/license-inventory.json'
    license_report = json.loads(license_path.read_text(encoding='utf-8'))
    if license_report['packages_without_license_evidence']:
        raise ValueError('Unresolved dependency licensing')
    env = {**os.environ, "CARGO_TARGET_DIR": str(target)}
    jobs = [
        ("0x5aca212f", [("left", "LEFT"), ("right", "RIGHT")]),
        ("0x60ebba71", [("dongle", "RECEIVER")]),
    ]
    source = source_hash(ROOT)
    images = {name: target / 'thumbv7em-none-eabihf' / 'release' / name
              for _, roles in jobs for name, _ in roles}
    stamp_path = target / 'pandakb-build-provenance.json'
    if args.package_only:
        if not stamp_path.is_file():
            raise ValueError('No recorded build provenance. Run a normal build first.')
        stamp = json.loads(stamp_path.read_text(encoding='utf-8'))
        check_provenance(stamp, source, rust_version, images)
    for build_hash, roles in jobs:
        if not args.package_only:
            bins = [argument for name, _ in roles for argument in ("--bin", name)]
            subprocess.run(
                ["cargo", "build", "--release", "--locked", *bins],
                cwd=ROOT / "firmware", env={**env, "PANDA_BUILD_HASH": build_hash}, check=True,
            )
    if source_hash(ROOT) != source:
        raise ValueError('Sources changed during the build. Retry after finishing edits.')
    if not args.package_only:
        stamp = {'source_tree_sha256': source, 'compiler': rust_version,
                 'elf_sha256': {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in images.items()}}
        stamp_path.write_text(json.dumps(stamp, indent=2) + '\n', encoding='utf-8')
    args.out.mkdir(parents=True, exist_ok=True)
    for build_hash, roles in jobs:
        for binary, role in roles:
            image = target / "thumbv7em-none-eabihf" / "release" / binary
            hex_file = args.out / f"{binary}.hex"
            subprocess.run([args.objcopy, "-O", "ihex", image, hex_file], check=True)
            memory = load_hex(hex_file)
            data = bytes(memory.get(address, 255) for address in range(APP_START, max(memory) + 1))
            if struct.pack("<I", int(build_hash, 16)) not in data:
                raise ValueError(f"Unexpected storage build hash for {role}")
            if role != "RECEIVER" and b"RC8.3" not in data:
                raise ValueError(f"Unexpected display version for {role}")
            uf2 = make_uf2(memory)
            out = args.out / f"PandaKB_Sofle_{role}_{RELEASE}.uf2"
            out.write_bytes(uf2)
            print(f"{hashlib.sha256(uf2).hexdigest()}  {out}")
    artifacts = [{"file": p.name, "sha256": hashlib.sha256(p.read_bytes()).hexdigest(), "bytes": p.stat().st_size}
                 for p in sorted(args.out.glob(f'*_{RELEASE}.uf2'))]
    manifest = {"release": RELEASE, "platform": "nrf52840-rmk", "source_tree_sha256": source,
                "elf_sha256": stamp['elf_sha256'],
                "compiler": rust_version, "roles": ["LEFT", "RIGHT", "RECEIVER"], "color_capabilities": 1,
                "hardware_tested": False, "licensing": "MIT application with separately licensed Nordic components",
                "license_inventory_sha256": hashlib.sha256(license_path.read_bytes()).hexdigest(),
                "notice_bundle_sha256": license_report['notice_bundle_sha256'],
                "artifacts": artifacts}
    (args.out / 'manifest.json').write_text(json.dumps(manifest, indent=2) + '\n', encoding='utf-8')
    (args.out / 'SHA256SUMS').write_text(''.join(f"{a['sha256']}  {a['file']}\n" for a in artifacts), encoding='ascii')


if __name__ == "__main__":
    main()
