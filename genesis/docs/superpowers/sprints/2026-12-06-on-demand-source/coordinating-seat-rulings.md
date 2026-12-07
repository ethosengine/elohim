---
id: on-demand-source-coordinating-seat-rulings
status: recorded
date: 2026-12-07
---
# The coordinating seat's rulings on 1R and the first slice of 1D

Read this with the [six-station plan](../../plans/2026-12-06-on-demand-source-and-shared-builds-plan.md), the [source review report](task-source-review-report.md) and the [dev reconciliation](dev-reconciliation.md). It records two rulings by the coordinating seat, the orchestrator on Shem, as written in its flow notes on gap 5 of the unattended gate carry plan (the notes say they sit there because this plan has no gap label in that checkout's sidecar). The plan body and the three review reports are not changed. Each review is an independent technical review; neither ruling is the steward's acceptance.

## 1. Station 1R, 2026-12-06 21:59Z

Review: Opus reviewer, against dev `f8cfec1681`, receipt `genesis/local-dev/carry-1203/receipts/on-demand-1r-review.md` (on Shem, untracked). Verdict: CHANGES REQUESTED, three P1s.

1. Step 5. An index whose stat data cannot match a mount makes `brit status` and `brit diff` rehash and fetch every body, and the stated A/B check would still pass. Write the index stat from the descriptor metadata, and assert zero unrelated fetches after `brit status`, before and after a remount.
2. Step 2. The tier wire serves only v1 nodes and admits a root alone. The metadata root needs a verb addressed by path under the descriptor, and a source variant that checks view, recipient and expiry, never `Channel`. A separate source-read grant cannot be built with the grant types that exist.
3. The proof names `just test mesh`, which runs one host's own household; it must name the sibling-device leg.

Ruling:

- None of the three P1s is inside the first slice of 1D (Git-neutral descriptor and metadata records in `eprfs-core`, a builder from a verified tree, a Hydrator read core over a local store, fetches counted by a counting store). That slice proceeds on the Codex lane on Shem, and it ticks no checkbox.
- Owed by the 1R author before any later step of 1D: an addendum answering the three P1s, as a new file.

## 2. The first slice of 1D, 2026-12-07 00:03Z

Review: Opus reviewer, of `origin/self/on-demand-source-1d-core` `6fb7523905` from committed objects, receipt `genesis/local-dev/carry-1203/receipts/on-demand-1d-core-review.md` (on Shem, untracked). The reviewer ran nothing; the five tests and the gate times are the author's report. Verdict: APPROVED WITH CONDITIONS, no P1.

Confirmed by the review: no v1 address changes; deterministic canonical records that refuse noncanonical input; metadata bound to its v1 directory and checked again on a cache hit; leaf lengths checked against bytes; nothing returned unverified; an opaque source identity with no Git meaning; the new files inside the purity scan; the zero-fetch proof counted by the independent `CountingStorage`; the eight locks consistent; and the Edge selection reading right (`cargo-build-storage` and `cargo-build-doorway` watch the core crate and the locks).

Ruling: the slice joins the held roll batch only after these conditions, because a rolled record format is frozen.

1. Negative tests for the four binding checks (the directory binding, the row-kind check, the aggregate check and the parent-size check), each of which can be deleted today with all five tests still green.
2. Golden bytes and CIDs for one descriptor and one metadata node.
3. The budget bounds fetched bytes per a caller-set budget; it no longer caps logical size at 1 GiB, and it does not last the Hydrator's whole life.
4. The wrong-length refusal is a named error variant.
5. The addendum says the source scope is never `Channel`, and the 1D report cites the addendum.

Left for the mount station, not conditions: the borrow and mutable-self shape of the Hydrator, and the descriptor CID as the tier root.

## What stays the steward's

- Acceptance. 1R's acceptance, and acceptance of 1D, are the steward's. A review verdict and these rulings are not acceptance.
- The source-read grant. The source review report asks that the first remote proof run under a separate source-read grant (its item 4), and the 1R review found that no existing grant type can express one: `grantsCarry` binds runner, projects and refs (`carry/grant.rs:34-97`, as the review read it), and the peer gate does not read it. Granting it is the steward's act.
- The roll. The slice selects the Edge build and deploy at dev, so it lands only with the held roll batch, and that batch lands only on the steward's word.
