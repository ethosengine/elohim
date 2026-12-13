---
title: A backlog item is an intent with a stable head
id: backlog-items-as-intents-design
status: proposed
class: process-meta
date: 2026-12-12
steward: human:matthew
serves: [sprint-lands-each-closure-once]
context-tier: disclosed
refines:
  - genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md
graduation-trigger: >-
  `epr flow backlog` reads every backlog file and every declared ledger row with the state the card
  fold gives it from the ledger, and a station whose `Satisfies:` names a row writes a claim whose
  `satisfies` holds the row's intent, so the row reads `claimed`.
cites:
  - "station-is-a-stage-of-its-habits-process-design | The station design this refines: a backlog intent's head is built as a station's is, and a station's Satisfies: paragraph and lineage verbs join work to an item | sha256:869baf205447c984 | path: genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md"
  - "epr-rea-valueflow-fabric | Defines the Intent, Commitment.satisfies and FlowEvent records a backlog item and the work on it are written as | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
---

# A backlog item is an intent with a stable head

Read against `origin/dev` at `1db0d186`, 2026-12-12. This design gives every backlog item and every
row of a backlog ledger an address on the valueflow fabric, so the work that answers it can be
joined to it and its state read as a fold. It builds on the station design of 2026-12-10, called
"the station design" below, and changes none of its rules. Its cites are left for `epr flow cites`
to write; none are hand-written here.

The habit served is `sprint-lands-each-closure-once`, whose invariant includes "a backlog item is
claimed by one actor". Today nothing can show that, because a backlog item has no record a claim
could point at.

## 1. What dev has

- **The fabric's records are CIDv1.** `atom_cid` (`elohim/epr-rea/src/model.rs`) encodes a record
  as dag-cbor and hashes it with sha2-256: every `Intent`, `Commitment`, `ProcessSpec` and
  `FlowEvent` is addressed `bafyrei…`.
- **Plans project by their bytes.** `epr flow project` turns each plan into a `Process` whose
  output is the plan's body CID, and each unnamed checkbox into a positional `Intent` scoped to
  that body CID (`derive_doc_positions`, `mint_position` in `flow/project.rs`). An edit to the plan
  moves the scope.
- **Stations fixed that for named work.** A station's intent is a function of `(habit, name)` only
  (`intent_for` in `flow/stations.rs`), scoped to `atom_cid(PinnedRef { id: "habit:<id>",
  version: 1 })`.
- **Backlogs are not projected.** `genesis/data/timeline/backlog/` held 816 files on 2026-12-12:
  760 not marked closed, with 38 spellings of `status:`; 42 row ledgers holding about 940 rows,
  numbered either as `## Row N` headings or as table rows. Commits and CLAUDE.md already cite rows
  by number ("backlog `steward-device-arrival-open-items` row 224"). Of the 760, 558 name no habit
  anywhere in their text.

## 2. The model

A backlog item is a desire on the Plan plane: an `Intent`. Its head is a function of its name and
never of its text.

| Thing | Record | Head |
|---|---|---|
| Every backlog file | `Intent`, `classified_as: ["backlog-item", "<slug>"]` | `in_scope_of = atom_cid(PinnedRef { id: "backlog:<slug>", version: 1 })` |
| A row of a ledger | `Intent`, `classified_as: ["backlog-row", "<slug>/row-<N>"]` | the same `in_scope_of` as its file |
| Work taken on it | the station's claim `Commitment`, whose `satisfies` lists the backlog intent's CID beside the station's | unchanged |
| Work done | `FlowEvent` from `epr flow fulfill`, then acceptance | unchanged |

A row ledger is itself an item as well as the holder of its rows, so its own status can be
answered. A row is declared in one of three ways, and nothing else in a file is a row:

- a heading `## Row <N>` followed by nothing or a title separator (` —`, ` –`, ` -`, `:`, `.`).
  An addendum such as `## Row <N>, delta …` or `## Row <N> detail …` adds to row N and declares
  nothing;
- a table row whose first cell is a number, in a table whose header's first cell is `Row`;
- the same in a table whose header's first cell is `#`, only in a file the backlog directory
  declares a row ledger, in its governance package:
  `genesis/data/timeline/backlog/.epr-meta/timeline-backlog.ledgers.md`, a list of file-name globs
  (`epr-ledgers-version: 1`) whose body says why each entry is there. A reader that cannot read
  that declaration refuses by name, and reads no `#` table.

