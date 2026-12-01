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
# The two helpers meet through this directory on the CI builder; keep the
# test's markers out of the builder's real one (this test runs there first).
export QUALITY_GATE_SYNC_DIR="${T}/sync"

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

# The doorway helper leaves its solve marked done, and the storage helper then starts without waiting.
[ -e "${QUALITY_GATE_SYNC_DIR}/doorway-check.done" ] && [ ! -e "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid" ] \
  || { echo 'doorway helper did not mark its solve done' >&2; exit 1; }

# While a doorway solve is running the storage helper waits; at its bound it starts beside it and says so.
rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.done"
sleep 30 & holder=$!
echo "${holder}" > "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"
QUALITY_GATE_WAIT_S=2 bash "${CI}/storage-quality-gate.sh" > "${T}/wait-bound.out"
grep -Fq "waiting for the doorway check (pid ${holder})" "${T}/wait-bound.out" \
  || { echo 'storage helper did not say it was waiting' >&2; cat "${T}/wait-bound.out" >&2; exit 1; }
grep -Fq 'still running; starting beside it' "${T}/wait-bound.out" \
  || { echo 'storage helper did not say it started beside a running doorway check' >&2; exit 1; }
kill "${holder}" 2>/dev/null || true; wait "${holder}" 2>/dev/null || true

# A doorway solve that finishes releases the storage helper before the bound.
sleep 30 & holder=$!
echo "${holder}" > "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"
( sleep 2; rm -f "${QUALITY_GATE_SYNC_DIR}/doorway-check.pid"; touch "${QUALITY_GATE_SYNC_DIR}/doorway-check.done" ) &
QUALITY_GATE_WAIT_S=60 bash "${CI}/storage-quality-gate.sh" > "${T}/wait-release.out"
grep -Eq 'started after waiting [0-9]+ s for the doorway check' "${T}/wait-release.out" \
  && ! grep -Fq 'starting beside it' "${T}/wait-release.out" \
  || { echo 'storage helper did not start when the doorway check finished' >&2; cat "${T}/wait-release.out" >&2; exit 1; }
kill "${holder}" 2>/dev/null || true; wait "${holder}" 2>/dev/null || true

# A failing storage solve is reported under a label that names storage and its step,
# and a compiler killed by signal 9 is told apart from a failing test.
cat > "${T}/oom.log" <<'LOG'
#90 [check 39/39] RUN CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend="custom"' cargo test --lib
#90 559.0 error: could not compile `elohim-storage` (lib test)
#90 559.1   process didn't exit successfully: `/usr/local/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin/rustc --crate-name elohim_storage --edition=2021 src/lib.rs --test` (signal: 9, SIGKILL: kill)
#90 ERROR: process "/bin/sh -c CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend=\"custom\"' cargo test --lib" did not complete successfully: exit code: 101
error: failed to solve: process "/bin/sh -c CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend=\"custom\"' cargo test --lib" did not complete successfully: exit code: 101
LOG
cat > "${T}/tests.log" <<'LOG'
#90 [check 39/39] RUN CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend="custom"' cargo test --lib
#90 812.4 test result: FAILED. 1834 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 92.10s
#90 812.5 error: test failed, to rerun pass `--lib`
#90 ERROR: process "/bin/sh -c CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend=\"custom\"' cargo test --lib" did not complete successfully: exit code: 101
LOG
oom_label='Quality Gate: Storage FAILED in step "cargo test --lib" (exit 101): the elohim-storage compiler was killed by the OOM (signal 9), not a test failure'
[ "$(bash "${CI}/storage-quality-gate.sh" --classify "${T}/oom.log")" = "${oom_label}" ] \
  || { echo 'signal-9 log not labelled as a storage OOM kill' >&2; bash "${CI}/storage-quality-gate.sh" --classify "${T}/oom.log" >&2; exit 1; }
[ "$(bash "${CI}/storage-quality-gate.sh" --classify "${T}/tests.log")" = 'Quality Gate: Storage FAILED in step "cargo test --lib" (exit 101): elohim-storage tests failed' ] \
  || { echo 'failing-test log not labelled as a storage test failure' >&2; bash "${CI}/storage-quality-gate.sh" --classify "${T}/tests.log" >&2; exit 1; }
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
echo 'ok - the storage helper waits for a running doorway check, up to its bound'
echo 'ok - a failing storage solve names storage, its step, and a signal-9 kill apart from a test failure'
