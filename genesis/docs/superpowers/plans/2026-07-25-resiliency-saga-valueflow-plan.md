---
title: "Resiliency Saga — July implementation and open card checks"
id: resiliency-saga-valueflow
tier: plan
serves: [dataplane-convergence, planning-converges]
planningReview: genesis/docs/superpowers/sprints/2026-12-29-resiliency-planning-review.json
relatedNodeIds:
  - genesis/a2o/features/dataplane/resiliency-saga/06-heads-converge.feature
  - genesis/a2o/features/dataplane/resiliency-saga/10-card-tells-truth.feature
  - genesis/a2o/features/dataplane/resiliency-saga/02-household-forms.feature
  - genesis/a2o/features/dataplane/resiliency-saga/07-custody-witnessed.feature
  - genesis/a2o/features/dataplane/resiliency-saga/09-projectors-carry.feature
  - genesis/a2o/features/dataplane/resiliency-saga/12-custody-admission-is-scoped.feature
status: landed
verified_by: "Landed covers July implementation only. Planning and three card checks remain open. The historical receipt covers 11 of today’s 12 commitments (01–11). T1-T6 commits (839a2f9b8 b20a739f1 9b97db750 6eaaf4046 89eb92c64 a581fee74 35abe6f38) all in dev; saga-status.py --full EXIT=0 reads 11/11 chapters fulfilled (Produce events 2026-07-25..2026-08-22, no Dismiss); independent re-read of the newest household run exercising saga-01..saga-11: every chapter passed>0, failed=0, pending=0 at b407cad7f (in dev) via genesis/a2o/scripts/receipt-check.py EXIT=0 2026-09-24 genesis/a2o/reports/sprint-report-household-20260905T020013Z-b407cad7.json"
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
  - "epr-durability-replication-arc-plan | EPR Content Durability Arc | sha256:6e743344565b56e3 | path: genesis/docs/superpowers/plans/2026-06-10-epr-durability-replication-arc-plan.md"
  - "resiliency-card-p2p-weave-sprint-plan | Resiliency-card + P2P-sync + Operational-Weave sprint | sha256:834716e333f5b01f | path: genesis/docs/superpowers/plans/2026-06-21-resiliency-card-p2p-weave-sprint-plan.md"
  - "resilience-card-lighting-plan | Resilience card lighting | sha256:be6dfb65e5e8a433 | path: genesis/docs/superpowers/plans/2026-06-19-resilience-card-lighting-plan.md"
  - "experience-story-epr-design | Experience-Story EPRs | sha256:6b660b176456f6ec | path: genesis/docs/content/elohim-protocol/architecture/2026-04-18-experience-story-epr-design.md"
---

# Resiliency Saga — July implementation and open card checks

**Next planning action, evidence through December 29, 2026.** Start at
`planning-converges/Resiliency` below. Trace the twelve commitments and
three open card checks in both directions. Check Chapter 12 by its exact
feature and concern before counting a report. The July implementation
covered ten chapters and the September receipt covered eleven.
Planning review cannot close the product checks.

## Why

Every session restarted the resiliency story from symptoms (card zeros) because the story existed only as scattered epics and memories. A month of dataplane work missed that the story's Chapter 2 — household formation — had never executed once: the ceremony exited 1 on every genesis build (founder unbindable: doorway auth minted a UUID Human; james absent from a roster read from a file that never existed), so in July 2026 the imagodei DHT held zero household memberships and every downstream identity join was empty. Meanwhile the live commitment producer notarized replicates-* commitments every 60s into `mishpat_commitments` while every resilience reader queried `rea_commitments` — commitments were written the whole time, structurally invisible.

On July 25 the authors reported that they had finished the custody production
chain. T2 and T3 connected the replication mirror and custody observations to
the readers. The claim was too broad for chapter 09. Content commitments
pledged zero bytes by design. The [capacity producer record](../../../data/timeline/backlog/capacity-tier-pledge-producer.md)
dates the gap to July 29–30 and records the explicit capacity pledge on July 31.
Only then did chapter 09 again require positive pledged bytes alongside a
commons commitment. The commons producer policy remains a separate decision.

