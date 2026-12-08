"""BF22: stabilization in the editor. Invisible capture-only steps on synthetic shaken clips."""

import hashlib
import json
import time

import r5_gui_steps as r5
from ui_steps import UI


EDIT = "bf22-stabilize-edit"
ANALYSE = "bf22-stabilize-analyse"
MULTI = "bf22-stabilize-multi"
COMPARE = "bf22-stabilize-compare"
BADGE = "bf22-stabilize-badge"
RELOAD = "bf22-stabilize-hot-reload"
STALE = "bf22-stabilize-stale-restamp"
TICKS = 705600000
DEFAULT = {"mode": "lock", "strength": 1.0, "zoom": "auto"}


def fixture(proof, step, seconds=2):
    proof.PROJECT_NAME = f"{step}.plastic"
    proof.AT = 0.5
    bundle = proof.OUT / proof.PROJECT_NAME
    source = proof.OUT / f"{step}-shaken.mp4"
    proof.run(
        "ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
        "testsrc2=s=1024x576:r=30,trim=end_frame=1,loop=-1:1:0,setpts=N/30/TB,"
        "crop=960:540:32+11*sin(n*0.43):18+8*cos(n*0.43)",
        "-t", str(seconds), "-c:v", "libx264", "-crf", "10", source, timeout=60,
    )
    cli(proof, "new", source, "-o", bundle)
    return bundle


def cli(proof, *args, timeout=180):
    return proof.run(proof.BIN / "plastic", *args, timeout=timeout)


def revision(bundle):
    return hashlib.sha256((bundle / "project.json").read_bytes()).hexdigest()[:12]


def stab(proof):
    return proof.app()["stabilize"]


def saved(proof, ident="clip"):
    item = next(i for t in proof.project()["tracks"] for i in t["items"] if i["id"] == ident)
    return item["look"].get("stabilize")


def visible(ui, name):
    target = ui.targets().get(name)
    width, height = ui.geometry()["viewport"]
    return bool(target) and 0 < target[0] < width and 0 < target[1] < height


def reveal(ui, name):
    if visible(ui, name):
        return
    for fraction in (0, 0.25, 0.5, 0.75, 1):
        r5.action(ui, "scroll_inspector", fraction=fraction)
        try:
            ui.wait(lambda: visible(ui, name), seconds=2)
            return
        except AssertionError:
            pass
    raise AssertionError(f"{name} is not visible in the Inspector")


def control(ui, name):
    reveal(ui, name)
    r5.action(ui, "activate_control", control=name)


def select(ui, ident):
    ui.proof.command("select", item=ident)
    ui.wait(lambda: ui.app()["selection"] == ident and stab(ui.proof)["item"] == ident)


def save(ui):
    r5.action(ui, "save")
    ui.wait(lambda: not ui.app()["dirty"])


def same(got, want):
    """Settings match, allowing for f32 values read back as f64 in the proof state."""
    if got is None or want is None:
        return got is want
    return got.keys() == want.keys() and all(
        abs(got[k] - want[k]) < 1e-6 if isinstance(want[k], float) else got[k] == want[k] for k in want)


def settled(ui, want):
    return ui.wait(lambda: same(stab(ui.proof)["settings"], want))


def editor(proof):
    assert proof.CAPTURE_ONLY
    ed = proof.Editor(startup_timeout=60)
    return ed, UI(proof, ed)


def edit(proof):
    bundle = fixture(proof, EDIT)
    ed, ui = editor(proof)
    try:
        select(ui, "clip")
        assert stab(proof)["settings"] is None
        control(ui, "stabilize_toggle")
        history = [None, dict(DEFAULT)]
        settled(ui, DEFAULT)
        expected = dict(DEFAULT)
        for name, change in [
            ("stabilize_mode_smooth", {"mode": "smooth"}),
            ("stabilize_strength_decrease", {"strength": 0.95}),
            ("stabilize_strength_decrease", {"strength": 0.9}),
            ("stabilize_zoom_manual", {"zoom": "manual"}),
            ("stabilize_max_zoom_increase", {"maxZoom": 1.3}),
        ]:
            expected.update(change)
            control(ui, name)
            settled(ui, expected)
            history.append(dict(expected))
        save(ui)
        literal = 'stabilize={{"mode":"smooth","strength":0.9,"zoom":"manual","maxZoom":1.3}}'
        assert saved(proof) == expected, saved(proof)
        tsx = cli(proof, "source", "print", bundle, "--tsx")
        assert literal in tsx, tsx
        for want in reversed(history[:-1]):
            r5.action(ui, "undo")
            settled(ui, want)
        save(ui)
        assert saved(proof) is None, "undoing every step removes the property"
        for want in history[1:]:
            r5.action(ui, "redo")
            settled(ui, want)
        save(ui)
        assert saved(proof) == expected and literal in cli(proof, "source", "print", bundle, "--tsx")
        r5.capture(ui, EDIT)
        return {"saved": expected, "tsx": literal, "undo_redo_steps": len(history) - 1, "os_input": False}
    finally:
        ed.quit()


