"""Exercise queue routing and message disclosure with the local fake agent."""

import json

import gui3_steps as gui
import r5_gui_steps as r5
from ui_steps import UI


def mailbox(ui, action, **fields):
    state = ui.proof.command("proof_chat", action=action, **fields)
    assert state["command_error"] is None, state["command_error"]
    return state


def ask(ui, prompt, *, queued=False):
    mailbox(ui, "draft", text=prompt)
    gui.control(ui, "chat_queue_send" if queued else "chat_send")


def scroll_to(ui, control):
    for fraction in (0, .25, .5, .75, 1):
        if control in ui.targets():
            return
        mailbox(ui, "scroll", fraction=fraction)
    assert control in ui.targets(), f"{control} never appeared in the transcript"


def start(proof, *, args_only=True, compact=False, dashboard_preset=None):
    source = proof.OUT / "source.mp4"
    r5.fixture(proof, source)
    proof.run(proof.BIN / "plastic", "new", source, "-o", proof.OUT / proof.PROJECT_NAME)
    ui = UI(proof, proof.Editor(compact=compact, dashboard_preset=dashboard_preset))
    folder = proof.OUT / proof.PROJECT_NAME / ".plastic"
    (folder / "chat-proof-preset").touch()
    (folder / ("chat-proof-args-only" if args_only else "chat-proof-wait")).touch()
    return ui, folder


def queue(proof):
    ui, folder = start(proof, args_only=False)
    gui.control(ui, "toggle_chat")
    ask(ui, "First turn stays busy")
    ui.wait(lambda: "chat_stop" in ui.targets() and "chat_assistant" in ui.targets())
    for text in ("First queued", "Withdraw this"):
        ask(ui, text, queued=True)
    ui.wait(lambda: "chat_steer_1" in ui.targets())
    assert json.loads((folder / "chat-proof-prompt").read_text())["message"]["content"][0]["text"] == "First turn stays busy"
    gui.control(ui, "chat_withdraw_1")
    ui.wait(lambda: "chat_steer_1" not in ui.targets())
    ask(ui, "Steer this", queued=True)
    ui.wait(lambda: "chat_steer_1" in ui.targets())
    (folder / "chat-proof-args-only").touch()
    (folder / "chat-proof-expect-resume").touch()
    r5.capture(ui, "queued-controls")
    gui.control(ui, "chat_steer_1")

    expected = ["First turn stays busy", "Steer this", "First queued"]

    def completed():
        files = list((folder / "chat").glob("*.json"))
        if len(files) != 1:
            return False
        rows = json.loads(files[0].read_text())["rows"]
        return (len([row for row in rows if row[0] == "assistant"]) == 3
                and [row[1] for row in rows if row[0] == "user"] == expected
                and [row for row in rows if row == ["note", "Stopped"]]
                and "chat_send" in ui.targets() and "chat_steer_0" not in ui.targets())

    ui.wait(completed)
    assert b"--resume\0fake-session\0" in (folder / "chat-proof-args").read_bytes()
    r5.close(ui)
    return {"submitted": expected, "withdrawn": "Withdraw this"}


def messages(proof):
    ui, folder = start(proof)
    gui.control(ui, "toggle_chat")
    message = "\n".join(f"Line {n:02}: the quiet opening needs a little more pace" for n in range(14))
    ask(ui, message)
    ui.wait(lambda: "chat_assistant" in ui.targets() and "chat_send" in ui.targets())
    mailbox(ui, "scroll", fraction=0)
    collapsed = ui.geometry()["chat_scroll"][1]
    gui.control(ui, "chat_copy_0")
    assert json.loads((folder / "proof-chat-copy.json").read_text()) == message
    gui.control(ui, "chat_expand_0")
    full = ui.wait(lambda: total if (total := ui.geometry()["chat_scroll"][1]) > collapsed + 40 else None)
    r5.capture(ui, "expanded-message")
    scroll_to(ui, "chat_expand_0")
    gui.control(ui, "chat_expand_0")
    ui.wait(lambda: abs(ui.geometry()["chat_scroll"][1] - collapsed) < 2)
    latest_if_scrolled(ui)
    gui.control(ui, "chat_copy_1")
    assert json.loads((folder / "proof-chat-copy.json").read_text()) == "I will move the title."
    r5.close(ui)
    return {"collapsed_scroll_extent": collapsed, "expanded_scroll_extent": full,
            "full_user_and_reply_text_reached_isolated_clipboard": True}


