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
  the carrier notices a sibling's miss without a hand-over cue to any session, obtains its own
  answer from a local moored session, and writes a `machinery=exec-root` record whose granted verdict
  the lander admits. The scenario genesis/a2o/features/devflow/carry-under-steward-grant.feature passes.
cites:
  - "carrier-acts-under-a-steward-grant-design | Defines the grant, acknowledgement and steward rules that the watcher must enforce. | sha256:b584a49beb33f03d | path: genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md"
  - "2026-11-28-gate-root-coverage-findings | Maps where gate machinery reads and writes so the execution-root comparison can cover the right paths. | sha256:0ba172dab258b8a6 | path: genesis/docs/superpowers/sprints/2026-11-28-gate-root-coverage-findings.md"
---

# Carry-watch under a grant, and an exec root by equality rather than relocation

This page describes the slice after `epr flow carry record` and held-tool-watch’s call to it.
The carrier is a device running a gate under an expiring steward grant. A sibling’s hand-over posts
a miss when it has no verdict for a gate’s exact input key (its closure). The lander is the device
that decides whether the resulting verdict can stand in for its own gate.

The integrator asked two questions on 2026-11-29:

1. What carry-watch is, concretely, now that the berth half of slice 3 has landed.
2. For the exec-root machinery, which of the GATE_ROOT audit's ten files and two dozen sites come first.

It builds on the carrier page (`2026-11-27-carrier-acts-under-a-steward-grant-design.md`), whose bounds 0
to 6, measures and acknowledgement rule it does not restate, and on the GATE_ROOT findings
(`genesis/docs/superpowers/sprints/2026-11-28-gate-root-coverage-findings.md`). Every code claim was read
at dev 684bf4b268 on ethosengine on 2026-11-29. The import inventory below came from a read-only walk.
The implementation status was checked again at dev `501af520fe9a` on 2026-12-02.

The integrator accepted execution-root equality as a substitute for relocating the gate machinery, with
the checks below (2026-11-29 note #5147). The integrator put row 141 ahead of implementing the
granted carrier and queued this page for the next documents landing (19:17:45Z). Row 141 is the
gate-key work that limits the cost of unrelated recipe edits. The approved approach leaves
isolation deferred. The watcher’s implementation and acknowledgement routing
remain proposals, and the existing steward rules on activation and admission still apply.

## Where things stand at dev 501af520fe9a

| piece | state |
|---|---|
| slice 1: the grant (`covenant record --kind grantsCarry`, `carry verify-grant`, the grant `Cite`) | on dev |
| slice 2a: the lander's intent and the carrier's yields | on dev (59725bf2c) |
| slice 2b: the lander calls `admit-verdict` before reusing a carried verdict | wired for own and sibling verdicts, in shadow by default (a37dd4e4, 69554a4d, 0dc7a7e7); the lander’s independent check of the execution root in X2b remains open |
| slice 3, berth half: `berth claim cargo --grant CID --pid N`, `berth acked`, `berth capabilities` | on dev (9d3448579, 469bdb8e); lease and acknowledgement fixtures exist; the grant-specific shift-proxy and device-channel boundary checks remain open |
| the carrier record's parser and `judge` (the stopped slot, clean-first pairing) | on dev (0ae84e2a42, 684bf4b268) |
| the record's writer (the verb, held-tool-watch's call) | on dev (1322f962 and the held-tool-watch caller); the integrator confirmed the landing’s second-device gate results on 2026-11-29 |
| the machinery decline: held-tool-watch declines a candidate whose diff touches `SIBLING_REUSE_GOVERNANCE_PATHS` | on dev (883c903bb) |
| `machinery=exec-root` | current held-tool-watch writes `--machinery candidate` (`_carrier_record_argv`), which `judge` refuses for carried reuse |
| carry-watch | not built |

## The exec root: equality, not relocation

**The finding.** The integrator's ruling 1 on the GATE_ROOT page says a candidate that changes gate
machinery may still be tested, but its verdict is not admissible as a carried verdict. The machinery
decline already on dev compares the paths in `SIBLING_REUSE_GOVERNANCE_PATHS`
(`gate-evidence.mjs`), plus the declared gate entries and recipes, against the candidate’s merge base.
Relocating the reads would let the carrier test a candidate with machinery edits while running
trusted machinery. Ruling 1 still excludes that candidate’s verdict from carried reuse. The
accepted design uses equality for the candidates whose verdicts can be reused:

> A carried run may write `machinery=exec-root` and `execRootCommit=<E>` once X1’s coverage test
> passes, the candidate passes the existing merge-base governance check, and both worktrees match
> E’s committed machinery and lookup inventory before and after the gate. An unreadable check
> cannot establish a match.

**Equal at the start, rechecked at the end.** The start check compares the two commits and checks
the clean, detached worktree that will run. The candidate's recipe and tests run with the device user's
rights in a writable worktree, so
they can rewrite anything the machinery spawns or reads later in the run: `run-local-gate.sh` is spawned
per recipe after rust-style, `gate-steps.sh` and `cargo-lint.mjs` run inside it, `measures.yaml` is read
after the recipe, and a dropped-in `node_modules` would be resolved. So before it writes `exec-root`, the
carrier checks both worktrees against E again. Before the gate, E’s committed tree and submodule
pins establish the expected committed entries and X1’s declarations establish the admissible lookup
paths and entries. An undeclared or unreadable resolver input, including an ignored `node_modules`
already present at startup, fails the start check. Capture the verified lookup inventory for the end
check. Both checks detect drift in the candidate and the trusted checkout. The writable E checkout
supplies tools but does not supply the baseline for the end check.
The suite view’s `dirtyAfterRun` is a precedent for checking tracked and ordinary untracked paths.
It does not check ignored files such as a newly created `node_modules`, so it is insufficient on
its own. After a gate has run, a difference or unreadable end check writes `candidate`, which
`judge` refuses. Ark runs
the recipe with `Isolation::None` (task.rs:666), so the recheck shows a rewrite that was left in place,
and code that restores the bytes before it exits is not seen. Relocation would do no better, because the
trusted root is as writable by the same user. The carrier page's non-boundary holds here unchanged: code
with the device user's rights can forge this record too.

The record states that the covered machinery matched E at the two checks. It is an account of those
observations and cannot establish which bytes ran between them.

**Why the decline does not already give this.** `siblingGovernanceChange` (`gate-evidence.mjs`) compares
the candidate HEAD with its merge base with `origin/dev`, not with a chosen exec root. A candidate based
on an older dev therefore passes the decline with older machinery. Its record must not say `exec-root`
against a newer E. The comparison already exists with an explicit base: `governanceChangeAt({ root,
base, head, env, spawn })` (`gate-evidence.mjs:730`), private today. Its diff is a tree comparison of the two commits
(`git diff --name-only base head`, `gate-evidence.mjs:731`), with no merge base, so it reads equality whether
or not E is the candidate's ancestor. It also compares every manifest's gate entries and trigger steps and
each gate recipe's closure in the justfile (`:737-774`). Calling it with `base = E` adds a second
comparison. The existing merge-base decline still enforces ruling 1. A candidate that edited
machinery to match newer E still declines if those edits differ from its own merge base. X1 is
required before this path can write an `exec-root` record. At the start,
a difference or unreadable result records a declined carry claim before running the recipe, with
reason `governance change vs exec root`. After the gate exits, a passed start check and a passed end check
allow the carrier to record `exec-root`. A changed or unreadable end check leaves a `candidate`
record, which `judge` refuses for carried reuse.

**The cost of declining.** A candidate based on a dev older than the latest machinery change is declined
even when it touched no machinery itself. Machinery changed about daily in the week of the first
review. Rebasing onto the dev the carrier fetched is one remedy when the machinery differs. The
landing device can still run its own gates when the carry declines.

