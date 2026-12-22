#!/usr/bin/env python3
"""Drives the background Plastic window and checks every edit in the saved project.

Usage: python3 tools/gui-proof/run.py [fresh_out_dir] [--only STEP] [--keep-temp]
Named app control and Trash cases run without synthetic input.
Set PLASTIC_GUI_CAPTURE_ONLY=1 to reject any other case.
Needs: a release build (cargo build --release -p plastic-cli -p plastic-preview), ffmpeg, swiftc, and Screen
Recording permission for window-id captures. Does not need Accessibility permission.
Writes a screenshot per step and report.json; exits 1 if any step's check fails.
"""
import argparse, atexit, fcntl, hashlib, json, os, pathlib, re, select, shutil, signal, subprocess, sys, tempfile, time, traceback
from contextlib import closing, contextmanager
from importlib import import_module
from input_socket import InputSocket
from critical_gui_steps import TRASH_FAILURE, TRASH_RECOVERY, focus_request, trash_failure, trash_recovery
import gui2_project_copy
import gui3_steps
import n3_windows_test
import open_rows_grade
import open_rows_text
import open_rows_zoom
import r4_live_steps
import r5_gui_steps
import r16_curves_steps
import r16_export_steps
import r16_playback_steps
import u1_inspector_actions
import u2_chat_history
import u2_chat_panel
import u3_media_timeline
import w2_audio
import w2_library
import w2_recovery
import w3_menus
import ui_steps
import bf18_export_steps
import w1_inspector
import bf13_seek_scrub
import bf17_rate_steps
import bf19_stabilize
import bf21_stale_editor
import editor_exit_log
import bf22_stabilize_ui
import fx_inspector_ui

ui_steps.case("r16-curves-editing")(r16_curves_steps.curves)
ui_steps.case("r16-compact-export-accessibility")(r16_export_steps.compact_export_controls_are_focusable_and_reachable)
for name, check in bf18_export_steps.CASES.items():
    ui_steps.case(name)(check)

ROOT = pathlib.Path(__file__).resolve().parents[2]
NOW_REFERENCE = "reference-now.png"


def format_id(name):
    prefix = f"export const {name} = "
    for line in (ROOT / "tools/format-ids.mjs").read_text().splitlines():
        if line.startswith(prefix):
            return json.loads(line[len(prefix):].removesuffix(";"))
    raise RuntimeError(f"missing {name} in tools/format-ids.mjs")


BIN = pathlib.Path(os.environ.get("PLASTIC_PROOF_BIN_DIR", ROOT / "target" / "release"))
PROOF_DIR = ROOT / ".local/proofs/ui-8"
OUT = None
OUTPUT_READY = False
AT = 4.0
LEGACY_STEPS = 90
REAL_PROJECT_STEPS = {
    "fit-overview", "drawer-library-frame", "drawer-inspector-frame", "drawer-chat-frame",
    "waveforms-drawn", "track-header-targets",
}
UI_STEPS = REAL_PROJECT_STEPS | {
    "trim-draft", "split-draft", "shader-controls-and-slider", "shader-preset-browser",
    "export-failure-in-popover", "numeric-escape-reverts",
    "chat-model-selection", "chat-skills-toggle",
}
EXPECTED_STEPS = LEGACY_STEPS + len(UI_STEPS)
PROJECT_NAME = "p.plastic"
ACTIVATIONS = None
EDITOR_PIDS = set()
ONLY = None
CAPTURE_ONLY = False
CHAT_STEPS = u2_chat_panel.CASES | {u2_chat_history.STEP: u2_chat_history.history}
W2_STEPS = w2_audio.CASES | w2_library.CASES | w2_recovery.CASES
OPEN_ROW_STEPS = {
    open_rows_grade.STEP: open_rows_grade.run,
    open_rows_text.STEP: open_rows_text.exercise,
    open_rows_zoom.STEP: open_rows_zoom.exercise,
}
OPEN_ROW_SOCKET_STEPS = OPEN_ROW_STEPS.keys()
R17_STEPS = {
    "r17-long-edit-playback": "r17_playback_steps",
    "r17-analysis-recovery": "r17_analysis_steps",
    "r17-transcript-editing": "r17_transcript_steps",
}
BF18_STEPS = bf18_export_steps.NAMES | {"bf18-gif-trim-strip"}
R5_EXPORT_OVERRIDE = "r5-export-diary-failure"
R18_STEPS = {
    "r18-resizable-panels": "r18_panels",
    "r18-transcript-search": "r18_transcript",
    "r18-whisper-setup": "r18_whisper",
}
PRO_STEPS = {
    "pro-transport": "pro_transport",
    "pro-tools": "pro_tools",
    "pro-meters": "pro_meters",
    "pro-workspace": "pro_workspace",
    "pro-viewer": "pro_viewer",
    "pro-timeline": "pro_timeline",
    "pro-deliver": "pro_deliver",
    "pro-source": "pro_source",
}
ROUND_UI_STEPS = R17_STEPS | R18_STEPS | PRO_STEPS
IDLE_WORKFLOW_STEPS = r4_live_steps.NAMES | r5_gui_steps.NAMES | gui3_steps.NAMES | u1_inspector_actions.CASES.keys() | CHAT_STEPS.keys() | w1_inspector.CASES.keys() | u3_media_timeline.CASES.keys() | W2_STEPS.keys() | w3_menus.CASES.keys() | {
    gui2_project_copy.STEP, n3_windows_test.STEP, r16_playback_steps.STEP, *bf17_rate_steps.STEPS,
    "project-create-open", "app-focus-request",
} | OPEN_ROW_STEPS.keys() | ROUND_UI_STEPS.keys() | BF18_STEPS
CAPTURE_ONLY_STEPS = (IDLE_WORKFLOW_STEPS - u1_inspector_actions.SOCKET_STEPS - OPEN_ROW_SOCKET_STEPS
                      - ROUND_UI_STEPS.keys() - BF18_STEPS - {r16_playback_steps.STEP, R5_EXPORT_OVERRIDE}
                      - bf17_rate_steps.STEPS) | {
    "app-context-and-seek", "app-play-and-pause", "app-screenshot", TRASH_FAILURE, TRASH_RECOVERY,
    bf19_stabilize.STEP, bf21_stale_editor.STEP, editor_exit_log.STEP, *bf22_stabilize_ui.STEPS, *fx_inspector_ui.STEPS,
}


def run(*args, **kw):
    r = subprocess.run([str(a) for a in args], capture_output=True, text=True, **kw)
    if r.returncode != 0:
        raise RuntimeError(f"{args[0]} {args[1] if len(args) > 1 else ''} failed: {r.stderr.strip()}")
    return r.stdout


def now_reference(references):
    """Prefer the neutral fixture name, retaining the historical capture as fallback."""
    neutral = references / NOW_REFERENCE
    if neutral.is_file():
        return neutral
    legacy = references / format_id("LEGACY_GUI_REFERENCE")
    return legacy if legacy.is_file() else neutral


def desktop(driver):
    pid, x, y, started, hid_sampled_at, idle = run(driver, "desktop", 0).split()
    return {"frontmost_pid": int(pid), "cursor": [float(x), float(y)],
            "uptime": float(started), "hid_sampled_at": float(hid_sampled_at), "hid_idle_seconds": float(idle)}


@contextmanager
def watch_activations(driver, path):
    global ACTIVATIONS
    with path.open("w") as out:
        proc = subprocess.Popen([driver, "watch", "0"], stdin=subprocess.PIPE, stdout=out)
        try:
            wait_for(lambda: path.read_text().startswith("ready\n"), seconds=5)
            ACTIVATIONS = (proc, path)
            yield
        finally:
            ACTIVATIONS = None
            EDITOR_PIDS.clear()
            proc.stdin.close()
            try:
                proc.wait(timeout=2)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


def assert_desktop(driver, where, editor_pid=None):
    observed = desktop(driver)
    pids = EDITOR_PIDS | ({editor_pid} if editor_pid else set())
    if observed["frontmost_pid"] in pids:
        raise RuntimeError(f"Plastic is frontmost {where}: pid {observed['frontmost_pid']}")
    if ACTIVATIONS:
        proc, path = ACTIVATIONS
        if proc.poll() is not None:
            raise RuntimeError(f"activation watcher exited {where}: {proc.returncode}")
        # Notifications also catch Plastic briefly activating between samples.
        activated = set(path.read_text().splitlines()) & {str(pid) for pid in pids}
        if activated:
            raise RuntimeError(f"Plastic activated {where}: pid {', '.join(sorted(activated))}")
    return observed


@contextmanager
def stable_desktop(driver, where, editor_pid=None):
    workflow = ONLY in IDLE_WORKFLOW_STEPS
    if workflow:
        require_workflow_idle()
    before = assert_desktop(driver, f"before {where}", editor_pid)
    result = {"before": before}
    try:
        yield result
    finally:
        after = result["after"] = assert_desktop(driver, f"after {where}", editor_pid)
        if after["frontmost_pid"] != before["frontmost_pid"]:
            change = result["foreground_change"] = [before["frontmost_pid"], after["frontmost_pid"]]
            print(f"INFO {where}: foreground changed between other apps ({change[0]} → {change[1]})", flush=True)
        elapsed = after["hid_sampled_at"] - before["uptime"]
        if after["hid_idle_seconds"] < elapsed:
            result["cursor_check"] = "user active; cursor check skipped"
        elif before["cursor"] != after["cursor"]:
            raise RuntimeError(f"cursor moved without user HID input after {where}: "
                               f"{before['cursor']} → {after['cursor']}, HID idle {after['hid_idle_seconds']:.4f}s "
                               f"over {elapsed:.4f}s")
        else:
            result["cursor_check"] = "unchanged"
        if workflow:
            require_workflow_idle()


def prepare_output_dir(path):
    out = pathlib.Path(path).resolve()
    temp_root = pathlib.Path(tempfile.gettempdir()).resolve()
    proof_root = PROOF_DIR.resolve()
    if not ((out.is_relative_to(temp_root) and out != temp_root)
            or (out.is_relative_to(proof_root) and out != proof_root)):
        raise RuntimeError("GUI proof output must be a dedicated directory under system temp or .local/proofs/ui-8")
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise RuntimeError("use a fresh, empty proof output directory; existing files are never removed or overwritten")
    return out


def min_free_gib():
    """Free-space floor for a GUI proof run, from PLASTIC_GUI_MIN_FREE_GIB (default 30; see parity/DECISIONS.md)."""
    raw = os.environ.get("PLASTIC_GUI_MIN_FREE_GIB", "30")
    try:
        value = float(raw)
    except ValueError:
        raise RuntimeError(f"PLASTIC_GUI_MIN_FREE_GIB must be a number of GiB, got {raw!r}") from None
    if not 0 < value < 10_000:
        raise RuntimeError(f"PLASTIC_GUI_MIN_FREE_GIB must be between 0 and 10000 GiB, got {raw!r}")
    return value


def require_free_space(path):
    floor = max(60, min_free_gib()) if ONLY in ROUND_UI_STEPS or ONLY in BF18_STEPS else min_free_gib()
    if (free := shutil.disk_usage(path).free) < floor * 1024**3:
        raise RuntimeError(f"GUI proof needs {floor:g} GiB free; {free / 1024**3:.1f} GiB remain")


def require_hid_idle(env):
    # Invisible mode: the proof editor sits below the desktop picture and never takes
    # focus, so the owner may keep working while it runs (owner decision 2026-11-24).
    if os.environ.get("PLASTIC_GUI_INVISIBLE") == "1":
        return
    raw = env.get("PLASTIC_GUI_MIN_IDLE_SECONDS")
    if raw is None:
        return
    try:
        minimum = int(raw)
    except ValueError:
        minimum = 0
    if minimum <= 0:
        raise RuntimeError("PLASTIC_GUI_MIN_IDLE_SECONDS must be a positive integer")
    sample = run("/usr/sbin/ioreg", "-r", "-c", "IOHIDSystem", "-d", "1")
    match = re.search(r'^\s*"HIDIdleTime"\s*=\s*([0-9]+)[ \t]*$', sample, re.MULTILINE)
    if not match:
        raise RuntimeError("cannot read HID idle time")
    if int(match[1]) < minimum * 10**9:
        raise RuntimeError(f"GUI proof needs {minimum} seconds of HID idle time")


def require_invisible_bf18():
    if ONLY in BF18_STEPS and os.environ.get("PLASTIC_GUI_INVISIBLE") != "1":
        raise RuntimeError("BF18 GUI proof requires PLASTIC_GUI_INVISIBLE=1")


def require_workflow_idle():
    if (ROOT / ".local/quiet.flag").exists() or (
        ROOT.parent.name == ".worktrees" and (ROOT.parent.parent / ".local/quiet.flag").exists()
    ):
        raise RuntimeError("quiet mode is active")
    require_hid_idle({"PLASTIC_GUI_MIN_IDLE_SECONDS": "600"})


def code_cache_env(path):
    env = os.environ.copy()
    env["PLASTIC_CODE_CACHE"] = str(pathlib.Path(path).resolve())
    return env


def project():
    return json.loads((OUT / PROJECT_NAME / "project.json").read_text()).get("project")


def app():
    return json.loads((OUT / PROJECT_NAME / ".plastic" / "app.json").read_text())


def wait_for(check, seconds=15):
    end = time.monotonic() + seconds
    next_idle_check = 0
    while time.monotonic() < end:
        if ONLY in IDLE_WORKFLOW_STEPS and time.monotonic() >= next_idle_check:
            require_workflow_idle()
            next_idle_check = time.monotonic() + 0.5
        try:
            value = check()
            if value:
                return value
        except (OSError, ValueError, KeyError):
            pass
        time.sleep(0.05)
    raise AssertionError("timed out waiting for editor state")


def wait_for_waveform(cache):
    def ready():
        for path in cache.glob("*.peaks.json"):
            try:
                bins, peaks = json.loads(path.read_text())
                if isinstance(bins, int) and bins > 0 and peaks and 0 < max(peaks) <= 1:
                    return path
            except (OSError, ValueError, TypeError):
                continue
        return None

    return wait_for(ready)


COMMAND_ID = 0


def command(cmd, *, wait_for_render=True, **args):
    with stable_desktop(DRIVE, f"command {cmd}", app()["pid"]):
        return send_command(cmd, wait_for_render=wait_for_render, **args)


def send_command(cmd, *, wait_for_render=True, **args):
    global COMMAND_ID
    COMMAND_ID = max(COMMAND_ID + 1, int(app().get("last_command") or 0) + 1)
    path = OUT / PROJECT_NAME / ".plastic" / "command.json"
    pending = path.with_suffix(".tmp")
    pending.write_text(json.dumps({"id": COMMAND_ID, "pid": app()["pid"], "cmd": cmd, **args}))
    os.replace(pending, path)
    # The acknowledgement can be published before the window redraws; clicks aimed at the old layout get lost.
    wait_for(lambda: (state := app())["last_command"] == COMMAND_ID
             and (not wait_for_render or state["renders"] > state["command_renders"]))
    return app()


def tracks():
    return {t["name"]: t["items"] for t in project()["tracks"]}


EDITOR_GROUPS = {}
STOP_SIGNALS = (signal.SIGINT, signal.SIGTERM)
DEFER_INTERRUPTS = 0
PENDING_INTERRUPT = None
INTERRUPTED = False


@contextmanager
def editor_transition():
    # A Python signal handler can run between Popen and publication of its PID.
    global DEFER_INTERRUPTS
    DEFER_INTERRUPTS += 1
    try:
        yield
    finally:
        DEFER_INTERRUPTS -= 1
        if not DEFER_INTERRUPTS and PENDING_INTERRUPT is not None:
            interrupt_proof(PENDING_INTERRUPT, None)


