---
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "What the 2026-12-13 planning-surface catch-up left open: adopt's rough edges, four stations sent back, and held mappings"
created: 2026-12-13
domain: process-meta (valueflow)
source: planning-surface catch-up, Shem session ebb99316 (claude-opus-5-5), 2026-12-13
severity: medium
status: open
relatedNodeIds:
  - "genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md"
  - "genesis/data/timeline/backlog/plan-ledger-drift-station-records-orphan-on-every-edit.md"
---

The steward asked on 2026-12-13 that the whole planning surface be brought into the station,
backlog and valueflow records. The catch-up landed nine scopes (dev eb9fc6ad6c), 220 mappings,
and 33 re-verified fulfilments. These rows are what it met and did not close.

## Rows

1. **`epr flow station adopt` has no dry run.** Seats used a first run in an isolated worktree as
   their dry run. The station-keeping skill describes a dry run. Either the verb gains
   `--dry-run`, or the skill says to adopt in a fresh worktree and read `brit status`.
2. **Adopt is not idempotent once it has moved `Verify:` paragraphs.** Re-running it on an
   adopted plan is refused ("already declares <name> with different words"), although
   `epr flow context` reads every line as `reference`. A second adopt should report
   `unchanged`.
3. **Adopt attaches a lane-level `Verify:` paragraph only to the lane's last station.** In the
   materialize-what-is-read adoption, lanes I, E, S and T each lost their verify text for every
   station but the last. The author decides whether each station needs its own verify. The
   verb should say what it did with a paragraph shared by several lines.
4. **Four scope D stations were sent back in review** (coordinator, 2026-12-13, reasons in each
   verdict note):
   - `push-gate-pays-once/E12-b`: one half (the environment-key pattern widening) is not found
     on dev. Locate it or split the station.
   - `build-earns-reach-by-attestation/F6-probe`: check 4 of its Verify has no evidence.
   - `measure-runs-on-a-peer/S1`: two of three features have no READY reading.
   - `sprint-lands-each-closure-once/C3`: the evidenced declaration uses `--ready-line`, which the
     runbook now forbids.
5. **Four reach-enforced-everywhere mappings are held** (Codex check of scope G): the old
   snapshot describes a private `HumanProfile` entry as owner truth, and the plan a profile
   signal writing to the projection. The plan's author decides. 21 other scope G records were
   dropped, because they promise single steps, not the Task stations.
6. **Unplaced lines waiting on their authors:** 11 identity lines (scope F), 5 in E1, 3 in G,
   and the operator or author choices the inventory left open (dataplane-actuation and arc,
   che-keyless `DEV_MODE`, seam-concern live P-lines, contributor-visual-surfaces).
7. **A docs edit can stale inbound cite fingerprints without any gate noticing.** The fabric
   spec's 5.1 (84484d40) landed with eprfs-live-corpus green. It turned
   `flow_edge_parity::sealed_cites_in_the_spec_derive_ok_verdicts` red for the next branch that
   ran the full eprfs gate. A docs push that changes a cited document's body should run the
   inbound fingerprint check, or the live-corpus gate should include it.
