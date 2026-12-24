# The resiliency-saga

Twelve chapters follow one household's content from Matthew's first device to the
resilience card that two doorways show. Each chapter has a feature file. To check a
result, open the feature beside this guide. Take the name after `@concern:` and
look it up in `summary.byConcern` in the edge build's
`genesis/a2o/reports/sprint-report-dataplane.json`. Check the matching
Cucumber steps in the same build. The [edge pipeline](../../../../../elohim/holochain/Jenkinsfile)
archives both reports when available. A build can leave Dataplane Validation to
another run. If the steps were skipped, that build gives you no verdict.

**Check what changed for the household.** In [chapter 2](02-household-forms.feature),
a counter tells you the sweep ran. The member records tell you whether the household
formed. In [chapter 9](09-projectors-carry.feature), a commitment count alone
cannot tell you how much storage anyone pledged.

## The narrative

matthew boots a device. He uploads `elohim-host-landing` into his eprfs, and his
device hosts a doorway so a browser can reach it. That's not durable on its own — one
device is one point of failure — so adam co-stewards the content through a
Mishpat-notarized rea-agreement: a `Commitment` naming him a replicating steward,
projected into elohim-storage's `rea_commitments` table. Once that agreement is
notarized, the blobs sync until every peer serving the content converges on ONE head,
not merely "a" head each. Custody of a shard is not real until it is *witnessed* — a
peer must observe and classify who currently holds it, not merely intend to. Each
custodian reports its free and stewarded capacity so the mesh's aggregate posture is
visible, not assumed. Doorway-operator agreements are struck in kind — the
in-scope-of grant that lets a doorway project an EPR at all. Projector caches (the
things reading from a materialized view rather than the live DHT) must carry the same
head the mesh already converged on, or a "cached" resilience card is lying by
omission. And finally: the resilience card rendered on `elohim.host` and on alpha
must tell the SAME truth — two doorways, one truth, or the card is worthless as a
felt-safety signal.

A chapter is not always one node. When a sprint discovers that a chapter is really a
pipeline of nodes — or that an unnamed node sits between two chapters — those nodes
are **minted into the story as stations**, so the next sprint measures them directly
instead of re-deriving them by log archaeology, and so earned progress is visible
rather than hidden behind a single flat red (story-refinement discipline, born
2026-07-26). A station is a capability proof inside a chapter; a green station is
never a green chapter — the chapter's finish line stays exactly where it was.

## Chapter / concern / proof table

The table starts with edge #1264 and includes probes from 2026-07-30 and later
changes where dated. The last recorded chapter 9 pass here came from #1267 on
2026-07-30. It covered the count alone. Look for a later run that checked **both**
fields before calling the current chapter green.

