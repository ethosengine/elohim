#!/usr/bin/env bash
set -euo pipefail

ROOT="$(mktemp -d)"
trap 'rm -rf "$ROOT"' EXIT
DRIVER="$(cd "$(dirname "$0")" && pwd)/fleet-coordswap.sh"
HAPP="$ROOT/test.happ"
CALLS="$ROOT/calls"
printf bundle > "$HAPP"

fail() { echo "FAIL: $*" >&2; exit 1; }

curl() {
  local args="$*" url apply peer body
  url="${!#}"
  apply=false
  case "$url" in *'apply=true'*) apply=true ;; esac
  peer="${url#http://}"; peer="${peer%%/*}"
  printf '%s %s\n' "$peer" "$apply" >> "$CALLS"
  body="$(cat "$ROOT/$peer-$apply.json")"
  printf '%s\n200' "$body"
}
# The driver's wait for a peer's next standing pass is recorded, not slept.
sleep() { printf 'sleep %s\n' "$1" >> "$CALLS"; }
export -f curl sleep
export CALLS ROOT

mixed='{"appId":"elohim","apply":false,"roles":[{"role":"imagodei","drifted":true,"applied":false,"error":null},{"role":"lamad","drifted":true,"applied":false,"error":"dnaHashMismatch: wrong lineage"}],"driftedCount":2,"appliedCount":0}'
clean='{"appId":"elohim","apply":false,"roles":[],"driftedCount":0,"appliedCount":0}'
applied='{"appId":"elohim","apply":true,"roles":[{"role":"lamad","drifted":true,"applied":true,"error":null}],"driftedCount":1,"appliedCount":1}'

printf '%s' "$mixed" > "$ROOT/one-false.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one --json > "$ROOT/status.json"
rc=$?
set -e
[ "$rc" -eq 2 ] || fail "status with a role error returned $rc, expected 2"
jq -e '.[0].verdict == "error" and (.[0].note | contains("dnaHashMismatch"))' "$ROOT/status.json" >/dev/null \
  || fail "status did not expose the role error"

# The DNA builder has python3 but no jq. Exercise that exact parser fallback
# under a minimal PATH so jq cannot be discovered from the host.
mkdir -p "$ROOT/python-path"
for command in awk bash basename cat head mktemp python3 rm sed tail tr; do
  ln -s "$(command -v "$command")" "$ROOT/python-path/$command"
done
set +e
PATH="$ROOT/python-path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one --json > "$ROOT/status-python.json"
rc=$?
set -e
[ "$rc" -eq 2 ] || fail "python fallback status with a role error returned $rc, expected 2"
jq -e '.[0].verdict == "error" and (.[0].note | contains("dnaHashMismatch"))' "$ROOT/status-python.json" >/dev/null \
  || fail "python fallback did not expose the role error"

: > "$CALLS"
printf '%s' "$mixed" > "$ROOT/one-false.json"
printf '%s' "$clean" > "$ROOT/two-false.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/refused.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "apply precheck with a role error returned $rc, expected 1"
[ "$(cat "$CALLS")" = 'one false' ] || fail "failed precheck made an apply call or reached the next peer"
jq -e '.[0].verdict == "failed-pre-check" and (.[0].note | contains("dnaHashMismatch"))' "$ROOT/refused.json" >/dev/null \
  || fail "apply refusal did not report the role error"

zero_error='{"appId":"elohim","apply":true,"roles":[{"role":"lamad","drifted":false,"applied":false,"error":"get_dna_definition failed"}],"driftedCount":0,"appliedCount":0}'

# An HTTP-200 apply response can carry a per-role error independently of its
# aggregate drift count. It must stop before verification or the next peer.
: > "$CALLS"
printf '%s' '{"appId":"elohim","apply":false,"roles":[{"role":"lamad","drifted":true,"applied":false,"error":null}],"driftedCount":1,"appliedCount":0}' > "$ROOT/one-false.json"
printf '%s' "$zero_error" > "$ROOT/one-true.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/apply-error.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "per-role apply error returned $rc, expected 1"
[ "$(cat "$CALLS")" = $'one false\none true' ] || fail "apply error reached verification or the next peer"
jq -e '.[0].verdict == "failed-apply"' "$ROOT/apply-error.json" >/dev/null \
  || fail "apply response role error was not surfaced"

