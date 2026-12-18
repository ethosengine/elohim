---
title: "A station is a stage of its habit's process: declaration, version and lineage on the model the fabric already has"
id: station-is-a-stage-of-its-habits-process-design
status: Accepted
class: process-meta
date: 2026-12-10
steward: human:matthew
context-tier: disclosed
topic:
  - valueflow
  - plan-stations
  - station-identity
  - epr-flow
  - habit-register
serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]
refines:
  - genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md
graduation-trigger: >-
  `epr flow context <habit atom>` lists the habit's stations from the habit's own stations file.
  A station that is renamed or reworded there keeps its records and reads `stale` until it is
  re-verified and a ruling clears the reading; a station that is split or merged shows the
  earlier records as history. A plan line
  that names a station the habit does not declare reads as a proposal. For a habit that has a
  stations file, no plan's prose decides which stations exist.
cites:
  - "station-seated-in-habit-scope-design | The first slice this design refines: it gave a station its address and wording digest and left the plan as the place of declaration | sha256:45ab4c0e24d49622 | path: genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md"
  - "epr-rea-valueflow-fabric | Defines the three planes and the ProcessSpec, stage and edge model that a habit's stations are declared on here | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "unattended-gate-carry-plan | One of the two plans whose named stations are adopted into habit stations files; its F3 rename of 2026-12-10 is the case that showed a rename has no record | sha256:6430d047c115cc73 | path: genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "native-dev-tooling-over-peers-plan | The parent plan whose 33 named stations are adopted into habit stations files, and whose open station Flow-root bounds which tree a reader can trust | sha256:de27b42b3bc23f8d | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md
---

# A station is a stage of its habit's process

This design refines the station-identity design of 2026-12-08, called "the first slice" below, and
is read with it: rules of the first slice that this document keeps are cited by section and not
repeated. The first slice gave a plan's named checkbox a stable address, `<habit>/<name>`. It
left the plan's prose as the place where a station is declared. This design moves the declaration
to the plane the valueflow fabric already has for it, and adds what the first slice did not
model: which version of a declaration a record was made against, and how one station descends
from another.

Terms used here:

- **Habit**: a declared, checkable behaviour of the system. Its file is
  `<dir>/.epr-meta/<id>.habit.md`, which the repository calls the habit's atom.
- **Station**: a named point of work on the way to a habit being kept, with a check.
- **Stations file**: the new file of this design, `<dir>/.epr-meta/<id>.stations.md`, beside the
  habit's atom. It is a file at a path, edited over time.
- **Fabric**: the valueflow records defined in the crate `elohim/epr-rea` (`ProcessSpec`,
  `Process`, `Intent`, `Commitment`, `FlowEvent`).
- **Ledger**: a checkout's append-only file of fabric records, `.eprfs/status/flows.jsonl`.
- **Record atom**: a fabric record whose address is the hash of its content (a CID). A
  `ProcessSpec` is one. A stations file is not; a `ProcessSpec` is derived from it.
- **Projector**: `epr flow project` (`elohim/eprfs/epr-cli/src/flow/project.rs`), which derives
  fabric records from the tree and appends the new ones to the ledger. It is deterministic and
  skips a record whose CID the ledger already holds, so running it again adds nothing.
- **Session**: one agent's run, registered with `epr session open` and an actor claim. "The
  session that made a change" is what the first slice calls a seat.

## 1. Why

On 2026-12-10 the steward asked whether named stations were "new versus old" or an incomplete
model, and then: "if both concepts inherit from epr.. that should have been enough to implement
the complete model no?" and "use the right model". This design answers by building on the model
the protocol has, and not beside it.

The fabric design of 2026-07-18 already made the commitments that apply:

- **§2.1**: "Workflow is a projection; the value chain is the model." A workflow view is derived
  by walking the chain and is not stored as a task list. A plan's checkbox list, read as the
  source of which stations exist, is a stored task list.
- **§2.2**: state "is a pure fold over its event history". A ticked box read as state is a stored
  value.
- **§2.7**: the Knowledge plane is a `ProcessSpec` record atom whose home in the tree is the
  `.epr-meta` registry. The Plan plane is `Intent` and `Commitment`. The Observation plane is
  `FlowEvent`.

The first slice said the same of itself (§1): "a declaration was stored as a desire. A station is
a named point with a check, which belongs to the recipe (Knowledge) plane." It then kept the
station as an `Intent` derived from a plan line, and named the habit's `ProcessSpec` as a missing
node.

What that leaves open:

1. **A station exists only while a plan line declares it.** Its address is free of the plan; its
   existence is not.
2. **A rename has no record.** On 2026-12-10 the carry plan's `F3` and `F3b` became `F3-exec-root`
   and `F3b-exec-root`, to clear a name already used by the parent plan's `F3` under the same
   habit. The change left a dated sentence in the plan. In that case nothing was lost, because
   the carry plan's lines had declared no station before the edit (their records are the older
   positional ones, §7 of the first slice). A station that had claims would have lost them: a new
   name is a new address, and the first slice says a new station "may name its predecessor"
   without giving a form for it.
3. **Nothing models a split or a merge**, which agents do mid-flight when one assertion proves to
   be several.
4. **A check is prose.** A station's `Verify:` paragraph is hashed for staleness and names no
   check a machine can run.
5. **Two plans can declare the same station.** The first slice refuses both lines; it cannot say
   which plan is right, because neither is the authority.

Nothing here needs a new record kind. §10 is the test of that claim, taken over the whole shape
and not item by item, because the item-by-item test is how the first slice missed it.

## 2. The model, whole

The protocol uses one shape for a thing that changes over time: a stable **head**, **versions**
addressed by content, a **declared** choice of which version applies, and **lineage** between
versions. Content uses it (`elohim/epr/src/envelope.rs`: `cid`, `supersedes`, `superseded_by`).
The fabric uses it for processes: `ProcessSpec { id, version, stages, edges }`, pinned by
`PinnedRef { id, version }`, whose comment in `model.rs` says the version that applies is a
declared dependency and is not taken by recency. The table maps a station onto it.

| | Content | A process in the fabric | A station after the first slice | A station in this design |
|---|---|---|---|---|
| Head | the item's id | `ProcessSpec.id` and a stage `name` | `<habit>/<name>` | the same address, unchanged |
| Declared where | the item | the `.epr-meta` recipe registry | a plan's checkbox line | the habit's stations file (§3) |
| Version | `cid` | `ProcessSpec.version` and the record atom's CID | a wording digest on each claim | the spec's CID, shown as `habit:<id>@<version>`, plus the wording digest (§5) |
| Which version applies | a declared head | `PinnedRef` | the newest commitment, by rule | the file in the tree being read; each claim pins the spec it was made against (§5) |
| Check | none | `EdgeSpec.validators` | a `Verify:` paragraph | check ids on the stage's incoming edges, beside the paragraph (§6) |
| Order | none | `EdgeSpec { from, to }` | prose | `After:` (§6) |
| Lineage | `supersedes` | one `id`, successive versions, each its own record atom | a sentence | the same, plus a declared `Was:` per station, read against earlier versions (§7) |
| State | folded from events | folded from events | folded from the ledger; a box is written by `fulfill` | the same; a box is a rendering (§8) |
| Working version | a draft | none | an unnamed checkbox | a plan's unnamed lines (drafts) and its named, undeclared lines (proposals) (§8) |

The first slice built the head and half of the version. What it built is kept (§9).

## 3. Declaration: the stations file

A habit's stations are declared in one file beside the habit's atom:

```
<dir>/.epr-meta/<id>.stations.md
```

It is in the same governance package as `<id>.habit.md`, so it has the same scope and cascade.
The steward ruled on 2026-12-08 that "the epr-meta scope is the seat of the station"; this is
that seat, as a file. The example is illustrative and is not the content of any real habit.

```markdown
---
epr-stations-version: 1
habit: example-habit
version: 3
---

- **Probe** — the lane's readiness can be asked without taking the lease.

  Checks: gate:orchestrator

  Verify: `berth claim dev-integration --ready` answers in under 20 s and writes no record.

- **Window** — a landing holds the lane only for the compare-and-set window.

  After: Probe

  Was: Hold

  Checks: concern:example-habit, gate:orchestrator

  Verify: one landing on a real push holds the lease for under 120 s.

## Retired

- **Mirror** — folded into the forge's own configuration on 2026-12-01; nothing left to build.
```

**Frontmatter.** `habit` is the habit's id and equals the `<id>` of the file name.
`epr-stations-version` is the version of this file format and of the derivation in §4; a change to
either is a new format version. `version` is the version of the habit's process spec (§5).
`requires_env:` is optional and means what it means in a plan's frontmatter: the capabilities
every station of the file needs unless the station's own `@requires:` tags say otherwise. It is
outside the spec and outside every wording digest.

**A station** is a list item `- **<Name>** — <title>`. Names are compared byte for byte, so
`Probe` and `probe` are two names. There is no `(serves …)` suffix, because the file names the
habit. There is no checkbox: a declaration carries no state. The line may end with the
`@requires:<capability>` tags a plan line carries today, with the same meaning. The names `red`
and `green`, in exactly that spelling, are reserved (§4).

**Typed paragraphs** follow a station. Each kind appears at most once for a station. Any other
paragraph there is prose: it is covered by the file fingerprint and by nothing else (§5).

| Paragraph | Content | Meaning |
|---|---|---|
| `After:` | station names of this file, separated by commas | stations that come before this one |
| `Checks:` | check ids, separated by commas (§6) | checks a machine can run |
| `Was:` | station names, separated by commas; a name of another habit is written `<habit>/<name>` | the stations this one descends from (§7) |
| `Verify:` | prose | the check in words |

