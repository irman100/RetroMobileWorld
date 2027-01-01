#!/usr/bin/env python3
"""Verify one candidate BT patch resource in the exact owner archive.

Reports record structure, offsets, hash, and public silicon name candidate;
does not extract commands/payloads, load target firmware, or assert identity.
"""
import argparse
import hashlib
import json
import struct
from pathlib import Path
from zipfile import ZipFile

from inspect_rm217_firmware import parse_fpsx, select_main_mcusw
from inspect_rm614_wlan_idb import (
    ARCHIVE_SHA256, MCUSW_SHA256, MCUSW_ENTRY, MCUSW_ENTRY_SIZE, MCUSW_REGION_SIZE,
)

START = 0xD7D47C
MAX_RECORDS = 1024
NAME = b"BCM4329B1"


def parse_records(data, start):
    if start < 0:
        raise ValueError("invalid start")
    offset = start
    writes = 0
    name_matches = []
    for _ in range(MAX_RECORDS):
        if offset + 5 > len(data):
            raise ValueError("truncated record")
        prefix, opcode, length = struct.unpack_from("<HHB", data, offset)
        end = offset + 5 + length
        if prefix != 1 or end > len(data):
            raise ValueError("invalid record boundary")
        if opcode == 0xFC4C and length >= 4:
            writes += 1
            # Only the public chip designation, not arbitrary embedded text.
            found = data.find(NAME, offset + 9, end)
            if found >= 0:
                name_matches.append({"record_offset": offset, "name_offset": found})
        elif opcode == 0xFC4E and length == 4 and writes > 0:
            return {
                "start": start, "end": end,
                "write_records": writes, "launch_records": 1,
                "sha256": hashlib.sha256(data[start:end]).hexdigest(),
                "candidate_name_matches": name_matches,
            }
        else:
            raise ValueError("unexpected opcode or length")
        offset = end
    raise ValueError("record count exceeds limit")


def inspect(path):
    with path.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != ARCHIVE_SHA256:
            raise ValueError("wrong archive SHA-256")
        source.seek(0)
        with ZipFile(source) as archive:
            entry = archive.getinfo(MCUSW_ENTRY)
            if entry.file_size != MCUSW_ENTRY_SIZE:
                raise ValueError("wrong component size")
            mcusw = archive.read(entry)
    region = select_main_mcusw(parse_fpsx(mcusw)[2]).payload
    if len(region) != MCUSW_REGION_SIZE or hashlib.sha256(region).hexdigest() != MCUSW_SHA256:
        raise ValueError("wrong executable region")
    result = parse_records(region, START)
    if (result["write_records"], result["end"], result["candidate_name_matches"]) != (
        102, 0xD82029, [{"record_offset": 0xD7D4AD, "name_offset": 0xD7D4B9}]
    ):
        raise ValueError("unexpected resource metadata")
    return {
        "archive_sha256": ARCHIVE_SHA256, "mcusw_region_sha256": MCUSW_SHA256,
        "candidate": NAME.decode(), "bt_resource": result,
        "scope": "BT patch resource identifies a candidate combo family; not physical device proof.",
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    args = parser.parse_args()
    try:
        report = inspect(args.archive)
    except (OSError, ValueError, KeyError) as error:
        parser.error(str(error))
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
