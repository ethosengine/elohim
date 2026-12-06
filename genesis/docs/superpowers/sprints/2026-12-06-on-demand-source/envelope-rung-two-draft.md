---
id: envelope-rung-two-draft
status: draft
date: 2026-12-06
---
# Envelope rung two: the named orchestrator suite as a whole-tree Ark Task

Draft. It consumes station 2R of the [six-station plan](../../plans/2026-12-06-on-demand-source-and-shared-builds-plan.md) and its [dev reconciliation](dev-reconciliation.md); it adds no source-serving or cache design of its own.

**Rules.** Authority starts at the device and nests by grant. Nothing needs a server or another device. No signer or device is assumed. Rung one (`orchestrator-tree`, closed environment, `suite-run.mjs`) is not touched.

**What runs.** The carried, named `orchestrator` project, run as one Ark Task over the whole tree.

**Durable closure.** Today's candidate is `sourceViewFiles` (gate-task.mjs:282): the suite inventory's blobs and pins. It lacks installed modules and repository metadata. Rung two seals three content-addressed parts under one root CID:
1. the source tree at the commit, sealed by Brit;
2. a runtime package: node at the device's pinned version, plus `node_modules` resolved from the lockfile at that commit, hashed by its file list;
3. a metadata stub: commit, the gitlink pins, and the declared `suite-reads.json` entries the suite reads through Git. It contains no `.git` and no history.
The closure is held by the device that produced it for the custody term. Proposed: a missing part refuses the task rather than widening to the checkout.

**Execution adapter.** An `ark task run` kind, `node-suite`. It mounts the three parts read-only and gives a private writable temporary directory. It runs with an empty environment except the declared PATH, HOME and temporary directory, the discipline rung one declares. The suite has no network.

**Authority.**
- A source grant (descriptor, view, recipient), separate from the carry grant, gates a mount from another holder. On the producing device no source grant is needed: the source is the device's own.
- The carry grant still binds runner, projects and time.
- Preserved unchanged: the carrier's execution-root checks before and after the run, its device-head observer, private staging and validated publication. If the observer cannot cross the Task boundary, the witnessed run refuses.

**Evidence of the mode.** Each verdict records `mode: task-closure | eager`, the closure CID and its three part digests. Proposed: an eager fallback counts as recovery only, not as the task's verdict.

**Proofs for 2D.**
- Eager parity: one commit, both modes, same verdict, test count and outputs.
- A missing runtime package refuses.
- A lost mount refuses.
- Rollback is the `GATE_TASK=off` switch.
