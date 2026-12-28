#!/usr/bin/env bash
# The eprfs gate's producer leg: offer the release the gate just built and ingested to this
# person's other devices, so a sibling at the same head runs `epr bin follow --tool epr` with no
# local build (backlog steward-device-arrival row 1; native-throughput DoD 1).
#
#   eprfs-produce.sh <tested-head> <tree-clean> <ingest-json>
#
# Called by eprfs-ingest.sh (the root justfile's `_eprfs-ingest-around`) in the same shell environment its
# `cargo build` ran in. That build ran under the fixed build PATH (native-build-path.sh, row 328), so
# rustc, the C check, the replay, `describe` and `key` run under it here too, and the method records the
# PATH that was really used. `put` keeps the session's PATH, where brit-build-ref is.
# It runs after the baseline ingest has established the release identity. For each
# of epr and bin-launch it runs `epr artifact describe` and `epr artifact key` against this tested
# checkout, then annotates that already-held release in place with those keys labelled as producer
# annotations outside rcid. Only then does it run `epr artifact put --release <ingested release> --release-bin
# <bin> --cross` on the gate's own bytes in $CARGO_TARGET_DIR/debug, and put refuses bytes that are
# not the ingested ones (--expect-output). No second build: the method
# records the environment the gate's build ran under, and `put` re-checks that this process's
# environment is that record.
# Under a declared target the build is replayed once with --message-format=json (a no-op over its
# fresh units) and put is handed those messages as --build-messages, the evidence of the C level.
#
# A put never fails the gate. Every refusal prints one line
#   [gate] epr producer put skipped (<reason>; gate remains green)
# and exits 0. EPRFS_PRODUCER=off turns the leg off. EPR_PRODUCER_BIN overrides the driving epr
# (default: the epr this gate built).
#
# Before any describe, the C the build compiled is checked against the target's declared level
# (pool-policy.json declared_targets, backlog steward-device-arrival row 29.2: a v3-default gcc put
# AVX2 into ring's C and a v2 sibling died with SIGILL running the drawn epr). A finding prints
#   [gate] epr producer put withheld (<first finding>; gate remains green)
# and exits 0: these bytes are kept from siblings, and the device's own gate outcome is unchanged.
# EPRFS_C_BASELINE_CHECK overrides the checker (default: c-baseline.mjs beside this script); an
# override prints one `[gate] epr producer C baseline check overridden: ...` line. The reason is
# the checker's stdout; its stderr goes to the gate log.
set -uo pipefail
# A follow (`epr bin follow`, offer.rs) runs this script only when it finds this exact line. The number
# stands for four things: put names its bytes, the method holds only the variables listed below, an
# offline device stays offline, and the build is described under the fixed PATH. Raise it in both
# places when one of these changes.
# shellcheck disable=SC2034
PRODUCER_PROTOCOL=2
# This script's own rustc, cargo and `describe` never download a toolchain.
export RUSTUP_AUTO_INSTALL=0
# Only the CARGO_* and RUST* variables that can change the bytes, or that say where and how fast a
# build runs, stay set here. The method below records the first kind, and this person's other
# devices can read it, so no credential, address or name of this session may reach it. A name that
# is in no list is unset and named in one line, never with its value.
dropped=()
for name in $(compgen -e); do
  case "$name" in
    CARGO_HOME | RUSTUP_HOME | CARGO_TARGET_DIR | CARGO_BUILD_JOBS | RUST_TEST_THREADS | RUST_BACKTRACE | RUST_LOG | RUSTUP_AUTO_INSTALL) ;;
    CARGO_NET_OFFLINE | CARGO_BUILD_BUILD_DIR) ;;
    RUSTFLAGS | RUSTC | RUSTC_WRAPPER | RUSTC_WORKSPACE_WRAPPER | RUSTC_BOOTSTRAP | RUSTUP_TOOLCHAIN) ;;
    CARGO_ENCODED_RUSTFLAGS | CARGO_INCREMENTAL | CARGO_PROFILE_*) ;;
    CARGO_BUILD_RUSTC | CARGO_BUILD_RUSTC_WRAPPER | CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER | CARGO_BUILD_RUSTFLAGS | CARGO_BUILD_TARGET | CARGO_BUILD_INCREMENTAL) ;;
    CARGO_TARGET_*_RUSTFLAGS | CARGO_TARGET_*_LINKER) ;;
    CARGO_TARGET_POOL_* | RUST_STYLE_*) unset "$name" ;;
    CARGO_* | RUST*) unset "$name" && dropped+=("$name") ;;
  esac
