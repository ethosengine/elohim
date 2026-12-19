#!/usr/bin/env bash
# Create only disposable local objects, without a remote or inherited repository.
set -euo pipefail
session=$1
[[ $session =~ ^[a-f0-9]{8}(-[a-f0-9]{4}){3}-[a-f0-9]{12}$ ]]
mkdir -m 700 -- "$2"
cd "$2"
fixture_git() {
  env -i PATH="$PATH" HOME="$PWD" GIT_CONFIG_NOSYSTEM=1 \
    GIT_AUTHOR_NAME=F3 GIT_COMMITTER_NAME=F3 \
    GIT_AUTHOR_EMAIL=f3@example.invalid GIT_COMMITTER_EMAIL=f3@example.invalid \
    GIT_AUTHOR_DATE='1700000000 +0000' GIT_COMMITTER_DATE='1700000000 +0000' git "$@"
}
fixture_git init --bare -q --object-format=sha1
tree=$(fixture_git mktree </dev/null)
commit_tip() {
  local label=$1 tip
  shift
  tip=$(fixture_git commit-tree "$tree" "$@" -m "F3 $session $label")
  fixture_git update-ref "refs/heads/$label" "$tip"
  echo "$tip"
}
base=$(commit_tip base)
left=$(commit_tip left -p "$base")
right=$(commit_tip right -p "$base")
merge=$(commit_tip merge -p "$left" -p "$right")
printf '{"base":"%s","left":"%s","right":"%s","merge":"%s"}\n' "$base" "$left" "$right" "$merge"
