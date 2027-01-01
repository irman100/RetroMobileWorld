# RM-614 Broadcom host gSPI command format and initial sequence

Date: 2027-01-01. Verified against the exact owner-provided Phoenix ZIP
and reconstructed MCUSW 08.71 region identified in
`C3EMU_SPI_STATUS_ERRATUM_20270101.md`. No proprietary firmware contents
are included. All code addresses are guest-relative unless identified as
device-code offsets.

## Firmware selects normal versus PLT IDB, not a chip ID

Further cross-references resolve the resource constructor's selector. The
normal `wlan_umac_frontend_c` typeinfo is at 0x80E64B1C; its secondary
virtual-table entry at 0x80E6CFF8 leads through a thunk at 0x802AEFA6 to
the initializer at 0x802AEEE8. That initializer calls the resource
constructor with selector 0 at 0x802AEF80–0x802AEF82 and selects the first IDB
(0xA009A4, code length 0x3A604).

The `wlan_umac_frontend_plt_c` typeinfo at 0x80E64EEC has the initializer
entry at 0x80E6E3A8 leading to 0x802AFACE. The latter passes selector 1 at
0x802AFB40–0x802AFB42, selecting the second IDB (0xA3B100, code length
0x301F2). PLT is consistent with nearby production-test diagnostics; it is
not evidence that the second image is a different chip.

The first IDB is the normal operating-mode image; both contain
BCM4329-specific conditional checks. In the normal code, offset 0xC7A
references a literal 0x4329 and compares the masked low 16 bits of
chipcommon backplane address 0x18000000. The PLT code uses the
corresponding offset 0x282. The condition appears in a specific conditional
hardware-workaround path, not a universal rejection of all other chips.
This strengthens the BCM4329-family hypothesis but does **not** establish
the exact board silicon, revision, or a device response. The host driver
still allows 0x4319, 0x4325, 0x4329, and 0x4336.

## Actual host command construction

The `WlanHalApi::BcmSpiG` typeinfo at 0x80E65850 and vtable at
0x80E71348 identify the host transport class. Read constructor 0x802C0FA4
and write constructor 0x802C106E construct a 32-bit header:

- bit 31: write (read when clear);
- bit 30: address increment flag;
- bits 29–28: function;
- bits 27–11: address field;
- bits 10–0: raw transfer length field.

The mask literal 0xF00007FF at 0x802C1208 clears the prior address field.
Serialization helper 0x802C15B6 writes the least-significant byte first
into **guest memory**. This is not yet proof of physical on-wire halfword
order, because the lower Nokia SPI driver and board signals may reorder or
frame those bytes. Nor do these data establish the special meaning, if
any, of raw length field zero.

The public BCM4329 datasheet's SPI chapter, tables and command structure
provide corroboration:
https://media.digikey.com/pdf/Data%20Sheets/Cypress%20PDFs/BCM4329_RevF_Sep19%2C2016.pdf#page=56 .
The fixed read-test register 0x14 and expected 0xFEEDBEAD value are
explicitly corroborated by actual guest instructions 0x804294EE–0x8042950E.
No response register values have been implemented.

## Executed guest constructor probe (not a chip simulation)

A fresh headless machine loads the verified owner-supplied MCUSW/PPM.
The probe supplies only a scratch BcmSpiG object in volatile RAM,
with the confirmed guest vtable, buffer pointers and default fields. It
executes the unmodified guest Thumb constructors and stops at transport
entry 0x803F9D70 before any serial word is clocked. Each invocation has a
1000-instruction limit. No target or injected reply is attached. All eight
cases passed, and actual SPI TX/RX word counts were zero in every case.

| Guest function/case | Header word in guest memory | Write value | TX bytes requested | RX bytes requested |
|---|---|---|---:|---:|
| INIT1 0x802C0F2A | Eight zero bytes, not treated as a header | — | 8 | 0 |
| INIT2 0x802C0F4E | 0x0000A004 (F0 fixed read addr 0x14, len4) | — | 20 | 8 |
| INIT3 0x802C0F78, default speed bucket 3 | 0xC0000001 (F0 incrementing write addr0, len1) | 0x80 | 6 | 4 |
| INIT3 same function, bucket ≥4 | 0xC0000001 | 0x90 | 6 | 4 |
| Normal F0 test read 0x802C0FA4 | 0x4000A004 (incrementing) | — | 20 | 8 |
| F0 write addr1 0x802C106E | 0xC0000801 | 0x10 | 6 | 4 |
| F0 write addr2 0x802C106E | 0xC0001001 | 0x07 | 6 | 4 |
| F0 write addr6 0x802C106E | 0xC0003002 len2 | 0x20BF | 6 | 4 |

The first test-read completion (0x802C0F6A) consumes the result; the
later high-level test read validates the known pattern. The header codec
does not interpret the INIT1 synchronization burst as a normal command.
Only the constructed header and write-value bytes are tested; scratch TX
buffer padding is not a claim about required physical padding values.
The RX byte requests are not actual read data.

Reproduce locally (requires the exact user-owned archive; wrapper verifies
SHA-256 and removes temporary firmware copies on return):

```sh
cargo build --manifest-path engine/c3emu-core/Cargo.toml --release --no-default-features --example rm614_gspi_header_probe
python scripts/run_rm614_spi_probe.py /path/to/owned/RM-614.zip engine/c3emu-core/target/release/examples/rm614_gspi_header_probe
```

This requires the prior metadata-inspector and runtime-probe wrapper
patches. It does not start the complete real OS or validate Internet.

## Next actual target work

- Map lower WlanSpia/SPI-controller physical 16-bit word serialization,
  transaction boundaries (CS asserted/deasserted) and clock / power / IRQ.
  The corrected host status must be used; the previously observed RX drain
  loop is no longer a valid obstacle.
- Capture the actual no-target first TX words, including the zero INIT1
  burst and test-read command, from a fresh WLAN invocation. A bounded
  observer should return no data and explicitly report missing responses.
- The exact guest then requests bus/status configuration, F0 test pattern,
  ALP availability, chipcommon identity, device-memory download and
  SDPCM/BDC control/data frames. The ALP state reads F1 address 0x1000E
  (literal at 0x80429A24), checks status bits 7:6 for value 1; the later
  HT state checks value 3. The subsequent identity read uses logical
  chipcommon address 0x18000000 via F1 backplane aperture 0x8000.
  Do not return a synthetic clock-ready value or guessed chip ID.
- Only after framing and silicon/revision are supported can a target
  model implement the real boot/register semantics and consume normal
  IDB from owner-provided memory. A passing four-byte header codec alone
  cannot stand in for this protocol or for network connectivity.