# Subsequent cases need distinct first and post-apply dry-run responses.
curl() {
  local args="$*" url apply peer n body
  url="${!#}"; apply=false; case "$url" in *'apply=true'*) apply=true ;; esac
  peer="${url#http://}"; peer="${peer%%/*}"
  printf '%s %s\n' "$peer" "$apply" >> "$CALLS"
  # A peer named away is not reachable at all.
  if [ "$peer" = away ]; then printf '\n000'; return 7; fi
  n="$(awk -v p="$peer" '$1==p {n++} END {print n+0}' "$CALLS")"
  if [ "$peer" = one ] && [ "$apply" = false ] && [ "$n" -gt 1 ]; then
    body="$(cat "$ROOT/one-false-after.json")"
  else
    body="$(cat "$ROOT/$peer-$apply.json")"
  fi
  printf '%s\n200' "$body"
}
export -f curl

# Likewise, zero remaining drift cannot hide a role error during verification.
: > "$CALLS"
printf '%s' '{"appId":"elohim","apply":false,"roles":[{"role":"lamad","drifted":true,"applied":false,"error":null}],"driftedCount":1,"appliedCount":0}' > "$ROOT/one-false.json"
printf '%s' "$applied" > "$ROOT/one-true.json"
printf '%s' "$zero_error" > "$ROOT/one-false-after.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/verify-error.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "per-role verification error returned $rc, expected 1"
[ "$(cat "$CALLS")" = $'one false\none true\none false' ] || fail "verification error reached the next peer"
jq -e '.[0].verdict == "failed-verify"' "$ROOT/verify-error.json" >/dev/null \
  || fail "verification role error was not surfaced"

: > "$CALLS"
printf '%s' '{"appId":"elohim","apply":false,"roles":[{"role":"lamad","drifted":true,"applied":false,"error":null}],"driftedCount":1,"appliedCount":0}' > "$ROOT/one-false.json"
printf '%s' "$applied" > "$ROOT/one-true.json"
# The third call to peer one and the only call to peer two are both clean.
printf '%s' "$clean" > "$ROOT/two-false.json"
printf '%s' "$clean" > "$ROOT/one-false-after.json"
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/applied.json"
[ "$(cat "$CALLS")" = $'one false\none true\none false\ntwo false' ] || fail "good rolling apply call order changed"
jq -e '.[0].verdict == "updated" and .[1].verdict == "up-to-date"' "$ROOT/applied.json" >/dev/null \
  || fail "good apply/status semantics changed"

# --all-apps: the peer answers for every app on its conductor. A hosted app on
# another DNA lineage is reported and does not hold the rollout; a pending role
# on a hosted app is applied; an error in a report that names no primary app
# stops the roll.
all_pending='{"apply":false,"apps":[{"appId":"elohim","roles":[]},{"appId":"hosted-a","roles":[{"role":"lamad","drifted":true,"applied":false,"error":null},{"role":"imagodei","drifted":true,"applied":false,"error":"dnaHashMismatch: other lineage"}]}],"driftedCount":2,"appliedCount":0,"pendingCount":1,"blockingErrors":[]}'
all_applied='{"apply":true,"apps":[],"driftedCount":2,"appliedCount":1,"pendingCount":0,"blockingErrors":[]}'
all_clean='{"apply":false,"apps":[],"driftedCount":1,"appliedCount":0,"pendingCount":0,"blockingErrors":[]}'
: > "$CALLS"
printf '%s' "$all_pending" > "$ROOT/one-false.json"
printf '%s' "$all_applied" > "$ROOT/one-true.json"
printf '%s' "$all_clean" > "$ROOT/one-false-after.json"
printf '%s' "$all_clean" > "$ROOT/two-false.json"
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/all-apps.json"
[ "$(cat "$CALLS")" = $'one false\none true\none false\ntwo false' ] || fail "all-apps rolling apply call order changed"
jq -e '.[0].verdict == "updated" and .[1].verdict == "up-to-date"' "$ROOT/all-apps.json" >/dev/null \
  || fail "all-apps: a hosted cell on another lineage held the rollout open"

