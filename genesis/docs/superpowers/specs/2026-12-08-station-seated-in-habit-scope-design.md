---
title: "A station is seated in its habit's scope: identity that survives every edit to a plan"
id: station-seated-in-habit-scope-design
status: Draft
class: process-meta
date: 2026-12-08
steward: human:matthew
context-tier: disclosed
topic:
  - valueflow
  - plan-stations
  - station-identity
  - epr-flow
serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]
graduation-trigger: >-
  Any of these edits to a plan leaves `epr flow context` showing the same claims, fulfilments,
  reviews and acceptances for every station it declares: append a journal section, tick a box,
  insert a station above, reword another station, or move the plan to held/ and back. A ticked
  station walks claim, fulfil, verdict, appointment and acceptance to an established acceptance.
cites:
  - genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md
  - "unattended-gate-carry-plan | Unattended gate carry under a steward grant | sha256:b8228ab515606cb9 | path: genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "native-dev-tooling-over-peers-plan | Native developer CI/CD over peers | sha256:1455a29677956d18 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "epr-rea-valueflow-fabric | EPR-REA ValueFlow Fabric | sha256:1cec32527dbff6d7 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
---

# A station is seated in its habit's scope

## 1. Why

On 2026-12-08 the ledger had lost the CI/CD plans' progress. The carry plan's text ticked 9 of its
11 stations, while `epr flow context` on it read **0 items**. The parent plan ticked 8 of 33, with
**0 fulfilled and 0 accepted**. The same drift was filed on 2026-06-10. The causes and the evidence
are in the backlog entry this design cites. In short:

- **Identity.** A station's Intent is minted under the CID of the whole plan body
  (`flow/project.rs:983,992`). Its id is its position (`flow/gaps.rs:179`), and its state is
  hashed into it (`project.rs:1008`). So every edit, tick or insertion re-mints every station and
  orphans what was recorded against it.
- **Unacceptable claims.** A ticked box mints a commitment from `tool:decompose-claim`. Acceptance
  needs a registered actor claim equal to the provider (`flow/acceptance.rs:111,157`), and
  `epr actor claim` registers only `agent:` and `human:`. So a tick can never be accepted.
- **Split stores.** Each checkout has its own store (`epr-rea/src/store.rs:301`;
  `flow/mod.rs:2873` starts the root at `.`). X1's approving review lives only in a worktree's
  store.
- **No re-projection.** Nothing re-projects a plan after it lands.

The root is that **a declaration was stored as a desire**. A station is a named point with a check,
which belongs to the recipe (Knowledge) plane. It was rebuilt from prose on every projection as an
Intent (Plan plane) whose identity was the prose itself.

**What this slice promises.** Any edit to a plan keeps the records of every station it declares,
a ticked station can be claimed, fulfilled, reviewed and accepted, and no worktree's records are
lost when pool cleanup removes it (§7.1). Work done in a worktree is visible in the main checkout
with its origin, and the steward accepts it in the main checkout without merging stores. It does
**not** merge a worktree's records into the main ledger: they stay "in worktree <name>" or "in
retired <name>" for good, and the habit register and reconciliation do not count them until §14. One store per repository, and records crossing between
devices, need a design of their own (§14), because two independent reviews found that the store
boundary reaches well past the flow verbs.

## 2. The ruling and the agreed decisions

The steward, 2026-12-08: "I agree the epr-meta scope is the seat of the station." Station records
"should all cross between devices... unless there was some intentional compartmentalizing". And:
"we want to make sure our plans are coherent with the trajectory we're on, and reuse our system
primitives at their most fundamental levels."

Two seats settled decisions D1–D7 and Q1–Q3 on 2026-12-08: Shem sessions 0e8227cb (Fable) and
ebb99316 (Opus). They are recorded in the backlog entry's section "Design decisions agreed
2026-12-08", as amended the same day by the independent review. This design carries them out and
holds itself to the steward's last sentence through one test: **for each thing introduced, name the
existing primitive it is. Where none fits, name the missing node, and add no kind, no register and
no id scheme without saying so.** Section 9 is that test.

## 3. Planes

| record | plane | primitive |
|---|---|---|
| station declaration (named checkbox line, `(serves habit)`) | recipe (Knowledge) | shaped as a `StageSpec` reference of a `ProcessSpec` whose id is `habit:<id>`; not minted as a spec in this slice (§9, missing node) |
| station Intent | plan | `Intent`, minted by `tool:decompose` |
| claim | plan | `Commitment` by a registered actor (`epr flow claim --session`) |
| fulfilment, verdict, appointment, acceptance | observation | `FlowEvent` (existing verbs) |
| mapping of an old record to its station | observation | `FlowEvent` run-note, kind ruling (§7) |
| clearing a stale wording | observation | `FlowEvent` run-note, kind ruling (§6) |

## 4. Identity

A station's Intent is:

```
Intent {
  action: Produce,
  resource_spec: { classified_as: ["station", "<habit>/<name>"], quantity: None },
  in_scope_of: habit_resource(<habit>),      // flow/habits.rs:67-72
  raised_by: "tool:decompose",
}
```

- `habit_resource(id)` already exists. It is `atom_cid(PinnedRef { id: "habit:<id>", version: 1 })`,
  documented as "the habit as a resource and a scope", and the red-mass commitments use it today.
  The habit is spelled as `registers::claim_habit` spells it (`flow/registers.rs:76`): a bare id
  for this repository, `<gitlink-path>#<id>` for a habit a committed gitlink pins.
- Nothing else enters the bytes: no document, no path, no position, no state. So appending to a
  plan, ticking a box, inserting a station, rewording another station or moving the file mints
  the same CID. Two devices reading the same declaration mint the same CID without exchanging it.
- **Bare ids are repository-relative.** Two repositories with the same bare habit id and station
  name mint identical bytes. That is harmless while each repository's records stay in that
  repository's stores, which is true in this slice. Crossing must bind each record to a verified
  repository before joining it (§14).
- **On the trajectory.** `PinnedRef { id: "habit:<id>", version: 1 }` is already a pinned recipe
  reference. When habit atoms declare their own stations (backlog
  `agentic-harness-borrows-backlog` row 22) and a `ProcessSpec` with id `habit:<id>` is minted,
  every station's scope CID is unchanged. The slice sits on that path, not beside it.
- A name is unique within its habit. If two lines declare one name under one habit, neither is
  minted, and the reading reports both lines (Q1). The case exists today: the carry plan's `F3`
  (line 36) and the parent plan's `F3` (line 494) both serve `sprint-lands-each-closure-once`. The
  carry plan is renamed once identity has landed.

## 5. What is a station

`gaps::decompose` stays as it is. It is the working list that the scope reconciler and the
placement budget read. A new `gaps::stations(text, frontmatter)` returns only **named** lines:

- **Name:** the token before the first ` — ` (space, em dash, space) on a checkbox line, with
  `**` stripped, whether the bold closes before the dash or after the whole title. The grammar is
  `- [ ] **?<Name>**? — <title>…`, where `<Name>` matches `[A-Za-z0-9][A-Za-z0-9.-]*`. The two
  plans in use bold differently, and both give the same kind of name:
  - carry plan: `- [x] **X1** — Use one machinery…` gives `X1`;
  - parent plan: `- [ ] **A — eprfs-core slice 4 is what the gate keys on…** (serves push-gate-pays-once)`
    gives `A`.

  A title is never part of the name, so rewording a title cannot move the address. All 11 carry
  names and all 33 parent names match (checked by the independent review). Tests pin this on real
  lines copied from both plans. The parent's names are short (A to F6), so collisions under one
  habit are likely, and refusing both is still the rule.
- **Habit:** the line's `(serves <habit>)` suffix, which every one of the parent plan's 33 stations
  already carries and none of the carry plan's 11 yet does. A plan whose frontmatter `serves:`
  names exactly one habit lends it to lines without a suffix. There is one spelling for this; a
  second would repeat the drift. The suffix has its own small parser, because
  `env_scope::requires_tags` (`flow/env_scope.rs:104`) stops at `/` and `#`, and both are
  significant in `<gitlink-path>#<id>`. The parsed text is then resolved by
  `registers::claim_habit`, and a qualified suffix is tested through both.
- A named line that cannot be placed under exactly one habit is not minted as a station, and is
  reported by path and line.
- **A checkbox with no name keeps today's behaviour, unchanged.** It is still a positional working
  item (`<slug>#n`), minted and read exactly as before this design. That includes documents known
  only through the gap-items store: 61 of them, with 649 items, on 2026-12-09. Context labels such
  an item `unnamed`, with the hint that naming it (`**<Name>** — `) keeps its records through
  edits. A claim on an unnamed item prints one warning line: its records will not survive an edit
  to the document, and naming the line makes it a station. Nothing is refused. Naming is the
  steward's choice, line by line.
- **Naming a line does not carry its old positional records.** A `<slug>#n` id cannot tell lines
  apart once lines are inserted, and a live plan and its held copy share a slug. So the records of
  a line that is now named stay exactly as they read before: live on an unnamed line, or orphaned
  in historical candidates. They join the station only through an explicit mapping (§7.2).
  (Found by the code review of the first implementation, 2026-12-09.) This design changes only named lines;
  making every unnamed item vanish from context would trade one drift for a larger one (found by
  the first implementation, 2026-12-09).
- `context/actionable.rs:74-78` reads `serves` as a scalar, but a list such as `serves: [a, b]`
  lands in `fm.lists`, so every list plan falls back to the first habit. This is fixed here.

**A station whose line is gone (Q2)** stays in the ledger by its identity. The reader that already
lists orphans, `reconciliation.rs:215` `historical_candidates`, is extended so it reads such a
station as `undeclared`, naming the path from its newest claim's `declared-in:` slot (§8). A
station that was never claimed and whose line is gone has no records and no path, so nothing is
shown for it, and nothing is lost. It is not actionable, and its records stand. Retiring a station is an
explicit ruling note with a reason. No second orphan reader is added.

**One declaration lookup.** Every reader that asks "which stations exist" uses one function,
`stations::declared(root)`. It walks the same inputs the projector walks, the recipe's `spec`,
`plan` and `architecture-seed` stages (`project.rs:248`). The recipe's globs are literal and do
not reach `held/` (`.claude/epr-meta/recipes.yaml:38`), so the walk adds each held directory the
scope mover pairs with a live one (`flow/scope.rs:47` `ZONES`). A path reached by two recipes is
read once before collisions are checked. Its readers:
- context, walk and participation;
- `epr flow ledger <plan>`, which today filters by the document body's scope (`ledger.rs:112`) and
  would hide station claims;
- the immutable view capture, which selects evidence by the document body's scope
  (`view/evidence.rs:52`) and would omit a station's records;
- the collision check and the tick guard.

Today `participate.rs:784` enumerates stored intents, so it would miss a station nobody has
claimed, and `context/actionable.rs:116` joins on positional ids and can lose a per-line
`@requires:` blocker. Each is moved onto the lookup in the first landing. Parsing is cheap: the
ten-minute cost of today's projection is in minting and writing, not reading.

## 6. State and wording

- **No state in the intent.** `mint_station` stops minting `tool:decompose-claim` commitments
  (D7: a tool may mint an intent, which is never accepted; a tool never mints a commitment or a
  fulfilment). The state shown is computed from the ledger:
  - open;
  - claimed: a standing claim exists;
  - fulfilled: a fulfilment by a registered actor exists;
  - accepted: an established acceptance exists.

  Today `reconciliation.rs:285` and `context.rs:184,358` copy slot 0 instead.
- **The box (D4, Q3)** means one thing only: fulfilled by a registered actor. `epr flow fulfill`
  writes `[x]` on the station's line in the checkout where the verb runs, and nowhere else. A line
  it cannot find is reported, and the record still stands. Acceptance is read from
  `epr flow context`. No second mark goes in the prose.
- **Typed ticks.** A check in the preflight family, `genesis/orchestrator/station-tick-guard.mjs`,
  has the shape of `doc-cut-guard.mjs` and is wired through `gate-preflight.mjs` as `--doc-cut` is.
  - It judges only the ticks the pushed commits add, and names the station and
    `epr flow fulfill --on <habit>/<name> …`. Its message reads "a box means fulfilled by a
    registered actor".
  - **It is WARN only in this slice.** Until records cross (§14), it cannot tell "no record" from
    "a record on a sibling or in another store". It is a knob,
    `GATE_STATION_TICK=warn|off`, defaulting to `warn`. A `refuse` setting is added by the §14
    design once crossing is proven on two devices.
  - It is not a second detector of plan state: it reads `stations()` (through `epr`) and the
    ledger.
  - It lands apart from the epr change. A change under `genesis/orchestrator/` is
    gate-governance and refuses reuse, so it lands in its own change (§13).
