#!/usr/bin/env bash
# Hermetic contract test: check targets must run through BuildKit with the
# intended Dockerfile/context and no image exporter or nerdctl image load.
set -euo pipefail

REPO_ROOT="$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
CI="${REPO_ROOT}/scripts/ci"
T="$(mktemp -d)"
trap 'rm -rf "${T}"' EXIT
BIN="${T}/bin"
mkdir -p "${BIN}"
CALLS="${T}/buildctl-calls"
export CALLS
# The two helpers meet under this root on the CI builder, in a directory keyed by
# the Jenkins build; keep the test's markers out of the builder's real root (this
# test runs there first) and name the build the test plays.
export QUALITY_GATE_SYNC_ROOT="${T}/sync"
export BUILD_TAG='jenkins-test-build-a'
SYNC="${QUALITY_GATE_SYNC_ROOT}/${BUILD_TAG}"
unset BUILD_NUMBER

cat > "${BIN}/buildctl" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "${CALLS}"
case " $* " in
  *' debug workers '*) exit 0 ;;
  *' build '*) ;;
  *) echo "unexpected buildctl invocation: $*" >&2; exit 97 ;;
esac
# A failing solve: replay a recorded BuildKit log and exit as buildctl does.
if [ -n "${STUB_BUILD_LOG:-}" ]; then cat "${STUB_BUILD_LOG}" >&2; exit 1; fi
# A doorway solve that takes time: its test compile, cargo's Finished line, its test run.
case " $* " in
  *'filename=doorway/doorway-service/Dockerfile'*)
    sleep "${STUB_DOORWAY_COMPILE_S:-0}"
    [ -n "${STUB_DOORWAY_COMPILE_S:-}" ] && echo '#39 710.8     Finished `test` profile [unoptimized + debuginfo] target(s) in 11m 48s' >&2
    sleep "${STUB_DOORWAY_RUN_S:-0}" ;;
esac
for arg in "$@"; do
  case "${arg}" in
    --output|-o|--output=*) echo "quality check must not export an image" >&2; exit 98 ;;
  esac
done
STUB

cat > "${BIN}/nerdctl" <<'STUB'
#!/usr/bin/env bash
echo "unexpected nerdctl invocation: $*" >&2
exit 99
STUB
chmod +x "${BIN}/buildctl" "${BIN}/nerdctl"
export PATH="${BIN}:${PATH}"

STORAGE_CARGO_BUILD_JOBS="$(node -e '
const fs = require("node:fs");
const manifest = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
process.stdout.write(manifest.gate.projects["elohim-storage"].run.cargo.env.CARGO_BUILD_JOBS);
' "${REPO_ROOT}/elohim/holochain/build-manifest.json")"

cd "${REPO_ROOT}"
bash "${CI}/doorway-quality-gate.sh"
bash "${CI}/storage-quality-gate.sh"

grep -Fqx -- '--addr unix:///run/buildkit/buildkitd.sock debug workers' "${CALLS}"
grep -Fqx -- '--addr unix:///run/buildkit/buildkitd.sock build --frontend dockerfile.v0 --local context=. --local dockerfile=. --opt filename=doorway/doorway-service/Dockerfile --opt target=check --progress plain' "${CALLS}"
grep -Fqx -- "--addr unix:///run/buildkit/buildkitd.sock build --frontend dockerfile.v0 --local context=. --local dockerfile=. --opt filename=elohim/elohim-storage/Dockerfile --opt target=check --opt build-arg:CARGO_BUILD_JOBS=${STORAGE_CARGO_BUILD_JOBS} --progress plain" "${CALLS}"
[ "$(wc -l < "${CALLS}")" -eq 4 ] || { echo 'unexpected buildctl call count' >&2; exit 1; }

# The storage helper refuses a missing, zero or non-numeric cap before it asks BuildKit for anything.
for bad in missing 0 abc; do
  fixture="${T}/manifest-${bad}.json"
  node -e '
const fs = require("node:fs");
const [src, out, bad] = process.argv.slice(1);
const manifest = JSON.parse(fs.readFileSync(src, "utf8"));
const env = manifest.gate.projects["elohim-storage"].run.cargo.env;
if (bad === "missing") delete env.CARGO_BUILD_JOBS; else env.CARGO_BUILD_JOBS = bad;
fs.writeFileSync(out, JSON.stringify(manifest));
' "${REPO_ROOT}/elohim/holochain/build-manifest.json" "${fixture}" "${bad}"
  before="$(wc -l < "${CALLS}")"
  if STORAGE_BUILD_MANIFEST="${fixture}" bash "${CI}/storage-quality-gate.sh" 2> "${T}/refusal-${bad}.err"; then
    echo "storage helper accepted a ${bad} CARGO_BUILD_JOBS" >&2; exit 1
  fi
  grep -Fq 'CARGO_BUILD_JOBS must be a positive integer' "${T}/refusal-${bad}.err" \
    || { echo "storage helper refused a ${bad} cap without saying why" >&2; cat "${T}/refusal-${bad}.err" >&2; exit 1; }
  [ "$(wc -l < "${CALLS}")" -eq "${before}" ] || { echo "storage helper called buildctl with a ${bad} cap" >&2; exit 1; }
