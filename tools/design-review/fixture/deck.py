"""Editorial content and frame samples for the graphics review fixture."""

from dataclasses import dataclass, field
from pathlib import Path
import json
import re


FPS = 30
FIXTURE = Path(__file__).resolve().parent
ROOT = FIXTURE.parents[2]
MOTION = ROOT / "tools/code-render/motion"
WHO = ROOT / "skills/plastic/techniques/examples/who-does-the-work.tsx"


@dataclass(frozen=True)
class Graphic:
    id: str
    name: str
    source: str
    duration: int
    # Eight offsets in frames. Keyframes are the second, fifth and eighth.
    frames: tuple[int, ...]
    kind: str
    data: dict = field(default_factory=dict)
    note: str = ""

    @property
    def entrance(self):
        if self.kind == "caption":
            return (0, 2, 3, 5, 8, 12, 16, 20) if self.data["preset"] in {"Cascade", "rapid-reveal", "pulse-cut", "stacked-emphasis"} else ()
        if self.kind in {"template", "chart", "example"}:
            return (0, 3, 6, 10, 15, 21, 26, 30)
        return ()

    @property
    def samples(self):
        return tuple(dict.fromkeys((*self.frames, *self.entrance)))


def template(id, name, frames, params, note=""):
    return Graphic(id, name, id + "-v2", 0, frames, "template", params, note)


TEMPLATES = (
    template("code-walkthrough", "Cache a station lookup", (0, 20, 38, 53, 77, 135, 176, 179), {
        "title": "Cache a station lookup",
        "language": "ts",
        "code": "async function departures(stop: string) {\n"
                "  const hit = cache.get(stop);\n"
                "  if (hit) return hit;\n"
                "  const rows = await fetchBoard(stop);\n"
                "  cache.set(stop, rows);\n"
                "  return rows;\n}",
        "steps": [
            {"lines": [2, 3], "caption": "Return the saved board when it exists."},
            {"lines": [4], "caption": "Fetch departures on a cache miss."},
            {"lines": [5, 6], "caption": "Save the board for the next request."},
        ],
    }, "The active excerpt wraps without shrinking. Step labels and the focus band advance together."),
    template("code-diff", "Batch station lookups", (0, 57, 71, 89, 94, 102, 114, 119), {
        "title": "Batch station lookups",
        "language": "ts",
        "before": "const boards = [];\nfor (const stop of stops) {\n  boards.push(await departures(stop));\n}\nreturn boards;",
        "after": "const boards = await Promise.all(\n  stops.map(stop => departures(stop))\n);\nreturn boards;",
    }, "At 1.900 and 2.367 s, compare the changed rows and the pinned return statement."),
    template("function-plot", "Evening departure cycle", (0, 24, 48, 78, 138, 143, 147, 149), {
        "expression": "3 + 2 * sin(x)",
        "domain": [0, 6.28],
        "range": [0, 6],
        "xLabel": "Hours after 16:00",
        "yLabel": "Departures / min",
        "tangentPoint": 2.4,
    }, "The tangent follows the curve reveal. Axis titles use their own lanes."),
    template("bar-race", "Ridership by route", (0, 40, 57, 59, 70, 131, 176, 179), {
        "title": "Ridership by route",
        "snapshots": ["16:00", "18:00", "20:00"],
        "unit": "boardings per hour",
        "series": [
            {"label": "Harbor", "values": [420, 520, 610]},
            {"label": "Crosstown", "values": [365, 565, 640]},
            {"label": "Airport", "values": [310, 330, 490]},
            {"label": "Hill Loop", "values": [245, 275, 295]},
        ],
        "emphasis": "Crosstown",
    }, "Rank, values and the time label change on one frame. Direction badges last 450 ms."),
    template("equation-derivation", "Calculate the departure rate", (0, 14, 29, 61, 101, 125, 176, 179), {
        "title": "Calculate the departure rate",
        "steps": [
            {"latex": r"{{r}} = \frac{\text{departures}}{\text{minutes}}", "caption": "Divide the departures by the observation time."},
            {"latex": r"{{r}} = \frac{24}{6}", "caption": "Count 24 trains over six minutes."},
            {"latex": r"{{r}} = 4\;\mathrm{min}^{-1}", "caption": "The terminal dispatches four trains per minute."},
        ],
    }, "At 4.167 s, only the last equation occupies the formula lane."),
    template("explainer-title", "The Last Train", (0, 2, 4, 9, 49, 58, 86, 89), {
        "title": "The Last Train",
        "subtitle": "Why the evening timetable changed",
    }, "The subtitle follows the title by 90 ms. The last tile samples the exit."),
    # Kinetic templates, with their default parameters.
    template("bounce-ball", "Bouncing ball", (0, 11, 21, 32, 42, 53, 63, 74), {}, "The ball squashes on contact and fills the frame."),
    template("type-slam", "Type slam", (0, 11, 21, 32, 42, 53, 63, 74), {}, "Words push each other, then the full stop fills the frame."),
    template("shape-morph", "Shape morph", (0, 13, 25, 38, 51, 64, 76, 89), {}, "One shape becomes the next with its offset shadows."),
    template("split-cube", "Split cube", (0, 13, 25, 38, 51, 64, 76, 89), {}, "The cube twists, then bursts at the camera."),
    template("halftone-pulse", "Halftone pulse", (0, 13, 25, 38, 51, 64, 76, 89), {}, "Dot size follows a lit ring."),
    template("ribbons", "Ribbons", (0, 13, 25, 38, 51, 64, 76, 89), {}, "Striped ribbons weave over and under each other."),
    template("toggle-dashboard", "Toggle to dashboard", (0, 13, 25, 38, 51, 64, 76, 89), {}, "The switch grows into the dashboard."),
    template("rhythm-shapes", "Rhythm shapes", (0, 8, 17, 25, 34, 42, 51, 59), {}, "One centered disc through a new picture on each beat."),
    template("title-lockup", "Title lockup", (0, 13, 25, 38, 51, 64, 76, 89), {}, "The disc lands as the final period."),
)


