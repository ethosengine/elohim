#!/usr/bin/env bash
# fleet-coordswap.sh — rolling coordinator-zome hot-swap driver ("rung 1" of
# the upgrade-velocity program, backlog upgrade-propagation-p2p-design-arc).
#
# WHY THIS EXISTS
#   A DNA change whose diff is coordinator-zome-only never moves the DNA
#   hash, so it can be pushed to a running conductor via
#   happ_manager::sync_coordinators's update_coordinators hot-swap — no
#   restart, no re-key, no DHT churn (see root CLAUDE.md "DNA changes don't
#   redeploy by default"). This script is the FLEET-LEVEL vehicle for that:
#   it fans the hot-swap across a list of storage peers ONE AT A TIME
#   (rolling semantics, like `kubectl rollout`), verifying each peer before
#   moving to the next, so a bad bundle or a wedged peer stops the rollout
#   instead of racing every peer at once.
#
# THE SERVER CONTRACT (elohim-storage admin route, implemented in parallel —
# this script codes to the contract, not to any particular server revision):
#
#   POST {peer_base_url}/admin/coordinators/sync?apply=true|false&app_id={app_id}
#     Body: raw .happ bundle bytes, Content-Type: application/octet-stream.
#     apply=false (default) -> dry run: reports coordinator-zome drift
#       between the bundle and what the peer's conductor is running;
#       changes nothing.
#     apply=true -> performs the update_coordinators hot-swap. The server
#       returns 403 if its ALLOW_COORDINATOR_UPDATE env is not enabled on
#       that peer, 503 if no conductor is attached.
#     200 response body (camelCase JSON):
#       {
#         "appId": "elohim",
#         "apply": true,
#         "driftedCount": 1,
#         "appliedCount": 1,
#         "roles": [
#           {
#             "role": "lamad",
#             "drifted": true,
#             "applied": true,
#             "installedCoordinators": {"content_store": "<hash>"},
#             "bundledCoordinators": {"content_store": "<hash>"},
#             "error": null
#           }
#         ]
#       }
#
# USAGE
#   fleet-coordswap.sh --happ <path.happ> --peers <peer-list> [--apply]
#                       [--app-id elohim] [--timeout 120] [--json]
#
#   --peers is a comma-separated list of base URLs. Each entry may be
#   `name=url` (the name is used in output) or a bare URL (a short name is
#   derived from it).
#
# EXAMPLES
#   # Local mesh, status sweep (dry-run every peer, no changes):
#   scripts/ci/fleet-coordswap.sh --happ ./elohim.happ \
#     --peers matthew=http://localhost:8090,adam=http://localhost:8091,eve=http://localhost:8092
#
#   # Local mesh, apply the rollout:
#   scripts/ci/fleet-coordswap.sh --happ ./elohim.happ --apply \
#     --peers matthew=http://localhost:8090,adam=http://localhost:8091,eve=http://localhost:8092
#
#   # In-cluster (Jenkins), service URLs, JSON output for a downstream step:
#   scripts/ci/fleet-coordswap.sh --happ ./elohim.happ --apply --json \
#     --peers matthew=http://elohim-matthew-alpha.elohim-alpha.svc.cluster.local:8090,adam=http://elohim-adam-alpha.elohim-alpha.svc.cluster.local:8090
#
# --apply requires ALLOW_COORDINATOR_UPDATE=true to be set on every target
# storage node ahead of time (see root CLAUDE.md "DNA changes don't redeploy
# by default"). A peer without it returns 403 and STOPS the rollout there.
#
# MODES
#   status sweep (default, no --apply): dry-runs every peer and prints a
#     per-peer drift table. Exit 0 if every peer answered (even if drift
#     exists — drift is information in status mode, not failure). Exit 2 if
#     any peer was unreachable or returned an error.
#   rolling apply (--apply): for each peer IN ORDER —
#     1. dry-run; if driftedCount == 0, mark up-to-date, move on;
#     2. otherwise POST apply=true;
#     3. re-dry-run to confirm driftedCount == 0 (the per-peer verification);
#        a peer that took the bundle and then does not answer is waited for;
#     4. only then continue to the next peer.
#     The first peer that fails (HTTP/network error, apply error, remaining
#     drift after apply, 403/503) STOPS the rollout immediately. Exit 1,
#     reporting which peers were updated and which were not reached.
#
# EXIT CODES
#   0  status sweep: every peer reachable (drift may still exist)
#      apply:        every peer updated or already current
#   1  apply: rollout stopped partway (a peer failed)
#   2  status sweep: at least one peer unreachable/errored
#   4  apply: one or more peers refused the connection and were deferred
#   5  apply (--all-apps): every reachable peer took the bundle on its own
#      app, but a hosted app on some peer could not be swapped
#   6  apply (--all-apps): every peer took the bundle, and the only roles left
#      are hosted ones the conductor holds no cell for (see is_no_cell_error)
#   64 usage error (bad/missing args)
#
# Implementation notes: bash + curl + (jq OR python3). No heredocs feeding remote
# shells, no eval. curl responses are split into body/http_code via a
# trailing `\n%{http_code}` marker so a non-2xx response is always handled
# as structured error data, never a silent script death.
set -euo pipefail

