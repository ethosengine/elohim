#!/usr/bin/env bash
# rollout-watch.sh — wait for one workload rollout, and give up on a
# crashlooping StatefulSet pod FAST instead of waiting out the whole timeout,
# and on a pod stuck Terminating that the StatefulSet can never replace.
#
# WHY: an edge deploy waited the full `kubectl rollout status --timeout=600s`
# for every storage peer whose pod was in CrashLoopBackOff ("Disk quota
# exceeded"). A container that has crashed three times on the revision being
# rolled will not come Ready inside the remaining window, and every such peer
# cost the deploy ten minutes of wall-clock (45-60 min per deploy in all).
#
# Runtime contract: bash + coreutils + kubectl only (the edge deploy container
# has no python/jq — see capture-rollout-evidence.sh). Read-only: the only
# kubectl verbs are `rollout status` and `get`.
#
# Usage:
#   rollout-watch.sh <kind> <name> <namespace> <timeout> [output-root]
#
# Behaviour:
#   * `kubectl rollout status <kind>/<name> -n <ns> --timeout=<timeout>` runs
#     exactly as before, its output streaming to the log. A rollout that
#     completes returns the moment kubectl does — there is no polling delay on
#     the healthy path — and a rollout that fails returns kubectl's own exit.
#   * For a statefulset only, while that wait runs, the pods of the
#     statefulset's UPDATE revision (controller-revision-hash ==
#     .status.updateRevision, not terminating) are read every
#     ROLLOUT_FASTFAIL_POLL_SECS. A pod of an older revision is never judged:
#     replacing a crashing old pod is what a rollout is for.
#   * A container (init or regular) is judged crashlooping when
#       - it is waiting in CrashLoopBackOff with restartCount >= MIN_RESTARTS, or
#       - its restartCount rose on RISE_POLLS consecutive polls.
#     The rollout wait is then stopped and the script exits 4 after writing
#       <output-root>/<ns>--statefulset--<name>/fast-fail.reason  (one line)
#       <output-root>/<ns>--statefulset--<name>/fast-fail.txt     (detail)
#     into the same directory capture-rollout-evidence.sh fills, so the
#     archived rollout-evidence/** bundle carries the reason next to the pod
#     state, events and logs.
#   * A pod of ANY revision whose deletionTimestamp is older than its grace
#     period plus ROLLOUT_FASTFAIL_STUCK_SECS is judged stuck Terminating, with
#     the same exit 4 and artifacts. A StatefulSet never starts a replacement
#     while the old pod object exists, so the wait cannot succeed: edge #1878
#     spent its whole 600 s on james-alpha's conductor, evicted by the taint
#     manager when node thinkc-p0t went unreachable and still Terminating 27 h
#     later. The reason names the node and the pod's DisruptionTarget message;
#     recovering the node or force-deleting the pod is the operator's.
#   * Any other kind, ROLLOUT_FASTFAIL=0, or a malformed knob runs the plain
#     wait. A pod read that fails skips that poll; it never fails the rollout.
#   * When `kubectl rollout status` exits non-zero (any exit but the fast-fail
#     above), the rollout is judged by the workload's STATE, not by the watch
#     having survived. Edge #1973: doorway-alpha-b's new pod was Ready at
#     07:17:39Z, 56 s after its restart, but the client watch never delivered
#     another event ("Failed to watch … context deadline exceeded", then
#     "timed out waiting for the condition") and the stage went UNSTABLE.
#     The verifier reads the same object with a plain `kubectl get` (no watch)
#     every ROLLOUT_VERIFY_POLL_SECS until the rollout's own timeout (counted
#     from this script's start) plus ROLLOUT_VERIFY_GRACE_SECS has passed, so a
#     watch that died early still gets the time it was given, and a real slow
#     rollout costs at most the grace beyond its timeout. It passes only when:
#       deployment   observedGeneration >= generation, and updatedReplicas,
#                    availableReplicas and status.replicas (old pods included)
#                    all equal spec.replicas, and Progressing is not
#                    ProgressDeadlineExceeded;
#       statefulset  RollingUpdate strategy, observedGeneration >= generation,
#                    currentRevision == updateRevision (both set), and
#                    readyReplicas, updatedReplicas and status.replicas all
#                    equal spec.replicas.
#     Rolled out by state: one line saying so on stdout, exit 0. Otherwise the
#     last state (or the failed read) is printed and kubectl's own exit stands.
#     A read that fails is never a pass; any other kind is never verified.
#
# Env knobs:
#   ROLLOUT_FASTFAIL                1 (default) watch for crashloops; 0 = off
#   ROLLOUT_FASTFAIL_POLL_SECS      seconds between pod reads (default 15)
#   ROLLOUT_FASTFAIL_MIN_RESTARTS   CrashLoopBackOff restart floor (default 3)
#   ROLLOUT_FASTFAIL_RISE_POLLS     consecutive rising polls (default 3)
#   ROLLOUT_FASTFAIL_STUCK_SECS     seconds past the grace period a terminating
#                                   pod may linger (default 300)
#   ROLLOUT_VERIFY_GRACE_SECS       seconds past the rollout timeout the state
#                                   verifier may keep reading (default 30: three
#                                   readiness periods of the doorway probes, and
#                                   at most +30 s on a rollout that truly stuck)
#   ROLLOUT_VERIFY_POLL_SECS        seconds between state reads (default 5)
#
# Exit codes:
#   0          rollout complete (watched, or verified by state after the watch
#              failed)
#   4          fast-failed: a pod of the update revision is crashlooping, or a
#              pod is stuck Terminating
#   otherwise  kubectl rollout status's own exit (timeout, error, usage=2),
#              when the state did not verify the rollout either

