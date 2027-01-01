# Original guest loopback observer

This is **not** a network bridge. Source-only experiment for an authorized,
locally held Nokia RM-614 08.71 MR archive and the RetroMobileWorld 0.4.4
corrected-counter core. Nothing from the guest test is exported. Place these
files in the repository root (paths under tools and docs); the core dependency
is relative to this directory. No changes to the emulator are required.

Prerequisites: compatible Rust toolchain/cached crate dependencies, JDK
with javac module (used to build the self-authored CLDC probe), Python 3,
unzip, Tesseract. Use an isolated research copy. Never use a live phone disk.

Run from this directory:
```sh
python midlet/build.py
cargo test --release --offline --manifest-path probe/Cargo.toml
cargo build --release --offline --manifest-path probe/Cargo.toml
python run.py /path/to/owner-provided-RM-614.zip probe/target/release/guest-loopback-probe /tmp/my-new-private-capture
```

The ZIP must contain the original RM-614 paths expected by the probe. The
last argument must be a new directory whose parent exists; private logs and
temporary screenshot will stay there. The test MIDlet is built locally from
provided source. Its compile-time API stubs are not included in the resulting
JAR. The host server is bound to 127.0.0.1:18080, and its one actual host-only
self-test request appears before HOST_SELFTEST_END.

After the automatic boot/menu sequence, check BOOT_APP OCR identifies the
local test. Enter:
```
key:59 5120
view PROMPT
```
Check that this shows your own MIDlet's normal Nokia permission dialog, then
enter:
```
key:60 5120
view RESULT
10240
view RETRY
end
```
Expected: the original guest attempts SYN, and the passive observer reports
its actual allocation, packet metadata, original queue consumer and release.
The host server has **no guest requests**. This negative result is expected:
no forwarding is implemented. Do not confuse it with the separate host-only
self-test. The raw-socket direction can trigger the existing guest watchdog;
not a supported networking feature.

Ordinary Java networking and normal Nokia permission prompts are preserved.
The original core observers only read; the application source uses local URLs
exclusively. No firmware, output binary, private trace, local screenshot,
game or stored phone data is part of this source kit. Keep your captures
private. See docs/experiments/C3EMU_HOST_LOOPBACK_BRIDGE_20270101.md for
scope, results, and limitations.

The original interface lifecycle observer also reports IFNET metadata, including
registered interface identity, index-table ownership, flags, MTU, proven
output/input callback pointers and guest routing-context ID. This is a read-only
observation, not an interface registration operation. See
docs/experiments/C3EMU_NATIVE_IFNET_RX_20270101.md for the new evidence.
