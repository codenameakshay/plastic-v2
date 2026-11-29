"""Test the nightly branch and PR without network, Cargo, or GUI access."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def executable(path, body):
    path.write_text(body)
    path.chmod(0o700)


def test_nightly():
    source = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory(prefix="plastic-nightly-test-") as tmp:
        root = Path(tmp)
        main = root / "repo"
        nightly = root / "nightly"
        fake = root / "bin"
        home = root / "home"
        library = root / "library"
        for directory in (main / "parity/tools", main / "parity/obligations",
                          fake, home, library):
            directory.mkdir(parents=True)
        env = dict(os.environ, HOME=str(home), PLASTIC_LIBRARY=str(library),
                   PATH=f"{fake}:{os.environ['PATH']}", NIGHTLY_TEST_ROOT=tmp,
                   PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS="17")
        env.pop("GIT_DIR", None)
        env.pop("GIT_WORK_TREE", None)

        def git(*args, cwd=main):
            return subprocess.check_output(["git", *args], cwd=cwd, env=env, text=True).strip()

        tools = main / "parity/tools"
        for name in ("nightly-parity.sh", "nightly-ledger.py", "refresh-parity.sh"):
            shutil.copyfile(source / name, tools / name)
        (main / ".gitignore").write_text("/target/\n/.local/\n/tools/code-render/node_modules/\n")
        (main / "README.md").write_text("Original README\n")
        rows = [{"id": f"cli.{key}", "status": status, "verifiers": [{"id": f"node:file::{key}"}]}
                for key, status in (("pass", "verified"), ("fail", "verified"),
                                    ("timeout", "verified"), ("missing", "verified"), ("open", "open"),
                                    ("excluded", "excluded"), ("deliberate", "deliberate"))]
        ledger = Path("parity/obligations/cli.json")
        (main / ledger).write_text(json.dumps(rows, indent=2) + "\n")
        git("init", "-q", "-b", "main")
        git("config", "user.name", "Nightly fixture")
        git("config", "user.email", "nightly@example.invalid")
        git("config", "commit.gpgSign", "false")
        git("config", "core.hooksPath", "/dev/null")
        git("add", ".")
        git("commit", "-qm", "seed")
        base = git("rev-parse", "HEAD")
        git("update-ref", "refs/remotes/origin/main", base)
        git("worktree", "add", "--detach", str(nightly), base)
        (nightly / ".local").symlink_to(root / "fixtures", target_is_directory=True)
        (root / "fixtures").mkdir()
        (nightly / "tools/code-render/node_modules").mkdir(parents=True)
        (nightly / "target/release").mkdir(parents=True)
        executable(fake / "ioreg", "#!/bin/zsh\nset -euo pipefail\nprint 'HIDIdleTime 900000000000'\n")
        executable(fake / "df", "#!/bin/zsh\nset -euo pipefail\nprint 'header\\ndata 200 100 100'\n")
        executable(fake / "taskpolicy", """#!/bin/zsh
set -euo pipefail
[[ $1 == -b && $2 == nice && $5 == cargo && $6 == build ]]
print -r -- "build" >> "$NIGHTLY_TEST_ROOT/calls"
""")
        executable(fake / "perl", """#!/bin/zsh
set -euo pipefail
[[ $1 == -e ]]
shift 2
case "$1 $2" in
  "git fetch") [[ $5 == refs/heads/main:refs/remotes/origin/main ]] ;;
  "git push") [[ $3 == -u && $4 == origin && $5 == HEAD:refs/heads/proof/parity-nightly-* ]] ;;
  "gh pr") [[ $3 == create && $4 == --base && $5 == main && $7 == proof/parity-nightly-* ]] ;;
  *) exit 9 ;;
esac
print -r -- "$1 $2" >> "$NIGHTLY_TEST_ROOT/calls"
""")
        executable(nightly / "target/release/plastic-preview", "#!/bin/zsh\nset -euo pipefail\nexit 99\n")
        executable(nightly / "target/release/plastic", f"#!{sys.executable}\n" + """
import json, os, sys
from pathlib import Path
mode = os.environ.get("NIGHTLY_TEST_MODE", "full")
assert sys.argv[1:3] == ["parity", "--full" if mode == "full" else "--jobs"]
assert sys.argv[sys.argv.index("--jobs") + 1] == "1"
assert os.environ["PLASTIC_PARITY_VERIFIER_TIMEOUT_SECS"] == "17"
for key in ("HOME", "PLASTIC_LIBRARY"):
    assert Path(os.environ[key]).is_relative_to(Path.cwd() / "target")
