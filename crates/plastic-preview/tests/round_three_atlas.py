"""Run the stock invisible atlas with extra layout and feedback checks."""

import json
import os
from pathlib import Path
import re
import sys
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "tools" / "gui-proof"))
import design_capture as atlas


def main():
    if os.getenv("PLASTIC_GUI_INVISIBLE") != "1":
        sys.exit("Set PLASTIC_GUI_INVISIBLE=1.")
    pair = atlas.Capture.pair
    media = atlas.media
    receipts = []

    def capture(c, surface, state):
        if (surface, state) == ("Chat", "Tool running"):
            s = c.targets("chat_stop", "chat_tool")
            tools = [name for name in s["geometry"]["targets"] if re.fullmatch(r"chat_tool_\d+", name)]
            if len(tools) != 1:
                raise RuntimeError(f"Expected one tool disclosure, got {tools}")
            pair(c, "Chat", "Tool details expanded")
            c.press_control(tools[0])
            c.wait(lambda s: "chat_stop" in s["geometry"]["targets"] and not any(
                name.startswith("chat_command_") for name in s["geometry"]["targets"]),
                "collapsed tool details")
        pair(c, surface, state)
        if (surface, state) == ("Timeline", "Mid-trim"):
            c.design("abort-trim")
            c.design("snap-trim")
            pair(c, "Timeline", "Valid snap")
        elif (surface, state) == ("Timeline", "Split preview hover"):
            c.design("clear-split-hover")
            c.design("split-edge")
            pair(c, "Timeline", "Split near window edge")

    def with_library_return(c):
        media(c)
        c.targets("library_insights_back")
        c.press_control("library_insights_back")
        c.design("library-query")
        s = c.targets("library_search", "library_menu_0")
        if s["browser_selection"] != "shot-a":
            raise RuntimeError("Library fixture selection was not painted.")
        c.pair("Media", "Query before Insights")
        c.design("insights-results")
        c.targets("library_insights_back")
        c.press_control("library_insights_back")
        after = c.targets("library_search", "library_menu_0")
        if after["browser_selection"] != s["browser_selection"]:
            raise RuntimeError("Returning from Insights lost the Library selection.")
        c.pair("Media", "Query after Insights")
        c.design("library-clear-query")

    run = atlas.run_atlas

    def run_with_receipt(out, scratch, mini):
        run(out, scratch, mini)
        receipts.append(json.loads((out / "capture.json").read_text()))

    with patch.object(atlas.Capture, "pair", capture), patch.object(atlas, "media", with_library_return), \
            patch.object(atlas, "run_atlas", run_with_receipt):
        atlas.main()
    for receipt in receipts:
        if not receipt["complete"] or receipt["not_captured"]:
            sys.exit(f"Incomplete capture: {receipt['not_captured']}")
        if receipt["mode"] == "full" and len(receipt["captures"]) != 86:
            sys.exit(f"Expected 86 captures, got {len(receipt['captures'])}.")


if __name__ == "__main__":
    main()
