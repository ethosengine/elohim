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
  `epr flow context` as "claimed on <device>" and so on within one fold. The station stays
  actionable there, annotated, and nothing on the reading device counts the crossed records as its
  own.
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
§14, "One store per repository", stays out, and §11 says what that costs. The 2026-12-10 station
design §11 leaves crossing to this document. This is revision 5. It answers three Codex reviews and
Fable's reading of revision 4 (§12).

## 2. What already exists

- **What crosses.** Only `FlowEvent`s cross. `eprfs-peer/src/channel.rs` `project_channel`
  places each event the allow-list admits in this device's channel tree. Another device's
  `fold.rs` `fold_events` appends each one with a `via:<did:key>` slot, and refuses (nacks)
  whatever its own allow-list does not admit.
- **What the allow-list checks.** `allow.rs` `CrossingAllowList::admits` checks only one
  `measure:` and one `reason:<kind>` after slots 0 and 1. These are listed in
  `berth.channel.crosses`.
- **Where an allow-list is built:**
  - `CrossingAllowList::new`, `from_policy` and `from_policy_file`, and the derived `Default`;
  - `Rules::from_policy`, `Rules::from_policy_file` and `Rules::new`;
  - the daemon at start and in `daemon.rs` `reload_rules`;
  - `epr-cli` `peer.rs` `allow_list`, for `epr flow fold`.
- **Folded links count locally.** `claim.rs` `standing_claims` counts every event's `fulfills`
  with no `via:` check.
- **Local readers match by resource and slot.** `reconciliation.rs` `commitment_evidence` treats
  any event whose `resource` is a commitment and which carries `supersedes:`, `review:` or
  similar slots, but no acceptance `purpose:`, as unrecognised acceptance metadata. It then sets
  `revalidation-required`.
- **Existing measures carry links by design.** `flow/intend.rs` `land` emits
  `satisfies: [intent]`, and `peer.rs` `intents` settles crossed `landed` events.
- **Admission and heads.** The gossip topic is keyed by the steward's lineage, and admission
  checks the device. `FoldRevoked` stops new appends from a contested device, but leaves its
  already-folded records in place. `announce.rs` drops a head whose `seq` is lower than or equal
  to the last folded from that device (`HeadVerdict::Rollback`, `Replayed`).
- **The served store.** `PeerDaemon::start` records the store it serves in
  `HeadTable.store: Option<StorePlace { root, log }>`. `intend.rs` `served_store_guard` passes
  when no store is recorded.
- **Stores, order and time:**
  - a batch is not power-loss atomic (`epr-rea/src/sidecar.rs`);
  - a claim's time is HEAD's author time, and the fold orders unsequenced events by timestamp,
    then CID;
  - `stations::intent_for` is deterministic, and `claim.rs` appends the intent before its
    commitment. So two fresh stores that begin with the same station have the same first record.
- **Records.** Claims and acceptances can carry `supersedes:`. An acceptance verdict may be
  `approved` or `changes-requested`. `FlowEvent` has no prose field, and commitments do not
  cross.

## 3. The crossing event: a closed schema

There is one new measure, `station-record@1`, with five kinds: `claim`, `fulfil`, `verdict`,
`appoint` and `accept`.

```
FlowEvent {
  action: Cite,
  provider: <the record's provider>,
  receiver: <the record's receiver>,
  resource: <record CID>,                          // equals record:
  quantity: Count { value: 1, unit: "station-record" },
  process: None,
  in_scope_of: <the record's in_scope_of>,
  fulfills: [], satisfies: [],                     // required empty
  occurred_at: <the record's own time>,
  classified_as: [
    "station:record", "<station intent CID>",      // tag, subject
    "measure:station-record@1", "reason:<kind>",
    "store:<store incarnation CID>",               // §5
    "record:<CID>", "commitment:<CID>",
    "prev:<CID>",          // absent only on the first in its chain
    "evidence:<CID>",      // optional, per kind
    "verdict:<approved|changes-requested>",        // required on verdict and accept
    "supersedes:<CID>",    // when the record names one
    "wording:<digest>",    // claim only, when the record carries it
    "address:<habit>/<name>",  // display only, when the record's own classification carries it
    "prose:<text>",        // optional, at most 400 characters
  ],
}
```

- **Immutable inputs only.** Each field comes from:
  - the record's own bytes;
  - the store's earlier records;
  - the store's incarnation record (§5).

  The store is append-only, so none of these changes. Nothing reads today's declaration or
  working tree. So a repair derives identical bytes (`flow/station_crossing.rs` `crossing_event`).
