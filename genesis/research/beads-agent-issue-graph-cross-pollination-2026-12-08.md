---
title: "Beads: an agent's issue tracker, read against the flow ledger for the drift between plans and their records"
id: beads-agent-issue-graph-cross-pollination-2026-12-08
status: Minted (v3, 2026-12-08; three readings in one day; the steward ruled the seat of a station and the takes were minted the same day; no challenge pass)
version: 3
date: 2026-12-08
cites:
  - "epr-rea-valueflow-fabric | the fabric design whose commitments (workflow is a projection, state is a fold, the container is an EPR) and whose class C ruling for Intent this note measures the plan stations against | sha256:1cec32527dbff6d7 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "unattended-gate-carry-plan | the plan whose eleven stations, 39 commits and three projected versions are the measured case of drift in this note; read, not edited | sha256:3877a4fbc9be6a86 | path: genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - genesis/research/context-engineering-primary-sources-cross-pollination-2026-08-13.md
  - "agents-arrive-briefed-plan | the plan whose placement brief, gap G2 (task goal never reaches the per-prompt slot) and what-crosses-devices table the second reading measures one session against | sha256:26a1214a7c89914a | path: genesis/docs/superpowers/plans/2026-11-22-agents-arrive-briefed.md"
  - "dialogue-stasis-loop-design | defines the five viable-system jobs and the audit channel that the third reading places our primitives and beads against | sha256:0e20bb1b3465379d | path: genesis/docs/superpowers/specs/2026-10-30-dialogue-stasis-loop-design.md"
  - "working-version-sdk-standard-design | the standard that a working version is its own document and never the one published values are projected into, which the third reading applies to plan documents | sha256:ab3fb4bd3251e692 | path: genesis/docs/superpowers/specs/2026-10-04-working-version-sdk-standard-design.md"
takes:
  - "T1 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T2 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T3 | agentic-harness-borrows-backlog#18"
  - "T4 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T5 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T6 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T7 | agentic-harness-borrows-backlog#19"
  - "T8 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
  - "T9 | agentic-harness-borrows-backlog#19"
  - "T10 | agentic-harness-borrows-backlog#20"
  - "T11 | file: genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
---

# Beads Cross-Pollination — December 2026

