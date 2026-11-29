---
title: "Carry-watch under a grant, and an exec root by equality rather than relocation"
id: carry-watch-and-exec-root-machinery-design
status: Draft
class: process-meta
date: 2026-11-29
steward: human:matthew
context-tier: disclosed
topic:
  - carry
  - steward-grant
  - gate-machinery
  - exec-root
serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]
graduation-trigger: >-
  a carried run under a steward grant writes a carrier record that says `machinery=exec-root`, and the
  lander's admit-verdict admits its granted verdict, on a second device, with no session cued: the
  scenario genesis/a2o/features/devflow/carry-under-steward-grant.feature passes
cites: []
---

# Carry-watch under a grant, and an exec root by equality rather than relocation

This page answers two questions the integrator put on 2026-11-29, for the slice after the carrier
record's producer (the verb `epr flow carry record` and held-tool-watch's call to it):

1. What carry-watch is, concretely, now that the berth half of slice 3 has landed.
2. For the exec-root machinery, which of the GATE_ROOT audit's ten files and two dozen sites come first.

It builds on the carrier page (`2026-11-27-carrier-acts-under-a-steward-grant-design.md`), whose bounds 0
to 6, measures and acknowledgement rule it does not restate, and on the GATE_ROOT findings
(`genesis/docs/superpowers/sprints/2026-11-28-gate-root-coverage-findings.md`). Every code claim was read
at dev 684bf4b268 on ethosengine, 2026-11-29. Nothing was run except one read-only import walk, below.
Everything proposed here is the author's derivation, put to the integrator; nothing is the steward's
ruling unless it says so.

## Where things stand at dev 684bf4b268

| piece | state |
|---|---|
| slice 1: the grant (`covenant record --kind grantsCarry`, `carry verify-grant`, the grant `Cite`) | on dev |
| slice 2a: the lander's intent and the carrier's yields | on dev (59725bf2c) |
| slice 2b: the lander calls `admit-verdict` before reusing a carried verdict | not built: nothing under `genesis/orchestrator` calls `admit-verdict` |
| slice 3, berth half: `berth claim cargo --grant CID --pid N`, `berth acked`, `berth capabilities` | on dev (9d3448579) |
| the carrier record's parser and `judge` (the stopped slot, clean-first pairing) | on dev (0ae84e2a42, 684bf4b268) |
| the record's writer (the verb, held-tool-watch's call) | in landing B, not yet on dev |
| the machinery decline: held-tool-watch declines a candidate whose diff touches `SIBLING_REUSE_GOVERNANCE_PATHS` | on dev (883c903bb) |
| `machinery=exec-root` | not written: on dev nothing writes a record yet, and the writer in landing B passes `--machinery candidate` (held-tool-watch, `_carrier_record_argv`), which `judge` refuses, by design |
| carry-watch | not built |

## The exec root: equality, not relocation

**The finding.** The integrator's ruling 1 on the GATE_ROOT page says a candidate that changes gate
machinery may still be tested, but its verdict is not admissible as a carried verdict. The machinery
decline already on dev enforces that for the files in `SIBLING_REUSE_GOVERNANCE_PATHS`
(`gate-evidence.mjs:576-604`). So every carried run that proceeds runs candidate machinery that is
byte-identical, file by file, to the machinery at the commit the decline compared against. The
relocation work, moving each of the ten files' two dozen sites to read from a trusted root, would let a
carried run execute machinery the candidate changed. Ruling 1 already refuses that verdict. So relocation
buys no admission, and the machinery line can be met by equality:

> A carried run may write `machinery=exec-root` and `execRootCommit=<E>` exactly when the candidate's
> governance paths are byte-identical to those at commit E at the start of the run, are still identical
> in the worktree when the run ends, and E is the exec root's commit.

**Equal at the start, rechecked at the end.** The start check compares commits, not the working tree
that runs. The candidate's recipe and tests run with the device user's rights in a writable worktree, so
they can rewrite anything the machinery spawns or reads later in the run: `run-local-gate.sh` is spawned
per recipe after rust-style, `gate-steps.sh` and `cargo-lint.mjs` run inside it, `measures.yaml` is read
after the recipe, and a dropped-in `node_modules` would be resolved. So before it writes `exec-root`, the
carrier rechecks the worktree's bytes of every governance path against E's blobs (`git diff --quiet E --
<list>`, and no untracked file under those paths, as `dirtyAfterRun` already does for the suite view). A
difference writes `candidate`, which `judge` refuses. This is accountability, not containment: ark runs
the recipe with `Isolation::None` (task.rs:666), so the recheck shows a rewrite that was left in place,
and code that restores the bytes before it exits is not seen. Relocation would do no better, because the
trusted root is as writable by the same user. The carrier page's non-boundary holds here unchanged: code
with the device user's rights can forge this record too.

