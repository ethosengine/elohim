#!/bin/bash
# storage-quality-gate.sh — CI home for the elohim-storage lib suite (1835+
# tests incl. the CRDT sync/heal proofs), via the Dockerfile's `check` target.
#
# Before this gate the edge pipeline only BUILT the storage image, so a
# storage-logic regression rode to prod as long as it compiled (found
# 2026-07-01, crdt-content-dataplane handoff §3). Mirrors the doorway gate:
# `--target check` reuses the BuildKit dep-layer cache, so no Rust toolchain
# is needed in the CI builder image. This check-only solve omits the image
# exporter: its result is the exit status, not a runtime artifact.
#
# Deliberately NO CACHE_BUST: COPY layers key on content hashes, so an
# unchanged source tree is a full cache hit (seconds) and a changed tree
# re-runs fmt+tests exactly once. (CACHE_BUST is load-bearing only in the
# release path, where GIT_COMMIT_* args must be re-baked per commit.)
#
# Called from elohim/holochain/Jenkinsfile runStorageQualityGate() inside
# catchError→UNSTABLE + a 45-minute stage-local timeout. Jenkins shows that
# stage under the name "Quality Gate: Doorway" (the two gates are parallel
# branches of it), so every failure line this script prints names storage, the
# step, and whether the compiler was killed rather than a test failing.
set -euo pipefail

STORAGE_GATE_STEP="reading the elohim-storage cargo cap from the build manifest"
STORAGE_BUILD_LOG=""
report_storage_gate_exit() {
    local status=$?
    [ -n "${STORAGE_BUILD_LOG}" ] && rm -f "${STORAGE_BUILD_LOG}"
    [ "${status}" -eq 0 ] && return 0
    echo "Quality Gate: Storage FAILED while ${STORAGE_GATE_STEP} (exit ${status})" >&2
}
trap report_storage_gate_exit EXIT

# storage_failure_label <build log> <buildctl exit status>: one line naming the
# failed Dockerfile step and what kind of failure it was. A rustc killed by the
# kernel prints "(signal: 9, SIGKILL: kill)" and cargo then exits 101, which is
# also cargo's exit for a failing test; the two are told apart here.
storage_failure_label() {
    local log="$1" status="$2" found code cmd step kind
    found="$(sed -n 's|.*process "/bin/sh -c \(.*\)" did not complete successfully: exit code: \([0-9][0-9]*\).*|\2 \1|p' "${log}" | tail -n 1)"
    if [ -z "${found}" ]; then
        echo "Quality Gate: Storage FAILED: the elohim-storage check solve stopped before any Dockerfile step failed (buildctl exit ${status}); see the BuildKit lines above"
        return 0
    fi
    code="${found%% *}"
    cmd="${found#* }"
    case "${cmd}" in
        *"cargo "*) step="cargo ${cmd#*cargo }" ;;
        *) step="${cmd}" ;;
    esac
    if [ "${code}" = 101 ] && grep -Fq 'signal: 9' "${log}"; then
        kind="the elohim-storage compiler was killed by the OOM (signal 9), not a test failure"
    elif grep -Eq '^(#[0-9]+ [0-9.]+ )?test result: FAILED' "${log}"; then
        kind="elohim-storage tests failed"
    elif grep -Fq 'could not compile' "${log}"; then
        kind="elohim-storage did not compile"
    else
        kind="see the BuildKit error above"
    fi
    echo "Quality Gate: Storage FAILED in step \"${step}\" (exit ${code}): ${kind}"
}

# Classify a saved build log without building: used by
# quality-gate-no-image-export.test.sh on fixtures.
if [ "${1:-}" = "--classify" ]; then
    trap - EXIT
    storage_failure_label "$2" "${3:-1}"
    exit 0
fi

WORKSPACE_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# STORAGE_BUILD_MANIFEST is overridable only so the refusal paths can be tested.
STORAGE_BUILD_MANIFEST="${STORAGE_BUILD_MANIFEST:-${WORKSPACE_ROOT}/elohim/holochain/build-manifest.json}"

# Keep the Edge check target on the same resource contract as the local gate.
# Node is already part of the CI builder; the manifest remains the one source
# for elohim-storage's cargo environment instead of duplicating the cap here.
STORAGE_CARGO_BUILD_JOBS="$(node -e '
const fs = require("node:fs");
const manifest = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
const value = manifest.gate?.projects?.["elohim-storage"]?.run?.cargo?.env?.CARGO_BUILD_JOBS;
if (!/^[1-9][0-9]*$/.test(value ?? "")) {
  console.error("elohim-storage gate CARGO_BUILD_JOBS must be a positive integer");
  process.exit(1);
}
process.stdout.write(value);
' "${STORAGE_BUILD_MANIFEST}")"

