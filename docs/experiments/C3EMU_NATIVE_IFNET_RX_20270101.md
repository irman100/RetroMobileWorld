# RM-614 original network interfaces: fresh RX ABI and lifecycle (2027-01-01)

**Status:** passive cold-boot registration evidence and original driver RX
ABI located. No virtual interface registered or incoming host packet injected.
No working host bridge or Internet is claimed. Builds on
[C3EMU_HOST_LOOPBACK_BRIDGE_20270101](C3EMU_HOST_LOOPBACK_BRIDGE_20270101.md)
and corrected 0.4.4 source tree. Owner-provided 08.71 MR firmware only;
no original binary, symbols, data, private capture, or phone disk distributed.

## Original registration

The static call sites of common allocation, name initialization and attach
identify three pre-existing cloner classes. Their names/constructors are
consistent with original diagnostics and descriptors:

| Class | Constructor | if_alloc type | Initial flags | Output | Input/receive |
|---|---|---:|---:|---|---|
| eth_netif | 0x80236292 | 6 | 0x8002 | 0x802364E3 after Ethernet attach | 0x802360B8 raw receive callback; final 0x80236C99 if_input |
| gprs_netif | 0x802376AA | 24 | 0x8802 | 0x802374F7 | 0x8023747F raw receive/input |
| lo | 0x80237BEA | 24 | 0x8008 | 0x80237ACF | no driver's raw receive callback |

Addresses preserve the ARM Thumb function-pointer low bit where relevant.
The constructors call common if_alloc 0x80390964, if_initname 0x80391A82,
and common if_attach 0x80390E92 (Ethernet uses a link-layer helper
0x80237176 around it). Original clone creation parses an interface name,
reserves a cloner unit and invokes its registered create callback at
0x80235ECC, rolling back reserved unit on error. Clone destruction likewise
uses original registered destructor. No new virtual-driver class is present
in these three identified call sites. Mere allocation isn't registration:
the original if_alloc allocates 0x2f0 bytes, assigns and enters an index table;
if_attach verifies that table ownership, initializes queues/timers, links the
interface into the list, adds link-address state and announces arrival.

Derived field offsets in this firmware:
- softc +0x00; list link +0x08, +0x0c; name buffer +0x10;
  base-name pointer +0x20, unit +0x24, address list +0x28;
- index +0x50 (16-bit), flags +0x58, interface type +0x70, MTU +0x78;
- output pointer +0xdc, input +0xe0, start +0xe4, ioctl +0xe8;
- original bearer/network context ID at +0x10c for network drivers
  (its equality with the current context is also observed for lo0);
- index table global pointer word 0x80F9B1BC, 8-byte entry stride,
  first word is interface pointer. This is an observation only; do not write
  this table manually.

## Fresh, guest-owned RX allocation

Original raw Ethernet receive at 0x802360B8(ifp, buffer, length) validates
nonzero arguments, selects the registered context via 0x80247D9C, offers
the frame to existing raw consumers, and only if unconsumed calls:

```
m_devget_like(buffer, length, offset=2, ifp, copy_fn=NULL)
```

at 0x803801E8. It records receive interface at mbuf +0x18 and calls the
current interface input function at +0xe0. The original GPRS receive
at 0x8023747E passes offset=0 to the same routine, selects its specific
context after allocation, checks M_PKTHDR, accounts input statistics and
hands the buffer to original AF_INET dispatcher at 0x80237E7A.
These are native callbacks from registered drivers, not a public host API.

The shared allocation routine has original five-argument ABI (r0 bytes,
r1 length, r2 offset, r3 ifp, fifth on stack). It validates offset 0..204,
uses header allocation 0x8037F144 where suitable and larger
allocation 0x8037F15C otherwise, sets receive interface and packet total,
allocates subsequent segments and copies bytes using its specified
copy callback or original copy routine. On partial failure it frees
the chain using 0x8037F34A; on success the caller receives ownership
of a new mbuf chain. It is not safe to borrow an outbound mbuf.

Original dispatcher verifies the registered address-family handler.
Depending on current original dispatch configuration and flags, it invokes
the handler inline or transfers ownership to the real queue; no-handler
or full-queue paths release the packet. Observed loopback specifically
takes queued entry 0x80237F06 which schedules 0x80237E28; the consumer
eventually receives the same mbuf via 0x80237E22. Direct dispatch is
not proof that arbitrary caller context is safe.

