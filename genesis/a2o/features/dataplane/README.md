# Dataplane validation suite

This directory holds per-concern P2P dataplane scenarios — executable BDD specifications for
cross-node synchronization, blob custody, routing, and peer-mesh behavior.

## Concern taxonomy

Each feature file in this directory tags every scenario with exactly ONE `@concern:<name>` tag.
The `byConcern` aggregator in `scripts/lib/aggregate.ts` uses this tag to bucket pass/fail/pending
results, and `scripts/lib/render-markdown.ts` renders a "Dataplane validation by concern" section
in the sprint report.

| concern | what it covers |
|---|---|
| `content-sync` | CRDT convergence — two nodes exchange an Automerge document and reach identical state |
| `peer-mesh` | DHT-peer discovery, connection establishment, and gossip propagation across household nodes |
| `blob-replication` | EPR blobHash metadata propagation to federation peers; cross-peer EPR record consistency (RED-FIRST: gap on elohim.host as of 2026-06-29) |
| `epr-projection-fallback` | EprRouter fallback when blobHash is null on a federation peer; peer-proxy or syncing-status response rather than "App not found" (RED-FIRST: gap on elohim.host as of 2026-06-29) |
| `federation-deploy` | An EPR resolves on ALL federation doorways (alpha-A AND elohim.host) — kills the per-host stageSpaBlob crutch. Primary surfaces: per-doorway `GET /db/content/{id}.blobHash` non-null + `GET /` not App-not-found across all doorways. |
| `blob-durability` | Deterministic floor — blob heal-on-read (race-fetch), chaos/churn survival, the family sees “protected” and three named households holding Grandma’s photos after her node goes offline, household-diversity placement, salvage placement, governed distribution. Sourced from `features/resilience/` (not this directory). |
| `keyspace-coverage` | Cluster-wide RS coverage, placement-gap counts, and weave-lens capacity eyes. Sourced from `features/resilience/operational-weave.feature`. |
| `reconcile-inventory` | Commitment inventory reconciliation — commitment-backed card counting, custody-pair naming, peer-discovered commitment convergence, substrate delivery reconciliation. Sourced from `features/resilience/`. |
| `operator-runtime-surface` | Operator verbs as commitment-gated protocol acts — a `delegates-compute` holder drives a reconcile and the peer attests the commitment cid; a non-holder and a revoked holder are refused; a peer serves its own telemetry. Kills the kubectl-only class and the adam-invisibility class. **RED-FIRST and currently `@wip`** — the gate primitive already exists (`elohim-storage/src/services/operation_authorization.rs`); the gap is that `/admin/*` verbs never consult it and doorways run `DEV_MODE=true`. Un-`@wip` is an operator decision (it adds a red concern to the rollup). |
| `saga-01-device-awakens` | Resiliency-saga chapter 1 — conductor connectivity + peer health, the floor every later chapter assumes. |
| `saga-02-household-forms` | Resiliency-saga chapter 2 — identity-fill discovers a household's collective cid and writes its member rows. **RED-FIRST** — born red until the identity-fill ceremony cure deploys. |
| `saga-03-eprfs-upload` | Resiliency-saga chapter 3 — the uploaded EPR's served head matches its declared head, with an attached blob, on the author peer. |
| `saga-04-doorway-serves` | Resiliency-saga chapter 4 — the root path serves the rendered landing SPA shell, not a 404. |
| `saga-05-co-steward-agreement` | Resiliency-saga chapter 5 — a Mishpat-notarized co-steward Commitment (`replicates-commons`/`replicates-dwelling`) is active in `rea_commitments`. **RED-FIRST** — born red; the loop's work queue. |
| `saga-06-heads-converge` | Resiliency-saga chapter 6 — local reconcile catch-up + zero divergence, extended to a cross-doorway same-served-head proof. |
| `saga-07-custody-witnessed` | Resiliency-saga chapter 7 — a labeled custody-class gauge showing an observed, classified shard holder. **RED/PENDING** — the fold exists (`elohim-facings`) but the gauge is not deployed yet. |
| `saga-08-capacity-reported` | Resiliency-saga chapter 8 — cluster-aggregate free/stewarded custodian capacity gauges are live and readable. |
| `saga-09-projectors-carry` | Resiliency-saga chapter 9 — the household-resilience projection's `commitmentBackedReplication.totalPledgedBytes` reflects real pledged bytes. **RED-FIRST** — born red; `household_resilience.rs` hard-codes this field to its zero default (T15 TODO). |
| `saga-10-card-tells-truth` | Resiliency-saga chapter 10 — two doorways report the SAME non-zero stewarding count for the same content ("two doorways, one truth"). **RED-FIRST** — depends on chapters 5 and 9 landing first. |
| `saga-11-pull-queue-retires` | Resiliency-saga chapter 11 — the pull queue reaches `caughtUp`, and any pin set aside to get there is counted (`elohim_acquisition_pins_retired`) rather than silently dropped. |
| `trust-priced-sync` | A peer derives a CLASS for each edge (`unverified` / `public` / `community` / `trusted`) from what it can verify of the other peer's membership, relationship and replication-commitment records on the DHT; the class labels the sync-request counter and keys that edge's catch-up budget (fetch window, patience, backoff cap, admission weight) — trust widens, never gates. **RED-FIRST** — scenario 1 fails today because the trust handshake is a stub that prices every edge `public`; scenarios 2–5 are `@wip` until their stations land. Spec: `genesis/docs/superpowers/specs/2026-09-01-trust-priced-sync-edge-design.md`. |
| `accountable-correction` | Who may amend a record, how a witnessed correction (a `FeedbackSignal`) is discovered and applied once, and what a peer shows when it cannot know. Slice 1 of the reimplementation sequence: the root author alone may accept a correction (`create_vouch` accept-correction) and publish its successor (`amend_content` naming an explicit predecessor); a correction alone never debits standing; discovery is durable and unordered so a late arrival converges without a double-apply; two same-root Updates naming one predecessor leave a visible `contested` fork. **Born `@wip`, every station** — none of slice 1's coordinator surface exists yet. Contract: `genesis/docs/superpowers/specs/2026-09-06-accountable-correction-contract.md`. Env: `README-accountable-correction.md`. |
| `push-delivers-within-budget` | `app-delivery-refuses-fast.feature` (Act I, household-owned) — a deploy that meets a doorway not ready for a write is told so in seconds and waits no longer than it was told: the fleet write-readiness probe (`scripts/ci/fleet-write-readiness.sh`) names a shedding doorway by its origin and face while the other stays ready; a real conductor-restart window is reported by name and closes on its own; a shorter shed is waited out by one deploy, a longer one stops at its deadline naming the face and leaves the previous head. Faces are one vocabulary shared by the probe and the stations: `scripts/ci/lib/readiness-faces.json`. Habit: `genesis/orchestrator/.epr-meta/push-delivers-within-budget.habit.md`. |
| `addresses-are-declared-profiles` | Every address names its profile (codec, hash, layout) and every signed envelope names its scheme; a candidate under an unknown policy epoch or signature scheme is HELD with the unknown named, never accepted or silently dropped. Re-genesis 1 (2026-11-05). Carries `resiliency-saga/12-custody-admission-is-scoped.feature` (R2), `resilience/holding-lifecycle-respects-consent.feature` (R4) and the P2 scenarios in `devflow/steward-space-crossing-integrity.feature`, all `@wip`: stories only this sprint. Habit: `elohim/eprfs/.epr-meta/addresses-are-declared-profiles.habit.md`. |

