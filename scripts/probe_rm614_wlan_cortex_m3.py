#!/usr/bin/env python3
"""Independent bounded BCM4329 candidate ARMv7-M reset-entry probe.

Only the exact owner archive, in memory. No network, firmware output,
host syscalls, device ROM substitution, production target, or claimed
physical chip identity. Requires official Unicorn 2.1.4.
"""
import argparse
import hashlib
import json
import struct
from pathlib import Path
from zipfile import ZipFile

from unicorn import (
    Uc, UcError, UC_ARCH_ARM, UC_MODE_THUMB, UC_ERR_INSN_INVALID,
    UC_HOOK_CODE, UC_HOOK_MEM_INVALID, UC_HOOK_MEM_READ, UC_HOOK_MEM_WRITE,
    UC_MEM_READ, UC_MEM_READ_UNMAPPED, UC_MEM_WRITE_PROT,
    UC_PROT_READ, UC_PROT_EXEC,
)
from unicorn.arm_const import (
    UC_CPU_ARM_CORTEX_M0, UC_CPU_ARM_CORTEX_M3, UC_ARM_REG_CONTROL,
    UC_ARM_REG_MSP, UC_ARM_REG_XPSR, UC_ARM_REG_PC, UC_ARM_REG_R0,
    UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_R4, UC_ARM_REG_R8, UC_ARM_REG_R9, UC_ARM_REG_R10,
)
from unicorn import __version__ as UNICORN_VERSION
from inspect_rm614_wlan_idb import (
    ARCHIVE_SHA256, MCUSW_SHA256, MCUSW_ENTRY, MCUSW_ENTRY_SIZE,
    MCUSW_REGION_SIZE, scan_idbs,
)
from inspect_rm217_firmware import parse_fpsx, select_main_mcusw

RAM_SIZE = 0x48000
CORE_TYPES = {0x18000FFC: 0x800, 0x18001FFC: 0x812,
              0x18002FFC: 0x82A, 0x18003FFC: 0x80E}


class ArmClockRequest:
    """Documented ARM core common clock-control write only.

    No PLL, clock availability, physical time or firmware-running signal.
    Origin is Broadcom public BCM4329 hndsoc.h: SI_CLK_CTL_ST 0x1e0,
    FORCEALP bit0 and FORCEHWREQOFF bit5.
    """
    def __init__(self):
        self.force_alp = False
        self.force_hwreqoff = False
        self.writes = 0

    def accept(self, address, size, value):
        if (address, size, value) != (0x180021E0, 4, 0x21) or self.writes:
            raise ValueError("unsupported ARM clock request")
        self.force_alp = bool(value & 1)
        self.force_hwreqoff = bool(value & 0x20)
        self.writes += 1


def synthetic_clock_request_test():
    for args in ((0x180021E0,4,0x23),(0x180021E0,2,0x21),(0x180021E4,4,0x21)):
        request = ArmClockRequest()
        try:
            request.accept(*args)
            raise AssertionError("unsupported clock control accepted")
        except ValueError:
            pass
        assert not request.force_alp and not request.force_hwreqoff and request.writes == 0
    request = ArmClockRequest()
    request.accept(0x180021E0,4,0x21)
    assert request.force_alp and request.force_hwreqoff and request.writes == 1
    try:
        request.accept(0x180021E0,4,0x21)
        raise AssertionError("duplicate request accepted in bounded scope")
    except ValueError:
        pass

def make_cpu(model):
    # Unicorn 2.1.4 UC_MODE_MCLASS overrides explicit model selection
    # with Cortex-M33! Use Thumb mode + explicit Cortex-M3 selector and
    # verify readback before memory map; negative M0 test validates this.
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB)
    cpu.ctl_set_cpu_model(model)
    assert cpu.ctl_get_cpu_model() == model
    return cpu


