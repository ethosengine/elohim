---
title: Unattended gate carry under a steward grant
id: unattended-gate-carry-plan
status: active
class: process-meta
date: 2026-12-02
steward: human:matthew
serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]
refines:
  - genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
cites:
  - "native-dev-tooling-over-peers-plan | Parent station F4-ask-unattended sets the end-to-end proof for these seven implementation steps. | sha256:b8bb15ecb06537a3 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "carry-watch-and-exec-root-machinery-design | Defines the carrier machinery, grant checks, gate evidence and rollout conditions for X1 through C3. | sha256:358c1779441266ff | path: genesis/docs/superpowers/specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md"
---

# Unattended gate carry under a steward grant

This plan refines the native developer CI/CD plan’s station F4-ask-unattended, EPR gap
`plans__2026-10-29-native-dev-tooling-over-peers-plan#22`. A carrier device detects a sibling’s
posted gate miss, obtains the local acknowledgement required by its grant, and performs the check.
The parent station’s proof is a landing that reuses that verdict without a hand-off cue to a session
on the carrier. The [carrier design](../specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md)
identifies the files, gates, and rollout conditions for each step.

## Delivery stations

- [x] **X1** — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result.
- [ ] **X2** — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change.
- [ ] **X2b** — Have the lander verify that the execution-root commit is in its own dev history and that the candidate’s covered machinery matches before admitting an `exec-root` record.
- [x] **X3** — Suppress tracked findings, cycle observations and reading writes during a carried gate while preserving the signed gate result.
- [ ] **C1** — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher.
- [x] **C2** — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`.
- [ ] **C3** — Enrol the watcher in the device manifest’s supervised processes through an authorised Edge roll.

Row 141 precedes C1. The integrator’s choice of milestone and the steward’s rollout decisions remain
as recorded in the design. From a projected checkout, use
`epr flow context genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`
for the seven assertions, their claims and acceptance. Use `epr flow ledger` with the same path for
the dated claims, fulfilments and notes. A later edit gives the plan a new content address. To read a review of an earlier version, pass its commitment CID to `epr flow ledger` in the checkout holding the records.

X3’s carried-run write checks landed in `9ff4c28af`. C2’s two native headline tests passed in the eprfs gate on integration candidate `83695ffc34`.

X1 passed its committed machinery checks at `985011b0f1`. The recipe key and the governance check use the same reader. Of 62 registry recipes on Shem, `schema-dna` and `reach-drift` returned complete inventories. The other 60 named unresolved lookups. Three additional gates use upstream attestations. The enrolled `schema-dna` gate ran its checker and recorded a green verdict. The lander still requires X2b to admit a carried verdict. X2 covers the installed files and executable lookups during a run. EPR records fulfilment and independent technical approval on commitment `bafyreicasnhi3xdv3nmz26jykapvb7ldkwony42cchnh6zewe2eekz7mvi`. Appointed steward acceptance is pending.

X2b is open. Its EPR commitment is `bafyreifrpnz4vtwfxncalprbzj35e6yvh4azgwmua2jpm2lrbyztmxy33y`. In the two-device trial before X1, the lander found the signed grant and checked the carrier’s execution root against local dev history. It refused reuse because the shared runner then had no complete lookup inventory.

To verify X2b, replay a signed carrier verdict for an inventoried gate such as `schema-dna` against a historical execution root in the lander’s own dev history. The lander must admit a matching candidate and refuse changed or unreadable machinery. That replay can use a controlled carrier record. Producing one during a real carried run also needs X2’s before-and-after checks. The parent Verify then needs C1 and C3 to start the carrier from a posted miss and the landing to reuse its verdict without a session cue.