Add new concerns here as they are introduced. Concern names must be lowercase kebab-case (e.g.
`@concern:my-new-concern`), and must appear in the table above before the feature file is merged.

### The resiliency-saga (sourced from `features/dataplane/resiliency-saga/`)

Twelve chapters follow a device from its first connection through the resilience card,
queue recovery and the scope rules for accepting custody. Unlike the
deterministic-floor concerns above, these scenarios live IN this directory (a governed
subdirectory, `features/dataplane/resiliency-saga/`, with its own `.epr-meta`), not in
`features/resilience/`. See `resiliency-saga/README.md` for the full narrative and the
chapter/concern/proof-signal table.

| file | concern |
|---|---|
| `resiliency-saga/01-device-awakens.feature` | `saga-01-device-awakens` |
| `resiliency-saga/02-household-forms.feature` | `saga-02-household-forms` |
| `resiliency-saga/03-eprfs-upload.feature` | `saga-03-eprfs-upload` |
| `resiliency-saga/04-doorway-serves.feature` | `saga-04-doorway-serves` |
| `resiliency-saga/05-co-steward-agreement.feature` | `saga-05-co-steward-agreement` |
| `resiliency-saga/06-heads-converge.feature` | `saga-06-heads-converge` |
| `resiliency-saga/07-custody-witnessed.feature` | `saga-07-custody-witnessed` |
| `resiliency-saga/08-capacity-reported.feature` | `saga-08-capacity-reported` |
| `resiliency-saga/09-projectors-carry.feature` | `saga-09-projectors-carry` |
| `resiliency-saga/10-card-tells-truth.feature` | `saga-10-card-tells-truth` |
| `resiliency-saga/11-pull-queue-retires.feature` | `saga-11-pull-queue-retires` |
| `resiliency-saga/12-custody-admission-is-scoped.feature` | `addresses-are-declared-profiles` (`@wip`) |

