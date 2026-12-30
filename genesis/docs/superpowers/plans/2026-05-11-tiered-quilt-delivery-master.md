---
title: Tiered Quilt Stewardship — Delivery Master
id: tiered-quilt-delivery-master
status: active
class: protocol-canonical
domain: D5
sprint: verify-track
serves: [blob-durability, consuming-apps-serve-never-control, sprint-lands-each-closure-once, dataplane-convergence, build-earns-reach-by-attestation]
cites:
  - "peer-byteplane-sharding-proof-chain | Traces the evidence behind the shared custody, shard recovery and REA stations. | sha256:2feda88b873f698f | path: genesis/docs/superpowers/plans/2026-09-09-peer-byteplane-sharding-proof-chain.md"
  - "tiered-quilt-stewardship-design | Supplies the eight waves, storage classes and original operator choices. | sha256:14ee4836af492ff1 | path: genesis/docs/content/elohim-protocol/architecture/2026-05-11-tiered-quilt-stewardship-design.md"
  - "quilt-evidence-temperature-composition-design | Qualifies observations by freshness and separates draw latency from custody. | sha256:da9837e3a28a8f72 | path: genesis/docs/superpowers/specs/2026-07-24-quilt-evidence-temperature-composition-design.md"
  - "tiered-quilt-wave-0-substrate-cleanup | The June correction closes Stage A and leaves the event migration. | sha256:6a5dd8fcbc27cd0f | path: genesis/docs/superpowers/plans/2026-05-11-tiered-quilt-wave-0-substrate-cleanup.md"
  - "quilt-policy-schema-substrate-plan | Supplies the landed manifest checks for the floor consumer. | sha256:00b7787a68995ba0 | path: genesis/docs/superpowers/plans/2026-06-04-quilt-policy-schema-substrate-plan.md"
  - "native-dev-tooling-over-peers-plan | Rows 4 to 6 supply artifact identity, custody and witness evidence. | sha256:3ff9cf67f65518c1 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "native-dev-plane-one-derivation-earned-reach-design | D6 corrects the holder model and requires separate exit demonstrations. | sha256:0b02026af76a4c60 | path: genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md"
  - "host-compatibility-foundation-design | Distinguishes a published family from one whose every member is protected. | sha256:2a32d608fe72292c | path: genesis/docs/superpowers/specs/2026-11-10-host-compatibility-foundation-design.md"
  - "artifact-custody-and-reciprocal-compute-plan | Owns the cold restore, steward count and mirror comparison. | sha256:c22f9341b1c36245 | path: genesis/docs/superpowers/plans/2026-12-26-artifact-custody-and-reciprocal-compute-plan.md"
  - "stewarded-pantry-plan | Owns provider consent, withdrawal and the bounded registry canary. | sha256:152f35a3f895c8b0 | path: genesis/docs/superpowers/plans/2026-12-26-stewarded-pantry-plan.md"
  - "ark-supplies-the-build-plan | Checks the complete offline toolchain separately from cache availability. | sha256:5f2d090b370d3eb5 | path: genesis/docs/superpowers/plans/2026-12-22-ark-supplies-the-build-plan.md"
  - "doorway-continuity-proof-chain | Owns routing continuity before public client compatibility. | sha256:b02b249aa72de892 | path: genesis/docs/superpowers/plans/2026-09-09-doorway-continuity-proof-chain.md"
  - elohim/elohim-storage/.epr-meta/blob-durability.habit.md
  - bridges/.epr-meta/consuming-apps-serve-never-control.habit.md
---

# Tiered Quilt Stewardship — Delivery Master

## How to plan a delivery now

A developer loses the publisher halfway through a rollback. Can another steward serve
every required byte, show who promised to keep it and repair the shortfall? A family
asks the same question about photos. Follow one object from a temporary draw to a
pledged copy, through loss, then back to independently checked coverage.

This December 28 reconciliation reads the May portfolio §§1–11 at `20a697cb`.
The cards below preserve the original acceptance tests and alternatives. Use the station
references here for dispatch. The June consolidation and July evidence rules below
take precedence over the old implementation sketches. The roadmap gives no named
pantry sprint, so start on the verification track in D5, with D9 for service accounting
and D8 for public naming. No rollout, pricing or standing decision follows from this plan.

Run this from the checkout that holds these declarations.

```sh
epr flow stations --sprint --on genesis/docs/superpowers/plans/2026-05-11-tiered-quilt-delivery-master.md --json
```

Read `deviceState`, `householdState` and `waitingOn` together. Each reference below
points to one declaration. The same station can appear in another plan. A named
producer in the handoff table is a review check across habits. The CLI computes
`After` only inside a habit. A fulfilled predecessor clears that wait even if
review is outstanding. Recheck the evidence before relying on it.

### Bringing hyperscaler-like powers to P2P

A family should be able to lose the machine that ingested a photo, start an app
on a cold device and still open that photo. A clean build worker should recover
the package it used yesterday under the same rules. Start with the stores already
serving those readers. Keep the byte CID stable across placement, promotion,
eviction and repair. Use the elected head to choose a version and EPR-REA to ask
who agreed to hold or serve it. A successful read answers neither question.

#### First improve the stores we operate

Run the existing canonical, format_marker, multi_process and one_copy suites
in `crates/elohim-blob-store/tests`. Compare the EPR payload reader in
`elohim/eprfs/epr-cli/src/payload.rs` with the storage adapter in
`elohim/elohim-storage/src/blob_store.rs`. Record the actual roots, opening modes
and profiles. A shared implementation does not imply a shared directory.
Preserve old readable fixtures across every upgrade. Run `just gate elohim-blob-store`
and inspect `a_reopened_shelf_recalls_the_same_chunks_without_the_source`
in one_copy for the local interruption, reopen and corruption controls.
Two temporary directories on one device provide no peer-loss evidence.

- [ ] **Store-interop** — A peer reads existing payloads across supported store versions and opening modes (serves blob-durability)

- [ ] **Store-restart** — A writer can restart after a torn upload without publishing partial content (serves blob-durability)

- [ ] **Store-integrity** — A reader detects corrupt bytes even when the index reports a hit (serves blob-durability)

- [ ] **Store-retention** — A steward can reclaim cache space while protecting shared and pledged bytes (serves blob-durability)

- [ ] **Store-pressure** — A saturated store bounds resource use and keeps previously committed objects readable (serves blob-durability)

The current coordinator checks the author's identity on a state update. A
retry also needs to establish that the proposal remains open. Check
`content_store::update_rea_commitment_state` before enabling the activation
writer in Salvage-activation. Count possession and an active promise separately.

- [ ] **Activation-guard** — An interrupted custody proposal cannot overwrite a withdrawal (serves blob-durability)

#### Prove household recovery before runtime integration

- [ ] **Device-capacity** — A steward sees how much this device can still carry safely (serves blob-durability)

- [ ] **Band-allocation** — A steward reserves device capacity for distinct services (serves blob-durability)

- [ ] **Pool-contribution** — A collective can draw only on contributions its members authorized (serves blob-durability)

- [ ] **Pool-stock** — A collective sees missing protection and available reserve separately (serves blob-durability)

- [ ] **Pool-pressure** — A collective recognizes persistent pressure and imminent loss (serves blob-durability)

- [ ] **Pool-balance** — A collective can ask another to restore a deficit within existing authority (serves blob-durability)

- [ ] **Pool-recovery** — Two collectives verify the effect of a repair after a peer disappears (serves blob-durability)

The library keeps verified copies on two peers. When one disappears,
the survivor sends the release to the workshop. The workshop can hold
that copy while it has room above the reserve its members need. Both collectives check their
stocks again after a transfer. The library checks what it can recover.
The workshop checks what it can still promise. A second observation of
the same repair earns no extra capacity or credit.

Use the device footprint design of October 6 for the own, dwelling,
collective and commons bands. Divide usable storage after runtime headroom.
Leave each unused reservation reclaimable. Count a physical volume once.
An extra allocation requires the steward's assent on that device and a
current commitment for that recipient. A commons offer with no recipient
can serve the commons. It cannot authorize a draw by a named pool.

The October 4 commons pool design supplies the collective and commitment
model. Keep the first trial to public bytes and fixture memberships. A
broader rollout waits for a verified binding from the collective named by
membership to the recipient action on the promise. Hold the work whenever
that binding is unknown. No balance signal changes consent.

Compare verified coverage and unallocated headroom separately. Inspect
the rate of replenishment and the rate of loss in the same window.
Coalesce repeated demand. Recheck the supplier's floor at admission,
release unused reservations on cancellation and check both sides again
after delivery. Keep a deficit open if evidence expires. Preserve local
reads when a pool disappears.

`blob-durability/Pool-recovery` supplies the loss and reserve evidence for
`dataplane-convergence/Peer-performance`. Replay the same cold draw with
one, two and three eligible holders, retaining the budgets and device facts.
`blob-durability/Store-pressure` needs the retained and reclaimable bytes
from release-retention. Verify that cache reclamation keeps every pinned,
running and pledged object readable. Measure pool occupancy, peak bytes,
upload limits and CPU pressure independently.

- [ ] **Parent-recheck** — After repairing a chunk the peer rechecks every affected file and offers verified files again (serves blob-durability)

- [ ] **Path-delivery** — A reader sizes each transfer using recent verified deliveries on that path (serves blob-durability)

- [ ] **Repair-contention** — A reader can finish a cold draw while background repair pursues the same bytes (serves blob-durability)

