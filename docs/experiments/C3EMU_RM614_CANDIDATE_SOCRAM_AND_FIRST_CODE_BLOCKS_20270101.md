# Detached BCM4329 candidate SOCRAM setup and first native code blocks

## Scope

Research-only explicitly selected hypothetical BCM4329 model. Applied after
source tree `7a82d4f5c9c8aa68f90733aa3766d31477ac4cc8`. No production
attachment, actual silicon identification, physical measurement, Internet,
device CPU execution, or full firmware download. Exact owner-supplied RM-614
archive is read locally by the existing verifier; no firmware bytes, payloads,
or binary output in this patch.

Primary documentary basis:
- [Broadcom BCM4329 data sheet, 4329-DS105-R, publicly distributed by DigiKey](https://media.digikey.com/pdf/Data%20Sheets/Cypress%20PDFs/BCM4329_RevF_Sep19%2C2016.pdf), pp. 59–61 (gSPI control, max 64-byte F1 payload, status table 6; bit1 concerns current F2/F3 read underflow, bit2 current F1/F2/F3 write overflow).
- [Broadcom GPL public Linux driver, sdio_chip.c](https://android.googlesource.com/kernel/common/+/450783747f42dfa3883920acfad4acdd93ce69af/drivers/net/wireless/brcm80211/brcmfmac/sdio_chip.c): BCM4329 candidate RAM size and SB/TMSLOW clock/reset sequencing.
- [Broadcom public GPL driver, dhd_sdio.c](https://android.googlesource.com/kernel/common/+/bcmdhd-3.10/drivers/net/wireless/bcmdhd/dhd_sdio.c): separate code and variables download stages. These are hardware/protocol facts; no third-party source code is copied.

## Exact native guest evidence

Both verified type-1 IDB configurations have bit0 at +4 clear, extracted by
native code at 0x8042AF1A–0x8042AF24. This disables the optional configured
upload verification. The metadata code at 0x8042AF6E–0x8042AF7C copies the
native pointer and rounds the code length to a multiple of four. Verified
type-2 lengths are 239108 / 197106, rounded 239108 / 197108. The separate
NVRAM pointer/length is populated at 0x8042AF7E–0x8042AF8E from a different
object. The type-1 320-byte configuration is not substituted for it.

The earlier initialization finishes at state0 before the OS callback.
A separate **code-only fixture** enters original state38 at 0x80429896
after this boundary, with verified owner code metadata and an explicit
zero NVRAM-length fixture, not evidence of actual NVRAM. It checks bounds
against the model RAM size 0x48000 from the original candidate ID branch.
Native state38/3C/3D/3E/41 generates, in order:

- SOCRAM TMSLOW 0x18003F98 write 0x30001 (clock, FGC, asserted reset).
- SOCRAM TMSHIGH 0x18003F9C write zero (SERR clear request).
- SOCRAM SBIMSTATE 0x18003F90 write zero (initiator/error clear request).
- SOCRAM TMSLOW 0x18003F98 write 0x30000 (deassert SOCRAM reset, keep clocks).

ARM TMSLOW remains reset from the earlier proved native command. No
oscillator/PLL success, firmware-running state or WLAN readiness is asserted.

Original caller constructor 0x80428408–0x8042840C sets field caller+0x90
to 64. Actual selected SPI provider vtable slot +0x78 (0x802C146E)
returns zero, disabling the optimized alternative chunk path. Original
generic transfer therefore uses the 64-byte cap, also the public data-sheet
F1 limit. Although the generic encoder can represent length 2048 as raw0,
this actual SPI path does not do that.

At 0x8042999A the guest copies the original code pointer/length into
the generic block context, performs the needed F1 window-high change
0x18 → 0, then constructs native F1 incrementing writes at addresses
0x8000 and 0x8040 (logical RAM offsets 0 and64); each TX is 68 bytes
(command4 + payload64), RX4 status. Original completion checks status bit2
and advances block pointer. Third descriptor is constructed, not sent.

Separate explicit generic readback control (not the owner-configured
automatic download verify): original generic read constructs TX20
(command4 + delay16), RX68 (payload64 + status4). It uses original parser
0x802C124E and checks current read bit1, defined by the data sheet for
F2/F3 only. The read parser copies the received bytes to destination,
advances both blocks, and the probe compares exactly 128 bytes to original
owner code without printing any payload.

The two trial package/readback combinations also exercise both exact
owner code containers. Pairing containers with package variants is just
test coverage, not a physical package-to-firmware mapping.

## Model constraints and tests

Existing detached model is unchanged unless new explicit RAM scope is
selected. Candidate SRAM 0x48000 bytes starts unknown; valid write commits
only at complete CS release. Only initialized, aligned, 4-byte-multiple
ranges of at most 64 bytes and within one 32-KiB backplane window can be
read/written. SOCRAM reset/clock/release sequence and ARM held reset are
prerequisites. No read of uninitialized memory and no wrap/alias. Power
cycle clears candidate SRAM. No unsupported command creates RX data.
Write status bit2=0 for the modeled accepted write; read bit1=0 for this
F1 read only; live readiness, packet counts, IRQ, other status remain
unknown. Model clocks stay ALP-only, HT unavailable.

Run locally (exact owner archive path; no firmware in repository):
```
cargo build --release --no-default-features --example rm614_candidate_f0_transport_probe
RM614_MODELED_RAM_ONLY=1 python3 scripts/run_rm614_spi_probe.py <owner_RM-614.zip> <built_example>
```
Two actual owner-code controls passed, each 128 bytes written and identical
128 bytes read by native parser; scoped RAM mechanism tests passed (bounds,
unknown read, partial commit, CS/power, exact current read/write status).
The original owner-configured verify flag stays0. Further work requires
full code-only transfer across window boundaries and identification of the
actual separate NVRAM source, then documented download completion; this
probe stops before those steps and never executes device WLAN firmware.
