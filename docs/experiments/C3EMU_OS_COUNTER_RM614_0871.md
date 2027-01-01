# RM-614 08.71: separate the guest OS counter from the model timebase

Reproduced with the original owner-supplied MCUSW 08.71, PPM MR, factory IMAGE MR 059B810, interpreter, fixed RTC and a fresh volatile C: for each run. No user's persisted C: was read; no firmware, game, screenshots, PCM, or private data accompany this patch. Source base: `1757957c8e43664c74fb24e8052e4dcd696ab2ab`; the independent precise-SMC optimization can coexist but is not required for this change.

## What establishes the rate

* A tiny original MIDP application sampled `System.currentTimeMillis()` on keypress. Under the original core, 5,136 model ticks (1.003125 s) returned 5,015 ms; 10,284 ticks (2.008594 s) returned 10,044 ms. Host pacing was OFF: this is not Android frame delivery or host wall-clock catch-up.
* A second self-authored test ran one versus 128 clock calls on alternating keys. Extra reads were concentrated in the same firmware routine (confirmed by passive MMIO and guest callsite traces); the normal route reads 0x0880_0010 twice until stable via 0x8069A4AC. In the 08.71 routine at 0x807C529C, the returned value is converted to milliseconds as `(u64::from(raw) * 1000) >> 10`. Hence this **specific guest-visible counter runs at 1024 Hz**, not 5120 Hz. The previous comment inferred milliseconds from a different scheduler's unlabelled argument multiplied by 5; it is not evidence of a 5120 Hz hardware counter.
* The compare register 0x0880_000C is programmed in the same hardware domain. Preserve its raw readback, one-shot/IRQ latch, enable/ack, synchronization guard and signed wrap comparison. Expose the scaled value at COUNTER and convert compare *distances* back to internal ticks for WFI scheduling. Already-due compares also give WFI zero delay, using the same signed half-range rule as the IRQ, so a fresh overdue write cannot jump over its guard. Carry the 0..4 sub-tick phase, and divide the 64-bit model tick **before** wrapping the 32-bit counter. Other devices and pacing continue on their existing 5120-Hz clock. This patch does not change instructions per internal tick, pump rate, audio sample rate, RTC seconds, key hold times or frame skipping policy.

## Independent controls on the original software

| Observable, same firmware | Previous | Corrected OS counter |
|---|---|---|
| Own Java stopwatch, ~1 model s | 5,015 ms / 5,136 model ticks | 1,003 ms / 5,136 model ticks |
| Own Java stopwatch, ~2 model s | 10,044 ms / 10,284 ticks | 2,011 ms / 10,296 ticks |
| Series 40 grid, ordinary 100 and 150 ms direction taps | Two cells for one press | One cell; 40, 60, 100 and 150 ms each advance once |
| Genuine sustained direction hold | Repeats already at ~0.1 s | Repeat retained at ~0.53 s after press; next repeats ~0.10 s apart |
| Bounce Tales 1.1.10, Chapter 1, stationary start, 5120-tick intervals | HUD 0:02, 0:05, 0:09 | HUD 0:01, 0:02, 0:03 |

The guest driver continued to report exactly one down and one up per synthetic press; no host-side input debounce or suppressed repeat. GUI rendering can show the final movement slightly after release. Time samples use actual achieved `soc::now` differences because WFI can step a few ticks past a requested boundary. Absolute calendar epoch and wall CPU time are immaterial. These are guest measurements, not Redmi FPS or proof about the reported beep.

Cold boot from factory media reached the no-SIM prompt, date setup, menu and original Java games without firmware modifications. One **heavily loaded** paced startup still skipped the joining stage. This work does not promise a complete paced animation, real-device smoothness, or working WLAN. No device install has been attempted.

## Regression tests

Run `cargo test --release --no-default-features --lib` in `engine/c3emu-core`. Tests cover physical read frequency, sub-tick truncation and full 32-bit and raw wraps, compare rewrite/readback, synchronization window, mask/ack/re-arm behavior, mixed-domain WFI deadlines and actual WFI across wrap; a synthetic silence/RTC check verifies one model second still produces 44,100 stereo frames and one watchdog second. Test JAR and Android signing/installation are not part of the core patch.

## Independent integration review (0.4.4)

Imported the v2 patch (SHA-256
21705129818ed7e5c5b8db48ed1b113f3725e4bee76eacba5e8d4c9dba8ae3a2)
into the exact 0.4.3 tree corresponding to GitHub commit
`7467a075dc7aab66eda7dbe566b849aa1fd206cf`. Independent disassembly of the
owner's 08.71 input confirmed the two stable MMIO reads and actual
32-bit multiply/shift computation, as well as compare programming in the
same raw counter domain. No modified guest instruction was used.

Audited that the v2 shared signed comparison predicate applies in both
IRQ update and WFI deadline calculation, including an overdue compare still
inside the write-synchronization guard and the exact half-range case.
Three added independent integration tests verify:
- GPT (1 MHz peripheral), SIM ATR, keypad hold/release, TDMA, and watchdog
  use their existing model tick units, WFI picks the earliest real
  deadline, and stopped GPT/SIM reset cancels their deadlines;
- exact CPU instruction-limit scheduling retains its original internal
  40,625-instruction step and produces the corrected raw timer IRQ at the
  right phase, with no early interrupt and unchanged acknowledge behavior;
- combining instruction count with model clock skips, then dividing
  before narrowing across the raw 32-bit wrap, preserves phase and delivers
  the single expected IRQ with unscaled compare readback.

The integrated core passed 38 tests (one existing manual DMA benchmark
ignored). The old Java timing claim in the 0.4.3 performance report is
historical; this focused hardware counter correction is the follow-up.
No clock-wide rescale, altered CPU nominal frequency, extra host input
debounce or WLAN behavior is included. Actual Redmi FPS, complete joining
animation, and the reported beep still require a device test. Use normal
APK update; verify the signing certificate and preserve installed data.
