---
id: ci-qualification-2026-12-19
status: Draft
cites: []
---

# CI qualification, 19 December 2026

The three stations under `push-gate-pays-once` remain open. The qualification base is
`775fc562c89c`. ThinkPad retains the CI comparison series.

## CD-jenkins-shadow

The operator must provision a separate Ed25519 service key and a steward-authorized
`grantsCarry` clause and Commitment on the auditing steward's device. Brit's closed
payload is unchanged. The proposed signed project convention is
`service:jenkins:gate-only:doorway`. Every project must carry that prefix. Use an
exact short branch name outside dev and main. The ordinary covenant issuer binds
the local device and cannot provision this service. The steward must approve and
provision service issuance, including a verifiable local recording envelope, the
repository signer, revocation history and the matching native Commitment.
Keep the operator's pins `GATE_JENKINS_SERVICE` (DID), `GATE_JENKINS_SPONSOR`
(human) and `GATE_JENKINS_GRANT` (Commitment CID) outside the candidate.
The audited device needs the updated EPR binary. Verify there with
`epr flow carry verify-grant "$GATE_JENKINS_GRANT" --jenkins-runner "$GATE_JENKINS_SERVICE" --json`.

Install a reviewed, immutable copy of `scripts/jenkins-supervisor.mjs` and its imports
on the trusted side. Call `exportExecution(options, outbox)` with a fresh supervisor
directory, a trusted request from the scheduler, a signer, the steward-side audit
environment and an isolated executor. The executor must calculate the canonical
v3 material on the actual checkout, enforce equality before execution, run the
exact local method with reuse disabled and return independently measured
material, project, commit, branch, build, gateOnly, reused and exitCode. Never
forward a job's claims into that callback. The current Doorway Dockerfile omits
the local gate's all-targets lint and schema_contract test. Its success cannot
supply that observation. Deliver only the completed gate-execution.txt to the
gate-only Edge workspace before the Doorway quality stage's archive step.
The existing graph relay and Brit harvester preserve the original build binding.

The independent executor, service issuance, signer, artifact handoff and live
authorization are outstanding. No live execution is claimed. The fixture
compares shadow on and off for local reuse, sibling reuse, a failing recipe and
a pipeline-only note. A real signed match still needs a hooked landing and Shem
review. No shadow result confers admission.

## CD-key-moves and CD-sample-session

The declared-input and declared-read suites covered the enrolled gates and
caught a key deliberately ignoring a read. The detached fixtures compare
ordinary and worker session inputs, keep a failed re-execution red and clean
up temporary worktrees. The busy check now inspects the executable and the
NUL-separated Node entry point. Quoted commands no longer count as workers.

The local attestation-enrichment records below retain the original verdicts.
Each row identifies the sampled commit and the enrichment CID.

| Commit | Gate | Outcome | Enrichment |
|---|---|---|---|
| 8610b3f48f8c | orchestrator | green | bafyreigtv36ek5divk2yzhlbrhz6gmvt75p4dwzyptisl4xlvqey5lgyay |
| 84fd048ff026 | orchestrator | green | bafyreigkiwk6za5ners45plgq5omk7smznhz5ugw4ex4jaiabewtgiipt4 |
| 8e5daafd51cb | eprfs | later green, excluded from automatic evidence | bafyreie5oliav7sgvo4dhbj3x6nt2zrfuamn2g3jgodcjszenqwdxbm7xy |
| da86a723973b | eprfs | red | bafyreicnmytlofjkgyepyucha4ve5lqq7onxv4e5phihlm4oyrp6bpkpoy |

The red is a disagreement with the reused green on EPRFS key
`e6b5d74e090d` at landing `2aa890da075d`. Its enrichment is the red finding.
Three supervisor tests inherited the landing worker's owner PID. The fixtures read an
ambient variable outside the source key. This was a test isolation defect.
The isolated fixtures passed 49/49 with that PID present at `cdb6f8c780`.
Its replay on dev, `20a8631503`, removes the variable in the fixture.
The original finding remains visible. At `8e5daafd51cb` the automatic worker
reported another sampler (PID 1396323). Only its later separate run was green.

Shem also reported a jenkins-bridge agreement at 97371f036f28 in Berth #9148.
That testimony remains separate from local measurements. The unattended comparison is below. Sampling stays opt-in pending a steward
ruling. The local session's main checkout lacks CD-sample-session and the linked
checkout refuses that envelope. Leave historical claims and reviews intact.

## CD-rust-style-scopes

