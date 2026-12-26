---
title: Artifact custody and reciprocal compute
id: artifact-custody-and-reciprocal-compute-plan
status: active
class: architecture
date: 2026-12-26
steward: human:matthew
serves: [blob-durability]
cites: []
tags: [artifact-store, resiliency, stewardship, compute, reciprocity]
---

# Artifact custody and reciprocal compute

A build succeeds and its publisher goes offline. Can a reader recover the release,
identify who stands behind the surviving copies and account for the resources used?

[F6 in the native CI/CD plan](2026-10-29-native-dev-tooling-over-peers-plan.md)
asks who can witness a build. These three follow-up stations use the same principal
resolution and leave the F6 acceptance criteria unchanged. Identity and recovery
rules stay with `root-held-by-network`. The examples exercise the resiliency saga.

**Landing order.** The service calculation below was rehearsed against
`self/stewarded-pantry-1226` at `947d7b545175`. Before landing this work, verify
that the pantry fold and its receipt tests have reached dev. Recheck the rehearsal
against the landed version. The local fixture establishes no deployed capability.

- [ ] **Steward-account** — A peer can distinguish the steward behind a delivery from the people modeled by a simulation (serves blob-durability)

**One delivery, two readings.** On the present commons surface Matthew operates the hardware.
A simulated grower on one of his machines can serve a real release to someone else. The receiving
peer can verify the bytes and the service without believing that the grower is a second human.
Apply A5 of the steward-space design and the following checks to the same output and time window.

| Question | What a peer may rely on | What stays inside the exercise |
| --- | --- | --- |
| Who supplied the service? | Resolve the serving device at the time of the act to its accountable steward under the space's standing and delegation rules. Count that principal once across devices. | The grower and the relationships that motivated the work, scoped to this exercise. |
| What was spent? | All real work consumes the operator's applicable compute, storage and transfer limits, including rehearsals, failed work and retries. | Hypothetical budgets, transfers and settlements. A simulated grant cannot spend a real allowance. |
| Who receives credit? | For one qualifying service, allocate once between Matthew and the protocol commons under the applicable agreement. Preserve the original builder separately. | The same event can illustrate a different allocation among the characters. It cannot settle a second time. |
| What survives? | Report observed holders, accountable stewards and independently evidenced failure domains separately, with freshness and unresolved coverage. | Report the scenario, assumptions and modeled outcome separately, even if its byte transfer was real. |

The operator is a responsibility, not a hard-coded name. Resolve the device through its authorized
steward space. A persona, display name, content maintainer, bare device key or permission to act
for another person cannot establish an independent principal. Use F6's whole standing read for
independence. If the link is unresolved, preserve the measured work and its uncertainty, withhold
individual settlement and independence credit, and keep the resource bounds in force. A missing
allocation rule leaves the split pending. A pool capacity limit supplies no payout percentage.
The commons can receive a share without becoming a second custodian or witness.

A peer should be able to read **observed** and **modeled** side by side, with the scope, time,
basis and limits of each reading. Missing provenance stays **unresolved**. Never sum the columns.
A real reader may see one steward and no independent external steward while a fixture models two.
A simulated identity does not become a real payee when someone later enrolls with the same name.
Leave the historical exercise intact. Subsequent acts require that person's own standing and consent.

**Shared spaces of play.** Two real stewards may each opt a bounded part of their available capacity
into a shared exercise. Their communities can exchange permitted work there. Each steward keeps a
separate outer budget across all their scenarios and devices. Membership in the game confers no
right to serve another space's bytes. If a steward leaves, stop new draws on that grant, retain the
record of completed service and re-evaluate actual coverage. The simulated story can continue on
remaining volunteered capacity. A hypothetical replacement never closes a real shortfall.

**Read the cost at the boundary.** For a draw within one steward's devices (`trustful-self`) or
between consenting stewards (`trustful-declared`), reuse a verified method and stable authorization
evidence only while its scope, head, epoch and validity still match. Recheck withdrawal and current
standing at the act. The public transport classification alone proves neither relationship.
Verify the received chunks and final output on every new draw. Transfer, disk and contention cost
real resources per byte or job. Use spare capacity for background repair without displacing a
person's foreground work or the operator's recovery reserve. Keep the exercise's references and
activity in its own space even when the bytes are commons. Aggregation costs a local join, but
a peer can learn the permitted totals without a cross-space roster or a list of readers.

**Integration gap.** Between a completed `ServedDraw` and a steward's accountable service is a
scoped reconciliation of the serving and receiving evidence. Demonstrate that the two observations
and a replay describe one delivery, that a second actual delivery remains distinct, and that a
local cache hit adds no remote work. The local `Use` has no crossing measure. Do not export it
as a public activity log. A peer-readable aggregate still needs a governed basis. This work adds
no wire format, public head, DNA entry, identity rule or payment rate.

- [ ] **Independent-restore** — An admitted reader restores the release after a steward and the forge go offline (serves blob-durability)

