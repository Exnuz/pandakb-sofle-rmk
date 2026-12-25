#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Inventory resolved Cargo license declarations without treating them as legal clearance."""
import hashlib
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--locked', '--format-version', '1',
    '--filter-platform', 'thumbv7em-none-eabihf',
], cwd=root / 'firmware', text=True))
reachable = {node['id'] for node in metadata['resolve']['nodes']}
packages = sorted(({'name': p['name'], 'version': p['version'], 'license': p['license'],
                    'license_file': p['license_file'], 'source': p['source']}
                   for p in metadata['packages'] if p['id'] in reachable),
                  key=lambda p: (p['name'], p['version']))
report = {
    'scope': 'Resolved target graph including build dependencies, not a linked-symbol audit',
    'cargo_lock_sha256': hashlib.sha256((root / 'firmware/Cargo.lock').read_bytes()).hexdigest(),
    'packages': packages,
    'additional_terms': ['licenses/NORDIC-5-Clause.txt', 'licenses/MPSL-ATTRIBUTION.txt', 'firmware/src/assets.rs'],
    'binary_clearance': 'Unresolved; see GitHub issue 1',
}
out = root / 'build/license-inventory.json'
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
print(f'{len(packages)} package declarations inventoried in {out}')
