# RM-614 08.71: actual local GPDS/PEP and cellular data feasibility

Scope: independent read-only investigation on the owner's firmware
(RM-614.zip SHA-256
5239534da21345e5fc7bc1fbe5277f7d25a7798e9196742fcc77dc5d34445b11)
and pre-existing private cloud boot observations. Source reviewed at
0.4.4 candidate tree 2bd4449af0c5956d314a15e5e443c6381ae9a43d.
No device, SIM, paid cellular service, external packet traffic, guest
firmware modification, private payload, or network access was introduced.
This additive report and a standalone log summarizer do not change the
emulator, register any simulated modem, or make a network appear connected.

## What is already present

- The current emulator models an **absent SIM** (`sim.rs`): release reset
  schedules ATR timeout, status NO_ATR and the corresponding SIM interrupt.
  It does not implement a card response, filesystem or subscriber registration.
- The DSP model consumes MCU command/status rings and handles a limited
  audio and memory subset. TDMA frame IRQ cadence is not an RF/GPRS base
  station or packet radio implementation. The original modem software
  already resides in the owner's MCU image.
- `isi.rs` observes messages at the existing guest send/receive functions;
  no external modem endpoint, registration emulator, PDP adapter or packet
  bridge exists. The Android manifest only declares VIBRATE, not INTERNET;
  inspecting core/JNI/Kotlin found no real packet egress implementation.
  Adding merely INTERNET permission would not implement the guest transport.

## Real GPDS observations, not a guessed protocol

