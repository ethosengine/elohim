#!/usr/bin/env bash
# The eprfs live-corpus legs (backlog steward-device-arrival-open-items row 7): the root justfile's
# `_gate-eprfs-live-corpus` runs exactly `bash genesis/orchestrator/gate-eprfs-live-corpus.sh` from the
# checkout root. The execution-root contract pins these bytes and the Cargo working directory.
#
# The `live_corpus_*` tests read the documentation tree, the memory directory, every CLAUDE.md and
# every `.epr-meta` manifest. `_gate-eprfs` skips them (`--skip live_corpus_`), so a documentation
# commit leaves the workspace key alone; this project keys on those reads (their
# `gate-reads(eprfs-live-corpus)` lines) and runs in the eprfs slot with the same `--workspace`
# feature set, so a warm slot compiles only these five test binaries. Each binary must pass at
# least one live leg: a rename or a filter drift fails here instead of passing on zero tests.
set -uo pipefail
cd elohim/eprfs || exit 1
log="$(mktemp)" || exit 1
trap 'rm -f "$log"' EXIT
result_dir=${GATE_CORPUS_RESULT:-}
unset GATE_CORPUS_RESULT
for target in flow_cites flow_scope live_manifest_integrity feedback_judge feedback_readings; do
  cargo test --workspace --features elohim-epr-cli/blob-store --test "$target" -- live_corpus_ 2>&1 | tee "$log"
  status=$?
  [ "$status" -eq 0 ] || exit "$status"
  ran=$(grep -cE '^test live_corpus_[A-Za-z0-9_]+ \.\.\. ok$' "$log" || true)
  if [ "${ran:-0}" -lt 1 ]; then
    echo "[gate] eprfs-live-corpus: --test $target passed no live_corpus_ test; a rename or a filter drift would skip the live legs" >&2
    exit 1
  fi
  if [[ -n "$result_dir" ]]; then
    printf '%s\n' "$ran" > "$result_dir/$target" || exit 1
  fi
  echo "[gate] eprfs-live-corpus: --test $target passed $ran live leg(s)"
done