SCRIPT_NAME="$(basename "$0")"

usage() {
  cat >&2 <<EOF
Usage: ${SCRIPT_NAME} --happ <path.happ> --peers <peer-list> [--apply] [--app-id elohim | --all-apps] [--timeout 120] [--json]

  --happ PATH        path to the .happ bundle to sync (required)
  --peers LIST       comma-separated peer list: name=url or url (required)
  --apply            perform the hot-swap (default: dry-run status sweep only)
  --app-id ID        app_id query param (default: elohim)
  --all-apps         sweep EVERY app on each peer's conductor that is on the
                      bundle's DNA lineage (one app per hosted person), not
                      only the peer's own app
  --timeout SECS     per-request curl timeout in seconds (default: 120)
  --json             emit the collected per-peer reports as one JSON array
                      on stdout, suppressing the human-readable table

See the top-of-file comment block for the server contract and examples.
EOF
  exit 64
}

HAPP_PATH=""
PEERS_RAW=""
APPLY=0
APP_ID="elohim"
ALL_APPS=0
TIMEOUT=120
JSON_OUT=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --happ)
      [ "$#" -ge 2 ] || usage
      HAPP_PATH="$2"
      shift 2
      ;;
    --peers)
      [ "$#" -ge 2 ] || usage
      PEERS_RAW="$2"
      shift 2
      ;;
    --all-apps)
      ALL_APPS=1
      shift
      ;;
    --apply)
      APPLY=1
      shift
      ;;
    --app-id)
      [ "$#" -ge 2 ] || usage
      APP_ID="$2"
      shift 2
      ;;
    --timeout)
      [ "$#" -ge 2 ] || usage
      TIMEOUT="$2"
      shift 2
      ;;
    --json)
      JSON_OUT=1
      shift
      ;;
    -h|--help)
      usage
      ;;
    *)
      echo "${SCRIPT_NAME}: unknown argument: $1" >&2
      usage
      ;;
  esac
done

[ -n "${HAPP_PATH}" ] || { echo "${SCRIPT_NAME}: --happ is required" >&2; usage; }
[ -n "${PEERS_RAW}" ] || { echo "${SCRIPT_NAME}: --peers is required" >&2; usage; }

command -v curl >/dev/null 2>&1 || { echo "${SCRIPT_NAME}: curl is required" >&2; exit 64; }
# JSON engine: jq preferred, python3 fallback (2026-09-01: the DNA builder
# container ships no jq — first fleet dispatch died rc=64 on the old hard
# requirement — so the driver degrades to python3).
JSON_ENGINE=""
if command -v jq >/dev/null 2>&1; then
  JSON_ENGINE="jq"
elif command -v python3 >/dev/null 2>&1; then
  JSON_ENGINE="python3"
else
  echo "${SCRIPT_NAME}: no JSON engine (need jq or python3)" >&2
  exit 64
fi

# json_field <json> <field> <default> — top-level field as text.
json_field() {
  if [ "${JSON_ENGINE}" = "jq" ]; then
    printf '%s' "$1" | jq -r ".${2} // \"${3}\"" 2>/dev/null || printf '%s' "$3"
  else
    python3 -c 'import json, sys
try:
    v = json.loads(sys.argv[1]).get(sys.argv[2])
except Exception:
    v = None
sys.stdout.write(sys.argv[3] if v is None else str(v))' "$1" "$2" "$3" 2>/dev/null || printf '%s' "$3"
  fi
}

# json_is_valid <json> — exit 0 iff parseable JSON.
json_is_valid() {
  if [ "${JSON_ENGINE}" = "jq" ]; then
    printf '%s' "$1" | jq -e . >/dev/null 2>&1
  else
    python3 -c 'import json,sys; json.loads(sys.argv[1])' "$1" >/dev/null 2>&1
  fi
}

