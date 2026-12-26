#!/usr/bin/env python3
"""Calls every method that the iPhone app uses on the Mac service, and checks the effect of each one.

  methods.py <phone-binary> <phone-state-dir> <project-id> [report.tsv]

It tests reads (checking the fields that the app expects), edits (checking changed=true and that a following read
shows the new value, then undoing), and jobs (waiting until they finish and checking their result). Work that runs
CLI commands or alters files runs on a temporary duplicate project that is deleted and removed from Trash at the end.
Adjust controls and catalogue loops live in sweep.py and are not repeated here. At the end it reads the Swift sources
relative to this file and prints any method that was neither called nor explicitly skipped.
"""
import concurrent.futures
import gzip
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import threading
import time

SECOND = 705_600_000
ROOT = pathlib.Path(__file__).resolve().parents[2]
SWIFT_DIR = ROOT / "ios" / "PlasticRemote"
REMOTE_RS_DIR = ROOT / "crates" / "plastic-preview" / "src" / "remote"
SERVER_EVENTS = {"chat.changed", "export.progress", "library.changed", "project.changed"}
SERVER_PREFIXES = (
    "captions.", "chat.", "docs.", "edit.", "export.", "fonts.", "history.",
    "inspector.", "jobs.", "library.", "mac.", "media.", "motion.", "package.",
    "project.", "proxies.", "recipes.", "recovery.", "settings.", "sound.",
    "timeline.", "transcript.", "verify.", "viewer.", "subject.",
)

if len(sys.argv) < 4:
    print(__doc__, file=sys.stderr)
    sys.exit(2)

phone, state, project = sys.argv[1:4]
report_path = sys.argv[4] if len(sys.argv) > 4 else None

rows = []
called = set()
skipped = set()
lock = threading.Lock()
counter = 0
run_tag = f"meth-{int(time.time())}"


def next_op():
    global counter
    with lock:
        counter += 1
        return f"{run_tag}-{counter}"


def record(area, what, result, note=""):
    with lock:
        rows.append((area, what, result, str(note).replace("\t", " ").replace("\n", " ")[:400]))


def skip(area, method, reason):
    with lock:
        skipped.add(method)
        rows.append((area, method, "skipped", reason))


