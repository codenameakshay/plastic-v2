"""Drive U2-CHAT history through run.py's leased background editor."""

import json
from functools import partial

import r5_gui_steps as r5
from gui3_steps import control
from u2_chat_panel import ask, mailbox, start

STEP = "u2-chat-history"


def history(proof):
    ui, folder = start(proof)
    click = partial(control, ui)

    def type_text(text):
        mailbox(ui, "draft", text=text)

    click("toggle_chat")
    click("chat_history")
    ui.wait(lambda: "chat_history_empty" in ui.targets())
    assert "chat_history_open_0" not in ui.targets()
    assert not (folder / "chat").exists()
    click("chat_history_back")
    ask(ui, "Trim the opening")
    ui.wait(lambda: "chat_assistant" in ui.targets() and "chat_send" in ui.targets())
    click("chat_close")
    ui.wait(lambda: "chat_example_0" in ui.targets() and "chat_assistant" not in ui.targets())
    ask(ui, "Add credits")
    ui.wait(lambda: "chat_assistant" in ui.targets() and "chat_send" in ui.targets())
    click("chat_history")
    ui.wait(lambda: "chat_history_open_1" in ui.targets())
    type_text("OPENING")
    ui.wait(lambda: "chat_history_open_0" in ui.targets() and "chat_history_open_1" not in ui.targets())
    click("chat_history_open_0")
    ui.wait(lambda: "chat_assistant" in ui.targets() and "chat_input" in ui.targets())
    click("chat_copy_0")
    assert json.loads((folder / "proof-chat-copy.json").read_text()) == "Trim the opening"
    r5.capture(ui, "reopened-conversation")
    click("chat_history")
    type_text("OPENING")
    ui.wait(lambda: "chat_history_rename_0" in ui.targets() and "chat_history_rename_1" not in ui.targets())
    click("chat_history_rename_0")
    type_text("Opening rhythm")
    click("chat_history_save_name")
    ui.wait(lambda: "chat_history_save_name" not in ui.targets())
    files = list((folder / "chat").glob("*.json"))
    assert len(files) == 2, files
    assert {json.loads(file.read_text())["title"] for file in files} == {"Opening rhythm", "Add credits"}
    click("chat_history_back")
    (folder / "chat-proof-expect-resume").touch()
    args = folder / "chat-proof-args"
    args.unlink()
    ask(ui, "Try a shorter version")
    ui.wait(lambda: args.exists() and "chat_send" in ui.targets())
    assert b"--resume\0fake-session\0" in args.read_bytes()
    click("chat_history")
    type_text("RHythm")
    ui.wait(lambda: "chat_history_delete_0" in ui.targets() and "chat_history_delete_1" not in ui.targets())
    click("chat_history_delete_0")
    ui.wait(lambda: "chat_history_confirm_delete" in ui.targets())
    click("chat_history_delete_0")
    assert len(list((folder / "chat").glob("*.json"))) == 2
    click("chat_history_cancel_delete")
    ui.wait(lambda: "chat_history_confirm_delete" not in ui.targets())
    assert len(list((folder / "chat").glob("*.json"))) == 2
    click("chat_history_delete_0")
    click("chat_history_confirm_delete")
    ui.wait(lambda: "chat_example_0" in ui.targets() and "chat_assistant" not in ui.targets())
    survivors = [json.loads(file.read_text())["title"] for file in (folder / "chat").glob("*.json")]
    assert survivors == ["Add credits"], survivors
    r5.capture(ui, "conversation-deleted")
    r5.close(ui)
    return {"empty_history": True, "closed": True, "reopened_session": "fake-session",
            "renamed_open": "Opening rhythm", "cancel_preserved_chat": True, "survivors": survivors}
