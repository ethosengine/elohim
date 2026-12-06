#!/usr/bin/env bash
# The doorway gate: the root justfile's `_gate-doorway` runs exactly
# `bash genesis/orchestrator/gate-doorway.sh` from the checkout root. It moved here from the `gate`
# recipe of doorway/doorway-service/justfile (F3b) so a carrier's start check can bind it as one
# audited program with a declared contract (gate-bootstrap-inventory.json `recipes`), as the eprfs
# and steward-node gates are.
#
# doorway/doorway-service is its own native workspace. The steps are the ones the old recipe ran
# through its nested `just fmt-check`, `just clippy` and `just test`, each argv now named here
# directly:
# - fmt: `cargo fmt --check`.
# - lint: cargo-lint.mjs with `--all-targets -- -D warnings`. It runs clippy `--keep-going` and
#   prints each workspace-member warning as a denied error.
# - test: `cargo test --lib --bins`.
# - schema: `cargo test --test schema_contract`.
# The old `just test` was itself a gate-steps.sh run of test then schema inside the outer `test`
# step; the two are flattened into this one run, in the same order. gate-steps.sh runs every step
# even after one fails and exits with the first failure's code, so the exit code is the old one;
# what changes is that the outer `test` step no longer prints or records itself around them.
#
# RUSTFLAGS is the manifest's (`run.cargo.rustflags: ""`), exported by run-local-gate.sh before
# this script starts; the crate's justfile exported the same empty value for the old recipe.
#
# Shell semantics are the recipe's: `set -u`, no `-e`; a red step ends the gate with its code.
set -u

repo="$(pwd -P)"

(cd doorway/doorway-service && bash "$repo/genesis/orchestrator/gate-steps.sh" \
  fmt -- cargo fmt --check \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" --all-targets -- -D warnings \
  ::: test -- cargo test --lib --bins \
  ::: schema -- cargo test --test schema_contract)
