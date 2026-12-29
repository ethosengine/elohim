---
id: peer-byteplane-sharding-proof-chain
title: Peer byteplane transfer and reconstruction without doorway
status: Active
class: substrate
serves: [blob-durability, dataplane-convergence]
domain: D5
sprint: verify-track
date: 2026-09-09
cites:
  - "doorway-continuity-proof-chain | Separates the native loss drill from projection failover. | sha256:b02b249aa72de892 | path: genesis/docs/superpowers/plans/2026-09-09-doorway-continuity-proof-chain.md"
  - "live-distribute-shards-household-observation-plan | Supplies the two-run attribution and placement check. | sha256:1cc01de165e2e0ef | path: genesis/docs/superpowers/plans/2026-06-26-live-distribute-shards-household-observation-plan.md"
  - "blob-custody-p3-8-1b-salvage-household-plumbing-handoff | Identifies the household label used by salvage selection. | sha256:c56746839ec07679 | path: genesis/docs/superpowers/plans/2026-06-26-blob-custody-p3-8-1b-salvage-household-plumbing-handoff.md"
  - "private-layer-blind-custody-resiliency-floor | Contributes the private recovery and handoff journeys. | sha256:1dd9950a41c2ff73 | path: genesis/docs/superpowers/plans/2026-08-09-private-layer-blind-custody-resiliency-floor.md"
  - "swarm-curve-and-blind-custody-design | Updates August identity choices and enumerates the transfer and consent checks. | sha256:ef23b30ec9b8145c | path: genesis/docs/superpowers/specs/2026-08-23-swarm-curve-and-blind-custody-design.md"
  - "custody-blob-canonical-artifact-address-design | Identifies the specific artifact role to protect. | sha256:219be16ca9d5df38 | path: genesis/docs/superpowers/specs/2026-07-31-custody-blob-canonical-artifact-address-design.md"
  - "epr-rea-valueflow-fabric | Defines the distinction between promises and metered acts. | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "artifact-custody-and-reciprocal-compute-plan | Separates operator identity from the cold restore and settlement checks. | sha256:c22f9341b1c36245 | path: genesis/docs/superpowers/plans/2026-12-26-artifact-custody-and-reciprocal-compute-plan.md"
---

# Can another steward restore the release?

At `2ac0b4b36d` a developer can identify a published binary and ask which
devices report holding it. A steward still needs to answer a different question.
If one household disappears, which parts of this release and its fallback can a
cold reader recover, by when, and under whose current promise?

This is the foundation pass for the [quilt delivery master](2026-05-11-tiered-quilt-delivery-master.md).
Read the original September cases at the end for their history. Their six positions
stay intact. The named checks below govern new work. Earlier verdicts stay on
their original addresses. Mapping them to named commitments needs a steward ruling.
The two [baseline](../sprints/task-quilt-baseline-brief.md) and
[coverage](../sprints/task-release-coverage-brief.md) briefs describe the checks. Dispatch the baseline first. Release-coverage waits
for Collection-health.
This pass created no claim, fulfilment or acceptance.

## December 28 evidence

Run `epr bin status --tool epr --json` on the observing device. Match `head`
and `resolvedCid` to candidate `cid` values. For every entry in each candidate's
`bins`, run `epr artifact holders --output <cid> --min 2 --json` in the main
checkout. Two is a sensitivity check for a single loss, not an adopted floor.

| Observed root | Source | Recorded holders of epr | Recorded holders of bin-launch |
|---|---|---|---|
| Local head `bafyreic5hn262kubqqrrfpwkjz2uvwpxe7mexpteqqg4dgeq6wyzi2r4wi` | `fac64258`, local gate | 1 local | 1 local |
| Session pin `bafyreicx5qbcrp7y5ujuduzxnbmfuc74lhinqj3a7agro3q3zejjtybrb4` | `b7c5725d`, sibling | 1 remote | 1 remote |

The pin is a comparison sample. No one elected it as a rollback in this exercise.
The four outputs were distinct. There was no loss injection, download or independent
possession probe. A device absent from this observation might still hold bytes.
`elohim/eprfs/epr-cli/src/artifact/custody.rs` lines 257–381 fold claims by
key, output or family. That lookup alone cannot walk every release dependency,
attribute physical storage or qualify a second household. Retain the K5 result
and the [December cold restore](2026-12-26-artifact-custody-and-reciprocal-compute-plan.md).
`runtime-upgrade-propagation/F5` and `workspace-device-arrival/DoD-1` supply
tool release and follow evidence. Recheck a locally built follow separately under
`backlog:steward-device-arrival-open-items/row-249`. Neither sampled source was that case.

