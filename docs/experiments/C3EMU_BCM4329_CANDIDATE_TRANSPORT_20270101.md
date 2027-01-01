# Detached candidate F0 transfer: actual INIT1 primitive and INIT2 boundary

This source-only experiment is **not a fitted silicon identification, complete
guest INIT2, physical bus trace, WLAN driver or working Internet**. Nothing
attaches it to normal emulator boot. The test adapter selects an experimental
16-bit host-MMIO word ordering and a declared undefined write-phase sample
policy, justified as a control by the independent 38 original guest write
cases in C3EMU_WRITE_PHASE_UNDEFINED_SAMPLES_20270101.md. A sampled completed
clock is distinct from meaningful register data; unsupported dynamic status
never supplies a word.

Register data follows the primary public BCM4329 data sheet cited in
C3EMU_BCM4329_F0_CANDIDATE_20270101.md. The candidate implements only the
observed initial four zero host words as a test scope gate and the documented
normal 32-bit test-register read at F0 offset 0x14. It requires power/CS,
distinguishes undefined command-phase samples from logical test payload, and
stops on unsupported register, timing, status or incomplete transaction.
No status, ID, WLAN-ready or network payload is fabricated.

The exact archive identity and original guest objects are checked by the
existing exact-owner-archive runner. The example runs original INIT1/INIT2
state branches, constructors and descriptor builder until the lower
OS-owned provider boundary. INIT1's original polling writer successfully
consumes the four undefined completed-clock samples and returns to its
pre-OS-helper boundary. INIT2's descriptor requests TX20/RX8, but only
four bytes of command buffer are initialized: two independent fills prove
all 16 subsequent TX scratch bytes untouched. Assuming contiguous TX20
under a single selection with normal documented timing, meaningful test
payload would reach the discard-only writer, and the model stops at
unknown live status. This assumption is deliberately conditional; exact
lower provider sequencing is not yet established.

The positive control instead executes the original two-word command writer
followed by the original two-word read primitive under one explicit CS:
guest RX memory receives the documented FEEDBEAD test value. The next
attempted status clock stops without a fabricated response. This separate
control is not a successful replay of the original TX20/RX8 descriptor.

Verified output on exact owner region:
- actual INIT1 write primitive: 67 instructions.
- original INIT2 descriptor: TX20/RX8, unchanged padding 16/16.
- conditional normal mapping: unknown status stop during write at 74 instructions.
- documented shape control: actual command writer 33 instructions; original
  read helper 36 instructions; test value recovered.
- attempted status: stopped after 5 instructions.
- complete guest INIT2: not established.

Next gate: identify the actual provider instance and directional descriptor
processing, including how selection and host write/read clocks map onto
protocol delay. Do not adapt response timing merely to make INIT2 pass.
No owner firmware, raw trace or binary is included.
