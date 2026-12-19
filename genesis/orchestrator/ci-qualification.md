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
| 8e5daafd51cb | eprfs | green after the automatic skip | bafyreie5oliav7sgvo4dhbj3x6nt2zrfuamn2g3jgodcjszenqwdxbm7xy |
| da86a723973b | eprfs | red | bafyreicnmytlofjkgyepyucha4ve5lqq7onxv4e5phihlm4oyrp6bpkpoy |

Shem also reported a jenkins-bridge agreement at 97371f036f28 in Berth #9148.
That testimony remains separate from local measurements. A fresh unattended
comparison and review are outstanding. Sampling stays opt-in pending a steward
ruling. The local session's main checkout lacks CD-sample-session and the linked
checkout refuses that envelope. Leave historical claims and reviews intact.

## CD-rust-style-scopes

The interval 8610b3f48f8c..775fc562c89c covered 28 scopes on one device.
UID 0 and UID 1234 each prepared 2,390 source versions once. The paired
qualification compared the primary JSON bytes and the two companion reports
with the separate binaries, including exit codes. All 28 scopes matched.
The non-root run needed a readable alternate for private object packs. The
runner's batch produced the same 28 rows, sorted by scope. The 16 fixtures
include a refusal caused solely by the safety check. V1 and both paid companion
checks continue to decide reach. Sharing applies to the advisory preparation.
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
savings only after two optimized Jenkins builds. Landing evidence and
independent review are still required.
