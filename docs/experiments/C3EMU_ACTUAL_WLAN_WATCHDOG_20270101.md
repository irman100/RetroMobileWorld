# RM-614 actual WLAN activation: first zero-word timeout

Research base `7e5ed3d26587056939b3e2f040cbf85234b0796b`, plus
the owner-provided exact RM-614 archive (see previous research).
This note records a concrete emulator observation, not physical Nokia
electrical measurements. No raw device logs or firmware bytes are stored.

A final stable-build device capture shows the guest itself stopped with the
known baseband hardware watchdog fatal reset; LR 0x80702931. SPI lifetime
event count 32803, 24 buffered, 32779 overwritten. Its first-touch sequence
includes DATA write value zero at PC 0x8073A842. Its final rolling window
has 23 consecutive STATUS reads at PC 0x8073A852 with value 0x02, then an
IOCR2 write 0x81 at PC 0x8081054C. Earlier snapshots had no SPI traffic.
This rules out the old false-RX-ready drain as the immediate failure and is
consistent with the actual bounded RX wait described below. Aggregate event
count does not itself prove the exact per-PC poll count; reconstructed
instruction-level evidence independently verifies that count.

## Verified dispatch and first word

The WLAN state machine branch at 0x804293E6 stores state 0x10 at
0x804293E8/EA, loads the BcmSpiG vtable slot +0x20 at 0x804293F0
and calls through it at 0x80429430. Vtable base 0x80E71348 has
slot +0x20 = 0x802C0F2B, i.e. Thumb INIT1. INIT1 fills its scratch TX
buffer with eight zeros, requests TX length 8 and RX length 0 at the
original transport call. Completion slot +0x24 is called at 0x804293FA;
the next state 0x11 branch at 0x80429424 invokes slot +0x28 = 0x802C0F4F,
INIT2, an F0 test-read header with requested TX length 20 and RX length 8.

Independently executing those actual high-level state branches in private
scratch RAM (without entering transport) reproduces those values:
state 0x10, 57 original instructions; state 0x11, 74 original instructions.
Neither performs real SPI exchange or reports successful completion.
Thus the observed first zero word is strongly consistent with INIT1,
not the later fixed test-read header. There is no on-device caller stack
in the existing capture, so this is corroborated reconstruction of the
guest's documented sequence rather than a direct on-device caller trace.

## Write-only transaction still needs simultaneous RX completion

Actual guest Do_Write_Polling consumes one 16-bit word at a time. It checks
STATUS TX bit1 at 0x8073A838–3C, loads/writes the TX halfword at
0x8073A840–42, polls STATUS RX bit2 at 0x8073A852–56, then reads a
returned DATA halfword at 0x8073A858 into r0. That read value is not saved
as a response; the loop advances the TX index at 0x8073A85A and eventually
returns its saved status at 0x8073A874. Yet without the RX-ready event, the
loop cannot advance to the second transmitted word. The actual failure
epilogue at 0x8073A822–30 returns error 11.

The optional original-guest word probe now supplies the generated INIT1
zero buffer, initialized loop inputs, disabled logging flag and private
scratch stack with a sentinel return. Executes the original timeout
epilogue, not a rewritten routine; it returns error 11 after 262162
instructions, 32769 RX-wait STATUS=0x02 reads, one TX word 0x0000, no RX
word. No RX data, readiness, interrupt or success is injected. This is
an isolated low-level replay, not a full reproduction of the OS call stack,
and does not claim to reproduce the watchdog itself.

As a separate source observation, the audit maps the reported reset
return address 0x80702931 to Thumb BL at 0x8070292C to 0x809F6104
(OS_FATAL_RESET), after loading the fatal assertion record at 0x818DFF40.
The existing boot HLE decodes the original assertion and stops instead of
rebooting. This proves the stop is explained by the guest's reset request,
not just an Android renderer freeze; it does not establish the precise
interrupt/task chain from error 11 to watchdog. Do not bypass that HLE.

## Evidence-backed next boundary

The public Broadcom BCM4329 manufacturer datasheet (4329-DS105-R,
pp. 55–61) documents independent MOSI/MISO, 16-bit default frame mode and
little-endian default, response delay and the F0 test-register read after
power-up, followed by wake and crystal/clock sequence.
Source: https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/2267/BCM4329_RevF_Sep19%2C2016.pdf#page=56

The specification does not supply the Nokia INIT1 zero-burst response
bits, exact board MISO electrical state or exact fitted device identity.
The public FCC internal photo exhibit 1258553 for QTLRM-614 is identified
but direct PDF retrieval was unavailable; no chip marking was established.
Source: https://fccid.io/QTLRM-614/Internal-Photos/Internal-photos-1258553

The existing host target trait already permits a real attached endpoint to
return a sampled word, with RX-ready tied to actual FIFO content; an
unmodeled/absent target produces no word and times out. Even though the
write-only guest discards the received halfword, a fake constant or implicit
loopback would still invent an electrical response and hide the actual
missing target. Leave this production contract unchanged until board and
target behavior are confirmed. The generic Broadcom's expected F0 test
pattern must not be returned as a successful reply without a real model.

A research build with the optional passive trace will capture the first
DATA access plus candidate GPIO power/IRQ registers and IOCR2 bracketing,
and numeric fault progress. It still cannot measure physical wire levels.
Hardware identification and the actual device startup behavior are needed
before implementing the selected/powered full-duplex endpoint and boot
handshake. There is no guest Internet connectivity claim.

## Reproduce

Build the optional examples in `engine/c3emu-core` with
`cargo build --release --no-default-features --example rm614_gspi_header_probe --example rm614_gspi_word_probe`,
then execute each via `scripts/run_rm614_spi_probe.py` and the exact
owner-provided archive using the wrapper's private temporary directory.

All ten constructor/dispatch cases and four word cases passed on this
research base. The prior full core regression remains the relevant runtime
test because example-only code changed; rerun it with this patch.
