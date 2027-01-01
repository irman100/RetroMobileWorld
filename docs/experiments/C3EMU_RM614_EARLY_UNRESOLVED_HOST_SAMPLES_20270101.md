# Early INIT2: bounded unresolved host sample control, not a device model

This is an additional original-guest control following the candidate
provider/configured-delay research. It adds only a manual exact-owner-archive
example. The temporary sampler is NOT a model of any real chip or a claim of
physical MISO values. It emits bounded arbitrary test representatives for
four test policies only, and cannot return a fifteenth word. No default
construction, production attach, guessed live status, ID or ready bit is
introduced.

Why: the original early TX20/RX8 descriptor contains 16 untouched padding
bytes and does not fit documented BCM4329 normal reset F0 timing. The
original early receive parser ignores its first value and stores the status
without using it to select the next wake command. Can the absence of a
branch dependency be shown with all actual polling loops as well, instead
of merely pre-populating the RX scratch memory?

Four fresh controls use fixed zero, fixed all-ones, alternating patterns and
bit-2 varied patterns (explicit test fixtures, not bus facts). Each test
first executes the earlier scope-gated INIT1, then swaps that temporary
candidate for an independent symbolic sampler. After the real early
constructor, they execute:
- Complete original TX20 write polling primitive, 169 instructions,
  ten sampled test halfwords discarded.
- Complete original RX8 read polling primitive, 72 instructions, four
  sampled test halfwords preserved as eight exact scratch bytes.
- Independent original early completion/state constructor, 166 instructions
  in each trial, storing the varied status but constructing the identical
  next F0 control write. All stop before that wake write is sent.

The scratch post-call state and manual selection are declared harness
boundaries: no actual OS completion or physical target state is presumed.
The fixture is limited to the original 14 INIT2 halfword clocks; no further
clock can be obtained even if it is accidentally retained. The candidate
normal transport still stops at its first unknown status and never
receives these arbitrary fixture samples. The no-target baseline is
untouched.

Thus unresolved early receive bits do not affect the immediately following
guest command in this bounded control; the physical device's extended
clock behavior and post-transaction state remain unknown. This test
cannot establish actual INIT2, complete initialization or networking.
