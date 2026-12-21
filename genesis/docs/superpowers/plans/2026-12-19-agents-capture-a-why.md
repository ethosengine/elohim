---
title: "Agents capture a why: one sprint to make a finding recordable, readable and closed on a device"
id: agents-capture-a-why-plan
status: Active
class: process-meta
date: 2026-12-19
steward: human:matthew
context-tier: disclosed
serves: [agents-arrive-briefed]
graduation-trigger: >-
  The five stations this plan tells (all but Notes-cross) read fulfilled and accepted, and the
  end-to-end check of its Verification section passes on shem and on ethosengine.
cites:
  - "reasoning-on-an-epr-design | The design this sprint implements on one device: its stations, the one verb in flight and closing at fulfilment | sha256:11e3c792c800cddb | path: genesis/docs/superpowers/specs/2026-12-19-reasoning-on-an-epr-design.md"
  - "placement-read-and-notes-store-design | Owns the file-level design of notes by subject (its 2.1) and one store per repository (its 2.3), which steps 2 and 4 implement as written | sha256:bcab6875653272a9 | path: genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md"
  - "agents-arrive-briefed-plan | The plan of the habit served; its Step 4 names the landings this sprint takes the notes slice of | sha256:26a1214a7c89914a | path: genesis/docs/superpowers/plans/2026-11-22-agents-arrive-briefed.md"
---

# Agents capture a why

Approved by the steward on 2026-12-19. Drafted by a Claude session on shem.

## Context

The reasoning-on-an-EPR design (`genesis/docs/superpowers/specs/2026-12-19-reasoning-on-an-epr-design.md`,
cited above) says a reason is three records the tree already keeps
and declares four stations under `agents-arrive-briefed`. Today an agent can write a finding with
`epr flow note`, but the note is lost with its worktree, stops showing once its file is edited, and
nothing asks an agent to write it or to close it.

**Sprint outcome:** on one device, any agent (Claude or Codex) records a cause with one verb
against the station it holds; the next agent at that station reads it from any checkout, after
edits; the context read shows the governing position's reason; fulfilment reports findings left
open. No entry type, note kind or register is added.

**Out of this sprint:** Notes-cross (second sprint; waits on Cross-live-proof, a compartment field
and the standing-consent clause) and all mishpat changes (batched re-genesis).

## Sizing (read on the dev tip, 2026-12-19)

- **L1 (notes by subject)** is designed to file level in the placement spec §2.1: new
  `flow/closures.rs`, changes in `flow/read.rs` (650 lines), `flow/context.rs` (953),
  `flow/concerns.rs` (598). Contained. The spec's L1 also bundles gate and habit resolver work
  (§2.2); this sprint takes only the notes slice of L1 and leaves §2.2 to the placement plan.
- **L2 (one note store per repository)** is the large item: new `flow/plane.rs`, 51
  `SidecarFlowStore::open(` sites in 29 files, about 34 raw joins, seven non-Rust readers
  (`shift_state.py`, `shift_reconcile.py`, `habits-project.py`, `saga-status.py`, `gate-impact.mjs`,
  `memory-index-projection.py`, `local-view-browser.mjs`), a fold verb, one open decision on
  `actors.jsonl`, and a Codex sandbox check. One landing, selecting twelve gates, with a
  second-device run on ethosengine required before it is called met. This is the sprint's risk.
- `epr-cli` is `publish = false`. The plan of record says no version bump and no Edge roll; a
  device note of the drafting session says an eprfs change dispatches Edge. Settle it by running the fleet-roll
  preflight on the candidate head before assembling each landing.

## Stations

Declared in `genesis/agentic/.epr-meta/agents-arrive-briefed.stations.md` (version 15 when this plan was written), which is
the declaration; these lines refer to it. Notes-by-subject and One-note-store are the notes slice
of the placement design's landing L1 and its landing L2, declared as stations so the work can be
claimed.

- [ ] **Finding-on-the-work** — the guidance an agent receives for a diagnosed cause is one note addressed to its claimed station (serves agents-arrive-briefed)
- [x] **Notes-by-subject** — the context read gathers a target's notes by address and by subject, marks a note written against different bytes, and omits closed corrections (serves agents-arrive-briefed)
- [x] **Position-reason-read** — the placement read shows, for a target, the governing position's own reason and any open correction against it, each with its source address, once notes are gathered by subject (serves agents-arrive-briefed)
- [x] **One-note-store** — a note written in a worktree is read from the main checkout and survives the worktree's removal (serves agents-arrive-briefed)
- [x] **Findings-closed-at-fulfilment** — a fulfilment report dispositions each open finding on its station as became a position, superseded, or understood with no action (serves agents-arrive-briefed)

Notes-cross is declared and is not told here; it is a later sprint.