# json_obj <k> <v> [<k> <v> ...] — compact JSON object of string values.
json_obj() {
  if [ "${JSON_ENGINE}" = "jq" ]; then
    local args=() k v
    while [ "$#" -ge 2 ]; do k="$1"; v="$2"; shift 2; args+=(--arg "${k}" "${v}"); done
    jq -nc "${args[@]}" '$ARGS.named'
  else
    python3 -c 'import json, sys
a = sys.argv[1:]
print(json.dumps(dict(zip(a[0::2], a[1::2])), separators=(",", ":")))' "$@"
  fi
}

# json_slurp — stdin lines of JSON objects -> one JSON array.
json_slurp() {
  if [ "${JSON_ENGINE}" = "jq" ]; then
    jq -s '.'
  else
    python3 -c 'import json, sys
print(json.dumps([json.loads(l) for l in sys.stdin if l.strip()], indent=1))'
  fi
}

[ -f "${HAPP_PATH}" ] || { echo "${SCRIPT_NAME}: happ file not found: ${HAPP_PATH}" >&2; exit 64; }
[ -s "${HAPP_PATH}" ] || { echo "${SCRIPT_NAME}: happ file is empty: ${HAPP_PATH}" >&2; exit 64; }

case "${TIMEOUT}" in
  ''|*[!0-9]*) echo "${SCRIPT_NAME}: --timeout must be a positive integer" >&2; exit 64 ;;
esac

# ---------------------------------------------------------------------------
# Peer list parsing: "name=url,name=url" or bare "url,url" (name derived).
# Populates two parallel arrays: PEER_NAMES, PEER_URLS.
# ---------------------------------------------------------------------------

derive_name() {
  # Strip scheme, strip trailing slash, take the host[:port] portion, and
  # sanitize into a short token safe for table columns.
  local url="$1" stripped
  stripped="${url#*://}"
  stripped="${stripped%%/*}"
  printf '%s' "${stripped}"
}

PEER_NAMES=()
PEER_URLS=()

IFS=',' read -r -a _peer_entries <<< "${PEERS_RAW}"
for entry in "${_peer_entries[@]}"; do
  entry="$(printf '%s' "${entry}" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
  [ -n "${entry}" ] || continue
  if [[ "${entry}" == *"="* ]]; then
    name="${entry%%=*}"
    url="${entry#*=}"
  else
    name="$(derive_name "${entry}")"
    url="${entry}"
  fi
  url="${url%/}"
  [ -n "${url}" ] || { echo "${SCRIPT_NAME}: empty URL in peer entry: ${entry}" >&2; exit 64; }
  PEER_NAMES+=("${name}")
  PEER_URLS+=("${url}")
done

[ "${#PEER_URLS[@]}" -gt 0 ] || { echo "${SCRIPT_NAME}: --peers produced no entries" >&2; exit 64; }

# ---------------------------------------------------------------------------
# HTTP helper: POST the happ bundle to one peer's sync endpoint.
#
# Writes the parsed HTTP status code to stdout on line 1 and the response
# body (or a synthetic error JSON on connection failure) on the remaining
# lines. Never `exit`s and never relies on `set -e` propagating through a
# failed curl — a network failure is data, not a script fault.
# ---------------------------------------------------------------------------
post_sync() {
  local base_url="$1" apply_flag="$2" raw http_code body curl_status
  local url="${base_url}/admin/coordinators/sync?apply=${apply_flag}&app_id=${APP_ID}"
  # A hosted person's app is one more installed app on the peer's conductor;
  # the per-app sweep never reaches it. A peer too old to know `all_apps`
  # ignores it and answers for its own app (no pendingCount in the body).
  [ "${ALL_APPS}" -eq 0 ] || url="${base_url}/admin/coordinators/sync?apply=${apply_flag}&all_apps=true"

  # stderr is captured to its own temp file rather than merged with stdout
  # (2>&1): curl's `-w` trailer writes to stdout even on a connection
  # failure (e.g. a bare "000" for an unreached host), and merging streams
  # would let that leak into the human-readable error text below.
  local stderr_file
  stderr_file="$(mktemp)"

  set +e
  raw="$(curl -sS -m "${TIMEOUT}" -w '\n%{http_code}' \
    -X POST \
    -H 'Content-Type: application/octet-stream' \
    --data-binary "@${HAPP_PATH}" \
    "${url}" 2>"${stderr_file}")"
  curl_status=$?
  set -e

  if [ "${curl_status}" -ne 0 ]; then
    local err_text
    err_text="$(tr '\n' ' ' < "${stderr_file}" | sed -e 's/[[:space:]]*$//')"
    rm -f "${stderr_file}"
    [ -n "${err_text}" ] || err_text="curl exit ${curl_status} (no diagnostic output)"
    printf '000\n'
    json_obj error "${err_text}"
    return 0
  fi
  rm -f "${stderr_file}"

  http_code="${raw##*$'\n'}"
  body="${raw%$'\n'*}"

  if [ -z "${http_code}" ] || [ "${http_code}" = "${raw}" ]; then
    printf '000\n'
    json_obj error "malformed curl response (no status code split)"
    return 0
  fi

  printf '%s\n' "${http_code}"
  if json_is_valid "${body}"; then
    printf '%s\n' "${body}"
  else
    json_obj error "non-JSON response body" rawBody "${body}"
  fi
}

