---
id: carried-orchestrator-mounted-view-enrollment
title: Enroll the orchestrator gate for carried mounted execution
status: draft
date: 2026-12-13
serves: [measure-runs-on-a-peer]
cites:
  - "on-demand-source-and-shared-builds-plan | The parent plan whose station 2R this plan answers and whose 2D delivery it precedes. | sha256:e33ee32d53f3727c | path: genesis/docs/superpowers/plans/2026-12-06-on-demand-source-and-shared-builds-plan.md"
---

# Carried gate enrollment: orchestrator

- [ ] **2R** — Review one carried gate for enrollment. (serves measure-runs-on-a-peer)

## Provenance

Drafted by a gpt-6-astra design seat on 2026-12-13. Citations were checked by an independent claude-sonnet-5-5 seat (about 75 opened). No run or measurement has been made. Review advisories not applied: name the live mount-capability probe; point to where recorded gate seconds live; say how the trusted root stays separate from the candidate, since orchestrator carries its own execution root; name station 1D for the mount prerequisite.

## The gate

Recommend **`orchestrator`**, specifically its named suite, for station 2R. It is enrolled in `gate_reuse`, declares its reads, and is the default Ark Task project. This recommendation concerns implementation suitability, not measured savings. [pool-policy.json:93](../../../../genesis/agentic/pool-policy.json:93), [gate-task.mjs:27](../../../../genesis/orchestrator/gate-task.mjs:27)

Two runners-up:

| Candidate | Why defer it |
|---|---|
| `eprfs` | Its manifest spans the Rust workspace and numerous dependencies, with Cargo compilation and resource settings. It would combine mount integration with a larger compiler/toolchain closure. [build-manifest.json:14](../../../../elohim/eprfs/build-manifest.json:14), [build-manifest.json:65](../../../../elohim/eprfs/build-manifest.json:65) |
| `orchestrator-tree` | Its reads cannot all be named; the audit retains whole-tree scope. Its recipe additionally includes Jenkins validation, Python suites and native tooling. [gate-input-audit.mjs:18](../../../../genesis/orchestrator/gate-input-audit.mjs:18), [justfile:46](../../../../genesis/orchestrator/justfile:46) |

Keep enrollment distinct from delivery: 2D requires cold/warm mounted execution, eager parity, mount loss, absent carrier and rollback. Source delivery must precede enrollment activation. Neither this plan nor one gate discharges the habit’s broader offload invariant. [stations.md:23](../../../../genesis/agentic/.epr-meta/measure-runs-on-a-peer.stations.md:23), [parent plan:30](2026-12-06-on-demand-source-and-shared-builds-plan.md:30), [habit.md:4](../../../../genesis/agentic/.epr-meta/measure-runs-on-a-peer.habit.md:4)

## Its discovered input

The manifest selects `genesis/orchestrator`, recipe `gate`, and broad dispatch inputs including manifests, Cargo files, worker scripts, mesh scripts, berth and pool policy. The recipe executes `node suite-run.mjs named`; dispatch inputs alone are not the mounted closure. [build-manifest.json:192](../../../../genesis/orchestrator/build-manifest.json:192), [justfile:43](../../../../genesis/orchestrator/justfile:43)

The audit’s special `SUITE_READ_LISTS.orchestrator` route discovers:

- Every non-`tree` entry’s declared reads and named tests outside the project directory.
- `.npmrc`, `package.json`, `pnpm-lock.yaml` and `pnpm-workspace.yaml`.
- The project tree, excluding habit atoms; matching files inside declared submodules at their pinned revisions.

These rules come from [gate-input-audit.mjs:65](../../../../genesis/orchestrator/gate-input-audit.mjs:65) and [suite-inventory.mjs:82](../../../../genesis/orchestrator/suite-inventory.mjs:82). Concrete declarations include repository-wide manifest/justfile walks and submodule pins. [suite-reads.json:99](../../../../genesis/orchestrator/suite-reads.json:99)

The package closure includes `ajv`, `ajv-formats`, `js-yaml`, `picomatch` and `yaml`; inventory identity includes paths, modes, object IDs and pins. The gate additionally keys package bytes, Node version and its surrounding closure material. [suite-reads.json:33](../../../../genesis/orchestrator/suite-reads.json:33), [suite-inventory.mjs:192](../../../../genesis/orchestrator/suite-inventory.mjs:192), [gate-evidence.mjs:479](../../../../genesis/orchestrator/gate-evidence.mjs:479), [gate-evidence.mjs:1494](../../../../genesis/orchestrator/gate-evidence.mjs:1494)

