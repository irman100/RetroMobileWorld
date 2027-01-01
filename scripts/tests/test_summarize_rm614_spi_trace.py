import json
import sys
import subprocess
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from summarize_rm614_spi_trace import (
    summarize, TX_POLL, RX_DATA, LEGACY_RX_STATUS, TX_FINAL_WRITE,
)


def snapshot(count, pattern, start=0, **overrides):
    rows = [[start + i, *pattern[i % len(pattern)]] for i in range(min(count, 24))]
    payload = {"range": "088D0000-088D1FFF", "eventCount": count,
               "bufferedCount": len(rows), "overwritten": count-len(rows),
               "events": rows}
    payload.update(overrides)
    return "01-01 12:00:00 I/C3EmuBus: capture=spi-mmio " + json.dumps(payload)


class TraceTests(unittest.TestCase):
    def test_legacy_false_rx_ready_drain_on_advancing_snapshots(self):
        result = summarize([snapshot(8, (RX_DATA, LEGACY_RX_STATUS)),
                            snapshot(100, (LEGACY_RX_STATUS, RX_DATA), 90),
                            snapshot(150, (RX_DATA, LEGACY_RX_STATUS), 140)])
        self.assertEqual(result["runs"][0]["repeated_poll_evidence"],
                         ["matches_legacy_false_rx_ready_drain_signature"])

    def test_corrected_tx_only_status_cannot_match_legacy_false_rx_ready(self):
        # Synthetic negative control, not a new phone capture: even with the
        # same data/PC sequence, the corrected TX-only 0x02 status is distinct.
        corrected = ("R1", "088D000C", "00000002", "8072BB4C")
        result = summarize([snapshot(24, (RX_DATA, corrected)),
                            snapshot(100, (corrected, RX_DATA), 90),
                            snapshot(150, (RX_DATA, corrected), 140)])
        run = result["runs"][0]
        self.assertEqual(run["advancing_signature_counts"], {"other": 3})
        self.assertEqual(run["repeated_poll_evidence"], [])

    def test_duplicate_does_not_create_evidence(self):
        log = snapshot(8, (TX_POLL,))
        result = summarize([log] * 3)
        self.assertEqual(result["runs"][0]["repeated_poll_evidence"], [])
        self.assertEqual(result["runs"][0]["snapshots"], 3)

    def test_reset_splits_evidence(self):
        result = summarize([snapshot(8, (TX_POLL,)),
                            snapshot(25, (TX_POLL,), 20),
                            snapshot(8, (TX_POLL,))])
        self.assertEqual(len(result["runs"]), 2)
        self.assertFalse(any(run["repeated_poll_evidence"]
                             for run in result["runs"]))

    def test_pid_change_splits_even_if_counters_increase(self):
        logs = [snapshot(8, (TX_POLL,)), snapshot(20, (TX_POLL,), 10),
                snapshot(31, (TX_POLL,), 25)]
        logs = [line.replace("C3EmuBus:", f"C3EmuBus({pid}):")
                for line, pid in zip(logs, (12, 12, 13))]
        result = summarize(logs)
        self.assertEqual(len(result["runs"]), 2)
        self.assertFalse(any(run["repeated_poll_evidence"] for run in result["runs"]))

    def test_threadtime_pid_change_delimits_runs_even_across_missing_pid(self):
        def threadtime(pid, line):
            return (f"11-09 17:35:27.442 {pid:5d}  9982 I C3EmuBus: "
                    + line.split("C3EmuBus: ", 1)[1])

        first = threadtime(1192, snapshot(24, (TX_POLL,)))
        missing_pid = snapshot(50, (TX_POLL,), 30)
        next_process = threadtime(2213, snapshot(95, (TX_POLL,), 70))
        result = summarize([first, missing_pid, next_process])
        self.assertEqual([r["snapshots"] for r in result["runs"]], [2, 1])
        self.assertFalse(any(r["repeated_poll_evidence"] for r in result["runs"]))

    def test_old_capture_terminal_write_is_visible_without_advancing_evidence(self):
        # Recorded ring, event totals and PCs from PROGRESS_LOG §33. The
        # absolute instruction counts here are synthetic, not a recovered trace.
        ring = (TX_POLL,) * 23 + (TX_FINAL_WRITE,)
        logs = []
        for other in (1121, 1135, 1165):
            rows = [[1000 + i * 8, *event] for i, event in enumerate(ring)]
            logs.append(snapshot(32801, ring, events=rows, otherEventCount=other))
        result = summarize(logs)["runs"][0]
        self.assertEqual(result["max_visible_tx_polls_immediately_before_board_write"], 23)
        self.assertEqual(result["last_overwritten"], 32777)
        self.assertEqual(result["repeated_poll_evidence"], [])
        self.assertEqual(result["advancing_signature_counts"], {"other": 1})

    def test_impossible_short_ring_after_overwrite_is_rejected(self):
        small = [[i, *TX_POLL] for i in range(8)]
        log = snapshot(100, (TX_POLL,), events=small, bufferedCount=8, overwritten=92)
        self.assertEqual(summarize([log])["malformed_snapshots"], 1)

    def test_invalid_ring_is_not_counted(self):
        result = summarize([snapshot(10, (TX_POLL,), overwritten=99),
                            "I/C3EmuBus: capture=spi-mmio {truncated",
                            snapshot(10, (TX_POLL,))])
        self.assertEqual(result["malformed_snapshots"], 2)
        self.assertEqual(result["runs"][0]["snapshots"], 1)

    def test_cli_reads_powershell_utf16_capture(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "capture.txt"
            path.write_text(snapshot(8, (TX_POLL,)), encoding="utf-16")
            script = Path(__file__).resolve().parent.parent / "summarize_rm614_spi_trace.py"
            result = json.loads(subprocess.check_output([sys.executable, str(script), str(path)]))
            self.assertEqual(result["runs"][0]["snapshots"], 1)

    def test_device_response_breaks_signature(self):
        different = ("R2", "088D0008", "00000001", "8072BB4A")
        result = summarize([snapshot(8, (RX_DATA, LEGACY_RX_STATUS)),
                            snapshot(20, (different, LEGACY_RX_STATUS), 15),
                            snapshot(32, (RX_DATA, LEGACY_RX_STATUS), 27)])
        self.assertEqual(result["runs"][0]["repeated_poll_evidence"], [])


if __name__ == "__main__":
    unittest.main()