set -u

usage() {
  echo "Usage: $(basename "$0") <kind> <name> <namespace> <timeout> [output-root]" >&2
}

if [ "$#" -lt 4 ]; then
  usage
  exit 2
fi

KIND="$1"
NAME="$2"
NAMESPACE="$3"
TIMEOUT="$4"
OUTPUT_ROOT="${5:-rollout-evidence}"
FAST_FAIL_EXIT=4

ENABLED="${ROLLOUT_FASTFAIL:-1}"
POLL_SECS="${ROLLOUT_FASTFAIL_POLL_SECS:-15}"
MIN_RESTARTS="${ROLLOUT_FASTFAIL_MIN_RESTARTS:-3}"
RISE_POLLS="${ROLLOUT_FASTFAIL_RISE_POLLS:-3}"
STUCK_SECS="${ROLLOUT_FASTFAIL_STUCK_SECS:-300}"
VERIFY_GRACE_SECS="${ROLLOUT_VERIFY_GRACE_SECS:-30}"
VERIFY_POLL_SECS="${ROLLOUT_VERIFY_POLL_SECS:-5}"
[[ "${VERIFY_GRACE_SECS}" =~ ^[0-9]+$ ]] || VERIFY_GRACE_SECS=30
[[ "${VERIFY_POLL_SECS}" =~ ^[1-9][0-9]*$ ]] || VERIFY_POLL_SECS=5

# State reads for the verifier. Every status field sits under a `with` (see the
# note above STS_TEMPLATE below); an absent count prints "<no value>", which
# the API server's omitempty means is 0.
DEPLOY_STATE_TEMPLATE='{{.metadata.generation}}{{"\x1f"}}{{with .status}}{{.observedGeneration}}{{end}}{{"\x1f"}}{{with .spec}}{{.replicas}}{{end}}{{"\x1f"}}{{with .status}}{{.replicas}}{{end}}{{"\x1f"}}{{with .status}}{{.updatedReplicas}}{{end}}{{"\x1f"}}{{with .status}}{{.availableReplicas}}{{end}}{{"\x1f"}}{{with .status}}{{range .conditions}}{{if eq .type "Progressing"}}{{.reason}}{{end}}{{end}}{{end}}'
STS_STATE_TEMPLATE='{{.metadata.generation}}{{"\x1f"}}{{with .status}}{{.observedGeneration}}{{end}}{{"\x1f"}}{{with .spec}}{{.replicas}}{{end}}{{"\x1f"}}{{with .spec}}{{with .updateStrategy}}{{.type}}{{end}}{{end}}{{"\x1f"}}{{with .status}}{{.replicas}}{{end}}{{"\x1f"}}{{with .status}}{{.readyReplicas}}{{end}}{{"\x1f"}}{{with .status}}{{.updatedReplicas}}{{end}}{{"\x1f"}}{{with .status}}{{.currentRevision}}{{end}}{{"\x1f"}}{{with .status}}{{.updateRevision}}{{end}}'

