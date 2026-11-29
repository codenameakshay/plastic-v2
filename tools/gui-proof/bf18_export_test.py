import unittest
from pathlib import Path
from unittest.mock import patch

import bf18_export_steps


class BF18ExportMeasurementTests(unittest.TestCase):
    def test_registered_proofs_match_the_shared_case_manifest(self):
        self.assertEqual(set(bf18_export_steps.CASES), bf18_export_steps.NAMES)
        self.assertTrue({
            "bf18-preset-roundtrip", "bf18-timeline-finalcut", "bf18-timeline-premiere",
            "export-replace-needs-confirm", "export-replace-dismisses-without-write",
            "export-cancel-keeps-earlier-file",
        } <= set(bf18_export_steps.CASES))

    def test_ebur128_uses_only_the_final_summary_values(self):
        log = """[Parsed_ebur128_0] t: 0.9 TPK: -0.5 dBFS

Summary:

  Integrated loudness:
    I:         -14.2 LUFS
    Threshold: -24.2 LUFS

  True peak:
    Peak:       -1.1 dBFS
"""
        completed = type("Completed", (), {"stderr": log})()
        with patch.object(bf18_export_steps.subprocess, "run", return_value=completed) as run:
            result = bf18_export_steps.ebur128(Path("output.mp4"))
        self.assertEqual(result, {"integrated_lufs": -14.2, "true_peak_dbfs": -1.1})
        run.assert_called_once()
        self.assertEqual(run.call_args.args[0][0:2], ["ffmpeg", "-nostdin"])
        self.assertIn("ebur128=peak=true", run.call_args.args[0])

    def test_loudness_gate_rejects_peak_over_ceiling(self):
        with patch.object(bf18_export_steps, "ebur128", return_value={
            "integrated_lufs": -14.0, "true_peak_dbfs": -0.7,
        }):
            with self.assertRaisesRegex(AssertionError, "ceiling_dbfs"):
                bf18_export_steps.check_export_loudness("output.mp4")

    def test_srt_timestamp_round_trips_exact_milliseconds(self):
        self.assertEqual(bf18_export_steps.srt_time("01:02:03,045"), 3_723_045)
        for invalid in ("1:02:03,045", "00:60:00,000", "00:00:00.000"):
            with self.subTest(invalid=invalid), self.assertRaises(AssertionError):
                bf18_export_steps.srt_time(invalid)


if __name__ == "__main__":
    unittest.main()
