#!/bin/zsh
# Run an incremental report. CRITICAL=1 selects the legacy critical-only refresh.
# Set CRITICAL_GUI=auto|carry|fresh to control GUI proof in a critical refresh.
set -euo pipefail
trap 'print -u2 "REFRESH FAILED: line $LINENO, exit $?"' ZERR
die() { print -u2 "REFRESH FAILED: $*"; exit 1; }

R=$(git -C "${0:A:h}" rev-parse --show-toplevel)
cd "$R"
if [[ ${CRITICAL:-} != 1 ]]; then
  exec /bin/zsh "$R/parity/tools/nightly-parity.sh" --incremental
fi
[[ $(git branch --show-current) == main ]] || die "run the refresh on main"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
net() { GIT_TERMINAL_PROMPT=0 perl -e 'alarm 120; exec @ARGV' "$@"; }
idle_seconds() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {v=int($NF/1e9)} END {print v+0}'; }
wait_for_capacity() {
  while [[ -e .local/quiet.flag ]] || (( $(df -g /System/Volumes/Data | awk 'NR==2 {print $4}') < 33 )); do
    /bin/sleep 15
  done
}
binary_identity() {
  local b
  for b in target/release/plastic target/release/plastic-preview; do
    [[ -x $b ]] || return 1
    stat -f '%d %i %m %c %z' "$b" || return
    shasum -a 256 "$b" || return
  done
}
summary_line() {
  if [[ $scope == critical ]]; then
    parity_python summary "$1"
    return
  fi
  awk '
    /^<!-- parity:start -->$/ { inside=1 }
    /^<!-- parity:end -->$/ { inside=0 }
    inside && /^[0-9]+ verified / {
      line=$0; count++
    }
    END { if (count != 1) exit 1; print line }
  ' "$1"
}
verified_count() {
  case $scope in
    critical) print -r -- "$1" | awk '{split($2, n, "/"); print n[1]}' ;;
    *) print -r -- "$1" | awk '{print $1}' ;;
  esac
}