# go-template prints "<no value>" for an absent field (`present`, below, is
# defined after the first plain_wait call, so the verifier has its own).
has_value() {
  [ -n "$1" ] && [ "$1" != "<no value>" ]
}

# "<no value>" or empty -> 0; anything else must already be a count.
count_or_zero() {
  if [ -z "$1" ] || [ "$1" = "<no value>" ]; then printf '0'; else printf '%s' "$1"; fi
}

# Seconds in the kubectl --timeout forms this repo passes (300s, 10m, 1h, 600).
# Empty when unparsed: the verifier then reads only for its grace.
timeout_secs() {
  if [[ "${TIMEOUT}" =~ ^([0-9]+)(s|m|h)?$ ]]; then
    case "${BASH_REMATCH[2]}" in
      m) printf '%s' $(( BASH_REMATCH[1] * 60 )) ;;
      h) printf '%s' $(( BASH_REMATCH[1] * 3600 )) ;;
      *) printf '%s' "${BASH_REMATCH[1]}" ;;
    esac
  fi
}

# One plain read of the workload (no watch). Sets `state_line` to a readable
# summary. Returns 0 rolled out, 1 not rolled out, 2 the read itself failed or
# could not be judged.
state_line=""
read_state() {
  local raw err rc
  err="$(mktemp)"
  case "${KIND}" in
    deployment)
      raw="$(timeout --signal=KILL 15 kubectl get "deployment/${NAME}" -n "${NAMESPACE}" -o "go-template=${DEPLOY_STATE_TEMPLATE}" 2>"${err}")"
      rc=$?
      ;;
    statefulset)
      raw="$(timeout --signal=KILL 15 kubectl get "statefulset/${NAME}" -n "${NAMESPACE}" -o "go-template=${STS_STATE_TEMPLATE}" 2>"${err}")"
      rc=$?
      ;;
    *)
      rm -f "${err}"
      state_line="kind ${KIND} has no state verifier"
      return 2
      ;;
  esac
  if [ "${rc}" -ne 0 ]; then
    state_line="read failed (exit ${rc})"
    if [ -s "${err}" ]; then state_line+=": $(head -n 1 "${err}" | head -c 300)"; fi
    rm -f "${err}"
    return 2
  fi
  rm -f "${err}"

  local generation observed spec_replicas total updated available progressing strategy ready current update
  if [ "${KIND}" = "deployment" ]; then
    IFS=$'\x1f' read -r generation observed spec_replicas total updated available progressing <<< "${raw}"
  else
    IFS=$'\x1f' read -r generation observed spec_replicas strategy total ready updated current update <<< "${raw}"
  fi
  if [ -z "${spec_replicas}" ] || [ "${spec_replicas}" = "<no value>" ]; then spec_replicas=1; fi
  total="$(count_or_zero "${total:-}")"
  updated="$(count_or_zero "${updated:-}")"
  available="$(count_or_zero "${available:-}")"
  ready="$(count_or_zero "${ready:-}")"
  local n
  for n in "${generation}" "${observed}" "${spec_replicas}" "${total}" "${updated}" "${available}" "${ready}"; do
    if ! [[ "${n}" =~ ^[0-9]+$ ]]; then
      state_line="unparseable state '${raw//$'\x1f'/|}'"
      return 2
    fi
  done

  if [ "${KIND}" = "deployment" ]; then
    has_value "${progressing:-}" || progressing="-"
    state_line="generation=${generation} observedGeneration=${observed} spec.replicas=${spec_replicas} replicas=${total} updated=${updated} available=${available} progressing=${progressing}"
    [ "${observed}" -ge "${generation}" ] || return 1
    [ "${progressing}" != "ProgressDeadlineExceeded" ] || return 1
    [ "${updated}" -eq "${spec_replicas}" ] || return 1
    [ "${total}" -eq "${spec_replicas}" ] || return 1
    [ "${available}" -eq "${spec_replicas}" ] || return 1
    return 0
  fi

  has_value "${strategy:-}" || strategy="RollingUpdate"
  has_value "${current:-}" || current=""
  has_value "${update:-}" || update=""
  state_line="generation=${generation} observedGeneration=${observed} spec.replicas=${spec_replicas} strategy=${strategy} replicas=${total} ready=${ready} updated=${updated} currentRevision=${current:--} updateRevision=${update:--}"
  [ "${strategy}" = "RollingUpdate" ] || return 1
  [ "${observed}" -ge "${generation}" ] || return 1
  [ -n "${current}" ] && [ "${current}" = "${update}" ] || return 1
  [ "${ready}" -eq "${spec_replicas}" ] || return 1
  [ "${updated}" -eq "${spec_replicas}" ] || return 1
  [ "${total}" -eq "${spec_replicas}" ] || return 1
  return 0
}

