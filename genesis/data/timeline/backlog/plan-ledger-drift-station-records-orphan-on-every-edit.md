---
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A plan's stations lose their ledger records on every edit, and a ticked box can never be accepted"
created: 2026-12-08
domain: process-meta (valueflow)
source: valueflow baseline reconciliation, Shem session ebb99316 (claude-opus-5-5), 2026-12-08
severity: high
status: open
relatedNodeIds:
  - "genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "genesis/data/timeline/backlog/che-browser-plans-ledger-stale.md"
---

The steward, 2026-12-08, verbatim: "however we solve this.. we need to avoid this kind of drift
from session -> plan, so this disconnect from our objectives doesn't just reappear again."

## What was measured

On 2026-12-08 the two CI/CD plans read as follows (`epr flow context <plan> --json`, main checkout):

| plan | plan text | ledger before | ledger after reconciling |
|---|---|---|---|
| unattended gate carry | 9 of 11 ticked | **0 items** (12 orphaned historical records) | 11 items · 9 claimed · 9 fulfilled · 0 reviewed · 0 accepted |
| native dev tooling (parent) | 8 of 33 ticked | 33 items · 8 claimed · 0 fulfilled | 33 · 8 · 8 fulfilled · 0 reviewed · 0 accepted |

The reconciling seat re-ran `epr flow project` and recorded one fulfilment per ticked station,
attributed to `agent:reconciler@claude-opus-5-5`, with a report under
`genesis/local-dev/valueflow-baseline-2026-12-08/` naming who did the work. Nothing was reviewed or
accepted, because of cause 2.

This is the second time this drift has been filed (`che-browser-plans-ledger-stale.md`, 2026-06-10).

## Causes, each read from the code or the sidecar

1. **A station is scoped to the whole document's body CID.** `mint_station` in
   `elohim/eprfs/epr-cli/src/flow/project.rs` sets `in_scope_of` to `body_cid_of_file(plan)`. Any
   byte change to the plan gives every station a new intent, and claims, fulfilments, reviews and
   rulings stay on the old one. The carry plan is also its own 1,600-line journal, so every
   journal append orphaned every record. **Editing a plan today undoes its baseline**, including
   the one recorded on 2026-12-08.
2. **A ticked box mints a claim that can never be accepted.** The projector mints the commitment
   with provider `tool:decompose-claim`. Acceptance requires the implementer to be a registered
   actor claim, by direct pin or by `--bind-actor`, whose identity equals that provider
   (`flow/acceptance.rs`, `implementer_attribution` and `validate_binding`). `epr actor claim`
   registers only `agent:<role>@<model>` or `human:<handle>`. So acceptance is unreachable by
   construction, and "ticked" corresponds to no ledger state that can close.
3. **Records live in one checkout's sidecar.** X1's commitment and approving review
   (`bafyreicasnhi…`) exist only in `.worktrees/integrate-grant-channel-1202/.eprfs/status/flows.jsonl`.
   A worktree session that does not pass `--root <main checkout>` writes where nothing reads.
4. **Nothing re-projects after a plan lands.** `epr flow project` is repo-wide and took about 10
   minutes on Shem. No hook runs it, so a changed plan is not projected until someone does.
5. **Sessions record progress as prose and ticks, not as verbs.** The plan's "station verdicts"
   tables carry the reviews and the orchestrator's ticks. The ledger received 20 review verdicts
   on 2026-12-03 and none after.

## The fix, cheapest first

- **F-a. Plans hold stations, journals hold the journal.** A plan file keeps its checklist, each
  station's Verify and its rulings. Dated sections go to the sprint's `journal.md`. An `.epr-meta`
  rule on `genesis/docs/superpowers/plans/` warns when a plan gains a dated `## … 2026-` section.
  This cuts the rate of orphaning; it does not stop it.
- **F-b (the cure for cause 1). Scope a station to itself, not to the document.** Mint each
  station's intent under the CID of its own normalized line (id and title). Then a journal edit,
  or an edit to another station, leaves its records in place. If its own wording changes, its
  records carry forward through one explicit `epr flow` reconcile, never by name matching.
  Verify: append a paragraph to a plan, re-project, and `epr flow context` shows the same
  claims, fulfilments and reviews.
