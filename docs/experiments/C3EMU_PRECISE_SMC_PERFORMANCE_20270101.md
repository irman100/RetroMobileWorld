# RM-614 precise self-modifying-code cache coverage

Status: experimental Android interpreter performance candidate, no claim of
completed WLAN, boot animation fix, or Redmi performance. Base source:
1757957c8e43664c74fb24e8052e4dcd696ab2ab (0.4.2); boot timing anchor and
telemetry imported exactly from f0498a879bddd1342ddfdead439e0a535c23939c.
Release candidate versionCode 7, versionName 0.4.3-c3emu-rm614-research.

## Mechanism

The old decoded-block cache marks 256-byte physical lines. Repeated stores
to nearby data repeatedly invalidated whole code pages, although no cached
instruction bytes changed. After a page's first invalidation, the new cache
tracks decoded instructions at halfword granularity. It retains physical
address identity, generation/epoch checks, fast-store disabling on code
pages, and break-after-modifying-store behavior. Coverage storage is capped
at 4,096 pages (~1 MiB of bitmaps); later pages retain conservative coarse
invalidation. Host/DMA writes and translated guest stores check their full
actual ranges, split at page boundaries.

## Reproducible workload evidence

Private owner-authorized RM-614 08.71 image, bundled Bounce Tales, fresh
factory guest storage. Two separate deterministic interpreter processes
run the same input sequence and then alternating paired one-guest-second
segments (5,120 ticks per pair, ten pairs) pinned to the same x86 cloud CPU
affinity. Statistics exclude setup. No proprietary bytes, private screen
images, or trace payloads are checked in.

| Quantity | Previous | Candidate |
|---|---:|---:|
| median process CPU time / model second | 4,160 ms | 2,365 ms |
| median wall time / model second | 4,188 ms | 2,377 ms |
| median block decodes / model second | 7,900,833 | 3,595.5 |

Paired sum ratios: 1.724× less CPU-time cost and 1.714× wall-time rate;
approximately 2,182× fewer decodes. Deterministic guest PC, instruction
counts, frame digests and other checkpoints matched across the
37 recorded state comparisons of the workload. This is cloud x86 CPU
evidence, not an Android physical-device benchmark. Neither the comparison
nor the candidate implies stable real-time FPS. The original guest clock
rate and timing rules were not made faster or slower to produce this result.

## Independent correctness review

The performance patch SHA-256:
009060bb46387e844937abe4fe98e271d2084840df00d4628744b8766af2c331.
Verified in a separate pristine checkout; no WLAN transport experiment added.
Nine independent synthetic tests cover:
- physical-page aliases with pre-existing writable TLB entries;
- ARM partial instruction writes, including upper-halfword and wide host writes;
- unaligned guest stores across two physical pages;
- the 4,096-page budget and conservative fallback;
- multiple blocks and epoch change;
- RAM/MMIO remapping;
- synchronous MMIO/DMA callback changing the next instruction in a running block;
- Thumb BL prefix/suffix on opposite sides of a page;
- physical top address host write without wrap.

The production exact-mode CPU scheduler uses an instruction limit at device
event boundaries and IRQ-triggered stop, not per-block hooks. An unchanged
limitation of the general interpreter API is that block-level hooks can
observe a different number of blocks; arbitrary mid-block until-address
handling and in-hook mutation of already-decoded opcodes are pre-existing
semantics outside this patch. This candidate does not claim to repair those.

## Device acceptance

Install the new APK over the prior build only if signing identity matches;
do not uninstall the old application or erase firmware/storage. Confirm
cold startup including joining hands, stable navigation/key feedback,
Bounce Tales movement speed and actual presentation, and independent
diagnostics. Measure same game segment on the same Redmi under comparable
conditions; distinguish dirty snapshots, guest timing/catch-up, native CPU
cost and real display frames. The experimental WLAN transport remains
separate, and network connection is not claimed to work.

Separate unresolved timing investigation: a Java MIDlet stopwatch indicates
that guest Java wall-clock API time can advance approximately five times
the modeled guest time in the previous engine. This candidate changes
neither the system timer nor guest-time formula. It must not be presented
as correcting that defect until the timer source is independently matched
and a game/clock regression has passed.

Follow-up in 0.4.4: the [OS-counter audit](C3EMU_OS_COUNTER_RM614_0871.md)
documents the specific 1024-Hz guest counter correction and real Java
stopwatch/game observations. The 0.4.3 performance numbers above describe
the old timer model; they are not a benchmark of the corrected game timing.
