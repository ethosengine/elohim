---
id: thinkpad-station-c-f3-ci-20261218
status: active
---

# ThinkPad handoff for Station C, F3 and CI selection

## Station C remains open

Brit da7ec27a1bec3ea77dd226170bb4f37c9514ab39 passed CI 50414468098. It failed the new explicit_leases journey on a valid fast-forward with a local replacement. The receiver reported missing necessary objects. The push must use the real object database through pack construction, including when a lease is supplied.

Brit 0502d5fb837eafa532c0aac6bcfb85a5d38ab441 on run-ci/thinkpad-brit-station-c passed the 21 lease tests and 24 regular pre-push tests. The 20 MiB ordinary test passed separately. The reduced-trust ownership test needs chown authority. The corrected candidate also needs CI 50433858929 and fresh joint review before main. Keep the pinned compiler recipe. No tag until main CI, Nexus and the manual release workflow qualify the same commit.

At Elohim 1549d5a720fb91305240e4c8b7ff20e2212e5649 Ark passed 30 filtered tests with the candidate reader, including the derivation round trip. The other-uid test was ignored. Brit passed 52 build note and 77 derivation and library tests. Epochs 1 and 2 lack a signed commit. A copied epoch 2 note still verifies for its closure. The selector uses its attachment as a diff base, so the joint review must explicitly decide whether that use is acceptable. Only epoch 3 signs the commit. Do not infer a commit witness from a legacy signature.

## Private F3 trial

Session 01a28c29-cd3a-7351-8fbf-7cd4668c2d44, Shem session d07191f5-bd48-47fb-ba46-dd6d038ab4cd. Recovery directory on ThinkPad is genesis/a2o/reports/recovery/station-c-1218. Use fixture.sh with the session and a fresh path to regenerate objects offline. Installed Brit 0.3.20 lacks init and commit-tree. The fixture uses Git plumbing only in the new private directory.

The two devices derive identical commits from a fixed empty tree. Berth carries the head advertisement and request through the admitted peer exchange. Receiver-side Brit uses a local file transport. This tests a remote request with pre-positioned bytes. It does not establish that the exchange carries arbitrary Git packs or that production F3 is ready.

The client reads the folded inbox and checks both sessions, device DID, exact ref range and base. The matching advertisements #8966 and #8969 authorize one request, #607. Preserve request.json and do not resend it. Shem confirmed receipt in #8972 and paused compilation under CPU pressure. Wait for the signed results and check each private ref, stale and divergent refusals, authorization and replay refusals, retained tips after restart, suspended mirroring, merge and restoration. Report receiver times separately from peer message latency.

## Jenkins selection remains open

ThinkPad commit 4342dccc05c9fb37ae8b89e9f10ab2e89992c2af adds the five stage predictions. CI_STAGE_SHADOW=off disables them. Only an identical paid comparison from the preceding successful job run can predict a Rust skip. Preserve the original path selector as a separate reading. Jenkins MCP initialized with a session crumb and returned build 2710 before integration. That build does not count. After integration collect ten qualifying executions with all five lines and actual results. Investigate every disagreement. CD-jenkins-shadow still requires its separate gate-only landing. The integrator owns the Elohim Brit pin after SSR.

## Evidence at 03:50 UTC on December 19

ThinkPad, integrator via Berth #8971 and #8980, and Claude-family review #8975, #8976 and #8985 hold on Brit 0502d5fb837eafa532c0aac6bcfb85a5d38ab441 and the conversion at Elohim 1549d5a720fb91305240e4c8b7ff20e2212e5649. Ark retains the witness pointer. Legacy epoch migration remains a separate Elohim issue pending device rollout. The pinned build in scripts/ci/build-brit-linux.sh used docker.io/library/rust@sha256:30a9c647e188457aac6e0bd3f9d73ae725dc3f36e57a2808ba3dde653c7c6db8.

ThinkPad took 23m50s. Shem took 36m46s and reported identical hashes in #9001. Native isolated EPR ingestion and both independent closure calculations returned bafyreiaowzv6fpxhqqxrbofrjpseopqzovwhgp2zbbx2cdtiyorkc5kxhu. The candidate archive installed, upgraded from 0.3.21 and rolled back. Interrupted replay recovered on an isolated 128 MiB tmpfs. The native, Nehalem and Haswell CPU checks passed. The no-upload Nexus preflight verified existing crates up to the new gitoxide-core 0.65.2 dependency, unavailable until main publishes it.

