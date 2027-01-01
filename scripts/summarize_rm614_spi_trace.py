#!/usr/bin/env python3
"""Summarize RM-614 C3EmuBus rolling Logcat snapshots; this tool only reads a log."""
import argparse
import json
import re
from pathlib import Path

from summarize_rm217_bse_trace import decode_trace_bytes

RANGE = "088D0000-088D1FFF"
# The two distinct, firmware-specific observations documented in
# docs/experiments/C3EMU_SPI_HOST_CONTRACT.md. They are signatures, not
# executable emulated device responses or proof of a guest boot outcome.
# Keep legacy 0x04 exactly: firmware re-verification found that it means RX
# ready (shift 29 / BMI), not TX ready as the November model assumed. The
# old repeated empty-data read plus 0x04 was a false-ready drain loop.
# A corrected no-target master returns TX-only 0x02 and must not match it.
TX_POLL = ("R1", "088D000C", "00000000", "8073A838")
RX_DATA = ("R2", "088D0008", "00000000", "8072BB4A")
LEGACY_RX_STATUS = ("R1", "088D000C", "00000004", "8072BB4C")
TX_FINAL_WRITE = ("W1", "088D103C", "00000081", "8081054C")
RING_CAPACITY = 24
HEX32 = re.compile(r"^[0-9A-Fa-f]{8}$")
PID_TIME = re.compile(r"C3EmuBus\(\s*(\d+)\s*\)")
PID_THREADTIME = re.compile(r"\b(\d+)\s+\d+\s+[VDIWEFAS]\s+C3EmuBus\s*:")


def _uint(value):
    return type(value) is int and value >= 0


def parse_snapshot(payload):
    if not isinstance(payload, dict) or payload.get("range") != RANGE:
        raise ValueError("wrong SPI range")
    count, buffered, overwritten = (payload.get(k) for k in
                                    ("eventCount", "bufferedCount", "overwritten"))
    rows = payload.get("events")
    if not all(_uint(x) for x in (count, buffered, overwritten)):
        raise ValueError("invalid counters")
    if not isinstance(rows, list) or len(rows) != buffered or buffered != min(count, RING_CAPACITY):
        raise ValueError("invalid ring size")
    if buffered + overwritten != count:
        raise ValueError("inconsistent ring counters")
    normalized = []
    for row in rows:
        if not isinstance(row, list) or len(row) != 5:
            raise ValueError("malformed event row")
        icount, op, address, value, pc = row
        if not _uint(icount) or op not in ("R1", "R2", "R4", "W1", "W2", "W4"):
            raise ValueError("malformed event operation")
        if any(not isinstance(x, str) or not HEX32.fullmatch(x)
               for x in (address, value, pc)):
            raise ValueError("malformed hexadecimal event")
        address, value, pc = (x.upper() for x in (address, value, pc))
        if not 0x088D0000 <= int(address, 16) < 0x088D2000:
            raise ValueError("event lies outside selected SPI window")
        if normalized and icount < normalized[-1][0]:
            raise ValueError("nonmonotonic instruction counter")
        normalized.append((icount, op, address, value, pc))
    return count, overwritten, normalized


def signature(rows):
    """Require 8 consecutive matching events in the visible ring tail."""
    events = [tuple(row[1:]) for row in rows[-8:]]
    if len(events) != 8:
        return "other"
    if all(event == TX_POLL for event in events):
        return "observed_tx_ready_poll_signature"
    if all(event == (RX_DATA, LEGACY_RX_STATUS)[(i + (events[0] == LEGACY_RX_STATUS)) % 2]
           for i, event in enumerate(events)):
        return "matches_legacy_false_rx_ready_drain_signature"
    return "other"


def polls_before_board_write(rows):
    """Count the visible TX polls immediately before the documented terminal write.

    The captured old guest has 23 of these polls then the write at the end
    of its ring; snapshots later repeat unchanged. Never infer a timeout or
    additional events from this single observed sequence.
    """
    if not rows or tuple(rows[-1][1:]) != TX_FINAL_WRITE:
        return 0
    count = 0
    for row in reversed(rows[:-1]):
        if tuple(row[1:]) != TX_POLL:
            break
        count += 1
    return count


def summarize(lines):
    runs = []
    malformed = 0
    # Android logs can span multiple processes/restarts or repeated snapshots.
    last = None
    run = None
    for line in lines:
        marker = "capture=spi-mmio "
        if marker not in line or "C3EmuBus" not in line:
            continue
        try:
            payload = json.loads(line.split(marker, 1)[1])
            count, overwritten, rows = parse_snapshot(payload)
        except (ValueError, TypeError, KeyError):
            malformed += 1
            previous_signature, streak = None, 0
            continue
        max_icount = rows[-1][0] if rows else 0
        pid_match = PID_TIME.search(line) or PID_THREADTIME.search(line)
        pid = pid_match.group(1) if pid_match else None
        if (last is None or count < last[0] or max_icount < last[1]
                or (pid is not None and last[2] is not None and pid != last[2])):
            run = {"snapshots": 0, "first_event_count": count,
                   "last_event_count": count, "last_overwritten": overwritten,
                   "max_visible_tx_polls_immediately_before_board_write": 0,
                   "advancing_signature_counts": {}, "longest_advancing_streak": {},
                   "last_visible_events": []}
            runs.append(run)
            previous_signature, streak = None, 0
            last = None
        run["snapshots"] += 1
        run["last_event_count"] = count
        run["last_overwritten"] = overwritten
        run["last_visible_events"] = rows
        key = "max_visible_tx_polls_immediately_before_board_write"
        run[key] = max(run[key], polls_before_board_write(rows))
        sig = signature(rows)
        if last is None or count > last[0]:
            counts = run["advancing_signature_counts"]
            counts[sig] = counts.get(sig, 0) + 1
            streak = streak + 1 if sig == previous_signature else 1
            previous_signature = sig
            longest = run["longest_advancing_streak"]
            longest[sig] = max(longest.get(sig, 0), streak)
        elif rows != previous_rows:
            # A same-counter but changed-ring snapshot is not independent
            # evidence. Break the streak rather than silently merging it.
            previous_signature, streak = None, 0
        # If a mixed-format or copied line omits PID, retain the last known
        # PID so the next known process change is still a hard boundary.
        known_pid = pid if pid is not None or last is None else last[2]
        last = (count, max_icount, known_pid)
        previous_rows = rows
    for run in runs:
        run["repeated_poll_evidence"] = [
            name for name, streak in run["longest_advancing_streak"].items()
            if name != "other" and streak >= 3]
    return {"runs": runs, "malformed_snapshots": malformed,
            "scope": "Visible rolling tails only; gaps and resets can hide accesses. "
                     "TX polls before the board write are a maximum within one snapshot, "
                     "not a sum over repeated dumps. "
                     "The legacy false-RX-ready match describes the old model signature; "
                     "it does not prove which build generated an arbitrary log. "
                     "A signature is not proof of a timeout, continuous polling, "
                     "chip identity, or network connectivity."}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", type=Path)
    args = parser.parse_args()
    result = summarize(decode_trace_bytes(args.log.read_bytes()).splitlines())
    print(json.dumps(result, indent=2))


if __name__ == "__main__":
    main()
