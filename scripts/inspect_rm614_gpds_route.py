#!/usr/bin/env python3
"""Read-only GPDS route evidence for the RM-614 emulator.

Consumes a locally recorded c3emu ISI log. Emits only aggregated GPDS message
classes, same/different encoded-device direction and documented status classes.
No payload bytes, transaction IDs, endpoint IDs, credentials or subscriber
data are emitted. This neither implements a modem nor sends/receives packets.
"""
from __future__ import annotations

import argparse
from collections import Counter
import json
from pathlib import Path
import re
import sys

MAX_BYTES = 64 * 1024 * 1024
MAX_LINE_BYTES = 8192
# Resource 0x31 and message IDs from Nokia's public oFono 1.4 gpds.h.
# Status layout from gprs.c / gprs-context.c for the indicated responses only.
MESSAGES = {
    0x00: "LL_CONFIGURE_REQ",
    0x01: "LL_CONFIGURE_RESP",
    0x02: "CONTEXT_ID_CREATE_REQ",
    0x03: "CONTEXT_ID_CREATE_RESP",
    0x04: "CONTEXT_ID_CREATE_IND",
    0x05: "CONTEXT_ID_DELETE_IND",
    0x06: "CONTEXT_CONFIGURE_REQ",
    0x07: "CONTEXT_CONFIGURE_RESP",
    0x08: "CONTEXT_ACTIVATE_REQ",
    0x09: "CONTEXT_ACTIVATE_RESP",
    0x0A: "CONTEXT_ACTIVATE_IND",
    0x0B: "CONTEXT_DEACTIVATE_REQ",
    0x0C: "CONTEXT_DEACTIVATE_RESP",
    0x0D: "CONTEXT_DEACTIVATE_IND_OR_PRIVATE_NTF",
    0x11: "CONFIGURE_REQ",
    0x12: "CONFIGURE_RESP",
    0x13: "ATTACH_REQ",
    0x14: "ATTACH_RESP",
    0x15: "ATTACH_IND",
    0x16: "DETACH_REQ",
    0x17: "DETACH_RESP",
    0x18: "DETACH_IND",
    0x19: "STATUS_REQ",
    0x1A: "STATUS_RESP",
    0x1E: "TRANSFER_STATUS_IND",
    0x1F: "CONTEXT_ACTIVATE_FAIL_IND",
    0x20: "LL_BIND_REQ",
    0x21: "LL_BIND_RESP",
    0x22: "CONTEXT_STATUS_REQ",
    0x23: "CONTEXT_STATUS_RESP",
    0x24: "CONTEXT_STATUS_IND",
    0x25: "CONTEXT_ACTIVATING_IND",
    0x2D: "ATTACH_FAIL_IND",
    0x2F: "CONTEXT_DEACTIVATING_IND",
    0x30: "CONFIGURATION_INFO_REQ",
    0x31: "CONFIGURATION_INFO_RESP",
    0x32: "CONFIGURATION_INFO_IND",
    0x33: "CONTEXT_AUTH_REQ",
    0x34: "CONTEXT_AUTH_RESP",
    0x37: "RADIO_ACTIVITY_IND",
}
# min payload length, status byte offset seen in public host driver.
# Deliberately don't classify status for indications or variable/private layouts.
STATUS = {
    0x01: (2, 1), 0x03: (2, 1), 0x07: (2, 1),
    0x09: (6, 1), 0x12: (1, 0), 0x14: (2, 0), 0x17: (2, 0),
}
HEADER = re.compile(
    r"(?<![A-Za-z])(?P<kind>ISI|RECV) res=0x(?P<resource>[0-9a-f]{2})"
    r" id=0x(?P<id>[0-9a-f]{2}) (?P<src>[0-9a-f]{2}):[0-9a-f]{2}"
    r" -> (?P<dst>[0-9a-f]{2}):[0-9a-f]{2} tr=[0-9a-f]{2}"
    r" len=(?P<length>[0-9]{1,5}) \[(?P<payload>[^\]\r\n]{0,512})\]",
    re.IGNORECASE,
)


