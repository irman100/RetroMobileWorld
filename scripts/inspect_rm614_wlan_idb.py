#!/usr/bin/env python3
"""Inspect the verified user-owned RM-614 08.71 WLAN IDB containers locally.

Reports offsets, lengths and hashes only. No extraction, firmware output,
network access, device boot, chip identity guess, or firmware redistribution.
The format was recovered from MCUSW parser 0x8042AE10--0x8042AF16.
"""
import argparse
import hashlib
import json
import struct
from pathlib import Path
from zipfile import ZipFile

from inspect_rm217_firmware import parse_fpsx, select_main_mcusw

ARCHIVE_SHA256 = "5239534da21345e5fc7bc1fbe5277f7d25a7798e9196742fcc77dc5d34445b11"
MCUSW_SHA256 = "822cc1004aa946207b34a4d2e1330a2912d55c074161fd080604baa1c8f95e02"
MCUSW_ENTRY = "RM-614/rm614__08.71.mcusw"
MCUSW_ENTRY_SIZE = 29271181
MCUSW_REGION_SIZE = 0xDBD200
MAGIC = struct.pack("<I", 0x19171513)
NVMEM_BYTES = 0x140


def parse_idb(data, offset):
    """Return bounded metadata for a single complete, aligned container."""
    if offset < 0 or offset % 4 or data[offset:offset + 4] != MAGIC:
        raise ValueError("unaligned or invalid magic")
    pos = offset + 4
    sections = {}
    while pos + 4 <= len(data):
        kind = struct.unpack_from("<I", data, pos)[0]
        pos += 4
        if kind == 0:
            if sections.keys() != {1, 2}:
                raise ValueError("missing required section")
            return {"offset": offset, "end": pos,
                    "nvmem": sections[1], "code": sections[2]}
        if kind not in (1, 2) or kind in sections or pos + 4 > len(data):
            raise ValueError("unknown, duplicate, or truncated section")
        length = struct.unpack_from("<I", data, pos)[0]
        pos += 4
        if length == 0 or (kind == 1 and length != NVMEM_BYTES):
            raise ValueError("invalid section size")
        aligned_end = pos + ((length + 3) & ~3)
        if aligned_end > len(data):
            raise ValueError("section outside image")
        sections[kind] = {"offset": pos, "length": length,
                          "sha256": hashlib.sha256(data[pos:pos + length]).hexdigest()}
        pos = aligned_end
    raise ValueError("missing terminator")


def scan_idbs(data):
    found = []
    offset = 0
    while True:
        offset = data.find(MAGIC, offset)
        if offset < 0:
            return found
        try:
            found.append(parse_idb(data, offset))
        except ValueError:
            pass
        offset += len(MAGIC)


def inspect_archive(path):
    # Do not disassemble arbitrary similarly named files. Scope to the exact
    # user-supplied archive that was verified against the prior project record.
    with path.open("rb") as source:
        actual = hashlib.file_digest(source, "sha256").hexdigest()
        if actual != ARCHIVE_SHA256:
            raise ValueError("archive SHA-256 does not match verified RM-614 08.71")
        source.seek(0)
        with ZipFile(source) as archive:
            entry = archive.getinfo(MCUSW_ENTRY)
            if entry.file_size != MCUSW_ENTRY_SIZE:
                raise ValueError("unexpected MCUSW component length")
            mcusw = archive.read(entry)
    region = select_main_mcusw(parse_fpsx(mcusw)[2])
    if len(region.payload) != MCUSW_REGION_SIZE:
        raise ValueError("unexpected executable region length")
    digest = hashlib.sha256(region.payload).hexdigest()
    if digest != MCUSW_SHA256:
        raise ValueError("reconstructed MCUSW SHA-256 mismatch")
    candidates = scan_idbs(region.payload)
    if [entry["offset"] for entry in candidates] != [0xA009A4, 0xA3B100]:
        raise ValueError("IDB structure differs from the verified research record")
    return {
        "archive_sha256": actual, "mcusw_region_sha256": digest,
        "mcusw_flash_base": region.address, "mcusw_guest_base": 0x80130000,
        "offset_units": "bytes from reconstructed MCUSW region, end exclusive",
        "containers": candidates,
        "scope": "Structural IDB verification only; no chip or network claim."
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    try:
        report = inspect_archive(args.archive)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