- **Reword (D5).** `epr flow claim` records `wording:<short digest>` on the commitment.
  - **The digest** is the cite seal's short form, `BlobCid::compute_raw(canonical_body(span))
    .short_fingerprint()`. That is the computation inside `flow/cites.rs:964` `fingerprint_of`,
    applied to the span and not to the whole file (`fingerprint_of(path)` hashes the file).
  - **Its span is the declaration and its check, and nothing else:**
    1. the station's own paragraph: from just after `- [ ] ` / `- [x] ` to the first blank line,
       the next checkbox line, or the next heading;
    2. the first paragraph that opens with `Verify:` (optionally bold, at any indent) after it and
       before the next station declaration or heading, if there is one.

    `State:` paragraphs, journal entries, progress notes and other prose are outside the span.
    Edge cases, as built and ruled 2026-12-09:
    - the station paragraph stops at a blank line or a heading;
    - the search for `Verify:` stops at the next named checkbox or heading;
    - `Verify:` counts only when it opens a paragraph. The
    parent plan has 30 `Verify:` paragraphs, all at column zero (e.g. lines 421–431). The carry plan
    has none, and its progress is a running journal below the station list (lines 38–98). An
    indentation rule would miss the first, and a "to the next station" rule would absorb the
    second; this rule does neither.
  - The box character is outside the span, so the fulfil verb's own tick never marks a claim stale.
    An edit to a neighbouring station, or a new journal entry, is outside it too.
  - A changed Verify is inside it, because changing the check is the change that most deserves a
    re-verify.
  - A reader judges it with `flow/edges.rs:112` `derive_verdict`, given the claim's sealed short
    digest and the current span's digest. When they differ the claim reads `stale` (re-verify) and
    never orphans.
  - Clearing the stale reading is the act `epr flow reseal` (`flow/seal.rs:283`) performs for a
    cite, recorded as a `run:ruling` note on the commitment that carries the new `wording:` and a
    reason, under a registered session.
  - If the rule "the seat that reworded an accepted station may not clear it" can only be observed
    through commit trailers, the output says `unmeasured`.
  - A new name is a new station, which may name its predecessor.
- **The version in force is declared, never recency.** Three resolvers pick the newest matching
  record today: `claim.rs:330`, `note.rs:1778` (`gap_id_target`) and `fulfill.rs:688`
  (`resolve_commitment`, which matches *any* classification slot and breaks ties by timestamp,
  then append order, so it can discharge the wrong promise). All three now resolve in two steps.
  1. **Station.** `<habit>/<name>` resolves to the one deterministic station intent. An old
     `<slug>#n` resolves through the mappings of §7, and is refused when two historical intents
     with that ordinal map to different stations; the caller then passes the CID.
  2. **Commitment.** "Active" has two meanings in the code: a discharged commitment keeps
     `CommitmentState::Active`, while `standing_claims` (`claim.rs:424`) excludes it. So each verb
     names which set it reads:
     The station form reads only the station's **newest** commitment, by ledger order; older
     commitments are history and are addressed by exact commitment CID (ruled after the code
     review, 2026-12-09: the newest commitment decides the station's state, so it decides the
     resolution too).
     - `fulfill` targets the newest commitment when it is a **standing** claim, and appends only when the
       fulfilling actor is verified: a registered actor claim pinned to the commitment whose
       provider matches. A named provider or a session fallback that would produce a `fulfills`
       link without that pin (`note.rs:1624`, `fulfill.rs:638`) is refused for a station. The
       refusal prints the one command that cures it,
       `epr actor claim --as agent:<role>@<model> --session <id>`, and then the fulfil to repeat.
       Measured on Shem on 2026-12-08: none of the three live sessions held a registered actor
       claim (`actors.jsonl` holds 27, all from past sessions). So every fulfil on a station is
       refused until its session claims once. The printed cure is what keeps agents from going
       back to typing the tick. A session-attributed verb that registers the claim itself
       (backlog `agentic-harness-borrows-backlog` row 18) can follow this slice;
     - a verdict, an appointment and an acceptance target the newest commitment when it is
       **fulfilled** by its own pinned actor and **unaccepted**;
     - otherwise the station form is refused, naming the newest commitment, its actor and its
       state, and the caller passes an exact commitment CID.

     A verdict is never filed against the intent when it needs a commitment.

     A commitment discharged by an unattributed fulfilment (a legacy record, or one in an archive) is in
     neither set: any `fulfills` link removes a claim from the standing set (`claim.rs:409`), and
     it cannot be accepted. It reads as `discharged, unattributed`, and the station may be claimed
     afresh.
  3. **Observations** (non-verdict notes) keep today's targeting, including the fallback to an
     unclaimed intent. The test that checks a note's actual target (`flow_edges.rs:1935`) stays.

## 7. Carrying the old records forward

Append only; nothing is rewritten.