A `#` column numbers measurement samples, the links of an attack chain and call sites as often as
it numbers work, and an intent once minted is never withdrawn, so the directory says which files
are ledgers: an undeclared row can be minted later, a false row cannot be taken back. The
declaration sits in the directory's governance and not in each file's frontmatter, because the
ledgers belong to many authors and change daily, and §7a already gives a backlog directory its
own `.epr-meta` declarations. A heading that repeats a
table row's number is that row's detail section and the same row, read at its first declaration.
A number declared twice by headings, or twice by table rows, names no row, and neither occurrence
is derived. Headings inside a code fence are not rows. `CLUSTERS.md` is the directory's map
(its `.epr-meta`: "the map, never the content") and not an item. `action` is `Produce` and
`raised_by` is `tool:backlog`, as stations use `tool:decompose`. `<slug>` is the file name without
`.md`; the frontmatter `id` is not used because 36 open files have none and the slug is what rows
are cited by. No record type is added to `elohim/epr-rea` and none is changed: `Commitment.satisfies`
is already a list (the fold of §6 adds functions and a judge trait, not records).

**Worked example.** Computed with `elohim-epr-rea` at `1db0d186` from a throwaway example, twice,
with the same bytes:

```
head    backlog:steward-device-arrival-open-items
        bafyreignsqfmjaw4gvthobmqiwwwyt26acbtnp46cmqcxkdkb32la57ede
intent  Produce [backlog-row, steward-device-arrival-open-items/row-224], raised_by tool:backlog
        bafyreifv7slfgukl4zauquwc6ouzehqokq6bhsbwqfed7yegxxepei7tnu
```

Rewording the row moves neither CID. The landing-1 test pins these two values.

## 3. Joining work to an item

A station declares the backlog items it answers with a typed paragraph in its stations file:

```markdown
- **Lane-ready** — a push learns before its gates whether the lane can be claimed.

  Satisfies: backlog:steward-device-arrival-open-items/row-224
```

Entries are `backlog:<slug>` or `backlog:<slug>/row-<N>`, separated by commas. Like `Was:`,
`Satisfies:` is outside the `ProcessSpec` and outside the wording digest: it says what the work is
for, not what was promised. Adding the paragraph to the grammar is a change to the file format, so
it is `epr-stations-version: 2`; a file at version 1 reads exactly as today. `epr flow claim`
copies each entry's intent CID into the commitment's `satisfies` after the station's own. A rename
carries the paragraph with the station's block, as it carries every paragraph but `Was:`. A station
born by a split or merge (station design §7) starts with no `Satisfies:` of its own: the lineage
verbs write each child as `add` writes one, and the author adds the entries that apply. The
predecessor's claims stay in the ledger and keep the item's state until a child's claim is newer.
A retired station takes none. The verbs' exact check of what they wrote (lineage L9) learns the
paragraph with the version-2 reader.

## 4. State, and what is not imported

A backlog item's state is the fold of section 6, item 1, over the commitments that satisfy it:
`open` with none, else the state of the newest. A frontmatter `status:` or a `(OPEN)` / `(LANDED)`
in a row heading is shown as `declared: <text>` and never folded as a fulfilment, because no event
stands behind it. An item may be retired by a ruling note that cites its landing commit; nothing
else changes its state.

## 5. The checks

- **A row number is used once.** `epr flow backlog check <base>..<tip>` refuses a revision that
  removes a row heading or table row number that the parent had, or gives an existing number to a
  different row (read as: its first line changed while every other row of the file kept its
  number). A row is retired in place with a reason, as a station is.
- **A slug is used once.** A backlog file removed while an intent on its head has a commitment is
  refused; it is moved to a closed state instead.

Both are called from the pre-push preflight beside `doc-cut`, as the station check is. Until they
are, `epr flow backlog` lists every backlog intent in the ledger whose address the tree no longer
declares, with its state, so a claimed row whose number is reused does not vanish from the report.

## 6. Primitives first

The records already reuse `epr-rea`. The reading side does not, and a board would inherit that.

1. **One card-state fold in `epr-rea`.** A station's state (newest satisfying commitment by ledger
   order; then `accepted`, `fulfilled`, `discharged, unattributed`, `claimed`, `open`) is written
   today in `epr-cli/src/flow/reconciliation.rs`. Acceptance and attribution depend on epr-cli's
   readers, so the fold moves as a pure function over the records and two answers the caller
   supplies (is this commitment accepted; is this event attributed to the pinned claimant), and
   epr-cli keeps supplying them. epr-cli, storage and the hub then read the same columns.
2. **One typed classifier in `epr-rea`.** The kind sits in `classified_as[0]` and the address in
   `classified_as[1]` (`station`, `gap:<state>`, and now `backlog-item` and `backlog-row`), parsed
   by hand across epr-cli. A shared enum with an encoder and a decoder replaces the parsing; the
   bytes it writes are the bytes written today, and a test that pins existing intent CIDs shows it.

