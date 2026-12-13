---
title: "Station records cross between one steward's devices"
id: station-records-cross-design
status: Draft
class: process-meta
date: 2026-12-13
steward: human:matthew
context-tier: disclosed
topic:
  - valueflow
  - plan-stations
  - station-identity
  - epr-flow
  - steward-channel
serves: [acts-attributed-to-participants, agents-arrive-briefed]
refines:
  - genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md
graduation-trigger: >-
  On two of the steward's devices running the landed dev with a restarted `epr peer serve`, a
  claim, a fulfilment, a verdict and an acceptance recorded on one device read in the other's
  `epr flow context` as "claimed on <device>" and so on within one fold. That station is no longer
  actionable there, and nothing on the reading device counts the crossed records as its own.
cites:
  - "station-seated-in-habit-scope-design | The first slice whose §14 Crossing requirements this design answers; its §4 identity, §6 state and §7 store provenance are reused | sha256:39417d7cdf2b0625 | path: genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md"
  - "station-is-a-stage-of-its-habits-process-design | The station design whose §11 leaves records crossing to the first slice's §14 and changes nothing in it | sha256:869baf205447c984 | path: genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md"
---

# Station records cross between one steward's devices

## 1. What this answers

The steward ruled on 2026-12-08, and restated on 2026-12-12, that station records "should all
cross between devices", so that agents on every device work against the same claims, fulfilments,
verdicts and acceptances. Today each device's ledger is its own. `flow/stations.rs` `LEDGER_SCOPE`
and `flow/arrival.rs` both say "station records do not cross devices yet".

This design answers the first slice's §14 "Crossing" requirements (§3 to §8). The other half of
§14, "One store per repository", stays out, and §11 says what leaving it out costs. The
2026-12-10 station design §11 leaves crossing to this document. Revision 2 answers a Codex review
(§12).

## 2. What already exists

- **Only `FlowEvent`s cross.** `eprfs-peer/src/channel.rs` `project_channel` places each event
  that the allow-list admits in this device's channel tree. Another device's `fold.rs`
  `fold_events` appends each one to its own `flows.jsonl` with a `via:<did:key>` slot
  (`with_via`). It refuses (nacks) any event its own allow-list does not admit.
- **The allow-list checks very little.** `allow.rs` `CrossingAllowList::admits` reads
  `berth.channel.crosses` in `genesis/agentic/pool-policy.json`. Beyond slots 0 and 1, it checks
  only one `measure:` slot and one `reason:<kind>` slot. It does not check the action, the links
  (`fulfills`, `satisfies`), the other slots, or the event's size.
- **Folded links are counted locally.** `claim.rs` `standing_claims` collects every event's
  `fulfills` with no `via:` check. So a folded event that names a local commitment would discharge
  it. None does today: on Shem's main ledger (read 2026-12-13), none of the 6,573 folded events
  (berth 4,496; gate-verdict 1,535; dev-landing 307; artifact-produce 235) carries `fulfills` or
  `satisfies`, and neither does any of this device's own measured events.
- **The topic is keyed by lineage, not repository.** The topic is keyed by the steward's lineage
  (`daemon.rs` `topic_for(&config.chain_root)`), and admission checks the device. The repository
  declaration (`flow/repository.rs`), the roster (`.eprfs/status/participants/`, carried by git)
  and the root commit are all copied by a fork. So nothing today independently binds a sibling's
  store to a repository.
- **A batch is not power-loss atomic.** `epr-rea/src/sidecar.rs` says that "multi-record
  transactions are NOT power-loss atomic". A torn tail makes writers refuse until it is repaired.
- **Claims share a timestamp.** A claim's time is HEAD's author time
  (`mod.rs` `head_commit_provenance`), so several records made against one HEAD share a timestamp.
  The fold orders a sender's unsequenced events by timestamp, then CID (`fold.rs`
  `order_sender_events`), not by the sender's append order.