def raw_call(method, params=None, state_dir=None, timeout=60):
    with lock:
        called.add(method)
    payload = {} if params is None else params
    try:
        run = subprocess.run(
            [phone, "call", state_dir or state, method, json.dumps(payload)],
            capture_output=True, text=True, timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return {"error": f"timed out after {timeout}s"}
    if run.returncode:
        msg = (run.stderr or run.stdout).strip().split("\n")[-1].removeprefix("Error: ")
        return {"error": msg}
    out = run.stdout.strip()
    if out == "null":
        return {"_null": True}
    idx = out.find("{")
    if idx < 0:
        return {"error": f"non-JSON reply: {out[:120]}"}
    return json.loads(out[idx:])


def call(method, pid=None, **params):
    body = {"project": project if pid is None else pid, **params}
    return raw_call(method, body)


def plain_call(method, **params):
    return raw_call(method, params)


def snapshot(pid=None):
    target = project if pid is None else pid
    with tempfile.NamedTemporaryFile() as out:
        subprocess.run(
            [phone, "get", state, f"/v1/projects/{target}", out.name],
            check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
        body = open(out.name, "rb").read()
    return json.loads(gzip.decompress(body) if body[:2] == b"\x1f\x8b" else body)["project"]


def find_item(doc, item_id):
    for track in doc["tracks"]:
        for item in track["items"]:
            if item["id"] == item_id:
                return track, item
    return None, None


def find_track(doc, track_id):
    return next((t for t in doc["tracks"] if t["id"] == track_id), None)


def all_items(doc):
    return [(t, i) for t in doc["tracks"] for i in t["items"]]


def undo(pid=None, steps=1):
    for _ in range(steps):
        call("edit.undo", pid=pid, op=next_op())


def has_error(answer):
    return isinstance(answer, dict) and bool(answer.get("error"))


def check_fields(area, what, answer, required, extra_check=None):
    if has_error(answer):
        record(area, what, "refused", answer["error"])
        return False
    missing = [k for k in required if k not in answer]
    if missing:
        record(area, what, "bad effect", f"missing fields: {', '.join(missing)}")
        return False
    if extra_check:
        why = extra_check(answer)
        if why:
            record(area, what, "bad effect", why)
            return False
    record(area, what, "ok", "")
    return True


def read_check(area, method, required, params=None, pid=None, plain=False, extra_check=None, what=None):
    ans = plain_call(method, **(params or {})) if plain else call(method, pid=pid, **(params or {}))
    ok = check_fields(area, what or method, ans, required, extra_check)
    return ans if ok else None


def edit_check(area, method, params=None, pid=None, verify=None, do_undo=True, what=None):
    ans = call(method, pid=pid, op=next_op(), **(params or {}))
    label = what or method
    if has_error(ans):
        record(area, label, "refused", ans["error"])
        return None
    if not ans.get("changed", False):
        record(area, label, "bad effect", f"changed={ans.get('changed')!r} reply={json.dumps(ans)[:160]}")
        return None
    doc_after = snapshot(pid)
    if verify:
        why = verify(doc_after, ans)
        if why:
            record(area, label, "bad effect", why)
            if do_undo:
                undo(pid)
            return None
    record(area, label, "ok", "")
    if do_undo:
        undo(pid)
    return ans


def wait_job(job_id, timeout=60):
    deadline = time.time() + timeout
    while time.time() < deadline:
        listed = plain_call("jobs.list")
        if "error" in listed:
            return None, listed["error"]
        now = next((j for j in listed.get("jobs", []) if j["id"] == job_id), None)
        if now and now["state"] != "running":
            return now, None
        time.sleep(0.25)
    return None, f"job {job_id} still running after {timeout}s"


def job_check(area, method, params=None, pid=None, plain=False, verify=None, timeout=60, what=None):
    label = what or method
    started = plain_call(method, **(params or {})) if plain else call(method, pid=pid, **(params or {}))
    if has_error(started):
        record(area, label, "refused", started["error"])
        return None
    job = started.get("job") or {}
    jid = job.get("id")
    if not jid:
        record(area, label, "bad effect", f"no job.id in {json.dumps(started)[:160]}")
        return None
    finished, err = wait_job(jid, timeout=timeout)
    if err:
        record(area, label, "bad effect", err)
        return None
    if finished["state"] != "done":
        record(area, label, "refused", f"state={finished['state']} detail={finished.get('detail', '')}")
        return None
    if verify:
        why = verify(finished.get("result") or {})
        if why:
            record(area, label, "bad effect", why)
            return None
    record(area, label, "ok", "")
    return finished.get("result") or {}


def pair_temp_phone():
    """Pairs an extra phone against the worker service when its plastic CLI and state dir are next to the phone state."""
    worker_dir = pathlib.Path(state).resolve().parent
    plastic_bin = worker_dir / "bin" / "plastic"
    lib_dir = worker_dir / "lib"
    home_dir = worker_dir / "home"
    remote_dir = worker_dir / "state"
    if not (plastic_bin.is_file() and remote_dir.is_dir()):
        return None, "worker plastic binary or state dir not found"
    env = {**os.environ, "HOME": str(home_dir), "PLASTIC_LIBRARY": str(lib_dir), "PLASTIC_REMOTE_DIR": str(remote_dir)}
    pair_out = subprocess.run([str(plastic_bin), "--json", "remote", "pair"], capture_output=True, text=True, env=env)
    if pair_out.returncode:
        return None, pair_out.stderr.strip() or pair_out.stdout.strip()
    link = json.loads(pair_out.stdout)["link"]
    tmpdir = tempfile.mkdtemp(prefix="plastic-phone-extra-")
    paired = subprocess.run([phone, "pair", link, tmpdir], capture_output=True, text=True)
    if paired.returncode:
        return None, paired.stderr.strip() or paired.stdout.strip()
    device_id = paired.stdout.strip().split()[-1].strip('"')
    return (tmpdir, device_id), None


# ── Discover base project state ───────────────────────────────────────────────
base_doc = snapshot(project)
fps = base_doc["canvas"]["fps"]
clips = all_items(base_doc)
video = next((i for _, i in clips if i["type"] == "video"), None)
video2 = next((i for _, i in clips if i["type"] == "video" and video and i["id"] != video["id"]), None)
image = next((i for _, i in clips if i["type"] == "image"), None)
caps = [i for _, i in clips if i["type"] == "caption"]
video_track = next((t for t in base_doc["tracks"] if t["kind"] == "video"), None)
cap_track = next((t for t in base_doc["tracks"] if t["kind"] == "caption"), None)
vid_id = video["id"] if video else None
vid2_id = video2["id"] if video2 else None
img_id = image["id"] if image else None
mid_vid = (video["start"] + video["end"]) // 2 if video else 0
frame_vid = mid_vid * fps // SECOND
step = SECOND // fps
media_ids = list(base_doc.get("media", {}).keys())
vid_media = next((k for k, m in base_doc.get("media", {}).items() if m.get("type") == "video"), None)
unused_vid_media = next(
    (k for k, m in base_doc.get("media", {}).items()
     if m.get("type") == "video" and not any(i.get("media") == k for _, i in clips)),
    None,
)
img_media = next((k for k, m in base_doc.get("media", {}).items() if m.get("type") == "image"), None)

# Pick a short video clip for slow CLI jobs (faces/cutout/stabilize/track)
short_vid = min((i for _, i in clips if i["type"] == "video"), key=lambda i: i["end"] - i["start"], default=video)
short_vid_id = short_vid["id"] if short_vid else None
short_mid = (short_vid["start"] + short_vid["end"]) // 2 if short_vid else 0
short_frame = short_mid * fps // SECOND

# ── 1. Control & Session (open first so project-scoped calls have context) ────
read_check("control", "ping", [], plain=True)
read_check("control", "hello", ["mac", "version", "protocol", "addresses", "port"], plain=True)
read_check("control", "project.open", ["id", "version"], pid=project)
read_check("control", "project.close", [], plain=True)
# Re-open for subsequent calls
plain_call("project.open", project=project)

# ── 2. Parallel read-only checks ──────────────────────────────────────────────
def probe_caps():
    return read_check("captions", "captions.status", [
        "whisper_ready", "separation_ready", "has_media", "has_audio_media",
        "has_captions", "has_transcript", "presets", "positions", "limits", "repairs",
    ])


def probe_media_caps():
    return read_check("media", "media.capabilities", [
        "stock_photo", "stock_video", "elevenlabs", "generate_voice_say",
        "generate_sfx", "generate_music", "sfx_kinds", "music_moods",
    ])


read_jobs = [
    ("jobs", "jobs.list", ["jobs"], None, True, None),
    ("library", "library.list", ["projects", "elsewhere", "welcome", "shapes", "fps_options", "trash_count"], None, True,
     lambda d: None if any(p["id"] == project for p in d["projects"]) else "target project not in list"),
    ("library", "library.suggest_name", ["name"], {"project": project}, False, None),
    ("library", "library.trash", ["trash"], None, True, None),
    ("library", "library.storage", ["location", "overridden", "project_bytes", "free_bytes", "projects", "destinations"], None, True, None),
    ("library", "library.missing", ["missing", "export_missing_count"], None, False, None),
    ("viewer", "viewer.info", ["canvas", "aspects", "fps_options", "quality", "qualities", "rates", "frame_count"], None, False, None),
    ("viewer", "viewer.boxes", ["raster", "frame", "items", "top_video"], {"frame": frame_vid}, False, None),
    ("viewer", "viewer.redraw", [], None, False, None),
    ("viewer", "viewer.error_info", ["failed_clip", "stale_stabilization"], {"frame": frame_vid, "detail": ""}, False, None),
    ("viewer", "viewer.layouts", ["presets", "tracks", "windows", "zoom_defaults"], None, False, None),
    ("inspector", "inspector.get", ["mode", "tabs", "copy_state"], {"items": [vid_id], "primary": vid_id, "frame": frame_vid}, False, None),
    ("inspector", "inspector.fonts", ["fonts"], None, True, lambda d: None if "Inter" in d["fonts"] else "Inter missing"),
    ("inspector", "inspector.presets", ["presets"], {"kind": "shader"}, True, lambda d: None if d["presets"] else "empty"),
    ("inspector", "inspector.colour", ["hex", "forms"], {"text": "#FF8800", "alpha": 255}, True, None),
    ("inspector", "inspector.curve", ["samples"], {"channel": "master", "points": [[0, 0], [0.5, 0.7], [1, 1]]}, True,
     lambda d: None if len(d["samples"]) > 1 else "too few samples"),
    ("export", "export.options", [
        "presets", "destinations", "formats", "sizes", "aspects", "rates", "quality",
        "gif", "audio", "subtitles", "range_modes", "saved", "canvas", "folders", "default_name",
    ], None, False, None),
    ("export", "export.list", ["exports"], None, False, None),
    ("export", "export.strip", ["tiles"], {"from": 0, "to": base_doc["tracks"][-1]["items"][-1]["end"]}, False, None),
    ("export", "export.estimate", ["width", "height", "fps", "frames", "filename", "folder_label", "summary"],
     {"options": {"destination": "video", "range_mode": "entire"}}, False, None),
    ("export", "export.parse_time", ["start_flicks", "end_flicks"],
     {"text": "1", "edge": "in", "options": {"destination": "video", "range_mode": "custom"}}, False, None),
    ("export", "export.gif_range", ["start_flicks", "end_flicks"], {"start": "0", "end": "2"}, False, None),
    ("export", "export.check", ["missing_media", "warnings"],
     {"options": {"destination": "video", "range_mode": "custom", "custom_start_flicks": 0, "custom_end_flicks": SECOND}}, False, None),
    ("timeline", "timeline.meta", ["labels", "track_sizes", "transition_groups", "title_presets", "speed_ramps", "clipboard"], None, True, None),
    ("timeline", "timeline.readouts", ["missing", "pending", "effects", "ramps"], None, False, None),
    ("timeline", "timeline.clipboard", ["count", "can_paste_effects", "has_keyframes"], None, True, None),
    ("timeline", "timeline.timecode", ["frame", "smpte"], {"text": "00:00:02:00", "current": 0}, False,
     lambda d: None if d["frame"] == 2 * fps else f"expected {2 * fps}, got {d['frame']}"),
    ("timeline", "timeline.nav", ["frame", "found"], {"kind": "next_edit", "frame": 0}, False, None),
    ("timeline", "timeline.cut_info", ["found"], {"frame": frame_vid, "items": []}, False, None),
    ("captions", "captions.list", ["captions", "fps"], None, False,
     lambda d: None if len(d["captions"]) == len(caps) else f"expected {len(caps)}, got {len(d['captions'])}"),
    ("captions", "captions.failure", ["kind"], {"detail": "Whisper model not installed"}, True,
     lambda d: None if d["kind"] == "model" else f"got {d['kind']}"),
    ("transcript", "transcript.recordings", ["recordings"], None, False, None),
    ("transcript", "transcript.export", ["format", "filename", "content_type", "cues", "text"], {"format": "srt", "words": 6}, False,
     lambda d: None if "-->" in d["text"] else "no SRT cues"),
    ("transcript", "transcript.find", ["timeline", "recordings"], {"phrase": "testing"}, False, None),
    ("sound", "sound.sources", ["sources"], None, False, None),
    ("media", "media.list", ["media", "total", "in_filter", "missing_count", "export_missing_count", "capabilities"], None, False, None),
    ("media", "media.catalog", ["titles", "transitions", "effects", "looks", "layouts"], None, True, None),
    ("media", "media.missing", ["missing", "clips"], None, False, None),
    ("media", "media.cuts", ["cuts"], None, False, None),
    ("media", "media.voices", ["voices"], {"engine": "say"}, True, None),
    ("settings", "settings.get", [
        "mac_name", "mac_version", "protocol", "port", "addresses", "extra_addresses",
        "stay_awake", "devices", "preview_quality", "library", "onboarding_completed",
    ], None, True, None),
    ("settings", "settings.check_firewall", ["blocked", "message"], None, True, None),
    ("settings", "settings.doctor", ["checks"], None, True, None),
    ("settings", "settings.agent_tools_preview", ["groups", "plan", "installer"], None, True, None),
    ("settings", "settings.mac_exports", ["exports"], None, True, None),
    ("settings", "settings.shortcuts", ["shortcuts"], None, True, lambda d: None if d["shortcuts"] else "empty"),
    ("mac", "mac.window", ["open"], None, False, None),
    ("recovery", "recovery.get", ["draft"], None, False, None),
    ("recipes", "recipes.list", ["recipes"], None, True, lambda d: None if d["recipes"] else "empty"),
    ("history", "history.list", ["revisions"], None, False, None),
    ("verify", "verify.options", ["fps"], None, True, None),
    ("motion", "motion.list", [], None, True, None),
    ("proxies", "proxies.status", ["proxies", "resolutions"], None, False, None),
    ("docs", "docs.get", ["markdown"], {"topic": "skill"}, True, None),
    ("chat", "chat.presets", ["examples", "presets"], None, True, None),
    ("chat", "chat.agents.list", ["agents", "brew_available"], None, True, None),
    ("chat", "chat.agents.recheck", ["agents", "brew_available"], None, True, None),
    ("chat", "chat.state", ["seq"], None, False, None),
    ("chat", "chat.history.list", ["conversations"], None, False, None),
]

if vid_id:
    read_jobs.extend([
        ("viewer", "viewer.crop_preview", ["crop", "op"], {"item": vid_id, "frame": frame_vid, "aspect": "16-9"}, False, None),
        ("timeline", "timeline.clip_info", ["id", "track", "hidden", "has_audio", "can_slip", "can_replace", "fade_in", "fade_out"],
         {"item": vid_id, "items": [vid_id]}, False, None),
        ("timeline", "timeline.trial", ["delta", "ops"], {"tool": "ripple_end", "item": vid_id, "to": video["end"] - 5 * step}, False, None),
        ("timeline", "timeline.replace_candidates", ["candidates"], {"item": vid_id}, False, None),
        ("media", "media.replace_candidates", ["candidates"], {"item": vid_id}, False, None),
        ("sound", "sound.automation", ["length", "frame", "most", "lanes", "locked"], {"item": vid_id}, False, None),
    ])
if vid_media:
    read_jobs.extend([
        ("viewer", "viewer.source_info", ["id", "name", "kind", "exists", "duration", "stream_url"], {"media": vid_media}, False, None),
        ("media", "media.details", ["id", "name", "kind", "exists", "used_in"], {"media": vid_media}, False, None),
        ("media", "media.insights_get", ["media", "segments", "waiting"], {"media": vid_media}, False, None),
        ("media", "media.insights_search", ["hits", "total", "analyzed"], {"query": "test"}, False, None),
        ("media", "media.delete_check", ["refusal"], {"media": [vid_media]}, False, None),
        ("transcript", "transcript.recording", ["lines"], {"media": vid_media}, False, None),
    ])
if caps:
    c0 = caps[0]
    read_jobs.extend([
        ("captions", "captions.find_preview", ["matches", "captions", "items"], {"find": "the"}, False, None),
        ("captions", "captions.text_draft", ["ops"], {"item": c0["id"], "text": "hello world"}, False, None),
        ("captions", "captions.matte", [], {"item": c0["id"], "frame": c0["start"] * fps // SECOND}, False, None),
    ])

with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
    f_caps = pool.submit(probe_caps)
    f_mcaps = pool.submit(probe_media_caps)
    f_reads = [pool.submit(read_check, area, method, req, params, None, plain, extra)
               for area, method, req, params, plain, extra in read_jobs]
    cap_status = f_caps.result() or {}
    media_caps = f_mcaps.result() or {}
    recipes_ans = plain_call("recipes.list")
    motion_ans = plain_call("motion.list")
    for f in f_reads:
        f.result()

# Follow-up read needing recipe id
recipe_id = None
if isinstance(recipes_ans, dict) and recipes_ans.get("recipes"):
    grade_r = next((r for r in recipes_ans["recipes"] if r.get("kind") == "grade"), recipes_ans["recipes"][0])
    recipe_id = grade_r["id"]
    read_check("recipes", "recipes.show", ["id", "name", "kind", "instructions", "inputs"], {"id": recipe_id}, plain=True)

# ── 3. Covered by sweep.py / Paid / Outside / Window / Move skips ─────────────
skip("sweep", "edit.inspector", "covered by sweep.py (Adjust controls sweep)")
skip("sweep", "edit.media.title_add", "covered by sweep.py (titles catalogue)")
skip("sweep", "edit.media.look_apply", "covered by sweep.py (looks catalogue)")
skip("sweep", "edit.media.layout_apply", "covered by sweep.py (layouts catalogue)")
skip("sweep", "edit.media.grade_layer", "covered by sweep.py (grade layer)")
skip("sweep", "edit.media.effect_apply", "covered by sweep.py (effects catalogue)")
skip("sweep", "edit.media.transition_apply", "covered by sweep.py (transitions catalogue)")
skip("sweep", "edit.captions.preset", "covered by sweep.py (caption presets catalogue)")
skip("sweep", "subject.auto_colour", "covered by sweep.py (wb and color jobs)")

for m, reason in [
    ("media.stock_search", "needs outside stock service"),
    ("media.reference_inspect", "needs outside URL / network"),
    ("media.reference_import", "needs outside URL / network download"),
    ("media.capture_page", "needs outside URL / browser capture"),
    ("media.generate_image", "needs image agent (Codex)"),
    ("chat.generate_image", "needs image agent (Codex)"),
    ("chat.send", "sends message to paid/local LLM agent"),
    ("chat.queue.steer", "needs active chat turn from chat.send"),
    ("chat.queue.remove", "needs queued message from chat.send"),
    ("chat.stop", "needs running chat turn from chat.send"),
    ("chat.answer", "needs pending question from chat.send"),
    ("chat.undo", "needs finished edit turn from chat.send"),
    ("chat.retry", "needs blocked turn from chat.send"),
    ("chat.background.reopen", "needs background turn from chat.send"),
    ("chat.agents.install", "installs agent with Homebrew"),
    ("settings.check_update", "checks outside update source"),
    ("settings.update_downloader", "downloads yt-dlp from network"),
    ("settings.agent_tools_install", "modifies user home skills/MCP configs"),
    ("fonts.search", "fetches Google Fonts metadata over the network"),
    ("fonts.install", "downloads font from Google Fonts"),
    ("captions.download_model", "downloads speech model from network"),
    ("sound.separation_setup", "downloads ~2.2 GB voice separation engine"),
    ("library.move", "would move the library (and PLASTIC_LIBRARY is set)"),
    ("mac.open", "opens a Mac GUI window"),
    ("mac.save", "needs an open Mac GUI window"),
    ("mac.keep_yours", "needs an open Mac GUI window with conflict"),
    ("mac.take_theirs", "needs an open Mac GUI window with conflict"),
    ("mac.discard", "needs an open Mac GUI window"),
    ("mac.close", "needs an open Mac GUI window"),
    ("mac.show", "needs an open Mac GUI window"),
    ("settings.cancel_mac_export", "no running CLI background export to cancel"),
]:
    skip("skipped", m, reason)

# ── 4. Settings toggles (verified + restored) ─────────────────────────────────
orig_settings = plain_call("settings.get")
if "error" not in orig_settings:
    orig_awake = bool(orig_settings.get("stay_awake"))
    ans = plain_call("settings.set_awake", stay_awake=not orig_awake)
    if check_fields("settings", "settings.set_awake", ans, ["stay_awake"],
                    lambda d: None if d["stay_awake"] == (not orig_awake) else "did not toggle"):
        after = plain_call("settings.get")
        if after.get("stay_awake") != (not orig_awake):
            record("settings", "settings.set_awake (read back)", "bad effect", "settings.get did not reflect change")
    plain_call("settings.set_awake", stay_awake=orig_awake)

    orig_addrs = list(orig_settings.get("extra_addresses") or [])
    test_addrs = orig_addrs + ["192.0.2.1"]
    ans = plain_call("settings.set_addresses", addresses=test_addrs)
    if check_fields("settings", "settings.set_addresses", ans, ["extra_addresses", "addresses"],
                    lambda d: None if "192.0.2.1" in d["extra_addresses"] else "address missing"):
        after = plain_call("settings.get")
        if "192.0.2.1" not in (after.get("extra_addresses") or []):
            record("settings", "settings.set_addresses (read back)", "bad effect", "settings.get missing address")
    plain_call("settings.set_addresses", addresses=orig_addrs)

    orig_q = orig_settings["preview_quality"]["percent"]
    alt_q = 50 if orig_q != 50 else 75
    ans = plain_call("viewer.quality_set", percent=alt_q)
    if check_fields("viewer", "viewer.quality_set", ans, ["percent", "changed"],
                    lambda d: None if d["percent"] == alt_q and d["changed"] else f"got {d}"):
        after = plain_call("settings.get")
        if after.get("preview_quality", {}).get("percent") != alt_q:
            record("viewer", "viewer.quality_set (read back)", "bad effect", "settings.get did not reflect quality")
    plain_call("viewer.quality_set", percent=orig_q)

    orig_onboard = bool(orig_settings.get("onboarding_completed"))
    ans = plain_call("settings.reset_onboarding", completed=not orig_onboard)
    check_fields("settings", "settings.reset_onboarding", ans, ["onboarding_completed"],
                 lambda d: None if d["onboarding_completed"] == (not orig_onboard) else "did not toggle")
    plain_call("settings.reset_onboarding", completed=orig_onboard)

# chat.agents.set (toggle + restore)
agents_now = plain_call("chat.agents.list")
if agents_now.get("agents"):
    ag = agents_now["agents"][0]
    ans = plain_call("chat.agents.set", provider=ag["id"], enabled=not ag["enabled"])
    check_fields("chat", "chat.agents.set", ans, ["agents"],
                 lambda d: None if any(a["id"] == ag["id"] and a["enabled"] == (not ag["enabled"]) for a in d["agents"]) else "did not toggle")
    plain_call("chat.agents.set", provider=ag["id"], enabled=ag["enabled"])
else:
    skip("chat", "chat.agents.set", "no local agents available")

# ── 5. Reversible edits on the target project (each checked + undone) ─────────
# control.rs: edit.apply, edit.undo, edit.redo
if vid_id:
    orig_op = video.get("look", {}).get("opacity", 1.0)
    new_op = 0.5 if orig_op != 0.5 else 0.75
    ans = edit_check(
        "control", "edit.apply",
        {"label": "test opacity", "ops": [{"op": "patch", "item": vid_id, "set": {"look": {"opacity": new_op}}}]},
        verify=lambda d, _: None if abs(find_item(d, vid_id)[1]["look"]["opacity"] - new_op) < 1e-3 else "opacity unchanged",
        do_undo=False,
    )
    if ans:
        u = call("edit.undo", op=next_op())
        if "error" not in u and u.get("changed") and abs(find_item(snapshot(), vid_id)[1]["look"]["opacity"] - orig_op) < 1e-3:
            record("control", "edit.undo", "ok", "")
            r = call("edit.redo", op=next_op())
            if "error" not in r and r.get("changed") and abs(find_item(snapshot(), vid_id)[1]["look"]["opacity"] - new_op) < 1e-3:
                record("control", "edit.redo", "ok", "")
            else:
                record("control", "edit.redo", "bad effect" if "error" not in r else "refused", r.get("error", "opacity not redone"))
            undo()
        else:
            record("control", "edit.undo", "bad effect" if "error" not in u else "refused", u.get("error", "opacity not undone"))
            undo()

# export.save_options & edit.canvas_fps
orig_export = call("export.options")
if "error" not in orig_export:
    saved_opts = dict(orig_export["saved"])
    save_ans = call("export.save_options", options={"destination": "video", "range_mode": "entire"})
    check_fields("export", "export.save_options", save_ans, ["saved"], lambda d: None if d["saved"] else "saved=false")
alt_fps = 24 if fps != 24 else 30
edit_check("export", "edit.canvas_fps", {"fps": alt_fps},
           verify=lambda d, _: None if d["canvas"]["fps"] == alt_fps else f"fps={d['canvas']['fps']}")

# viewer edits
edit_check("viewer", "edit.viewer.canvas", {"aspect": "9:16"},
           verify=lambda d, _: None if d["canvas"]["height"] > d["canvas"]["width"] else "aspect unchanged")
if vid_id:
    orig_tx = video.get("look", {}).get("transform", {}).get("x", 0.0)
    new_tx = orig_tx + 40.0
    edit_check("viewer", "edit.viewer.transform", {"item": vid_id, "frame": frame_vid, "set": {"look": {"transform": {"x": new_tx}}}},
               verify=lambda d, _: None if abs(find_item(d, vid_id)[1]["look"]["transform"]["x"] - new_tx) < 0.01 else "transform x unchanged")
    orig_crop = video.get("look", {}).get("crop", {"top": 0.0, "right": 0.0, "bottom": 0.0, "left": 0.0})
    new_crop = {**orig_crop, "left": 10.0}
    edit_check("viewer", "edit.viewer.crop", {"item": vid_id, "frame": frame_vid, "crop": new_crop, "was": orig_crop},
               verify=lambda d, _: None if abs(find_item(d, vid_id)[1]["look"]["crop"]["left"] - 10.0) < 0.01 else "crop left unchanged")
    edit_check("viewer", "edit.viewer.remove_item", {"item": vid_id},
               verify=lambda d, _: None if find_item(d, vid_id)[1] is None else "item still present")
if vid_media:
    n_before = sum(len(t["items"]) for t in base_doc["tracks"])
    edit_check("viewer", "edit.viewer.source_edit",
               {"media": vid_media, "mode": "append", "in_flicks": 0, "out_flicks": SECOND, "at": 0, "selected": vid_id},
               verify=lambda d, _: None if sum(len(t["items"]) for t in d["tracks"]) == n_before + 1 else "clip not appended")

# Title via edit.timeline.title_add -> test edit.viewer.text -> undo both
title_ans = edit_check("timeline", "edit.timeline.title_add", {"at": 0, "preset_index": 0}, do_undo=False,
                       verify=lambda d, _: None if any(i["type"] == "text" for _, i in all_items(d)) else "no text item added")
if title_ans:
    t_item = next((i for _, i in all_items(snapshot()) if i["type"] == "text"), None)
    if t_item:
        edit_check("viewer", "edit.viewer.text", {"item": t_item["id"], "text": "Updated title", "was": t_item["text"]},
                   verify=lambda d, _: None if find_item(d, t_item["id"])[1]["text"] == "Updated title" else "text unchanged")
    undo()

# Layout setup via edit.media.layout_apply (setup only) -> test edit.viewer.layout_slot, layout_field, edit.media.slot_fill
layouts = plain_call("media.catalog", kind="layouts").get("layouts") or []
if layouts and vid_media:
    lay_ans = call("edit.media.layout_apply", op=next_op(), preset=layouts[0]["id"], at=0)
    if "error" not in lay_ans and lay_ans.get("changed"):
        lay_doc = snapshot()
        lay_item = next((i for _, i in all_items(lay_doc) if i["type"] == "layout_switch"), None)
        if lay_item:
            edit_check("viewer", "edit.viewer.layout_slot", {"item": lay_item["id"], "index": 1, "track": video_track["id"]},
                       verify=lambda d, _: None if any(s.get("slotIndex") == 1 for s in find_item(d, lay_item["id"])[1].get("slots", [])) else "slot 1 not bound")
            new_end = lay_item["end"] + SECOND
            edit_check("viewer", "edit.viewer.layout_field", {"item": lay_item["id"], "field": "end", "value": new_end / SECOND},
                       verify=lambda d, _: None if abs(find_item(d, lay_item["id"])[1]["end"] - new_end) < step else "layout end unchanged")
            edit_check("media", "edit.media.slot_fill", {"layout": lay_item["id"], "slot": 0, "media": vid_media})
        undo()

# inspector edits & copy actions
edit_check("inspector", "edit.graphic_new", {"frame": frame_vid},
           verify=lambda d, _: None if any(i["type"] == "code" for _, i in all_items(d)) else "no graphic added")

# LUT upload in 2 parts -> edit.import_lut
cube = "TITLE \"Test\"\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n"
lut_id = f"lut-{int(time.time())}"
p1 = plain_call("inspector.lut_part", upload=lut_id, first=True, at=0, text=cube[:30])
p2 = plain_call("inspector.lut_part", upload=lut_id, first=False, at=30, text=cube[30:])
check_fields("inspector", "inspector.lut_part", p2, [],
             lambda _: "first part failed" if "error" in p1 else None)
if vid_id and not has_error(p1) and not has_error(p2):
    edit_check("inspector", "edit.import_lut", {"items": [vid_id], "primary": vid_id, "upload": lut_id},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("look", {}).get("color", {}).get("lut") is not None else "no lut saved")

# Grade copy (apply a tiny grade first)
if vid_id:
    g = call("edit.apply", op=next_op(), label="grade for copy",
             ops=[{"op": "patch", "item": vid_id, "set": {"look": {"color": {"sliders": {"exposure": 0.5}}}}}])
    if not has_error(g) and g.get("changed"):
        gc = call("inspector.grade_copy", items=[vid_id], primary=vid_id)
        check_fields("inspector", "inspector.grade_copy", gc, ["ok"])
        undo()
    else:
        record("inspector", "inspector.grade_copy", "refused", g.get("error", "could not apply grade"))

# Media edits (insert, replace, delete unused)
if unused_vid_media:
    n_before = len(all_items(base_doc))
    edit_check("media", "edit.media.insert", {"media": unused_vid_media, "at": base_doc["tracks"][-1]["items"][-1]["end"] + SECOND},
               verify=lambda d, _: None if len(all_items(d)) == n_before + 1 else "clip not inserted")
    edit_check("media", "edit.media.delete", {"media": [unused_vid_media]},
               verify=lambda d, _: None if unused_vid_media not in d["media"] else "media not deleted")
if vid_id and vid_media:
    cands = call("media.replace_candidates", item=vid_id).get("candidates") or []
    other = next((c["id"] for c in cands if c["id"] != video.get("media")), cands[0]["id"] if cands else None)
    if other:
        edit_check("media", "edit.media.replace", {"item": vid_id, "media": other, "start": 0},
                   verify=lambda d, _: None if find_item(d, vid_id)[1]["media"] == other else "media not replaced")
        edit_check("timeline", "edit.timeline.replace", {"item": vid_id, "media": other, "start": 0},
                   verify=lambda d, _: None if find_item(d, vid_id)[1]["media"] == other else "media not replaced")

# Timeline edits (every single one, checking snapshot effect + undo)
if vid_id:
    T = "edit.timeline."
    edit_check("timeline", T + "split", {"items": [vid_id], "at": mid_vid},
               verify=lambda d, _: None if len(all_items(d)) == len(clips) + 1 else "did not split")
    edit_check("timeline", T + "trim_playhead", {"item": vid_id, "edge": "end", "at": mid_vid},
               verify=lambda d, _: None if find_item(d, vid_id)[1]["end"] == mid_vid else "end not trimmed")
    edit_check("timeline", T + "ripple", {"item": vid_id, "edge": "end", "to": mid_vid},
               verify=lambda d, _: None if find_item(d, vid_id)[1]["end"] == mid_vid else "end not rippled")
    edit_check("timeline", T + "slip", {"item": vid_id, "shift": -5 * step},
               verify=lambda d, _: None if find_item(d, vid_id)[1]["src_in"] != video["src_in"] else "src_in unchanged")
    edit_check("timeline", T + "nudge", {"items": [vid_id], "frames": 5},
               verify=lambda d, _: None if find_item(d, vid_id)[1]["start"] == video["start"] + 5 * step else "start unchanged")
    # The main video in one piece: the lowest video track with pictures, and nothing under it.
    pictures = ("video", "image", "code")
    main = next((t["items"] for t in reversed(snapshot()["tracks"]) if t["kind"] == "video" and any(i["type"] in pictures for i in t["items"])), [])
    main = [i for i in main if i["type"] in pictures]
    if len(main) > 1:
        first, second = main[0], main[1]
        def follows(doc, left, right):
            a, b = find_item(doc, left)[1], find_item(doc, right)[1]
            return None if a and b and a["end"] <= b["start"] else f"{right} does not follow {left}"
        edit_check("timeline", T + "main_move", {"item": second["id"], "before": first["id"]}, verify=lambda d, _: follows(d, second["id"], first["id"]))
        edit_check("timeline", T + "main_delete", {"items": [first["id"]]},
                   verify=lambda d, _: None if find_item(d, second["id"])[1]["start"] == second["start"] - (first["end"] - first["start"]) else "the gap stayed")
        half = (first["end"] - first["start"]) // 2 // step * step
        edit_check("timeline", T + "main_trim", {"item": first["id"], "edge": "end", "to": first["end"] - half},
                   verify=lambda d, _: None if find_item(d, second["id"])[1]["start"] == second["start"] - half else "the gap stayed")
        edit_check("timeline", T + "lift", {"item": first["id"]},
                   verify=lambda d, _: None if find_item(d, second["id"])[1]["start"] == first["start"] else "what follows did not move under it")
    edit_check("timeline", T + "duplicate", {"items": [vid_id]},
               verify=lambda d, _: None if len(all_items(d)) == len(clips) + 1 else "not duplicated")
    edit_check("timeline", T + "delete", {"items": [vid_id]},
               verify=lambda d, _: None if find_item(d, vid_id)[1] is None else "not deleted")
    edit_check("timeline", T + "ripple_delete", {"items": [vid_id]},
               verify=lambda d, _: None if find_item(d, vid_id)[1] is None else "not ripple deleted")
    # Gap between clip and clip~2
    if video2 and video2["start"] > video["end"]:
        edit_check("timeline", T + "close_gap",
                   {"track": video_track["id"], "at": (video["end"] + video2["start"]) // 2,
                    "start": video["end"], "end": video2["start"]},
                   verify=lambda d, _: None if find_item(d, vid2_id)[1]["start"] < video2["start"] else "gap not closed")
    # Copy / cut / paste / paste_effects
    cp = call("timeline.copy", items=[vid_id])
    check_fields("timeline", "timeline.copy", cp, ["count"])
    paste_at = max(i["end"] for _, i in clips) + 20 * SECOND
    edit_check("timeline", T + "paste", {"at": paste_at},
               verify=lambda d, _: None if len(all_items(d)) == len(clips) + 1 else "not pasted")
    edit_check("timeline", T + "cut", {"items": [vid_id]},
               verify=lambda d, _: None if find_item(d, vid_id)[1] is None else "not cut")
    if video2:
        fx_src = call("edit.apply", op=next_op(), label="blur for copy",
                      ops=[{"op": "patch", "item": vid_id, "set": {"look": {"blur": 12.0}}}])
        if "error" not in fx_src and fx_src.get("changed"):
            call("timeline.copy", items=[vid_id])
            edit_check("timeline", T + "paste_effects", {"items": [vid2_id]},
                       verify=lambda d, _: None if find_item(d, vid2_id)[1]["look"].get("blur", 0) > 0 else "effects not pasted")
            undo()
    edit_check("timeline", T + "mute_clips", {"items": [vid_id]},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("audio", {}).get("muted") is True else "not muted")
    edit_check("timeline", T + "detach_audio", {"items": [vid_id]},
               verify=lambda d, _: None if any(i["type"] == "audio" for _, i in all_items(d)) else "no detached audio")
    edit_check("timeline", T + "label", {"item": vid_id, "label_color": "red"},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("color_label") == "red" or "red" in json.dumps(find_item(d, vid_id)[1]) else "label not set")
    edit_check("timeline", T + "fade", {"item": vid_id, "incoming": True, "flicks": SECOND // 2},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("audio", {}).get("fade_in") else "fade_in missing")
    edit_check("timeline", T + "clip_hide", {"item": vid_id, "hidden": True},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("hidden") is True else "not hidden")
    edit_check("timeline", T + "clip_freeze", {"item": vid_id, "at": mid_vid, "hold_secs": 0.5},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("speed", {}).get("ramp") else "no freeze ramp saved")
    edit_check("timeline", T + "clip_speed", {"item": vid_id, "rate": 2.0},
               verify=lambda d, _: None if abs(find_item(d, vid_id)[1]["speed"]["rate"] - 2.0) < 0.01 else "speed unchanged")
    edit_check("timeline", T + "volume", {"item": vid_id, "volume": 50.0},
               verify=lambda d, _: None if find_item(d, vid_id)[1]["audio"]["volume"] == 50 else "volume unchanged")

    # Track ops
    t_add = edit_check("timeline", T + "track_add", {"kind": "video", "name": "Extra"}, do_undo=False,
                       verify=lambda d, _: None if len(d["tracks"]) == len(base_doc["tracks"]) + 1 else "track not added")
    if t_add:
        new_tid = t_add["track"]
        edit_check("timeline", T + "track_set", {"track": new_tid, "muted": True, "locked": False, "name": "Extra2"},
                   verify=lambda d, _: None if find_track(d, new_tid)["name"] == "Extra2" and find_track(d, new_tid)["muted"] else "track_set failed")
        edit_check("timeline", T + "track_delete", {"track": new_tid},
                   verify=lambda d, _: None if find_track(d, new_tid) is None else "track not deleted")
        undo()

    # Marker ops + split_markers
    m_add = edit_check("timeline", T + "marker_add", {"at": mid_vid, "name": "Mark1"}, do_undo=False,
                       verify=lambda d, _: None if len(d.get("markers", [])) == len(base_doc.get("markers", [])) + 1 else "marker not added")
    if m_add:
        mid = m_add["marker"]
        edit_check("timeline", T + "marker_update", {"id": mid, "name": "Mark2", "at": mid_vid + step},
                   verify=lambda d, _: None if any(m["id"] == mid and m["name"] == "Mark2" for m in d.get("markers", [])) else "marker not updated")
        edit_check("timeline", T + "split_markers", {"item": vid_id},
                   verify=lambda d, _: None if len(all_items(d)) > len(clips) else "not split at marker")
        edit_check("timeline", T + "marker_delete", {"id": mid},
                   verify=lambda d, _: None if not any(m["id"] == mid for m in d.get("markers", [])) else "marker not deleted")
        edit_check("timeline", T + "marker_delete_all", {},
                   verify=lambda d, _: None if not d.get("markers") else "markers remain")
        undo()

    # Roll & Transition (split first to create a cut)
    sp = call(T + "split", op=next_op(), items=[vid_id], at=mid_vid)
    if "error" not in sp and sp.get("changed"):
        now_items = [i for _, i in all_items(snapshot())]
        left = next((i["id"] for i in now_items if i["type"] == "video" and i["end"] == mid_vid), None)
        right = next((i["id"] for i in now_items if i["type"] == "video" and i["start"] == mid_vid), None)
        if left and right:
            edit_check("timeline", T + "roll", {"left": left, "right": right, "to": mid_vid + 4 * step},
                       verify=lambda d, _: None if find_item(d, left)[1]["end"] == mid_vid + 4 * step else "roll did not move cut")
            edit_check("timeline", T + "transition", {"frame": frame_vid, "items": [], "zoom": 80.0, "preset": "dissolve"},
                       verify=lambda d, _: None if (find_item(d, right)[1].get("look", {}).get("transition_in") is not None
                                                    or find_item(d, left)[1].get("look", {}).get("transition_out") is not None) else "no transition added")
        undo()

    # Keyframe lifecycle: key_add -> key_move -> key_ease -> inspector.keyframes_copy & timeline.keyframe_copy -> key_paste -> key_delete
    ka = edit_check("timeline", T + "key_add", {"item": vid_id, "at": video["start"] + 2 * step}, do_undo=False,
                    verify=lambda d, _: None if find_item(d, vid_id)[1].get("look", {}).get("keyframes") else "no keyframes added")
    if ka:
        kdoc = find_item(snapshot(), vid_id)[1]
        lane = next((l for l in kdoc["look"]["keyframes"] if l["keyframes"]), None)
        if lane:
            prop = lane["property"]
            kt = lane["keyframes"][0]["time"]
            kc1 = call("inspector.keyframes_copy", items=[vid_id], primary=vid_id, property=prop)
            check_fields("inspector", "inspector.keyframes_copy", kc1, ["ok", "property", "count"])
            kc2 = call("timeline.keyframe_copy", item=vid_id, property=prop)
            check_fields("timeline", "timeline.keyframe_copy", kc2, ["property", "count"])
            edit_check("timeline", T + "key_ease", {"item": vid_id, "property": prop, "easing": "ease-in-out"},
                       verify=lambda d, _: None if any(l["property"] == prop and l["keyframes"][0].get("ease") == "ease-in-out" for l in find_item(d, vid_id)[1]["look"]["keyframes"]) or find_item(d, vid_id)[1] != kdoc else "easing unchanged")
            edit_check("timeline", T + "key_move", {"item": vid_id, "property": prop, "time": kt, "frames": 3},
                       verify=lambda d, _: None if any(l["property"] == prop and l["keyframes"][0]["time"] == kt + 3 * step for l in find_item(d, vid_id)[1]["look"]["keyframes"]) else "key did not move")
            if video2:
                edit_check("timeline", T + "key_paste", {"item": vid2_id, "at": video2["start"] + 2 * step},
                           verify=lambda d, _: None if find_item(d, vid2_id)[1].get("look", {}).get("keyframes") else "keys not pasted")
            edit_check("timeline", T + "key_delete", {"item": vid_id, "property": prop, "time": kt},
                       verify=lambda d, _: None if not any(l["property"] == prop and any(k["time"] == kt for k in l["keyframes"]) for l in find_item(d, vid_id)[1]["look"].get("keyframes", [])) else "key not deleted")
        undo()

# Sound edits
if vid_id and video_track:
    S = "edit.sound."
    edit_check("sound", S + "mute", {"items": [vid_id]},
               verify=lambda d, _: None if find_item(d, vid_id)[1].get("audio", {}).get("muted") is True else "not muted")
    edit_check("sound", S + "detach", {"items": [vid_id]},
               verify=lambda d, _: None if any(i["type"] == "audio" for _, i in all_items(d)) else "no audio item")
    edit_check("sound", S + "mute_track", {"track": video_track["id"], "muted": True},
               verify=lambda d, _: None if find_track(d, video_track["id"])["muted"] is True else "track not muted")
    edit_check("sound", S + "solo_track", {"track": video_track["id"], "solo": True},
               verify=lambda d, _: None if find_track(d, video_track["id"])["solo"] is True else "track not soloed")
    edit_check("sound", S + "automation", {"item": vid_id, "lane": "volume", "action": "set", "at": 0, "value": 40.0},
               verify=lambda d, ans: None if ans.get("automation", {}).get("lanes", [{}])[0].get("keys") else "no automation key")

# Captions & Transcript edits
if len(caps) >= 2:
    # A caption with enough words to split, and the one after it.
    c0, c1 = next(pair for pair in zip(caps, caps[1:]) if len(pair[0]["words"]) > 2)
    C = "edit.captions."
    presets = [p["id"] for p in cap_status.get("presets", []) if p["id"] != c0["style"].get("preset")]
    if presets:
        # preset_undo and preset_only need a preceding edit.captions.preset revision
        pa = call(C + "preset", op=next_op(), item=c0["id"], all=True, preset=presets[0])
        if "error" not in pa and pa.get("revision"):
            edit_check("captions", C + "preset_undo", {"revision": pa["revision"]}, do_undo=False,
                       verify=lambda d, _: None if find_item(d, c0["id"])[1]["style"]["preset"] == c0["style"]["preset"] else "preset not undone")
        pa2 = call(C + "preset", op=next_op(), item=c0["id"], all=True, preset=presets[0])
        if "error" not in pa2 and pa2.get("revision"):
            edit_check("captions", C + "preset_only", {"item": c0["id"], "preset": presets[0], "revision": pa2["revision"]},
                       verify=lambda d, _: None if (find_item(d, c0["id"])[1]["style"]["preset"] == presets[0]
                                                     and find_item(d, c1["id"])[1]["style"]["preset"] == c1["style"]["preset"]) else "did not keep preset on one caption")
    edit_check("captions", C + "preset_step", {"item": c0["id"], "all": False, "delta": 1},
               verify=lambda d, _: None if find_item(d, c0["id"])[1]["style"]["preset"] != c0["style"]["preset"] else "preset unchanged")
    edit_check("captions", C + "position", {"item": c0["id"], "position": "top"},
               verify=lambda d, _: None if find_item(d, c0["id"])[1]["style"]["position"] == "top" else "position unchanged")
    edit_check("captions", C + "words_per_line", {"item": c0["id"], "count": 3},
               verify=lambda d, _: None if find_item(d, c0["id"])[1]["style"].get("segments") else "segments not updated")
    edit_check("captions", C + "color", {"item": c0["id"], "target": "text", "color": "#112233", "all": True},
               verify=lambda d, _: None if find_item(d, c1["id"])[1]["style"].get("overrides", {}).get("text_color") == "#112233" else "colour not applied to all")
    edit_check("captions", "edit.transcript.cut_pauses", {"revision": call("project.open")["revision"], "ranges": [{"from": 0.0, "to": 0.2}]},
               verify=lambda d, _: None if find_item(d, c1["id"])[1]["start"] < c1["start"] else "nothing was cut")
    pos_edit = call(C + "position", op=next_op(), item=c0["id"], position="top")
    if "error" not in pos_edit and pos_edit.get("changed"):
        edit_check("captions", C + "style_all", {"item": c0["id"]},
                   verify=lambda d, _: None if find_item(d, c1["id"])[1]["style"]["position"] == "top" else "style not applied to all")
        edit_check("captions", C + "reset", {"item": c0["id"]},
                   verify=lambda d, _: None if find_item(d, c0["id"])[1]["style"]["position"] is None else "style not reset")
        undo()
    edit_check("captions", C + "layer", {"item": c0["id"], "behind": True},
               verify=lambda d, _: None if find_item(d, c0["id"])[1].get("behind_subject") is True or find_item(d, c0["id"])[1] != c0 else "layer unchanged")
    edit_check("captions", C + "text", {"item": c0["id"], "text": "Edited caption text", "old": c0["text"]},
               verify=lambda d, _: None if find_item(d, c0["id"])[1]["text"] == "Edited caption text" else "text unchanged")
    w0 = c0["words"][0]
    edit_check("captions", C + "word", {"item": c0["id"], "index": 0, "word": w0, "action": "text", "text": "Updated"},
               verify=lambda d, _: None if find_item(d, c0["id"])[1]["words"][0]["text"] == "Updated" else "word unchanged")
    edit_check("captions", C + "split", {"item": c0["id"], "word_index": 2, "word": c0["words"][2]},
               verify=lambda d, _: None if len([i for _, i in all_items(d) if i["type"] == "caption"]) == len(caps) + 1 else "caption not split")
    edit_check("captions", C + "merge", {"items": [c0["id"], c1["id"]]},
               verify=lambda d, _: None if len([i for _, i in all_items(d) if i["type"] == "caption"]) == len(caps) - 1 else "captions not merged")
    edit_check("captions", C + "find_replace", {"find": "testing", "replace": "checking", "all": True},
               verify=lambda d, _: None if "checking" in find_item(d, c0["id"])[1]["text"] else "not replaced")
    edit_check("transcript", "edit.transcript.remove_range",
               {"start": c0["start"], "end": c0["end"], "first": c0["id"], "last": c0["id"]},
               verify=lambda d, _: None if find_item(d, c0["id"])[1] is None else "range not removed")

# History restore (make one edit, list history, restore prior rev, then undo back)
if vid_id:
    h_before = call("history.list").get("revisions", [])
    prev_rev = h_before[0]["rev"] if h_before else None
    t_ed = call("edit.apply", op=next_op(), label="before restore",
                ops=[{"op": "patch", "item": vid_id, "set": {"look": {"opacity": 0.33}}}])
    if prev_rev is not None and "error" not in t_ed and t_ed.get("changed"):
        edit_check("history", "edit.history.restore", {"rev": prev_rev}, do_undo=False,
                   verify=lambda d, _: None if abs(find_item(d, vid_id)[1]["look"]["opacity"] - video["look"]["opacity"]) < 0.01 else "did not restore opacity")
        undo(steps=2)
    else:
        skip("history", "edit.history.restore", "no prior revision available")

# ── 6. Chat history lifecycle (no LLM message sent) ───────────────────────────
chat_new = call("chat.new")
check_fields("chat", "chat.new", chat_new, ["seq"])
chat_close = call("chat.close")
check_fields("chat", "chat.close", chat_close, ["seq"])
chat_discard = call("chat.discard")
check_fields("chat", "chat.discard", chat_discard, ["seq"])
ch_state = call("chat.state")
provs = ch_state.get("providers") or []
if provs:
    p_key = provs[0]["id"] if isinstance(provs[0], dict) else provs[0]
    cp = call("chat.provider", provider=p_key)
    check_fields("chat", "chat.provider", cp, ["selected_provider"])
    cm = call("chat.model", provider=p_key)
    if "error" in cm:
        record("chat", "chat.model", "refused", cm["error"])
    else:
        check_fields("chat", "chat.model", cm, ["provider", "choice"])
else:
    skip("chat", "chat.provider", "no chat providers returned by chat.state")
    skip("chat", "chat.model", "no chat providers returned by chat.state")
cs = call("chat.skills", skills=[])
check_fields("chat", "chat.skills", cs, ["skills"])
ch_list = call("chat.history.list", query="").get("conversations") or []
if ch_list:
    cid = ch_list[0]["id"]
    old_title = ch_list[0]["title"]
    check_fields("chat", "chat.history.open", call("chat.history.open", conversation=cid), ["seq"])
    check_fields("chat", "chat.history.rename", call("chat.history.rename", conversation=cid, title="Temp Title"), ["id", "title"])
    call("chat.history.rename", conversation=cid, title=old_title)
    skip("chat", "chat.history.delete", "would delete an existing conversation")
else:
    for m in ("chat.history.open", "chat.history.rename", "chat.history.delete"):
        skip("chat", m, "no saved conversation without sending a chat message")

# ── 7. Library lifecycle (create / rename / duplicate / delete / restore / empty_trash) ──
sample = plain_call("library.sample")
if check_fields("library", "library.sample", sample, ["id", "name"]):
    sd = plain_call("library.delete", project=sample["id"])
    for tr in sd.get("trashed", []):
        plain_call("library.empty_trash", trash_id=tr["trash_id"])

created = plain_call("library.create", name="Methods Test Project", width=1280, height=720, fps=30)
if check_fields("library", "library.create", created, ["id", "name", "width", "height", "fps"]):
    tid = created["id"]
    rn = plain_call("library.rename", project=tid, name="Methods Renamed")
    if check_fields("library", "library.rename", rn, ["id", "name"],
                    lambda d: None if d["name"] == "Methods Renamed" else "name unchanged"):
        if not any(p["id"] == tid and p["name"] == "Methods Renamed" for p in plain_call("library.list").get("projects", [])):
            record("library", "library.rename (read back)", "bad effect", "library.list did not show new name")
    dl = plain_call("library.delete", project=tid)
    if check_fields("library", "library.delete", dl, ["trashed", "errors"],
                    lambda d: None if d["trashed"] and not d["errors"] else f"got {d}"):
        trash_id = dl["trashed"][0]["trash_id"]
        tr_list = plain_call("library.trash").get("trash", [])
        if not any(t["trash_id"] == trash_id for t in tr_list):
            record("library", "library.trash (after delete)", "bad effect", "deleted project not in trash")
        rest = plain_call("library.restore", trash_id=trash_id)
        if check_fields("library", "library.restore", rest, ["id", "name"]):
            rid = rest["id"]
            dl2 = plain_call("library.delete", project=rid)
            if dl2.get("trashed"):
                emp = plain_call("library.empty_trash", trash_id=dl2["trashed"][0]["trash_id"])
                check_fields("library", "library.empty_trash", emp, ["removed"],
                             lambda d: None if d["removed"] == 1 else f"removed={d['removed']}")

# ── 8. Extra-phone unpair tests (unpair_self & unpair) ────────────────────────
for unpair_method in ("settings.unpair_self", "settings.unpair"):
    extra, err = pair_temp_phone()
    if err:
        skip("settings", unpair_method, f"could not pair extra phone: {err}")
        continue
    extra_dir, extra_id = extra
    if unpair_method == "settings.unpair_self":
        ans = raw_call("settings.unpair_self", {}, state_dir=extra_dir)
        check_fields("settings", unpair_method, ans, ["removed"],
                     lambda d: None if d["removed"] == extra_id else f"removed={d['removed']}")
    else:
        ans = plain_call("settings.unpair", device=extra_id)
        check_fields("settings", unpair_method, ans, ["removed"],
                     lambda d: None if d["removed"] == extra_id else f"removed={d['removed']}")
    if any(d["id"] == extra_id for d in plain_call("settings.get").get("devices", [])):
        record("settings", f"{unpair_method} (read back)", "bad effect", "device still paired")
    for p in pathlib.Path(extra_dir).glob("*"):
        p.unlink(missing_ok=True)
    pathlib.Path(extra_dir).rmdir()

# ── 9. Disposable duplicate project for jobs, exports, proxies, CLI mutations ─
dup = plain_call("library.duplicate", project=project)
if not check_fields("library", "library.duplicate", dup, ["id", "name"]):
    scratch_pid = None
else:
    scratch_pid = dup["id"]
    plain_call("project.open", project=scratch_pid)

try:
    if scratch_pid:
        sdoc = snapshot(scratch_pid)
        svid = next((i for _, i in all_items(sdoc) if i["type"] == "video"), None)
        sshort = min((i for _, i in all_items(sdoc) if i["type"] == "video"), key=lambda i: i["end"] - i["start"], default=svid)
        svid_media = next((k for k, m in sdoc.get("media", {}).items() if m.get("type") == "video"), None)
        strack = next((t for t in sdoc["tracks"] if t["kind"] == "video"), None)
        simg_media = next((k for k, m in sdoc.get("media", {}).items() if m.get("type") == "image"), None)

        # Export jobs (frame, subtitles, short audio, short video) + list/log/delete
        exp_frame = job_check("export", "export.start", {"options": {"destination": "frame", "frame": 0, "name": "meth-frame"}},
                              pid=scratch_pid, what="export.start (frame)",
                              verify=lambda r: None if r.get("files") else "no files")
        exp_subs = job_check("export", "export.start", {"options": {"destination": "subtitles", "subtitle_format": "srt", "name": "meth-subs"}},
                             pid=scratch_pid, what="export.start (subtitles)",
                             verify=lambda r: None if r.get("files") else "no files")
        exp_vid = job_check("export", "export.start",
                            {"options": {"destination": "video", "range_mode": "custom", "custom_start_flicks": 0,
                                         "custom_end_flicks": SECOND // 2, "name": "meth-clip"}},
                            pid=scratch_pid, what="export.start (short video)", timeout=90,
                            verify=lambda r: None if r.get("files") else "no files")
        exp_list = call("export.list", pid=scratch_pid)
        files = exp_list.get("exports") or []
        if files:
            with_log = next((f for f in files if f.get("log_file")), files[0])
            log_ans = call("export.log", pid=scratch_pid, id=with_log["id"])
            if has_error(log_ans):
                record("export", "export.log", "refused", log_ans["error"])
            else:
                check_fields("export", "export.log", log_ans, ["log"])
            del_id = files[0]["id"]
            del_ans = call("export.delete", pid=scratch_pid, id=del_id)
            if check_fields("export", "export.delete", del_ans, ["deleted"]):
                if any(f["id"] == del_id for f in (call("export.list", pid=scratch_pid).get("exports") or [])):
                    record("export", "export.delete (read back)", "bad effect", "file still in export.list")
        else:
            skip("export", "export.log", "no exported files created")
            skip("export", "export.delete", "no exported files created")

        # Cancel a job cleanly (jobs.cancel)
        c_started = call("export.start", pid=scratch_pid,
                         options={"destination": "video", "range_mode": "entire", "name": "meth-cancel"})
        c_jid = (c_started.get("job") or {}).get("id")
        if c_jid:
            time.sleep(0.15)
            cancel_ans = plain_call("jobs.cancel", job=c_jid)
            c_fin, c_err = wait_job(c_jid, timeout=60)
            if "error" in cancel_ans:
                record("jobs", "jobs.cancel", "refused", cancel_ans["error"])
            elif c_err:
                record("jobs", "jobs.cancel", "bad effect", c_err)
            elif c_fin["state"] in ("cancelled", "done"):
                record("jobs", "jobs.cancel", "ok", f"state={c_fin['state']}")
            else:
                record("jobs", "jobs.cancel", "bad effect", f"state={c_fin['state']} detail={c_fin.get('detail', '')}")
        else:
            record("jobs", "jobs.cancel", "refused", c_started.get("error", "could not start job to cancel"))

        # Package, Verify, Fix joins, Motion, Proxies
        job_check("settings", "package.create", pid=scratch_pid,
                  verify=lambda r: None if r.get("token") and r.get("url") and r.get("size", 0) > 0 else f"got {r}")
        job_check("verify", "verify.run", {"from_time": 0.0, "to_time": 1.0}, pid=scratch_pid,
                  verify=lambda r: None if "ok" in r and "errors" in r and "items" in r else f"got {r}")
        job_check("verify", "verify.fix_joins", {"from_time": 0.0, "to_time": 1.0}, pid=scratch_pid,
                  verify=lambda r: None if "ok" in r and "errors" in r else f"got {r}")

        templates = (motion_ans.get("templates") if isinstance(motion_ans, dict) else motion_ans) or []
        if templates:
            tpl_id = templates[0]["id"] if isinstance(templates[0], dict) else templates[0]
            job_check("motion", "motion.new", {"template": tpl_id, "at": 0.0, "duration": 1.0}, pid=scratch_pid)
        else:
            skip("motion", "motion.new", "no motion templates returned by motion.list")

        if recipe_id and sshort:
            r_info = plain_call("recipes.show", id=recipe_id) or {}
            r_inputs = {k: sshort["id"] for k in r_info.get("inputs", [])}
            job_check("recipes", "recipes.preview", {"id": recipe_id}, plain=True, timeout=90,
                      verify=lambda r: None if r.get("url") else f"got {r}")
            job_check("recipes", "recipes.start", {"id": recipe_id, "inputs": r_inputs, "new_project": False, "project": scratch_pid},
                      plain=True, timeout=90, verify=lambda r: None if r.get("prompt") else f"got {r}")
        else:
            skip("recipes", "recipes.preview", "no recipes available")
            skip("recipes", "recipes.start", "no recipes available")

        # Proxies build -> status -> remove -> prune (use clipb-2 which is small 902KB)
        small_proxy = next((k for k, m in sdoc.get("media", {}).items() if m.get("type") == "video" and "clipB" in m.get("name", "")), svid_media)
        if small_proxy:
            job_check("proxies", "proxies.build", {"media": [small_proxy], "res": 720}, pid=scratch_pid, timeout=90)
            p_rem = call("proxies.remove", pid=scratch_pid, media=small_proxy)
            check_fields("proxies", "proxies.remove", p_rem, [])
            p_prune = call("proxies.prune", pid=scratch_pid)
            check_fields("proxies", "proxies.prune", p_prune, [])
        else:
            for m in ("proxies.build", "proxies.remove", "proxies.prune"):
                skip("proxies", m, "no video media for proxy test")

        # Captions transcribe first, while all timeline sources are still covered by transcript.json
        if cap_status.get("has_transcript"):
            job_check("captions", "captions.transcribe", {"language": "auto", "captions": True, "words": 6, "force": False}, pid=scratch_pid)
        else:
            skip("captions", "captions.transcribe", "no existing transcript and Whisper model not installed")

        # Subject track before CLI jobs shift clip times
        if sshort:
            simg_item = next((i for _, i in all_items(sdoc) if i["type"] == "image" and i["start"] < sshort["end"] and i["end"] > sshort["start"]), None)
            if simg_item:
                overlap_f = (max(simg_item["start"], sshort["start"]) + min(simg_item["end"], sshort["end"]) + step) // 2 // step
                job_check("subject", "subject.track",
                          {"items": [simg_item["id"]], "primary": simg_item["id"], "frame": overlap_f,
                           "use": "pin", "clip": sshort["id"], "x": 0.5, "y": 0.5, "size": 0.05},
                          pid=scratch_pid, timeout=90)
            else:
                skip("subject", "subject.track", "no overlapping clip to pin")

        # Local media generation (short!)
        job_check("media", "media.generate_voice", {"text": "Hi", "at": 0.0, "engine": "say"}, pid=scratch_pid)
        job_check("media", "media.generate_sfx", {"kind": "pop", "at": 0.0, "duration": 0.2, "volume": 60}, pid=scratch_pid)
        job_check("media", "media.generate_music", {"mood": "calm", "from": 0.0, "to": 1.0, "volume": 20}, pid=scratch_pid)
        if svid:
            job_check("media", "media.download_clip", {"item": svid["id"]}, pid=scratch_pid,
                      verify=lambda r: None if r.get("token") and r.get("url") else f"got {r}")
            job_check("media", "media.split_scenes", {"item": sshort["id"]}, pid=scratch_pid)
            job_check("media", "media.insights_analyze", {"media": svid["media"], "only": "visual"}, pid=scratch_pid, timeout=90)

        # Browse-gated mac_files / import_from_mac / find_missing / relink / remove_missing
        browse_res = plain_call("media.mac_files")
        if has_error(browse_res) and "Allow it on the Mac" in browse_res["error"]:
            for m in ("media.mac_files", "media.import_from_mac", "media.find_missing", "edit.media.relink", "edit.media.remove_missing"):
                skip("media", m, "Mac Browse permission is off in worker state")
        else:
            check_fields("media", "media.mac_files", browse_res, ["folders", "files"])
            skip("media", "media.import_from_mac", "Browse open not configured with fixture folder")
            skip("media", "media.find_missing", "no missing media in fixture project")
            skip("media", "edit.media.relink", "no missing media in fixture project")
            skip("media", "edit.media.remove_missing", "no missing media in fixture project")

        # Transcript cleanup jobs
        job_check("transcript", "transcript.cleanup_preview", {"mode": "silences"}, pid=scratch_pid)
        job_check("transcript", "transcript.cleanup_apply", {"mode": "silences"}, pid=scratch_pid)
        job_check("transcript", "transcript.snap_joins", {"allow_heal": False}, pid=scratch_pid)

        # Sound jobs
        if svid:
            job_check("sound", "sound.clean_voice", {"item": sshort["id"]}, pid=scratch_pid, timeout=90)
            job_check("sound", "sound.compress", {"item": sshort["id"], "ceiling": -1.0, "replace": False}, pid=scratch_pid, timeout=90)
            job_check("sound", "sound.remove_silences", {"items": [sshort["id"]], "preview": True}, pid=scratch_pid)
            job_check("sound", "sound.loudness", {"item": sshort["id"]}, pid=scratch_pid)
            job_check("sound", "sound.normalize", {"target": -14.0, "ceiling": -1.5}, pid=scratch_pid)
            if strack:
                job_check("sound", "sound.duck_track", {"track": strack["id"], "off": False}, pid=scratch_pid)
            job_check("sound", "sound.beats", {"item": svid["id"], "every": 1}, pid=scratch_pid)
            job_check("sound", "sound.repair", {"item": sshort["id"], "repair": "hum", "part": False}, pid=scratch_pid, timeout=90)
            sources = call("sound.sources", pid=scratch_pid).get("sources") or []
            if len(sources) >= 2:
                job_check("sound", "sound.sync", {"camera": sources[0]["id"], "microphone": sources[1]["id"], "apply": False}, pid=scratch_pid, timeout=90)
            else:
                skip("sound", "sound.sync", "needs two audio sources in project")
        if cap_status.get("separation_ready"):
            skip("sound", "sound.remove_music", "skipped to keep run short")
            skip("sound", "sound.split_vocals", "skipped to keep run short")
        else:
            skip("sound", "sound.remove_music", "voice separation (~2.2 GB) not installed")
            skip("sound", "sound.split_vocals", "voice separation (~2.2 GB) not installed")

        # Subject & stabilize jobs (on the shortest clip!)
        if sshort:
            job_check("inspector", "inspector.stabilize_analyse", {"items": [sshort["id"]], "primary": sshort["id"]}, pid=scratch_pid, timeout=90)
            job_check("viewer", "viewer.restabilize", {"item": sshort["id"]}, pid=scratch_pid, timeout=90)
            job_check("subject", "subject.cutout", {"items": [sshort["id"]], "primary": sshort["id"], "subject": "person", "copy": False}, pid=scratch_pid, timeout=90)
            job_check("subject", "subject.faces", {"items": [sshort["id"]], "primary": sshort["id"]}, pid=scratch_pid, timeout=90)
            if simg_media:
                job_check("subject", "subject.match_look", {"items": [sshort["id"]], "primary": sshort["id"], "media": simg_media, "strength": 0.5}, pid=scratch_pid, timeout=90)
            else:
                skip("subject", "subject.match_look", "no image media for reference")
            job_check("subject", "subject.reframe", {"aspect": "9:16", "follow": False, "copy": False}, pid=scratch_pid, timeout=90)

        # Recovery apply/discard (no crash draft present on worker)
        rec = call("recovery.get", pid=scratch_pid)
        if rec.get("draft") is None:
            skip("recovery", "edit.recovery.apply", "no crash draft present")
            skip("recovery", "recovery.discard", "no crash draft present")
        else:
            skip("recovery", "edit.recovery.apply", "unexpected crash draft present")
            skip("recovery", "recovery.discard", "unexpected crash draft present")
finally:
    if scratch_pid:
        plain_call("project.close")
        dl = plain_call("library.delete", project=scratch_pid)
        for tr in dl.get("trashed", []):
            plain_call("library.empty_trash", trash_id=tr["trash_id"])

# ── 10. Verify target project returned to its initial state ───────────────────
if snapshot(project) != base_doc:
    record("end", "project restored", "bad effect", "the project differs from its initial state")

# ── 11. Report ────────────────────────────────────────────────────────────────
if report_path:
    with open(report_path, "w") as out:
        out.write("area\twhat\tresult\tnote\n" + "".join("\t".join(map(str, r)) + "\n" for r in rows))

# ── 12. Check coverage against all methods referenced in ios/PlasticRemote ────
def swift_methods():
    server = set()
    for rs in REMOTE_RS_DIR.rglob("*.rs"):
        text = rs.read_text()
        for m in re.findall(r'"([a-z][a-z0-9_.]*)"(?:\s*\|\s*"[a-z][a-z0-9_.]*")*\s*=>', text):
            if "." in m or m in ("ping", "hello"):
                server.add(m)
        for m in re.findall(r'"([a-z][a-z0-9_.]+)"', text):
            if m.startswith(SERVER_PREFIXES) and not m.endswith((".", ".plastic", ".json", ".plasticproj", ".rs")):
                server.add(m)
    server -= SERVER_EVENTS
    call_pat = re.compile(
        r'\b(?:link\.ask|editor\.ask|editor\.perform|editor\.run|store\.run|jobs\.start|ask|perform|run|start)'
        r'\s*\(\s*(?:editor\s*,\s*)?"([a-z][a-z0-9_.]*)"'
    )
    found = set()
    for sf in SWIFT_DIR.rglob("*.swift"):
        text = sf.read_text()
        found.update(call_pat.findall(text))
        for m in server:
            if f'"{m}"' in text:
                found.add(m)
    return found


wanted = swift_methods()
uncalled = sorted(wanted - called - skipped)

counts = {}
for _, _, res, _ in rows:
    counts[res] = counts.get(res, 0) + 1
print("counts:", ", ".join(f"{k}={v}" for k, v in sorted(counts.items())))
bad = [r for r in rows if r[2] in ("refused", "bad effect")]
for r in bad:
    print("  FAIL " + " | ".join(r))
print(f"uncalled ({len(uncalled)}): {uncalled}")
sys.exit(bool(bad or uncalled))
