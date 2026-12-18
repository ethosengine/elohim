---
title: Who is working on this artifact across my devices?
id: peer-presence-design
status: Draft
class: process-meta
context-tier: disclosed
date: 2026-12-14
steward: human:matthew
serves: [agents-arrive-briefed, devices-share-one-berth]
graduation-trigger: >-
  After steward ruling, show two admitted devices converging on station suggestions,
  a late optional peer leaving lane confirmation intact, and no overlapping holders
  under partition, mixed versions, refusal overflow and membership change.
cites:
  - "participation-read-design | R1 and R2 constrain artifact intent and preserve local adoption | sha256:d5fbe94a9fe9fcb9 | path: genesis/docs/superpowers/specs/2026-11-22-participation-read-design.md"
  - "station-records-cross-design | Sections 6, 8 and 13 define the binding and annotation rule this proposal would narrow | sha256:7a198ea284fa1cc7 | path: genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md"
---

# Who is working on this artifact across my devices?

A person opens a backlog row and sees “Shem intends to work here, seen 2 minutes ago.
Ethosengine claimed the linked station. Inspect claim · contact · work here too.”
The station link must be explicit. Writing a nearby file proves neither intent nor ownership.
An agent gets the same facts and provenance. Only the reader chooses whether to adopt changes.
This proposal narrows the annotation rule in station crossing §§6, 8 and 13 for two suggestions only.

## One read, several producers

Extend the participation read with a versioned, read-only projection over one local fold.
Berth status, station context and arrival consume the same decisions. No read opens a store,
contacts a peer or creates a claim. A caller can request a snapshot by subject or participant,
then follow changes from its vector of accepted device heads and local revision. Recompute
on fold, admission, declaration, local edit and expiry. After a cursor gap return a fresh snapshot.
Keep these fields distinct even when rendered in one line.

| Field | Meaning |
|---|---|
| subject | repository identity plus typed address, including habit and station identity, task commitment CID, ledger and stable row head, named lane, or artifact and revision |
| participant | admitted device DID, session and generation when known, disclosed human or agent label only with evidence |
| relation | present, intends, claimed, or holds, each with its own source and lifecycle |
| evidence | source CID or local observation, origin store, accepted head, observation age, binding and uncertainty reason |
| effect | inform, omit from suggestions, or report the existing lease verdict and its reason |

Return **all** participants. Deduplicate replicated records by origin and record identity.
Never collapse to one owner per address as the current claimed_elsewhere display map does.
A device can vouch for its store. A provider string cannot establish a person's identity or review standing.
A station claim without a session link reads “session unknown”. No inference from the only live session.

## What travels and what survives

Scope is one steward's admitted devices. Use the existing authenticated peer channel.
Readers recheck admission and repository binding. No public directory or cross-steward disclosure.

| Entity and class | Authority and lifetime |
|---|---|
| Session presence, C | Derive locally from berth observations. Share only a coarse permitted effect keyed by device, session and generation. No prompts, tool names, private reasons or capacity in a human row. |
| Work offer, B | An explicit `--intend` offer survives session expiry, including an offer on an artifact. It stays open until withdrawal or satisfaction. |
| Transient activity, C | Only this live signal expires with the session. A hook may announce preparing a push with ref and candidate until exit or expiry (row 260). It holds no lane. |
| Availability, B | A private device declaration keyed by DID proposes always-on or sometimes-on. Only a steward-approved, versioned roster policy makes that role effective for leases. Preserve its signed revisions across restarts. |
| Station claim, B | The origin store keeps the durable flow record. Reuse station-record@1 and the signed serve binding with store incarnation, station identity and record CID. No duplicate claim stream. |

These are private developer records within one principal. Signatures authenticate exchange inside
that scope. No external attestation or B2 publication is required. Imagodei's ContributorPresence
recognizes absent contributors. Neither it nor node-registry entries represent working sessions.
No integrity or coordinator change, post-commit signal, new route or DNA migration. Fold changes
invalidate the local view. The same admission and signature checks apply at every stakes level.
At one year, zero additional DHT heads and zero additional quiesce rows. For example, 3 devices
with 10 sessions each and 5 intents per session need 30 current session rows, 150 intents and
3 device roles. At 20 claims per day the existing history grows by 7,300 claims plus transitions.
Do not append a heartbeat to that history.

