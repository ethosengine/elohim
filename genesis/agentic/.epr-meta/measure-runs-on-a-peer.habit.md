---
epr-habit-version: 1
id: measure-runs-on-a-peer
invariant: >
  A claimed measure-class run is executed, stored and attested by a peer within its
  declared envelope, and the dev berth is never held by a measure.
status: red
active: false
checks:
  - "a2o @concern:measure-runs-on-a-peer (genesis/a2o/features/compute/measure-on-a-peer.feature; default profile: cd genesis/a2o && npx cucumber-js --tags '@concern:measure-runs-on-a-peer')"
  - "python3 -m unittest genesis.agentic.berth_test (the --class measure refusal case: a measure-class claim on the dev berth is refused exit 3, naming just measure as the alternative — landing in parallel under lane D1)"
guard: >
  Regression risks: (1) a RUN_CLASSES vocabulary that drifts from `pipeline-registry.mjs:45`
  (`build|deploy|verify|measure|profile`) — the berth `--class` flag and this habit's checks
  must both read the same enum, never a locally-invented one; (2) a task envelope that grows a
  cluster object, URL or queue name to route a measure to a peer — R6 refuses this at the gate,
  and the habit must not green off a lane that smuggled one in; (3) never green this off rung H
  alone — rung H (household stand-in, jessica as provider) proves author -> provision -> run ->
  receipt -> attestation -> habit delta, but NOT offload; only rung A (adam on shem, dev berth
  free while a measure runs on the peer that holds the stores) proves the invariant this habit
  actually states.
refs:
  - "plan: /projects/.claude-config/plans/we-ran-into-a-cryptic-robin.md"
  - "tevah spec: genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md §3.1 (berth offer as REA intent matched against under-held commitments) and §5.3 (defaultWritablePaths, stale against MESH_DIR — amend owed)"
  - "berth spec: genesis/docs/superpowers/specs/2026-09-03-workspace-berth-carrying-capacity-design.md (\"It does not gate\" :158-160 becomes false under D1 — amend owed)"
  - "stage spec: genesis/docs/superpowers/specs/2026-09-08-peer-executed-stage-design.md (the envelope D1's `just measure` rides; graduation trigger is a populated `reports/peer-stage/`)"
  - "sibling habit: elohim/elohim-storage/.epr-meta/operator-runtime-surface.habit.md (compute-chain deltas keep landing there; this atom owns the offload property alone)"
retire-when: >
  when measure-class runs have no dev-berth path at all.
---
DELTA 2026-10-16 (status stays RED; unit leg passes): at origin/dev@42941449e, `python3 -m unittest genesis.agentic.berth_test` reported `Ran 44 tests in 13.888s` and `OK`, exit 0; red holds pending the a2o measure-on-a-peer leg.

DELTA 2026-09-27 round 2 (rung H, jessica; status stays RED — check 2 `berth_test` Ran 43 OK, check 1 still 23 `pending` stubs, and guard (3) forbids greening off rung H): the three blockers from round 1 are fixed with tests (53/53 across compute suites): stage-runner sets `process.exitCode` so a >72 KiB frame keeps its END sentinel; `measure.sh` refuses before submit a lane whose bound step code asserts `processControl` or reads another UID's `/proc/<pid>/{environ,exe,fd}` (epr-app-deliverability, epr-app-channel-isolation, name-routing, accountable-correction now refuse, with evidence lines); `$MESH_DIR/scenarios` joins the write-set only for a feature whose steps use owned-doorway-pair; the preflight names why a runtime-config.toml grant lapsed (the storage rewrites the file by temp file + rename(2) on each channel enrollment, and the new file is 0644). The first delegable lane `features/dataplane/doorway-fixture-readiness.feature` passed on the peer twice, with `mesh free` both times: request uhCkkKW4b8VSNqyi82JOBr8R7ke5mUao61_QAjwgi6juDsd6l3XY1 (taskCid bafyreihrcqnrwzmkfuk4szvbar5i4rzmgem2v2wgnb5nzqjbrdxae7jvme, submit 04:51:36Z → completed 04:52:35Z, guest 15 s, `reports/peer-stage/2026-09-27/a804597e…`) and, after the runner also routes the inner `sprint-report-household-*` to guest scratch so it no longer counts as a pre-push T2 receipt, request uhCkkg3o0iGcf5D4A83rjh6p4evdP-MzbzQYtWXdyKNj4ATO-9-0L (taskCid bafyreiagiesi2uqvwqisvasda5dhnkf3je24ybjecxy7yx5jv6t343olpe, 04:53:47Z → 04:54:16Z, guest 12 s, `…/8d44ae1e…`), both 2/2 observedTests. Saved about 0.2 min of berth hold per run: this lane is short, and the requester spends ~3 s. Offload itself still needs rung A.

