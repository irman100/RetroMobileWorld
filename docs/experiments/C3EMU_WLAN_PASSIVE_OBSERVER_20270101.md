# Optional RM-614 passive capture (research only)

Based on stable install commit b11ee9e39acd15e62f3d4e6a0b5c3d267492626f
plus the exact owner-firmware header/word research. The existing b11 install
build stays unchanged. Default compilation has this feature disabled.

The original C3EmuBus field retains only 24 latest SPI events, which can
lose the first DATA write during a 32769-poll no-target timeout. Its range
also excludes WLAN-associated board GPIO. This optional observer augments
the existing JSON with a `wlanObservation` object. It does not respond to
any traffic, alter registers, set ready bits, or interpret physical wire data.

Build the host tests (offline if dependencies are cached):

```sh
cargo test --manifest-path engine/c3emu-web-android/Cargo.toml --release --features wlan-trace-research
cargo test --manifest-path engine/c3emu-web-android/Cargo.toml --release
```

For a separately authorized Android research build, enable feature
`wlan-trace-research` on `engine/c3emu-android` when invoking cargo-ndk.
For example, from that directory with the existing Android NDK/toolchain:

```sh
cargo ndk -t arm64-v8a -o /path/to/separate/research/jniLibs build --release --features wlan-trace-research
```

Use the research output only; do not overwrite the user's known-good APK.
The observer is not tested on an actual Android device in this cloud run.

The unchanged main SPI log keeps the original schema, and the extra object
contains four independently capped categories. Each reports total observed
rows, retained first count, omitted-row count and rows with the same
instruction timestamp, operation, address, value, guest PC shape.

- `tx`: first four writes to DATA 0x088D0008, no rolling tail.
- `rx`: first two reads of DATA (these are reads, NOT proof of target RX).
- `gpio`: first four and latest four accesses to 0x088CE014 (power
  output bank), 0x088CE030 (interrupt mask), 0x088CE050 (interrupt status).
- `iocr2`: first two and latest two writes to 0x088D103C.

The categories do not duplicate rows within their first/last windows.
Out-of-window events are counted but discarded; no unbounded payload stream
is retained. The capture resets on each guest boot. A 3072-byte total log
budget is preserved; if future format growth exceeds it, the optional
object is omitted and marked rather than truncating existing JSON.
Additional GPIO log events may increase diagnostic overhead and
`otherEventCount`; that does not imply changed guest behavior.

These are shared bus registers. First SPI access after boot need not belong
to WLAN, the IRQ/power banks can contain other pin activity, and omissions
can obscure intervening transitions. A register write/read is not proof of
a physical electrical level or a successful transaction. Correlate the
observed guest PCs and timestamps with the known host helpers; never infer
a chip identity, ready response or restored connectivity from this log.

Host verification: 11 feature-enabled tests; first TX survives a 32769
status-poll storm, finite row storage and explicit missing counts, malformed
input rejected, worst-case full log within 3072 bytes, and actual emulator
bus MMIO operations return identical values with/without the observer
including GPIO/INTC state and TX/RX counters. In the controlled no-target
test TX=1, RX=0, STATUS=0x02.
