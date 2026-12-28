# Plan (coherence-wrapped)

Writes a plan in this repository's own form, between a deterministic **pre-step** (target real gaps, not
re-plan settled work) and a **post-step** (land the plan auditable + name its work as stations). The writing
step (Step 3) is this command's own: no external planning skill is installed in any runtime here, and named work
is declared with the `station-keeping` skill (`.claude/skills/station-keeping/SKILL.md`). Same seam as
`/brainstorm`.

Plans the spec at: `$ARGUMENTS`

For a third-party conversion, use the source revision and selected journey from `app-port`.
If missing, ground them there first. Use the local destination spec, plan or habit for
`$ARGUMENTS` below. If none exists, start with topic discovery and propose a home.
Keep upstream behaviour separate from local commitments.

**Proposal only?** Use the reads and plan format below. Return proposed changes and open
decisions without writing files, declaring stations or making claims. For a mixed plan, apply
the write steps only to the authorized portion. Keep undecided work in prose.

## Step 1 — PRE: read what work already exists (deterministic)

```bash
epr flow context "$ARGUMENTS"                    # the spec's lines, notes and the habit that covers it
epr flow stations --arrival --session <id>       # the next unclaimed station under the active habits
epr flow report placement --focus                # what's testable vs BLOCKED-BY-ENV
python3 .epr-meta/elohim/lenses/prior-art/spec-coherence-index.py --query "<spec topic>"   # prior plans (compose, don't fork)
```

If the spec serves a habit that already has a stations file, read its stations with
`epr flow context <dir>/.epr-meta/<habit>.habit.md`: that is the work that exists, with its state. Plan around
it; do not re-declare it. A prose spec with no habit yet gets its bounded work named in Step 4.

This is the **FRONT fire point** of the Spec/Plan Compaction Loop
(`genesis/docs/superpowers/specs/2026-06-02-spec-plan-compaction-loop-design.md`, §4) applied to plans: surface
the canonical seeds + prior plans this work descends from so the plan is **born linked** (compose, don't fork).

## Step 1b / 1c — DISCOVERY and FRONT-DISCOVERY

Run `/brainstorm`'s Step 1b (semantic surfacing, JIT-scoped MemPalace, with its staleness guard) and Step 1c
(CLASSIFY-SUBJECT, MAP-PATH, ROADMAP-PRIORITY, and capturing complementary work to the backlog) for the plan's
spec, and carry the answers into the plan's opening context as plain text. Two plan-specific readings:

- The ranked **Sprint-N** the plan drains: quote the roadmap's readiness verdict, then trust the live station
  state from `epr flow context` over the roadmap prose where they disagree.
- If a plan's work is **BLOCKED-BY-ENV** (harbor / alpha-cluster / shem), those stations are held: do not plan
  them now; plan only the testable-on-`household-nodes` legs.

## Continuing an unfinished feature

When discovery finds earlier work, apply **Resume one unfinished feature** in `station-keeping`
before choosing scope. Use the existing plan as the starting point for Steps 3 and 4. Keep the
original promises visible, including held work outside this sprint. If another author owns the
decision, return the proposed change to them. A planning request alone grants no claim or acceptance.

## Step 2 — Scope rule (binding for this plan)

- Plan only work that is not yet done: stations that are unclaimed (implement) or fulfilled and unaccepted
  (VERIFY via a reviewer or ci-investigator; a ticked box is a rendering of the ledger, never the verdict).
- Do **NOT** plan work that is `BLOCKED-BY-ENV` (held — you can't validate it) or already accepted. Scope to
  the rung the ROADMAP places this plan on.
- Compose from the prior plans/seeds surfaced by **both** lenses (lexical + semantic); extend, don't fork. A
  CANONICAL/near-duplicate match from *either* lens binds you to compose.

## Step 3 — Write the plan

Write it yourself, scoped to exactly those gaps. A plan here is a story told around stations:

- **The story** — the order of attack and the reason for it, what each stage needs from the one before, and
  the risks. Prose, not a task list.
- **One reference line per station** it tells, `- [ ] **Name** — title (serves <habit>)`. A station is a stage
  of the habit's process, sized so that one seat can claim it, produce it and have it reviewed; prefer a short
  noun phrase for its name that will still be true after the work is reworded. Nothing may follow
  `(serves <habit>)` on the line: notes and journal go in their own paragraph under it.
- **Per station, what done means** — the files it touches, the gate project that checks it (`just gate
  <project>`), and the highest rung of "Done is a rung" (root CLAUDE.md) it climbs to: the gate's test step,
  the a2o scenario under its `@concern:` tag, or a multi-peer measure. Tests come before the change they prove.
- **`After:` order** only where a later station genuinely needs an earlier one's result.

Do not restate the station verbs here; `station-keeping` holds them, and `valueflow-authoring` holds the work
of one station (claim, produce, verify, fulfil, accept).

## Step 4 — Record the authorized plan and its stations

The plan MUST carry PLACEMENT frontmatter so it's instantly auditable (never a no-status orphan):

```yaml
---
title: <name>
id: <slug>               # required at birth: a plan with no id is refused when it is written
status: Draft
serves: [<habit id>]     # the habit(s) whose stations this plan tells
cites: [<spec path>, <the habit atom it serves>]
domain: D#               # the MAP-PATH concern-domain (Step 1c)
sprint: <Sprint-N | verify-track | vision-deferred>   # the ROADMAP rung (Step 1c)
# requires_env: [<env>]   # if its tasks can only be validated on a specific node/cluster (a ROADMAP §3 HELD leg)
---
```

**BORN LINKED (§4.3):** `cites:` is **front-loaded** from the seeds surfaced at Steps 1 + 1b, not threaded in
afterward — list the spec being planned, the prior plans (lexical + semantic) you composed from, and the
habit atom the work serves. `cites: []` is legitimate only when both lenses came back empty and the semantic lens was
not stale.

**SEAL the cites (born-linked, deterministic)** — front-loaded `cites:` are plain paths; content-address them
in one shot so they survive the target relocating and carry a discovery hint (the cite-seal postHook nudges if
skipped):

```bash
epr flow cites seal <new-plan-path>   # assign-id + path-cites → envelopes + verify
# if it flags title-default descs, author relationship hints: epr flow cites describe <plan> --slug <ref> --desc '<hint>'
```

Reuse the declarations found above. For genuinely missing work follow `station-keeping`:

- **Named work becomes stations.** `epr flow station add <habit>/<Name> --title <text> [--after …]` for each
  missing stage, or `epr flow station adopt <plan>` after checking the full scope it would change.
  Keep one reference line per station, `- [ ] **Name** — title (serves <habit>)`, with the story around it.
- **Unnamed `**Step N:**` checkboxes stay as the author's drafts.** They are working items, not declared work.
- Check the resulting plan with `epr flow context <plan>`. Hand off the next ready station and check,
  or the decision still needed.

Each station is claimed and fulfilled by `valueflow-authoring`; a ticked box is the ledger's rendering of a
fulfilment, never typed, and "done" is earned by acceptance, not asserted.