class EditorProcess:
    def __init__(self, argv, *, env, socket_input=True, **kwargs):
        if "--bench" in argv:
            require_workflow_idle()
        require_hid_idle(env)
        self.input_socket = InputSocket() if socket_input else None
        with editor_transition():
            if self.input_socket:
                env = dict(env, PLASTIC_PROOF_STDIN_LEASE="1")
                self.child = self.input_socket.launch(argv, stdin=subprocess.PIPE, start_new_session=True,
                                                      env=env, **kwargs)
            else:
                self.child = subprocess.Popen(argv, stdin=subprocess.PIPE, start_new_session=True,
                                              env=env, **kwargs)
            self.pid = self.pgid = self.child.pid
            EDITOR_GROUPS[self.pgid] = self
            if socket_input or "--no-activate" in argv:
                EDITOR_PIDS.add(self.pid)

    @property
    def returncode(self):
        return self.child.returncode

    def poll(self):
        if self.returncode is None and self.exited():
            self.stop()
        return self.returncode

    def exited(self):
        # Observe exit without reaping: the leader pins the PGID until we signal its helpers.
        if hasattr(os, "waitid"):
            return os.waitid(os.P_PID, self.pid, os.WEXITED | os.WNOWAIT | os.WNOHANG) is not None
        # Apple's system Python does not expose waitid.
        with closing(select.kqueue()) as kq:
            note = select.kevent(self.pid, filter=select.KQ_FILTER_PROC,
                                 flags=select.KQ_EV_ADD, fflags=select.KQ_NOTE_EXIT)
            try:
                return bool(kq.control([note], 1, 0))
            except ProcessLookupError:
                return True

    def wait(self, timeout):
        wait_for(lambda: self.poll() is not None, seconds=timeout)
        return self.returncode

    def signal_group(self, signum):
        try:
            os.killpg(self.pgid, signum)
        except ProcessLookupError:
            return False
        except PermissionError:
            # Darwin returns EPERM for a group with only an unreaped zombie.
            if not self.exited():
                raise
            return False
        return True

    def stop(self):
        with editor_transition():
            if self.pgid not in EDITOR_GROUPS:
                return
            try:
                if self.signal_group(signal.SIGTERM):
                    time.sleep(0.3)
                    self.signal_group(signal.SIGKILL)
            finally:
                self.child.stdin.close()
                self.child.wait(timeout=5)
                del EDITOR_GROUPS[self.pgid]
                if self.input_socket:
                    self.input_socket.close()


@contextmanager
def reopen_with_cli(at):
    with open_via_cli(OUT / PROJECT_NAME, "project", "open", OUT / PROJECT_NAME, "--at", str(at)) as pid:
        yield pid


@contextmanager
def open_via_cli(project, *command_args, existing_pid=None):
    """Own the preview's group before the CLI can report its PID."""
    if "--focus" in command_args:
        raise ValueError("The GUI proof must not request activation")
    require_free_space(OUT)
    env = code_cache_env(OUT / "code-cache" / "editor")
    if CAPTURE_ONLY:
        env["PLASTIC_PROOF_CAPTURE_ONLY"] = "1"
        env.pop("PLASTIC_PROOF_INPUT_FD", None)
        env.pop("PLASTIC_PROOF_STDIN_LEASE", None)
    require_hid_idle(env)
    with stable_desktop(DRIVE, "CLI editor launch"), (OUT / "project-open.json").open("w+") as output:
        lease = EditorProcess(
            [sys.executable, "-B", ROOT / "tools/gui-proof/app_steps.py",
             BIN / "plastic", *command_args],
            env=env, socket_input=False, stdout=output, stderr=subprocess.STDOUT,
        )

        def reply():
            output.seek(0)
            return json.loads(output.read())

        try:
            result = wait_for(reply, seconds=10)
            assert result["code"] == 0, result
            response = json.loads(result["stdout"])
            if existing_pid is not None:
                assert response.get("already_open") and response["project"] == str(project), response
                yield existing_pid
                return
            pid = response.get("started_pid")
            if pid is None:
                # create --open reports the bundle rather than the child PID.
                state = project / ".plastic" / "app.json"
                pid = wait_for(lambda: json.loads(state.read_text())["pid"], seconds=20)
            assert os.getpgid(pid) == lease.pgid, "CLI did not start an owned preview"
            EDITOR_PIDS.add(pid)
            assert_desktop(DRIVE, "after CLI editor launch", pid)
            yield pid
        finally:
            lease.stop()


def stop_editors():
    error = None
    for editor in list(EDITOR_GROUPS.values()):
        try:
            editor.stop()
        except Exception as exc:
            error = exc
    if error is not None:
        raise error


def interrupt_proof(signum, _frame):
    global PENDING_INTERRUPT, INTERRUPTED
    if INTERRUPTED:
        return
    if DEFER_INTERRUPTS:
        PENDING_INTERRUPT = PENDING_INTERRUPT or signum
        return
    PENDING_INTERRUPT = None
    INTERRUPTED = True
    try:
        stop_editors()
    finally:
        raise SystemExit(128 + signum)


atexit.register(stop_editors)


class Editor:
    def __init__(self, *, compact=False, dashboard_preset=None, startup_timeout=30, executable=None):
        self.capture_only = CAPTURE_ONLY
        require_free_space(OUT)
        cache = OUT / "code-cache" / "editor"
        cache.mkdir(parents=True, exist_ok=True)
        env = code_cache_env(cache)
        env["PATH"] = os.pathsep.join(map(str, (OUT / "chat-bin", BIN, env.get("PATH", os.defpath))))
        if ONLY and ONLY.startswith("bf18-"):
            env["PLASTIC_PROOF_MODERN_EXPORT"] = "1"
        if self.capture_only:
            env["PLASTIC_PROOF_CAPTURE_ONLY"] = "1"
            env["PLASTIC_PROOF_STDIN_LEASE"] = "1"
            env.pop("PLASTIC_PROOF_INPUT_FD", None)
            env.pop("PLASTIC_PROOF_CHAT_FIXTURE", None)
            if ONLY in CHAT_STEPS:
                env["PLASTIC_PROOF_CHAT_FIXTURE"] = "1"
        argv = [executable or BIN / "plastic-preview", OUT / PROJECT_NAME, "--at", str(AT)]
        if self.capture_only:
            argv.append("--no-activate")
        if compact:
            assert self.capture_only
            argv.append("--proof-compact")
        if dashboard_preset is not None:
            assert self.capture_only
            argv.extend(("--dashboard-preset", dashboard_preset))
        with stable_desktop(DRIVE, "editor launch"):
            with (OUT / "editor.log").open("a") as log:
                self.launched_at = time.monotonic()
                self.proc = EditorProcess(argv, socket_input=not self.capture_only,
                                          stdout=subprocess.DEVNULL, stderr=log, env=env)
            self.input = self.proc.input_socket
            wait_for(lambda: app()["pid"] == self.proc.pid and app()["renders"] > 0, seconds=startup_timeout)
            if self.input is not None:
                self.input.event("status")
            self.drive("bounds")

    def drive(self, *args, prime=True):
        if self.capture_only and args[0] not in {"shot", "bounds"}:
            raise RuntimeError(f"capture-only proof cannot send {args[0]}")
        try:
            with stable_desktop(DRIVE, args[0], self.proc.pid):
                if prime and args[0] in {"click", "dblclick", "drag", "drag-hold"}:
                    # Send pointer arrival separately so hover targets can lay out.
                    self.input.drive("move", *args[1:3])
                    self.settle(quiet=0.2, seconds=2)
                    assert_desktop(DRIVE, f"after pointer arrival for {args[0]}", self.proc.pid)
                if args[0] == "shot":
                    return self.capture(args[1])
                if args[0] == "bounds":
                    return run(DRIVE, args[0], self.proc.pid, *args[1:])
                return self.input.drive(*args)
        except (OSError, RuntimeError) as error:
            raise RuntimeError(f"{error} (editor exit status: {self.proc.poll()})") from error

    def capture(self, path):
        try:
            return run(DRIVE, "shot", self.proc.pid, path)
        except RuntimeError:
            if self.proc.poll() is not None:
                raise
            print("INFO window capture: retrying with ScreenCaptureKit", flush=True)
            return run(DRIVE, "shot-independent", self.proc.pid, path)

    def row_y(self, row):
        """Live row centre, measured in points up from the window bottom."""
        return wait_for(lambda: {"y": app()["geometry"]["timeline"]["rows_y"][row]})["y"]

    def x(self, secs):
        timeline = app()["geometry"]["timeline"]
        return timeline["label_width"] + (secs - timeline["scroll"]) * timeline["zoom"]

    def track_control(self, row, action):
        self.click_target(f"track:{row}:{action}")
        if action != "name":
            state = wait_for(lambda: state if (state := app())["dirty"] or state["prompt"] else None)
            assert state["prompt"] is None, f"track {action} unexpectedly opened {state['prompt']}"

    def key(self, *k):
        # Historic interactive cases use T/M for title/marker creation.
        if k in {("t",), ("m",)}:
            k = (*k, "shift")
        self.drive("key", *k)
        time.sleep(0.6)

    def save(self, wait=True):
        self.key("s", "cmd")
        if wait:
            wait_for(lambda: not app()["dirty"] and app()["status"] == "saved")

    def quit(self):
        try:
            with stable_desktop(DRIVE, "editor quit", self.proc.pid):
                self.proc.stop()
        finally:
            if self.proc.returncode is None:
                self.proc.stop()

    def settle(self, quiet=0.4, seconds=5):
        """Wait until the window has stopped redrawing, so a screenshot shows the layout a click will hit."""
        end, last, since = time.monotonic() + seconds, None, time.monotonic()
        while time.monotonic() < end:
            renders = app()["renders"]
            if renders != last:
                last, since = renders, time.monotonic()
            elif time.monotonic() - since >= quiet:
                return
            time.sleep(0.05)

    def click_target(self, name, *mods):
        def read_target():
            state = app()
            x, y = state["geometry"]["targets"][name]
            w, h = state["geometry"]["viewport"]
            return (state["renders"], x, y) if 0 < x < w and 0 < y < h else None

        try:
            # Prompt and panel changes can publish before their new bounds are painted.
            self.settle()
            _, x, y = wait_for(read_target, seconds=5)
            self.drive("move", x, y)
            self.settle(quiet=0.2, seconds=2)
            renders, x, y = wait_for(read_target, seconds=5)
        except AssertionError as error:
            raise AssertionError(f"editor control is not visible: {name}") from error
        self.drive("click", x, y, *mods, prime=False)
        try:
            wait_for(lambda: app()["renders"] > renders, seconds=5)
        except AssertionError as error:
            raise AssertionError(f"editor did not redraw after clicking {name} at ({x}, {y})") from error


    def dialog_text(self, text):
        """Type into the editor's in-window prompt (it keeps key focus, unlike a separate dialog process)."""
        wait_for(lambda: app().get("prompt"), seconds=5)
        self.drive("key", "a", "cmd")
        self.drive("text", text)
        self.drive("key", "return")
        wait_for(lambda: app().get("prompt") is None, seconds=5)

    def browser_cell(self, *mods):
        self.click_target("library_first", *mods)

    def hover_target(self, name, label):
        x, y = wait_for(lambda: app()["geometry"]["targets"][name])
        self.drive("move", x, y)
        return wait_for(lambda: app()["geometry"]["targets"].get(f"tooltip:{label}"))

    def close_button(self, name):
        x, y = wait_for(lambda: app()["geometry"]["targets"][name])
        self.drive("click", x, y)

    def close_export_result(self):
        self.click_target("export_done")
        wait_for(lambda: not {"export_outcome", "export_done"} & app()["geometry"]["targets"].keys())

    def edit_target(self, name):
        assert not app()["dirty"], "wait for a clean project before checking an isolated edit"
        self.click_target(name)
        try:
            wait_for(lambda: app()["dirty"], seconds=2)
        except AssertionError:
            print(f"RETRY click: project unchanged for {name}", flush=True)
            self.click_target(name)
            wait_for(lambda: app()["dirty"], seconds=2)

    def select_clip(self, secs, row, item, extend=False):
        before = set(app()["selections"])
        expected = before | {item} if extend else {item}
        assert before != expected, "clip must not already have the target selection"
        for attempt in range(2):
            self.drive("click", self.x(secs), self.row_y(row), *(["cmd"] if extend else []))
            try:
                observed = wait_for(
                    lambda: [selection] if (selection := set(app()["selections"])) != before else None,
                    seconds=2,
                )[0]
            except AssertionError:
                if attempt:
                    raise AssertionError(f"click did not select {item}") from None
                # The shared desktop can drop an input event. Retry only an unchanged selection.
                print(f"RETRY click: selection unchanged for {item}", flush=True)
                continue
            assert observed == expected, f"clicked {item}: expected {expected}, got {observed}"
            return



steps = []


class FinishedStep(Exception):
    pass


def step(name, ed, check, delay=0.4, *, suite="main", screenshot=None):
    """Capture the current editor or attach a screenshot saved by the case."""
    assert ed is None or screenshot is None
    with stable_desktop(DRIVE, f"step {name}", ed.proc.pid if ed else None) as evidence:
        shot, ok, detail = observe_step(name, ed, check, delay)
    if screenshot is not None and ok:
        if screenshot.is_file() and screenshot.stat().st_size:
            shot = screenshot
        else:
            ok, detail = False, "Validated step screenshot is missing or empty"
    steps.append({"step": name, "suite": suite, "ok": bool(ok), "detail": detail,
                  "screenshot": shot and str(shot), "desktop": evidence})
    (OUT / "report.json").write_text(json.dumps({"passed": sum(s["ok"] for s in steps), "of": len(steps), "steps": steps}, indent=2))
    print(("PASS " if ok else "FAIL ") + name + ": " + str(detail), flush=True)
    if name == ONLY:
        raise FinishedStep(bool(ok))


def observe_step(name, ed, check, delay):
    # A targeted run keeps the requested step's capture. Prerequisite checks
    # still run and keep their reports, but need no screenshots of their own.
    if ONLY is not None and ONLY != name:
        ed = None
    shot = OUT / f"{len(steps):02d}-{name}.png" if ed else None
    time.sleep(delay)
    if ed:
        ed.drive("shot", shot)
    if ed and ONLY is None:
        video = OUT / "video-frames"
        video.mkdir(exist_ok=True)
        n = len(list(video.glob("*.png")))  # windowless steps add no frames; keep the sequence gapless
        shutil.copyfile(shot, video / f"{n:05d}.png")
        for extra in range(1, 3):
            if name == "export-encoding":
                shutil.copyfile(shot,video / f"{n+extra:05d}.png")
            else:
                time.sleep(0.12)
                ed.drive("shot", video / f"{n+extra:05d}.png")
    try:
        ok, detail = check()
    except Exception as e:  # a failed lookup is a failed step
        source = traceback.extract_tb(e.__traceback__)[-1]
        detail = f"{type(e).__name__}: {e}" if str(e) else (
            f"{type(e).__name__} at {pathlib.Path(source.filename).name}:{source.lineno}: {source.line}"
        )
        ok = False
    return shot, ok, detail


def video_row():
    return [t["name"] for t in project()["tracks"]].index("Video")


def session_video():
    if not OUTPUT_READY or not list((OUT / "video-frames").glob("*.png")):
        return
    run("ffmpeg", "-nostdin", "-v", "error", "-framerate", "2", "-i", OUT / "video-frames/%05d.png",
        "-vf", "scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,format=yuv420p",
        "-c:v", "libx264", "-preset", "fast", "-y", OUT / "session.mp4")


def bench_preflight():
    samples = re.findall(r"([\d.]+)% idle", run("top", "-l", "2", "-s", "1", "-n", "0"))
    cpu_idle = float(samples[-1]) if samples else 0
    if cpu_idle < 90:
        raise RuntimeError(f"benchmark requires at least 90% idle CPU (observed {cpu_idle:.1f}%)")
    return {"cpu_idle_percent": cpu_idle}


def bench_passes(report):
    return (report and not report.get("error") and report["frames"] >= 590
            and report["frames_shown_missing_graphics"] == 0 and report["seeks_completed"] == 10
            and report["seek_ms"]["p95"] is not None and report["seek_ms"]["p95"] <= 200)


