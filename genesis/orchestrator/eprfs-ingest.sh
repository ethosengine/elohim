#!/usr/bin/env bash
# Run `cargo test --workspace` (test, then the build) or build the device binaries (build), then
# ingest debug/epr at HEAD into the device store as a dev-context candidate, and offer that release
# to this person's other devices (eprfs-produce.sh: describe, key and a crossed `artifact put` of
# these same bytes; a refusal prints one line and the gate stays green).
#
#   eprfs-ingest.sh <mode>                                    the root justfile's `_eprfs-ingest-around`
#                                                             and `_eprfs-deliver`
#   eprfs-ingest.sh <mode> <before> <tested-head> <reader>    gate-eprfs.sh, which read the source
#                                                             state and HEAD before its checks
#
# Run from the checkout root. It moved here from the justfile unchanged in what it runs (F3 slice 1).
# gate-runner gives each linked worktree a -wt-<basename> target suffix, so another worktree cannot
# replace this tested artifact before the staging copy below.
# Accepted residual: a concurrent rebuild in this same worktree can still replace debug/epr.
# "Clean" is judged over epr's own source closure (epr bin source-state), not the whole tree: hooks
# keep `.claude/data` ledgers dirty in the main checkout. One reader, resolved once to a real path,
# reads it before and after (F3 ruling H2): the device's landed head (device-epr.mjs), else
# `${EPR_BIN:-epr}`. Reading with the just-built debug/epr after and another epr before marked a
# clean tree dirty whenever source-state itself changed (regenesis-1, 2026-11-05 05:36Z).
# A carried run (GATE_RUN_KIND=carried) neither ingests nor produces (F3 ruling H1): it is a
# verdict for another device's landing, and delivery stays with the lander's `_eprfs-deliver`.
#
# The build runs under the fixed build PATH (native-build-path.sh, row 328); `cargo test` keeps the
# session's.
#
# Shell semantics are the recipe's: `set -u`, no `-e`.
set -u

repo="$(pwd -P)"
# shellcheck source=genesis/orchestrator/native-build-path.sh
. "$repo/genesis/orchestrator/native-build-path.sh" || exit 1
native_build_tools || exit 1
build_path="$(native_build_path)"
mode="${1:-}"

source_reader() {
  local found=""
  [ "${GATE_RUN_KIND:-}" = carried ] && return 0
  # A device act, not a read the gate's evidence rests on (finding 6, sixth ruling 2026-12-06): the gate
  # machinery asks which release to read epr's source state with, to decide whether to ingest the built
  # release. A carried run skips it and its verdict still stands, and devices hold different head CIDs
  # for one commit, so keying it would end sibling reuse. It runs outside the runner's observation.
  found="$(env -u GATE_DEVICE_EPR_READS node "$repo/genesis/orchestrator/device-epr.mjs" 2>/dev/null)" || found=""
  [ -n "$found" ] || found="$(command -v "${EPR_BIN:-epr}" 2>/dev/null)" || found=""
  [ -n "$found" ] || return 0
  local real
  real="$(realpath -e "$found" 2>/dev/null)" || return 0
  # A bin-store launcher refuses to run under its own name (launch.rs launcher-name-invalid), so its
  # real path reads nothing. Ask it, through the name it was found by, which release it selects, once.
  # The resolver's own exit decides: a failing resolver that still prints path JSON selects nothing.
  if [ "${real##*/}" = bin-launch ]; then
    local resolved
    resolved="$("$found" bin resolve --tool epr --json 2>/dev/null)" || return 0
    real="$(printf '%s' "$resolved" | node -e 'let s = "";
process.stdin.on("data", d => { s += d; }).on("end", () => {
  try { const p = JSON.parse(s).path; if (typeof p === "string") process.stdout.write(p); } catch {}
});')" || return 0
    [ -n "$real" ] || return 0
    real="$(realpath -e "$real" 2>/dev/null)" || return 0
    [ "${real##*/}" = bin-launch ] && return 0
  fi
  [ -x "$real" ] && printf '%s\n' "$real"
  return 0
}

source_state() {
  if [ -n "$reader" ]; then "$reader" bin --tool epr source-state 2>/dev/null || echo none; else echo none; fi
}

if [ $# -eq 4 ]; then
  before="$2"; tested_head="$3"; reader="$4"
elif [ $# -eq 1 ]; then
  reader="$(source_reader)"
  before="$(source_state)"
  tested_head="$(git rev-parse HEAD)"
else
  echo "usage: eprfs-ingest.sh <test|build> [<before> <tested-head> <reader>]" >&2
  exit 64
fi

if [[ "$mode" == test ]]; then
  set -- --workspace
  if [ -n "${GATE_CARGO_PACKAGES:-}" ]; then set --; for package in $GATE_CARGO_PACKAGES; do set -- "$@" -p "$package"; done; fi
  (cd elohim/eprfs && cargo test --no-fail-fast "$@" --features elohim-epr-cli/blob-store) || exit $?
fi
(cd elohim/eprfs && env PATH="$build_path" cargo build -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store) || exit $?
if [[ "${GATE_RECORD:-on}" == off ]]; then
  echo "[gate] epr dev-context ingest and producer put skipped (GATE_RECORD=off: a re-execution records nothing)"
  exit 0
fi
if [[ "${GATE_RUN_KIND:-}" == carried ]]; then
  echo "[gate] epr dev-context ingest and producer put skipped (GATE_RUN_KIND=carried: a carried verdict delivers nothing; the lander delivers through _eprfs-deliver)"
  exit 0
fi
after="$(source_state)"
tree_clean=false
if [[ "$before" == "$after" && "$before" == *'"clean":true'* ]]; then tree_clean=true; fi
if [[ -x "$CARGO_TARGET_DIR/debug/epr" ]]; then
  if ingested="$("$CARGO_TARGET_DIR/debug/epr" bin --tool epr ingest "$CARGO_TARGET_DIR/debug/epr" \
    --source-commit "$tested_head" --tree-clean "$tree_clean" \
    --gate-run "${GATE_RUN_KIND:-local-gate}")"; then
    bash "$repo/genesis/orchestrator/eprfs-produce.sh" "$tested_head" "$tree_clean" "$ingested" \
      || echo "[gate] epr producer put skipped (the producer exited $?; gate remains green)"
  else echo "[gate] epr dev-context ingest skipped (store refused; gate remains green)"; fi
else
  echo "[gate] epr dev-context ingest skipped ($CARGO_TARGET_DIR/debug/epr was not built)"
fi
