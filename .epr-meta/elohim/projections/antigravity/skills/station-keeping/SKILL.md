---
name: station-keeping
description: "Use when declaring, adopting, renaming, splitting, merging, retiring or ordering named work: stations in a habit's .epr-meta stations file, the plan lines that refer to them, their After: order and the backlog rows they answer; and to catch up one habit's scope so plans, stations, ledger and backlog stay on one page."
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/station-keeping.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/station-keeping"
---

# Station Keeping

Named work in this repository is a **station**: a stage of one habit's process, declared in that habit's
governance package and addressed `<habit>/<name>`. This skill is how an agent declares, reshapes, orders
and catches up stations, and keeps plans and backlogs pointing at them, so nothing has to be reconciled by
hand later. Doing one station's work (claim, produce, verify, fulfil, accept) is `valueflow-authoring`.

The design is `genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md`
(§ numbers below are its sections). When this skill and a command's own `--help` or refusal disagree, the
command is right: report the difference as a correction on this skill.

## The four surfaces, and which one is true

| Surface | Holds | Never holds |
|---|---|---|
| `<dir>/.epr-meta/<habit>.stations.md` | what work exists: names, titles, `After:`, `Checks:`, `Was:`, `Verify:`, `## Retired` (§3) | state |
| a plan under `genesis/docs/superpowers/plans/` | the story: order of attack, reasons, journal; a **reference line** `- [ ] **Name** — title (serves <habit>)` per station it tells | a declaration, for a habit that has a stations file |
| the ledger (`.eprfs/status/flows.jsonl`, main checkout) | claims, fulfilments, verdicts, acceptances, keyed by station address | the words of the work |
| a backlog file under `genesis/data/timeline/backlog/` | a problem or ask, one row per item, read as an intent with a stable head | the plan of the fix |

A checkbox is a rendering of the ledger: `epr flow fulfill` ticks every reference line in the checkout it
runs in. Never type a tick; the tick guard warns on a tick with no fulfilment behind it (§8).

## Read before you write

- `epr flow context <plan>`: each plan line by class (§8): **draft** (unnamed working item), **unplaced**
  (named, no habit), **plan-declared** (habit has no stations file yet), **reference**, `differs from the
  declaration`, `refers to a retired station`, `refers to <old>, now <successors>`, **proposal** (named,
  not in the file; `context` prints the command that declares it), `unreadable declaration`.
- `epr flow context <dir>/.epr-meta/<habit>.habit.md`: the habit's stations with state, checks, lineage,
  what each waits on, the plans that refer to it, and positional records mapped to it.
- `epr flow stations --arrival --session <id>`: what this session holds and the next unclaimed station
  under the active habits, **as of the last SessionStart pass** (the line prints its age); rerunning it does
  not refresh it. Confirm a candidate's current state with `context` before acting on it.
- `epr flow backlog` (with `--help` for its filters): backlog rows as intents, each with its head.

## Declare

- A new station: `epr flow station add <habit>/<Name> --title <text> [--after <name,…>] [--checks <id,…>]
  [--verify <text>] [--requires <cap>]`. Then write the reference line in the plan that tells its story.
- **Commit every declaration change before anyone claims against it**: a claim on an uncommitted stations
  file is refused ("commit the stations file first").
- A habit whose stations still live in plan lines: `epr flow station adopt <plan>`. It **edits files**
  (it creates or extends the stations file, and leaves each plan line as a reference) and stops. It acts on
  **every habit the plan names**, not one you choose, and per habit it is whole or nothing:
  - a habit with no stations file yet is created with its stations from **every** plan in the tree;
  - a habit that has a file gains only this plan's proposals for it.

  It refuses a habit, printing each reason, for two plan lines with one name, a name already declared with
  other words, a broken `**`, or a station from a `held/` plan with no requirement (§8). Fix the plans,
  rerun.
- **A named line reads unplaced when anything follows its `(serves <habit>)`** (an older sprint plan's
  `— <sha>, note` journal), and when it serves two habits. Before adopting, move the trailing text into
  **its own paragraph**: a blank line, then the text indented under the item. It stays in the plan as the
  station's story; it must not sit directly under the line, or `adopt` carries it into the declaration
  and its wording digest (progress is not a declaration). A line serving two habits gets one habit from
  its author (a proposal in the report), and a renamed line takes a name never declared in that habit.
  `epr flow context <plan>` lists every unplaced line with its reason; rerun it after the edit.
- **A line ticked before stations existed reads open once adopted**, because state now comes from the
  ledger; a mapping (below) brings its old records as history and changes no state. Report these lines;
  do not retire them. Their re-verification is its own work: one seat claims each, re-checks it on
  today's `dev`, and fulfils it with a report that keeps apart that it is a reconstruction, who delivered
  it (commit and trailers) and what was re-checked, with "not fulfilled" a real outcome; another seat
  reviews; acceptance is the steward's. Claim them in one pass when the scope lands, so the arrival
  line does not offer finished work as next.
- **Map after the stations files land**: a mapping's clause is checked against the declaration's path,
  which adoption moves.
- Commit the adoption, then `epr flow station adopt <plan> --seal --session <id> --root <main checkout>`:
  it clears the stale reading adoption would otherwise give standing claims, one ruling per claim, and
  lists accepted commitments for another session to clear.
