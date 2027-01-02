#!/usr/bin/env bash
# Pre-push hook: Runs project-specific checks before allowing push.
# Bypass ALL gates:        HUSKY=0 git push   (or: git push --no-verify)
# Skip ONLY sweettest:     SKIP_SWEETTEST=1 git push      (on dev pushes)
# Force sweettest:         RUN_SWEETTEST=1 git push       (on non-dev pushes)
# Force heavy gates:       FORCE_HEAVY_GATES=1 git push   (under PVC pressure)
#
# TIERED TESTING (2026-06-04): sweettest-check is an INTEGRATION-layer gate —
# it compiles the full Holochain conductor, which is high-value at the
# integration boundary and a velocity-killer on every feature push. Default:
# it runs only when the push target is dev/main (where the orchestrator also
# builds); on feature/sprint/shift pushes it is deferred with a notice. CI's
# DNA pipeline (--run-ignored all) remains the backstop either way.
# Unit-layer gates (fmt/clippy/unit tests/lint) always run.
#
# PVC-PRESSURE STRATEGY (2026-06-04): before running gates the hook reads
# genesis/agentic/pool-policy.json + df. At the soft watermark it first runs
# `cargo-pool enforce --yes` (guarded reclaim — never touches this push's
# family or any flock'd slot); at the hard ceiling it DEFERS heavy Rust gates
# with a loud DEFERRED-BY-PVC banner naming each one, instead of cold-building
# tens of GB mid-push and starving the volume. FORCE_HEAVY_GATES=1 overrides.
#
# The whole hook is one brace group, read in full before any of it runs. Bash otherwise reads a
# script from disk as it executes, so an edit to this file during a push — another session in the
# shared main tree, or the pushing session itself — lands its later lines at stale byte offsets:
# 2026-11-01, a 6352 s run with every gate PASSED died at `syntax error near unexpected token )`.
{
# Honor HUSKY=0 — git config core.hooksPath points at .husky/ directly,
# so the husky shim (which normally handles this) is not in the call path.
[ "${HUSKY-}" = "0" ] && { echo "pre-push: HUSKY=0 — skipping all gates"; exit 0; }

# The claim that a landing began with is for this hook alone (phase_l_claim): no gate runs otherwise for it.
export -n LANDING_LANE

# Treat pipe failures as the pipeline's exit code. -e is intentionally NOT
# set because many existing gate paths use `command || handle_failure`
# patterns; -u is unsafe given the optional toolchain vars (NVM_DIR etc.).
set -o pipefail

# ── Anchor Git context before gates change directory ────────────
# Git exports GIT_DIR to hooks without necessarily exporting GIT_WORK_TREE.
# With an explicit GIT_DIR, Git otherwise treats each gate's cwd as its worktree.
HOOK_WORK_TREE=$(git rev-parse --show-toplevel) || exit 1

# ── Device epr: the resolver's shell caller ─────────────────────────
# The epr a DEVICE act runs (the steward lease view berth reads, the household head landing): this
# device's landed head, through the one resolver (genesis/orchestrator/device-epr.mjs), whatever
# EPR_BIN or the session's pin names. It prints nothing when the head is unreadable, having said
# why on stderr; a checkout without the resolver, or no node, says so here. Then the old
# resolution stands, and nothing is refused.
# Session acts (readings) keep ${EPR_BIN:-epr}.
device_epr() {
  local resolved="" resolver="$HOOK_WORK_TREE/genesis/orchestrator/device-epr.mjs"
  if [ -f "$resolver" ] && command -v node >/dev/null 2>&1; then
    resolved=$(node "$resolver") || resolved=""
  else
    echo "[device-epr] resolver unavailable ($resolver or node); device acts use the PATH launcher (the session pin applies)" >&2
  fi
  [ -n "$resolved" ] || resolved="${EPR_BIN:-$(command -v epr || true)}"
  printf '%s\n' "$resolved"
}
# ── Device epr: end ─────────────────────────────────────────────────
HOOK_GIT_DIR=$(git rev-parse --absolute-git-dir) || exit 1
export GIT_WORK_TREE="$HOOK_WORK_TREE"
export GIT_DIR="$HOOK_GIT_DIR"
# ── Git context anchored ────────────────────────────────────────

# ── Gate step reading helper ────────────────────────────────────
# One collected JSON row per non-project hook leg. Every leg below either records itself when it
# runs or is filled as skipped by this same function from the EXIT chain. This table is the single
# source for both key policy and the exact read-set description. The EXIT-time finalizer makes one
# bounded native append call for the whole run; it never changes this hook's verdict.
# One id for each run of this hook, never the caller's: a landing is credited to a push by it.
GATE_READING_RUN_ID="pre-push-$(date -u +%Y%m%dT%H%M%S%NZ)-$BASHPID"
export GATE_READING_RUN_ID
GATE_READING_SEEN=""
GATE_READING_FINALIZED=""
GATE_READING_DIR=""
GATE_READING_ROWS=""
[ "${GATE_READING-}" = off ] || GATE_READING_DIR=$(mktemp -d 2>/dev/null || true)
[ -z "$GATE_READING_DIR" ] || GATE_READING_ROWS="$GATE_READING_DIR/rows.jsonl"
export GATE_READING_ROWS
# Under a push the hook owns the one append, even when its scratch file could not be made: a runner
# that sees GATE_READING_PUSH never appends on its own, and the hook reports the drop once.
GATE_READING_PUSH=1
export GATE_READING_PUSH
GATE_READING_LEGS=$'submodules\tnone\tchecked-out submodule worktrees and gitlink state\nsecurity-paydown\tnone\tpushed commit trees, origin/dev when used as fallback, working-tree policy/checker bytes, SECURITY_PAYDOWN and host Python\nrust-style\tnone\tpushed commit trees, origin/dev when used as fallback, working-tree policy bytes, Rust ownership state and host tools\ninput-policy\tnone\tthe Brit executable/capabilities, input policy, mode and device state\nfleet-roll\tnone\tpushed ref ranges/commit messages, destination objects, committed manifests/fleet policy and Node version\ndoc-cut\tnone\tpushed ref ranges, destination/pushed document blobs and commit messages, committed guard bytes and Node version\naudited-pins\tnone\tpushed ref ranges, the two pin files and every pinned file of each pushed tip, just on PATH, working-tree check bytes and Node version\nstation-check\tnone\tpushed ref ranges and their stations-file and habit-atom history, committed guard bytes, the device head epr, GATE_STATION_CHECK and Node version\nstation-tick\tnone\tpushed ref ranges and station document diffs, working-tree documents, the device head epr and its ledger reading, GATE_STATION_TICK and Node version\npackage-projections\tnone\tthe committed package tree, generated runtime projections, projector bytes and Node version\nhook-boundary-tests\tnone\tthe working-tree hook/tests, host Python/Git behavior and temporary-repository state\nhabit-register\tnone\tcommitted habit atoms/manifests, projector/library, generated register and Python version\nagentic-library-harnesses\tnone\tthe working-tree governance library/harnesses, HARNESS_JOBS, host tools and temporary-repository state\nci-ignore\tnone\tthe pushed changed-path union, committed .ci-ignore/parser bytes and Node version\nelohim-agent-test\tnone\tthe working-tree agent manifest/schema workspace, pnpm/Node and installed dependencies\nproject-selection\tnone\tworking-tree build manifests, pushed changed paths/gitlinks, Brit oracle/capability and device gate-cost state\npreflight\tnone\tselected project closures/prerequisites, working-tree policy, device/pool state and installed tools\nhumans-presences\tnone\tworking-tree human/presence sources and generated JSON, pnpm/Node and installed seeder dependencies\ncid-artifacts\tnone\tworking-tree content sources/generated twins, pnpm/Node and installed seeder dependencies\ndevice-archetypes\tnone\tworking-tree device sources/generated JSON, pnpm/Node and installed seeder dependencies\ndeployments-conformance\tnone\tworking-tree deployments/human manifests/budgets/validator, pnpm/Node and installed dependencies\nruntime-manifest-pins\tnone\tworking-tree runtime manifests/generated resources/Cargo sources, pool state and installed Rust toolchain/dependencies\naccount-packages\tnone\tworking-tree account packages/human sources/schema, pnpm/Node and installed seeder dependencies\nci-ignore-freshness\tnone\tworking-tree root compose manifest, projector/generated .ci-ignore and Python version\nepr-meta-compose\tnone\tthe pushed range, moving origin/dev, working-tree compose policy/scripts, EPR_META_ACK and host Python/Git\nt2-receipt\tnone\tpushed changed paths, working-tree mtimes/reports, device validation refs and T2_RECEIPT\nsweettest\tnone\tselected projects, push destinations and SKIP_SWEETTEST/RUN_SWEETTEST overrides\nresource-check\tnone\tdevice volume pressure, working-tree pool policy/tools, live cargo state and resource overrides\nepr-landing\tnone\tthe pushed dev head, gate selection, working-tree binaries and mutable device bin-store/head state\nark-release\tnone\tthe pushed dev head, gate selection, the ark sources, compiler target slot and mutable device bin-store/artifact/head state\nbrit-advisory\tnone\tmoving origin/dev, repository object/integrity state, Brit executable/device state and BRIT_ADVISORY\nhandover-record\tnone\tall pushed refs, gate verdicts and mutable native hand-over/device state'

gate_reading_lookup() {
  local wanted=$1 row_name row_policy row_reason
  while IFS=$'\t' read -r row_name row_policy row_reason; do
    if [ "$row_name" = "$wanted" ]; then
      GATE_READING_POLICY=$row_policy
      GATE_READING_REASON=$row_reason
      return 0
    fi
  done <<<"$GATE_READING_LEGS"
  GATE_READING_POLICY=none
  GATE_READING_REASON="leg is absent from GATE_READING_LEGS"
  return 1
}

gate_reading_json_escape_into() {
  local destination=$1 value=$2
  value=${value//\\/\\\\}
  value=${value//\"/\\\"}
  value=${value//$'\n'/\\n}
  value=${value//$'\r'/\\r}
  value=${value//$'\t'/\\t}
  printf -v "$destination" '%s' "$value"
}

gate_reading_key() {
  # Every leg is `none: <what it reads>` until it has a real closure; a key over the whole tree, or
  # one refused by any dirty file, says nothing (integrator ruling, 2026-11-24).
  GATE_READING_KEY_CHANGED=unknown
  GATE_READING_KEY="none: $3"
}

gate_step_reading() {
  # No arguments means EXIT-time fill: every leg not reached before an early exit is skipped.
  if [ "$#" -eq 0 ]; then
    [ -z "$GATE_READING_FINALIZED" ] || return 0
    local reading_name reading_policy reading_reason reading_now reading_epr reading_emit_status
    reading_now=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    while IFS=$'\t' read -r reading_name reading_policy reading_reason; do
      [ -n "$reading_name" ] || continue
      case $'\n'"$GATE_READING_SEEN"$'\n' in *$'\n'"$reading_name"$'\n'*) continue ;; esac
      gate_step_reading 0 "$reading_name" skipped 0 "$reading_now" "$reading_now" true
    done <<<"$GATE_READING_LEGS"
    GATE_READING_FINALIZED=1
    [ "${GATE_READING-}" != off ] || return 0
    if [ -z "$GATE_READING_ROWS" ] || [ ! -s "$GATE_READING_ROWS" ]; then
      echo "[gate-reading] pre-push readings dropped (scratch file was not created)" >&2
      [ -z "$GATE_READING_DIR" ] || rm -rf -- "$GATE_READING_DIR" 2>/dev/null || true
      return 0
    fi
    reading_epr="${EPR_BIN:-epr}"
    local reading_emit_err="" reading_timeout
    if reading_timeout=$(command -v gnutimeout || command -v gtimeout || command -v timeout); then
      # stdout is the verb's summary; stderr carries its one-line reason, kept for the drop line.
      reading_emit_err=$("$reading_timeout" -k 1s 5s "$reading_epr" flow reading append --from "$GATE_READING_ROWS" --root "$HOOK_WORK_TREE" 2>&1 >/dev/null)
      reading_emit_status=$?
    else
      reading_emit_status=127
    fi
    # Readings are the session's own act and stay on its epr. A session older than `flow reading`
    # has no such verb (exit 2, "unknown flow subcommand reading"): then, and only then, this
    # device's landed head is tried once (device-epr.mjs) and one line says which epr wrote them.
    if [ "$reading_emit_status" -eq 2 ] && [[ "$reading_emit_err" == *unknown*subcommand* ]]; then
      local reading_head="" reading_head_err="" reading_head_status
      reading_head=$(node "${HOOK_WORK_TREE:-.}/genesis/orchestrator/device-epr.mjs" 2>/dev/null) || reading_head=""
      if [ -n "$reading_head" ] && [ "$reading_head" != "$reading_epr" ]; then
        reading_head_err=$("$reading_timeout" -k 1s 5s "$reading_head" flow reading append --from "$GATE_READING_ROWS" --root "$HOOK_WORK_TREE" 2>&1 >/dev/null)
        reading_head_status=$?
        if [ "$reading_head_status" -eq 0 ]; then
          echo "[gate-reading] pre-push readings written by this device's head epr ($reading_head): the session's $reading_epr has no \`flow reading\`" >&2
          reading_epr=$reading_head reading_emit_status=0
        fi
      fi
    fi
    if [ "$reading_emit_status" -ne 0 ]; then
      reading_emit_err=${reading_emit_err%%$'\n'*}
      echo "[gate-reading] pre-push readings dropped (exit $reading_emit_status${reading_emit_err:+: $reading_emit_err})" >&2
    else
      local reading_shadow="" reading_shadow_status
      reading_shadow=$("$reading_timeout" -k 1s 5s "$reading_epr" flow report reading --crate-shadow \
        --run "$GATE_READING_RUN_ID" --root "$HOOK_WORK_TREE" 2>/dev/null)
      reading_shadow_status=$?
      if [ "$reading_shadow_status" -eq 0 ] && [ -n "$reading_shadow" ]; then
        printf '%s\n' "$reading_shadow"
      fi
    fi
    [ -z "$GATE_READING_DIR" ] || rm -rf -- "$GATE_READING_DIR" 2>/dev/null || true
    return 0
  fi

  local reading_status=$1 reading_name=$2 reading_outcome=$3
  local reading_seconds=$4 reading_started=$5 reading_ended=$6 reading_synthesized=${7:-false} reading_at reading_verdict
  local escaped_run escaped_step escaped_key escaped_started escaped_ended escaped_at
  case $'\n'"$GATE_READING_SEEN"$'\n' in
    *$'\n'"$reading_name"$'\n'*) return "$reading_status" ;;
  esac
  GATE_READING_SEEN="${GATE_READING_SEEN:+$GATE_READING_SEEN$'\n'}$reading_name"
  [ "${GATE_READING-}" != off ] || return "$reading_status"
  gate_reading_lookup "$reading_name"
  gate_reading_key "$reading_name" "$GATE_READING_POLICY" "$GATE_READING_REASON"
  if [ -z "$GATE_READING_ROWS" ]; then
    return "$reading_status"
  fi
  # The leg's end instant is the observation instant; do not spawn `date` again for shadow data.
  reading_at=$reading_ended
  if [ "$reading_outcome" = skipped ]; then
    reading_verdict=none
  elif [ "$reading_status" -eq 0 ]; then
    reading_verdict=green
  else
    reading_verdict=red
  fi
  gate_reading_json_escape_into escaped_run "$GATE_READING_RUN_ID"
  gate_reading_json_escape_into escaped_step "leg:$reading_name"
  gate_reading_json_escape_into escaped_key "$GATE_READING_KEY"
  gate_reading_json_escape_into escaped_started "$reading_started"
  gate_reading_json_escape_into escaped_ended "$reading_ended"
  gate_reading_json_escape_into escaped_at "$reading_at"
  printf '{"measure":"gate-step-reading@1","value":%s,"unit":"seconds","run_id":"%s","step":"%s","key":"%s","key_changed":"%s","status":"%s","outcome":"%s","waited_seconds":0,"lease_waited_seconds":0,"synthesized":%s,"started_at":"%s","ended_at":"%s","at":"%s"}\n' \
    "$reading_seconds" "$escaped_run" "$escaped_step" "$escaped_key" "$GATE_READING_KEY_CHANGED" \
    "$reading_verdict" "$reading_outcome" "$reading_synthesized" "$escaped_started" "$escaped_ended" "$escaped_at" >>"$GATE_READING_ROWS" 2>/dev/null || true
  return "$reading_status"
}
# ── Gate step reading helper end ────────────────────────────────

# ── Attested submodules checked out ─────────────────────────────
# brit, rakia and sophia declare their attested gate projects in manifests that
# live inside each submodule. A tree without them runs every gate, then the
# orchestrator gate's registry and oracle tests fail (2026-10-27: refused at
# 104 s, after eprfs had spent 5231 s). Refuse before any gate starts.
# The list: attested-list.mjs reads the destination's landed list and the pushed tip's, validated
# against .gitmodules, and requires the union. Prints one path per line; any failure is one line on
# stderr and a refusal, never a pass.
attested_submodules_list() {
  printf '%s\n' "${PUSH_LINES[@]}" |
    node "${HOOK_WORK_TREE:-.}/genesis/orchestrator/attested-list.mjs" --push-stdin --root "${HOOK_WORK_TREE:-.}"
}
attested_submodules_missing() {
  local out
  out=$(git submodule status -- "$@" 2>&1) || {
    echo "attested submodules: git submodule status failed: ${out%%$'\n'*}" >&2
    return 2
  }
  printf '%s\n' "$out" | awk '/^-/ { print $2 }'
}
# "<path> <commit>" for each one checked out at another commit than its gitlink (`+`) or conflicted
# (`U`): its manifest and bytes are not the pin's, so it is judged like an absent one (2026-11-26: a
# brit checkout older than the manifest that declares brit's gate let a pin move land ungated).
attested_submodules_moved() {
  git submodule status -- "$@" 2>/dev/null | awk '/^[+U]/ { print $2, substr($1, 2) }'
}
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
ATTESTED_LIST_OUT=$(attested_submodules_list); ATTESTED_LIST_RC=$?
ATTESTED_LIST=()
[ "$ATTESTED_LIST_RC" -ne 0 ] || mapfile -t ATTESTED_LIST <<<"$ATTESTED_LIST_OUT"
MISSING_SUBMODULES=""; ATTESTED_REFUSAL=""
if [ "$ATTESTED_LIST_RC" -ne 0 ]; then
  ATTESTED_REFUSAL="the attested list could not be resolved (see the line above)"
else
  MISSING_SUBMODULES=$(attested_submodules_missing "${ATTESTED_LIST[@]}"); ATTESTED_MISSING_RC=$?
  [ "$ATTESTED_MISSING_RC" -eq 0 ] || ATTESTED_REFUSAL="git could not read the submodule state (see the line above)"
  MISSING_SUBMODULES=$(printf '%s' "$MISSING_SUBMODULES" | xargs)
fi
READING_STATUS=0
{ [ -z "$MISSING_SUBMODULES" ] && [ -z "$ATTESTED_REFUSAL" ]; } || READING_STATUS=1
READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
# Absent ones are judged by attested_decide, once the push's change list and selection exist; the
# leg's reading is written there. Every other outcome is written and refused here, as before.
ATTESTED_MOVED=""
[ -n "$ATTESTED_REFUSAL" ] || ATTESTED_MOVED=$(attested_submodules_moved "${ATTESTED_LIST[@]}")
ATTESTED_ABSENT=$(printf '%s %s' "$MISSING_SUBMODULES" "$(printf '%s\n' "$ATTESTED_MOVED" | awk 'NF { print $1 }')" | tr -s '[:space:]' ' ')
ATTESTED_ABSENT=${ATTESTED_ABSENT# }; ATTESTED_ABSENT=${ATTESTED_ABSENT% }
ATTESTED_STARTED_S=$READING_STARTED_S; ATTESTED_STARTED_AT=$READING_STARTED_AT
[ -n "$ATTESTED_ABSENT" ] || gate_step_reading "$READING_STATUS" submodules ran \
  "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
if [ -n "$ATTESTED_REFUSAL" ]; then
  echo "[pre-push] REFUSED: $ATTESTED_REFUSAL" >&2
  gate_step_reading
  exit 1
fi
# An absent attested submodule refuses the push unless the push's own changed paths and selected
# projects make it irrelevant (gate-preflight.mjs attestedNeed, the question prep asks). The change
# list (GATE_CHANGED_FILES, GATE_NARROW_BASE) and the selection ($PROJECTS) are computed below this
# block, so the decision is made where they exist: after project selection, and before any earlier
# pass (hook_pass), where the hook runs no project and the selection is empty. The CLI prints the
# required ones on stdout and exits 3, or exits 0 with none and says on stderr which were not
# required. Any other exit, or an exit 0 that names one, is no decision: all are required.
attested_decide() {
  [ -n "$ATTESTED_ABSENT" ] || return 0
  local need rc absent=$ATTESTED_ABSENT path at pin gone=""
  # shellcheck disable=SC2086 # word lists of submodule paths and manifest keys
  need=$(node "${HOOK_WORK_TREE:-.}/genesis/orchestrator/gate-preflight.mjs" --attested-need $absent --projects $PROJECTS); rc=$?
  # Not xargs: an unmatched quote in the output would empty it, and an empty answer is a pass.
  need=$(printf '%s' "$need" | tr -s '[:space:]' ' '); need=${need# }; need=${need% }
  ATTESTED_ABSENT=""
  if [ "$rc" -eq 0 ] && [ -z "$need" ]; then
    gate_step_reading 0 submodules ran "$((SECONDS - ATTESTED_STARTED_S))" "$ATTESTED_STARTED_AT" "$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)"
    return 0
  fi
  { [ "$rc" -eq 3 ] && [ -n "$need" ]; } || need=$absent
  gate_step_reading 1 submodules ran "$((SECONDS - ATTESTED_STARTED_S))" "$ATTESTED_STARTED_AT" "$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)"
  for path in $need; do
    at=$(printf '%s\n' "$ATTESTED_MOVED" | awk -v p="$path" '$1 == p { print $2 }')
    if [ -z "$at" ]; then gone="$gone $path"; continue; fi
    pin=$(git ls-tree "${LAST_LOCAL_SHA:-HEAD}" -- "$path" 2>/dev/null | awk '{ print $3 }')
    echo "[pre-push] REFUSED: $path is checked out at ${at:0:12}, not at its pin ${pin:0:12}: its gate would be read from a manifest and bytes the push does not carry. Run: just dev prep, or git submodule update --init $path" >&2
  done
  gone=${gone# }
  [ -z "$gone" ] || echo "[pre-push] REFUSED: not checked out: $gone. Run: git submodule update --init $gone" >&2
  gate_step_reading
  exit 1
}
# A push that moves a submodule pin is judged once more, whatever is checked out (2026-11-26: a
# brit pin move landed on dev in 23 s with no gate). gate-preflight.mjs --pin-moves refuses, one line
# each, when the selection lacks the moved pin's attested gate project, or when the push names dev
# or main and the graph oracle was unavailable, so the selection was path-only. Asked only when the
# change list names a path of .gitmodules, or cannot be compared with it; any failure of the
# question is a refusal. Run once, where the selection exists (as attested_decide).
ATTESTED_PINS_JUDGED=""
attested_pins_gated() {
  [ -z "$ATTESTED_PINS_JUDGED" ] || return 0
  ATTESTED_PINS_JUDGED=1
  [ -e "${HOOK_WORK_TREE:-.}/.gitmodules" ] || return 0
  local paths
  if [ -r "${GATE_CHANGED_FILES-}" ] &&
     paths=$(git config --file "${HOOK_WORK_TREE:-.}/.gitmodules" --get-regexp '^submodule\..*\.path$' 2>/dev/null | awk '{ print $2 }') && [ -n "$paths" ]; then
    grep -Fxq -f <(printf '%s\n' "$paths") "$GATE_CHANGED_FILES" || return 0
  fi
  # shellcheck disable=SC2086 # a word list of manifest keys
  node "${HOOK_WORK_TREE:-.}/genesis/orchestrator/gate-preflight.mjs" --pin-moves --projects $PROJECTS && return 0
  echo "[pre-push] REFUSED: a submodule pin move in this push is not gated (above). Run: just dev prep, then push again" >&2
  gate_step_reading
  exit 1
}
# ── Attested submodules present ─────────────────────────────────

# Detects projects and executes typed gate recipes from build-manifest.json.
# The shared runner supplies cargo-pool/RUSTFLAGS context for native workspaces.
# Representative projects:
#   app/elohim-app/          → eslint + build + unit tests
#   doorway/                 → cargo fmt + clippy + tests
#   doorway/doorway-app/     → eslint + build
#   sophia/              → pnpm lint + typecheck + test
#   elohim/elohim-storage/   → cargo fmt + clippy + tests
#   elohim/elohim-compute/   → cargo fmt + clippy + tests
#   steward/node/            → cargo fmt + clippy + tests
#   app/elohim-library/      → tsc type-check + vitest tests
#   elohim-storybook         → Storybook 10 static build (when storybook sources or build-manifest change)
#   genesis/                 → schema validation + tests
#   schema-validate          → protocol schema seed validation (genesis/ or schema changes)
#   schema-dna               → DNA conformance check (holochain/ or schema changes)
#   schema-codegen           → verify codegen is fresh (schema changes)
#   rakia-codegen            → verify rakia generated_types.rs is fresh (rakia schema or rakia-core changes)
#   rakia-validate           → validate build-manifest.json files against rakia schema (any manifest or rakia schema change)
#   cargo-coverage           → verify every declared [[bin/bench/example]] target is covered by some manifest source glob (any Cargo.toml or build-manifest.json change)
#   manifest-hygiene         → DNA manifest hygiene schema contract (any dna.yaml / happ.yaml / manifest-hygiene test change)
#   sweettest-check          → Sweettest compile-check (any zome source or sweettest source change)
#   genesis/a2o/             → E2E lint + typecheck
#   gherkin-prepush-lint     → Parse every executable A2O feature before E2E can abort blank
#   cid-artifact-freshness   → generated CID twin matches its source .md (genesis/docs/content/elohim-protocol/ or genesis/data/lamad/content/ change)
#   genesis/orchestrator/    → Jenkinsfile linting (any *Jenkinsfile* change)
#
# There is no project-name shell switch or grep fallback: adding a local gate is
# one manifest edit, and both `just gate` and pre-push consume the same registry.

# ── Load toolchains (git hooks run in minimal shell) ────────────
export NVM_DIR="$HOME/.nvm"
[ -s "$NVM_DIR/nvm.sh" ] && . "$NVM_DIR/nvm.sh" && nvm use default --silent

# pnpm (standalone install to PNPM_HOME)
PNPM_HOME="${PNPM_HOME:-/nix/xdg/cache/pnpm}"
[ -d "$PNPM_HOME" ] && export PATH="$PNPM_HOME:$PATH"

# Supply Rustup to minimal hook environments. Preserve a configured toolchain
# order when Cargo's bin directory is already present (it can also hold just).
if [ -d "$HOME/.cargo/bin" ] && [[ ":$PATH:" != *":$HOME/.cargo/bin:"* ]]; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
# No check here acquires a toolchain: a rustup proxy whose pin is absent refuses instead of downloading.
export RUSTUP_AUTO_INSTALL=0


ZERO_SHA="0000000000000000000000000000000000000000"

# A notes ref (refs/notes/brit/* receipts) points at a notes commit whose tree is not a source
# tree: no style reach, no change detection, no gate closure applies. Every leg that iterates
# pushed refs skips it here; branch refs keep their full gating.
is_notes_ref() {
  case "$1" in refs/notes/*) return 0 ;; *) return 1 ;; esac
}

# ── Lockfile Consistency Check ────────────────────────────────────
# Catch uncommitted lockfile changes that would break CI's --frozen-lockfile
if { git diff --name-only HEAD 2>/dev/null || true; } | grep -q 'pnpm-lock.yaml'; then
  echo "WARNING: pnpm-lock.yaml has uncommitted changes"
  echo "  CI uses --frozen-lockfile and will fail if lockfile is stale."
  echo "  Run: git add pnpm-lock.yaml && git commit --amend"
fi

# ── Change Detection ──────────────────────────────────────────────

# The pushed refs, read once: the berth claims below must see them before any check runs.
PUSH_LINES=()
while read -r PUSH_LINE; do
  PUSH_LINES+=("$PUSH_LINE")
done

# ── Hand-over lane: classified once, from the raw push ────────────
# A push whose EVERY destination is refs/heads/self/<name> hands work from one of the steward's
# devices to another and moves no head anyone adopts (backlog row 9, ruling R1, step 1). It runs
# every seconds check below and no project gate, then records the hand-over (handover-record.mjs).
# Read before notes and deletions are filtered out: one notes ref, tag, protected deletion, `dev`
# destination or malformed line anywhere in the batch, in either order, is the ordinary push. Only
# field three (the destination) counts: a local branch named self/… pushed to dev is ordinary.
# The record is advisory: a dev landing of the same head demands every gate, and reads no record.
# The match is a literal prefix plus a non-empty suffix (no regex), the rule gate-cost.mjs
# isHandoverBranch and handover-record.mjs apply, so every character git permits classifies alike.
# Residual this client hook cannot see: on the receiver, a refs/heads/self/x that is a symbolic ref
# to dev would move dev; that is closed by the forge not accepting symbolic branch refs over push.
PUSH_IS_HANDOVER=""
push_is_handover() {
  local line local_ref local_sha remote_ref remote_sha extra oid='^([0-9a-f]{40}|[0-9a-f]{64})$'
  [ "${#PUSH_LINES[@]}" -gt 0 ] || return 1
  for line in "${PUSH_LINES[@]}"; do
    read -r local_ref local_sha remote_ref remote_sha extra <<<"$line"
    [ -n "$local_ref" ] && [ -z "$extra" ] || return 1
    [[ "$local_sha" =~ $oid && "$remote_sha" =~ $oid ]] || return 1
    [[ "$remote_ref" == "refs/heads/self/"?* ]] || return 1
  done
  return 0
}
push_is_handover && PUSH_IS_HANDOVER=1
# ── Hand-over lane: classified ────────────────────────────────────

# core.hooksPath is absolute, so a linked worktree's push runs the main checkout's copy of this file
# (see the Berth block). Say so when the two differ: a stale main checkout runs a stale hook, which
# for a self/ push means the full gates (the lane above does not exist there). Advisory only.
HOOK_RUNNING_COPY=$(readlink -f "${BASH_SOURCE[0]}" 2>/dev/null || echo "${BASH_SOURCE[0]}")
if [ -f "$HOOK_WORK_TREE/.husky/pre-push.bash" ] &&
   [ "$HOOK_RUNNING_COPY" != "$(readlink -f "$HOOK_WORK_TREE/.husky/pre-push.bash" 2>/dev/null)" ] &&
   ! cmp -s "$HOOK_RUNNING_COPY" "$HOOK_WORK_TREE/.husky/pre-push.bash"; then
  # The override is offered only when its launcher exists: git treats a missing hooks directory as no
  # hook at all, so following the advice without it would push a dev landing ungated.
  if [ -x "$HOOK_WORK_TREE/.husky/_/pre-push" ]; then
    printf "[pre-push] note: running %s, which differs from this checkout's .husky/pre-push.bash; to run this checkout's hook: git -c core.hooksPath='%s' push …\n" \
      "$HOOK_RUNNING_COPY" "$HOOK_WORK_TREE/.husky/_" >&2
  else
    printf "[pre-push] note: running %s, which differs from this checkout's .husky/pre-push.bash; this checkout has no executable .husky/_/pre-push — run pnpm install in it first (a hooks path without that launcher runs no hook at all)\n" \
      "$HOOK_RUNNING_COPY" >&2
  fi
fi

# ── Berth: integration claims ─────────────────────────────────────
#
# A push to dev or main lands on the branch every device of this person integrates on. It holds the
# steward-scoped `dev-integration` through berth for its LANDING only (Phase L below): the CAS
# window after the gates, never while they run. The gates' verdicts are keyed on the pushed
# closure, so a refusal at the landing loses no check; the next push reuses them. Spec
# 2026-10-23-workspaces-cooperate-as-devices-design.md §3.5; the closure-keyed landing plane
# 2026-10-29, lane β.
#
# The lease is claimed by a LANDING AGENT (phase_l_agent), forked at the landing in its own process
# group with its own hook session (class verify, ttl 600 s, renewed every ttl/3, always
# `--offline-ok`). It is that session's envelope owner from birth until it releases: the release
# comes after the push (`git push` or `brit push`) has transmitted, when this hook has exited, and a
# session envelope honours only its own live owner (berth facets never transfer), so no other
# process could release it. The
# pushing session's own lease is never taken: when that session already holds `dev-integration`,
# the hook renews it as that session and leaves it held.
#
# `--offline-ok` is the rule: when one other device is silent, berth writes the override on the
# record and the agent waits until it takes effect (at most ttl + max_skew_s + fence_margin_s,
# 660 s) before landing. That covers exactly one silent device; with two the push is refused.
#
# A pushed commit carrying `[build:edge]` (or a tag list naming edge, or `[build:all]`) deploys to
# the test fleet, and any `[build:*]` tag dispatches CI. At its landing the hook checks that no
# other holder holds `alpha-fleet` / `jenkins-dispatch` (berth owner-check); it claims neither, so a
# session that watches such a build claims it itself. Every pushed commit's message is read, so
# this checks more than the orchestrator dispatches; over-checking is the safe side. The messages
# are matched with here-strings, never a pipe: under pipefail an early-exiting `grep -q` on more
# than a pipe buffer of messages read as "no tag" (SIGPIPE).
#
# A workspace that is one of its steward's devices but has no `epr` binary is refused every push to
# dev before any gate runs: the lease view would be unreadable at the landing, and an unreadable
# view is never a free resource. A checkout with no berth refuses integration pushes. HUSKY=0
# still bypasses the whole hook.
#
# core.hooksPath is absolute (.husky/hooks-path.mjs), so a push from a linked worktree runs the MAIN
# checkout's copy of this script against the worktree: the hook on dev governs pushes to dev.
HOOK_ON_EXIT=""
HOOK_OWNER_PID=$BASHPID
hook_on_exit() {
  HOOK_EXIT_RC=$? # the hook's exit status, read by handlers that report how the push ended
  # A renewer can exit before resetting its inherited traps; only this shell owns the claims.
  [ "$BASHPID" = "$HOOK_OWNER_PID" ] || return 0
  local handler
  for handler in $HOOK_ON_EXIT; do
    "$handler"
  done
}
trap hook_on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_step_reading"

# ── Read-shadow push ledger ─────────────────────────────────────
# One append-only shadow budget ledger belongs to this push when the read-shadow or the grade
# shadow (GATE_GRADE) is on. The read-shadow and the Jenkins shadow draw on it; the grade has its
# own budget per gate (GATE_GRADE_BUDGET_MS) and does not. Every gate-runner child inherits the same path; an
# unavailable scratch path is left unreadable so runners fail closed instead of silently restoring
# one budget per process. With both knobs off no ledger is made.
if [ "${GATE_READ_SHADOW:-on}" != "off" ] || [ "${GATE_GRADE:-shadow}" != "off" ]; then
  GATE_READ_SHADOW_SCRATCH=$(mktemp -d 2>/dev/null || true)
  if [ -n "$GATE_READ_SHADOW_SCRATCH" ]; then
    GATE_READ_SHADOW_LEDGER="$GATE_READ_SHADOW_SCRATCH/spent-ms"
    : >"$GATE_READ_SHADOW_LEDGER" 2>/dev/null || true
  else
    GATE_READ_SHADOW_LEDGER="$HOOK_WORK_TREE/.gate-read-shadow-ledger-unavailable-$BASHPID"
  fi
  gate_remove_read_shadow_ledger() {
    [ -z "$GATE_READ_SHADOW_SCRATCH" ] || {
      rm -f -- "$GATE_READ_SHADOW_LEDGER"
      rmdir -- "$GATE_READ_SHADOW_SCRATCH" 2>/dev/null || true
    }
  }
  HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_read_shadow_ledger"
  export GATE_READ_SHADOW_LEDGER
fi
# ── Read-shadow push ledger end ─────────────────────────────────

# Fence observation has its own push budget. Its reads must never
# consume the time reserved for grading or the existing closure shadows.
unset GATE_FENCE_SCOPE_LEDGER
if [ "${GATE_FENCE_SCOPE:-shadow}" != off ]; then
  if GATE_FENCE_SCOPE_LEDGER=$(mktemp 2>/dev/null); then
    # `|| true`: under errexit a failed removal would become the exit of the push.
    gate_remove_fence_ledger() { rm -f -- "$GATE_FENCE_SCOPE_LEDGER" || true; }
    HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_fence_ledger"
  else
    GATE_FENCE_SCOPE_LEDGER="$HOOK_WORK_TREE/.gate-fence-ledger-unavailable-$BASHPID"
  fi
  export GATE_FENCE_SCOPE_LEDGER
fi

BERTH_BIN="$HOOK_WORK_TREE/genesis/agentic/bin/berth"
BERTH_TTL_S="${BERTH_PREPUSH_TTL_S:-600}"

# The lane probe (backlog row 224): before any check or gate, a push to dev or main asks berth
# whether a claim on dev-integration would be confirmed now (`berth claim dev-integration --ready`:
# it reads the peer view as `berth status` does and writes no lease, override, session or channel
# record; it ends within 15 s and the hook kills it at 20 s). Its verdict `cannot` names an admitted sibling that is exchanging (a head folded
# here within freshness_s) but does not acknowledge this device's head within confirm_wait_s + 2 s
# (join 8, 2026-12-06: such a sibling kept the landing unconfirmed after ~19 min of gates, twice).
# A 15 s observation does not decide a claim made after the gates, so by default the hook only prints
# it. BERTH_PREPUSH_LANE_PROBE: warn (default: print and continue) | refuse (stop the push before any
# gate on that verdict) | off (no probe). The hook acts on the verdict only when berth exits 3 AND
# prints LANE_PROBE_MARKER as its last stdout line, byte for byte; exit 3 without it (berth uses exit 3
# elsewhere) is "no verdict" and the push continues. A held lane, a silent sibling or a view it could
# not read prints a line and continues; Phase L decides at the landing. A hand-over push (every
# destination under refs/heads/self/) has no dev/main target and never runs it.
LANE_PROBE_MARKER="lane-ready@1 verdict=cannot resource=dev-integration"
berth_lane_probe() {
  local mode="${BERTH_PREPUSH_LANE_PROBE:-warn}" out err errf rc started verdict=""
  case "$mode" in
    off) return 0 ;;
    refuse | warn) ;;
    *)
      echo "[pre-push] lane probe: BERTH_PREPUSH_LANE_PROBE=$mode is not warn|refuse|off; reading it as warn"
      mode=warn
      ;;
  esac
  started=$(date +%s)
  errf=$(mktemp) || errf=/dev/null
  # GNU timeout where both are installed (see phase_l_agent): its KILL reaches the whole group.
  out=$("$(command -v gnutimeout || command -v gtimeout || command -v timeout)" -k 2 18 \
    "$BERTH_BIN" claim dev-integration --ready --ttl "$BERTH_TTL_S" 2>"$errf")
  rc=$?
  err=$(cat "$errf" 2>/dev/null)
  [ "$errf" = /dev/null ] || rm -f "$errf"
  # The verdict is the LAST stdout line, compared byte for byte; anywhere else it is no verdict.
  if [ "$rc" -eq 3 ] && [ -n "$out" ] && [ "$(tail -n 1 <<<"$out")" = "$LANE_PROBE_MARKER" ]; then
    verdict=cannot
    out=$(sed '$d' <<<"$out")
  fi
  [ -z "$out" ] || printf '%s\n' "$out" | sed 's/^/[pre-push] lane probe: /'
  [ -z "$err" ] || printf '%s\n' "$err" | sed 's/^/[pre-push] lane probe: /'
  case "$rc" in
    0) return 0 ;;
    3)
      if [ -z "$verdict" ]; then
        echo "[pre-push] lane probe: probe gave no verdict (berth exit 3 without its verdict line); the push continues and the landing decides"
        return 0
      fi
      if [ "$mode" = warn ]; then
        echo "[pre-push] lane probe: dev-integration would not be confirmed now (above); continuing (BERTH_PREPUSH_LANE_PROBE=warn) — the claim after the gates decides, and refuses if that sibling still does not acknowledge"
        return 0
      fi
      echo "[pre-push] REFUSED before any gate ($(($(date +%s) - started))s): dev-integration would not be confirmed now (above). Nothing was run. Restart that device's peer daemon, or wait and push again; BERTH_PREPUSH_LANE_PROBE=warn pushes anyway."
      exit 1
      ;;
    *)
      echo "[pre-push] lane probe: not judged (berth exit $rc); the push continues and the landing decides"
      return 0
      ;;
  esac
}

BERTH_TARGETS=""
BERTH_MESSAGES=""
for PUSH_LINE in "${PUSH_LINES[@]}"; do
  read -r _ B_LOCAL B_REMOTE_REF B_REMOTE <<<"$PUSH_LINE"
  case "$B_REMOTE_REF" in
    refs/heads/dev | refs/heads/main) ;;
    *) continue ;;
  esac
  BERTH_TARGETS="$BERTH_TARGETS ${B_REMOTE_REF#refs/heads/}"
  [ "$B_LOCAL" = "$ZERO_SHA" ] && continue
  if [ "$B_REMOTE" != "$ZERO_SHA" ] && git cat-file -e "$B_REMOTE^{commit}" 2>/dev/null; then
    BERTH_MESSAGES="$BERTH_MESSAGES$(git log --format=%B "$B_REMOTE..$B_LOCAL" 2>/dev/null)"$'\n'
  else
    BERTH_MESSAGES="$BERTH_MESSAGES$(git log --format=%B "$B_LOCAL" --not --remotes 2>/dev/null)"$'\n'
  fi
done

BERTH_WATCHED=""
if [ -n "$BERTH_TARGETS" ]; then
  if [ ! -x "$BERTH_BIN" ]; then
    echo "[pre-push] REFUSED: this push needs dev-integration; restore executable $BERTH_BIN."
    exit 1
  fi
  # berth's own `no epr` rule, before any gate: a device's lease view is read through epr.
  BERTH_DEVICE_KEY="${ELOHIM_DEVICE_KEY_FILE:-${XDG_CONFIG_HOME:-$HOME/.config}/elohim/device/ed25519.seed}"
  BERTH_EPR="$(device_epr)"
  if [ -f "$BERTH_DEVICE_KEY" ] && [ ! -x "$BERTH_EPR" ]; then
    echo "[pre-push] REFUSED: epr is required before any gate — run: epr device arrive, or set EPR_BIN=<path>"
    exit 1
  fi
  # A pre-revision Berth can mistake a frozen lane for an ordinary lease.
  if [ -f "$BERTH_DEVICE_KEY" ]; then
    if ! capabilities=$("$BERTH_BIN" capabilities --json) ||
       ! node -e 'process.exit(JSON.parse(require("fs").readFileSync(0, "utf8")).lane_presence === 1 ? 0 : 1)' <<<"$capabilities" 2>/dev/null; then
      echo "[pre-push] REFUSED: update Berth to a version supporting lane presence v1 before landing."
      exit 1
    fi
  fi
  # Check before the lane probe or gate recording can recreate a missing device log.
  if [ -f "$BERTH_DEVICE_KEY" ] && [[ " $BERTH_TARGETS " == *" dev "* ]]; then
    CHANNEL_COMMON=$(git rev-parse --path-format=absolute --git-common-dir) || exit 1
    CHANNEL_ROOT=$HOOK_WORK_TREE
    if [ "${CHANNEL_COMMON##*/}" = .git ]; then CHANNEL_ROOT=${CHANNEL_COMMON%/.git}; fi
    CHANNEL_LOG="$CHANNEL_ROOT/.eprfs/status/flows.jsonl"
    if [ ! -f "$CHANNEL_LOG" ] || [ ! -r "$CHANNEL_LOG" ]; then
      # The device may serve another checkout. The native lease reader follows that binding.
      if ! "$BERTH_EPR" peer leases --root "$CHANNEL_ROOT" --json >/dev/null; then
        echo "[pre-push] REFUSED: the device's flow store $CHANNEL_LOG is unreachable — run: epr peer status, restore the served log and restart epr peer serve"
        exit 1
      fi
    fi
  fi
  if [ -z "$PUSH_IS_HANDOVER" ]; then
    # This brief is advisory. Only the existing lane claim decides settlement.
    timeout 8 "$BERTH_EPR" flow presence --brief --root "${CHANNEL_ROOT:-$HOOK_WORK_TREE}" 2>/dev/null ||
      echo "[pre-push] work brief unavailable. Continue with the lane probe."
    berth_lane_probe
  fi
  # The orchestrator's own tag grammar (genesis/orchestrator/commit-tag-parser.mjs): [build:a,b-c].
  if grep -qiE '\[build:([a-z,-]*,)?(edge|all)(,[a-z,-]*)?\]' <<<"$BERTH_MESSAGES"; then
    BERTH_WATCHED="$BERTH_WATCHED alpha-fleet"
  fi
  if grep -qiE '\[build:[a-z,-]+\]' <<<"$BERTH_MESSAGES"; then
    BERTH_WATCHED="$BERTH_WATCHED jenkins-dispatch"
  fi
fi
# ── Berth: claims taken ───────────────────────────────────────────

# ── Phase L: land in the CAS window ───────────────────────────────
#
# Every successful exit of this hook from here on goes through hook_pass. For a push to dev/main
# it then:
#   1. claims dev-integration through the landing agent (or renews the pushing session's own lease
#      and leaves it held);
#   2. checks that no watcher holds alpha-fleet / jenkins-dispatch;
#   3. fetches the remote's tip and lands only as a fast-forward of it, judged on commit ancestry.
#      A moved tip releases the lease, rebases the candidate in place, re-gates it and refuses
#      "push again": one round, never a loop;
#   4. hands the landing to the agent, which waits for the real push (git or brit) to finish, reads the
#      remote back, releases by generation token and appends one line to
#      <git-common-dir>/landing/settle.log, and for a landing the id of this push before it.
# The parent talks to the agent through a FIFO (`land <sha> <push pid|-> <target> <git|brit|unknown>
# <push start time|->` or
# `release <why>`; EOF before `land` means release now) and reads a status file the agent appends
# (`say`/`berth` lines to print, then `held <claimed_at> <claim s>` or `refused <rc>`).
PHASE_L_REMOTE="${1:-origin}"
PHASE_L_STARTED=""
PHASE_L_DONE=""
PHASE_L_SIGNAL=""
PHASE_L_KEPT=""
PHASE_L_DIR=""
PHASE_L_AGENT=""
PHASE_L_FD=""
PHASE_L_LOG=""
PHASE_L_CONSUMED=0
PHASE_L_FINAL=""
PHASE_L_HELD_AT=""
PHASE_L_BASE=""
PHASE_L_LAND_SHA=""
PHASE_L_LAND_TARGET=""

phase_l_refuse() {
  echo "$1"
  PHASE_L_DONE=refused
  exit 1
}

phase_l_nap() {
  sleep "$1" </dev/null >/dev/null 2>&1 &
  wait "$!"
}

# max_skew_s fence_margin_s confirm_wait_s from the steward channel policy (berth's own defaults).
phase_l_channel() {
  timeout -k 5 10 node -e '
    let c = {};
    try { c = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8")).berth.channel || {}; } catch {}
    const n = (v, d) => (Number.isInteger(v) && v >= 0 ? v : d);
    console.log(n(c.max_skew_s, 30), n(c.fence_margin_s, 30), n(c.confirm_wait_s, 10));
  ' "$HOOK_WORK_TREE/genesis/agentic/pool-policy.json" 2>/dev/null || echo "30 30 10"
}

phase_l_rfc3339() {
  date -u -d "@$1" +%Y-%m-%dT%H:%M:%SZ
}

# ---- the landing agent (runs detached; stdout/stderr go to settle.log) ----

phase_l_agent_say() { # kind, text (one status line per text line)
  local kind=$1 line
  while IFS= read -r line; do
    [ -n "$line" ] && printf '%s %s\n' "$kind" "$line" >>"$PHASE_L_STATUS"
  done <<<"$2"
}

# Every subprocess the agent runs is bounded and killed if it ignores TERM (`timeout -k`). Berth calls
# take at most BERTH_PREPUSH_CALL_S (60) and reads PHASE_L_READ_S (30), and none STARTS unless it
# and its PHASE_L_KILL_S (5) KILL escalation end by the agent's deadline (PHASE_L_DEADLINE); the
# release (60 s) and unmoor (10 s), each plus the 5 s KILL, run after it, once (phase_l_agent_end).
phase_l_agent_bound() { # seconds → that, cut so call + KILL end by the deadline; 1 = no time left
  local s=$1 left
  if [ -n "${PHASE_L_DEADLINE-}" ]; then
    left=$((PHASE_L_DEADLINE - $(date +%s) - PHASE_L_KILL_S))
    [ "$left" -ge 1 ] || return 1
    [ "$left" -ge "$s" ] || s=$left
  fi
  echo "$s"
}

phase_l_agent_claim() {
  local b
  b=$(phase_l_agent_bound "$PHASE_L_CALL_S") || {
    PHASE_L_OUT="dev-integration: not renewed: the landing agent's deadline has passed"
    return 124
  }
  PHASE_L_OUT=$("$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" "$b" "$BERTH_BIN" claim dev-integration --class verify --ttl "$BERTH_TTL_S" --offline-ok \
    --note "pre-push to${BERTH_TARGETS} for $PHASE_L_FOR" 2>&1)
}

# Read this session's steward verdict without touching its mooring, lease or crossing ledger. Exit
# 0 means effective for this session, 1 means not yet effective/unreadable, and 3 is terminal.
phase_l_agent_check() {
  local b
  b=$(phase_l_agent_bound "${PHASE_L_READ_S:-30}") || {
    PHASE_L_OUT="dev-integration: WAITING — the landing agent's deadline has passed"
    return 124
  }
  PHASE_L_OUT=$("$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" "$b" "$BERTH_BIN" claim dev-integration --check \
    --session "$ELOHIM_SESSION_ID" --class verify --ttl "$BERTH_TTL_S" 2>&1)
}

# The hard deadline, enforced from outside: TERM the agent when it is passed (its trap then releases
# once), and KILL it PHASE_L_GRACE_S (100) later. Restarted with the new deadline at the hand-over.
phase_l_agent_watchdog() { # agent pid, deadline (unix s), its start time (a reused pid is another process)
  local agent=$1 at=$2 start=${3-} sig=TERM
  trap - EXIT TERM INT HUP
  exec {PHASE_L_IN}<&- </dev/null >/dev/null 2>&1
  while kill -0 "$agent" 2>/dev/null && [ "$(phase_l_proc_start "$agent")" = "$start" ]; do
    if [ "$(date +%s)" -ge "$at" ]; then
      kill -"$sig" "$agent" 2>/dev/null
      [ "$sig" = TERM ] || exit 0
      sig=KILL at=$(($(date +%s) + ${PHASE_L_GRACE_S:-100}))
    fi
    sleep 1
  done
}

phase_l_agent_watch() { # deadline: (re)start the watchdog on this agent
  [ -z "$PHASE_L_WATCHDOG" ] || kill "$PHASE_L_WATCHDOG" 2>/dev/null
  PHASE_L_DEADLINE=$1
  # Both are read here: the background child would expand $BASHPID to its own pid, and could look only
  # after this agent has gone.
  local agent=$BASHPID start
  start=$(phase_l_proc_start "$agent")
  phase_l_agent_watchdog "$agent" "$1" "$start" &
  PHASE_L_WATCHDOG=$!
}

# TERM, INT, HUP or EXIT before the agent has ended: release (and unmoor) exactly once, then exit.
# A signal that arrives while the release is under way lets it finish.
phase_l_agent_on_signal() { # name
  [ -z "$PHASE_L_ENDED" ] || return 0
  if [ -n "$PHASE_L_SHA" ]; then
    phase_l_agent_end "settle $PHASE_L_SHA unconfirmed $PHASE_L_TARGET= tool=${PHASE_L_TOOL:-unknown} reason=terminated:$1"
  else
    phase_l_agent_end "release terminated:$1"
  fi
  exit 0
}

# True when berth refused because `epr peer leases` gave no answer within berth's own limit (10 s). On
# 2026-12-30 (shem, load 24 to 34) that read took 5.5 to 10.4 s, and a push whose gates had all passed
# was refused twice on it. Berth has decided nothing then: no device was seen to hold the lane, and none
# was seen not to. The phrase is `_run_peer_leases`'s in genesis/agentic/bin/berth. A refusal with an
# override on the record, and a renewal that was written, begin otherwise and are not matched.
PHASE_L_VIEW_TRIES=5
PHASE_L_VIEW_RETRY_S="${BERTH_PREPUSH_VIEW_RETRY_S:-5}"
phase_l_view_unread() { # berth output
  grep -q '^[a-z0-9-]*: REFUSED — the steward lease view did not answer' <<<"$1"
}

# Ask berth from the hook itself, again while the lease view does not answer. Sets PHASE_L_ASKED to the
# last answer; returns its rc.
phase_l_ask() { # berth arguments
  local rc unread=0
  PHASE_L_ASKED=$("$BERTH_BIN" "$@" 2>&1)
  rc=$?
  while [ "$rc" -ne 0 ] && phase_l_view_unread "$PHASE_L_ASKED" && [ "$unread" -lt "$PHASE_L_VIEW_TRIES" ]; do
    unread=$((unread + 1))
    echo "[pre-push] Phase L: the lease view did not answer in time; asking again ($unread of $PHASE_L_VIEW_TRIES)"
    phase_l_nap "$PHASE_L_VIEW_RETRY_S"
    PHASE_L_ASKED=$("$BERTH_BIN" "$@" 2>&1)
    rc=$?
  done
  return "$rc"
}

# A claim that retries while berth's store lock is busy. 2026-11-24, reproduced three times:
# "berth: epr session: REFUSED lock-timeout: store lock remained busy for 5s" on a renew (or on
# the re-claim when an override took effect) stopped a push whose gates had all passed. A busy lock
# is not a refusal: try again 3 more times, BERTH_PREPUSH_RENEW_RETRY_S (default 2) apart. Any
# other answer, or a fourth lock-timeout, is returned as before. Sets PHASE_L_OUT; returns berth's rc.
# A lease view that did not answer is no answer either (phase_l_view_unread): asked again up to 5 more
# times, BERTH_PREPUSH_VIEW_RETRY_S (default 5) apart. An unread lease never counts as held or free.
phase_l_agent_claim_patient() {
  local rc tries=0 unread=0
  phase_l_agent_claim
  rc=$?
  while [ "$rc" -ne 0 ] && phase_l_view_unread "$PHASE_L_OUT" && [ "$unread" -lt "$PHASE_L_VIEW_TRIES" ] &&
        phase_l_agent_bound "$PHASE_L_VIEW_RETRY_S" >/dev/null; do
    unread=$((unread + 1))
    phase_l_agent_say say "[pre-push] Phase L: the lease view did not answer in time; asking again ($unread of $PHASE_L_VIEW_TRIES)"
    sleep "$PHASE_L_VIEW_RETRY_S" </dev/null
    phase_l_agent_claim
    rc=$?
  done
  while [ "$rc" -ne 0 ] && [[ "$PHASE_L_OUT" == *lock-timeout* ]] && [ "$tries" -lt 3 ] &&
        phase_l_agent_bound "${BERTH_PREPUSH_RENEW_RETRY_S:-2}" >/dev/null; do
    tries=$((tries + 1))
    phase_l_agent_say say "[pre-push] Phase L: the store lock was busy; retrying ($tries of 3)"
    sleep "${BERTH_PREPUSH_RENEW_RETRY_S:-2}" </dev/null
    phase_l_agent_claim
    rc=$?
  done
  return "$rc"
}

# True when berth refused only because another device had not acknowledged the claim in time
# (`unconfirmed: <device> …`, berth's steward_reason and _settle_steward), with no override on the record.
# Berth has then withdrawn the claim: nothing is held, and the next claim is a new one. A lane that is held
# reads `held by …`. With this device's own daemon down no claim can be acknowledged, so that is no such answer.
phase_l_agent_unconfirmed() {
  grep -q '^dev-integration: REFUSED — unconfirmed: ' <<<"$PHASE_L_OUT" && ! phase_l_agent_overridden &&
    [[ "$PHASE_L_OUT" != *"(this device's peer daemon is not running"* ]]
}

# The landing's first claim. On 2027-01-01 a push whose eleven gates had passed was refused because one
# device took longer than berth's 10 s to acknowledge, and the next push ran gates again. So an unconfirmed
# claim is made again here, up to BERTH_PREPUSH_CONFIRM_TRIES (5) more times, BERTH_PREPUSH_CONFIRM_RETRY_S
# (5) apart. None starts later than PHASE_L_CONFIRM_S (120) after the first: phase_l_await waits that much
# longer than the lease time, and an override wait may still follow. Any other answer, or the last
# refusal, is returned as it is. Renewals do not come here: berth keeps the lease of an unconfirmed one.
# Returns berth's rc, or 2 with PHASE_L_WHY set when the hook went away between two tries.
phase_l_agent_claim_first() {
  local rc again=0 tries=${BERTH_PREPUSH_CONFIRM_TRIES:-5} every=${BERTH_PREPUSH_CONFIRM_RETRY_S:-5} last
  [[ "$tries" =~ ^[0-9]+$ ]] || tries=5
  [[ "$every" =~ ^[0-9]+$ ]] || every=5
  last=$(($(date +%s) + ${PHASE_L_CONFIRM_S:-120}))
  phase_l_agent_claim_patient
  rc=$?
  while [ "$rc" -eq 3 ] && phase_l_agent_unconfirmed && [ "$again" -lt "$tries" ] &&
        [ $(($(date +%s) + every)) -le "$last" ] && phase_l_agent_bound "$every" >/dev/null; do
    again=$((again + 1))
    phase_l_agent_say say "[pre-push] Phase L: another device has not confirmed the lane yet; claiming it again in ${every}s ($again of $tries)"
    phase_l_agent_listen "$every" || return 2
    phase_l_agent_claim_patient
    rc=$?
  done
  return "$rc"
}

phase_l_agent_token() {
  if [[ "$PHASE_L_OUT" =~ claimed_at=([0-9]+([.][0-9]+)?) ]]; then
    PHASE_L_CA="${BASH_REMATCH[1]}"
  fi
}

phase_l_agent_overridden() {
  [[ "$PHASE_L_OUT" == *"— override on the record"* ]]
}

# One renew. 0 = still held (a new generation is recorded), 1 = refused outright.
phase_l_agent_renew() {
  local rc
  PHASE_L_RENEW_EFFECTIVE=""
  phase_l_agent_claim_patient
  rc=$?
  if [ "$rc" -eq 0 ]; then
    phase_l_agent_token
    PHASE_L_RENEWED_AT=$(date +%s)
    PHASE_L_RENEW_EFFECTIVE=1
    return 0
  fi
  if { [ "$rc" -eq 3 ] && phase_l_agent_overridden; } ||
     { [ "$rc" -eq 1 ] && [[ "$PHASE_L_OUT" == "dev-integration: renewed here, but "* ]]; }; then
    PHASE_L_RENEWED_AT=$(date +%s)
    return 0
  fi
  # berth answered no: this session no longer holds the lease, so nothing is released for it. A
  # timeout, a passed deadline, a busy store lock or an unread lease view is no answer: the lease may
  # still be ours.
  if [ "$rc" -ne 124 ] && [ "$rc" -ne 137 ] && [[ "$PHASE_L_OUT" != *lock-timeout* ]] &&
     ! phase_l_view_unread "$PHASE_L_OUT"; then
    PHASE_L_NOT_HELD=1
  fi
  phase_l_agent_say berth "$PHASE_L_OUT"
  phase_l_agent_say say "[pre-push] REFUSED: renewing dev-integration while it waited to land was refused (above). The push stops."
  printf 'lost renew refused\n' >>"$PHASE_L_STATUS"
  return 1
}

# Wait one step for the parent: 0 = nothing came, 2 = it asked or went away (PHASE_L_WHY set).
# The wait and the read are apart, and the read has no time limit. A read with one can end inside a
# line, even one written whole, or after its newline (bash 5.2): the request is then lost, the hook is
# gone after it, and the lease is released while the push still transfers. `read -t 0` takes nothing;
# it says that a line or the end is there. The parent writes each line with one printf, far below
# PIPE_BUF, so the read that follows does not wait.
phase_l_agent_listen() {
  local line rc=0 tries=$(($1 * 5))
  until read -r -t 0 -u "$PHASE_L_IN"; do
    [ -z "$PHASE_L_WHY" ] || return 2
    [ "$tries" -gt 0 ] || return 0
    tries=$((tries - 1))
    phase_l_nap 0.2
  done
  read -r -u "$PHASE_L_IN" line || rc=$?
  if [ "$rc" -eq 0 ]; then
    case "$line" in
      land\ *) read -r _ PHASE_L_SHA PHASE_L_PUSH PHASE_L_TARGET PHASE_L_TOOL PHASE_L_PUSH_AT <<<"$line"; return 2 ;;
      release\ *) PHASE_L_WHY="${line#release }"; return 2 ;;
    esac
    return 0
  fi
  PHASE_L_WHY="hook gone" # EOF: every writer closed
  return 2
}

# After the hand-over: 0 when the hook has taken the push back (PHASE_L_WHY set), so nothing is pushed.
# The hook's end is the ordinary case then, and says nothing.
phase_l_agent_taken_back() {
  local line
  [ -z "$PHASE_L_DEAF" ] || return 1
  read -r -t 0 -u "$PHASE_L_IN" || return 1
  read -r -u "$PHASE_L_IN" line || { PHASE_L_DEAF=1; return 1; }
  [[ "$line" == release\ * ]] || return 1
  PHASE_L_WHY="${line#release }"
}

# What berth's last answer said of the override (backlog row 224): which devices the claim waits on
# (every `unconfirmed: <did>` it named), which of them it never saw a head of (`<did> never seen`, or
# `no head held here` in its wait line: the override then counts from the claim, not a sighting), and
# when the override takes effect. A later effective time for one device is a new sighting of it.
# Sets PHASE_L_WAIT_DEVS, PHASE_L_WAIT_NEVER (space lists), PHASE_L_WAIT_AT (unix s) and counts the
# moves in PHASE_L_WAIT_MOVES; the deadline refusal reads them.
phase_l_agent_sighting() {
  local at="" did
  for did in $(grep -oE 'unconfirmed: did:key:[A-Za-z0-9]+' <<<"$PHASE_L_OUT" | sed 's/^unconfirmed: //'); do
    [[ " $PHASE_L_WAIT_DEVS " == *" $did "* ]] || PHASE_L_WAIT_DEVS="${PHASE_L_WAIT_DEVS:+$PHASE_L_WAIT_DEVS }$did"
  done
  for did in $PHASE_L_WAIT_DEVS; do
    if grep -qF -- "$did never seen" <<<"$PHASE_L_OUT" ||
      grep -qE -- "$did to acknowledge our seq [0-9]+ \([^)]*; no head held here\)" <<<"$PHASE_L_OUT"; then
      [[ " $PHASE_L_WAIT_NEVER " == *" $did "* ]] || PHASE_L_WAIT_NEVER="${PHASE_L_WAIT_NEVER:+$PHASE_L_WAIT_NEVER }$did"
    fi
  done
  if [[ "$PHASE_L_OUT" =~ override_at_ms=([0-9]+) ]]; then
    at=$((BASH_REMATCH[1] / 1000))
  elif [[ "$PHASE_L_OUT" =~ override\ effective\ at\ ([0-9TZ:-]+) ]]; then
    at=$(date -u -d "${BASH_REMATCH[1]}" +%s 2>/dev/null) || at=""
  fi
  [ -n "$at" ] || return 0
  if [ -n "$PHASE_L_WAIT_AT" ] && [ "$at" -gt "$PHASE_L_WAIT_AT" ]; then
    PHASE_L_WAIT_MOVES=$((PHASE_L_WAIT_MOVES + 1))
  fi
  PHASE_L_WAIT_AT=$at
}

# The refusal at the end of the override wait. One device named: that device, how long ago it was
# last seen (or that it was never seen) and that each sighting moved the override. Several named: all
# of them, with no age or time put on any one, since berth's override time belongs to one of them.
# The delay stated is the override's own (ttl + max_skew_s + fence_margin_s), not this wait's bound.
phase_l_agent_override_refusal() { # waited seconds
  local delay=$((BERTH_TTL_S + PHASE_L_SKEW + PHASE_L_MARGIN)) n=0 did who seen="" moved
  for did in $PHASE_L_WAIT_DEVS; do n=$((n + 1)); done
  moved="an offline override takes effect ${delay}s (ttl + max_skew_s + fence_margin_s) after the sibling was last seen, and each sighting moves it out"
  if [ "$n" -eq 0 ]; then
    who="a sibling berth did not name"
  elif [ "$n" -gt 1 ]; then
    who="$n siblings ($(sed 's/ /, /g' <<<"$PHASE_L_WAIT_DEVS")); an override covers one silent sibling"
  else
    who="$PHASE_L_WAIT_DEVS"
    if [[ " $PHASE_L_WAIT_NEVER " == *" $who "* ]]; then
      seen=", never seen by this device"
      moved="no head of it was ever seen, so an offline override takes effect ${delay}s (ttl + max_skew_s + fence_margin_s) after the claim, and a first sighting would move it out"
    elif [ -n "$PHASE_L_WAIT_AT" ]; then
      seen=", last seen $(( $(date +%s) - (PHASE_L_WAIT_AT - delay) ))s ago"
      if [ "${PHASE_L_WAIT_MOVES:-0}" -gt 0 ]; then
        moved="each sighting of it moved the override out (${PHASE_L_WAIT_MOVES} times; last effective at $(phase_l_rfc3339 "$PHASE_L_WAIT_AT"))"
      fi
    fi
  fi
  PHASE_L_OUT="[pre-push] REFUSED: the override did not take effect within $1s: it waited on ${who}${seen}; ${moved}. The override covers a sibling that stays silent, not one still exchanging: restart that device's peer daemon, or wait. Nothing was pushed."
}

# berth refused the claim with an override on the record: observe it read-only until it is effective,
# then renew once to confirm (R-K). The ordinary ttl/3 renewal remains. 0 = held, 2 = the parent
# asked or went away, else berth's refusal.
phase_l_agent_override_wait() {
  local start now until_s deadline next poll_at poll_s min_poll ms="" rc step
  start=$(date +%s)
  PHASE_L_WAIT_DEVS="" PHASE_L_WAIT_NEVER="" PHASE_L_WAIT_AT="" PHASE_L_WAIT_MOVES=0
  phase_l_agent_sighting
  [[ "$PHASE_L_OUT" =~ override_at_ms=([0-9]+) ]] && ms="${BASH_REMATCH[1]}"
  phase_l_agent_token
  # An override covers a silent sibling. When our own daemon cannot announce
  # the claim, keep its generation for phase_l_agent_end and refuse the transfer.
  if [[ "$PHASE_L_OUT" == *"(this device's peer daemon is not running: start it with epr peer serve)"* ]]; then
    phase_l_agent_say say "[pre-push] Phase L: this device's peer daemon is down — run: epr peer serve"
    return 3
  fi
  until_s=$((start + PHASE_L_MAX))
  if [ -n "$ms" ] && [ $((ms / 1000)) -lt "$until_s" ]; then
    until_s=$((ms / 1000))
  fi
  [ "$until_s" -ge "$start" ] || until_s=$start
  deadline=$((start + PHASE_L_MAX + 2 * (PHASE_L_CW + 1) + 2))
  phase_l_agent_say berth "$PHASE_L_OUT"
  phase_l_agent_say say "[pre-push] Phase L: override on the record; effective at $(phase_l_rfc3339 "$until_s") — waiting $((until_s - start))s"
  next=$((start + PHASE_L_INTERVAL))
  poll_s=${BERTH_OVERRIDE_POLL_S:-10}
  [[ "$poll_s" =~ ^[0-9]+$ ]] || poll_s=10
  min_poll=$PHASE_L_CW
  [ "$min_poll" -ge 1 ] || min_poll=1
  [ "$poll_s" -ge "$min_poll" ] || poll_s=$min_poll
  poll_at=$((start + poll_s))
  while :; do
    now=$(date +%s)
    if [ "$now" -ge "$deadline" ]; then
      phase_l_agent_override_refusal "$((now - start))"
      return 3
    fi
    if [ "$now" -ge "$next" ]; then
      phase_l_agent_renew || return 3
      phase_l_agent_sighting
      if [ "$PHASE_L_RENEW_EFFECTIVE" = 1 ]; then
        phase_l_agent_say say "[pre-push] Phase L: the claim became effective $(( $(date +%s) - start ))s into the override wait; proceeding (override not needed)"
        return 0
      fi
      next=$(($(date +%s) + PHASE_L_INTERVAL))
      poll_at=$(($(date +%s) + poll_s))
      continue
    fi
    if [ "$now" -ge "$poll_at" ]; then
      phase_l_agent_check
      rc=$?
      phase_l_agent_sighting
      if [ "$rc" -eq 0 ]; then
        phase_l_agent_claim_patient
        rc=$?
        if [ "$rc" -eq 0 ]; then
          phase_l_agent_token
          if [ "$(date +%s)" -lt "$until_s" ]; then
            phase_l_agent_say say "[pre-push] Phase L: the claim became effective $(( $(date +%s) - start ))s into the override wait; proceeding (override not needed)"
          fi
          return 0
        fi
        # The renew path's rule: "renewed here, but ..." (exit 1, the record written, its fold late)
        # still holds the lease. The read-only check already read effective for this session.
        if [ "$rc" -eq 1 ] && [[ "$PHASE_L_OUT" == "dev-integration: renewed here, but "* ]]; then
          phase_l_agent_say berth "$PHASE_L_OUT"
          phase_l_agent_say say "[pre-push] Phase L: the claim is effective and its confirming renew was written; proceeding"
          PHASE_L_RENEWED_AT=$(date +%s)
          return 0
        fi
        phase_l_agent_overridden || return "$rc"
        phase_l_agent_token
        phase_l_agent_sighting
      elif [ "$rc" -eq 3 ]; then
        return 3
      fi
      poll_at=$(($(date +%s) + poll_s))
      continue
    fi
    step=$((deadline - now))
    [ "$step" -le $((next - now)) ] || step=$((next - now))
    [ "$step" -le $((poll_at - now)) ] || step=$((poll_at - now))
    [ "$step" -le 5 ] || step=5
    phase_l_agent_listen "$step"
    [ $? -eq 2 ] && return 2
  done
}

# CD-key-moves: after the settle line is written, hand this push's reuse candidates to one detached
# re-execution (genesis/orchestrator/landing-reexec.mjs) when the push landed on dev; otherwise drop
# them. Nothing waits on it and it holds no lease. Its one answer goes to <landing>/reexec.log,
# replaced each landing, never to settle.log, whose last line stays the settle line.
phase_l_reexec_after() { # settle result
  [ -n "${GATE_REEXEC_CANDIDATES:-}" ] || return 0
  if [ "$1" != landed ] || [ "$PHASE_L_TARGET" != dev ] || [ "${GATE_REEXEC:-off}" != on ]; then
    rm -f -- "$GATE_REEXEC_CANDIDATES"
    return 0
  fi
  local log detach=()
  log="$(dirname "$(dirname "$GATE_REEXEC_CANDIDATES")")/reexec.log"
  command -v setsid >/dev/null 2>&1 && detach=(setsid)
  "${detach[@]}" env "${sample_session[@]}" node "$HOOK_WORK_TREE/genesis/orchestrator/landing-reexec.mjs" \
    --candidates "$GATE_REEXEC_CANDIDATES" --landed "$PHASE_L_SHA" --root "$HOOK_WORK_TREE" \
    --result "$1" --target "$PHASE_L_TARGET" </dev/null >"$log" 2>&1 &
  return 0
}

# The push record (Push record, below) of a push that landed on dev says so: `brit push` leaves the local
# origin/dev where it was. The file is never made here: a push that ended has none.
phase_l_push_record_after() { # settle result
  [ "$1" = landed ] && [ "$PHASE_L_TARGET" = dev ] && [ -f "${GATE_PUSH_RECORD:-}" ] || return 0
  printf '\nlanded - {"commit":"%s"}\n' "$PHASE_L_SHA" >>"$GATE_PUSH_RECORD" || true
}

# GATE_CONFLICTS=shadow|on: what reached this device since a green was reused is compared with it
# (genesis/orchestrator/gate-late-news.mjs), in a process of its own that nothing waits for.
late_news_start() {
  case "${GATE_CONFLICTS:-off}" in shadow | on) ;; *) return 0 ;; esac
  [ -f "$HOOK_WORK_TREE/genesis/orchestrator/gate-late-news.mjs" ] || return 0
  "$(command -v gnutimeout || command -v gtimeout || command -v timeout || echo timeout)" -k 1 10 \
    env "${sample_session[@]}" node "$HOOK_WORK_TREE/genesis/orchestrator/gate-late-news.mjs" start --root "$HOOK_WORK_TREE" </dev/null >&2 || true
}

# After a landing on dev: this device's epr reads the forge and keeps its tip, for a landing on a day when the forge
# gives no answer (`epr flow landing move --forge-away`). epr alone writes it down. It gives each of its steps a time
# and ends what it started, so the time here is longer: it is for an epr that hangs, whose git could outlive it.
# This runs last, with the lane given back, and nothing depends on it.
phase_l_keep_tip() { # settle result
  [ "$1" = landed ] && [ "$PHASE_L_TARGET" = dev ] && [ "$PHASE_L_SHA" != none ] && [ -n "${BERTH_EPR:-}" ] || return 0
  "$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" 120 "$BERTH_EPR" flow landing forge-tip --root "$HOOK_WORK_TREE" --ref refs/heads/dev >/dev/null 2>&1 </dev/null
  return 0
}

phase_l_agent_end() { # what happened, optional confirmed landing; runs once
  local out released=ok held_s released_at elsewhere=""
  [ -z "$PHASE_L_ENDED" ] || return 0
  PHASE_L_ENDED=1
  # Said before the lane is given back: a hook that has the agent's word but not acted on it yet reads
  # this too, and it holds the status file open, so also when the directory is gone.
  [ -z "$PHASE_L_SHA" ] || printf 'settled %s\n' "${2:-no}" >>"$PHASE_L_STATUS"
  if [ -n "$PHASE_L_NOT_HELD" ]; then
    released=not-held
  elif [ -n "$PHASE_L_CA" ]; then
    out=$("$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" 60 "$BERTH_BIN" release dev-integration --session "$ELOHIM_SESSION_ID" \
      --expected-claimed-at "$PHASE_L_CA" 2>&1) || released="failed:${out//$'\n'/ }"
  fi
  "$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" 10 "$BERTH_BIN" unmoor --session "$ELOHIM_SESSION_ID" >/dev/null 2>&1
  released_at=$(date +%s)
  held_s=$((released_at - ${PHASE_L_HELD_FROM:-released_at}))
  [ "${2:-}" != landed ] || phase_l_record_landed_intent
  # The push that landed the commit, for gate-fence-count.mjs. It has a line of its own before the settle
  # line, because a reader matches the settle line from end to end. `elsewhere` is a remote not named
  # `origin`, whose dev the rule is about; the remote itself is not written, an address may hold a password.
  [ "$PHASE_L_REMOTE" = origin ] || elsewhere=" elsewhere"
  [ "${2:-}" != landed ] || printf 'push %s landed %s%s\n' "${GATE_READING_RUN_ID-}" "$PHASE_L_SHA" "$elsewhere"
  printf '%s %s held=%ss released=%s\n' "$(phase_l_rfc3339 "$released_at")" "$1" \
    "$held_s" "$released"
  phase_l_reexec_after "${2:-}"
  phase_l_push_record_after "${2:-}"
  # Before a hand-over the hook still reads the verdict from this directory and removes it itself.
  [ -z "$PHASE_L_SHA" ] || rm -rf "$PHASE_L_AGENT_DIR"
  [ -z "$PHASE_L_WATCHDOG" ] || kill "$PHASE_L_WATCHDOG" 2>/dev/null
  # Before a hand-over the hook starts it itself.
  [ -z "$PHASE_L_SHA" ] || late_news_start
  phase_l_keep_tip "${2:-}"
  # Last act of the landing agent, after release and the last possible lazy open.
  # Older epr versions refuse the assertion. A stopped close is retried by session gc.
  if [[ -n "${BERTH_EPR:-}" && "${ELOHIM_SESSION_OWNER_PID:-}" == "$BASHPID" &&
        "${ELOHIM_SESSION_ID:-}" == pre-push-* && "$released" != failed:* ]]; then
    "$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" 30 "$BERTH_EPR" session close \
      --expect-session "$ELOHIM_SESSION_ID" </dev/null >/dev/null 2>&1 || :
  fi
}

phase_l_agent() { # dir, session, for whom
  local rc principal out now remote result
  set +m # the hook forked this agent under job control; its own children need none
  unset TMOUT # an inherited one would put a time limit on every read
  # Ubuntu ships GNU timeout as gnutimeout alongside uutils. Its group KILL
  # closes pipes inherited by a TERM-ignoring grandchild before the lease deadline.
  PHASE_L_TIMEOUT=$(command -v gnutimeout || command -v gtimeout || command -v timeout)
  PHASE_L_AGENT_DIR=$1
  PHASE_L_STATUS="$1/status"
  PHASE_L_FOR=$3
  PHASE_L_CA=""
  PHASE_L_WHY=""
  PHASE_L_DEAF=""
  PHASE_L_SHA=""
  PHASE_L_TOOL=""
  PHASE_L_PUSH_AT=""
  PHASE_L_RENEWED_AT=""
  PHASE_L_HELD_FROM=""
  PHASE_L_DEADLINE=""
  PHASE_L_WATCHDOG=""
  PHASE_L_ENDED=""
  PHASE_L_NOT_HELD=""
  PHASE_L_KILL_S=${PHASE_L_KILL_S:-5}
  PHASE_L_CALL_S=${BERTH_PREPUSH_CALL_S:-60}
  trap 'phase_l_agent_on_signal EXIT' EXIT
  trap 'phase_l_agent_on_signal TERM' TERM
  trap 'phase_l_agent_on_signal INT' INT
  trap 'phase_l_agent_on_signal HUP' HUP
  # The parent's own end of the FIFO is not ours to hold: EOF must mean the parent is gone.
  exec {PHASE_L_FD}>&-
  exec {PHASE_L_IN}<"$1/fifo"
  # This process is the envelope owner of the session it holds the lease with (see Berth block).
  # Restore the gate caller's session only for the detached child after lease release.
  local -a sample_session=(-u ELOHIM_SESSION_ID -u ELOHIM_SESSION_OWNER_PID)
  if [[ -v ELOHIM_SESSION_ID ]]; then sample_session+=("ELOHIM_SESSION_ID=$ELOHIM_SESSION_ID"); fi
  if [[ -v ELOHIM_SESSION_OWNER_PID ]]; then sample_session+=("ELOHIM_SESSION_OWNER_PID=$ELOHIM_SESSION_OWNER_PID"); fi
  export ELOHIM_SESSION_ID="$2" ELOHIM_SESSION_OWNER_PID="$BASHPID"
  read -r PHASE_L_SKEW PHASE_L_MARGIN PHASE_L_CW <<<"$(phase_l_channel)"
  PHASE_L_MAX="${BERTH_PREPUSH_OVERRIDE_MAX_S:-$((BERTH_TTL_S + PHASE_L_SKEW + PHASE_L_MARGIN))}"
  PHASE_L_INTERVAL=$((BERTH_TTL_S / 3))
  [ "$PHASE_L_INTERVAL" -ge 1 ] || PHASE_L_INTERVAL=1
  # Before the hand-over: the override wait's own bound plus PHASE_L_PRE_S (600) for the hook's checks.
  phase_l_agent_watch $(($(date +%s) + PHASE_L_MAX + 2 * (PHASE_L_CW + 1) + 2 + ${PHASE_L_PRE_S:-600}))
  principal=$("$PHASE_L_TIMEOUT" -k 5 10 git config user.email || "$PHASE_L_TIMEOUT" -k 5 10 git config user.name || id -un)
  # $BASHPID inside $(…) would name the substitution's subshell, not this agent.
  if ! out=$("$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" "$PHASE_L_CALL_S" "$BERTH_BIN" moor --session "$2" --pid "$ELOHIM_SESSION_OWNER_PID" --runtime git-hook \
      --principal "$principal" --task "landing for $3" 2>&1); then
    phase_l_agent_say berth "$out"
    printf 'refused 4\n' >>"$PHASE_L_STATUS"
    phase_l_agent_end "refused moor"
    return
  fi
  now=$(date +%s)
  phase_l_agent_claim_first
  rc=$?
  if [ -n "$PHASE_L_WHY" ]; then
    printf 'refused 130\n' >>"$PHASE_L_STATUS"
    phase_l_agent_end "release ${PHASE_L_WHY} (before the lane was confirmed)"
    return
  fi
  if [ "$rc" -eq 3 ] && phase_l_agent_overridden; then
    phase_l_agent_override_wait
    rc=$?
    if [ "$rc" -eq 2 ]; then
      printf 'refused 130\n' >>"$PHASE_L_STATUS"
      phase_l_agent_end "release ${PHASE_L_WHY} (during the override wait)"
      return
    fi
  fi
  if [ "$rc" -ne 0 ]; then
    phase_l_agent_say berth "$PHASE_L_OUT"
    printf 'refused %s\n' "$rc" >>"$PHASE_L_STATUS"
    phase_l_agent_end "refused claim rc=$rc"
    return
  fi
  phase_l_agent_token
  phase_l_agent_say berth "$PHASE_L_OUT"
  PHASE_L_HELD_FROM=$(date +%s)
  PHASE_L_RENEWED_AT=$PHASE_L_HELD_FROM
  printf 'held %s %s\n' "$PHASE_L_CA" "$((PHASE_L_HELD_FROM - now))" >>"$PHASE_L_STATUS"
  # Held: renew while the parent checks, until it hands the landing over or lets go.
  local next=$((PHASE_L_HELD_FROM + PHASE_L_INTERVAL))
  while :; do
    phase_l_agent_listen 1
    [ $? -eq 2 ] && break
    if [ "$(date +%s)" -ge "$next" ]; then
      phase_l_agent_renew || { PHASE_L_WHY="renew refused"; break; }
      next=$(($(date +%s) + PHASE_L_INTERVAL))
    fi
  done
  if [ -z "$PHASE_L_SHA" ]; then
    phase_l_agent_end "release ${PHASE_L_WHY}"
    return
  fi
  # A device that slept can ask after the lease has run out. The word below says that the lane is held,
  # so an overdue renewal comes first; when berth refuses it, the hook reads `lost` in place of the word.
  if [ "$(date +%s)" -ge "$next" ]; then
    phase_l_agent_renew || { phase_l_agent_end "release renew refused"; return; }
    next=$(($(date +%s) + PHASE_L_INTERVAL))
  fi
  PHASE_L_TOOL=${PHASE_L_TOOL:-unknown}
  [[ "$PHASE_L_PUSH" =~ ^[0-9]+$ ]] || PHASE_L_TOOL=unknown
  # One limit on waiting for the transfer, known pusher or not: PHASE_L_LIMIT_S (3600 s) from the
  # hand-over, renewing every ttl/3. Then one deadline, PHASE_L_SETTLE_S (120 s) later, by which the
  # remote reads end and no call starts after it. The watchdog TERMs the agent at that deadline if it
  # is still running; its trap releases (60 s) and unmoors (10 s), each plus 5 s to KILL, and the
  # watchdog KILLs it 100 s after the TERM. Worst case: the agent is gone 3600 + 120 + 100 = 3820 s
  # after the hand-over, having attempted the release by about 3720 + 2 + 65 s.
  local limit
  limit=$(($(date +%s) + ${PHASE_L_LIMIT_S:-3600}))
  phase_l_agent_watch $((limit + ${PHASE_L_SETTLE_S:-120}))
  printf 'landing %s\n' "$PHASE_L_SHA" >>"$PHASE_L_STATUS" # the hook lets the push go only after this
  if [ "$PHASE_L_TOOL" = unknown ]; then
    phase_l_agent_observe "$limit"
    return
  fi
  # Handed over: wait for the real push (`git push` or `brit push`, pid AND start time, so a reused
  # pid is never waited on) to finish, still renewing. Accepted, inherited from the git path: a push
  # that outlives the limit (or a refused renew) is released without proof that its transfer stopped;
  # it is then recorded as unconfirmed, never as did-not-land.
  local why=""
  while phase_l_alive "$PHASE_L_PUSH" "$PHASE_L_PUSH_AT"; do
    phase_l_agent_taken_back
    [ -z "$PHASE_L_WHY" ] || { why=$PHASE_L_WHY; break; }
    [ "$(date +%s)" -lt "$limit" ] || { why=limit; break; }
    sleep 0.5
    if [ "$(date +%s)" -ge "$next" ]; then
      phase_l_agent_renew || { why=$(phase_l_agent_renew_why); break; }
      next=$(($(date +%s) + PHASE_L_INTERVAL))
    fi
  done
  if [ -z "$why" ] || ! phase_l_alive "$PHASE_L_PUSH" "$PHASE_L_PUSH_AT"; then
    phase_l_agent_settle "tool=$PHASE_L_TOOL" exited
  else
    case "$why" in
      limit) phase_l_agent_settle "tool=$PHASE_L_TOOL wait=limit" push-still-running ;;
      renewal-*) phase_l_agent_settle "tool=$PHASE_L_TOOL" "$why" ;;
      *) phase_l_agent_settle "tool=$PHASE_L_TOOL" "push-still-running:$why" ;;
    esac
  fi
}

# Read the target on the remote: 0 and PHASE_L_REMOTE_SHA (empty = no such ref) when the remote
# answered; 1 when it did not, after <tries> reads PHASE_L_READ_RETRY_S (2 s) apart, each bounded at
# PHASE_L_READ_S (30 s) and by the deadline, killed PHASE_L_KILL_S after TERM. A failed read is no
# answer: its empty output never stands for "no such ref".
phase_l_agent_read_remote() { # tries
  local try out rc sha name
  PHASE_L_REMOTE_SHA=""
  local b
  for ((try = 1; try <= $1; try++)); do
    b=$(phase_l_agent_bound "${PHASE_L_READ_S:-30}") || break
    out=$("$PHASE_L_TIMEOUT" -k "$PHASE_L_KILL_S" "$b" \
      git ls-remote "$PHASE_L_REMOTE" "refs/heads/$PHASE_L_TARGET" 2>/dev/null)
    rc=$?
    if [ "$rc" -eq 0 ]; then
      # Git also names each ref that ends like this one.
      while IFS=$'\t' read -r sha name; do
        [ "$name" != "refs/heads/$PHASE_L_TARGET" ] || PHASE_L_REMOTE_SHA=$sha
      done <<<"$out"
      return 0
    fi
    [ "$try" -lt "$1" ] || break
    sleep "${PHASE_L_READ_RETRY_S:-2}"
  done
  return 1
}

phase_l_agent_landed() { # remote sha (from a read that answered)
  { [ "$PHASE_L_SHA" = none ] && [ -z "$1" ]; } || [ "$1" = "$PHASE_L_SHA" ]
}

# Why a renewal failed: refused by berth (this session no longer holds the lease), or unanswered.
phase_l_agent_renew_why() {
  if [ -n "$PHASE_L_NOT_HELD" ]; then echo renewal-refused; else echo renewal-unanswered; fi
}

# The settle line. landed only on an answer that holds the landing sha; did-not-land only on an
# answer that holds another sha after the pusher is known to have exited; anything else is
# unconfirmed with its reason (remote-unreadable, push-still-running[:why], …).
phase_l_record_landed_intent() {
  [ -n "${LANDING_OWN_CHANGE:-}" ] && [ "$PHASE_L_TARGET" = dev ] && [ "$PHASE_L_SHA" = "$LIVE_DEV_SHA" ] || return 0
  node "$HOOK_WORK_TREE/genesis/orchestrator/landing-intent.mjs" --head "$PHASE_L_SHA" \
    --root "$HOOK_WORK_TREE" --settle "$GATE_LANDING_INTENT" --change "$LANDING_OWN_CHANGE" >&2
}

phase_l_agent_settle() { # "tool=… [wait=…]", exited | reason-when-not-landed
  local result reason=""
  if phase_l_agent_read_remote "${PHASE_L_READ_TRIES:-3}"; then
    if phase_l_agent_landed "$PHASE_L_REMOTE_SHA"; then
      result=landed
    elif [ "$2" = exited ]; then
      result=did-not-land
    else
      result=unconfirmed reason=$2
    fi
  else
    result=unconfirmed reason=remote-unreadable
    [ "$2" = exited ] || reason="$2,remote-unreadable"
  fi
  phase_l_agent_end "settle $PHASE_L_SHA $result $PHASE_L_TARGET=${PHASE_L_REMOTE_SHA:0:12} $1${reason:+ reason=$reason}" "$result"
}

# No pushing process was identified, so no exit can say when the transfer ended. Read the remote every
# BERTH_PREPUSH_OBSERVE_S (2 s), renewing the lease every ttl/3 as the known-pusher path does, until
# it answers with the landing sha (landed … wait=observed) or the same limit (unconfirmed … wait=limit).
# did-not-land is never written here: the push may still be transferring.
phase_l_agent_observe() { # limit
  local now left why=""
  while :; do
    phase_l_agent_taken_back
    [ -z "$PHASE_L_WHY" ] || { why=$PHASE_L_WHY; break; }
    now=$(date +%s)
    [ "$now" -lt "$1" ] || break
    if phase_l_agent_read_remote 1 && phase_l_agent_landed "$PHASE_L_REMOTE_SHA"; then
      phase_l_agent_end "settle $PHASE_L_SHA landed $PHASE_L_TARGET=${PHASE_L_REMOTE_SHA:0:12} tool=unknown wait=observed" landed
      return
    fi
    now=$(date +%s)
    left=$(($1 - now))
    [ "$left" -gt 0 ] || break
    [ "$left" -le "${BERTH_PREPUSH_OBSERVE_S:-2}" ] || left=${BERTH_PREPUSH_OBSERVE_S:-2}
    sleep "$left"
    if [ "$(date +%s)" -ge "$next" ]; then
      phase_l_agent_renew || { why=$(phase_l_agent_renew_why); break; }
      next=$(($(date +%s) + PHASE_L_INTERVAL))
    fi
  done
  if [ -z "$why" ]; then
    phase_l_agent_settle "tool=unknown wait=limit" no-pusher-identified
  else
    phase_l_agent_settle "tool=unknown wait=stopped" "$why"
  fi
}

# ---- the hook's side ----

# Where the hook reads what the agent says: the file it opened, from its beginning, also when an agent
# that has settled has removed it.
phase_l_heard() {
  local open=/proc/self/fd/${PHASE_L_HEAR:-none}
  if [ -r "$open" ]; then cat "$open"; else cat "$PHASE_L_DIR/status"; fi 2>/dev/null
}

phase_l_await() { # print the agent's lines until its verdict; PHASE_L_FINAL = that verdict
  local lines i alive bound
  bound=$(($(date +%s) + BERTH_TTL_S + 2 * (PHASE_L_CW + 1) + 120))
  while :; do
    alive=1
    kill -0 "$PHASE_L_AGENT" 2>/dev/null || alive=""
    mapfile lines < <(phase_l_heard)
    for ((i = PHASE_L_CONSUMED; i < ${#lines[@]}; i++)); do
      [[ "${lines[i]}" == *$'\n' ]] || break # the agent is still writing it
      lines[i]=${lines[i]%$'\n'}
      PHASE_L_CONSUMED=$((i + 1))
      case "${lines[i]}" in
        say\ *) printf '%s\n' "${lines[i]#say }" ;;
        berth\ *) printf '%s\n' "${lines[i]#berth }" >&2 ;;
        *) PHASE_L_FINAL="${lines[i]}"; return 0 ;;
      esac
    done
    [ -n "$alive" ] || { PHASE_L_FINAL="refused agent-exited"; return 0; }
    [ "$(date +%s)" -lt "$bound" ] || { PHASE_L_FINAL="refused no-verdict"; return 0; }
    phase_l_nap 0.2
  done
}

phase_l_reap() {
  local i
  for ((i = 0; i < 150; i++)); do
    kill -0 "$PHASE_L_AGENT" 2>/dev/null || return 0
    sleep 0.1
  done
  echo "[pre-push] Phase L: the landing agent did not finish releasing within 15s; see $PHASE_L_LOG" >&2
}

phase_l_release_now() { # why
  [ -n "$PHASE_L_AGENT" ] || return 0
  printf 'release %s\n' "$1" >&"$PHASE_L_FD" 2>/dev/null
  phase_l_reap
  PHASE_L_AGENT=""
}

# True when berth's refusal text says the lease is fenced by a silent device. Berth gives no distinct
# exit code (3 also means held by another device); the phrase is formatted by `steward_reason` in
# genesis/agentic/bin/berth and pinned by genesis/agentic/berth_test.py. Change both together.
phase_l_fenced_reason() { # berth output
  grep -q 'self-demoted: no head from' <<<"$1"
}

phase_l_claim() {
  local show kept lane whom out rc session
  local -a expect=()
  # The pushing session's own lease: renewed as that session and left held. It keeps the note it has, by
  # which landing-dev.mjs knows a lease of its own again. That program names the claim that its landing began
  # with in LANDING_LANE. Its push goes out under that claim or not at all, so none is given back or made here.
  show=$("$BERTH_BIN" session-show 2>/dev/null) || show=""
  read -r kept lane whom < <(LANDING_LANE="${LANDING_LANE:-}" node -e '
    let j = {};
    try { j = JSON.parse(require("fs").readFileSync(0, "utf8")); } catch {}
    const lease = j && j.leases && j.leases["dev-integration"];
    const begun = process.env.LANDING_LANE;
    console.log(lease ? 1 : 0, begun && Number(lease && lease.claimed_at) !== Number(begun) ? "other" : "same", (j && j.mooring && j.mooring.session) || "-");
  ' <<<"$show" 2>/dev/null || echo "0 other -")
  if [ -n "${LANDING_LANE:-}" ] && [ "$lane" != same ]; then
    phase_l_refuse "[pre-push] REFUSED: this session does not hold dev-integration by the claim that this landing began with. Your gates are recorded; run the same landing again."
  fi
  if [ "${kept:-0}" = 1 ]; then
    # Berth itself refuses any other claim than the named one, under the lock that writes it.
    [ -z "${LANDING_LANE:-}" ] || expect=(--expect "$LANDING_LANE")
    phase_l_ask claim dev-integration --class verify --ttl "$BERTH_TTL_S" --offline-ok "${expect[@]}"
    rc=$?
    out=$PHASE_L_ASKED
    [ -n "$out" ] && printf '%s\n' "$out" >&2
    if [ "$rc" -eq 0 ] || { [ "$rc" -eq 1 ] && grep -q '^dev-integration: renewed here, but ' <<<"$out"; }; then
      # What berth answers has to name that claim too. A renewal that it could not announce names no time.
      if [ -n "${LANDING_LANE:-}" ] && ! awk -v begun="$LANDING_LANE" 'match($0, /claimed_at=[0-9.]+/) && substr($0, RSTART + 11, RLENGTH - 11) + 0 != begun + 0 { exit 1 }' <<<"$out"; then
        phase_l_refuse "[pre-push] REFUSED: dev-integration was lost and claimed anew just now, so another landing may have come between. Your gates are recorded; run the same landing again."
      fi
      PHASE_L_KEPT=1
      echo "[pre-push] Phase L: dev-integration claimed by this session already (renewed); it stays held after the push — release it when done: berth release dev-integration"
      return 0
    fi
    if [ -z "${LANDING_LANE:-}" ] && [ "$rc" -eq 3 ] && phase_l_fenced_reason "$out"; then
      # Row 61: hours of gates after a hand claim, the lease reads as fenced by a silent device and a
      # renewal can never write the one-device override. A fresh claim can, so hand the lease back and
      # let the landing agent below claim afresh.
      local fenced_why rel_out
      fenced_why=$(grep -m1 -o 'self-demoted: no head from.*' <<<"$out")
      if ! rel_out=$("$BERTH_BIN" release dev-integration 2>&1); then
        [ -n "$rel_out" ] && printf '%s\n' "$rel_out" >&2
        phase_l_refuse "[pre-push] REFUSED: this session's dev-integration lease is fenced (${fenced_why}) and releasing it to claim afresh failed (above). Your gates are recorded; push again when it is free."
      fi
      echo "[pre-push] Phase L: the hand-held dev-integration lease could not be renewed (${fenced_why}); the landing agent is claiming afresh, and this session will not hold the lease after the push"
    else
      phase_l_refuse "[pre-push] REFUSED: this push needs dev-integration (reason above). Your gates are recorded; push again when it is free."
    fi
  fi
  [ "${whom:--}" != - ] || whom=$(git config user.email || git config user.name || id -un)
  if ! PHASE_L_DIR=$(mktemp -d) || ! mkfifo "$PHASE_L_DIR/fifo" || ! : >"$PHASE_L_DIR/status"; then
    phase_l_refuse "[pre-push] REFUSED: could not prepare the landing agent's channel (mktemp/mkfifo). Your gates are recorded."
  fi
  exec {PHASE_L_FD}<>"$PHASE_L_DIR/fifo" {PHASE_L_HEAR}<"$PHASE_L_DIR/status"
  session="pre-push-${HOOK_OWNER_PID}-${EPOCHREALTIME//./}-$RANDOM"
  set -m
  phase_l_agent "$PHASE_L_DIR" "$session" "$whom" </dev/null >>"$PHASE_L_LOG" 2>&1 &
  PHASE_L_AGENT=$!
  set +m
  phase_l_await
  case "$PHASE_L_FINAL" in
    held\ *)
      local claim_s
      read -r _ _ claim_s <<<"$PHASE_L_FINAL"
      PHASE_L_HELD_AT=$(date +%s)
      echo "[pre-push] Phase L: dev-integration claimed in ${claim_s}s by $session for $whom (ttl ${BERTH_TTL_S}s)"
      ;;
    "refused 3")
      phase_l_refuse "[pre-push] REFUSED: this push needs dev-integration (reason above). Your gates are recorded; push again when it is free."
      ;;
    "refused 4")
      phase_l_refuse "[pre-push] REFUSED: the landing agent could not moor its session (above); repair berth's session/store error. Your gates are recorded."
      ;;
    *)
      phase_l_refuse "[pre-push] REFUSED: berth claim dev-integration failed (${PHASE_L_FINAL#refused }, above). Your gates are recorded. Bypass all gates: HUSKY=0 git push"
      ;;
  esac
}