- **Supersession is recorded, and acceptance can refuse.** A claim made with `--supersede`
  carries `supersedes:` (`claim.rs`). An acceptance verdict may be `approved` or
  `changes-requested` (`acceptance.rs`), and it may carry `supersedes:`.
- **`FlowEvent` has no prose field** (`elohim/epr-rea/src/model.rs`). Commitments do not cross, so
  a claim can cross only as a `FlowEvent` that describes it.

## 3. The crossing event: a closed schema

There is one new measure, `station-record@1`, with five kinds: `claim`, `fulfil`, `verdict`,
`appoint` and `accept`.

```
FlowEvent {
  action: Cite,
  provider: <the cited record's actor, as recorded>,
  receiver: <repository agent>,
  resource: <record CID>,                          // equals record:
  quantity: Count { value: 1, unit: "station-record" },
  process: None,
  in_scope_of: <repository scope>,
  fulfills: [], satisfies: [],                     // required empty
  occurred_at: <the cited record's own time>,
  classified_as: [
    "station:record", "<station intent CID>",      // tag, subject
    "measure:station-record@1", "reason:<kind>",
    "record:<CID>", "commitment:<CID>",
    "prev:<CID>",          // the previous crossing event of this station in this store (§5); absent only on the first
    "commit:<sha>",        // the HEAD the record was made at, when the record carries it (§6)
    "evidence:<CID>",      // optional, per kind
    "verdict:<approved|changes-requested>",        // required on verdict and accept
    "supersedes:<CID>",    // when the record names one (claim, accept)
    "wording:<digest>",    // claim only, when present
    "address:<habit>/<name>",                      // display only
    "prose:<text>",        // optional, at most 400 characters
  ],
}
```

- **`record:` and `commitment:` per kind.** For a `claim`, both name the claim's commitment. For
  the other kinds, `record:` names the event and `commitment:` names the commitment it targets.
- **`evidence:` per kind.** For a `fulfil`, the report's body CID. For a `verdict`, the fulfilment
  it reviews. For an `accept`, its review. For an `appoint`, the fulfilment it appoints over.
- **The prose slot is separate** because `reason:` is the kind. A second `reason:` slot would make
  `single_slot` fail.
- **The schema is closed, and it is enforced at admission** (§4), not only by the reader. The
  rules:
  - each slot above appears at most once, and no other slot may appear;
  - the required slots are present;
  - every CID parses;
  - `resource` equals `record:`;
  - the links are empty and `process` is `None`;
  - the event encodes to at most 2 KiB.
- **A pure function.** `flow/station_crossing.rs` `crossing_event(record, station, store)` derives
  every field from the cited record, the store's earlier records of that station and the
  repository declaration. So a repair (§5) re-derives an identical event, and a fold appends it
  once.
- **Reserved.** `epr flow note --measure station-record@1` is refused.

## 4. Enforced at admission

- **A registered shape.** `CrossingAllowList` gains registered shapes. A shape is a validator that
  `epr-cli` passes in, as it already passes `signer` and `verifier` closures in `PeerConfig`.
  `admits` calls it for its measure. Projection and fold both go through `admits`. So a malformed
  event is neither served by its author nor appended by its receiver; it is nacked like any other
  refusal. Station semantics stay in `epr-cli`. `eprfs-peer` only holds the hook, and the
  registered shape's name joins the rules digest (`rules.rs`), so two devices that admit
  differently do not show the same digest.
- **A new policy key that old binaries do not read.** The measure is listed under
  `berth.channel.shaped`: `{"station-record@1": {"kinds": [the five], "shape":
  "station-record@1"}}`. Today's binaries read only `berth.channel.crosses`, so a device whose
  `epr` predates the landing admits nothing of this measure, even with the new policy file. A new
  binary refuses to start `epr peer serve` when `shaped` names a shape it has not registered.
  `CROSSING_INTENT_MEASURES`, `withheld` and the policy test cover the new key.
- **Every crossing measure: no links.** `admits` refuses any crossing event with non-empty
  `fulfills` or `satisfies`, whatever its measure. Nothing crossed today carries them (§2), so the
  rule changes no current record. It applies to berth, gate-verdict, dev-landing and
  artifact-produce too, which is why it needs the steward's word (§13).