1. **Other stores are read where they are, never imported.** Copying a worktree's records into
   the main ledger would erase where they came from. An in-flight fulfilment would then count as
   the main checkout's, and a worktree's policy ruling could win the main checkout's fold
   (`session_stasis.rs:293`). So no record is copied into the main ledger. Merging stores into one
   active ledger is §14's job.

   *Reading.* `epr flow context <path>` in the main checkout also reads, read-only and lock-free,
   two kinds of store: every live worktree's store, and every archived store under the main
   checkout's `.eprfs/status/retired/`. Each row is read only when it is a complete line whose
   bytes match its CID, as `participate.rs:572` and `actor.rs:1028` already read without opening
   a store. A station's records are shown with their provenance:
   - `in worktree <name>` or `in retired <name>`, never `open` and never merged with main's own
     state;
   - an acceptance found there reads `accepted in <name>`, apart from an acceptance made in the
     main ledger, as §14 will read a crossed acceptance. It shows only after its replay succeeds,
     reading reports and evidence from the store's checkout or its archive's `files/`. When bytes
     are missing it reads `unverifiable here: <missing>`.

   *What counts toward what.* A record keeps its origin for good. This slice never merges stores.

   | reading | main-ledger record | record in a live worktree | record in an archive |
   |---|---|---|---|
   | shown state | unqualified | `… in worktree <name>` | `… in retired <name>` |
   | actionable? | claimed or later is not actionable | a claim there is not actionable ("claimed in worktree <name>") | an archived claim with no fulfilment is actionable again, with its history shown |
   | habit register, reconciliation, `report` | counted | not counted | not counted |
   | tick guard (warn) | a fulfilment passes | a fulfilment passes, named `in worktree` | a fulfilment passes, named `in retired` |
   | acceptance replay | read | read, CID-verified | read, CID-verified |

   **Acceptance is always the main ledger's.** Acceptance (`epr flow note --purpose acceptance`) and `--appoint` run only in the
   main checkout. Run from a worktree, they refuse and print the same command for the main
   checkout. Replay may read the claim, the fulfilment and the review from any store, verified by
   CID, so work done in a worktree is accepted in main without being merged. The station then
   reads `accepted` with no qualifier, and its evidence chain shows each record's origin.
   Reports must be readable from main, either committed or archived (step 3).

   The header names how many other stores hold records for the path's stations.

   The read is bounded, because hooks call `epr` on every prompt and edit with 2–3 s budgets. One
   bound read of the 29 MB main store already takes 2.8 s on Shem.
   - Only `context <path>` reads other stores. `report`, `--bound`, `ledger` and every hook-facing
     reader do not.
   - Each other store is first byte-scanned for the station addresses of that path's stations
     (station records carry the address in slot 1) and for the CIDs that mappings name. Only
     matching rows are decoded.
   - From each matched record the read follows the verified links within that store:
     - from an intent, to the commitments whose `satisfies` names it;
     - from a commitment, to the fulfilments whose `fulfills` names it;
     - from either, to the notes that target it. A verdict given by exact CID names its commitment
       in slot 1 (`note.rs:1725`).

     A byte scan for those CIDs finds the linked rows, so the read stays a scan, not a full
     decode.
   - §11 records a before/after timing of `context` on a plan with five worktree stores present.
     If the added time exceeds 0.3 s on Shem, the read moves behind `--worktrees`.

   *Archiving at removal.* Two removal paths archive a worktree's store first, and both run the
   same steps (`pool_archive_and_remove` in `genesis/agentic/bin/pool-lib.sh`):
   - **Pool cleanup** (`pool-lib.sh:286`, `steward_worktree`) walks only the pool's worktree
     directory, `POOL_WORKTREES_DIR`, whose default is `.claude/worktrees/`. It archives a worktree
     at actual removal only, and only one that cleanup already classifies as `cleaned` (merged and
     inactive). Before landing 2 it ran `git worktree remove --force` and deleted the store unread.
   - **`genesis/agentic/bin/worktree-retire <path> [--dry-run]`** is the path for every other
     linked worktree: the ones under `.worktrees/`, which pool cleanup never visits, and any hand
     prune. It refuses the main checkout, a path that is not a registered and unlocked worktree of
     this repository, a worktree with tracked changes or with untracked files that are not
     ignored, a detached HEAD that no ref holds, one a running process works in, and a store on
     another filesystem than the archive; it prints the archive path. Correction (2026-12-09): this section first named pool cleanup as the
     one removal path, but pool cleanup never sees `.worktrees/`, which held 383 directories on
     shem, removed only by hand prunes.

   The landing settle leaves its worktree usable, so it does not archive. Nothing is ever
   force-deleted while it may hold a record. The main checkout is resolved once, before anything
   moves, from the worktree's own common git directory, and steps 2–4 use that value; a removal
   that cannot resolve it, or that resolves it to the worktree itself, is refused.
   0. Every record folder (`POOL_RECORD_DIRS` in `pool-lib.sh`: any `local-dev/` and
      `genesis/a2o/reports/` holding ignored files) is copied into the archive's `kept/`, under the
      same relative path. A worktree with record folders but no store still gets an archive. If the
      copy fails, nothing has changed and the worktree is left.
   1. The whole worktree directory is renamed to a tombstone beside it, on the same filesystem.
      From that instant the original path no longer exists. A batch that reopens it
      (`store.rs:301,450`) either fails or recreates an orphan `.eprfs/status/` at the old path,
      which holds no checkout and is never force-deleted.
   2. The tombstone's `.eprfs/status/` is renamed, in one atomic rename, to the main checkout's
      `.eprfs/status/retired/<worktree>-<time>/`. A batch that already holds a file open appends
      into the archive.
   3. The report and evidence files that the store's fulfilments and verdicts name are copied
      from the tombstone into the archive's `files/`, under the same relative paths.
   4. The tombstone is deleted, and `git worktree prune` drops the registration.
   5. Every cleanup pass also archives, by step 2, any unregistered directory under the pool's
      worktree directory that holds an `.eprfs/status/` and has no `.git` entry at all. When the
      worktree list cannot be read (git refuses the repository as dubious ownership after a
      workspace restart), the pass is skipped with one line. That includes an orphan recreated at
      step 1. `worktree-retire` is one-shot and has no such pass: an orphan recreated at a path it
      retired stays until someone retires or archives it.

   If step 1 fails, nothing has changed. If a later step fails, the tombstone stays whole and
   cleanup reports it; a tombstone is never a usable checkout. Nothing in an archive is rewritten
   or merged.

   The five stores preserved on 2026-12-08 are placed in the archive as they are. A worktree
   removed any other way, such as a bare `brit worktree remove` (as
   `genesis/local-dev/worktree-prune-2026-12-09/prune.sh` runs it) or `git worktree remove`, still
   loses its records as before. That residual is named here and goes away with §14.

2. **One mapping per old intent:** a `run:ruling` note on the old intent CID, carrying
   `station:<habit>/<name>` and a reason that says it was reconstructed after the fact.

   *Why a ruling note and not a new record:* it changes how readers fold the old record, as
   `--bind-actor` does for attribution (`acceptance.rs:157`). That existing act is an
   attribution-only, non-discharging ruling on an existing record. The mapping is the same shape
   with one slot. An observation would not bind readers, and a new atom kind fails §9.

   **Authority.** A registered agent claim is unsigned and establishes no authority to decide
   which records count toward a station (`actor.rs:486`). So a mapping cites one exact covenant
   clause, `covenant:<clause CID>`, and epr verifies that clause's **own** payload. It reads the
   clause through Brit's verified CID lookup in the repository's covenant refs
   (`elohim/brit/brit-epr/src/elohim/refs.rs:470`). It does not use `epr covenant show`, which
   exposes the write-set only of the last honoured purpose (`covenant.rs:287`). The clause must:
   - be a `declaresPurpose` clause recorded by the steward of record, affirmed, not revoked, and
     within its validity at the moment of the mapping;
   - belong to the same session as the mapper, compared after normalizing the session id;
   - carry a write-set that covers the plan's path and that lists the ledger itself,
     `.eprfs/status/flows.jsonl`, as an exact entry. A glob such as `.eprfs/status/**` covers the
     file but does not qualify. A clause granted only to edit a plan's prose does not list the
     ledger, so it does not authorize reconciliation.

     **The path stands in for the act.** The covenant has no purpose form that names an act. The
     rule-scoped form (`--rule <id> --paths <glob>`) is a variance: it holds a named rule at the
     floor that rule declares. It does not grant an act, so it is not reused here. An exact entry
     naming the ledger is the narrowest thing a purpose clause can say today. A clause naming the
     act belongs with the covenant's own vocabulary, not with this slice.

   The mapper is that session (`--session`), never a bare `--as`, which supplies an unsigned
   provider string (`note.rs:1128`).

   **When it was made.** A ruling note takes `occurred_at` from a Git commit's author date
   (`note.rs:1142`), which can read as earlier than the clause. So the mapping verb records its own
   admission instant as an `admitted-at:` slot and checks the clause's validity against the clock
   at that instant. A reader accepts the recorded instant only inside the clause's validity
   bounds. For revocation, a reader scans every verified clause of that session
   (`covenant.rs:235`), and an incomplete scan reads `unmeasured`, never valid.

   The `admitted-at:` slot is the verb's own statement. A record appended directly to the ledger
   can carry any value, and no independent evidence of the admission instant exists in this
   slice. So `admitted-at:` is trusted only while the clause is still valid. After the clause
   expires, a mapping reads `authority: unmeasured after <validUntil>`. It is still followed,
   because a mapping only joins history to a station and raises no record's standing (below).
   Anything that admits an acceptance never rests on it (step 5). A later revocation of that clause makes every mapping citing it read
   `authority revoked`, and none of them is followed. The steward grants a mapping pass by
   recording one clause that covers both plans and the ledger.

   **Admission** (the verb refuses otherwise):
   - the verb runs in the main checkout, and mappings live only in the main ledger;
   - the target is exactly one legacy intent, found in the main ledger or in an archived or
     worktree store: an `Intent` raised by `tool:decompose` whose slot 0 is `gap:*`. "One" means one
     CID, however many stores hold it. The five preserved stores share 11,820 CIDs;
   - the destination is a station that `stations::declared` returns now, under the uniqueness rule
     of §4. The note records the destination's intent CID, recomputed from the declaration and
     checked against it. A station that is only in the ledger cannot be a destination;
   - under the append lock, no mapping for that intent to a *different* station exists. The same
     mapping again is a no-op.

   **On read,** every mapping is checked again, a lone one included: its clause, its destination
   CID and its legacy target. A mapping that fails is shown and not followed. Two mappings of one
   intent to different stations (possible when a note is appended outside the verb) are a conflict: neither is followed, and the
   reading names both. The verb is
   `epr flow note --on <old-intent> --kind ruling --station <habit>/<name> --covenant <clause> --session <id> --reason …`.
   For a batch, `epr flow reconcile --map <file> --covenant <clause> --session <id>` writes one such
   note per line.

   **A mapping raises no record's standing.** A mapped record reads as `reconstructed`. A mapped
   review counts as independent only where its reviewer is neither the mapper nor the implementer.
   Where that cannot be observed, the reading says `unmeasured`. One seat (here
   `agent:reconciler@claude-opus-5-5`) may have recorded both the evidence and the mapping, which is
   why the steward's acceptance stays last (step 5).
