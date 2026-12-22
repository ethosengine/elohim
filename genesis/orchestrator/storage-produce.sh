#!/usr/bin/env bash
# Production and verification use the same scrubbed storage environment.
set -euo pipefail
usage() {
  echo "usage: $0 [--inputs-only | --conform LOCAL SIBLING NOTES_REPO | --draw DEST] (absolute paths)" >&2
  exit 2
}
case "${1-}" in
  '') (( $# == 0 )) || usage ;;
  --inputs-only) (( $# == 1 )) || usage ;;
  --conform) [[ $# == 4 && $2 == /* && $3 == /* && $4 == /* ]] || usage ;;
  --draw)
    [[ $# == 2 && $2 == /* ]] || usage
    [[ ! -e $2 && ! -L $2 ]] || { echo "draw needs a fresh destination" >&2; exit 2; }
    ;;
  *) usage ;;
esac
cd "$(dirname "$0")/../.."
: "${EPR_STORAGE_ARCHIVE:?set the verified storage archive}" "${EPR_STORAGE_CACHE:?set a private cache directory}" "${EPR_STORAGE_GCC:?set the pinned GCC executable}"
epr=$(command -v "${EPR_BIN:-epr}")
slot=$(cd elohim/elohim-storage && cargo-pool key | sed -n 's/^slot_dev=//p')
[[ "$slot" == /* ]] || { echo 'missing storage cargo pool slot' >&2; exit 1; }
mkdir -p "$slot" "$EPR_STORAGE_CACHE"
receipt=$(mktemp -d "$slot/storage-request.XXXXXXXX")
echo "storage request in $receipt" >&2
policy=elohim/eprfs/epr-cli/src/artifact/storage-floor.json
floor=$(node -p "require('./$policy').sysroot")
rust='--cfg getrandom_backend="custom"'
storage_artifact() {
  local -a private_tools=()
  # `describe` runs first and asks the pinned rustc and cargo, so an absent pin refuses here instead
  # of downloading. The later verbs refuse a RUST* variable the method does not record.
  if [[ $1 == describe ]]; then private_tools=(RUSTUP_AUTO_INSTALL=0); fi
  if [[ -v EPR_STORAGE_BINUTILS ]]; then
    private_tools+=("EPR_STORAGE_BINUTILS=$EPR_STORAGE_BINUTILS")
  fi
  env -i "${private_tools[@]}" HOME="$HOME" XDG_CONFIG_HOME="$XDG_CONFIG_HOME" XDG_DATA_HOME="$XDG_DATA_HOME" \
    XDG_CACHE_HOME="$XDG_CACHE_HOME" RUSTUP_HOME="$RUSTUP_HOME" CARGO_HOME="$CARGO_HOME" \
    PATH=/opt/rust/cargo/bin:/usr/local/bin:/usr/bin:/bin \
    RUSTUP_TOOLCHAIN=1.100.0 LIBCLANG_PATH=/usr/lib64 RUSTFLAGS="$rust" CARGO_TARGET_DIR="$slot" \
    CC_ENABLE_DEBUG_OUTPUT=1 CFLAGS_x86_64_unknown_linux_gnu=-march=x86-64-v2 \
    CXXFLAGS_x86_64_unknown_linux_gnu=-march=x86-64-v2 EPR_STORAGE_ARCHIVE="$EPR_STORAGE_ARCHIVE" \
    EPR_STORAGE_CACHE="$EPR_STORAGE_CACHE" EPR_STORAGE_GCC="$EPR_STORAGE_GCC" \
    "$epr" artifact "$@"
}
storage_artifact describe --project elohim-storage --bin elohim-storage --features 'p2p p2p-iroh' \
  --rustflags "$rust" --sources elohim/holochain/build-manifest.json#cargo-build-storage \
  --crate elohim/elohim-storage --target-isa x86-64-v2 --target-cflags=-march=x86-64-v2 \
  --target-sysroot "$floor" --out "$receipt/method.json" >&2
storage_artifact key --method "$receipt/method.json" --json > "$receipt/key.json" || {
  rc=$?
  cat "$receipt/key.json" >&2
  exit "$rc"
}
# Compare native inputs on both devices before authorizing either build.
if [[ ${1-} == --inputs-only ]]; then
  storage_artifact key --method "$receipt/method.json" --print lines > "$receipt/input.lines"
  cat "$receipt/key.json"
  exit 0
fi
if [[ ${1-} == --conform ]]; then
  storage_artifact conform "$2" "$3" "$4" --method "$receipt/method.json" > "$receipt/conformance.json"
  cat "$receipt/conformance.json"
  exit 0
fi
if [[ ${1-} == --draw ]]; then
  storage_artifact fetch --method "$receipt/method.json" --dest "$2" --json > "$receipt/draw.json"
  cat "$receipt/draw.json"
  exit 0
fi
storage_artifact put --project elohim-storage --method "$receipt/method.json" \
  --commit "$(node -p "require('$receipt/key.json').head")" \
  --input "$(node -p "require('$receipt/key.json').input")" --cross --json > "$receipt/result.json" || {
    rc=$?
    cat "$receipt/result.json" >&2
    exit "$rc"
  }
cat "$receipt/result.json"
