---
id: "backlog-ways-and-means-graduation"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Ways and Means: its own EPR kind, and graduation steps 3 to 6"
slug: "ways-and-means-graduation"
written: "2026-12-24"
author: "claude-opus-5-6"
status: "open"
priority: "medium"
area: "epr / epr-rea / epr-cli / governance"
relatedNodeIds:
  - "habit:way-reads-true"
  - "backlog-commons-holonic-stewardship-backlog"
tags: [ways-and-means, epr-kind, governance, collaboration, graduation]
---

# Ways and Means: what waits, and for what

Design: `2026-12-24-ways-and-means-lens-design.md` and `2026-12-24-ways-and-means-graduation-design.md`.
The steward ruled on 2026-12-24 to use a schema key now and to revisit what a Way could be as its own
`EprKind` later.

| # | Item | Waits for |
|---|---|---|
| 1 | **Should a Way be its own `EprKind`?** | a reader that must treat it differently from other content (reach, standing or replication), or two Ways written by practitioners outside this repository |
| 2 | Step 3: a collective takes up a Way, through an offer that names its signed address and a Steward who did not write it approving | a steward's withdrawal reaching their other devices |
| 3 | Step 4: publish a Way beyond the author's own devices (Notarized, existing content entry) | row 2, and someone who wants one |
| 4 | Step 5: an agreement that names two Ways, and a translation that says what is lost | two real groups with a real bridge |
| 5 | Step 6: readings add up, each total opening to its parts | the same scope read usefully at two levels |
| 6 | A record kind for "works with nobody else present" | the first scope whose people need to rely on the answer |
| 7 | The app release names its build verdict | the next change to the release schema |
| 8 | Drop the app list from the root `Jenkinsfile` and read `bundles` instead | an app build that happens anyway |
| 9 | An offer made to a person or a household, and not only to a `service:` | the first group that wants its invitations read this way |
| 10 | A `red` habit means both "it broke" and "its whole proof is not reached yet", and a reading prints both as not holding | habits that declare which one they mean (raised by the CI/CD epic session) |

**What landing the lens costs.** `elohim/epr-rea/src/**` is a declared input of the Edge build
(`elohim/holochain/build-manifest.json`), though no Edge code calls the fold. Landing `way.rs` there restarts
the alpha fleet. It should ride with a roll that happens anyway, or the fold can sit in `epr-cli` until one does.

**What row 1 costs today.** Four exhaustive matches: `elohim/epr/src/kind.rs`, `elohim/epr/src/envelope.rs`,
`elohim-storage/src/services/epr_kind.rs` and `manifest_registry.rs`. Three string parsers that refuse an
unknown kind: `api/epr.rs`, `services/epr_service.rs`, `api/signal_emit.rs`. It changes storage, so it needs an
alpha roll. `epr-kind.schema.json` lists 9 of the 12 existing kinds and should be corrected first. No DNA
hash moves.

**What row 1 might buy.** A Way could then carry coupling rules of its own, stand in a different reach ladder
from articles, and be asked for by kind. None of that has a reader yet.