The [FreeBSD 6 ifnet interface documentation](https://man.freebsd.org/cgi/man.cgi?manpath=FreeBSD+6.0-RELEASE+and+Ports&query=ifnet)
and [FreeBSD mbuf API](https://man.freebsd.org/cgi/man.cgi?query=m_devget&sektion=9)
corroborate the general if_alloc/if_attach/m_devget pattern, and the
[historical FreeBSD netisr implementation](https://cgit.freebsd.org/src/commit/sys/net/netisr.h?id=59dd72d040d5322cb814e17862f22d12f2903e8a)
corroborates direct/deferred distinction. They do not establish this
Nokia fork's offsets, context, callback ownership or permission policy.

## Live cold boot and original HTTP path

Added a bounded observer to the previous self-authored MIDlet harness, using
only existing HLE hooks returning None. Original instruction stream and
arguments are unchanged. The same owner-authorized 08.71 original
guest boots into a fresh in-memory factory disk and presents the normal
network permission prompt. Only the explicit local HTTP port 18080 is tried.

| Stage | Interface | type/index | flags | MTU | current context | ifp context |
|---|---|---|---:|---:|---:|---:|
| original alloc return | unnamed | 24/1 | 0 | 0 | 65535 | 0 |
| original attach entry & return | lo0 | 24/1 | 0x8008 | 16384 | 65535 | 0 |
| subsequent original HTTP SYN ×2 | lo0 | 24/1 | 0x8009 | 16384 | 255 | 255 |

All six lifecycle/usage snapshots (alloc, attach entry, attach return,
constructor complete, and two SYNs) showed that index
1's table slot really points at the original interface. The observed
output function is 0x80237ACF; ioctl pointer 0x80237B8F; input pointer
zero, as expected for this class. The normal guest has actually enabled
the interface by the time the two IPv4 SYNs are sent. Both SYNs again
used 256-byte original pool mbufs with M_PKTHDR, offset +68 and length60,
were queued and passed to original 0x80239DFF, and were released by
original guest. No eth/gprs constructor, device receive callback, or
new RX allocation occurred during this bounded cold-boot/HTTP experiment.
The host server received its separate self-test, and zero guest HTTP.

## Decision and practical next prerequisite

The packet allocator is now located substantially more precisely, but
there is still **no legitimate independent registered virtual interface
or permitted bearer route**. The live lo0 has context 255 on output;
it is not a newly authorized network and its 127/8 addresses cannot
silently become host addresses. The real Ethernet/GPRS RX wrappers
call a context-selector, which writes the original active context from
the guest's own 256-entry context table (derived global current ID
0x80F9CB28). Even a genuinely fresh mbuf is insufficient if the interface,
context, and task are invalid. No existing Ethernet/GPRS raw provider
registered under these conditions; existing hardware path remains blocked.

Next viable experiment is not another SYN capture. Establish the legitimate
NGA/bearer-provider creation path with its context ID assignment, public
driver-side callback registration, context removal, normal guest routing
and permission checks, using an actual naturally registered interface
or a documented test driver entry. Then find the original driver's RX
callback task and how an authorized bytes buffer is delivered to it safely.
A future explicit virtual class may be able to use original allocation,
attach and enqueue while representing a genuinely available local endpoint
rather than counterfeit WLAN/GPRS. It must preserve guest permission
prompts and not fake route, modem, TLS or identity. No arbitrary HLE
guest call/PC redirection, RAM structure creation, false interface flags,
or RX injection is justified here.

When that boundary is proven, use a real user-mode TCP/IP backend and
locally bound self-authored HTTP service. Verify independently that host
service actually receives the guest request and returns real response
through original stack. Retain refusal, timeout and reset semantics.
Do not inject synthetic successful socket/attach results or claim
internet after only a SYN. No production emulator changes have been made.


A narrowly declared, explicitly enabled local proxy is a different possible
experiment: a self-authored MIDlet intentionally addresses a dedicated
guest-local endpoint and a real host listener supplies the service. With
proven safe fresh-RX scheduling and correct transport, that can demonstrate
local guest-to-host application networking without asserting a radio attached.
It would apply only to the selected app/destination/port; it would not
silently map guest 127/8, create a generic route, make Opera Mini compatible
or demonstrate Internet. A safe asynchronous callback and independent
correct TCP backend are still missing, so that proxy was not implemented.