A household NAS can serve interactive reads while a second household contributes
a trickle of archive capacity. Keep both contributions useful. The steward
chooses what to offer and when. The storage tier describes the service.
A reader estimates delivery from recent verified payloads for each peer
and transport. After a reconnect those samples can still guide the reader
until they expire after five minutes without a qualifying delivery.
A fast transfer never grants permission to draw more.

Before the trial, record the offered tier, availability, byte and concurrency
limits, and the reader's budget. Compare idle and competing draws on a NAS,
a constrained uplink, an intermittent link and a cold archive. Repeat with
no history, expired observations and saturation. Record the transport, sample
count and age, queue delay, verified bytes per second and time to completion.
Keep first byte (`drawLatencyBudget`) separate from a complete verified draw.
For an archive, measure recall delay and resumed progress against its pledge.
Unknown performance stays open. A slow transfer alone says nothing about
independent custody.

Only the controlled 68 MiB household contention trial uses a 60-second
completion budget. Start both clients together with the publisher down and
no complete local copy. Each client may retry once after a syncing reply
names the requested CID and the advertised delay has passed. Both clients
must verify their bytes before the original deadline.
Record the concurrent repair, distinct transfers and peak bytes in flight.
The two-reader drill counts background unit races that finish in its log
window. A race may finish without dialing anyone. A read without observed
overlap with head adoption is a baseline. Carry these measurements to
`dataplane-convergence/Peer-performance` for each runtime.

- [ ] **Whole-restore** — A cold reader retrieves a whole object after its publisher stops (serves blob-durability)

- [ ] **Chunk-restore** — A cold reader assembles a chunked object from surviving peers (serves blob-durability)

- [ ] **Quilt-migration** — A steward moves content between tiers without losing its protection (serves blob-durability)

- [ ] **Private-recall** — An authorized household reader can recall archived private bytes after key rotation (serves blob-durability)

- [ ] **Household-storage** — A household can recover every supported storage path after losing a peer (serves blob-durability)

- [ ] **Runtime-handoff** — A runtime operator receives a verified storage recovery report and a pinned release inventory (serves blob-durability)

- [ ] **Independent-storage** — Separate consenting stewards restore protection after losing a physical failure domain (serves blob-durability)

For Household-storage, use the following six rows in the same recovery report.
Record release revision, topology, policy, start and end inventory, the failed
peer, verified serving sources, elapsed time, bytes transferred and time below
the floor. Set the latency, resource and repair budgets from the pledge and
device profile before the run. An unspecified budget leaves performance open.
Preserve failures and cleanup results alongside successes in
`genesis/a2o/reports/recovery/`, excluding private payloads and keys.

| Path | Required evidence with the publisher down | Negative control |
|---|---|---|
| Whole | Whole-restore from an empty reader | Last eligible copy unavailable |
| Chunked | Chunk-restore with ordered ranges and a short tail | Missing middle chunk |
| Erasure | Shard-cold-restore with distinct surviving indices per stripe | Three indices on the tail despite surplus elsewhere |
| Private | Blind-restore by the authorized reader only | Custodian denied plaintext |
| Migration | Quilt-migration verified at destination and reopened | Interrupted copy preserves source and floor |
| Archive | Quilt-shelf and Private-recall within budget | Corruption, timeout and withdrawn grant |

The first run stops a storage process in the owned household. Repeat with a
device offline before removing an entire physical domain. Record which disks,
power and network paths fail together. Independent-storage requires separate
consenting stewards **and** distinct physical failure domains. Recheck each
stripe and object after loss and after repair. Multiple processes, fixture
people or device keys on one host earn no such claim.

#### Household observations on December 29

The first 68 MiB run (`20261229T044007Z-4ed125aa`) stopped before the fault.
Matthew had the whole object but none of his ten assigned Reed–Solomon
units. Jessica and James held 25 units between them and neither held the
recovery layout. Look for both failures when a connected household cannot
recover. Verify current availability as well as transport bindings and offers.
The first cross-peer sweep after a restart can still show old heartbeats.

On the repaired build the household held all 35 indices. Jessica held
0, 3 and 6 in each stripe and James held 2 and 5. Matthew held 1 and 4.
With Matthew offline, a direct request to Jessica recovered the original
byte CID without a gateway. James supplied one missing unit per stripe.
The table identifies the local A2O sprint reports. Times measure one
reassembly on this host and exclude HTTP overhead.

| Run | Observation |
|---|---|
| `20261229T045644Z-8381729e` | Dual transport. Five verified iroh transfers. Reassembly took 1,577 ms. |
| `20261229T050142Z-8381729e` | libp2p only. Five verified transfers. Reassembly took 1,123 ms. |
| `20261229T050708Z-55509c77` | libp2p repeat. Both scenarios passed all 34 steps. With James also down, Jessica reported the incomplete artifact in 83 ms, kept her inventory and served no partial payload. All peers recovered. |

To repeat, use a leased household with its installed identities, current
commons offers and `recovery::transport=debug` on both survivors at launch.
Check the two remote heartbeat ages against the configured selection window.
The explicit run stops and restores storage processes.

```sh
A2O_RUN_WIP=1 A2O_ALLOW_DESTRUCTIVE=1 just test mesh features/resilience/peer-byteplane-reconstruction.feature
```

The live refusal isolates a below-quorum reader. The narrower case with
surplus on an earlier stripe and only three indices on the tail has a local
Rust check, `local_recovery_needs_verified_quorum_even_in_the_tail`.
Keep a household tail-only fault, offer withdrawal and independent domains
open. Older peers can still send bare pushes. A peer that cannot decode
a composite placement cannot acknowledge its recovery layout. Exercise
mixed versions before rollout. Next run Whole-restore and Chunk-restore
from empty readers. Keep the private, migration and archive tests ahead
of runtime integration.

#### From stored bytes to running apps and builds

Pantry has two service patterns. The S3-like path names durable objects under
Object-draw. The Redis-like path accelerates a draw by keeping disposable state
near its reader. Follow the May design's cache seam. A drawn photo can have a
pledge while its thumbnail index expires under `elohim/elohim-cache-core`.
Use existing signals to invalidate cached projections and reread authority
after a missed signal. A cached session cannot extend a grant. Neither service
pattern implies wire compatibility.

- [ ] **Cache-rebuild** — A peer can discard hot state and rebuild it under a device budget (serves dataplane-convergence)

- [ ] **Cache-reach** — A warm cache respects current reach through invalidation and partition (serves dataplane-convergence)

- [ ] **App-continuity** — An elected app keeps serving a consistent bundle after a storage peer stops (serves dataplane-convergence)

- [ ] **Package-recovery** — A clean CI worker restores a pinned package and its build artifacts from peers (serves blob-durability)

- [ ] **Pantry-acceptance** — Stewards can review app continuity, package delivery and independent recovery together (serves blob-durability)

Use the same cold, warm and post-loss workload sizes for comparisons. Keep
time to first byte, complete verified read, app startup and build completion
separate. Record sample counts, tail latency, peak memory, throughput and
refusals while Archive-yield runs. A faster warm median cannot excuse a
failed cold restore. Start with Doorway's `cache/app_file_cache.rs` and
`cache/reach_aware_serving.rs` for the projected app path.

These are review conditions across habits. A station shown as available by
another sprint gives no permission to start Pantry runtime integration early.

| Producer | Consumer and release condition |
|---|---|
| `dataplane-convergence/Grant-lifecycle`, `REA-routing` and `REA-divergence` | Blind-restore and Private-recall require a current grant or bounded refusal when its authority is unavailable. |
| `blob-durability/Household-storage` and `dataplane-convergence/N6` | App-continuity repeats elected delivery with a lost peer and a cold cache. |
| `runtime-upgrade-propagation/F5`, `workspace-device-arrival/A5` and `blob-durability/Runtime-handoff` | Start Previous-on-death with a pinned pair only after all six rows pass. Kill the trial and show the previous pair still starts. |
| `runtime-upgrade-propagation/Previous-on-death` | Run F5-epr-trial, then Session-start-by-trial and F5-ark. Check workspace-device-arrival/DoD-1 and DoD-2 for sibling adoption and refusal. |
| `consuming-apps-serve-never-control/Pantry-live` and `Pantry-canary` | Package-recovery compares scoped service receipts, pressure fallback and each registry outage separately. |
| App-continuity, both runtime trials, session startup, sibling checks and Pantry-canary | Pantry-acceptance joins these reports to independent storage, release rollback, build and chaos evidence. Keep any missing proof open. |

#### Native performance first, optional client compatibility second

- [ ] **Object-draw** — A native peer resolves and retrieves a scoped object without an external gateway (serves blob-durability)

- [ ] **Peer-performance** — Each participating runtime can serve or draw within its advertised device budget (serves dataplane-convergence)

Require `dataplane-convergence/Peer-performance` for `blob-durability/Pantry-acceptance`. Have each runtime exercise
the native capabilities its role advertises. A constrained client may draw
without offering storage. Test direct native traffic with both adapters absent.
Compare the same workload through any proposed adapter and report its added
latency and traffic separately. Never use an adapter as the source of identity,
election, standing, expiry, custody, or recovery.

- [ ] **Redis-compat** — A cache client can use a declared Redis subset without changing native authority (serves consuming-apps-serve-never-control)

`consuming-apps-serve-never-control/Redis-compat` and `blob-durability/Quilt-s3` describe optional client experiments. If justified by
a real consumer, translate at the [bridge seam](../../../../bridges/CLAUDE.md)
in separate crates under `bridges/`. For each experiment require Object-draw,
Cache-reach and Peer-performance before dispatch, even if the sprint reader
shows a free seat. Publish the supported subset, compare error semantics and
test with the adapter down. Treat the original Wave 3 crate location and
deployment as historical proposals. Quilt-builds measures the sccache client
on that optional branch. Run Quilt-chaos with native builds from Package-recovery
and report any compatibility rerun separately.