The October [live-session design](2026-10-14-live-session-plane-design.md) governs passing
state. The live session register already implements deduplication and expiry. Join only a
shared session. Coalesce updates at the source and at each independent relay. A host serves
a bounded compute commitment within its envelope. A landing role conveys no host authority.
With no session open, incur no presence traffic. At larger scale measure fanout, expiry and
failover at 100 or more participants before enabling hosted delivery. Never decide a claim,
lease, completion or admission from this signal.

For a future live adapter, send replaceable, bounded frames of disclosed activity, ordered by signed
generation and sequence. Reject replay, conflicting equal versions and excessive size. A newer full
snapshot removes absent entries. Retain the high-water mark through restart. Bound freshness by
signed expiry with the existing skew limit and local elapsed time since first receipt, never extend
on replay. Use the existing channel freshness interval as maximum lifetime and renew while active.
Unknown clock or stale evidence reads unknown. Only explicit human disclosure crosses, with withdrawal
on the next snapshot. A peer can retain what it saw. Sensitive details stay local.

Alone, a person can inspect, declare intent, claim, edit and prepare a landing. Reopening offline
restores durable claims and local work, marks remote observations stale and offers a local-only list.
A returning peer learns only current disclosed signals and eligible history. Parallel work remains
visible. The first required wait is an existing shared lease operation. Presence adds none.
Row 255 still needs a verified gate attestation for the right closure. Availability supplies no verdict.

## Station suggestions

Start from local actionable candidates. For each declared station collect distinct standing claims
from complete, uncontested chains with current admission and verified binding, historically eligible
at declaration, joined to this station and matching its current wording digest. Require usable
evidence of current exchange with the origin and complete coverage of its latest advertised head. A fresh presence snapshot alone cannot rule out a delayed withdrawal. A missing digest, gap, uncertain binding, renamed or
retired target without a proven join, or stale origin yields an annotation only. Do not propagate a
claim to a split successor by matching text. Recheck these conditions in the projection, including
on cached arrival reads. Verify historical eligibility, backfill and release emission before enabling.

Subtract the union of qualifying station identities once from unclaimed and choose next from the
same remainder in existing order. Display omitted rows, reasons and competing claims on request.
A local claim still warns and succeeds. Fulfilment or withdrawal discharges only its own claim.
A disconnected owner's history persists and can qualify again on a fresh complete fold. No remote
review, appointment, acceptance, reconciliation, register or local completion changes.

## Acknowledgement and exclusivity

Row 254 makes sometimes-on silence advisory. It does not solve the December 14 refusal incident.
Change the devices-share-one-berth invariant only by explicit ruling. Scope this exception to
dev-integration. Keep other leases, admission, confirmation window and existing refusal checks.
Never infer a role from silence, machine type or observed uptime.

Proposed safe first cut: only an always-on device can hold this lane. A sometimes-on device
prepares a candidate and asks an always-on session to land it through the usual gates. No automatic
push or delegated authority. This prevents a disconnected optional holder from racing a second holder.
Require one or more always-on members. With only one it serializes locally. Require all other
always-on members to acknowledge the carrying head, renew and remain fresh. Disable offline
exceptions for this new mode. Keep conflict ordering, explicit refusals and holder fencing.
Use the same policy in readiness, settlement and renewal. Show required and advisory peers separately.

Enable only after all admitted devices acknowledge the same steward-signed policy epoch and protocol
support, old holders drain and the previous lease fence plus skew passes. Freeze new claims during
transition. Bind claims to that epoch and reject retired epochs. A missing, mixed or contested
policy cannot relax confirmation. Use old rules only until transition starts. Each old member must durably freeze claims and renewals before acknowledging the transition, including across restart. A missing former member blocks activation until separately fenced and removed. During uncertainty refuse
new-mode claims. An availability update alone cannot change an active electorate. A sometimes-on
device cannot be the sole durable custodian.

## When a refusal list overflows

The December 14 trace found 372 refusals with 64 listed. Of those, 63 were station records.
The lease reader could not exclude a hidden refusal. Reordering the list cannot prove absence.
Keep the original signed refusal summary for old readers. Add a versioned, separately bounded
summary in the same authenticated head for all refused berth events plus any refusal whose class
cannot be proven. Classify from validated envelopes at refusal time. Carry the total and unique
CIDs for the same coverage interval. Never derive completeness from the old truncated list.
Recompute from complete evidence or mark unknown. Explicit matching refusals always win.
Only a complete, valid scoped summary for that exact head lets a new reader ignore unrelated
overflow. Missing proof falls back to the old rule. Scoped overflow stays unconfirmed with a
diagnostic. This applies even to a responding optional peer. Silence supplies no negative evidence.

