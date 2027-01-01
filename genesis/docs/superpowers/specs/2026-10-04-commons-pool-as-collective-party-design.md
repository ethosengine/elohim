---
title: A commons pool is a collective that is party to its members' commitments — the missing node under shared data, shared inference, edge serving and edge compute
id: commons-pool-as-collective-party-design
status: Draft
class: architecture
serves: recall-reaches-authority
date: 2026-10-04
context-tier: disclosed
steward: human:matthew
graduation-trigger: one pool exists on the household mesh as a Collective with a pool resource, two members have contributed storage or compute to it through commitments that name the collective, a third member has drawn from it, and removing every pool holder leaves each member's own things readable
cites:
  - genesis/research/commons-data-pools-hot-path-and-external-tooling-2026-09-11.md
  - "memory-search-scale-three-seams-design | Memory, search and scale | sha256:c119695543a2854f | path: genesis/docs/superpowers/specs/2026-09-12-memory-search-scale-three-seams-design.md"
  - "elohim-seam-map-concern-routing | The Elohim Seam Map | sha256:7ea7563016174974 | path: genesis/docs/content/elohim-protocol/architecture/2026-06-21-elohim-seam-map-concern-routing.md"
  - "hardware-providence-commons | Hardware Providence | sha256:17e52609abf5f92a | path: genesis/docs/content/elohim-protocol/hardware-providence-commons.md"
  - "elohim-protocol-manifesto | manifesto | sha256:bdfd593210e7fea0 | path: genesis/docs/content/elohim-protocol/manifesto.md"
  - "values-forward | values-forward | sha256:0bfa006fd772f7d9 | path: genesis/docs/content/elohim-protocol/values-forward.md"
  - "private-thought-governed-fruit | private-thought-governed-fruit | sha256:2945eb608257be1e | path: genesis/docs/architecture/private-thought-governed-fruit.md"
  - "swarm-curve-and-blind-custody-design | The swarm curve and blind custody | sha256:ef23b30ec9b8145c | path: genesis/docs/superpowers/specs/2026-08-23-swarm-curve-and-blind-custody-design.md"
  - "compute-envelope-tevah | Tevah | sha256:d427a367f3b01a6e | path: genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md"
  - "eprfs-witnessed-interaction-primitive | The eprfs Witnessed-Interaction Primitive | sha256:6a24773ffd7b83f4 | path: genesis/docs/superpowers/specs/2026-07-15-eprfs-witnessed-interaction-primitive-design.md"
  - "working-version-sdk-standard-design | The working-version standard | sha256:b323e209c972831d | path: genesis/docs/superpowers/specs/2026-10-04-working-version-sdk-standard-design.md"
  - elohim/holochain/dna/imagodei/zomes/imagodei_integrity/src/qahal.rs
  - elohim/holochain/dna/mishpat/zomes/mishpat/src/commitments.rs
  - elohim/elohim-storage/src/api/compute_grants.rs
  - elohim/elohim-storage/src/services/constitutional_ratio_registry.rs
  - elohim/elohim-storage/src/recursion.rs
---

# A commons pool is a collective that is party to its members' commitments

This is a design, not a build order. It graduates the research capture
`commons-data-pools-hot-path-and-external-tooling-2026-09-11.md`, which already inventories what
exists, lists what must be built, names eleven risks and surveys the field. This document does not
repeat that. It decides the one primitive the capture recommends, runs the design gate on it, and
adds the contract a pool owes to the people whose devices carry it.

Terms this leans on, and where each is defined: *reach* (how far a thing may travel, `private` to
`commons`) and *standing* in `glossary.md`; the entity classes (Notarized, Linked, Private,
Attested-Private, Ephemeral), the head-plane cost line and the numbered hard boundaries in the
`p2p-design-gate` skill and `private-thought-governed-fruit.md` §4; the concern classes (C0–C14)
in `.claude/epr-meta/concerns.yaml` and `policies.yaml`.

## 1. The one missing node

The services people expect from a large provider — shared storage no household holds alone, shared
inference, serving from an edge near the reader, compute on machines nearer the work — each
already have their parts in the tree. Every one of them stops at the same place: **no collective
can be a party to a commitment.**

- A compute grant is one agent's consent to one other agent. The recipient must be a Holochain
  agent key (`elohim-storage/src/api/compute_grants.rs:94-98`) and the provider is the serving
  node itself.
- A custody commitment is per agent, per item.
- A `Collective` exists as a notarized entry with members who may be people, other collectives or
  elohim agents (`imagodei_integrity/src/qahal.rs:24-48`). Nothing uses it as the counterparty of a
  grant, the holder of a resource, or the thing a member contributes to.

So a pool today could only be built as every member granting to every other member. That is the
node to add. It is one missing idea and several changes to how commitments are enforced; §3 lists
them, and they are not small.

