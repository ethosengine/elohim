#!/usr/bin/env bash
# fleet-coordswap-dispatch.sh — CI leg of the rung-1 coordinator hot-swap
# vehicle (backlog upgrade-propagation-p2p-design-arc).
#
# Called by the DNA pipeline after elohim.happ is packed and has passed
# integration: derives the target fleet's storage peers from
# genesis/orchestrator/data/deployments.json and runs the rolling driver
# (scripts/ci/fleet-coordswap.sh --apply) against them.
#
# SAFE BY CONSTRUCTION, WARN-ONLY BY POLICY:
#   - The storage endpoint refuses bundles from a different DNA lineage
#     per role (integrity changes are NEVER hot-swapped) and no-ops when
#     there is no coordinator drift — so running this on every DNA build
#     is idempotent: coordinator-only diffs sweep the fleet in minutes,
#     everything else reports and changes nothing.
#   - This wrapper ALWAYS exits 0. A failed rollout prints a loud
#     "COORDSWAP:" summary for the build log; it must not fail the DNA
#     build while the vehicle earns trust. Peers still on a pre-endpoint
#     storage binary answer 404 and read as failed-apply — expected until
#     the edge roll that delivers the endpoint.
#   - Kill-switch: COORDSWAP_ENABLE=false (or 0) skips entirely.
#
# TRAJECTORY (do not extend this scaffold): the k8s-shaped parts of this
# vehicle are ONLY the initiator (CI push) and the roster (service DNS from
# deployments.json). The durable, protocol-shaped machinery is server-side:
# each peer applies coordinators to ITS OWN conductor via its own storage
# runtime (lineage guard, drift check, verify). Rung 5 of the arc replaces
# this push with delivery THROUGH the p2p network: the bundle travels the
# storage plane as elected content and each peer pulls/verifies/adopts at
# its own pace. Peer-selection or ordering intelligence must NOT accrete
# here — that behavior belongs to the adoption election, not this script.
#
# Usage: fleet-coordswap-dispatch.sh <path/to/elohim.happ> <target-env>
#   env DEPLOYMENTS_JSON overrides the humans source (for local testing).
set -uo pipefail

HAPP="${1:?usage: fleet-coordswap-dispatch.sh <happ> <target-env>}"
TARGET_ENV="${2:?usage: fleet-coordswap-dispatch.sh <happ> <target-env>}"
DEPLOYMENTS_JSON="${DEPLOYMENTS_JSON:-genesis/orchestrator/data/deployments.json}"
DRIVER="$(dirname "$0")/fleet-coordswap.sh"

# Optional verdict record for the hApp roll key (scripts/ci/happ-roll-key.sh):
# COORDSWAP_RESULT_FILE receives "<SUCCESS|NO-CELL|DEFERRED|UNHEALED|INCOMPLETE> sha256:<bundle>"
# only when the driver actually ran. Truncated FIRST, so every skip path —
# and a stale file from an earlier build in a reused workspace — reads as
# "hot-swap not run" (conductors then roll on any bundle byte change).
RESULT_FILE="${COORDSWAP_RESULT_FILE:-}"
[ -z "$RESULT_FILE" ] || : > "$RESULT_FILE"

case "${COORDSWAP_ENABLE:-true}" in
  false|0|no) echo "COORDSWAP: skipped (COORDSWAP_ENABLE=${COORDSWAP_ENABLE})"; exit 0 ;;
esac

if [ ! -s "$HAPP" ]; then
  echo "COORDSWAP: SKIP — happ bundle missing or empty: $HAPP"
  exit 0
fi
if [ ! -r "$DEPLOYMENTS_JSON" ]; then
  echo "COORDSWAP: SKIP — deployments source not readable: $DEPLOYMENTS_JSON"
  exit 0
fi

# Peer derivation mirrors the edge Jenkinsfile's resolveHumanAssignments +
# computeStorageUrls: resourcePrefix = elohim-<name>-<env>, namespace =
# elohim-<env>, storage HTTP on :8090. Suspended humans are the roster's
# source of truth (scope-reconcile) — never target them.
#
# Layered derivation (2026-08-31: the DNA builder container has NO jq —
# first fleet contact hit `jq: command not found` and skipped): an explicit
# COORDSWAP_PEERS env wins (the Jenkins stage derives the roster natively
# with readJSON and passes it), else jq, else python3, else a loud skip.
if [ -n "${COORDSWAP_PEERS:-}" ]; then
  PEERS="$COORDSWAP_PEERS"
elif command -v jq >/dev/null 2>&1; then
  PEERS="$(jq -r --arg env "$TARGET_ENV" '
    .humans[]
    | select((.suspended // false) | not)
    | "\(.name)=http://elohim-\(.name)-\($env).elohim-\($env).svc.cluster.local:8090"
  ' "$DEPLOYMENTS_JSON" | paste -sd, -)"
elif command -v python3 >/dev/null 2>&1; then
  PEERS="$(python3 - "$DEPLOYMENTS_JSON" "$TARGET_ENV" <<'PYDERIVE'
import json, sys
data = json.load(open(sys.argv[1])); env = sys.argv[2]
print(",".join(
    f"{h['name']}=http://elohim-{h['name']}-{env}.elohim-{env}.svc.cluster.local:8090"
    for h in data["humans"] if not h.get("suspended")))
PYDERIVE
)"
else
  echo "COORDSWAP: SKIP — no COORDSWAP_PEERS env and neither jq nor python3 available to derive the roster"
  exit 0
fi

if [ -z "$PEERS" ]; then
  echo "COORDSWAP: SKIP — no active peers derived for env '$TARGET_ENV'"
  exit 0
fi

echo "COORDSWAP: rolling coordinator hot-swap → env=$TARGET_ENV"
echo "COORDSWAP: peers: $PEERS"

rc=0
# --all-apps: a hosted person's app is one more installed app on the peer's
# conductor, and the per-app sweep never reached it. Timeout from the household
# measurement (2026-10-04): 20 apps / 20 swapped roles in 14.4s against a 5s dry
# run, about 0.5s per swapped role; 600s covers 50 apps x 5 roles several times.
bash "$DRIVER" --happ "$HAPP" --peers "$PEERS" --apply --all-apps --timeout 600 || rc=$?

if [ "$rc" -eq 0 ]; then
  verdict=SUCCESS
  echo "COORDSWAP: SUCCESS — fleet coordinators in sync with this build's bundle"
elif [ "$rc" -eq 4 ]; then
  verdict=DEFERRED
  echo "COORDSWAP: DEFERRED — one or more peers refused the connection (an edge roll is likely in flight); nothing applied on those peers, re-run after the roll."
elif [ "$rc" -eq 5 ]; then
  verdict=UNHEALED
  echo "COORDSWAP: UNHEALED — every reachable peer took this bundle on its own app, but one or more hosted apps could not be swapped; they are named on their peer's row above."
elif [ "$rc" -eq 6 ]; then
  verdict=NO-CELL
  echo "COORDSWAP: NO-CELL — every peer took this bundle; the only roles left are hosted ones their conductor holds no cell for, named on their peer's row above. A restart would not update them, so they do not ask for one."
else
  verdict=INCOMPLETE
  echo "COORDSWAP: INCOMPLETE (driver rc=$rc) — see the rollout table above."
  echo "COORDSWAP: warn-only by policy; the DNA build is NOT failed by this."
fi
if [ -n "$RESULT_FILE" ]; then
  printf '%s sha256:%s\n' "$verdict" "$(sha256sum "$HAPP" | awk '{print $1}')" > "$RESULT_FILE" || true
fi
exit 0