| Linux executable | Candidate SHA-256 |
| --- | --- |
| brit | b79588f830c9d235a14ce369472556efc146ad1f58f55fd5ed0100096af59c5c |
| brit-build-ref | d937f127432b45a6dbd2cbfe7fa7c56ec6daafd95e784b2f56743f71fe178264 |
| brit-rebase-retained | 7db3a778aa3de783b53b07c80287184c084e0c76e9e8204658d300adf1dd4dff |
| brit-verify | 69ff4b56d6b213ac4afa09281da4cfbba8f7a8e3d9ce6f918c976065ad47e268 |

### Settlement testimony

Shem #8984 verified the imported advertisement by adding the receiving fold's via field. ThinkPad reversed that binding with FlowRecord::cid, recovering bafyreidiradkypmb6k4c2tcr4bp46tt427ophe3u2j7ma7adcvlw5nxoue for #8966. The device exchange carried the authorization. The two push processes and receiver ran on Shem, with a separate offline forge fixture. The clock covers shared race start to winning push completion on Shem only.

| Fixture | Winner | Milliseconds |
| --- | --- | ---: |
| 01 | right | 1159 |
| 02 | right | 46 |
| 03 | left | 44 |
| 04 | left | 44 |
| 05 | left | 47 |
| 06 | left | 45 |
| 07 | right | 54 |
| 08 | left | 44 |
| 09 | right | 48 |
| 10 | right | 45 |

Median 45.5 ms, nearest-rank p90 54 ms including the cold run. Berth #9002–9005 report ten single winners, stale and divergent refusals, reopen with fsck and both tips retained. Base 435e63d81489a38c6caf9b924b45d756b1b814f2, left bd96b60fedd73bc010b439246d9aaa11a0d082bf, right a42e0a8d7ade3c1677802a271881ab21b0292c34. The offline forge stayed at base until reconciliation. Each accepted head advanced to merge 279336b15f89c79b2e4e02adc0feaa38e046709a in 41–64 ms and the restored private forge followed in 40–59 ms. The driver refused wrong-device and replay requests. Shem holds genesis/a2o/reports/recovery/f3-transport-shem-20261219 with SHA256SUMS digest e7edf0a4757885822fb921281dfc009c48679b1eb43c4a2983e9853da1cc0f7a. ThinkPad holds the folded testimony, not a second copy of the raw results.

Receiver enforcement is a separate test. Run receiver-test.sh with the 0.4.2 bin directory first on PATH. This local journey uses synthetic Berth input and real receive-pack. Empty inbox refused, admitted base advanced, stale and divergent retries refused, both tips retained, merge advanced, replay refused. Reopen is not a device restart. Production F3 stays open.

The CI branch now ends at ee7cc02b00daac8a55b9005443b5c09216f2f271. The reviewed inventory includes the updated suite and Jenkinsfile. The three dispatch and coverage tests passed.

### Receiver enforcement on Shem

At 04:01 UTC ThinkPad recomputed the imported CID bafyreihv67msze4ewza46l4k2yohyyas7ih3rifbg4clihxsjheadgka7i for request #607 using the native record payload and the sender via slot. This matches the CID Shem gave in #9007. The fold is the signature verification boundary. The hook does not recheck signature bytes.

Shem #9012–9015 report a fresh bare receiver with an independently written pre-receive hook checking the folded request and CID before each update. Both valid racers can pass the hook. The receiver locks the ref and checks its old value to decide the winner.

| Fixture | Winner | Winner ms | Merge ms | Forge catch-up ms |
| --- | --- | ---: | ---: | ---: |
| 01 | left | 247 | 265 | 45 |
| 02 | left | 248 | 274 | 47 |
| 03 | left | 236 | 251 | 45 |
| 04 | left | 277 | 288 | 51 |
| 05 | left | 253 | 242 | 36 |
| 06 | right | 241 | 259 | 44 |
| 07 | left | 264 | 232 | 43 |
| 08 | left | 257 | 259 | 48 |
| 09 | left | 249 | 249 | 48 |
| 10 | right | 250 | 289 | 45 |

Shared start to winner 236–277 ms, median 249.5 ms, nearest-rank p90 264 ms. Forced loser replacement, replay and rewind each failed ten times. Invalid bindings, multiple updates, deletes, stray refs and skipped edges all failed without moving refs. The receiver ran 72 fresh hook processes. Sender retention refs were checked by the driver. Shem recovery directory genesis/a2o/reports/recovery/f3-transport-shem-enforced-20261219 has SHA256SUMS digest 4428f915f828e15631746efef4cd0e9806f9adfb64156569d617e85982940305. These are peer-reported measurements. A full device restart and a cross-device Git data path remain open.