- *Missing node:* chain `commons capacity` / between `a member's commitment to give storage or
  compute` → `another member's draw on it` / missing node: the collective as the commitment's
  counterparty, with the draw admitted by membership and reach; probe: a member who was never
  named in any grant draws on capacity another member committed to the pool / current state:
  absent; grants are bilateral.

## 2. The primitive

Taking the capture's recommendation (its §8 question 3):

- **A pool is a `Collective`** with a charter that says what the pool is for.
- **It holds a resource** classified `commons-pool:<kind>`. The kind is an open label that says
  what the pool is for (storage, index, inference, serving and compute are the ones §4 uses); it
  is not a closed list. The resource is the thing governed. Funding its care is distinct from the
  facility. Money arrives through a settlement window, weighted by the payer's chosen lens. A
  share may stay with the commons, held in trust by the pool's elohim council for the pool's
  purpose; the rest goes on to those who contributed. The commons chooses the ratio, one judgment
  among many, and declares it before anyone pays; this design publishes no default. What is held
  is not there to grow for its own sake. The design has to keep any single holder from taking it,
  and that check is not built. Unclaimed money stays with the payer as a standing commitment;
  recognition stays held in trust. Any fiat leg sits with a licensed, swappable bridge
  institution, a member and never an authority (working memorandum §A4–A5; `succession.md` §5.3).
  The commitment horizon, lapse and Jubilee timing remain open.
- **The commons share is held in custody by the pool's elohim council**: plural, representative,
  sized to what the holon can seat, with people the holon seats performing that role during the
  network's infancy. Human sortition councils audit it and can overturn any contestable result.
  The facility stays the members' produce, governed by their own acts (working memorandum §D3).
- **A member contributes by a commitment that names the collective**, using the actions that
  exist: `replicates-content` for storage, `delegates-compute` for compute. The collective's
  address goes in the commitment's `recipient` field. The bounds (`epr_scope`, `reach_ceiling`, a
  rate, a rotation) keep their present meaning; `epr_scope` names task addresses or `*` today and
  cannot name a pool.
- **A member's device gives no more than the constitutional share allows.** The commons band and
  the `collective_pct` field already bound it (`constitutional_ratio_registry.rs`).
- **A draw is admitted by membership and reach**, not by being named. The check reads: is the
  caller a current member of the collective this commitment names, within the bounds, at a reach
  the thing drawn admits.
- **A contribution can be withdrawn.** `revokes-commitment` exists; a `Membership` is withdrawn
  by an update that sets a withdrawal height, after which nothing accrues.

Nobody holds a pool's key, because a pool has none. A collective is founded by a person's signed
act (`founder_agent_cid`) and every later change to it — a membership, a role, a withdrawal — is
some member's own signed entry. Standing in a pool belongs to its members and is exercised through
their own keys.

**Lifecycle.** Founding: a person creates the collective with its charter and the pool resource.
Joining: a membership entry, sponsored where the role requires it. Contributing: a commitment
naming the collective. Drawing: admitted by the check below. Leaving: a withdrawal height on the
membership and a revocation of the commitments. Dissolving a pool is a governance act of its
stewards and is not designed here.

**The draw check, in order.** (1) The commitment exists, is not revoked and is inside its window
(the existing bounds checks). (2) Its recipient is a collective. (3) The caller's membership in
that collective is current. A withdrawal is an update to the membership, so reading the original
membership entry and finding no withdrawal height is the stale-state mistake the existing code
warns against (`qahal_coordinator.rs:572`); the check must use the existing current-membership
test, which follows updates. (4) The request is inside the commitment's scope, rate and reach
ceiling. (5) The thing drawn admits the caller at its own reach, by the existing read gate
(`api/content_reach_gate.rs`), on every path a pool serves through (§6). A failure at any step is
a refusal that names the step.

**Existing grants are unaffected.** A commitment whose counterparty is an agent key is checked as
it is today. The collective case is an added arm, not a replacement.

## 3. Design gate

### Entity: the pool

- **Classification:** Notarized (A), reusing the existing `Collective` entry and the existing REA
  resource. No new entry type.
- **Head-plane cost:** one collective and one resource per pool. Pools number in the tens to
  hundreds at one year, not thousands.
- **Address:** the collective's existing address.
- **Integrity zome and DNA-hash class:** no change. DNA-hash-neutral.

### Entity: a contribution

- **Classification:** Notarized (A), reusing the existing `Commitment` entry
  (`{action, payload_json, signed_at}`). The parties are fields inside the payload. The integrity
  zome requires `provider` and `recipient` to be present, non-blank strings and the bound fields
  to exist (`mishpat_integrity/src/lib.rs:859`); it does not require an agent key. The
  coordinator checks the rest (`commitments.rs:684-689, 1406`). A collective's address as the
  recipient string therefore passes integrity validation as it stands. DNA-hash-neutral, on the
  condition that the integrity requirements are left as they are; changing how a party is
  represented would need its own analysis.