def analyse(proof):
    bundle = fixture(proof, ANALYSE, seconds=10)
    frames = 300
    ed, ui = editor(proof)
    try:
        select(ui, "clip")
        assert stab(proof)["status"] == "not_analysed", stab(proof)
        control(ui, "stabilize_analyse")
        first = ui.wait(lambda: stab(proof)["job"])
        control(ui, "stabilize_cancel")
        ui.wait(lambda: stab(proof)["job"] is None
                and ui.app()["status"] == "Stabilization analysis cancelled.")
        time.sleep(1.5)
        assert stab(proof)["status"] == "not_analysed", stab(proof)
        assert not list((bundle / ".plastic").glob("stabilize/path-v1-*")), "a cancelled run left an analysis"
        control(ui, "stabilize_analyse")
        samples = []
        deadline = time.monotonic() + 240
        while time.monotonic() < deadline:
            job = stab(proof)["job"]
            if job is None:
                break
            samples.append((job["done"], job["total"]))
            time.sleep(0.05)
        assert samples and stab(proof)["job"] is None, "analysis did not finish"
        assert any(total == frames for _, total in samples), samples[-5:]
        assert all(0 <= done <= total for done, total in samples if total), samples
        assert any(0 < done < total for done, total in samples), "no partial progress was shown"
        ui.wait(lambda: stab(proof)["status"] == "analysed" and ui.app()["status"] == "Stabilization analysis ready.")
        reveal(ui, "stabilize_status:analysed")
        control(ui, "stabilize_toggle")
        report = ui.wait(lambda: stab(proof)["report"])
        before, after = report["before"], report["after"]
        assert before[0] > 1 and before[1] > 1 and after[0] < before[0] / 4 and after[1] < before[1] / 4, report
        reveal(ui, "stabilize_report")
        r5.capture(ui, ANALYSE)
        progressed = [s for s in samples if s[1] == frames]
        return {"first_job": first, "progress_samples": len(samples), "tracked": progressed[-1],
                "cancel_left_cache": False, "report": report, "os_input": False}
    finally:
        ed.quit()


def multi(proof):
    bundle = fixture(proof, MULTI, seconds=3)
    for at in (2, 1):
        ops = proof.OUT / "split.json"
        ops.write_text(json.dumps([{"op": "split", "item": "clip", "at": at * TICKS}]))
        cli(proof, "edit", bundle, "--ops", ops)
    ids = [i["id"] for t in proof.project()["tracks"] for i in t["items"] if i["type"] == "video"]
    ids.sort(key=lambda ident: next(i["start"] for t in proof.project()["tracks"] for i in t["items"] if i["id"] == ident))
    assert len(ids) == 3 and ids[0] == "clip", ids
    ed, ui = editor(proof)

    def on():
        return {ident for ident in ids if saved(proof, ident)}

    try:
        proof.command("proof_select_many", items=ids[:2])
        ui.wait(lambda: set(ui.app()["selections"]) == set(ids[:2]))
        control(ui, "stabilize_toggle")
        ui.wait(lambda: ui.app()["dirty"])
        save(ui)
        assert on() == set(ids[:2]), on()
        r5.action(ui, "undo")
        save(ui)
        assert on() == set(), "one undo reverts the whole multi-select toggle"
        r5.action(ui, "redo")
        save(ui)
        assert on() == set(ids[:2]), on()
        select(ui, ids[0])
        control(ui, "stabilize_mode_smooth")
        settled(ui, {**DEFAULT, "mode": "smooth"})
        control(ui, "stabilize_apply_all")
        ui.wait(lambda: ui.app()["status"] == "Stabilization applied to 3 clips of this media.")
        save(ui)
        assert on() == set(ids) and all(saved(proof, i)["mode"] == "smooth" for i in ids), [saved(proof, i) for i in ids]
        r5.action(ui, "undo")
        save(ui)
        assert [saved(proof, i) for i in ids] == [{**DEFAULT, "mode": "smooth"}, DEFAULT, None], \
            "one undo reverts apply-to-all"
        r5.capture(ui, MULTI)
        return {"clips": ids, "multi_toggle_undo_steps": 1, "apply_all_undo_steps": 1, "os_input": False}
    finally:
        ed.quit()