DELTA 2026-09-27 (rung H, jessica; status stays RED): the chain delegated the serving-receipt lane `features/dataplane/epr-app-deliverability.feature` twice. Grant renewed (grantAction uhCkk5fhCAnTQXigqJDhXHjfe5mTzqkAXdOWwwEb-hRN_K8y0sihz), accepted and completed with receipts, and `mesh` stayed free throughout: requests uhCkkW3yiEb9DJYBwwmJnX8MrZFdbFeU3EirSlrzT4Om0OuqbYx-o and uhCkkEIXxktulKRA5IhiJP_NnTUskFRIzvq7EZk_TFu4pqqGlI695 → `reports/peer-stage/2026-09-27/{ee4f2d90…,c1835400…}`, status failed exit 101 after a 12 s guest run, 5/5 observedTests FAILED. What stopped them: (1) guest EACCES on `mkdtemp $MESH_DIR/scenarios/` — the write-set measure.sh preflights does not list this path; (2) guest EACCES on `readlink /proc/<root mongod>/exe` — the feature's owned-doorway-pair fixture asserts processControl=true, so it cannot be delegated to a UID-separated guest; (3) the stage-runner frame is cut at 72 KiB (`process.exit` right after a large stdout write), so the listener reports "did not carry a framed ELOHIM STAGE REPORT" even for a passing run. The local run took about 4 min; the peer saved 0 min.

DELTA 2026-09-25 (rung H — household stand-in, no offload proven; status stays RED): first evidence: a claimed measure-class run was executed, stored (durable copy + receipt) and its completion verified by the requester on a peer (jessica) within its declared envelope (task bound derived from the real cgroup ceiling; timeout 1500 s; ark death-witness recorded) — run 5 request uhCkka-xfWbXI3fMDOn0Ea6vVhBz4bsj-3xjoAt3gE_FQKV8d0uyx pass, run 6 request uhCkkIbIARyZIZHRvEQeRfLtyUEcxlN_JleGU1cBfhpCXmMqkKZUF pass with the listener-written DELTA on doorway-failover. The invariant's second clause (the dev berth is never held by a measure) is NOT proven: same host, one mesh, the orchestrator session held the verify lease throughout; berth refuses --class measure on the dev berth (45f0e6a9c) but offload needs rung A. The attestation leg is not exercised (no brit-build-ref here). The a2o scenarios of this habit are still pending stubs. Status stays red per R5/R8.

DELTA 2026-09-25: born RED by design — both `checks:` are nameable but neither is green yet.
The a2o concern's steps in `genesis/a2o/steps/compute/measure-on-a-peer.steps.ts` are `pending`-
returning stubs so the feature compiles without claiming evidence it does not have; `--class` on
`genesis/agentic/bin/berth` (and its `berth_test.py` case) is landing in parallel under lane D1 of
the same sprint plan, not built by this delta. The covenant prefers this red, checked commitment
over `unwired` now that both checks are nameable. Status flips only on rung H evidence first
(household stand-in, jessica as provider — proves the chain, not offload); any rung A claim
(adam on shem, the dev berth actually free while a measure runs elsewhere) is a separate, later
delta and is never inferred from rung H alone. A `matthew -> adam` `trusted-friend`/`trusted`
fixture edge was added the same delta in `genesis/data/humans/humans.json` so the relationship
this habit's eventual rung-A run rides is declared where relationships live (imagodei), per R7/R10
of the plan — no pricing shortcut is taken from it.