**The lander checks E itself.** E is the runner's word: carry-watch resolves it from its own fetch and
writes it to `execRootCommit`, which the parser checks for format only. Before it admits an `exec-root`
record, the lander (slice 2b's `admit-verdict`, or the JS half beside it) requires E to be in its own dev
history (`merge-base --is-ancestor E origin/dev`) and recomputes `governanceChangeAt(base = E, head =
<the verdict's commit>)` with its own trusted code. It admits `exec-root` only when that reads unchanged.
The lander accepts historical E for this check if it belongs to its own dev history and the
candidate’s covered machinery matches it. It refuses an E outside that history or a mismatch.
It cannot establish whether the carrier itself made either worktree check.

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
files a recipe names by path included), plus the policy files above. The coverage test is for
repository machinery that these entry points resolve. A dynamic lookup needs a declared path set
the check can inspect. An unresolved lookup, unknown file type or unreadable covered path cannot
support an equality result. Passing the coverage test is release evidence for the machinery inventory.
The start and end comparisons check the actual run against that inventory on each pass. Both are
required for an `exec-root` record. The same machinery walk serves row 141’s recipe-scoped
key and the governance list. The existing `recipeClosureAt` reads gate recipes and their calls to other
recipes. Its current tests cover those recipes and a fixed list of machinery paths. The full import,
spawn and policy coverage test remains to be built. Recipe-scoped selection and the recipe key have
shadow readers on dev. The recipe key still has no enforcement mode.

**What equality does not cover, and where each goes.**

- *Writes from a carried run* (GATE_ROOT page, ruling 5): the runner can update the tracked
  `.claude/data/architecture-findings.jsonl` in the main checkout. Cycle observations and readings
  go into the carry worktree's `.eprfs` and vanish with it. The equality checks do not change these
  writes. X3 adds one carried-run switch to suppress the three writes in `gate-runner.mjs`.
- *Policy*: `pool-policy.json` and `measures.yaml` are in the list, so equality already makes the
  candidate's policy the exec root's. The GATE_ROOT order's third step ("policy from the trusted root,
  the refusal form first") is met by the same check and needs no separate site.
- *Data that follows the candidate* (ruling 4): `.ci-ignore` is in the list. The fleet-roll inputs and
  the changed-file list do not reach a carried run (the reader's correction (c): the carrier passes a
  project name). Nothing to do for the carried slice.
- *The toolchain*: `rustc -vV` and `cargo metadata` run in the candidate's directory, so its
  `rust-toolchain` and Cargo config apply. These are candidate inputs. The Cargo gate key holds
  the compiler reading and the committed root `.cargo/config.toml` blob separately
  (`gate-evidence.mjs`); the compiler reading alone cannot identify effective Cargo configuration.
- *`GIT_*` inherited under pre-push*: not a carried-run concern (correction (d)). It stays the pre-push
  follow-up the GATE_ROOT page names.
- *Relocation itself*: if a later ruling admits results from testing a candidate with machinery
  edits under unchanged trusted gate machinery, the
  ten files' sites become the work. The site list on the GATE_ROOT page still holds at 684bf4b268: each
  cited line was re-read (`gate-runner.mjs:451`, `:594`, `:1423`, `:1484`, `:1504`, `:2008`;
  `gate-task.mjs:78`, `:118`, `:191`; `run-local-gate.sh:29`, `:44-48`). It is not on this slice's path.