def bench_fixture():
    original = pathlib.Path(os.environ.get("PLASTIC_BENCH_PROJECT", ROOT / ".local/work/mah4.plastic"))
    digest = hashlib.sha256((original / "project.json").read_bytes()).hexdigest()
    results = {}
    try:
        for at in (18, 600):
            stdout, stderr = OUT / f"bench-{at}.stdout", OUT / f"bench-{at}.stderr"
            with tempfile.TemporaryDirectory(prefix="bench-", dir=OUT) as tmp:
                fixture, cache = pathlib.Path(tmp) / "fixture.plastic", pathlib.Path(tmp) / "code-cache"
                copied_project(original, fixture)
                preflight = bench_preflight()
                with stable_desktop(DRIVE, f"benchmark at {at}s") as evidence, stdout.open("w") as out, stderr.open("w") as err:
                    proc = EditorProcess([BIN / "plastic-preview", fixture, "--bench",
                                          "--seconds", "10", "--at", str(at)], stdout=out, stderr=err,
                                          env={**code_cache_env(cache),
                                               "PLASTIC_GUI_MIN_IDLE_SECONDS": "600"})
                    try:
                        end = time.monotonic() + 240
                        while proc.poll() is None:
                            assert_desktop(DRIVE, f"during benchmark at {at}s", proc.pid)
                            if time.monotonic() > end:
                                raise RuntimeError(f"benchmark at {at}s timed out")
                            time.sleep(0.5)
                    finally:
                        proc.stop()
            report = next((json.loads(line) for line in stdout.read_text().splitlines()
                           if line.startswith('{"') and '"seek_ms"' in line), None)
            result = {"at_seconds": at, "preflight": preflight, "desktop": evidence,
                      "returncode": proc.returncode, "report": report,
                      "pass": bool(proc.returncode == 0 and bench_passes(report))}
            results[at] = result
            (OUT / "bench.json").write_text(json.dumps(results, indent=2))
            print("BENCH " + json.dumps(result), flush=True)
    finally:
        assert hashlib.sha256((original / "project.json").read_bytes()).hexdigest() == digest, "original fixture changed"
    return 0 if all(result["pass"] for result in results.values()) else 1


def compact_workspace(ed, title):
    before = app()
    initial = before["geometry"]["viewport"]
    ed.key("escape")
    ed.key("tab")
    ed.key("return")
    wait_for(lambda: "shortcuts_body" in app()["geometry"]["targets"])
    ed.key("escape")
    ed.click_target("scale_value")
    ed.drive("resize", 840, 560)
    ed.settle()
    geometry = wait_for(lambda: state if (state := app()["geometry"])["viewport"] == [840, 560] else None)
    x, y, w, h = geometry["picture"]
    ed.drive("shot", OUT / "review-compact-panels.png")
    assert w >= 420 and 0 < x < x + w < 840 and 0 < y < y + h < 560, geometry["picture"]
    assert abs(w / h - 16 / 9) < 0.01, geometry["picture"]
    assert not {"scale_increase", "library_first"} & geometry["targets"].keys()
    ed.key("space")
    try:
        wait_for(lambda: app()["playing"], seconds=5)
    except AssertionError as error:
        raise AssertionError("the hidden Inspector must not capture Space") from error
    ed.key("space")
    wait_for(lambda: not app()["playing"], seconds=5)
    ed.click_target("rail_0")
    wait_for(lambda: "library_first" in app()["geometry"]["targets"])
    ed.click_target("toggle_inspector")
    wait_for(lambda: "scale_increase" in app()["geometry"]["targets"])
    assert "library_first" not in app()["geometry"]["targets"]
    assert app()["selection"] == before["selection"]
    assert app()["geometry"]["picture"][2] >= 420
    ed.hover_target("toggle_inspector", "Hide Inspector")
    ed.drive("shot", OUT / "review-compact-inspector.png")
    step("compact-drawer-reopens", ed, lambda: (
        {"toggle_inspector", "scale_increase", "timeline_resize"} <= app()["geometry"]["targets"].keys()
        and app()["selection"] == before["selection"], app()["geometry"]["picture"]))
    ed.click_target("scale_increase")
    ed.key("escape")
    ed.save()
    assert abs(title()["look"]["transform"]["scale"] - 1.15) < 1e-6
    ed.key("z", "cmd")
    ed.save()
    assert abs(title()["look"]["transform"]["scale"] - 1.1) < 1e-6
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_input" in app()["geometry"]["targets"])
    ed.drive("resize", *initial)
    wait_for(lambda: (g := app()["geometry"])["viewport"] == initial
             and {"library_first", "scale_increase"} <= g["targets"].keys())
    ed.key("space")
    try:
        wait_for(lambda: app()["playing"], seconds=5)
    except AssertionError as error:
        raise AssertionError("a hidden Chat composer must return focus to the editor") from error
    ed.key("space")
    _, expanded_overview_y = app()["geometry"]["targets"]["timeline_overview"]
    ed.click_target("toggle_timeline")
    def collapsed_overview():
        geometry = app()["geometry"]
        point = geometry["targets"].get("timeline_overview")
        # Visibility can change before the overview target moves into its collapsed position.
        return point if not geometry["timeline"]["visible"] and point and point[1] < expanded_overview_y else None

    center_x, y = wait_for(collapsed_overview)
    ed.drive("click", center_x / 2, y)
    wait_for(lambda: abs(app()["playhead"] - 2.5) < 0.05)
    ed.click_target("toggle_timeline")
    wait_for(lambda: app()["geometry"]["timeline"]["visible"])
    scroll = app()["geometry"]["timeline"]["scroll"]
    ed.drive("scroll", 240, ed.row_y(video_row()), 50)
    wait_for(lambda: app()["geometry"]["timeline"]["scroll"] > scroll)
    ed.drive("scroll", 240, ed.row_y(video_row()), -50)
    wait_for(lambda: abs(app()["geometry"]["timeline"]["scroll"] - scroll) < 0.01)
    command("seek", at=AT)


def canvas_workflow(ed, title_id, caption_track_id):
    f = 705600000
    titles = lambda: [i for t in project()["tracks"] if t["name"] == "Titles" for i in t["items"] if i["type"] == "text"]
    captions = lambda: next(t["items"] for t in project()["tracks"] if t["id"] == caption_track_id)

    def frame_of(id):
        # The selected item's frame on the picture (centre, size; y up from the window bottom), from the app context.
        ed.settle()
        return wait_for(lambda: (fr if app()["selection"] == id and (fr := app().get("item_frame")) else None))

    def inline(id, text, finish):
        fr = frame_of(id)
        ed.drive("dblclick", fr["x"], fr["y"])
        wait_for(lambda: app().get("inline") is not None, seconds=5)
        ed.key("a", "cmd")
        ed.drive("text", text)
        wait_for(lambda: app().get("inline") == text, seconds=5)
        ed.key(finish)
        wait_for(lambda: app().get("inline") is None, seconds=5)
        ed.save()

    # Inline text: double-click the title on the picture, type, Return saves; Esc leaves it as it was.
    command("seek", at=5.5)
    command("select", item=title_id)
    inline(title_id, "Hello inline", "return")
    step("inline-title-edit", ed, lambda: (item_by_id(title_id)["text"] == "Hello inline", item_by_id(title_id)["text"]))
    inline(title_id, "Not this", "escape")
    step("inline-escape-cancels", ed, lambda: (item_by_id(title_id)["text"] == "Hello inline" and not app()["dirty"], item_by_id(title_id)["text"]))
    command("select", item="proof-caption")
    before = item_by_id("proof-caption")["words"]
    inline("proof-caption", "one two tree four", "return")
    after = lambda: item_by_id("proof-caption")["words"]
    step("inline-caption-keeps-word-timings", ed, lambda: ([w["text"] for w in after()] == ["one", "two", "tree", "four"] and [(w["start"], w["end"]) for w in after()] == [(w["start"], w["end"]) for w in before], after()))

    # On-canvas transform of a fresh title (no keyframes): move, snap to centre, corner scale, ⌥-edge crop.
    ed.key("t")
    ed.save()
    new_id = app()["selection"]
    look = lambda: item_by_id(new_id)["look"]
    fr = frame_of(new_id)
    ed.drive("drag", fr["x"], fr["y"], fr["x"] + 40, fr["y"])
    ed.save()
    step("canvas-move", ed, lambda: (look()["transform"]["x"] > 20 and look()["transform"]["y"] == 0, look()["transform"]))
    moved = frame_of(new_id)
    ed.drive("drag", moved["x"], moved["y"], fr["x"] + 3, fr["y"] + 2)
    ed.save()
    step("canvas-snap-centre", ed, lambda: (look()["transform"]["x"] == 0 and look()["transform"]["y"] == 0, look()["transform"]))
    fr = frame_of(new_id)
    ed.drive("drag", fr["x"] + fr["w"] / 2, fr["y"] + fr["h"] / 2, fr["x"] + fr["w"] / 2 + 60, fr["y"] + fr["h"] / 2 + 30, "shift")
    ed.save()
    step("canvas-corner-scale", ed, lambda: (look()["transform"]["scale"] > 1.15, look()["transform"]))
    scale = look()["transform"]["scale"]
    fr = frame_of(new_id)
    ed.drive("drag", fr["x"] - fr["w"] / 2, fr["y"], fr["x"] - fr["w"] / 2 + fr["w"] / 5, fr["y"], "alt")
    ed.save()
    step("canvas-alt-edge-crop", ed, lambda: (10 < look()["crop"]["left"] < 30 and look()["transform"]["scale"] == scale, look()["crop"]))
    ed.key("z", "cmd")
    ed.save()
    step("canvas-drag-is-one-undo-step", ed, lambda: (look()["crop"]["left"] == 0 and look()["transform"]["scale"] == scale, {"crop": look()["crop"], "scale": look()["transform"]["scale"]}))
    ed.key("delete")
    ed.save()

    # ⌘D duplicates after the selection; ⌘C/⌘V pastes a title + caption at the playhead; ⌘X cuts. One undo each.
    command("select", item=title_id)
    t = item_by_id(title_id)
    ed.key("d", "cmd")
    ed.save()
    step("duplicate", ed, lambda: (len(titles()) == 2 and any(i["id"] != title_id and i["start"] == t["end"] and i["end"] == 2 * t["end"] - t["start"] and i["text"] == t["text"] for i in titles()), [(i["id"], i["start"]) for i in titles()]))
    ed.key("z", "cmd")
    ed.save()
    step("duplicate-undo", ed, lambda: (len(titles()) == 1, [i["id"] for i in titles()]))

    def pick_both():
        command("select", item=None)
        rows = project()["tracks"]
        titles_row = next(n for n, row in enumerate(rows) if any(item["id"] == title_id for item in row["items"]))
        caption_row = next(n for n, row in enumerate(rows) if row["id"] == caption_track_id)
        ed.select_clip(6.0, titles_row, title_id)
        ed.select_clip(6.0, caption_row, "proof-caption", extend=True)

    pick_both()
    ed.key("c", "cmd")
    command("seek", at=9)
    existing = {i["id"] for tr in project()["tracks"] for i in tr["items"]}
    ed.key("v", "cmd")
    ed.save()
    pasted = lambda: {i["type"]: i for tr in project()["tracks"] for i in tr["items"] if i["id"] not in existing}
    source, title = item_by_id("proof-caption"), item_by_id(title_id)
    # The earliest copied item lands on the playhead; the other keeps its offset, length, track and word timings.
    earliest = min(source["start"], title["start"])
    keeps = lambda new, old: new["start"] - 9 * f == old["start"] - earliest and new["end"] - new["start"] == old["end"] - old["start"]
    step("copy-paste-multitrack", ed, lambda: (set(pasted()) == {"text", "caption"} and keeps(pasted()["text"], title) and keeps(pasted()["caption"], source) and pasted()["caption"]["words"] == source["words"] and pasted()["caption"] in captions(), {k: (v["id"], v["start"], v["end"]) for k, v in pasted().items()}))
    ed.key("z", "cmd")
    ed.save()
    step("paste-undo", ed, lambda: (not pasted(), list(pasted())))
    pick_both()
    ed.key("x", "cmd")
    ed.save()
    gone = lambda: not any(i["id"] in (title_id, "proof-caption") for tr in project()["tracks"] for i in tr["items"])
    step("cut", ed, lambda: (gone(), app()["status"]))
    ed.key("z", "cmd")
    ed.save()
    step("cut-undo", ed, lambda: (item_by_id(title_id)["text"] == "Hello inline" and item_by_id("proof-caption")["words"] == source["words"], "title and caption back"))


def item_by_id(id):
    return next(i for t in project()["tracks"] for i in t["items"] if i["id"] == id)


CHAT_PROOF_PROMPT = "Move the title\nOne second later"


def chat_submit(ed):
    ed.drive("text", CHAT_PROOF_PROMPT)
    try:
        wait_for(lambda: app()["geometry"]["chat_draft_len"] == len(CHAT_PROOF_PROMPT))
    except AssertionError as error:
        raise AssertionError("Typing did not reach the Chat composer") from error
    ed.drive("key", "return")


def process_gone(pid):
    return not subprocess.run(
        ["/bin/ps", "-p", pid, "-o", "pid="], capture_output=True).stdout.strip()


def chat_model_selection(ed):
    folder = OUT / PROJECT_NAME / ".plastic"
    capture = folder / "chat-proof-args"
    args_only = folder / "chat-proof-args-only"
    args_only.touch()
    try:
        ed.click_target("toggle_chat")
        ed.click_target("chat_model")
        ed.click_target("chat_model_option_2")  # Opus
        ed.click_target("chat_effort")
        ed.click_target("chat_effort_option_3")  # High
        expected = {"model": "opus", "effort": "high"}
        wait_for(lambda: app()["chat_models"]["claude"] == expected)

        def send():
            capture.unlink(missing_ok=True)
            chat_submit(ed)
            wait_for(lambda: capture.exists() and "chat_assistant" in app()["geometry"]["targets"]
                     and "chat_send" in app()["geometry"]["targets"])
            return capture.read_text().strip("\0").split("\0")

        started, resumed = send(), send()

        def value(args, flag):
            return args[args.index(flag) + 1] if flag in args else None

        def evidence():
            detail = {
                "saved": app()["chat_models"]["claude"],
                "sent": {flag: value(started, flag) for flag in ("--model", "--effort")},
                "resumed": {flag: value(resumed, flag) for flag in ("--model", "--effort", "--resume")},
            }
            return (detail == {"saved": expected, "sent": {"--model": "opus", "--effort": "high"},
                               "resumed": {"--model": "opus", "--effort": "high", "--resume": "fake-session"}},
                    detail)

        step("chat-model-selection", ed, evidence)

        assert "chat_skill_accessibility" not in app()["geometry"]["targets"], "Chat skills must stay collapsed after a reply"
        ed.click_target("chat_desktop_settings")
        prompts = {}
        for skill in ("accessibility", "brand-safe", "compliance"):
            ed.click_target(f"chat_skill_{skill}")
            prompts[skill] = value(send(), "--append-system-prompt") or ""
            ed.click_target(f"chat_skill_{skill}")
        disabled = value(send(), "--append-system-prompt") or ""

        def skill_evidence():
            ok = {}
            for skill, prompt in prompts.items():
                docs = run(BIN / "plastic", "docs", skill).split("---\n", 2)[-1].strip()
                ok[skill] = bool(docs) and f"Enabled chat skill (plastic docs {skill}):\n{docs}" in prompt
                ok[skill] = ok[skill] and prompt.count("Enabled chat skill (plastic docs ") == 1
            ok["all_disabled"] = "Only apply the chat skills enabled" in disabled and "Enabled chat skill (plastic docs " not in disabled
            return all(ok.values()), ok

        step("chat-skills-toggle", ed, skill_evidence)
        ed.click_target("chat_new")
        ed.click_target("toggle_chat")
        wait_for(lambda: "chat_input" not in app()["geometry"]["targets"])
    finally:
        args_only.unlink(missing_ok=True)


