---
name: planning-convergence
description: Reconcile recorded documents one capability at a time. Use for a plan EPR, a resumable planning shift, or a review of governed sources and unresolved claims.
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

## Decide what must survive

Start with what a person or group deliberately recorded for future use or coordination. Include legacy documents still missing a governing link, even when they are prose. A session chat, personal memory or working draft can fade without review. Do not search private stores, require transcripts or count their absence as loss. When someone graduates a decision from a conversation, follow only the recorded decision at its chosen reach. A local commitment can serve one person's discipline.

For each feature, compare the recorded documents at the pinned revision with `epr flow report placement --ledger --json`, the planning inventory and backlog rows. Check the relevant document directories, indexes and governed handoffs for omissions. The planning inventory covers active plans and specs only. Deduplicate by source address and revision. Trace each recorded document to its governing home and purpose, or carry its address and placement question in the existing report. A reference or history can stay a reference or history without becoming a task. Keep uncertain graduation with the author. Missing access leaves coverage unknown.

## Recover the original intent

Start with the legacy feature and ask where each promise lives today. Current evidence can show that an existing station already covers a promise. A change in priority still needs a separate decision. When the question starts with a completed flow and asks which governed plans should change, leave it for `planning-converges/Maintenance`. Keep the affected links visible without reopening those plans during this pass.

## Choose a scope

1. Read the outstanding corrections with `epr flow concerns --corrections --json` before scanning the population. Inspect retained shifts and their receipts before launching anything. Resume an eligible unfinished pass first.
2. Page through `epr flow planning --inventory --json`. Filter the backlog and its `--unplaced --json` view locally to addresses in scope. Never put a corpus dump in a brief. Compare with placement, focus, the active habits and current station presence. Choose witnessed corrections, then current WIP, blockers and remaining legacy surfaces in that order. Use the plan path to break ties. Keep missing plans and ambiguous matches visible for placement. A theme match is a lead only.
3. Read `epr flow planning --on <plan-path> --json` and `epr flow context <plan-path>`. Read at most five entries per section by default. Continue a section with its nextOffset as `--offset N` and the same `--limit` (1 to 20). The observer and its available evidence can change without changing the source CID. Treat absent claims as unseen here. Keep private recall local and never expand a peer’s disclosure. Follow direct links through `relatedNodeIds`, sealed citations and traces. Verify each against its source. Check the owning habit atoms and `epr flow stations --sprint --on <plan-path> --json`. Record local and household readings separately, including skipped items, missing or stale peers, unresolved identity and unavailable evidence. A failed read leaves the scope unknown.
4. Name one observable capability and its boundary in the brief. Where a plan is missing, establish its governed home with the author before starting a plan-bound shift. Follow the plans and habits in both directions until the set stops growing. Reserve that whole set for station adoption. Keep unrelated content outside the edit. If the set expands beyond authority, return the overlap for coordination. Only disjoint sets can proceed in parallel.

## Read the same work from another peer

Separate the shared artifacts and recorded decisions, the evidence this peer can see, and what this participant wants to focus on. A body CID identifies the body alone. Pin the relevant declarations and evidence separately when comparing views. Equal body CIDs do not establish identical links, ledger heads or disclosure.

Try two roles over the same permitted snapshot. Each can prioritize a different station while its identity, prerequisites and verdict stay fixed. A blocked item can be the most important thing to investigate. Keep personal rank out of shared records. A collective priority change needs its own authorized decision. Filter to permitted scope before ranking and paging. State when ranking applies only to one page.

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

Before reading the proposed result, have a reader reconstruct A from the original sources at the pinned pre-repair revision. Include prose, decisions, negative constraints, order, failure cases, checks and adjacent consumers. Bound the search by the capability. Identify unreadable or omitted sources. A missing source leaves coverage unknown.

Use the existing brief and report for the comparison. For each material assertion record its source passage, intended outcome, disposition, surviving address or decision, evidence and remaining uncertainty. Keep enduring handoffs in the relevant plan. Do not create another register.

- Preserve distinct actionable work as a station and its tasks. Catalogue an unscheduled ask at its backlog address. Keep an unresolved concern visible with the decision needed, who can make it and the consequence of waiting.
- Combine duplicates only when their outcomes and checks agree. For subsumption show where the survivor covers every condition. Carry any remainder separately. Keep both source routes.
- For replacement or retirement give the reason, evidence, authorized decision and successor if any. Preserve history. A proposed retirement stays unresolved until authorized. Recheck purported delivery on current evidence.

For each handoff name what the producer supplies, what the consumer requires and the check that would fail without it. Order only necessary predecessors. Keep independent branches parallel and join them at the first shared proof. Across habits link to the producer and put the prerequisite in the consumer's verification. Distinguish advisory order from a mechanically enforced gate.

