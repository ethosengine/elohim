---
title: "The station roll-up read: where a plan stands, in one read"
id: station-roll-up-read-design
status: Draft
class: process-meta
date: 2026-12-20
steward: human:matthew
context-tier: disclosed
topic:
  - stations
  - roll-up
  - epr-flow
  - station-crossing
  - viable-system-model
serves: [agents-arrive-briefed]
graduation-trigger: >-
  One read lists every station a plan names with its device reading and its household reading, the
  stations where they differ, and for each crossed record its store and the admitted devices that
  passed it, the why as counts and addresses, and what it could not see as unknown, within ten
  seconds on two devices, with no record kind, store, cache file, note kind or envelope field added.
cites: []
---

# The station roll-up read

This design gives the existing sprint read a scope, so that one command says where a habit, a plan
or the household stands. It prints two readings side by side: what this device's own records give
each station, and what the household's records give it. It adds no verb, record kind, store, cache
file or note kind, and a crossed record keeps exactly the standing it has today on the device that
receives it.

Code paths are under `elohim/eprfs/epr-cli/src/flow/` unless a root is given; spec file names
without a directory are in this one. S08, S10, S12, S13 and S14 are the specs dated 2026-12-08
(station seated in habit scope), 12-10 (station is a stage), 12-12 (backlog items as intents),
12-13 (station records cross) and 12-14 (peer presence).

## 0. What was asked, and the test

On 2026-12-20 the steward asked where the nextgen CI/CD epic stands: the 39 stations in §8 of
`genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md`. The answer took
nine per-habit reads and a hand parser. At 13:34 they gave 15 accepted, 6 fulfilled and 18 open on
Shem; a live read at 14:01 gave 19 and 2, because four were accepted in between. Ten open stations
were fulfilled on a sibling device, and nothing joined the two facts.

The test of this design: a person or an agent who did not do the work asks where a plan stands and
can act on the one answer, without reconciling records by hand. The scenario also states a bound of
ten seconds; that bound serves the test, because a slow answer is asked less often, and is not the
test.

Devices print as short did:keys, because the roster has no label (`station_crossing.rs:1943-1951`).
z6Mkm5de… is Shem, z6MkpZRh…VMZB is Ethosengine, z6MkgHju…xMbu is Thinkpad.

## 1. What exists already

| Read | Observed | Missing |
|---|---|---|
| `epr flow context <plan>` | 38 s; 2 rows; about 25 s per further page | folds all 39, hides the rest |
| `epr flow stations --sprint` (`sprint.rs:36-200`) | 42 s; 209 stations; prints 16 | no scope selection; skips some stations (below) |
| `epr flow report placement --ledger` (`placement.rs:132-158`) | not timed | local only, no device |

The sprint read is the nearest roll-up. It reads every declared station across habits, calls
`stations::declared` once, skips the walk and edge index, joins crossed records by address, resolves
a worktree to the main ledger (`sprint.rs:13-19`) and emits `station-sprint@1`. It also skips a
station of an inactive habit that has no claim and no contact, unless the habit is one of three
named in code (`sprint.rs:98-110`); a roll-up built on it inherits that skip unless it says
otherwise (§3). It counts actions, not states: `coordinate`, `review` and `available` are its words
(`sprint.rs:21-32`, `:130`).

Crossing is built (`station_crossing.rs`, 13 commits on dev, 6f17d5a3 to 2aa890da). This corrects
the 13:40 finding's "station records do not cross devices"
(`genesis/local-dev/swarm-1220/docs-push-pending.md`, an untracked file of the main checkout, since corrected there) and `.claude/skills/station-keeping/SKILL.md:131-132`.
What is refused is a verdict on a commitment only a sibling holds: on push-gate-pays-once/A,
`epr flow note` answered "resource not found in sidecar labels or the tree". Cross-live-proof is
still open (`agents-arrive-briefed.stations.md:43`).

Nothing yet gives a crossed record a state beside the station row. State reads the local ledger
only (`reconciliation.rs:781`, `:1176`); a crossed chain is replayed into a structured `State`
(`station_crossing.rs:1890-1940`) and then rendered as text lines (`:1854-1887`). The public
`CrossedReading` (`:1426-1442`) keeps the lines, `claimed`, `bound` and the store
(`:1440-1441`, set at `:1684`), but not the replayed fulfilment or acceptance, and it has no time
and no commitment CID. Its `device` is the lexicographically first bound sender, falling back to the
first sender (`:1654-1675`); one store served by two devices reads as one lineage with a "served by"
line (`station_crossing/tests.rs:879-904`).

Four vocabularies, one fold: fold states (`reconciliation.rs:818`), sprint action words
(`sprint.rs:21-32`), placement counts (`placement.rs:786-788`) and crossed side lines (S13 §8).
Sprint and placement already render the one fold (`sprint.rs:111`).

The presence defect: `presence --brief` passes `Declared::default()` (`presence/read.rs:293-297`)
to `crossing::readings` (`:386`), so every crossed record reads "not declared here", even
push-gate-pays-once/A, which is declared (`push-gate-pays-once.stations.md:7`). The hook that runs
it has a 7 s timeout (`.claude/hooks/work-presence.py:29-34`), so the substitution looks like a cost
choice.

## 2. Primitive mapping

| Roll-up concept | Existing primitive |
|---|---|
| Station | epr-rea `Intent`, same CID on every device (`stations.rs:439`; `elohim/epr-rea/src/model.rs:82`) |
| Claim; delivery | `Commitment` (`model.rs:352`); `FlowEvent` that fulfils it (`model.rs:377`) |
| Review, acceptance | events on the commitment (`reconciliation.rs:1267-1312`) |
| Habit | containment scope (`elohim/epr-rea/src/scope.rs:27-40`) |
| Plan | declared references, `Declared::shown_at` (`stations.rs:230-247`): a selection, not a containment level |
| Device reading | the fold's station state, unchanged (`reconciliation.rs:15-73`, `:818-836`), with `EvidenceResources` and a view's captured actor maps (`../view/readings.rs:72-80`, `:231-251`) |
| Household reading | the furthest of the device reading and each bound chain's replayed `State` (`station_crossing.rs:1890-1940`) |
| Store and its serving devices | `CrossedReading.store`; the bound sender set computed at `station_crossing.rs:1654-1668` |
| Upward counts | `progress::compose`: declared, measured, floor (`elohim/epr-rea/src/progress.rs:145-167`) |
| Why | observation, correction and ruling notes (`note.rs:173-196`); the fulfilment report's selection (`fulfill.rs:574-609`) over `closures::index` (`closures.rs:100`) |

New, each because nothing existing fits:

- A scope argument on the sprint read, and a count of what the bare read skipped.
- On `CrossedReading`, the replayed state as fields (fulfilled, acceptance, beside the existing
  `claimed`) and the set of admitted devices that serve the store. `device` keeps its meaning,
  because freshness reads it (`station_crossing.rs:1978-1999`). Nothing is added to the envelope.
- The pure state fold in epr-rea, as S12 §6.1 designs. `CommitmentState` (`model.rs:93`) has no
  accepted or unattributed-discharge state.

## 3. Two readings, at three levels