The record then says the machinery that ran is the exec root's at E, from the candidate's worktree, as
the same bytes at the start and at the end.

**Why the decline does not already give this.** `siblingGovernanceChange` (`gate-evidence.mjs`) compares
the candidate HEAD with its merge base with `origin/dev`, not with a chosen exec root. A candidate based
on an older dev therefore passes the decline with older machinery. Its record must not say `exec-root`
against a newer E. The comparison already exists with an explicit base: `governanceChangeAt({ root,
base, head, env, spawn })` (`gate-evidence.mjs:730`), private today. Its diff is a tree comparison of the two commits
(`git diff --name-only base head`, `gate-evidence.mjs:731`), with no merge base, so it reads equality whether
or not E is the candidate's ancestor. It also compares every manifest's gate entries and trigger steps and
each gate recipe's closure in the justfile (`:737-774`). Exporting it and calling it with `base = E` gives
the equality test. Any difference declines, reason `governance change vs exec root`, so
a run that proceeds writes `exec-root` unless the end-of-run recheck finds a difference. A record that
says `candidate` is refused by `judge` (carrier.rs), so running such a candidate would only spend the
device.

**The cost of declining.** A candidate based on a dev older than the latest machinery change is declined
even when it touched no machinery itself. Machinery changes often (this week, about daily), so a carried
run needs a candidate rebased onto the dev the carrier fetched. Such a candidate runs its own gates on the
landing device, as every candidate does today; nothing is lost against today, only the carry's saving.

