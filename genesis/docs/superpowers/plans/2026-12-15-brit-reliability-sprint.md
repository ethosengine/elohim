---
id: brit-reliability-sprint-2026-12-15
title: Brit reliability and unattended feedback
status: active
date: 2026-12-15
class: process-meta
process_subdomain: feedback
steward: human:matthew
serves: [private-feedback-loop]
cites: []
---

# Brit reliability and unattended feedback

**Goal.** Matthew can read a sibling's recorder failures from one device while the sibling has no agent running. A developer can tell which supported command form is missing and list the files changed by a conflict resolution.

**Proposed timebox.** Five working days starting when the implementers take the work. Two workstreams can proceed independently. The roles below describe work to claim. No peer has committed to a deadline, a push or continuous laptop uptime.

| When | Device and integration work | Brit work |
| --- | --- | --- |
| Day 1 | Reconcile both handoffs with current dev. Start gates and diagnose the ThinkPad host limitation. | Reproduce both failures on the target release and add failing journey tests. |
| Days 2–3 | Activate two devices as soon as integration clears. Add deferred-queue health reporting. | Distinguish known missing forms. Implement combined file listing. |
| Day 4 | Check the verified release declaration and repeat the unattended pull. Seek the third device's reading. | Compare supported output with Git fixtures. Check failure paths, update the declaration and qualify the candidate. |
| Day 5 | Reconcile each device's receipts and record coverage gaps. | Verify the installed build on an affected device and decide what can close. |

## Starting evidence

The [recovery sprint](../sprints/2026-11-27-feedback-contract/next-brit-sprint.md) recovered ThinkPad's 256 gap notes as 18 records, then 15 delayed results as 15 more. At 22:36 UTC on 15 December, all 1,753 observations remained and both queues were empty. A gap counts a recorder problem. It cannot identify a failed command.

Shem last reported 253 waiting notes out of 256, all refused. No subsequent drain receipt is available. Ethosengine's backlog is unknown. Both siblings had fresh, complete peer views, yet the serving policy had feedback disabled. The fetched dev tip `e68136b3` lacked both the steward feedback setting and the deferred drain command. Recheck those facts before integration. A direct report, a fresh connection and a received summary answer different questions.

## P0 — Establish unattended coverage

### BR1 · Integrate the two existing deliveries

- [ ] **BR1-gate** — The reviewed suite inventory covers the Brit feedback changes on current dev (serves private-feedback-loop)
- [ ] **BR1-land** — The reviewed Brit and EPR integration reaches dev and passes Edge validation (serves private-feedback-loop)

