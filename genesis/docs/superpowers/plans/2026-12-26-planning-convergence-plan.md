---
id: planning-convergence-plan
title: Reconcile one feature at a time
status: Active
serves: [planning-converges]
relatedNodeIds:
  - genesis/docs/superpowers/plans/2026-12-26-doorway-naming-plan.md
  - genesis/docs/superpowers/plans/2026-12-12-backlog-items-as-intents-plan.md
  - genesis/docs/superpowers/plans/2026-12-20-station-roll-up-read-plan.md
cites: []
---

# Reconcile one feature at a time

An **epic** is a story about the purpose of the protocol. A **flow** is a bounded view of related work from the EPR a participant has opened. Two peers can read the same plan and have different evidence. The plan identifies the work. Each device can speak for the records it holds.

Start with the planning-convergence skill and the planning-steward agent. The first vertical is doorway naming. Its nine product stations belong to doorway-failover. This campaign owns the work of reconciling their plan. A reader should be able to find a requirement without taking on every feature that shares a dependency.

## Read one flow

Run `epr flow planning --on genesis/docs/superpowers/plans/2026-12-26-doorway-naming-plan.md`. Each section starts with at most five entries. Use `--limit 2 --offset 2` for the second pair or `--json` for the same bounded projection. The plan body CID identifies the observed source. Revisit the first page if the source or evidence changes. Direct links give the reader a choice of where to go next. They add no stations to this flow.

Use `epr flow stations --sprint --on <plan>` for evidence and `epr flow context <plan>` for the claims behind it. In the absence of a visible claim, check peer freshness and coordination before taking work. Counts describe the observer's evidence. They grant no authority.

## Prepare the loop

- [ ] **Inventory** — The planner can find legacy surfaces and report omissions (serves planning-converges)

- [ ] **Satisfaction** — Only product work explicitly linked to an ask can discharge it (serves planning-converges)

- [ ] **Placement** — The reader can distinguish unplaced needs from work with a governing habit (serves planning-converges)

- [ ] **Coverage** — The reader can distinguish capture, declared work and evidence on one flow (serves planning-converges)

- [ ] **Ceremony** — A successor can resume the authorized feature without repeating completed effects (serves planning-converges)

## Run a bounded shift

- [x] **Doorway-naming** — A new participant can distinguish the implemented relay from the outstanding discovery journey (serves planning-converges)

- [ ] **Fidelity** — A reader can account for each original concern and explain the order of the surviving work (serves planning-converges)

- [ ] **Generalization** — An unrelated feature and a contested historical claim can each be reconciled independently (serves planning-converges)

- [ ] **Maintenance** — New planning drift is visible after the initial population has been reviewed (serves planning-converges)

## Compare meaning and order before repeating

Use the original sources at the base revision as A. Have a reader reconstruct their promises
before seeing B, the governed result. Compare both ways in the existing report. Each concern
needs a surviving address or a reasoned decision. A duplicate can share a station. A broader
station can absorb only the conditions it actually verifies. Keep the remainder as a distinct
task, backlog intent or open decision. Retire work only on evidence and authority.

Test the order by asking what fails if a predecessor is missing. The doorway pilot at
4958dba055 passed its reader check but omitted the A3 prerequisite and resolver choice.
The revised plan shares one deployment between two independent checks. Its final station
needs both results and the client journey. The external A3 decision remains visible in
the design check. EPR only computes ordering within the habit.

Before generalizing, challenge one misleading positive result, inspect a missing edge,
and repeat the pass without changing its inputs. A repeated read alone cannot prove
that a second authoring pass would make no changes.

## Decide when to stop

Read `epr flow planning --inventory` to select a starting point. Follow every page for a population assessment. Use the memory ceremony for corrections, held work and evidence outside active plans and specs. Inspect row identities with `epr flow backlog --unplaced --json`. Filter that result before giving a participant a work brief.

A feature pass ends with the independent review, the fresh reader's judgment, and the remaining product work visible. A campaign ends only when every legacy assertion has a justified home or disposition. Group decisions reserved to authors and stewards at the end of each shift. Record which evidence is still unavailable. An empty page proves nothing about the remaining corpus.
