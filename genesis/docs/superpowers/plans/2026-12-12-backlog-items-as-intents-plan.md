---
title: Backlog items as intents, read on one board
id: backlog-items-as-intents-plan
status: active
class: process-meta
date: 2026-12-12
steward: human:matthew
serves: [sprint-lands-each-closure-once]
refines:
  - genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md
cites:
  - "backlog-items-as-intents-design | The design whose landings this plan orders: heads, the card fold, the reader, the checks and the board | sha256:2462d8b30fd91b1c | path: genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md"
---

# Backlog items as intents, read on one board

The [design](../specs/2026-12-12-backlog-items-as-intents-design.md) gives each backlog item and
ledger row a stable head on the fabric, joins the work that answers it through `satisfies`, and
reads its state as a fold. This plan is the order of attack. Its named lines are proposals until
they are declared in `sprint-lands-each-closure-once.stations.md` (station design §8); they are not
declared now because other sessions are raising that file's version for landing 5, and two
branches on one number are refused at the second landing.

Order: the primitives land before any new reader, so the backlog and avodah's board read state
through one function from the first day.

## Stations

- [ ] **BL-fold** — the card-state fold is one pure function in `epr-rea`; `reconciliation.rs` calls it and its readings are unchanged

  Verify: every existing station-state test in epr-cli passes unchanged, and a new `epr-rea` test
  covers each state (`open`, `claimed`, `discharged, unattributed`, `fulfilled`, `accepted`) and the
  newest-commitment rule.

- [ ] **BL-classify** — one typed classifier in `epr-rea` encodes and decodes the kind and address held in `classified_as`

  Verify: a test pins the intent CIDs of a station, a positional item and a backlog row before and
  after the change; epr-cli's hand parsing of `classified_as[0]` is replaced at each site.

- [ ] **BL-heads** — `epr flow project` stages an intent for every backlog file and every ledger row, and edits no document

  Verify: the CIDs of section 2's worked example are pinned by test; a second run stages nothing new;
  rewording a row leaves its CID.

- [ ] **BL-read** — `epr flow backlog [--all] [--item backlog:<slug>[/row-<N>]]` reads items by folded state

  Verify: on dev, the report lists every open item once, groups by fold state, and prints the
  `declared:` text beside it. `backlog` is the verb family §5 of the design already names for
  `backlog check`; `epr flow context backlog:<slug>` follows once station landing 6's context
  order has landed.

- [ ] **BL-check** — `epr flow backlog check` refuses a reused row number and a removed slug that has commitments, from the preflight

  Verify: fixture histories for each refusal; a push that only appends a row passes.

- [ ] **BL-satisfies** — a station's `Satisfies:` paragraph (stations format version 2) is copied into its claim's `satisfies`

  Verify: claiming a station that declares row 224 writes a commitment whose `satisfies` holds both
  intent CIDs, and `epr flow context` on the row shows the claim.

- [ ] **BL-catalog** — every open backlog item is placed under a habit or marked as wanting one, with the steward's rulings

  Verify: `epr flow backlog --unplaced` reads zero or lists only items the steward left
  unplaced on purpose.

- [ ] **BL-board** — avodah's declared view renders the backlog fold as a board with habits as swimlanes

  Verify: the view renders against a hub projection of this repository's ledger, with a look
  receipt.

## Journal

- 2026-12-12: first catalog of habits against backlog, by mention, written outside the tree
  (project files `backlog-catalog/2026-12-12-habits-and-backlogs.md`): 71 habits (43 red, 19 green,
  9 unwired), 760 open backlog files of which 558 name no habit, 42 row ledgers. The mention
  heuristic is what `BL-catalog` replaces.
- 2026-12-12: BL-fold and BL-heads written on `claude/project-thread-5q8j84`. `epr flow project` on
  the full tree (shallow cloud clone) staged 1,472 backlog intents (816 files, 656 rows); a second
  run staged none. `epr flow backlog` reads all 1,472 as `open`, because no station declares
  `Satisfies:` yet, and finds 30 row numbers used twice in four ledgers
  (`arch-device-recognition-backlog` numbers both headings and table rows 1 to 22), which name no
  row until renumbered. 37 spellings of `status:` across the files, shown and never folded.
- 2026-12-12: integration pass onto dev `3d03d883ec`. The row rule is settled (design §2): a `#`
  table is a ledger only in a file the backlog directory declares one, in
  `backlog/.epr-meta/timeline-backlog.ledgers.md` (`*-backlog.md` and four named files: the
  algedonic cluster and three files whose rows are cited by number); a heading that repeats a
  table row is that row, and an addendum heading declares nothing. The declaration is the
  directory's, not each file's frontmatter, because the ledgers have many authors and change
  daily (coordinator's ruling); the directory's `.epr-meta` took the package form for it, in a
  commit of its own that changes nothing the resolver reads.
  Over dev: 1,430 items (815 files, 615 rows), 6 numbers used twice, all in the algedonic cluster,
  whose two tables both count from 1. The 30 of the first rule fall to 6; 18 samples, 8 chain links
  and `CLUSTERS.md` are no longer items. The reader lists ledger intents the tree no longer
  declares, narrows its counts with `--item`, prints each item's declared text, and creates no
  ledger. BL-fold is the branch's last commit, held for the next deliberate fleet roll; until then
  `reconciliation.rs` keeps its own copy of the rule.
