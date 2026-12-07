#!/usr/bin/env bash
# Regression coverage for cargo-stale-build-script-heal.sh.
#
# A fake cargo on PATH fails with the scenario's output for its first N calls and then
# succeeds; a fake readelf reports the interpreter written into a fake binary's bytes as
# "INTERP=<path>". Each scenario builds a fake target directory and asserts what the
# heal removed, how many times cargo ran, and the exit code.
#
#   a. first run succeeds                                    → exit 0, cargo ran once
#   b. build script missing, retry succeeds (heals)          → exit 0, ran twice, only the named crate's dirs removed
#   c. build script missing, retry fails the same way        → exit 101, ran twice (no third run)
#   d. a compiler error (fails differently)                  → exit 101, ran once, nothing removed
#   e. the signature AND a compiler error                    → exit 101, ran once, nothing removed
#   f. build script present, its interpreter absent          → exit 0, every executable with an absent interpreter removed, live ones kept
#   g. the named path lies outside CARGO_TARGET_DIR          → exit 101, ran once, nothing removed
#   h. CARGO_TARGET_DIR unset                                 → exit 101, ran once
#   i. no command                                            → exit 64
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
SCRIPT="${SCRIPT:-${REPO_ROOT}/scripts/ci/cargo-stale-build-script-heal.sh}"
TEST_ROOT="$(mktemp -d)"
trap 'rm -rf "${TEST_ROOT}"' EXIT

PASS=0
fail() { echo "FAIL: $*" >&2; exit 1; }
ok() { PASS=$((PASS + 1)); echo "ok - $*"; }

mkdir -p "${TEST_ROOT}/bin"
cat > "${TEST_ROOT}/bin/cargo" <<'STUB'
#!/usr/bin/env bash
# Fails with $SCENARIO/out for the first $(cat $SCENARIO/fails) calls, then succeeds.
n=$(( $(cat "$SCENARIO/calls" 2>/dev/null || echo 0) + 1 ))
echo "$n" > "$SCENARIO/calls"
if [ "$n" -le "$(cat "$SCENARIO/fails")" ]; then
  cat "$SCENARIO/out"
  exit 101
fi
echo "    Finished release profile [optimized] target(s)"
exit 0
STUB
cat > "${TEST_ROOT}/bin/readelf" <<'STUB'
#!/usr/bin/env bash
f="${!#}"
i="$(sed -n 's/^INTERP=//p' "$f" 2>/dev/null | head -1)"
[ -n "$i" ] || { echo "readelf: Error: Not an ELF file" >&2; exit 1; }
echo "      [Requesting program interpreter: ${i}]"
STUB
chmod +x "${TEST_ROOT}/bin/cargo" "${TEST_ROOT}/bin/readelf"
export PATH="${TEST_ROOT}/bin:${PATH}"

H1=63e225aaddda4122   # bindgen's build-script compile unit (named in the error)
H2=0123456789abcdef   # bindgen's build-script run unit
H3=fedcba9876543210   # bindgen lib
H4=1111222233334444   # bindgen-extra: a different crate sharing the prefix
H5=aaaabbbbccccdddd   # serde
H6=5555666677778888   # libsqlite3-sys build script
H7=9999000011112222   # sweettest test binary

LIVE_INTERP="${TEST_ROOT}/live-ld.so"
: > "$LIVE_INTERP"
DEAD_INTERP="${TEST_ROOT}/gone/glibc-2.42-67/lib/ld-linux-x86-64.so.2"