# Runs post_sync and splits its two-part stdout into the globals
# LAST_HTTP_CODE / LAST_BODY.
LAST_HTTP_CODE=""
LAST_BODY=""
call_sync() {
  local base_url="$1" apply_flag="$2" out
  out="$(post_sync "${base_url}" "${apply_flag}")"
  # Split in the shell, not through `head`: a report larger than the pipe buffer
  # (eve, 2026-10-05: 50 unhealed roles) made `printf | head -n1` die of SIGPIPE
  # under pipefail and ended the roll with rc 141 before the last peer.
  LAST_HTTP_CODE="${out%%$'\n'*}"
  if [ "${out}" = "${LAST_HTTP_CODE}" ]; then LAST_BODY=""; else LAST_BODY="${out#*$'\n'}"; fi
}

# An all-apps report carries `pendingCount` — roles a hot-swap can still heal.
# Its `driftedCount` also counts hosted cells on another DNA lineage, which no
# coordinator release can reach and which must not hold a rollout open.
drifted_count() {
  local pending
  pending="$(json_field "$1" pendingCount "")"
  if [ -n "${pending}" ]; then printf '%s' "${pending}"; else json_field "$1" driftedCount "?"; fi
}
applied_count()  { json_field "$1" appliedCount "?"; }
err_message()    { json_field "$1" error ""; }

# role_errors <json> — compact, human-readable list of the failures that stop
# a rollout. The coordinator endpoint deliberately returns HTTP 200 after a
# partial per-role sweep, so transport success alone is not a safe apply
# precondition.
#
# An all-apps report names the peer's own app (`primaryAppId`). Only ITS
# errors stop the roll: the peer's own app is the canary for the bundle. An
# error on a hosted person's app (fleet 2026-10-04, DNA #1482: one hosted app
# on james whose five cells the conductor no longer held answered CellMissing
# and stopped the roll three peers short) is that app's condition, not the
# bundle's — hosted_errors reports it and the roll goes on. A report with no
# primaryAppId keeps every error blocking.
role_errors() { report_errors "$1" primary; }

# hosted_errors <json> — errors on apps other than the peer's own, one per
# line. Empty for a per-app report and for a report with no primaryAppId.
hosted_errors() { report_errors "$1" hosted; }