- A habit needs a stations file only when it has named work; a habit with none has none.
- Names are compared byte for byte; `red` and `green` are reserved. Prefer a short noun phrase that will
  still be true after the work is reworded.

## Reshape (§7)

| The change | Verb | The new station |
|---|---|---|
| rename | `station rename <habit>/P X` | **continues** P: carries its state |
| move to another habit | `station rename <habit>/P <habit2>/X` | continues P |
| split | `station split <habit>/P X Y --title … --title …` | each **descends from** P: history, no state |
| merge | `station merge <habit>/P <habit>/Q --into X --title …` | descends from each |
| fold into an existing station | `station retire <habit>/P --into X --reason …` | P retired; X unchanged |
| drop | `station retire <habit>/P --reason …` | P retired with its reason |

- The verbs refuse while **any** stations file differs from HEAD: one verb, then commit, then the next.
  The verbs (and `add`, `adopt`) raise the file's `version` themselves. A hand edit that changes the
  process's shape (an `After:` edge) must raise `version` by one, or `station check` refuses it.
- They write `Was:`; never edit `Was:` or a `## Retired` line by hand. `epr flow station check
  <base>..<tip>` refuses a file the verbs would not have written.
- A rename or a reword changes the wording digest, so the station's claims read `stale: revalidate`. A
  registered session that has read the new words clears it: `epr flow note --on <exact commitment cid>
  --kind ruling --wording <digest> --session <id> --reason '…'`. For an **accepted** commitment that
  session must not be the one that reworded the station, and the clearing is refused when the rewording
  seat cannot be established.
- Removing a station that another names in `After:` is refused, except an in-file rename, which rewrites
  the `After:` edge.

## Order

`After: <name,…>` names the stations of the same file that come before. A predecessor counts once it reads
fulfilled or accepted. Waiting is shown in `context` and the arrival line puts not-waiting stations first;
nothing refuses work on a waiting station. Add an edge only where the later station genuinely needs the
earlier one's result.

## Backlog

- A backlog row is an intent with a stable head. Never renumber a row, reuse a number, or delete a row
  to close it: write its outcome in the row.
- For an established link, run `epr flow station satisfy <habit>/<name> backlog:<slug>/row-<N>`.
  Give a file-level ask as `backlog:<slug>`. The verb adds links to the version 2 `Satisfies:`
  paragraph. Commit the declaration and check the backlog and station readings. A new link does
  not rewrite past claims. Keep proposed joins in the brief and report until authorized. If the
  installed reader lacks this verb, leave the proposal visible and report the missing support.
- A finding that is work, not a problem report, is a station, not a backlog row.

## What an agent does not decide

- **Mapping positional records** (`<slug>#n` claims from before stations) onto a station is the steward's
  ruling under a covenant clause whose write-set covers the stations file. `context` shows such mappings
  `shown, not followed` until a clause covers them. Draft the mapping; do not sign it.
- **Another author's plan**: a judgment about its stations (merge, retire, a different habit) goes to its
  author as a proposal.
- **Where state is**. Claim and fulfil on the commitment's home device. Another admitted device
  of the same steward can review, appoint or accept by exact commitment CID under a registered
  session. The home device checks crossed records and judges acceptance. Compare the local and
  household readings with `epr flow stations --sprint --on <plan-path> --json`. Preserve their
  differences and any stale or incomplete evidence. See `valueflow-authoring` for actor binding.

## Land

1. `epr flow station check <base>..HEAD` exits 0.
2. The preflights, run from the landing worktree with `GATE_PUSH_TARGETS=refs/heads/dev` and
   `GATE_PUSH_REFS="refs/heads/dev <head> <dev tip>"`: `node genesis/orchestrator/gate-preflight.mjs
   --station-check`, `--doc-cut`, `--fleet-roll`.
3. A stations file is in its directory's governance package, so it selects that directory's gates:
   land it apart from unrelated work.
4. Append one delta line to the habit atom, then `.claude/scripts/habits-project.py`.

## Catch up one habit's scope

The unit of a repository catch-up is one **scope**: a set of habits and the plans that declare their
stations, closed under "a plan names this habit" and "this habit is named by a plan". Adoption acts on
every habit a plan names, so only seats on disjoint scopes never touch the same stations file; the
coordinator computes the scopes before dispatching.

- **Inputs:** a scope (its habits and plans) and a fresh worktree of its own, prepared, on the current
  `dev`.
- **Do:** read `context` for the habit atom and for each plan that serves it; `adopt`; commit; resolve
  every refusal by editing plan lines (never by dropping a station); add `After:` edges the plans' order
  of attack already states (raising `version`); retire a station only when it was withdrawn or folded into
another. Work that looks done is not retired: it is fulfilled and reviewed through `valueflow-authoring`.
- **Do not:** touch a habit outside the scope (if `adopt` does, stop and report the plan that joins it),
  sign a mapping, tick a box, or reword a station to tidy it.
- **Report** `genesis/local-dev/station-catch-up/<scope>-report.md`: stations adopted (count and names);
  each refusal and how it was resolved; unplaced lines that look like this habit's work, each with its
  plan and line, as proposals for the author; edges added; retirements proposed, with their evidence;
  backlog rows each station answers, as proposals; positional records the habit atom shows mapped,
  drafted as mapping rulings for the steward.
- **Hand back** the branch and the report. One integrator lands the branches one at a time, each with
  `station check`, the preflights and the gated push.
