---
id: "backlog-steward-node-registered-protocols-never-answered"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "steward/node registers the shard and storage-sync protocols with full support and never answers them"
slug: "steward-node-registered-protocols-never-answered"
written: "2026-12-06"
author: "Claude (Opus 5.5, docs round for the unattended gate carry plan)"
status: "backlog"
priority: "medium"
relatedNodeIds:
  - "genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md"
  - "genesis/docs/content/elohim-protocol/architecture/2026-05-02-elohim-hub-boundaries-design.md"
tags: [steward, steward-node, p2p, libp2p, storage]
---

**Defect.** `steward/node/src/p2p/transport.rs` registers `ShardProtocol` (`:427`) and
`StorageSyncProtocol` (`:434`) with `request_response::ProtocolSupport::Full`, so the node
advertises that it answers both, with request timeouts of 60 s and 30 s (`:425`, `:432`). The
swarm forwards each inbound `ShardRequest` and `StorageSyncRequest` to the sync coordinator, and
`steward/node/src/sync/coordinator.rs:129` matches them, with the Bitswap events, in an arm that
does nothing, which drops the response channel. Line numbers are at branch
`chore/node-dead-code` (`41495aa447`); dev `af0363ba14` holds the same code a few lines lower
(the shard registration at `transport.rs:436`, the arm at `coordinator.rs:135`).

**What the requester sees.** A peer's request normally ends in a closed stream; a timeout can
come first. (Codex, `genesis/local-dev/carry-1203/receipts/node-dead-code-review2.md` on Shem,
17:25Z: "Full support confirmed (`transport.rs:427,434`); forwarded requests are dropped
unanswered (`coordinator.rs:129`). Normally this closes the stream; 'always' overstates it —
timeouts can precede dequeue.")

**History.** The lint cleanup's first p2p commit (`c2801461f5`) dropped these channels in the
swarm loop instead of after the coordinator dequeued them; Codex held that as a change in when an
unanswered requester sees its failure (`node-dead-code-review.md`, 16:59Z). `e8870743fb` and
`f0b85dc1a6` restored the forwarding and the coordinator arm as on dev, and the arm's comment now
says what happens: "no handler on this node answers them; dropping the event here drops the
response channel, so the requester sees the stream close." The file-head TODO of `transport.rs`
names what would answer them: a handler on this swarm that delegates to elohim-storage's shard
and storage-sync services.

**Probe.** A two-node test that sends a `ShardProtocol` or `StorageSyncProtocol` request to a
steward node and asserts an answer would fail today with an outbound failure.

**Done when.** Either a handler answers both protocols (delegating to elohim-storage's shard and
storage-sync services), with a two-node test, or the node stops registering protocols it does not
serve, so a peer is not told it can ask. See also `steward-node-swarm-command-receiver-dropped`.
