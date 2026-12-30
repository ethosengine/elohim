---
epr-habit-version: 1
id: runtime-upgrade-propagation
invariant: >
  A runtime release (coordinator bundle first; config, binary, hApp bundle behind it) reaches
  every peer by ELECTION on its release channel — staged, soaked by a canary, promoted on
  attested evidence, converged, and revertible by re-election — with conductors never restarted
  or re-keyed for the coordinator class and mixed-version peers still talking throughout.
status: green
active: false
checks:
  - "a2o @concern:runtime-upgrade-propagation (genesis/a2o/features/delivery/runtime-upgrade-propagation.feature — Stations 1-9 RUNNABLE on holochain 0.7 (it8/it9 2026-09-04, 9/9 twice; r12 2026-09-02 8/8 on 0.6): steps/delivery/runtime-upgrade-propagation.steps.ts composes the three drivers against the household mesh; the two constitutional scenarios stay scenario-level @wip / pending)"
  - "manual chain (mesh): genesis/a2o/scripts/epr-release-package.ts (T1) → release-ceremony.ts channel create / publish / promote / revert <manifest> (T2) → GET /admin/adoption on every peer (T3/T4) → release-attestation-probe.ts EXIT=0 (T5)"
refs:
  - "spec: genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md (§5 verify floors, §10 receipt chain)"
  - "arc: genesis/data/timeline/backlog/upgrade-propagation-p2p-design-arc.md (cycle-time table)"
  - "receipt atom: genesis/data/timeline/backlog/task-runtime-upgrade-a2o-receipt.md"
  - "controller: elohim/elohim-storage/src/services/release_adoption/{watch,verify,state,apply}.rs"
retire-when: >
  when three consecutive coordinator releases reach the alpha fleet through their release
  channel with no Jenkins roll and no operator hand on any pod, each with its cycle-time row
  in the arc doc — the CI roll is then no longer a delivery path for the class and the
  register describes a product, not a practice.
---
DELTA 2026-12-20 (F5, method check). Shem #9753–9754 reported that all four native device-follow executables at 8cc1150d differed from the release despite matching compiler and profile. Only the release recipe with its pinned Linux image reproduced the published closure. A native build cannot stand in for that comparison.

DELTA 2026-12-20 (private F5 correction). Shem #9717 independently matched the four release files and alias closure. The first manifest incorrectly named the verifier as builder. A separate head bafkr4igarixe43x2oxyhrmcfcva4nzh6mj6lncamykvebg3imzcvsinwiu names the GitHub release workflow and passed the round trip and refusal tests before Berth #713–717.

DELTA 2026-12-20 (status unchanged). Private Brit 0.4.3 test head bafkr4igyylvn4v63ife6tvvla6xpitflw74iw6yk6wkh62iza2kupuaqnq reached Shem via Berth #697–701. Shem verified 2,215 bytes and the manifest CID in #9712. Two local tests cover staging, refusal and changelog projection. No fulfilled commitment named the release commit. This trial extends the schema only in memory and elects no production head.

DELTA 2026-09-06: Nachalah #1a's non-actuating signed candidate/compatibility contract passed `just gate elohim-ark` (EXIT=0, 126 tests) and independent review; report `genesis/docs/superpowers/plans/task-nachalah-candidate-contract-report.md`. Grant proof/current revocation (#1b), activation, rollback and repeated household ceremonies remain open; no adoption or earned-arc claim is added.

DELTA 2026-09-05 (Nachalah prerequisite): `just gate elohim-ark` passes 120 tests including kernel-observed executable identity and witnessed readiness failure; `hc-mesh.sh` declares the identity rung. This is not a conductor-adoption or rollback receipt; the existing coordinator-only green scope is unchanged and `nachalah-allotment` remains unwired.