# kubectl rollout status exited non-zero: judge the rollout by its state. Never
# returns. Reads until the rollout's own timeout (from this script's start) or
# now, whichever is later, plus the grace.
verify_by_state() {
  local watch_exit="$1" limit tsecs verdict_rc
  tsecs="$(timeout_secs)"
  limit="${SECONDS}"
  if [ -n "${tsecs}" ] && [ "${tsecs}" -gt "${limit}" ]; then limit="${tsecs}"; fi
  limit=$(( limit + VERIFY_GRACE_SECS ))
  while :; do
    read_state
    verdict_rc=$?
    if [ "${verdict_rc}" -eq 0 ]; then
      echo "rollout-watch: kubectl rollout status for ${KIND}/${NAME} exited ${watch_exit} (its watch failed or timed out), but the ${KIND} is rolled out by state: ${state_line}"
      exit 0
    fi
    if [ "${KIND}" != "deployment" ] && [ "${KIND}" != "statefulset" ]; then break; fi
    [ "${SECONDS}" -lt "${limit}" ] || break
    local wait_for=$(( limit - SECONDS ))
    [ "${wait_for}" -le "${VERIFY_POLL_SECS}" ] || wait_for="${VERIFY_POLL_SECS}"
    sleep "${wait_for}"
  done
  echo "rollout-watch: ${KIND}/${NAME} in ${NAMESPACE} NOT rolled out by state after kubectl rollout status exited ${watch_exit} (read until ${SECONDS}s): ${state_line}"
  exit "${watch_exit}"
}

plain_wait() {
  kubectl rollout status "${KIND}/${NAME}" -n "${NAMESPACE}" "--timeout=${TIMEOUT}"
  local rc=$?
  [ "${rc}" -ne 0 ] || exit 0
  verify_by_state "${rc}"
}

if [ "${ENABLED}" = "0" ] || [ "${KIND}" != "statefulset" ]; then
  plain_wait
fi

# `wait -n` (bash 4.3) is what keeps the healthy path free of poll latency, and
# associative arrays need 4.0. On an older bash `wait -n` would fail at once
# and the loop below would read pods without pause, so fall back instead.
if [ "${BASH_VERSINFO[0]}" -lt 4 ] || { [ "${BASH_VERSINFO[0]}" -eq 4 ] && [ "${BASH_VERSINFO[1]}" -lt 3 ]; }; then
  echo "rollout-watch: bash ${BASH_VERSION} lacks wait -n — crashloop watch OFF, plain rollout wait" >&2
  plain_wait
fi

for knob in "ROLLOUT_FASTFAIL_POLL_SECS=${POLL_SECS}" \
            "ROLLOUT_FASTFAIL_MIN_RESTARTS=${MIN_RESTARTS}" \
            "ROLLOUT_FASTFAIL_RISE_POLLS=${RISE_POLLS}" \
            "ROLLOUT_FASTFAIL_STUCK_SECS=${STUCK_SECS}"; do
  if ! [[ "${knob#*=}" =~ ^[1-9][0-9]*$ ]]; then
    echo "rollout-watch: ${knob%%=*} must be a positive integer, got '${knob#*=}' — crashloop watch OFF, plain rollout wait" >&2
    plain_wait
  fi
done

# Field and record separators the go-templates below emit: a termination
# message may hold newlines and pipes, so neither can delimit.
US=$'\x1f'
RS=$'\x1e'

