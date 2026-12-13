---
name: ux-walk
description: Persona walk of a human-facing surface — drive the deployed or local app as a persona (anonymous or a signed-in fixture human) with the click-probe and look rails, judge it by cognitive walkthrough + Nielsen heuristics, and write one append-only walk doc per view; findings are backlog rows, and fixes are stations declared with station-keeping and worked with valueflow-authoring. Use after an app change ships, for a habit whose checks name an @browser-only feature, or when 'clicks do nothing', 'styling looks off', 'navigation feels weird', 'find the fuzzy incoherence', 'walk the app as X'. One attestation layer, never acceptance; the walker deletes its screenshots and leaves text only.
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/ux-walk.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/ux-walk"
---

# UX Walk

A persona walks a human-facing surface the way a person would. Every place where the experience breaks its promise becomes a narrow, fully documented backlog row that a fixer swarm can answer with a station of its own. The aim is that the operator, logging in after a feature ships, finds nothing. Agents feel the pain first.

The method combines **exploratory testing** (a charter, not a script), **cognitive walkthrough** (at each step: would the persona know what to do, see the control, understand the result?) and **Nielsen's heuristics** (one tag per finding). In VSM terms it is System 3*: a sporadic audit that looks at operations directly instead of trusting their self-reports. CI can be green while the app is incoherent; this is the channel that sees it.

It is **one attestation layer, not acceptance.** A walk produces backlog rows. A fix is a station whose fulfilment attests it. Nothing here is a human sign-off. Appointed experiential acceptance (`epr flow note --purpose acceptance`) stays a separate, optional rung that may cite a walk doc.

## When to walk

- After an app change reaches a deployed or local surface: a branch finish that touched `app/`, an app deploy to alpha, or a `/deliver` pass.
- For a habit with a human surface, meaning its `checks:` name an `@browser-only` a2o feature. Today that is epr-atom-home, served-under-standing, hosted-human-lifecycle, hosted-cell-promised, doorway-failover, runtime-death-witnessed and witness-rows-signed. The habit's `invariant:` is the walker's goal, and the feature's `Given human "X"` is the persona.
- When a walk doc's coverage gaps name a next charter.

## Instruments (from `genesis/a2o`)

- `pnpm -s probe <url> [--as <FixtureHuman>] --out <slug> [--max 40] [--budget 240] [--viewport 390x844]`: signs in, enumerates everything that invites a click (links, buttons, ARIA widgets, `cursor:pointer`, through open shadow roots), then clicks each one from a fresh load. Outcomes are `navigated / in-page / PIXELS-ONLY / NO-EFFECT / UNCLICKABLE / popup / skipped`. `PIXELS-ONLY` and `NO-EFFECT` need the walker's eyes on the click shot. `cursorOnly: true` marks an affordance with no semantics. The run also records console, page and HTTP errors on load and per click, duplicate nav, external link statuses, and same-origin `links` to crawl next. A hard `--budget` plus a watchdog guarantee a report, marked `truncated` when cut short. Destructive labels are never clicked.
- `pnpm -s look <url> [--as …] [--scheme light|dark] [--scroll] [--click-testid <id>]`: one render with a capture.
- Run one browser at a time; workspace RAM is tight. Read-only on shared alpha: no typing, no submits. The probe skips create, send, join, vote and similar labels; don't hand-click around that.
- Render before judging. A probe outcome is evidence, not a verdict.

## Finding classes

Tag each finding with ONE heuristic: H1 system status · H2 real-world language · H3 control and freedom · H4 consistency and standards · H5 error prevention · H6 recognition over recall · H7 flexibility · H8 minimalist design · H9 error recovery · H10 help. Severity: **BLOCKS** (the persona cannot proceed), **CONFUSES** (could misread or get lost), **POLISH** (looks off). Owner class: `component-fix`, `design-decision`, or `substrate:<layer>` (the cause is below the UI, for example a session that does not cross a bundle seam). Fuzzy incoherence matters most: "this felt wrong", even when nothing technically failed.

## Output: one backlog file and one walk doc per view