- **Defence in depth.** The station readers count a `fulfills` link only from an event with no
  `via:` slot. These readers are `claim.rs` `standing_claims`, `fulfill.rs` `resolve_commitment`,
  reconciliation and acceptance. They also discard a folded event that fails the shape, which
  covers a ledger that folded before the landing.

## 5. Order and current state: a chain per station

Timestamps and fold order cannot recover the origin's order, so the event carries it.

- **A chain.** `prev:` names the crossing event of the previous station record on the same
  station in the same store, in ledger order. It is computed from the records, not from the
  crossing events written so far, so the function stays pure. Each (device, station) pair is a
  hash chain whose order is the origin's ledger order.
- **Complete prefix.** On the receiver, a device's chain is read from its first event (the one
  with no `prev:`) along `prev:` links. The longest gap-free prefix is a state the origin actually
  held. Records past a gap read "pending from <device>: N" and do not change the state shown.
  Reversed delivery and a fold that stopped short therefore show an earlier true state, not a
  false current one.
- **Current state.** The receiver replays the origin's own first-slice §6 rules over that prefix,
  in chain order:
  - the newest commitment decides the device's state for the station;
  - a claim named by a later claim's `supersedes:` is history;
  - fulfilment, verdict and appointment attach by `commitment:`;
  - the current acceptance on a commitment is the newest one in chain order not named by a later
    `supersedes:`.

  Equal timestamps play no part.
- **Contested.** Two events naming the same `prev:` (a fork in the chain), or two events with
  different bytes naming the same `record:`, read `contested on <device>`. Nothing past that point
  is joined.
- **The join keys.** Records are keyed on `record:` and `commitment:`, read after `via:` is
  removed (`fold.rs` `without_via`). Nothing keys on a folded event's CID or on the station slot
  alone. A crossed record whose `commitment:` names no claim in the chain is shown as unjoined.
- **Own events.** An event with no `via:` slot is this device's projection of its own record;
  readers read the record itself.

## 6. Binding to the repository

This device verifies each crossed record against its own repository, not against what the
event asserts. A record is joined only when all of these hold:

1. its `in_scope_of` and `receiver` equal this checkout's `repository_scope` and
   `repository_agent`, which this checkout derives from its own declaration;
2. its subject is a station that this checkout's `stations::declared` derives;
3. its `commit:` is a commit in this checkout's own object store, and an ancestor of
   `refs/remotes/origin/dev` or `refs/remotes/origin/main` (`brit merge-base --is-ancestor`).
   This is checked against this device's history: a fork's own commits fail it.

A record with no `commit:` (made before the landing), or whose commit is not here yet, reads
`crossed, not bound` under its device. Its claim is still shown so that work is not duplicated,
but it changes no state and it is not counted. An ancestry verdict that is true stays true, so it
is cached by commit in `.eprfs/status/crossing-binding.json`.

The verbs add `commit:<HEAD>` to each new station record: the claim's commitment, and the
fulfilment, verdict, appointment and acceptance notes. This is an additive slot, so the encoding
of existing records does not change. `fulfill.rs` already has a `commit:` slot.

**What this does not settle.** A record made on a fork at a commit that dev also holds passes
check 3, because the two checkouts are the same tree at that commit. Binding a device to the store
it serves needs a statement signed by that device, and nothing writes one today. What has to be
built: `epr peer serve` signs `{device, repository agent, store identity (the CID of the store's
first record)}` with the device key, and places it at `channel/binding` in its tree. The receiver
checks it against the admitted device key, and every crossed record is then bound to that store.
That is an `eprfs-peer` change, and it selects no Edge pipeline (§9). Whether crossing ships with
checks 1 to 3 first, or waits for the signed binding, is the steward's to decide (§13).

## 7. Recovery before exposure

