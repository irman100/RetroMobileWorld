# Detached clock-domain evidence model: first relevant unknown

This is an independent conditional reasoning model and unit-test fixture,
NOT a gSPI target, an emulator timing fix, a hardware or OS-ready source,
a fitted BCM4329 proof, or Internet. It is not attached anywhere.
The exact-owner-archive controls in
C3EMU_RM614_RETAINED_DELAY_IRQ_CLOCK_GATE_20270101.md already established
that the guest's first dynamic availability comparison actually consumes
both F1 clock bits, unlike its early scratch F0 receive values.

## Verified source facts

- Public BCM4329 data sheet 4329-DS105-R, page 59 (source/hash given in
  C3EMU_BCM4329_F0_CANDIDATE_20270101.md): test signature establishes
  out-of-reset within the candidate hypothesis; wake triggers PMU clock
  request; crystal startup is assumed stable by 8 ms; the host should
  wait a little longer than 8 ms following the test pattern and provide
  the crystal-frequency setting before PLL lock. PLL lock leads to a
  chip-active interrupt. No exact board PLL-lock time was established.
- Broadcom public GPLv2+exception legacy register facts in
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/sbsdio.h>
  (blob 0196257699eb99d0d709a8d3b0b3035a42a55e9a) independently describe
  address 0x1000e, ALP/HT requests and availability, with bits 6/7 reversed
  in core revision 8. No source identifies which order the actual phone
  hardware uses.
- Exact owner guest: after F0 configuration the next native state 0x21
  reaches an OS wait callback; later independent state constructors
  request F1 write 0x1b, then read one byte from 0x1000e. Native parser
  comparison is specifically (value & 0xc0) == 0x40. Four scratch values
  proved all combinations of the two bits. No F1 clock traffic or
  OS-wait completion was simulated.
- Earlier timer findings require care: an OS wait literal or guest ticks
  cannot be identified as physical microseconds simply by comparing a
  plausible number. This model takes *explicit* elapsed microseconds,
  not emulator ticks, CPU instructions, or OS timer values.

## Model boundaries

Power session, explicit verified/test signature observation, wake intent,
physical/conditional elapsed time, request intent and separately accepted
*conditional* F1 transaction, crystal evidence, actual crystal-frequency
programming observation and PLL-lock observation are separate pieces of
state. Recording a constructed request does not accept the F1 write; that
write's own status is unresolved. Advancing time alone does not make
ALP/HT ready. The >8ms gate is only for the documented minimum wait and
explicit conditional datasheet crystal assumption, not an automatic
stability event. No PLL lock deadline is fabricated. A cold unprogrammed
candidate can conditionally exclude PLL-ready before required programming;
a retained-state candidate cannot use that inference. Neither initial
timing hypothesis proves the real device power state.

The output is a known-mask/value for availability bits only, with
provenance for both fields, not a complete F1 register or SPI status.
A conditionally accepted ALP request plus explicitly assumed/observed
crystal stability yields a conditional ALP-only prediction in a cold,
unprogrammed hypothesis. The guest branch prediction is:
- Normal ALP bit6/HT bit7: conditional ALP-only 0x40 matches.
- Revision-8 reversed mapping: conditional ALP-only 0x80 does not match.
- Both clocks available 0xc0 does not match either way.
- Retained starting state without observed PLL condition: HT remains
  unknown; matching the actual comparison cannot be concluded.
- Cold before actual or assumed crystal evidence: at best HT conditionally
  unavailable, ALP unknown. No success bit can be inferred solely from
  the timeout.

The observation methods are for explicit factual or declared hypothetical
events supplied by a separate test. A candidate result in another manual
experiment is not an observation of the phone. The model is never called
from normal guest boot and cannot produce bus data.

## Remaining evidence / next practical measurement

The first dynamic gate needs the actual F1 write completion and
availability readback, plus the relevant board/PLL startup and actual
clock-bit order. The host wait callback's unit and dispatch outcome
must be verified in real execution; then capture request/response
semantics and time relative to wake/test signature, oscillator/frequency
programming and IRQ behavior. The public facts do not establish those
values for the user's fitted device. Do not choose a bit order because
it makes the scratch parser pass, invent clock lock or chip ID, or
bypass OS scheduling. Full physical WLAN bring-up additionally needs
backplane/firmware/mailbox/packet behavior and host network bridging.

Four focused offline tests cover the timer-only negative control, both
bit-order hypotheses at conditional ALP-only and explicit PLL observation,
retained-state uncertainty, and power/reset/invalid-time/request gates.
