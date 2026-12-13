---
title: "The planning ontology on the valueflow fabric"
id: planning-ontology-on-the-valueflow-fabric
date: 2026-12-13
created: 2026-12-13
tier: architecture
class: protocol-canonical
domain: D9
status: "Living reference — as-implemented distillation; every row's home exists in dev source at 9ac913e9 unless a row says otherwise (`epr flow backlog` is in source, not in the installed epr 0.3.3)"
authors: Matthew Dowell (steward) + Claude Opus 5.5
steward: human:matthew
serves: [agents-arrive-briefed]
pillar coupling: shefa, elohim
realizes: genesis/docs/content/elohim-protocol/economic_coordination/epic.md
informed-by:
  - genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md
  - genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md
  - genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md
  - genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md
  - genesis/docs/content/elohim-protocol/architecture/2026-05-24-records-lifecycle-design.md
  - genesis/docs/content/elohim-protocol/architecture/2026-05-20-wave3-valueflows-hrea-interop-design.md
informs:
  - .claude/skills/station-keeping/SKILL.md
  - .claude/skills/valueflow-authoring/SKILL.md
  - CLAUDE.md (root, "What to work on")
defers:
  - no new record kind is proposed here
  - a habit's red episode read as a VF Process is not landed
  - flow-ledger records do not cross devices
cites:
  - "epr-rea-valueflow-fabric | the fabric whose section 5.1 term table this note replaces; source of the four planes and edges-not-atoms | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "station-is-a-stage-of-its-habits-process-design | defines the stations file, the habit ProcessSpec, plan-line classes and lineage this note summarizes | sha256:869baf205447c984 | path: genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md"
  - "backlog-items-as-intents-design | defines backlog items and rows as Intents with a stable head; source of the Satisfies: design | sha256:68c737f7e657a8ab | path: genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md"
  - "station-seated-in-habit-scope-design | defines the station Intent in habit scope, claim slots, acceptance and mapping rules used here | sha256:39417d7cdf2b0625 | path: genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md"
  - "records-lifecycle-design | defines the EPR record this note's glossary refers to | sha256:cbf6fb8b0df178c7 | path: genesis/docs/content/elohim-protocol/architecture/2026-05-24-records-lifecycle-design.md"
  - "wave3-valueflows-hrea-interop-design | the VF/hREA bridge that the naming-collision table must translate through | sha256:acf7b3bb607fa7bc | path: genesis/docs/content/elohim-protocol/architecture/2026-05-20-wave3-valueflows-hrea-interop-design.md"
  - elohim/epr-rea/src/model.rs
  - elohim/eprfs/epr-cli/src/flow/claim.rs
  - elohim/eprfs/epr-cli/src/flow/fulfill.rs
  - elohim/eprfs/epr-cli/src/flow/note.rs
  - elohim/eprfs/epr-cli/src/flow/acceptance.rs
  - elohim/eprfs/epr-cli/src/flow/stations.rs
  - elohim/eprfs/epr-cli/src/flow/habits.rs
  - elohim/eprfs/epr-cli/src/flow/backlog.rs
  - .claude/skills/station-keeping/SKILL.md
  - .claude/skills/valueflow-authoring/SKILL.md
  - .claude/skills/valueflow-implementer/SKILL.md
  - genesis/manifests/habits.yaml
  - genesis/agentic/.epr-meta/agents-arrive-briefed.habit.md
  - genesis/data/timeline/CONVENTIONS.md
  - .claude/subject-routing.yaml
---

# The planning ontology on the valueflow fabric

This note states how the Elohim Protocol plans work, in the vocabulary of the epr-rea valueflow
fabric and of ValueFlows (VF). It is the rule; the code is its first implementation. Where this
note and the code disagree, the code at the cited path is what runs today, and the disagreement
is a gap to close in one direction or the other.

