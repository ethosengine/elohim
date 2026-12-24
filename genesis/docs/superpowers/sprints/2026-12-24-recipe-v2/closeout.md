---
id: recipe-v2-closeout-2026-12-24
status: review
---

# What the final readers could follow

All 266 works in the [inventory](closeout.csv) have had a full reading. The last pass covered the 214 previously scanned works and finished eight partial readings. It also reopened twelve earlier readings after the [author’s decisions](recommendations.md).

| Result since the [continuation](continuation.md) | Works |
| --- | ---: |
| Both readers preferred the revision and neither rated it harder | 186 |
| Existing wording retained | 77 |
| Citation updates only | 2 |
| Author’s decision on recovery time retained | 1 |

The 186 include 103 resource cards. Each card now asks a question a reader can take to the linked resource. The catalog metadata stays intact. The other 83 include guides, stories and manifestos. The [Values Forward](../../../content/elohim-protocol/values-forward.md) body and [benchmark](values-forward.benchmark.txt) stayed unchanged.

## What changed in the stories

The [worker’s account](../../../content/elohim-protocol/autonomous_entity/worker/README.md) lets Maria decline video and keep her station. A new cook can vouch for a lesson. The crew reconciles the account before using it. Maria can show her teaching hours without opening the rest of her profile. The cooperative pays her $28 an hour as Lead Steward during the transition. The network development pool helps fund that role. Her two missing hours come to $56.

An independent reader working from the worker guide and [individual scenarios](../../../content/elohim-protocol/autonomous_entity/worker/scenarios/individual.feature) recovered the right to bring a claim without footage, the duty to retain relevant raw footage of severe harm and the separate authority needed to inspect it. That exercise exposed a conflict about who could see a person’s profile. The teaching example now shows selective sharing.

[Marcus](../../../content/elohim-protocol/governance/appellant/README.md) had chosen his partner as his care contact. He challenges when the alert went out. Sarah’s council can uphold the decision and still take that objection seriously. Selecting reviewers at random makes it harder to handpick them. They still have to check for conflicts.

[Gertrude](../../../../data/stories/gertrude-grandma--as-account-claimant--social-recovery-with-help-from-family.md) gets her photos back while the reader is still with her at the mall. An afterword explains what the request excluded, how the key changed and why the old phone lost access. One reader preferred the old time target in the resilience guide. The author chose to leave people time to answer. The proposed revision of that guide did not advance.

## How to check the result

The [first readings](readers.csv) record takeaways, difficulties and passages worth keeping. The [comparisons](comparisons.csv) give file numbers, reading order, ease scores, reasons, objections and edition hashes. Two reverse readers confirmed they entered the preferred score first. The table restores file order for 17 rows without changing a preference. Seven revised trials received new comparisons. The earlier trials remain visible. A dated correction preserves the original freeze handoff and distinguishes seven V8 workers from ten total threads. A waiting handler alone cannot explain the freeze.

The [independent preservation review](fidelity.md) follows the earlier review through the final repairs. In the final comparisons below, each pair of numbers gives ease for the incumbent and proposal out of five. Both readers preferred the proposal in each row.

| Last comparisons | First reader | Reverse reader | What improved | What the earlier edition did well |
| --- | --- | --- | --- | --- |
| J, appellant | 3 → 4 | 3 → 4 | Separates the choice of contact from the timing of the alert | Gets to Marcus’s anger sooner |
| K, worker | 3 → 4 | 3 → 4 | Distinguishes eight years of experience from three weeks of observation | Lets the raise speak for itself |
| L, recovery story outside the 266 | 3 → 5 | 4 → 5 | Keeps the confirmations next to the return of the photos | Keeps technical events in time order |
| M, appellant after J | 3 → 4 | 3 → 4 | Preserves equal standing and removes a guarantee of impartiality | Names each review stage in one sentence |

Fresh readers returned READY for all three. In four draft rounds before those readings, the recurring difficulties were the timing of the alert, who funds the wage, what the crew can see, and where the technical explanation belongs. The additional appellant round resolved one correctness issue about independence and one ambiguity about Marcus’s occupation. The final readers had one preference each and no remaining correctness or interpretation issue.

## What stays open

The author left the local severe-harm threshold, evidence access, retention and disclosure details open. The crew still needs a fair way to weigh disputed witness accounts. An immediate emergency without an applicable instruction remains a separate question. The private council example leaves room for Mishpat to adapt to the relationship. Gertrude’s helpers and their agents agreed in this story. It establishes no rule for a disagreement.

The reviewed prose has reached editorial stasis under those limits. The remaining decisions concern design and human acceptance. The campaign gives no assurance that a described service is deployed or that a proposed safeguard works in production.

## Verification and limits

