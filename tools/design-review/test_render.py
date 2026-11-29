"""Run the public renderer twice on six graphics."""

import os
from pathlib import Path
import re
import struct
import subprocess
import tempfile
import unittest


HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
SLUGS = ("explainer-title", "code-diff", "line-chart", "native-title", "lower-third", "caption-behind-subject")
PHASES = ("entrance", "hold", "exit", "end")


def png_dimensions(path):
    with path.open("rb") as file:
        header = file.read(24)
    if not header.startswith(b"\x89PNG\r\n\x1a\n"):
        raise AssertionError(f"{path} is not a PNG.")
    return struct.unpack(">II", header[16:24])


def bright_pixels(path, crop):
    pixels = subprocess.check_output([
        "ffmpeg", "-nostdin", "-v", "error", "-threads", "1", "-i", path,
        "-vf", f"crop={crop}", "-frames:v", "1", "-threads", "1", "-pix_fmt", "rgb24", "-f", "rawvideo", "-",
    ])
    return sum(r > 182 for r in pixels[::3])


class RenderTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        scratch = ROOT / ".local"
        scratch.mkdir(exist_ok=True)
        tmp = tempfile.TemporaryDirectory(prefix="design-review-test-", dir=scratch)
        cls.addClassCleanup(tmp.cleanup)
        cls.outputs = [Path(tmp.name).resolve() / run for run in ("first", "second")]
        for out in cls.outputs:
            command = [HERE / "render-graphics.sh", out,
                       *(arg for slug in SLUGS for arg in ("--only", slug))]
            run = subprocess.run(command, cwd=ROOT, env=os.environ, text=True, capture_output=True, timeout=1200)
            if run.returncode:
                raise AssertionError(f"{command} failed:\n{run.stdout}{run.stderr}")

    def test_file_set_dimensions_and_index(self):
        expected_pngs = set()
        for aspect, size in (("16x9", (1920, 1080)), ("9x16", (1080, 1920))):
            for slug in SLUGS:
                folder = Path(aspect) / slug
                expected_pngs.add(folder / "contact.png")
                sheet_dims = (1940, 552) if aspect == "16x9" else (1748, 1548)
                self.assertEqual(png_dimensions(self.outputs[0] / folder / "contact.png"), sheet_dims)
                if slug in ("explainer-title", "code-diff", "line-chart"):
                    expected_pngs.add(folder / "entrance-contact.png")
                    self.assertEqual(png_dimensions(self.outputs[0] / folder / "entrance-contact.png"), sheet_dims)
                if slug == "line-chart":
                    expected_pngs.add(folder / "hold-grayscale.png")
                    self.assertEqual(png_dimensions(self.outputs[0] / folder / "hold-grayscale.png"), size)
                    if aspect == "9x16":
                        expected_pngs.add(folder / "hold-grayscale-phone.png")
                        self.assertEqual(png_dimensions(self.outputs[0] / folder / "hold-grayscale-phone.png"), (390, 693))
                phases = ("entrance", "hold", "late", "end") if slug.startswith("caption-") else PHASES
                if slug == "code-diff":
                    phases += ("before-edit", "after-edit")
                for phase in phases:
                    expected_pngs.add(folder / f"{phase}.png")
                    self.assertEqual(png_dimensions(self.outputs[0] / folder / f"{phase}.png"), size)
                    if aspect == "9x16":
                        expected_pngs.add(folder / f"{phase}-phone.png")
                        self.assertEqual(png_dimensions(self.outputs[0] / folder / f"{phase}-phone.png"), (390, 693))
        out = self.outputs[0]
        actual = {path.relative_to(out) for path in out.rglob("*") if path.is_file()}
        self.assertEqual(actual, expected_pngs | {Path("index.md")})
        index = (out / "index.md").read_text()
        links = re.findall(r"\]\(([^)]+\.png)\)", index)
        self.assertCountEqual(links, [path.as_posix() for path in expected_pngs])
        self.assertIn("The Last Train · 9:16", index)
        self.assertIn("Batch station lookups · 16:9", index)
        self.assertIn("`explainer-title-v2`", index)
        self.assertIn("`code-diff-v2`", index)
        self.assertIn("0.000, 0.067, 0.133, 0.300, 1.633, 1.933, 2.867, 2.967", index)
        # The title enters, holds, then leaves before the final frame.
        title = out / "16x9/explainer-title"
        self.assertNotEqual((title / "entrance.png").read_bytes(), (title / "hold.png").read_bytes())
        self.assertNotEqual((title / "hold.png").read_bytes(), (title / "end.png").read_bytes())

    def test_v2_native_layers_keep_readable_text_over_the_scrim_and_cutout(self):
        for aspect in ("16x9", "9x16"):
            out = self.outputs[0] / aspect
            for frame in ("hold", "late"):
                caption = out / "caption-behind-subject" / f"{frame}.png"
                self.assertEqual(bright_pixels(caption, "iw:floor(ih*0.68):0:0"), 0, "the decorative word must stay quieter than the speech")
                self.assertGreater(bright_pixels(caption, "iw:floor(ih*0.32):0:floor(ih*0.68)"), 800)
            native = out / "native-title/hold.png"
            # The title and deck start separately. Both must draw above the
            # scrim, including the title that shares the scrim's start time.
            self.assertGreater(bright_pixels(native, "iw:floor(ih*0.07):0:floor(ih*0.185)"), 1000)
            lower = out / "lower-third/hold.png"
            lower_crop = "iw:floor(ih*0.17):0:floor(ih*0.48)" if aspect == "9x16" else "iw:floor(ih*0.15):0:floor(ih*0.85)"
            self.assertGreater(bright_pixels(lower, lower_crop), 1600)

    def test_repeat_run_is_byte_identical(self):
        first, second = self.outputs
        all_files = lambda folder: {path.relative_to(folder) for path in folder.rglob("*") if path.is_file()}
        paths = all_files(first)
        self.assertEqual(all_files(second), paths)
        for path in sorted(paths):
            with self.subTest(path=path):
                self.assertEqual((first / path).read_bytes(), (second / path).read_bytes())


if __name__ == "__main__":
    unittest.main()