def hierarchy(proof):
    ui, folder = start(proof, args_only=False)
    r5.action(ui, "add_title")
    r5.save(ui)
    title = next(item for track in ui.project()["tracks"] for item in track["items"] if item["type"] == "text")
    (folder / "chat-proof-ops.json").write_text(json.dumps([
        {"op": "move", "item": title["id"], "start": title["start"] + 705600000}
    ]))
    (folder / "chat-proof-tool-result").touch()
    gui.control(ui, "toggle_chat")
    ask(ui, "Move the title")
    ui.wait(lambda: "chat_body_0" in ui.targets() and "chat_body_1" in ui.targets())
    user, assistant = (ui.targets()[f"chat_body_{n}"] for n in (0, 1))
    assert user[0] > assistant[0] + 10, (user, assistant)
    r5.capture(ui, "chat-hierarchy")
    (folder / "chat-proof-wait").unlink()
    ui.wait(lambda: "chat_undo" in ui.targets() and "chat_tool" in ui.targets())
    assert ui.item(title["id"])["start"] == title["start"] + 705600000
    assert "chat_command_2_0" not in ui.targets() and "chat_result_2_0" not in ui.targets()
    scroll_to(ui, "chat_tool_2")
    gui.control(ui, "chat_tool_2")
    latest_if_scrolled(ui)
    ui.wait(lambda: "chat_command_2_0" in ui.targets() and "chat_result_2_0" in ui.targets())
    r5.capture(ui, "chat-tool-result")
    scroll_to(ui, "chat_tool_2")
    gui.control(ui, "chat_tool_2")
    ui.wait(lambda: "chat_command_2_0" not in ui.targets() and "chat_result_2_0" not in ui.targets())
    r5.close(ui)
    return {"user_bubble_center": user, "assistant_center": assistant, "tool_result_shows_only_when_expanded": True}


def latest_if_scrolled(ui):
    offset, total = ui.geometry()["chat_scroll"]
    if total - offset > 2:
        gui.control(ui, "chat_latest")
        ui.wait(lambda: (pos := ui.geometry()["chat_scroll"])[1] - pos[0] <= 2)
    ui.wait(lambda: "chat_latest" not in ui.targets())


def attachments(proof):
    ui, folder = start(proof)
    path = folder.parent / "reference image.png"
    proof.run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i",
              "color=magenta:s=64x48", "-frames:v", "1", "-update", "1", path, timeout=15)
    original = ui.project()
    gui.control(ui, "toggle_chat")
    other = proof.OUT / "outside.png"
    other.write_bytes(path.read_bytes())
    escape = folder.parent / "linked-outside.png"
    escape.symlink_to(other)
    for invalid in (str(other), str(escape), "file:///tmp/reference.png", "https://example.invalid/a.png",
                    str(folder), path.name):
        rejected = proof.command("proof_chat", action="attach", path=invalid)
        assert rejected["command_error"], invalid
    assert "chat_draft_file_0_thumbnail" not in ui.targets()
    mailbox(ui, "attach", path=str(path))
    mailbox(ui, "attach", path=str(path))
    ui.wait(lambda: "chat_draft_file_0_thumbnail" in ui.targets())
    assert "chat_draft_file_1_thumbnail" not in ui.targets()
    gui.control(ui, "chat_draft_file_0_thumbnail")
    ui.wait(lambda: "chat_draft_file_0_preview" in ui.targets())
    def preview_pixel():
        x, y = ui.targets()["chat_draft_file_0_preview"]
        pixel = r5.capture(ui, "chat-attachment-preview").rgb(x, y)
        red, green, blue = pixel
        return pixel if min(red, blue) > 200 and min(red, blue) - green > 140 else None

    assert ui.wait(preview_pixel)
    gui.control(ui, "chat_draft_file_0_reveal")
    assert json.loads((folder / "proof-chat-reveal.json").read_text()) == str(path)
    gui.control(ui, "chat_draft_file_0_thumbnail")
    ui.wait(lambda: "chat_draft_file_0_preview" not in ui.targets())
    ask(ui, "Use this reference")
    ui.wait(lambda: "chat_assistant" in ui.targets() and "chat_send" in ui.targets())
    request = json.loads((folder / "chat-proof-prompt").read_text())
    text = request["message"]["content"][0]["text"]
    assert text.count(str(path)) == 1, text
    (folder / "proof-chat-reveal.json").unlink()
    ask(ui, f"Follow these [outside](<{escape}>) and [local](<{path}>) references")
    ui.wait(lambda: "chat_send" in ui.targets() and "chat_copy_4" in ui.targets())
    scroll_to(ui, "chat_link_3_1_reveal")
    assert {"chat_link_3_0_reveal", "chat_link_3_0_thumbnail"}.isdisjoint(ui.targets())
    gui.control(ui, "chat_link_3_1_reveal")
    assert json.loads((folder / "proof-chat-reveal.json").read_text()) == str(path)
    assert ui.project() == original and not ui.app()["dirty"]
    r5.close(ui)
    return {"file_reached_provider": path.name, "project_unchanged": True, "isolated_reveal": str(path)}


