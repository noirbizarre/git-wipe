#!/usr/bin/env bash
set -euo pipefail

project=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
sandbox=$(mktemp -d "${TMPDIR:-/tmp}/git-wipe-demo.XXXXXXXX")
trap 'rm -rf -- "$sandbox"' EXIT

# A recording must not inherit repository overrides, hooks, signing, or wipe
# preferences from the developer launching it (including from a linked worktree).
for key in ${!GIT_@}; do
  unset "$key"
done
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
export GIT_CONFIG_COUNT=2
export GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null
export GIT_CONFIG_KEY_1=commit.gpgSign GIT_CONFIG_VALUE_1=false
export GIT_AUTHOR_NAME="Demo User" GIT_AUTHOR_EMAIL=demo@example.com
export GIT_COMMITTER_NAME="$GIT_AUTHOR_NAME" GIT_COMMITTER_EMAIL="$GIT_AUTHOR_EMAIL"
# Fixed commit metadata keeps the fixture history predictable.
export GIT_AUTHOR_DATE=2026-01-01T12:00:00Z GIT_COMMITTER_DATE=2026-01-01T12:00:00Z
export PATH="$project/target/debug:$PATH"
export DEMO_REPO="$sandbox/project"
unset BASH_ENV ENV PROMPT_COMMAND NO_COLOR

git init --bare --initial-branch=main "$sandbox/origin.git" >/dev/null
git clone --quiet "$sandbox/origin.git" "$DEMO_REPO" 2>/dev/null

fixture() (
  cd "$DEMO_REPO"
  printf '# Demo project\n' > README.md
  git add README.md
  git commit --quiet -m "Initial commit"
  for branch in feature/docs feature/search; do
    git switch --quiet -c "$branch"
    printf '%s\n' "$branch" > "${branch#feature/}.txt"
    git add .
    git commit --quiet -m "Add ${branch#feature/}"
    git switch --quiet main
    git merge --quiet --no-ff "$branch" -m "Merge $branch"
  done
  git switch --quiet -c feature/in-progress
  # Empty commits would count as merged under content-based detection.
  printf 'Still working on this\n' > unfinished.txt
  git add unfinished.txt
  git commit --quiet -m "Start the next feature"
  git switch --quiet main
  git worktree add --quiet "$sandbox/search" feature/search
  # Remote detection needs the merged target published, not just feature refs.
  git push --quiet --all origin
  git branch --set-upstream-to=origin/main main >/dev/null
  git config wipe.protected main
  git config wipe.remote origin
  git config wipe.forge false
  git config wipe.worktrunk false
)
fixture

cd "$project"
vhs validate docs/demo.tape
vhs docs/demo.tape

# Assertions make a recording fail if a prompt changed or unfinished work vanished.
test "$(git -C "$DEMO_REPO" branch --format='%(refname:short)')" = $'feature/in-progress\nmain'
test "$(git --git-dir="$sandbox/origin.git" branch --format='%(refname:short)')" = $'feature/in-progress\nmain'
test ! -d "$sandbox/search"
printf 'Demo verified: merged branches and worktree removed; unfinished work preserved.\n'
