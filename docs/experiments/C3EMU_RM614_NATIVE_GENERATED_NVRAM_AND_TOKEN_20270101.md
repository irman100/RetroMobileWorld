# Native generated NVRAM and token: detached candidate upload completed, ARM held

After exact full code-only source tree
`1ac8f10e6bb9f8becb6d54bc36e443a93711df30`. Manual probe only. No
production model attachment, physical-chip identification, OS callback
success, device firmware execution or network. Exact owner archive is
locally verified by the existing runner. No NVRAM values, MAC/identifiers,
raw firmware or raw NVRAM hashes are published.

## Exact builder, not a raw IDB copy

Native caller+0x11c is a string builder object. At 0x804273F4 the original
allocator requests 4096 bytes, stores capacity, buffer pointer and initial
length1 and writes an initial NUL. The separate caller+0x100 context
used by 0x8042AF7E–0x8042AF8E aliases builder pointer/length at +4/+8.
The original builder from 0x8042AE90 through 0x8042AF56 appends native
constant fields and exact type1 configuration-derived fields using
0x804274DE/0x804275AE; it also formats a six-byte type1 field. We do not
publish those strings or any identifier values.

Detached scratch allocation reproduces exact capacity/pointer/length
metadata but does not run the OS allocator or later callback. Original
native builder runs with two initial fill patterns (0 and0xA5) and
64-byte canary past the original capacity. Both exact type1 configs
produce identical logical data in both patterns; the local SHA256
comparison confirms exact equality, with no digest or variable contents
printed. Both lengths are **2627** logical bytes including double NUL.
The original metadata converter rounds length to **2628**. Exactly one
aligned padding byte remains scratch-dependent and is explicitly varied;
neither value is asserted as physical. Canary unchanged. Two runs for
each source account for 1,017,416 native instructions per pair and finish
before 0x8042AF56 OS setup. Native metadata copy is also executed.

## Native complete host transfer

The full code-only native write length and hashes remain as previously
verified. Here state38's fit check is run with actual native-generated
variables pointer and rounded length, not zero-length placeholder.
Original state43 skips optional verification (both owner type1 flags
clear), places generated variables at RAM offset
0x48000 - 2628 - 4 = 0x475B8, and performs 42 actual F1 transfers,
preserving exact selected padding representative. Original generic
completion restores 0x18011000 window and enters state45. Actual token
producer 0x80429BC0 uses rounded size /4 =657 words and computes the
16-bit complemented count in high half, count in low half. Its
original caller+0x14C pointer aliases progress+0x0C, so the detached
scratch progress object is relocated into exact original caller+0x140
layout for this stage. The native producer writes last RAM word
0x47FFC, using real generic F1 descriptor, and returns to state47.
Real provider completion succeeds. It stops before OS virtual callback
at 0x80429BFE and before any ARM release.

Separate explicit native readback (not configured automatic verify)
recovers complete owner code section, complete generated variables
including the alternate alignment byte, and exact complemented word
token. Both trial configurations pass independent byte equality and
private SHA256 comparison for the variables; no variables hash,
contents or identifiers printed. Bounds are checked against candidate
0x48000 RAM, code/variables never overlap, and count token complement
and placement checked. Both model instances still have ARM reset
asserted and HT unavailable. Power cycle drops memory state.

## Next dependency: ARM release / clock and runtime

Actual state47 after provider completion invokes an OS callback through
caller+0x20 vtable slot0x18. This OS callback is not run or mocked.
Separate post-callback descriptor-constructor control follows native
window selection for 0x18002000 and constructs first ARM TMSLOW write
0x18002F98=0x30000 (native state51), then independently constructs second
0x18002F98=0x10000 (state53), followed by F1 CHIPCLKCSR read 0x1000E
(state55). Only window latch commands are shifted, never ARM release or
CSR descriptor. The actual subsequent native parser at 0x80429C68–90
checks both CSR bits6/7 set and retries against native count limit500.
Do not infer physical readiness, timer durations, actual silicon
identity, firmware execution or networking from descriptor construction.

Run locally:
```
cargo build --release --no-default-features --example rm614_candidate_f0_transport_probe
RM614_NATIVE_NVBUILDER_ONLY=1 python3 scripts/run_rm614_spi_probe.py <owner_RM-614.zip> <built_example>
RM614_MODELED_NVRAM_ONLY=1 python3 scripts/run_rm614_spi_probe.py <owner_RM-614.zip> <built_example>
```
Both exact combined code/variables/token controls verified, both
alternate padding hypotheses and release constructor controls verified.
The existing independent first-block and full-code controls remain
available separately.