### Where a contributor can start

Start the compatibility audit and the two inputs to release coverage in parallel.
Object-floor and Holder-independence supply Collection-health. The release inventory
can be inspected today, but its verdict now waits on that comparison. The fixture
comparison in Commons-mirror can start before Quilt-account. On December 28 the local and household readings showed no claim on the six existing
December stations. The November household churn result and the December fixture passes
do not discharge those obligations. Check again before claiming. Start each change
with the failing case in its declaration. Retain the input revision, measured outcome,
refusals and missing evidence for a different reviewer.

### From a promise to a stocked copy

- [ ] **Quilt-baseline** — A steward can identify which custody events and attestations a current peer can read (serves blob-durability)

Start with [Wave 0, the June correction](2026-05-11-tiered-quilt-wave-0-substrate-cleanup.md).
Stage A shipped in `34fcf1070` and its codegen fix in `b78908924`. Trace the existing
content attestation through the reader. Do not dispatch deduplication again.
The operator can retire the original bundling question as superseded and resolve
the remaining defaults in §1. Record what requires a DNA change from the actual
integrity types. A capacity count cannot decide the design.

- [ ] **Quilt-events** — Old custody records remain readable after event vocabulary migration (serves blob-durability)

Wave 0 Stage B remains visible in `elohim/elohim-storage/src/rea_projection.rs`.
Check the old and new event names against real serialized records, generated clients
and migration tests. Preserve historical reads. Run `just gate elohim-storage` and
the Wave 0 integration suites. Record the operator decisions before changing the wire.

- [ ] **Quilt-floor** — A provider sees the effective custody floor and the promise that set it (serves blob-durability)

Wave 1 consumes [the June schema](2026-06-04-quilt-policy-schema-substrate-plan.md)
at `4085af4e4`. On December 28 `node elohim/sdk/schemas/scripts/test-manifest-quilt-policy.mjs`
passed 17 cases. The remaining proof is an effective floor in storage after a
commitment changes. Run the Wave 1 sweettest and storage gate. Use the [July
composition rules §§4–6](../specs/2026-07-24-quilt-evidence-temperature-composition-design.md)
to distinguish who may read, how quickly bytes return, and how many independent
pledges survive. A draw can be fast and carry zero custody.

- [ ] **Quilt-stock** — A peer stocks bytes under a pledge and reports the observed tier (serves blob-durability)

Wave 2 starts at `elohim/elohim-storage/src/p2p/inventory_broadcaster.rs`, where
the existing test still expects an absent tier. Use the storage gate and a timed
local disk test. A measured stocked copy opens shelf tests and breach detection in parallel.

### Path A · retrieve an archive and build from it

- [ ] **Quilt-shelf** — A reader retrieves shelved bytes within the declared budget (serves blob-durability)

- [ ] **Quilt-s3** — A build cache client can store and retrieve an object through the pantry (serves blob-durability)

- [ ] **Quilt-builds** — Three developers can build through the pantry and fall back safely (serves blob-durability)

Wave 3 tests archive recovery in `elohim/elohim-storage` with the storage gate,
then the four bucket operations in the proposed shim's integration suite. Register
its own gate when the crate exists. Finish with three measured builds under §5.
Check the running backend before applying the May MinIO assumptions. The operator
owns bucket lifecycle and cutover. Keep the old path available. Include a missing
cache object from `backlog:sccache-garage-harden` as a fallback test. A successful
fallback alone cannot close that incident.

### Path B · detect loss, restore protection and account for service

- [ ] **Quilt-breach** — A steward can distinguish a missed pledge from stale or absent evidence (serves blob-durability)

- [ ] **Quilt-repair** — A replacement holder restores coverage without hiding the failed disk (serves blob-durability)

Waves 4 and 5 use storage projection tests, the named sweettests below and a
household loss drill. Test primary recovery, witness takeover and too few surviving
shards. Compare the repaired bytes with the original and show the outstanding
hardware fault. Keep trust effects subject to §1.

- [ ] **Quilt-account** — Stewards can reconcile observed holdings with metered custody (serves blob-durability)

- [ ] **Quilt-views** — The operator and the household can see the same custody shortfall (serves blob-durability)

Wave 6 uses `elohim/epr-rea/src/fold.rs`, the storage holdings projection and
the Shefa views from §2. Compare the operator and family readings for the same
period. Run `just gate elohim-epr`, `just gate elohim-storage` and the app component tests,
then observe both views. Preserve measured units when pricing remains undecided.

- [ ] **Quilt-chaos** — A household can recover pledged content while builds keep working (serves blob-durability)

Wave 7 joins both paths. In `genesis/a2o/features/storage/` and the resilience
suite, measure the four new and three extended journeys listed below on Shem.
Keep all seven reports with the sprint result. Track A drivers remain alternatives
at their stated prerequisites. Track B follows the three consumer waves. For C and
D, keep results in the governed record, check CI selection and leave scheduling
to the operator. The old memory and runner instructions are historical.

### Release recovery and service accounting

These references share the [December custody plan](2026-12-26-artifact-custody-and-reciprocal-compute-plan.md)
and [stewarded pantry plan](2026-12-26-stewarded-pantry-plan.md). Their fixture
results, grant limits and withdrawal rules still apply.

- [ ] **Steward-account** — A peer can distinguish the steward behind a delivery from the people modeled by a simulation (serves blob-durability)

- [ ] **Independent-restore** — An admitted reader restores the release after a steward and the forge go offline (serves blob-durability)

Use `elohim/eprfs/eprfs-peer/tests/support/custody.rs` and `just gate eprfs` for
the cold restore regression. The fixture supplies a holder address and one roster.
The remaining proof starts at the admitted head with independent consenting stewards.
Remove the first steward and the forge. Keep the election fixed during repair.

- [ ] **Release-coverage** — A reader can name every underprotected object in a release and its rollback (serves blob-durability)

- [ ] **Release-rollback** — A cold reader can roll back after losing a publisher and recover protection for both releases (serves blob-durability)