- **`record:` and `commitment:` per kind.** For a `claim`, both name the claim's commitment. For
  the other kinds, `record:` names the event, and `commitment:` names the commitment it targets.
- **`evidence:` per kind:**
  - `fulfil`: the report's body CID;
  - `verdict`: the fulfilment it reviews;
  - `accept`: its review;
  - `appoint`: the fulfilment.
- **The prose slot is separate** because `reason:` is the kind.
- **The closed schema**, enforced at admission (§4):
  - each slot above appears at most once, and no other slot appears;
  - the required slots are present, and every CID parses;
  - `resource` equals `record:`;
  - `fulfills` and `satisfies` are empty, and `process` is `None`;
  - the event is at most 2 KiB.
- **No-links applies to this schema only.** Existing measures' admission is unchanged, by choice:
  a blanket rule would break landing settlement (§2).
- **Reserved.** `epr flow note --measure station-record@1` is refused.
- **The envelope is not a local record.** The predicate is `is_crossing_envelope(e)`: tag
  `station:record`, or measure `station-record@1`, or tag `store:incarnation`. It is applied at
  the one place local readers load records, before any slot is interpreted. Every local reader
  then reads records with envelopes removed, whether this device emitted them or folded them:
  - `commitment_evidence`, acceptance and reconciliation;
  - `claim`, `fulfill`, `note` targeting, `context`, `ledger`, `participate`, `walk`, stocks and
    report.

  So a crossing event's `resource` and `supersedes:` are not read as evidence on any commitment.
  Only `flow/station_crossing.rs` reads envelopes.

## 4. Admission fails closed on every path

- **A required registry.** Every constructor takes a shape registry, and no unchecked
  compatibility constructor remains. The migration:
  - `CrossingAllowList::new(crosses, &shapes)`, `from_policy(policy, &shapes)` and
    `from_policy_file(path, &shapes)`.
  - The derived `Default` is removed. An internal `empty(&shapes)` replaces it for a policy with
    no crossing key.
  - `Rules::from_policy(policy, &shapes)` and `Rules::from_policy_file(path, &shapes)`.
    `Rules::new` takes an already-built list, so it inherits the registry.
- **Callers updated in the same landing:**
  - production: `eprfs-peer` `daemon.rs` (start and `reload_rules`, with the registry passed in
    `PeerConfig` as the signer and verifier closures are), `fold.rs` and `endpoint/relays.rs`;
    `epr-cli` `peer.rs` (`allow_list` and serve), `artifact.rs` and `device/arrival.rs`;
  - tests in `eprfs-peer/tests/`: `channel.rs`, `rules.rs`, `relay_compat.rs`, `fold.rs`,
    `fetch.rs`, `daemon.rs`, `serve_blob.rs` and `support/serve_reach.rs`;
  - tests in `epr-cli/tests/`: `peer.rs`, `flow_intend.rs`, `covenant.rs`, `artifact.rs`,
    `bin_nonbuilder.rs`, `support/artifact_reach.rs` and `support/artifact_inputs.rs`.

  Tests that do not exercise stations pass `ShapeRegistry::none()`. It registers no validator,
  but it does not open the reserved measure (next item).
- **Reserved names, independent of the registry.** `eprfs-peer` holds a constant,
  `SHAPED_ONLY = ["station-record@1"]`. It is a name only; the station semantics stay in
  `epr-cli`.
  - A measure in `SHAPED_ONLY` listed under the legacy `crosses` key is refused there, whatever
    the registry holds.
  - Under the new `berth.channel.shaped` key (`{"station-record@1": {"kinds": [the five],
    "shape": "station-record@1"}}`), it is admitted only with its validator registered.
  - With no validator registered, nothing of it is admitted. The serve start line, `epr peer
    status` and `epr flow fold` each name the missing shape.

  Today's binaries read only `crosses`, so they admit none of it. The policy test asserts the
  measure is absent from `crosses`.
- **Every rule-building path:**
  - the daemon at start and on `reload_rules`;
  - `peer.rs` `allow_list`;
  - projection, which calls `admits` on the same list.

  The registered shape's name joins the rules digest (`rules.rs`).
- **Defence in depth.** The station readers count a `fulfills` link only from an event with no
  `via:` slot. The envelope filter (§3) removes crossing events before any slot is read.

## 5. Order and current state: one chain per store incarnation and station