Verb emission is kept: each verb appends the crossing event in the same batch, after its record.
It is not atomic under power loss (§2), so a deterministic repair is added. Two orderings matter:

- **The record is written first.** A crash between the two lines leaves a record without its
  crossing event. Writing the crossing event first would leave a sibling reading a claim that its
  origin does not hold.
- **The repair.** `ensure_crossings(store)` appends the crossing event of every station record
  that lacks one. It is idempotent, because each event is a pure function. It runs:
  - inside every station verb, before the verb's own append, over the ledger the verb has already
    read. So a retried verb that finds its record present still writes the missing crossing event;
  - in `epr-cli`'s `epr peer serve`, before it hands the store to the daemon;
  - as `epr flow station cross --repair`, which is also the backfill for records made before the
    landing.

  It runs neither in hooks nor in `eprfs-peer`.
- **Why a gap is safe.** A later record's crossing event names the missing one in `prev:`, so the
  receiver sees a gap and holds its reading at the prefix (§5). A missing event delays what a
  sibling sees; it does not make it wrong (§10 interruption test).
- **Counting the gap.** `epr peer status` counts station records with no crossing event, so a gap
  is measured rather than assumed absent.

## 8. How a crossed record reads

The reading device's own state is unchanged and unqualified. Crossed state is added, by device.
`<device>` is the roster's label for the `via:` did:key, else its short did:key.

| crossed (bound, in the complete prefix) | reads | actionable here? | counted here? |
|---|---|---|---|
| standing claim | `claimed on <device>` | no | no |
| fulfilment | `fulfilled on <device>` | no | no |
| verdict | `reviewed on <device>: approved` / `: changes-requested` | no | no |
| appointment | `appointed on <device>` | no | no |
| acceptance, approved | `accepted on <device>` | no | no |
| acceptance, changes-requested | `acceptance refused on <device>: changes requested` | no | no |
| superseded acceptance | shown as history under the current one | no | no |
| contested / pending / not bound | `contested on`, `pending from`, `crossed, not bound` | no | no |

- **"Counted"** means the habit register, reconciliation, `epr flow report` and acceptance replay,
  as the first slice's §7 keeps worktree records apart. A crossed acceptance is not an
  acceptance made here.
- **A local claim over a crossed standing claim** prints a warning naming the device. It is not
  refused, because a sibling can be a fold behind.
- **Wording.** A crossed claim's `wording:` is judged against this checkout's span digest
  (`edges.rs` `derive_verdict`).
- **Arrival.** The arrival line (`flow/arrival.rs`) leaves crossed claims out of the unclaimed
  count and out of "next", and adds "claimed on <device>: N". `LEDGER_SCOPE` and the arrival text
  become "this device's ledger and what has folded from <devices>".
- **Intents need not cross.** A station intent is a pure function of (habit, name) (first slice
  §4), so both devices mint the same CID. Check 2 of §6 confirms it.
- **The tick guard's evidence (finding 6).** The guard distinguishes verifying a fulfilment from
  counting it as local work. When the guard gains `refuse` (§11), a typed tick passes on either of
  two kinds of evidence:
  - a local fulfilment by a registered actor;
  - a crossed fulfilment that is bound (§6, checks 1 to 3) and current in its complete prefix
    (§5), named `fulfilled on <device>`.

  A pending, contested or unbound crossed fulfilment warns, naming why. In every case the register
  and report still do not count a crossed fulfilment as this device's work.

## 9. Release cost (measured 2026-12-13 on c4f4c241c8)

Each path below was measured with a no-op edit (a trailing comment or newline), then reverted:
`GATE_CHANGED_FILES=<one path> node genesis/orchestrator/gate-preflight.mjs --fleet-roll`, run
outside a push, and `graph-walker.mjs` on the same path.