**[Beads](https://github.com/gastownhall/beads)** (`bd`) is Steve Yegge's issue tracker for coding agents: work items in a versioned SQL database (Dolt), linked by typed dependencies, with a query for "what is ready to claim". Its pitch is one sentence of its README: it "replaces messy markdown plans with a dependency-aware graph" ✅ (`BD/README.md:15`). We read it for one question, the steward's of 2026-12-08: how do we stop the work a session does from drifting away from the plan it serves?

**The single most important lesson: beads does not keep a plan document and a tracker in step. It has no plan document.** A work item is created once, gets a name that no later write changes, and every state change is a write to that one record. There is nothing to reconcile because there is one place. What it enforces is small (an atomic claim, a guarded close); nearly everything else it does about drift is prose injected into the agent, or a detector someone has to remember to run.

**The steward's intuition was that `.epr-meta` has been converging on this. The source says: partly, and not through `.epr-meta`.** Beads has no counterpart to `.epr-meta` (rules scoped to a directory that fire at the moment of action). What has converged on beads is the flow ledger together with berth and the habit register. Between them we hold every primitive beads has, and several it lacks: signed device records, actors that are registered and not typed, review and acceptance by a seat that did not do the work. What we lack is the one structural property beads is built around: a unit of work with a stable name, held in one place, cheap to write and cheap to read. Our plan stations have none of those four today, and that, more than any missing feature, is the drift.

**This note holds three readings, made the same day.** The first, from here to **Open questions for the steward**, reads beads for where a unit of work lives. The second (**Second reading: beads as an agent harness**) reads it from the seat of an invoked agent: what it is handed, what it holds in flight and what the next agent finds. The third (**Third reading: translating the lessons onto our primitives**) runs the proposals through the local-first, design-gate and gradient lenses and the viable system model. A reader short of time can take this lead, the six observations under **Our reading of the drift**, and the third reading.

Method: three Sonnet readers over a shallow clone (data model; storage and sync; agent steering), then one pass by the orchestrating seat that re-read the load-bearing claims in source and measured our own ledger (details under **Method + credit**). **Verification key:** ✅ read directly in source by the orchestrating seat · ◐ one reader's report, not re-read · ⚠ inferred or from the project's own prose only. Abbreviations: **BD** = `genesis/research/repos/beads/` at commit `c9d5848a` (clone it with `./genesis/research/research.sh clone beads`); **FL** = `elohim/eprfs/epr-cli/src/flow/`; **the drift entry** = `genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md`, whose causes 1–5 and fixes F-a to F-f this note refers to by those names.

---

## Lineage and guard (read first)

- **What it is and how fast it moves.** Go, MIT licence, module path still `github.com/steveyegge/beads` under the `gastownhall` organisation ✅ (`BD/LICENSE`, `BD/go.mod:1`). Latest tagged release 1.3.4 on 2026-11-04, with an Unreleased section above it ✅ (`BD/CHANGELOG.md:8, 6654`). The tree holds 4,240 Go files and a 17,287-line changelog, and the head commit is pull request #8633 ✅. It is built largely by agents at high tempo. Cite it for mechanisms and scars, not for stability.
- **Five storage designs in about a year** ◐ (`BD/CHANGELOG.md:12236-12687, 11825-11829, 10911-10918`): issues as JSONL files in git; then SQLite with a background daemon and a hand-written three-way merge; then a Dolt server; then embedded Dolt as the default at 1.0.0 (2026-04-02), with the daemon, the JSONL sync layer and SQLite all deleted; then PostgreSQL and MySQL adapters that landed and were rolled back before a release, for "complexity at odds with... as simple as possible". Each reversal is a lesson about where truth lives, and lesson 5 below uses them.
- **Its own boundary.** The charter says beads owns "issue tracking primitives" and "should not know about orchestration layers built on top of it"; agent routing, assignment strategy, scheduling and workflow semantics belong to the layer above ✅ (`BD/engdocs/PROJECT_CHARTER.md:11-39`). That layer is Gas Town (and Gas City), which is not in this clone and was not read. Core still ships `mail`, `merge-slot`, `swarm`, `gate` and `human` commands ◐, so the boundary is a direction, not a fact.
- **It does not track its own work in public with itself.** The repository's root `issues.jsonl` holds one record; the project uses GitHub Issues publicly and an internal ledger for maintainers ◐ (`BD/AGENTS.md:33-34`). The 31 files under `BD/release-gates/` are agent-written release verdicts ("Review bead: be-r0za (closed, verdict: pass)") that no program checks ✅ for the sample read (`BD/release-gates/be-3b4e-gate.md:1-12`), ◐ for the absence of a checker.
- **Prior coverage.** One table row in the context-engineering survey, which called beads the "closest public shape to our backlog/valueflow as an agent-readable structure" (`genesis/research/context-engineering-primary-sources-cross-pollination-2026-08-13.md:159`). This note supplies the reading that row asked for.

---

## What beads is, mechanically (only what bears on drift)

| Mechanism | How it works | Grade, cite |
|---|---|---|
| **A work item** | One row in an `issues` table. Its identity is the `ID` field alone. Title, description, status, assignee and everything else are mutable columns of the same row | ◐ `BD/internal/types/types.go:20-223` |
| **Its name** | `prefix-<hash>`, where the hash is SHA-256 over `title\|description\|creator\|nanosecond timestamp\|nonce`, truncated and written in base 36, three to eight characters. Minted once at creation and not recomputed when the title or description changes. The docs call it "content-based"; with a timestamp and a nonce inside the hash it behaves as a random name. The collision probe looks only at the local database | ✅ `BD/internal/idgen/hash.go:55-58`; ◐ `BD/internal/storage/issueops/create.go:369`, `helpers.go:329-342` |
| **Relations and "ready"** | Nineteen named relation types; four of them block (`blocks`, `parent-child`, `conditional-blocks`, `waits-for`). Whether an item is blocked is a stored column, recomputed to a fixed point inside the transaction that changed an edge or a status. "Ready" is a filter on that column, and the read works around a flag it can tell is stale | ✅ `BD/internal/storage/sqlbuild/ready.go:241-252`, `BD/internal/storage/issueops/blocked_state.go:183-194`; ◐ `types.go:1471-1559` |
| **Claim** | One conditional `UPDATE`: set the assignee and `in_progress` where the row's lock value still equals the value read in the same transaction and the status is claimable. The loser gets a typed conflict. Re-claiming your own item is a no-op | ✅ `BD/internal/storage/issueops/claim.go:30-35, 79-170` |
| **Lease** | A claim carries a lease, five minutes by default, kept alive by `bd heartbeat`. Leases live in a table local to one machine and are not versioned. `bd reclaim` returns a dead worker's item to open; the docs say to run it from a supervisor on a timer, and no built-in reaper was found | ✅ `BD/internal/storage/issueops/lease.go:21-28`; ◐ `lease.go:941-1060`, `BD/cmd/bd/reclaim.go:20-70` |
| **Close** | Refused for a template. Unless `--force`: refused when pinned, when the actor is not the assignee, when a child is open, when a blocker is live, or when a gate is unsatisfied. The reason defaults to the word "Closed". The closing session's id is recorded from an environment variable and left empty if the variable is unset | ✅ `BD/internal/storage/issueops/close.go:43-80`, `close_guard.go:64-82`, `BD/cmd/bd/close.go:25-32, 624` |
| **No review step** | Nothing separates "the implementer says done" from "done". Relation types named `approved-by`, `validates` and `attests` exist, and only display code reads them | ◐ `types.go:1489-1500`, `BD/cmd/bd/show_refs.go:118-140` |
| **Who the actor is** | A string nobody verifies: `--actor`, then `BEADS_ACTOR`, then `BD_ACTOR`, then `git config user.name`, then `$USER`. The close guard's "must be the assignee" compares that string. No record is signed | ✅ `BD/cmd/bd/main.go:1168`; ◐ `BD/internal/httpapi/auth.go:25-27` |
| **History, in three planes** | Issue rows are versioned (every write is a Dolt commit by default). The per-issue audit table was moved off the versioned plane and no longer replicates, because it was "touched by ~80% of dolt commits and is the primary driver of unbounded reachable-history growth". Leases and heartbeats were never on it | ✅ `BD/internal/storage/schema/migrations/0062_events_dolt_ignore.up.sql:1-22`; ◐ `BD/internal/config/config.go:349` |
| **One store per repository** | From a linked git worktree, `bd` finds the main checkout's `.beads` through git's common directory. Overrides, in order: an environment variable, a redirect file, a database of the worktree's own | ✅ `BD/internal/beads/beads.go:1683-1699`; ◐ `BD/docs/reference/worktrees.md:10-75` |
| **Sync and merge** | Dolt remotes carry the issue data. `bd sync` pulls, checks conflict tables, recomputes the blocked flags, pushes, and halts on a conflict it cannot settle. It needed its own field-level three-way merge, because every mutation stamps `updated_at`, so "any two edits to the same issue on two replicas between syncs collide on that cell — even when the semantic fields are disjoint" | ✅ `BD/internal/storage/versioncontrolops/automerge.go:13-37`; ◐ `BD/cmd/bd/sync.go:21-45, 652-700` |
| **Priming the agent** | `bd setup` installs a session-start hook that runs `bd prime`, which injects the command list, a session-close checklist, the rules ("Do NOT use TodoWrite, TaskCreate, or markdown files for task tracking"; "Create beads issue BEFORE writing code") and stored memories. It runs again after a context compaction. Every hook handler read only injects text; none refuses an action | ✅ `BD/cmd/bd/prime.go:870-877`, `BD/internal/templates/agents/defaults/beads-section.md:4, 86-94`; ◐ `BD/cmd/bd/setup/claude.go:489`, `codex_hook.go:56-148` |
| **Detectors** | All on demand. `bd orphans`: an open item whose id appears in a commit subject. `bd stale`: untouched for N days. `bd mol stale`: every child closed, parent still open. `bd lint`: missing sections. The orphan check inside the default `bd doctor` is a stub that returns OK with the message "N/A (not yet implemented for Dolt backend)" | ✅ `BD/cmd/bd/doctor/git.go:1018-1031`, `BD/cmd/bd/orphans.go:25-36`, `BD/cmd/bd/mol_stale.go:15-28`; ◐ `doctor_conventions.go:12-13` |
| **Plans** | No checkbox document is kept in step with the tracker. `bd create --file` imports one item per heading, once. `/plan-to-beads` is a prompt that asks an agent to convert a plan into an epic and tasks, and notes that the "original plan file is preserved for reference" | ✅ `BD/integrations/claude-code/commands/plan-to-beads.md:1-70`; ◐ `BD/cmd/bd/markdown.go:19-24` |
| **Templates of work** | A "formula" is a declared template with steps, dependencies and gates. "Pouring" it clones the steps into live items with fresh names. Progress is closed steps over total. A "wisp" is the same thing kept local and unversioned, later squashed into one digest record or deleted | ◐ `BD/internal/formula/types.go:72-300`, `BD/cmd/bd/template.go:881-980`, `mol_squash.go:261-336` |
| **Evidence links** | An append-only `provenance_events` table binds an item to a commit, pull request, transcript or branch, with kinds `cut`, `claim`, `suspend`, `resume`, `handoff`, `commit`, `land`, `used`, and a `source` field so that an event reconstructed later can be told from one recorded at the time. Only the shape is checked. Close does not consult it. The decision record is marked Proposed | ✅ `BD/internal/types/types.go:1917-1944`, `BD/engdocs/adr/0003-provenance-event-log.md:1-70` |

---

## Our side, measured

What the primitives commit us to, in their own words. The epr-rea crate: "Workflow is a projection; the value chain is the model. A 'task list' view is derived by walking the chain; it is never stored as a first-class sequence", and resource state "is a pure fold over event history, never a mutable struct" (`elohim/epr-rea/README.md`, "The ontological commitments"). The fabric design: every commitment carries `in_scope_of`, "the container EPR accountable for it" (cited spec §2.5). The eprfs workspace: files are a projection of governed data, "without making the filesystem the source of truth" (`elohim/eprfs/CLAUDE.md`).

What the main checkout's ledger holds on 2026-12-08 (`.eprfs/status/flows.jsonl`, read directly; all ✅):

| Reading | Value |
|---|---|
| Records | 30,081: 18,184 events, 9,230 intents, 1,920 commitments, 742 processes, 5 specs |
| Plan stations known to the ledger | 8,783 station ids across 561 documents |
| Commitments the projector minted for a ticked box (provider `tool:decompose-claim`) | 1,495, on 1,426 distinct stations |
| Commitments made by a named actor (`agent:…`) | 55, of which 53 are on a station |
| Events that fulfil any commitment | 82, of which 17 are the reconciliation of 2026-12-08 |
| Review verdicts (`run:verdict`) | 61 |
| Measure readings (`run:observation`) in the same log | 16,040 |
| Carry plan: commits to the file, against versions of it the ledger has projected | 39 against 3 |
| Parent plan: the same | 35 against 5 |

About 27 stations were ticked for each one that was claimed through a verb.

### Our reading of the drift

The drift entry's five causes hold. Read against the primitives they are one condition: **the document is the source and the ledger is its projection, where the primitives say the reverse.** Six observations, the last four not in the entry:

1. **The station intent was classed as reconstructable, then given durable dependents.** The fabric design's own gate output reads "Intent: floor **C** (reconstructable from gap-items)" (cited spec, line 215). Class C is the ephemeral class. Commitments were classed A, and acceptance was later built on them. A durable promise `satisfies` an intent by its content address, and that address is recomputed from a file anyone may edit. The projector's comment says the station ids were "transcribed rather than improved" from the earlier Python tool so the two would dedupe (`FL/project.rs:980-982`).
2. **A station's address includes three things a write touches.** The whole document's body (`FL/project.rs:992`, the entry's cause 1). Its own state: the intent's first slot is `gap:open` or `gap:claimed` (`FL/project.rs:1008`), so ticking the box mints a different intent; the claim path knows this and takes "the LAST one in sidecar append order" by name (`FL/claim.rs:330-332`). And its position: the id is `<slug>#<n>` counted from the top of the file (`FL/gaps.rs:179`), so a station inserted above renumbers every one below. **Fix F-b as written removes the first only.** Its Verify step, "append a paragraph to a plan, re-project", passes while a tick or an inserted station still orphans the records.
3. **The author's own stable name is ignored.** The carry plan's stations are named `X1`, `X2b`, `F3b` by their author. `epr flow context` on that plan prints `plans__2026-12-02-unattended-gate-carry-plan#1` with "X1 —" as the first word of its description.
4. **The edit is the only write that travels.** The channel between the steward's devices is default-deny, and its allow-list names berth events, gate verdicts, landing records and artifact custody (`genesis/agentic/pool-policy.json`, `berth.channel.crosses`; `elohim/eprfs/epr-cli/src/peer.rs:63-77`). No commitment, fulfilment, review or acceptance on a plan station is on it. The entry's cause 3 (a worktree's sidecar) is the same fact one level down. A session that wants another device, or tomorrow's session, to know a station is done has one medium that reaches them: the checkbox and the prose around it, carried by git.
5. **The cheapest write cannot climb.** A tick costs one character in a file the session already has open. It produces a commitment whose provider can never be a registered actor (the entry's cause 2), so the cheapest mark of progress is the one mark that can never be reviewed or accepted. The verb path asks for a registered actor, a session, a claim, a brief, a report and a fulfilment.
6. **The reader is in the document.** The steward reads plans. Reviews are written into "station verdicts" tables in the plan because that is where they will be read. The ledger's reader is `epr flow context`, and nothing sends a person there.

**The house already holds the right pattern, twice.** The landing queue: "An intent atom is stable queue identity: only the change, trees, class, closures and optional predecessor participate in its CID... landing, withdrawal and dismissal are later observations of the same resource" (`FL/intend.rs:3-6`), and its records cross devices. The habit atom: a declared `id:`, its state and its evidence ledger in one file, and a generated projection that is checked before a push and not edited by hand. Plan stations are the one place where the identity is derived, the state lives in two places, and the projection is unchecked. Beads corroborates a rule we already follow elsewhere; it does not bring a new one.

---

## Lessons

### 1. A name is minted once, from nothing a later write touches

Beads mints the id at creation and no edit changes it (table, "Its name"). The rule is easier to see where beads broke it: every mutation stamps `updated_at`, so that one column made every pair of concurrent edits collide, and the project had to write a field-level merge to undo the damage (✅ `automerge.go:13-37`). A value that every write touches, placed where identity or merging depends on it, turns every write into a conflict. Our station address has three such values (observation 2). **Adjudication:** take (T1, T2). The open choice is what the name is; see the first open question.

### 2. One place holds the state, and the document is not that place

Beads keeps no checklist. A list of boxes is something `bd list` or `bd mol progress` prints (◐). Import from a document is one-way and happens once. **Adjudication:** take the direction and leave the prohibition. We keep plan documents because they have a reader and carry the reasons; what changes is what the document is authoritative for. It keeps the station's wording, its Verify and its rulings. The box is rendered from the ledger (fix F-c). Beads' own way of holding the line is a sentence in a prompt (lesson 7), and we should not copy that part.

### 3. The cheapest write is the true write

In beads, taking work is one command and finishing it is one command, each a single transaction, and the session id is picked up from the environment without being asked for (table, "Claim", "Close"). Nothing cheaper exists that an agent could do instead, because there is no parallel surface. Here the cheap act and the true act are different acts, and the cheap one wins 27 times in 28. **Adjudication:** take (T3). This is not an argument for less integrity. It is an argument that the first rung of the ladder must cost less than going around it, and that later rungs (review, appointed acceptance) add to the same record. The skill already records a claim when a brief file is written and a fulfilment when a report is written (`.claude/skills/valueflow-authoring/SKILL.md:63`), so an observer that turns an edit into a verb is an existing mechanism, not a new kind.

### 4. One store per repository, found the way git finds it

Beads resolves a worktree to the main checkout's store through git's common directory (✅ `beads.go:1683-1699`). This is fix F-d, already built elsewhere, and it comes with scars worth reading before we build ours (◐ `BD/docs/reference/worktrees.md:20-32, 55-75`; `beads.go:719-735`): a database a worktree made for itself was once preferred silently; inherited `GIT_DIR` and `GIT_WORK_TREE` can still choose the wrong workspace; and embedded mode allows one writer at a time. Our sidecar already takes an exclusive lock on the log for each append (`elohim/epr-rea/src/sidecar.rs:3-26`), so many worktrees writing one log is a case the store was written for. **Adjudication:** take (T4), with a refusal that names a stray worktree log where beads has a warning.

### 5. Records travel on the plane that carries the plan, and planes are sorted by how much their history is worth

Beads' five storage designs are five answers to "how does a second machine learn what the first one did". It ended with issue rows that sync, and audit events, leases and heartbeats that do not, after measuring that the audit table alone was in about 80% of its commits (✅ migration 0062). **Adjudication:** two things. Take (T5): station lifecycle records should cross the steward channel, since today they stop at the checkout (observation 4). Our records are content-addressed and append-only, so two devices' records combine as a set and need no merge resolver of the kind beads had to write. That advantage only holds once the address is stable; a union of records keyed on addresses that move is a union of orphans. Study (S2): 16,040 of our 30,081 records are measure readings sharing one log with commitments, and beads measured what that costs.

### 6. Readiness is recomputed at the write, for the items touched

Beads recomputes the blocked flag inside the transaction that changed an edge, and reading "ready" is a filter (✅ `blocked_state.go:183-194`, `ready.go:241-252`). Our projection is repository-wide, took about ten minutes on shem, and nothing runs it (the entry's cause 4). **Adjudication:** take (T6), as F-e: project one document when that document is written. A study item follows from it (S3): the projector mints an intent for every checkbox in 561 documents, and most of those stations serve no plan in flight.

### 7. Priming is automatic; detection is on demand, and on-demand detection is not run

This is where beads is weakest, and it is the exact question we brought. What reaches the agent without anyone asking is the session-start text (✅ `prime.go:870-877`). Everything that would notice drift afterwards waits to be invoked, and the one such check wired into the default health command returns OK without checking (✅ `doctor/git.go:1018-1031`). No hook stops a session that holds open claims (◐). The project's own skill text contradicts its injected rule about todo lists (◐ `BD/plugins/beads/skills/beads/resources/BOUNDARIES.md:28, 185` against `prime.go:876`). **Adjudication:** we already hold the stronger half: hooks that act at the moment of an edit, a session-start headline, and a rule that absent coverage is unmeasured and not zero. Take the narrow piece we lack (T7): the arriving session is shown the stations it or its predecessor holds open, and the closing session is shown the ones it marked without a record.

### 8. A record made after the fact says so

Beads' provenance design carries a `source` field so that "a consumer that later backfills derived events must be able to distinguish them from first-party recordings" (✅ `adr/0003`, Decision Drivers). In the same tree, `bd orphans --fix` closes an item with the reason "Implemented" because its id appeared in a commit subject (✅ `orphans.go:25-28`), which is the failure that field exists to prevent. Our reconciliation of 2026-12-08 recorded 17 fulfilments under `agent:reconciler@claude-opus-5-5`, an honest convention carried in an actor's name. **Adjudication:** take (T8): a typed slot for "reconstructed", and no tool of ours marks work done from a mention.

### 9. Closing every child does not show the parent's claim was met

`bd mol stale` lists parents whose children are all closed and warns that "child closure alone does not prove the epic's stated work is done" (✅ `mol_stale.go:15-28`). We hold this already and more firmly: a habit's status moves on evidence, and a plan with every box ticked does not turn its habit green. No take. It is a reason to keep the habit, and not the plan, as the unit that is finished.

### 10. What beads does not have, and we keep

An actor is a string; the assignee guard trusts it; a close is the implementer's word; the attestation edges are display; the release verdicts are unchecked files; nothing is signed (table rows "No review step", "Who the actor is"). Old closed items are summarised by a language model and the "original content is discarded", and history can be squashed (◐ `BD/cmd/bd/compact.go:45-58`, `compact_dolt.go:21-60`). Beads is a tracker for one trusting team on one person's machines. That is a fair design for its purpose and the wrong floor for ours.

---

## Is `.epr-meta` converging on beads?

The crosswalk, with our state for each beads concept.

| Beads | Ours | State |
|---|---|---|
| A work item with a minted id | A plan station (an intent in the flow ledger); a habit atom; a backlog cluster row; a landing intent | Four homes for a unit of work. The habit and the landing intent have stable names. The station is positional. The cluster row is positional too (`<cluster>#<row>`) |
| Blocking edges and `bd ready` | Recipe edges in a `ProcessSpec`; `@requires:` capability tags; `epr flow context <dir> --participate`; "the top red habit" | No edge between two stations. Order lives in the plan's prose |
| Claim, lease, heartbeat, reclaim | `epr flow claim` (a standing claim is refused unless `--supersede`); berth moor, claim, renew, release, shed | Have, and ours crosses devices where beads' leases are local to a machine |
| Close | Fulfil, then a technical review, then appointed acceptance | Have, with more rungs; the first rung is the costly one |
| Gate items (human, timer, CI) | Gate projects, leases, appointed acceptance | Have |
| `bd prime` | The session-start headline; `epr flow context <path>` | Have; neither lists a session's own open stations |
| `bd remember`, `kv` | The memory directory; governed recall | Have |
| Formula, pour, molecule | `ProcessSpec` and `Process`; a plan's checklist | Have the recipe. A plan is a hand-poured molecule with no link to a recipe |
| Wisp (local, unversioned work) | Session scratch; observation notes | No direct counterpart |
| `bd doctor`, `stale`, `orphans`, `lint` | `just status device`; `epr flow sense` and bounds; habit `checks:` | Have, and ours are bound to declared measures |
| Audit events, provenance events | Flow events; commit trailers; co-author events | Have. No typed slot for "reconstructed" |
| Compaction and decay | The memory-stasis loop; `held/`; `retire-when:` | Have, without discarding originals |
| Dolt remotes, federation | `epr peer serve`, channel roots, the crossing allow-list, `epr flow fold` | Have the plane. Station records are not on it |
| Rules about the tracker | **`.epr-meta`**: rules, habits and exits scoped to a directory, firing at the edit | Beads has nothing like it. Its nearest is a prompt and an on-demand `bd rules audit` over instruction files |

So the convergence is real and it is with the flow ledger, berth and the habit register taken together. `.epr-meta` is the part of our system beads has no answer to, and it is the part that makes lesson 7 cheap for us: we can put the correction at the edit, where beads can only ask.

---

## Verdicts

### ALREADY HAVE

Append-only records with content addresses, checked on read. Claims that refuse a second claimant. Leases and notes that cross devices. Registered actors, and acceptance by a seat that did not do the work. Session attribution from native context. Hooks that act at the moment of an edit. Recipes with declared meaningful edges. Status that moves on evidence. "Unmeasured is not zero". Discovered work captured as a missing node (the story-graph maintainer rule). A `supersedes` link on landing intents, and cite slugs that survive a file move.

### TAKE (proposed; none is ruled)

- **T1. A station's identity is its declared name inside a named container, and nothing a write touches.** The intent's hashed bytes hold the container's declared id and the station's own declared id (`X1`), as a landing intent holds only what is stable. The container is a scope minted from a declared name, the way `scope_of` mints one from the declared repository name (`FL/repository.rs:60`), and not the file's current bytes. No state, no position. A station with no declared id is not minted, and the check that says so names the line. Refines F-b; evidence, lesson 1. *Revised the same day on the steward's question: the container is the `.epr-meta` scope of the habit the station serves, not the plan document. See **The steward's first response**.*
- **T2. State leaves the intent; the tick is rendered from the fold.** `gap:open` and `gap:claimed` stop being part of the intent. Open, claimed, fulfilled, reviewed and accepted are folded from events on the one intent, and the box is written by the projector. This is F-c plus the state slot F-c does not mention.
- **T3. The floor rung is one verb attributed from the session, and a typed tick becomes that verb.** When an edit ticks a station's box, an observer records a claim under the acting session's registered actor, so the record can later be fulfilled, reviewed and accepted. A docs check is the backstop for a tick that arrived some other way. Replaces the `tool:decompose-claim` commitment; evidence, lesson 3.
- **T4. One flow store per repository, found through git's common directory.** A log found in a linked worktree is refused by name with the command that folds it into the main store. F-d, with beads' scars; lesson 4.
- **T5. Station lifecycle records cross the steward channel.** A declared measure whose kinds are the claim, fulfilment, verdict and acceptance on a station, admitted to `berth.channel.crosses`. New; lesson 5. The data-entity design gate applies, and its head-plane question is answered by stations in flight, not by 8,783.
- **T6. Projection is per document and happens at the write.** F-e, triggered by the edit and by a landing's settle step; lesson 6.
- **T7. Arrival and close name the session's own open stations.** One more line under the session-start headline, and one check when a session stops; lesson 7.
- **T8. A record made after the fact says so in a typed slot**, and no tool marks work done from a mention; lesson 8.

### STUDY

- **S1. Blocking edges between stations and a ready front.** Beads computes waves of claimable work from an epic's graph (◐ `BD/cmd/bd/swarm.go:19-60`). Ours would come from recipe edges. Worth it only if plans stay the unit; see the fifth open question.
- **S2. Planes for the flow log**, by how much each record's history is worth (lesson 5).
- **S3. Which checkboxes are stations.** Only plans that serve a habit in flight, with the rest left as documents. This would also shrink the projection that F-e has to make fast.
- **S4. One intent shape with a declared name for backlog rows, stations and landing intents**, so a concern keeps its identity as it moves from a research take to a cluster row to a plan station, where today each hop is a slug retyped in prose. Beads' `discovered-from` and `supersedes` edges are the small version.
- **S5. Provenance kinds as typed links from a session to a work item** (`cut`, `claim`, `suspend`, `resume`, `handoff`, `commit`, `land`), against our commit trailers and co-author events. Also `BD/engdocs/design/ownership-handoff-contract.md`, not read.
- **S6. Pour and distill against `ProcessSpec` and `Process`.** A plan poured from a recipe would know which recipe it is a run of; `distill` turns finished work back into a template.

### LEAVE

- **L1. Mutable rows as the truth, settled last-write-wins by a timestamp.** Ours are append-only atoms and folds.
- **L2. An actor that is a typed string.**
- **L3. Close on the implementer's word.**
- **L4. Compaction that discards originals, and squashing history.**
- **L5. Forbidding plan documents.** Ours have a reader and hold the reasons. And a prohibition that lives only in a prompt is the kind of rule we replace with a gate.
- **L6. A detector that answers OK when it cannot check.**
- **L7. Adopting `bd` itself.** A second store with its own identity, sync and actor model beside a ledger that is meant to graduate to the DHT would be a second source of truth, which is the defect we are removing.

### WATCH

- **W1. Versioned beads** (◐ `BD/internal/storage/issueops/version_history.go:50-65`, ✅ for the single-writer limit; `BD/ROADMAP.md:25-45`): per-issue versions with a stable version id and an expected-revision check. Today its revisions are ordinals local to one store and it is safe for one writer only. It is their route to what our atoms give by construction.
- **W2. Their planned sync for unversioned records** (the audit table's "newest-wins replication leg", named in migration 0062).
- **W3. The out-of-tree backend registry and its conformance suite** (◐ `BD/backend/backend.go:1-60`), as a shape for our `FlowStore` trait when it gains a second implementation.
- **W4. Gas Town and Gas City**, the layer that owns what beads' charter excludes. Not read.

---

## What this changes for the drift entry's fixes

| Fix | Change proposed here |
|---|---|
| F-a (journals out of plans) | None. It lowers the rate and is worth doing now |
| F-b (scope a station to itself) | Identity is the declared name in a named container (T1), not the address of the station's line. Its Verify gains two cases: tick a box and re-project; insert a station above and re-project. Both must leave every record in place |
| F-c (a tick is projected) | Also remove the state from the intent (T2), and convert a typed tick at the edit (T3) with the docs check behind it |
| F-d (one store from a worktree) | Refuse a stray worktree log by name (T4) |
| F-e (project one document) | Run it at the write (T6) |
| F-f (deltas read from the ledger) | None |
| New | Station records cross devices (T5). Without it F-b to F-f repair one checkout |
| New | Re-run the data-entity design gate for the station intent. It was classed C in July and has carried class A dependents since |

The entry's constraint stands: neither CI/CD plan is edited until the identity change lands, or it is re-projected and reconciled in the same pass.

---

## Open questions for the steward

1. **Is a station's identity its declared name, or its wording?** With the name (T1), the wording may be corrected freely and the records stay. With the wording (F-b as written), every reworded station needs an explicit carry-forward, and a session that skips it re-creates the drift. This note recommends the name, on the pattern of the cite slug and the habit id, with one condition: a change of meaning under an unchanged name is a ruling, recorded as one.
2. **Which station records cross between your devices?** All four kinds (claim, fulfilment, verdict, acceptance), or acceptance only.
3. **Is every checkbox in the corpus a station, or only those in a plan that serves a habit in flight?**
4. **Is a typed tick converted, or refused?**
5. **Do the four homes for a unit of work stay four?** Habit, station, cluster row, landing intent.

---

## The steward's first response (2026-12-08, before reading this note)

Three replies to the open questions, as leanings and not rulings, with what was checked against each.

**"Wouldn't a station be keyed to some kind of epr-meta?"** Yes, and it is a better container than the plan's `id:`, which the first draft of T1 named. Three things already in the tree say so. The fabric design maps `in_scope_of` to "the governing spec/epic EPR; directories via `.epr-meta` cascade" (cited spec, the mapping table in §5), and calls the cascade "the filesystem projection of this fractal" (§2.5). A plan already declares the habits it serves: the carry plan's frontmatter reads `serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]` ✅. And a claim already takes `--serves <habit-id>` and checks it against the habit's own declaration before it resolves anything (`FL/claim.rs:153-164`) ✅. So the link from a plan to a habit and from a claim to a habit both exist as declarations. Only the station's own address is tied to the plan's bytes. Keyed to the habit atom (`<dir>/.epr-meta/<id>.habit.md`), a station inherits what the habit already has: one scope authority, the cascade, `covers:`, a gate project and a `retire-when:`. The plan becomes a document that cites stations, and can be rewritten, split, journalled or moved to `held/` without moving them. What does not exist yet ✅: no habit atom declares its stations. Habit ledgers speak of "Station 7" and "STATION 5" in prose (for example `elohim/elohim-storage/.epr-meta/runtime-upgrade-propagation.habit.md:50-70`), which is the positional naming again, one level up. Where the declaration lives (the habit's frontmatter, or a sibling atom beside it) is a design choice this note does not make.

**"Station records should all cross between devices... they are a part of MY dev context, unless there was some intentional compartmentalizing, i.e. running a bounded experiment."** Agreed, and it sharpens T5: for this family of records the default is to cross, all four kinds, and withholding is the declared exception. The channel is between one steward's devices, so crossing there stays inside one person's context; what the policy keeps local today (recall sessions, private memory, transcripts) is a different kind of record and is not touched. The exception belongs where the first reply points: on the `.epr-meta` scope of the experiment, so the compartment is declared at the container and inherited by what is under it. No such field exists today ✅ for the absence in `berth.channel.crosses`, which is keyed by measure and kind only. Two properties to keep: a withheld record is reported on the device that holds it (the peer daemon already prints "crossing WITHHELD" for the measures it knows, `elohim/eprfs/epr-cli/src/peer.rs:79-110` ✅), and a crossed record arrives marked with the device it came from and is that device's record, not an acceptance here.

**"I don't know if every checkbox is a station... depends on what a station needs."** A proposal for what it needs, from the house's own uses of the word: a declared name; an assertion with a check that a seat other than its author can run (the story-graph rule's "assertion + probe"); and the habit it serves. With those three it can be claimed, fulfilled, reviewed and accepted. Without them it is a working list. A rough count by pattern over `genesis/docs`, `genesis/data`, `genesis/research` and `.claude/memory` ◐: 7,101 checkbox lines in 218 documents; 4,937 of them are "Step N" lines inside a task; 272 state a Verify, Check or Probe on the line or the three after it; 13 carry a declared name, 11 of those in the carry plan. (The ledger's 8,783 station ids is a larger number because the projector also reads requirement bullets and cached decompositions.) On that definition nearly every checkbox today is a working list, which is what beads calls a wisp: local, unversioned, and squashed into one record when the work is done. The 272 that state a check and have no name are the ones worth a look for promotion.

How the takes move: T1's container is the habit's `.epr-meta` scope (revised above). T5 crosses all four kinds by default with a declared compartment. S3 becomes a question with a proposed answer in place of an open one. Open question 5 narrows: a station keyed to a habit atom is two of the four homes becoming one.

## Second reading: beads as an agent harness (2026-12-08, on the steward's question)

The first reading asked where a unit of work lives. The steward asked a second question: did the note read beads from the seat of an agent that has been invoked, in one runtime or another, into the middle of work? It had not. This section does. Its frame is the five questions every arriving agent here must answer (root instructions, "Start here"), with two added: what an agent holds in flight, and what the next agent finds. Two readers covered beads (one on how context is composed per runtime, one on in-flight state and handoff); the passages marked ✅ were then re-read at first hand.

### What beads hands an invoked agent

| Question | What beads does | Kind |
|---|---|---|
| What am I for? | Computed from the store: the item in progress whose assignee is this actor (`issueops/current.go:11-15`, `cmd/bd/show_current.go:22-52` ✅). The fallback is one workspace-wide `last-touched` file, shared by every agent in the directory. `bd prime` does not name the item; it prints the command that lists it (`cmd/bd/prime.go:1083` ✅). | enforced lookup, keyed on an unverified actor string |
| What is done? | The item's acceptance text and the guarded close (first reading, lesson 4). | enforced at close |
| Why is it this way? | Nothing. | absent |
| Who decides? | Nothing. The actor is a caller's string and there is no agent registry ◐. | absent |
| How do I run it? | One fixed block of commands and rules from `bd prime`. No selection by item, step, directory or role ◐. The body has no size bound; "~1-2k tokens" is asserted in a comment and not measured ◐. | generated |
| What do I hold in flight? | Notes on the item. An append is an operation re-read inside the write transaction, because concatenating onto a snapshot "silently erased notes committed by a concurrent `bd note`" with both processes exiting 0 (`cmd/bd/note.go:167-172` ✅). Replacing existing notes is refused without `--force` ◐. What a note should contain (COMPLETED, IN PROGRESS, NEXT, BLOCKER) is prose in a skill: "Beads are your only memory" (`plugins/beads/skills/beads/resources/WORKFLOWS.md:49` ✅). | append enforced; content instructed |
| What does the next agent find? | The item and its notes, and a claim it can take when the lease lapses. The provenance kinds `suspend`, `resume` and `handoff` exist, and the only writer in the code is the generic `bd provenance record` verb (`cmd/bd/provenance.go:95` ✅, the one call site); nothing reads them to brief anyone. | left to the layer above |

After the host compacts a session, beads injects the same fixed block again, and how well that works depends on the runtime. Claude Code's session-start event fires again after compaction (`cmd/bd/setup/claude.go:494-510` ✅). Codex gets a marker file written after compaction and consumed at the next prompt ◐. For Gemini the code says re-injection "is architecturally impossible there" (`cmd/bd/setup/gemini.go:208-209` ✅). The Mux hook runs prime and sends its output to `/dev/null` (`cmd/bd/setup/mux.go:21-27` ✅). Junie, Aider, Factory and OpenCode get a file and no hook ◐.

Beads does not have one source for its many runtimes. It has at least six hand-kept bodies of guidance ◐ (three section templates, a recipe template, separate strings for Junie and Aider, two skill files that differ). The managed block in `AGENTS.md` carries a hash, and the hash is of the template (`internal/templates/agents/render.go:96`, `cmd/bd/setup/agents.go:262-266` ✅), so a hand edit inside the block passes the check. One runtime's text tells the agent to push at session end where the main text says not to push without authority ◐.

What beads leaves to "the orchestration layer" by charter: dispatch, running reclaim "from a supervisor on a timer" (`cmd/bd/reclaim.go:34-35` ✅), heartbeats, waking a waiter, mail, routing an answer back to the agent that asked a person, and briefing. Two help texts name wake verbs that do not exist ◐.

### What our harness holds about one session

This session is the sample, read at first hand on 2026-12-08 with `epr session show --json`, `epr covenant show` and the session's recall record. It is one interactive session on one runtime; it says nothing about Codex or Antigravity seats.

- **Purpose.** Covenant purpose `null`, steward `null`, clauses none. The steward affirmed stewardship in the conversation and nothing recorded it.
- **Claim.** `claims: []`. The session wrote a research note, a backlog section, an index entry and a habit delta under no commitment.
- **Task.** The mooring holds no task text. Its observed write set lists three of the six files the session changed: the three written through the edit tools. Files written from a shell are not seen.
- **Model and level.** `model: null`, `capabilityTier: "unknown"`.
- **The per-prompt line.** Every prompt carried `Intent: dataplane-convergence`, minted from the register's top red habit (`epr flow memory recall open` with no `--need`). The task was this research. Opening the record with `--need` naming the real task changed the candidate sources and kept the same intent line.
- **The working record.** After several hours: `attempts: 10`, findings 0, frontier 0. `recall remember` asks for the right three things (a finding, an open question, a next action) and refused twice: first for want of an inspected receipt, then with "choose an assertion before retaining a finding", where the assertions on offer are a page of 330 stale-cite concerns. The record belongs to the memory ceremony and has no place for a task the steward gave.
- **At compaction.** The three reads that would have re-briefed the session each ran out of time: device arrival at 20 s, bootstrap recall at 5 s, berth at 4.5 s. Each said so on a line. What carried the session across was the host runtime's own summary.
- **Dispatch.** Two subagents were sent with about 500 words each of restated context, because their target is a third-party clone with no records of ours. The habit's own arrival read (`agents-arrive-briefed`, delta 2026-11-26b) had a subagent answer 2 of 5 questions from 89,767 bytes of instructions and a 1,275-byte dispatch.

So the session did what a ticked checkbox does. It did work, and the only place its task lives is the conversation. Plan and ledger drift, and session and task drift, are one finding at two scales: **the work is not attached to a claim, so nothing that reads claims can say what the worker is for.**

### What the comparison teaches

**H1. Beads answers "what am I for" from the claim, and so one act does two jobs.** Claiming reserves the work and is also what the agent is re-briefed from after a reset. We hold every part: `epr flow claim --serves <habit>`, a `claims` field on the session envelope, and a per-prompt slot. The slot is filled from the register and not from the envelope. The arrive-briefed plan already names this as gap G2 ("task goal and finish never reach the per-prompt slot") and already says an unclaimed session's goal reads `untasked`. Beads shows the join is a single lookup.

**H2. In-flight state belongs on the work item, not on the session.** Beads keeps it as notes on the item, so any agent on any runtime that can read the item can resume. Ours is `recall remember`: private to one session, never crossing, and tied to the ceremony. The three fields are right and the home is wrong for task work. An append-only handoff note on the claimed commitment, with those three fields required, would be read by `epr flow context` on the target, which is already every agent's first act, and under T5 it would cross devices.

**H3. Beads leaves out why and who decides, and those are the parts we have.** The `.epr-meta` cascade, the covering habit, the covenant and the guide-stars have no counterpart in beads. Nor does a brief shaped to the reader's capability, or an isolated seat that is handed nothing. The placement design stands; beads neither confirms nor challenges it.

**H4. A brief that costs seconds does not arrive.** Beads re-briefs with one local query and a fixed text, bounded at 10 s, and prints a "Skipped … NOT injected" banner when it cannot ◐. Ours says so too ✅, which is right. But three of three reads timed out at this session's compaction, on a device under I/O pressure. A brief resolved from the target is the better design and has to be cheap enough to arrive: a read of the session's own claim is one record, and the heavier reads can follow on request.

**H5. On one source for many runtimes we are ahead, and their failure is worth a check of ours.** Packages under `.epr-meta/elohim/packages` project to Claude, Codex and Antigravity, with a line-by-line check recorded in the habit. Beads' hash covers the template and not the installed copy. Whether our projection check reads the installed bytes was not verified here.

**H6. What beads leaves to the layer above is what berth and the session envelope already do or are building.** Leases with a time to live, presence, `berth impact`, notes that reach an idle agent, an inbox that waits. For this layer beads has nothing to teach us. The comparison would be Gas Town or Gas City, which this note did not read.

**H7. Their recorded failures are of agents following the tool's own words into harm.** A help text that read as additive led agents to replace each other's notes. A refusal that suggested unclaiming taught "an unclaim-then-claim steamroller that evicted a live, heartbeated claim" ◐. A line telling agents not to use a memory file was read each session by a harness that maintained one ◐. The text a tool prints at a refusal is the next instruction the agent follows. Our refusals already print a `next:` line ✅. This session's `next:` sent it to "open the concern page and choose a row", further into the ceremony and away from its task.

**H8. Their memory boundary is prose; ours is structural.** `bd remember` rows carry no author and no time, are capped in alphabetical order, and merge as "remote wins" ◐. The split between project memory and a harness's own memory is one sentence in the prime text (`cmd/bd/prime.go:1072` ✅). Ours separates private memory, per device, from collective memory with attribution, carried by git.

### What this adds to the verdicts

- **ALREADY HAVE:** projection from one package to each runtime; leases, presence and impact; notes that reach an idle agent; refusals that name a next step; a re-brief on compaction that says when it was skipped; capability levels bound per runtime.
- **TAKE T9. The arrival and per-prompt slot reads the session's own held claim, and reads `untasked` when there is none.** It sharpens T7 and is gap G2 of the arrive-briefed plan. Evidence: H1 and this session's record.
- **TAKE T10. In-flight state is an append-only handoff note on the claimed commitment, with a finding, an open question and a next action required.** The session-private recall record stays what it is, for the ceremony. Evidence: H2.
- **STUDY S7.** Does our projection check hash the installed copy or the source? (H5.)
- **STUDY S8.** What each of the three arrival reads costs on a loaded device, and which part of a brief can be one record. (H4.)
- **STUDY S9.** Read the refusal texts of the flow and recall verbs as instructions, for where each `next:` sends an agent that arrived with a task. (H7.)
- **LEAVE L8.** One fixed block for every agent and position. **L9.** Shared memory with no author or time. **L10.** Matching actors by rewriting separators in a string.
- **Not asked of beads:** how a brief is shaped to a reader's level, how an isolated seat is kept isolated, how authority is cited. It has none of the three.

## Third reading: translating the lessons onto our primitives (2026-12-08, on the steward's request)

The steward asked for a theory of how the lessons would be implemented here: on the protocol's primitives, as part of a viable system, and as a developer's daily experience. This section reads the proposals through three of the house's own lenses (`local-first`, `p2p-design-gate`, `gradient-reading`), then through the viable system model as the dialogue-stasis design defines it. It proposes no schema, no entry type and no route. Verb and field names in it are placeholders.

**The theory in one paragraph.** A plan document is a working version. A station is a published thing with an address. A claim, a fulfilment, a verdict and an acceptance are records about that thing. An agent's in-flight state is fruit left on the claim. The brief an agent is handed is a fold over those records and is never stored. Every drift this note measured comes from treating the working version as the record: we address stations by the draft's bytes, write state back into the draft, and read state from the draft. Beads avoids the problem by having no draft. We need the draft, because a plan is prose a steward reasons in, so the translation is to give each of the four kinds of state its own home, which the working-version standard already requires of anything a person edits.

### Local-first reading: a station and the acts on it

- **Alone, key on the device:** everything except another seat's acceptance. Declaring, claiming, noting and fulfilling are appended to the device's own flow store and signed with the device's key. This works today ✅ and is why the ledger exists at all.
- **Alone, key held by a doorway:** does not apply. A developer seat holds a device key; a sponsored runner acts under a grant and is not a doorway.
- **Alone, no key:** a reader with a clone and no device reads the plan and whatever state travels in git. This is a constraint on T2. If the tick is only rendered from a local fold, the keyless reader sees no state at all. So the rendered state must also travel as a generated projection in git, the way `genesis/manifests/habits.yaml` does.
- **Working version:** the plan document, shared by those who may edit it through git. What publishes is declaring a station or changing its assertion.
- **Each kind of state:** *shown here*: the arrival and per-prompt brief. *Passing*: presence, heartbeat, lease. *Working*: the plan's prose and a session's private recall record. *Published*: the station's declaration, and each claim, fulfilment, verdict and acceptance.
- **Arrivals:** *The steward's other device* adds the same records at no cost to him, learns everything and stands inside the circle; when it is gone the first device still works. This is the steward's own answer on crossing, and the skill's rule ("adding the person's own device should cost them nothing"). *Another seat in a worktree* adds parallel work and must write the same store (T4). *A sponsored runner* adds a verdict and learns the closure it ran. *Another steward*, later, is one act of trust and a wider reach for the records, and is not designed here.
- **Shown to the person:** which station records are only on this device; for each sibling, caught up, behind or unknown; that a fulfilment is waiting, and that it waits on a seat other than its author.
- **Refusals:** three of the skill's red flags describe the present design. A ticked box is "merged state shown as anchored": it shows as done what nobody accepted (T2). An agent ticking a box in a tracked plan is "an agent writes the shared copy directly" (T3). A worktree's own flow log is "a store only one holder has holds the ceremony's state" (T4).
- **Stands as is:** the local append-only store; the plan as free prose; presence and leases as passing state. "A heartbeat hints; the record decides" is also how beads treats its leases, which are local to a replica and never committed ◐.

Back-fill check. With every doorway deleted the whole flow runs, since none is involved. With the laptop closed mid-change and reopened offline, the store and the claim are there, and the brief should name the claim (T9); today only the conversation does. The first thing that waits on someone else is acceptance, and the author's side (fulfilment with evidence) is prepared alone.

Beads is local-first in the same sense: an embedded store, work offline, sync later. That part of the convergence is real. It stops at who may act and who may accept.

### Design gate reading

The fabric design already holds a gate output for these entities (cited spec §6). This refines it at the floor, the device's store and the steward's channel, and leaves graduation to the notary plane as that spec has it.

| Entity | Class | What the gate adds |
|---|---|---|
| Station declaration | **Ephemeral (C) at the floor, made true by T1.** Linked (A2) on its container at graduation. | The spec classes Intent C, "reconstructable from gap-items". Today a rebuild yields a different address, so the class is not true. With only the container and the declared name in the hashed bytes, a rebuild from the tracked declaration is byte-identical and the class holds. T1 does not reclassify Intent; it makes its declared class honest. At graduation a station has no meaning without its container, which is the gate's test for a link on the parent and no new head. |
| The station's wording | A version under the station's address | The gate's rule for content-derived addresses: a change is a new version, and "which version applies is a declared dependency, never resolved by recency". That sentence is a finding against `FL/claim.rs:330`, which takes the last intent in append order. It also answers the steward's first question as *both, at different layers*: the name is the address, the wording is a version under it, and the container declares which version is current. |
| Claim, fulfilment, verdict, acceptance | Commitment: Notarized (A), existing type, per the spec. Agent-scoped composite address. | Unchanged. At the floor they need only what T5 gives them. |
| Handoff note (T10) | Granular observation on the commitment; local and crossing; never notarized | Hard boundary 1: "thoughts never enter a notarized plane; only attestations of outcome cross". The note carries fruit (a finding, an open question, a next action). Transcripts and recall receipts stay private, as now. |
| Brief, per-prompt slot | Not an entity | A read, recomputed. The arrive-briefed plan already rules this. |
| Lease, presence | Not an entity | Passing state. |

- **Head-plane cost.** None is added. Counted today: 8,783 station ids in 561 documents. On the steward's test of what a station needs, the count is in the hundreds, and of the order of a thousand at one year. Were stations ever minted as entries of their own, that count would need a bundling shape, and the gate's first shape is a composite root: many items under one declared head. A station keyed to its habit atom is that shape. The steward's `.epr-meta` answer is also the gate's bundling answer.
- **The house's third instance of the pattern.** A cite is a slug (the permanent address), a fingerprint of the target's body at cite time, and a verdict when the body moves: `STALE`, a queue to re-verify, never a dead link. A commitment that cites its station the same way, by name and by the fingerprint of the wording it was made against, would read *stale, re-verify* when the station is reworded, and would not orphan. Landing intents and habit atoms were the first two instances (first reading). This one already has its tooling.
- **Floor-protected cost.** The gate names counter-evidence as protected at every stage: "corrections always reach the creator, un-filterable". A correction note today lives in one checkout's store, is hidden from `epr flow context` once its file is edited, and crosses to no device (root instructions, "When you are corrected") ✅. Of everything T5 would cross, corrections come first, because the gate already says they are owed.
- **SDO and RWA test.** A station ledger is an activity ledger: who worked on what, and when. Boundary 2 keeps such a ledger with the holon it describes, and boundary 6 treats participation itself as sensitive. Crossing between one steward's devices stays inside his holon. Any wider reach is a crossing act, and T5's default must be read with that bound. Beads commits its whole ledger, and its memories with no author, to everyone who syncs the repository, which suits one team and fails boundary 2 by shape for anything plural. The gate's standing condition (identities are free to mint, so no boundary may rest on counting them) is also why acceptance here requires a registered actor claim and cannot rest on a typed name, as every beads fence does.
- **Back-fill detector.** No route and no coordinator function is proposed, and nothing here moves a DNA hash. Item count at one year: of the order of a thousand stations and no heads.

Not done: the concern canon's rows were not opened. By the class names the gate lists, re-projection today breaks two of them: authority should only move forward (a re-projection returns an accepted station to open), and an effect should be idempotent (projecting twice mints twice).

### Gradient reading

Read one path at a time, as the skill asks. The labels name a relationship or a mechanism and are not verdicts; nothing here was newly measured.

| Path | Ends and relationship | Kind of cost | What it multiplies by | Reading |
|---|---|---|---|---|
| Reconciling the ledger after a plan edit | the steward and his own ledger: `trustful-self` | `friction-verify`: re-deriving that a station is the same station, a fact its author already holds in the name he gave it | every edit, times every station in the document | Compressible. The carried proof is the declared name (T1). The unit moves from per edit to per change of a declaration (T6). The steward is the one waiting, on work that belongs in the background. |
| The brief at arrival and after compaction | a seat and its own device: `trustful-self` | `friction-wait` on fused planes: "what am I for" is one record, and it waited on a recall bootstrap, a device arrival and a berth read that each ran out of time | every session start, times the size of the corpus | The cheap plane is charged on the expensive plane's path. Separate them: the claim first, the rest on request (T9). The berth read's own ten seconds is mechanical, owed as it stands, and not a matter for trust. |
| A tick that can never be accepted | a seat and the steward: `trustful-declared` under the covenant | ceremony that never completes: 1,495 unaccepted commitments | every ticked station | The guard applies: "ceremony is compressed, never skipped". Beads skips it, with no review step. The compression is one act of trust per relationship and not per item: a covenant can cover the floor rung for the stations under a habit, as a session-attributed verb (T3), while acceptance by another seat stays per station wherever the station's rung asks for it. |
| Who holds station records | one checkout today | custody of one | not applicable | The resilience the records need is to outlive a deleted worktree and a lost device. The smallest set that meets it is the steward's admitted devices, with independence observed by the exchange berth already reports. Beads' answer is everyone who syncs, which buys breadth as cost. |

Declared per plane, as the skill asks of a new object: the station's declaration has the reach of the repository it is tracked in; the records about it (who claimed, when, with what result) have the narrower reach of the steward's devices, and are two reaches and not one. A brief may be minutes stale; an acceptance may not be read from a stale copy. The device that carries the records bears the cost, and every agent that arrives after benefits.

### As a viable system

The dialogue-stasis design defines the five jobs (cited there at its definitions of S1 to S5 and S3*) ✅. Placed against them:

| Job | Ours | Beads |
|---|---|---|
| S1, performs the work | a seat on a claimed station, in any runtime | an agent on a claimed item |
| S2, coordinates and prevents conflicting reactions | the claim, leases, berth, write sets, the landing lane | the atomic claim, the lease, the notes fence, the ready query. This is where beads is strong, and it is all beads is. |
| S3, manages the present operation within delegated authority | the habit register and its limit of two active; a covenant; `epr flow context` | left to "the orchestration layer" |
| S3*, the sporadic audit | the independent reviewer, the acceptor, the blind reader, a drift detector (F-f) | detectors run on demand |
| S4, learns and proposes | this directory; a correction graduating into a rule, habit, skill or check | none |
| S5, policy and the authority boundary | the steward, the covenant floor, `.epr-meta` | none, by charter |

Two things follow. First, beads is one level of one system: S1 and S2 for a single repository, done with care, with S3 to S5 handed upward. We have spent our effort on S3 to S5, and our S2 is strong for landings and gates and weak at the station. That is the whole shape of the convergence, and of what to take: S2 discipline at the level of the station, translated and not imported, because theirs rests on a store where the remote wins and on a name anyone can type.

Second, a viable system is recursive: the same five jobs at every level. Here the levels are a station, the habit it serves, the directory whose behaviour the habit describes, the repository, the steward's set of devices, and later a collective. The `.epr-meta` cascade is that recursion in the file tree; the fabric design calls it "the filesystem projection of this fractal". Beads is flat. Keying a station to a habit atom places the missing level, the unit of work, inside the recursion we already have, where the plan-document id placed it beside it. The system then evolves along paths that exist: a station fulfilled becomes a delta in the habit's ledger, a habit's evidence flips its status, a correction graduates into a rule one level up.

The pain signals this implies are not sensed today. A seat working with no claim, a claim with no fulfilment past its lease, and a station whose records no longer resolve are each a bound with no measure, among the 52 the session-start line already reports as numb. They are candidates for the sensor designer and are not minted here.

### The developer's day, on these primitives

A sketch of what a person or an agent seat would meet, in any runtime:

1. **Arrive.** One line, read from the seat's own claim: the station's name and habit, its assertion and rung, the last handoff note's next action, and the authority held. With no claim it reads `untasked`.
2. **Take a task.** One verb opens it under the habit it serves and records the session's purpose in the same act. Work given in conversation with no station becomes a named item under a habit, or stays visibly `untasked`.
3. **Work.** The plan stays prose. Nobody writes state into it.
4. **Pause, or lose context.** One appended note on the claim: what was found, what is open, what is next.
5. **Finish.** One verb with evidence. The tick in the plan and the row in the tracked projection are rendered from the record.
6. **Another seat, runtime or device.** `epr flow context <path>` shows the same station, claim and note, because the records crossed.
7. **Acceptance.** A seat that did not do the work, where the station's rung asks for one.
8. **A correction.** It reaches whoever arrives next, on any of the steward's devices.

Steps 1, 4 and 6 are what beads gives its agents. Steps 2, 5 and 7 are ours and only need to become one act each. Step 8 is owed by our own floor.

### How the takes move

- **T1** is restated: the address is the container and the name; the wording is a version; the container declares the current one.
- **T2** gains its reason from the working-version standard, and a constraint: the rendered state also travels as a generated projection in git.
- **T5** is bounded to the steward's own devices, and corrections cross first.
- **T9** separates the cheap plane from the expensive one. **T10** carries fruit and not thought.
- **TAKE T11. A commitment cites its station by name and by the fingerprint of the wording it was made against, so a reworded station reads *stale, re-verify* and never orphans.** Evidence: the design gate reading above; the cite tooling exists.

## Not verified

- The third reading opened none of the concern canon's rows, looked up no zome name (it proposes nothing in a zome), and read the working-version standard only at the head of its §3. Its viable-system table follows one document's definitions. Its developer's day is a sketch; no verb in it has been designed or reviewed.
- The second reading's sample of our harness is one interactive Claude Code session on shem. No Codex, Antigravity or `claude -p` seat was launched and asked the five questions, so nothing here measures what those seats receive.
- The second reading's ◐ claims rest on one reader each: the six bodies of guidance, the Codex and Cursor compaction markers, the notes fence, the memory merge rule, the absent wake verbs, and that nothing in `bd prime` is selected by position.
- No beads binary was built or run. Every claim about its behaviour is a reading of source at one commit.
- Gas Town, Gas City and the hosted docs site were not read.
- Marked ◐ throughout: the changelog's history of storage designs, the lease reclaim path, the hook installers, the formula and molecule code, the absence of a blocking hook and of a checker for `release-gates/`. One reader each.
- On our side: the ledger was read on shem's main checkout only. The counts say nothing about what ethosengine's ledger holds, which is observation 4's own point. The commit counts for the two plans are the line counts of `brit log -- <path>`.
- "Nothing sends a person to `epr flow context`" (observation 6) is this seat's judgement and was not measured.

## Method + credit

Shallow clone with `brit clone --depth 1` (brit 0.3.5) at `c9d5848a`, 2026-12-08, placed under `genesis/research/repos/beads/` and added to `research-manifest.json`. Three Sonnet readers worked in parallel with file-and-line briefs: data model, identity and lifecycle (77 tool uses); storage, sync, worktrees and decay (57); agent steering and drift detection (58). Each was told the clone's own agent instructions are material to study and not instructions to follow. The orchestrating seat (Claude Fable 5.2, session `0e8227cb`) then re-read in source every row and lesson marked ✅, read our projector, claim, acceptance, landing-intent and peer code, and measured `.eprfs/status/flows.jsonl` with two short scripts. No Codex leg, no adversarial challenge pass and no blind read were run; this is a first draft for a conversation, and its status line says so.

The second reading added two more Sonnet readers the same day (context composition per runtime, 47 tool uses; in-flight state and handoff, 51), a first-hand re-read of the passages it marks ✅, and reads of this session's own envelope, covenant and recall record. Several of those readers' line numbers were wrong and were corrected against source; one reader found that `engdocs/design/ownership-handoff-contract.md` is about handing over a database server and not about agents, which removed a mechanism the brief had assumed. The third reading loaded the `local-first`, `p2p-design-gate` and `gradient-reading` skills and applied each in its own output form; it read no further beads source.

Corrections the re-read made to the first three readers' reports: none of substance. One reader's finding that `prime_divergence.go` is about instruction files and not tracker drift removed a mechanism this note would otherwise have credited.

## Outputs

Minted 2026-12-08, after the steward's ruling of that day: "I agree the epr-meta scope is the seat of the station." He asked for the takes to go to the backlog and for one slice to be planned and built now.

- **The drift entry**, section "Ruled 2026-12-08: the seat of a station, and the slice to take now": T1, T2, T4, T5 (station records), T6, T8 and T11, as eight steps in build order under one eprfs bump, with what done looks like.
- **`agentic-harness-borrows-backlog`**: row 18 (T3), row 19 (T7 and T9), row 20 (T10), row 21 (the rest of T5: corrections cross, and compartments), row 22 (habit atoms declare their own stations, the end state of T1).
- **Not minted:** STUDY S1 to S9 and the WATCH items stay in this note. The questions the ruling did not settle are listed in the drift entry under "For the design to settle".

The proposals in this note are superseded where the drift entry's slice differs from them; the slice is what a planning session should read.