def preset(proof):
    ui, folder = start(proof)
    gui.control(ui, "toggle_chat")
    gui.control(ui, "chat_example_0")
    expected = "Find long pauses in this cut"
    ui.wait(lambda: ui.geometry()["chat_draft_len"] == len(expected))
    assert not (folder / "chat-proof-prompt").exists()
    r5.capture(ui, "chat-preset-draft")
    gui.control(ui, "chat_send")
    ui.wait(lambda: (folder / "chat-proof-prompt").is_file()
            and {"chat_assistant", "chat_send"} <= ui.targets().keys())
    text = json.loads((folder / "chat-proof-prompt").read_text())["message"]["content"][0]["text"]
    assert text == expected, text
    r5.close(ui)
    return {"submitted_example": expected}


def compact(proof):
    ui, _ = start(proof, compact=True)
    before = ui.wait(lambda: ui.geometry()["picture"])
    frame = ui.app()["frame"]
    assert ui.geometry()["viewport"][0] <= 850, ui.geometry()
    assert ui.geometry()["drawer_x"] is None
    gui.control(ui, "toggle_chat")
    ui.wait(lambda: "chat_input" in ui.targets())
    geometry = ui.geometry()
    drawer = geometry["drawer_x"]
    x, y, w, h = geometry["picture"]
    assert drawer and 0 < x < x + w < drawer[0] and 0 < y < y + h < geometry["viewport"][1]
    assert h >= 170 and abs(w / h - 16 / 9) < .01 and before[2] >= w * 1.15
    assert drawer[0] < ui.targets()["chat_input"][0] < drawer[1]
    assert "timeline_resize" in ui.targets() and ui.app()["frame"] == frame
    r5.capture(ui, "compact-chat-drawer")
    gui.control(ui, "toggle_chat")
    ui.wait(lambda: ui.geometry()["drawer_x"] is None and "chat_input" not in ui.targets())
    ui.wait(lambda: ui.geometry()["picture"] == before)
    assert ui.app()["frame"] == frame
    r5.close(ui)
    return {"drawer_bounds": drawer, "open_picture": [x, y, w, h], "restored_picture": before, "frame": frame}


def dashboard_draft(proof):
    ui, folder = start(proof, dashboard_preset="product-demo")
    expected = "Make a product demo that shows the problem and how the product solves it. The product is"
    ui.wait(lambda: ui.geometry()["chat_draft_len"] == len(expected) + 1)
    assert not (folder / "chat-proof-prompt").exists()
    r5.capture(ui, "dashboard-draft-in-editor")
    gui.control(ui, "chat_send")
    ui.wait(lambda: (folder / "chat-proof-prompt").is_file()
            and {"chat_assistant", "chat_send"} <= ui.targets().keys())
    request = json.loads((folder / "chat-proof-prompt").read_text())
    assert request["message"]["content"][0]["text"] == expected
    r5.close(ui)
    return {"opened_with_draft": expected, "did_not_auto_send": True}


CASES = {
    "u2-chat-queue": queue,
    "u2-chat-expand": messages,
    "u2-chat-hierarchy": hierarchy,
    "u2-chat-attachments": attachments,
    "u2-chat-preset": preset,
    "u2-chat-compact": compact,
    "u2-chat-dashboard-draft": dashboard_draft,
}