### Deterministic-floor concerns (sourced from `features/resilience/`)

The three concerns `blob-durability`, `keyspace-coverage`, and `reconcile-inventory` are the
**deterministic floor** of the dataplane validation suite. Their scenarios live in
`genesis/a2o/features/resilience/` (not this directory) but are tagged `@concern:<name> @dataplane`
so the `byConcern` aggregator surfaces them in the same matrix alongside the live concerns above.
This means the per-concern sprint report and the agentic-developer loop measure the resilience layer
**without re-authoring** any scenarios — tagging is the only bridge needed.

Files and their concern assignments:

| file | concern |
|---|---|
| `resilience/app-blob-heal-on-read.feature` | `blob-durability` |
| `resilience/chaos-peer-churn.feature` | `blob-durability` |
| `resilience/governed-distribution.feature` | `blob-durability` |
| `resilience/grandma-photos-survive-node-loss.feature` | `blob-durability` |
| `resilience/household-diversity-dataplane.feature` | `blob-durability` |
| `resilience/observable-distribution.feature` | `blob-durability` |
| `resilience/resilience-dimensions.feature` | `blob-durability` |
| `resilience/salvage-placement.feature` | `blob-durability` |
| `resilience/operational-weave.feature` | `keyspace-coverage` |
| `resilience/commitment-backed-card-lighting.feature` | `reconcile-inventory` |
| `resilience/household-reciprocity.feature` | `reconcile-inventory` |
| `resilience/substrate-reconciliation.feature` | `reconcile-inventory` |
| `resilience/conductor-memory-soak.feature` | (untagged — conductor OOM, not a dataplane concern) |

## Tagging conventions

```gherkin
@e2e @dataplane @concern:content-sync
Feature: Content sync convergence
  ...

  @requires:alpha-cluster-6peer
  Scenario: Two household nodes converge on an Automerge document within 5 s
    ...
```

Required tags per scenario:

| tag | required | notes |
|---|---|---|
| `@e2e` | yes | marks the scenario as executable by the a2o runner |
| `@dataplane` | yes | routes it into dataplane-specific CI gates |
| `@concern:<name>` | yes | exactly one; drives the `byConcern` rollup |
| `@requires:<cap>` | when needed | substrate scope gate (see `a2o/CLAUDE.md`) |

## Adding a new suite

