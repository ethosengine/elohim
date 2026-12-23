---
id: "backlog-patch-answer-can-deny-or-misname-the-version-it-wrote"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A PATCH can answer 'nothing was written' after the conductor wrote, and two publishers still take the row's anchor as their own version"
slug: "patch-answer-can-deny-or-misname-the-version-it-wrote"
written: "2026-12-23"
author: "session-2026-12-23-release-ceremony-review"
status: "open"
priority: "medium"
cluster: "arch-dataplane-refactor-backlog"
relatedNodeIds:
  - "backlog-release-binding-is-read-from-the-row-not-the-elected-record"
  - "backlog-task-release-channel-ceremony-driver"
tags: [elohim-storage, conductor-write, sqlite-lock, retry, release-channel, app-pipeline]
---

`PATCH /db/content/<id>` writes a version through the conductor and then projects it into the row.
Two gaps follow from the order of those steps.

**1. A lost row lock is reported as "nothing was written".** When the conductor has committed the
version and the projection then loses SQLite's lock (`ContentService::update_via_conductor_with_receipt`,
`project_own_commit`), the error reaches `services/response.rs` `error_response`. Its lock-loss arm
answers a shed with `Retry-After` and reasons that nothing was written and the same call can be
offered again. On this path that is false: a version exists, and a caller that retries writes a second.

**Cure.** Mark an error raised after the conductor's commit so that it cannot be classified as a
shed. Retry the projection locally, and if it still fails, answer with a status that says the version
was written, naming its action hash.

**2. Two publishers still read `dhtAnchorHash` as their own version.** The row can name another
version by the time it is read. Storage answers `authoredActionHash` for exactly this.

| Publisher | Where |
|---|---|
| `scripts/ci/stage-spa-blob.sh` | `authored_action`, read from the PATCH answer |
| `genesis/a2o/scripts/steward-publish.ts` | `head = landed.dhtAnchorHash`, read from a later GET |

**Cure.** Read `authoredActionHash` from the PATCH answer and refuse when it is absent, once every
storage peer that these two reach sends the field.

**Done when** a test in which the projection loses the lock after the commit shows that no retryable
"nothing was written" answer is sent, and a second write between the PATCH and the read cannot change
which version either publisher declares.

**State.** Found by GPT-6.3 Astra's review of the storage field (2026-12-23); ThinkPad and
Ethosengine confirmed both in code. Neither was reproduced on a live mesh. Both are older than the
field.
