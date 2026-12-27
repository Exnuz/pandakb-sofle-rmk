#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Read-only ELF/linker memory report. Static address headroom is not runtime free RAM."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
ROLES = ('left', 'right', 'dongle')
SCHEMA = 'pandakb-firmware-memory-v1'


def memory_regions(text):
    text = re.sub(r'/\*.*?\*/|//[^\n]*', '', text, flags=re.S)
    regions = {}
    def number(token):
        match = re.fullmatch(r'(0x[0-9a-fA-F]+|[0-9]+)([KkMm]?)', token.strip())
        if not match:
            raise ValueError('Unsupported memory.x numeric expression: ' + token)
        return int(match[1], 0) * {'': 1, 'k': 1024, 'm': 1024**2}[match[2].lower()]
    for match in re.finditer(r'\b(FLASH|RAM)\s*(?:\([^)]*\))?\s*:\s*ORIGIN\s*=\s*([^,]+),\s*LENGTH\s*=\s*([^\s}]+)', text):
        name, origin, length = match.groups()
        if name in regions:
            raise ValueError('Duplicate memory region ' + name)
        start, size = number(origin), number(length)
        if size <= 0 or start + size > 2**32:
            raise ValueError('Invalid memory range ' + name)
        regions[name] = {'origin': start, 'length': size, 'end_exclusive': start + size}
    if set(regions) != {'FLASH', 'RAM'}:
        raise ValueError('memory.x must declare numeric FLASH and RAM regions')
    return regions


def union_ranges(ranges):
    result = []
    for start, end in sorted(ranges):
        if end < start:
            raise ValueError('Reversed address range')
        if start == end:
            continue
        if result and start <= result[-1][1]:
            result[-1][1] = max(result[-1][1], end)
        else:
            result.append([start, end])
    return result


def elf32(data):
    if len(data) < 52 or data[:7] != b'\x7fELF\x01\x01\x01':
        raise ValueError('Expected ELF32 little-endian v1 image')
    h = struct.unpack_from('<16sHHIIIIIHHHHHH', data)
    if h[2] != 40 or h[1] != 2 or h[8] != 52:
        raise ValueError('Expected linked ARM executable')
    def table(offset, count, stride, minimum):
        if stride < minimum or offset + count * stride > len(data):
            raise ValueError('Truncated or unsupported ELF table')
    table(h[5], h[10], h[9], 32)
    table(h[6], h[12], h[11], 40)
    loads = []
    for index in range(h[10]):
        kind, offset, virtual, physical, filesz, memsz, flags, align = struct.unpack_from('<8I', data, h[5] + index*h[9])
        if kind != 1:
            continue
        if filesz > memsz or offset + filesz > len(data) or max(virtual+memsz, physical+filesz) > 2**32:
            raise ValueError('Invalid PT_LOAD segment')
        loads.append({'offset': offset, 'virtual': virtual, 'physical': physical, 'file_bytes': filesz, 'memory_bytes': memsz})
    if not loads:
        raise ValueError('ELF has no loadable segments')
    sections = [struct.unpack_from('<10I', data, h[6] + index*h[11]) for index in range(h[12])]
    symbols = {}
    wanted = {'_stack_start', '_stack_end', '__sheap', '__ebss', '__euninit', '_heap_start', '_heap_end'}
    for section in sections:
        if section[1] != 2:
            continue
        if section[6] >= len(sections) or section[9] < 16 or section[5] % section[9]:
            raise ValueError('Invalid ELF symbol table')
        strings = sections[section[6]]
        if section[4] + section[5] > len(data) or strings[4] + strings[5] > len(data):
            raise ValueError('Truncated ELF symbols')
        names = data[strings[4]:strings[4]+strings[5]]
        for offset in range(section[4], section[4]+section[5], section[9]):
            name, value, _, _, _, defined = struct.unpack_from('<IIIBBH', data, offset)
            if name >= len(names):
                continue
            end = names.find(b'\0', name)
            label = names[name:end].decode('ascii', errors='replace') if end >= 0 else ''
            if label in wanted and defined:
                symbols[label] = value
    return loads, symbols


def size_counts(output):
    lines = output.splitlines()
    for line in lines:
        match = re.match(r'^\s*(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s+([0-9a-fA-F]+)\s+', line)
        if match:
            text, initialized, zeroed, total = map(int, match.groups()[:4])
            if text + initialized + zeroed != total:
                raise ValueError('Inconsistent arm-none-eabi-size totals')
            return {'text_bytes': text, 'data_bytes': initialized, 'bss_bytes': zeroed}
    raise ValueError('Unrecognized arm-none-eabi-size Berkeley output')