def is_same_device(src: int, dst: int) -> bool:
    # Public PhoNet network header multiplexes object IDs in the low 2 bits.
    return (src & 0xFC) == (dst & 0xFC)


def aggregate(lines) -> dict:
    counts = Counter()
    malformed = 0
    truncated = 0
    capped = 0
    for line in lines:
        if len(line) > MAX_LINE_BYTES:
            # Reject overlong input, never echo it or log its body.
            malformed += 1
            continue
        m = HEADER.search(line)
        if not m or m["resource"].lower() != "31":
            continue
        n = int(m["length"])
        if not 4 <= n <= 65535:
            malformed += 1
            continue
        p = m["payload"].split()
        if len(p) > min(n - 4, 62) or any(
            not re.fullmatch(r"[0-9a-fA-F]{2}", v) for v in p
        ):
            malformed += 1
            continue
        if len(p) < min(n - 4, 62):
            truncated += 1
        elif n - 4 > 62:
            capped += 1  # the existing logger emits no more than 62 payload bytes
        mid = int(m["id"], 16)
        name = MESSAGES.get(mid, f"UNKNOWN_{mid:02X}")
        kind = "send_hook" if m["kind"].upper() == "ISI" else "receive_hook"
        route = ("same_encoded_device" if is_same_device(int(m["src"],16), int(m["dst"],16))
                 else "different_encoded_device")
        status = "unclassified"
        if mid in STATUS:
            minimum, index = STATUS[mid]
            if n - 4 >= minimum and len(p) >= minimum:
                code = int(p[index], 16)
                status = {0: "error", 1: "ok", 2: "fail"}.get(code, "other")
            else:
                status = "insufficient_status_bytes"
        counts[(kind, route, name, status)] += 1
    rows = [dict(hook=k, route=r, message=m, documented_status=s, count=c)
            for (k,r,m,s), c in sorted(counts.items())]

    def observed(name, status=None):
        return sum(row["count"] for row in rows if row["message"]==name
                   and (status is None or status==row["documented_status"]))

    return {
        "gpds_hook_observations": sum(counts.values()),
        "malformed_rows": malformed,
        "truncated_rows": truncated,
        "payload_prefix_only_rows": capped,
        "rows": rows,
        "stage_observations": {
            "configure_ok": observed("CONFIGURE_RESP", "ok"),
            "context_configure_ok": observed("CONTEXT_CONFIGURE_RESP", "ok"),
            "attach_requests": observed("ATTACH_REQ"),
            "attach_ok_responses": observed("ATTACH_RESP", "ok"),
            "attach_indications": observed("ATTACH_IND"),
            "context_activate_requests": observed("CONTEXT_ACTIVATE_REQ"),
            "context_activate_ok_responses": observed("CONTEXT_ACTIVATE_RESP", "ok"),
            "context_activate_indications": observed("CONTEXT_ACTIVATE_IND"),
            "context_activate_fail_indications": observed("CONTEXT_ACTIVATE_FAIL_IND"),
        },
        "interpretation": {
            "counts_not_unique_messages": True,
            "same_device_not_proof_of_radio_registration": True,
            "configure_not_attach_or_pdp_activation": True,
            "activation_indication_not_proof_of_ip_traffic": True,
            "packet_data_verification": "not_performed",
        },
    }


def inspect(path: Path) -> dict:
    with path.open("rb") as f:
        # Bound reading the actual file, even if it grows after stat.
        raw = f.read(MAX_BYTES+1)
    if len(raw) > MAX_BYTES:
        raise ValueError("capture exceeds 64 MiB")
    if raw.startswith((b"\xff\xfe", b"\xfe\xff")):
        encoding = "utf-16"
    elif len(raw)>=4 and raw[1]==0 and raw[3]==0:
        encoding = "utf-16-le"
    else:
        encoding = "utf-8-sig"
    return aggregate(raw.decode(encoding, errors="replace").splitlines())


def main() -> int:
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument("local_capture", type=Path)
    args=p.parse_args()
    try:
        print(json.dumps(inspect(args.local_capture), indent=2))
    except (OSError, ValueError) as e:
        # Do not echo a filename from an externally supplied record.
        print(f"GPDS inspection failed ({type(e).__name__})", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