**Follow one release.** Give the reader the admitted head and policy epoch, then remove the
origin and its whole failure domain. Start with an empty store and browser cache. Compare the
result with the expected output CID and method, and restore the pinned source tree and build
inputs too. Record a miss for anything that still needs a hosted origin. Keep the election fixed
during repair. Re-establish custody before claiming the release can survive the next loss.

| Boundary | What can be checked today | What the check leaves open |
| --- | --- | --- |
| Browser | `app/elohim-app/src/apps-sw.ts` verifies the archive before extraction. A peer's single extracted file can be served without being cached. | An evictable cache and a file response establish neither a durable replica nor consent to serve. A private request for public bytes stays private. |
| Native store | `eprfs-peer/tests/support/custody.rs` draws the method and chunks, installs, records custody separately, shuts down the original holder before the second serves, and checks a cold restore. | Three devices in one fixture roster cannot show survival of the loss of their steward. The test supplies the holder address. Discovery from an admitted head remains to be shown. |
| Network | Lamad's `content_store_integrity` declares the commitment, manifest and shard location. `content_store` registers a manifest or location and returns an action hash alongside the entry. The client verifies bytes by byte CID. | A location or a device in `epr artifact holders` is a claim. Require an active commitment, a fresh verified draw from that holder and an independent read of who bears the loss. |
| Observer | `custody_facing.rs` classifies evidence. The operational weave counts fresh observations, unknowns and losses. | Counting shard rows cannot establish whole-release recoverability. Exercise the loss named in the policy, including correlated losses. |

For two whole copies tolerating one household loss, require two consenting, independently
backed households and verify recovery from either. Two stewards under one roof still share that
risk. For coded data, remove each tolerated failure set and check that enough distinct shards
of **each** object remain for its manifest's decoding threshold. Report principal diversity,
failure domains and reconstructability separately. Expired or missing evidence cannot establish
coverage. A fresh refusal to serve and an unreachable peer have different meanings.

Run the native regression with `just gate eprfs`. Its fixture has no added notarization cost.
The wider acceptance cases in `genesis/a2o/features/storage/artifact-custody.feature` remain
`@wip`. They extend the observation in resiliency chapter 7 and the policy check in chapter 12.
The existing household result for `blob-durability` cannot close these new stations.

- [ ] **Commons-mirror** — A third party can reconstruct the REA valueflow for a bounded service on the commons (serves blob-durability)

**Start with our own compute.** A bill of sale is one aggregate view of the network's
REA events. For a single build, ask what the network executed, retained and served for
itself. Resolve each obligation against its own commitment. A second use of the result
can add a delivery without adding an execution. Run the same reading between peers,
then for a GitHub project using the commons as an artifact mirror. A gateway must show
its delegation. Identify the contracting receiver separately from the fetching device.
Keep one calculation across transports. The terms can express a price in resources.
Leave fiat amounts and token amounts outside this view.

**Reciprocal service.** Read the bill of sale or settlement (BOS) in both directions.
If A promises B ten CPU-seconds and B promises A 60,000 byte-seconds of retention,
five CPU-seconds and all the retention leave A owing five CPU-seconds and B owing
no retention. Show both commitments and their evidence. Only the parties' agreement
can specify exchange terms. No global conversion or net scalar follows from this fold.

Keep available stock, reserved capacity, measured use and accepted service distinct.
A 100-byte allocation held for 600 seconds uses 60,000 byte-seconds. Releasing it
restores capacity and preserves the historical use. Report bandwidth as a rate and
transfer as bytes. Keep elapsed time, CPU time and accelerator time distinct. A generic
compute total must not duplicate its component measurements. Show failed work in
operator usage even when a promise remains open. Leave unmeasured quantities unknown.

Use the same questions inside an exercise. Scope reciprocal fixture promises to that
exercise and show their modeled status. Only authorized real commitments can bind the
responsible stewards. At an external boundary the parties can reference the agreed BOS
in a separate fiat contract without changing the underlying observations.

**Reuse the pantry fold.** The stewarded pantry rehearsal at `947d7b545175` provides
`elohim/epr-rea/src/fold.rs::metered_service`. Supply verified service receipts and
the commitment version active at service time. Verify provenance, standing, process,
quantity, unit and grant history upstream. Check the provider's operations across grants
before slicing by window. A conflicting retry refuses the total. Report incomplete
history as a gap. Never promote a local Use or an external claim to DeliverService.
Derive report lines from the fold by commitment and resource. Do not write the totals
back as events. For example, five observed CPU-seconds against a promise of ten leave
five outstanding. Wall time alone cannot establish CPU use.

**Fixture reading, 26 December 2026.** The same fold ran separately for network use,
a peer and a mirror with supplied evidence. These are alternative runs, never additive.
Each run used an active grant spanning both hours, a custody check at 10:00 and a
transfer completing exactly then. Reversing and replaying receipts preserved totals.
Conflicting copies of one operation were refused. An unrelated local Use of 100 bytes
contributed zero accepted delivery. No live meter, signature or external service was used.

