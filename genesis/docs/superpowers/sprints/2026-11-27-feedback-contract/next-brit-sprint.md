---
id: brit-feedback-recovery-sprint
title: Recover Brit feedback before choosing the next command fix
date: 2026-12-15
status: OPEN
steward: human:matthew
serves: [private-feedback-loop]
---

# Next Brit sprint

**Resume at [BR1-land](#br1-land-blocked-on-landing-page-rendering).** The 0.4.0 pin landed. Edge validation 2007 failed on both hosts. [Nextgen CI/CD](#nextgen-cicd-handoff) covers the independent Brit work.

Matthew reported a full Brit feedback spool on Shem. On ThinkPad a fresh checkout with the repository’s feedback policies reproduced a refusal on the first capture. Initializing an isolated store with no legacy writers let the same capture succeed. That makes checkout readiness the first repair to test. A gap note records a missed observation. It cannot tell us which Brit operation failed or even whether one failed.

## Baseline on 15 December 2026

| Device | Brit | Waiting gap notes | Retained bytes in the main checkout | Capture rejections reported by that store |
| --- | --- | --- | --- | --- |
| Shem, peer report at 17:32 UTC | 0.3.23 | 253 of 256, all refused | 5,796,478 of 7,340,032 | 0 |
| ThinkPad, initial local read | 0.3.20 | 246 of 256, including 243 refused | 5,238,987 of 7,340,032 | 0 |
| Ethosengine | Unknown | No report | Unknown | Unknown |

ThinkPad later reached 248 notes. The new reader counted 14 sessions affected by recorder refusals across waiting and retained records for the verified current release. On ThinkPad 236 waiting notes named a missing migration. Shem has supplied no diagnostic breakdown of its refusals. Check the failing checkout roots on both devices before assigning a common cause. Neither main store reported hitting its active byte limit.

These baselines precede unattended household activation. The next comparison should use the same release and observation window where possible. Only compare distinct device counts for the same claim. Session totals across releases can overlap.

## 1. Establish coverage before changing the stores

Run the new EPR daemon and the policy together on the admitted devices. Check the installed CLI and daemon with `just status device`, then read `epr peer feedback --json`. The daemon checks for changes on startup and every five minutes. Its projection reads the local store and the bounded spool without removing notes. One claim from one device and release has one latest revision. No interactive session is required on a sender.

Record the observed devices, release, days and distinct sessions for each eligible claim. Inspect `localSpool` on the reporting device when investigating coverage. A fresh peer head shows that transport is working. A peer without a report has unknown coverage. A sibling report is a historical observation, even after a drain. It cannot certify current spool depth. No report counts as independent acceptance.

**Exit check.** Two unattended peers exchange a declared recorder failure. Repetition leaves the same count. With no consent, no report originates. Neither raw notes nor diagnostic strings reach the receiver. Compare the household readings before ranking further work. Keep any device without evidence explicitly pending.

## 2. Repair capture at worktree preparation

The EPR and worktree preparation maintainers should test a new checkout, an already prepared one and a checkout holding legacy records. At the intended checkout root, check the policy, state and ability to record before enabling automatic capture. Keep test tools in a separate state home. For legacy state require a quiescent cutover and verify every retained record remains readable. Never run an automatic migration against concurrent writers.

**Exit check.** The first Brit invocation in a prepared worktree leaves one reading for the session. Repetition does not multiply it. A fixture refusal affects only the fixture. A refusal preserves Brit’s command result and the device status reports the gap.

## 3. Recover the backlog on each affected device

Check capacity against the intended private store and preserve the baseline. Use `epr feedback drain-spool --root <checkout>` on that device. Reconcile drained, skipped, unremoved and remaining notes. Investigate skips individually and leave their evidence intact. Verify a second drain of unchanged input records zero new gaps. A full spool places a lower bound on missed observations.

**Exit check.** A new capture succeeds, a repeat inventory shows no unexplained loss, and the following worktree session leaves no new migration refusal.

## 4. Select the next Brit change from eligible claims

The installed Brit 0.3.20 declaration gives every claim device-only reach. EPR’s recorder failures are separate. Keep command outcomes private. For a subsequent Brit release, explicitly review which actionable claims may reach the steward. Bind its validated declaration to the verified release under [FB-2d in the device reading plan](../../plans/2026-11-28-feedback-fb2-device-reading-plan.md). Reject unknown emitters and claims outside that declaration. Never infer permission from a claim’s severity.

**Selection rule.** Reproduce one eligible capability gap reported by the most distinct devices on the affected release. Break ties by affected sessions, then by recency. Record expected refusals separately. Verify the fix by rerunning the failing operation on an affected device and checking the feedback reading after the new release. If peer evidence remains absent, finish capture recovery and leave the command choice open.

## Sprint execution on 15 December 2026

ThinkPad recovered 256 gap notes into 18 distinct records across 16 sessions. The first drain kept all 1,720 prior observations. No file was skipped or left behind. The second drain found zero. Of the original notes, 246 reported a missing cutover. Fifty named temporary test tools. The two groups overlap.

A separate queue held 15 delayed results for the main checkout. Replaying a private copy twice yielded 15 new observations and then 15 recognized duplicates. The live pass recovered all 15 and a second pass found zero. The store now holds 1,753 observations. All earlier records kept their identifiers. The importer hashes the invocation token and retains the original time, claim, outcome, duration and emitter. It leaves the missing session and participant unknown. The judge lists these results separately from the records it counts toward a session bound.

### Recovery on a device running this revision

1. Run `just dev prep` in the intended checkout. Preparation calls `epr feedback init --root <checkout>` where both policies exist. A warning leaves other preparation work available. Inspect the warning before relying on capture. If there is legacy evidence, stop the old writers, preserve the store and use the explicit offline migration command. Never assert quiescence on behalf of another process.
2. Check `epr feedback capacity --root <checkout> --json` and save private copies of the store and both queues. Follow section 3 for gap notes. The device shares one gap queue across checkouts. Select one receiving store deliberately.
3. Use `epr feedback drain-deferred --root <checkout> --dry-run --json`. Compare eligible, duplicate, foreign and skipped counts. Review overlaps against retained evidence before applying. The preview checks identities and input shape. It cannot reserve space. Run the same command without `--dry-run`, then repeat. A foreign item stays for its original checkout. Preserve any unreadable or conflicting item for review. A bounded scan needs another inspection.
4. Verify the retained records and check both queues again. The three scenarios tagged `@feedback-recovery` exercise first capture, preservation of legacy bytes and replay in two checkouts. The orchestrator tree tests now use per-run state and cache directories.

The verified ThinkPad Brit 0.3.20 declaration passed the local readings schema. All 72 claims remain device-only. Shem's direct report is the baseline for a future comparison. Household activation and the other devices' drain receipts are outstanding. The selection rule in section 4 leaves the next command change open.

On the live ThinkPad FB-4a checkout, after first initialization, two successful status commands with a fresh notice cache produced one passed observation and no new gap. The isolated preparation scenario also preserved the identifier on repeat. Confirmation from a subsequent independent worktree session remains pending.

## Reliability follow-up, 15 December 2026

Matthew selected the [reliability sprint](../../plans/2026-12-15-brit-reliability-sprint.md) from reproducible failures while household ranking remains open. The local integration starts at dev `e68136b3` and combines FB-4a with recovery through `c0c76137f`. The merged test environment retains dev’s tool validation and isolates both state and cache. Its reviewed SHA-256 starts with `36fef8d8`.

- **Capture and recovery.** Installed EPR did not recognize `feedback init`. Two more ThinkPad recorder gaps were preserved and drained, with zero skips and zero on replay. Both queues then read empty. In a fresh isolated checkout, candidate preparation and two status calls produced one private observation and no gaps. All three recovery scenarios passed. In a mixed queue, status preserved the bytes. A local drain left the foreign and malformed files in place and the second drain recorded nothing. Coverage remained unknown.
- **Brit candidate `3b1d9b369b` on `372a3d0c`.** The missing delivery commands each yielded one distinct claim over two attempts. A private option spelling stayed out of the store, cache and queue. The merge listing matched the Git oracle byte for byte on `b97b26f2` and all nine show journeys passed. Git supplied the oracle and the local bundle operation that installed Brit lacks. Combined patches and status columns remain unsupported.
- **Release attribution.** The installed session pin matched the verified 0.3.20 head. The explicit view accepted its 72 claims. The candidate preserved their order and added two device-only claims. A malformed declaration was refused, an absent declaration was reported absent, and the rehearsal rejected a mismatched release before constructing the view. The 15 delayed records remained outside session counts. Both pairs passed fixture qualification. Automatic declaration lookup and upstream release admission remain open.
- **Activation.** Neither sibling had supplied a live summary. The main policy still disabled sharing. Recheck Shem’s last reported 253 waiting notes locally before recovery. Ethosengine’s depth remains unknown. Require the two-device witness and installed release checks in the plan.
- **Publication.** The unchanged namespace launch on ThinkPad (Ubuntu 26.04.1 LTS) failed writing the user ID map. The process suite now diagnoses this before its dispatch tests. Rerun the gate on an admitted host permitting the required user, PID and mount namespaces. The preflight also selected an Edge rollout through the shared feedback store. Coordinate a deliberate rollout and the dev lane before landing. No gate exemption was taken.

## Integration evidence, 16 December UTC

- ThinkPad verified the peer and session CLI at dev `f0a670a02b55` after a signed sibling follow. Both siblings exchanged in legacy mode. No hosting delegation was installed. The session repair from Ethosengine keeps a zombie leader with surviving workers alive. The ThinkPad fixture now specifies one thread when checking exit and retains its missing-stat and PID reuse assertions.
- Brit `c92bcf0ead` passed 187 CLI tests, nine show journeys, the private feedback pair check, upstream CI 49679607201 and qualification 49679626719 for Linux, Windows and macOS. The advisory ARM recorder startup test timed out as on main 48439868853. The locked serde_json update cleared the three advisory findings. The release tag points to the qualified commit.
- The first integration bundle was sent to Shem in notes 491–494. Its base predates the two presence landings. ThinkPad used Git for bundle handling and divergent working-tree merges, which the installed Brit lacks. The clean Shift run on `1d1dec088` had 27 failures and seven errors across 170 tests. The containment probe failed to write uid_map under Ubuntu AppArmor. Publication still needs a permitted host and a green run. Device exchange alone supplies no live feedback witness.

The integration at `fcce8c5d1` passed rust-style, eprfs, eprfs-live-corpus, orchestrator-tree and genesis-a2o after reclaiming disposable build outputs. Shem confirmed the first bundle checksum. Git staged the initialized submodule after Brit 0.3.20 refused both path-scoped forms with “Selected nested repositories and submodules require Git”. The binary release succeeded in run 49695881612. The main workflow 49695794408 passed Tests pass but failed Nexus publication. Its first immutable collision is gix-macros 0.2.1 (packaged Cargo.lock). A version change there reaches 53 of the 73 publication packages through normal and build edges. Keep registry repair separate from binary qualification and preserve immutable registry bytes.

### ThinkPad preflight, 16 December UTC

The full agentic-shift gate passed on 8e9696637 with 174 Shift tests, 415 Berth tests (three skipped) and 62 pool and editor tests. The executable worktree hook and reach rehearsal were checked against f0a670a02. Ethosengine reported settlement of 50241a9a9 at 13:58:52 UTC. Git merged the divergent histories because Brit 0.3.20 only fast-forwards a checkout. The generated habit register matched both branches' declarations. Deployment awaits Jenkins 2686 and the integrated gates.

ThinkPad's CLI and daemon matched f0a670a02. The release follower correctly refused the unpublished pin. Both siblings acknowledged the ThinkPad head. The installed CLI lacks peer feedback, so summary coverage remains unknown. The integration checkout had 54,533 retained bytes and zero rejected captures. No queue was drained in this preflight. Keep the next command choice open until comparable private session counts are available.

All seven local gates passed on 7b1f61ce9, including upstream Tests pass for c92bcf0ead83. The private ThinkPad snapshot of the main checkout matched the original bytes. Capacity reported 5,422,104 retained bytes and zero rejections. The gap and deferred queues each held zero files at capture. This measures one device before upgrade. Sibling counts remain unknown.

Ethosengine Edge 1993 deployed 50241a9a9 and validation 1994 succeeded with nine passing scenarios, 129 skipped and 14 undefined. During that rollout dev advanced to e0e37494e. The second divergent Git merge retained the carried package checks and per-run private directories. Brit refused a diff while the index was conflicted. After resolving the sole inventory conflict with the merged suite-env.mjs digest fb37269d8962, Brit staged the resolution and showed the combined change.

## Resume at BR1-gate

On 16 December 2026 ThinkPad stopped before push on `4885420fa` in `.worktrees/thinkpad-reliability`, branch `test/thinkpad-brit-integrate`. This branch includes the Shift repair at `8e9696637`. The previous seven green results apply to `7b1f61ce9`. After merging dev `e0e37494e`, reach rehearsal, Rust style and Brit attestation passed. The orchestrator tree failed. A2O, Shift, EPRFS and live corpus did not rerun on that revision. Shem was told the window was free. No Brit rollout occurred. Edge 1993 and validation 1994 belong to Ethosengine's earlier revision.

1. From the main checkout enter the worktree above. Check `brit status --no-write`, `brit log -1` and `brit fetch origin dev`. Check for equivalent work before merging. Read the [reliability plan](../../plans/2026-12-15-brit-reliability-sprint.md) and run `epr flow context elohim/epr/.epr-meta/private-feedback-loop.habit.md --json` for the complete station list.
2. Inspect `genesis/local-dev/brit-0324-e0e37494e/orchestrator-tree.log` on ThinkPad. The failures at `genesis/orchestrator/gate-machinery-coverage.test.mjs` lines 19 and 173 cover named dispatch and the coverage floor. Compare `brit diff e0e37494e 4885420fa -- genesis/orchestrator/suite-reads.json` with the dispatch check in `genesis/orchestrator/gate-recipe-key.mjs` around line 1557. The runner matched. The list changed from `058263226204` to `689606f35860` when the description of private XDG directories changed. The earlier bootstrap inventory resolution covered suite-env.mjs only. Review the inputs and dependent inventory before updating any binding. Preserve the private directories and carried package checks. Run both tests and `just gate orchestrator-tree`.
3. For BR1-land, rerun the selected gates on the reconciled commit, including rust-style, brit, orchestrator-tree, genesis-a2o, agentic-shift, eprfs and eprfs-live-corpus. Recheck `epr ready --target origin/dev`, coordinate a fresh window, verify the hook and lane, then use the normal hooked landing. Verify settlement, device receipts and dedicated Edge deployment and validation against the landed revision.
4. For BR2-live follow the published releases on ThinkPad, Shem and Ethosengine. Repeat [private recovery](#recovery-on-a-device-running-this-revision) against fresh snapshots. Use the FB-4a witness described in BR2. No live summary has been verified. Keep ordinary command records private and defer command ranking until comparable device and session evidence exists.

## Resume at BR1-land

Elohim dev contains `a2581a3ae5098ba088f78617cf31b453b9ea67b8` with the 0.3.24 gitlink. The push passed 25 hook gates and settled. ThinkPad published 24 device-scoped receipts. [Orchestrator 2693](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2693/console) could not connect its agents. [2701](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2701/console) failed fetching the repository with early EOF. Verify the relevant Edge deployment and validation against the landed revision before BR2-live.

At 03:40 UTC on 18 December, ThinkPad's session still used Brit 0.3.20. The peer daemon and main checkout agreed on rules `d315737f` while dev declared `90f83f5e`. Recheck `just status device` from the intended checkout. Verify the two session pins, effective consent and sibling exchange before counting the first unattended Shem summary. Keep the device queues intact. See the [station checks](../../../../../elohim/epr/.epr-meta/private-feedback-loop.stations.md) for the restart and replay proof.

### Earlier attempts

**Latest attempt on d9c89b778.** In `.worktrees/thinkpad-reliability` read `genesis/local-dev/brit-0324-d9c89b778/results` and `push.log`, then verify the settlement and forge before restarting. The previous attempt at `b3ba438a1` passed 24 of 25 hook projects. Storage failed at `sled_reclaim.rs:1219` with a temporary database lock held during the simulated corruption test. The same test passed in isolation, and all 23 reclaim tests passed together. No storage assertions or locking rules changed. The earlier live-room failure reproduced twice with two tests sharing one fixture host DID. Three four-thread reruns and the EPRFS gate passed after separating the DIDs. The sibling independently named its round-trip host. This merge keeps both changes, starts the peer with the new storage variant verifier and retains the feature-gated feedback publisher. Confirm the new storage gate before publication.


**17 December UTC.** Start in `.worktrees/thinkpad-reliability` on `test/thinkpad-brit-integrate`. Read `brit log -1`, `brit ls-remote origin refs/heads/dev`, the last line of the main checkout's `.git/landing/settle.log` and `genesis/local-dev/brit-0324-e746eb04d/{results,push.log}` before retrying. The initial hooked push from `5b7589114` stopped before transmission after the forge advanced. Storage recorded evidence before the stop. On `27ef96794`, Genesis rejected ThinkPad's Ubuntu unzip digest. The installed bytes matched Ubuntu's archive. Commit `c1c6a2c78` keys the two reviewed builds separately and passed the three coverage checks and all seven selected gates. The storage floor then advanced dev to `e746eb04d`. The current merge incorporates that change. Check its own results before using the landing procedure in step 3. Gate detection for the launcher reports both orchestrator and orchestrator-tree. The full hook covers both.

**ThinkPad reader.** Published `27ef96794` is checked out in `.worktrees/thinkpad-admission-27ef96794`. The session and supervised EPR peer matched that release at 23:45 UTC on 16 December. Both siblings exchanged. The executable landing hook and worktree Berth matched that revision with `lane_presence` 1. Use the landing checkout's Berth because the main checkout's older launcher lacks this capability. The roster showed legacy settlement with no hold. No signed reader terms were installed. Coordinate Ethosengine's signed terms and alternating single-host trials with Shem, following the [standing pilot](../../../../data/timeline/backlog/commons-holonic-stewardship-backlog.md#standing-relay-pilot-implementation-2026-12-16). Keep ThinkPad a sometimes-on reader. Verify focus and withdrawal separately from BR2-live and from any landing vote.

### Earlier attempt on 75dd60197

ThinkPad merged dev `75dd60197` into `test/thinkpad-brit-integrate` in `.worktrees/thinkpad-reliability`. Brit 0.3.20 required Git for the divergent working-tree merge. The integrated peer tests retain both standing consent and unattended exchange. The sole suite list change was the comment describing the private XDG directories. Commit `ee8d4720f` binds the reviewed list and refreshes the bootstrap inventory. The two dispatch checks and all seven gates in step 3 above passed. Local logs are in `genesis/local-dev/brit-0324-75dd60197/`. The Brit attestation covers `c92bcf0ead83`. The main checkout owns the session envelope, so the worktree claim was refused with `envelope-checkout-mismatch`. This records evidence without claiming acceptance.

Shem released the lane after landing the predecessor. Edge 1995 and validation 1996 cover that predecessor. Check the forge and the settlement log for the new tip, then its own Jenkins runs and device receipts. Continue with BR2-live in step 4 above. The release pin stays at 0.3.24.

### Brit 0.4.0

[Gitoxide merge ee935fd43](https://github.com/ethosengine/brit/commit/ee935fd435b26a4dd6f1508ce23a0d1b17e6ffd9) integrated 562 upstream commits through `110d3abace8d`. Brit main and `brit-v0.4.0` point to `4ebfdbee52c4b5ca931e71483c84989cce98a099`. The 0.3.24 tag remains at `c92bcf0ead83`.

[Main CI](https://github.com/ethosengine/brit/actions/runs/50201425318) qualified all 27 required jobs on the first attempt. [Nexus publication and isolated install](https://github.com/ethosengine/brit/actions/runs/50201425318/job/154866656285) passed. The index audit found all 74 packages. Use `gix-reqwest` 0.1.1 or later because Nexus discarded dependency aliases in 0.1.0. Brit now checks for renamed release dependencies before uploading. The [release workflow](https://github.com/ethosengine/brit/actions/runs/50218793170) owns the three binary archives.

ThinkPad prepared Elohim gitlink commit `f52e76b39` on `tmp/thinkpad-brit-040` in `.worktrees/tmp-thinkpad-brit-040` above `d9905ec07`. Recheck the forge tip and selected gates before integration. The local evidence directory is `genesis/local-dev/brit-gitoxide-1216/` in the main checkout. Published packages alone do not establish device adoption.

[Brit 0.4.0](https://github.com/ethosengine/brit/releases/tag/brit-v0.4.0) was published on 18 December at 04:36 UTC. ThinkPad verified the three SHA-256 sums, source commit, packaged binary hashes and lockfile hashes (CRLF on Windows). The downloaded Linux binary passed init, add, commit, show, status, combined merge paths on `a2581a3ae` and invalid pack rejection. The smoke run also reported `epr/recorder-unavailable:refused`. Inspect the active recorder and policy under BR2-live before claiming coverage. The scripts and results are in `verify040.py` and `smoke040.log` in the evidence directory.

At `f52e76b39`, `just gate brit` read the successful check at `4ebfdbee52c4` and `epr ready --target origin/dev` passed. The deferred macOS job passed on retry. On 18 December ThinkPad replayed the pin as `55f9dbd9c` above `dd6de21b6`. Brit 0.4.0 refused the changed gitlink before mutation. The worktree was clean and no replay was active, so Git performed the rebase. Use this two-commit case to reproduce the changed-gitlink gap.

**BR1-land remains open.** Check the forge for the pinned gitlink and verify deployment separately. [Orchestrator 2703](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2703/console) built the predecessor. EPRFS 348 failed the expired-deadline fold assertion at fold.rs line 792. Edge 2004 deployed but [validation 2005](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/2005/console) failed rendering the landing page. At 15:56 UTC both doorway-alpha.elohim.host and elohim.host still returned HTTP 200 with `x-ssr-skipped: render-error`. Require a passing Edge deployment and validation for the integrated revision before BR2-live.

### Edge handoff for Brit 0.4.0

On 18 December the hooked push landed `61aeb5928e9e8794eefc2db74fbe89af26a0046d` on dev in 792 seconds of checks. The forge returned Brit `4ebfdbee52c4` and settlement reported `tool=brit` and `released=ok`. The device publisher found 24 refs current. The live corpus passed but recorded no reusable receipt because the source closure could not be verified after the gate. [Orchestrator 2704](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2704/console) passed with [EPRFS 349](https://jenkins.ethosengine.com/job/elohim-eprfs/job/dev/349/console) reporting 4,040 tests passed and three skipped. Jenkins skipped Edge on the unchanged inputs, so this handoff requests a dedicated Edge run.

Resume BR1-land by matching the dispatch commit to the Edge build and its sibling validation. Verify the landing page renders through both hosts. Before BR2-live, follow the new tools in order. ThinkPad's installed EPR at `27ef96794` lacked feedback initialization. The gate-built EPR and released Brit 0.4.0 passed all 16 steps of the three isolated recovery scenarios. Preserve the live queues and stop old writers before migrating a legacy store. Confirm effective consent before counting any sibling summary.

### BR1-land blocked on landing-page rendering

On 18 December the dedicated request landed as `1acb65cde435143eee48684d002aeae7dae8178d`. The hooked Brit push confirmed the lane, settlement recorded `released=ok`, and ThinkPad published the live-corpus receipt with 23 device refs already current. [Orchestrator 2705](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2705/) and [Edge 2006](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/2006/) were unstable. Doorway Clippy reported an unfulfilled `clippy::result_large_err` expectation at `src/routes/admin_users.rs:580`. Edge deployed the revision. Treat this lint finding separately from the runtime failure.

[Validation 2007](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/2007/console) checked out the same commit. Both hosts declared landing head `bafkr4ifkkngo6hhr7gfmo66olepfhtxgh6vrvaadv2r4kr6axsupsfuc4a` but returned `x-ssr-skipped: error-backoff`. At 19:02 UTC a fresh GET of both `https://doorway-alpha.elohim.host/` and `https://elohim.host/` returned HTTP 200 with `x-ssr-skipped: render-error`. The same symptom preceded the pin in validation 2005.

Resume at **private-feedback-loop/BR1-land**. Obtain the Doorway operator's `doorway::ssr` render warning for `/` at that head, diagnose the renderer failure and require a passing deployment and sibling validation on the repaired revision. Keep BR2-live held. No household installation, live queue migration or consent change took place. The isolated 0.4.0 fixture distinguished bundle, format-patch, push.force-if-includes and unknown after two attempts each and retained no sentinel. This does not measure live sibling recovery.

### Nextgen CI/CD handoff

ThinkPad owns Brit station C and the Brit portions of F3-transport and F5. Shem owns the Ark conversion guard. Ethosengine coordinates integration. Keep the 0.4.0 pin separate from the candidates below.

- **C**. Start with [da5165e32](https://github.com/ethosengine/brit/commit/da5165e32596439fb63f1fd2fbd93b4b316b813c) on `run-ci/thinkpad-brit-station-c` then review [79c577a5f](https://github.com/ethosengine/brit/commit/79c577a5f) and [candidate CI](https://github.com/ethosengine/brit/actions/runs/50396496210) at 8caeceadb. The first run exposed a missing executable bit and a fixture missing the shared Linux script. The corrected fixture exercises the target-specific output path. Leases retain fast-forward checks even with force. Push checks branches and notes against stored commits without replacement refs or graph caches. The fixtures plant replacement refs with and without a graph missing the newest commit. Verified reads filter both step and input. A signature verifies the exact stdin bytes, including a non-minimal CBOR integer. Execution still needs independent evidence. On ThinkPad 103 targeted tests passed across both HTTP builds and the build-ref executable. The two 20 MiB commit cases and both timeout cases passed separately under `podman unshare`. Re-review with the Ark and gate-evidence changes before closing C.
- **F3-transport**. `peer_lease_advances_once_with_the_forge_unavailable` used an unreachable origin and a disposable bare peer. The peer accepted one leased fast-forward and refused reuse of the old expected tip. Brit requires one existing branch under `refs/heads/` and a full expected object ID. Still needed are a peer endpoint for the signed dev head, receiver-side authorization and rollback protection, and a real offline landing with settlement.
- **F5**. The candidate declares the archive encoding and normalizes archive metadata. Three tar targets and one ZIP replayed identically with changed mtimes, permissions and time zone. The EPR store's `payloadFormats` reader capability applies to EPR itself. The archive encoding makes no claim about reading an EPR store.
- **C review follow-up**. Shem identified that a replacement ref disables the commit graph, masking a regression in the graph check. The new fixture removes an object covered by the graph and uses no replacement ref. It exercises branches and notes. Temporarily enabling the graph broke the test. With the guard restored, 20 lease and 24 hook tests passed. The force and missing-object cases check the refusal reason. Ark still owns the conversion and admission decision.
- **F5 baseline**. For Linux x86-64 at 4ebfdbee5 the published 0.4.0 closure ingested as `bafyreicrg3zolfdqb2tqbzflb6aaoh3gto22ydlrsb5dfnblhqswj2vo7y`. A clean ThinkPad rebuild ingested as `bafyreiavgsdqx3o7qjjkt2uwc2puo6dydeqxxuyp7qx5d4g26a2jlhsrlq`. Every executable differed. Compiler paths and GCC versions differed too. This comparison cannot isolate the cause.
- **F5 candidate**. At [0a5cdde9f](https://github.com/ethosengine/brit/commit/0a5cdde9f), run `bash scripts/ci/build-brit-linux.sh` in a clean checkout with a fresh pool target. Both Linux publishing paths now use this script. Two ThinkPad checkouts with separate targets, Rust 1.100.0 and GCC 13.4.0 produced identical SHA-256s below. Both isolated EPR stores reported `bafyreih4chf6man52zova6hvvf6ffmhwfwaf7klxret7w2slppdmru43cq`. Use the worktree submodule's actual Git directory for `BRIT_GIT_DIR` when ingesting. The default shared directory lacked the candidate. Brit status also failed on the disabled LFS fixture filter after restoring the pin. A Git index refresh cleared it.

```text
75861d34c1f6c0b537c7d5569b83fb03dc8a76d0c3a4f117c1dcf226a786bfff  brit
4fce203e3743deb32419f6e6d2617fcd42402694330f0a41362d2678018ba9e6  brit-build-ref
651823b18e140af3e3ddaac45586164a4a672908178c42930a3b7f7f5f80ffae  brit-rebase-retained
8ac327c9855d65421746afbe426e60b6790d80ab8e7eec70dbd17012856e9207  brit-verify
```

Fable on Shem confirmed all three C review fixes by inspection. Joint review still needs the Ark guard and the gate reader. Track pack generation with in-range replacement refs and the possible legacy BuildNote commit binding separately. Shem rebuilt 0.4.0 with GCC 14.4.1 and reported SHA-256 `5088554e2984aa20218243d7d877e19e5d3e60dce3636be077ae00f63017a398` for brit. The candidate calls GCC 13 explicitly. The [pinned comparison](#f5-cross-device-comparison) below supplies the second producer.

Shem rebuilt the candidate with GCC 14.4.1 on Red Hat and the same Rust compiler. All four hashes differed. Its brit was 39,657,152 bytes versus 39,615,440 on ThinkPad. This prompted the pinned comparison below.

### Gix alignment after the pin

[Rakia 0.1.3](https://github.com/ethosengine/rakia/actions/runs/50351275762) and [Brit 0.4.1](https://github.com/ethosengine/brit/actions/runs/50368815657) passed CI on main. Brit 806b77d8fde8 locks rakia-brit 0.1.3 and a single Gix 0.91.1. The 0.81 dependency is gone. The Nexus index contained all 74 expected versions and all 14 new archives matched their checksums. Leave the 0.4.0 deployment pin in place. Before a Rakia pin change, reconcile the executor schema test with the SDK move from sha256 to CID, reproduced on the original f2c0d3c0 pin too.

[Linux build artifacts](https://github.com/ethosengine/brit/releases/tag/brit-build-806b77d8fde8) are available as a five-asset prerelease for this source commit. The public version tag remains brit-v0.4.0.

### F5 cross-device comparison

On 19 December UTC the Brit cross-producer item passed at [da7ec27a1](https://github.com/ethosengine/brit/commit/da7ec27a1bec3ea77dd226170bb4f37c9514ab39). [Candidate CI](https://github.com/ethosengine/brit/actions/runs/50414468098) is a separate check. No 0.4.2 release or device activation occurred.

Use a clean checkout at that exact commit, a fresh absolute pool target and Podman or Docker on Linux amd64. Run `CARGO_BUILD_JOBS=3 bash scripts/ci/build-brit-linux.sh` with `CARGO_TARGET_DIR` exported. The script materializes committed HEAD and uses `docker.io/library/rust@sha256:30a9c647e188457aac6e0bd3f9d73ae725dc3f36e57a2808ba3dde653c7c6db8`. The two devices reported Rust 1.100.0, Debian GCC 12.2.0-14+deb12u1 and GNU ld 2.40.

ThinkPad built twice in fresh targets using rootless Podman. Fable on Shem used Podman 5.8.2 as uid 0 and confirmed these same four SHA-256s in Berth #8932.

```text
12f93f5c0ec4862eef8b8cce514c95080f837b3e346c565c15f96d0cc2f5ec69  brit
d937f127432b45a6dbd2cbfe7fa7c56ec6daafd95e784b2f56743f71fe178264  brit-build-ref
7db3a778aa3de783b53b07c80287184c084e0c76e9e8204658d300adf1dd4dff  brit-rebase-retained
69ff4b56d6b213ac4afa09281da4cfbba8f7a8e3d9ce6f918c976065ad47e268  brit-verify
```

Both ThinkPad EPR ingests and Shem's independent read-only calculation (#8936) yielded `bafyreie5hyh6gofcoy4qwinofzyrkjd3op6toqe6armdb2lzuriaoyadcy`. Shem computed the native sums manifest from its own bytes, including the rakia alias of brit. ThinkPad verified the exact executables on native, Nehalem and Haswell CPU models and installed the archive into an isolated prefix.

Keep **runtime-upgrade-propagation/F5** open for release channel and changelog verification. The four hashes establish this Linux build only. Next, integrate the reviewed candidate and report its test and publication status separately.