def synthetic_engine_test():
    # Original synthetic instructions: MOVW/MOVT, PUSH/POP. Thumb-2
    # immediate construction and architectural MSP behavior, not owner data.
    opcodes = bytes.fromhex("41f23420c5f2786001b402bc")
    cpu = make_cpu(UC_CPU_ARM_CORTEX_M3)
    cpu.mem_map(0, 4096)
    cpu.mem_map(0x20000000, 4096)
    cpu.mem_write(0x100, opcodes)
    cpu.reg_write(UC_ARM_REG_CONTROL, 0)
    cpu.reg_write(UC_ARM_REG_MSP, 0x20001000)
    cpu.reg_write(UC_ARM_REG_XPSR, 1 << 24)
    cpu.emu_start(0x101, 0x10C, count=4, timeout=1000000)
    assert cpu.reg_read(UC_ARM_REG_R0) == 0x56781234
    assert cpu.reg_read(UC_ARM_REG_R1) == 0x56781234
    assert cpu.reg_read(UC_ARM_REG_MSP) == 0x20001000
    assert cpu.reg_read(UC_ARM_REG_XPSR) & (1 << 24)
    negative = make_cpu(UC_CPU_ARM_CORTEX_M0)
    negative.mem_map(0, 4096)
    negative.mem_write(0x100, opcodes[:4])
    negative.reg_write(UC_ARM_REG_XPSR, 1 << 24)
    try:
        negative.emu_start(0x101, 0x104, count=1, timeout=1000000)
        raise AssertionError("M0 wrongly accepted Thumb-2 MOVW")
    except UcError as error:
        assert error.errno == UC_ERR_INSN_INVALID
    return {"engine": UNICORN_VERSION, "Cortex_M3_model": UC_CPU_ARM_CORTEX_M3,
            "Thumb2_stack_test": "pass", "Cortex_M0_negative": "pass"}


def owner_images(path):
    # Verify same open handle before reading. No extracted files.
    with path.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != ARCHIVE_SHA256:
            raise ValueError("archive SHA-256 mismatch")
        source.seek(0)
        with ZipFile(source) as archive:
            entry = archive.getinfo(MCUSW_ENTRY)
            if entry.file_size != MCUSW_ENTRY_SIZE:
                raise ValueError("unexpected component length")
            region = select_main_mcusw(parse_fpsx(archive.read(entry))[2]).payload
    if len(region) != MCUSW_REGION_SIZE or hashlib.sha256(region).hexdigest() != MCUSW_SHA256:
        raise ValueError("MCUSW region mismatch")
    containers = scan_idbs(region)
    if [c["offset"] for c in containers] != [0xA009A4, 0xA3B100]:
        raise ValueError("unexpected IDB structure")
    for container in containers:
        start = container["code"]["offset"]
        length = container["code"]["length"]
        code = region[start:start+length]
        assert hashlib.sha256(code).hexdigest() == container["code"]["sha256"]
        yield code


def reset_entry(code):
    vectors = struct.unpack_from("<16I", code)
    # Both exact owner WLAN images have initial MSP zero and a Thumb
    # reset entry inside downloaded RAM. Do not invent a stack or ROM.
    assert vectors[0] == 0
    assert vectors[1] & 1 and (vectors[1] & ~1) + 2 <= len(code)
    assert all(v & 1 and (v & ~1) < len(code) for v in vectors[2:])
    assert len(code) < RAM_SIZE
    return vectors[1]


