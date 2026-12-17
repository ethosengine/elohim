---
id: "backlog-dev-cli-hygiene-script-census"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Developer CLI hygiene: 362→322 npm scripts across 25 packages; eight public verbs and one manifest-driven gate path"
slug: "dev-cli-hygiene-script-census"
written: "2026-08-16"
author: "claude-fable"
status: "open"
priority: "medium"
area: "dev-loop"
domain: "process"
relatedNodeIds:
---

# Developer CLI hygiene — script census + consolidation direction

Operator-opened thread (2026-08-16): reduce complexity, context, and cognitive load
of the `npm run *` / CLI surface for the whole project.

## Census (measured 2026-08-16, worktrees/research-repos/sophia excluded)

- **362 script entries across 25 packages.** Four surfaces carry 63% of it:
  `genesis/seeder` (69), `app/elohim-app` (62), root `package.json` (54),
  `genesis/a2o` (42).
- **Name fragmentation:** `build` ×19, `test` ×16, `lint` ×10, `start` ×8,
  `typecheck` ×8, `format` ×6 — the same verb re-spelled per package, each with
  local quirks (RUSTFLAGS variants, path-dependent invocation, env-var soup).
- **Bloat classes** (from the four heavy surfaces): per-entity seed variants
  (`seed:X` + `seed:X:dev` + `seed:X:dry` — the seeder's 69 are mostly one verb ×
  a corpus × an env matrix), per-domain codegen pairs (`X:codegen` +
  `X:codegen:verify` ×9 at root), per-tag test aliases (a2o's 20+ `test:*`),
  lifecycle glue (`pre*/post*`).
- **A root `justfile` already exists** (~26 recipes: status, stack-start,
  storage-build, dna-*, seed…) but is **drifted**: last touched 2026-06-23, has
  ZERO `CARGO_TARGET_DIR`/cargo-pool awareness (the PreToolUse disk-guard DENIES
  native cargo lacking it — so `just storage-build` is either denied or mints a
  rogue legacy `target/`), points at `elohim/elohim-storage/target/release` (the
  exact legacy-target class `cargo-pool legacy-targets` reclaims), and predates
  hc-mesh / quiesce harness / `epr flow` / habits-status.

## Direction (from the parent-thread framing, ratified for capture)

1. **One root entrypoint, ~8 stable verbs** — revive the EXISTING root justfile
   (do not mint a new tool): `gate`, `test`, `dev`, `mesh` (start/stop/status/
   probe/quiesce), `seed`, `look`, `status` (habits/saga), `codegen`.
   `just --list` becomes the discoverable surface.
2. **Manifest-driven `gate`** — resolve the current tree's steps from
   `build-manifest.json` `gate.projects` (via `pipeline-registry.mjs`) so the
   pre-push hook, CI, and humans run ONE code path; kills the documented
   two-detection-path drift class (manifest walker vs grep-fallback `case`).
3. **Bury the gotchas in recipes** — RUSTFLAGS per crate, cargo-pool slot
   (explicit workspace mapping through `pool-lib.sh`; never the mis-keying
   `cargo-pool key` inference), bin-only-crate handling — encoded once; CLAUDE.md build
   section shrinks toward "run `just gate`" (direct agent-context reduction).
4. **Named profiles over env soup** — generalize the dev-tier pacing profile
   pattern (one declared block, override-able defaults) instead of ambient exports.
5. **Prune by census, not taste** — map each of the 362 scripts to a habit/gate/
   real workflow; unmapped ones get a deprecation echo for a cycle, then deletion;
   matrix-shaped families (seeder) collapse to one parameterized verb.
6. **Trajectory-respecting** — thin scaffolding composing toward lvi / `epr flow`
   / eprfs-rooted tooling, never a rival framework.

## First surgical pass (ran 2026-08-16, this doc's mint session)

Verified-dead vs verified-alive, so the next pass doesn't re-derive it:

- **Fixed:** `app/elohim-app` `build:sophia` pointed at `../sophia` (= `app/sophia`,
  which does not exist; sophia is a repo-root submodule) → corrected to `../../sophia`.
- **Removed:** `app/elohim-app` `sonar:preview` — SonarQube's `analysis.mode=preview`
  was removed upstream years ago; the script could never run against the current server.
- **Verified ALIVE at census time:** `hc:seed` (target `genesis/seeder/src/seed.ts`
  exists; path drift already fixed 2026-06-10 per `hc-seed-ports-file-path-drift.md`;
  advertised by `hc-start.sh`); the elohim-app→seeder pass-through aliases were
  live duplication, not dead code, and were retired only after the root `seed`
  verb replaced them; a2o `test:genesis:{epic,layer}`
  (parameterized `$npm_config_name`, `@epic:` tags exist in features); root
  `wire-types:*`, `validate:cargo-coverage`, `agentic:readiness` (targets exist);
  root `agentic:test` (glob matches `genesis/agentic/cargo-pool-doctor.test.mjs`).
- **Gospel drift fixed package-first:** the nonexistent elohim-app
  `pnpm run cypress:run` command was replaced by the real `genesis/a2o` E2E
  commands in the authoritative root gospel package and regenerated Claude/Codex
  projections.
- **Seeder safety correction:** `seed:validate` and `seed:dry-run` were not
  implemented modes; `seed.ts` ignored both flags and could write. Both aliases
  are gone, and the root `just seed validate` invokes the non-writing schema
  validator directly.

## Consolidation slice landed 2026-08-16

- **Public surface:** `just --list` exposes exactly eight verbs: `gate`, `test`,
  `dev`, `mesh`, `seed`, `look`, `status`, `codegen`. Safe defaults inspect or
  validate; they do not start services, generate files, or seed content.
- **One gate authority:** 32 local gate projects across 13 manifests now carry a
  typed `run` contract. `just gate` and pre-push share
  `genesis/orchestrator/gate-runner.mjs`; the grep detector and 700+ line shell
  project switch are gone. Gate-only checks use manifest `inputs` rather than a
  second name map.
- **Cargo pool:** native gates and the single-peer stack resolve explicit
  workspace slots with `pool-lib.sh`; storage keeps the custom getrandom flag,
  doorway/node/EPR clear it, eprfs keeps its `/tmp` exception, and DNA/WASM stays
  unredirected. Release artifact lookup follows the resolved pool slot, so no
  recipe depends on legacy in-tree `target/release` paths.
- **Runtime cleanup:** obsolete `storage-start.sh` and `hc-build.sh` were retired;
  `hc-start.sh` is the single-peer lifecycle owner. Snapshot/stats paths now point
  at the canonical `elohim/holochain/local-dev` and `genesis/seeder` locations.
- **Guidance cleanup:** the dead Che `start-doorway` command and its unpooled
  native build are gone; live Holochain development, roadmap acceptance, a2o
  diagnostics, and snapshot messages now route through the root verbs.
- **Script count:** the committed census population is **362 → 322** (-40).

  | Surface | Before | After | Decision |
  |---|---:|---:|---|
  | `genesis/seeder` | 69 | 53 | removed 2 unsafe pseudo-modes + 14 `*:dev` endpoint copies; root `seed action [profile] [scope] [limit]` owns `local|alpha` profiles; distinct validators/seeders/snapshot operations stay specialist commands |
  | `app/elohim-app` | 62 | 38 | removed 23 cross-package/stale lifecycle aliases; retained Angular and canonical `hc:*` compatibility commands |
  | root | 54 | 54 | retained as CI/codegen implementation surface behind the eight root verbs |
  | `genesis/a2o` | 42 | 41 | removed exact duplicate `test:practical`; tag-specific suites are intentional named test profiles |

The literal package-script count is no longer the public cognitive surface.
Remaining scripts are either CI implementation commands, verified specialist
operations, or compatibility names with live consumers. They do not get deleted
by count alone; the next removal requires a consumer migration or deadness proof.

## Evidence

- **Open follow-up, 2026-09-13:** `just mesh coordswap --happ … --peers … --json`
  exits 2 in the root dispatcher, although `hc-mesh.sh coordswap` is implemented,
  guarded by `guard_conductor_data_roots`, and documented by the lifecycle skill.
  Interrupted-sprint recovery had to find the lower-level entrypoint to perform
  a local read-only preview. Add the missing arm under the existing `mesh` verb
  in the next CLI pass, synchronizing the package-owned lifecycle guidance and
  root gospel. Verify argument forwarding with a non-mutating preview; keep
  `--apply` explicit. No new verb or independent rollout script is needed.

- `validate-manifests.mjs`: 13 manifests, 33 build steps, 0 errors.
- orchestrator suite: 101/101 tests green, including typed execution, path
  resolution, gate-only inputs, seeding safety, seam-contracts, and cargo
  workspace mappings.
- seeder suite: 487 passed, 9 skipped; a2o unit suite: 180/180 passed.
- epr-meta evaluator/resolver: 20 + 29 assertions green; app manifest `check_meta=[]`.
- both edited READMEs passed fresh-context blind-reader review.
- package-first projections for the root gospel, hc-dev-orchestrator, and
  seed-workflow regenerate cleanly; the full verifier has one pre-existing,
  unrelated stale runtime projection (`agentic-developer`).

- 2026-08-16: `just mesh monitor` added — unified mesh system monitor (`app/elohim-app/scripts/hc-mesh-monitor.py`, stdlib python, default :4210 = devfile `mesh-monitor` endpoint, `MESH_MONITOR_PORT` override). Reader over existing probe surfaces; gate-leg panel mirrors fleet-quiesce-gate.sh.
- 2026-08-21: `just mesh prologue` added — the Act I Prologue (`app/elohim-app/scripts/hc-mesh-prologue.sh`, sourced from `hc-mesh.sh`'s `mesh_seed_env`): named `CONDUCTOR_URLS` cast, landing seed via both doorways, operator-bindings → projections, per-host bundle staging (browser + server, `DECLARE_ONLY` propagation to B), the CI-order substrate chain, and the household fixture manifest (`processControl: true`). `hc-mesh.sh` is now safe to `source` (dispatch guarded); storage peers get `ALLOW_SEED_NETWORK_STAKES=1`/`ALLOW_SEED_DELEGATES_COMPUTE=1`, doorways `API_KEY_ADMIN`. Born from the 2026-08-21 mesh inventory (backlog `mesh-prologue-cast-and-env-gaps`).
- 2026-08-21: `just test mesh [scope]` added — the Act I a2o lane against `just mesh` (cucumber `mesh` profile + paths-less scoped config; env from `hc-mesh.sh mesh_seed_env`). `@act:` tags resolve via `substrate-scope.ts` against the act cluster-state files; undeclared caps warn. Spec `genesis/a2o/LAYERS.md`.
- 2026-08-24: `just mesh recovery-matrix` added — cycles the checked-in eight-row recovery scenario library across warm/cold shapes and repeated runs, alternating the recovering slot and reshaping only for peer/doorway-count changes. The source-only parser/role tests run before its Task 2 per-peer transport and Task 5 recovery-primitive dependencies land; live cycles require both interfaces.

## 2026-08-28 — M0 pawls (spec ratchet-to-delivery-dataplane-sdk-lanes)

Verbs gained arms, no new scripts: `just mesh storage-restart <peer…>` / `conductors-restart` (pass-through to
hc-mesh.sh's existing actions — a shift no longer has to know the script), `just seed apply mesh content`
(env from hc-mesh.sh `mesh_seed_env`, the same block `just test mesh` reads), `just dev conductor alpha`
(the arm previously ignored `profile` — every "join-alpha conductor" start was an isolated node). New
pre-push leg `genesis/orchestrator/scripts/t2-receipt.sh` (warn-only). Coupled context synced: root
CLAUDE.md Build & Test block. NOT yet synced: `.claude/skills/hc-dev-orchestrator/SKILL.md` — it is a
package projection (`.epr-meta/elohim/packages/skills/hc-dev-orchestrator.json`) mid-edit in a sibling
session on 2026-08-28; fold the knobs (`CONDUCTOR_ARC_FACTOR`, `CONDUCTOR_APP_PORT`, `MESH_HAPP_PATH`,
`RECOVERY_REPORTS_DIR`, `T2_RECEIPT`) into the package, then project, once that WIP lands.

## 2026-08-30 — +1 seeder script, gate-internal (CI triage, museum trap #17)

`genesis/seeder/package.json` gained `sync:cid-artifacts:check` (322 → 323). It is **not** a new
developer verb and no root verb should absorb it: it is a named handle for a flag the existing
`sync:cid-artifacts` tool already had (`--check`), minted so the new pre-push
`cid-artifact-freshness` leg can call it by name instead of by argv. Same shape as the
`validate:*` family — a gate calls it; a human runs `just gate`.

No coupled-context sync owed: not in root CLAUDE.md's Build & Test block (gate-internal), not in
the hc-dev-orchestrator lifecycle (no stack involvement), no root justfile recipe. The pre-push
leg list in `.husky/pre-push.bash` — the surface that *does* document it — was updated in the
same commit.

Residual for the next census pass: `pnpm --filter genesis-seeder …` was repo-wide-wrong (the
package is `holochain-seeder`) and **`pnpm --filter <unknown>` exits 0**, so nine remediation
hints were copy-pasteable no-ops that read as success. Fixed in `genesis/seeder/src/**` and
`.husky/pre-push.bash`; two remain in
`genesis/docs/superpowers/specs/2026-06-15-node-resource-tunables-and-exhaustion-shape-design.md`,
a managed surface that wants a cite-tooling pass. A hint naming a filter that matches nothing is
exactly the "out-of-date instructions are cognitive load" this census exists to burn down —
worth a grep sweep for other `--filter` names that no longer resolve.

## 2026-09-08 — EPR-app packaging in the existing dev verb

`just dev package <app-directory>` builds an Angular app and exposes the SDK pack/check operation. CI staging calls the same implementation; the command adds no npm alias or top-level verb. It produces archives without publishing. Household delivery remains `just test mesh`, so packaging checks cannot be mistaken for propagation or doorway boot evidence.

`EPR_APP_ADAPTER=<local-module>` selects a supplied adapter through the same `dev package` arm. Framework-specific build/layout/check/launch behavior stays in adapters; Angular is the first built-in. This adds no global client-kind enum or mandatory SSR requirement.

## 2026-09-25 — the lease router and the `measure` verb

`just test mesh` and `just mesh start|stop` now claim the household lease through `berth` with a class and a TTL (`BERTH_CLASS=verify|measure`, `BERTH_TTL`, default 1800 s, verify max 3600 s): a live holder refuses exit 3, `measure` is refused on the dev berth and names `just measure <scope>`, `MEASURE_ON_DEV_BERTH=1` is the declared override (ledger row + immediate `dev-berth-held-by-measure@1` observation), a verify lane is fenced by `timeout` at its TTL (`BUDGET-EXCEEDED`, exit 3), `mesh start` holds the daemon `mesh` class with no TTL, `mesh stop` refuses under another live holder (`MESH_STOP_FORCE=1` overrides on the record), and `matrix` / `recovery` / `recovery-matrix` are measure-class. Sessions resolve by process ancestry (moorings carry the Claude pid + start time; exit 4 = no session resolvable, the only non-blocking exit). New ninth verb: `just measure <feature-path> [--on jessica|adam] [--gap <id>]` (`genesis/agentic/compute/measure.sh`; sub-verbs `grant`, `worker`, `status`, `poll`, `fixture`) sends one feature as a peer-executed stage to the provider that holds the stores and returns immediately; the listener writes the brit validate ref, the sprint report, the gap fulfil and the habit DELTA when the completion arrives. Coupled context synced: root `CLAUDE.md` Build & Test (commits 06f296df3, 4aebfc462); the `hc-dev-orchestrator` skill is a package projection (`master: package`) and is updated through its package. Plan: `/projects/.claude-config/plans/we-ran-into-a-cryptic-robin.md`.

## 2026-09-26 — `doorway-restart` reaches the verb

`just mesh doorway-restart <a|b|c>` passes through to hc-mesh.sh's existing `doorway-restart` arm: one doorway is
restarted on the binary now at its path, with its captured environment. The arm, and the root gospel's reference to
it, predated the verb, which rejected it; found while rebuilding a doorway cure into the running household. No new
script. Coupled context synced: root `CLAUDE.md` Build & Test (via the `elohim-root-gospel` package) and the
`hc-dev-orchestrator` skill (via its package), where a stale storage-binary path was also corrected to the parked
`mesh-bin` copy. The same pass made the preflight judge each zome wasm against its own crate, so a coordinator-only
change no longer falsely refuses the integrity wasm.

- 2026-10-01 campaign 1.4: the mesh lane wrapper generates an invalid Bash variable for the maintained hyphenated late joiner `matthew-device-campaign14`; use the same scoped Cucumber profile and sprint-report builder directly for this proof. Fix is deferred to this CLI home; see `2026-10-01-campaign-1.4-household-restart.md`.

## 2026-10-10 — `status device`: the arrival preflight

`just status device` runs `genesis/agentic/bin/device-preflight`: six `ok`/`REFUSED` lines in the mesh-preflight idiom
(epr binary · device key · roster bound · embed model · fold attested · berth moored), each `REFUSED` naming the
command that cures it from the current state, exit 1 on any. It fixes nothing. Two provisioners landed beside it,
`embed-model-provision` (the pinned MiniLM bytes onto the PVC — the native fold had been reading them from MemPalace's
chroma cache under a wiped `$HOME`) and `device-memory-sync` (Claude Code's per-workspace auto-memory into the
gitignored `.claude/memory/device/`), both run by the devfile's postStart (`setup-embed-model`, `setup-device-memory`)
so a workspace inits itself. No new verb. Coupled context synced: root `CLAUDE.md` Build & Test and Persistent
workspace work; the `hc-dev-orchestrator` skill is a package projection and is updated through its package (not
touched here). Spec: `elohim/lvi/docs/specs/2026-10-10-workspace-arrival-as-declared-device.md`; habit
`workspace-device-arrival`.

## 2026-10-22 shared delivery shift surface

Added `just dev shift start|resume|status|stop|recover` under the existing `dev`
verb, backed by `genesis/agentic/shift.py`. No new npm-script family. The
`agentic-shift` manifest gate selects objective validation, real namespace/ark
recovery tests, and berth delegation checks. Root gospel, hc-dev-orchestrator,
agentic-developer and `/shift` remain package-authoritative and are projected
together. Startup recovery scans retained Git worktrees; adoption by an existing
Che workspace still requires its normal configuration update.

The seed verb accepts an optional final logical ID: `just seed apply mesh content '' '<logical-id>'`. It selects existing `--ids` plus `--content-only` behavior for a bounded prerequisite; omitted targeting preserves the existing seed command. Set `SKIP_BLOB_SYNC=true` when the prerequisite must also omit global blob sync.

## 2026-12-13 — prepare a predecessor before a dev push

`just dev land` adds an action to the existing dev verb and no package script.
It can prepare a local commit above a verified predecessor once the forge confirms
that predecessor, then runs the normal hooked Brit push. The two-device acceptance
scenario is in `genesis/a2o/features/devflow/landing-queue.feature`.

2026-12-15 — `just dev queue [json]` reads landing intents, author contacts and shared check inputs under the existing dev verb. No package script added. Inspect after fetching dev. Landing remains a separate action.

### 2026-12-17 — Opt-in waits under status

`just status sprint` keeps the existing verb and forwards arguments directly.
Use `alerts`, `opportunities` or `watch` for discovery. Run `wait jenkins JOB next`,
`wait inbox` or `wait stations` as one background task. Claude receives task
completion. Codex can request a queued notice on its invoking thread with
`--notify codex`. Two readers agreed on #2700 and two stale claims. The live
queue operation succeeded. Idle resume remains unconfirmed. The root agent
document and hc-dev-orchestrator command reference are projected from their
packages. See the artifact-store sprint STATE for the operating limits.