It is written for three readers: an engineer new to the repository, a contributing agent, and the
steward. It replaces the table in section 5.1 of the fabric design
(`genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md`, called "the
fabric" below), and it proposes no new record kind.

The development pipeline is the first instance of this ontology. The same records are meant to
carry a household's or a commons' planning (section 11).

## 0. Words used below

| Word | Meaning here |
|---|---|
| EPR | Elohim Protocol Record: a content-addressed record of the protocol (`records-lifecycle-design.md`) |
| REA | Resource–Event–Agent accounting, the model ValueFlows extends; `elohim/epr-rea` is its crate |
| CID | content identifier: the hash of a record's bytes, used as its address |
| atom | a single source file that the repository's governance tracks as the one home of one concern. A habit's atom is `<dir>/.epr-meta/<id>.habit.md`: its frontmatter declares the habit, its body is the habit's evidence ledger |
| fold | a value computed by replaying every relevant record in a ledger, first to last; no field stores the result. Planning state (open, claimed, accepted …) is always a fold (`elohim/epr-rea/src/fold.rs`) |
| record, ledger | a record is one JSON line describing one act (an Intent, a Commitment or an event); each carries a `classified_as` list of short strings. The flow ledger is the append-only file of such lines, `.eprfs/status/flows.jsonl` (section 9) |
| slot | one entry in a record's `classified_as` list, usually `name:value`; slot 0 is the record's tag (e.g. `run:verdict`), slot 1 its subject (e.g. `<habit>/<name>`) |
| provider | the agent a record names as doing the act (`tool:…`, `ci:…`, `agent:…`, `human:…`) |
| `PinnedRef` | a reference to a named thing at a fixed version: `{ id, version }` |
| projector | the command `epr flow project`, which reads the repository's files (habit atoms, stations files, plans, backlog files) and appends the planning records they imply to the flow ledger. It is deterministic and idempotent: a record already present is not written twice (`elohim/eprfs/epr-cli/src/flow/project.rs:1-4`). Each part of it stamps its own provider string on what it writes (`tool:decompose`, `tool:backlog`, `tool:habits-register`) |
| a2o | Acceptance-to-Outcome: the Gherkin scenarios under `genesis/a2o/features/` (`genesis/a2o/CLAUDE.md`) |
| brit | the repository's Git-compatible CLI; it signs and stores covenant clauses |

**When the projector runs.** It runs when someone runs `epr flow project`. No hook under
`.claude/hooks/` or `.husky/` was found to run it, so after placing work (section 3, step 2) the
ledger holds the new Intents only once the projector has run. A claim does not wait for it: when
a station's Intent is absent, `epr flow claim` appends that Intent itself, in the same batch as
the commitment (`claim.rs:383-390`). This works because a station's Intent is a pure function of
its address (section 2.3).

> GAP: no source read for this note says whether `epr flow project` is run on a schedule or by
> any check other than a person or agent typing it.

## 1. Four planes

The first three planes are VF's three layers as the fabric names them (its §2.7). The fourth is
not a VF layer: it is a reading of observation-plane `cite` events by their `run:<kind>` tag,
plus the off-ledger records that say who may act.

| Plane | What it holds | Record types (`elohim/epr-rea/src/model.rs`) |
|---|---|---|
| Knowledge | recipes: what a kept behaviour is made of | `ProcessSpec`, `StageSpec`, `EdgeSpec` |
| Plan | wanted work and promises to do it | `Intent`, `Commitment` |
| Observation | what happened | `FlowEvent` (action `produce`, `consume` or `dismiss`); `Process` (a recipe run; the projector writes one per derived document, `project.rs:555-570`) |
| Annotation and governance | judgement, rulings and who may act | `FlowEvent` with action `cite`; actor claims; session envelopes; covenant clauses |

State is a fold, not a stored field. `CommitmentState` has the values Proposed, Active, Fulfilled
and Revoked, but every verb mints Active only, and the code calls Revoked structurally
unreachable (`elohim/eprfs/epr-cli/src/flow/stocks.rs:54-57`). A commitment is discharged when
an event's `fulfills` names it.

The flow ledger is `.eprfs/status/flows.jsonl` in one checkout on one device. See section 9.

## 2. The terms

| Term | VF / REA concept | Home | Written by | Who may write | States |
|---|---|---|---|---|---|
| Habit | a scope resource, plus a recipe (the fabric's `ProcessSpec`) | atom, projected to `genesis/manifests/habits.yaml` | an edit to the atom; `.claude/scripts/habits-project.py` | whoever edits the atom; flips need evidence (root `CLAUDE.md`) | `green`, `red`, `unwired`; at most 2 `active` |
| Habit red episode | `Commitment` (unit `habit-green`), with a `Bound` when the atom declares a budget | flow ledger | projector, provider `tool:habits-register` | no agent verb | discharged by the green flip |
| Station | a stage (`StageSpec`) of the habit's `ProcessSpec`, and its own `Intent` | `<dir>/.epr-meta/<id>.stations.md`; Intent in the ledger | `epr flow station add`, `adopt`; reshaped by `rename`, `split`, `merge`, `retire` | an agent; a catch-up seat stays within its scope | `open`; `claimed`; `fulfilled`; `accepted`; `discharged, unattributed` (one state: fulfilled with no attributed actor). Also the reading `stale: revalidate`, and from the order, `waiting on` |
| Backlog item, row | `Intent` | `genesis/data/timeline/backlog/` | projector, provider `tool:backlog`; read by `epr flow backlog` | anyone editing the backlog file | the station fold, or `unread`; declared `status:` is shown, not folded (`backlog.rs:380-382`) |
| Spec gap (positional) | `Intent` scoped to the document's body CID | plan or spec checkbox, `<slug>#n` | projector, provider `tool:decompose` | anyone editing the document | `gap:open`, `gap:claimed` |
| Claim | `Commitment` (not a VF Claim) | flow ledger | `epr flow claim --on <habit>/<name> [--session <id>] [--brief] [--supersede]` | any caller; see section 3, step 3, for attribution | Active; the newest decides |
| Fulfilment | `FlowEvent`, action `produce`, whose `fulfills` edge is the VF Fulfillment | flow ledger | `epr flow fulfill --on … --report <file> --status DONE\|DONE_WITH_CONCERNS` | on a station, only the session holding the bound actor claim | — |
| Review | `FlowEvent`, action `cite`, tag `run:verdict` | flow ledger | `epr flow note --kind verdict`, `approved` or `changes-requested` | any session; independence decides whether it counts (section 4) | counts or does not count toward acceptance |
| Appointment | `cite` event, tag `run:ruling`, slot `appoint:` | main checkout's ledger | `epr flow note --kind ruling --appoint <actor-claim CID>` | not the appointee itself | — |
| Acceptance | `cite` event, tag `run:verdict`, slot `purpose:acceptance` | main checkout's ledger | `epr flow note --kind verdict --purpose acceptance …` (section 3, step 9) | the appointee, independent of the implementer | `accepted`, `changes-requested`, `revalidation-required`, `contested`, `acceptance-unestablished` |
| Note | `cite` event, tag `run:<kind>`; outside VF | flow ledger | `epr flow note --kind failed-approach\|correction\|observation\|ruling\|verdict` | any session | annotates; does not discharge (`note.rs:12-18`) |
| Mapping | `cite` event, tag `run:ruling`, slot `station:` | main checkout's ledger | `epr flow note --kind ruling --station … --covenant …`; `epr flow reconcile --map <file>` | a session holding a `declaresPurpose` clause (gap G3) | its authority reads `Valid`, `UnmeasuredAfter` or `Refused` |
| Actor claim | a registration, not a flow record | `.eprfs/status/actors.jsonl` | `epr actor claim --as agent:<role>@<model> --session <id>` | the session itself | — |
| Covenant clause | the covenant is nearest a VF Agreement; each clause nearest a steward's Commitment `clauseOf` it | brit covenant refs (`refs/notes/brit/covenant/*`), local | answered by the steward once per session | the steward | revocable by `revokesClause` |
| Habit spend | `FlowEvent`, action `consume`, of time, scoped to a habit | flow ledger | `epr flow habit spend` | any session | — |

Sources for the rows: `elohim/eprfs/epr-cli/src/flow/{habits,stations,stations_file,station_files,backlog,claim,fulfill,note,acceptance,mapping}.rs`,
`elohim/epr-rea/src/actor.rs`, `elohim/eprfs/epr-cli/src/covenant.rs`. Two different files
are cited below: `stations_file.rs` parses one habit's stations file, and `station_files.rs`
classifies plan lines against the declaring files. `epr flow retract` writes a
`run:retraction`, which withdraws a cite-seal slot and is not typed through `--kind`
(`note.rs:196-205`).

> GAP: no source read for this note says who may create a habit. Creating one is an edit to an
> atom, which no verb guards.

### 2.1 Two atoms spelled `habit:<id>`

A reader will meet `habit:<id>` in two places, and they are different atoms.

- The **scope**: `PinnedRef { id: "habit:<id>", version: 1 }`. Its version stays 1, so the CID is
  stable across every edit of the atom (`habits.rs:68-73`). Every station Intent, and every claim
  on a station, has this as `in_scope_of` (`stations.rs:446`).
- The **recipe**: `ProcessSpec { id: "habit:<id>", version: N }`, shown as `habit:<id>@N`. N is
  the `version` field of the stations file. The projector appends one `Spec` record per committed
  revision that parses (`stations_file.rs:1427-1502`; `project.rs:1046-1061`).

A claim on a station pins the recipe it was made against in a `spec:<CID>` slot
(`claim.rs:285-290`). That slot is the only join between a station's Intent and its stage; no
field of the Intent names the Spec. A habit with no stations file has a scope and no recipe.

### 2.2 What the recipe is made of

The `ProcessSpec` is derived from the stations file alone, not from the habit atom
(`stations_file.rs:1435-1491`). Each stage carries an artifact kind, a tag saying what sort of
evidence the stage produces: the reserved `red` and `green` stages have `habit-status`, and each
live station has `station-evidence`. The edges are: `red → S` for a station with no `After:`;
`P → S` for each `After: P`; `S → green` for each station no other names in `After:`; and
`red → green` when there are no stations. A validator is a named check that must pass for the
edge to be crossed. The validators on an edge into a station are its `Checks:` ids
(`concern:<tag>` or `gate:<project>`); the validator on an edge into `green` is `habit:<id>`,
which stands for the atom's `checks:`.

### 2.3 What a station Intent is

`Intent { action: produce, classified_as: ["station", "<habit>/<name>"], quantity: none,
in_scope_of: habit scope, raised_by: "tool:decompose" }` (`stations.rs:439-450`). The chain is:
`epr flow station add` (or `adopt`) edits the stations file; the projector, or a later claim,
then writes this Intent to the ledger; `tool:decompose` is the provider string stamped on it in
both cases, not a separate program a person runs (`stations.rs:46-53`). Nothing else
enters its bytes, so rewording, moving or reordering a station leaves its CID unchanged. Its
address `<habit>/<name>` is fixed for that name; a rename makes a new address and records `Was:`.

A station's **wording** is a short hash (a content fingerprint) computed over its declaring
paragraph, `Checks:` and `Verify:` (`gaps.rs:530-534`). A claim seals it in a `wording:` slot.
When the current wording differs, the station reads `stale: revalidate`, and a clearing ruling
(`epr flow note --kind ruling --wording <digest>`) clears it (`stations.rs:406-432`;
`reconciliation.rs:321-354`).

### 2.4 Plan lines

A plan names stations; their state comes from the ledger, not from the plan. The code reads a
named line under a habit that has a stations file as one of five classes
(`station_files.rs:157-168`):

| Class | Meaning | Claimable |
|---|---|---|
| Reference | names a live station; a tick on it is a rendering written by `epr flow fulfill` | yes, through the station |
| Proposal | names a station no revision of the file has declared; context prints the command that declares it | no |
| Unreadable | the habit's stations file does not parse | no |
| RefersRetired | names a retired station | no |
| RefersRemoved | names a station removed in an earlier revision | no |

Outside those five: a **plan-declared** station (a named line for a habit that has no stations
file, the first-slice grammar; `stations.rs:79-82`), an **unplaced** line (a named checkbox whose
habit does not resolve to exactly one), a **collision** (one name declared twice under one habit,
so neither is minted), and the unnamed **positional** item `<slug>#n`. The station design calls
an unnamed checkbox a *draft*; the code has no class by that name.

An unnamed checkbox still makes a record: the projector mints a positional `gap:open` Intent for
it, scoped to the document's body CID (`project.rs:1072-1122`). That scope moves on every edit,
and `<slug>#n` cannot tell lines apart after an insertion (`mapping.rs:5-7`). Only prose outside
checkbox lines stays record-free.

## 3. The lifecycle, end to end

One piece of work, from a plan to a kept habit. Each step names its verb and who may take it.

1. **Plan.** A human or a harness writes a plan. A harness plan (the file an agent harness
   writes in its planning mode) is a draft and carries no authority until each item is placed.
2. **Place.** Each item goes to exactly one home: a reference to an existing station; a new
   station (`epr flow station add`, committed, then a reference line in the plan); a backlog
   row; a gap in the owning spec; an observation note (`epr flow note --kind observation`); or it
   stays prose with no record. Placement claims nothing and fulfils nothing.
3. **Claim.** `epr flow claim --on <habit>/<name> --session <id> --brief <path>`. The session is
   checked only when one is given: `session_envelope::live_guard` refuses a session the caller
   does not own (`session_envelope.rs:567-581`). A session with a registered actor claim puts an
   `actor-claim:` pin on the commitment; `--as`, or a session with no claim, leaves it unpinned
   (`note.rs:1676-1685`), and step 6 then refuses until a binding ruling (`--bind-actor`)
   supplies one. The verb refuses when the station's own stations file differs from HEAD,
   because the claim must pin the spec of a committed revision (`claim.rs:435-448`), and refuses
   a second standing commitment unless `--supersede` is given. The Commitment is minted Active,
   with `valid_from` = the HEAD commit date, `satisfies` = the station Intent, `in_scope_of`
   copied from the Intent, and slots `wording:`, `declared-in:`, `spec:`, `session:` and
   `actor-claim:` as they apply (`claim.rs:266-325`). Its tag is `gap:claimed` (`claim.rs:50`).
4. **Produce.** The implementer does the work.
5. **Check.** The implementer runs the gate for the tree it touched (`just gate <project>`) and
   puts the evidence, with each `EXIT=`, in its report
   (`.claude/skills/valueflow-implementer/SKILL.md`). This is its own evidence, not a review.
6. **Fulfil.** `epr flow fulfill --on <habit>/<name> --report <file> --status DONE` (or
   `DONE_WITH_CONCERNS`). The event's resource is the report file's body CID. On a station only
   the session holding the commitment's bound actor claim may fulfil, and only the newest
   commitment (`fulfill.rs:585-626`, `:740-790`). The statuses `NEEDS_CONTEXT`, `BLOCKED` and
   `HOLD` are not fulfilment outcomes: the verb refuses them and points to an observation note.
7. **Review.** Another actor, in another session, files one verdict:
   `epr flow note --on <habit>/<name> --kind verdict` with `approved` or `changes-requested`. On
   a station, a verdict given by address resolves only to the newest fulfilled, unaccepted
   commitment (`note.rs:2063-2072`), and a verdict on the station Intent's CID is refused with
   the commitment to use instead (`note.rs:2024-2047`). A verdict given by exact commitment CID
   is admitted on any known commitment (`note.rs:2049-2051`); the code does not otherwise order
   review after fulfilment.
8. **Appoint.** A ruling names who may accept: `epr flow note --kind ruling --appoint <claim>`,
   in the main checkout only (`note.rs:1069-1092`; `acceptance.rs:87-90`).
9. **Accept.** The appointee files `epr flow note --kind verdict --verdict approved --purpose
   acceptance` with `--appointment`, `--fulfillment`, `--review` and `--report`. There is no
   `epr flow accept` verb. Admission and every later read replay the same checks
   (`acceptance.rs:641-779`).
10. **Ratchet.** Append one evidence line to the habit atom
    (`<dir>/.epr-meta/<id>.habit.md`), then run `.claude/scripts/habits-project.py`.
11. **Flip.** When the habit's `checks:` pass, the atom's status moves `red → green` with the
    evidence cited. The projector records the event that fulfils the red-episode commitment
    (`habits.rs:9-16`). Flips require evidence, not intention (root `CLAUDE.md`).

The skill `valueflow-authoring` describes itself as "claim, produce, verify, fulfil, accept, rule
and ratchet", but its own Method puts Fulfil (the skill's step 4) before Verify (the skill's step
5), and Verify there is the review alone ("On a station the review follows the fulfil"). This note follows the Method.

A PostToolUse observer also writes claims and fulfilments when a `task-*-brief.md` or
`task-*-report.md` is written, so a seat's own verb is often a no-op
(`.claude/skills/valueflow-authoring/SKILL.md`). An observer-minted claim lacks an actor pin
until a binding ruling supplies one; without it a fulfilment reads `discharged, unattributed` and
cannot be accepted.

## 4. Independence

- **Review, on a station.** Acceptance does not count a review from the bound claim, the same
  identity or the same session; the reading is then `self-review` or `reviewer independence
  unmeasured` (`acceptance.rs:709-760`). For a commitment on no station this check does not run
  (`acceptance.rs:721`). `epr flow note --kind verdict` refuses no reviewer at write time; a
  self-review is written and does not count.
- **Acceptance.** The acceptor must be independent of the attributed implementer: a different
  claim, a different identity, not the provider (`acceptance.rs:362-381`).
- **Appointment.** The acceptor cannot appoint itself (`acceptance.rs:622-640`).
- **Fulfilment, on a station.** Only the bound claimant fulfils (`fulfill.rs:740-790`), and
  acceptance examines only that claimant's fulfilment.
- **Clearing stale wording.** For an accepted commitment, a clearing ruling from the session
  that reworded the station is refused, and so is one where that seat cannot be established
  (`note.rs:1752-1800`).
- **Tools.** For a station, a tool raises the Intent and mints no commitment or fulfilment
  (`stations.rs:46-47`, design rule D7); the observer above is the exception there, limited by
  the binding rule. Elsewhere tools do mint both: positional claims for ticked boxes
  (`tool:decompose-claim`, `project.rs:1124-1142`), red episodes and their flips
  (`tool:habits-register`, `habits.rs:55`), and a2o green runs (`ci:dataplane`, `fulfill.rs:68`).

> GAP: no check says who may record an appointment. The designs say acceptance is the steward's
> (2026-12-10 spec §12, and 2026-12-08 spec "the steward accepts or does not"); the code checks
> only independence from the implementer. In practice acceptance is delegated to an appointee.

## 5. Loose

A record or decision is loose when it claims state or authority from outside the homes in
section 2. A proposal, or prose that claims nothing, is not loose; it is not yet work. An
unnamed checkbox has a positional record (section 2.4) and is loose only once it carries a claim
or a fulfilment.

| Loose thing | Why it is loose | The one move that brings it in |
|---|---|---|
| A ticked box with no fulfilment | a tick is a rendering, not a record | `epr flow fulfill` on the station's newest commitment (which writes the tick), or untick it |
| A plan line no stations file declares | it names work nothing can claim as a station | `epr flow station add` (or `adopt`), committed; the line becomes a reference |
| A positional `<slug>#n` record carrying claims or fulfilments | its scope moves with every edit of the document | a mapping ruling onto the station that continues it; it joins as reconstructed history, without standing |
| A decision held only in prose or private memory | no reader can find or check it | `epr flow note --kind ruling` on the subject; a lasting lesson graduates to an `.epr-meta` rule, a habit, a skill, a check or a story |
| A harness plan file | it is the harness's draft | placement (section 3, step 2), item by item |

A mapping moves no fulfilment or approval from one commitment to another and raises no
record's standing; it is checked again on every read (2026-12-08 spec §7.2;
`mapping.rs:1-15`).

