# Two conditional initial timing hypotheses, IRQ configuration and clock gate

This extends the earlier masked F0 control, not the strict candidate or normal
emulator. No physical hardware readiness, IRQ assertion, chip ID or
successful WLAN initialization is assumed. No third-party implementation
source is copied.

## Primary corroboration and scope

The 2025 Broadcom GPLv2+exception gSPI driver and register header linked in
C3EMU_RM614_CONDITIONAL_SYMBOLIC_F0_PREFIX_20270101.md independently describe:
- the initial all-zero F1 synchronization command (32-bit command plus
  32-bit status), first-command bit-loss issue, and safe fixed-address F0
  test read; retained-power mode may require response delay for F0.
- in the legacy register map, IRQ status bit 0 (data-not-available), bit 3
  (command error) and bit 4 (data error) are clear-on-written-one. The
  published driver writes bit 7 (F1 overflow) to the same register and then
  separately resynchronizes F1. Exact owner guest 0x0099 combines those
  four request bits. This supports recording the *request*, not assuming
  that an IRQ is now inactive, a live latch cleared, or backplane settled.
- the interrupt enable register is a host-written mask.

Public Broadcom GPLv2+exception header from the 2014 Android kernel common
tree (blob 0196257699eb99d0d709a8d3b0b3035a42a55e9a):
<https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/sbsdio.h>.
It documents Function-1 address 0x1000e, the ALP/HT requests and readiness
status fields (availability in bits 6/7), and reversed bit meaning in
core revision 8. No exact revision/physical hardware availability is
established by the owner firmware's branch alone.

## Explicit hypotheses and observations

A fresh reset has F0 zero response delay; the exact early request has
extra clocks beyond that normal frame. The independent retained-16-bit
hypothesis uses an explicit 16-byte F0 delay and status-control 7 from
the same guest's prior configuration shape. Such retained state is
plausible but not measured. The modern published driver also adapts to
32-bit retained modes; those are not implemented here. The two
hypotheses are selected explicitly, never inferred from successful
guest execution. They differ only in the logical initial register
snapshot, not in readiness. Under the retained hypothesis, early
TX20/RX8 fits documented normal timing exactly; under reset it still
contains 8 halfwords of unsupported physical post-frame behavior.
The early original parser ignores both data/status for its following
command selection in either case. Initial resync status remains unknown.

Eight bounded trials (four unknown-bit masks per timing hypothesis)
execute all original F0 write/read primitives and native state callbacks.
All instruction counts match across both hypotheses. The original three
wake/delay/status writes are followed by the later F0 test actual
FEEDBEAD comparison. Original state 0x1F sends its 16-bit F0 IRQ clear
request 0x0099, followed by state 0x20 writing interrupt enable mask
0x20BF. Both are conditional valid F0 writes with only the previously
documented status bit-2 condition known; all other status bits stay
unknown. The IRQ clear request is recorded, never converted into a
live cleared latch. The strict preliminary data-sheet-only model
remains unchanged.

57 actual host halfword clocks per trial. The last native completion
executes 39 instructions, selects state 0x21, and stops at the OS
callback object dereference. No OS callback/time wait is simulated.
The F0 stage/clock counts after the earlier test are:
- state 0x1F construct: 158, TX6/RX4: 50/36.
- state 0x20 construct: 129, TX6/RX4: 50/36.
- native OS wait boundary: 39.

## First genuinely relevant dynamic hardware data

Four separate scratch-only original-guest controls, which do not
simulate the preceding OS wait or F1 write success, establish:
- Native state 0x22 constructor (112 instructions): Function-1 write
  addr 0x1000e, one-byte value 0x1b, TX6/RX4.
- Independently entering the later constructor (76 instructions) reaches
  state 0x24, Function-1 read same address one byte, TX20/RX6.
- The original data parser and availability comparison execute 47
  instructions with each scratch value. The condition (value & 0xc0)
  == 0x40 is true only with that exact availability pairing, false for
  0x00, 0x80 and 0xc0. These are test inputs, not emitted hardware
  responses; no F1 clocks are sent in the controls. The early F0
  invariance that justified symbolic samples does not justify assigning
  these actually consumed live clock bits.

The public BCM4329 data sheet page 59 describes crystal/PLL startup:
wake request alone does not establish readiness; the host should wait
slightly longer than the specified 8 ms crystal startup assumption after
the test signature and provide crystal frequency settings before PLL
lock/awake signaling. The actual guest OS delay literal 0x2710 is not
translated into physical milliseconds here. No physical event or chip
clock order is established; this is the next independent model/evidence
gate. Do not force bit 6, bypass the OS wait, or assume successful
networking.

Run the expanded manual control separately:
    RM614_CONDITIONAL_ONLY=1 python3 scripts/run_rm614_spi_probe.py <exact-owner-archive> <built-example>
The standard manual probe preserves the previous independent controls.
