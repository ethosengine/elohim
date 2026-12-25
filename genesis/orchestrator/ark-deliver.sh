#!/usr/bin/env bash
# The landing's ark leg: register the ark this landing's gate built as a release in the device's
# bin store, and offer it to this person's other devices, so a sibling runs
# `epr bin follow --tool ark` with no local build. What eprfs-ingest.sh and eprfs-produce.sh are
# to epr, for a tool with one bin.
#
#   ark-deliver.sh <landing-commit>
#
# Run from the checkout root by .husky/pre-push.bash after a green `elohim-ark` gate, through
# `gate-runner.mjs --target elohim-ark --recipe _ark-deliver`: the gate's own slot and pinned
# toolchain, so only the crate that names the source commit recompiles and the rest is what the
# gate tested. By hand, run that same command.
#
# The release names the commit that last changed ark's sources, not the landing: `epr bin
# source-state` reads it, ARK_SOURCE_COMMIT carries it into `ark --version`, and the store
# refuses an ark that names another. Moving the device's head is not done here: the commit is
# published only once this push completes, so the device's next arrival lands it.
#
# Nothing here fails a push. Every refusal prints one line
#   [ark] <what was not done> (<reason>)
# and exits 0. ARK_PRODUCER=off turns the leg off; EPR_PRODUCER_BIN names the driving epr.
#
# An offer crosses only with its C level on record (pool-policy.json declared_targets, backlog
# steward-device-arrival row 29.2), because a sibling draws nothing whose C level is unmeasured.
# Until that record lists the `elohim` workspace, the release is registered here and not offered.
set -uo pipefail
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
((${#dropped[@]} == 0)) || echo "[ark] build variables unset and not recorded: ${dropped[*]}"
# This script's own rustc, cargo and `describe` never download a toolchain.
export RUSTUP_AUTO_INSTALL=0

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo="$(pwd -P)"
landing="${1:-}"
policy=genesis/agentic/pool-policy.json

skip() {
  echo "[ark] $1 ($2)"
  exit 0
}
# The first line of a refusal that says something.
reason_of() {
  grep -v -e ': pending, not enforced$' -e '^reach: ' -e '^[[:space:]]*$' <<<"$1" | head -n 1 | cut -c1-240
}
field() { # field <json> <key> [<key within it>...]
  python3 -c 'import json, sys
try:
    value = json.loads(sys.argv[1])
    for key in sys.argv[2:]:
        value = value.get(key)
except Exception:
    value = None
if isinstance(value, bool):
    value = str(value).lower()
print(value if isinstance(value, str) else "")' "$@"
}

[[ "${ARK_PRODUCER:-on}" == off ]] && skip "release not registered" "ARK_PRODUCER=off"
[[ -n "$landing" && "$(git rev-parse HEAD 2>/dev/null)" == "$landing" ]] ||
  skip "release not registered" "HEAD is not the landing commit ${landing:0:12}"
# A device act, not a read the gate's evidence rests on: the runner would count it, find it
# undeclared and turn the ark leg red after the release was registered (as in eprfs-ingest.sh).
epr="${EPR_PRODUCER_BIN:-$(env -u GATE_DEVICE_EPR_READS node "$here/device-epr.mjs" 2>/dev/null)}"
[[ -x "$epr" ]] || skip "release not registered" "no device epr"
state="$("$epr" bin --tool ark source-state --repo "$repo" 2>&1)" ||
  skip "release not registered" "source-state refused: $(reason_of "$state")"
source_commit="$(field "$state" head)"
[[ "$(field "$state" clean)" == true ]] ||
  skip "release not registered" "ark's sources are dirty in this checkout"

# The build, the C check, `describe` and `key` run under the fixed build PATH (row 328), which the method
# records. `put` keeps the session's PATH, where brit-build-ref is.
# shellcheck source=genesis/orchestrator/native-build-path.sh
. "$here/native-build-path.sh" || skip "release not registered" "native-build-path.sh does not load"
said="$(native_build_tools 2>&1)" || skip "release not registered" "$said"
build_path="$(native_build_path)"

target="${CARGO_TARGET_DIR:-}"
[[ -n "$target" ]] || skip "release not registered" "no gate slot: run it through gate-runner.mjs --recipe _ark-deliver"

# The build's environment, and with it what the offer can say about its C.
triple="$(env PATH="$build_path" rustc -vV 2>/dev/null | sed -n 's/^host: //p')"
declared="$(python3 -c 'import json, sys
target = (json.load(open(sys.argv[1])).get("declared_targets") or {}).get(sys.argv[2])
if not isinstance(target, dict) or "elohim" not in (target.get("workspaces") or []):
    sys.exit(0)
print(target["isa"])
print(target["cflags"])
for name, value in (target.get("env") or {}).items():
    print(f"{name}={value}")' "$repo/$policy" "$triple" 2>/dev/null)"
target_args=()
recorded=(--env "ARK_SOURCE_COMMIT=$source_commit")
export RUSTFLAGS="" ARK_SOURCE_COMMIT="$source_commit"
if [[ -n "$declared" ]]; then
  mapfile -t lines <<<"$declared"
  target_args=(--target-isa "${lines[0]}" --target-cflags "${lines[1]}")
  for name in "CFLAGS_${triple//-/_}" "CXXFLAGS_${triple//-/_}"; do
    export "$name=${lines[1]}"
    recorded+=(--env "$name=${lines[1]}")
  done
  for line in "${lines[@]:2}"; do export "${line?}"; done
fi

out="$target/producer-ark"
mkdir -p "$out" || skip "release not registered" "$out cannot be created"
(cd "$repo/elohim" && env PATH="$build_path" cargo build --locked -p elohim-ark --bin ark --message-format=json) \
  >"$out/build-messages.json" 2>"$out/build.err" ||
  skip "release not registered" "the build failed: $(tail -n 1 "$out/build.err" | cut -c1-240)"
# The build read the tree for minutes: an edit or another HEAD meanwhile, and the bytes are no
# clean build of the commit they name.
after="$("$epr" bin --tool ark source-state --repo "$repo" 2>&1)"
[[ "$(field "$after" clean)" == true && "$(field "$after" head)" == "$source_commit" &&
  "$(git rev-parse HEAD 2>/dev/null)" == "$landing" ]] ||
  skip "release not registered" "ark's sources or HEAD changed while it was built"
bytes="$target/debug/ark"
ingested="$("$epr" bin --tool ark ingest "$bytes" --source-commit "$source_commit" --tree-clean true \
  --gate-run "${GATE_RUN_KIND:-pre-push}" --repo "$repo" 2>"$out/ingest.err")" ||
  skip "release not registered" "the store refused it: $(reason_of "$ingested
$(cat "$out/ingest.err")")"
release="$(field "$ingested" cid)"
[[ -n "$release" ]] || skip "release not registered" "ingest named no release"
echo "[ark] release $release registered, built from ${source_commit:0:12}; the next arrival lands it once ${landing:0:12} is on dev (by hand: \`epr bin follow --tool ark\`, or \`bootstrap\` for the first)"

not_offered="release $release not offered to this person's other devices"
[[ -n "$declared" ]] ||
  skip "$not_offered" "$policy declares no C baseline for the elohim workspace on ${triple:-this host}"
finding="$(env PATH="$build_path" "$(command -v node)" "$here/c-baseline.mjs" --triple "$triple" 2>"$out/c-baseline.err")" ||
  skip "$not_offered" "$(reason_of "$finding")"
while IFS= read -r name; do
  case "$name" in
    CARGO_HOME | RUSTUP_HOME | CARGO_TARGET_DIR | CARGO_BUILD_JOBS | RUST_TEST_THREADS | RUST_BACKTRACE | RUST_LOG | RUSTFLAGS | RUSTUP_AUTO_INSTALL) ;;
    CARGO_NET_OFFLINE | CARGO_BUILD_BUILD_DIR) ;;
    CARGO_* | RUST*) recorded+=(--env "$name=${!name}") ;;
  esac