## 6. Naming collisions with ValueFlows

Our words stay; each is glossed once against VF. VF definitions below are from the ValueFlows
specification and vf-graphql as the author knows them, not from this repository, and were not
re-fetched for this note.

| Our word | What it is here | The VF meaning it is not |
|---|---|---|
| claim (`epr flow claim`) | a VF Commitment | VF Claim: a reciprocal obligation an event creates, discharged by a Settlement |
| habit's `ProcessSpec` | the VF recipe for keeping the habit: its stations are RecipeProcesses, ordered by `After:` rather than by RecipeFlows | a single VF ProcessSpecification (but see G7) |
| station | a stage of that recipe (a RecipeProcess), plus its own Intent; no Process instance is recorded for it | VF Process (a run); also VF `stage`, a property of a resource or flow naming the ProcessSpecification of the last process it went through |
| fulfilment | the EconomicEvent (action produce); its `fulfills` edge is the VF Fulfillment | the VF Fulfillment itself, which is the link |
| plan | a plan document holding reference lines | a VF Plan; "Plan plane" means VF's planning layer |
| proposal (plan-line class) | a named line not yet declared | a VF Proposal, which publishes intents to counterparties |
| acceptance | a governance verdict by an appointee | the VF action `accept` (paired with `modify` for repair or service), or an Appreciation |
| verdict outcome | `approved` or `changes-requested` on a `cite` note | VF `state` (pass or fail of a resource after a test or review process) is the nearest VF reading; the schema's `affirm`/`dismiss` review verbs are not used for it |
| state (of a station or commitment) | a fold over the ledger | VF `state` above; a VF Commitment carries only `finished` |
| observation (note kind) | a fact or measure beside the work | VF's Observation layer (EconomicEvent, EconomicResource, Process) |
| cite (every note) | a judgement that names its subject (a path's body CID or a commitment's CID, which by fabric §2.2 is a resource), outside any process | VF `cite`: an input to a Process that references a knowledge resource without using it up (`note.rs:1306-1308`: "A note belongs to no recipe run") |
| clause (covenant) | a steward's recorded promise or variance | VF `clauseOf`, which makes a Commitment part of an Agreement |
| `in_scope_of` | VF `inScopeOf`, made single-valued and hashed into the record (`model.rs:85`) | vf-graphql's AccountingScope, which types the scope as an agent; a habit or document CID would not export to it as-is |
| `ResourceSpec.classified_as` (Intent, Commitment) | VF `resourceClassifiedAs`, used as positional slots (`session:`, `supersedes:` …) | VF taxonomy terms; exported as-is it would leak session ids |
| `FlowEvent.classified_as` | the kind of observation (`run:verdict`, `cost:<meter>` …; `model.rs:397-411`) | no VF counterpart: VF events classify only their resource |