The device reading is the state this device's own records give a station: the fold's state as the
sprint and context reads compute it today, from the ledger with every envelope removed
(`station_crossing.rs:70-76`). The household reading is the furthest state the bound records of any
of the steward's admitted devices give it, this device's own included, taken in good faith from the
crossed copies this device holds. Furthest is read on the order no claim, claimed, fulfilled,
accepted. Good faith has a precise meaning here. A crossed fulfilment or acceptance is one recorded
on a bound chain (`station_crossing.rs:1890-1942`), and this device cannot re-check that it is
established, because the fold's fulfilled needs the pinned actor claim and its accepted needs an
established acceptance (`reconciliation.rs:775-780`, `:824-836`) and actor claims do not cross
(S13 §13). So the household reading takes a sibling's record at its word, says once in its header
that a sibling's fulfilment or acceptance is as that device recorded it and was checked there and
not here, and the device reading stays the only one this device has itself established. The device
reading's open reads no claim in this order, and its discharged, unattributed reads no claim too.
The steward ruled on this the same day: trust makes computation cheaper. There is a deterministic
floor, and above it a record is accepted cheaply from a device in good standing. So a sibling's
recorded acceptance counts under accepted in the household reading, and the read does not replay a
sibling's evidence on each row. Challenging and re-deriving another device's established state is
the floor to reach for when a record is disputed; the way to do it is a missing node (§8). Each reading counts a station once, under the one state it reads, as the fold's states
are exclusive (`reconciliation.rs:824-836`). A contested chain, a record unjoined to a crossed claim
and a claim against other wording raise nothing, as the replay reads them today
(`station_crossing.rs:1722`, `:1741-1750`, `:1913-1916`). An unbound chain is left out of the
household reading and shows its binding failure beside the row.

The read prints both and names the stations where they differ. The difference says what this device
has yet to receive, not what to distrust. The household reading answers "where does the plan
stand"; the device reading says what is held here. This follows the steward's ruling (§13).

The scope is spelled `epr flow stations --sprint --on <path>`, the path a habit atom or a plan, as
the presence read uses the same option name for a station address (`arrival.rs:897-918`). The skip of `sprint.rs:98-110` does
not apply when a scope is given, so a scoped read prints every station its scope refers to. The bare
read is the household; it keeps today's skip and prints how many stations it skipped.
`station-sprint@1` keeps its fields, so `genesis/orchestrator/sprint.mjs:33-42` keeps working.

A row names witnesses, not an origin. A record is known by its content address and its store, and it
reads bound when an admitted device that serves it holds a verified serve statement listing that
store (`station_crossing.rs:1654-1675`, `:1776-1801`). The envelope's closed slots carry no maker
(`:103-116`), by design, and a folded copy does not cross again
(`elohim/eprfs/eprfs-peer/src/allow.rs:274-277`). So a row names the store and every admitted
device that passed copies of it and whose statement lists it, not the first in sort order, and nothing about which device made the record.

Who is working a station now is already carried by the sprint read's claim activity and contacts
(`sprint.rs:136-144`, `:186-191`) and by the presence read. The roll-up prints it per row from those
and records nothing new.

The action column keeps the sprint read's rules: `coordinate` appears only with a bound contact
(`sprint.rs:21-32`, `:123-130`), and an unbound record leaves the device's own action and shows the
binding failure beside it. Actions are counted as the sprint read counts them; the two readings
count states. A head age comes from the folded heads presence already holds
(`presence/read.rs:137-154`), not from `epr peer status`, which decodes the ledger again
(`../peer.rs:1833-1838`); it is the time of the last exchange, not the age of any record. Every
figure, age and binding in the mocks is illustrative.

```
$ epr flow stations --sprint --on genesis/orchestrator/.epr-meta/push-gate-pays-once.habit.md
habit push-gate-pays-once · 37 stations · here z6Mkm5de…
device:    16 accepted · 3 fulfilled · 0 claimed · 18 no claim
household: 16 accepted · 5 fulfilled · 0 claimed · 16 no claim
differ: A, CD-key-moves
STATION       DEVICE    HOUSEHOLD  ACTION      STORE · SERVED BY
A             no claim  fulfilled  coordinate  <incarnation> · z6MkpZRh…VMZB
CD-key-moves  no claim  fulfilled  coordinate  <incarnation> · z6MkpZRh…VMZB, z6MkgHju…xMbu
CD-reading    no claim  no claim   available   crossed, not bound (no serve statement from its device) · passed by z6MkgHju…xMbu
Fence-scope   no claim  no claim   available   —
  why: 1 ruling bafyreid5d2c5… (session d07191f5; address only)
why (habit): invariant push-gate-pays-once.habit.md:4 · 1 ruling · 1 open finding · this device's notes only
devices: z6MkpZRh…VMZB head folded 140 s ago · z6MkgHju…xMbu 2,310 s ago
unknown: when each crossed record was made · records not yet folded · worktree stores
```

```
$ epr flow stations --sprint --on genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
plan · 39 lines · 9 habits · here z6Mkm5de… · lines read from working tree (HEAD differs on 3 ticks)
device:    19 accepted · 2 fulfilled · 0 claimed · 18 no claim
household: 19 accepted · 12 fulfilled · 0 claimed · 8 no claim
differ (10): build-earns-reach-by-attestation/F6-standing, … (all ten named)
STATION                                          TICK DEVICE    HOUSEHOLD  ACTION      STORE · SERVED BY
build-earns-reach-by-attestation/F6-standing     [x]  no claim  fulfilled  coordinate  <incarnation> · z6MkpZRh…VMZB
push-gate-pays-once/CD-ci-stage-selection        [x]  no claim  no claim   available   crossed, not bound (its store is not in its device's statement) · passed by z6MkgHju…xMbu · tick: unbound
sprint-lands-each-closure-once/F4-ask-unattended [x]  accepted  accepted   accepted    claimed on z6MkpZRh…VMZB against other wording
  now: z6MkpZRh…VMZB session 01a27d2d… intends this station (presence)
why (plan): 3 rulings · 2 open findings (addresses with --rows)
devices: z6MkpZRh…VMZB head folded 140 s ago · z6MkgHju…xMbu 2,310 s ago
unknown: when each crossed record was made · records not yet folded · worktree stores · whether every line is a Reference
```

```
$ epr flow stations --sprint
household · here z6Mkm5de… · 209 stations · 141 skipped (inactive habit, no claim, no contact; --on <habit> prints them)
actions: 4 coordinate · 2 review · 21 available · 19 accepted · …
HABIT                  DEVICE acc/ful/cla/none   HOUSEHOLD acc/ful/cla/none   DIFFER  SERVED BY
push-gate-pays-once    16/3/0/18                 16/5/0/16                    2       z6MkpZRh…VMZB, z6MkgHju…xMbu
devices: z6MkpZRh…VMZB head folded 140 s ago · z6MkgHju…xMbu 2,310 s ago
why: 2 steward rulings · 7 open findings (addresses with --rows) · this device's notes only
unknown: when each crossed record was made · records not yet folded · worktree stores · anything above the household
```

## 4. What a crossed record counts for