**Retired stations** are list items under a `## Retired` heading: `- **<Name>** — <reason>`.

### The grammar of format version 1

The grammar agrees with the scanners that read a plan's station lines today (`station_name`,
`is_heading`, `opens_verify` in `flow/gaps.rs`; `requires_tags` in `flow/env_scope.rs`), so that a
station moved from a plan keeps its words.

**The parser** is a pure function of the habit id taken from the file name and the file's bytes.
It returns the declaration, or every error it found, in file order, each with a line number
counted from 1 at the file's first line. Lines are split on `\n`. A blank line is one that is
empty after trimming whitespace. The parser is `parse` in `flow/stations_file.rs`; `load` beside
it reads a path and adds the three conditions that need the file system (below).

**The tests fix what this section leaves.** Landing 1's tests and fixtures hold one case for
each rule here and for each smaller choice its implementer made (listed in that landing's
report, 23 in all). Where a test and this section disagree, one of them has a defect and it is
reported, not worked around.

**Frontmatter** opens the file and is read as the repository reads any document's, so when a key
is written twice the last one counts. Keys this format reads:

| Key | Rule |
|---|---|
| `epr-stations-version` | required; written as bare digits like `version`; `1` |
| `habit` | required; matches `[a-z0-9][a-z0-9-]*` and equals the id in the file name |
| `version` | required; decimal digits with no sign, quotes, leading zero or fraction; from 1 to 4294967295, which is what `ProcessSpec.version` (a `u32`) holds |
| `requires_env` | optional; the three shapes a plan's frontmatter uses (a scalar, a flow list, a block list) |

Any other key is ignored by this reader.

**Body lines** are classified in this order:

1. *Fence.* A line whose first non-space characters are three backticks or three tildes opens a
   fence that the next such line closes. Everything inside is prose. A fence does not end a
   station's block, and fenced lines that follow a paragraph with no blank line between belong
   to that paragraph.
2. *Heading*, as `is_heading` reads it. The heading `## Retired`, in exactly that form, starts the
   retired list: every station item from there to the end of the file is retired. Any other
   heading is prose and ends the block of the station above it.
3. *Station line.* A line that starts at column 0 with `- **`. Its form is
   `- **<Name>** — <title>`, then any number of trailing ` @requires:<capability>` tags.
   - `<Name>` matches `[A-Za-z0-9][A-Za-z0-9.-]*`, the first slice's grammar (§5 there).
   - The separator is a space, an em dash (U+2014) and a space.
   - `<title>` is not empty after trimming.
   - `<capability>` matches `[a-z0-9][a-z0-9-]*`. Tags are split off the end of the line on
     runs of spaces or tabs, as the plan scanners split them, so a line that is a station in a
     plan is one here with the same bytes; the bytes between tags stay in the wording span.
     Whitespace at the end of the line is passed over by the parser and kept in
     the wording span.
   - `@requires:` inside a code span is words: it is not a tag and not an error. A line can
     talk about a tag without carrying it. Code spans are read as §8 reads them.
4. *Everything else* is prose, with the exceptions listed under parse errors. Indentation has no
   meaning anywhere; only a station line's column 0 does. A paragraph that opens with a typed
   keyword outside any station's block (before the first station, or after a heading) is prose.

**A station's block** runs from its line to the next station line, heading or end of file, and is
divided into paragraphs by blank lines.

- The first paragraph is the *declaring paragraph*: the station line and any lines that continue
  it.
- A later paragraph is *typed* when its first line, with leading whitespace and an optional
  leading `**` set aside, starts with `After:`, `Checks:`, `Was:` or `Verify:`, or with the bold
  form `Verify**:` that plans use (and the same form of the other three). Keywords are
  case-sensitive. Typed paragraphs may come in any order, and after prose paragraphs.
- Four spellings of a keyword are read, and they give the same entries: `Checks: x`,
  `**Checks**: x`, `**Checks:** x` and `Checks**: x`. In the third the bold closes after the
  colon, and that closing `**` is not part of the first entry. The fourth has no opening `**`;
  it is read because `opens_verify` reads `Verify**:` so in a plan. `Checks:** x`, with no
  opening `**`, is not a spelling: its first entry is `** x`, which fits no form and is refused.
- A `Verify:` line that follows the station line with no blank line between is part of the
  declaring paragraph, as it is in a plan. The other three keywords are refused there (below).
- The entries of `After:`, `Checks:` and `Was:` are the paragraph's text after the keyword's
  colon, with its lines joined by a space, split on commas, each entry trimmed.

**Entries.**

| Paragraph | An entry is |
|---|---|
| `After:` | a `<Name>` |
| `Was:` | a `<Name>`, or `<habit>/<Name>` with exactly one slash, where `<habit>` matches `[a-z0-9][a-z0-9-]*`. This habit's own id before the slash is read as the bare name, before any check or comparison is made |
| `Checks:` | `concern:<x>` or `gate:<x>`, the prefix in lower case, where `<x>` matches `[A-Za-z0-9][A-Za-z0-9._-]*`. The parser does not look up whether that tag or project exists; a reader that finds none prints `unknown check` |

**Parse errors.**

- Bytes: a line that ends in a carriage return. Each such line is reported once and then read
  without it.
- Frontmatter: none at the top of the file, or never closed; a required key missing (reported at
  line 1) or outside its rule (reported at its line).
- Headings: a second `## Retired`; any other heading whose text, with its hashes removed and
  ASCII case ignored, is `retired`.
- Station lines: a column-0 line that starts `- **` and does not fit the form; a column-0 `-`
  followed by any other run of spaces or tabs and then `**` (the marker takes exactly one
  space, so that a station line has one spelling and its span one beginning); a column-0 list
  item with the marker `*` or `+` whose text starts with `**`, whatever whitespace follows the
  marker; a column-0 checkbox item
  (`- [ ]`, `- [x]`) whose text starts with `**`, which is a plan's station line and carries
  state a declaration does not have; `@requires:` anywhere on the line except in the trailing
  tags or inside a code span; a trailing tag whose capability does not fit; a trailing `(serves …)` suffix, read as the
  plan grammar reads one; a reserved name; a name used twice, in the live list or across it and
  the retired list, reported at each later use.
- Typed paragraphs: a kind repeated in one block; an empty entry; an entry listed twice, after
  `Was:` entries are read as above; an entry that does not fit its form (which includes
  `habit:<id>` written by an author). Each is reported at the paragraph's first line.
- A keyword out of place: inside the block of a live or a retired station, a line that is not
  the first of its paragraph and opens with `After:`, `Checks:` or `Was:`. Read as prose it
  would leave an edge, a check or an ancestor out of what the author wrote. The line stays in
  its paragraph. A fenced line is not refused, because a fence is prose. Nothing more is
  reported inside the block of a line that already failed to parse as a station line.
- `After:`: an entry that is not a live station of this file (a retired one included); a cycle,
  reported once for each set of stations that reach each other, naming them in file order.
- `Was:`: an entry that names the station itself.
- Retired items: a line that does not fit the station line's form; `@requires:` anywhere on it
  outside a code span;
  a typed paragraph in the block. A `(serves …)` in a reason is allowed, because a reason is
  prose.

The two refusals of prose that looks like a declaration (the checkbox item, the keyword out of
place) exist for one reason: a file that parses and declares less than its author wrote is the
failure this design removes.

Three more conditions are `load`'s and not the parser's, and are reported in the same way: the
name does not end in `.stations.md`; the file cannot be read; there is no `<id>.habit.md` in the
directory where it was found.

A file with a parse error declares nothing, and every reader says so (§8 gives what its habit's
plan lines read as).

**The wording span of a declared station** is, in this order whatever the order in the file: the
declaring paragraph with its leading `- ` removed and no line otherwise trimmed, so that it
begins `**<Name>** — `, as a plan line's span does after its checkbox; then, when there is one,
an empty line and the `Checks:` paragraph as written; then, when there is one, an empty line and
the `Verify:` paragraph as written.

**Why a file beside the habit and not the habit's frontmatter.** The parent plan's stations run
to a paragraph or more each, and a habit's body is its append-only evidence ledger. A file of its
own keeps the habit's frontmatter to the invariant and its checks. The alternative is a decision
for the steward (§17).

## 4. From the file to the process spec

The projector derives, for each stations file, a `ProcessSpec` and stages it as a
`FlowRecord::Spec` in the ledger, as `derive_recipe` in `flow/project.rs` does for each recipe in
`.claude/epr-meta/recipes.yaml`. Whether it goes through the registry's `Recipe` value and
`to_process_spec()` or builds the spec directly is the implementer's choice: the spec's value is
the contract, and no other field of a `Recipe` enters it. The derivation is fixed for format
version 1:

- `id`: `habit:<id>`, the id that `habit_resource` in `flow/habits.rs` already pins.
- `version`: the file's `version`.
- `stages`: `red`, `green` and one stage for each live station, all sorted together by name in
  byte order. A station's `artifact_kind` is `station-evidence`. For `red` and `green` it is
  `habit-status`.
- `edges`, sorted by `to` and then `from`, each with `meaningful: true`:
  - for each station and each entry of its `After:`, an edge from that entry to the station;
  - for each station with no `After:`, an edge from `red` to the station;
  - for each station that no other station names in `After:`, an edge from the station to
    `green`;
  - for a file with no live station, one edge from `red` to `green`.
- `validators`: on every edge into a station, that station's `Checks:` ids, sorted, each as a
  `ValidatorRef { id }` holding the entry as trimmed. A station with two predecessors carries the
  same ids on both edges, which is intended. On every edge into `green`, the single id
  `habit:<id>`.