- **A store incarnation.** The first record of a store is not unique (§2), so each store gets a
  persistent incarnation.
  - **The record.** A `store:incarnation` record is a `FlowEvent` with a random 128-bit nonce, the
    device DID, its time, and `declared-at:<commit>`: the HEAD commit whose tree the backfill
    judges against. It has no links, does not cross (no allow-list key names its tag), and is removed from local reads by
    the envelope filter (§3). Its CID is the store's identity in `store:`.
  - **When it is written.** It is appended once, by the first act under the new binary that holds
    authority over the served store (§7): `epr peer serve` start, or a station verb on that
    store. The first incarnation record in ledger order is the identity.
  - **Why a record, and not a side file.** It sits in the append-only ledger, so it is immutable
    and repair-stable. A side file could be lost and re-minted, and that would change the bytes
    of every later crossing event.
  - **Copies.** A store that is copied with its incarnation record is ruled one lineage. A copy
    is the same history up to the copy; where the two diverge, the chains read `contested`.
- **Backfill happens once, at the incarnation.** The pass that writes the incarnation record also
  writes the crossing events for the records before it, in ledger order, so each station's chain
  has one root.
  - **Which records.** A pre-incarnation record is backfilled when it joins a station declared at
    `declared-at:`, judged by `stations::station_join` over `stations::declared_captured` of that
    commit's tree. That input is a commit's bytes, so it cannot change, and a repair of an
    interrupted incarnation pass picks out the same set.
  - **Which records stay local.** Records that reach a station only through a mapping ruling
    (first slice §7.2) stay local, as do records that join no station declared at that commit.
  - **After the pass.** `--backfill` is refused once the store holds any crossing event. There is
    no later backfill, because a later one would add a second root, which §5 reads as
    `contested`.
- **A station whose records straddle the incarnation.**
  - **Its earlier records joined a station declared at `declared-at:`.** They are backfilled, and
    its chain runs through them into the later records, in ledger order, with one root.
  - **Its earlier records did not join.** For example, the station was declared after
    `declared-at:`, or its records were joined only by a mapping ruling. Those records stay
    local, and the chain's root is the station's first record after the incarnation. A crossed
    fulfilment, verdict or acceptance whose `commitment:` names a claim that stayed local reads
    as an unjoined record on a sibling: information, as §8 says.
- **The chain.** `prev:` names the crossing event of the previous station record on the same
  station in the same store, in ledger order. A chain is keyed by (device, store incarnation,
  station).
- **Complete prefix.** The receiver reads each chain from its root along `prev:`. The longest
  gap-free prefix is a state its origin held. Records past a gap read "pending from <device>: N",
  as information.
- **Current state.** The receiver replays the origin's first-slice §6 rules over that prefix, in
  chain order:
  - the newest commitment decides;
  - a claim that a later `supersedes:` names is history;
  - fulfilment, verdict and appointment attach by `commitment:`;
  - the current acceptance is the newest one not named by a later `supersedes:`.
- **Contested.** Any of these reads `contested on <device>`:
  - two roots for one key;
  - two events that name one `prev:`;
  - two different events that name one `record:`.
- **Withdrawal.** Readings are computed afresh from the ledger on each read. So a fork that a
  later fold reveals withdraws the descendants it had shown. The arrival file is rewritten each
  pass, and is re-checked when read (§6).
- **The join.** It is keyed on `record:` and `commitment:` after `via:` is removed. It does not
  key on a folded event's CID, or on the station slot alone.

## 6. Binding: a device-signed serve statement (trustful)

**The statement.** `epr peer serve` signs, with the device key, a serve statement:
`{device: <did:key>, chain root, repository: <the served checkout's repository agent>, stores:
[<incarnation CID>, …]}`. It uses `peer.rs`'s Ed25519 device signer, not the iroh endpoint key,
and places the statement at `channel/binding`. The list only grows. The serve start line prints
it.

**When a record binds.** The receiver joins a crossed record only when all of these hold at the
time of the read:

1. **Current admission.** The sender's DID is admitted in this steward's admission set as it
   stands now, read once per consequential read. It is not enough that it was admitted when the
   record was folded. A revoked or contested device's records already in the ledger stop binding
   at the next read.
2. **The statement.** The sender's serve statement verifies under `device_key::verify` against
   that DID, and names this checkout's repository agent.
3. **The store.** The record's `store:` is listed in the statement.
4. **The station.** The record's subject is a station this checkout declares. If it is not, the
   record reads "not declared here", as information.