## 2026-12-19 publication and restart evidence

[Brit 0.4.2](https://github.com/ethosengine/brit/releases/tag/brit-v0.4.2) is public. Annotated tag 25be6a1eaa05beff50f0dd2985feac89dbbf2ba7 peels to reviewed 0502d5fb837eafa532c0aac6bcfb85a5d38ab441. Candidate 50433858929 and main 50442442011 passed the required checks. The main reach and style hooks passed. Brit reported a feedback recorder gap after push. Nexus published four new versions and passed the clean consumer. A separate read matched all 74 packages. Manual workflow 50442449270 and tagged workflow 50453375222 qualified all three platforms.

ThinkPad downloaded all seven assets. All archive and embedded checksums, source pins, target and lock identities passed. The four Linux hashes and closure above match the release. The entire Linux archive matched the candidate. Isolated 0.3.21 → 0.4.2 → 0.3.21 and native, Nehalem and Haswell checks passed. See published.log, published/closure.log and registry.log under the ThinkPad recovery directory. The Windows executables each differ from manual qualification in 24 bytes of PE timestamps and CodeView IDs. The advisory x86-64 Windows eight-writer test saw Git refuse a scratch notes write before publication on the first attempt of both CI runs. Keep that investigation separate from the passed release contract. The Elohim pin remains with the integrator pending SSR.

Shem signed restart testimony #9032 and #9033 covers three enforced fixtures. No server persists between pushes. With zero fixture processes, fresh processes reopened the same stores with an empty environment. Winners left, right, right and both proposals survived. After merge a second reopen found clean object graphs, both retained tips, the accepted merge and a refused forced replay. See genesis/a2o/reports/recovery/f3-transport-shem-restart-20261219 on Shem, SHA256SUMS digest a31ee2f7d9279d939f77d1a920361c4c01fa3543f4c90e11c9dac79e523a1c44. This covers receiver-process recovery. Device reboot, cross-device pack delivery and production F3 remain outside this result.

The CI handoff ee7cc02b00daac8a55b9005443b5c09216f2f271 was replayed by Shem as a5c2ab02e8ff on 2aa890da075d. ThinkPad compared the Jenkinsfile, scripts and tests byte for byte and verified the updated inventory hashes. Jenkins 2711 predates integration. CD-jenkins-shadow still needs its own gate-only observation.

## 09:22 UTC checkpoint

Shem #9083 independently downloaded the public Linux archive and checked both checksum files. Its independent build and the download matched all four hashes and the closure. Main CI attempt 2 also passed the advisory Windows retry. These results complete the release evidence. They grant no authority to move the Elohim pin.

CD-ci-stage-selection remains 0/10. Shem #9092 began landing a5c2ab02e8ffa956cbec37215f084a155e1604f9 from self/shem-slot3-ci-stages. ThinkPad last folded Shem sequence 165963 around 08:48 UTC. At the checkpoint the forge still served 2aa890da075df4d3a3f1f7f579ca8e3a44003bb5. Jenkins MCP returned zero prediction lines for 2712 and 2713. The former ran eprfs with RUN_CLASS=build, leaving CD-jenkins-shadow open. No jobs were triggered.

1. Confirm the integrator's landing and actual Jenkins checkout before counting runs. The integrator owns dev. Check whether the peer already transferred before retrying anything.
2. Read elohim-orchestrator/dev via Jenkins MCP getBuild, getBuildScm and searchBuildLog. The recovery helper sample.py accepts explicit build numbers. Inspect all five stage entries, skipped or interrupted stages, Rust results and previous paid build identity. Exclude incomplete runs. A skip needs the same comparison key, job and earlier successful paid result. Investigate each mismatch.
3. Use natural builds or serial MODE=status validations on an idle integrated job. Check the landed Jenkinsfile still excludes execution and deployment for status. Keep production decisions unchanged. Record ten qualifying builds and their predictions before closing.

## 2026-12-19 revalidation at 97371f036f28

**Release correctness passes the joint review scope.** The gitlink, clean source and published Linux build identify 0502d5fb837eafa532c0aac6bcfb85a5d38ab441. The archive verifier checked the source, lock, claims and embedded hashes. All four Linux executables matched the candidate table above. The independently computed closure is bafyreiaowzv6fpxhqqxrbofrjpseopqzovwhgp2zbbx2cdtiyorkc5kxhu. The binary alone labels its source unverified.

ThinkPad reproduced the joint review (#8971, #8975–76, #8980 and #8985). All 21 lease tests passed, including force, replacements, missing history and misleading cached ancestry. The 24 ordinary pre-push tests and separate 20 MiB case passed. Build notes passed 37 reader, 13 format and two v3 vector tests. The 77 derivation and library cases included signature tampering, unknown epochs and noncanonical bytes. Ownership cases requiring chown remain unmeasured.

**Station C stays open.** The copied-note test confirmed the legacy gap. Epochs 1 and 2 lack signed commit identity. Epoch 3 rejects a moved signed note. Migration or a ruling on legacy attachments as diff bases is still needed. Ark passed 30 cases with the previous test executable against unchanged Ark sources, including conversion, witness retention and the published reader round trip. All 184 evidence and 74 reader, task and shadow tests passed, including the real note write.

The opt-in Ark task stopped before signing because its fixture omitted reviewed tool probes. Local commit 667738f07 supplies the declared probes and checks them on ordinary runs. With F1R_TEST_ARK and BRIT_BUILD_REF_DERIVATION_BIN both set, all 20 task tests passed without skips, including signer mismatch refusal and the signed round trip. This overlaps the 74 above. A private mount supplied just and Node on the fixed system PATH. See task5.log and task-final.log in .worktrees/reval-1219/genesis/a2o/reports/recovery/station-c-1219. No runtime or admission policy changed.

### Private F3 transport

ThinkPad session 01a28e8d-2221-7443-af14-11fe0e451bb3 matched Shem session d07191f5-bd48-47fb-ba46-dd6d038ab4cd on device did:key:z6Mkm5deEA87WrC3PDDGjkZwnWhUGhwHS43UinXhy5N6bowj. Advertisement #9143 bound fixture-01..10 to base 873b6c3ac3061a108d6fe161aaef7245143ea5a2. Do not resend request #643. Native FlowRecord recomputation gives advertisement CID bafyreibq3c4knfikrrilfai6mhgx3mdvaypvgzr6bo5li4ze4eo2qrg4em before import and request CID bafyreig62i73ncpbjt26auoggxl2rxucty7k3xr6ahlww3bvjmicw3nkxm after import on Shem. See advertisement.json, request.json, cas-record.json and binding.log.

The local preflight used a synthetic inbox and pre-positioned objects. All ten races kept both proposals, rejected unauthorized, stale, divergent and replay attempts, reconciled and restored a private mirror. ThinkPad median 104.5 ms, nearest-rank p90 127 ms. Exclude these times from the Shem comparison. See local-only/push.jsonl for all 90 push outcomes.

Shem confirmed both CIDs and one admission in #9149. Signed observations #9150–52 report ten single winners (B A A A B B B B A A). From shared start to winner the ten times were 254, 274, 262, 283, 255, 278, 301, 298, 274 and 271 ms. Median 274 ms, nearest-rank p90 298 ms, up 34 ms (12.9%) from 264 ms. This small sample cannot establish a cause. The receiver allowed 30 and refused 42 updates across 72 hook processes. All 12 malformed or unauthorized cases left the ref digest unchanged. Forced loser, replay and rewind failed in every fixture. All four stores passed fsck. Three fresh-process recovery trials passed with replay refused after reopening. The first attempt used stale #607 constants and was excluded.

ThinkPad retained the folded observations in testimony.jsonl and recomputed CIDs and statistics in retained.log. The underlying logs remain on Shem. Under genesis/a2o/reports/recovery its f3-transport-shem-enforced2-20261219 SHA256SUMS digest is 8e6a193cfdbcad16fd15928389d3d7be43ee0ac0e89d5637e3fa18427d473e77 and f3-transport-shem-restart2-20261219 is 602c7747350ff365864ccaae27f6a364a1cc4a86d7cc61281ca1a629f38b5a76.

Shem #9154–56 confirmed both retained tips and ten refusals each for stale leases, matching-lease divergence and forced replacement. The script withheld split-state mirroring and all ten reconciled refs fast-forwarded. In a separate ThinkPad outage control, all ten attempts failed while the private forge was absent, then advanced on restoration and refused stale retries (offline.log).

Only the base and empty tree began on Shem's receiver. Its senders built the proposals locally and delivered loose objects via local receive-pack. Berth carried authorization between devices. Production F3 stays open pending a measured cross-device pack transfer and full device recovery.

**Receiver cleanup needs independent review.** Shem found seven incoming object directories with one file each after seven rejected Brit pushes and none after five Git refusals. ThinkPad found 30 empty directories with pre-positioned objects. Starting with just the base and tree reproduced retention of the rejected left object on candidate and published 0.4.2 with an explicit lease and installed 0.3.20 with a plain push. Refs stayed unchanged. See quarantine.py and quarantine.log. Review requested from Ethosengine in #649.

Shem #9157–58 added four separate offline trials with fresh refs and commits, without replaying #643. The forge disappeared before racing or after settlement. All four offline attempts failed with refs intact. All four restored to the same digest at base, refused a wrong lease, advanced to merge 2f70932a, and refused replay, stale and divergent attempts. The SHA256SUMS digest for f3-transport-shem-forge-offline-20261219 is 68fc1d970c24233a17c6d406a96c0e5acc8343f307278c59961711c85f506491.

### CI selection remains open

Jenkins MCP confirmed #2714 at a5c2ab02e8ff and #2715 at 97371f036f28. All five stages predicted execution and ran in each. Both paid Rust results were zero. Distinct comparison keys 6f65972b…a4dde and 1d4b617d…d9047 gave no matching success. See jenkins-2714.json and jenkins-2715.json.

Natural build #2716 succeeded at 8610b3f48f8c. All five stages again ran as predicted. The older path selector predicted a skip because none of the 14 changed paths matched Rust style inputs, and the paid run passed. The full comparison key changed to 7adb94ba…6d6f. That prediction was to run. Count 3/10 with no incorrect skips and no full-key skip yet. See jenkins-2716.json, changes-2716.json and path-2716.json. The log search for RUN_CLASS or gate-only returned no matches.

The idle job denied Job/Build to anonymous. No status job was scheduled. Collect seven further natural runs or use authorized serial MODE=status runs on an idle job after checking its dispatch guards. Run python3 -B check-ci.py from the recovery directory. For a skip, verify the preceding successful job's paid result, comparison key including base, head, both trees and tool versions, and current paid success. Require at least one justified Rust skip. CD-jenkins-shadow separately needs its gate-only witness.

### Receiver regression and comparison audit, December 19

Run `python3 -B quarantine.py /absolute/path/to/brit` from this directory. The disposable receiver starts with only the base and tree. Published 0.4.2 refused the first leased update, kept the ref and left an incoming directory. The local 0.4.3 build from the changes in 83e7c2c1a passed three refusals and the subsequent acceptance. Brit's explicit_leases journey also checks a verbose post-receive hook. Fresh Shem authorization and release qualification remain outstanding.

The v2 comparison review supersedes the historical 3/10 count above. Jenkins #2698–2713 had no comparison archive. #2714–2716 archived v1 hashes without the tool and settings inputs needed to independently reproduce them. The source snapshots alone rule out a skip on #2716. Its baseline and head both hash to e33bd8b7…, while #2715 compares 6d9565dc… to e33bd8b7…. Retain the 15 path observations separately. No older run counts for v2. The CI change at 017e99c7c can land independently. Collect ten qualifying natural runs including a justified Rust skip and check every paid outcome.

### Brit 0.4.3 publication and receiver verification, December 19 UTC

[The public release](https://github.com/ethosengine/brit/releases/tag/brit-v0.4.3) is annotated tag `7dd092eac35dcdb54249ea3416691d63fa8d398e` at `8cc1150df3fb1258eb226d420ed386d828ab90a1`. Main CI 50510715679 had refused the changed gix-fs 1.0.4 lockfile on 83e7c2c1. The correction restored three unrelated resolutions to 0.4.2. Only nine package versions moved. Candidate CI 50520997191, manual qualification 50520998649 and [main CI](https://github.com/ethosengine/brit/actions/runs/50531610642) passed, including Nexus and the isolated registry consumer on main. The read-only publisher then matched all 74 packages. A macOS dependency download timed out on the first tag run. [Attempt two](https://github.com/ethosengine/brit/actions/runs/50542395002/attempts/2) published all three targets together.

ThinkPad downloaded all seven assets and checked archive contents, checksums, source and lock receipts. Linux passed the peer exercise, the quarantine test and isolated 0.4.2 to 0.4.3 upgrade and rollback. The four Linux executables matched both independent builds from `scripts/ci/build-brit-linux.sh` with Rust 1.100.0 and image `docker.io/library/rust@sha256:30a9c647e188457aac6e0bd3f9d73ae725dc3f36e57a2808ba3dde653c7c6db8`. Shem #9320 independently computed the same closure `bafyreid24duak6clfi3rdkvyfxfeydyq6eugzgvwan7zwwrvcjakvphsim`.

| Linux executable | SHA-256 |
|---|---|
| brit | `a138b57bbf524bff926483ec158709ec26a09561837442bfccea123de3b59595` |
| brit-verify | `f758aa5ffbbb8ed09c48eeb2043c6ccde4081737e59544051f31371d6ba58b57` |
| brit-build-ref | `d937f127432b45a6dbd2cbfe7fa7c56ec6daafd95e784b2f56743f71fe178264` |
| brit-rebase-retained | `2d2d24551842218f2f41b42fcabf9e64b36a0c04d8096355ae78619a07cf8bb5` |

Shem #9321 used fresh advertisement #9280 and request #673 once. Ten private races passed, all twelve receiver refusals held, quarantine was empty, three restarts passed and four offline forge recoveries passed. The earlier #666 run measured zero incoming directories after each of seven hook refusals, versus seven left by 0.4.2. The stores were on one device. Cross-device pack transfer and production refs remain outside this evidence. Completed local receives allow two seconds for shutdown. A slow receiver can still reach that deadline.

### Advisory comparison after landing 775fc562c89c

Shem landed the three handoffs through 30af7566, e982eab3 and e98e9ce4. #2717 and #2718 still archived v1. The first five verified v2 successes are #2719, #2721, #2722, #2723 and #2724. All five stages ran on each. #2720 was unstable and excluded. #2721 correctly looked back to #2719 despite matching #2720. Only #2724 proposed skipping Rust, with the same input lists, tool identities and settings as #2723 and key `925d4a5ad63fd16f3b7bc99e2c5ec71b0c8f8677f41a98d33f2883286decab4c`. The paid check passed. Continue with natural builds. No skips are enforced.

Recovery files on ThinkPad are under `.worktrees/ci-v2/genesis/a2o/reports/recovery/ci-v2/`. See published.log, published-closure.log, full-registry.log, shem2.json and paid-*.json. Run audit.py from that checkout after fetching dev. The audit checks the checkout and effective base, reconstructs both snapshots, verifies each key and predecessor, predicts before examining the paid result and checks all five decisions.

### Ten verified advisory executions, December 20 UTC

Shem landed the verified gitlink in 3791a4a6a and the unprivileged fixture fix in 8c6ddfe66. [Jenkins #2727](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2727/) passed on that head. The comparison counted ten successful natural runs through #2729. Each ran Deduplication Guard, Checkout, Rust Style Gate, Post-flight Health Check and P2P Validation (Advisory). All 50 decisions were checked. The four stages that require fresh information always predicted a run. Rust predicted seven runs and three skips. All ten paid Rust checks passed, with zero incorrect skips.

| Build and receipt | Previous success | Checkout | Key prefix | Rust prediction |
|---|---|---|---|---|
| [#2719](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2719/artifact/comparison.json) | 2718 | `775fc562c89c` | `a20b1cece412` | run |
| [#2721](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2721/artifact/comparison.json) | 2719 | `1f6514835547` | `65afa4638d1b` | run |
| [#2722](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2722/artifact/comparison.json) | 2721 | `e125f7b5125b` | `1b9f2ac23e50` | run |
| [#2723](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2723/artifact/comparison.json) | 2722 | `8cbe3cac4199` | `925d4a5ad63f` | run |
| [#2724](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2724/artifact/comparison.json) | 2723 | `3574d36d5f3c` | `925d4a5ad63f` | skip |
| [#2725](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2725/artifact/comparison.json) | 2724 | `48e38756ad50` | `925d4a5ad63f` | skip |
| [#2726](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2726/artifact/comparison.json) | 2725 | `d831c60040d1` | `925d4a5ad63f` | skip |
| [#2727](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2727/artifact/comparison.json) | 2726 | `8c6ddfe66fdc` | `51929c298577` | run |
| [#2728](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2728/artifact/comparison.json) | 2727 | `d3619bc5a135` | `ea3933da9b2b` | run |
| [#2729](https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2729/artifact/comparison.json) | 2728 | `12c501bfbedc` | `051917bb2d71` | run |

The full key above held across #2723–2726. For each proposed skip the previous build had paid for identical effective baseline and head snapshots, tool versions and settings. The checkout changed on every run. #2727 changed a checker test, and #2728 changed the baseline even though it only edited documentation. Both correctly proposed running. This completes the advisory check for CD-ci-stage-selection. Enforcement and CD-jenkins-shadow remain separate.
