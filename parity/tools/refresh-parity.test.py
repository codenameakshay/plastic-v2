"""Run the macOS refresh script in a scratch checkout without network or GUI."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


BEFORE = (
    b"# Scratch status\n\n<!-- parity:start -->\n![Parity](docs/parity.svg)\n\n"
    b"12 verified overall\nworkflow-critical: 0/1 verified\n<!-- parity:end -->\n"
)
AFTER = BEFORE.replace(b"0/1 verified", b"1/1 verified")
FENCED_BEFORE = BEFORE.replace(
    b"12 verified overall\n", b"~~~text\nworkflow-critical: 4/5 verified\n~~~\n12 verified overall\n"
).replace(b"\n", b"\r\n")
VERIFIER = "gui-proof:edit"
SVG = b"<svg/>\n"


def executable(path, contents):
    path.write_text(contents)
    path.chmod(0o700)


def run_case(source, scenario):
    with tempfile.TemporaryDirectory(prefix="plastic-refresh-test-") as directory:
        root = Path(directory)
        for name in (".local", "bin", "docs", "home", "library", "parity/obligations", "target/release", "tools/code-render/node_modules"):
            (root / name).mkdir(parents=True)
        isolated = dict(os.environ, HOME=str(root / "home"), PLASTIC_LIBRARY=str(root / "library"))
        shutil.copyfile(source, root / ".local/refresh-parity.sh")
        baseline = FENCED_BEFORE if scenario in {"stale", "carried"} else BEFORE
        with_pending = baseline.replace(b"0/1 verified", b"0/1 verified (1 pending GUI proof)")
        if scenario == "carried":
            baseline = with_pending
        elif scenario == "failed":
            baseline = AFTER
        (root / "parity/STATUS.md").write_bytes(baseline)
        (root / "docs/parity.svg").write_bytes(SVG)
        (root / "parity/workflow-critical.json").write_text('{"ids":{"cli.edit":"used"}}')
        verifier = "node:proof.test.mjs::edit" if scenario in {"carried-non-gui", "timed-out", "failed"} else VERIFIER
        (root / "parity/obligations/cli.json").write_text(json.dumps([
            {"id": "cli.edit", "status": "verified", "verifiers": [{"id": verifier}]}
        ]))

        def git(*args):
            return subprocess.check_output(["git", *args], cwd=root, env=isolated, text=True).strip()

        git("init", "-q", "-b", "main")
        git("config", "user.name", "Scratch proof")
        git("config", "user.email", "scratch@example.invalid")
        git("config", "commit.gpgSign", "false")
        git("config", "core.hooksPath", "/dev/null")
        git("add", "--", "parity/STATUS.md", "docs/parity.svg")
        git("commit", "-qm", "seed scratch status")
        initial_head = git("rev-parse", "HEAD")

        # Neither the script's pull nor its push can leave this checkout.
        executable(root / "bin/perl", """#!/bin/zsh
set -euo pipefail
[[ $1 == -e && $3 == git && ($4 == pull || $4 == push) ]]
print -r -- "$4" >> net.log
""")
        executable(root / "bin/ioreg", "#!/bin/zsh\nset -euo pipefail\nprint 'HIDIdleTime 0'\n")
        executable(root / "bin/df", "#!/bin/zsh\nset -euo pipefail\nprint 'header\\ndata 200 100 100'\n")
        executable(root / "bin/taskpolicy", """#!/bin/zsh
set -euo pipefail
shift 4
case "$1" in
  cargo) [[ $2 == build ]] ;;
  ./target/release/plastic) exec "$@" ;;
  *) exit 9 ;;
esac
""")
        executable(root / "bin/python3", """#!/bin/zsh
set -euo pipefail
"$FIXTURE_PYTHON" "$@"
if [[ $FIXTURE_SCENARIO == late-relink && $3 != summary ]]; then
  print '# changed after report validation' >> target/release/plastic-preview