Any change under `elohim/epr-rea/src/**` is a source of `elohim/holochain/build-manifest.json`, so
both select an Edge build; neither changes a record's bytes.

## 7. How it fits the chain, and the board

- **Habit down to verification** is already joined by the station design: stations between `red`
  and `green`, `Checks:` naming `concern:` scenarios and `gate:` projects, the last edge naming the
  habit's own checks. This design adds the front: backlog item → station claim → checks →
  fulfilment → habit green.
- **The loop back.** The recipe `elohim-dev-pipeline` runs manifesto → epic → spec → plan → intent
  → scenario → validation and has no edge out of validation. Most backlog rows are what a check or
  a landing found. A later change declares that edge, `validation → backlog`; it is named here and
  not built.
- **Upward links stay prose.** A backlog item may carry `refines:` to a spec, which the projector
  already reads for plans. The plan ↔ stations edge (station design §10) and the red episode as a
  `Process` (§6 there) are unchanged.
- **The board is avodah's.** Its `declared-views` render a Board or Progress from hub projections.
  Columns are fold states: Backlog (no commitment), WIP (claimed), Review (fulfilled, awaiting
  acceptance), Done (accepted). Habits are the swimlanes; the WIP fence is the limit on lanes. An
  item no station satisfies is demand with no lane.

## 7a. Built on the epr layers, and how it graduates

Nothing here is a second store, a second register or a script beside `epr`. Each part sits on a
layer that exists:

| Layer | What this design uses |
|---|---|
| `epr-rea` (the fabric) | `Intent`, `Commitment.satisfies`, `FlowEvent.fulfills`; the card fold and the classifier move into it (§6), so every peer folds the same ledger to the same state |
| `.epr-meta` (governance) | the habit and its stations file seat the lanes; the row and slug checks of §5 are `.epr-meta`-declared rules read by the preflight, as the station check is; a backlog directory may declare its own rules the same way |
| `epr flow` (the verbs) | `project` derives, `claim`/`fulfill`/acceptance move state, `context`/`report` read; no new verb family beyond `backlog check` |
| the measure plane (the VSM loop) | open backlog intents are a **stock**: minted intents fill it, accepted commitments drain it. `epr flow stocks` already folds `commitments` and `red-mass`; a `backlog` stock is declared beside them, read by `dev-system-equilibrium`'s check (drain at least inflow over a window), and an item past a declared age is algedonic evidence through a `Bound` on the lane's commitment, never a new alarm channel. This is the "summaries graduate into avodah work items" loop of the 2026-11-27 one-loop design: a peer's own findings mint backlog intents, and the same fold says whether they are being answered |

**Over P2P.** The heads are functions of names, so two devices mint the same CIDs for the same
item with no coordination, offline. Records cross the way the fabric's records already cross
(first slice §14; `ledgers-fold-once`): one sidecar ledger per host, folded at each sibling's
published head. A claim made on one device is visible on another once the head crosses, which is
what lets several agents, or several people, take different lanes at once and see each other's
claims before they start. The declaration (stations files, backlog files) graduates with the
Knowledge plane, as an EPR atom with standing through `Mishpat::Precedent` (fabric design §2.7);
nothing here moves it there, and nothing here blocks it.

**For an agent arriving at the repository.** `epr flow context <path>` already names the habit,
its stations and their state. With this design it also names the backlog items a station
satisfies and the open items in that lane that nothing satisfies yet, so an arriving agent reads
its next work from the records, not from a person's memory of which backlog file matters.

## 8. P2P design gate

- **Classification**: development records on a steward's own devices; not a DHT entity. Source of
  truth is the repository tree; the ledger is a projection.
- **Identity**: a slug head (`backlog:<slug>`, `<slug>/row-<N>`), justified as a station address
  is: the item must be nameable across every rewording, and commits already name it that way.
- **Head-plane cost**: about 1,700 intents once (760 open files and about 940 rows), then a few a
  week. Under the row rule of §2, at dev `3d03d883ec` with the ledgers declaration of
  `*-backlog.md` and four named files: 1,430 intents (815 files, 615 rows). No DHT head.
- **Zome, DNA hash, route**: none.

## 9. For the steward

1. Commitments that name their process stage (ValueFlows `inputOf`/`outputOf`): a board needs the
   lane as a field, not an address string. A change to `epr-rea`'s types; not in these landings.
2. Whether closed backlog files (about 56) are retired by one ruling each or left as `declared`.
3. The `validation → backlog` recipe edge of section 7.