: > "$CALLS"
printf '%s' '{"apply":false,"apps":[],"driftedCount":1,"appliedCount":0,"pendingCount":1,"blockingErrors":["hosted-a/lamad: get_dna_definition failed"]}' > "$ROOT/one-false.json"
set +e
PATH="$ROOT/python-path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/all-apps-blocked.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "all-apps blocking error returned $rc, expected 1"
[ "$(cat "$CALLS")" = 'one false' ] || fail "all-apps blocking error reached an apply or the next peer"
jq -e '.[0].verdict == "failed-pre-check" and (.[0].note | contains("hosted-a/lamad"))' "$ROOT/all-apps-blocked.json" >/dev/null \
  || fail "all-apps blocking error did not name the app and role"

# A hosted app the conductor cannot swap (fleet 2026-10-04: CellMissing on all
# five roles of one hosted app) is that app's condition. The peer names it and
# the roll reaches the peers after it; the peer's own app failing still stops it.
stranded_pending='{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":3,"appliedCount":0,"pendingCount":3,"blockingErrors":[]}'
stranded_applied='{"apply":true,"apps":[],"primaryAppId":"elohim","driftedCount":3,"appliedCount":1,"pendingCount":2,"blockingErrors":["hosted-x/lamad: update_coordinators failed: CellMissing","hosted-x/imagodei: update_coordinators failed: CellMissing"]}'
stranded_after='{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":2,"appliedCount":0,"pendingCount":2,"blockingErrors":[]}'
for engine_path in "$PATH" "$ROOT/python-path"; do
  : > "$CALLS"
  printf '%s' "$stranded_pending" > "$ROOT/one-false.json"
  printf '%s' "$stranded_applied" > "$ROOT/one-true.json"
  printf '%s' "$stranded_after" > "$ROOT/one-false-after.json"
  printf '%s' "$all_clean" > "$ROOT/two-false.json"
  set +e
  PATH="$engine_path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/all-apps-stranded.json" 2> "$ROOT/all-apps-stranded.err"
  rc=$?
  set -e
  [ "$rc" -eq 5 ] || { cat "$ROOT/all-apps-stranded.json" "$ROOT/all-apps-stranded.err" >&2; fail "a stranded hosted app returned $rc, expected 5"; }
  [ "$(cat "$CALLS")" = $'one false\none true\none false\ntwo false' ] || fail "a stranded hosted app kept the roll from the next peer"
  jq -e '.[0].verdict == "updated-with-unhealed" and (.[0].note | contains("hosted-x/lamad")) and (.[0].note | contains("hosted-x/imagodei")) and .[1].verdict == "up-to-date"' "$ROOT/all-apps-stranded.json" >/dev/null \
    || fail "a stranded hosted app was not named on its peer's row"
done