**Findings are backlog rows.** Write one row per finding in a backlog file for the walked surface,
`genesis/data/timeline/backlog/<YYYY-MM-DD>-walk-<view-slug>.md`. A walk file is not a declared row ledger
(`genesis/data/timeline/backlog/.epr-meta/timeline-backlog.ledgers.md`), so a `#` table there declares no row.
Declare each finding as a heading `## Row <N> — <one-line title>` (N counts from 1 within the file; `flow/backlog.rs` is the grammar's authority for the other separators it accepts), or as a table whose header's
first cell is `Row`, and put the finding's facts under it. `epr flow backlog` then reads the row as the intent
`backlog:<file-stem>/row-<N>`, its stable head, so never renumber, reuse or delete a row to close it: write its
outcome in the row. Two headings, or two table rows, with one number name no row. Order the first walk's rows BLOCKS, then CONFUSES, then POLISH; later
walks append.

**The walk doc is the evidence.** `genesis/a2o/walks/<view-slug>.md`, in a flat directory, holds the
frontmatter, the view's summary and, per finding, the facts a fixer needs, each filed under its row's head. It
has no checkboxes: nothing in it is a station or a gap.

```
---
view: <route pattern or decision name>
urls: [<concrete URLs walked>]
personas: [anonymous | <FixtureHuman> (signed in)]
surface: <owning component/source files>
habit: <habit id or none>
walked: <date> · <target> · <walker charter(s)>
backlog: <the backlog file holding this walk's rows>
recheck: cd genesis/a2o && pnpm -s probe <url> [--as X] --out recheck-<view-slug> --budget 180
---
# <View>: persona walk

<2-3 lines: what this view is for, as the persona experiences it, and whether it delivers that.>

## Findings

### backlog:<file-stem>/row-<N> · <SEVERITY>·<Hn> <one-line imperative title of the fix>
- Persona / route: …
- Repro: numbered steps from a cold load
- Expected (as persona): …
- Observed: the fact in words (status, console line, visible text). Start with "Verify first:" when environment-suspect.
- Source: file:line, or the grep that finds it
- Owner class: component-fix | design-decision | substrate:<layer>
- Depends on: <row heads> | none
- Done when: an observable check (usually the recheck plus what must now be true)
```

A finding is self-contained: a fixer reads only it and the frontmatter. A pattern that spans views gets one
doc named for the decision (for example `pillar-nav-coherence.md`). A substrate cause gets one doc named for
the layer, and its findings are investigations with a concrete first probe.

## The walker owns its evidence: no loose ends

Screenshots are expensive scratch, never the record. Before reporting done, the walker:
1. writes or appends the walk doc(s) in text: every observed fact in words, never "see screenshot";
2. deletes its own capture directories (`genesis/a2o/reports/{probe,look}/<its slugs>*`) and verifies with `ls … | grep <slug>` returning nothing;
3. reports the doc paths, finding counts by severity, and the coverage it did not reach (the next charter).
A walk that leaves image directories behind, or hands a parent "go look at these shots", is unfinished.

If the harness refuses a subagent's file write, the walker returns each doc's full text under `=== FILE: <path>` lines and the dispatcher places them. It never routes around the refusal with shell redirects.

## Burn-down: a fixer answers rows with a station

1. Declare the fix as a station under the walked surface's habit (the doc's `habit:`), with `epr flow station
   add <habit>/<Name> --title <text> [--checks <id,…>]` (the `station-keeping` skill holds the verbs), commit
   the stations file, then claim it (`valueflow-authoring`). One station may answer several rows of the same component.
2. Fix within the finding's owner class. A `design-decision` finding is decided where the row says, which is
   not the fixer's call when it is a value or product choice: surface it to the conveyor's ceiling menu instead.
3. Run the finding's **Done when** check, normally the doc's `recheck`, judged against the finding. Compare
   before and after in words.
4. Fulfil the station through `valueflow-authoring`. The report names the rows it answers, holds the before/after
   facts, the recheck outcome and the commit; this fulfilment is the attestation. Write each answered row's
   outcome in the row. Never tick a box by hand.
5. Delete the recheck's captures.
A recheck that surfaces a NEW issue appends a new row to the same backlog file. It never widens the claimed station.

## Dispatching walkers and fixers

Subagents do not discover skills. Every dispatch prompt must carry the instruments, the doc format, the read-only rules and the evidence-ownership duty above, or point at `.claude/skills/ux-walk/SKILL.md` and say "follow it exactly". Give each walker ONE charter: a persona, a goal (a habit's invariant when there is one), and a starting territory. Use one charter per agent, and one agent per station on burn-down. Fixers touching the same component run in sequence, not in parallel.

## Integration

- `looking-at-frontend`: the render rails and their blind spots (no emoji font, no WebGL2 in headless).
- `/deliver`: the `@elohim-visually-validated` tag on a headline scenario is meaningful when that scenario's view has no open BLOCKS station.
- `delivery-stasis`: the walk's backlog rows (`epr flow backlog`) and the stations answering them are what the conveyor drains.
- `story-harvest`: a fixed BLOCKS finding that guards a real regression is a candidate a2o scenario.
