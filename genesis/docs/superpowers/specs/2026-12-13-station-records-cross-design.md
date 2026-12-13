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
§14, "One store per repository", stays out; §11 says what that costs. The 2026-12-10 station
design §11 leaves crossing to this document. This is revision 3. It answers two Codex reviews
(§12).

## 2. What already exists

- **What crosses, and how.** Only `FlowEvent`s cross. `eprfs-peer/src/channel.rs`
  `project_channel` places each event that the allow-list admits in this device's channel tree.
  Another device's `fold.rs` `fold_events` appends each one with a `via:<did:key>` slot. It
  refuses (nacks) whatever its own allow-list does not admit.
- **What the allow-list checks.** `allow.rs` `CrossingAllowList::admits` checks, after slots 0
  and 1, exactly one `measure:` and one `reason:<kind>` listed in `berth.channel.crosses`. It does
  not check links, other slots or size.
- **Where the rules are built.** The allow-list is built in three places: the daemon at start,
  `daemon.rs` `reload_rules` when the policy file changes, and `epr-cli` `peer.rs` `allow_list`
  for the `epr flow fold` verb.
- **Folded links count locally.** `claim.rs` `standing_claims` counts every event's `fulfills`
  with no `via:` check.
- **Existing measures carry links by design.** `flow/intend.rs` `land` emits
  `satisfies: [intent]` on a `landed` event, and `peer.rs` `intents` applies crossed `landed`
  events through `apply_settlement`. A ledger sample with no folded links does not show that a
  rule refusing links is compatible.
- **The topic is keyed by lineage, not repository.** The gossip topic is keyed by the steward's
  lineage (`daemon.rs` `topic_for`), and admission checks the device. The repository declaration,
  the roster and the root commit are all copied by a fork, so today nothing binds a sibling's
  store to a repository.
- **Batches are not atomic.** `epr-rea/src/sidecar.rs` says multi-record transactions are not
  power-loss atomic.
- **Records share timestamps.** A claim's time is HEAD's author time, and the fold orders a
  sender's unsequenced events by timestamp and then CID, not by its append order.
- **Supersession and refusal exist.** Claims and acceptances can carry `supersedes:`, and an
  acceptance verdict may be `approved` or `changes-requested` (`acceptance.rs`).
