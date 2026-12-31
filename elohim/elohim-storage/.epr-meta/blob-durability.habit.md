---
epr-habit-version: 1
id: blob-durability
invariant: >
  Blob bytes survive peer loss and churn: custody commitments honored,
  RS-quilt placement household-diverse, salvage re-places without data loss.
status: green
active: false
checks:
  - "a2o @concern:blob-durability — 9 scenarios across genesis/a2o/features/resilience/ (governed-distribution, salvage-placement, chaos-peer-churn, grandma-photos-survive-node-loss, app-blob-heal-on-read, observable-distribution, resilience-dimensions, household-diversity-dataplane)"
refs:
  - "genesis/data/timeline/backlog/dataplane-peer-fallback-and-blob-replication.md"
  - "memory: project_dataplane_next_lens_diversity_placement (1a+1b landed; prod join dormant)"
retire-when: >
  never: custody of bytes a household entrusted to peers is a floor. The failure mode is
  silent and irreversible — nobody reports the blob they can no longer fetch — which is
  exactly the class that must not depend on someone remembering to look.
---
DELTA 2026-12-26 (status unchanged). The native three-device regression in
`elohim/eprfs/eprfs-peer/tests/support/custody.rs` restored the exact output after the first
holder shut down. An install alone indexed no custody. A separate custody act preserved the
derivation and the second device recorded the bytes it served. One fixture roster, loopback
transport and in-memory flow records exercise the byte path. The test measures no independent
human, household or public settlement. See Steward-account in the artifact custody and reciprocal compute plan.

DELTA 2026-11-08 (GREEN preserved; artifact-store sprint 2, closure L3 landed on dev 1b76c2327): the storage hardening residual (H passes 1–5: ingress author binding, BlobStore crash, race and ENOSPC tests, custody follow-ups) plus E2 and P/R1.4 were accepted on the shem household on storage and doorway built from 86e1395e0. The household was resumed, not reset, with conductor hc-fork-993cf597a19b. chaos-peer-churn passed 3/3 scenarios, 34/34 steps (sprint-report-household-20261108T181831Z-86e1395e). The `@concern:blob-durability` tag lane had 8 passed, 0 failed, 3 pending and 3 skipped (…182219Z-86e1395e). The 3 pending need stewards in 3 distinct households; that is a fixture shape (`MESH_HOSTED_CAST=all`), not code. epr-app-deliverability, the pre-push serving receipt, passed 7/7 scenarios and 135/135 steps. Pre-push: the elohim-storage gate re-ran green (25 min) and the eprfs gate re-ran green (18 min). Edge #1840 and #1841 rolled SUCCESS from orchestrator #2260. One named red, not a durability verdict: a first chaos attempt failed its After hook ("jessica sees 1 neighbours") because the hook's 120 s restore window is shorter than the ~5 min mDNS re-query, and the rerun was green. That is filed as `genesis/data/timeline/backlog/household-chaos-restore-window-shorter-than-mdns-requery.md`. Debt handed back: 3 new `blob_hash` identifiers in `src/reconcile/custody.rs` are to be renamed `blob_cid` (the address-profile-lint ratchet baseline was raised to record them). Fleet clause measured on the deployed build: edge #1840 deferred Dataplane Validation to its sibling run. Edge #1841's validation stage passed fleet-quiesce, sustained 362 s from 21:12Z (A and B caughtUp, A actionable=0, unmeasured=0, both doorways answering 200), and read `[OK] blob-durability: passed=1 failed=0 pending=13`. Green on both planes.

DELTA 2026-10-18 (flip red→green on household evidence; ruling recorded): the three chaos-peer-churn scenarios whose custody guard refused on 2026-10-17 pass on this household — `features/resilience/chaos-peer-churn.feature` 3/3, 34/34 (sprint-report-household-20261018T154019Z-58ef1c20) and the habit's own `@concern:blob-durability` tag lane 14 scenarios: 10 passed, 1 pending, 3 skipped, 0 failed (…154413Z-e42c7f45; the pending and skipped set is the one the lane carried before the 10-17 flip, when the habit was green). The custody substrate is present: `genesis/local-dev/household-dowell/drill-custody-pairs.json` holds 9 pairs (matthew, jessica, james × manifesto, chaos-ladder, heal-target blobs) and jessica's `/api/v1/commitments?action=custody-blob&limit=5000` lists active rows for all three blobs × three providers. The 10-17 red was that household's state, and its most likely cause is now impossible to miss: the prologue's `seed-drill-custody` leg skipped with exit 0 when `seed-drill-fixtures` wrote no pairs; e42c7f453 makes it print `REFUSED seed-drill-custody:` with the pairs path, the fixtures leg's exit code and the consequence, and return nonzero. Side finding for the clients of that route: `/api/v1/commitments` without `limit` returns only the newest 100 rows (the a2o steps pass `limit=500`). Fleet half still unmeasured (the 2026-09-11 Dataplane Validation red stands on its own evidence); green holds on the household's Act I checks.

DELTA 2026-10-17 (flip green→red): no custody-blob commitment names a second provider for the protected household fixtures, so the habit's protection scenarios cannot start.