# A hosted role the conductor holds no cell for has nothing a restart would update: the
# conductor loads every enabled app before it answers, so only an app that is not enabled
# answers CellMissing. When those are the only failures the roll says so with its own code.
# The error text is the one alpha's conductors gave on 2027-01-01.
no_cell_error() { printf '"%s: update_coordinators failed: External API wire error: InternalError(\\"Conductor returned an error while using a ConductorApi: CellMissing(CellId(DnaHash(uhC0kWcM), AgentPubKey(uhCAkq4k)))\\")"' "$1"; }
no_cell_applied() { printf '{"apply":true,"apps":[],"primaryAppId":"elohim","driftedCount":3,"appliedCount":1,"pendingCount":2,"blockingErrors":[%s]}' "$1"; }
for engine_path in "$PATH" "$ROOT/python-path"; do
  : > "$CALLS"
  printf '%s' "$stranded_pending" > "$ROOT/one-false.json"
  no_cell_applied "$(no_cell_error hosted-x/lamad),$(no_cell_error hosted-x/imagodei)" > "$ROOT/one-true.json"
  printf '%s' "$stranded_after" > "$ROOT/one-false-after.json"
  printf '%s' "$all_clean" > "$ROOT/two-false.json"
  set +e
  PATH="$engine_path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/no-cell.json" 2> "$ROOT/no-cell.err"
  rc=$?
  set -e
  [ "$rc" -eq 6 ] || { cat "$ROOT/no-cell.json" "$ROOT/no-cell.err" >&2; fail "only roles without a cell returned $rc, expected 6"; }
  jq -e '.[0].verdict == "updated-except-no-cell" and (.[0].note | contains("hosted-x/lamad")) and (.[0].note | contains("hosted-x/imagodei")) and .[1].verdict == "up-to-date"' "$ROOT/no-cell.json" >/dev/null \
    || fail "a role without a cell was not named on its peer's row"

  # A peer nobody reached still counts: it did not take the bundle.
  : > "$CALLS"
  set +e
  PATH="$engine_path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,away=http://away --apply --all-apps --json > "$ROOT/no-cell-away.json" 2>/dev/null
  rc=$?
  set -e
  [ "$rc" -eq 4 ] || fail "a role without a cell beside an unreachable peer returned $rc, expected 4"
  jq -e '.[0].verdict == "updated-except-no-cell" and .[1].verdict == "deferred"' "$ROOT/no-cell-away.json" >/dev/null || fail "the unreachable peer was not reported as deferred"

  # One other failure beside it keeps the unhealed verdict.
  : > "$CALLS"
  no_cell_applied "$(no_cell_error hosted-x/lamad),\"hosted-x/imagodei: update_coordinators failed: Websocket error: Timeout\"" > "$ROOT/one-true.json"
  set +e
  PATH="$engine_path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/no-cell-mixed.json" 2>/dev/null
  rc=$?
  set -e
  [ "$rc" -eq 5 ] || fail "a role without a cell beside another failure returned $rc, expected 5"
done

# An app whose NAME holds the words is not the conductor saying so.
: > "$CALLS"
no_cell_applied '"CellMissing(CellId(x/lamad: update_coordinators failed: boom","hosted-x/imagodei: read failed: CellMissing(CellId(y))"' > "$ROOT/one-true.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > /dev/null 2>&1
rc=$?
set -e
[ "$rc" -eq 5 ] || fail "CellMissing outside the conductor's answer returned $rc, expected 5"

# More drift left than the apply named as failed is still a failed verification.
: > "$CALLS"
printf '%s' '{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":3,"appliedCount":0,"pendingCount":3,"blockingErrors":[]}' > "$ROOT/one-false-after.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/all-apps-unexplained.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "unexplained drift after apply returned $rc, expected 1"
jq -e '.[0].verdict == "failed-verify"' "$ROOT/all-apps-unexplained.json" >/dev/null || fail "unexplained drift was not a failed verification"

# That holds when the named ones are roles without a cell.
: > "$CALLS"
no_cell_applied "$(no_cell_error hosted-x/lamad),$(no_cell_error hosted-x/imagodei)" > "$ROOT/one-true.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > /dev/null 2>&1
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "unexplained drift beside roles without a cell returned $rc, expected 1"

# The peer's own app failing stops the roll, hosted errors beside it or not.
: > "$CALLS"
printf '%s' '{"apply":true,"apps":[],"primaryAppId":"elohim","driftedCount":3,"appliedCount":0,"pendingCount":3,"blockingErrors":["elohim/lamad: update_coordinators failed: boom","hosted-x/lamad: update_coordinators failed: CellMissing"]}' > "$ROOT/one-true.json"
set +e
bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/all-apps-own-failed.json"
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "the peer's own app failing returned $rc, expected 1"
[ "$(cat "$CALLS")" = $'one false\none true' ] || fail "the peer's own app failing did not stop the roll"
jq -e '.[0].verdict == "failed-apply" and (.[0].note | contains("elohim/lamad")) and (.[0].note | contains("hosted-x") | not)' "$ROOT/all-apps-own-failed.json" >/dev/null \
  || fail "the peer's own failure was not the stated reason"