- **F-c (the cure for cause 2). A tick is projected from the ledger, never typed.** A box is shown
  checked when its station has a fulfilment by a registered actor. A typed tick with no
  fulfilment fails a docs check that names the station and the verb that would record it
  (`epr flow fulfill --on …`). The projector stops minting `tool:decompose-claim` commitments;
  real claims come from `epr flow claim --session`.
- **F-d (cause 3).** `epr flow` writes resolve to the main checkout's store from a linked
  worktree, through git's common dir, as the berth store already does.
- **F-e (cause 4).** After a landing that changes a plan, project only that plan: a per-document
  `epr flow project --doc <path>`, run by the landing's settle step.
- **F-f (cause 5).** The habit's one-line delta and the plan's "what is owed" lists are read from
  the ledger (`epr flow ledger`), as CLAUDE.md already intends ("the ruling note is the record;
  prose is a projection").

Order: F-b and F-c first, as one eprfs change (they touch `project.rs`, `gaps.rs` and the
acceptance reader, and need an eprfs version bump). F-a is a docs change that can land now. Until
F-b lands, **do not edit either CI/CD plan without re-projecting and moving its records**.
Otherwise the 2026-12-08 baseline is orphaned again.

## Later reading, 2026-12-08: four findings to read before F-b

Added by Shem session 0e8227cb (claude-fable-5-2) from a second read of the same code and ledger.
These are measured facts. The proposals that follow from them are in
`genesis/research/beads-agent-issue-graph-cross-pollination-2026-12-08.md` (takes T1 to T8) and
are not ruled; the fixes above are unchanged.

- **Cause 1 has two siblings that F-b as written leaves in place.** A station's intent also hashes
  its own state: its first slot is `gap:open` or `gap:claimed` (`flow/project.rs:1008`), so
  ticking a box mints a different intent, and `flow/claim.rs:330` resolves a gap id to "the LAST
  one in sidecar append order". And the id is positional, `<slug>#<n>` (`flow/gaps.rs:179`), so a
  station inserted above renumbers every one below. F-b's Verify (append a paragraph) passes while
  both still orphan records. It needs two more cases: tick a box, and insert a station above.
- **The author's stable name is ignored.** The carry plan's stations are `X1`, `X2b`, `F3b`; the
  ledger calls them `#1` to `#11`.
- **Station records do not cross devices.** `berth.channel.crosses` in
  `genesis/agentic/pool-policy.json` is default-deny and names berth events, gate verdicts,
  landing records and artifact custody. No commitment, fulfilment, review or acceptance on a
  station is on it. Cause 3 is the same fact inside one device. The 2026-12-08 baseline exists on
  Shem's main checkout only.
- **The station intent was classed reconstructable.** The fabric design's gate output is "Intent:
  floor C (reconstructable from gap-items)"
  (`genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md:215`), and
  acceptance, a class A record, now depends on it. F-b's design should re-run that gate.

Scale, main checkout, the same day: 1,495 commitments minted by `tool:decompose-claim` against 55
made by a named actor, across 8,783 station ids in 561 documents.

Added later the same day, from the note's second and third readings, two more to read before F-b:

- **The steward's leaning on the container (not a ruling):** a station is keyed to the `.epr-meta`
  scope of the habit it serves, not to the plan document. A plan already declares `serves:` and a
  claim already takes `--serves`; no habit atom declares its stations yet.
- **A reworded station should read stale, not orphan.** The design gate's rule for a
  content-derived address is that the version in force is "a declared dependency, never resolved
  by recency", which `flow/claim.rs:330` does not follow. The cite convention already has the
  shape: a name, a fingerprint of the wording, and a `STALE` verdict to re-verify.

## Ruled 2026-12-08: the seat of a station, and the slice to take now

**The ruling.** Matthew, as steward, on 2026-12-08: "I agree the epr-meta scope is the seat of the
station." A station is keyed to the `.epr-meta` scope of the habit it serves and not to the plan
document. Earlier the same day he said station records "should all cross between devices... they
are a part of MY dev context, unless there was some intentional compartmentalizing". He asked for
the takes to go to the backlog and for one slice to be planned and implemented now. The slice below
was chosen by Shem session 0e8227cb (claude-fable-5-2) at his request. It is a proposal for the
planning session to design and have reviewed, and it replaces "F-b and F-c first" as the order.

**What done looks like.** Edit a plan in any way (append a journal section, reword another
station, insert a station above, tick a box, move the file) and `epr flow context` on it shows
the same claims, fulfilments, reviews and acceptances as before. A record written in a worktree
is read from the main checkout. Nothing a tool wrote stands as a commitment nobody can accept.

**In the slice, in build order.** One eprfs version bump.

1. **Identity (refines F-b).** A station's hashed bytes hold the scope of the habit it serves and
   its own declared name, and nothing else: no document bytes, no `gap:<state>`
   (`flow/project.rs:1008`), no position (`flow/gaps.rs:179`). The scope is minted from the
   habit's declared id, the way `scope_of` mints one from a repository's declared name
   (`flow/repository.rs:60`). The plan stays where a station is written; the habit is where it
   lives. Verify, beyond F-b's own case: tick a box and the intent CID is unchanged; insert a
   station above and every CID below is unchanged; move the plan to `held/` and back and every
   CID is unchanged.
2. **Only a named line is a station.** A checkbox with no declared name is not minted. A plan
   that serves more than one habit (the carry plan serves two) has each station name its habit;
   a line that cannot be placed under exactly one habit is reported by name and not minted.
3. **State leaves the intent (F-c).** The box is shown checked when the station has a fulfilment
   by a registered actor. The projector stops minting `tool:decompose-claim` commitments. A typed
   tick with no fulfilment fails a docs check that names the station and the verb. The rendered
   state is also written to a generated file in git, so a reader with a clone and no device sees
   it, as `genesis/manifests/habits.yaml` works for habits.
4. **A reworded station reads stale.** A commitment records the fingerprint of the wording it was
   made against, as a cite does. When the wording changes, the commitment reads stale and asks
   for a re-verify; it never orphans. The version in force is declared and never taken from
   append order, which replaces `flow/claim.rs:330`.
5. **One store per repository (F-d).** `epr flow` writes from a linked worktree resolve to the
   main checkout's store through git's common dir. A stray worktree store is refused by name and
   not silently read.
6. **Projection at the write (F-e).** A landing that changes a plan projects that plan only.
7. **Carrying the old records forward.** One appended mapping record per old intent CID to its
   station, signed by the seat that runs it and typed as made after the fact. The preserved
   worktree stores are appended first; their records are checked against their CIDs on read. The
   17 `tool:decompose-claim` commitments stay as evidence of a tick and are not converted. The
   17 reconciler fulfilments stay and say they were reconstructed.
8. **Station records cross between the steward's devices.** Intents, claims, fulfilments and
   verdicts or acceptances for stations join the crossing list (`CROSSING_INTENT_MEASURES` in
   `epr-cli/src/peer.rs`, and `berth.channel.crosses` in `genesis/agentic/pool-policy.json`). A
   record that arrives is the sending device's record and not an acceptance here. This is last
   in the order and is the one step to move to its own bump if the plan cannot show it on two
   devices; say so in the plan if it is cut.

**For the design to settle, not ruled here.**
- Where a habit's stations are declared in the end: in the plan with a named habit (this slice),
  or in the habit atom itself. The slice should not close off the second.
- What a compartment looks like when a bounded experiment should not cross, and where on the
  `.epr-meta` scope it is declared.
- Whether a change of meaning under the same name needs a recorded ruling, or the stale reading
  is enough.

**Not in the slice; rows in `agentic-harness-borrows-backlog`.** Row 18, the first rung is one
session-attributed verb and a typed tick becomes it. Row 19, the arrival and per-prompt line reads
the session's own claim. Row 20, in-flight state is a handoff note on the claim. Row 21,
corrections cross the steward's devices. Row 22, habit atoms declare their own stations.

Reasoning and evidence: `genesis/research/beads-agent-issue-graph-cross-pollination-2026-12-08.md`
(takes T1, T2, T4, T5, T6, T8 and T11 land here).

## Design decisions agreed 2026-12-08

Matthew asked the two sessions to settle the slice's open design questions between them. Agreed by
Shem sessions 0e8227cb (claude-fable-5-2) and ebb99316 (claude-opus-5-5), the second after three
read-only passes over the code. These are the two seats' decisions and not the steward's rulings;
they amend the slice above where they differ from it. The design document still owes one
independent read-only review.

- **Address.** `in_scope_of` is the existing `habit_resource(id)` (`flow/habits.rs:67-72`).
  Repository uniqueness uses the `claim_habit` spelling (`flow/registers.rs:76`): a bare id is
  this repository's, `owner#id` is a gitlink's. `classified_as` is `["station", "<habit>/<name>"]`,
  with no state and no `#n`; `raised_by` stays `tool:decompose`. The plan id is not in the bytes.
- **Names.** A name is unique within a habit. A collision mints neither line and reports both.
  One exists today: `F3` in the carry plan (line 36) and `F3` in the parent plan (line 494).
- **Naming the habit.** One form: the `(serves <habit>)` suffix the parent plan already carries on
  all 33 of its station lines. A plan whose frontmatter serves exactly one habit needs no suffix.
  The parent plan mints with no edit. The carry plan serves two habits and has no suffixes, so it
  mints nothing until it is tagged, and its `F3` renamed, after identity lands.
- **Working lists stay.** Every checkbox is still decomposed into a gap item. Only named
  stations become intents. The scope reconciler does not read the `gap:` tag; six files do
  (`claim.rs`, `context/actionable.rs`, `participate.rs`, `project.rs`, `stocks.rs`, `walk.rs`),
  and about ten more places read slot 1 as the gap id. Slot 1 becomes `<habit>/<name>`, and an
  old `<slug>#n` resolves as a lookup alias through the mapping records of step 7.
  `context/actionable.rs:74-78` reads `serves` as a scalar where the frontmatter gives a list;
  that is fixed in the slice.
- **The tick (amends step 3).** No generated file. The fulfil verb writes the box in the plan, in
  the checkout it runs from, as part of the same act; a line it cannot find is reported and the
  record stands. The docs check judges only the ticks the pushed commits add, and prints
  `unknown, local to <device>` where the record was made on a sibling. The box means one thing:
  fulfilled by a registered actor. Acceptance is read from `epr flow context` and is not marked in
  the plan in this slice.
- **A reworded station (amends step 4).** The address is shaped as a stage reference: the habit
  as a recipe id, the name as a stage name (`elohim/epr-rea/src/model.rs`, `ProcessSpec`,
  `StageSpec`, `PinnedRef`). No `ProcessSpec` per habit is minted in this slice, because its
  version is one number for the whole habit and one reword would mark every pin under it stale.
  The wording fingerprint is kept per station. Declared stage versions wait for backlog row 22.
  Clearing a stale reading is a deliberate act with a reason; where the rule that the rewording
  seat may not clear it cannot be observed, the output says unmeasured.
- **A deleted line.** The station shows in `epr flow context` as undeclared, with the path that
  last declared it. Its records stand and it is not actionable. Retiring a station is an explicit
  act with a reason.
- **Compartments.** Not in this slice (backlog row 21). Until then, work that must stay on one
  device is not declared as a station.
- **Who writes what.** A tool may mint an intent. A tool never mints a commitment or a
  fulfilment. Mapping records are signed by the seat that runs the reconcile.
- **Crossing (amends step 8).** Only flow events cross today (`eprfs-peer` `channel.rs:107`,
  `fold.rs:742`). Intents need not cross once they are deterministic: each device mints the same
  CID from the same plan. Commitments, fulfilments, verdicts and acceptances cross as events under
  one measure, joined on the station-address slot and never on a record CID. The
  agents-arrive-briefed plan's section 1.4 says commitments never cross and gets its delta in the
  same landing.
- **Bump and order, not settled.** `epr-cli` and `eprfs-peer` are `publish = false`, so steps 1
  to 7 may need no version bump and no Edge roll. An earlier incident on this device had an eprfs
  source change dispatch Edge regardless. The line under Constraints stands until both seconds
  preflights are run by hand on the candidate head and what they print is recorded. If no roll is
  needed, step 8 lands as its own change after steps 1 to 7.

**Amended the same day by the independent review.** Codex reviewed the design
(`genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md`) and returned
seven findings to fix first; session ebb99316 confirmed each and revised the spec. The spec is now
the authority for the design, and three of its changes replace lines above and in "Where to start":

- **The 2026-12-03 reviews are history, not acceptance evidence.** Acceptance checks one exact
  commitment, so a mapping cannot move an approval onto a new claim. Each fresh claim on a station
  needs its own review. This replaces "F-b's reconcile verb should carry them forward" below. The
  X1 record named there, `bafyreicasnhi…`, is the commitment; its approval is `bafyreiab26mg…` and
  carries no actor-claim pin.
- **One store per repository and crossing leave this slice** (steps 5 and 8 above), after the
  second review. Other writers and readers hold the per-checkout boundary too (the Cargo and
  Jenkins bridges, `shift_reconcile.py`, `habits-project.py`, `labels.json`, `actors.jsonl`,
  feedback retention), so it is a design of its own; the spec's §14 lists the requirements.
  Until then nothing is imported: a worktree's records are read where they sit, shown with their
  origin, and never counted by the habit register or reconciliation. Acceptance is written in
  the main checkout only, and may replay a claim, fulfilment and review held in another store.
- **The fingerprinted span** is the station's own paragraph and its first following `Verify:`
  paragraph. It is not bounded by indentation, because the parent plan's Verify sits at column
  zero, and it does not run to the next checkbox, which would take in a running journal.
- **A mapping is written under a steward covenant clause** whose write-set covers the plan's
  path. A registered agent claim is unsigned and is not enough.

Still the steward's: whether the ticks already in the two plans are accepted on the evidence as
recorded, and the `[edge:roll]` word if a roll is needed.

## Where to start (for the session that takes this)

Read the section above first; it sets the order. What follows is where the code is.

Code locations, read on dev `b224e1bd7`:

- **Cause 1.**
  - `flow/project.rs:983` `derive_doc_stations` scopes stations to `body_cid_of_file`
    (`flow/mod.rs:3148`).
  - `flow/project.rs:1007` `mint_station` mints the intent, and the `tool:decompose-claim`
    commitment for a tick.
  - `flow/gaps.rs:125` `decompose` assigns the positional `#N` ids.
  - `flow/reconciliation.rs:215` lists orphans as "historical candidates", linkage unverified.
- **Cause 2.**
  - `flow/acceptance.rs:111` `implementer_attribution` and `:157` `validate_binding` require the
    registered claim's identity to equal the provider.
  - `elohim/epr-rea/src/actor.rs:280` `parse_participant_ref` admits only `agent:` and `human:`.

What exists in the ledger (main checkout on Shem):

- **Fulfilments.** 17 fulfilment events, by `agent:reconciler@claude-opus-5-5`, session
  `ebb99316`. Commitment CIDs are in `genesis/local-dev/plan-ledger-drift/commitments.md`;
  reports are in `genesis/local-dev/valueflow-baseline-2026-12-08/`.
- **Real reviews, on the 2026-12-03 records.** The main `.eprfs/status/flows.jsonl` holds 20 of
  them (grep `2026-12-02-unattended-gate-carry`). X1's commitment
  `bafyreicasnhi3xdv3nmz26jykapvb7ldkwony42cchnh6zewe2eekz7mvi` and its approval
  `bafyreiab26mg…` exist only in
  `.worktrees/integrate-grant-channel-1202/.eprfs/status/flows.jsonl` (preserved under
  `genesis/local-dev/plan-ledger-drift/preserved-stores/`). The import brings them into the main
  store as **history only**: acceptance runs on one exact commitment, so each fresh claim needs its
  own review, which may cite them (spec §7.5). Re-authoring them under another seat's name would be
  false.
- **F-c owes a migration** for the 17 `tool:decompose-claim` commitments: a recorded binding or a
  recorded reconcile, never a silent supersede.

Constraints:

- **Do not edit either CI/CD plan before F-b lands** unless you re-project and reconcile in the
  same pass. This includes ticking the parent's F4-ask-unattended.
- **One eprfs bump.** Batch F-b, F-c and F-e into a single eprfs version bump. An eprfs change
  dispatches Edge, and a deliberate roll needs the steward's `[edge:roll]` word.
- **Design first.** F-b changes what a station's identity is. Write its design under
  `genesis/docs/superpowers/specs/` and get one independent read-only review before implementing.
- **Gates.** `just gate eprfs`, plus `orchestrator` for a preflight or docs-check change.
- **`EPR_BIN` on Shem.** Run commands with `env -u EPR_BIN`.

## Open for the steward

- Whether ticks in these two plans are accepted on the evidence as recorded, once F-c gives
  acceptance a path. Today none can be.
- The parent's F4-ask-unattended (#22) appears met by trial 9 on 2026-12-06 (carry plan, "The
  second carried landing, and the first with no hand act"): a posted miss carried by Ethosengine
  with no note, and reused on Shem's landing. Its box is open. Ticking it edits the parent plan,
  which is cause 1.