**The exec root itself.** Today held-tool-watch's trusted root is `REPO_ROOT`
(`held-tool-watch:157`), the checkout the watcher runs from. That is usually the main checkout's working
tree, at whatever commit it holds and possibly dirty. E must be a commit, not a working tree. Per pass,
carry-watch resolves `origin/dev` once from the fetch it just made, checks out E as a private detached
worktree with hooks, LFS and filters disabled (the candidate's own preparation, `held-tool-watch:1424-1428`),
and uses that worktree for trusted code and policy during closure recomputation and governance checks.
The activity, attestation and grant lookups must still resolve the device’s existing stores, including
the flow store its peer daemon serves. E goes on the carry claim (`env:exec_root`, the carrier page's bound
5) and on the record (`execRootCommit`). The worktree is refreshed only between passes.

## Carry-watch, concretely

**One carrier per device, sessionless, under a grant.** Today's carry pass (`held-tool-watch carry`)
is spawned by the `held-tool-ensure` hook from whichever session's tool call finds the lock free. It
inherits that session's environment, and it claims its seat as `held-tool-carry-<pid>`, which berth
refuses ("no P1 session"), so on ethosengine its one attempt declined (the carrier page, 2026-11-28). Carry-watch replaces it. It runs with no
session and claims its seat as the grant holder that berth now knows. The proposal retains polling.
When idle it polls the device’s served flow store every 60 seconds for open sibling misses. It
considers at most one per pass, waits for that pass to finish before polling again, and holds no
build seat between passes.

**Shape: the verbs stay in epr; the pass stays where steps 4 to 6 already are.** The carrier page names
`epr flow carry-watch` as an ark `processes[]` child. This page proposes that the child's command be
held-tool-watch's carry pass in a new sessionless mode, `held-tool-watch carry-watch --grant
<commitment>`, rather than a Rust rewrite of it. The reasons:

- held-tool-watch already fetches by exact id, prepares the detached worktree, recomputes the closure
  through trusted orchestrator code, declines machinery changes, yields, maps stops and writes a
  carrier record. Reachability from a grant-covered ref is new.
- epr owns the existing grant verification, claim, record and admission verbs. The claim writer
  still needs grant, runner, execution-root and declined-claim attribution. Slice 4’s inspection of an existing claim remains open.

What carry-watch adds to the pass:

1. *Grant admission (bounds 1 to 3).* The proposed `--grant` takes the grant Commitment’s CID. At start
   and at the top of each pass, `epr flow carry verify-grant <commitment> --json` must pass on the
   carrying device. The exact Commitment lookup now exposes `verifiedBound` in its local JSON
   when the full audit passes and the signed clause and Commitment agree on a start time that has
   arrived. The watcher must require that object. A legacy audit can still say `verified` for a
   future or inconsistent start. The object gives the steward, runner, covered projects and refs,
   and both ends of the validity interval. Clause lookups and historical audits omit it.
   Before any fetch, the miss's signer must stand for the grant's steward and its project must be
   one the grant covers. After fetching the exact commit, bound 4 of the carrier page requires it
   to be reachable from a branch covered by the grant before the carrier creates the candidate
   worktree. If reachability cannot be verified, record the decline `ref`. A failed grant check before
   selecting a miss ends the pass without a claim. Once a miss is selected, a refusal records a declined
   carry claim for that miss with its reason (`grant`, `signer`, `declined-by-grant`, `expired`),
   as the carrier page states.
2. *The seat as the grant holder.* Berth manages device leases and session notes. The cargo seat
   reserves one build slot. `berth claim cargo --grant <commitment> --pid <own pid> --ttl <pass>`,
   renewed only while the grant is unexpired (berth leaves that duty to the caller, its usage says), and
   `berth release cargo --grant … --pid …` when the run ends. Before each claim: `berth capabilities --json`
   must list the grant holder kind, or carry-watch declines to run, naming the cure (the main checkout
   predates 9d3448579). The berth lease reserves local capacity. The separate carry claim tells peers
   which miss is being taken. C1 still needs to settle whether the lease is held while waiting for an
   acknowledgement, and the initial TTL that reserves the seat through an in-flight gate after grant
   expiry or revocation.
3. *The acknowledgement (decision 3, 120 s), without slice 5's address.* The carrier page leaves routing
   the claim note to `carrier@<device>`, which is not designed. This page proposes not waiting for it.
   Carry-watch sends each live session moored on this device (from `berth status`) a note identifying
   the same proposed carry by miss, project, commit, closure and grant Commitment,
   under a sender label `carrier:<grant cid prefix>`. That label is not a session: `berth say` records it
   as given and checks no mooring. Carry-watch then accepts the first reply that meets the carrier page's
   rule. The reply names the sequence number (`dseq`) on the note addressed to that session, comes
   within 120 seconds of that note, and comes from a session that passes `validate_voiding_session`.
   The reply needs no recipient address. As the carrier page specifies, the watcher reads what the
   answering session said on the same device and matches `carry-ack #<dseq>` to its proposal.
   The watcher declines as `unanswered` when no eligible reply arrives within the window.
   The carrier page already settles which reply wins when several sessions are open. `berth acked` is the
   cheap pre-check per addressee. Before replying, the answering agent needs to see the proposed carry
   and grant. On the carrying device, run
   `epr flow carry show --miss <folded-event-cid> --project P --closure K --commit C --grant <commitment-cid> --json`.
   Use the event CID shown by that device’s `epr peer intents --misses --json`; folding adds the
   announcer and changes the issuer’s original event CID. When a listing still displays a superseded
   posting, inspection names the current posting and refuses the original tuple. The inspection matches one open project
   row, reads the current signed grant and shows its full bound. Its ref match checks the posted
   branch name. Commit ancestry on a grant-covered ref remains unchecked until after fetch. This routing proposal would let the separate device address wait for slice 5.
   Recheck validity after the acknowledgement and before claiming the carry. Recheck again at the
   gate launch boundary, after preparation and before any candidate recipe runs. Expiry declines as
   `expired`; a revoked grant declines as `grant`. Release any claim and seat already taken for a
   declined launch. Under the carrier page’s rule, a gate already
   running finishes and leaves a carrier record. Admission uses the recorded exit time and refuses
   reuse if the grant had expired or been revoked by then.
4. *Recording a stop once* (the 2a review's gap): a stopped or declined carry writes its declined carry
   claim once, so the next pass reads the miss as settled for this grant and does not retry it into the
   same stop.
5. *No inherited session.* The child drops the active session’s variables, including the Elohim,
   Claude, Codex and berth session selectors, and every `GIT_*`. It keeps `HOME`, `PATH` and `XDG_*`
   so, for example, the device key stays readable. The carry claim and run records attribute the
   runner without borrowing a session’s identity.

**Turning off the old carrier.** The proposed `held-tool-ensure` check skips the old carrier for
the lifetime of the activated watcher, including between passes. The two launch paths must share
the same lock so a launch race cannot start both carriers. Activation remains under the steward’s
grant and the existing rollout controls. A crash after a gate exits and before a durable record
is written can still leave work eligible for retry.

## Order, cost and what rolls

The cost rule from the habit `push-gate-pays-once` applies throughout. A change to a gate governance
path refuses sibling reuse for every gate it reaches, so its landing pays one full run on the landing
device (about 3.5 hours on the landing device, shem). held-tool-watch, `gate-evidence.mjs` and `gate-runner.mjs` are all
governance paths, so the slice batches them into as few landings as it can.

| step | what | files | gate | rolls |
|---|---|---|---|---|
| X1 | one closure walk (imports, spawns, files a recipe names by path, the policy files) shared with row 141's recipe key; the governance list gains everything it finds outside the list (the table above); a test that the list covers it, a precondition for any `exec-root` record | `gate-evidence.mjs`, the walk's module, their tests | orchestrator | nothing |
| X2 | export `governanceChangeAt`; keep the merge-base decline; resolve E as a commit and check both worktrees against it before and after the run; test that matching E cannot excuse a candidate’s machinery changes against its own merge base | held-tool-watch, `gate-evidence.mjs`, held_tool_watch_test.py | agentic-tools, orchestrator | nothing |
| X2b | the lander's own check of E (in its dev history, `governanceChangeAt(E, commit)` unchanged) before it admits `exec-root` | the integrator's slice 2b code | orchestrator, eprfs | nothing |
| X3 | the carried-run switch that skips the tracked findings write and the cycle and reading writes | `gate-runner.mjs`, its test | orchestrator | nothing |
| C1 | proposed `held-tool-watch carry-watch --grant`: verify the bound, check ref reachability, claim the berth seat, get an explicit reply from an answering agent, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher while this watcher runs | held-tool-watch, held-tool-ensure, epr-cli claim and local inspection, and their tests | agentic-tools, eprfs | nothing |
| C2 | declare `carry-unanswered@1` and `carry-grant-expired@1`, and add the headline slots for them and the existing `carry-grant-unverified@1` | `measures.yaml`, epr-cli report | eprfs, orchestrator | nothing |
| C3 | the `processes[]` entry under `epr device supervise` | `workspace-device.manifest.json` | Edge watch glob | an authorised Edge roll |

On 2026-12-02, **2 of 7 stations have passed their implementation checks**. X3's carried-run write checks landed in `9ff4c28af`. C2's three readings passed both native headline tests in the eprfs gate on integration candidate `83695ffc34`. X1 now resolves the SDK test that the app-lifecycle gate runs with a literal `pnpm --dir`. That recipe still has unresolved commands and produces no execution-root digest. C1 can inspect an exact, still-open proposal against its signed grant in the serving device’s local records. Grant-covered branch ancestry, agent acknowledgement, claim and settlement, and the watcher remain open. X2, X2b and C3 remain open.

In the X2b two-device check, the lander found the carrier’s signed grant and verified that the claimed execution root belonged to its own dev history. It refused to reuse the result because X1 cannot yet enumerate all the programs the shared runner may load. X2b needs a positive result through that same admission path with complete coverage. The grant and void crossing completed in `49bcbaeef5` is slice 1b of the [carrier design](2026-11-27-carrier-acts-under-a-steward-grant-design.md).

For C1 implementation the integrator chose row 141's first milestone, local gate selection matching CI for governance files. That milestone is met. The fix in `086be212e` reduced selection for the habit-only edit from 17 gates to zero, matching CI. Ethosengine independently passed orchestrator, orchestrator-tree, eprfs-live-corpus and eprfs on dev landing `9e5e002a4`. Work on C1 starts with reading the bounds after the device verifies its local grant. Activating the recipe-closure key still needs the steward's ruling.
Before C3, an authorised trial could exercise the foreground pass with the session variables removed.
The unattended station’s proof needs the lander’s reuse line. The carrier must notice the folded
miss without a person or another agent cueing a session on the carrying device. The watcher’s own
request for a local agent to acknowledge the proposal is part of that proof. C3 rides an authorised
roll bundle. Portal consent follows a real slice 3 carry, as the steward ruled.

The slice 2b shadow calls have landed in `decideReuse` and `reusableHit`. X2b remains necessary before
admission can rely on E. Enabling reliance on carried verdicts remains subject to the steward’s
activation rules and the landers’ epr versions. The current document landing changes neither default.

## Asked of the integrator

1. Whether carry-watch's command is held-tool-watch's sessionless carry pass (this page) or a Rust
   `epr flow carry-watch` (the carrier page). The behaviour and the records are the same. The
   difference is where steps 4 to 6 live.
2. Whether the claim note goes to every live session on the device now, with slice 5's
   `carrier@<device>` deferred to naming, and which local inspection the agent uses before replying.

## Not checked

- The shared-lock handoff between the two launch paths still needs a race test.
- The spawn closure (scripts the runner spawns by path, not import). Only imports were walked.

## Stations this design is carried by

Reference lines to the stations that build this machinery (story in `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`, lines 27-37).

- [x] **X1 — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result.** (serves sprint-lands-each-closure-once)

- [x] **X2 — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change.** (serves sprint-lands-each-closure-once)

- [x] **X2b — Have the lander verify that the execution-root commit is in its own dev history and that the candidate’s covered machinery matches before admitting an `exec-root` record.** (serves sprint-lands-each-closure-once)

- [x] **X3 — Suppress tracked findings, cycle observations and reading writes during a carried gate while preserving the signed gate result.** (serves sprint-lands-each-closure-once)

- [x] **C1 — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher.** (serves sprint-lands-each-closure-once)

- [x] **C2 — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`.** (serves sprint-lands-each-closure-once)

- [x] **C3 — Enrol the watcher as a device-local supervised process, declared on the carrier and not in the base device manifest.** (serves sprint-lands-each-closure-once)

- [x] **F1 — reach and CID ruling: brit ReachLevel as a view over protocol Reach, attestation CIDs via elohim_epr** (serves pin-attestation)

- [x] **F2 — household receipt becomes a signed validation attestation the pre-push T2 reader admits** (serves pin-attestation)

- [x] **F3-exec-root — Give the gates worth carrying execution-root coverage: extract the long gates’ recipes into audited committed scripts with exact bindings and lookup contracts, add cargo-bootstrap support, start with `eprfs`, without loosening the inventory to accept what it cannot account for. Met when a real second-device `eprfs` miss is carried green with start and end checks and reused on the lander.** (serves sprint-lands-each-closure-once)

- [x] **F3b-exec-root — Give the remaining long gates the same execution-root coverage as `eprfs`: an audited inventory for each, in the form F3-exec-root set. Three inventories are complete. Split from F3-exec-root (then named F3) on 2026-12-06, when F3 was ticked on its own “Met means” sentence.** (serves sprint-lands-each-closure-once)