## Evidence before enabling

- Under agents-arrive-briefed, compare context, arrival and participation across two stores.
  Exercise duplicate delivery, two owners, partial chains, revocation, drift, release, expiry,
  reconnect and local override. Assert identical remainder and unchanged acceptance replay.
- Under devices-share-one-berth, delay an optional acknowledgement past 10 seconds, then delay
  a required one. Only the first permits settlement. Race two required claimants, partition during
  renewal, change roles under load and replay an old epoch. Assert at most one effective holder.
- Replay 355 unrelated refusals with and without a hidden berth refusal, malformed classification,
  a legacy head and 65 relevant refusals. Verify readiness and settlement agree.
- Prove preparing a push is visible while the lane remains free. Kill the hook and verify expiry.
  Disconnect every peer and repeat local claim and edit with no network calls.

## Matthew’s rulings on 2026-12-14

1. Peer-claim in agents-arrive-briefed affects unclaimed and next only while fresh.
2. Lane-presence in devices-share-one-berth lets an always-on peer land through normal gates.
3. Refusal-coverage in devices-share-one-berth requires mixed-version and overflow tests.

Test a restart during the freeze and fresh presence with a delayed withdrawal. No device roles
are assigned by inference. Matthew named Shem and ethosengine always-on, ThinkPad
sometimes-on. Keep the existing policy until every member has upgraded. For the first epoch,
each device explicitly freezes with the same complete set of always-on DIDs. The peer publishes
that durable choice in its signed serve statement. The latest freeze plus the 600-second landing TTL,
skew and margin bounds the drain. Never start that transition with an outstanding longer lease.
On 2026-12-15 the successor procedure below superseded the single immutable epoch.
Each revision binds the previous revision, full roster, always-on set, repository, lineage
and settlement terms. Returning to earlier roles therefore creates a new revision.
A membership change or a previously frozen unversioned policy needs a separate migration.

## Reconnecting after independent work

When a peer leaves, its stale claim remains visible. Another person can claim the same station,
work on the same files and integrate changes. When both return, show both providers and devices.
Exchange integration notes through berth, fetch the current branch, merge and resolve conflicts
in the returning checkout, then run the normal review and gates before a fast-forward landing.
A project using pull requests can submit the reconciled branch for review. Presence never rewrites
a branch, assigns blame or silently adopts either side’s edits.

## Reading the first slice

Run `epr flow stations --presence` in the checkout the device serves. Add
`--on habit/station` to focus the read and `--json` for the station-presence@1 snapshot.
Local claims carry a commitment and a session when recorded. Crossed readings name their
origin store, device and reported provider. A remote session remains unknown. The
`omitFromSuggestions` set is computed again on each read. The stored arrival pass keeps
the local order so loss of evidence restores the suggestion.

Use `berth status` for moorings and `berth say --to <session> <message>` to arrange
integration. Listen with `berth inbox --session <id> --reader main --wait`. Messages and
station records travel over the existing device link. The first slice provides a snapshot,
not a continuous subscription to every artifact.

## Live contacts for station work

An agent deciding whom to ask reads the existing berth channel for the steward's admitted
devices. The contact is an ephemeral projection (class C) of a mooring already disclosed
to those devices. Its key is the device DID and berth session together. It adds zero chain
entries, heads or renewals per year. It has no coordinator write, new grant or host role.
A contact means there is an address for a note. It says nothing about who is at the keyboard.

1. Replay the served store through the same ordered moor and unmoor fold as berth. Require
   current admission, complete coverage of the advertised head, fresh local receipt and an
   unexpired mooring under the device policy. An incomplete read gives unknown. Replaying
   an old mooring cannot reset its timestamp.
2. Return every eligible address in the full and brief reads as a `moored` row with
   `currentView`, age in seconds, empty writes and unknown activity. Never copy another
   device's task, tool or process details. Filter by exact participant or device. Read the
   current rows even when the durable cursor is unchanged. Do not infer an association
   with a station from a matching name, a lone contact or proximity to a file.
