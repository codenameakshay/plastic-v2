#!/bin/zsh
# Publish the parity block in parity/STATUS.md and docs/parity.svg from the merged ledger. Run after every merge.
# No verifier runs: each row's status was proven by its own PR's run and review. Takes seconds after the
# first build. Works in its own worktree (default .worktrees/publish-ledger) so it never touches a checkout
# a refresh or a person is using.
set -euo pipefail
trap 'print -u2 "PUBLISH FAILED: line $LINENO, exit $?"' ZERR
die() { print -u2 "PUBLISH FAILED: $*"; exit 1; }
net() { GIT_TERMINAL_PROMPT=0 perl -e 'alarm 120; exec @ARGV' "$@"; }
R=$(git -C "${0:A:h}" rev-parse --show-toplevel)
W=${PUBLISH_WORKTREE:-$R/.worktrees/publish-ledger}
W=${W:A}
[[ $# -eq 1 ]] || die "usage: publish-ledger.sh <last-full-refresh-commit>"
[[ $W != ${R:A} ]] || die "publish worktree cannot be the invoking checkout"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
cd "$R"
if [[ -e $W ]]; then
  common=$(git rev-parse --path-format=absolute --git-common-dir)
  [[ -f $W/.git && ! -L $W/.git && $(git -C "$W" rev-parse --show-toplevel) == "$W" &&
    $(git -C "$W" rev-parse --path-format=absolute --git-common-dir) == "$common" &&
    $(git -C "$W" rev-parse --absolute-git-dir) != "$common" ]] || die "$W is not a linked worktree of this repository"
  branch=$(git -C "$W" branch --show-current)
  [[ -z $branch ]] || die "$W is not detached"
  changes=$(git -C "$W" status --porcelain=v1 --untracked-files=all --ignore-submodules=none)
  [[ -z $changes ]] || die "$W has local changes"
fi
net git fetch -q --no-recurse-submodules origin refs/heads/main:refs/remotes/origin/main
base=$(git rev-parse --verify refs/remotes/origin/main)
last_commit=$(git rev-parse --verify --end-of-options "$1^{commit}") || die "invalid full refresh commit: $1"
git merge-base --is-ancestor "$last_commit" "$base" || die "full refresh commit is not on origin/main: $1"
last=$(git show -s --format='%cs (%h)' "$last_commit")
if [[ -e $W ]]; then
  git -C "$W" checkout -q --no-overwrite-ignore --detach "$base"
else
  git worktree add -q --detach "$W" "$base"
fi
cd "$W"
while [[ -e $R/.local/quiet.flag ]] || (( $(df -g /System/Volumes/Data | awk 'NR == 2 {print $4}') < 33 )); do
  /bin/sleep 15
done
taskpolicy -b nice -n 20 cargo build --release --offline --locked -j 4 -p plastic-cli --target-dir "$W/target" || die "CLI build failed"
before=$(awk '/^[0-9]+ verified · /{print $1; exit}' parity/STATUS.md)
./target/release/plastic parity --from-ledger --readme parity/STATUS.md --svg docs/parity.svg --last-full-run "$last" --json > /dev/null
if git diff --quiet HEAD -- parity/STATUS.md docs/parity.svg; then
  print -r -- "PUBLISH: unchanged at $(git rev-parse --short HEAD)"
  exit 0
fi
after=$(awk '/^[0-9]+ verified · /{print $1; exit}' parity/STATUS.md)
git commit -q -m "docs(parity): publish ledger statuses ($before -> $after verified)" -- parity/STATUS.md docs/parity.svg
net git push -q --no-recurse-submodules origin HEAD:refs/heads/main || die "push to origin/main failed; inspect the Git error before retrying"
print -r -- "PUBLISH: $(awk '/^[0-9]+ verified · /' parity/STATUS.md) | $(awk '/^workflow-critical: /' parity/STATUS.md) | $(git rev-parse --short HEAD)"
