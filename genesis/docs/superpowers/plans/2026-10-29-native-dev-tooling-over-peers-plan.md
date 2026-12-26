---
title: "Native developer CI/CD over peers — the plan that subsumes GitHub, Nexus, Harbor and Jenkins"
id: native-dev-tooling-over-peers-plan
status: active
class: process-meta
date: 2026-10-29
steward: human:matthew
author: "Claude (fork of the overnight integration-capacity shift), at the operator's direction"
serves: [push-delivers-within-budget, sprint-lands-each-closure-once, push-gate-pays-once, workspace-device-arrival, devices-share-one-berth, build-earns-reach-by-attestation]
refines: closure-keyed-landing-plane-design
tags: [rakia, brit, lvi, epr-peer, berth, ark, onboarding, native-ci, scaffold]
cites:
  - "closure-keyed-landing-plane-design | the design whose slices this plan sequences into the concern table (build, attest, reuse, carry, landing) | sha256:9156f36238a93744 | path: genesis/docs/superpowers/specs/2026-10-29-closure-keyed-landing-plane-design.md"
  - "steward-space-landing-plane-design | the steward space's Arm A/B rungs that the onboarding story (fork an lvi workspace, join, carry jobs) graduates through | sha256:53718b5898db3b15 | path: genesis/docs/superpowers/specs/2026-10-27-steward-space-landing-plane-design.md"
  - "restart-to-connected-sprint-plan-20261026 | the prior sprint on arriving as a device and reconnecting peers — the reliability floor this plan assumes | sha256:d2c664288eedeaed | path: genesis/docs/superpowers/sprints/2026-10-26-restart-to-connected-sprint-plan.md"
  - genesis/research/integration-capacity-grounding-2026-10-29.md
  - elohim/rakia/docs/plans/README.md
  - elohim/rakia/docs/plans/stage-2-canopy.md
  - elohim/rakia/docs/specs/2026-04-27-rakia-as-brit-attestation-executor-design.md
  - elohim/lvi/docs/specs/2026-10-10-workspace-arrival-as-declared-device.md
  - "native-dev-plane-one-derivation-earned-reach-design | the 2026-11-04 design pass whose rulings §6 applies to the concern table | sha256:024a89c3dba2699f | path: genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md"
---

# Native developer CI/CD over peers — scaffold

> **Operator ruling (2026-10-29).** "Whatever we can do to improve the elohim native developer CI/CD
> design over peers to subsume github, nexus, harbor, jenkins.. is worth doing now regardless of when
> I can supply the compute. We should master this rather than throwing hardware at a problem that
> would just benefit from more elegant peer utilization of compute."
>
> **The finish line, in the operator's words.** "Onboarding a new dev with one workstation natively
> (brit, lvi, peer): they could just fork a lvi workspace, and they join the cluster, and are
> available to run integration jobs if they leave their peer on in the network."
>
> **Why that is the finish line, in the operator's words (2026-12-22).** "when we make this new way of care
> possible for ourselves, we can open the door to another dev to invite them into this way of not just
> building, but of a vision of being, we widen the door when the constitutional aggreement becomes diverse
> enough to build a system that begins to satisfy those previously hidden primitives of life for everyone
> that grows, digs, cares, and attends, to an abundant life of love, grace, mercy, and justice."

So the order is: a way of working that cares for the people in it, then one other person invited into it,
then a door that widens as the agreement does. The stations below build the first. They are finished when
someone else could walk in, and fast gates are only a means to that. Row 13 is where the door is, and
today the only real person behind it is the steward.

This is a scaffold: every row below states what is wired today with the file that proves it, the
target shape, the slice that moves it (the design's S-ids, the steward-space spec's A-ids, or rakia's
own stage sprints), the habit it serves and the gate that proves it. Rows marked `pending` have no
slice text yet and take shape as the sprints settle. Nothing here is a new register: the habits,
`@concern:` tags and gates are the four artifacts CLAUDE.md names.

## 1. The concern table

