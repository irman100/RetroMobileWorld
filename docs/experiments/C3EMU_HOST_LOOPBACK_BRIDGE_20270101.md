# RM-614 08.71: guest TCP evidence and host-network bridge decision (2027-01-01)

**Status:** original guest TCP path and packet lifetime observed. No host bridge,
internet, cellular attachment, WLAN association, or production change demonstrated.

## Scope and repeatability

The original owner-supplied RM-614 08.71 firmware (MR variant) boots on the
corrected 0.4.4 core snapshot. This experiment uses a new in-memory factory
disk, writes only our self-authored JAD/JAR into the normal games directory,
opens it via the original Nokia menu, and approves Nokia's normal network
permission prompt. No production APK, persistent phone disk, firmware file,
security policy, network credential, or radio status is modified.

The only destination is IPv4 loopback port 18080. A self-authored host HTTP
server listens on **127.0.0.1 only**, and a proxy-disabled host client
successfully requests its /hello resource. A marker separates this host-only
self-test from guest attempts. No external service is contacted. Guest-side
127.0.0.1 is **guest** loopback, not host loopback.

The core's existing HLE hooks are used strictly as observers: every hook returns
None, leaving original guest computation, arguments, return and scheduling
untouched. Packet observers accept only nonfragmented IPv4 TCP loopback packets
whose source or destination port is 18080. Emit metadata only, no TCP payload.

## Genuine observations

- First fresh boot: the original Java MIDP HTTP Connector.open returned, and
  getResponseCode entered original BSD socket creation and loopback output.
  The host saw only its own self-test request. Guest eventually showed its
  normal "No networks available" UI; our app's detail view reported
  java/io/IOException while opening the connection.
- Separate raw SocketConnection attempt subsequently reached the original
  guest permission prompt but hit BB H/W watchdog reset (PC 0x80702931)
  before the watched native socket boundary. It is not evidence that raw
  TCP itself works or that WLAN is available; the bearer selection remains
  unverified.
- Second fresh boot, HTTP again: five actual TCP SYN outputs (IPv4 packet
  length 60 bytes, flags 0x02, no payload, source/destination loopback,
  destination port 18080). Each reaches original AF_INET netisr ingress
  using the same mbuf. No host HTTP request or TCP response.
- Third fresh boot: original callback and release traced twice: it received
  the same SYN mbuf at handler 0x80239DFF and the original mbuf-free routine
  consumed that pointer. No allocator wrapper provenance from hooks installed
  only after app startup.
- Final fresh boot, passive common-pool observer installed before startup:
  two more SYNs had the same packet lifetime and actual original allocation
  provenance, 256-byte pool object, data at +68, first-segment length 60,
  M_PKTHDR flag bit value 0x2, and extent through allocation end 188 bytes.
  (This is observed inline extent, not a promise that arbitrary future mbufs
  or clusters have that capacity.) Neither assigned high-level allocator
  wrapper was observed for those pointers. Host server again had no guest
  requests. No synthetic ACK, packet, socket descriptor, false success or
  direct write was inserted.

## Firmware-specific ABI evidence (addresses are observations, not a portable SDK)

All addresses below identify derived function boundaries in original firmware
08.71 MR. No firmware bytes or disassembly listing included.

| Boundary | Observed or static state | Meaning |
|---|---|---|
| 0x803832EE | actual HTTP call | socket creation |
| 0x80237ACE | actual SYN | loopback output, mbuf argument r1 |
| 0x8023796E | derived exact caller | if_simloop, original loopback path |
| 0x80237F06 | actual AF=2 and same mbuf | netisr ingress, r0 address family, r1 mbuf |
| 0x80391AE0 | static call from ingress | queue insertion, ownership transfer; full-queue handling by original code |
| 0x80237E28 -> 0x8024C488 | static | original scheduling path |
| 0x80237DEE -> 0x80237E22 | static and callback observed | queue removal then call registered handler with mbuf in r0 |
| 0x80239DFF | actual callback | original IPv4 input handler |
| 0x8037F34A -> 0x8037F328 | release observed at latter | original chain release and mbuf-free |
| 0x8037E3B4 / 0x8037E492 | common allocation return observed | object pointer r6, pool r4, pool allocation size at +0x4c |

Observed mbuf structure (little-endian words): next +0; queue-next +4
(derived); data +8; segment length +0xc; flags +0x10; receive interface
+0x18 (derived); packet total +0x20. Original 0x8037F12C, 0x8037F144,
0x8037F15C and 0x8037F172 are candidate allocation wrappers with
different inline/header/cluster behavior. The observed SYN came from the
common 256-byte allocation pool, not a proven specific high-level wrapper.
A copy/flatten call in if_simloop is for diagnostics, not an RX injection API.

The firmware also contains native NGA socket wrappers (domain, type, protocol,
descriptor/task management and error mapping differ from host POSIX). Some
native layers execute before the app and the actual HTTP test uses the BSD
socket path; replacing a Java or NGA return value with a Linux/Android host
descriptor would not establish correct semantics or establish a real network.

## What is still missing

The original TCP/IP stack is usable at least through the verified local SYN
path. It does not yet send to a host NIC. Do not redirect 127/8 globally,
falsely mark a radio attached, fabricate a SYN-ACK, bypass the guest's
permissions, or inject a new mbuf merely because internal addresses are known.

The bounded missing ABI is interface initialization/routing plus **fresh
receive-buffer ownership and asynchronous original guest task/queue context**:
which legitimate guest interface owns receive buffers, its permitted allocation
flags, interface pointer/reference, initialization, lifetime, callback context,
and complete error/queue-full semantics. None of that was proven by the
observed outbound-packet allocator. Outbound mbufs remain guest-owned and are
not safe to reuse as an incoming packet. The original allocator must not be
invoked blindly from arbitrary HLE context.

## Proposed genuine path

1. Independently trace an original guest interface's initialization and RX
   handler from a naturally acquired frame; prove pool, task, ownership and
   asynchronous delivery, including queue-full and error release. Use only
   owner-authorized observations or a documented implementation.
2. Prototype a distinct, explicitly enabled virtual interface instead of
   claiming a WLAN or GPRS session. Preserve guest routing policy and
   permissions and isolate guest loopback. Use a dedicated test address or
   narrowly declared mapping; no global 127/8 redirect. A mature user-mode
   network implementation should process real TCP state, checksums,
   retransmissions, flow control, MTU and closing/race conditions.
3. Permit only the named local loopback test destination in a first test.
   Inject a newly owned, correctly initialized receive buffer through the
   verified original scheduling path. Verify real native guest TCP handshake,
   actual host HTTP request and response body/status observed by the original
   MIDlet, repeat, FIN/RST, refusal, timeout, full queue and reset behavior.
   This cannot be claimed complete until the observed host application actually
   receives the guest request.
4. Only after separate authorization and local success consider external
   destinations, stronger isolation and DNS/IPv6. Guest TLS/authentication
   stays intact. Old Opera Mini may depend on services and protocols that no
   longer work even when a guest obtains actual TCP/IP; test generic network
   functionality first.

No implementation of the host forwarding path is attached or enabled in the
emulator. This source kit is a diagnostic reproducer, not production transport.
