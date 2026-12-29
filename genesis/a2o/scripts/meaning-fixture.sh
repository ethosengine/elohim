#!/usr/bin/env bash
# From the checkout, run with EPR_BIN and IROH_RELAY_BIN pointing at local
# binaries. MEANING_TRANSPORT_TEST selects the built iroh_planes test binary.
# Only the fixture bundle is packed. Deployed DNA bundles stay untouched.
set -euo pipefail
cd "$(dirname "$0")/../../.."
base="$PWD/genesis/local-dev/meaning"
mkdir -p "$base"
stage=$(mktemp -d "$base/bundle-XXXXXX")
for pair in elohim:content_store imagodei:imagodei; do
  dna="elohim/holochain/dna/${pair%:*}"
  zome=${pair#*:}
  (
    cd "$dna"
    RUSTFLAGS='--cfg getrandom_backend="custom" -C link-arg=--allow-undefined -C debuginfo=0' \
      cargo build --locked --target wasm32-unknown-unknown -j2 -p "$zome" -p "${zome}_integrity"
  )
  sed 's@target/wasm32-unknown-unknown/release/@@g' "$dna/dna.yaml" > "$stage/dna.yaml"
  cp "$dna/target/wasm32-unknown-unknown/debug/"{"$zome","${zome}_integrity"}.wasm "$stage/"
  hc dna pack "$stage"
done
python3 - "$stage" <<'PY'
import sys, yaml
from pathlib import Path
app=yaml.safe_load(Path("elohim/holochain/dna/elohim/workdir/happ.yaml").read_text())
app["roles"]=[r for r in app["roles"] if r["name"] in ("lamad","imagodei")]
app["name"]="meaning"
Path(sys.argv[1],"happ.yaml").write_text(yaml.safe_dump(app))
PY
hc app pack "$stage"
cd genesis/a2o
exec ../../node_modules/.bin/tsx scripts/meaning-reconciliation.ts "$stage/meaning.happ"