def chat_workflow(ed, title_id):
    tick = 705600000
    title = item_by_id(title_id)
    before = project()
    revision = app()["revision"]
    folder = OUT / "p.plastic" / ".plastic"
    gate = folder / "chat-proof-wait"
    agent = folder / "chat-proof-agent"
    expect_resume = folder / "chat-proof-expect-resume"
    project_lock = folder.parent / ".project.lock"
    (folder / "chat-proof-ops.json").write_text(json.dumps([
        {"op": "move", "item": title_id, "start": title["start"] + tick},
    ]))
    # Make an unrelated editor edit without saving it.
    ed.key("m")
    wait_for(lambda: app()["dirty"])
    command("select", item=title_id)
    ed.click_target("toggle_chat")
    wait_for(lambda: "chat_input" in app()["geometry"]["targets"])
    ed.hover_target("toggle_chat", "Hide Chat (⌘⇧J)")
    chat_picture = app()["geometry"]["picture"]
    ed.click_target("toggle_inspector")
    wait_for(lambda: (targets := app()["geometry"]["targets"]) and "scale_value" in targets and "chat_input" not in targets)
    ed.hover_target("toggle_chat", "Show Chat (⌘⇧J)")
    ed.click_target("toggle_chat")
    wait_for(lambda: (targets := app()["geometry"]["targets"]) and "chat_input" in targets and "scale_value" not in targets)
    step("chat-inspector-share-dock", ed, lambda: (
        app()["selection"] == title_id and app()["geometry"]["picture"] == chat_picture and chat_picture[2] >= 640,
        {"selection": app()["selection"], "picture": chat_picture}))
    gate.touch()
    try:
        chat_submit(ed)
        wait_for(lambda: "chat_assistant" in app()["geometry"]["targets"])
        # A project writer can hold the lock while the agent works. The
        # main thread must still process navigation and draw new frames.
        with project_lock.open("rb") as lock:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            os.utime(folder.parent / "project.json", None)
            time.sleep(0.6)  # cross the editor's 500 ms disk poll
            playing_at = command("seek", at=3.0)["playhead"]
            assert playing_at == 3.0
            wait_for(lambda: app()["displayed_playhead"] == playing_at)
        step("chat-stream-before-edit", ed, lambda: (
            project() == before and app()["dirty"] and "chat_assistant" in app()["geometry"]["targets"],
            "Assistant reply appeared before the fake agent could edit the project"))
    finally:
        gate.unlink(missing_ok=True)
    wait_for(lambda: "chat_undo" in app()["geometry"]["targets"])
    assert "chat_latest" not in app()["geometry"]["targets"], "a following transcript must not show a jump action"
    assert app()["selection"] == title_id and app()["playhead"] == playing_at
    row = next(n for n, t in enumerate(project()["tracks"]) if any(i["id"] == title_id for i in t["items"]))
    command("select", item=None)
    ed.select_clip(title["end"] / tick + 0.4, row, title_id)
    step("chat-edit-reaches-timeline", ed, lambda: (
        item_by_id(title_id)["start"] == title["start"] + tick and app()["revision"] != revision
        and app()["dirty"] and "chat_tool" in app()["geometry"]["targets"],
        "Selected the title beyond its old end; tool activity and unsaved edit are visible"))
    ed.click_target("chat_undo")
    wait_for(lambda: app()["revision"] == revision and "chat_undo" not in app()["geometry"]["targets"])
    # Undo removes its button. The chat shortcut must still have keyboard focus.
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_input" not in app()["geometry"]["targets"])
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_input" in app()["geometry"]["targets"])
    command("select", item=None)
    ed.select_clip(title["start"] / tick + 0.3, row, title_id)
    step("chat-undo-keeps-unsaved-edits", ed, lambda: (
        project() == before and app()["dirty"], "Undo restored the saved project and retained the unsaved marker"))
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_input" not in app()["geometry"]["targets"])
    ed.key("z", "cmd")
    wait_for(lambda: not app()["dirty"])
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_send" in app()["geometry"]["targets"])
    transcript, = (folder / "chat").glob("*.json")
    expect_resume.touch()
    gate.touch()
    stopped_turns = []
    try:
        for turns, target in enumerate(("chat_stop", "chat_new"), start=2):
            agent.unlink(missing_ok=True)
            chat_submit(ed)
            pid = wait_for(lambda: agent.read_text().strip())
            ed.click_target(target)
            wait_for(lambda: "chat_send" in app()["geometry"]["targets"] and process_gone(pid))

            def checkpointed_stop():
                rows = json.loads(transcript.read_text())["rows"]
                return rows.count(["user", CHAT_PROOF_PROMPT]) == turns and rows[-1] == ["note", "Stopped"]

            wait_for(checkpointed_stop)
            stopped_turns.append(target)
        def reset_evidence():
            targets = app()["geometry"]["targets"]
            fresh_chat = "chat_example_0" in targets and "chat_assistant" not in targets
            return project() == before and fresh_chat, {
                "resumed_turns_checkpointed_and_reaped": stopped_turns,
                "old_transcript": transcript.name, "fresh_chat": fresh_chat,
            }

        step("chat-resume-stop-and-reset", ed, reset_evidence)
    finally:
        gate.unlink(missing_ok=True)
        expect_resume.unlink(missing_ok=True)
    ed.key("j", "cmd", "shift")
    wait_for(lambda: "chat_input" not in app()["geometry"]["targets"])


def shader_workflow(ed, track):
    def save_shader_change():
        # The graphics worker validates each candidate before applying the edit.
        wait_for(lambda: app()["dirty"], seconds=35)
        ed.save()

    shader = {"id": "proof-shader", "name": "Shader", "start": 0, "end": 8 * 705600000, "type": "shader",
              "source": "// @range strength 0 2 0.25\nvoid main(){fragColor=vec4(strength,0.0,0.0,1.0);}",
              "params": {"strength": [0.5]}, "amount": 0.5}
    ops_path = OUT / "graphics-ops.json"
    ops_path.write_text(json.dumps([{"op": "insert", "track": track, "item": shader}]))
    run(BIN / "plastic", "edit", OUT / PROJECT_NAME, "--ops", ops_path)
    wait_for(lambda: app()["status"] == "reloaded external edits")
    command("select", item="proof-shader")
    ed.click_target("graphics_editor")
    ed.click_target("shader_param_3_1")
    save_shader_change()
    step("shader-param", ed, lambda: (item_by_id("proof-shader")["params"]["strength"] == [0.75],
                                      item_by_id("proof-shader")["params"]))
    slider_x, slider_y = wait_for(lambda: app()["geometry"]["targets"].get("shader_param_3_slider"))
    ed.drive("drag-hold", slider_x - 12, slider_y, slider_x, slider_y)
    wait_for(lambda: app()["geometry"]["shader_draft"] == 1.0)

    def shader_slider_check():
        before = item_by_id("proof-shader")["params"]["strength"]
        drafted = app()
        ed.drive("release", slider_x, slider_y)
        save_shader_change()
        committed = item_by_id("proof-shader")["params"]["strength"]
        return (drafted["geometry"]["shader_draft"] == 1.0 and not drafted["dirty"]
                and before == [0.75] and committed == [1.0], {"before": before, "committed": committed})

    step("shader-controls-and-slider", ed, shader_slider_check)
    ed.click_target("shader_presets")
    ed.click_target("shader_preset_duotone")
    save_shader_change()
    edited = item_by_id("proof-shader")
    step("shader-preset-browser", ed, lambda: (
        edited["params"]["balance"] == [0.5] and edited["params"]["shadows"][0] == 0.09
        and '@plastic-shader-controls ' in edited["source"],
        {"params": edited["params"], "item": edited["id"]}))
    ed.key("z", "cmd")
    save_shader_change()
    ed.key("escape")


def locked_track_refusal(ed, item):
    command("select", item=item)
    before = item_by_id(item)
    ruler = app()["geometry"]["timeline"]["ruler_y"]
    ed.key("delete")
    step("locked-track-refuses-delete", ed, lambda: (
        item_by_id(item) == before and "locked" in (app().get("status") or "")
        and "unlock_track" in app()["geometry"]["targets"]
        and app()["geometry"]["timeline"]["ruler_y"] == ruler, app().get("status")))


def extended_workflow(ed, title_id, caption_id):
    f = 705600000
    # Select two disjoint items with real modifier-clicks and move/delete the group.
    command("select", item=None)
    command("seek", at=4)
    videos = next(t for t in project()["tracks"] if t["name"] == "Video")
    ids = [i["id"] for i in videos["items"][:2]]
    starts = {id: item_by_id(id)["start"] for id in ids}
    row = video_row()
    for n, id in enumerate(ids):
        i = item_by_id(id)
        # The first half starts left of the visible viewport; click its visible middle.
        at = max(i["start"] / f, 2.0) + 0.3
        ed.select_clip(at, row, id, extend=bool(n))
    ed.key("right", "shift")
    ed.save()
    frame = f // project()["canvas"]["fps"]
    step("multi-select-frame-nudge", ed, lambda: (all(item_by_id(id)["start"] == starts[id] + frame for id in ids), {id: item_by_id(id)["start"] for id in ids}))
    moved={id:item_by_id(id)["start"] for id in ids}
    ed.drive("drag",ed.x(3),ed.row_y(row),ed.x(3.5),ed.row_y(row))
    wait_for(lambda: app()["dirty"])
    ed.save()
    step("multi-select-drag-move",ed,lambda:(all(abs((item_by_id(id)["start"]-moved[id])/f-0.5)<0.05 for id in ids),{id:item_by_id(id)["start"] for id in ids}))
    ed.key("delete")
    ed.save()
    step("multi-select-delete", ed, lambda: (not any(i["id"] in ids for t in project()["tracks"] for i in t["items"]), ids))
    ed.key("z", "cmd")
    ed.save()
    wait_for(lambda: all(any(i["id"] == item_id for t in project()["tracks"] for i in t["items"]) for item_id in ids))
    command("select",item=None)
    for n, id in enumerate(ids):
        ed.select_clip(max(item_by_id(id)["start"] / f, 2) + 0.3, row, id, extend=bool(n))
    before_duration=max(i["end"] for t in project()["tracks"] for i in t["items"])
    ed.key("delete","shift")
    ed.save()
    step("multi-select-ripple-delete",ed,lambda:(max((i["end"] for t in project()["tracks"] for i in t["items"]),default=0)<before_duration and not any(i["id"] in ids for t in project()["tracks"] for i in t["items"]),"selected ranges close across every track"))
    ed.key("z","cmd")
    ed.save()

    # Track flags, rename and reorder use label-column controls, not CLI edits.
    def track(): return next(t for t in project()["tracks"] if t["id"] == videos["id"])
    def track_row(): return next(n for n,t in enumerate(project()["tracks"]) if t["id"] == videos["id"])
    for name in ("mute", "solo", "lock", "hide"):
        ed.track_control(track_row(), name)
        ed.save()
        field={"mute":"muted","solo":"solo","lock":"locked","hide":"visible"}[name]
        step("track-"+name, ed, lambda field=field,name=name: (track().get(field,False) == (name != "hide"), {field:track().get(field,False)}))
        if name == "lock":
            locked_track_refusal(ed, ids[0])
            ed.click_target("toggle_timeline")
            wait_for(lambda: "editor_status" in app()["geometry"]["targets"])
            assert "unlock_track" not in app()["geometry"]["targets"]
            ed.click_target("toggle_timeline")
            wait_for(lambda: "unlock_track" in app()["geometry"]["targets"])
            ed.click_target("unlock_track")
        else:
            ed.track_control(track_row(), name)
        ed.save()
    ed.track_control(track_row(), "name")
    ed.dialog_text("Talking head")
    ed.save()
    step("track-rename",ed,lambda:(track()["name"]=="Talking head",track()["name"]))
    old_row=track_row()
    ed.track_control(old_row, "up")
    ed.save()
    step("track-reorder-up",ed,lambda:(track_row()==max(0,old_row-1),[t["id"] for t in project()["tracks"]]))
    ed.track_control(track_row(), "down")
    ed.save()
    step("track-reorder-down",ed,lambda:(track_row()==old_row,[t["id"] for t in project()["tracks"]]))
    old_count=len(project()["tracks"])
    ed.click_target("add_audio_track")
    ed.save()
    step("track-add",ed,lambda:(len(project()["tracks"])==old_count+1 and project()["tracks"][-1]["kind"]=="audio",[t["name"] for t in project()["tracks"]]))

    command("seek",at=3)
    ed.key("m")
    command("seek",at=6)
    ed.key("m")
    ed.save()
    step("markers-add",ed,lambda:([m["at"] for m in project()["markers"]]==[3*f,6*f],project()["markers"]))
    ed.key("left","alt")
    a=app()["frame"]
    ed.key("right","alt")
    step("markers-jump",ed,lambda:(a==3*project()["canvas"]["fps"] and app()["frame"]==6*project()["canvas"]["fps"],{"previous":a,"next":app()["frame"]}))

    command("select",item=caption_id)
    ed.click_target("caption_words_editor")
    ed.click_target("word_0")
    ed.dialog_text("corrected")
    ed.save()
    step("caption-word-correction",ed,lambda:(item_by_id(caption_id)["words"][0]["text"]=="corrected" and item_by_id(caption_id)["style"]["segments"][0]["words"][0]["text"]=="corrected",item_by_id(caption_id)["words"][0]))
    old_end=item_by_id(caption_id)["words"][0]["end"]
    ed.click_target("word_time_0_true_-1")
    ed.save()
    step("caption-word-retime",ed,lambda:(item_by_id(caption_id)["words"][0]["end"]==old_end-frame and item_by_id(caption_id)["style"]["segments"][0]["words"][0]["end"]==old_end-frame,item_by_id(caption_id)["words"][0]))
    count=len(item_by_id(caption_id)["words"])
    ed.click_target("word_split_0")
    ed.save()
    step("caption-word-split",ed,lambda:(len(item_by_id(caption_id)["words"])==count+1,item_by_id(caption_id)["words"]))
    ed.click_target("word_merge_0")
    ed.save()
    step("caption-word-merge",ed,lambda:(len(item_by_id(caption_id)["words"])==count,item_by_id(caption_id)["words"]))
    ed.key("escape")

    command("select",item=title_id)
    ed.click_target("keys_editor")
    ed.click_target("key_select_0_0")
    old=item_by_id(title_id)["look"]["keyframes"][0]["keyframes"][0]["time"]
    ed.click_target("key_later")
    ed.save()
    step("keyframe-move",ed,lambda:(item_by_id(title_id)["look"]["keyframes"][0]["keyframes"][0]["time"]==old+frame,item_by_id(title_id)["look"]["keyframes"][0]))
    ed.click_target("key_value")
    ed.dialog_text("120")
    ed.save()
    step("keyframe-value",ed,lambda:(item_by_id(title_id)["look"]["keyframes"][0]["keyframes"][0]["value"]==120,item_by_id(title_id)["look"]["keyframes"][0]))
    ed.click_target("key_easing_0")
    ed.click_target("key_easing_0:Ease in out")
    ed.save()
    step("keyframe-easing",ed,lambda:(item_by_id(title_id)["look"]["keyframes"][0]["ease_in_out"],item_by_id(title_id)["look"]["keyframes"][0]))
    ed.click_target("key_delete")
    ed.save()
    step("keyframe-delete",ed,lambda:(not item_by_id(title_id)["look"]["keyframes"][0]["keyframes"],item_by_id(title_id)["look"]["keyframes"][0]))
    ed.key("escape")

    # Fixtures enter via CLI; every edit under test still comes from a real window event.
    shader_workflow(ed, videos["id"])
    graphic_workflow(ed)