| path | fleet-roll | pipelines CI selects |
|---|---|---|
| `elohim/eprfs/epr-cli/src/flow/arrival.rs` | no row, exit 0 | cargo-bridge, jenkins-bridge, elohim-eprfs, elohim-orchestrator |
| `elohim/eprfs/epr-cli/src/peer.rs` | no row, exit 0 | the same four |
| `elohim/eprfs/eprfs-peer/src/allow.rs` | no row, exit 0 | the same four |
| `elohim/eprfs/eprfs-peer/src/rules.rs` | no row, exit 0 | the same four |
| `elohim/eprfs/eprfs-peer/src/daemon.rs` | no row, exit 0 | the same four |
| `genesis/agentic/pool-policy.json` | no row, exit 0 | none (gates: eprfs-live-corpus, address-profile-lint, agentic-shift, agentic-tools, orchestrator, orchestrator-tree) |
| `elohim/epr-rea/src/model.rs` (not touched) | WARN: Edge build and deploy (cargo-build-storage, build-edge-image, deploy-manifests) | ten, elohim-edge among them |

- **No Edge roll is needed.** The revision adds `eprfs-peer` (the shape hook, the no-links rule
  and, later, the signed binding), and none of its paths selects Edge. No fix needs `epr-rea`:
  the order, outcome and binding all travel in slots.
- **No version bump.** `epr-cli` and `eprfs-peer` are both `publish = false`. No dependency,
  workspace manifest or lockfile moves.
- **`pool-policy.json` is gate governance.** It lands with the code, and the push that carries it
  runs its gates without reuse.
- Each landing re-runs `--fleet-roll` and `--doc-cut` on its candidate head.

**Rollout.** Old binaries do not read `shaped`, so a device admits the measure only once it runs
the new `epr peer serve`. Whether a leaf refused before the receiver upgraded is folded afterwards
is measured by the fixture (§10). If it is not, re-listing on a change of the rules digest is
added in `eprfs-peer`, which selects no Edge pipeline.

## 10. Verification

**Household fixture** (`epr-cli/tests/peer.rs`, the `household()` pair: B serves, A runs
`epr flow fold`):

- **All five kinds.** On B, in a scratch repository: actor claim, then claim, fulfil, a verdict by
  a second actor, `--appoint` and acceptance. A reads each of them as in §8. The station is not
  actionable on A, A's arrival leaves it out of the unclaimed count, and A's own records are
  byte-for-byte unchanged.
- **Admission** (each refused at A's fold and nacked; A's standing claims and every local state
  unchanged afterwards):
  - an event with `fulfills: [<A's local claim>]`, under `station-record@1` and under
    `dev-berth-events@1`;
  - an event with an extra slot, a duplicated slot, a missing `record:`, `resource` ≠ `record:`,
    or more than 2 KiB;
  - a kind off the list.

  B's own projection refuses the same events. `flow note --measure station-record@1` is refused.
  A binary without the registered shape refuses to start serve when the policy names it.
- **Binding:**
  - a copied declaration, from a scratch fork whose station record's `commit:` is a commit absent
    from A, reads `crossed, not bound`;
  - a record whose `commit:` A holds but which is not under `origin/dev`, and a record with no
    `commit:`, read the same way;
  - a record with another repository's scope is not joined.
- **Order:**
  - two claims and two verdicts made against one HEAD (equal timestamps), delivered to A in
    reverse order, give the origin's current state;
  - a fold stopped after the later record shows the earlier prefix and `pending from b: 1`;
  - a superseded claim reads as history;
  - two events naming one `prev:` read `contested`.
- **Outcome:**
  - an acceptance of `changes-requested` reads `acceptance refused on b`;
  - an acceptance that supersedes an earlier one shows only the current one as current.
- **Interruption.** Write a station record on B with no crossing event, as a crash between the two
  lines would. A then reads the earlier prefix. The next verb on B, a serve start or
  `--repair` writes the missing event, and A then reads the current state. Each repair is
  idempotent, and a verb retried over a present record writes the missing event.
- **Rollout.** An event refused while A's binary lacks the shape is folded, or not, after A
  upgrades; the test records which.
- **Policy pin.** The repository's policy covers `station-record@1` under `shaped`.

**Live proof** on Shem and ethosengine, both on the landed dev with serve restarted:

1. `epr peer status` shows no `crossing WITHHELD` row and no station records lacking a crossing
   event.
2. A real station claimed on one device reads `claimed on <device>` on the other within one fold.
3. Its fulfilment follows the same way.
4. The arrival line counts it as claimed there.

Each reading is recorded with its time and the fold head in the landing's report.

**Gates:** the epr-cli suite, clippy `-D warnings`, fmt, `just gate rust-style`, `just gate eprfs`,
`just gate orchestrator`, and the gates the policy file selects.

## 11. Out, deferred, and residual

- **One store per repository (§14, first half): out.** A record made in a linked worktree's store
  does not reach the main ledger (first slice §7.1), so it does not cross. A station meant to be
  seen on a sibling is claimed and fulfilled against the main checkout's ledger, with today's
  `--root` conflation.
- **Acting on a crossed record: deferred.** A verdict, appointment or acceptance made here over a
  commitment held only on a sibling is refused, as today. Acceptance replay needs the record's
  bytes, its report and the actor pins, which are checkout-local.
- **Kinds beyond the five: deferred.** A ruling, a mapping and a retraction do not cross, so a
  crossed claim can read `stale` after its origin has cleared it.
- **Tick guard `refuse`: deferred** to the landing after the live proof, with §8's evidence
  contract. Root `CLAUDE.md` "When you are corrected" and agents-arrive-briefed §1.4 are corrected
  in that landing by the coordinator.
- **Compartments: not decided here** (first slice §16).
- **Residual: same-commit fork.** Until the signed serve binding exists (§6), a record made on a
  fork at a commit that dev holds is bound by checks 1 to 3.
- **Residual: chains restart.** A chain restarts if a device's served store changes (another
  checkout). Its records from before then read as a separate chain from the same device.

## 12. Review record

Codex reviewed revision 1 and returned BUILD AFTER FIXES (receipt:
`genesis/local-dev/plan-ledger-drift/review/codex-cross-design-receipt.md`). Each claim was checked
against the code before it was accepted.

| # | finding | checked | answer |
|---|---|---|---|
| 1 | repository check verifies one declaration twice | true: scope is `atom_cid` of the declared agent | §6: an ancestry check against this device's own history; the signed serve binding is named as what remains to build, and shipping before it is the steward's to decide |
| 2 | malformed event can clear a local claim | true in code (`admits` ignores links; `standing_claims` ignores `via:`); not exercised: no folded event on Shem carries links | §3, §4: closed schema enforced in `admits` through a registered shape, a policy key old binaries do not read, a no-links rule for every measure, and `via:` defence in the station readers |
| 3 | batches are not power-loss atomic | true (`sidecar.rs` header) | §7: record first, then a deterministic repair in verbs, at serve start and by `--repair`; the `prev:` chain makes a gap visible and safe |
| 4 | changes-requested acceptance crosses as accepted | true (`acceptance.rs` admits both outcomes) | §3: `verdict:` is required on `accept`, and `supersedes:` is carried; §8 renders refusals and history |
| 5 | origin order lost | true (HEAD author time, `order_sender_events`) | §5: a `prev:` hash chain per station, with replay of the origin's rules over the gap-free prefix; pending and contested are named |
| 6 | tick guard evidence contract (advisory) | agreed | §8: verifying a bound, current crossed fulfilment is evidence for a tick; counting it as local work is not allowed |

## 13. For the steward's word

- **Binding.** Ship crossing with the ancestry binding (§6, checks 1 to 3) first, or wait for the
  device-signed serve binding.
- **No links on any crossing measure.** A refusal at admission, applied to every crossing measure
  (§4). It changes no record held today on Shem (6,573 folded, none with links); ethosengine and
  Thinkpad are unread.
- **Pre-landing records.** These have no `commit:`, so they read `crossed, not bound` and are not
  joined. The first real case is the parent plan's station C on ethosengine. Joining them on the
  declaration alone would be a ruling.
- **The new policy key** `berth.channel.shaped` (§4).