CHARTS = (
    ("axes", "Axes · departures per hour", "Axes"),
    ("line-chart", "Line chart · evening boardings", "LineChart"),
    ("bar-chart", "Bars · passengers by platform", "Scene.editorial.barRows"),
    ("area-chart", "Area chart · evening load", "AreaChart"),
    ("counter", "Counter · journeys this week", "Scene.editorial.text"),
    ("plot-annotations", "Plot · rate of change", "Plot / Scene.editorial.plotAnnotations"),
)


def graphics(only=()):
    catalog = json.loads((MOTION / "templates/catalog-v2.json").read_text())
    if {row["id"] for row in catalog} != {row.source for row in TEMPLATES}:
        raise ValueError("Update the fixture to cover the current motion template catalog.")
    by_id = {row.source: row for row in TEMPLATES}
    rows = []
    for entry in catalog:
        row = by_id[entry["id"]]
        rows.append(Graphic(row.id, row.name, row.source, entry["defaultDuration"],
                            row.frames, row.kind, row.data, row.note))
    rows.extend(Graphic(id, name, source, 4, (0, 8, 16, 32, 66, 94, 116, 119), "chart")
                for id, name, source in CHARTS)
    rows.extend((
        Graphic("who-does-the-work", "Who does the work", "skills/plastic/techniques/examples/who-does-the-work.tsx",
                24, (0, 6, 48, 120, 252, 451, 716, 719), "example",
                note="Portrait reserves a separate camera slot below the takeaway. The landscape camera stays in its own column."),
        Graphic("native-title", "Platform Changes", "Native text · rise / fade", 4,
                (0, 8, 16, 33, 62, 88, 116, 119), "title"),
        Graphic("lower-third", "Maya Chen · Night service planner", "Native text · camera inset", 4,
                (0, 8, 16, 33, 62, 88, 116, 119), "lower-third",
                note="Landscape uses a layout slot. Portrait uses the clear upper-left lane below the phone UI."),
    ))
    caption_code = (ROOT / "crates/plastic-render/src/caption_editorial.rs").read_text()
    table = caption_code.split("const IDS: &[&str] = &[", 1)[1].split("\n];", 1)[0]
    presets = re.findall(r'"([^"]+)-v2"', table)
    if not presets or len(set(presets)) != len(presets):
        raise ValueError("Could not read the caption preset catalog.")
    for preset in ("butter-serif", *(p for p in presets if p != "butter-serif")):
        slug = "default" if preset == "butter-serif" else preset.lower()
        rows.append(Graphic(f"caption-{slug}", f"Caption · {preset}-v2",
                            preset + "-v2", 4,
                            (0, 5, 19, 32, 62, 94, 105, 119), "caption", {"preset": preset},
                            "The 2.067 s and 3.133 s tiles show the full foreground phrase. The final frame is after it ends."))
    if only:
        by_id = {row.id: row for row in rows}
        if missing := set(only) - by_id.keys():
            raise ValueError(f"Unknown fixture graphic: {', '.join(sorted(missing))}")
        rows = [by_id[id] for id in only]
    for row in rows:
        if tuple(sorted(set(row.frames))) != row.frames or len(row.frames) != 8 or row.frames[-1] != row.duration * FPS - 1:
            raise ValueError(f"{row.id}: update its eight samples for a {row.duration}s clip.")
    return rows
