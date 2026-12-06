#!/usr/bin/env bash
# The steward-node gate: the root justfile's `_gate-steward-node` runs exactly
# `bash genesis/orchestrator/gate-steward-node.sh` from the checkout root. It moved here from the
# `gate` recipe of steward/node/justfile (F3b) so a carrier's start check can bind it as one audited
# program with a declared contract (gate-bootstrap-inventory.json `recipes`), as the eprfs gate is.
#
# steward/node is its own native workspace. The steps are the ones the old recipe ran through its
# nested `just fmt-check`, `just clippy` and `just test`, each argv now named here directly:
# - fmt: `cargo fmt --check`.
# - lint: cargo-lint.mjs with `-D warnings`. It runs clippy `--keep-going` and prints each
#   workspace-member warning as a denied error.
# - test: `cargo test --no-fail-fast`, so one run names every failing test binary.
# gate-steps.sh runs all three even after one fails and exits with the first failure's code.
#
# RUSTFLAGS is the manifest's (`run.cargo.rustflags: ""`), exported by run-local-gate.sh before
# this script starts; the crate's justfile exported the same empty value for the old recipe.
#
# Shell semantics are the recipe's: `set -u`, no `-e`; a red step ends the gate with its code.
set -u

repo="$(pwd -P)"

(cd steward/node && bash "$repo/genesis/orchestrator/gate-steps.sh" \
  fmt -- cargo fmt --check \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" -- -D warnings \
  ::: test -- cargo test --no-fail-fast)
