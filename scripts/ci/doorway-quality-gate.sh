#!/usr/bin/env bash
# Quality Gate: Doorway — fmt/clippy/test inside doorway-service's Dockerfile
# `check` target. The BuildKit dep layer does the Rust work, so the CI builder
# needs no toolchain. Solve without exporting/loading an image: the result is
# only the gate's exit status. Called from Jenkins runDoorwayQualityGate().
set -euo pipefail

# The storage gate runs beside this one on the same BuildKit daemon, in the same
# builder container, and waits while this solve compiles (storage-quality-gate.sh,
# backlog steward-device-arrival-open-items row 163): Edge #1942 and #1950 had
# storage's library test compile killed by signal 9 while this check compiled
# doorway's own tests. Announce the solve first, before anything that takes time.
# The directory is keyed by the Jenkins build, so markers another build left in
# a reused /tmp (a done marker, or a pid since reused) are never read here; the
# storage helper computes the same path.
QUALITY_GATE_SYNC_ROOT="${QUALITY_GATE_SYNC_ROOT:-/tmp/elohim-quality-gates}"
QUALITY_GATE_SYNC_KEY="$(printf '%s' "${BUILD_TAG:-${BUILD_NUMBER:-unkeyed}}" | tr -c 'A-Za-z0-9._-' '_')"
QUALITY_GATE_SYNC_DIR="${QUALITY_GATE_SYNC_ROOT}/${QUALITY_GATE_SYNC_KEY}"
mkdir -p "${QUALITY_GATE_SYNC_DIR}"
rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.done" "${QUALITY_GATE_SYNC_DIR}/doorway-check.compiled"
echo "$$" > "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"
# Done before the pid goes, so the storage helper never sees neither.
trap 'touch "${QUALITY_GATE_SYNC_DIR}/doorway-check.done"; rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"' EXIT

buildctl --addr unix:///run/buildkit/buildkitd.sock debug workers > /dev/null

WORKSPACE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${WORKSPACE_ROOT}"

# The compile the storage gate must not overlap ends when cargo prints
# "Finished `test` profile" in the `cargo test --lib --bins` step (#1950 at
# 710.8 s into that step, #1942 at 790.7 s); the test run after it is small.
# The line is read from BuildKit's plain progress as it streams. If it never
# appears (the step was cached, the compile failed, or BuildKit clipped the
# step's log) the storage helper waits for the done marker instead.
buildctl --addr unix:///run/buildkit/buildkitd.sock build \
    --frontend dockerfile.v0 \
    --local context=. \
    --local dockerfile=. \
    --opt filename=doorway/doorway-service/Dockerfile \
    --opt target=check \
    --progress plain 2>&1 | while IFS= read -r line; do
        printf '%s\n' "${line}"
        case "${line}" in
            *'Finished `test` profile'*) touch "${QUALITY_GATE_SYNC_DIR}/doorway-check.compiled" ;;
        esac
    done
