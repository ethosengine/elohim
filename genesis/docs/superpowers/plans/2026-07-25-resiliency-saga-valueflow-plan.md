---
title: "Resiliency Saga — executable eprfs valueflow driving the epic to live completion"
id: resiliency-saga-valueflow
tier: plan
serves: [dataplane-convergence, planning-converges]
relatedNodeIds:
  - genesis/a2o/features/dataplane/resiliency-saga/06-heads-converge.feature
  - genesis/a2o/features/dataplane/resiliency-saga/10-card-tells-truth.feature
  - genesis/a2o/features/dataplane/resiliency-saga/02-household-forms.feature
  - genesis/a2o/features/dataplane/resiliency-saga/07-custody-witnessed.feature
  - genesis/a2o/features/dataplane/resiliency-saga/09-projectors-carry.feature
  - genesis/a2o/features/dataplane/resiliency-saga/12-custody-admission-is-scoped.feature
status: landed
verified_by: "T1-T6 commits (839a2f9b8 b20a739f1 9b97db750 6eaaf4046 89eb92c64 a581fee74 35abe6f38) all in dev; saga-status.py --full EXIT=0 reads 11/11 chapters fulfilled (Produce events 2026-07-25..2026-08-22, no Dismiss); independent re-read of the newest household run exercising saga-01..saga-11: every chapter passed>0, failed=0, pending=0 at b407cad7f (in dev) via genesis/a2o/scripts/receipt-check.py EXIT=0 2026-09-24 genesis/a2o/reports/sprint-report-household-20260905T020013Z-b407cad7.json"
triage_note: "was: Executed (CLAIMED — verify via CI dataplane runs + jenkins-sync)"
triaged: 2026-09-24
created: 2026-07-25
maintainers: Matthew Dowell + Claude Fable 5
sprint: verify-track
requires_env: []
topic: [resiliency-saga, valueflow, epr-flow, fulfill, a2o, dataplane, custody, commitment, capacity, identity-fill, frontier]
cites:
  - "epr-rea-valueflow-fabric | EPR-REA ValueFlow Fabric | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "sealed-contract-edges-governor-frontier | Sealed Contract Edges | sha256:ace1788fa44a293f | path: genesis/docs/superpowers/specs/2026-07-21-sealed-contract-edges-governor-frontier-design.md"
  - "epr-durability-replication-arc-plan | EPR Content Durability Arc | sha256:f263ed845af2f916 | path: genesis/docs/superpowers/plans/2026-06-10-epr-durability-replication-arc-plan.md"
  - "resiliency-card-p2p-weave-sprint-plan | Resiliency-card + P2P-sync + Operational-Weave sprint | sha256:834716e333f5b01f | path: genesis/docs/superpowers/plans/2026-06-21-resiliency-card-p2p-weave-sprint-plan.md"
  - "resilience-card-lighting-plan | Resilience card lighting | sha256:be6dfb65e5e8a433 | path: genesis/docs/superpowers/plans/2026-06-19-resilience-card-lighting-plan.md"
  - "experience-story-epr-design | Experience-Story EPRs | sha256:6a82cd4508e28a39 | path: genesis/docs/content/elohim-protocol/architecture/2026-04-18-experience-story-epr-design.md"
---

# Resiliency Saga — executable eprfs valueflow driving the epic to live completion

## Why

Every session restarted the resiliency story from symptoms (card zeros) because the story existed only as scattered epics and memories. A month of dataplane work missed that the story's Chapter 2 — household formation — had never executed once: the ceremony exited 1 on every genesis build (founder unbindable: doorway auth minted a UUID Human; james absent from a roster read from a file that never existed), so the imagodei DHT holds zero household memberships and every downstream identity join is honestly empty. Meanwhile the live commitment producer notarized replicates-* commitments every 60s into `mishpat_commitments` while every resilience reader queried `rea_commitments` — commitments were written the whole time, structurally invisible.

This plan (a) finished the custody production chain, and (b) converted the epic's narrative into a second recipe in the eprfs valueflow fabric: ten a2o chapter features as `scenario`-stage artifacts (each minting an Active `a2o:scenario-green` Commitment), with CI dataplane verdicts flowing back as REA fulfillment events via the new `epr flow fulfill` — the fabric spec's §5 joint-5 emitter that had never landed. Each session now reads a computed frontier (`SAGA resiliency: N/10 green · frontier: chNN …`) instead of re-deriving the story.

## The saga (stage table)

matthew boots a device → household forms → matthew uploads elohim-host-landing into his eprfs → hosts a doorway → adam co-stewards (rea-agreement, Mishpat-notarized) → their blobs sync to one head → custody witnessed honestly → each node reports capacity → in-kind doorway-operator agreements, projector caches carry the head → the resilience card tells the truth on elohim.host and alpha.elohim.host. (Anycast deferred.)

Canonical home: `genesis/a2o/features/dataplane/resiliency-saga/` (README carries the narrative + chapter/proof table; concerns `saga-01…saga-10` in the dataplane taxonomy). Recipe: `resiliency-saga` in `.claude/epr-meta/recipes.yaml`. Frontier reader: `.claude/scripts/saga-status.py` (session-start line) + `genesis/scripts/jenkins-sync.sh` (fetch report → project → fulfill; agent-side, since `.eprfs/` is per-checkout derived state — renamed/relocated 2026-07-25: the Jenkins-facing fetch is the bridge-shaped sliver, housed with the manual pipeline orchestration that all deletes together at rakia graduation).

