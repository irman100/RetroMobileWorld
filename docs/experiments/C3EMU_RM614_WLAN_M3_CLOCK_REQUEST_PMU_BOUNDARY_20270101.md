# Independent M3 ARM clock request, unresolved PMU/OTP boundary

After exact M3 entry proof source tree
`186e221abba45270445a6775a04c9e5b59fdaa23`. Detached independent
Unicorn 2.1.4 research only, no physical silicon identification,
production attachment, host OS callback success, ROM substitution,
external network, OTP contents or readiness assertion.

## Primary evidence

- [Original Broadcom BCM4329 public GPL hndsoc.h, Froyo](https://android.googlesource.com/platform/hardware/broadcom/wlan/+/froyo/bcm4329/src/include/hndsoc.h):
  common core clock-control/status register at 0x1E0; force ALP bit0,
  force hardware request off bit5; separate ALP/HT availability bits
  16/17. The same header places Cortex-M3 ROM at 0x1E000000 and
  SRAM second region at 0x60000000.
- [Public Broadcom GPL sbhndarm.h](https://android.googlesource.com/kernel/google-modules/wlan/bcmdhd/bcm4389/+/refs/tags/android-13.0.0_r0.74/include/sbhndarm.h):
  explicit legacy Cortex-M3 common clock-control/status register
  structure offset 0x1E0, other separate ARM registers.
- [Original Broadcom BCM4329 public GPL sbchipc.h, Froyo](https://android.googlesource.com/platform/hardware/broadcom/wlan/+/froyo/bcm4329/src/include/sbchipc.h):
  PMU capability revision bits0–7, OTP size bits19–21,
  BCM4329 chipstatus OTP/SPROM selection bits0–1 (3 OTP power-down),
  OTP power resource index10, OTP-ready bit12 in separate status.

The earlier unsupported write 0x180021E0=0x21 is therefore exact
FORCEALP and FORCEHWREQOFF request, not availability/ready.
Typed bounded model accepts only 32-bit exact command once, tracks
request flags, has no register read or writable backing and no
clock availability, time, PLL, OTP or readiness state. Other widths,
addresses, values and repeat commands rejected in unit fixture.

## Independent native execution

Original no-target/first-register-stop controls retained. In addition,
both exact owner firmware sections execute actual Cortex-M3 reset prefix
under the 88 documented candidate core-ID variants each. Actual
0x180021E0 write now goes through typed MMIO callback, not generic
memory. All **176** cases produce invariant **104-instruction trace**
ending before original LDR32 of PMU capabilities at **0x18000604**,
PC 0xC5E / 0x266. Neither read value nor PMU revision, OTP state or
clock-ready bit is supplied. This extends actual read-only reset
prefix proof by a documented command only.

## Consequential unresolved register facts

Independent isolated original instruction-only branch fixtures (no
MMIO mapping, no device read returned, no later sequence executed)
verify both owner images make consequential branch decisions on
these unknown bitclasses. Each image passes 14 controls:

| Register | Decoded public field | Actual observed instruction-only sensitivity |
|---|---|---|
| 0x18000604 | PMU revision low8 | zero skips OTP sequence; nonzero enters next capability read |
| 0x18000004 | OTP size bits19–21 | zero skips; nonzero enters chipstatus check |
| 0x1800002C | BCM4329 SPROM/OTP selection low2 | mode3 skips; modes0–2 enter resource check |
| 0x18000618 | minimum resource mask, OTP bit10 | clear skips; set enters wait for resource state |
| 0x1800060C | resource state bit10 | clear branches to retry; set enters OTP status test |
| 0x18000010 | OTP-ready bit12 | clear retries; set exits this wait |

The original public datasheet documents WLAN PMU and OTP power
infrastructure, but not the exact revision/strap/min-resource/ready
values for this owner phone. Earlier transfer proves generated
variables and token contents in candidate SRAM only; not OTP
configuration, calibration/keys, actual values of these registers,
or physical oscillator/PLL success. No OTP memory/content is read,
reconstructed, guessed or bypassed. Exact first unresolved read is
therefore 0x18000604. The conditional instruction fixtures are
not a resumed candidate execution and do not select a physical
PMU or fake readiness path.

Further legitimate work: seek revision/strap/resource public
documentation for specifically applicable BCM4329 model, or
non-sensitive verified device register metadata (not OTP secrets,
keys, identifiers or calibration data) from an authorized reference.
If evidence unavailable, keep this precise stopping point. A
separately named emulated network adapter using documented host-facing
protocol and actual local packet/driver state transitions may be a
pragmatic alternative to full physical-chip/ROM fidelity, but must
not be presented as this original WLAN firmware running or fake
success/ready/IP. Never attach automatically or send real external
traffic without explicit scope and verification.

Reproduce:
```
python3 scripts/probe_rm614_wlan_cortex_m3.py --synthetic-only
python3 scripts/probe_rm614_wlan_cortex_m3.py <owner_RM-614.zip>
```