DELTA 2026-09-02 00:43Z (local mesh receipt, r2 channel; transcript
`genesis/a2o/reports/release-ceremony/2026-09-01/transcript.md`): the full §10 chain
PASSED by hand-composed drivers — publish→3/3 staged ≤19 s; canary (james, mode
`canary`) hot-swapped ~12 s after his first sweep, conductor PID unchanged, wasm hash
flipped; soak attestation after 30 s read 1/1 by both observers; promote→3/3 applied
in 75 s; revert via `revert <channel> <manifest>`→3/3 restored in 31 s; attestation
probe qualifying 2 / builder-excluded 1 / mismatched 0. Five typed refusals became
five controller fixes (bd5d3984b 547c28d62 851ab2fae 2b02dd86f + driver revert) and
two zome/build atoms (update_content star chain; hc-rna cdylib link). Status GREEN on this measured pass (the hand-composed driver chain is the runnable check;
the a2o feature's steps composing the same drivers is the next station).
Preconditions learned: doorway A up (bootstrap/signal home) before any election measure;
candidate = coordinator-only bytes with byte-identical integrity (COORD_BUILD_MARKER, or a
wasm custom section while the DNA workspace build is broken).

DELTA 2026-09-02 03:1xZ: Stations 1-5 pass as cucumber steps on the household mesh — 5/5 scenarios, 62/62
steps, 4m56s (publish 53 s · staging 3/3 50 s · canary adopt+attest 110 s · promote 2 s · fleet converge
81 s), no refusals; scoped via a one-feature cucumber config + `--name '^Station [1-5]'`. Seam captured: the
story's two-channel model (shared soak channel + commons) is stood in by ONE channel moving staging→earned
because the driver moves a head in place — a missing node between story and driver, not a fake.

DELTA 2026-09-02 09:1xZ (r9, `genesis/a2o/reports/release-ceremony/2026-09-02/cucumber-stations-1-8-r9.{log,json}`):
Stations 1–6 AND 8 pass as cucumber steps — 7/8 scenarios, 97/100 steps, 29m — the first run to reach a REAL
revert-apply (3/3 restored to baseline by re-election) and to assemble the observed version matrix. Three
defects fell to get here, each measured before fixed: (1) the fixture left the fleet heterogeneous between
runs → every run now converges every peer to the baseline before and after (8181d60a8); (2) a revert
packaged at the forward attestation threshold is refused `threshold_unmet` forever — nobody attests a release
the fleet is asked to leave — so a revert manifest declares threshold 0 (fc090d901); (3) the controller kept
serving a node's PRE-apply installed reality for INSTALLED_REALITY_TTL_SECS after ITS OWN apply, refusing the
next release on that node `coordinator_lineage_mismatch` into the backoff ladder — apply now invalidates the
snapshot and a stale-cache mismatch re-reads once (6ae703bd2; on origin/dev, mesh binary rebuilt this shift).
Station 7 (personal channel alongside commons) is the remaining red: a personal variant bound to the baseline
stops matching once james runs the commons candidate — a node runs ONE coordinator per role, so a personal
channel must REBASE when commons moves (its appliesTo is what it supersedes); fixture rebase in flight.
Race learned: james following the personal channel in `canary` mode applied it before the commons canary
reached him (r8) — the story wants it heard (`apply` mode → `waiting`), never applied (b2e69d2d3).

DELTA 2026-09-02 11:53Z (r12, `…/2026-09-02/cucumber-stations-1-8-r12.{log,json}`): **Stations 1–8 PASS —
8/8 scenarios, 100/100 steps** — the whole rung-5 story runner-observable on the household mesh with both
controller cures live in the mesh binary: a node's own apply invalidates its installed-reality snapshot
(6ae703bd2) and a channel's backoff is keyed by the resolved head, so a rebased head is checked on the next
tick (e193ac272; measured: james resolved each rebased personal head in ~40 s where r10 waited 30 min).
Station 7 is honest now: the personal channel rebases when commons moves (118688cf2), its per-station
expected head is recorded (a8e233e35), and james's runtime is converged on commons at every moment while his
channel diverges compatibly. The fixture still waits out INSTALLED_REALITY_TTL_SECS at Station 6 — no longer
needed with 6ae703bd2 live; removing it is the next measured step. The checks line above still says
"Stations 1-5 RUNNABLE"; it now reads Stations 1–8 (this delta is the evidence for that flip).
Fleet caveat, same day: the alpha conductors are not reachable (source chains torn by a drift-reinstall
under a standing ALLOW_DNA_REINSTALL=true after an unintended integrity-hash move — see the escalation
atom), so this proof is household-only until the fleet is re-genesised on the pinned hashes.

DELTA 2026-09-03 16:00Z (holochain 0.7 cutover, F2; receipt `genesis/a2o/reports/sprint-report-household-20260903T154932Z-fcb81456.{md,json}`, log `reports/release-ceremony/2026-09-03/cucumber-stations-1-5-hc07-r6.log`): **Stations 1–5 PASS 5/5 (57/57 steps) on the STOCK holochain 0.7.0 conductor** — household mesh, ark launch, local iroh-relay 1.0.3, storage `dual`; james's controller applied the staged candidate via `sync_coordinators` ("coordinator hot-swap applied (no re-key, no DHT churn)") and attested; promotion + convergence held. The chain survives the conductor line change. Five reruns were spent on apparatus, none on the line: (r1) worktree lacked the packed `workdir/` bundles the packager stats; (r2) the baseline pair was pinned to the 0.6 content_store WasmHash — repinned to the 0.7 bundle N `uhCokta9…` (verified byte-exact by re-deriving Holochain's WasmHash from the packed DNA), now env-overridable; (r3) storage peers had no `ELOHIM_RUNTIME_CONFIG_PATH`, so the rung-4 watcher was never armed (`/admin/adoption` `sweeps:0`); (r4) `hc sandbox call` is gone in 0.7 → `AGENT_PUBKEY=""` → soak attestor had no deviceId. All four are hc-mesh.sh / a2o fixes on `upgrade/holochain-0.7`. Stations 6–8 not re-run this pass (scope = the habit's runnable check, stations 1–5). Status stays green; the 0.7 FLEET receipt (F5) is the next flip.

DELTA 2026-09-03 22:3xZ (scope, from the 0.7 cutover): this habit's green covers COORDINATOR-ONLY releases — integrity
zomes, DNA hashes and the conductor line unchanged. The holochain 0.6→0.7 cutover was three breaks at once (conductor
data layer with no upstream migration, integrity hashes moved on the hdk/hdi bump, kitsune2 0.4↔0.5 cannot talk) and
NONE of the adoption controller's vehicles carried it: the fleet was wiped and re-genesised (operator authorization
2026-09-03). That is not rung-5 evidence and must not be counted as such. The missing rung — carrying a network's data
across a lineage break, mixed-version peers still talking through the storage P2P plane, a migrate-from recipe declared
in the release manifest BEFORE data is held, adoption as a Mishpat commitment with a revert — is filed as
genesis/data/timeline/backlog/2026-09-03-lineage-crossing-migration-rna.md. Today's wipe is the last big-bang by intent.

