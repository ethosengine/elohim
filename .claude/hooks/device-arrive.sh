#!/bin/sh
# Device arrival. With no argument, the SessionStart hook: check EPR_BIN, then arrive and open this
# session, bounded below the harness's 30 s kill.
# With --full, run by hand after a workspace start (and, once one restart has exercised it, by the
# devfile's postStart): first the conditions a restart wipes, each idempotent and fail-open, then
# the same arrival without opening a session; `epr device arrive` ends with the device status, whose
# lines name the cure for anything still degraded. It works offline: a step that needs the network says so and the rest
# go on. It never starts the peer daemon (serving this device is an operator act, never arrival).
# Pre-native launchers cannot call device arrive: queue the shared bootstrap first.
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd) || exit 0
mode=${1:-hook}
case $mode in
  hook|--full) ;;
  *) printf '%s\n' 'usage: device-arrive.sh [--full]' >&2; exit 2 ;;
esac
say() { printf '%s\n' "[device] $*"; }

if [ "$mode" = --full ]; then
  # $HOME is wiped by a restart, and with it git's trust of the checkout.
  if git config --global --get-all safe.directory 2>/dev/null | grep -Fxq '*'; then
    say 'ok git trust'
  elif git config --global --add safe.directory '*' 2>/dev/null; then
    say 'git trust restored (safe.directory *)'
  else
    say 'git trust NOT restored: git config --global --add safe.directory "*" failed'
  fi
  # Works before pnpm install, when Husky's generated shims are absent.
  if (cd "$root" && node .husky/hooks-path.mjs) >/dev/null 2>&1; then
    say 'ok git hooks path'
  else
    say 'git hooks path NOT set: run "node .husky/hooks-path.mjs" from the checkout'
  fi
  # The device key and the caches live under XDG on the PVC. Never unset or move them here.
  for name in XDG_CONFIG_HOME XDG_CACHE_HOME; do
    eval "value=\${$name:-}"
    if [ -z "$value" ]; then
      say "$name is unset, so the device key or caches fall back to the wiped \$HOME (cure: the devfile's env)"
    elif [ ! -d "$value" ]; then
      say "$name=$value does not exist (cure: the devfile's env and the PVC mount)"
    else
      say "ok $name=$value"
    fi
  done
  # Present already, or fetched; a fetch needs the network, and is bounded so an offline start goes on.
  if timeout 120 bash "$root/genesis/agentic/bin/embed-model-provision" >/dev/null 2>&1; then
    say 'ok embed model'
  else
    say 'embed model NOT provisioned (no network, or chromadb missing): run "bash genesis/agentic/bin/embed-model-provision" when online'
  fi
  if timeout 60 bash "$root/genesis/agentic/bin/device-memory-sync" >/dev/null 2>&1; then
    say 'ok device memory'
  else
    say 'device memory NOT synced: run "bash genesis/agentic/bin/device-memory-sync"'
  fi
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
  if [ "$mode" = --full ]; then
    # No harness kill here, but a bound all the same: arrival is never allowed to hang a start.
    timeout 120 "${EPR_BIN:-epr}" device arrive
    [ $? -eq 124 ] && say 'arrive exceeded 120s and was stopped; run "epr device arrive" when the device is quieter.'
  else
    # Bounded below the harness's 30 s kill: arrival measured 14 s on a quiet device and 30 s under
    # a push gate's load (2026-11-24), where the harness killed it without a word. A bound of our own
    # fails open and says so.
    timeout 20 sh -c '"$0" device arrive && "$0" session open' "${EPR_BIN:-epr}"
    [ $? -eq 124 ] && printf '%s\n' '[device] arrive exceeded 20s and was stopped; run "epr device arrive && epr session open" when the device is quieter.'
  fi
  true
else
  node "$root/genesis/agentic/native-epr-bootstrap.mjs" "$root" || true
fi
exit 0
