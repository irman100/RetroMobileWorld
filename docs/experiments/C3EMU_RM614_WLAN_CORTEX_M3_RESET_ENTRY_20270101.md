# Independent actual WLAN Cortex-M3 reset-entry proof

Research-only source, after exact host code + generated variables/token
tree `34799ad19630eeb9154426976f19825a211a92cb`. No stable APK,
production target attachment, actual board identity, real RF/Internet,
or ROM/unknown hardware substitution. Independent CPU entry fixture is
not evidence the actual root host emulator released ARM or completed
the next OS callback.

## Primary evidence and pinned toolchain

- [BCM4329 public data sheet, 4329-DS105-R, page47](https://media.digikey.com/pdf/Data%20Sheets/Cypress%20PDFs/BCM4329_RevF_Sep19%2C2016.pdf):
  WLAN CPU is Cortex-M3 (ARMv7-M, Thumb-2), not the distinct Bluetooth ARM7TDMI.
- [Broadcom/Linux brcmfmac chip.c](https://android.googlesource.com/kernel/common/+/3a8a670eeeaa40d87bd38a587438952741980c18/drivers/net/wireless/broadcom/brcm80211/brcmfmac/chip.c):
  explicit BCM4329 SB interconnect is 0; core base layout chipcommon
  0x18000000, D11 0x18001000, ARM CM3 0x18002000, SOCRAM 0x18003000,
  SDIO 0x18011000. No exact physical revision is inferred.
- [Public Broadcom chipcommon definitions](https://android.googlesource.com/kernel/msm/+/b25668b0a8d7683319d5d8210b417dbb205d1c7f/drivers/net/wireless/bcmdhd/include/sbchipc.h):
  chip ID/revision/package/core count/interconnect bitfields.
- [Linux BCMA core-code definitions](https://android.googlesource.com/kernel/common.git/+/73287a43cc79ca06629a88d1a199cd283f42456a/include/linux/bcma/bcma.h):
  D11 0x812, ARM CM3 0x82A, SOCRAM 0x80E, chipcommon 0x800.
- [Broadcom legacy RAM-boot host driver](https://android.googlesource.com/platform/hardware/broadcom/wlan/+/froyo/bcm4329/src/dhd/sys/dhd_sdio.c):
  host download finish resets ARM for RAM boot.
- [Official Unicorn 2.1.4 PyPI](https://pypi.org/project/unicorn/2.1.4/),
  [upstream GPLv2 license](https://github.com/unicorn-engine/unicorn/blob/2.1.4/COPYING).
  Official Linux x86-64 wheel `unicorn-2.1.4-cp37-abi3-manylinux_2_17_x86_64.manylinux2014_x86_64.whl`
  SHA256 `9d6e6dea140560de4ebd8446661f7ef84a357d428c14a3ef09dacd306ec8c239`
  matches official PyPI JSON. Wheel solely local, not distributed.
  PyPI metadata labels bindings BSD, upstream engine is GPLv2.

**Important Unicorn 2.1.4 model selection issue:** setting deprecated
MCLASS mode together with requested CPU model returned Cortex-M33
(model11) even when M3 was requested. Thumb mode with explicit CPU
selector before map correctly reads back Cortex-M3 model8; synthetic
MOVW/MOVT + PUSH/POP tests exact register value and MSP preservation,
whereas explicitly selected Cortex-M0 rejects the Thumb-2 MOVW.
No use of C3 host ARMv5 core as a substitute for this independent M3.

## Bounded entry results

Both exact owner type2 sections have valid 16-word vector table
structure: vector0 MSP=0, reset Thumb vector 0xB91 / 0x199 and
remaining 14 Thumb vectors within respective image. No invented stack.
Actual firmware begins without stack access. Map only verified code
bytes read/executable and no NVRAM or uninitialized SRAM in this
entry-only scope. No missing register or ROM read is automatically
mapped. All peripheral-backed pages are read-only and every read
is allowlisted. Unknown page-tail/other RAM reads or fetches stop.
Any attempted write stops before accepting it.

Strict no-hardware tests actual 2 instruction prefix: load literal
0x18000000 then unsupported 32-bit chipcommon ID read. No missing ROM
fetch before that point.

For separate explicit **BCM4329 SB candidate** control, use only
publicly documented type0, chip ID0x4329, two package alternatives,
enumerated count5..15 (at least five documented cores; exact hardware
count unknown), chip revision reps0/15, split SBIDHIGH revision reps
0/0x700F. These are trial unknown-bit representatives, not physical
ID values. Chipcommon/D11/ARM/SOCRAM core IDs supplied on allowlisted
SBIDHIGH read locations only; no other register values. Actual firmware
reads chipcommon ID, scans these four core-ID registers, finds ARM and
SOCRAM bases and establishes ARM configuration pointer. In both exact
images, all 88 cases (176 total) have invariant 101-instruction trace
and stop before first unsupported write:

| Type2 bytes | Reset vector | Stop PC | Unsupported address |
|--:|---:|---:|---:|
| 239108 | 0xB91 | 0xC58 | 0x180021E0 |
| 197106 | 0x199 | 0x260 | 0x180021E0 |

Actual attempted value is structural constant 0x21, width32. Protected
mapped backing remains untouched; no write accepted. MSP still zero,
and ARM/SOCRAM bases verified by register state. Actual physical
core revision, core count, clocks, ARM register behavior and ROM
still unknown. Next dependency is the ARM core register at offset
0x1E0; do not bypass it or make up a result.

Run locally with exact pinned Unicorn and exact verified owner archive:
```
python3 scripts/probe_rm614_wlan_cortex_m3.py --synthetic-only
python3 scripts/probe_rm614_wlan_cortex_m3.py <owner_RM-614.zip>
```
No network API or firmware output in either probe.