3. Exercise unmoor with a surviving offer on two daemons, mixed peers, silence, rejoin
   and multiple sessions. Check startup time on a populated device before activation.
   The disappearance of a contact leaves every work record and every permission intact.

A peer may have admitted a previously refused event without dropping its refusal.
After restart or a rules change, check the original event CID reconstructed from that
sender's local copy against today's crossing rules. Retire the matching refusal only
after a complete fold under those same rules. Keep unknown, still-refused, duplicate
and quarantined evidence unresolved. Never clear a device by matching aggregate counts.
This repair changes no claim, grant, role or lease rule.

## Station focus pilot and continuous reconciliation

A moored session with several declared stations shares its newest open station offer
or active claim. Withdrawing the last one or unmooring clears that focus. A device
signs the room, session, generation, sequence, issue time and station, and sends no
tool activity. Each receiver checks the roster and original signature even through a
relay. The room binds the steward lineage and repository. Renew every 15 seconds while
work qualifies. After 30 seconds without renewal the observation expires. Device
restarts retain only replay protection. A quiet station sends no heartbeat.

Run `epr flow presence --brief --follow` for a terminal view. Add `--json` for one
complete observation per line and `--on station:habit/name` to narrow it. A reader
resuming with `--since CURSOR` can rebuild from the current view. Treat disappearance
as loss of observation. Confirm completion from the full contribution evidence.
The Claude and Codex hooks check for changes after supported calls at most once per
15 seconds. The equivalent one-shot read is
`epr flow presence --brief --session ID --updates`. Each reader keeps its own local
comparison state. Idle readers can use the terminal stream.

On the roster root, `epr peer live-host issue SHEM_DID ETHOSENGINE_DID` records
bounded Use commitments and prints signed terms. Transfer the resulting JSON privately
to each participating device. With its peer stopped, run `epr peer live-host install FILE`,
then start the peer through Ark. Check `epr peer live-host status` on each device.
An authorized host also needs a ready, bounded peer process under the matching Ark
manifest. An empty newer host set retires the delegation on installation. Terms expire
after 24 hours. Landing roles grant no hosting rights.

This small-room pilot selects up to two authorized readers. A sender tries the elected
readers first and falls back to direct delivery if neither queues the update. A host
sends its own work directly. Relays coalesce updates and cap the register at
16 concurrent senders. A relay forwards original frames only one hop. A signed grant
alone cannot establish reachability. Test host loss and measure fanout before
expanding to large rooms or changing replica counts.

For integration, fetch the current dev tip and run `just dev queue` or
`just dev queue json`. The proposal follows compatible base trees, preferring
verified work, shared gate inputs and then older intents. It lists stale evidence,
missing bases and conflicting changes separately. Ask the author to reconcile a
divergent branch. A returning contributor can fetch, merge and resolve conflicts
locally. A suggested integrator still needs the normal gates and confirmed lease.
The queue never acquires the lane or pushes a change.

## Durable work and advisory briefings

Run `epr flow presence --brief` for the short read. Both agent startup hooks add
`--session ID` to compare with the prior local briefing. The pre-push read is stateless.
Only an explicit session brief saves a comparison index under the checkout's private
status directory. A missing or corrupt index gives a new baseline. A disappearance means
“no longer observed”. It need not mean withdrawal or completion. The brief reports berth
moorings and declared writes. A mooring by itself leaves remote activity unknown.

Use `epr flow presence --json` for the full reconciliation. Filter with `--on station:habit/name`,
`--participant SESSION_OR_DID` or `--path RELATIVE_PATH`. The full read checks station
declarations and calls the existing evidence judge. Each contribution carries its commitment,
fulfilments, review and acceptance reading. The faster brief can report that a verdict
exists but never grants acceptance. Neither read changes a station or acquires a lease.

Declare an offer with `epr flow presence --intend station:habit/name --session ID --path 'src/**'`
(quote the glob in a shell). Other subjects are `task:CID`, `backlog:ledger#row`,
`artifact:path` and `lane:name`. Withdraw with `epr flow presence --withdraw OFFER_CID --session ID`.
The offer is an EPR-REA Work intent. A station claim by its author satisfies both the
station intent and the open matching offers. A withdrawal is a Cite event by that author.
A disconnect never withdraws a plan.

