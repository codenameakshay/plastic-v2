"""Capture-only startup recovery checks, using only a scratch project."""

import json
import signal

import gui3_steps
import r5_gui_steps as r5
import u3_media_timeline as u3
from ui_steps import UI


def boot(proof):
    return UI(proof, proof.Editor())


def crash(ui, draft):
    assert draft.is_file(), "dirty editing did not persist a recovery draft"
    assert json.loads(draft.read_bytes())["project"] != ui.project()
    proc = ui.ed.proc
    with ui.proof.stable_desktop(ui.proof.DRIVE, "crash own proof editor", proc.pid):
        assert proc.signal_group(signal.SIGKILL)
        assert proc.wait(timeout=5) == -signal.SIGKILL
    assert draft.is_file(), "a crash lost the draft"


def recover(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "recovery.mp4"
    r5.fixture(proof, source)
    ui = u3.owned_clip(proof, source)
    draft = bundle / ".plastic/editor-recovery.json"
    before = ui.project()
    for choice in ("review", "discard", "save"):
        r5.action(ui, "add_title")
        ui.wait(lambda: ui.app()["dirty"] and draft.is_file())
        expected = json.loads(draft.read_bytes())["project"]
        assert ui.project() == before
        crash(ui, draft)
        ui = boot(proof)
        ui.wait(lambda: "recovery_review" in ui.targets())
        assert ui.project() == before and not ui.app()["dirty"]
        r5.capture(ui, f"recovery-before-{choice}")
        if choice == "discard":
            untouched = draft.read_bytes()
            early = ui.proof.command("editor_action", action="activate_control", control="recovery_discard_confirm")
            assert early["command_error"] and draft.read_bytes() == untouched
            gui3_steps.control(ui, "recovery_discard")
            ui.wait(lambda: "recovery_discard_cancel" in ui.targets())
            assert draft.read_bytes() == untouched and ui.project() == before
            gui3_steps.control(ui, "recovery_discard_cancel")
            ui.wait(lambda: "recovery_review" in ui.targets())
            assert draft.read_bytes() == untouched
            gui3_steps.control(ui, "recovery_discard")
            gui3_steps.control(ui, "recovery_discard_confirm")
        else:
            gui3_steps.control(ui, f"recovery_{choice}")
        ui.wait(lambda: "recovery_review" not in ui.targets())
        if choice == "review":
            assert ui.app()["dirty"]
            assert ui.project() == before
            r5.action(ui, "undo")
            ui.wait(lambda: not ui.app()["dirty"] and not draft.exists())
            assert ui.project() == before
        elif choice == "discard":
            ui.wait(lambda: not ui.app()["dirty"] and not draft.exists())
            assert ui.project() == before
        else:
            ui.wait(lambda: ui.project() == expected and not ui.app()["dirty"] and not draft.exists())
    r5.close(ui)
    return {"survived_sigkill": True, "review_can_undo": True, "discard_kept_saved_project": True,
            "save_committed_recovered_snapshot": True}


def missing(proof):
    bundle = proof.OUT / proof.PROJECT_NAME
    bundle.mkdir()
    source = bundle / "missing.mp4"
    r5.fixture(proof, source)
    ui = u3.owned_clip(proof, source)
    kept = bundle / "available.mp4"
    r5.fixture(proof, kept)
    r5.cli(ui, "media", "add", bundle, kept, "--id", "available")
    ui.wait(lambda: "available" in ui.project()["media"])
    before = ui.project()
    r5.close(ui)
    original = bundle / "not-yet-relinked.mp4"
    source.rename(original)
    ui = boot(proof)
    ui.wait(lambda: "missing_go_back" in ui.targets())
    # Go back closes this window before its mailbox can publish an acknowledgement.
    with proof.stable_desktop(proof.DRIVE, "go back from missing-media opening", ui.ed.proc.pid):
        inbox = bundle / ".plastic/command.json"
        assert not inbox.exists()
        pending = inbox.with_suffix(".back")
        pending.write_text(json.dumps({"id": (ui.app()["last_command"] or 0) + 1, "pid": ui.ed.proc.pid,
                                       "cmd": "editor_action", "action": "activate_control", "control": "missing_go_back"}))
        pending.replace(inbox)
        ui.wait(ui.ed.proc.exited)
        assert ui.ed.proc.wait(timeout=5) == 0 and not inbox.exists()
    assert ui.project() == before

    ui = boot(proof)
    ui.wait(lambda: "missing_open_anyway" in ui.targets())
    r5.capture(ui, "missing-media-gate")
    assert ui.project() == before
    gui3_steps.control(ui, "missing_open_anyway")
    ui.wait(lambda: "missing_open_anyway" not in ui.targets())
    assert ui.project() == before
    r5.close(ui)

    ui = boot(proof)
    gui3_steps.control(ui, "missing_remove_open")
    ui.wait(lambda: set(ui.project()["media"]) == {"available"})
    after = ui.project()
    assert [track["id"] for track in after["tracks"]] == [track["id"] for track in before["tracks"]]
    assert not any(track["items"] for track in after["tracks"])
    assert after["media"]["available"] == before["media"]["available"]
    assert original.is_file() and kept.is_file() and not ui.app()["dirty"]
    r5.action(ui, "undo")
    assert r5.save(ui) == before
    r5.action(ui, "redo")
    assert r5.save(ui) == after
    r5.close(ui)
    return {"open_anyway_kept_project": True, "removed_only_missing_items": True, "undo_redo_saved": True}


CASES = {"w2-recover-draft": recover, "w2-open-missing-media": missing}