## September 9 source and positional history

**Historical cases only.** The [current dispatch sequence](#one-object-one-obligation)
follows these six entries to preserve their positional addresses. Use the current
per-stripe fixture and the named stations below for new work.

<details>
<summary>Original transfer, loss and scheduling checks</summary>

Continue the byte-durability station named by the doorway continuity chain, at the
peer-hoster seam. Use the existing development valueflow recipe and blob-durability
habit. Peer retries, transport selection and shard-holder rotation exist; their
presence does not prove cold reconstruction after losing the ingest peer.

- [ ] A real shard from a 68 MiB RS-4-7 artifact crosses both permanent peer transports within an explicit bounded frame budget, with byte identity and oversize refusal verified.

The encoder emits 17 MiB shards, while targeted libp2p blob responses and Iroh shard
frames default to 16 MiB. Repair the transfer contract without changing the existing
RS geometry, globally widening unrelated protocols, or equating local upload success
with replicated durability. Preserve existing wire variants, custody checks and hash
verification. Test real encoded bytes through the codecs, including old wire shape
compatibility and oversized frame prefixes refused before allocation. A larger bounded
frame only closes this station; it is not arbitrary-size streaming or negotiated QoS.

- [ ] After real acknowledged shard placement, a cold surviving storage peer reconstructs an identical RS artifact while the ingest holder is unavailable, without using doorway or a complete local copy.

Extend app-blob-heal-on-read.feature. Generate run-specific bytes and ingest once via
the existing interface. Require seven distinct shard indices, a survivor union of at
least four, each survivor locally below four, and no complete-copy shortcut. Inventory
must use local-only shard presence checks, never healing GETs that prime the fixture.
Actual custody and transport bindings must support placement; seeded manifest rows
are not evidence. Own the fault with the mesh berth and process lock, restore in
teardown, record the serving peer/transport and exact digest. Three colocated peers
prove process loss only, not physical household diversity, private-note recovery or
seven-hub durability. Refuse an unsuitable fixture before faulting it.

- [ ] Peers transfer artifacts larger than one admitted frame using bounded chunk or stream work, preserving custody and integrity across interruption and retry.

This successor requires a compatible transfer design. The existing Iroh BLAKE3 stream
store is distinct from SHA256 shard storage and cannot silently replace it. Both
libp2p and Iroh remain supported. A frame budget protects memory; it must not become
an undocumented whole-file limit. Keep this obligation open after the bounded repair.

- [ ] Archive replication yields to interactive pantry and stock reads under each peer's declared runtime budget, with throttling distinguished from unavailability.

Operator direction: EPR purpose and custody context must support inclusive laptop,
household-hub, storage and serving participation. Inspect existing tier and scheduling
policies before adding any surface. Runtime capacity advertisements are evidence for
selection, not authority over another peer's budget or consent. Link the smallest
missing negotiation/scheduling station to existing policy rather than inventing a
parallel configuration hierarchy. This is an unfulfilled successor, not a claim that
raising a frame cap delivers scheduling or capacity-aware load balancing.

- [ ] Real-time voice and video retain their declared latency and jitter budgets under competing archive traffic when the network supports QoS, with honest fallback on networks that do not.

Backlog note requested by the operator, 2026-09-09: investigate network QoS separately
from application transfer scheduling. Reuse EPR application purpose and ark/device
context to distinguish latency-sensitive streams, interactive pantry/stock reads and
background archive replication. Evaluate transport scheduling and optional DSCP/router
integration without assuming markings are honored across a WAN. Each peer controls
its resource budget; a remote priority claim grants neither unlimited capacity nor
authority to starve other participants. Before delivery, measure latency, jitter,
loss and bulk-transfer progress under contention on supported and unsupported paths.
Keep this successor open until the capability and fallback are actually verified.

Read-only inventory, 2026-09-09: existing node registration and NodeShape declare
device capacity; ReplicatesDwelling and commons commitments carry scope/capacity/rate
bounds. services/replication_prioritizer.rs supplies High/Medium/Skip but the P2P
receiver currently shares one semaphore, not deadline or bandwidth lanes. Reuse these
inputs for an ephemeral admit/defer/refuse decision before existing BlobSwarm and
acquisition executors. services/conductor_admission.rs provides a local precedent
for background yielding. PeerCapabilityFlags names traffic_class/current_load as an
additive evolution point; current load and bandwidth reports are incompletely wired.
The source audit found no DSCP/socket priority setting or fetch-carried deadline.
Network markings should derive from admitted purpose, never an untrusted urgent label.

- [ ] A connected ingest peer can resolve the other consenting peers' current custody scope, availability and transport identity before assigning them real shards.

Chain / between peer connectivity and acknowledged placement (gap2) / missing node:
authoritative eligibility converges across peers. Read-only owned-mesh observation
2026-09-09: all three direct storage APIs answer and report two connected peers, but
each local projection contains only its own human, availability and active commons
provider. Transport bindings alone do not supply custody consent. Probe the existing
authoritative convergence path and require the selector to see actual consenting
remote providers; do not insert fixture rows or author commitments on their behalf
to manufacture a green recovery result. This prerequisite is open pending diagnosis.

P2P design gate for the first station: transfer buffers and limits are Ephemeral C,
reconstructed per request from existing runtime configuration. Content retains its
content-derived address; legacy SHA256 shard keys remain an internal compatibility
boundary, not newly named CIDs. No new DHT entry, coordinator function, signal, table,
Automerge document or HTTP route. DNA-hash-neutral; zero added heads at seed/year one
and zero added quiesce work. Existing notarized content and custody authority stand.
All four network stages retain authorization and integrity floors; neither is priced
away. Transport affinity remains auto across permanent libp2p and Iroh implementations.

Concern answers before implementation: C0 answered by locating the mismatch in byte
transfer, not notary/head truth; C1/C2/C9/C13 n-a because no authority, lineage or role
is created. C3 partial until supported-size transfer and exhaustion checks pass;
C4 partial until oversized transfers return honest errors; C5 answered because peer
capability is not authority; C6a partial until allocation and serialization bounds
are tested; C6b answered by immutable hash-addressed retries. C7 partial until actual
transfer succeeds, C8 partial with explicit errors and test witnesses, C10 partial
until old/new wire compatibility tests pass, C11 partial until peer-imposed bounds
are respected, C12 answered by retaining shared ShardService custody checks, C14
partial with witnessed residuals and the larger-transfer successor above. Register
any new Rust decision point with these concern answers and actual contract tests.

</details>

## One object, one obligation

- [ ] **Object-floor** — A steward can tell which custody target governs each object (serves blob-durability)

- [ ] **Holder-independence** — A reader can distinguish independent custody from devices sharing one failure domain (serves blob-durability)

- [ ] **Collection-health** — A collection names the exact leaves below their custody targets (serves blob-durability)

- [ ] **Release-coverage** — A reader can name every underprotected object in a release and its rollback (serves blob-durability)

These split `backlog:arch-dataplane-refactor-backlog/row-23`. The first check
also covers `backlog:resilience-tier-content-declared-floor`. Hold reach constant
while varying the promised resilience. Storage salvage compares `target_replicas`
in `src/reconcile/custody.rs`. `src/p2p/mod.rs` defaults to two.
`elohim/elohim-settings/src/config.rs` declares a separate eviction minimum of two.
Trace its live consumer before calling it enforced. `src/services/distribution_view.rs`
uses reach, while `src/graph_views/shefa/distribution.rs` has a literal seven.
Verify which readers run on the tested build. A shard count and a holder floor
have different units. The five-holder benchmark remains a comparison until ruled.

The [June salvage handoff](2026-06-26-blob-custody-p3-8-1b-salvage-household-plumbing-handoff.md)
led to the humans join in `services/salvage_commitment_author.rs`. A label helps
choose a peer. It cannot establish independent physical storage. Start with two
hosts sharing one disk and a third of unknown placement. Reuse `src/recursion.rs`
for the collection comparison. Count verified bytes once at each physical store
and report a deficit for every affected parent.

## Make the loss test describe today's bytes

- [ ] **Stripe-fixture** — The source loss drill measures every stripe of a real artifact (serves blob-durability)

- [ ] **Shard-eligibility** — An ingest peer can identify other consenting providers before placement (serves blob-durability)

- [ ] **Shard-placement** — Two consecutive placements show independent providers receiving real shards (serves blob-durability)

- [ ] **Shard-cold-restore** — A cold peer restores exact bytes after the ingest peer disappears (serves blob-durability)

September case 1 has an approved positional review. Preserve its frame-budget
regression. The current `tests/blob/shard_frame_budget.rs` lines 156–171 and
`src/sharding.rs` use up to 16 MiB per stripe and four data plus three parity
indices per stripe. For 68 MiB the first four stripes each have 4 MiB shards.
The final 4 MiB stripe has 1 MiB shards. The case at
`genesis/a2o/features/resilience/peer-byteplane-reconstruction.feature` and
`genesis/a2o/steps/mesh/rs-source-loss-reconstruction.steps.ts` lines 165,
418, 538 and 627 still assume the older seven 17 MiB layout. Change the probe
before drawing conclusions from case 2. Compare the same byte CID at completion.
For each stripe require at least four distinct indices across the survivors,
fewer than four on each survivor, and no complete cached or local copy.
A fixture with four indices on each full stripe and only three on the tail must fail.

Case 6 is the other prerequisite. The old drill found two connections and no
eligible remote provider. Recheck current signed offers before inferring the cause.
Case 2 needs an acknowledged placement in its own run. It need not wait for
the [June attribution study](2026-06-26-live-distribute-shards-household-observation-plan.md)
to finish its two-run comparison. For that study reuse the three-copy drill Given
from `backlog:2026-08-23-seed-custody-coverage-for-drill-content` and compare
the role placement against `backlog:2026-08-23-placement-keeps-data-shards-diverse`.
Investigate seed keys or fan-out only on a measured miss. Keep CI cadence with
the operator.

## Discover and move the right bytes

- [ ] **Shard-membership** — A receiver can attribute a verified shard to its manifest, stripe and index (serves blob-durability)

- [ ] **Shard-inventory** — A peer can discover which stripe indices a holder can serve (serves blob-durability)

- [ ] **Shard-locations** — An obsolete location cannot inflate the reported coverage of a replacement (serves blob-durability)

- [ ] **Local-recovery** — A peer can distinguish stored chunks, recoverable shards and a verified whole object (serves blob-durability)

- [ ] **Shard-stream** — A receiver can resume an interrupted multi-stripe transfer within budget (serves blob-durability)

- [ ] **Swarm-curve** — A reader can measure recovery as the number of useful sources changes (serves blob-durability)

- [ ] **Archive-yield** — An interactive draw stays responsive while archive replication runs (serves blob-durability)

Follow [the August swarm design §§9–10](../specs/2026-08-23-swarm-curve-and-blind-custody-design.md)
against the current stripe layout.

| Earlier promise | What to retain and what to test next |
|---|---|
| S0-a through S0-c | Keep the final byte check in `p2p/blob_swarm.rs`. Exercise a mismatch. `p2p/shard_protocol.rs` carries bytes by CID. Verify the manifest association before counting a stripe. `VerifiedPantry` checks bytes, while `unstriped_units` excludes striped payloads. Test which copies are actually recoverable in Local-recovery. |
| S1 and S4, `backlog:2026-08-23-shard-level-inventory-gossip` | Paging in `p2p/inventory_gossip.rs` does not tell a requester which indices survive. Compare per-index updates with a full inventory after a dropped update. |
| `backlog:orphan-shard-location-hygiene-sweep` | Shard-locations measures superseded rows independently of gossip. Rehearse before removing any rows. |
| S5, September case 3 | Use the bounded striped profile and its 454 MiB reconstruction test. Test interrupted transfer on both transports. Treat a different coding profile as a separate compatibility decision. |
| S3, S6 and T2, `backlog:2026-08-23-swarm-parity-aware-completion` | Measure useful sources per stripe, including scarce data and parity on each transport and dual mode. A faster run must still return verified bytes. |
| September cases 4 and 5 | Archive-yield measures local scheduling. Network voice and video QoS remains a separate operator investigation. Reopen with an agreed latency and jitter budget and a network where marking and fallback can both be measured. |

`backlog:chunked-blob-over-16mb-not-durable-mesh-repro` has a local restart
result. `backlog:blob-put-large-body-shard-verify-drop` has the large PUT result.
Retain the fresh prologue forwarding check with Shard-placement. Neither proves
recovery after the ingest peer stops.

## From a recorded action to a countable service

- [ ] **Salvage-activation** — A consenting replacement can distinguish a proposed pledge from active custody (serves blob-durability)

- [ ] **Grant-lifecycle** — A cold reader can establish the standing of a grant at service time (serves dataplane-convergence)

- [ ] **REA-routing** — A recovering peer can tell which authority can supply each missing commitment (serves dataplane-convergence)

- [ ] **REA-divergence** — A peer stops repeating an unresolved lookup and can recover when evidence arrives (serves dataplane-convergence)

The [July custody address design](../specs/2026-07-31-custody-blob-canonical-artifact-address-design.md)
and `backlog:2026-07-30-blobhash-serverblobhash-duality-canonical-join-key`
establish the artifact role as part of the join. Keep the byte CID contract in
`elohim/epr/src/cid.rs` and `tests/blob/seed_e2e_dual_address.rs`. The old
`backlog:2026-08-04-dual-address-blob-router-unmanifested-blake3-400` does
not justify reintroducing retired spellings.

Preserve the first producer in `backlog:2026-07-30-custody-blob-first-commitment-auto-producer`.
Its residual concerns salvage. The author calls create at
`services/salvage_commitment_author.rs:180`, the coordinator starts at
`content_store/src/lib.rs:17036` in state `created`, and
`services/custody_facing.rs:280` counts active pledges. No activation was
demonstrated on that path. Trace it before adding a second writer. Exercise
two artifact roles under one content ID in `services/rea_commitment_service.rs`.

| Producer and earlier ask | Consumer and release test |
|---|---|
| `dataplane-convergence/Grant-lifecycle` · `backlog:commitment-read-fallback-created-at-is-projection-time-2026-09-11` | `consuming-apps-serve-never-control/Pantry-receipt` needs witnessed standing at service time. `services/commitment_read_fallback.rs` documents the missing lifecycle read. Reject credit on unresolved history. |
| `dataplane-convergence/REA-routing` · `backlog:rea-inventory-advertises-rows-of-another-notary` | `dataplane-convergence/REA-divergence` needs a correctly routed miss. Reproduce the October 13 residual separately from the corrected notary filter. |
| `dataplane-convergence/REA-divergence` · `backlog:rea-stream-no-divergence-adjudication-drain-path` | `blob-durability/Shard-eligibility` should surface missing authority rather than infer consent. Exercise late recovery in `p2p/projection_reconcile.rs`. This is a fault case, not a wait on the healthy path. |
| `blob-durability/Salvage-activation` | `blob-durability/Quilt-repair` needs a successor whose promise is valid and whose bytes verify independently. |

Keep the [EPR-REA fabric](../specs/2026-07-18-epr-rea-valueflow-fabric-design.md)
tests in `elohim/epr-rea/tests/fabric.rs:681,792` for scoped replay and overlapping
intervals. Pantry-receipt, Steward-account and Commons-mirror own verification,
principal attribution and reconciliation respectively. A matching fold does not
authorize a payment.

## Custody without a right to read

- [ ] **Reader-standing** — An authorized reader can recover a private replica after a legitimate key change (serves blob-durability)

- [ ] **Storage-consent** — A provider can consent to storing opaque bytes without gaining read permission (serves blob-durability)

- [ ] **Blind-restore** — A household restores private content without granting custodians permission to read it (serves blob-durability)

- [ ] **Custody-handoff** — A steward can end a pledge without silently losing the last protected copy (serves blob-durability)

- [ ] **Withdrawal-propagation** — A withdrawal reaches the serving peer and its public projections (serves blob-durability)

The [August 9 private plan §§6–10](2026-08-09-private-layer-blind-custody-resiliency-floor.md)
and the August 23 design §§5–7, 9 cover one journey. Use
`backlog:arch-confidentiality-plane-backlog/row-9` for the later decisions on
reader identity and bound envelopes. Leave social recovery and release policy
to the council. The in-process tests in `services/private_replica.rs` exercise
the reader and custodian distinction. Verify that distinction across the real
storage boundaries before claiming the household outcome. Exercise both a
scheduled handoff and immediate withdrawal. For S0-d and
`backlog:security-doorway-blob-pantry-ungated`, preserve the credentialed
request exclusion at `doorway/doorway-service/src/routes/storage_proxy.rs:403`.
Check private bodies and retraction across caches with Withdrawal-propagation.
No private rollout is authorized here.

## Proof and ownership

Paths beginning with `src/` or `services/` above refer to `elohim/elohim-storage`
or its source tree. Run `just gate elohim-storage` for the native storage changes,
`just gate eprfs` for the holder reader and `just gate elohim-epr` for the EPR
and REA folds. Use the A2O project for the fixture. Household tests need the
verify lease, a suitable cast and the named scenarios. Keep the measured
failure domain in every report. The checks here are source comparisons and
a read-only holder sample. They grant no live, mesh or fleet verdict.

The delivery master includes these same stations. Same-habit dependencies use
`After`. Cross-habit handoffs and backlog addresses are review references.
The installed CLI cannot write `satisfy` links. No historical intent was closed.
