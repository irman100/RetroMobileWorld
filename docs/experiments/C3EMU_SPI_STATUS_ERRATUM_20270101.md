# RM-614 SPI status-mask correction and IDB format evidence — 1 January 2027

This is new evidence correcting the bit numbers in the 9 November 2026
SPI host contract. The original trace and chronology remain intact.
The prior physical run is not described as a successful WLAN test.

## Source and bounds

- User-provided RM-614 Phoenix archive SHA-256:
  `5239534da21345e5fc7bc1fbe5277f7d25a7798e9196742fcc77dc5d34445b11`.
- MCUSW 08.71 named executable FPSX region, flash base `0x00420000`,
  guest base `0x80130000`, length `0xDBD200`, reconstructed payload SHA-256:
  `822cc1004aa946207b34a4d2e1330a2912d55c074161fd080604baa1c8f95e02`.
- Reconstructed locally with the existing FPSX parser; instruction decoding
  performed with Capstone 5.0.6 in Thumb mode. No firmware bytes are included.

## Host-controller correction

For 32-bit Thumb LSLS, source bit (31 - shift) supplies the N flag.
For a zero-extended byte shifted left by 31, only source bit 0 can survive
and produce a nonzero result. The prior model assigned incorrect bit numbers.

| Firmware PC | Observed operation and control flow | Correct mask |
|---|---|---|
| 0x8073A838–0x8073A83C | Read byte +0x0C; shift left 30; BPL repeats; success gates TX data write | TX ready 0x02 |
| 0x8073A852–0x8073A856 | Read byte +0x0C; shift left 29; BPL repeats; success gates RX data read | RX ready 0x04 |
| 0x8072BB4A–0x8072BB52 | FIFO-drain helper: read DATA, read +0x0C, shift left 29, BMI loops backward | RX ready 0x04 |
| 0x8072BB2C–0x8072BB30 | Read byte +0x18, shift left 31, BEQ skips overrun reporting; write 1 to +0x20 on other path | overrun 0x01 |

The old TX-only 0x04 status in the documented physical capture asserted the
driver's actual RX bit. Because the targetless FIFO remained empty, reads
returned zero and the drain loop did not terminate. This explains the
previous repeating signature without any invented Broadcom data. The
corrected targetless enabled status is 0x02; with genuine queued RX data it
is 0x06. The firmware's RX-exchange routine has a separate bounded wait,
not equivalent to the unbounded FIFO drain helper.

The new tests assert literal values and the observed Thumb flag conditions
so an incorrect model constant cannot make the tests trivially pass.
Physical firmware behavior after correction has not been verified. No
target device, scan, association, or packet path is implemented.

## Broadcom IDB container and supported family, not board identity

The firmware's BcmWha initialization routine at 0x804296BC–0x80429722
extracts the 16-bit chip ID from the returned chip register, and accepts
0x4319, 0x4325, 0x4329 and 0x4336 via four comparisons. This is a driver
allowlist and **not** proof of the exact hardware in the C3-00 module.

The IDB loader at 0x8042AE10–0x8042AF16 validates little-endian magic
0x19171513. It recognizes type 1 (NVMEM) and type 2 (code), each followed
by byte length and data rounded up to a four-byte boundary; zero type
terminates. NVMEM length is checked against 0x140. Two actual adjacent
containers pass these structural checks in the reconstructed MCUSW region:

| Container offset | NVMEM offset and length | Code offset and length | End (exclusive) |
|---|---|---|---|
| 0xA009A4 | 0xA009B0, 0x140 | 0xA00AF8, 0x3A604 | 0xA3B100 |
| 0xA3B100 | 0xA3B10C, 0x140 | 0xA3B254, 0x301F2 | 0xA6B44C |

The two NVMEM sections match by SHA-256:
`51d8029a3258062a73d97bfef01ca385f96422f97c28a0f4babd419d9fdf0e0a`.
The code sections differ; respective SHA-256:
`d4ec53a01c30c6894a80b94afbbf367172e8885a23a0446a8a4189a3e63b7f01`
and `147e57403c51591d9183c15d853f08f48e1448ff93d40dd367ff8f9790296966`.

The resource constructor at 0x802C0C46 chooses the second container
(pointer 0x80B6B100, total length 0x3034C) when its selector argument is
1. Otherwise it chooses the first container (pointer derived from
0x80B3099E + 6, total length 0x3A75C). Selector-to-chip/board mapping
remains to be established; neither device firmware has been copied or
executed here.

Next: verify the corrected host on the user's physical device via a
new bounded SPI trace; map the selector and exact board identity;
derive CS/power/IRQ and transport handshake from evidence; only then
attach a protocol-valid WLAN target. No hardcoded chip identity or
synthetic boot response is justified by this evidence.
