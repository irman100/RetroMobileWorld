# Explicit BCM4329 model: clock domain, F1 window and partial candidate ID

Detached research only. No original C3 device is available. This is a
named hypothetical BCM4329 candidate, **not** an identification of the
fitted Nokia part, an exact electrical/timing reconstruction, a working
WLAN initialization, or an Internet connection. The strict candidate,
earlier symbolic controls and normal/no-target emulator remain unchanged.
Only the manual source example explicitly attaches this model. No firmware,
driver source, network traffic, binaries or raw traces are included.

## Primary public evidence

- Broadcom BCM4329 data sheet 4329-DS105-R, 2010-12-03, pp.59,67,120
  (source/hash in C3EMU_BCM4329_F0_CANDIDATE_20270101.md): initial
  test signature, wake, crystal startup and frequency programming,
  default selected reference 38.4 MHz, default CLK settling 8 ms,
  PMU programmable timing/dependency order. Other frequencies require
  driver support and validation; the actual Nokia reference is unknown.
- Broadcom's GPLv2+exception legacy register description:
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/sbsdio.h>.
  F1 addr 0x1000e clock-control/status, ALP/HT request and availability
  including reverse availability order in core revision 8; F1 window
  latches 0x1000a..c, low latch bit7, 32KB window and bit15 32-bit
  backplane access flag.
- Broadcom GPLv2+exception chip-family and package definitions:
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/bcmdevs.h>.
  Explicit BCM4329 model has chipcommon ID 0x4329, package variant
  289-pin ID0 and 182-pin ID1. These are not proof of the device's
  actual ID/package.
- Broadcom GPLv2+exception chipcommon and enumeration layout:
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/sbchipc.h>
  (chip ID low16, revision bits16..19, package bits20..23, other
  fields upper); <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/hndsoc.h>
  (enumeration base 0x18000000).
- Public Broadcom/Linux driver source:
  <https://android.googlesource.com/kernel/common/+/450783747f42dfa3883920acfad4acdd93ce69af/drivers/net/wireless/brcm80211/brcmfmac/sdio_chip.c>.
  Independent BCM4329 RAM size 0x48000, ARM core at 0x18002000,
  SOCRAM 0x18003000 and SDIO core 0x18011000. It reads core
  revision from SBIDHIGH, not a fixed constant.
- Broadcom GPL public DHD driver:
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/dhd_sdio.c>.
  It distinguishes ALP-only initial setup, PLL programming and
  firmware/NVRAM download over the established backplane.
  Firmware loading requires actual address-window/core/memory and
  device execution behavior; no firmware was downloaded or substituted.

No GPL or proprietary implementation code is copied or adapted. This is
independently written scoped model code backed by the above protocol facts
and the original owner firmware's bounded call/descriptor observations.

## Model and boundaries

The named profile deliberately chooses the published default reference,
an oscillator that satisfies the documented 8 ms default settling
assumption (strict host wait >8 ms from the test signature), or an explicit
never-starts failure. The normal and reversed bit-order hypotheses are
separate. PLL does not become ready until an explicit valid reference
configuration event and elapsed *model* lock delay; no precise physical
PLL delay has been established. The lock-delay parameter is an explicit
test hypothesis, or NeverLocks. No PLL programming or lock completion was
claimed for the actual Nokia guest. Advancing the model time does not
change any host OS timer or substitute a real OS callback.

The manual F1 trial starts only after the previous native conditional F0
prefix (57 clocks; actual logical wake/delay/status configuration and
FEEDBEAD comparison), then explicitly sets candidate model elapsed time
for the independent subsequent constructor. No OS wait unit or actual
completion is claimed. The detached F1 object accepts only clock CSR
control/read, documented window latch writes and a single aligned word
read of candidate chipcommon ID. It requires power, CS, correct mode,
exact command/width and valid logical prefix. Window latches begin
unknown and commit only after complete writes. The short accepted
serialized F1 writes cannot overflow the modeled one-request transaction;
only the corresponding current-write overflow bit2 is known clear.
All other status fields stay masked unknown. Clock CSR byte is a model
prediction under the explicit profile (upper padding unknown); ID
low16 is known only for the selected model. Upper ID fields stay unknown,
except package bits when one documented package alternative is explicitly
selected. No physical chip identity, revision or core count is asserted.
Unknown representatives are only emitted by the manual test adapter.

## Actual original guest controls

Run:
    RM614_MODELED_F1_ONLY=1 python3 scripts/run_rm614_spi_probe.py <exact-owner-archive> <built-example>

11 original-guest trials were verified, including actual native F0 prefix,
F1 poll primitives and the native parsers. In the 4 unknown-package
positive controls (varied unknown bits and two F0 initial timing hypotheses),
the chosen normal-order modeled oscillator has ALP-only after explicit
10ms *model* time. Original native clock request/read executes write
50/read36, then write169/read54 instructions. The native availability
comparison permits backplane setup. An explicit invalid window-cache
fixture deliberately causes the three native 0x1000a/b/c latch
transactions, with model base becoming 0x18000000 only after all three
write completions. The actual next native F1 read obtains candidate
low16 ID 0x4329 and arbitrary upper-bit representatives, and the native
chip identification accepts it. Native decoded RAM-size calculation
0x48000 independently agrees with the public driver. Each has 47 F1
halfword clocks, 104 including prior conditional F0.

The first consequential unknown is the package nibble (bits 20..23) at
original comparison 0x80429702; 78 native instructions from chip-ID
completion to this exact boundary. The unknown-package experiments stop
there. Separate explicit **documented** package hypotheses (289-pin ID0
and 182-pin ID1, two varied revision/other unknown upper-bit policies
each) proceed through the actual branch in 83 and 85 instructions
respectively and construct the same requested next read 0x18000FFC
(chipcommon SBIDHIGH/core revision). That command is never sent; no
core revision is invented. Actual revision and all non-package unknown
upper bits remain masked in both alternatives.

The three negative modeled profiles (rev8 bit order, never-starts
oscillator, and exactly 8000us rather than >8ms model elapsed) reach
the original rejecting clock comparison in 47 instructions, with no
backplane transactions. Unit tests also cover explicit never-lock PLL,
no clock-ready before valid reference programming, explicit lock-delay
model, unknown window latches, invalid/truncated write, no responses
when unpowered/deselected, and package-only masks not assigning
revision or other bits.

## Next evidence gate

Public register definitions identify the requested next register and the
candidate core addresses/RAM capacity, but the exact native core revision
value, PMU revision/register configuration and subsequent clock/firmware
behavior have not been modeled. Investigate these documented candidate
variant constraints, then actual guest PMU/backplane operations before
modeling reference programming, firmware load, firmware CPU execution,
mailbox, F2 packet transport or host connectivity. Do not choose revision
or timing merely to make a branch pass. No packet/IP/Internet claim.