# Every nested read sits under a `with`: kubectl's go-template errors with
# "nil pointer evaluating interface {}.<field>" when a PARENT field is absent
# (a pod with no labels, a container status without lastState), and an error
# here would only skip the poll — the guard keeps the poll measuring.
STS_TEMPLATE='{{.metadata.generation}}{{"\x1f"}}{{with .status}}{{.observedGeneration}}{{end}}{{"\x1f"}}{{with .status}}{{.updateRevision}}{{end}}{{"\x1f"}}{{with .spec}}{{with .selector}}{{range $key, $value := .matchLabels}}{{printf "%s=%s," $key $value}}{{end}}{{end}}{{end}}'
LAST_TERMINATED_NONE='{{"\x1f"}}{{"\x1f"}}'
CONTAINER_FIELDS='{{$p}}{{"\x1f"}}{{$r}}{{"\x1f"}}{{$d}}{{"\x1f"}}{{$g}}{{"\x1f"}}{{$n}}{{"\x1f"}}{{$why}}{{"\x1f"}}{{.name}}{{"\x1f"}}{{.restartCount}}{{"\x1f"}}{{with .state}}{{with .waiting}}{{.reason}}{{end}}{{end}}{{"\x1f"}}{{with .lastState}}{{with .terminated}}{{.reason}}{{"\x1f"}}{{.exitCode}}{{"\x1f"}}{{.message}}{{else}}'"${LAST_TERMINATED_NONE}"'{{end}}{{else}}'"${LAST_TERMINATED_NONE}"'{{end}}{{"\x1e"}}'
PODS_TEMPLATE='{{range .items}}{{$p := .metadata.name}}{{$r := ""}}{{with .metadata.labels}}{{$r = index . "controller-revision-hash"}}{{end}}{{$d := .metadata.deletionTimestamp}}{{$g := .metadata.deletionGracePeriodSeconds}}{{$n := ""}}{{with .spec}}{{$n = .nodeName}}{{end}}{{$why := ""}}{{with .status}}{{range .conditions}}{{if eq .type "DisruptionTarget"}}{{$why = .message}}{{end}}{{end}}{{range .initContainerStatuses}}'"${CONTAINER_FIELDS}"'{{end}}{{range .containerStatuses}}'"${CONTAINER_FIELDS}"'{{end}}{{end}}{{end}}'

# go-template prints "<no value>" for an absent field.
present() {
  [ -n "$1" ] && [ "$1" != "<no value>" ]
}

# One line, bounded: termination messages can be up to 4 KiB of log tail.
one_line() {
  local s="${1//[$'\n\r\t']/ }"
  s="$(printf '%s' "${s}" | tr -s ' ')"
  s="${s# }"
  s="${s% }"
  if [ "${#s}" -gt 300 ]; then s="${s:0:300}…"; fi
  printf '%s' "${s}"
}

declare -A last_restarts=()
declare -A rises=()
selector=""
read_warned=0
verdict=""
verdict_table=""

# kubectl's own stderr names why a read failed (RBAC, template, timeout): keep its first line
# in the warning, or every failed read looks the same in the deploy log.
warn_read() {
  if [ "${read_warned}" -eq 0 ]; then
    local detail=""
    if [ -s "${state_file}.err" ]; then
      detail=": $(one_line "$(head -c 300 "${state_file}.err")")"
    fi
    echo "rollout-watch: pod read for statefulset/${NAME} failed ($1)${detail} — skipping polls until it reads; the rollout wait itself is unaffected" >&2
    read_warned=1
  fi
}

# Set `verdict` when a terminating pod has outlived its grace period by STUCK_SECS.
# An unparseable timestamp judges nothing.
stuck_verdict() {
  local pod="$1" deleted="$2" grace="$3" node="$4" disruption="$5" since age
  # "2026-11-12T22:44:31Z" -> "2026-11-12 22:44:31" (UTC by -u): the one form both
  # GNU and busybox `date -d` read.
  local stamp="${deleted%Z}"
  stamp="${stamp/T/ }"
  since="$(date -u -d "${stamp}" +%s 2>/dev/null)" || return 0
  [[ "${since}" =~ ^[0-9]+$ ]] || return 0
  [[ "${grace}" =~ ^[0-9]+$ ]] || grace=30
  present "${node}" || node="unknown"
  present "${disruption}" || disruption=""
  age=$(( $(date -u +%s) - since ))
  [ "${age}" -ge $(( grace + STUCK_SECS )) ] || return 0
  verdict="pod ${pod} stuck Terminating for $(( age / 3600 ))h$(( age % 3600 / 60 ))m (deleted ${deleted}, grace ${grace}s) on node ${node}"
  verdict+="${disruption:+ ($(one_line "${disruption}"))}"
  verdict+=" — not a crashloop: the node has not removed it, so the statefulset cannot start a replacement; operator: recover node ${node} or force-delete the pod"
}

