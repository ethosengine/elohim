---
id: "backlog-sibling-red-can-be-lost-before-the-reuse-decision"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A sibling device's failed verdict can be lost before the gate decides to reuse its own green"
slug: "sibling-red-can-be-lost-before-the-reuse-decision"
written: "2026-12-23"
author: "gate lane, from the joint review of signed build notes and the attack on its repair"
status: "open"
priority: "medium"
tags: [gate-evidence, peer-verdicts, reuse]
---

With `GATE_EVIDENCE=reuse`, a red from an admitted sibling for the same closure must run the gate before this
workspace's own green is accepted. That holds only if the red reaches the decision. The class is one: *an answer
that lost a red reads like an answer that held none.*

**Repaired with this row.** An answer from `epr peer verdicts` that was too long (`ENOBUFS`; the limit was node's
1 MiB) or did not parse was treated as no sibling at all, and the own green was reused. `siblingAnswerRefusal` in
`genesis/orchestrator/gate-evidence.mjs` now refuses the reuse and names the cause.

**Open: a malformed red is dropped without a word.** `verdict_from_event` in `elohim/eprfs/epr-cli/src/peer.rs`
returns no row for a verdict whose slots do not read: `seconds=-1`, `NaN` or `1e400`, `commit=abc123`,
`success=False`. A probe with the real binary gave exit 0, no rows and nothing on stderr for each. Only an admitted
device can write such a row, so this is a fault or a careless producer rather than a stranger's lever. A cure:
count the rows of this project and closure that did not read, print the count in the JSON answer, and refuse the
own green while it is above zero.

**Open: a readable answer that holds no verdict rows is taken as none** (`[null]`, a row without `project`). The
present reader cannot print one; a check at the array in `readSiblingVerdicts` would close it.

**Kept on purpose.** A timeout, a missing `epr` and a nonzero exit still leave the own green standing: the sibling
was not heard, and a silent device must not stop this one. An answer that is slow as well as long ends there too.

**Next to it, display only.** `epr flow ledger` prints another device's `observedAt` as written, where
`epr peer verdicts` shows it only when it is an RFC 3339 time.
