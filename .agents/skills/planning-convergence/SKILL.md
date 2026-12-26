---
name: planning-convergence
description: Reconcile legacy planning surfaces one capability at a time. Use for a plan EPR, a resumable planning shift, or a corpus sweep across memory, backlog, plans and station evidence.
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/planning-convergence.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/planning-convergence"
---

# Planning convergence

Can a new participant start at the plan, find the original need, and tell which work remains on this device and across the household? Reconcile one vertical capability per bounded shift. The plan EPR anchors the valueflow. Reserve **epic** for the protocol story that gives the work purpose. A feature can touch many plans, and a plan can cover several features.

Use the planning-steward agent to coordinate the pass. Where a runtime lacks that adapter, the caller carries the same duties and identifies the missing adapter. Keep the existing memory and valueflow roles independent wherever their judgments require it.

## Choose a scope

1. Read the outstanding corrections with `epr flow concerns --corrections --json` before scanning the population. Inspect retained shifts and their receipts before launching anything. Resume an eligible unfinished pass first.
2. Page through `epr flow planning --inventory --json`. Filter the backlog and its `--unplaced --json` view locally to addresses in scope. Never put a corpus dump in a brief. Compare with placement, focus, the active habits and current station presence. Choose witnessed corrections, then current WIP, blockers and remaining legacy surfaces in that order. Use the plan path to break ties. Keep missing plans and ambiguous matches visible for placement. A theme match is a lead only.
3. Read `epr flow planning --on <plan-path> --json` and `epr flow context <plan-path>`. Read at most five entries per section by default. Continue a section with its nextOffset as `--offset N` and the same `--limit` (1 to 20). The observer and its available evidence can change without changing the source CID. Treat absent claims as unseen here. Keep private recall local and never expand a peer’s disclosure. Follow direct links through `relatedNodeIds`, sealed citations and traces. Verify each against its source. Check the owning habit atoms and `epr flow stations --sprint --on <plan-path> --json`. Record local and household readings separately, including skipped items, missing or stale peers, unresolved identity and unavailable evidence. A failed read leaves the scope unknown.
4. Name one observable capability and its boundary in the brief. Where a plan is missing, establish its governed home with the author before starting a plan-bound shift. Follow the plans and habits in both directions until the set stops growing. Reserve that whole set for station adoption. Keep unrelated content outside the edit. If the set expands beyond authority, return the overlap for coordination. Only disjoint sets can proceed in parallel.

## Bind the planning work

Use `station-keeping` to find or declare the **remediation** station and commit its declaration before claim. Give it a check for the next participant's ability to find the evidence and next action. Keep the two-active-habit fence. The planning commitment covers reconciliation only. A product station answers a product ask.

Follow `valueflow-authoring` to register the actor, bind the claim to the newest commitment, and inspect the exact attribution in native context. Reuse a valid claim made by an observer. Keep the original plan EPR and revision, capability boundary, intent, scope and commitment CIDs, served habit, paths, checks, rulings and deadline in the existing brief and Objective. An unbound actor, missing scope or unresolved competing claim blocks that effect.

Use `agentic-developer` and the contract in `genesis/agentic/SHIFT.md` from the retained worktree. Preserve the native intent's scope CID even when the plan coordinates several habits. Do not substitute the plan path for a CID. The Objective's numeric measure tracks the selected scope. A zero count cannot stand in for missing evidence or an independent verdict.

- Launch with `just dev shift start <contract.json> --runtime codex` or the corresponding Claude runtime. Use the authorized mode. Rehearsal establishes no fulfilment. Local delivery ends at local acceptance. Delivery needs separate publication authority.
- On interruption, use `just dev shift status <id>` and inspect commitments, commits and receipts before repeating any effect. Revalidate evidence and use `just dev shift resume <id>` for an eligible shift. Preserve the original deadline and stop marker. Do not launch a nested shift from inside the selected shift.

## Reconcile the evidence

Open or resume `memory-ceremony` for this question. Measure the same scoped cohort at entry and close. Keep recall receipts private. Share an evidence packet with the exact assertion, inspected source passage or CID, current observation, uncertainty and next justified action. Include corrections and check MAP and roadmap currency. Account for direct reads separately.

| Lens | Question |
| --- | --- |
| Librarian | Which sources, paths, citations and checks still support this claim? |
| Historian | What changed, who delivered it, and what did the original evidence establish? |
| Cartographer | Which backlog heads, plans, habits, dependencies and checks cover it today? |
| Storyteller | What choice or outcome mattered to the person, and would the revised plan preserve it? |

