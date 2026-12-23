---
id: "backlog-fleet-standing-celldisabled-one-third-party-cell"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Fleet cells answer CellDisabled for hours after every conductor restart (first recovery ~108 min) and eve's own lamad cell has been disabled since 2026-09-18 — reads serve, writes 503, and this IS what fails app delivery"
slug: "fleet-standing-celldisabled-one-third-party-cell"
written: "2026-09-21"
author: "serving-edge failover-balance-stream campaign, 2026-09-21 pre-push fleet read"
status: "open"
priority: "high"
jobs: [elohim-edge]
tags: [fleet, conductor, cell-disabled, projection-reconcile, feedback-projector, alpha]
---

**DELTA 2026-12-23 (NextGen CI/CD epic): the window is shorter on fork pin `993cf597a`, and the roll still does not see
it. Status stays open.**

*What happened.* Edge 2016 (dev `e4bcbc19d`) restarted all seven alpha conductors, one peer at a time, about 12:30Z to
13:08Z, and ended with 7/7 rollout testcases passed. `/p2p/status` on doorway-alpha read caught up, and alpha was called
healthy at 13:16Z. In that same quarter of an hour genesis 1848 got `CellDisabled` from the conductors of adam, eve and
gertrude (susan's error came from a remote `get_links` and names adam's agent key, not susan's own), and edge 2017 read
`cell-disabled` for the landing page's head record through both doorways. A second roll had already been started on the
word "healthy"; its author stopped the push before it left.

*Recovery.* Nobody intervened. By the peers' reading of `elohim_conductor_cell_running`, six of seven were back by about
13:36Z, the ones on node shem after 32 to 36 minutes, and adam still read 0 since 13:04Z. `elohim.host` last answered
`CellDisabled` for that head record at 13:37Z and answered 200 seven times in a row from then to 13:39Z. So minutes, not
the 56 min to 6 h that the rollout evidence still prints as its baseline (read at pin `25dd2d0be`). The metric readings
are the peers' reports; the two doorway readings were made from the ThinkPad.

*What is missing.*
1. The per-peer roll gate (`scripts/ci/peer-roll-gate.sh`) releases on projection sweeps and throttling, so the roll
   moves to the next peer while the last one's cells are still disabled. Several peers were down together that way.
2. `/p2p/status` says nothing about cells, so "caught up" is not "healthy". The reading that is:
   `min(elohim_conductor_cell_running)` is 1 on every peer.
3. The evidence step `scripts/ci/measure-conductor-roll.sh` ran at the end of the roll, before the cells were back, and
   measured 0 of 7: six "incomplete storage capture", one with no "RUNNING again" line yet.

*Next step.* Make a peer's `min(elohim_conductor_cell_running) == 1` a leg of its roll gate, or, while the wait is this
long, a check at the end of the roll that names the peers still at 0. A gate leg makes a roll longer by up to that wait
for each peer, against today's 900 s ceiling and shared budget, so its bound has to be chosen from measured recoveries.

---

**DELTA 2026-09-22 (ci-wallclock lane): root cause of the hours-long post-restart window found; fix written and
unit-tested in the fork, NOT deployed. Status stays open until a conductor image carrying it rolls and the per-pod
recovery times are re-read.**

*Chain:* `Conductor::initialize_conductor` → per enabled app, `create_cells_and_startup`
(`crates/holochain/src/conductor/conductor.rs:1923`) awaits every cell's network `join` (`:1959`) and only then
adds the cells to `running_cells` → the first join of a DNA creates the kitsune2 space
(`crates/holochain_p2p/src/spawn/actor.rs:1699`) → `K2Gossip::create` (kitsune2_gossip 0.5.0 `gossip.rs:145`)
awaits `Dht::try_from_store` (kitsune2_dht 0.5.0-dev.6 `dht.rs:537`) → 512 sectors × `TimePartition::try_from_store`
(`hash.rs:107`, `time.rs:156`): per sector two `earliest_timestamp_in_arc` reads plus one
`retrieve_op_hashes_in_time_slice` per partial slice (~16; partial slices are never persisted, so every restart
recomputes all of them). About 9–10k SQL reads per DNA before any cell of the first app runs.

*Why each read is a full scan:* the 0.7 `holochain_data` DHT schema
(`migrations/dht/20260422120000_initial_schema.up.sql`) has **no secondary index at all**. 0.6's `DhtOp` had
`storage_center_loc` and `authored_timestamp` indexes. The arc filter in `dht/inner/sync_queries.rs`
(`:97-101`, `:180-184`, `:848-852` at pin `25dd2d0be`) is
`(?s<=?e AND loc>=?s AND loc<=?e) OR (?s>?e AND (loc<=?e OR loc>=?s))`, and its guard is only known at bind time.
So SQLite cannot use a loc index even if one exists. Measured with the exact pinned SQL: `SCAN ChainOp` with and
without an index. Cost is (reads × ChainOp rows), which is why it grows with each peer's store and runs from 56 min
(matthew) to 6 h (eve). The same reads back the 15-minute DHT update task and gossip ring diffs. That is a likely
(unmeasured) contributor to the week-long full-arc CPU peg in
`fleet-full-arc-conductor-saturation-and-coordinated-warmup-2026-09-11.md`.

*Fix, on local fork branch `perf/k2-dht-model-sargable-arc` (commit `e0bfc6c7a`, local only — not pushed, gitlink not moved; off pin `25dd2d0be`; `holochain_data`
only):* (1) Rust picks the arc shape: a plain range for non-wrapping arcs (every sector, and FULL), and the
two-sided OR for wrapping arcs. The rows selected are the same. (2) A covering index
`elohim_ChainOp_loc_sync_idx` and `elohim_WarrantOp_loc_idx`, created with `CREATE INDEX IF NOT EXISTS` at open.
This is deliberately not a sqlx migration: an unknown applied migration makes an older binary refuse the DB
(`VersionMissing`), and that would make a rollback an outage. Tests: 3 new unit tests (the plan uses the index and
never `SCAN ChainOp`; the rows match across non-wrap, wrap, FULL and empty arcs; the index is idempotent and absent
from `_sqlx_migrations`). `cargo test -p holochain_data` 146+8 pass, clippy `-D warnings` and fmt clean.
`holochain_p2p --test integration op_store` 10/10 pass.

*Measured (synthetic store, Python sqlite 3.46, exact pinned vs patched SQL, the startup read pattern for 512
sectors):* 300k ops 501 s → 23.5 s. 1.2M ops ~2632 s → 131 s (index build 3 s, one time). That is about 20×.
Fleet disks and encryption were not reproduced. On the fleet's per-peer scale that projects to roughly 3–20 min, not
56 min–6 h. The patched SQL still makes one `Action` primary-key probe per sector row per read.

*Next step:* bump the fork with this branch → `[build:conductor]` → pin move → one staggered roll, recording
`conductor app is RUNNING again` minus restart per pod. The structural follow-ups are separate, and each is a kitsune2
or holochain design change, not a patch. (a) Do not hold `running_cells` hostage to `join`: let cells run while
the space's DHT model builds in the background (gossip refuses rounds until it is ready). (b) Cut the ~16 partial
reads per sector to one. This needs the OpStore contract to return per-op timestamps, or `ChainOp` to carry the
authored timestamp so a `(loc, ts)` index serves the slice directly. That is a schema move, so it needs a rollback
story. Both belong to rung 3 (conductor-roll cost) of `upgrade-propagation-p2p-design-arc.md`.

---

**CORRECTED 2026-09-21 evening, after the first roll this item's own batch went through (edge #1472). Three
claims below were wrong; they are left in place and corrected here, because the wrong version already steered a
decision.**

- *"A third-party cell."* `uhCAkhsVVjkuw1D8…` is **eve's own agent** (`genesis bootstrap identity heal …
  human-eve-firstwoman`), and it appears on no storage pod but eve's. The four pods' sweeps were retrying against
  eve's cell, which makes it third-party to *them* — but the standing fact is "eve's own lamad cell has been
  disabled since 2026-09-18", not an unknown agent's.
- *"A holder's own cell heals 0–4 minutes after `Conductor ready.`"* That was one roll's reading of one role. Per
  role and per pod the window is far longer and it is NOT new: the `infrastructure` role answers own-agent
  `CellDisabled` at exactly the heartbeat rate (1/min, `record_peer_status`) in multi-hour episodes on every storage
  pod on 09-18, 09-19, 09-20 (susan: 8.5 h continuous on the OLD code) and 09-21 before the roll. After edge
  #1472 every pod entered it within minutes of its OWN conductor restart (sequential, 16:21Z→17:24Z); the first
  recovery in the fleet was susan/infrastructure at 18:09:47Z, **~108 minutes** after her conductor restarted.
  Conductor logs show no `enable_app`/`disable_app`/`update_coordinators`/reinstall on either roll, and the batch
  changed nothing under `elohim/holochain` — the condition pre-dates it and was invisible because the old error
  classifier counted a disabled cell as proof the path was live (82d06d902).
- *"Serving is unaffected, so medium."* Reads are unaffected (the public landing and `/lamad/` were 200 on every
  2-minute sample through the whole roll). WRITES are not: every write on a role in this state answers
  `503 {"error": …CellDisabled…, "cause": "conductor-app-disabled"}`, which is what has failed every app delivery
  since #1707. Priority raised to high.

**SETTLED 2026-09-22 02:50Z (conductor logs + the fork's source).** Two mechanisms, both now named.
(1) *Startup is the window, and it is hours.* A cell is absent from the conductor's in-memory `running_cells` until
startup finishes `create_cells_and_startup` for its app, and startup blocks inside the kitsune space join on
`Dht::try_from_store` — a sequential walk of 512 sectors over the peer's persistent op store. On 2026-09-21 each
conductor logged its `DHT model initialised in …` lines and `Conductor startup: apps enabled.` 0–20 s after the
slowest one: matthew 56 min, susan 1 h 47, james 1 h 34, jessica 2 h 09, adam 3 h 29, gertrude 5 h 51, eve 6 h 09
after its restart. Interfaces open first, so every call in between answers `CellDisabled`; `enable_app` on an
already-Enabled app short-circuits without touching cells (conductor.rs ~2043), so storage's enable ladder cannot
shorten it. The window scales with stored history, which is why the household (fresh cast) sees ~11 min.
(2) *Stranded after startup — cause still open.* gertrude, eve and adam (infrastructure) and james (lamad) kept
answering `CellDisabled` for hours AFTER their conductor's `apps enabled`, with zero disable/teardown lines in any
conductor log (`DISABLING the following apps` / `Cell cleaned up and removed`: 0 on all 7). A conductor restart is
therefore NOT a reliable cure for this class. The decisive reading is the conductor's own running-cell map
(`ListCellIds` / `DumpConductorState`) against the failing `(DNA, agent)` — an admin-interface read storage can
make and the fleet's `/db/p2p/conductor-diagnostics` (503, PROBE-BROKEN) should carry.
Also found: a second, coordinated restart of the three conductors on node `ethosengine` (jessica, james, matthew)
at ~19:53Z — a node event, not a deploy; james's lamad cell went down with it and never came back. And the
`AddrInUse` crash-loop on every restart is the app-interface port 4445 still held by the predecessor while storage
attaches too early.
**Cure order (Astra, source-verified):** storage observes actual cell membership via `ListCellIds` and stops
spending `enable_app` on Enabled apps (household-verifiable) → a scoped disable→enable only for a confirmed
stranded app → the conductor's `enable_app` reconciles missing cells → startup/attachment ordering. Restarting
the conductor retries construction and clears a stuck attempt, but repeats the hours-long load.

**What would settle it.** Whether the cells converge by themselves in restart order (jessica, james, gertrude, eve,
adam, matthew after susan) or need a second conductor restart — read
`{namespace="elohim-alpha"} |= "conductor app is RUNNING again"` and `elohim_conductor_app_enabled` per pod/role.
If they converge: the cost driver to chase is the conductor's cold start (each conductor crash-loops once on
`AddrInUse`, then rebuilds the `CompiledWasm` cache) and the 10-minute sequential spacing of the conductor roll.
If they do not: `enable_app` is accepted and ineffective from storage (ladder at attempt 6+, "waiting on the
conductor"), so the only lever is operator-owned — restart the conductor pods, not storage.

**Also found:** `not_running_secs: 98` on susan's recovery line understates a ~108-minute episode — the episode
clock resets on repeated observations, so the field misleads exactly the triage it exists for.

---

**The fact (as first written, 2026-09-21 morning).** Two different things on the alpha fleet answer `CellDisabled`, and a raw grep conflates them.

1. *A holder's OWN cell during its own restart.* Bounded and self-healing: over three restarts in 72 h, matthew's
   and adam's own-cell `CellDisabled` lines stop within 0–4 minutes of that conductor's `Conductor ready.` line
   (matthew ready 2026-09-20T12:49:32Z, adam 13:11:40Z; one later matthew reconnect took ~35 min), and neither has
   logged one in 13–19 h since. This is the class that failed app builds #1709, #1712 and #1714 — they start
   seconds after an edge roll and author through that window. Cured on the CI side by the readiness wait in
   `scripts/ci/stage-spa-blob.sh`; not this item.
2. *One third-party cell, standing.* `CellDisabled(CellId(DnaHash(uhC0kZezl4k2nZa5ZyU5O5H-5vH5LYpvwkSwkVx4G1wS_sHB4GTOt),
   AgentPubKey(uhCAkhsVVjkuw1D8zGPU0uRV3zuPIR-HIUX5J2CubFyAQikOt--Ks)))` — the lamad DNA, an agent that is neither
   matthew (`uhCAkJH75…`) nor adam (`uhCAkCUzKl3…`). Present across the whole 72 h scan, identical before and after
   every pod restart, from at least 2026-09-18T13:57Z through 2026-09-21T07:54Z. **This item.**

**Evidence.** Loki, namespace `elohim-alpha`, 2026-09-21T07:54Z, last 60 min: `elohim-eve-alpha-0` 133 lines
(`feedback_projector`: "discovery enumeration failed — the member yields its turn and is retried"),
`elohim-gertrude-alpha-0` 60 lines (~1/min, heartbeat cadence), `elohim-doorway-alpha-…` 89 and
`elohim-doorway-alpha-b-…` 99 lines; zero on matthew and adam over 6 h (772 453 lines scanned). On the storage
side the caller is `elohim_storage::p2p::projection_reconcile` ("conductor get failed; retry next sweep") while
reconciling `provide-<matthew|adam>-content:commons` commitments — the sweeps depend on the disabled cell, they are
not the disabled cell. Fleet serving is unaffected: both doorways' `/health/serving` are 200 with
`storageServing: serving`, and matthew and adam publish ops normally (23 637/23 637 and 46 625/46 625 at 07:51Z).

**Why it matters.** It is the "fleet CellDisabled since 2026-09-18" that earlier notes recorded as one standing
red, and reading it that way sent the app-delivery diagnosis the wrong way for three days (be16ffbc1 declared
every CellDisabled structural). It also costs four pods a failed conductor round-trip per sweep, forever, and it
will keep every CellDisabled alert ambiguous until it is named.

**Not determined.** Whose cell it is and on which conductor it is installed (Loki cannot say; the conductor's
admin app listing can), and whether its app is genuinely disabled with a reason or is a hosted cell whose
conductor never finished initialising it. Storage's per-role health probe (e7858cc02) observes a holder's own
roles, not a third party's cell, so it will not surface this one.

**Smallest next step.** Read the owning conductor's app listing for that agent key (operator-owned: admin
interface, not kubectl from the dev environment) — `disabled` with a reason names the cure; `enabled` with a dead
cell is a conductor defect worth a specimen. Independently, `projection_reconcile` and `feedback_projector` should
stop paying a conductor round-trip per sweep for a dependency that has answered the same way for days: back off
per cell, and count it in a metric so the standing case is visible without a log grep.

**Links.** `scripts/ci/stage-spa-blob.sh` (the bounded class's CI cure). `elohim/elohim-storage/src/p2p/projection_reconcile.rs`
and the feedback projector (the retrying callers). Evidence run: `genesis/a2o/reports/recovery/serving-edge-20260921/`.
Sibling: `doorway-registry-ttl-unenforced-no-heartbeat.md`.

**2026-09-23 — mechanism (1) has a fix on a buildable branch; the fleet has not run it.** The fork's
`perf/k2-dht-model-sargable-arc` (`e0bfc6c7a`: ArcBounds chooses a sargable predicate shape in
Rust, covering `elohim_ChainOp_loc_sync_idx` / `elohim_WarrantOp_loc_idx` created `IF NOT EXISTS`
after migrations so an older binary still opens the store) is now `8ccffdedb` on
`int/2026-09-23-diagnostics-throttle-perf`, with the cap-grant fix and the private diagnostics.
Its three tests pass in the fork (`sector_arc_reads_use_loc_index_not_chain_op_scan`,
`arc_shapes_select_the_same_rows`, `sync_indexes_are_created_idempotently_outside_migrations`).
Household (36 GB Dowell fixture, three conductors, `hc-fork-61565f320d0e`): processes started
18:43:57Z; storage first read every role's cell ABSENT at 18:44:25Z; matthew's first successful
zome call landed at about 18:46:24Z (its `/health` at 18:48:30Z showed `lastZomeCallAgeSecs` 126
on node_registry) and all fifteen role cells on the three peers were serving by 18:49Z — a
window of roughly two and a half minutes on this store. No same-store baseline with the old
binary exists (the household's conductors log at `warn`, so the `DHT model initialised in` line is
not captured here), so this is "boots and serves", not a controlled before/after; the fleet's
per-pod `DHT model initialised in` lines (Loki, `container="elohim-conductor"`) are the measurement
that closes this row once a conductor image carrying `61565f320` rolls. Today's fleet reading for
scale: gertrude 24 176 s, eve 15 138 s, susan 10 078 s, each a single space join.
Mechanism (2), stranded after startup, is untouched by this.

**DELTA 2026-12-23: the fleet measurement after the index fix.** Edge #2016 rolled all seven conductors with
the pinned fork (gitlink `993cf597a`). The slowest `DHT model initialised in` line per pod, all three on node
shem: gertrude 2 094 s (24 176 s before the fix), eve 1 907 s (15 138 s before), adam 2 148 s. In each of the
three, the other four spaces took 4 to 21 s, so one space still holds the cells back for about 35 min. Susan,
on the same node, took 4 s (10 078 s before). Matthew, jessica and james were back in 12 to 15 min by
`elohim_conductor_cell_running`; their log lines were not read. Over the six days before, adam, eve and
gertrude were out 20 to 35 min after each roll and always returned unaided. A build ran on shem for part of
this window, so its times may be somewhat long. Two consequences, both open:
- *A roll is not over when its pods are up.* Genesis #1848 seeded at 13:15 to 13:20Z, inside the window, and
  reported adam, eve, gertrude and susan as failed. "Alpha is healthy" now means
  `min(elohim_conductor_cell_running{container="elohim-node"}) == 1` on all seven peers for five minutes, with
  `/p2p/status` caught up. Nothing in the pipeline waits for that yet.
- *A remote peer's error is logged as a local one.* Susan's own cells ran throughout. Her `get_links` asked
  adam over the network, and his `CellDisabled` (his agent key is in the text) came back inside her error;
  her storage then logged `conductor app is NOT RUNNING` for her own role. `is_cell_disabled` in
  `conductor_bridge_health.rs` takes the words without comparing the named agent with its own cell.