done
((${#dropped[@]} == 0)) || echo "[gate] epr producer: build variables unset and not recorded: ${dropped[*]}"

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=genesis/orchestrator/native-build-path.sh
. "$here/native-build-path.sh" || exit 1
build_tools="$(native_build_tools 2>&1)" && build_tools=""
build_path="$(native_build_path)"
tested_head="${1:-}"
tree_clean="${2:-}"
ingest_json="${3:-}"
repo="$(pwd -P)"
target="${CARGO_TARGET_DIR:-}"
epr="${EPR_PRODUCER_BIN:-$target/debug/epr}"
sources="elohim/eprfs/bin-build-view.json#bin-build"
bins=(epr bin-launch)
declare -A crate=([epr]=elohim/eprfs/epr-cli [bin-launch]=elohim/eprfs/device-runtime)
# The features each bin's own crate is built with. A descriptor states only what is true of that
# binary: bin-launch's crate (elohim-device-runtime) has no blob-store feature, and the put's
# `cargo tree -p <crate> --features ...` refuses a feature its crate does not declare.
declare -A features=([epr]=blob-store [bin-launch]=)

skip() {
  echo "[gate] epr producer put skipped ($1; gate remains green)"
  exit 0
}

withhold() {
  echo "[gate] epr producer put withheld ($1; gate remains green)"
  exit 0
}

# The first line of a refusal that says something: the not-enforced gap notes come first.
reason_of() {
  grep -v -e ': pending, not enforced$' -e '^reach: ' -e '^[[:space:]]*$' <<<"$1" | head -n 1 | cut -c1-240
}

json_field() { # json_field <json> <python expression over `d`>
  python3 -c 'import json,sys
try:
    d = json.loads(sys.argv[1])
    v = eval(sys.argv[2], {}, {"d": d})
except Exception:
    v = None
print(v if isinstance(v, str) else "")' "$1" "$2"
}

[[ "${EPRFS_PRODUCER:-on}" == off ]] && skip "EPRFS_PRODUCER=off"
[[ -n "$target" ]] || skip "CARGO_TARGET_DIR is not set"
# The gate has checked this. A follow without these tools has built under its own PATH.
[[ -z "$build_tools" ]] || skip "$build_tools"
[[ "$tree_clean" == true ]] || skip "epr's source closure was not clean across the build"
head="$(git -C "$repo" rev-parse HEAD 2>/dev/null)" || skip "HEAD does not resolve"
[[ -n "$tested_head" && "$head" == "$tested_head" ]] \
  || skip "HEAD ${head:0:12} is not the tested head ${tested_head:0:12}"
release="$(json_field "$ingest_json" 'd.get("cid") or d.get("rcid")')"
[[ -n "$release" ]] || skip "no release was ingested"
# The two bins are one release: neither is put unless the store holds both.
declare -A ingested
for bin in "${bins[@]}"; do
  ingested[$bin]="$(json_field "$ingest_json" "d[\"bins\"][\"$bin\"]")"
  [[ -n "${ingested[$bin]}" ]] || skip "the ingested release names no $bin"
done
[[ -x "$epr" ]] || skip "$epr is not executable"
[[ -f "$repo/${sources%%#*}" ]] || skip "${sources%%#*} is not in the checkout"

# The triple the build compiled for, from the compiler that built it (`rustc -vV`'s host line, the
# triple describe records): one source, so the record looked up below is the build's own and an
# x86_64 musl or gnux32 build never reads the gnu record (E12 L2a rework, ruling 3).
host_triple="$(env PATH="$build_path" rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
[[ -n "$host_triple" ]] || withhold "rustc -vV names no host triple, so the build's target is unknown"

# The C level, in this same environment the build ran in. A missing checker withholds too: an
# offer whose C level nobody read is the one that trapped on shem.
check="${EPRFS_C_BASELINE_CHECK:-$here/c-baseline.mjs}"
out="$target/producer"
mkdir -p "$out" || skip "$out cannot be created"
# An override decides what gates an offer, so the gate log names it, before the check runs.
[[ -n "${EPRFS_C_BASELINE_CHECK:-}" ]] \
  && echo "[gate] epr producer C baseline check overridden: EPRFS_C_BASELINE_CHECK=$check (not $here/c-baseline.mjs)"
[[ -f "$check" ]] || withhold "the C baseline check $check is not there"
# The finding is the checker's stdout alone; its stderr (a node warning, a trace) goes to the gate
# log as it is, never into the withheld reason.
said="$(env PATH="$build_path" "$(command -v node)" "$check" --triple "$host_triple" 2>"$out/c-baseline.err")"
status=$?
cat "$out/c-baseline.err" >&2
if ((status != 0)); then
  finding="$(reason_of "$said")"
  withhold "${finding:-the C baseline check exited $status}"
fi

# The declared target, read from the record at this checkout (pool-policy.json declared_targets,
# row 29.2) for the build's triple and this workspace, never written here: describe takes it as
# --target-isa / --target-cflags, and `put` checks the recorded CFLAGS_<triple> and the compile
# commands of the build that produced the bytes (the --build-messages below) against it before it
# writes the env:isa-c marker (E12 L2a). No
# record for this host or workspace declares nothing, and put then writes no marker. A record that
# names this host and workspace but cannot be read whole withholds: an offer whose target nobody
# could read is the one that trapped on shem.
policy="genesis/agentic/pool-policy.json"
said="$(python3 -c 'import json, os, sys
path, triple, workspace = sys.argv[1:4]
if not os.path.exists(path):
    sys.exit(0)
try:
    with open(path, encoding="utf-8") as f:
        record = json.load(f).get("declared_targets") or {}
except Exception:
    print(f"{sys.argv[4]} cannot be read, so its declared target is unknown")
    sys.exit(2)
target = record.get(triple) if isinstance(record, dict) and triple else None
if not isinstance(target, dict) or workspace not in (target.get("workspaces") or []):
    sys.exit(0)
for field in ("isa", "cflags"):
    if not isinstance(target.get(field), str) or not target[field].strip():
        print(f"declared target {triple} in {sys.argv[4]} has no {field}")
        sys.exit(2)
print(target["isa"])
print(target["cflags"])' "$repo/$policy" "$host_triple" elohim/eprfs "$policy")" \
  || withhold "${said:-$policy could not be read}"
declared=()
if [[ -n "$said" ]]; then
  mapfile -t isa_cflags <<<"$said"
  declared=(--target-isa "${isa_cflags[0]}" --target-cflags "${isa_cflags[1]}")
fi

# The environment as the build saw it. `describe` records PATH, RUSTFLAGS (given) and the native
# toolchain variables itself; every other build variable set here is recorded as is, so the
# method states what the bytes were built under and `put`'s environment check holds by
# construction. The benign set mirrors epr-cli's BENIGN_BUILD_ENV. Of the C family only the
# declared target's triple-suffixed flags are recorded, as --env beside the declared target, so
# put compares the one with the other; the checker refuses the rest.
recorded=()
while IFS= read -r name; do
  case "$name" in
    CARGO_HOME | RUSTUP_HOME | CARGO_TARGET_DIR | CARGO_BUILD_JOBS | RUST_TEST_THREADS | RUST_BACKTRACE | RUST_LOG | RUSTUP_AUTO_INSTALL) ;;
    RUSTFLAGS) ;;
    CARGO_NET_OFFLINE | CARGO_BUILD_BUILD_DIR) ;;
    CARGO_* | RUST*) recorded+=(--env "$name=${!name}") ;;
    CFLAGS_x86_64_unknown_linux_gnu | CXXFLAGS_x86_64_unknown_linux_gnu) recorded+=(--env "$name=${!name}") ;;
  esac