# Read the update revision's pods once; set `verdict` when one crashloops.
#
# Each read is bounded by coreutils `timeout`, never by kubectl's own
# --request-timeout: in the edge pod kubectl reaches the API only through the
# service-account (in-cluster) fallback, which client-go takes ONLY when the
# loaded client config equals the bare default, and any override such as a
# request timeout makes it non-default. kubectl then dials its default
# http://localhost:8080 and every read fails ("connection refused"), so with
# that flag this watcher never read a pod in CI (edge #1878, #1880).
probe() {
  local sts_line generation observed revision sel_line pods_raw record
  sts_line="$(timeout --signal=KILL 15 kubectl get "statefulset/${NAME}" -n "${NAMESPACE}" -o "go-template=${STS_TEMPLATE}" 2>"${state_file}.err")" \
    || { warn_read "statefulset get"; return 0; }
  IFS="${US}" read -r generation observed revision sel_line <<< "${sts_line}"
  # The controller has not yet observed the applied spec (kubectl's own
  # rollout status waits on the same condition): .status.updateRevision and
  # the existing pods still describe the PREVIOUS rollout, so judge nothing.
  if ! [[ "${generation}" =~ ^[0-9]+$ ]] || ! [[ "${observed}" =~ ^[0-9]+$ ]] \
     || [ "${observed}" -eq 0 ] || [ "${generation}" -gt "${observed}" ]; then
    return 0
  fi
  if [ -z "${selector}" ]; then
    selector="${sel_line%,}"
  fi
  if ! present "${revision}" || [ -z "${selector}" ]; then
    warn_read "update revision or selector unresolved"
    return 0
  fi
  pods_raw="$(timeout --signal=KILL 15 kubectl get pods -n "${NAMESPACE}" -l "${selector}" -o "go-template=${PODS_TEMPLATE}" 2>"${state_file}.err")" \
    || { warn_read "pods get"; return 0; }

  verdict_table=""
  while IFS= read -r -d "${RS}" record; do
    [ -n "${record}" ] || continue
    local pod rev deleted grace node disruption container restarts waiting last_reason last_exit last_message
    IFS="${US}" read -r -d '' pod rev deleted grace node disruption container restarts waiting last_reason last_exit last_message <<< "${record}"
    present "${last_message:-}" || last_message=""
    last_message="$(one_line "${last_message}")"
    [ -n "${pod}" ] && [ -n "${container}" ] || continue
    [[ "${restarts}" =~ ^[0-9]+$ ]] || restarts=0
    present "${waiting}" || waiting=""
    present "${last_reason}" || last_reason=""
    present "${last_exit}" || last_exit=""
    verdict_table+="${pod} ${container} revision=${rev} restarts=${restarts} waiting=${waiting:--} lastTerminated=${last_reason:--}/${last_exit:--} ${last_message}"$'\n'

    # A pod of any revision stuck on its way out blocks the StatefulSet.
    if [ -z "${verdict}" ] && present "${deleted}"; then
      stuck_verdict "${pod}" "${deleted}" "${grace}" "${node}" "${disruption}"
    fi

    # Only the revision being rolled, and never a pod on its way out.
    [ "${rev}" = "${revision}" ] || continue
    present "${deleted}" && continue

    local key="${pod}/${container}"
    local prev="${last_restarts[${key}]:-}"
    if [ -n "${prev}" ] && [ "${restarts}" -gt "${prev}" ]; then
      rises[${key}]=$(( ${rises[${key}]:-0} + 1 ))
    else
      rises[${key}]=0
    fi
    last_restarts[${key}]="${restarts}"

    [ -z "${verdict}" ] || continue
    local why=""
    if [ "${waiting}" = "CrashLoopBackOff" ] && [ "${restarts}" -ge "${MIN_RESTARTS}" ]; then
      why="CrashLoopBackOff after ${restarts} restarts"
    elif [ "${rises[${key}]}" -ge "${RISE_POLLS}" ]; then
      why="restartCount rose on ${rises[${key}]} consecutive polls (now ${restarts}${waiting:+, waiting ${waiting}})"
    fi
    if [ -n "${why}" ]; then
      verdict="pod ${pod} container ${container}: ${why}"
      if [ -n "${last_reason}${last_exit}${last_message}" ]; then
        verdict+="; last terminated ${last_reason:-unknown}${last_exit:+ (exit ${last_exit})}${last_message:+: ${last_message}}"
      fi
    fi
  done <<< "${pods_raw}"
}