def compare(proof):
    bundle = fixture(proof, COMPARE)
    report = json.loads(cli(proof, "media", "stabilize", bundle, "source", "--apply-all", "--json"))
    assert report["items"] == ["clip"] and report["report"]["correction"]["maxPx"] > 2, report
    manifest = (bundle / "project.json").read_bytes()
    ed, ui = editor(proof)
    try:
        r5.seek(ui, 1.2)
        r5.ready(ui)
        stabilized = ui.viewer_samples("compare-stabilized")
        assert visible(ui, "viewer_stabilize_compare")
        r5.action(ui, "activate_control", control="viewer_stabilize_compare")
        ui.wait(lambda: stab(proof)["compare"] is True)
        original = ui.viewer_samples("compare-original")
        changed = sum(a != b for a, b in zip(stabilized, original))
        # The test pattern is mostly flat bands, so a few pixels of shift and zoom moves only the edges.
        assert changed > len(stabilized) // 10, (changed, len(stabilized))
        r5.capture(ui, COMPARE)
        r5.action(ui, "activate_control", control="viewer_stabilize_compare")
        ui.wait(lambda: stab(proof)["compare"] is False)
        restored = ui.viewer_samples("compare-restored")
        assert sum(a != b for a, b in zip(stabilized, restored)) < len(stabilized) // 20
        state = ui.app()
        assert not state["dirty"] and (bundle / "project.json").read_bytes() == manifest, "compare must not save"
        return {"changed_samples": changed, "of": len(stabilized), "saved": False, "os_input": False}
    finally:
        ed.quit()


def badge(proof):
    fixture(proof, BADGE)
    ed, ui = editor(proof)
    try:
        select(ui, "clip")
        assert not any(name.startswith("stabilized_badge:") for name in ui.targets())
        control(ui, "stabilize_toggle")
        ui.wait(lambda: "stabilized_badge:clip" in ui.targets())
        r5.capture(ui, BADGE)
        r5.action(ui, "undo")
        ui.wait(lambda: "stabilized_badge:clip" not in ui.targets())
        r5.action(ui, "redo")
        ui.wait(lambda: "stabilized_badge:clip" in ui.targets())
        return {"badge": ui.targets()["stabilized_badge:clip"], "os_input": False}
    finally:
        ed.quit()


def hot_reload(proof):
    bundle = fixture(proof, RELOAD)
    ed, ui = editor(proof)
    try:
        select(ui, "clip")
        reveal(ui, "stabilize_state:off")
        assert stab(proof)["settings"] is None and stab(proof)["status"] == "not_analysed"
        out = json.loads(cli(proof, "media", "stabilize", bundle, "source", "--apply-all", "--mode", "smooth",
                             "--strength", "0.6", "--max-zoom", "1.5", "--json"))
        assert out["items"] == ["clip"], out
        current = revision(bundle)
        ui.wait(lambda: ui.app()["revision"] == current, seconds=30)
        want = {"mode": "smooth", "strength": 0.6, "zoom": "auto", "maxZoom": 1.5}
        settled(ui, want)
        state = ui.wait(lambda: s if (s := stab(proof))["status"] == "analysed" and s["report"] else None, seconds=10)
        reveal(ui, "stabilize_state:on")
        r5.capture(ui, RELOAD)
        return {"revision": current, "inspector": state, "os_input": False}
    finally:
        ed.quit()


def stale_restamp(proof):
    """A stale stamp offers Re-stabilize, never clip removal, and the restamp reuses the saved path."""
    bundle = fixture(proof, STALE)
    cli(proof, "media", "stabilize", bundle, "source", "--apply-all", "--mode", "lock", "--json")
    locators = list((bundle / ".plastic/stabilize").glob("source-*.json"))
    paths = list((bundle / ".plastic/stabilize").glob("path-v1-*.json"))
    assert len(locators) == 1 and len(paths) == 1, (locators, paths)
    good = json.loads(locators[0].read_text())
    broken = json.loads(json.dumps(good))
    broken["stamp"]["inode"] += 1  # same bytes, a stamp the file no longer matches
    locators[0].write_text(json.dumps(broken))
    tracked = paths[0].stat().st_mtime_ns
    ed, ui = editor(proof)
    try:
        before = proof.project()
        ui.wait(lambda: {"viewer_preview_error", "viewer_restabilize"} <= ui.targets().keys(), seconds=40)
        offered = sorted(ui.targets())
        assert "viewer_remove_failed_clip" not in offered and "viewer_retry_preview" not in offered, offered
        r5.action(ui, "activate_control", control="viewer_restabilize")
        ui.wait(lambda: (s := ui.app())["shown_frame"] == s["frame"]
                and "viewer_preview_error" not in s["geometry"]["targets"], seconds=60)
        assert json.loads(locators[0].read_text())["stamp"] == good["stamp"]
        assert paths[0].stat().st_mtime_ns == tracked, "the restamp re-tracked instead of reusing the path"
        assert proof.project() == before and not ui.app()["dirty"]
        r5.capture(ui, STALE)
        return {"offered": [t for t in offered if t.startswith("viewer_")], "restamped": True,
                "reused_path": True, "os_input": False}
    finally:
        ed.quit()


STEPS = {EDIT: edit, ANALYSE: analyse, MULTI: multi, COMPARE: compare, BADGE: badge, RELOAD: hot_reload,
         STALE: stale_restamp}
