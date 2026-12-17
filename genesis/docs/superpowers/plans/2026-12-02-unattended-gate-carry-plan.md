---
title: Unattended gate carry under a steward grant
id: unattended-gate-carry-plan
status: active
class: process-meta
date: 2026-12-02
steward: human:matthew
serves: [sprint-lands-each-closure-once]
refines:
  - genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
cites:
  - "native-dev-tooling-over-peers-plan | Parent station F4-ask-unattended sets the end-to-end proof for these seven implementation steps. | sha256:de27b42b3bc23f8d | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "carry-watch-and-exec-root-machinery-design | Defines the carrier machinery, grant checks, gate evidence and rollout conditions for X1 through C3. | sha256:358c1779441266ff | path: genesis/docs/superpowers/specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md"
---

# Unattended gate carry under a steward grant

This plan refines the native developer CI/CD plan’s station F4-ask-unattended, EPR gap
`plans__2026-10-29-native-dev-tooling-over-peers-plan#22`. A carrier device detects a sibling’s
posted gate miss, obtains the local acknowledgement required by its grant, and performs the check.
The parent station’s proof is a landing that reuses that verdict without a hand-off cue to a session
on the carrier. The [carrier design](../specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md)
identifies the files, gates, and rollout conditions for each step.

## Delivery stations

