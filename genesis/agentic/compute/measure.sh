#!/usr/bin/env bash
# measure.sh — D2: the developer verb that sends a measure-class a2o stage to a household
# compute provider instead of holding the dev berth (sprint plan R3/R4/R5,
# /projects/.claude-config/plans/we-ran-into-a-cryptic-robin.md). Not the `just measure`
# recipe line itself — that lives in justfile, owned by a different lane; this script IS the
# verb it execs.
#
# Sub-verbs:
#   measure.sh grant  --on jessica|adam
#   measure.sh worker --on jessica|adam
#   measure.sh <feature-path>                       a sibling device carries it, else it runs here
#   measure.sh <feature-path> --on jessica|adam [--gap <id>]      jessica: a guest on this same host
#   measure.sh status
#   measure.sh poll
#   measure.sh fixture --on jessica|adam <feature-path>
#
# v1: one feature path only (stage spec D2) — a tag expression is refused, tags reserved.
# `--on adam` refuses everywhere except as a named target this script recognizes but cannot
# act on yet: adam is a k8s pod on shem, provisioned by the operator (see the sprint plan's
# Operator items table and genesis/agentic/compute/operations.md "The grant a stage spends").
#
# MEASURE_DRY_RUN=1 prints the resolved env and, for grant/worker/<feature-path>, the exact
# command(s) it would run, without running them.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
PROVIDERS_JSON="$HERE/providers.json"
WORKSPACE_MJS="$HERE/workspace.mjs"
WORKER_MJS="$HERE/worker.mjs"
BUILD_STAGE_MJS="$HERE/stage/build-stage-task.mjs"
MEASURE_CARRY_MJS="$HERE/measure-carry.mjs"

usage() {
  cat >&2 <<'USAGE'
usage: measure.sh grant  --on jessica|adam [--renew] [--recipient <agent key>]
       measure.sh worker --on jessica|adam
       measure.sh <feature-path>
       measure.sh <feature-path> --on jessica|adam [--gap <id>]
       measure.sh status
       measure.sh poll
       measure.sh fixture --on jessica|adam <feature-path>

<feature-path> alone asks this person's other devices to run it, for a feature
listed in carried-features.json. It waits at most MEASURE_WAIT_S (default 900)
when one of them holds a grant, and runs the feature here in every other case.
A row there that needs a household uses the one of the device that runs it, and
takes this device's mesh lease only when it runs here. --on jessica is a same-host run: a guest on this device.

grant refuses to reissue while a stored grant file is already on record for
the provider — pass --renew to replace it deliberately. The validity window
always equals the rotation lifetime (MEASURE_GRANT_DAYS, default 1 day) —
never wider, or elohim-storage's compute_grants API refuses the grant.
--recipient names the agent key the capacity is granted TO (default: this
household's requester, $COMPUTE_PERFORMER). A stewarded runner (e.g. the CI
runner's hosted agent key) is granted under its own stored file
(grant-jessica-for-<key>.json), so it never replaces the requester's grant.

<feature-path> accepts either grammar: relative to genesis/a2o (e.g.
'features/dataplane/x.feature', the `just test mesh` form) or prefixed with
genesis/a2o/ or the repo root (the form a mesh scope is usually copied from);
it refuses (exit 2) before printing anything else when the resolved file
doesn't exist. The task's cpu/memory/timeout bound defaults to this pod's own
cgroup ceiling (/proc/self/cgroup + cpu.max/memory.max) — override with
MEASURE_CPU_MILLIS / MEASURE_MEMORY_BYTES / MEASURE_TIMEOUT_SECONDS.
USAGE
}

refuse() { # <exit-code> <message>...
  local code="$1"; shift
  printf 'measure: %s\n' "$*" >&2
  exit "$code"
}

# ---- providers.json reads — no hostname, URL-to-cluster, or queue name in a TASK; this is
# the requester-local roster (R11), never notarized. ------------------------------------------
provider_field() { # <name> <field> -> value on stdout, exit 1 if absent/null
  node -e '
    const fs = require("fs");
    const providers = JSON.parse(fs.readFileSync(process.argv[1], "utf8"));
    const row = providers[process.argv[2]];
    const value = row ? row[process.argv[3]] : undefined;
    if (value === undefined || value === null) process.exit(1);
    process.stdout.write(String(value));
  ' "$PROVIDERS_JSON" "$1" "$2"
}

refuse_adam_not_provisioned() { # <verb>
  local verb="$1" extra=""
  if [ "$verb" = "a measure run" ]; then
    extra=" On adam the task's resource bound comes from adam's declared slice (COMPUTE_SLICE_CPU_MILLIS / COMPUTE_SLICE_MEMORY_BYTES), never this pod's own cgroup ceiling."
  fi
  refuse 2 "--on adam refuses: adam's $verb is an operator item — a k8s pod on shem provisioned by the cluster operator (adam-compute-worker.json 'enabled', agent key, worker image digest, Secret token; see the sprint plan's Operator items table and operations.md). Nothing here can act on adam's behalf.$extra"
}

require_known_provider() { # <name> <verb>
  local name="$1" verb="$2"
  case "$name" in
    jessica) return 0 ;;
    adam) refuse_adam_not_provisioned "$verb" ;;
    *) refuse 2 "unknown provider '$name' (providers.json names: jessica, adam)" ;;
  esac
}

