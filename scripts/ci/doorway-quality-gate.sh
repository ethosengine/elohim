#!/usr/bin/env bash
# Quality Gate: Doorway — fmt/clippy/test inside doorway-service's Dockerfile
# `check` target. The BuildKit dep layer does the Rust work, so the CI builder
# needs no toolchain. Solve without exporting/loading an image: the result is
# only the gate's exit status. Called from Jenkins runDoorwayQualityGate().
set -euo pipefail

# The storage gate runs beside this one on the same BuildKit daemon and waits
# while this solve is running (storage-quality-gate.sh, backlog
# steward-device-arrival-open-items row 163): Edge #1942 and #1950 had storage's
# library test compile killed by signal 9 while this check compiled doorway's
# own tests. Announce the solve first, before anything that takes time.
QUALITY_GATE_SYNC_DIR="${QUALITY_GATE_SYNC_DIR:-/tmp/elohim-quality-gates}"
mkdir -p "${QUALITY_GATE_SYNC_DIR}"
rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.done"
echo "$$" > "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"
trap 'rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"; touch "${QUALITY_GATE_SYNC_DIR}/doorway-check.done"' EXIT

buildctl --addr unix:///run/buildkit/buildkitd.sock debug workers > /dev/null

WORKSPACE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "${WORKSPACE_ROOT}"

buildctl --addr unix:///run/buildkit/buildkitd.sock build \
    --frontend dockerfile.v0 \
    --local context=. \
    --local dockerfile=. \
    --opt filename=doorway/doorway-service/Dockerfile \
    --opt target=check \
    --progress plain