1. Pick or extend a concern name from the table above (or add a new row).
2. Create `features/dataplane/<concern-slug>.feature` (or add scenarios to an existing one).
3. Tag every `Scenario:` with `@e2e @dataplane @concern:<name>`.
4. Add `@requires:<cap>` on any scenario that needs a cluster capability (e.g. `@requires:alpha-cluster-6peer`).
5. Write step definitions under `steps/dataplane/<concern-slug>.steps.ts` (or extend existing).
6. Run `pnpm test:unit` to verify your scenario appears in the `byConcern` rollup of a synthetic report.
7. Run `pnpm scan:coverage` to confirm coverage mapping is sane.

## Sprint-report output

When any dataplane scenario runs, the sprint report includes:

```markdown
## Dataplane validation by concern

| concern       | status | passed | failed | pending |
|---|---|---|---|---|
| content-sync  | ❌     | 3      | 1      | 0       |
| peer-mesh     | ✅     | 2      | 0      | 0       |

### ❌ `content-sync`
- ✅ Content sync delivers to peer — `features/dataplane/content-sync.feature`
- ❌ Content sync fails under partition — `features/dataplane/content-sync.feature`
...
```

The JSON counterpart lives at `summary.byConcern` in `reports/sprint-report.json`.

## Status glyphs

| glyph | meaning |
|---|---|
| ✅ | all scenarios in this concern passed |
| ❌ | at least one scenario failed |
| ◌ | at least one pass, no failures and at least one pending, undefined or skipped scenario |
| ⊘ | no scenario passed or failed |

## CI wiring

The `Dataplane Validation` stage in `elohim/holochain/Jenkinsfile` runs after `Deploy Edge Node - Alpha` on `dev` pushes (and on `feat-*`/`claude/*` branches that touch `doorway/**`, `elohim/elohim-storage/**`, or `elohim/holochain/edgenode/**`). The bash body lives in `scripts/ci/run-dataplane-validation.sh` (CPS size-limit discipline: no inline heredoc in the Jenkinsfile).

The stage is **advisory**: `catchError(buildResult:'SUCCESS', stageResult:'UNSTABLE')`. A red concern surfaces as UNSTABLE — visible in the Jenkins stage view — without blocking the orchestrator's downstream cascade (seeding, genesis). Once every concern passes on `dev`, flip the `catchError` to `buildResult:'FAILURE'` to harden it to a gate.

Artifacts archived per build:
- `genesis/a2o/reports/sprint-report-dataplane.json` — machine-readable; consumed by the agentic-developer loop
- `genesis/a2o/reports/sprint-report-dataplane.md` — human-readable stage-view summary
- `genesis/a2o/reports/cucumber-report-dataplane.json` — raw cucumber output (scenario-level detail)

The cucumber run uses `--format json:reports/cucumber-report-dataplane.json` (alongside config defaults), keeping this run's output distinct from the main `cucumber-report.json`.

## Agentic-developer loop consumption

The loop reads `sprint-report-dataplane.json` → `summary.byConcern{}` as its **per-concern measure surface**.

```json
{
  "summary": {
    "byConcern": {
      "blob-replication":       { "passed": 0, "failed": 2, "pending": 0, "scenarios": [...] },
      "epr-projection-fallback":{ "passed": 0, "failed": 1, "pending": 0, "scenarios": [...] },
      "content-sync":           { "passed": 3, "failed": 0, "pending": 0, "scenarios": [...] },
      "peer-mesh":              { "passed": 2, "failed": 0, "pending": 0, "scenarios": [...] }
    }
  }
}
```

Semantics for the loop:
- A concern with `failed > 0` (❌) is a **named candidate** for the next fix iteration.
- A concern flipping ❌ → ✅ (`failed == 0`, `pending == 0`, `passed > 0`) across two consecutive builds is **measurable forward progress** — equivalent to a ci-findings ledger entry resolving.
- A concern with `passed == 0` and `failed == 0` (⊘) has no verdict. Check pending, undefined and skipped scenarios. The substrate scope gate (`@requires:<cap>`) may have skipped them when the capability is unavailable.

No new ledger is needed. The `byConcern` block IS the measure surface — it is the dataplane analog of the `ci-findings.jsonl` fingerprint table, but concern-scoped rather than error-fingerprint-scoped.