The household reading is shown beside the device's and is not an input to the device's fold. A
crossed record still changes no state, review or acceptance on the receiving device: local readers
read the ledger with envelopes removed (`station_crossing.rs:70-76`), crossed records stay out of
the habit register, reconciliation, `epr flow report` and acceptance replay (S13 §8), and actor
claims do not cross (S13 §13). A record binds only on admission, a verified serve statement naming
this repository and listing its store, and a station declared here (S13 §6). The existing effect of
fresh, bound claims on the unclaimed count and the next choice stays as the code has it
(`arrival.rs:134-140`, `station_crossing.rs:1978-1999`; S13 §6, §8, §13; S14 ruling 1).

Refused: a sibling's delivery folded into the device reading; the household reading used as an
input to the device reading, or to any choice of work beyond the existing effects of bound contacts
and fresh claims (`arrival.rs:134-140`; `sprint.rs:123-130`, `:174`); a sibling's review read as acceptance
here; a tick read as evidence (S10 §2); a cumulative "delivered" count that counts a station under
more than one state; an unbound chain counted in either reading; a local verdict on a commitment
only a sibling holds. Whether a household reading should ever let a review or acceptance be recorded
against a sibling-held commitment is a named missing node (§8), not part of this design.

The Avodah progress view compares the whole of a subject's readings to report movement
(`app/elohim-app/src/app/avodah/declared-views/work-progress.ts:71-72`), so keeping crossed records
out of an assertion is not enough: a household reading inside those readings would print "Evidence
changed" when nothing changed here. This design proposes that the roll-up carry the household
reading as a separate reading, outside the readings that comparison covers. The other choice is that
the view compares the device reading only. Rollup-view decides between them.

A tick on a bound, current crossed fulfilment is sanctioned (S13 §8) and not flagged; only an
unbound, stale or undelivered tick is.

Because the household holds where a station stands, a device that has lost its ledger can read where
every station stands from the household reading alone, once the household's copies have crossed to
it again. The design must keep that property. Today the siblings still hold and
read a lost device's records; what does not hold is passing them back to it, because a folded copy
does not cross again (`allow.rs:274-277`). No station here exercises the property (§8).

## 5. The why carried upward

A station has no why field (`stations_file.rs:217-235`). The roll-up draws on records that exist:
for a station, its open observations and corrections and the rulings on its address or commitment
CIDs; for a habit, its invariant and guards by file and line, and the governing policy's reason that
context prints since edf5dbe5; for a plan, its `serves:` and each line's address.

The station join is nearly built. The fulfilment report's `open_findings` (`fulfill.rs:574-609`)
already selects a station's open findings from its intent and the commitments that satisfy it,
through `closures::index`. Rollup-why extracts that selection, builds one index per read and shares
it across rows (the function builds its own today, `fulfill.rs:584`), and adds ruling selection.
`notes_across_with` alone is not the join: it filters closed corrections only and truncates to a
limit (`read.rs:391-425`). This corrects the earlier statement that the join does not exist.

One composer, owned by the placement read, produces all three levels; the dialogue-stasis design
names this chain as the unbuilt `upwardChain` node (`2026-10-30-dialogue-stasis-loop-design.md:1060`).
Rows print counts and addresses. The steward's rulings print in their own words; any other ruling,
or one whose author cannot be resolved, prints as an address
(`2026-11-23-placement-read-and-notes-store-design.md:531`). The line says "this device's notes
only", because no note crosses. Nothing is stored, scored or blocking
(`2026-12-19-reasoning-on-an-epr-design.md` §10).

Answered by the reasoning-on-an-epr design's author (session fe002c05, berth note #9860,
2026-12-20), as that author's view and not a ruling: the why line is a rendering of the placement
read if it calls the same code, and a second read if it filters the ledger itself, because the two
would then drift on what a closing note is. The same code is `ClosureIndex` (`closures.rs`) for
open against closed, `notes_across_with` and `LabelMatch` (`read.rs`) for what is on a station, and
the fulfilment report's `open_findings`, which already lists a station's open findings from them.
Rollup-why's Verify holds the roll-up to that: its findings equal that list.

## 6. The Viable System Model reading

No existing file maps station, habit or plan to Systems 1–5; the repository maps the dialogue-stasis
machinery (`2026-10-30-dialogue-stasis-loop-design.md:942-948`) and states the recursion rule,
variety attenuated upward and amplified downward
(`2026-07-09-peer-discovery-fractal-federation-design.md:74`). This mapping is this design's
proposal. Each level is a whole viable system.

| Level | S1 | S2 | S3 | S3* | S4 | S5 |
|---|---|---|---|---|---|---|
| Habit | stations | `After:`, claim exclusivity | fold, acceptor | review by another seat | `checks:`, `retire-when` | invariant, steward rulings |
| Plan | referenced stations | cross-habit `After:`, landing lane | the plan's roll-up | the household reading beside the device's | forward sections | `serves:`, the plan's steward |
| Household | habits across devices | berth leases, crossing channel | the household reading | each device's reading against the household's | plans, cluster state | steward, covenant, roster |

The two-reading shape repeats at each level: a level's own reading beside the reading of the whole
it belongs to, and the difference between them. A device beside its household is the only pair
built here; a household beside its collective, and a collective beside the network, are named
missing nodes (§8). Attenuation upward is what turns named stores and devices into counts: a
household row names its devices, and a row above the household would count households and name
none.

System 3 at each level sees states and exceptions of the level below, not its records. Going up,
records become one state, then only referenced stations remain and the why becomes counts, then rows
become per-habit counts and each device a head age. Going down, `--rows` and each row's addresses.
Passed straight through: a flagged tick, a tick with nothing delivered anywhere
(`station-identity.feature:90`), "crossed, not bound", a sibling silent past its freshness, and an
acceptance reopened (`work-progress.ts`).

What follows a record that fails a challenge, and what standing costs to lose, is the work of the
protocol's existing feedback design (`genesis/docs/superpowers/specs/2026-08-10-algedonic-feedback-signal-design.md`),
not of this read: the stations where the two readings differ and the chains that do not bind are
things a declared measure can sense. The read mints no `AlgedonicSignal`: that type needs a stock, a limit and a bound
(`elohim/epr/src/algedonic.rs:240-252`), and a read writes nothing.

## 7. Printed as unknown

When each crossed record was made (`CrossedReading` has no time, and `occurredAt` does not follow
append order); records not yet folded; worktree stores, which do not cross (S13 §7); whether plan
lines were read from HEAD or the working tree; whether every plan line is a Reference; anything
above the household. Which device made a record is not printed as unknown, because the read does not
ask it: a record is known by its address and its store (§3).

## 8. Above the household (design only)

Missing nodes:

- A steward-signed household statement, where devices stop being named. Serve statements are
  device-signed only (S13 §6).
- A per-fold anonymity floor, already an open gap
  (`2026-08-11-measure-dynamics-confidence-ontology-design.md:514-518`;
  `genesis/data/timeline/backlog/measure-family-borrows-backlog.md` row 10). Households stop being
  named only once it exists.
- Notes-cross, open under this habit.
- An addressable sibling commitment, so a review is recorded where the reviewer sits; and with it,
  whether a household reading should ever let a review or acceptance be recorded against a
  sibling-held commitment.
- A folded copy passed back to a device that lost its store, so that the recovery property of §4
  holds end to end.
- Actor claims that cross, or another way for one admitted device to challenge and re-derive a
  state another established, so the household reading can say established and not only recorded.
