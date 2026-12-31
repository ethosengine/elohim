#!/usr/bin/env sh
# Serve the static Storybook bundle and run @storybook/test-runner against
# every indexed story. Shared by .husky/pre-push (elohim-storybook gate) and
# app/elohim-library/Jenkinsfile.
#
# Preconditions:
#   - cwd is app/elohim-library/
#   - dist/storybook/ exists (run build-storybook first)
#   - playwright-core's chromium browser is installed (run
#     `pnpm exec playwright install chromium` once; idempotent)
#
# Exit codes: 0 pass, 2 missing dist, 3 port taken or server did not come up, otherwise
# the first failing shard's exit code is propagated.

set -e

PORT="${STORYBOOK_TEST_PORT:-6006}"
WAIT_BUDGET="${STORYBOOK_WAIT_SECONDS:-30}"

if [ ! -f dist/storybook/index.json ]; then
  echo "[test-storybook-ci] dist/storybook/index.json not found — run build-storybook first" >&2
  exit 2
fi

# Ensure playwright's bundled browser is on disk. No-op if already present.
pnpm exec playwright install chromium >/dev/null 2>&1 || true

SERVER_LOG=$(mktemp)
SERVER_PID=""
cleanup() {
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -f "$SERVER_LOG"
}
trap cleanup EXIT INT TERM

# A server left on this port would answer for ours, with its own stories.
if curl -fsS "http://localhost:$PORT/index.json" >/dev/null 2>&1; then
  echo "[test-storybook-ci] something already serves :$PORT; stop it, or set STORYBOOK_TEST_PORT" >&2
  exit 3
fi

echo "[test-storybook-ci] serving dist/storybook on :$PORT"
# Not through pnpm: cleanup would stop pnpm and leave the server running.
node_modules/.bin/http-server dist/storybook -p "$PORT" --silent >"$SERVER_LOG" 2>&1 &
SERVER_PID=$!

i=0
while [ "$i" -lt "$WAIT_BUDGET" ]; do
  if curl -fsS "http://localhost:$PORT/index.json" >/dev/null 2>&1; then
    break
  fi
  i=$((i + 1))
  sleep 1
done

if [ "$i" -ge "$WAIT_BUDGET" ]; then
  echo "[test-storybook-ci] server failed to come up on :$PORT within ${WAIT_BUDGET}s" >&2
  echo "--- http-server log ---" >&2
  cat "$SERVER_LOG" >&2
  exit 3
fi

# Every story runs, in SHARDS separate processes one after another, so each
# starts with fresh memory: CI's playwright container is killed at 3 GB, and
# one process over all the stories peaks near 3.7 GB, three near 2.2 GB (measured
# 2026-12-31). A red shard does not hide the ones after it.
SHARDS="${STORYBOOK_TEST_SHARDS:-3}"
case "$SHARDS" in
  '' | *[!0-9]* | 0*)
    echo "[test-storybook-ci] STORYBOOK_TEST_SHARDS must be a whole number from 1, got '$SHARDS'" >&2
    exit 2
    ;;
esac

status=0
n=1
while [ "$n" -le "$SHARDS" ]; do
  echo "[test-storybook-ci] running @storybook/test-runner, shard $n/$SHARDS"
  rc=0
  pnpm exec test-storybook \
    --url "http://localhost:$PORT" \
    --maxWorkers 2 \
    --shard "$n/$SHARDS" \
    --testTimeout 30000 || rc=$?
  if [ "$rc" -ne 0 ]; then
    echo "[test-storybook-ci] shard $n/$SHARDS failed (exit $rc)" >&2
    [ "$status" -ne 0 ] || status=$rc
  fi
  n=$((n + 1))
done
exit "$status"