## Implementation record (2026-07-25)

The original six tasks were marked complete. The commits below record that work. The later household check covered chapters 01 through 11.

- T1 — Review + commit in-flight cures: ceremony founder election + deployments.json roster (839a2f9b8), doorway human_id preference (b20a739f1), capacity reporter + identity-fill darkness observability (9b97db750)
- T2 — mishpat→rea replication mirror (cid=entry_hash; Revoke cancels), `replication_commitment` fold in elohim-facings (provider_role tiering, never the humans.household_id join), three T15 stubs replaced, `load_custodian_relation` state filter (6eaaf4046)
- T3 — `custody_facing` observation loader feeding the ae7c695b8 typed folds: evidence from `shard_locations.status`, commitment standing from active custody-blob rows, shard→blob via manifests; binding honesty rules (failure→unknown-preserving-evidence; StockedWarm only by recorded pledge; PeerAsserted never reaches Stocked); `elohim_custody_class_count{class}` gauges (6eaaf4046)
- T4 — ten chapter features + label-aware Prometheus + runLook glue; born-red chapters 2/5/7/9/10 are the loop's work queue (89eb92c64)
- T5 — `resiliency-saga` recipe + `epr flow fulfill` (Produce on all-green, Dismiss on regression, generatedAt-idempotent, discharged-set skip) (a581fee74)
- T6 — `saga-status.py` frontier reader (green/emit-due/regressed/red/pending-env/unprojected; <0.1s), session-start SAGA line, `jenkins-sync.sh` actuator (born `.claude/scripts/saga-sync.sh`, relocated same day), 8 backlog items for deliberate v1 exclusions (35abe6f38)

## Original verification ladder (July 2026)

1. Next genesis build: `Seed Household Formation` exits 0/2 with affirmed ≥ 1 (was: FATAL exit 1).
2. `elohim_identity_fill_discovered_cids ≥ 1` then `elohim_identity_fill_total{action="created"} > 0` → ch02 flips.
3. `elohim_custodian_free_bytes > 0` per pod → ch08 flips.
4. `rea_commitments` gains mirrored replicates-* rows → ch05; `commitmentBackedReplication.totalPledgedBytes ≥ 1` → ch09.
5. Custody class gauges non-vacuous → ch07.
6. Both doorways report the same non-zero stewarding count → ch10 — the epic's finish line.
After each CI dataplane run: `genesis/scripts/jenkins-sync.sh` (or the delivery-stasis loop on `emit-due`) converts green verdicts into fulfillment events; `saga-status.py` shows the frontier.

## Deliberately out of scope (backlogged)

Recipe-edge enforcement in Rust · `walk <recipe-id>` · `epr flow status` perf (25.1s debug / 2.6s release, measured) · `.epr-meta flows:` slice-2 · regression re-commitment · per-scenario body CIDs in reports · Loki step primitive · committing/sharing flows.jsonl (fabric spec gap #11) · anycast · matthew's captured UUID chain (operator-scope migration) · commons Capacity producer policy · CollectiveStewardMode unblock (coordinator-zome change).

## Can a household rely on the card? (2026-12-26)

The landed status covers the implementation above. The September receipt recorded at
`b407cad7f` covered eleven chapters. The saga now has twelve commitments. A device
without the original receipt cannot independently confirm that run or infer a regression.

Chapter 12 remains work in progress. Its feature names
`@concern:addresses-are-declared-profiles`. The `saga-status.py` reader only recognizes
concerns beginning with `saga-`. Until the reader can match the actual tag to the exact
feature, inspect the report by surface and concern. Leave this discrepancy open.
Neither an absent match nor the earlier eleven passes settles custody admission.

- [ ] **Resiliency** — Reconcile card evidence with the existing saga and its outstanding checks (serves planning-converges)

The three checks below remain product work. Begin with independent observations.
Chapter 02 establishes membership and chapter 07 shows that someone stocked a shard.
Neither identifies the holders of this version.

- [ ] **Card-holders** — Count distinct collectives with witnessed holdings for this version (serves dataplane-convergence)

Reuse chapter 06 for served and declared heads. Chapter 10 compares simultaneous
positive API counts. Two stale counts can agree. Match the observations to the same
head, time window and authorized scope before trusting that agreement.

- [ ] **Card-reconcile** — Compare both counts with observed custody at the current head (serves dataplane-convergence)

Chapter 09 checks commitments and pledged bytes. The chapter 10 browser step checks
HTTP errors and screenshot existence. Neither reads the displayed count. Reuse the
snapshot component tests in `app/elohim-library/projects/elohim-service/src/resilience/`
and the unmeasured case in `genesis/a2o/features/resilience/grandma-photos-survive-node-loss.feature`.
Compare each display with its authorized response, including cases where viewers
legitimately see different information.

- [ ] **Card-rendered** — Check what each authorized viewer sees against the corresponding snapshot (serves dataplane-convergence)

The producer work in `resilience-unmeasured-vs-zero-honest-denominators` stays open.
Capacity, seed lifecycle and pledges remain with their source flows. A household
must still demonstrate recovery with relationships and contributions intact.
