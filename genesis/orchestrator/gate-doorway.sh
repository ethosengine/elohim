#!/usr/bin/env bash
# The manifest clears RUSTFLAGS and resolves the native Doorway pool slot.
# Keep the two inner test steps inside the outer test timer, as in the crate justfile.
set -u
repo="$(pwd -P)" || exit 1
cd doorway/doorway-service || exit 1
steps="$repo/genesis/orchestrator/gate-steps.sh"
bash "$steps" \
  fmt -- cargo fmt --check \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" --all-targets -- -D warnings \
  ::: test -- bash -uc 'bash "$1" test -- cargo test --lib --bins ::: schema -- cargo test --test schema_contract' _ "$steps"