DELTA 2026-10-21 (status stays RED; provider deployment pending): rebuilt native executor passes 10/10 tests under the exact five controller capabilities, with zero guest capabilities; bootstrap/grant/render tests pass 24/24, source publication tests 9/9, and the clean household peer-mesh lane passes 3 scenarios / 11 steps (genesis/local-dev/jenkins-native-bdd/{executor-production-caps-tests.log,final-bootstrap-grant-tests.log,clean-peer-mesh-live.log}). Adam capacity is declared as one 24Gi/8000m worker; image activation and off-host receipt remain unmeasured. Matthew is the accountable steward; Adam models the fixture provider and Jenkins the delegated requester. That stewardship is an operator declaration, not a separately notarized Matthew-to-Adam relationship.

DELTA 2026-10-21 (status stays RED; refusal proof prepared, not live): explicit-tag Genesis probe for disposable wrong-recipient and already-withdrawn grants passes 19/19 local checks with independent review; both `just gate orchestrator` and `just gate genesis` pass (genesis/local-dev/jenkins-native-bdd/refusal-{orchestrator,genesis}-gate.log). It pins the live worker, preserves denial timestamps, rejects expired refusal attempts, and verifies no task acceptance/completion or native admission. Its private journal is same-pod only; no automatic retry, cross-build recovery or live Adam refusal is claimed. Edge #1672 is building the first worker image; activation and successful off-host BDD remain pending.

DELTA 2026-10-22 (status stays RED; packaging recovery): Edge #1672 published source tools 04ef84c0798e63d5e0a3e95b55f4a75c71077ac5 at sha256:33d11def5d2982b42fa00ca9138eb78ae5643307ebc4b79822404fc63ec510ef, then failed final assembly because storage rejects --version; deployment never ran. All six actual binaries pass bounded --help checks locally. Assembly recovery pins the published component and hApp digests, verifies the embedded checkout, and passes 11/11 subprocess-fixture checks; independent review caught and fixed validation-sibling dispatch. Neither a final worker image nor live Adam execution is claimed by this delta.

DELTA 2026-10-22 (status stays RED; recovery source check): Edge #1673 reached the packaging-only path but the Jenkins client could not mount host containerd snapshots for `nerdctl run`; no image was published or deployment attempted. Embedded checkout verification now runs inside the BuildKit-owned image snapshot, using the same declared inputs.json in both publication paths. Eleven focused checks pass, including actual Git HEAD match/mismatch execution; independent cross-caller review passes. Final assembly, native grant and off-host BDD remain unproven.

DELTA 2026-10-22 (status stays RED; commissioning activation): Edge #1674 SUCCESS published the source04ef worker at sha256:f12646f889ccac01d62a0b11ec2142a16e9a7aa8b0b9d6614c63b072eb94e1c6 and deployed sponsorship without conductor churn. Genesis #1672 observed the native Jenkins hosting grant and exact Adam lamad identity (campaign live-evidence/identities.json). A reviewed seven-day, four-runs/hour G2 declaration expires 2026-10-29T04:54:39Z with no automatic renewal; the Jenkins stage profile remains disabled pending actual native grant/worker capture. Ten capture checks and full Orchestrator/Genesis gates prove expiry/incarnation refusal locally, not live execution.

DELTA 2026-10-22 (status stays RED; activation refused): Edge #1676 applied the enabled Adam worker but its 900-second native activation check did not prove worker PID1, receipt and capacity. Kubernetes rollout success was insufficient; no native G2 artifact or BDD result is claimed. CI now archives bounded worker state and current/previous startup logs on activation refusal, with classified failure and credential redaction, so the next observation can locate the failed bootstrap station without changing the pinned source/runtime.

DELTA 2026-10-22 (status stays RED; evidence delivery): Edge #1678 again refused activation, then Jenkins could not archive root-only diagnostic directories. Public whitelisted evidence now uses 0755 directories and 0644 files, with actual distinct-UID read regression checks; sanitized bounded failure logs also reach the console. No provider startup success, native G2 action or off-host BDD is inferred from fixing this evidence transport.

DELTA 2026-10-22 (status stays RED; read transport unproven): Edge #1679 archived public diagnostics, but every exact-pod/log/exec read returned exit 1. This does not establish a worker bootstrap defect. CI now proves exact-pod read transport before spending the startup budget and retains sanitized bounded stderr; 14 local checks pass, including immediate transport refusal and distinct-UID artifact reads. Native grant/worker/BDD proof remains absent.