**The cache follows accepted heads only.** A verified statement is cached in
`.eprfs/status/crossing-binding.json` together with the `(seq, root)` of the channel head it was
read from. The cache is updated only from a head that `announce.rs` accepts:
- not `Rollback`, not `Replayed`, and not forged;
- with a `seq` higher than the cached one.

A grow-only list replayed from an old head can only hold fewer stores. Even so, it does not replace
a newer one (§10 binding test).

**Keys:**
- **Endpoint rotation** (a new iroh node id, the same device key) keeps the DID and the
  statement, so nothing needs rebinding.
- **Device-key replacement** produces a new DID, which is a new device:
  - it binds only through its own admission and its own statement, which must list the stores it
    serves. Nothing is inherited from the old DID;
  - records it re-serves arrive with `via:<new DID>`, and the join on `record:` treats them as the
    same records;
  - the old DID's records stop binding when its admission ends (check 1).

**Every consequential read rechecks.** These readers each re-check checks 1 to 3, rather than
trusting what was folded or cached:
- `epr flow context`;
- the arrival pass;
- the arrival reader `epr flow stations --arrival`, which re-checks the current admission of
  every device named in the cached rows, and drops the rows of a device no longer admitted;
- the tick guard.

**The trust profile, plainly.** A record binds when an admitted sibling device of this steward
signs that it serves this repository's store. This is trustful, among the steward's own devices,
as the repository's stance asks: "design trustful, not trustless". It verifies who says so, not
that the store truly belongs to this repository. The trustless residual is named and not closed:
an admitted device that lies, or is mistaken, binds what it signs while it stays admitted. The
remedy is to revoke its admission, which check 1 makes take effect at the next read.

**Crossing ships with the statement, not before it.** `commit:` is not carried.