Have a second reader compare A to B for omissions and B to A for invented requirements, stronger dependencies and weakened proof. Label new proposals. Test a missing prerequisite and a misleading positive signal. Report unexplained losses, unsupported additions and unresolved decisions separately. A pass with a silent loss or an unsupported addition needs revision. A documented open question can remain open. A missing decision blocks only dependent work.

## Reuse the work behind a link

Before adding a station, inspect the producer's actual assertion and the evidence it can supply. Match the source feature, scoped commitment and current verdict. A chapter title or a shared concern tag alone cannot establish the match. Reuse an equivalent check. Give only the uncovered outcome a new station. Preserve separate claims when the audience, version or required proof differs.

- For a prerequisite in the same habit, write `After:` on the dependent station. Read the reverse direction as “precedes”. A useful enabler may be optional. Describe that option in the plan without blocking the consumer.
- Name applicable validators with `Checks: concern:<tag>` or `gate:<project>`. In `Verify:` identify the producer, the exact result used, its scope and the remaining test. Keep the direct source link. Where a tag resolves to several sources, require the particular source and commitment before attributing a verdict. A check reference alone establishes neither execution nor acceptance.
- Keep plain navigation in `relatedNodeIds`. Reserve `Satisfies:` for a verified backlog need. For a transformation, name the process, its inputs and its outputs. Distinguish using evidence from consuming a resource. Report actual production, use or consumption only from the corresponding REA records.
- Test both directions from the consumer and the producer. Reproject in isolation, replay unchanged and compare the original commitment CIDs, ledger and declarations. Regress a synthetic input there and identify every affected consumer. Report local work state and supporting evidence separately. If a reader needs a manual join, disclose that gap. Never infer a board move, approval or global state from a link.

## Apply only supported changes

- Preserve backlog addresses and row numbers. Keep unscheduled asks as intents. Resolve duplicates, ownership and substantive changes with the appropriate author or steward. Identify the reason and surviving source for historical material. Never infer acceptance from a checked box, a status label or the presence of code.
- Use `station-keeping` for declaration, adoption, lineage and ordering. Keep narrative in the plan and the verification promise in the declaration. Use `After:` only for real dependencies in the same habit. Skip adoption when all lines already reference established stations. Commit each declaration verb before the next. Re-read the affected scope after adoption and follow the skill's sealing and independent revalidation steps.
- Join a verified backlog ask to the station that answers it using `epr flow station satisfy <habit>/<name> backlog:<slug>/row-<N>`. Use the file address for a file-level ask. A proposed link stays in the brief and report until authorized. Do not attach product asks to the planning commitment to clear the backlog.
- For previously ticked work, preserve authorship, original commit and evidence. Reconstruct under a separate bound valueflow with current checks on dev and report exactly what was rechecked. A failed or unavailable check leaves product work open. Do not implement the product as part of reconciliation.
- Draft positional mappings for the steward after declarations land. Leave another author's disputed placement, policy holds, substantive memory decisions and missing authority pending. Continue independent authorized work. Batch decisions at shift end with the exact subject, evidence, recommendation and consequence.

## Review a claim before letting it go

When a writer stops, inspect the exact commitment, owner, intent, successors, fulfilments and outstanding dependencies. Route uncertain dispositions to `planning-converges/Maintenance`. Keep the original work on its station.

- **Unknown** means the owner is unseen or a deadline passed. Check with the owner. Preserve the claim.
- **Interrupted** means the owner can resume. Revalidate the shift and preserve completed effects.
- **Unassigned** means the owner has confirmed exit and no successor is known. Keep the ask visible for reassignment or a steward ruling.
- **Superseded before fulfilment** requires a verified successor for the same intent. Check that the successor covers the whole obligation. Return any remainder to the station.
- **Superseded with evidence** requires a review of prior results, conflicts and unique evidence before release.

Record the category, evidence, successor or open decision and review home with `epr flow note --on <commitment-CID> --kind observation --reason '<finding>'`. Reuse an unchanged finding. Ask the steward to retain, reassign or dissolve the old responsibility. Record the ruling and its basis against the claim. Dissolution alone grants neither delivery credit nor permission to delete. Require a separate ruling by whoever has deletion authority over that material. Check retention duties, dependencies and unique evidence. Preserve the claim history, successor links and decision. If any check is unresolved, keep the material.

## Check capacity at each boundary

Read the substrate budgets for retention, indexing and recall. A short page limits one read. It says nothing about what a collective can keep current. Use `epr flow memory collective` to identify the responsible collective and its parent. For each affected scope, check the decisions, work in progress and continuing checks its people can maintain under their own agreed limits. Report unknown limits as unknown. Never infer a collective quota from storage headroom, a page size or another group's workload.