def run_entry(code, registers, allow_clock=False):
    cpu = make_cpu(UC_CPU_ARM_CORTEX_M3)
    entry = reset_entry(code)
    # Only validated image bytes are readable/executable. Page tail and
    # all other RAM are UNKNOWN here, not silently initialized to zero.
    # No NVRAM required before this exact reset-prefix boundary.
    cpu.mem_map(0, (len(code)+4095)&~4095, UC_PROT_READ|UC_PROT_EXEC)
    cpu.mem_write(0, code)
    clock = ArmClockRequest() if allow_clock else None
    arm_base = 0x18002000

    def read_arm(u, offset, size, _):
        if offset == 0xFFC and size == 4:
            return registers[arm_base+offset]
        raise RuntimeError("unsupported ARM MMIO read")

    def write_arm(u, offset, size, value, _):
        assert clock is not None
        clock.accept(arm_base+offset,size,value)

    for base in sorted({address & ~4095 for address in registers}):
        if allow_clock and base == arm_base:
            # MMIO page has no writable memory backing; only typed exact
            # request and the earlier known core ID read can be handled.
            cpu.mmio_map(base,4096,read_arm,None,write_arm,None)
        else:
            cpu.mem_map(base, 4096, UC_PROT_READ)
    for address, value in registers.items():
        if not(allow_clock and (address & ~4095)==arm_base):
            cpu.mem_write(address, struct.pack("<I", value))

    trace = []
    hardware_reads = []
    stop = []
    attempted_writes = []

    def code_hook(u, address, size, _):
        trace.append(address)
        if allow_clock and address == (entry & ~1)+0xCE:
            # Exact original next LDR uses these registers; stop BEFORE
            # execution because PMU revision is still unknown. Do not
            # return a placeholder zero from a mapped page.
            assert clock.writes == 1
            target=u.reg_read(UC_ARM_REG_R1)+u.reg_read(UC_ARM_REG_R2)
            assert target == 0x18000604
            stop.append(("unsupported_read_before_execution",target,4,address))
            u.emu_stop()
            return
        if address + size > len(code):
            stop.append(("unsupported_fetch", address, size, address))
            u.emu_stop()

    def invalid(u, access, address, size, value, _):
        # No unavailable register, RAM or ROM is mapped on demand.
        stop.append((access, address, size, u.reg_read(UC_ARM_REG_PC)))
        return False

    def read_hook(u, access, address, size, value, _):
        if address < len(code) and address + size <= len(code):
            return
        if address in registers and size == 4:
            hardware_reads.append(address)
            return
        stop.append(("unsupported_mapped_read", address, size, u.reg_read(UC_ARM_REG_PC)))
        u.emu_stop()

    def write_hook(u, access, address, size, value, _):
        # UC_MEM_WRITE valid-memory hook can precede write-protection.
        # Record the attempted address only, never payload/owner data.
        attempted_writes.append((address,size,value))
        if allow_clock and (address,size,value)==(0x180021E0,4,0x21) and clock.writes==0:
            return # typed MMIO callback accepts this exact clock request
        if not stop:
            stop.append(("blocked_write", address, size, u.reg_read(UC_ARM_REG_PC)))
        u.emu_stop()

    cpu.hook_add(UC_HOOK_CODE, code_hook)
    cpu.hook_add(UC_HOOK_MEM_INVALID, invalid)
    cpu.hook_add(UC_HOOK_MEM_READ, read_hook)
    cpu.hook_add(UC_HOOK_MEM_WRITE, write_hook)
    cpu.reg_write(UC_ARM_REG_CONTROL, 0)
    cpu.reg_write(UC_ARM_REG_MSP, 0)
    cpu.reg_write(UC_ARM_REG_XPSR, 1 << 24)
    try:
        cpu.emu_start(entry, 0xFFFFFFFF, count=256, timeout=1000000)
    except UcError:
        if not stop:
            raise
    assert stop and len(trace) < 256, "no bounded unsupported access"
    if attempted_writes and not allow_clock:
        # Candidate test pages are protected; ensure the structural first
        # unsupported write never changed the placeholder mapped backing.
        address, size, _ = attempted_writes[0]
        if address & ~4095 in {a & ~4095 for a in registers}:
            assert cpu.mem_read(address,size) == bytes(size)
    return {"entry": entry, "trace": trace, "reads": hardware_reads,
            "stop": stop[0], "attempted_writes": attempted_writes, "clock_request_writes": clock.writes if clock else 0,
            "force_alp": clock.force_alp if clock else False,
            "force_hwreqoff": clock.force_hwreqoff if clock else False, "msp": cpu.reg_read(UC_ARM_REG_MSP),
            "r0": cpu.reg_read(UC_ARM_REG_R0), "r8": cpu.reg_read(UC_ARM_REG_R8),
            "r9": cpu.reg_read(UC_ARM_REG_R9), "r10": cpu.reg_read(UC_ARM_REG_R10)}