### Follow-on stations (declared 2026-12-20)

Attribution-fail-closed exists because a ruling to fail closed inside epr-cli was withdrawn on 2026-12-20: the actor reader takes its lock with try_shared and rejects the whole log on any decode error, so a probe in epr-cli is racy. The work is kept on local branch `feat/attribution-fail-closed` (commit 5867870100). The fix belongs in the reader (epr-rea), which selects an Edge roll and is the steward's call to schedule.

Reads-write-nothing exists because two device-runtime reads write, so a Codex read-only sandbox cannot run epr, and `Finding-on-the-work` is only partly verified for Codex.

Sandboxed-step-writes-notes was declared on 2026-12-20 after the review of One-note-store. Since dev 7d3fbb828bc9 a note written from a linked worktree goes to the main checkout's store, which is outside the workspace of a Codex shift step, so that step's note and fulfil writes are refused. The cure this plan's step 4 took from the placement design (one more writable root, the main checkout's `.eprfs/status`) was tried with Codex 0.179.0 and stops the sandbox from starting: `bwrap: Can't mkdir /projects/elohim/.eprfs/status/.git: Permission denied`. The store directory is owned by another user than the one the step runs as. That change was dropped; its evidence is under `genesis/local-dev/capture-a-why/ons-cure/`. Two ways were left: change the owner of the store directory, or a relay that records the note for the step outside its sandbox. The relay was recommended, and on 2026-12-21 the steward said to go ahead.

The relay landed on dev at 34af7f2764f2 (contract `flow-note-relay@1`; `genesis/agentic/SHIFT.md`, "Notes from a sandboxed step"). The launcher gives each agent step a relay directory inside its worktree. Inside the sandbox `epr flow note` checks the note, writes one request there and exits 0 with a `DEFERRED` line. After the step, outside the sandbox, the launcher records each request with an argument list it builds itself from the request's target, kind and reason. Only observations and corrections are relayed. A claim, a fulfil and an actor claim made from a sandboxed worktree are refused, each naming the cause. No setting gives the step a writable root outside its worktree. The station is fulfilled with concerns: no live Claude step has run through the relay, and a crash between a request's run and its outcome can record one note twice. What the relay leaves open is in backlog `shift-launcher-lease-and-session-adaptation`, section 2026-12-21: two conditions for re-arming the launcher, which is dormant, and three follow-ups.

- [ ] **Attribution-fail-closed** — an attributed record is refused, naming the store and the cause, when the device actor store is present and cannot be read, and the reader waits a bounded time for the lock before it says so (serves agents-arrive-briefed)
- [ ] **Reads-write-nothing** — a read-only epr command writes nothing on the device, so a seat in a read-only sandbox can run it (serves agents-arrive-briefed)
- [x] **Sandboxed-step-writes-notes** — a Codex shift step working in a linked worktree records a flow note in the device's one note store (serves agents-arrive-briefed)

## Order of work

### 0. Land what exists (no code)
- Land branch `docs/reasoning-on-an-epr` on dev: spec commit apart from the stations and habit
  commits (they select `genesis/agentic` gates). Check the lane first.
- This plan, the two precondition stations and the `After:` edge ride the same branch.

### 1. Finding-on-the-work (guidance; no Rust)
- One paragraph, stated once, in the root-gospel package
  (`.epr-meta/elohim/packages/agentdocs/elohim-root-gospel.json`, the "When you are corrected"
  section becomes "When you learn a cause or are corrected"), then re-project CLAUDE.md and
  AGENTS.md. Text: the verb of spec §5, "address the finding to the work, not to the file", and
  until One-note-store lands, `--root <main checkout>` from a worktree.
- The same two lines in `valueflow-implementer` and `valueflow-reviewer` (package masters under
  `.epr-meta/elohim/packages/skills/`, then re-project), since those seats hold a station.
- Check the session-open byte budget before and after (92,592 of a soft 95,000 on 12-19): cut an
  equal number of bytes from the paragraph it replaces.
- Verify: dispatch one subagent and one Codex step, each handed a station and a cause and not the
  verb; each records the note on the station. Fulfil with both transcripts.

### 2. Notes-by-subject (Rust, one landing)
- Implement placement spec §2.1 as written: `flow/closures.rs` (`ClosureIndex`, lifted from
  `concerns::corrections`), `notes_across_with` and `LabelMatch` in `flow/read.rs`, the NOTES
  render in `flow/context.rs`. `concerns --corrections --json` stays byte-identical
  (`tests/flow_concerns_corrections.rs`, `genesis/a2o/steps/devflow/run-plane.steps.ts:365`).
- Station-addressed notes already bind to a record (`note.rs:2075-2092`); add a test that a note
  on a station reads back after the stations file is reworded.