echo "rollout-watch: waiting for statefulset/${NAME} in ${NAMESPACE} (timeout ${TIMEOUT}); fast-fail on a crashlooping update-revision pod (CrashLoopBackOff with >=${MIN_RESTARTS} restarts, or restarts rising on ${RISE_POLLS} consecutive ${POLL_SECS}s polls) or a pod Terminating ${STUCK_SECS}s past its grace period"

kubectl rollout status "statefulset/${NAME}" -n "${NAMESPACE}" "--timeout=${TIMEOUT}" &
rollout_pid=$!
sleeper=""
probe_pid=""
state_file="$(mktemp)"
cleanup() {
  if [ -n "${sleeper}" ]; then kill "${sleeper}" 2>/dev/null; fi
  if [ -n "${probe_pid}" ]; then
    # The probe's kubectl children too: an orphan would hold this script's
    # output pipes open and the caller would still wait on it.
    pkill -P "${probe_pid}" 2>/dev/null
    kill "${probe_pid}" 2>/dev/null
  fi
  rm -f "${state_file}" "${state_file}.new" "${state_file}.err"
}
trap cleanup EXIT

# The pod reads run in a background subshell so the rollout's completion is
# observed the moment kubectl exits, never behind a slow read; a finished
# rollout's own exit status always wins over any probe result.
run_probe() {
  (
    probe
    declare -p last_restarts rises selector read_warned verdict verdict_table > "${state_file}.new" 2>/dev/null \
      && mv "${state_file}.new" "${state_file}"
  ) &
  probe_pid=$!
}

# The rollout wait has ended: its success stands; a failure is judged by the
# statefulset's state (verify_by_state) once the pod polling is stopped.
finish_rollout() {
  wait "${rollout_pid}"
  local rc=$?
  [ "${rc}" -ne 0 ] || exit 0
  if [ -n "${sleeper}" ]; then kill "${sleeper}" 2>/dev/null; sleeper=""; fi
  if [ -n "${probe_pid}" ]; then
    pkill -P "${probe_pid}" 2>/dev/null
    kill "${probe_pid}" 2>/dev/null
    probe_pid=""
  fi
  verify_by_state "${rc}"
}

while :; do
  if [ -z "${sleeper}" ]; then
    sleep "${POLL_SECS}" &
    sleeper=$!
  fi
  # Returns on whichever ends first: the rollout, a running probe, or a tick.
  wait -n
  if ! kill -0 "${rollout_pid}" 2>/dev/null; then
    finish_rollout
  fi
  if ! kill -0 "${sleeper}" 2>/dev/null; then
    sleeper=""
    if [ -z "${probe_pid}" ]; then run_probe; fi
  fi
  if [ -n "${probe_pid}" ] && ! kill -0 "${probe_pid}" 2>/dev/null; then
    probe_pid=""
    if [ -s "${state_file}" ]; then
      # shellcheck disable=SC1090
      source "${state_file}"
      : > "${state_file}"
    fi
  fi
  if [ -n "${verdict}" ]; then
    # A rollout that finished while the probe ran stands as finished.
    if ! kill -0 "${rollout_pid}" 2>/dev/null; then
      finish_rollout
    fi
    kill "${rollout_pid}" 2>/dev/null
    # It may have finished between the check above and the kill: a clean
    # exit the kill never reached is still a finished rollout.
    if wait "${rollout_pid}" 2>/dev/null; then
      exit 0
    fi
    artifact_dir="${OUTPUT_ROOT}/${NAMESPACE}--statefulset--${NAME}"
    mkdir -p "${artifact_dir}"
    printf '%s\n' "${verdict}" > "${artifact_dir}/fast-fail.reason"
    {
      printf 'fast_failed_at=%s\nworkload=statefulset/%s\nnamespace=%s\nwaited_secs=%s\ntimeout=%s\n' \
        "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "${NAME}" "${NAMESPACE}" "${SECONDS}" "${TIMEOUT}"
      printf 'reason=%s\n\n# last poll (pod container revision restarts waiting lastTerminated message)\n%s' \
        "${verdict}" "${verdict_table}"
    } > "${artifact_dir}/fast-fail.txt"
    echo "rollout-watch: FAST-FAIL statefulset/${NAME} in ${NAMESPACE} after ${SECONDS}s (not waiting out ${TIMEOUT}): ${verdict}"
    exit "${FAST_FAIL_EXIT}"
  fi
done