3. **Legacy is decided by links, not by slot 0.** A human's claim also carries `gap:claimed` in
   slot 0, and its reports and verdicts carry other tags. So legacy follows the record's own links:
   - a commitment is legacy when its `satisfies` names a legacy intent (`claim.rs:195`);
   - a fulfilment is legacy when its `fulfills` names a legacy commitment (`fulfill.rs:629`);
   - a note is legacy when its target is a legacy record.

   Readers follow a mapping from a legacy intent to its station, so an old `<slug>#n` id in prose,
   and the test `flow_edges.rs:1919`, keep resolving.
4. The 17 `tool:decompose-claim` commitments stay as evidence that a box was ticked, and are not
   converted. The 17 fulfilments recorded on 2026-12-08 by `agent:reconciler@claude-opus-5-5`
   stay and say they were reconstructed.
5. **Acceptance is on one exact commitment**, and a mapping cannot move a fulfilment or an approval
   from one commitment to another. Acceptance checks that the review and the fulfilment both name
   the same commitment (`acceptance.rs:559`). X1's commitment is `bafyreicasnhi…`; its approving
   review is `bafyreiab26mg…`. That review targets the old commitment and carries no `actor-claim:`
   pin, so it is shown as historical evidence and does not count. For each station, acceptance then
   needs, on one fresh commitment:
   - a registered seat claims the station under its new identity, citing the old records;
   - that seat records its own fulfilment of the fresh claim, with a report that may cite the old
     evidence;
   - a seat that did not do the work reviews *that* claim; the 2026-12-03 Codex verdicts are cited
     in the review as evidence;
   - the steward accepts or does not.

   The old reviews save the reviewer reading time; they do not replace the review.

   **Acceptance checks the fulfilling actor itself.** Replay today checks the referenced
   fulfilment's `Produce` action and its commitment link, but never the fulfilment's actor
   (`acceptance.rs:559`). So an acceptance given by exact CID could stand over an unattributed
   discharge. For a station commitment, acceptance validation applies the §6 rule itself: the
   fulfilment's actor must be a registered actor claim pinned to that commitment. Otherwise the
   acceptance reads `not established: fulfilment unattributed`. Replay also compares the approving
   reviewer with the fulfilling actor (`acceptance.rs:563` checks only the review's target and
   outcome). The same actor, or the same session, reads `not established: self-review`. When
   either identity cannot be observed, it reads `not established: reviewer independence
   unmeasured`.

## 8. Minting where needed

- **No projection hook is needed.** Projection at the landing existed because projecting was the
  only way a plan change reached the ledger. A station intent is now a pure function of its
  declaration (§4), so it is minted where it is needed, and idempotently. The same bytes give the
  same CID; the store itself appends whatever it is given, so the minting verb checks for the CID
  first, as the projector already does (`project.rs:147`):
  - `epr flow claim --on <habit>/<name>` mints the intent if it is absent, then claims;
  - `epr flow context <plan>` computes the intents of the plan's stations at read time and joins
    the ledger on their CIDs, storing nothing;
  - `epr flow project` still mints them in its repository-wide pass.

  No reader needs an intent stored ahead of a claim. So `.husky/pre-push.bash` is not edited, and
  `--doc` is not added.
- **Where "last declared in" comes from.** An intent carries no path, and `stocks.rs:417` notes
  that a gap-item claim carries none either. A station claim therefore records
  `declared-in:<path>` as a slot on its commitment.
- **Records of the old shape written after the cut-over.** A session started before the first
  landing runs its pinned `epr`, and Ethosengine adopts later. Both keep appending `gap:`-shaped
  intents and `tool:decompose-claim` commitments. The new fold reads them by the link rule of §7.3:
  - they are never stations and never actionable;
  - they are listed under `historical_candidates` as evidence;
  - they become reachable from a station only through a mapping (§7.2).

  A test appends old-shape records, including a human claim with slot 0 `gap:claimed` and its
  report, after new ones, and checks that every station's reading is unchanged.

## 9. The primitives test

| introduced | existing primitive it is | new? |
|---|---|---|
| station scope | `habit_resource` = `PinnedRef{habit:<id>,1}` | no |
| station address `<habit>/<name>` | `ResourceSpec.classified_as` slot 1, the slot every reader already reads as subject | **yes: a new address scheme** in an existing slot. It replaces `<slug>#n`, so the count of schemes does not grow, but it is new and is named here as such |
| habit on a line | the `(serves …)` suffix the parent plan uses, resolved by `claim_habit` | one small parser |
| state | computed from existing commitments and events | removes a minted kind |
| typed-tick check | a preflight check like `doc-cut-guard.mjs` | one check, same family |
| wording digest | the cite seal's short digest, over a span, and `derive_verdict` | no |
| clearing stale | `run:ruling` note, as `reseal` acts for a cite | one slot |
| mapping | `run:ruling` note, as `--bind-actor`; single-valued per old intent, checked at admission and read | one slot, one rule |
| mapping authority | one steward covenant purpose clause, read by exact CID through Brit's verified lookup, whose write-set names the ledger | one verifier |
| undeclared station | `historical_candidates` reader, extended | no |
| declaration lookup | the projector's own stage walk (`project.rs:248`) | one function |
| intent at claim and at read | the existing deterministic `atom_cid`, checked for presence as the projector does | no hook, no flag |
| reading other stores | lock-free, CID-verified line reads, as `participate.rs:572` already does; provenance kept | no |
| archiving at removal | one atomic directory rename in pool cleanup | one step in an existing script |
| `declared-in:` | a commitment slot, as `brief:` and `habit:` are (`claim.rs:188`) | one slot |
| retiring a station | `run:ruling` note with a reason | no new verb |