- The collective's and the network's own readings, each beside the reading of the level above it.

A household row is class C: recomputed on each read from A2 declarations, B2 records and C intents
(S08, lines 676-682). The class at council and pool is open; the candidate designs disagreed and
none is adopted. The commons design's Q3 lists "a dashboard" among the things the elohim does
not do (`.claude/skills/elohim-commons-design/SKILL.md:79`).

## 9. The same read for a harvest-to-table flow

The siblings are the grower's own admitted devices. The kitchen that receives the delivery is
another agent, and crossing does not reach it; a receiver does not fulfil the grower's commitment,
and acceptance is an event on that commitment.

```
$ epr flow stations --sprint --on plans/harvest-to-table.md
plan · 3 lines · here z6Mk…F1
device:    1 accepted · 0 fulfilled · 1 claimed · 1 no claim
household: 1 accepted · 1 fulfilled · 1 claimed · 0 no claim
differ: wash-and-pack
INTENT              DEVICE    HOUSEHOLD  ACTION      STORE · SERVED BY
lift-garlic-bed-3   accepted  accepted   accepted    —
wash-and-pack       no claim  fulfilled  coordinate  <incarnation> · z6Mk…F2
deliver-to-kitchen  claimed   claimed    claimed     crossed, not bound (its store is not in its device's statement) · passed by z6Mk…F2
why: wash-and-pack 1 open finding <note CID> · this device's notes only
devices: z6Mk…F2 head folded 90 s ago
unknown: when each crossed record was made · records not yet folded
```

Keys and figures are illustrative. The practice the intents serve is a `ProcessSpec`, and one run
of it a `Process` (`model.rs:64`, `:419`). No quantity prints: the crossed record carries none
(`station_crossing.rs:1426-1442`), and an `Intent` holds an action, a resource specification, its
scope and who raised it, with no quantity (`elohim/epr-rea/src/model.rs:82-90`).

## 10. Cost

Unmeasured. Known costs: context decodes and clones the 43 MB ledger (`context.rs:198-199`);
`stations::declared` walks the git history of every stations file (`station_history.rs:617-680`)
and runs at least twice on the context path (`stations.rs:1132-1135`, `walk.rs:244`); each station
rescans the ledger and each commitment rescans it again (`reconciliation.rs:305-385`, `:1255`),
with linear lookups in acceptance (`acceptance.rs:768-772`).

The sprint read skips the walk and edge index and still takes 42 s, which suggests the walk is not
the whole cost. An index keyed by intent would not reach fulfilments, verdicts or acceptances, which
key on the commitment. So the first station profiles the 42 s sprint read before anything is built.

A first reading by difference was taken on Shem on 2026-12-20, one run of each read, processor
seconds of the child process, with the device at a load average near 20 and a ledger of 40,576
lines (43 MB). It is not the per-leg profile Rollup-cost asks for.

| Read | Wall | Processor |
|---|---|---|
| `epr flow concerns --corrections` (ledger decode and the closure index) | 1.2 s | 1.0 s |
| `epr flow stations --arrival --refresh` | 13.1 s | 10.9 s |
| `epr flow stations --presence --json` | 13.5 s | 11.4 s |
| `epr flow stations --sprint --json` (two runs) | 25.7 s, 25.1 s | 23.3 s, 23.7 s |
| `epr flow context <one habit atom> --json` | 35.2 s | 30.0 s |

Three things follow. The reads are bound by computation and not by disk: nine tenths of the wall
time is processor time. Decoding the ledger is about one second, so it is not the cost. About eleven
seconds are common to the presence, arrival and sprint reads, and the sprint read adds about twelve
more; which of declaration history, binding verification and crossed replay makes up the common
eleven, and whether the added twelve is the per-row evidence, is what the profile must say.

A per-leg reading followed the same day, from a timing switch built for it (`EPR_FLOW_TIMING=1`,
branch `feat/rollup-cost-profile`, commits bca54d9d and f1b9ad0b, not landed): three runs of the
sprint read and one of the presence read on Shem, a debug build, load average near 12. Legs nest
and their times include the legs inside them. The raw output is kept, untracked, in the main
checkout at `genesis/local-dev/station-rollup/`.

| Leg of the sprint read | Calls | Seconds, three runs |
|---|---|---|
| whole read | 1 | 21.9, 21.3, 27.9 |
| the loop over stations | 1 | 11.8, 11.5, 14.8 |
| establishing a commitment's evidence, inside that loop | 187 | 10.5, 10.4, 13.0 |
| validating a record and its structure, inside that | 152 and 608 | 4.7 and 8.6, first run |
| opening and decoding the actor store | 3,849 | 1.7, 1.7, 2.0 |
| reading declarations (a history walk is 2.0 of it) | 1 | 3.8, 3.5, 4.5 |
| recent landings | 1 | 3.6, 3.5, 5.0 |
| ledger decode | 1 | 1.0, 1.1, 1.3 |
| crossed records: collect, bind and replay | — | under 0.3 in each run |

So about half the read is this device establishing again the evidence of commitments it recorded
itself, on every read. The reviewer's candidate, the actor store, is decoded 3,849 times in one
read and costs under two seconds: real, and not the dominant leg. Everything done with sibling
records is too small to appear. The presence read spends 7.5 of its 14.4 seconds on the same
evidence leg, over 89 commitments. Three legs were not expected: the landings, the declaration
history walk, and classification of declarations (1.2 s).

What this decides for the build order. An index over the ledger is not needed. A scoped read saves
in proportion to the commitments it does not establish, and the household reading costs nothing
measurable. The saving that reaches ten seconds for the whole household is not establishing again
what this device already established, which is a question of where an established result may be
kept. §10a answers it. This is one device and a debug build; Rollup-cost's
Verify asks for the shares recorded as a habit delta once the station can be claimed.

## 10a. Established once, appealable always

This section is about an optimisation. It is not on the path to the finish line and nothing in
sections 3 to 9 depends on it.

Status: THEORY. Nothing in this section is built. It answers the question §10 raised, where an
established result may be kept, and it is written against the stances of
`genesis/docs/content/elohim-protocol/values-forward.md`, cited by number.

The question as first put was a false choice between a stored result and establishing everything
again on every read. A stored summary that nobody signed and nobody can appeal is what this habit's
guard refuses, and rightly. Establishing everything again on every read is a device declining to
take its own earlier judgment at its word, which is trust eliminated and not trust made
load-bearing (Stance II.4). The values already name the third thing. Establishing a commitment's
evidence is an act of judgment, and the audit is the price of the sight (Stance II.3): the act is
recorded where it is made, signed, and open to appeal. That record is an attestation in the sense
of `genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md`
§4a, which the steward's answers of 2026-11-25 already let stand in for a re-run when the result is
deterministic for its key (§9a of that design).