**This list is the contract, and a test pins it.** As read on dev on 2026-12-10,
`to_process_spec()` copies a recipe's stages and edges in the order given and one validator list
per edge, so the sorting above is done by the derivation. A test holds, for each of a set of
fixture files, the expected `ProcessSpec` written out by hand (its stages and its edges with
their validators) and then that spec's CID. The fixtures cover at least: a file with no body; a
file with only a retired list; one station; a chain; a diamond; a station with no `After:` that
has `Checks:`; two unconnected stations; `Checks:` written out of order; and stations copied
from the two plans. For §3's example the expected spec has the stages `Probe`, `Window`, `green`,
`red` and the edges `red`→`Probe` [`gate:orchestrator`], `Probe`→`Window`
[`concern:example-habit`, `gate:orchestrator`] and `Window`→`green` [`habit:example-habit`]. A later change to `to_process_spec()`, to
`ProcessSpec`'s encoding or to this derivation that moved those bytes fails that test; it is then
a new `epr-stations-version`. Each revision is derived by the derivation of the format version it
declares, and a revision that changes the format version raises `version` (refusal 3 of §5).

`red` and `green` make the habit's process what the repository's instructions already say it is:
work that moves a red habit to green. The id `habit:<id>` on the last edge names the habit's own
`checks:` without copying them, as a recipe's validator names a check (`cite-seal`, `decompose`)
without containing it. Editing a habit's `checks:` therefore leaves the spec as it is. This is the
story-graph rule in the repository's instructions: decomposition adds stations before the finish
line and leaves the finish-line assertion untouched.

Because stages, edges and validators are sorted, moving a station within the file changes
nothing in the spec. Titles, `Verify:` prose, `Was:` and the `## Retired` list are not in the
spec, in the same way a recipe's `paths:` are not.

**Every version is derived, not only the newest.** The projector walks the first-parent history
of each habit's stations file, from the HEAD of the checkout it runs in, and stages the
`ProcessSpec` of every revision it finds. It follows the file by habit id, as the check does
(§5), so a file that moved with its atom keeps its earlier versions. It derives nothing from
uncommitted edits. The habit register
in `flow/habits.rs` already derives its records this way from the history of habit atoms
(`first_parent_revisions`). An earlier version therefore stays a record atom that any checkout
with the history can rebuild: a claim's pin (§5) names bytes a reader can recompute, and lineage
(§7) has predecessors to point at. In a checkout whose history is cut short, the reader says at
which revision its knowledge of earlier versions ends.

## 5. Identity, versions and hashes

Four hashes are in play. Each covers different bytes.

