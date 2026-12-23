---
id: "backlog-release-binding-is-read-from-the-row-not-the-elected-record"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "A slug counts as bound to a release channel when its row says so; nobody checks that the elected version carries the binding"
slug: "release-binding-is-read-from-the-row-not-the-elected-record"
written: "2026-12-23"
author: "session-2026-12-23-release-ceremony-review"
status: "open"
priority: "high"
cluster: "arch-dataplane-refactor-backlog"
relatedNodeIds:
  - "backlog-task-release-channel-ceremony-driver"
  - "backlog-task-release-apply-vehicles"
tags: [upgrade-propagation, release-channel, app-bundle, election, elohim-storage, app-pipeline]
---

**Until this is cured, a successful bind is not proof that the slug's elected version carries the
binding.** The row can name a channel that no elected version names:

- a bind beneath an earned head: the PATCH writes the row, and the election refuses the version;
- a PATCH that carries only `metadata.releaseChannel` does not go through the conductor at all, so
  the text changes and the head does not.

Four readers trust that text, or a pair of answers read one after the other:

| Reader | What it takes as proof |
|---|---|
| `release-ceremony.ts` `alreadyBound` | the row's text, and an election for the version the row names; the two are never tied |
| `scripts/ci/app-release-stage.sh` `slug_bound` (the skip and the read-back) | the row's text |
| `release_adoption/apply.rs`, `bound_release_channel(row.metadata_json)` | the row's text |
| `scripts/ci/publish-app-release.sh`, the CURRENT shortcut | the row's manifest and a separately read head; its line carries no `standing=`, so a rebuild after an unconfirmed publish can end as a plain success |

So the App stage can end `released=… adopted=<every peer>`, exit 0, for a slug whose own election
selected a version without the binding.

**Cure.** Read the binding from the elected version itself. `GET /db/content/<id>/head-record`
answers `headActionHash` and that action's record from the peer's conductor. Require the action to
be the elected one (`/head?election=live` with `electorSource: live`), then read the channel from
the record. One reader in storage that answers "the elected version's channel" would serve all four
better than four decoders. For the CURRENT shortcut, compare the manifest of the exact elected
record.

**Before the App stage uses it:** read `/head?election=live` for every bound slug on alpha. A slug
without a live elector would turn the App build red.

**Done when** each of the four refuses a slug whose row names the channel and whose elected version
does not, shown on the household mesh.

**State.** Found by GPT-6.3 Astra's review of the release ceremony (2026-12-23) and confirmed in
code by ThinkPad and Ethosengine. Not reproduced on a live mesh. It is older than the ceremony
repairs of that day.
