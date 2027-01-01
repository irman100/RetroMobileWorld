# RM-614 provider phases, early completion and later configured-read control

This research extends the detached candidate transport experiment. It is not
a completed initialization, real device identification, physical waveform,
successful guest WLAN boot or Internet. All original-guest tests are on the
exact owner archive and stop at explicit bounded call boundaries. No firmware,
raw trace or binary is included and nothing is automatically attached.

## Actual provider routing (bounded original execution)

The BCM SPI guest transport R/W descriptor builder dispatches the provider
through its virtual method at slot +0x10. The WlanSpiaImpl class is instantiated
by two original WLAN factory paths (calls at 0x802AEF0A and 0x802AFAF4) and has
vtable 0x80E695C0. Its slot +0x10 resolves to 0x802C0706. The method uses
descriptor fields TX pointer/length and RX pointer/length to construct a
linked list of 16-byte direction/pointer/length/next entries. The list has
direction 1 for TX, then direction 0 for RX, if present. The lower service
dispatch veneer 0x803F9D68 leads via 0x8095DAB8 to the actual
SPIDRV_IoRequest at 0x808103A0.

The bounded fixture supplies the candidate provider class, matching cached
request mode, already-active provider, and explicit idle short-polling
driver configuration. It does NOT replay the OS resource acquisition or
assert that the actual running OS had this exact fixture state. No guest
helper is patched to return success. Original virtual dispatch, linked-list
construction, lower request traversal/validation and manual selection all
execute, reaching the original polling write function with actual expected
pointer/length:
- INIT1: 189 instructions, single TX8 descriptor, no RX.
- INIT2: 231 instructions, linked TX20 then RX8 descriptors.
- Exactly one original IOCR2 0x80 selection before TX; no 0x81.
- Independently entering the original remaining-list walker (0x807EDF28)
  with the list actually left by the first dispatch reaches the original RX
  polling function in 36 instructions, same outstanding selection, no
  intervening deassert. This continuation is not a fabricated successful
  return of the TX helper; no clocks are emitted in this dispatch-only test.
- Static inspection of the normal short-polling branch shows the remaining
  list is consumed before the caller's final IOCR2 0x81. Actual OS
  initialization and full live transfer execution remain separate gates.
- The original descriptor validator traverses entries; it does not silently
  convert the two direction entries into a different command or remove
  untouched TX padding.

This provides a real explanation of TX20/RX8 handling, not a measured
physical bus timing or proof of DMA/IRQ path behavior.

## The early INIT2 does not test FEEDBEAD

Original state 0x11 completion calls the virtual reader wrapper 0x802C0F6A.
The generic reader 0x802C1012 parses first RX 4 bytes LE to a scratch result
and next 4 bytes LE to BcmSpiG object +0x44 via 0x8084BBCC. The wrapper
discards the result and returns zero. A pair of explicit scratch-buffer
experiments (one test register value, one unrelated value; different status)
executes 55 instructions each; both return zero with exact respective
status stored. The later state 0x1E checks the value at 0x80429508–0x8042950E:
the independent scratch control executes 58 instructions in each case and
the original comparison's zero flag distinguishes the values correctly.

Four separate early completion-to-next-command controls supply zero, all
ones, test-value and alternating scratch inputs with varied early status.
The original state-machine completion and constructor execute 166
instructions in each case, choose state 0x12 and create the *same* first
F0 wake-control write (TX6/RX4, control 0x80 in the chosen speed bucket).
The earlier status is stored but is not used to choose this next command.
A different, explicitly scratch-only status for that write's own
completion overwrites the earlier status; the original generic write
completion tests bit 2. Changing that bit changes the result, while other
chosen bit patterns do not. None of these scratch values was emitted by
an endpoint or used to continue a normal boot.

## What the documented timing explains

Primary source: Broadcom manufacturer 4329-DS105-R, 2010-12-03, Figs. 19/20
and Tables 6/7 (pp. 57–61), linked and hashed in
C3EMU_BCM4329_F0_CANDIDATE_20270101.md. At reset, the F0 read response delay
is zero (the default 4-byte delay applies only to F1); status reporting is
enabled. Test-register data follows immediately after the 32-bit command,
then a 32-bit status field. The reset status *register* snapshot is zero,
but that is not proof that all subsequent transaction status words are zero.
Table 6 identifies status bit 2 as overflow caused by the current F1/F2/F3
write; its value in a documented valid F0-only write is therefore constrained
by the operation class, while the other live status bits remain unknown.
The wake control starts the device's crystal/PLL startup and an IRQ can
indicate wake-ready, which is not modeled.

The later original guest control writes set response-delay to 16 bytes and
status-control to 7 (enable status, interrupt-with-status, delay for all
functions). With this explicitly configured state, the same TX20/RX8 shape
has an exact documented interpretation: 4 command bytes + 16 delay bytes,
then a 4-byte register value + 4-byte live status field. For the original
initial INIT2 this shape does not match the normal candidate reset timing.

A separate later-state control installs **only a documented logical register
snapshot** on the detached research object after the scope-gated INIT1.
It is not a replay or bypass of the missing initialization/configuration
transport and cannot recover a halted/active endpoint. The original state
0x1E constructor builds TX20/RX8 and an increment-address F0 read-test
command. Actual ten-word guest write primitive completes in 169 instructions
with zero logical payload; all 16 padding bytes are unchanged and consume
the configured delay. Actual two-word read primitive executes 36 instructions
and stores documented test value FEEDBEAD in guest RX memory. The next
attempted clock is the first unsupported live-status phase, stopped after 5
instructions, before any complete response or guest success state. No
status word is fabricated. Unit regression checks reset versus configured
phase boundaries and prevents snapshot use to recover an incomplete/halted
transaction.

## Remaining limitation

The initial INIT2 response's data/status values are not needed for the next
constructor, but the extended clocks after the documented normal reset
transaction have no established physical device behavior. A scratch
control with varied inputs demonstrates guest invariance, not that actual
electrical behavior. Do not conflate undefined sampled bits, known
candidate logical register values, and unknown live packet/clock/IRQ
status. Do not repeat the test value, choose timing just to make the guest
pass, or guess ready/ID. Actual target identification and board startup
remain independent evidence gaps.
