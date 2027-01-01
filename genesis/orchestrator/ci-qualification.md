---
id: ci-qualification-2026-12-19
status: Draft
cites: []
---

# CI qualification, 19 December 2026

This report preserves the initial measurements and subsequent findings. The qualification base is
`775fc562c89c`. ThinkPad retains the CI comparison series.

## CD-jenkins-shadow

The Edge job runs the local doorway gate once in a gate-only build of a commit whose message carries
`[edge:gate-only]`, and archives `sponsored-gate.json` (`scripts/doorway-gate-observation.sh`).
`ci-harvest.py --attest <run> --branch PR-<n>` writes it to that commit's Edge note.
A missing artifact supplies no observation. Even when supplied,
an unsigned observation counts zero toward independent verification and cannot authorize reuse.

The operator must provision a separate Ed25519 service key and a steward-authorized
`grantsCarry` clause and Commitment on the auditing steward's device. Brit's closed
payload is unchanged. The proposed signed project convention is
`service:jenkins:gate-only:doorway`. Every project must carry that prefix. Use an
exact short branch name outside dev and main. The covenant issuer binds the local
device unless `--service-key <did:key>` names the service. That flag needs the
steward's own direct words in their main session, and it refuses a device's key:
`epr covenant record --kind grantsCarry --service-key <did:key> --project
service:jenkins:gate-only:<project> --ref <branch> --valid-until <time>
--direct-steward-response …`.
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

## Jenkins-carry-return: one missed gate, run elsewhere

`scripts/jenkins-supervisor.mjs` (`superviseMiss`) takes one miss that a device exported and returns a
record signed by the service key. `sponsored-carry.mjs wait` reads it on the requesting device, in
shadow. The heads of both files give the trusted inputs, the record's form and the adapter the
operator supplies. Only fixtures have run.

Before one real run, a person sets up:

1. The worker job, with its definition from dev, no credential in the pod, and a deadline of its own.
2. An adapter module for that job. It reads the exit from the container runtime, not from a file or
   log of the workspace, and it measures the closure before the candidate's code runs.
3. An Ed25519 service key file, mode 0600, outside the checkout and outside every worker container,
   and its did:key.
4. The steward's grant for that key: `service:jenkins:gate-only:<project>`, the exact short branch
   names, at most 24 hours, issued with `--service-key` (see CD-jenkins-shadow).
5. An `epr` on both sides that has `peer miss-export` and `peer miss-verify`.
6. A supervisor checkout that holds the candidate commit, origin/dev and the execution root, a commit
   of dev's history.
7. The supervisor's config and the device's pins file, the state, outbox and inbox directories, and
   the copy of records from outbox to inbox.

## Jenkins-early-warning

To hear of a red while you go on working, push the candidate to a `self/` branch and open a draft pull request. The run dispatches Edge, and also `elohim-eprfs` when anything in the pull request selects it. If the last commit message carries `[edge:gate-only:doorway]`, Edge runs the doorway device gate alone. It skips the storage gate and every image build, and its result is the gate's own. A gate that ended without a verdict is red. Without that tag Edge runs the full set as before, and a name other than `doorway` stops the run. Use this for the steward's own branches only, because a pull request loads its Jenkinsfile from the candidate. Keep to one Edge run at a time. The result counts for nothing in a landing, which still owes every gate it selects.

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
That testimony remains separate from local measurements. The unattended comparison is below. The sampling ruling and Shem dependency review are recorded below.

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
See the [decision brief](ci-rust-style-decision.md) for the pending authority decision.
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

## CD-key-moves follow-up, 19 December

The steward counts one opt-in comparison per eligible dev landing on Ethosengine and Shem. The default stays off. With `GATE_REEXEC=on`, a settled dev push with reusable candidates on an idle device selects the oldest execution. Skips and unavailable session comparisons supply no agreement. Steward ruling recorded on Ethosengine as `bafyreieutgwok65bpcvjbu2a7zzexs3qlexkm6rtqsdarkxiozxrcnauv4`.

Shem reported CD-sample-session approved at `8cbe3cac4199` in #9400, review `bafyreihmgnjfrwnmpszhlcefgt4dtufugiaplnudeygmmjmwypdmi7bnh4`. Its acceptance is in the [device queue](ci-acceptance.md). The prerequisite is satisfied on Shem. At `3574d36d5f3c` the unattended Ethosengine run selected orchestrator from two candidates and agreed on key `894d8cbb3106` with the green at that commit, enrichment `bafyreigutb4tm5vimijt7n5nf33ybno3eqjmf62x66yswypymceey6i6yu`. Together with Doorway and the reported Shem EPRFS sample above this demonstrates both devices.

### Disagreements retained across devices

These extracts pair each Ethosengine ledger verdict (`success=true`) with its later enrichment (`outcome=red`). Another checkout can read the findings here without access to the private ledger. Neither later evidence nor the steward ruling reverses either red.

| Project and original green | Red landing and closure | Original verdict and red enrichment |
|---|---|---|
| elohim-storage `59b00bc14` | `71f6f69c8` on `d4de1e352379` | `bafyreie7fnn3lbmd7mdae62eb6lfq5iegchdtpeff4d5zl6w2ule3t6tby` → `bafyreicyzo2uzpvoh67kphau3lsa27rzhhqbwtpgcuj7qhphxm4fwzwj7i` |
| eprfs `da86a723973b` | `2aa890da075d` on `e6b5d74e090d` | `bafyreigzqsauw7pvt3zfhpouwskirabq22vjpibeamr5yfr4r7qfdtrcnq` → `bafyreicnmytlofjkgyepyucha4ve5lqq7onxv4e5phihlm4oyrp6bpkpoy` |

Storage assumed a nice 19 parent could never spawn at 10. A disposable thread now probes permission. The focused test passed at normal priority and nice 19 with and without CAP_SYS_NICE. The nice 19 gate passed with 4,991 library tests and three ignored. At `72aa7df9c` the new key `408cc5e3b8db` agreed (`bafyreicrcw3kitbhdsifx4xpnpr4pok4dy4fzf2q6urhmrvtfv6gnph7ci`). For EPRFS see the owner isolation fix and 49-test replay above.

### Revalidation for commitment bafyreigwuisg365a4exlq7xdukvdoreuwh6a5tlzisj6igifdpefjj3qjm

The registered implementer renewed the claim for this session, preserving `bafyreighaopbv3hshjdgn5lmdn2ag2merufg4gdfs2jakmfx5j2hl7bemy`. The main ledger's declaration lacks the later After edge. The dev declaration requires CD-sample-session, satisfied above.

With pinned submodules available and TMPDIR set to /var/tmp (the existing /tmp/.git invalidated the private-directory fixture), 157 tests passed across the mutation, bootstrap, declared-read audit, landing and hook suites. The first input run in this pass used `3574d36d5f3c`. The read run after fast-forward to `48e38756ad50` moved 22 sets with the same three empty sets and four landing-only exceptions listed above. Both deliberately broken keys were caught. The landing fixture restored nonempty caller ID and owner PID, rejected changed values, a dead owner and a legacy worker, detected a busy device and retained a real failure as red. All 28 enrichment tests passed separately, including missing candidate and result digests, cleanup on failure and stale scratch. The existing fixtures cover these failure modes. Local logs are under `genesis/a2o/reports/recovery/ci-fable-dec/`.

At fixed base `48e38756ad50` the repeat passed 118/118, including bootstrap inventory, declared-read audit and all 25 input moves from 22 probe commits (68.5 s). The four projects without fingerprints still cannot reuse.