done

# The doorway helper leaves its solve marked done, in this build's directory, and the storage helper then starts without waiting.
[ -e "${SYNC}/doorway-check.done" ] && [ ! -e "${SYNC}/doorway-check.pid" ] \
  || { echo 'doorway helper did not mark its solve done in the build-keyed directory' >&2; ls -R "${QUALITY_GATE_SYNC_ROOT}" >&2; exit 1; }

# The doorway helper's exit marks the solve done before it removes its pid, so
# the storage helper never reads "no doorway check" in between.
ORDER_BIN="${T}/order-bin"; mkdir -p "${ORDER_BIN}"
export ORDER_LOG="${T}/order.log"
for tool in rm touch; do
  real="$(command -v "${tool}")"
  printf '#!/usr/bin/env bash\nprintf "%%s %%s\\n" %s "$*" >> "${ORDER_LOG}"\nexec %s "$@"\n' "${tool}" "${real}" > "${ORDER_BIN}/${tool}"
  chmod +x "${ORDER_BIN}/${tool}"
done
PATH="${ORDER_BIN}:${PATH}" bash "${CI}/doorway-quality-gate.sh" > /dev/null
done_at="$(grep -n "^touch .*/doorway-check.done" "${ORDER_LOG}" | tail -n 1 | cut -d: -f1)"
pid_gone_at="$(grep -n "^rm .*/doorway-check.pid" "${ORDER_LOG}" | tail -n 1 | cut -d: -f1)"
[ -n "${done_at}" ] && [ -n "${pid_gone_at}" ] && [ "${done_at}" -lt "${pid_gone_at}" ] \
  || { echo 'doorway helper removed its pid before marking its solve done' >&2; cat "${ORDER_LOG}" >&2; exit 1; }
unset ORDER_LOG

# While a doorway solve is compiling the storage helper waits; at its bound it starts beside it and says so.
rm -f "${SYNC}/doorway-check.done"
sleep 30 & holder=$!
echo "${holder}" > "${SYNC}/doorway-check.pid"
QUALITY_GATE_WAIT_S=2 bash "${CI}/storage-quality-gate.sh" > "${T}/wait-bound.out"
grep -Fq "waiting for the doorway check (pid ${holder})" "${T}/wait-bound.out" \
  || { echo 'storage helper did not say it was waiting' >&2; cat "${T}/wait-bound.out" >&2; exit 1; }
grep -Fq 'still compiling; starting beside it' "${T}/wait-bound.out" \
  || { echo 'storage helper did not say it started beside a compiling doorway check' >&2; exit 1; }
kill "${holder}" 2>/dev/null || true; wait "${holder}" 2>/dev/null || true
grep -Fq 'QUALITY_GATE_WAIT_S="${QUALITY_GATE_WAIT_S:-1500}"' "${CI}/storage-quality-gate.sh" \
  || { echo 'storage helper default bound is not the 1500 s its comment argues for' >&2; exit 1; }

# A doorway solve that finishes releases the storage helper before the bound.
sleep 30 & holder=$!
echo "${holder}" > "${SYNC}/doorway-check.pid"
( sleep 2; touch "${SYNC}/doorway-check.done"; rm -f "${SYNC}/doorway-check.pid" ) &
QUALITY_GATE_WAIT_S=60 bash "${CI}/storage-quality-gate.sh" > "${T}/wait-release.out"
grep -Eq 'started after waiting [0-9]+ s for the doorway check' "${T}/wait-release.out" \
  && ! grep -Fq 'starting beside it' "${T}/wait-release.out" \
  || { echo 'storage helper did not start when the doorway check finished' >&2; cat "${T}/wait-release.out" >&2; exit 1; }
kill "${holder}" 2>/dev/null || true; wait "${holder}" 2>/dev/null || true

# started_after <file>: the seconds the storage helper says it waited, or 0.
started_after() { sed -n 's/.*started after waiting \([0-9][0-9]*\) s for the doorway check.*/\1/p' "$1" | tail -n 1 | grep . || echo 0; }

# The storage helper starts when doorway's test compile ends (cargo's Finished
# line), not when doorway's whole solve, its test run included, ends.
BUILD_TAG='jenkins-test-build-compile' STUB_DOORWAY_COMPILE_S=2 STUB_DOORWAY_RUN_S=12 \
  bash "${CI}/doorway-quality-gate.sh" > "${T}/doorway-compile.out" 2>&1 & doorway=$!
