"""Send input only to a background editor through a private inherited socket."""
import json
import socket
import subprocess
import time


class InputSocket:
    def launch(self, argv, *, env, **kwargs):
        parent, child = socket.socketpair()
        parent.settimeout(15)
        self.socket = parent
        try:
            with child:
                self.responses = parent.makefile("rb")
                env = dict(env, PLASTIC_PROOF_INPUT_FD=str(child.fileno()))
                return subprocess.Popen([*argv, "--no-activate"], env=env,
                                        pass_fds=(child.fileno(),), **kwargs)
        except BaseException:
            self.close()
            raise

    def close(self):
        if hasattr(self, "responses"):
            self.responses.close()
        self.socket.close()

    def event(self, event, **data):
        self.socket.sendall(json.dumps(dict(data, event=event)).encode() + b"\n")
        response = self.responses.readline()
        if not response:
            raise RuntimeError("editor closed its input socket")
        if error := json.loads(response):
            raise RuntimeError(f"editor refused {event}: {error}")

    def drive(self, action, *args):
        mods = {mod: mod in args for mod in ("cmd", "shift", "alt", "ctrl")}

        def mouse(event, x, y, **data):
            self.event(event, x=float(x), y=float(y), **mods, **data)
            time.sleep(0.04)

        if action in ("click", "right-click", "dblclick", "move", "drag", "drag-hold", "scroll", "release"):
            x, y = map(float, args[:2])
            if action == "release":
                mouse("up", x, y)
                return
            mouse("move", x, y)
            if action == "move":
                return
            if action == "right-click":
                mouse("right-down", x, y)
                mouse("right-up", x, y)
                return
            if action == "scroll":
                # The old HID path applied macOS natural-scroll inversion.
                # A local AppKit event skips that path; positive still scrolls forward.
                mouse("scroll", x, y, delta=-float(args[2]))
                return
            time.sleep(0.08)
            mouse("down", x, y)
            if action in ("drag", "drag-hold"):
                x2, y2 = map(float, args[2:4])
                for i in range(1, 13):
                    mouse("drag", x + (x2 - x) * i / 12, y + (y2 - y) * i / 12)
                if action == "drag":
                    mouse("up", x2, y2)
            else:
                mouse("up", x, y)
                if action == "dblclick":
                    mouse("down", x, y, clicks=2)
                    mouse("up", x, y, clicks=2)
        elif action == "key":
            key = {"delete": "backspace", "return": "enter"}.get(args[0], args[0])
            text = key if len(key) == 1 and not (mods["cmd"] or mods["alt"] or mods["ctrl"]) else None
            if key == "space":
                text = " "
            self.event("key", key=key, text=text, **mods)
        elif action == "text":
            for char in args[0]:
                key = {" ": "space", "\n": "enter"}.get(char, char.lower())
                self.event("key", key=key, text=None if char == "\n" else char,
                           shift=char == "\n" or char.isupper())
                time.sleep(0.06)
        elif action == "resize":
            self.event("resize", width=float(args[0]), height=float(args[1]))
            time.sleep(0.25)
        else:
            raise ValueError(f"unknown proof input action: {action}")