rows = json.loads(Path("parity/obligations/cli.json").read_text())
receipts = {}
for row in rows:
    key = row["id"].split(".")[1]
    row["effective_status"] = row["status"]
    if key not in {"excluded", "deliberate", "missing"}:
        failed = key in {"fail", "timeout"}
        receipts[row["verifiers"][0]["id"]] = {
            "execution": "ran", "outcome": "failed" if failed else "passed",
            "detail": "Verifier timed out" if key == "timeout" else key,
        }
        if failed:
            row.update(needs_reproof=True, effective_status="partial")
    if key == "missing":
        row.update(needs_reproof=True, effective_status="partial")
report = {"mode": mode, "area_filter": None, "id_filter": None, "items": rows, "verifiers": receipts,
          "counts": {"verified": 1, "partial": 3, "open": 1, "excluded": 1, "deliberate": 1}}
path = Path(sys.argv[sys.argv.index("--report") + 1])
path.write_text("Fixture report")
path.with_suffix(".json").write_text(json.dumps(report))
""")
        completed = subprocess.run(
            ["/bin/zsh", "parity/tools/nightly-parity.sh"], cwd=nightly, env=env,
            capture_output=True, text=True, timeout=30,
        )
        assert completed.returncode == 0, completed.stdout + completed.stderr
        assert git("rev-parse", "refs/heads/main") == base
        assert git("branch", "--show-current", cwd=nightly).startswith("proof/parity-nightly-")
        assert git("diff", "--name-only", base, cwd=nightly).splitlines() == [
            "parity/nightly-last.json", str(ledger)]
        updated = json.loads((nightly / ledger).read_text())
        assert [row["status"] for row in updated] == [
            "verified", "partial", "partial", "partial", "open", "excluded", "deliberate"]
        proof = json.loads((nightly / "parity/nightly-last.json").read_text())
        assert proof["source"] == base
        assert proof["demoted"] == ["cli.fail", "cli.missing", "cli.timeout"]
        assert proof["rows"]["cli.pass"]["result"] == "confirmed"
        assert proof["counts"]["deliberate"] == 1
        assert proof["rows"]["cli.deliberate"] == {"result": "deliberate", "status": "deliberate"}
        assert proof["rows"]["cli.timeout"]["verifiers"] == {"node:file::timeout": "timed-out"}
        assert proof["rows"]["cli.missing"]["verifiers"] == {"node:file::missing": "missing"}
        calls = root / "calls"
        assert calls.read_text().splitlines() == [
            "git fetch", "build", "build", "git push", "gh pr"]
        occupied = subprocess.run(
            ["/bin/zsh", "-c", """
set -euo pipefail
zmodload zsh/system
slot="$(git rev-parse --absolute-git-dir)/parity-refresh.lock"
zsystem flock -t 0 -f held "$slot"
/bin/zsh parity/tools/nightly-parity.sh
"""], cwd=nightly, env=env, capture_output=True, text=True, timeout=30,
        )
        assert occupied.returncode != 0 and "parity slot is occupied" in occupied.stderr
        with tempfile.NamedTemporaryFile(dir=nightly):
            dirty = subprocess.run(
                ["/bin/zsh", "parity/tools/nightly-parity.sh"], cwd=nightly, env=env,
                capture_output=True, text=True, timeout=30,
            )
            assert dirty.returncode != 0 and "worktree is not clean" in dirty.stderr
        assert calls.read_text().splitlines() == [
            "git fetch", "build", "build", "git push", "gh pr"]
        print("Nightly kept main unchanged, preserved the deliberate row, and proposed three demotions.")

        head = git("rev-parse", "HEAD", cwd=nightly)
        completed = subprocess.run(
            ["/bin/zsh", "parity/tools/refresh-parity.sh"], cwd=nightly,
            env=dict(env, NIGHTLY_TEST_MODE="incremental", CRITICAL="0"),
            capture_output=True, text=True, timeout=30,
        )
        assert completed.returncode == 0, completed.stdout + completed.stderr
        assert "Incremental report:" in completed.stdout
        assert git("rev-parse", "HEAD", cwd=nightly) == head
        assert git("status", "--porcelain", cwd=nightly) == "?? .local"
        assert calls.read_text().splitlines() == [
            "git fetch", "build", "build", "git push", "gh pr", "build", "build"]
        print("Incremental refresh ran serially and left the branch unchanged.")


if __name__ == "__main__":
    test_nightly()