The [Nokia-authored oFono 1.4 GPDS definitions](https://kernel.googlesource.com/pub/scm/network/ofono/ofono/+/1.4/drivers/isimodem/gpds.h)
identify resource 0x31 and IDs 0x12 = configuration response,
0x07 = context-configuration response. The
[packet attach client](https://kernel.googlesource.com/pub/scm/network/ofono/ofono/+/1.4/drivers/isimodem/gprs.c)
and [PDP context client](https://kernel.googlesource.com/pub/scm/network/ofono/ofono/+/1.4/drivers/isimodem/gprs-context.c)
document their distinct status layouts. In the existing original-guest
boot record there are two observed 0x31 send-hook responses:

| Class | Encoded device route | Public status layout |
|---|---|---|
| 0x12 configuration | same (both encoded device bytes 0) | OK |
| 0x07 context configuration | same (both encoded device bytes 0) | OK |

No captured ATTACH request/response, ACTIVATE request/response, activation
indication or IP packet is established by this record. The record is bounded
boot logging, not a complete protocol trace and not an actual capture of
the cellular selection action. Lack of a message is not proof it can never
occur. In particular, configuration is not registration or activation.
A SIM-related record with different low two device-byte bits does not
establish a different device: the public [Linux PhoNet header](https://docs.kernel.org/networking/phonet.html)
uses those bits for the object identifier. The exact GPDS observations
above are even stronger: the full device bytes match.

Run `python scripts/inspect_rm614_gpds_route.py <existing local log>`.
The tool keeps only classified aggregate counts and known response-status
categories. It identifies send and receive hook observations separately
rather than counting them as independent transactions. It does not print
message payload, endpoints, transaction identifiers, APN, IP addresses,
data packets or subscriber values. It explicitly reports packet verification
as not performed. Ten synthetic tests cover stage distinctions, same-device
object multiplexing, malformed/partial input and privacy.

## In this firmware the service and data endpoints are already local

Independent static examination of the original owner's MCUSW (linked
base 0x80130000), including confirmed PC-relative references to diagnostic
labels, identifies more than generic protocol similarity:

| Original routine / observed control flow | Evidence and limitation |
|---|---|
| GPDS internal glue dispatcher, 0x8074FEE4 | Checks local GPDS server initialisation and submits messages to an internal service; source labels identify GPDS glue. Corroborates same-device boot responses. |
| Attach handler 0x808D0E4C and local context activation handler 0x808D17F4 | Original routines handle service requests; the activation handler validates a bounded context table and checks context/registration-related state. |
| Context activation lower-layer call near 0x8091A2BE | Builds IP configuration options and calls the existing PCHEx_SendPDPActivateReq wrapper (0x807C7480). That routine belongs to the Broadcom cellular stack, not the current emulator. Registering a PhoNet host endpoint does not implement this state machine. |
| PEP uplink handler at 0x8091DD70 | Tests data message type 0x20. For the plain-path mode selector value 2, resolves an existing context's Broadcom CID, obtains packet length through the guest helper, removes the three-byte pipe header and calls PCHEx_SendSNPDUReq at 0x807C7580 (CID, data pointer, length). Nearby other mode branches process nonframed PPP/control rather than the plain path. |
| PCHEx_SendSNPDUReq wrapper at 0x807C7580 / actual downstream 0x80831ED8 | Validates CID/context in lower-layer tables and returns error on missing/incorrect state. Some code paths handle locally terminated PPP. There is no evidence that the Radio/PDP bearer has been established or that an uplink reached it in this no-SIM capture. |
| Downlink callback at 0x8073A908 | Maps Broadcom context ID to pipe handle, obtains its live PEP object, rejects missing object or invalid handle, allocates packet storage, constructs an inner pipe data message with the 0x20 ID and resolved handle, copies descriptor data, and submits an internal GPDS notification. A nonframed PPP path conditionally includes its protocol bytes. This is a narrow **candidate observation boundary**, not an externally established injection ABI. |
| Guest GPRS network-interface output at 0x802375E0 (diagnostic xref) | Original code accepts specific address-family values, copies chained packet storage into a buffer, and invokes a dynamic output callback near 0x80237618. There is already a genuine guest network stack above this bearer. Callback ownership, exact buffer layout, and registration contract require runtime evidence. |

Public Linux [PEP data handling](https://kernel.googlesource.com/pub/scm/linux/kernel/git/torvalds/linux/+/79ba9db003f7a58cdd690e809c7f298380dc5082/net/phonet/pep.c)
and [message definition](https://kernel.googlesource.com/pub/scm/linux/kernel/git/joro/iommu/+/2b5260a53c6fba055a38e8cee6a6d94947e6e91e/include/net/phonet/pep.h)
independently corroborate data ID 0x20 and a three-byte plain pipe
data header. This does **not** prove the rest of the Linux external
modem contract is interchangeable with the phone's internal glue.
One internal GPDS dispatch path uses a private notification with outer
ID 0x0D and an inner pipe payload; public GPDS 0x0D is normally a
deactivation indication. The analyzer therefore deliberately marks
0x0D ambiguous, never classifies it as proof of a disconnect or IP packet.

The packet-data control flow is thus an existing guest server over its
integrated Broadcom communications stack. We should not duplicate or
replace the service with a generic external oFono-inspired responder.
It would conflict with a running server and falsely present registration
or PDP success. The plain PCHEx boundary and PEP callback may eventually
support an honest virtual packet-data backend after the lower-layer
contract and lifecycle are established, but an IP bridge by itself
cannot create/enable those objects. PCHEx_SendSNPDUReq is not a generic
raw socket. No guessed context IDs, SIM identity, carrier, credentials,
radio auth responses, network attach, addresses or host-side TCP success
are introduced.

## Practical alternatives and next acceptance

Nokia's RM-614 user-guide [packet data and Bluetooth section](https://fcc.report/FCC-ID/QTLRM614/1278919.pdf#page=22)
describes the cellular packet service, and the later [guide's Bluetooth
NAP section](https://www.manuallib.com/download/pdf0/NOKIA-C3-00-USER-GUIDE%282%29.PDF#page=27)
requires the *phone* to have Internet before the PC can share it.
This does not establish a supported Bluetooth PAN client or reverse
tether. USB/DUN modem tethering is similarly not evidenced as an
inbound Internet transport for this guest. Do not add it merely because
a host phone supports tethering.

The documented WLAN route is currently closer to a legitimate working
transport (no SIM registration; distinct physical gSPI device under
research); its missing initialization/clock contract remains the blocker.
Cellular requires the additional SIM/registration/PDP and PEP lifecycle
model and cannot be assumed a faster path around that chip.

If continuing cellular specifically, a fresh cloud-only local capture
of opening the cellular data option on the unchanged guest, using a
factory image and no external network, should count GPDS/registration
message names and statuses without identifying or logging credentials.
The historical log used here did not include that interaction. If the
no-SIM condition blocks it before attach (as expected), the next
evidence must be an authorized documented test modem/SIM protocol or a
realistic offline board-level capture from an original instrumented
device. It cannot be inferred by forcing packet-data-ready flags or
making a fake carrier identity. First establish actual guest request,
registration result, active context/pipe lifecycle, flow control, payload
direction, size and buffer ownership. Then design the egress adapter
only for an explicit virtual network.

For either transport, the Android side needs a separately authorized
network permission and user-controlled egress policy. A user-mode
network backend can translate guest traffic into host connections (see
[QEMU networking](https://www.qemu.org/docs/master/system/devices/net.html)).
A real cellular data path here would be translated using a validated IP
boundary, not assume that Android raw sockets/TUN alone handle packet
routing. Verify packet exchange first with an isolated local service:
a self-authored simple MIDlet using the ordinary
[MIDP HTTP API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/io/HttpConnection.html)
can ask for an exact test response while the local server independently
records the request. Then native Browser download of a self-authored
JAD/JAR, DNS, TCP, and actual HTTP content, before any public site.

Opera's official [basic-phone page](https://www.opera.com/mobile/basic-phones)
still describes an Opera Mini offering, and its
[feature-phone developer help](https://help.opera.com/en/making-sites-work-opera-mini/)
describes the full proxy architecture. Neither proves that this old
bundled build's particular proxy/protocol/TLS endpoint works today.
Do not declare the service defunct without verification or use Opera
Mini alone as the network acceptance test. Test local transport first;
then verify legacy service compatibility only on authorized external
egress. No certificate validation bypass, impersonation, or simulated
pin/auth success.

**Result:** a genuine local packet-data boundary has now been narrowed
with original routines and observed local service traffic. There is not
yet a credible, documented active cellular bearer to connect to a host
bridge. No production modem candidate was justified. Existing 0.4.4,
C3 WLAN research and user data remain unchanged.