sleep 1
BUILD_TAG='jenkins-test-build-compile' QUALITY_GATE_WAIT_S=60 bash "${CI}/storage-quality-gate.sh" > "${T}/compile-end.out"
waited="$(started_after "${T}/compile-end.out")"
grep -Fq 'the doorway check finished compiling' "${T}/compile-end.out" && [ "${waited}" -ge 1 ] && [ "${waited}" -le 10 ] \
  || { echo "storage helper did not start at doorway's compile end (waited ${waited} s)" >&2; cat "${T}/compile-end.out" >&2; exit 1; }
wait "${doorway}"
[ -e "${QUALITY_GATE_SYNC_ROOT}/jenkins-test-build-compile/doorway-check.compiled" ] \
  || { echo "doorway helper did not mark its compile end from cargo's Finished line" >&2; exit 1; }

# Another build's markers are never read: neither a done marker nor a live pid
# left under the root (where an unkeyed helper would look) or in another
# build's directory.
fresh_root() { rm -rf "${QUALITY_GATE_SYNC_ROOT}"; mkdir -p "${QUALITY_GATE_SYNC_ROOT}/jenkins-old-build"; }
fresh_root
touch "${QUALITY_GATE_SYNC_ROOT}/doorway-check.done" "${QUALITY_GATE_SYNC_ROOT}/jenkins-old-build/doorway-check.done"
BUILD_TAG='jenkins-test-build-c' STUB_DOORWAY_COMPILE_S=2 \
  bash -c 'sleep 3; exec bash "$1"' _ "${CI}/doorway-quality-gate.sh" > /dev/null 2>&1 & doorway=$!
BUILD_TAG='jenkins-test-build-c' QUALITY_GATE_START_GRACE_S=30 QUALITY_GATE_WAIT_S=60 \
  bash "${CI}/storage-quality-gate.sh" > "${T}/stale-done.out"
waited="$(started_after "${T}/stale-done.out")"
[ "${waited}" -ge 4 ] && grep -Fq 'the doorway check finished compiling' "${T}/stale-done.out" \
  || { echo "storage helper read another build's done marker (waited ${waited} s)" >&2; cat "${T}/stale-done.out" >&2; exit 1; }
wait "${doorway}" 2>/dev/null || true

fresh_root
sleep 60 & reused=$!
echo "${reused}" > "${QUALITY_GATE_SYNC_ROOT}/doorway-check.pid"
echo "${reused}" > "${QUALITY_GATE_SYNC_ROOT}/jenkins-old-build/doorway-check.pid"
BUILD_TAG='jenkins-test-build-d' QUALITY_GATE_START_GRACE_S=1 QUALITY_GATE_WAIT_S=20 \
  bash "${CI}/storage-quality-gate.sh" > "${T}/stale-pid.out"
waited="$(started_after "${T}/stale-pid.out")"
[ "${waited}" -le 3 ] && ! grep -Fq "pid ${reused}" "${T}/stale-pid.out" \
  || { echo "storage helper waited on another build's pid (waited ${waited} s)" >&2; cat "${T}/stale-pid.out" >&2; exit 1; }
kill "${reused}" 2>/dev/null || true; wait "${reused}" 2>/dev/null || true

# A doorway gate that announces itself after 10 s, inside the default 60 s grace, is still waited for.
fresh_root
BUILD_TAG='jenkins-test-build-e' STUB_DOORWAY_COMPILE_S=1 \
  bash -c 'sleep 12; exec bash "$1"' _ "${CI}/doorway-quality-gate.sh" > /dev/null 2>&1 & doorway=$!
BUILD_TAG='jenkins-test-build-e' bash "${CI}/storage-quality-gate.sh" > "${T}/grace.out"
waited="$(started_after "${T}/grace.out")"
[ "${waited}" -ge 12 ] && grep -Fq 'the doorway check finished compiling' "${T}/grace.out" \
  || { echo "storage helper gave up on a doorway check that announced itself at 12 s (waited ${waited} s)" >&2; cat "${T}/grace.out" >&2; exit 1; }
wait "${doorway}" 2>/dev/null || true
rm -rf "${QUALITY_GATE_SYNC_ROOT}"; mkdir -p "${SYNC}"; touch "${SYNC}/doorway-check.done"

