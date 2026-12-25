#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Inventory resolved Cargo license declarations without treating them as legal clearance."""
import hashlib
import json
from pathlib import Path
import subprocess
import zipfile

root = Path(__file__).resolve().parents[1]
metadata = json.loads(subprocess.check_output([
    'cargo', 'metadata', '--locked', '--format-version', '1',
    '--filter-platform', 'thumbv7em-none-eabihf',
], cwd=root / 'firmware', text=True))
reachable = {node['id'] for node in metadata['resolve']['nodes']}
policy = json.loads((root / 'licenses/policy.json').read_text(encoding='utf-8'))
upstream_sources = json.loads((root / 'licenses/upstream-sources.json').read_text(encoding='utf-8'))
for record in upstream_sources:
    for entry in record['files']:
        path = root / entry['file']
        if hashlib.sha256(path.read_bytes()).hexdigest() != entry['sha256']:
            raise SystemExit(f'Upstream notice hash changed: {entry["file"]}')
resolved = [p for p in metadata['packages'] if p['id'] in reachable]
packages = sorted(({'name': p['name'], 'version': p['version'], 'license': p['license'],
                    'license_file': p['license_file'], 'source': p['source'],
                    'authors': p.get('authors', []), 'repository': p.get('repository')}
                   for p in metadata['packages'] if p['id'] in reachable),
                  key=lambda p: (p['name'], p['version']))
report = {
    'scope': 'Resolved target graph including build dependencies, not a linked-symbol audit',
    'cargo_lock_sha256': hashlib.sha256((root / 'firmware/Cargo.lock').read_bytes()).hexdigest(),
    'packages': packages,
    'additional_terms': ['licenses/NORDIC-5-Clause.txt', 'licenses/MPSL-ATTRIBUTION.txt', 'firmware/src/assets.rs'],
    'policy': 'MIT application, retained permissive dependencies, explicit Nordic binary terms',
}
for path in (root / 'firmware/src').rglob('*.rs'):
    if 'SPDX-License-Identifier: GPL' in path.read_text(encoding='utf-8'):
        raise SystemExit(f'Unresolved GPL source declaration: {path.relative_to(root)}')
out = root / 'build/license-inventory.json'
out.parent.mkdir(parents=True, exist_ok=True)
notices = {}
missing = []
evidence = []
upstream_by_package = {r['package']: r for r in upstream_sources}
for package in resolved:
    identity = f"{package['name']}-{package['version']}"
    declaration = package['license'] or ''
    nordic_sys = identity in policy['custom_binary_packages']
    if 'GPL' in declaration or (declaration not in policy['allowed_declarations'] and not (not declaration and nordic_sys)):
        raise SystemExit(f'License gate rejected {identity}: {declaration!r}')
    directory = Path(package['manifest_path']).parent
    files = [p for p in directory.iterdir() if p.is_file()
             and p.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT', 'UNLICENSE'))]
    if package['license_file']:
        files.append(directory / package['license_file'])
    if nordic_sys:
        files += [p for p in (directory / 'third_party').rglob('*') if p.is_file()
                  and p.name.upper().startswith(('LICENSE', 'LICENCE', 'COPYING', 'NOTICE', 'COPYRIGHT'))]
    supplement = root / 'licenses/upstream' / identity
    supplemental_files = [p for p in supplement.rglob('*') if p.is_file()]
    pinned = upstream_by_package.get(identity, {}).get('files', [])
    attribution = supplement / 'ATTRIBUTION.json'
    declared = json.loads(attribution.read_text(encoding='utf-8')) if attribution.exists() else None
    # An arbitrary README/ATTRIBUTION file is not evidence of permission. A
    # declaration supplement needs a reviewed identity, terms and source manifest.
    declaration_evidence = bool(declared and declared.get('package') == identity
                                and declared.get('declared_license') == declaration
                                and declared.get('evidence_type') == 'published_declaration_with_standard_terms'
                                and (supplement / 'LICENSE-TERMS.txt').is_file()
                                and (supplement / 'Cargo.toml').is_file())
    approved_supplement = policy.get('declaration_supplements', {}).get(identity)
    if declaration_evidence:
        if not approved_supplement:
            raise SystemExit(f'Unreviewed declaration supplement: {identity}')
        for name, digest in approved_supplement.items():
            if hashlib.sha256((supplement / name).read_bytes()).hexdigest() != digest:
                raise SystemExit(f'Declaration evidence changed: {identity}/{name}')
    evidence_kind = ('published_package_text' if files else 'pinned_upstream_text' if pinned
                     else 'published_declaration_with_standard_terms' if declaration_evidence else None)
    for path in supplemental_files:
        notices[f'{identity}/upstream/{path.relative_to(supplement).as_posix()}'] = path.read_bytes()
    if package['source'] is None and package['name'].startswith('rmk'):
        for name in ('LICENSE-MIT', 'LICENSE-APACHE'):
            notices[f'{identity}/{name}'] = (root / 'rmk-ui-core' / name).read_bytes()
        supplemental_files.append(root / 'rmk-ui-core/LICENSE-MIT')
        evidence_kind = 'retained_local_upstream_text'
    if package['name'] == 'pandakb-sofle-rmk-diag':
        notices[f'{identity}/LICENSE'] = (root / 'LICENSE').read_bytes()
        evidence_kind = 'project_license_assertion'
    elif evidence_kind is None:
        missing.append(identity)
    evidence.append({'package': identity, 'kind': evidence_kind,
                     'pinned_sources': pinned,
                     'declaration_record': declared,
                     'independent_permission_obtained': False})
    for path in set(files):
        notices[f'{identity}/{path.relative_to(directory).as_posix()}'] = path.read_bytes()
report['packages_without_license_evidence'] = sorted(missing)
report['license_evidence'] = evidence
report['limitations'] = [
    'License declarations, source notices and project assertions are distinct evidence types.',
    'Standard terms supplements are not upstream permission letters.',
    'This inventory cannot establish authorship, ownership, or compatibility by filename alone.',
]
if missing:
    raise SystemExit('Missing license evidence for: ' + ', '.join(sorted(missing)))
report['license_files'] = [{'file': name, 'sha256': hashlib.sha256(data).hexdigest()}
                          for name, data in sorted(notices.items())]
bundle = root / 'build/THIRD-PARTY-LICENSES.zip'
notices['UPSTREAM-SOURCES.json'] = (root / 'licenses/upstream-sources.json').read_bytes()
with zipfile.ZipFile(bundle, 'w', compression=zipfile.ZIP_DEFLATED) as archive:
    for name, data in sorted(notices.items()):
        info = zipfile.ZipInfo(name, date_time=(1980, 1, 1, 0, 0, 0))
        info.compress_type = zipfile.ZIP_DEFLATED
        archive.writestr(info, data)
report['notice_bundle_sha256'] = hashlib.sha256(bundle.read_bytes()).hexdigest()
report['root_license_sha256'] = hashlib.sha256((root / 'LICENSE').read_bytes()).hexdigest()
out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
print(f'{len(packages)} package declarations inventoried in {out}')
print(f'{len(notices)} license/notice files bundled; {len(missing)} packages without license evidence')
