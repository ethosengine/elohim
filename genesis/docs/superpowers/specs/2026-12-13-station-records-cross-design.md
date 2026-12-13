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

This design answers the first slice's §14 "Crossing" requirements one by one (§3 to §8). The other
half of §14, "One store per repository", stays out, and §9 says what leaving it out costs. The
2026-12-10 station design §11 leaves crossing to this document and changes nothing in it.

## 2. What already exists

- Only `FlowEvent`s cross. `eprfs-peer/src/channel.rs` `project_channel` places each event the
  allow-list admits in this device's channel tree. Another device's `fold.rs` `fold_events` appends
  each one to its own `flows.jsonl` with a `via:<did:key>` slot (`with_via`), and refuses (nacks)
  any event its own allow-list does not admit.
- The allow-list (`eprfs-peer/src/allow.rs` `CrossingAllowList::admits`) is
  `berth.channel.crosses` in `genesis/agentic/pool-policy.json`. An event is admitted when, after
  slots 0 and 1, it carries exactly one `measure:` and exactly one `reason:<kind>` that the list
  names, and no `via:` slot. Nothing else in the event is checked.
- The gossip topic is keyed by the steward's lineage (`daemon.rs` `topic_for(&config.chain_root)`),
  and admission checks the device and not the repository (`admission.rs`, `allow.rs`).
- `FlowEvent` (`elohim/epr-rea/src/model.rs`) has no prose field. Its `classified_as` slots are tag
  first, subject second, then prefixed slots.
- Commitments do not cross. A claim is a `Commitment`, so a claim can cross only as a `FlowEvent`
  that describes it.
- `epr-cli/src/peer.rs` `CROSSING_INTENT_MEASURES` names the measures a writer emits only so that
  they cross. Its test `the_repository_policy_crosses_every_crossing_intent_measure` fails when the
  repository's policy omits one of them.

## 3. The crossing event

One new measure, `station-record@1`, with five kinds: `claim`, `fulfil`, `verdict`, `appoint`,
`accept`. A record of any other kind, such as a ruling, a mapping, a retraction or an observation
note, does not cross (§9).

```
FlowEvent {
  action: Cite,
  provider: <the cited record's actor, exactly as recorded>,
  receiver: <repository agent, flow/repository.rs repository_agent>,
  resource: <record CID>,
  quantity: Count { value: 1, unit: "station-record" },
  process: None,
  in_scope_of: <repository scope, flow/repository.rs repository_scope>,
  fulfills: [], satisfies: [],
  occurred_at: <the cited record's own time>,
  classified_as: [
    "station:record",                 // slot 0, tag
    "<station intent CID>",           // slot 1, subject
    "measure:station-record@1",
    "reason:<kind>",                  // the allow-listed kind; never prose
    "record:<CID of the record>",
    "commitment:<CID of the claim it belongs to>",
    "evidence:<CID>",                 // per kind, below; absent when the kind has none
    "verdict:<approved|changes-requested>",   // verdict only
    "address:<habit>/<name>",         // display only; never joined
    "wording:<digest>",               // claim only, copied from the claim when present
    "prose:<text>",                   // the record's reason text, at most 400 characters
  ],
}
```

- **`record:` and `commitment:` per kind.** For a `claim`, both name the claim's commitment CID.
  For the other kinds, `record:` names the event (fulfilment, verdict note, appointment note or
  acceptance note), and `commitment:` names the commitment it targets.
- **`evidence:` per kind.** For a `fulfil`, the report's body CID. For a `verdict`, the fulfilment
  it reviews. For an `accept`, the review it rests on (its `review:` slot). For an `appoint`, the
  fulfilment it appoints over. When the record names none, the slot is absent.
- **The prose slot is separate** because `reason:` is the kind. A second `reason:` slot would make
  `single_slot` fail, and admission would then refuse the event.
- **No `fulfills` or `satisfies`.** Any `fulfills` link removes a claim from the standing set
  (`claim.rs` `standing_claims`). So a crossing event discharges, satisfies and targets
  nothing in either ledger (pinned by the §8 test that a claim stays standing). It only cites.
- **A pure function of the record.** `flow/station_crossing.rs` `crossing_event(record, station)`
  derives every field from the cited record, its station and the repository declaration. So two
  emissions of one record have one CID, and a fold appends it once.