Keep the source with the smallest competent scope. Where another scope needs to act, check source locality and disclosure first. Offer only the permitted decision, dependency or exception and a resolvable reference when allowed. A full sender may still ask for a decision if the receiving scope confirms capacity. If the receiver is full or its capacity is unknown, keep a new question with the sender and name the review trigger. A question already received stays visible there as a dependency while disclosure remains permitted. Neither case transfers the underlying work. Never promote work simply to clear pressure. Follow memory-ceremony for any graduation.

Test both directions. Fill the child's active workload while the parent has room, then reverse them. Local work must stay findable and the parent must receive no private detail. A parent waiting on a decision can show that dependency without copying the child's backlog. Report stasis separately for each observed boundary. A local pass cannot certify its parent or siblings.

## Check what the same word meant

If two sources use a term differently, compare the promises before merging their stations. For example, a device can discover a job without prompting while a live session still agrees to run it. Keep the stronger execution condition open.

1. Look beside the plan for `<plan>.meaning.json`. Read `epr flow planning --on <plan> --convergence --explain --json`. Follow each section’s next offset. Compare the two scopes, shared conditions, exclusions, differences and conflicts. With no proposed comparison, record the ambiguity and the two original passages for review. A shared label alone supports no match.
2. Run `epr flow meaning explain <plan>.meaning.json <left-source> <right-source> --json` against the two governed sources. Require both entries of `sourcesLocated` and the same proposal CID before relying on the reading. Use `epr flow meaning compare <proposal.json> --json` for a proposed comparison alone. Preserve source CIDs, evidence, counterexamples and unmatched predicate CIDs in the existing comparison. A missing or changed definition calls for a fresh reading.
3. For a Gherkin definition, link its repository path in the plan’s `relatedNodeIds`. The reader checks the first 32 feature links under `genesis/a2o/features/` against the cited bytes and passage. A changed scenario can leave the plan scope CID unchanged. Treat a missing match as an open question. Keep the structured review’s source list limited to governed Markdown.
4. The feature counts historical reports from admitted devices for that exact proposal. It separately counts devices that qualified a direct successor. Leave unavailable counts unknown. A qualification is a lead for review. Peer counts confer no votes or acceptance. Keep private evidence local. Any sharing requires separate authority and review of the exact CID.
5. Before citing agreement, check both collectives’ current mandates, evidence and withdrawals. The CLI’s `meaning reading` prepares a request. Only a verified response can support a claim about agreement. Keep the comparison advisory when that response is unavailable. A shared definition never closes the product station.

## Measure a feature before and after the pass

Read `epr flow planning --on <plan> --convergence --explain --json`. Keep the scope, method, source revision and evidence pins with the existing comparison. Compare like cohorts. Use `epr flow planning --inventory --convergence --json` for population totals. Follow a bounded page to the next feature. A missing report leaves semantic coverage unknown even if every checklist item was extracted.

A full fraction covers only the assertions in the report. Before freezing a shift, give an independent reader the original sources alone. Have them list promises from prose, exclusions, retirement conditions and later corrections alongside the checkboxes. When a task says it delivered several items, inspect the named revision and account for each item. Compare this list to the proposed mapping. A shared policy can link two stories with different proofs. Check what each source actually says about delivery and which verdict its reader can match.

If the reader finds an omission, repair the trace and repeat the comparison before dispatching the gates. Keep earlier counts with their dated inputs. A successful authoring process can still report a gap. Read its findings before treating the work as ready for review. Reconstruct the original promises and test the reverse trace for invented work. Challenge a positive result with a dated counterexample. Check both sources of a changed meaning. Keep unmatched conditions, missing dependencies and decisions visible. Record lost conditions, false challenges, time spent and the reader’s disagreements alongside any reduction in review effort.

Use the optional structured comparison in `genesis/agentic/SHIFT.md`. When the steward authorizes an extract, put its `planningReview` path in the plan first. Seal citations and freeze the plan. Pin the entire file, including frontmatter, in the adjacent comparison. The body CID from `epr flow context` excludes frontmatter. Derive the extract from the delivered scope. Keep the original comparison available for replay. A revised source needs a new comparison and review. Keep the private report local. Share only a reviewed extract within its authorized reach. Compare the same feature with a peer receipt withheld. Separate the reviewed historical claim from what this participant can verify. The lens advises and challenges. It cannot accept a station, change priority, dissolve a claim or permit deletion.

## Test planning stasis

Can a successor act without rereading the whole feature? Use the smallest set of links that answers the question. A spec states the promise, a plan explains the order, a station names a checkable outcome, a task names a concrete step and a habit names a continuing behaviour and its check. Reuse the relevant homes. Never require all five for each document.