DELTA 2026-10-22 (status stays RED; external grant identified): Edge #1681 proves Adam compute-worker CrashLoopBackOff while storage and conductor are Ready; its archived log read says jenkins:jenkins-deployer is forbidden pods/log in elohim-alpha. The existing operator-owned supplemental Role now proposes logs/get and exec/get+create scoped only to elohim-adam-alpha-0 for the existing evidence/native probe. No cluster grant was applied, no native G2 observed, and the pipeline profile remains disabled.

- 2026-10-22 DELTA: Edge #1683 independently read Adam worker logs after the operator RBAC grant; bootstrap fails at UBI10 x86-64-v3 loader. Exact published conductor also SIGILLs on the Sandy Bridge workspace with v2 libraries. Recovery now declares a complete native tools rebuild on the pinned owned v2 UDI base, preserving source04ef and fleet/hApp inputs. Habit remains RED: native G2 and peer execution are not yet observed.

- 2026-10-22 DELTA: Edge #1685 published worker sha256:742f3ded663a429fcec704e63954fd0bd68476cdd72f83a0673c0724a99c5a32 from original source04ef on the pinned v2 base. All 52 exact-image-binary CLI/ELF checks passed on the E5-2667 host using host libraries; this is distinct from full-image bootstrap proof. Adam activation now selects that digest without changing the fixed commissioning grant. Native G2 and peer-stage evidence remain unobserved; habit RED.

- 2026-10-27 DELTA (status stays RED; readiness decoupling prepared, not landed): `fix/compute-worker-supervise` renders an in-container supervisor after edge #1739's worker CrashLoopBackOff took adam's :8090 endpoint and #1740 read `https://elohim.host/epr-head/*` HTTP 502; activation and the authority probe now accept only the live `worker.mjs` child, never the supervisor or a retained receipt. Run on the workspace (outside a sandbox) at 2026-10-27T16Z: compute-worker 16/16, capture-compute-worker-grant 34/34, runner-capture-activation 27/27, runner-authority-transport 7/7. No live Adam recovery is claimed; landing rolls adam's pod and awaits the steward.

- 2026-10-28 DELTA (status stays RED; worker-image port prepared): direct-publication work from a3f974a7f is restored with legacy builders retained, source selection advances to origin/dev 084fdd742 (contains native grant reader 435a81350), and activation refusal retains a classified archive status. `node --test --test-isolation=none` passes 35 dispatch/grant/registry checks and 12 focused refusal cases; full subprocess suites remain blocked by sandbox EPERM/EINVAL (receipts: genesis/local-dev/port-e-worker-image/verification.json). Git staging is refused by the read-only worktree index. No image digest, deployment, native G2 success or off-host BDD is claimed.

DELTA 2026-11-01 (status stays RED; Jenkins observation): Genesis #1719 archived 26 passed, 426 skipped, 37 undefined and 5 pending API scenarios, with no peer-stage report; Edge #1776 refused activation because the persisted checkout failed Git HEAD validation. The Cucumber reader now includes failing hooks and refuses empty/unknown results as passes (35 reader/aggregate checks passed); separate lane summaries explicitly label absent reports unmeasured. A read-only validate-only worker observation and bounded image/persisted Git metadata probes pass 31 pipeline-contract and 40 activation-capture checks. No live worker activation, native task admission or off-host BDD pass is claimed.

DELTA 2026-11-11 (RED preserved): S1 refines the harvest's four stations into `compute/measure-on-a-peer.feature`, `peer-executed-stage.feature` and `ci-runner-stewarded.feature`; the provider selects a variant it can run or refuses before launch, and missing compatibility evidence never becomes permission to launch. One fresh blind read per file under the steward-granted floor; the one correctness finding (a grant assertion after the submission) is fixed. Steps are unbound (@wip); P1-P2 wire them.

DELTA 2026-11-23 (status unchanged; reported by ethosengine d6cfb7e1; landing pending): F4-ask slice 1 — a miss names the project, closure and p90 a peer needs to run that gate for the announcer; device B Verify is pending on self/shem-f4-landing.

DELTA 2026-12-13 (status unchanged): the 2R review plan for enrolling the orchestrator gate (`genesis/docs/superpowers/plans/2026-12-13-carried-gate-enrollment-review-plan.md`) was drafted by a design seat and its citations checked by an independent seat; no run or measurement has been made.
