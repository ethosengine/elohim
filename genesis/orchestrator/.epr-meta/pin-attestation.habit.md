---
epr-habit-version: 1
id: pin-attestation
invariant: >
  A submodule pin move is gated by the pinned commit's own attestation and re-gates
  the pin's direct consumers; the component's suite is never re-run from the monorepo.
  A red, cancelled, pending or absent attestation refuses the pin; an unreachable read
  passes on the floor and says `claimed`.
status: red
active: false
checks:
  - "a2o @concern:pin-attestation (genesis/a2o/features/devflow/pin-attestation.feature — seven scenarios over a scratch superproject with one gitlink and a fake `gh`: green passes, red refuses, absent refuses, still-running refuses, a commit the forge never saw refuses, unreachable passes as claimed, and a pin move selects the one-hop consumer and nothing deeper; default profile: cd genesis/a2o && npx cucumber-js --tags '@concern:pin-attestation')"
  - "node --test genesis/orchestrator/gate-attest.test.mjs genesis/orchestrator/gate-oracle.test.mjs (the four outcomes, latest-run-wins, reads-the-pin-not-the-checkout, depth one)"
  - "epr flow note observations on pin-attestation@1 exist for every pin-moving push (GATE_ORACLE and the attested dispatch are live in gate-runner.mjs)"
guard: >
  Regression risks: (1) a matcher that special-cases gitlinks instead of the manifest
  listing the pin path — both oracles must agree by declaration, not by code;
  (2) widening `gateAttestation` past its three fields (thresholds, signers) before
  rung 2 exists to read them; (3) greening this habit by trusting a green badge
  rather than reading it — `tier=claimed` is a pass, never evidence.
refs:
  - "spec: genesis/docs/superpowers/specs/2026-09-23-submodule-pin-attestation-gate-design.md"
  - "plan: genesis/docs/superpowers/plans/2026-09-23-submodule-pin-attestation-gate-plan.md"
  - "ladder: genesis/data/timeline/backlog/upgrade-propagation-p2p-design-arc.md (rung 3 of the component ladder named 2026-09-23)"
  - "oracle: elohim/rakia/docs/specs/2026-04-12-rakia-design.md §4 open question 4 (shadow, then switch)"
retire-when: >
  when attestations are read from the dataplane rather than a forge — rung 2 landing makes
  `github-checks` one provider among peers — and this habit describes a product, not a practice.
---
DELTA 2026-11-23 (RED preserved; an observation of what the second read costs, no code change): the second read waits for the whole workflow run, so a pin waits for every job that follows the named check. On brit 0.3.2 (`491db1f38510`), `Tests pass` concluded success at 02:20:22Z in run 45085586762 attempt 2 and the judge still refused with `a re-run of the same run (ci, run 45085586762, in_progress) has not produced this check yet` until the Nexus publish job in the same run completed at 02:34:30Z, about 14 minutes; it then printed `attested: ethosengine/brit@491db1f38510 Tests pass success`. Observed by ethosengine session 6d68315a from dev `81ea6431b` and relayed from elohim-34; not reproduced on shem. A narrower guard would refuse only while the newest attempt's own named check has not concluded; nothing is changed here, because the limit stated in the delta below (a completed run's conclusion is not read) has to be weighed with it.

DELTA 2026-11-22 (RED preserved; the gate no longer passes on the older of two runs): `gate-attest.mjs` makes a second read when the newest named check is complete, the commit's workflow runs, and refuses as pending while a later run of the same workflow, or a re-run of the judged run, has not completed (`54e9dbe93`, `56a5786d3`, `18f8c5514`; arrival backlog row 71 and its delta). It exists because landing 13's brit gate read `Tests pass success` from a release-branch run while the push-to-main run of the same workflow was still running, and that run ended red. An unreachable or malformed second read never refuses: the first verdict stands and the line says newer runs were not checked. Both reads share one 60 s budget under the bin store's 75 s bound. Stated limit, pinned by a test: a completed run's conclusion is not read, so a full re-run cancelled before the named check leaves an earlier green standing. `node --test genesis/orchestrator/gate-attest.test.mjs`: 51 of 51; one live read of brit `02d4654fa73d` returned `completed`, `success`.

