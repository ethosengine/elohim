---
id: "backlog-agentic-readme-whole-pass"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "genesis/agentic/bin/README.md needs a whole-document legibility pass"
slug: "agentic-readme-whole-pass"
written: "2026-12-09"
author: "claude (station identity landing 2, session ebb99316)"
status: "backlog"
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