report_errors() {
  if [ "${JSON_ENGINE}" = "jq" ]; then
    printf '%s' "$1" | jq -r --arg which "$2" '
      if has("blockingErrors") then
        (.primaryAppId // "") as $own
        | if $own == "" then (if $which == "primary" then (.blockingErrors | join("; ")) else empty end)
          elif $which == "primary" then ([.blockingErrors[] | select(startswith($own + "/"))] | join("; "))
          else (.blockingErrors[] | select(startswith($own + "/") | not))
          end
      elif $which == "primary" then
        (.roles // [])
        | map(select(.error != null and .error != "") | "\(.role): \(.error)")
        | join("; ")
      else empty end
    ' 2>/dev/null || true
  else
    python3 -c 'import json, sys
try:
    doc = json.loads(sys.argv[1])
    which = sys.argv[2]
    if "blockingErrors" in doc:
        own = doc.get("primaryAppId") or ""
        errs = doc["blockingErrors"]
        mine = [e for e in errs if not own or e.startswith(own + "/")]
        if which == "primary":
            print("; ".join(mine))
        else:
            for e in errs:
                if e not in mine:
                    print(e)
        raise SystemExit(0)
    if which == "primary":
        roles = doc.get("roles", [])
        print("; ".join("{}: {}".format(r.get("role", "?"), r.get("error")) for r in roles if isinstance(r, dict) and r.get("error")))
except Exception:
    pass' "$1" "$2" 2>/dev/null || true
  fi
}

# True when the conductor itself answered that it holds no cell for the role. A
# conductor loads every ENABLED app before it opens its admin port, so this is
# the answer for an app that is installed and not enabled: no code of it runs,
# and a restart loads enabled apps only. Alpha's adam gave it for the same nine
# roles before and after two restarts (2026-12-31 to 2027-01-01).
is_no_cell_error() {
  case "$1" in
    */*": update_coordinators failed: "*"CellMissing(CellId("*) return 0 ;;
    *) return 1 ;;
  esac
}

# ---------------------------------------------------------------------------
# Per-peer report accumulator (for the final table and --json output).
# Each report is one compact JSON object appended to REPORTS[].
# ---------------------------------------------------------------------------
REPORTS=()

add_report() {
  local name="$1" url="$2" verdict="$3" http_code="$4" drifted="$5" applied="$6" note="$7"
  REPORTS+=("$(json_obj peer "${name}" url "${url}" verdict "${verdict}" \
    httpCode "${http_code}" driftedRoles "${drifted}" appliedRoles "${applied}" \
    note "${note}")")
}

print_human_line() {
  local name="$1" drifted="$2" applied="$3" verdict="$4"
  printf '  %-16s drifted=%-4s applied=%-4s %s\n' "${name}" "${drifted}" "${applied}" "${verdict}"
}

print_final_table() {
  echo ""
  echo "=== fleet-coordswap summary ==="
  printf '  %-16s %-10s %-10s %-8s %s\n' "PEER" "DRIFTED" "APPLIED" "HTTP" "VERDICT"
  for r in "${REPORTS[@]}"; do
    printf '  %-16s %-10s %-10s %-8s %s\n' \
      "$(json_field "${r}" peer "?")" \
      "$(json_field "${r}" driftedRoles "?")" \
      "$(json_field "${r}" appliedRoles "?")" \
      "$(json_field "${r}" httpCode "?")" \
      "$(json_field "${r}" verdict "?")"
  done
}

emit_json() {
  local joined
  joined="$(printf '%s\n' "${REPORTS[@]}" | json_slurp)"
  printf '%s\n' "${joined}"
}

# ---------------------------------------------------------------------------
# Status sweep (default mode): dry-run every peer, no ordering constraints,
# no early exit on drift (drift is information, not failure here).
# ---------------------------------------------------------------------------
run_status_sweep() {
  local any_unreachable=0
  [ "${JSON_OUT}" -eq 1 ] || { echo "=== fleet-coordswap: status sweep (dry-run) ==="; echo "happ: ${HAPP_PATH}  app-id: ${APP_ID}"; echo ""; }

  local i
  for i in "${!PEER_URLS[@]}"; do
    local name="${PEER_NAMES[$i]}" url="${PEER_URLS[$i]}"
    call_sync "${url}" "false"

    if [ "${LAST_HTTP_CODE}" = "200" ]; then
      local drifted applied role_error
      drifted="$(drifted_count "${LAST_BODY}")"
      applied="$(applied_count "${LAST_BODY}")"
      role_error="$(role_errors "${LAST_BODY}")"
      if [ -n "${role_error}" ]; then
        any_unreachable=1
        add_report "${name}" "${url}" "error" "${LAST_HTTP_CODE}" "${drifted}" "${applied}" "${role_error}"
        [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${drifted}" "${applied}" "ERROR: ${role_error}"
      elif [ "${drifted}" = "0" ]; then
        add_report "${name}" "${url}" "up-to-date" "${LAST_HTTP_CODE}" "${drifted}" "${applied}" ""
        [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${drifted}" "${applied}" "up-to-date"
      else
        add_report "${name}" "${url}" "drift-detected" "${LAST_HTTP_CODE}" "${drifted}" "${applied}" ""
        [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${drifted}" "${applied}" "drift-detected"
      fi
    else
      any_unreachable=1
      local note
      note="$(err_message "${LAST_BODY}")"
      [ -n "${note}" ] || note="HTTP ${LAST_HTTP_CODE}"
      add_report "${name}" "${url}" "error" "${LAST_HTTP_CODE}" "?" "?" "${note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "?" "?" "ERROR: ${note}"
    fi
  done

  if [ "${JSON_OUT}" -eq 1 ]; then
    emit_json
  else
    print_final_table
    echo ""
    if [ "${any_unreachable}" -eq 1 ]; then
      echo "STATUS SWEEP: one or more peers unreachable/errored"
    else
      echo "STATUS SWEEP: all peers reachable"
    fi
  fi

  [ "${any_unreachable}" -eq 0 ] || return 2
  return 0
}

# ---------------------------------------------------------------------------
# Rolling apply: peer by peer, sequential, stop on first failure.
# ---------------------------------------------------------------------------
# A standing pass that waited behind the apply can put the previous coordinators
# back seconds after the swap; the peer's next pass, 300 s on, moves them forward
# again (alpha, adam, 2026-12-23: the roll stopped there and six peers were never
# reached). So drift that no error explains gets one more look, after that pass.
# At most SETTLE_WAITS peers per roll: the pipeline stage ends after 30 minutes.
SETTLE_SECS=330
# How long a peer that took the bundle may stay away before its verification
# fails: a storage process that ends and starts again is back within a minute or
# two (james, elohim-holochain dev build 1579).
RETURN_WAITS=10
RETURN_WAIT_SECS=30
# A peer that takes the connection and then hangs uses the whole request timeout
# at every try, so the wait also ends by the clock: no new try after this long.
RETURN_WAIT_LIMIT_SECS="${RETURN_WAIT_LIMIT_SECS:-300}"
SETTLE_WAITS=3

run_rolling_apply() {
  local settle_waits_left="${SETTLE_WAITS}"
  local updated_count=0 current_count=0 deferred_count=0 unhealed_count=0 no_cell_count=0
  [ "${JSON_OUT}" -eq 1 ] || { echo "=== fleet-coordswap: rolling apply ==="; echo "happ: ${HAPP_PATH}  app-id: ${APP_ID}"; echo ""; }

  local total="${#PEER_URLS[@]}"
  local i
  for i in "${!PEER_URLS[@]}"; do
    local name="${PEER_NAMES[$i]}" url="${PEER_URLS[$i]}"

    # Step 1: dry-run.
    call_sync "${url}" "false"
    if [ "${LAST_HTTP_CODE}" = "000" ]; then
      # Connection refused / no route to the peer at all — distinct from a
      # peer that answered with an error status. An edge roll is plausibly
      # in flight on this peer (restart churn, cf. the substrate
      # trust-contract runbook's ~20min window), so this is not a rollout
      # failure: defer this one peer and keep going, rather than stopping
      # the whole rolling apply (report_rollout_failure + return 1) on a
      # peer that is simply mid-restart. `deferred` is the honest verdict —
      # nothing was applied on this peer and it needs a re-run, but peers
      # already processed are unaffected.
      local note
      note="$(err_message "${LAST_BODY}")"
      [ -n "${note}" ] || note="connection refused"
      deferred_count=$((deferred_count + 1))
      add_report "${name}" "${url}" "deferred" "${LAST_HTTP_CODE}" "?" "?" "${note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "?" "?" "DEFERRED: ${note}"
      continue
    fi
    if [ "${LAST_HTTP_CODE}" != "200" ]; then
      local note
      note="$(err_message "${LAST_BODY}")"
      [ -n "${note}" ] || note="HTTP ${LAST_HTTP_CODE}"
      add_report "${name}" "${url}" "failed-pre-check" "${LAST_HTTP_CODE}" "?" "?" "${note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "?" "?" "FAILED (pre-check): ${note}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    local pre_drifted precheck_error
    pre_drifted="$(drifted_count "${LAST_BODY}")"
    precheck_error="$(role_errors "${LAST_BODY}")"

    if [ -n "${precheck_error}" ]; then
      add_report "${name}" "${url}" "failed-pre-check" "${LAST_HTTP_CODE}" "${pre_drifted}" "0" "${precheck_error}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${pre_drifted}" "0" "FAILED (pre-check): ${precheck_error}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    if [ "${pre_drifted}" = "0" ]; then
      current_count=$((current_count + 1))
      add_report "${name}" "${url}" "up-to-date" "${LAST_HTTP_CODE}" "0" "0" ""
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "0" "0" "up-to-date"
      continue
    fi

    # Step 2: apply.
    call_sync "${url}" "true"
    if [ "${LAST_HTTP_CODE}" != "200" ]; then
      local note
      note="$(err_message "${LAST_BODY}")"
      if [ -z "${note}" ]; then
        case "${LAST_HTTP_CODE}" in
          403) note="ALLOW_COORDINATOR_UPDATE not enabled on peer" ;;
          503) note="no conductor attached on peer" ;;
          *) note="HTTP ${LAST_HTTP_CODE}" ;;
        esac
      fi
      add_report "${name}" "${url}" "failed-apply" "${LAST_HTTP_CODE}" "${pre_drifted}" "?" "${note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${pre_drifted}" "?" "FAILED (apply): ${note}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    local applied apply_error hosted_unhealed hosted_unhealed_count=0 no_cell_roles=0
    applied="$(applied_count "${LAST_BODY}")"
    apply_error="$(role_errors "${LAST_BODY}")"
    # Roles the apply could not heal on apps other than the peer's own. They
    # stay drifted, so the verification below allows exactly that many.
    hosted_unhealed="$(hosted_errors "${LAST_BODY}")"
    if [ -n "${hosted_unhealed}" ]; then
      local unhealed_lines=()
      mapfile -t unhealed_lines <<< "${hosted_unhealed}"
      hosted_unhealed_count="${#unhealed_lines[@]}"
      local unhealed_line
      for unhealed_line in "${unhealed_lines[@]}"; do
        if is_no_cell_error "${unhealed_line}"; then no_cell_roles=$((no_cell_roles + 1)); fi
      done
    fi
    if [ -n "${apply_error}" ]; then
      add_report "${name}" "${url}" "failed-apply" "${LAST_HTTP_CODE}" "${pre_drifted}" "${applied}" "${apply_error}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${pre_drifted}" "${applied}" "FAILED (apply): ${apply_error}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    # Step 3: re-dry-run to verify drift is now 0. The apply has answered, so a
    # peer that does not answer now (no connection, or no conductor attached yet)
    # is restarting and not refusing: wait for it rather than leave every peer
    # behind it on the old bundle. Asking again changes nothing on the peer.
    local return_waits=0 return_started="${SECONDS}"
    call_sync "${url}" "false"
    while { [ "${LAST_HTTP_CODE}" = "000" ] || [ "${LAST_HTTP_CODE}" = "503" ]; } \
      && [ "${return_waits}" -lt "${RETURN_WAITS}" ] \
      && [ "$((SECONDS - return_started))" -lt "${RETURN_WAIT_LIMIT_SECS}" ]; do
      return_waits=$((return_waits + 1))
      echo "${SCRIPT_NAME}: ${name}: no answer to the verification after the apply ($(err_message "${LAST_BODY}")); asking again in ${RETURN_WAIT_SECS}s (${return_waits}/${RETURN_WAITS})" >&2
      sleep "${RETURN_WAIT_SECS}"
      call_sync "${url}" "false"
    done
    if [ "${LAST_HTTP_CODE}" = "200" ] && [ "${settle_waits_left}" -gt 0 ] \
      && [ -z "$(role_errors "${LAST_BODY}")" ] \
      && [ "$(drifted_count "${LAST_BODY}")" -gt "${hosted_unhealed_count}" ] 2>/dev/null; then
      settle_waits_left=$((settle_waits_left - 1))
      echo "${SCRIPT_NAME}: ${name}: $(drifted_count "${LAST_BODY}") roles drifted after the apply; verifying once more in ${SETTLE_SECS}s, after the peer's next standing pass" >&2
      sleep "${SETTLE_SECS}"
      call_sync "${url}" "false"
    fi
    if [ "${LAST_HTTP_CODE}" != "200" ]; then
      local note
      note="$(err_message "${LAST_BODY}")"
      [ -n "${note}" ] || note="HTTP ${LAST_HTTP_CODE} on post-apply verification"
      add_report "${name}" "${url}" "failed-verify" "${LAST_HTTP_CODE}" "?" "${applied}" "${note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "?" "${applied}" "FAILED (verify): ${note}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    local post_drifted verify_error
    post_drifted="$(drifted_count "${LAST_BODY}")"
    verify_error="$(role_errors "${LAST_BODY}")"
    if [ -n "${verify_error}" ]; then
      add_report "${name}" "${url}" "failed-verify" "${LAST_HTTP_CODE}" "${post_drifted}" "${applied}" "${verify_error}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${post_drifted}" "${applied}" "FAILED (verify): ${verify_error}"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi
    if [ "${hosted_unhealed_count}" -gt 0 ] && [ "${post_drifted}" -le "${hosted_unhealed_count}" ] 2>/dev/null; then
      # Every role still drifted is one the apply named as failed on a hosted
      # app. The peer took the bundle; those apps did not. Say so and go on.
      local unhealed_note
      unhealed_note="${hosted_unhealed//$'\n'/; }"
      if [ "${no_cell_roles}" -eq "${hosted_unhealed_count}" ]; then
        no_cell_count=$((no_cell_count + 1))
        add_report "${name}" "${url}" "updated-except-no-cell" "${LAST_HTTP_CODE}" "${post_drifted}" "${applied}" "${unhealed_note}"
        [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${post_drifted}" "${applied}" "updated; NO CELL for ${no_cell_roles} hosted roles: ${unhealed_note}"
        continue
      fi
      unhealed_count=$((unhealed_count + 1))
      add_report "${name}" "${url}" "updated-with-unhealed" "${LAST_HTTP_CODE}" "${post_drifted}" "${applied}" "${unhealed_note}"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${post_drifted}" "${applied}" "UNHEALED hosted apps (${hosted_unhealed_count} roles): ${unhealed_note}"
      continue
    fi
    if [ "${post_drifted}" != "0" ]; then
      add_report "${name}" "${url}" "failed-verify" "${LAST_HTTP_CODE}" "${post_drifted}" "${applied}" "drift remained after apply"
      [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "${post_drifted}" "${applied}" "FAILED (verify): drift remained after apply"
      report_rollout_failure "${updated_count}" "${total}" "${i}"
      return 1
    fi

    updated_count=$((updated_count + 1))
    add_report "${name}" "${url}" "updated" "${LAST_HTTP_CODE}" "0" "${applied}" ""
    [ "${JSON_OUT}" -eq 1 ] || print_human_line "${name}" "0" "${applied}" "updated"
  done

  if [ "${JSON_OUT}" -eq 1 ]; then
    emit_json
  else
    print_final_table
    echo ""
    if [ "${unhealed_count}" -gt 0 ]; then
      echo "ROLLOUT REACHED EVERY PEER, HOSTED APPS UNHEALED: ${updated_count}/${total} peers updated, ${current_count} already current, ${unhealed_count} with hosted apps the swap could not heal (named above), ${no_cell_count} updated except hosted roles without a cell, ${deferred_count} deferred"
    elif [ "${no_cell_count}" -gt 0 ] && [ "${deferred_count}" -eq 0 ]; then
      echo "ROLLOUT COMPLETE, SOME HOSTED ROLES HAVE NO CELL: ${updated_count}/${total} peers updated, ${current_count} already current, ${no_cell_count} updated except hosted roles the conductor holds no cell for (named above)"
    elif [ "${deferred_count}" -gt 0 ]; then
      echo "ROLLOUT COMPLETE WITH DEFERRALS: ${updated_count}/${total} peers updated, ${current_count} already current, ${no_cell_count} updated except hosted roles without a cell, ${deferred_count} deferred (unreachable — re-run to cover them)"
    else
      echo "ROLLOUT COMPLETE: ${updated_count}/${total} peers updated, ${current_count} already current"
    fi
  fi
  # Deferred peers are not a failure (nothing was attempted on them, and no
  # peer that WAS reached failed) — but they are not silent success either:
  # return 4 so callers (fleet-coordswap-dispatch.sh) can print an honest
  # DEFERRED verdict rather than reporting a clean rollout.
  # 5: every reachable peer took the bundle on its own app, but a hosted app
  # somewhere did not — not a clean rollout, and not a stopped one.
  [ "${unhealed_count}" -eq 0 ] || return 5
  [ "${deferred_count}" -eq 0 ] || return 4
  # 6: nothing failed and nobody was missed; what is left has no cell.
  [ "${no_cell_count}" -eq 0 ] || return 6
  return 0
}

report_rollout_failure() {
  # updated_count (unused positional kept for call-site clarity) is not
  # relied on here — every peer at index < failed_index was successfully
  # processed (updated OR already up-to-date), since the loop is strictly
  # sequential and stops at the first failure.
  local total="$2" failed_index="$3"
  [ "${JSON_OUT}" -eq 1 ] && { emit_json; return; }

  print_final_table
  echo ""
  echo "ROLLOUT STOPPED: failed at peer $((failed_index + 1))/${total} (${PEER_NAMES[$failed_index]})"
  if [ "${failed_index}" -gt 0 ]; then
    local processed=("${PEER_NAMES[@]:0:${failed_index}}")
    echo "  processed before failure (updated or already current): ${processed[*]}"
  else
    echo "  processed before failure: none"
  fi
  if [ "$((failed_index + 1))" -lt "${total}" ]; then
    local remaining=("${PEER_NAMES[@]:$((failed_index + 1))}")
    echo "  not yet reached: ${remaining[*]}"
  fi
}

if [ "${APPLY}" -eq 1 ]; then
  run_rolling_apply
  exit $?
else
  run_status_sweep
  exit $?
fi