phase_l_owner_checks() {
  local res out rc
  for res in $BERTH_WATCHED; do
    phase_l_ask owner-check "$res" --action "push to dev"
    rc=$?
    out=$PHASE_L_ASKED
    [ -n "$out" ] && printf '%s\n' "$out" >&2
    if [ "$rc" -ne 0 ] && phase_l_view_unread "$out"; then
      phase_l_refuse "[pre-push] REFUSED: whether a watcher holds $res could not be read (above); dev-integration is released. Nothing was pushed."
    fi
    case "$rc" in
      0) ;;
      3) phase_l_refuse "[pre-push] REFUSED: $res is held by a watcher (above); dev-integration is released. Nothing was pushed." ;;
      *) phase_l_refuse "[pre-push] REFUSED: berth owner-check $res exited $rc (above); repair berth's session/store error. dev-integration is released. Nothing was pushed." ;;
    esac
  done
}

phase_l_fetch_base() { # target, the base git sent
  local err
  if err=$(timeout 60 git -c gc.auto=0 -c maintenance.auto=false fetch --quiet --no-tags \
      --no-recurse-submodules "$PHASE_L_REMOTE" "refs/heads/$1" 2>&1) &&
     PHASE_L_BASE=$(git rev-parse --verify -q FETCH_HEAD); then
    return 0
  fi
  echo "[pre-push] Phase L: $PHASE_L_REMOTE unreadable (${err//$'\n'/ }); landing on the base git sent — the server's fast-forward check is the last word"
  PHASE_L_BASE=$2
}