| Commitment | 09:00–10:00 UTC | 10:00–11:00 UTC | Whole window | Outstanding |
| --- | ---: | ---: | ---: | ---: |
| Execution, 10 CPU-seconds | 5 | 0 | 5 | 5 |
| Retention, 60,000 byte-seconds | 30,000 | 30,000 | 60,000 | 0 |
| Delivery, 100 bytes | 0 | 100 | 100 | 0 |

**Apply the same lens to a mirror.** Use a disposable origin and a bounded grant covering
only redistributable material.

1. Name the authoritative refs. Import the reachable Git objects, pinned submodules,
   large-file payloads, declared inputs and outputs. Report gaps separately for a binary
   download, a source restore and a reproducible build. Use repository operations for
   history, the native store for bytes and Rakia for the plan of a requested build.
2. Stop the origin. A cold reader verifies the revision, dependencies and release CID.
   Report the actual backing under `blob-durability/Independent-restore`. On reconnection
   preserve both tips of a divergent ref and pause its replication for reconciliation.
   The maintainer keeps authority here. For Elohim's own repository test the reverse
   direction separately under F3, with the native head and a fast-forward GitHub mirror.
3. Replay the evidence below from each side. Compare totals and explain each difference
   by its supporting event or missing observation. No access to private fixture rosters,
   unrelated reader histories or a billing system should be needed.

**Fold at the network edge.** When reading a Shefa EconomicEvent, resolve
the agreement and version through realizationOf and the promised work through fulfills.
Group inputs and outputs by process. Preserve the event identity, action, resource or
specification, provider and receiver, accountable operator at the time, scope, grant,
timestamp and duration, quantity and unit, method version, result and supporting evidence.
Keep effort separate from delivered quantity. Record the evidence cutoff for each reading.
Treat missing links as unresolved. The native draw alone cannot supply all these facts.

| Primitive | Evidence to reconcile | What stays separate |
| --- | --- | --- |
| Retention | Integrate verified covered bytes over time in byte-seconds by agreed redundancy class. Deduplicate identical operations and refuse conflicting or overlapping intervals. | Promised coverage, gaps, browser caches and incidental copies. |
| Transfer | Match served bytes to verified receipt of the requested content under one delivery identity. | A partial attempt consumes capacity. A local hit adds zero remote bytes. |
| Execution | Link measured effort such as CPU-seconds to the requested method, inputs, actual run and output. | A Rakia plan or reused output adds zero executions. Failed effort can still be measured. |

Use UTC windows including the start and excluding the end. Intersect duration evidence with
the window and grant. Require valid possession checks bracketing each custody segment,
including a boundary check for adjacent hours. An expiry-time check is too late. Leave
unsupported segments unresolved. Assign a
completion once at its observed time. Keep out-of-scope work visible to the operator.
Match both observations of one act once, including retries of the same receipt. A second
delivery of the same CID has its own identity. Apply linked corrections as of the cutoff
and preserve the earlier reading. Keep disputed, incomplete and unmeasured quantities apart
from accepted fulfillment. At a fixed cutoff adjacent windows must reconcile to their union.

**Independent calculation.** On the provider's device, fold the authorized evidence
in time order. On the receiver's device, start with an empty projection and fold the
same evidence in reverse order. Neither device receives the other's totals as input.
Compare the ordered lines, outstanding commitments and exceptions at the agreed cutoff.
Require zero differing lines. Repeat with a receipt withheld on one side and require
the discrepancy to name the missing evidence. Distinct calculations alone establish
no additional steward or failure domain.

**What the parties keep.** Identify the agreement version, UTC window, evidence cutoff,
fold version and authorized evidence set. For each commitment show the provider, accountable
steward, receiver, process, object CID, primitive, accepted quantity, unit and supporting
references. State the remainder, disputed quantities and gaps separately. Reproduce the
same ordered lines and totals from either end. Each party can attest to that same report
independently. Show whose acknowledgment is present or missing. A computed report alone
does not establish mutual acceptance, payment, ownership transfer or a change of release head.

Apply the operator and commons attribution once under the applicable rule. Leave a missing
split pending. Modeled shares stay in their exercise. Actual use still counts against the
operator's limits. Keep the reading private between authorized parties with zero added
public heads. No raw reader log crosses the boundary.

**Current limit.** In `eprfs-peer/src/blob_mount.rs`, `ServedDraw::use_event` sets the
requesting device as receiver. In `src/local_blob.rs`, `custody_use_event` records quantity
in bytes with no process and an empty fulfills list. Those facts support a local observation.
The contract, principal bindings, matching receipt and acceptance still need independent
evidence. Show a pending line when those links are missing. Never manufacture them from
a CID, a device address or the transport.
