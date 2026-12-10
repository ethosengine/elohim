---
id: "backlog-agentic-readme-whole-pass"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "genesis/agentic/bin/README.md needs a whole-document legibility pass"
slug: "agentic-readme-whole-pass"
written: "2026-12-09"
author: "claude (station identity landing 2, session ebb99316)"
status: "done"
priority: "medium"
jobs: []
tags: [readme, blind-reader, legibility, agentic, cargo-pool]
---

# The agentic README reads as a cargo-pool note, not as the directory's front door

Landing 2 of station identity added a `worktree-retire` section to `genesis/agentic/bin/README.md`.
Its `readme-blind-reader-review` loop ran five fresh readers. Every correctness finding was fixed.
Each round left 6–9 interpretability findings about the whole document, all older than the landing:

- the title names only the cargo pool, though the directory holds far more;
- there is no index;
- there is no glossary for family, slot and HWM;
- `cargo-pool` has no first-success path;
- the devfile section is stale;
- the landing helpers are not explained;
- the pre-flight table does not say which row wins for a branch that is merged and also on origin
  (raised by the sixth reader, after the L2c fixes).

**Ruling (steward, 2026-12-09):** close landing 2's loop with these findings deferred to this row.
The steward then asked for the whole-README pass to follow right after landing 2 lands, as its own
landing, with its own blind-reader loop.

Closes when a pass of the whole README ends a fresh-reader round with no correctness finding and
the author's judgment on the rest.

**Closed 2026-12-10** (commit on branch `readme-pass`, landed with this row). The pass rewrote the
README as the directory's front door: purpose and readers, prerequisites, a symptoms-to-commands
table, an index of every script, a glossary, and stale claims corrected against the code. Seven
fresh readers, correctness / interpretability / preference per round: 0/5/4, 0/7/3, 0/5/4, 0/4/3,
0/2/5, 0/4/2, 0/6/3. Rounds 1–6 were each fixed in full. Round 7 returned READY; its three major
findings were fixed (the pool root on one's own machine, "detached", what `git worktree prune`
does), along with the undefined "superseded". Its remaining minor findings (wording, the glossary's
two halves, a dead script's row, the estimate's reasoning, brit's named gaps) were left by the
author's judgment: each fresh reader finds 2–7 new interpretability points, and none since round 1
has found a correctness problem. The writer's report:
`genesis/local-dev/plan-ledger-drift/briefs/readme-pass-report.md` (local).
