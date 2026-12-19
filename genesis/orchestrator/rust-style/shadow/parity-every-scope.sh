#!/usr/bin/env bash
# Parity of the Rust style successor (epr-rust-style-v2) against v1 on one device, on the isolated
# shadow build, for the full tree and every cargo gate scope. Evidence only; decides nothing.
#
#   parity-every-scope.sh <device name> <evidence dir>
#
# Run from a clean, prepared worktree. Writes context.txt, scopes.txt, prepared-only.json,
# paired.json and verify-shadow.log into the evidence directory; the last line of context.txt is
# EXIT=0 when every step ran. Read paired.json for each scope's `parity`. First run on Shem
# (uid 0) at dev 1549d5a720: 28 of 28 scopes matched; one preparation 27 to 34 s, paired run 117 s.
set -uo pipefail
DEVICE=${1:?device name, as the steward names it}
OUT=${2:?evidence directory}
W=$(git rev-parse --show-toplevel) || exit 2
mkdir -p "$OUT" || exit 2
OUT=$(cd "$OUT" && pwd)
cd "$W" || exit 2
source genesis/orchestrator/rust-style-build-env.sh
rust_style_build_environment "$W" || exit 2
source genesis/agentic/bin/pool-lib.sh
T="$(slot_path "$(detect_family "$W")" genesis__orchestrator__rust-style dev)"
export CARGO_TARGET_DIR="$T" RUSTFLAGS="" CARGO_BUILD_JOBS=1 RUSTUP_TOOLCHAIN=1.100.0
{
  echo "date $(date -u +%FT%TZ) uid $(id -u) host-device $DEVICE worktree $W"
  echo "head $(git rev-parse HEAD) tree $(git rev-parse HEAD^{tree}) origin/dev $(git rev-parse origin/dev) dirty $(git status --porcelain | wc -l)"
  echo "rustc $(rustc -vV | tr '\n' ' ')"
} > "$OUT/context.txt"
cargo build --quiet --locked --manifest-path genesis/orchestrator/rust-style/Cargo.toml --bin epr-rust-style || { echo "v1 build failed" >> "$OUT/context.txt"; exit 2; }
s=$(date +%s)
cargo build --quiet --locked --manifest-path genesis/orchestrator/rust-style/shadow/Cargo.toml --bin epr-rust-style-v2 || { echo "v2 build failed" >> "$OUT/context.txt"; exit 2; }
echo "v2 build seconds $(( $(date +%s) - s ))" >> "$OUT/context.txt"
sha256sum "$T/debug/epr-rust-style" "$T/debug/epr-rust-style-v2" >> "$OUT/context.txt"
"$T/debug/epr-rust-style-v2" --method-cid >> "$OUT/context.txt" 2>&1
mapfile -t scopes < <(node -e '
const fs=require("fs"),path=require("path");const out=new Set(["."]);
const walk=d=>{for(const e of fs.readdirSync(d,{withFileTypes:true})){if(["node_modules",".git","target",".worktrees"].includes(e.name))continue;const p=path.join(d,e.name);if(e.isDirectory()){if(p.split("/").length<6)walk(p);}else if(e.name==="build-manifest.json"){const m=JSON.parse(fs.readFileSync(p,"utf8"));const ps=m.gate&&m.gate.projects;const list=Array.isArray(ps)?ps:Object.entries(ps||{}).map(([name,v])=>({name,...v}));for(const g of list){if(g.run&&g.run.cargo&&g.name!=="rust-style")out.add(g.dir||path.dirname(p))}}}};
walk(".");console.log([...out].sort().join("\n"));')
printf '%s\n' "${scopes[@]}" > "$OUT/scopes.txt"
args=(); for sc in "${scopes[@]}"; do args+=(--scope "$sc"); done
s=$(date +%s%N)
"$T/debug/epr-rust-style-v2" --root "$W" "${args[@]}" > "$OUT/prepared-only.json" 2> "$OUT/prepared-only.stderr"; echo "prepared-only exit $? ms $(( ($(date +%s%N) - s) / 1000000 ))" >> "$OUT/context.txt"
s=$(date +%s%N)
"$T/debug/epr-rust-style-v2" --root "$W" --against "$T/debug/epr-rust-style" "${args[@]}" > "$OUT/paired.json" 2> "$OUT/paired.stderr"; echo "paired exit $? ms $(( ($(date +%s%N) - s) / 1000000 ))" >> "$OUT/context.txt"
s=$(date +%s)
bash genesis/orchestrator/rust-style.sh --verify-shadow > "$OUT/verify-shadow.log" 2>&1; echo "verify-shadow exit $? seconds $(( $(date +%s) - s ))" >> "$OUT/context.txt"
echo "EXIT=0" >> "$OUT/context.txt"