phase_l_moved() { # target, pushed sha, the base git sent
  local new=$PHASE_L_BASE head upstream out files p rc tmp reused=0 ran=0 failed=""
  local check_start regated_s=0
  [ "$1" = dev ] ||
    phase_l_refuse "[pre-push] REFUSED: $1 moved to ${new:0:12} since this push was prepared; rebase onto it and push again"
  phase_l_release_now moved
  head=$(git rev-parse HEAD)
  [ "$head" = "$2" ] ||
    phase_l_refuse "[pre-push] REFUSED: dev moved to ${new:0:12}; ${2:0:12} is not checked out here — rebase it onto ${new:0:12} and push again"
  # git refreshes the base it sends from the remote's advertisement, so it may already be the moved
  # tip: rebase from where the candidate actually forked.
  upstream=$3
  if [ "$upstream" = "$ZERO_SHA" ] || ! git merge-base --is-ancestor "$upstream" HEAD 2>/dev/null; then
    upstream=$(git merge-base "$new" HEAD)
  fi
  echo "[pre-push] Phase L: dev moved ${upstream:0:12} → ${new:0:12}; released dev-integration, rebasing in place"
  if ! out=$(git rebase --autostash --onto "$new" "$upstream" 2>&1); then
    printf '%s\n' "$out"
    files=$(git diff --name-only --diff-filter=U 2>/dev/null | tr '\n' ' ')
    git rebase --abort >/dev/null 2>&1
    phase_l_refuse "[pre-push] REFUSED: dev moved to ${new:0:12} and ${2:0:12} does not rebase onto it cleanly (${files:-conflicts above}); rebase by hand and push again"
  fi
  head=$(git rev-parse HEAD)
  export GATE_COMMIT="$head"
  unset GATE_EVIDENCE_RECORD
  [ -z "${GATE_CHANGED_FILES-}" ] || git diff --name-only "$new" HEAD >"$GATE_CHANGED_FILES"
  export GATE_NARROW_BASE=ok
  tmp=$(mktemp)
  for p in ${PROJECTS-}; do
    check_start=$SECONDS
    (cd "$HOOK_WORK_TREE" && GATE_RUN_KIND=pre-push node genesis/orchestrator/gate-runner.mjs --target "$p") 2>&1 |
      tee "$tmp"
    rc=${PIPESTATUS[0]}
    if [ "$rc" -ne 0 ]; then
      failed="$failed $p"
    elif awk -v project="$p" '$1 == "[gate]" && $2 == project && $3 == "reused:" { hit = 1 } END { exit !hit }' "$tmp"; then
      reused=$((reused + 1))
    else
      ran=$((ran + 1))
      regated_s=$((regated_s + SECONDS - check_start))
    fi
  done
  rm -f "$tmp"
  if [ -n "$failed" ]; then
    phase_l_refuse "[pre-push] REFUSED: candidate rebased to ${head:0:12} is red on the moved base:$failed"
  fi
  echo "[pre-push] Phase L: rebased to ${head:0:12} on ${new:0:12}: $reused reused, $ran ran"
  if [ -n "${LANDING_OWN_CHANGE:-}" ] && [ "$2" = "$LIVE_DEV_SHA" ]; then
    GATE_RUN_KIND=pre-push node "$HOOK_WORK_TREE/genesis/orchestrator/landing-intent.mjs" \
      --root "$HOOK_WORK_TREE" --head "$head" --base "$new" --rebased-from "$2" \
      --change "$LANDING_OWN_CHANGE" --prior-intent "$GATE_LANDING_INTENT" --regated-s "$regated_s" --projects "${PROJECTS:-}" ||
      echo "[pre-push] rebased landing intent could not be confirmed; inspect its resume ref before retrying" >&2
  fi
  echo "[pre-push] REFUSED: candidate moved to $head; push again"
  PHASE_L_DONE=moved
  exit 1
}

