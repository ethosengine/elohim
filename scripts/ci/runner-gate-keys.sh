#!/usr/bin/env bash
# Jenkins writes structured fallback artifacts from the exit status and one reason.
set -eu
unset NPM_TOKEN
export GATE_INPUTS_STATE=
out=runner-gate-keys
mkdir -p "$out"
printf '%s\n' "${EDGE_RUNNER_NODE:-}" > "$out/runner-node.txt"
if ! command -v node >/dev/null; then
    reason='node is unavailable on the builder'
else
    # Buffer startup diagnostics: an old Node can print a full syntax-error stack.
    if node genesis/orchestrator/scripts/runner-gate-keys.mjs "$GIT_COMMIT_FULL" "$out" >"$out/collector.log" 2>&1; then
        sed -n '/^\[runner-gate-keys\] WARN /p' "$out/collector.log"
        exit 0
    else
        reason="runner key collector exited $?"
    fi
fi
printf '%s\n' "$reason" > "$out/collector-error.txt"
exit 1
