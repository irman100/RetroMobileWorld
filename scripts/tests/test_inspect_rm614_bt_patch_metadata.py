import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inspect_rm614_bt_patch_metadata import parse_records


def record(op, payload, prefix=1):
    return struct.pack("<HHB", prefix, op, len(payload)) + payload


class BtPatchMetadataTests(unittest.TestCase):
    def test_candidate_and_structure_only(self):
        data = (
            record(0xFC4C, b"\0" * 4 + b"BCM4329B1" + b"test")
            + record(0xFC4C, b"\0" * 4)
            + record(0xFC4E, b"\0" * 4)
        )
        report = parse_records(data, 0)
        self.assertEqual(report["write_records"], 2)
        self.assertEqual(report["launch_records"], 1)
        self.assertEqual(report["end"], len(data))
        self.assertEqual(report["candidate_name_matches"], [{"record_offset": 0, "name_offset": 9}])
        self.assertNotIn("test", str(report))

    def test_reject_bad_bounds_prefix_and_opcode(self):
        for bad in [
            record(0xFC4C, b"\0" * 4)[:-1],
            record(0xFC4C, b"\0" * 4, prefix=2),
            record(0xFC4E, b"\0" * 4),
            record(0xFC4C, b"\0" * 3),
            record(0xFC4C, b"\0" * 4) + record(0x1234, b"\0" * 4),
        ]:
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    parse_records(bad, 0)
