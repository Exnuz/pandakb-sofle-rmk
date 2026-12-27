#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
import json
from pathlib import Path
import struct
import tempfile
import unittest
from unittest import mock
import firmware_metrics as metrics

MEMORY='MEMORY { FLASH : ORIGIN = 0x1000, LENGTH = 512K\n RAM : ORIGIN = 0x20000008, LENGTH = 1K }'
COUNTS={'text_bytes':16,'data_bytes':8,'bss_bytes':32}
def image():
    data=bytearray(160)
    struct.pack_into('<16sHHIIIIIHHHHHH',data,0,b'\x7fELF\x01\x01\x01'+bytes(9),2,40,1,0x1001,52,0,0,52,32,2,40,0,0)
    struct.pack_into('<8I',data,52,1,128,0x1000,0x1000,16,16,5,4)
    struct.pack_into('<8I',data,84,1,144,0x20000008,0x1010,8,40,6,4)
    struct.pack_into('<I',data,128,0x20000408)
    return bytes(data)
class MetricsTests(unittest.TestCase):
    def test_incremental_budget_catches_growth_below_legacy_limit(self):
        import regression
        metrics = {'roles': {
            role: {'flash': {'address_span_bytes': flash},
                   'ram': {'static_address_span_bytes': ram}, 'elf_sha256': role}
            for role, (flash, ram) in regression.RC953.items()}}
        self.assertTrue(all(v['within_budget'] for v in regression.compare(metrics).values()))
        for extra in (-1, 0, 1):
            metrics['roles']['right']['ram']['static_address_span_bytes'] = regression.RC953['right'][1] + regression.STEP953[1] + extra
            self.assertEqual(regression.compare(metrics)['right']['within_budget'], extra <= 0)
        metrics['roles']['dongle']['ram']['static_address_span_bytes'] += regression.STEP[1] + 1
        self.assertFalse(regression.compare(metrics)['dongle']['within_budget'])

    def test_numeric_memory_and_comments(self):
        regions=metrics.memory_regions('/* FLASH : ORIGIN = 0, LENGTH = 1K */'+MEMORY)
        self.assertEqual(regions['FLASH']['length'],512*1024)
        self.assertEqual(regions['RAM']['end_exclusive'],0x20000408)
        for bad in (MEMORY.replace('512K','LENGTH(FLASH)'),MEMORY.replace('1K','0'),MEMORY.replace('RAM','OTHER')):
            with self.assertRaises(ValueError):metrics.memory_regions(bad)
    def test_packed_flash_includes_ram_initializers_and_not_elf_debug_bytes(self):
        report=metrics.analyze(image()+bytes(10000),metrics.memory_regions(MEMORY),COUNTS)
        self.assertEqual(report['flash']['packed_load_bytes'],24)
        self.assertEqual(report['flash']['uf2_256_byte_payload_bytes'],256)
        self.assertEqual(report['ram']['static_load_bytes'],40)
        self.assertEqual(report['ram']['unallocated_address_span_bytes'],984)
        self.assertIsNone(report['ram']['runtime_free_bytes'])
        self.assertIsNone(report['ram']['runtime_stack_high_water_bytes'])
        self.assertEqual(report['stack']['unallocated_span_below_initial_msp_bytes'],984)
        self.assertTrue(all(report['gnu_size_matches_load_coverage'].values()))
    def test_alignment_gaps_consume_address_headroom_not_packed_load_bytes(self):
        data=bytearray(image());struct.pack_into('<I',data,84+12,0x1100)
        report=metrics.analyze(bytes(data),metrics.memory_regions(MEMORY),COUNTS)
        self.assertEqual(report['flash']['packed_load_bytes'],24)
        self.assertEqual(report['flash']['address_span_bytes'],264)
        self.assertEqual(report['flash']['uf2_256_byte_payload_bytes'],512)
    def test_rejects_truncation_wrong_machine_and_reserved_memory_loads(self):
        for data in (b'ELF',image()[:60],image()[:145]):
            with self.assertRaises(ValueError):metrics.analyze(data,metrics.memory_regions(MEMORY),COUNTS)
        for field,value in ((18,62),(84+12,0x90000),(84+8,0x20001000)):
            data=bytearray(image());struct.pack_into('<H' if field==18 else '<I',data,field,value)
            with self.assertRaises(ValueError):metrics.analyze(bytes(data),metrics.memory_regions(MEMORY),COUNTS)
    def test_gnu_size_parsing_accepts_spaced_paths_and_rejects_bad_totals(self):
        self.assertEqual(metrics.size_counts('text data bss dec hex filename\n16 8 32 56 38 C:/My Firmware/left\n'),COUNTS)
        for text in ('16 8 32 99 63 left','not GNU size'):
            with self.assertRaises(ValueError):metrics.size_counts(text)
    def test_union_does_not_count_overlap_twice(self):
        self.assertEqual(metrics.union_ranges([(10,20),(15,30),(30,40),(50,50)]),[[10,40]])
    def test_entry_measures_exact_three_roles_with_explicit_tool(self):
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);memory=root/'memory.x';memory.write_text(MEMORY)
            for role in metrics.ROLES:(root/role).write_bytes(image())
            with mock.patch.object(metrics.subprocess,'run',return_value=mock.Mock(stdout='16 8 32 56 38 image')) as run:
                report=metrics.report(root,memory,'C:/GNU Tools/arm-none-eabi-size.exe')
            self.assertEqual(set(report['roles']),set(metrics.ROLES));self.assertEqual(run.call_count,3)
            self.assertEqual(run.call_args.args[0][:2],['C:/GNU Tools/arm-none-eabi-size.exe','--format=berkeley'])
            json.dumps(report)
if __name__=='__main__':unittest.main()