# Which process is doing the push, so the landing agent waits for the transfer and not for the hook.
#
# The hook's ancestry, observed on this device 2026-11-25 (ps -o pid,ppid,comm,args from a probe hook
# pushing to a local bare remote):
#   git push:   git -c core.hooksPath=… push origin …   (comm git, exe /usr/bin/git)
#                 → husky `_/pre-push` sh → `sh -e .husky/pre-push` → exec bash pre-push.bash
#   brit push:  brit -c core.hooksPath=… push origin …  (comm brit, exe
#                 …/tools/bin-store/brit/<cid>/brit; ~/.local/bin/brit is a symlink to the bin-store's
#                 bin-launch, which EXECs the real brit, so the launcher leaves no process of its own)
#                 → `sh -c 'exec "$@"'` (execs) → the same husky chain.
# Both tools run the transfer in that same process after the hook returns (brit 0.3.4: its pid lived
# through a 2 s remote pre-receive and exited after the remote ref moved), while $PPID is husky's sh,
# which exits with the hook: waiting on it settled a brit landing before its transfer (settle.log
# 2026-11-25T12:56:49Z, "did-not-land" for c1035eebc, which landed).
#
# brit 0.3.4 also exports BRIT_GUARD_HELD_BY="v1 <brit pid> <its start time> n:…" to every hook it runs
# (start time in clock ticks, /proc/<pid>/stat field 22; absent under git).
#
# The nearest ancestor that is one of these is the pusher, so a nearer `git` wins over an outer brit:
#   git:  comm `git` (unchanged from before: git runs pre-push only from a push);
#   brit: an executable named `brit` (the exe's real basename, or comm when the exe is unreadable or
#         renamed, so a forking launcher or wrapper named brit also matches) whose first non-option
#         argument is `push`, skipping brit's global options (-C/-r/-c/-f/--threads/--object-hash
#         take a value). The marker alone identifies nothing: an inherited or forged one could name
#         any ancestor (the hook's own shell, a `brit status`), so it is only reported when it names
#         the process these checks already chose, with that start time.
# Sets PHASE_L_PUSH_PID / PHASE_L_PUSH_START (stat field 22, so a reused pid is never waited on) /
# PHASE_L_PUSH_TOOL (git|brit|unknown). PHASE_L_PROC (default /proc) lets the tests build a fake chain.
phase_l_proc_stat() { # pid → "<ppid> <start time>"
  local s ppid start
  s=$(cat "${PHASE_L_PROC:-/proc}/$1/stat" 2>/dev/null) || return 1
  s=${s##*) } # comm may hold spaces and parens; fields resume after its last ')'
  read -r _ ppid _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ _ start _ <<<"$s"
  [[ "$ppid" =~ ^[0-9]+$ ]] && [[ "$start" =~ ^[0-9]+$ ]] || return 1
  echo "$ppid $start"
}

phase_l_proc_start() { # pid → its start time, or nothing when it is gone
  local st
  st=$(phase_l_proc_stat "$1") || return 1
  echo "${st#* }"
}

# 0 when pid is still the very process that was identified (same start time).
phase_l_alive() { # pid start
  [[ "${1-}" =~ ^[0-9]+$ ]] || return 1
  [ "$(phase_l_proc_start "$1")" = "${2-}" ]
}

phase_l_brit_verb() { # cmdline file → brit's subcommand
  local -a argv
  local i a
  mapfile -d '' -t argv <"$1" 2>/dev/null || return 1
  i=1
  # A wrapper script named brit runs as `<interpreter> <path>/brit <args>`: its args start after it.
  [ "${argv[0]##*/}" = brit ] || [ "${argv[1]-}" = "" ] || [ "${argv[1]##*/}" != brit ] || i=2
  for (( ; i < ${#argv[@]}; i++)); do
    a=${argv[i]}
    case "$a" in
      -C | -r | --repository | -c | --config | -f | --format | --threads | --object-hash) i=$((i + 1)) ;;
      --) echo "${argv[i + 1]-}"; return 0 ;;
      -*) ;; # a flag, a joined value (-cfoo, --config=foo) or --wait[=S]
      *) echo "$a"; return 0 ;;
    esac
  done
  return 1
}

phase_l_pusher() {
  local pid=$PPID i comm exe st held_pid="" held_start="" v via=""
  PHASE_L_PUSH_TOOL=unknown PHASE_L_PUSH_START=""
  if [ -n "${PHASE_L_PUSH_PID-}" ]; then # a test names the push process directly
    PHASE_L_PUSH_TOOL=${PHASE_L_PUSH_TOOL_AS:-git}
    PHASE_L_PUSH_START=$(phase_l_proc_start "$PHASE_L_PUSH_PID") || PHASE_L_PUSH_START=gone
    return 0
  fi
  read -r v held_pid held_start _ <<<"${BRIT_GUARD_HELD_BY-}"
  [ "$v" = v1 ] || held_pid=""
  for ((i = 0; i < 12; i++)); do
    st=$(phase_l_proc_stat "$pid") || break
    comm=$(cat "${PHASE_L_PROC:-/proc}/$pid/comm" 2>/dev/null)
    exe=$(readlink "${PHASE_L_PROC:-/proc}/$pid/exe" 2>/dev/null)
    exe=${exe% (deleted)}
    exe=${exe##*/}
    if [ "$comm" = git ]; then
      PHASE_L_PUSH_TOOL=git
    elif { [ "$exe" = brit ] || [ "$comm" = brit ]; } &&
         [ "$(phase_l_brit_verb "${PHASE_L_PROC:-/proc}/$pid/cmdline")" = push ]; then
      PHASE_L_PUSH_TOOL=brit
      [ "$pid" != "$held_pid" ] || [ "${st#* }" != "$held_start" ] || via=", as BRIT_GUARD_HELD_BY names it"
    fi
    if [ "$PHASE_L_PUSH_TOOL" != unknown ]; then
      PHASE_L_PUSH_PID=$pid PHASE_L_PUSH_START=${st#* }
      [ "$PHASE_L_PUSH_TOOL" = git ] ||
        echo "[pre-push] Phase L: the push is $PHASE_L_PUSH_TOOL pid $pid$via; the landing agent waits for it to exit" >&2
      return 0
    fi
    pid=${st%% *}
    [ "$pid" != 0 ] || break
  done
  PHASE_L_PUSH_PID=""
  echo "[pre-push] Phase L: no git or brit push found among this hook's ancestors; the landing agent renews the lease and waits until $PHASE_L_REMOTE's ${PHASE_L_LAND_TARGET:-dev} reads ${PHASE_L_LAND_SHA:0:12}, at most ${PHASE_L_LIMIT_S:-3600}s, and never records did-not-land" >&2
}

# With a hand-held lease no landing agent owns its release. Observe the same remote ref
# in a detached reader so the pusher can transfer and the session retains its lease.
phase_l_observe_kept_intent() {
  local PHASE_L_TARGET=dev PHASE_L_SHA="$LIVE_DEV_SHA" PHASE_L_KILL_S="${PHASE_L_KILL_S:-5}"
  local PHASE_L_TIMEOUT PHASE_L_DEADLINE
  PHASE_L_TIMEOUT=$(command -v gnutimeout || command -v gtimeout || command -v timeout)
  PHASE_L_DEADLINE=$(($(date +%s) + ${PHASE_L_LIMIT_S:-3600}))
  local tries=1
  while phase_l_agent_bound 1 >/dev/null; do
    if [ -n "$PHASE_L_PUSH_PID" ]; then
      if phase_l_alive "$PHASE_L_PUSH_PID" "$PHASE_L_PUSH_START"; then
        sleep 1
        continue
      fi
      tries=${PHASE_L_READ_TRIES:-3}
    fi
    if phase_l_agent_read_remote "$tries" && phase_l_agent_landed "$PHASE_L_REMOTE_SHA"; then
      phase_l_record_landed_intent
      phase_l_reexec_after landed
      phase_l_push_record_after landed
      late_news_start
      phase_l_keep_tip landed
      return
    fi
    [ -z "$PHASE_L_PUSH_PID" ] || break
    sleep "${BERTH_PREPUSH_OBSERVE_S:-2}"
  done
  echo "[pre-push] intent $GATE_LANDING_INTENT still open: could not confirm $LIVE_DEV_SHA on remote dev"
}

phase_l_handoff() {
  if [ -n "$PHASE_L_KEPT" ]; then
    PHASE_L_DONE=kept
    if [ -n "$LANDING_OWN_CHANGE" ] && [ "$PHASE_L_LAND_TARGET" = dev ] && [ "$PHASE_L_LAND_SHA" = "$LIVE_DEV_SHA" ]; then
      phase_l_pusher
      phase_l_observe_kept_intent </dev/null >>"$PHASE_L_LOG" 2>&1 &
    fi
    echo "[pre-push] Phase L: landing ${PHASE_L_LAND_SHA:0:12} on ${PHASE_L_BASE:0:12} as a fast-forward; dev-integration stays held by this session"
    return 0
  fi
  if grep -q '^lost ' "$PHASE_L_DIR/status" 2>/dev/null; then
    phase_l_await
    phase_l_refuse "[pre-push] REFUSED: dev-integration was lost while this push waited to land (above). Your gates are recorded; push again."
  fi
  phase_l_pusher
  printf 'land %s %s %s %s %s\n' "${PHASE_L_LAND_SHA:-none}" "${PHASE_L_PUSH_PID:--}" "$PHASE_L_LAND_TARGET" \
    "$PHASE_L_PUSH_TOOL" "${PHASE_L_PUSH_START:--}" >&"$PHASE_L_FD"
  # This process holds the FIFO open itself, so a write says nothing of a reader. Without the agent's
  # own word nobody may be there to keep the lane while the push transfers.
  phase_l_await
  [ "$PHASE_L_FINAL" = "landing ${PHASE_L_LAND_SHA:-none}" ] ||
    phase_l_refuse "[pre-push] REFUSED: the landing agent did not take the push over (${PHASE_L_FINAL}). Your gates are recorded; push again."
  # Its word can outlive its hold on the lane. An agent that is gone, has lost the lane or has settled
  # holds it no more, and then the push may go only when nothing is left to push. Whether it lives is
  # asked before its words are read: one that lands and leaves in between has said so by then.
  local heard alive=1
  kill -0 "$PHASE_L_AGENT" 2>/dev/null || alive=""
  heard=$'\n'$(phase_l_heard)$'\n'
  [[ "$heard" == *$'\nsettled landed\n'* ]] ||
    [[ -n "$alive" && "$heard" != *$'\nsettled '* && "$heard" != *$'\nlost '* ]] ||
    phase_l_refuse "[pre-push] REFUSED: the landing agent took the push over and has ended or lost dev-integration, so nobody holds it for this push (log: $PHASE_L_LOG). Your gates are recorded; push again."
  PHASE_L_DONE=handed
  echo "[pre-push] Phase L: dev-integration held $(($(date +%s) - PHASE_L_HELD_AT))s"
  echo "[pre-push] Phase L: landing ${PHASE_L_LAND_SHA:0:12} on ${PHASE_L_BASE:0:12} as a fast-forward; the landing agent releases dev-integration after the transfer (log: $PHASE_L_LOG)"
}

# Defined here, before every success exit, so a hand-over can reach it too (BRIT_ADVISORY=always).
# ── Brit advisory (Stage 1a) ─────────────────────────────────────
# Runs brit verify + brit plan as advisory checks. Warn-only — never fails push.
# Stage 2: becomes load-bearing (failure blocks push). Stage 1a: gather signal.
#
# IMPORTANT: REPO_ROOT is NOT set by git when invoking pre-push hooks in
# production. We derive the helper path via git rev-parse — git hooks run with
# CWD set to the repo root, but using rev-parse is more robust to future CWD
# changes. The helper itself defaults its own ${REPO_ROOT:-/projects/elohim}
# fallback when invoked without it being exported.
brit_advisory() {
  BRIT_ADVISORY_RAN=""
  REPO_TOPLEVEL="$(git rev-parse --show-toplevel 2>/dev/null)"
  if [ -z "$REPO_TOPLEVEL" ]; then
    return 0  # not in a git repo (shouldn't happen for pre-push); silent skip
  fi
  HELPER="$REPO_TOPLEVEL/genesis/orchestrator/scripts/brit-helper.sh"
  if [ ! -x "$HELPER" ]; then
    return 0  # helper not present (e.g., older branch); silently skip
  fi
  # Run only when the pushed range touches what brit reads (BRIT_ADVISORY=always forces it):
  # the brit gitlink, brit's own tree, the brit scripts, any build-manifest.json, this hook.
  # KNOWN GAP, accepted for a warn-only stage: `brit verify` checks the integrity of the WHOLE
  # repository, so an ordinary commit that rewrites history or corrupts the object store gets no
  # Stage 1a signal until a brit-relevant path changes. Stage 2 (the stage that makes this leg
  # blocking) must drop the path gate or run verify on every push within its bound — do not
  # inherit this gate unknowingly. (steward-space-reliability-plan, 2026-10-29)
  if [ "${BRIT_ADVISORY:-}" != "always" ] && git rev-parse --verify origin/dev >/dev/null 2>&1; then
    BRIT_BASE="$(git merge-base origin/dev HEAD 2>/dev/null || echo origin/dev)"
    if ! git diff --name-only "$BRIT_BASE" HEAD -- elohim/brit .brit genesis/orchestrator/scripts/brit-helper.sh genesis/orchestrator/scripts/brit-attest.mjs '**/build-manifest.json' .husky 2>/dev/null | grep -q .; then
      echo ""
      echo "── brit advisory (Stage 1a — warn-only): skipped — no brit-relevant path in the pushed range (BRIT_ADVISORY=always to force)"
      return 0
    fi
  fi
  BRIT_ADVISORY_RAN=1
  echo ""
  echo "── brit advisory (Stage 1a — warn-only; each call bounded by BRIT_ADVISORY_TIMEOUT_S, default 60s) ─────────────────────"
  REPO_ROOT="$REPO_TOPLEVEL" "$HELPER" verify
  # plan against origin/dev (the merge target); if origin/dev is unreachable, skip.
  if git rev-parse --verify origin/dev >/dev/null 2>&1; then
    REPO_ROOT="$REPO_TOPLEVEL" "$HELPER" plan --since origin/dev || true
  fi
}

# A hand-over's only success: its cheap reds refuse, then the record is written or the push refuses.
# BERTH_TARGETS is empty for a hand-over by construction (no dev/main destination), so no Phase L.
handover_finish() {
  if [ -n "$PREGATE_FAILED" ]; then
    echo "[pre-push] REFUSED: red before the hand-over:$PREGATE_FAILED (above)." >&2
    exit 1
  fi
  # A live stop request ends a hand-over as it ends the ordinary gate loop: refused, nothing recorded.
  if gate_stop_requested; then
    honour_stop hand-over
    echo "[pre-push] stopped: stop requested on the live run; the hand-over is not recorded." >&2
    exit 1
  fi
  # The warn-only Brit integrity advisory, when forced: it never refuses.
  if [ "${BRIT_ADVISORY:-}" = "always" ]; then
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    brit_advisory
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    if [ -n "$BRIT_ADVISORY_RAN" ]; then
      gate_step_reading 0 brit-advisory ran \
        "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
    else
      gate_step_reading 0 brit-advisory skipped \
        0 "$READING_STARTED_AT" "$READING_ENDED_AT"
    fi
  fi
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  printf '%s\n' "${PUSH_LINES[@]}" |
    node "$HOOK_WORK_TREE/genesis/orchestrator/handover-record.mjs" --root "$HOOK_WORK_TREE" --projects "$PROJECTS"
  READING_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" handover-record ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  READING_STATUS=$?
  if [ "$READING_STATUS" -ne 0 ]; then
    echo "[pre-push] REFUSED: the hand-over record was not written (above); a hand-over is never pushed without it." >&2
    exit 1
  fi
  stop_point
  echo "[pre-push] hand-over: seconds checks green, no project gate ran here; landing this head on dev demands every gate."
  exit 0
}

hook_pass() {
  attested_decide
  attested_pins_gated
  [ -z "$PUSH_IS_HANDOVER" ] || handover_finish
  # The local raise stays private. Announce only the complete checked candidate,
  # before a sibling can receive its settlement and before taking the lease.
  if [ -n "${LANDING_OWN_CHANGE:-}" ] && [ "${GATE_LOOP_OUTCOME:-}" = gates-passed ] &&
    [ -n "${PROJECTS:-}" ] && [ "$PROJECTS" = "${LANDING_PROJECTS:-}" ]; then
    GATE_RUN_KIND=pre-push node "$HOOK_WORK_TREE/genesis/orchestrator/landing-intent.mjs" \
      --head "$LIVE_DEV_SHA" --root "$HOOK_WORK_TREE" --verify "$GATE_LANDING_INTENT" \
      --change "$LANDING_OWN_CHANGE" --projects "$PROJECTS" >&2 ||
      echo "[pre-push] could not announce the checked intent to siblings" >&2
  fi
  [ -n "$BERTH_TARGETS" ] || { stop_point; exit 0; }
  local line local_sha remote_ref remote_sha target rc
  PHASE_L_STARTED=1
  trap 'PHASE_L_SIGNAL=INT; exit 130' INT
  trap 'PHASE_L_SIGNAL=TERM; exit 143' TERM
  trap 'PHASE_L_SIGNAL=HUP; exit 129' HUP
  PHASE_L_LOG="$(git rev-parse --path-format=absolute --git-common-dir)/landing/settle.log"
  mkdir -p "$(dirname "$PHASE_L_LOG")" ||
    phase_l_refuse "[pre-push] REFUSED: cannot create $(dirname "$PHASE_L_LOG"). Your gates are recorded."
  read -r _ _ PHASE_L_CW <<<"$(phase_l_channel)"
  # The run's last stop point: after it a stop no longer refuses this push.
  stop_point landing-claim
  echo "[pre-push] Phase L: claiming dev-integration (ttl ${BERTH_TTL_S}s)"
  phase_l_claim
  phase_l_owner_checks
  for line in "${PUSH_LINES[@]}"; do
    read -r _ local_sha remote_ref remote_sha <<<"$line"
    case "$remote_ref" in
      refs/heads/dev | refs/heads/main) ;;
      *) continue ;;
    esac
    target=${remote_ref#refs/heads/}
    if [ -z "$PHASE_L_LAND_TARGET" ] || [ "$target" = dev ]; then
      PHASE_L_LAND_TARGET=$target
      PHASE_L_LAND_SHA=$local_sha
      [ "$local_sha" != "$ZERO_SHA" ] || PHASE_L_LAND_SHA=none
    fi
    phase_l_fetch_base "$target" "$remote_sha"
    [ "$local_sha" != "$ZERO_SHA" ] && [ "$PHASE_L_BASE" != "$ZERO_SHA" ] || continue
    # Fast-forward is judged on commit oids (R-D). Only a definite "not an ancestor" is a move;
    # an unknown base leaves the verdict to the server.
    git merge-base --is-ancestor "$PHASE_L_BASE" "$local_sha" 2>/dev/null
    rc=$?
    [ "$rc" -ne 1 ] || phase_l_moved "$target" "$local_sha" "$remote_sha"
  done
  # An unmarked stop point is not passed: read the stop once more before the push is handed off.
  stop_point landing-handoff
  phase_l_handoff
  exit 0
}

phase_l_on_exit() {
  [ -n "$PHASE_L_STARTED" ] || return 0
  # A hook that is stopped after the hand-over ends the push, so its agent has nothing to wait for.
  # PHASE_L_DONE stays `handed`: the landing intent is still the agent's to settle, not this shell's.
  local how=$PHASE_L_DONE
  [ "$how" != handed ] || [ -z "$PHASE_L_SIGNAL" ] || how=""
  if [ -n "$PHASE_L_AGENT" ] && [ "$how" != handed ]; then
    phase_l_release_now "${how:-${PHASE_L_SIGNAL:-exit}}"
  fi
  if [ -z "$how" ]; then
    echo "[pre-push] interrupted at the landing (${PHASE_L_SIGNAL:-exit}); nothing was pushed — resume: git push $PHASE_L_REMOTE HEAD:dev" >&2
  fi
  if [ -n "$PHASE_L_DIR" ] && [ "$how" != handed ]; then
    rm -rf "$PHASE_L_DIR"
  fi
}
HOOK_ON_EXIT="phase_l_on_exit $HOOK_ON_EXIT"
# ── Phase L: end ──────────────────────────────────────────────────

# The object this push is judged by (the dev ref's sha, else the last ref's) and its targets, read
# before any check so the live run can open first; GATE_COMMIT below is derived the same way.
LIVE_SHA=""
LIVE_DEV_SHA=""
LIVE_DEV_BASE=""
LANDING_OWN_CHANGE=""
LIVE_TARGETS=""
LIVE_REF="" # the destination ref the run is judged by, so a sibling's subscription can match it
for PUSH_LINE in "${PUSH_LINES[@]}"; do
  read -r _ L_SHA L_REF L_BASE <<<"$PUSH_LINE"
  is_notes_ref "$L_REF" && continue # reported once, by the change-detection loop below
  [ "$L_SHA" = "$ZERO_SHA" ] && continue
  LIVE_TARGETS="${LIVE_TARGETS:+$LIVE_TARGETS }$L_REF"
  LIVE_SHA="$L_SHA"
  [ -n "$LIVE_DEV_SHA" ] || LIVE_REF="$L_REF"
  if [ "$L_REF" = refs/heads/dev ]; then LIVE_DEV_SHA="$L_SHA"; LIVE_DEV_BASE="$L_BASE"; fi
done
LIVE_SHA="${LIVE_DEV_SHA:-$LIVE_SHA}"

# Only the tuple returned by ordinary intent preparation can be settled by the landing agent.
# An explicitly supplied intent or a sibling hand-over is a carrier hint only.
prepare_landing_intent() {
  [ -z "${PREGATE_FAILED:-}" ] || return 0
  [ -n "$LIVE_DEV_SHA" ] && [ "${LANDING_INTENT:-on}" != off ] && [ -z "${GATE_LANDING_INTENT+x}" ] || return 0
  read -r GATE_LANDING_INTENT LANDING_OWN_CHANGE < <(GATE_RUN_KIND=pre-push node genesis/orchestrator/landing-intent.mjs \
    --head "$LIVE_DEV_SHA" --root "$HOOK_WORK_TREE" --base "$LIVE_DEV_BASE" --projects "${1:-}")
  [ -z "$GATE_LANDING_INTENT" ] || export GATE_LANDING_INTENT
  if [ -n "$LANDING_OWN_CHANGE" ]; then
    LANDING_PROJECTS="${1:-}"
    HOOK_ON_EXIT="$HOOK_ON_EXIT withdraw_interrupted_landing"
  fi
}

# Only an ordinary push that prepared its own candidate can withdraw it. After
# handoff the transfer observer owns the result, even if this shell is signalled.
withdraw_interrupted_landing() {
  case "$HOOK_EXIT_RC" in 129|130|143) ;; *) return 0 ;; esac
  [ -z "${PHASE_L_DONE:-}" ] || return 0
  node "$HOOK_WORK_TREE/genesis/orchestrator/landing-intent.mjs" --head "$LIVE_DEV_SHA" \
    --root "$HOOK_WORK_TREE" --withdraw "$GATE_LANDING_INTENT" --change "$LANDING_OWN_CHANGE" >&2 ||
    echo "[pre-push] could not confirm withdrawal of $GATE_LANDING_INTENT; check epr peer intents before retrying" >&2
}

