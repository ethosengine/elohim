#!/bin/sh
# Pre-native launchers cannot call device arrive: queue the shared bootstrap first.
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd) || exit 0
# Arrival's detached worker and the bootstrap can run cargo under the pinned toolchain. When that is
# not installed they refuse; opening a session never downloads one.
export RUSTUP_AUTO_INSTALL=0
# With no argument this is the SessionStart hook, unchanged: everything after the --full block.
# With --full, run by hand after a workspace start (and, once one restart has exercised it, by the
# devfile's postStart): the conditions a restart wipes, then arrival without opening a session;
# `epr device arrive` ends with the device status, whose lines name the cure for anything still
# degraded. Every step is idempotent, bounded with a forced kill, and fails open, and the block
# always exits 0, because a postStart command that fails or hangs stops the ones after it. It works
# offline: a step that needs the network says so and the rest go on. It writes no Claude session
# environment file. The block itself neither starts the peer daemon (serving is an operator act)
# nor calls the epr bootstrap worker (a background build that may need the network). What `epr`
# does is its own, exactly as for the hook below: `epr device arrive` may restart a running peer
# daemon onto the head (its status says so), and the launcher behind any `epr` call queues the
# bootstrap build when the device has no release head.
case ${1-} in
  ''|--full) ;;
  *) printf '%s\n' 'usage: device-arrive.sh [--full]' >&2; exit 2 ;;
esac
if [ "${1-}" = --full ]; then
  # An exported SHELLOPTS=errexit must not turn an expected non-zero step into an early exit.
  set +e
  say() { printf '%s\n' "[device] $*"; }
  # Each bound N sends TERM at N seconds and KILL 5 seconds later.
  bounded() { timeout -k 5 "$@"; }
  # $HOME is wiped by a restart, and with it git's trust of the checkout. Only a lookup that ran
  # and found no entry (git's exit 1) counts as missing; a lookup that timed out decides nothing.
  trust=$(bounded 10 git config --global --get-all safe.directory 2>/dev/null)
  case $? in
    0|1)
      if printf '%s\n' "$trust" | grep -Fxq '*'; then
        say 'ok git trust'
      elif bounded 10 git config --global --add safe.directory '*' 2>/dev/null; then
        say 'git trust restored (safe.directory *)'
      else
        say 'git trust NOT restored: git config --global --add safe.directory "*" failed'
      fi ;;
    *) say 'git trust NOT checked: reading the global safe.directory list failed or timed out' ;;
  esac
  # The step the devfile's setup-git runs. It works before pnpm install, and points core.hooksPath
  # at the main checkout's hooks: its .husky/_ (copying complete shims there when it lacks them),
  # or else its tracked .husky entrypoints.
  if (cd "$root" && bounded 30 node .husky/hooks-path.mjs) >/dev/null 2>&1; then
    say 'ok git hooks path'
  else
    say 'git hooks path NOT set: run "node .husky/hooks-path.mjs" from the checkout'
  fi
  # The device key and the caches live under XDG on the PVC. Read only: never unset or move them.
  for name in XDG_CONFIG_HOME XDG_CACHE_HOME; do
    value=$(printenv "$name")
    if [ -z "$value" ]; then
      say "$name is unset, so the device key or caches fall back to the wiped \$HOME (cure: the devfile's env)"
    elif ! bounded 5 test -d "$value"; then
      say "$name=$value is not a reachable directory (cure: the devfile's env and the PVC mount)"
    else
      say "ok $name=$value"
    fi
  done
  # Present already, or fetched; a fetch needs the network, and the bound lets an offline start go on.
  if bounded 120 bash "$root/genesis/agentic/bin/embed-model-provision" >/dev/null 2>&1; then
    say 'ok embed model'
  else
    say 'embed model NOT provisioned (no network, or chromadb missing): run "bash genesis/agentic/bin/embed-model-provision" when online'
  fi
  if bounded 60 bash "$root/genesis/agentic/bin/device-memory-sync" >/dev/null 2>&1; then
    say 'ok device memory'
  else
    say 'device memory NOT synced: run "bash genesis/agentic/bin/device-memory-sync"'
  fi
  # The hook's EPR_BIN check, for this run only.
  if [ "${EPR_BIN+x}" = x ]; then
    (unset GATE_LIVE_RUN; bounded 60 node "$root/genesis/orchestrator/gate-preflight.mjs" --epr-bin >/dev/null 2>&1)
    if [ $? -eq 3 ]; then
      say "EPR_BIN=$EPR_BIN is older than this device's head epr; ignored for this run. The shell that ran this still exports it: run \"unset EPR_BIN\" there."
      unset EPR_BIN
    fi
  fi
  if bounded 30 "${EPR_BIN:-epr}" bin status --tool epr --json >/dev/null 2>&1; then
    bounded 120 "${EPR_BIN:-epr}" device arrive
    case $? in
      0) ;;
      124|137) say 'arrive exceeded 120s and was stopped; run "epr device arrive" when the device is quieter.' ;;
      *) say 'arrive failed; run "epr device arrive" to see why.' ;;
    esac
  else
    say 'epr is not usable here yet: the next Claude session start queues its bootstrap, or run "node genesis/agentic/native-epr-bootstrap.mjs <checkout>" (it builds epr and may need the network)'
  fi
  exit 0
fi
if [ "${EPR_BIN+x}" = x ]; then
  # Exit 3 is the check's own refusal: EPR_BIN names a release this device's store ingested
  # before its head. A candidate build is exit 0 and stays set; any other failure (a crash, no
  # node) proves nothing about EPR_BIN, so it is left as it is.
  (unset GATE_LIVE_RUN; node "$root/genesis/orchestrator/gate-preflight.mjs" --epr-bin >/dev/null 2>&1)
  if [ $? -eq 3 ]; then
    old_epr_bin=$EPR_BIN
    unset EPR_BIN
    if [ -n "${CLAUDE_ENV_FILE:-}" ] && [ -w "$CLAUDE_ENV_FILE" ]; then
      printf '%s\n' 'unset EPR_BIN' >> "$CLAUDE_ENV_FILE" || true
    fi
    printf '%s\n' "[device] EPR_BIN=$old_epr_bin is older than this device's head epr; unset for this session. The terminal that started this session still exports it: run \"unset EPR_BIN\" there, or open a new terminal."
  fi
fi
if "${EPR_BIN:-epr}" bin status --tool epr --json >/dev/null 2>&1; then
  # Bounded below the harness's 30 s kill: arrival measured 14 s on a quiet device and 30 s under
  # a push gate's load (2026-11-24), where the harness killed it without a word. A bound of our own
  # fails open and says so.
  timeout 20 sh -c '"$0" device arrive && "$0" session open' "${EPR_BIN:-epr}"
  [ $? -eq 124 ] && printf '%s\n' '[device] arrive exceeded 20s and was stopped; run "epr device arrive && epr session open" when the device is quieter.'
  true
else
  node "$root/genesis/agentic/native-epr-bootstrap.mjs" "$root" || true
fi