parity_python() {
python3 -I - "$@" <<'PY'
from collections import Counter
import json
from pathlib import Path
import re
import sys

def require(condition, message):
    if not condition:
        raise SystemExit(message)

def critical_line(readme):
    fence = None
    start = end = target = None
    offset = 0
    for raw in readme.splitlines(keepends=True):
        line = raw.rstrip(b"\r\n")
        match = re.match(rb"^ {0,3}(`{3,}|~{3,})(.*)$", line)
        if match:
            marks, rest = match.groups()
            if fence is not None:
                if marks.startswith(fence) and not rest.strip():
                    fence = None
            elif not (marks.startswith(b"`") and b"`" in rest):
                fence = marks
        if re.search(rb"<!--\s*parity:(?:start|end)", line):
            error = "status file needs one ordered pair of parity markers outside code fences"
            require(fence is None, error)
            if line == b"<!-- parity:start -->":
                require(start is None and end is None, error)
                start = offset
            elif line == b"<!-- parity:end -->":
                require(start is not None and end is None, error)
                end = offset
            else:
                require(False, error)
        if fence is None and start is not None and end is None and line.startswith(b"workflow-critical:"):
            match = re.fullmatch(rb"workflow-critical: ([0-9]+)/([0-9]+) verified(?: \(([1-9][0-9]*) pending GUI proof\))?", line)
            error = "status file parity block needs exactly one workflow-critical count line"
            require(match is not None and target is None, error)
            verified, total, pending = (int(n or 0) for n in match.groups())
            require(verified + pending <= total, error)
            target = (offset, offset + len(line))
        offset += len(raw)
    require(end is not None and target is not None, "status file critical count line missing")
    return target

if sys.argv[1] == "summary":
    data = Path(sys.argv[2]).read_bytes()
    start, end = critical_line(data)
    print(data[start:end].decode("ascii"))
    sys.exit(0)

report = json.loads(Path(sys.argv[1]).read_text())
scope = sys.argv[2]
require(report.get("mode", "full") == scope, f"expected a {scope} report")
require(report["area_filter"] is None and report["id_filter"] is None, "filtered report")
ledger = {}
for path in Path("parity/obligations").glob("*.json"):
    for row in json.loads(path.read_text()):
        ledger[row["id"]] = row
expected = json.loads(Path("parity/workflow-critical.json").read_text())["ids"] if scope == "critical" else ledger
ids = [row["id"] for row in report["items"]]
require(len(ids) == len(expected) and set(ids) == set(expected), f"report does not cover all {scope} obligations")
counts = report["counts"]
require(sum(counts.values()) == len(ids) and len(ids) > counts["excluded"] + counts.get("deliberate", 0), "invalid report counts")
receipts = report["verifiers"]
verifiers = {v["id"] for key in expected for v in ledger[key]["verifiers"] if ledger[key]["status"] not in ("excluded", "deliberate")}
require(verifiers and receipts.keys() == verifiers, "report does not cover all expected verifiers")
witnessed = set(report.get("witnessed_failures", ()))

def gui(key):
    return key.split(":", 1)[0] in {"gui", "gui-proof"}

def publishable(key, receipt):
    execution, outcome = receipt["execution"], receipt["outcome"]
    if scope != "critical":
        return execution == "ran" or (scope == "fast" and execution == "carried")
    if execution == "ran":
        return outcome == "passed" or (outcome == "failed" and key in witnessed)
    return gui(key) and (
        (execution, outcome) == ("not-run", "stale-gui")
        or ((execution, outcome) == ("carried", "passed") and receipt.get("carried_from"))
    )

not_run = [key for key, receipt in receipts.items() if not publishable(key, receipt)]
require(not not_run, f"{len(not_run)} verifiers did not run; not publishing: {', '.join(not_run)}")
if scope == "critical":
    require(witnessed == {key for key, receipt in receipts.items() if receipt["outcome"] == "failed"}, "incorrect failure witnesses")
    effective, pending = {}, {}
    for key in expected:
        row = ledger[key]
        require(row["status"] not in ("excluded", "deliberate"), f"critical obligation is {row['status']}: {key}")
        passed = row["verifiers"] and all(receipts[v["id"]]["outcome"] == "passed" for v in row["verifiers"])
        effective[key] = row["status"] if passed else "open"
        pending[key] = any(gui(v["id"]) and receipts[v["id"]]["outcome"] == "stale-gui" for v in row["verifiers"])
    require({row["id"]: row["effective_status"] for row in report["items"]} == effective, "incorrect critical row status")
    require({row["id"]: row.get("pending_gui", False) for row in report["items"]} == pending, "incorrect pending GUI rows")
    totals = Counter(effective.values())
    require(counts == {status: totals[status] for status in ("verified", "partial", "open", "excluded")}, "incorrect critical counts")

    original = Path("parity/STATUS.md").read_bytes()
    start, end = critical_line(original)
    line = f"workflow-critical: {counts['verified']}/{len(ids)} verified"
    if waiting := sum(pending.values()):
        line += f" ({waiting} pending GUI proof)"
    require(Path(sys.argv[3]).read_bytes() == original[:start] + line.encode() + original[end:], "staged status file does not match the critical proof")
print(f"report ok: {len(ids)} obligations, {len(receipts)} verifiers")
PY
}

scope=full
mode=()
artifacts=(--svg docs/parity.svg --readme parity/STATUS.md)
report=.local/parity-last.json
if [[ ${CRITICAL:-} == 1 ]]; then
  [[ -z ${FAST:-} ]] || die "choose CRITICAL=1 or FAST=1"
  scope=critical
elif [[ -n ${FAST:-} ]]; then
  scope=fast
  mode=(--fast)
fi