Within the repository the same words carry other meanings too. "Claim" also names
`epr actor claim`, `berth claim` (a lease), epr-rea's `ExternalClaim`, the `claim:` evidence-kind
slot on habit spend events (`habits.rs:60-65`), the app's VF-style `Claim` type
(`app/elohim-app/src/app/elohim/models/rea-bridge.model.ts:1045`), and the declared-limit
"claim" of a `Bound`'s `LimitSource` (`model.rs:162`). "Intent" also names the dev-landing
queue's intents (`epr flow intend`, tag `dev-landing:intent`). "Appreciation" also names
lamad's recognition-flow type, which carries a quantity and a recipient (`rea-bridge.model.ts:1010`).
The DNA's `REA_ACTIONS` has an `accept` described as "Accept a transfer or commitment (claim
presence)", which is neither VF's nor ours
(`elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs`).

### 6.1 Deliberate departures

- **Edges, not atoms.** `satisfies` and `fulfills` live inside the hashed bytes of a commitment
  or event (fabric §2.3), not as separate Satisfaction and Fulfillment records. A fulfilment is
  therefore whole: there is no partial quantity.
- **No process on planning events.** Produce, cite and consume events here name no Process
  (`process: None`; `fulfill.rs:685`, `note.rs:1308`), where VF ties produce and cite to one. A
  Commitment has no `process` field at all (`model.rs:352-372`).