- [x] **X1** — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result. (serves sprint-lands-each-closure-once)
- [x] **X2** — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change. (serves sprint-lands-each-closure-once)
- [x] **X2b** — Have the lander verify that the execution-root commit is in its own dev history and that the candidate’s covered machinery matches before admitting an `exec-root` record. (serves sprint-lands-each-closure-once)
- [x] **X3** — Suppress tracked findings, cycle observations and reading writes during a carried gate while preserving the signed gate result. (serves sprint-lands-each-closure-once)
- [x] **C1** — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher. (serves sprint-lands-each-closure-once)
- [x] **C2** — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`. (serves sprint-lands-each-closure-once)
- [x] **C3** — Enrol the watcher as a device-local supervised process, declared on the carrier and not in the base device manifest. (serves sprint-lands-each-closure-once)
- [x] **F1** — Have a carrier’s `brit` and `epr` heads follow the enrolled code root unattended, `brit` first, with the health checks still read from the served checkout and every landing invariant kept. A refused or unfinished follow carries nothing on the old head. (serves sprint-lands-each-closure-once)
- [x] **F2** — Have berth and the watcher read the device’s gate policy from the enrolled code root, for every berth caller on the device, keeping the comparison of the policy actually used. (serves sprint-lands-each-closure-once)
- [x] **F3-exec-root** — Give the gates worth carrying execution-root coverage: extract the long gates’ recipes into audited committed scripts with exact bindings and lookup contracts, add cargo-bootstrap support, start with `eprfs`, without loosening the inventory to accept what it cannot account for. Met when a real second-device `eprfs` miss is carried green with start and end checks and reused on the lander. (serves sprint-lands-each-closure-once)
- [ ] **F3b-exec-root** — Give the remaining long gates the same execution-root coverage as `eprfs`: an audited inventory for each, in the form F3-exec-root set. Three inventories are complete. Split from F3-exec-root (then named F3) on 2026-12-06, when F3 was ticked on its own “Met means” sentence. (serves sprint-lands-each-closure-once)

Renamed 2026-12-10: F3 and F3b became `F3-exec-root` and `F3b-exec-root`, because the parent plan has its own F3 under the same habit and a station is identified by its habit and name. The journal below keeps the old names. `acts-attributed-to-participants` left `serves:`, because no station here serves it.

A checked item means its checks passed and its technical review closed. It does not mean the item is on dev or that the steward has accepted it; each item’s paragraph below says which of those still stands.

Row 141 precedes C1. The integrator’s choice of milestone and the steward’s rollout decisions remain
as recorded in the design. From a projected checkout, use
`epr flow context genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`
for the seven assertions, their claims and acceptance. Use `epr flow ledger` with the same path for
the dated claims, fulfilments and notes. A later edit gives the plan a new content address. To read a review of an earlier version, pass its commitment CID to `epr flow ledger` in the checkout holding the records.

X3’s carried-run write checks landed in `9ff4c28af`. C2’s two native headline tests passed in the eprfs gate on integration candidate `83695ffc34`, and that commit is in dev’s history.

X1 passed its committed machinery checks at `985011b0f1`. The recipe key and the governance check use the same reader. Of 62 registry recipes on Shem, `schema-dna` and `reach-drift` returned complete inventories. The other 60 named unresolved lookups. Three additional gates use upstream attestations. The enrolled `schema-dna` gate ran its checker and recorded a green verdict. The lander still requires X2b to admit a carried verdict. X2 covers the installed files and executable lookups during a run. EPR records fulfilment and independent technical approval on commitment `bafyreicasnhi3xdv3nmz26jykapvb7ldkwony42cchnh6zewe2eekz7mvi`. Appointed steward acceptance is pending.

X2b passed its checks at `b5a68cd94` on branch `carry/x2b`, built on dev `077e8500a5`, and `carry/integration` holds it from the merge `6b6a8803e`. The lander now admits a carried `exec-root` verdict only after it has checked two things itself. The execution-root commit, the commit whose tree the carrier ran the gate from, must be in the lander’s own `origin/dev` history. The covered machinery at the verdict’s commit must equal the machinery at that execution-root commit, and the inventory of both must be complete. A changed machinery file, an unreadable submodule pin, an unresolved lookup and an execution root outside dev history are each refused, and a match with a newer execution root does not excuse a machinery change since the candidate’s merge base with dev. The default `GATE_CARRY_ADMIT=shadow` still changes no decision. `genesis/orchestrator/gate-x2b-lander.test.mjs` runs the real admission path with the native verdict and admission answers stubbed, in six cases: a matching candidate is admitted, a changed `check-dna.mjs` is refused by name, an unreadable pin and an unresolved lookup are each refused, and an execution root outside dev history is refused. The test passed 6 of 6 with none skipped on Ethosengine and Shem, and removing the admit line fails the first case. A Codex gpt-6-astra read-only review of `412a9c729` returned SAFE TO INTEGRATE with one advisory, that a skipped suite could sit under a green tree gate; the implementer’s report records the answer to it as `e23869f94`. The topic push of the integration branch was red once on this test. The fixture overlay wrote each overlaid program at mode 100644, and the audit compares mode as well as bytes, so `berth`, which the inventory declares at 100755, was refused. The overlay now writes each program at its declared mode, which is the change in `b5a68cd94`; the red was a fixture fault and not a pinned historical base. X2b is on dev since `4a68555c1c`. It landed with X2 and the three C1 packets as one integration, because each edits gate governance paths; X2’s commits are on the watcher’s branch, as its paragraph below explains. Its EPR commitment is `bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y`. Appointed steward acceptance is pending.

The lander audits the execution-root commit against its own trusted declaration of the machinery readers and pinned programs, not against the declaration committed at that execution root (`genesis/orchestrator/gate-bootstrap-inventory.mjs` near lines 205 to 240 and `genesis/orchestrator/gate-evidence.mjs` near lines 790 to 845). A carried verdict recorded as `exec-root` whose execution root predates the lander’s newest declaration or pin change is therefore refused as `execution-root check unavailable`, and the lander runs the gate itself. This fails safe. It costs the reuse of one landing after every pin change, until the carrier re-carries at a current execution root.

C1 was cut into three packets, C1-ack, C1-native and C1-watcher, set out in the [cut](../sprints/2026-12-03-unattended-carry/c1-cut.md) with the watcher’s start steps S0 to S3, its pass steps P1 to P18 and rulings R1 to R5. The cut document reached dev with the integration at `4a68555c1c`. The orchestrator’s rulings R1 to R12 are flow notes on the C1 commitment; read them with `epr flow ledger` on this plan’s path. The watcher is the pass that `held-tool-watch carry-watch` runs under a carry grant.

Packet C1-ack is the answering side. Berth, the device’s session and note tool, now prints each note’s device-local number in the line a session sees. The `berth-note-inject` hook recognises a well-formed proposal from a sender named `carrier:` plus the first twelve characters of the grant, and only when the note came from a carrier on the same device. It shows the proposal’s miss, project, commit, closure and grant, the inspection command `epr flow carry show --miss … --project … --closure … --commit … --grant … --json`, and the reply form `berth say --session <own> "carry-ack #<dseq>"`, still framed as untrusted data. The hook never replies. Its package body says that a proposal is information, that the reply is the session’s own decision after it has checked the grant with `carry show`, that a reply commits the device to one gate run, and that silence is a valid answer. At `010ed541b` on branch `carry/c1-ack` the Shem run passed 400 tests and 115 subtests. The first review, at `a00452a96`, returned FIX FIRST because a note from another device that named itself `carrier:<prefix>` was shown as a proposal. After the same-device fix the re-review returned SAFE TO INTEGRATE. The accepted residual is that a process on the same device can label itself as a carrier.

Packet C1-native adds the `epr` verbs the watcher calls. `epr flow intend --carry` takes `--grant G --exec-root X` to record a granted claim as the runner’s own act with no session, `--declined REASON` to record a decline from a closed set of thirteen reasons that does not count as a carry, and `--release-carry C --grant G` to release a granted claim. `peer intents` lists this device’s declines for each miss. `epr flow carry answerer --session S --json` says whether a session may answer. `carry observe --measure carry-unanswered@1|carry-grant-expired@1 --grant G --subject S` writes each exception observation once. `carry show --json` adds a `reasonCode`. `carry record` refuses a grant that differs from its claim’s grant. `carry watch --grant G` starts the watcher with a fixed list of environment variables, none of them a session or Git variable. A decline recorded under a claim’s own grant writes the release of that claim in the same batch (`write_decline` in `elohim/eprfs/epr-cli/src/flow/carry.rs`). A later release of that claim answers that it is already released, settled or lapsed, and the watcher counts that answer as released. A claim whose release fails twice stays live until it lapses, and the grant bounds how long that can be; the watcher says so and exits non-zero. At `f3879696` on branch `carry/c1-native` the tests, which drive the built binary, passed: `flow_carry` 35, `flow_carry_admit` 55 and the `flow::carry` library tests 54, with clippy and `cargo fmt` clean. Two Codex gpt-6-astra read-only reviews found six blocking items and then one more, a claim lifetime check that a replay skipped. The orchestrator read the final 19-line fix itself and recorded the approval, and an independent Codex check of that fix then returned SAFE. The branch’s last commit, `869c6f66`, re-keys two read-set digests in `genesis/orchestrator/gate-input-audit.test.mjs` for the one fixture the new tests read. The integration branch `carry/integration` at `e5bb8a5869` held dev `077e8500a5`, X2b, C1-ack, C1-native and two backlog rows, and `just gate eprfs` on it exited 0 on Shem in about 45 minutes.

Packet C1-watcher is the pass itself, in `genesis/agentic/bin/held-tool-watch`. It is merged into `carry/integration` at `b87b6e77`, at the branch head `1b6ecb5e38`.

Codex gpt-6-astra read the watcher six times, read-only: three reviews, a closure review of eight rulings, a final check of six, and a narrow check of one. Each returned FIX FIRST, and the items narrowed from design gaps in the first reviews to single call sites in the last. Every item was either fixed with a test that fails without the fix or accepted by a recorded ruling; the rulings are R13 to R21 on the C1 commitment. The narrow check at `1b6ecb5e38` confirmed the last ruling, that start-up and in-pass cleanup remove a carry worktree through one guarded function, and raised one item: at start-up a removal the watcher refuses is printed and the watcher carries on. The orchestrator accepted that as built (R21), because the refusal removes nothing and a watcher that would not start over residue it does not own would stop carrying on that device. So C1-watcher has no approving technical-review verdict. The last verdict on record is changes-requested on that one item, and the orchestrator’s ruling accepts the item as built; the ruling is the orchestrator’s decision and is not an independent approval. At that head the watcher’s own suite is 205 tests with 1 skipped, the three orchestrator suites that cover its pins pass (10, 45 and 157 tests), and after the tests were strengthened no mutation of the lines the last three rounds changed survives. That head is on dev since `4a68555c1c`. C1 stays open until the watcher has run in the foreground on the carrier under a grant.

X2 is the execution-root comparison inside the carried gate, in the same file and in `genesis/orchestrator/gate-evidence.mjs` and `gate-recipe-key.mjs`. Its own review, at `ad310dc7a0` on branch `carry/x2`, returned FIX FIRST, and the fixes were made on the watcher branch from `06fe81de06` on, so that branch superseded `carry/x2`. A Codex closure check of those findings at `1b6ecb5e38` returned X2 CLOSED. A walk or read error in a package tree now refuses the comparison. Each justfile on disk is compared with its own checkout’s commit, and the selected recipe and its machinery must match the execution root, in both checkouts, before and after the gate. Manifests found on disk are compared with the committed set. The carried gate runs with `GATE_TASK=off`, so it spawns no ark executable. A candidate that matches the execution root is still declined when governance paths changed since its merge base with dev, and `genesis/orchestrator/gate-recipe-key.test.mjs` asserts it. A verdict is recorded as `exec-root` only after the start and end checks both pass, as `candidate` after a failed end check, and not at all after a failed start check. The stated limit is that the comparison covers the package trees the inventory declares and the install inputs, not every byte under `node_modules`, and that a package digest shows the tree was stable across the run, not that its initial content was independently checked. Appointed steward acceptance is pending.

The watcher was rehearsed four times on Shem. The first three rehearsals stood in the native calls with a driver and stood in pool pressure. A fourth rehearsal drove the real native verbs from the integration candidate `epr` against a scratch root: the claim, the re-read before launch, a decline, the release, and a claim kept after a recorded verdict. It made 18 checks and all passed. The logs are in `genesis/local-dev/carry-1203/rehearsal/` and `rehearsal4/` on Shem. That directory is gitignored campaign state on one device, so it is device-local evidence and not a path a reader of the repository can open. The capacity rule stays strict, as it is in the watcher: the watcher declines `capacity` when the cargo pool verdict is not ok. The real verdict on Shem during the rehearsals was `warn`, which is why the rehearsals stood pool pressure in.

Limits of the unattended watcher as built. A candidate that changes an install input is declined by the unattended watcher and falls back to an attended carry or the lander’s own gate. The install inputs are any workspace `package.json`, the lockfile, `.npmrc`, `pnpm-workspace.yaml`, `.pnpmfile.cjs`, a `.gitattributes` at any level, and `patches/`. An install input that a commit holds as a symlink declines `exec-root`, whatever it points at. A pass also does nothing while the checkout the watcher was launched from differs from the execution root in the watcher script, in berth, in berth’s policy file or in berth’s import closure, so a checkout that lags `origin/dev` idles the pass. C3 answers this for the watcher’s own code by giving the watcher a code root that follows dev; the device’s policy file is still read from the main checkout, which is the missing station described under C3. At start the watcher removes a leftover carry directory only when its own receipt names it. It selects nothing by name and makes no process scan, and it removes a directory only when that directory’s `.git` file names the registration the receipt recorded and no part of its path is a symlink. Four residuals are accepted. A local process that can write the watcher’s status directory can forge a receipt. A worktree add that is cut off half-way leaves its directory for a person, and the next pass for that commit declines. A claim whose release fails twice stays live until it lapses. Residue the watcher will not remove at start-up is printed and left, and C3 should record an observation when that happens. The lander’s check of the execution root, described under X2b, adds the limit that a pin change costs one landing its reuse.

Backlog row 179 is cured in the same landing by branch `carry/intents-batch`, from Ethosengine session 8c6bb834. The `epr peer intents` probe now lands with four Git processes whether it reads 1 miss or 60. It probes only a full 40 or 64 hex commit id, and a record without a full commit id is not a miss. Two Codex gpt-6-astra read-only reviews ran on it, the orchestrator read its last commit `fe36a4fb2` against its own ruling, and it is merged into `carry/integration` at `ef5364dee`.

C3’s code is on dev since `3b264fe147` (2026-12-04); the enrolment on a carrier, which is what the checkbox asks for, is not done. The orchestrator ruled its shape on 2026-12-03, under the steward’s delegation of that day: C3 is a device-local declaration on the carrier and not an edit of the base device manifest with a fleet roll. The carrier’s facts are as Ethosengine’s session reported them and were not re-read on Shem. The device supervisor runs one process today, `epr peer serve`. `epr device run` takes `--name`, `--env`, `--ready-line` and `--restart`, and runs a declared tool by path with no pre-step. A declared `--env` applies after the supervisor scrubs its environment, so `PATH` can carry the `just` 1.58 that the carrier needs (backlog row 178). On 2026-12-03 the carrier’s installed `epr` had no `flow carry` verb; the paragraph on the missing station below says how that changed. Before C3 the watcher printed no ready line, never fast-forwarded its root, and ran from the checkout the device’s peer serves, which on a developer device is the shared main checkout.

The first C3 ruling named a declaration that could not work: it passed `--root` to `epr flow carry watch`, and that launcher accepts only `--grant` and `--every`. The implementer’s design note found this, the orchestrator recorded the correction, and a Codex gpt-6-astra design check was read before the shape was ruled again on 2026-12-04. The C3 commitment holds six rulings by the orchestrator. The first, of 2026-12-03, is the one corrected here. The second, of 2026-12-04, set the shape below. The third, the same day, changed the start order. The fourth, after a review of the whole C3 range, answered each of that review’s findings. The fifth accepted the four findings of a check of those changes. The sixth accepted what a last check left open, as residuals named below. The paragraphs below state the shape after all six, as it is built and on dev. None of it has run under the device supervisor.

The watcher gets a code root of its own, kept at dev’s tip without a person, because a main checkout is routinely behind dev or holds uncommitted work, and the pass declines there. The code root is a linked worktree of the main checkout on a reserved local branch `carry/root`. It is not a separate clone, because the native verbs look commits up in the served repository and a clone would not share them. The records stay where sessions write them: the carrier lock, the status directory, the receipts, the run logs and every native call keep using the served store. Only the fetch, the creation and removal of carry worktrees, and the comparison of source with the execution root move to the code root.

The code root reaches the watcher through the launcher. `epr flow carry watch` takes an optional `--code-root R`, runs the watcher script inside R with R as its working directory, and passes the served store as `--store-root`. Without `--code-root` the launcher behaves as before. A device-local setting read by the main checkout’s copy of the watcher was refused, because the first process would then be whatever version of the watcher the main checkout holds.

The third ruling changed the start order, because a slow fetch before the ready line could use up the supervisor’s patience for that line. At start the watcher takes the carrier lock, reads its count of abnormal exits, verifies the grant, and checks the code root’s identity: a linked worktree of the served repository, enrolled by the steward’s marker in that repository’s common config, on `carry/root`, and not the served checkout itself. Only then does it print its ready line, so nothing that touches the network comes before it. After the ready line it fetches, records the fetched dev tip by commit id, and fast-forwards the code root to it, only when the root is clean, has no operation in progress, and its HEAD is an ancestor of that tip. A fetch that fails or times out at start is not an exit: the watcher says so and goes on to its passes on the code it has. A refused identity check or a refused fast-forward stops the watcher with exit 0, because no restart cures it. When the watcher’s own script changed across the fast-forward, or when a later pass finds that dev has moved or that the script on disk is no longer the one loaded, the watcher exits with code 4 before it launches anything, and the supervisor starts it again on the new code. Exit 4 is not an abnormal exit and does not count toward the bound described below. This replaces the earlier idea of a non-zero exit when `--passes` completes; `--passes` keeps exit 0.

A grant the device read and found expired, revoked or malformed stops the watcher with exit 0 before the ready line. An unreadable grant or a failed tool exits non-zero, and the supervisor’s own limits bound the retries before the ready line. After the ready line the watcher bounds its own loop: three abnormal exits in a row with no clean pass between them make the next start exit 0 with a printed line. A clean pass is one that read dev and ended without an abnormal exit. A start that finds the record of an earlier start that never ended counts it as one abnormal exit, so a hard death is counted. A stop the supervisor sends at any time after that record is written is an orderly end: it removes the record and is not counted. A count the watcher cannot read or cannot write stops it, and a pass whose fetch failed does not clear the count. Failures before the ready line are not counted by the watcher: that bound is the supervisor’s, and it has not been measured under the supervisor yet. The declaration will be made with `--restart transient`, a ready line, and a `PATH` that carries `just` 1.58; the [enrolment runbook](../sprints/2026-12-03-unattended-carry/c3-enrolment-runbook.md) gives the steps, the lines the watcher prints, and what the first supervised run must show. This design relies on `--restart transient` restarting a process that exits non-zero and leaving one that exits 0 stopped, as Ethosengine’s session reported the supervisor’s behaviour. That, and what the supervisor does with an exit 0 that comes before the ready line, will be checked on the carrier when the declaration is made.

C3 is two packets, both on dev. C3-native is the launcher change, commit `0ccee4a2e6`; a Codex gpt-6-astra read-only review returned SAFE TO INTEGRATE, with two advisories on test coverage. C3-watcher is the watcher change. It has no approving review. Three Codex gpt-6-astra read-only reviews ran on it on 2026-12-04 and each returned CHANGES REQUESTED. The first, of the whole C3 range, led to the fourth ruling and its thirteen changes. The second closed eleven of those thirteen and found four defects in the other two; the fifth ruling accepted all four. The third closed two of those four and left the other two partly open, with four windows in them. The sixth ruling accepts those windows as built, and that ruling is the orchestrator’s decision under the steward’s delegation, not an independent approval. The windows are these. A signal in the instants between creating the start record and marking it leaves the record, so the next start counts one abnormal exit that did not happen. A signal while the record is being removed leaves the exit code the watcher was already ending with. A signal while a real start-up exception is being counted can lose that one count. A status directory that fails twice in a row, on removing the record and on restoring the count, raises the count on each start until the watcher stops with a line that names both files. None of the four makes a watcher carry what it should not. A hard kill was tested by leaving the record behind and not by killing a process.

C3 took two landing attempts from Shem. The first was refused after 78 minutes by the `agentic-tools` gate: three watcher tests asserted on the watcher’s exact lines, and that gate runs them with a relative entry on `PATH`, which the watcher drops and reports. The tests had passed by hand, outside the gate. The fix is in the test fixture, commit `3b264fe147`; the watcher is unchanged. The second attempt landed in 22 minutes and reused Shem’s own verdicts of the first for `orchestrator`, `jenkins-bridge`, `eprfs-live-corpus` and `eprfs`. This is the same lesson as the pipeline failure described below: a test that asserts on what its environment holds has to set that environment itself.

One station is missing from this plan and is not built. A carrier’s `epr` head advances only when its main checkout reaches the landed head. After the landing of `4a68555c1c`, Ethosengine’s gate had put the new `epr` in its bin-store, and the device kept running the old one, with no `flow carry` verb, because its main checkout was behind dev with uncommitted changes. So a dedicated code root refreshes the watcher’s code and not the native verbs it calls. Until the `epr` head can follow dev without a person moving the main checkout, an unattended carrier does not pick up new verbs unattended. The orchestrator recorded this as a note on the C3 commitment. It is not a checkbox here, because this plan’s checklist is not extended or renumbered. On 2026-12-04 Ethosengine’s head did advance, as its session reported, after that session moved the main checkout to the landed head with the steward’s answers at its terminal. That is the manual step this station would remove. The C3 review showed a second face of the same station: a pass compares the device’s gate policy file, which the device reads from its main checkout, with the candidate’s, so a change to `genesis/agentic/pool-policy.json` on dev idles a carrier until its main checkout moves. The lander waits in the same way: when Shem landed `e2b9b424f9`, its own push hook printed that Shem’s new `epr` head lands at the next session arrival.

The station is now two items at the end of the checklist, F1 and F2, added on 2026-12-04 after the steward ruled on the question the design check had ended with: may an enrolled code root govern unattended device-wide binary and policy adoption, or must either stay pinned by a person. His words at Shem’s terminal: “the network has the final say over the root. This enables patterns like auto-update over distributed compute, but we could still have build or providence evidence from a device as an attestation.” The orchestrator reads that as follows, and the reading is the orchestrator’s: what is published on dev decides what a device runs, a carrier’s tool heads and gate policy may follow the enrolled code root with no person moving the main checkout, and the device’s own build or provenance record is an attestation about the bytes it adopted and not the authority for adopting them. The checklist is extended by appending, so the seven earlier items keep their numbers.

F1 was done once by hand on Shem on 2026-12-04, which is evidence for its design and not the station. Shem’s main checkout was fast-forwarded to dev. From it, the follow of `brit` did nothing, because the `brit` submodule there held another lane’s uncommitted work, and the follow of `epr` was refused on its pairing check against the device’s `brit`, then 0.3.5. From a clean linked worktree at dev, `epr bin follow --tool brit --repo <that worktree>` built `brit` 0.3.20 in 44 minutes and landed it, and the same command for `epr` then landed with the pairing check passing. So the two heads are coupled, the order `brit` then `epr` crossed fifteen releases without a bridge release on this device, and a clean root follows where a dirty main checkout cannot. Not shown by that run: the same from the watcher, the restart of the device’s supervisor that a new `epr` head implies, and the policy face (F2). The design check’s build brief for F1 is kept with the sprint’s working files and names the call sites, the refusal codes and the tests.

The integration landed on dev at `4a68555c1c` on 2026-12-04. Shem published `carry/integration` at that head through its own push hook, and Ethosengine landed it on dev through its own, after the steward confirmed at its terminal, so both devices gated the same head. Shem’s push took 47 minutes; its `eprfs` gate took 42 seconds because it reused Shem’s own verdict of an hour earlier for the same closure. The rule that declines a verdict when a governance-class file changes applies to a sibling’s verdict, not to a device’s own. Ethosengine’s push took about 37 minutes with `eprfs` at 624 seconds, as its session reported. No verdict crossed between the devices: the gates enabled for reuse declined a sibling’s verdict by rule, because the integration changes a governance-class file, `elohim/eprfs/epr-cli/src/peer.rs`.

The pipeline then failed on that head. Build 295 of `elohim-eprfs/dev` failed one launcher test that both devices’ gates had passed. The pipeline’s `python3` is a wrapper that exports `PYTHONNOUSERSITE` before it runs the real interpreter, which is after the launcher has cleared the environment, and the test’s list of names an interpreter may add did not hold that name. The launcher was right and is unchanged. A test-only fix landed on dev at `e2b9b424f9` from Shem on 2026-12-04: the test now passes its own value of that name and asserts that value does not arrive. That push took 70 minutes and reused no gate. A device gate ran this test only under its own interpreter, and nothing on a device shows the pipeline’s interpreter before a landing. On 2026-12-03 Ethosengine ran the `eprfs` gate in 660 s and 525 s and a full topic-push gate set in 1,612 s and 968 s. On Shem the `eprfs` gate took about 45 minutes. The parent proof, two devices and a landing that reuses the carried verdict without a hand-off cue to a session on the carrier, has not run. It needs the carrier’s `epr` head at a commit that holds C3, which means its main checkout moved again (the head Ethosengine’s session reported on 2026-12-04 was built before C3), a grant the steward records on the carrier, the enrolment of C3 there, and a candidate that changes no governance-class file, since a governance-class change is gated by every device that lands it.

## The first two-device trial, 2026-12-04

The trial ran with the watcher attended on Ethosengine (no supervisor yet), a grant the steward recorded there, and a test-only candidate from Shem, `4799ac97bf`, handed over on `refs/heads/self/carry-trial-6`. No verdict was carried. Each attempt went one step further than the one before and stopped on a defect, and each stop declined: nothing wrong was carried. In order:

1. **The runbook named the wrong grant identifier.** The watcher takes the grant’s commitment identifier, and the runbook gave the clause identifier. Nine passes printed `grant not verified (grant); no miss chosen`. Runbook corrected.
2. **Those nine lines were invisible while they happened.** The watcher flushed only its ready line, and its launcher drops `PYTHONUNBUFFERED`. Repaired: the watcher line-buffers its output.
3. **A grant’s ref is a branch glob with no `refs/` or `heads/` in front.** A grant recorded with `heads/self/…` is accepted and covers nothing. The steward recorded a second grant. Runbook corrected.
4. **The answering session needs an actor claim.** The carrier’s session checked the proposal and replied inside the window; the reply was not counted (`no-actor-claim`) and the watcher declined the miss as unanswered. Runbook corrected.
5. **A declined miss cannot be asked again.** A miss event is one per intent; an intent with the same change id, tree, base and closures is the same intent; `--supersedes` refuses across change ids; and the hand-over hook posts misses only for the gates its push range selects, which for an existing ref is the old tip to the new one. What worked was an empty commit (`f8e37bd30a`) for a new change id and the hand-over’s two `epr flow intend` calls made by hand. The hand-over has no way to ask again; that is owed.
6. **One declined gate masked every other miss of its intent.** The watcher keyed a recorded decline by event and grant, and an event lists every project. Repaired: the key now includes the project and its closure.
7. **No gate with a native source closure could be carried at all.** The watcher recomputes a key from a private empty directory, built so that no Cargo or rustup discovery file is in its ancestry. `epr bin source-state` runs `cargo metadata` from there; cargo reads config from the working directory, does not find the repository’s `.cargo/config.toml`, does not know registry `elohim`, and fails; the source closure then falls back to the whole tree. The carrier computed `9547d1…` where the lander had announced `2e7532…` for `eprfs`, and the same happened for `orchestrator-tree`. The two devices agree when they compute the key the ordinary way. Repaired in the watcher: the code root’s committed cargo config is placed in the private directory, read from the commit object, and a candidate whose committed config differs is declined. Checked on Shem by running the repaired watcher’s own recomputation against the trial commit: the carrier’s key without the config, the lander’s with it. What stays unguarded, and declines when it differs: how `rustc` resolves for a gate with no toolchain pin, a device’s own cargo home config, and the contents of its offline cache.
8. **The carrier needs the candidate’s submodule pin objects.** `jenkins-bridge`, which has no native closure, matched on key and was declined by the governance check because the carrier’s `brit` store did not hold the pin dev names. The carrier fetched it. The watcher does not; owed.
9. **A submodule whose git directory is not absorbed is invisible from a linked worktree.** The same check then failed on `elohim/holochain-conductor`: the commit was on the device, in a git directory that sits inside the main checkout’s submodule checkout, where the pin lookup (`moduleStore`) did not look. The steward agreed to absorb it; git refused, because that submodule has linked worktrees of its own. Repaired in the lookup, which now also reads the main checkout’s own submodule directory.

The repairs for 2, 6, 7 and 9 change the watcher or gate machinery, so the carrier needs them on dev before it can carry anything. The orchestrator ruled to land them on top of the trial commit with Shem’s own gates, so that the trial ref stays an ancestor of dev and the steward’s second grant still covers a later candidate pushed there. The trial commit therefore lands without having been carried. The parent proof is then run on a new small candidate, with the carrier’s watcher started with `--code-root` so that it reads the repaired watcher from its code root.

Two things the trial showed that are not defects of the carry. The key recomputation is the first place anything ran the gate’s native key away from a checkout, and no test fixture had a workspace that names a registry, so two reviews and both devices’ gates passed code that could not match a key. And a carrier is a second device’s layout: its submodule stores, its git directory layout and its actor claims differed from Shem’s in ways no gate on Shem could have shown. The second point is the case for running the proof on two devices before calling a gate change met.

## The repairs landing and the second trial, 2026-12-04

The receipts and logs named below are under `genesis/local-dev/carry-1203/` on Shem. That directory is gitignored, so a reader of the repository cannot open them.

The repairs landed on dev at 19:43Z as `01275ab841`: 17 commits on the trial commit `f8e37bd30a`, every gate run by Shem, none carried. It took four attempts and 3 h 43 min, for a batch whose gates take about 80 minutes.

1. **Attempt 1 had two reds.** In `agentic-shift`, a berth test found a process alive after `berth status --json` returned. Under load (24 busy processes, 12 parallel runs) it failed 126 of 400 runs. Each survivor was a grandchild already killed and not yet exited, and berth waited for the group leader only. Fixed in `d3263a97d8`, on dev: a kill waits up to one second for every member of the group and names what it cannot confirm; 0 of 400 failed after. In `orchestrator-tree`, four serving-receipt tests failed. Since brit 0.3.20, `brit-build-ref validate get` prints a `cid` field beside a verified note. The reader in `genesis/a2o/scripts/lib/household-attestation.ts` requires an exact field set, so every record the new brit verified read as “signature does not verify”, silently. A real signed attestation could not count as a serving receipt on any device that had followed the brit pin landed that morning (`080b7a84de`); the report-file path still worked. The pin move had selected only the attested `brit` gate, so nothing ran the receipt tests under the new brit. Fixed in `01275ab841`: the reader takes a string `cid` off brit’s printed view only, a stored note carrying `cid` is still refused, and each test names the brit it runs; 45 of 45 passed under both brit 0.3.20 and 0.3.5.
2. **Attempt 2 was refused in 19 seconds** by the preflight row `storage-client-dist`. The receipt fix selects `genesis-a2o`, and the landing worktree had never built `elohim/sdk/storage-client-ts/dist`.
3. **Attempt 3 failed `agentic-tools` after 1,514 s** (usual: about 360 s) on hook timing bounds. The orchestrator had asked an implementer for a load reproduction without saying when, and it ran while the gates did (load average 40 on 24 cores). That was an orchestration error, not a defect of the batch. Rule taken: no load reproduction while a landing or a carried gate runs on the device, and a brief that asks for one says when.
4. **Attempt 4 landed**, reusing attempt 3’s greens for five gates.

Both code reds would have shown in a run of the selected gates on the assembled head before the first push.

The second trial ran at 19:52Z on candidate `d79f0b7534`, which is dev plus one test-only commit that pins the grant-ref trap of stop 3. It was handed over on `refs/heads/self/carry-trial-6` with a four-hour wait, and the hook posted eight misses. The carrier’s watcher ran attended from its enrolled code root at the repaired dev head. Its brit did not follow, because its `elohim/brit` submodule was on a feature branch. The key check tolerates that: a different fingerprint declines.

10. **The start check covers two of the repository’s 62 gates.** The carrier acknowledged `eprfs`, `eprfs-live-corpus`, `orchestrator-tree` and `jenkins-bridge` under the steward’s second grant. The acknowledgements were counted, the proposals shown, and the key and grant checks passed, and the watcher declined each as “execution-root coverage incomplete”. No gate ran. Shem’s own reading with the landed code over all 62 gate projects: `schema-dna` and `reach-drift` are coverable, each a recipe of one literal `node` line; 13 gates with a cargo run stop at “bootstrap Cargo preflight Python lookup is unsupported”; the rest stop on a recipe the machinery inventory cannot resolve (command substitution in the eprfs recipes; `node`, `pnpm`, `bash`, `cd`, `cargo` and `git` as unbound commands). The cause: the start check proves that the carrier runs the lander’s gate machinery by a closed inventory of what a recipe can execute. It was built and tested on `schema-dna`, nobody ran it over the gates this plan names, and the first trial stopped on key mismatches before it reached the check. So, as built, the carry saves nothing on the long gates, and the parent proof as written is not met.

The candidate `d79f0b7534` then landed on dev at 20:43Z, uncarried. Shem’s own gate times for it: `eprfs` 1,171 s, `orchestrator-tree` 362 s, `orchestrator` 295 s, `eprfs-live-corpus` 106 s, `jenkins-bridge` 56 s, `cargo-bridge` 50 s, `rust-style` 46 s and `address-profile-lint` 27 s. There is no carrier time to set beside them, because the carrier ran no gate.

What the two trials did show, on two devices under a real grant: intent and misses posted by the hand-over; uncued proposals shown on the carrier with their fields; an acknowledgement counted only from a session with an actor claim; grant verification, including the ref form; the key recomputed off a checkout and matched; the governance and pin checks; and ten stops, every one a decline, with nothing wrong carried. What they did not show: a carried gate run, a verdict crossing, reuse with `independence: sibling`, and the watcher under the supervisor.

### Stations after the trials

F3 is appended to the checklist above, after F2, so the earlier items keep their numbers.

- **F1, 2026-12-11.** Interactive arrival now keeps the same order: `just dev prep peer` follows `brit`, verifies its head, then follows `epr`, and a refused `brit` follow refuses prep before `epr` moves (`ec4b25611`, on dev at `458e331d1`). Before it, prep skipped both tools at arrival and followed only `epr`; shem sat on `brit` 0.3.20 through three pin moves. Still owed for the box: one recorded unattended recovery by a carrier whose `epr` predates the follow form.
- **F1**, a carrier’s tool heads following the enrolled code root, was built on `carry/f1` and replayed onto dev as `carry/f1-on-dev` (`876313eef6`). The read-only reviewer reviewed it to “no open P1” after five re-checks (receipts `receipts/f1-review.md`, and `receipts/f1-recheck.md` to `receipts/f1-recheck-5.md`). It is not landed, and it has had no gate run and no real-device run. Its rulings, one line each, with S the served main checkout and R the code root:
  - A pass carries only when both tools are landed or unchanged and equal to R, so a device that does not declare `bin:brit` cannot carry.
  - S is validated by git as R’s main worktree.
  - There is no lock at launch: the gate executes the verified pair, pinned by content address, and the pass line names both.
  - A gate whose recipe resolves device tooling around the pin is declined (`agentic-tools` today).
  - The carried child runs with `GATE_GRADE=off`.
  - The native decline recorder deduplicates by event, project, closure and grant.

  Owed before it lands: the carrier story measured at gate-shaped load (it failed 16 of 30 at about twice that load, near the product’s 60-second first-spawn wait), and its own landing.

  2026-12-04, later: measured, as “F1 measured” under the third trial below says, and ruled to land unchanged. It has not landed: the fleet-roll preflight refuses it, so it waits for the steward to time a fleet roll (see “F1 measured” below).
- **F3**, execution-root coverage for the gates worth carrying, is new, opened by the orchestrator’s ruling. Its design check is done (receipt `receipts/f3-coverage-design.md`), and the design is this. Extract the long gates’ recipes into audited committed scripts with exact bindings and lookup contracts, add cargo-bootstrap support, and start with `eprfs`. Do not loosen the inventory to accept what it cannot account for. `gate-machinery-coverage.test.mjs` asserts a committed set of covered gate names. A root justfile edit re-keys every gate, so the recipe edits go as one batch, together with routing the pre-build `debug/epr … source-state` reads (justfile `_gate-eprfs` and `_eprfs-ingest-around`) through the pinned epr. Met means a real second-device `eprfs` miss carried green with start and end checks, and reuse on the lander.

  The design memo was written and reviewed the same day (receipts `f3-design-memo.md`, at the campaign directory’s top level, and `receipts/f3-memo-review.md`: proceed with changes). For `eprfs` the inventory has 40 unresolved rows: 4 of recipe grammar, 31 unbound commands, 4 unreviewed program lookups and 1 cargo bootstrap. The program walk skips any script that contains `cd`. Slice 1 is `eprfs` only. The orchestrator’s rulings after the review:
  - A carried `eprfs` run neither ingests nor produces a tool.
  - One resolved reader does both source-state reads.
  - The contracts live in the bootstrap declaration, and they are recursive for everything a script resolves.
  - The watcher’s cargo-config checks land before the commit that makes `eprfs` covered.
  - `eprfs-live-corpus` and `memory-ceremony` are extracted in the same justfile edit, as mechanical moves, and are not yet covered.

  Slice 1’s implementation is owed. Owner: this session’s successor on Shem.
- **The runner’s cargo slot preflight.** The F3 memo found, and the reviewer confirmed the failure path of, a defect in `genesis/orchestrator/run-local-gate.sh` that needs no carry. The member-list filter ran `python3 -c` in the cargo workspace directory, where a file named like a standard module replaces that module, and it swallowed the failure. So the runner forgot no fingerprints and stamped the new slot owner, and another checkout’s test binaries could then be reused. No tracked file on dev triggers it (the superproject tree was checked; submodules were not walked), and actual stale-binary reuse was not shown end to end. The orchestrator ruled that the fix goes first and alone: Python runs isolated; a failed or empty enumeration refuses; no path stamps an owner without invalidating; an environment failure blocks the gate with no verdict; and the toolchain pin is exported before the preflight. The fix is on branch `carry/runner-preflight`, in review, not landed.

The parent proof moves behind F3.

## The third trial and the first carried gate, 2026-12-04

The receipts and logs named below are under `genesis/local-dev/carry-1203/` on Shem, which is gitignored.

The steward recorded a third grant on the carrier from his words at its terminal: project `schema-dna`, ref `self/carry-trial-6`, until 2026-12-05T06:00Z (commitment `bafyreigys3wmpbe5hppq64dcybzamuhl2q7krpmt5ypsx2zwvj2niyjsmq`, as the carrier reports). `schema-dna` was chosen because it is one of the two gates the start check covers. The candidate was documentation lines in `elohim/holochain/dna/NETWORK_UPGRADES.md`, which select only `schema-dna` locally. It was not meant for dev, because a change under the DNA directory dispatches the DNA pipeline in CI. The trial ran before F1 landed, on purpose: under F1 a carrier whose brit does not follow its code root cannot carry, and the carrier’s brit was on a feature branch.

11. **A gate with no toolchain pin keys on the device’s default `rustc`.** On the first head, `f3bddffff6` at 21:43Z, the proposal was shown and acknowledged, and the watcher declined on the key. Only the `rustc` field of the key material differed: the key hashes `rustc -vV`, and for a gate with no cargo environment that is the device’s rustup default (Shem 1.99.0, the carrier 1.99.1). On the second head, `368cc28a63`, both ends set `RUSTUP_TOOLCHAIN=1.100.0`, and the watcher declined on the key again, because it scrubs its environment by design and the variable never reached it. On the third head, `4ce6035e99`, Shem installed 1.99.1 and announced with it, and the key check passed on the carrier. The steward then set the carrier’s default to 1.100.0. Owed: the key reads the pool-policy pin for every gate, or leaves `rustc` out for a gate that compiles nothing. That re-keys gates, so it goes with F3’s batched edits.
12. **The watcher’s own environment failed its own start check.** With the key passed, the watcher declined `execution-root coverage incomplete: bootstrap lookup override: PYTHONPYCACHEPREFIX`. `carry_watch_env` sets that variable to the run’s private directory, so that no `__pycache__` beside a served source is read, and the bootstrap inventory refused every Python override. So on dev no gate could be carried at all, the two covered ones included. No test had handed the watcher’s real child environment to the real expectation: the watcher’s tests stubbed the node call, and the expectation’s tests built the environment by hand. Fixed on dev (`2154bfba76`, `59d1c8bb47`): the inventory admits the prefix only for a carried run, for a directory outside any Git checkout whose ancestors nobody else can write, empty, owner-only, with bytecode writing off; the end check requires it still empty; and a new test passes the real environment through the real expectation, and a sweep with it found no other refused variable. The read-only reviewer reviewed it twice and approved (receipts `receipts/pycache-accept-review.md` and `receipts/pycache-accept-recheck.md`). Declared residual: a candidate’s own test process runs as the same user and can write into that directory during the run; the carry does not contain hostile same-user code, and a ref the grant covers is one its pusher could have pushed to dev. The first landing attempt was refused by `orchestrator-tree`. The fixture of `gate-x2b-lander.test.mjs` built its execution root from the checkout’s bootstrap declaration and pinned programs but not the reader, and this was the first commit to change the reader since that test landed. Fixed in `1eb3416302`, which landed at 23:21Z. The orchestrator had told the implementer to run no gates and then pushed without a run of the selected gates on the assembled head: the lesson of the repairs landing, repeated the same day.

Two facts of the hand-over. The trial ref only moves forward, so a candidate rebased onto the new dev was refused, and dev was brought in by a merge commit (`4bba524747`; a Git fallback, since brit 0.3.20 has only a fast-forward merge). The hook selects gates from the pushed ref’s own range, so that merge posted misses for dev’s gates (`address-profile-lint`, `orchestrator`, `orchestrator-tree`) and none for `schema-dna`; one more commit under the DNA directory (`a66674aa8d`) posted the `schema-dna` miss.

**The first carried gate ran at 23:27Z.** The candidate was `a66674aa8d` (dev `1eb3416302` plus the documentation lines), closure `91cfdd6e2edd…`. On the carrier, as its session reports: acknowledged at 23:27:20Z; the start check passed; the gate ran about 2.5 s and exited 0; the end check passed against E `1eb34163`; carry record `bafyreibpunm2xo3ilnatnmyq627swpz5hg6zvykc6fabs7qgyivbt3fgt4` (machinery `exec-root`, exit 0). Read on Shem: `epr peer verdicts` listed the carrier’s green for that project, closure and commit (observed 23:27:48Z), and `GATE_EVIDENCE=reuse just gate schema-dna` at the candidate printed `schema-dna reused: green in 1 s on the sibling … independence: sibling`, exit 0 (log `logs/lander-reuse-schema-dna.log`).

What it is not. It is not unattended: the watcher was started by hand and restarted four times. It is not a long gate: `schema-dna` is one node script. It is not a dev landing: reuse was shown by a gate run at the candidate. And the lander did not admit it as a carried verdict. `epr flow carry admit-verdict` on Shem answered admit, reason `steward-device`, grant null, so the reuse stood on the ordinary sibling rule, and the lander read neither the carry record nor the grant. The carrier itself reported `admit-verdict --own` false, `exec-root-unverified`. The lander-side path that admits a verdict because it was carried from a verified execution root has still run only in `gate-x2b-lander.test.mjs`.

**F1 measured.** `just gate eprfs` on `carry/f1-on-dev` (`50af3631ed`), as a pre-landing run, exited 0 with no failures in 2,732 s, and `carrier_restart_survives_parent_exit` passed. (Correction, 2026-12-05: the exit code is wrong. The log of that run, `logs/f1-eprfs-gate-prelanding.log`, shows every test binary passing and green evidence recorded, and then ends `error: recipe gate failed with exit code 1`, `GATE_EXIT=1` at 22:24:51Z, with no failing step named. The cause of that exit is not established. F1 later landed through the hook with `eprfs` green, in `3897ee1376`.) Under 24 busy processes on 24 cores it had passed once (594 s) and failed once on the product’s 60 s first-spawn wait for the peer; without load it passed 5 of 5, at 129 to 142 s. After that wait fires the supervisor records not-ready once and the ark keeps running (the implementer’s reading). The orchestrator ruled that F1 lands unchanged.

That ruling was made at about 22:30Z without the fleet-roll check, which the orchestrator’s own standing note says to run when a change is first committed. Checked by hand at 23:42Z, the fleet-roll preflight refused F1 (`gate-preflight.mjs --fleet-roll`, exit 3). F1 changes `elohim/eprfs/device-runtime/src/bin_store/**` (follow_record, landing, lifecycle and tests) and `elohim/sdk/schemas/v1/views/bin-follow.schema.json` with its generated `elohim/sdk/storage-client-ts/src/generated/bin-follow.ts`, so CI would select an Edge build and its deploy step (elohim-edge: cargo-build-storage, build-doorway-app, build-edge-image, deploy-manifests). F1 also selects 21 local gates, not the handful the orchestrator had assumed. F1 is ready at `carry/f1-on-dev` `f6f73873cf` on dev `1eb3416302`: the real start check refuses nothing the watcher sets, the lander fixture test passed 6 with 0 failures, the inventory 11 with 0, `gate-recipe-key` 45 with 0, and the watcher 321 passed with 1 skipped. A fleet roll is the steward’s to time, so F1 waits for his word.

**The runner preflight fix, split.** After three reviews (receipts `receipts/runner-preflight-review.md`, `receipts/runner-preflight-recheck.md` and `receipts/runner-preflight-recheck-2.md`) the orchestrator split it. To land: the slot preflight, on branch `carry/runner-preflight-2` at head `38b7ab0477`. Python runs isolated; a failed or empty enumeration refuses; no path stamps an owner without invalidating (with no `Cargo.toml` where the runner looks, as for `manifest-hygiene`, the whole slot is invalidated); symlinks on the delete path block the gate; and environment failures before the recipe report the gate as not run, with no verdict. Withdrawn: what a carried run records when its gate did not run. On dev a held slot in a carried run is recorded as an unstopped non-zero exit and vetoes later verdicts for that grant, project, commit and closure. The attempted cure trusted an exit code and a log that a candidate’s recipe can produce. It needs a not-run outcome owned by the supervisor, and it goes with F3 slice 1.

The order of what is owed:

1. F1’s landing, with the fleet roll the steward times.
2. The preflight fix’s landing, which re-keys every local gate once.
3. F3 slice 1 (`eprfs`), with the carried not-run outcome and the key’s toolchain read.
4. The lander reading a carried verdict as carried.
5. The watcher under the supervisor (C3 enrolment).
6. Then the parent proof on `eprfs`.

## The night after: what F3 slice 1 and the joint head established, 2026-12-05

The receipts and logs named below are under `genesis/local-dev/carry-1203/` on Shem, which is gitignored. Times are UTC. Anything not read from a receipt, log or commit is marked.

### The runner fix landed

The slot preflight fix landed on dev as `e8d5e3dab0`, pushed 00:29:51Z with brit through the gated hook. It is the split ruled on 2026-12-04: Python runs isolated, a failed or empty enumeration refuses, no path stamps a slot owner without invalidating, a symlink on the delete path blocks the gate, and an environment stop before the recipe reports the gate as not run with no verdict.

The fourth review (`receipts/runner-preflight-final.md`) still requested changes. It found the split clean, ordinary publication safe and the pins matching, and kept one objection: in a carried run a failed, empty or malformed enumeration now exits 73 where dev swallowed the failure, so the unchanged watcher records an unstopped non-zero exit and the carrier judge vetoes later verdicts for that grant, project, commit and closure. The orchestrator ruled to land with that objection standing, for three reasons:

1. Direction. On dev the same case runs the recipe over fingerprints it failed to forget and can cross a green; a veto is the safe side, and its cost is one grant, project, commit and closure identity.
2. Reach. The path runs only for a gate with a cargo slot. The two gates a carrier could run then (`schema-dna`, `reach-drift`) are root-justfile recipes with none, read from their manifests, so no carried run can reach it until `eprfs` is covered.
3. The cure the reviewer asks for, a not-run outcome the supervisor owns, is an item of F3 slice 1, the slice that makes `eprfs` covered. Isolating carried runs here would mean keeping the swallowed failure for them.

Landing facts: the gate phase took 71 s with `GATE_EVIDENCE=reuse` (`address-profile-lint` ran in 29 s; `orchestrator` and `orchestrator-tree` were reused from greens recorded 17 and 7 minutes earlier at the same head in another worktree, 870 s paid once before the push). The `dev-integration` lease claim took 246 s: it was first REFUSED as unconfirmed by the third device, and became effective 229 s into the override wait (log `logs/dev-landing-runner.log`). The lease wait was three times the gate time. The third device's part is unconfirmed.

### F1 cannot land alone

F1 (the carrier's tool heads following the enrolled code root) changes `elohim/eprfs/device-runtime/src/bin_store/**`, an Edge input, so the fleet-roll preflight refuses the push without `[edge:roll]`. The orchestrator had ruled that F1 lands unchanged before it ran that check. The check now runs by hand on the candidate head before any assembly.

### The third device and the joint head

The ThinkPad (did:key `z6MkgHju…xMbu`) handed over `refs/heads/self/thinkpad-peer-arrival` at 00:46Z to 00:51Z: `4c461777d7` on dev `e8d5e3dab0`, one commit, "peer artifacts qualified before EPR is built on an enrolled device" (16 files, `device-runtime` `bin_store`, `epr-cli`, worktree prep and the root justfile's `dev prep` dispatch). It is also an Edge input. It posted 14 misses; its own `eprfs` and `orchestrator` gates fail there for host reasons (multi-call coreutils fixtures, a fixed `PATH`). No grant existed for it on Shem and only two gates were covered, so nothing was carried. Shem ran 12 of the 14 as its own gate runs in the prepared integration worktree, one at a time, with no reuse and no fixes (`elohim-storage` and `steward-node` were not run). That is not a grant and not a landing; the ThinkPad may reuse the greens under the ordinary sibling rule. Each of the 12 logs under `logs/thinkpad/` ends in an `evidence: recorded` line. The summary file mislabelled the `eprfs-live-corpus` run as a second `rust-style-checker` row and gives it no seconds, so its cell is empty:

| gate | seconds |
|---|---|
| `address-profile-lint` | 32 |
| `gherkin-prepush-lint` | 18 |
| `rust-style-checker` | 302 |
| `eprfs-live-corpus` | not recorded |
| `orchestrator` | 1007 |
| `orchestrator-tree` | 554 |
| `jenkins-bridge` | 320 |
| `cargo-bridge` | 338 |
| `genesis` | 70 |
| `genesis-a2o` | 325 |
| `elohim-ark` | 244 |
| `eprfs` | 1607 |

The two devices agreed a plan: one push from Shem holding the ThinkPad commit and then F1, one `[edge:roll]`, and every gate run at the joint head. The joint head was `16355c1832` on `carry/joint-roll-1`: 17 commits over `e8d5e3dab0`, being the ThinkPad commit, F1's commits replayed after it, and `16355c1832` on top. That commit makes `Store::installed_covers` decide from one read of `current.json`, so the installed commit and the release CID come from one snapshot (the ThinkPad asked for exactly this). It has no test, because no seam exists without a real race.

All 29 gates selected at the joint head ran on Shem (`logs/joint/summary.txt`, complete, first-run seconds):

| gate | exit | seconds | gate | exit | seconds |
|---|---|---|---|---|---|
| `eprfs` | 0 | 1348 | `orchestrator` | 0 | 602 |
| `address-profile-lint` | 0 | 29 | `orchestrator-tree` | 0 | 562 |
| `gherkin-prepush-lint` | 0 | 18 | `jenkins-bridge` | 0 | 143 |
| `schema-dna` | 0 | 16 | `cargo-bridge` | 0 | 124 |
| `schema-validate` | 0 | 20 | `elohim-ark` | 0 | 157 |
| `schema-codegen` | 0 | 32 | `epr-storage` | 0 | 1641 |
| `domain-types` | 0 | 75 | `epr-app-package` | 0 | 74 |
| `storage-client-ts` | 0 | 38 | `elohim-app` | 1 | 208 |
| `epr-ts` | 0 | 19 | `steward-node` | 0 | 2091 |
| `seam-guidance-contracts` | 0 | 4 | `elohim-storage` | 0 | 4271 |
| `dialogue-stasis` | 1 | 119 | `memory-ceremony` | 0 | 438 |
| `agentic-shift` | 0 | 345 | `agentic-tools` | 0 | 356 |
| `rust-style` | 0 | 50 | `rust-style-checker` | 0 | 302 |
| `eprfs-live-corpus` | 0 | 163 | `genesis` | 0 | 71 |
| `genesis-a2o` | 0 | 280 | | | |

Two reds on the first run, both green on rerun (`summary2.txt`):

- `elohim-app` (208 s) refused at a preflight row, `REFUSED element-dists: unbuilt element package(s) a selected gate imports: elohim-core elohim-imagodei elohim-qahal`, printed the refusal, and ran on anyway to a red; the landing worktree had unbuilt element packages. Rerun after the element builds: green in 526 s (`elohim-app-2.log`).
- `dialogue-stasis` (119 s) lost one concurrent turn-ended event (`test_concurrent_invocations_allocate_unique_sequences`). Rerun: green in 137 s (`dialogue-stasis-2.log`). It remains a possible race in the sense hook (backlog row 205).

The steward's word, about 05:15Z in the Shem orchestrator session: "roll as soon as is convenient, lets try and make some progress tonight". Its scope as asked of him: one push from Shem to dev of the joint head, carrying one `[edge:roll]` marker and its reason, once every selected gate is green; one fleet roll. It does not cover a second roll, F3 or any grant.

It landed at 09:08Z as dev `3897ee1376`: the ThinkPad commit, F1 replayed, `16355c1832` and one empty `[edge:roll]` commit quoting the steward's word (`logs/dev-landing-roll.log`, `PUSH_EXIT=0`, settle `tool=brit released=ok`). The hook's gate phase took 3063 s. It reused 12 greens recorded at `16355c1832` (seconds as run): `schema-dna` 14, `epr-ts` 11, `genesis` 24, `elohim-ark` 19, `orchestrator` 12, `rust-style-checker` 14, `jenkins-bridge` 29, `orchestrator-tree` 18, `eprfs-live-corpus` 67, `steward-node` 60, `eprfs` 65, `elohim-storage` 52. It reran 17 projects that are "not enabled for reuse" (see backlog row 213). The `dev-integration` lease claim took 250 s, again waiting on the third device's acknowledgement (backlog row 200). The roll was the steward's to time; the plan does not record the fleet's outcome.

### F3 slice 1

F3 slice 1 landed at 09:40Z as dev `ef5d6f4a09` (`logs/dev-landing-f3.log`, `PUSH_EXIT=0`, settle `tool=brit released=ok`): 20 commits on the joint head, branch `carry/f3-slice1b` at `9d0cd16de5`, its changed lines byte-identical to the range the reviewer approved. The fleet-roll preflight was clear (no Edge input); 11 gates were selected, `orchestrator` and `orchestrator-tree` were reused from the slice worktree and the rest ran. `eprfs` reads COVERED on dev. The 20 commits, oldest first, as on dev:

- `f6ba67d80b` the cargo lookup travels with the expectation; the watcher holds it at both ends.
- `94d88fb43b` the `eprfs`, live-corpus and memory-ceremony recipes run committed scripts.
- `b07338dd21` a carried gate stages its verdict; the carrier publishes it only after the end check.
- `cc2805e113` refuse cargo configurations that include or do not parse; one home rule, held at both ends.
- `632f22a030` a test-only guard for a grandchild reaped between `/proc`'s open and read.
- `cb580a1021` publication checks the candidate's tested source, a carried red is never netted out, the record states the settlement's end.
- `8168a491bb` a carried verdict names its carry claim and grant, so admission pairs it with that claim's record.
- `abe0082693` `eprfs` is covered under recursive recipe contracts, with cargo checked at the commit and in the launch environment.
- `f0a110b888` the real `eprfs` endpoint test runs on a checkout made as `refresh_trusted` makes one.
- `46278a2274` the coverage floor: `eprfs`, `reach-drift` and `schema-dna` stay COVERED.
- `0095040dd9` every gate keys and runs on the pool-policy toolchain pin, not the device's rustup default.
- `0e62fa6faf` an `eprfs` source reader found as a bin-store launcher reads with the release it selects.
- `f5763f2137` the coverage floor is read as the watcher reads it, and in `gitEnv()`.
- `9efe5cc9cb` the inventory's environment rule closes the cargo and rust families only; the keep-list closes the launch.
- `7cd1fbad2a` the item-6 test launches `run-local-gate` without the outer gate's cargo slot.
- `3dc3e58b78` cleanup removes the carry worktree's own pool family through the pool's guarded removal.
- `b65106dcc5` `dna-extern-lints` keeps the device toolchain; a slotless block and a resolver exit say what happened.
- `88fd339199` one removal order for worktree then family; a grant readiness line; toolchain overrides are governance.
- `9b022f5ec9` the in-use probe covers the carry's own family; a symlinked pool root is resolved.
- `ef5d6f4a09` the admission budget is 20 s, read from logs; functional tests no longer race it.

What changed in the design after review:

- (a) The supervising code owns what crosses. Under a carried run the gate runner stages its verdict, and the watcher has E's runner publish it only after the end check, under the conditions of the ruling. This closes row 192 for carried runs without changing the `GATE_CARRY_ADMIT` default.
- (b) Cargo configuration is checked at both ends. Includes and unparsable files refuse, and one home rule serves both ends.
- (c) Recursive recipe contracts make `eprfs` COVERED, with `schema-dna` and `reach-drift`, and a floor test holds the three.
- (d) Every gate keys and runs on the pool-policy toolchain pin, which closes the stop of 2026-12-04 (row 190). Exception: `dna-extern-lints` keys and runs on the device default through a null override in `pool-policy.json`, because its WASM clippy legs need a toolchain with the WASM standard library and the pin is not known to carry it (the review of the late commits found the regression). A toolchain override is of governance class.
- (e) The carried verdict names its carry claim and grant, so admission under `on` and `on-own` pairs it with that claim's record. The default `shadow` is unchanged.
- (f) The pool family of a carry is removed after its worktree, in that order, through the pool's guarded removal, with three accepted cache-only residuals. A symlinked pool root is device configuration and is resolved. Busy assets stay; lock namespaces may remain.
- (g) The admission budget for an enforced ask is 20 s and fails closed; the default shadow ask stays 1 s per ask and 2 s in all, and cannot change reuse. An enforced refusal prints `[admission N ms]`.
- (h) The watcher prints a positive `grant verified: … (checked now; admission checks again)` line. It is a point-in-time check, not admission.

What changes for a device that never carries (from `receipts/f3-final-review.md`, finding 2): every gate keys and runs on the toolchain pin and blocks without it, so every gate re-keys once; a slotted recipe needs a successful `started` write, or it blocks with exit 73; recipes lose `GATE_SLOT_WAIT_RESULT` and an inherited `GATE_CARRY_STAGE` is stripped; the `eprfs` precheck runs `python3 -I -S` and its ingest uses one resolved device or fallback reader at both ends, which changes how cleanliness is decided; the memory-ceremony recipe stops echoing individual commands; expanded script and lookup inventories affect keys, dirty checks, ordinary sibling-reuse fences and shadow diagnostics; explicit admission enforcement can spend 20 s. Costs for a carried run: a carried `eprfs` run builds cold, in its own pool family.

Method and reviews: the slice was reviewed commit by commit by a read-only reviewer while the implementer continued, seven receipts for the slice (`f3-item1-review`, `f3-staged-verdict-review`, `f3-fixes-recheck`, `f3-item3-review`, `f3-late-commits-review`, `f3-cleanup-dna-review`, `f3-cleanup-recheck`, each CHANGES REQUESTED, each ruled within the hour), then `f3-final-review`: APPROVED, MAY LAND, on `16355c1832..9d0cd16de5` and all seven receipts. The runner fix, by comparison, took three whole-branch rounds. The reviewer did not verify any runtime behaviour or test result, ran no cargo, tests or gates, and read committed objects through Git because brit refused to start on its read-only filesystem. The implementer's evidence at the head, as the orchestrator recorded it at 08:40Z: `orchestrator-tree` green twice in a row, `orchestrator` green, the `eprfs` gate green in 1836 s as a full run, `dna-extern-lints` green in 202 s, and the watcher, x2b, recipe-key, gate-grant, gate-evidence, gate-runner and bootstrap-inventory suites passing. The slice landed without waiting for a rehearsal that ends in an admitted green, because landing activates nothing and every path fails closed.

### The rehearsal

Before and during the slice the orchestrator rehearsed a carried `eprfs` run locally, on one device. The first stops were environmental. The watcher's capacity check declined at 83% of `/projects` used (it admits under 80%). The pool's `land` family held 98.5 GB of cold slots from landing worktrees of 25 November; `cargo-pool prune family land` freed them and the volume fell to 69%. A real carrier also needs a mooring visible in `berth status --json` and its device on the participant roster. The capacity decline and the pool-family leak were the real-carrier findings; the leak is fixed in the slice (item f above).

Thirteen attempts' worth of stops followed. Runs 9 and 12 reached the real cold gate (2562 s and 3383 s) under the watcher's scrubbed environment, passed the end check, had E's publisher publish the verdict, wrote the carrier record, and were refused by the lander with `carrier-exit-nonzero`, which was correct for a red. Both reds were faults of the rehearsal's own stub of the brit build ref. Each was reproduced in seconds, and the tool was resolved under the watcher's real environment with no stub. The orchestrator's note of 08:40Z said three rehearsals reached the real cold gate. That was corrected the same day: two did, runs 9 and 12; runs 10 and 11 stopped in the rehearsal's own lane wait before any gate. Harness stops cost about three hours.

Run 13 (E=`9d0cd16de5`, 08:34Z to 10:03Z) ended with no verdict. The compile finished about 09:05Z; the tests then hung until the 90 minute carry deadline, the carrier stopped the gate, and the outcome was retained after 5536 s (`f3s1/rehearsal/run13.log`). There were two causes:

1. Harness. The fixed stub execs the `bin-launch` alias, which takes `BRIT_BUILD_REF_BIN` (set by the test fixture to the stub) as its candidate and execs the stub again: an endless exec loop, sampled live.
2. A real defect, on dev since the watcher landed. `_stop_carried_gate` called `gate-live stop --now`, which confirms only after the run has closed as well as stopped. A carried run is closed only by the watcher, after it has confirmed the stop, so a carried stop could never confirm: three attempts of 45 s, then "gate stop unconfirmed", the run left open, the worktree and its pool family (about 7 GB) retained. It fails closed: no verdict and nothing admitted.

The fix is dev-bound commit `327eb76a27` (`fix(carry): a carried stop confirms on its own gate-stopped record and its child's exit`): `gate-live stop --now --until-stopped` exits 0 once a gate-stopped record names this request, and the watcher confirms only on such a record naming its own request (or an already closed run), then waits for its own gate process to exit before closing the run interrupted. A process that does not exit stays unconfirmed and retained. Ordinary `stop --now` is unchanged. The old tests passed because the suite's fake gate-live wrote the run's close itself on `stop`, which the real one never does. The fake now keeps the real contract, and new tests run the real gate-live with a real gate process; the same test against the old stop code fails after 3 x 40 s, exactly as run 13 did. No further hour-long rehearsal until the fix landed.

Stated plainly: there is no admitted green end to end yet, no real carried deadline stop has been seen end to end after the fix, and no second device has carried a gate for this slice. The first carried gate of 2026-12-04 was `schema-dna`, 2.5 s, and the lander took it as an ordinary sibling green.

### The roll did not reach the fleet

Read from Jenkins about 10:45Z on 2026-12-05. Orchestrator 2566 dispatched `elohim-holochain/dev` 1544 and `elohim-edge/dev` 1954 for `3897ee1376`. DNA 1544 failed in DNA Integration before any test ran: it could not execute the cached bindgen build script under `/cargo-target` (`No such file or directory`, 0 compile requests). Edge 1954 built the images and ended UNSTABLE at "Deploy Edge Node - Alpha": the deploy was refused because DNA run 1544 ended FAILURE, and a fleet never rolls on an unattested DNA.

The cause, per the triage agent: the DNA flake asks for holonix `main-0.7` while `flake.lock` records `main-0.6`, so nix re-locks to upstream's tip on every run; upstream moved on 2026-12-04 (glibc 2.42-67 to 2.42-103, holochain 0.7.1 to 0.7.2); `/cargo-target` is a persistent volume and cargo's fingerprints do not cover the dynamic loader, so cached build scripts point at a loader that no longer exists. It was not caused by the pushed range, which changed no flake, lock or DNA tree. It does not heal by itself: every DNA run fails the same way, so every Edge deploy is refused.

Open. A fix exists, unpushed: `e4e356426d` on `fix/ci-sweettest-target-keyed-by-nix-shell`, which keys the cargo output directory on the nix shell's store paths. It edits the DNA Jenkinsfile, so the fleet-roll preflight refuses it without an `[edge:roll]` declaration, and the steward's word covered one roll push only. A second such push waits for his word. The roll's outcome on the fleet is therefore not yet established. The ci backlog item is `ci-sweettest-target-cache-outlives-nix-shell`.

### The first carry of `eprfs`: a runbook for the two-device proof

The carrier (ethosengine) fast-forwarded its main checkout and its enrolment prechecks passed; it stopped at the grant, which needs the steward at its terminal. The grant to record, from his words: project `eprfs`, ref `self/carry-trial-7`, valid to 2026-12-07T06:00Z. Next is the two-device proof on that ref. The final review's three items to observe on that first carry:

1. The watcher's pass line reads `pass E=… trusted=… served watcher=… berth=… imports=… policy=… device tools brit=… epr=…`, followed by `grant verified: … runner=… projects=… until=… (checked now; admission checks again)`.
2. With both cargo seats busy, time the lander's full admission with the real `CLOSURE`, `COMMIT` and `CARRIER`: `time node --input-type=module -e 'import {grantAdmission} from "./genesis/orchestrator/gate-grant.mjs"; console.log(grantAdmission({root:process.cwd(),project:"eprfs",closure:process.env.CLOSURE,commit:process.env.COMMIT,device:process.env.CARRIER}));'`. Require `admit: true, reason: 'exec-root'`; native admission alone is insufficient.
3. After settlement, observe `pool family carry-<12hex>-eprfs slots removed` and confirm `test ! -e "$POOL/family/carry-${COMMIT:0:12}-eprfs"`. Busy assets must remain; lock namespaces may remain.

The order of what is owed after this: the lander reading a carried verdict as carried under `on` or `on-own` (the default `shadow` is unchanged and the steward rules on enforcement, row 192); the watcher under the supervisor (C3 enrolment); then the parent proof on `eprfs`.

## The carrier enrolled, two attempts, and the two-device proof, 2026-12-05 (11:45Z to 20:15Z)

The receipts and logs named below are under `genesis/local-dev/carry-1203/` on Shem, which is gitignored. Times are UTC. What another device reported by berth note is marked as its report; nothing here was re-read on that device from Shem. The checklist at the top of this plan is left as it was: flipping a box is the orchestrator's act with the reviewer's verdict beside it, and this section only states what evidence each station now has.

### Landings of the day after the roll

| time | dev | what | evidence |
|---|---|---|---|
| 11:45Z | `afa23ad7ca` | documents batch 5, the carried-stop fix `327eb76a27` and its revision | settle `tool=brit held=14s released=ok` |
| 14:05Z | `a599c680e1` | F3 slice 2: the watcher reads the gate preflight before launch and appends one stop notice to the live run | settle `held=13s released=ok` |
| 17:27:08Z | `6885cc5add` | F2 (six commits to `cd657d8c66`), the watcher batch, the runbook, one fixture fix | `logs/dev-landing-train2.log`, ten gates in 1,585 s |
| 18:09:11Z | `6026299ac6` | berth trusts the checkout it resolved, for its own isolated git calls | `logs/dev-landing-train3.log`, five gates in 1,325 s |
| 20:02:36Z | `900a4baeec` | `epr flow carry watch` stays the supervised process; landed with the carried `eprfs` verdict reused | `logs/dev-landing-attempt2.log`, gate phase 1,129 s |

Each settle line reads `landed … tool=brit … released=ok`.

### Rehearsals 14 to 16 and why they stopped

Run 14a (11:52Z, E=`afa23ad7ca`, a 180 s carry deadline) was the first real carried deadline stop to settle end to end on landed code: the stop request was named by a gate-stopped record 0.25 s later, the child exited at 0.42 s, the run closed interrupted at 0.48 s, the claim was released and the decline recorded at 1.7 s, and the worktree and pool family slots were gone by 43 s. Nothing was published and the carrier record reads `stopped=deadline`. The family directory stays, because the pool keeps a directory that holds a gate lock as a stable namespace; the proof checklist therefore reads “slots removed”, not “directory gone” (`f3s1/rehearsal/run14a.log`).

Run 14b corrected an earlier reading. The plan said above that runs 9 and 12 reached the cold gate and were refused as reds caused by a stub. Every rehearsal log read since (9, 13, 14a, 14b) opens with a preflight failure of class `submodules`, because the scratch checkout was a fresh clone with no active submodule, and the gate runner then exits 1 whatever the gate's verdict. In run 14b the `eprfs` verdict was exit 0 in 2,532 s, `just gate` exited 1, and the watcher vetoed the stage. So no rehearsal before run 16 reached the lander's admission. It is also a second face of backlog row 212: a gate ran 42 minutes past a REFUSED preflight row. F3 slice 2 is the cure for a carried run: a REFUSED row now declines before any gate child.

Run 16 (Shem alone, fixture grant) was the first rehearsal with a green carried gate end to end on the carrier side: preflight read in 22.4 s, `eprfs` exit 0 in 2,889 s, end check passed, the staged verdict published at 13:42:55Z, a carrier record with machinery `exec-root`. The lander step was then replayed in seconds on the saved notes (14:11Z): `grantAdmission` answered `admit: true, reason: 'exec-root'` in 5,637 ms and `decideReuse` answered reuse on the own-workspace path. Two corrections to the harness got there (the stub's notes in brit's real envelope, and the replayed stage carrying the fields the runner computes). The rehearsals stopped there by ruling: brit signature verification, the sibling path and one unbroken run were left to two devices. One committed-code finding in passing is owed: when publication fails on a green carried gate, the carrier record write fails too, so no record is written (`f3s1/rehearsal/replay1.log`, `replay2.log`).

### C3 on the carrier: three defects only an enrolled carrier meets

Ethosengine enrolled its code root and the steward recorded a grant at its terminal: project `eprfs`, ref `self/carry-trial-7`, valid to 2026-12-06T11:00Z, commitment `bafyreiel4kyl6b2s…` (as the carrier reports; the runbook section above says 2026-12-07T06:00Z, which was the request, not what was recorded). Three defects followed, each invisible to every gate on Shem and on the ThinkPad.

1. **F1 bootstrap gap.** The supervised watcher reached ready and exited 1 on each of four starts: `follow brit refused arguments: unknown flag --health-repo`. The flag arrived with F1, which was in the carrier's checkout, but its head `epr` was built before F1 and nothing had rebuilt it. A carrier whose `epr` predates the follow form the watcher uses cannot heal itself, because the follow is the call that fails. The carrier's session followed `brit` (0.3.13 to 0.3.20) and `epr` by hand, as Shem had on 2026-12-04. Unassigned: a first follow in the old form, or a watcher that says so.
2. **The supervisor could never see the watcher as ready.** The runbook's declaration with a ready line yields two readiness rungs in ark: the stdout line, then the identity of the running executable against the declared artifact, with 5 s patience. `epr flow carry watch` replaced itself with the Python watcher by exec, so the running executable was `python3` and the second rung could not hold: ark killed the watcher 5 s after its ready line. No supervised watcher had ever stayed up; the trial of 2026-12-04 ran attended. For the proof the orchestrator ruled that the carrier declares the watcher with no ready line (supervised for death and restart only). The fix is the commit the proof carried, described below.
3. **F2 refused every claim on the carrier within two minutes of landing.** Berth resolves the enrolled policy with git under `GIT_CONFIG_GLOBAL=/dev/null`, which drops the device's `safe.directory`. On an enrolled device whose checkout belongs to another uid (the carrier: uid 0, checkout uid 1234, git 2.52.0) `git worktree list` exits 128 “dubious ownership”, the policy is unavailable and every claim refuses. Shem has the same ownership and is not enrolled; the ThinkPad owns its checkout. Fixed forward as `6772527fce` and `6026299ac6`: berth passes `-c safe.directory=<the main checkout it resolved>` on its own isolated git calls and refuses a checkout path that ends in `/*`, which git would read as subtree trust (the reviewer's blocking finding, `receipts/berth-policy-trust-review.md`). The orchestrator had first ruled a private config file, believing git ignores a command-line `safe.directory`; the implementer measured on git 2.52.0 that command scope is honoured, and the ruling was withdrawn. The carrier verified the fix on its device before it landed (its note 7773: policy line resolved, a claim and release succeeded), and the F2 author's review on the ThinkPad found no weakened invariant.

The lesson is the one the first trial stated, now with three more instances: a carrier is a second device's layout and enrolment state, and a change to what an enrolled carrier runs is not met until that carrier has run it.

### The first F2 landing attempt and two orchestrator misses

The first attempt of the F2 train (head `cd657d8c66`, started 15:56Z) was refused by its own hook at 16:46Z after 2,957 s: `agentic-shift` red at 198 s, the other nine gates green, `eprfs` in 1,284 s (`logs/dev-landing-train1.log`). `shift_lease_test`'s readiness fixture marked its root with an empty `.git` file, and F2's berth refuses every claim under a marker it cannot follow. The fixture now writes a `.git` file naming a separate git directory (`6885cc5add`); no product code changed. Two misses were the orchestrator's: `agentic-shift` was in the printed selection and was not run on the head before the push, and the progress checks looked for the push's exit and not for a gate verdict, so about 24 minutes ran after the red. Since then every selected gate not yet seen green on the head is run first, and a wake on the first failed gate is armed beside every landing.

### Carry attempt 1: a full gate, then a decline

Shem handed over `916ac26871` on `refs/heads/self/carry-trial-7` at 14:35:50Z; the hook posted six misses. On the carrier, as its session reports: acknowledged, start check passed, gate start 14:38:21Z, `eprfs` exit 0 in 1,110 s, end check passed, then `carried stage decline: no usable stage (the stage names another project, commit or closure than this carrier computed)`. Nothing was published and no carrier record was written. Fail-closed held, at the cost of a 1,110 s gate.

The cause, found by the carrier's session on its device: the watcher runs under ark with `HOME`, `PATH` and `XDG_*` only. The device's rustup lives at `/opt/rust/rustup`, so under that environment rustup has no default toolchain. The gate's own evidence call (`gate-source-state.mjs` `nativeGateState`) checked that a toolchain was named and then spawned `epr bin source-state` without it, and keyed a different native closure (`bd440fd35834…`) than the announced `6ba98d36ca3d…`, which the watcher's start check had computed with an execution root. A session's environment hides it, so no one-device rehearsal could show it. The orchestrator had first told the carrier that a differing cargo config above the worktree was the cause; the carrier showed the file is tracked and byte-identical, and that claim and the ruling built on it were withdrawn (correction recorded on this plan's gap 5 in the flow store on Shem).

What followed: the carrier's declaration now passes `RUSTUP_HOME` and `CARGO_HOME` (runbook, `98fa66214b`); a carried stage decline names each differing field with both values (the watcher batch on dev); the code fix that spawns the evaluator under the pinned toolchain is commit `95441cdb52`, not landed, because a change to `gate-source-state.mjs` re-keys gates and goes in one batch with the other runner changes; and a pre-launch check that keys the candidate as the gate child will, so a mismatch declines in seconds, is with the carrier's lane. Its first version (`8887964966`) was reviewed MUST NOT LAND YET with three findings: the second read does not reproduce the gate's keying (it skips the cargo environment merge that names the toolchain, and runs from a temporary directory); a decline is ledgered so the same proposal cannot be retried; the tests depend on the host's toolchains (`receipts/carry-prelaunch-key-review.md`).

### The watch verb stays the supervised process

The candidate of attempt 2 is the fix for defect 2 above (`900a4baeec`): the verb runs the watcher as its child with inherited streams, passes the watcher's exit through unchanged when no stop arrived (0, 1, 4 and 128 + n), forwards catchable terminate-default signals one pending flag per signal and never to a reaped pid, and ends by the first unanswered stop, so a stop is never turned into a normal exit. Four review rounds ran (`receipts/c3-watch-supervised-review.md`, `-recheck.md`, `-recheck2.md`, `-recheck3.md`). The orchestrator overruled two findings of the last round and owns that residual: a TERM that lands on a watcher which had already exited 143 still ends the verb with 143, and two different stops inside one handler entry may be ordered by entry. Follow-up, unassigned: the forwarding code is 443 lines with 12 unsafe blocks; replace it with a blocked-set synchronous loop. Still owed on the carrier: declare the watcher again with the ready line and see the supervisor hold it, which is what C3's checkbox asks for.

### Carry attempt 2: the two-device proof

Shem handed over `900a4baeec` (dev `6026299ac6` plus the one commit above) on `refs/heads/self/carry-trial-7` at 18:14:55Z; the hook posted six misses (`logs/handover-trial7-attempt2.log`). No session on the carrier was cued for the gate: the watcher, under the supervisor, showed the proposal, and the carrier's session acknowledged it at 18:15:54Z.

| | device | reading |
|---|---|---|
| carried `eprfs` gate | ethosengine, under the grant | start 18:16:54Z, exit 0 at 18:35:52Z, verdict 1,123 s (the session reports about 1,138 s wall), key `2ad2ecd93cc0…` matched, published 18:35:56Z, attestation `bafyreie7sximok75…` |
| folded verdict | Shem | `epr peer verdicts --project eprfs --closure 2ad2ecd9…` lists it: success, 1,123 s, observed 18:35:55Z |
| landing with reuse | Shem | start 19:39:34Z, ALL CLEAR in 1,129 s, settle 20:02:36Z; `eprfs` PASSED in 49 s |
| for comparison | Shem | its own last `eprfs` run, the same day: 1,284 s |

The line in Shem's landing log, verbatim: `[gate] eprfs reused: green in 1123 s on the sibling at 900a4baee (signer sibling did:key:z6MkpZRh…VMZB, independence: sibling)`.

That is the parent station's proof as this plan words it: a real second-device `eprfs` miss carried green with start and end checks, by a supervised watcher under a steward grant, and a dev landing that reused the verdict. The other seven gates of that landing ran on Shem.

### What the proof did not show: admission

The lander did not admit the verdict as carried. It reused it under the ordinary sibling rule, as on 2026-12-04.

- During the push the print-only admission ask read `refuse admission-unreadable (timeout after 1 s)`. Asked by hand afterwards, `epr flow carry admit-verdict` on Shem took 1.06 to 1.13 s to reach its earliest refusal, which is over the shadow budget of 1 s per ask.
- That by-hand answer is `admit: false, reason: no-grant`: Shem holds no Commitment for the grant and no Cite for it folded from the carrier.
- On the carrier, `admit-verdict --own` answers `exec-root-unverified` (its note 7784), which is the raw answer the lander's X2b check upgrades; so the grant record and the carrier record exist in whichever store that call read.
- A read-only read on Shem (an Opus agent; no carrier-side read): Shem's flow store holds no `dev-landing:grant` and no `dev-landing:carried` record from any device, while 45 `dev-landing:carry` claims, 195 misses and the verdict from the carrier did fold, with no drops, and both missing kinds are on the crossing list. The grant Cite is written with the Commitment by `epr covenant record --kind grantsCarry`; the carrier record by `epr flow carry record`. Lead, not verified on the carrier: they were written to a store its peer process does not serve (`served_store_guard` lets any root through when the head table records no served store). The carrier's session then reported, at about 20:15Z: its main checkout's flow store holds records of both kinds, its code root's store holds none, its peer status names no served store, and its log has no failed carrier-record write. That fits the lead and is its report, not a reading from Shem.
- Admission has answered `exec-root` only in tests that place hand-built folded Cites in the store, and in the one-device replay above. No test sends a real Cite through the peer channel.

Correction, 2026-12-05 after 20:15Z: the cause is found and the lead above was wrong; the next section, under “Admission, corrected”, names it.

Under `GATE_CARRY_ADMIT=on` this landing would have run `eprfs` itself. The default stays `shadow`, and enforcement is the steward's ruling; this gap is one more thing that ruling waits on.

The missing station, in mintable shape:

- chain: this plan, F4-ask-unattended.
- between: “the carrier records the grant and the carried run” and “the requester admits the carried verdict”.
- missing node: the grant Cite (`dev-landing:grant`) and the carrier record (`dev-landing:carried`) are served by the carrier and folded on the requester. Probe: after a real carry, on the requester, `epr flow carry admit-verdict --project P --closure K --commit C --device <carrier> --json` answers `exec-root-unverified` or better, and the gate's admit line reads `admit … exec-root` within its budget.
- current state: red. Both records absent on Shem after a real carry; cause open; owner the carrier's lane, asked 20:13Z. A second item beside it: the shadow ask's 1 s budget is below what the earliest answer costs on Shem.

### The ThinkPad's lane

The ThinkPad (non-root, uid 1000, Python 3.14, uutils coreutils) delivered F2 and the style-checker shadow, and ran this plan's gates as a non-root device. As its session reports: the full Node tree green in 168.7 s, the named `orchestrator` gate in 153 s, the watcher suite on Python 3.14 after fixture fixes, and one real hook defect, a lease deadline that fails under uutils `timeout`. The orchestrator's rulings to it: test-only fixes are split from the hook commit; the hook commit joins the runner batch after its own review; submodule objects are not discovered through sibling worktrees (one source, the device's common module store); and the host's AppArmor limit on unprivileged user namespaces is not to be changed or worked around on the orchestrator's word, so `agentic-shift` not passing there is a true reading with no skip. The carry path itself needs no user namespace. Its first-time walk of the enrolment runbook stopped correctly before enrolment, with three findings routed to the runbook's owner on ethosengine: `epr bin follow --help` prints only generic usage and its parser refuses `--health-repo` (whether its head `epr` predates F1 was not checked); the provisioning of a common store with no checkout belongs before the code root is built; and the runbook does not say what a first-timer does when the served checkout differs from dev on the policy file.

The style-checker successor runs in shadow beside the authoritative checker (the ruling is on this plan's gap 5 in the flow store on Shem; five commits, `refs/heads/self/cd-rust-style-once` at `a8f092749b`). Parity on Shem as root, on the runner batch head `b179fefc9d`: node tests 213 of 213, hook tests 18, `--verify-shadow` 16 of 16 in 24 s, and the paired comparison on two scopes `parity=match` in 64 s, both warm (`logs/runner-batch1-shadow-build.log`). Cold, the shadow's build at one cargo job did not fit its 119 s bound: it timed out twice (`logs/runner-batch1-prechecks.log`), the authoritative checker was unaffected, and it finished only because the pool target persists. On a fresh Jenkins agent it may never produce a reading; the Jenkins run the ruling asks for is not done.

### Not landed, and what waits

The runner batch is assembled and not landed: branch `runner/batch-1` on dev `900a4baeec`, holding the toolchain fix (as `689b08a8a7`) and the five style-checker commits; all 78 inventory pins match their files; it selects ten gates including a full `eprfs` run. The ThinkPad's hook commit joins it after review, so that gates re-key once.

Also not landed: the pre-launch key check (in rework), the DNA cache fix (`a0e208490a`), and the ThinkPad's test-only fixture fixes.

Not included here because it was not re-read for this batch: the pull-request dispatch finding named in the orchestrator's working list.

Waiting on the steward, surfaced and not acted on:

- a new word for a second `[edge:roll]` push (or an operator-triggered `elohim-holochain` build on the fix branch), so the DNA cache fix lands and the roll of `3897ee1376` can reach the fleet;
- whether `GATE_CARRY_ADMIT` moves from `shadow`, and with it reliance on carried verdicts and acceptance of X1, X2 and X2b;
- a carry grant for the ThinkPad, if he wants a second carrier, spoken at its terminal;
- whether to relax the AppArmor user-namespace restriction on the ThinkPad;
- the brit recorder-drain item, the routing of the EPR receipt-reader bundle, and the question on backlog row 204.

## Admission found, the runner batch and four integration reds, 2026-12-05 (20:15Z to 22:30Z)

The same conventions hold as in the section above: receipts and logs are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report. No checklist box moves in the subsections written before 22:30Z; the station review at the end of this section moves two.

### Admission, corrected

The cause the section above left open is found, and the lead it named (the served-store guard) was wrong. The carrier's peer daemon was running a stale copy of the peer policy (rules `c9bebac0`) that did not list the `dev-landing:grant` and `dev-landing:carried` record kinds. Neither the grant Cite nor the carrier record crossed to Shem, so Shem's `epr flow carry admit-verdict` answered `no-grant`. The steward approved a restart of the daemon at the carrier's terminal (the carrier's report: same arguments, the daemon's policy copy refreshed from the checkout, rules `321674cd` loaded). After it Shem's flow store held 8 grant and 10 carried records.

Asked by hand on Shem after that restart (the carrier's note puts the restart at about 20:27Z; the orchestrator's own record of the asks reads 20:26Z, so the two clocks are within a minute and the order is restart, then asks):

| ask | answer | time |
|---|---|---|
| native `epr flow carry admit-verdict` | `exec-root-unverified`: every grant check passed; execution root `6026299ac6` | 945 ms |
| `grantAdmission` in `genesis/orchestrator/gate-grant.mjs`, run from a checkout whose bootstrap inventory equals the execution root's | `admit: true, reason: exec-root` (“committed machinery matches the execution root”) | 7,783 ms |

Not yet shown: a real push printing that admit line. The shadow's budget was 1 s per ask and 2 s in total, below both readings; `459460581b` in the batch below gives the first sibling ask its own 12 s. `GATE_CARRY_ADMIT` stays `shadow`, and moving it is the steward's ruling. The missing station of the section above is therefore half met: both records now cross and the lander's check admits by hand; the gate's admit line within its budget on a real push is still owed. The batch's own landing could not show it, because no sibling's verdict stood in for any of its gates.

### The runner batch

Branch `runner/batch-2`, twelve commits on dev `c0d0b51b81`, head `518e533250`.

| commit | from | what |
|---|---|---|
| `4116665c34` | Shem | the native closure evaluator runs under the gate's pinned toolchain |
| `130efbfeda` | ThinkPad | the style checker's scoped comparison parity and baseline evidence are pinned |
| `771315f9a8` | ThinkPad | the successor checker prepares comparisons once and runs in shadow; v1 stays authoritative |
| `23cab0618d` | ThinkPad | tests for debt moved across the excluded boundary and for strict binding parity |
| `8472880ad4` | ThinkPad | the shadow gets its own workspace and a time bound; a timeout keeps the v1 verdict |
| `e1c4ac56c8` | ThinkPad | Jenkins gets a shadow switch; an obsolete method object is retired |
| `459460581b` | Shem | the admission shadow gives the first sibling ask in a gate process 12 s, outside the own 2 s total |
| `e1face438b` | ethosengine | the watcher's start check computes the key under the environment the carried gate will run with; the key read is bounded at 180 s and a differing key declines with reason `key` |
| `9506021c47` | Shem | integration fix (a) below |
| `624bed8486` | Shem | integration fix (b) |
| `04f6e2a2f4` | Shem | integration fix (c) |
| `518e533250` | Shem | integration fix (d) |

`e1face438b` was accepted at its third revision. Codex refused the first two (`receipts/carry-prelaunch-key-review.md`, `-recheck.md`); the second refusal was that the attended key read left `EPR_BIN` unset while the launch set it, so the two calls could use different evaluators.

### Four integration reds no single lane could see

Each lane's own gates were green. Each red came from two lanes meeting on one head.

a. **`agentic-tools`, the pre-check on `e1face438b` (red at 20:51:10Z).** Ethosengine's new test asserted that a watcher without `RUSTUP_HOME` computes a different key. Shem's toolchain fix in the same batch makes the two keys equal. The test now asserts what holds on every device: under one environment the watcher names the key the gate computes, or declines before launch (`9506021c47`).

b. **`orchestrator`, the first landing attempt (head `9506021c47`, started 20:55:32Z, refused 21:04:14Z, nothing pushed).** `prepush-read-shadow.test.mjs` matched the hook's gate-runner call line exactly; the shadow commits put `RUST_STYLE_SHADOW_V2=0` in that line (`624bed8486`, `logs/dev-landing-runner-batch.log`). The miss was the integrator's: selected orchestrator test files had been run on the head, not the whole gate.

c. **`orchestrator-tree` lint, the pre-check on `624bed8486` (from 21:05:26Z).** The ThinkPad's `[skip rust-style shadow]` check took the orchestrator Jenkinsfile's plan `script {}` block to 11,152 bytes against its 11,000-byte hard limit, the class that kills the job at compile before any stage runs. The check moved into `rust-style-ci.sh` with a `--print-shadow` test, and the block is back to 10,883 bytes (`04f6e2a2f4`).

d. **`orchestrator-tree` tests, the pre-check on `04f6e2a2f4` (from 21:12:47Z).** The shadow crate sits under `genesis/orchestrator/rust-style/`, which `cargo-bridge` and `jenkins-bridge` read, so their pinned read-set digests in `gate-input-audit.test.mjs` moved by exactly three files (`518e533250`). Consequence: a change to the shadow crate re-keys both bridge gates.

On `518e533250`, `orchestrator` and `orchestrator-tree` passed from 21:27:37Z and 21:37:07Z, and `cargo-bridge` and `jenkins-bridge` from 21:47:18Z and 21:48:38Z (`logs/runner-batch2-prechecks4.*`, `prechecks5.*`).

The rule for hand-overs, sent to both peers: run the whole suite of every selected gate on the hand-over head, at least `just gate orchestrator` and `just gate orchestrator-tree`. The integrator prints the full selection and, before pushing, runs each selected gate not yet seen green on the assembled head.

The style shadow's cold build exceeded its 119 s bound twice on Shem (`logs/runner-batch1-prechecks.log`; the printed line reads `timed out after 120s`). It failed safe and v1 stayed authoritative. Whether a cold build fits on a CI runner is unmeasured.

### The landing of the runner batch

Landed as one push from Shem (`logs/dev-landing-runner-batch2.log`): start 21:49:47Z, `PRE-PUSH GATE: ALL CLEAR (2206s)`, push exit 0 at 22:28:38Z, settle 22:28:43Z `landed dev=518e533250b9 tool=brit held=10s released=ok`. Eleven gates were selected.

| gate | result | note |
|---|---|---|
| `eprfs` | passed in 1,345 s | own run; no attestation existed for this closure |
| `agentic-tools` | passed in 568 s | own run; not enabled for reuse |
| `eprfs-live-corpus` | passed in 119 s | own run |
| `cargo-bridge`, `rust-style`, `address-profile-lint`, `cargo-coverage` | 39 s, 39 s, 24 s, 6 s | own runs; not enabled for reuse |
| `orchestrator`, `orchestrator-tree`, `jenkins-bridge`, `rust-style-checker` | 11 s, 10 s, 29 s, 10 s | reused from the hand runs on the same head, each with `admit (shadow, own): admit own-device` in about 0.8 s |

So the pre-checks the integrator ran by hand were not paid twice for the four gates enabled for reuse. Nothing was carried: the hook printed `[carry] shadow: nothing carried: eprfs: second-seat: builds with 6 jobs, not 1 (operator)`, and no hand-over preceded this push, so `eprfs` ran its full time on Shem. Two readings from the log for later rows: `eprfs narrow (shadow)` chose the full workspace because `genesis/orchestrator/rust-style/DISTRIBUTION.md` counts as a shared compile input, and the `eprfs` read-shadow and grade were skipped when their 15,000 ms budget ran out.

### The peers' lanes

**ThinkPad** (uid 1000, not root), as its session reports. The first full `just gate eprfs` exited 1 in 1,821.78 s with five reds in three test targets, all test defects and no product defect: launcher fixtures assumed multicall coreutils names; a `PATH` scrub hid an nvm-installed node in the device-arrival tests; a flow-note fixture built its expected time with a -06:00 offset where the product emits Z. The fixture-only fixes are `9a242cb7f`: the three affected targets 44 of 44, then the whole gate green in 1,391.47 s. Not landed. Its next lane, set at 22:20Z, is the Jenkins runners as carriers (a live red in the reader of the archived build graph, key equality between a runner and a device, and a design note); it does not mint or use a grant or a credential. Its served checkout is stale and stays so until the steward decides; it holds no grant.

**Ethosengine**, carrier follow-ups in Rust on `self/carrier-rust-followups`. The `exec-root-unverified` text now names the execution root. `epr peer serve` and `status` count withheld `dev-landing` grant and carried records, as advice only. The carry record gains an optional `notPublished: no-stage|end-check|publish-failed`, and admission refuses such a record as `carrier-not-published`. Codex refused revision 1, because an end-check record written with candidate machinery was refused as `candidate-machinery` and blocked a later published run (`receipts/carrier-rust-followups-review.md`). It refused revision 2, because the unpublished label exempted candidate machinery before the same-run check, so a contradicting clean record could pass (`receipts/carrier-rust-followups-recheck.md`). Codex approved revision 3 (`0426f7d4a`, `receipts/carrier-rust-followups-recheck2.md`): an unpublished record that names the verdict, by carry claim when the verdict states one and otherwise by second, refuses as `carrier-not-published` before a clean record is accepted. One follow-up is recorded and not blocking: bind a verdict that states no carry claim. It is the next landing, rebased on `518e533250`.

### Station review: two boxes move

After the batch landed the orchestrator asked the read-only reviewer (Codex gpt-6-astra) which of the five open stations the evidence at dev `518e533250` supports (`receipts/station-evidence-review.md`), and then for a closure review of C1 under the accepted rulings (`receipts/c1-closure-under-rulings.md`). The reviewer ran no test and executed nothing; both readings are static, against the code and the logs named in this plan.

| station | reviewer | box | what is owed |
|---|---|---|---|
| C1 | approved under R13 to R21: each of the seven clauses has its code and its test, and the reason for R21 still holds (a refused start-up removal deletes nothing, and a later pass refuses an existing directory or registration before any gate is launched) | ticked | nothing in its text; the residue of a refused removal stays for a person to clear |
| C3 | not met | open | on the carrier: declare the watcher again with the ready line, see the supervisor hold it and restart it once, and see a pass answer a proposal after that. Asked of Ethosengine at 22:36Z |
| F1 | not met | open | an unattended recovery by a carrier whose `epr` predates F1's follow form; today that recovery is by hand |
| F2 | met: `cd657d8c66` and `6026299ac6` are on dev and the landing logs agree; the carrier-side observation is the carrier's report | ticked | nothing in its text |
| F3 | not met | open | the remaining long gates' inventories (three are complete), and a real push that prints the admit line for a carried verdict |

The ticks are the orchestrator's decision on those two verdicts, under the steward's delegation, and are not the steward's acceptance. The same review found one wrong statement in this plan, corrected in place under "F1 measured" above: a pre-landing gate reported as exit 0 ended in exit 1 after its tests passed, cause not established. It also notes that the paragraph on the limits of the unattended watcher describes the policy read as it was before F2; since F2 the watcher and berth read the gate policy from the enrolled code root.

### Not landed, and what waits

- the DNA cache fix (`fix/ci-sweettest-target-keyed-2`), which needs a second `[edge:roll]` word from the steward; the roll of `3897ee1376` has not reached the fleet;
- the `GATE_CARRY_ADMIT` default, the steward's ruling;
- a second carrier grant, for the ThinkPad, spoken at its terminal;
- replacing the watch verb's forwarding code with a blocked-set synchronous loop;
- the F1 bootstrap gap: a carrier whose `epr` predates F1's follow form cannot heal itself;
- the style shadow's cold build against its bound.

## The third join, the runner rungs and C3 held under the supervisor, 2026-12-05/06 (22:35Z to 01:02Z)

The same conventions hold as in the two sections above: receipts and logs are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report, with the note number. No checklist box moves in this section.

### The join

Head `aba8dd0cda` is dev `3e09f99938` plus 21 commits: the ThinkPad's eleven (its ref `self/thinkpad-carrier-verified` at `9c56291e84`, which sits directly on that dev and so keeps its hashes), one plan commit, one hold commit, and Ethosengine's eight (its ref `self/carrier-rust-on-dev` at `bf0dd8e639`, cherry-picked, so they carry new hashes). Every cherry-pick applied without conflict. The bootstrap inventory's 74 pinned programs and the five pinned read-set digests in `gate-input-audit.test.mjs` matched the joined bytes with no recompute. Both seconds preflights exit 0 at the joined head (`logs/handover-join3.log`, `logs/dev-landing-join3.log`, lines 2 and 3). The dev landing selects eleven gates: `address-profile-lint`, `rust-style`, `cargo-bridge`, `eprfs-live-corpus`, `orchestrator`, `jenkins-bridge`, `agentic-shift`, `agentic-tools`, `orchestrator-tree`, `memory-ceremony`, `eprfs`.

| commit | from | what |
|---|---|---|
| `ef63e7b688` | ThinkPad | launcher, forecast and timestamp fixtures portable to a non-root device |
| `3408d64191` | ThinkPad | pre-push: group deadlines enforced, selected tool order kept |
| `54720bf151` | ThinkPad | the attestation reader accepts the three undispatched producer outcomes |
| `68a80838a9` | ThinkPad | the sponsored-Jenkins carry spec and the device gate-key probes |
| `8fb9f1ae52` | ThinkPad | the edge Node mismatch and the absent runner keys recorded |
| `1efcc131c3` | ThinkPad | both gate keys measured again at the settled runner tip |
| `a84b113d62` | ThinkPad | tool and object-store fixtures isolated on non-root devices |
| `0c8da41b11` | ThinkPad | berth layout and carry process fixtures isolated |
| `72ea65301f` | ThinkPad | the containment limit described as a carrier decline |
| `ded26629da` | ThinkPad | the reviewed graph validator pinned in the gate bootstrap |
| `9c56291e84` | ThinkPad | two captured `eprfs` path lists classed as evidence mentions |
| `7846bfd6ea` | Shem | plan: C1 and F2 ticked on the reviewer's verdicts |
| `dc3f811f93` | Shem | hold: the launcher fixture waits for the next deliberate roll |
| `a1c38b09fb` | Ethosengine (`d4435f50c3`) | `exec-root-unverified` text says every grant check passed and names the execution root |
| `e2ed1f5713` | Ethosengine (`9d92107022`) | serve and status count withheld `dev-landing` grant and carried records |
| `87c7b1ea12` | Ethosengine (`e29fbf7cef`) | the carrier record says why a verdict was not published (`notPublished`) |
| `ba2833ae5c` | Ethosengine (`a09a6ad922`) | an unpublished record refuses only its own run |
| `42fe211e5a` | Ethosengine (`34b43729ed`) | a same-run unpublished record refuses before clean evidence is accepted |
| `472dc5c19e` | Ethosengine (`a53b1be0a2`) | a verdict that names no carry claim pairs with no carrier record |
| `ef416503a0` | Ethosengine (`150b31b955`) | runbook findings from the ThinkPad's first walk; the cure for a missing pin store named |
| `aba8dd0cda` | Ethosengine (`bf0dd8e639`) | the two bridges' read sets gain the pre-slot carrier record fixture |

Not kept as a log under `carry-1203`: the cherry-pick run itself and the inventory and digest comparison. They are the integrator's record of the join.

### The fleet-roll hold

The ThinkPad's head alone was refused by the fleet-roll preflight (exit 3). `ef63e7b688` changes `elohim/eprfs/device-runtime/tests/launcher.rs`, an Edge build input, and CI would select `cargo-build-storage`, `build-edge-image` and `deploy-manifests` for it (the message of `dc3f811f93`). No roll word is in force, so `dc3f811f93` restores that one file to its content on `3e09f99938`; the other two fixtures in `ef63e7b688` stay. The change is kept on the author's ref and lands with the next deliberate roll. Effects: selection went from fifteen gates to ten, then eleven with Ethosengine's commits; the launcher's two fixture tests stay red on a non-root device and green on a root one.

### Reviews

All four rounds below were read-only Codex reviews (gpt-6-astra) of committed objects. Each receipt says no write, cargo, test or gate ran, and that runtime behaviour is unverified.

| subject | receipt | verdict | what it found |
|---|---|---|---|
| ThinkPad `3e09f99938..9c56291e84` | `receipts/thinkpad-carrier-verified-review.md` | APPROVED, no blocking item | no new outcome reaches either attestation writer and an unknown one is refused by name; the hook change turns no red green; no fixture weakens a product assertion; the spec contributes zero independent witnesses and presents its missing adapters as missing; the four evidence files hold no credential, home path, name or email |
| Ethosengine rev 1 `ddd8095eb` | `receipts/carrier-rust-followups-review.md` | CHANGES REQUESTED | a real `end-check` record written with candidate machinery was refused as `candidate-machinery` before pairing, and blocked a later published run |
| Ethosengine rev 2 `71334b802` | `receipts/carrier-rust-followups-recheck.md` | CHANGES REQUESTED | the unpublished label exempted candidate machinery, and unpublished checks ran only when no clean record agreed, so a contradicting clean record could pass |
| Ethosengine rev 3 `0426f7d4a` | `receipts/carrier-rust-followups-recheck2.md` | APPROVED | a same-run unpublished record (by carry claim, else by second) refuses as `carrier-not-published` before clean evidence; follow-up: bind a verdict that names no claim |
| Ethosengine `a53b1be0a2`, `150b31b955`, `bf0dd8e639` | `receipts/carrier-rust-on-dev-delta-review.md` | APPROVED, no blocking item | ordinary reuse survives (`steward-device` for a sibling, `own-device` for `--own`); the landed proof verdict names `env:carry`, so its judgment is unchanged; `150b31b955` is diagnostic only; `bf0dd8e639` replaces two digests with assertions unchanged |

The delta review left two residuals: a test case with a matching-time clean record, which would isolate claim binding (the new unnamed regression also differs in timestamp); and saying in a test what an ordinary rerun gets when it shares device, project, closure and commit with a carried run, since such a rerun enters the carried path. Ethosengine reports both done on a local branch held for the next tip (its note 7809): the same-second case refuses on claim binding alone, and an ordinary own rerun beside a carried run of the same closure is judged under the carried grant and refused `carrier-record-mismatch`, not admitted as own. The orchestrator ruled at 00:12Z, under the steward's delegation and not as his acceptance, that it stays refused: admitting such a verdict as own would let a carried run drop its claim to escape the carrier checks. The cost is a lost reuse in a rare case. Owed: refusal text that names the cause, and a runbook line that under `GATE_CARRY_ADMIT=on-own` a carrier re-runs such a closure. Ethosengine reports both written and held with its next ref (its note 7811).

### Pre-checks on Shem, on the exact head

| check | from | to | result |
|---|---|---|---|
| `orchestrator` | 23:34:57Z | 23:46:28Z | green (`logs/join3-prechecks.orch.log`) |
| `orchestrator-tree` | 23:46:29Z | 23:55:33Z | green (`logs/join3-prechecks.tree.log`) |
| `held_tool_watch_test` | about 23:41:31Z | 23:48:20Z | 402 tests in 408.9 s, OK, one skip (`logs/join3-prechecks.htw.log`) |
| `berth_test` | about 23:48:20Z | 23:49:34Z | 379 tests in 74.1 s, OK (`logs/join3-prechecks.berth.log`) |
| `agentic-shift` | 23:34:57Z | 23:41:29Z | red: `lsp_flycheck_test`, 62 tests in 91.2 s, 2 errors (`logs/join3-prechecks.shift.log`) |
| `agentic-shift`, alone | 23:56:03Z | 00:01:29Z | green: the same file, 62 tests in 60.5 s, OK; no failed recipe line (`logs/join3-prechecks2.shift.log`) |

The red was one test, `test_timeout_stops_cargo_and_children_and_releases_for_both_modes`, in both of its subtests (`run_check` and `run_build_scripts`): the fake cargo never wrote its capture file (`FileNotFoundError: …/cargo.json`). The first run had the `orchestrator` gate beside it, whose log opens in the same second; the other test files in its own chain started after it had failed. It was red under load and green alone. The cause is attributed to load and not established. The join touches none of the flycheck files.

### Capabilities the gates met

- **ThinkPad.** It cannot run `agentic-shift`: host AppArmor restricts unprivileged user namespaces for its uid, as the section above recorded. Its session reports the other selected gates green at `9c56291e84` (`orchestrator`, `orchestrator-tree`, `rust-style`, `address-profile-lint`, its note 110; `eprfs` exit 0, note 111). Shem ran `agentic-shift` on the joined head, above. At 00:44Z the ThinkPad reported eleven more gate exits at its head, ten of them 0 and `agentic-tools` 1; that gate is green on Shem on the joined head (585 s in the landing below), and the failing test on the ThinkPad is not yet named.
- **Ethosengine.** `/usr/local/bin/just` there is 1.59.0; Shem's is 1.58.0. Under 1.59.0, five recipe-key and X1 tests are red on plain dev `3e09f99938`; with 1.58.0 first on `PATH` they pass. Ethosengine re-ran its gates under 1.58.0 (its note 7800): `eprfs` 0 and `agentic-tools` 0. One red remained on both its head and plain dev: berth `test_guest_uid_meeting_the_hosts_root_owned_lock` exits 3, not 4, on an enrolled carrier, because berth reads the device's enrolled carry root and the guest uid cannot read it (its note 7801). A tool version on a device is part of what a gate measures there and is not in the gate's key.

### The Jenkins runners: four rungs

The ThinkPad's lane, set at 22:20Z, mints no grant and uses no credential.

1. **The reader of the archived graph.** `genesis/orchestrator/scripts/brit-attest.mjs` now accepts the three producer outcomes the orchestrator writes for a pipeline that did not run (`SKIPPED-BY-UPSTREAM-FAILURE`, `SKIPPED-PRODUCER-NOT-STARTED`, `NOT_PROVISIONED`) and refuses an unknown one by name (`invalid results.<pipeline>.result: "<value>"`). None of the three reaches an attestation writer (`54720bf151`; the review above). This is what made orchestrator builds #2566 onward unreadable on the device: whenever an upstream pipeline fails, a doomed dependent is written with one of those outcomes, and the validator rejected the whole graph as `invalid results.elohim: result record required`. The error is not in any Jenkins console; it is raised by the device's consumer of `actual-build-graph.json` (`receipts/jenkins-runner-readings.md`). The ThinkPad reports #2566 to #2573 all replay through the planner (its note 106).
2. **Key readings.** The device's gate keys at `c0d0b51b81` are recorded (`specs/evidence/2026-12-05-jenkins-carrier/README.md`): `eprfs` `2ad2ecd93cc04227…`, `orchestrator` `f93c777b5601…`; at the settled tip `518e533250`, `eprfs` `25b8a06c3767…` and `orchestrator` `4067fc9f63c3…`. Both edge runners read `unmeasured` for both projects, because no runner job computes a gate key today. The `eprfs` key at `c0d0b51b81` begins `2ad2ecd93cc0`, the prefix of the key the carrier matched for the two-device proof at `900a4baeec` (the section above). The plan records only those twelve digits, so the full-key equality is not read from the plan. Edge readings so far differ in at least one keyed field: Node v24.23.0 in orchestrator #2573 against the device's v24.21.0.
3. **The spec** (`specs/2026-12-05-jenkins-sponsored-carry.md`, Draft). A runner is a sponsored service agent with its own signing key, under a steward-issued, expiring grant that names the sponsor, refs, gate projects, validity and compute limits. Two runners under one sponsor contribute zero independent witnesses, and a requester's decision reports `carrier: Jenkins; basis: under-grant; independence: none`. Two adapters are missing: the miss-feed export, and the signed return and import. Only a gate with verified execution-root coverage is eligible, today `eprfs`. The first trial is shadow-only on an exact closure, with admission activation reserved to the steward.
4. **Assigned, not done:** a shadow stage that archives each runner's key material as build artifacts, so each field can be compared byte for byte with the device's.

### C3 on the carrier

As Ethosengine reports (its note 7803): the watcher was declared again under the supervisor with its ready line (manifest `bafyreibcob5g…`), reached ready with no identity kill, received SIGTERM at 23:39:20Z, and was restarted ready in under 20 s. The last item asked for a proposal, so Shem handed `aba8dd0cda` over on `refs/heads/self/carry-trial-7`: start 00:01:55Z, `PUSH_EXIT=0` at 00:05:52Z, five misses posted (`address-profile-lint`, `cargo-bridge`, `eprfs-live-corpus`, `jenkins-bridge`, `eprfs`; `logs/handover-join3.log`). As Ethosengine reports (note 7808): the restarted watcher showed proposal #7804 for `eprfs`, its session acknowledged it at 00:07:23Z after checking the grant, and the watcher declined before launch with `governance: elohim/eprfs/epr-cli/src/peer.rs`, then stayed ready under the supervisor. The decline is the expected answer: the candidate changes a governance-class path.

Not shown: a launch and a carried verdict from the supervised watcher after a restart. The evidence directory (`genesis/local-dev/unattended-carry/c3-hold/`) is on the carrier and was not read from Shem.

### The dev landing of the join

| start | dev | what | exit | duration | per gate | settle |
|---|---|---|---|---|---|---|
| 2026-12-06T00:05:54Z | `aba8dd0cda` | the third join, 21 commits on `3e09f99938` | `PUSH_EXIT=0` at 01:01:35Z | ALL CLEAR 3,217 s | `address-profile-lint` 30 s, `rust-style` 39 s, `cargo-bridge` 134 s, `eprfs-live-corpus` 182 s, `orchestrator` 14 s, `jenkins-bridge` 124 s, `agentic-shift` 336 s, `agentic-tools` 585 s, `orchestrator-tree` 12 s, `memory-ceremony` 486 s, `eprfs` 1,272 s (own run) | 01:01:42Z, `landed … tool=brit held=11s released=ok` |

The hook printed `[carry] shadow: nothing carried: eprfs: second-seat: builds with 6 jobs, not 1 (operator)`, and each gate's carry line read `shadow: no admitted device carries this miss; waited 0s` (`logs/dev-landing-join3.log`). This push changes gate machinery, so no carried verdict could stand in for any of its gates, and it could not demonstrate a carried gate.

### What is not landed or not shown

- the launcher fixture change in `ef63e7b688`, which waits for the next deliberate roll;
- the DNA cache fix and a second `[edge:roll]`, which wait for the steward's word;
- a real push that prints the admit line for a carried verdict;
- key readings from either edge runner, and the shadow stage that would archive them;
- the spec's two missing adapters, the miss-feed export and the signed return and import;
- the `GATE_CARRY_ADMIT` default, still `shadow`, the steward's decision;
- a carry grant for the ThinkPad, which holds none;
- the two delta-review residuals, the just-version cure line and the watch-verb rewrite, which Ethosengine reports done on a local branch and which are not handed over;
- a launch and a carried verdict from the supervised watcher after a restart.

### The first supervised launch attempt: a yield filed as a decline, 2026-12-06 (01:19Z to 01:31Z)

After the join landed, Ethosengine split its next follow-ups in two because one of them changes gate machinery, which its watcher declines by rule: ref A (`self/carrier-rust-A`, `910e063b18`, three commits under `elohim/eprfs/epr-cli/src/flow/carry/` and its tests) and ref B (A plus two orchestrator commits). A read-only Codex review (`receipts/carrier-rust-AB-review.md`) said A may land and held B on one test.

Shem handed A over on `refs/heads/self/carry-trial-7` so the supervised watcher would be offered a candidate it can launch: `PUSH_EXIT=0` at 01:19:27Z, six misses posted, among them `eprfs` at closure `40e34e9c3562…` (`logs/handover-A.log`). What followed, from Shem's reading of its own miss and from the carrier's notes:

| time | where | what |
|---|---|---|
| 01:20:14Z | Ethosengine (its note) | the session checked and acknowledged the proposal; the watcher passed its execution-root start check |
| 01:20:33Z | Shem, `epr peer intents --misses --json` | the miss shows `carriedBy` Ethosengine, until 02:39:24Z |
| 01:21:17Z | Shem, same reading | `carriedBy` is empty again; `declined` is empty |
| 01:22Z | Ethosengine (its note) | the watcher yielded: that device's own interactive `eprfs` gate held it; the session stopped that gate |
| 01:29Z | Ethosengine (its note 7820) | the miss was not offered again: a yield goes through the decline path, which writes a declined claim and a local ledger row keyed by event, project, closure and grant, and that row excludes the miss for that grant from then on |

Two findings, both Ethosengine's to fix after ref B:

1. A transient yield is filed as a permanent decline. A watcher that steps aside for the device's own work should release its claim and leave the miss eligible on its next pass.
2. Neither the yield nor the decline is visible on the requester's miss. Shem saw a claim appear and vanish, with `declined` empty, and learned the cause only by note.

A third fact bounds the workaround. Shem handed the same head over on a new ref name, `self/carry-trial-8`, to make a new miss event. The grant does not cover it: its refs are exactly `self/carry-trial-7`, compared as a set, and only the steward can widen a grant. So the next offer is this commit: the same code as A with this note on top, handed over on `self/carry-trial-7`. The `eprfs` closure is unchanged by a plan note, and the miss event is new.

Not shown yet: a launch and a carried verdict from the supervised watcher.

## The first supervised carry lands on dev, and what four offers showed, 2026-12-06 (01:31Z onward)

The same conventions hold as in the sections above: logs and receipts are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report.

### A correction, and four offers of the same code

The subsection above ends by saying that a plan note committed on top of A and handed over on `self/carry-trial-7` would make a new `eprfs` miss event. It did not. Four offers of the same code were made before one reached the carrier's launch.

| offer | log | ref | what the hook did | why the carrier did or did not take it |
|---|---|---|---|---|
| A, 01:16:26Z to 01:19:27Z | `logs/handover-A.log` | `self/carry-trial-7`, old `aba8dd0cda`, head `910e063b18` | posted 6 misses on intent `bafyreig2q3p…`, among them `eprfs` | acknowledged, then a yield filed as a decline (the subsection above) |
| A2, 01:29:37Z to 01:33:20Z | `logs/handover-A2.log` | `self/carry-trial-8`, new, head `910e063b18` | posted 5 misses on the same intent | the grant does not cover the ref: its refs set is exactly `self/carry-trial-7` |
| A3, 01:34:01Z to 01:35:33Z | `logs/handover-A3.log` | `self/carry-trial-7`, old `910e063b18`, head `a930d891ab` | `posted 1 misses on intent bafyreibvcus: eprfs-live-corpus` | misses are posted only for the delta from the ref's old head, and a plan note selects `eprfs-live-corpus` alone; no `eprfs` miss |
| A4, 01:36:40Z to 01:40:13Z | `logs/handover-A4.log` | `self/carry-trial-7`, deleted and re-created (no old head), head `a930d891ab` | `misses not posted: … change I215d304abeab… already has live intent bafyreibvcus…; pass --supersedes bafyreibvcus… to replace it` | nothing was posted |

Each hand-over exited 0 and passed both seconds preflights. What followed was done by hand on Shem and is read from the flow records on Shem (`.eprfs/status/flows.jsonl`) and from the carrier's notes:

| time | where | what |
|---|---|---|
| between 01:40:13Z and 01:42:25Z | Shem | an `eprfs` miss (closure `40e34e9c3562…`) posted by hand on the live intent `bafyreibvcus…` |
| 01:42:25Z | Ethosengine (its note) | proposal #7823 acknowledged; start check passed |
| 01:42:31Z, 01:43:12Z | Shem, flow records | the carrier's claim on that miss folds, then its release |
| 01:43:27Z | Shem (its note to Ethosengine) | `carriedBy` cleared and `declined` empty again |
| about 01:44Z | Ethosengine (its note) | the watcher yielded again: a `just gate` the session had killed left a gate-live run-open with no run-close, and the watcher counts an open interactive run as a holder for 6 h. The session closed that run as interrupted at 01:44:20Z |
| 01:46:55Z | Shem, flow records | a superseding intent `bafyreigj55qrrir6ht3dqzhmmhazsjhv5k3nr3n3ebmwaj3yzahtqhrbtq` (it names `supersedes:bafyreibvcus…` and carries both closures), and the `eprfs` miss posted on it |
| 01:47:48Z | Ethosengine (its note; C3 evidence file 15) | proposal #7829 acknowledged; start check passed with `E=dd16f2e33e` |
| 01:47:53Z | Shem, flow records | the carrier's claim folds |
| about 01:47:58Z | Ethosengine (its note; C3 evidence file 15) | `just gate eprfs` starts as pid 1143491, a child of the watcher pass 4041287 under the device supervisor |
| 02:08:04Z | Shem, `epr peer verdicts` | the verdict folds: green, 1,141 s, closure `40e34e9c3562…`; the carried record folds at 02:08:06Z |

### The carried landing

Shem pushed `a930d891ab` (A's three commits and the plan note, on dev `dd16f2e33e`) with reuse (`logs/dev-landing-A-carried.log`): start 02:12:47Z, both preflights exit 0, the hook's landing intent matched the change. Eight gates were selected.

| gate | result | note |
|---|---|---|
| `address-profile-lint`, `rust-style`, `cargo-bridge` | 29 s, 49 s, 133 s | own runs; not enabled for reuse |
| `eprfs-live-corpus` | 178 s | own run; no attestation for this closure |
| `orchestrator`, `jenkins-bridge`, `orchestrator-tree` | 12 s, 30 s, 12 s | reused from Shem's own runs at the same head, each `admit (shadow, own): admit own-device` in about 0.8 s |
| `eprfs` | 55 s | reused from the carried verdict, below |

Lines 789 to 795 of the log:

```
[gate] eprfs carry: shadow: no admitted device carries this miss; waited 0s
[gate] eprfs admit (shadow): admit exec-root (committed machinery matches the execution root) [7983 ms]
[gate] eprfs reused: green in 1141 s on the sibling at a930d891a (signer sibling did:key:z6MkpZRh…VMZB, independence: sibling)
eprfs: PASSED (55s)
```

`PRE-PUSH GATE: ALL CLEAR (502s)` at line 798, `PUSH_EXIT=0` at 02:25:00Z (line 893), settle 02:25:06Z `landed dev=a930d891abbf tool=brit held=10s released=ok`. Shem's own last `eprfs` run, in the third join, took 1,272 s.

The carry line before the admit line is not a contradiction. The two lines answer different questions (`receipts/station-c3-f3-review.md`, last paragraph): the carry line looks for a live claim on this intent (`carry.rs:1203`, printed by `gate-runner.mjs:2055`), while the admit line judges a verdict that already exists (`gate-grant.mjs:184`, printed at line 203). The carried run had ended and its verdict had folded before the push began, so no device was carrying the miss at that moment. The reviewer left the reason this intent had no matching live claim as unverified.

### Findings from the four offers

| # | finding | how it showed | owner | state |
|---|---|---|---|---|
| 1 | a transient yield is filed as a permanent decline | the first offer: the miss was not offered again after the 01:22Z yield (the subsection above) | Ethosengine | fixed by Ethosengine as `4435db8b5d` on `origin/self/carry-findings-2` (a yield before launch releases the claim and the miss is offered again); picked onto the fifth join, under review, not landed |
| 2 | a decline is invisible on the requester's miss | Shem read `declined` empty, with `carriedBy` cleared, at 01:21:17Z and at 01:43:27Z | Ethosengine | cause found by Ethosengine and confirmed in `carry.rs` `own_declines`: the miss reader lists only the reading device's own declines (C1 cut, N4). Ruled by the orchestrator at 02:49Z (below); built as `79de7dc092` on the same ref, under review, not landed |
| 3 | a hand-over to an existing ref posts misses only for the delta from the ref's old head | A3 posted `eprfs-live-corpus` alone | Ethosengine, in `genesis/orchestrator/handover-record.mjs` (Shem's note) | fixed by Ethosengine as `ff312f545c` on the same ref (the hand-over selects against dev); under review, not landed |
| 4 | a re-created ref cannot post misses for a change that already has a live intent, unless it supersedes | A4: `misses not posted … pass --supersedes` | Ethosengine, same file | fixed in the same commit (a raise refused for a live intent is retried with `--supersedes` naming the incumbent); under review, not landed |
| 5 | a killed `just gate` leaves a run-open that holds the device for 6 h | the second yield, 01:43Z | Ethosengine | fixed in `4435db8b5d` (a run records its owner's pid and start; the watcher skips a run whose owner is gone); under review, not landed |

| 6 | a tree test reads the device's installed `epr`, which its gate does not key | the fourth join's second push, below: `orchestrator-tree` red on Shem and green on Ethosengine for the same commit | Ethosengine | open |

The ruling on finding 2, by the orchestrator under the steward's delegation, after reading `own_declines` and its N4 comment: a miss shows `siblingDeclines` (`device`, `grant`, `reason`, `at`) beside `declined`, listing only declines from devices the reader admits. It is a reading for the requester, who otherwise cannot tell a refused miss from an unseen one. N4 stays for decisions: no carry decision, claim, hold or wait reads the field, and the watcher ignores it. After the fix for finding 1 a yield is a release and not a decline, so it is not listed.

One more fact is not a defect: grant G names one ref, `self/carry-trial-7`, compared as a set, so A2 could not reach the carrier. Only the steward can widen it.

### Station verdicts

The orchestrator asked a read-only Codex reviewer for the three open stations at `a930d891ab` (`receipts/station-c3-f3-review.md`). It answered C3 met on testimony, F3 not met (its narrower "Met means" sentence met), and F1 not met. For C3, the smallest addition it named was to read the carrier's own declaration, restart and receipt files. Ethosengine then committed them as tracked files on `origin/self/carry-findings` at `d95cda703`, under `genesis/docs/superpowers/sprints/2026-12-03-unattended-carry/evidence/c3-hold/`: a README and sixteen files, with tool and home paths replaced. Shem read them at 02:39Z (its note to Ethosengine, 02:39:27Z): the ready line under grant G (file 5); after the SIGTERM, `carry-watch: ready pid 2263021 deaths-in-window 0` (file 7); the acknowledgement of #7823, its yield, and the acknowledgement and start check of #7829 (file 14, which holds the yield on #7823; the README counts two yields, and the first, at 01:22Z, is in the carrier's notes and not in that file); and `1143491 4041287 … just gate eprfs` with the watcher pass as parent (file 15).

| station | reviewer, and what followed | box | what is owed |
|---|---|---|---|
| C1 | approved under R13 to R21 (the section above) | ticked | nothing in its text |
| C3 | met on testimony; the testimony is now tracked at `d95cda703` and was read from Shem | ticked | nothing in its text; the evidence directory reaches dev with the fifth join |
| F1 | not met | open | one recorded unattended recovery by a carrier whose `epr` predates F1's follow form; assigned to Ethosengine after the findings |
| F2 | met (the section above) | ticked | nothing in its text |
| F3 | its "Met means" sentence is met by `a930d891ab`: a real second-device `eprfs` miss carried green with start and end checks, admitted `exec-root` and reused on the lander | ticked | nothing in its text; the remaining inventories move to F3b |
| F3b | new | open | execution-root inventories for the remaining long gates; three are complete (the table above) |

The ticks are the orchestrator's decision at 02:50Z, under the steward's delegation, and are not the steward's acceptance.

### Reviews this round

All three were read-only Codex reviews of committed objects; each receipt says no write, cargo, test or gate ran.

| subject | receipt | verdict | what it found |
|---|---|---|---|
| A `910e063b18` and B (A plus two orchestrator commits) | `receipts/carrier-rust-AB-review.md` | A may land; B must not land yet | B: in `gate-x2b-lander.test.mjs` the unclaimed twin already causes `carrier-record-mismatch`, so the wrong-claim assertion after it would pass even if wrong claims were accepted. A: the inherited signal mask is restored before the gate starts, the loop reaps its child, the unsafe blocks' preconditions hold; residual: delivery order of pending standard signals is unspecified |
| B2 `13a7f1029c` against `a930d891ab` | `receipts/carrier-rust-B2-review.md` | APPROVED | the wrong-claim case now has its own fixture in `flow_carry_admit.rs` and must refuse with `carrier record is on the verdict's carry claim`; F3's assertions kept; the `gate-recipe-key.mjs` change is a diagnostic only |
| CD-read-selects `a62eb76c7d` | `receipts/cd-read-selects-review.md` | APPROVED, may land with the default off | below |

A is on dev in `a930d891ab`. With it the watch verb forwards stops from one blocked-set loop, which an earlier section listed as not landed.

### CD-read-selects, from the ThinkPad

Commit `a62eb76c7d` on `self/cd-read-selects` (picked onto the join as `2f68edb1b6`, same Change-Id) adds `GATE_READ_SELECT=off|shadow|add`, default `off`. `add` may only add a gate, and only one whose recipe runs a test that declares a read of a changed path. The replay over 30 dev landings (`genesis/docs/superpowers/sprints/2026-12-05-cd-read-selects/report.md` as that commit holds it): the ordinary selection, omitted mode, `off` and `shadow` agreed on all 30 and on the separate `policies.yaml` incident; the old shadow proposed 12 additions, of which four run a reader of the changed path; `add` selected three, all three true. The fourth true candidate, on landing 20, is an `eprfs` test whose call chain crosses files and stays outside this selector. At the ThinkPad's per-project p90 the old proposals would cost 5,606 extra gate-seconds and `add` 2,952. The selector's median single run took 1.044 s omitted, 1.038 s `off`, 1.453 s `shadow` and 1.443 s `add`. On the `policies.yaml` incident (`b8f60c283b..cecab9d08a`) `add` selected `eprfs` alone.

Not covered, by the report: submodule internals, undeclared reads, arbitrary shell, cross-file Rust calls and unsupported feature or target expressions. The review adds that `--target` bypasses read selection, that some witnesses are missing and a few false (unreachable calls can count; module-qualified filters are compared only against function names), and that nothing bounds the worst case (1,357 s was the largest addition sampled). The default stays `off`. Moving it to `add` is a ruling not yet made; the review lists what must come first: the steward's approval, executed regressions for the exception fallback, cost ordering and attested gates together, coverage limits stated and accepted, corrected filter semantics, and measured costs of broad reads. Any mode that removes gates is the steward's, as for `GATE_RECIPE_SELECT=on`.

### The fourth join

Head `c2b56258eb` on dev `a930d891ab`:

| commit | from | what |
|---|---|---|
| `2f68edb1b6` | ThinkPad (`a62eb76c7d`) | select additions backed by a declared read in an executed test, default off |
| `90c65b84ed` | Ethosengine (`215964b6c1`) | name a `just` on `PATH` other than the pinned 1.58.0, with its cure |
| `b0dfd3bcfe` | Ethosengine (`69739ecbf4`) | F3's unclaimed same-second verdict is refused beside the carrier record |
| `db9fe7dcab` | Ethosengine (`13a7f1029c`) | the wrong-claim and unclaimed twin verdicts pinned apart (B2) |
| `c2b56258eb` | Shem | a 5xx from the Jenkins validator skips the file and does not fail it |

Three pushes were needed, and neither red was in the change.

| push | head | start | gates | result |
|---|---|---|---|---|
| 1, `logs/dev-landing-join4.log` | `db9fe7dcab` | 02:33:47Z | `address-profile-lint` 28 s, `rust-style` 50 s, `cargo-bridge` 63 s, `eprfs-live-corpus` 106 s, `orchestrator` 215 s, `jenkins-bridge` 49 s, **`orchestrator-tree` FAILED 18 s**, `agentic-tools` 574 s, `eprfs` 1,353 s (own run) | `PRE-PUSH GATE: FAILED (2460s)`, `PUSH_EXIT=1` 03:16:06Z |
| 2, `logs/dev-landing-join4b.log` | `c2b56258eb` | 03:16:57Z | `address-profile-lint` 26 s, `rust-style` 38 s, `cargo-bridge` 64 s, `eprfs-live-corpus` 42 s, `orchestrator` 211 s, `jenkins-bridge` 41 s, **`orchestrator-tree` FAILED 272 s**, `agentic-tools` 554 s, `eprfs` 49 s (reused from push 1) | `PRE-PUSH GATE: FAILED (1302s)`, `PUSH_EXIT=1` 03:39:53Z |
| 3, `logs/dev-landing-join4c.log` | `c2b56258eb` | 03:40:15Z | `address-profile-lint` 23 s, `rust-style` 40 s, `cargo-bridge` 60 s, `eprfs-live-corpus` 46 s, `orchestrator` 11 s, `jenkins-bridge` 34 s, `orchestrator-tree` 321 s, `agentic-tools` 535 s, `eprfs` 57 s (reused from push 1) | `PRE-PUSH GATE: ALL CLEAR (1130s)`, `PUSH_EXIT=0` 04:02:25Z, settle 04:02:30Z `landed dev=c2b56258ebee tool=brit held=9s released=ok` |

The first red. The lint's method-size check passed all ten Jenkinsfiles. Then Jenkins's validator answered `503 Service Temporarily Unavailable`, an nginx page, for every file, and the lint read each as a rejection: `[jenkinsfile-lint] 10 failed, 0 ok, 0 skipped` (lines 3550 to 3636 of the first log). The join touches no Jenkinsfile. The lint already skipped a file when Jenkins was unreachable or curl failed, because CI validates the same files; a proxy's answer was not covered. `c2b56258eb` puts the HTTP status on its own last line and reports a 5xx as a skip that names the status; any other answer is judged on its body as before, so a rejection from the validator still fails. It was checked by hand against a local stand-in (503 skips and exits 0, a success body passes, a rejection body fails with exit 1) and against the real validator (ten files validated). It has no committed test.

The second red is finding 6. `gate-x2b-lander.test.mjs`, "F3 review (3, 4)", line 1051, asks the device's head `epr` to admit an unclaimed twin verdict and expects `carrier-record-mismatch`. Shem's head `epr` answered `exec-root-unverified`: it was built at `bbedd502b4` on 2026-12-04, before `472dc5c19e` (Ethosengine's `a53b1be0a8`, landed in the third join) made that refusal, because the head follows Shem's main checkout and that checkout is behind dev. On Ethosengine, whose `epr` follows dev, the same test passed 11 of 11 (its note). Before B2 the position was the reverse: the test as dev held it was red on a device whose `epr` held that commit. `orchestrator-tree` does not key the device's `epr`, so one closure had two verdicts on two devices.

Shem then followed its tools from a clean linked worktree at `origin/dev` `a930d891ab`, the runbook's first step (`logs/shem-follow-1206.log`): `epr bin --tool brit follow --repo <worktree>` answered unchanged, and the same for `epr` landed release `bafyreic4gkj54r…` at `a930d891ab` in 11 s (03:33:13Z to 03:33:24Z), from a build the first push's `eprfs` run had already put in the store. No main checkout moved. The six "F3 review" tests then passed in the landing worktree, and the third push was green. This is the second time Shem's `epr` was moved by hand (the first was 2026-12-04); F1 is the station that makes it unattended, and it stays open. The ThinkPad was told to check its own head before fetching this tip.

### What is owed next

- The fifth join: Ethosengine's four commits from `self/carry-findings-2` (the C3 evidence, findings 1 and 5, findings 3 and 4, the sibling-decline reading), after their review, with the audited pins for `held-tool-watch`, `gate-live.mjs` and `gate-runner.mjs` recomputed at the join. It changes gate governance paths, so it runs on Shem's gates.
- Ethosengine: finding 6; then F1's recorded unattended recovery.
- The ThinkPad: its follow-up ref before any ruling on the `GATE_READ_SELECT` default, then runner rung 4 (archive each runner's key material).
- F3b: the remaining long gates' execution-root inventories.
- A committed test for the lint's 5xx skip.
- Waiting on the steward, as the sections above list them: the second `[edge:roll]` word (the DNA cache fix, and the launcher fixture held for the next deliberate roll); whether `GATE_CARRY_ADMIT` leaves `shadow`; acceptance of the ticked stations; a carry grant for the ThinkPad; widening grant G beyond one ref.

## The fifth join, a carry with no hand act, and three rulings on finding 6, 2026-12-06 (04:15Z to 06:50Z)

The conventions of the section above hold: logs and receipts are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report.

### The fifth join

Head `dfc2027424` on dev `5c3536bd9a`: six commits picked from Ethosengine's `origin/self/carry-findings-3` (`2070aa11cc`), in the same order and with the same Change-Ids.

| commit | from | what |
|---|---|---|
| `e2cc302586` | Ethosengine (`17be9e69b8`) | the C3 hold evidence as tracked files under `sprints/2026-12-03-unattended-carry/evidence/c3-hold/`, with tool, home and scratch paths replaced |
| `391703b1a9` | Ethosengine (`39db483010`) | findings 1 and 5: a pre-launch yield writes no declined claim, the pass's cleanup releases the granted claim and the next pass offers the miss again; a gate-live run records its owner (pid and kernel start time) and the watcher skips an open run whose owner is gone |
| `433eca95dc` | Ethosengine (`6309a48322`) | findings 3 and 4: a hand-over selects its gates from its merge base with `origin/dev`, not from the ref's old head; a raise refused for a live intent is retried once with `--supersedes` naming exactly that incumbent, and any other refusal posts nothing |
| `c99a3c42ac` | Ethosengine (`8e310026c9`) | finding 2, as ruled: the open-miss reading gains `siblingDeclines`, listing only declines from devices the reader admits; no carry decision reads it |
| `25741375b2` | Ethosengine (`7934ffad08`) | re-pins the audited bytes of `held-tool-watch`, `gate-live.mjs` and `gate-runner.mjs` in the bootstrap inventory |
| `dfc2027424` | Ethosengine (`2070aa11cc`) | the review's P1: a run also records its owner's pid namespace and boot id, and the watcher calls the owner gone only when both equal its own; another namespace or boot, an owner that names neither, or a short stat holds |

Two read-only Codex reviews ran. The first (`receipts/carry-findings-review.md`) returned CHANGES REQUESTED on one P1: the watcher read a missing `/proc` entry, a short stat or other start ticks as the owner's death, while the run recorded no namespace identity, so a live gate in another pid namespace or behind a hidden `/proc` could lose its hold. Its P3s on the other findings stand as residuals: repeated offer, acknowledgement and yield cycles have no attempt cap and are bounded by the grant and the wait expiry; the hand-over reads the local `origin/dev` without fetching, so a stale one can over-select; the finding 4 retry parses the refusal's exact prose and fails closed when it changes. The recheck (`receipts/carry-findings-recheck.md`) returned APPROVED, MAY LAND, and confirmed 75 inventory pins with zero hash mismatches at `25741375b2` and at `dfc2027424`. It leaves one P3: under `hidepid` a missing `/proc` entry still reads as gone, and the smallest guard it named is `os.kill(pid, 0)` on that path. It names the cases with no test: a short stat, an unreadable reader identity, EACCES and other errors, an invalid pid or start, a zombie, and the `hidepid` case.

The join changes gate governance paths, so Shem ran every selected gate itself (`logs/dev-landing-join5.log`). The carry shadow printed `nothing carried: eprfs: second-seat: builds with 6 jobs, not 1 (operator)` (line 39).

| gate | result | note |
|---|---|---|
| `address-profile-lint`, `rust-style`, `cargo-bridge` | 31 s, 43 s, 113 s | own runs; not enabled for reuse |
| `eprfs-live-corpus`, `orchestrator`, `jenkins-bridge` | 175 s, 200 s, 94 s | own runs; no attestation for these closures |
| `orchestrator-tree`, `agentic-tools` | 411 s, 547 s | own runs |
| `eprfs` | 1,278 s | own run |

Start 04:22:12Z, both preflights exit 0, `PRE-PUSH GATE: ALL CLEAR (2895s)` at line 10014, `PUSH_EXIT=0` at 05:12:37Z, settle 05:12:42Z `landed dev=dfc202742460 tool=brit held=10s released=ok`. The C3 evidence directory is on dev from this head.

### Shem's `epr` follows the new tip

At 05:14:14Z Shem ran the runbook's follow from the clean worktree `docs-batch6`, at `dfc2027424` (`logs/shem-follow-1206b.log`). The `brit` follow answered `unchanged`, because the landed head is that checkout's HEAD (`BRIT_FOLLOW_EXIT=0` 05:14:15Z). The `epr` follow installed release `bafyreicnqees6zb4…`, whose source is the join's own pre-push gate run (`ingestedAt` 05:10:39Z, `treeClean: true`), landed at 05:14:27Z, `EPR_FOLLOW_EXIT=0`: 12 s after the `brit` follow ended. No main checkout moved. The record keeps one earlier refusal at 05:12:02Z, `unpublished`, because `origin/dev` still read `5c3536bd9a` before the push settled. This was again a hand step on the lander; F1 is the station that removes it on a carrier. Ethosengine reported its carrier ready under grant G at the same tip: code root at `dfc2027424`, `epr` head built at `dfc2027424`, and the watcher restarted under the supervisor at 05:14:06Z (its note).

### The second carried landing, and the first with no hand act

Candidate `9912757673` on dev `dfc2027424`: one test-only commit, `test(carry): a sibling's decline changes no carry decision`, adding `a_sibling_decline_changes_no_carry_decision` to `elohim/eprfs/epr-cli/src/flow/carry/tests.rs`. It pins the ruling on finding 2: adding an admitted sibling's decline to the fold leaves the carrier and lander decisions, `live_carries` and `carried_by` as they were, while `sibling_declines` lists it.

| time | where | what |
|---|---|---|
| 05:40:21Z to 05:43:30Z | Shem, `logs/handover-trial9.log` | hand-over on the existing ref `self/carry-trial-7`, old `a930d891ab`; both preflights exit 0; `posted 6 misses on intent bafyreig7nwh: address-profile-lint, cargo-bridge, jenkins-bridge, eprfs-live-corpus, orchestrator-tree, eprfs`; no supersede; `PUSH_EXIT=0` |
| 05:43:58Z | Shem, `logs/trial9-watch.log` | all six misses read `carriedBy=[] declined=[] sibling=[]` |
| by 05:45:08Z | Shem, same log | the `eprfs` miss shows `carriedBy` Ethosengine, until 06:57:16Z |
| 06:04:45Z | Shem, same log | the verdict folds: green, 1,120 s, commit `9912757673`, closure `7f3f639f0e2a…` |

Shem pushed `9912757673` to dev with reuse (`logs/dev-landing-trial9.log`): start 06:05:21Z, both preflights exit 0, the landing intent matched the pushed head. Eight gates were selected, the same eight the hand-over named. Seven ran on Shem: `address-profile-lint` 31 s, `rust-style` 45 s, `cargo-bridge` 58 s, `jenkins-bridge` 50 s, `eprfs-live-corpus` 115 s, `orchestrator` 214 s (not reused: `changed since attested commit and selects this gate`), `orchestrator-tree` 333 s. Grant G names one project, `eprfs`, so no other miss could be carried, and `rust-style` and `orchestrator` had no miss posted. Lines 4829 to 4838:

```
[gate] eprfs carry: shadow: no admitted device carries this miss; waited 0s
[gate] eprfs admit (shadow): admit exec-root (committed machinery matches the execution root) [8469 ms]
[gate] eprfs reused: green in 1120 s on the sibling at 991275767 (signer sibling did:key:z6MkpZRh…VMZB, independence: sibling)
eprfs: PASSED (55s)
  PRE-PUSH GATE: ALL CLEAR (906s)
```

`PUSH_EXIT=0` at 06:23:19Z, settle 06:23:27Z `landed dev=9912757673af tool=brit held=12s released=ok`. The carrier's own acknowledgement, start check and launch times for this miss are not in Shem's record: Shem read the claim and the verdict, and no berth note reports the steps between them.

| | first supervised carry (`a930d891ab`) | this carry (`9912757673`) |
|---|---|---|
| offers before a launch | four (A to A4) | one |
| hand acts | an `eprfs` miss posted by hand, a superseding intent posted by hand, and on the carrier a gate stopped and a run-open closed by its session | none recorded on Shem; the orchestrator's note records none on either device |
| end of the first hand-over to the folded verdict | 01:19:27Z to 02:08:04Z, 48 min 37 s | 05:43:30Z to 06:04:45Z, 21 min 15 s |
| carried `eprfs` | 1,141 s | 1,120 s |
| admit line on the lander | 7,983 ms | 8,469 ms |
| `eprfs` on the lander | 55 s | 55 s |
| other gates on the lander | four own runs, three reused from Shem's own runs at the same head | seven own runs; Shem held no verdict for this head |
| `ALL CLEAR` | 502 s | 906 s |

Of the six findings this trial exercised one, finding 3. The hand-over to an existing ref posted six misses, `eprfs` among them, and named the same eight gates as the dev landing, without `agentic-tools`, which the old-head range `a930d891ab..9912757673` selects through its `held-tool-watch` changes; so the selection was against dev. The `eprfs` miss alone does not tell the two rules apart, because that range also changes `eprfs`. Not exercised: a yield that is offered again (finding 1), a sibling decline visible on the requester's miss (finding 2), a hook-made superseding intent (finding 4; the raise was not refused), and a killed run releasing the device (finding 5). Finding 6 is below.

### Finding 6: three rulings and two holds

Finding 6 is that a tree test reads the device's installed `epr`, which `orchestrator-tree` does not key, so one closure was red on Shem and green on Ethosengine in the fourth join. Ethosengine offered (a) key `orchestrator-tree` on the device head `epr` CID, or (b) have the JS assert only a refusal and leave the reason code to the Rust test, and recommended (a) (its note #7842). The orchestrator ruled three times under the steward's delegation, each recorded as a flow note on gap #5.

| ruling | time | after | what it set | what it replaced |
|---|---|---|---|---|
| first | 04:28Z | Ethosengine's two options | (a), assertion kept: the F3 review tests check the pair that runs at a landing, the tree JS with the device `epr`; the device head `epr` CID joins the key of every gate whose tests read it, those gates found by the read-set audit and not hand-listed; an unreadable head keys a distinct value; a failing device-`epr` test prints the head commit and the cure; a Rust rule lands before the JS assertion, after heads follow. Batched with the `hidepid` guard in one ref, so the re-key is paid once | (b) |
| second | 05:20Z | Codex held `origin/self/carry-owner-p3` `30bc7a50f7` (`receipts/carry-owner-p3-review.md`) | a reader declares the read with a marker, in its test file or in the recipe that passes the device head to its tests, as `gate-reads` works; the audit keys a gate from markers; a rail test fails when a file resolves the real device head without the marker; a failed scan must not make non-readers such as `eprfs` head-dependent | readers found by the audit (an import regex) |
| third | 06:48Z | Codex held `origin/self/carry-owner-p3-b` `0d72ba47ad` (`receipts/carry-owner-p3b-review.md`) | the marker stays the source of the key; the rail becomes an observation: the gate runner gives each recipe an environment variable naming a run-directory file, `deviceHead` and `resolveDeviceEpr` append a line when called with it, and a recorded read by a project without the marker turns that gate red with a cure line; the exemption marker and the file scan are removed; `gate-reuse-coverage` holds that a project declaring the marker is not enrolled for reuse unless its key carries the device-`epr` row. Accepted residual: a test that locates the bin-store without `device-epr.mjs` | the rail as a file scan with an exemption marker |

The first hold found that the audit classified readers by `.test.mjs` imports alone: it missed `agentic-tools`, whose recipe passes the device head to Python tests, and added a row to the named `orchestrator` through tests that use fixture stores. It also found two P2s: the bare string `unreadable` could collide with a readable store entry, and the cure line missed subtest failures. The `hidepid` guard on that ref (`2713742fc8`, a hidden owner is asked of the kernel before it is called gone) passed. The second hold found the tagged head, the cure lines and an empty owner start closed by inspection, and two P1s: the rail is a grep that namespace, dynamic and relative imports, indirect helpers, quoted recipe calls, Python and shell tests and unchecked exemptions evade; and `agentic-tools` gains no key, because it declares inputs but no steps and the key is refused before the marker is read, so only `orchestrator-tree` gains a usable head-dependent key. The orchestrator checked that on the ref: `agentic-tools` sits in `pool-policy.json` `gate_reuse.withheld` ("a new gate held out of reuse until its cost and reds have been seen on a few pushes") and has no step fingerprint, so no verdict of it stands in for a run today. Neither ref is on dev.

These rulings are the orchestrator's decisions under the steward's delegation and are not the steward's acceptance.

### What is owed next

- Finding 6: Ethosengine's ref reworked to the third ruling, one ref on dev `9912757673` with the `hidepid` guard; its review; then its join, which re-keys the gates that declare the marker.
- A trial into a busy carrier, to exercise finding 1 (a yield offered again) and finding 2 (the decline listed on the requester's miss).
- The recheck's missing tests for the owner check (short stat, unreadable reader identity, EACCES, invalid pid or start, zombie, `hidepid`).
- Ethosengine: F1's recorded unattended recovery.
- F3b: the remaining long gates' execution-root inventories.
- The Jenkinsfile lint's test, written and not landed (branch `test/lint-5xx`, `1a17d35b56` and `b368e57954` on Shem): four cases, a 503 skipped, a pass, a rejection red, an unreachable Jenkins. Writing it showed the reachability probe never fired, because its fallback appended `000` to the `000` curl had printed, so each file waited out its own timeout; `b368e57954` makes the fallback assign. It joins with the finding 6 ref.
- The ThinkPad: its CD-read-selects follow-up ref before any ruling on the `GATE_READ_SELECT` default, then runner rung 4 (archive each runner's key material).
- Waiting on the steward, as the sections above list them: the second `[edge:roll]` word (the DNA cache fix, and the launcher fixture held for the next deliberate roll); whether `GATE_CARRY_ADMIT` leaves `shadow`; acceptance of the ticked stations; a carry grant for the ThinkPad; widening grant G beyond one ref. Grant G expires at 2026-12-06T11:00:00Z.

## The sixth and seventh joins, finding 6 closed, and F3b at two gates, 2026-12-06 (06:50Z to 12:20Z)

The conventions of the sections above hold: logs and receipts are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report. The section above and its habit delta landed as `9c91e6b679` (settle 06:58:45Z `landed dev=9c91e6b6791c tool=brit held=9s released=ok`).

### Three landings on dev

| landing | commits | from |
|---|---|---|
| join 6, `e8478021d7` on `9c91e6b679` | `2f15aee4ab`, `1680bd49b0`: the steward-node gate runs a committed script under a recipe contract, and steward-node joins the coverage floor (F3b, below); `9e20cd8fa7`, `e8478021d7`: a test for the Jenkinsfile lint's 5xx skip, and the probe fix (below) | Shem; the lint pair was `test/lint-5xx` (`1a17d35b56`, `b368e57954`) in the section above |
| `2a0af0565c` on `e8478021d7` | `test(mesh): the continuation suite names the scenario it fails in` | Shem |
| join 7, `c1e4594a12` on `2a0af0565c` | ten commits, `b160b7379d` to `c1e4594a12`: the `hidepid` guard and finding 6 to its sixth ruling | Ethosengine's `self/carry-owner-p3-f`, landed as a fast-forward with the same hashes |

Join 6 is the split the sixth ruling ordered (below): the lint commits and the steward-node inventory landed without the finding 6 ref. The join assembled at the fourth ruling (`join/batch-6`, `de64848532`, the ref plus the lint commits) did not land.

| push | log | start | gates | result |
|---|---|---|---|---|
| join 6, 1 | `logs/dev-landing-join6.log` | 09:00:38Z | `seam-guidance-contracts` 4 s, `pipeline-list-fresh` 5 s, `rakia-validate` 6 s, `cargo-coverage` 6 s, `address-profile-lint` 27 s, `epr-app-package` 67 s, `dialogue-stasis` 125 s, `eprfs-live-corpus` 125 s, `orchestrator` 214 s, `rust-style-checker` 33 s, `agentic-shift` 345 s, **`orchestrator-tree` FAILED 241 s**, `memory-ceremony` 424 s; all own runs | `PRE-PUSH GATE: FAILED (1630s)`, `PUSH_EXIT=1` 09:28:21Z |
| join 6, 2 | `logs/dev-landing-join6b.log` | 09:30:06Z | the same thirteen: `eprfs-live-corpus` 53 s, `orchestrator` 12 s, `rust-style-checker` 13 s reused from push 1 (`admit (shadow, own): admit own-device`, 766 to 1,007 ms); `orchestrator-tree` 365 s, own run (`not reused: newest attestation is red`); the rest own runs, 4 s to 352 s | `PRE-PUSH GATE: ALL CLEAR (1369s)`, `PUSH_EXIT=0` 09:53:56Z, settle 09:54:00Z `landed dev=e8478021d7a0 tool=brit held=8s released=ok` |
| hc-mesh fix | `logs/dev-landing-hcmesh.log` | 10:36:56Z | `address-profile-lint` 29 s, own run | `PRE-PUSH GATE: ALL CLEAR (33s)`, `PUSH_EXIT=0` 10:37:59Z, settle 10:38:04Z `landed dev=2a0af0565c9d tool=brit held=9s released=ok` |
| join 7 | `logs/dev-landing-join7.log` | 11:39:38Z | `seam-guidance-contracts` 5 s, `address-profile-lint` 34 s, `rust-style` 48 s, `epr-app-package` 84 s, `dialogue-stasis` 125 s, `eprfs-live-corpus` 119 s, `orchestrator` 193 s, `rust-style-checker` 27 s, `agentic-shift` 326 s, `orchestrator-tree` 359 s, `memory-ceremony` 385 s, `agentic-tools` 577 s; all own runs | `PRE-PUSH GATE: ALL CLEAR (2286s)`, `PUSH_EXIT=0` 12:19:19Z, settle 12:19:24Z `landed dev=c1e4594a12a5 tool=brit held=8s released=ok` |

Each push passed both seconds preflights (`exit=0`), and none matched an open landing intent. No gate was carried. The carry shadow printed `nothing carried` on every push, naming `memory-ceremony`, `address-profile-lint` and `agentic-tools` as the gates it judged. In join 7, `eprfs-live-corpus` and `rust-style-checker` were not reused because of a `governance-class change: genesis/agentic/bin/held-tool-watch`, `orchestrator` because the `sibling verdict is red` (Ethosengine reports its own `orchestrator` red on this closure, "add dispatches"), and `orchestrator-tree` had `no attestation for this closure yet`. No landing in the window selected `eprfs`.

### The `orchestrator-tree` red in join 6

The red was printed at 09:21:09Z as `test-suite-tree exited 1 with no failure line this recognizer knows` (gate-live run `20261206T090044Z-e8478021d7a0-840b95`). The log names no file: `[suite] tree group (bash) failed with 1: 1 file(s)` (line 4599). The last line before it is `ok healthy services wait for valid retained completion proof, including without opt-in; refusal remains fatal`, the scenario that precedes the readiness scenario of `app/elohim-app/scripts/__tests__/hc-mesh-initialization-continuation.test.sh`. The second push re-ran the same closure and `orchestrator-tree` passed in 365 s.

The orchestrator first read it as a load-sensitive timing test and then corrected itself in a flow note (`bafyreicc3eods4c7…`): the red is a one-second tick race. The readiness scenario drives a fake clock by setting `SECONDS=0`, but bash's `SECONDS` keeps counting real time, so when a wall-clock second passes inside the scenario the exact assertions `[ "$SECONDS" -eq 7 ]` and `-eq 5` are false and `set -e` exits 1 with no output. A Sonnet agent found it by reading. It was not reproduced, in 28 runs (the note). `2a0af0565c` runs `unset SECONDS` before the fake clock, so only the fake `curl` and `sleep` advance it. It adds an ERR trap and an exit handler that print `FAIL <scenario>: exit <rc>, last failing line <n>: <command>`, and names every scenario before it runs. The note records that a broken expectation was shown to print it.

The landing of `2a0af0565c` selected one gate, `address-profile-lint`, so no gate ran the changed test there; `orchestrator-tree`, whose tree group runs it, first ran it in join 7 and passed. The other twenty `hc-*` shell tests in that directory have no ERR trap or exit report (read at `c1e4594a12`), so a bare `set -e` exit in them still names nothing. The note adds that two of them advance `SECONDS` in a fake sleep without exact assertions. Neither group was changed.

### The Jenkinsfile lint's test, and the probe

`9e20cd8fa7` pins the remote phase of `genesis/orchestrator/scripts/lint-jenkinsfiles-fast.sh` against a fake validator: an HTTP 503 warns and exits 0, a validated body prints OK, a 200 with an error body is FAIL with exit 1, and a closed port is a skip with exit 0. This is the test the fourth join's 5xx fix (`c2b56258eb`) lacked. `e8478021d7` fixes what writing it showed. The reachability probe's fallback `|| echo "000"` appended `000` to the `000` that a failed curl had already printed through `-w`, so the value read `000000`, the unreachable branch never ran, and each file waited out its own connect timeout. The fallback now assigns (`|| PROBE="000"`), and the test asserts one `WARNING: Jenkins unreachable … skipping (CI will validate)` line and no per-file `curl rc=`.

### Finding 6, from the third ruling to its landing

The third ruling (06:50Z, the section above) made the device-`epr` rail an observation. Three more Codex holds, three more rulings and an approval followed. Each receipt says no write, test or gate ran and that objects were read through Git because `brit` refused read-only startup.

| round | ref, head | receipt | verdict | what it found |
|---|---|---|---|---|
| 3 | `self/carry-owner-p3-c` `b0ade2be0b` | `receipts/carry-owner-p3c-review.md`, 07:30Z | CHANGES REQUESTED | P1: the Task path, the alternate-recipe branch and the rust-style run escape observation. P1: the observation fails open on an append error and on a missing, unreadable or malformed log. P2: a fixture that spreads `process.env` records into the real file. Keying only `orchestrator-tree`; 75 pins match |
| 4 | `self/carry-owner-p3-d` `08c33f2de` | `receipts/carry-owner-p3d-review.md`, 08:21Z | CHANGES REQUESTED | P1: a braced value drops the variable for a Task with only a warning, and `EPR_STORE`/`BIN_STORE` are not on the Task allowlist, so a Task can read another store than the one compared. P1: a typed-malformed line (`{"store":42,…}`) passes. P2: the `gate-stop` fixture installs a no-op head that bypasses its spy. The `.epr-meta` sentence overstated "every read". 75 programs and four recipes match |
| 5 | `self/carry-owner-p3-e` `c699bd16d5` | `receipts/carry-owner-p3e-review.md`, 08:50Z | CHANGES REQUESTED | five of six items closed. P1: a braced `EPR_STORE` or `BIN_STORE` still drops for a Task. P1: the ordinary `eprfs` gate reads the device head in `gate-eprfs.sh` with no declaration, so the rail would turn every non-carried `eprfs` run red |
| 6 | `self/carry-owner-p3-f` `c1e4594a12` on `2a0af0565c` | `receipts/carry-owner-p3f-review.md`, 11:32Z | APPROVED, MAY LAND | both P1s closed; a survey of every resolver call (below); 75 program pins and five recipe pins with zero hash or mode mismatch; four P3 test gaps |

| ruling | time | after | what it set |
|---|---|---|---|
| fourth | 07:33Z | the third hold | the third ruling stands. One wrapper observes every recipe spawn, and the variable joins the Task allowlist. The observation fails closed: the file is created empty first, a failed append throws, and a missing, unreadable or malformed file is red. Each line records the resolved store, and only lines for the device's own store count. A rail red records and crosses no evidence, green or red, because the closure key is wrong. Accepted residuals: a child that drops the variable, a detached descendant appending after collection, and a bin store located without `device-epr.mjs` |
| fifth | 07:56Z | Ethosengine's report (its note 7852, round four local at `60891ddbe`): the observation caught undeclared reads in the named `orchestrator` suite, `gate-evidence.test.mjs` and a spawned `gate-runner.mjs` | neither declare the reads (that would key `orchestrator` on every `epr` head) nor drop the variable (that would hide a read that still happens). Those tests get a fixture bin store, and a test that must see the real device belongs in `orchestrator-tree` with the marker |
| sixth | 08:57Z | the fifth hold | `eprfs` is not declared a reader. Its read is gate machinery deciding whether to ingest the built release; a carried run skips it; and devices hold different head CIDs for one commit (Shem `bafyreicnqees…`, Ethosengine `bafyreie7…` at `dfc2027424`), so a head row in the `eprfs` key would end sibling reuse of `eprfs`. A read by an inventoried gate program outside the tests it runs is a device act and is not observed. Before the next hand-over: a survey of every resolver call, and a run of every selected gate on the carrier, `eprfs` included. The join is split |

The run of every selected gate on the carrier found one more reader, `agentic-shift`. Its `shift_lease_test` moors berth, whose dev-integration claim takes its standing from the steward lease view through the device's head `epr`, and a fixture store gives it none (`c1e4594a12`'s message). The four rounds before it reported only Ethosengine's two known reds (its notes). `c1e4594a12` declares the read in the recipe. Ethosengine reports that its round-six run covered the twelve gates the landing selects and `eprfs`. All were green except its known reds: `orchestrator` ("add dispatches"), and `orchestrator-tree` and `agentic-shift` (berth `guest_uid`). No undeclared-read red remained.

### The design as it is on dev

What keys. A gate's key gains a device-`epr` row only when something it runs declares `gate-reads: device-epr-head`, in its recipe body or in a file it runs (`deviceEprRow`, `gate-evidence.mjs`). The row is `{readers, head}`, the head tagged `{cid}` or `{unreadable: true}`. The key's own read of the head runs without the record variable. Three declarations are on dev: the `_gate-agentic-shift` recipe (`justfile:709`), the `_gate-agentic-tools` recipe (`justfile:725`) and `gate-x2b-lander.test.mjs` (line 2). Only `orchestrator-tree` gains a usable key. `agentic-tools` and `agentic-shift` have no step fingerprint and are withheld from reuse (`pool-policy.json` lines 100 and 131). The reuse-coverage test fails if a declaring project with no steps is enrolled (`gate-reuse-coverage.test.mjs:69`, as the approval reads it).

What is observed. The gate runner hands each recipe `GATE_DEVICE_EPR_READS`, naming a file in its run directory. `deviceHead` and `resolveDeviceEpr` in `device-epr.mjs` append one line (store, `argv[1]`, cwd) when the env they are given carries it. One helper sets up and collects the record around every recipe spawn: direct, Task, the alternate recipe and the rust-style run. The variable, `EPR_STORE` and `BIN_STORE` are on the Task allowlist (`gate-task.mjs:47`), and when a Task would drop any of them the Task does not start and the gate runs direct (`gate-runner.mjs:2459`, per the approval). The record is created empty first, an append that fails throws, and a missing, unreadable or malformed record is red. Only reads of the device's own store, resolved once before the recipe, count. A recorded read by a gate that does not declare it turns the gate red with a cure line, and that red records and crosses no evidence. Tests in the named `orchestrator` suite give device acts a fixture `BIN_STORE` (`45a202ca51`).

What is a device act. `gate-eprfs.sh` and `eprfs-ingest.sh` resolve the head to decide whether to ingest the built release. Each makes that one call as `env -u GATE_DEVICE_EPR_READS node …/device-epr.mjs`, under a comment, in bytes pinned under recipe contracts (`gate-bootstrap-inventory.json:550,595`, per the approval). The rule is in `genesis/orchestrator/.epr-meta/manifest.md`. The approval's survey classed every other resolver call as a declared reader (the three above), a device act (among them `gate-evidence.mjs`, `gate-runner.mjs`, `gate-grant.mjs`, `handover-record.mjs`, `landing-intent.mjs`, `.husky/pre-push.bash`) or a fixture resolution, and found no unclassified real reader.

The three accepted residuals, as the manifest states them: a child that drops the record variable from its env, a detached descendant that appends after the runner collects, and a test that finds the bin store without `device-epr.mjs`. The four test gaps the approval left at P3: an isolated `BIN_STORE`-only fallback, alias retargeting, exemption integration, and positive coverage of the logging spy.

Join 7 also carries `b160b7379d`, the `hidepid` guard the fifth join's recheck asked for. On ENOENT the watcher asks `kill(pid, 0)`: success or EPERM keeps the hold, only ESRCH is gone, and any other answer keeps it. Its message lists tests for `hidepid`, ESRCH, EACCES, a short stat, a zombie, an unreadable reader identity and an invalid pid or start.

### F3b at two gates

The plan's F3b line, "three are complete", was corrected by flow note (`bafyreifzkl52occy…`, from a read-only scoping pass on dev `9c91e6b679` at 07:40Z). Of the three covered gates (`COVERED_FLOOR`: `eprfs`, `reach-drift`, `schema-dna`), only `eprfs` is a long gate. The long gates enrolled for reuse without an inventory were `steward-node` (p90 about 1,902 s on Shem), `doorway` (about 896 s) and `elohim-storage` (about 8,060 s). Covering a gate also moves its manifest run from `just` to `root-just`, which the plan did not say.

| gate | commits | review | own run | state |
|---|---|---|---|---|
| `steward-node` | `2f15aee4ab`, `1680bd49b0` | `receipts/f3b-steward-node-review.md`: APPROVED, MAY LAND; 80 pins match; admission supported once the machinery is in execution-root history | `just gate` at `1680bd49b0`, 07:53Z: `gate-verdict` exit 0 in 1,502 s, but the run closed `failed` on a preflight `submodules` red (brit, rakia and sophia not checked out in that worktree) | on dev in join 6. Its landing did not select `steward-node`, so no landing has run it yet |
| `doorway` | `759ecbc2f0`, `a4b80a3ad1` on branch `f3b/doorway` | `receipts/f3b-doorway-review.md`: CHANGES REQUESTED, one P1 | `just gate` at `a4b80a3ad1`, 10:19Z: exit 0 in 721 s | HELD, ruled at 10:38Z |
| `elohim-storage` | none | none | none | needs a ruling on its cargo lookup |

The doorway P1, read and confirmed on Shem. The `doorway` gate project is declared in `elohim/holochain/build-manifest.json`. `scripts/ci/closure-input-digest.sh` puts that manifest's blob into the closure key of all four Edge images (doorway, storage, doorway-app, agent-sdk). So editing the gate's run entry there changes every image tag, and the next Edge build would rebuild and redeploy all four. The landing selects no Edge build, because `graph-walker.mjs` and `fleet-roll-guard.mjs` select by the build graph and not by image-closure keys, and the fleet-roll preflight stays green. The ruling holds the branch for the next deliberate roll, which is the steward's word to give, where the digest can also be narrowed to each image's own step inputs. `elohim-storage` is declared in the same manifest and meets the same P1, and it also needs the cargo ruling.

Finding 7, named here after the six above: a manifest edit that moves Edge image keys without selecting an Edge build is invisible to the fleet-roll preflight. Nothing on dev checks for it. Its owner is not yet named.

### Shem's `epr` follows

| follow | log | from | `epr` result | time |
|---|---|---|---|---|
| after join 6 | `logs/shem-follow-1206c.log` | `docs-batch6` at `e8478021d7`, 09:55:05Z | `follow: building epr locally: this host resolves a cargo pool`; installed and `landed` release `bafyreicoskojtpgq…` | 11 min 5 s, `EPR_FOLLOW_EXIT=0` 10:06:10Z |
| after join 7 | `logs/shem-follow-1206d.log` | `docs-batch6` at `c1e4594a12`, 12:21:33Z | `unchanged`: `no epr source change since the landed head` | 2 s, `EPR_FOLLOW_EXIT=0` 12:21:35Z |

The `brit` follow answered `unchanged` both times, because the landed head is that checkout's HEAD. The follow after the fifth join took 12 s, because it installed a release that the join's own pre-push `eprfs` run had ingested. Join 6 selected no `eprfs` gate, so no release for that tip was in the store, and the follow built one. The `epr` source had changed since the last follow through the test-only `9912757673`, which was carried and so ingested nothing on Shem. Three things decide which follow a device gets. If no `epr` source changed since its landed head, the follow takes seconds and changes nothing. If a pre-push `eprfs` run on the device ingested a release for the tip, it takes seconds and installs it. Otherwise it is a local build of about 11 min. The log offers `EPR_FOLLOW_SIBLING=1` to draw from a sibling first, and it was not set. Both follows were hand steps on the lander, and F1 stays open.

### The parties

- Grant G expired at 2026-12-06T11:00:00Z. Shem's flow store holds no grant with a later `valid_until`. Between the expiry and 12:20Z Shem made no hand-over and no landing selected `eprfs`, the one project G names, so no third carried landing was possible on either count.
- Ethosengine: the finding 6 ref through six rounds, all landed in join 7. Its session `8c6bb834` reads moored since 09:52:46Z (`berth status`, 12:25Z). F1's recorded unattended recovery is still owed.
- The ThinkPad: its session `01a248f3` reads STALE in `berth status` at 12:25Z, with its last moor record about 10 h old. Its last notes, the CD-read-selects hand-over, came at about 02:00Z. Shem took its follow-up ref for CD-read-selects and told it so (berth note #6214, 12:20:27Z): branch `test/read-select-followup` exists at `c1e4594a12`, with no commit of its own yet.
- Attribution. Every commit Shem made in this window (`2f15aee4ab`, `1680bd49b0`, `9e20cd8fa7`, `e8478021d7`, `2a0af0565c`, and `759ecbc2f0` and `a4b80a3ad1` on `f3b/doorway`) carries `Co-Authored-By: claude-fable-5-2` and this session's id, the orchestrating seat's model. The ruling note of 10:38Z says an Opus agent wrote the doorway pair. So the trailers name the session's model and not the writer's. The gap is recorded here and the commits are not amended, because they are shared history. Ethosengine's ten commits carry its own model and session.

### What is owed next

- Finding 6 is on dev. The approval's four P3 tests: an isolated `BIN_STORE`-only fallback, alias retargeting, exemption integration, and the logging spy's positive coverage.
- Ethosengine's two device reds: `orchestrator` ("add dispatches"), which made Shem run its own `orchestrator` in join 7, and the berth `guest_uid` red in `orchestrator-tree` and `agentic-shift`.
- A trial into a busy carrier, for finding 1 (a yield offered again) and finding 2 (the decline on the requester's miss). It waits on a grant.
- Ethosengine: F1's recorded unattended recovery.
- F3b: `doorway` held for the next roll, with the Edge closure digest narrowed to each image's own inputs; a ruling on `elohim-storage`'s cargo lookup; the plan's F3b line to say that covering a gate moves its run to `root-just`; a landing that runs `steward-node` under its new recipe.
- Finding 7: a check that sees an Edge image key move with no Edge build selected, with an owner.
- The `hc-*` shell tests: the twenty without a failure report, and the two that advance `SECONDS` in a fake sleep.
- CD-read-selects: the follow-up on `test/read-select-followup`, before any ruling on the `GATE_READ_SELECT` default. The ThinkPad's runner rung 4 (archive each runner's key material) waits on a session there.
- Waiting on the steward: the second `[edge:roll]` word, which now also carries F3b `doorway` (with the DNA cache fix and the launcher fixture held for the next deliberate roll); whether `GATE_CARRY_ADMIT` leaves `shadow`; renewing grant G, or widening it beyond one ref and one project; a session at the ThinkPad, and a carry grant for it; acceptance of the ticked stations.

## Trial 10, the roll held, six ThinkPad refs and the `steward/node` lint cleanup, 2026-12-06 (12:20Z onward)

The conventions of the sections above hold: logs, receipts and prompts are under `genesis/local-dev/carry-1203/` on Shem, times are UTC, and what another device reported by berth note is marked as its report. A receipt's time is its file's last write on Shem. Rulings are the orchestrator's, under the steward's delegation, unless a ruling is said to be the steward's. The section above and its habit delta landed as `af0363ba14` on `c1e4594a12`: the push selected `eprfs-live-corpus` only, an own run of 120 s, `ALL CLEAR` in 124 s, `PUSH_EXIT=0` 12:36:05Z, settle 12:36:11Z `landed` with `tool=brit` and `released=ok` (`logs/dev-landing-docs11.log`). Every branch named below is on `af0363ba14` unless it says otherwise, and none of them is on dev.

### Trial 10: two long misses for one carrier

Trial 10 is the first carry under a renewed grant and the first in which one carrier meets two long misses from one hand-over, `steward-node` and `eprfs`. A Sonnet agent wrote two test-only commits on `carry/trial-10`: `3e57567ee0` (`steward/node/src/config.rs`: bitswap config is opt-in with a 10 s timeout when fields are omitted) and `c331888173` (`elohim/eprfs/epr-cli/src/report.rs`: report readiness follows blocking and failing findings and recovers on removal).

The grant. Grant G had expired at 11:00Z. At about 14:15Z the steward typed "extend your grant" at Shem; asked which grant he meant, since Shem holds none, he chose the option "Renew + steward-node": the Ethosengine carry grant again, for `eprfs` and `steward-node`, ref `self/carry-trial-7`. At about 14:20Z he wrote: "hey, as integrator you have wide latitude accross the repo to accomplish the epic, so you have a grant for a wider scope as needed." The orchestrator recorded that second message as a `declaresPurpose` clause with write set `**` on its session covenant (clause `bafyreihf25nqm7irk…`), and read it as repository scope only: not a fleet-roll word, not a change of `GATE_CARRY_ADMIT`, not a gate bypass. A grant verifies only when it is recorded from the steward's words in a session moored on the carrier, so Shem recorded no grant and sent the terms to Ethosengine as information. Ethosengine reports (its note 7863, 14:20Z) that the steward recorded the grant at its terminal: commitment `bafyreiba2nipbhde2cwobb4ebr5ndjkxxr2yhaqhmzrkrr4oaknhrgunyy`, projects `eprfs` and `steward-node`, ref `self/carry-trial-7`, valid until 2026-12-07T14:18Z. That is not the 18:00Z first proposed, because `epr` caps a grant at 24 h, and the steward agreed there. It is the first grant that names `steward-node`, which gained its execution-root inventory in join 6. From Shem, `verify-grant` on the commitment printed `failed: commitment exists`, as it had for grant G; the grant is checked with `carry show` once a miss exists.

The first hand-over, 15:08:52Z to 15:10Z (`logs/handover-trial10.log`), pushed head `c331888173` to `self/carry-trial-7`. The hook refused it before any gate, exit 1, with nothing sent and no miss posted: the `rust-style` reach gate found `steward/node` debt at 110 before and after, and a touched crate with existing debt must remove at least one finding. The brief for the test commits had not asked for the style gate; the orchestrator's note says that was its to ask. The selection for that head was `cargo-bridge`, `jenkins-bridge`, `eprfs`, `eprfs-live-corpus`, `orchestrator`, `orchestrator-tree`, `steward-node`, `address-profile-lint` and `rust-style`.

The paydown. A first commit, `7546a2c6c8` (unpushed), added reasons to two `dead_code` allows on `SyncEngine` accessors. The steward asked why it had explained the code instead of evaluating it, and it was replaced by `67ad9b340b`, which removes the unread `SyncEngine::local_position` accessor (branch `carry/trial-10b`). His instruction on the whole crate followed; it is under the lint cleanup below.

The second hand-over, 16:05:29Z to 16:10:54Z (`logs/handover-trial10b.log`), pushed `67ad9b340b` to `self/carry-trial-7` (old tip `9912757673`). Both seconds preflights exited 0. `rust-style` printed `steward/node: debt 110 -> 109` and `PASS`. The preflight was `clear, 5 WARN in 23.7s` (`cargo-deny` not installed, and four Cargo locks not checkable offline). The hook posted seven misses on intent `bafyreigguqk…`: `address-profile-lint`, `cargo-bridge`, `jenkins-bridge`, `eprfs-live-corpus`, `orchestrator-tree`, `eprfs` and `steward-node`. `rust-style` was left out of the misses because it has no step fingerprint. The miss record carries the p90s the lander used: `eprfs` 1,449 s and `steward-node` 2,045 s. `PUSH_EXIT=0` at 16:10:54Z.

The watcher that held an expired grant. Ethosengine reported at 16:41Z that no proposal for trial 10 had arrived. Its `carry-watch` was still declared with the expired grant G (`bafyreiel4k…`), so each start refused and exited, and the renewed grant was in no declaration. The cure today is the runbook's redeclare: stop, declare with the new grant, reload the supervisor. Ethosengine's agent did it at about 16:50Z and reported (its note #7873) the ark manifest `bafyreia7x3…` and the line `grant verified: bafyreiba2n… projects=2 until 12-07T14:18Z`. The hand-over on Shem had said nothing about it: no line told the lander that no admitted watcher was live. Both are recorded as a finding below.

The two proposals, as Shem's flow store holds the berth records:

| proposal | project | closure | sent | acknowledged | carry claim |
|---|---|---|---|---|---|
| #7871 | `steward-node` | `8d97d5d80a53…` | 16:50:09Z | #7872, 16:50:21Z | `bafyreicwqypfugnsol3cvghln3gyhkv3l4pflgj7tej6ob3ut2fjbnfhmq` |
| #7876 | `eprfs` | `dcb0adcf87b1…` | 17:02:38Z | #7877, 17:02:53Z | `bafyreif5f4mtor2rcxfimtak4genlgnqed4mky23jglusl45etlyrxm654` |

Both name commit `67ad9b340b`, the miss `bafyreidvg7oothwt…` and grant `bafyreiba2nipb…`, and both claims record execution root `af0363ba14`. Ethosengine reports that each proposal passed all 22 grant checks before its session replied (#7873, #7878).

The carried runs, as Ethosengine reported them (the orchestrator's note of 17:36Z): `steward-node` acknowledged at 16:50:21Z and exited 0 at 17:00:58Z, about 637 s; `eprfs` acknowledged at 17:02:53Z and exited 0 at 17:22:34Z, about 1,181 s; no declines. Shem's flow store holds the two `gate-verdict@1` records: `steward-node` `success=true`, 559 s, observed 17:01:00Z, with a carried record naming `machinery=exec-root` and execution root `af0363ba14`; `eprfs` `success=true`, 1,108 s, observed 17:22:36Z.

The landing. Shem pushed `67ad9b340b` to dev from `.worktrees/carry-integration` through that worktree's own hook with brit, starting at 17:30:26Z from dev `af0363ba14`, with a temporary directory outside `/tmp` (`logs/land-trial10.log`). Both carried gates were reused from Ethosengine: `eprfs reused: green in 1108 s on the sibling at 67ad9b340 (signer sibling did:key:z6MkpZRh…VMZB, independence: sibling)`, and the same line for `steward-node` with 559 s. Before each reuse the shadow admission printed `admit exec-root (committed machinery matches the execution root)`, in 11,409 ms and 9,389 ms, and the carry shadow printed `no admitted device carries this miss`. Shem ran neither recipe; the two gate steps took 102 s and 61 s of reading and admission. The rest ran on Shem, all own runs: `address-profile-lint` 34 s, `rust-style` 42 s, `cargo-bridge` 105 s, `jenkins-bridge` 77 s, `eprfs-live-corpus` 1,080 s, `orchestrator` 215 s (`not reused: sibling verdict is red`) and `orchestrator-tree` 885 s. The orchestrator's note puts the tree run against its usual run of about 6 min, with the device load at 20 to 30 and two agent gate runs beside it. `PRE-PUSH GATE: ALL CLEAR (2606s)`, `PUSH_EXIT=0` at 18:18:52Z, settle `landed dev=67ad9b340bff tool=brit held=12s released=ok`. dev = `67ad9b340bff29ea22b86391d5bc43331a7de54e`. It is the third carried landing and the first with two gates carried under one grant. The wall clock was 48 min; the orchestrator estimates that without the carry Shem would have added about 28 min for the two recipes.

### The roll batch, held for the steward's word

`roll/f3b-edge` is the batch that rides the next deliberate Edge roll. It began from the F3b `doorway` hold of 10:38Z. Its seven commits, oldest first: `cbaf64c1b1` (an image key takes the manifest's build fields, not its gate section), `aa072b46a8` and `c506c43587` (the `doorway` gate runs a committed script under a recipe contract, and joins the coverage floor), `e6f4ea08b0` (the `run.kind` and `run.recipe` guard is a test, never an Edge build refusal), `c287d224f4` and `5b11fc2ecc` (`elohim-storage` runs as one audited root recipe under its manifest's job cap, and joins the coverage floor), and `b9100cd4e1` (one RS-GOV-04 paydown in `elohim-storage`, which the deleted crate cargo config makes due). An Opus agent wrote them; it stopped as briefed when it met a fact the brief had not foreseen.

The fact, ruled at about 14:30Z: an image closure does read the gate section. `scripts/ci/storage-quality-gate.sh:85-94` and `quality-gate-no-image-export.test.sh:57,76` read `gate.projects` `elohim-storage` `run.cargo.env.CARGO_BUILD_JOBS` from the Edge manifest; both are in the `build-storage` and `build-doorway` closures, and a closure hit skips the quality gate, so those keys must move when that field moves. Ruling 1, the image key: an exclude list, not a removal of `gate`. The manifest enters each key as canonical JSON minus exactly two leaves per gate project, `run.kind` and `run.recipe`, which say how a device dispatches its local gate; everything else under `gate` stays keyed, so a new field or reader is in the key by default. Ruling 2, the `elohim-storage` inventory: remove the crate-level `.cargo/config.toml` lookup by moving its one profile entry into the workspace-root `Cargo.toml` if that is provably the same effective profile for the gate, the image build and the dev recipes, and only otherwise pin a per-recipe cargo config. The agent was not to run the storage gate. Base image keys at `af0363ba14`: storage `sha256:c3371d12…9e9c`, doorway `bfa76144…185f`, doorway-app `3673fdbf…af9f`, agent-sdk `932b73c9…d7cb`.

Codex on the image-key change (`receipts/roll-image-key-review.md`, through `c506c43587`, 14:55Z): CHANGES REQUESTED on one P1. The agent had put the lexical guard inside `closure-input-digest.sh`, where a harmless comment or string naming `run.kind` would refuse the key and abort Setup Version for every Edge build. Passed: no Edge reader of `run.kind` or `run.recipe`, the storage quality gate's cap stays keyed, the v3 salt moves all four keys once with no silent mismatch at the first build, and the fleet-roll guard sees the branch. Ruled: the guard leaves the script and becomes a test scoped to manifest access, with benign spellings that must pass and four real reads that must fail; its residuals are stated (destructuring, computed keys, sources inside directory inputs). The ruling of 14:51Z on part 3: the `elohim-storage` gate script takes its job count from the manifest cap alone and refuses when `CARGO_BUILD_JOBS` is not a positive integer, and the crate-level cargo config is removed if every consumer keeps the same dev profile. The agent's base keys at `cbaf64c1b1`: storage `dfc8cfcb`, doorway `fbd5e8bc`, doorway-app `52ed03b4`, agent-sdk `03eed72b`, identical with the doorway edit applied.

At 16:01Z the branch stood at `b9100cd4e1` with 83 of 83 pins matching. Its storage gate run was interrupted at the lint step with no verdict, and that run is owed. At 16:38:10Z to 16:44:22Z Shem handed it over to `self/roll-f3b-edge` (`logs/handover-roll-f3b.log`) for a second-device run of the `doorway` and `elohim-storage` gates on Ethosengine. The preflight warned, because the target does not deploy: `CI would select an Edge build and its deploy step for this change, were it pushed to dev …: elohim-edge stale steps cargo-build-doorway, cargo-build-storage, build-doorway-app, build-agent-sdk, build-edge-image, deploy-manifests … and no pushed commit carries [edge:roll]`. `rust-style` printed `elohim/elohim-storage: debt 105 -> 104`. The hook posted nine misses on intent `bafyreibddll…`: `address-profile-lint`, `genesis`, `orchestrator`, `eprfs-live-corpus`, `rust-style-checker`, `orchestrator-tree`, `doorway`, `steward-node` and `elohim-storage`. `PUSH_EXIT=0`.

Why it is held. Landing the batch on dev moves all four Edge image keys, so the next Edge build rebuilds and redeploys all four images. That is a second fleet roll, and a fleet roll needs the steward's word, given as an `[edge:roll]` declaration on a pushed commit. He has not given it. Two approved ThinkPad refs touch the batch (below): the Edge test selection is approved to ride it, and the Edge image key warning, approved to land on its own, pins a hash of the digest script that the roll's join must update.

A third ThinkPad ref joined the batch: `origin/self/edge-cargo-test-helpers` `b8045e219b`, a child of the approved `1f703ba095`, adding gate inputs for 197 nested helpers and 2 named roots; it rides the held roll. So that the batch is ready, or its defects known, when the steward gives a roll word, the orchestrator started a Codex review of the whole batch at 17:53Z: `self/roll-f3b-edge` `b9100cd4e1` with both Edge selection refs.

The review (`receipts/roll-batch-review.md`, 17:58): NOT READY.

- P1, in the script before this batch: `closure-input-digest.sh` skips a referenced helper that does not exist, so it can print an image key for an incomplete source set, and its submodule check compares HEAD only, so modified tracked content under an unchanged gitlink passes.
- P1, scope not yet stated to the steward. Pushed to dev, the batch selects `elohim-edge` (four image builds, `build-edge-image`, `deploy-manifests`) and `elohim-genesis` with Seed Database. Ordinary dispatch does not forward the selected steps, so the Edge pipeline runs all steps: the Edge node image, the hApp installer, the SDK feature matrix and the relay and beacon builds run too, followed by Push to Harbor, Deploy Edge Node Alpha and Dataplane Validation. The batch changes no DNA source and no conductor gitlink; storage, doorway, dashboard and sidecar workloads can roll, and the unchanged pins preserve conductor pods. Live equivalence is unverified.
- The join: the image-key warning reader (`056d6b1732`) calls a truncated prefix of the script and misses the batch's new manifest initialisation, so updating `reviewedDigestSha256` alone fails; it must call the script's new `--sources` mode. The script's sha256 at `b9100cd4e1` is `badc9302007c6802e72940801f359265b29a272c3daa1d9989da02a2ff753db0`. The five pending Cargo rows correspond exactly to the two Edge selection refs.
- Missing evidence: full `elohim-storage` and `doorway` gates at the final head (Ethosengine has the second-device runs as a lane), the other selected gates, device and CI key parity, and a reconciliation of live conductor pins and hApp stamps.

The orchestrator assigned the first and third items to the ThinkPad as a child ref of the roll batch, behind its three open refs. The batch stays held for the steward's word, and none of this is a request for it.

### The ThinkPad's six refs

The ThinkPad session `01a248f3` answered at 12:38:49Z, caught up through berth note #6214, with no unlanded edits on the selector and no rung 4 ref yet. At 12:41Z the orchestrator gave it two refs: runner rung 4, a shadow stage in the orchestrator pipeline that archives each runner's gate key material for `eprfs` and `orchestrator`, deciding nothing and failing no build; and finding 7, a warn-only preflight check that sees a pushed range move an Edge image closure key with no Edge build selected. Four more followed from what those two showed.

Its first exact-tree gate run, 15:31Z to 15:40Z, went red twice for device reasons. Its device head `epr` was behind dev (`exec-root-unverified` where the test wants `carrier-record-mismatch`); the standard follow from a clean worktree at `af0363ba14` cured it. And `gate-x2b-lander.test.mjs` is red when the device exports `EPR_FOLLOW_SIBLING=1`, as its `.bashrc` does: the opt-in mode adds 42 paths to the native source material (75 against 33, switched at `epr-cli/src/bin.rs:305`), the F3 stage inherits the variable and the isolated publisher drops it, so one commit and one binary give two native keys. Ruled: the fixture sets the variable explicitly and identically on both sides, the ThinkPad owns that fix as its own ref (`self/f3-source-modes`, below), and it runs its hand-over refs in the default mode meanwhile. The production side of this is finding A below.

Each review below is a read-only Codex pass that ran no write, test or gate and read committed objects through Git because `brit` refused read-only startup, as each receipt says.

| ref | head reviewed | receipt | verdict | what it found |
|---|---|---|---|---|
| `self/jenkins-gate-key-shadow` (rung 4) | `6933014749` | `rung4-review.md`, 15:49 | CHANGES REQUESTED | P1: the stage sits before dispatch with no stage timeout and `catchInterruptions: false`, so a stall can hold dispatch to the global 630 min. P2: `sh` and archive share one catch, so a failed `sh` archives nothing. Passed: the same key code as a device gate, no evidence writer, no selection or Edge change |
| | `a5463c8a73` | `rung4-review2.md`, 16:28 | CHANGES REQUESTED | P1: `fingerprint: true` lets Jenkins's Fingerprinter set FAILURE on an I/O error. P2: two warnings on some paths. Collection now follows dispatch |
| | `78f5114bee` | `rung4-review3.md`, 16:59 | CHANGES REQUESTED | every earlier item fixed; P1: the orchestrator pipeline serializes builds (`disableConcurrentBuilds`, `Jenkinsfile:2570`), so an inline stage delays the next webhook build by its bound. Validator SHA matches the committed Jenkinsfile |
| | `cf9f9ce82a` | `rung4-review4.md`, 17:27 | CHANGES REQUESTED | P1: the 90 s maximum is not enforced. Jenkins `timeout` allows a further 60 s cancellation grace and can then abort the build; the collector kills only the reader, not its process group; the warning runs outside both timeouts. Dev-only test, checkpoint and retirement comment pass. Jenkinsfile 187,510 bytes, +3,667 against dev |
| `self/edge-image-key-warning` (finding 7) | `a63794c6c8` | `edge-key-warning-review.md`, 15:55 | CHANGES REQUESTED | P1: no enforced overall deadline, so the warning can block a push. Also asked: a CLI exit test, removed inputs, fixed diagnostics. Accepted limit: once the roll excludes `run.kind` and `run.recipe`, an edit to only those leaves warns falsely |
| | `f3166252eb` | `edge-key-warning-review2.md`, 16:35 | CHANGES REQUESTED | P1: parent filesystem operations outside the deadline, cleanup that can throw past the catch, no signal cleanup. P2: a full checkout and eight material calls on every eligible push, with no closure-intersection early exit |
| | `056d6b1732` | `edge-key-warning-review3.md`, 17:09 | APPROVED, MAY LAND | worker bounded at 30 s with SIGKILL and a process-group kill; a fast path verifies the whole digest script's SHA-256 before reusing its enumerator; early exit on closure overlap. The roll join must update `reviewedDigestSha256` |
| `self/edge-cargo-test-selection` | `1f703ba095` | `edge-cargo-test-selection-review.md`, 16:01 | APPROVED, MAY RIDE THE ROLL | gate-only inputs for 8 `doorway`, 16 `elohim-storage` and 2 `epr-storage` test targets; zero added CI dispatch, because CI reads step inputs only; all four image keys move through the shared manifest. Codex's view, not ruled: gate-only selection inputs could later leave the image key once reader isolation is proven |
| `self/cargo-test-selection` | `fd431b7e81` | `cargo-test-selection-review.md`, 16:09 | CHANGES REQUESTED | P2: the coverage audit was one-time; no gate enforces that each Cargo test selects its owning gate. Selection adds `steward/node/tests/**` to `steward-node` and two shared test modules to `memory-ceremony`, with no CI dispatch |
| | `11fe06abf0` | `cargo-test-selection-review2.md`, 16:53 | CHANGES REQUESTED | P1: imported helpers never checked. P1: a metadata failure is an uncaught red with no named outcome. P2: a covered, deleted or hash-disabled exception never fails. 26 exceptions tied to `1f703ba095` |
| | `d2914be677` | `cargo-test-selection-review3.md`, 17:15 | CHANGES REQUESTED | P1: discovery starts from existing gates, so a package no gate owns is skipped in silence. P2: the first metadata failure aborts the remaining diagnostics. Stale exceptions now fail; four owner/input declarations match the roll's additions exactly |
| | `18406f2aba` | `cargo-test-selection-review4.md`, 17:51 | CHANGES REQUESTED | helpers, aggregation, the unowned list and stale entries fixed; four pending rows match the approved roll ref exactly, a fifth (on the child `b8045e219b`) not readable to Codex. P1: the listing reads the index plus unignored untracked files, so an ignored untracked crate is not examined. For the excused pairs the check enforces nothing until the roll lands |
| `self/hc-shell-diagnostics` | `f5cb44bddd` | `hc-shell-diagnostics-review.md`, 16:18 | CHANGES REQUESTED | P1: `hc-start-persistent-join-alpha.test.sh:63` lowers the required launch sites from two to one. P2: five behaviour changes ride with the diagnostics. P2: some failures still print to stdout |
| | `3b44ca8914` | `hc-shell-diagnostics-review2.md`, 16:48 | CHANGES REQUESTED | a diagnostics-only commit `e6877ba89` and six narrow, evidenced repairs, no assertion weakened; P2: the five repaired scripts run under no gate (finding C below) |
| | `0e8194def4` | `hc-shell-diagnostics-review3.md`, 17:24 | CHANGES REQUESTED | 8 tests gated, 14 exempt. P1: the inventory scans two directory levels, non-recursively. P1: `ps`, `head`, `stat`, `git` and `tail` are not declared probes, so a missing tool can pass. P1: the orphan fixture reaches a real localhost Mongo on port 27017 and host-selected binaries with no bound. P2: `hc-start.sh` is not a selection input |
| `self/f3-source-modes` | `c4411cd231` | `f3-source-modes-review.md`, 16:24 | APPROVED, MAY LAND (the fixture only) | the fixture sets both modes explicitly; no opposite-mode regression case, and staging is built directly, so it does not prove guest-environment propagation. The production defect stays open (finding A) |

The rulings these drew:

- Rung 4, 17:00Z, after round 3. The orchestrator did not take Codex's ask to move the stage out of the serialized build: a separate Jenkins job is operator-owned configuration outside this repository's reach, and the stage is a temporary measurement. The stage stays inline with an outer bound of 90 s and a collector bound of 60 s, runs only on the dev branch build, archives its own seconds, archives partial material with a fixed code when the bound is hit, and carries its retirement condition: both runners' key material matched a device for five dev builds. Accepted residual, the orchestrator's own: at most 90 s added to a dev orchestrator build while the stage exists. The steward may overrule toward a separate job. Round 4 then found the results safe and the 90 s bound itself not enforced. Ruled at 17:52Z: detached reader groups killed whole at the deadline, and an operating-system timeout around the shell step that ends before the Jenkins backstop.
- Cargo test coverage, after round 2: the check must test every Rust file under a package's tests directory against the owning gate, give a named outcome when metadata cannot be read, fail on a stale exception, and state pending exceptions as owner plus the exact gate input the held roll ref adds (four entries, not 210 paths). The manifest-hash switch is dropped, so landing the roll turns the check red until the exceptions are deleted in that join. Measured by the ThinkPad: with both refs, 497 of 497 test-source and owner pairs covered.
- Cargo test coverage, 17:25Z, after round 3: discover from every Cargo manifest in the tree outside submodules and target directories; an unowned package with test sources is a named failure unless listed with a reason; helpers count for named-target gates; a symlink under a tests directory fails as not examined; every failure and gap is collected and printed before the non-zero exit. The ThinkPad's rework found seven such packages (finding D).
- Cargo test coverage, 17:52Z, after round 4. The orchestrator did not take the P1 as stated: a gate judges a commit, and untracked files are in no push. It took the determinism half: the check lists tracked files only, so its result is a function of the commit and equal on clean and built trees; the exclusion of any directory named `target` is dropped; a tracked symlink under a tests directory fails; the listing gets a timeout and the run one overall deadline. Measured by its author: 99 manifests, 728 pairs, 13 s. 407 of the 728 pairs are excused by pending rows until the held roll batch lands, so for those the check enforces nothing until the steward gives a word for a second fleet roll.
- `hc-*` shell tests, after round 2: the ref also wires the repaired tests into `orchestrator-tree`, tool-dependent ones only with each tool declared as a probe, so a missing tool is a named refusal, and adds a committed check that every `hc` test is in a suite list or in an explicit not-gated list with a reason. After round 3, ruled at 17:52Z: a gated test reads no host state; the orphan and conductor tests leave the gate with a stated reason; the inventory is recursive; every tool is declared.
- Edge image key warning, 17:25Z: round 3 approved; the roll join must update the pinned digest-script hash.

### The `steward/node` lint cleanup

At about 15:33Z the steward gave an instruction on the lint debt in `steward/node`, which stood at 110 RS-GOV-04 findings, 108 of them `allow(dead_code)`. As the orchestrator's note records it: resolve the findings cleanly with a fan-out of Opus agents, and let a suppression survive only for in-progress code carrying a TODO that cites a known spec, plan or epic valueflow for its follow-up. It followed his question about the trial commit `7546a2c6c8` above.

It was carried out by four Opus agents in one shared worktree (`.worktrees/node-dead-code`, branch `chore/node-dead-code`), each editing only its own directories: pod; network; dashboard, update and storage; p2p and sync. One of them was the only agent that ran cargo and committed. The classes: dead code is removed; test-only code goes behind `cfg(test)`; code flagged but needed gets the real fix with no wire change; code in progress keeps `expect(dead_code)` with a reason and a TODO citing a document that exists and names the behaviour; anything else is removed, and each removed item that looked like an intended feature is listed for the steward.

Two rulings between 15:38Z and 15:46Z. On citations: a row of the hub-boundaries design (`genesis/docs/content/elohim-protocol/architecture/2026-05-02-elohim-hub-boundaries-design.md`, the table "What is hub-shape today vs not") is a valid citation for an unused item that is the behaviour its row names; such an item keeps `expect(dead_code)` with the row as its reason and one TODO per file; incidental unused helpers are removed; a module with no row needs its own citation; when unsure, keep and list. That overturned the first network result, which had removed all 23 items, the registration flow and bootstrap client among them. And `storage/reach.rs` is restored and kept, because backlog row `reach-vocabulary-frontend-strand` and the reach ontology spec cite it. The orchestrator flagged to the steward that the design is seven months old with no claimed commitment for the hub refactor, so a stricter reading of "valid follow-up" would remove most of the kept scaffold.

Round 1, seven commits from `3fb43930bc` to `7e0afbe706`. Suppression counts by directory, from each commit's message:

| directory | commit | suppressions | removed | test-gated | real fix | kept |
|---|---|---|---|---|---|---|
| dashboard | `3fb43930bc` | 14 to 12 | 2 | 0 | 1 (`RejectRequest.reason` dropped) | 12, the dashboard row |
| network | `6de1fa11b0` | 23 to 16 | 5 incidental accessors | 0 | 0 | 16, three rows |
| p2p | `c2801461f5` | 12 to 2 | 9 (`SHARD_PROTOCOL`, four forwarded event variants, unread fields) | 0 | 0 | 2, the p2p row |
| pod | `a8af5a018f` | 45 to 42 | 7 | 0 | 1 (a variant renamed, serde tag kept) | 42, the pod row |
| storage | `813f6ab9d9` | 5 to 4 | 1 | 0 | 0 | 4 in `reach.rs` |
| sync | `5662aa1158` | 9 to 2 | 3 fields and an empty match arm | 1 (`record_local_change`) | 1 (`Entry::Vacant`) | 1 expect, and `local_position`'s allow |
| update | `7e0afbe706` | 7 to 0 | 7 | 0 | 0 | 0; its backlog row says retire, not repair. The linux-only `libc` dependency goes with `request_restart` |

At `7e0afbe706` the crate's style debt read 110 to 1 (the orchestrator's 17:00Z note). Codex round 1 (`receipts/node-dead-code-review.md`, 16:59): CHANGES REQUESTED on two P1s. Dropping `RejectRequest.reason` let a body with `"reason":123` reach the handler where it had failed deserialization. And dropping the shard and storage-sync response channels in the swarm loop, instead of after the coordinator dequeued them, changed when an unanswered requester sees its failure: a request that had timed out behind slow coordinator work could now fail promptly. Of 31 retained expectations sampled, 17 were citation stretches. It confirmed the outbox and command-receiver defects (rows a and b below) and listed stale lines in `steward/node/CLAUDE.md`.

Round 2, six commits from `cd0ff4424b` to `41495aa447`. Restored: `RejectRequest`'s typed reason check, as an underscore-named, serde-renamed field, with two tests (`cd0ff4424b`); the four event variants, their four forwarding arms and four re-exports as on dev, each variant kept with a reason citing the p2p row (`e8870743fb`); and the coordinator arm that drops storage events, its comment now saying what happens (`f0b85dc1a6`). Removed further: two network impl blocks, six methods (`b6085c6a12`), and in pod everything no document schedules, kept items 42 to 8 with 33 removed and `record` moved to `cfg(test)` (`41495aa447`). The four `reach.rs` reasons now read "planned, not started" (`9eb6a8df2d`). Two consensus items were kept and listed for a ruling.

Codex round 2 (`receipts/node-dead-code-review2.md`, 17:25): CHANGES REQUESTED on P2 only. Both P1s are resolved, and the forwarding blocks and coordinator arm are byte-identical to dev except the corrected comment. No new runtime or input change in the further removals. Of 45 kept items audited, 35 are supported and 10 are stretches (supported and stretched: p2p 2 and 4, network 8 and 6, pod 8 and 0, sync 1 and 0, dashboard 12 and 0, storage 4 and 0), and the 41 non-storage reasons still claim "in progress", which a cited future-work description does not establish. Keep both consensus items. Stale at `41495aa447`: `steward/node/seam-registry.yaml:45,59,84` and `steward/node/CLAUDE.md` lines 60, 64, 72, 73, 90 and 94. Ruled at 17:52Z: a reason says "planned, not started" with its row unless the document records work under way, and six uncovered registration helpers are removed.

The final state, local branch `chore/node-dead-code` at `d346464749` (the orchestrator's 18:18Z note): 39 suppressions kept, 33 worded "planned, not started" and 6 worded "kept", none "in progress", because no cited document records work under way; the six unreachable registration helpers removed; lint, fmt, tests, the `steward-node` gate and the style gate exit 0. Codex round 3 on `41495aa447..d346464749` (`receipts/node-dead-code-review3.md`, 18:20): CHANGES REQUESTED on one P2, a documentation claim (`steward/node/seam-registry.yaml:84` says `is_approved()` is untested directly, where `consensus.rs:288` asserts it). No P1: the six removed items were unreachable on dev, with no runtime, wire or accepted-input change; 39 reasons checked, none still wrong. `ff602fdf17` (docs(node): seam-registry: is_approved is covered on the Approved case) follows it on the branch. The branch was rebased onto `67ad9b340b` and its head before the join was `0964e895b7`; it landed on dev in join 8 (`cbad1bf0ea`, below). Every rust-style run in the four join-8 landing logs prints `[rust-style] steward/node: debt 109 -> 0, strict files 0, touched`, against the baseline `67ad9b340b`.

The orchestrator's observation on the rule itself: RS-GOV-04 counts a suppression with a reason as paid, which rewards explaining dead code over removing it. A rule change in `genesis/orchestrator/rust-style` is owed after this cleanup shows the cost.

### Ethosengine's two device reds

The berth `guest_uid` red took four rulings. `berth_test.py` `test_guest_uid_meeting_the_hosts_root_owned_lock` runs berth as uid 65534, and a read on the way to the lock goes through Git packs at mode 0600 (22 on Ethosengine; Shem has 11 at 0600 and 11 at 0444 and passes by which pack holds the object). Ethosengine asked to chmod, was refused on its device and stopped. The first ruling (berth note #6215, 12:24:38Z) had berth degrade the read; its correction (#6216, 12:26:55Z), after Ethosengine reported the read is security-relevant (`bin/berth` `resolve_policy` checks the worktree's pool policy against the object store), accepted testing the store lock before the policy refusal. Codex held that twice (`receipts/device-reds-review.md`, 14:22; `receipts/device-reds-review2.md`, 15:10): the narrowed path from exit 3 to exit 4 still let the mesh test, start and recovery recipes and `lsp-flycheck` proceed where exit 3 had stopped them, on errors that do not prove the policy objects unreadable. Ruling 4 replaced the first three, which the orchestrator called its own: berth's exit precedence is not changed, a policy the caller cannot read refuses with exit 3, fail closed, and the test is fixed instead, with a hermetic fixture store the guest can read and a test pinning exit 3 for one it cannot. `bin/berth` stays byte-identical to dev. The brit gap: a fetch by brit 0.3.20 writes packs at mode 0600 under umask 0022, where stock tooling writes 0444; it goes to the brit lane. Its other red, the `orchestrator` "add dispatches" test, was a fixture shadowed by a real `pnpm` that `pre-push.bash` puts first on PATH through `PNPM_HOME`; its fix rides the same ref, passed by Codex twice. Both hashes the notes give exist, with the same subject (test(prepush): the fixture's stub pnpm is not shadowed by a device PNPM_HOME): `ab2f096d8` on `self/device-reds-a`, and `e219094bd3` on `origin/self/device-reds-a3`, the ref ruling 4 names.

### Read-selection, the follow-up

The follow-up on `test/read-select-followup` began from a defect the writing agent found: under `GATE_READ_SELECT=shadow` or `add`, a selector process that fails at the node level turns a push red where `off` passes (`.husky/pre-push.bash:2274`, `:2300`, `:2326`; a probe on a copy of the `prepush-self` fixture gave off exit 0, shadow exit 1, add exit 1). Ruled: fall back whole, with one stderr line and the selection as off.

| round | head | receipt | verdict | what it held |
|---|---|---|---|---|
| 1 | `1daa15176f` | `read-select-followup-review.md`, 14:21 | CHANGES REQUESTED | P1: selector stdout accepted by shape, so exit-zero garbage reaches `--target` and throws. P1: valid additions fall through the early returns into preflight and the compose check, which can refuse a push off passes |
| 2 | `69610a17c8` | `read-select-followup-review2.md`, 14:53 | CHANGES REQUESTED | the first P1 closed. P1: the early-return boundary is still broken (preflight re-entered, attested-submodule requirements changed, a busy slot refuses as NOT RUN). P1: ordinary hand-overs still take additions |
| 3 | `be0e2f74f4` | `read-select-followup-review3.md`, 15:50 | CHANGES REQUESTED | P1: `FOCUSED_ONLY` is read uninitialized (`pre-push.bash:2382`), so an exported value skips ordinary selection even with the mode off. P1: the selector and `--list` run with no deadline and no output bound. P1: an overflowing terminator count makes the comparison error, which the condition reads as false. All 80 pins match |

After round 1 the orchestrator ruled that shadow discards selector stdout and that add takes additions only when complete and registered, and that an addition runs only its own gates. After round 2 it replaced the second rule, which this hook cannot hold, with union semantics: under add a push behaves exactly as an off push whose ordinary selection had included the added names, merged at one point before any early return, and a test proves the equivalence for an all-ignored range, an ordinary range and a hand-over. The default stays `off`, as the author and Codex both advised: common files each add `eprfs` alone (about 40 min at p90; worst case two gates, 2,537 s), an added gate's red reds the push, and the witness is lexical. It reopens on cross-device runs that show useful detections, acceptable added latency and no refusal outside an added gate. No ruling on round 3 was in the flow notes when this was drafted.

### Findings

**A. A lander and a carrier can compute different native keys for one commit** (Codex, `receipts/f3-source-modes-review.md`, 16:25Z; production). The lander hook inherits the shell (`.husky/pre-push.bash:2983`) and `gate-source-state.mjs:33` forwarded `EPR_FOLLOW_SIBLING`, which selects the peer-first source mode in `epr` (`epr-cli/src/bin.rs:305`); the carrier's watcher passes a closed allowlist that excludes it (`held-tool-watch:3538`, enforced at 5736). The carried path declines the mismatch before launch (`held-tool-watch:5105`), so on a device that exports the variable a carry never happens, and nothing at the lander says why. Ruled at 17:25Z, option (a): a gate key is a function of the tree and never of a device's mode switch, so the keying read stops forwarding the variable, and only devices that export it re-key. A full allowlist for that read is a named residual. It is `bafe1da159` on `feat/tree-env-closed` (the envelope station, below).

**B. A renewed carry grant does not re-arm a declared watcher** (Ethosengine, 16:41Z). The watcher stays declared with the grant it was declared with; after that grant expires it refuses and exits at each start, and the renewed grant reaches no declaration. Today's cure is the runbook redeclare, by the agent. Owed: renewal reaches the declared watcher without a redeclare, and the lander is told when no admitted watcher is live. Backlog row 222.

**C. Most `hc-*` shell tests ran under no gate** (Codex, `receipts/hc-shell-diagnostics-review2.md`, 16:48Z). `genesis/orchestrator/suite-reads.json:124` listed three of the tests under `app/elohim-app/scripts/__tests__` for `orchestrator-tree`. The ThinkPad found six of the others red on dev `af0363ba14` on its device: join-alpha compared one launch site to an expected two, orphan-guard expected old remediation text, conductor-restart failed on a multicall `awk`, storage-lifetime missed an unused Mongo setting and raced a pid file, and lamad-readiness raced a one-second wall clock. Two are device-independent, so a green dev never established that these tests pass. It is the same class as the Cargo selection gap: a test exists, nothing runs it, and nothing says so. The ruling and round 3 are in the ThinkPad's table above.

**D. Seven packages have tests that no gate runs** (measured by the ThinkPad at 17:22Z, reworking the Cargo coverage check). Of 99 Cargo manifests outside submodules: `bridges/did` `did-bridge` and `did-tests`, `bridges/valueflows` `valueflows-tests`, `crates/doorway-client`, `elohim/elohim-render` (11 render tests), `elohim/elohim-agent/gate-client` (9), and the infrastructure DNA zome. Ruled: the check lists them as explicit debt, each with what runs it today, and an entry fails as stale once a gate owns its package; no new gate or CI dispatch rides that ref. The helper rule, without import parsing: top-level files under a package's tests directory are targets owned by the gate that runs them; files in directories below are helpers owned by every gate that runs any target of the package; a top-level sibling included by a `mod` declaration is a stated limit. Any further Edge manifest input is a separate child ref on the approved `1f703ba095`. Backlog row 221.

**E. An empty `/tmp/.git` turned three tree tests red** (Shem). At 16:56:20Z an empty root-owned `/tmp/.git` appeared on Shem, `/tmp` read as a repository, and three `orchestrator-tree` tests failed: `gate-bootstrap-inventory.test:244`, `gate-machinery-coverage.test:96` and `gate-x2b-lander.test:662`. The orchestrator removed the empty directory at about 17:17Z. The cause is not confirmed; the known cause in this workspace is a Codex sandboxed write leg binding `/tmp`. Ruled at 17:25Z: the tree run gets a private per-run temporary directory outside `/tmp` and outside every checkout, unkeyed. It is `4f35b499a5` on `feat/tree-env-closed`.

**F. A docs ref built from Shem's stale main checkout** (reported by the orchestrator). A Codex session of the steward's (berth session `01a24c47` on Shem), implementing an `eprfs` refinement (an on-demand content-addressed view), published `origin/self/on-demand-source-20261206` = `537873b2b4`: four documentation commits, 213 added lines in four files, selecting `eprfs-live-corpus` only. Its worktree was based on `bbedd502b4`, the main checkout of Shem, 181 commits behind dev `af0363ba14`. The orchestrator will replay the four commits onto dev at the join after trial 10, and has asked the lane to re-check its claims against `origin/dev`. The orchestrator counts this as the second cost of that stale checkout in this sprint. The fast-forward of that checkout waits on the steward. At 17:25Z the orchestrator had asked the session (household notes 6306 to 6308, and `notes/to-codex-eprfs-lane.md`) to moor, to publish as a self ref, not to push `eprfs` changes to dev while trial 10 carries the `eprfs` gate, and to say whether it moves an Edge image key.

The lane then reconciled. `origin/self/on-demand-source-current-20261206` = `9ddab0196a`, based on `af0363ba14`, replaces the stale ref: the four earlier commits replayed as `6dc9625277`, `614df5abc9`, `96f785d087` and `b599ba418d`, and a fifth, `9ddab0196a` (docs(ci): reconcile source delivery plans with current carry and admission), adds `dev-reconciliation.md`; five files, 229 added lines against `af0363ba14`. Re-checking its reviews against dev at 17:36Z, it found two things the orchestrator recorded. A carry grant binds a runner, projects and a time window and does not bind source read rights, so a gate run from an on-demand source view needs a separate grant binding the source descriptor, the view and the recipient; the carry grant is not widened to cover it. Adopted by the orchestrator (the envelope station, below). And the gate to enrol for a mounted run is `orchestrator`, the named suite, which owns the pipeline registry and the discovered Ark manifest and is the only gate with a source-view shadow; that is the half Ethosengine is designing as the envelope's second rung, so the two lanes meet there.

**G. Two tests read shared host state and fail under load** (the ThinkPad, 17:40Z to 17:54Z, in full gate runs under an 8-core load, on code its refs do not touch). `prepush-landing.test.mjs:274`, the lease-release fixture, times out its poll in the full named gate and passes alone and on retry. `gate-recipe-key.test.mjs:887` snapshots every `gate-recipe-dump` entry in the host temporary directory before and after a 300 ms fixture, so a concurrent command that creates one in that window fails it; it passes with a private temporary directory. The second is cured for `orchestrator-tree` by the first envelope slice's private per-run temporary directory, and both are evidence for the rule ruled at 17:52Z that a gated test reads no host state. Backlog row 223.

Smaller findings in the window:

- A `berth say` note over 1,000 characters reaches its addressee cut, with an ordinary receipt to the sender. Ethosengine received ruling #6226 only through its P1, and the ThinkPad a third of its brief #6222; both were resent in parts (#6227 to #6232). Berth should refuse or warn at send. The Codex lane's fix, `origin/self/berth-say-bounds` `73dadacc7a`: an Opus review APPROVED it; the preview cut is 600 code points and the size refusal 64 KiB. Two follow-ups were asked: a total retry under 20 s against the carrier's 30 s kill, and a test just under the size limit.
- Under load 24 to 30 on Shem, `berth say` failed three times with `the note record did not reach this device channel store`, because `epr flow note` took about 7 s; a retry after shedding a duplicate lint run went through. Berth should wait longer or queue.
- A change under `steward/node/tests/` selected `address-profile-lint` and `rust-style` but not the `steward-node` gate, whose inputs are the `cargo-build-steward` step sources. `self/cargo-test-selection` adds `steward/node/tests/**` as a gate-only input, with no CI dispatch.
- Three defects in live `steward/node` code, confirmed by Codex and not fixed by the cleanup: backlog rows `steward-node-sync-outbox-grows-without-bound`, `steward-node-swarm-command-receiver-dropped` and `steward-node-registered-protocols-never-answered`. The cleanup's agents also noted that `DiscoveryService` may duplicate discovery that lives in the p2p swarm.

### What is owed next

- Trial 10 is on dev, and the F3b `steward-node` gate has its first carried run. Shem's own `orchestrator` reuse stays blocked by Ethosengine's red on that gate.
- The roll batch, NOT READY: the digest script's two P1 gaps and the warning reader's `--sources` call (the ThinkPad's child ref); the scope stated to the steward; full final-head gates, key parity and the live pin reconciliation; then the steward's word for a second fleet roll. `self/edge-cargo-test-selection` and `self/edge-cargo-test-helpers` ride it, and the join deletes the Cargo coverage check's pending rows.
- ThinkPad: rung 4 reworked to the 17:52Z ruling; the Cargo coverage check to the 17:52Z ruling; `self/hc-shell-diagnostics` to the 17:52Z ruling. `self/f3-source-modes` is approved and joins.
- `feat/tree-env-closed`: its four P1s, as adopted at 17:52Z (the envelope station, below).
- `chore/node-dead-code`: a check of `ff602fdf17` against round 3's P2, then its landing. Then the RS-GOV-04 rule change.
- Read-selection: round 3's three P1s; the default stays `off`.
- Ethosengine: the guest-uid test under ruling 4; the brit pack-mode gap to the brit lane; F1's recorded unattended recovery.
- Finding B, renewal that reaches a declared watcher, finding D, the seven ungated packages, and finding G, the two tests that read host state (backlog rows 221 to 223). `origin/self/berth-say-bounds` and its two follow-ups.
- `origin/self/on-demand-source-current-20261206` (`9ddab0196a`), replayed onto dev after trial 10 in place of the stale ref.
- An experience story for the team rung of the envelope station (below), under the story floor, owed by the orchestrator's 16:15Z note.
- Waiting on the steward: the second `[edge:roll]` word; whether `GATE_CARRY_ADMIT` leaves `shadow`; a separate Jenkins job for rung 4, if he overrules the inline stage; the fast-forward of Shem's main checkout; a carry grant for the ThinkPad; acceptance of the ticked stations.

## The envelope station

A station opened on 2026-12-06 by the steward's direction. It is not one of the seven implementation steps above, and nothing in it is ticked.

### The problem: reds that belong to a device

On 2026-12-06 seven gate reds or key differences came from the host a gate ran on, not from the commit it judged. A read-only Opus pass mapped them against the code at dev `af0363ba14` (`genesis/local-dev/carry-1203/drafts/envelope-mapping.md` on Shem, untracked):

| # | leak | the layer that let it through | what today's Task envelope would have done |
|---|---|---|---|
| 1 | the ThinkPad exports `EPR_FOLLOW_SIBLING=1`: two native keys for one commit | `gateChildEnv`, then the tree half's environment (`suite-run.mjs:330-335`) | nothing (it would prevent it only with `GATE_TASK` on for `orchestrator-tree`, off by default) |
| 2 | the ThinkPad's AppArmor blocks `agentic-shift` | the host kernel | nothing; nothing detects it |
| 3 | the device head `epr` behind dev | `TASK_ENV` passes `EPR_BIN`; PATH survives | nothing; the head is in the key, so a key difference, not a refusal |
| 4 | a guest uid cannot read packs at mode 0600 | host uid and file modes | nothing; no uid is declared |
| 5 | `PNPM_HOME` shadows a fixture's stub | `.husky/pre-push.bash:355-356` puts a device path first on PATH | nothing; closing the environment alone would not stop it |
| 6 | a lint run on toolchain 1.99.0 where the gate pins 1.100.0 | outside any gate | nothing; a gate run pins or refuses |
| 7 | a Jenkins runner key against a device key (node v24.23.0 against v24.21.0) | the runner's node version, which is in the key | records it only |

The pieces of an envelope exist and are not joined. The `orchestrator` named half already runs under an environment allowlist with a view materialised from objects (`suite-run.mjs:111-133`). The carry watcher passes a closed allowlist (`held-tool-watch:3538-3597`). ark has a whole-tree mode that restores the input from a CID, refuses on an inventory difference and requires an explicit PATH and HOME (`elohim/ark/cli/src/task_native.rs:96-341`), and the gate does not use it (`gate-task.mjs:170,192` runs `--spec`/`--material` only). The ark envelope itself is resource numbers, "a declaration, not enforcement" (`elohim/ark/core/src/manifest.rs:133-152`), at isolation level `None`. `gateChildEnv` is a denylist over a copy of the ambient environment (`gate-runner.mjs:648-663`), and the F3b inventory says of itself that it is not a closed allow-list. In neither the key nor the envelope, the worse case, because two devices then hold the same key for different results: PATH tools other than `rustc` and `node`, `pnpm`, uid, umask and file modes, kernel security policy, reads by absolute path, and HOME dotfiles in the tree half.

### The steward's direction

The steward, in three messages on 2026-12-06, as the orchestrator's record of them quotes him:

- On the day's device reds, the deeper fix is "our p2p compute envelopes, virtualization, like containers.. the runtime is packaged to drive consistency and clarity of gaps over the diversity of hardware".
- Setting up Eclipse Che locally needed keycloak, openbao and cert-manager to run one workspace, and even then the RBAC to orchestrate containers from the devspace "assumes authority is centralized outside the devspace"; our envelopes, with EPR grants and the local-first and p2p-native approaches, should make those capabilities and their management "collaborative, distributed, intimately useful and fun, but pro-social over the p2p plane".
- He is demonstrating a whole cluster locally to make the case to a team that could graduate the pattern into team-managed compute: "epr/epr-rea/eprfs should make that graduation to community an gradual reach curve of trust, care, and accountable collaboration.. hyperscale powers brought to p2p".

### The orchestrator's reading: one primitive up a reach curve

What follows is the orchestrator's reading of those words (its flow notes of about 16:10Z and 16:15Z), not the steward's. The envelope station is one primitive carried up a reach curve, never a different system for each scale. The primitive is three things: a declared envelope (what a run needs, by content), a grant (who may run it for whom, signed, expiring, bounded), and a verdict that is an attestation with its accounting.

| rung | who takes part | what exists today | what does not |
|---|---|---|---|
| 1. one device | one device of one human | gates, the device key, the bin store; the first slice below, on a branch | an enforced envelope: isolation is `None` |
| 2. a household | several devices of one human | the carry grant, live; trial 10 in flight under it | renewal that reaches a declared watcher (finding B above) |
| 3. a sponsored runner | a CI runner as a service agent | `specs/2026-12-05-jenkins-sponsored-carry.md`, Draft: a runner is a service agent with its own key under an expiring steward grant naming sponsor, refs, gates and compute limits, and two runners under one sponsor are zero independent witnesses; rung 4's shadow stage, in review | an accepted design; the grade reading lists a sponsored runner's result apart and counts it zero |
| 4. a team | a collective | nothing | the design. The grantor becomes a collective, so the grant needs a charter that says who may issue, bound and revoke it, and pooled team compute is a commons to be read through the commons design gate before any mechanism |
| 5. a community | many collectives | nothing | the design; reach is earned rung by rung |

What more trust buys at each rung is already written as a proposal in the graded policy (`specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md`, section 5): an own green, an admitted sibling's green, a carrier's green under grant, N independent executions.

### Constraints, as ruled

Ruled by the orchestrator at about 16:10Z and 16:15Z:

- Authority for an envelope starts at the device and nests downward by grant. No step of declaring, starting, bounding or accounting an envelope may require an identity provider, a secret store, a certificate issuer or a cluster role that lives outside the devices taking part. This is already the sealed shape of the tevah design (`specs/2026-09-02-compute-envelope-tevah-design.md`): decision 3 (the parent role is sufficient; isolation and quota are drivers with a witnessed effective tier; an OCI runtime or podman as the primitive was rejected), decision 19 (guests fail closed below Enforced), and section 4 (a Che or lvi devspace is a guest sub-envelope under a `quota`, `ttl`, `bounded_by` triple). The carry grant is its first live instance: one device runs another device's gate under the steward's signed grant with no cluster in the path.
- Each envelope slice must pass the local-first test: satisfiable by one device with nobody else present. A second device adds capacity and witness, never a precondition.
- The envelope declaration and the grant check name a signer and a scope, and never assume the steward's own device or a single human. Accounting of the compute given is recorded as REA from the first rung, in-kind compute included.
- An envelope failure may fall back only to an executor that satisfies the same contract and key; otherwise the gate says what to provision, or which admissible sibling verdict stands. It never silently becomes a weaker run.
- The runtime contract is bound into gate evidence, because reuse is decided before a Task is prepared (`gate-runner.mjs:2192`). Per-run paths in the Task environment are templated, not keyed. Tools are named by bin-store CID where one exists; a version range is an admission rule, never proof that two verdicts are equivalent.
- A gate run from a mounted, on-demand source view needs its own grant, binding the source descriptor, the view and the recipient. A carry grant binds a runner, projects and a time window and no source read rights, and it is not widened to cover them. Found by the steward's Codex lane on re-checking its reviews against dev at 17:36Z; adopted by the orchestrator.
- The plan carries this sentence, as ruled: "this slice enforces initial environment construction and input-integrity checks, tool versions describe observed executables, and same-uid execution at isolation None provides no filesystem, network or resource sandbox."

### The first slice: the tree half's environment, closed

The mapping proposed running the `orchestrator` named half through ark's whole-tree mode. Codex challenged it (`receipts/envelope-slice-challenge.md`, 16:07Z) with WRONG FIRST SLICE: it verified all five load-bearing claims of the mapping, but that slice catches none of the seven leaks outright, its source candidate omits the installed modules and repository metadata the builder needs, its temporary object store is deleted, and NOT RUN can strand a device. Ruled: the first slice is the tree half. The `orchestrator-tree` gate gets a declared, closed environment, constructed once and used identically for keying and for execution (`suite-run.mjs` `treeEnv` inherited the caller's environment at `:330`); what the tree half legitimately needs is declared by name; an undeclared variable is absent; a declared tool that is missing is a named refusal.

As built on the local branch `feat/tree-env-closed`, five commits, oldest first:

- `f19f739fc4` feat(gate): orchestrator-tree runs in a declared, closed envelope. The tree half's environment is declared by name in `suite-reads.json` `treeEnv` and constructed once by `suite-env.mjs`, which the named half's `namedEnv` now shares. `gateChildEnv` starts `orchestrator-tree` from it, so the gate's key, its run and its after-read see the same values; every other gate is unchanged. PATH is node's directory, a private directory with one link per declared tool, then `/usr/local/bin:/usr/bin:/bin`. Every undeclared variable is absent, mode switches included (`EPR_FOLLOW_SIBLING`, `PNPM_HOME`, `JENKINS_URL`, `XDG_*`). Path values never enter the key; HOME and the tool homes are keyed by presence only. An envelope that cannot be built prints one line, `envelope cannot be satisfied on this device: <what> (<cure>)`, and the gate is NOT RUN with exit 73: pre-push refuses the push and records nothing, and nothing falls back to the caller's environment. Its stated residual: HOME passes through, so dotfiles are reachable.
- `dc5e71cd26` fix(gate): `suite-env.mjs` is gate governance, so a sibling verdict cannot judge a change to it; the E11 fixture declares its envelope.
- `57e5c4ab79` fix(gate): an unset `EPR_BIN` stays unset, so `orchestrator-tree` tests its own `epr`. The first commit had filled it with the device head, which skipped the recipe's own build of the tree's `epr`. Ruled at 17:25Z, taking the building agent's finding in place of the orchestrator's earlier amendment: an unset `EPR_BIN` keys as tree-built, a set one keys by the identity of the file it names, and a set value that is not an executable file is NOT RUN with exit 73.
- `bafe1da159` fix(gate): the native keying read never forwards `EPR_FOLLOW_SIBLING` (finding A above, ruling (a)). It re-keys every native-closure gate on devices whose shell exports the variable, onto the closure every other device and the carrier already key. Residual: every other variable still reaches that read.
- `4f35b499a5` feat(gate): the tree run gets its own `TMPDIR` under `/var/tmp` (finding E above): one directory per run, `/var/tmp/gt-XXXXXX`, refused when any directory above it holds a `.git`, removed when the runner exits, unkeyed.

Each commit moves a pin in `gate-bootstrap-inventory.json`. Of the seven leaks, Codex's challenge says the tree-half slice targets leak 1: an undeclared variable no longer reaches the tree half's key or run.

The review. Codex reviewed `4f35b499` read-only (`receipts/tree-env-review.md`, 17:39): CHANGES REQUESTED, MUST NOT LAND YET, on four P1s.

- Unkeyed runtime inputs. The key holds declared tools' names, node's version, fixed values, presence flags and the `epr` identity, not declared tools' bytes or dependencies, so different `pnpm` or `just` binaries can share a verdict; HOME and store presence is unsound, because `.npmrc`, Cargo configuration, installed toolchains and store contents affect results. PATH keeps node's directory, which also exposes `npm`, `npx`, `just`, `sccache` and other tools, and `/usr/local/bin:/usr/bin:/bin`.
- Task contract drift. With `GATE_TASK=on`, the Task environment drops `TMPDIR`, `TZ`, the envelope marker and the slot token, so it is not the same contract.
- NOT RUN misclassification. `gate-runner.mjs` defers and emits an exit-zero verdict and cycle information before it checks the envelope refusal, and the early refusal omits the carry stage, so the carry watcher would read it as a veto and record it.
- Temporary-state races. The sweep deletes every old `gt-*` entry without an ownership or liveness check, so a live run's directory can qualify; a hash cache in shared temp trusts predictable JSON and writes a predictable pid filename without exclusive or no-follow creation.

Codex also found the source read not mode-independent beyond `EPR_FOLLOW_SIBLING` (`EPR_BIN`, `PATH`, homes, stores and Cargo and Git settings still influence it), a test that accepts two unavailable keys as equal, and the three earlier-red executions unverified. All 81 pinned hashes match. No tests or gates ran in the review.

Ruled by the orchestrator at 17:52Z, all four P1s adopted. The envelope check runs before deferral and before any verdict line, and on a carrier an unsatisfied envelope is a decline, not a recorded veto. The Task path hands a declared project the identical environment, or is refused for it. No wildcard of caller gate switches reaches the tests stage. Declared tools enter the key by bin-store CID or reported version. No cross-run hash cache in shared temp, and the sweep removes only directories whose recorded owner process is dead.

The slice's stated residuals, as ruled: system tool bytes, the home directory and store contents stay outside the key, and the home directory and the system tool directories (`/usr/local/bin:/usr/bin:/bin`) stay reachable from the run; the run is the same user as the caller, at isolation None, with no sandbox. A private home is the next slice.

The final state. The rework went in three more commits: `40dd146874` (the tree envelope refuses first, keys its tools, names its passed variables and owns its temp), `65597cc4af` (a late envelope refusal is NOT RUN, tools key by a declared version token, the sweep needs proof) and `d0c6ddec9a` (the renderer's stand-in tools answer `--version` as the real tools do). Codex round 2 on `40dd146874` (`receipts/tree-env-review2.md`) held three narrower P1s: late refusals becoming verdicts, volatile version keys, and the sweep removing a live owner's directory after an unreadable process state. Round 3 on `40dd146874..d0c6ddec9a` (`receipts/tree-env-review3.md`): APPROVED, MAY LAND, no blocking items; a returned 73 becomes no green, reuse or CI deferral; all 81 pins and modes match the committed bytes; two P2s (backlog row 227). Shem's flow store holds green verdicts for both gates at `d0c6ddec9a`: `orchestrator` 189 s (observed 20:19:48Z) and 219 s (20:29:27Z), `orchestrator-tree` 302 s (20:25:08Z) and 326 s (20:35:14Z). The ref is published as `origin/self/tree-env-closed` and rides the gate-machinery join; it is not on dev.

Stated residuals at `d0c6ddec9a`, from its commits and the review: the home directory and the system tool directories stay reachable, and system tool bytes and store contents stay outside the key; the run is the caller's user at isolation None, with no sandbox; a tool enters the key only as a declared version token, and a tool with no pattern, no match or no plain token refuses as NOT RUN; candidate code of a declared project that exits 73 turns its own red into a carrier's decline, which publishes nothing, and the lander runs the gate itself; a sweep keeps any directory whose owner's process state it cannot read.

### The next rung: whole-tree execution with a packaged runtime

The orchestrator's ruling names the next rungs in order: whole-tree named execution with a packaged runtime, which needs a complete durable closure and an execution adapter; then enforced guest execution through the tevah driver (bubblewrap plus cgroups, rootless), which is where confinement of host access first becomes real. The first of those is a design lane on Ethosengine. It consumes the on-demand source plan, `genesis/docs/superpowers/plans/2026-12-06-on-demand-source-and-shared-builds-plan.md`, which is not on dev: it is on `origin/self/on-demand-source-current-20261206` (`9ddab0196a`, finding F above; this branch carries its five commits), whose commits specify the source, the carried gate and the cache proofs and require complete producer custody before lazy access. That lane names `orchestrator`, the named suite, as the gate to enrol for a mounted run: it owns the pipeline registry and the discovered Ark manifest and is the only gate with a source-view shadow. That is the half this rung is about, so the two lanes meet there, and the first slice's environment discipline carries into that enrolment.

### The team rung is not designed here

The team rung is not designed in this plan. Its grantor is a collective, and the charter that says who may issue, bound and revoke a team's grant, and how pooled compute is held in common, is the steward's and the team's to write. This plan records only the constraint above, that every slice's envelope declaration and grant check name a signer and a scope and assume neither the steward's own device nor a single human, so that rung can be reached without replacing what the device and household rungs build. An experience story for that rung is owed, under the story floor.

### The device's limit, sensed once: a sprint of four slices, opened 2026-12-12

Opened by the steward on 2026-12-12. Slices S1 to S4 below deliver three unstarted stations of the epic (`genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md`): F4-capacity-sensed, F4-capacity-offered and F4-limits-answerable, and one admission answer that the epic's market table lists as missing ("not yet one admission answer"). Nothing in it is ticked. The slice before them, S0, is this text, the spec clarification, the habit and the story.

**Why.** Four findings of 2026-12-12 meet in one gap.

- Three shem-only guards (ram-guard, io-guard, durability-guard) were registered in the shared `.claude/settings.json` and crashed on every device without `/projects`. That is an eighth leak of the same kind as the seven in the table above, recorded in backlog `steward-device-arrival-open-items` row 253: a fix local to one peer that leaked everywhere because it named context that should not have travelled with the repository. The stopgap moves them to shem's local settings. The durable fix is that sensing and bounding resources belong to the envelope a run executes in, and that the device declares it.
- ark records an envelope and enforces nothing: "Declaration is not enforcement" (`elohim/ark/core/src/manifest.rs:129`), and `EffectiveTier` is fixed at `None`.
- Three tools sense memory three ways and disagree inside a pod: ram-guard reads its own cgroup leaf, `epr device` capacity reads the host's `/proc/meminfo`, and elohim-storage reads the cgroup root.
- Admission is ad hoc. It is seat counts, then ram-guard state, then io-guard state. Nothing compares what a run needs with what the device has.

**Order, and the reason for it: sense, declare a share, admit by requests, enforce with an honest tier.** Sensing comes first because every later step sizes by it and it ends the three readers disagreeing. The declared share follows because it is cheap and admission needs something to measure against. Admission comes before enforcement because it refuses before a run starts, which is what both a peer offering capacity and a thin peer asking for a build need first; today the seat hook counts processes and ram-guard sheds after the fact. Enforcement is last because it is the only slice that needs privilege on the device. This is the order the steward's orchestrator-peer ranked for the epic, and it differs from the tevah spec's sequence, which puts PID 1 (its S2) and quota (its S3) first.

| slice | what it delivers | epic station |
|---|---|---|
| S1 | One limit chain per device, sensed once: the hard limit as the kernel reports it, each enclosing virtual boundary, and per resource the governing limit and who enforces it. `epr device` capacity prints it. | F4-capacity-sensed |
| S2 | The device declares a share of its governing limit that it offers to carried work, and whether it is always on or sometimes on. Offered capacity fills the manifest envelope and the placement posture. | F4-capacity-offered |
| S3 | One admission answer: a run's requests are compared with the offer before it starts, and a refusal names whose limit it honoured. | not a named epic station; the market table's missing "one admission answer" |
| S4 | ark enforces the bound where it can and says honestly which tier it achieved. A run that exceeds its bound is stopped and the stop is witnessed, naming the runner and its steward. | F4-limits-answerable |

**First consumer.** The orchestrator gate Task, which runs through `ark task run` on every push on each device. Today it sends no envelope; after S3 it declares its requests, and a request larger than the offer is refused before it starts with the cure line the Task interrupt already prints. A carried gate and a Jenkins pod reuse the same answer afterwards.

**The design-gate result** (the `p2p-design-gate` skill, run 2026-12-12; nothing here is notarized):

- *The limit chain* is ephemeral and device-private. It is rebuilt by sensing, never persisted, and never crosses to a peer: its cgroup paths carry a user id and session names.
- *The device declaration* (the share, and availability) is private to the device. It is one file in the device's config directory, beside `build-role.json`, written only by the device's own `epr device` verb. Only its effect crosses, as offered capacity in the placement posture.
- *`admit(offered, in_use, request)`* is a pure decision point, registered in `elohim/ark/seam-registry.yaml`. One function computes both the offer and the admission answer. Four rules bind it:
  - An unknown limit stays unknown. The device's own work is admitted and marked unsized; carried work is refused.
  - A request reserves nothing.
  - An outer enforcer's limit is honoured as governing, and the tier then reads Delegated.
  - Every refusal names the owner of the limit it honoured. With no share declared, nothing is offered to carried work, and the device's own work still runs.

**Out of scope.** PID 1 (tevah's S2), the sandbox driver, `io.max` (which needs root), reading the limit back from Kubernetes, F4-node-carries (a cluster node enrolling as a device and carrying), and the team rung. ram-guard and io-guard keep running for processes ark does not own.

**The steward's two rulings of 2026-12-12.**

1. The Thinkpad workspace builds the whole sprint if it starts from a clean checkout and enough free space; building by strength, with stable devices building and the Thinkpad drawing artifacts, is the fallback.
2. A sometimes-on device is held to advisory acknowledgement: only always-on devices must acknowledge a lane claim, and a sometimes-on device still exchanges and is told, but its silence or stall never blocks a sibling. This is ruled and not built here. Building it must come from a designed peer-to-peer presence API, and that design is outside this sprint. S2 only declares availability locally, so the presence design has a declared fact to read; the lease view and the roster are not touched, and until the presence API exists a stalled Thinkpad daemon is cured as today, by restarting the supervised `steward-peer`.

The story is `genesis/a2o/features/devflow/device-answers-to-one-limit.feature`; the habit is `device-answers-to-one-limit` in `elohim/eprfs/.epr-meta/`, declared `unwired`. S4 amends the invariant of `device-supervises-its-manifest`, which says supervision "enforces no resource bounds".

## Join 8, the landing lane and the closing rulings, 2026-12-06 (18:22Z to 21:31Z)

Sources: the flow notes on this gap from 18:22Z onward, the receipts under `genesis/local-dev/carry-1203/receipts/`, the four landing logs `genesis/local-dev/carry-1203/logs/land-join8{,b,c,d}.log`, and `.git/landing/settle.log`. Where a note and a log differ, the log's figure is written here.

### The roll batch on a second device

At 18:22Z the orchestrator recorded Ethosengine's own runs (not under the carry grant) on `origin/self/roll-f3b-edge` `b9100cd4e1`: `just gate doorway` exit 0 in 401 s, and `just gate elohim-storage` exit 0 in 2,767 s against a p90 of 1,800 s, with only ts-rs serde-parse warnings. No device-specific red. These are the full `doorway` and `elohim-storage` gates at that head that the Codex review of the batch had listed as missing. The child ref for the digest script's two defects and the warning reader's join moves the head, so both gates are owed again on it (below).

### Join 8: what it carried, and four attempts

Join 8 is dev `cbad1bf0ea0ad01ee6f498feee9c1ceb3cf527c4`, 33 commits on `67ad9b340b`: the `steward/node` lint cleanup, the previous docs round, the on-demand source plan's docs, the berth note-limit fix (`e2e4b0d3f7`, fix(berth): surface note limits and bound busy-store retries) and its re-pin (`cbad1bf0ea`). Each attempt pushed from `.worktrees/carry-integration` with brit and selected nine gates: `cargo-coverage`, `address-profile-lint`, `rust-style`, `eprfs-live-corpus`, `orchestrator`, `agentic-shift`, `orchestrator-tree`, `agentic-tools` and `steward-node`.

| Attempt | Log | Start | Head | Gates | Outcome | End |
|---|---|---|---|---|---|---|
| 1 | `land-join8.log` | 18:40:44Z | `e2e4b0d3f7` (32 commits) | seven green, `steward-node` an own run of 1,390 s; `orchestrator-tree` red (244 s) and `agentic-tools` red (556 s); `PRE-PUSH GATE: FAILED (3017s)` | refused by the hook | `PUSH_EXIT=1` 19:35:15Z |
| 2 | `land-join8b.log` | 19:40:24Z | `cbad1bf0ea` | `ALL CLEAR (1880s)`: `orchestrator-tree` 418 s, `agentic-tools` 642 s; `steward-node` (53 s) and `eprfs-live-corpus` (57 s) reused from Shem's own greens at `e2e4b0d3f` | lane refused after a 698 s wait | `PUSH_EXIT=1` 20:28:12Z; settle `refused claim rc=3` 20:28:11Z |
| 3 | `land-join8c.log` | 20:29:39Z | `cbad1bf0ea` | `ALL CLEAR (1118s)`: `orchestrator` (13 s), `orchestrator-tree` (12 s), `steward-node` and `eprfs-live-corpus` reused from Shem's own greens; `agentic-shift` 358 s, `agentic-tools` 553 s | lane refused after a 693 s wait | `PUSH_EXIT=1` 21:05:01Z; settle `refused claim rc=3` 21:05:01Z |
| 4 | `land-join8d.log` | 21:08:05Z | `cbad1bf0ea` | `ALL CLEAR (1134s)`, the same four reused; `agentic-shift` 345 s, `agentic-tools` 584 s | lane claimed in 9 s; landed | `PUSH_EXIT=0` 21:30:59Z; settle 21:31:04Z `landed dev=cbad1bf0ea0a tool=brit held=10s released=ok` |

The landing log carries 34 `[pre-push]` lines. From the first start to the landing took 2 h 50 min.

Attempt 1 was red from one cause, as the orchestrator read it (note of 19:35Z): the note-limit fix edits two audited bootstrap programs, `.claude/hooks/_observation.py` and `genesis/agentic/bin/berth`, and did not move their sha256 pins in `gate-bootstrap-inventory.json`, so every coverage test named them unaudited. Its review had approved the change without running those two gates. The orchestrator audited the delta (no new import, read or subprocess), re-pinned in `cbad1bf0ea` (chore(gate): re-pin the two berth programs the note-limit fix edits) and started again at 19:40Z.

What each attempt cost, from the logs: attempt 1, 3,017 s of gates and 54 min 31 s of wall clock; attempt 2, 1,880 s of gates and a 698 s wait, 47 min 48 s; attempt 3, 1,118 s of gates and a 693 s wait, 35 min 22 s; attempt 4, 1,134 s of gates, 22 min 54 s. The orchestrator put the first three attempts at about 100 minutes of Shem, which is their gate time (3,017 + 1,880 + 1,118 s = 6,015 s). Five of the nine gates are not enabled for reuse and ran again each time: `cargo-coverage`, `address-profile-lint`, `rust-style`, `agentic-shift` and `agentic-tools`, 991 s together in attempt 3 and 1,001 s in attempt 4.

### The missed carry

Attempt 1 posted a `steward-node` miss. The orchestrator's note of 19:35Z: the carrier's proposal passed 22 of 22 grant checks but was declined as unanswered, because the carrier deferred its acknowledgement 12 minutes to finish its own gates and the window is 120 s (`ACK_WINDOW_S = 120`, `genesis/agentic/bin/held-tool-watch:3563` at dev). The lander printed `[carry] shadow: nothing carried: steward-node: second-seat: builds with an undeclared number of jobs, not 1 (operator)` and, at the gate, `steward-node carry: shadow: no admitted device carries this miss; waited 0s`. Shem ran `steward-node` itself, green in 1,390 s, and attempts 2 to 4 reused that green. A busy carrier has no way to say "later", and the lander learns of the decline only by running the gate (backlog row 225).

### The landing lane

Attempts 2 and 3 passed every gate and were refused at Phase L. Attempt 2's log: `dev-integration: REFUSED — unconfirmed: did:key:z6MkgHjuD5WZ3JFJFv51NZwN61LYaDowFfm3REjiqSuYxMbu — override effective at 2026-12-06T20:24:45Z`, then `waiting 498s`, then `the store lock was busy on renew; retrying (1 of 3)` three times, then `REFUSED: the override did not take effect within 698s (one silent sibling is covered; two are not). Nothing was pushed.` Attempt 3 is the same with the override effective at 21:03:56Z, a 633 s wait and a refusal at 693 s. The device named is the ThinkPad.

The rule as built, as the orchestrator read it (note of 21:08Z; `genesis/agentic/bin/berth` `_settle_steward`; `pool-policy.json` `berth.channel` `confirm_wait_s` 10, `max_skew_s` 30, `fence_margin_s` 30; ttl 600 s): a claim is effective only when every admitted device acknowledges it within 10 s, and the offline override takes effect only ttl plus skew plus margin, 660 s, after the device was last seen. A device that is alive and exchanges every one to two minutes satisfies neither, and each sighting moves the override out. The refusal then says that two silent siblings are not covered, when there was one sibling, alive and slow.

Measurements:

- A probe claim from this session at 21:07Z: REFUSED, unconfirmed; the ThinkPad's head stayed at seq 52861 for 121 s while it acknowledged Shem 129308 against a claim at 129321.
- In attempt 3, the ThinkPad reported folding Shem past the claim's seq at 20:56:24Z, and the read-only check still never read effective. Why is not established.
- The cause, confirmed (the orchestrator's note of 21:31Z): the ThinkPad's peer log read `steward gossip is reachable but mute`, and its heads folded only by the recovery path, about every 180 s. Its own diagnosis, as it reported it: lines 847 and 848 of its `steward-peer.stderr.log`; recovery sweeps every 30 s, a head stale after 90 s and three rejoins before a direct probe, a cadence of about 180 s, outside the 10 s confirmation window.
- At 21:07Z the orchestrator asked the ThinkPad to take its peer daemon down so that it would be plainly silent for 660 s before the claim. The ThinkPad answered that the daemon is shared with other local sessions and asked the steward. At the steward's request it restarted its peer daemon at about 21:21Z and kept it online. A probe claim at 21:24Z confirmed in 12 s, and attempt 4 claimed the lane in 9 s.

Still open: why ordinary gossip went mute on that device; why the 20:56:24Z fold did not make the claim effective; and the lane itself (backlog row 224).

### The closing rulings on the five gate-machinery refs

The rounds in the window, each ruled by the orchestrator:

- Rung 4, round 5 (`origin/self/jenkins-gate-key-shadow` `bdcdd58a0c`, `receipts/rung4-review5.md`, CHANGES REQUESTED, two P1s). Ruled at 19:58Z: cleanup moves inside the shell under its operating-system timer; the stage catches its own Jenkins timeout and ends as success, and rethrows any other interruption so a user abort still aborts; the collector gets a real 60 s deadline of its own; the readers start in one new session, and at the deadline every process of that session is killed, found from `/proc`. Stated residuals: a descendant that starts its own session, and the archive step, which runs on the Jenkins controller outside any timer the stage owns. The ThinkPad also ran a second two-runner key control at `bdcdd58a0`: the collector in 31.18 s, `eprfs` and `orchestrator` byte-identical against an independent reader.
- Cargo coverage round 5 (`origin/self/cargo-test-selection` `5371decb71`) and shell round 4 (`origin/self/hc-shell-diagnostics` `320d163535`), both CHANGES REQUESTED (`receipts/cargo-test-selection-review5.md`, `receipts/hc-shell-diagnostics-review4.md`). Ruled at 20:07Z. Cargo: list the tree of HEAD, not the index; a path at HEAD missing or of another type on disk fails by name, as does a tracked symlink that is a Cargo manifest or under `tests`; bounds raised to 10 s for the listing, 30 s per cargo call and 300 s for the whole, and a deadline exit names what it did not examine. Shell: every `*.test.sh` under the examined roots from the tree of HEAD; the three gated tests that still depended on load or wall-clock time are made independent or leave the gate; each manual exemption says when it is run; absolute executable paths are scanned and each exception declared; a failed tool probe returns 73, not 1.
- The closing rule, the orchestrator's, set at 20:07Z for both: the next review checks that delta only, and a new finding that is not a pass with an uncovered tracked source, or a verdict that depends on host state or time, goes to the backlog instead of another round.
- Rung 4, round 6 (`084a0de7f6`, `receipts/rung4-review6.md`, three P1s). Ruled at 20:24Z. Foreign-timeout swallowing: not taken, because Jenkins marks an interruption non-actual only in the callback of the timeout whose node it names, so an outer timeout reaches the catch still actual and propagates; that holds while the body has no timeout step of its own, and a test asserts it. Recycled-group signalling: taken, narrowly (the leader's start time recorded at spawn; a process at that number with another start time is not signalled; with the leader gone, only groups the `/proc` scan finds in that session; the rescan bounded at 20 passes or 2 s). Readers surviving a collector blocked in synchronous I/O: a stated residual, because the orchestrator agent is a per-build Kubernetes pod.

At 20:43Z the orchestrator closed the five refs:

| Ref | Head | Verdict | Receipt |
|---|---|---|---|
| `test/read-select-followup` | `543030cd60` | Codex APPROVED, no blocking items | `read-select-followup-review4.md` |
| `origin/self/cargo-test-selection` | `0e239b4629` | Codex APPROVED, no blocking items | `cargo-test-selection-review6.md` |
| `feat/tree-env-closed`, published as `origin/self/tree-env-closed` | `d0c6ddec9a` | Codex APPROVED, no blocking items | `tree-env-review3.md` |
| `origin/self/hc-shell-diagnostics` | `f9ecd43799` | approved by the orchestrator's ruling over one remaining Codex item: the two `caller.wait(timeout=5)` calls at `hc-mesh-storage-lifetime.test.sh:86` and `:94` are raised to 60 at the join | `hc-shell-diagnostics-review5.md` (every closing item met) |
| `origin/self/jenkins-gate-key-shadow` | `aa3f736ee1` | approved by the orchestrator's ruling over one remaining Codex item: the gap between the same-pass check and the group signal at `run-key-reader.mjs:46` cannot be closed without a process file descriptor, and is accepted as a stated residual; the stage is a shadow on a per-build pod | `rung4-review7.md` |

The P2s went to the backlog, not held (backlog row 227): the byte cap in the read selector can under-count on a buffered producer; the Cargo check compares paths, not committed bytes, and an early exit lacks the full list of what it did not examine; the envelope's `epr` version pattern is unanchored, and a version probe has no forced kill after its 10 s timeout; the reader's rescan bound is reached silently.

The reconcile rule for the join, the orchestrator's: the shell tests' system tools are reached through the system directories the envelope's PATH ends with, as a stated unkeyed residual, and are not added to the envelope's tool list.

The join is being assembled on Ethosengine, the quiet device, as `origin/self/gate-machinery-join`, and will be landed from Shem. That ref was not on origin when this was written.

### The roll child, held

`origin/self/roll-edge-digest-readiness` = `5de1f552b8`, on the held `b9100cd4e1`, carries three commits: `a8b31c7481` (fix(ci): refuse missing image helpers and dirty pinned submodules), `e4a171a593` (Bring the approved Edge image warning onto the held rollout for combined verification) and `5de1f552b8` (Read Edge inputs through the reviewed digest source-list interface). As the ThinkPad reported it in household notes: the named and tree `orchestrator` gates, `address-profile-lint` and `genesis` green; 26 digest tests and 53 fleet-guard tests passed; staged and unstaged dirt in a real submodule refuses; the four `--sources` lists are byte-identical to the held base, and for each image the only differing material line is the digest script; the dev preflight refused for the missing roll word (exit 3). Owed: `doorway` and `elohim-storage` at this head, queued on Ethosengine because the ThinkPad's build pool was 88% full with 20 GiB free and its warm `elohim-storage` slot alone occupies 21 GiB, so a new cold build there could not fit; then device and CI key parity, and the reconciliation of live conductor pins and hApp stamps. The child stays held with the batch.

### Findings

- **H. A ref that edits an inventoried bootstrap program must move its pin and run the inventory test before review.** Join 8's first attempt (above). Backlog row 226.
- **I. The landing lane cannot be claimed while an admitted sibling exchanges slowly**, and the refusal names the wrong cause. Backlog row 224.
- **J. A busy carrier cannot defer its acknowledgement.** Backlog row 225.
- **K. A third test race in the orchestrator tree** (the ThinkPad, checked by the orchestrator against dev at 19:50Z): `genesis/orchestrator/gate-stop.test.mjs:116` waits only for the grandchild's pid file, and line 117 then reads the leader's and the child's, which their writers may not have written yet (ENOENT on the ThinkPad under load). The cure, waiting for all three files, rides the gate-machinery join. Added to backlog row 223.

### What is owed next

- `origin/self/gate-machinery-join` assembled on Ethosengine, then landed from Shem.
- The roll child's `doorway` and `elohim-storage` gates on Ethosengine; the batch stays held.
- Backlog rows 224 to 227.

## The gate-machinery join and the lane's root cause, 2026-12-06 21:31Z to 2026-12-07 00:40Z

Sources: the flow notes on this gap from 21:44Z onward; the receipts `on-demand-1r-review.md`, `on-demand-1d-core-review.md`, `gate-machinery-join-review.md`, `gate-machinery-join-review2.md`, `lane-probe-review.md` and `lane-probe-review2.md` under `genesis/local-dev/carry-1203/receipts/`; the logs `land-docs9.log`, `land-join9.log` and `land-join10.log` under `genesis/local-dev/carry-1203/logs/`; `.git/landing/settle.log`; and, where named, household notes. Where a note and a log or receipt differ, the log or receipt is written here.

### Docs round 9 landed

dev = `f8cfec168120`, pushed at 21:41:39Z onto dev `cbad1bf0ea`, `PUSH_EXIT=0` at 21:44:21Z (`land-docs9.log`): one gate selected, `eprfs-live-corpus` 120 s, `ALL CLEAR (123s)`; the lane claimed in 10 s; settle 21:44:28Z `landed dev=f8cfec168120 tool=brit held=11s released=ok`. With it the orchestrator corrected the 19:35Z note on the missed carry: there were two mechanisms, not one. The cross-device proposal to the carrier lapsed unanswered after 120 s; separately, the lander's second-seat carrier declined `steward-node` on all four attempts with `builds with an undeclared number of jobs, not 1` (`gate-carry.mjs` `termsRefusal`), because `steward/node` declares no `CARGO_BUILD_JOBS` in its manifest.

### `steward-node` and the second seat

Ruled by the orchestrator at 21:52Z: `steward-node` does not get a declared build job count tonight. The second-seat terms ask for exactly one build job, and they decline `eprfs` too (6 jobs, `elohim/eprfs/build-manifest.json`); only `elohim-storage` meets them. The open question is the term itself, what two seats may build at once on this device, and it needs a measured run of each gate at the candidate job count (peak memory and wall clock), not a manifest edit that re-keys `steward-node` and slows it unmeasured. Backlog row 230.

### The gate-machinery join

The orchestrator told Ethosengine at 21:40Z to assemble the join on dev `f8cfec1681`, with `doorway` and `elohim-storage` on the roll child running beside it. It carries `self/read-select-followup`, `self/f3-source-modes`, `self/edge-image-key-warning`, `self/cargo-test-selection`, `self/tree-env-closed`, `self/hc-shell-diagnostics` (with the two 60 s waits), `self/jenkins-gate-key-shadow`, `self/device-p3-gaps` and `self/berth-guest-test`. Ethosengine's conflict resolutions, as it reported them (household note #7900) and as the orchestrator accepted them (#6457): in `suite-run.mjs` `runTree`, the envelope check first and then the shell suite's tool check, either refusal printing NOT RUN with exit 73; the bootstrap inventory took the incoming side and was re-pinned once, last; the habit atom took the union.

The assembler's own commits, in order:

| Commit | Subject |
|---|---|
| `f16a89f352` | test(mesh): give the storage lifetime caller 60 s to exit, not 5 |
| `3c6042bbbb` | test(gate): the stop tests wait for all three pid files, not only the grandchild's (`gate-stop.test.mjs:116`, and the same race at `:792`) |
| `ee71fd9590` | chore(gate): re-pin the bootstrap inventory once for the gate-machinery join |
| `da08d8da08` | fix(gate): a tree NOT RUN names the envelope's refusal and the missing fixture tools together |
| `66c3fc9ed8` | fix(gate): the tree envelope's tool directory holds exec wrappers, not symlinks |
| `8287d13a5c` | fix(gate): a declared tool is never shadowed: the envelope's tool directory comes first |
| `80771ef40b` | fix(gate): the device store is found through the envelope's epr wrapper |
| `4ad3da82c7` | fix(gate): a wrapper is followed only when the tree envelope wrote it |

and `ddec879313`, chore(attribution): name the seven join commits authored in session 8c6bb834, an empty commit.

**Two envelope defects only the second device could show.** The tree gate's envelope (`d0c6ddec9a`) passed on Shem, and on Ethosengine it first refused and then failed.

1. *A pnpm shim.* On Ethosengine `pnpm` is a shell shim that execs a sibling found from the directory of its own path; linked into the envelope's private tool directory it exits 127, and the tree half is NOT RUN. Shem has a real `pnpm` executable. It is a refusal, never a wrong verdict. The orchestrator ruled at 22:12Z that the join was not held for it: Ethosengine would run with the real `pnpm` first on PATH and say so, and the fix would be its own ref, `self/tree-env-shim`. At 22:31Z the orchestrator reversed that ruling on evidence: the workaround fails because the gate puts the shim back, so at `da08d8da0` Ethosengine had `orchestrator` exit 73 in 227 s and `orchestrator-tree` exit 73 in 228 s (tree NOT RUN), with `agentic-tools` 0 in 400 s, `agentic-shift` 0 in 300 s and `cargo-coverage` 0 in 10 s. A gate change needs a real second-device tree verdict, and without the fix there was none, so `66c3fc9ed` (exec wrappers in the tool directory, three tests, key row unchanged, re-pinned) went into the join.
2. *An image copy of `just` beside node.* With the shim fixed, Ethosengine's run at `66c3fc9ed` had `orchestrator` exit 1 in 726 s and `orchestrator-tree` exit 1 in 371 s, three reds, all in `gate-recipe-key.test` reading `just` 1.59.0 on PATH instead of the pinned 1.58.0. The envelope's PATH put the directory of node first; on Ethosengine that is `/usr/local/bin`, whose image copy of `just` shadowed the declared one. Shem's node is in `/usr/local/bin` too, and the `just` there is 1.58.0, the pinned version, so the same shadowing was invisible on Shem (read on Shem on 2026-12-07; the orchestrator's note of 22:54Z says Shem's node directory has no `just`). Ruled at 22:54Z: a declared tool is never shadowed, so the PATH order becomes the private tool directory, then the directory of node, then the system directories; one commit with a test (a same-named tool of another version beside node; the declared one resolves); nothing added to the declared tools or the key. The stated residual went to the backlog (row 228). `8287d13a5` cleared the `just` reds. `80771ef40` fixed the next one: with `epr` now an exec wrapper rather than a link, the launcher lookup fell back to `$HOME/.local/bin/epr`, and with HOME moved the device's epr head became unreadable and `orchestrator-tree`'s real key changed (its commit message); the launcher is now read through the wrapper.

Ethosengine published `origin/self/gate-machinery-join` at `ddec879313` (`80771ef40b` and one empty attribution commit, 68 commits on `f8cfec1681`), with its own runs on `80771ef40b`: `orchestrator` 0 in 422 s, `orchestrator-tree` 0 in 416 s.

**Attribution.** The assembler's commits carried no measured trailers (the hook said UNMEASURED), because Ethosengine's session record had no model. `epr session open --model` from its main checkout cured it; from a worktree it was refused as a session conflict. The empty commit `ddec879313` carries the measured trailers for the seven commits before it; history was not rewritten. Backlog row 232.

**Codex round 1** (`gate-machinery-join-review.md`, 23:29, at `80771ef40b`): CHANGES REQUESTED, two P1s. Confirmed: wrapper quoting safe for any path, the resolved invocation path kept (so cargo's and rustc's invocation names hold), wrappers written 0755 under a runner-owned 0755 directory, every declared tool keyed by version token or store CID and nothing taken from wrapper bytes, directory or PATH order, PATH order as ruled, all inventory pins equal to committed bytes. Ruled by the orchestrator at 23:31Z: the first P1 TAKEN, because `device-epr.mjs:59` and `suite-env.mjs:146` follow a wrapper-shaped text file before checking that it is executable or of known provenance, so a non-executable file named `epr` early on PATH could redirect the device store; a wrapper is followed only when it is an executable regular file owned by the current uid, in a directory owned by the current uid and not group- or other-writable, and inside the envelope tool directory where the caller knows it. The second P1 NOT TAKEN at `suite-run.mjs:362`, where a red named half returns 1 beside a NOT RUN tree half, because a failing half is a real red; its other half, a shell tool that vanishes after its probe returning 1 from `hc-shell-fixture.mjs:24`, went to the backlog as a false red, never a false green (row 229). Ethosengine's fix, `4ad3da82c7`: its own runs, `orchestrator` 0 in 419 s and `orchestrator-tree` 0 in 414 s.

**Codex round 2** (`gate-machinery-join-review2.md`, 23:49, `80771ef40b..4ad3da82c`): CHANGES REQUESTED on one P1, that someone who controls a non-sticky writable ancestor can rename the checked subtree between the checks and the read. Ruled at 23:52Z, not taken as a blocker: that power already lets its holder replace any PATH directory with real executables, so the wrapper adds nothing to it, and the tool directory sits under a runner-owned 0755 run directory in sticky `/var/tmp`. Recorded as a stated residual, with the hardening owed in the next small join: `self/tree-env-fd` `fd72b80b2` from Ethosengine (the wrapper is opened once, the descriptor is checked and read; its own runs `orchestrator` 0 in 501 s and `orchestrator-tree` 0 in 416 s). The join might land by that ruling.

**Landed in one attempt.** Shem pushed `4ad3da82c7` from 23:52:26Z (`land-join9.log`) and landed it at 00:27:24Z: dev = `4ad3da82c7257f8e04ae0d951b44b1ef994afd33`, 70 commits on `f8cfec1681`. `PRE-PUSH GATE: ALL CLEAR (1953s)`; the lane claimed in 9 s; settle 00:27:31Z `landed dev=4ad3da82c725 tool=brit held=10s released=ok`. The orchestrator's note records a 12 s lane probe it ran by hand before the gates (its own command output at 23:51Z; not in the log). No gate was reused: `orchestrator` printed `not reused: governance-class change: genesis/orchestrator/device-epr.mjs`, `orchestrator-tree` and `eprfs-live-corpus` had no attestation for their closures, and the rest are not enabled for reuse.

| Gate | Seconds |
|---|---|
| `agentic-tools` | 540 |
| `orchestrator-tree` | 491 |
| `agentic-shift` | 380 |
| `orchestrator` | 322 |
| `eprfs-live-corpus` | 122 |
| `rust-style` | 37 |
| `address-profile-lint` | 30 |
| `cargo-coverage` | 15 |
| `rakia-validate` | 8 |
| `pipeline-list-fresh` | 5 |

### The lane's root cause, and the fix

The open half of the 21:08Z finding, why the 20:53Z claim never read effective, was found at 23:33Z by an Opus agent on `fix/lane-probe`. When a renew saw the slow sibling again, berth's `_settle_steward` withdrew the offline override and re-claimed through the public claim while still inside the outer claim's envelope guard, which holds the session flock shared. `epr session prepare-berth` needs that flock exclusive, so the re-claim always failed with a 5 s lock timeout, after the old lease had been released. The hook's patient retry then made a fresh offline claim, whose override ran from the newest sighting. The ledger shows it three times, at 20:56:47/50, 21:00:37/40 and 21:04:27/30 (`is back: override withdrawn`), which are the three `the store lock was busy on renew` lines in `land-join8c.log`. So the sibling's acknowledgement at 20:56:24Z belonged to a claim released at 20:56:50Z. The old test stubbed the guard, so the path was never exercised. Not verified: whether a check poll could have read effective between 20:56:24Z and 20:56:47Z.

The branch, first at `901af069a3` on `self/berth-say-bounds-2` `8b2cfe0199`: a read-only `berth claim dev-integration --ready`, run before any gate of a dev or main push, which refuses only when a sibling has a head within `freshness_s` but does not acknowledge within `confirm_wait_s` plus 2 s (bound 15 s, cut at 18 s; `BERTH_PREPUSH_LANE_PROBE=refuse|warn|off`); a deadline refusal that names the device; and the re-claim inside the held guard. Its author's gates: `orchestrator` 0 in 1,888 s, `orchestrator-tree` 0 in 730 s, `agentic-tools` 0 in 631 s; the berth suite 394 tests.

- Codex round 1 (`lane-probe-review.md`, 23:36): CHANGES REQUESTED, three P1s, with the withdrawal diagnosis confirmed. Ruled at 23:39Z, all taken: the probe must touch no file, because `peer_leases` remembered the channel and wrote or deleted `channel-store`; a 15 s observation cannot justify refusing a landing whose claim comes 19 minutes later, so the switch defaults to `warn` and `refuse` is an opt-in, and a failed re-read is never a refusal; the hook refuses only on exit 3 together with the exact marker line; the deadline wording is corrected for a never-seen sibling, two siblings and the override delay; and a withdrawal test takes the real shared flock, because a stubbed guard is how the defect lived. Stated residual: a lease-free interval after the withdrawal releases the old lease, in which another device may claim; the re-claim's settle decides.
- Codex round 2 (`lane-probe-review2.md`, 00:16, at `9c79e971bd`): CHANGES REQUESTED on one P1, that the readiness call chain still writes and takes exclusive locks, because the native `epr peer leases` read opens `serve.lock` and tries an exclusive lock on it, and the flow read refreshes caches. Ruled at 00:19Z, not taken as a blocker: every `berth status` and every claim read already does that, and the rule was that the probe writes no coordination state of its own (no lease, override, session or channel record), which is proven; the commit's wording and the documentation sentence say exactly that. Confirmed: the channel-store write is gone; the hook defaults to `warn` and no probe verdict refuses in that mode; `refuse` needs exit 3 with the whole-line marker `lane-ready@1 verdict=cannot resource=dev-integration`; the withdrawal test restores the real guard, which takes the session lock shared, against a test lock taken exclusive and non-blocking. Its three P2s were fixed in one last commit rather than sent to the backlog: the marker must be the last stdout line; a partial or unread row never reuses an earlier age or acknowledgement; the never-seen wording drops the last-seen suffix.

The fix is in join 10, below.

### Join 10

`join/lane-probe-10` = `f29129038e`, eight commits on dev `4ad3da82c7`: `self/tree-env-fd` (`fd72b80b2d`), `self/berth-say-bounds-2` (`e5903145a6`, the say retry deadline shared across native reads and append) and the six commits of `fix/lane-probe`. Its landing started at 00:36:26Z (`land-join10.log`). Join 10 (`f29129038e`, eight commits on `4ad3da82c7`: the wrapper checked and read on one descriptor, the `berth say` retry bound, and the six lane commits) landed on dev at 2026-12-07 01:06:16Z in one attempt: five gates in 1,611 s (`agentic-tools` 546, `orchestrator` 366, `agentic-shift` 350, `orchestrator-tree` 318, `address-profile-lint` 27), the lane claimed in 10 s, settle line `landed dev=f29129038e69 tool=brit held=13s released=ok`; it was the first landing to run the new hook, whose lane probe printed nothing because a ready verdict is silent (run by hand by the orchestrator at 00:50Z: exit 0 in 5 s, no output), which is itself a gap (backlog row 234).

### The held roll batch

On `origin/self/roll-edge-digest-readiness` `5de1f552b8`, the orchestrator recorded at 22:39Z Ethosengine's own runs, `doorway` exit 0 in 431 s and `elohim-storage` exit 0 in 2,989 s, and the ThinkPad's `orchestrator` named and tree halves, `address-profile-lint` and `genesis`, green on the same head. Still open before a roll: device and CI key parity; the reconciliation of live conductor pins and hApp stamps; and, at the join, `reviewedDigestSha256` and the five pending Cargo rows. The batch stays held.

The first slice of on-demand-source 1D joins it. Published by the Codex lane as `origin/self/on-demand-source-1d-core` `6fb7523905` (its report: five tests, `eprfs` gate 0 in 1,443 s, `rust-style` 0 in 42 s; eight `Cargo.lock` files move; `eprfs-core` 0.3.9, storage 0.3.13, meta 0.3.10, local 0.3.11), it selects the Edge build and deploy at dev through `eprfs-core`'s version and the downstream locks. The independent review approved it with conditions, ruled at 00:03Z (`sprints/2026-12-06-on-demand-source/coordinating-seat-rulings.md`); it joins the batch once those conditions are met.

### Brit findings for the Brit release lane

Sent from Shem to the ThinkPad's Brit sessions (household notes #6436 to #6440 at about 21:37Z, #6458, #6470, #6484 and #6485), and from Ethosengine (#7903, with five further Brit concerns of its own):

- **A pending replay in one worktree blocks every other.** Earlier, `brit add` and `brit commit` in `.worktrees/docs-batch7` were refused with `pending replay in …/worktrees/node-dead-code`, and three commits took a stated git fallback (#6437). On 2026-12-06, while Shem's one-commit `rebase --continue` below sat pending, commits in two other worktrees were refused for over ten minutes and the Codex lane took a stated git fallback for one commit (#6470). Shem reported it seen on two devices that day (#6485).
- **The 1 GiB journal refusal, on two devices.** On Ethosengine, a rebase of 63 commits onto dev, at a conflict stop: `its journal (350641905 bytes), with 652236883 bytes for the step and the 5/4 safety factor, could exceed the 1073741824-byte scratch limit the journal lives under`; the same refusal on a cherry-pick sequence (journal 203,891,380 bytes, step 913,536,157). On Shem, `rebase --continue` of one commit onto a one-commit upstream, where the conflict was one JSON line: journal 212 MB plus a 649 MB step, times 5/4. The `fix/lane-probe` agent met the refusal again on `rebase --continue` and took a stated git fallback.
- **Read-only startup.** Brit cannot start in a read-only sandbox, so the Codex reviews fall back to git for object reads (for example `gate-machinery-join-review.md`: "Brit could not start read-only; I used Git objects").

What the release lane said 0.3.21 covers, in its notes: the candidate covers the cross-worktree replay block and was in exhaustive CI and package qualification; the 1 GiB journal reports are kept separately, because that admission check covers recovery space and this release changes worktree ownership, not the journal footprint. In an earlier note the same lane said that a read-only Brit inspection on a read-only mount uses the existing selection without writing the session pin or touching `.used`. dev still pins brit `91861ddc5989` (0.3.20); the gitlink moves as its own commit when the release is published.

### Findings

- **L. A second device is what found the envelope's defects.** Two device-specific defects in an envelope built to remove device-specific reds, each a refusal or a red and never a false green, found only because Ethosengine ran the tree gate.
- **M. A stubbed guard hid the lane defect.** The withdrawal path had a test that stubbed the envelope guard, so the shared flock that made the re-claim fail was never exercised. The fix's test takes the real lock.
- **N. A pending replay blocks the repository.** It cost git fallbacks in two worktrees on 2026-12-06.

### What is owed next

- A line from the lane probe on a ready verdict (row 234).
- The 1D slice's conditions, then its place in the held roll batch; the batch stays held.
- Brit 0.3.21, then the gitlink move as its own commit.
- Backlog rows 228 to 234.

## The night of 2026-12-07: the orchestrator pipeline delivers, the roll reaches alpha, and a live 502 (01:06Z to 08:44Z)

Sources: the flow notes on this gap from 01:06Z on 2026-12-07; the receipts `lane-probe-review2.md`, `tree-env-node-declared-review.md`, `dna-stale-heal-review.md`, `dna-stale-heal-review2.md` and `rollout-watch-review.md` under `genesis/local-dev/carry-1203/receipts/`; the logs `land-pin-brit-0321.log`, `land-pin-brit-0321b.log`, `land-dna-heal.log`, `handover-roll-join-11.log`, `handover-roll-join-11b.log` and `land-join12.log` under `genesis/local-dev/carry-1203/logs/`; `.git/landing/settle.log`; the finished Jenkins builds named below; and household notes where named. What could not be confirmed from a source is marked UNVERIFIED.

### Docs round 10 landed

dev = `f9fdac5e5272` at 01:12:54Z, five commits on `f29129038e`, one gate (`eprfs-live-corpus` 226 s), the lane claimed in 9 s (the orchestrator's note; settle 01:13:00Z `landed dev=f9fdac5e5272 tool=brit held=10s released=ok`).

### The steward's word for the night

Typed in the Shem session at about 04:35Z, as the orchestrator recorded it verbatim: "ok have a good night, lets try and get the elohim-orchaestrator pipline green overnight", and "hey dont wait for me to roll, or to update brit, or stuff like that.. youve got wide latitude to direct the progress overnight, feel free to use the agency wisely and effectively".

The orchestrator read it as: for this night, an Edge roll and a brit or epr pin move no longer wait on him, and the objective is the `elohim-orchestrator` dev pipeline green. It did not read it as a gate bypass (`HUSKY=0`, `--no-verify`), a change of `GATE_CARRY_ADMIT`, a carry grant for a device, any cluster command, or a mode that removes gates; those stay his.

### One cause behind nineteen reds

`elohim-orchestrator/dev` was red from #2566 to #2584; #2565 was SUCCESS. Read from Jenkins by an investigator and confirmed by a second agent (the orchestrator's ruling of 04:50Z): `elohim-holochain` dev, the DNA pipeline, failed its sweettest build on the persistent cargo target, where `bindgen` v0.72.1's build script was "never executed", ENOENT, with the same directory hash on five commits. Edge was UNSTABLE only because it refuses to deploy on that failure (its baseline held at `501af520fe` since 2026-12-01), and app and genesis were skipped. The likely cause: holonix floats (`flake.nix` asks `main-0.7`, `flake.lock` pins `main-0.6`), so a new glibc arrived without a commit and the cached build script named a loader that was gone. Backlog `ci-sweettest-target-cache-outlives-nix-shell`.

Ruled at 04:50Z: a heal-once wrapper, `scripts/ci/cargo-stale-build-script-heal.sh` on `fix/dna-stale-build-script`, over the unpushed keyed-target fix `a0e208490a`, because it heals under either hypothesis and reuses the warm target; the keyed target and a flake re-lock stay as cause-level follow-ups. Codex round 1 (`dna-stale-heal-review.md`): CHANGES REQUESTED, three P1s, all taken: deletion contained by resolved path with symlinks refused; heal only when every failed build-script block is never-executed plus ENOENT; a removal or `tee` failure is a failure with no retry. Codex round 2 (`dna-stale-heal-review2.md`, at `0a1d0f8901`): the three closed; Codex held the branch on a failed `find` scan being discarded, so the retry can run and exit 0. Not taken as a blocker at 04:56Z: a retry that exits 0 is the second cargo run succeeding on its own, and a failed scan only removes less; nothing false is reported. That and two others are P2s in the backlog entry.

Ruled at 04:50Z, under the steward's word: the DNA fix lands alone, first, with an `[edge:roll]` mark, because a green DNA pipeline releases the held Edge deploy to alpha (445 commits since the baseline, ten touching Edge inputs, by the orchestrator's count), the roll he had worded on 2026-12-06 and that never arrived because DNA was red.

**Landed** at 05:10:25Z: dev = `f7ae34cf8df2`, four commits on `f9fdac5e52` (`878b945127` the wrapper and its test in the sweettest stage, `3311ddcd6f` the backlog entry, `0a1d0f8901` the review fixes with 17 test cases, `f7ae34cf8d` an empty commit carrying the mark), one attempt (`land-dna-heal.log`): `ALL CLEAR (900s)`; the fleet-roll preflight ok with the mark; the lane claimed in 12 s; settle `landed dev=f7ae34cf8df2 tool=brit held=10s released=ok`. Before the gates the new lane probe warned that the lane would not be confirmed, naming both siblings; the claim after the gates confirmed in 12 s. That is the probe's first observed false warning (backlog row 234). All dev landings were then held until the orchestrator run on this head concluded, so nothing would race the heal's first run.

**DNA green.** `elohim-holochain/dev` #1563 SUCCESS in 4,324 s, the first green DNA build since #1543. Its log verifies the cause: line 1358, `[cargo-heal] bindgen: release/build/bindgen-63e225aaddda4122/build-script-build exists but its ELF interpreter /nix/store/avld9cdn23zab2ssl30h2r6444rqh6ms-glibc-2.42-67/lib/ld-linux-x86-64.so.2 is not in this shell`; line 1359, 524 stale paths removed under `/cargo-target`; line 1956, the retry succeeded; line 1982, `DNA Integration: PASSED`.

### Orchestrator #2585: delivered, UNSTABLE

`elohim-orchestrator/dev` #2585 on `f7ae34cf8df2` finished UNSTABLE after 10,917 s (181.9 min), the first run not red since #2565. Its results line (console 1832): `elohim=SUCCESS, elohim-edge=UNSTABLE, elohim-holochain=SUCCESS, elohim-genesis=UNSTABLE`. The global baseline moved from `e8d5e3da` to `f7ae34cf` (the orchestrator's note). `delivery-series.mjs --window 10`, run for this section: delivered 1 of 10, p90 181.9 min, OUTSIDE BOUNDS (the bound is 8 of 10), so the habit stays red.

- Edge #1973: `hApp:OK | Push:OK | Deploy:OK`, the first alpha roll since 2026-12-01. One of its two rollout testcases failed: the `kubectl rollout status` watch on `elohim-doorway-alpha-b` died (restart 07:16:43Z, pod Ready 07:17:39Z, watch gave up 07:25:13Z) although the rollout had succeeded. Backlog `ci-edge-rollout-watch-death-read-as-failed-rollout`.
- Genesis #1810: UNSTABLE, api 4 failed and browser 1 failed; the orchestrator's note says its previous eight builds had none failed (not re-read here).
- Edge #1974, the validation sibling (validate-only, fire-and-forget, finished about 115 s after #2585): FAILURE. Below.

### The rollout-watch fix

`fix/rollout-watch-verifies`, by an Opus agent: when `kubectl rollout status` exits non-zero (other than the crash-loop fast-fail, exit 4), the rollout is judged by the workload's state through bounded plain `kubectl get` reads until the rollout's own timeout plus a grace. A Deployment passes on observedGeneration at least generation, updated, available and total replicas equal to `spec.replicas`, and Progressing not `ProgressDeadlineExceeded`; a StatefulSet on RollingUpdate, matching revisions and equal counts. 39 test cases, by its author's run. Codex (`rollout-watch-review.md`): APPROVED, with P2s now in the backlog entry: the bound is about `max(watch elapsed, T) + 45 s`, not `T + 30 s`; a get is bounded by a 15 s process kill, not `--request-timeout`; missing counts read as 0 and a missing `spec.replicas` as 1; no explicit paused-Deployment exclusion; a partitioned StatefulSet can fail although healthy; tests missing for zero replicas, missing status, absent spec, paused, partition, whitespace and a hanging get; and the misleading "ingress hostname conflict" message is left because the Edge Jenkinsfile is an input to every Edge image key. It is in join 12 as `8775fba3a2` and `23a1e355d5` (authored as `ad65acaeb6` and `2530c29e2c`). It has not yet been exercised by a real deploy.

### The live fault: elohim.host answers 502

Since the roll recreated the two doorway pods (07:16Z to 07:17Z), `https://elohim.host` and `https://signal.elohim.host` answer 502, while `doorway-alpha.elohim.host`, `alpha.elohim.host` and `relay.elohim.host` answer 200. Edge #1974's quiesce gate polled once a minute from 07:27Z to 08:11Z with `A-content=200 B-content=502` and closed `FLEET-CHURNING: deadline 2700s exceeded — DID NOT MEASURE` (console 406); then `verify-projected-head.sh` on `https://elohim.host` failed on `reason=HTTP-502` (console 686).

Diagnosed read-only by an Opus agent and re-checked by the orchestrator with public curl, no cluster command: through the ingress address 136.50.76.79 every doorway hostname answers 200; through 10.99.0.2, the ingress controller on the shem node, `elohim.host` answers 502 in about 20 ms and both doorway A hostnames 504 after 15 s, while older pods answer 200 through the same controller. Public DNS sends `elohim.host` and `signal.elohim.host` to the shem-node address and `alpha.elohim.host` to the other. Pod `elohim-doorway-alpha-b-…pd2wx` is 3 of 3 Ready, restartCount 0, podIP 10.1.79.24 (Edge #1973's archived evidence). Doorway manifests and source are unchanged since the baseline `501af520fe`; the last known good was Edge #1952 on 2026-12-02. The likely mechanism, that this controller holds a stale upstream list, is UNVERIFIED without a cluster read.

No repository change cures it, and a re-roll would give new pod addresses that controller may also miss. The cure is the operator's: read that controller's logs, compare them with the endpoints of `elohim-doorway-alpha-b`, and restart that one controller pod. The steward was sent a push notification at 08:30Z. Backlog `alpha-b-doorway-502-through-shem-ingress-controller-after-roll`, and two pipeline observations filed as rows, not fixed: `verify-projected-head.sh` fails the build after a DID NOT MEASURE outcome (row 235); a deploy reports Deploy OK while the public hostname of a doorway it just rolled is 502, with only a WARNING (Edge #1973 console 5672; row 236).

### Rulings of the night

- **DNA heal over the keyed target**, and the DNA fix lands alone first with the roll mark (04:50Z, above).
- **The roll child is held, now until the 502 is cured.** `origin/self/roll-join-11` `c5b707af03` is the held roll child replayed onto `f9fdac5e52` (ten commits, household note #6534); its hand-over push selects 18 gates (`handover-roll-join-11b.log`), and Ethosengine was asked for own runs of `doorway`, `elohim-storage`, `steward-node` and `genesis` (its note #7925 says they started at 05:34Z; no results had come in when this was written). Its pre-roll checks being done is UNVERIFIED here. At 08:40Z the orchestrator told every seat that no `[edge:roll]` push goes out until the operator cures the 502 (#6543, #6545).
- **`steward-node` gets no one-job manifest cap** (05:18Z). Measured on Ethosengine: one job 1,241 s and 7.5 GB, its default four jobs 638 s and 7.7 GB. The cure is the grant's second-seat term, which is the steward's (row 230).
- **All dev landings held while #2585 ran**, so nothing would race the heal's first run (the orchestrator's notes of 05:10Z and 05:34Z, #6541).

### Brit 0.3.21 and the pin

The ThinkPad's release lane announced `brit-v0.3.21` at `fed17de628` at 02:40Z; Shem read the tag and found it peels to that commit. The pin commit `2369d74334` (gitlink only) was pushed for dev at 02:45:18Z, and the attested brit gate refused it in 9 s because upstream run 47732033873 had not concluded (`land-pin-brit-0321.log`). That run concluded FAILURE at 03:16:23Z (`tests@linux-arm`, `tests@windows-x86_64`, `tests@windows-aarch64`); the release lane re-ran the required Windows ARM64 job and asked that the pin stay pending. A second push at 04:40:47Z was refused the same way, the re-run still in progress (`land-pin-brit-0321b.log`). The release lane reported Tests pass green on attempt 2 at about 04:58Z (household note #228; the seconds are UNVERIFIED). The pin is in join 12 as `61a020b624`, where the attested gate passed in 2 s (`land-join12.log`). A third refusal, on the red attempt, is reported by the orchestrator and UNVERIFIED: the two logs hold the two in-progress refusals only.

Brit gaps met tonight, for the Brit release lane: `add --gitlink` refuses when the submodule is checked out in that worktree; a worktree's submodule fetches from the main checkout's copy, which lacked the new commit, so the tag was fetched from upstream into the worktree submodule; `switch` has no create flag, so the landing worktree stayed on the parked pin commit (the orchestrator's correction of 03:19Z). A conflicting cherry-pick refused with nothing to resolve was reported to this round by the orchestrator; no log or note here records it, so it is UNVERIFIED.

### Join 12

`23a1e355d5`, on dev `f7ae34cf8df2`: the brit 0.3.21 pin (`61a020b624`), Ethosengine's node-wrapper commits (`b52295cbfd`, `f07eb1faaf`, closing rows 228 and 229 with a residual in row 239) and the rollout-watch fix (`8775fba3a2`, `23a1e355d5`). No Edge selection. Its landing started at 08:31:19Z (`land-join12.log`); its lane probe printed nothing, a ready verdict being silent (row 234). It landed on dev at 08:44:11Z in one attempt: seven gates `ALL CLEAR (708s)` (`orchestrator` 336, `orchestrator-tree` 316, `address-profile-lint` 28, `cargo-coverage` 12, `rakia-validate` 6, `pipeline-list-fresh` 5, `brit` 2), the lane claimed in 9 s, settle `landed dev=23a1e355d511 tool=brit held=12s released=ok`.

### For the steward in the morning

His decisions, in one place:

1. Restart of the ingress controller on the shem node, after reading its logs against the endpoints (the 502).
2. The carry grant's second-seat term: a job count up to a memory bound per project, with Ethosengine's numbers (row 230).
3. `GATE_CARRY_ADMIT`, which stays `shadow` until he rules.
4. Acceptance of the ticked stations and of 1R.
5. A carry grant for the ThinkPad.
6. The fast-forward of Shem's main checkout.
7. The re-lock of the DNA flake, which needs a seat with nix and network.

### What is owed next

- The 502, by the operator; then the roll child's own runs and its landing with the roll mark.
- The next deploy that exercises the rollout-watch fix.
- Rows 235 to 239, and the P2s in the two CI backlog entries.

## Stopping point, 2026-12-07

The steward, at about 13:36Z, verbatim: "ok we need to apply any our our own tooling updates to the che-devworkspace images, and come to a stopping point on this sprint, the intel-nuc, ethosengine, and shem nodes need routine updates, and we'll have to stop the workspaces soon to do that." This section is written so that a returning agent can resume without this session. Sources: the flow notes on this gap from 08:44Z, `.git/landing/settle.log`, and the Jenkins builds named.

### State on leaving

- **dev = `fd1bd83132`.** Since round 11: join 12 landed at 08:44:19Z (`23a1e355d511`: the brit 0.3.21 pin, the node wrapper, the rollout-watch fix); docs round 11 landed at 08:59:49Z (`a816a1da42d1`); `fd1bd83132` is an empty commit carrying `[build:edge] [edge:validate-only]`, landed at 13:32:57Z (settle `landed dev=fd1bd8313270 tool=brit held=13s released=ok`) to measure the fleet rolled by Edge #1973 without rolling it.
  **Update (about 17:35Z):** dev is now `6f2c9c056d`. Docs round 12 landed at 13:47:57Z (`3a2d1daef5b9`); the peer toolchain session's three landings followed at 16:43:14Z, 17:18:42Z and 17:27:11Z (below, "Since 13:50Z"), each settled `tool=brit … released=ok`.
- **Orchestrator.** #2586 (on `23a1e355d5`) and #2587 (on `a816a1da42`) SUCCESS, both `No builds needed` runs that dispatched nothing downstream; they show the orchestrator job runs clean and the DNA red is gone, not that the rolled fleet is measured. #2588 started at 13:33Z on `fd1bd83132`. Its Edge validate-only run, `elohim-edge/dev` #1975, started at 13:40:33Z and was still building at 13:44Z; it had NOT reported when this was written. The node updates may interrupt Jenkins; an interrupted validation is not a measurement.
  **Update (13:58Z): the fleet is measured.** `elohim-edge/dev` #1975 (validate-only) finished SUCCESS. Dataplane Validation ran: 9 passed, 0 failed, 129 skipped, 14 undefined. The quiesce gate closed A-QUIESCED with its own caveat: it probes A only, B is excluded under the 2026-08-07 plateau ruling, and its PASS is not fleet convergence. Orchestrator #2588 SUCCESS in 1437 s, the first green run that dispatched a pipeline since the streak.
  **Update (about 17:35Z):** orchestrator dev #2586 to #2591 SUCCESS, six in a row; #2588 dispatched Edge, the others were no-build runs. #2592 was running when this was written.
- **The elohim.host outage, about 07:17Z to 13:30Z, is cured.** The steward replaced the ingress controller pod on shem: the new pod came up Ready, loaded the current doorway-B endpoints, and traffic reaches the healthy pod at 10.1.79.24. Symptoms on the old controller, as he reported them: `connect() … failed (22: Invalid argument)`, and EndpointSlice list timeouts. Open, in his words: why the old controller's EndpointSlice list kept timing out when the same request from inside that pod worked. Backlog `alpha-b-doorway-502-through-shem-ingress-controller-after-roll`; nothing alerted on the six hours (backlog row 240).

### Resume here, in order

1. **Done (13:58Z): #1975 SUCCESS, read above under "State on leaving".** **Read the validate-only result** of orchestrator #2588 (`elohim-edge` validate-only). If it did not report or was interrupted, push a new `[build:edge] [edge:validate-only]` empty commit after the nodes are back and the fleet has settled, preflighting the quiesce gate's four legs first (CLAUDE.md, "Measuring without deploying").
2. **The roll child**, `origin/self/roll-join-11` `c5b707af03` (the held roll child replayed on `f9fdac5e52`, ten commits): replay it on dev, run the heavy gates (Ethosengine was running `doorway`, `elohim-storage`, `steward-node` and `genesis` as own runs; no results were received), add an `[edge:roll]` mark and land it from Shem. The steward's overnight word that released rolls was for that night only, so the next roll needs his word again.
3. **The first deploy exercises the rollout-watch fix.** Read its log for a `… but the deployment is rolled out by state: …` line, or a clean watch (backlog `ci-edge-rollout-watch-death-read-as-failed-rollout`).
4. **The 1D slice's conditions**, on the Codex lane's `origin/self/on-demand-source-1d-core` `6fb7523905` (`sprints/2026-12-06-on-demand-source/coordinating-seat-rulings.md`).
5. **The workspace images.** che-devworkspaces `main` moved `50e096f` to `a16cf24` at about 13:43Z by a fast-forward push from Shem, two commits: `bfd612c` pins `just` to 1.58.0 in `containers/udi-plus-mem-rust-nix/Dockerfile` with a sha256 check and a `just --version` check, so a wrong binary fails the build; `a16cf24` corrects a comment to say Rust 1.96.1 stays for the conductor fork. Why: an unpinned install took `just` 1.59.0 into the images built on 2026-11-13 and 2026-12-01, and elohim's `gate-recipe-key.mjs` closes only on `PINNED_JUST = 'just 1.58.0'`, so a workspace restarted onto `:latest` or `v2-latest` as they stand comes back with the gate-recipe-key tests red (rows 178, 228, 239). **Corrected (about 14:20Z): the sha256 is VERIFIED against upstream**, by a command the steward permitted. The release tarball `just-1.58.0-x86_64-unknown-linux-musl.tar.gz`, fetched from github.com and through the nexus GitHub-releases proxy, hashes to `4a5cc2f5…4931d` both ways, the value upstream publishes in `SHA256SUMS`. The binary extracted from it reports `just 1.58.0` and hashes to `3ad66571…f2042`, equal to Shem's binary and to `JUST_SHA256` in che-devworkspaces `bfd612c`. A mismatch still fails the build closed.
   Not done, and the steward's: the image job `devspaces-udi-plus-mem-rust-nix/main` had not started a build by 13:44Z (last build #44, 2026-12-01). A default run moves `:latest`; Shem's `v2-latest` moves only on a manual run with `VARIANT=v2` (smoke on shem, then promote). Until both have run, a restarted workspace gets `just` 1.59.0. After a restart, check on each device that `just --version` reads 1.58.0 and the default Rust toolchain reads 1.100.0, then run `just status device`.
   **Update (about 17:35Z):** the image job was last read at 13:50Z, when it had not built since #44 (2026-12-01); this seat has not re-read it. Still the steward's before a restart: run `devspaces-udi-plus-mem-rust-nix` with the default variant, then with `VARIANT=v2`. After the restart, per device: `just --version` reads 1.58.0; check the default Rust toolchain (on Shem `rustup default` read `stable` today; gates set `RUSTUP_TOOLCHAIN` themselves); run `.claude/hooks/device-arrive.sh --full` once by hand, not during a landing or a carried gate; then `just status device`.
   Already on that repository's `main` before today (`33f5ca7`): Rust 1.100.0 in the images. Left, with their rows: nextest through the bin store (row 60); what sets `EPR_BIN` when a terminal opens (rows 17, 54); safe.directory, XDG, the embed model and the device supervisor belong to the devfile or the PVC; digest-pinned images are the steward's decision (row 26); `/usr/local/bin` reachable in the tree envelope needs a design decision (row 239). elohim's che-devworkspaces gitlink still names `a14b9bb`; moving it is bookkeeping, since workspaces pull images by tag.
6. **The steward's decisions** from round 11, the controller restart now done: the carry grant's second-seat term (row 230); `GATE_CARRY_ADMIT`; acceptance of the ticked stations and of 1R; a carry grant for the ThinkPad; the fast-forward of Shem's main checkout; the re-lock of the DNA flake (needs nix and network).

### Since 13:50Z (written about 17:35Z)

- **The steward's division of work**, verbatim, at about 13:58Z: "I think I want you to settle the pipeline, and we'll try and settle out new code-reviewed dev workspaces before the restart.. through that opus session." A peer Opus session on Shem planned and built the toolchain items; the orchestrator seat advised it and landed its work.
- **Landed from that session today.** dev `02f153e0fa` at 16:43:14Z: the just admission list (the entry below). The orchestrator seat's ruling closed an eighteen-round review loop on the reader delta: probe coverage is P2 until a second version is proposed. It landed on that seat's reading of round u; no round returned SAFE. Then `c389320869` at 17:18:42Z: `.claude/hooks/device-arrive.sh --full`. Its no-argument path is byte-identical to dev, and the devfile is unchanged. Then `6f2c9c056d` at 17:27:11Z: the comment made true, rows 242 and 243, and brit evidence in row 5. Its notes commit `100faa9787` lands with this one.
- **Waiting for after the restart**, from that session's plan (its file is not under a durable path, so the items are named here):
  - smoke, then promote, the default image variant;
  - switch postStart to `--full` once one device has run it by hand;
  - one batched re-keying landing: the tool manifest, the bin-store additions, `RUSTUP_HOME` on the PVC, and the `EPR_BIN` launcher guard as a safety net only. That batch touches an Edge input, so it needs the steward's roll word;
  - holonix locked to the revision DNA #1563 resolved, with a DNA hash check before and after.
  Decided against: the toolchain class as a live gate key. It stays a shadow reading only.
- **Side finding, relayed to the steward, UNVERIFIED by this seat:** the artifact store cannot yet take over Nexus functions. It serves no cargo sparse index and no npm endpoint, and the two-device fetch receipt is still owed. The first candidate is the GitHub-releases proxy, through the bin store's planned `release` kind.
- **Not exercised yet:** the rollout-watch fix (no deploy since it landed). Genesis has not re-run since #1810.

### Open hand-over ref: the just admission probe (toolchain sprint item 1.1)

**Landed (16:43:14Z) as dev `02f153e0fa`;** see "Since 13:50Z" above.

- **Ref:** `origin/self/toolchain-just-admission`, a fast-forward of dev `3a2d1daef5`; the ref's tip is the docs commit that last edited this entry. First pushed from Shem at about 15:58Z with the worktree's own hook (`[pre-push]` hand-over line; seconds checks green; no project gate ran).
- **What it does.** `gate-recipe-key.mjs` admits `just` by a declared list, `ADMITTED_JUST = ['just 1.58.0']`, instead of one string; a new probe, `genesis/orchestrator/just-admission.test.mjs` with its golden `just-admission.golden.json`, is what a candidate binary must pass before its version line is added to that list (`JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs`). Nothing executes `just` at gate time to decide trust. The reader also gains fixes the review found: an absolute temp dir for its dump; a refusal of a dependency the dump lacks; one cache key for a binary's version and dump (path, file on disk, environment; before, the dump was keyed on the text and the version on the path alone); and a nested-Just refusal, naming its cure, when PATH holds a relative or empty entry or the justfile unexports PATH.
- **Selection** (`gate-runner.mjs --changed-file-list --names`): orchestrator, orchestrator-tree, address-profile-lint. **Fleet roll** (`gate-preflight.mjs --fleet-roll` against `refs/heads/dev`): clean, exit 0, no rows. No justfile, gate recipe or `build-manifest.json` is edited. Tests: gate-recipe-key, gate-bootstrap-inventory and just-admission 85/85; gate-machinery-coverage 2/2.
- **Review state.** Independent read-only Codex review, receipts `genesis/local-dev/toolchain-sprint/review-1.1*.md` on Shem (local, untracked). Rounds 1 to 18 each returned FIX FIRST, 48 P1s in all, every one fixed and committed: 44 were coverage gaps in the probe, four were reader defects (above). From round 12 the prompt splits a P1 into complete (a digest or admission comes out wrong) and partial (only the partial inventory of an already refused recipe changes). Round 19 (`review-1.1s.md`) found one reader P1 (`unexport PATH`), fixed. The landing seat then ruled the coverage loop closed (probe gaps are P2, backlog row 241) and set a narrowed bar: six P1 criteria over the four reader diffs only. Its round (`review-1.1t.md`) found two P1s with one cause (the version cache keyed on the path alone) and a weakened assertion, both fixed; a confirmation round (`review-1.1u.md`) found the 1.59.0 case had been dropped, restored, and two P1s that are not regressions: the intended absolute-TMPDIR fix, and a warm-cache residual older than this work (row 241). No round returned SAFE; the landing seat decides.
- **To land:** replay on dev if dev moved, run the three gates, land from the self ref. If no round has returned SAFE by then, the steward decides whether the open findings block it.
- **EPR_BIN.** The stale export came from `genesis/local-dev/stasis-runtime-wiring/runtime.env`, sourced by `~/.bashrc.d/stasis-runtime.sh`; the line was commented out on 2026-11-15, but the code server started 2026-11-10 still held the old value and handed it to every terminal. The workspace restart clears it. So the launcher guard planned for the Phase 2 eprfs batch is a safety net, not the cure: do not pay an eprfs bump (which dispatches Edge) for it alone; it rides that batch or waits.

### Left on this device (Shem)

- Worktrees under `/projects/elohim/.worktrees/`: keep `carry-integration`, the landing worktree. Landed and removable: `pin-brit-0321`, `rollout-watch-fix`, `dna-stale-target`, `docs-round-11`, `docs-batch10`, `docs-batch7`. `roll-join-11` is published as a self ref. `che-devworkspaces-tooling` holds the image work, pushed to che-devworkspaces `main` as `a16cf24`.
  **Added (about 17:35Z):** `toolchain-sprint` (the peer session's worktree); `arrive-full`, which should be kept because it holds brit's retained rebase copy (row 5); and `docs-round-12` and `docs-round-13`, removable once landed.
- Scratch scripts at `genesis/local-dev/carry-1203/scripts/` (`land.sh` and the message files); receipts under `genesis/local-dev/carry-1203/receipts/` and logs under `genesis/local-dev/carry-1203/logs/`.
- After a restart: the workspace-restart conditions in `just status device`. Shem's main checkout is far behind dev, and fast-forwarding it is the steward's.

## F1 ticked on the staged recovery, 2026-12-17

F1 owed one recorded unattended recovery by a carrier whose `epr` predates F1's follow form. Ethosengine recorded it on 2026-12-11: staged back to the pre-F1 `epr` at 22:06:24Z, it was on the current release by 22:07:44Z with no hand step, after `063f6a6de` made the watcher follow every tool from the refused one on. A reviewer on Shem read it as met as STAGED (note #7212). The box was left open only because the delta reserved the tick for the steward. On 2026-12-17 he ruled, verbatim: "if the work is done then the decision isn't on me, its' an integrator coordination decision to close it."

Limits: the regression was staged; the release it took was already held, so nothing was built or drawn; the landing record names no invoker (backlog row 252) and the watcher printed no line for the `epr` follow (row 251). The receipt, `genesis/a2o/reports/recovery/f1-staged-recovery-20261211-b/`, is on the carrier and was not re-read for this tick.