- **`FlowEvent` has no prose field.** Commitments do not cross, so a claim crosses only as a
  `FlowEvent` that describes it.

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
    "store:<store identity>",   // the CID of the first record in the store that holds the record
    "record:<CID>", "commitment:<CID>",
    "prev:<CID>",          // absent only on the first in its chain (§5)
    "evidence:<CID>",      // optional, per kind
    "verdict:<approved|changes-requested>",        // required on verdict and accept
    "supersedes:<CID>",    // when the record names one
    "wording:<digest>",    // claim only, when the record carries it
    "address:<habit>/<name>",  // display only, when the record's own classification carries it
    "prose:<text>",        // optional, at most 400 characters
  ],
}
```

- **Immutable inputs only.** Every field comes from the record's own bytes, the store's earlier
  records and the store's first record. The store is append-only, so none of these can change. No
  field reads today's repository declaration, working tree or station declarations. So a repair
  months later derives identical bytes (`flow/station_crossing.rs` `crossing_event`).
- **`record:` and `commitment:` per kind.** For a `claim`, both name the claim's commitment. For
  the other kinds, `record:` names the event and `commitment:` the commitment it targets.
- **`evidence:` per kind.** For a `fulfil`, the report's body CID. For a `verdict`, the
  fulfilment it reviews. For an `accept`, its review. For an `appoint`, the fulfilment it appoints
  over.
- **The prose slot is separate** because `reason:` is the kind.
- **The closed schema**, enforced at admission (§4):
  - each slot above appears at most once, and no other slot may appear;
  - the required slots are present and every CID parses;
  - `resource` equals `record:`;
  - `fulfills` and `satisfies` are empty, and `process` is `None`;
  - the event encodes to at most 2 KiB.
- **The no-links rule belongs to this schema only.** Existing measures' admission is unchanged.
  That is a choice: a blanket rule would break landing settlement (§2), and closing the
  equivalent gap for other measures is not this design's work.
- **Reserved.** `epr flow note --measure station-record@1` is refused.

## 4. Admission fails closed on every path

- **A required shape registry.** `CrossingAllowList` is built only through constructors that take
  a shape registry: `from_policy(policy, &shapes)` and `from_policy_file(path, &shapes)`. No
  constructor goes without one, so the compiler finds every caller. `epr-cli` supplies the
  registry, which holds the `station-record@1` validator. The validator is installed on every
  path that builds rules:
  - the daemon at start and in `daemon.rs` `reload_rules`, passed in `PeerConfig` as the signer
    and verifier closures are;
  - `peer.rs` `allow_list` for `epr flow fold`;
  - projection, which calls `admits` on the same list.
- **A new policy key, and refusals in both directions.** The measure is listed under a new key,
  `berth.channel.shaped`: `{"station-record@1": {"kinds": [the five], "shape":
  "station-record@1"}}`. Today's binaries read only `berth.channel.crosses`, so they admit none of
  it.
  - A list whose policy names a shape the registry lacks admits nothing of that measure. The
    serve start line, `epr peer status` and `epr flow fold` each name the missing shape.
  - A measure that the registry knows, listed under the legacy `crosses` key, is refused there
    too.
  - The repository policy test asserts that `station-record@1` is absent from `crosses`, because a
    binary from before the landing would admit it there unchecked.
- **The rules digest.** The registered shape's name joins the rules digest (`rules.rs`), so two
  devices that admit differently do not show the same digest.
- **Defence in depth.** The station readers (`claim.rs` `standing_claims`, `fulfill.rs`
  `resolve_commitment`, reconciliation, acceptance) count a `fulfills` link only from an event with
  no `via:` slot. They discard a folded event that fails the shape, which covers a ledger that
  folded before the landing.

## 5. Order and current state: one chain per store and station

- **The chain.** `prev:` names the crossing event of the previous station record on the same
  station in the same store, in ledger order. `store:` names that store by the CID of its first
  record. So a chain is keyed by (device, store identity, station). A device that served another
  checkout earlier holds two separate chains, not two ambiguous roots.
- **Complete prefix.** The receiver reads each chain from its root (no `prev:`) along `prev:`. The
  longest gap-free prefix is a state its origin held. Records past a gap read "pending from
  <device>: N", and only as information.
- **Current state.** The receiver replays the origin's first-slice §6 rules over that prefix, in
  chain order:
  - the newest commitment decides;
  - a claim named by a later `supersedes:` is history;
  - fulfilment, verdict and appointment attach by `commitment:`;
  - the current acceptance on a commitment is the newest not named by a later `supersedes:`.

  Equal timestamps play no part.
- **Contested.** Two roots for one (device, store, station), two events naming one `prev:`, or
  two different events naming one `record:` read `contested on <device>`.
- **Withdrawal.** Readings are computed afresh on each read from the ledger. The one cached
  reading, `.eprfs/status/stations-arrival.json`, is rewritten on each pass. So a fork revealed by
  a later fold withdraws what it had shown: the chain's reading falls back to the prefix before
  the fork, and the descendants are shown as contested information.
- **The join keys.** Records are keyed on `record:` and `commitment:`, read after `via:` is
  removed; not on a folded event's CID or the station slot alone. A record whose `commitment:`
  names no claim in its chain is shown as unjoined information.

## 6. Binding: a device-signed serve statement (a trustful binding)

**What binds.** `epr peer serve` signs a serve statement with this device's key and places it
in its channel tree at `channel/binding`:
`{device: <did:key>, chain root, repository: <the served checkout's repository agent>, store:
<store identity>}`. The statement is a list that only grows: it holds every store this device has
served for a repository. The serve start line prints it, so the person sees what their device
asserts (for example, "serving store bafy… as repo:ethosengine/elohim").

The receiver joins a crossed record only when all of these hold:

1. the sender is an admitted device of this steward (the fold's admission, as today);
2. the sender's serve statement verifies against that device's key, and names this checkout's
   own repository agent;
3. the record's `store:` is a store that the statement lists;
4. the record's subject is a station this checkout declares (`stations::declared`). Otherwise it
   reads "crossed for a station not declared here", as information.

The verified statement is cached in `.eprfs/status/crossing-binding.json` and is re-read when the
sender's leaf changes.

**The trust profile, plainly.** A record binds when an admitted sibling device of this steward
signs that it serves this repository's store. That is a trustful binding, among the steward's own
devices. The repository's stance is to design trustful, not trustless: lean on gates and admission
among one's own devices, and keep trustlessness as an edge profile. The binding does not verify
that the store really belongs to this repository; it verifies who says so. The trustless residual
is named here and not closed. An admitted device that lies or is mistaken binds what it signs: for
example, a device serving a fork checkout signs the copied declaration. Revocation is the existing
remedy: contesting the device's admission (`FoldRevoked`) stops further folds.

**`commit:` is dropped.** Ancestry of a cited commit says nothing about the record: a sibling can
cite any dev ancestor. Station "not declared here" (check 4) already shows when a sibling is ahead.

**Crossing ships with the statement, not before it.** Without check 2, nothing is joined.

**Unbound records do not suppress work.** A record that fails checks 1 to 3 is shown under its
device as `crossed, not bound`, as information. The same holds for a pending record, a contested
record and an undeclared station. None of them changes a count, the arrival line, the choice of
the next station, or whether a station is actionable. Only a bound record in a chain's complete
prefix does that (§8). This rule is pinned by a test (§10).

## 7. Recovery before exposure

- **Record first.** Each verb appends the record, then its crossing event, in one batch. A crash
  between the two lines leaves a record without its crossing event, not the reverse, because the record is first in the batch.
- **One memoized pass.** `ensure_crossings(store)` makes one pass over the ledger in order. It
  keeps, per station, the last crossing CID, and derives each record's event from that running
  `prev:`. It appends the events that are missing. The pass is linear in records, and idempotent
  because each event is a pure function of immutable inputs (§3).
- **Where it runs:**
  - inside each station verb, over the records the verb has already read, before its own append.
    So a retried verb whose record is already present still writes the missing event;
  - at `epr peer serve` start;
  - as `epr flow station cross --repair`, which is also the backfill.
- **Store authority.** Repair writes only the store of the checkout the command runs in. That
  store must also be this device's served store, as recorded in the head table. It refuses, and
  prints the command for the right checkout, in each of these cases:
  - with `--root` naming another checkout;
  - on a worktree store, a retired store or an archive;
  - on a store that does not exist yet, because `SidecarFlowStore::open` would create it.

  `serve` with a foreign `--root` serves without repair and prints the count of missing events.
  `serve --check` writes nothing and reports that count.
- **A gap is safe.** A later record's event names the missing one in `prev:`, so the receiver
  holds at the prefix. `epr peer status` counts records that have no crossing event.

## 8. How a crossed record reads

Only a bound record (§6) in its chain's complete prefix (§5) changes anything here. The device's
own state is unchanged and unqualified. `<device>` is the roster's label, else its short did:key.

| crossed, bound, current | reads | actionable here? | counted here? |
|---|---|---|---|
| standing claim | `claimed on <device>` | no | no |
| fulfilment | `fulfilled on <device>` | no | no |
| verdict | `reviewed on <device>: approved` / `: changes-requested` | no | no |
| appointment | `appointed on <device>` | no | no |
| acceptance, approved | `accepted on <device>` | no | no |
| acceptance, changes-requested | `acceptance refused on <device>: changes requested` | no | no |
| superseded acceptance | history under the current one | no | no |

Anything else reads as information and affects nothing. That covers `crossed, not bound`,
`pending from <device>`, `contested on <device>`, unjoined records and "not declared here". The
station stays actionable as far as they are concerned.

- **"Counted"** means the habit register, reconciliation, `epr flow report` and acceptance
  replay. A crossed acceptance is not an acceptance made here.
- **A local claim over a bound crossed standing claim** prints a warning naming the device. It is
  not refused.
- **Wording.** A crossed claim's `wording:` is judged against this checkout's span digest.
- **Arrival.** `flow/arrival.rs` leaves bound crossed claims out of the unclaimed count and out of
  "next", and adds "claimed on <device>: N". `LEDGER_SCOPE` and the arrival text become "this
  device's ledger and what has folded from <devices>".
- **Intents need not cross.** A station intent is a pure function of (habit, name), so both
  devices mint the same CID.
- **Tick guard evidence.** When the guard gains `refuse` (§11), a typed tick passes on either of
  two things:
  - a local fulfilment by a registered actor;
  - a bound, current crossed fulfilment, named `fulfilled on <device>`.

  Anything else warns and names why. A crossed fulfilment is evidence for the tick. It is not
  counted as this device's work.

## 9. Release cost (measured 2026-12-13 on c4f4c241c8)

Each path was measured with a no-op edit, reverted afterwards:
`GATE_CHANGED_FILES=<one path> node genesis/orchestrator/gate-preflight.mjs --fleet-roll`, run
outside a push, and `graph-walker.mjs` on the same path.

| path | fleet-roll | pipelines CI selects |
|---|---|---|
| `epr-cli/src/flow/arrival.rs`, `epr-cli/src/peer.rs` | no row, exit 0 | cargo-bridge, jenkins-bridge, elohim-eprfs, elohim-orchestrator |
| `eprfs-peer/src/allow.rs`, `rules.rs`, `daemon.rs`, `channel.rs`, `fold.rs` | no row, exit 0 | the same four |
| `genesis/agentic/pool-policy.json` | no row, exit 0 | none (gates: eprfs-live-corpus, address-profile-lint, agentic-shift, agentic-tools, orchestrator, orchestrator-tree) |
| `elohim/epr-rea/src/model.rs` (not touched) | WARN: Edge build and deploy | ten, elohim-edge among them |

- **No Edge roll.** No fix needs `epr-rea`.
- **No version bump.** `epr-cli` and `eprfs-peer` are both `publish = false`. No dependency,
  workspace manifest or lockfile moves.
- **`pool-policy.json` is gate governance.** It lands with the code.
- Each landing re-runs `--fleet-roll` and `--doc-cut` on its candidate head.

**Rollout.** A device admits the measure only once it runs the new `epr peer serve`. Whether a
leaf refused before the receiver upgraded is folded afterwards is measured by the fixture (§10).
If it is not, re-listing on a change of the rules digest is added in `eprfs-peer`.

## 10. Verification

**Household fixture** (`epr-cli/tests/peer.rs`, `household()`: B serves, A folds):

- **All five kinds.** On B: actor claim, then claim, fulfil, a verdict by a second actor,
  `--appoint` and acceptance. A reads each as in §8. The station is not actionable on A, and A's
  own records are byte-for-byte unchanged.
- **Admission.** Each of these is refused at A's fold and nacked, and refused by B's projection.
  A's standing claims and local state are unchanged afterwards:
  - an event with `fulfills: [<A's claim>]`;
  - an extra slot, a duplicated slot, a missing `record:`, `resource` ≠ `record:`, or more than
    2 KiB;
  - a kind off the list.
- **Every rule-building path.** The validator applies on each of them: the daemon at start, after
  `reload_rules` (with the policy file edited while serving), and `epr flow fold`.
  - A policy listing `station-record@1` under `crosses` admits none of it.
  - A registry that lacks the shape admits none, and says so.
  - A `landed` event with `satisfies` still crosses and settles, so existing measures are
    unchanged.
- **Binding:**
  - a record from a store that B's statement does not list reads `crossed, not bound`;
  - a statement signed by a key other than B's, or naming another repository agent, binds
    nothing;
  - after B's admission is contested, nothing more of B's folds;
  - unbound, pending, contested and undeclared records leave A's counts, arrival rows and next
    station exactly as they were without them.
- **Order:**
  - equal timestamps and reversed delivery give the origin's current state;
  - a fold that stopped short shows the earlier prefix and `pending`;
  - two stores from one device read as two chains;
  - a fork appended by a later fold withdraws the descendants shown before it;
  - two roots for one (device, store, station) read `contested`.
- **Outcome:**
  - `changes-requested` reads `acceptance refused on b`;
  - a superseded acceptance reads as history.
- **Interruption and repair:**
  - a record written without its crossing event is repaired by the next verb, a serve start or
    `--repair`, and only then does A read past it;
  - a repair after the repository declaration is edited derives byte-identical events;
  - a retried verb over a present record writes the missing event;
  - repair refuses a foreign `--root`, a worktree store and a missing store;
  - `serve --check` leaves the store's bytes unchanged;
  - repair over N records reads the ledger once (a counter in the test).
- **Rollout.** An event refused while A's binary lacks the shape is folded, or not, after A
  upgrades. The test records which.
- **Policy pin.** The repository's policy lists `station-record@1` under `shaped` and not under
  `crosses`.

**Live proof** on Shem and ethosengine, both on the landed dev with serve restarted:

1. Each serve start line prints its serve statement.
2. `epr peer status` shows no withheld or missing-shape row and no records without a crossing
   event.
3. A real station claimed on one device reads `claimed on <device>` on the other within one fold,
   and its fulfilment follows the same way.
4. The arrival line counts the station as claimed there.

**Gates:** the epr-cli suite, clippy `-D warnings`, fmt, `just gate rust-style`, `just gate eprfs`,
`just gate orchestrator`, and the gates the policy file selects.

## 11. Out, deferred, and residual

- **One store per repository (§14, first half): out.** A record in a linked worktree's store does
  not reach the main ledger (first slice §7.1), so it does not cross. A station meant to be seen
  on a sibling is claimed and fulfilled against the main checkout's ledger.
- **Acting on a crossed record: deferred.** A verdict, appointment or acceptance here over a
  commitment held only on a sibling is refused, as today. Acceptance replay needs bytes, reports
  and actor pins that are checkout-local.
- **Kinds beyond the five: deferred.** A crossed claim can read `stale` after its origin has
  cleared it.
- **Tick guard `refuse`: deferred** to the landing after the live proof, with §8's evidence
  contract. Root `CLAUDE.md` and agents-arrive-briefed §1.4 are corrected in that landing by the
  coordinator.
- **Links on existing measures: unchanged by choice** (§3). Their equivalent gap is covered here
  only by the station readers' `via:` defence.
- **Residual, trustless:** an admitted device that lies or is mistaken binds what it signs (§6).
- **Compartments: not decided here** (first slice §16).

## 12. Review record

Revision 1 received BUILD AFTER FIXES
(`genesis/local-dev/plan-ledger-drift/review/codex-cross-design-receipt.md`). Revision 2 was
confirmed as BUILD AFTER FIXES (`codex-cross-design-confirm-receipt.md`). Each claim was checked
against the code before it was accepted. Revision 2 misread one thing: it took a sample of the
ledger with no folded links as evidence that a rule refusing links was safe. The code says
otherwise (`intend.rs` `land`).

| # | finding | revision 2 | confirmation | revision 3 |
|---|---|---|---|---|
| 1 | binding verifies one declaration twice | `commit:` ancestry | not fixed: a sibling can cite any dev ancestor; unbound records suppressed work | a device-signed serve statement (§6), with the trust profile stated plainly; `commit:` dropped; unbound records are information only |
| 2 | malformed event can clear a local claim | shape in `admits`; `shaped` key; no links on every measure; reader defence | partly: `allow_list` and `reload_rules` build rules separately; legacy `crosses` path open | the registry is required by every constructor and installed on all three paths; the measure is refused under `crosses`; fails closed (§4) |
| new | no-links on every measure breaks landing settlement | — | blocker (`intend.rs` `land`, `peer.rs` `intents`) | no-links scoped to `station-record@1`; existing measures unchanged, named as the choice (§3) |
| 3 | batches not power-loss atomic | record first; repair in verbs, serve, `--repair` | partly: declaration-dependent bytes; no store authority; `--check` | inputs are the record's bytes and append-only store facts; repair writes only its own served store, refuses others; `--check` is non-writing; one linear memoized pass (§3, §7) |
| 4 | changes-requested crosses as accepted | outcome and `supersedes:` carried | fixed | unchanged |
| 5 | origin order lost | `prev:` chain | partly: store restarts ambiguous; no withdrawal; quadratic repair | `store:` identity keys the chain; a later fork withdraws descendants; repair is one pass (§5, §7) |
| 6 | tick guard evidence (advisory) | evidence vs counting | fixed, conditional on binding | unchanged; now rests on the §6 binding |

## 13. For the steward's word

- **The trust profile.** A record binds when an admitted sibling device of this steward signs that
  it serves this repository's store. That is trustful, not trustless. An admitted device that lies
  or is mistaken binds what it signs, and revocation of its admission is the remedy (§6).
- **Records made before the landing.** These were made under the statement that station records
  do not cross. The backfill (`--repair`) would cross them, and they bind like any record of a
  served store. Run the backfill, or cross only records made from the landing on.
- **The new policy key** `berth.channel.shaped` (§4).
