---
id: brit-feedback-recovery-sprint
title: Recover Brit feedback before choosing the next command fix
date: 2026-12-15
status: OPEN
steward: human:matthew
serves: [private-feedback-loop]
---

# Next Brit sprint

Matthew reported a full Brit feedback spool on Shem. On ThinkPad a fresh checkout with the repository’s feedback policies reproduced a refusal on the first capture. Initializing an isolated store with no legacy writers let the same capture succeed. That makes checkout readiness the first repair to test. A gap note records a missed observation. It cannot tell us which Brit operation failed or even whether one failed.

## Baseline on 15 December 2026

| Device | Brit | Waiting gap notes | Retained bytes in the main checkout | Capture rejections reported by that store |
| --- | --- | --- | --- | --- |
| Shem, peer report at 17:32 UTC | 0.3.23 | 253 of 256, all refused | 5,796,478 of 7,340,032 | 0 |
| ThinkPad, initial local read | 0.3.20 | 246 of 256, including 243 refused | 5,238,987 of 7,340,032 | 0 |
| Ethosengine | Unknown | No report | Unknown | Unknown |

ThinkPad later reached 248 notes. The new reader counted 14 sessions affected by recorder refusals across waiting and retained records for the verified current release. On ThinkPad 236 waiting notes named a missing migration. Shem has supplied no diagnostic breakdown of its refusals. Check the failing checkout roots on both devices before assigning a common cause. Neither main store reported hitting its active byte limit.

These baselines precede unattended household activation. The next comparison should use the same release and observation window where possible. Only compare distinct device counts for the same claim. Session totals across releases can overlap.

## 1. Establish coverage before changing the stores

Run the new EPR daemon and the policy together on the admitted devices. Check the installed CLI and daemon with `just status device`, then read `epr peer feedback --json`. The daemon checks for changes on startup and every five minutes. Its projection reads the local store and the bounded spool without removing notes. One claim from one device and release has one latest revision. No interactive session is required on a sender.

Record the observed devices, release, days and distinct sessions for each eligible claim. Inspect `localSpool` on the reporting device when investigating coverage. A fresh peer head shows that transport is working. A peer without a report has unknown coverage. A sibling report is a historical observation, even after a drain. It cannot certify current spool depth. No report counts as independent acceptance.

**Exit check.** Two unattended peers exchange a declared recorder failure. Repetition leaves the same count. With no consent, no report originates. Neither raw notes nor diagnostic strings reach the receiver. Compare the household readings before ranking further work. Keep any device without evidence explicitly pending.

## 2. Repair capture at worktree preparation

The EPR and worktree preparation maintainers should test a new checkout, an already prepared one and a checkout holding legacy records. At the intended checkout root, check the policy, state and ability to record before enabling automatic capture. Keep test tools in a separate state home. For legacy state require a quiescent cutover and verify every retained record remains readable. Never run an automatic migration against concurrent writers.

**Exit check.** The first Brit invocation in a prepared worktree leaves one reading for the session. Repetition does not multiply it. A fixture refusal affects only the fixture. A refusal preserves Brit’s command result and the device status reports the gap.

## 3. Recover the backlog on each affected device

Check capacity against the intended private store and preserve the baseline. Use `epr feedback drain-spool --root <checkout>` on that device. Reconcile drained, skipped, unremoved and remaining notes. Investigate skips individually and leave their evidence intact. Verify a second drain of unchanged input records zero new gaps. A full spool places a lower bound on missed observations.

**Exit check.** A new capture succeeds, a repeat inventory shows no unexplained loss, and the following worktree session leaves no new migration refusal.

## 4. Select the next Brit change from eligible claims

The installed Brit 0.3.20 declaration gives every claim device-only reach. EPR’s recorder failures are separate. Keep command outcomes private. For a subsequent Brit release, explicitly review which actionable claims may reach the steward. Bind its validated declaration to the verified release under [FB-2d in the device reading plan](../../plans/2026-11-28-feedback-fb2-device-reading-plan.md). Reject unknown emitters and claims outside that declaration. Never infer permission from a claim’s severity.

**Selection rule.** Reproduce one eligible capability gap reported by the most distinct devices on the affected release. Break ties by affected sessions, then by recency. Record expected refusals separately. Verify the fix by rerunning the failing operation on an affected device and checking the feedback reading after the new release. If peer evidence remains absent, finish capture recovery and leave the command choice open.