def candidate_registers(count, package, chip_revision, revision_bits):
    # Only explicit SB/BCM4329 hypothesis. Count is enumerated, never
    # hardware identification. At least five primary-source known cores
    # (chipcommon/D11/ARM/SOCRAM/SDIO); 4-bit field maximum 15.
    assert 5 <= count <= 15 and package in (0, 1) and 0 <= chip_revision <= 15
    assert revision_bits & ~0x700F == 0
    regs = {0x18000000: (count << 24) | (package << 20) |
            (chip_revision << 16) | 0x4329}
    for address, core in CORE_TYPES.items():
        # SBIDHIGH core-code and Broadcom vendor known in candidate;
        # split revision bits remain explicitly trial representatives.
        regs[address] = 0x42430000 | (core << 4) | revision_bits
    return regs


def pmu_branch_control(code):
    """Independent instruction-only controls, NOT actual MMIO responses.

    Branch fixtures expose whether unresolved public register bits matter.
    No hardware pages mapped, no original read is simulated and no later
    instructions are executed. No OTP contents, ready signal or bypass.
    """
    offset = reset_entry(code)&~1

    def step(relative, registers, count):
        cpu=make_cpu(UC_CPU_ARM_CORTEX_M3)
        cpu.mem_map(0,(len(code)+4095)&~4095,UC_PROT_READ|UC_PROT_EXEC)
        cpu.mem_write(0,code)
        cpu.reg_write(UC_ARM_REG_CONTROL,0)
        cpu.reg_write(UC_ARM_REG_MSP,0)
        cpu.reg_write(UC_ARM_REG_XPSR,1<<24)
        for register,value in registers.items():
            cpu.reg_write(register,value)
        cpu.emu_start((offset+relative)|1,0xFFFFFFFF,count=count,timeout=1000000)
        return cpu.reg_read(UC_ARM_REG_PC)-offset

    # Every case uses original arithmetic/test/branch instructions only.
    # Values are synthetic bit-class representatives, not device reads.
    assert step(0xD0,{UC_ARM_REG_R1:0},3)==0x11C
    assert step(0xD0,{UC_ARM_REG_R1:1},3)==0xD6
    assert step(0xD8,{UC_ARM_REG_R1:0},3)==0x11C
    assert step(0xD8,{UC_ARM_REG_R1:0x00080000},3)==0xDE
    for strap in range(4):
        assert step(0xF4,{UC_ARM_REG_R3:strap,UC_ARM_REG_R4:3},2)==(0x11C if strap==3 else 0xF8)
    assert step(0x106,{UC_ARM_REG_R1:0,UC_ARM_REG_R3:0x400},2)==0x11C
    assert step(0x106,{UC_ARM_REG_R1:0x400,UC_ARM_REG_R3:0x400},2)==0x10A
    assert step(0x10E,{UC_ARM_REG_R1:0,UC_ARM_REG_R3:0x400},3)==0x10A
    assert step(0x10E,{UC_ARM_REG_R1:0x400,UC_ARM_REG_R3:0x400},3)==0x114
    assert step(0x118,{UC_ARM_REG_R1:0,UC_ARM_REG_R3:0x1000},2)==0x116
    assert step(0x118,{UC_ARM_REG_R1:0x1000,UC_ARM_REG_R3:0x1000},2)==0x11C
    return {"owner_code_length":len(code),"PMU_OTP_branch_controls":14,
            "PMU_rev_zero_vs_nonzero_consequential":True,
            "OTP_size_strap_resource_and_ready_consequential":True,
            "isolated_instruction_fixtures_only_no_MMIO_value_returned":True,
            "no_OTP_readiness_or_contents":True}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("archive", nargs="?", type=Path)
    ap.add_argument("--synthetic-only", action="store_true")
    args = ap.parse_args()
    assert UNICORN_VERSION == "2.1.4", "revalidate different engine version"
    print(json.dumps(synthetic_engine_test(), sort_keys=True))
    synthetic_clock_request_test()
    if args.synthetic_only:
        return
    if args.archive is None:
        ap.error("exact owner archive is required")

    for code in owner_images(args.archive):
        strict = run_entry(code, {})
        assert strict["stop"] == (UC_MEM_READ_UNMAPPED, 0x18000000, 4,
                                  strict["entry"] + 1)
        assert strict["msp"] == 0 and strict["r0"] == 0x18000000
        print(json.dumps({"owner_code_length": len(code), "reset_vector": hex(strict["entry"]),
                          "strict_instruction_count": len(strict["trace"]),
                          "first_unsupported_read": hex(strict["stop"][1]),
                          "no_ROM_or_device_model_supplied": True}, sort_keys=True))
        reference = None
        cases = 0
        clock_reference = None
        for count in range(5,16):
            for package in (0,1):
                for revision in (0,15):
                    for core_rev in (0,0x700F):
                        regs = candidate_registers(count,package,revision,core_rev)
                        got = run_entry(code, regs)
                        assert got["stop"][0] in ("blocked_write", UC_MEM_WRITE_PROT)
                        assert got["stop"][1:3] == (0x180021E0,4)
                        assert got["attempted_writes"] == [(0x180021E0,4,0x21)]
                        assert got["reads"] == [0x18000000, *CORE_TYPES.keys()]
                        assert (got["r8"],got["r9"],got["r10"]) ==                             (0x18002000,0x18002F00,0x18003000)
                        assert got["msp"] == 0
                        if reference is None:
                            reference = (got["trace"],got["stop"])
                        else:
                            assert reference == (got["trace"],got["stop"])
                        later=run_entry(code,regs,allow_clock=True)
                        assert later["clock_request_writes"]==1
                        assert later["force_alp"] and later["force_hwreqoff"]
                        assert later["attempted_writes"]==[(0x180021E0,4,0x21)]
                        assert later["reads"]==got["reads"]
                        assert later["stop"][:3]==("unsupported_read_before_execution",0x18000604,4)
                        assert later["trace"][-1]==later["stop"][3]
                        if clock_reference is None:
                            clock_reference=(later["trace"],later["stop"])
                        else:
                            assert clock_reference==(later["trace"],later["stop"])
                        cases += 1
        assert cases == 88
        print(json.dumps({"owner_code_length": len(code),
                          "candidate_cases": cases,
                          "invariant_trace_instructions": len(reference[0]),
                          "first_unsupported_write": hex(reference[1][1]),
                          "write_pc": hex(reference[1][3]),
                          "SB_scan_found_ARM_and_SOCRAM": True,
                          "no_ready_or_ROM_fabricated": True,
                          "no_runtime_WLAN": True}, sort_keys=True))
        print(json.dumps({"owner_code_length":len(code),"candidate_clock_cases":cases,
                          "ALP_request_and_disable_hw_request":True,
                          "invariant_trace_instructions":len(clock_reference[0]),
                          "next_unsupported_PMU_read":hex(clock_reference[1][1]),
                          "read_pc":hex(clock_reference[1][3]),
                          "no_PMU_revision_or_clock_ready_supplied":True},sort_keys=True))
        print(json.dumps(pmu_branch_control(code),sort_keys=True))


if __name__ == "__main__":
    main()