### 3. Position-reason-read (Rust, same landing as 2)
- `flow/context.rs` GOVERNANCE section (`:930-936`) prints, per bound policy, the reason with its
  source: the binding's `why` if authored, else the registry row's `why`. Reuse the fallback that
  already exists in `eprfs-meta/src/evaluation.rs:583-588` (`binding.why.or(policy.why)`); lift it
  to one function both callers use. `epr explain --json` gains the same resolved field, so its
  `why: null` on bound policies ends.
- Open corrections against the policy row print in the same section, using the ClosureIndex of
  step 2 with the registry file's label.
- Capped: at most the reasons of rules that match the target, each cut to one line with its
  address, so the read stays small.

### 4. One-note-store (Rust and scripts, its own landing)
- Implement placement spec §2.3 as written: `git::main_checkout`, `flow/plane.rs`, the sweep of
  open sites, the seven non-Rust readers in the same landing, `epr flow store fold` (dry by
  default).
- Before coding: decide the `actors.jsonl` question by reading `flow/memory/validation.rs:660-672`
  and `:938-941`, as the spec requires; run one Codex step that records a note to settle the
  sandbox writable-root question.
- The fold on shem then ethosengine is an act under covenant: dry run, review, `--apply` once,
  re-run shows 0 new.
- Afterwards remove the "`--root <main checkout>`" stopgap from step 1's paragraph and re-project.

### 5. Findings-closed-at-fulfilment (Rust, small landing after 2)
- `flow/fulfill.rs`, the task-report arm (`:433`, `:557`): after a successful fulfil on a station,
  list notes of kind observation or correction on that station with no closing note, and print
  `findings left open: <n>` with each address and the closing command. It reports; it does not
  refuse (the spec rules out blocking fulfilment).
- A disposition is an existing closing note: `epr flow note --on <station> --kind observation|ruling
  --closes <finding CID> --reason 'became <policy id@version | guard | .epr-meta path>' |
  'superseded by <CID>' | 'understood, no action: <history; redundant path>'`. Today `--closes`
  is indexed for corrections only; extend `ClosureIndex` to index a closure of an observation on
  the same subject. No new flag, kind or field.
- `valueflow-implementer` and `valueflow-reviewer` each gain one line: disposition open findings
  in the report.

## Landings and gates

| Landing | Contains | Gates (from the placement spec's computation) |
|---|---|---|
| A | spec, stations, plan, habit delta | docs and `genesis/agentic` governance only |
| B | step 1 guidance | projection check; no cargo |
| C | steps 2 and 3 | the "L1 nine": cargo-bridge, jenkins-bridge, eprfs, eprfs-live-corpus, orchestrator, orchestrator-tree, address-profile-lint, memory-ceremony, rust-style |
| D | step 4 | the nine plus agentic-shift, genesis-a2o, genesis; second-device run on ethosengine |
| E | step 5 | as C |

C and E can merge into one landing if E is ready when C's gate starts; D stays alone. Recompute
each gate set with `node genesis/orchestrator/gate-runner.mjs --changed-file-list --names` on the
real diff, and run the fleet-roll and doc-cut preflights by hand before assembling.

Parallelism: steps 2, 3 and 5 touch the same crate and share one build slot, so one seat does them
in order. Step 4 is a second seat in its own worktree with its own cargo target. Step 1 is a third,
non-cargo seat (a Codex leg fits).

## Verification

- Per station: its `Verify:` line, run and quoted in the fulfilment report; a reviewer seat that
  did not do the work records the verdict; acceptance is the steward's.
- Story: extend `genesis/a2o/features/devflow/agent-arrives-briefed.feature` with one scenario,
  "an agent that learns a cause leaves it on the work, and the next agent reads it there", through
  the blind-reader loop, committed with landing C.
- End to end, on shem after D: in a fresh worktree, record a finding on a claimed station; remove
  the worktree; from the main checkout `epr flow context <station's habit atom>` shows it; edit a
  file bound to a policy row and `epr flow context <file>` prints that row's reason; fulfil the
  station and see the finding listed as open; close it and see it gone. Repeat the store read on
  ethosengine.
- Each landing ends with one delta line on `agents-arrive-briefed.habit.md` and
  `.claude/scripts/habits-project.py`. The habit stays red; this sprint moves four stations.

## Risks

- **L2's blast radius.** If a non-Rust reader lags, every shift refuses. Mitigation: all seven in
  the one landing, and a shift dry run before the push.
- **Gate cost.** Two or three eprfs gate runs. Do not touch a gate recipe in this sprint.
- **Budget.** The guidance paragraph must not grow the session-open sum.
- **Open steward questions** from the spec (Externalities on a position; Discussion as the place a
  challenge develops; habit-to-position reference; who amends the plan's "notes cross: no") do not
  block this sprint.