| # | Concern | Wired today (proof) | Target | Slice | Habit | Status |
|---|---|---|---|---|---|---|
| 1 | **Build declaration** (the pom) | `build-manifest.json` × 21, validated by `elohim/rakia/schemas/v1/build-manifest.schema.json`; typed `run` kinds (cargo, root-just, attested), declared `inputs.sources`, `cargo.env` caps; read by `gate-runner.mjs` and `graph-walker.mjs` | Every step declares the inputs its closure key hashes, and the derivation script reads the manifest, never a Jenkinsfile | design S1a (closure-input-digest reads declared sources + COPY set); rakia Stage 1 sprint 2 | push-gate-pays-once | Partly wired, 2026-11-25: the manifests, typed `run` kinds and declared sources are read by the runner; the read sets of the large gates are still wider than what they read (the Edge storage step watches all of `elohim/sdk/**`, so one hook test selected a fleet roll). A narrowed Edge source list is written as a proposal and applied nowhere. (backlog row 94; `genesis/docs/superpowers/specs/evidence/2026-11-25-edge-sdk-reads/README.md`; `genesis/docs/superpowers/specs/evidence/2026-11-24-gate-attestation/key-closure-gaps.md`) |
| 2 | **Build execution** | Jenkinsfiles, imperative (edge 195 KB at the CPS cliff); local gates via `run-local-gate.sh` | `rakia build` executes a manifest's steps; a Jenkinsfile stage is `sh 'rakia build <step>'` | rakia Stage 1 sprint 5 | push-delivers-within-budget | Not started, 2026-11-25: Jenkinsfiles and `run-local-gate.sh` still execute every build; nothing in the journal or the backlog since 2026-11-23 runs a step through `rakia build`. (`genesis/docs/superpowers/sprints/2026-11-23-f4-ask/journal.md`, Edge #1924) |
| 3 | **Change detection and selection** | `rakia affected` / `plan` / `ci` / `baseline` (binary installed); brit/gix change detection; baselines as git notes-refs | Unchanged: this is already native; the orchestrator's already-built filter keys on closures (S3b) | design S3b | push-delivers-within-budget | Wired for declared reads, 2026-11-25: gate selection resolves through `brit build affected` (station B, `5535405d4..b74f60096`). Not closed: selection, closure validity and cost are three instruments that do not read each other, and a file a gate reads without declaring does not select it (landing `cecab9d08` left eprfs unselected and dev red until `e14abce95`). The per-crate keys that would narrow selection run in shadow and decide nothing. (`1486f408`; `affa48b9`; §8 CD-* stations) |
| 4 | **Closure-keyed artifacts** | tonight: `closure-<key16>` tags + config labels on storage/doorway images, `harbor-oracle.sh` hit/miss | DNA pack keyed and re-tagged (S2c); app bundle keyed; one derivation per step | design S1a, S2c | push-delivers-within-budget | Partly wired, 2026-11-25: `epr` and `bin-launch` are keyed by a build-input view and published by every eprfs gate (`72e84ae8b`, `a6a1e64c`, `4498b939`); storage and doorway images carry `closure-<key16>` tags. The DNA pack and the app bundle are not keyed. Two producers do not yet agree on one output: shem's and ethosengine's builds of the same epr sources have different output CIDs. (backlog row 96) |
| 5 | **Artifact custody** (Harbor, Nexus) | Harbor by tag with `imagePullPolicy: Always`; cargo `elohim` registry on Nexus (`elohim-epr`, `epr-rea`, eprfs family 0.3.1; pre-push version-collision precheck) | Harbor and Nexus behind rakia `Registry::has_artifact` by digest; the bundle carrier (≤1 MiB CIDv1 chunks named by a manifest entry) as dataplane custody for images, crates and packages — source of truth per the design §3 minted #3: class B2, identity = the artifact digest, closure tag a secondary index, `node_registry` `CustodianAssignment` the existing entry type for custody once it leaves Harbor | design A7b/S3a; rakia executor spec §4.2 | sprint-lands-each-closure-once | Partly wired, 2026-11-25: the peer store serves `epr` and `bin-launch` by content address between devices (101 and 9 chunks drawn by a third device, row 96). Harbor and Nexus are not behind it: images still deploy by tag and the Edge roll of 2026-11-24 went through Jenkins (#1924). Two builds of the same source give different bytes, so a second producer cannot confirm the first by rebuilding. (backlog row 96; journal 24 Nov) |
| 6 | **Attestation** | brit local `recordEvidence` (private notes, never pushed); Jenkins `brit-helper.sh attest` wired but inert | One writer per device at harvest time: brit `ci:<pipeline>` notes from Jenkins's archived graph, `inputs_hash` = closure, `output_cid` = digest; the inert Jenkins arm deleted | design S2d' | push-delivers-within-budget | Partly wired, 2026-11-25: gate verdicts cross between devices and a sibling's green is reused (landing `ac4df62d7`, the F4-ask Verify); harvested CI notes are published, with a 30-day hold declared and not enforced (`55877261`); a shadow enrichment verb re-executes against a named verdict (`e0079926`, `293518b7`), and nothing reads its record. The design that makes a verdict an attestation on an artifact is drafted for the steward's ruling, with his four answers quoted. (`cd8ac1b6`; `6365a492`) |
| 7 | **Evidence reuse across devices** | A8 sibling verdict (`gate-runner.mjs:463-486`), closure keys equal on both devices (D4); live two-device receipt owed; `GATE_EVIDENCE=reuse` 5,757 s → 56 s locally | First `independence: sibling` row on a real push; eprfs/orchestrator keys hit after the corpus split | design S2a, S2b | push-gate-pays-once | Working between one steward's devices, 2026-11-25: a sibling's green stands in for a local run (landing 39 on 2026-11-21; on 2026-11-23 the push of `b8f60c283` printed `independence: sibling` for eprfs and orchestrator-tree). Two leaks are measured and not cured: a governance-changing push refuses a sibling's verdict for every gate (15 of 16 enrolled gates were refused only by that fence), and 16 gates are keyed on the whole commit tree. A verdict's displayed date is that of an unrelated checkout's head (backlog row 97; no decision reads it). (journal 24 Nov; §8 Fence-scope) |
| 8 | **Carried gates** (peer runs the job) | `just measure` rung H on jessica (12–15 s guest work); rakia executor source on the pin, unbuilt; `ark task run` never run here | A gate neither device paid is claimed by the device whose own ram-guard/io-guard lines admit it, run under `ark task run` in its envelope, verdict folded back; requester waits 0 s when no carrier is present | design S3a; measure-runs-on-a-peer rung A | sprint-lands-each-closure-once, measure-runs-on-a-peer | Used across devices, not yet unattended, 2026-11-25: a hand-over posts the misses; a second device took two (`eprfs`, `orchestrator-tree`) and the lander read its greens (F4-ask Verify, 2026-11-23); the carry claim, the lander's bounded wait and the miss settling are on dev (`4128e8a5`, `216648b7`, `89081e69`, `757534e9`), the lander wait defaulting to `shadow`. On 2026-11-25 ethosengine took a posted miss for `eprfs-live-corpus` and shem read the green from its fold. Nothing takes a miss without a session told: the injector is on dev and wired nowhere (`d661e6b2`). No landing's large gates went through it by default. (journal 24 to 25 Nov; §8 F4-ask-unattended) |
| 9 | **Landing** (GitHub's role) | pre-push claims `dev-integration` before gates and holds it through them (p90 3,321 s); GitHub ref is the CAS | Phase V gates holding nothing; Phase L holds the lease for a 600 s CAS window; intents are atoms; a silent sibling is overridden by rule; GitHub keeps only the final compare-and-swap | design S1b (A9) | sprint-lands-each-closure-once | Partly wired, 2026-11-25: dev landings are `brit push` on brit 0.3.4 (four landings; the longest hook 26 minutes; the git exception retired, `410df173`, backlog row 99). The lease is claimed after the gates, in Phase L, and released at settle; its hold time was not measured over ten landings, and a hand-over `self/` ref is seconds-only. The forge still holds the compare-and-set and the submodules, and a sibling that is heard and never acknowledges blocks the lease (rows 90, 91). (`8e2cb4c5`; `40418e53`; §8 F3, F3-transport) |
| 10 | **Jenkins's role** | the only dispatcher, builder, deployer and (nominal) attester | Witness and one builder among many: dispatches, builds what no device carried, never judges policy, never reads a lease | design §2; steward-space A10 (deferred until `runtime-death-witnessed` is green) | push-delivers-within-budget | Not started, 2026-11-25: Jenkins still dispatches, builds and deploys (Edge #1924, the roll of 2026-11-24, dispatched by a push tag), and no gate prints whether Jenkins holds a green for a closure. Its harvested CI notes are now published, a first step toward a witness. (`55877261`; journal 24 Nov; §8 CD-jenkins-shadow) |
| 11 | **Tool distribution** (brit, epr, launchers) | device bin store: `brit` on PATH is `bin-launch` → content-addressed release (head `bafyreiai7…`); `epr device arrive` reinstalls launchers from `current` (R1) | Releases published to and admitted from the dataplane, not GitHub; auto-update exercised on both devices | restart-to-connected R1/R2; backlog "brit handoff" | workspace-device-arrival | Working once, 2026-11-25: a third device with no cargo pool fetched `epr` and `bin-launch` from a sibling's published release, landed it and ran a daemon on it, with no build (reported by the ThinkPad session, not re-run on shem). Not cured: `just status device` there reads degraded after a correct restart; a release does not state the payload formats it opens, so a device may land an epr that refuses its store; brit still publishes through the forge's release workflow. (backlog row 96; `4498b939`; §8 F5) |
| 12 | **Device arrival and the daemon** | `just status device` nine lines; `epr peer serve` not yet supervised; a Che restart cost six manual steps (2026-10-25) | `epr device arrive` is one step to latest and connected; the daemon is an ark `processes[]` child, death-witnessed, relay-independent | steward-space A4; restart-to-connected R3/R4 | workspace-device-arrival, devices-share-one-berth | Partly wired, 2026-11-25: `just status device` reads a peer-rules line (`b92c4aff`), a session no longer starts on an `EPR_BIN` older than the head (`7d37d74f`, `834ed61d`), the arrival hook stops itself at 20 s (`6fdabec5`), and the supervisor restarts the daemon. The supervisor itself stopped on shem once with no witness and no restart, and two daemons stayed connected to the relay for nine hours exchanging nothing while nothing noticed. (backlog rows 87, 88, 93) |
| 13 | **Onboarding a second principal** | roster rows travel by git; `epr actor device enroll \| authorize \| bind`; only `human:matthew` is real, every other human a fixture | Fork an lvi workspace → enrol → the device's head folds on the steward space → its verdicts count as an independent lineage at `trusted` | lvi `DevspaceSeed`; steward-space S2 (collective space, `binds-signer`) | workspace-device-arrival | Not started, 2026-11-25: only `human:matthew` is real. The F6-probe offered one green verdict for graduation on 2026-11-23 and was refused at its first check (the brit signer binds to no `agent_cid`) and again at k=1. (§8 F6-probe, F6-standing-local) |
| 14 | **Dispatch at community reach** | eprfs-peer over iroh inside one steward's grant | claim / dispatch / result over storage's libp2p swarm for closures already attested at `trusted`; `rakia-peer` crate | rakia Stage 2 (Canopy) | — | Not started, 2026-11-25: no claim, dispatch or result crosses outside one steward's grant; no `rakia-peer` crate was found in this reading. (§8 F6 and after) |
| 15 | **Compute as contribution** | berth leases as ephemeral observations; `delegates-compute` mishpat commitment exists for a second principal | A carried gate is a `Commitment{Produce}` with the carrier's envelope as its bound; recognized through the same REA events as content; stewarded, never free-riding in either direction | design §3 minted 5; rakia Stage 3 (shefa) | — | Not started, 2026-11-25: carrying is used between one steward's own devices, and nothing read here records a carrier's envelope as a commitment's bound; the `delegates-compute` commitment exists for a second principal only. (§8 F4; journal 24 Nov) |
| 16 | **Capacity read natively** | tonight: cost vector on every cycle row, ledger union, berth fold and reap, the stage-wallclock sensor alive | Each device's carrying-capacity vector declared once in its ark RuntimeManifest and read by dispatch; `Envelope::demand` beside `bound` | design S1c, S4 | push-gate-pays-once, conductor-capacity-represented | Measuring half wired, 2026-11-25: every gate step writes one reading row with its own seconds, the pre-push legs write one row each, and a native report folds them three ways (`9044d536`, `e0e9df7d`, `4cc35831`, `b29b8555`). Per-crate cost is not recorded: the per-crate verdicts run in shadow and no longer imply measured per-crate seconds (`affa48b9`, `e895c96a`). Nothing about capacity crosses between devices, and no dispatch reads a capacity vector (`berth room cargo`, 2026-11-21). |

## 2. Ease of operation — the moments, and what each should cost

| Moment | Today (measured) | Target | Proof |
|---|---|---|---|
| Arrive after a restart | six manual steps (2026-10-25); launchers wiped with `/opt/rust/cargo/bin` | `epr device arrive`, one command, no cargo | `just status device` all ok after `kill -9` + restart |
| Run the gate for what I touched | `just gate` (serial; storage 642–2,613 s; holds `dev-integration` throughout) | same verb; pays once per closure; holds nothing; a sibling or carrier may have paid already | gate-cycle rows with `independence: sibling` / `carried` |
| Land on dev | push, lease held through gates, ref-lock rejections after long windows | push → intent → CAS window ≤ 120 s p90 | berth fold in `berth status` |
| Validate a feature branch | PR + `[edge:gate-only]` tag (until tonight) | any branch off dev/main: gates + local builds, publishes nothing, by rule | `non-dev-publishes-nothing.test.mjs`; `oras repo tags` unchanged |
| Know what it cost | seconds only; p90 from a fragmented ledger | cpu / rss / throttle / io on every row; one union | the five `--env` slots on a cycle row |
| Add a device | enrol + bind + populate the bin store by hand | fork a workspace, enrol, serve | the second device's head folds within one `fold` |

## 3. Sequence

1. Sprint 1 (in flight): rows 4, 16 (α, γ landing tonight); row 9 (β) handed to the morning.
2. Sprint 2 (re-ranked 2026-11-01, §5): first the hit-rate preconditions (reuse that holds), then row 5's store design pass with I1–I7 as its acceptance tests and its first slice between two of this person's workspaces; rows 7 (S2a receipt), 4 (S2c DNA), 6 (S2d' attestation on the device) and 12 (A4 supervised daemon) ride beside it.
3. Sprint 3: rows 7 (S2b corpus split), 3 (S3b), 8 (S3a the carry), 5 (A7b bundle custody as the carry's carrier).
4. Sprint 4: rows 16 (S4 demand), 11 (brit off GitHub), 13 (second principal).
5. Rakia Stage 1 sprint 5–6 (rows 2, 6) run beside sprints 2–3: `rakia build` is what lets a Jenkinsfile stage become one line.
6. Rakia Stage 2 (rows 14, 15) after a second principal exists.

## 4. Open questions (fill as they settle)

- Row 2: does `rakia build` execute the manifest's `run` kinds directly, or shell to `run-local-gate.sh` first (reuse the recipe, replace the walker)?
- Row 5: which artifact class leaves Harbor first — images (already closure-tagged) or crates (already on a native registry)?
- Row 11: what signs a brit release on the dataplane, and what admits it on a device that has never seen GitHub?
- Row 13: the acceptor set for a second principal's first verdict (D5's three gaps: `binds-signer`, signer admission, signature verification).
- Row 15: the REA event shape for a carried gate when the carrier and requester are the same principal (today) vs two (later).
- Hardware: the media PC (Ryzen 5, 16 GB, no TLC drive yet) can carry one storage gate at a time once the pool has a drive; until then it is a sibling-verdict peer. The laptop likewise. Neither is a Jenkins agent.

## 5. Reconciliation 2026-11-01 — the store's gaps and sccache's traps

> **Operator direction (2026-11-01).** The next sprint fills the artifact store's gaps and is
> positioned so the failures that made sccache a blocker cannot recur: "we want to avoid the bugs that
> caused sccache to become a blocker to our development when we implement our store." The ranked rows
> live in [the workspace-discipline cluster](epr:arch-workspace-discipline-backlog), rows 71–77.

**What this sprint makes shareable.** The landing-queue sprint (row 9) makes *verdicts* shareable and
the landing order safe. It does not move *bytes*. Moving bytes between workspaces is row 5: the
elohim-native store (whole derivation keyed by gate closure, a brit `build put --output <bafkrei>`
record, bytes in the eprfs tier store, reach under a `custody-blob` pledge born `self`, REA
Produce/Use/Consume). It is not sccache with another backend.

**sccache's failures as acceptance criteria for row 5** (sources: [sccache-garage-harden](epr:sccache-garage-harden), the CI anti-patterns museum row 5):

| # | Invariant | The sccache failure it closes |
|---|---|---|
| I1 | A cache fault is never build output: every draw ends `hit(verified bytes)`, `miss` or `unavailable(why)`; bytes are CID-checked on read and only a hit reaches the consumer | an S3 404 fed into rustc's stdin probe as null bytes ("unclosed delimiter") |
| I2 | Empty is cold, never broken: no sentinel or init object exists | a bucket wipe removed `.sccache_check` and *caused* the symptom |
| I3 | Poison cannot persist: one key class (closure → output CID through a signed record); a bad record is superseded | probe entries survived `SCCACHE_RECACHE`; heals were a key DELETE or a full repave |
| I4 | The store is always optional: absent, slow, uncredentialed or emptied means build locally and print why | `RUSTC_WRAPPER` set on binary presence; a dead Garage key and the 2026-08-23 metadata loss failed builds |
| I5 | No wrapper on the compile path: artifact grain sits above rustc | ~1.7% of compiles failed to spawn the wrapper (ENOENT) under parallel load |
| I6 | A hit names its signer and closure; reach widens only on converging independent derivations | a CID proves the bytes, not that they are a correct build — sccache had no answer |
| I7 | Every draw is a flow event; hit rate and fetch-vs-rebuild time are measured | failures were invisible (optimistic success) and re-diagnosed each time |

Tests owed before slice 1: wipe the store, corrupt one blob, kill a fetch midway, revoke the
credential. Each must give byte-identical output and a printed reason.

**Gaps to close first** (the arc's own critics, plan `pasted-content-id-3a40-are-some-virtual-nova`
§ Staged): the custody pledge does not reach the tier store; the Mishpat `Commitment` payload is
confused with the elohim-DNA REA `Commitment`; slice 1's first act PUTs to a server the device may
not run (a local-first refusal); brit signer, `computed_by` and `agent_cid` are unjoined namespaces;
the 454 MB storage binary exceeds the 64 MiB frame and the tier door has no `serve-blob` Use writer.
Also A7b: a sibling's commit objects are absent from the local odb.

**Hit-rate preconditions** (a fast store with a near-zero hit rate is still slow): no gate writes a
tracked file (the eprfs gate appends to `.claude/data/architecture-findings.jsonl` today); one
`// gate-reads:` must not mask a walk in the same function; undeclared inputs refuse in seconds; eprfs
leaves tree scope (12 unresolved reads after S1). Cluster rows 73, 76 and 74.
**Met 2026-11-03/04.** Rows 73, 74, 76 and 80 are closed. eprfs keys on paths: 222 reads, its
governance walk named as `**/.epr-meta`. A clean-worktree reuse was measured at 35 min 32 s, then
22 s. Thirteen more cargo gates are enrolled for reuse. The oracle again plans dependents with
sibling worktrees present (row 81; rakia#3, brit#4/#5). Baseline detail: spec
native-dev-plane-one-derivation-earned-reach §11.

**Requests and offers (rows 8 and 15).** A landing intent is already a ValueFlows `Intent` its
pusher fulfils; `just measure` sends a stage to a named provider under a grant. A market adds a job
published as a provider-less Intent, capacity offered as Intents, a match as a `Commitment`, and
completion as Produce plus Use, with the result's reach widening as independent derivations
converge (I6). Trust prices it: own devices reuse cheaply, a stranger's output pays a re-derivation
premium. Shefa's requests and offers are the home. Cluster row 77, after row 5 holds.

**Throughput.** Above 64 MB, elohim-storage already erasure-codes blobs (RS 4+3) and `blob_swarm`
spreads shard fetches across holders, so committed holders add their upload for large derivations
and any four of seven shards rebuild (the slow peer is skipped). Compile-unit objects gain nothing
from sharding; between two workspaces on one cluster, locality and hashing dominate.

## 6. Reconciliation 2026-11-04 — one derivation, earned reach

> **Operator direction (2026-11-04).** A design pass from the primitives (epr, eprfs, `.epr-meta`) to
> brit and rakia, before returning to row 5. "Native" means the integration and build queues live
> between peers. Jenkins is a participant, and external runners are mirrors or peers, never
> bottlenecks. Builds graduate through the social-reach primitives. Spend is revealed by epr-rea, and
> deliverables are derived from mishpat. Wall-clock removed from push → landed breaks ties, aimed at
> the prize.

The rulings and their evidence are in
[the native dev plane design](epr:native-dev-plane-one-derivation-earned-reach-design). Where a row
above disagrees with this section, this section governs.

- **Row 1.** Each manifest step declares a `TreeView` (sources, audited gate-reads, gitlinks) and a
  method descriptor (recipe, toolchain, env). The projected view is both the key and the sparse
  checkout (D2).
- **Row 2.** `ark task run` is the only executor. A Jenkinsfile stage becomes `ark task run <method>`.
  rakia Stage 1's executor sprint retires (D8).
- **Row 3.** "Wired" was overstated: reuse goes dark without the deprecated `rakia` binary. Track B
  moves selection to `brit build affected`.
- **Row 4.** Closure-keyed artifacts become `DerivationRecord`s keyed (method CID, projected root).
- **Row 5.** The record is `DerivationRecord`. Cache bytes are a local `custody-blob` pledge (B, born
  `self`). For release custody inspect the Lamad DNA's `CustodianCommitment`, `BlobToManifest`,
  `ShardManifest` and `ManifestToShardLocations`. `node_registry::CustodianAssignment` is struck. Slice 1 starts with a **local** tier put
  (track E). The spec's §10 adds eight requirements to I1–I7 (D6).
- **Row 6.** One `DerivationRecord` per device, signed by the brit signer. brit notes carry records.
  The Jenkins attest arm is deleted, not adapted (D1, track C).
- **Row 7.** `gate-verdict@1` carries record bytes. The two-device receipt is join F1r, labelled
  `independence: sibling` and never counted toward reach (D4).
- **Row 8.** The eprfs-peer carry is the only offload path, and its result is `basis: UnderGrant`.
  `just measure` is re-plumbed onto it and the `feedback_signal` path retires. The carry needs source
  materialization by projected view, not output custody (D9, join F4).
- **Row 9.** The steward-space signed `dev` head is the landing record. A silent sibling cannot block a
  landing. The head is a set of tips, so a partitioned double landing keeps both tips durably until a
  merge containing both lands. The forge mirror only fast-forwards and halts while a fork stands. The
  receipt includes that interleaving (D3, riding S1b).
- **Row 10.** Jenkins is an R2 carrier and witness under a `delegates-compute` grant. Its records stay
  `self`.
- **Row 11.** brit, epr, rakia and ark publish as `release-manifest` channel heads. One admission rule
  covers every tool, including the verifier itself.
- **Row 13.** Struck: "the device's verdicts count as an independent lineage". Instead, after a
  cross-signed signer → `agent_cid` binding and standing in the space, the *principal's* records count
  at `trusted`.
- **Row 14.** The record is `DerivationRecord`. "rakia names, the tier serves", which supersedes
  steward-space §5.1's "Rakia serves".
- **Row 15.** Same-principal carrying is provider = receiver = `human:matthew`. `Work` is added to
  `ReaVerb`. Gate cost moves from `--env` slots to `Use` quantities. Changelogs, trailers and DELTAs
  become projections over fulfilled commitments.
- **Row 16.** Add the missing liquidity facts as folded measures: refusal rate by guard axis, lease-hold
  p90, and availability history. Liquidity feeds carry admission, never reach.

**Sequence.** Five parallel tracks on disjoint write-sets:

- A: eprfs-core slice 4 (`project_view`). This is foundational.
- B: the gate oracle.
- C: the brit record (integrity).
- D: honesty gaps.
- E: the tier blob store.

Then come the joins: F1r (live sibling reuse), F2 (a sibling fetches the storage binary instead of
rebuilding), F3 (S1b with the landing CAS), F4 (carry), F5 (one release plane and deliverables as
reads), and F6 (a second principal). The prize is that two workspaces build once between them. Every
later rung widens that record and path; none replaces it.

## 7. Reconciliation 2026-11-05 — Radicle/Heartwood into the roadmap, and the artifact-store sprint handoff

> **Operator direction (2026-11-05).** Before the artifact-store sprint, read Radicle and the
> Heartwood protocol for prior-art blockers and hard-earned lessons; then ground in the epr, brit and
> rakia primitives and synthesize those lessons into this roadmap, ending with the handoff for the
> sprint's implementation plan. "The artifact store on our p2p dataplane touches the very foundations
> of the Elohim Protocol."

The survey is [Radicle / Heartwood](epr:radicle-heartwood-cross-pollination-2026-11-05) (36 claims
adversarially verified; Codex cross-family, Claude integrity and completeness reviews). The grounding
reports behind this section are kept under `genesis/local-dev/radicle-survey/` (epr/brit, rakia and
landing-plane lineage, custody lineage). §6 governs where this section is silent; where this section
and the survey's own "What this changes" list differ, this section governs, because it is adjudicated
against §10 of the design and D6, which the survey read only partly.

### 7.1 The guidestars this sprint is built from (in the authors' words)

- "A CID tells you what the bytes are. An Elohim EPR tells you what they mean, who cares for them,
  and who said they could be here" (`protocol-specification.md:29`). Bytes by CID, meaning by record.
- Three planes, one truth: control (commitments, attestations, elected heads), data (blobs, shards),
  projection (SQLite, doorway, any forge-like view), and the projection is "never the source of
  truth" (seam map §7).
- "rakia names, the tier serves" (design §3; §6 row 14). Rakia is a manifest over the dataplane,
  never a store or a registry service.
- "Which release applies is a DECLARED head, never recency" (runtime-artifacts spec); "Peers add;
  they never gate"; "Reach is the build's only trust scale" (design §1).
- "The record is evidence, never authority … an accepted record whose output bytes cannot be fetched
  is a miss" (`eprfs-core/src/derive.rs:5-7`).
- "A peer is never silently conscripted" (custody phase 3); "Custody may exist … but confers no
  authority whatsoever" (inalienable red-team); "Custody commitments are the only notarized objects"
  (swarm curve and blind custody).
- Value flows back to every steward: every put is a `Produce`, every draw a `Use`, accounted to the
  true principal (`human:matthew` on the real network) with persona, session and device as provenance
  (steward-space A5; `eprfs-peer/src/local_blob.rs`).
- The test for every move (design §0): if every external runner and the forge disappear, do two
  workspaces still integrate and build between themselves?

### 7.2 Where each Radicle lesson lands

The survey's fourteen lessons sort into four bins against §10 and D6. **The most important
correction to the survey:** its headline lesson (a push-time replica count is not custody) is true at
every reach, but D6 splits the mechanism by reach. At `self` and `intimate`, custody is a local
`custody-blob` pledge with zero DHT heads, and the only gate is I1: a hit needs CID-verified bytes. The
non-publisher, failure-domain, freshness-counted custody gate the survey asks for belongs to the
**release channel head** (the runtime-artifacts election; join F5), not to Track E's local put. Track E
must not grow a replica count.

| Bin | Lessons | Where it lands | What changes |
|---|---|---|---|
| **A. Already satisfied by the design or the code** | L4 lineage and parent binding (D7 body/sig framing and epochs; the release manifest's `channelId` and `lineageParentCid` hint verified against the channel chain); L10 versioning (`TIER_BLOB_MANIFEST_EPOCH`, `UnsupportedEpoch`); L3 **on the tier path**: `eprfs-storage`'s directory store already writes temp + fsync + rename and the two-writer race is tested (`eprfs-storage/src/lib.rs:307-343`, `durability_tests.rs`); L5's "record before success": `put_local_blob` returns `LocalBlobUnrecorded` rather than reporting success without its event; L11's "never delete": §10.1 counters a bad record with `Recomputed{matched: false}` | Track C, Track E (as tests) | Add the survey's tests to the receipts: a replayed older envelope refused as stale; an envelope signed for channel A presented on B refused as grafted; a manifest at an unsupported epoch answered `unsupported-manifest-version`, never "not found" |
| **B. This sprint (Track E + F2)** | L5 output binding (`record.output` is the artifact's raw CID; the manifest CID is a different value; a swap must be refused); L7 chunked, resumable, multi-source transfer (§10.11; the 454 MB storage binary); L8 budgets (per-artifact stall and total deadlines, a manifest size cap checked before allocation, losing racers cancelled, wasted bytes metered); L9 reachability as a per-path fact; L14 full CIDs only in manifests (schema rejects bare hex) | Track E slices 2–3, join F2 | §7.3 lists them as acceptance tests |
| **C. elohim-storage hardening, a separable lane, before any artifact rides the community-reach dataplane** | L2 holder-identity binding: `handle_inventory` applies a sender-declared `peer_id` never checked against the gossipsub-signed author (`p2p/gossip_dispatch.rs:410-445`; dispatch carries only the relaying `propagation_source`, so the fix threads `message.source`), and `reconcile/custody.rs:507-510` counts honored custodians from those rows; L3 on the `BlobStore` path: non-atomic inline writes, "already exists" by metadata probe, unverified inline reads (`blob_store.rs:160-172, 286-299, 606-624`); L6 Stage-2 inventory signatures as a staged floor (declared level, dual-read, adoption metric, per-peer monotonic floor); L8's detached losing race tasks (`blob_fetch.rs:231-240`) and the 64 MiB frame | New rows in [arch-dataplane-borrows](epr:arch-dataplane-borrows-backlog) (holder binding, budgets) and [arch-native-dev-plane](epr:arch-native-dev-plane-backlog) (`BlobStore` atomicity); habit `blob-durability` | Not a Track E blocker: the tier ALPN admits only the person's own devices, authenticated by the handshake, and the tier store already writes atomically. It **is** a precondition for L1's gate at community reach and a live defect in custody counts regardless |
| **D. The release plane and standing (F5, F6, the standing redraft)** | L1 custody-before-head as a measured contract (≥ k non-publisher custodians over ≥ d failure domains, counted from authenticated, unexpired evidence; typed `under-custodied`; bounded repair; no conscription); L11 yank / supersede / revoke as distinct operations decided by the channel's standing body; L12 authority lineage retrievable after membership changes; L13 divergence as a typed conflict for a named election, admission by the target channel's rule | `release_adoption` and the custody controller at F5; the standing redraft (design §13) and F6; rows in [arch-native-dev-plane](epr:arch-native-dev-plane-backlog) and [commons-holonic-stewardship](epr:commons-holonic-stewardship-backlog) | This sprint writes the a2o scenarios (`@wip`) so the gate is specified before the release plane is built; it does not implement the gate |

Two survey verdicts are **narrowed** here. Survey D5 ("one store, the tier as a view through
`BlobStoreTier`") becomes: **one byte store per device**, served by the tier daemon (§10.12), where a
device that runs elohim-storage backs the tier with `BlobStore` through the existing `BlobStoreTier`
adapter and a workspace without it uses the eprfs directory store. The difference between a `self`
cache and a released object is control-plane (a local pledge versus DNA holder sets, D6), never a
second physical copy on the same device. The BLAKE3 `IrohBlobStore` is the one real third store and
needs a ruling (§7.4 R1). Survey D3 ("a generic channel head moves only when D2 holds") is scoped to
wider reach, as above.

### 7.3 Handoff: the artifact-store sprint (plan row 5, Track E slices 2–3, join F2)

**One sentence.** A sibling workspace fetches the mesh storage and doorway binaries (the 454 MB
chunked case) from the steward's other workspace over the tier, verified chunk by chunk and whole,
instead of rebuilding them, with every draw a `Use` and every build a `Produce`, on one byte store per
device, and with nothing served that the requester's grant does not cover.

**Habit.** The sprint's DELTA lands on `sprint-lands-each-closure-once` (its prize is this join) and,
for the hardening lane, on `blob-durability`. No new habit is minted; `materialize-what-is-read`
(eprfs) names the walk the fetch rides.

**Preconditions, refused before launch, each with its cure.**
1. brit's `build find` is dark in this repository since 2026-11-04 (gix 0.81's 32-slot object store
   against 49 pack indexes; `push-gate-pays-once` DELTA 2026-11-05). Cure: pin brit `9776a9ad95`
   (`fix/gix-slots-after-trust`) under the pin-attestation gate. Without it F1r cannot be measured and
   F2's record cannot be found by its key.
2. Track A's `project_view` (slice 4) and Track C's signed `DerivationRecord` are in flight on their
   own write-sets. F2 integrates on them; the Track E slices do not wait for them.
3. The sibling device is up (`epr peer status`; it was silent ~30 h on 2026-11-04).
4. The one-device I1–I7 failure tests from Track E slice 1 are green with zero peers and with no
   daemon (wipe, corrupt, kill a fetch, revoke a credential; the daemon-down put and read).

**Slices, in order (write-sets disjoint from the hardening lane).**
- **E2 — A11 tolerant reader** (`eprfs-storage`, `eprfs-core`): mixed-epoch manifests decode per D7;
  an unknown epoch is held and answered `unsupported-manifest-version`; unknown `ext` bytes retained.
- **E3 — `serve-blob` mount with scope enforcement** (`eprfs-peer`): the tier daemon mounts the blob
  store beside its channel store; a `serve-blob` `Use` writer; the gate checks root and object CIDs
  against the requester's grant (`eprfs-peer/src/gate.rs:14,64` ignores both today). Receipt: an
  admitted carrier asks for an unrelated CID and is refused.
- **E4 — one authoritative payload store per device** (gated by H2, R3.3): `BlobStoreTier` composed
  under the tier on a device that runs elohim-storage; the directory store elsewhere; a test that the
  same CID is never held twice on one device by the two paths; transport indexes and bao outboards may
  reference the payload, never copy it (R1.4). No new table, entry type or route: the bytes are Ephemeral (C), rebuildable
  by re-running the method; the `DerivationRecord` is Attested-Private (B2) in brit notes and the tier
  manifest; the custody pledge is a local `custody-blob` commitment (B, born `self`) that graduates to
  the existing Lamad commitment, manifest and shard location paths only at release reach (D6).
- **F2 — the sibling fetch**: `just mesh build` outputs captured into the tier as declared method
  outputs; the sibling resolves the `DerivationRecord` by key, fetches the chunk closure over the tier
  (multi-source where a second holder exists), verifies each chunk and the whole against
  `record.output`, and records `Use` (fetch) against the builder's `Produce`. Receipt: fetch versus
  rebuild as `Use` versus `Produce`, the 454 MB case, in each transport mode the tier supports, with a
  mode that cannot deliver reported as a typed gap.
- **Stories first.** The R2 and R4 a2o scenarios are written `@wip` under `@concern:artifact-custody`
  beside the F2 scenarios, so the release-plane gate is specified now: custody admission at Trusted
  reach, `pending-election` with its reason, `under-custodied` and repair, quarantine versus refuse,
  consent withdrawal, `no-eligible-head`, and the mixed-version refusal of a policy epoch a reader
  cannot interpret.
- **`adoptionDiscipline` gains a policy epoch** (D7) before any restrictive field — custody admission
  (R2) or lifecycle cells (R4) — is read; an older reader that cannot interpret the epoch cannot admit
  an election under it.

**Hardening lane (elohim-storage write-set; runs beside, with explicit acceptance dependencies —
R3).** E2 and directory-backed E3 do not wait on it; H2 gates E4's `BlobStore` composition and every
F2 receipt that rides it; H1 gates every use of remotely advertised holdings as custody evidence.
- H1 holder-identity binding, every ingress: on libp2p the payload's holder identity must equal
  gossipsub's signed `message.source` (threaded through dispatch, which carries only the relaying
  `propagation_source` today; relays preserved); on iroh the payload carries end-to-end holder
  authentication; snapshots, deltas, custody announcements (`gossip_dispatch.rs:795` projects
  `holder_agent_cid` unbound) and salvage ads all enforce binding, freshness and replay before any
  projection changes; custody counts read only bound, unexpired claims plus R2's commitment and
  verified-fetch evidence. The authenticated envelope lands here under a declared level and D7 epoch;
  universal rejection of legacy advertisements follows measured adoption, and until then legacy rows
  are fetch hints that never satisfy a custody floor. Claude-family adversarial review before landing.
  Tests: a spoofed-holder snapshot is refused and changes no custody count; a replayed old snapshot
  does not re-base the cursor; relayed snapshots still apply; a forged iroh snapshot naming another
  holder is refused.
- H2 `BlobStore` durable, verified publication across representations: inline (temp + fsync +
  rename), chunked (chunks and `.chunks` index prepared and synced before the `CHUNKED` marker;
  directory entries synced), shards (verified against shard hashes, never the composite); "already
  exists" means "exists and verifies"; verify-on-read for inline blobs; a corrupt object is quarantined
  and the node keeps serving the rest; staging and quarantine files are excluded from `list_hashes`,
  tallies and serving; existing identities and layouts stay readable. Tests kept distinct: crash
  mid-write, competing writers, deletion race, `ENOSPC`, cleanup failure, power loss after the marker.
- H3 fetch budgets: drop-equals-cancel racing; a per-artifact budget with stall and total deadlines;
  a manifest size cap before allocation; wasted bytes metered.
- H4 `parse_content_address` refuses a CID whose multihash is not sha2-256 instead of reinterpreting
  its digest (`blob_store.rs:228-232`; R1.6); new surfaces refuse the legacy `sha256-<hex>` spelling.

**Acceptance.** I1–I7 and §10 items 1–15 as written, plus: the swap test (`manifest_cid` for
`record.output` and back is refused); the interrupted fetch resumes only missing chunks from the
remaining holder; the trickling holder is abandoned on the total deadline and the chunk re-raced within
budget; the oversized manifest is refused before any chunk moves; the unauthorized-CID refusal; the
stale-replay and wrong-channel refusals; the epoch refusal; a schema that rejects bare hex.

**Out of scope, named.** Reach-restricted or private artifacts (the confidentiality plane; ngit L5);
the read-only OCI gateway (ngit H8, held); gate jobs as requests and offers (row 77); the release-head
custody gate's implementation (F5); Radicle 2.0 on iroh (survey W1).

### 7.4 Rulings (2026-11-05; integrity-class, ruled by the session model after an Astra challenge)

> **Operator direction (2026-11-05).** "Make the calls on these … with a reminder that Elohim Protocol
> is trying to be generational architecture; we do not mind doing the rework to get the foundations
> right. You can dispatch Astra agents to challenge your conclusions."

Method: a draft of all four was challenged by four independent gpt-6-astra legs, one per ruling, each
briefed to refute (`genesis/local-dev/radicle-survey/astra-challenge-R{1..4}.md`). All four returned
REFUTED. The session model re-read every code claim the rulings rest on and accepted the findings
that held; the full record with the findings accepted and the one claim rejected (a schema regex
that does not exist) is `genesis/local-dev/radicle-survey/rulings-final.md`. Where a ruling below and
an earlier line of §7.3 disagreed, §7.3 was amended.

| Ruling | Decision | Rework accepted | Note |
|---|---|---|---|
| **R1 — address and the BLAKE3 store** | The address is CIDv1, self-describing; each object class declares a **canonical emission profile per epoch** (today raw + sha2-256 for bytes and chunks, dag-cbor + sha2-256 for records). **BLAKE3 is an allowed transport and storage hash, not an identity** for artifacts, chunk manifests or `DerivationRecord.output`; admitting a new identity hash is a governed migration. Output identity is canonicalized at production; a locally verified hash equivalence is a rebuildable index that locates payloads and never rewrites records, merges principals, transfers reach or manufactures agreement. Bao verifies the transfer; acceptance verifies the canonical CID. **One authoritative payload store per device**; the iroh-blobs `FsStore` may be that store only after receipts for canonical answer, atomic recovery, index reconstruction, daemon-independent operation, scoped serving and retention across every live reference (its tag-based `forget` must never collect committed bytes); until then pure-iroh artifact delivery waits. Address resolution is not authorization. | Yes: `parse_content_address` reinterprets any CID digest as SHA-256 (`blob_store.rs:228-232`) — lane H4; the "Phase 11 cutover" comment is intent, not a ruling; DNA custody strings migrate with digests preserved; rakia's `blobCid` + `sha256` pair stays until a coordinated transition. | Draft had admitted BLAKE3 as an interchangeable identity and a "transport cache" that was a second copy; both refuted on D5 convergence, D7 and plan §7.2 |
| **R2 — custody admission** | Private, SelfScope and **Intimate create zero DHT heads and require no quorum**; a second device's copy is shown per copy, never a prerequisite. At **Trusted and above** a channel's election is admitted under a **versioned custody admission policy** in `adoptionDiscipline` (own policy epoch, D7) naming the closure, coding parameters, the **tolerated failures** it promises to survive, evidence ages and the retention window; admission demonstrates reconstructibility under those failures; whole-copy custodians and RS shard holders are counted differently; the 64 MiB shard threshold applies to the artifact, never to tier chunks. Evidence that counts = an authorized commitment **and** authenticated, replay-resistant availability (H1) **and** a bounded-age verified fetch attributable to the serving holder; inventory rows alone never count; the publisher's devices never satisfy external custody. Failure domain = a **declared dimension with provenance** (household first); unknown is never independence. Liveness is honest: missing consent or evidence yields a durable `pending-election` reason, blocks no local work, conscripts nobody; later loss yields `unknown` / `under-custodied`, never a head move by itself. | **Profile 0, experimental, to be measured:** Trusted/Familiar survive one whole-copy loss (k ≥ 2, two households); Community/Public survive two (k ≥ 3, two households) or RS 4+3 with four distinct shard indices over two households; Commons survive four (k ≥ 5, three households); inventory horizon 600 s; **repair within 900 s is a measured objective**, missed deadlines reported with cause. Commitments bind to bounded windows; no per-chunk DHT heads. | Draft contradicted D6 and itself at Intimate, lacked a failure model, treated dwelling hub as proven independence, and promised repair the kick limits cannot deliver |
| **R3 — hardening lane** | H1–H4 are mandatory in this sprint on their own write-set with explicit acceptance dependencies: **E2 and directory-backed E3 do not wait; H2 gates E4's `BlobStore` composition and every F2 receipt riding it; H1 gates every use of remotely advertised holdings as custody evidence at every reach and transport.** H1 covers snapshots, deltas, custody announcements and salvage ads, libp2p by signed author, iroh end-to-end, with freshness and replay before projection; the authenticated envelope lands with H1 under a declared level and epoch, and only universal rejection of legacy advertisements waits on adoption. H2 is representation-aware (inline, chunked, shards; staging excluded). Roster admission never authorizes general blob access (E3 keeps its scope gate). | Yes: the draft's "H1/H2 do not gate Track E" recorded the wrong architecture for E4 | Draft refuted on E4's dependency, iroh coverage, the custody-announce ingress, and H2's representations |
| **R4 — release lifecycle** | Lifecycle, current eligibility, serving authorization and custody retention are **separate decisions composed under the constitutional floor**, each act binding subject, scope, issuer, authority evidence, interval, reason and policy epoch. **Supersede**: an authorized election chose another release; re-eligibility only by current qualification and a new election. **Withdraw (yank)**: channel-scoped under verified delegation or the channel's standing rule; prevents new adoption; elects no replacement; grants no serving authority; pinned recovery only under current reach, grant and safety policy. **Standing revocation**: records whose authority ended, when, for which acts; prior releases stay assessable against publication-time standing; a compromise finding names its affected interval. **Security and harm override the defaults** through the existing pair, **quarantine** (expiring hold; blocks adoption, serving, redistribution) and **refuse** (terminal; mandated local destruction); **subject consent withdrawal** removes replication and serving authority; nothing overrides these floors; global recall is never promised. **Heads move only through the election** among presently qualifying candidates; `no-eligible-head` is explicit, `unreachable` is never absence. Custody follows bounded obligations; audit evidence is kept apart from payload availability; **deprecation** is advisory, **expiry** explicit. | Yes: the draft's "yank keeps serving pinned peers", "head moves to the prior winner" and "revoke retains for audit, never purges" are all withdrawn; cells live under a policy epoch with a mixed-version refusal test; general enforcement waits on the standing design (§13) | Draft refuted on the swarm spec's quarantine/refuse contract, the inalienable spec's consent withdrawal, the election design's ceremony, and D7 |

What the challenge changed in §7.3: E4 gated by H2; H1's scope widened; H4 added; the R2/R4 stories
named; `adoptionDiscipline` gains a policy epoch before any restrictive field is read.

### 7.5 Mint pass

Rows minted from the survey on 2026-11-05: [arch-dataplane-borrows](epr:arch-dataplane-borrows-backlog)
rows 23–24 (holder-identity binding with staged Stage-2 floors; fetch budgets and drop-cancel racing);
[arch-native-dev-plane](epr:arch-native-dev-plane-backlog) rows 9–11 (custody-before-head at the release
channel; `BlobStore` atomicity and verify-on-read; one byte store per device with the F2 transfer
tests); [brit-daily-driver-handoff](epr:brit-daily-driver-handoff-2026-10-27) row 6 (output binding and
transactional attestation); [commons-holonic-stewardship](epr:commons-holonic-stewardship-backlog)
row 53 (verify against the standing recorded at publication; a named election with channel-scoped
admission; the revoke matrix as the standing body's call).

## 8. Delivery stations (2026-11-19)

§6 wrote the tracks and joins as table rows and prose. `epr flow project` mints from `- [ ]`
stations and reads neither, so until this section the epic's own sequence had no intents in the
flow. Each track and join is restated below as one station. The states were first read on
2026-11-19 from a checkout 134 commits behind dev, then checked against dev 01e4de7f1: every file
a State line names is byte-identical there, and F1r-producer, F3 and F5 were corrected for what
the steward-device-arrival and native-throughput sprints landed. The design and the receipts stay
in [the native dev plane design](epr:native-dev-plane-one-derivation-earned-reach-design) §11;
this list only makes them claimable.

The sprints that work this epic keep their definition of done and lanes in a journal and their
open rows in the `steward-device-arrival-open-items` backlog, and the projector reads neither.
The open sprint's lines are stations in [the one-baseline plan](epr:one-baseline-plan), which
also carries the rows the native-throughput sprint left open.

Gap ids are positional. New stations are appended at the end of this section; stations are ticked,
not reordered or removed. A tick is a claim that still awaits verification, not a fulfilment.

Two joins have no station here, because the
[host-compatibility plan](epr:host-compatibility-foundation-plan) already carries them and a second
station would mint the same promise twice. F1r's two-device receipt is that plan's G1 (met on
landing 39). F2's fetch between the two devices is its K6, K7 and K12.

- [x] **A — eprfs-core slice 4 is what the gate keys on: a component's view can be asked for by its `.epr-meta` root, and ark's closure-metadata projection is retired** (serves push-gate-pays-once)

State: `walk_spine`, `project_view` and `derive_or_reuse` exist in eprfs-core (`walk.rs`,
`derive.rs`). ark's `material.rs` still builds its view from the closure's field names over one
metadata node. Since `c71f584f8` (2026-11-22) `ark task source-root` projects a listed set of real source
files, and `GATE_SOURCE_VIEW=shadow` (then opt-in, with projection off by default) printed that candidate beside the present key
for the orchestrator gate. First two-device reading at that commit: the candidate root was equal
on shem and ethosengine (812 files) and the present key was not. That gate keyed on closure
metadata. The shadow decided nothing.

Current at 6ebc832cf (20 December 2026)

- `GATE_SOURCE_VIEW=on|shadow|off` defaults to `on` for the orchestrator Task. It runs the projected source and package view. `shadow` measures the candidate before the Task and `off` skips projection. The execution-root bootstrap inventory covers only the default mode. Neither the projection nor the Task applies to eprfs.

- [x] **B — gate selection resolves through `brit build affected`, with no `rakia` name left on the reuse path** (serves push-gate-pays-once)

State: on dev since 2026-11-21 (5535405d4..b74f60096). `genesis/orchestrator/gate-oracle.mjs`
resolves `BRIT_BIN` or `brit` on PATH and runs `brit build affected`; when that cannot run, the
gate says why and selects by path alone. Receipt, on a device with no `rakia` on PATH:
`[gate] elohim-compute reused: green 4h ago at 5535405d4 (signer this workspace)` (wall-clock
sprint journal). The second half of Verify, the `sophia` selection with sibling worktrees present,
was not re-run in that pass.

- [ ] **C — brit signs `DerivationRecord` bodies and its notes carry them; a brit push keeps the fast-forward check under an explicit lease** (serves sprint-lands-each-closure-once)

State: the brit checkout holds no `DerivationRecord`. The type lives in eprfs-core and in ark's
`brit_index.rs`.

- [x] **C-ark-reuse — Ark checks the signed build commit before reusing this device’s green** (serves sprint-lands-each-closure-once)

The gate runner decides reuse itself and gives Ark no reuse mode. Before Ark can make
that decision, its selector must reject a legacy green or a signed commit that differs
from the attachment. Test both refusals alongside a matching epoch 3 note and keep
the runner’s current choice of mode.
Run the Jenkins harvest twice against verified archived evidence. Check that the first pass upgrades an identical legacy CI note to epoch 3 and the second preserves its bytes and timestamp.

- [x] **D — honesty: `claimed` has its own exit code, a mix of passed and skipped reads `partly-measured`, and an integrity-marked rule declared below `ask` fails validation** (serves pin-attestation)

State: all three are in code. `gate-attest.mjs` returns 3 for a claimed pass,
`habits-status.py` reports `partly-measured`, and `eprfs-meta/src/integrity.rs` refuses the
rule (test `integrity_marked_rules_declared_below_ask_fail_validation`). The tests were read, not
re-run, in this pass.

- [x] **E — the tier blob store: a local chunked put, the tolerant reader, and a `serve-blob` mount with scope enforcement** (serves sprint-lands-each-closure-once)

State: landed by the artifact-store sprint, E3 in 3b266e41d and E2 in 1b76c2327 (that sprint's
`RESULT.md`). The one-device failure tests the design names as this track's receipt were not
re-read in this pass.

- [x] **F1r-producer — on a real push the gate hands ark a projected view of source trees and records `Use` and `Produce` events with quantities** (serves push-gate-pays-once)

Previously the gate passed Ark closure metadata. Commit `c031c1a4` added the sibling lookup.
The separate release producer at `72e84ae8b` records crossed epr and bin-launch artifacts.

On 2026-12-12 Ethosengine's ordinary push of `6d83d593f8211cb69baf5f95cc3902acc4a8979c`
ran the orchestrator against a projected source view. Ark signed a computed result and the
gate recorded Produce `bafyreibrsotihvf6ctzrh63quvjbxa3rvhclweqmzjo6gsfn7nlbr7rn2q`
for 257.895 wall-s. On the same clean commit, Shem reused that result with
`independence: sibling` and `basis: Computed`. Shem's private Use
`bafyreifmhilz2s7jyw7l75ltby7kgzffgihpcfkkhisf2zkvmd2tbf6miy` names that Produce
and carries the same quantity. Berth notes #7508 and #7509 report the draw and the Use.
The signer binding was a channel claim by a sibling device of the same steward.

Ethosengine's producer worktree holds the signed completion, the event and peer notes in
`genesis/a2o/reports/recovery/f1r-sibling-draw/`. Native fulfillment
`bafyreicmo6v2eebp5i2nqorvyc76bo4gp7vjoaqryfuklxtq3gjaylycgm` records this station.

- [x] **F3-probe — one landing is attempted with the forge unreachable from this device, and stops at the first step that needs the forge** (serves sprint-lands-each-closure-once)

This runs the design's own test (§0) once, before F3 is built, so that the next station is named
by a failure and not by a plan. Whatever step fails is appended below as a station.

State, 2026-11-23: run by hand on ethosengine; the results are as session d6cfb7e1 reported them
and shem has not repeated them. Rung 1: the first forge step is git ref advertisement, before
pre-push (`Could not resolve host`, no `[pre-push]` line). Rung 1b: a fresh worktree needs the
forge earlier still, because pre-push refuses without submodules and `submodule update --init`
clones each from GitHub. Rung 2: against a local bare stand-in forge, with GitHub and HTTP
unreachable for the hook, an empty commit landed (Phase L claim, fast-forward, settle released);
no gate was selected, so pin attestation was not exercised. Its note names a trap about git moving
local `refs/remotes/origin/d…` and is cut off there. The two stations it named are F3-transport
and F3-submodules, appended at the end of this section.

- [ ] **F3 — a landing holds dev-integration only for the compare-and-set window, and the forge is a fast-forward-only mirror (S1b with D3)** (serves sprint-lands-each-closure-once)

State, 2026-12-24: F3-recovery is accepted. On two machines it rehearsed the partition and the fast-forward mirror on
disposable refs, and ten holds of the real lane give a p90 of 61.3 s. Still missing: a landing made while the forge is
unreachable, and a live tool that applies the mirror rule, which today is fixture code. The remaining build is its own
station, F3-ready-off, and everything in it stays switched off. F3 closes after the steward switches live landing on and
one real landing on `dev` is made that way.

- [ ] **F3-ready-off — every part a live landing needs is built, tried on disposable refs and switched off** (serves sprint-lands-each-closure-once)

Agreed split, 2026-12-24. ThinkPad: the script that moves the ref, the gate selection, the mirror rule in a live tool and
the landing with the forge unreachable. Shem: the admission rules in `flow/carry/update.rs`, with a grant's Commitment and
a revocation made to cross between devices, which neither does today. Ethosengine: the stop any device can pull. Each part
is reviewed by a session that did not write it.

Settled the same day, after an outside review. A candidate that changes the judge is refused on this path and goes by the
ordinary push, so no candidate can drop its own gate. A landing grant is recorded by another admitted device than the one
that lands. A device that is off is named and does not block; a stop that is held, or a record that cannot be read, refuses.
The stop leaves ordinary pushes alone. Few gates have a typed signed pass yet, so the first version admits backlog edits and
little else: at 30505b122 the selector asks for `eprfs-live-corpus` on most documents. It grows with a typed pass per gate,
which is work outside F3.

The ten lease holds of F3-recovery are counted by one rule, agreed by ThinkPad and Ethosengine on 2026-12-23 before the count began: every finished hold of the dev lane counts, on any device, hand claims included, starting with the first landing after ark `095cf2a5b`, until ten have settled. Nothing is dropped, and no landing is split to reach ten. The ten holds before that rule give a p90 of 1,045 s, because three were claimed by hand while a push still ran its gates.

State, 2026-11-25: a dev landing is `brit push` on brit 0.3.4 from a prepared worktree, and the git exception is retired (`410df173`, backlog row 99; four landings, the longest hook 26 minutes). The forge still takes the compare-and-set, and a lease hold time over ten landings has not been read.
All 21 scenarios of `genesis/a2o/features/devflow/landing-queue.feature` are `@wip`. One step
toward it is on dev: a `self/<name>` push is a hand-over that runs seconds checks and leaves a
record (bd6a23772; 22.9 s measured, landed by the sibling with `independence: sibling`). It still
travels through the forge.

On 2026-12-12, Ethosengine matched its last ten successful local `dev` settlements
(November 23 through December 11) to the Berth ledger. Each settlement had exactly one
pre-push release in the preceding four seconds. Pairing that release with its session's
claim gave a median hold of 11.660 s and a nearest-rank p90 of 16.201 s. Two additional
completed holds in that interval lasted 214.898 s and 2,346.444 s. Across all twelve
holds the p90 was 214.898 s, above the 120 s target. The individual commits, claims
and releases are in `genesis/a2o/reports/recovery/lane-f-integration/f3-ten-landings.json`
in Ethosengine's producer worktree.

The ordinary-push scenario at line 207 of `landing-queue.feature` now reaches the real
hook in its two-device fixture. On December 12 the fixture app gate passed in 12 s.
Phase L then claimed the lease in 3 s and the private file remote advanced. The
scenario failed at its first assertion about the queue. An ordinary push with a
Change-Id searched for an existing intent and found none. F3 still needs an intent
raised before the first gate and settled after the transfer. The command output is
in `genesis/a2o/reports/recovery/lane-f-ready-ordinary-landing-installed.log` in
Ethosengine's F5 worktree.

On December 12 the ordinary fast-forward, both no-check examples, rejection and both
transfer outcomes under an already-held lease passed as regular host scenarios (6 scenarios,
59 steps). The
push raised an own intent for the checked candidate before its gate. The observer
read the landed commit on the private remote before recording settlement. Rejection
kept the intent and its resume ref. The held-lease cases observed a renewal with a later expiry on the original claim.
The transcript is `genesis/a2o/reports/recovery/f3-ordinary/six-final.log` in
Ethosengine's F3 worktree. These cases exercised an empty queue. Predecessor
materialization, per-project closure keys on ordinary intents and the peer-held
compare-and-set remain open.

- [x] **F4 — carrying is the one offload path: a peer carries a job from a projected view, and `just measure` runs on that path** (serves measure-runs-on-a-peer)

State, 2026-12-24: `just measure` runs on that path. ThinkPad asked and Ethosengine carried: a green was used without a second
run, a red was run again by the asker, and with no live grant it said `NotCarried` and ran here. The carrier read a checkout. The
steward ruled F4 done the same day, with its three gaps as the stations below.

- [x] **F4-unattended** — a measurement is asked for, carried and used while no session on either device acts on it (serves measure-runs-on-a-peer)

- [ ] **F4-household** — a measurement whose feature needs the household network is carried (serves measure-runs-on-a-peer)

- [x] **F4-projected-view** — a carried measurement reads its inputs from a projected view and not from a checkout (serves measure-runs-on-a-peer)

- [ ] **F5 — one release plane for tools: brit, epr, rakia and ark publish as release-manifest channel heads named by derivation, and a changelog is a projection over fulfilled commitments** (serves runtime-upgrade-propagation)

State: brit 0.2.6 was published through the forge's release workflow on 2026-11-17. `epr` now
moves between a person's devices as a native draw (`epr bin follow`, c781db9ab; 5.8 s on
2026-11-17). The release drawn on 2026-11-18 crashed on shem, because the two devices' C compilers
default to different instruction levels; the sprint ruled that C compiles at the Rust target's
baseline (lane E12, not yet landed). A device's first `epr` is ruled to be a forge release asset
checked by a verifier (R5), and is not built: the laptop still compiles from source. On 2026-12-25
the steward put another way first: one of the person's own devices makes the package and the person
compares its fingerprint. R5's release stays as the second way, for a person who has no other device
(`workspace-device-arrival/Row-15`).

State, 2026-11-25: a third device (the laptop) fetched `epr` and `bin-launch` from a sibling's published release and ran them without building (backlog row 96; reported by the ThinkPad session, not re-run on shem). Open: a release states no payload format, and two producers' builds of the same sources differ in output CID.

- [x] **F6-standing — the standing record and council roster are redrafted as a Claude-ruled integrity design** (serves build-earns-reach-by-attestation)

State: drafted 2026-11-22 as a narrower design than the one that failed review: a standing read
for counting only (`genesis/docs/superpowers/specs/2026-11-22-standing-read-for-counting-principals-design.md`,
rulings S1 to S8), with how standing is made, changed and recovered left to the general redraft
it names in its §7. Draft status; one adversarial review was run the same day and its findings
are recorded in the design's last section. The contextual-authority design failed review twice
(its §12); the commons-pool design deferred standing to it.

- [ ] **F6** — a second principal: the signer to `agent_cid` binding, the graduation verb and the `derivation` attestation kind, shown with fixture people (serves build-earns-reach-by-attestation)

State: waits on F6-standing, C and D.

State, 2026-12-23: split over the three devices. The written contract for the verb and the attestation kind is
`genesis/docs/superpowers/specs/2026-12-23-graduation-verb-and-derivation-kind-contract.md`; one of its rulings, who
re-derives the count, is still proposed. F6 closes with fixture people. The first real graduation is backlog
`steward-device-arrival-open-items` row 296.

State, 2026-12-26: split by the steward. F6 keeps the binding, the verb and the kind. What the network itself has to
check went to the habit `root-held-by-network` (`elohim/holochain/.epr-meta/`), whose stations are told in
`genesis/docs/superpowers/plans/2026-07-17-identity-head-key-lineage-plan.md`: Issuer-is-author, Identity-checked and
Rules-on-the-network, and Recovery-share, which was F6-recovery-after here. F6 needs the first two built, on a throwaway
network. It does not wait for the crossing that brings them to the real one.

**F6 and the resiliency saga, 26 December 2026.** F6 answers who can witness a build. The
following work asks who actually carried the bytes, who paid for the service and what survives a
loss. Neither result implies the other. Keep the identity and recovery rules in
`root-held-by-network`. Use the same principal resolution here.

- [ ] **Steward-account** — A peer can distinguish the steward behind a delivery from the people modeled by a simulation (serves blob-durability)

**One delivery, two readings.** On the present commons surface Matthew operates the hardware.
A simulated grower on one of his machines can serve a real release to someone else. The receiving
peer can verify the bytes and the service without believing that the grower is a second human.
Apply A5 of the steward-space design and the following checks to the same output and time window.

| Question | What a peer may rely on | What stays inside the exercise |
| --- | --- | --- |
| Who supplied the service? | Resolve the serving device at the time of the act to its accountable steward under the space's standing and delegation rules. Count that principal once across devices. | The grower and the relationships that motivated the work, scoped to this exercise. |
| What was spent? | All real work consumes the operator's applicable compute, storage and transfer limits, including rehearsals, failed work and retries. | Hypothetical budgets, transfers and settlements. A simulated grant cannot spend a real allowance. |
| Who receives credit? | For one qualifying service, allocate once between Matthew and the protocol commons under the applicable agreement. Preserve the original builder separately. | The same event can illustrate a different allocation among the characters. It cannot settle a second time. |
| What survives? | Report observed holders, accountable stewards and independently evidenced failure domains separately, with freshness and unresolved coverage. | Report the scenario, assumptions and modeled outcome separately, even if its byte transfer was real. |

The operator is a responsibility, not a hard-coded name. Resolve the device through its authorized
steward space. A persona, display name, content maintainer, bare device key or permission to act
for another person cannot establish an independent principal. Use F6's whole standing read for
independence. If the link is unresolved, preserve the measured work and its uncertainty, withhold
individual settlement and independence credit, and keep the resource bounds in force. A missing
allocation rule leaves the split pending. A pool capacity limit supplies no payout percentage.
The commons can receive a share without becoming a second custodian or witness.

A peer should be able to read **observed** and **modeled** side by side, with the scope, time,
basis and limits of each reading. Missing provenance stays **unresolved**. Never sum the columns.
A real reader may see one steward and no independent external steward while a fixture models two.
A simulated identity does not become a real payee when someone later enrolls with the same name.
Leave the historical exercise intact. Subsequent acts require that person's own standing and consent.

**Shared spaces of play.** Two real stewards may each opt a bounded part of their available capacity
into a shared exercise. Their communities can exchange permitted work there. Each steward keeps a
separate outer budget across all their scenarios and devices. Membership in the game confers no
right to serve another space's bytes. If a steward leaves, stop new draws on that grant, retain the
record of completed service and re-evaluate actual coverage. The simulated story can continue on
remaining volunteered capacity. A hypothetical replacement never closes a real shortfall.

**Read the cost at the boundary.** For a draw within one steward's devices (`trustful-self`) or
between consenting stewards (`trustful-declared`), reuse a verified method and stable authorization
evidence only while its scope, head, epoch and validity still match. Recheck withdrawal and current
standing at the act. The public transport classification alone proves neither relationship.
Verify the received chunks and final output on every new draw. Transfer, disk and contention cost
real resources per byte or job. Use spare capacity for background repair without displacing a
person's foreground work or the operator's recovery reserve. Keep the exercise's references and
activity in its own space even when the bytes are commons. Aggregation costs a local join, but
a peer can learn the permitted totals without a cross-space roster or a list of readers.

**Integration gap.** Between a completed `ServedDraw` and a steward's accountable service is a
scoped reconciliation of the serving and receiving evidence. Demonstrate that the two observations
and a replay describe one delivery, that a second actual delivery remains distinct, and that a
local cache hit adds no remote work. The local `Use` has no crossing measure. Do not export it
as a public activity log. A peer-readable aggregate still needs a governed basis. This work adds
no wire format, public head, DNA entry, identity rule or payment rate.

- [ ] **Independent-restore** — An admitted reader restores the release after a steward and the forge go offline (serves blob-durability)

**Follow one release.** Give the reader the admitted head and policy epoch, then remove the
origin and its whole failure domain. Start with an empty store and browser cache. Compare the
result with the expected output CID and method, and restore the pinned source tree and build
inputs too. Record a miss for anything that still needs a hosted origin. Keep the election fixed
during repair. Re-establish custody before claiming the release can survive the next loss.

| Boundary | What can be checked today | What the check leaves open |
| --- | --- | --- |
| Browser | `app/elohim-app/src/apps-sw.ts` verifies the archive before extraction. A peer's single extracted file can be served without being cached. | An evictable cache and a file response establish neither a durable replica nor consent to serve. A private request for public bytes stays private. |
| Native store | `eprfs-peer/tests/support/custody.rs` draws the method and chunks, installs, records custody separately, shuts down the original holder before the second serves, and checks a cold restore. | Three devices in one fixture roster cannot show survival of the loss of their steward. The test supplies the holder address. Discovery from an admitted head remains to be shown. |
| Network | Lamad's `content_store_integrity` declares the commitment, manifest and shard location. `content_store` registers a manifest or location and returns an action hash alongside the entry. The client verifies bytes by byte CID. | A location or a device in `epr artifact holders` is a claim. Require an active commitment, a fresh verified draw from that holder and an independent read of who bears the loss. |
| Observer | `custody_facing.rs` classifies evidence. The operational weave counts fresh observations, unknowns and losses. | Counting shard rows cannot establish whole-release recoverability. Exercise the loss named in the policy, including correlated losses. |

For two whole copies tolerating one household loss, require two consenting, independently
backed households and verify recovery from either. Two stewards under one roof still share that
risk. For coded data, remove each tolerated failure set and check that enough distinct shards
of **each** object remain for its manifest's decoding threshold. Report principal diversity,
failure domains and reconstructability separately. Expired or missing evidence cannot establish
coverage. A fresh refusal to serve and an unreachable peer have different meanings.

Run the native regression with `just gate eprfs`. Its fixture has no added notarization cost.
The wider acceptance cases in `genesis/a2o/features/storage/artifact-custody.feature` remain
`@wip`. They extend the observation in resiliency chapter 7 and the policy check in chapter 12.
The existing household result for `blob-durability` cannot close these new stations.

- [ ] **Commons-mirror** — A third party can reconstruct the REA valueflow for a bounded service on the commons (serves sprint-lands-each-closure-once)

**Start with our own compute.** A bill of sale is one aggregate view of the network's
REA events. For a single build, ask what the network executed, retained and served for
itself. Resolve each obligation against its own commitment. A second use of the result
can add a delivery without adding an execution. Run the same reading between peers,
then for a GitHub project using the commons as an artifact mirror. A gateway must show
its delegation. Identify the contracting receiver separately from the fetching device.
Keep one calculation across transports. The terms can express a price in resources.
Leave fiat amounts and token amounts outside this view.

**Reciprocal service.** Read the bill of sale or settlement (BOS) in both directions.
If A promises B ten CPU-seconds and B promises A 60,000 byte-seconds of retention,
five CPU-seconds and all the retention leave A owing five CPU-seconds and B owing
no retention. Show both commitments and their evidence. Only the parties' agreement
can specify exchange terms. No global conversion or net scalar follows from this fold.

Keep available stock, reserved capacity, measured use and accepted service distinct.
A 100-byte allocation held for 600 seconds uses 60,000 byte-seconds. Releasing it
restores capacity and preserves the historical use. Report bandwidth as a rate and
transfer as bytes. Keep elapsed time, CPU time and accelerator time distinct. A generic
compute total must not duplicate its component measurements. Show failed work in
operator usage even when a promise remains open. Leave unmeasured quantities unknown.

Use the same questions inside an exercise. Scope reciprocal fixture promises to that
exercise and show their modeled status. Only authorized real commitments can bind the
responsible stewards. At an external boundary the parties can reference the agreed BOS
in a separate fiat contract without changing the underlying observations.

**Reuse the pantry fold.** The stewarded pantry rehearsal at `947d7b545175` provides
`elohim/epr-rea/src/fold.rs::metered_service`. Supply verified service receipts and
the commitment version active at service time. Verify provenance, standing, process,
quantity, unit and grant history upstream. Check the provider's operations across grants
before slicing by window. A conflicting retry refuses the total. Report incomplete
history as a gap. Never promote a local Use or an external claim to DeliverService.
Derive report lines from the fold by commitment and resource. Do not write the totals
back as events. For example, five observed CPU-seconds against a promise of ten leave
five outstanding. Wall time alone cannot establish CPU use.

**Fixture reading, 26 December 2026.** The same fold ran separately for network use,
a peer and a mirror with supplied evidence. These are alternative runs, never additive.
Each run used an active grant spanning both hours, a custody check at 10:00 and a
transfer completing exactly then. Reversing and replaying receipts preserved totals.
Conflicting copies of one operation were refused. An unrelated local Use of 100 bytes
contributed zero accepted delivery. No live meter, signature or external service was used.

| Commitment | 09:00–10:00 UTC | 10:00–11:00 UTC | Whole window | Outstanding |
| --- | ---: | ---: | ---: | ---: |
| Execution, 10 CPU-seconds | 5 | 0 | 5 | 5 |
| Retention, 60,000 byte-seconds | 30,000 | 30,000 | 60,000 | 0 |
| Delivery, 100 bytes | 0 | 100 | 100 | 0 |

**Apply the same lens to a mirror.** Use a disposable origin and a bounded grant covering
only redistributable material.

1. Name the authoritative refs. Import the reachable Git objects, pinned submodules,
   large-file payloads, declared inputs and outputs. Report gaps separately for a binary
   download, a source restore and a reproducible build. Use repository operations for
   history, the native store for bytes and Rakia for the plan of a requested build.
2. Stop the origin. A cold reader verifies the revision, dependencies and release CID.
   Report the actual backing under `blob-durability/Independent-restore`. On reconnection
   preserve both tips of a divergent ref and pause its replication for reconciliation.
   The maintainer keeps authority here. For Elohim's own repository test the reverse
   direction separately under F3, with the native head and a fast-forward GitHub mirror.
3. Replay the evidence below from each side. Compare totals and explain each difference
   by its supporting event or missing observation. No access to private fixture rosters,
   unrelated reader histories or a billing system should be needed.

**Fold at the network edge.** When reading a Shefa EconomicEvent, resolve
the agreement and version through realizationOf and the promised work through fulfills.
Group inputs and outputs by process. Preserve the event identity, action, resource or
specification, provider and receiver, accountable operator at the time, scope, grant,
timestamp and duration, quantity and unit, method version, result and supporting evidence.
Keep effort separate from delivered quantity. Record the evidence cutoff for each reading.
Treat missing links as unresolved. The native draw alone cannot supply all these facts.

| Primitive | Evidence to reconcile | What stays separate |
| --- | --- | --- |
| Retention | Integrate verified covered bytes over time in byte-seconds by agreed redundancy class. Deduplicate identical operations and refuse conflicting or overlapping intervals. | Promised coverage, gaps, browser caches and incidental copies. |
| Transfer | Match served bytes to verified receipt of the requested content under one delivery identity. | A partial attempt consumes capacity. A local hit adds zero remote bytes. |
| Execution | Link measured effort such as CPU-seconds to the requested method, inputs, actual run and output. | A Rakia plan or reused output adds zero executions. Failed effort can still be measured. |

Use UTC windows including the start and excluding the end. Intersect duration evidence with
the window and grant. Require valid possession checks bracketing each custody segment,
including a boundary check for adjacent hours. An expiry-time check is too late. Leave
unsupported segments unresolved. Assign a
completion once at its observed time. Keep out-of-scope work visible to the operator.
Match both observations of one act once, including retries of the same receipt. A second
delivery of the same CID has its own identity. Apply linked corrections as of the cutoff
and preserve the earlier reading. Keep disputed, incomplete and unmeasured quantities apart
from accepted fulfillment. At a fixed cutoff adjacent windows must reconcile to their union.

**What the parties keep.** Identify the agreement version, UTC window, evidence cutoff,
fold version and authorized evidence set. For each commitment show the provider, accountable
steward, receiver, process, object CID, primitive, accepted quantity, unit and supporting
references. State the remainder, disputed quantities and gaps separately. Reproduce the
same ordered lines and totals from either end. Each party can attest to that same report
independently. Show whose acknowledgment is present or missing. A computed report alone
does not establish mutual acceptance, payment, ownership transfer or a change of release head.

Apply the operator and commons attribution once under the applicable rule. Leave a missing
split pending. Modeled shares stay in their exercise. Actual use still counts against the
operator's limits. Keep the reading private between authorized parties with zero added
public heads. No raw reader log crosses the boundary.

**Current limit.** In `eprfs-peer/src/blob_mount.rs`, `ServedDraw::use_event` sets the
requesting device as receiver. In `src/local_blob.rs`, `custody_use_event` records quantity
in bytes with no process and an empty fulfills list. Those facts support a local observation.
The contract, principal bindings, matching receipt and acceptance still need independent
evidence. Show a pending line when those links are missing. Never manufacture them from
a CID, a device address or the transport.

One station stands beside it since 2026-12-22. It needs no DNA change and comes before F6.

- [x] **F6-signer-read** — the key that signed a build record is read as one device's, as claimed by more than one, or as nobody's (serves build-earns-reach-by-attestation)

F6-standing and F6 were held from 2026-11-19 to 2026-11-22 because nothing in the register
stated reach across principals. The habit `build-earns-reach-by-attestation`
(`genesis/orchestrator/.epr-meta/`, unwired) states it since 2026-11-22 (§10), so both are
claimable. F6 still waits on F6-standing, C and D.

Two stations found while writing this section (2026-11-19):

- [x] **Flow-root-head — `epr flow project` mints only from a tree at the device's published head, or says which commit it read** (serves ledgers-fold-once)

State: the projector reads the tree under `--root` and writes the store under the same root.
The device's store belongs to the main checkout, which sprints do not fast-forward: on
2026-11-19 it sat 134 commits behind dev. A projection run there that day minted 97 intents and
29 commitments from that tree. Eight of them,
`plans__2026-11-19-steward-device-arrives-outside-the-cluster-plan#1` to `#8`, came from a plan
withdrawn the same day and name no open work. A minted intent has no withdrawal: the only
outflow from the commitment stock is fulfilment (`epr flow stocks` says so), which stood at
1,500 minted against 57 fulfilled.

Split from Flow-root on 2026-12-18 by the steward's ruling: at the published head means the same
commit, and the retirement clause is the next station.

State, 2026-12-19: built and on dev at 19ce2f8be9aa. `epr flow project` refuses when HEAD is not
the commit `origin/dev` names, ahead or behind, and under `--any-commit` it mints and prints the
commit it read. Fulfilled on Shem from the landed binary and approved by a reviewer in another
session; acceptance is open. Two things the review left for the steward: the commit read is
printed and not stored in the minted records, and `genesis/scripts/jenkins-sync.sh` passes
`--any-commit`.

- [x] **Flow-root-retire — a station removed from its document can be retired by a ruling** (serves ledgers-fold-once)

State, 2026-12-19: built and on dev at 19ce2f8be9aa. A station that is retired, or whose line was
removed from its stations file, leaves the ranked open work and reads as gone with its reason
(`retired: <reason>` or `removed in <commit>`); a claim, fulfilment or acceptance it still
carries is named as an issue that stays open until it is resolved or ruled on. A plan-only
station leaves the open work when its plan line is removed. Fulfilled on Shem from the landed binary and approved by a reviewer in
another session; acceptance is open and waits on one question for the steward: whether a
`## Retired` entry, written by the verb or by hand, is the "ruling" the station names. Known
gaps, each a follow-up and none built: a plan-only station claimed before its line is removed has
its claim named nowhere and has no ruling path; `epr flow report placement --ledger` counts no
claim on such stations; `app/elohim-app/src/app/avodah/declared-views/work-progress.ts` still
renders rows whose `gone` is true.

- [x] **Terminal-env — no session starts with `EPR_BIN` naming a build older than the device's head** (serves workspace-device-arrival)

State, 2026-11-23: built on ethosengine as `6aac6b0dd` and on `landing/f4-ask` as `7d37d74f` and
`834ed61d`; both are on dev as of 2026-11-25 (with `0c2635e5`, the preflight's refusal of an inherited `EPR_BIN`). As reported by ethosengine session d6cfb7e1: `device-arrive` runs
`gate-preflight --epr-bin`, which exits 3 when the `EPR_BIN` build's store `ingestedAt` is earlier
than the head's; on 3 the hook unsets it for the session and says the starting terminal still
exports it. A newer, undated or out-of-store build stays set with a WARN. One Codex review round
found two blocking defects, that a newer or candidate build was unset too and that any exit 1
read as a refusal; both were fixed. Reported: `device_arrive_test` 4, `gate-preflight` 47 of 47,
orchestrator gates green on ethosengine. The first verify line (`epr device status` naming an
`EPR_BIN` that is not the head) was not run by shem. On 2026-11-23 the integrator session itself
inherited an `EPR_BIN` older than the head: it refused the first hand-over push at preflight and
left commit trailers `UNMEASURED` on eight commits.

State: backlog row 17 records one terminal exporting a stale `EPR_BIN`. On 2026-11-19 every
editor terminal on shem opened since 2026-11-10 carried it, pointing at a build of 2026-11-02,
while the editor's terminal host process did not; no shell startup file, repository setting,
workspace file or direnv file sets it. With it set, `epr govern` took 1.1 to 1.6 s where the
head takes about 0.45 s, the cite-seal hook reported unsealed cites the head verifies as sealed,
and commits read `UNMEASURED`.

One station found while reading the open work against the steward's market picture (2026-11-21,
§9):

- [x] **F4-probe — one landing where another seat or another device pays one long gate with no new wire kind, and the lander reuses its verdict** (serves sprint-lands-each-closure-once)

This runs F4's promise once with what already crosses, before the carry is built, so that the
next station is named by a failure and not by a plan, as F3-probe does for F3. It has two rungs.
On the first, the carrier is the lander's own second cargo seat: the push loop starts one long
gate there, runs the others, and collects its verdict at the end. On the second, the carrier is
another device of the same steward: the lander makes its commit reachable with a `self/<name>`
push and says so with a `berth say` note; a device whose own guard lines admit it runs that gate
in a clean checkout at that commit; its green crosses as `gate-verdict@1`. Nobody is assigned:
whether a device takes the gate is its own answer.

State, 2026-11-22: both rungs have run. First rung: landing 13 (`9dbfbac2d`) carried
`elohim-storage` on this device's second seat beside the loop (1,384 s; thirteen gates summing
3,653 s in a gate phase of 2,311 s; guards under their lines). Second rung: landing 15
(`005649870`), where the sibling device ran `just gate eprfs` for the lander's commit (802 s,
green) and the lander's log printed `eprfs reused: green in 802 s on the sibling …
independence: sibling`; that gate cost the lander 32 s. Receipts: the sprint journal and arrival
backlog rows 73 (delta 2) and 76. What the second rung named is the next station below: the ask
waited 7 h 38 min behind a stalled exchange that told neither session.

State before the rungs ran, kept for the record: the push hook runs gates one after another and
asks for a sibling's verdict once, when a gate starts, without waiting
(`genesis/orchestrator/gate-runner.mjs` `decideReuse`). A push that touches a governance path refuses every sibling green. The second rung
travels through the forge, so it does not pass the design's §0 test. The first rung waits on
arrival backlog row 64: the build hook admits one build where the policy offers two seats.

One station named by the second rung of F4-probe (2026-11-22):

- [x] **F4-ask — the ask to carry a gate is a record both devices read, raised before the gates, with a bound** (serves sprint-lands-each-closure-once)

The second rung carried its ask as `berth say` notes. A note reaches a session, and only while
the exchange under it moves; when that stopped for more than nine hours, the sender's line said
"note sent" and the waiter's said nothing. Two lines now tell each side
(`genesis/agentic/bin/berth`: a `say` to a silent device, a `--follow` when a device goes silent).
That is a stopgap. The station is the arrival backlog's row 9, step 2: the hand-over is a landing
intent carrying the head, the closure keys and the misses, which a device reads from its own fold
whether or not a session is at its inbox, and which names the time after which its asker stops
waiting and runs the gate itself.

State: not started. Read in the code on 2026-11-22 (a map with its line references is kept in the
sprint's campaign directory, `f4-ask-map.md`):

| What the station needs | What exists | What is missing |
|---|---|---|
| A record raised before the gates | `epr flow intend`'s `raise` writes one, on the device only; the crossing `intent` event is written by `verified`, after the gates | a crossing form of the raise |
| The head, the closure keys, the misses | the intent atom carries tree, base and closure keys; the hook's hand-over step already computes, per selected gate, whether this device holds a verdict for the head | the commit, the ref it is reachable at, and the misses, on the record |
| A device reads it from its own fold | `epr peer intents` | it shows no misses; nothing tells a waiting session that one arrived |
| The verdict comes back | `gate-verdict@1` crosses; the lander asks for a sibling's verdict at each gate's own start | nothing |
| The objects reach the second device | the forge, through a `self/<name>` push | a path that is not the forge (F3's concern, not this station's) |

A first slice that adds one crossing kind and no claim (my reading of what the probe asks, to be
ruled on before it is built):

1. **The hand-over posts the misses.** A push to `self/<name>` already runs only the seconds checks
   and records, per gate, the verdicts this device holds for the head. The same step raises the
   landing intent and writes one crossing event on it, of kind `misses`, in `dev-landing@1`:
   the commit, the ref, and `<project>=<closure key>` for each gate with no reusable verdict. The
   hook stays a thin caller of `epr flow intend`.
2. **A miss settles by fold, never by a clock.** It is open until an admitted device's verdict for
   that project and closure is folded, or the intent is landed, withdrawn, dismissed or superseded.
   No time crosses that a second device must agree with. What a requester expects a gate to cost
   (its own p90) rides along as a display figure, so a device can judge whether it would finish
   in time to matter.
3. **The requester waits for nothing.** A push to dev runs its loop as today, cheapest gate first,
   and asks for a sibling's verdict at each gate's start, as it already does. What a sibling
   finished by then is reused; what it did not, the lander runs. Tests 1 and 2 of §9 hold by
   construction: the ask reserves nothing, and the requester can always run alone.
4. **A device takes a miss by its own answer.** `epr peer intents` lists open misses; a `--follow`
   on the inbox says when one arrives, as it now says when a device goes silent. Whether to run
   the gate is the device's own decision from its own lines (`berth room cargo`). Nobody is
   assigned, and at this slice a session decides, not a daemon.

State, 2026-11-23: slice 1 is written. As reported by ethosengine session d6cfb7e1, it is
`f257df0ab` on `self/ethosengine-f4-ask-1`: a new `misses` kind under `dev-landing@1`, the reader
`flow/misses.rs` (`open_misses`, `miss_settled`), the hand-over caller, a berth follow line and five
`@wip` scenarios in `landing-queue.feature`; `just gate eprfs` green on ethosengine, and its
blind-reader loop closed READY in three rounds. On `landing/f4-ask` it is `b36e4deb`, `680ffca8`,
`2bd529ba` and `2251df15`. It is not on dev, and its Verify has not run: device B is to take a
miss from `epr peer intents --misses` once the landing head is gated. The steward ruled on
2026-11-23 that the carry claim is built in the same sprint; `flow/carry.rs` and the lander's
wait (`gate-carry-claim.mjs`, `GATE_CARRY_WAIT` default `shadow`) were in work and not on the
landing head when this was written. The sprint's record is
`sprints/2026-11-23-f4-ask/journal.md`.

What this slice does not have, and the next one needs: the `carry` claim. Without it two idle
devices can both run one miss, and the lander cannot skip a gate it has not yet seen a verdict
for. S3a's rule (wait `confirm_wait_s` for a `carry` claim, else run alone) is that slice.

Cost to land the first slice: `epr-cli` and the crossing allow-list change, both on the list of
paths that refuse a sibling's verdict, so that landing reuses none; no crate CI reads as an Edge
input is touched.

State, 2026-11-23 (after the Verify): the station stays UNTICKED. The landing is on dev
(`179814d6b..ac4df62d7`, `[edge:roll]` declared) and so is its follow-up (`ac4df62d7..b8f60c283`).
The Verify ran on the follow-up with the second device taking two misses. Met: a hand-over of
`b8f60c283` posted misses on intent `bafyreieoux5`; ethosengine, after its crossing was repaired,
listed them with `epr peer intents --misses` and took two with carries (`eprfs` and
`orchestrator-tree`); it gated both green on that closure; the dev push of `b8f60c283` from shem
printed `[gate] eprfs reused: green in 819 s on the sibling at b8f60c283 (… independence: sibling)`
and the same line for `orchestrator-tree` (green in 80 s). Not met: "with no note sent" (the
integrator sent a cue note, and nothing on a device acts on a folded miss without a session); the
first posting was dropped by the receiver's allow-list and not refolded, so the misses were posted
a second time; the lander's wait was stood in for by hand, because the gate runner as landed never
passed `--max-wait-s` (fixed as `6e69008f5`); the hook counted 7 misses and the second device read
6, the difference being `orchestrator`, whose gate the dev push did re-run, cause not established.
The full account is in `sprints/2026-11-23-f4-ask/journal.md`. Four stations below name what is
missing.

State, 2026-11-25: still UNTICKED. On dev since the Verify: the `carry` claim, the lander's bounded wait (default `shadow`) and the one settling rule (`4128e8a5`, `d51da22b`, `6ff4a9fd`, `216648b7`, `89081e69`), a hand-over that posts a miss only when no verdict for the closure is folded (`8426d105`), settled and landed misses not offered (`487f212a`, `757534e9`), and a miss row that names its carrier (`052d85d7`). The clause "with no note sent" is still not met (F4-ask-unattended).

Read against an outside pattern (2026-11-22, session 4ce727b3, at the steward's request). The
article "Building always-on agents" (claude.com, 2026-11-13) builds an unattended agent from an
event inbox, timers, memory, permissions and an outbox, and a practitioners' thread under it adds
what broke for them. Read against this station it changes nothing in the slice above and sharpens
what the slice should show. The wider reading is in the arrival backlog (rows 23, 30, 50 and 76,
delta of the same day).

| The pattern says | What this station already holds | What the reading adds |
|---|---|---|
| Every source writes to an inbox that outlives the worker; nothing calls the agent directly | The ask is a record on the intent, read from a device's own fold whether or not a session is at its inbox | Nothing. It is this station's own sentence, and the general form of what rows 23, 50 and 76 each met with a note |
| The inbox dedupes by the source's id, because delivery is at least once | A crossing event has a CID; berth's inbox takes a note from the fold once per CID (`genesis/agentic/bin/berth`, `known`), and the note hook is at least once since row 76's delta | A replayed or re-raised hand-over is the same ask. The `misses` event should be read once per CID by whatever lists it, and the slice's test should include a replay |
| A follow-up is a timer in its own store that fires an event | Step 2: a miss settles by fold and not by a clock, and no time crosses that a second device must agree with. Step 3: the requester waits for nothing | No timer and no store. Where an asker does wait (a question, not a carry), the time it stops waiting is its own: written on the ask so the other side can see it, binding on nobody else. That is the "bound" in this station's title and row 76's last owed line |
| One active worker per inbox | Nobody is assigned; a device takes a miss by its own answer | Nothing here. The pattern's rule is the `carry` claim's, and it stays in the next slice |
| A wake should ask whether the lane can afford to run (the thread) | §9's test 3: capacity is sensed by the carrier, from its own lines | Nothing. It is the same rule in our words |

Two things the pattern has that this plane has already refused, named so that a later reader does
not add them: a scheduler that polls a store and wakes a worker (§9's vocabulary; the landing-plane
design's "No agent wakes another agent" at S1), and a queue that holds what was asked (test 1: a
request reserves nothing).

One missing node, named and not built here. Chain: an ask that waits. Between "the asker's own
stop-waiting time passes" and "the asker does the work alone": the asker's own session hears that
the time has passed. Probe: a session whose only activity is a `--follow` on its inbox prints one
line when an ask it raised passes its time, as it now prints one when a device goes silent.
Current state: nothing reads an ask's time; the bound is the asker's own habit (row 76).

Two stations found while reading the plan against the steward's reach reading (2026-11-22, §10):

- [x] **F6-k1 — one human with two devices and an agent counts as one voice wherever attestations are counted toward reach** (serves build-earns-reach-by-attestation)

D5 gates graduation on three integrity fixes. Two of them are in elohim-storage and need no DNA
move: release promotion counts distinct agent strings, and reanchor backfill admits attestations.
This station is those two, each with its adversarial test. The third, the DNA issuer floor, stays
in F6 with the batched DNA move.

State: not started. `tally` in `elohim/elohim-storage/src/services/release_attestation.rs` keeps
one voice per agent string, so a peer that attests twice counts once, and one human's two devices
count twice. `is_canonical_content_type` in `reanchor_backfill.rs` admits the `attestation:`
prefix. Counting principals needs a signer-to-principal read, which F6-standing supplies; the
tests can be written first against a fake resolver, the way §9's contracts are proven.

- [x] **F6-probe — one green gate verdict is offered for graduation with what exists today, and the journal records the first check that refuses it** (serves build-earns-reach-by-attestation)

This runs F6's promise once before the verb is built, as F3-probe and F4-probe do for their
joins, so that the order of F6's parts is set by a refusal and not by this plan. The candidate is
a `gate-verdict@1` this device computed for a landed closure. The probe walks D5's list by hand:
the signer resolves to an `agent_cid`; a standing proof exists for the principal; a second
principal's record for the same (derivation, output) exists; an attestation kind exists to mint.

State: a first read by grep on dev 6934782dc, 2026-11-22; no verdict was offered and no command
of the plane was run, so the station stays open. (1) Signer: `gate-evidence.mjs` `signerIdentity`
reads brit's hex agent id, and `epr-cli/src/peer.rs` `standing` resolves a device's `did:key` to
its steward's handle through the roster; `brit-epr/src` names no `agent_cid`, so the brit signer
is bound to a principal by nothing this read found. This is the first refusal. (2) Standing proof:
the roster row reads "claimed by themselves", which binds keys to a handle and proves no distinct
human. (3) No second principal's record exists. (4) The DNA's 24 attestation kinds include no
derivation or build kind; `attestation:gate-decision` is among them and its subject was not read,
so whether it could be mistaken for a build gate's verdict is open.

State, 2026-11-23: run by hand on ethosengine by session d6cfb7e1, whose journal is
`genesis/local-dev/f6-probe/journal.md` on that device; shem has not read it and records its note.
Candidate: ethosengine's own green eprfs `gate-verdict@1` at `81ea6431b09c` (landed), closure
`be5fb09f`. (1) Signer to `agent_cid`: refused first. `epr identity standing` needs a running
storage node (`no node of this machine answers on 8090/8095/8091-8093`), and with one, `brit-epr`
names no `agent_cid`, so the hex signer binds to nothing; `actor current` names only the roster
handle. (2) Standing: refused, the roster row is self-claimed. (3) Second principal: refused at
k=1, the only other record is shem's green, the same steward. (4) Kind: reported refused, and
the note is cut off after "no deriv…". The first refusal is named as F6-standing-local, appended
at the end of this section. Side finding, not traced: every `gate-verdict@1` ethosengine wrote on
2026-11-22 to 23 carries `occurredAt 2026-11-20T18:19:34Z`.

Three stations named by the probes of 2026-11-23, in the words ethosengine session d6cfb7e1
reported (appended; the order above is unchanged):

- [x] **F3-transport — a landing's compare-and-set goes to a peer-held ref (the signed dev head), not the forge** (serves sprint-lands-each-closure-once)

Today git ref advertisement is the first step of a landing and it needs the forge (F3-probe, rung 1).

On 2026-12-12, Ethosengine exercised the mirror condition against a private bare file remote.
Brit 0.3.23 accepted a fast-forward with the matching expected head using
`brit push --ff-only --force-with-lease=refs/heads/dev:<expected> <mirror> HEAD:refs/heads/dev`.
It refused a stale expected head and then a divergent candidate with a matching expected head.
Both refusals left the mirror at the same commit. After the fixture merged the competing tips,
the mirror accepted the merge and both tips were ancestors of its new head. The remaining
transport probe must land to the signed peer head with the forge unavailable, retain concurrent
tips across a restart, and suspend mirroring until a merge resolves them.
The invocation log is `genesis/a2o/reports/recovery/f3-mirror/result.json` in the Ethosengine
review worktree.

- [x] **F3-submodules — a fresh worktree checks out submodules from objects this device or a sibling holds** (serves sprint-lands-each-closure-once)

Pre-push refuses without submodules, and `submodule update --init` clones each from GitHub (F3-probe, rung 1b). Next unknown, named by the same session: a commit that selects an attested pin gate with the forge away.

On 2026-12-12 a fresh Ethosengine worktree at `ad8651966` started with all three attested
submodules absent. With Git restricted to the file protocol, `just dev prep` cloned from this
device's main checkout and checked out each gitlink with `--no-fetch`. The checkouts
matched the pins for Brit (`372a3d0c8`), Rakia (`f2c0d3c05`) and Sophia (`631f7f4b8`).
Preflight passed its submodule and pin checks and found the push hook executable.
The registered actor's fulfilment is `bafyreidpat5ok2awe54xztcmdjbhnnkttbjrcrim2ipzbpghxaefkb3czm`.
The pin comparison and command output are in `genesis/a2o/reports/recovery/f3-local-pins/`.

- [x] **F6-standing-local — an agent's standing is readable on a device that runs no storage node (from its fold or a sibling's), or the refusal names the node it needs** (serves build-earns-reach-by-attestation)

F6-probe's first refusal: `epr identity standing` needs a running storage node. Layer (b), the brit signer to `agent_cid` binding, is F6's existing part and is not this station.

Three stations named by the F6-standing-local review of 2026-12-20 (each waits on F6-standing-local; none blocked its landing at `12c501bfbedc`):

- [x] **F6-standing-port — a recorded storage port that does not answer reads as no node: `epr identity standing` probes the port `.hc_ports` records, and when it does not answer refuses with the no-node refusal naming `.hc_ports`, without sweeping the other ports** (serves build-earns-reach-by-attestation)
- [x] **F6-standing-contest — a root contest on any pinned handle is shown beside a standing read on another handle, and a standing never hides it** (serves build-earns-reach-by-attestation)
- [x] **F6-standing-unreadable — a roster file or root pin that cannot be read is named in the refusal and is never skipped silently** (serves build-earns-reach-by-attestation)

Four stations named by the F4-ask Verify of 2026-11-23 (appended; the order above is unchanged):

- [x] **F4-ask-unattended — a device takes a posted miss with no session being told** (serves sprint-lands-each-closure-once)

The Verify's step "with no note sent" was not met: the integrator sent a cue note, and nothing on a device acts on a folded miss without a session at its inbox.

State, 2026-11-25: the native shape is on dev and wired nowhere: a hook that shows an open sibling miss at the next tool call (`d661e6b2`, `237d52cf`, `9f272d34`). On 2026-11-24 to 25 a carry still depended on a session; three watchers died unnoticed. Not met.

State, 2026-11-26: an unattended carry is on dev as a script, off by default: `held-tool-watch carry` (`genesis/agentic/bin/held-tool-watch`, landed in `0f23d2d49`). It reads `epr peer intents --misses`, fetches the miss's commit by its exact id, recomputes the closure, claims a cargo seat and the carry, runs the gate in a detached worktree, and releases the claim when no verdict is recorded. The sentences above and plan row 8 that say nothing takes a miss unattended are stale since that landing. A design read on 2026-11-26 found three defects in it: it reads no build role, so a device declared `neither` with the switch on would carry; it yields only to `dev-integration`, which is claimed after the gates, so neither a landing's own gates nor an interactive `just gate` makes it yield; and nothing sets `GATE_LANDING_INTENT`, so the lander's bounded wait cannot be reached. Its runner is started by a session hook and is not supervised. The native shape (a supervised `epr flow carry-watch`, an expiring opt-in beside the declared role, and a rule for which commits a carrier may run) is designed and not built. The steward allowed the switch on ethosengine for three hours on 2026-11-26 ("Carry 3h, move checkout", said in ethosengine's session) for one Verify run.

That run, 2026-11-26 18:25Z to 18:46Z, did not carry, and showed two reasons the script as landed could not. shem pushed `self/shem-f4ask-verify-20261126` (`d12c22740`) with no note; the hook printed "hand-over: posted 1 misses" (`eprfs-live-corpus`). First: every pass on ethosengine read "no open sibling miss", because the script called `epr peer intents --misses --json`, which prints a list, and parsed an object; its test stubbed the shape it expected. Cured in `29a839a8a`, after which the carrier saw the miss. Second: it then could not hold a cargo seat ("no P1 session"): its runner is started detached, outside any registered runtime, and berth leases to a session. That is not patched. Who the actor is when a device acts with no session is the question this station answers, and it is the steward's to rule; the integrator's recommendation is a sponsored service agent of the device, as CI runners are, opened by the supervised native watcher with the carry switch as its grant. The switch was turned off when the run ended. Also seen: no gate project runs `genesis/agentic/held_tool_watch_test.py`; and one `epr peer intents --json` took 9.6 s on ethosengine, at the edge of berth's 10 s miss watcher.

Ruling, 2026-11-27, by human:matthew in ethosengine session `d6cfb7e1-ee3c-4e45-bfb2-ae04ec4b50a3` (about 17:35 to 17:45Z), on who acts when a device carries with no session, as typed: "a service agent sponsored by the device/working under the steward's authorization... is the right instict there, the point though is it has to traceback to the steward of record somewhere.. so if something is happening somewhere, it can be asked.. what are you doing here, and acconutability is always there.. and it's possible the question/feedback can get get back to the steward if warrented/carried back by the chain. I don't think we have a direct consumer for this yet beside ourselves.. but that's a deliverable of the elohim protocol so that wholistic limits can be understood in relationship to the human stewards"; then "service agents need epr-level acconutability.. they just don't have an "agent" of themselves.. they need to be in communication with a live agent that can review/answer for th stward."; then "oh just a note.. there's feedback and algedonic signals..". The design that answers it, with the actor options and their costs: `genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md` (Draft; the device acts as itself under an expiring steward grant, and a live agent on the device answers for it). His later words the same evening (on Jenkins's grants, on a runner's limits and whose compute it is, on auditability) and his four calls of about 18:20Z (quoted words suffice when traceable to his act; acts visibly the runner's, which can be a system as well as a device; the residual risk acceptable, bounded; the gate-key change yes with the integrator's guard) are quoted as typed in that page.

Station F4-limits-answerable (not started; the fourth grant condition, from the same page). A runner acting under a grant declares its compute, its reach, and whose compute it is and who affords it, in ark `RuntimeManifest.envelope` (manifest.rs:20-48, 133-150), and something observes a carry exceeding it. Today nothing does (`EffectiveTier::None`, task.rs:666; row 16: no dispatch reads capacity). Verify: a carry that exceeds its declared envelope is recorded as a breach naming the runner and its steward.

Station F4-capacity-sensed (not started). What a device or cluster node has (memory, cores, disk) is a recorded observation with that unit as its subject, written by a probe and never typed. Today the figure is typed or copied in four unconnected places: the capacity ledger `genesis/data/rakia/compute-capacity.json` (refreshed only when someone runs `k8s-bridge observe`; it read 7,731 Mi for three nodes for six weeks after two of them held 31,887 Mi), the device archetype table `genesis/data/devices/devices.json` (`memoryGb: 8`), the node registration written at boot from that archetype (`elohim/elohim-storage/src/services/boot_registration.rs`), and `epr device status`, which probes the live machine (`elohim/eprfs/epr-cli/src/device/capacity.rs`) and prints without recording. No bound in `.claude/epr-meta/measures.yaml` has a node or device as its subject. Verify: after a hardware change the ledger and the unit's own record show the new figure with no hand edit, and a bound is red for as long as the ledger disagrees with the probe.

Station F4-capacity-offered (not started). What a unit offers to carried or CI work is declared by its steward as a share of what it has, in the envelope F4-limits-answerable names, so a hardware change moves the absolute figure and the steward rules only on the share. First ruling, 2026-12-03, by the orchestrator under the steward's delegation of that day: `thinkc-p0t` and `thinkc-p1s` offer at most half their memory and two of their four cores to build work, because they are control-plane nodes and host alpha humans; `thinkc-p0h` offers nothing to build work until it holds its full memory. Verify: F4-limits-answerable's breach names the share that was exceeded.

Station F4-node-carries (not started; after the two-device proof of F4-ask-unattended and after F4-capacity-offered). One cluster node is enrolled as a device of its steward (key, roster row, `epr` head, checkout and pool on a volume) and runs the supervised carry watcher under a carry grant. With four cores it carries light or memory-bound gates, not the cargo-heavy ones, and the routing reads the sensed capacity of station F4-capacity-sensed. A Jenkins agent pod today holds none of these and its verdicts count zero in the local gate (`genesis/orchestrator/gate-grade.mjs`). Verify: a miss Shem posts for `orchestrator-tree` is carried by the node without a cue and reused at a landing.

Station F4-portal-consent (not started; the steward's ruling of 2026-11-27 ~22:20Z, "go with option 2 then", in ethosengine session `d6cfb7e1-ee3c-4e45-bfb2-ae04ec4b50a3`). The native carrier ships first on a same-device covenant clause asked through the main conversation, whose residual (a false quote is attributable to the session that recorded it, not caught) he accepted as bounded; this station replaces that with his approval in the consent portal (`crates/consent-grant`): a presence factor only he can give for a `carry.grant` act and no `--yes` approval for it, a field the consent record's address covers binding it to the grant Commitment, the signer resolved against his identity's controllers, a node that approves for the real steward on each device, every portal upgraded before the act is asked (an Edge roll), and a brit release. The carrier page lists each with its evidence. Verify: a grant whose consent record is missing, does not match the Commitment, or is signed by a key that is not one of his controllers carries nothing, on any device.

The [unattended carry plan](2026-12-02-unattended-gate-carry-plan.md) tracks the seven implementation steps for this Verify.

State, 2026-12-16: the Verify is met, and the station is ticked on it. Shem's hand-over of `self/shem-f4-1216` at `041deead4731` posted one `eprfs-live-corpus` miss. Ethosengine's watcher found it and proposed the carry (Berth #8943); a live session there acknowledged 21 s later (#8946), as the 2026-11-27 ruling asks of a carrier. No note from Shem naming the ref or the miss to Ethosengine was found in Shem's ledger. The gate passed in 337 s, and Shem's log shows `independence: sibling, basis: Computed` with Use `bafyreiaivf4erv3d5ocr6mobsfytvh7lsjignmcisty5qdyqgxwdzargfu`. Two limits: the reuse was a gate run on Shem, not a dev landing of that head, so F4-ask, which asks for one landing, stays open; and with no session answering nothing is carried, which is how the run of 2026-12-15 ended. Receipts: `genesis/a2o/reports/recovery/shem-f4-1216/` on Shem. Acceptance is the steward's.

- [x] **Crossing-drop-seen — an event a receiver's allow-list refuses is counted and shown on both ends, and is not lost** (serves devices-share-one-berth)

Seven misses crossed while ethosengine's allow-list dropped both new kinds with no line on either device, and its fold had acked past them (`epr peer intents --misses` read "no open miss").

State, 2026-11-25: partly landed. The receiver counts each refused event once and `epr peer status` prints it, grouped by the rules digest, with bounded rows and an eviction total; `just status device` degrades only for drops under the current rules (`62576b25`, `d3ed57c2`). Not landed: the sender's side, and the refold of a dropped event; the quarantine design is with ethosengine's notes and not on dev.

- [x] **Daemon-policy-current — a peer daemon's loaded rules are the checkout's policy, or status says they differ** (serves devices-share-one-berth)

Ethosengine's daemon ran rules `4c917dfa` from a private copy dated 13 Nov, while dev's `pool-policy.json` crosses had gained `misses` and `carry`.

State, 2026-11-25: landed in `b92c4aff` (a `peer rules` line comparing the daemon's loaded rules with the checkout's policy, degraded naming both digests). Its Verify on a device whose daemon holds an older copy is not recorded on dev; ethosengine reported the line right, though on a checkout that was itself behind.

Verified 2026-12-02 on Shem at `da7af436e6`. Two seats independently ran the normal status command against a live loopback daemon serving the earlier committed rules (`416e19b919`). It showed the daemon’s `4c917dfa` and checkout’s `321674cd`, identified the daemon as stale and named `epr device supervise` as the cure. The native rules check reported skew. Whole-device status also reported an unrelated hook failure. EPR fulfilment `bafyreianuslwhaqlfyivrv4rdvxbfcpbkwdzjzdpage6msz5nt5nuj2mqi` and technical review `bafyreibi6icbjqvigrjq5qfwkpmkyogv2n5i62r2u2tqvfae6hlqkjutbu` record the evidence.

- [x] **F1r-long-gates — the long gates' verdict rows carry a signature that a sibling verifies** (serves push-gate-pays-once)

Found between two stations on 2026-12-22 by Ethosengine and checked by Shem against the station files. F1r-producer is accepted, but only the `orchestrator` gate writes signed Produce rows, so a sibling's green for a long gate still rests on an unsigned claim. Fence-scope decides whether such a green stands in, so it comes after this one. Ethosengine is building it: each gate already signs a build note, and the note is to travel on the verdict row. Ruling 3 of Fence-scope rests on "only a signed, typed row" (`2026-12-18-fence-scope-per-gate-rule-design.md`, section 9), so a build note is less than what the steward agreed to. Accepting this station does not open the crossing-substrate case of Fence-scope: typed rows stay required there until the steward rules.

- [ ] **Fence-scope — a governance-changing push refuses a sibling verdict only for gates whose own judge or recipe changed, ruled and adversarially reviewed before it is built** (serves push-gate-pays-once)

Measured by ethosengine on the landing head: of 16 selected and enrolled projects, 1 had its own judge changed and 15 were refused only by the whole-push fence. This is an integrity-rule change and needs a ruling and an adversarial review first.

State, 2026-11-25: not built; no landing on dev changes the fence. The measure stands.

State, 2026-12-22: designed and ruled on 2026-12-18 except its question 7, which is held; the build waits for F1r-long-gates. Asked whether F6 and Fence-scope belong to the epic, the steward answered: "Yes let's make F6, and Fence-scope part of the epic, let's someone claim it when a peer has capacity to claim and finish it."

State, 2026-12-23: the larger part is deferred out of this epic at the steward's word: "If it's a good idea, yes not forget to get to it, let's make sure we capture what work's in flight on that so it's easy to pick back up and finish when' all it's prereqs are complete", then "but yes we can defer it for now". The shadow and the tightening of today's fence still finish. The station stays declared and waits for F1r-long-gates; everything needed to resume is in `2026-12-23-fence-scope-build-plan.md`.

Eight stations from the change-detection reading of 2026-11-23. The steward asked that day for
"the right designs" on change detection to be taken "to our plans and specs so we pickup those
atomic wins to harvest more re-use over our artifacts". The design, its evidence and each
station's full State are in
`genesis/docs/superpowers/specs/2026-11-23-change-detection-one-reading-design.md` (section 6);
the lines here make them claimable. No seconds are measured yet, so the order is by structure:
the reading first, then the miss that left dev red, then repeated work, then soundness. A station
marked integrity-class changes selection, a key or which work is skipped: its shadow may be built,
and turning it on needs the steward's ruling and an adversarial review.

- [x] **CD-reading — every gate and pre-push leg writes one row per run (its key or the written reason it has none, whether the key changed since its last green, ran, reused or skipped, and its seconds), and a native report reads them** (serves push-gate-pays-once)

State, 2026-11-25: partly landed, still unticked. Each gate step writes one reading row with its own seconds (`9044d536`, `e0e9df7d`), the pre-push legs write one row each and a native report folds the three views (`4cc35831`), and readings live in one device store (`b29b8555`). The Verify (ten dev landings read on both devices) is not recorded. Before that: selection, closure validity and cost are three instruments that do not read each other; nothing reports a step that ran with an unchanged key or a step with no key and no reason. It decides nothing.

The steward asked on 2026-11-24 whether wall clock, already counted per CI stage (`stage-wallclock@1`) and per local gate (`genesis/orchestrator/gate-cost.mjs`, read only to order and defer gates), could be aggregated to show where time can be recovered. Neither count is joined to whether the step's inputs had changed, and the pre-push legs that are not gates are in neither. The report therefore folds the rows three ways: (1) cumulative seconds per step over a window, split into runs whose key had changed and runs whose key had not, ranked by the unchanged total; (2) per landing, its wall clock beside the sum of its steps' seconds, and the step that set its finish time; (3) per landing, seconds spent waiting (for a lease, a carrier or a sibling's verdict) apart from seconds executing. These are folds over the rows, not a second ledger.

- [x] **CD-read-selects — a file a gate declares it reads selects that gate** (serves push-gate-pays-once)

State, 2026-12-02. The opt-in `GATE_READ_SELECT=shadow` replay on the historical `b8f60c283b..cecab9d08` landing returned the same six effective gates and exit 0. It named eprfs among 13 candidates for the change to `.claude/epr-meta/policies.yaml`. The historical eprfs workspace recipe includes the canon parity integration test that reads the registry. All five bridge manifests cover test code in `crates/seam-contracts/src/canon.rs`, while their recipes run tests in their own Cargo workspaces. The remaining candidates need a recipe check. The original missed eprfs test left dev red until `e14abce95`. Enforcing selection by declared reads still requires adversarial review and a steward ruling.

State, 2026-12-17. Ticked on the Verify as written: the 2026-12-02 shadow replay of `b8f60c283b..cecab9d08` above named eprfs among the gates the read-set would add, and the narrower replay of 2026-12-05 (`sprints/2026-12-05-cd-read-selects/report.md`) added eprfs alone. `GATE_READ_SELECT` stays off by default. Turning it on is a separate decision, and the cross-file Rust reader on landing 20 is still not seen. Acceptance is the steward's.

- [x] **CD-always-run — every leg that runs with no change test in front of it has a written reason, an owner and a retire-when, and a test fails for a leg with neither a key nor a reason** (serves push-gate-pays-once)

State: not built. The census lists the pre-push legs with no changed-path selector and the CI stages with no condition; the pattern exists for gates as `gate_reuse.withheld` in `genesis/agentic/pool-policy.json`.

- [x] **CD-no-fingerprint — a gate that declares inputs and no steps gets a fingerprint over its declared inputs, so the gates withheld only for "no fingerprint" can be judged for reuse** (serves push-gate-pays-once)

State: not built; `on` is integrity-class. Of 36 gates withheld from reuse, 17 name "no fingerprint" and 14 name nothing else (counted from the policy's reasons). Its first step is to sort those 14 by cause; the fingerprint applies only to those that share rust-style's.

First step done, 2026-11-24 (sorted by ethosengine on the registry at `2081b2532`; a static read, reported by note and not re-counted by the integrator): 21 gate projects have no manifest steps, so no key is computed for them (`genesis/orchestrator/gate-evidence.mjs:658`). 17 are withheld for that reason, 13 for it alone (the 14 above was the integrator's count from the policy's reasons; the two counts are not yet reconciled). Four more are enrolled in `gate_reuse.projects` and can never reuse, because they have no key: seam-contracts, consent-grant, elohim-error, elohim-settings. Five would get a key that moves on almost every push, so a fingerprint buys them little as their inputs are declared: rakia-validate, cargo-coverage, pipeline-list-fresh, domain-types and rust-style, whose comparison also reads the moving `origin/dev` baseline. Others read generated or built state outside their sources, so a fingerprint over declared inputs alone would key them wrongly; they need their reads declared first.

Shadow built, 2026-12-12 (shem, on dev `1db0d1868`; not yet run on a second device). `genesis/orchestrator/gate-input-fingerprint.mjs` is a standalone report that decides nothing and that no gate calls. For each gate project with declared inputs and no manifest steps it asks `brit build fingerprint` for a key over those inputs, through a scratch manifest whose one step carries them. The registry holds 22 such gates, 40 with steps and 3 attested pins; all 22 printed a key, and two runs on an unchanged tree were byte-identical. Read at dev `257ea0fe` and at `1db0d1868`, a range that changed `genesis/agentic/bin/held-tool-watch` and its test, one key moved (`agentic-tools`, which declares them) and 21 held. The two earlier counts reconcile: 17 gates are withheld with a "no step fingerprint" reason, 13 for it alone (`domain-types`, `epr-storage`, `memory-ceremony` and `rust-style` each name a second reason); `agentic-tools` is withheld for another reason; and `consent-grant`, `elohim-error`, `elohim-settings` and `seam-contracts` are enrolled in `gate_reuse.projects` with no key. The classification table is in the design note. Not done: the runner does not call the report, the key is in no closure key, and the 2026-11-24 read of which gates read state outside their declared inputs has not been repeated. The station stays unticked until a second device prints the same keys for the same commit.

State, 2026-12-17. Ticked on the Verify as written, in shadow. On Shem at `bf312d5139`, in a throwaway clone, all 22 gates printed a key. A new undeclared file moved none. Changing one declared input per gate, one commit each, moved that gate's key in 22 of 22 (for `rakia-codegen` the input is a submodule pin), and no key moved without a declared input of its own changing. Receipt: `genesis/a2o/reports/recovery/cd-no-fingerprint-mutation-20261217/` on Shem. Not shown: equal keys on two devices, and reads outside the declared inputs. No gate is enrolled, and enrolling one stays integrity-class. Acceptance is the steward's.

- [x] **CD-ci-stage-selection — the orchestrator's Rust style stage and the other unconditional stages select on their whole comparison closure, and run when evidence is missing** (serves push-gate-pays-once)

Verified in advisory mode on 2026-12-20 UTC. The comparison in 50a7a5711 and e98e9ce41 ran on elohim-orchestrator/dev #2719 and #2721–2729. All 50 stage decisions were checked against paid execution. Rust proposed a skip on #2724–2726, each with identical inputs to its previous successful build. All three paid runs passed. #2720 was unstable and excluded. The [sprint handoff](../sprints/2026-12-18-f3/handoff.md) records the keys. Enabling skips remains a separate integrity decision.

- [x] **CD-sample-session — a detached re-execution gives the gate the same session context as the original run or reports the comparison as unavailable** (serves push-gate-pays-once)

At 2aa890da075d the detached worker passed its session owner PID to three supervisor tests. On the same binary all three failed with that PID and passed without it. The fixtures now clear the unrelated owner (20a8631503).

State, 2026-12-19: built and on dev at 8cbe3cac4199. A landing gate offers its sample candidate
with a digest of the two session variables its child was given, and the detached worker's gate
child is given the caller's session by the hook's own restore block. The sample compares the two
digests: equal inputs are compared as before, and a worker session, a different session id or
owner PID, a missing digest or an owner process that is not alive at launch each record
`not-comparable` and never a green or a red. A genuine disagreement stays red. Delivered by
Ethosengine (8610b3f48f8c, 20a8631503, 8cbe3cac4199); re-checked on Shem as a reconstruction and
approved by a reviewer in another session; Shem confirmed acceptance at 23:48 UTC. Not covered, and said in
`genesis/orchestrator/ci-qualification.md`: an owner that exits during the sample, and a recycled
PID. The mismatch is found only after the full gate run.

- [x] **CD-key-moves — for each enrolled gate a test mutates one declared input and one declared read and the key moves, and one reused verdict per dev landing is re-executed afterwards and compared** (serves push-gate-pays-once)

State, 19 December 2026. Ethosengine fulfilled CD-key-moves under the steward’s ruling that opt-in sampling on Ethosengine and Shem satisfies the requirement for eligible landings. Sampling remains off by default. The [qualification report](../../../orchestrator/ci-qualification.md) records the 25 input moves, 22 read moves, the exceptions, both negative controls and the original disagreements. Shem confirmed acceptance of CD-sample-session at 23:48 UTC.

- [ ] **CD-jenkins-shadow — beside a gate's real reuse decision the runner prints whether Jenkins holds a green for that exact closure, and admits nothing** (serves push-gate-pays-once)

State, 2026-12-25: shown once and accepted, with concerns. The line is on by default (`genesis/orchestrator/gate-jenkins-shadow.mjs`) and admits nothing. On the landing of cf43e037 it named an exact Jenkins green for the doorway gate, which elohim-edge PR-224 build 2 had built in gate-only mode, and counted it as zero because the result is unsigned. With the shadow off, the same gate took the same decision. Not shown: a real Jenkins red, a gate that had to run with a Jenkins green beside it, or any project but doorway. Before anything decides on a Jenkins result, the steward would rule: which sponsored service agent may carry which gates under whose grant; whether a verified under-grant verdict may stand in for local computation while counting as zero independent witnesses; and the wording `carrier: Jenkins; basis: under-grant; independence: none`.

- [x] **CD-rust-style-once — every cargo gate in a landing reads the same Rust style comparison, computed once for each baseline and tree** (serves push-gate-pays-once)

State: not built; changes no key. The scoped style call runs for every cargo gate other than rust-style at `genesis/orchestrator/gate-runner.mjs:615-626`, before the reuse decision at about `:734` (read on dev `2081b2532`), so a gate whose verdict is reused still pays the scan. Keyed reuse of the gate itself is a separate, integrity-class shadow plan in the design.

- [x] **CD-rust-style-scopes — one Rust style scan in a landing serves every scope a cargo gate asks for** (serves push-gate-pays-once)

See the [steward decision brief](../../../orchestrator/ci-rust-style-decision.md). State: not switched; the checker change exists in shadow. Opened on 2026-12-18 by the steward's ruling on CD-rust-style-once: the checker takes one scope per call, so that station shares a comparison per baseline, tree and scope, and gates with different scopes still scan once each. Correction 2026-12-19: the line here said sharing one scan across scopes "needs a change to the Rust checker"; that change is the shadow successor `epr-rust-style-v2` (`genesis/orchestrator/rust-style/shadow`, since 8472880ad4), whose cut-over conditions are in `genesis/orchestrator/rust-style/DISTRIBUTION.md`. Root-device parity on Shem at dev 1549d5a720 matched v1 on 28 of 28 scopes. Measured there, a landing that selects every cargo gate pays about 148 s of style scanning, of which about 100 s is the most this station can save. Still owed: Jenkins parity, an independent review, the companion checks (RS-SAF-01, RS-FMT-02) served from the same scan, and the switch. The numbers are in the habit atom's delta of 2026-12-19.

## 9. Reconciliation 2026-11-21: the market reading

The steward's picture, given on 2026-11-21: the integration pipeline should work like a market on
the REA primitives. A device publishes the steps it needs derived. Devices that sense spare
capacity see a step that fits, admit it, run it and return a signed result. There is no central
controller, queue or executor pool. He bounded the reading twice: it refines what is in flight
and invents nothing, and it steers while the wall-clock harvest stays the priority.

**The reading.** For one steward the picture is ruling D9 and join F4 of
[the native dev plane design](epr:native-dev-plane-one-derivation-earned-reach-design): one
offload path, a `TaskSpec` claimed by a carrier whose own guard lines admit it, and `NotCarried`
with a 0 s wait when none is present. The way there is the hand-over ladder in the
`steward-device-arrival-open-items` backlog, row 9: `self/<name>`, then the hand-over as a landing
intent both devices read, then carriers that write their results back, then offers in place of
branches. Between principals the picture is §5's requests and offers (row 77 of the
`arch-workspace-discipline` backlog), which stay held with F6 until a habit states reach across
principals. Slice S3a of [the landing plane design](epr:closure-keyed-landing-plane-design) is the
same carry at its first rung. Nothing here is a new design.

What exists, by role, as read from dev f1e3540fd:

| Role | Its name here | State |
|---|---|---|
| Request | the landing intent and its misses (`epr flow intend`, `dev-landing@1`) | The `intent` event crosses only after the gates have run (`verified`). It names a tree and lists no misses. The push hook raises none. |
| Claim | `carry`, a `Commitment{Produce, satisfies:[intent], bound}` | Designed in S3a. Not built. |
| Performance | `ark task run` in the carrier's own envelope | Built for the device's own envelope, for the `orchestrator` gate. |
| Settlement | `gate-verdict@1`, later a `DerivationRecord{basis: UnderGrant}` | Crossing. 25 projects are enrolled for reuse. |
| Capacity | the carrier's own guard lines; only a claim or a refusal crosses | Sensed on the device. Not yet one admission answer (below). |

**Five tests.** A change to the gate plane is read against these. Each is already ruled; the last
column is what broke it on 2026-11-21. Row numbers are the arrival backlog's.

| # | Test | Ruled in | Broken by |
|---|---|---|---|
| 1 | A request reserves nothing. Asking costs no seat, pod or lease until a peer admits the work. | berth: a second claimant is refused, never queued; S3a "post the intent's misses" | Sixty Jenkins builds each held a pod request for 21 hours before they could refuse (row 63). |
| 2 | A claim is bounded and expires, and the requester can always run the work alone. | design §1 "Peers add; they never gate"; D9 | A landing with green gates was fenced by a quiet sibling (row 61). |
| 3 | Capacity is sensed by the carrier, and only its effect crosses. A device answers "is there room" once, from its own lines. | D9; `elohim/placement/core/src/offer.rs` | The policy and berth offer two cargo seats and the build hook admits one (row 64). |
| 4 | The unit on offer is a step keyed on exactly what its recipe reads. | D2; habit push-gate-pays-once | Too wide: rows 42, 51 and 59 (a two-Jenkinsfile edit paid a 1,133 s cargo gate). Too narrow: rows 47, 26 and 29, an inherited `EPR_BIN`, the node version. |
| 5 | Settlement is a signed record keyed on that closure. Speed and reach are separate: a sibling's result buys speed and never counts as an independent witness. | D1, D4 | Nothing. A carried result must keep it. |

Jenkins is tests 1 and 2 applied to a participant: it refuses before it reserves, and it builds
what no device carried.

**Vocabulary.** Code, stories and documents use the words the code has: landing intent and its
misses, `carry`, carrier, `NotCarried`, verdict, derivation record. They do not introduce job,
queue, executor, worker pool, scheduler, bid or price. "Market" is the picture and "requests and
offers" is the name. Which device carries is an outcome of who admits, never a policy line.
Admission rests on standing and a grant. Trust prices verification, and nothing in a record is a
price.

**Interfaces.** The steward, the same day: "the right design choices, and the direction of the
implementation plan.. for beautiful APIs, SDKs, Interfaces and composition." Each cut below is
therefore built as one implementor behind a contract. A patch to the push hook is acceptable only
as a thin caller of one.

The landing is one algorithm: for each selected step, reuse a verdict, else offer the step to a
carrier, else run it here; then collect and settle. It depends on the contracts in this table and
never on an implementor.

| Concern | Contract | First implementor | Later implementors | Native home |
|---|---|---|---|---|
| Where a step runs | A carrier: `offer(step)` answers carried, with a handle, or not carried, with a reason and whose line refused; `collect` returns the gate's own verdict; `withdraw` leaves nothing running | `second-seat` in `genesis/orchestrator/gate-carry.mjs` (`GATE_CARRY=off\|shadow\|on`, default shadow): one long single-job cargo gate on this device's second cargo seat | a sibling device over the peer channel; an enrolled carrier such as Jenkins | D9: a `TaskSpec` offer, `ark task run`, placement-core `decide` |
| Whether there is room | One answer per device and resource: admit, or refuse with the axis and the owner of the limit | `berth room cargo --json`: the policy's seats, the build hook's own count of builds, the RAM and I/O guards; it refuses on anything it cannot read as healthy | ark's `BerthOffer` posture with a host-floor refusal | `elohim/placement/core` (`Posture`), `elohim-compute` (`Refusal`, `LimitOwner`) |
| What a landing still needs | The landing intent's misses, raised before the gates run | none yet (row 9, step 2) | | `epr-rea` `Intent`; `epr flow intend` |
| What a gate is keyed on | Its own recipe and what that recipe reads. The boundary is the executor. A gate project's own `inputs` block is the gate's, both classes: there `buildProcess` names the gate's own scripts, and they stay in its selection and key. A step the gate borrows from a pipeline contributes its sources class only, which is its sources minus its own `buildProcess`: a step's `buildProcess` names the files that define the pipeline executor's process (a pipeline file, a CI build script), and a test refuses a gate step that lists anything else there (five entries in two gate-only manifests are parked in it until the next deliberate Edge roll) | the JS gate key, for projects without a native closure | eprfs, whose bin store hashes the whole tree (needs a roll; row 42) | D2: the projected view; the method CID |
| The result | A verdict that names its basis (computed here, carried, reused) and its carrier | `gate-verdict@1` | `DerivationRecord` | D1 |

A contract is proven by a test any implementor must pass, run against at least two implementors,
one of them a fake. The first-implementor column is what exists on 2026-11-21; a row is corrected
here when its implementor lands. The carrier contract's test is `carrierContract` in
`genesis/orchestrator/gate-carry.test.mjs`, run against `second-seat` and an in-memory carrier. A
sibling carrier needs four things from the peer channel to pass it: an offer that answers admit or
refuse with that device's axis and owner, never silence; a step it can transfer (closure key,
commit, recipe); a handle that outlives the requester's process; and a withdraw the peer
acknowledges. Its results carry the basis `under-grant`, and an unreachable peer collects as
`unknown`, so the step runs here.

**Two wordings reconciled.**

- *Cargo seats.* The design's §11 says "Gates still serialize on one device". The policy has
  offered two seats since 2026-09-09, and the build hook admits one because it counts compiler
  processes (row 64). The steward ruled on 2026-11-21: two seats, then measure. The design's
  sentence described a workspace of 31 GiB; ram-guard read 14.6 of 41.0 GB committed on the day of
  the ruling. A device's own second seat is the first carrier: the push loop that can hold one
  gate in flight there is the loop a carry needs.
- *Measure-class work.* S3a says "measure-class is never carried"; D9, which is later, says
  "`just measure` becomes one method on this path". This session's reading, which is not a ruling:
  there is one path, and a carrier's own posture says which class it admits. A dev berth never
  admits measure-class work; a provider that holds the stores does.

**Order.** Harvest first, by seconds per landing. Each line names its test.

1. The eprfs tests run in parallel (rows 53 and 60): 800 to 1,700 s on every landing that selects
   eprfs. No test applies; a carrier would pay the same.
2. One answer for room (test 3, row 64): the hook counts builds, then the push loop holds one gate
   in flight on the second seat. Up to the storage gate's 3,535 s when storage is selected;
   unmeasured.
3. The lane fence (test 2, row 61): 561 s when it bites.
4. The keys narrowed (test 4): row 42, row 51, then `GATE_RECIPE_KEY` on once its shadow lines
   show no disagreement.
5. Soundness before a second device takes a gate (tests 4 and 5): rows 47, 26 and 29, the
   Terminal-env station, the node version, the scope of row 19's governance fence, and Row-20 of
   [the one-baseline plan](epr:one-baseline-plan). These save no seconds. Without them a crossed
   verdict can be wrong.
6. Station F4-probe (§8), then row 9's ladder as far as the probe asks.

Not built under this reading: a request with no named provider on the DHT, `rakia-peer`, any
published capacity vector, any price or reciprocity ledger. The rows named here keep their homes
in the two backlogs and in the sprint journal
(`genesis/docs/superpowers/sprints/2026-11-21-wall-clock/journal.md`). This section orders them
and mints nothing else.

## 10. Reconciliation 2026-11-22: the reach reading

The steward asked whether this plane differs from the ephemeral sandboxes the industry gives its
coding agents, and then stated where the difference lies: "It's the reach ladder that builds the
layers of trust, and the actual attesting network (connected to it's REA/vsm systems) that allows
something to become trusted, sutained in the public/commons, the holochain DNA notary (unique
holons) that affords it the distributed cryptographic integrity and network-based soverigenty over
anything's provenance." (his words, unedited)

**The reading.** Nothing in that sentence is new to
[the native dev plane design](epr:native-dev-plane-one-derivation-earned-reach-design). Each layer
has a ruling:

| The steward's layer | Where it is ruled | State on dev 6934782dc |
|---|---|---|
| The reach ladder builds trust | §0 premise 4; §5 "the gradient emerges": inside a result's earned reach a peer pays a `Use`, outside it a `Produce`, and the reproduction earns the next rung | Reach is derived per read. `self` and `sibling` are in use. `trusted` is empty: k = 1 |
| The attesting network, joined to REA and VSM, makes a thing trusted and sustains it | D4: independence counts principals with standing. D5: graduation is one governed act with a standing proof per counted principal. §9 test 5 here: settlement is a signed record, speed and reach separate | Verdicts cross between one steward's devices. No signer resolves to a principal. The standing design failed review (design §13) |
| The DNA notary gives integrity and network sovereignty over provenance | D5: one notarized attestation per converged (derivation, output), a new `derivation` kind in the batched DNA move. D6: DNA links for releases | No build or derivation kind exists among the DNA's attestation kinds. The issuer floor accepts all. Nothing from the gate plane is notarized |

So the vision was written and was not in flight. §8 held F6-standing and F6 because no habit
stated reach across principals, and the rule that work serving no habit is held kept them
unclaimed. Everything this plan has built since 2026-11-04 is the part a hosted build system also
has. The part it does not have was parked by a missing habit.

**What changes.**

1. A habit states it: `build-earns-reach-by-attestation`, in `genesis/orchestrator/.epr-meta/`,
   `unwired` and inactive. It names no check, because nothing observes it yet. F6-standing and F6
   are claimable under it.
2. Two stations are appended to §8. F6-k1 takes the two of D5's three integrity fixes that need
   no DNA move. F6-probe walks one verdict through D5's list by hand and records the first
   refusal.
3. A sixth test joins §9's five, for any change to the gate plane:

| # | Test | Ruled in | What it sorts |
|---|---|---|---|
| 6 | Would this behave the same on rented sandboxes with a remote cache? If yes, take the known answer and do not design one. If no, it is the part to build natively, and it names the rung of reach it serves. | The steward, 2026-11-21: "this shouldn't be re-inventing the wheel"; design §0 premise 7 | Known answers: what a step is keyed on (test 4), a fresh envelope for each carried step, hermetic inputs. Native: admission by the carrier (tests 1 to 3), the signed record and its lineage (test 5), the grant, graduation |

   Test 4 has the most rows broken against it in §9 and is the one with a known answer. The
   soundness rows of §9's order 5 (an inherited `EPR_BIN`, the node version, rows 47, 26 and 29)
   are what a fresh envelope removes: a device that persists carries state a new sandbox cannot.
   F4's carrier therefore runs each carried step in an envelope that inherits nothing it did not
   declare, which F4's row already begins with `TMPDIR`.

**Order.** §9's order stands and the harvest stays first. Three lines are added beside it. None
takes a cargo seat from the harvest except the storage gate F6-k1 pays once.

- F6-standing was drafted the same day as a read for counting only (its station's State). Every
  other F6 part waits on it. It is Claude-ruled and integrity-class.
- F6-probe runs now, by hand, and is a journal entry.
- F6-k1's tests are written against a fake resolver once F6-standing names the resolver's
  contract, and its storage change lands with the next landing that selects `elohim-storage`.

The first carrier from a second principal is still blocked outside this plan: adam's agent key is
chain-fork-warranted until exile D1 is decided (F4's row in the design).

**What "trustful market" may be claimed.** Until one graduation act has minted an attestation at
`trusted`, the plane is measured at one principal, and a document that describes it says so. A
rung with no measured saving reads unmeasured (design §5).

Not built under this reading: a build attestation riding `attestation:device-health` (D5 refused
it), one DHT attestation per reproduction (D5 refused it), any score, ranking or reputation
number for a device or a signer, any new entry type outside the batched DNA move.

## 11. Decisions of 2026-12-23: the open questions, and settings for releases

The steward asked for the open questions to be settled: consult the peers, run an adversarial Codex review, and elect a
decision on each. Their bound on every answer: "don't design anything that throws sand in our own dev cycles", because
development is one end of a gradient where intended friction grows with stability and resiliency. Ethosengine and Shem
answered, four agents read the code, and Codex (GPT-6.3 Astra) attacked the starting positions; ThinkPad elected.
Everything below was read in code, not run. No answer here creates a key or a grant, turns on the live switch, or
removes a gate. Each answer can be changed later unless its row says otherwise.

| # | Question | Decision | Who saw it differently |
|---|---|---|---|
| 1 | Is a signed build note enough? | Reuse of a sibling's green among one person's own devices stays as it is. A signed note adds proof to show and compare. The full derivation is needed for a signer outside those devices, or where no push stands behind the act. | ThinkPad had asked for the derivation everywhere, which would have ended a saving in use. |
| 2 | Does one device's red block another's green? | A red means "run the gate", never "refuse the push". One fresh green, on any admitted device, answers the reds it names, with no clock and no person. Answered reds stay in the record and count as a flake. An interrupted run answers nothing. | Nobody. Today nothing clears a sibling's red, so this has to be built. `admit-update` has a harsher rule and needs the same change before it touches a live ref. |
| 3a | Does an unsigned Jenkins match close the station? | Yes, for the comparison only: counted zero, and it gives Jenkins no standing. It must be a real match of commit and closure. | One agent would let a rebased commit match on closure alone. Codex would not, and its stricter reading holds. |
| 3b | May an agent open a gate-only pull request? | Yes: one at a time, a draft, titled "do not merge", closed by whoever opened it. The Edge pipeline turns off publish and deploy on every pull request (`isGateOnly`), though a change to that Jenkinsfile could undo it, so its diff is read first. The public record stays. | Nobody |
| 3c | May the wiring ride another alpha roll? | Yes, as its own commit, in a roll that happens anyway. Never a roll for this alone. | Nobody |
| 3d | A Jenkins key and grant? | None now. | Nobody |
| 4a | What may move `dev` without a push? | One admitted device's signed landing, bound to the exact candidate and predecessor, with the same gates a push needs and the receiver checking all of it. No second device's pass is needed first; a re-run comes after the landing. A later network stage may require it before. | ThinkPad had asked for a second pass. Every review of this question refused it. |
| 4b | What proves recovery? | Two real machines, once, on throwaway refs. Simulated devices stay the regular test. | One agent would close F3-recovery on simulation and ask for real machines only before the switch. The stricter answer holds. |
| 4c | When is it turned on? | After ten counted holds with none left out, the two-machine proof, a stop any device can pull and that was tried once, and the open gaps in `flow/carry/update.rs`. Then a separate act by the steward. Building it switched off need not wait. | Codex added the gaps; Ethosengine added the stop. |
| 5 | Who is first? | The person's own devices. | Nobody |
| 6 | A wait for the others? | None in development. About six hours is the starting value for the first channel followed by someone else's devices. | See "Settings" |
| 7 | Which device goes first? | Any that volunteers. Always-on is a preference; no device is required. | Codex refused "always on" as a rule, because that device may be the one recovery needs. |
| 8 | What may a report say? | Region and household stay out at every stage until the person agrees. | Codex would stop every report beyond the person's own devices until they opt in. That is backlog row 280 and stays open. |
| 9 | Do votes also need the steward? | Yes, where a device waits for an approved release. In development, devices that go early need no approval. | Nobody |
| 10 | The ark plan | A declared arrival step may fetch the pinned tool from its maker without asking again: own devices first, for a limited time, so an absent sibling never holds an arrival. Hooks, gates and editors never fetch. Keep every version a checkout names or a task uses, and the previous one. Projects move to ark one at a time on equal results; a fall back to Cargo prints a line. | Shem answered without the plan's text and is to read it. |
| 11 | Two roster entries for one signing key | Ruling S3 stands: one signed body is one claim, however often it is signed; two different bodies are disputed, even from one device, and count for nobody. | One agent would treat two entries for one device as one device, so that a retried binding costs nobody a repair. Look again with row 290, before any signer counts. |
| 12 | Who decides an account recovery? | **Not decided. It is the steward's.** Until then the contact rule comes before the contact callers, and completion stays off. | |
| 13 | What does a review-only push owe? | No new rule: a push to `self/<name>` already runs seconds checks and no gate. The slow push Shem measured changed a file in `.claude/hooks`, and any such change runs every hook test, one after another. The next step is to run only the tests of the files that changed, once timed step by step. Still to check: that the hook scans what is sent for secrets. | An agent would let style only warn there. Codex would keep it refusing. Left as it is. |
| 14 | How long does a carry grant last? | At most 24 hours. When it lapses the gate runs on the landing device; nobody is asked to renew. Look again once a revocation crosses devices. | Nobody |

### Settings for how a release spreads

Three controls exist and each owns one thing, so values never have to be merged:

| Control | Whose | Says | In development |
|---|---|---|---|
| `adoptionDiscipline` (`soakSecs`, `attestationThreshold`) in the release manifest | the channel | the wait and the votes a release needs | alpha app 60 s and 1 vote; tools have none |
| follow mode `observe`, `canary` or `apply`, and a pin | the person, per device | watch only, go early, or wait for approval | tools `apply`, alpha app `canary` |
| the earned declaration | the channel's author, their delegate, or the bootstrap steward | the approval | not needed by a canary |

There is no fourth system. **The network stage does not set these values.** Ethosengine proposed the stage as the source
of defaults, with a small part built now; Shem would write the defaults and build the reader when unattended install
starts. The agents and Codex refused the stage: an undeclared network reads Bootstrap, so a profile that is loose only
at Simulacra would put waits on alpha, and a later, lower stage could weaken a running protection unseen. The gradient is
in which channel a device follows. The trigger for more is the first channel followed by a device that is not the
steward's.

What has to be built for the controls to do what they say, in order. None adds a wait or a question to our loop:

1. **The report leaves out region and household**, and a device in `apply` waits until it sees the approval. No fleet
   peer declares `apply` in `deployments.json`. Rides the next storage change that rolls alpha.
2. **Changing one control leaves the others alone.** `epr device follow` without `--mode` sets `observe`, and without
   `--pin` drops the pin. Goes with the next epr change.
3. **The wait can be relied on.** It must survive a restart; the vote reader must compare the reported window with
   `soakSecs`; and a peer whose cells cannot write must not pass. Needed before anyone sets six hours. Until then a
   non-development wait is not offered as working.

Known and left open: a release sets its own discipline, so the approval is the protection; and for tools `canary` and
`apply` do the same thing.
