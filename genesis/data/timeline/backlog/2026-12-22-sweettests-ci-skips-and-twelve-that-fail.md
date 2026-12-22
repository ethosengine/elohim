---
id: "backlog-sweettests-ci-skips-and-twelve-that-fail"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "CI skips every sweettest marked #[ignore], and twelve of those fail when they are run"
slug: "sweettests-ci-skips-and-twelve-that-fail"
written: "2026-12-22"
author: "gate lane, found while testing the vote author check"
status: "open"
priority: "high"
tags: [dna, sweettest, ci, recovery, coordinator]
---

# CI skips the sweettests marked `#[ignore]`, and twelve of them fail

A sweettest runs a packed DNA on a real Holochain conductor. Most of ours are marked
`#[ignore = "Requires packed DNA …"]`. A green DNA build does not run them.

## What CI runs

`elohim/holochain/dna/Jenkinsfile` calls `cargo nextest run` without `--run-ignored`, so nextest
leaves out every ignored test. Commit 1a6617142 (2026-05-24) dropped the option: it replaced the single
`--run-ignored all` run with four shards, and its message does not mention the change. DNA build 1574
(2026-12-22) used the full filter; of 197 tests, its four shards ran 103, all passed, and never ran 94. None of `attestation_coordinator` ran, and of `recovery_m4`,
`pillar_projection_mechanism` and `standing_policy_accumulation` only the tests that need no conductor
did. The root `CLAUDE.md` said the opposite until this entry was written.

## What fails when they are run

Run by hand on dev a7863dbea, each test in its own process, once with the lamad DNA of that commit and
once with a changed coordinator. The same twelve fail both times, at the same line.

| Test | First error | Cause |
|---|---|---|
| `attention_tending`: `create_and_list_succeeds`, `refresh_ttl_appends_timestamp` | the list is empty | product defect, already open as `list-my-tending-never-returns-entries` |
| `attention_tending`: `cross_agent_get_returns_none` | another agent gets `Some(Record)` | wrong expectation: the record's entry reads `Hidden` for the other agent and `Present` for the author, so the content stays private. The test should assert `Hidden`. The action is public: author, time, entry type and entry hash |
| `recovery_m4`: `m4_t13_create_recovery_request_lands_governance_action_on_elohim_dna`, `m4_t13_create_self_revocation_lands_governance_action_on_elohim_dna`, `m4_t18_dna_emits_key_revocation_envelope_on_self_revocation` | `Role not found: lamad` | the test mounts the DNA as role `elohim`; the hApp and the imagodei zome call it `lamad` |
| `recognition_participation_via_route`: `level_2_participation_records_weighted_economic_event` | `Role not found: lamad` | the same class: the test's app has no role of that name |
| `standing_policy_accumulation`: `feedback_signals_replicate_for_accumulation` | `Deserialize` in `create_feedback_signal` | the test sends `target_cid`; the extern takes `target_action_hash` |
| `pillar_projection_mechanism`: `pillar_projection_manifest_with_mechanism_ladder_round_trips`, `pillar_projection_manifest_without_ladder_validates` | `Consistency not reached` | not established |
| `standing_policy_accumulation`: `standing_policy_manifest_with_thresholds_round_trips` | `Consistency not reached` | not established |
| `session_human_via_route`: `session_events_and_onboarding_manifest_round_trip` | `Timeout waiting for peer info exchange` | not established |

The last four need two conductors to find each other. The device was busy during both runs, so load is
possible; it was not ruled out.

## What would close this

1. The role name and the input shape are corrected in the tests.
2. The four that wait for a second conductor are run on a quiet device and given a cause.
3. CI runs the ignored sweettests. It needs the memory for it: run as one process, `lamad` alone
   reached 18 GB, because the conductors of finished tests stay in it; nextest gives each test its own
   process. Turn it on after 1 and 2, or the DNA build goes red and holds the Edge deploy.