**Missing node, stated rather than built.**
- **Chain:** habit → stations → claims.
- **Between** the habit atom (A) and the claims on its stations (C), there is a missing node B:
  the habit's own `ProcessSpec` whose stages are its stations, with a declared stage version.
- **Probe:** `epr flow context .epr-meta/<id>.habit.md` lists the habit's stations from its own
  atom.
- **Current state:** stations are declared in plans, and the address is shaped so B can be minted
  with no CID moving (§4). Backlog row 22.

## 10. Release cost (measured 2026-12-08)

- No Rust or orchestrator path this design touches selects `elohim-edge`. `graph-walker.mjs` on
  `epr-cli/src/flow/project.rs` selects `cargo-bridge`, `jenkins-bridge`, `elohim-eprfs` and
  `elohim-orchestrator`. The guard and preflight files select `elohim-orchestrator`.
- The one exception is the a2o steps file `acceptance-aware-reconciliation.steps.ts`.
  `genesis/a2o/steps/**` selects `elohim-edge` for its `dataplane-validation` step only
  (`elohim/holochain/build-manifest.json:323`). The fleet guard classifies that step as verify-only
  (`fleet-roll-guard.mjs:299`), so it rolls nothing.
- `publish_eprfs.py --precheck` passes. `epr-cli` is `publish = false`.
- `elohim/epr-rea` **is** published and `elohim-storage` depends on it, so this design changes
  nothing there.
- The Edge manifest (`elohim/holochain/build-manifest.json:123-127`) lists
  `elohim/eprfs/Cargo.toml`, `eprfs-core`, `eprfs-serve`, `device-runtime` and `elohim/Cargo.lock`,
  and not `epr-cli`. So **none of those five may be touched**: no dependency is added, no workspace
  manifest is edited and no lockfile moves.
- On those terms no version bump and no `[edge:roll]` are needed. Each landing re-runs both seconds
  preflights on its candidate head, `--fleet-roll` and `--doc-cut`, and records what they print.
  If one ever selects Edge, the landing stops and asks the steward for the word in its own session.

## 11. Verification

In `epr-cli/tests/flow_station_identity.rs` unless named otherwise:

- **Identity.** Each of the five edits in the graduation trigger leaves every station intent CID,
  and every record attached to it, unchanged.
- **Grammar.** Names pinned on lines copied verbatim from both plans: `X1` from the carry plan's
  form, `A` from the parent's whole-title-in-bold form, with the `(serves …)` suffix read off. A
  qualified suffix `(serves elohim/brit#<id>)` parses and resolves through `claim_habit`.
- **Wording.**
  - On parent station A, editing its column-zero `Verify:` reads `stale`.
  - Ticking A, editing station B below it, or adding a `State:` paragraph under A does not.
  - On carry station F3b, appending a journal entry to the running journal does not.
  - A nested named checkbox does not stale its parent.
- **Collision and removal.** A name collision mints neither line and names both. A removed line
  reads `undeclared`, naming its `declared-in:` path.
- **Old shape.** Old-shape records appended after new ones change no station's reading. That
  includes `gap:*` intents, `tool:decompose-claim` commitments, and a human claim whose slot 0 is
  `gap:claimed`, with its report.
- **Lookup.** An unclaimed station appears in context, participate, `flow ledger <plan>` and the
  view capture. A station declared in a spec or a `held/` plan is found.
- **Other stores and archiving.**
  - A station claimed only in a live worktree reads `in worktree <name>` in the main checkout,
    never `open`.
  - The main ledger's own state is unchanged by any read of another store.
  - An acceptance in an archive reads `accepted in <name>`.
  - A torn last line in another store is skipped and not decoded.
  - Pool cleanup renames the status directory into the archive before removal, and leaves the
    worktree in place when the rename fails.
  - An append batch opened before the rename lands in the archive.
  - A store recreated at the old path after removal is archived on the next cleanup pass.
  - The five preserved stores, placed in the archive, show X1's records with their provenance.
  - A row appended through the old path after step 1 lands in an orphan directory, and the next
    cleanup pass archives it.
  - A verdict by exact CID, and a review of a mapped legacy commitment, are found in another store
    by following links from the matched records.
  - An archived acceptance whose report was never committed reads `accepted in <name>` when the
    report was copied into `files/`, and `unverifiable here` when it was not.
  - acceptance (`epr flow note --purpose acceptance`) run in a worktree refuses and prints the
    main-checkout form; an unreadable `commondir` refuses too (the guard fails closed).
  - A station whose claim and fulfilment are in an archive, and whose acceptance is in main, reads
    `accepted` with no qualifier.
  - The same legacy intent present in two archives is one mapping target, not an ambiguity.
- **Mapping.**
  - A mapping is refused when it has no covenant clause, or when the clause:
    - is from another session;
    - has a write-set that names the plan but not the ledger;
    - is revoked.
  - A mapping made with a bare `--as` is refused.
  - A clause revoked after a mapping makes that mapping read `authority revoked`.
  - A mapping whose `admitted-at:` lies outside its clause's validity is not followed. After the
    clause expires, a mapping reads `authority: unmeasured`.
  - A second mapping of one intent to a different station is refused.
  - A mapping to a station only in the ledger is refused.
  - Two conflicting mappings appended outside the verb read as a conflict, and neither is followed.
  - A lone mapping appended outside the verb with a bad destination CID is shown and not followed.
  - An ambiguous `<slug>#n` is refused.
- **Resolution.**
  - With two standing claims on one station, fulfil by station form takes the newest; a resumed
    older claimant's fulfil by station form is refused and appends nothing.
  - A fulfil whose actor is not a verified registered claim is refused for a station.
  - An unattributed discharge from an archive reads `discharged, unattributed`, and the station can be
    claimed again.
  - With a fulfilled commitment and a newer standing claim, a verdict by station form is refused
    (the newest is not fulfilled), and a verdict by exact CID binds to the CID given.
  - An observation note on an unclaimed station still lands on the intent.
- **Acceptance.**
  - A review that targets a different commitment does not count, even when a mapping joins both to
    one station.
  - A fresh claim without its own fulfilment cannot be accepted.
  - An acceptance given by exact CID over an unattributed fulfilment reads `not established`.
  - An approving review by the fulfilling actor or session reads `not established: self-review`.