# Live gate events: every red this push raises — a check below, the preflight, or a line a gate
# prints — is appended to a run log on this device as it happens, so the session that started the
# push hears it at its next tool call (`gate-live-inject`) or wakes on it (`gate-live.mjs follow`,
# Monitor-shaped) while the rest of the push keeps reporting. Opened before the first check, so a
# seconds-cheap red is live in seconds. Nothing here decides the push; exit statuses do. The run
# closes by how the hook ends: passed, failed, or interrupted on a signal, never passed by default.
# Spec: genesis/docs/superpowers/specs/2026-10-26-gate-live-failure-channel-design.md
# The close handler is registered before the run opens, so a signal during `open` cannot leave
# a run with no close; it does nothing while no run is open.
GATE_LIVE_RUN=""
GATE_LOOP_OUTCOME=""
gate_live_close_on_exit() {
  [ -n "$GATE_LIVE_RUN" ] || return 0
  # A gate loop that passed stays open for stops until stop_point; its close still says gates-passed
  # when a later step refuses the push (GATE_LOOP_OUTCOME, set after the loop).
  local outcome="${GATE_LOOP_OUTCOME:-failed}"
  case "${HOOK_EXIT_RC:-1}" in
    0) outcome="${GATE_LOOP_OUTCOME:-passed}" ;;
    129 | 130 | 143) outcome=interrupted ;;
  esac
  local close_error_file="${TMPDIR:-/tmp}/gate-live-close-$BASHPID.stderr"
  local close_stderr="" close_status=0
  node genesis/orchestrator/gate-live.mjs close --run "$GATE_LIVE_RUN" --outcome "$outcome" --deferred-from-log >/dev/null 2>"$close_error_file" || close_status=$?
  if [ "$close_status" -ne 0 ]; then
    sleep 1
    close_status=0
    node genesis/orchestrator/gate-live.mjs close --run "$GATE_LIVE_RUN" --outcome "$outcome" --deferred-from-log >/dev/null 2>"$close_error_file" || close_status=$?
    if [ "$close_status" -ne 0 ]; then
      IFS= read -r close_stderr < "$close_error_file" || close_stderr=""
      printf '[pre-push] gate-live: run %s was not closed (%s): %s\n' "$GATE_LIVE_RUN" "$outcome" "$close_stderr" >&2
    fi
  fi
  rm -f -- "$close_error_file"
  # The integrator's harvest: recurring and late cheap reds across this device's recent runs.
  [ "$outcome" = interrupted ] || node genesis/orchestrator/gate-live.mjs harvest --last 10 2>/dev/null
  return 0
}
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_live_close_on_exit"
GATE_LIVE_RUN=$(node genesis/orchestrator/gate-live.mjs open --sha "$LIVE_SHA" --target "$LIVE_TARGETS" ${LIVE_REF:+--ref "$LIVE_REF"} 2>/dev/null) || GATE_LIVE_RUN=""
if [ -n "$GATE_LIVE_RUN" ]; then
  export GATE_LIVE_RUN
  echo "  Live failures: node genesis/orchestrator/gate-live.mjs follow --run $GATE_LIVE_RUN"
  echo "  Stop after the running gate: node genesis/orchestrator/gate-live.mjs stop --run $GATE_LIVE_RUN"
  echo "  End the running gate now (it records no evidence): node genesis/orchestrator/gate-live.mjs stop --now --run $GATE_LIVE_RUN"
  echo ""
fi

# CD-key-moves: on a push to dev, each gate whose verdict is reused appends itself to this scratch
# file (gate-runner.mjs offerReexecCandidate) and starts nothing. After a `landed` settle line the
# landing agent hands the file to genesis/orchestrator/landing-reexec.mjs (phase_l_reexec_after),
# which re-executes one of them and removes it. All of it only under GATE_REEXEC=on: the default,
# off, offers and starts nothing.
GATE_REEXEC_CANDIDATES=""
if [ -n "$LIVE_DEV_SHA" ] && [ "${GATE_REEXEC:-off}" = on ]; then
  reexec_dir="$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null)/landing/reexec"
  if [ "$reexec_dir" != /landing/reexec ] && mkdir -p "$reexec_dir" 2>/dev/null; then
    GATE_REEXEC_CANDIDATES="$reexec_dir/$GATE_READING_RUN_ID.jsonl"
  fi
fi
export GATE_REEXEC_CANDIDATES

# ── Late news ────────────────────────────────────────────────────
# What spoke against an earlier reuse is said at the start of each push, and judged anew when the push
# ends. A landing agent does that itself once the push has landed.
case "${GATE_CONFLICTS:-off}" in
  shadow | on)
    late_news_on_exit() { [ "$PHASE_L_DONE" = handed ] || late_news_start; }
    HOOK_ON_EXIT="$HOOK_ON_EXIT late_news_on_exit"
    if [ -f genesis/orchestrator/gate-late-news.mjs ]; then
      "$(command -v gnutimeout || command -v gtimeout || command -v timeout || echo timeout)" -k 1 10 \
        node genesis/orchestrator/gate-late-news.mjs show --root "$HOOK_WORK_TREE" </dev/null >&2 || true
    fi
    ;;
esac
# ── Late news: end ───────────────────────────────────────────────
# ── Live run open

# A red from a check is recorded and live at once; whether the push then stops is the
# integrator's call (`gate-live.mjs stop`) or the declared policy: GATE_ON_RED=continue|stop,
# default from genesis/agentic/pool-policy.json gate_on_red. Under continue every later check
# and gate still runs and reports, and the push is refused at the end.
GATE_ON_RED_MODE=$(node genesis/orchestrator/gate-preflight.mjs --on-red 2>/dev/null || echo continue)
PREGATE_FAILED=""
leg_red() {
  local leg="$1"
  shift
  echo "[pre-push] RED $leg: $*" >&2
  PREGATE_FAILED="$PREGATE_FAILED $leg"
  if [ -n "$GATE_LIVE_RUN" ]; then
    node genesis/orchestrator/gate-live.mjs red --run "$GATE_LIVE_RUN" --project "$leg" --message "$*" >/dev/null 2>&1 || true
    # Once per run: what letting the push continue will cost, and how to stop it.
    node genesis/orchestrator/gate-live.mjs outlook --run "$GATE_LIVE_RUN" --remaining "${PROJECTS-}" >/dev/null 2>&1 || true
  fi
  if [ "$GATE_ON_RED_MODE" = stop ]; then
    echo "[pre-push] GATE_ON_RED=stop — the push stops at its first red." >&2
    exit 1
  fi
  return 0
}
gate_stop_requested() {
  [ -n "$GATE_LIVE_RUN" ] && node genesis/orchestrator/gate-live.mjs stopped --run "$GATE_LIVE_RUN" >/dev/null 2>&1
}
# A stop refuses the push until the run's last stop point: stop_point, called immediately before
# every pass (the hand-over's exit 0, a non-landing exit 0, and a dev landing's dev-integration
# claim). It marks the point in the run log FIRST, then reads the stop: the log's sequence decides,
# so a stop appended before the mark refuses here, and `gate-live.mjs stop` tells a stop appended
# after it that the push is proceeding. The run is closed only after the check. Verdicts already
# reached stand either way.
# The run's own record that it took a stop: what `gate-live.mjs stop` waits for before it says so.
honour_stop() {
  [ -z "$GATE_LIVE_RUN" ] || node genesis/orchestrator/gate-live.mjs honour --run "$GATE_LIVE_RUN" --where "$1" >/dev/null 2>&1 || true
}
refuse_if_stopped() {
  if gate_stop_requested; then
    honour_stop "${1:-stop-point}"
    GATE_LOOP_OUTCOME=failed
    echo "[pre-push] REFUSED: a stop was requested on the live run (gate-live.mjs stop); nothing is landed or pushed. Verdicts already reached stand." >&2
    exit 1
  fi
}
# STOP_POINT_MARKED is set once the mark is written. Until then the stop point is not passed: every
# later point where the push would proceed (after the dev-integration claim, before the hand-off)
# calls stop_point again, and when the mark still cannot be written the push proceeds while
# `gate-live.mjs stop` keeps its answer truthful by waiting for the run's own record.
STOP_POINT_MARKED=""
stop_point() {
  [ -z "$STOP_POINT_MARKED" ] || return 0
  if [ -n "$GATE_LIVE_RUN" ]; then
    if node genesis/orchestrator/gate-live.mjs boundary --run "$GATE_LIVE_RUN" >/dev/null 2>&1; then
      STOP_POINT_MARKED=1
    else
      # No mark, no boundary: every stop in the log keeps counting, and the run stays open for more.
      echo "[pre-push] the run's last stop point could not be marked in $GATE_LIVE_RUN; stops stay honoured on it" >&2
    fi
  else
    STOP_POINT_MARKED=1
  fi
  refuse_if_stopped "${1:-stop-point}"
  [ -z "$STOP_POINT_MARKED" ] || [ -z "$GATE_LIVE_RUN" ] || node genesis/orchestrator/gate-live.mjs close --run "$GATE_LIVE_RUN" \
    --outcome "${GATE_LOOP_OUTCOME:-passed}" --deferred-from-log >/dev/null 2>&1 || true
}
# Every early pass below goes through here: a red an earlier check recorded still refuses.
pass_or_refuse() {
  if [ -n "$PREGATE_FAILED" ]; then
    echo "[pre-push] REFUSED: red before the gates:$PREGATE_FAILED (above)." >&2
    exit 1
  fi
  prepare_landing_intent
  hook_pass
}
# ── Red recorder end

