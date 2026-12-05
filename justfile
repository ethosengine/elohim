# Elohim developer CLI — one discoverable root entrypoint.
#
# Public surface: gate · test · dev · mesh · seed · look · status · codegen
# Project-specific mechanics stay in private recipes and build-manifest.json.

set dotenv-load := false

root := justfile_directory()
app_dir := root / "app" / "elohim-app"
a2o_dir := root / "genesis" / "a2o"
seeder_dir := root / "genesis" / "seeder"

[private]
default:
    @just --list

# Run the manifest-declared quality gate for changed files, a project name, or a path.
gate target="changed" base="origin/dev":
    #!/usr/bin/env bash
    set -euo pipefail
    # The ref a live run is announced under, so a sibling's gate subscription can match it.
    export GATE_LIVE_REF="${GATE_LIVE_REF:-refs/heads/$(git rev-parse --abbrev-ref HEAD 2>/dev/null || echo HEAD)}"
    if [[ "{{ target }}" != "changed" ]]; then
      exec node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --target "{{ target }}"
    fi
    changes="$(mktemp)"
    trap 'rm -f "$changes"' EXIT
    if git rev-parse --verify "{{ base }}" >/dev/null 2>&1; then
      merge_base="$(git merge-base HEAD "{{ base }}")"
      git diff --name-only "$merge_base"...HEAD >> "$changes"
    else
      git diff-tree --no-commit-id --name-only -r HEAD >> "$changes"
    fi
    git diff --name-only >> "$changes"
    git diff --cached --name-only >> "$changes"
    git ls-files --others --exclude-standard >> "$changes"
    sort -u "$changes" | node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --changed-file-list

