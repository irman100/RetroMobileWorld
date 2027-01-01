# RM-614 logical board endpoint and stronger candidate identity

The actual research-build emulator trace confirms a single transaction:
IOCR2 W1=0x81 at initialization (PC 0x808101F8), W1=0x80 at
0x8081041E, DATA W2=0 at 0x8073A842, then W1=0x81 at 0x8081054C.
The timestamp order is begin, data, end; exactly one TX, zero RX; the
watchdog fatal trace again reports current PC 0x80702930. This corroborates
the previous no-target timeout replay and the logical transaction bracket.
The existing GPIO return trace includes 0x088CE014 changing from
0x21400000 to 0x20400000 at PC 0x8075C7A6 (bit 24 cleared, logical pin 56).
This is consistent with the WLAN power-off call in original WlanHpaImpl.
Its prior static power-on call sets that same pin high. The supplied
rolling log did not retain power-on; it includes gaps. IRQ mask bit 26
was already clear in the final read and write, not a positive IRQ.
Actual software register markers do not themselves prove physical voltage,
SS polarity, MISO shift order, clock timing or exact fitted silicon.

## Explicit board endpoint contract

The existing SoC SpiHost now provides an optional board-specific endpoint
trait in addition to its existing direct, independent controller-test
target API. No target is attached by default. The bus already forwards
all MMIO writes to SpiHost; the new gate observes exactly the 32-bit
GPIO bank write (0x088CE014 bit24) and the 8-bit IOCR2 bracket values.
It does not intercept existing backing storage, synthesize data, change
GPIO IRQ, set a guessed clock or return a chip ID.

- A supplied endpoint receives explicit logical power and selection changes.
- Exact IOCR2 0x80 opens a logical transaction only while powered;
  0x81 closes it; other unproven modes conservatively do not select it.
  Power-off closes selection first, and power-on alone does not select.
- DATA words are routed only to an explicitly attached powered-and-selected
  endpoint. The endpoint must supply its own sampled receive word via
  Option<u16>; None or absent endpoint never makes RX-ready true.
- Sideband activity alone cannot fill RX FIFO or assert readiness.
  Detach closes the endpoint and clears old RX FIFO; cold host reset
  creates fresh default state without an endpoint. Already received FIFO
  contents are not invented or implicitly cleared merely by deselect/power.
- Existing direct target tests are unaffected and remain independent of
  this board-specific gate. No production code attaches a board endpoint.

A unit-test-only controlled endpoint returns a deliberately arbitrary known
test value to verify transport routing, never a Broadcom reply. The
actual emulator bus test additionally verifies register backing values
stay unchanged. Default no-target behavior still reaches the real guest's
timeout; this patch does not fix WLAN connectivity or bypass watchdog.

## Candidate BCM4329B1 from original Bluetooth patch resource

An independent structural search of the hash-verified owner MCUSW finds
the public silicon designation BCM4329B1 inside a vendor HCI Write_RAM
record at resource offset 0xD7D4AD (name offset 0xD7D4B9).
The complete aligned record chain beginning 0xD7D47C and ending
0xD82029 (exclusive) contains 102 vendor Write_RAM operations 0xFC4C
followed by one Launch_RAM 0xFC4E, with two-byte record prefix 1.
Resource SHA-256:
7d2493dd455ca87b36f3470872bbcd27829f1337c7eb44902e7868f28b66d66f.
The name occurs in that payload, not as an observed hardware read response.
No payload is exported.

The public Broadcom manufacturer datasheet describes BCM4329 as combined
Bluetooth/WLAN silicon with independent host interfaces. Infineon's public
Bluetooth utility and Zephyr Infineon driver corroborate the vendor
opcodes as patch-RAM operations. Together with the earlier BCM4329-specific
WLAN IDB conditionals, this is a substantially stronger **candidate**
identity than the host driver allowlist alone. It is not proof that the
Bluetooth resource is selected on a particular populated RM-614 board or
that chipcommon exposes a particular revision value. Do not hardcode this
candidate as a successful response.

Sources:
- Broadcom BCM4329 datasheet: https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/2267/BCM4329_RevF_Sep19%2C2016.pdf
- Infineon MBT vendor command implementation: https://github.com/Infineon/mbt/blob/main/mbt.c
- Infineon Zephyr HCI driver: https://github.com/zephyrproject-rtos/zephyr/blob/main/drivers/bluetooth/hci/hci_infineon_cyw208xx.c

Exact local verification, no extraction or upload:
```sh
python scripts/inspect_rm614_bt_patch_metadata.py /path/to/owner/RM-614.zip
python -m unittest discover -s scripts/tests
cargo test --manifest-path engine/c3emu-core/Cargo.toml --release --no-default-features
```

## Next evidence needed, not another blind diagnostic reinstall

The current emulator trace already establishes the first zero-word wait,
logical bracket, power-off and watchdog. Another identical capture will not
supply the physical target's missing receive bits or proof of identity.
A genuine next input is a verified readable hardware chip marking or
authorized public board/vendor documentation, or a voluntary capture from
an original functioning physical Nokia RM-614 of its power/CS/MOSI/MISO/
clock startup transaction. A passive analyzer on the emulator alone can
never observe a physical device that is not present. The exact user-owned
normal IDB and NVMEM are available locally for later target boot modeling;
do not redistribute them.

One can now implement a target independently against explicit board
callbacks when the return and clock behavior are justified; this patch
does not invent any such endpoint. The startup target still lacks actual
MISO response semantics. A functioning WLAN/IP bridge remains subsequent
work, not a promised result of the board routing layer.