**The lander checks E itself.** E is the runner's word: carry-watch resolves it from its own fetch and
writes it to `execRootCommit`, which the parser checks for format only. Before it admits an `exec-root`
record, the lander (slice 2b's `admit-verdict`, or the JS half beside it) requires E to be in its own dev
history (`merge-base --is-ancestor E origin/dev`) and recomputes `governanceChangeAt(base = E, head =
<the verdict's commit>)` with its own trusted code. It admits `exec-root` only when that reads unchanged.
So a runner that names a wrong E, or that skipped the start check, is refused at the lander. The
end-of-run recheck cannot be repeated there, since the lander does not have the carry's worktree.

**What equality rests on: the list must be complete.** The equality is only as good as
`SIBLING_REUSE_GOVERNANCE_PATHS`. A read-only walk of `gate-runner.mjs`'s relative imports at 684bf4b268
(32 files) finds two real imports outside the list. A third hit, `source-state.js`, is a JSDoc type
reference, not an import. The integrator's reader found more, and each was checked against the list at
dev 9cf186ff3 (`isSiblingGovernancePath`): all are outside it.

| file | imported by | why it is machinery |
|---|---|---|
| `genesis/orchestrator/attested-list.mjs` | `gate-preflight.mjs:16` | resolves which submodules are attested in the preflight |
| `genesis/orchestrator/file-lock.mjs` | `gate-cycle.mjs:14`, `gate-live.mjs:23` | the locks under the cycle ledger and the live-run log |
| `scripts/ci/publish_eprfs.py`, `genesis/orchestrator/eprfs-produce.sh` | spawned by path from the eprfs recipes (`_gate-eprfs`; `_eprfs-ingest-around`, justfile:901) | the spawn closure: a recipe calls them by path, so neither an import walk nor `recipeClosureAt` (the recipe text) reaches them |
| `.epr-meta/rust-style-policy.json`, `.epr-meta/rust-style/**` | the rust-style checker (`rust-style/src/repository.rs:15`) | the rust-style policy that decides the style check before every cargo recipe |
| `genesis/agentic/bin/held-tool-ensure` | the session hook | starts the carrier |
| a submodule's own `build-manifest.json` | the registry, when a pin moves | backlog row 139: a pin move is not compared inside the submodule |

The GATE_ROOT page also named `enrich-sample.mjs`, spawned when `GATE_ENRICH_SAMPLE=on`; it is still
outside the list. Sibling reuse has the same gap today, since it reads the same list. The import walk is
not a test anyone runs yet. The cure is a test, not a one-off fix: the governance list covers the import
and spawn closure of `gate-runner.mjs`, `gate-task.mjs`, `run-local-gate.sh` and every gate recipe (the
files a recipe names by path included), plus the policy files above. Passing that test is a
PRECONDITION of this slice: until it passes, no record says `exec-root`. The same closure is what row 141
needs for a recipe-scoped gate key (which files a gate's machinery is), so it is walked once, by one
function, for both the key and the governance list.

**What equality does not cover, and where each goes.**

- *Writes into the main checkout* (GATE_ROOT page, ruling 5): the tracked
  `.claude/data/architecture-findings.jsonl` (`gate-runner.mjs:602-606`), and the cycle observations and
  readings that land in the carry worktree's `.eprfs` and vanish with it. These are about what a carried
  run writes, not about what it runs, so equality leaves them as they are. They are skipped on a carried
  run by one switch the carrier sets, read at those sites. That is three sites in `gate-runner.mjs`.
- *Policy*: `pool-policy.json` and `measures.yaml` are in the list, so equality already makes the
  candidate's policy the exec root's. The GATE_ROOT order's third step ("policy from the trusted root,
  the refusal form first") is met by the same check and needs no separate site.
- *Data that follows the candidate* (ruling 4): `.ci-ignore` is in the list. The fleet-roll inputs and
  the changed-file list do not reach a carried run (the reader's correction (c): the carrier passes a
  project name). Nothing to do for the carried slice.
- *The toolchain*: `rustc -vV` and `cargo metadata` run in the candidate's directory, so its
  `rust-toolchain` and `.cargo/config.toml` apply. Those are inputs under test, and `rustc -vV` is in the
  key, so the choice is recorded, not hidden. Not machinery.
- *`GIT_*` inherited under pre-push*: not a carried-run concern (correction (d)). It stays the pre-push
  follow-up the GATE_ROOT page names.
- *Relocation itself*: if a later ruling wants a carried run to test changed machinery admissibly, the
  ten files' sites become the work. The site list on the GATE_ROOT page still holds at 684bf4b268: each
  cited line was re-read (`gate-runner.mjs:451`, `:594`, `:1423`, `:1484`, `:1504`, `:2008`;
  `gate-task.mjs:78`, `:118`, `:191`; `run-local-gate.sh:29`, `:44-48`). It is not on this slice's path.

**The exec root itself.** Today held-tool-watch's trusted root is `REPO_ROOT`
(`held-tool-watch:157`), the checkout the watcher runs from. That is usually the main checkout's working
tree, at whatever commit it holds and possibly dirty. E must be a commit, not a working tree. Per pass,
carry-watch resolves `origin/dev` once from the fetch it just made, checks out E as a private detached
worktree with hooks, LFS and filters disabled (the candidate's own preparation, `held-tool-watch:1424-1428`),
and uses that worktree everywhere it uses `REPO_ROOT` now: the closure recompute, the governance read,
gate-live, and the attestation read. E goes on the carry claim (`env:exec_root`, the carrier page's bound
5) and on the record (`execRootCommit`). The worktree is refreshed only between passes.

## Carry-watch, concretely

**One carrier per device, sessionless, under a grant.** Today's carry pass (`held-tool-watch carry`)
is spawned by the `held-tool-ensure` hook from whichever session's tool call finds the lock free. It
inherits that session's environment, and it claims its seat as `held-tool-carry-<pid>`, which berth
refuses ("no P1 session"), so on ethosengine its one attempt declined (the carrier page, 2026-11-28). Carry-watch replaces it. It runs with no
session and claims its seat as the grant holder that berth now knows.

**Shape: the verbs stay in epr; the pass stays where steps 4 to 6 already are.** The carrier page names
`epr flow carry-watch` as an ark `processes[]` child. This page proposes that the child's command be
held-tool-watch's carry pass in a new sessionless mode, `held-tool-watch carry-watch --grant
<commitment>`, rather than a Rust rewrite of it. The reasons:

- The carrier page's steps 4 to 6 are built and reviewed in held-tool-watch: fetch by exact id,
  reachability, the detached read-as-data worktree, the closure recompute through trusted orchestrator
  code, the machinery decline, the yields, the stop mapping and the record.
- Every judgement that needs the flow store is already an epr verb: `carry verify-grant`, `flow intend
  --carry`, `carry record`, and later `carry show` and the lander's `admit-verdict`.

What carry-watch adds to the pass:

1. *Grant admission (bounds 1 to 3).* At start, and at the top of each pass: `epr flow carry verify-grant
   --clause <cid> --json` must pass, name this device, and be unexpired. Before any fetch, the miss's
   signer must stand for the grant's steward and its project must be one the grant covers. A refusal
   records a declined carry claim with its reason (`grant`, `signer`, `declined-by-grant`, `expired`),
   as the carrier page states.
2. *The seat as the grant holder.* `berth claim cargo --grant <commitment> --pid <own pid> --ttl <pass>`,
   renewed only while the grant is unexpired (berth leaves that duty to the caller, its usage says), and
   `berth release cargo --grant … --pid …` when the run ends. Before each claim: `berth capabilities --json`
   must list the grant holder kind, or carry-watch declines to run, naming the cure (the main checkout
   predates 9d3448579).
3. *The acknowledgement (decision 3, 120 s), without slice 5's address.* The carrier page leaves routing
   the claim note to `carrier@<device>`, which is not designed. This page proposes not waiting for it.
   Carry-watch says the claim note to each live session moored on this device (from `berth status`),
   under a sender label `carrier:<grant cid prefix>`. That label is not a session: `berth say` records it
   as given and checks no mooring. Carry-watch then accepts the first reply that meets the carrier page's
   rule (names the note's `dseq`, said within 120 s, by a session that passes `validate_voiding_session`).
   The carrier page already settles which reply wins when several sessions are open. `berth acked` is the
   cheap pre-check per addressee. Slice 5 then becomes naming, not a precondition.
4. *Recording a stop once* (the 2a review's gap): a stopped or declined carry writes its declined carry
   claim once, so the next pass reads the miss as settled for this grant and does not retry it into the
   same stop.
5. *No inherited session.* The child's environment drops the session's variables (`CLAUDE_*` and the
   berth session) and every `GIT_*`, and keeps the rest, `HOME`, `PATH` and `XDG_*` among them: without
   `XDG_CONFIG_HOME` the device key is unreadable. No record it writes names a session.

**Turning off the old carrier.** While carry-watch runs, the hook-spawned carry pass does not. The pass
takes the same lock carry-watch holds, and `held-tool-ensure` skips the carry when carry-watch's
lock is held by a live pid. So a device runs one carrier, and carries a miss once.

## Order, cost and what rolls

The cost rule from the habit `push-gate-pays-once` applies throughout. A change to a gate governance
path refuses sibling reuse for every gate it reaches, so its landing pays one full run on the landing
device (about 3.5 hours on shem). held-tool-watch, `gate-evidence.mjs` and `gate-runner.mjs` are all
governance paths, so the slice batches them into as few landings as it can.

| step | what | files | gate | rolls |
|---|---|---|---|---|
| X1 | one closure walk (imports, spawns, files a recipe names by path, the policy files) shared with row 141's recipe key; the governance list gains everything it finds outside the list (the table above); a test that the list covers it, a precondition for any `exec-root` record | `gate-evidence.mjs`, the walk's module, their tests | orchestrator | nothing |
| X2 | export `governanceChangeAt`; the exec root as a resolved commit and a private worktree; the decline against E at the start; the end-of-run recheck of the worktree against E; the record writes `machinery=exec-root` and `execRootCommit=E` only when both hold | held-tool-watch, `gate-evidence.mjs`, held_tool_watch_test.py | agentic-tools, orchestrator | nothing |
| X2b | the lander's own check of E (in its dev history, `governanceChangeAt(E, commit)` unchanged) before it admits `exec-root` | the integrator's slice 2b code | orchestrator, eprfs | nothing |
| X3 | the carried-run switch that skips the tracked findings write and the cycle and reading writes | `gate-runner.mjs`, its test | orchestrator | nothing |
| C1 | `held-tool-watch carry-watch --grant`: bounds 1 to 3, the grant seat with the capability probe, the acknowledgement to every live session, a stop recorded once, an empty inherited environment, and the hook-spawned carry skipped while it runs | held-tool-watch, held-tool-ensure, their tests | agentic-tools | nothing |
| C2 | the three measures' registry declarations and headline slots (`carry-unanswered@1`, `carry-grant-expired@1`; `carry-grant-unverified@1` is slice 1b's) | `measures.yaml`, epr-cli report | eprfs, orchestrator | nothing |
| C3 | the `processes[]` entry under `epr device supervise` | `workspace-device.manifest.json` | Edge watch glob | an authorised Edge roll |

X1 to X3 and C1 to C2 are one landing: one full run, and none of it rolls. Until C3, carry-watch runs in
the foreground in a session's terminal, which is enough for the a2o story and for a second device's run.
C3 then rides the next authorised roll bundle, and nothing waits on it.

None of this lets a lander admit a carried verdict until slice 2b is built (the integrator's change in
`decideReuse` and `reusableHit`). Until then the records are written and read by `admit-verdict` and
`carry show`, and every landing still runs its own gates. That is the expected order, not a gap.

## Asked of the integrator

1. Whether equality (X2) replaces relocation for the carried slice, given ruling 1. If yes, the ten
   files' sites leave this slice's path, and the GATE_ROOT page's "runner work" stays a named later
   option.
2. Whether carry-watch's command is held-tool-watch's sessionless carry pass (this page) or a Rust
   `epr flow carry-watch` (the carrier page). The behaviour and the records are the same. The
   difference is where steps 4 to 6 live.
3. Whether the claim note goes to every live session on the device now, with slice 5's
   `carrier@<device>` deferred to naming.

## Not checked

- Whether `held-tool-ensure` can see carry-watch's lock without a race at start.
- The spawn closure (scripts the runner spawns by path, not import). Only imports were walked.