- **Head-plane cost:** one commitment per member per kind of capacity per pool, never one per
  item contributed. At a thousand members and five kinds that is five thousand commitments for a
  large pool. That is above the count (about five hundred) at which the gate requires a bundling
  justification or the operator's sign-off. The justification is **composite root**: a member's
  commitment covers a range (an arc of the pool's holdings, a rate of compute), and what the pool
  holds is answered by one digest over the whole set, not by per-item records. The count grows
  with members, never with items, which is the growth the gate exists to catch. The operator's
  sign-off is still owed before a pool of that size is built. This is an
  order-of-magnitude reading from the gate's single measured anchor, not a computed number.
- **Address:** agent-scoped composite: the member, the pool, the kind.
- **Coordinator:** the existing commitment create, with `validate_delegates_compute` and the
  `replicates-*` validators accepting a collective address in `recipient`.
- **Enforcement changes in storage.** Admitting a collective is more than lifting one check:
  - grant creation requires the recipient to be an agent key (`api/compute_grants.rs:97`);
  - a task is authorized only when the grant's recipient equals the task's requester
    (`api/compute_tasks.rs:80`); for a collective this becomes "the requester is a current member
    of the recipient";
  - a capacity commitment for replication has no counterparty at all, and a content replication
    commitment uses the content's head as both recipient and scope
    (`mishpat_projection.rs:636`); a commitment of a range to a pool needs its own projection and
    its own enforcement;
  - membership must be resolved through its updates (step 3 of the draw check).
- **Routes:** none new. Compute records stay local-SDK-facing and travel between peers on the DHT,
  as today.

### Entity: a draw

- **Classification:** existing records. A compute request is an REA commitment
  (`rakia-compute-request-v1`, `content_store/src/compute_task.rs:253`); the holder's completion
  is an economic event (`:334`); serving bytes emits a `serve-blob` event. The requester-side `compute-fulfilled` event is a
  local projection today and is not notarized; that is a gap this design inherits, not one it adds.
- **A draw is recorded and names the one who drew.** A compute draw is a notarized request and
  completion, readable network-wide. A byte draw is seen by the holder that serves it. Reading a
  range of a large archive hides what the reader was looking for inside it; it does not hide the
  fetch. See the SDO and RWA test (named
  for social dominance and authoritarian following: what could the few who seek to dominate see,
  join and compel).

### Network stakes

A pool behaves under all four declared network stages (Simulacra, Bootstrap, Coordinated, Enforced;
`elohim-storage/src/trust/stage.rs`). The membership check and the reach check are
floor-protected: they never cheapen. What may be priced by stage is how deeply a member's
contributed bytes are re-verified.

### Per-plane shape

- **Reach:** a contribution is made at a declared reach; a derived artifact (an index, a model)
  can be no wider than the narrowest thing it was derived from.
- **Custody:** many holders chosen for independent failure, not for number. The threshold is a
  separate dial from the membership.
- **Freshness:** a read from a pool carries the head it was read at.
- **Linkability:** belonging to a pool is public. Drawing compute from it is a public record.
  Drawing bytes reveals to the serving holder that this member fetched them.
- **Cost bearer:** the members whose devices carry it, recorded as REA events.

### SDO and RWA test

If the largest holder in a pool, or a majority of its stewards, were captured: what could they
see, join and compel?

- **See:** more than a pool's own members can. As the code stands there is no membrane around a
  pool:
  - *Membership is public.* `Membership` is an ordinary public entry
    (`imagodei_integrity/src/lib.rs:947`) and listing a collective's members asks nothing of the
    caller (`qahal_coordinator.rs:128`). Anyone in the network can read who belongs to a pool.
  - *A compute draw is a public record.* The request names its requester and provider and carries
    its envelope (`content_store/src/compute_task.rs:252`), reading and listing requests is
    unguarded (`:150`), and the holder notarizes completion (`:334`).
  - *A byte draw is seen by the holder that serves it,* which knows who fetched which bytes and
    emits a serving event.

  So a pool built on these parts is one whose membership and whose draws on compute are visible to
  the whole network. That is acceptable for a pool whose purpose is public: a commons index, a
  public map, shared build compute. It fails boundary 6 (taking part is itself sensitive) for
  anything narrower, and boundary 2 (an activity ledger is held by the holon it describes). The
  accounting this design asks for in §5 and the privacy it would like are in direct tension: to
  record who carried a draw is to record the draw. The reconciliation that is specified and not
  built is the consumer-blinded census, which records the carrying without naming the reader.
- **Join:** a person's memberships in two pools carry the same member address, and membership
  lists are public, so anyone can join them. Boundary 5 (correlating identities across namespaces
  is an act of consent) is not met.
- **Not designed here, and required before any pool narrower than public:** membership that is
  readable only inside the collective; a member address that differs per pool; a draw record that
  does not name the reader; a draw that does not identify the member to the holder (admission
  proved to one party and bytes served by another, or a proof of membership that names no one).
  Until these exist this is a refusal: this design builds public-purpose pools only, and nothing
  sensitive to who belongs or who reads goes in one.
- **Compel:** nothing from a member's device beyond what that member committed, and that
  commitment can be revoked. A pool cannot require anything that must never leave a device.
- **What a pool may never hold:** a person's attention, revealed preferences, private notes and
  reflections (`manifesto.md:438`, boundary 1). A pool that would need them is refused. Compute
  travels to the data on the person's own device; the data does not travel to the pool.
- **Counted identities:** identities are free to mint, so any rule that counts them can be met by
  minting more. Admission to a pool therefore never rests on how many members vouch. A member's
  weight in a pool comes from what they have carried over time under a steward's
  standing.

A pool design that fails any line above is a refusal, not a mitigation to schedule.

### Concern canon, for the one new decision

The new decision is "may this caller draw on capacity committed to this collective". It answers
C12 (consent and authorization: the member consented to the collective, within bounds), C13
(graduated authority: reach admits, standing governs), C6a (bounded work: rate and window from the
bounds), C11 (backpressure: the device's constitutional share is imposed from outside the pool),
and C4 (honest absence: a pool with no reachable holder says so). It is registered in the crate's
seam registry when it is built.

## 4. The five services as compositions

Each row is built from parts that exist plus the one missing node, and each has a gap of its own.

| What a person wants | Built from | Conventional analog (atlas §8) | Its own gap |
|---|---|---|---|
| Shared data no household holds alone | `replicates-content` commitments to the pool; Reed-Solomon shards (`rs-4-7`); inventory exchange | object storage | holders can read what they hold; blind custody is specified, not built |
| Shared inference | `delegates-compute` to the pool with an inference scope; the agent-service backend seam | compute, ML | no model address, no real backend on a node, no delegation path; `canInfer` is a declared flag |
| Serving near the reader | the doorway's reach-keyed cache; `serve-blob` events; addressed archives read by range | CDN, edge cache | serving by a patron's own device has no story; a doorway re-asks standing at serve time only as a red habit |
| Compute near the work | `delegates-compute`; the compute request and its events; the tevah envelope for the guest | compute | no offer of a berth and no matching; fulfilment is not notarized |
| A view across many holders | flat coverage rollup; the pool's index as a measure its members compute over what they hold | analytics | no carrier for an aggregate across DHTs; no witness quorum; no bound on how small a counted group may be |

For a first pool that shares storage of public things, none of these gaps blocks: its holders
may read what they hold, and its membership and draws being visible is acceptable for a public
purpose (§3). Blind custody blocks any pool whose holders should not read. The inference, compute and cross-holder rows each need their
own gap closed before that service exists at all.

Two things in this table have no conventional analog and are where the design is stronger than
what it resembles: admission by earned reach in place of a price, and recovery by people who know
the member in place of a provider's support desk (atlas §8, the inversion).

## 5. What a pool owes the devices that carry it

This is what the capture does not say, and it is the local-first reading of a pool.

1. **A pool is never a precondition.** Whatever a person could do with their own device and their
   own peers, they can still do when every pool is unreachable. A pool adds capacity. It does not
   become the place a person's own things live.
2. **A pool that vanishes loses capacity, not anyone's things.** Each member's contributions are
   their own addressed things, held on their own device as well. What the pool derived from them
   is gone until rebuilt.
3. **Everything a pool derives can be rebuilt and is addressed.** An index, a model, a tile
   archive: each is made from the contributions by a recipe that is itself an addressed thing.
   Losing the derived thing costs time, not truth.
4. **Compute goes to the data.** A recipe travels to a member's device and runs there over what
   that member holds. Only what the member agreed to contribute leaves. What arrives is bounded
   too: a recipe is an addressed thing the member's own commitment admits by scope, it runs inside
   the device's compute envelope with a quota carved from what the member gave, and a recipe the
   commitment does not name does not run.
5. **A draw is honest about who can see it.** Today a compute draw is a public record naming the
   requester, a byte draw is seen by its holder, and membership is public (§3). A pool says so to
   the people who join it. A pool that needs less visibility than this waits on the work §3 lists
   and is not built before it.
6. **A read says how fresh it is.** It carries the head it was read at; a stale answer is marked
   stale.
7. **Giving is bounded from outside the pool.** The share of a device a pool may use is set by the
   constitutional band and by the person, never by the pool.
8. **Leaving is clean.** A member who withdraws takes their things, stops carrying, and stops
   accruing, from a stated moment.
9. **Who carries it is recorded.** Carrying storage or compute for a pool is an economic event.
   No pool treats its holders as free.

## 6. Admission, and what it waits on

Reach admits, standing governs, and carrying is recorded. Two things this depends on are not
ready, and the design says so plainly:

- **A reader's reach is checked on some paths, not all.** Content reads over HTTP pass a gate that
  asks what this reader may see (`api/content_reach_gate.rs`). The document-sync routes and the
  peer-to-peer document handler ask nothing, and the capture records the blob pantry re-serving
  without a re-check. There is no freshness stamp on a read. A pool may serve only through paths
  that carry the check; the capture's row 1 is narrower than it reads there, and still open.
- **Standing has no settled record.** The design for standing records failed review and is being
  redrafted. Who may steward a pool, and who may speak for it, waits on that. A pool's membership
  and roles (`Steward`, `Contributor`, `Observer`) exist and are enough for a first public-purpose pool among
  people who already know each other.

## 7. Open questions for the operator

Carried from the capture's §8 with its recommendations. These are decisions, not gaps.

1. **The first pool.** Recommended there: a street-imagery pool, because it exercises contribution,
   provenance, derivation at the sensor and serving in one corpus. A smaller first step is a pool
   whose only capacity is storage of public things among the household mesh's three peers, which
   exercises the missing node and nothing else. Both are public-purpose pools, which is all this
   design can build (§3).
2. **The revenue cap.** A pool that funds itself past a declared share of its members'
   contribution is captured. Recommended there: a locked ceiling per kind of pool.
3. **Who may train on a pool.** Recommended there: contribution terms carry reciprocity,
   recognition and sustainability as fields; a model trained on a pool is a pool asset with an
   address; enforcement is ours.

## 8. What this absorbs

- The capture's §3 row 2 (pool as a collective) and §8 question 3 (where the primitive lives) are
  decided here.
- Its §3 rows 1, 3–14, its risks and its survey stand as they are and are cited, not restated.
- Its §9 outputs that this decides are minted as backlog rows in their existing files.

## Design gate, 2026-10-08

§3 gated the pool, a contribution and a draw together. This section separates the two objects a
first slice actually touches, a **pool draw** and a **pool membership**, for the first slice §7
names: a storage-only pool of public things among the household mesh's three peers. Paths
abbreviate as: *integ* = `elohim/holochain/dna/imagodei/zomes/imagodei_integrity/src/`, *coord* =
`elohim/holochain/dna/imagodei/zomes/imagodei/src/`, *mishpat* = `elohim/holochain/dna/mishpat/zomes/`.

### 1. The five questions

**Pool membership.**

1. *Class:* Notarized (A). A withdrawal is an update to it, not a new thing.
2. *Existing type:* `Membership` in imagodei's `#[hdk_entry_types]` (integ `lib.rs:947`; struct
   `qahal.rs:37-48`), with `member_kind` Person | Collective | ElohimAgent (`qahal.rs:9-13`) and
   `role` Steward | Contributor | Observer (`qahal.rs:16-20`). No new type; DNA-hash-neutral.
3. *Head plane at one year:* one head per member per pool; three on the household slice. A pool
   built before standing exists stays well under 500; past that, the composite-root argument of §3
   holds — the count grows with members, never with items. Order of magnitude, not computed.
4. *Identity:* agent-scoped composite (`member_cid`, `collective_cid`) inside the entry; the
   collective is its own salted entry (`qahal.rs:29`).
5. *Coordinator + signal:* `affirm_membership` (coord `qahal_coordinator.rs:967`), the founder's
   through `create_collective` (`:58`), withdrawal `withdraw_membership_clean` (`:716`), currency
   test `membership_is_current` (`:628`); post_commit emits `MembershipCommitted` (coord
   `lib.rs:356-358`).

**Pool draw** (in this slice: a byte fetch from a pool holder).

1. *Class:* not notarized per draw. Today a fetched blob is booked as a `serve-blob` row the
   *fetching* peer writes into its own `economic_events` in one SQLite transaction
   (`elohim-storage/src/p2p/blob_fetch.rs:389-423`) — Ephemeral (C), local. Keep it so. What a
   draw rests on is Notarized: the membership and the contribution commitment. When carrying must
   be witnessed, the shape is Attested-Private (B2): a periodic aggregate attestation — the
   consumer-blinded census, specified and not built.
2. *Existing type:* `Commitment` in mishpat's `#[hdk_entry_types]` (`mishpat_integrity/src/lib.rs:320`).
   Integrity asks `delegates-compute` only for non-blank `provider`/`recipient` and the bound keys
   (`:859-886`); `replicates-content` has no integrity arm (falls to `_ => None`, `:897`; only the
   `replicates-commons` alias is checked, `:841`). A compute draw is `rakia-compute-request-v1` on
   the elohim DNA (`content_store/src/compute_task.rs:252-253`), outside this slice.
3. *Head plane:* zero heads per draw; one commitment per member per kind (§3).
4. *Identity:* none minted; the local row is keyed by blob hash and serving peer.
5. *Coordinator + signal:* no zome function creates a draw. The contribution is
   `create_commitment` (mishpat `mishpat/src/commitments.rs:32`), payload checked from
   `validate_commitment_payload` (`:689`), signal `CommitmentCommitted` (mishpat
   `mishpat/src/lib.rs:1644`). The admission arm is coordinator- and storage-side; storage still
   refuses any recipient that is not an agent key (`elohim-storage/src/api/compute_grants.rs:97-98`).

### 2. The gradient's design-time declaration

- **Reach.** Bytes: commons only. References: the member→pool edge is public as built (`HasMember`,
  integ `lib.rs:1085`), and a commitment naming the collective in `recipient` is network-readable.
  Two reaches, both public — acceptable only because the slice is public-purpose (§3).
- **Custody.** Need: low; the originals stay on each contributor's device (§5.2). Smallest set:
  n = 3 full replicas, k = 1 (any holder serves). Independence: the three peers are one household,
  one failure domain; the collective-diversity floor is unreachable on a one-household mesh
  (`genesis/manifests/habits.yaml:1282`). Independence is not observable today: 3,549 of 3,574
  shards list one known holder (`habits.yaml:1069`).
  - *Missing node:* chain `pool custody` / between `a member's commitment to the pool` → `k of n
    readable` / missing node: each blob's holder set, read by a non-holder; probe: a fourth reader
    lists three holders per pool blob / current state: absent.
- **Freshness.** Bytes are content-addressed: any copy is correct and the readable head serves.
  Membership must be current (`membership_is_current`), floor-protected at every stage.
- **Linkability.** Holding reveals membership. Serving reveals to the holder which member fetched
  which blob. The drawer's own row names the peer that served it (`blob_fetch.rs:417`).
- **Cost bearer.** The holders, bounded by `collective_pct`. Today only the drawer books the
  event, so carrying is recorded on the beneficiary's side, not the bearer's.

### 3. The agency curve

Vocabulary in place: steward and subject (`StewardshipGrant.steward_id`/`subject_id`, integ
`stewardship.rs:135-136`), the `guardian` tier (`STEWARD_CAPABILITY_TIERS`, `:35`), authority basis
(`:139`, values `:42-49`), mandatory `expires_at`/`review_at` (`:157-158`), `delegatable`/
`delegation_depth` capped at 3 (`:151-153`, `:344-348`), and delegation that only narrows (coord
`stewardship.rs:519-522`).

**Does drawing FOR a subject ride an existing scope?** No. The five scope booleans
(`stewardship.rs:144-148`) are `content_filtering`, `time_limits`, `feature_restrictions`,
`activity_monitoring`, `policy_delegation`: four restrict or observe, one delegates. None authorizes
an affirmative act on the subject's account. A new boolean edits `StewardshipGrant`, which is in
imagodei's `#[hdk_entry_types]` (integ `lib.rs:927`), and moves the imagodei DNA hash.

**Recommendation: no new boolean.** The subject draws in their own right — their own `Membership`
with `member_kind: Person` (the household's son is cast in `resilience/household-reciprocity.feature`)
and their own key. A guardian may narrow a draw only through `feature_restrictions` and
`DevicePolicy.disabled_features_json` (`:201`), which compose one-way. Variety stays with the
subject: they can draw, see and appeal; a guardian can only narrow, and visibly.

**Where the subject sees it.** Not in `ActivityLog` as built. `log_activity` writes only the caller's
own log (coord `stewardship.rs:1342-1376`), so a steward's act never appears there.
`subject_can_view` is a `DevicePolicy` field (`:210`), not an `ActivityLog` one (`:278`; the doc
comment at `:275` says otherwise), and it composes restrictively: any one policy author can turn it
off (coord `:1078`), after which `get_my_activity_logs` refuses the subject (`:1435`) — against
`INALIENABLE_FEATURES` `capabilities_dashboard` (`:112`), which nothing enforces. In this design the
draw is the subject's own act, recorded on their own device. A restriction is seen through
`get_grants_for_subject` (coord `:710`) and `get_my_computed_policy` (`:926`).

**How they appeal.** `file_appeal` (coord `:1163`) against the grant, `appeal_type` `scope` or
`excessive` (integ `:69-70`); a specific draw or restriction goes in `grounds_json`/`evidence_json`
(`:242-243`). No integrity change.

- *Missing node:* chain `acting on another's account` / between `StewardshipGrant` → `a draw on a
  pool` / missing node: a draw record that names both the acting human and the subject; probe: the
  subject's own read lists a draw made under the grant / current state: absent, and not needed by
  the first slice.

### 4. The scenario and the habit

`genesis/a2o/features/qahal/commons-pool-public-storage.feature`, tagged `@concern:commons-pool-draw`
`@requires:household-nodes` `@act:i`. Background: the household mesh's three storage peers; matthew
founds a collective whose charter names a `commons-pool:storage` resource; jessica and james affirm
memberships. Scenarios: jessica and james each commit `replicates-content` naming the collective in
`recipient`; matthew, named in neither commitment, draws a public blob jessica holds and receives
it; a caller with no membership is refused, and the refusal names step 3 of the draw check; james
withdraws and his next draw is refused; with every pool holder stopped, each member's own things
still read from their own device.

Habit: **no habit yet — held.** `blob-durability` (green) covers commitments honoured but not a
collective counterparty; `reach-enforced-everywhere` (red) covers only step 5.

### 5. Open questions for the orchestrator

1. Mint a habit for "a collective is party to a commitment", or keep the slice held?
2. Should `replicates-content` gain an integrity arm (DNA-hash-moving), or stay coordinator-checked?
3. Should the serving holder book carrying, so the bearer's side holds the record?
4. Is a one-household pool acceptable as a first proof when its holders share a failure domain?
5. Is drawing FOR a subject out of scope until the standing redraft lands?
6. Should `subject_can_view` composition be repaired to honour `capabilities_dashboard` first?
7. Does `recipient` carry the collective's action hash or its `collective_cid` string?

### Orchestrator decisions on the gate's open questions, 2026-10-08

1. **No habit yet; the slice stays held.** `custodial-authority-answerable` (imagodei `.epr-meta`, red, not active) owns the agency-curve half of this design and its first move is a stewardship scenario, not a pool; the pool's own habit is declared when the slice is scheduled, not before (a plan citing no habit belongs in held/).
2. **`replicates-content` stays coordinator-checked.** An integrity check moves the mishpat DNA hash; a coordinator-only rule is hot-swappable. Debt row, not this design.
3. **The holder that bears the cost records the carrying.** Today the fetcher records `serve-blob` locally (`blob_fetch.rs:417`), so the record sits on the beneficiary. The missing node, in mintable shape: `chain / between serve→credit / missing node: holder-side carrying record on the observation plane (observer = holder, subject = blob CID, kind = infrastructure:blob-served) / current state: fetcher-side SQLite row only, nothing notarized`. Gradient: cost bearer ≠ record keeper today.
4. **A one-household pool is a functional proof only.** Its custody declaration must say k = 1 of n = 3 in ONE failure domain; independence is not observed, so it proves the draw admission, not resilience (gradient guard: independence has to be observed, not assumed).
5. **Drawing on behalf of a subject is out of scope.** The subject draws in their own right with their own `Membership` and key; a guardian may only narrow (`feature_restrictions`, `DevicePolicy`). That is variety amplified with the subject, not attenuated to them, and it needs no integrity change.
6. **Yes, `subject_can_view` composition is fixed first** — a subject losing sight of their own log contradicts `INALIENABLE_FEATURES` `capabilities_dashboard`. Recorded as evidence on `custodial-authority-answerable` with the five sibling defects the gate found.
7. **`recipient` holds the collective's ActionHash**, the notarized reference, never the `collective_cid` string — the same kind rule the 2026-10-08 census enforced on feedback members (a content address is not an action reference). Confirm against `Membership`'s own reference form before the slice.

Spec corrections owed (not applied here): §3's "serving bytes emits a serve-blob event" (the fetcher records it); §3's integrity claim (only `delegates-compute` and the `replicates-commons` alias are checked); the stale `commitments.rs` line cites; the frontmatter `serves: recall-reaches-authority` (wrong habit; should name `custodial-authority-answerable` until the pool habit is born).

## Social-coding application, 2026-10-13 — declarations before pooling

The shared-working-versions/social-coding design applies this contract to an Ethosengine
collaboration facility. This is a design application, **not** its charter, a ratification,
or authorization to start the held pool slice above. Matthew's admitted personal devices
are a different authority scope from that collective's pool. A branch's intended production
reach does not make its current work public or place it in common custody.

**Facility:** members' committed storage, sync bandwidth, serving capacity, and maintenance
and review labor. Shared compilation/compute is a separate, deferred agreement. **Artifacts:**
source, proposals, branch descriptions, published outputs, agreements and evidence. The
facility can be depleted in a period; using an idea does not deplete that idea. Draw rules
therefore govern scarce capacity and labor, not commit counts, keystrokes, attention or the
right to read already-public artifacts. Contribution observations are REA evidence, never
transferable tokens or voting weight.

Each actual facility declares the following, and only a declaration **plus a runnable probe**
establishes the corresponding function. A branch template may inherit the declarations;
it cannot mint authority or relax a charter floor. Values below are member choices, not
defaults that an implementer or model may set.

| Q | Charter declaration for this facility | Acceptance probe | Existing gap home |
|---|---|---|---|
| Q1 | Purpose and locally fitting provision/appropriation lens | The charter's pinned lens resolves and applies to the proposed draw | Rows 33, 36 |
| Q2 | Contribution/draw basis and the window it uses | Two fixture members provide 2:1 and draw 1:2; the excess draw is narrowed under their agreed rule, not an invented constant | Row 34 |
| Q3 | Member-readable resource condition and bounds: freshness, availability, unreadables or independent custody as appropriate | An ordinary member reads the measure without a steward; unavailable sensing is Unmeasured, never a breach inferred from absence | Row 37 |
| Q4 | At least three consequence rungs, notice first, agreed human authority for later rungs and a return path | A repeated violation receives exactly its declared second rung through that human process, not immediate exclusion | Row 36 |
| Q5 | Which members may inspect which resource draws, at what reach | A permitted member reads the last N draws; an outsider cannot read a narrow-circle ledger | Rows 34, 37 |
| Q6 | Human admission, withdrawal and future-access rules | A withdrawn member cannot obtain a new facility draw; already received bytes are not claimed erased | Rows 32, 35 |
| Q7 | Explicit holdings: source scopes, byte ranges, services and exclusions | An out-of-scope draw refuses naming the resource boundary | Existing pool §2; rows 34, 37 |
| Q8 | Member proposal, human decision, and deterministic closure for amendments | A member-proposed rule change closes and two peers derive the same charter head | Rows 32, 35 |
| Q9 | Cheap local challenge arena, its reach and upward appeal | A challenge opens and closes with witnessed outcome inside the declared reach; appeal remains possible | Row 36 |
| Q10 | Recognizing parent and authority it reserves | The parent's attestation resolves; a child rule cannot give itself wider recognition | Row 32 |
| Q11 | Deciding-body ceiling or a nesting relationship supporting communication among its full membership | The body fits the declared condition or names the parent/nested decision scope | Row 37 |

Policy and the requested scope are fixed **before** reviewers/decision participants are
selected and evidence evaluated (row 33). Amendments may be frequent and inexpensive;
they still have a human decision and a comparable committed closure. Changed terms reopen
an affected active ceremony, rather than applying a new standard retroactively in secret.

### Rights, judgment and the member's surface

The charter states who holds **access, contribution, extraction, removal, management and
exclusion** rights. Members hold the commons; alienation of management/exclusion rights is
held by nobody. Extraction and departure terms must say which copies may be retained.
Removal distinguishes future serving, a person's own artifacts, retained immutable history
and protected counter-evidence; withdrawal cannot erase bytes already received or silently
rewrite another author's record. This section does not assign a source license or ratify
those member terms.

Each member's elohim senses resource condition, reads its person's obligations, assembles
evidence, drafts changes, carries outcomes and gives the first notice within standing
mandates. Humans retain rule making/changing, admission/exclusion, votes, consequences
beyond notice, settlement, recognition and acts staking standing. One person with many
devices or agents has one human vote. A review agent is not a collective voter or judge;
there is no pool-elohim. Models output proposals or evidence-backed outcomes, never their
own authorization.

Row 38 supplies the plurality declaration: lineage evidence and the cross-lineage condition
for binding closure, chosen by the members. Model count, independently spawned reviewers,
or number of doorways is not proof of that condition. A closure with insufficient evidence
cannot claim binding standing. Its probe includes a single-lineage fixture. No numeric
threshold is chosen by this document, and a member-lineage measure must not disclose a
private membership roster.

Avodah offers the member an intelligible project/commons reading **on demand**. Normal care
is quiet; a notice surfaces a concrete choice when it belongs to the person. Resource
draws and condition are observable at their declared reach; private activity, presence,
attention and productivity rankings are not monitoring inputs. A failed build is evidence
about a candidate, not a punishment of its author. A permission refusal enforces an
existing boundary; it is not the notice-first consequence ladder.

Doorway ingress is itself a governed facility: names, serving and hosted conductor capacity.
Its authoritative policy is native charter/lens/ladder state read by the doorway, not an
administrator-only configuration. The doorway has no member or monitoring seat merely
because it carries a hosted person's session; that person retains their own standing.

### Privacy and honest delivery state

Section 3's public membership and compute-draw exposure still blocks sensitive collaboration
from using those pool mechanisms unchanged. Own-device/private/team working stores must
enforce their audience on discovery, listing, transfer, accounting and serving before being
connected to that facility. A private tag on a public membership record does not establish
the missing membrane. No pool receives a person's device-private exploration.

The October 13 reading of the proposed social-coding pool found **0/11 pool-specific
declaration-and-probe pairs verified**. Branch boundaries, freshness readings and existing
membership code are useful partial foundations, not a ratified charter or new runtime
proof. Q1–Q11, rights, alienation terms and plurality were undeclared for that particular
pool. The declarations above are now the contract to satisfy; they remain unwired until
member choices and actual probes exist. This is not a judgment about Ethosengine's informal
practices and does not change any habit's status.

Acceptance carrier: `genesis/a2o/features/devflow/shared-working-versions.feature`, explicitly `@wip`.
The existing commons-holonic-stewardship backlog rows 32–38 hold the missing nodes. Do not
create a second register or a pool-specific policy engine to make this view appear complete.
