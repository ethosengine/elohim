---
id: on-demand-source-carried-orchestrator-review
gap: plans__2026-12-06-on-demand-source-and-shared-builds-plan#3
commitment: bafyreic3644kdt7q5iezweketilkcbkejelzofskaozeciomw2imqjaena
actor: agent:implementer@gpt-6.2-astra
status: DONE_WITH_CONCERNS
base: bbedd502b49053a3308f34690a918fc3917f3adf
---

# Enrolling the orchestrator gate as a mounted-source consumer

Stop at the gate consumer contract and its local rollback rehearsal. Ethosengine owns the rung-two driver design. Wait for Ethosengine's trial 10 evidence and the accepted 1D cold-source result before enrollment. Independent review and appointed acceptance are separate acts.

## Gate, worker and input

Choose the named `orchestrator` gate. Its real `pipeline-registry.test.mjs` reads the manifests found by directory traversal. One witness is `elohim/ark/build-manifest.json`, selected by `**/build-manifest.json` in the suite inventory and opened by the unmodified registry reader. The initial input identifies a subtree and the method authorizes the discovery pattern. The worker should find the concrete pathname when the suite traverses that subtree. The smoke test below exercises that reader. Delivery requires the entire named gate. [Suite input contract](../../../../orchestrator/suite-reads.json) · [Discovery and open](../../../../orchestrator/manifest-utils.mjs)

Use a granted Linux workspace carrier with a different device as lander. The mount-tested candidate is Matthew's workspace `did:key:z6Mkm5deEA87WrC3PDDGjkZwnWhUGhwHS43UinXhy5N6bowj`. Record the actual carrier and lander DIDs under Ethosengine's trial arrangement. When Ethosengine selects another worker, repeat the mount, read and unmount under its real worker identity before enrollment. A local probe only establishes the capability of the device and identity that ran it.

An existing eager ThinkPad receipt at `genesis/local-dev/carry-1203/logs/thinkpad/orchestrator.log` records a green named suite on `4c461777d`, 1,000 files, 10 packages, 17.4 MB, 2.3 s view build and 201.4 s suite run. It records an own execution. Remeasure the exact candidate on the selected carrier to compare delivery modes.

## Integration and authority

1. Let the lander use its ordinary landing intent and gate miss. Verify the live, steward-issued grant for the project, candidate ref, device and time. Independently establish reach to the source root. The ordinary watcher checks the candidate against its execution root, rechecks the grant before launch and invokes `just gate orchestrator` in its candidate worktree. Keep grant verification, the launch check, post-run execution-root comparison and lander admission on this path. [Carrier launch](../../../../agentic/bin/held-tool-watch) · [Enrollment runbook](../2026-12-03-unattended-carry/c3-enrolment-runbook.md)
2. Put the new delivery choice at the clean, committed `suite-run.mjs` view build. Build the root at the source holder from the keyed inventory at the pinned revision, with the existing submodule boundaries. Pass the root and inventory digest to the carrier. Verify that binding before launch. Restrict the mount's namespace to the suite's permitted view. The existing package closure, lockfile checks, Node version, tool probes, skipped-test policy and comparison with the gate's expected key still apply. Present immutable source and the verified dependency packages at their expected paths and route test scratch to writable private storage. Preserve the trusted code worktree for control. Account separately for any checkout, object transfer, package preparation and full-inventory work it still requires. A mounted suite does not prove a checkout-free carrier. [View construction](../../../../orchestrator/suite-run.mjs) · [Source-view shadow](../../../../orchestrator/gate-task.mjs)
3. The gate parent stays unprivileged. Consume the mount through the bounded, witnessed stronger driver that Ethosengine supplies. Record its identity, capability, scope, expiry, mountpoint, refusal or completion and cleanup witness. Neither a UID 0 gate nor a permanent broad mount grant qualifies. Treat dirty input, incomplete identity, a missing grant, or mismatched execution machinery as an ineligible rehearsal. Preserve existing eager behavior for ordinary callers.
4. In the comparison, each arm executes once with reuse disabled for that attempt. First run eager on the candidate. Then run mounted with an empty source cache, followed by a mounted run retaining verified objects. Verify matching committed inventory, package digest, toolchain, exit status, test totals/skip dispositions and normalized suite result. Record any declared output digest. Exclude wall times and temporary pathnames from the parity comparison. Keep trial results outside reusable verdict publication until enrollment is separately admitted. A mounted child exit alone cannot authorize reuse.

## Failure and rollback

For 2D, arm mounted delivery only for the grant, case and project under trial. Interrupt the driver after one source read. A subsequent uncached manifest read must fail, the trial must close without a successful mounted verdict, and the driver must release the mount and private run resources. Remove that per-trial enrollment, start a fresh ordinary eager run on the same candidate, and verify output parity. On an absent carrier the landing path follows its existing local execution or named deferral. It must report which occurred. Do not let a second eager attempt overwrite a failed mount receipt.

Keep the two device IDs, source revision and authorized root CID, view digest, grant CID/validity/scope, execution root, requested and actual mode, gate/method and toolchain identity, observed node/body/byte counts, total transfer including bootstrap, declared outputs, verdict or named refusal, cleanup, and elapsed time in the 2D recovery receipt. Report the eager and warm results separately. Require a fresh carry via the real watcher and a lander-side admission reading. A green by an eager fallback counts toward rollback only. The existing measure-on-a-peer habit also requires its own measure and berth proof.

## Measured floor

On the workspace DID above at the stated base, a disposable local probe copied the committed gate's `manifest-utils.mjs` and the Ark manifest into a private ordinary directory using `brit show <base>:<path>`. It ran the real `loadManifests(process.cwd())` under Node first there, then through `fuse-overlayfs -f` with private lower, upper, work and mount directories. After `fusermount3 -u`, the same read from the former mount failed. A fresh ordinary-directory invocation returned exactly the initial result. Each arm printed the JSON array of discovered relative paths and pipeline names. Directory cleanup ran after unmount.

```text
eager            [["./elohim/ark/build-manifest.json","elohim-ark"]]
mount type       fuse.fuse-overlayfs
mounted          stdout sha256 db9cfc5ef2b7ce3337c6cad61c03584d5092fc0f2d660bb146e77da911f86ff7
lost mount       child exit 1
eager rollback   same stdout SHA-256 as eager and mounted
EXIT=0
```

The registry probe ran as UID 0. A second disposable probe used `setpriv --reuid=65534 --regid=65534 --clear-groups` to start the parent. Its effective and ambient capability masks were zero, `NoNewPrivs` was 0 and the host supplied a setuid `fusermount3`. It mounted the same filesystem type, read a fixture through the mount, unmounted and verified that the eager file remained readable, `EXIT=0`. This exercises real local mounting and eager recovery. The production stronger-driver witness, a remote worker's permission, on-demand EPRFS transfer and whole-gate rollback remain delivery evidence to collect.

Focused check: `python3 -m unittest genesis.agentic.held_tool_watch_test.CarryWatchTest.test_decision4_a_gate_that_never_started_releases_everything_and_records_nothing`, one test, `EXIT=0`. Gate evidence: the plan's context prints an ambiguous document gate. Neither a project gate nor the 2D carried rehearsal was run for this documentation review. The historical ThinkPad gate result above is a baseline. No Cargo slot was taken.

Local document check, `epr check genesis/docs/superpowers/sprints/2026-12-06-on-demand-source/task-ci-review-report.md`, `EXIT=0`. All relative document links resolved.