# A report larger than a pipe buffer must not end the roll (fleet 2026-10-05: rc 141 at
# the last peer). 400 long hosted errors is about 120 KB.
big_errors="$(for i in $(seq 1 400); do printf '"hosted-%s/lamad: update_coordinators failed: CellMissing %s",' "$i" "$(printf 'x%.0s' $(seq 1 250))"; done)"
big_applied="{\"apply\":true,\"apps\":[],\"primaryAppId\":\"elohim\",\"driftedCount\":400,\"appliedCount\":1,\"pendingCount\":400,\"blockingErrors\":[${big_errors%,}]}"
for engine_path in "$PATH" "$ROOT/python-path"; do
  : > "$CALLS"
  printf '%s' '{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":400,"appliedCount":0,"pendingCount":400,"blockingErrors":[]}' > "$ROOT/one-false.json"
  printf '%s' "$big_applied" > "$ROOT/one-true.json"
  printf '%s' '{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":400,"appliedCount":0,"pendingCount":400,"blockingErrors":[]}' > "$ROOT/one-false-after.json"
  printf '%s' "$all_clean" > "$ROOT/two-false.json"
  set +e
  PATH="$engine_path" bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/big.json" 2> "$ROOT/big.err"
  rc=$?
  set -e
  [ "$rc" -eq 5 ] || { tail -5 "$ROOT/big.err" >&2; fail "a report larger than a pipe buffer returned $rc, expected 5"; }
  [ "$(tail -1 "$CALLS")" = 'two false' ] || fail "a large report kept the roll from the next peer"
done

# Drift that a waiting standing pass caused heals at the peer's next pass. The driver looks
# once more after it, then goes on; drift that is still there stops the roll, and a roll
# waits for three peers at most.
curl() {
  local url="${!#}" apply=false peer n
  case "$url" in *'apply=true'*) apply=true ;; esac
  peer="${url#http://}"; peer="${peer%%/*}"
  printf '%s %s\n' "$peer" "$apply" >> "$CALLS"
  n="$(awk -v p="$peer" '$1==p {n++} END {print n+0}' "$CALLS")"
  if [ "$apply" = true ]; then cat "$ROOT/settle-applied.json"
  elif [ "$n" -ge "$HEALS_AT" ]; then cat "$ROOT/settle-clean.json"
  else cat "$ROOT/settle-drift.json"; fi
  printf '\n200'
}
export -f curl
printf '%s' '{"apply":false,"apps":[],"primaryAppId":"elohim","driftedCount":8,"appliedCount":0,"pendingCount":8,"blockingErrors":[]}' > "$ROOT/settle-drift.json"
printf '%s' '{"apply":true,"apps":[],"primaryAppId":"elohim","driftedCount":8,"appliedCount":8,"pendingCount":0,"blockingErrors":[]}' > "$ROOT/settle-applied.json"
printf '%s' "$all_clean" > "$ROOT/settle-clean.json"

: > "$CALLS"
HEALS_AT=4 bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/settle.json" 2>/dev/null \
  || fail "drift that healed at the next pass stopped the roll"
one_healed=$'one false\none true\none false\nsleep 330\none false'
[ "$(cat "$CALLS")" = "$one_healed"$'\n'"${one_healed//one/two}" ] || fail "the second look did not follow one wait, then the next peer"
jq -e 'length == 2 and all(.verdict == "updated")' "$ROOT/settle.json" >/dev/null || fail "a healed peer was not reported as updated"

: > "$CALLS"
rc=0
HEALS_AT=99 bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --all-apps --json > "$ROOT/settle.json" 2>/dev/null || rc=$?
[ "$rc" -eq 1 ] || fail "drift that stayed after the wait returned $rc, expected 1"
[ "$(cat "$CALLS")" = "$one_healed" ] || fail "drift that stayed was looked at again or reached the next peer"