Two household lanes today on merged source (dev 1a87ed72c + the marathon's commits, storage and doorway rebuilt from a8d3e71a3, conductors hc-fork-96bcd2bee215-proof):
- Tag lane `@concern:blob-durability and not @wip and not @browser-only and not @requires:shem`, run `sprint-report-household-20261017T081515Z-7a4ae280`: 14 scenarios — 7 passed, 3 failed, 1 pending, 3 skipped (114 steps: 72 passed, 3 failed, 1 pending, 38 skipped). The three failures are every non-browser chaos-peer-churn scenario (flapping peer; cascading loss; simultaneous two-peer loss), each stopping in the Given custody guard before any peer is killed: `no custody-blob commitment names jessica (…) as provider for sha256-… — providers on record: matthew only` and, for the chaos-ladder blob, `providers on record: none` while the footprint reports commitmentBacked>0. app-blob-heal-on-read 3/3 passed; grandma-photos 4 passed, `A holder lapses but coverage survives` PENDING (undefined step, steps/resilience.steps.ts:537), the album scenario skipped (only 1 attributed household committed); observable-distribution ×2 held on substrate.
- Rerun `features/resilience/chaos-peer-churn.feature` ten minutes after the last conductor restart (outside the churn window), run `sprint-report-household-20261017T082200Z-7a4ae280`: 3 scenarios, 3 failed, same custody-guard assertions. The deciding fact: on the household no custody-blob commitment names a second provider for the fixtures these scenarios protect, so the habit's own protection scenarios cannot even start — the "five holders" claim this habit declares is contradicted, not merely unobservable, on the one substrate that can run it.
- Declaration drift to note in the DELTA (do not rewrite the checks line): the check names "9 scenarios across 8 files"; six of those files are wholly @wip (governed-distribution, salvage-placement, resilience-dimensions, household-diversity-dataplane, sdk-write-retention, peer-byteplane-reconstruction — the last two carry the concern tag but are unlisted), so the runnable set today is 14 scenarios in 4 files.

DELTA 2026-10-05 (status unchanged; a gap in what this habit can observe, not a measurement of it): the five-holder claim is unobservable on the fleet and unknown to the nodes themselves. Offline read of the stopped household's matthew database: 3,549 of 3,574 shards list one known holder (matthew), though jessica holds the same 31.8 MB. Seven fleet peers hold 0.27–1.25 GB of storage and 6.0–6.6 GB of conductor volume each against a ~0.3 GB floor (`genesis/docs/content/elohim-protocol/architecture/2026-10-05-storage-physics-benchmark.md`). Added, gate green, not yet on the fleet: `elohim_node_store_bytes` / `elohim_node_store_files` (persisted bytes by file class, apparent and allocated, conductor and storage) and `elohim_shard_known_holders` (shards by known holder count). Owed: the fleet read of all three; a story asserting the declared defaults.

DELTA 2026-09-09 (SDK retention prerequisite): `just gate elohim-sdk` EXIT=0 across eight feature selections and clippy; seven identical regressions failed against the frozen pre-repair source and pass against the repair. Native sprint gap 1 fulfilled and independently approved; `genesis/a2o/reports/network-sprint-20260909/task-sdk-report.md` bounds proof to in-process HTTP-client retention. Ambiguous create reconciliation, actual remote custody and cold RS source-loss proof remain open; no habit status flip.

DELTA 2026-09-09: `peer-byteplane-reconstruction.feature` adds the cold 68 MiB RS4+3 source-loss obligation; owned run `20260909-byteplane-source-loss-v9` returned EXIT=1 before ingest/fault (0 eligible remote custody peers despite 2 connections; tagged cleanup passed), and `just gate genesis-a2o gherkin-prepush-lint` returned EXIT=0. Remote custody convergence is plan gap 6; archive/interactive scheduling and network QoS remain open gaps 4–5. Existing measured green scope is unchanged; no new live reconstruction or household-diversity claim.

DELTA 2026-09-09 (bounded native transfer station verified): `just gate elohim-storage` EXIT=0 (3668 unit tests plus integrations) and `just test-iroh` EXIT=0 (3821 library tests plus Iroh integrations) prove actual 17 MiB shards from 68 MiB RS4+3 artifacts across real libp2p and Iroh transports, with bounded frames and unchanged small-wire encoding; independent native gap-1 review APPROVED. Evidence: `genesis/a2o/reports/byteplane-20260909/task-shard-frame-report.md`. This does not certify global memory admission, arbitrary-size streaming, live source-loss reconstruction, or WAN failover.

DELTA 2026-09-05: `nachalah-allotment.feature` declares device-loss and household-loss reconstruction and the seven-diverse-hub gold floor as @wip acceptance obligations; ark identity tests provide no new reconstruction or physical-diversity evidence, so the existing measured green scope is unchanged.

DELTA 2026-09-01 (GREEN preserved; sequential-chunk restart receipt):
`@chunked-restart` PUT a deterministic 17 MiB artifact to matthew, restarted
the actual storage process, then proved the composite GET byte-identical —
1 scenario / 7 steps green in 3m06s. This closes the stale >16 MiB local
restart backlog with process-boundary evidence, not a warm in-memory read.
DELTA 2026-08-23c (swarm rows landed by Codex, 4009362f0: parity-aware
completion, bounded snapshot+delta inventory, data-shard-first placement;
re-verified live on the mesh in DUAL transport on a p2p-iroh build:
app-blob-heal-on-read 2/2, doorway-failover 10/10). The curve number
itself (roadmap S3: 1/2/3 holders, wall-clock falls) is still unmeasured —
the spec's new scenarios land born-red and will red this habit until they
pass. Mesh left running in dual.
DELTA 2026-08-23b (observed RED is real, status stays green pending the
fleet lane): ANY blob over RS_THRESHOLD (64 MiB) panicked `PUT /blob` on
every storage peer (http.rs:2617 — the rs-4-7 manifest was hand-sliced as
raw chunks; index 4 starts past the body), so the RS band had never worked
through ingest and every >64 MiB artifact was silently undurable (client
saw a dropped connection after 100 Continue; blob 404 everywhere). Found
when the landing SSR bundle (71,763,974 B) crossed the line. CURED
8854f6de5: shards from ShardEncoder::create_shards; hash/count mismatch is
a hard 500 with nothing stored; reassembly reconstructs through parity
(serves with up to 3 of 7 shards missing); blob_available_locally agrees.
4 red-first integration tests (tests/rs_blob_erasure_coded_put.rs) +
sharding unit test; gate green. Live: 201 on matthew/jessica/james,
byte-identical GET. New story "An artifact over the erasure-coding
threshold is accepted whole and served whole" (app-blob-heal-on-read.feature,
@requires:owned-substrate) — household lane 20260823T150653Z: PASS.
Seams named: ShardAssignment carries no data-vs-parity marker (placement
cannot keep the 4 data shards diverse on purpose); RS ingest peaks ~4x the
body in memory on an unbounded HTTP route. Remaining reds in this concern:
chaos-peer-churn 3 (custody precondition; backlog
seed-custody-coverage-for-drill-content, Codex-claimable).
DELTA 2026-08-23a (AGENT SPRINT on the 37 failed + 35 pending, household lane,
closing run 20260823T000551Z-32aff87a): 186 passed / 25 failed / 4 pending /
29 skipped in 30m06s (this morning 164 / 42 / 35 / 23); saga 22/22 in 46 s
(run 20260823T000501Z). Three agents, disjoint write-sets, one flock for the
mesh. Doorway (10/14 green, gate green): the 91 s pre-listen SSR boot stall
(render/registry.rs from_env materialised bundles before the listener bound;
now budgeted, boot ~4 s) was the one cause behind 5 reds; --conductor-url
fallback derived admin=4443 so the projection subscriber never connected on
the mesh (fixed by port range); connected/connected_workers coherence;
backoff-ladder attribution; x-ssr-skipped was the a2o measuring the response
cache, not the render queue. Storage (gate green): X-Content-Address always
CIDv1; delivery rows carry declared caps; failed ping closes the libp2p link;
web2 re-seed poison (fabricated blobHash, never restored) and 1200-way fan-out
fixed in steps. Pending: 6 → green, 19 → honest @browser/@requires/@wip holds,
5 named with the lane gap. Two defects the sprint itself surfaced and cured:
(1) the mesh lock fd leaked into re-exec'd storage peers (40 min deadlock;
closerange before exec); (2) 'install in declared order' plus a late-
registering primary (its circuit open mid-drill) made doorway A serve
JESSICA's projection as alpha-A — three saga chapters red on the 23:27 run —
cured by declared steward-peer priority in RouteRegistry (unit-tested). Still
red, classified: identity join 6 (chaos-peer-churn 3, household-formation 2,
identity-coherence 1 — design pass); self-healing-flow-control 5 (2 structural
warm-up arithmetic, 2 blocked on storage queue-not-shed at http.rs:1243, 1
half-open new); conductor-spin 3; delivery-diagnostics 3 (ready_content needs
gossip; fixture count); epr-cross-peer 2 (sync plane wins the race, p2p arm
unreachable); cross-doorway-content 2 + peer-mesh 1 (alpha degraded/caughtUp
false mid-lane — transient under load); content-sync 30 s under load; web2
cache 8/40; conductor-visibility (agents registered only at boot discovery).
Named RED with lines, refused as suggested: doorway blob forward has no pool
failover (storage_proxy.rs:743/971) — the single-target gospel forbids
per-request iteration; the cure is selection-time (skip an Open/Offline peer
when choosing the ONE target) and is a design decision for this habit.
DELTA 2026-08-22d (SPRINT: saga performance + reliability + code quality,
household lane, closing run 20260822T201747Z-3bd326d6): 170 passed / 37 failed /
35 pending / 22 skipped in 20m58s, from 164 / 42 / 35 / 23. Saga 22/22 in 2m16s
(was 4.8 min): chapter 11's exhaustion wait 290 s → 50 s via a declared
ACQUISITION_RECONCILE_SECS knob (prod default unchanged at 60; mesh profile 10).
The dead-peer cascade (~21 reds) is cured at its root and PROVEN: the drill's
fs.copyFile on procfs wrote a 0-byte environ and storage-restart exited 0 on it;
now the capture reads to EOF with the exe recorded beside it, the script restores
a dead peer from that record and returns 1 if any target does not answer by port
(capture+SIGKILL jessica → storage-restart jessica → back with key, cadence and
fixture pid). Zero stale-pid/ECONNREFUSED-by-dead-peer reds remain; all five
services alive at the end of the lane. Chaos drills now red HONESTLY at their
custody precondition: manifesto commitmentBacked 1 / heldBy [] and chaos-ladder's
fossil matthew key are the substrate identity join (membership truth dead —
identity-coherence design pass, held), not the drill; the drills match a provider
by libp2p peerId OR agent key now (reconcile/custody.rs contract). Remaining 37 =
self-healing-flow-control 10 (doorway re-exec >90 s to healthy + 4 ECONNREFUSED
behind it, breaker/half-open, warm-up evidence), peer-conductor-resilience 4,
doorway-pool-degrade 3 (fixture expects 0 rows, mesh has 3), conductor-spin 3
(1 missing dependency on an undisturbed mesh; james authoring failed), identity
join 5 (household-formation 2, identity-coherence 1, chaos 3 precondition),
peer-recovery 2 (needs a wiped projection), peer-loss-failover 2, delivery-diag 2,
web2-absorption 2, content-sync 30 s under load, content-addressing header,
acquisition-pins socket close. Next: the doorway re-exec path in
self-healing-flow-control (one cause, 5 reds), then the identity join.
DELTA 2026-08-22c (CLOSING MEASUREMENT, household lane, run
20260822T183819Z-123cea49 on the committed tree): 164 passed / 42 failed / 35
pending / 23 skipped, against the morning's 159 / 18 / 35 / 52. Read the 42 in
two halves. 17 are the morning's reds still standing (one healed: the wedged
request path); every one is classified in the deltas above. 25 are NEW and every
one of them is a previously-HELD destructive scenario that the unified gate now
lets RUN — self-healing-flow-control (10: doorway re-exec with paused peers,
breaker/half-open, warm-up budgets), peer-conductor-connection-resilience (4),
peer-loss-failover (2), and 7 ECONNREFUSED where a drill killed jessica and its
own restore never brought her back. That is the lane's destructive backlog
MEASURED for the first time instead of silently skipped — the denominator moved,
not the invariant. Two cascades the first whole run exposed are cured in
hc-mesh.sh (123cea498): the re-exec'd doorway's cold membrane banning the
lane's own loopback client (403 x-membrane:deny), and fixture pids going stale
after storage-restart (kill ESRCH). First move next sprint: the drills'
peer-restore path (a killed peer must come back by the drill's own hand, by
port, never by a remembered pid), then self-healing-flow-control's ten. The
habit-bound concerns on this run: doorway-failover 9/0, operator-runtime-surface
3/0, saga-11 3/0, notary-authority 4/0, federation-deploy 2/0,
reach-enforced-http 3/0; blob-durability 1/4 (chaos + heal-on-read, seed gaps
above); content-sync 3/1 (the 30s window, again under lane load — 4/4 scoped).

