#!/usr/bin/env bash
# The builder may lack a prerequisite for the JS reader. Keep an artifact even then.
set -eu
out=runner-gate-keys
mkdir -p "$out"
if ! command -v node >/dev/null; then
  reason="node is unavailable on the builder"
elif node genesis/orchestrator/scripts/runner-gate-keys.mjs "$GIT_COMMIT_FULL" "$out"; then
  exit 0
else
  reason="runner key collector exited $?; see its console diagnostic"
fi
printf '[runner-gate-keys] WARN %s\n' "$reason" >&2
printf '%s\n' "$reason" > "$out/collector-error.txt"
