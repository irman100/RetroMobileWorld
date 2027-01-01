# RM-614 08.71 WLAN: board signals and no-target polling probe (2027-01-01)

Scope: exact owner-supplied RM-614 archive, SHA-256
`5239534da21345e5fc7bc1fbe5277f7d25a7798e9196742fcc77dc5d34445b11`.
No firmware payload or instruction bytes are included. This is an isolated
instruction-level experiment, not a cold boot, hardware observation or proof of
Internet connectivity. Requires the SPI status correction and the exact-archive
wrapper described in the previous experiments.

## 16-bit host words and timeout

The WLAN SPI configuration requests 16-bit frames at guest PC
0x802C0EC2–0x802C0ECA. The original polling write loop loads each little-endian
guest buffer halfword at 0x8073A840 and writes DATA at 0x8073A842.
It then polls STATUS bit 2 (RX ready) at 0x8073A852–0x8073A856.
The loop does not proceed to the next halfword before a received word is ready.
The no-response path reaches the polling timeout branch at 0x8073A822.
The complete write helper returns error 11 on this path; the read helper at
0x8073A6A8 clocks zero and has an analogous error 10 timeout.

Compile and run without exporting firmware or accessing the network:

```sh
cd engine/c3emu-core
cargo build --release --no-default-features --example rm614_gspi_word_probe
cd ../..
python scripts/run_rm614_spi_probe.py /path/to/owner/RM-614.zip \
  engine/c3emu-core/target/release/examples/rm614_gspi_word_probe --expect fixed
```

Verified output with the corrected host status implementation:

| Independent probe | Original instructions | DATA halfword | Polls at 0x8073A852 | TX/RX |
|---|---:|---:|---:|---:|
| INIT2 offset 0, stop immediately after DATA | 6 | 0xA004 | 0 | 1/0 |
| INIT2 offset 2, independently indexed | 6 | 0x0000 | 0 | 1/0 |
| INIT2 offset 0, wait for absent target | 262157 | 0xA004 | 32769 | 1/0 |

The third case has retry counter 32768. This proves the MMIO halfword
mapping and the bounded no-target exit. The second case is not evidence
of a second word being transmitted after the first in the third case.
No target response was injected. The routine enters the inner loop with
explicitly initialized register inputs, because its complete guest OS
environment has not been initialized. The full routine must be validated
in a genuine guest WLAN activation trace. Physical shift order, clock
polarity and chip-select electrical semantics remain unverified.

## Transaction bracketing candidates

The synchronous path in `SPIDRV_IoRequest` writes IOCR2 at 0x088D103C:
0x80 at guest PC 0x8081041E before descriptor processing, and 0x81 at
0x8081054C afterward when configuration field +8 is zero. Other queued
and error paths are not proved equivalent. Initialization defaults to
0x81 at 0x808101F8; SSX mode configuration uses 0x81 or 0x01 at
0x808106A2 / 0x808106AA. The string `SPI_CONFIG_ITEM_SSX_MODE` is at
0x80810848. Treat 0x80/0x81 as candidates for a transaction bracket,
not as a verified electrical chip-select polarity.

## Board GPIO evidence from original host firmware

- `WlanHpaImpl` power-on path at 0x802C01D0–0x802C01D4 sets logical
  GPIO 56 to 1; power-off at 0x802C01E6–0x802C01F6 disables and clears
  logical IRQ 26, then sets GPIO 56 to 0.
- GPIO veneer 0x8035B474 resolves to 0x80960E62. Pin 56 selects high
  bank bit 24; the branch calls 0x8075C798, which read-modify-writes
  0x088CE014 with the mask. Therefore WLAN power's observed guest
  register and mask are 0x088CE014 / 0x01000000.
- The configuration path at 0x802C024E–0x802C0290 sets pin 56 as output
  initially low, configures logical IRQ 26 and installs its callback.
  Low-bank IRQ mask operations 0x8075C3D4 and 0x8075C428 read-modify-write
  0x088CE030 with the pin mask (0x04000000 for IRQ 26). The emulator
  already documents GPIO interrupt line 6 and write-one-to-clear status
  0x088CE050; this does not by itself prove signal generation or polarity.

## Bounded next target step

1. Collect a real guest WLAN activation trace on the user-authorized
   build: board power, IOCR2, host STATUS/DATA, timestamps, TX/RX counts,
   GPIO IRQ mask/ack. Compare against the proven constructor and polling
   contract. It is not yet a complete on-device trace.
2. Establish target identity from hardware/service documentation and
   exact gSPI wire shift order, CS boundaries and startup exchange.
   Firmware accepts several chip IDs; this is not proof of which physical
   chip is populated. Keep all effects of a passive observer separate
   from a target emulator.
3. A model must implement evidence-backed full-duplex word exchange,
   register reads and writes, startup/backplane clock semantics, exact
   device boot-code loading, and asynchronous interrupt delivery. Do not
   turn expected signatures, clock-ready flags or arbitrary chip IDs into
   synthetic successful replies. Only proceed to guest network stack
   integration after real boot/interrupt behavior is validated.

Nothing here changes production runtime behavior or gives the guest
network access.
