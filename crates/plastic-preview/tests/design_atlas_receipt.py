"""Check two regression states in a completed invisible design atlas.

Run after tools/gui-proof/design_capture.py with the atlas directory as the argument.
"""

import json
from pathlib import Path
import sys
import unittest


class DesignAtlasReceipt(unittest.TestCase):
    def assert_pair(self, surface, state):
        self.assertTrue(self.receipt["complete"], "the invisible proof did not finish")
        skips = [skip["reason"] for skip in self.receipt["not_captured"]
                 if (skip["surface"], skip["state"]) == (surface, state)]
        self.assertEqual(skips, [], f"{surface} / {state}")
        pair = [capture for capture in self.receipt["captures"]
                if (capture["surface"], capture["state"]) == (surface, state)]
        self.assertEqual(sorted(capture["scale"] for capture in pair), [1, 2])
        for capture in pair:
            self.assertTrue((self.directory / capture["file"]).is_file(), capture["file"])

    def test_text_inspector_shows_font_without_scrolling(self):
        self.assert_pair("Inspector", "Text")

    def test_paused_recipe_preview_becomes_ready_without_input(self):
        self.assert_pair("Recipes", "Detail with preview")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(f"Usage: {sys.argv[0]} ATLAS_DIRECTORY")
    DesignAtlasReceipt.directory = Path(sys.argv.pop())
    DesignAtlasReceipt.receipt = json.loads((DesignAtlasReceipt.directory / "capture.json").read_text())
    unittest.main()