- **Size.** Under 1 KB with the prose capped, far below the fold's 64 KiB per-event limit
  (`MAX_EVENT_BYTES`). About 50 stations a year per habit, at five records each, is far below
  `MAX_FOLD_EVENTS`.

**Who emits it: the verb.** `claim.rs`, `fulfill.rs` and `note.rs` (verdict, `--appoint`,
`--purpose acceptance`) append the crossing event in the same `append_batch` as the record. Each
verb today calls `append` or `append_batch` once. The verb is chosen over a projector over the
ledger for three reasons:

1. It is atomic. No crossing event exists without its record, and no record waits on a later pass
   before it crosses.
2. A projector inside channel projection would put station semantics into `eprfs-peer`, which is
   generic, policy-driven and shared with berth, gate verdicts and artifacts.
3. A projector that appends to the ledger runs later, as a tool, and has to read the whole store.
   One bound read of the 29 MB main store takes 2.8 s on Shem, which is too slow for the hook
   budgets.

Records written before the landing are emitted once by `epr flow station cross --backfill`, run
under a registered session on each device. It is the same pure function, so it is idempotent with
the verb and with itself.

**The measure is reserved.** `epr flow note --measure station-record@1` is refused, because a
structured observation note writes `measure:` and `reason:` slots and would otherwise pass the
allow-list. The reader (§4) also requires the exact shape, so a hand-appended imitation is counted
as malformed and is not joined (§8 refusals). A hand-appended line is the same floor every ledger record has
on a steward's own device.

**Policy.** `berth.channel.crosses` gains `"station-record@1": ["claim", "fulfil", "verdict",
"appoint", "accept"]`, and `CROSSING_INTENT_MEASURES` gains the measure, so the policy test above
pins the two together. Both land in one change (§7).

## 4. The join

`flow/station_crossing.rs` `crossed(records, root)` reads the folded events: those with a `via:`
slot whose tag is `station:record` and whose shape is complete. It keys each one on its `record:`
and `commitment:` values: the CIDs of the records on the origin device, read after the `via:` slot
is removed (`fold.rs` `without_via`). Three rules follow.

- **Not on a folded event's CID.** The `via:` slot changes the stored CID, so nothing keys on it.
  Two crossing events with the same `record:` are one record.
- **Not on the station slot alone.** A crossed `fulfil`, `verdict`, `appoint` or `accept`
  attaches to the claim whose `commitment:` it names: a crossed claim, or a local one. A crossed
  record whose `commitment:` matches no claim is shown as unjoined, and it is not attached to
  whichever claim shares its station. So two claims on one station, made on two devices, stay two
  chains.
- **Own events are skipped.** A crossing event with no `via:` slot is this device's projection of
  its own record, and readers read the record itself. A worktree or retired store's crossing events
  are skipped the same way.

## 5. Binding to a verified repository

A record is joined only when all three of these hold:

1. its `in_scope_of` equals `repository_scope(root)`, the scope this checkout derives from its own
   `.epr-meta/repository.yaml`;
2. its `receiver` equals `repository_agent(root)`;
3. its subject, the station intent CID, is one that this checkout's `stations::declared(root)`
   derives.

A record that fails 1 or 2 is counted as "crossed for another repository" and not shown further. A
record that fails only 3 reads "crossed for a station not declared here", with its `address:`. The
usual case is a sibling that is ahead of this checkout's tree.

The binding is the repository's declaration, the same agent every flow record already names.
Checks 1 and 2 compare against what this checkout holds, not against what the event asserts. What it
cannot tell apart is two repositories that declare the same agent, such as a fork (§9). The fold
itself still appends a record for another repository, because `eprfs-peer` is not changed. Such a
record lies inert in the ledger.

## 6. How a crossed record reads

The reading device's own state is unchanged, and stays unqualified. The crossed state is added to
it, named by device. `<device>` is the roster's label for the `via:` did:key when the roster has
one, and the short did:key otherwise.

| crossed record | in `epr flow context` | actionable here? | counted here? |
|---|---|---|---|
| a standing claim | `claimed on <device>` | no | no |
| a fulfilment | `fulfilled on <device>` | no | no |
| a verdict | `reviewed on <device>: <outcome>` | no | no |
| an appointment | `appointed on <device>` | no | no |
| an acceptance | `accepted on <device>` | no | no |

