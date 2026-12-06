#!/usr/bin/env bash
# The elohim-storage gate: the root justfile's `_gate-elohim-storage` runs exactly
# `bash genesis/orchestrator/gate-elohim-storage.sh` from the checkout root. It moved here from the
# `gate` recipe of elohim/elohim-storage/justfile (F3b) so a carrier's start check can bind it as one
# audited program with a declared contract (gate-bootstrap-inventory.json `recipes`), as the eprfs,
# steward-node and doorway gates are. The crate's own recipes stay for hand runs.
#
# elohim/elohim-storage is its own cargo workspace root (elohim/Cargo.toml excludes it). The steps
# are the ones the old recipe ran through its nested `just` calls, in the same order, each argv now
# named here directly:
# - fmt: `cargo fmt --check`.
# - migration-hygiene: the crate recipe's body, unchanged: no two diesel migration directories may
#   share a timestamp prefix, because embed_migrations! silently keeps only one of them.
# - image-includes: check-image-include-targets.py (its own contract) on this crate, under
#   `python3 -I -S`, as the eprfs gate runs its Python.
# - lint: cargo-lint.mjs with `-- -D warnings`.
# - clippy-iroh: cargo-lint.mjs with `--features "p2p p2p-iroh" --all-targets -- -D warnings`.
# - test: `cargo test --no-fail-fast`.
# gate-steps.sh runs every step even after one fails and exits with the first failure's code.
#
# The job count. The old recipe passed `jobs_flag`, which genesis/agentic/bin/cargo-jobs-flag
# computes from the RAM guard: `-j1` under pressure, otherwise nothing. Under the gate,
# run-local-gate.sh exports the manifest's gate.projects.elohim-storage.run.cargo.env
# .CARGO_BUILD_JOBS ("1"), which cargo reads for the build, clippy and test alike, so the flag
# never changed the job count here. This script reads that one source instead, and refuses before
# any cargo when it is not a positive integer: without the cap the build phase peaks at 15.4 GB
# and is shed, so a manifest that drops it must stop the gate, not run it unbounded. The test is
# storage-quality-gate.sh's.
#
# RUSTFLAGS is the manifest's (`run.cargo.rustflags: --cfg getrandom_backend="custom"`), exported
# by run-local-gate.sh before this script starts; the crate's justfile exported the same value.
#
# Shell semantics are the recipe's: `set -u`, no `-e`; a red step ends the gate with its code.
set -u

if [[ ! "${CARGO_BUILD_JOBS:-}" =~ ^[1-9][0-9]*$ ]]; then
  echo "gate-elohim-storage: refusing before cargo: CARGO_BUILD_JOBS must be a positive integer, from elohim/holochain/build-manifest.json gate.projects.elohim-storage.run.cargo.env.CARGO_BUILD_JOBS (got '${CARGO_BUILD_JOBS-<unset>}')" >&2
  exit 2
fi

repo="$(pwd -P)"

read -r -d '' migration_hygiene <<'SH'
set -euo pipefail
dupes="$(ls -d migrations/*/ 2>/dev/null | sed 's#.*/\([0-9-]*\)_.*#\1#' | sort | uniq -d)"
if [ -n "$dupes" ]; then
    echo "✗ duplicate diesel migration timestamp prefix(es) — embed_migrations! will silently drop one:" >&2
    echo "$dupes" >&2
    exit 1
fi
echo "✓ no duplicate migration timestamp prefixes"
SH

(cd elohim/elohim-storage && bash "$repo/genesis/orchestrator/gate-steps.sh" \
  fmt -- cargo fmt --check \
  ::: migration-hygiene -- bash -c "$migration_hygiene" \
  ::: image-includes -- python3 -I -S "$repo/scripts/ci/check-image-include-targets.py" --crate "$repo/elohim/elohim-storage" \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" -- -D warnings \
  ::: clippy-iroh -- node "$repo/genesis/orchestrator/cargo-lint.mjs" --features "p2p p2p-iroh" --all-targets -- -D warnings \
  ::: test -- cargo test --no-fail-fast)