What is attested. One statement per establishment: the judge (the validator's own version), the
key (a content address over every record the judgment read: the commitment, its fulfilments,
reviews and verdicts, the actor claims it pins, the station's wording digest and the report bytes),
the result, and the signer. It is written by the acts that already write, which are fulfil, review
and accept, and by one catch-up verb for commitments established before this existed. A read
writes nothing. A read looks the key up: the same key from the same judge is the same question, so
its attested result is taken at its word. Any record changing under a commitment changes the key,
so there is no invalidation rule to get wrong; a changed commitment is simply a miss and is
established again.

What it is not. It is not the acceptance. The steward's acceptance, a reviewer's verdict and the
actor's claim remain the records they are; the attestation says only that this judge read these
records and found them to establish this result. It never stands in for an authority, and a
statement from a device the steward has not admitted counts for nothing, as an unbound crossed
record does (§3).

How good faith is made cheap, and bad faith dear, by the same rule for a person, a device and an
agent:

1. The floor is deterministic (Stance II.1). The key covers the inputs, so a result cannot be
   attached to records it was not derived from, and anyone holding the records can derive it again.
2. The cheap path is earned by standing (Stance III.2). An attestation is taken at its word when
   its signer is admitted, its binding holds, and no disagreement stands open against that signer
   for that judge.
3. Appeal is always open, and some of it is drawn by lot. Every read establishes again a small
   drawn sample of the attestations it relied on, which the signer cannot predict, and anyone may
   ask for a named commitment or for all of them to be established again. At about 56 ms a
   commitment (10.5 s over 187, §10), a sample of five costs a third of a second.
4. The sample grows with reliance. The more of a reading rests on one signer, and the faster a
   signer produces attestations, the larger the share of them drawn. This is the friction gradient
   of Stance II.1 applied to trust: standing that is leaned on harder is examined more.
5. A disagreement is recorded beside the original and never over it, as the enrichment record of
   the attestation design does. Most disagreements in a human-shaped world are honest: a judge of
   another version, a ledger not yet caught up, a report edited in place. So the record says what
   was compared and what differed, and it renders no verdict on the signer.
6. The consequence falls on reach and nowhere else (Stance IV.2). While a disagreement stands open,
   that signer's attestations for that judge are established again and not taken at their word:
   the signer has narrowed its own cheap path. Nothing is erased, nothing is locked, and the
   device's own work continues at full cost.
7. There is a way home (Stance II.4). Each later agreement, on the sample or on appeal, counts
   toward closing the disagreement, and the steward may close or uphold it by a ruling note. No
   state is terminal.
8. Repair is cheap because the boundary of §4 holds. A wrong attestation can have misled a reading
   and nothing else: it changed no state, review or acceptance. Repair is one establishment and one
   disagreement record.
9. The rate of disagreements is a stock a declared measure can carry to the existing feedback path
   (§6). This read mints no signal.

What this does to the levels above the household. The steward ruled for attestations that one
agreeing producer suffices at the reach a result has today and that more are expected as reach
grows (§9a of the attestation design). The roll-up inherits that: within a household one
attestation by an admitted device is enough, and a council reading a household's counts asks for
agreeing producers in proportion to how far the reading travels. That, and not anonymization
alone, is what a reading pays to graduate.

What is not known. Where the attestation lives and its five p2p-design-gate answers are an open
gap of the attestation design itself (its §4a) and are not answered here. Whether one device can
check another's signature on such a statement is the same design's second gap; until it closes,
this section is good for a device's own attestations and for nothing a sibling signs. The sample
size, the growth rule of step 4 and the number of agreements that closes a disagreement are
parameters to be measured, not asserted. Established-once builds the device's own half first.

### Review of this section, 2026-12-20

Codex astra 6.3 reviewed this section the same day and returned FIX FIRST; its report is kept,
untracked, in the main checkout at `genesis/local-dev/station-rollup/`. Four findings change what
is written above, and they are accepted as found.

The key as described is not closed. The judgment also reads actor-binding and appointment rulings
with their witnesses (`acceptance.rs:194-222`, `:601-663`), the repository's agent declaration
(`:257-280`), every evidence file a report names (`:314-319`, `:447-458`), scenario source bytes
(`reconciliation.rs:1323-1351`), later corrections, red runs and adverse reviews against the
commitment or anything it produced (`:1378-1419`), and issues the caller supplies
(`:152-193`, `:1425-1427`). A result taken at its word under an open key can be stale. This is the
condition the steward's answer of 2026-11-25 already set for attestations: a class becomes eligible
when its key is shown to cover what the judgment reads and its shadow has agreed with fresh runs.
The same holds here, so the claim of step 1 is a target and not a fact.

A content address proves which records were read, never that the judge was run honestly. An
admitted signer can attest a false result for its own work, and the sample finds it only with some
probability. What it gains is bounded by §4 to a misleading reading, which can hide an outstanding
review or misdirect attention; it creates no acceptance.

Restoration as written can be earned on easy commitments while the false statement stands. It
needs the disputed key itself established again, distinct draws, and the steward's ruling.

A read that finds a disagreement has nowhere to write it. The read returns it and establishes the
affected rows afresh; a separate, explicit act appends the signed record that names the original.
Until that record exists, the narrowing of step 6 does not persist between reads. And reuse must be
kept out of the write paths, which share the evidence function (`reconciliation.rs:1001-1026`,
`fulfill.rs:1347-1354`).

What follows for the build. The reviewer's simpler first step is taken, and it needs no trust
question at all: within one read, compute a judgment over the same records once and decode the
actor store once (3,849 decodes and 608 structure validations for 152 records in one read, §10).
That is the station Read-computes-once, and the household read waits on it and not on the
attestation. Established-once stays declared, runs in shadow first, and is met only when its key
is shown closed on two devices.


## 11. Stations

Under `agents-arrive-briefed`, in `genesis/agentic/.epr-meta/agents-arrive-briefed.stations.md`.

| Station | Title | After | Verify |
|---|---|---|---|
| Rollup-cost | the seconds of the all-stations read and of the plan-level context read are attributed to their legs before any roll-up is built | — | a profile on Shem names the share of ledger decode, declaration history, binding verification, actor-store decode and per-station evidence in each of the two reads, recorded as a delta in this habit's atom |
| Presence-declared | the brief presence read shows a sibling's record against the station it belongs to, and reads not declared here only for a station this device does not declare | — | with push-gate-pays-once/A declared on this device, the brief presence read shows the sibling's fulfilment against A and not as undeclared, inside the seven seconds its hook allows |
| Read-computes-once | within one read, a judgment over the same records is computed once and the actor store is decoded once | Rollup-cost | with the timing switch on, the all-stations read decodes the actor store once and validates each record once; its output is byte-identical to the read before the change on the same ledger; nothing is kept after the read ends |
| Established-once | a commitment's evidence is established when it is acted on and attested, and a read takes that attestation at its word while the records under it are unchanged | Read-computes-once | in shadow first: over every commitment on Shem's ledger and on a second device, the attested result equals the result established afresh, and a fixture that changes each input the judgment reads in turn changes the key; an attestation whose signed result was altered is found on a controlled draw; a disagreement is appended by an explicit act and never by a read; restoration needs the disputed key established again and the steward's ruling; an attestation from a device the steward has not admitted counts for nothing |
| Rollup-scope | the station read takes a habit or a plan as its scope and prints every station that scope refers to, each with this device's own state | — | for a plan that refers to 39 stations across nine habits, one read prints 39 rows with none left for a further request, a station of an inactive habit with no claim included, and each state equals the context read's state for that station |
| Rollup-witnesses | a sibling's record beside a station names the store it belongs to and every admitted device that serves it, and reads crossed, not bound when no serving device binds | — | where two admitted devices serve one store the row names the store and both devices; a station with records from two stores shows both; an unbound record leaves this device's action as it was and reads crossed, not bound with its reason; the crossing record gains no field |
| Rollup-why | each roll-up row carries the count and addresses of its station's open findings and rulings, from the one selection the fulfilment report uses | Notes-by-subject, Rollup-scope | the fulfilment report and the roll-up call one shared selection and for one station list the same open findings; a steward's ruling prints in its own words and another session's as an address; the read stores nothing and says its notes are this device's only |
| Rollup-household | the station read gives two readings side by side, what this device's own records hold and what the steward's admitted devices hold between them, and names the stations where the two differ | Rollup-scope, Rollup-witnesses, Cross-live-proof | run on Shem and on a second device: each habit shows the device reading, the household reading from bound records and the stations that differ; a sibling's fulfilment moves the household reading and the difference and changes no state, review or acceptance on this device; each device shows the age of its last folded head and the age of each sibling record reads unknown |
| Rollup-view | the Avodah progress view reads a plan's roll-up through the reconciliation reader it reads today, with the household reading beside the device's | Rollup-scope | the view renders a plan's stations from the roll-up, and a sibling's record arriving moves the household reading and is not reported as this device's evidence changing |
| Plan-stands-answered (finish line) | a steward asks where a plan stands and gets every station, what this device holds, what the household holds and where the two differ, with what is open on each and why, in one read, and can act on it without reconciling records by hand | Rollup-household, Rollup-why, Rollup-view, Read-computes-once | the two scenarios tagged @concern:agents-arrive-briefed in station-identity.feature pass; on Shem and on a second device, a session that did not do the work answers from that one read which stations of the 39-station plan are done, which are held on a sibling and which are open with a finding, each answer checked against the records; and the read returns within the seconds the design states, so the question is asked as often as it is needed |

The seconds the finish line refers to are ten (§0).

Declared on branch `docs/station-rollup-read-2`, re-run with the station verbs on dev's stations file after an earlier branch was cut from an older base; the station first drafted as Rollup-origin is Rollup-witnesses. No station carries the move of the
pure state fold into epr-rea (§2): S12 §6.1 designs it, and whether Rollup-scope needs it first is
for Rollup-cost's profile to say.

## 12. Open questions, and what is least sure

1. The class of a roll-up row above the household, and who holds it.
2. Whether one station's slice of the ledger suffices for acceptance replay
   (`acceptance.rs:768-772`); if not, an index cannot replace the rescans.
3. Whether every ruling's author can be resolved to the steward or not.
4. Where a refused acceptance, a stale state and a superseded claim sit on the household reading's
   order of furthest states.
5. Whether the roll-up carries the household reading as a separate reading or the Avodah view
   compares the device reading only (§4); Rollup-view decides.
6. How a store only one device serves comes to be served by another, so the recovery property holds
   for every store (§4, §8).

Least sure: the parameters of §10a (sample size, how it grows with reliance, what closes a disagreement), and whether the household's System 1 is its habits or its devices.

### Added 2026-12-22: from a steward asking how the epic was going

The steward's direction: "I like that you have granularity on the not started -> acceptance -> habits
dimension those should be views/folds over the same work/valueflows". The read built from this design
already is that fold: `epr flow stations --sprint --on <plan>` gave the CI/CD plan's 40 stations, both
readings and each habit in under five seconds. Three gaps showed in use:

- **The session asked did not know the read exists.** It joined three sources by hand, counted every
  station of the plan's six habits, and answered 141 where the plan has 40. The `station-keeping` and
  `valueflow-authoring` skills do not name the command, and neither does the arrival line's help for
  this question. This is an `agents-arrive-briefed` failure and not a missing fold.
- **The scope's own history is not shown.** The plan went from 33 stations to 40, and the steward read
  that as a shifted baseline. The read should say what was added, split or retired since a named
  revision, so that growth in the plan is not mistaken for lost progress.
- **The answer depends on the checkout's age, quietly.** From a checkout behind `dev` the same command
  counted 33 stations. It prints `working tree`; it should say when the plan it read is behind.

#### Hand-made answer and roll-up, side by side

| | Hand-made | Roll-up |
|---|---|---|
| Scope | Wrong at first (141), then the plan | The plan, 40 stations |
| Accepted | 24, plus 7 ticked lines it could not place | 30 |
| Finished, not accepted | Found by joining two reads | Given, with the devices that hold it |
| Per habit | Accepted out of all the habit's stations | Every stage, for the plan's stations |
| What is open and why | Not looked at | Given for each row |
| What was added since the plan had 33 | Found by comparing with an old revision | **Absent** |
| Whether each habit is kept | Read, then left out of the answer | **Absent** |
| Fit to read aloud | A short table | 108 lines, 23 KB; the first line counts this device's actions (8 accepted), not the household's 30 |

The hand-made answer reached for the right shape and the wrong source. The roll-up has the right source
and stops one step early.

#### The last step: from accepted work to a kept habit

A station says work was accepted. A habit says the system now does the thing, by its own check. The
two do not follow from each other, and this plan shows it in both directions:

| Habit | Plan stations accepted (household) | Habit status |
|---|---|---|
| `pin-attestation` | 1 of 1 | red |
| `ledgers-fold-once` | 2 of 2 | red |
| `push-gate-pays-once` | 11 of 14 | green |

So the steward's range runs: not started → claimed → finished → accepted → **habit kept**. The last is
shown beside the others and never computed from them. "All accepted, still red" is the most useful
row on the page: the planned work is done and the promise is not yet kept, so either a station is
missing or the check has not been run.

#### A slice (proposed, not claimed)

`epr flow stations --sprint --on <plan> --brief`, a rendering of the same read, one screen long:

1. One line of household totals: accepted, finished, claimed, not started, of how many.
2. One row for each habit: those four counts, and the habit's declared status with the date of its
   newest evidence line.
3. The stations not yet accepted, by name, each with its stage and who holds it.
4. `--since <revision>`: what the plan added, split or retired. Without it, the line says how old the
   plan it read is against the published head.

5. Items 2 and 3 in working order: what is ready now, then what waits and on which station. Where no
   order was declared, the line says so and does not imply one.

It adds no record, store or verdict. Then name the command in the `station-keeping` skill and in the
arrival line. The Avodah view can take the same rows. **Done when** a session that has not seen this
page is asked "how is the epic going?" and answers from this one read, with the right total, and names
any habit whose stations are all accepted while it is still red.

#### Order, columns and a burndown

The steward, on the comparison above: "only thing I'm seeing missing in your last response there is
sequence (and/or priority).. that's where stations intersect with scaffolding, stories, and pedagogy"
and the statuses "should be able to resolve dimensionally in to columns (because I'm seeing an emergent
kanban view, that could connect to a burndown chart).. we see elohim protocol emerging as avodah
governance over process over the atoms".

**Sequence and priority are two things.**

- *Sequence* is a fact about the work: this needs that first. Its home is `After:` in the stations
  file. It is thin: 15 such edges over about 157 stations in the six CI/CD habits, and none in two of
  them.
- *Priority* is a choice about attention, and it belongs to people. Today it is the active habits and
  the order of attack a plan tells in prose.
- *The telling order* is a third, and the pedagogical one: what makes the next thing understandable.
  A plan's scaffolding and an a2o story's chapters carry it. A learning path does the same with
  concepts and what must be known first, so one drawing of "ready, and what it opens up" may serve both.

**Defect found while reading the order.** `blocked` is decided from this device's records only. All four
stations this plan showed as blocked on 2026-12-22 wait on a station the household holds as finished
or accepted. The read should say "ready, by the household's record" beside the device's own state.

**One sketch: columns and lanes.** Not started, claimed, finished and accepted are columns, and a station's card is in
exactly one. In this sketch *kept* is not a fifth column, because a station never becomes a habit: that much is a
fact about the records and holds in any view. The habit is the **lane** the
cards travel in, with its status at the end. A lane whose cards are all accepted and whose end is red
is then visible without a word of explanation. Lanes may also be people, devices or plans, which is
the same fold with another grouping. Moving a card asks for the real act (claim, fulfil, accept) and
shows its result; the October 13 design already rules this. The Avodah app has a `project-board`
component and a declared work-progress view to draw it with.

**A burndown needs dates the read does not have.** A sibling's crossed record carries no time (section
7). Until it does, a household burndown can only start from the day someone begins recording readings;
the past stays unknown and is not reconstructed from file dates. When it is drawn, added stations are
their own line, so 33 becoming 40 reads as growth in scope and not as work undone. A second line for
habits kept says whether finishing the work is changing what the system does.

