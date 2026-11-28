---
title: The device gives each claim one reading — the plan for slice FB-2
id: feedback-fb2-device-reading-plan
status: active
class: process-meta
process_subdomain: feedback
date: 2026-11-28
steward: human:matthew
author: "Claude (session 3d494616 on shem, Fable 5.2), on the steward's pick of 2026-11-28; inventory read from the code by Codex (astra) and checked where this plan says so"
serves: [private-feedback-loop]
refines: feedback-loop-contract-plan
cites:
  - "feedback-loop-contract-plan | the stations plan whose station FB-2 this plan breaks into four claimable parts | sha256:35629b9336046c15 | path: genesis/docs/superpowers/plans/2026-11-27-feedback-loop-contract-plan.md"
  - "feedback-as-a-lifecycle-item-design | the design whose section 6 (the judge, rules R1 to R18) this slice ports to Rust without adding a rule | sha256:627dc0523743df7a | path: genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md"
  - "feedback-contract-fc4-reading-and-summary-draft | the note that describes the model, the lives and the draft schemas the Rust judge must agree with | sha256:007cb75a5a4aed16 | path: genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4-reading-and-summary-draft.md"
---

# The device gives each claim one reading — the plan for slice FB-2

This is the plan for station FB-2 of the feedback loop's stations
(`2026-11-27-feedback-loop-contract-plan.md`): "the device reads the declarations of the
producers it runs and gives each term one reading". On 2026-11-28 the steward, choosing among
offered options for what this work's session takes up next, picked "Plan slice FB-2". The option
read: a plan under the designs' working postures, and no code until he has seen the plan. **No
station below is claimable for code until he has seen this document.**

Words, for a reader who starts here. A **producer** is a tool that reports what went wrong or
right (brit is the first). A **claim** is one declared kind of observation, named by an id the
producer ships in a **declaration** (a file `{"claims": [...], "cures": [...]}`; a **cure** is a
release's statement that it fixed a claim). The **store** is the device's private feedback
store, written by `epr feedback capture`. A **unit** is one claim on this device, named by the
first release that reported it failing. The **judge** gives each unit one of nine **readings**,
tried in this order: `reopened`, `stale-emitter`, `cure-available`, `on-watch`, `retired`,
`superseded`, `review-due`, `unrecorded`, `open`. The judge's design is the lifecycle spec's
section 6 (rules R1 to R18). Today it exists only as a model in JavaScript, in
`genesis/orchestrator/reading-and-summary-schema.test.mjs`, pinned by 139 scripted **lives** of
one claim (954 steps) in `fc4/lives.json`. A **fact** is one of sixteen yes-or-no statements
about a unit (`fc4/facts.json`); the reading is a function of the facts, and
`fc4/precedence-cases.json` holds 73 separate cases of that function alone: a set of facts and
the reading it must give. `fc4/reading-to-state.json` maps each reading to the summary state
it sends and the words a person is shown, and `fc4/term-reading.draft.schema.json` is the draft
JSON Schema of one printed reading. Paths that begin `fc4/` are under the sprint directory,
`genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/`.

Two of the steward's open decisions shape the judge. The one that matters here is decision 10
of the lifecycle spec: whether a claim can close while a **kept** record of it stands (a record
a person wrote, or one a commitment was tied to), without that record's author. He has not
ruled. The model answers no until he does, behind one named switch; that default is called its
posture, and a life can be scripted under either value of the switch.

## What is true today (checked 2026-11-28, on dev `4199f94d9d`)

- **The store holds records and nothing else the judge needs.** Its record kinds are
  `Occurrence`, `Interpretation`, `CommitmentLink` and `EvidenceLink`
  (`elohim/epr-rea/src/feedback.rs:73-86`, read by Codex). An occurrence carries the claim, the
  outcome, the time, the participant, the session key and the emitter
  (`elohim/eprfs/epr-cli/src/feedback/claim.rs:120-147`). It holds no aggregate, no note, no
  declaration, no cure, no validity horizon and no landing time. An older record's `automatic`
  field may be absent (`feedback.rs:167`: "None is historical, unknown capture provenance").
- **Nothing in `epr` reads a declaration**, and the brit on this device cannot print one. The
  device's head brit is 0.3.5 and has no `feedback` subcommand (checked: `brit feedback --help`
  answers "unrecognized subcommand"). Which brit release first ships
  `brit feedback claims --json` is not established here. A declaration that the judge can read
  today is the fixture brit's branch produced (`brit-0.3.10-a99143327.claims.json`, 72 claims,
  no cures) and any file written by hand.