Check that each live obligation has a next action or a named decision maker and a condition for review. Keep held and historical work discoverable off the active list. Respect the active habit limit. If a new item needs attention beyond capacity, leave it pending for a priority decision. Do not reissue an unchanged obligation as a reminder.

For the selected feature, test that removing conversational context changes no governed answer and that an unchanged pass adds no work or evidence. Removing a required recorded source must expose a gap. A placement score alone cannot establish planning stasis. Distinguish a stable plan with open work from an incomplete review that cannot proceed.

## Verify and repeat

Use the existing implementer and reviewer dispatch contract. Run the owning gates, station history check and landing preflights. Seal citations through EPR. Follow the ceremony for diff regression and a fresh downstream reader. Give that reader the revised entry point and source routes alone. Can they identify the need, governing habit, station, evidence, remaining uncertainty and next action? Repair discrepancies and repeat independent checks.

Fulfil the planning claim only for a discharging outcome. Obtain the independent technical review on the newest fulfilled commitment and appointed acceptance on its exact evidence through `valueflow-authoring`. Preserve separate product outcomes. A sibling report is evidence with a stated basis. The home device judges acceptance. Record correction closures by exact CID, close the paired measurement and retain any unknowns. Use the existing report, chronicle and habit delta, then reproject. When publication is authorized in delivery mode, have one integrator coordinate one gated landing for the shift.

Reread the plan and inventory. Show which assertions changed, what remains open, which sources were omitted, the decisions reserved and the next eligible capability. Use native records for progress and the existing shift for recovery. Never maintain a second ledger. Before binding another shift, select the next eligible capability from the fresh inventory. Skip unchanged reviewed evidence on repeat. Reopen affected assertions when inputs change. Stop at the bound, on an explicit stop, or when a full pass finds no authorized progress. Report blocked and unmeasured work separately from convergence. A legitimate open product ask can be fully represented.

Prove the procedure with doorway naming, then an unrelated capability and a contested case. Repeat unchanged and check that no duplicate claims, declarations, edits or evidence were created.

## Local planning pilots

Start from the committed base in one retained worktree. Use the existing shift receipts and native station commitment for recovery. Check the original authority and deadline before every resumed effect. The two pilot addresses are in `.epr-meta/elohim/planning-pilots.json`. No pilot authorizes publication, product acceptance or another campaign.

Read `epr flow planning --on <plan> --perspective declaration --json` first. Then use `--perspective focus --explain --dependencies` on the same plan. Use `--focus <address>`, `--role reviewer|planner|implementer` and `--capability <habit>` only for explicitly declared preferences. They confer no permissions. Compare identities and freshness across pages. Follow `--impact --station concern:<tag>` back to every consumer. A direct validator needs one source and one current commitment. Treat an incomplete traversal or stale evidence as a hold. Expand with `--depth` and `--offset`. A plan may list optional contributions under `enablesV1` as `supplier/address -> consumer/address`. They open opportunities without blocking closure.

For each new shift, pin the full pre-repair commit in `planning.sourceRevision`. The launch commit belongs in `baseline_revision`. Carry both into acceptance so the next reader can test the repair against the original promise.

Freeze `planning` in the local-delivery contract and the original authorization. Pin plan, station, methodCid, authorityCid, coordinator claim, reader and replay operation IDs. Bind commitment, scope_cid, baseline_revision and deadline. Require separate native sessions and registered actors for coordinator, implementer, technical reviewer, reader and acceptor. Shared sessions can advise only. The coordinator may appoint an independent acceptor solely for this planning commitment during this shift.

Use the same authoring prompt for the writable operation and final read-only replay. Reconstruct the original evidence before reading the proposed remedy. Compare every source obligation with its surviving address and every new address with an original need. Include negative cases, decisions, duplicates, unknowns, regressions and a removed prerequisite. Read the committed result in a fresh session. Require the technical assessment to begin with `revision=<full SHA> fulfillment=<CID>`. The acceptor inspects the exact report, source, both comparison directions, gates, reader receipt, review, current dependencies and appointment before recording a decision. Keep unrelated product gaps open.

Keep the registered writer available for fulfilment. When the host prepares the native dispatch and pauses, have that writer run `just dev shift fulfill <id>` in the original session. Verify the exact event in the ledger. A different process cannot assume ownership by repeating the session ID. On an uncertain outcome use the existing recovery observation before any further action.

At each handoff inspect the shift status. On interruption revalidate the latest claim, receipts and current proof before resuming. End the independent read with `READER_PASS` only on success. End replay with `UNCHANGED` only if the same procedure would create no declaration, claim, edit or evidence. Record first-page relevance, misses, disagreements and cost through memory-ceremony. Record retain, revise, suspend or retire in the planning report. Suspended or expired methods need a new ruling. Keep the habit red until its checks and independent acceptance are established.