- **Tick guard.** `node --test genesis/orchestrator/station-tick-guard.test.mjs` covers three cases:
  - a typed tick with no fulfilment warns;
  - a tick with a fulfilment passes;
  - only added ticks are judged.
- **Read cost.** `epr flow context` on the parent plan, timed before and after landing 1, with
  five worktree stores present (the preserved copies placed as live worktree stores). The added
  time is recorded here; over 0.3 s moves the read behind `--worktrees`.
- **Fulfil refusal.** A session with no actor claim is refused, and the message names
  `epr actor claim … --session <id>`.
- **End to end** on a scratch plan: `actor claim` → `flow claim --session` → `flow fulfill` →
  verdict → `--appoint` → acceptance reads established.
- **Real plans.** After the first landing, archiving the preserved stores and the mapping, `epr flow context` on both
  CI/CD plans shows the 2026-12-08 fulfilments and the 2026-12-03 reviews as reconstructed history.
- **Gates.** `just gate eprfs`, and `orchestrator` for the guard.

## 12. Story first, the p2p gate, and documents that become false

- **Scenario.** Before code, an a2o scenario is written at
  `genesis/a2o/features/devflow/station-identity.feature` (`@concern:station-identity`). It goes
  through the blind-reader loop that `genesis/a2o/.epr-meta` requires. The covenant's variable rule
  `a2o-story-blind-reader-review` is offered to the steward first. The scenario: a steward's plan is
  journaled, ticked and reordered across a week while their record of what is done and who
  reviewed it stays whole. The second-device act waits for §14.
- **The p2p design gate** (`p2p-design-gate` skill), read local-first: one person on one device,
  with nobody else present.
  - A station declaration is **Linked (A2)**, an attribute of its habit's notarized scope. Its
    identity is content-derived from (scope, name), not a slug, a UUID or a column.
  - Claims, fulfilments, verdicts and acceptances are **Attested-Private (B2)**: attributed acts
    on the steward's own devices. Their attribution is a content address plus a registered actor
    pin under the local rules. An agent claim is not signed (`actor.rs:486`). In this slice they
    stay on the device that made them; §14 makes them cross among the steward's devices.
  - The intent is **Ephemeral (C)**, a pure function of the declaration and reconstructable, which
    is what the fabric spec's "Intent: floor C (reconstructable from gap-items)" asks for. That
    reading becomes true here.
  - Head-plane cost: about 50 stations a year per habit, so no quiesce effect.
  - The tick and stale verdicts are decision predicates that run with no peer present.
- **Documents that become false**, corrected in the landing that makes them false:
  - The `valueflow-authoring`, `valueflow-implementer` and `valueflow-reviewer` skills, on
    gap-id claims, on resolving a commitment, and on ticks (landing 1; package bodies, then
    re-project).
  - The fabric spec, the line on Intent: from "reconstructable from gap-items" to "reconstructable
    from its declaration" (landing 1).
  - Root `CLAUDE.md`, "When you are corrected", and the agents-arrive-briefed plan §1.4 stay true
    in this slice. They change with §14.

## 13. Landings

Each landing is cut from its own worktree. It passes `just gate eprfs` (and `orchestrator` where
named), both seconds preflights, and a brit push.

1. **epr only: identity, placement, state, wording, resolution, reading other stores and mapping** (§4–8).
   Nothing under `genesis/orchestrator` or `.husky` changes, so the gate keeps its reuse. The
   readers of `classified_as[0..1]`, and of a station's records, are rewritten in one pass:
   - `claim.rs`, `note.rs`, `fulfill.rs`, `context.rs`, `reconciliation.rs`, `ledger.rs`;
   - `participate.rs`, `walk.rs`, `context/actionable.rs`, `view/evidence.rs`;
   - `placement.rs`, `stocks.rs`. `carry.rs:1688` is guarded by its own record type and is checked,
     not changed.

   The tests the census names move with them, along with the a2o steps in
   `acceptance-aware-reconciliation.steps.ts`.
2. **The tick guard** (§6), in `warn`, together with archiving in pool cleanup (§7.1). Both are
   gate-governance changes, so they land as one change.