Start with the [16 December handoff](../sprints/2026-11-27-feedback-contract/next-brit-sprint.md#resume-at-br1-gate) before using the older bundle history below.

**Integration role.** Check the destination first for equivalent or replayed work. The FB-4a series starts on `b97b26f2` and ends at `7637ffcf13`. Shem verified those three commits. The recovery series adds `2f85cda50` and `2a2f2177f` in order. Its bundle is verified locally. Confirm receipt separately. Keep attribution and review both series before a coordinated landing.

Reconcile the peer service and policy with current dev. Review the combined changes to `genesis/orchestrator/suite-env.mjs` and compute the bootstrap inventory fingerprint from the reviewed merged file. Neither branch's fingerprint can stand in for that review. Run the selected gates in the integrated checkout, including the orchestrator tree suite, EPRFS, Rust style and A2O. Rerun the three `@feedback-recovery` scenarios. Record the landed revision and the actual installed release and policy on each device.

**Exit.** The integrated revision passes its normal hook. In a new worktree session, preparation followed by two successful status checks produces one private observation and zero gaps. A legacy checkout retains its original bytes until explicit offline migration. Keep the namespace investigation in BR7 independent of this landing.

### BR2 · Prove the household pull

- [ ] **BR2-live** — ThinkPad counts one eligible Shem recorder gap summary across an unattended restart (serves private-feedback-loop)
- [ ] **FB-4a** — a summary of a term is carried between the steward's own devices (serves private-feedback-loop)

**Device maintainers, after BR1.** Start with ThinkPad and Shem. Use standard release follow and supervision. Check `just status device` for the running release, rules and exchange. On each affected device preserve a private baseline and check capacity before recovery. Use the [two queue procedures](../sprints/2026-11-27-feedback-contract/next-brit-sprint.md#recovery-on-a-device-running-this-revision). Report aggregate counts only. Leave foreign, conflicting and unreadable files intact.

With only the sibling service running, read `epr peer feedback --json` from the other device. Use an eligible existing gap on its verified release. Compare the claim, release, reporting device and session count with the sender's reading. Repeat across a service restart and a second exchange. With consent disabled, require a fresh receiver to acquire neither a summary nor a private observation. Keep raw records, arguments, paths, diagnostics and invocation tokens on their device.

**Exit.** One real peer summary is counted once, unchanged after restart. The receiver gains no private occurrence. Record per-device coverage and the last observation day. A historical summary cannot certify present queue depth. Use local drain receipts for that. If no eligible event exists, record the missing live witness and keep this item open. A third device can join later without blocking the two-device proof.

## P1 — Fix reproducible failures

### BR3 · Distinguish known unsupported forms

**Brit CLI maintainer.** In an isolated checkout with private state and cache directories, run `brit bundle --help` and `brit format-patch --help`. On 0.3.20 both exited 2 and produced the same unknown-capability claim in one session. This fixture explains why the category is ambiguous. It cannot identify the historical commands.

Extend the fixed declaration and parser mapping in Brit's `brit-cli/src/feedback`. Give the two known missing commands distinct declared identifiers. Test the existing push --force-if-includes claim separately from an unknown command. Keep arbitrary spellings in a closed fallback. Preserve the original exit status and diagnostic behavior. Implementing bundle or format-patch is outside this item.

**Exit.** The two fixture commands leave two distinguishable records. Repetition within the session adds none. A made-up option containing a private sentinel contributes no user text to the claim, store or spool. Validate the emitted declaration against the existing schema. All command claims retain device-only reach.

### BR4 · List files in a combined merge diff

**Brit revision maintainer.** Reproduce `brit show --name-only b97b26f2846ba043d3ccd96a8ff05274e69ff3c2` in Elohim. Brit 0.3.20 refused because the resolved habit register differs from both parents. The 0.3.23 source still expects refusal in `tests/cli-journey/tests/show.rs`. Split that test by output mode. Reuse the existing combined-path calculation in `gitoxide-core/src/repository/show.rs`.

**Exit.** On a synthetic conflicted merge and the Elohim merge, compare stdout bytes and exit status with Git in the same environment. Include a path differing from only one parent, a clean merge, several revisions, and a filename requiring quoting. Preserve the existing refusal with empty stdout when any requested output mode remains unsupported. Check ordinary commits and first-parent summaries for regressions.

**Stretch.** Add `--name-status` only after per-parent status columns match the oracle. Full patch output needs a separate fixture suite for hunk ranges, parent columns, binary changes and modes. Keep those refusals until parity is demonstrated. A working file list does not close the whole combined-diff claim.

### BR5 · Show delayed results in device health

**EPR device maintainer.** Extend the existing feedback recorder check in `elohim/eprfs/epr-cli/src/device/arrival.rs`. Reuse the bounded deferred reader. Show local pending, foreign and unreadable counts separately from recorder gaps. Suggest `epr feedback drain-deferred --root <checkout> --dry-run --json` for locally recoverable work.

**Exit.** A device with zero gaps and one delayed result visibly needs attention. Status changes no file. An unreadable queue reports unknown coverage. A foreign result survives a local drain. A successful local drain clears only the local count. In a mixed queue, foreign entries remain and unreadable coverage stays unknown. A second drain stores zero additional results. Exercise this in an isolated state home.

## P2 — Improve evidence and delivery

### BR6 · Verify release attribution

**EPR and Brit maintainers.** Follow [FB-2d](2026-11-28-feedback-fb2-device-reading-plan.md). Compare the verified current release with the session pin. Bind the declaration to the release that supplied it. Use the existing explicit producer view for the rehearsal. Keep absent, invalid, stale and unknown emitters distinct. The verified 0.3.20 declaration contained 72 device-only claims.

**Exit.** Valid, tampered, missing and mismatched fixtures produce distinct evidence or an explicit refusal. No delayed invocation becomes a session. An automatic declaration lookup remains pending the steward's choice of how to obtain the declaration. Any wider sharing requires a separate reach decision.

### BR7 · Diagnose ThinkPad publication compatibility

**Device and gate maintainers.** Reproduce the shift fixture's UID mapping refusal on ThinkPad and compare the same fixture on an admitted host. Record the OS, effective prerequisites, precise failing step and a supported remedy. Provide an early diagnostic if the host cannot run the fixture.

**Exit.** The unchanged shift suite passes on the repaired host, or the limitation stays open with a verified handoff to a capable integrator. Keep the gate enabled. ThinkPad may volunteer to publish when it can meet the gates and remain available.

## Closeout and scope decisions

- **Minimum release** requires BR1–BR5, the Brit upstream checks, the attested Elohim pin, and a repeat of the two command probes with the installed release on an affected device. Record candidate tests and installed observations separately. If integration runs long, retain tested changes as candidates and leave live acceptance open.
- **Reprioritize on day 4** only from eligible claims for the same release and observation window. Rank by distinct affected devices, then sessions, then recency. Count each device once. Exclude expected refusals and unknown coverage. Current sharing permits recorder summaries only. Keep BR3 and BR4 justified by reproducible local cases until wider evidence is authorized.
- **If time runs short**, drop stretch output modes first, then carry BR6 automation and BR7 remediation forward. Preserve the privacy checks, live witness and replay tests. Record outcomes in the existing sprint journal and the private-feedback-loop habit with no status change unsupported by evidence.