new_scenario() { # $1 name → sets SCENARIO, TGT
  SCENARIO="${TEST_ROOT}/$1"
  TGT="${SCENARIO}/cargo-target"
  mkdir -p "$SCENARIO"
  export SCENARIO
  local r="${TGT}/release"
  mkdir -p "${r}/build/bindgen-${H1}" "${r}/build/bindgen-${H2}/out" "${r}/build/bindgen-extra-${H4}" \
    "${r}/build/serde-${H5}" "${r}/build/libsqlite3-sys-${H6}" "${r}/deps"
  for h in "$H1" "$H2" "$H3"; do mkdir -p "${r}/.fingerprint/bindgen-${h}"; done
  mkdir -p "${r}/.fingerprint/bindgen-extra-${H4}" "${r}/.fingerprint/serde-${H5}" \
    "${r}/.fingerprint/libsqlite3-sys-${H6}" "${r}/.fingerprint/sweettest-${H7}"
  mkbin "${r}/build/bindgen-extra-${H4}/build-script-build" "$LIVE_INTERP"
  mkbin "${r}/build/serde-${H5}/build-script-build" "$LIVE_INTERP"
  mkbin "${r}/build/libsqlite3-sys-${H6}/build-script-build" "$LIVE_INTERP"
  mkbin "${r}/deps/sweettest-${H7}" "$LIVE_INTERP"
  echo rlib > "${r}/deps/libbindgen-${H3}.rlib"
}
mkbin() { printf 'ELF\nINTERP=%s\n' "$2" > "$1"; chmod +x "$1"; }