- **A resource is not an entity.** Any CID (a report body, a plan body) is a resource; its state
  is a fold (fabric §2.2).
- **Scope is a container.** `in_scope_of` names an EPR, and scopes nest as a derived forest
  (`elohim/epr-rea/src/scope.rs`).
- **Intents name no party.** A VF Intent names a provider or a receiver; ours carry only
  `raised_by` (a tool, for stations; `model.rs:79-89`). The parties first appear on the
  Commitment: the actor as provider, the repository agent as receiver (`claim.rs:307-310`).
- **Commitments are one-sided.** The receiver does not consent, and no flow-ledger commitment is
  `clauseOf` the session covenant, the nearest Agreement.
- **Supersede appends.** A new commitment names the old one; nothing is updated in place.
- **Precedence edges.** `After:` orders stages directly. VF orders recipe processes through
  resource flows.
- **Time as a stock.** Habit spend is a `consume` of a synthetic time resource, so it folds as a
  stock against payback (`habits.rs:18-19`, `:1386-1400`). VF would record spent time as `work`
  with an `effortQuantity`; `ReaVerb::Work` exists (`elohim/epr/src/witness.rs:315-324`) and is
  not used here.
- **Governance notes.** Rulings (VSM, the Viable System Model: System 3 and 5) and verdicts
  (System 3*) are control and audit records; corrections are the algedonic (pain) channel;
  observations and failed approaches are annotations (`note.rs:181-206`). All are `cite` events.