# ---- feature-path grammar — accept BOTH the `just measure` (repo-relative-ish) form and the
# `just test mesh` (genesis/a2o-relative) form, since a caller reasonably copies a scope
# straight out of a mesh run. build-stage-task.mjs's --feature resolves against genesis/a2o
# (D6), so an a2o-relative path is what it actually wants; this normalizes to that before the
# builder ever sees it. Refuses (exit 2, naming the resolved path) before any capacity-grant
# printing when the resolved file doesn't exist, so a typo never reaches the chmod lines.
resolve_feature_arg() { # <feature-arg> -> a2o-relative (or absolute passthrough) path on stdout
  local input="$1" resolved=""
  case "$input" in
    genesis/a2o/*)
      resolved="${input#genesis/a2o/}"
      ;;
    "$ROOT"/genesis/a2o/*)
      resolved="${input#"$ROOT"/genesis/a2o/}"
      ;;
    *)
      resolved="$input"
      ;;
  esac
  local check_path
  case "$resolved" in
    /*) check_path="$resolved" ;;
    *) check_path="$ROOT/genesis/a2o/$resolved" ;;
  esac
  [ -f "$check_path" ] || refuse 2 "feature path does not exist: $check_path (from '$input')"
  printf '%s' "$resolved"
}

# ---- no --on: ask a sibling device, else run here ---------------------------------------------
# Placed above the household block on purpose: asking reads no household, claims no berth and starts
# nothing. measure-carry.mjs does both, for a feature that needs them, only when it runs one here. A feature with no row in carried-features.json has no such path yet, so it is
# refused with the form that does exist, never sent to jessica by default.
case "${1:-}" in
  ''|grant|worker|status|poll|fixture|-h|--help) ;;
  @*|*' and '*|*' or '*|*' not '*) ;; # refused as a tag expression by cmd_run_feature
  *)
    if [[ " $* " != *" --on "* ]]; then
      feature="$(resolve_feature_arg "$1")"
      if node "$MEASURE_CARRY_MJS" --mapped "$feature"; then
        [ $# -eq 1 ] || refuse 2 "a carried feature takes no other argument than --on, got: ${*:2}"
        exec node "$MEASURE_CARRY_MJS" "$feature"
      fi
      refuse 2 "$feature is not in carried-features.json, so no other device can carry it. '--on jessica' runs it as a guest on this same host; that moves no load off this device"
    fi
    ;;
esac

# ---- household env — the same sourcing pattern `just test mesh` uses (justfile:52-58): the
# optional-binary probes inside hc-mesh.sh legitimately exit non-zero at load under `set -e`. --
set +e
# shellcheck source=/dev/null
source "$ROOT/app/elohim-app/scripts/hc-mesh.sh"
set -e
mesh_seed_env

export COMPUTE_API_URL="$STORAGE_URL"
export ELOHIM_COMPUTE_LOCAL_TOKEN="${MESH_COMPUTE_LOCAL_TOKEN:-}"
export COMPUTE_PERFORMER="$(peer_agent_key 0 matthew)"
export COMPUTE_INBOX_ROOT="${COMPUTE_INBOX_ROOT:-$ROOT/genesis/a2o/reports/compute}"

# ---- the pinned rakia executor — check the built pin first, never derive its digest from the
# stage spec's own (stale) path. -----------------------------------------------------------
PINNED_EXECUTOR="/projects/.cargo-target-pool/family/dev/elohim__rakia/debug/compute-executor"
PINNED_ARK="/projects/.cargo-target-pool/family/dev/elohim/dev/debug/ark"

resolve_executor() {
  if [ -n "${COMPUTE_EXECUTOR:-}" ] && [ -x "$COMPUTE_EXECUTOR" ]; then
    return 0 # an explicit override on the caller's own env wins
  fi
  if [ -x "$PINNED_EXECUTOR" ]; then
    export COMPUTE_EXECUTOR="$PINNED_EXECUTOR"
  elif command -v compute-executor >/dev/null 2>&1; then
    export COMPUTE_EXECUTOR="$(command -v compute-executor)"
  else
    refuse 2 "no compute-executor binary found (checked $PINNED_EXECUTOR, \$COMPUTE_EXECUTOR, then PATH) — commit rakia-executor and move the pin (genesis/data/timeline/backlog/rakia-executor-untracked-in-submodule-pin.md), or build it locally in the rakia submodule pool slot"
  fi
  export COMPUTE_RUNTIME_IMAGE="sha256:$(sha256sum "$COMPUTE_EXECUTOR" | cut -d' ' -f1)"
}

resolve_ark() {
  if [ -n "${COMPUTE_ARK:-}" ] && [ -x "$COMPUTE_ARK" ]; then
    return 0
  fi
  if [ -x "$PINNED_ARK" ]; then
    export COMPUTE_ARK="$PINNED_ARK"
  elif command -v ark >/dev/null 2>&1; then
    export COMPUTE_ARK="$(command -v ark)"
  else
    refuse 2 "no ark binary found (checked $PINNED_ARK, \$COMPUTE_ARK, then PATH)"
  fi
}

# ---- the honest resource bound — build-stage-task.mjs defaults to 2000m/2GiB/1800s, and
# compute-executor's own run-probe REFUSES a declared bound that understates the guest's real
# cgroup ceiling (no enforcement tier here to cap it down to the declared number). On the
# household stand-in (`--on jessica`, same host) the real ceiling is THIS pod's own cgroup —
# read it rather than guess it. --on adam is a different rung entirely (see
# refuse_adam_not_provisioned): its bound is adam's declared COMPUTE_SLICE_*, never this cgroup.
cgroup_path_for_self() {
  awk -F: '$1 == "0" { print $3; exit }' /proc/self/cgroup
}

derive_cpu_millis() {
  local cg cpu_max quota period
  cg="$(cgroup_path_for_self)"
  cpu_max="/sys/fs/cgroup${cg}/cpu.max"
  [ -r "$cpu_max" ] || return 1
  read -r quota period < "$cpu_max"
  if [ "$quota" = "max" ]; then
    echo "$(( $(nproc) * 1000 ))"
  else
    echo "$(( quota * 1000 / period ))"
  fi
}

derive_memory_bytes() {
  local cg mem_max value
  cg="$(cgroup_path_for_self)"
  mem_max="/sys/fs/cgroup${cg}/memory.max"
  [ -r "$mem_max" ] || return 1
  value="$(cat "$mem_max")"
  if [ "$value" = "max" ]; then
    awk '/^MemTotal:/ { printf "%d\n", $2 * 1024 }' /proc/meminfo
  else
    echo "$value"
  fi
}

# Sets MEASURE_CPU_MILLIS / MEASURE_MEMORY_BYTES / MEASURE_TIMEOUT_SECONDS (default 1500s —
# inside the 1800s verify lease with headroom for the fence) from the cgroup unless the caller
# already set them, and the matching *_SOURCE ("cgroup" | "env") for the dry-run block.
resolve_task_bounds() {
  if [ -n "${MEASURE_CPU_MILLIS:-}" ]; then
    CPU_MILLIS_SOURCE="env"
  else
    MEASURE_CPU_MILLIS="$(derive_cpu_millis)" || refuse 2 "could not derive a cpu bound from /proc/self/cgroup + cpu.max — set MEASURE_CPU_MILLIS explicitly"
    CPU_MILLIS_SOURCE="cgroup"
  fi
  if [ -n "${MEASURE_MEMORY_BYTES:-}" ]; then
    MEMORY_BYTES_SOURCE="env"
  else
    MEASURE_MEMORY_BYTES="$(derive_memory_bytes)" || refuse 2 "could not derive a memory bound from /proc/self/cgroup + memory.max — set MEASURE_MEMORY_BYTES explicitly"
    MEMORY_BYTES_SOURCE="cgroup"
  fi
  if [ -n "${MEASURE_TIMEOUT_SECONDS:-}" ]; then
    TIMEOUT_SECONDS_SOURCE="env"
  else
    MEASURE_TIMEOUT_SECONDS=1500
    TIMEOUT_SECONDS_SOURCE="cgroup"
  fi
  export MEASURE_CPU_MILLIS MEASURE_MEMORY_BYTES MEASURE_TIMEOUT_SECONDS
}

dry_run() { [ "${MEASURE_DRY_RUN:-0}" = "1" ]; }

print_env_block() {
  cat <<ENV
COMPUTE_API_URL=$COMPUTE_API_URL
ELOHIM_COMPUTE_LOCAL_TOKEN=${ELOHIM_COMPUTE_LOCAL_TOKEN:+<redacted>}
COMPUTE_PERFORMER=$COMPUTE_PERFORMER
COMPUTE_EXECUTOR=${COMPUTE_EXECUTOR:-<unresolved>}
COMPUTE_RUNTIME_IMAGE=${COMPUTE_RUNTIME_IMAGE:-<unresolved>}
COMPUTE_INBOX_ROOT=$COMPUTE_INBOX_ROOT
MESH_DIR=$MESH_DIR
ENV
}

# ---- grant --------------------------------------------------------------------------------
# The validity window MUST equal the rotation lifetime — elohim-storage/src/api/compute_grants.rs
# refuses any window longer than `rotation_ttl_days * 86400`. Both are computed from one
# variable (MEASURE_GRANT_DAYS, default 1) so they cannot drift apart again.
cmd_grant() {
  local on="" renew=0 recipient=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --on) on="$2"; shift 2 ;;
      --renew) renew=1; shift ;;
      --recipient) recipient="${2:-}"; shift 2 ;;
      *) refuse 2 "grant: unknown argument $1" ;;
    esac
  done
  [ -n "$on" ] || refuse 2 "usage: measure.sh grant --on jessica|adam [--renew] [--recipient <agent key>]"
  require_known_provider "$on" "grant issuance"
  # The recipient is who SPENDS the capacity (compute_tasks authorize: policy.recipient ==
  # task.requester). Default unchanged: this household's requester.
  local grant_stem="grant-jessica"
  if [ -z "$recipient" ]; then
    recipient="$COMPUTE_PERFORMER"
  elif [ "$recipient" != "$COMPUTE_PERFORMER" ]; then
    [[ "$recipient" =~ ^uhCAk[A-Za-z0-9_-]{48,}$ ]] \
      || refuse 2 "grant: --recipient must be a Holochain agent key (uhCAk…), got '$recipient'"
    grant_stem="grant-jessica-for-$recipient"
  fi

  local api_port index grant_dir grant_file grant_days now_iso until_iso
  api_port="$(provider_field jessica api)" || refuse 2 "providers.json has no jessica.api"
  index="$(provider_field jessica index)" || refuse 2 "providers.json has no jessica.index"
  grant_dir="$MESH_DIR/compute"
  grant_file="$grant_dir/$grant_stem.json"
  grant_days="${MEASURE_GRANT_DAYS:-1}"
  now_iso="$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  until_iso="$(date -u -d "+${grant_days} days" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || date -u -v+"${grant_days}"d +%Y-%m-%dT%H:%M:%SZ)"

  if dry_run; then
    print_env_block
    echo "[dry-run] mkdir -p $grant_dir"
    echo "[dry-run] write $grant_file: recipient=$recipient scope=measure-stage rate_per_hour=8 rotation_ttl_days=$grant_days window=$now_iso..$until_iso"
    echo "[dry-run] COMPUTE_API_URL=http://127.0.0.1:$api_port COMPUTE_PERFORMER=\$(peer_agent_key $index jessica) node $WORKSPACE_MJS grant $grant_file"
    return 0
  fi

  if [ -f "$grant_file" ] && [ "$renew" -eq 0 ]; then
    refuse 2 "a stored grant already exists for jessica at $grant_file — pass --renew to reissue it deliberately"
  fi

  mkdir -p "$grant_dir"
  cat > "$grant_file" <<JSON
{
  "recipient": "$recipient",
  "scope": "measure-stage",
  "validFrom": "$now_iso",
  "validUntil": "$until_iso",
  "bounds": {
    "epr_scope": ["*"],
    "reach_ceiling": "commons",
    "rate_per_hour": 8,
    "rotation_ttl_days": $grant_days
  }
}
JSON

  local jessica_performer grant_output grant_action_hash
  jessica_performer="$(peer_agent_key "$index" jessica)"
  [ -n "$jessica_performer" ] || refuse 2 "could not resolve jessica's own agent key (peer_agent_key $index jessica) — is the household mesh up? just mesh start"
  grant_output="$(COMPUTE_API_URL="http://127.0.0.1:$api_port" COMPUTE_PERFORMER="$jessica_performer" ELOHIM_COMPUTE_LOCAL_TOKEN="$ELOHIM_COMPUTE_LOCAL_TOKEN" node "$WORKSPACE_MJS" grant "$grant_file")"
  echo "$grant_output"
  grant_action_hash="$(node -e 'const o=JSON.parse(process.argv[1]||"{}"); process.stdout.write(o.grantActionHash||"")' "$grant_output")"
  if [ -n "$grant_action_hash" ]; then
    printf '%s' "$grant_action_hash" > "$grant_dir/$grant_stem.action-hash"
  fi
}

# ---- worker ---------------------------------------------------------------------------------
cmd_worker() {
  local on=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --on) on="$2"; shift 2 ;;
      *) refuse 2 "worker: unknown argument $1" ;;
    esac
  done
  [ -n "$on" ] || refuse 2 "usage: measure.sh worker --on jessica|adam"
  require_known_provider "$on" "worker"
  resolve_executor
  resolve_ark

  local api_port index jessica_performer worker_root
  api_port="$(provider_field jessica api)"
  index="$(provider_field jessica index)"
  jessica_performer="$(peer_agent_key "$index" jessica)"
  worker_root="$MESH_DIR/compute/worker-jessica"

  if dry_run; then
    print_env_block
    echo "[dry-run] mkdir -p $worker_root"
    echo "[dry-run] COMPUTE_API_URL=http://127.0.0.1:$api_port COMPUTE_PERFORMER=$jessica_performer COMPUTE_RUNTIME_IMAGE=$COMPUTE_RUNTIME_IMAGE COMPUTE_ARK=$COMPUTE_ARK COMPUTE_WORKER_ROOT=$worker_root node $WORKER_MJS (detached)"
    return 0
  fi

  mkdir -p "$worker_root"
  local log="$worker_root/worker.log"
  (
    COMPUTE_API_URL="http://127.0.0.1:$api_port" \
    COMPUTE_PERFORMER="$jessica_performer" \
    COMPUTE_RUNTIME_IMAGE="$COMPUTE_RUNTIME_IMAGE" \
    COMPUTE_EXECUTOR="$COMPUTE_EXECUTOR" \
    COMPUTE_ARK="$COMPUTE_ARK" \
    COMPUTE_WORKER_ROOT="$worker_root" \
    ELOHIM_COMPUTE_LOCAL_TOKEN="$ELOHIM_COMPUTE_LOCAL_TOKEN" \
    nohup node "$WORKER_MJS" >"$log" 2>&1 &
    echo $! > "$worker_root/worker.pid"
    disown
  )
  echo "worker started for jessica: pid $(cat "$worker_root/worker.pid"), log $log"
}

# ---- the chmod blast radius (operations.md "The capacity grant a provider must make") --------
# It is enumerated here because on a shared host it is a real act with a real blast radius,
# and hiding it would misstate what "the peer ran it" cost.
#
# The guest_dir_or_refuse list is more than genesis/a2o/reports/ + the three peers'
# runtime-config.toml: the household `test mesh` lane's inner `just test mesh <feature>` run
# (stage-runner.template.sh) REWRITES pre-existing, root-owned files under reports/ every run
# — a world-writable DIRECTORY does not make an existing file inside it writable (opening an
# existing file for write, `>` / writeFileSync, needs the write bit on the FILE itself). Read
# from the `test mesh` arm of the justfile: `cucumber-$profile-scoped.mjs` is regenerated
# whenever a scope is passed (justfile:~228, always true here since the guest always passes one
# feature); `reports/console/` is written directly by genesis/a2o/steps/common.steps.ts (hardcoded,
# not the lane's own `--console-dir` override — justfile:283-287); `reports/coverage-gap.json` is
# build-sprint-report.ts's own default when a caller doesn't override `--coverage-gap`.
# `reports/cucumber-report.html` (live rung H run 3) is cucumber.mjs's own `htmlReportPath`
# default — unlike `jsonReportPath`, there is no `CUCUMBER_HTML_REPORT` override anywhere in the
# justfile or stage-runner.template.sh, so the html formatter rewrites this exact path every
# single run, unconditionally (a root-owned 0644 copy throws EACCES there and the run comes back
# with an empty scenario selection). `reports/cucumber-report.json` is NOT enumerated: the guest's
# inner run always sets `CUCUMBER_JSON_REPORT` to a scratch path
# (stage-runner.template.sh:103), so cucumber.mjs's own json default is never reached in this
# lane. Any `sprint-report-*` output is a NEW file each run (run-id-suffixed), so the reports_dir
# grant alone covers it — nothing to enumerate there.
MEASURE_REPORTS_DIR="${MEASURE_REPORTS_DIR:-$ROOT/genesis/a2o/reports}"

# Tests writability the way UID 65534 actually experiences it — NOT `[ -w path ]` run as this
# script's own (usually root) euid, which bypasses the permission bits entirely and reports
# every path writable regardless. That blind spot is exactly how the previous check missed a
# root-owned 0644 file under a world-writable directory: as root, setpriv drops to the guest
# identity for a real answer; off-root (no privilege to drop), fall back to reading the mode's
# own other-write bit as the best available approximation.
guest_writable() { # <path>
  local path="$1"
  if [ "$(id -u)" = "0" ] && command -v setpriv >/dev/null 2>&1; then
    setpriv --reuid=65534 --regid=65534 --clear-groups test -w "$path"
  else
    local mode
    mode="$(stat -c '%a' "$path" 2>/dev/null)" || return 1
    case "${mode: -1}" in
      2 | 3 | 6 | 7) return 0 ;;
      *) return 1 ;;
    esac
  fi
}

# The manifest projection needs a writable parent for atomic rename. The worker grants
# access to that parent; elohim-device-runtime owns the write whenever a peer is
# enrolled in a release channel — `just mesh start`/prologue and every a2o `follow` ceremony. The
# new inode is created under the storage's umask (0644), so every enrollment silently withdraws
# the o+w grant. Re-applying the grant at hc-mesh.sh launch would not hold (the rewrite lands
# after launch), so the grant stays an explicit operator act and the preflight names why it lapsed.
explain_lapsed_grant() { # <path>
  case "$1" in
    */runtime-config.toml)
      printf 'measure: cause: %s is mode %s (rewritten %s) — elohim-storage replaces it by temp file + rename(2) on every release-channel enrollment (mesh start / prologue / a2o follow), and the new inode drops the o+w grant; re-grant with the chmod line\n' \
        "$1" "$(stat -c '%a' "$1" 2>/dev/null || echo '?')" "$(date -u -r "$1" +%Y-%m-%dT%H:%M:%SZ 2>/dev/null || echo '?')" >&2
      ;;
  esac
}