The interval 8610b3f48f8c..775fc562c89c covered 28 scopes on one device.
UID 0 and UID 1234 each recorded one preparation, 2,390 primary parses
and 80 companion parses after the token prefilter. Method
`bafkreia7h6ctlgwo27gqfhgtrrurbixn5l2zqibjpqjoilcjknvbx74f5a`
matched across both and the runner batch. The standalone paired
qualification compared the primary JSON bytes and the two companion reports
with the separate binaries, including exit codes. All 28 scopes matched.
The non-root run needed a readable alternate for private object packs. The
runner's batch produced the same 28 rows, sorted by scope. The 16 fixtures
include a refusal caused solely by the safety check. V1 and both paid companion
checks continue to decide reach. Sharing applies to the advisory preparation.
The landing reports status parity. Byte parity comes from the standalone run.
Shem reviewed the diff at e11af3512 in Berth #9301–9305. The review found no
admission change and called for measured counts and explicit red evidence.
The station needs a steward ruling on whether shadow sharing suffices or a
separately authorized cutover before anyone claims full consolidation.
Local recovery files are under `genesis/a2o/reports/recovery/ci-three/`.

| Jenkins dev | Rust Style Gate | Selection | Paid result |
|---|---:|---|---|
| [2717](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2717/) | 392.110 s | would run | success |
| [2718](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2718/) | 392.756 s | would run | success |

Stage durations come from wfapi and the paid comparisons from the console logs.
The prior local cold and warm baselines were 245.325 s and 56.866 s. Two local
simulations with a temporary test signer took 48.385 s and 47.656 s, averaging
15.3% below warm. The cache fixtures exercise missing and corrupt artifacts,
untrusted signatures, changed dependencies, compiler settings, different
workspaces and verified hits. Production reuse needs a steward-approved
immutable builder, independent validator, key provisioning, rotation and
revocation. Changing V2 authority requires a separate ruling. Report live
savings only after two optimized Jenkins builds. The landing below remains subject to formal review.


## Landing on dev at 21:08:33 UTC, 19 December 2026

Brit fast-forwarded `1f6514835547` through `2ec263023cb0` to `e125f7b5125b`.
The hook reported all clear in 2,077 seconds. The lease was released after
six seconds. The device published 13 receipt refs. Shem independently reviewed
the landed range and checked all 88 inventory pins (Berth #9375–9377).

The following lines are from the local worktree ci-three at
`genesis/a2o/reports/recovery/ci-three/landing.log`. The entire hook printed
one method line. The full tree and ten project readings share nine scopes.
The authoritative checks still run separately for distinct scopes.

```text
[rust-style-shadow] method=bafkreia7h6ctlgwo27gqfhgtrrurbixn5l2zqibjpqjoilcjknvbx74f5a preparations=1 parsed_sources=2398 companion_parses=83 prepared_ms=17766 scopes=9
[rust-style-shadow] full: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] elohim-sdk: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] eprfs-live-corpus: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] cargo-bridge: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] rust-style-checker: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] jenkins-bridge: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] orchestrator-tree: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] doorway: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] eprfs: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] memory-ceremony: v1=0 prepared-v2=0 verdict=match
[rust-style-shadow] elohim-storage: v1=0 prepared-v2=0 verdict=match
```

[Jenkins dev 2722](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2722/)
checked out the same tip and succeeded. The paid Rust stage took 395.816 s.
The full-tree shadow matched with 2,398 primary and zero companion parses.
The console and archived actual build graph show no downstream dispatch.
The landing's Doorway Jenkins observation was unavailable. This supplies
neither a signed gate-only receipt nor an optimized production timing.

### Mutation and detached evidence

At `e125f7b5125b`, `gate-key-moves-input.test.mjs` probed 25 projects with
22 probe commits in 107.6 s. All 25 changed identity on a declared input.
In `gate-key-moves-read.test.mjs`, 22 read rows moved. The audited read
sets of elohim-compute, elohim-live-session and hc-dbtool were empty.
Both negative controls caught the deliberately ignored dependency.
For seam-contracts, consent-grant, elohim-error and elohim-settings both
probes tested landing identity only. They lack step fingerprints and remain
ineligible for reuse. The hook log above includes the per-project results.

The sampler chose Doorway from two candidates after settlement with
`GATE_REEXEC=on`. PID 1396323 was still a shell. The detached run agreed with
the green from `b259a0f29` on key `5dabf5feb576`, recorded enrichment
`bafyreihukflmkejvawdr7pau4ejueyo4han3gbtw3d3chsntr7vmmi5lv4` and removed
its worktree. Shem separately reported an unattended EPRFS agreement at
`19ce2f8be9aa` in #9369, enrichment
`bafyreiawts2malgunip3mdyyl7nzxyzeyab4vn5yryxrwzthdr3gbzxoaq`.
The shell case leaves custom Node executable names untested.

Shem reconstructed CD-sample-session at the landed tip with 62 passing tests.
Review `bafyreihrmiutnk3e6zi5bhfgsbnwsixopttj3wowys6ly3yvf5plfub6ai`
requested evidence with a nonempty caller and an unavailable comparison.
The follow-up compares the session ID and owner PID of the gate environment
at landing with the detached execution through digests in sampler scratch.
It checks owner availability at launch. The comparison covers the landing
caller. Historical signer identity and continued owner liveness are separate.
The fixture compares direct and restored gate child inputs, exercises both
mismatches and a legacy lease owner, and retains the genuine red case.
