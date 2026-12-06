#!/usr/bin/env bash
# Jenkins writes structured fallback artifacts from the exit status and one reason.
set -eu
unset NPM_TOKEN
export GATE_INPUTS_STATE=
out=runner-gate-keys
# This directory belongs exclusively to the shadow stage. Its cleanup runs
# within the same coreutils timeout as collection.
rm -rf -- "$out"
mkdir -p "$out"
printf '%s\n' "${1:?expected invocation timestamp}" > "$out/collection-id"
printf '%s\n' "${EDGE_RUNNER_NODE:-}" > "$out/runner-node.txt"
if ! command -v node >/dev/null; then
    reason='NODE_UNAVAILABLE (CommandNotFound)'
else
    # A startup error can contain environment values. Jenkins archives fixed reason codes.
    if node genesis/orchestrator/scripts/runner-gate-keys.mjs "$GIT_COMMIT_FULL" "$out" >/dev/null 2>&1; then
        exit 0
    else
        reason='COLLECTOR_EXIT (Error)'
    fi
fi
printf '%s\n' "$reason" > "$out/collector-error.txt"
exit 1