The plan also converted the narrative into a second recipe in the eprfs
valueflow fabric. Ten a2o chapter features became `scenario` artifacts. Each
minted an Active `a2o:scenario-green` Commitment. The new `epr flow fulfill`
returned CI dataplane verdicts as REA fulfillment events (fabric spec §5,
joint 5). Sessions could read the computed frontier
(`SAGA resiliency: N/10 green · frontier: chNN …`).

## The saga (stage table)

matthew boots a device → household forms → matthew uploads elohim-host-landing into his eprfs → hosts a doorway → adam co-stewards (rea-agreement, Mishpat-notarized) → their blobs sync to one head → custody witnessed honestly → each node reports capacity → in-kind doorway-operator agreements, projector caches carry the head → the resilience card tells the truth on elohim.host and alpha.elohim.host. (Anycast deferred.)

The [chapter directory](../../../a2o/features/dataplane/resiliency-saga/) holds
the narrative and proof table. The July concerns ran from `saga-01` through
`saga-10`. See the `resiliency-saga` recipe in `.claude/epr-meta/recipes.yaml`
and the session headline in `.claude/scripts/saga-status.py`.

In July the agent fetched a Jenkins report and ran projection and fulfillment
locally because each checkout held its own derived flow records. Linked worktrees
now read the main checkout’s log. The July plan calls for retiring
`genesis/scripts/jenkins-sync.sh` with the manual pipeline orchestration at
rakia graduation, when the runner witnesses the verdict at execution and the
fetch is unnecessary. The script remains in place. Importing a report cannot
give it the authority of that witness.

## Implementation record (2026-07-25)

The original six tasks were marked complete. The commits below record that work. The later household check covered chapters 01 through 11.

- T1 — Review + commit in-flight cures: ceremony founder election + deployments.json roster (839a2f9b8), doorway human_id preference (b20a739f1), capacity reporter + identity-fill darkness observability (9b97db750)
- T2 — mishpat→rea replication mirror (cid=entry_hash; Revoke cancels), `replication_commitment` fold in elohim-facings (provider_role tiering, never the humans.household_id join), three T15 stubs replaced, `load_custodian_relation` state filter (6eaaf4046)
- T3 — `custody_facing` observation loader feeding the ae7c695b8 typed folds: evidence from `shard_locations.status`, commitment standing from active custody-blob rows, shard→blob via manifests; binding honesty rules (failure→unknown-preserving-evidence; StockedWarm only by recorded pledge; PeerAsserted never reaches Stocked); `elohim_custody_class_count{class}` gauges (6eaaf4046)
- T4 — ten chapter features + label-aware Prometheus + runLook glue; born-red chapters 2/5/7/9/10 were the original work queue (89eb92c64)
- T5 — `resiliency-saga` recipe + `epr flow fulfill` (Produce on all-green, Dismiss on regression, generatedAt-idempotent, discharged-set skip) (a581fee74)
- T6 — `saga-status.py` frontier reader (green/emit-due/regressed/red/pending-env/unprojected; <0.1s), session-start SAGA line, `jenkins-sync.sh` actuator (born `.claude/scripts/saga-sync.sh`, relocated same day), eight backlog records (35abe6f38)

## July 2026 verification ladder (historical only)

Use the card checks below for current closure.

1. Next genesis build: `Seed Household Formation` exits 0/2 with affirmed ≥ 1 (was: FATAL exit 1).
2. `elohim_identity_fill_discovered_cids ≥ 1` then `elohim_identity_fill_total{action="created"} > 0` → ch02 flips.
3. `elohim_custodian_free_bytes > 0` per pod → ch08 flips.
4. `rea_commitments` gains mirrored replicates-* rows → ch05; `commitmentBackedReplication.totalPledgedBytes ≥ 1` → ch09.
5. Custody class gauges non-vacuous → ch07.
6. Both doorways report the same non-zero stewarding count → ch10. Card-reconcile supersedes this historical endpoint because equal stale counts can pass it.