DELTA 2026-08-22b (household lane, runs 20260822T170136Z + 180614Z): saga chapter 11
— the one @requires:owned-substrate skip the delta below records — is now GREEN
3/3 on the household lane: a want NO peer holds (`epr:jessica-unheld-want`, the
step proves 404 on every peer before pinning) exhausts the peer-sized 3-probe
budget in three 60s reconcile cycles, retires, increments
elohim_acquisition_pin_retirements_total{reason="exhausted"}, and the queue is
caught-up again by the next cycle. It had been skipped for TWO reasons, neither
the mechanism: every destructive gate re-read A2O_ALLOW_DESTRUCTIVE on its own
(nine step files), so a lane that DECLARED owned-substrate still held every
destructive step — now ONE gate (substrate-scope.ts destructiveAllowed: the
declared cap, env var as override, never fail-open); and the scenario named the
household's own landing page, which every peer holds, so its pin could only be
satisfied, never exhausted. The same full-lane run carries 3 chaos-peer-churn
reds, classified NOT a durability regression: "flapping" + "two-peer loss" red
on `"manifesto" has no custody footprint on this mesh` — no custody-blob row
carries contentId=manifesto, /api/v1/resilience/manifesto/household reads
commitmentBacked 1 / hasHouseholds 0 — a SEED gap (hc-mesh-prologue's
seed-commitments custody leg for the commons EPR did not land); "cascading" reds
on `no custody-blob commitment names matthew (12D3KooW…) as provider` because the
step matches `provider` against the libp2p peerId while the 81 rows on matthew
carry BOTH namespaces (agent keys x49 including two fossil james keys, peerIds
x24) and reconcile/custody.rs documents EITHER-namespace matching — the step
must accept either. observed_status red stands until the seed leg lands and the
step is corrected; status green is unchanged because neither red is the
invariant failing.