- **The bin store knows what a device runs.** `elohim/eprfs/device-runtime/src/bin_store/`
  holds the followed tools, each one's releases and its `current` head (`lifecycle.rs:56-83`,
  `mod.rs:123`), and a landing time (`landing.rs:448`). Read by Codex; not opened by this
  session.
- **Without compaction, seven of the nine readings can occur.** `on-watch` and `retired` need
  aggregates, which only the retire command makes (stations FB-5 and FB-6, behind FC-11).
  Twenty-five of the 139 lives use no retire event (twenty-one of them under the default
  posture), counted by this session.
- **`epr feedback triage` exists** (`epr-cli/src/feedback/mod.rs:144`, `response.rs`) and the
  lifecycle spec names it as the command that gives the readings (its section 12, FB-2).
- **Where a change lands matters.** A change under `elohim/eprfs/epr-cli/` selects the eprfs
  pipeline and no Edge build. A change under `elohim/epr-rea/` selects the Edge build and six
  more pipelines, so it restarts the fleet (graph-walker, run by Codex for both paths). **This
  slice changes no file outside `elohim/eprfs/epr-cli/` and the orchestrator's suite.**

## The shape

Three parts, each a pure function or a reader, in `elohim/eprfs/epr-cli/src/feedback/`,
following the pattern of the `feedback recorder` line that `epr device status` prints
(`feedback_recorder_fact` gathers what is on disk, `feedback_recorder_check` is a pure reading
of what was gathered; `epr-cli/src/device/arrival.rs:939-1075`):

1. **`judge::read(&Facts) -> Option<Reading>`** and `judge::summary_state`, pure. `Reading` is
   a closed enum of the nine names; `None` is a unit with no failure on record.
2. **`judge::facts(&Stock) -> Facts`**, pure. `Stock` is what the model calls a unit: its
   records (session, kind `covered` or `kept`, participant, release, time), its declaration
   entries, the head release, and the rest of the model's fields. It carries aggregates and
   notes as data, because the lives do; nothing on a device fills them until FB-5.
3. **A gatherer and the command.** The gatherer reads the store's occurrences and commitment
   links, groups them into units, reads the declarations, and builds a `Stock` for each unit.
   `epr feedback triage --readings [--json]` prints one line per unit: the claim, the reading,
   and the facts that decided it. It writes nothing.

The judge is ported from the model, not designed again. A rule changes in the lives first, then
in the model, then here: this plan adds no rule.

## Stations

- [ ] **FB-2a — the judge's reading is one pure Rust function that agrees with the model on every case** (serves private-feedback-loop)

State: not built; not claimable for code until the steward has seen this plan. `Reading`, `Facts`, `read` and `summary_state` in `epr-cli/src/feedback/judge.rs`. The crate keeps a register of its decision points, `elohim/eprfs/epr-cli/seam-registry.yaml`, in which each function that gives a verdict names its answer to the sixteen concern classes of the table below and the test that pins each; `read` and `Reading` gain a row there.

Verify: a test named `live_corpus_…` (so that it keys the `eprfs-live-corpus` gate and not the eprfs workspace) reads `fc4/precedence-cases.json` and `fc4/reading-to-state.json` and finds the Rust reading and summary state equal to the stated ones for all 73 cases; a case with a fact the Rust type does not know fails the test instead of being skipped.

- [ ] **FB-2b — the facts of a unit are one pure Rust function that agrees with the model at every step of every life** (serves private-feedback-loop)

State: not built; depends on FB-2a. The model's event handlers are not ported. A script in the orchestrator's suite replays the lives through the model and writes, for each of the 954 steps, the unit the model holds, its facts and its reading, to one generated file in the sprint directory; a test in the same suite fails when that file is not what the script writes today. The Rust test reads the generated file.

