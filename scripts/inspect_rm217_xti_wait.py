#!/usr/bin/env python3
"""Read-only RM-217 07.30 XTI wait/control-flow audit, not a device emulator.

Validates two short, version-specific Thumb-1 control-flow graphs against a
user-supplied software image; executes no guest code, maps no registers, and
never extracts or emits firmware bytes. Rejects unrecognised control flow.
"""
from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass
import json
from pathlib import PurePosixPath
import struct
import zipfile

from inspect_rm217_firmware import MAX_ARCHIVE_BYTES, MAX_COMPONENT_BYTES, MAX_ENTRIES, parse_fpsx


class Unrecognised(ValueError):
    pass


def require(ok: bool, message: str) -> None:
    if not ok:
        raise Unrecognised(message)


@dataclass(frozen=True)
class Image:
    data: bytes
    base: int

    def read(self, address: int, size: int) -> int:
        offset = address - self.base
        require(address % min(2, size) == 0 and 0 <= offset <= len(self.data) - size,
                f"unaligned or out of range at {address:#x}")
        return int.from_bytes(self.data[offset:offset + size], "little")

    def h(self, pc: int) -> int:
        return self.read(pc, 2)


def expect(image: Image, pc: int, mask: int, value: int) -> int:
    ins = image.h(pc)
    require(ins & mask == value, f"unrecognised instruction at {pc:#x}")
    return ins


def sx(value: int, bits: int) -> int:
    return value - (1 << bits) if value & (1 << (bits - 1)) else value


def cond_target(image: Image, pc: int, cond: int) -> int:
    ins = expect(image, pc, 0xff00, 0xd000 | cond << 8)
    return pc + 4 + 2 * sx(ins & 255, 8)


def uncond_target(image: Image, pc: int) -> int:
    return pc + 4 + 2 * sx(expect(image, pc, 0xf800, 0xe000) & 0x7ff, 11)


def through_jump(image: Image, pc: int) -> int:
    return uncond_target(image, pc) if image.h(pc) & 0xf800 == 0xe000 else pc


def literal(image: Image, pc: int, register: int) -> int:
    ins = expect(image, pc, 0xff00, 0x4800 | register << 8)
    return image.read(((pc + 4) & ~3) + (ins & 255) * 4, 4)


@dataclass(frozen=True)
class Path:
    status_address: int
    stop_wait_bit: int
    write_address: int
    write_pc: int
    terminal_pc: int


def wait_path(image: Image, pc: int) -> Path:
    status_base = literal(image, pc, 1)
    loop = through_jump(image, pc + 2)
    # Either SUBS r4,#1 or SUBS r4,r4,#1; only borrow exits on exhaustion.
    require(image.h(loop) in (0x3c01, 0x1e64), f"not a unit countdown at {loop:#x}")
    expired = cond_target(image, loop + 2, 3)  # LO/CC
    load = expect(image, loop + 4, 0xf83f, 0x680a)  # LDR r2,[r1,#imm]
    shift = (expect(image, loop + 6, 0xf83f, 0x0012) >> 6) & 31  # LSLS r2,r2,#imm
    require(cond_target(image, loop + 8, 5) == loop, "status branch is not BPL to countdown")
    require(expired == loop + 10, "timeout takes a different path from set status bit")
    dest = literal(image, expired, 1)
    pc = through_jump(image, expired + 2)
    for _ in range(2):
        ins = image.h(pc)
        if ins & 0xff00 == 0x3100:  # ADDS r1,#imm8
            dest += ins & 255
        else:  # ADDS r1,r1,#imm3
            dest += (expect(image, pc, 0xfe3f, 0x1c09) >> 6) & 7
        pc += 2
    write = expect(image, pc, 0xf83f, 0x6008)  # STR r0,[r1,#imm]
    require(uncond_target(image, pc + 2) == pc + 2, "write not followed by terminal loop")
    return Path(status_base + ((load >> 6) & 31) * 4, 31 - shift,
                dest + ((write >> 6) & 31) * 4, pc, pc + 2)


def inspect(image: Image, start: int) -> dict:
    count = expect(image, start, 0xff00, 0x2400) & 255  # MOVS r4,#imm
    count <<= (expect(image, start + 2, 0xf83f, 0x0024) >> 6) & 31  # LSLS r4,r4,#imm
    require(0 < count < 1 << 32, "invalid initial countdown")
    call = start + 4
    hi = expect(image, call, 0xf800, 0xf000)
    lo = expect(image, call + 2, 0xf800, 0xf800)
    callee = call + 4 + 2 * sx((hi & 0x7ff) << 11 | (lo & 0x7ff), 22)
    # The leaf reads SCTLR into r0 and returns without modifying r4. Its
    # Thumb->ARM branch skips the padding halfword. No CPU state is simulated.
    require(callee % 4 == 0, "unexpected Thumb to ARM bridge alignment")
    expect(image, callee, 0xffff, 0x4778)  # BX pc
    require(image.read(callee + 4, 4) == 0xee110f10 and image.read(callee + 8, 4) == 0xe12fff1e,
            "selector no longer consists of MRC SCTLR,r0 and BX lr")
    pc = call + 4
    expect(image, pc, 0xffff, 0x07c1)  # LSLS r1,r0,#31
    write_value = expect(image, pc + 2, 0xff00, 0x2000) & 255
    expect(image, pc + 4, 0xffff, 0x2900)  # CMP r1,#0
    paths = {False: wait_path(image, cond_target(image, pc + 6, 0)),  # EQ
             True: wait_path(image, pc + 8)}
    require(paths[False].write_pc == paths[True].write_pc, "address modes do not converge")
    return {"max_status_reads": count, "write_value": write_value,
            "mmu_off": asdict(paths[False]), "mmu_on": asdict(paths[True])}


def audit_archive(filename: str) -> dict:
    with zipfile.ZipFile(filename) as z:
        infos = z.infolist()
        require(len(infos) <= MAX_ENTRIES and sum(i.file_size for i in infos) <= MAX_ARCHIVE_BYTES,
                "oversize archive")
        members = [i for i in infos if PurePosixPath(i.filename).name.lower() == 'rm217__07.30.mcusw']
        require(len(members) == 1 and 0 < members[0].file_size <= MAX_COMPONENT_BYTES,
                "expected exactly one RM-217 07.30 MCU component")
        _, _, regions = parse_fpsx(z.read(members[0]))
    reports = {}
    for name, base, start in [('MCUSW', 0xf0100000, 0xf0103a12), ('UPDAPP', 0x40000, 0x70dd2)]:
        parts = [r for r in regions if r.name == name and len(r.payload) > 1024]
        require(len(parts) == 1, f"ambiguous or missing {name}")
        reports[name] = inspect(Image(parts[0].payload, base), start)
    return reports


if __name__ == '__main__':
    arg = argparse.ArgumentParser(description=__doc__)
    arg.add_argument('archive')
    args = arg.parse_args()
    try:
        print(json.dumps(audit_archive(args.archive), indent=2))
    except (OSError, ValueError, struct.error, zipfile.BadZipFile) as error:
        arg.exit(1, f'XTI wait NOT verified: {error}\n')