signature() { # $1 = target dir
  cat <<EOF
   Compiling bindgen v0.72.1
error: failed to run custom build command for \`bindgen v0.72.1\`

Caused by:
  could not execute process \`$1/release/build/bindgen-${H1}/build-script-build\` (never executed)

Caused by:
  No such file or directory (os error 2)
warning: build failed, waiting for other jobs to finish...
error: command \`/nix/store/x-cargo-1.95.0/bin/cargo test --no-run --message-format json-render-diagnostics --release\` exited with code 101
EOF
}

run() { # runs the script; sets RC, OUT
  set +e
  OUT="$(cd "$SCENARIO" && bash "$SCRIPT" "${SCENARIO}/build.log" cargo nextest archive --release 2>&1)"
  RC=$?
  set -e
}
calls() { cat "${SCENARIO}/calls" 2>/dev/null || echo 0; }
gone() { [ ! -e "$1" ] || fail "$2: expected removed: ${1#"$TGT"/}"; }
kept() { [ -e "$1" ] || fail "$2: expected kept: ${1#"$TGT"/}"; }

# a. success on the first run
new_scenario a; echo 0 > "$SCENARIO/fails"; : > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 0 ] && [ "$(calls)" -eq 1 ] || fail "a: rc=$RC calls=$(calls)"
ok "a. first run succeeds: exit 0, one run"

# b. the build script is missing; the retry succeeds
new_scenario b; echo 1 > "$SCENARIO/fails"; signature "$TGT" > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 0 ] || fail "b: rc=$RC; out: $OUT"
[ "$(calls)" -eq 2 ] || fail "b: cargo ran $(calls) times, want 2"
R="${TGT}/release"
gone "${R}/build/bindgen-${H1}" b; gone "${R}/build/bindgen-${H2}" b
for h in "$H1" "$H2" "$H3"; do gone "${R}/.fingerprint/bindgen-${h}" b; done
kept "${R}/build/bindgen-extra-${H4}" b; kept "${R}/.fingerprint/bindgen-extra-${H4}" b
kept "${R}/build/serde-${H5}" b; kept "${R}/.fingerprint/serde-${H5}" b
kept "${R}/deps/sweettest-${H7}" b; kept "${R}/deps/libbindgen-${H3}.rlib" b
grep -q 'is missing while cargo' <<<"$OUT" || fail "b: no cause line; out: $OUT"
grep -q 'removed 5 stale path' <<<"$OUT" || fail "b: no removal count line; out: $OUT"
grep -q 'retrying once' <<<"$OUT" || fail "b: no retry line"
[ "$(grep -c 'never executed' "${SCENARIO}/build.log")" -eq 1 ] && grep -q Finished "${SCENARIO}/build.log" \
  || fail "b: log does not hold both attempts"
ok "b. missing build script: named crate removed (5 paths), one retry, exit 0"

# c. the retry fails the same way: no third run
new_scenario c; echo 9 > "$SCENARIO/fails"; signature "$TGT" > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 101 ] || fail "c: rc=$RC"
[ "$(calls)" -eq 2 ] || fail "c: cargo ran $(calls) times, want 2"
grep -q 'retry failed too (exit 101); not retrying again' <<<"$OUT" || fail "c: no final line; out: $OUT"
ok "c. fails again after the heal: exit 101, exactly two runs"

# d. a compiler error: no heal, no retry
new_scenario d; echo 9 > "$SCENARIO/fails"
printf 'error[E0425]: cannot find value `x` in this scope\nerror: could not compile `sweettest`\n' > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 101 ] && [ "$(calls)" -eq 1 ] || fail "d: rc=$RC calls=$(calls)"
kept "${TGT}/release/build/bindgen-${H1}" d; kept "${TGT}/release/.fingerprint/bindgen-${H1}" d
grep -q 'cargo-heal' <<<"$OUT" && fail "d: the heal spoke for an unrelated failure: $OUT"
ok "d. fails differently: exit 101, one run, nothing removed"

# e. the signature mixed with a compiler error: a real failure, no retry
new_scenario e; echo 9 > "$SCENARIO/fails"
{ signature "$TGT"; echo 'error[E0308]: mismatched types'; } > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 101 ] && [ "$(calls)" -eq 1 ] || fail "e: rc=$RC calls=$(calls)"
kept "${TGT}/release/build/bindgen-${H1}" e
grep -q 'not healing: the log has errors besides' <<<"$OUT" || fail "e: no refusal line; out: $OUT"
ok "e. signature plus a compiler error: exit 101, one run, nothing removed"

# f. the build script exists, its interpreter does not: every such executable goes
new_scenario f; echo 1 > "$SCENARIO/fails"; signature "$TGT" > "$SCENARIO/out"
R="${TGT}/release"
mkbin "${R}/build/bindgen-${H1}/build-script-build" "$DEAD_INTERP"
mkbin "${R}/build/libsqlite3-sys-${H6}/build-script-build" "$DEAD_INTERP"
mkbin "${R}/deps/sweettest-${H7}" "$DEAD_INTERP"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 0 ] && [ "$(calls)" -eq 2 ] || fail "f: rc=$RC calls=$(calls); out: $OUT"
gone "${R}/build/bindgen-${H1}" f; gone "${R}/.fingerprint/bindgen-${H1}" f
gone "${R}/build/libsqlite3-sys-${H6}" f; gone "${R}/.fingerprint/libsqlite3-sys-${H6}" f
gone "${R}/deps/sweettest-${H7}" f; gone "${R}/.fingerprint/sweettest-${H7}" f
kept "${R}/build/serde-${H5}" f; kept "${R}/.fingerprint/serde-${H5}" f
kept "${R}/build/bindgen-extra-${H4}" f; kept "${R}/deps/libbindgen-${H3}.rlib" f
grep -q "its ELF interpreter ${DEAD_INTERP} is not in this shell" <<<"$OUT" || fail "f: no interpreter line; out: $OUT"
ok "f. absent interpreter: all executables linked against it removed, live ones kept, exit 0"

# g. a named path outside the target directory is refused
new_scenario g; echo 9 > "$SCENARIO/fails"; signature "${TEST_ROOT}/elsewhere" > "$SCENARIO/out"
CARGO_TARGET_DIR="$TGT" run
[ "$RC" -eq 101 ] && [ "$(calls)" -eq 1 ] || fail "g: rc=$RC calls=$(calls)"
grep -q 'is not a build-script directory under' <<<"$OUT" || fail "g: no refusal line; out: $OUT"
ok "g. named path outside CARGO_TARGET_DIR: exit 101, one run"

# h. no CARGO_TARGET_DIR: no heal
new_scenario h; echo 9 > "$SCENARIO/fails"; signature "$TGT" > "$SCENARIO/out"
( unset CARGO_TARGET_DIR; run; [ "$RC" -eq 101 ] && [ "$(calls)" -eq 1 ] ) || fail "h: expected exit 101 after one run"
kept "${TGT}/release/build/bindgen-${H1}" h
ok "h. CARGO_TARGET_DIR unset: exit 101, one run"

# i. usage
set +e; bash "$SCRIPT" only-a-log >/dev/null 2>&1; RC=$?; set -e
[ "$RC" -eq 64 ] || fail "i: rc=$RC"
ok "i. no command: exit 64"

echo "PASS ${PASS}/9"
