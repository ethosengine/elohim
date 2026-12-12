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
  under the active habits. The SessionStart STATIONS block prints the same.
- `epr flow backlog` (with `--help` for its filters): backlog rows as intents, each with its head.

## Declare

- A new station: `epr flow station add <habit>/<Name> --title <text> [--after <name,…>] [--checks <id,…>]
  [--verify <text>] [--requires <cap>]`. Then write the reference line in the plan that tells its story.
- A habit whose stations still live in plan lines: `epr flow station adopt <plan>`. It **edits files**
  (it creates or extends the stations file, and leaves each plan line as a reference) and stops. It is per
  habit and whole or nothing: it takes that habit's stations from **every** plan in the tree, and refuses
  the habit, printing each reason, for two plan lines with one name, a name already declared with other
  words, a broken `**`, or a station from a `held/` plan with no requirement (§8). Fix the plans, rerun.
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
- They write `Was:`; never edit `Was:` or a `## Retired` line by hand. `epr flow station check
  <base>..<tip>` refuses a file the verbs would not have written.
- A rename or a reword changes the wording digest, so the station's claims read `stale: revalidate`. The
  claimant or a reviewer clears it after reading the new words: `epr flow note --on <exact commitment
  cid> --kind ruling --wording <digest> --session <id> --reason '…'`.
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
- A station that answers backlog rows names them in its report and brief today. A typed `Satisfies:`
  paragraph is designed (backlog design §3) and not built: until it is, a join is a proposal in a
  report, never invented grammar in a stations file.
- A finding that is work, not a problem report, is a station, not a backlog row.

## What an agent does not decide

- **Mapping positional records** (`<slug>#n` claims from before stations) onto a station is the steward's
  ruling under a covenant clause whose write-set covers the stations file. `context` shows such mappings
  `shown, not followed` until a clause covers them. Draft the mapping; do not sign it.
- **Another author's plan**: a judgment about its stations (merge, retire, a different habit) goes to its
  author as a proposal.
- **Where state is**: station records are this device's ledger; they do not cross devices yet. Claim,
  fulfil and accept on the device where the work will be accepted.

## Land

1. `epr flow station check <base>..HEAD` exits 0.
2. The preflights, run from the landing worktree with `GATE_PUSH_TARGETS=refs/heads/dev` and
   `GATE_PUSH_REFS="refs/heads/dev <head> <dev tip>"`: `node genesis/orchestrator/gate-preflight.mjs
   --station-check`, `--doc-cut`, `--fleet-roll`.
3. A stations file is in its directory's governance package, so it selects that directory's gates:
   land it apart from unrelated work.
4. Append one delta line to the habit atom, then `.claude/scripts/habits-project.py`.

## Catch up one habit's scope

The unit of a repository catch-up is one habit: adoption already gathers every plan's lines for it, so
two seats on two habits never touch the same stations file.

- **Inputs:** a habit id and a fresh worktree of its own, prepared, on the current `dev`.
- **Do:** read `context` for the habit atom and for each plan that serves it; `adopt`; commit; resolve
  every refusal by editing plan lines (never by dropping a station); add `After:` edges the plans' order
  of attack already states; retire a station only when its plan or a ruling says it is done for good.
- **Do not:** touch another habit's file, sign a mapping, tick a box, or reword a station to tidy it.
- **Report** `genesis/local-dev/station-catch-up/<habit>-report.md`: stations adopted (count and names);
  each refusal and how it was resolved; unplaced lines that look like this habit's work, each with its
  plan and line, as proposals for the author; edges added; retirements proposed, with their evidence;
  backlog rows each station answers, as proposals; positional records the habit atom shows mapped,
  drafted as mapping rulings for the steward.
- **Hand back** the branch and the report. One integrator lands the branches one at a time, each with
  `station check`, the preflights and the gated push.
