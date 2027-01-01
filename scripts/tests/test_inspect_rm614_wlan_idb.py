import hashlib
import struct
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from inspect_rm614_wlan_idb import MAGIC, NVMEM_BYTES, parse_idb, scan_idbs


def section(kind, payload):
    return struct.pack("<II", kind, len(payload)) + payload + b"\0" * (-len(payload) % 4)


def idb(code=b"abc"):
    return MAGIC + section(1, b"n" * NVMEM_BYTES) + section(2, code) + b"\0" * 4


class TestIdb(unittest.TestCase):
    def test_parse_reports_hashes_and_distinguishes_padding(self):
        result = parse_idb(idb(), 0)
        self.assertEqual(result["code"]["length"], 3)
        self.assertEqual(result["code"]["sha256"], hashlib.sha256(b"abc").hexdigest())
        self.assertEqual(result["end"], len(idb()))
        self.assertEqual(result["nvmem"]["offset"], 12)

    def test_two_adjacent_records(self):
        data = idb() + idb(b"xyz1")
        result = scan_idbs(data)
        self.assertEqual([entry["offset"] for entry in result], [0, len(idb())])
        self.assertNotEqual(result[0]["code"]["sha256"], result[1]["code"]["sha256"])

    def test_bad_boundaries(self):
        for data in (b"x" + idb(), MAGIC + section(1, b"n") + section(2, b"c") + b"\0"*4,
                     idb()[:-1], MAGIC + section(1, b"n"*NVMEM_BYTES) + b"\0"*4,
                     MAGIC + section(1, b"n"*NVMEM_BYTES)*2 + section(2, b"c") + b"\0"*4):
            with self.subTest(length=len(data)):
                self.assertEqual(scan_idbs(data), [])

    def test_hash_only_metadata(self):
        result = parse_idb(idb(b"opaque material"), 0)
        self.assertEqual(set(result), {"offset", "end", "nvmem", "code"})
        self.assertEqual(set(result["code"]), {"offset", "length", "sha256"})


if __name__ == "__main__":
    unittest.main()