# Dead-config lint first — cheap (grep-only, no toolchain), and a knob with no
# reader is a design defect worth catching before spending Docker build time.
# See dead-config-lint.sh: ListDocumentsSince + AnnounceChange were fully
# handled on the receive side and never constructed for months (habit
# sync-scale-honesty) before this check existed.
STORAGE_GATE_STEP="running dead-config-lint.sh"
bash "$WORKSPACE_ROOT/scripts/ci/dead-config-lint.sh"

STORAGE_GATE_STEP="reaching the BuildKit daemon"
buildctl --addr unix:///run/buildkit/buildkitd.sock debug workers > /dev/null

# One Rust check compile at a time on this builder (backlog
# steward-device-arrival-open-items row 163). Edge #1942 and #1950 ran this
# solve with the one-job cap above and still had the elohim-storage library
# test rustc killed by signal 9 (at 628.8 s and 559.1 s), both times while the
# doorway branch's `cargo test --lib --bins` was compiling doorway's own tests on
# the same daemon. The cap cannot help there: the last unit is one rustc either
# way. So this gate waits while doorway-quality-gate.sh's solve is running. It
# waits at most QUALITY_GATE_WAIT_S because the wait counts against this gate's
# own 45-minute stage timeout. The default, 1380 s, outlasts #1950's doorway
# solve (about 1362 s) and leaves this gate 22 minutes; a doorway solve as long
# as #1942's (about 1433 s, its test compile ending near 1406 s) is past its
# compile by the time this gate reaches the elohim-storage rustc. A doorway gate
# that has not announced itself within QUALITY_GATE_START_GRACE_S (default 10 s)
# is taken as not running in this build. The doorway gate never waits: its own
# solve already takes about 23 of its 45 minutes.
QUALITY_GATE_SYNC_DIR="${QUALITY_GATE_SYNC_DIR:-/tmp/elohim-quality-gates}"
QUALITY_GATE_WAIT_S="${QUALITY_GATE_WAIT_S:-1380}"
QUALITY_GATE_START_GRACE_S="${QUALITY_GATE_START_GRACE_S:-10}"
STORAGE_GATE_STEP="waiting for the doorway check to finish"
waited=0
while :; do
    [ -e "${QUALITY_GATE_SYNC_DIR}/doorway-check.done" ] && break
    holder="$(cat "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid" 2>/dev/null || true)"
    if [ -z "${holder}" ]; then
        [ "${waited}" -ge "${QUALITY_GATE_START_GRACE_S}" ] && break
    elif ! kill -0 "${holder}" 2>/dev/null; then
        echo "Quality Gate: Storage: the doorway check (pid ${holder}) ended without marking itself done; starting"
        break
    elif [ "${waited}" -ge "${QUALITY_GATE_WAIT_S}" ]; then
        echo "Quality Gate: Storage: waited ${waited} s and the doorway check is still running; starting beside it, so a signal 9 below is the same contention as row 163"
        break
    elif [ $((waited % 60)) -eq 0 ]; then
        echo "Quality Gate: Storage: waiting for the doorway check (pid ${holder}) to finish its compile before compiling elohim-storage (${waited} s so far, at most ${QUALITY_GATE_WAIT_S} s)"
    fi
    sleep 1
    waited=$((waited + 1))
done
[ "${waited}" -gt 0 ] && echo "Quality Gate: Storage: started after waiting ${waited} s for the doorway check"

STORAGE_GATE_STEP="building the elohim-storage Dockerfile check target"
STORAGE_BUILD_LOG="$(mktemp)"
cd "${WORKSPACE_ROOT}"
build_status=0
buildctl --addr unix:///run/buildkit/buildkitd.sock build \
    --frontend dockerfile.v0 \
    --local context=. \
    --local dockerfile=. \
    --opt filename=elohim/elohim-storage/Dockerfile \
    --opt target=check \
    --opt build-arg:CARGO_BUILD_JOBS="${STORAGE_CARGO_BUILD_JOBS}" \
    --progress plain 2>&1 | tee "${STORAGE_BUILD_LOG}" || build_status=$?
if [ "${build_status}" -ne 0 ]; then
    trap - EXIT
    storage_failure_label "${STORAGE_BUILD_LOG}" "${build_status}" >&2
    rm -f "${STORAGE_BUILD_LOG}"
    exit "${build_status}"
fi
