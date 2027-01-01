from pathlib import Path
import sys
import tempfile
import unittest
import json

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from inspect_rm614_gpds_route import aggregate, inspect, is_same_device


def log(mid, body="", *, src="00", dst="00", hook="ISI", length=None):
    size = 4+len(body.split()) if length is None else length
    return (f"prefix: {hook} res=0x31 id=0x{mid:02x} {src}:ab -> {dst}:cd "
            f"tr=ef len={size} [{body}] tail")


class GpdsRouteTests(unittest.TestCase):
    def test_init_not_activation(self):
        d=aggregate([log(0x12,"01"),log(0x07,"fe 01")])
        s=d["stage_observations"]
        self.assertEqual((s["configure_ok"],s["context_configure_ok"]),(1,1))
        self.assertEqual(s["attach_requests"],0)
        self.assertEqual(s["context_activate_indications"],0)
        self.assertEqual(d["interpretation"]["packet_data_verification"],"not_performed")

    def test_same_route_and_object_multiplexing(self):
        self.assertTrue(is_same_device(0x00,0x03))
        self.assertFalse(is_same_device(0x00,0x04))
        d=aggregate([log(0x12,"01",src="01"),log(0x12,"02",dst="04")])
        self.assertEqual({r["route"] for r in d["rows"]},{"same_encoded_device","different_encoded_device"})
        self.assertEqual({r["documented_status"] for r in d["rows"]},{"ok","fail"})

    def test_activate_status_requires_layout_and_length(self):
        d=aggregate([log(0x08,"00"),log(0x09,"00 01"),log(0x09,"00 01 00 00 00 00"),
                     log(0x0a,"00"),log(0x1f,"00")])
        self.assertEqual(d["stage_observations"]["context_activate_ok_responses"],1)
        self.assertEqual(d["stage_observations"]["context_activate_indications"],1)
        self.assertEqual(d["stage_observations"]["context_activate_fail_indications"],1)
        self.assertIn("insufficient_status_bytes",{r["documented_status"] for r in d["rows"]})
        self.assertEqual(d["interpretation"]["packet_data_verification"],"not_performed")

    def test_capture_counts_send_and_receive_not_dedup(self):
        d=aggregate([log(0x14,"01 00"),log(0x14,"01 00",hook="RECV")])
        self.assertEqual(d["stage_observations"]["attach_ok_responses"],2)
        self.assertEqual({r["hook"] for r in d["rows"]},{"send_hook","receive_hook"})
        self.assertTrue(d["interpretation"]["counts_not_unique_messages"])

    def test_attach_status_byte_alone_does_not_pass_layout_guard(self):
        d=aggregate([log(0x14,"01"),log(0x17,"01")])
        self.assertEqual(d["stage_observations"]["attach_ok_responses"],0)
        self.assertTrue(all(r["documented_status"]=="insufficient_status_bytes" for r in d["rows"]))

    def test_payload_and_endpoint_identifiers_not_emitted(self):
        secret="de ad be ef 01 02 03"
        d=aggregate([log(0x33,secret,src="1b",dst="08")])
        s=json.dumps(d)
        self.assertNotIn(secret,s);self.assertNotIn("1b:ab",s)
        self.assertNotIn("08:cd",s)
        self.assertNotIn("tr=ef",s)
        self.assertIn("CONTEXT_AUTH_REQ",s)

    def test_bad_length_and_non_hex_fail_closed(self):
        d=aggregate([log(0x12,"01",length=3),log(0x12,"01 02",length=5),
                     log(0x12,"zz",length=5),log(0x12,"",length=5)])
        self.assertEqual(d["malformed_rows"],3)
        self.assertEqual(d["truncated_rows"],1)
        self.assertEqual(d["stage_observations"]["configure_ok"],0)

    def test_intentional_payload_cap_is_reported(self):
        d=aggregate([log(0x33," ".join(["de"]*62),length=100)])
        self.assertEqual(d["payload_prefix_only_rows"],1)
        self.assertEqual(d["truncated_rows"],0)
        self.assertNotIn("de de",json.dumps(d))

    def test_unknown_and_ambiguous_message_never_claim_data(self):
        d=aggregate([log(0xE2),log(0x0D,"00 00 80",length=12)])
        self.assertEqual({r["message"] for r in d["rows"]},
                         {"UNKNOWN_E2","CONTEXT_DEACTIVATE_IND_OR_PRIVATE_NTF"})
        self.assertTrue(all(r["documented_status"]=="unclassified" for r in d["rows"]))
        self.assertEqual(d["interpretation"]["packet_data_verification"],"not_performed")

    def test_ignores_foreign_resource_and_utf16_powershell(self):
        with tempfile.TemporaryDirectory() as t:
            p=Path(t)/"trace.txt"
            p.write_text(log(0x12,"01").replace("res=0x31","res=0x09")+"\n"
                         +log(0x12,"01"),encoding="utf-16")
            d=inspect(p)
            self.assertEqual(d["gpds_hook_observations"],1)


if __name__=="__main__": unittest.main()