In the protocol's own terms: the atoms are the content and the acts, process is how the acts are
ordered, and governance says which acts count. Avodah is the lens that reads the three together. The
board owns none of it.

#### Links, folds and the view someone reaches for

The steward: "preceeds/enables, those are usually relational links in a graph.. so what I'm describing
as a kanban is an aggregate view over a fold, so you can see a story from two dimensions it's "Nextgen
CI/CD epic" or it's "station implementation plan" or maybe a item's "senarios"... what you're doing
writing the story, or doing the detailed work, becomes what valueflow you (whoever you are) reach for".

Three layers, each made only from the one before:

1. **Links and acts are recorded.** `After:` is *precedes*. *Enables* is the same link read from the
   other end, so it is derived and never stored twice.
2. **A fold** reads them into one answer for one scope: this station is accepted, that one is ready.
3. **A view** draws the fold for someone, in any form. This document fixes none.

The scope is a choice of where to stand in the graph, and not a different set of work. Four examples of
many:

| Standing at | One card is | The act within reach |
|---|---|---|
| The epic | a habit or a station | choose what matters next, accept |
| A plan | a station | order, split, claim |
| A station | its checks and scenarios | do the work, show evidence, review |
| A story | a scenario | write it, say what a person should experience |

One station can be on all of these at once, and moving it in one moves it in all, because each reads
the same act. No view is the parent of the others. Which one a person or an agent opens follows from
what they are there to do; it is offered and never assigned by who they are.

