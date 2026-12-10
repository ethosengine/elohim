---
epr-stations-version: 1
habit: sprint-lands-each-closure-once
version: 1
---

Copied from the named stations that serve `sprint-lands-each-closure-once` in the two CI/CD plans on dev,
read at feeb71eb55 on 2026-12-10 (carry plan, then parent plan, each in plan order). The
titles and `Verify:` paragraphs are as the plans write them; the plan line's box and
`(serves …)` suffix are dropped, because a stations file names its habit and carries no state.

- **X1** — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result.

- **X2** — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change.

- **X2b** — Have the lander verify that the execution-root commit is in its own dev history and that the candidate’s covered machinery matches before admitting an `exec-root` record.

- **X3** — Suppress tracked findings, cycle observations and reading writes during a carried gate while preserving the signed gate result.

- **C1** — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher.

- **C2** — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`.

- **C3** — Enrol the watcher as a device-local supervised process, declared on the carrier and not in the base device manifest.

- **F1** — Have a carrier’s `brit` and `epr` heads follow the enrolled code root unattended, `brit` first, with the health checks still read from the served checkout and every landing invariant kept. A refused or unfinished follow carries nothing on the old head.

- **F2** — Have berth and the watcher read the device’s gate policy from the enrolled code root, for every berth caller on the device, keeping the comparison of the policy actually used.

- **F3-exec-root** — Give the gates worth carrying execution-root coverage: extract the long gates’ recipes into audited committed scripts with exact bindings and lookup contracts, add cargo-bootstrap support, start with `eprfs`, without loosening the inventory to accept what it cannot account for. Met when a real second-device `eprfs` miss is carried green with start and end checks and reused on the lander.

- **F3b-exec-root** — Give the remaining long gates the same execution-root coverage as `eprfs`: an audited inventory for each, in the form F3-exec-root set. Three inventories are complete. Split from F3-exec-root (then named F3) on 2026-12-06, when F3 was ticked on its own “Met means” sentence.

- **C** — brit signs `DerivationRecord` bodies and its notes carry them; a brit push keeps the fast-forward check under an explicit lease

  Verify: the design's signed-record vectors (a tampered body and an unknown non-`ext` field are
  refused, an unknown epoch is held), and a Claude-family adversarial review before it lands.

- **E** — the tier blob store: a local chunked put, the tolerant reader, and a `serve-blob` mount with scope enforcement

- **F3-probe** — one landing is attempted with the forge unreachable from this device, and stops at the first step that needs the forge

  Verify: a journal entry carrying the log line of the first forge-dependent step, or a landing
  recorded between the two workspaces while the forge was away.

- **F3** — a landing holds dev-integration only for the compare-and-set window, and the forge is a fast-forward-only mirror (S1b with D3)

  Verify: a landing with the forge unreachable; the partition interleaving of design §8; mirror
  catch-up as a fast-forward; hold p90 under 120 s over ten landings.

- **F4-probe** — one landing where another seat or another device pays one long gate with no new wire kind, and the lander reuses its verdict

  Verify: a landing log that shows two gates overlapping on one device, with ram-guard and io-guard
  under their soft lines, and its total against the serial figure; then a landing log that prints
  `independence: sibling` for a gate another device ran for that landing's commit. Either way the
  journal carries the seconds saved or the first blocker, and the blocker is appended here as a
  station.

- **F4-ask** — the ask to carry a gate is a record both devices read, raised before the gates, with a bound

  Verify: one landing where the hand-over push posts the misses, a second device's log shows it took
  one from `epr peer intents` with no note sent, and the lander's log shows the reuse line for it.

- **F3-transport** — a landing's compare-and-set goes to a peer-held ref (the signed dev head), not the forge

  Verify: rung 1 of F3-probe lands, or names the next step.

- **F3-submodules** — a fresh worktree checks out submodules from objects this device or a sibling holds

  Verify: `submodule update --init` in a new worktree with GitHub unreachable succeeds from a pinned local object source.

- **F4-ask-unattended** — a device takes a posted miss with no session being told

  Verify: a miss posted by a hand-over is taken, gated and answered by the second device with no note sent to it and no session cued, and the lander's log shows the reuse line.