**Historical procedure after each CI dataplane run.** In July the agent used
`genesis/scripts/jenkins-sync.sh` or the delivery-stasis loop on `emit-due`.
For each feature, an all-green result produced a fulfillment. A regression
after fulfillment produced a dismissal. The report’s `generatedAt` made
replay idempotent, and the emitter skipped already discharged commitments.
`saga-status.py` showed the frontier. A chapter verdict cannot discharge a
separate card check or prove an unmatched chapter.

## July exclusions and their recorded homes

Recipe-edge enforcement in Rust · `walk <recipe-id>` · `epr flow status` perf (25.1s debug / 2.6s release, measured) · `.epr-meta flows:` slice-2 · regression re-commitment · per-scenario body CIDs in reports · Loki step primitive · committing/sharing flows.jsonl (fabric spec gap #11) · anycast · matthew's captured UUID chain (operator-scope migration) · commons Capacity producer policy · CollectiveStewardMode unblock (coordinator-zome change).

**Eight T6 records and twelve exclusions (checked 2026-12-29).** The file list
from `brit show --name-only 35abe6f38` identifies eight deliveries under
`genesis/data/timeline/backlog/`. Six match the exclusions above. The other
two record stale sealed edges (`eprfs-stale-edge-backlog`) and TS/JS bindings
for flow records (`eprfs-flow-bindings-slice2`). The commit delivered the
records. Each underlying ask needs its own evidence.

- The six matches are `eprfs-recipe-edge-enforcement`, `eprfs-walk-recipe-id`, `eprfs-status-perf`, `eprfs-regression-recommitment`, `a2o-report-body-cids`, `a2o-loki-step-primitive`.
- Anycast is in `doorway-utility-plane-and-borrowed-infra-exit-doctrine`.
- `capacity-tier-pledge-producer` records a pledge producer completed on 2026-07-31. This review did not recheck it or establish that it settles the producer policy.
- The `flows:` binding is slice 2 in section 9 of the cited fabric spec. The backlog entry `eprfs-flow-bindings-slice2` asks for language bindings, which is different work.
- The steward mode refusal is specified in `genesis/docs/superpowers/specs/2026-05-28-mutual-storage-replication-dwelling-hub-design.md`. No backlog entry for lifting it was found.
- No backlog entry was found for sharing `flows.jsonl`. The fabric spec has no item numbered 11. The steward decides whether to place or retire the ask.
- [Chapter 02](../../../a2o/features/dataplane/resiliency-saga/02-household-forms.feature) records matthew’s captured UUID chain as an operator-owned migration. Other discovery paths can fill the durable member rows while his self-chain read remains blocked. The sweep must run, but its `skipped_present` count can be zero. Keep the migration outside chapter 02’s pass criteria. No dedicated backlog entry was found. The steward still needs to decide placement or retirement.

## Can a household rely on the card? (2026-12-26)

The landed status covers the implementation above. The September receipt recorded at
`b407cad7f` covered eleven chapters. The saga now has twelve commitments. A device
without the original receipt cannot independently confirm that run or infer a regression.

Chapter 12 remains work in progress. Its feature names
`@concern:addresses-are-declared-profiles`. The `saga-status.py` reader only recognizes
concerns beginning with `saga-`. Until the reader can match the actual tag to the exact
feature, inspect the report by surface and concern. Leave this discrepancy open.
Neither an absent match nor the earlier eleven passes settles custody admission.

The reader finds commitments by feature path. It looks up report verdicts
separately by concern. Chapter 12 can therefore have a commitment and no
matched verdict. Even a green headline can mislead. A prior fulfillment with
no later dismissal stays green when the report verdict is absent. The saga
reader maintainer should check the exact feature and concern together under
`planning-converges/Resiliency`. Another feature can share that concern.

[R2 in §7.4](2026-10-29-native-dev-tooling-over-peers-plan.md) sets the rule.
Private, SelfScope and Intimate create no DHT heads and need no custody quorum.
At Trusted and above the election requires evidence under a versioned policy.
[Row 9](../../../data/timeline/backlog/arch-native-dev-plane-backlog.md#row-9)
records this ruling for the release channel. Its `@concern:artifact-custody`
stories cannot establish [Chapter 12](../../../a2o/features/dataplane/resiliency-saga/12-custody-admission-is-scoped.feature).
The [November 5 sprint](../sprints/2026-11-05-regenesis-1/plan.md) scoped R2 to
stories only and placed the saga scenarios under the address profile concern.
Keep the product proof open. With household peers and the owned substrate,
check the private saves and the admitted election’s policy epoch. A missing
required fetch must leave the election pending and local work readable.
An unknown policy epoch must leave the candidate held. Neither case may
replace the admitted head.

The adjacent meaning comparison uses synthetic collectives. Its two source
passages illustrate the difference between locating the chapter and proving
admission. They carry no votes or acceptance.

- [ ] **Resiliency** — Reconcile card evidence with the existing saga and its outstanding checks (serves planning-converges)

Trace all twelve commitments and the three card checks below to their sources
and evidence. Trace back to find any missing or invented obligations. This
comparison gives no product credit. Give a fresh reader only this plan and
ask them to name the next action and limits of proof. Require independent
technical review. The planning coordinator appoints a separate acceptor who
records acceptance on the Resiliency commitment in EPR. Then run the original authoring
procedure again through the planning shift’s replay step in
[the shift guide](../../../agentic/SHIFT.md#local-planning-pilots). It must
account for every station without a new declaration, edit, claim or evidence.
Keep the chapter 12 lookup discrepancy with this review for the saga reader
maintainer. Test the actual concern and surface together before counting that
chapter. Its unresolved status and the product checks below can survive
planning acceptance. They still prevent a claim of complete live proof.

Product verification can start before planning acceptance under separate
authorization. The frontmatter `requires_env: []` applies only to planning.
Run the card checks in order. Record the revision and observation window
with each result.

- [ ] **Card-holders** — Count distinct collectives with witnessed holdings for this version (serves dataplane-convergence)

On household peers, join witnessed shard locations for the selected version
to membership evidence for every observed holder. Chapter 02 checks a
sample of household members on alpha-A. Resolve any additional holders
independently. If a holder’s collective cannot be established, report the
count as unknown. Chapter 07’s global stocked gauge cannot identify holders.
Show that a peer assertion alone adds nothing, duplicate device keys do not
inflate the count and anchored slug and CID aliases count as one collective. Keep unrelated unanchored households separate.
Include a seeded row with no witnessed custody. It must add no holder.
The current `load_holder_relation` query in `household_resilience.rs` filters
by app and shard without checking location status. Repeating that query
cannot independently establish custody.
If observations are unavailable, keep the count unknown.

- [ ] **Card-reconcile** — Compare both counts with observed custody at the current head (serves dataplane-convergence)

Use the household peers and both live doorways. Use chapter 06 for served and declared heads. Require a positive chapter 10
API count on each doorway. Both counts must agree with each other and
with the independent Card-holders result for
`elohim-host-landing`. Match head, time window and authorized scope.
Demonstrate that two equal stale snapshots fail. Verify the alpha-A
endpoint reaches the intended peer before drawing a fleet conclusion.

- [ ] **Card-rendered** — Check what each authorized viewer sees against the corresponding snapshot (serves dataplane-convergence)

Use the same peers and doorways with an authorized browser session for
each viewer. Trace each displayed value to that viewer’s authorized response on each
doorway. Permit legitimate differences between viewers. Exercise missing
manifests, unknown observations, measured zero and partial protection.
Distinguish live peers from known peers. Chapter 09 checks commitments and
pledged bytes. Chapter 10 compares API counts. Its separate
`@wip @browser-only` scenario checks for HTTP errors and a screenshot
on `elohim.host` alone. The dataplane run excludes that scenario.
None of these checks proves which values a person saw. Reuse the component tests in
`app/elohim-library/projects/elohim-service/src/resilience/` and the unmeasured
case in `genesis/a2o/features/resilience/grandma-photos-survive-node-loss.feature`
as supporting checks. Keep live rendering open until observed.

The producer work in `resilience-unmeasured-vs-zero-honest-denominators` stays open.
Capacity, seed lifecycle and pledges remain with their source flows. A household
must still demonstrate recovery with relationships and contributions intact.
