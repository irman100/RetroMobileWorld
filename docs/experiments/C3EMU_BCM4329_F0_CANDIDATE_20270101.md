# Detached BCM4329 Function-0 candidate: independent evidence and scope

This is a register-level research model of a **candidate silicon family**; it is
not an attached Nokia WLAN device and is not a physical line or target model.
No production code constructs it. There is no SPI target implementation, guest
RX-ready change, chip-ID reply, clock-ready/interrupt invention, or Internet.

## Primary provenance and limitations

- Broadcom manufacturer datasheet 4329-DS105-R, dated 2010-12-03 (publicly
  distributed PDF by DigiKey, SHA-256
  `7c8ae70f36b1ce7e08d064d4965884eb9eb30e31d5df7e5434029fd3ad3bab24`):
  <https://media.digikey.com/pdf/Data%20Sheets/Cypress%20PDFs/BCM4329_RevF_Sep19%2C2016.pdf>.
  Printed pages 54–61, especially Fig. 18 on 56, Figs. 19/20 on 57–58 and
  Table 7 on 60–61. The diagram defines raw length zero as 2048 bytes; F1
  has a 64-byte limit; F2/F3 permit 2048-byte packets. It identifies the F0
  test pattern, bus-control reset bits, response-delay and status configuration,
  interrupt masks and scratch test register. The command-phase MISO bits
  have no specified meaningful response in Fig. 19; its normal write-read
  gives data only after the command and configured delay. It does not define
  the actual Nokia INIT1 synchronization burst's electrical sample levels.
- Public mainline Linux Broadcom Bluetooth driver assigns UART HCI subversion
  0x4217 to BCM4329B1: <https://github.com/torvalds/linux/blob/master/drivers/bluetooth/btbcm.c>.
  The public BCM4329 code name in the owner archive is corroborating evidence,
  not a direct read of this subversion from a populated board.
- Independently read the exact user-owned MCUSW in RAM. Each of its two WLAN
  IDB code sections has exactly one aligned 32-bit literal 0x4329, with two
  actual PC-relative loads and comparison branches per section (code-relative
  0xC7A/0xC8A → 0xDAC; 0x282/0x292 → 0x3B4). Neither code section names a
  model in ASCII; the identical 320-byte NVMEM contains no explicit candidate
  chip ID. This supports family-aware firmware logic, not physical identity.
  Public linux-firmware metadata for the current brcmfmac4329-sdio.bin gives
  size 253748, blob ID d4c4560cddbc305afae1f92b43fa105d45fd9d5a, unlike the
  owner IDB code sections (239108/197106 bytes). Metadata only; no binary was
  fetched or substituted. <https://gitlab.com/kernel-firmware/linux-firmware/-/blob/main/brcm/brcmfmac4329-sdio.bin>.
- FCC QTLRM-614 public internal-photo filing is exhibit 1258553 (also IDs
  1258537, 1258523, 1258497), listed as not confidential, 430649 bytes, published
  file SHA-256 861ea6e0fefc37c54030b12a3cc76db8d6bde8307ad8e2112918d82ae55529a9.
  <https://fccid.io/QTLRM-614/Internal-Photos/Internal-photos-1258553>.
  Only exhibit metadata was accessible; both public content-addressed mirrors
  returned HTTP 403 for the PDF. No chip marking was obtained. Confidentially
  marked service documents were excluded from this independent work.
- Newer CYW43 public driver (MIT, not copied into this project) independently
  corroborates the test pattern/register family and the existence of mode-
  specific packing: <https://github.com/georgerobotics/cyw43-driver/blob/main/src/cyw43_spi.h>,
  <https://github.com/georgerobotics/cyw43-driver/blob/main/src/cyw43_spi.c>.
  It is not proof of RM-614's exact serial halfword order.

## Implemented, deliberately bounded

The `Bcm4329F0` object represents table-7 reset settings. It distinguishes
logical register widths and data values from physical transmission. The
observed guest INIT2 logical header selects the documented 32-bit F0 read-test
pattern. The model accepts the four observed configuration writes (control
0x80/0x90, response delay 0x10, status flags 7, interrupt enable 0x20BF), stores
only the host-written latch/configuration, and supports ordinary read/write
scratch. Reserved writes, unknown widths and all F1/F2/F3 accesses fail
explicitly and may not produce a response. After the wake bit is written,
actual clock, IRQ and FIFO state and wake-control readback are unsupported;
reset-only dynamic values must not be passed off as live hardware status.
There is no guessed chipcommon value. Register endian/16-bit or 32-bit mode
are exposed as configuration; numeric values are never converted into Nokia
physical MISO words. Multi-register bursts and narrower physical padding are
not assumed.

For a normal **32-bit logical F0 write-read** only, the detached phase plan
requires a full 32 command clocks plus the configured response delay before
data can be considered eligible. At reset, delay applies to F1 only, so F0
has no configured delay; the logical test data and status-trailer widths are
32 bits each, consistent with the actual guest's requested 8 RX bytes. The
status phase emits no fabricated live value. All-zero raw header preserves
its documented length semantics; it does not reinterpret the special eight-
zero INIT1 burst as a standard request. The documented clock/CS behavior and
actual guest transport still need joining; no automatic attachment is added.

## Tests

`cargo test --release --no-default-features bcm4329_f0::tests` exercises reset
registers, actual guest headers/writes, no unsupported-function responses,
write protection, register width checks, reset, endian and status/delay modes,
logical command/data boundaries and rejection of the ambiguous all-zero
command. All tests are offline and use no proprietary bytes.

Next: establish actual host clock-complete versus meaningful protocol sample
semantics. The original guest writes one full-duplex halfword at a time and
reads/discards the returned word before the next; the chip cannot respond with
valid read payload before the full command and delay. Candidate tests must
therefore distinguish an explicitly modeled sampled-but-unspecified write-
phase word from real protocol payload, not assert automatic RX-ready or
invent a response for an absent endpoint. Actual MISO shift order and chip
revision, reset and crystal clock timing, F1/backplane and F2/SDPCM still need
independent evidence. The user-owned code/NVMEM stays in private memory only.