def analyze(data, regions, counts):
    loads, symbols = elf32(data)
    flash, ram = regions['FLASH'], regions['RAM']
    flash_ranges, ram_ranges = [], []
    initial_msp = None
    for load in loads:
        if load['file_bytes'] and not (flash['origin'] <= load['physical'] < load['physical']+load['file_bytes'] <= flash['end_exclusive']):
            raise ValueError('Load bytes outside linker FLASH region')
        if load['memory_bytes'] and not any(region['origin'] <= load['virtual'] < load['virtual']+load['memory_bytes'] <= region['end_exclusive'] for region in (flash,ram)):
            raise ValueError('Load memory outside linker FLASH/RAM regions')
        start, end = load['physical'], load['physical'] + load['file_bytes']
        if load['file_bytes'] and flash['origin'] <= start < flash['end_exclusive']:
            if end > flash['end_exclusive']:
                raise ValueError('Flash segment exceeds memory.x')
            flash_ranges.append((start, end))
            if start == flash['origin'] and load['file_bytes'] >= 4:
                initial_msp = struct.unpack_from('<I', data, load['offset'])[0]
        start, end = load['virtual'], load['virtual'] + load['memory_bytes']
        if load['memory_bytes'] and ram['origin'] <= start < ram['end_exclusive']:
            if end > ram['end_exclusive']:
                raise ValueError('RAM segment exceeds memory.x')
            ram_ranges.append((start, end))
    flash_ranges, ram_ranges = union_ranges(flash_ranges), union_ranges(ram_ranges)
    if not flash_ranges or not ram_ranges:
        raise ValueError('ELF has no FLASH/RAM loads in the declared regions')
    packed = sum(end-start for start, end in flash_ranges)
    static = sum(end-start for start, end in ram_ranges)
    flash_span = flash_ranges[-1][1] - flash['origin']
    ram_span = ram_ranges[-1][1] - ram['origin']
    payload = union_ranges([(start//256*256, (end+255)//256*256) for start, end in flash_ranges])
    msp_valid = initial_msp is not None and ram['origin'] <= initial_msp <= ram['end_exclusive'] and initial_msp % 8 == 0
    return {
        'elf_sha256': hashlib.sha256(data).hexdigest(),
        'gnu_size': counts,
        'gnu_size_matches_load_coverage': {'flash':counts['text_bytes']+counts['data_bytes']==packed,'ram':counts['data_bytes']+counts['bss_bytes']==static},
        'flash': {'packed_load_bytes': packed, 'address_span_bytes': flash_span, 'address_headroom_bytes': flash['length']-flash_span,
                  'uf2_256_byte_payload_bytes': sum(end-start for start,end in payload), 'used_address_percent': round(flash_span/flash['length']*100, 2)},
        'ram': {'static_load_bytes': static, 'static_address_span_bytes': ram_span, 'unallocated_address_span_bytes': ram['length']-ram_span,
                'static_address_percent': round(ram_span/ram['length']*100, 2), 'runtime_free_bytes': None,
                'runtime_stack_high_water_bytes': None, 'runtime_heap_peak_bytes': None},
        'stack': {'initial_msp': initial_msp, 'initial_msp_in_linker_ram_and_aligned': msp_valid, 'linker_symbols': symbols,
                  'unallocated_span_below_initial_msp_bytes': max(0, initial_msp-ram_ranges[-1][1]) if msp_valid else None,
                  'measurement': 'Link-time addresses only; no runtime stack watermark or heap measurement.'},
    }


def report(elf_dir, memory, size_program):
    memory_bytes = memory.read_bytes()
    regions = memory_regions(memory_bytes.decode('utf-8'))
    roles = {}
    for role in ROLES:
        path = elf_dir / role
        data = path.read_bytes()
        proc = subprocess.run([size_program, '--format=berkeley', str(path)], capture_output=True, text=True, check=True)
        roles[role] = analyze(data, regions, size_counts(proc.stdout))
    return {'schema': SCHEMA, 'memory_x_sha256': hashlib.sha256(memory_bytes).hexdigest(), 'regions': regions, 'roles': roles,
            'limitations': ['GNU size excludes debug data; packed load bytes include initialized RAM data stored in FLASH.',
                            'Address headroom includes space needed by runtime stack/heap; it is not measured free RAM.',
                            'UF2 payload is 256-byte rounded load coverage, excluding UF2 transport headers.',
                            'The ELF files are measured as supplied; this report does not establish their source provenance.']}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--elf-dir', type=Path, default=ROOT/'build/target/thumbv7em-none-eabihf/release')
    parser.add_argument('--memory', type=Path, default=ROOT/'firmware/memory.x')
    parser.add_argument('--size', default=shutil.which('arm-none-eabi-size'))
    args = parser.parse_args(argv)
    try:
        if not args.size:
            raise ValueError('arm-none-eabi-size not found; supply --size PATH')
        print(json.dumps(report(args.elf_dir, args.memory, args.size), indent=2))
        return 0
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        print(json.dumps({'schema': SCHEMA, 'error': str(error)}))
        return 2


if __name__ == '__main__':
    sys.exit(main())
