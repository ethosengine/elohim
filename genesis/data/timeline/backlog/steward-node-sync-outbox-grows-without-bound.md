---
id: "backlog-steward-node-sync-outbox-grows-without-bound"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "steward/node's SyncState.outbox is append-only: every recorded event is pushed and nothing drains it"
slug: "steward-node-sync-outbox-grows-without-bound"
written: "2026-12-06"
author: "Claude (Opus 5.5, docs round for the unattended gate carry plan)"
status: "backlog"
priority: "medium"
relatedNodeIds:
  - "genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "genesis/docs/content/elohim-protocol/architecture/2026-05-02-elohim-hub-boundaries-design.md"
tags: [steward, steward-node, sync, performance, perf-memory, perf-scale, friction-mechanical, unit-history, phase-growth]
---

**Defect.** `SyncState` in `steward/node/src/sync/stream.rs` holds `outbox: VecDeque<SyncEvent>`
(`:13`, "Pending events to send"), and `record_local` pushes every event onto it
(`self.outbox.push_back(event.clone())`, `:81`). Line numbers are at branch
`chore/node-dead-code` (`41495aa447`); on dev `af0363ba14` the push is at `:86`. Its sibling
`recent_events` is bounded by `max_recent: 1000`; the outbox has no bound.

**Evidence.** Found by the agents of the `steward/node` lint cleanup on 2026-12-06 (the
orchestrator's flow note on plan gap 5, 15:38Z to 15:46Z): "every remote apply pushes, nothing
drains". Confirmed by Codex in `genesis/local-dev/carry-1203/receipts/node-dead-code-review.md`
on Shem (16:59Z): "append-only, unbounded; remote changes feed it". The cleanup did not change
it; it is live code, not dead code.

**Why it matters.** A node that runs long and applies many changes holds every event it has
recorded in memory, so its footprint grows with history. With the swarm command receiver dropped
(`steward-node-swarm-command-receiver-dropped`) nothing sends from the outbox today either.

**Probe.** Search `steward/node/src` for `outbox`; at `41495aa447` the only uses are the field,
its constructor and the push, with no `pop_front`, `drain` or `clear`. A test that records N events and asserts the outbox length stays
under a bound would fail today.

**Done when.** The outbox is bounded or drained by the path that sends it, with a test that holds
the bound, or the outbox is removed if no sender is planned. Decide together with the command
receiver row, since the sender is what would drain it.