The authenticated serve statement carries a projection of open offers, capped at 40 offers
and 10 KiB with an incomplete flag. The full statement stays under the existing 16 KiB limit.
This projection uses the channel's own log prefix. No timer, mooring, heartbeat or private
tool details enter the statement. Current offers can disappear on withdrawal or satisfaction.
Only the originating ledger retains the full history. The receiving device treats the offer
as a coordination hint and checks the sender, repository, admission and accepted head.

## Activating or revising the landing policy

1. Coordinate a quiet landing window over the berth inbox. On **each** served checkout
   run `just status device` and `epr peer lane-status --json`. Verify all three device keys,
   the identical full admitted roster and settlement terms, and the same starting revision
   (or legacy on all three). Check the running peer, CLI, Berth and landing hooks all use
   the upgraded code. Drain outstanding holds. Leave old clients out of the landing path.
2. On each device, including ThinkPad, run
   `epr peer lane-stage --peer <Shem-DID> --peer <ethosengine-DID>` using verified full
   DIDs. Restart each peer under its device supervisor to publish the signed stage.
   Staging leaves the current rules in force for ordinary work. Before voting starts,
   `epr peer lane-unstage` followed by a peer restart withdraws the local stage. A stage
   expires after one hour. Restage and restart if necessary.
3. Compare `proposed.revision.id` and predecessor on all three devices. Keep them
   exchanging until the device named by `firstAcknowledgement` (the lineage root,
   ethosengine) reports `readyToAcknowledge`. Check `stageBlockers`, `proposalError`
   and `outstanding` for missing evidence or a hold. On that device first, run
   `epr peer lane-freeze --peer <Shem-DID> --peer <ethosengine-DID>` and restart its
   peer. A durable acknowledgement pauses new claims and renewals as soon as it is
   written or observed. Each remaining device repeats this command and restart once
   its own status reports readiness. A stage alone never counts as a vote.
4. Check `epr peer lane-status --json` on every member. Compare `agreement.revision.id`
   and `activeFromMs`. Wait for unanimous agreement and the drain from the last vote,
   600 seconds plus `maxSkewS` and `fenceMarginS` (660 seconds with the defaults).
   Require `phase` to be `active` everywhere. In `epr peer leases --json` a missing
   `lanePresence` means legacy rules. A null activation time means the lane is paused.
   Verify the same revision and roles on every device before resuming landings.

If a member disappears after the first vote, keep the lane quiet. Inspect
`missingAgreements` and the signed revisions on each device. Bring the missing peers
back, restore matching terms and restage the same revision where needed. Complete the
vote and drain before proposing another change, even to restore previous roles. Never
delete votes or downgrade to recover. Conflicting binding votes, lost signing keys or
a changed roster require a separately coordinated migration. For an approved role change
repeat the sequence with the new always-on DIDs and the same full roster.

A sometimes-on peer sends its candidate ref, base and evidence to an always-on
integrator who fetches current dev, resolves conflicts with the authors and runs the
normal hooked landing. Station coordination and local work continue through the pause.

## Stations this design is carried by

Reference lines to the stations declared for this design in the agents-arrive-briefed and devices-share-one-berth stations files.

- [ ] **Peer-claim — Fresh bound station claims leave unclaimed and next on every caught-up device without preventing a local claim** (serves agents-arrive-briefed)

- [ ] **Work-intents — A contributor can declare work, withdraw an offer or fulfil a linked station commitment without losing its history** (serves agents-arrive-briefed)

- [ ] **Work-brief — Both agent runtimes receive a local brief with contacts, overlap and changes since the previous read** (serves agents-arrive-briefed)

- [ ] **Work-follow — People and agents follow relevant local reconciliation changes without losing updates or treating silence as withdrawal** (serves agents-arrive-briefed)

- [ ] **Live-relays — Admitted devices choose bounded live session hosts and retain direct collaboration when hosts disappear** (serves agents-arrive-briefed)

- [ ] **Refusal-coverage — A complete lease refusal summary distinguishes unrelated overflow from a hidden lease refusal** (serves devices-share-one-berth)

- [ ] **Lane-presence — Only always-on devices land directly and sometimes-on silence leaves dev-integration available** (serves devices-share-one-berth)

- [ ] **Lane-revision — Peers can safely change landing roles repeatedly while ordinary work continues** (serves devices-share-one-berth)

- [ ] **Landing-coordination — Agents agree on an advisory integration order and share gate work before a deliberate landing** (serves devices-share-one-berth)
