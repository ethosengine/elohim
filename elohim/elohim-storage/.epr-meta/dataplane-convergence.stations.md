---
epr-stations-version: 1
habit: dataplane-convergence
version: 14
---

- **A4-declare-fanout** — retire the DECLARE_ONLY fan-out from the App pipeline; verifyProjectedHeads stays as the measurement

  After: N1, N2, N3

- **N1** — ArtifactClass::AppBundle and the release-manifest schema app-bundle class

- **N2** — verify.rs AppBundle shape, envelope skip and verify_app_bundle_boots

- **N3** — AppBundleVehicle writes every bound slug in one transaction, plus the head_adoption Held predicate

- **N4** — doorway candidate channel through storage handle_content_head for a bound slug

- **N6** — household app-bundle-elected-delivery.feature, then fleet; retire prologue leg 4b and the app to edge dependsOn

- **A4** — `just mesh preflight` prints one admitted-or-refused line per mesh binary

  Verify: preflight output on both devices; a deliberately foreign binary is refused with its axis.

- **K4** — a second output under one key narrows the holders (to the set's named CID, or by trust policy) and is recorded as divergence evidence, instead of refusing the fetch

  Verify: a test with two differing outputs under one key fetches from the agreeing holder and records one divergence observation.

- **K5** — holder lookup by output CID over the same `Produce` fold, and a fewer-than-N-holders warning read from it

  Verify: a lookup by `env:output` returns the same holders as the key lookup for a single-variant family.

- **K12** — `env:reach` on every `Produce`, derived as the narrowest input reach (`epr::Reach`), and the peer gate serving when the requester's relationship meets it, with `berth.artifacts.serves` as a narrowing list (spec §7.8). H12 ruled 2026-11-12 (option B, `sprints/2026-11-11-host-compatibility/rulings-2026-11-12.md`); K12 may start

  Verify: with an unchanged `pool-policy.json`, an admitted device of the person draws a `self` floor (an unattributed floor is `self`) and a `self` mesh build without a new grant row; a `private` artifact, or one with an input the derivation cannot classify, refuses; a record with no `env:reach` slot is served only by a `serves` row naming its method, as today; a `serves` row whose audience excludes the requester denies even when reach allows; nothing above `self` is served under H12.

- **V1** — a content-addressed `VariantSet` document; `ArtifactRef` and `RuntimeManifest` may pin one; the berth records the variant its device resolved

  Verify: one manifest CID resolves to different variants on the two devices; both berth records shown.

- **V3** — a second admission path in the fetch daemon for adapted variants: set CID and member CID with no key, with typed refusals `not-in-set`, `set-not-accepted`, `attestation-insufficient`

  Verify: one admitted and three refused fetches, each refusal naming its reason; output and chunk CID checks unchanged.

- **V6** — contribution to a binary family as an attributed, valued event (spec §7 framing): an adapted variant, a packed floor or a replication of a family's leaves is recorded as a `Commitment` naming the collective (an ordinary, network-type `Collective`; nothing binary-specific), reusing the commons-pool-as-collective-party shape (no new entry type), with REA `EconomicEvent`s when others draw on it. BLOCKED on the commons-pool slice (held, no habit) and on elohim-storage's per-object custody and collection health (`arch-dataplane-refactor-backlog` row 23)

  Verify: an adapted variant appended to a family on one device is credited to its contributor; a second device's fetch of it records a draw against the collective; the family's health reads the collection-health fold from elohim-storage, not an artifact-store count.

- **F1** — the five rails (attributed, addressed subject, declared kind and reach, one identity derivation, pain folded from a declared bound) proposed to the algedonic design's steward as an amendment to `2026-08-10-algedonic-feedback-signal-design.md`

  Verify: the amendment is in the algedonic spec with its steward's ruling noted, or the refusal and its reason are recorded on this plan.

- **F2** — an audit table in this plan's lane F report: each feedback implementation (CI, runtime and deprecation ledgers, gate tap, ark witness, brit attestations, `epr flow` notes, storage observations, a2o sprint reports, brit command use) against the five rails

  Verify: every implementation has a row with file references; each failed rail names the smallest change that would meet it.

- **F4** — convert one: the a2o sprint-report reporter also records each finding as a flow observation on the household attestation's system-under-test CID, following the Jenkins bridge and brit parity-observation pattern; the 12-hex fingerprint stays as an index key

  Verify: one household run's findings are read back with `epr flow` by subject CID and kind, alongside a ci finding projected by the Jenkins bridge.

- **F5** — the misfits recorded as open decisions on the rails amendment, not forced: witness identity for a node, service or ark; a verb for failure distinct from dismissal; close-by-delete in the runtime ledger vs append-only records

  Verify: each misfit has an owner and a stated question in the algedonic spec or this plan.

- **X2** — open frontier, each a later plan: second architecture (rung H6), the `Wasm` driver (H7), one accelerator axis (H8), the immune loop on two devices (H11), a finding reach narrower than the steward's crossing (review B4), and commons-rung holders for wider reach (review G4)

  Verify: each frontier item has a named home (backlog entry or spec section) before this plan closes.

- **V5** — probation before adoption: a new variant becomes current only after a health window; a death in the window restores the previous variant automatically, records the witness, and withdraws the variant's claim for that host class

  Verify: under emulation, a v3 variant adopted on a v2 host dies with an illegal instruction, the previous variant is running again with no person acting, and the witness names the variant and the ISA clause.

- **R2** — the walk as a recipe: propose a `host-reconciliation` process specification for `.claude/epr-meta/recipes.yaml` with one stage per step of spec §7.6 (exception, restore, pain, finding, variant, proof, reach) and the floor checks as edge validators; the registry's steward rules before it lands

  Verify: the proposed recipe is in the item's report with each validator named against an existing check or a gap item in this plan; the steward's ruling is recorded as a note on this plan.

- **R3** — dogfood one walk: an agent takes a real failure (the v3-on-v2 case from K6 or V5) through every step of the recipe, recording each step as a `Process` under it, and stops where a step's gap is still open, naming it

  Verify: `epr flow ledger` on the walk's first record shows the chain of steps taken; the report lists the step where it stopped and the gap item that blocks it.

- **S5** — a story for reuse through a channel: one device's elohim repairs a variant and publishes it on a repair channel at the steward's reach; a second device of the same class follows that channel and adopts the repair after probation; a third device of another class follows it and is told nothing there fits it

  Verify: `@concern:dataplane-convergence`; one fresh blind reader returns READY with no correctness finding.

- **S6** — the next scenarios in the unseen-device arc, extending S3's `devflow/unseen-device-builds-its-variant.feature` (or a new file that cites it, so the story stays in one place), for the binary as a collective (spec §7 framing): a person whose device class nobody has seen runs the family's portable variant on day one, contributes an adaptation for their hardware, and later sees that adaptation become what other devices of their class rely on, with the contribution credited to them

  Verify: `@concern:dataplane-convergence`; its author runs the a2o blind-reader loop (one fresh reader returns READY with no correctness finding; S3's run does not carry over); the story speaks of a generic collective and names no artifact-store-specific mechanism the framing table does not map to an existing EPR concept.

- **C1** — a channel head names a variant-set CID: resolve ark's `ArtifactRef::Channel` through the device's declared `follows`, reusing storage's release-channel id rule (`elohim/elohim-storage/src/release_channel.rs`) and the steward-space compare-and-swap head move

  Verify: one channel head resolves to different admitted variants on the two devices; a stale head move is refused and the second writer re-reads and appends.

- **C2** — creating a channel records its steward, reach (private by default), family and suite; a repair channel is opened by the R3 walk for its adapted variant

  Verify: the R3 walk's report names the repair channel and its record; the channel is not readable outside its reach.

- **C4** — channel discovery inside the steward's devices (channel id, family, suite; not followers), and the commons-reach listing named as a missing node with the commons rung of spec §7.2

  Verify: an elohim on one device lists the channels carrying a family from the steward space; the missing node for commons reach is recorded in the spec or the backlog.

- **K13** — `epr artifact requires --output <cid>`: a read-only verb that returns a recorded output's requirement (the `env:requires` CID and the document bytes) and whether this device recorded the `Produce`, checked against this device's key and not taken from a flag; it is the missing node A4 part 2 names

  Verify: on both devices the verb returns the mesh storage binary's requirement and `self: true`; for a sibling's fetched output it returns `self: false`; an output with no slot prints `unmeasured`.

- **PP-T1.1** — **Step 1: extract the stage body.** Replace the two `catchError` blocks inside `container('builder') { … }` at `:2670-2687` with one line: `runDataplaneValidation()`. Keep the `container('builder')` wrapper and the stage's `when`/`post` untouched.

- **PP-T1.2** — **Step 2: write the helper** immediately after `runMeshQuiesceMeasure()`:

- **PP-T1.3** — **Step 3: size check.** Run `bash genesis/orchestrator/scripts/check-jenkinsfile-method-size.sh`. Expected: the `elohim/holochain/Jenkinsfile` pipeline{} byte count is **below 64108** (the body left the block). Record the number in the commit message.

- **PP-T1.4** — **Step 4: Groovy sanity.** Run `git diff elohim/holochain/Jenkinsfile | grep -c '^[-+]' ` and eyeball braces; then `just gate elohim/holochain` (the manifest project owning the Jenkinsfile — if the gate names no step for Groovy, say so in the commit rather than inventing one).

- **PP-T1.5** — **Step 5: COORDSWAP defer verdict.** In `scripts/ci/fleet-coordswap.sh` `run_rolling_apply`, when `call_sync` returns `LAST_HTTP_CODE = 000` (connect refused / no route), record the peer as `deferred` instead of `failed-pre-check` / `failed-apply` and continue to the next peer instead of `return 1`; at the end, `return 4` if any peer was deferred and none failed. In `fleet-coordswap-dispatch.sh`, add a branch:

- **PP-T1.6** — **Step 6: test the defer path without a fleet.** `bash scripts/ci/fleet-coordswap.sh --happ /dev/null --peers 'x=http://127.0.0.1:9' --apply --timeout 5 --json; echo EXIT=$?` — expected: the JSON report shows `"status":"deferred"` for peer `x` and `EXIT=4`. Then the dispatch wrapper with the same peer prints the `COORDSWAP: DEFERRED` line and exits 0.

- **PP-T1.7** — **Step 7: atom + delta.** Set the backlog atom's `status:` to `"in-tree"` and append one dated line naming the two edits. Put this in the commit message: `HABIT-DELTA: quiesce leg bounded (55 min, warn-only on deploy, strict on validate-only) + COORDSWAP deferred verdict — fleet-unproven until the next edge build shows UNSTABLE-not-ABORTED`.

- **PP-T1.8** — **Step 8: commit** (path-limited): the Jenkinsfile, the two scripts, the atom.

- **PP-T2.1** — **Step 1: decide the act per LAYERS.md, not per habit.** federation-deploy asserts that TWO doorways on the alpha fleet agree — Act II ("adam's household federates; doorway B becomes adam's") by definition. Change the feature-level tag line from `@act:i` to `@act:ii`. Every scenario in the file is a two-doorway fleet claim, so no per-scenario act tags are added (two act tags on one scenario is an authoring error).

- **PP-T2.2** — **Step 2: update the "Live state observed" block** with the 2026-09-02 probe (both doorways `/` → 200; blobHash `sha256-f0f0e637…` on elohim.host vs `sha256-04ae4310…` on alpha-A; same dhtAnchor) and state plainly: scenario 2's two conditions hold live; the remaining red is version divergence (the final scenario). Do not remove the 2026-06-29 baseline — it is the history.

- **PP-T2.3** — **Step 3: run the act gate locally.** `cd genesis/a2o && node ./scripts/gherkin-prepush-lint.mjs` (expect `parsed N feature files`, exit 0) and `pnpm scan:coverage` (expect no `MULTIPLE ACT TAGS` warning for this file).

- **PP-T2.4** — **Step 4: blind-reader loop.** Dispatch a fresh `blind-reader` with only the feature path and profile `a2o-story`; revise; repeat until READY.

- **PP-T2.5** — **Step 5: supersede D5's framing.** In the D5 atom, set `status:` to `"superseded-in-code"` and append a 2026-09-02 note: bytes are seeded once per deploy, `authorHeadOnce` + `DECLARE_ONLY` carry the head, `API_KEY_SEED` is deployed; the pointer-propagation gap it names is closed, the open item is head *election* under restart arc churn (cite `sovereign-peer-network-read-no-authorities.md`).

- **PP-T2.6** — **Step 6: habit delta (commit-message line only).** `HABIT-DELTA: 2026-09-02 live probe — federation-deploy scenario 2 conditions hold on both doorways; the two serve different blobHashes (divergence, scenario 4 `@wip`); feature re-acted to `@act:ii` so the fleet lane measures it for the first time. NO status flip: caughtUp false on both, divergence open.`

- **PP-T2.7** — **Step 7: commit** the feature and the D5 atom.

- **PP-T3.1** — **Step 1: preflight prints, then refuses.** Before the fork-pair refusal at `hc-start.sh:198-217`, print a checklist (one line each, `✓`/`✗`): fork `holochain`+`hc` pair found (path), `CONDUCTOR_APP_PORT` (4485 default, note the household 4445/4455/4465 range), `CONDUCTOR_ARC_FACTOR`, hApp source (`fetch-deployed-dna.sh` vs `FORCE_LOCAL_HAPP`), `DOORWAY_AUTH` posture (and whether `mongod` resolves), `CONDUCTOR_RELEASE_CHANNELS` (unset = not following). The existing refusal text stays; it now follows the checklist.

- **PP-T3.2** — **Step 2: channel passthrough.** In the storage launch block (`:453-480`), if `CONDUCTOR_RELEASE_CHANNELS` is set, export `ELOHIM_RELEASE_CHANNELS="$CONDUCTOR_RELEASE_CHANNELS"` for the storage process only, and print `following: <value>`; otherwise print `following: (none — set CONDUCTOR_RELEASE_CHANNELS=<channel>=observe to ride a release channel)`.

- **PP-T3.3** — **Step 3: justfile help.** In the `dev conductor` recipe, add the one-line usage `just dev conductor alpha [CONDUCTOR_RELEASE_CHANNELS=<channel>=observe]` to the existing comment/echo. No new recipe.

- **PP-T3.4** — **Step 4: receipt script.** `device-peer-receipt.ts` takes `--storage <url>` (default `http://127.0.0.1:8090`) and `--doorway <url>` (default `https://doorway-alpha.elohim.host`) and prints, one per line with a `PASS`/`FAIL`/`SKIP` and the measured value: station 1 joined (`/p2p/status` lists ≥1 remote peer, elapsed since process start), following (`/admin/adoption` lists the channel or `SKIP not following`), station 2 pulled (`SKIP` — gated on the backlog gaps, printed honestly), station 3 recognised (`SKIP` — `bind_identity` unshipped). Exit 0 if every non-SKIP line is PASS. Write it so it never starts a process.

- **PP-T3.5** — **Step 5: verify without running the stack.** `bash -n app/elohim-app/scripts/hc-start.sh`; `shellcheck app/elohim-app/scripts/hc-start.sh` if available (report, do not chase pre-existing warnings); `cd genesis/a2o && pnpm exec tsx scripts/device-peer-receipt.ts --storage http://127.0.0.1:9 --doorway http://127.0.0.1:9` → every line `FAIL`/`SKIP` with a connection-refused reason, exit 1.

- **PP-T3.6** — **Step 6: commit.** `HABIT-DELTA: device-peer preflight checklist + release-channel passthrough + receipt script (unmeasured against alpha until the operator runs `just dev conductor alpha`)`. Commit the three files.

- **PP-T4.1** — Write the failing test first: a `VerifiedTrustContext` built from a handshake with empty vectors has `reach_ceiling == "unverified"` (today: `"public"`), and one built from a verified household membership has `"trusted"`.

- **PP-T4.2** — Sender fills `membership_cids` / `relationship_cids` / `stewardship_cids` from the node's own rows and presents the steward agent key, not the libp2p peer id.

- **PP-T4.3** — Receiver (both libp2p arms and `TrustService::handle`) calls `verify_trust_context` through `hc_registry.imagodei_client()`; `calculate_reach_ceiling` gains the commitment input (`rea_commitments` active `replicates-*` between the two agents → `trusted`).

- **PP-T4.4** — One derivation function, two callers, one contract test asserting equality.

- **PP-T4.5** — `just gate elohim-storage` green (`EXIT=` echoed on its own line, never judged from piped output). Then `just test mesh '@concern:trust-priced-sync'` on the household mesh: scenario 1 green is the receipt.

- **PP-T4.6** — Habit delta + commit.

- **PP-T6.1** — **Floor (from the ceremony session, 2026-09-02):** `conductor-call-is-uncancellable` (`elohim/elohim-storage/src/.epr-meta`). A caller-side timeout abandons a conductor that is still running the zome call and still holding the read permit. Whatever this arm becomes, the carried-supply and verify work is BOUNDED ON THE WASM SIDE before the call (in-wasm deadline, partial results, `unattempted` interpreted) — never a second caller timeout. Rebase the design on the current `services/release_adoption/watch.rs` first: head resolution is already local-strategy and the verify path takes the head tier.

- **PP-T6.2** — Failing test first: an `Unreachable` election answer with a peer hint and a fetcher reaches `try_carried_election_supply`; with the flag off, behaviour is byte-identical to today.

- **PP-T6.3** — `verify_carried_election` is coordinator-only, read-only, commits nothing (zome doc) — it needs the local conductor to run wasm, not to answer a DHT read. Confirm with a test that a conductor whose *election read* times out but whose *zome call* succeeds obeys the carried election; keep every stamp guard (never-move-backwards, tier precedence) untouched.

- **PP-T6.4** — Receipt: the peer-carried mesh receipt passes with the adopter's election read made to time out (the fixture the 2026-09-01 attempt could not build), `obeyed{path="peer_carried"}` ≥ 1. Fleet confirm: the same counter moves on alpha after the next edge deploy.

- **PP-T7.1** — Failing test first: two rows, same declared head, different `blob_hash`, head record naming one of them → the other row's pointer moves to the record's blob; a row whose head DIFFERS from the record is untouched (heads move only through the election).

- **PP-T7.2** — The pointer heal rides the existing amber path with a `reason` label (`elohim_projection_heal_outcomes_total{outcome="pointer_from_head_record"}`); never writes `dht_anchor_hash`; never touches a row whose head is not the record's.

- **PP-T7.3** — Receipt on the mesh: stage the two-pointer state with the household seed profile, run one sweep, both doorways return the same `blobHash`. Fleet confirm: the live probe.

- **CF-T1** — **Task 1 deliverable: the final federation-deploy scenario runs un-tagged on the household mesh and its receipt proves organic convergence with both doorways serving the same head; the habit's DELTA cites the receipt.**

- **CF-T2** — **Task 2 deliverable: two peers holding the same notarized head with drifted blob pointers converge on one pointer after a sweep, with no head move and no per-host write; the final scenario's served-versus-declared assertion holds on both doorways.**

- **CF-T3** — **Task 3 deliverable: scenario 2 asserts propagation-not-upload as an executable step, and the assertion fails if the landing EPR reached `elohim.host` by a direct per-host upload.**

- **IR-G1** — #1 — Backend wiring: Phase 11 @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G2** — #2 — HTTP /blob dual-format: Plan 2 (`2026-05-10-iroh-http-blob-graduation.md`) @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G3** — #3 — Seeder dual-write: Plan 3 (`2026-05-10-iroh-seeder-dual-write.md`) @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G6.1** — **Step 1: Add nightly stage to orchestrator** @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G6.2** — **Step 2: Define divergence criteria in runbook** @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G6.3** — **Step 3: Soak start commit** @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G6.4** — **Step 4: Track soak progress** @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G8.1** — **Step 1: Write the stress test** — mirror `tests/bench_blob_perf.rs` shape; iterate 10k times per transport; collect histogram; print sorted percentiles @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G8.2** — **Step 2: Run baseline on libp2p** — capture p50/p95/p99 numbers for comparison @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G8.3** — **Step 3: Run iroh stress** — assert p99(iroh) ≤ p99(libp2p) within 10% (loopback bench shows iroh wins p50 by 4×–290×; p99 should stay ≤ libp2p without much slack) @requires:harbor-registry @requires:alpha-cluster-6peer

- **IR-G8.4** — **Step 4: Commit** with the result table embedded in the test as a doc comment @requires:harbor-registry @requires:alpha-cluster-6peer

- **Grant-lifecycle** — A cold reader can establish the standing of a grant at service time

  Verify: Revoke before first projection, replay earlier evidence and delay the lifecycle read. Distinguish projection time from the witnessed act. Refuse new credit while standing is unresolved and preserve valid earlier service.

- **REA-routing** — A recovering peer can tell which authority can supply each missing commitment

  Verify: Replay wrong-notary, unanchored, author-only and genuinely missing cases. Identify each reason, do not advertise an unsupported source and prove a legitimately late row still heals.

- **REA-divergence** — A peer stops repeating an unresolved lookup and can recover when evidence arrives

  After: REA-routing

  Verify: Use a correctly routed unresolved ID. Measure bounded retries and visible unresolved status, then supply late evidence and observe convergence. Silence must never certify absence.

- **Cache-rebuild** — A peer can discard hot state and rebuild it under a device budget

  Verify: With elohim-cache-core record the budget, TTL, hits, evictions, memory high water and refill latency. Flush a hot index and subscription cursor, miss a signal, restart and recover from the elected head. Expire stale session state, distinguish disposable counters from metered events and show no extra pledge, authority or service credit.

- **Cache-reach** — A warm cache respects current reach through invalidation and partition

  After: Cache-rebuild, K12

  Verify: Prime as an admitted reader. Change the head and revoke access during a partition. Require refusal when standing cannot be established, no cross-reader leakage, bounded simultaneous refill and convergence after reconnect despite duplicate or reordered signals. Test both direct and Doorway reads.

- **App-continuity** — An elected app keeps serving a consistent bundle after a storage peer stops

  After: N6, Cache-reach

  Verify: Require the Household-storage report. Use app-bundle-elected-delivery and app-blob-heal-on-read with cold and warm clients, remove the publisher during an update and compare HTML and asset CIDs against one elected release. Exercise a failed candidate, restart and invalidation. Measure time to usable app, p95 and p99 under archive load against declared budgets.

- **Peer-performance** — Each participating runtime can serve or draw within its advertised device budget

  After: Cache-reach

  Verify: Require Household-storage and Object-draw. Replay native cold and warm draws, indexed lookups, expiry, concurrent misses and recovery over each supported transport with one, two and three useful peers. Compare a constrained client, storage peer and host. Record latency distributions, throughput, amplification, memory and queues against predeclared per-role budgets. Mark unsupported roles explicitly. Disable external bridges throughout.

- **Card-holders** — Count distinct collectives with witnessed holdings for this version

  Checks: concern:saga-02-household-forms, concern:saga-07-custody-witnessed

  Verify: Join independently witnessed shard locations for this version to membership evidence for every holder, including those outside the chapter 02 sample. Keep the count unknown if a holder cannot be resolved. Group devices by collective. Reject seeded rows, peer assertions and pledges alone. The chapter 07 global stocked gauge cannot identify the holders.

- **Card-reconcile** — Compare both counts with observed custody at the current head

  After: Card-holders

  Checks: concern:saga-06-heads-converge, concern:saga-10-card-tells-truth

  Verify: For elohim-host-landing, compare both chapter 10 positive counts with the witnessed collective count at the chapter 06 served and declared head. Match scope and time window. Reject equal stale snapshots and confirm the alpha-A endpoint before a fleet claim.

- **Card-rendered** — Check what each authorized viewer sees against the corresponding snapshot

  After: Card-reconcile

  Checks: concern:saga-09-projectors-carry, concern:saga-10-card-tells-truth

  Verify: Read displayed values on both doorways. Compare like scopes only and allow private differences. Exercise missing manifests, unknown observations, measured zero and partial protection. Keep live and known peers distinct. Separate chapter 09 promises from chapter 10 stewardship. A screenshot or positive count cannot establish recovery.