def graphic_workflow(ed):
    graphic_src="export default function Graphic({time,width,height,assets}) { return <div style={{fontFamily:'Inter',color:'#ffffff'}}>Before</div>; }"
    graphic_path=OUT/"proof-graphic.tsx"
    graphic_path.write_text(graphic_src)
    run(BIN/"plastic","graphic",OUT/"p.plastic",graphic_path,"--at","4")
    wait_for(lambda:app()["status"]=="reloaded external edits")
    graphic=next(i for t in project()["tracks"] for i in t["items"] if i["type"]=="code")
    command("select",item=graphic["id"])
    ed.click_target("graphics_editor")
    ed.click_target("edit_source")
    source=pathlib.Path(wait_for(lambda:app().get("source_file")))
    # Write the actual watched file without launching another app.
    source.write_text("export default () => <div>{Math.random()}</div>")
    wait_for(lambda:"Graphic source rejected" in (app().get("status") or ""))
    ed.click_target("notice_details")
    wait_for(lambda: "notice_detail_body" in app()["geometry"]["targets"])
    source.write_text("export default function G({time}) { if (time > 0.5) throw new Error('watcher draw boom'); return <div>Before</div>; }")
    wait_for(lambda:"watcher draw boom" in (app().get("status") or ""))
    wait_for(lambda: "notice_details" in app()["geometry"]["targets"] and "notice_detail_body" not in app()["geometry"]["targets"])
    step("graphic-source-lint-refusal",ed,lambda:(project()["media"][graphic["media"]]["source"]==graphic_src,app()["status"]))
    source.write_text(graphic_src.replace("Before","After watcher"))
    wait_for(lambda:app()["status"]=="Applied valid graphic source")
    ed.save()
    step("graphic-source-watcher",ed,lambda:("After watcher" in project()["media"][graphic["media"]]["source"],project()["media"][graphic["media"]]["source"]))
    ed.click_target("stop_source")
    step("graphic-source-cleanup",ed,lambda:(not source.exists(),str(source)))
    ed.browser_cell()
    ed.click_target("bind_asset")
    ed.dialog_text("camera")
    assets=lambda:project()["media"][graphic["media"]]["assets"]
    wait_for(lambda:app()["dirty"])
    ed.save()
    step("graphic-bind-media-asset",ed,lambda:("camera" in assets(),assets()))
    ed.click_target("asset_0_1")
    wait_for(lambda:app()["dirty"])
    ed.save()
    ed.click_target("asset_0_2")
    wait_for(lambda:app()["dirty"])
    ed.save()
    step("graphic-asset-in-and-loop",ed,lambda:(isinstance(assets().get("camera"),dict) and assets()["camera"]["loop"] and abs(assets()["camera"]["in"]-1/project()["canvas"]["fps"])<1e-6,assets()))
    ed.key("escape")


def close_workflow(ed):
    """⌘W with unsaved edits asks first: Esc keeps the window, Return saves and closes, D discards and closes."""
    ed.key("escape")
    count = len(project().get("markers", []))
    ed.key("m")
    wait_for(lambda: app()["dirty"])
    folder = OUT / "p.plastic" / ".plastic"
    gate, agent = folder / "chat-proof-wait", folder / "chat-proof-agent"
    agent.unlink(missing_ok=True)
    gate.touch()
    try:
        ed.key("j", "cmd", "shift")
        wait_for(lambda: "chat_send" in app()["geometry"]["targets"])
        chat_submit(ed)
        pid = wait_for(lambda: agent.read_text().strip())
        ed.key("w", "cmd")
        wait_for(lambda: app()["prompt"] == "Unsaved changes" and process_gone(pid))
        step("close-prompt-shown", ed, lambda: (
            ed.proc.poll() is None and app()["prompt"] == "Unsaved changes",
            "Close stopped and reaped the agent before asking about the unsaved marker."))
    finally:
        gate.unlink(missing_ok=True)
    ed.key("escape")
    wait_for(lambda: app()["prompt"] is None)
    step("close-escape-keeps-window", ed, lambda: (ed.proc.poll() is None and app()["dirty"] and len(project().get("markers", [])) == count, {"alive": ed.proc.poll() is None, "dirty": app()["dirty"]}))
    ed.key("w", "cmd")
    wait_for(lambda: app()["prompt"] == "Unsaved changes")
    ed.key("return")
    ed.proc.wait(timeout=15)
    step("close-return-saves-and-closes", None, lambda: (ed.proc.returncode == 0 and len(project().get("markers", [])) == count + 1, {"exit": ed.proc.returncode, "markers": len(project().get("markers", []))}))
    ed = Editor()
    ed.key("m")
    wait_for(lambda: app()["dirty"])
    before = (OUT / "p.plastic" / "project.json").read_bytes()
    ed.key("w", "cmd")
    wait_for(lambda: app()["prompt"] == "Unsaved changes")
    ed.key("d")
    ed.proc.wait(timeout=15)
    step("close-d-discards-and-closes", None, lambda: (ed.proc.returncode == 0 and (OUT / "p.plastic" / "project.json").read_bytes() == before, {"exit": ed.proc.returncode, "project_unchanged": (OUT / "p.plastic" / "project.json").read_bytes() == before}))
    ed = Editor()
    ed.key("m")
    ed.key("w", "cmd")
    ed.close_button("close_keep")
    wait_for(lambda: app()["prompt"] is None)
    step("close-click-keep-editing", ed, lambda: (ed.proc.poll() is None and app()["dirty"], app()["dirty"]))
    ed.key("w", "cmd")
    ed.close_button("close_discard")
    ed.proc.wait(timeout=15)
    step("close-click-discard", None, lambda: (ed.proc.returncode == 0 and (OUT / "p.plastic" / "project.json").read_bytes() == before, {"exit": ed.proc.returncode}))
    ed = Editor()
    ed.key("m")
    ed.key("w", "cmd")
    ed.close_button("close_save")
    ed.proc.wait(timeout=15)
    step("close-click-save", None, lambda: (ed.proc.returncode == 0 and len(project().get("markers", [])) == count + 2, {"exit": ed.proc.returncode, "markers": len(project().get("markers", []))}))


def layout_workflow():
    global PROJECT_NAME
    supplied = os.environ.get("PLASTIC_LAYOUT_PROOF_BUNDLE")
    bundle = OUT / "sequence.bundle"
    if supplied:
        shutil.copytree(supplied, bundle)
    else:
        fixture = ROOT / "crates/plastic-core/tests/fixtures/layout.bundle"
        (bundle / "media").mkdir(parents=True)
        for name in ("project.json", "timeline.tsx"):
            shutil.copyfile(fixture / name, bundle / name)
        for name, pattern in (("camera", "testsrc2"), ("screen", "smptebars")):
            run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", f"{pattern}=size=640x360:rate=30:duration=8",
                "-c:v", "libx264", "-pix_fmt", "yuv420p", bundle / "media" / f"{name}.mp4")
    PROJECT_NAME = "layout.plastic"
    try:
        run(BIN / "plastic", "import", bundle, "--out", OUT / PROJECT_NAME)
        ed = Editor()
        preview = OUT / "layout-preview"
        preview.mkdir()
        for at in (0, 2, 4, 4.6):
            command("seek", at=at)
            expected = round(at * project()["canvas"]["fps"])
            state = wait_for(lambda: state if (state := app())["shown_frame"] == expected else None)
            ed.settle()
            tag = f"{at:.3f}".replace(".", "_")
            ed.drive("shot", preview / f"frame-{tag}.png")
            (preview / f"frame-{tag}.json").write_text(json.dumps(state["geometry"]))

        def picture(tag, at):
            frame = round(at * project()["canvas"]["fps"])
            state = wait_for(lambda: state if (state := app())["shown_frame"] == frame else None)
            ed.settle()
            shot = preview / f"{tag}.png"
            ed.drive("shot", shot)
            sw, sh = map(int, run("ffprobe", "-v", "error", "-select_streams", "v:0",
                                  "-show_entries", "stream=width,height", "-of", "csv=p=0", shot).strip().split(","))
            x, y, w, h = state["geometry"]["picture"]
            vw, vh = state["geometry"]["viewport"]
            crop = [round(w * sw / vw) - 4, round(h * sh / vh) - 4,
                    round(x * sw / vw) + 2, round((vh - y - h) * sh / vh) + 2]
            pixels = subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-i", shot, "-vf",
                                     "crop=" + ":".join(map(str, crop)) + ":exact=1", "-f",
                                     "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, check=True).stdout
            return hashlib.sha256(pixels).hexdigest()

        # Click the Layout lane header, then select its PiP and zoom windows in the inspector.
        command("seek", at=4)
        ed.track_control(0, "name")
        ed.click_target("layout_window_1")
        wait_for(lambda: app()["selection"] == "pip")
        before_preset = picture("before-preset", 4)
        ed.edit_target("layout_next")
        after_preset = picture("after-preset", 4)
        assert after_preset != before_preset, "the paused viewer did not update after the preset edit"
        ed.save()
        saved_preset = item_by_id("pip")["preset"]
        assert saved_preset == "pip-bottom-left"
        ed.key("z", "cmd")
        assert picture("undo-preset", 4) == before_preset
        ed.save()
        assert item_by_id("pip")["preset"] == "pip-bottom-right"
        ed.key("z", "cmd", "shift")
        assert picture("redo-preset", 4) == after_preset
        ed.save()
        assert item_by_id("pip")["preset"] == saved_preset

        command("seek", at=4.6)
        ed.track_control(0, "name")
        ed.click_target("layout_window_2")
        wait_for(lambda: app()["selection"] == "zoom")
        before_zoom = picture("before-zoom", 4.6)
        ed.click_target("layout_amount")
        ed.dialog_text("170")
        wait_for(lambda: app()["dirty"])
        after_zoom = picture("after-zoom", 4.6)
        assert after_zoom != before_zoom, "the paused viewer did not update after the zoom edit"
        ed.click_target("layout_start")
        ed.dialog_text("4.3")
        after_time = picture("after-timing", 4.6)
        assert after_time != after_zoom, "the paused viewer did not update after the timing edit"
        ed.save()
        ed.quit()

        ed = Editor()
        try:
            ed.track_control(0, "name")
            ed.click_target("layout_window_2")
            wait_for(lambda: app()["selection"] == "zoom")
            command("seek", at=4.6)
            assert picture("reopened", 4.6) == after_time
            zoom = item_by_id("zoom")
            ops_path = OUT / "layout-empty-lane.json"
            ops_path.write_text(json.dumps([{"op": "add_track", "id": "empty", "name": "Empty", "kind": "video", "index": 0}]))
            run(BIN / "plastic", "edit", OUT / PROJECT_NAME, "--ops", ops_path)
            wait_for(lambda: app()["status"] == "reloaded external edits")
            ed.drive("resize", 840, 560)
            wait_for(lambda: app()["geometry"]["viewport"] == [840, 560])
            ed.drive("click", ed.x(3), ed.row_y(0))
            wait_for(lambda: app()["selection"] is None and abs(app()["playhead"] - 3) < 0.06)
            ed.select_clip(3, 1, "split")
            ed.select_clip(3, 2, "camera-shot")
            step("layout-inspector-undo-redo-reopen", ed, lambda: (
                item_by_id("pip")["preset"] == saved_preset
                and zoom["zoom"]["scale"] == 1.7 and zoom["start"] == 3_034_080_000,
                {"preset": item_by_id("pip")["preset"], "zoom": zoom["zoom"], "start": zoom["start"] / 705600000},
            ))
        finally:
            ed.quit()
    finally:
        PROJECT_NAME = "p.plastic"


def replacement_voice_move():
    global PROJECT_NAME
    PROJECT_NAME = "replacement-voice.plastic"
    fixture = OUT / PROJECT_NAME
    ed = None
    try:
        run(BIN / "plastic", "new", OUT / "clip.mp4", "-o", fixture)
        report = json.loads(run(BIN / "plastic", "audio", "compress", fixture, "source", "--replace", "--json"))
        ed = Editor()
        row = video_row()
        ed.drive("drag", ed.x(2.5), ed.row_y(row), ed.x(3.5), ed.row_y(row))
        wait_for(lambda: app()["dirty"])
        ed.save()

        def check():
            clips = [item for track in project()["tracks"] for item in track["items"]]
            if len(clips) != 1:
                return False, {"items": len(clips), "expected_one_linked_clip": True}
            clip = clips[0]
            fps = project()["canvas"]["fps"]
            start, end = (round(clip[key] * fps / 705600000) for key in ("start", "end"))
            levels = json.loads(run(BIN / "plastic", "audio", "levels", fixture, "--points", end, "--json"))["dbfs"]
            voiced = [n for n, db in enumerate(levels) if db > -50]
            audio = [voiced[0], voiced[-1] + 1] if voiced else None
            ok = (abs(start - fps) <= 1 and clip.get("audio_source") == report["media"] and audio is not None
                  and abs(audio[0] - start) <= 1 and abs(audio[1] - end) <= 1)
            return ok, {"picture_frames": [start, end], "audio_frames": audio, "replacement": clip.get("audio_source")}

        step("move-linked-replacement-voice", ed, check)
    finally:
        if ed is not None and ed.proc.poll() is None:
            ed.quit()
        PROJECT_NAME = "p.plastic"


def copied_project(original, target):
    # Omit revision history and caches while keeping source files read-only.
    shutil.copytree(original, target, ignore=shutil.ignore_patterns(".plastic", ".revs"))
    manifest = target / "project.json"
    payload = json.loads(manifest.read_text())
    for media in payload["project"]["media"].values():
        if media.get("path") and not pathlib.Path(media["path"]).is_absolute():
            media["path"] = str((original / media["path"]).resolve())
    manifest.write_text(json.dumps(payload))