DELTA 2026-10-16 (RED preserved; unit legs pass): `node --test gate-attest.test.mjs gate-oracle.test.mjs` in `genesis/orchestrator` reports `ℹ pass 2`, exit 0; red holds pending the named operational legs, including two further pin-moving pushes selecting by the oracle and their pin-attestation@1 observations.

DELTA 2026-10-08 (RED preserved; the green condition is structurally unreachable on this host, read from the gate itself): `gate-runner.mjs --changed-file-list` over the 40 files of the current branch printed `[gate] rakia unavailable — path-only selection` with GATE_ORACLE=rakia — the default (`oracleMode` returns `rakia` when unset; the usage string said `shadow`, corrected today). Cause: the rakia pin 720c132 ships two library crates (rakia-core, rakia-brit) and no binary; the `rakia`-named compatibility CLI is brit-cli (brit e3de7c0, `affected` under its `build` namespace), which is not built or installed here (RAKIA_BIN unset, no `rakia` on PATH, no slot in the cargo pool). So every pin-moving push selects by path, and the condition "two further pin-moving pushes select by the oracle" cannot be met until a brit-cli binary is built and named by RAKIA_BIN. The two branches DELTA 2026-09-24 waited on (rakia b081e9b step-class, brit b9c27d5ba5 reach-derived-cid) are not objects on either remote after a fetch today; the step-class vocabulary lives in `pipeline-registry.mjs RUN_CLASSES` instead, and no monorepo manifest carries `class`. Attested reads at the pins today: rakia 720c132 `test success`, brit e3de7c0 `Tests pass success` (brit == its origin/main; rakia's pin was on an unmerged branch, fast-forwarded into rakia main today as d3329b2..0451bb9 with a CLAUDE.md on top — the pin is NOT moved, because `elohim/holochain` build steps depend on `elohim-rakia:rakia-ci`, so a docs-only pin move would dispatch the edge pipeline and roll the fleet; it rides the next real rakia change). NO status change.
DELTA 2026-09-24: two attested-component branches await their upstream checks before any pin moves — rakia feat/step-class b081e9b (steps[].class), brit feat/reach-derived-cid-epr b9c27d5ba5 (reach as a view over protocol Reach, CIDs via elohim_epr); the conductor manifest declares no attested step yet (K follow-up). NO status change.
DELTA 2026-09-23 (oracle flipped; RED preserved until two pin-moving pushes hold): the shadow
selection over the pin-moving commit 691b28cdf printed `[gate] oracle-diff: +elohim-storage
+elohim-app` — exactly the depth-one consumers of the rakia and sophia pins (brit's consumer,
build-edge-image, has no gate project) — and over the full push range vs origin/dev the two
oracles agreed (no line). GATE_ORACLE now defaults to rakia. Evidence for the line was taken
by running the same selection the hook runs over that commit's file list before the push
(the push itself bypasses the hook on this host). The habit flips green when two further
pin-moving pushes select by the oracle with no override and every pin read is tier=witnessed.
DELTA 2026-09-23 (rung 3 landed in shadow mode; RED preserved): schema lifted and widened
(rakia 2b2cedb), brit/rakia/sophia declare attested gates with the pin as the step input
(brit 92f5faf, rakia d3329b2, sophia 631f7f4 — all three upstream checks concluded success at
those pins), consumer edges on cargo-build-storage and build-edge-image, gate-runner asks
`rakia affected` in shadow mode (GATE_ORACLE=shadow default) and dispatches attested projects
to gate-attest.mjs. Evidence: node --test gate-attest/gate-oracle/gate-runner + orchestrator
suite 301/301 EXIT=0; a2o @concern:pin-attestation 6/6 (46 steps) on the default profile, two
blind-reader passes READY; live: `gate-runner --target rakia` read `test success`,
`--target sophia` read `build success`; a sophia pin path prints `[gate] oracle-diff:
+elohim-app` in shadow mode. Not yet: the oracle flip (commit 4) and a real pin-moving push.
DELTA 2026-09-23 (born RED): spec and plan authored; the codegen gate was found red at the
pinned rakia schema and the two oracles disagree on a bare gitlink path. No landing yet.
DELTA 2026-10-29 (RED preserved; the readers precede the pin): brit main fast-forwarded 76ba95d8a0..7e4a83115e at ~22:50Z after the re-run turned `Tests pass` green (the restore-test red was a flake; i386 DNS environmental; cargo-deny-advisories still red, so no snapshot release and both devices build from source). The pin commit ef58a3e59 waits on feat/brit-daily-driver for the landing line; the reader fixes (fix/brit-readers-2026-10-29) land ahead of it so the first pin-moving push selected by the oracle reads notes the new way. Second pin-moving push: S2-1a, reconciled against the new main by workflow wf_18b0660e-ab0.
DELTA 2026-10-30 (RED preserved; the first of the two pin-moving pushes landed): dev 370721d7f carries the gitlink move 76ba95d8a0 -> 7e4a83115e; the pin commit alone selected `brit` only and the attested read printed `attested: ethosengine/brit@7e4a83115ece Tests pass success` both on the line and in the pre-push (0 s). The second move (1750f673a, S2-1a reshaped to fixtures) waits on the operator's brit main push; no edge pod rolled for the pin (the orchestrator checkout never initializes submodules, so elohim-brit is pruned before propagateStaleness).

DELTA 2026-11-04 (RED preserved; Brit source integration): candidate 5269295760e9 merges the qualified native-source/shared-Rust work at 69d283b06845 with Brit main 11113c000061 (Rakia 0.1.1 and brit-cli 0.1.7). Local proof: 12 CLI tests pass, zero ignored; Brit native readiness and shared Rust discipline pass; parent Rust-style gate passes. The pin and this evidence select brit + orchestrator, with the exact commit requiring the upstream Tests pass attestation (CI run 41834990408). Source landing does not certify registry delivery: no-upload publication rehearsal refuses the existing gix-error 0.5.1 payload because its packaged Cargo.lock differs; immutable-version checks and the approved package-specific license exception are unchanged. Evidence: genesis/local-dev/integration-20261103/brit-main-landing-20261104.json and associated logs.

DELTA 2026-11-05 (status unchanged; native-dev Track D): gate-attest now exits 3 for `claimed`, distinct from pass, refusal and manifest error; gate-runner admits a claimed gate with debt until F3 lands debt-aware landing — run exit 0, printed `claimed (admitted with debt; no green evidence)`, no exit-0 live verdict and no reusable closure evidence — while refusals still fail. Probe: gate-attest.test.mjs 25/25 and gate-runner.test.mjs's claimed/refusal cases; orchestrator gate green on native-dev/land-1. Open: pre-push still prints a generic PASSED after the claimed line, and the live-run schema has no `claimed` verdict (F3).

DELTA 2026-11-21 (RED preserved; brit 0.3.0 pin): the gitlink moves 1db7a95519 (brit-v0.2.6) -> 4eb2e8cc0b (brit-v0.3.0: the gitoxide upstream integration, sprint 3's twelve lanes and four sprint-3 queue lanes). Upstream evidence read before the move: brit main CI run 44847379696 on 4eb2e8cc0b, `Tests pass` success and "Publish brit crates to Nexus" success (non-gating reds: advisories, size, the deferred tests@linux-arm leg); release qualification run 44839064593 success. The worktree gate before the commit read the committed pin (`attested: ethosengine/brit@1db7a955197b Tests pass success`, "worktree dirty — the committed pin is what is read"); the pre-push of the pin commit is the read of 4eb2e8cc0b. Evidence: genesis/local-dev/release-20261120/ (integrate-gate.log, push logs); backlog brit-0-3-0-release-findings-2026-11-20.

DELTA 2026-12-16 UTC (status unchanged) — Brit c92bcf0ead has Tests pass success on main 49695794408 and the 0.3.24 binary release 49695881612. Nexus separately refused the immutable gix-macros 0.2.1 lockfile collision.

DELTA 2026-12-19 (status unchanged). Brit pin 0502d5fb to 8cc1150d, annotated brit-v0.4.3. Main CI 50531610642 passed Tests pass, Nexus and a clean consumer. Release 50542395002 attempt 2 matched both independent Linux builds. The read-only publisher matched all 74 packages.