fi
""")
        executable(root / "target/release/plastic-preview", "#!/bin/zsh\nset -euo pipefail\nexit 19\n")
        executable(root / "target/release/plastic", f"#!{sys.executable}\n" + '''
import json
import os
from pathlib import Path
import sys

args = sys.argv[1:]
assert args[0] == "parity" and "--critical" in args and "--svg" not in args
pending = Path(args[args.index("--readme") + 1])
assert pending.resolve() != Path("parity/STATUS.md").resolve(), pending
scenario = os.environ["FIXTURE_SCENARIO"]
assert args[args.index("--gui") + 1] == os.environ.get("CRITICAL_GUI", "auto")
assert args[args.index("--jobs") + 1] == "4"
baseline = pending.read_bytes()
readme = baseline.replace(b"0/1 verified (1 pending GUI proof)", b"0/1 verified")
readme = readme.replace(b"0/1 verified", b"1/1 verified")
if scenario == "stale":
    readme = baseline.replace(b"0/1 verified", b"0/1 verified (1 pending GUI proof)")
elif scenario in {"failed", "timed-out", "cli-error"}:
    readme = baseline.replace(b"1/1 verified", b"0/1 verified")
if scenario == "changed-summary":
    readme = readme.replace(b"12 verified overall", b"13 verified overall")
pending.write_bytes(readme)
if scenario == "relinked":
    with Path("target/release/plastic-preview").open("a") as preview:
        preview.write("# relinked during parity\\n")
execution = {"skipped": "not-run", "stale": "not-run", "carried": "carried", "carried-non-gui": "carried"}.get(scenario, "ran")
outcome = {"skipped": "skipped", "stale": "stale-gui", "not-runnable": "not-runnable",
           "timed-out": "failed", "failed": "failed"}.get(scenario, "passed")
status = "open" if scenario in {"stale", "timed-out", "failed"} else "verified"
receipt = {"execution": execution, "outcome": outcome}
if execution == "carried":
    receipt.update(carried_from={"id": "fixture", "date": "2026-11-22", "unix_seconds": 1}, receipt_age_seconds=5)
if scenario == "cli-error":
    # The CLI does not emit a publishable JSON report for an unwitnessed failure.
    sys.exit(1)
print(json.dumps({
    "mode": "critical", "area_filter": None, "id_filter": None,
    "counts": {"verified": int(status == "verified"), "partial": 0, "open": int(status == "open"), "excluded": 0},
    "items": [{"id": "cli.edit", "effective_status": status, "pending_gui": scenario == "stale"}],
    "verifiers": {os.environ["FIXTURE_VERIFIER"]: receipt},
    "witnessed_failures": [os.environ["FIXTURE_VERIFIER"]] if scenario == "failed" else [],
}))
''')

        env = dict(isolated, PATH=f"{root / 'bin'}:{os.environ['PATH']}", CRITICAL="1",
                   FIXTURE_PYTHON=sys.executable, FIXTURE_SCENARIO=scenario, FIXTURE_VERIFIER=verifier)
        env.pop("FAST", None)
        env.pop("CRITICAL_GUI", None)
        if scenario in {"stale", "carried"}:
            env["CRITICAL_GUI"] = "carry"
        run = subprocess.run(["/bin/zsh", ".local/refresh-parity.sh"], cwd=root,
                             env=env, text=True, capture_output=True, timeout=30)
        output = run.stdout + run.stderr
        assert (root / "docs/parity.svg").read_bytes() == SVG, output
        if scenario in {"success", "stale", "carried", "failed"}:
            assert run.returncode == 0, output
            expected = {
                "success": AFTER, "stale": with_pending,
                "carried": FENCED_BEFORE.replace(b"0/1 verified", b"1/1 verified"),
                "failed": BEFORE,
            }[scenario]
            assert (root / "parity/STATUS.md").read_bytes() == expected, output
            assert (git("rev-parse", "HEAD") != initial_head) == (expected != baseline), output
            assert (root / "net.log").read_text() == ("pull\npush\n" if expected != baseline else "pull\n"), output
        else:
            reason = {
                "skipped": "verifiers did not run",
                "not-runnable": "verifiers did not run",
                "carried-non-gui": "verifiers did not run",
                "timed-out": "verifiers did not run",
                "cli-error": "parity report failed validation",
                "relinked": "release binaries changed during parity",
                "late-relink": "release binaries changed before publication",
                "changed-summary": "staged status file does not match the critical proof",
            }[scenario]
            assert run.returncode == 1 and reason in output, output
            assert (root / "parity/STATUS.md").read_bytes() == baseline, output
            assert git("rev-parse", "HEAD") == initial_head, output
            assert (root / "net.log").read_text() == "pull\n", output
        print(f"{scenario}: {'published only the critical line' if run.returncode == 0 else reason}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("script", type=Path)
    cases = ("skipped", "not-runnable", "carried-non-gui", "timed-out", "cli-error",
             "relinked", "late-relink", "changed-summary", "success", "stale", "carried", "failed")
    parser.add_argument("cases", metavar="case", nargs="*", default=cases)
    args = parser.parse_args()
    for scenario in args.cases:
        run_case(args.script, scenario)
