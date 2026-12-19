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