- **`dismiss` as a marker.** `dismiss` is not a VF action; it is the protocol's epistemic review
  verb (`elohim/sdk/schemas/v1/enums/rea-action.schema.json`). The a2o arm reuses it: a red run
  against an already-discharged scenario commitment appends a `dismiss` regression marker with
  empty `fulfills`; a red run against an undischarged one is skipped and counted
  (`fulfill.rs:363-383`).

VF Claim and Settlement have no planning counterpart. Work supplied in kind is still accounted
as a commitment and its fulfilling event; settlement in any token is a governance act at the
network boundary. A VF Appreciation is something given in loose return for an event; the planned
appreciation rung of "done" (section 7) is testimony, a note, and not an Appreciation.

## 7. Built, and designed but not built

| Item | Status | Evidence |
|---|---|---|
| Stations file, format version 1 | built | `stations_file.rs:34` (`FORMAT_VERSION = 1`) |
| `epr flow station add, adopt, check, rename, split, merge, retire` | built | `station_verbs.rs`; `station_lineage.rs:690`, `:954`, `:1009`, `:1116` |
| claim, fulfil (both arms), note, retract | built | `claim.rs`, `fulfill.rs`, `note.rs` |
| appointment, acceptance, binding ruling, clearing ruling | built | `acceptance.rs`; `note.rs:1752-1800` |
| mapping (`note --station`, `reconcile --map`) | built | `mapping.rs`; `covenant/mapping.rs` |
| Backlog Intents and `epr flow backlog` | built in source; absent from the installed epr 0.3.3. The design document itself is still marked `status: proposed`; that is the spec's own field, not a planning state | `flow/backlog.rs`; `flow/mod.rs:345`; 2026-12-12 spec frontmatter |
| `Satisfies:` (station → backlog row in the claim's `satisfies`) | designed, not built; needs stations format 2 | 2026-12-12 spec §4; station-keeping "Backlog" |
| Station records crossing between devices | designed (Draft revision 5), not on dev; station state is this device's ledger | `.worktrees/stations-cross/genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md`; `stations.rs:543-545` (`LEDGER_SCOPE`) |
| Plan-mode placement (`epr flow place`, a station-keeping §Placing) | proposed; no `place` subcommand in `flow/mod.rs`; the skill has no such section | `genesis/local-dev/station-catch-up/skills-agents-and-plan-capture.md` (main checkout, untracked) |
| A mapping following station lineage | not built: a mapping whose station was later renamed is shown, not followed | `mapping.rs:73-83` |
| A red episode read as a VF Process of the habit's spec | deferred | 2026-12-10 spec §6 |
| A station's state decided from a check's recorded result | deferred | 2026-12-10 spec §6 |
| Commitments naming their process stage (VF `inputOf`/`outputOf`) | open | 2026-12-12 spec, open items |
| Appreciation rung of "done" | planned under habit `agents-arrive-briefed`; nothing records it | root `CLAUDE.md`, "Done is a rung" |

## 8. The four artifacts of the root CLAUDE.md

The root `CLAUDE.md` names four artifacts that define work and done. Each is a part of this
ontology.

| Artifact | Its place in the ontology |
|---|---|
| The habit register | the habit scopes and atoms; `genesis/manifests/habits.yaml` is their projection. A red habit has an open red-episode commitment; "move the top red toward green" is work on its stations. |
| The `@concern:` tag | the join from a habit's `checks:` (and a station's `Checks: concern:<tag>`) to an a2o scenario. It is a validator on a recipe edge. A green a2o run is recorded by the CI arm of `epr flow fulfill <report.json>` (provider `ci:dataplane`, unit `green-run`). |
| The `gate` for the tree you touched | `Checks: gate:<project>` on a station's incoming edge, and the implementer's check (section 3, step 5). |
| The one-line habit delta | the ratchet (step 10). The status flip it may support is the event that fulfils the red-episode commitment. |