2026-08-22 DELTA (local-mesh evidence; no status flip — already green): the
resiliency-saga scoped lane reached 21/22 passed + 1 @requires:owned-substrate
skip, 0 failed on the 3-peer household mesh (wave3c, commit 833ba4c58 serving) —
the T21 double-wrap cure restored CID-addressed byte replication (evolution-of-trust
bytes 200 on all three peers, zero T21 rejections, invalid_markers:0), and ch05/06/10/11
flipped green via consent-pin seeding, served-head adoption + per-peer serverBlobHash
stamp, and household-id canonicalization. Fleet confirmation rides the next edge roll.
2026-08-20 MEASURE DELTA (scope, not a status flip): the #1489 red-triage
pass retagged observable-distribution.feature. "Content-viewer resilience
tooltip is live" gained @wip — openContentViewerStub() in
steps/resilience.steps.ts returns 'pending' unconditionally, so both Then
assertions were unreachable and the scenario measured nothing. Under
scripts/ci/run-dataplane-validation.sh:135 (--tags '@dataplane and not
@wip and not @browser-only') this file now contributes 2 scenarios where
it contributed 3. The same pass moved that file's @local from feature
level onto the two ingest-then-place scenarios that actually write into
the mesh they measure, returning the rest of the file to both CI gates.
The checks clause names files, not a scenario count, so it stands
unchanged; status stays green on the 2026-07-03 evidence below. Recorded
because a habit-bound measure moved, and a measure that moves silently is
how a green stops meaning anything.
GREEN 2026-07-03 (edge #1148, dev@9ade36dee): blob-durability passed=3
failed=0 pending=7 — ZERO failures with the operator-approved
@browser-only exclusion live (c387260cb); every pending is an
honesty-gated skip (unseedable live-discovery preconditions +
seed-lever substrate timing), not a defect. The non-browser measure's
executable ceiling is 3/3 passing; the browser-mode run (Playwright
tier) is the named expansion path, not a gap in this check. Prior
decode below preserved for the arc:
MEASURED LIVE 2026-07-03 (shift blob-durability-suite-green, edge #1146,
dev@6d142be79): blob-durability passed=3 failed=5 pending=12 (of 20
scenarios in this concern) — the harness-gate/seed-lever/CI-dispatch work
below converted the prior 0/19 fiction into a real, fully-decomposed
signal. Every failure and pending is now individually accounted for:
(a) 5 failed — Playwright-device hard-fail in steps/ui/topology.steps.ts
+ one viewport-archetype step; this CI job never runs in Playwright mode.
Fix is known (tag @browser-only + extend run-dataplane-validation.sh's
--tags filter) but changes what the measure counts, so left as a
deferred operator/next-shift design call, not made unilaterally
(backlog: a2o-playwright-device-hardfail-topology.md). (b) 12 pending —
honesty-gated skips working as designed: unseedable /api/v1/peers/delivery
preconditions (live-discovery-only, provably unseedable) plus
Playwright-gated browser steps that correctly return 'pending' rather
than hard-fail. Not defects. (c) 3 passed — up from 0 (harness-gate fix)
then 1 (edge #1144, first real run) then 2 (edge #1145) then 3 (edge
#1146, after fixing a 403-vs-404 idempotency bug in the test fixture's
GET-first content-create check). Storage side proven defect-free for
every scenario that actually executes; remaining gap to target (≥5) is
structural (needs Playwright) or substrate-timing (seed-lever precondition
not met this run), not a code defect. Along the way: fixed the
E2E_STORAGE_URL harness gate, flipped ALLOW_SEED_SHARD_MANIFEST live
across matthew/jessica/james, fixed 3 real bugs in the seed-activation
step chain, and fixed a CI dispatch-correctness gap
(elohim/holochain/build-manifest.json had no source path matching
genesis/a2o/** — a2o-only pushes silently never triggered elohim-edge).
Full arc: .claude/shifts/2026-07-03T00-00-blob-durability-suite-green.journal.md
and its sprint result. Edge #1147 (2026-07-03 15:28) reproduced 3/5/12
byte-identically — deterministic; the operator-approved fix (c387260cb,
@browser-only excluded from the non-browser run) is on
feat/frontend-eyes-sprint awaiting the next dev-merge + edge run, which is
the flip-to-green measurement. Sibling reds in #1147 (peer-mesh
caughtUp=false on elohim.host) and app #1585 (Upload SPA Blob /lamad
syncing) were the 2026-07-03 shem network-degradation window — live-probed
recovered 17:0x UTC (caughtUp=true both doorways, /lamad 200)."
DELTA 2026-09-11 (green -> RED on fleet evidence, covenant rule 4): the only @concern:blob-durability scenario the edge Dataplane Validation stage measures on the alpha fleet — household-diversity-dataplane, "a standard-tier content item with 3+ distinct stewarding collectives … the response contains coverageShortfall with value 0" — is RED on two consecutive fleet measures, edge #1452 (deploy f7cfa7e6) and edge #1454 (validate-only, 617d85866): `"coverageShortfall" is ABSENT from the snapshot`, i.e. GET /api/v1/resilience/{cid}/household never computes the household floor on the deployed build, and a reader cannot tell "never measured" from "met". The 13 sibling scenarios are HELD @act:i, so the fleet has ONE measured assertion for this habit and it fails; the register carried green from the 2026-08-20 measure while the observed status was not-measured for 2 days. Flip-to-green needs the shortfall field present on a fleet build (the "1a+1b landed; prod join dormant" seam — backlog dataplane-peer-fallback-and-blob-replication.md) and this scenario green on the next validate-only measure.
DELTA 2026-09-12 (cure landed on origin/dev, RED until the fleet carries it): 696ff3f77 — `household_resilience::snapshot` now states `coverageShortfall` as a number on every MEASURED snapshot (0 = the floor is met, itself a measurement) and omits it when unmeasured, from the same `floor_for_tier("standard")` the felt projection already compares against; the retired graph branch (`graph_views/shefa/resilience_snapshot.rs`) got the identical present-vs-absent gate (it had emitted `Some(3)` over content the node never saw). Golden baseline amended (present-0 on the lit card, 1 on intra, no key on unmeasured), views_shefa pins both branches, schema prose + ts-rs/codegen TS regenerated; 38+228+11 tests, clippy -D warnings, fmt, lib tests green in an isolated worktree. Live on the household mesh after the storage restart: both doorways and the storage peer answer `coverageShortfall: 2` for the 1-collective content where the old bytes omitted the key. Flip-to-green = the fleet scenario ("coverageShortfall with value 0", 3 collectives on elohim-protocol) green on the edge run that DEPLOYS 696ff3f77 — a validate-only run against the current fleet would still red because the field is produced in storage.
DELTA 2026-09-12b (household chaos drills run LIVE on the mesh; RED preserved): run 20260912T122630Z-eaf84fb2 (`just test mesh '@resilience and (@chaos or @federation)'`, three storage peers + two doorways on the iroh-capable pool build; report genesis/a2o/reports/sprint-report-household-20260912T122630Z-eaf84fb2.md). What holds: peer-loss-failover 4/4 (Jessica's peer SIGSTOPped — reads still serve from a surviving peer, the returning peer re-syncs on its own, adjacency is bidirectional, a single device serves alone), peer-recovery "a wiped device recovers its stewarded content from the mesh" PASSED, doorway-multi-address-failover 3/3 (the SDK's sticky read-fallback / honest-write logic, measured against synthetic URLs — a client-level proof, not a live doorway going dark). chaos-peer-churn 0/3, two named causes and neither is a durability verdict: (1) "manifesto" has no custody footprint on this mesh (`distributionState: unmeasured`, stewardingCollectives 0), so the flapping and simultaneous-loss drills refuse before killing anything — the drill must seed custody for its content the way the cascade scenario seeds "chaos-ladder"; (2) the cascade drill seeds "chaos-ladder" on all 3 peers and then asserts protectionStatus "protected" while the snapshot answers "at-risk": protectionStatus is the COLLECTIVE-diversity floor (one household, wantsHouseholds 3, coverageShortfall 2) and the feature's ladder is the intra-household COPY count (details.stewardingCollectives[].intraHubPeers 3/2/1). On a one-household mesh "protected" is unreachable by construction; the ladder step must read intraHubPeers (or the feature must declare a diversity ladder) before any kill rung can pass or fail for the right reason. doorway-pool-degrade 3 HELD: no storage verb shades a peer's projections, so the degraded-primary shape cannot be constructed on the mesh. Mesh handed back intact (3 peers, 2 connected each, caughtUp).
DELTA 2026-09-12c (chaos drills now fail for mesh reasons; RED preserved): clean cold-started mesh, storage 772999bd3 (+ shade verb, alias fixes), founder binding repaired in the seeder (6d78c76e3: the formation/custody-spool binders bound to a hosted human's app on the hosting conductor; selectStewardApp now, formation 3/3 affirmed, spool 3/3). Runs 20260912T145758Z and 20260912T152941Z: peer-loss-failover 4/4 both times; chaos-peer-churn 0/3 with three NAMED dataplane reds, none glue: (1) custody standing does not converge — the same custody-blob commitment rows reach every peer through the rea_commitments reconcile arm but CommitmentWireFields carries no `state`, so non-authoring peers hold them as "proposed" forever while the author holds "active"; the arm reports converged because it compares dht_anchor_hash only (the record comparison is now state-agnostic and attaches a per-peer state histogram); (2) liveness for the felt badge is a 900 s peer_statuses heartbeat — a SIGKILLed peer writes no offline row, so after two peers die "manifesto" still reads 3 live copies (the rung is now min(custody copies, onlinePeers.live), and onlinePeers is real after 776a3390a: live 3/known 3 where it read 0/0) — the badge needs the p2p connected-peer view (ping timeout ≈35 s), not the heartbeat cutoff; (3) seed-drill-custody EXIT=1 on the last prologue (custody authored only through matthew's conductor; jessica's row absent), so the cascade Given refuses naming the missing provider rather than asserting rungs on a broken baseline. Flapping's remaining step "holds the same inventory as the rest of the mesh" compares row counts (3544 vs 19) — the seeding peer legitimately carries the corpus; that step's claim needs the parity definition peer-loss-failover already uses. Fleet clause unchanged: the orchestrator has not picked up fe60b07e9 (no run since 09:00Z), so coverageShortfall is still absent on alpha.
DELTA 2026-09-12d (RED → GREEN on fleet evidence, by this atom's own 2026-09-11 rule): edge #1455 (Jenkinsfile from ca6df0789, a full deploy — 7/7 edge rollouts, doorway A rolled; result UNSTABLE only because the doorway-alpha-b rollout testcase failed while B answered 200 throughout the quiesce window) carries 696ff3f77 to the alpha fleet. Dataplane Validation on the deployed build: fleet-quiesce PASS sustained 364 s (A/B caughtUp, A quiesced actionable=0, A-converged 1) after an 8-minute A-not-caught-up dip during catch-up; byConcern `[OK] blob-durability: passed=1 failed=0 pending=13` — the household-diversity-dataplane scenario ("a standard-tier content item with 3+ distinct stewarding collectives … coverageShortfall with value 0") is GREEN on the fleet, the exact assertion that flipped this habit red on #1452/#1454. doorway-failover 3/0, federation-deploy 2/0, reconcile-inventory 3/0, inventory-convergence 1/0; 99 scenarios HELD @act:i by LAYERS design. Household clause unchanged from 2026-09-12c: chaos-peer-churn stays 0/3 with three named dataplane causes (custody standing on the wire, heartbeat liveness, drill custody seed) — they were red under the previous green too and remain the next slices, recorded here rather than masked.
DELTA 2026-09-12e (rung 1 of the served-under-standing sprint deployed to the household mesh; RED preserved, one drill green): storage f6ce271db (custody state on the wire + StateDivergent outcome; a humans reconcile arm; liveness from the connected-peer view) on all three peers, doorway 983c73a22. Run 20260912T215749Z chaos-peer-churn 1/3: "Simultaneous loss of two peers leaves the survivor degrading honestly" PASSED — after two SIGKILLs the survivor's badge reads at-risk inside the ping budget where it read protected for 15 min before; "A flapping peer never corrupts what the mesh believes" now clears the settled-record precondition (custody standing converges) and stops at "holds the same inventory as the rest of the mesh" (matthew 3546 vs jessica 25, james 20 — the step's parity definition counts rows, which peer-loss-failover already says is never the claim: the seeding peer carries the corpus; glue); "Cascading peer loss" refuses at seeding custody on jessica: the prologue's seed-drill-custody leg creates jessica's and james's custody-blob commitments through doorway A but activating them answers `503 catching-up` on PATCH for the non-primary providers (12 retries), so only matthew's copy is on record — a cross-pool activation path to diagnose. peer-loss-failover 4/4 (run 20260912T220220Z).
DELTA 2026-09-12f (the cascade's custody red diagnosed to a DHT identity fork; RED preserved): the prologue's drill-custody seeder authored every custody-blob commitment through doorway A, so matthew's cell wrote a second root under the deterministic commitment id that jessica's own runtime self-custody minter had already rooted — commitment_observation then fails closed forever ("multiple root Creates for ID") and update_rea_commitment_state is root-author-only, so activation from another peer is structurally impossible; doorway A relabelled that permanent storage 503 as "catching-up" (12 × 15 s retries for a call that could never succeed). Rulings: a custody commitment is authored and activated by the PROVIDER's own peer (seeder + drill fixed in flight); the coordinator zome's create_rea_commitment returns the existing root idempotently instead of minting a second (coordinator-only, hash-neutral, in flight); the doorway relays a storage 503 that declares no backpressure verbatim (1df5ae3a2). custody-blob-abca87ccc3b77518 and -5cae43215ad73563 are forked on this mesh until a cold reseed. The flapping drill's "2 custody copies for jessica" is the same red seen from the other side: its seeding gate counted only active rows while its assertion counts non-withdrawn, so it minted a second pledge beside the stuck proposed one (gate aligned; a canonical marker for deterministic_custody_id — bafkrei vs sha256-hex of the same bytes make two ids — is a fleet-wide id migration, named not done).
DELTA 2026-09-12g (clean cold reseed on the full sprint stack; RED preserved, two of three drills green): storage f6ce271db pinned, doorway b47b440b5, coordinator guard hot-swapped then carried by the cold start's bundle (DNA hash unchanged), custody authored on the provider's own peer (48a992b3d) — the prologue's seed-drill-custody leg is EXIT=0 for the first time (jessica and james activated). Run 20260912T224420Z chaos-peer-churn 2/3: "A flapping peer never corrupts what the mesh believes" PASSED end to end (settled record, three kills, neighbours back, inventory parity, exactly one custody copy per peer, no phantom holder); "Simultaneous loss" PASSED; "Cascading peer loss" red at its FIRST rung before any kill — 3 custody copies, 2 live peers: the connected-peer registry counts the peers matthew is connected to and never matthew himself, so a three-peer household can never read three live from one fold (fix in flight: the answering peer is live by definition). peer-loss-failover 4/4 (run 20260912T224653Z). Still named: a canonical marker for deterministic_custody_id (fleet-wide id migration); one author per undertaking for the base-corpus/stewardship-fixture legs, which still seed the same EPR through both doorways inside one gossip window ("multiple root Creates" on PUT /api/v1/epr/… in the prologue — the guard closes the wide window, not this one).
DELTA 2026-09-12h (household chaos drills GREEN): storage 9a43811bc (the answering peer counts itself live; local and remote labels resolved through the same identity binding) on all three peers — run 20260912T233146Z chaos-peer-churn 3/3: flapping (three kills, custody record idempotent, inventory parity, one copy per peer), cascade (protected → partial → at-risk with reads outliving the badge; the last rung reads inside the ping budget, never "protected"), simultaneous loss (survivor honest, at-risk). With the fleet clause green since edge #1455, this habit's checks are green on both planes; the @browser-only mid-transfer drill (serving credit for the rescue) is the remaining unmeasured row.

DELTA 2026-10-09 (GREEN preserved; a gap named outside this habit's claim): the operator-loop design (`genesis/docs/superpowers/specs/2026-10-09-elohim-operator-loop-wedged-peer-design.md` §4 E3) found that salvage never fires for a peer whose conductor is wedged while its storage still gossips fresh inventory — `reconcile/custody.rs` counts it honored. Loss and churn, which this habit proves, are covered; voluntary relief of a live-but-wedged peer is not, and is declared under `pain-is-answered` (same directory): honored requires conductor reachable, `Unreachable` held N rounds fires salvage, and on return the owner revokes its own custody rows only once replicas ≥ target (the existing revoke → OwnUnnamed → let-go path; no new hold rung). NO status change.

DELTA 2026-12-28 (planning, status unchanged). The tiered quilt master now links Waves 0–7 to stations and joins release coverage, independent restore and repair at Release-rollback. The 17 manifest fixtures passed again. No new custody or deployment verdict.

DELTA 2026-12-28 (foundation audit, status unchanged). The current 68 MiB stripe profile disagrees with the September loss fixture. The byteplane proof chain separates fixture repair, eligible placement and cold recovery. Four sampled EPR outputs had one reported holder each, with independence unmeasured.

DELTA 2026-12-28 (planning, status unchanged). The Quilt delivery master links whole and chunk recovery, tier moves, private recall and pressure to Household-storage. Runtime-handoff waits for all six paths. Independent-storage repeats the drill across consenting stewards and physical domains.

DELTA 2026-12-28 (local checks, status unchanged). The blob-store gate passed the interrupted stream, source removal, reopen and corrupt shelf test with both feature sets. The A2O gate and four stripe fixture tests passed. All 18 steps matched in dry run. Household source loss remains open because mesh preflight refused pending state migration and stale storage and Doorway binaries.

DELTA 2026-12-28 (local storage, status unchanged). Seven targeted Rust tests passed for ordered chunks, whole and shard evidence, tail quorum, deposited units, inactive pledges and preserving sibling roles. No coordinator activation guard or distributed durability verdict.

DELTA 2026-12-29 (local gate, status unchanged). At 0930a4e69b, just gate elohim-storage passed both lint configurations and 20 test summaries with 6029 passed, 0 failed and 58 ignored. The local gate recorded evidence bafyreigiselvnoy… and took 42 minutes. Household and independent recovery remain unmeasured.

DELTA 2026-12-29 (household, status unchanged). After 20261229T044007Z-4ed125aa stopped on ten missing uploader indices and two missing survivor layouts, 20261229T045644Z-8381729e and 20261229T050142Z-8381729e restored 68 MiB over iroh and libp2p respectively. On 20261229T050708Z-55509c77 both drills passed 34 steps including an 83 ms incomplete response with two peers down. One blind read returned READY, no correctness or interpretability findings, and the steps check James is down before and after refusal. Process loss only. No station acceptance, private recovery or independent durability claim.

DELTA 2026-12-29 (verified code e68a11711c, status unchanged). The raw placement decision now belongs to the P2pShard rule. The full elohim-storage gate recorded bafyreievywbc257… with 6,036 passes, zero failures and 58 ignored across 20 summaries. Dual household 20261229T052609Z-e68a1171 passed all 34 steps. Both transports placed shards, five libp2p transfers completed the cold read in 1,488 ms of reassembly, and a second loss produced an incomplete response in 88 ms. Next prove whole and ordered-chunk recovery from an empty peer.

DELTA 2026-12-29 (integration, status unchanged). Both transports now label verified shard receipts with blob_cid. The mixed-transport regression failed for the Iroh stripe before the change and all four tests passed afterwards, including rejection of an unknown transport. Address lint passed without a waiver and cache tests passed in both configurations (53 native, 28 default).

DELTA 2026-12-29 (Store-integrity, local evidence, status unchanged). The ten one_copy tests pass with all features. A one-bit fault in a middle chunk shared by two 9 MiB payloads used to leave both offers live. Direct and shared range reads now withdraw both, failed shared repair stays visible and each payload must verify again. Separate store roots supplied verified replacements for a whole object, the shared unit, a truncated tail and a pinned parity unit. A missing tail and a legacy inline fallback also reproduced stale offers before the fix. Network repair, independent custody and station acceptance remain open.

DELTA 2026-12-30 (Whole-restore, household evidence, status unchanged). Run 20261230T004145Z-78fffb6b passed 14 steps against the rebuilt store. With Matthew offline Jessica retrieved a fresh 32 KiB artifact from James via libp2p in 13 ms, quarantined a one-bit fault and returned the verified replacement on the same request in 11 ms. Two stopped sources gave a 3 ms 404 for a second uncached CID. Both restarted and all three health checks passed. Run with A2O_RUN_WIP=1 just test mesh @whole-peer-repair. Blind reviews (correctness/interpretability/preference) 1/1/0, 1/0/0, 0/0/0 READY. Resolved response verification, explicit copies and the two-source stop check. Single-host process loss only.

DELTA 2026-12-30 (Whole-restore, Shard-cold-restore, status unchanged). On one host, iroh 20261230T010026Z-8a0eb9af passed 14 steps (32 KiB cold 31 ms, same-request repair 26 ms, both sources down returned CID-specific syncing after 5,007 ms with Retry-After 5). Libp2p 010850Z-8a0eb9af and dual 011759Z-c05f48b7 each passed 48 steps. Dual recovered 68 MiB from James with Matthew down (four iroh stripe receipts and one libp2p, reassembly 1,352 ms), refused a second loss in 87 ms and repaired whole bytes in 11 ms. The new Repair-contention prerequisite preserves two failures. Background adoption warmed the reader in 005428Z and 010121Z. In 005833Z the cold GET returned 503 at five seconds and the swarm finished in 35,341 ms after the drill had failed. Verified iroh receipts now name the endpoint separately from the routing label. The lane distinguishes equal iroh IDs from dual identities. Revised unavailable-response story read 0/0/0 READY in one round. Local private_archive verified a tier copy retry, loss of three of seven encrypted shards, rotated reader keys and refusal after further damage. Consent, live revocation, pledged migration and physical independence remain open.

DELTA 2026-12-30 (Parent-recheck, Chunk-restore, Path-delivery and Repair-contention, status unchanged). Blob-store gate and 42 focused storage tests passed on the development build. Two damaged chunks, a deleted file, interrupted ordered recovery on four local stores with controlled peer replies, shared progress and expiring path estimates have local coverage. Live overlap, independent stewards and physical failure domains remain open.

DELTA 2026-12-30 (Shard-inventory and Repair-contention, status unchanged). Household 20261230T151348Z-ed3abca7 found stale status after restart. In 20261230T152212Z-f2de29b3 the cold single read and whole repair passed, but two readers waited on the stopped holder while James held usable indices, and an outstanding search hid the local gap. Check fresh accepting projections, public references and connected holders before counting progress. Retain both failed runs alongside the next trial.

DELTA 2026-12-30 (household recovery, status unchanged). On 18a9a563eb the storage gate recorded bafyreiat6of3x3m… with 6,044 passes and 58 ignored, excluding a nested child run. The blob-store gate passed 167 tests. With Matthew down, both clients verified 68 MiB on the first request in 3.50 and 5.67 seconds over dual transport (20261230T154038Z) and 3.33 and 5.25 seconds over libp2p (154623Z). Each run passed 67 steps and recorded five transfers for five distinct units. Both identified the missing shard when James also stopped. Neither observed background work finishing on those units. Keep Repair-contention open for overlapping adoption and peak bytes in flight. The 60 seconds belong only to this household trial. App delivery passed 135 steps (154243Z) and iroh alone passed 14 whole-object steps (154848Z). Local recovery reports in pantry-1230-pm preserve successes and failures despite incomplete feedback capture. All peers shared one host.

DELTA 2026-12-30 (Parent-recheck, status unchanged). The owner-store regression observed two unit reads during the first partial repair. Checking for gaps before hashing brought that count to zero on every partial repair and one read per unit when the last chunk arrived. Both feature sets passed the blob-store gate (169 passes). At 78ec732915 both serving receipts verified, including the 50-step doorway readiness run 20261230T161017Z. The next Repair-contention run must also measure database connections held by queued repairs. The total fetch deadline still ends an attempt even when an ordered layout is available.

DELTA 2026-12-30 (Pool-recovery, Whole-restore, Repair-contention, status unchanged). The native blob tests in shard_frame_budget restored a 32 KiB public copy across two fixture collectives with 64 KiB left in reserve. One byte less headroom moved zero bytes and left the deficit open. The controlled 68 MiB test queued two repairs and two readers with an 8 MiB peak and all ten database connections free at the stalled transfer. In household 20261230T190444Z-97f633c1 both readers verified 68 MiB on the first request in 3.82 and 6.08 seconds with five distinct transfers and zero repeats. No background race finished in that window. On 3dcb694733 the timed restart, steady read, corruption repair and two-source outage passed on dual, iroh and libp2p (191636Z, 192434Z, 192530Z, last transport verified by receipts). Storage passed 6,054 tests with 58 ignored. Live adoption overlap, verified collective recipient bindings and independent steward and site loss remain open.

DELTA 2026-12-30 (Parent-recheck, status unchanged). A truncated sibling escaped the early length check when a different gap was filled. The blob-store gate passed the two-parent regression in one_copy. On a size mismatch the owner checks that unit against its own CID before withdrawing dependent offers. A transient stat failure still gives no verdict on the unit.

DELTA 2026-12-30 (Responsive-serving, Pool-pressure, status unchanged). On 6bf3402fe1 the storage gate recorded bafyreibi7kyv75q… with 6,058 passes and 58 ignored. The loopback swarm answered Have and returned busy for a shard while a whole reply was paced. Shared byte permits, private refusal, foreground recovery with zero background slots, an invalid policy and renewed loss during cooldown passed. The household passed 135 delivery steps at 220354Z and 50 readiness steps at 220743Z. The launcher initially missed Matthew. All three live DNA maps matched the installed cells on recheck. Feedback capture was incomplete. Reports remain in pantry-serving-1230.

DELTA 2026-12-30 (Repair-contention, Path-contention, status unchanged). With Matthew stopped, Jessica and James each had two slots and 8 MiB, upload limits of 32 and 4 MiB/s respectively and a 15 s read budget on Jessica. In @rs-adoption household 224109Z on libp2p both readers verified 68 MiB at the first attempt in 20.72 and 27.32 s. Five distinct shards, zero repeats, two background completions and an overlapping verified reader and repair peaked at two slots and 8 MiB. The repair receipt named James’s revised description. On dual 224347Z James served the same shard twice within 10 ms, Jessica logged 11 busy responses by 22:44:46 and a retry still returned 503. Keep the dual path open. The idle and two-reader control passed on dual 222210Z. Reports and policy copies remain in pantry-serving-1230 despite incomplete feedback capture. Story review in correctness, interpretability and preference order was 3/0/0 then 0/2/0. Fixed the cold check, distinct transfers and repair receipt, and deadline scope. Measured all observed admissions. The 30 s repair receipt wait remains a harness limit outside the story.

DELTA 2026-12-31 (Path-contention, Repair-contention, status unchanged). On 1bf815e9a8 with Matthew stopped, two slots and 8 MiB each, James at 4 MiB/s, Jessica at 32 MiB/s and her read budget at 15 s, @rs-adoption verified both 68 MiB reads without retries. Libp2p 015615Z took 9.43 and 13.32 s. Dual 015805Z took 9.55 and 13.80 s with two libp2p and three iroh replies. Each run served five distinct shards once, overlapped a verified reader and repair, peaked at two paths and 8 MiB and completed the revised head repair. These are household observations only. The 57 focused Rust tests cover busy deferral, retry and serial fallback under a simulated stall. Live remote cancellation and independent sites remain unproven. Retain earlier 202b1ba168 runs 010235Z (already warm), 010601Z (one reachable holder reserved two replies) and 011132Z (Matthew restore timeout). Default-policy delivery 020016Z and readiness 020439Z passed all 185 steps on the revision. Reports, profiles and transfer logs remain in pantry-paths-1231 despite incomplete feedback capture.

DELTA 2026-12-31 (Path-contention, Stripe-quorum, status unchanged). On 563f552c98 plus drills b987f5df2f, 65 focused tests passed after the RAM guard stopped the first compile at 80%. Both serial orders accepted a simulated 6 s reply after a 5 s stall. A saturated supplier and its aliases were deferred for the draw, another peer supplied parity and a later draw could reuse the original supplier. Household @rs-adoption with Matthew down, two slots and 8 MiB per survivor, James at 4 MiB/s, Jessica at 32 MiB/s and a 15 s read budget verified 68 MiB twice per run without retries. Libp2p 042846Z took 9.16 and 11.99 s. Dual 043035Z took 10.25 and 7.88 s with two libp2p and three iroh replies. Each peaked at two races and 8 MiB, five distinct units, zero repeats and one background completion. Default-policy delivery 043215Z and readiness 043622Z passed 185 steps. The four Cucumber reports and receipts remain under genesis/a2o/reports/recovery/pantry-review-1231 despite incomplete feedback capture. Live stalled-path cancellation and independent failure domains remain open.

DELTA 2026-12-31 (Archive-yield, Store-retention, Store-pressure, status unchanged). At b987f5df2f the simulated 4 MiB upload clock measured idle and loaded draws at 1 and 2 s for James, 125 and 250 ms for Jessica. Each admitted two transfers at 8 MiB peak, queued one archive job, paced three, refused one excess reply and completed the last archive job at 3 s and 375 ms respectively. Local leases protected 8 bytes after 5 expired and a 1,148,075-byte shared chunk survived deletion and restart. The temporary 131072-byte fixture peaked at capacity, refused eight writes, served committed reads within 536 microseconds and accepted the retry after reclamation. The reservoir separately withheld repair at its 4096-byte quota and restored after release. These fixtures exercise scheduling, local lease ownership and injected volume limits. They leave durable pledge and pin integration, physical device saturation and live archive throughput open. The elohim-storage, elohim-blob-store, rust-style and gherkin-prepush-lint recipes exited 0. Flow context reported no covering gate for the inspected source paths.