check_writable_or_refuse() { # [extra-path...] — fixture-derived write-set (build-stage-task check-delegable)
  local reports_dir="$MEASURE_REPORTS_DIR"
  # path, recursive(0|1) pairs — recursive only for console/, whose EXISTING entries (not just
  # new ones) are re-touched by common.steps.ts run after run.
  local -a targets=(
    "$reports_dir" 0
    "$reports_dir/cucumber-mesh-scoped.mjs" 0
    "$reports_dir/cucumber-report.html" 0
    "$reports_dir/console" 1
    "$reports_dir/coverage-gap.json" 0
  )
  local peer
  for peer in matthew jessica james; do
    targets+=("$MESH_DIR/$peer/runtime-config.toml" 0)
  done
  local extra
  for extra in "$@"; do
    targets+=("$extra" 0)
  done

  echo "measure: the guest (UID 65534) needs write access to:"
  local missing=0 i path recurse
  for ((i = 0; i < ${#targets[@]}; i += 2)); do
    path="${targets[$i]}"
    recurse="${targets[$((i + 1))]}"
    [ -e "$path" ] || continue # not there yet — created fresh under an already-granted parent
    guest_writable "$path" && continue
    if [ "$recurse" = "1" ]; then
      echo "  chmod -R o+w $path"
    else
      echo "  chmod o+w $path"
    fi
    echo "measure: not writable (as guest UID 65534): $path" >&2
    explain_lapsed_grant "$path"
    missing=1
  done
  [ "$missing" -eq 0 ] || refuse 2 "run the chmod lines above, then retry"
}

# ---- <feature-path> --on jessica|adam [--gap <id>] -------------------------------------------
cmd_run_feature() {
  local feature="$1"; shift
  local on="" gap=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --on) on="$2"; shift 2 ;;
      --gap) gap="$2"; shift 2 ;;
      *) refuse 2 "unknown argument $1" ;;
    esac
  done
  [ -n "$on" ] || refuse 2 "usage: measure.sh <feature-path> --on jessica|adam [--gap <id>]"
  require_known_provider "$on" "a measure run"
  [ "$on" != jessica ] || echo "measure: --on jessica is a same-host run (a guest on this device)" >&2

  # v1: one feature = one stage (stage spec D2); a tag expression is refused, tags reserved.
  case "$feature" in
    @*|*' and '*|*' or '*|*' not '*)
      refuse 2 "one stage = one feature (stage spec D2); tags reserved — got '$feature'"
      ;;
  esac
  [ -n "$feature" ] || refuse 2 "usage: measure.sh <feature-path> --on jessica|adam [--gap <id>]"
  feature="$(resolve_feature_arg "$feature")"

  # Refuse before any grant slot, chmod line or submit: the guest is an unprivileged UID and
  # cannot own or read the household's processes (build-stage-task.mjs assessDelegability).
  local assessment assess_rc=0
  assessment="$(node "$BUILD_STAGE_MJS" check-delegable --feature "$feature" --mesh-dir "$MESH_DIR")" || assess_rc=$?
  if [ "$assess_rc" -eq 3 ]; then
    node -e '
      const r = JSON.parse(process.argv[1]);
      process.stderr.write(`measure: ${r.headline}\n`);
      for (const e of r.evidence) process.stderr.write(`  evidence: genesis/a2o/${e.file}:${e.line} ${e.what}\n`);
    ' "$assessment"
    exit 2
  elif [ "$assess_rc" -ne 0 ]; then
    refuse 2 "could not assess whether $feature is delegatable (build-stage-task.mjs check-delegable exit $assess_rc)"
  fi
  local -a fixture_writable=()
  mapfile -t fixture_writable < <(node -e 'for (const p of JSON.parse(process.argv[1]).fixtureWritable) console.log(p)' "$assessment")

  resolve_executor

  local grant_dir grant_file grant_hash_file
  grant_dir="$MESH_DIR/compute"
  grant_file="$grant_dir/grant-jessica.json"
  grant_hash_file="$grant_dir/grant-jessica.action-hash"
  [ -f "$grant_file" ] || refuse 2 "no grant on record for jessica — run: measure.sh grant --on jessica"
  [ -s "$grant_hash_file" ] || refuse 2 "no grant action hash on record for jessica — run: measure.sh grant --on jessica"
  export COMPUTE_GRANT_ACTION="$(cat "$grant_hash_file")"

  local worker_pid_file="$MESH_DIR/compute/worker-jessica/worker.pid"
  if [ ! -s "$worker_pid_file" ] || ! kill -0 "$(cat "$worker_pid_file")" 2>/dev/null; then
    refuse 2 "no live worker for jessica — run: measure.sh worker --on jessica"
  fi

  local index jessica_performer feature_file feature_slug date_str out_dir
  index="$(provider_field jessica index)"
  jessica_performer="$(peer_agent_key "$index" jessica)"
  feature_file="$(basename "$feature")"
  feature_slug="${feature_file%.feature}"
  date_str="$(date -u +%Y-%m-%d)"
  out_dir="$ROOT/genesis/a2o/reports/peer-stage/$date_str/$feature_slug"

  resolve_task_bounds

  local build_cmd=(node "$BUILD_STAGE_MJS" --feature "$feature" --requester "$COMPUTE_PERFORMER" --provider "$jessica_performer" --out "$out_dir" --executor "$COMPUTE_EXECUTOR" --repo-root "$ROOT" --cpu-millis "$MEASURE_CPU_MILLIS" --memory-bytes "$MEASURE_MEMORY_BYTES" --timeout-seconds "$MEASURE_TIMEOUT_SECONDS")
  local submit_args=(submit "$out_dir/task.json" "$out_dir/stage-runner.sh" "$out_dir/$feature_file" --rung H)
  [ -n "$gap" ] && submit_args+=(--on "$gap")

  # A real, non-destructive preflight — runs under MEASURE_DRY_RUN too, so a dry run still
  # tells the truth about whether the guest is currently blocked, rather than previewing a
  # command that would refuse the moment it actually ran.
  check_writable_or_refuse "${fixture_writable[@]}"

  if dry_run; then
    print_env_block
    echo "[dry-run] task bound: cpu-millis=$MEASURE_CPU_MILLIS ($CPU_MILLIS_SOURCE) memory-bytes=$MEASURE_MEMORY_BYTES ($MEMORY_BYTES_SOURCE) timeout-seconds=$MEASURE_TIMEOUT_SECONDS ($TIMEOUT_SECONDS_SOURCE)"
    echo "[dry-run] ${build_cmd[*]}"
    echo "[dry-run] node $WORKSPACE_MJS ${submit_args[*]}"
    echo "[dry-run] node $WORKSPACE_MJS start"
    return 0
  fi

  "${build_cmd[@]}" >/dev/null

  local submit_output request_hash task_cid
  submit_output="$(node "$WORKSPACE_MJS" "${submit_args[@]}")"
  request_hash="$(node -e 'const o=JSON.parse(process.argv[1]); process.stdout.write(o.requestActionHash||"")' "$submit_output")"
  task_cid="$(node -e 'const o=JSON.parse(process.argv[1]); process.stdout.write(o.taskCid||"")' "$submit_output")"

  local lock="$COMPUTE_INBOX_ROOT/listener.lock"
  if [ ! -f "$lock" ] || ! kill -0 "$(cat "$lock" 2>/dev/null)" 2>/dev/null; then
    node "$WORKSPACE_MJS" start >/dev/null
  fi

  echo "requestActionHash: $request_hash"
  echo "taskCid: $task_cid"
  echo "inbox: $COMPUTE_INBOX_ROOT/inbox"
  echo "measure.sh status   # to check progress"
  echo "measure.sh poll     # to force a recovery pass"
}