**Enrollment protocol:** resolve and retain that inventory at the chosen immutable revision; record the closure key separately from the authorized source-root CID. Refuse an unavailable named listing rather than widening silently. Preserve the existing unresolved limitations: absolute-path access is not confined, optional undeclared reads can escape detection, and several system-tool identities are unkeyed. [gate-evidence.mjs:1485](../../../../genesis/orchestrator/gate-evidence.mjs:1485), [suite-run.mjs:41](../../../../genesis/orchestrator/suite-run.mjs:41)

## What a worker can actually mount today

The inspected path provides **eager source directories and authenticated tree serving, not an integrated on-demand worker mount**:

1. The carrier launches `just gate <project>` in a worktree and forces `GATE_TASK=off`; its comment identifies the unverified Ark executable lookup. The bootstrap inventory separately rejects non-off `GATE_SOURCE_VIEW`. [held-tool-watch:2475](../../../../genesis/agentic/bin/held-tool-watch:2475), [held-tool-watch:2875](../../../../genesis/agentic/bin/held-tool-watch:2875), [gate-bootstrap-inventory.mjs:277](../../../../genesis/orchestrator/gate-bootstrap-inventory.mjs:277)
2. `GATE_SOURCE_VIEW=on` captures the orchestrator source and packages. Ark’s native path opens a local store, verifies the tree, restores it completely, then checks inventories around execution. The suite subsequently copies that restored tree again. [gate-task.mjs:175](../../../../genesis/orchestrator/gate-task.mjs:175), [task_native.rs:126](../../../../elohim/ark/cli/src/task_native.rs:126), [task_native.rs:277](../../../../elohim/ark/cli/src/task_native.rs:277), [suite-run.mjs:254](../../../../genesis/orchestrator/suite-run.mjs:254)
3. `eprfs-serve` exposes authenticated batch/read/list operations with root admission, membership checking and upstream forwarding. It is a transport-facing endpoint; `eprfs-host` explicitly mounts nothing. [lib.rs:1](../../../../elohim/eprfs/eprfs-serve/src/lib.rs:1), [lib.rs:201](../../../../elohim/eprfs/eprfs-serve/src/lib.rs:201), [lib.rs:350](../../../../elohim/eprfs/eprfs-serve/src/lib.rs:350), [lib.rs:1](../../../../elohim/eprfs/eprfs-host/src/lib.rs:1)
4. The Adam worker renderer declares a compute PVC, no FUSE device mount, and five controller capabilities excluding `SYS_ADMIN`; guests have no capabilities. Bootstrap copies the embedded checkout into persistent storage. This describes declared packaging, not live host capability. [render-compute-worker.mjs:423](../../../../genesis/orchestrator/scripts/render-compute-worker.mjs:423), [worker-start.sh:85](../../../../genesis/agentic/compute/worker-start.sh:85)

Enrollment therefore needs the station-1 mount implementation, execution-root coverage for its launcher and tools, and removal or replacement of the eager restore/copy stages without weakening input verification. Preserve source-root authorization and separate writable scratch/output. Do not activate by merely removing the existing refusal. [parent plan:34](2026-12-06-on-demand-source-and-shared-builds-plan.md:34), [gate-evidence.mjs:841](../../../../genesis/orchestrator/gate-evidence.mjs:841)

## The eager baseline to compare against

**Measurement protocol:**

1. Freeze candidate revision, trusted execution-root revision, source inventory, package closure, tools, worker identity, grant and resource envelope.
2. Run the existing granted carry with its eager worktree and direct gate settings as the primary baseline. Preserve its normal invocation. A carrier selects one project; ordinary `just gate orchestrator` expands to both halves, whose timings must remain separate. [held-tool-watch:2475](../../../../genesis/agentic/bin/held-tool-watch:2475), [gate-runner.mjs:104](../../../../genesis/orchestrator/gate-runner.mjs:104)
3. Compare cold and warm mounted executions against that baseline. Optionally add Ark’s existing native **eager** source-root path as an intermediate control, explicitly labeled.
4. Record preparation, transfer and execution time separately; verified directory objects, fetched file bodies, transferred bytes, output digests, suite coverage and verdict. Include requester and worker costs. Require unchanged keyed suite expectations and parity of verdicts and deterministic output content. Preserve raw reports separately.
5. Exercise corrupt/missing source, denied reach, mount loss and absent carrier. Require the native `run-here`/`NotCarried` outcome when no carrier qualifies; label any subsequent eager success as recovery.