# Run one test family; `mesh` is the Act I a2o lane, optionally scoped to a path or tag expression.
test target="changed" scope="":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ target }}" in
      changed) exec just --justfile "{{ root }}/justfile" gate ;;
      app) cd "{{ app_dir }}"; exec pnpm test ;;
      a2o) cd "{{ a2o_dir }}"; exec pnpm run test:unit ;;
      mesh|mesh-browser)
        # Workspace prerequisites precede the berth: a lane that cannot load its steps
        # must neither reserve the household nor manufacture an empty run report.
        if [[ ! -x "{{ a2o_dir }}/node_modules/.bin/cucumber-js" ]]; then
          echo "REFUSED: cucumber-js is missing or not executable — run: pnpm install --frozen-lockfile" >&2
          exit 2
        fi
        if [[ ! -f "{{ a2o_dir }}/node_modules/@elohim/storage-client/dist/index.js" ]]; then
          echo "REFUSED: @elohim/storage-client dist is missing — run: pnpm --filter @elohim/storage-client... run build" >&2
          exit 2
        fi
        # Act I lane — the a2o `mesh` cucumber profile against the household mesh THIS host owns.
        # `mesh-browser` is the same act, same mesh, through a real browser: it selects the
        # `mesh-browser` profile (@browser/@browser-only, which `mesh` excludes) and points the
        # app URL at the doorway, which serves the app AND proxies the sign-in portal, so both
        # live on one origin and a portal return-URL is an ordinary same-origin redirect.
        # Env comes from the same two sources the CI mesh stage uses: hc-mesh.sh's `mesh_seed_env`
        # (seed/probe block) and hc-mesh-prologue.sh's "a2o env" block, so a local run and the
        # pipeline read the same names. Bring the mesh up first: `just mesh start && just mesh prologue`.
        # THE BERTH LEASE IS THE ROUTER (plan R4): the household is one per workspace, so this lane
        # claims it as `verify` (or a declared `measure`) for a bounded ttl before anything else
        # runs — a second session is refused in under a second (exit 3) with the holder named, never
        # queued. BERTH_CLASS=measure is refused naming `just measure <scope>`; MEASURE_ON_DEV_BERTH=1
        # declares an override that puts dev-berth-held-by-measure@1 on the record. Only exit 4 (no
        # session resolvable, e.g. a bare non-Claude shell) proceeds, unleased; every other non-zero
        # code is propagated. A renew or a lane covered by this session's own `mesh start` daemon
        # lease keeps that hold, so only a claim this lane made is given back on exit.
        # DEADLINE FENCE: the lane body re-enters this recipe under `timeout` at the lease's ttl (its
        # own process group; INT, then KILL 30 s later), so an EXPIRED lane lease implies a dead lane
        # and a takeover is safe.
        if [[ -z "${BERTH_FENCED:-}" ]]; then
          berth="{{ root }}/genesis/agentic/bin/berth"
          lane_class="${BERTH_CLASS:-verify}"
          lane_ttl="${BERTH_TTL:-1800}"
          case "$lane_class" in
            verify|measure) ;;
            *) echo "REFUSED: BERTH_CLASS=$lane_class — a test lane claims verify|measure (\`mesh\` is the daemon lease \`just mesh start\` holds)" >&2; exit 2 ;;
          esac
          berth_rc=0
          berth_out="$("$berth" claim mesh --class "$lane_class" --ttl "$lane_ttl" --note "test {{ target }} {{ scope }}")" || berth_rc=$?
          if [[ -n "$berth_out" ]]; then echo "$berth_out"; fi
          if [[ "$berth_rc" -ne 0 && "$berth_rc" -ne 4 ]]; then exit "$berth_rc"; fi
          if [[ "$berth_rc" -eq 0 && "$berth_out" != *renewed* ]]; then
            trap '"$berth" release mesh >/dev/null 2>&1 || true' EXIT
          fi
          lane_rc=0
          BERTH_FENCED=1 timeout --signal=INT --kill-after=30 "$lane_ttl" \
            just --justfile "{{ root }}/justfile" app_dir="{{ app_dir }}" a2o_dir="{{ a2o_dir }}" \
            test "{{ target }}" "{{ scope }}" || lane_rc=$?
          if [[ "$lane_rc" -eq 124 || "$lane_rc" -eq 137 ]]; then
            echo "BUDGET-EXCEEDED: $lane_class lane ran past its ${lane_ttl}s lease" >&2
            exit 3
          fi
          exit "$lane_rc"
        fi
        # `set +e` around the source because hc-mesh.sh is `set -u` only and its optional-binary
        # probes (mongod, the conductor fork) legitimately exit non-zero at load.
        set +e
        # shellcheck source=/dev/null
        source "{{ app_dir }}/scripts/hc-mesh.sh"
        set -e
        mesh_seed_env
        DOORWAY_B_PORT="${DOORWAY_B_PORT:-8889}"
        export E2E_DOORWAY_ALPHA="$DOORWAY_URL"
        export E2E_DOORWAY_B="http://localhost:$DOORWAY_B_PORT"
        export E2E_DOORWAY_BETA="$E2E_DOORWAY_B"
        # Gamma (story 3.1's second "garden" holder, name-routing.feature scenario 5,
        # still @wip) is OPTIONAL — only export when it is actually up, mirroring
        # hc-mesh-prologue.sh's "a2o env" block exactly. An unconditional export here
        # would out-rank the household fixture's honest absentReason
        # (household-mesh.ts::applyDoorwayEnvironment: an env var always wins over the
        # manifest) and turn a clear named absence into a bare connection-refused.
        if [[ "${MESH_DOORWAY_GAMMA:-1}" = "1" ]] && curl -s -m 2 "http://localhost:$DOORWAY_C_PORT/health" >/dev/null; then
          export E2E_DOORWAY_GAMMA="http://localhost:$DOORWAY_C_PORT"
        else
          unset E2E_DOORWAY_GAMMA
        fi
        export E2E_STORAGE_URL="$STORAGE_URL"
        i=0
        for peer in "${PEERS[@]}"; do
          peer_url="http://localhost:$(http_port $i)"
          if [[ "$i" -eq 1 ]]; then export E2E_STORAGE_B="$peer_url"; fi
          export "E2E_STORAGE_$(echo "$peer" | tr '[:lower:]' '[:upper:]')=$peer_url"
          i=$((i+1))
        done
        export E2E_DOORWAY_POOL_STORAGE_URLS="$(peer_url_csv)"
        household_fixture="$MESH_DIR/household-fixture.json"
        if [[ -f "$household_fixture" ]]; then
          export E2E_HOUSEHOLD_FIXTURE_PATH="$household_fixture"
        else
          unset E2E_HOUSEHOLD_FIXTURE_PATH
        fi
        # CAST PREFLIGHT — refuse before launch, the same contract the portal check below
        # holds for browser lanes. Every hosted-human / humans-served scenario logs in as a
        # cast member the prologue registered in the doorway archive; a cold start drops that
        # archive (hc-mesh.sh) and a lane run without a fresh prologue fails as sixteen
        # opaque `Invalid credentials` 401s with nothing naming the cause (measured
        # 2026-09-11, run 20260911T223432Z). The roster file is written by the prologue and
        # removed with the archive, so "present and newer than the archive's birth" is the whole
        # precondition. The archive's birth is storage.bson (written once when mongod initialises
        # the dbpath, never touched again) — NOT the mongo directory, whose mtime moves on every
        # collection file mongod creates. MESH_ALLOW_NO_PROLOGUE=1 runs anyway (a scoped lane
        # that casts no one).
        roster="$MESH_DIR/prologue-hosted-humans.json"
        archive_birth="$MESH_DIR/mongo/storage.bson"
        if [[ "${MESH_ALLOW_NO_PROLOGUE:-0}" != "1" ]]; then
          if [[ ! -f "$roster" ]]; then
            echo "REFUSED: no hosted-human roster at $roster — the doorway archive has no cast." >&2
            echo "  Run \`just mesh prologue\` first (or MESH_ALLOW_NO_PROLOGUE=1 for a lane that casts nobody)." >&2
            exit 2
          fi
          if [[ -f "$archive_birth" && "$archive_birth" -nt "$roster" ]]; then
            echo "REFUSED: the doorway archive was (re)created after the hosted-human roster ($roster)." >&2
            echo "  The cast it names was dropped by a cold start; run \`just mesh prologue\` before this lane." >&2
            exit 2
          fi
        fi
        wait_for_lamad_call_readiness 75
        export ELOHIM_CLUSTER_STATE_PATH_OVERRIDE="{{ root }}/genesis/manifests/cluster-state.act1-household.yaml"
        # One home: the runtime signal is DERIVED from the lane's cluster-state (the household file
        # declares no remote compute, so `unavailable`), never typed beside it; no `epr` reads unavailable.
        eval "$(epr flow hold --scope --env --cluster-state "$ELOHIM_CLUSTER_STATE_PATH_OVERRIDE" 2>/dev/null || echo 'export ELOHIM_REMOTE_COMPUTE_STATUS=unavailable')"
        # DURABLE TRACE. Reports live under the REPO (genesis/a2o/reports/, gitignored),
        # not under $MESH_DIR: /tmp is wiped on container restart, so every honest local
        # run's evidence died with the container and counted for nothing. See
        # genesis/docs/superpowers/specs/2026-08-22-verification-as-memoized-derivation-guidestar.md
        # (§S1/§S4: the lane with the highest discovery value produced the least durable
        # evidence — this lane is the ONLY one where destructive chapters can run at all).
        reports_dir="{{ a2o_dir }}/reports"
        mkdir -p "$reports_dir"
        # Default, not a force: a caller-supplied CUCUMBER_JSON_REPORT survives, so a
        # scoped run's report isn't clobbered by a later full-lane run.
        cucumber_json_report_supplied="${CUCUMBER_JSON_REPORT:+1}"
        # Law II env input: the peer count this run addressed. The household fixture also
        # carries it, but the fixture is written by `just mesh prologue` and can be absent,
        # while the mesh roster is always in scope here. Nothing else is forced from this
        # recipe on purpose — the fixture declares processControl, and an undeclared
        # network stage / DNA hash is reported `unknown` by the builder rather than guessed.
        export A2O_PEER_COUNT="${#PEERS[@]}"
        # The transport-parity story must name its mode inside Gherkin. A matrix
        # caller pins the requested mode; an ordinary mesh run derives it from
        # every peer's live status, so neither path trusts a launcher variable.
        export E2E_EXPECTED_TRANSPORT="${E2E_EXPECTED_TRANSPORT:-$(mesh_transport_backend_from_status)}"
        # Run id: sortable UTC stamp + the commit measured. Lexicographic order IS
        # chronological order, and a mesh run takes minutes, so one second is collision-free.
        run_id="${A2O_RUN_ID:-$(date -u +%Y%m%dT%H%M%SZ)-$(git -C "{{ root }}" rev-parse --short=8 HEAD 2>/dev/null || echo nogit)}"
        export A2O_RUN_ID="$run_id"
        a2o_profile=mesh
        if [[ "{{ target }}" == "mesh-browser" ]]; then
          a2o_profile=mesh-browser
          export E2E_DEVICE_MODE=playwright
          export E2E_APP_URL="${E2E_APP_URL:-$DOORWAY_URL}"
          # PORTAL PREFLIGHT — refuse before launch, the same contract `just mesh preflight`
          # holds for the mesh itself. The portal is a bare `ng serve` with no supervisor;
          # the workspace RAM guard sheds it and the only symptom the lane produced was a
          # step timeout inside `threshold-register-display-name` with nothing naming the
          # cause (measured 2026-09-11, run 20260911T0326Z — every browser scenario timed
          # out, ~1 wasted run). Every browser scenario signs in through
          # <doorway>/threshold/login, so a single probe of exactly that URL is the whole
          # precondition: a 502 there is the portal upstream gone.
          portal_url="$E2E_APP_URL/threshold/login"
          # curl already writes 000 on a transport failure, so do NOT append another
          # fallback code — `|| echo 000` concatenated with it and printed "000000".
          portal_code="$(curl -s -m 10 -o /dev/null -w '%{http_code}' "$portal_url" 2>/dev/null)"
          [[ -n "$portal_code" ]] || portal_code=000
          if [[ "$portal_code" != "200" ]]; then
            echo "REFUSED: the sign-in portal does not answer at $portal_url (HTTP $portal_code)." >&2
            echo "  Every @browser scenario signs in there; without it they all time out in" >&2
            echo "  'threshold-register-display-name' with no hint. Bring it back with:" >&2
            echo "    just mesh portal-restart      # then re-run this lane" >&2
            echo "  (502 = the doorway is up but its THRESHOLD_URL upstream is gone — the" >&2
            echo "   usual case, a RAM-guard shed. 000 = the doorway itself is down: just mesh status.)" >&2
            exit 2
          fi
          echo "portal preflight ok: $portal_url -> 200"
        fi
        if [[ -z "$cucumber_json_report_supplied" ]]; then
          export CUCUMBER_JSON_REPORT="$reports_dir/cucumber-$a2o_profile-$run_id.json"
        fi
        mkdir -p "$(dirname "$CUCUMBER_JSON_REPORT")"
        cd "{{ a2o_dir }}"
        # NO `exec`: exec replaces the shell, so nothing after cucumber ever ran and a run
        # left no report. Capture the verdict instead and propagate it at the end.
        rc=0
        if [[ -z "{{ scope }}" ]]; then
          "{{ a2o_dir }}/node_modules/.bin/cucumber-js" --profile "$a2o_profile" || rc=$?
        else
          # SCOPING: cucumber MERGES a profile's `paths` with CLI positionals instead of replacing
          # them, so a bare `--profile mesh features/x.feature` runs the WHOLE tree plus that file.
          # Generate a config carrying the mesh profile MINUS `paths` so the positional (or --tags)
          # actually narrows. cucumber does `path.join(cwd, configFile)`, so --config must be a path
          # RELATIVE to genesis/a2o — an absolute one is silently mangled.
          export A2O_PROFILE="$a2o_profile"
          cfg="$reports_dir/cucumber-$a2o_profile-scoped.mjs"
          printf '%s\n' \
            '// GENERATED by `just test mesh <scope>`: the mesh profile MINUS `paths`, so a CLI' \
            '// positional or tag expression scopes the run instead of merging with the whole' \
            '// feature tree. Regenerated every run; never commit it.' \
            "import profiles from 'file://{{ a2o_dir }}/cucumber.mjs';" \
            'export default function () {' \
            '  const name = process.env.A2O_PROFILE || "mesh";' \
            '  const { paths: _paths, ...profile } = profiles()[name];' \
            '  // A2O_RUN_WIP=1 must reach the SCENARIO FILTER, not just the step hook in' \
            '  // steps/common.steps.ts. cucumber ANDs a CLI --tags with the profile tags, so' \
            '  // the profile`s own `not @wip` survived every override and a scoped @wip run' \
            '  // reported "0 scenarios" as a GREEN no-op (measured 2026-09-07 on the' \
            '  // accountable-correction feature). Drop the clause here, at the one place the' \
            '  // profile is rewritten, so the documented local red loop can actually run.' \
            '  if (process.env.A2O_RUN_WIP === "1" && typeof profile.tags === "string") {' \
            '    profile.tags = profile.tags.split(" and not @wip").join("");' \
            '  }' \
            '  return { [name]: profile };' \
            '}' > "$cfg"
          cfg_rel="$(realpath --relative-to="{{ a2o_dir }}" "$cfg")"
          case "{{ scope }}" in
            @*|*" and "*|*" or "*|*"not "*)
              "{{ a2o_dir }}/node_modules/.bin/cucumber-js" --config "$cfg_rel" --profile "$a2o_profile" --tags "{{ scope }}" || rc=$? ;;
            *)
              # REFUSE-BEFORE-LAUNCH: a path scope is resolved by cucumber-js
              # relative to genesis/a2o (this recipe already `cd`'d there) — a
              # repo-relative scope like `genesis/a2o/features/x.feature` matches
              # nothing, and cucumber silently reports "0 scenarios" with exit 0
              # (the previous silent-no-op class this guard exists to catch).
              # `compgen -G` is glob-aware, so a bare path AND a glob scope both
              # resolve the same way a positional argument to cucumber-js would.
              if ! compgen -G "{{ scope }}" >/dev/null 2>&1; then
                hint=""
                case "{{ scope }}" in
                  genesis/a2o/*)
                    candidate="{{ scope }}"
                    candidate="${candidate#genesis/a2o/}"
                    if compgen -G "$candidate" >/dev/null 2>&1; then
                      hint=" — did you mean '${candidate}'? (scope is relative to genesis/a2o, not the repo root)"
                    fi
                    ;;
                esac
                echo "REFUSED: scope '{{ scope }}' selects nothing relative to genesis/a2o (cwd for this run)${hint}. Pass a path relative to genesis/a2o (e.g. 'features/dataplane/x.feature') or a tag expression (e.g. '@concern:foo')." >&2
                exit 2
              fi
              "{{ a2o_dir }}/node_modules/.bin/cucumber-js" --config "$cfg_rel" --profile "$a2o_profile" "{{ scope }}" || rc=$? ;;
          esac
        fi
        # Built for nonempty runs REGARDLESS of the verdict: a red run that leaves no evidence is the exact
        # defect this slice exists to fix. Run-identified under the stable glob
        # reports/sprint-report-household-*.json, so no run overwrites another. A scoped run
        # still reports every unexercised DECLARED concern as NOT MEASURED (Law I) — a
        # re-scope must not make missing coverage vanish.
        # --console-dir / --coverage-gap are LANE-OWNED slots, not the builder's ambient
        # defaults (reports/console, reports/coverage-gap.json). Those two paths accumulate
        # across every lane and are never cleared per run: with the defaults, this household
        # report attributed 22 console-error findings from an Aug-20 BROWSER run to a
        # 1-scenario mesh run. A report may under-count its own findings; it may not carry
        # another run's. (The steps hardcode `reports/console`, so wiring the household lane's
        # own capture into this slot is a genesis/a2o/steps change, not a justfile one.)
        report_rc=0
        # Stamp what every running peer proves, not the launcher selection. A
        # partial dual restart resolves to unknown rather than forging a dual
        # evidence key from MESH_TRANSPORT_BACKEND alone.
        observed_transport="$(mesh_transport_backend_from_status)"
        # --scope (empty string when unscoped, parsed as absent by build-sprint-report.ts):
        # an empty-selection receipt (a scoped run that measured 0 scenarios) fails
        # THIS step, not just cucumber's own exit code — see its --scope handling.
        node --import tsx scripts/build-sprint-report.ts \
          --cucumber "$CUCUMBER_JSON_REPORT" \
          --console-dir  "$reports_dir/console-household" \
          --coverage-gap "$reports_dir/coverage-gap-household.json" \
          --out-json "${A2O_SPRINT_REPORT_JSON:-$reports_dir/sprint-report-household-$run_id.json}" \
          --out-md   "${A2O_SPRINT_REPORT_MD:-$reports_dir/sprint-report-household-$run_id.md}" \
          --profile  mesh \
          --lane     household \
          --transport "$observed_transport" \
          --run-id   "$run_id" \
          --scope    "{{ scope }}" \
          --doorway  "$E2E_DOORWAY_ALPHA" || report_rc=$?
        # Cucumber's code wins so a red run stays red; a GREEN run whose evidence could not
        # be written is not a green run either, so the builder's code is the fallback.
        if [[ "$rc" -ne 0 ]]; then exit "$rc"; fi
        exit "$report_rc"
        ;;
      seeder) cd "{{ seeder_dir }}"; exec pnpm test ;;
      storage) exec node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --target elohim-storage ;;
      doorway) exec node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --target doorway ;;
      node) exec node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --target steward-node ;;
      sophia) cd "{{ root }}/sophia"; exec pnpm test --ci ;;
      *) echo "test target must be changed|app|a2o|mesh|seeder|storage|doorway|node|sophia" >&2; exit 2 ;;
    esac

# Prepare the workspace or manage its local stack. On an enrolled device, use just dev prep peer to follow EPR from admitted siblings.
dev action="status" profile="isolated" seed="false" build="false" *extra="":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ action }}" in
      prep) exec node "{{ root }}/genesis/orchestrator/worktree-prep.mjs" "{{ profile }}" ;;
      shift)
        shift_args=("{{ profile }}")
        [[ "{{ profile }}" == "isolated" ]] && shift_args=(status)
        [[ "{{ seed }}" != "false" ]] && shift_args+=("{{ seed }}")
        [[ "{{ build }}" != "false" ]] && shift_args+=("{{ build }}")
        exec python3 "{{ root }}/genesis/agentic/shift.py" "${shift_args[@]}" {{extra}}
        ;;
      start)
        args=()
        [[ "{{ seed }}" == "true" ]] && args+=(--seed)
        [[ "{{ build }}" == "true" ]] && args+=(--build)
        case "{{ profile }}" in
          isolated) export NETWORK_PROFILE=isolated ;;
          alpha) export NETWORK_PROFILE=join-alpha ;;
          *) echo "dev profile must be isolated|alpha" >&2; exit 2 ;;
        esac
        exec "{{ app_dir }}/scripts/hc-start.sh" "${args[@]}"
        ;;
      conductor)
        # The T3 hybrid rung: `just dev conductor profile=alpha` = a workspace conductor joined to
        # alpha's network (sovereign peer). The profile mapping is the same as `start` — before
        # 2026-08-28 this arm ignored `profile`, so profile=alpha silently started an isolated node.
        # Usage: just dev conductor alpha [CONDUCTOR_RELEASE_CHANNELS=<channel>=observe]
        # Sprint 2026-09-08 (T2): when the household mesh's own peers are live, hc-start.sh
        # auto-offsets this peer's STORAGE_PORT/DOORWAY_PORT and sandbox name so it runs beside
        # the mesh without a port collision — no flags needed here, straight passthrough.
        case "{{ profile }}" in
          isolated) export NETWORK_PROFILE=isolated ;;
          alpha) export NETWORK_PROFILE=join-alpha ;;
          *) echo "dev profile must be isolated|alpha" >&2; exit 2 ;;
        esac
        exec "{{ app_dir }}/scripts/hc-start.sh" --conductor
        ;;
      app) cd "{{ app_dir }}"; exec pnpm start ;;
      package)
        package_app="{{ profile }}"
        [[ "$package_app" == "isolated" ]] && package_app="{{ app_dir }}"
        package_args=("$package_app" --build)
        [[ -n "${EPR_APP_ADAPTER:-}" ]] && package_args+=(--adapter "$EPR_APP_ADAPTER")
        [[ -n "${EPR_APP_TARGET:-}" ]] && package_args+=(--target "$EPR_APP_TARGET")
        exec node "{{ root }}/elohim/sdk/scripts/package-app.mjs" "${package_args[@]}"
        ;;
      stop)
        # Sprint 2026-09-08 follow-up: was `pkill -x holochain` + `fuser -k` on
        # fixed ports — beside a running household mesh (hc-mesh.sh) that killed
        # the mesh too (its conductors are also named `holochain`; its doorway A
        # / storage matthew sit on exactly 8888/8090). hc-start.sh --stop reaps
        # only the pids it recorded for THIS workspace stack's own sandbox.
        exec "{{ app_dir }}/scripts/hc-start.sh" --stop
        ;;
      status) just --justfile "{{ root }}/justfile" status runtime ;;
      # This device's build notes to its own forge destination (ruling R4):
      # refs/notes/brit/build/* -> refs/notes/brit/devices/<did>/build/*, fast-forward only.
      # `just dev notes` is a dry run (no forge contact); `just dev notes publish` pushes.
      notes)
        case "{{ profile }}" in
          isolated) exec node "{{ root }}/genesis/orchestrator/device-notes-publish.mjs" --root "{{ root }}" --dry-run {{extra}} ;;
          publish) exec node "{{ root }}/genesis/orchestrator/device-notes-publish.mjs" --root "{{ root }}" {{extra}} ;;
          *) echo "dev notes takes no argument (dry run) or publish" >&2; exit 2 ;;
        esac
        ;;
      *) echo "dev action must be prep|start|conductor|app|package|shift|stop|status|notes" >&2; exit 2 ;;
    esac

# Manage or measure the local multi-peer mesh. Safe default: status.
mesh action="status" *args="":
    #!/usr/bin/env bash
    set -euo pipefail
    case "{{ action }}" in
      # start holds the household's DAEMON lease (class `mesh`: no ttl, never taken over by expiry,
      # only when its holder's mooring is dead): a start while another live session holds the mesh
      # is refused (exit 3) with the holder named. Only exit 4 (no session resolvable) proceeds,
      # unleased; every other non-zero code is propagated. A failed start gives the lease back.
      start)
        berth="{{ root }}/genesis/agentic/bin/berth"
        berth_rc=0
        "$berth" claim mesh --class mesh --note "mesh start" || berth_rc=$?
        if [[ "$berth_rc" -ne 0 && "$berth_rc" -ne 4 ]]; then exit "$berth_rc"; fi
        start_rc=0
        "{{ app_dir }}/scripts/hc-mesh.sh" start || start_rc=$?
        if [[ "$start_rc" -ne 0 && "$berth_rc" -eq 0 ]]; then "$berth" release mesh >/dev/null 2>&1 || true; fi
        exit "$start_rc" ;;
      # stop is destructive to whoever holds the household: refused (exit 3, holder named) while
      # another live session holds `mesh`; MESH_STOP_FORCE=1 overrides with an `override` row and
      # gives back the overridden lease once the household is down.
      stop)
        berth="{{ root }}/genesis/agentic/bin/berth"
        force=()
        if [[ "${MESH_STOP_FORCE:-0}" == "1" ]]; then force=(--force); fi
        owner_rc=0
        "$berth" owner-check mesh --action stop --note "just mesh stop" "${force[@]}" || owner_rc=$?
        if [[ "$owner_rc" -ne 0 ]]; then exit "$owner_rc"; fi
        stop_rc=0
        "{{ app_dir }}/scripts/hc-mesh.sh" stop || stop_rc=$?
        if [[ "$stop_rc" -eq 0 ]]; then "$berth" release mesh "${force[@]}" >/dev/null 2>&1 || true; fi
        exit "$stop_rc" ;;
      status|probe|prologue) exec "{{ app_dir }}/scripts/hc-mesh.sh" "{{ action }}" ;;
      # preflight/wait (sprint 2026-09-08, T1): `start` already runs preflight itself and
      # launches detached — these are for checking readiness/refusals independently (a fresh
      # shell polling a `start` someone else kicked off, or a dry-run binary/port check).
      preflight) exec "{{ app_dir }}/scripts/hc-mesh.sh" preflight ;;
      # build the mesh's OWN storage (p2p p2p-iroh) + doorway binaries and install them into the
      # pool's mesh-bin/ paths, which the gate never writes; MESH_BUILD_DRY_RUN=1 prints the commands.
      # Storage and doorway first try `epr artifact fetch` (the same closure built on a sibling
      # device, whole-blob verified; MESH_BUILD_FETCH=0 opts out) and fall through to cargo on any
      # typed gap; a cargo build is recorded with `epr artifact put --cross` (`unrecorded:` + a
      # `<slot>/mesh-bin/.unrecorded` marker on failure; the build still succeeds).
      # build writes the mesh-bin paths every running household doorway/storage re-execs from, so it
      # is held to the same owner-check as the restart arms below.
      build)
        if [[ "${MESH_BUILD_DRY_RUN:-0}" != "1" ]]; then
          owner_rc=0
          force=()
          if [[ "${MESH_RESTART_FORCE:-0}" == "1" ]]; then force=(--force); fi
          "{{ root }}/genesis/agentic/bin/berth" owner-check mesh --action build --note "just mesh build {{ args }}" "${force[@]}" || owner_rc=$?
          if [[ "$owner_rc" -ne 0 && "$owner_rc" -ne 4 ]]; then echo "  (for this arm the override is MESH_RESTART_FORCE=1)" >&2; exit "$owner_rc"; fi
        fi
        exec "{{ app_dir }}/scripts/hc-mesh.sh" build {{ args }} ;;
      wait) exec "{{ app_dir }}/scripts/hc-mesh.sh" wait {{ args }} ;;
      quiesce) exec "{{ app_dir }}/scripts/hc-mesh-quiesce.sh" ;;
      monitor) exec python3 "{{ app_dir }}/scripts/hc-mesh-monitor.py" ;;
      # matrix/recovery/recovery-matrix are MEASURE-class runs (windows, restarts, repeated shapes):
      # they claim `mesh --class measure` first, so on the dev berth they are refused (exit 3, naming
      # `just measure <scope>`) unless MEASURE_ON_DEV_BERTH=1 declares the override (ttl BERTH_TTL,
      # default 3600 s) and puts dev-berth-held-by-measure@1 on the record.
      matrix|recovery|recovery-matrix)
        berth="{{ root }}/genesis/agentic/bin/berth"
        berth_rc=0
        berth_out="$("$berth" claim mesh --class measure --ttl "${BERTH_TTL:-3600}" --note "mesh {{ action }} {{ args }}")" || berth_rc=$?
        if [[ -n "$berth_out" ]]; then echo "$berth_out"; fi
        if [[ "$berth_rc" -ne 0 && "$berth_rc" -ne 4 ]]; then exit "$berth_rc"; fi
        if [[ "$berth_rc" -eq 0 && "$berth_out" != *renewed* ]]; then
          trap '"$berth" release mesh >/dev/null 2>&1 || true' EXIT
        fi
        case "{{ action }}" in
          matrix) "{{ app_dir }}/scripts/hc-mesh-transport-matrix.sh" ;;
          recovery) "{{ app_dir }}/scripts/hc-mesh-recovery.sh" {{ args }} ;;
          recovery-matrix) "{{ app_dir }}/scripts/hc-mesh-recovery-matrix.sh" ;;
        esac ;;
      # Restart arms (ratchet lane D, rung D2 pawls — 2026-08-28): the same hc-mesh.sh actions the
      # recovery harness drives, reachable through the verb so a shift never has to know the script.
      # doorway-restart re-execs one doorway (a | b | c) on the binary now at its path, with its
      # captured env — how a rebuilt doorway reaches the running household without a full restart.
      # Every restart arm swaps the bytes under whoever holds the household: refused (exit 3, holder
      # named) while another live session holds `mesh` — a restart under a running lane makes its
      # receipt attest a binary it never tested (2026-10-16). MESH_RESTART_FORCE=1 = override row.
      conductors-restart|storage-restart|doorway-restart)
        owner_rc=0
        force=()
        if [[ "${MESH_RESTART_FORCE:-0}" == "1" ]]; then force=(--force); fi
        "{{ root }}/genesis/agentic/bin/berth" owner-check mesh --action "{{ action }}" --note "just mesh {{ action }} {{ args }}" "${force[@]}" || owner_rc=$?
        if [[ "$owner_rc" -ne 0 && "$owner_rc" -ne 4 ]]; then echo "  (for this arm the override is MESH_RESTART_FORCE=1)" >&2; exit "$owner_rc"; fi
        exec "{{ app_dir }}/scripts/hc-mesh.sh" "{{ action }}" {{ args }} ;;
      # The sign-in portal (doorway-app `ng serve` on THRESHOLD_PORT) is shed by the
      # workspace RAM guard like any other fat node process and nothing supervises it.
      # `just test mesh-browser` refuses to start without it, and this is the arm that
      # brings it back — no other mesh component is touched.
      portal-restart) exec "{{ app_dir }}/scripts/hc-mesh.sh" portal-restart ;;
      join-peer) exec "{{ app_dir }}/scripts/hc-mesh.sh" join-peer {{ args }} ;;
      *) echo "mesh action must be start|preflight|build [storage|doorway|beacon]|wait [--timeout N]|stop|status|probe|prologue|quiesce|monitor|matrix|recovery|recovery-matrix|conductors-restart|storage-restart [peer...]|doorway-restart <a|b|c>|portal-restart|join-peer <fresh-name>" >&2; exit 2 ;;
    esac

# Seed content or validate a corpus facet (profile: local|alpha|mesh). False content dry-run modes are intentionally absent.
seed action="validate" profile="local" scope="content" limit="" ids="":
    #!/usr/bin/env bash
    set -euo pipefail
    seed_ids={{quote(ids)}}
    if [[ -n "$seed_ids" && ( "{{ action }}" != apply || "{{ scope }}" != content ) ]]; then
      echo "seed IDs require apply content" >&2; exit 2
    fi
    cd "{{ seeder_dir }}"
    export CONDUCTOR_URLS="${CONDUCTOR_URLS:-ws://localhost:4445}"
    case "{{ profile }}" in
      local) ;;
      alpha)
        export DOORWAY_URL=https://doorway-alpha.elohim.host
        export DOORWAY_API_KEY=dev-elohim-auth-2024
        export STORAGE_URL=https://storage-alpha.elohim.host
        export HOLOCHAIN_ADMIN_URL='wss://doorway-alpha.elohim.host?apiKey=dev-elohim-auth-2024'
        export ADMIN_PROXY_URL=https://doorway-alpha.elohim.host
        ;;
      mesh)
        # The household mesh THIS host owns (`just mesh start`): the seed-chain env comes from
        # hc-mesh.sh's `mesh_seed_env` — the one source of truth `just test mesh` and the CI mesh
        # stage already read (DOORWAY_URL/STORAGE_URL/DOORWAY_API_KEY/ADMIN_PROXY_URL + the cast's
        # CONDUCTOR_URLS). `set +e` around the source: hc-mesh.sh is `set -u` only and its
        # optional-binary probes exit non-zero at load.
        set +e
        # shellcheck source=/dev/null
        source "{{ app_dir }}/scripts/hc-mesh.sh"
        set -e
        mesh_seed_env
        export ADMIN_PROXY_URL="${ADMIN_PROXY_URL:-$DOORWAY_URL}"
        ;;
      *) echo "seed profile must be local|alpha|mesh" >&2; exit 2 ;;
    esac
    case "{{ action }}" in
      validate)
        case "{{ scope }}" in
          content) exec pnpm exec tsx src/schema-validation.ts ../data/lamad/content ;;
          all) exec pnpm run validate:all ;;
          collectives|humans|presences|account-packages|devices|deployments|corpora)
            exec pnpm run "validate:{{ scope }}"
            ;;
          *) echo "validation scope must be content|all|collectives|humans|presences|account-packages|devices|deployments|corpora" >&2; exit 2 ;;
        esac
        ;;
      apply)
        case "{{ scope }}" in
          content)
            args=()
            if [[ -n "$seed_ids" ]]; then
              args+=(--content-only "--ids=$seed_ids")
            fi
            if [[ -n "{{ limit }}" ]]; then
              [[ "{{ limit }}" =~ ^[0-9]+$ ]] || { echo "seed limit must be a positive integer" >&2; exit 2; }
              args+=(--limit "{{ limit }}")
            fi
            exec pnpm exec tsx src/seed.ts "${args[@]}"
            ;;
          conductors) exec pnpm exec tsx src/seed-conductor-identities.ts ;;
          agent-bindings) exec pnpm exec tsx src/seed-agent-bindings.ts ;;
          humans) exec pnpm exec tsx src/seed-humans.ts ;;
          collectives) exec pnpm exec tsx src/seed-collectives.ts ;;
          presences) exec pnpm exec tsx src/seed-presences.ts ;;
          accounts) exec pnpm exec tsx src/seed-accounts.ts ;;
          nodes) exec pnpm exec tsx src/seed-nodes.ts ;;
          epr-atoms) exec pnpm exec tsx src/seed-epr-atom.ts ;;
          commitments) exec pnpm exec tsx src/seed-commitments.ts ;;
          household) exec pnpm exec tsx src/seed-household-formation.ts ;;
          delegates) exec pnpm exec tsx src/seed-delegates-compute.ts ;;
          test-admin) exec pnpm exec tsx src/seed-test-admin.ts ;;
          *) echo "apply scope must be content|conductors|agent-bindings|humans|collectives|presences|accounts|nodes|epr-atoms|commitments|household|delegates|test-admin" >&2; exit 2 ;;
        esac
        ;;
      stats) exec pnpm exec tsx src/stats.ts ;;
      diagnose) exec pnpm exec tsx src/diagnose.ts ;;
      *) echo "seed action must be validate|apply|stats|diagnose" >&2; exit 2 ;;
    esac

# Render a page or the Graphos component system.
look kind="page" target="":
    #!/usr/bin/env bash
    set -euo pipefail
    cd "{{ a2o_dir }}"
    case "{{ kind }}" in
      page) [[ -n "{{ target }}" ]] || { echo "usage: just look page <url>" >&2; exit 2; }; exec pnpm look "{{ target }}" ;;
      graphos) [[ -n "{{ target }}" ]] || { echo "usage: just look graphos <list|story|sheet>" >&2; exit 2; }; exec pnpm graphos "{{ target }}" ;;
      *) echo "look kind must be page|graphos" >&2; exit 2 ;;
    esac

# Show the runtime, habits, saga, CI preview, seed, or RAM-guard state.
status view="all":
    #!/usr/bin/env bash
    set -euo pipefail
    runtime() {
      for endpoint in 'Doorway|http://localhost:8888/health' 'Storage|http://localhost:8090/health'; do
        name="${endpoint%%|*}"; url="${endpoint#*|}"
        if curl -sf -m 2 "$url" >/dev/null; then printf '%-10s UP\n' "$name"; else printf '%-10s down\n' "$name"; fi
      done
      "{{ app_dir }}/scripts/hc-mesh.sh" status 2>/dev/null || true
    }
    case "{{ view }}" in
      runtime) runtime ;;
      habits) python3 "{{ root }}/.claude/scripts/habits-status.py" --full ;;
      saga) python3 "{{ root }}/.claude/scripts/saga-status.py" ;;
      ci) node "{{ root }}/genesis/orchestrator/preview.mjs" origin/dev ;;
      seed) cd "{{ seeder_dir }}"; exec pnpm exec tsx src/stats.ts ;;
      ram) exec python3 "{{ root }}/genesis/agentic/bin/ram-guard" status ;;
      # gates: the integrator's harvest — reds recurring across this device's recent pushes, cheap
      # reds that arrived late, time run after a first red — then the seconds preflight for what this
      # branch would select. Habit careless-reds-cost-seconds (genesis/orchestrator/.epr-meta).
      gates)
        node "{{ root }}/genesis/orchestrator/gate-live.mjs" harvest --last 20
        base="$(git -C "{{ root }}" merge-base HEAD origin/dev 2>/dev/null || echo HEAD)"
        changed="$(mktemp)"; trap 'rm -f "$changed"' EXIT
        git -C "{{ root }}" diff --name-only "$base" > "$changed"
        projects="$(node "{{ root }}/genesis/orchestrator/gate-runner.mjs" --changed-file-list --names --order cost < "$changed" | xargs)"
        if [ -n "$projects" ]; then
          echo "[gate] would run, cheapest first: $projects"
          GATE_CHANGED_FILES="$changed" node "{{ root }}/genesis/orchestrator/gate-preflight.mjs" --projects $projects
        fi ;;
      # device: has this workspace ARRIVED as one of its human's devices — six ok/REFUSED lines
      # (epr binary · device key · roster bound · embed model · fold attested · berth moored), each
      # REFUSED naming its fix; exit 1 on any REFUSED. Spec: elohim/lvi/docs/specs/2026-10-10-workspace-arrival-as-declared-device.md
      device) exec "${EPR_BIN:-epr}" device status --root "{{ root }}" ;;
      all) runtime; python3 "{{ root }}/genesis/agentic/bin/ram-guard" status --brief || true; "${EPR_BIN:-epr}" device status --root "{{ root }}" || true; python3 "{{ root }}/.claude/scripts/habits-status.py" ;;
      *) echo "status view must be all|runtime|habits|saga|ci|seed|ram|gates|device" >&2; exit 2 ;;
    esac

# Generate or verify derived interfaces. Safe default: verify.
codegen target="all" mode="verify":
    #!/usr/bin/env bash
    set -euo pipefail
    [[ "{{ mode }}" == "verify" || "{{ mode }}" == "write" ]] || { echo "codegen mode must be verify|write" >&2; exit 2; }
    run_target() {
      case "$1:{{ mode }}" in
        schema:verify) pnpm run schema:codegen:ts -- --verify; pnpm run schema:codegen:rs -- --verify ;;
        schema:write) pnpm run schema:codegen:ts; pnpm run schema:codegen:rs ;;
        domains:verify) pnpm run manifest:codegen:verify; pnpm run lamad:codegen:verify; pnpm run imagodei:codegen:verify; pnpm run shefa:codegen:verify; pnpm run qahal:codegen:verify; pnpm run avodah:codegen:verify ;;
        domains:write) pnpm run lamad:codegen; pnpm run imagodei:codegen; pnpm run shefa:codegen; pnpm run qahal:codegen; pnpm run avodah:codegen ;;
        routes:verify) pnpm run route-claims:codegen:verify ;;
        routes:write) pnpm run route-claims:codegen ;;
        agents:verify) node elohim/sdk/domains/elohim-agent/scripts/package-projections.mjs verify ;;
        agents:write) node elohim/sdk/domains/elohim-agent/scripts/package-projections.mjs project --write-fixtures --write-runtime ;;
        wire-types:verify) pnpm run wire-types:generate; git diff --exit-code -- elohim/sdk/storage-client-ts/src/generated ;;
        wire-types:write) pnpm run wire-types:generate ;;
        elements:verify) pnpm run elements:codegen:verify ;;
        elements:write) pnpm run elements:codegen ;;
        rakia:verify) pnpm run rakia:codegen:rs:verify ;;
        rakia:write) pnpm run rakia:codegen:rs ;;
        *) echo "codegen target must be all|schema|domains|routes|agents|wire-types|elements|rakia" >&2; exit 2 ;;
      esac
    }
    if [[ "{{ target }}" == all ]]; then
      for target in schema domains routes agents elements rakia; do run_target "$target"; done
    else
      run_target "{{ target }}"
    fi

# ---- Private manifest runners -------------------------------------------------

# Executable contract probe for run-local-gate.sh's env handling. Not registered
# in any manifest; invoked directly by gate-runner.test.mjs so that
# `rustflags: ""` collapsing back to inherit can never regress silently.
_gate-selftest-env:
    @echo "RUSTFLAGS=[${RUSTFLAGS-<unset>}] CARGO_TARGET_DIR=[${CARGO_TARGET_DIR-<unset>}]"
    @echo "CARGO_BUILD_JOBS=[${CARGO_BUILD_JOBS-<unset>}] RUST_TEST_THREADS=[${RUST_TEST_THREADS-<unset>}] GATE_CARGO_ENV=[${GATE_CARGO_ENV-<unset>}]"

_gate-elohim-library:
    cd app/elohim-library && pnpm exec eslint projects/elohim-service/src projects/lamad-ui/src projects/html5-app-plugin/src
    cd app/elohim-library/projects/elohim-service && pnpm exec tsc --noEmit && pnpm exec tsc --noEmit -p tsconfig.spec.json && pnpm exec vitest run

_gate-elohim-storybook:
    cd app/elohim-library && pnpm run build-storybook && pnpm run test-storybook:ci

_gate-elements-codegen:
    pnpm run elements:codegen:verify
    pnpm --filter elohim-core test

_gate-elohim-compute:
    cd elohim/elohim-compute && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" -- -D warnings \
      ::: test -- cargo test --no-fail-fast

_gate-elohim-epr:
    cd elohim && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" -p elohim-epr -p elohim-epr-rea -p elohim-epr-index -- -D warnings \
      ::: test -- cargo test --no-fail-fast -p elohim-epr -p elohim-epr-rea -p elohim-epr-index --all-targets

_gate-elohim-live-session:
    cd elohim && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check -p elohim-live-session \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" -p elohim-live-session --all-targets -- -D warnings \
      ::: test -- cargo test --no-fail-fast -p elohim-live-session --all-targets

_gate-elohim-ark:
    cd elohim && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check -p elohim-ark-core -p elohim-ark-supervisor -p elohim-ark \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" -p elohim-ark-core -p elohim-ark-supervisor -p elohim-ark -- -D warnings \
      ::: test -- cargo test --no-fail-fast -p elohim-ark-core -p elohim-ark-supervisor -p elohim-ark --all-targets \
      ::: test-doc -- cargo test --no-fail-fast -p elohim-ark-core --doc

# Private sensor, consultation and delivery contracts; no live model calls.
_gate-dialogue-stasis:
    python3 -m unittest discover -s genesis/agentic -p 'stasis*_test.py'
    python3 -m unittest discover -s .claude/hooks/tests -p 'test_dialogue_stasis_sense.py'
    node --test elohim/sdk/domains/elohim-agent/scripts/stasis-keeper.test.mjs

# Real ark/namespace fault injection is required; absent containment primitives refuse.
_gate-agentic-shift:
    node --test genesis/agentic/objective-schema.test.mjs genesis/agentic/readiness.test.mjs genesis/agentic/seed-target.test.mjs
    python3 -m unittest discover -s genesis/agentic -p 'shift*_test.py'
    python3 -m unittest genesis.agentic.berth_test
    # The cargo-pool library every session hook sources (backlog row 6), with family_busy (row 13).
    python3 -m unittest genesis.agentic.pool_preflight_test genesis.agentic.pool_family_test genesis.agentic.pool_artifact_hashes_test genesis.agentic.lsp_attach_test genesis.agentic.lsp_flycheck_test

# Agent-authored Python utilities and hooks. Every file reports even after an earlier red.
_gate-agentic-tools:
    #!/usr/bin/env bash
    set -uo pipefail
    result=0
    # The recipe always tests the device head: an EPR_BIN inherited from a developer's shell is not a
    # caller's choice (it may name a release that is not the head). Only a direct caller of a test file
    # (epr-cli tests/session_envelope.rs, the a2o steps, bootstrap_projection) passes a candidate.
    epr_bin="$(node genesis/orchestrator/device-epr.mjs)" || epr_bin=""
    if [[ -n "$epr_bin" && -x "$epr_bin" ]]; then
      export EPR_BIN="$epr_bin"
    else
      unset EPR_BIN
      printf '%s\n' '[agentic-tools] FAIL genesis/agentic/session_envelope_test.py (UNMEASURED — device head epr is unavailable)'
      result=1
    fi
    run_test() {
      local test_file="$1"
      shift
      local output status count
      output="$("$@" 2>&1)"
      status=$?
      printf '%s\n' "$output"
      count="$(TEST_FILE="$test_file" TEST_OUTPUT="$output" python3 -c '
    import os, re
    path = os.environ["TEST_FILE"]
    text = os.environ["TEST_OUTPUT"]
    unittest_counts = re.findall(r"^Ran ([0-9]+) tests?", text, re.MULTILINE)
    session_counts = re.findall(r"^session_envelope_test: ([0-9]+) cases", text, re.MULTILINE)
    direct_count = len(re.findall(r"^ok\s", text, re.MULTILINE))
    if path == "genesis/agentic/session_envelope_test.py":
        print(session_counts[-1] if session_counts else 0)
    elif path == ".claude/hooks/tests/test_ram_guard.py":
        print(direct_count)
    else:
        print(unittest_counts[-1] if unittest_counts else 0)
    ')"
      printf '[agentic-tools] COLLECT %s (%s tests)\n' "$test_file" "$count"
      if [[ "$status" -eq 0 && "$count" =~ ^[0-9]+$ && "$count" -gt 0 ]]; then
        printf '[agentic-tools] PASS %s\n' "$test_file"
      elif [[ "$status" -eq 0 ]]; then
        printf '[agentic-tools] FAIL %s (collected zero tests)\n' "$test_file"
        result=1
      else
        printf '[agentic-tools] FAIL %s (exit %s; collected %s tests)\n' "$test_file" "$status" "${count:-unknown}"
        result=1
      fi
    }
    skip_reason() {
      case "$1" in
        .claude/hooks/tests/test_dialogue_stasis_sense.py) printf '%s' 'owned and run by dialogue-stasis' ;;
        genesis/agentic/stasis_audit_test.py|genesis/agentic/stasis_control_test.py|genesis/agentic/stasis_coordinator_test.py|genesis/agentic/stasis_keeper_test.py|genesis/agentic/stasis_no_allow_test.py|genesis/agentic/stasis_policy_test.py|genesis/agentic/stasis_probe_test.py|genesis/agentic/stasis_runtime_test.py) printf '%s' 'owned and run by dialogue-stasis' ;;
        genesis/agentic/berth_test.py|genesis/agentic/lsp_attach_test.py|genesis/agentic/lsp_flycheck_test.py|genesis/agentic/pool_artifact_hashes_test.py|genesis/agentic/pool_family_test.py|genesis/agentic/pool_preflight_test.py|genesis/agentic/shift_attribution_test.py|genesis/agentic/shift_evidence_test.py|genesis/agentic/shift_gate_observer_test.py|genesis/agentic/shift_initialization_test.py|genesis/agentic/shift_inputs_test.py|genesis/agentic/shift_lease_test.py|genesis/agentic/shift_process_test.py|genesis/agentic/shift_readiness_test.py|genesis/agentic/shift_reconcile_test.py|genesis/agentic/shift_repair_test.py|genesis/agentic/shift_submodule_test.py|genesis/agentic/shift_test.py) printf '%s' 'owned and run by agentic-shift' ;;
        *) return 1 ;;
      esac
    }
    mapfile -t test_files < <(python3 -c '
    import glob, json, os
    with open("genesis/orchestrator/build-manifest.json", encoding="utf-8") as source:
        patterns = json.load(source)["gate"]["projects"]["agentic-tools"]["inputs"]["sources"]
    files = {path for pattern in patterns for path in glob.glob(pattern, recursive=True)
             if path.endswith(".py") and (os.path.basename(path).startswith("test_")
                                          or os.path.basename(path).endswith("_test.py"))}
    print("\n".join(sorted(files)))
    ')
    for test_file in "${test_files[@]}"; do
      if reason="$(skip_reason "$test_file")"; then
        printf '[agentic-tools] SKIP %s (%s)\n' "$test_file" "$reason"
        continue
      fi
      test_dir="${test_file%/*}"
      test_name="${test_file##*/}"
      if [[ "$test_file" == genesis/agentic/session_envelope_test.py ]]; then
        run_test "$test_file" python3 "$test_file" --parallel --jobs "${AGENTIC_TOOLS_JOBS:-4}"
      elif [[ "$test_file" == .claude/hooks/tests/test_ram_guard.py ]]; then
        run_test "$test_file" python3 "$test_file"
      elif [[ "$test_file" == .claude/hooks/tests/* ]]; then
        run_test "$test_file" python3 -m unittest discover -s "$test_dir" -p "$test_name"
      else
        run_test "$test_file" python3 -m unittest "$test_file"
      fi
    done
    exit "$result"

# `pnpm build` first: @elohim/epr ships no dist/ in the tree, so a consumer's
# import fails at module resolution rather than at type-check. Testing a package
# that cannot be imported proves the tests, not the package.
_gate-epr-ts:
    cd elohim/sdk/epr-ts && pnpm build && pnpm test

# elohim/eprfs is its own native workspace with no per-project justfile; the
# recipe lives here so the manifest's typed contract has a real target.
# Check published version collisions before building, without Cargo registry credentials.
# Ingest is a write: it delivers a candidate only after every check passed. The source state
# and HEAD it records are read before the checks, so an edit made while they run reads dirty.
# The bins are built from this checkout before the tests: `bin_build_view` reads the dep-info
# (`debug/epr.d`) beside the epr bin, which `cargo test` never rewrites, and the slot is shared by
# every claude/* worktree, so without this the test judged whichever checkout last built the bin.
# The ingest's build after the tests stays: `cargo test` runs with the published blob-store
# feature and uplifts its test-profile epr over `debug/epr`; that second build, a fresh no-op
# (well under a second), puts back the bytes the ingest delivers.
# The test step passes `--no-fail-fast`: it runs every test binary and reports all failures in one run
# (2026-11-26: an integration stack failed this gate three times, on three different tests, 15 to 20
# minutes each, because cargo test stops after the first failing binary).
_gate-eprfs:
    @before="$("$CARGO_TARGET_DIR/debug/epr" bin --tool epr source-state 2>/dev/null || "${EPR_BIN:-epr}" bin --tool epr source-state 2>/dev/null || echo none)"; \
      tested_head="$(git rev-parse HEAD)"; \
      export ARK_BIN="${CARGO_TARGET_DIR:-$(pwd)/elohim/target}/debug/ark"; \
      set -- --workspace; \
      if [ -n "${GATE_CARGO_PACKAGES:-}" ]; then set --; for package in $GATE_CARGO_PACKAGES; do set -- "$@" -p "$package"; done; fi; \
      (cd elohim/eprfs && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" \
        fmt -- cargo fmt --check \
        ::: precheck -- python3 "{{justfile_directory()}}/scripts/ci/publish_eprfs.py" --precheck \
        ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" "$@" --all-targets -- -D warnings \
        ::: bins -- cargo build -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store \
        ::: ark -- cargo build --manifest-path ../Cargo.toml -p elohim-ark --bin ark \
        ::: test -- cargo test --no-fail-fast "$@" --features elohim-epr-cli/blob-store -- --skip live_corpus_ \
        ::: nofeature -- cargo test --no-fail-fast -p elohim-epr-cli --features peer --lib -- no_blob_store_build_) || exit $?; \
      EPRFS_SOURCE_BEFORE="$before" EPRFS_TESTED_HEAD="$tested_head" just _eprfs-ingest-around build

# The eprfs live-corpus legs (backlog steward-device-arrival-open-items row 7): the `live_corpus_*`
# tests read the documentation tree, the memory directory, every CLAUDE.md and every `.epr-meta`
# manifest. `_gate-eprfs` skips them (`--skip live_corpus_`), so a documentation commit leaves the
# workspace key alone; this project keys on those reads (their `gate-reads(eprfs-live-corpus)`
# lines) and runs in the eprfs slot with the same `--workspace` feature set, so a warm slot
# compiles only these five test binaries. Each binary must pass at least one live leg: a rename or
# a filter drift fails here instead of passing on zero tests.
_gate-eprfs-live-corpus:
    #!/usr/bin/env bash
    set -uo pipefail
    cd elohim/eprfs
    log="$(mktemp)"
    trap 'rm -f "$log"' EXIT
    for target in flow_cites flow_scope live_manifest_integrity feedback_judge feedback_readings; do
      cargo test --workspace --features elohim-epr-cli/blob-store --test "$target" -- live_corpus_ 2>&1 | tee "$log"
      status=${PIPESTATUS[0]}
      [ "$status" -eq 0 ] || exit "$status"
      ran=$(grep -cE '^test live_corpus_[A-Za-z0-9_]+ \.\.\. ok$' "$log" || true)
      if [ "${ran:-0}" -lt 1 ]; then
        echo "[gate] eprfs-live-corpus: --test $target passed no live_corpus_ test; a rename or a filter drift would skip the live legs" >&2
        exit 1
      fi
      echo "[gate] eprfs-live-corpus: --test $target passed $ran live leg(s)"
    done

# Native seam guidance's non-Rust contracts: the declaration and method schemas hold every
# declaration the opt-in binding names, and the hook adapter stays private and fails visibly.
_gate-seam-guidance-contracts:
    node --test elohim/sdk/domains/elohim-agent/scripts/seam-guidance.test.mjs
    python3 elohim/sdk/domains/elohim-agent/tests/seam_hook_test.py

# Build epr and bin-launch at HEAD in the eprfs gate's slot and ingest the build. Pre-push runs
# this (`gate-runner.mjs --target eprfs --recipe _eprfs-deliver`) when the gate was satisfied by
# a receipt: the receipt carries the test verdict for this exact epr source closure across
# commits, but not the bytes, so without it the pushed commit has no candidate to land.
_eprfs-deliver:
    @just _eprfs-ingest-around build

# Run `cargo test --workspace` (test, then the build) or build the device binaries (build), then
# ingest debug/epr at HEAD into the device store as a dev-context candidate, and offer that release
# to this person's other devices (genesis/orchestrator/eprfs-produce.sh: describe, key and a
# crossed `artifact put` of these same bytes; a refusal prints one line and the gate stays green).
# gate-runner gives each linked worktree a -wt-<basename> target suffix, so another
# worktree cannot replace this tested artifact before the staging copy below.
# Accepted residual: a concurrent rebuild in this same worktree can still replace debug/epr.
# "Clean" is judged over epr's own source closure (epr bin source-state), not the whole
# tree: hooks keep `.claude/data` ledgers dirty in the main checkout. Before the slot's first
# build there is no debug/epr to judge with, so the device's own epr reads the "before" state.
_eprfs-ingest-around mode:
    @before="${EPRFS_SOURCE_BEFORE:-$("$CARGO_TARGET_DIR/debug/epr" bin --tool epr source-state 2>/dev/null || "${EPR_BIN:-epr}" bin --tool epr source-state 2>/dev/null || echo none)}"; \
      tested_head="${EPRFS_TESTED_HEAD:-$(git rev-parse HEAD)}"; \
      if [[ "{{mode}}" == test ]]; then \
        set -- --workspace; \
        if [ -n "${GATE_CARGO_PACKAGES:-}" ]; then set --; for package in $GATE_CARGO_PACKAGES; do set -- "$@" -p "$package"; done; fi; \
        (cd elohim/eprfs && cargo test --no-fail-fast "$@" --features elohim-epr-cli/blob-store) || exit $?; \
      fi; \
      (cd elohim/eprfs && cargo build -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store) || exit $?; \
      after="$("$CARGO_TARGET_DIR/debug/epr" bin --tool epr source-state 2>/dev/null || echo none)"; \
      tree_clean=false; \
      if [[ "$before" == "$after" && "$before" == *'"clean":true'* ]]; then tree_clean=true; fi; \
      if [[ "${GATE_RECORD:-on}" == off ]]; then \
        echo "[gate] epr dev-context ingest and producer put skipped (GATE_RECORD=off: a re-execution records nothing)"; \
      elif [[ -x "$CARGO_TARGET_DIR/debug/epr" ]]; then \
        if ingested="$("$CARGO_TARGET_DIR/debug/epr" bin --tool epr ingest "$CARGO_TARGET_DIR/debug/epr" \
          --source-commit "$tested_head" --tree-clean "$tree_clean" \
          --gate-run "${GATE_RUN_KIND:-local-gate}")"; then \
          bash "{{justfile_directory()}}/genesis/orchestrator/eprfs-produce.sh" "$tested_head" "$tree_clean" "$ingested" \
            || echo "[gate] epr producer put skipped (the producer exited $?; gate remains green)"; \
        else echo "[gate] epr dev-context ingest skipped (store refused; gate remains green)"; fi; \
      else \
        echo "[gate] epr dev-context ingest skipped ($CARGO_TARGET_DIR/debug/epr was not built)"; \
      fi

# Exercise the agent journey against the same native binary just built in the
# manifest-selected pool slot; the Cucumber profile owns isolated local fixtures.
_gate-memory-ceremony:
    # Station six round (a) (2026-09-11): genesis/scripts/memory_balance.py, its shell wrapper
    # and its unittest are deleted. The paired burden/benefit measure is native —
    # elohim/eprfs/epr-cli/src/flow/memory/footprint.rs (METHOD_VERSION bounded-memory-balance-v1),
    # gated below by --test flow_memory_footprint, whose pinned normalized digest is asserted
    # unconditionally and does not need the Python oracle to be present.
    # One build command, the same package set as the eprfs gate's ingest (`_eprfs-ingest-around`),
    # and `--workspace` on the tests below, the same feature set as `_gate-eprfs`: this gate shares
    # the eprfs slot, and a `-p elohim-epr-cli` build resolves features differently, so it
    # recompiled the workspace and its test binaries after the eprfs gate had just built them
    # (measured 2026-11-17: about 790 s of this gate's 1152 s).
    # The hooks suite's session-envelope fixture copies bin-launch from beside debug/epr.
    cargo build --manifest-path elohim/eprfs/Cargo.toml -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch --features elohim-epr-cli/blob-store
    # Station five (2026-09-10): the recall executor and the identity-closed corrections view are
    # native. These two binaries carry the 60 Python recall cases (54 counterparts + 6 retired as
    # out-of-process artefacts); the Python suite and its scripts are gone.
    cargo test --manifest-path elohim/eprfs/Cargo.toml --workspace --test flow_memory_recall --test flow_concerns_corrections --test flow_memory_footprint --test flow_memory_recall_golden --test flow_memory_recall_lens --test flow_memory_recall_sample --test flow_report --test flow_report_fold_lag
    # Governed-discovery station 4 (final review, ruling I3): the native semantic provider's own
    # suites — the fold, the semantic and lexical routes, first-screen fusion, the pinned embedder
    # and the index declarations — run in the gate that covers the station.
    cargo test --manifest-path elohim/eprfs/Cargo.toml --workspace --test flow_memory_recall_fold --test flow_memory_recall_semantic --test flow_memory_recall_fusion --test flow_memory_recall_lexical --test flow_memory_recall_embedder --test flow_memory_recall_index
    # Station four (2026-09-10): the memory-index projection router and the relocated memory
    # lenses. Station six round (b) (2026-09-11) removed the kit leg from every hook, so these
    # now pin the INVERTED contract: a drift signal is a fold and only a fold, and the index
    # projection STANDS DOWN rather than falling back. Nothing else ran .claude/hooks/__tests__ —
    # the same verification-that-never-runs shape pre-push names for .claude/scripts/_lib/__tests__.
    EPR_BIN="$CARGO_TARGET_DIR/debug/epr" python3 -m unittest discover -s .claude/hooks/__tests__ -p '*_test.py'
    python3 .epr-meta/elohim/lenses/memory/__tests__/memory_coherence_audit_test.py
    cd genesis/a2o && EPR_BIN="$CARGO_TARGET_DIR/debug/epr" pnpm exec cucumber-js --profile ceremony
    cd genesis/a2o && EPR_BIN="$CARGO_TARGET_DIR/debug/epr" pnpm exec cucumber-js --profile collective-memory

_gate-seam-contracts:
    cd crates/seam-contracts && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" --all-features -- -D warnings \
      ::: test -- cargo test --no-fail-fast --all-features \
      ::: build-wasm -- env -u RUSTUP_TOOLCHAIN cargo build --target wasm32-unknown-unknown --no-default-features

# The addressing kernel links into the DNA zomes and browser builds: the wasm build is part
# of the gate, and tests/boundary.rs reads the crate's own lockfile. The wasm leg drops the
# gate's RUSTUP_TOOLCHAIN pin (the pinned toolchain carries no wasm32 std here), as the LSP's
# env_wasm_roots does in genesis/agentic/pool-policy.json.
_gate-elohim-address:
    cd crates/elohim-address && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" --all-features --all-targets -- -D warnings \
      ::: test -- cargo test --no-fail-fast --all-features \
      ::: test-release -- cargo test --release --test parse_never_panics \
      ::: build-wasm -- env -u RUSTUP_TOOLCHAIN cargo build --target wasm32-unknown-unknown --no-default-features

# The storage client is the only Rust reader of storage's blob wire shapes; its contract test
# round-trips the producer's own view serializer, so a rename on either side fails here.
_gate-elohim-storage-client:
    cd crates/elohim-storage-client && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" --all-targets -- -D warnings \
      ::: test -- cargo test --no-fail-fast

_gate-consent-grant:
    cd crates/consent-grant && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" --all-targets -- -D warnings \
      ::: test -- cargo test --no-fail-fast

_gate-hc-dbtool:
    cd elohim/holochain/tools/hc-dbtool && bash "{{justfile_directory()}}/genesis/orchestrator/gate-steps.sh" fmt -- cargo fmt --check \
      ::: lint -- node "{{justfile_directory()}}/genesis/orchestrator/cargo-lint.mjs" --all-targets -- -D warnings \
      ::: test -- cargo test --no-fail-fast

_gate-epr-storage:
    cd elohim/elohim-storage && cargo build && cargo test --test schema_contract && cargo test --test schema_contract_diesel_epr
    # public-api.test.ts imports the built package, and a fresh checkout has no dist/.
    cd elohim/sdk/storage-client-ts && pnpm build && pnpm test

_gate-elohim-sdk:
    bash scripts/ci/elohim-sdk-feature-matrix.sh

_gate-schema-dna:
    node elohim/sdk/schemas/scripts/check-dna.mjs

_gate-manifest-hygiene:
    cargo test --manifest-path elohim/holochain/tests/manifest-hygiene/Cargo.toml

_gate-sweettest-check:
    #!/usr/bin/env bash
    set -euo pipefail
    clang_include="$(ls -1d /usr/lib/clang/*/include 2>/dev/null | sort -V | tail -1)"
    BINDGEN_EXTRA_CLANG_ARGS="${BINDGEN_EXTRA_CLANG_ARGS:--I$clang_include}" OPENSSL_NO_VENDOR=1 \
      cargo check --manifest-path elohim/holochain/tests/sweettest/Cargo.toml --tests

# extern-fails-loud, enforced (elohim/holochain/dna/.epr-meta/manifest.md): each DNA
# builds in its own in-tree ./target with its own justfile-exported RUSTFLAGS (the
# documented DNA exception — no CARGO_TARGET_DIR override here), so this just calls
# each DNA's own `lint-externs` recipe in turn rather than re-declaring RUSTFLAGS.
_gate-dna-extern-lints:
    #!/usr/bin/env bash
    set -euo pipefail
    for dna in elohim imagodei infrastructure node-registry mishpat; do
      echo "[dna-extern-lints] $dna"
      just --justfile "elohim/holochain/dna/$dna/justfile" \
        --working-directory "elohim/holochain/dna/$dna" lint-externs
    done

_gate-schema-validate:
    pnpm run schema:validate
    node --test elohim/sdk/schemas/tests/work-composition.test.mjs

_gate-schema-codegen:
    pnpm run schema:codegen:ts -- --verify
    pnpm run schema:codegen:rs -- --verify
    pnpm run route-claims:codegen:verify

_gate-constants-sync:
    pnpm run schema:codegen:ts -- --verify
    cd genesis/seeder && pnpm exec vitest run src/__tests__/constants-sync.test.ts

# Durable address-profile lint (re-genesis 1). WARN-CLASS: prints violations, never fails the
# gate, until Phase 3. The flip to refuse is this recipe's body becoming just
# `bash scripts/ci/address-profile-lint.sh`.
_gate-address-profile-lint:
    bash scripts/ci/address-profile-lint.test.sh
    bash scripts/ci/address-profile-lint.sh

_gate-genesis-a2o:
    cd genesis/a2o && pnpm run lint && pnpm run format:check && pnpm run typecheck

_gate-gherkin-prepush-lint:
    cd genesis/a2o && pnpm run lint:gherkin

_gate-reach-drift:
    node genesis/seeder/scripts/check-reach-drift.mjs

_gate-domain-types:
    #!/usr/bin/env bash
    set -euo pipefail
    for domain in imagodei infrastructure lamad qahal shefa avodah; do
      cargo check --manifest-path "elohim/sdk/domains/$domain/types/Cargo.toml"
    done

_gate-rakia-codegen:
    pnpm run rakia:codegen:rs:verify

_gate-rakia-validate:
    pnpm run rakia:schema:validate

_gate-cargo-coverage:
    pnpm run validate:cargo-coverage

_gate-pipeline-list-fresh:
    node genesis/orchestrator/scripts/generate-pipeline-list.mjs
    git diff --exit-code -- genesis/orchestrator/pipeline-list.json

# SDK archive checks shared by local EPR-app packaging and CI staging, plus the
# staging ladder's own classification tests (fake curl/node, no network).
[private]
_gate-epr-app-package:
    node --test "{{ root }}/elohim/sdk/scripts/package-app.test.mjs"
    bash "{{ root }}/scripts/ci/stage-spa-blob.test.sh"

# Measure-class work leaves the dev berth: author ONE feature path as a peer-executed stage,
# submit it to the provider that holds the stores, detach, and read the receipt back into the
# ledger. Wraps genesis/agentic/compute/measure.sh (grant | worker | <feature-path> | status |
# poll | fixture). The dev berth refuses `berth claim mesh --class measure`; this is the verb the
# refusal names. MEASURE_DRY_RUN=1 prints the env block and the commands without running them.
measure *args:
    #!/usr/bin/env bash
    set -euo pipefail
    exec bash "{{ justfile_directory() }}/genesis/agentic/compute/measure.sh" {{ args }}

# One repository-wide syntax/ratchet gate; Cargo resolves the checker freshness. It runs on
# every push that selects it (the baseline moves with origin/dev) and carries only the scan and
# the adapter test, whose reads (.claude/.codex hook registrations) lie outside the checker.
_gate-rust-style:
    bash genesis/orchestrator/rust-style.sh --verify-scan

# The checker's own fmt, lint, self-tests and distribution test. They read only the checker's
# sources, the root .cargo/config.toml and the toolchain, so the verdict is keyed and reused.
_gate-rust-style-checker:
    bash genesis/orchestrator/rust-style.sh --verify-checker