# A failing storage solve is reported under a label that names storage and its
# step. The kind is read in order: a failing test first (even one that prints
# signal 9), then a compiler killed by signal 9, then a test binary killed while
# it ran, then a compile error.
step='#90 [check 39/39] RUN CARGO_INCREMENTAL=0 RUSTFLAGS='"'"'--cfg getrandom_backend="custom"'"'"' cargo test --lib'
err='#90 ERROR: process "/bin/sh -c CARGO_INCREMENTAL=0 RUSTFLAGS='"'"'--cfg getrandom_backend=\"custom\"'"'"' cargo test --lib" did not complete successfully: exit code: 101'
rustc_kill='#90 559.1   process didn'"'"'t exit successfully: `/usr/local/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc --crate-name elohim_storage --edition=2021 src/lib.rs --test -L dependency=/app/target/debug/deps` (signal: 9, SIGKILL: kill)'
{ echo "${step}"; echo '#90 559.0 error: could not compile `elohim-storage` (lib test)'; echo "${rustc_kill}"; echo "${err}"
  echo "${err#\#90 ERROR: }" | sed 's/^/error: failed to solve: /'; } > "${T}/oom.log"
{ echo "${step}"; echo '#90 700.1      Running unittests src/lib.rs (target/debug/deps/elohim_storage-1a2b3c4d5e6f7a8b)'
  echo '#90 790.3 ---- sync::tests::killed_child_is_reaped stdout ----'
  echo "#90 790.3 thread 'sync::tests::killed_child_is_reaped' panicked at src/sync.rs:41:5: child exited: (signal: 9, SIGKILL: kill)"
  echo '#90 812.4 test result: FAILED. 1834 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 92.10s'
  echo '#90 812.5 error: test failed, to rerun pass `--lib`'; echo "${err}"; } > "${T}/test-prints-signal.log"
{ echo "${step}"; echo '#90 700.1      Running unittests src/lib.rs (target/debug/deps/elohim_storage-1a2b3c4d5e6f7a8b)'
  echo '#90 760.0 error: test failed, to rerun pass `--lib`'; echo '#90 760.0 Caused by:'
  echo '#90 760.0   process didn'"'"'t exit successfully: `/app/target/debug/deps/elohim_storage-1a2b3c4d5e6f7a8b` (signal: 9, SIGKILL: kill)'
  echo "${err}"; } > "${T}/test-binary-killed.log"
{ echo "${step}"; echo '#90 812.4 test result: FAILED. 1834 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 92.10s'
  echo '#90 812.5 error: test failed, to rerun pass `--lib`'; echo "${err}"; } > "${T}/tests.log"
{ echo "${step}"; echo '#90 120.4 error[E0308]: mismatched types'; echo '#90 120.9 error: could not compile `elohim-storage` (lib test) due to 1 previous error'
  echo "${err}"; } > "${T}/compile-error.log"
prefix='Quality Gate: Storage FAILED in step "cargo test --lib" (exit 101): '
oom_label="${prefix}the elohim-storage compiler was killed by the OOM (signal 9), not a test failure"
for case in "oom|${oom_label}" \
            "test-prints-signal|${prefix}elohim-storage tests failed" \
            "test-binary-killed|${prefix}the elohim-storage test binary was killed by signal 9 while running, not a test failure" \
            "tests|${prefix}elohim-storage tests failed" \
            "compile-error|${prefix}elohim-storage did not compile"; do
  fixture="${case%%|*}"; want="${case#*|}"
  got="$(bash "${CI}/storage-quality-gate.sh" --classify "${T}/${fixture}.log")"
  [ "${got}" = "${want}" ] || { printf '%s log labelled\n  %s\nwanted\n  %s\n' "${fixture}" "${got}" "${want}" >&2; exit 1; }
done
# Through the helper itself: the solve's log is replayed and the label is its last line.
if STUB_BUILD_LOG="${T}/oom.log" bash "${CI}/storage-quality-gate.sh" > "${T}/oom.out" 2> "${T}/oom.err"; then
  echo 'storage helper passed a failing solve' >&2; exit 1
fi
[ "$(tail -n 1 "${T}/oom.err")" = "${oom_label}" ] \
  || { echo 'storage helper did not end a signal-9 solve with the OOM label' >&2; tail -n 3 "${T}/oom.err" >&2; exit 1; }
grep -Fq '(signal: 9, SIGKILL: kill)' "${T}/oom.out" \
  || { echo 'storage helper swallowed the BuildKit output' >&2; exit 1; }

echo 'ok - quality helpers solve check targets without exporting/loading images'
echo 'ok - the storage helper refuses a missing, zero or non-numeric cap before any build call'
echo 'ok - the doorway helper marks its solve done before removing its pid, in a directory keyed by the build'
echo 'ok - the storage helper waits for doorway to finish compiling, up to its 1500 s bound'
echo "ok - another build's done marker or reused pid is never read, and the grace outlasts 10 s"
echo 'ok - a failing storage solve names storage and its step, reading a test failure before a signal-9 compiler or test-binary kill'