| Hash | Bytes | Changes when | Effect of a change |
|---|---|---|---|
| Station address | the habit's id and the station's name (the first slice's `intent_for`, §4 there) | it does not, for a given name | none: every record keeps its target |
| Spec CID | the `ProcessSpec`: `id`, `version`, stages, edges | a name, an `After:` or a `Checks:` entry changes, or `version` does | a new record atom; claims keep the pin they were made with |
| Wording digest | one station's declaring paragraph (its `@requires:` tags included), its `Checks:` paragraph and its `Verify:` paragraph, by the first slice's digest (§6 there) | that station's name, title, tags, checks or check prose changes | claims on that station read `stale` |
| File fingerprint | the whole body of the stations file | any edit | cites sealed to the file read `STALE`, as for any document |

`After:` and `Was:` are outside the wording digest: order and ancestry are not what a claimant
promised. The digest is over the paragraphs as written, so reordering the entries of `Checks:`
stales that station's claims although the spec, which sorts them, is unchanged.

**Structure** means a spec with its `version` set aside: its stages and edges. Two revisions have
the same structure when their specs are equal apart from `version`.

**Born.** A station is born in the revision where its name first appears in its habit's stations
file.

**The check.** A native verb, `epr flow station check <base>..<tip>`, reads each first-parent
revision in the range that changes a stations file, or that removes or moves a habit's atom. It
refuses a revision when any of these holds.

1. The file does not load: it does not parse, or one of `load`'s own conditions holds (§3). A
   revision that removes or moves a habit's atom and leaves its stations file behind is refused
   here, because the file then has no atom beside it.
2. `version` is lower than the highest `version` any earlier revision gave this habit.
3. The structure or `epr-stations-version` differs from the parent's and `version` is not higher.
4. A name that was live in the parent is gone, and is neither under `## Retired` nor named in
   `Was:` by a station born in this revision, in this habit's file or another's.
5. A name appears in the live list that an earlier revision had and then removed or retired.
6. A station that is live in both the parent and this revision has a different `Was:`, compared
   as a set of entries, so reordering them is not a difference.
7. A station born in this revision has a `Was:` entry that names no station which the parent or
   an earlier revision declared live.
8. An entry under `## Retired` is removed. Its reason may be edited.
9. A stations file is removed while its habit's atom remains. A habit's file that moves with its
   atom to another directory is the same file.
10. The revision creates a habit's stations file and leaves out a name that was a plan-declared
    station of that habit in the parent's tree. A name under `## Retired` is not left out. A name
    that two plan lines declared, for which the first slice derives no station, is not required.
    A station declared by a plan under `held/` is required like any other: it is declared and
    only off the plate (§8).

A revision can be refused under more than one number, and each is reported. Renaming a station
back to an earlier name is the plain case: the earlier name is reused (5), and it is not born in
this revision, so the name it replaces is unaccounted for (4). One cure answers both, a new name
with a `Was:`.

**Removing a habit.** A revision that removes a habit's atom and its stations file together is
judged by 4 and not by 8. So every station still live in the parent must be carried by the
`Was:` of a station born in that revision in another habit's file; a station that ends with its
habit is retired first, with its reason, in an earlier revision. The retired list then leaves
the tree with the file and stays in history, and 2 and 5 go on applying to that habit id if a
file for it ever returns.

What it reads: for 3, 4, 6, 9 and 10, every stations file, habit atom and plan at the revision
and at its first parent; for 2, 5 and 7, the first-parent history of the stations files, followed
by habit id and not by path. That history starts at the repository's first revision and not at
`<base>`: "an earlier revision" in 2, 5 and 7 is any earlier one. The plans of the parent's tree
are read from its bytes (`stations::declared_captured`), never from the working tree. When a
habit has no file in the parent, 3, 4 and 6 have nothing to
compare and do not apply; 2 and 5 still apply against any file the habit had earlier.

**The parent's declaration is the last one that loaded.** Where 3, 4, 6 and 8 compare a revision
with its parent, and the parent's file does not load, they compare with the nearest earlier
first-parent revision whose file did. A revision that does not load is refused under 1 and
changes nothing about what the next one owes: after `A`, `B` at version 1 and then a file that
does not parse, a repair that declares only `C` with `Was: A` is refused under 4 until it retires
`B` or carries it. Otherwise a file broken for one revision would let a station vanish with no
word on what became of it. 9 reads whether a file is there, not what it declares, and uses the
parent's tree as it is. 10 follows the same rule as the comparisons: "creates" means the first
revision at which the habit's file loads. So a file that was created unable to load, and is
repaired in a later revision, is judged by 10 at the repair, against the plans of the repair's
parent tree. Otherwise the names a plan declares would be checked against a file only if its
first revision happened to load.

**A history cut short.** When the range holds a revision the check reads and the checkout's
history is cut short, the verb says so and refuses, because it could not judge 2, 5 and 7. A
range that holds no such revision passes whatever the history: there is nothing to judge, and
the range itself can always be read.

**Paths are compared as they are.** A stations file is paired with its habit's atom by the
directory the two share, and a plan is told from another by its path, so the check compares
paths byte for byte and never after a decode that can lose bytes. Two directories whose names
differ only in bytes that are not valid UTF-8 would otherwise read as one, and a stations file
would pass 1 beside an atom that is not its own. The rule is one rule and not a list of cases:

- a revision the check reads is refused under 1 when any path it changes is not valid UTF-8,
  counting both the old and the new path of a move;
- when 10 reads the plans, any path under the plan roots that is not valid UTF-8 refuses the
  revision under 1.

The path is printed escaped and the cure is to rename it. A revision is chosen for reading by
the bytes of its paths, so a stations file or an atom at such a path is still read. Case by
case handling was tried first and each review found another way through (an atom moved into
such a directory hid from 9; a plan pattern matched the escaped text). No path in this
repository is such a path, so the rule refuses nothing that exists.

Why each exists:

- 2 and 3 keep `habit:<id>@<n>` naming one structure along dev's history.
- 4 makes every removal say what became of the work: retired with a reason, or carried into
  stations born in the same revision. Moving a station to another habit is one revision that
  edits both files, and the other habit already has, or gains in that revision, a file.
- 5 exists because the address is a function of the name: a reused name would inherit the old
  station's records. It also refuses renaming a station back to an earlier name, and bringing a
  retired station back; both take a new name with a `Was:`.
- 6 fixes a station's ancestry at its birth, so that what its history folds in (§7) does not
  change when a neighbour is later retired or a `Was:` is trimmed. A `Was:` that names the wrong
  station is therefore corrected by retiring the station and declaring it again under a new
  name; 7 catches the entry that names nothing.
- 8 keeps a removed name readable as retired, with its reason, in the tree being read.
- 9 keeps a habit from silently falling back to plan-declared stations (§8). A habit whose
  stations are all retired keeps a file with only the `## Retired` list.
- 10 keeps a file made by hand from stranding a station that a plan declares.

The pre-push preflight (the checks that answer in seconds before any gate, such as `doc-cut`)
calls the verb for the pushed range on a push to dev or main. It is called before gate selection,
beside `doc-cut`, so that a push which changes only a stations file and selects no gate is still
checked. When the verb cannot be run (a device whose `epr` does not have it yet, a timeout) and
the pushed range changes a stations file, or removes or moves a habit's atom, the preflight is
red, as `doc-cut` is when it cannot run on a push to dev or main. Otherwise it warns `unmeasured`
and passes. An edit to an atom's content is in the second case: no refusal reads an atom's
content, only whether the atom is there (1 and 9), so a habit delta is never held up by a device
whose `epr` has not followed dev.

Two branches that each raise a file to the same number are caught when the second lands. The
repository's instructions have feature branches reach dev by fast-forward, so the second branch is
replayed onto the first, and its revision then differs in structure from its new parent with an
equal `version`. The check does not itself enforce fast-forward landing.

**A claim pins the spec by CID.** `epr flow claim` records `spec:<CID>` beside `wording:` and
`declared-in:` on the commitment; `declared-in:` then holds the stations file's path and line.
Readers print the pin as `habit:<id>@<version>`. The CID is the pin, so a spec made on a branch
that did not land as it was is not taken for dev's spec of the same number: a pin that is not
among the specs derived from this tree's history is shown as `declared outside this tree's
history`. A pin of the same habit with a version below the current one is shown as `claimed
against @<n>`. A claim with no pin, made while its station was plan-declared, is shown as
`unpinned`. All three readings are information. Whether a claim is `stale` is decided by its
wording digest and by nothing else, and no reading of the pin refuses a fulfilment or an
acceptance.

A pin resolves by lookup: it is among the `Spec` records the projector has staged in the ledger
being read. The projector stages into the ledger of the checkout whose history it walked. So in
the main checkout a pin resolves once that checkout holds the revision and the projector has run
there. A branch that had to raise `version` again before landing (two branches on one number,
above) has a new spec CID, and a claim pinned to the old one keeps reading `declared outside this
tree's history`; the claimant may claim again with `--supersede` for a clean reading, and nothing
requires it.

A claim is made against a committed declaration. When the stations file differs from HEAD,
`epr flow claim` refuses for a station of that file and prints the cure, which is to commit the
file; a local commit needs no network. So every pin is the CID of a spec some revision holds. A
claim made from a branch that has not landed is recorded where station records are kept (the main
checkout's ledger, §8), and reads there as `declared outside this tree's history` until the
branch lands. A branch replayed before it lands keeps the same spec CID as long as the file's
content is the same, so the pin still resolves.

**Which version applies is the tree being read.** A reader takes the file from the checkout it
runs in and says which revision that is, or `uncommitted` when the file differs from HEAD. That
is not recency standing in for a declaration: the tree is the declaration, and a claim carries its
own pin so that a later tree does not rewrite what the claim was made against. How far one
checkout's tree can be trusted to be the published one is bounded by the parent plan's open
station `Flow-root` (derive only from the device's published head), which this design does not
redo.

## 6. Checks and order

- **`After:`** is the fabric's edge. `epr flow context` on a station names the stations it waits
  on and their state. A station with an unfulfilled predecessor is shown as waiting and is not
  refused: order is information for an agent choosing work.
- **`Checks:`** ids have two spellings, both identifiers the repository already uses to join a
  claim to its proof: `concern:<tag>`, the `@concern:` tag on an a2o scenario, and
  `gate:<project>`, a name under `gate.projects` in a `build-manifest.json`. `epr flow context`
  prints them with the command that runs each (`just test mesh <feature>`, `just gate <project>`).
  The derivation's own id `habit:<id>` (§4) is a third spelling that authors do not write; it
  stands for the `checks:` in the habit's atom.
- **Nothing in this design runs a check or makes `fulfill` wait on one.** A fulfilment still
  carries its evidence, and a reviewer still judges it. What changes for problem 4 of §1 is that a
  station's check has a name a reader can run and a verdict can cite. Deciding a station's state
  from a check's recorded result is left to a later design (§18).
- **`Verify:`** stays as the check in words, for what no machine check covers yet. A station with
  a `Verify:` and no `Checks:` is shown by `epr flow context` as checked by reading only.
- **Joining the red episode.** `flow/habits.rs` records each red episode as a `Commitment` to make
  the habit green. Reading that commitment as the promise on the `green` stage, and a red episode
  as a `Process` of the habit's spec, would complete the picture. It is not in the landings of
  §15: it has to be shown first that the episode commitment's bytes do not move.

## 7. Lineage

In the fabric, lineage between versions of a process is its `id`: `habit:<id>@2` and
`habit:<id>@3` are two record atoms of one process. What that does not say is which stage of
version 3 descends from which stage of version 2. A station declares that itself, with `Was:`.
No record is written for it. The reader derives the join from the declaration and the earlier
revisions (§4), so it can be rebuilt from the tree at any time.

**`Was:` is written at a station's birth and stays as written** (refusal 6 of §5). It names
stations that some revision declared live, the parent included: of this habit when written as a
name, of another when written `<habit>/<name>`. Refusal 7 keeps an entry that resolves to no such
station out of dev. Where one is read anyway (a revision made before the check, a branch), it is
shown as `unknown predecessor`.

A station that only ever existed on a plan line is not something `Was:` names. A named plan
station keeps its name when it is adopted (§8), so its address and records carry over with no
lineage needed. Positional records join a station only through the first slice's mapping ruling
(§7.2 there: one ruling per old intent, recorded under a clause of the steward's covenant).

**What a predecessor contributes is decided once, at the station's birth revision.** For a station
X born in revision r:

- X **continues** P when P is X's only `Was:` entry, P was live in r's parent and is in no list
  of its file at r, and no other station born in r, in any habit's file, names P. Then P's records are folded with X's
  as one station's history, and likewise through whatever P itself continued.
- In every other case X **descends from** each entry: that station's records, with whatever it
  had itself continued, are shown under X as history and are not folded into X's state.

Both readings depend only on r and its parent, so no later edit changes them.

| What the author did, in one revision | How it reads |
|---|---|
| Renamed P to X | X continues P |
| Split P into X and Y, P gone | X and Y descend from P |
| Merged P and Q into a new X | X descends from P and Q |
| Folded Q into an existing X | Q is retired with that reason; X is unchanged |
| Carved a new X out of P, P still live | X descends from P; P keeps its records, and reads `stale` if its words changed |
| Moved P to another habit as X (both files edited) | X continues `<habit>/P` |
| Declared X naming a retired or long-gone station | X descends from it |
| Mixed (X `Was: A, B`; Y `Was: A`; A and B gone) | X descends from A and B; Y descends from A |

- **Continuing carries state.** After a rename the name, which is inside the wording digest, has
  changed, so every carried claim reads `stale`. After a move to another habit that keeps the
  name and the words, the digest is the same and carried claims read as they did. The join is the reader's: the carried commitment stays on P's
  address and no record moves. X's history shows those records under `formerly <P>`. Staleness
  and its clearing are the first slice's (§6 there), unchanged: a registered session records a
  ruling note on the commitment with the new wording digest and a reason, and the session that
  reworded a station whose commitment was accepted does not clear it. Acceptance stays on one
  exact commitment (§7.5 there).
- **Descending carries no state**, because the records do not say which part of the old work
  answers which new station. The history is shown, under `descends from <P>`, so that a claimant
  can cite it.
- **Retiring** leaves a station's records readable under `retired: <reason>`. A claim still open
  on a retired station is listed in the habit's reconciliation as `claim on a retired station`.
  Nothing closes it automatically.
- **Promoting a draft carries nothing automatically.** A draft's id is its position, which is what
  made records orphan. The mapping ruling stays the only way a positional record joins a station.
- **A mapping follows its station.** The first slice specifies that a mapping is checked again
  on every read and followed only when its destination is a station declared now (§7.2 there).
  That verb and its reader were specified and not built, because they waited on the steward's
  clause (read on dev on 2026-12-10 by the session that built the first slice). The clause was
  granted that day for seven days (§17), and the same session is building them. Adoption moves no address, so
  a mapping made before or after it reads the same. After a rename the destination is no longer
  declared, and by the rule as specified every mapped record would drop from view. So the
  mapping reader is built with this rule from the start: it follows a mapping to the station
  that continues its destination, through any number of renames, and shows it as history under
  each station that descends from it, or under a retired one. Built before landing 3, it finds no lineage and follows only stations
  declared now; built after, it reads §7's lineage directly.
- **Cut-short history.** In a checkout that does not hold a station's birth revision, its lineage
  is shown as `unresolved` and nothing is folded.
- **A revision that does not parse** (possible in history made before the check, or on a branch)
  is passed over: the projector stages no spec for it, and the lineage reader compares the
  revisions on either side of it. Readers that pass over one say so, naming the revision.
- **An uncommitted file** is read as the next revision, not yet made. A station HEAD does not
  have is shown as `uncommitted`, is not claimable (§5), and its lineage is shown as it would be
  if the file were committed as it stands. A name that HEAD has live and the working tree has
  dropped reads by the §8 row for a removed name, with its successors taken from the working
  tree and the reading marked `uncommitted`. The projector stages nothing for it.
- **Verbs do the bookkeeping.** `epr flow station add | rename | split | merge | retire` edit the
  file, raise `version`, and print the lineage they declared. Editing the file by hand is equally
  valid; the check of §5 refuses what the verbs would not have written.

**Where the lineage is hashed.** `Was:` is inside the stations file's body, so the file
fingerprint and the revision that carries it cover it. It is not inside the `ProcessSpec`, because
`StageSpec` has two fields, `name` and `artifact_kind`. The fabric design asks for lineage inside
the hashed bytes of the record it belongs to, and for a stage that would be a field on
`StageSpec`. This is a gap in the fabric itself, and it is the same for a renamed stage of any
recipe. In mintable shape:

- chain: a process spec across versions
- between: `StageSpec` in version n → `StageSpec` in version n+1
- missing node: a stage's declared predecessor inside the spec's hashed bytes. Probe: two devices
  that hold only the two `ProcessSpec` record atoms agree which stage descends from which.
- current state: declared in the stations file and covered by its bytes; absent from the spec.

Closing it is a change to `elohim/epr-rea`. Read from `origin/dev` on 2026-12-10,
`elohim/holochain/build-manifest.json` lists `elohim/epr-rea/src/**` among its sources, so that
change selects an Edge build and its deploy, which needs the steward's word. It is left for the
steward (§17) and nothing in this design needs it. If it is taken up, an optional field that is
skipped when empty would be expected to leave existing specs' bytes as they are, as
`DepEdge.to_resource` was added; a test of the kind that pins `to_resource` would show it.

Considered and set aside, so nobody rebuilds it: a sealed dependency edge (`FlowRecord::Edge`) per
`Was:`. As read on dev on 2026-12-10, the edge reader recomputes an edge's upstream by reading its
`to` as a file under the repository root (`recompute_upstream` in `flow/edges.rs`), so an edge
between two station addresses reads as dangling. A stored edge would also be a second copy of what
the declaration says.

## 8. Plans, boxes and drafts

A plan tells the story: order of attack, journal, reasons. For a habit that has a stations file,
a plan declares nothing. Each checkbox line of a plan reads as one of the following. The habit of
a line is resolved as today (`stations()` in `flow/gaps.rs`): the line's `(serves <habit>)`
suffix, else the plan's frontmatter `serves:` when it names exactly one habit. A habit "has a
stations file" when the file exists, whether or not it parses. The rows are read from the top,
and the first that fits is the reading.

| The line | Its habit | The name, in that habit's stations file | Reads as |
|---|---|---|---|
| unnamed | any | | **draft**: a positional working item, as today |
| named | unresolved | | **unplaced**, as today |
| named | has no stations file | | **plan-declared**: the first slice's behaviour, unchanged |
| named | its file has a parse error | | `unreadable declaration`, with the error; not claimable |
| named | has a stations file | a live station | **reference** to that station |
| named | has a stations file | a retired station | `refers to a retired station` |
| named | has a stations file | removed in an earlier revision | `refers to <old>, now <successors>`, or `refers to <old>, since retired` |
| named | has a stations file | in no revision of the file and not in the working tree's | **proposal** |

`<successors>` are the stations born, naming the old name, in the revision that removed it, in
this habit's file or another's; where one of those was itself removed later, its successors by
the same rule take its place. A station carved from the old name earlier, or declared naming it
later, is not a successor. For a rename that is one station; for a split, several. A successor
that has since been retired is left out of the list. When none is left, the line reads `refers to
<old>, since retired`.

- **The switch is per habit.** Until a habit has a stations file, its plan-declared stations
  behave exactly as the first slice built them, including its rule for two lines that declare one
  name. A habit has a stations file from the moment the file is in the tree being read,
  committed or not. Refusal 10 of §5 requires the new file to hold every name its plans declared,
  live or retired with a reason, so no plan-declared station drops out of sight when the file
  lands. Nothing of the habit is claimable while its file is uncommitted or does not parse.
- **A reference** keeps its title and its place in the plan. When the plan line's title differs
  from the declared one, or the line has `@requires:` tags of its own that differ from the
  declared ones, the line is shown as `differs from the declaration`. The comparison sets aside
  the `(serves …)` suffix and leading whitespace. A line with no tags of its own is not compared
  on tags, and the plan's frontmatter `requires_env:` is not compared at all. The plan is not edited for the author. Any number of plans may refer to one
  station.
- **A proposal** can be discussed and reworded freely and is not claimable as a station.
  `epr flow context` prints the command that declares it. The placement budget counts it as it
  counts a draft.
- **A draft** is the author's working list, which the scope reconciler and the placement budget
  (the two readers of a plan's working items today) still read from plan lines.
- **Whether a station is on the plate is read from its declaration.** Today a station is off the
  plate when its plan sits in a `held/` tree or its resolved `requires_env` is unmet (`excludes`
  in `flow/scope.rs`: the station's own tags, else its document's). A stations file is in no
  `held/` tree and is not moved by `epr flow hold --scope`. So a declared station is off the plate
  exactly when its own tags, else the file's `requires_env:`, name a capability the substrate
  does not provide. The same function gives that answer with the stations file as the document.
  A reference line carries its station's requirement, and neither the plan's frontmatter nor the
  plan's place in a `held/` tree changes the station. The scope reconciler still moves a plan
  whose every line is blocked; that moves the story and leaves the station where it is. The
  placement budget counts a station once, at its declaration, and does not count reference lines.
  Parking a station for a reason other than a missing capability has no form here (§18).
- **A box is a rendering.** `epr flow fulfill` ticks every reference line to the station in the
  checkout where it runs, and no other kind of line. State is read from the ledger and not from a
  box.
- **The tick guard** keeps its rule for a reference line: a typed tick with no fulfilment record
  warns. A tick on a proposal warns that no station is declared. A tick on a line that reads
  `unreadable declaration`, `refers to a retired station` or `refers to <old>…` warns and names
  that reading. A tick on a draft or an unplaced line is not judged, as today.

**Adopting a plan's stations.** `epr flow station adopt <plan>` moves stations from plan lines
into their habits' stations files. For each it copies the name, the title and any `@requires:`
tags, carries the rest of the declaring paragraph (its lines after the first) as written, moves
the `Verify:` paragraph, and leaves the plan line in place as a reference. A file it
creates is at version 1; a file it adds to has its `version` raised by one for the run.

- **Adoption is per habit, and whole or not at all.** When a habit has no file, `adopt` creates
  it and adopts, in the same way, every station that any plan in the tree declares for that
  habit, not only the named plan's. That is what refusal 10 requires. If any one of that habit's
  stations is refused for a reason below, `adopt` writes nothing for the habit and prints every
  reason.
- **For a habit that already has a file**, `adopt` declares the plan's proposals for it, in the
  same way and under the same whole-or-nothing rule.
- **Reasons it refuses a habit:**
  - two plan lines declare one name for it, which derives no station under the first slice; the
    author first changes one of them in the plans;
  - the file already declares a name with different words;
  - the `**` that opens before a station's name has no partner on its own line, so the name's
    bold runs into the lines below and the file's form cannot say it;
  - a station comes from a plan in a `held/` tree and resolves no requirement, from its own tags
    or from that plan's frontmatter. Declared as it stands, it would come onto the plate.
- A name the file already declares with the same words is left as it is, and its claims are
  cleared as below. That is the path for a file that was made by hand.
- It does not rename.
- **The plan's requirement travels with each station.** A station with no tags of its own, in a
  plan whose frontmatter has `requires_env:`, is written with those capabilities as its own
  `@requires:` tags. A file can collect stations from plans with different requirements, so
  `adopt` does not write the file's `requires_env:`.
- **Adoption changes no station's requirement.** The plan grammar finds a tag anywhere on the
  line, inside a code span too; the file's grammar reads one only at the end (§3). So when a
  plan line's tag is inside a code span, `adopt` copies the line's words unchanged and also
  writes the capability as a trailing tag, handled as a tag it adds from frontmatter is. It
  lists each such station under a heading of its own, so the author can remove a tag the
  station only talked about. A tag in the middle of the line outside a code span is something
  the file cannot hold: `adopt` refuses the habit, and the author moves the tag to the end of
  the plan line. On 2026-12-11 the tree had 27 station lines with a tag: 26 trailing, one inside
  a code span and none of the last kind.
- **A reader of a stations file takes requirements from the parsed tags**, and not by searching
  the line's text as the plan grammar does. Otherwise a mention reads as a tag again.

The address is unchanged, so every station-identity record keeps its target.

One thing does change. The first slice's wording span is the whole declaring line after the
checkbox, so it includes the `(serves …)` suffix, which the stations file does not have
(confirmed in `wording_span` and `after_box` of `flow/gaps.rs` by the session that built them,
2026-12-10). A claim made before adoption would read `stale` for that reason alone. So `adopt`
compares the old and new words of each station with the suffix, each line's leading whitespace
and any tags it added from the plan's frontmatter set aside. "Different words" above means
different under this comparison.

**Where the name's bold closes is not words; the title's own bold is.** A plan bolds the name
alone (`**A** — title`), the name and title together (`**A — title**`), the name and part of the
title (`**A — title** and a note`), or nothing. The file's form bolds the name alone (§3). So
`adopt` rewrites each declaring line in one fixed way:

| The plan's line, after the checkbox | Written to the file |
|---|---|
| `**A** — X` or `A — X` | `- **A** — X` |
| `**A — X**`, with nothing after the close but whitespace, the suffix and tags | `- **A** — X` |
| `**A — X** Y`, with `Y` not empty | `- **A** — **X** Y` |

In the third form the bold marks where the title ends and a note begins, so it is kept: the
name's pair closes after the name and the title part gets a pair of its own, closing where the
old one closed. "The same words" is then one
test and no second normalisation: the file's line equals this rewriting of the plan's line,
byte for byte, with the suffix, leading whitespace and added tags set aside as above. A file
made by hand that left the title part of the third form unbolded reads as different words, and
`adopt` refuses the habit and says so.

*Which `**` closes the name.* A title can hold bold of its own, so the close is found by
pairing and not by counting. The rule is this one's own, and it is fixed with the rewriting:

- *A token* is a run of exactly two `*` outside a code span. A code span is a pair of backtick
  runs of equal length, matched left to right on the line; an unmatched run is literal. A run of
  stars of any other length is not a token and is copied.
- *Whether a token can open or close* is CommonMark's flanking test. A character counts as
  punctuation when it is ASCII punctuation or in `UNICODE_PUNCTUATION`
  (`elohim/eprfs/epr-cli/src/flow/station_verbs.rs`); every other character, a combining mark
  included, counts as a letter. No dependency is added for the full tables.
- *Tokens pair by a stack*, read left to right: one that can open is held, and one that can
  close pairs with the nearest held opener before it. The name's close is the token that pairs
  with the opener before the name.

So `**A — a **b** c** d` is written `- **A** — **a **b** c** d`, a `**` inside a glob in
backticks is passed over, and a bold that opens after the name's close and ends on a later line
of the paragraph is left where it stands.

The set of punctuation and the definition of a token are part of the rule and not an
approximation of another one. `adopt` applies the rewriting again each time a habit is adopted,
so a change to either can make a station that adopted cleanly read as different words. Whoever
changes them shows that no declaring line in the tree is rewritten differently, or keeps the old
reading for lines already adopted.

Measured on 2026-12-11 against a CommonMark parser (markdown-it-py) over the tree's 255
label-form lines: the same token on 253. The other two bold the name and title together around
a lone glob star (`pain/*`, `*_SECS`); a renderer pairs that star with half of the closing `**`
and shows no bold, and this rule reads the bold the author wrote.

*Every other byte is copied.* The rewriting moves the name's pair, adds the title's pair in the
third form, and removes the `(serves …)` suffix with the whitespace before it. Nothing else
changes: other `**`, the spaces between the line's own tags, and whitespace at the end of the
line, which is words (§3; two trailing spaces are a hard break). Tags that `adopt` adds from the
plan's frontmatter go before the line's trailing whitespace, each after one space.

Without the rewriting every line of the second and third forms would read as reworded by its
own adoption: 255 lines in the tree on 2026-12-11, 58 of them of the third form, by the count of
the session building `adopt`. The first wording of this rule, the same day, dropped the bold of
the third form; it was changed when that count showed the form is one line in four.

Clearing is a second step, because a claim is made against a committed declaration (§5). `adopt`
edits the files and stops. After that edit is committed, `epr flow station adopt <plan> --seal`
computes each station's digest from the committed file, and refuses if the file differs from
HEAD. For each standing claim it then clears the stale reading the way the first slice does: a
ruling note on the commitment carrying the new wording digest and the reason `adopted:
declaration moved, words unchanged`, under the registered session that runs it. For a commitment
that is already accepted it writes nothing and lists the commitment, for a session other than
the adopting one to clear, which keeps the first slice's rule in its strictest reading.

The file edits are made in the checkout where `adopt` runs. The rulings go to the ledger of the
checkout named by `--root`, as flow notes do; run from a landing worktree, that is the main
checkout, where station records are kept. How many claims are involved is read from that ledger
at the landing.

## 9. What the first slice built that is kept, and what changes

Kept as built: the address and the intent function; `stations::declared(root)` as the one lookup
readers use; the wording digest and `wording_verdict`, which applies `derive_verdict` to a claim's
sealed digest and the current span; the `declared-in:` and `wording:`
commitment slots; state computed from the ledger; the mapping ruling and its covenant authority;
legacy decided by links; reading other stores with provenance; `worktree-retire`; the tick guard.

Changed, for a habit that has a stations file. The code sites were listed by the session that
built the first slice, on 2026-12-10, and are named so the change is made in each:

| Site | First slice | This design |
|---|---|---|
| `stations::declared` | walks the recipe's `spec`, `plan` and `architecture-seed` documents | walks `.epr-meta` stations files; plan lines are classified by §8 |
| `gaps.rs` `stations()` | the habit of a declaring line | the habit of a reference or proposal line; the file names the habit of a declaration |
| the wording span in `stations.rs` | the plan paragraph and its first `Verify:` | the station's paragraph in the stations file, its `Checks:` and its `Verify:` (§5) |
| `fulfill.rs` `tick_station_line` | ticks the declaring line at `declared-in:` | ticks every reference line; `declared-in:` names the stations file |
| `station-tick-guard.mjs` | judges a tick on a line that declares a station | judges reference and proposal lines (§8) |
| `arrival.rs` (on dev since 1b757abc1e, 2026-12-10) | shows `address (path:line)` of the plan line; orders "next" by habit priority, then path and line | shows the stations file's path and line; "next" keeps its order (habit priority, then path, then line), which is now position in the stations file; from landing 6, stations whose predecessors are fulfilled come first. Unchanged: a generation whose owner is dead reads as a predecessor, the claim command carries `--supersede` (one per station, up to three), and stations off the plate are left out of the count and of "next" |
| `scope.rs` `Plate::excludes`, the placement budget | off the plate when the plan is in a `held/` tree or the resolved `requires_env` is unmet | the same function, with the stations file as the document (§8); a station is counted once, at its declaration |
| two lines declaring one name | derive neither | a parse error within one file; across plans, two references are ordinary |
| a new name | a new station | with `Was:`, a station that continues or descends from another (§7) |
| a station whose line is gone | reads `undeclared` | is retired with a reason, or continued, split or merged into stations born in the same revision; a plain removal is refused by the check (§5) |
| `claim.rs` | claims a station a plan line declares | also records the `spec:` pin, and refuses while the stations file is uncommitted |

Readers also gain labels to render: `proposal`, `unreadable declaration`, `uncommitted`,
`unknown check`, `unknown predecessor`, `differs from the
declaration`, `refers to <old>, now <successors>`, `refers to <old>, since retired`, `refers to
a retired station`, `checked by reading only`, `formerly`, `descends from`, `retired`,
`unresolved`, `unpinned`, `claimed against @<n>`, `declared outside this tree's history`.

## 10. The whole-shape test

The first slice asked, for each thing it introduced, "which existing primitive is this?" This
design asks the other question first: **what is a station in the model, and is every part of the
model present?**

| Part of the model | Primitive, as it exists on dev | Added by this design |
|---|---|---|
| Head | `Intent` as a function of `(habit, name)`; `habit_resource` | nothing |
| Declaration on the Knowledge plane | `ProcessSpec`, `StageSpec`, built by `to_process_spec()` | a second source of `Recipe` values: the stations file, at every revision in its history |
| Version | `ProcessSpec.version`, the record atom's CID | a `spec:` slot on the claim; the check of §5 |
| Fixed derivation | a recipe's stages and edges | a format version and a test that pins the derived CIDs (§4) |
| Wording version | the cite seal's digest and `derive_verdict` | `Checks:` joins the span |
| Which version applies | the tree being read | nothing; how far a checkout's tree is the published one is bounded by the open station `Flow-root` |
| Check | `EdgeSpec.validators`, `ValidatorRef` | the `Checks:` paragraph |
| Order | `EdgeSpec { from, to }` | the `After:` paragraph; the `red` and `green` stages |
| Lineage | one `id` across versions; every version a record atom that can be rebuilt | the `Was:` paragraph, fixed at a station's birth and read at its birth revision; no record |
| Instance | `Process { spec: PinnedRef, … }` | deferred (§6) |
| Promise, fulfilment, acceptance | `Commitment`, `FlowEvent`, the first slice's acceptance rules | nothing |
| State | a fold over the ledger | nothing |

No type is added to `elohim/epr-rea`, and none is changed. One file kind, four paragraph kinds,
one commitment slot, one check and one verb family are added in `epr-cli`, with a call to the
check from the preflight. The one place the fabric itself falls short is stage lineage inside
the spec's bytes, stated as a missing node in §7.

**A second missing node, stated and not built:** between a habit's process and the dev pipeline's
process (the recipe `elohim-dev-pipeline`, whose `plan` stage holds plan documents) there is no
declared edge saying "this plan is the narrative of these stations". A plan's `refines:` and
`serves:` carry it in frontmatter today. Probe: `epr flow walk` from a plan reaches the stations it
refers to. Current state: reachable through the reference lines of §8, not as a recipe edge.

## 11. Reading and arrival

- `epr flow context <habit atom>` lists the habit's stations with state, checks and lineage, and
  from landing 6 what each is waiting on. This is the probe the first slice named for its missing node.
- `epr flow context <plan>` lists the plan's lines by the classes of §8, each reference with the
  declared station's state.
- The arrival line being built on 2026-12-10 (a session's own open stations, the count unclaimed
  under the active habits and on the plate, the next by position in the stations file) reads
  the same lookup.
- A station's state is this device's reading. Records crossing between devices is the first
  slice's §14 and is not changed here.

## 12. Local-first reading

- **Alone, key on the device:** everything here works. The declaration is a file in the checkout,
  the ledger is local, and the verbs need no network. A station can be added, committed, claimed,
  fulfilled and reviewed offline. The revision travels with the next push; the records stay in
  this device's ledger.
- **Alone, key held by a doorway:** does not apply. These are development records made by a
  steward's own enrolled device and the agents working on it; no doorway signs them.
- **Alone, no key:** the declaration and the plans can be read. Nothing can be claimed, because a
  claim needs a registered actor.
- **Working version:** a plan's drafts and proposals are the author's working version. So is a
  stations file edited and not committed, which readers label `uncommitted` and against which
  nothing is claimed, and one committed and not yet pushed. The stations file at
  the device's published head is the published version.
- **Each kind of state:** a ticked box is what this checkout shows; a claim, a fulfilment and an
  acceptance are records; a station's declaration is published knowledge.
- **Arrivals:** a sibling device adds the records made there, once they cross (first slice §14).
  It learns which actor claimed what and when, within one steward's devices. When it is gone,
  every station still reads from this device's ledger.
- **Shown to the person:** the revision the declaration was read from; that state is this
  device's; and the labels of §9 wherever they apply.
- **Refusals:** reading the flow against the local-first red flags found none. Nothing in it
  waits on a server.
- **Stands as is:** the device-local ledger and the tree as the source of declarations.

Back-fill check: with every doorway deleted, the device runs all of it. With the laptop closed
mid-change and reopened offline, the file edit and any appended records are there. The first thing
that waits on someone else is acceptance, which is the steward's and cannot be prepared alone.

## 13. P2P design gate

### Entity: stations file, and the `ProcessSpec` derived from it
- **Classification**: not a DHT entity today. It is Knowledge-plane content whose source of truth
  is the repository tree; the fabric design places its graduated home as an EPR atom with standing
  through `Mishpat::Precedent`. Nothing here moves it there.
- **Justification**: the system would be wrong if a station's declaration changed silently. On
  this floor the repository's history and the check of §5 are what a reader has against that.
- **Head-plane cost budget**: no DHT head. In the ledger, one `Spec` record per habit per version,
  for habits that declare stations: 71 habits were in the register on 2026-12-09; a few versions
  each a year is an estimate, giving hundreds of records a year at most. The projector adds one
  history walk over the stations files, of the kind the habit register already makes.
- **Network stakes**: development tooling on a steward's devices; no stage-priced cost.
- **Content address strategy**: a head named by a slug (`habit:<id>` and a stage name) with
  content-derived versions (the `ProcessSpec` CID). The slug is justified because a station has to
  be nameable before any content exists and across every version; claims pin the CID.
- **Source of truth**: the repository tree at the revision read.
- **Integrity zome and DNA-hash class**: none. DNA-hash-neutral; no zome is touched.
- **Coordinator zome, projections, HTTP route**: none. No route, table or sync message is added.
- **Anti-pattern check**: no UUID, no route-first design, no CID stored as a foreign key. The one
  slug is justified above.
- **SDO/RWA test**: the worst holder of the ledger sees which actor claimed, fulfilled and
  reviewed which station, and when. That is an activity ledger, held by the holon it describes
  (one steward's devices), and it crosses only between that steward's admitted devices (boundary
  2). The declaration itself is public within the repository's reach.

### Entity: station lineage
- **Classification**: an attribute of a declared station, carried in the stations file. No record
  of its own; the reader derives it from the file and its earlier revisions.
- **Source of truth**: the file's `Was:` paragraph at the revision read.

### Entity: claims, fulfilments, acceptances
- Unchanged from the first slice: existing `Commitment` and `FlowEvent` records by registered
  actors, in the device-local ledger. A claim gains one slot.

### Decision points introduced (concern canon)
Five, each a pure function of the tree and its history that reports what it read: the parse
verdict of a stations file (§3); the check's ten refusals (§5); the class of a plan line (§8);
continues or descends from (§7); `differs from the declaration` (§8). The concern canon is the
repository's list of recurring failure classes that a new decision point answers one by one
(`.claude/epr-meta/policies.yaml` and `concerns.yaml`), and each point is then registered in its
crate's `seam-registry.yaml`. Each point's answers and row are written in the landing that
builds it (§15): the parse verdict in landing 1, the refusals in landing 2, the other three in
landing 3. This document does not claim them answered.

### Design constraints discovered
- The parent plan's open station `Flow-root` bounds how far "which version applies" can be
  trusted: until it lands, a stale checkout reads a stale declaration and says which revision.
- A stations file under a crate's directory is expected to be inside that crate's gate closure,
  as a habit atom is. Which gates an edit re-keys is measured at the migration landing.

## 14. Release cost

Measured on the candidate head before each landing, as the first slice did, and not assumed. What
is known on 2026-12-10:

- No type in `elohim/epr-rea` changes. Read from `origin/dev`, that crate's sources are in the
  watch lists of the eprfs, ark, bridge and Edge manifests, so a change there would select an Edge
  build and its deploy. This design needs none.
- The code is in `elohim/eprfs/epr-cli/src/flow/`, with one call added under
  `genesis/orchestrator/`. The first slice measured on 2026-12-08 that paths there select
  `elohim-eprfs`, `elohim-orchestrator` and the two bridges, and not `elohim-edge`; that is its
  measurement and is repeated on each candidate head. A change under `genesis/orchestrator/` is
  gate governance and lands in its own change.
- Adoption moves `Verify:` paragraphs out of the two plans. If the preflight's `doc-cut` check
  reports a cut, the adoption revisions carry `[doc:cut]` with that reason.

## 15. Landings

Written as prose, because a checkbox in a spec is derived as claimable work. The design is
accepted (§17); the stations for this work are declared by the session that builds it, in its
own plan.

1. **Grammar and derivation.** The concern-canon answers and registry row for the parse verdict.
   The parser for the stations file with its errors; the derivation of §4, `red` and
   `green` included, with the test of §4 over its fixture shapes, so format version 1 is
   complete from the start. Nothing reads it yet.
2. **The check.** `epr flow station check` with the ten refusals of §5, and its call from the
   preflight (the orchestrator part in its own change). It is in place before any stations file
   exists. Until landing 3 a stations file would be checked and not read: its habit's plan lines
   keep reading as plan-declared.
3. **The switch.** Everything a reader needs, in one landing, so that no file is read by half a
   reader:
   - the projector stages a spec for every revision of every stations file;
   - `stations::declared` reads the files and classifies plan lines by all rows of §8, with
     plan-declared stations unchanged for habits that have no file;
   - the lineage reader of §7 (continues, descends from, retired, `unresolved`);
   - the wording span, `fulfill`'s tick, the tick guard and the arrival line's pointer, as in §9;
   - the plate reading of §8 for a declared station, in the arrival line, the scope reconciler and
     the placement budget;
   - the `spec:` pin on a claim and the refusal on an uncommitted file, with the readings
     `unpinned`, `claimed against @<n>` and `declared outside this tree's history`;
   - `Checks:` printed with their commands, and `checked by reading only`;
   - the verbs `add` and `adopt`.
4. **Adopt the two plans.** `adopt` on the carry plan and the parent plan, into the stations files
   of the habits they serve. On dev on 2026-12-10 the carry plan has 11 named stations and the
   parent plan 33; the count is read again at the landing. Adoption is per habit, so it also
   takes the stations that any other plan declares for those habits and edits those plans; the
   landing lists them, and §14's note on `doc-cut` applies to each. Checked by reading the same intent CIDs
   before and after, and the rulings `adopt` wrote and listed.
5. **Lineage verbs.** `rename`, `split`, `merge` and `retire`. `merge` makes a new station from
   several; folding one into a station that stays is `retire` with that reason (§7's table). Until then the same edits are made
   by hand, and the check and the reader already handle them.
6. **Order in the readers.** Waiting-on in `epr flow context`, and "next" in the arrival line by
   fulfilled predecessors. A predecessor counts once its state reads fulfilled or accepted. Until then `After:` is in the spec and readers do not use it.

Beside these, and not one of them: the mapping verb and its reader (first slice §7.2) are that
slice's work. They are built by the same session under the seven-day clause, before or after
landing 3 (§7), and landing 4 does not wait on them.

Later, each with its own check first: the plan-declared path is removed once `epr flow context`
reports no plan-declared station on dev; the red episode as a `Process` (§6).

Each landing re-runs the preflight's `fleet-roll` and `doc-cut` checks on its candidate head and
records what they print.

## 16. Verification

- **Story first.** The first slice's a2o story for station identity gains scenes: a station
  declared in the habit's stations file is listed by `epr flow context` on the habit; a renamed
  station shows its records as `formerly` and `stale`; a split shows the old records as history; a
  plan line naming an undeclared station reads `proposal`; a structure change without a version,
  and a name dropped without a reason, are each refused in seconds.
- **Identity is unmoved.** For every station in the two plans, the intent CID read before
  adoption equals the one read after. `intent_for` takes the habit and the name and nothing from
  the spec, which is why this is expected; the test is what shows it.
- **Two devices.** A change to what the preflight refuses is run on a second device before it is
  called met: the check and `epr flow context` on ethosengine as well as on shem, the steward's
  two devices in use.
- **Rung.** Code climbs to its gate and a technical-review verdict; this document climbs to a
  blind read and sealed cites (§19).

## 17. For the steward to decide

**Ruled on 2026-12-10.** The steward answered each decision in the session that built the first
slice, which reported his choices here; he then told this session that implementation was
starting. The choices below are as relayed. The covenant clause for decision 3 is recorded in
that session's covenant and is not cited here. In his choices:

| Decision | Ruling |
|---|---|
| 1, the seat | "Separate .stations.md": the stations file of §3 |
| 2, boxes | "Keep as rendering": §8 as written |
| 3, the nine ticked carry stations | "Grant, valid 7 days": a covenant clause for the mapping ruling, recorded by the session that will write the mappings |
| 4, order of work | "This design first" |
| 5, stage lineage in the fabric | "In the stations file": no change to `elohim/epr-rea` |

On 1 he first asked whether HTML should replace markdown with frontmatter as the authored form.
The answer given is at the end of this section. The decisions are kept below as they were put.

1. **The seat.** A stations file beside the habit (proposed, §3), or `stations:` in the habit's
   own frontmatter.
2. **Boxes.** Plans keep ticked boxes as a rendering (proposed, §8), or boxes go from plans
   altogether and state is read only from `epr flow context`.
3. **The nine ticked carry stations.** Nine of the carry plan's boxes were ticked before stations
   had addresses, so their records are positional. Joining them to stations needs the mapping
   ruling of the first slice, which is recorded under a clause of the steward's covenant. When
   this was put, that clause was owed. This design does not replace it.
4. **Order of work.** This design before, after or together with the first slice's §14 (one store
   for each repository, and records that cross devices). They touch different code; §14 is the
   larger.
5. **Stage lineage in the fabric.** Leave it declared in the stations file (proposed), or add an
   optional predecessor field to `StageSpec` in `elohim/epr-rea`, which selects an Edge build and
   needs the steward's word for the roll (§7).

**On the authored form (decision 1).** The proposal stays markdown with frontmatter, for reasons
that hold whichever form is fashionable:

- What is identified does not depend on the form. The address is the habit's id and the station's
  name; the spec CID is over the derived `ProcessSpec`. A later form is a new
  `epr-stations-version` whose derivation yields the same specs from the same stations, so
  addresses, records and pins stay as they are. Only wording digests, which are over the authored
  words, would need one clearing round of the kind `adopt` does.
- The file is authored by hand and by agents and reviewed as a line diff in git. The strictness
  comes from the grammar and refusal 1, whatever the container.
- The habit atom beside it, and every governed surface the resolver, the cite tools and the
  habit projector read, is markdown with frontmatter. A second authored form is a second parser
  in each.
- HTML fits a generated view of a habit's process (stations, order, state, lineage), which any
  reader can render from the spec and the ledger.

So the choice is cheap to revisit and nothing in §4 to §8 hangs on it.

## 18. Not decided here

- Parking one station for a reason other than a missing capability (§8). Today that is done by
  moving its plan to a `held/` tree by hand, which the scope reconciler reports as an anomaly. A
  habit as a whole is parked by its `active` flag in the register; a station that will not be
  done is retired.
- Records crossing between devices, and one store for each repository (first slice §14).
- Deciding a station's state from a check's recorded result (§6).
- Whether a habit with no stations should have a process spec. Nothing here requires a stations
  file for it.
- Declaring the edge between a plan and the stations it narrates as a recipe edge (§10).
- Renaming a habit's id. Every station address includes it, so a rename moves every address.
  Nothing here handles that; refusal 9 covers only removing the file while the atom stays.

## 19. Review record

- **2026-12-10, the session that built the first slice** (by message). Corrected §1: the carry
  plan's `F3` rename orphaned no record, because those lines had declared no station; its old
  records are positional. Listed the code sites of §9 that read a plan line as the declaration.
  Confirmed that the wording span includes the `(serves …)` suffix and any `@requires:` tags (§8).
  Noted that the mapping ruling survives only while the address stays a function of the habit and
  the name, which it does.
- **2026-12-10, blind read, round 1: revise.** Lineage could not express its own example and left
  cases open. The version rule had no defined bytes or baseline. The habit's `checks:` and a later
  `green` stage could change a spec with no version. A root station's checks had no edge. Two
  projectors were conflated. The landing order emptied the source before filling it. The document
  was rewritten: §4 fixes the derivation with `red` and `green`, §5 defines the hashes and the
  check, §7 states lineage as one rule, §8 makes the switch per habit.
- **2026-12-10, blind read, round 2, by a fresh reader: revise.** It ran constructed cases through
  the rules. §4's derivation closed on all five shapes it tried. Three rules did not close, and
  were changed. Lineage read "in the tree being read" flipped from descends to continues when a
  sibling was retired or a `Was:` trimmed: it is now decided once, at the station's birth
  revision, and `Was:` is fixed at birth (refusal 6). A plan line naming a split-away station read
  as a proposal whose declaration the check then refused: §8 has a row for removed names and
  defines successors. The check's inputs were understated and a file could be deleted or made by
  hand around it: §5 names what each refusal reads and adds refusals 7 and 8. Also taken: §4's
  output is the contract, pinned by a test; a file with a parse error has a stated reading;
  landing 3 carries the whole reader so no landing renders half a case; `adopt` says what it
  writes, under which rule and into which ledger. Its minor findings are corrected in place.
- **2026-12-10, blind read, round 3, by a fresh reader: a narrow revise.** §4's derivation closed
  on every shape, and lineage gave one answer in every row of §7's table. Two findings would have
  produced a wrong implementation and are corrected: refusal 6 as worded refused retiring,
  renaming or splitting any station that had a `Was:` (it now applies only to a station live in
  both revisions), and the successors of a removed name took in stations carved from it earlier
  (they are now the stations born in the removing revision). Four gaps left decisions to the
  implementer and are now stated: `adopt` is per habit and says what it does with other plans and
  with two lines on one name; a claim needs a committed declaration, and a pin from an unlanded
  branch has a reading; the projector follows a file by habit id; `differs from the declaration`
  uses `adopt`'s comparison. Refusals 7 and 8 were added (a `Was:` that names nothing; a retired
  entry removed), and the smaller points are corrected in place.
- **2026-12-10, the session that built the first slice, after its arrival line landed** (by
  message). Asked what holds a station once nothing of it sits in a `held/` tree, since its
  arrival line leaves out held and out-of-scope stations. Answered in §3 (`requires_env:` on the
  file), §8 (the plate is read from the declaration; `adopt` carries a plan's requirement) and
  §9. Corrected §9's arrival row to what landed. Asked whether the mapping ruling depends on
  adoption: it does not, because adoption moves no address (§8).
- **2026-12-10, blind read, round 4, by a fresh reader, after the design was accepted: a narrow
  revise.** It found the derivation, refusals 2 to 9 and the lineage rule closed. It found that
  landing 1 could not be built without guessing §3's line grammar, and that a test holding only
  CIDs would freeze whichever guess was made. §3 now has an exact grammar that agrees with the
  scanners already reading plan lines, and §4's test holds each expected spec written out by
  hand. Three later rules would have produced wrong implementations and are corrected: refusal
  10 reads the parent's tree; a reference line is not compared on tags it does not have, so
  adoption does not leave every line reading `differs from the declaration`; `adopt` is whole or
  not at all for a habit, and its clearing rulings are a second step after the commit. Also
  stated: how an uncommitted file and a revision that does not parse are read; that a pin
  resolves by lookup in the ledger and is information only; that the mapping verb is the first
  slice's work and sits beside the landings. The grammar was sent to the implementer of landing
  1 before this revision was committed.
- **2026-12-11, the implementer of landing 1** (its report's "Grammar decisions", 23 items, by
  way of the session that built the first slice). None departed from the grammar it was sent.
  Twenty-one are taken into §3 as built. Two were tightened at the author's request before the
  landing, because each let a line that changes the spec or the lineage be read as prose: a
  pasted plan checkbox line, and an `After:`, `Checks:` or `Was:` line with no blank line above
  it.
- **2026-12-11, reading the brief for landing 2.** Three points of §5 were made explicit before
  the check was built: the check also reads a revision that removes or moves a habit's atom, and
  refuses under 1 a file left without one; the history that 2, 5 and 7 read starts at the first
  revision; and a station that a `held/` plan declares is required by 10.
- **2026-12-11, the implementer of landing 2** (its report's concerns 1 to 3). A rename-back is
  refused under both 4 and 5, and §5 now says a revision may be refused under several numbers.
  Removing a habit with its file was refused for every station by 4 and 8; §5 now judges it by 4
  alone. The preflight is called before gate selection, and is red when it cannot run on a range
  that has something to judge.
- **2026-12-11, the code review of landing 2.** Two decisions of the implementer were disputed
  and are kept, and §5 now states both: a revision is compared with the last declaration that
  loaded, and a history cut short refuses only a range that has something to judge.
- **2026-12-11, the second round of landing 2.** One gap, found by the session building it:
  refusal 10 never judged a file created unable to load and then repaired. §5 now reads
  "creates" as the first revision at which the file loads.
- **2026-12-11, the third round of landing 2.** The code review found that a lossy decode let
  two directories collide. The session building the check ruled it and §5 records the ruling:
  paths are compared byte for byte, and one that is not valid UTF-8 refuses under 1. A fourth
  read found two more ways through, so the rule is stated once for every changed path and every
  path under the plan roots.
- **2026-12-11, building landing 4.** `adopt` met plan lines that bold the name and title
  together. §8 now says the pair of `**` around the name, and where it closes, is not words,
  and that a bold which closes part-way through the title is kept on the title. The review of
  that code added three things §8 now states: the close is found by pairing, every byte the
  rewriting does not name is copied, and the declaring paragraph travels whole. Its last review
  and a comparison with a CommonMark parser fixed what a token is: two stars outside a code
  span, with a stated set of punctuation. Its dry run met one plan line that mentions a
  `@requires:` tag inside a code span, which the plan grammar reads as the station's own. §3 now
  reads such a mention as words, and §8 has `adopt` carry the requirement the plan resolved.
- **Closed by the author's judgment after four reads.** Each round's findings were narrower than
  the last, and the third and fourth asked for sentences and not sections. The revision after
  the fourth read has not itself been read blind; the implementer's first act on a landing is to
  read the section it builds and report anything that still has to be guessed.

## Stations this design is carried by

The model is built (section 9's sites; stations files exist under each habit's `.epr-meta`). The one stage still owed by section 8's tick guard is its move from warn to refuse, declared below; the catch-up's open edges are rows of `genesis/data/timeline/backlog/plan-ledger-drift-catchup-followups.md`.

- [ ] **Tick-guard-refuse — the station tick guard refuses a ticked reference line that no fulfilment backs, once crossed station records have their live proof between the steward's devices** (serves acts-attributed-to-participants)

- [ ] **Plan-declared-retired — the plan-declared reading is removed from the station reader once epr flow context reports no plan-declared station on dev** (serves sprint-lands-each-closure-once)

- [ ] **Red-episode-process — a habit's red episode reads as a Process of its habit's spec, with its episode commitment as the promise on the green stage** (serves sprint-lands-each-closure-once)
