---
id: "backlog-release-fallback-head-applies-without-an-election"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A peer can install an attested release version that no election selected, when the elected version is not on that peer"
slug: "release-fallback-head-applies-without-an-election"
written: "2026-12-23"
author: "session-2026-12-23-release-ceremony-review"
status: "open"
priority: "high"
cluster: "arch-dataplane-refactor-backlog"
relatedNodeIds:
  - "backlog-task-release-adoption-controller-observe"
  - "backlog-task-release-soak-attestation-rail"
  - "backlog-release-binding-is-read-from-the-row-not-the-elected-record"
tags: [upgrade-propagation, release-channel, election, revert, elohim-storage, content-store]
---

When a peer does not hold the elected head's record, `resolve_content_head` in the `content_store`
zome falls through to the root author's newest version. That answer carries no election, so storage
reads its tier as `HeadTier::None`. `verify.rs` and `decide_post_verify_action` in `watch.rs` treat
`None` like `Earned`: once the attestation threshold is met, the release is applied.

**What a person could see.** A release is reverted because it is bad. A peer that has not yet
received the reverted-to version still finds the bad one, newest and well attested, and installs it.

`decide_post_verify_action_gates_the_threshold_at_earned_only`, the decision table's test, lists
`Earned` and `Staging` and has no row for `None`.

**Likely cure.** `None` waits and never applies. Decide first what a channel that was never declared
should do, because it also reads `None` and today applies on votes alone.

**Done when** the table has a row for `None` in each mode, and a household run shows a peer that
lacks the elected record waiting, then applying the elected version once the record arrives.

**State.** Found by GPT-6.3 Astra (2026-12-23); the branches are confirmed in code by ThinkPad and
Ethosengine. Not reproduced. Not part of the vote author check that lands around that date.
