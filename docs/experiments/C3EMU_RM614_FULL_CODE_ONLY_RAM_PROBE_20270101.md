# Full native owner-code-only upload to detached BCM4329 candidate SRAM

Follows exact staged first-block tree
`a8c8c05bf223c208313dad23f4f3e0bfcc45b44c`. Model behavior unchanged;
manual example gains explicit `RM614_MODELED_RAM_FULL_ONLY=1` control.
No stable APK/production attachment, external network, device firmware
execution, real fitted-device identification, or physical timing claim.

The original owner type2 pointer/length, actual F1 64-byte block cap,
actual state38 SOCRAM setup, and per-block native constructors/shift
primitives are used as previously proved. On every 32-KiB boundary,
the original dispatcher emits whichever F1 window latch changes are
necessary; the probe checks exact values and modeled translated addresses.
Generic write completion restores window for literal 0x18011000
(0x804292D4 loads literal at 0x80429554) before native state43 at
0x804299BE. Both code sections reach this boundary. No NVRAM pointer is
provided to this code-only fixture.

A separate explicit generic readback controls original native RX parser
over every block including the final partial block. Owner type1 verify
flag is zero; this separate proof is NOT the normal configured boot path.
Comparisons use private in-memory bytes and local sha256sum via stdin;
no raw firmware payload or output file. Exact owner archive verification
is provided by the existing local runner.

| Type2 original bytes | Native rounded bytes | 64-byte transactions | Last block |
|--:|--:|--:|--:|
| 239108 | 239108 | 3737 | 4 |
| 197106 | 197108 | 3080 | 52 |

Actual native full readback SHA-256:
- 239108 bytes: `d4ec53a01c30c6894a80b94afbbf367172e8885a23a0446a8a4189a3e63b7f01`.
- 197106 bytes: `147e57403c51591d9183c15d853f08f48e1448ff93d40dd367ff8f9790296966`.
- 197108 rounded bytes: `5bb7f6d2c93f6c23dbd1c1a735150e6b7183b8b4704933d6004188dcee5564f9`.
Both unrounded hashes match verified IDB section metadata; rounded
readback also matches the exact source bytes including alignment bytes.

SOCRAM is accessible only in research model with its documented reset
sequence completed. ARM held reset, HT unavailable. Power-cycle control
clears model state and unpowered SPI cannot produce RX. The original
candidate and all stable no-target paths are unchanged. Complete code
transfer does not establish device firmware running, correct physical
board or usable networking.

Reproduce exact local manual probe (Linux, sha256sum):
```
cargo build --release --no-default-features --example rm614_candidate_f0_transport_probe
RM614_MODELED_RAM_FULL_ONLY=1 python3 scripts/run_rm614_spi_probe.py <owner_RM-614.zip> <built_example>
```

Next separate research: actual NVRAM generation originates at
caller+0x11c (native 4096-byte string builder), not the raw type1
configuration. The original state43 normally skips optional code
verify because both source flags are zero. It constructs a later NVRAM
block and a final complemented word-count token; those stages are not
sent in this full code-only probe. No firmware execution permitted.
