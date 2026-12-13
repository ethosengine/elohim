#!/usr/bin/env bash
# The manifest supplies the custom backend and CARGO_BUILD_JOBS=1. The standalone
# crate recipes can request -j1 under memory pressure. The gate already has that cap.
set -u
repo="$(pwd -P)" || exit 1
cd elohim/elohim-storage || exit 1

# Keep migration hygiene in its own step so an error still runs both lint legs and tests.
bash "$repo/genesis/orchestrator/gate-steps.sh" \
  fmt -- cargo fmt --check \
  ::: migration-hygiene -- bash -euo pipefail -c '
    dupes="$(ls -d migrations/*/ 2>/dev/null | sed -E "s#.*/([0-9-]*)_.*#\\1#" | sort | uniq -d)"
    if [ -n "$dupes" ]; then
        echo "✗ duplicate diesel migration timestamp prefix(es) — embed_migrations! will silently drop one:" >&2
        echo "$dupes" >&2
        exit 1
    fi
    echo "✓ no duplicate migration timestamp prefixes"
  ' \
  ::: image-includes -- python3 -I -S "$repo/scripts/ci/check-image-include-targets.py" --crate "$PWD" \
  ::: lint -- node "$repo/genesis/orchestrator/cargo-lint.mjs" -- -D warnings \
  ::: clippy-iroh -- node "$repo/genesis/orchestrator/cargo-lint.mjs" --features "p2p p2p-iroh" --all-targets -- -D warnings \
  ::: test -- cargo test --no-fail-fast