done < <(compgen -e | LC_ALL=C sort)
# describe resolves the whole workspace offline, and building ark alone fetched only ark's crates.
(cd "$repo/elohim" && env PATH="$build_path" cargo fetch --locked --target "$triple") >"$out/fetch.err" 2>&1 ||
  skip "$not_offered" "cargo fetch failed: $(tail -n 1 "$out/fetch.err" | cut -c1-240)"
said="$(env PATH="$build_path" "$epr" artifact describe --project elohim-ark --bin ark --rustflags "" \
  --sources "elohim/ark/build-manifest.json#gate-ark" --crate elohim/ark/cli --repo "$repo" \
  --out "$out/method.json" "${target_args[@]}" "${recorded[@]}" 2>&1)" ||
  skip "$not_offered" "describe refused: $(reason_of "$said")"
# These three change no byte, so the method does not record them; `key` and `put` refuse an
# unrecorded CARGO_* or RUST* variable, so they run without (as in eprfs-produce.sh).
unguarded=(env -u RUSTUP_AUTO_INSTALL -u CARGO_NET_OFFLINE -u CARGO_BUILD_BUILD_DIR)
input="$("${unguarded[@]}" PATH="$build_path" "$epr" artifact key --method "$out/method.json" --repo "$repo" --print input 2>"$out/key.err" | tail -n 1)"
[[ -n "$input" ]] || skip "$not_offered" "key refused: $(reason_of "$(cat "$out/key.err")")"
# Where ingest named the bin's bytes, put refuses to record any others.
expect=()
ingested_bin="$(field "$ingested" bins ark)"
[[ -n "$ingested_bin" ]] && expect=(--expect-output "$ingested_bin")
said="$(timeout 600 "${unguarded[@]}" "$epr" artifact put --method "$out/method.json" --input "$input" --bytes "$bytes" \
  "${expect[@]}" --project elohim-ark --commit "$landing" --release "$release" --release-bin ark \
  --build-messages "$out/build-messages.json" --cross --repo "$repo" --json 2>"$out/put.err")" ||
  skip "$not_offered" "put refused: $(reason_of "$said
$(cat "$out/put.err")")"
# An epr from before --expect-output on put takes the option and ignores it.
output="$(field "$said" output)"
[[ -z "$ingested_bin" || "$output" == "$ingested_bin" ]] ||
  skip "$not_offered" "put recorded ${output:-no output}, not the ingested $ingested_bin"
[[ "$(field "$said" crosses)" == true ]] || skip "$not_offered" "put recorded it, but it does not cross"
echo "[ark] release $release offered to this person's other devices"
