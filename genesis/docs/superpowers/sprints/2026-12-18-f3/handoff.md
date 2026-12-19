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
