# RM-614 joining-hands startup audit

Baseline: detached 1757957c8e43664c74fb24e8052e4dcd696ab2ab.
Private owner-provided firmware archive, MCUSW 08.71 + PPM MR + IMAGE MR 059B810 read directly to RAM. Fresh factory C: recreated for each run; owner's actual persisted C: never accessed or modified. No uploaded or redistributed firmware, screen captures or audio.

Harness: deterministic ARM interpreter, 8192 instruction outer bound matching Android wrapper, 5120Hz guest clock, 40,625 model instructions per timer tick; same RTC epoch and no-SIM prompt input. For each mode, one normal center/select key pressed 0.5 guest seconds after the second changed panel state (visually confirmed no-SIM consent prompt) and released 100ms guest time later. No other keys. Stop after 40 guest seconds.

| mode | wall sec | retired instructions | catch-up ticks | panel write starts | changed | identical |
|---|---:|---:|---:|---:|---:|---:|
| paced, current policy | 39.999 | 2440912368 | 66319 | 43 | 12 | 30 |
| unpaced, diagnostic only | 27.675 | 2465024396 | 0 | 49 | 16 | 32 |

The paced output visually shows the two hands approaching at 5.06--5.48s but never joining; date/time setup at 6.47s. The unpaced control shows hands fully joining at 3.17s and NOKIA branding at 3.25s, before date/time. The panel changed/write counters differ, so the missing animation stages are not merely caused by Android's latest-frame coalescing. Host pacing artificially catches up 12.95 guest seconds across the paced run; catch-up is existing policy, not an injected diagnostic change. Unpaced is a control only, not a recommended global mode. No Android-render timing or actual game FPS retrieved.

Patch candidate (separate, no remote writes): arm the realtime clock on first native run, not when preparing machine; 250ms host setup interval would otherwise be included as 1280 guest timer ticks. Subsequent call does not reset anchor. Compact guest performance counters distinguish dirty snapshots from panel changes and record guest catch-up, CPU time, instruction count and whether C: existed. Initial anchor correction alone does not eliminate later host CPU lag; no claim that it fixes full boot animation. No guest time constants or sound changed.

## Release profile comparison and phase investigation

Sequential one-run comparison at 16 guest seconds (incidental cloud CPU load, not a controlled multi-run device benchmark): default release 818,715,625 retired instructions, 54,403 catch-up ticks, 19 panel write starts / 6 changed; visually blank between no-SIM prompt and Date setup; ThinLTO plus codegen-units=1: 1,309,100,000 retired instructions, 41,658 catch-up ticks, 46 starts / 12 changes; visible approaching hands but no completed join/branding. Improvement promising, not guaranteed ARM device speed. No production Cargo profile changed.

Firmware log search: early MTC_Prod_Init Show BootLogo is reproducible near 77M retired instructions, before no-SIM consent, not an end marker. Generic audio mode/playout and MTC_STATE_INFO_IND modem notifications occur after some startup stages but neither proves animation completion. No automatic safe startup pacing gate identified. No global unpaced mode or timing-hack change shipped.

Verification: final anchor+telemetry patch production Kotlin compiles against Android API36/AndroidX, all 66 JVM tests pass, wrapper 9/9 including deterministic initial-anchor regression and compact stats, native host JNI cargo check passes. No device install or APK claim.