def real_project_ui():
    global PROJECT_NAME, AT
    source = pathlib.Path(os.environ.get("PLASTIC_BENCH_PROJECT", ROOT / ".local/work/mah4.plastic"))
    digest = hashlib.sha256((source / "project.json").read_bytes()).hexdigest()
    old_name, old_at = PROJECT_NAME, AT
    PROJECT_NAME = "mah4-copy.plastic"
    copied_project(source, OUT / PROJECT_NAME)
    captures = OUT / "after"
    captures.mkdir()
    ed = None
    try:
        for at in (18.0, 600.0):
            if ONLY in REAL_PROJECT_STEPS and (at == 18.0) != (ONLY == "waveforms-drawn"):
                continue
            AT = at
            ed = Editor()
            ed.drive("resize", 1280, 900)
            wait_for(lambda: app()["geometry"]["viewport"] == [1280, 900])
            state = wait_for(lambda: s if (s := app())["shown_frame"] == s["frame"] else None, seconds=90)
            assert abs(state["playhead"] - at) <= 1/60, state["playhead"]
            ed.settle()
            ed.drive("shot", captures / f"{int(at)}s-1280x900.png")
            ed.drive("resize", 840, 560)
            wait_for(lambda: app()["geometry"]["viewport"] == [840, 560])
            ed.settle()
            ed.drive("shot", captures / f"{int(at)}s-840x560.png")
            if at == 18.0:
                ed.click_target("rail_2")
                waveforms = wait_for(lambda: (w if all(w := app()["geometry"]["waveforms"]) else None), seconds=125)
                step("waveforms-drawn", ed, lambda: (waveforms[0] > 0 and waveforms[1] > 0,
                    {"library_with_visible_variation": waveforms[0], "timeline_with_peaks": waveforms[1]}))
            else:
                camera = next(item for row in project()["tracks"] if row["name"] == "Camera"
                    for item in row["items"] if item["start"] <= at * 705600000 < item["end"])
                command("select", item=camera["id"])
                edit_zoom = app()["geometry"]["timeline"]["zoom"]
                ed.click_target("timeline_fit")
                g = wait_for(lambda: timeline if (timeline := app()["geometry"]["timeline"])["fit"] else None)
                project_end = max(item["end"] / 705600000 for row in project()["tracks"] for item in row["items"])
                covered = (840 - g["label_width"]) / g["zoom"]
                def fit_check():
                    fitted = app()
                    ed.click_target("timeline_fit")
                    restored = wait_for(lambda: a if (timeline := (a := app())["geometry"]["timeline"])["zoom"] == edit_zoom
                                        and not timeline["fit"] else None)
                    expected_zoom = (840 - g["label_width"] - 8) / project_end
                    return (g["fit"] and g["scroll"] == 0 and abs(g["zoom"] / expected_zoom - 1) < 0.001
                            and covered >= project_end
                            and 0 < g["rows_y"][-1] < g["ruler_y"]
                            and fitted["frame"] == restored["frame"] == state["frame"]
                            and fitted["selection"] == restored["selection"] == camera["id"],
                            {"timeline": g, "duration": project_end, "visible_seconds": covered,
                             "restored_editing_zoom": edit_zoom})
                step("fit-overview", ed, fit_check)
                if ONLY in (None, "track-header-targets"):
                    empty_row = next(n for n, tr in enumerate(project()["tracks"]) if not tr["items"])
                    ed.click_target("track:empty-toggle")
                    empty_name = f"track:{empty_row}:name"
                    wait_for(lambda: empty_name in app()["geometry"]["targets"])

                    def track_target_check():
                        geometry = app()["geometry"]
                        sizes = geometry["timeline"]["track_target_sizes"]
                        names = ("name", "up", "down", "solo", "lock", "mute", "hide")
                        actions = {f"track:{empty_row}:{name}" for name in names}
                        assert actions <= sizes.keys() and len(sizes) > len(actions) + 3, sizes
                        small = {name: pair for name, pair in sizes.items() if min(pair) < 28}
                        assert not small, f"track targets smaller than 28 points: {small}"
                        x, y = geometry["targets"][empty_name]
                        ed.drive("click", x, y + sizes[empty_name][1] / 2 - 0.5)
                        try:
                            prompt = wait_for(lambda: app()["prompt"])
                        except AssertionError as error:
                            raise AssertionError(f"click inside {empty_name} {sizes[empty_name]} did not open rename") from error
                        ed.key("escape")
                        wait_for(lambda: app()["prompt"] is None)
                        return (prompt == "Track name" and not app()["dirty"],
                                {"min_target_pt": min(map(min, sizes.values())), "target_count": len(sizes), "empty_track_prompt": prompt})

                    step("track-header-targets", ed, track_target_check)
                closed = app()["geometry"]["picture"]
                for name, target, contents in (
                    ("library", "rail_0", {"library_search", "library_menu_0"}),
                    ("inspector", "toggle_inspector", {"clip_properties"}),
                    ("chat", "toggle_chat", {"chat_input"}),
                ):
                    name_of_step = f"drawer-{name}-frame"
                    if ONLY not in (None, name_of_step):
                        continue
                    ed.click_target(target)
                    geometry = wait_for(lambda: g if (g := app()["geometry"])["drawer_x"]
                                        and contents <= g["targets"].keys() else None)
                    x, y, w, h = geometry["picture"]
                    left, right = geometry["drawer_x"]

                    def drawer_check():
                        ok = (0 < x < x + w < 840 and 0 < y < y + h < 560 and h >= 170
                              and (x + w < left or x > right) and abs(w / h - 16 / 9) < 0.01
                              and closed[2] >= w * 1.15 and app()["frame"] == state["frame"]
                              and "timeline_resize" in geometry["targets"])
                        detail = {"frame": [x, y, w, h], "drawer_x": [left, right], "closed_frame": closed}
                        if name == "chat":
                            ed.click_target("chat_compact_settings")
                            settings = wait_for(lambda: set(app()["geometry"]["targets"]) >= {"chat_model", "chat_skill_accessibility", "chat_input"})
                            ed.click_target("chat_model")
                            model_row = wait_for(lambda: g["chat_model"] if "chat_model_option_0" in (g := app()["geometry"]["targets"]) else None)
                            ed.drive("scroll", *model_row, 56)
                            ed.click_target("chat_model_option_1")
                            chosen = wait_for(lambda: app()["chat_models"]["claude"]["model"])
                            ed.click_target("chat_compact_settings")
                            ed.click_target("chat_example_0")
                            editor = wait_for(lambda: current if (current := app())["geometry"]["chat_draft_len"] else None)
                            draft_len = editor["geometry"]["chat_draft_len"]
                            detail["chat_example_draft_len"] = draft_len
                            detail["chat_settings_opened"] = settings
                            detail["chat_model_selected"] = chosen
                            ok = (ok and settings and chosen == "sonnet" and geometry["chat_draft_len"] == 0
                                  and draft_len == len("Find long pauses in this cut")
                                  and "chat_stop" not in editor["geometry"]["targets"]
                                  and not editor["dirty"] and editor["frame"] == state["frame"])
                            ed.drive("resize", 1280, 900)
                            wait_for(lambda: app()["geometry"]["viewport"] == [1280, 900])
                            ed.drive("resize", 840, 560)
                            wait_for(lambda: (g := app()["geometry"])["viewport"] == [840, 560]
                                     and g["drawer_x"] == [left, right])
                            ed.key("escape")
                        else:
                            ed.click_target("drawer_close")
                        wait_for(lambda: app()["geometry"]["drawer_x"] is None)
                        return ok, detail

                    step(name_of_step, ed, drawer_check)
            ed.quit()
            ed = None
        references = ROOT / ".local/ui-ref"
        before = OUT / "before"
        before.mkdir()
        (before / "README.txt").write_text(
            "Historical Plastic round-12 captures, not captures of the exact base commit.\n"
            "The reference editor comparison uses the historical reference-now.png reference.\n"
        )
        for at in (18, 600):
            for size in ("default", "small"):
                reference = references / f"plastic-{at}-{size}.png"
                if reference.is_file():
                    shutil.copyfile(reference, before / reference.name)
        reference = now_reference(references)
        if reference.is_file():
            run("ffmpeg", "-nostdin", "-v", "error", "-i", reference,
                "-i", captures / "18s-1280x900.png", "-filter_complex",
                "[0:v]scale=-2:720,setsar=1[ref];[1:v]scale=-2:720,setsar=1[plastic];[ref][plastic]hstack",
                "-frames:v", "1", "-update", "1", OUT / "reference-vs-plastic.png")
    finally:
        if ed is not None and ed.proc.poll() is None:
            ed.quit()
        PROJECT_NAME, AT = old_name, old_at
        assert hashlib.sha256((source / "project.json").read_bytes()).hexdigest() == digest, "source project changed"


def main():
    previous = {sig: signal.signal(sig, interrupt_proof) for sig in STOP_SIGNALS}
    try:
        return proof_main()
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


@contextmanager
def isolated_library(path):
    previous = os.environ.get("PLASTIC_LIBRARY")
    if ONLY == gui2_project_copy.STEP:
        path = path / "library"
        path.mkdir()
    os.environ["PLASTIC_LIBRARY"] = str(path)
    try:
        yield
    finally:
        if previous is None:
            os.environ.pop("PLASTIC_LIBRARY")
        else:
            os.environ["PLASTIC_LIBRARY"] = previous


@contextmanager
def isolated_workflow_home(path):
    # Invisible socket-driven editors need their own window registry too.
    # Otherwise they and ordinary Plastic windows share sleep and audio leases.
    if ONLY not in IDLE_WORKFLOW_STEPS and os.environ.get("PLASTIC_GUI_INVISIBLE") != "1":
        yield
        return
    home = path / "home"
    home.mkdir()
    previous = os.environ.get("HOME")
    source = os.environ.get("PLASTIC_GUI_SOURCE_HOME")
    if previous and not source:
        os.environ["PLASTIC_GUI_SOURCE_HOME"] = previous
    os.environ["HOME"] = str(home)
    try:
        yield
    finally:
        if previous is None:
            os.environ.pop("HOME", None)
        else:
            os.environ["HOME"] = previous
        if source is None:
            os.environ.pop("PLASTIC_GUI_SOURCE_HOME", None)
        else:
            os.environ["PLASTIC_GUI_SOURCE_HOME"] = source


@contextmanager
def headless_browser(output):
    previous = os.environ.get("PLASTIC_CHROME")
    if previous:
        browser = pathlib.Path(previous).expanduser().resolve()
        if browser.name != "chrome-headless-shell" or not browser.is_file() or not os.access(browser, os.X_OK):
            raise RuntimeError("Set PLASTIC_CHROME to an executable Chromium headless shell.")
    else:
        resolver = (ROOT / "tools/code-render/capture.mjs").as_uri()
        selected = run("node", "--input-type=module", "-e", """
const { browserSelection } = await import(process.argv[1]);
const homes = new Set([process.env.HOME, process.env.PLASTIC_GUI_SOURCE_HOME, process.argv[2]].filter(Boolean));
for (const HOME of homes) {
    const shell = browserSelection({ ...process.env, HOME }, []);
    if (shell.present) {
        console.log(shell.path);
        break;
    }
}
""", resolver, gui3_steps.login_home(), timeout=10).strip()
        # An explicit missing executable fails at render time without falling back
        # to an installed browser or requiring Chromium for non-graphics cases.
        browser = pathlib.Path(selected) if selected else output / "set-PLASTIC_CHROME-to-chrome-headless-shell"
    os.environ["PLASTIC_CHROME"] = str(browser)
    try:
        yield
    finally:
        if previous is None:
            os.environ.pop("PLASTIC_CHROME", None)
        else:
            os.environ["PLASTIC_CHROME"] = previous


def proof_main():
    global OUT, OUTPUT_READY, ONLY, CAPTURE_ONLY
    parser = argparse.ArgumentParser(description=__doc__)
    if not __debug__:
        parser.error("GUI proof requires Python assertions (disable -O and PYTHONOPTIMIZE)")
    parser.add_argument("out", nargs="?")
    parser.add_argument("--only", metavar="STEP", help="stop after the named step, with its prerequisites")
    parser.add_argument("--keep-temp", action="store_true", help="keep the temporary output after a pass")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--bench", action="store_true", help="run the idle-only 10s benchmarks at 18s and 10:00")
    mode.add_argument("--real-project", action="store_true", help="run only the real-project UI checks and captures")
    mode.add_argument("--ui", action="store_true", help="run the isolated editor parity steps")
    args = parser.parse_args()
    if args.only and args.bench:
        parser.error("--bench and --only are mutually exclusive")
    if args.only and args.ui:
        parser.error("--ui and --only are mutually exclusive")
    ONLY = args.only
    if "PLASTIC_GUI_PID_INPUT" in os.environ:
        parser.error("PID-targeted input is disabled: it can activate the editor")
    try:
        require_invisible_bf18()
    except RuntimeError as error:
        parser.error(str(error))
    if ONLY in OPEN_ROW_STEPS.keys() | ROUND_UI_STEPS.keys() | {"w3-menu-save-as", R5_EXPORT_OVERRIDE, bf19_stabilize.STEP, bf21_stale_editor.STEP, editor_exit_log.STEP, *bf22_stabilize_ui.STEPS, *fx_inspector_ui.STEPS} and os.environ.get("PLASTIC_GUI_INVISIBLE") != "1":
        parser.error("this proof requires PLASTIC_GUI_INVISIBLE=1")
    requested_capture_only = os.environ.get("PLASTIC_GUI_CAPTURE_ONLY") == "1"
    CAPTURE_ONLY = ONLY in CAPTURE_ONLY_STEPS or requested_capture_only
    if CAPTURE_ONLY:
        if ONLY not in CAPTURE_ONLY_STEPS | set(ui_steps.CASES) | u1_inspector_actions.SOCKET_STEPS:
            parser.error("capture-only proof requires --only with a named case")
        if ONLY not in CAPTURE_ONLY_STEPS:
            print(f"FAIL {ONLY}: capture-only proof cannot drive this editor workflow", flush=True)
            return 1
    OUTPUT_READY = False
    # Only delete a directory created by this invocation, never one the caller named.
    temporary = args.out is None
    OUT = pathlib.Path(tempfile.mkdtemp(prefix="plastic-gui-proof-")).resolve() if temporary else prepare_output_dir(args.out)
    print(f"GUI proof output: {OUT}", flush=True)
    code = 1
    try:
        with headless_browser(OUT), isolated_library(OUT), isolated_workflow_home(OUT):
            code = run_and_close(args, parser)
        return code
    finally:
        if code == 0 and temporary and not args.keep_temp:
            try:
                shutil.rmtree(OUT)
            except OSError:
                print(f"GUI proof output not fully removed: {OUT}", flush=True)
                raise
            print(f"Removed GUI proof temp directory: {OUT}", flush=True)
        else:
            print(f"Kept GUI proof output: {OUT}", flush=True)


def run_and_close(args, parser):
    try:
        return prepare_and_run(args, parser)
    except FinishedStep as result:
        return 0 if result.args[0] else 1
    finally:
        stop_editors()
        if not INTERRUPTED and OUTPUT_READY and not (OUT / "session.mp4").exists():
            session_video()


def compile_driver(destination):
    cache = os.environ.get("PLASTIC_GUI_SWIFT_MODULE_CACHE")
    cache_args = ["-module-cache-path", cache] if cache else []
    run("swiftc", *cache_args, "-O", "-suppress-warnings", ROOT / "tools/gui-proof/drive.swift",
        "-o", destination, timeout=120)


def prepare_and_run(args, parser):
    global DRIVE, OUTPUT_READY
    require_free_space(OUT)
    require_hid_idle(os.environ)
    if ONLY in IDLE_WORKFLOW_STEPS:
        require_workflow_idle()
    OUTPUT_READY = True
    (OUT / "chat-bin").mkdir()
    for name in (("claude", "codex") if not CAPTURE_ONLY else ()):
        fake = OUT / "chat-bin" / name
        shutil.copyfile(ROOT / "crates/plastic-preview/tests/chat/fake-agent.sh", fake)
        fake.chmod(0o700)
    DRIVE = OUT / "drive"
    compile_driver(DRIVE)
    with watch_activations(DRIVE, OUT / "activation-pids.log"):
        with stable_desktop(DRIVE, "proof run"):
            try:
                return run_proof(args, parser)
            finally:
                stop_editors()


def run_round_ui_step():
    exercise = import_module(ROUND_UI_STEPS[ONLY]).exercise

    def check():
        try:
            return True, exercise(sys.modules[__name__])
        except Exception:
            return False, traceback.format_exc()

    assert not CAPTURE_ONLY
    assert run(BIN / "plastic-preview", "--r4-proof-capability", timeout=5).strip() == "r4-proof"
    step(ONLY, None, check, delay=0, suite=ONLY.split("-", 1)[0])