Verify: a `live_corpus_…` test finds `facts(stock)` and `read(facts(stock))` equal to the model's at all 954 steps of all 139 lives, both postures of decision 10 included; the generated file's freshness test runs in the orchestrator's gate. That gate runs each test in a copy of the tree that holds only the files the test is declared to read, so the test and its reads are added to the list of them, `genesis/orchestrator/suite-reads.json`.

- [ ] **FB-2c — `epr feedback triage --readings` gives each unit in the device's store one reading from the declarations it can read, and says what it could not judge** (serves private-feedback-loop)

State: not built; depends on FB-2b. The gatherer reads a declaration from `.epr-meta/feedback-claims.json` in the directory that holds the feedback policy (the nearest directory at or above the working directory with `.epr-meta/feedback-policy.json`, which every `epr feedback` verb already finds) and from any file named with `--declaration`. Reading brit's declaration out of the head release in the bin store is a fourth station, FB-2d, because no brit release this device runs carries one yet.

Verify: the twenty-five lives that use no retire event, each turned into records in a fixture store and a declaration file by a test helper, read as the life states at every step through the binary; an occurrence from a release behind the head reads `stale-emitter`, and `cure-available` once the store holds a later observation from the head and the head's declaration lists the claim in `cures` (the station's own probe in the stations plan); a unit whose emitter no declaration knows reads `unrecorded`; a declaration that its JSON Schema refuses (the producer-declaration schema of station FC-2) is reported with the schema rule that refused it, for example `additionalProperties` or `enum`, and the place in the file, and its units read `unrecorded`, said apart from "no declaration"; a unit the model refuses as not modelled is listed under its own heading with the reason and a count, and is not dropped; the store's bytes are the same before and after the command.

- [ ] **FB-2d — the declaration of a producer the device runs is read from that producer's head release in the bin store** (serves private-feedback-loop)

State: not built, and not startable: it waits on a brit release that ships `claims.json` or prints it (`brit feedback claims --json`), and on a reading of the bin store's interface that this plan has not made.

Verify: with a brit release that carries a declaration as the bin store's `current`, `epr feedback triage --readings` reads it with no `--declaration` argument, names the release it read it from, and an older release's unit reads `stale-emitter`.

## What this plan decides, and what it leaves

Decided here, as engineering, each reversible:

- The command is a flag on the existing `triage` verb, as the spec names it, and not a new verb.
- The lives reach Rust through a generated file in the sprint directory and `live_corpus_…`
  tests. The other way, copying fixtures into the crate, would make every change to a life pay
  the eprfs gate (about 45 minutes on this device).
- `Stock` has the model's shape, aggregates and notes included. Station FC-11 (the store's
  contract) decides how a store holds them; it does not change what the judge is given.

Taken from the designs as working postures, none of them decided here:

- **Decision 10** (can a claim close while a kept record of it stands). The Rust judge carries
  the same named switch as the model, `true` until the steward rules, and the conformance test
  runs both values.
- **The ten things the model does not handle** (lifecycle spec, end of section 6). Rust does
  what the model does for each; where the model refuses an input as not modelled, the command
  reports the unit as not judged.
- **A record with unknown provenance** (`automatic` absent). Proposed: read as `kept`, which
  under the default holds its unit open. The spec does not say; this is a question for the
  steward before FB-2c, listed below.

For the steward, before FB-2c starts:

1. Is a record whose provenance is unknown a kept record (the cautious reading: it can hold a
   claim open) or a covered one (it can be compacted)? Cost of the first: old records keep
   their claims `open` until a person looks. Cost of the second: a person's old report could be
   counted away. Recommendation: kept.
2. May FB-2c ship reading only `.epr-meta/feedback-claims.json` and a named file, with brit's
   own declaration waiting on a brit release (FB-2d)? Until then every brit claim on this
   device reads `unrecorded`. Recommendation: yes, and say so in the command's output.

## Design gate (run 2026-11-28, before this plan was written)

