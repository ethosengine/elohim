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

## What do we intend to remember?

A document enters scope when someone adopts it as a record to rely on, alone or with others. Every such document needs a governed home. Include legacy prose even if nobody has linked it to a habit yet. A reference can remain a reference. Only the obligations it carries need a place in the work.

Saving a private draft does not graduate it. Chats, personal memories and unadopted drafts can fade without review. When an author graduates a decision into a plan, a backlog row or a claim, follow that record at its chosen reach. A future reader should be able to recover the decision without the conversation.

## Read one flow

Run `epr flow planning --on genesis/docs/superpowers/plans/2026-12-26-doorway-naming-plan.md`. Each section starts with at most five entries. Use `--limit 2 --offset 2` for the second pair or `--json` for the same bounded projection. The plan body CID identifies the observed source. Revisit the first page if the source or evidence changes. Direct links give the reader a choice of where to go next. They add no stations to this flow.

Use `epr flow stations --sprint --on <plan>` for evidence and `epr flow context <plan>` for the claims behind it. In the absence of a visible claim, check peer freshness and coordination before taking work. Counts describe the observer's evidence. They grant no authority.

## Prepare the loop

Start a new feature at Inventory. Check the relevant prerequisites before advancing each station. An unchecked item on another branch does not block an independent read. For doorway naming, continue at Fidelity on the revised plan. The unchecked preparation work can proceed alongside this comparison. Check it before claiming wider coverage.

- [ ] **Inventory** — The planner can find legacy surfaces and report omissions (serves planning-converges)

- [ ] **Satisfaction** — Only product work explicitly linked to an ask can discharge it (serves planning-converges)

- [ ] **Placement** — The reader can distinguish unplaced needs from work with a governing habit (serves planning-converges)

- [ ] **Coverage** — The reader can distinguish capture, declared work and evidence on one flow (serves planning-converges)

- [ ] **Ceremony** — A successor can resume the authorized feature without repeating completed effects (serves planning-converges)

- [ ] **Measures** — A participant can challenge a convergence reading from its sources (serves planning-converges)

Read the [convergence design](../specs/2026-12-29-planning-convergence-design.md) before comparing the baseline with the new reading. Preserve the distinct historical meanings of a promise. An outstanding product obligation can have a complete planning record.

## Run a bounded shift

- [x] **Doorway-naming** — A new participant can distinguish the implemented relay from the outstanding discovery journey (serves planning-converges)

- [ ] **Fidelity** — A reader can account for each original concern and explain the order of the surviving work (serves planning-converges)

- [ ] **Generalization** — An unrelated feature and a contested historical claim can each be reconciled independently (serves planning-converges)

- [ ] **Maintenance** — New planning drift is visible after the initial population has been reviewed (serves planning-converges)

The Doorway-naming check covers the earlier planning pass with concerns. Fidelity still needs to verify the revision. All nine doorway product stations keep their own status.

## Compare meaning and order before repeating

Use the original sources at the shift’s `planning.sourceRevision` as A. For the doorway example, read the sources linked by the doorway plan at `668bd6236a8b325712ed0986c2716dca7575ba48`, before the first pilot. Have a reader reconstruct their promises
before seeing B, the governed result. Compare both ways in the fulfilment report named by the shift’s `--report` argument. Each concern
needs a surviving address or a reasoned decision. A duplicate can share a station. A broader
station can absorb only the conditions it actually verifies. Keep the remainder as a distinct
task, backlog intent or open decision. Retirement requires evidence and a ruling from the steward responsible for that work.

Test the order by asking what fails if a predecessor is missing. The doorway pilot at
4958dba055 passed its reader check but omitted the A3 prerequisite and resolver choice.
The revised plan shares one deployment between two independent checks. Its final station
needs both results and the client journey. The [doorway plan](2026-12-26-doorway-naming-plan.md) keeps design waiting for conductor retry evidence (A3) from the conductor team or a sequencing ruling from the steward. EPR only computes ordering within the habit.

Before generalizing, challenge one misleading positive result, inspect a missing edge,
and repeat the pass without changing its inputs. A repeated read alone cannot prove
that a second authoring pass would make no changes.

## Review a stopped claim

Keep the ask on its station. Attach the finding to the original commitment and bring unresolved cases to `planning-converges/Maintenance`. Silence leaves ownership unknown. A confirmed exit calls for a successor or a steward decision. Check a successor against the original promise and preserve any earlier evidence. The steward responsible for that work can release the old responsibility once the handoff or retirement is justified. Release leaves the work and its evidence intact. Only the person authorized to delete that material can approve a separate deletion after checking retention duties, dependencies, history and unique evidence.

## How much can each group carry?

Check what the substrate can store, index and recall. Separately, ask what each collective can keep current and act on. A team may have room to work while its parent has no room for another decision. The reverse is possible too. An unknown limit stays unknown.

Keep detail where people can act on it. If another group must decide, offer only what it may see and needs to handle. For example, the wider group may need to resolve the order of A3 and doorway design. The conductor team keeps its own tasks. If the receiving group is full, the sender keeps the pending request and a reason to revisit it. Spare capacity elsewhere never expands permission to share.

## Test for planning stasis

A plan can be stable while the work is open. Can the next person find the promise in the spec, the order in the plan, the outcome at the station, the next step in a task, or the continuing check in a habit? Use only the homes that help. Link to a shared decision once. A reference needs no task. Keep held work off the active list with a reason and a condition for reconsideration.

For this feature, every live obligation needs a next action or a named decision maker and a reason to revisit it. Stay within the active habit limit. Repeat the comparison without the original conversation. The same inputs should produce the same answers and no new records. Withhold a required document and the reader should see the gap. A blocked review cannot establish stasis. Report each collective’s result separately. A stable local plan says nothing about the rest of the hierarchy.

## Decide when to stop

Read `epr flow planning --inventory` to select a starting point. Even the last page covers only active plans and specs. Compare the recorded documents at the same revision with `epr flow report placement --ledger --json`, local indexes and governed handoffs. Keep omitted documents visible for placement. Use the memory ceremony for corrections, held work and evidence outside active plans and specs. Inspect row identities with `epr flow backlog --unplaced --json`. Give the participant only the rows belonging to the selected feature.

A planning pass fulfils no product station. It ends with the independent review, the fresh reader's judgment, and the remaining product work visible. A campaign ends only when every recorded document has a governed home or authorized disposition and each obligation is accounted for. Group decisions reserved to authors and stewards at the end of each shift. Record which evidence is still unavailable. An empty page proves nothing about the remaining corpus.
