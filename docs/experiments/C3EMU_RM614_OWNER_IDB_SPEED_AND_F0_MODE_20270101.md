# Exact owner IDB speed configuration and masked F0 bus-control RMW

Detached explicit BCM4329 candidate research only. No physical clock
measurement, actual fitted silicon, ARM execution, WLAN boot, firmware
download or Internet. The earlier bucket-3/0x80 wake trials remain
alternate controls, not the exact owner configuration. The new scope is
explicitly selected; no normal boot or strict candidate changes.

## Exact owner configuration

The exact owner archive contains two verified IDB containers (type-1
config size 0x140), as reported by the local structural inspector.
Native parser at 0x8042AF26–0x8042AF38 scales config bytes 8 and 9 by
1,000,000 into the original caller's initial/subsequent SPI request fields
+0x68/+0x6c. Both owner configs contain the scalar request 48 / 48 MHz.
The manual probe executes the actual native conversion on **both**
owner guest config locations and verifies those two resulting fields.
No raw configuration or firmware bytes are published.

The native initial speed setter (0x804293D6) loads the configured +0x68
value and calls the actual BcmSpiG virtual speed routine. Its observed
3/6/12/24/48/96 MHz thresholds yield bucket 5 at the 48MHz request.
Original INIT3 constructor therefore produces F0 wake/control 0x90
(high-speed + wake), rather than the earlier explicitly alternate
bucket3/0x80 fixture. This is a requested configuration in native
software; actual electrical SPI frequency or timing has not been measured.

Public Broadcom BCM4329 data sheet 4329-DS105-R Table 7 and Broadcom
GPL-published legacy gSPI header:
<https://android.googlesource.com/kernel/google-modules/wlan/bcmdhd/bcm4383/+/3526a8cb8e13b7a72fca642c7b6411cd69e70d87/include/spid.h>.
They distinguish word width, endian/phase/polarity, high-speed bit4,
interrupt polarity and wake command bit7. They do not give exact
wake self-clear timing or the actual Nokia register's physical readback.

## Model and original execution

The new explicitly selected bus-control scope allows the original F0
width-1 control read/write after the previous conditional F0/F1/core
reset and chipcontrol symbolic identity write. Known logical readback
bits 0..5 preserve the actual prior validated mode writes. Two bits
(wake/readback bit7, reserved bit6) remain unknown in the masked
experiment; the native RMW retains them and only chooses bit4 based on
the speed field's >=24MHz test. Under the exact 48MHz configured request,
high-speed remains set. Two opposite unknown-bit representative trials
execute actual read and native next write construction, **stop before
sending unresolved write**, and confirm exact preservation.

Separately, two explicit logical wake-latch hypotheses are selected:
retain previously written wake or explicitly clear it before read (the
latter is a hypothetical alternative, not a documented physical
self-clear time). Bit6 remains unknown and the successful write-control
trial uses an explicit reserved-zero representative; no physical value
is asserted. The modeled accepted F0 write checks the known mode bits
and wake hypothesis, validates bit6=0 and permits only the documented
high-speed-bit change. It records the valid write but does not force
PLL/wake readiness. Status bit2 is known clear only under the conditional
valid F0 write model. Other status bits remain unknown.

Six actual original guest controls (three readback alternatives × both
documented package hypotheses) execute the original owner-speed setter
and native F0/F1/backplane/core prefix. Four explicit wake-hypothesis
trials execute the actual final F0 write (0x90 or 0x10), original native
completion and speed setter; the guest sets state0 and stops at
initialization callback-object boundary before the OS callback occurs.
Both unknown-readback controls stop before the write. No success callback
is mocked. In the bounded completion cases 180 actual host halfword
clocks execute including the prior conditional prefix; ARM remains
asserted reset, model HT=false. No firmware is executed.

Manual selector:
    RM614_OWNER_SPEED_ONLY=1 python3 scripts/run_rm614_spi_probe.py <exact-owner-archive> <built-example>

## Next firmware-load boundary

Independent native state-machine analysis locates later state0x38:
candidate RAM size 0x48000, payload/NVRAM fit checks, then SOCRAM reset
0x18003F98 and target/initiator error clear requests at +0x3F9C/+0x3F90.
Native state0x41 releases SOCRAM reset while ARM remains reset, then
branches to code-memory transfer states using the owner IDB code pointer
and length. The type-2 code section pointer/length are stored by the
original parser at caller+0x80+0x2c/+0x30 (rounded length); NVRAM
pointer/length come from a separate object, not the type-1 config.
Do not conflate those data sections. It is legitimate to test only
owner-provided code memory writes/readback in the explicit candidate
without executing the code, if the exact original transfer descriptor
and address-window range are understood. The actual OS callback and
later firmware phase are not claimed complete here.