- **"Counted" means** the habit register, reconciliation, `epr flow report` and the tick guard. The
  crossed rows are kept apart from all of them, as the first slice's §7 keeps worktree records
  apart.
- **An acceptance on a sibling is not an acceptance made here.** It reads `accepted on
  <device>`, never `accepted`. No verb on the reading device counts a crossed verdict or a crossed
  acceptance toward its own acceptance replay (§9).
- **A local claim over a crossed standing claim** prints one warning naming the device and the
  claim's actor, and it is not refused. A sibling's state can be one fold behind, and a refusal on
  stale state could deadlock a silent device.
- **Wording.** A crossed claim's `wording:` is judged against this checkout's span digest, as a
  local claim is (`edges.rs` `derive_verdict`), so it reads `stale` exactly where a local claim
  would.
- **The arrival line** (`flow/arrival.rs`) leaves crossed claims out of the unclaimed count and out
  of "next", and adds them as "claimed on <device>: N". The text "station records do not cross
  devices yet" becomes "this device's ledger and what has folded from <devices>". `LEDGER_SCOPE`
  in `flow/stations.rs` and its doc comment in `context.rs` are reworded the same way.
- **Intents need not cross.** A station intent is a pure function of (habit, name) (first slice
  §4), so both devices mint the same CID without exchanging it. A crossing event names that CID as
  its subject, and §5 check 3 confirms that this checkout derives it.

## 7. Release cost (measured 2026-12-13 on c4f4c241c8)

The cost was measured with the fleet-roll preflight run once per path, each on a no-op edit (a
trailing comment or newline, then reverted). The command was `GATE_CHANGED_FILES=<one path> node
genesis/orchestrator/gate-preflight.mjs --fleet-roll`, outside a push, together with
`graph-walker.mjs` on the same path.

| path | fleet-roll | pipelines CI selects |
|---|---|---|
| `elohim/eprfs/epr-cli/src/flow/arrival.rs` | no row, exit 0 | cargo-bridge, jenkins-bridge, elohim-eprfs, elohim-orchestrator |
| `genesis/agentic/pool-policy.json` | no row, exit 0 | none (gates: eprfs-live-corpus, address-profile-lint, agentic-shift, agentic-tools, orchestrator, orchestrator-tree) |
| `elohim/eprfs/eprfs-peer/src/allow.rs` (not touched; measured for the alternative) | no row, exit 0 | the same four as epr-cli |
| `elohim/epr-rea/src/model.rs` (not touched; measured for the alternative) | WARN: selects Edge build and deploy (cargo-build-storage, build-edge-image, deploy-manifests) | ten, elohim-edge among them |

- **Crossing ships without an Edge roll**, on condition that it touches only `epr-cli` and the
  policy file. Adding a prose field to `FlowEvent` in `epr-rea` would roll the fleet. That is why
  the prose goes in a slot.
- **No dependency, no workspace manifest and no lockfile move.** No version bump is needed:
  `epr-cli` is `publish = false`.
- **`pool-policy.json` is gate governance.** It is read by the gates and selects `orchestrator`, so
  the push that carries it runs those gates without reuse. The policy and the code land together,
  because the policy test reads the repository's policy.
- Each landing re-runs `--fleet-roll` and `--doc-cut` on its candidate head and records what they
  print.

**Rollout order.** A device reads the policy when `epr peer serve` starts. A device whose serve
still runs the old policy refuses (nacks) a sibling's `station-record@1` events. So after the
landing, every device follows dev and restarts `epr peer serve` before the backfill runs. Whether a
leaf refused under the old policy is folded once the receiver's policy admits it is not assumed:
the fixture test in §8 measures it. If such a leaf is not re-listed, the landing adds re-listing
on a change of the rules digest. That is an `eprfs-peer` change, and the probe above shows it does
not select Edge.

## 8. Verification

**Household fixture** (`epr-cli/tests/peer.rs`, the `household()` pair; device B serves and A runs
`epr flow fold`):