The [November host design](../specs/2026-11-10-host-compatibility-foundation-design.md)
and `backlog:arch-dataplane-refactor-backlog/row-23` require a shared per-object
target. Test a missing leaf in storage before the live drill. The [pantry sizing
test](2026-12-26-stewarded-pantry-plan.md#how-much-storage-is-enough) adds the
rollback root and physical peak. Reuse the cold restore and repair results here.
The coverage report can be developed independently of the first restore.
The rollback drill changes version only under separate authority.

- [ ] **Commons-mirror** — A third party can reconstruct the REA valueflow for a bounded service on the commons (serves blob-durability)

Use the December plan's two independent folds and withheld receipt case.
A local `ServedDraw` proves neither mutual settlement nor a new execution.
The mirror can start with fixture data. Live attribution requires the same
principal and verified service readings as the pantry.

- [ ] **Pantry-rehearsal** — An archived Jenkins graph survives source loss and a pantry failure with metered service and no Jenkins settlement (serves consuming-apps-serve-never-control)

- [ ] **Pantry-receipt** — A delivery can be credited only to an authorized provider operation (serves consuming-apps-serve-never-control)

- [ ] **Pantry-live** — Independent provider grants bind each verified transfer and repair to the steward on an owned household (serves consuming-apps-serve-never-control)

- [ ] **Pantry-canary** — A bounded hp-micro10 pantry yields to the registry under pressure (serves consuming-apps-serve-never-control)

Follow the [evidence ladder](2026-12-26-stewarded-pantry-plan.md#evidence-ladder)
for files, gates and stop conditions. The canary tests coexistence with the registries.
It does not authorize replacing them.

### NextGen handoffs at the December 28 reading

The [native CI/CD plan, rows 4–6](2026-10-29-native-dev-tooling-over-peers-plan.md)
supplies the artifacts. The [November design, D6](../specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md)
supersedes row 5's assignment model. Keep private cache copies local. Published
objects need evidence for their holders. The following NextGen stations had no
local claim. The household reading is reported separately and can change.

| Producer and household reading | Consumer | What to check at handoff |
|---|---|---|
| `sprint-lands-each-closure-once/E` accepted | `consuming-apps-serve-never-control/Pantry-live` | Remove the source and retrieve the method and verified chunks through the mounted store. |
| `dataplane-convergence/K12` accepted | `consuming-apps-serve-never-control/Pantry-live` | Demonstrate an in-scope draw and refusal outside the artifact's reach. The provider grant must also be current. |
| `dataplane-convergence/K5` accepted | `blob-durability/Release-coverage` | Resolve each output CID to reported holders. Remove stale or co-located copies before counting independent coverage. |
| `build-earns-reach-by-attestation/F6` fulfilled | `blob-durability/Steward-account` | Reuse principal resolution. The December 27 fixture graduation does not establish independent humans. Count one operator across two devices. |
| `sprint-lands-each-closure-once/K3` fulfilled and `sprint-lands-each-closure-once/K7-draw` unclaimed | `blob-durability/Release-rollback` | For a binary family, select a compatible member and fetch by method in both directions. These checks are optional for a fixed CID. |
| `consuming-apps-serve-never-control/Pantry-receipt` | `blob-durability/Quilt-account` and `blob-durability/Commons-mirror` | The same provider operation across retries yields one verified receipt. Reject unsupported live credit. |
| `blob-durability/Release-coverage` | `dataplane-convergence/V6` unclaimed | Show every deficient family leaf from the storage report. The commons pool remains a separate hold. |

### Shared prerequisites in the sprint view

These four references let a reader inspect the producing valueflows in the same
sprint query. They retain their original owners and verdicts. The optional family
trial and downstream V6 stay on their own plans. The K12 declaration preserves
its original “may start” wording. Read current state from the household ledger.

- [ ] **E** — the tier blob store: a local chunked put, the tolerant reader, and a `serve-blob` mount with scope enforcement (serves sprint-lands-each-closure-once)
- [ ] **K5** — holder lookup by output CID over the same `Produce` fold, and a fewer-than-N-holders warning read from it (serves dataplane-convergence)
- [ ] **K12** — `env:reach` on every `Produce`, derived as the narrowest input reach (`epr::Reach`), and the peer gate serving when the requester's relationship meets it, with `berth.artifacts.serves` as a narrowing list (spec §7.8). H12 ruled 2026-11-12 (option B, `sprints/2026-11-11-host-compatibility/rulings-2026-11-12.md`); K12 may start (serves dataplane-convergence)
- [ ] **F6** — a second principal: the signer to `agent_cid` binding, the graduation verb and the `derivation` attestation kind, shown with fixture people (serves build-earns-reach-by-attestation)

### What remains outside these proofs

Close this portfolio only after Pantry-acceptance. Include the native Wave 7 reports,
verified rollback, a reconciled service report and the authorized canary evidence.
Report any missing rung separately.
For vendor independence, [Ark](2026-12-22-ark-supplies-the-build-plan.md) owns
`builds-take-nothing-ambient/Whole-build-from-home`. A cache hit cannot prove an
offline compiler and package supply. Keep Jenkins dispatch, GitHub release bootstrap,
Nexus package resolution and Harbor OCI pulls as separate service-absent demonstrations
under the November design. The [registry outage](../../../data/timeline/backlog/harbor-registry-spof.md)
remains open pending operator evidence. The [Doorway continuity plan](2026-09-09-doorway-continuity-proof-chain.md)
covers routing. Public bucket DNS, TLS and registry compatibility need a separate
operator decision and client tests before a public endpoint is promised.
Backlog references here are proposed links. The installed station CLI lacks `satisfy`.

### Foundations shared with the peer byteplane

The [foundation audit](2026-09-09-peer-byteplane-sharding-proof-chain.md) traces the
older asks, gates and household checks at 2ac0b4b36d. Use these references to see
their current claims alongside the portfolio. Compare the local EPR head and session
pin there before scheduling Release-coverage. The final verdict needs a target and
observed independent holders for each leaf. Test Shard-cold-restore for erasure-coded
content and Blind-restore before extending the public recovery result to private content.
A working copy on a second device cannot satisfy either test alone.

For the first household drill, check the current content version and provider
scope before placement. Wait for remote heartbeat projections after a restart.
A connected peer can still have an expired availability record. Count verified
indices within each stripe, including the short tail. Five on one stripe and
three on another leave a 4+3 object unreadable. Try another index on the
deficient stripe within the same concurrency limit. The household drill needs
acknowledgements for its own upload. The separate two-run placement study
remains a prerequisite for independent storage.

- [ ] **Object-floor** — A steward can tell which custody target governs each object (serves blob-durability)
- [ ] **Holder-independence** — A reader can distinguish independent custody from devices sharing one failure domain (serves blob-durability)
- [ ] **Collection-health** — A collection names the exact leaves below their custody targets (serves blob-durability)
- [ ] **Stripe-fixture** — The source loss drill measures every stripe of a real artifact (serves blob-durability)
- [ ] **Stripe-quorum** — A reader fetches enough verified indices for each stripe within a shared limit (serves blob-durability)
- [ ] **Scoped-placement** — A peer limits raw shard placement to the current payload and its allowed reach (serves blob-durability)
- [ ] **Uploader-shards** — The uploader can serve the shard indices it assigned itself (serves blob-durability)
- [ ] **Shard-eligibility** — An ingest peer can identify other consenting providers before placement (serves blob-durability)
- [ ] **Shard-placement** — Two consecutive placements show independent providers receiving real shards (serves blob-durability)
- [ ] **Shard-cold-restore** — A cold peer restores exact bytes after the ingest peer disappears (serves blob-durability)
- [ ] **Shard-membership** — A receiver can attribute a verified shard to its manifest, stripe and index (serves blob-durability)
- [ ] **Survivor-layout** — Survivors keep the recovery layout when the publisher disappears (serves blob-durability)
- [ ] **Shard-inventory** — A peer can discover which stripe indices a holder can serve (serves blob-durability)
- [ ] **Shard-locations** — An obsolete location cannot inflate the reported coverage of a replacement (serves blob-durability)
- [ ] **Local-recovery** — A peer can distinguish stored chunks, recoverable shards and a verified whole object (serves blob-durability)
- [ ] **Shard-stream** — A receiver can resume an interrupted multi-stripe transfer within budget (serves blob-durability)
- [ ] **Swarm-curve** — A reader can measure recovery as the number of useful sources changes (serves blob-durability)
- [ ] **Archive-yield** — An interactive draw stays responsive while archive replication runs (serves blob-durability)
- [ ] **Salvage-activation** — A consenting replacement can distinguish a proposed pledge from active custody (serves blob-durability)
- [ ] **Grant-lifecycle** — A cold reader can establish the standing of a grant at service time (serves dataplane-convergence)
- [ ] **REA-routing** — A recovering peer can tell which authority can supply each missing commitment (serves dataplane-convergence)
- [ ] **REA-divergence** — A peer stops repeating an unresolved lookup and can recover when evidence arrives (serves dataplane-convergence)
- [ ] **Reader-standing** — An authorized reader can recover a private replica after a legitimate key change (serves blob-durability)
- [ ] **Storage-consent** — A provider can consent to storing opaque bytes without gaining read permission (serves blob-durability)
- [ ] **Blind-restore** — A household restores private content without granting custodians permission to read it (serves blob-durability)
- [ ] **Custody-handoff** — A steward can end a pledge without silently losing the last protected copy (serves blob-durability)
- [ ] **Withdrawal-propagation** — A withdrawal reaches the serving peer and its public projections (serves blob-durability)

### What the baseline can already establish

At `2ac0b4b36d`, `elohim/elohim-storage/src/rea_projection.rs:489` and
`elohim/sdk/domains/shefa/types/src/lib.rs:203` still expose `lamad_event_type`.
The generated `elohim/sdk/storage-client-ts/src/generated/EconomicEventView.ts`
exposes `lamadEventType`. Test historical records through both readers and check
regeneration before claiming the rename. The 17 policy fixtures test a different
contract.

For `backlog:content-attestations-table-dropped-but-still-consumed`, the old table
name no longer appears in the storage source. `db/attestations.rs` lists rows by
subject. The graph-enabled enrichment in `epr_service.rs:328` derives prerequisite
requirements from graph edges. Exercise the graph and plain readers separately
with a known prerequisite. Preserve the distinction between a requirement and
evidence satisfying it. Keep this in Quilt-baseline rather than recreating the
removed table. No old-record replay or deployed DNA check was run in this audit.

| §1 choice | Evidence needed from the owner |
|---|---|
| 1 · Wave 0 packaging | Stage A shipped separately. The operator can confirm Stage B scope against today's readers. |
| 2 · Driver and cadence defaults | The storage operator compares declared device budgets with measured stocked latency. |
| 3 · Cost weights | The steward and community agree on an allocation rule after seeing unweighted service units. |
| 4 · Trust effects | The steward records whether recognition can affect standing. No automatic promotion follows from a transfer. |
| 5 · Bucket retention | The operator identifies the actual backend, rollback horizon and working set before setting expiry. |
| 6 · Integrity impact | The DNA maintainer checks existing entry types and the coordinator route, then brings any required network migration to the steward. |

## Original portfolio and wave criteria · May 11

**Goal:** Deliver tiered quilt stewardship (drawn / stocked-warm / stocked / shelved
classes, REA event chain, breach + restitution + accounting attestations, dogfooded
on the live MinIO + sccache substrate) across eight sequenced waves with cross-cutting
parallel tracks.

**Architecture:** Peer-local `TierController` inside `elohim-storage` reads
DHT-notarized `Commitment` floors (Category A) + local heuristic signals,
executes physical moves through per-archetype storage drivers, emits operational
`EconomicEvent` rows for every transition (Category C libp2p), and aggregates
periodic `tier-accounting` Attestations (Category B2 on DHT). Composes on top
of self-healing dataplane Plans 1–5; absorbs Plans 2–5 as sub-systems.

**Tech Stack:**
- Rust 2021 (elohim-storage, DNA zomes via HDK 0.3+, new `quilt-s3-shim` crate)
- Holochain DNA: elohim (protocol core, `Commitment` + `Attestation`)
- Diesel + SQLite (storage projections)
- libp2p 0.54 (operational event gossip via existing `InventoryBroadcaster`)
- iroh-blobs 0.94 (warm-tier transport, already wired)
- TypeScript / Angular 19 (operator dashboard tile)
- Vitest + sweettest harness (testing)
- MinIO (live external-archive destination)

**Source-of-truth spec:** `genesis/docs/content/elohim-protocol/architecture/2026-05-11-tiered-quilt-stewardship-design.md`

---

## Master plan structure

This master contains:

- §1 Decisions-required gate — operator sign-offs needed BEFORE Wave 0 dispatch
- §2 Wave portfolio — eight wave scope cards (each is a future implementation-plan stub)
- §3 Parallel tracks — driver backlog, narrative authoring, doc/memory updates
- §4 Dependency graph — explicit pre-requisites
- §5 Acceptance gates — what each wave proves before unblocking the next
- §6 Risk register — known waves with elevated risk + mitigations
- §7 Memory + docs follow-on — stale anchors to correct, new anchors to create
- §8 P2P design gate reference — entity classifications already in spec §4

---

## §1 Decisions-required gate (operator sign-off before Wave 0 dispatch)

Six decisions from spec §9 must be locked before Wave 0 begins. **No wave is
dispatched while a decision remains open** — the implementation plan author
would otherwise guess parameters that the operator wanted to set.

| # | Decision | Spec ref | Default if not specified |
|---|---|---|---|
| 1 | Wave 0 scope: bundle dedupe + rename, or split 0a/0b? | §1 + §8 wave table | Bundle as single Wave 0 |
| 2 | Archetype default catalog (breach thresholds, scan cadences, driver lineup) | §6 breach-threshold table | Use spec proposed values |
| 3 | Cost-class weight table | §4 accounting + §6 hoarder mitigation | warm:1.0, stocked:0.4, shelved-local:0.1, shelved-external:0.05 |
| 4 | Trust integration depth — tunable or hard switch in Wave 5/6 | §6 capability attestations | Tunable, default OFF in Wave 5; ON in Wave 6 |
| 5 | MinIO bucket lifecycle policy for `sccache-elohim` after Wave 3 introduces shelve-traffic | §8 Wave 3 deliverable | Operator-owned manual TTL; spec recommends 90d retention |
| 6 | elohim DNA entry-type capacity audit | §9 item 6 | Confirm headroom before Wave 1 ships new `action` + `category` discriminators |

**Gate procedure:** Operator answers all six in a single annotation pass on
this delivery master (or via session). Defaults stand unless overridden. Once
locked, Wave 0 author writes its implementation plan against the locked values.

---

## §2 Wave portfolio

Each wave is a scope card. When the wave is dispatched, its full implementation
plan (with task-by-task TDD steps per writing-plans skill) is authored as a
separate file referenced below.

---

### Wave 0 — Substrate cleanup

**Sub-plan:** `2026-05-11-tiered-quilt-wave-0-substrate-cleanup.md` (Stage A shipped, see June correction)

**Why first:** Tiered-quilt adds 10 new `elohim_event_type` values and 5 new
`Attestation` discriminators on top of preexisting drift. Land on a clean
substrate.

**Scope:**
1. **Dedupe `Attestation` entry type.** Remove `Attestation` from
   `elohim/holochain/dna/imagodei/zomes/imagodei_integrity/src/lib.rs:416`
   (the duplicate). Single source of truth becomes the elohim DNA copy at
   `elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs:1052`.
2. **Migrate imagodei coordinator paths** that currently create Attestation
   via imagodei DNA to call the elohim DNA coordinator instead. Audit
   `elohim/holochain/dna/imagodei/zomes/imagodei/src/lib.rs:607` and any
   callers.
3. **Rename `lamad_event_type` → `elohim_event_type`** across:
   - JSON Schema: `elohim/sdk/schemas/v1/EconomicEvent.schema.json`
   - Rust storage: `elohim/elohim-storage/src/db/models.rs:332`+ (`EconomicEvent`,
     `NewEconomicEvent`)
   - Rust DNA: `elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs:1088`+
     (`EconomicEvent` struct field)
   - Generated TS: `elohim/sdk/storage-client-ts/src/generated/`
   - Angular consumers: search-grep for `lamadEventType` and `lamad_event_type`
     across `app/elohim-app/` and `app/elohim-library/`
   - Seed data: `genesis/seed-data/*` files referencing the field
   - Tests across all of the above
4. **Codegen rerun.** Run `pnpm run schema:codegen:ts` + `pnpm run lamad:codegen`
   to regenerate type artifacts from the (unchanged) authoritative protocol +
   lamad manifest sources of truth. No new source-of-truth introduced by this
   step — it only re-emits derived TypeScript from existing JSON definitions.
5. **Pre-push hook validates** field rename didn't leave dangling references
   (drift test).

**Acceptance:**
- `git grep -E "lamad_event_type|lamadEventType"` returns empty in source files
  (allowed in archived specs and CHANGELOG-style records only)
- Imagodei DNA `dna.yaml` no longer declares Attestation entry type
- All existing event values (`content-view`, `path-step-complete`, etc.)
  retain their string values; only the field name changes
- Full Bands 1+2 of the existing test suite pass (no regressions)
- Pre-push hook green

**Risk: HIGH.** Wide blast radius — touches DNA, storage, TS, Angular, seed
data. Coordinate dispatch with other in-flight branches. **Mitigation:**
single integrating PR rather than incremental merges. Acceptance gate is
"no field references remain by old name."

---

### Wave 1 — Commitment factory + tier-state projection

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-1-commitment-factory.md`

**Depends on:** Wave 0 complete and merged

**Scope:**
1. **Add 10 `elohim_event_type` values** to the lamad manifest's event-type
   catalog: `quilt-stocked`, `quilt-stocked-warm`, `quilt-shelved`,
   `quilt-promoted`, `quilt-demoted`, `quilt-evicted`, `quilt-drawn`,
   `quilt-restituted`, `quilt-floor-committed`, `quilt-floor-released`.
2. **Add 5 new optional columns** to `economic_events` (Diesel migration):
   `tier_from`, `tier_to`, `shelf_destination_uri`, `driver_class`, `cost_class`.
   - **Source of truth: SQLite extension to existing `economic_events`.** Rows are projected from elohim DNA `EconomicEvent` entries via the existing post-commit signal pipeline; these new columns are operational supplements (Category C) populated by `ReaEventEmitter` at write time. No DHT entry-type change.
3. **Create `quilt_tier_state` table** (Diesel migration):
   - **Source of truth: SQLite (Category C operational).** Rebuildable on boot from `BlobStore` + `BlobMetadata` via `reconstruct_tier_state()` (step 7 of this wave). No DHT entry type — no `dht_anchor_hash` column. Spec entity classification: spec §4 + delivery-master §8.
   ```sql
   CREATE TABLE quilt_tier_state (
     peer_id TEXT NOT NULL,
     content_cid TEXT NOT NULL,
     current_tier TEXT NOT NULL,
     observed_at TEXT NOT NULL,
     transition_seq INTEGER NOT NULL,
     shelf_destination_uri TEXT,
     PRIMARY KEY (peer_id, content_cid)
   );
   CREATE INDEX idx_quilt_tier_state_observed_at ON quilt_tier_state(observed_at);
   ```
4. **Create `CommitmentFactory`** at `elohim/elohim-storage/src/tier/commitment.rs`:
   - Public method: `accept_custody_quilt(cid, tier_floor, shelf_destination, duration) -> Result<CommitmentHandle>`
   - Calls elohim DNA coordinator zome to create `Commitment` with
     `action="custody-quilt"`
   - Resolves `resource_classified_as_json` from `QuiltCustodyClassification` struct
   - Verifies caller's earned capability attestations meet `tier_floor` requirement
     before submitting (the graph-pattern gate from spec §6)
5. **Add `QuiltCustodyClassification` to view-schemas**:
   - `elohim/sdk/schemas/v1/views/quilt_custody_classification.schema.json`
   - Codegen TS via `pnpm run schema:codegen:ts`
   - Schema contract test in `elohim/elohim-storage/tests/schema_contract.rs`
6. **HTTP route** `POST /api/v1/rea-commitments` for app-developer surface
   (admin-only initially; broader exposure in later waves).
   - **Entry type: elohim DNA `Commitment` (existing, Category A).** Route is a proxy that calls the elohim DNA coordinator zome `create_commitment`; the projection row is written via the existing post-commit signal handler. Route follows from DHT design (the `custody-quilt` action discriminator on Commitment), not the reverse.
7. **Tier-state reconstruction on boot**: function `reconstruct_tier_state()`
   that walks `BlobStore` + `BlobMetadata` and infers current_tier for each
   known CID (no commitment yet → tier=`drawn`).

**Acceptance:**
- Diesel migration applies forward and reverses cleanly
- Unit tests: `cargo test --lib --bins -p elohim-storage tier::commitment`
- Integration test: sweettest `tier_commitment_lifecycle.rs` (3 peers: 1 commiter, 1 steward, 1 observer) passes
- Schema contract test green
- App-manifest schema accepts `quilt_policy` block (parsing only — TierController consumes it in Wave 2)

**Risk: MEDIUM.** Touches both DNA and storage; first crossing for tiered work.

---

### Wave 2 — TierController + LocalDeviceDriver + heuristic classifier

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-2-controller-and-drivers.md`

**Depends on:** Wave 1 complete

**Scope:**
1. **`StorageBackend` trait** at `elohim/elohim-storage/src/tier/drivers/mod.rs`:
   ```rust
   pub trait StorageBackend: Send + Sync {
       fn execute_transition(&self, cid: &str, from: Tier, to: Tier) -> Result<TransitionOutcome>;
       fn driver_class(&self) -> &'static str;
       fn advertise_cost_class(&self, tier: Tier) -> CostClass;
       fn capability(&self, tier: Tier) -> Option<CapabilityWindow>;
   }
   ```
2. **`LocalDeviceDriver`** at `elohim/elohim-storage/src/tier/drivers/local_device.rs`:
   - One-drive archetype (laptop/mobile/browser/wearable)
   - Tier = retention priority, not bytes-move
   - LRU eviction within tier band; first-evicted bands at lower tier
3. **`HeuristicClassifier`** at `elohim/elohim-storage/src/tier/heuristic.rs`:
   - Pure function: `(floor, signals, manifest, archetype) -> Tier`
   - Returns `floor ≤ desired ≤ stocked-warm`
   - Pluggable per archetype
4. **`TierController`** at `elohim/elohim-storage/src/tier/controller.rs`:
   - Async loop with archetype-tunable cadence (default: 30s edge, 5s hub)
   - For each row in `quilt_tier_state`: read floor, compute desired, stagger,
     pre-transition reach probe, execute via `StorageBackend`, emit event,
     update row, gossip
   - Stagger: `blake3(cid || peer_id || epoch) % stagger_window`
5. **`ReaEventEmitter`** at `elohim/elohim-storage/src/tier/events.rs`:
   - Writes `EconomicEvent` rows with full `tier_from/tier_to/driver_class/cost_class` set
   - Routes to `InventoryBroadcaster.delta(...)` for libp2p gossip
6. **Wake hook**: `CommitmentFactory.accept_custody_quilt(...)` calls
   `TierController.wake_for_cid(cid)` so newly-committed quilts get an
   immediate transition rather than waiting for next cadence tick.

**Acceptance:**
- Unit tests: `cargo test --lib -p elohim-storage tier::heuristic` (100% on pure function)
- Unit tests: `cargo test --lib -p elohim-storage tier::stagger` (golden tests)
- Unit tests: `cargo test --lib -p elohim-storage tier::drivers::local_device`
- Integration: sweettest `tier_commitment_lifecycle.rs` extended to assert
  `quilt-stocked` event emission within cadence + 1s
- Manifest hint resolution: precedence (app → archetype default → policy.toml) tested

**Risk: MEDIUM.** First end-to-end loop; mostly contained to elohim-storage.

---

### Wave 3 — ShelfRouter + ExternalArchiveDriver + quilt-s3-shim + sccache repoint

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-3-shelfrouter-and-shim.md`

**Depends on:** Wave 2 complete

**Scope:**
1. **`ShelfRouter`** at `elohim/elohim-storage/src/tier/shelf/mod.rs`:
   - URI-scheme dispatch: `peer-cellar://`, `external-archive://minio/...`
   - Two-phase commit semantics (begin → copy → ack → retention → cleanup)
2. **`ExternalArchiveDriver`** (MinIO scheme) at
   `elohim/elohim-storage/src/tier/shelf/external_minio.rs`:
   - Uses `aws-sdk-s3` (S3 v4 compatible with MinIO)
   - Endpoint, bucket, credentials from env via existing `sccache-credentials`
     pattern
   - Retention window configurable per commitment (default 24h after destination ack)
3. **New crate** `crates/quilt-s3-shim/` (Rust, axum-based):
   - S3-compatible HTTP front-end (GET, HEAD, PUT, DELETE on `/{bucket}/{key}`)
   - Translates to `storage-client.stock(cid, classification_hint)` and
     `storage-client.draw(cid)`
   - Maintains a (sccache-key ↔ cid) mapping table
   - Manifest hint: `ephemeral-build-cache` (shelve_after=5m)
4. **Deploy quilt-s3-shim** to cluster:
   - Helm chart in `genesis/manifests/quilt-s3-shim/`
   - ClusterIP service in `ethosengine` namespace
   - Replicas: 2 (single bucket today, shim is stateless beyond the key↔cid table)
5. **Repoint sccache** in `devfile.yaml`:
   - `SCCACHE_ENDPOINT` env now points at `http://quilt-s3-shim.ethosengine.svc.cluster.local:9000`
   - `SCCACHE_BUCKET=sccache-elohim` (unchanged downstream)
   - Backward-compatible: a feature flag allows old direct-MinIO mode for rollback

**Acceptance:**
- Unit tests: shim S3-compat suite (PUT/GET/DELETE/HEAD)
- Unit tests: ShelfRouter two-phase commit (partition during phase 1 + retention window)
- Integration test: sweettest `tier_two_phase_commit_partition.rs` (2 peers + test MinIO)
- E2E live test: dogfood — run `cargo build` against repointed shim, observe
  cache populates in `sccache-elohim` bucket via shim, observe corresponding
  `economic_events` rows
- Rollback verified: feature flag flip restores direct-MinIO mode

**Risk: HIGH.** Live substrate change. Existing builds depend on sccache working.
Wave dispatches require a maintenance window or feature-flag staging.
**Mitigation:** feature flag + staged rollout to one Che workspace first;
acceptance includes successful build for at least three independent developers
before flip becomes default.

---

### Wave 4 — BreachScanner (absorbs Plan 2)

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-4-breach-scanner.md`

**Depends on:** Wave 2 complete (does NOT depend on Wave 3 — can run in parallel with shim work)

**Scope:**
1. **`BreachScanner`** at `elohim/elohim-storage/src/tier/scanner.rs`:
   - Pass 1 (observation gap, cheap): walks active commitments + recent holdings;
     issues `tier-breach` when below floor for > threshold
   - Pass 2 (direct draw probe, sampled): probes a subset; issues `tier-breach`
     with `probe_method="direct-draw-failure"` when latency exceeds SLA
2. **`breach_attestations` projection table** (Diesel migration):
   - **Source of truth: elohim DNA `Attestation` entry (Category B2).** Discriminator: `category="storage-stewardship"`, `attestation_type="tier-breach"`. This SQLite table is a projection of DHT-notarized entries; `dht_anchor_hash NOT NULL`. Rows populated via post-commit signal handler. No new DHT entry type — reuses existing `Attestation`.
   ```sql
   CREATE TABLE breach_attestations (
     dht_anchor_hash TEXT PRIMARY KEY,
     witness_agent TEXT NOT NULL,
     subject_agent TEXT NOT NULL,
     subject_cid TEXT NOT NULL,
     commitment_hash TEXT NOT NULL,
     observed_tier TEXT NOT NULL,
     tier_floor TEXT NOT NULL,
     probe_method TEXT NOT NULL,
     breach_window_start TEXT NOT NULL,
     breach_window_end TEXT NOT NULL,
     earned_via_json TEXT NOT NULL,
     created_at TEXT NOT NULL
   );
   ```
3. **HTTP route** `GET /api/v1/quilts/{cid}/breaches`.
   - **Entry type: elohim DNA `Attestation` (existing, Category B2).** Read-only projection query over `breach_attestations`; returns attestations where `subject_cid = {cid}` and `attestation_type="tier-breach"`. Route follows from the DHT entry-type design (the `tier-breach` discriminator), not the reverse.
4. **Archetype-tunable thresholds** loaded from `policy.toml`:
   ```toml
   [tier_breach_thresholds.edge]
   stocked_warm = "2m"
   stocked = "5m"
   shelved = "4h"
   ```
   Defaults from spec §6 table.
5. **Extend `placement_gaps`** with new `gap_kind` values:
   `tier-below-floor`, `tier-breach-unresolved`, `tier-below-floor-prevented`.

**Acceptance:**
- Unit tests: threshold math (with frozen clock)
- Unit tests: probe-method dispatch
- Integration: sweettest `tier_breach_detection.rs` (4 peers: 1 failing steward,
  1 scanner, 2 witnesses) — breach attestation visible in DHT, projected to
  `breach_attestations`, and propagated to `placement_gaps`
- Trust adjustments NOT yet wired (Wave 5/6) — assert no trust changes occur

**Risk: LOW.** Self-contained inside elohim-storage; no live substrate impact.

---

### Wave 5 — Restitutor (absorbs Plan 3)

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-5-restitution.md`

**Depends on:** Wave 4 complete (needs breach attestations to react to)

**Scope:**
1. **`Restitutor`** at `elohim/elohim-storage/src/tier/restitution.rs`:
   - Subscribes to BreachWitnessed signal (post_commit of `tier-breach`
     attestation → projection → gossip → subscriber)
   - Deterministic arbitration: `argmin(blake3(breach_hash || peer_id || epoch))`
   - Primary path: discover K-of-N survivors, `rs_decode`, verify BLAKE3,
     stock at floor, issue `tier-restitution` attestation
   - Witness path: wait stagger window; if primary doesn't complete, promote
     self to primary
2. **Cascading-breach escalation**:
   - When `len(sources) < K`: emit `placement-gap` with
     `gap_kind="tier-breach-unrecoverable"`, `severity="critical"`; issue
     `Attestation` `attestation_type="tier-restitution-failed"`
3. **`restitution_attestations` projection table**:
   - **Source of truth: elohim DNA `Attestation` entry (Category B2).** Discriminator: `category="storage-stewardship"`, `attestation_type="tier-restitution"`. Projection of DHT-notarized entries; `dht_anchor_hash NOT NULL`. No new DHT entry type.
   ```sql
   CREATE TABLE restitution_attestations (
     dht_anchor_hash TEXT PRIMARY KEY,
     restitutor_agent TEXT NOT NULL,
     subject_cid TEXT NOT NULL,
     breach_attestation_hash TEXT NOT NULL,
     restituted_at TEXT NOT NULL,
     reach_post_recovery INTEGER NOT NULL,
     reconstruction_source_peers_json TEXT NOT NULL,
     bytes_reconstructed INTEGER NOT NULL,
     created_at TEXT NOT NULL
   );
   ```
4. **`recognition-transfer` event emission** on successful restitution
   (existing event type from prior shefa work; this wave adds tier-driven
   trigger).
5. **Trust integration wiring point** (toggleable via decision-#4): when ON,
   capability attestations are debited for the breached steward and credited
   for the restitutor; routing priorities update.

**Acceptance:**
- Integration: sweettest `tier_restitution_arbitration.rs` (5 peers: 1 breach,
  4 candidates) — exactly one restitution attestation issued; the other 3
  candidates emit no duplicate work
- Integration: sweettest `tier_cascading_breach.rs` (6 peers, only K-1 = 3
  shard-survivors) — `tier-restitution-failed` issued; critical
  placement-gap emitted; no infinite retry
- Recognition transfer event emitted in correct direction

**Risk: MEDIUM.** Coordination with Plan 3's existing arbitration code;
extension rather than replacement.

---

### Wave 6 — HoldingsAttester + AccountingAggregator (absorbs Plan 4)

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-6-holdings-and-accounting.md`

**Depends on:** Wave 5 complete (full restitution chain needed before accounting reflects it)

**Scope:**
1. **`HoldingsAttester`** at `elohim/elohim-storage/src/tier/holdings.rs`:
   - Periodic cadence (archetype-tuned, default: edge=15m, hub=5m)
   - Reads `quilt_tier_state` + `economic_events` for window
   - Constructs `tier-holdings` Attestation with per-CID payload
   - Submits via elohim DNA coordinator → DHT
2. **`AccountingAggregator`** at `elohim/elohim-storage/src/tier/accounting.rs`:
   - Daily cadence (archetype-tunable)
   - Rolls up `economic_events` for prior period into per-agent summary
   - Cost-class weighted; decision-#3 weights table
   - Issues `tier-accounting` Attestation
3. **Two projection tables**:
   - **Source of truth for both: elohim DNA `Attestation` entry (Category B2).** Discriminators: `attestation_type="tier-holdings"` and `attestation_type="tier-accounting"` respectively, both under `category="storage-stewardship"`. Projections of DHT-notarized entries; both with `dht_anchor_hash NOT NULL`. No new DHT entry types.
   ```sql
   CREATE TABLE holdings_attestations (
     dht_anchor_hash TEXT PRIMARY KEY,
     holder_agent TEXT NOT NULL,
     period_start TEXT NOT NULL,
     period_end TEXT NOT NULL,
     earned_via_json TEXT NOT NULL,
     created_at TEXT NOT NULL
   );
   CREATE TABLE accounting_attestations (
     dht_anchor_hash TEXT PRIMARY KEY,
     agent TEXT NOT NULL,
     period_start TEXT NOT NULL,
     period_end TEXT NOT NULL,
     weighted_total REAL NOT NULL,
     net_position REAL NOT NULL,
     earned_via_json TEXT NOT NULL,
     created_at TEXT NOT NULL
   );
   ```
4. **Shefa signal mappings**:
   - Wire `tier-accounting` attestations into existing `compute-contribution`
     signal stream (extends, doesn't replace)
   - New signal: `storage-contribution`
   - New signal: `unresponsive-steward` (derived from commitments-vs-served-draws
     over rolling window)
   - New signal: `commitment-expiring` (derived from active commitments where
     `has_end - now < threshold`)
5. **Trust adjustment ON** by default in this wave (decision-#4): capability
   attestations decay on repeated breach; commitment acceptance gates harden.
6. **Operator dashboard tile** (Angular):
   - `app/elohim-app/src/app/shefa/components/tier-state/tier-state.component.ts`
   - Reads `GET /api/v1/quilts/tier-state-summary` (per-CID observed tier vs
     commitment floor, breach state, restitution history).
   - **Entry types: elohim DNA `Commitment` + `Attestation` (existing, Categories A + B2); plus operational `quilt_tier_state` (Category C).** Read-only query joins the three projections to render the operator dashboard. Route follows from the DHT design (commitment floor + breach/restitution/holdings attestations) — operator surface is a projection over notarized state, not a new authority.
7. **Ambient grandma tile**:
   - `app/elohim-app/src/app/shefa/components/compute-contribution-tile/`
     reads latest `tier-accounting` attestation for the current human and
     surfaces "compute contribution: +X GB-hours, served Y draws" — read-only,
     no controls

**Acceptance:**
- Integration: sweettest `tier_holdings_attestation_cycle.rs` — three peers
  hold different tier mixes; holdings attestations match observed state
- Integration: sweettest `tier_accounting_period_close.rs` — frozen clock;
  raw events roll up into expected `tier-accounting` payload with correct
  weighted_total math
- Operator dashboard: Cypress E2E hits `/api/v1/quilts/tier-state-summary`
  and renders without console errors
- Ambient grandma tile: renders zero state correctly when no attestations
  exist yet; populates within one accounting period after first events fire

**Risk: MEDIUM.** Trust-integration toggle flip is the highest-impact change
in this wave. Stage with feature flag to allow ON/OFF per environment until
soak-tested.

---

### Wave 7 — Chaos demo + dogfood a2o (absorbs Plan 5)

**December dispatch correction.** Exercise Package-recovery for the native build
journey. Only the optional Quilt-builds experiment requires shim dogfooding.
Record the outcome on the habit and in the recovery report. The May memory
entry below is superseded.

**Sub-plan:** `2026-XX-XX-tiered-quilt-wave-7-chaos-and-dogfood.md`

**Depends on:** Wave 6 complete

**Scope:**
1. **Live shem deployment** for Bands-3 chaos demo (per
   `project_shem_is_p2p_live_canvas`): household cluster for Matthew/Jessica/Terrance
   + shem peers for others.
2. **Three extended Plan 5 scenarios** with tier assertions:
   - Steward offline → reach breached → restitution → reach restored;
     ASSERT `tier-breach` + `tier-restitution` chain visible
   - Partition splits household; ASSERT no spurious cross-partition restitution
   - Wearable churns; ASSERT no `tier-breach` from wearable lifecycle
3. **Four new tier-specific a2o scenarios** authored as Gherkin in
   `genesis/a2o/features/storage/tiered-quilt/`:
   - `new-developer-first-cargo.feature` (the dogfood)
   - `family-cluster-resilience.feature` (grandma's photos across cities)
   - `hoarder-vs-steward-accounting.feature` (REA-math sanity)
   - `self-degraded-driver-report.feature` (transparent failure)
4. **a2o step definitions** in
   `app/elohim-app/cypress/support/step_definitions/tiered-quilt/`
   (Cypress + Cucumber, per existing patterns)
5. **Story-harvest** per
   `feedback_a2o_narrative_is_opus_work` — Opus-authored narrative tying
   each scenario to the manifesto. NO Haiku for this work.
6. **Memory anchor: sprint-result entry**:
   - Capture non-obvious discoveries (Garage→MinIO substrate correction,
     duplicate Attestation drift discovered + resolved, lamad-vs-elohim-DNA
     naming clarification, the "tier as priority on a laptop vs tier as
     hardware on a steward" Bittorrent analogy as a design pillar)
   - Anchor: `project_tiered_quilt_stewardship_landed_2026_XX_XX.md`

**Acceptance:**
- All four new a2o scenarios pass on shem
- All three extended Plan 5 scenarios still pass with tier assertions added
- Live dogfood: at least one new developer onboarded against the repointed
  quilt-s3-shim from Wave 3 — their first cargo produces the expected
  attestation chain and ambient tile within one accounting period
- Sprint-result memory entry committed
- Cross-references back to spec are accurate

**Risk: LOW.** Chaos and narrative work; mostly orchestration.

---

## §3 Parallel tracks (not waves — can run alongside)

### Track A — Driver backlog

Once Wave 2 lands, the additional drivers can be authored in parallel:

| Driver | Sub-plan | Use case | Earliest start |
|---|---|---|---|
| `LocalHardwareTieredDriver` | `2026-XX-XX-tiered-quilt-driver-local-hardware-tiered.md` | Steward node SSD+HDD | After Wave 2 |
| `PeerCoordinatedDriver` | `2026-XX-XX-tiered-quilt-driver-peer-coordinated.md` | Within-mesh peer routing via elohim-operator | After Wave 4 (needs breach detection for failover) |
| `FederatedDwellingDriver` | `2026-XX-XX-tiered-quilt-driver-federated-dwelling.md` | Cross-WAN family-cluster (grandma's photos) | After Wave 6 (full accounting + capability attestations) |
| `ExternalArchiveDriver` IPFS scheme | `2026-XX-XX-tiered-quilt-driver-ipfs.md` | Public archival option | After Wave 3 |
| `ExternalArchiveDriver` Arweave scheme | `2026-XX-XX-tiered-quilt-driver-arweave.md` | Permanent archival option | After Wave 3 |

### Track B — App-manifest evolution

The `quilt_policy` block (declared in `elohim/sdk/schemas/v1/app-manifest.schema.json` — existing source-of-truth file) gains new optional fields across waves. No new schema files introduced by this track; only field additions to the existing app-manifest schema, each governed by the wave that consumes the field:

| Wave | Adds |
|---|---|
| 1 | `default_tier_floor`, `shelve_after`, `hold_warm_min` |
| 3 | `prefer_destinations` array (URI list) |
| 6 | `cost_class_hint` (informs accounting weight selection) |

### Track C — Doc + memory updates

| When | Action |
|---|---|
| Pre-Wave 0 | Update `MEMORY.md`: correct `project_garage_sccache_substrate_2026_05_09` → `project_minio_sccache_substrate_2026_05_09`; trim MEMORY.md (currently over budget per system warning) |
| Per wave | Story-harvest at wave close (per `feedback_a2o_narrative_is_opus_work`) |
| Wave 7 close | Sprint-result memory entry (anchored under "tiered-quilt-stewardship landed YYYY-MM-DD") |
| Wave 7 close | Cross-reference back-links: spec ↔ this delivery master ↔ self-healing dataplane spec |

### Track D — CI integration

| Wave | CI change |
|---|---|
| 0 | Existing test suite must remain green through rename |
| 1+ | New sweettest scenarios added to `elohim/holochain/dna/Jenkinsfile` per-commit stage |
| 7 | Nightly chaos demo on shem added to Jenkins schedule |

---

## §4 Dependency graph

```
                  ┌─── Track A (drivers backlog, parallel from Wave 2)
                  │
Decisions ──▶ Wave 0 ──▶ Wave 1 ──▶ Wave 2 ──┬──▶ Wave 3 (shim) ─────────────────┐
   gate                                      │                                    │
                                             └──▶ Wave 4 ──▶ Wave 5 ──▶ Wave 6 ──▶ Wave 7
                                                                                  │
                                Track B (manifest), C (doc/memory), D (CI) ─────►┘
```

Wave 3 (shim) and Wave 4 (breach scanner) can run in parallel after Wave 2.

---

## §5 Acceptance gates between waves

This is the May table. For current dispatch, apply the December stations above.
The shim row governs only Quilt-builds. Pantry-acceptance replaces the last
row and uses the habit evidence and recovery reports in place of a memory entry.

| Gate | Required signal | Default action on fail |
|---|---|---|
| 0 → 1 | Zero `lamad_event_type` references in source; all Bands-1+2 tests pass | Hold Wave 1; debug rename |
| 1 → 2 | `tier_commitment_lifecycle` sweettest green; schema contracts pass | Hold; fix commitment factory |
| 2 → {3,4} | `quilt-stocked` event emitted within cadence + 1s in test; controller cadence does not regress existing tests | Hold; debug controller |
| 3 → (Wave 6 dogfood readiness) | Live dogfood: at least 3 independent developer cargo builds completed against shim with corresponding events recorded | Continue Wave 4/5/6 in parallel; defer shim dogfood until rollout matures |
| 4 → 5 | `tier_breach_detection` sweettest green; breach attestations flow to projection | Hold Wave 5; debug scanner |
| 5 → 6 | Both restitution scenarios green; no infinite retry on cascading breach | Hold; debug arbitration |
| 6 → 7 | Operator dashboard renders; ambient grandma tile populates within one accounting period | Hold Wave 7; debug shefa wiring |
| 7 → close | All four new a2o scenarios pass on shem; three extended Plan 5 scenarios pass; sprint-result memory entry committed | Address scenario failures; re-run |

---

## §6 Risk register

| Risk | Where | Likelihood | Impact | Mitigation |
|---|---|---|---|---|
| Wave 0 rename leaves dangling references | Wave 0 | Medium | Compile failures in dev branch | Single integrating PR + drift test in pre-push hook |
| sccache live repoint breaks builds | Wave 3 | High (if no feature flag) | All developer builds blocked | Feature flag + staged rollout to one workspace first |
| Trust adjustment over-aggressively decays capability | Wave 5/6 | Medium | Stewards lose tier access; commitment factory rejects too many | Tunable knob (decision-#4); start OFF in Wave 5, ON in Wave 6 with soak monitoring |
| Cascading restitution loop | Wave 5 | Low | Network saturation | Deterministic arbitration + circuit breaker; `tier-restitution-failed` attestation halts further retry |
| MinIO bucket fills | Wave 3 onward | Medium (over time) | Cluster disk pressure | Decision-#5 (lifecycle policy); 90d retention recommended |
| elohim DNA entry-type capacity exceeded | Wave 1 | Low | Cannot add `action=custody-quilt` discriminator | Audit pre-Wave 1 (decision-#6); discriminator reuses existing entry type so risk is more about coordinator zome size than entry slots |
| Coordinated dispatch with other in-flight branches | Wave 0 | Medium | Merge conflicts with EPR Phase 2B, M5 sprint, etc. | Operator schedules Wave 0 dispatch window; communicates to other active branches |

---

## §7 Memory + docs follow-on

### Memory anchors to correct or create

| Action | Anchor | Trigger |
|---|---|---|
| Correct (stale) | `project_garage_sccache_substrate_2026_05_09` → rename to `project_minio_sccache_substrate_2026_05_09`; body says MinIO, single replica, openebs-jiva PVC, bucket sccache-elohim | Wave 0 start (pre-flight discovered drift) |
| Create | `project_tiered_quilt_stewardship_design_2026_05_11.md` | Spec land (now) |
| Create | `project_attestation_dedupe_elohim_dna_canonical.md` | Wave 0 close — captures the single-source-of-truth decision for future reference |
| Create | `project_elohim_event_type_field_rename.md` | Wave 0 close — captures the rename rationale |
| Create | `project_tiered_quilt_stewardship_landed_YYYY_MM_DD.md` | Wave 7 close — sprint-result entry |

### MEMORY.md hygiene

System warning: `MEMORY.md is 34.8KB (limit: 24.4KB)`. Track C work includes a
trim pass — keep one-line index entries, push detail into topic files. Don't
defer past Wave 0.

### Vocabulary cross-link

Add to `genesis/graphos/vocabulary.md`:

- Cross-reference to this spec under the **`quilt`** + **`stock`** + **`shelve`** terms — note that the tier classes (`drawn / stocked-warm / stocked / shelved`) name REA resource states that the verbs produce.

---

## §8 P2P design gate reference

Entity classifications are authoritative in the **spec** at
`2026-05-11-tiered-quilt-stewardship-design.md` §4. Summary for sub-plan authors:

| Entity | Class | DNA | Reuses |
|---|---|---|---|
| `ReaCommitment` (custody-quilt) | A | elohim | existing `Commitment` entry type |
| `BreachAttestation` | B2 | elohim | existing `Attestation` entry type |
| `RestitutionAttestation` | B2 | elohim | existing `Attestation` |
| `HoldingsAttestation` | B2 | elohim | existing `Attestation` |
| `AccountingAttestation` | B2 | elohim | existing `Attestation` |
| `SelfDegradedAttestation` | B2 | elohim | existing `Attestation` |
| `QuiltTierState` | C | — | NEW SQLite table, operational |
| `TierTransitionEvent` (raw) | C | — | extends `economic_events` |
| `PlacementGap` (extended) | C | — | existing table |

**Zero new DHT entry types.** All notarized state composes on existing
`Commitment` and `Attestation` types via `action` / `category` /
`attestation_type` discriminators.

---

## §9 Spec-coverage self-review

This master plan covers each spec section:

| Spec § | Master plan coverage |
|---|---|
| 1 Why this spec exists | Master goal + capability bar restated at top |
| 2 Architecture | Wave 2 (TierController + drivers), Wave 6 (Angular dashboard for operator surface) |
| 3 Components | Each component table row maps to a wave in §2 |
| 4 REA event catalog | Wave 0 (rename field), Wave 1 (10 event types + 5 new columns), Waves 4–6 (5 attestation discriminators) |
| 5 Data flow (4 loops) | Loop 1 = Wave 1; Loop 2 = Wave 2; Loop 3 = Waves 4+5; Loop 4 = Wave 6 |
| 6 Error handling | Wave 4 (breach), Wave 5 (restitution + recognition), Wave 6 (trust integration toggle), Wave 7 (self-degraded a2o) |
| 7 Testing | Band 1 unit per wave; Band 2 sweettest acceptance per wave; Band 3 chaos in Wave 7 |
| 8 Delivery waves | §2 Wave portfolio (this section) |
| 9 Decisions still required | §1 gate (six decisions) |
| 10 Cross-references | §7 memory + doc updates |
| 11 Open questions deferred | Track A backlog drivers + spec §11 remain deferred |

No coverage gaps. Plan internally consistent.

---

## §10 Plan author note (superseded)

The original dispatch instruction below is historical. Wave 0 already has a plan.
Use the opening station sequence and check the existing record before claiming.

This delivery master is a **portfolio** — it sequences and gates the eight
waves but does not pre-author each wave's task-by-task TDD plan. That is
intentional: each wave's plan must be authored when the wave is dispatched,
using the locked decision-gate values + current substrate state at that
moment.

When operator signs off on §1 decisions, dispatch a **plan-authoring
session** for Wave 0 first: that session invokes `superpowers:writing-plans`
with this master + the spec as input, and produces
`2026-XX-XX-tiered-quilt-wave-0-substrate-cleanup.md`. That wave plan is
then executed via `superpowers:subagent-driven-development` or
`superpowers:executing-plans`.

Subsequent waves follow the same pattern, with acceptance gate from previous
wave required before the next plan-authoring session starts.

---

## §11 Cross-references

- Source-of-truth spec:
  `genesis/docs/content/elohim-protocol/architecture/2026-05-11-tiered-quilt-stewardship-design.md`
- Self-healing dataplane (absorbed Plans 2–5):
  `genesis/docs/superpowers/specs/2026-04-19-self-healing-p2p-dataplane-design.md`
- Sweettest harness:
  `genesis/docs/superpowers/specs/2026-04-22-sweettest-integration-layer-design.md`
- MinIO substrate runbook:
  `genesis/manifests/RUNBOOK-minio-sccache-2026-05-09.md`
- Vocabulary lock: `genesis/graphos/vocabulary.md`
- EPR substrate framing:
  `genesis/docs/content/elohim-protocol/architecture/2026-04-21-elohim-core-graph-substrate-design.md`