# ---- status / poll ----------------------------------------------------------------------------
cmd_status() { node "$WORKSPACE_MJS" status; }
cmd_poll()   { node "$WORKSPACE_MJS" poll; }

# ---- fixture --on jessica|adam <feature-path> --------------------------------------------------
# Writes the PEER_STAGE_A2O_CONFIG JSON genesis/a2o/steps/compute/peer-executed-stage.steps.ts
# expects: { stageDir, requesterApi, providerApi, requesterKey, providerKey, env, timeoutSeconds }.
# Builds the stage (never submits it — that stays the live probe's own job).
cmd_fixture() {
  local on="" feature=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --on) on="$2"; shift 2 ;;
      *) feature="$1"; shift ;;
    esac
  done
  [ -n "$on" ] || refuse 2 "usage: measure.sh fixture --on jessica|adam <feature-path>"
  [ -n "$feature" ] || refuse 2 "usage: measure.sh fixture --on jessica|adam <feature-path>"
  feature="$(resolve_feature_arg "$feature")"
  require_known_provider "$on" "a fixture"
  resolve_executor

  local index jessica_performer out_dir config_path api_port
  index="$(provider_field jessica index)"
  api_port="$(provider_field jessica api)"
  jessica_performer="$(peer_agent_key "$index" jessica)"
  out_dir="$MESH_DIR/compute/fixture-stage"
  config_path="$MESH_DIR/compute/peer-stage-a2o-config.json"

  local build_cmd=(node "$BUILD_STAGE_MJS" --feature "$feature" --requester "$COMPUTE_PERFORMER" --provider "$jessica_performer" --out "$out_dir" --executor "$COMPUTE_EXECUTOR" --repo-root "$ROOT")

  if dry_run; then
    print_env_block
    echo "[dry-run] ${build_cmd[*]}"
    echo "[dry-run] write $config_path"
    return 0
  fi

  "${build_cmd[@]}" >/dev/null
  node -e '
    const fs = require("fs");
    const config = {
      stageDir: process.argv[1],
      requesterApi: process.argv[2],
      providerApi: process.argv[3],
      requesterKey: process.argv[4],
      providerKey: process.argv[5],
      env: {
        COMPUTE_API_URL: process.argv[2],
        COMPUTE_PERFORMER: process.argv[4],
        ELOHIM_COMPUTE_LOCAL_TOKEN: process.argv[6],
        COMPUTE_GRANT_ACTION: process.argv[7],
        COMPUTE_EXECUTOR: process.argv[8],
        COMPUTE_INBOX_ROOT: process.argv[9],
      },
      timeoutSeconds: 1800,
    };
    fs.writeFileSync(process.argv[10], JSON.stringify(config, null, 2) + "\n", { mode: 0o600 });
  ' "$out_dir" "$COMPUTE_API_URL" "http://127.0.0.1:$api_port" "$COMPUTE_PERFORMER" "$jessica_performer" \
    "$ELOHIM_COMPUTE_LOCAL_TOKEN" "$(cat "$MESH_DIR/compute/grant-jessica.action-hash" 2>/dev/null || echo "")" \
    "$COMPUTE_EXECUTOR" "$COMPUTE_INBOX_ROOT" "$config_path"
  echo "wrote $config_path"
}

# ---- dispatch -----------------------------------------------------------------------------
[ $# -ge 1 ] || { usage; exit 2; }
verb="$1"; shift
case "$verb" in
  grant)   cmd_grant "$@" ;;
  worker)  cmd_worker "$@" ;;
  status)  cmd_status "$@" ;;
  poll)    cmd_poll "$@" ;;
  fixture) cmd_fixture "$@" ;;
  -h|--help) usage; exit 0 ;;
  *)       cmd_run_feature "$verb" "$@" ;;
esac