net git pull -q --ff-only origin main
before_line=$(summary_line parity/STATUS.md) || die "status file parity line missing before refresh"
before=$(verified_count "$before_line")
if [[ $scope == critical ]]; then
  base=$(git rev-parse HEAD)
  git diff --quiet "$base" -- parity/STATUS.md docs/parity.svg || die "status file or SVG already has local changes"
  run_dir=$(mktemp -d .local/refresh-critical.XXXXXX)
  pending=$run_dir/STATUS.md
  cp -p parity/STATUS.md "$pending"
  mode=(--critical --gui "${CRITICAL_GUI:-auto}" --report "$run_dir/proof.md")
  artifacts=(--readme "$pending")
  report=$run_dir/stdout.json
  print -r -- "Critical proof output: $run_dir"
fi

wait_for_capacity
priority=10 jobs=6
if (( $(idle_seconds) < 600 )); then priority=20 jobs=4; fi
[[ -d tools/code-render/node_modules ]] || (
  cd tools/code-render
  taskpolicy -b nice -n "$priority" npm ci --no-audit --no-fund >/dev/null
)
start=$(date +%s)
taskpolicy -b nice -n "$priority" cargo build --release -j "$jobs" -p plastic-preview > .local/refresh-build.log 2>&1 || { tail -20 .local/refresh-build.log; die "editor build failed"; }
taskpolicy -b nice -n "$priority" cargo build --release -j "$jobs" -p plastic-cli >> .local/refresh-build.log 2>&1 || { tail -20 .local/refresh-build.log; die "CLI build failed"; }
for b in target/release/plastic target/release/plastic-preview; do
  [[ -x $b ]] || die "$b missing after build"
  [[ $(stat -f %m "$b") -ge $((start - 86400)) ]] || die "$b is stale (older than a day after a build)"
done

if [[ $scope == full ]]; then
  while (( $(idle_seconds) < 600 )); do /bin/sleep 15; done
  # Check again at every GUI proof, in case the user returns during the run.
  export PLASTIC_GUI_MIN_IDLE_SECONDS=600
fi
wait_for_capacity
priority=10 jobs=6
if (( $(idle_seconds) < 600 )); then priority=20 jobs=4; fi
built=$(binary_identity) || die "cannot fingerprint release binaries"
# Exit 1 can indicate gaps. The report must still pass all publication checks.
rc=0
taskpolicy -b nice -n "$priority" ./target/release/plastic parity --jobs "$jobs" "${mode[@]}" "${artifacts[@]}" --json > "$report" 2> "${report%.json}.err" || rc=$?
if (( rc > 1 )); then
  tail -10 "${report%.json}.err"
  die "plastic parity exited $rc"
fi
now=$(binary_identity) || die "release binaries disappeared during parity; not publishing"
[[ $now == "$built" ]] || die "release binaries changed during parity; not publishing"

parity_python "$report" "$scope" "${pending:-}" || die "parity report failed validation"

[[ -s docs/parity.svg ]] || die "docs/parity.svg empty"
if [[ $scope == critical ]]; then
  line=$(summary_line "$pending") || die "status file parity line missing after refresh"
  now=$(binary_identity) || die "release binaries disappeared before publication; not publishing"
  [[ $now == "$built" ]] || die "release binaries changed before publication; not publishing"
  [[ $(git rev-parse HEAD) == "$base" ]] || die "main advanced during parity; not publishing"
  git diff --quiet "$base" -- parity/STATUS.md docs/parity.svg || die "status file or SVG changed during parity"
  mv -f "$pending" parity/STATUS.md
  paths=(parity/STATUS.md)
  subject="docs(parity): refresh workflow-critical ($before -> $(verified_count "$line"))"
else
  line=$(summary_line parity/STATUS.md) || die "status file parity line missing after refresh"
  paths=(docs/parity.svg parity/STATUS.md)
  subject="docs(parity): refresh heatmap ($before -> $(verified_count "$line") verified)"
fi
if ! git diff --quiet HEAD -- "${paths[@]}"; then
  git commit -q -m "$subject" -- "${paths[@]}"
  net git push -q origin main
fi
print -r -- "PACE: verified $before -> $(verified_count "$line") | $line | main $(git rev-parse --short HEAD)"