After landing 1:
- the carry plan gets its `(serves …)` suffixes and a new name for its `F3`;
- eight parent stations, `push-gate-pays-once/CD-*`, collide with copies declared in
  `specs/2026-11-23-change-detection-one-reading-design.md`, so none of the eight is a station
  until one side is renamed or unboxed. **Ruled by the steward 2026-12-09** ("go with the
  recommendation"): work is tracked where it is planned. So the parent plan keeps the eight, and
  the spec's eight copies become plain references with no checkbox. `CD-fence-scope`, declared only
  in the spec, stays a station there. The edit touches the spec only
  (`genesis/local-dev/plan-ledger-drift/apply-cd-unbox.py`) and lands with landing 1;
- the five preserved stores are placed in `.eprfs/status/retired/`;
- the steward records a mapping clause, then the mapping is written;
- both plans are re-read.

## 14. The next design: one store, and records that cross

The steward ruled that station records cross between devices. Two independent reviews showed that
this, and one store per repository, reach past the flow verbs. So they get their own design with
its own review. These are its requirements, as the reviews found them.

Until then, a station's state is this device's reading. A station claimed, fulfilled or reviewed on
a sibling reads open here. `epr flow context` says so once per output, and the authoring skill
says to claim, fulfil and review a station on the device where it will be accepted. The first real
case is parent-plan station C, which ethosengine will claim after landing 1 (2026-12-09).

**One store per repository.**
- `--root` names both the checkout and the store, and must be split. Otherwise a worktree claim
  fails with `envelope-checkout-mismatch` (`session_envelope.rs:536`), and `fulfill` reads the
  report, and ticks the box, in the main checkout (`fulfill.rs:560`).
- Every writer and reader of `flows.jsonl` must be covered, not only `GlobalOpts`:
  - the Cargo and Jenkins bridges (`bridges/cargo/src/observe.rs:163`,
    `bridges/jenkins/src/observe.rs:254`);
  - shift reconciliation (`genesis/agentic/shift_reconcile.py:91`) and habit projection
    (`.claude/scripts/habits-project.py:103`);
  - the valueflow observer (`.claude/hooks/valueflow-observer.py:116`), which also passes an
    explicit `--as` that outranks a session pin (`note.rs:1624`);
  - berth, which opens the log directly (`genesis/agentic/bin/berth:1302`) and chooses its fold
    root on purpose (`:1208`);
  - session stasis, which reads policy pins and away rulings from the checkout's log
    (`session_stasis.rs:254,315`). Policy that is a checkout fact must stay checkout-relative
    while the ledger moves.
- `device_root()` falls back to the checkout silently when it cannot resolve
  (`flow/reading.rs:244`). A linked worktree's write must be refused instead.
- Records must keep their dependencies:
  - projection overwrites all of `labels.json` from one checkout (`project.rs:187`), so labels must
    merge;
  - acceptance resolves actor pins from a checkout-local `actors.jsonl` (`acceptance.rs:67`), so
    actor evidence must be durable where the ledger is;
  - feedback reclamation looks for flow references under its own root
    (`epr-rea/src/feedback_store/generation.rs:266`), so retention needs a common boundary.

**Crossing.**
- Only `FlowEvent`s cross (`eprfs-peer/src/channel.rs:107`, `fold.rs:742`), and `FlowEvent` has
  no prose field (`epr-rea/src/model.rs:377`). The crossing event needs these slots:
  - slots 0–1: tag and subject;
  - `measure:station-record@1`;
  - an allow-listed `reason:<kind>`, one of `claim`, `fulfil`, `verdict`, `appoint`, `accept`;
  - `record:<cid>`, `commitment:<cid>` and `evidence:<cid>`;
  - the verdict's outcome;
  - a separate prose slot.

  The allow-list checks only measure and kind after slots 0–1 (`allow.rs:219`).
- The join is on `record:` and `commitment:`, recovered by removing `via:` (`fold.rs:834`). It is
  never on the station slot alone, and never on a folded event's CID.
- The peer topic is keyed by steward lineage (`eprfs-peer/src/daemon.rs:567`), and admission does
  not check the repository (`allow.rs:119`). Each crossing record must be bound to a verified
  repository before it is joined (§4).
- A crossed acceptance reads as "accepted on <device>", apart from an acceptance made here.
- When crossing is proven on two devices, the tick guard gains `refuse` on dev and main. Root
  `CLAUDE.md` "When you are corrected" (a package projection) and agents-arrive-briefed §1.4 are
  corrected in that landing.

## 15. Review record

- **Who reviewed.** Five independent read-only passes by Codex gpt-6-astra, a model family neither
  authoring seat shares, on 2026-12-08. Prompts and answers are in
  `genesis/local-dev/plan-ledger-drift/review/` (`prompt-<n>.md`, `review-<n>.md`, and a spec
  snapshot per round).
- **How the passes went.** Every pass returned FIX FIRST, and each round's findings were narrower
  than the one before: 7 P1, then 8, then 6, then 4, then 4.
  - Two passes moved the store boundary and crossing out to §14.
  - The fourth removed the import.
  - The fifth pass closed four of the five open items. Its new findings were fixed in this text and
    each is pinned by a test in §11.
- **Who closed the loop, and why.** The author closed it under the steward's covenant, by
  judgment. Further design passes were finding defects that the §11 tests catch more cheaply.
  Fable (session 0e8227cb) shaped the design and is not an independent reviewer of it.
- **What implementation must do.** If a §11 test cannot be written as stated, the spec is
  corrected before the code goes around it.

**Code review of landing 1 (2026-12-09).** Four read-only Codex code reviews have run so far, and
their P1 counts were 8, 4, 7 and 6. The count did not fall. The six P1s of the fourth review all
sit in surfaces the resolver, fulfilment and acceptance rounds added (P2, P2b), not in the identity
and naming code. That count is itself a finding: each fix round opened a neighbouring path. So the
fifth round (P2c) refuses or reuses instead of building. One station join is used everywhere, and
the existing owner and session checks are reused. Symlinked plans are refused, and supersede
semantics are left unchanged. What it does not cover is listed as residuals in the P2 report and
put to the steward.

## 16. Not decided here

- Acceptance of the ticks already in the two plans. That stays the steward's, after a fresh claim,
  fulfilment and review per station (§7.5).
- Compartments: where a scope that must not cross is declared (backlog
  `agentic-harness-borrows-backlog` row 21).
- Rows 18 and 20 of the same backlog: the typed tick as a session-attributed verb, and the
  handoff note on a claim. Row 19, the arrival line reading the session's own claim, is decided in
  §17.

## 17. Arrival names the session's stations

Added 2026-12-10 under the steward's word that stations should keep every agent aligned to the
deliverable work in flight. Beads primes an arriving agent with its work; our arrival showed none
of it (`genesis/research/beads-agent-issue-graph-cross-pollination-2026-12-08.md`, lesson 7, take
T7). The habit served is `agents-arrive-briefed`.

**The pass writes rows.** The SessionStart headline pass is shared and runs before the arriving
session exists, so it cannot name "this session". It is keyed instead. Where
`epr flow report --headline` runs, the same native pass writes `.eprfs/status/stations-arrival.json`
(`flow/arrival.rs`):
- for each claimant session label (a claim's `session:` slot), its claimed, unfulfilled stations:
  the address `<habit>/<name>`, the document and line that declare it now, and the CID of the
  standing claim;
- the count of unclaimed (`open`) stations under the habits flagged `active: true` in the register,
  and the next one in the order `epr flow context` ranks: covenant priority, then source order,
  then the address. A station whose document is in a `held/` tree, or whose resolved
  `requires_env` (its own `@requires:` tags, else its document's) the substrate does not satisfy,
  is off the plate: it is neither counted nor named next, and the pass counts it apart;
- the time of the pass.

It reads this checkout's flow ledger, its declarations and its register: no other store, and
nothing that crosses devices. When the declarations, the register or the ledger cannot be read, it
writes the reason and no rows. A failed write is said on stderr and never fails the headline.

**Arrival selects natively.** `epr flow stations --arrival --session <id>` reads that file once.
From the session's envelope on this device it finds the label its live generation records claims
under (`<id>`, or `<id>/generations/N` for a successor). It selects that row as the session's own,
and every other row of the same session (compared as `same_session` compares them) as an earlier
generation's. When the newest generation is no longer live, or is unclosed but its owner is dead,
its successor has not opened yet and every row of the session is an earlier generation's. The dead
owner is the common case: after a workspace restart nothing runs `session gc` before SessionStart,
and the resumed session must not read the dead generation's claims as its own. It prints at most a few lines. An absent or unreadable
file is one line, never an error.

**What the lines say.**
- The pass's age ("as of 412 s ago"), so a station fulfilled since the pass is not read as current.
- "on this device only", because station records do not cross devices yet (§14).
- A predecessor's claims, labelled as the predecessor's and not inherited. A successor needs its
  own claim, and a command is given for each station, up to three, then "+N more". The command
  carries `--supersede`, because the predecessor's claim is still standing and a plain claim is
  refused over it.
- Then "unclaimed under active habits (<habits>): N (<held and out-of-scope stations not
  counted>); next: <habit>/<name> — <first words of its line>".

**The hook.** `.claude/hooks/load-project-context.py` adds these lines under `STATIONS:`, next to
the headline and before `BOOTSTRAP:`. It prints what `epr` returns and derives nothing. It makes one
`epr` call in its own process group with its own two-second budget, started before recall so the
two overlap, and it fails open in one `stations: skipped — <reason>` line.

Not in this slice: a Stop-time check, mooring the station address in berth `--task`, and anything
that crosses devices. The list is never put in the covenant purpose.
