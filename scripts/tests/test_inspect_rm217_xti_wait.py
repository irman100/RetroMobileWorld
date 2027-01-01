"""Synthetic Thumb-1 fixtures, built from instructions; no Nokia data."""
from pathlib import Path
import struct
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inspect_rm217_xti_wait import Image, Unrecognised, inspect


class Program:
    """Two address-mode paths and a shared final store, with arbitrary constants."""
    def __init__(self, base=0x1000):
        self.bytes = bytearray(0x180)
        self.base = base
        self.h(0, 0x2400 | 3)                 # 3 << 2 = 12
        self.h(2, 2 << 6 | 4 << 3 | 4)
        self.h(4, 0xf000); self.h(6, 0xf800 | ((0x90 - 8) // 2))
        self.h(8, 31 << 6 | 0 << 3 | 1)    # host MMU bit selection
        self.h(10, 0x2000 | 5)               # independent store value
        self.h(12, 0x2900)
        self.h(14, self.cond(14, 0x40, 0))
        self.path(0x10, 0x110, 0x114, 0x1e64)
        self.path(0x40, 0x118, 0x11c, 0x3c01)
        for addr, word in ((0x110,0x9000),(0x114,0xa000),(0x118,0x1000),(0x11c,0x2000)):
            self.w(addr,word)
        self.h(0x80,0x3100 | 6)
        self.h(0x82,0x1c09 | 2 << 6)
        self.h(0x84,0x6000 | 2 << 6 | 1 << 3)
        self.jmp(0x86,0x86)
        self.h(0x90,0x4778)
        self.w(0x94,0xee110f10); self.w(0x98,0xe12fff1e)

    def h(self,a,v):
        struct.pack_into('<H',self.bytes,a,v)

    def w(self,a,v):
        struct.pack_into('<I',self.bytes,a,v)

    @staticmethod
    def cond(pc, to, cond):
        return 0xd000 | cond << 8 | ((to - (pc+4))//2 & 255)

    def ldr1(self,pc,target):
        self.h(pc,0x4900 | ((target - ((pc+4)&~3)) // 4))

    def jmp(self,pc,target):
        self.h(pc,0xe000 | (((target - pc - 4)//2) & 0x7ff))

    def path(self,pc,status,dest,sub):
        self.ldr1(pc,status)
        # Include a neutral jump like the compiler's separate branch variant.
        self.jmp(pc+2,pc+4)
        a=pc+4
        self.h(a,sub); self.h(a+2,self.cond(a+2,a+10,3))
        self.h(a+4,0x6800 | 3 << 6 | 1 << 3 | 2)
        self.h(a+6,27 << 6 | 2 << 3 | 2)
        self.h(a+8,self.cond(a+8,a,5))
        self.ldr1(a+10,dest)
        self.jmp(a+12,0x80)

    def report(self):
        return inspect(Image(bytes(self.bytes), self.base), self.base)


class WaitTests(unittest.TestCase):
    def test_uses_input_not_expected_addresses_counter_or_values(self):
        result=Program().report()
        self.assertEqual((result['max_status_reads'],result['write_value']),(12,5))
        self.assertEqual(result['mmu_on']['stop_wait_bit'],4)
        self.assertEqual((result['mmu_on']['status_address'],result['mmu_off']['status_address']),
                         (0x900c,0x100c))
        self.assertEqual((result['mmu_on']['write_address'],result['mmu_off']['write_address']),
                         (0xa010,0x2010))
        self.assertEqual(result['mmu_on']['write_pc'],result['mmu_off']['write_pc'])
        self.assertEqual(result['mmu_off']['terminal_pc'],0x1086)

    def test_timeout_does_not_join_ready(self):
        p=Program();p.h(0x16,p.cond(0x16,0x40,3))
        with self.assertRaisesRegex(Unrecognised,'timeout'): p.report()

    def test_wrong_back_edge(self):
        p=Program();p.h(0x1c,p.cond(0x1c,0x16,5))
        with self.assertRaisesRegex(Unrecognised,'countdown'): p.report()

    def test_wrong_condition(self):
        p=Program();p.h(0x1c,p.cond(0x1c,0x14,4))
        with self.assertRaises(Unrecognised): p.report()

    def test_counter_clobbering_call_not_accepted(self):
        p=Program();p.w(0x94,0xe3a04000)     # MOV r4,#0 (ARM)
        with self.assertRaisesRegex(Unrecognised,'selector'): p.report()

    def test_missing_flags_not_a_status_read(self):
        p=Program();p.h(0x18,0x680a ^ 0x0800)
        with self.assertRaises(Unrecognised): p.report()

    def test_terminal_and_bounds(self):
        p=Program();p.jmp(0x86,0x20)
        with self.assertRaisesRegex(Unrecognised,'terminal'): p.report()
        p=Program();p.bytes=p.bytes[:0x94]
        with self.assertRaisesRegex(Unrecognised,'out of range'): p.report()

    def test_relocated_synthetic_fixture_same_behavior(self):
        p=Program(base=0x8000);r=p.report()
        self.assertEqual(r['mmu_off']['write_pc'],0x8084)
        self.assertEqual(r['max_status_reads'],12)


if __name__ == '__main__':
    unittest.main()