One investigator can cover uncontested facts. Dispatch independent judgments on contested claims with the same bounded evidence. Preserve disagreement. Keep each memory batch to one or two surfaces by default. Read wider when an unresolved question warrants it. A shared document does not authorize a blanket rewrite or reseal.

## Compare the original concern with its governed home

Before reading the proposed result, have a reader reconstruct A from the original sources at the base revision. Include prose, decisions, negative constraints, order, failure cases, checks and adjacent consumers. Bound the search by the capability. Identify unreadable or omitted sources. A missing source leaves coverage unknown.

Use the existing brief and report for the comparison. For each material assertion record its source passage, intended outcome, disposition, surviving address or decision, evidence and remaining uncertainty. Keep enduring handoffs in the relevant plan. Do not create another register.

- Preserve distinct actionable work as a station and its tasks. Catalogue an unscheduled ask at its backlog address. Keep an unresolved concern visible with the decision needed, who can make it and the consequence of waiting.
- Combine duplicates only when their outcomes and checks agree. For subsumption show where the survivor covers every condition. Carry any remainder separately. Keep both source routes.
- For replacement or retirement give the reason, evidence, authorized decision and successor if any. Preserve history. A proposed retirement stays unresolved until authorized. Recheck purported delivery on current evidence.

For each handoff name what the producer supplies, what the consumer requires and the check that would fail without it. Order only necessary predecessors. Keep independent branches parallel and join them at the first shared proof. Across habits link to the producer and put the prerequisite in the consumer's verification. Distinguish advisory order from a mechanically enforced gate.

Have a second reader compare A to B for omissions and B to A for invented requirements, stronger dependencies and weakened proof. Label new proposals. Test a missing prerequisite and a misleading positive signal. Report unexplained losses, unsupported additions and unresolved decisions separately. A pass with a silent loss or an unsupported addition needs revision. A documented open question can remain open. A missing decision blocks only dependent work.

## Apply only supported changes

- Preserve backlog addresses and row numbers. Keep unscheduled asks as intents. Resolve duplicates, ownership and substantive changes with the appropriate author or steward. Identify the reason and surviving source for historical material. Never infer acceptance from a checked box, a status label or the presence of code.
- Use `station-keeping` for declaration, adoption, lineage and ordering. Keep narrative in the plan and the verification promise in the declaration. Use `After:` only for real dependencies in the same habit. Skip adoption when all lines already reference established stations. Commit each declaration verb before the next. Re-read the affected scope after adoption and follow the skill's sealing and independent revalidation steps.
- Join a verified backlog ask to the station that answers it using `epr flow station satisfy <habit>/<name> backlog:<slug>/row-<N>`. Use the file address for a file-level ask. A proposed link stays in the brief and report until authorized. Do not attach product asks to the planning commitment to clear the backlog.
- For previously ticked work, preserve authorship, original commit and evidence. Reconstruct under a separate bound valueflow with current checks on dev and report exactly what was rechecked. A failed or unavailable check leaves product work open. Do not implement the product as part of reconciliation.
- Draft positional mappings for the steward after declarations land. Leave another author's disputed placement, policy holds, substantive memory decisions and missing authority pending. Continue independent authorized work. Batch decisions at shift end with the exact subject, evidence, recommendation and consequence.

## Verify and repeat

Use the existing implementer and reviewer dispatch contract. Run the owning gates, station history check and landing preflights. Seal citations through EPR. Follow the ceremony for diff regression and a fresh downstream reader. Give that reader the revised entry point and source routes alone. Can they identify the need, governing habit, station, evidence, remaining uncertainty and next action? Repair discrepancies and repeat independent checks.

Fulfil the planning claim only for a discharging outcome. Obtain the independent technical review on the newest fulfilled commitment and appointed acceptance on its exact evidence through `valueflow-authoring`. Preserve separate product outcomes. A sibling report is evidence with a stated basis. The home device judges acceptance. Record correction closures by exact CID, close the paired measurement and retain any unknowns. Use the existing report, chronicle and habit delta, then reproject. When publication is authorized in delivery mode, have one integrator coordinate one gated landing for the shift.

Reread the plan and inventory. Show which assertions changed, what remains open, which sources were omitted, the decisions reserved and the next eligible capability. Use native records for progress and the existing shift for recovery. Never maintain a second ledger. Before binding another shift, select the next eligible capability from the fresh inventory. Skip unchanged reviewed evidence on repeat. Reopen affected assertions when inputs change. Stop at the bound, on an explicit stop, or when a full pass finds no authorized progress. Report blocked and unmeasured work separately from convergence. A legitimate open product ask can be fully represented.

Prove the procedure with doorway naming, then an unrelated capability and a contested case. Repeat unchanged and check that no duplicate claims, declarations, edits or evidence were created.