# ── Rust style: which pushed ranges can change its verdict ──────
# The checker compares two snapshots, merge-base(--base, --head) and --head, and reads nothing else
# from the pushed history (genesis/orchestrator/rust-style/src/main.rs, repository.rs evaluate). So
# a range none of whose commits changes one of the paths below gets the answer the base already
# had, on every device: the leg says so and does not build or run the checker. The set, and where
# each element comes from:
#  - repository.rs `relevant()`, the only paths Snapshot::load reads from a revision, which compare()
#    also counts as touches: every *.rs (all cfg branches: the scanner parses text, never compiles),
#    *clippy.toml, *rustfmt.toml, *.cargo/config.toml, Cargo.toml at any depth, a legacy `.epr-meta`
#    file, every */.epr-meta/manifest.md (rust-style-strict@1 resolves through the whole cascade, and
#    a changed manifest marks the crates below it touched), the policy .epr-meta/rust-style-policy.json
#    and .claude/epr-meta/policies.yaml. Suffix forms are kept as the checker writes them (ends_with).
#  - the discipline objects that policy names (Snapshot::load, `discipline.objects()`: policy, guide,
#    method), read from the policy at both ends; an intermediate change to them changes the policy.
#  - the checker itself: the rust-style-checker step sources in genesis/orchestrator/build-manifest.json
#    (genesis/orchestrator/rust-style/**, rust-style.sh, rust-style-build-env.sh) and the CI wrapper
#    rust-style-ci.sh. Its eprfs-meta resolver is a registry crate pinned by that Cargo.toml/Cargo.lock.
#  - the build context rust-style-build-env.sh refuses: it walks from the checker up to the repository
#    root and refuses a legacy extensionless `.cargo/config` at any level (and a nested config.toml),
#    so adding one turns the leg red on every device. `*.cargo/config` covers every level of that walk.
# The toolchain pin (genesis/agentic/pool-policy.json) is not here: it decides whether the checker
# compiles, never what it measures. prepush-self.test.mjs holds this list to `relevant()` and to the
# paths rust-style-build-env.sh's walk checks.
RUST_STYLE_DISCIPLINE=""
rust_style_input() {
  case "$1" in
    *.cargo/config) return 0 ;;
    *.rs | *clippy.toml | *rustfmt.toml | *.cargo/config.toml | Cargo.toml | */Cargo.toml) return 0 ;;
    .epr-meta | */.epr-meta | *.epr-meta/manifest.md) return 0 ;;
    .epr-meta/rust-style-policy.json | .claude/epr-meta/policies.yaml) return 0 ;;
    genesis/orchestrator/rust-style/* | genesis/orchestrator/rust-style.sh) return 0 ;;
    genesis/orchestrator/rust-style-build-env.sh | genesis/orchestrator/rust-style-ci.sh) return 0 ;;
  esac
  [[ -n "$RUST_STYLE_DISCIPLINE" && $'\n'"$RUST_STYLE_DISCIPLINE"$'\n' == *$'\n'"$1"$'\n'* ]]
}
rust_style_discipline_paths() {
  git show "$1:.epr-meta/rust-style-policy.json" 2>/dev/null | python3 -c 'import json, sys
try:
    d = json.load(sys.stdin).get("discipline") or {}
    for k in ("policy", "guide", "method"):
        print(d[k]["path"])
except Exception:
    pass' 2>/dev/null
}
# Succeeds only when it read the whole range merge-base(BASE, TIP)..TIP and no commit in it (each
# against each of its parents, so a change made and later reverted still counts), nor the range as
# a whole, changed an input. Anything it cannot read runs the checker. Sets RUST_STYLE_RANGE_BASE,
# or RUST_STYLE_TOUCHED to the first input it met.
rust_style_range_untouched() {
  local base=$1 tip=$2 path names
  RUST_STYLE_RANGE_BASE=""
  RUST_STYLE_TOUCHED=""
  base=$(git merge-base "$base" "$tip" 2>/dev/null) && [ -n "$base" ] || return 1
  RUST_STYLE_DISCIPLINE="$(rust_style_discipline_paths "$base")"$'\n'"$(rust_style_discipline_paths "$tip")"
  names=$(mktemp) || return 1
  if ! git log -m --no-renames -z --name-only --format= "$base..$tip" >"$names" 2>/dev/null ||
    ! git diff --no-renames -z --name-only "$base" "$tip" >>"$names" 2>/dev/null; then
    rm -f -- "$names"
    return 1
  fi
  while IFS= read -r -d '' path; do
    path=${path#$'\n'}
    [ -n "$path" ] || continue
    if rust_style_input "$path"; then
      RUST_STYLE_TOUCHED=$path
      rm -f -- "$names"
      return 1
    fi
  done <"$names"
  rm -f -- "$names"
  RUST_STYLE_RANGE_BASE=$base
  return 0
}
# ── Rust style range end

CHANGED=""
UNFILTERED_CHANGED=""
CHANGE_UNREADABLE=""
GATE_NARROW_BASE=ok
PUSH_TARGETS=""
LAST_LOCAL_SHA=""
DEV_LOCAL_SHA=""
SECURITY_READING_SECONDS=0
SECURITY_READING_STATUS=0
SECURITY_READING_STARTED_AT=""
STYLE_READING_SECONDS=0
STYLE_READING_STATUS=0
STYLE_READING_RAN=""
STYLE_READING_STARTED_AT=""
STYLE_SHADOW_RANGES=()
for PUSH_LINE in "${PUSH_LINES[@]}"; do
  read -r LOCAL_REF LOCAL_SHA REMOTE_REF REMOTE_SHA <<<"$PUSH_LINE"
  if is_notes_ref "$REMOTE_REF"; then
    echo "notes: $REMOTE_REF skipped (not a commit tree)"
    continue
  fi
  # Skip delete pushes
  if [ "$LOCAL_SHA" = "$ZERO_SHA" ]; then
    continue
  fi

  # Track push targets — sweettest tiering keys off "is this the dev push?"
  PUSH_TARGETS="$PUSH_TARGETS $REMOTE_REF"
  LAST_LOCAL_SHA="$LOCAL_SHA"
  if [ "$REMOTE_REF" = "refs/heads/dev" ]; then
    DEV_LOCAL_SHA="$LOCAL_SHA"
  fi

  # Check EACH pushed object against its actual destination before filters or PVC
  # deferral. Never substitute the dirty checkout or last ref for the pushed tree.
  if [[ "$REMOTE_REF" =~ ^refs/heads/(dev|main)$ && "$REMOTE_SHA" != "$ZERO_SHA" ]]; then
    STYLE_BASE="$REMOTE_SHA"
  else
    # A new branch (destination all-zero), such as a thin client's hand-over ref, which is always new,
    # is read as origin/dev..tip: a well-defined range, so the rust-style leg may find it untouched
    # and skip. With no origin/dev no base can be established and the leg runs (fails closed).
    STYLE_BASE="origin/dev"
  fi
  # Cheap, offline security paydown runs before Rust compilation/expensive gates.
  # Warn by default; SECURITY_PAYDOWN=strict makes a refusal bind this push.
  READING_CALL_STARTED_S=$SECONDS
  [ -n "$SECURITY_READING_STARTED_AT" ] || SECURITY_READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  if ! python3 "$(git rev-parse --show-toplevel)/.claude/scripts/dependabot-paydown.py" --base "$STYLE_BASE" --head "$LOCAL_SHA"; then
    SECURITY_READING_STATUS=1
    leg_red security-paydown "the security paydown ratchet refused $REMOTE_REF (above)"
  fi
  SECURITY_READING_SECONDS=$((SECURITY_READING_SECONDS + SECONDS - READING_CALL_STARTED_S))
  SECURITY_READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  READING_CALL_STARTED_S=$SECONDS
  [ -n "$STYLE_READING_STARTED_AT" ] || STYLE_READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  if rust_style_range_untouched "$STYLE_BASE" "$LOCAL_SHA"; then
    # Same inputs, same answer, whatever this device can build: not applicable, never a pass.
    echo "[pre-push] rust-style: no input of the style check changed in ${RUST_STYLE_RANGE_BASE:0:12}..${LOCAL_SHA:0:12}; not run"
  else
    STYLE_READING_RAN=1
    STYLE_RC=0
    if command -v cargo >/dev/null 2>&1; then
      RUST_STYLE_SHADOW_V2=0 bash "$(git rev-parse --show-toplevel)/genesis/orchestrator/rust-style.sh" --base "$STYLE_BASE" --head "$LOCAL_SHA" || STYLE_RC=$?
      if [[ "${RUST_STYLE_SHADOW_V2:-0}" == 1 ]]; then
        STYLE_SHADOW_RANGES+=("$STYLE_BASE $LOCAL_SHA $STYLE_RC")
      fi
    else
      STYLE_RC=127
    fi
    if [ "$STYLE_RC" -eq 127 ]; then
      STYLE_READING_STATUS=1
      STYLE_WHY="its range could not be read"
      [ -z "$RUST_STYLE_TOUCHED" ] || STYLE_WHY="it changes $RUST_STYLE_TOUCHED"
      echo "[pre-push] rust-style: $REMOTE_REF needs the style check ($STYLE_WHY), and this device cannot build or run the checker (no cargo, exit 127). Cure: push it from a device with the pinned Rust toolchain. A hand-over from here is refused too: no device can carry this check for another yet." >&2
      leg_red rust-style "this device cannot run the Rust style check that $REMOTE_REF needs (no cargo)"
    elif [ "$STYLE_RC" -ne 0 ]; then
      STYLE_READING_STATUS=1
      echo "Rust style reach gate refused this ref; fix findings or restore measurable inputs."
      leg_red rust-style "the style reach gate refused $REMOTE_REF (above)"
    fi
  fi
  STYLE_READING_SECONDS=$((STYLE_READING_SECONDS + SECONDS - READING_CALL_STARTED_S))
  STYLE_READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)

  # Determine what changed. A new branch, or a remote tip this clone has never fetched, is read
  # against its merge base with origin/dev: the whole branch, of the object being pushed. A range
  # that cannot be read at all refuses below; an unreadable diff never reads as "nothing changed".
  # A hand-over asks to land its head on dev, so its gates are selected against dev: the whole
  # branch from its merge base with origin/dev, as for a new ref, never only the delta from the
  # self/ ref's old head (finding 3 of the first supervised carry, 2026-12-06).
  DIFF_FROM="$REMOTE_SHA"
  [ -z "$PUSH_IS_HANDOVER" ] || DIFF_FROM="$ZERO_SHA"
  if NEW_CHANGED=$(bash "$HOOK_WORK_TREE/genesis/orchestrator/push-changed-files.sh" \
    "$DIFF_FROM" "$LOCAL_SHA" origin/dev); then
    :
  else
    RANGE_STATUS=$?
    GATE_NARROW_BASE=none
    if [ "$RANGE_STATUS" -ne 3 ]; then
      CHANGE_UNREADABLE="$CHANGE_UNREADABLE $REMOTE_REF"
      NEW_CHANGED=""
    fi
  fi

  # Accumulate changed files across all refs
  if [ -n "$NEW_CHANGED" ]; then
    CHANGED=$(printf '%s\n%s' "$CHANGED" "$NEW_CHANGED")
    UNFILTERED_CHANGED=$(printf '%s\n%s' "$UNFILTERED_CHANGED" "$NEW_CHANGED")
  fi
done
if [ -n "$SECURITY_READING_STARTED_AT" ]; then
  gate_step_reading "$SECURITY_READING_STATUS" security-paydown ran \
    "$SECURITY_READING_SECONDS" "$SECURITY_READING_STARTED_AT" "$SECURITY_READING_ENDED_AT"
fi
if [ -n "$STYLE_READING_STARTED_AT" ]; then
  # No ref whose range touched a style input: the leg was not applicable, so its reading is a
  # skipped row the hook wrote itself (synthesized false), never a green run.
  STYLE_READING_OUTCOME=skipped
  [ -z "$STYLE_READING_RAN" ] || STYLE_READING_OUTCOME=ran
  gate_step_reading "$STYLE_READING_STATUS" rust-style "$STYLE_READING_OUTCOME" \
    "$STYLE_READING_SECONDS" "$STYLE_READING_STARTED_AT" "$STYLE_READING_ENDED_AT"
fi

# Keep the unfiltered union for package selection after .ci-ignore changes CHANGED.
GATE_CHANGED_FILES=$(mktemp)
gate_remove_changed_files() {
  [ -z "$GATE_CHANGED_FILES" ] || rm -f -- "$GATE_CHANGED_FILES"
}
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_changed_files"
if [ -z "$GATE_CHANGED_FILES" ] || ! printf '%s\n' "$UNFILTERED_CHANGED" > "$GATE_CHANGED_FILES"; then
  GATE_NARROW_BASE=none
fi
export GATE_CHANGED_FILES GATE_NARROW_BASE

# One input-class policy per push (genesis/orchestrator/gate-inputs.mjs; GATE_INPUTS=shadow|off,
# default shadow, no on yet): the brit capability probe is paid here, once, and every gate child
# reads the answer from this file, accepted only for the same mode and the same brit executable,
# instead of probing again. The policy's one line goes to stderr.
GATE_INPUTS_STATE=$(mktemp) || GATE_INPUTS_STATE=""
gate_remove_inputs_state() {
  [ -z "$GATE_INPUTS_STATE" ] || rm -f -- "$GATE_INPUTS_STATE"
}
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_inputs_state"
export GATE_INPUTS_STATE
if [ -f genesis/orchestrator/gate-inputs.mjs ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-inputs.mjs resolve || true
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading 0 input-policy ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# Gate evidence and household landing follow the exact object destined for dev. For pushes that
# do not include dev, preserve the former last-ref behavior for the ordinary union gate.
GATE_COMMIT="${DEV_LOCAL_SHA:-$LAST_LOCAL_SHA}"
export GATE_COMMIT
# R-I: every gate may stand on this workspace's own green evidence for the same closure.
export GATE_EVIDENCE="${GATE_EVIDENCE:-reuse}"
# CD-rust-style-once: one directory for this push, in which each cargo gate's scoped Rust style
# comparison is kept under its baseline, tree, scope and checker (genesis/orchestrator/gate-rust-style-once.mjs),
# so the gate runners this hook starts read one comparison instead of rescanning. No scratch: every
# gate computes, as before.
GATE_RUST_STYLE_ONCE_DIR=$(mktemp -d 2>/dev/null || true)
if [ -n "$GATE_RUST_STYLE_ONCE_DIR" ]; then
  export GATE_RUST_STYLE_ONCE_DIR
  gate_remove_style_once() { rm -rf -- "$GATE_RUST_STYLE_ONCE_DIR"; }
  HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_style_once"
else
  unset GATE_RUST_STYLE_ONCE_DIR
fi
GATE_PUSH_TARGETS="${PUSH_TARGETS# }"
GATE_PUSH_BRANCHES=""
for GATE_PUSH_TARGET in $GATE_PUSH_TARGETS; do
  case "$GATE_PUSH_TARGET" in
    refs/heads/*) GATE_PUSH_BRANCHES="${GATE_PUSH_BRANCHES:+$GATE_PUSH_BRANCHES }${GATE_PUSH_TARGET#refs/heads/}" ;;
    *) GATE_PUSH_BRANCHES=""; break ;;
  esac
done
export GATE_PUSH_TARGETS GATE_PUSH_BRANCHES
CHECKED_OUT_HEAD=$(git rev-parse HEAD 2>/dev/null || echo "")
if [ -n "$GATE_COMMIT" ] && [ "$GATE_COMMIT" != "$CHECKED_OUT_HEAD" ]; then
  export GATE_EVIDENCE_RECORD=0
  echo "[pre-push] gate evidence will not be recorded: pushed SHA $GATE_COMMIT is not checked-out HEAD $CHECKED_OUT_HEAD"
else
  unset GATE_EVIDENCE_RECORD
fi

if [ -n "$CHANGE_UNREADABLE" ]; then
  echo "[pre-push] REFUSED: could not read what changed for${CHANGE_UNREADABLE} (neither the remote tip nor origin/dev...<pushed sha> diffs). Run: git fetch origin" >&2
  exit 1
fi

# Fleet roll (seconds): would CI select an Edge build and its deploy step for a pushed dev or main
# ref with no pushed commit carrying [edge:roll]? It selects no gate project, so it runs here,
# before the early passes below. Its red is a pre-gate red within seconds: live at once, and the
# push is refused when the hook ends under gate_on_red continue, at once under GATE_ON_RED=stop.
# Each ref goes over as "<remote ref> <pushed sha> <destination sha>"; fleet-roll-guard.mjs reads
# each ref's own range and objects. No eligible ref (notes, deletes) starts no node. The run
# writes the ref list it judged to GATE_FLEET_ROLL_MARK, a temporary file removed on exit; the
# later preflight skips the check only when that file holds this push's ref list. If node cannot
# start, a push naming dev or main is red in every mode (the mode is read by node); else a WARN.
GATE_PUSH_REFS=""
for PUSH_LINE in "${PUSH_LINES[@]}"; do
  read -r _ FR_LOCAL FR_REF FR_REMOTE <<<"$PUSH_LINE"
  if is_notes_ref "$FR_REF" || [ "$FR_LOCAL" = "$ZERO_SHA" ]; then continue; fi
  GATE_PUSH_REFS="${GATE_PUSH_REFS:+$GATE_PUSH_REFS$'\n'}$FR_REF $FR_LOCAL $FR_REMOTE"
done
export GATE_PUSH_REFS GATE_PUSH_REMOTE="${PHASE_L_REMOTE:-origin}"
GATE_FLEET_ROLL_MARK=$(mktemp 2>/dev/null) || GATE_FLEET_ROLL_MARK=""
gate_remove_fleet_mark() { [ -z "$GATE_FLEET_ROLL_MARK" ] || rm -f -- "$GATE_FLEET_ROLL_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_fleet_mark"
export GATE_FLEET_ROLL_MARK
if [ -n "$GATE_PUSH_REFS" ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --fleet-roll
  FR_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$FR_STATUS" fleet-roll ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  FR_STATUS=$?
  if [ "$FR_STATUS" -eq 3 ]; then
    leg_red fleet-roll "the fleet-roll check is red (above); its cure is printed beside it"
  elif [ "$FR_STATUS" -ne 0 ]; then
    # No pipe: under pipefail an early-exiting grep fails its writer on a long list (2026-11-19).
    FR_PROTECTED=""
    while IFS= read -r FR_LINE; do
      case "$FR_LINE" in "refs/heads/dev "* | "refs/heads/main "*) FR_PROTECTED=1 ;; esac
    done <<<"$GATE_PUSH_REFS"
    if [ -n "$FR_PROTECTED" ]; then
      leg_red fleet-roll "the fleet-roll check could not run (node exit $FR_STATUS, above) on a push to dev or main"
    else
      echo "[preflight] WARN fleet-roll: the check could not run (node exit $FR_STATUS, above); no pushed ref deploys, so this is not a red"
    fi
  fi
fi
# ── Fleet roll end

# Doc cut (seconds): does the push leave a long document under half its length at the destination
# (at least 100 lines fewer) with no pushed commit that touches it carrying [doc:cut]? A
# documents-only push selects no gate project, so it runs here beside fleet-roll, with its own mark.
GATE_DOC_CUT_MARK=$(mktemp 2>/dev/null) || GATE_DOC_CUT_MARK=""
gate_remove_doc_cut_mark() { [ -z "$GATE_DOC_CUT_MARK" ] || rm -f -- "$GATE_DOC_CUT_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_doc_cut_mark"
export GATE_DOC_CUT_MARK
if [ -n "$GATE_PUSH_REFS" ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --doc-cut
  DC_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$DC_STATUS" doc-cut ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  DC_STATUS=$?
  if [ "$DC_STATUS" -eq 3 ]; then
    leg_red doc-cut "the doc-cut check is red (above); its cure is printed beside it"
  elif [ "$DC_STATUS" -ne 0 ]; then
    DC_PROTECTED=""
    while IFS= read -r DC_LINE; do
      case "$DC_LINE" in "refs/heads/dev "* | "refs/heads/main "*) DC_PROTECTED=1 ;; esac
    done <<<"$GATE_PUSH_REFS"
    if [ -n "$DC_PROTECTED" ]; then
      leg_red doc-cut "the doc-cut check could not run (node exit $DC_STATUS, above) on a push to dev or main"
    else
      echo "[preflight] WARN doc-cut: the check could not run (node exit $DC_STATUS, above); no pushed ref deploys, so this is not a red"
    fi
  fi
fi
# ── Doc cut end

# Audited pins (seconds): does the push change a file with a reviewed digest, or a file that holds
# the digests, and leave one stale? Some of those files select no gate project (.npmrc for one), so
# the later preflight never runs. It runs here beside doc-cut, with its own mark.
# A worktree older than this arm would run its whole preflight for it, so the program is looked at first.
GATE_AUDITED_PINS_MARK=$(mktemp 2>/dev/null) || GATE_AUDITED_PINS_MARK=""
gate_remove_audited_pins_mark() { [ -z "$GATE_AUDITED_PINS_MARK" ] || rm -f -- "$GATE_AUDITED_PINS_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_audited_pins_mark"
export GATE_AUDITED_PINS_MARK
if [ -n "$GATE_PUSH_REFS" ] && ! grep -qs -e "'--audited-pins'" genesis/orchestrator/gate-preflight.mjs; then
  echo "[preflight] WARN audited-pins: this worktree's gate-preflight.mjs is older than the check, so no pin was compared here; rebase onto dev"
elif [ -n "$GATE_PUSH_REFS" ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --audited-pins
  AP_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$AP_STATUS" audited-pins ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  AP_STATUS=$?
  if [ "$AP_STATUS" -eq 3 ]; then
    leg_red audited-pins "the audited-pins check is red (above); its cure is printed beside it"
  elif [ "$AP_STATUS" -ne 0 ]; then
    AP_PROTECTED=""
    while IFS= read -r AP_LINE; do
      case "$AP_LINE" in "refs/heads/dev "* | "refs/heads/main "*) AP_PROTECTED=1 ;; esac
    done <<<"$GATE_PUSH_REFS"
    if [ -n "$AP_PROTECTED" ]; then
      leg_red audited-pins "the audited-pins check could not run (node exit $AP_STATUS, above) on a push to dev or main"
    else
      echo "[preflight] WARN audited-pins: the check could not run (node exit $AP_STATUS, above); no pushed ref is dev or main, so this is not a red"
    fi
  fi
fi
# ── Audited pins end

# Reviewed texts (seconds, warn only): does a push to dev or main change a text that landing-checks.mjs
# was written from, this hook for one, and leave its digest in REVIEWED? .ci-ignore drops this hook,
# so a push of it alone selects no gate project, and the later preflight never runs. The mark is as above.
# A worktree older than this arm would run its whole preflight for it, so the program is looked at first.
GATE_REVIEWED_TEXTS_MARK=$(mktemp 2>/dev/null) || GATE_REVIEWED_TEXTS_MARK=""
gate_remove_reviewed_texts_mark() { [ -z "$GATE_REVIEWED_TEXTS_MARK" ] || rm -f -- "$GATE_REVIEWED_TEXTS_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_reviewed_texts_mark"
export GATE_REVIEWED_TEXTS_MARK
case $'\n'"$GATE_PUSH_REFS" in
  *$'\n'"refs/heads/dev "* | *$'\n'"refs/heads/main "*)
    if grep -qs -e "'--reviewed-texts'" genesis/orchestrator/gate-preflight.mjs; then
      node genesis/orchestrator/gate-preflight.mjs --reviewed-texts || true
    fi
    ;;
esac
# ── Reviewed texts end

# Station check (seconds): does a pushed dev or main range break one of the ten refusals of a
# stations file's history (§5 of the 2026-12-10 station design)? A push that changes only a
# stations file selects no gate project, so it runs here beside doc-cut, with its own mark, and
# the later preflight does not ask epr again. GATE_STATION_CHECK=refuse|warn|off (in the guard).
GATE_STATION_CHECK_MARK=$(mktemp 2>/dev/null) || GATE_STATION_CHECK_MARK=""
gate_remove_station_check_mark() { [ -z "$GATE_STATION_CHECK_MARK" ] || rm -f -- "$GATE_STATION_CHECK_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_station_check_mark"
export GATE_STATION_CHECK_MARK
if [ -n "$GATE_PUSH_REFS" ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --station-check
  SC_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$SC_STATUS" station-check ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  SC_STATUS=$?
  if [ "$SC_STATUS" -eq 3 ]; then
    leg_red station-check "the station check is red (above); each line names its cure"
  elif [ "$SC_STATUS" -ne 0 ]; then
    SC_PROTECTED=""
    while IFS= read -r SC_LINE; do
      case "$SC_LINE" in "refs/heads/dev "* | "refs/heads/main "*) SC_PROTECTED=1 ;; esac
    done <<<"$GATE_PUSH_REFS"
    if [ -n "$SC_PROTECTED" ]; then
      leg_red station-check "the station check could not run (node exit $SC_STATUS, above) on a push to dev or main"
    else
      echo "[preflight] WARN station-check: the check could not run (node exit $SC_STATUS, above); no pushed ref is dev or main, so this is not a red"
    fi
  fi
fi
# ── Station check end

# Station tick (seconds, warn only): does the push tick a station's box (`- [ ]` → `- [x]`) that this
# checkout's ledger does not read as fulfilled? A box means fulfilled by a registered actor
# (station-identity design §6). It never refuses until records cross devices (§14);
# GATE_STATION_TICK=off skips it. Its own mark keeps the later preflight from asking epr again.
GATE_STATION_TICK_MARK=$(mktemp 2>/dev/null) || GATE_STATION_TICK_MARK=""
gate_remove_station_tick_mark() { [ -z "$GATE_STATION_TICK_MARK" ] || rm -f -- "$GATE_STATION_TICK_MARK"; }
HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_station_tick_mark"
export GATE_STATION_TICK_MARK
if [ -n "$GATE_PUSH_REFS" ] && [ "${GATE_STATION_TICK:-warn}" != off ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --station-tick
  ST_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$ST_STATUS" station-tick ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  ST_STATUS=$?
  if [ "$ST_STATUS" -ne 0 ]; then
    echo "[preflight] WARN station-tick: the check could not run (node exit $ST_STATUS, above); it only warns, so this is not a red"
  fi
fi
# ── Station tick end

# Nothing changed — let it through (a style refusal still refuses)
if [ -z "$CHANGED" ]; then
  pass_or_refuse
fi


# ── Elohim-agent package projection freshness ────────────────────
#
# `.epr-meta/elohim/packages/**` is the canonical authoring surface for
# Elohim-native skills/agents (see the elohim-package-authoring skill);
# `.claude/skills/**`, `.claude/agents/**`, and `.codex/**` are GENERATED
# projections of those packages, never hand-edited independently. When any
# of these paths change in this push range, verify the projections are
# still fresh relative to their package source — the same class of
# generated-artifact freshness check as .ci-ignore/schema-codegen below,
# just for the agent/skill capability surface instead of code/schema.
#
# MUST run on the raw (pre-.ci-ignore-filter) $CHANGED and before the filter's
# early exit: .ci-ignore lists a broad `.claude/` prefix (CI doesn't need to
# build on agent/skill-only edits), which would otherwise silently drop
# `.claude/skills/**` / `.claude/agents/**` out of $CHANGED — and, if those
# were the ONLY paths touched, exit the whole hook at "All changes are
# .ci-ignore'd" before this check ever ran. Local governance still cares even
# when CI doesn't build.
#
# Pure node (package-projections.mjs verify), no cargo — PVC-pressure-neutral,
# never part of HEAVY_GATES. Fail-open if node is absent
# (degraded shell) — same posture as the node-guarded blocks below.
# The projected paths are named here as well as the package tree, so a hand edit of a
# projection alone (root CLAUDE.md or AGENTS.md, a planted nested doc, a command, a packaged
# hook, an Antigravity skill) is checked against its package. The root-document alternative is
# anchored: an unpackaged nested CLAUDE.md must not select this leg.
if echo "$CHANGED" | grep -qE "^\.epr-meta/elohim/|^\.claude/skills/|^\.claude/agents/|^\.claude/commands/|^\.claude/hooks/|^\.codex/|^\.agents/|^(CLAUDE|AGENTS)\.md$|^elohim/sdk/domains/mishpat/CLAUDE\.md$|^genesis/docs/superpowers/held/CLAUDE\.md$"; then
  if command -v node >/dev/null 2>&1; then
    echo "[pre-push] Verifying elohim-agent package projections (Claude/Codex) are fresh..."
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    READING_STATUS=0
    if ! node elohim/sdk/domains/elohim-agent/scripts/package-projections.mjs verify; then
      READING_STATUS=1
      echo ""
      echo "!!============================================================!!"
      echo "!! ELOHIM-AGENT PACKAGE PROJECTION DRIFT DETECTED"
      echo "!! A projected file (.claude/skills, agents, commands or hooks, .codex,"
      echo "!! .agents, a planted CLAUDE.md or AGENTS.md) is stale relative to its"
      echo "!! .epr-meta/elohim/packages source (or vice versa). A hand edit of a"
      echo "!! projected file does this: edit the package, then re-project."
      echo "!! Fix — regenerate the stale side, then stage it, then re-push:"
      echo "!!   pnpm run elohim-agent:packages:project   (package -> runtime projection)"
      echo "!!   pnpm run elohim-agent:packages:import    (runtime -> package import)"
      echo "!!============================================================!!"
      echo ""
      leg_red package-projections "projection drift; pnpm run elohim-agent:packages:project"
    else
      echo "[pre-push] elohim-agent package projections ✓"
    fi
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    gate_step_reading "$READING_STATUS" package-projections ran \
      "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  fi
fi

# ── Claude hook boundary tests ─────────────────────────────
#
# .claude/hooks/** are PreToolUse gates that decide when the pilot gets interrupted —
# sensitive-file-protection.py owns the confidentiality boundary. Its committed test
# suite already pinned that boundary in both directions, but nothing executed it, so a
# 2026-08-19 "cure" for a Rust-expression false positive silently disabled secret
# detection for every UNQUOTED assignment (.env / YAML / shell — where live credentials
# actually get pasted) and shipped with its own regression test red. A verification that
# no lane runs is not a verification.
#
# MUST run on the raw (pre-.ci-ignore-filter) $CHANGED and before that filter's early
# exit, for the same reason as the projection check above: .ci-ignore drops the broad
# `.claude/` prefix, and a hooks-only push would otherwise exit at "All changes are
# .ci-ignore'd" before this ever ran.
#
# Pure python (~ms), no cargo — PVC-EXEMPT BY OMISSION: never in HEAVY_GATES, never
# deferrable. Fail-open if python3 is absent (degraded shell), same posture as above.
if echo "$CHANGED" | grep -qE "^\.claude/hooks/"; then
  if command -v python3 >/dev/null 2>&1; then
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    hook_tests_ran=0
    hook_tests_red=0
    for hook_test in .claude/hooks/tests/test_*.py; do
      [ -f "$hook_test" ] || continue
      hook_tests_ran=1
      echo "[pre-push] Running Claude hook boundary tests: $hook_test"
      # Scrubbed like the library harnesses below: an inherited GIT_DIR turns a test's temp-repo
      # `git commit` into a commit on the branch being pushed (2026-10-26, test_lsp_edit_event).
      if ! env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_PREFIX python3 "$hook_test"; then
        echo ""
        echo "!!============================================================!!"
        echo "!! CLAUDE HOOK BOUNDARY TEST FAILED: $hook_test"
        echo "!! A PreToolUse hook changed its interruption boundary. If the new"
        echo "!! behavior is intended, update the assertion IN THE SAME COMMIT so the"
        echo "!! boundary stays declared; do not push a red boundary test."
        echo "!!============================================================!!"
        echo ""
        leg_red hook-boundary-tests "$hook_test failed"
        hook_tests_red=1
      fi
    done
    # A glob that matches nothing must not print a success line — a renamed or deleted
    # suite would otherwise read as "gate passed" forever, which is the same
    # verification-that-never-runs failure this gate exists to close.
    if [ "$hook_tests_ran" -eq 0 ]; then
      echo "[pre-push] ERROR: .claude/hooks changed but no boundary tests were found."
      echo "  Expected at least one .claude/hooks/tests/test_*.py"
      leg_red hook-boundary-tests "no boundary tests found"
    elif [ "$hook_tests_red" -eq 0 ]; then
      echo "[pre-push] Claude hook boundary tests ✓"
    fi
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    gate_step_reading "$hook_tests_red" hook-boundary-tests ran \
      "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  fi
fi

# ── habit register freshness (projected from the .epr-meta habit atoms) ──
#
# A habit is declared in the .epr-meta governance package of the directory whose behaviour it
# describes; genesis/manifests/habits.yaml is the GENERATED projection of that walk. This leg is
# why the projection can never become a second hand-written home — the failure mode this repo has
# already paid for twice (cluster-state.yaml vs ELOHIM_REMOTE_COMPUTE_STATUS; the deployments.json
# suspended flags that drifted until they were made derived). --check also refuses an INVALID
# census: a duplicate id, a concern claimed by two habits, or the max-2-active WIP fence breached.
#
# ABOVE THE .ci-ignore FILTER, for the reason the two legs above it state: .ci-ignore drops the
# broad `.claude/` prefix, so a push touching only the PROJECTOR or the census library would exit
# at "All changes are .ci-ignore'd" before this ran — and a projector change is exactly what can
# make the committed projection stale. (The habit ATOMS and habits.yaml survive the filter, so
# this leg did fire for atom edits from below; the hole was the tooling that generates them.)
# Those two paths are in the trigger for the same reason.
#
# Pure-python (~ms) so it is PVC-EXEMPT BY OMISSION. Fail-open if python3 or the projector is
# absent (a branch predating the register must never be blocked).
if echo "$CHANGED" | grep -qE "\.habit\.md$|(^|/)\.epr-meta(/|$)|^genesis/manifests/habits\.yaml$|^\.claude/scripts/habits-project\.py$|^\.claude/scripts/_lib/epr_habits\.py$"; then
  if command -v python3 >/dev/null 2>&1 && [ -f .claude/scripts/habits-project.py ]; then
    echo "[pre-push] Verifying the habit register projection is fresh..."
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    READING_STATUS=0
    if ! python3 .claude/scripts/habits-project.py --check; then
      READING_STATUS=1
      echo "[pre-push] ERROR: genesis/manifests/habits.yaml is stale, or the habit census is invalid."
      echo "  Run: python3 .claude/scripts/habits-project.py && git add genesis/manifests/habits.yaml"
      leg_red habit-register "habits.yaml stale or census invalid; python3 .claude/scripts/habits-project.py"
    else
      echo "[pre-push] habit register freshness ✓"
    fi
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    gate_step_reading "$READING_STATUS" habit-register ran \
      "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  fi
fi

# ── agentic-library harnesses (the governance instruments' own tests) ──
#
# Sibling of the hook-boundary leg above, and it exists for the reason that leg names in its own
# comment: a verification that never runs. NOTHING ran `.claude/scripts/_lib/__tests__` — not
# pre-push, not the justfile, not package.json, not CI — so 46 harnesses guarding the resolver,
# the cascade, the census, the habit register and the measure vocabulary executed only when a
# human remembered to. The empty-glob guard below is copied from that leg deliberately: a renamed
# or deleted suite must not read as "gate passed" forever.
#
# MUST run on the raw (pre-.ci-ignore-filter) $CHANGED — `.claude/` is dropped by the filter, so
# below it this leg would never fire at all.
#
# Pure python (~28s, no cargo) — PVC-EXEMPT BY OMISSION: never in HEAVY_GATES, never deferrable.
# Fail-open if python3 is absent (degraded shell), same posture as the legs above.
if echo "$CHANGED" | grep -qE "^\.claude/scripts/"; then
  if command -v python3 >/dev/null 2>&1 && [ -d .claude/scripts/_lib/__tests__ ]; then
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    lib_tests_ran=0
    lib_failed=""
    lib_parallel_tests=()
    lib_serial_tests=()
    if [[ ! "${HARNESS_JOBS:-4}" =~ ^[1-9][0-9]*$ ]]; then
      echo "[pre-push] ERROR: HARNESS_JOBS must be a positive integer."
      READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
      gate_step_reading 1 agentic-library-harnesses ran \
        "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
      exit 1
    fi
    echo "[pre-push] Running agentic-library harnesses (.claude/scripts/_lib/__tests__)..."
    for lib_test in .claude/scripts/_lib/__tests__/*_test.py .claude/scripts/_lib/__tests__/test_*.py; do
      [ -f "$lib_test" ] || continue
      lib_tests_ran=$((lib_tests_ran + 1))
      # SERIAL holds repo-relative paths, with reason comments on separate lines. With one
      # worker, keep the original glob order; otherwise defer these until all workers finish.
      if [ "${HARNESS_JOBS:-4}" != 1 ] && [ -f .claude/scripts/_lib/__tests__/SERIAL ] &&
        grep -Fxq -- "$lib_test" .claude/scripts/_lib/__tests__/SERIAL; then
        lib_serial_tests+=("$lib_test")
      else
        lib_parallel_tests+=("$lib_test")
      fi
    done
    # git exports GIT_DIR/GIT_WORK_TREE/GIT_INDEX_FILE/GIT_PREFIX into hooks; a harness that
    # spawns git inside a temp repo would then act on THIS repo (epr_habits_test red only under
    # the hook, 2026-09-11) — the same scrub gate-runner.mjs applies to gate children.
    # Each test writes to its own file, so a red one can show its last lines. A file, not a pipe: a
    # process a test leaves behind must not hold this leg open. -u keeps a traceback after the output
    # printed before it.
    lib_out=$(mktemp -d) || lib_out=""
    if [ "${#lib_parallel_tests[@]}" -gt 0 ]; then
      if ! lib_failed=$(printf '%s\0' "${lib_parallel_tests[@]}" |
        xargs -0 -n 1 -P "${HARNESS_JOBS:-4}" bash -c '
          lib_test=$2
          lib_log=${1:+$1/${lib_test##*/}}
          if ! env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_PREFIX python3 -u "$lib_test" >"${lib_log:-/dev/null}" 2>&1; then
            printf "%s\n" "$lib_test"
          fi
        ' _ "$lib_out"); then
        echo "[pre-push] ERROR: agentic-library harness workers could not complete."
        [ -z "$lib_out" ] || rm -rf -- "$lib_out"
        READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
        gate_step_reading 1 agentic-library-harnesses ran \
          "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
        exit 1
      fi
    fi
    for lib_test in "${lib_serial_tests[@]}"; do
      lib_log=${lib_out:+$lib_out/${lib_test##*/}}
      if ! env -u GIT_DIR -u GIT_WORK_TREE -u GIT_INDEX_FILE -u GIT_PREFIX python3 -u "$lib_test" >"${lib_log:-/dev/null}" 2>&1; then
        lib_failed="$lib_failed $lib_test"
      fi
    done
    if [ -n "$lib_failed" ]; then
      lib_failed=$(printf '%s\n' $lib_failed | LC_ALL=C sort)
      echo ""
      echo "!!============================================================!!"
      echo "!! AGENTIC-LIBRARY HARNESS FAILED:"
      for lib_t in $lib_failed; do
        echo "!!   $lib_t"
        [ -z "$lib_out" ] || tail -n 15 -- "$lib_out/${lib_t##*/}" 2>/dev/null | cut -c1-240 | sed 's/^/!!     | /'
      done
      echo "!! These guard the governance instruments themselves — the resolver"
      echo "!! cascade, the seam census, the habit register, the measure vocabulary."
      echo "!! Re-run one for its whole output:  python3 <path>"
      echo "!!============================================================!!"
      echo ""
      leg_red agentic-library-harnesses "$(printf '%s ' $lib_failed)"
    # A glob that matches nothing must not print a success line — same guard, same reason as the
    # hook-boundary leg above.
    elif [ "$lib_tests_ran" -eq 0 ]; then
      echo "[pre-push] ERROR: .claude/scripts changed but no library harnesses were found."
      echo "  Expected at least one .claude/scripts/_lib/__tests__/*_test.py"
      leg_red agentic-library-harnesses "no library harnesses found"
    else
      echo "[pre-push] agentic-library harnesses ✓ ($lib_tests_ran green)"
    fi
    [ -z "$lib_out" ] || rm -rf -- "$lib_out"
    READING_STATUS=0
    [ -z "$lib_failed" ] && [ "$lib_tests_ran" -ne 0 ] || READING_STATUS=1
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    gate_step_reading "$READING_STATUS" agentic-library-harnesses ran \
      "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  fi
fi

# GATE_READ_SELECT, once per push, before any early return. The read selector gets the original
# path union. Shadow decides nothing: its stdout is discarded. Add takes its names only whole: the
# selector exits 0, its last line is `read-select-end N` for the N names above it, and every name is
# in `gate-runner.mjs --list`. Anything else (a non-zero exit, a signal, a missing or wrong count,
# one unknown or malformed name, a failed listing) adds nothing and prints one line: exactly off.
# Valid names seed PROJECTS here (the merge below de-duplicates), and from this point the hook treats them as it
# treats any selected name (union): no early return while PROJECTS is non-empty, and the ordinary
# selection joins them below. There is no other read-select branch.
# Bounded: one wall-clock deadline for the selector and the listing together (default 60 s; the
# selector measured 4-8 s and the listing 1.6 s on shem, 2026-12-06), a kill 5 s after it, and at most
# 64 KiB from each (the listing measured 3.5 KB). A hang or a flood is a validation failure. Every
# check is written so that an error in the test itself fails closed: names are taken only on read_ok.
PROJECTS=""
FOCUSED_ONLY=""
read_select() {
  [[ "${GATE_READ_SELECT:-off}" =~ ^(shadow|add)$ ]] || return 0
  local LC_ALL=C read_out read_status=0 read_why="" read_ok="" read_last read_count read_listed read_name
  local read_budget=60 read_cap=65536 read_deadline read_left
  local -a read_lines=() read_names=()
  [[ "${GATE_READ_SELECT_DEADLINE_S-}" =~ ^[1-9][0-9]{0,3}$ ]] && read_budget=$GATE_READ_SELECT_DEADLINE_S
  read_deadline=$((SECONDS + read_budget))
  read_out=$(printf '%s\n' "$UNFILTERED_CHANGED" |
    timeout -k 5 "$read_budget" node genesis/orchestrator/gate-runner.mjs --read-select-only |
    head -c $((read_cap + 1)); exit "${PIPESTATUS[1]}") || read_status=$?
  mapfile -t read_lines <<<"$read_out"
  read_last=${read_lines[${#read_lines[@]}-1]}
  read_names=("${read_lines[@]:0:${#read_lines[@]}-1}")
  if ! [ "$read_status" -eq 0 ]; then
    read_why="exited $read_status"
  elif ! [ "${#read_out}" -le "$read_cap" ]; then
    read_why="exited 0 with more than $read_cap bytes"
  elif ! [[ "$read_last" =~ ^read-select-end\ (0|[1-9][0-9]{0,3})$ ]]; then
    read_why="exited 0 with incomplete output"
  elif read_count=${BASH_REMATCH[1]}; ! [ "$read_count" -eq "${#read_names[@]}" ]; then
    read_why="exited 0 with incomplete output"
  elif [ "${#read_names[@]}" -eq 0 ]; then
    read_ok=1
  elif read_left=$((read_deadline - SECONDS)); ! [ "$read_left" -ge 1 ]; then
    read_why="exited 0, but no time was left to list the gate registry"
  elif ! read_listed=$(timeout -k 5 "$read_left" node genesis/orchestrator/gate-runner.mjs --list |
      head -c $((read_cap + 1)); exit "${PIPESTATUS[0]}") || ! [ "${#read_listed}" -le "$read_cap" ]; then
    read_why="exited 0, but the gate registry could not be listed"
  else
    # Here-strings, never a pipe into grep -q: under pipefail its early exit fails the writer.
    read_listed=$(cut -f1 <<<"$read_listed")
    read_ok=1
    for read_name in "${read_names[@]}"; do
      if ! [[ "$read_name" =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]] ||
         ! grep -Fxq -- "$read_name" <<<"$read_listed"; then
        read_ok=""
        read_why="exited 0 with a name that is not a gate project"
        break
      fi
    done
  fi
  if [ -z "$read_ok" ]; then
    echo "[pre-push] read-select: selector ${read_why:-exited 0 with output that could not be validated}; no additions" >&2
  elif [ "$GATE_READ_SELECT" = add ]; then
    PROJECTS="${read_names[*]}"
  fi
  return 0
}
read_select

# ── .ci-ignore filter ─────────────────────────────────────────────
#
# Drop files that are listed in repo-root .ci-ignore (CLAUDE.md, .claude/,
# .github/, .husky/, etc.) BEFORE any project-detection runs. Same parser
# the Jenkinsfile and graph-walker use, so the local manifest selector and CI
# agree on what counts as a "source" change.
#
# If node isn't on PATH (degraded shell), skip filtering — fail-open is
# safer than refusing to push.
if command -v node >/dev/null 2>&1 && [ -f genesis/orchestrator/ci-ignore.mjs ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  FILTERED=$(printf '%s\n' "$CHANGED" | node genesis/orchestrator/ci-ignore.mjs 2>/dev/null)
  CI_IGNORE_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$CI_IGNORE_STATUS" ci-ignore ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  CI_IGNORE_STATUS=$?
  if [ "$CI_IGNORE_STATUS" -eq 0 ]; then
    CHANGED="$FILTERED"
  fi
  if [ -z "$CHANGED" ] && [ -z "$PROJECTS" ]; then
    echo "[pre-push] All changes are .ci-ignore'd (docs/agents/CI-only) — skipping gates."
    pass_or_refuse
  fi
fi

# Agentic capability manifests are SDK vocabulary artifacts, not app/storage
# runtime code. The build graph currently treats broad elohim/sdk/** globs as
# app/storybook/storage inputs, which over-gates this manifest-only slice.
# Keep the local push gate scoped to the focused schema validation until
# generated/runtime consumers exist.
#
# NOTE: root package.json (and any other file that can affect builds outside
# elohim/sdk/domains/elohim-agent/) must NOT be excluded here — excluding it
# would make the remainder empty for a push that also touches the workspace
# root, letting it skip every downstream gate (app/storybook/storage,
# .ci-ignore freshness, the .epr-meta compose-gate backstop, sweettest-check).
# Only exclude paths that are genuinely inert outside the agent scope: the
# domains-level README (doc-only) and the agent's own dedicated test script.
AGENT_MANIFEST_SCOPE_REMAINDER=$(
  printf '%s\n' "$CHANGED" | grep -Ev '^(elohim/sdk/domains/README\.md|elohim/sdk/domains/elohim-agent/.*|elohim/sdk/schemas/scripts/test-elohim-agent-manifest\.mjs)$' || true
)
if [ -z "$AGENT_MANIFEST_SCOPE_REMAINDER" ] &&
   printf '%s\n' "$CHANGED" | grep -qE '^elohim/sdk/domains/elohim-agent/|^elohim/sdk/schemas/scripts/test-elohim-agent-manifest\.mjs$'; then
  FOCUSED_ONLY=1
  echo "[pre-push] elohim-agent manifest/schema-only changes — running focused gate."
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  pnpm run elohim-agent:test
  READING_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" elohim-agent-test ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  READING_STATUS=$?
  [ "$READING_STATUS" -eq 0 ] || leg_red elohim-agent-test "pnpm run elohim-agent:test failed"
  [ -n "$PROJECTS" ] || pass_or_refuse
fi

# ── Project Detection (manifest-driven) ──────────────────────────
#
# Try graph walker first — reads build-manifest.json files and matches
# changed files against source globs. Falls back to grep patterns if
# node is unavailable or no manifests exist.

# The focused check above is a focused-only push's whole ordinary selection; an all-ignored push has
# none. Names already in PROJECTS (above) join the ordinary selection after it, each once.
ORDINARY=""
if [ -n "${FOCUSED_ONLY-}" ] || [ -z "$CHANGED" ]; then
  :
elif command -v node >/dev/null 2>&1; then
  # One manifest registry owns both detection and execution. New gate-only
  # checks declare `gate.projects[*].inputs`; there is no second grep map.
  # stderr is NOT suppressed: selection is now fail-CLOSED (a malformed manifest
  # or an unregistered gate project blocks every push), so the reason must be
  # visible. Swallowing it would trade the old "Unknown project" abort for a
  # silent one.
  # Cheapest first (recorded p90): a red that takes seconds to find never waits behind an hour.
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  # GATE_READ_SELECT=off: additions were taken once, above; the runner must not take a second set.
  ORDINARY=$(echo "$CHANGED" | GATE_READ_SELECT=off node genesis/orchestrator/gate-runner.mjs --changed-file-list --names --order cost | tr '\n' ' ')
  READING_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" project-selection ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  READING_STATUS=$?
  [ "$READING_STATUS" -eq 0 ] || { echo "[pre-push] manifest gate selection failed (see error above)"; exit 1; }
else
  echo "[pre-push] node unavailable — manifest gate selection skipped (CI backstop)."
fi

# No grep fallback: build manifests are the sole positive gate detector.
# Appended in the selector's own `name ` form, so the union reads byte for byte as off's would.
for PROJECT in $PROJECTS; do
  case " $ORDINARY " in *" $PROJECT "*) ;; *) ORDINARY="$ORDINARY$PROJECT " ;; esac
done
PROJECTS=$ORDINARY
# Trim leading space
PROJECTS=$(echo "$PROJECTS" | sed 's/^ //')
attested_decide
attested_pins_gated

unset GATE_RUST_STYLE_SHADOW_REPORT
if [[ "${RUST_STYLE_SHADOW_V2:-0}" == 1 && -n "$GATE_COMMIT" ]] && command -v node >/dev/null 2>&1; then
  STYLE_SHADOW_REPORT=$(mktemp) || STYLE_SHADOW_REPORT=-
  if [[ "$STYLE_SHADOW_REPORT" != - ]]; then
    gate_remove_style_shadow() { rm -f -- "$STYLE_SHADOW_REPORT"; }
    HOOK_ON_EXIT="gate_remove_style_shadow $HOOK_ON_EXIT"
    export GATE_RUST_STYLE_SHADOW_REPORT="$STYLE_SHADOW_REPORT"
  fi
  STYLE_SHADOW_PROJECT_BASE=$(git merge-base origin/dev "$GATE_COMMIT" 2>/dev/null) || STYLE_SHADOW_PROJECT_BASE=origin/dev
  declare -A STYLE_SHADOW_SEEN=()
  STYLE_SHADOW_PROJECTS_RUN=0
  for STYLE_SHADOW_RANGE in "${STYLE_SHADOW_RANGES[@]}"; do
    read -r STYLE_SHADOW_BASE STYLE_SHADOW_HEAD STYLE_SHADOW_RC <<<"$STYLE_SHADOW_RANGE"
    STYLE_SHADOW_BASE=$(git merge-base "$STYLE_SHADOW_BASE" "$STYLE_SHADOW_HEAD" 2>/dev/null) || {
      echo '[rust-style-shadow] merge base unreadable; v1 remains authoritative' >&2
      continue
    }
    STYLE_SHADOW_PAIR="$STYLE_SHADOW_BASE/$STYLE_SHADOW_HEAD"
    if [[ -n "${STYLE_SHADOW_SEEN[$STYLE_SHADOW_PAIR]:-}" ]]; then continue; fi
    STYLE_SHADOW_SEEN[$STYLE_SHADOW_PAIR]=1
    if [[ "$STYLE_SHADOW_HEAD" == "$GATE_COMMIT" && "$STYLE_SHADOW_BASE" == "$STYLE_SHADOW_PROJECT_BASE" ]]; then
      STYLE_SHADOW_PROJECTS_RUN=1
      # shellcheck disable=SC2086 # PROJECTS is a word list of manifest keys
      GATE_RUST_STYLE_FULL_STATUS="$STYLE_SHADOW_RC" node genesis/orchestrator/gate-runner.mjs --shadow-rust-style "$STYLE_SHADOW_BASE" "$STYLE_SHADOW_HEAD" full "$STYLE_SHADOW_REPORT" $PROJECTS || true
    else
      GATE_RUST_STYLE_FULL_STATUS="$STYLE_SHADOW_RC" node genesis/orchestrator/gate-runner.mjs --shadow-rust-style "$STYLE_SHADOW_BASE" "$STYLE_SHADOW_HEAD" full - || true
    fi
  done
  if [[ "$STYLE_SHADOW_PROJECTS_RUN" == 0 && -n "$PROJECTS" ]]; then
    # shellcheck disable=SC2086 # PROJECTS is a word list of manifest keys
    node genesis/orchestrator/gate-runner.mjs --shadow-rust-style "$STYLE_SHADOW_PROJECT_BASE" "$GATE_COMMIT" scoped "$STYLE_SHADOW_REPORT" $PROJECTS || true
  fi
fi

# ── Preflight (seconds) ──────────────────────────────────────────
# The careless misses that have each cost a long gate run: an uninitialised submodule, an
# unbuilt workspace dist, a Rust read the gate key cannot name, a dirty closure that will record
# no evidence. One line per check, each REFUSED/WARN naming its cure, every REFUSED live at once.
# gate-runner runs the same checks for a standalone `just gate`; GATE_PREFLIGHT_DONE skips them
# per gate here. Run on the selection before the PVC and sweettest filters (a superset) and before
# the slower legs below, so its reds are live first. cargo-deny bans lives here now, and is not
# optional: there is no switch that skips this block.
if [ -n "$PROJECTS" ]; then
  # shellcheck disable=SC2086 # PROJECTS is a word list of manifest keys
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  node genesis/orchestrator/gate-preflight.mjs --projects $PROJECTS
  READING_STATUS=$?
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" preflight ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  READING_STATUS=$?
  if [ "$READING_STATUS" -ne 0 ]; then
    leg_red preflight "a seconds check refused (above); its cure is printed beside it"
  fi
fi
export GATE_PREFLIGHT_DONE=1

# ── Fence: the native ask before the gates ───────────────────────
# GATE_FENCE_SCOPE=shadow|on|off. The fence shadow reads a sibling's green only when this device's landed
# epr says that the push left the judge alone; the gates' own code cannot say it, because it is the
# pushed one. Asked here (gate-fence-ask.mjs: one line when there is no answer, never a refusal) and
# handed to every gate as a file and its digest, bound to this push. No gate, no ask.
# It is asked again after the last gate (Fence: the native ask after the gates).
#
# GATE_FENCE_SCOPE=on arms the live rule, under which a gate may take a sibling's green although the push changes
# gate code. That needs a second key, `fence_scope.mode` prove or on in the pool policy at the destination tip,
# and GATE_CONFLICTS=on, so that late news reaches such a green. It also needs this running hook to be the pushed
# one, and an answer from the epr that the destination's own resolver finds. If one is missing: one line, and the
# shadow. An armed hook asks the second time itself and enforces the answer (Fence: enforce).
unset -v GATE_FENCE_ANSWER GATE_FENCE_ANSWER_SHA256 GATE_FENCE_REFS
FENCE_ARMED="" # `true` when armed
FENCE_MODE=""  # then `prove` or `on`
if [ "${GATE_FENCE_SCOPE:-shadow}" != off ] && [ -n "$PROJECTS" ] && [ -f genesis/orchestrator/gate-fence-ask.mjs ]; then
  # The whole ask is held to 11 s and killed at 12: its own limit of 10 s is on the programs it starts, and a
  # read of a file can hang as well. It writes to files and never to a pipe, which a helper that outlives it
  # would keep open, and the hook would wait. Each ask has new files, so that helper writes to none that is read
  # again, and only a bounded part is read. The hook prints the lines itself: `timeout` puts the ask in a
  # background process group, which a terminal with `tostop` set stops when it writes there.
  fence_ask() {
    local status=0
    rm -f -- "$FENCE_DIR/out" "$FENCE_DIR/err"
    "$(command -v gnutimeout || command -v gtimeout || command -v timeout || echo timeout)" -k 1 11 \
      node genesis/orchestrator/gate-fence-ask.mjs "$@" --root "$HOOK_WORK_TREE" >"$FENCE_DIR/out" 2>"$FENCE_DIR/err" || status=$?
    head -c 4096 -- "$FENCE_DIR/err" >&2 || true
    return "$status"
  }
  fence_limit() { # seconds, command
    local seconds="$1"
    shift
    "$(command -v gnutimeout || command -v gtimeout || command -v timeout || echo timeout)" -k 1 "$seconds" "$@"
  }
  # Sets FENCE_RELEASE when all but the answer is there to arm, else FENCE_WHY.
  fence_keys() {
    local running pushed resolver
    FENCE_RELEASE=""
    FENCE_WHY="GATE_CONFLICTS is not on"
    [ "${GATE_CONFLICTS:-off}" = on ] || return 0
    FENCE_WHY="the push is not of dev"
    [ -n "${LIVE_DEV_SHA:-}" ] || return 0
    FENCE_WHY="fence_scope.mode is not prove or on in the pool policy at the destination"
    FENCE_MODE=$(git --no-replace-objects show "$LIVE_DEV_BASE:genesis/agentic/pool-policy.json" 2>/dev/null | fence_limit 10 node -e '
try { process.stdout.write(JSON.parse(require("node:fs").readFileSync(0, "utf8")).fence_scope.mode); } catch {}') || FENCE_MODE=""
    case "$FENCE_MODE" in prove | on) ;; *) return 0 ;; esac
    FENCE_WHY="this running hook is not the pushed .husky/pre-push.bash"
    running=$(git hash-object --no-filters -- "$HOOK_RUNNING_COPY" 2>/dev/null) || running=""
    pushed=$(git --no-replace-objects rev-parse --verify --quiet "$LIVE_DEV_SHA:.husky/pre-push.bash") || pushed=""
    [ -n "$running" ] && [ "$running" = "$pushed" ] || return 0
    # The copy in this checkout is a file of the push: it could name an epr that the push built. No fallback either.
    FENCE_WHY="the landed epr could not be found"
    resolver="$(CDPATH="" cd -- "$FENCE_DIR" && pwd -P)/device-epr.mjs"
    git --no-replace-objects show "$LIVE_DEV_BASE:genesis/orchestrator/device-epr.mjs" 2>/dev/null >"$resolver" || return 0
    FENCE_RELEASE=$(fence_limit 10 node "$resolver" </dev/null 2>/dev/null) || FENCE_RELEASE=""
  }
  # The branches of the push for this shadow alone, a deleted one too. GATE_PUSH_REFS, which the live fence
  # reads, leaves deletions out, and the rule speaks only for a push of dev alone. Two lines already say that
  # it is not, and the list ends there: one exported value over 128 KiB (some 1,100 deletions) would keep
  # every later program of this hook from starting, the gates too.
  GATE_FENCE_REFS=""
  FENCE_BRANCHES=0
  for PUSH_LINE in "${PUSH_LINES[@]}"; do
    read -r _ FENCE_PUSHED FENCE_REF FENCE_TIP <<<"$PUSH_LINE"
    [[ "$FENCE_REF" == refs/heads/* ]] || continue
    GATE_FENCE_REFS+="$FENCE_REF $FENCE_PUSHED $FENCE_TIP"$'\n'
    FENCE_BRANCHES=$((FENCE_BRANCHES + 1))
    [ "$FENCE_BRANCHES" -lt 2 ] || break
  done
  export GATE_FENCE_REFS
  if FENCE_DIR=$(mktemp -d 2>/dev/null); then
    gate_remove_fence_answer() { rm -rf -- "$FENCE_DIR" || true; } # as gate_remove_fence_ledger
    HOOK_ON_EXIT="$HOOK_ON_EXIT gate_remove_fence_answer"
    GATE_FENCE_ANSWER="$FENCE_DIR/answer"
    FENCE_RELEASE=""
    [ "${GATE_FENCE_SCOPE:-shadow}" != on ] || fence_keys
    if fence_ask "$GATE_FENCE_ANSWER" ${FENCE_RELEASE:+--print-reader}; then
      GATE_FENCE_ANSWER_SHA256=$(head -c 64 -- "$FENCE_DIR/out") || GATE_FENCE_ANSWER_SHA256=""
    else
      GATE_FENCE_ANSWER_SHA256=""
      echo "[gate] fence-scope (shadow): no native answer: the ask itself did not finish" >&2
    fi
    [ -z "$GATE_FENCE_ANSWER_SHA256" ] || export GATE_FENCE_ANSWER GATE_FENCE_ANSWER_SHA256
    if [ -n "$FENCE_RELEASE" ]; then
      # Kept here and in no file: what the second answer is compared with is out of the gates' reach.
      {
        read -r _
        read -r FENCE_RAN
        read -r FENCE_READER_CID
        read -r FENCE_READER_COMMIT
        read -r FENCE_NATIVE_SHA256
      } <<<"$(head -c 4096 -- "$FENCE_DIR/out")" || true
      if [ "$FENCE_RAN" = "$FENCE_RELEASE" ] && [[ "$FENCE_READER_CID" =~ ^[a-z0-9]+$ && "$FENCE_READER_COMMIT" =~ ^[0-9a-f]+$ && "$FENCE_NATIVE_SHA256" =~ ^[0-9a-f]{64}$ ]]; then
        FENCE_ARMED=true
      else
        FENCE_WHY="the landed epr gave no answer"
      fi
    fi
    [ "${GATE_FENCE_SCOPE:-shadow}" != on ] || [ -n "$FENCE_ARMED" ] ||
      echo "[gate] fence-scope: the live rule is not armed: $FENCE_WHY; the shadow reads" >&2
  else
    echo "[gate] fence-scope (shadow): no native answer: no scratch file could be made" >&2
  fi
fi
# ── Fence: end ───────────────────────────────────────────────────

# ── Push record ──────────────────────────────────────────────────
# GATE_CONFLICTS=off|shadow|on (default off: no file, nothing started). For a push of dev each gate that
# reuses a sibling's green writes down here what it knew then (gate-push-record.mjs), and after the landing
# late news is compared with it. A push that this hook ends leaves no file.
unset -v GATE_PUSH_RECORD
case "${GATE_CONFLICTS:-off}" in
  shadow | on)
    if [ -n "$LIVE_DEV_SHA" ] && [ -n "$PROJECTS" ]; then
      gate_remove_push_record() { [ "${HOOK_EXIT_RC:-1}" -eq 0 ] || rm -f -- "$GATE_PUSH_RECORD"; }
      GATE_PUSH_RECORD="$(git rev-parse --path-format=absolute --git-common-dir)/landing/push-record/$GATE_READING_RUN_ID"
      if mkdir -p "${GATE_PUSH_RECORD%/*}" 2>/dev/null &&
        printf 'push - {"v":1,"commit":"%s","ref":"refs/heads/dev","tip":"%s","fence":%s}\n' \
          "$LIVE_DEV_SHA" "$LIVE_DEV_BASE" "${FENCE_ARMED:-false}" 2>/dev/null >"$GATE_PUSH_RECORD"; then
        # Before late news is started, which would read it.
        HOOK_ON_EXIT="gate_remove_push_record $HOOK_ON_EXIT"
        export GATE_PUSH_RECORD
      else
        unset -v GATE_PUSH_RECORD
        echo "[pre-push] push record: it could not be made, so late news will not reach the greens reused by this push" >&2
        [ -z "${FENCE_ARMED:-}" ] || echo "[gate] fence-scope: the live rule is not armed: it needs the push record; the shadow reads" >&2
        FENCE_ARMED=""
      fi
    fi
    ;;
esac
# ── Push record: end ─────────────────────────────────────────────

# ── Humans/Presences Schema Validation + Freshness ───────────────
#
# When genesis/data/humans/ or genesis/data/presences/ markdown changes,
# validate schemas and ensure the generated humans.json / presences.json
# artifacts are fresh relative to their markdown sources.
if echo "$CHANGED" | grep -qE "genesis/data/humans/|genesis/data/presences/"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  echo "[pre-push] Validating humans and presences schemas..."
  humans_red=""
  (cd genesis/seeder && pnpm run validate:humans) || humans_red="validate:humans"
  (cd genesis/seeder && pnpm run validate:presences) || humans_red="$humans_red validate:presences"

  echo "[pre-push] Regenerating humans.json / presences.json from markdown sources..."
  (cd genesis/seeder && pnpm run build:data) || humans_red="$humans_red build:data"

  if ! git diff --quiet -- genesis/data/humans/humans.json genesis/data/presences/presences.json 2>/dev/null; then
    echo "[pre-push] ERROR: humans.json or presences.json is stale relative to markdown sources."
    echo "  Re-run '(cd genesis/seeder && pnpm run build:data)' and stage the changes before pushing."
    humans_red="$humans_red stale-json"
  fi
  if [ -n "$humans_red" ]; then
    leg_red humans-presences "$humans_red"
  else
    echo "[pre-push] humans/presences validation ✓"
  fi
  READING_STATUS=0
  [ -z "$humans_red" ] || READING_STATUS=1
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" humans-presences ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# ── CID-addressed artifact freshness (source .md ↔ generated CID twin) ──
#
# The seeder's cid-artifact-integrity guard lives in genesis/seeder, but the edit that
# BREAKS it is a source .md under genesis/docs/content/elohim-protocol — which selects the
# elohim-storybook gate project, never `genesis`. So the deterministic-floor guard existed
# and CI (elohim-genesis #1522) was the first observer: manifesto.json's blobHash/blobCid
# dangled while seven manifesto.md commits shipped. Key the freshness check to the SOURCE
# side, not the generator's directory. Pure node+tsx (~0.6s) → PVC-EXEMPT BY OMISSION.
if echo "$CHANGED" | grep -qE "^genesis/docs/content/elohim-protocol/|^genesis/data/lamad/content/"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  READING_STATUS=0
  echo "[pre-push] Verifying CID-addressed artifacts are fresh relative to their source .md..."
  if ! (cd genesis/seeder && pnpm run sync:cid-artifacts:check); then
    READING_STATUS=1
    echo "[pre-push] ERROR: a CID-addressed artifact drifted from its source .md — /blob/<hash> would 404."
    echo "  Run: (cd genesis/seeder && pnpm run sync:cid-artifacts) and stage the regenerated JSON."
    leg_red cid-artifacts "a CID twin drifted from its source .md; (cd genesis/seeder && pnpm run sync:cid-artifacts)"
  else
    echo "[pre-push] CID-artifact freshness ✓"
  fi
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" cid-artifacts ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# ── Device Archetype Validation ──────────────────────────────────
#
# When device archetype markdown files change, validate frontmatter
# against devices.schema.json and regenerate devices.json.
if echo "$CHANGED" | grep -qE "genesis/data/devices/"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  echo "[pre-push] Validating device archetypes..."
  devices_red=""
  (cd genesis/seeder && pnpm run validate:devices) || devices_red="validate:devices"

  echo "[pre-push] Regenerating devices.json from markdown sources..."
  (cd genesis/seeder && pnpm run generate:devices) || devices_red="$devices_red generate:devices"

  if ! git diff --quiet -- genesis/data/devices/devices.json 2>/dev/null; then
    echo "[pre-push] ERROR: devices.json is stale relative to markdown sources."
    echo "  Re-run 'pnpm --filter holochain-seeder run generate:devices' and stage the changes before pushing."
    devices_red="$devices_red stale-json"
  fi
  if [ -n "$devices_red" ]; then
    leg_red device-archetypes "$devices_red"
  else
    echo "[pre-push] device archetype validation ✓"
  fi
  READING_STATUS=0
  [ -z "$devices_red" ] || READING_STATUS=1
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" device-archetypes ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# ── Deployment ↔ Archetype Resource-Conformance Validation ───────
#
# When deployments.json, a per-human manifest, the archetype budget floor, or
# the validator itself changes, run validate:deployments — cross-refs (humanId,
# deviceArchetype) AND resource conformance: every consolidated human's effective
# conductor resources meet its deviceArchetype floor (archetype-resource-budgets.json),
# and explicit-manifest humans (adam) match their declared edgenode* budget.
# Closes the drift that silently under-provisioned adam vs its family-node-base
# archetype-mate (backlog archetype-resource-conformance-validation-gap) — the
# validator existed but was never gated (seeder-validate-deployments-stale-validator).
if echo "$CHANGED" | grep -qE "genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/humans/|genesis/data/devices/archetype-resource-budgets\.json|genesis/seeder/src/validate-deployments\.ts"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  echo "[pre-push] Validating deployments ↔ archetype resource conformance..."
  if (cd genesis/seeder && pnpm run validate:deployments); then
    READING_STATUS=0
    echo "[pre-push] deployments resource-conformance ✓"
  else
    READING_STATUS=1
    leg_red deployments-conformance "pnpm run validate:deployments failed"
  fi
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" deployments-conformance ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# Runtime-manifest pin/render conformance. 2026-09-05: every active human is
# pinned, so Unpinned is now REFUSE (exit 65), alongside CID/resource drift.
# Use the same pool resolver as native gate.projects; no prebuilt binary needed.
RUNTIME_PINS_PATHS="bridges/k8s/|elohim/ark/core/|genesis/orchestrator/data/deployments\.json|genesis/orchestrator/manifests/runtime/|genesis/data/devices/archetype-resource-budgets\.json|scripts/ci/conductor-split-budget\.sh"
# A cargo build, not a seconds check: a hand-over leaves it to the dev landing, which runs it.
if [ -n "$PUSH_IS_HANDOVER" ] && echo "$CHANGED" | grep -qE "$RUNTIME_PINS_PATHS"; then
  echo "[pre-push] hand-over: runtime manifest pin/render conformance not run (cargo run k8s-bridge); the dev landing runs it."
fi
if [ -z "$PUSH_IS_HANDOVER" ] && echo "$CHANGED" | grep -qE "$RUNTIME_PINS_PATHS"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  echo "[pre-push] Verifying runtime manifest pins and rendered resources..."
  if (
    k8s_repo_root="$(git rev-parse --show-toplevel)"
    source "$k8s_repo_root/genesis/agentic/bin/pool-lib.sh"
    k8s_pool_family="$(detect_family "$k8s_repo_root")"
    export CARGO_TARGET_DIR="$(slot_path "$k8s_pool_family" k8s-bridge dev)"
    export CARGO_BUILD_JOBS=2 RUSTFLAGS="" RUSTC_WRAPPER=""
    cargo run -q --manifest-path bridges/k8s/Cargo.toml --bin k8s-bridge -- verify --deployments genesis/orchestrator/data/deployments.json --manifests-dir genesis/orchestrator/manifests/runtime
  ); then
    READING_STATUS=0
    echo "[pre-push] runtime manifest pin/render conformance ✓"
  else
    READING_STATUS=1
    leg_red runtime-manifest-pins "k8s-bridge verify refused (above)"
  fi
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" runtime-manifest-pins ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi


# ── Account Package Schema Validation ────────────────────────────
#
# When account packages or their source data change, validate the
# generated JSON against account-package.schema.json. Catches field
# drift (e.g. missing relationshipType) before it reaches CI/deploy.
if echo "$CHANGED" | grep -qE "genesis/data/account-packages/|genesis/data/humans/|genesis/seeder/src/account-package\.ts"; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  echo "[pre-push] Validating account packages against schema..."
  if (cd genesis/seeder && pnpm run validate:account-packages); then
    READING_STATUS=0
    echo "[pre-push] account-packages validation ✓"
  else
    READING_STATUS=1
    leg_red account-packages "pnpm run validate:account-packages failed"
  fi
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" account-packages ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# ── .ci-ignore freshness (projected from the .epr-meta manifest ci-trigger cascade) ──
#
# When any .epr-meta manifest or the generated .ci-ignore changes, ensure .ci-ignore is
# fresh relative to the root .epr-meta manifest ci-trigger leg. Fail-open if python3 is
# absent (degraded shell) — same posture as the node-guarded blocks above.
if echo "$CHANGED" | grep -qE "(^|/)\.epr-meta(/|$)|^\.ci-ignore$"; then
  if command -v python3 >/dev/null 2>&1; then
    READING_STARTED_S=$SECONDS
    READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    READING_STATUS=0
    echo "[pre-push] Verifying .ci-ignore is fresh relative to the .epr-meta manifest ci-trigger leg..."
    if ! python3 .claude/scripts/ci-ignore-projector.py --verify; then
      READING_STATUS=1
      echo "[pre-push] ERROR: .ci-ignore is stale relative to the root .epr-meta manifest."
      echo "  Run: python3 .claude/scripts/ci-ignore-projector.py && git add .ci-ignore"
      leg_red ci-ignore-freshness ".ci-ignore stale; python3 .claude/scripts/ci-ignore-projector.py"
    else
      echo "[pre-push] .ci-ignore freshness ✓"
    fi
    READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
    gate_step_reading "$READING_STATUS" ci-ignore-freshness ran \
      "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
  fi
fi

# ── .epr-meta compose-gate (author-time rule evaluation over the push range) ──
#
# The commit-time gate (.husky/pre-commit) is the primary; this is the backstop for commits made
# with --no-verify at commit time but pushed normally. Same pure engine (_lib/epr_meta.py) over the
# push range instead of the staged set. Pure-python (~ms), so it is PVC-EXEMPT BY OMISSION: never in
# HEAVY_GATES and never deferrable. Fail-open if python3 OR
# the gate script is absent (a branch predating the gate must never be blocked).
if command -v python3 >/dev/null 2>&1 && [ -f .claude/scripts/epr-meta-git-gate.py ]; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  READING_STATUS=0
  # The pushed object, not the checkout's HEAD: HEAD can differ (an explicit sha push) or move mid-push.
  RANGE_HEAD="${GATE_COMMIT:-HEAD}"
  RANGE_BASE=$(git merge-base origin/dev "$RANGE_HEAD" 2>/dev/null || echo "$RANGE_HEAD~1")
  if ! python3 .claude/scripts/epr-meta-git-gate.py --range "${RANGE_BASE}..${RANGE_HEAD}"; then
    READING_STATUS=1
    echo "[pre-push] ERROR: .epr-meta compose-gate rejected a change in this push range."
    echo "  Acknowledge (ask-class): EPR_META_ACK=1 git push   |   bypass all: git push --no-verify"
    leg_red epr-meta-compose "the compose-gate rejected a change in this push range"
  else
    echo "[pre-push] .epr-meta compose-gate ✓"
  fi
  READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  gate_step_reading "$READING_STATUS" epr-meta-compose ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

# ── T2 receipt (mandatory for serving paths on a push to dev or main) ──
# The receipt script owns policy: serving paths require a complete current-source
# household proof when a pushed ref is dev or main, and print the receipt still owed
# otherwise (steward ruling 2026-11-24); other dataplane paths warn unless T2_RECEIPT=strict.
# It is handed every remote ref of the raw push, deletes and notes included (a push that deletes
# dev or main is an integration push); an empty list leaves the receipt mandatory. Advisory
# misses already exit 0. Propagate every nonzero result so a mandatory refusal or an unreadable
# gate can never become a successful push here.
T2_LIST=$(mktemp)
printf '%s\n' "$CHANGED" > "$T2_LIST"
T2_TARGETS=$(mktemp)
T2_REVS=$(mktemp)
for T2_LINE in "${PUSH_LINES[@]}"; do
  read -r _ T2_SHA T2_REF _ <<<"$T2_LINE"
  printf '%s\n' "$T2_REF" >> "$T2_TARGETS"
  # The receipt must have witnessed each commit pushed to dev or main, not the checkout.
  case "$T2_REF" in
    refs/heads/dev | refs/heads/main) [ "$T2_SHA" = "$ZERO_SHA" ] || printf '%s\n' "$T2_SHA" >> "$T2_REVS" ;;
  esac
done
T2_STATUS=0
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
if [ "${T2_RECEIPT-}" = "strict" ]; then
  bash genesis/orchestrator/scripts/t2-receipt.sh --changed "$T2_LIST" --targets "$T2_TARGETS" --revs "$T2_REVS" --strict || T2_STATUS=$?
else
  bash genesis/orchestrator/scripts/t2-receipt.sh --changed "$T2_LIST" --targets "$T2_TARGETS" --revs "$T2_REVS" || T2_STATUS=$?
fi
rm -f "$T2_LIST" "$T2_TARGETS" "$T2_REVS"
READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
gate_step_reading "$T2_STATUS" t2-receipt ran \
  "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
T2_STATUS=$?
[ "$T2_STATUS" -eq 0 ] || leg_red t2-receipt "household serving receipt refused (exit $T2_STATUS, above)"

prepare_landing_intent "$PROJECTS"

# ── Hand-over lane: every seconds check above has run ────────────
# What follows is long: PVC reclamation, the project gate recipes, the household epr landing (dev
# only) and the warn-only brit advisory. A hand-over runs none of them; its reds above still refuse,
# and its success is the record (handover_finish, through pass_or_refuse and hook_pass).
if [ -n "$PUSH_IS_HANDOVER" ]; then
  [ -z "$PROJECTS" ] ||
    echo "[pre-push] hand-over: project gates not run here: $(echo $PROJECTS) (preflight ran above); a dev landing of this head runs or reuses each."
  pass_or_refuse
fi

# ── Project filter ────────────────────────────────────────────────
# Projects are stable manifest keys; the shared runner resolves directories.
# Whole names only: grep -w took eprfs for selected when only eprfs-live-corpus was.
has_project() {
  local name
  for name in $PROJECTS; do
    if [ "$name" = "$1" ]; then return 0; fi
  done
  return 1
}
drop_project() {
  DROP_NAME="$1"
  NEW_P=""
  for p in $PROJECTS; do
    [ "$p" = "$DROP_NAME" ] && continue
    NEW_P="$NEW_P $p"
  done
  PROJECTS=$(echo "$NEW_P" | sed 's/^ //')
}

# ── Selective gate skip (SKIP_SWEETTEST) ──────────────────────────
# Drop ONLY the sweettest compile-check while keeping every other gate.
# CI still runs sweettest as a backstop, so this trades a local pre-CI
# catch for push speed — narrower than the all-or-nothing HUSKY=0.
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
if [ "${SKIP_SWEETTEST-}" = "1" ] && has_project sweettest-check; then
  drop_project "sweettest-check"
  echo "[pre-push] SKIP_SWEETTEST=1 — skipping sweettest compile-check (CI still runs it)."
fi

# ── Sweettest tiering (integration layer) ─────────────────────────
# sweettest-check compiles the full Holochain conductor — keep it at the
# integration boundary (push to dev/main), not on every feature push.
# RUN_SWEETTEST=1 forces it anywhere; CI's DNA pipeline is the backstop.
if has_project sweettest-check && [ "${RUN_SWEETTEST-}" != "1" ]; then
  IS_INTEGRATION_PUSH=0
  for ref in $PUSH_TARGETS; do
    case "$ref" in
      refs/heads/dev|refs/heads/main) IS_INTEGRATION_PUSH=1 ;;
    esac
  done
  if [ "$IS_INTEGRATION_PUSH" = "0" ]; then
    drop_project "sweettest-check"
    echo "[pre-push] sweettest-check: integration-layer gate — deferred (push target is not dev/main)."
    echo "           It runs on the dev push; CI DNA pipeline is the backstop. Force now: RUN_SWEETTEST=1 git push"
  fi
fi
READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
gate_step_reading 0 sweettest ran \
  "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"

# No project source changes — let it through
if [ -z "$PROJECTS" ]; then
  pass_or_refuse
fi

# ── PVC-pressure strategy (policy-driven) ─────────────────────────
# Budget from genesis/agentic/pool-policy.json (fail-soft defaults). At the
# soft watermark: reclaim first via the guarded enforce ladder (it never
# touches this push's family or any slot a live cargo holds). At the hard
# ceiling: defer heavy Rust gates with a loud banner instead of cold-building
# tens of GB mid-push. FORCE_HEAVY_GATES=1 overrides the deferral.
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
REPO_TOP="$(git rev-parse --show-toplevel 2>/dev/null || true)"
POOL_POLICY="$REPO_TOP/genesis/agentic/pool-policy.json"
SOFT_PCT=88; HARD_PCT=92
if command -v jq >/dev/null 2>&1 && [ -f "$POOL_POLICY" ]; then
  SOFT_PCT=$(jq -r '.volume_soft_pct // 88' "$POOL_POLICY" 2>/dev/null || echo 88)
  HARD_PCT=$(jq -r '.volume_hard_pct // 92' "$POOL_POLICY" 2>/dev/null || echo 92)
fi
# df wrapped in `|| true` INSIDE the substitution: under `sh -e` + pipefail a
# failing df would otherwise abort the entire hook (review C3) — a trailing
# `|| echo` after the pipe can't help, pipefail already failed the assignment.
DISK_PCT=$({ df -P /projects 2>/dev/null || true; } | awk 'NR==2 {gsub("%","",$5); print $5}')
HEAVY_GATES="elohim-storage epr-storage doorway steward-node elohim-sdk elohim-compute elohim-epr eprfs seam-contracts sweettest-check domain-types"

if [ -n "${DISK_PCT:-}" ] && [ "$DISK_PCT" -ge "$SOFT_PCT" ] && [ "${CARGO_TARGET_POOL_NO_ENFORCE:-0}" != "1" ]; then
  CARGO_POOL_BIN="$REPO_TOP/genesis/agentic/bin/cargo-pool"
  if [ -x "$CARGO_POOL_BIN" ]; then
    echo "[pre-push] disk at ${DISK_PCT}% >= soft ${SOFT_PCT}% — reclaiming via pool policy before gates..."
    # Export the pushing family explicitly (review D4): if this push runs
    # from a checkout outside .claude/worktrees, protected_families would
    # otherwise not associate the pushing branch's family with a live
    # session — the env override makes the protection authoritative.
    PUSH_FAMILY=""
    if [ -f "$REPO_TOP/genesis/agentic/bin/pool-lib.sh" ]; then
      # Use the pool's family authority here too; do not maintain a second
      # branch-name parser in the hook.
      source "$REPO_TOP/genesis/agentic/bin/pool-lib.sh"
      PUSH_FAMILY="$(detect_family "$REPO_TOP" 2>/dev/null || true)"
    fi
    if command -v timeout >/dev/null 2>&1; then
      CARGO_TARGET_POOL_FAMILY="${PUSH_FAMILY:-}" timeout 300 bash "$CARGO_POOL_BIN" enforce --yes --quiet 2>/dev/null || true
    else
      CARGO_TARGET_POOL_FAMILY="${PUSH_FAMILY:-}" bash "$CARGO_POOL_BIN" enforce --yes --quiet 2>/dev/null || true
    fi
    DISK_PCT=$({ df -P /projects 2>/dev/null || true; } | awk 'NR==2 {gsub("%","",$5); print $5}')
    echo "[pre-push] disk now at ${DISK_PCT:-?}%"
  fi
fi

if [ -n "${DISK_PCT:-}" ] && [ "$DISK_PCT" -ge "$HARD_PCT" ] && [ "${FORCE_HEAVY_GATES-}" != "1" ]; then
  DEFERRED=""
  for h in $HEAVY_GATES; do
    if has_project "$h"; then
      DEFERRED="$DEFERRED $h"
      drop_project "$h"
    fi
  done
  if [ -n "$DEFERRED" ]; then
    echo ""
    echo "!!============================================================!!"
    echo "!! DEFERRED-BY-PVC: disk at ${DISK_PCT}% >= hard ${HARD_PCT}% ceiling"
    echo "!! Heavy Rust gates NOT run:$DEFERRED"
    echo "!! CI remains the backstop on dev. To run them now:"
    echo "!!   bash genesis/agentic/bin/cargo-pool enforce --yes   # reclaim"
    echo "!!   FORCE_HEAVY_GATES=1 git push                        # override"
    echo "!!============================================================!!"
    echo ""
  fi
fi

READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
gate_step_reading 0 resource-check ran \
  "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"

# Re-check: pressure deferral may have emptied the project list.
if [ -z "$PROJECTS" ]; then
  echo "[pre-push] all detected gates deferred — push allowed (CI backstop)."
  pass_or_refuse
fi

# Resource Guard — pause rust-analyzer during manifest-declared gates.
#
# Pause rust-analyzer during gate runs to free ~8.8GB of active RAM.
# SIGSTOP freezes the process (no new allocations, OS can reclaim pages).
# SIGCONT resumes on any exit — normal, error, or signal.

#
# A rust-analyzer the device's resident language server started (`epr lsp serve --device`
# marks each child ELOHIM_SESSION_ID=lsp-device) is never paused: it serves every attached
# session, and freezing it stalls all of their editors. Its flycheck builds already yield to a
# running gate (cargo-disk-guard Rule 4). Only strays — a per-session server, an editor's own — are paused.
# Read environ without a pipe so grep's early exit cannot trigger SIGPIPE under pipefail.
ra_strays() {
  local pid
  for pid in $(pgrep -f rust-analyzer 2>/dev/null || true); do
    if grep -qxz -- 'ELOHIM_SESSION_ID=lsp-device' "/proc/$pid/environ" 2>/dev/null; then
      continue
    fi
    echo "$pid"
  done
}

RA_PIDS=""
if command -v pgrep >/dev/null 2>&1; then
  RA_PIDS=$(ra_strays)
fi

resume_rust_analyzer() {
  if [ -n "$RA_PIDS" ]; then
    for pid in $RA_PIDS; do
      kill -CONT "$pid" 2>/dev/null || true
    done
  fi
}


if [ -n "$RA_PIDS" ]; then
  RA_COUNT=$(echo "$RA_PIDS" | wc -l | tr -d ' ')
  echo "  Pausing $RA_COUNT rust-analyzer process(es) to free RAM..."
  for pid in $RA_PIDS; do
    kill -STOP "$pid" 2>/dev/null || true
  done
  # Resumed on any exit — normal, error or signal — beside the berth release (one EXIT trap).
  HOOK_ON_EXIT="resume_rust_analyzer $HOOK_ON_EXIT"
fi

# ── Run Gates ─────────────────────────────────────────────────────

PROJECT_COUNT=$(echo "$PROJECTS" | wc -w | tr -d ' ')
DISPLAY_LIST=$(echo "$PROJECTS" | tr ' ' ', ')

echo ""
echo "============================================"
echo "  PRE-PUSH GATE: Changes detected"
echo "============================================"
echo "  Projects: $DISPLAY_LIST"
echo ""

TOTAL_START=$(date +%s)
FAILED=""
RESULTS=""
INDEX=0

# ── Carry: offer before the loop ──────────────────────────────────
# gate-carry.mjs owns the decision (planCarry over the Carrier contract), the capacity question
# (`berth room cargo`) and the switch, GATE_CARRY=off|shadow|on (default shadow). This hook only
# calls it: `offer` prints one "<project><TAB><handle>" line per step it carried and says the rest
# on stderr; the loop skips a carried step; `collect` reports it after the loop, and the exit trap
# withdraws whatever was not collected. With nothing carried the loop below runs as it always has.
# Only an explicit GATE_CARRY=on may honour the helper's stdout: under off the helper is not called,
# under shadow (the default) or anything else its stdout is discarded, and under on a row counts only
# when its project is one being pushed and its handle directory holds handle.json. A helper that is
# missing, exits non-zero or prints garbage leaves the loop exactly as it was.
GATE_CARRIED=""
GATE_CARRY_LEFT=""
gate_carry_handles() { local p h; while IFS=$'\t' read -r p h; do [ -z "$h" ] || echo "$h"; done <<<"$GATE_CARRIED"; }
gate_carried() { local p h; while IFS=$'\t' read -r p h; do [ "$p" = "$1" ] && return 0; done <<<"$GATE_CARRIED"; return 1; }
gate_carry_withdraw() {
  [ -n "$GATE_CARRIED" ] || return 0
  # shellcheck disable=SC2046 # one handle directory per line
  node genesis/orchestrator/gate-carry.mjs withdraw $(gate_carry_handles) || true
}
# A carried step that went red counts as a red for GATE_ON_RED=stop before it is collected.
gate_carry_red() {
  local h status
  for h in $(gate_carry_handles); do
    status=$(node genesis/orchestrator/gate-carry.mjs peek "$h" 2>/dev/null) || continue
    case "$status" in running | 0) ;; *) return 0 ;; esac
  done
  return 1
}
HOOK_ON_EXIT="gate_carry_withdraw $HOOK_ON_EXIT"
GATE_CARRY_MODE="${GATE_CARRY:-shadow}"
GATE_CARRY_USED=""
if [ "$GATE_CARRY_MODE" = on ]; then
  # shellcheck disable=SC2086 # PROJECTS is a word list of manifest keys
  # Kept whatever offer exits with: a handle it printed is a step running, and the trap must see it.
  GATE_CARRY_RAW=$(node genesis/orchestrator/gate-carry.mjs offer $PROJECTS || true)
  while IFS=$'\t' read -r CARRY_P CARRY_H; do
    [ -n "$CARRY_P$CARRY_H" ] || continue
    case " $PROJECTS " in
      *" $CARRY_P "*) [ -n "$CARRY_H" ] && [ -f "$CARRY_H/handle.json" ] && { GATE_CARRIED="$GATE_CARRIED${GATE_CARRIED:+$'\n'}$CARRY_P"$'\t'"$CARRY_H"; continue; } ;;
    esac
    echo "[pre-push] carry: dropped a row from gate-carry offer that names no carried step here: ${CARRY_P:-?} ${CARRY_H:-?}" >&2
  done <<<"$GATE_CARRY_RAW"
elif [ "$GATE_CARRY_MODE" != off ]; then
  # shellcheck disable=SC2086
  node genesis/orchestrator/gate-carry.mjs offer $PROJECTS >/dev/null || true
fi

GATE_INLINE="$PROJECTS"
if [ -n "$GATE_CARRIED" ]; then
  GATE_CARRY_USED=1
  GATE_INLINE=""
  for PROJECT in $PROJECTS; do gate_carried "$PROJECT" || GATE_INLINE="$GATE_INLINE $PROJECT"; done
fi
GATE_SECONDS_SUM=0
# ── Carry: offered

NOT_RUN=""
SLOT_NOT_RUN=""
SLOT_NOT_RUN_HOLDER=""
STOP_REASON=""
gate_slot_not_run_holder() {
  local project="$1"
  [ -n "${GATE_LIVE_RUN:-}" ] || { echo "slot held by holder details unavailable"; return; }
  node -e '
const fs = require("node:fs");
const [path, project] = process.argv.slice(1);
try {
  const events = fs.readFileSync(path, "utf8").split("\n").filter(Boolean).map(JSON.parse);
  const found = events.findLast(event => event.kind === "not-run" && event.project === project);
  // A gate its environment stopped before the recipe (reason "environment") holds no slot of anyone
  // else; its holder field already reads "blocked: <why>".
  if (found?.reason === "environment") process.stdout.write(found.holder || "blocked by the environment");
  else process.stdout.write(`slot held by ${found?.holder || "holder details unavailable"}`);
} catch { process.stdout.write("slot held by holder details unavailable"); }
' "$GATE_LIVE_RUN" "$project"
}
# shellcheck disable=SC2206 # GATE_INLINE is a word list of manifest keys
PROJECT_LIST=($GATE_INLINE)
# The next gate, $PROJECT, of PROJECT_LIST. GATE_ENDED is `passed` or `failed`, or empty when it came to no verdict.
gate_run_next() {
  GATE_ENDED=""
  INDEX=$((INDEX + 1))
  if [ -z "$STOP_REASON" ] && gate_stop_requested; then
    STOP_REASON="stop requested on the live run"
    honour_stop between-gates
  fi
  if [ -z "$STOP_REASON" ] && [ "$GATE_ON_RED_MODE" = stop ] && { [ -n "$FAILED$PREGATE_FAILED" ] || gate_carry_red; }; then
    STOP_REASON="GATE_ON_RED=stop after a red"
  fi
  if [ -n "$STOP_REASON" ]; then
    NOT_RUN="$NOT_RUN $PROJECT"
    return 0
  fi
  PROJECT_START=$(date +%s)
  # The gates after this one: the tap's first red mid-gate reports what continuing costs.
  export GATE_REMAINING="${PROJECT_LIST[*]:$INDEX}"

  # Declares what kind of run this is for the gate-cycle observation (gate-cycle.mjs).
  GATE_EXIT=0
  GATE_RUN_KIND=pre-push RUST_STYLE_SHADOW_V2=0 node genesis/orchestrator/gate-runner.mjs --target "$PROJECT" || GATE_EXIT=$?

  PROJECT_END=$(date +%s)
  PROJECT_ELAPSED=$((PROJECT_END - PROJECT_START))
  GATE_SECONDS_SUM=$((GATE_SECONDS_SUM + PROJECT_ELAPSED))

  if [ "$GATE_EXIT" -eq 73 ]; then
    SLOT_NOT_RUN="$PROJECT"
    SLOT_NOT_RUN_HOLDER="$(gate_slot_not_run_holder "$PROJECT")"
    echo "$PROJECT: NOT RUN: $SLOT_NOT_RUN_HOLDER (${PROJECT_ELAPSED}s; no evidence recorded)"
    NOT_RUN="$NOT_RUN $PROJECT"
    STOP_REASON="$PROJECT $SLOT_NOT_RUN_HOLDER"
    RESULTS="$RESULTS  $PROJECT: NOT RUN (${PROJECT_ELAPSED}s waited)\n"
    echo ""
    return 0
  fi

  # A gate ended by `gate-live.mjs stop --now` (its tap ended the gate's process group; gate-runner
  # recorded nothing for it) is STOPPED, not FAILED, and still refuses the push; nothing after it starts.
  if [ $GATE_EXIT -ne 0 ] && [ -n "$GATE_LIVE_RUN" ] &&
    node genesis/orchestrator/gate-live.mjs stopped --run "$GATE_LIVE_RUN" --gate "$PROJECT" >/dev/null 2>&1; then
    echo "$PROJECT: STOPPED on request (${PROJECT_ELAPSED}s; no evidence recorded)"
    FAILED="$FAILED $PROJECT"
    STOP_REASON="${STOP_REASON:-$PROJECT stopped on request on the live run}"
    RESULTS="$RESULTS  $PROJECT: STOPPED (${PROJECT_ELAPSED}s)\n"
    echo ""
    return 0
  fi
  if [ $GATE_EXIT -ne 0 ]; then
    GATE_ENDED=failed
    echo "$PROJECT: FAILED (${PROJECT_ELAPSED}s)"
    FAILED="$FAILED $PROJECT"
    if [ -n "$GATE_LIVE_RUN" ]; then
      node genesis/orchestrator/gate-live.mjs outlook --run "$GATE_LIVE_RUN" \
        --remaining "${PROJECT_LIST[*]:$INDEX}" >/dev/null 2>&1 || true
    fi
  else
    GATE_ENDED=passed
    echo "$PROJECT: PASSED (${PROJECT_ELAPSED}s)"
  fi
  echo ""

  RESULTS="$RESULTS  $PROJECT: $([ $GATE_EXIT -eq 0 ] && echo PASSED || echo FAILED) (${PROJECT_ELAPSED}s)\n"
}
for PROJECT in $GATE_INLINE; do gate_run_next; done

# ── Carry: collect after the loop ─────────────────────────────────
# A carried step, once started, is always waited for and its verdict reported, under a stop too: a
# stop means nothing new starts, and it started before the loop. Its accounting is the loop's.
if [ -n "$GATE_CARRIED" ]; then
  mapfile -t CARRY_ROWS <<<"$GATE_CARRIED"
  for CARRY_ROW in "${CARRY_ROWS[@]}"; do
    IFS=$'\t' read -r CARRY_PROJECT CARRY_HANDLE <<<"$CARRY_ROW"
    CARRY_STATUS=1
    CARRY_SECONDS=0
    CARRY_SEEN=""
    while IFS= read -r CARRY_LINE; do
      case "$CARRY_LINE" in
        "carry-verdict $CARRY_PROJECT "*) CARRY_SEEN=1; read -r _ _ CARRY_STATUS CARRY_SECONDS <<<"$CARRY_LINE" ;;
        *) printf '%s\n' "$CARRY_LINE" ;;
      esac
    done < <(node genesis/orchestrator/gate-carry.mjs collect "$CARRY_HANDLE")
    # No verdict line: the collect failed. The step is FAILED for this push and its handle stays in
    # the set the exit trap withdraws; only a collected step is cleared.
    if [ -z "$CARRY_SEEN" ]; then
      echo "[pre-push] carry: collect of $CARRY_PROJECT printed no verdict; counting it FAILED and leaving it to be withdrawn" >&2
      GATE_CARRY_LEFT="$GATE_CARRY_LEFT${GATE_CARRY_LEFT:+$'\n'}$CARRY_ROW"
      CARRY_STATUS=1
      CARRY_SECONDS=0
    fi
    GATE_SECONDS_SUM=$((GATE_SECONDS_SUM + CARRY_SECONDS))
    if [ "$CARRY_STATUS" != 0 ]; then
      echo "$CARRY_PROJECT: FAILED (${CARRY_SECONDS}s)"
      FAILED="$FAILED $CARRY_PROJECT"
      if [ -n "$GATE_LIVE_RUN" ]; then
        node genesis/orchestrator/gate-live.mjs outlook --run "$GATE_LIVE_RUN" --remaining "" >/dev/null 2>&1 || true
      fi
    else
      echo "$CARRY_PROJECT: PASSED (${CARRY_SECONDS}s)"
    fi
    echo ""
    RESULTS="$RESULTS  $CARRY_PROJECT: $([ "$CARRY_STATUS" = 0 ] && echo PASSED || echo FAILED) (${CARRY_SECONDS}s)\n"
  done
fi
GATE_CARRIED="$GATE_CARRY_LEFT" # only what was collected is cleared; the exit trap withdraws the rest
# ── Carry: collected

# ── Fence: enforce ────────────────────────────────────────────────
# Only for an armed push that nothing else refuses. The push record names each gate that the live rule let through
# (`admitted`) or that is to be proven (`prove`), and ends with one `done` of every gate, which counts the gate's lines before it.
# They stand when the release that answered before the gates gives the same answer again, `judge-unchanged`, and no
# read failed (`unread`). Otherwise each of them runs in full, and where the record is not whole, every gate. A judge
# file that was edited or a HEAD that moved meanwhile ends the push instead: a full run would be of other files. A
# proving push runs every gate that reused a green in full, by whatever rule, and says whether that green was right.
fence_again() { # FENCE_SECOND: same, differs, none, moved, or `checkout <first path>`
  local said
  FENCE_SECOND=none
  said=$(mktemp "$FENCE_DIR/second.XXXXXX" 2>/dev/null) || return 0
  if ! fence_ask_again "$said"; then FENCE_SECOND=none; fi
  # The verb does not look at HEAD. Read after it, so that a move during the ask is seen too.
  fence_head "$said"
  case "$FENCE_HEAD" in none | moved) FENCE_SECOND=$FENCE_HEAD ;; esac
}
fence_head() { # file for the answer. FENCE_HEAD: same, moved, or none when it cannot be read
  FENCE_HEAD=same
  if ! fence_limit 10 git rev-parse --verify --quiet HEAD </dev/null >"$1" 2>/dev/null; then
    FENCE_HEAD=none
  elif [ "$(head -c 64 -- "$1")" != "$LIVE_DEV_SHA" ]; then
    FENCE_HEAD=moved
  fi
}
fence_ask_again() { # file for the answer
  local said="$1"
  # Files and no pipe, as for the first ask (fence_ask).
  fence_limit 10 "$FENCE_RELEASE" flow gate-fence --candidate "$LIVE_DEV_SHA" --destination "$LIVE_DEV_BASE" --ref refs/heads/dev \
    --reader-commit "$FENCE_READER_COMMIT" --reader-cid "$FENCE_READER_CID" --root "$HOOK_WORK_TREE" --json </dev/null >"$said" 2>/dev/null || return 1
  # The words are looked for as well as the digest: a first ask that lied could have made up both.
  FENCE_SECOND=$(fence_limit 10 node -e '
const [file, digest] = process.argv.slice(1), text = require("node:fs").readFileSync(file);
const same = require("node:crypto").createHash("sha256").update(text).digest("hex") === digest;
const { step, checkout } = JSON.parse(text);
const plain = path => path.replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`).slice(0, 200);
process.stdout.write(same && text.includes("\"answer\":\"judge-unchanged\"") ? "same"
  : !same && step === "checkout" ? `checkout ${plain(String(checkout[0]))}` : "differs");' "$said" "$FENCE_NATIVE_SHA256" 2>/dev/null)
}
# What the push record says, in four lines: why it is not whole; 1 when a read failed; the gates whose green the rule
# answers for; and those to be proven, as `<gate>=<closure>`. The text is the hook's own, not a file of the push.
fence_record() {
  fence_limit 10 node -e '
const { openSync, fstatSync, readFileSync, constants } = require("node:fs");
const [path, commit, tip, mode, ...projects] = process.argv.slice(1);
const say = (lost, unread = false, listed = [], proves = []) => {
  process.stdout.write([lost, unread ? "1" : "", listed.join(" "), proves.join(" ")].join("\n") + "\n");
  process.exit(0);
};
const GREEN = ["admitted", "prove", "reused"], lines = [];
try {
  const file = openSync(path, constants.O_RDONLY | constants.O_NONBLOCK);
  if (!fstatSync(file).isFile()) throw new Error();
  for (const line of readFileSync(file, "utf8").split("\n").filter(Boolean)) {
    const [, word, project, json] = /^([a-z]+) (\S+) (\{.*\})$/.exec(line);
    lines.push({ word, project, value: JSON.parse(json) });
  }
  const { word, value } = lines.shift();
  if (word !== "push" || value.fence !== true || value.commit !== commit || value.tip !== tip) throw new Error();
  if (lines.some(({ word, project }) => ![...GREEN, "unread", "asked", "done"].includes(word) || !projects.includes(project))) throw new Error();
} catch { say("gone or damaged"); }
const unread = lines.some(({ word, value }) => word === "unread" || value.unread === true), listed = [], proves = [];
for (const project of projects) {
  const own = lines.filter(line => line.project === project), end = own.at(-1);
  if (own.filter(({ word }) => word === "done").length !== 1 || end.word !== "done" || end.value.lines !== own.length - 1) say(`without a line of ${project}`, unread);
  const green = own.filter(({ word }) => GREEN.includes(word)), { closure } = end.value;
  if (green.length > 1 || green.some(({ value }) => value.closure !== closure) || (green.length && end.value.outcome !== "reused")) say("gone or damaged", unread);
  const word = green[0]?.word, proven = word === "prove" || (mode === "prove" && end.value.outcome === "reused");
  if (proven) proves.push(`${project}=${closure}`);
  if (proven || word === "admitted") listed.push(project);
}
say("", unread, listed, proves);' "$GATE_PUSH_RECORD" "$LIVE_DEV_SHA" "$LIVE_DEV_BASE" "$FENCE_MODE" $PROJECTS 2>/dev/null
}
# Three lines about the full run of a gate: why it does not speak for the pushed commit, why a green one is no proof about
# the closure that was proposed, and 1 when files have to be committed or removed first. Each is empty when there is
# nothing to say.
fence_full_run() { # file with the run's result, gate, closure, how the gate ended
  fence_limit 10 node -e '
const [path, commit, project, closure, ended] = process.argv.slice(1);
let rows = [];
try { rows = require("node:fs").readFileSync(path, "utf8").split("\n").filter(Boolean).map(line => JSON.parse(line)).filter(row => row.project === project); } catch {}
const [row] = rows;
const plain = text => String(text).replace(/[\p{C}\p{Zl}\p{Zp}]/gu, char => `\\u{${char.codePointAt(0).toString(16)}}`).slice(0, 200);
const strayed = rows.length !== 1 ? "it left no result"
  : !row.commit ? `it did not run (${plain(row.reason)})`
  : row.commit !== commit ? "it ran another commit"
  : row.moved !== null ? plain(row.moved || "its result does not say whether its inputs stayed as they were")
  : ended === "passed" && row.status !== 0 ? "its result is not green" : "";
const unproven = strayed || (row.executed !== true ? "no full run is on record"
  : !row.closure || row.closure !== closure ? "it ran another closure"
  : row.recordable !== true ? `its run could not be recorded (${plain(row.reason)})` : "");
process.stdout.write(`${strayed}\n${unproven}\n${strayed && row?.unclean === true ? "1" : ""}\n`);' "$1" "$LIVE_DEV_SHA" "$2" "$3" "$4" 2>/dev/null || echo "its result could not be read"
}
if [ -n "${FENCE_ARMED:-}" ] && [ -z "$FAILED$PREGATE_FAILED$NOT_RUN$STOP_REASON" ] && ! gate_stop_requested; then
  FENCE_LOST="" FENCE_UNREAD="" FENCE_LISTED="" FENCE_PROVES=""
  {
    read -r FENCE_LOST
    read -r FENCE_UNREAD
    read -r FENCE_LISTED
    read -r FENCE_PROVES
  } <<<"$(fence_record || echo "gone or damaged")" || true
  FENCE_FULL=""
  if [ -n "$FENCE_LOST$FENCE_LISTED" ]; then
    fence_again
    case "$FENCE_SECOND" in
      same) FENCE_WHY="${FENCE_UNREAD:+a read that the rule needs has failed}" ;;
      differs) FENCE_WHY="the second native answer differs" ;;
      checkout*)
        FENCE_WHY=""
        FAILED="fence-scope"
        echo "[pre-push] STOPPED: ${FENCE_SECOND#checkout } changed on disk during this push, and it takes part in deciding which green may stand in. Restore it and push again." >&2
        ;;
      moved)
        FENCE_WHY=""
        FAILED="fence-scope"
        echo "[pre-push] STOPPED: HEAD is no longer the pushed commit, so nothing that runs here can speak for it. Push again." >&2
        ;;
      *) FENCE_WHY="there is no second native answer" ;;
    esac
    [ ! -f "$GATE_PUSH_RECORD" ] || printf '\nsecond - {"outcome":"%s"}\n' "${FENCE_SECOND%% *}" >>"$GATE_PUSH_RECORD" || true
    if [ -n "$FENCE_LOST" ] && [ -z "$FAILED" ]; then
      FENCE_FULL="$PROJECTS"
      FENCE_WHY="the push record is $FENCE_LOST"
    elif [ -z "$FAILED" ]; then
      [ -z "$FENCE_PROVES" ] || FENCE_WHY="${FENCE_WHY:-a proving push}"
      [ -z "$FENCE_WHY" ] || FENCE_FULL="$FENCE_LISTED"
    fi
  fi
  if [ -n "$FENCE_FULL" ]; then
    echo "[gate] fence-scope: $FENCE_WHY, so these gates run in full: $FENCE_FULL"
    # shellcheck disable=SC2206 # a word list of manifest keys
    PROJECT_LIST=($FENCE_FULL)
    INDEX=0
    for PROJECT in $FENCE_FULL; do
      FENCE_PROOF="$FENCE_DIR/proof.$PROJECT"
      rm -f -- "$FENCE_PROOF" || true
      GATE_EVIDENCE=off GATE_FENCE_SCOPE=off GATE_SAMPLE_RESULT="$FENCE_PROOF" gate_run_next
      FENCE_CLOSURE=""
      case " $FENCE_PROVES " in
        *" $PROJECT="*)
          FENCE_CLOSURE=" $FENCE_PROVES "
          FENCE_CLOSURE="${FENCE_CLOSURE#*" $PROJECT="}"
          FENCE_CLOSURE="${FENCE_CLOSURE%% *}"
          ;;
      esac
      FENCE_STRAYED="" FENCE_WHY="" FENCE_UNCLEAN=""
      {
        read -r FENCE_STRAYED
        read -r FENCE_WHY
        read -r FENCE_UNCLEAN
      } <<<"$(fence_full_run "$FENCE_PROOF" "$PROJECT" "$FENCE_CLOSURE" "$GATE_ENDED")" || true
      if [ -n "$FENCE_CLOSURE" ]; then
        # A red is an answer about the proposed green only when it was of the pushed bytes. It refuses the push either way.
        case "$GATE_ENDED:$FENCE_STRAYED" in
          passed:) [ -z "$FENCE_WHY" ] && echo "[gate] fence proof: match: $PROJECT" || echo "[gate] fence proof: failed: $PROJECT: $FENCE_WHY" ;;
          failed:) echo "[gate] fence proof: different: $PROJECT" ;;
          passed:* | failed:*) echo "[gate] fence proof: failed: $PROJECT: $FENCE_STRAYED" ;;
          *) echo "[gate] fence proof: failed: $PROJECT: it came to no verdict" ;;
        esac
      fi
      if [ "$GATE_ENDED" = passed ] && [ -n "$FENCE_STRAYED" ]; then
        FAILED="$FAILED fence-scope"
        echo "[pre-push] STOPPED: the full run of $PROJECT does not speak for the pushed commit: $FENCE_STRAYED. $([ -n "$FENCE_UNCLEAN" ] && echo "Commit or remove the changed files, then push again." || echo "Push again.")" >&2
        break
      fi
    done
    # A gate that ran before the move has spoken for the pushed commit, and one that ran across it has not.
    if [ -z "$FAILED$NOT_RUN$STOP_REASON" ]; then
      fence_head "$FENCE_DIR/head"
      if [ "$FENCE_HEAD" != same ]; then
        FAILED="fence-scope"
        echo "[pre-push] STOPPED: HEAD $([ "$FENCE_HEAD" = moved ] && echo "is no longer the pushed commit" || echo "could not be read") after the full runs. Push again." >&2
      fi
    fi
  fi
fi
# ── Fence: enforced

TOTAL_END=$(date +%s)
TOTAL_ELAPSED=$((TOTAL_END - TOTAL_START))
if [ -n "$GATE_CARRY_USED" ]; then
  echo "[pre-push] carry: the overlap saved $((GATE_SECONDS_SUM - TOTAL_ELAPSED))s (gates ${GATE_SECONDS_SUM}s, wall ${TOTAL_ELAPSED}s)"
fi
if [ -n "$SLOT_NOT_RUN" ]; then
  echo "[pre-push] NOT RUN: $SLOT_NOT_RUN_HOLDER; not run:$NOT_RUN"
elif [ -n "$NOT_RUN" ]; then
  echo "[pre-push] stopped: $STOP_REASON; not run:$NOT_RUN"
  FAILED="$FAILED${FAILED:+ }stopped"
elif gate_stop_requested; then
  honour_stop after-gates
  # Every gate had started (a carried one included) when the stop came: their verdicts stand, and a
  # carried gate collected green never turns a stopped run green.
  echo "[pre-push] stopped: a stop was requested on the live run; no gate was left to start, and the push is refused"
  FAILED="$FAILED${FAILED:+ }stopped"
fi
FAILED="$FAILED$PREGATE_FAILED"

# Trim leading space from FAILED
FAILED=$(echo "$FAILED" | sed 's/^ //')

if [ -n "$SLOT_NOT_RUN" ]; then
  if [ -n "$GATE_LIVE_RUN" ]; then
    node genesis/orchestrator/gate-live.mjs close --run "$GATE_LIVE_RUN" --outcome interrupted \
      --deferred-from-log >/dev/null 2>&1 || true
  fi
  echo "============================================"
  echo "  PRE-PUSH GATE: NOT RUN (${TOTAL_ELAPSED}s)"
  echo "============================================"
  echo "  Not run: $SLOT_NOT_RUN_HOLDER"
  echo ""
  echo "  Retry after the current holder releases the shared Cargo slot, or after the cure the gate's BLOCKED line names."
  echo "============================================"
  exit 1
fi

# The run describes the gate loop; later steps (cargo-deny, landing) can still refuse the push. A
# failed loop closes now; a passed one stays open for stops until stop_point closes it gates-passed.
if [ -n "$FAILED" ] && [ -n "$GATE_LIVE_RUN" ]; then
  node genesis/orchestrator/gate-live.mjs close --run "$GATE_LIVE_RUN" --outcome failed \
    --deferred-from-log >/dev/null 2>&1 || true
fi
[ -n "$FAILED" ] || GATE_LOOP_OUTCOME=gates-passed

if [ -n "$FAILED" ]; then
  echo "============================================"
  echo "  PRE-PUSH GATE: FAILED (${TOTAL_ELAPSED}s)"
  echo "============================================"
  echo "  Failed: $FAILED"
  echo ""
  echo "  Fix errors before pushing."
  echo "  Bypass: HUSKY=0 git push"
  echo "============================================"
  exit 1
fi

echo "============================================"
echo "  PRE-PUSH GATE: ALL CLEAR (${TOTAL_ELAPSED}s)"
echo "============================================"
echo ""

# ── Fence: the native ask after the gates ────────────────────────
# The first ask looked at the judge files on disk once, before gates that can run for an hour. The same
# question goes to the same release again, and one ledger row says whether the answer held; only then does
# gate-fence-count.mjs count this push. It stands before the head landing below, which may itself move this
# device's epr. The program asks nothing unless the first answer was judge-unchanged. The same outer limit, one
# line only when the answer did not hold, never a refusal. An armed push is no shadow, and has been asked already.
if [ -n "${GATE_FENCE_ANSWER_SHA256:-}" ] && [ -z "${FENCE_ARMED:-}" ]; then
  fence_ask --confirm ||
    echo "[gate] fence-scope (shadow): second native ask: unobserved: the ask itself did not finish" >&2
fi
# ── Fence: end of the ask after the gates ────────────────────────

# ── Household head: land the pushed epr ─────────────────────────────
# A gate makes an epr build available in the device store. Only a clean, green commit actually
# landing on dev may move the household head; every refusal here is advisory to the push.
# The eprfs gate ingests what it tested (`_gate-eprfs`). When pre-push reused gate evidence
# instead (GATE_EVIDENCE=reuse), the evidence proved this closure was tested but built nothing, so
# `_eprfs-deliver` builds and ingests the pushed commit in the gate's own slot before landing.
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
EPR_LAND_RAN=""
# A device act: the household head is read and landed by the device's head epr, whatever release
# this session is pinned to.
BIN_STORE_CLI="$(device_epr)"
EPR_LAND_REASON=""
if [ -z "$DEV_LOCAL_SHA" ]; then
  EPR_LAND_REASON="push does not target refs/heads/dev"
fi
if [ -z "$EPR_LAND_REASON" ] && ! echo " $PROJECTS " | grep -q " eprfs "; then
  EPR_LAND_REASON="eprfs was not among the green gates"
fi
# Cleanliness is judged by `epr bin land --tool epr` over epr's own source closure; the main checkout's
# hook ledgers are always dirty and say nothing about the bytes being landed.
if [ -z "$EPR_LAND_REASON" ] && [ "$(git rev-parse HEAD 2>/dev/null)" != "$DEV_LOCAL_SHA" ]; then
  EPR_LAND_REASON="HEAD does not equal the SHA targeting dev"
fi
if [ -z "$EPR_LAND_REASON" ] && [ ! -x "$BIN_STORE_CLI" ]; then
  EPR_LAND_REASON="bin-store is not executable"
fi
# Capture the committed head once, before preparing a candidate. A failed or malformed status
# never means an absent head; a concurrent promotion must refuse without rereading/retrying.
if [ -z "$EPR_LAND_REASON" ]; then
  EPR_LAND_RAN=1
  if ! EPR_HEAD_STATUS=$("$BIN_STORE_CLI" bin --tool epr status --json 2>/dev/null); then
    EPR_LAND_REASON="could not read the committed epr head for compare-and-swap"
  elif ! EPR_EXPECT=$(printf '%s' "$EPR_HEAD_STATUS" | python3 -c '
import json,sys
value=json.load(sys.stdin)
if not isinstance(value,dict) or "head" not in value:
    sys.exit(1)
head=value["head"]
if head is None:
    print("none")
elif isinstance(head,str) and head and head != "none" and not any(c.isspace() for c in head):
    print(head)
else:
    sys.exit(1)
' 2>/dev/null); then
    EPR_LAND_REASON="invalid committed epr head status for compare-and-swap"
  fi
fi
epr_candidate_at_sha() {
  "$BIN_STORE_CLI" bin --tool epr status --commit "$DEV_LOCAL_SHA" --json 2>/dev/null |
    python3 -c 'import json,sys; rows=json.load(sys.stdin).get("candidates", []); print(rows[0].get("cid", "") if rows else "")' \
    2>/dev/null || true
}
if [ -z "$EPR_LAND_REASON" ]; then
  EPR_CANDIDATE_CID=$(epr_candidate_at_sha)
  if [ -z "$EPR_CANDIDATE_CID" ]; then
    echo "[pre-push] no epr candidate names $DEV_LOCAL_SHA; building it in the eprfs gate slot"
    GATE_RUN_KIND=pre-push node genesis/orchestrator/gate-runner.mjs --target eprfs --recipe _eprfs-deliver
    EPR_CANDIDATE_CID=$(epr_candidate_at_sha)
  fi
  if [ -z "$EPR_CANDIDATE_CID" ]; then
    EPR_LAND_REASON="no ingested epr candidate names the SHA targeting dev"
  elif EPR_LAND_ERROR=$("$BIN_STORE_CLI" bin --tool epr land "$EPR_CANDIDATE_CID" --expect "$EPR_EXPECT" --commit "$DEV_LOCAL_SHA" --repo "$HOOK_WORK_TREE" 2>&1 >/dev/null); then
    echo "[pre-push] epr household head landed: $EPR_CANDIDATE_CID"
    # The launcher is built beside the landed epr in the gate's slot. A session's PATH execs it,
    # so a changed bin-launch is installed by the epr just landed (install-launcher verifies current).
    EPR_SLOT=$(node genesis/orchestrator/gate-runner.mjs --target eprfs --print 2>/dev/null |
      python3 -c 'import json,sys; print(json.loads(sys.stdin.readline()).get("resolvedTargetDir") or "")' 2>/dev/null || true)
    EPR_STORE=$("$BIN_STORE_CLI" bin --tool epr status --json 2>/dev/null |
      python3 -c 'import json,sys; print(json.load(sys.stdin).get("store") or "")' 2>/dev/null || true)
    EPR_LANDED=$("$BIN_STORE_CLI" bin --tool epr resolve --current 2>/dev/null || true)
    EPR_NEW_LAUNCHER="$EPR_SLOT/debug/bin-launch"
    if [ -z "$EPR_SLOT" ] || [ ! -x "$EPR_NEW_LAUNCHER" ] || [ -z "$EPR_STORE" ] || [ ! -x "$EPR_LANDED" ]; then
      echo "[pre-push] epr launcher not checked: no built bin-launch, store or landed epr to install it with"
    elif cmp -s "$EPR_NEW_LAUNCHER" "$(dirname "$EPR_STORE")/bin/bin-launch"; then
      :
    elif "$EPR_LANDED" bin --tool epr install-launcher --launcher "$EPR_NEW_LAUNCHER" --repo "$HOOK_WORK_TREE" >/dev/null 2>&1; then
      echo "[pre-push] epr launcher installed from $EPR_NEW_LAUNCHER"
    else
      echo "[pre-push] epr launcher not installed: bin-store refused (run: epr bin install-launcher --launcher $EPR_NEW_LAUNCHER)"
    fi
  elif echo "$EPR_LAND_ERROR" | grep -q unpublished; then
    # From a worktree the commit is on neither refs/heads/dev nor origin/dev until this push
    # completes. The candidate is ingested; the next session arrival's `follow` lands it.
    echo "[pre-push] epr household head deferred: $EPR_CANDIDATE_CID lands at the next session arrival once $DEV_LOCAL_SHA is on dev"
  else
    EPR_LAND_REASON="bin-store refused epr candidate compare-and-swap, health or provenance"
  fi
fi
if [ -n "$EPR_LAND_REASON" ]; then
  echo "[pre-push] epr household head not landed: $EPR_LAND_REASON"
fi
READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
if [ -n "$EPR_LAND_RAN" ]; then
  gate_step_reading 0 epr-landing ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
else
  gate_step_reading 0 epr-landing skipped \
    0 "$READING_STARTED_AT" "$READING_ENDED_AT"
fi
# ── Household head: end ────────────────────────────────────────────

# ── Ark release ────────────────────────────────────────────────────
# A landing whose green gates include elohim-ark registers that ark as a device release and offers
# it to this person's other devices. Advisory: the script prints what it did not do and exits 0.
if [ -n "$DEV_LOCAL_SHA" ] && echo " $PROJECTS " | grep -q " elohim-ark "; then
  READING_STARTED_S=$SECONDS
  READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
  if [ "$(git rev-parse HEAD)" != "$DEV_LOCAL_SHA" ]; then
    echo "[ark] release not registered (HEAD is not the landing commit $DEV_LOCAL_SHA)"
  else
    GATE_RUN_KIND=pre-push node genesis/orchestrator/gate-runner.mjs --target elohim-ark --recipe _ark-deliver ||
      echo "[ark] release not registered (its recipe exited $?)"
  fi
  gate_step_reading 0 ark-release ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)"
fi
# ── Ark release: end ───────────────────────────────────────────────

# Stage 1a: advisory brit checks (never fail the push).
READING_STARTED_S=$SECONDS
READING_STARTED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
brit_advisory
READING_ENDED_AT=$(date -u +%Y-%m-%dT%H:%M:%S.%NZ)
if [ -n "$BRIT_ADVISORY_RAN" ]; then
  gate_step_reading 0 brit-advisory ran \
    "$((SECONDS - READING_STARTED_S))" "$READING_STARTED_AT" "$READING_ENDED_AT"
else
  gate_step_reading 0 brit-advisory skipped \
    0 "$READING_STARTED_AT" "$READING_ENDED_AT"
fi

hook_pass
}