: > "$CALLS"
rc=0
HEALS_AT=4 bash "$DRIVER" --happ "$HAPP" --peers a=http://a,b=http://b,c=http://c,d=http://d --apply --all-apps --json > "$ROOT/settle.json" 2>/dev/null || rc=$?
[ "$rc" -eq 1 ] && [ "$(grep -c '^sleep' "$CALLS")" -eq 3 ] || fail "a roll waited for more than three peers"

# A peer that took the bundle and then goes away for a moment is waited for, and
# the peers behind it are reached. A curl that fails is what the driver sees.
curl() {
  local url="${!#}" apply=false peer n
  case "$url" in *'apply=true'*) apply=true ;; esac
  peer="${url#http://}"; peer="${peer%%/*}"
  printf '%s %s\n' "$peer" "$apply" >> "$CALLS"
  n="$(grep -c "^$peer false" "$CALLS" || true)"
  if [ "$peer" = one ] && [ "$apply" = false ] && [ "$n" -gt 1 ]; then
    if [ "$n" -le "$((1 + AWAY))" ]; then
      [ -z "${HANGS:-}" ] || command sleep "$HANGS"
      echo 'curl: (56) Recv failure: Connection reset by peer' >&2
      return 56
    fi
    printf '%s\n200' "$(cat "$ROOT/one-false-after.json")"
    return 0
  fi
  printf '%s\n200' "$(cat "$ROOT/$peer-$apply.json")"
}
export -f curl
printf '%s' '{"appId":"elohim","apply":false,"roles":[{"role":"lamad","drifted":true,"applied":false,"error":null}],"driftedCount":1,"appliedCount":0}' > "$ROOT/one-false.json"
printf '%s' "$applied" > "$ROOT/one-true.json"
printf '%s' "$clean" > "$ROOT/one-false-after.json"
printf '%s' "$clean" > "$ROOT/two-false.json"
: > "$CALLS"
AWAY=2 bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/away.json" 2>/dev/null \
  || fail "a peer that came back stopped the rollout"
[ "$(cat "$CALLS")" = $'one false\none true\none false\nsleep 30\none false\nsleep 30\none false\ntwo false' ] \
  || fail "the returning peer was not waited for, or was applied to twice: $(cat "$CALLS")"
jq -e '.[0].verdict == "updated" and .[1].verdict == "up-to-date"' "$ROOT/away.json" >/dev/null \
  || fail "the returning peer was not reported as updated"

# One that never comes back still stops the rollout, after a bounded wait.
: > "$CALLS"
set +e
AWAY=99 bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/gone.json" 2>/dev/null
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "a peer that stayed away returned $rc, expected 1"
[ "$(grep -c '^sleep 30$' "$CALLS")" -eq 10 ] || fail "the wait for a peer that stays away is not bounded at ten"
! grep -q '^two' "$CALLS" || fail "a peer that stayed away did not stop the rollout"
jq -e '.[0].verdict == "failed-verify"' "$ROOT/gone.json" >/dev/null || fail "a peer that stayed away was not reported"

# One that takes each connection and hangs is given up by the clock, before its tries run out.
: > "$CALLS"
set +e
AWAY=99 HANGS=1 RETURN_WAIT_LIMIT_SECS=2 bash "$DRIVER" --happ "$HAPP" --peers one=http://one,two=http://two --apply --json > "$ROOT/hangs.json" 2>/dev/null
rc=$?
set -e
[ "$rc" -eq 1 ] || fail "a peer that hangs returned $rc, expected 1"
waits="$(grep -c '^sleep 30$' "$CALLS")"
[ "$waits" -ge 1 ] && [ "$waits" -le 2 ] || fail "a peer that hangs was asked again $waits times past the clock limit"
! grep -q '^two' "$CALLS" || fail "a peer that hangs did not stop the rollout"

echo 'fleet-coordswap: a returning peer, a second look after the next pass, large report, role-error refusal, first-peer stop, clean apply, all-apps, stranded hosted apps and roles without a cell passed'