done < <(compgen -e | LC_ALL=C sort)

for bin in "${bins[@]}"; do
  [[ -f "$target/debug/$bin" && -f "$target/debug/$bin.d" ]] \
    || skip "$target/debug/$bin or its dep-info was not built"
done

# The build's own evidence of its C level (E12 L2a rework, ruling 1): under a declared target, the
# gate's build is replayed with the ingest build's package arguments and --message-format=json, a
# no-op over its fresh units that still names each bin's executable and every build script's
# OUT_DIR, beside which cargo keeps cc's `running:` log (the record's CC_ENABLE_DEBUG_OUTPUT). put
# binds the messages to the bytes by the executable and judges every compile command in them, and
# stamps env:isa-c only on that evidence. A replay that fails withholds: these bytes have no
# evidence then.
build_args=(-p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store)
evidence=()
if ((${#declared[@]})); then
  messages="$out/build-messages.json"
  (cd "$repo/elohim/eprfs" && env PATH="$build_path" cargo build "${build_args[@]}" --message-format=json) \
    >"$messages" 2>"$out/build-messages.err" \
    || withhold "the build's --message-format=json replay failed: $(reason_of "$(cat "$out/build-messages.err")")"
  evidence=(--build-messages "$messages")
fi

# describe resolves the whole locked workspace offline, and building the two bins alone fetched only
# their crates. The network is asked only when one is missing, and never under CARGO_NET_OFFLINE.
fetch=(env PATH="$build_path" cargo fetch --locked --target "$host_triple")
(cd "$repo/elohim/eprfs" && { "${fetch[@]}" --offline || "${fetch[@]}"; }) >"$out/fetch.err" 2>&1 \
  || skip "cargo fetch failed: $(tail -n 1 "$out/fetch.err" | cut -c1-240)"

annotate_release=true
head_before_keys="$(git -C "$repo" rev-parse HEAD 2>/dev/null)" || head_before_keys=""
if [[ -z "$head_before_keys" || "$head_before_keys" != "$tested_head" ]]; then
  echo "[gate] epr producer: derivation keys not recorded (HEAD ${head_before_keys:0:12} is not the tested head ${tested_head:0:12} before key computation)"
  annotate_release=false
fi

# These three change no byte, so the method does not record them and every sibling keeps the same
# derivation key. `key` and `put` refuse an unrecorded CARGO_* or RUST* variable, so they run without;
# the pin has just answered rustc and `describe` under the guard.
unguarded=(env -u RUSTUP_AUTO_INSTALL -u CARGO_NET_OFFLINE -u CARGO_BUILD_BUILD_DIR)

declare -A input
for bin in "${bins[@]}"; do
  method="$out/method-$bin.json"
  bin_features=()
  [[ -n "${features[$bin]}" ]] && bin_features=(--features "${features[$bin]}")
  said="$(env PATH="$build_path" "$epr" artifact describe --project eprfs --bin "$bin" "${bin_features[@]}" --rustflags "${RUSTFLAGS-}" \
    --sources "$sources" --crate "${crate[$bin]}" --repo "$repo" --out "$method" \
    "${declared[@]}" "${recorded[@]}" 2>&1)" || skip "describe $bin refused: $(reason_of "$said")"
  said="$("${unguarded[@]}" PATH="$build_path" "$epr" artifact key --method "$method" --repo "$repo" --print input 2>"$out/key-$bin.err")" \
    || skip "key $bin refused: $(reason_of "$said
$(cat "$out/key-$bin.err")")"
  input[$bin]="$(tail -n 1 <<<"$said")"
done

# These keys describe the tested checkout and therefore must be attached by the producer that
# read that checkout, before either Produce is written. Annotation mutates only the already-held
# release record; it cannot create another release or provenance row.
key_pairs=()
for bin in "${bins[@]}"; do
  key_pairs+=("$bin" "${input[$bin]}")
done
derivation_keys="$(python3 -c 'import json, sys
print(json.dumps(dict(zip(sys.argv[1::2], sys.argv[2::2])), separators=(",", ":")))' "${key_pairs[@]}")" || {
  echo "[gate] epr producer: derivation keys not recorded (the keys could not be encoded)"
  annotate_release=false
}
# The annotation is a recorded fact the put does not depend on: a refusal leaves the release
# unannotated, says so once, and the put goes ahead as it did before keys.
if [[ "$annotate_release" == true ]] && ! annotated="$("$epr" bin --tool epr annotate \
  --release "$release" --derivation-keys "$derivation_keys" --expect-head "$tested_head" \
  --repo "$repo" 2>"$out/annotate.err")"; then
  echo "[gate] epr producer: derivation keys not recorded (annotate refused: $(reason_of "$annotated
$(cat "$out/annotate.err")"))"
fi

for bin in "${bins[@]}"; do
  said="$(timeout 600 "${unguarded[@]}" "$epr" artifact put --method "$out/method-$bin.json" --input "${input[$bin]}" \
    --bytes "$target/debug/$bin" --expect-output "${ingested[$bin]}" --project eprfs --commit "$tested_head" \
    --release "$release" --release-bin "$bin" "${evidence[@]}" --cross --repo "$repo" --json \
    2>"$out/put-$bin.err")" \
    || skip "put $bin refused: $(reason_of "$said
$(cat "$out/put-$bin.err")")"
  printf '%s\n' "$said" >"$out/put-$bin.json"
  # An epr from before --expect-output on put takes the option and ignores it.
  output="$(json_field "$said" 'd.get("output")')"
  [[ "$output" == "${ingested[$bin]}" ]] \
    || skip "put $bin recorded ${output:-no output}, not the ingested ${ingested[$bin]}"
  [[ "$(json_field "$said" '"yes" if d.get("crosses") else ""')" == yes ]] \
    || skip "put $bin was recorded but does not cross"
done
echo "[gate] epr producer put: release $release at ${tested_head:0:12}, epr ${ingested[epr]}, bin-launch ${ingested[bin-launch]} (crosses)"