- On B, in a scratch repository with a declared station: `actor claim`, then `flow claim
  --session`, `flow fulfill`, a verdict by a second actor, `--appoint` and acceptance. After A
  folds, A's `epr flow context <plan>` reads `claimed on b`, `fulfilled on b`, `reviewed on b:
  approved`, `appointed on b` and `accepted on b`. The station is not actionable on A. A's
  arrival rows leave it out of the unclaimed count, and A's own state is byte-for-byte what it was
  before the fold.
- **Each verb** appends exactly one crossing event in the same batch as its record. A claim stays
  standing after its own crossing event is appended. A dry run appends none.
- **Backfill** emits events identical to the verb's, and a second backfill appends nothing.
- **Refusals:**
  - an event with a kind off the list (`reason:retract` under `station-record@1`) is refused by A's
    fold and nacked;
  - `epr flow note --measure station-record@1` is refused on B;
  - a hand-appended event with the measure and kind but the wrong tag, or no `record:` slot, folds
    and reads as malformed, and is not joined;
  - an event whose `in_scope_of` is another repository's scope reads "crossed for another
    repository" and is not joined;
  - an event whose subject this checkout does not derive reads "not declared here".
- **Join:**
  - a crossed fulfilment whose `commitment:` names no claim is shown unjoined, even when its
    station has a crossed claim;
  - two claims on one station from A and B read as two chains;
  - nothing keys on a folded event's CID.
- **Rollout:** an event refused while A's policy omits the measure is folded, or not, after A's
  policy admits it, and the test records which.
- **Policy pin:** `the_repository_policy_crosses_every_crossing_intent_measure` covers every
  `station-record@1` kind.

**Live proof** (two of the steward's devices, Shem and ethosengine, both on the landed dev with
`epr peer serve` restarted):

- `epr peer status` on each device shows no `crossing WITHHELD` row for `station-record@1`.
- A real station claimed on one device reads `claimed on <device>` in the other's `epr flow
  context` within one fold, and its fulfilment follows the same way.
- The arrival line on the other device counts the station as claimed on that device.

Each reading is recorded with its time, and the fold's head, in the landing's report. Only after
that proof does the tick guard gain `refuse` (§9).

**Gates:** the epr-cli suite, clippy `-D warnings`, fmt, `just gate rust-style`, `just gate
eprfs`, `just gate orchestrator`, and every gate the policy file selects.

## 9. Out, deferred, and residual

- **One store per repository (§14, first half): out.** A record made in a linked worktree's store
  does not reach the main ledger: the first slice reads other stores in place and does not
  import them (its §7.1). So a claim, a fulfilment or a verdict made in a worktree does not cross at all.
  Its crossing event lies in a store no `epr peer serve` serves. Until that design lands, a station
  meant to be seen on a sibling is claimed and fulfilled against the main checkout's ledger. The
  `--root` conflation that §14 names (the report read and the box ticked in the main checkout)
  then applies as it does today.
- **Acting on a crossed record: deferred.** A verdict, appointment or acceptance made here over a
  commitment that lives only on a sibling is refused, as today: the verbs resolve local
  commitments only. Acceptance replay needs the record's bytes, its report and the actor pins in
  `actors.jsonl`. A crossing event carries CIDs, not bytes, and the pins and reports are
  checkout-local, which is the one-store half of §14. Until then, a station is accepted on the
  device that holds its claim, as the authoring skill already says.
- **Kinds off the list: deferred.** A ruling that clears a stale reading, a mapping (first slice
  §7) and a retraction do not cross. So a crossed claim can read `stale` here after its origin
  device has cleared it. Adding a kind is a policy row and a slot, under the steward's word.
- **Tick guard `refuse`: deferred** to the landing after the live proof, as the first slice §6
  and §14 order it. The root `CLAUDE.md` "When you are corrected" and agents-arrive-briefed §1.4
  are corrected in that landing, by the coordinator.
- **Compartments: not decided here** (first slice §16). Every station record of a repository
  crosses among that steward's admitted devices, and only among them.
- **Residual: a fork.** Two repositories that declare the same `repo:` agent are one repository to
  §5. Binding to a root commit as well would tell them apart. It is not needed among one steward's
  devices today, and is named here so that it is not mistaken for coverage.
- **Residual: inert foreign records.** A sibling serving another repository's store gets its
  `station-record@1` events folded into this ledger, where §5 leaves them unjoined. Refusing them at
  the fold is an `eprfs-peer` change that this design does not need.
