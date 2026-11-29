import json
import os
from pathlib import Path
import random
import struct
import subprocess
import sys
import tempfile
import unittest
import wave

import a3_sync


HERE = Path(__file__).resolve().parent
RATE = 48_000
FLICK = 14_700


def write_voice(path, samples):
    with wave.open(str(path), "wb") as wav:
        wav.setparams((1, 2, RATE, 0, "NONE", "not compressed"))
        wav.writeframes(struct.pack(f"<{len(samples)}h", *samples))


class A3SyncTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.voice = self.root / "voice.wav"
        rng = random.Random(7)
        write_voice(self.voice, [rng.randrange(-12000, 12000) for _ in range(8 * RATE)])

    def project(self, item):
        (self.root / "project.json").write_text(json.dumps({"project": {
            "canvas": {"sample_rate": RATE},
            "tracks": [{"name": "Voice", "items": [item]}],
            "media": {"picture": {"path": "not-the-voice.mp4"}, "voice": {"path": "voice.wav"}},
        }}))

    def encode(self, filters, seconds, source=None):
        out = self.root / "export.mp4"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-y",
            "-f", "lavfi", "-i", "color=s=32x32:r=30",
            "-i", source or self.voice, "-af", filters + ",apad", "-c:v", "libx264", "-c:a", "aac",
            "-b:a", "192k", "-t", str(seconds), out,
        ], check=True)
        return out

    def verify(self, out, at, *, range_export, lag, sample):
        args = ["--range"] if range_export else []
        result = subprocess.run([
            sys.executable, "-I", HERE / "a3_sync.py", self.root, self.voice, out,
            "--at", str(at), "--max-lag", "0", *args,
        ], capture_output=True, text=True)
        self.assertEqual(result.returncode, int(lag != 0), result.stderr or result.stdout)
        region, = json.loads(result.stdout)[0]["regions"]
        self.assertEqual(region["lag_samples"], lag)
        self.assertEqual(region["source_sample"], sample)

    def test_video_override_and_fractional_in_point(self):
        self.project({
            "id": "linked", "type": "video", "media": "picture", "audio_source": "voice",
            "audio": {"volume": 100}, "start": RATE * FLICK - FLICK // 2,
            "end": 6 * RATE * FLICK, "src_in": 3000 * FLICK + FLICK // 2,
        })
        for lag in (0, 1):
            with self.subTest(lag=lag):
                out = self.encode(f"atrim=start_sample=51001,asetpts=PTS-STARTPTS,adelay={lag}S", 4)
                self.verify(out, 2, range_export=True, lag=lag, sample=53401)

    def test_pitch_preserving_speed_uses_full_or_range_origin(self):
        self.project({
            "id": "fast", "type": "audio", "media": "voice", "gain": {"volume": 100},
            "start": RATE * FLICK - 3 * FLICK // 4, "end": 6 * RATE * FLICK,
            "src_in": 24000 * FLICK + FLICK // 4, "speed": {"rate": 1.25},
        })
        def retimed(start_sample):
            stretched = self.root / "stretched.wav"
            subprocess.run([
                "ffmpeg", "-nostdin", "-v", "error", "-y", "-i", self.voice,
                "-af", f"atrim=start_sample={start_sample},asetpts=PTS-STARTPTS,atempo=1.25",
                "-c:a", "pcm_f32le", stretched,
            ], check=True)
            return stretched

        full = self.encode("adelay=48000S", 7, retimed(24001))
        self.verify(full, 2, range_export=False, lag=0, sample=87001)
        ranged = self.encode("anull", 5, retimed(84001))
        self.verify(ranged, 2, range_export=True, lag=0, sample=87001)

    def test_clock_correction_interpolates_original_samples(self):
        write_voice(self.voice, [0, 1000, 2000, 3000, 4000, 5000])
        with wave.open(str(self.voice), "rb") as wav:
            sample, values = a3_sync.source_reference(wav, self.voice, 1, 1, 2, 1.004)
        self.assertEqual(sample, 2)
        self.assertEqual(values, [2004, 3008])


