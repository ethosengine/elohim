---
id: "backlog-steward-node-swarm-command-receiver-dropped"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "steward/node binds the swarm command receiver as _swarm_cmd_rx and drops it, so every SwarmCommand send fails"
slug: "steward-node-swarm-command-receiver-dropped"
written: "2026-12-06"
author: "Claude (Opus 5.5, docs round for the unattended gate carry plan)"
status: "backlog"
priority: "medium"
relatedNodeIds:
  - "genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "genesis/docs/content/elohim-protocol/architecture/2026-05-02-elohim-hub-boundaries-design.md"
tags: [steward, steward-node, sync, p2p, libp2p]
---

**Defect.** `steward/node/src/main.rs:194-196` (branch `chore/node-dead-code`, `41495aa447`;
`:196-197` on dev `af0363ba14`) creates the channel between the sync coordinator and the swarm
as `let (swarm_cmd_tx, _swarm_cmd_rx) = mpsc::channel::<sync::coordinator::SwarmCommand>(256);`.
The receiver is bound to an underscore name and dropped at the end of its block, and the swarm
event loop is spawned with only the event sender. So every `SwarmCommand` the coordinator sends,
`SendResponse` for an inbound doc-sync request among them, fails, and the swarm consumes none.

**Evidence.** Found by the agents of the `steward/node` lint cleanup on 2026-12-06 (the
orchestrator's flow note on plan gap 5): "main.rs:196 binds and drops the swarm command receiver,
so the node never sends a doc-sync response or periodic request". Confirmed by Codex as
pre-existing in `genesis/local-dev/carry-1203/receipts/node-dead-code-review.md` on Shem
(16:59Z): "dropped at block exit; sends fail, and swarm consumes none". The cleanup keeps one
`expect(dead_code)` on `SwarmCommand` citing the p2p row of the hub-boundaries design, with the
reason that main.rs drops its receiver (`5662aa1158`).

**Why it matters.** The node's doc-sync protocol is registered and its coordinator builds
responses, but no response or periodic request leaves the node. A peer asking for doc sync gets
no answer from it.

**Probe.** `grep -n '_swarm_cmd_rx' steward/node/src/main.rs`. A two-node test in which one node
requests doc sync from the other and waits for the response would fail today.

**Done when.** The swarm event loop receives the command channel and acts on each command, with a
two-node test of a doc-sync request answered, or the command path is removed with the coordinator
code that feeds it. See also `steward-node-sync-outbox-grows-without-bound` and
`steward-node-registered-protocols-never-answered`.