| # | Chapter | Concern tag | Proof signal | Recorded evidence |
|---|---------|-------------|---------------|---------------|
| 1 | The device awakens | `@concern:saga-01-device-awakens` | `GET /health` `conductor.connected=true` + peer healthy | GREEN — stable baseline |
| 2 | The household forms | `@concern:saga-02-household-forms` | On alpha-A, `/db/humans` has `agentPubKey` for Matthew, Jessica and James. Jessica and James also have `householdId=household-dowell`. The separate liveness check looks for `elohim_identity_fill_total{action="skipped_present"} >= 0`. | GREEN on the member records (2026-07-29). The probe found all three keys and household IDs, with `stewardingCollectives=1`. Per-member counts remained gated on the operator's captured-UUID chain migration. |
| 3 | matthew uploads elohim-host-landing into his eprfs | `@concern:saga-03-eprfs-upload` | served head matches declared head + blobHash non-null on alpha-A | GREEN — matthew is the deploy-time author peer |
| 4 | The doorway serves | `@concern:saga-04-doorway-serves` | `GET /` → 200 with the rendered SPA shell | GREEN in steady-state serving — the flap decomposes into two distinct causes (2026-07-30): (1) the raw-GET racing the doorway pod restart, cured 2026-07-29 by the bounded `/health` wait in the step path; (2) a deeper structural cause — every edge deploy restarts the alpha conductors, reopening adam's extended projection catch-up window (hours; a per-space provisioning ceiling, operator-decision documented in `genesis/data/timeline/backlog/self-heal-adam-projection-catchup-exhaustion-full-arc.md`) — during which `elohim.host` correctly serves the SPECIFIED 503 shed contract on `/` (doorway-catching-up-page design). Steady-state serving vs. deploy-window shed: the chapter records green only when validation runs outside that window. The edge pipeline now offers `VALIDATE_ONLY` to measure without restarting the deployment. The backlog entry covers the operator decisions about provisioning limits. |
| 5 | adam co-stewards via a rea-agreement | `@concern:saga-05-co-steward-agreement` | **Decomposed into stations (2026-07-26).** Station A: an active item pin on `/api/v1/pins` references the content **and** `/api/v1/pins/{id}/pull` reports `caughtUp`. Station B: `/api/v1/commitments/facing/rea` carries ≥1 `replicates-commons` row in state `active`. Finish line (unchanged): `GET /api/v1/commitments?action=replicates-commons&state=active` reports ≥1 row within 60s | GREEN — stable across 3+ consecutive builds since 2026-07-29. The cure sprint proved this chapter is a *pipeline* (pin → provide tick → mishpat notarization → bounds-validated announce → graduation → mishpat→rea mirror → rea projection) with eight stacked defects along it; the closing defect — the mishpat→rea mirror never minting a live `active` commitment into `rea_commitments` — is now cured, and stations A and B land green together with the finish line |
| 6 | Blobs sync to one head | `@concern:saga-06-heads-converge` | served head matches declared head locally on alpha-A (2026-08-16 stage split: the whole-node `caughtUp=true` / `elohim_projection_reconcile_converged>=1` / `elohim_projection_heal_outcomes_total{outcome="healed"}>=1` gauges moved to the stage-1 leg — `scripts/ci/fleet-quiesce-gate.sh` gates pre-suite, `scripts/ci/post-deploy-saga-probe.sh` runs the converged/divergent honesty fence); the two doorways agree on the declared head, each serves that head and both conductors hold the same DHT anchor | Local-converged leg GREEN in steady state — races the same deploy-window restart as chapter 4 (`elohim_projection_reconcile_converged` reads 0 within minutes of a restart, then recovers). The cross-node check was RED in the July record, pending B reaching `caughtUp=true` plus one `authorHeadOnce` declare cycle (a `[build:app]` push) — mechanism proven, documented in the same `self-heal-adam-projection-catchup-exhaustion-full-arc.md` backlog entry. The three ghost-witness sweep stations (chain-contention livelock, stale-anchor create collision, wall-clock-budget abandonment) are no longer `@wip` (de-@wip'd 2026-07-29): their counters — `elohim_content_witness_reauthor_failed_total` (labeled `class="chain_head_moved"` / `class="already_exists"`) and `elohim_content_witness_sweep_abandoned_total` — are wired in `elohim-storage/src/metrics.rs` and incremented at the wire sites in `p2p/projection_reconcile.rs::witness_ghost_anchors`; all three PASSED at the #1267 dataplane-validation report |
| 7 | Custody is witnessed | `@concern:saga-07-custody-witnessed` | labeled `elohim_custody_class_count{class="stocked"} >= 1` | Data path CURED (2026-07-30): the custody manifest + self-held evidence backfill in elohim-storage's reconcile path (`manifest_backfill_pass`) projects manifests + self-held `shard_locations` for every blob the node verifiably holds, and the genesis seeder (`seed-commitments.ts`) now resolves content's `serverBlobHash` at seed time with a matthew self-custody pair for `elohim-host-landing` in the defaults — live-verified `stocked=1` on alpha-A. Honest classes (`none`/`unknown`/`stocked`) now flow correctly; recorded-green pending the next dataplane-validation run (see Documented residue below for the blobHash/serverBlobHash join-key gotcha this cure depends on) |
| 8 | Capacity is reported | `@concern:saga-08-capacity-reported` | `elohim_custodian_free_bytes > 0` | GREEN for free capacity. [Chapter 8](08-capacity-reported.feature) marked the stewarded-bytes check `@wip` on 2026-08-21. An unsigned gauge can pass `>= 0` without showing that anyone stewards a byte. |
| 9 | Projector caches carry the head | `@concern:saga-09-projectors-carry` | In the same `GET /api/v1/resilience/elohim-host-landing/household` response, check `commitmentBackedReplication.commonsCommitments >= 1` and `commitmentBackedReplication.totalPledgedBytes >= 1`. | **Both fields together await verification here.** The count passed on at least three consecutive builds from 2026-07-29 through #1267 (2026-07-30). See [Documented residue](#documented-residue) for why the check changed. |
| 10 | The card tells the truth | `@concern:saga-10-card-tells-truth` | same non-zero `stewardingCollectives` on both alpha-A and elohim.host; `@wip`/`@browser-only` rendered-card companion | GREEN — both `elohim.host` and alpha-A serve identical non-zero `stewardingCollectives`, unblocked now that chapters 5 and 9 have landed; the rendered `@wip`/`@browser-only` card-verdict scenario remains a separate, not-yet-executed companion |
| 11 | The pull queue can finish | `@concern:saga-11-pull-queue-retires` | within 60s, the household's own pin (`elohim-host-landing`) reaches `caughtUp=true` via `/api/v1/pins/{id}/pull` (2026-08-16 stage split off whole-node `/p2p/status pull.caughtUp`, now gated pre-suite by `scripts/ci/fleet-quiesce-gate.sh`) + `elohim_acquisition_pins_retired >= 0` (the gauge that keeps a drained queue honest) + both `elohim_acquisition_pin_retirements_total{reason}` directions | Born with the cure (2026-07-31). alpha-A read 73 total / 3 fetched / 70 failed with `caughtUp` false for 12h+: no runtime path ever retired an unsatisfiable pin (the only status-flip caller was the HTTP DELETE route), so `fetched < total` was pinned permanently and the provide loop could never graduate this node to providing. The cure retires such pins so the queue drains, sizes the retry budget from the live peer count so retirement means actually-unsatisfiable, and re-admits on new inventory or a 6h cooldown — retirement is a HOLD, never a delete |
| 12 | Sharing scope decides custody admission | `@concern:addresses-are-declared-profiles` | Private/SelfScope/Intimate work reports zero DHT heads; a Trusted+ election's admission record names its custody admission policy epoch; a candidate under an unknown policy epoch is HELD, naming that epoch | `@wip` — stories only (Re-genesis 1, ruling R2, 2026-11-05); no implementation this sprint. Carries the sprint's concern tag rather than a `saga-12-*` tag, so the habit's tag lane reads it |

## RED-FIRST is correct

A red chapter tells us what to fix. Keep the assertion and look for the change
from red to green across two consecutive Dataplane Validation builds. Chapters 5,
9 and 10 did that under their July 2026 checks. At that point the queue still
included chapter 6's cross-node check and chapter 7's recorded result. See
[the dataplane guide](../README.md) for how the loop uses those results.

## Measurement-timing fix for the gauge-backed chapters (2026-07-26)

Chapters 2, 7, and 8 read `elohim_`-prefixed gauges that elohim-storage populates
from a periodic background sweep (~5-minute cadence for identity-fill and
custodian-capacity; custody-class is request-triggered — see cause 4 and the
chapter-7 feature header), not on every scrape. Their chronic "pending-env /
metric not reachable" status had FOUR compounding causes,
the third being the sweep-cadence race originally suspected:

1. **Env-wiring gap**: `resolveStorageUrl('alpha-A')` (`src/framework/dataplane/surfaces.ts`)
   read only `E2E_STORAGE_ALPHA`, which the Dataplane Validation stage never sets
   (it sets `E2E_STORAGE_URL`, the generic name several other step files already
   read for the same alpha-A/matthew target) — every alpha-A gauge assertion
   returned "storage metrics URL not set" before ever reaching a probe. Fixed by a
   fallback: `E2E_STORAGE_ALPHA ?? E2E_STORAGE_URL`.
2. **Routing bug**: the bare `Then metric "..." on peer "..."` step
   (`steps/dataplane.steps.ts`) routed only `p2p_`/`reconcile_`/`dedup_`-prefixed
   names to the direct storage URL — `elohim_`-prefixed names (chapter 2's bare
   scenario, both of chapter 8's) fell through to the DOORWAY's port-8080
   `/metrics`, which never carries them. Fixed by adding `elohim_` to that prefix
   check (the labeled-metric step in `steps/dataplane/resiliency-saga.steps.ts`
   already had it right).
3. **Sweep-cadence race**: once reachable, a single probe ~2 minutes post-restart
   can still race the sweep's own cadence. Fixed with `pollForGauge()`
   (`src/framework/dataplane/surfaces.ts`): 30s intervals, up to 6 minutes, shared
   by both the bare and labeled metric steps. A populated gauge resolves on the
   FIRST attempt (zero added cost); a genuinely-still-unswept gauge polls the full
   budget before declaring pending — never a hard failure.

4. **Activity-vs-truth trap** (found 2026-07-29, chapter 2): the original chapter-2
   proof signals were *activity-shaped* and structurally unable to stay green after
   the cure succeeded — `elohim_identity_fill_discovered_cids` is a per-sweep
   overwrite `IntGauge` (zeroed by every restart until a tick lands) and
   `elohim_identity_fill_total{action="created"}` reads 0 forever once every member row
   exists (the already-present short-circuit). A fully cured pod was
   indistinguishable from a never-run one, so the cure's success *regressed* the
   gauge. Fixed by re-aiming the finish line at the durable state the sweep
   produces (`/db/humans` row fields) and checking separately
   that the `action="skipped_present"` series exists. A value of zero counts
   because the sweep emits the series even when it finds no pairs this boot.
   A missing series leaves the sweep unconfirmed. The general rule is to
   check the resulting state at the finish line. Activity metrics show that the
   machinery ran. (Chapter 7's request-triggered
   custody-class gauge, fixed the same day, is the sibling instance: an
   emit-on-request gauge asserted as though a background sweep populated it.)

The two steps already used `resolveStorageUrl` and `retry()`. We extended
them to poll for a bounded time. That kept the fix in two files. The harness
needs no second pass and we need no new failure feature files.

When we checked, only chapters 2, 7 and 8 called these steps. No other
`@dataplane` feature used either one. Cucumber’s per-step `{ timeout }`
override works here just as it does for the 60-75s polls in chapter 5.

## Reuse over reinvention

Every chapter reuses an existing step definition wherever one already fits:
`steps/dataplane.steps.ts` for `/health`, `/metrics`, `/db/content`, and served-head
comparisons; `steps/resilience.steps.ts` for the `/api/v1/resilience/*` household
snapshot (`When I read "<path>"` + `Then the response field "a.b" is at least <n>`
supports dotted paths). New glue lives only where no existing primitive fit: a
label-aware Prometheus step (chapters 2, 7), a commitment-count poll (chapter 5), a
raw-body HTML check (chapter 4), and a cross-doorway truth compare + `runLook` card
verdict (chapter 10) — all in `steps/dataplane/resiliency-saga.steps.ts`.

## Documented residue

At #1267 on 2026-07-30, chapter 5's mirror had brought `commonsCommitments` from
0 to 1 in `ResilienceSnapshotView`. A content commitment counted once and pledged
zero bytes (`replication_commitment.rs:182-194` at that point). No producer could
yet record an explicit capacity pledge, so that run checked only the count.

A capacity-tier pledge producer landed 2026-07-31 (commit 6103694f9). The
authenticated `POST /api/v1/commitments/capacity` route reuses the existing
Mishpat Commitment entry/coordinator/signal to author a `replicates-dwelling` /
commons-`capacity` commitment, mirrored per commitment into `rea_commitments`,
where the replication fold (`elohim-facings/src/folds/replication_commitment.rs`)
reads it into `commons_bytes`. The same landing also gave `distribute_shards`
self-placement a conductor-anchored deterministic custody-blob commitment
producer. Chapter 9 now asks for two kinds of evidence from one snapshot. The
count shows at least one commons commitment. The [replication fold](../../../../../elohim/elohim-facings/src/folds/replication_commitment.rs)
adds up pledged bytes across dwelling, collective and commons commitments.
One commons capacity pledge can satisfy both checks. The two numbers alone
cannot identify the steward or prove a separate promise to host the content.

Content rows carry TWO hashes — a client `blobHash` and a `serverBlobHash` — and the
blob store plus the custody fold (chapter 7's data path) both key by the SERVER hash.
A pledge or seed record classified by the client hash never joins the custody fold; it
silently reads as `none`/`unknown` forever, which cost hours to diagnose during the
chapter-7 cure. The canonical join key is `serverBlobHash` until the CID-first
migration lands — new code touching custody, seeding, or blob-hash comparisons should
resolve `serverBlobHash` explicitly rather than assume the client hash is fold-joinable.

When we worked on chapter 5, a demand-autopin could exhaust its retry
budget and stay `active` forever. Alpha’s phantom `e2e-*` pins showed the
cost. Each took one of `MAX_ACTIVE_PIN_ROWS`. Both 60s reconcile loops
scanned it on every tick, and `pull.caughtUp` stayed false.

Chapter 5 left the choice among a TTL, an auditable `abandoned` state
and excluding ephemeral IDs at the source open. Chapter 11 describes the later decision.
An unsatisfiable pin can leave the active queue. The operator can see the
retirement count and the row survives so the peer can try again. The live
check covers one landing-page pin and the counters. The household exercise
is where we test what happens to an unsatisfiable pin.