No entity here is notarized, linked or sent to a peer. There is no entry type, no coordinator
function, no table, no route and no sync message.

| Thing | Class | Address | Source of truth |
|---|---|---|---|
| A feedback occurrence (exists already; unchanged) | Private | the store's own content address | the device's private store |
| A producer's declaration | Ephemeral on the device: read from the producer's release, rebuilt by reading it again | content-derived: the release that carries it, named by the bin store's `current`, a declared head, not "the newest" | the producer's release |
| `Stock`, `Facts`, a `Reading` | Ephemeral: computed at each run and stored nowhere | none | recomputed from the two rows above |

- **Head-plane cost:** none; nothing is notarized. Items at one year on the DHT: zero.
- **Network stakes:** the judge behaves the same at every stage; none of its cost is priced by
  stage.
- **Back-fill check:** there is no coordinator function and no route, so no hash is returned
  or accepted; no integrity zome is touched and no DNA hash moves; the quiesce number does not
  change.
- **What a person can do alone:** everything in this slice works on one device with nothing
  else reachable. A declaration from a newer release adds cures when it arrives and is not
  required.
- **Identity:** a unit names a release (the emitter) and a participant already in the record.
  No tier, role or capability is introduced.
- **The worst holder:** whoever holds the device sees what its private store already holds.
  This slice adds no store and no aggregator, and sends nothing anywhere; the summary that may
  leave a device is station FB-4a.

The concern canon, for `judge::read` and the command. The lifecycle spec's section 14 answers
it for the design as a whole; these are the answers this slice's code must pin, each by the
test named, and each a row in the crate's seam registry when the code is written:

| Class | Planned state | What pins it |
|---|---|---|
| C0 plane location | answered | the device's private store and local files; no network call in the command (FB-2c) |
| C1 anti-self-election | answered | a producer's cure entry yields `cure-available` and not `retired`; only the device's own later observations and the retire command close a claim (lives, FB-2b) |
| C2 monotonic authority | partial | the command changes no record; nothing yet refuses an older declaration replacing a newer (the spec's own gap) |
| C3 liveness | answered | `read` is total: every set of facts gives one reading or none (73 cases, FB-2a) |
| C4 honest absence | answered | no declaration, a refused declaration, an unreadable store and a unit not modelled are four different answers (FB-2c) |
| C5 evidence, not authority | answered | a declaration is the producer's claim; the reading is re-derived from the device's own records (FB-2b) |
| C6a bounded work | partial | one pass over a store whose size its policy bounds; the command has no deadline of its own |
| C6b idempotent effect | answered | the store's bytes are unchanged by the command (FB-2c) |
| C7 advertise equals serve | answered | the help text names the flag, and the `--json` output is checked against `fc4/term-reading.draft.schema.json` (FB-2c) |
| C8 observability per decision | partial | each line carries its reading and deciding facts; no counter persists until FB-3's measure |
| C9 identity lineage | answered | a claim replaced by a new id reads `superseded`, not orphaned (lives) |
| C10 contract evolution | answered | a declaration with an unknown field is refused by its schema and named, not defaulted (FB-2c) |
| C11 backpressure | n-a | a local read with no caller to push back on |
| C12 consent | n-a | the device's own participant reads the device's own store; nothing crosses |
| C13 graduated authority | partial | decision 10's switch is a scaffold that names its successor, the steward's ruling |
| C14 witnessed residual | answered | a unit that cannot be judged is listed with its reason and counted (FB-2c) |

## What it costs to land

Each of FB-2a, FB-2b and FB-2c is a change to `epr-cli` and pays the eprfs gate once (about 45
minutes on this device, one cargo seat). None selects an Edge build. The published eprfs crates
do not change, so no version moves (`scripts/ci/publish_eprfs.py` does not publish `epr-cli`).
FB-2b also adds one script and one generated file to the orchestrator's suite.

## Not in this slice

The measure that reads a claim's burden (FB-3); a summary leaving the device (FB-4a); the retire
command, compaction and notes (FB-5, FB-6, behind FC-11); the device status line for readings;
any change to the store's record shapes.