class A3JobTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.repo = self.root / "repo"
        self.repo.mkdir()
        subprocess.run(["git", "init", "-q", self.repo], check=True)
        subprocess.run([
            "git", "-C", self.repo, "-c", "user.name=Test", "-c", "user.email=test@example.invalid",
            "commit", "--allow-empty", "-qm", "fixture",
        ], check=True)
        original = self.repo / ".local/work/mah4.plastic"
        original.mkdir(parents=True)
        (original / "project.json").write_text('{"fixture": true}')
        self.user_dir = self.root / "user"
        self.user_dir.mkdir()
        self.stub = self.root / "plastic"
        self.stub.write_text(f"""#!{sys.executable}
import json, os, sys
from pathlib import Path
home = Path(os.environ["HOME"])
if sys.argv[1] == "export":
    if os.environ.get("A3_TEST_EXPORT_ERROR"):
        print(json.dumps({{"jobId": "not-a-success"}}))
        sys.exit(12)
    Path(sys.argv[3]).write_bytes(b"export")
    (home / "job-id").write_text("private-job")
    print(json.dumps({{"jobId": "private-job"}}))
elif sys.argv[1] == "jobs":
    assert (home / "job-id").read_text() == sys.argv[3]
    print(json.dumps({{"state": "done", "finishedAt": 2000, "startedAt": 1000}}))
elif sys.argv[1] == "show":
    print(json.dumps({{"duration": 4, "frames": 120, "canvas": {{"fps": 30}}}}))
else:
    sys.exit(2)
""")
        self.stub.chmod(0o700)
        self.env = {
            **os.environ, "HOME": str(self.user_dir), "PLASTIC_BIN": str(self.stub),
            "PLASTIC_A3_CHECKOUT": str(self.repo),
        }

    def job(self, mode, *args, **overrides):
        return subprocess.run(
            [HERE / "a3-job.sh", mode, *args], env={**self.env, **overrides},
            capture_output=True, text=True,
        )

    def test_start_and_watch_use_isolated_job_home_and_reject_short_video(self):
        start = self.job("start")
        self.assertEqual(start.returncode, 0, start.stderr)
        work = Path(json.loads(start.stdout)["work"])
        self.assertEqual(list(self.user_dir.iterdir()), [])
        self.assertEqual((work / "home/job-id").read_text(), "private-job")
        self.assertEqual((work / "p.plastic/project.json").read_text(), '{"fixture": true}')
        for video_filter, audio_seconds, error in [
            (r"select=not(mod(n\,2))", 4, "decoded 60 frames, expected 120"),
            ("null", 3, "invalid durations"),
        ]:
            with self.subTest(error=error):
                subprocess.run([
                    "ffmpeg", "-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i",
                    "color=s=32x32:r=30:d=4", "-f", "lavfi", "-i", f"anullsrc=r=48000:d={audio_seconds}",
                    "-vf", video_filter, "-fps_mode", "vfr", "-c:v", "libx264", "-c:a", "aac",
                    work / "full.mp4",
                ], check=True)
                watch = self.job("watch")
                self.assertNotEqual(watch.returncode, 0, watch.stdout)
                self.assertIn(error, watch.stderr)
                self.assertTrue((work / "full.mp4").is_file())
                self.assertFalse((self.repo / ".local/proofs/a3/report.json").exists())
                self.assertEqual(list(self.user_dir.iterdir()), [])

    def test_rejects_external_and_symlink_destinations(self):
        sentinel = self.user_dir / "job.json"
        sentinel.write_text("keep")
        proof = self.repo / ".local/proofs/a3"
        proof.mkdir(parents=True)
        (proof / "job.json").symlink_to(sentinel)
        for overrides in ({}, {"PLASTIC_A3_PROOF": str(self.user_dir)},
                          {"PLASTIC_A3_SCRATCH": str(self.user_dir)}):
            result = self.job("start", **overrides)
            self.assertNotEqual(result.returncode, 0, result.stdout)
            self.assertIn("A3 FAILED:", result.stderr)
            self.assertEqual(sentinel.read_text(), "keep")
            self.assertEqual(list(self.user_dir.iterdir()), [sentinel])

    def test_failed_export_pipeline_reports_line_and_writes_no_receipt(self):
        result = self.job("start", A3_TEST_EXPORT_ERROR="1")
        self.assertEqual(result.returncode, 12, result.stdout + result.stderr)
        self.assertRegex(result.stderr, r"A3 FAILED: line [0-9]+, exit 12")
        self.assertFalse((self.repo / ".local/proofs/a3/job.json").exists())

    def test_sync_selects_only_the_bundle_format_fixture(self):
        bundle_ext = subprocess.run([
            "node", "--input-type=module", "-e",
            'import { pathToFileURL } from "node:url"; '
            'const { BUNDLE_EXT } = await import(pathToFileURL(process.env.BUNDLE_FORMAT_IDS)); '
            'process.stdout.write(BUNDLE_EXT);',
        ], env={**os.environ, "BUNDLE_FORMAT_IDS": str(HERE.parent / "format-ids.mjs")},
            capture_output=True, text=True, check=True).stdout
        fixtures = self.repo / ".local/fixtures"
        actual = fixtures / f"My Agents Have Agents{bundle_ext}/media/voice.wav"
        unrelated = fixtures / "My Agents Have Agents.plastic/media/voice.wav"
        actual.parent.mkdir(parents=True)
        unrelated.parent.mkdir(parents=True)
        actual.write_bytes(b"actual")
        unrelated.write_bytes(b"unrelated")
        capture = self.root / "selected-source"
        python = self.root / "python3"
        python.write_text(f"""#!{sys.executable}
import os, sys
from pathlib import Path
Path(os.environ["A3_SELECTED_SOURCE"]).write_text(sys.argv[4])
print("[]")
""")
        python.chmod(0o700)
        result = self.job(
            "sync", "project", "export", A3_SELECTED_SOURCE=str(capture),
            PATH=str(self.root) + os.pathsep + self.env["PATH"],
        )
        self.assertEqual(result.returncode, 0, result.stderr or result.stdout)
        self.assertEqual(Path(capture).read_text(), str(actual))


if __name__ == "__main__":
    unittest.main()
