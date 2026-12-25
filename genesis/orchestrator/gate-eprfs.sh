#!/usr/bin/env bash
# The eprfs gate: the root justfile's `_gate-eprfs` runs exactly `bash genesis/orchestrator/gate-eprfs.sh`
# from the checkout root. It moved here from the justfile unchanged in what it runs (F3 slice 1), so
# a carrier's start check can bind it as one audited program with a declared contract
# (gate-bootstrap-inventory.json `recipes`).
#
# elohim/eprfs is its own native workspace with no per-project justfile. The steps:
# - Check published version collisions before building, without Cargo registry credentials.
# - The bins are built from this checkout before the tests: `bin_build_view` reads the dep-info
#   (`debug/epr.d`) beside the epr bin, which `cargo test` never rewrites, and the slot is shared by
#   every claude/* worktree, so without this the test judged whichever checkout last built the bin.
# - The builds (bins and ark) run under the fixed build PATH (native-build-path.sh, row 328), so the
#   method that records them is the same in every session; without cargo, rustc, cc or ld on it the
#   gate refuses before any step. Every other step, the tests among them, keeps the session's PATH.
# - The test step passes `--no-fail-fast`: it runs every test binary and reports all failures in one
#   run (2026-11-26: an integration stack failed this gate three times, on three different tests, 15
#   to 20 minutes each, because cargo test stops after the first failing binary).
# - Ingest is a write: it delivers a candidate only after every check passed (eprfs-ingest.sh). The
#   source state and HEAD it records are read before the checks, so an edit made while they run
#   reads dirty. One reader, resolved once, reads the source state before and after (F3 ruling H2);
#   a carried run reads nothing and delivers nothing (ruling H1).
#
# Shell semantics are the recipe's: `set -u`, no `-e`; a red step ends the gate with its code.
set -u

repo="$(pwd -P)"
# shellcheck source=genesis/orchestrator/native-build-path.sh
. "$repo/genesis/orchestrator/native-build-path.sh" || exit 1
native_build_tools || exit 1
build_path="$(native_build_path)"

# The epr that reads epr's source state at both ends of this gate: the device's landed head
# (device-epr.mjs), else `${EPR_BIN:-epr}`, resolved once to a real executable path. None under
# a carried run: its ingest is skipped, and a carried gate resolves nothing through the device head.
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

reader="$(source_reader)"
before=none
if [ -n "$reader" ]; then
  before="$("$reader" bin --tool epr source-state 2>/dev/null || echo none)"
fi
tested_head="$(git rev-parse HEAD)"
export ARK_BIN="${CARGO_TARGET_DIR:-$repo/elohim/target}/debug/ark"
set -- --workspace
if [ -n "${GATE_CARGO_PACKAGES:-}" ]; then set --; for package in $GATE_CARGO_PACKAGES; do set -- "$@" -p "$package"; done; fi
(cd elohim/eprfs && bash "$repo/genesis/orchestrator/gate-steps.sh" \
  fmt -- cargo fmt --check \
  ::: precheck -- python3 -I -S "$repo/scripts/ci/publish_eprfs.py" --precheck \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" "$@" --all-targets -- -D warnings \
  ::: bins -- env PATH="$build_path" cargo build -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store \
  ::: ark -- env PATH="$build_path" cargo build --manifest-path ../Cargo.toml -p elohim-ark --bin ark \
  ::: test -- cargo test --no-fail-fast "$@" --features elohim-epr-cli/blob-store -- --skip live_corpus_ \
  ::: nofeature -- cargo test --no-fail-fast -p elohim-epr-cli --features peer --lib -- no_blob_store_build_) || exit $?
bash "$repo/genesis/orchestrator/eprfs-ingest.sh" build "$before" "$tested_head" "$reader"
