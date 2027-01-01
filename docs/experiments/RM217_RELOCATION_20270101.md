# RM-217 relocation / BSE investigation (2027-01-01)

Scope: private cloud, owner-supplied RM-217 07.30 archive, SHA256 51262aa2199562fec7e2f2468fdd9f9553f3b3820c1c3ce42c922befe5fc4fb8. Source c3emu pinned 9b0d3ae2da326e109428f64d8760ea823ee1b648. No firmware payload or raw traces included.

## Observed behavior
The native NOLO TOC path now selects the MCUSW at physical 0x00320000; the normal NOLO routine sends that pointer as r2 to ROM service 6. The existing explicit diagnostic candidate-launch HLE stages the same complete image at XIP 0xF0100000 and starts at its linked entry. This is NOT verified hardware handoff. Both native and synthetic TOC diagnostics then encounter the same BSE alias-zero assertion.

The firmware entry at linked 0xF01003D0 computes an actual runtime location from PC, compares it against its linked address, and derives runtime image base. The later helper at linked 0xF0104976 uses link-time literal and actual PC to compute a relocation delta, clears the low bit, then subtracts the delta from its argument. At 0xF010432A the caller supplies linked MCUSW base; at 0xF0104330 it subtracts the returned runtime base from the linked base and passes the result into BSE mapping via stack +0x38.

## Independent bounded execution proof
New standalone diagnostic rm217-relocation-check uses the actual user-provided helper page from the FPSX in memory. It checks RM-217 07.30 image geometry and literal, maps only a 4 KiB page to each of two independently initialized CPUs, supplies the linked base, and returns to a sentinel after exactly 8 instructions. No ROM calls, MMIO, synthetic boot handoff, firmware modification, extraction or publication.

Run from the isolated probe using existing Rust toolchain:
cargo run --release --bin rm217-relocation-check -- <owner-supplied RM-217.zip>

Verified result:
- actual helper load = 0xF0100000, helper result = 0xF0100000, caller subtraction = 0x00000000.
- actual helper load = 0x00320000, helper result = 0x00320000, caller subtraction = 0xEFDE0000.
- Both returned after exactly 8 instructions. The second subtraction numerically maps MCUSW physical start to linked XIP. This is not a proof of actual ROM remap/PC or later BSE mapping success.

Interpretation: the zero-alias collision may be a consequence of current diagnostic HLE starting execution at the linked XIP value instead of the initially relocated location expected by genuine ROM/board state. It is not caused by the PPM mismatch or a malformed synthetic TOC. Do not edit firmware, force alias values, jump to physical entry via guessed secure service, or suppress BSE assertion. The observed physical pointer to ROM is not sufficient to establish the actual execution address and mapping state after ROM returns/launches.

## Exact next external evidence
1. Authoritative RAPGSM/RM-217 XTI register map/reset and bus semantics, or a legitimate non-invasive trace from an owner-controlled original handset in ordinary startup showing first access widths, values and responses to physical 0x20050004/+0x08/+0x10 and status +0x14; the trace-data aperture 0x20100000 with channel stride 0x1000. Need record whether status bit1 reflects FIFO drain/ready, reset values, and if trace writes are acknowledged.
2. Authentic legitimate boot observation or authorized documentation around NOLO ROM service 6: physical request pointer, first actually executed MCUSW PC, r0-r3/SP/CPSR, SCTLR/TTBR/DACR and relevant memory mappings just before entry, and at BSE helper/allocator. Need distinguish physical XIP, linked alias, copied image, and any relocation before BSE. Do not bypass any authentication or extract secret keys.
3. Matching VPL PPM component or authoritative explanation of existing checksum mismatch before full OS/resource verification.

Without 1 and 2, production guest boot is blocked. The isolated relocation test establishes a cause-sensitive hypothesis and reduces future hardware capture requirements. No physical device or Android runtime launch was attempted.
