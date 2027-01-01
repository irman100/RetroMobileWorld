# Conditional native F0 initialization prefix, explicit unknown bits

This is a **detached, conditional control**, not a working hardware model.
The strict candidate and normal emulator continue to stop on unresolved
live status/extra clocks. The conditional object does not implement a
target trait; only the exact-owner-archive manual example connects a test
adapter. It does not infer fitted silicon, physical reply bits, wake-ready,
IRQ, chip ID, Internet, or complete OS initialization.

Primary references:
- Broadcom public BCM4329 data sheet 4329-DS105-R, Figs. 19/20 and Tables
  6/7, source/hash as recorded in C3EMU_BCM4329_F0_CANDIDATE_20270101.md.
- Broadcom's explicitly GPLv2+exception published gSPI driver in official
  Android kernel module source (2025, blob
  7628e8c61a06e49b8bd602340153f539a119f9eb):
  <https://android.googlesource.com/kernel/google-modules/wlan/bcmdhd/bcm4390/+/2f66b21f47d4f6ab5bd87511c894b1782d04e742/bcmspibrcm.c>.
  Its retained legacy routines corroborate the 16/32-bit word rounding,
  initial fixed-address F0 test read to avoid the first-command silicon
  issue, special zero-command resynchronization (four command plus four
  status bytes), optional retained-power response-delay mode and F1
  overflow clearing/resync. These are protocol facts, not proof of this
  phone's fitted chip or exact electrical startup. No third-party source
  code was copied or adapted.
- Broadcom explicitly GPLv2+exception published register header (2025):
  <https://android.googlesource.com/kernel/google-modules/wlan/bcmdhd/bcm4383/+/3526a8cb8e13b7a72fca642c7b6411cd69e70d87/include/spid.h>.
  The legacy IRQ bit definitions corroborate the interpretation of the
  guest's next 16-bit F0 interrupt-register request. The older preliminary
  datasheet alone does not document all clear operations. No proprietary
  historical source or binary is included or used as implementation authority.

## Model

Each observed host word advances only the bounded expected sequence, with
power/selection, exact command header and logical payload checks. Logical
register writes commit only after a complete transaction. A word is tagged
with its origin, known-bit mask and value. During the documented valid F0
write operation, the candidate's bit-2 current F1/F2/F3-write-overflow
status is clear (Table 6); the other 31 live status bits remain wholly
unknown. The ordinary F0 read status is wholly unknown. A representative
combines only the known bits with an explicitly chosen test policy and is
never a claimed actual hardware sample. The model stops on malformed or
incomplete traffic and cannot emit further words after the scope.

The early INIT2 excess clocks beyond normal reset timing are explicitly
classified as unsupported physical behavior even in this control. The
next-state experiment is conditional on their clock completion and on no
unmodeled device-state side effect invalidating the following normal F0
operations. It does not establish those physical conditions.

## Exact-archive execution

Four independent scratch trials (zero, all ones, two complementary
alternating masks) execute original high-level state callbacks and
constructors, and the original TX/RX polling helpers for all transactions
through the later test. The provider's OS synchronization is not replayed;
the fixture calls the known native completion entries after bounded
polling primitives and explicitly executes the original constructor
suffix restoring increment-address mode. It never substitutes a guest
helper return or manually installs a configured register snapshot.

All four follow identical original instruction counts:
- State 0x10 INIT1 original TX8: 67 instructions.
- State 0x11 early fixed F0 read constructor: 85; TX20/RX8: 169/72.
  Its data/status is not used to choose the next operation.
- Original increment-restore suffix: 2 instructions.
- State 0x12 F0 wake/control write 0x80: dispatch 166, TX6/RX4 50/36.
- State 0x1C delay 16: dispatch 139, TX6/RX4 50/36.
- State 0x1D status-control 7: dispatch 135, TX6/RX4 50/36.
- State 0x1E later incrementing F0 test read: dispatch 100, TX20/RX8
  169/72. Actual guest memory receives documented logical FEEDBEAD after
  the configured 16-byte delay; native comparison succeeds in every trial.
- Original next constructor (158 instructions) enters state 0x1F and
  produces F0 16-bit interrupt-register write addr 4 value 0x0099, TX6/RX4.
  It is **not sent** in this bounded scope. The strict preliminary
  data-sheet-only model rejects the write beyond its W1C bit-0 support;
  see modern GPL register definitions for a direction to refine it without
  assuming live latch state.

47 actual host halfword clocks are executed per trial. Unknown sample bits
take both values in the trials; known condition bit 2 remains only the
proven operation-class constraint for the three writes. All three
intermediate status words are actually parsed by the original native
completion code; the later test result is obtained from actual polling,
not prefilled RX. No further guest traffic is emitted. No physical
connection, clock-ready, chip identity or WLAN success is asserted.

Three unit tests verify exact bounded state progression with validated
payloads, partial status masks, actual logical delay setting, rejection
of malformed/truncated writes, no sample outside power/CS and no data
after the scope. The strict candidate and no-target regression remain
unchanged.