Across the 266 works, the highest reading-load score fell in 15, rose in four and stayed unchanged in 247. Both readers preferred the revised supplier, teacher, small-business owner and token guides even where that score rose. The inventory distinguishes the reviewed main checkout from the integration branch. Four pre-existing differences remain outside these edits, in the root and agentic bin READMEs and the search and observability epics.

The scanner tests, 2,534 package checks, habit projection check, Gherkin lint and seam guidance contracts passed. The four citation checks passed. A separate parser read the worker, customer and emergency assistance scenarios. These are source checks. The [earlier report](report.md) records the memory exercise and the unrelated lint failure in the wider genesis-a2o gate. Some prose paths have ambiguous or absent project coverage. No overall repository gate, live recovery or publication is claimed.

## Follow-up on recurring themes in the root README

This later review supersedes the retained decision for row 001 only. The inventory above preserves the earlier comparison. The review branch now includes the working edition’s earlier edits along with the following changes. The starting file was `0daa56013a33decc1c5a8b30172da0255b1c93c3672afe80ac59dd722b17df0f`. The new [README](../../../../../README.md) is `d63ee1db4c6f5724a92a76516f6fcab4d4ac578089383c436b578239499ee888`.

* **Reinforcement.** The opening and The Choice keep the appeal to love. Key Concepts retains the local warning that some commitments are still proposals.
* **Progression.** Why This Exists tells the founder’s story. How Ubiquitous Wisdom Rebuilds the Internet draws out the network’s dependence on human judgment. Key Concepts defines the three dimensions. Architecture follows one signed record to its reader.
* **Redundancy.** How a node takes part now points to the [stewardship table](../../../../../README.md#progressive-stewardship) for the four stages. The repository example points to [How we work](../../../../../README.md#how-we-work) for contributor checks. The [September snapshot](../../../../../README.md#what-runs-today) holds the crossing result, including the test key and the alpha fleet exception.

Independent source review restored the Hosted account requirement and the distinction between devices and roles. Both isolated readings returned READY with one preference each about the illustration caption. Both comparisons were repeated after the repairs. In each order the final readers rated the working original 3/5 and the revision 4/5. They could follow a signed record and find the participation stages together. The tradeoff is that someone reading only the architecture section now follows links for the upgrade result and contributor checks. The review retained all headings, distinct link destinations, inline code identifiers and the repository tree. The package checks passed in both checkouts.

## December 24 technical currency review

This pass supersedes the earlier status claims for the [root README](../../../../../README.md#what-runs-today). The source review used `15a5f2f5` and the edition starting with digest `d63ee1db`. The revised edition starts with `3848569d`. The change to [Recipe V2](../../../../../.codex/skills/prose-review/SKILL.md#check-technical-currency) asks reviewers to distinguish design, implementation, testing and deployment.

| Evidence | What the reader can rely on |
| --- | --- |
| December 24 UTC, direct HTTPS reads of [the app](https://alpha.elohim.host/version.json), [doorway A](https://doorway-alpha.elohim.host/version), [doorway B](https://elohim.host/version) and [health](https://doorway-alpha.elohim.host/health) | The app reported `ef7b1fbd` and both doorways reported `2582fe7`. Doorway A reported a connected conductor and six peers. The endpoints change with deployments. This observation gives no assurance of continued availability, convergence or completed account transfers. |
| [December 23 build evidence](../../../../orchestrator/.epr-meta/push-gate-pays-once.habit.md) and [December 24 recovery run](../../../../orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md) | Five focused build-note tests passed in this review. The earlier two-machine run `2346df7d` used disposable repositories and manual settlement. A verified signature alone cannot authorize reuse. |
| [September migration](../../../../../elohim/holochain/.epr-meta/happ-lineage-migration.habit.md) and [October graduation](../../../../../doorway/doorway-service/.epr-meta/graduates-onto-own-key.habit.md) | The combined migration run passed nine of ten scenarios. The October node-key run passed four of six. Both remain dated household results. The desktop confirmation proves possession of a key. It cannot establish that a conductor has taken over. |
| [Feedback handling](../../../../../elohim/elohim-storage/src/api/epr.rs), [node initialization](../../../../../steward/node/src/elohim_service.rs) and [alpha manifest](../../../../orchestrator/manifests/doorway/alpha.yaml) | A correction needs the original author’s acceptance. Quarantine signals exist separately from any relay veto. A simulated node response and a configured agent service leave live model decisions unverified. |

The source reviewer checked the repaired claims, including the empty constitutional setting in the node-registry template. The isolated reader could distinguish browsing, local testing and deployed behavior. One wording preference concerned the phrase “publication decisions.” Both independent readers preferred the new edition, 4/5 against 3/5 in either order. They found the earlier two lists quicker to scan. The new sections make the limits of the evidence explicit. This pass did not run the household mesh, change a deployment or seed content.