def run_proof(args, parser):
    if ONLY in ROUND_UI_STEPS:
        run_round_ui_step()
    if ONLY == bf19_stabilize.STEP:
        assert run(BIN / "plastic-preview", "--r4-proof-capability", timeout=5).strip() == "r4-proof"
        step(ONLY, None, lambda: (True, bf19_stabilize.exercise(sys.modules[__name__])),
             delay=0, suite="bf19", screenshot=OUT / "stabilized-viewer.png")
    if ONLY == bf21_stale_editor.STEP:
        step(ONLY, None, lambda: (True, bf21_stale_editor.exercise(sys.modules[__name__])),
             delay=0, suite="bf21", screenshot=OUT / "restart-to-update.png")
    if ONLY == editor_exit_log.STEP:
        step(ONLY, None, lambda: (True, editor_exit_log.exercise(sys.modules[__name__])),
             delay=0, suite="exit-log", screenshot=OUT / f"{ONLY}.png")
    if ONLY in bf22_stabilize_ui.STEPS:
        assert run(BIN / "plastic-preview", "--r4-proof-capability", timeout=5).strip() == "r4-proof"
        step(ONLY, None, lambda: (True, bf22_stabilize_ui.STEPS[ONLY](sys.modules[__name__])),
             delay=0, suite="bf22", screenshot=OUT / f"{ONLY}.png")
    if ONLY in fx_inspector_ui.STEPS:
        assert run(BIN / "plastic-preview", "--r4-proof-capability", timeout=5).strip() == "r4-proof"
        step(ONLY, None, lambda: (True, fx_inspector_ui.STEPS[ONLY](sys.modules[__name__])),
             delay=0, suite="fx", screenshot=OUT / f"{ONLY}.png")
    if ONLY == bf13_seek_scrub.STEP:
        bf13_seek_scrub.run(sys.modules[__name__])
        raise RuntimeError(f"{ONLY} did not record a result")
    if ONLY in bf17_rate_steps.STEPS:
        actions = {
            bf17_rate_steps.RATE_CONTROLS: bf17_rate_steps.controls,
            bf17_rate_steps.RATE_AUDIO_SYNC: bf17_rate_steps.audio_sync,
            bf17_rate_steps.RATE_EXPORT_EQUIVALENCE: bf17_rate_steps.export_equivalence,
        }
        step(ONLY, None, lambda: (True, actions[ONLY](sys.modules[__name__])), suite="bf17-rate")
    if ONLY == r16_playback_steps.STEP:
        step(ONLY, None, lambda: (True, r16_playback_steps.exercise(sys.modules[__name__])), suite="r16")
    if ONLY in CHAT_STEPS:
        assert CAPTURE_ONLY and ONLY in IDLE_WORKFLOW_STEPS
        step(ONLY, None, lambda: (True, CHAT_STEPS[ONLY](sys.modules[__name__])), suite="u2-chat")
    if ONLY in w1_inspector.CASES:
        assert CAPTURE_ONLY and ONLY in IDLE_WORKFLOW_STEPS
        step(ONLY, None, lambda: (True, w1_inspector.CASES[ONLY](sys.modules[__name__])), suite="w1-inspector")
    if ONLY in u3_media_timeline.CASES:
        assert CAPTURE_ONLY and ONLY in IDLE_WORKFLOW_STEPS
        step(ONLY, None, lambda: (True, u3_media_timeline.CASES[ONLY](sys.modules[__name__])), suite="u3-media-timeline")
    if ONLY in W2_STEPS:
        assert CAPTURE_ONLY and ONLY in IDLE_WORKFLOW_STEPS
        step(ONLY, None, lambda: (True, W2_STEPS[ONLY](sys.modules[__name__])), suite="w2-timeline-wiring")
    if ONLY in w3_menus.CASES:
        assert CAPTURE_ONLY and ONLY in IDLE_WORKFLOW_STEPS
        step(ONLY, None, lambda: (True, w3_menus.CASES[ONLY](sys.modules[__name__])), suite="w3-menus")
    if ONLY in OPEN_ROW_STEPS:
        assert CAPTURE_ONLY == (ONLY not in OPEN_ROW_SOCKET_STEPS)
        step(ONLY, None, lambda: (True, OPEN_ROW_STEPS[ONLY](sys.modules[__name__])), suite="open-rows")
    if ONLY == n3_windows_test.STEP:
        return n3_windows_test.run(sys.modules[__name__])
    if ONLY in u1_inspector_actions.CASES:
        return u1_inspector_actions.run(sys.modules[__name__], ONLY)
    if ONLY in gui3_steps.NAMES:
        return gui3_steps.run(sys.modules[__name__], ONLY)
    if ONLY == gui2_project_copy.STEP:
        step(ONLY, None, lambda: (True, gui2_project_copy.exercise(sys.modules[__name__])), suite="gui3")
    if ONLY == "app-focus-request":
        step(ONLY, None, lambda: (True, focus_request(sys.modules[__name__])), suite="gui3")
    if ONLY in r5_gui_steps.NAMES:
        return r5_gui_steps.run(sys.modules[__name__], ONLY)
    if ONLY in r4_live_steps.NAMES:
        return r4_live_steps.run(sys.modules[__name__], ONLY)
    if ONLY in (TRASH_FAILURE, TRASH_RECOVERY):
        check = trash_failure if ONLY == TRASH_FAILURE else trash_recovery
        step(ONLY, None, lambda: check(sys.modules[__name__]), suite="isolated")
        raise RuntimeError("Trash verifier did not record a result")
    if args.ui or ONLY in ui_steps.CASES:
        return ui_steps.run_isolated(sys.modules[__name__], ONLY)
    if ONLY == "layout-inspector-undo-redo-reopen":
        layout_workflow()
        raise RuntimeError(f"layout verifier did not observe {ONLY}")
    if args.bench:
        return bench_fixture()
    if args.real_project or ONLY in REAL_PROJECT_STEPS:
        real_project_ui()
        if ONLY:
            parser.error(f"unknown real-project proof step: {ONLY}")
        return 0 if len(steps) == len(REAL_PROJECT_STEPS) and all(s["ok"] for s in steps) else 1
    if not ONLY:
        real_project_ui()
    run("ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=10", "-f", "lavfi", "-i", "sine=frequency=440:duration=10", "-shortest", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", OUT / "clip.mp4")
    run(BIN / "plastic", "new", OUT / "clip.mp4", "-o", OUT / "p.plastic")

    ed = Editor()
    if ONLY in {"chat-inspector-share-dock", "chat-stream-before-edit",
                "chat-edit-reaches-timeline", "chat-resume-stop-and-reset"}:
        ed.key("t")
        ed.save()
        title = next(item for track in project()["tracks"] for item in track["items"]
                     if item["type"] == "text")
        chat_workflow(ed, title["id"])
        raise RuntimeError(f"chat verifier did not observe {ONLY}")
    if ONLY in {"close-return-saves-and-closes", "close-d-discards-and-closes"}:
        close_workflow(ed)
        raise RuntimeError(f"close verifier did not observe {ONLY}")
    if ONLY in {"chat-model-selection", "chat-skills-toggle"}:
        chat_model_selection(ed)
        raise RuntimeError(f"chat verifier did not observe {ONLY}")
    if ONLY in {"shader-param", "shader-controls-and-slider", "shader-preset-browser"}:
        p = project()
        shader_workflow(ed, p["tracks"][video_row()]["id"])
        raise RuntimeError(f"shader verifier did not observe {ONLY}")
    if ONLY == "locked-track-refuses-delete":
        row = video_row()
        ed.track_control(row, "lock")
        ed.save()
        track = project()["tracks"][row]
        assert track["locked"]
        locked_track_refusal(ed, track["items"][0]["id"])
        raise RuntimeError(f"track verifier did not observe {ONLY}")
    if ONLY == "graphic-source-lint-refusal":
        graphic_workflow(ed)
        raise RuntimeError(f"graphics verifier did not observe {ONLY}")
    clip = lambda: tracks()["Video"]
    # 1. Select the clip by clicking it, then split it at the playhead (4 s) with S.
    ed.drive("click", ed.x(6.0), ed.row_y(video_row()))
    ed.key("s")
    ed.save()
    step("split-at-playhead", ed, lambda: (len(clip()) == 2 and abs(clip()[0]["end"] / 705600000 - AT) < 0.05, [(round(i["start"] / 705600000, 2), round(i["end"] / 705600000, 2)) for i in clip()]))
    # 2. Select the right half and delete it.
    ed.drive("click", ed.x(7.0), ed.row_y(video_row()))
    ed.key("delete")
    ed.save()
    step("delete", ed, lambda: (len(clip()) == 1, f"{len(clip())} item(s) on Video"))
    # 3. Undo brings it back; redo removes it again.
    ed.key("z", "cmd")
    ed.save()
    step("undo", ed, lambda: (len(clip()) == 2, f"{len(clip())} item(s) after undo"))
    ed.key("z", "cmd", "shift")
    ed.save()
    step("redo", ed, lambda: (len(clip()) == 1, f"{len(clip())} item(s) after redo"))
    ed.key("z", "cmd")
    # 4. T adds a title at the playhead; it is selected, so the inspector shows its fields.
    ed.key("t")
    ed.save()
    titles = lambda: [i for i in tracks().get("Titles", []) if i["type"] == "text"]
    step("add-title", ed, lambda: (len(titles()) == 1 and abs(titles()[0]["start"] / 705600000 - AT) < 0.05, titles()[0]["text"] if titles() else "no title"))
    # 5. Increase Scale twice using the inspector.
    ed.click_target("scale_increase")
    ed.click_target("scale_increase")
    ed.save()
    wait_for(lambda: abs(titles()[0]["look"]["transform"]["scale"] - 1.1) < 1e-6)
    step("inspector-scale", ed, lambda: (abs(titles()[0]["look"]["transform"]["scale"] - 1.1) < 1e-6, f"scale {titles()[0]['look']['transform']['scale']}"))
    ed.key("z", "cmd")
    ed.save()
    assert abs(titles()[0]["look"]["transform"]["scale"] - 1.05) < 1e-6
    ed.key("z", "cmd", "shift")
    ed.save()
    assert abs(titles()[0]["look"]["transform"]["scale"] - 1.1) < 1e-6
    compact_workspace(ed, lambda: titles()[0])
    # 6. Drag the title 1 s to the right.
    title_row = [t["name"] for t in project()["tracks"]].index("Titles")
    ed.drive("drag", ed.x(AT + 1.5), ed.row_y(title_row), ed.x(AT + 2.5), ed.row_y(title_row))
    wait_for(lambda: app()["dirty"])
    ed.save()
    wait_for(lambda: abs(titles()[0]["start"] / 705600000 - (AT + 1.0)) < 0.15)
    step("drag-move", ed, lambda: (abs(titles()[0]["start"] / 705600000 - (AT + 1.0)) < 0.15, f"title starts at {titles()[0]['start'] / 705600000:.2f} s"))
    # 7. Trim the title's right edge 1 s shorter.
    end = titles()[0]["end"] / 705600000
    trim_x, trim_y = ed.x(end - 1.0) - 2, ed.row_y(title_row)
    ed.drive("drag-hold", ed.x(end) - 2, trim_y, trim_x, trim_y)
    draft = None

    def trim_draft_check():
        nonlocal draft
        state = app()
        draft = state["geometry"]["timeline"]["trim_preview"]
        return (draft is not None
                and abs(draft["at"] - (end - 1.0)) < 0.08 and abs(draft["delta"] + 1.0) < 0.08
                and not state["dirty"] and titles()[0]["end"] / 705600000 == end, draft)

    step("trim-draft", ed, trim_draft_check)
    ed.drive("release", trim_x, trim_y)
    ed.save()
    step("trim-end", ed, lambda: (abs((titles()[0]["end"] - titles()[0]["start"]) / 705600000 - 2.0) < 0.15, f"title lasts {(titles()[0]['end'] - titles()[0]['start']) / 705600000:.2f} s"))
    assert draft is not None and abs(titles()[0]["end"] / 705600000 - draft["at"]) < 0.001
    ed.drive("click", ed.x(5.5), app()["geometry"]["timeline"]["ruler_y"])
    wait_for(lambda: abs(app()["playhead"] - 5.5) < 0.08)
    ed.click_target("trim_end")
    ed.save()
    trimmed = titles()[0]["end"] / 705600000
    ed.key("z", "cmd")
    ed.save()
    ed.click_target("split_tool")
    ed.save()
    step("pointer-trim-and-split", ed, lambda: (
        len(titles()) == 2 and abs(trimmed - 5.5) < 0.08
        and abs(titles()[0]["end"] / 705600000 - trimmed) < 0.08,
        {"trimmed_end": trimmed, "parts": [t["end"] / 705600000 for t in titles()]}))
    ed.key("z", "cmd")
    ed.save()
    ed.click_target("split_mode")
    sx, sy = ed.x(5.5), ed.row_y(title_row)
    ed.drive("move", sx, sy)
    cut = wait_for(lambda: app()["geometry"]["timeline"]["split_preview"])
    step("split-draft", ed, lambda: (
        abs(cut["at"] - 5.5) < 0.025 and cut["item"] == titles()[0]["id"]
        and not app()["dirty"] and len(titles()) == 1, cut))
    ed.drive("click", sx, sy)
    ed.save()
    assert len(titles()) == 2 and abs(titles()[0]["end"] / 705600000 - cut["at"]) < 0.001
    ed.click_target("split_mode")
    ed.key("z", "cmd")
    ed.save()
    chat_workflow(ed, titles()[0]["id"])
    chat_model_selection(ed)
    # 8. Export from the dialog and cancel only after encoding has real progress.
    out_mp4 = (OUT / "p.plastic").with_suffix(".mp4")
    ed.click_target("title_export")
    ed.click_target("export_size")
    ed.key("return")
    assert app()["exporting"] is None and "export_size" in app()["geometry"]["targets"], "Return on a settings button must not start export"
    # Encode at 1080p60 so the visible progress can be captured before the
    # button disappears. A source-size export can finish during screencapture.
    for _ in range(4):
        ed.drive("key", "s")
    ed.drive("key", "f")
    ed.drive("key", "f")
    ed.click_target("export_go")
    encoding = wait_for(lambda: (state if (state := app()).get("exporting") and state["exporting"].get("stage") == "video" and state["exporting"]["progress"] > 0
                                 and {"export_progress", "export_cancel"} <= state["geometry"]["targets"].keys() else None), seconds=90)
    step("export-encoding", ed, lambda: (encoding["exporting"]["percent"] >= 15 and encoding["exporting"]["elapsed"] > 0, encoding["exporting"]), delay=0)
    ed.drive("click", *encoding["geometry"]["targets"]["export_cancel"], prime=False)
    ui_steps.click_export_confirmation(sys.modules[__name__], ed, "export_confirm_cancel")
    wait_for(lambda: app()["exporting"] is None, seconds=30)
    wait_for(lambda: {"export_outcome", "export_done"} <= app()["geometry"]["targets"].keys())
    step("export-cancel", ed, lambda: (
        app()["status"] == "export cancelled" and not out_mp4.exists() and not list(OUT.glob("*.partial"))
        and {"export_outcome", "export_done"} <= app()["geometry"]["targets"].keys(),
        f"encoding progress {encoding['exporting']['progress']:.3f}; {app()['status']}"))
    ed.close_export_result()
    ed.click_target("title_export")
    ed.click_target("export_go")
    wait_for(lambda: (p := app()["exporting"]) and p["stage"] == "video", seconds=90)
    with out_mp4.open("xb") as other_writer:
        other_writer.write(b"unrelated file")
    wait_for(lambda: app()["exporting"] is None, seconds=90)
    wait_for(lambda: {"export_outcome", "export_done"} <= app()["geometry"]["targets"].keys())
    step("export-failure-in-popover", ed, lambda: (
        out_mp4.read_bytes() == b"unrelated file" and not list(OUT.glob(".plastic-export-*"))
        and "export failed" in app()["status"] and "export_reveal" not in app()["geometry"]["targets"],
        app()["status"]))
    ed.close_export_result()
    out_mp4.unlink()
    # Export path: type a file name in the prompt, finish it, refuse to replace it, and a cancelled replacement keeps it.
    first = OUT / "first.mp4"
    ed.key("e", "cmd")
    ed.click_target("export_path")
    ed.dialog_text(str(first))
    ed.click_target("export_go")
    wait_for(lambda: first.exists() and app()["exporting"] is None, seconds=180)
    digest = hashlib.sha256(first.read_bytes()).hexdigest()
    wait_for(lambda: {"export_outcome", "export_reveal", "export_done"} <= app()["geometry"]["targets"].keys())
    step("export-path-finished", ed, lambda: (first.exists() and not list(OUT.glob("*.partial")) and app()["status"].startswith("exported"), app()["status"]))
    ed.close_export_result()
    ed.key("e", "cmd")
    ed.click_target("export_go")
    step("export-replace-needs-confirm", ed, lambda: (
        "already exists" in (app().get("status") or "") and app()["exporting"] is None
        and {"export_replace", "export_dismiss"} <= app()["geometry"]["targets"].keys()
        and hashlib.sha256(first.read_bytes()).hexdigest() == digest, app()["status"]))
    ed.click_target("export_dismiss")
    step("export-replace-dismisses-without-write", ed, lambda: (
        app()["exporting"] is None and "export_replace" not in app()["geometry"]["targets"]
        and hashlib.sha256(first.read_bytes()).hexdigest() == digest, "Original output is unchanged"))
    ed.key("e", "cmd")
    ed.click_target("export_go")
    ed.click_target("export_replace")
    wait_for(lambda: (state if (state := app()).get("exporting") and state["exporting"].get("stage") == "video" and state["exporting"]["progress"] > 0 else None), seconds=90)
    ed.drive("key", "escape")
    ui_steps.click_export_confirmation(sys.modules[__name__], ed, "export_confirm_cancel")
    wait_for(lambda: app()["exporting"] is None, seconds=30)
    step("export-cancel-keeps-earlier-file", ed, lambda: (hashlib.sha256(first.read_bytes()).hexdigest() == digest and not list(OUT.glob("*.partial")) and app()["status"] == "export cancelled", app()["status"]))
    ed.close_export_result()

    title_id = titles()[0]["id"]
    command("seek", at=5.5)
    command("select", item=title_id)

    # External CLI change while clean: reloaded content must survive an editor save.
    run(BIN / "plastic", "set", OUT / "p.plastic", title_id, json.dumps({"text": "External title"}))
    wait_for(lambda: app()["status"] == "reloaded external edits")
    ed.save()
    step("external-edit-survives-save", ed, lambda: (titles()[0]["text"] == "External title", titles()[0]["text"]))

    # Dirty but disjoint: a local title scale and an external video name both survive.
    ed.click_target("scale_increase")
    wait_for(lambda: app()["dirty"])
    run(BIN / "plastic", "set", OUT / "p.plastic", clip()[0]["id"], json.dumps({"name": "External clip"}))
    wait_for(lambda: app()["status"] == "reloaded external edits")
    ed.save()
    wait_for(lambda: abs(titles()[0]["look"]["transform"]["scale"] - 1.15) < 1e-6)
    step("disjoint-live-merge", ed, lambda: (clip()[0]["name"] == "External clip" and abs(titles()[0]["look"]["transform"]["scale"] - 1.15) < 1e-6, {"clip": clip()[0]["name"], "scale": titles()[0]["look"]["transform"]["scale"]}))

    # Same item changed on both sides: ordinary save must not write project.json.
    ed.click_target("scale_increase")
    wait_for(lambda: app()["dirty"])
    run(BIN / "plastic", "set", OUT / "p.plastic", title_id, json.dumps({"text": "Conflicting title"}))
    wait_for(lambda: "changed outside plastic" in (app().get("status") or ""))
    before_conflict = (OUT / "p.plastic" / "project.json").read_bytes()
    ed.save(wait=False)
    step("conflicting-save-refused", ed, lambda: ((OUT / "p.plastic" / "project.json").read_bytes() == before_conflict and app()["dirty"] and "⌘R takes theirs" in app()["status"], app()["status"]))
    ed.key("s", "cmd", "shift")
    wait_for(lambda: not app()["dirty"])
    wait_for(lambda: abs(titles()[0]["look"]["transform"]["scale"] - 1.2) < 1e-6)
    step("conflict-keep-yours", ed, lambda: (titles()[0]["text"] == "External title" and abs(titles()[0]["look"]["transform"]["scale"] - 1.2) < 1e-6 and clip()[0]["name"] == "External clip", {"title": titles()[0]["text"], "scale": titles()[0]["look"]["transform"]["scale"]}))
    # The button and ⌘R both keep unrelated local and external edits.
    for n, title in enumerate(("Outside title", "Conflicting title"), start=1):
        command("seek", at=float(n))
        ed.click_target("scale_increase")
        ed.key("m")
        wait_for(lambda: app()["dirty"])
        run(BIN / "plastic", "set", OUT / "p.plastic", clip()[0]["id"], json.dumps({"name": f"Outside clip {n}"}))
        run(BIN / "plastic", "set", OUT / "p.plastic", title_id, json.dumps({"text": title}))
        wait_for(lambda: "changed outside plastic" in (app().get("status") or ""))
        if n == 1:
            ed.click_target("take_theirs")
        else:
            ed.key("r", "cmd")
        wait_for(lambda: (app().get("status") or "").startswith("took theirs"))
        after_r = app()
        assert after_r["dirty"], "taking theirs discarded the unrelated local marker"
        ed.save()
        assert titles()[0]["text"] == title and clip()[0]["name"] == f"Outside clip {n}"
        assert abs(titles()[0]["look"]["transform"]["scale"] - 1.2) < 1e-6
        assert [m["at"] for m in project()["markers"]] == [i * 705600000 for i in range(1, n + 1)]
    markers = lambda: [m["id"] for m in project().get("markers", [])]
    step("take-theirs-keeps-unrelated-edits", ed, lambda: (after_r["dirty"] and titles()[0]["text"] == "Conflicting title" and abs(titles()[0]["look"]["transform"]["scale"] - 1.2) < 1e-6 and clip()[0]["name"] == "Outside clip 2" and len(markers()) == 2, {"dirty_after_r": after_r["dirty"], "title": titles()[0]["text"], "scale": titles()[0]["look"]["transform"]["scale"], "clip": clip()[0]["name"], "markers": markers()}))
    # Later marker steps expect none: remove it from outside.
    remove_path = OUT / "remove-marker-ops.json"
    remove_path.write_text(json.dumps([{"op": "remove_marker", "id": marker} for marker in markers()]))
    run(BIN / "plastic", "edit", OUT / "p.plastic", "--ops", remove_path)
    wait_for(lambda: app()["status"] == "reloaded external edits" and not project().get("markers"))

    # Keyframe uses the visible Motion panel button, not a direct edit of the project.
    command("seek", at=titles()[0]["start"] / 705600000 + 0.5)
    command("select", item=title_id)
    ed.click_target("motion_panel")
    ed.click_target("motion_keyframe")
    ed.save()
    wait_for(lambda: len(titles()[0]["look"]["keyframes"]) == 4 and all(abs(k["keyframes"][0]["time"] / 705600000 - 0.5) < 0.05 for k in titles()[0]["look"]["keyframes"]))
    step("add-keyframe", ed, lambda: ({k["property"] for k in titles()[0]["look"]["keyframes"]} == {"x", "y", "scale", "opacity"} and all(abs(k["keyframes"][0]["time"] / 705600000 - 0.5) < 0.05 for k in titles()[0]["look"]["keyframes"]), titles()[0]["look"]["keyframes"]))
    ed.click_target("transition_next_0")
    ed.click_target("transition_longer_0")
    ed.save()
    step("transition-panel", ed, lambda: (titles()[0]["look"]["transition_in"]["preset"] == "fade" and abs(titles()[0]["look"]["transition_in"]["duration"] / 705600000 - 0.6) < 0.001, titles()[0]["look"]["transition_in"]))
    ed.key("escape")

    command("select", item=clip()[0]["id"])
    ed.key("g")
    wait_for(lambda: "active_colour_panel" in app()["geometry"]["targets"])
    stage = app()["geometry"]["picture"]
    ed.click_target("motion_panel")
    wait_for(lambda: "active_motion_panel" in app()["geometry"]["targets"])
    ed.click_target("keys_editor")
    wait_for(lambda: "active_keys_editor" in app()["geometry"]["targets"])
    ed.click_target("colour_panel")
    step("inspector-tabs-keep-stage", ed, lambda: (
        "active_colour_panel" in app()["geometry"]["targets"] and app()["geometry"]["picture"] == stage,
        app()["geometry"]["picture"]))
    ed.click_target("colour_increase_0")
    ed.save()
    step("colour-slider", ed, lambda: (abs(clip()[0]["look"]["color"]["sliders"]["exposure"] - 0.1) < 1e-6, clip()[0]["look"]["color"]["sliders"]))
    command("seek", at=3)
    wait_for(lambda: app()["shown_frame"] == app()["frame"])
    light_before = OUT / "colour-before-drag.png"
    light_during = OUT / "colour-during-drag.png"
    ed.drive("shot", light_before)
    sx, sy = app()["geometry"]["targets"]["colour_0_slider"]
    slider_max, _ = app()["geometry"]["targets"]["colour_0_slider_max"]
    assert slider_max - sx >= 28, "the slider needs at least 56 points of travel"
    # Exposure spans -5 to +5; preserve the existing +2.5 checkpoint.
    drag_x = sx + (slider_max - sx) / 2
    try:
        ed.drive("drag-hold", sx, sy, drag_x, sy)
        ed.settle()
        wait_for(lambda: app()["shown_frame"] == app()["frame"])
        ed.drive("shot", light_during)
        before_release = not app()["dirty"] and clip()[0]["look"]["color"]["sliders"]["exposure"] == 0.1
    finally:
        ed.drive("release", drag_x, sy)
    def viewer_digest(path):
        return run("ffmpeg", "-nostdin", "-v", "error", "-i", path, "-vf", "crop=iw/6:ih/8:iw/3:ih/4", "-f", "md5", "-")
    ed.save()
    step("colour-drag-previews-before-release", ed, lambda: (
        before_release and viewer_digest(light_before) != viewer_digest(light_during)
        and abs(clip()[0]["look"]["color"]["sliders"]["exposure"] - 2.5) < 0.16,
        clip()[0]["look"]["color"]["sliders"]))
    after_drag = clip()[0]["look"]["color"]["sliders"]["exposure"]
    ed.click_target("colour_0_value")
    ed.key("z", "cmd")
    ed.save()
    assert clip()[0]["look"]["color"]["sliders"]["exposure"] == 0.1, "one undo must undo the entire drag"
    ed.key("z", "cmd", "shift")
    ed.save()
    assert clip()[0]["look"]["color"]["sliders"]["exposure"] == after_drag
    sx, sy = app()["geometry"]["targets"]["colour_0_slider"]
    try:
        ed.drive("drag-hold", sx, sy, sx - 18, sy)
        ed.key("escape")
    finally:
        ed.drive("release", sx - 18, sy)
    assert not app()["dirty"] and "colour_0_slider" in app()["geometry"]["targets"]
    ed.key("z", "cmd")
    ed.save()
    assert clip()[0]["look"]["color"]["sliders"]["exposure"] == 0.1, "cancel must not add an undo step"
    ed.click_target("colour_0_value")
    ed.drive("text", "-0,75")
    ed.key("return")
    ed.save()
    step("colour-field-accepts-typed-value", ed, lambda: (
        clip()[0]["look"]["color"]["sliders"]["exposure"] == -0.75,
        clip()[0]["look"]["color"]["sliders"]))
    before_split = len(clip())
    ed.click_target("colour_0_value")
    ed.key("b")
    wait_for(lambda: app()["geometry"]["timeline"]["split_mode"])
    ed.key("b")
    wait_for(lambda: not app()["geometry"]["timeline"]["split_mode"])
    ed.click_target("colour_0_value")
    ed.key("s")
    ed.save()
    assert len(clip()) == before_split + 1, "S in a numeric field must still split the selected clip"
    ed.key("z", "cmd")
    ed.save()
    ed.click_target("colour_0_value")
    ed.key("delete")
    assert not app()["dirty"], "Delete edits the numeric text while entry is active"
    ed.key("escape")
    step("numeric-escape-reverts", ed, lambda: (
        not app()["dirty"] and clip()[0]["look"]["color"]["sliders"]["exposure"] == -0.75,
        clip()[0]["look"]["color"]["sliders"]))
    ed.key("delete")
    ed.save()
    assert len(clip()) == before_split - 1, "Delete must return to the timeline after Escape"
    ed.key("z", "cmd")
    ed.save()
    ed.key("escape")

    # Add a word-timed caption fixture through the public edit CLI while the editor is open.
    caption = {"id":"proof-caption","name":"Caption","start":3528000000,"end":5644800000,"type":"caption","text":"one two three four","style":{"preset":"classic","position":"bottom","highlight":"#FFD23F"},"words":[{"text":word,"start":n*529200000,"end":(n+1)*529200000} for n, word in enumerate(["one","two","three","four"])]}
    caption_track = next((t for t in project()["tracks"] if t["kind"] == "caption"), None)
    ops = []
    if caption_track is None:
        caption_track = {"id":"proof-captions", "name":"Captions"}
        ops.append({"op":"add_track", **caption_track, "kind":"caption", "index":0})
    ops.append({"op":"insert","track":caption_track["id"],"item":caption})
    ops_path = OUT / "captions-ops.json"
    ops_path.write_text(json.dumps(ops))
    run(BIN / "plastic", "edit", OUT / "p.plastic", "--ops", ops_path)
    wait_for(lambda: app()["status"] == "reloaded external edits")
    command("select", item="proof-caption")
    ed.key("c")
    ed.edit_target("caption_preset_next")
    ed.save()
    captions = lambda: next(t["items"] for t in project()["tracks"] if t["id"] == caption_track["id"])
    step("caption-preset-panel", ed, lambda: (captions()[0]["style"]["preset"] == "subtitle", captions()[0]["style"]["preset"]))
    ed.click_target("caption_words_less")
    ed.click_target("pos-top")
    ed.save()
    wait_for(lambda: [len(s["words"]) for s in captions()[0]["style"]["segments"]] == [3, 1] and captions()[0]["style"]["position"] == "top")
    step("caption-words-and-position", ed, lambda: ([len(s["words"]) for s in captions()[0]["style"]["segments"]] == [3, 1] and captions()[0]["style"]["position"] == "top" and captions()[0]["words"] == caption["words"], captions()[0]["style"]))
    ed.key("escape")
    canvas_workflow(ed, title_id, caption_track["id"])
    command("seek", at=5.5)

    # Browser cell at the top left; its thumbnail is generated in the background.
    wait_for(lambda: list((OUT / "p.plastic" / ".plastic" / "media").glob("*.png")))
    command("seek", at=5.5)
    before_count = sum(len(t["items"]) for t in project()["tracks"])
    selected_clip = app()["selection"]
    ed.browser_cell()
    wait_for(lambda: app()["browser_selection"])
    step("media-browser-select", ed, lambda: (
        app()["selection"] == selected_clip and not app()["dirty"]
        and sum(len(t["items"]) for t in project()["tracks"]) == before_count, app()["browser_selection"]))
    ed.hover_target("split_tool", "Split at playhead (S)")
    ed.drive("shot", OUT / "hover-toolbar.png")
    ed.drive("move", app()["geometry"]["timeline"]["track_controls_x"]["lock"], ed.row_y(video_row()))
    wait_for(lambda: "tooltip:Lock track" in app()["geometry"]["targets"])
    ed.drive("shot", OUT / "hover-track.png")
    ed.hover_target("rail_0", "Library")
    step("hover-library-tooltip", ed, lambda: ("tooltip:Library" in app()["geometry"]["targets"], "Library"))
    ed.click_target("library_menu_0")
    ed.click_target("library_insert_0")
    wait_for(lambda: app()["dirty"])
    ed.save()
    wait_for(lambda: sum(len(t["items"]) for t in project()["tracks"]) == before_count + 1)
    step("media-browser-add", ed, lambda: (sum(len(t["items"]) for t in project()["tracks"]) == before_count + 1 and any(i["id"] == app()["selection"] and abs(i["start"] / 705600000 - 5.5) < 0.04 for t in project()["tracks"] for i in t["items"]), {"items": sum(len(t["items"]) for t in project()["tracks"]), "selection": app()["selection"]}))

    wavefile = wait_for_waveform(OUT / "p.plastic" / ".plastic" / "media")
    step("waveform-cache", ed, lambda: (wavefile.is_file(), str(wavefile)))
    ed.quit()
    ed = Editor()
    extended_workflow(ed, title_id, "proof-caption")
    close_workflow(ed)
    revs = run(BIN / "plastic", "history", OUT / "p.plastic")
    layout_workflow()
    replacement_voice_move()
    if ONLY:
        raise RuntimeError(f"unknown GUI proof step: {ONLY}")
    return finish_full_proof(revs)


def finish_full_proof(revs):
    original = steps[:]
    legacy = [s for s in original if s["step"] not in UI_STEPS]
    isolated_ok = ui_steps.run_isolated(sys.modules[__name__], None) == 0
    isolated = steps[len(original):]
    session_video()
    report = {"passed": sum(s["ok"] for s in steps), "of": len(steps), "steps": steps,
              "legacy_passed": sum(s["ok"] for s in legacy), "legacy_of": len(legacy),
              "isolated_passed": sum(s["ok"] for s in isolated), "isolated_of": len(isolated),
              "session":str(OUT/"session.mp4"), "history": json.loads(revs) if revs.strip().startswith("{") else revs}
    (OUT / "report.json").write_text(json.dumps(report, indent=2))
    print(f"{report['passed']}/{report['of']} steps passed; screenshots and report.json in {OUT}")
    return 0 if (isolated_ok and len(original) == EXPECTED_STEPS and len(legacy) == LEGACY_STEPS
                 and report["passed"] == report["of"]) else 1


if __name__ == "__main__":
    sys.exit(main())