> GAP: the "Done is a rung" table in the root `CLAUDE.md` has a row "Habit station | its
> `checks:` | a status flip, on evidence only". A station's checks are its `Checks:`; `checks:`
> belongs to the habit atom; and a station is accepted by an appointed acceptance, not by a
> status flip. The row describes the habit, not a station. How a station's evidence maps to a
> rung of the code row is not stated anywhere read for this note.

## 9. Where records live, and how far they reach

- The flow ledger is per checkout and per device. A note written in a worktree is not seen from
  the main checkout; pass `--root <main checkout>`. No flow note crosses devices; a `berth say`
  note does (root `CLAUDE.md`, "When you are corrected").
- Appointments and acceptances are recorded only in the main checkout's ledger
  (`note.rs:1069-1092`), and so are mappings (`mapping.rs:433-441`).
- Station lineage (`Was:` paragraphs and the `## Retired` list) lives in the stations file and
  its git history, not in the ledger. A rename *continues* the old station and carries its
  state; a split, merge or carve *descends from* it and shows its records as history only
  (`station_history.rs:512-521`; `stations.rs:360-403`).
- Actor claims are recorded unsigned in `.eprfs/status/actors.jsonl`. An agent's claim carries no
  authority by itself (`covenant/mapping.rs:4-8`).
