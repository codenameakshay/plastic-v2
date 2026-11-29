#!/bin/zsh
# Run in a dedicated linked worktree. Never commit a ledger change to main.
set -euo pipefail
trap 'print -u2 "PARITY REFRESH FAILED: line $LINENO, exit $?"' ZERR
die() { print -u2 "PARITY REFRESH FAILED: $*"; exit 1; }
net() { GIT_TERMINAL_PROMPT=0 perl -e 'alarm 120; exec @ARGV' "$@"; }
idle_seconds() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {v=int($NF/1e9)} END {print v+0}'; }
space() { df -g /System/Volumes/Data | awk 'NR == 2 {print $4}'; }
worktree_clean() {
  local state
  state=$(git status --porcelain --untracked-files=all) || return
  # Git's /.local/ ignore rule does not match the fixture symlink.
  [[ -z $state || ($state == '?? .local' && -L .local) ]]
}

[[ $# -eq 0 || ($# -eq 1 && $1 == --incremental) ]] ||
  die "usage: nightly-parity.sh [--incremental]"
cd "$(git -C "${0:A:h}" rev-parse --show-toplevel)"
root=$PWD
git_dir=$(git rev-parse --absolute-git-dir)
common=$(git rev-parse --path-format=absolute --git-common-dir)
[[ $git_dir != "$common" ]] || die "use a dedicated linked worktree"
zmodload zsh/system
slot="$git_dir/parity-refresh.lock"
touch "$slot"
zsystem flock -t 0 -f slot_fd "$slot" || die "the worktree's parity slot is occupied"
quiet="${common:h}/.local/quiet.flag"
export PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:$PATH"
mode=(--full)
if [[ $# -eq 1 ]]; then
  mode=()
else
  [[ $(git branch --show-current) != main ]] || die "do not run nightly on main"
  worktree_clean || die "nightly worktree is not clean"
  net git fetch --no-recurse-submodules origin refs/heads/main:refs/remotes/origin/main
  base=$(git rev-parse --verify refs/remotes/origin/main)
  git switch --detach --no-overwrite-ignore "$base"
fi
while [[ -e $quiet || -e .local/quiet.flag ]] || (( $(space) < 33 || $(idle_seconds) < 600 )); do
  /bin/sleep 15
done
test_env="$root/target/parity-refresh-env"
mkdir -p "$test_env/home" "$test_env/library" "$test_env/tmp"
run_dir=$(mktemp -d "$root/target/parity-refresh.XXXXXX")
mkdir "$run_dir/tmp"
print -r -- "Parity scratch: $run_dir"

renderer_lock="tools/code-render/package-lock.json"
if [[ -f $renderer_lock ]] &&
   { [[ ! -d tools/code-render/node_modules ]] ||
     ! cmp -s "$renderer_lock" target/parity-renderer-package-lock.json; }; then
  (cd tools/code-render && net taskpolicy -b nice -n 10 npm ci --no-audit --no-fund)
  cp "$renderer_lock" target/parity-renderer-package-lock.json
fi
taskpolicy -b nice -n 10 cargo build --offline --locked --release -j 6 -p plastic-preview --target-dir "$root/target"
taskpolicy -b nice -n 10 cargo build --offline --locked --release -j 6 -p plastic-cli --target-dir "$root/target"
[[ -x target/release/plastic && -x target/release/plastic-preview ]] ||
  die "release binaries missing after build"
while [[ -e $quiet || -e .local/quiet.flag ]] || (( $(space) < 33 || $(idle_seconds) < 600 )); do
  /bin/sleep 15
done
(
  export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
  export HOME="$test_env/home" PLASTIC_LIBRARY="$test_env/library"
  if [[ $# -eq 1 ]]; then
    export TMPDIR="$test_env/tmp"
  else
    export TMPDIR="$run_dir/tmp"
  fi
  export PLASTIC_GUI_MIN_IDLE_SECONDS=600
  # Keep normal priority in this reserved slot. Library verifiers share a lock.
  ./target/release/plastic parity "${mode[@]}" --jobs 1 --report "$run_dir/proof.md" --json > "$run_dir/stdout.json"
)
[[ -s "$run_dir/proof.md" && -s "$run_dir/proof.json" ]] || die "missing parity report"
if [[ $# -eq 1 ]]; then
  print -r -- "Incremental report: $run_dir/proof.json"
  exit 0
fi
[[ $(git rev-parse HEAD) == "$base" ]] && worktree_clean ||
  die "nightly worktree changed during proof"
stamp=$(date -u +%Y%m%dT%H%M%SZ)
branch="proof/parity-nightly-$stamp"
git switch -c "$branch"
summary=$(python3 -I parity/tools/nightly-ledger.py "$run_dir/proof.json" "$base" "$stamp")
[[ -s parity/nightly-last.json ]] || die "nightly evidence is missing"
git add -- parity/obligations parity/nightly-last.json
git diff --cached --check
git commit -m "chore(parity): record nightly proof"
net git push -u origin "HEAD:refs/heads/$branch"
net gh pr create --base main --head "$branch" --title "Nightly parity proof ($stamp)" \
  --body "$summary. See parity/nightly-last.json for per-row results. No open or partial claim was promoted. After merge, pass the merge commit to parity/tools/publish-ledger.sh."