The parent specifies these comparisons and mode attribution; the suite requires its keyed result, and carry waiting remains bounded. [parent plan:34](2026-12-06-on-demand-source-and-shared-builds-plan.md:34), [gate-runner.mjs:2692](../../../../genesis/orchestrator/gate-runner.mjs:2692), [carry.rs:323](../../../../elohim/eprfs/epr-cli/src/flow/carry.rs:323)

## Who holds evidence authority

Keep the existing separation:

- The suite supplies its result; `gate-runner` determines recordability against the expected bytes.
- Trusted execution-root machinery publishes the carried stage after end checks; a green with a failed end check is withheld.
- Native grant admission checks carrier-record bindings; the lander independently verifies execution-root equality before enforced admission.

[gate-runner.mjs:2692](../../../../genesis/orchestrator/gate-runner.mjs:2692), [held-tool-watch:3107](../../../../genesis/agentic/bin/held-tool-watch:3107), [admit.rs:15](../../../../elohim/eprfs/epr-cli/src/flow/carry/admit.rs:15), [gate-grant.mjs:172](../../../../genesis/orchestrator/gate-grant.mjs:172)

Preserve existing reuse policy; its grant-admission default is shadow, not enforcement. Mount availability and an Ark completion cannot replace that authority. Independent review, execution receipts, acceptance and citation sealing belong to the dispatching session. [gate-grant.mjs:7](../../../../genesis/orchestrator/gate-grant.mjs:7), [parent plan:48](2026-12-06-on-demand-source-and-shared-builds-plan.md:48)

## Rollback procedure and how it is to be tested

**Procedure protocol:**

1. Prevent further mounted admissions. For an active granted watcher, use its existing `held-tool-watch.carry.off` marker in the resolved status directory. `carry off` alone removes the unattended opt-in; the granted watcher reads a different stop condition. [held-tool-watch:733](../../../../genesis/agentic/bin/held-tool-watch:733), [held-tool-watch:1038](../../../../genesis/agentic/bin/held-tool-watch:1038), [held-tool-watch:3909](../../../../genesis/agentic/bin/held-tool-watch:3909)
2. Request supervised termination and require confirmed closure before releasing claims or removing execution assets. Retain assets if closure cannot be confirmed. Unmount only after consumers exit; preserve receipts. [held-tool-watch:42](../../../../genesis/agentic/bin/held-tool-watch:42), [held-tool-watch:5435](../../../../genesis/agentic/bin/held-tool-watch:5435)
3. Start a fresh eager attempt with `GATE_SOURCE_VIEW=off`, `GATE_TASK=off`, carry waiting disabled and reuse disabled. Keep admission policy unchanged. Never reuse the interrupted attempt’s result directory. [gate-task.mjs:55](../../../../genesis/orchestrator/gate-task.mjs:55), [gate-task.mjs:284](../../../../genesis/orchestrator/gate-task.mjs:284), [gate-runner.mjs:2594](../../../../genesis/orchestrator/gate-runner.mjs:2594)

**Rollback test protocol:** interrupt before launch, during an uncached read, and after suite completion but before publication. Check no interrupted green is published, no descendants retain the mount, claims/seats settle correctly, and fresh eager execution matches baseline. Test unconfirmed termination separately and require retention. An intentional stop must not automatically launch a fallback. [held-tool-watch:5271](../../../../genesis/agentic/bin/held-tool-watch:5271), [gate-runner.mjs:2574](../../../../genesis/orchestrator/gate-runner.mjs:2574)

## Open questions for the steward

- Which worker, grant, source reach and station-1 mount adapter should enrollment use? The parent requires explicit identity and scope verification. [parent plan:40](2026-12-06-on-demand-source-and-shared-builds-plan.md:40)
- Which typed record will supply F4’s required `basis: UnderGrant`? Ark’s native gate path currently requires `OwnEnvelope` and emits `TaskCompletion::Local`. [stations.md:7](../../../../genesis/agentic/.epr-meta/measure-runs-on-a-peer.stations.md:7), [task_native.rs:111](../../../../elohim/ark/cli/src/task_native.rs:111), [task_native.rs:201](../../../../elohim/ark/cli/src/task_native.rs:201)
- What repetition count, savings threshold and recovery deadline should govern enrollment? The parent specifies measurements but no numeric acceptance thresholds. [parent plan:36](2026-12-06-on-demand-source-and-shared-builds-plan.md:36)
- Is the existing device-wide stop acceptable, or must enrollment provide project-scoped shutdown before activation? [held-tool-watch:3909](../../../../genesis/agentic/bin/held-tool-watch:3909)
