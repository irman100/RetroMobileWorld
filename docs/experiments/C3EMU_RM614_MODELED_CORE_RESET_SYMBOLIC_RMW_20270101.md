# Explicit BCM4329 candidate: masked core revision, reset and symbolic RMW

This is a detached extension of the earlier modeled F1 research control,
NOT a fitted Nokia chip identification, actual device ARM/PLL execution,
firmware download, WLAN boot or Internet. The default candidate scope
still ends at the earlier identification boundary. The new scope must be
selected explicitly by the exact-owner-archive manual example. No
third-party driver code, binaries, proprietary firmware or raw trace is
included.

## Public evidence

- Broadcom's published GPLv2+exception Sonics backplane register header:
  <https://android.googlesource.com/kernel/msm/+/b25668b0a8d7683319d5d8210b417dbb205d1c7f/drivers/net/wireless/bcmdhd/include/sbconfig.h>.
  The SBIDHIGH core-code bits (0x8ff0 shifted by 4), revision bits split
  between 0x000f and 0x7000, latter shifted by 8, Broadcom SB vendor
  code 0x4243; target state low/high, initiator state locations/fields.
- Public Linux/Broadcom GPL driver for BCM4329 core addresses/RAM and
  revision extraction already cited in
  C3EMU_RM614_EXPLICIT_BCM4329_MODELED_F1_20270101.md. Its SB-core reset
  routine corroborates reset asserted with clock enable and forced gated
  clocks, writing zero to TMSHIGH when SERR is set, then clearing
  initiator error/timeout flags. The exact original guest sequence is
  narrower/different; no unknown asynchronous error or busy value is
  inferred.
- Public Linux SSB register definitions:
  <https://android.googlesource.com/kernel/common.git/+/73287a43cc79ca06629a88d1a199cd283f42456a/include/linux/ssb/ssb_regs.h>.
  TMSLOW offset 0xf98, TMSHIGH 0xf9c and IMSTATE 0xf90; clock enable
  and forced gated clocks/reset flags, SERR and initiator error/timeout
  flag meanings.
- Broadcom public GPLv2+exception chipcommon register layout:
  <https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/include/sbchipc.h>.
  The PMU chipcontrol selector/data registers are at +0x650/+0x654.
  Their actual board-dependent default values are not specified here.

The published register facts and exact original guest instructions
independently agree. No specific actual BCM4329 chipcommon core revision
was established after searching the primary datasheet and public driver,
which reads the value from hardware rather than using a literal. Thus
the model knows chipcommon core code 0x800 and vendor0x4243 for the
explicit candidate but keeps all revision bits unknown. No arbitrary
revision is substituted as hardware data.

## Bounded state and original guest execution

Manual test selector:
    RM614_MODELED_CORE_ONLY=1 python3 scripts/run_rm614_spi_probe.py <exact-owner-archive> <built-example>

Four fresh conditional controls (explicit package 289/182 × two opposite
unknown-bit representatives) execute the prior original F0 and modeled
F1 prefix, then all actual native operations below. The original code
parses the masked chipcommon SBIDHIGH read and stores the reconstructed
revision (same split-mask formula as the public header). The next
operation does not depend on its value. The model returns known core
code/vendor bits, unknown revision bits only represented in the manual
adapter. It cannot infer a physical revision.

- Original guest sets candidate ARM core TMSLOW 0x18002F98 = 0x30001:
  validated modeled reset asserted, clock enable and force gated clocks.
- Original guest writes 0 to TMSHIGH 0x18002F9C (SERR clear request).
- The intervening original veneer 0x804AE258 resolves to a pure boolean
  helper reading the caller+0x470 field and setting SPI object's +0x7c
  through its original virtual method. Both non-null/zero scratch flag
  variants were verified; it is not modeled as an OS delay.
- Original guest writes 0 to **SBIMSTATE 0x18002F90**, distinct from
  TMSHIGH (native adjusts the literal by -0xC). The model records the
  initiator error clear request without introducing a live idle/error
  status or releasing ARM reset.
- Original guest sets chipcontrol selector 0x18000650 = 1, then reads
  0x18000654. All 32 data bits remain unknown. The manual adapter records
  exactly the test representative actually sampled by native read.
- For the candidate low16 chip ID 0x4329, the original guest's following
  read-modify-write is an **identity write**, because its modifying branch
  is specific to a different ID. It writes exactly the data it just
  received. The detached model requires the matching temporary symbolic
  token; no new chipcontrol bits become known, and this is not an actual
  PMU/PLL/frequency configuration. The token cannot be reused or created
  without the completed measured-sample control.

All four pass with 105 F1 halfword clocks (162 including conditional F0).
The package branch and helper flag produce their expected small
instruction-count variations, but each emitted command after SBIDHIGH,
reset-state evidence and next state agree. Native per-operation polling:
SBIDHIGH read TX20/RX8 169/72 instructions; 32-bit writes TX8/RX4 67/36;
chipcontrol read TX20/RX8 169/72. No ARM code executes; reset remains
asserted, ALP-only remains modeled and HT remains unavailable.

All stop at the actual next native state 0x36: F0 bus-control read
addr0 width1, with no such clock sent. F0 control readback after wake
and the host speed programming must be addressed as a separate
documented/conditional model; do not infer a wake latch or re-request
behavior merely to pass initialization. Full physical connection still
requires subsequent real device register, RAM/firmware load and
execution semantics, interrupt/mailbox/F2 transport and host network
boundary. No external networking.

The unit scope test checks known core ID mask versus unknown revision,
validated reset flags, distinct error clear commands, required selector
and exact one-shot identity token; prior ID-only scope, failure/no-target
tests remain unchanged.