Links that exist: a station serves its habit, comes `After:` another, is told by a plan, names its
`Checks:`, and is claimed, fulfilled, reviewed and accepted by acts. Links still missing for the table
above: a station to the backlog row it answers (`Satisfies:`, designed and not built), a station to the
particular scenario that shows it (today by way of the habit's checks and `@concern:` tags), and the
telling order of a plan or story, which is prose.

#### The views are play; the primitives are the promise

The steward, on an earlier draft that defined swimlanes as "the board grouped by who": "don't collapse to
what you can visualize. High-dimensional data can be visualized in many different ways if we supply the
right primitives on the eprs, a variety of UX should fall out the quality of the epr/epr-rea/ and viable
system models, and we're visualizing as an exercise in vision to play with how we'll create beautiful
experiences as it's own kind of feedback loop.. but keep that in mind not to constrain either with an
inflexible spec constrained to any narrow visual conception".

So every board, lane, column, card, path, map, health bar and burndown named in this document is a
**sketch**. None is a requirement, a data shape or a limit on another view. "Column", "lane" and "card"
are words for one drawing and do not belong in a record, a fold's output or an API.

**What this layer promises** is that the work can be read along any of its dimensions, alone or
together, including ones nobody has drawn yet:

- *what* the act was about, by content address;
- *who* did it, for whom, and who answers for it;
- *which promise* it answers, and which purpose that serves;
- *what it links to*, in either direction;
- *when*, and by whose clock;
- *how settled* it is, on whose word, and what is unknown;
- *who may see it*.

The list is open. A new dimension is a new fact on a record or a new link, and it needs no change to
the views that do not use it.

**Three tests of the primitives**, to use in place of a list of screens:

1. A view nobody planned can be made without a new record type or a new field added for that view.
2. Two quite different views of the same work agree, because they read the same acts.
3. A view can say what it left out. Every picture of many dimensions drops some of them.

**The loop runs both ways.** Playing with a picture is how a missing primitive is found: sketching a
burndown is what showed that the acts have no reliable time. The finding goes back to the record as a
general fact (an act has a time) and never as the picture's need (a burndown needs a date column). In
the other direction, better primitives make room for experiences no one has imagined.

A swimlane is one such sketch. A live session, seen as who took which lane, becomes a picture of who
delivered what once it ends. The same acts could as well be a braid, a map, a score, a timeline or a
story told aloud. See `genesis/data/timeline/backlog/work-records-carry-comparable-times.md` for the
missing time.

#### The steward, the elohim and the commons

The steward: "another dimension that's important here is the steward (me) and the elohim (agents/ie
y'all).. those roll-ups are going to be imporntant to track of the balance between my attention,
stewardship as a human in this system and the commons".

This is a dimension of every act: a person did it, an agent did it under a person's standing, or a device
did it by itself. The participation design (2026-11-22, P2, P3, P11 to P13) already rules how the first two may
be read, and those rulings hold here. **The balance is therefore not one ratio.** A person's attention
and an agent's compute are different in kind, and adding them would price one in the other. Three
readings stay side by side:

| Reading | Asks | Warns when |
|---|---|---|
| The steward's attention | What was asked of this person, and was it theirs to decide? | asks repeat, arrive scattered, or could have been settled without them |
| Stewardship | Where did their judgment shape the work: purposes, rulings, corrections, acceptances? | things pass under their name that they never saw, or judgment sinks into chores |
| The commons | What did the work leave that others can use, tend or decide? | all of it still depends on one person |

Either extreme is a failure. If everything needs the steward, they are a bottleneck and worn out. If
nothing does, their name is a stamp. A fall in asks is good only while the judgments that are theirs still
reach them.

**What the records say today, and why no balance may be drawn from them yet.** On the ethosengine ledger,
2026-12-22, 18,037 acts name the steward as the doer. At least 17,293 of them (96%) are automatic
measurements, 11,390 of which are device coordination events such as a session mooring. A plain count by
person would say the steward did more than the agents did. The reverse error is there as well: the
steward's own words are mostly recorded by an agent (82 of the 124 rulings name an agent as the doer), so a
count of rulings does not say who decided.

Missing nodes, each a general fact and none a view's need:

1. **Acted, or answers for.** The doer of an automatic act is the device or program; the person answers
   for it through the `steward:` slot, which exists. Habit `acts-attributed-to-participants` (red) is the
   home. Old records are not rewritten; a reader says which were automatic.
2. **Decided by, or written down by.** A ruling names whose judgment it was apart from who recorded it,
   with their words. Covenant clauses do this already (`party` and `quote`).
3. **Asked of a person.** An ask with one identity and its outcome: answered, still open, or not
   needed after all (P13). There is no such record today.
4. **Left to the commons.** What others use or tend, by reach and by who else has taken it up.

**Boundaries, and the assumption they first carried.** The first draft of this paragraph said the attention
reading "stays on their device" and that agents may not use it to win more attention. The steward's
caution: "What I'm doing here is developing collaborative primitives by modeling with you over three
different workspaces, and potentially multiple sessions with different models. Devices give us our compute,
token, energy, primitives, and my stewardship of those devices (in the physical world) couple me to my
embodied stewardship of supporting this work with ram upgrades, electricity bills, replacing hard-drives
ecetera.. So there's a big seam here.. that if you're thinking like a dev in the last decade, you're going
to miss."

The draft took its picture from the last decade: one user, one screen, and software that wants something
from them, so the best design is a fence. Three things in it were wrong.

1. **One person is not one device.** A steward is whole across every device and session they tend. The
   reading belongs to the person, and is whole wherever they are, among the devices they have admitted.
   "On their device" would cut it in three.
2. **A device is not a privacy fence with a screen.** It is where the physical world carries this work. Someone
   bought it, pays for its power, adds memory and replaces its disks. That is stewardship, and it is
   embodied: it takes money, hands, a room and a day.
3. **The elohim are not a feed to be defended against.** They are participants in one work, and part of what
   the balance is for is that they know what carries them and tend it: use less, waste less, say early that a
   disk is failing, and take on what they can.

#### The seam: embodied stewardship and the work it carries

`care for a device (money, power, parts, hands) → **missing: what that care makes possible** → compute and
inference → acts → what the commons gains`

The ends of this chain exist and the join does not. The records count events, verdicts, edits and seconds.
None carries energy, tokens, money, a repair or a part. So the largest thing a person gives here is invisible
in the account of the work, while each session that runs on it is counted. An account like that would
credit the agents and forget who keeps the lights on.

The vision already asks for the join. The daily-life epic: "These tools use electricity, storage,
maintenance, and people's time", with who is contributing "money, equipment, or care" there to be seen "when
a decision needs them". The glossary says the digital owes what it recovers to "the harder
socio-ecological floor (land, water, ecology, embodied provision)".

In REA terms nothing exotic is needed. A device is a resource with a steward. Power, a part, a subscription
and an hour of repair are flows into it, given by someone. Compute and inference are flows out of it, into
acts. Then the work can be read back to what carried it, and forward to what it gave. A fourth reading joins
the three above:

| Reading | Asks | Warns when |
|---|---|---|
| Embodied provision | What keeps this running, who gives it, and does it hold? | the work grows and the care for what carries it is unseen, falls on one person, or cannot last |

**Not a software factory.** The common view of many agents is one operator over many machines, watching
output. It has two parties, a boss and workers, and it measures throughput. This has people, elohim, the
devices and places that carry them, and a commons that all of it is for. The steward is inside the picture as
a giver and a receiver, and not above it as its operator. More agents at work is not by itself a good
result. The question is whether people and the commons are better held, and whether what holds them can
last.

**Limits that remain**, for better reasons than the first draft gave:

- A person is never priced in compute. The provision reading makes care visible. It does not turn care into
  a wage, a debt or a score, and a person may give without having it counted.
- "Gift" must not hide a cost. The steward: "right now.. it is a gift, because we don't sit within a network
  that honors that as any "wage"", and "the goal is to build a network that doesn't NEED a wage, where we
  can re-establish all those embodied primitives that meet the deepest vison of human life well lived".
  So two different things share the word. Today it is a gift because nothing gives back, and the giver's
  living has to come from somewhere else. In the network this is for, it is a gift because the giver is
  already held: fed, housed, rested, cared for and among people. The reading must be able to tell them
  apart. It asks whether care is also reaching the person who gives it, and by what path, and it says so
  plainly when none is recorded.
- What was asked of the person is counted. How long they looked, and how fast they answered, is not.
- Others see what the person chooses to show, at the reach they choose. A household or a collective sharing
  the care of its devices will want to see it together, and that is theirs to decide.
- Costs that cannot be measured yet are printed as unknown and never as zero.

**The same signals, turned around.** The steward: "google analytics.. all that surveillance weaponized against
us... in our elohim protocol, running on stewarded compute it's human infrastructure that deeply cares for us
and our neighbors". These readings use much the same raw material as analytics: who acted, when, on what.
Good intentions do not separate the two, and neither does owning the machine, since a household or a
collective can watch its own members. Five questions do, and every reading here should answer them:

1. Can the person it is about see it, all of it, first?
2. Does it serve them, or someone acting on them?
3. Can they correct it, withhold it, or leave with it?
4. When it notices something, does help come, or only a record?
5. Does a neighbour appear in it only as they have chosen to?

This is a seam to design with the steward and with shefa, where value and provision live. It is recorded
here because the roll-up is where its absence shows.

## 13. Review and ruling

Reviewed by Codex astra 6.3 on 2026-12-20; its report and the prompt it answered are kept, untracked, in the main checkout at `genesis/local-dev/station-rollup/`. A second check of this revision by an Opus seat the same day found §11 out of step with the reworded stations and the household states undefined against what crossed records establish; both are corrected here. The verdict was FIX FIRST on four items.

- B1: the mock gave an unbound record the action `coordinate`, which needs a bound contact, and
  mixed action counts with state counts. §3 keeps the device's own action for an unbound record,
  shows the binding failure beside it, and keeps action counts apart from state counts.
- B3: the sprint read skips stations of inactive habits; the origin device cannot be read from the
  records; the finding join exists in `fulfill.rs`; the Avodah view compares whole readings. §3
  lifts the skip for a scoped read and counts it on the bare read, and names store and serving
  devices in place of an origin; §5 extracts the existing selection; §4 keeps the household reading
  out of what the view compares, or leaves that to Rollup-view.
- B5: Rollup-origin needed provenance the records do not carry, so Rollup-household could not be
  met. The station is now Rollup-witnesses, which as §3 designs it needs none. Rollup-view and Presence-declared stay
  independent.
- B6: the scenario gave D a delivery without its claim, counted A as both delivered and accepted,
  and checked no store, binding, finding or ruling. As it now reads (`station-identity.feature:238-257`)
  it gives D a crossed claim and delivery, counts each station once, and checks the store, the
  device that passed the copies and an unbound record. Findings and rulings stay with Rollup-why's
  Verify, and the 39-station two-device timing with Plan-stands-answered.

The steward's ruling, given after the review: "The network holds the root, not the device, that's a
protocol design." Both readings are held: the difference between them shows where the local
artifacts are at the device level, while the household, the collective and the network hold the
real root, and session state flows live from agents working on the network so they can coordinate.
"The social compute substrate is to suggest that real sovereignty, safety, abundance, and freedom is
afforded through systems of trustful good-faith community. Remember grandmas' identity is never
lost. We're working from that same principle."

This revision has not itself been re-reviewed by that seat.