- Covenant clauses bound mappings (a `declaresPurpose` whose write-set holds the ledger exactly)
  and rule variances (`variesRule`, through `epr covenant check`). `claim`, `fulfill` and `note`
  check session ownership when a session is given, and attribution; they consult no clause.

## 10. Habit and station: what the reader keeps apart

- A habit is a promise kept over time (status, `checks:`, `retire-when:`). Its recipe is how the
  work toward keeping it is laid out. VF has no slot for the first.
- A station is a stage (`StageSpec`) of the recipe on the Knowledge plane, and an Intent on the
  Plan plane. Claims satisfy the Intent; the stage is reached only through the `spec:` pin.
- The newest commitment on a station decides its state; older ones are history
  (`reconciliation.rs:738-756`).
- Backlog rows use the same state-computing fold as stations (`reconciliation::station_state`,
  called at `backlog.rs:463`), so the station states apply to them. A row is retired by a ruling that cites its landing commit (2026-12-12 spec); the
  declared `status:` text is shown and not folded.

## 11. The same rows outside the development pipeline

This ontology is protocol-canonical only if its rows hold without the pipeline's words. The
intent is that a household's or a commons' habits, steps, needs, promises, accounts and
decisions take the same record kinds: a member's promise to do one step is a claim, another
member's check is a review, and the group's appointee accepts.

> GAP: no household or commons instance of these records exists, and no tool or actor for one is
> named in any source read for this note. Until one exists, this section states the design's
> intent, not evidence.

## 12. Open gaps

> GAP G1: the comment at `claim.rs:56-62` says `in_scope_of` "stays the plan document on
> purpose". For a station claim it is the habit scope (`stations.rs:446`); the comment predates
> stations.

> GAP G2: fabric §5.1 already marks the older table above it as historical, but still carries its
> own term table. When this note lands, 5.1 should point here instead.

> GAP G3: who signs a mapping is stated four ways. 2026-12-08 §7.2: the session holding a
> `declaresPurpose` clause whose write-set covers the plan and lists the ledger exactly. 2026-12-10
> §7: a ruling under a clause of the steward's covenant. station-keeping ("Backlog" and "Catch
> up"): the steward's ruling under a clause covering the stations file; drafters do not sign.
> `epr flow note --help`: the clause covers the plan and lists the ledger. The code
> (`covenant/mapping.rs:177-210`) is the one that runs. A steward ruling on the signer is reported
> in session traffic but not on a tracked surface.

> GAP G4: closing a backlog row is stated two ways: write the outcome in the row (station-keeping,
> "Backlog") or a ruling note citing the landing commit (2026-12-12 spec). No outcome record kind
> exists beyond the fold.

> GAP G5: `Was:` is outside the hashed `StageSpec`, so stage lineage is not inside hashed bytes as
> fabric §2.3 asks (2026-12-10 spec §7 states the gap). The steward ruled to keep it in the
> stations file (2026-12-10 spec §17, decision 5).

> GAP G6: the stages of the recipe in `.claude/epr-meta/recipes.yaml` run `… plan, intent,
> scenario, validation`, with edges `spec → plan → intent` and `spec → scenario → validation`.
> Its intent stage is the positional one, and no edge leaves validation; the edge from validation
> to the backlog is named and not built (2026-12-12 spec).

> GAP G7: `model.rs:61` glosses `ProcessSpec` as "VF ProcessSpecification / recipe". This note
> reads the habit's `ProcessSpec` as the recipe, and each `StageSpec` as the nearer VF
> ProcessSpecification (the kind of step a station is). No record names that kind separately.

## 13. Reading order

1. This note.
2. `.claude/skills/station-keeping/SKILL.md`: declaring and reshaping stations, plan lines,
   backlog, catch-up.
3. `.claude/skills/valueflow-authoring/SKILL.md`: the verbs, one per act;
   `.claude/skills/valueflow-implementer/SKILL.md` and `valueflow-reviewer/SKILL.md` for the two
   seats.
4. `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`
   and `2026-12-08-station-seated-in-habit-scope-design.md`: why stations are shaped this way.
5. `genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md`: the fabric.
6. `epr flow context <path>`: what the ledger says now, for the path in front of you.