**No crossed record suppresses work (integrator decision, 2026-12-13).** A record that fails
checks 1 to 3 reads `crossed, not bound`. Pending, contested and undeclared records are information
too. In this landing a bound crossed record is also information only: no crossed record, bound or
not, changes a count, the arrival line, the choice of next station, or whether a station is
actionable (§8, §10). It adds an annotation and a crossed line. Letting a bound crossed claim take
a station out of a sibling's unclaimed count and out of "next" is a later station, after the
binding, historical-eligibility and emission defects the review found are fixed (report, "Phase B
confirm fixes").

## 7. Recovery before exposure

- **Record first.** A verb appends its record, then its crossing event, in one batch. A crash
  between the two lines leaves a record without its crossing event, not the reverse, because the
  record is first in the batch.
- **Emission needs authority.** A verb emits a crossing event only when its store is the served
  store (the authority below). A record in a store that is not served gets none: such records do
  not cross (§11).
- **Repair is one memoized pass.** `ensure_crossings(store)` runs inside one store transaction,
  so it sees a concurrent verb's appends. It makes one pass over the ledger in order:
  - it keeps, per station, the last crossing CID;
  - it derives each record's event from that running `prev:`;
  - it appends the events that are missing.

  The pass is linear in records. It is idempotent, because the inputs are immutable (§3). It
  crosses the records that follow the incarnation record, and the backfill set that the
  incarnation record's `declared-at:` fixes (§5). Nothing else crosses from before the
  incarnation.
- **Where repair runs:**
  - inside each station verb on the served store, over the records the verb has already read;
  - in `epr peer serve` after `PeerDaemon::start` has recorded the store. A projection that races
    it is safe, because a gap holds the receiver at the prefix;
  - as `epr flow station cross --repair`. There is no separate `--backfill` after the
    incarnation pass (§5).
- **Authority is positive.** A new `served_store_authority(root)` grants authority only when
  `HeadTable.store` is `Some(StorePlace { root, log })`, its canonical `root` is the command's own
  checkout, and its `log` exists. It refuses, printing the command for the right checkout, when:
  - no store is recorded;
  - the store is another checkout, including one named by `--root`;
  - the store is a worktree, retired or archive store;
  - the log is missing, which also prevents `SidecarFlowStore::open` from creating one.

  `intend::served_store_guard` is not reused, because it passes when no store is recorded.
- **Serve and check.** `serve` with a foreign `--root` serves without repair, and prints the
  count of missing crossing events. `serve --check` writes nothing and only reports that count.
- **A gap is safe.** A later record's event names the missing one in `prev:`, so the receiver
  holds at the prefix. `epr peer status` counts the records that have no crossing event.

## 8. How a crossed record reads

Only a bound record (§6) in its chain's complete prefix (§5) changes anything here. The device's
own state is unchanged. `<device>` is the roster's label, else its short did:key.

| crossed, bound, current | reads | actionable here? | counted here? |
|---|---|---|---|
| standing claim | `claimed on <device>` | no | no |
| fulfilment | `fulfilled on <device>` | no | no |
| verdict | `reviewed on <device>: approved` / `: changes-requested` | no | no |
| appointment | `appointed on <device>` | no | no |
| acceptance, approved | `accepted on <device>` | no | no |
| acceptance, changes-requested | `acceptance refused on <device>: changes requested` | no | no |
| superseded acceptance | history under the current one | no | no |

The following are information only. They do not change the station's state, its actionability,
any count, the arrival line or the choice of next station:
- `crossed, not bound`;
- `pending from`;
- `contested on`;
- unjoined records;
- "not declared here".

- **"Counted"** means the habit register, reconciliation, `epr flow report` and acceptance
  replay. The envelope filter (§3) keeps crossing events out of all of them, own and folded alike.
- **A local claim over a bound crossed standing claim** warns and is not refused.
- **Wording.** A crossed claim's `wording:` is judged against this checkout's span digest.
- **Arrival.** `flow/arrival.rs` counts every local candidate and chooses "next" from them alone;
  a bound crossed claim only adds "claimed on <device>: N" (the integrator's annotate-only decision,
  2026-12-13; suppression is a later station). The arrival reader re-checks admission (§6).
  `LEDGER_SCOPE` and the arrival text become "this device's ledger and what has folded from
  <devices>".
- **Intents need not cross.** A station intent is a pure function of (habit, name).
- **Tick guard evidence.** When the guard gains `refuse` (§11), a typed tick passes on a local
  fulfilment by a registered actor, or on a crossed fulfilment that is bound and current. Anything
  else warns. Neither kind is counted as this device's work.

## 9. Release cost (measured 2026-12-13 on c4f4c241c8)

Each path below was measured with a no-op edit (reverted) using
`GATE_CHANGED_FILES=<one path> node genesis/orchestrator/gate-preflight.mjs --fleet-roll`, outside
a push, and with `graph-walker.mjs`.

| path | fleet-roll | pipelines CI selects |
|---|---|---|
| `epr-cli/src/flow/arrival.rs`, `epr-cli/src/peer.rs` | no row, exit 0 | cargo-bridge, jenkins-bridge, elohim-eprfs, elohim-orchestrator |
| `eprfs-peer/src/allow.rs`, `rules.rs`, `daemon.rs`, `channel.rs`, `fold.rs` | no row, exit 0 | the same four |
| `genesis/agentic/pool-policy.json` | no row, exit 0 | none (gates: eprfs-live-corpus, address-profile-lint, agentic-shift, agentic-tools, orchestrator, orchestrator-tree) |
| `elohim/epr-rea/src/model.rs` (not touched) | WARN: Edge build and deploy | ten, elohim-edge among them |

- **No Edge roll.** No fix needs `epr-rea`.
- **No version bump.** `epr-cli` and `eprfs-peer` are `publish = false`. No dependency, workspace
  manifest or lockfile moves.
- **The policy lands with the code.** `pool-policy.json` is gate governance, so it lands in the
  same change as the code.
- **Preflights.** Each landing re-runs `--fleet-roll` and `--doc-cut` on its candidate head.

**Rollout: a refused leaf is not offered again today, so re-listing is part of the landing.**
This was read from the `eprfs-peer` code on 2026-12-13.

- **Why a refused leaf is lost.** `fold_events_admitted` refuses an event that the receiver's
  allow-list does not admit. The daemon still records the head as folded (`daemon.rs`,
  `channel.folded` on a complete report) and puts the refused CID in its nack set. The next fold
  diffs from that root (`since` = `last_folded`), and `fold.rs` `fetch_channel_for` lists only the
  entries that the diff adds. `known` holds only appended CIDs, so a refused leaf is offered again
  only when the fold falls back to a full `list`. That happens when the diff base has no cached
  verified node, or when the sender no longer retains the base root (16 roots,
  `RETAINED_ROOTS`). That is incidental and not guaranteed. `reload_rules` reprojects this
  device's own channel (`reproject = true`), but it does not reset any fold base. So one station
  leaf nacked before an upgrade could hold that station's chain at its prefix for good.
- **The fix, in `eprfs-peer`.** When the rules digest changes, every device's next fold is a full
  listing:
  - in `reload_rules`, when `old != new`;
  - at daemon start, when the loaded digest differs from the one recorded in the head table's
    `RulesState`.

  Only the fold base is reset (`since` = `None` for that device's next fold). The head table's
  `seq` and rollback state are kept. The `known` filter still fetches only leaves that were not
  appended before, so the cost is one listing of event names per device per change of rules. Leaves that were refused
  and are now admitted are appended, and the nack set for the new digest shrinks, which
  reprojects. The change touches `daemon.rs` only, which selects no Edge pipeline (§9).

## 10. Verification

**Household fixture** (`epr-cli/tests/peer.rs`, `household()`; B serves and A folds):

- **All five kinds.** On B: actor claim, then claim, fulfil, a verdict by a second actor,
  `--appoint` and acceptance. A reads each of them as in §8. The station is not actionable on A,
  and A's own records are byte-for-byte unchanged.
- **Envelopes.** On B, a claim that supersedes another emits its envelope. On both A and B, every
  one of these stays exactly as it was without envelopes:
  - each commitment's acceptance status, with no `revalidation-required`;
  - reconciliation;
  - actionable state;
  - stocks and the report.
- **Admission.** Each of these is refused at A's fold and at B's projection, and leaves A's state
  unchanged:
  - an event with `fulfills: [<A's claim>]`;
  - an extra or duplicated slot, a missing `record:`, `resource` ≠ `record:`, or more than 2 KiB;
  - a kind off the list.
- **Every path.** The validator applies at daemon start, after `reload_rules` (with the policy
  edited while serving), and in `epr flow fold`.
  - `station-record@1` under `crosses` is refused, even with `ShapeRegistry::none()`.
  - A missing shape admits none of the measure and says so.
  - A `landed` event with `satisfies` still crosses and settles.
- **Binding:**
  - a store that B's statement does not list reads `crossed, not bound`;
  - a statement under another key, or naming another repository, binds nothing;
  - after B's admission is contested, and with nothing further published by B, B's folded records
    stop binding at A's next `context` read and at the arrival reader;
  - a statement from a replayed or lower-`seq` head does not replace the cache;
  - a device-key replacement binds only through the new DID's own statement;
  - unbound, pending, contested and undeclared records leave A's counts, arrival rows and next
    station as they were.
- **Order:**
  - equal timestamps and reversed delivery give the origin's current state;
  - a partial fold shows the prefix and `pending`;
  - two fresh stores on B that begin with the same station have distinct incarnations and read as
    two chains;
  - a fork appended by a later fold withdraws the descendants shown before it.
- **Outcome.** `changes-requested` reads `acceptance refused on b`, and a superseded acceptance
  reads as history.
- **Interruption and repair:**
  - a record with no crossing event is repaired by the next verb, by serve start, or by
    `--repair`;
  - repair after the declaration is edited gives byte-identical events;
  - a retried verb writes the missing event;
  - repair refuses with no recorded store, with a foreign `--root`, on a worktree store and on a
    missing log;
  - `serve --check` leaves the store's bytes unchanged;
  - repair over N records reads the ledger once;
  - the incarnation pass backfills the pre-incarnation records that join a station declared at
    `declared-at:`, in one chain per station with a single root;
  - `--backfill` is refused once any crossing event exists;
  - a station declared after `declared-at:` roots its chain at its first post-incarnation record,
    and a crossed fulfilment of its local-only claim reads unjoined on A;
  - an interrupted incarnation pass, repaired, picks out the same backfill set;
  - records joined only by a mapping ruling stay local.
- **Re-listing after an upgrade:**
  - A, whose policy lacks the shape, folds B's station event, refuses it and records the head.
  - A's policy file is then edited so that the shape is admitted. `reload_rules` sees the new
    digest, the next fold is a full listing, the event is appended, and A's nack set for the new
    digest no longer holds it.
  - The same happens across a daemon restart with the new policy.
  - A comment-only policy edit (same digest) triggers no full listing.
- **Policy pin.** `station-record@1` is under `shaped`, not under `crosses`.

**Live proof** on Shem and ethosengine, both on the landed dev with serve restarted:

1. Each serve start line prints its statement and incarnation.
2. `epr peer status` shows no withheld row, no missing-shape row, and no record without a crossing
   event.
3. A real station claimed on one device reads `claimed on <device>` on the other within one fold.
4. Its fulfilment follows, and the arrival line counts the station.

**Gates:** the epr-cli suite, clippy `-D warnings`, fmt, `just gate rust-style`, `just gate eprfs`,
`just gate orchestrator`, and the gates the policy file selects.

## 11. Out, deferred, and residual

- **One store per repository (§14, first half): out.** Only the served store emits crossing
  events. A record in a linked worktree's store does not cross. A station meant to be seen on a
  sibling is claimed and fulfilled against the main checkout's ledger.
- **Acting on a crossed record: built for review, appointment and acceptance (§13, ruling of
  2026-12-21).** A seat here may record a verdict, an appointment or an acceptance on a commitment
  that is bound, current and fulfilled on an admitted sibling and whose station is declared here,
  by its exact CID. The record stays in this device's ledger and crosses as `station-record@2`
  with its actor claim, session and independence criterion. Only the commitment's home device
  counts it, after its own checks (`station_crossing/household.rs`). Every other act on a crossed
  commitment (a fulfilment, a binding or rewording ruling, a claim) is refused, as before.
- **Residual, one steward:** today every admitted device is the same human's, so "another device"
  is the whole of the independence a crossed review or acceptance carries. The criterion is named
  once (`household::CRITERION_IN_FORCE`, `device@1`); its next value is a device of another
  steward, and an acceptance stating an older criterion stops counting when it changes.
- **Residual, forged word:** a compromised admitted device can invent a reviewer's claim, a session
  and the steward's word under its own signature, and they count on the home device until that
  device is revoked. Revocation is the cure: at the next read every record from that device stops
  counting, legitimate ones included.
- **Residual, sibling appointment and bindings:** an appointment recorded on a sibling cannot pin
  an `implementer-binding:` witness, so a commitment attributed by a `--bind-actor` ruling is
  accepted only through an appointment recorded on its home device. The acceptance report's bytes
  must be present on the home checkout for the home device to validate them.
- **Kinds beyond the five: deferred.** A crossed claim can read `stale` after its origin has
  cleared it.
- **Tick guard `refuse`: deferred** to the landing after the live proof. Root `CLAUDE.md` and
  agents-arrive-briefed §1.4 are corrected in that landing, by the coordinator.
- **Links on existing measures: unchanged by choice** (§3).
- **Residual, trustless:** an admitted device that lies or is mistaken binds what it signs until
  its admission is revoked (§6).
- **Residual, copies:** a store copied with its incarnation is ruled one lineage (§5).
- **Compartments: not decided here** (first slice §16).

## 12. Review record

Three Codex passes reviewed this design:
- `genesis/local-dev/plan-ledger-drift/review/codex-cross-design-receipt.md`
- `codex-cross-design-confirm-receipt.md`
- `codex-cross-design-confirm3-receipt.md`

Each returned BUILD AFTER FIXES. Fable then read revision 4
(`genesis/local-dev/station-catch-up/fable-answers-2.md` §4). Each claim was checked against the
code before it was accepted.
Revision 2 wrongly took a ledger sample with no folded links as evidence that a no-links rule was
safe; `intend.rs` `land` shows otherwise.

| # | finding | revision 2 | revision 3 | revision 4 | revision 5 (Fable) |
|---|---|---|---|---|---|
| 1 | binding | `commit:` ancestry | signed serve statement, trustful profile; unbound records are information only (accepted) | current admission rechecked on every consequential read, the arrival reader included; the cache follows accepted heads by `seq`; endpoint rotation needs no rebinding, key replacement binds only by the new DID (§6) | unchanged; §13 records that crossed records inform only and actor claims do not cross |
| 2 | admission | shape in `admits` | registry required; all paths (fixed) | full constructor migration and caller list; derived `Default` removed; `SHAPED_ONLY` refuses under `crosses` independent of the registry (§4) | unchanged |
| — | landing settlement | — | no-links scoped to `station-record@1` (fixed) | unchanged | unchanged |
| 3 | repair | record-first, repair | immutable inputs, linear, non-writing check (fixed) | positive `served_store_authority` on `HeadTable.store`; `served_store_guard` is not reused; emission only on the served store (§7) | unchanged |
| 4 | acceptance outcome | carried | fixed | unchanged | unchanged |
| 5 | order | `prev:` chain | `store:` and withdrawal | a persistent `store:incarnation` record as the store identity; a copied store is ruled one lineage (§5) | backfill once at the incarnation, fixed by `declared-at:`; `--backfill` refused afterwards; straddling stations specified (§5) |
| 6 | tick guard | evidence vs counting | fixed | unchanged | unchanged |
| new | envelopes leak into evidence replay | — | — | `is_crossing_envelope` applied at the local record-loading boundary before any slot is read; a test pins acceptance and actionable state (§3, §10) | unchanged |
| new | a leaf nacked before an upgrade is not re-offered | — | — | open question | answered from code: not re-offered; a full listing on rules-digest change, with its test (§9, §10) |

## 13. For the steward's word

**Ruled 2026-12-14** by the steward (human:matthew), answering in session ebb99316, and recorded as
ruling notes on this document: trust profile, "Accept, inform only (Recommended)"; records made
before the landing, "Backfill once (Recommended)"; the policy key, "Add the key (Recommended)".
The items below are what was asked.

- **The trust profile.** A record binds when an admitted sibling device of this steward signs that
  it serves this repository's store. That is trustful, not trustless. An admitted device that lies
  or is mistaken binds what it signs until its admission is revoked, and revocation takes effect at
  the next read.
- **What the trustful binding is accepted for.** Crossed records **inform only**. A bound crossed
  record is counted nowhere and cannot be acted on. In this landing it does not even leave a
  station out of a sibling's unclaimed count or out of "next": it annotates only. Actor claims do not cross: the envelope carries
  `provider` and no `actor-claim:` slot, so a crossed verdict cannot satisfy the first slice's
  §7.5 on another device. When "acting on a crossed record" is designed (§11), the binding is
  argued again. (This is Fable's condition for accepting it, 2026-12-13.)
- **Reopened 2026-12-21 for review, appointment and acceptance.** The steward (human:matthew)
  answered four questions in the coordinator session of 2026-12-21
  (`genesis/local-dev/swarm-1221/review-crosses-design.md`, "Steward's answers"):
  1. "Inform only" and "actor claims do not cross" are overturned for the review, the appointment
     and the acceptance of stations. A seat's verdict, appointment or acceptance crosses as
     `station-record@2`, which adds its `actor-claim:`, `session:` and `independence:` (and, for an
     appointment or an acceptance, its links). `station-record@1` keeps its bytes and CIDs; a record
     carries the new slots only when its note states an independence criterion.
  2. Independence across devices is one declared criterion, named in one place. Today it is
     `device@1`: another admitted device of the same steward, whose serve statement does not list
     the home device's store. Tomorrow it is a device of another steward, when other developers
     arrive, under a council-driven layer. The role title is not consulted across devices; on one
     device the rules stay as they are (another claim, another actor, another session). A reading
     on the home device names the criterion the deciding acceptance met.
  3. The steward's word is evidenced as today, under the accepting device's signature. The
     residual is named in §11, and revocation is its cure.
  4. A revoked device's records stop counting at the next read.

  The home device reads a sibling's attributed record only when its sender is admitted now and
  bound (§6), the record lies in its chain's gap-free uncontested prefix (§5; past a gap it reads
  `unknown`), the sender's statement does not list the home store, it states the criterion in
  force, its station is the commitment's and is declared here, and the commitment is current and
  fulfilled here. It then replays the record through the same acceptance rules a local note meets.
  A sibling's own replay of the home device's chain never reads accepted.
- **Records made before the landing.** These precede a store's incarnation. They are backfilled
  once, in the incarnation pass, when they join a station declared at `declared-at:` (§5); Fable
  recommends this. If the steward rules against backfill, the incarnation pass crosses nothing
  from before it, and a post-landing fulfilment of a pre-landing claim reads unjoined on a
  sibling. That will be the common case for weeks.
- **The new policy key** `berth.channel.shaped` (§4).

## Stations this design is carried by

The crossing itself is built (`elohim/eprfs/epr-cli/src/flow/station_crossing.rs`). Section 11 defers the tick guard's `refuse` to the landing after the live proof; that is declared as a station. Peer-claim is the consumer that subtracts crossed claims from a sibling's unclaimed count, which this landing deliberately leaves at annotation (section 13). Rough edges of adoption are rows of `genesis/data/timeline/backlog/plan-ledger-drift-catchup-followups.md`.

- [ ] **Tick-guard-refuse — the station tick guard refuses a ticked reference line that no fulfilment backs, once crossed station records have their live proof between the steward's devices** (serves acts-attributed-to-participants)

- [ ] **Peer-claim — Fresh bound station claims leave unclaimed and next on every caught-up device without preventing a local claim** (serves agents-arrive-briefed)

- [ ] **Cross-live-proof — a real station claimed on Shem or ethosengine reads claimed on that device on the other within one fold, and its fulfilment follows, with both devices on the landed dev and serve restarted** (serves agents-arrive-briefed)