SEAM 2026-09-05 (found delivering the Holochain Evolution Epic's Task 2 on the 0.7 mesh): chain runtime-upgrade-propagation /
between Station 4 (earned promotion) → "the NEXT release on the same channel" / missing node: `release-ceremony.ts publish`
refuses any new staging candidate on a channel whose head is EARNED (adopt-before-author preflight, no override; `revert`
is the only earned-tier verb), so a long-lived channel cannot take a second candidate — the a2o fixture hides this by
minting a fresh channel per run (`runtime:coordinators:elohim:a2o-<stamp>`). The story's "ONE head with two tiers" implies
publish-over-earned must be admissible once the publisher has ADOPTED the earned head (AUTHOR-THEN-ADOPT arm). Current
state: workaround = fresh channel per release (epic Task 2 fix round 1); the driver fix is an open rung-5 item.

DELTA 2026-09-04 10:2xZ (overnight shift `rung5-long-lived-channel-0-7-mesh`; receipts `genesis/a2o/reports/release-ceremony/2026-09-04/shift-it*.{log,json}`):
**Stations 1–8 PASS 8/8 on the holochain 0.7.0 household mesh** (it1 06:24Z, 100/100 steps, 12m39s — the first
8/8 on the 0.7 line; F2's 5/5 was Stations 1–5) after one fixture cure: every non-first release names its lineage
parent (5e4d97633; the 0.7 content_store orders the release chain, so a null-parent revert is honestly
`lineage_parent_mismatch`). **Station 9 — the NEXT release on the SAME long-lived channel — PASS** (it7 10:1xZ,
198 s): the seam filed 2026-09-05 is closed by four composed cures, each observed live before the run: (1) zome
`content_store` election carries a STAGING CANDIDATE beneath the earned winner and admits a staging declaration
over an earned head when the manifest names it as lineage parent (438443cf0 + wire 7e17a2d96 + sweettest
096017d75; packed DNA hash unchanged; delivered to the mesh BY RUNG 5 on channel `c3-20260904t062743z`:
publish→3/3 earned-applied 300 s, PIDs unchanged); (2) the canary follows the candidate (`watch.rs` 86445bd08 —
"canary follows the staging candidate standing beneath the earned head", 8 unit tests); (3) a peer already running a
release's TARGET bytes is `already_installed` (a73897f77 — james's live `coordinator_lineage_mismatch` at kickoff
became `alreadyCurrent` after the restart) and release artifacts are PULLED from peers, shard manifests followed
(35f0746ad + c8930c2f2 — the c3 ceremony needed two hand `PUT /blob`s; the fixture's personal-channel rebase now
lands without one); (4) the driver admits `publish` over an earned head once the steward has ADOPTED it
(`--adoption-url`, ab3bf32bc) and the packager never defaults a discipline — declared or inherited from the
channel, carried through reverts as `channelDiscipline` (9e1ac7a7b, 6e0b89285). Unit tests: `cargo test --lib
services::release_adoption` 104/104 (80b79717e). Fixture stations read a staged candidate's evidence BY CID
(`release-ceremony.ts attestations <cid>`, 312d4f05d) because no `/admin/adoption` row reports it (backlog
2026-09-04-rung5-c3-mesh-findings §4). Status stays **green**; scope now includes the second release on a
long-lived channel. Pending the integrator: this batch is committed, not pushed (no push credentials in the shift
session; rakia gitlink 4947469 must be pushed first) — the fleet leg of `retire-when` is unchanged.
STABILITY 2026-09-04 11:2xZ: two consecutive full passes on the same binary — it8 `shift-it8-20260904T101912Z` 9/9
117/117 (28m05s) and it9 `shift-it9-20260904T104809Z` 9/9 117/117 (28m12s); Station 9 200 s / 190 s. The `checks:`
line's "Stations 1-8 RUNNABLE" now reads Stations 1–9 on the 0.7 line (this delta is the evidence). Not yet a
Jenkins-confirmed batch (no push from the shift session).

DELTA 2026-09-05 (a peer joins a channel through its own API). rung-5 Task 2 (ee12a04a2, approved):
`POST /admin/runtime-config/follow` rewrites only the `ELOHIM_RELEASE_CHANNELS` line of the WATCHED
runtime-config (temp + rename), reloads, refuses malformed ids/modes by name, 503 without a watched file;
both delivery fixtures enrol through the route (byte-restore kept as the safety net); unit tests for the
line rewrite. Stations 1–9 re-measured on the rebuilt mesh next. Status unchanged.

DELTA 2026-09-06 (Nachalah #1b-a, exact signed grant record): coordinator ActionHash readback and acting-node action/entry/author authentication verified; full storage gate 4386 passed / 0 failed / 59 ignored, focused coordinator test 1 passed, schema-DNA / manifest-hygiene / sweettest-check green, independent review approved. Preserved app prerequisite gate: 4570 tests passed. Evidence: genesis/docs/superpowers/plans/task-nachalah-grant-record-report.md. Status and scope unchanged: full delegation authority/freshness, activation, automatic rollback and both household upgrade runs remain open; earned-arc actuation remains disabled.

DELTA 2026-09-06 04:39Z (FIRST WORKSPACE→FLEET CROSSING — rung 5 leaves the house; receipt
`genesis/a2o/reports/workspace-release/2026-09-06/shift-it2.json`, manifest `…/workspace-release-20260906043835.json`,
candidate `…/candidate-20260906043835-workspace/`): `workspace-to-fleet-release.feature` **Stations 1–5 PASS 5/5, 36/36
steps, 59 s** against the LIVE alpha fleet (edge #1432 deployed 04:2xZ with every active human enrolled
`runtime:coordinators:elohim:workspace=observe`). The workspace peer = the fleet's own fork conductor (holochain 0.7.0,
extracted from harbor `elohim-edgenode:conductor-25dd2d0be144` — no 45-min build) joined via doorway-alpha's bootstrap and
`relay.alpha.elohim.host`, installed the deployed bundle, and sits in the SAME five spaces the fleet's peer store lists
(`/db/p2p/conductor-diagnostics`: imagodei RGwtz…, infrastructure 5a385…, lamad Zezl4…, mishpat QwOEw…, node_registry
51dR_…; agentCount 35→43 as it joined) — not a partition. Its storage follows the channel at observe. Stations: (1) mint
4.1 s — coordinator-only candidate bound to the installed reality, marker section `elohim.coord-build-marker`; (2) publish
7.0 s — one act by the developer's own peer, no pipeline; (3) crossing 1.2 s — the election read back through his own
conductor; (4) 46.7 s — the staging head `uhCkkqmSrk6…` verifies `ok` against the reality the fleet declares and NOBODY
applies it (appliedRelease null, attestations 0/0 at threshold 1 — observe mode attests nothing, as designed); (5) five
commands or fewer, the manual step named. Iteration 1 was apparatus (hc-start.sh cold-built a release storage binary,
then its failure path deleted `.hc_ports` under a live conductor — filed as a seam on the T3 rung). Status stays
**green**; scope now includes the workspace→fleet observe rung. NOT yet a stability receipt: one pass; the re-run after
tonight's edge redeploy is the fresh-trigger measurement. NOT observed from here: the fleet peers' own controllers
resolving the head (their `/admin/adoption` is storage-local; a doorway-projected adoption summary is the missing
observability node). The `retire-when` fleet leg — three coordinator releases REACHING the fleet by election — needs the
=observe→canary/apply data flip the operator holds; this receipt is what that flip was waiting on.

STABILITY 2026-09-06 07:1xZ (workspace→fleet, four releases on ONE long-lived channel across a fleet redeploy; receipts
`genesis/a2o/reports/workspace-release/2026-09-06/shift-it{2,5,6,7}.json`): it2 5/5 (04:39Z, edge #1432 fleet) · edge #1434
redeployed alpha (fresh trigger, 06:1xZ) · it5 4/5 — the SECOND release on `runtime:coordinators:elohim:workspace` was
refused `lineage_parent_mismatch` (envelope declared no parent; the channel chain supersedes release 1) · driver cure
9f2856b48: `epr-release-package.ts` derives `lineageParentCid` from the workspace peer's own `/admin/adoption`
resolvedHead (explicit `--lineage-parent` wins, `--first-release` opts out) · it6 5/5 (71 s) · it7 5/5 (81 s) — two
consecutive passes on the cured driver, releases 3 and 4 each naming the head they supersede, every one verifying `ok`
against the fleet's declared reality with appliedRelease null on a fleet that follows at observe. The `checks:` line's
scope now reads: Stations 1–9 on the household mesh AND Stations 1–5 workspace→fleet (observe rung) on alpha. Seam
closed at the driver, not the fixture: a long-lived channel's Nth release names its parent by construction
(the household sibling had cured the same refusal at its fixture, 5e4d97633). Task 4 of
`2026-09-05-rung5-workspace-orchestration-plan.md` has its deliverable receipt (a plan checkbox flip is the integrator's).
Status **green**; the fleet leg of `retire-when` still waits on the operator's =observe→canary data flip.

DELTA 2026-09-06 11:5xZ (FLEET-SIDE OBSERVABILITY CLOSED; james at canary; the last seam named). Edge #1437 (from
push 950c3964f) deployed the doorway projection `GET /db/p2p/adoption?peer=<name>|all` and the deployments.json
render with james `=canary`. Read through doorway-alpha at 11:5xZ: ALL SEVEN alpha peers (matthew, adam, jessica,
james, gertrude, susan, eve) resolved the workspace channel's head `uhCkkU-TS…` (staging, release 4 of the night,
published from the workspace at 06:51Z) — the fleet-side receipt the morning's crossing could not show now exists,
without pod access. james reads `mode: canary` (sweeps 7 on the new render). Every peer's verdict is `refused
artifact_unavailable` (transient, arm `fetch`): "blob bafkrei… not held locally — asked 6 peers we could reach; none
served the bytes". Cause: the release ARTIFACT was PUT to the workspace peer's own storage (:8090), which joined
nothing — its `/p2p/status` says "P2P networking not enabled" — while the workspace CONDUCTOR is on alpha's DHT. The
election crosses on the T1 plane; the bytes ride the T2 plane, and the workspace peer is a member of only one of
them. This is the seam between "the fleet observes" (Task 4, done) and "james adopts" (next): chain
runtime-upgrade-propagation / between Station 4 → "a canary applies" / missing node: the workspace peer is a T2
member too (its storage on alpha's byte plane, or the artifact published where the fleet pulls) / current state:
7/7 refuse artifact_unavailable, retrying. Not a fixture defect and not a fleet fault — a rung the T3 peer has not
climbed. Status green (scope unchanged); the canary receipt waits on this node.

DELTA 2026-09-06 14:25Z (FIRST FLEET PEER APPLIES A WORKSPACE-CUT RELEASE BY ELECTION — the canary receipt). james
(alpha, `mode: canary`) applied release `uhCkkaqtOU_V…` (it8, coordinator-bundle, bytes identical to release 4 of the
night) at 14:25:04Z — 59 s after the workspace published it at 14:24:34Z — `vehicle: sync_coordinators`,
`alreadyCurrent: false`: a real coordinator hot-swap on a deployed peer with no pipeline, no image, no pod roll in
the path. matthew and jessica (observe) verified the same head `ok` within 30 s of publish; the other observers
followed on their next sweep. Read through doorway-alpha `/db/p2p/adoption?peer=all`. Two seams were closed to get
here, both at the driver, judge untouched: (1) `artifact_unavailable` was NOT a plane-membership problem after the
workspace storage joined the iroh byte plane (12:05Z) — it was a wire ADDRESS-FORM defect: `artifact_pull` raced
`ShardRequest::Get { hash: <CIDv1 bafkrei…> }` while every holder's `ShardService::handle_get` looked the key up
literally against the on-disk `sha256-<hex>` — an honest `NotFound` on all 7 peers × 18 sweeps
(`elohim_iroh_blob_fetches_total{result="not_found"}` 18/pod over 3 h) while the workspace served the same bytes over
HTTP (`/blob/<cid>` normalises; `/shard/<cid>` did not — the local repro). Cure: `shard_service::on_disk_key`
resolves any accepted spelling on the serve side; `artifact_pull::wire_address` sends the on-disk key on the pull
side (unpatched holders answer too); the HTTP `/shard` route uses the same key. The patched workspace served the
bytes 7× at 14:17Z and 5/7 peers advanced to the verify arm the same minute. (2) `coordinator_lineage_mismatch` was
honest: the manifest's `appliesTo` (what the release applies ONTO) is read from the BUILDER's passport, and the
workspace's mishpat coordinator (`uhCok-wvjf…`, post-#1b-b) is not the fleet's (`uhCokfb6q…`); the other four roles
matched. Bridge: it8 was cut with a literal `--applies-to` whose mishpat binding is the hash every fleet peer
self-reported in its refusal (provenance in the manifest notes). Durable: `GET /admin/adoption` now carries
`installedReality` (per-role dnaHash + coordinatorZomes, the exact map verify uses), the doorway projection passes it
through, and the packager gains `--applies-to-from-adoption <url>` — a release is cut FOR the peers that will verify
it, from their own report, not for the builder's conductor. Chain: runtime-upgrade-propagation / between Station 4
("the fleet verifies") → "a canary applies" / node closed: the workspace peer is a T2 member AND the wire address is
the holder's key AND the release is cut for the target's installed reality / current state: james applied; soak
attestation pending at write time (next sweep). Status **green**; `retire-when`'s fleet leg now has its first
receipt — the remaining question is the attestation/promote loop on a live fleet, measured next.
DELTA 2026-09-06 14:29Z (THE CANARY ATTESTED). james's soak attestation on `uhCkkaqtOU_V…` is on the network:
`release-ceremony attestations` read through the WORKSPACE conductor at 14:29:37Z → linkedCount 1, qualifying 1,
total 1, failed 0, unresolved 0 (threshold 1 met). Publish 14:24:34Z → fleet verify 14:25:03Z → canary apply
14:25:04Z → attestation readable from outside the fleet 14:29:37Z: **five minutes, publish to attested, no
pipeline.** The retire-when's fleet leg has its first complete receipt short of promotion.


DELTA 2026-09-06 19:2xZ (RELEASES 2 AND 3 REACH THE FLEET — the retire-when's three, each by election; receipts
`genesis/a2o/reports/workspace-release/2026-09-06/release2-rollback/` and `…/release3-forward/`, cycle-time rows in the arc doc).
What the pod roll for edge #1438 (16:29Z) revealed: james's 14:25Z apply of release 1 had logged `drifted=5, applied=1` — the
5-role candidate (every DNA rebuilt from the workspace tree, whose toolchain moves INTEGRITY bytes too) hot-swapped lamad and was
REFUSED on DNA lineage for the other four roles, so james ran a mixture (lamad at the release target, four roles at baseline). The
adopted lamad SURVIVED the roll; the controller's in-memory `appliedRelease` did not, and a mixed peer satisfies neither
`already_runs_target` (all-or-nothing over appliesTo) nor `verify_coordinator_lineage` → `coordinator_lineage_mismatch` on every
sweep, 1800 s backoff. Nothing checked the ARTIFACT's own DNA line against installed reality before the vehicle swapped one role —
the manifest's `appliesTo` dnaHashes were true of the fleet and the bundle contradicted them.
Cures (workspace, this batch): (1) a coordinator release carries ONLY the role it changes — `coordinator-candidate.ts --role
<r> [--rollback-to-baseline|--marker]` packs a single-role .happ with the baseline's integrity wasm byte-identical, and
`epr-release-package.ts` refuses a coordinator-bundle whose appliesTo is unscoped multi-role or names a role the artifact does not
ship; (2) `verify` refuses `dna_lineage_mismatch` when the staged bundle's DNA hash ≠ installed for any role it carries, BEFORE the
by-bytes exit; (3) `verify_coordinator_lineage` names every divergent role in one refusal; (4) a partial hot-swap is `apply_failed`
(roles that swapped stay swapped, said in the detail); (5) boot-sweep per-role INFO + explicit skip lines; (6) the idempotence exit
re-reads an invalidated installed-reality snapshot (the projection had served james's PRE-apply reality for 10+ min).
Focused tests: `services::release_adoption` 228/228, `happ_manager` 31/31 (EXIT=0 both).
Release 2 (19:06:58Z publish, lamad-only ROLLBACK to the fleet baseline cut FOR james): james pulled the artifact from a peer in 640 ms,
hot-swapped `uhCokL5-8…→uhCokBbQH…` +54 s, attested +86 s (qualifying 1/1); observers read already-current `ok`. The canary rejoined the
fleet line through the channel — no pod hand. Release 3 (19:16:45Z publish, lamad-only FORWARD marker cut for the fleet): james applied
+68 s, attestation qualifying 1/1 by 19:21Z; four observers verified `ok`. Three coordinator releases reached the alpha fleet by
election today (14:24Z · 19:07Z · 19:17Z), each applied and attested by the canary, no pipeline in any delivery path; the edge roll
between releases 1 and 2 shipped a fix, it delivered no release. Status **green**. The retire-when's fleet leg has its three receipts
short of PROMOTION: six peers follow at `observe`, so an earned head moves nobody — the =observe→apply data flip
(deployments.json, an edge render) is the deliberate next change, and the store's `retire` remains the operator's call.
SEAMS: chain runtime-upgrade-propagation / between "publish" → "every peer resolves the head" / missing node: gertrude and eve still
resolved release 1's head 15 min after release 3 (election read lag on two of seven peers; the other five resolved within two sweeps) /
current state: observed, not diagnosed. And: the workspace peer follows its own channel at `observe`, so it never records an adoption —
with single-role releases it CAN adopt (its lamad matched every appliesTo tonight); flipping it to `apply` closes the
adopt-before-author wedge for publishing over an earned head (`runtime-steward-adoption-of-fleet-cut-release.md`).

DELTA 2026-10-04 (GREEN preserved; household proof only, unmeasured on the fleet): the coordinator sweep covered ONE installed app per
conductor, the node's own, because `update_coordinators` is addressed by cell id — every hosted person's app kept the coordinators it
was provisioned with (found when alpha conductor-4's hosted operator app issued a head delegation the current zome refuses). Storage
now sweeps every app on the bundle's DNA lineage (`happ_manager::sync_coordinators_all_apps`: boot path off readiness,
`POST /admin/coordinators/sync?allApps=true`, the release-adoption coordinator vehicle) and the rolling driver sends `--all-apps`.
Household, fork 5f4c16abe, matthew's conductor with 20 apps / 100 cells: own-app-only apply left 19 hosted apps drifted; the driver
with `--all-apps` applied 19/2/1 across three peers, drift 0 on re-check; the 100 dna/agent cell ids and the three conductor processes
unchanged; 20 swapped roles in 14.4 s against a 5 s dry run; a bundle on another lamad lineage applied nothing, 19 hosted
`dnaHashMismatch` rows non-blocking, the node's own blocking. The variant bundle differed by wasm hash only, so the proof is the
conductor's own `get_dna_definition`, not a behaviour change. Receipts: genesis/local-dev/hosted-coordinator-sweep/receipts/.
SEAMS: chain coordinator release reaches the fleet / between "the node's own app runs the new coordinator" → "a hosted person's call
is served by the new coordinator" / missing node: every lineage-matching installed app on the conductor is swept / current state:
proven on the household, owed on the fleet (the first all-apps driver run, then campaign 1.4 leg 2). Two paths still leave a hosted
app behind — an app provisioned after a coordinator-only release, and release adoption's `already_runs_target` exit:
genesis/data/timeline/backlog/hosted-app-coordinator-coverage-gaps.md.
DELTA 2026-10-04 (fleet, first all-apps driver run; green NOT re-earned on the fleet): edge #1537 rolled the all-apps storage to
all seven alpha peers; DNA #1482 ran the driver with `--all-apps`. adam, matthew, jessica: drift 0. james: drifted 20, applied 15,
then the roll STOPPED: hosted app `elohim-conductor-3-f3f0cc` answered `CellMissing` on all five roles, and the driver read a hosted
app's error as a failed peer, so gertrude, susan and eve were never reached (`COORDSWAP: INCOMPLETE (driver rc=1)`, warn-only, build
SUCCESS). The operator's hosted app on conductor-4 is behind james in the order and is unchanged. Driver fix: in an all-apps report
only the peer's own app (`primaryAppId`) stops the roll; a hosted app's errors are named on the peer's row (`updated-with-unhealed`),
drift left after apply must not exceed the roles the apply named as failed, and the run ends rc 5 / `COORDSWAP: UNHEALED` so it is
not read as clean. `scripts/ci/fleet-coordswap.test.sh` covers both JSON engines. Owed: the second driver run reaching the last
three peers; why that app's cells are missing (not investigated); a storage-side skip row for an app the conductor is not running.
DELTA 2026-10-04b (fleet, second all-apps driver run, DNA #1483 on 616768fb0; green NOT re-earned): the roll reached all seven
peers (`ROLLOUT REACHED EVERY PEER, HOSTED APPS UNHEALED`, `COORDSWAP: UNHEALED`). adam, matthew, jessica: drift 0. james: applied 0,
5 roles left (`elohim-conductor-3-f3f0cc`). gertrude (conductor-4): applied 30, 31 roles left across 11 hosted apps. susan: applied
27, 21 left across 7 apps. eve: applied 14, 50 left across 13 apps. Every one of the 107 unhealed roles is `update_coordinators
failed ... CellMissing`; 32 hosted apps in all, most with exactly three roles missing. The operator's hosted app
`elohim-conductor-4-927dff` is NOT among gertrude's unhealed rows, so it was swapped or already current; the log does not say
which, and campaign 1.4 leg 2 (a delegation the current zome accepts) is the acceptance. Owed: why list_apps reports provisioned
cells the conductor does not hold on 32 apps (genesis/data/timeline/backlog/hosted-app-coordinator-coverage-gaps.md); a per-app
`applied` row in the driver's output so a named app's outcome is readable from the log.
DELTA 2026-10-04c (fleet, reported by the Che workspace's probe, not re-read here): after DNA #1483 the operator's hosted app
`elohim-conductor-4-927dff` runs the node's own lamad and mishpat coordinators, and a delegation it then issued carries the issuance
hash and the device binding the current zome requires; the 2026-10-04 refusal (`legacy grant cannot authorize a new publication`)
is gone. Eleven other hosted apps on conductor-4 are still on older lamad coordinators (the `CellMissing` set, backlog gap 3).
DELTA 2026-10-05 (GREEN preserved; gate-proven, unmeasured on any mesh): branch `fix/coordinator-acceptance-contract`. The content_store
coordinator states its statement contract (which head-delegation forms and acceptance domains it issues, accepts for a new act, honors in
history) through one extern, pinned by `statement-contract.lock.json`; the legacy-grant refusal is decided from that table and reads
`issuer-behind` with both forms. Storage sweeps the node's own app first and holds every hosted app back when it does not take the bundle
cleanly, keeps the last applied bundle, and runs a standing pass that sweeps newly installed apps and publishes pending roles as aggregates
(backlog gap 1 closed in code). Zome 136 tests, wasm built; `just gate elohim-storage` 4298 passed. Mesh receipt owed: preflight REFUSED
on this workspace because the pinned fork conductor (5f4c16abe) is not built here; probe in
genesis/data/timeline/backlog/coordinator-acceptance-tightening-contract.md.
DELTA 2026-10-05b (GREEN preserved; landed on dev WITHOUT the household receipt, at the operator's direction): shem's preflight
refused on a stale storage binary and lamad wasm and the rebuilds were not run, so none of the handoff's five household steps was
taken. The first fleet read after the roll is therefore the first measurement: own app first in each peer's report, `pendingRoles`
on conductor diagnostics, and the 32 `CellMissing` hosted apps not tripping `primary_not_healthy`.
DELTA 2026-10-05c (GREEN preserved; household receipt taken on shem, replaces 05b's "without the receipt"; unmeasured on the fleet):
fork 5f4c16abe, storage built from 71917d34c, household launched on the pre-branch bundle so every app started behind. (1) Dry run of
the branch bundle, all apps: 20/2/1 apps drifted on matthew/jessica/james, `primaryHealthy` absent, the contract read reports
`extern_absent` against the old coordinator. (2) The driver with `--all-apps` applied 20/2/1 in 3m36s; re-check drift 0, `pendingCount`
0, the own app first, `statementContract` six rows; conductor diagnostics shows `coordinators.pendingRoles: 0` and no app id.
(3) A person hosted after the apply was provisioned on the old lamad coordinator (`drifted` on lamad); the next standing pass, 300 s,
swept it with the kept bundle and the dry run reads drift 0 — backlog gap 1's probe passes. (4) Canary, a bundle on another lamad
lineage applied to matthew: the own app refused `dnaHashMismatch`, `primaryHealthy: false`, all 20 hosted apps skipped
`primary_not_healthy`, 21 blocking errors, nothing changed, the kept bundle unchanged. (5) james's storage restarted with no policy
file logged the built-in policy warning and registered all four signal subscribers. Not taken: the `issuer-behind` refusal (unit
tests only). Receipts: genesis/local-dev/coordinator-acceptance-contract/receipts/.
DELTA 2026-10-05d (fleet, first read of the acceptance contract; green NOT re-earned): edge #1543 rolled alpha to 9bd46744 and
conductor diagnostics carries `coordinators` on both doorways, but `observed: false` and `elohim_coordinator_last_pass_timestamp_seconds`
0 on all seven peers 100 minutes on: storage beside an external conductor has no boot bundle, and a bundle was recorded only after an
apply, which the driver never sends to a peer its pre-check finds current. A sweep showing the own app already runs the bundle now
records it (5cc1115d4; household: matthew's kept bundle removed, a dry run alone re-recorded it). The 32 `CellMissing` hosted apps did
not trip `primary_not_healthy` (no such line on any peer). DNA #1484–#1486 ended `COORDSWAP: INCOMPLETE` short of eve — rc 141 from
`printf | head -n1` under pipefail on a report larger than a pipe buffer, then an empty reply from susan; with 3f73f504e DNA #1487
reached all seven: adam, matthew, jessica current; james 5, gertrude 31, susan 21, eve 51 roles `UNHEALED`, all `CellMissing`
(backlog gap 3, unchanged). Owed: the read after 5cc1115d4 rolls and the next driver run (`observed: true`, a bundle kept on every
peer); why susan answered an empty reply at ~12:40Z (storage logged `database is locked` and a closed conductor websocket at 12:26Z).

DELTA 2026-12-12 (F5, release reader): Two native `epr flow changelog` reads of the landed searchContent delivery at `501687db3` yielded identical bytes, one fulfilled commitment and one task-report. The base-exclusive range omitted the delivery and the reader refused an unpublished tip. The acceptance-reconciliation profile passed all 5 scenarios (42 steps). Receipts are in `genesis/a2o/reports/recovery/f5-changelog/`. Publication of all four tools and separate test and publish results are still open.

DELTA 2026-12-12 (native tooling F5). The witness codec reads the schema actions `work` and `deliver-service`, and the generated TypeScript binding exposes both. The flow store persisted and reopened the two actions with distinct CIDs and the same three wall-seconds in the regression fixture. Review tallies stay at zero for both actions. The fixture failed on the prior six-verb reader and passed with the extended vocabulary.

DELTA 2026-12-18 (row 265). The signed version supplies the builder exclusion. Household probe `release-soak-probe-1797569793387` counted two and excluded one. Stations 1–3 passed and the reader measured 1/1, with earned declaration blocked on the fixture's device mandate (report `20261218T045036Z-d9905ec0`).

DELTA 2026-12-20 (private F5). Brit 0.4.3 and EPR with bin-launch passed fresh-store retrieval. Shem independently fetched both EPR artifacts in note 9889. All 97 chunks yielded matching file hashes. Two EPR builds labelled 0.3.3 differ in conformance-copy support, so check the CID. The deprecated Rakia alias lacks a separate release proof. Reproducibility, channel authority and adoption remain open.

DELTA 2026-12-20 (private F5, producer receipts). At 207876409 the gate and 49 CLI integration tests passed for Ark. Shem independently matched its 23272064 bytes and the Brit 0.4.3 release closure. The publisher refused a changed EPR slot. The original producer methods and archived bytes yielded the same executable CIDs across both devices. Release keys include the method even when executable bytes agree. Eight release tests passed. No production channel moved.

DELTA 2026-12-21 (ThinkPad F5, 5b674bd4). The C changelog reproduced from 7d3fbb82..01fa7160. Both private release suites passed (10 tests). Brit 0.4.3 at 8cc1150d passed CI 50531610642 and fresh retrieval matched all four archived binaries. Its source lacks a matching fulfilment and independent build reproducibility remains unmeasured. Hold adoption because the released reader classifies an extended future frame as unverifiable before checking its epoch. See ThinkPad genesis/a2o/reports/recovery/thinkpad-batch2/{frame,private,archived-check}.

DELTA 2026-12-22 (F5, a device follows ark). The workspace device declares `bin:ark`, and `ark --version` names its source commit, which the store checks. In a disposable store a real ark was refused under another commit, landed by `bootstrap`, followed to the next source commit, pinned and launched. The supervisor starts the device's release; when a new ark, or a child that was ready before, does not come up, the ark before it runs again from a kept copy of its bytes and the row reads `fell-back`, also when the restart itself is killed while it waits (63 supervise stories pass). A landing registers the ark it built. The elohim workspace now builds at the declared C baseline, which an offer to siblings needs; no sibling has drawn an ark yet. No live device has followed ark.

DELTA 2026-12-30 (Previous-on-death, isolated ThinkPad). The real Ark and two disposable EPR peers exchanged for 129.359 seconds, from (3, 1) to (8, 6). After a separate candidate died at readiness and another failed to start, the incumbent peer and Ark retained their process identities and the incumbent pair advanced from (10, 12) to (11, 13). The store refused a failed trial and preserved a concurrent landing in two independent tests. The live installation stayed unchanged.

DELTA 2026-12-30 (isolated ThinkPad). The peer timer installed a fixture Ark and verified the replacement in 92.52 seconds. Four supervisor tests passed, including failure before startup, death after starting a child, and no ready child. The session worker installed EPR after 126.505 seconds of live exchange. An early timer raced Ark while its restart was still pending, so the updater now defers judgment while the restart receipt is outstanding. The supervised upgrade story took two blind reads (correctness, interpretability, preference counts 1/2/0 then 0/2/0, READY). All five findings were addressed, including who discovers releases and how existing sessions keep their pins.

DELTA 2026-12-30 (F5 and session arrival, isolated ThinkPad). At 0c05c7795 the timer promoted EPR after 128.091 seconds of exchange. An early look deferred until Ark finished the 60-second restart, then confirmed the serving executable with zero failures. The Ark timer confirmed takeover again in 80.37 seconds. Restart rows use the shared arrival path, so read them with the updater receipt to identify timer runs. After review, status distinguished current from the last look and no longer suggested reinstalling current. Both arrival fixtures pinned the old release while the worker was busy and kept that pin after promotion. The supervised trial exchanged for 142.238 seconds and the first arrival created no trial receipt. The live Ark stayed at PID 1793412 because its external binary and loaded policy lack an exact restoration path.

DELTA 2026-12-30 (Shem review). An explicitly stopped Ark left a record on disk. The isolated session worker installed the update without a trial and kept Ark stopped and the old session pinned (74.87 seconds). Fourteen updater integration tests passed, including a sibling admitted after polling stopped. A published descendant supersedes the cached roster. A damaged promotion journal remains in place and reports the attempted recovery and last run (40 focused tests passed).
