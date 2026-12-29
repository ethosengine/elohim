---
title: "When two communities say the same thing and mean something different"
id: open-ontologies-cross-pollination-2026-12-28
date: 2026-12-28
status: Draft
takes:
  - "T1 | commons-holonic-stewardship-backlog#55"
  - "T2 | file: genesis/docs/superpowers/plans/2026-12-26-planning-convergence-plan.md"
  - "T3 | released: No runtime adoption justified by the trials"
cites:
  - "elohim-protocol-manifesto | manifesto | sha256:2340e502e2c1ad5a | path: genesis/docs/content/elohim-protocol/manifesto.md"
  - "planning-ontology-on-the-valueflow-fabric | The planning ontology on the valueflow fabric | sha256:6cb6ed075fe94c76 | path: genesis/docs/content/elohim-protocol/architecture/2026-12-13-planning-ontology-on-the-valueflow-fabric.md"
  - "planning-convergence-plan | Reconcile one feature at a time | sha256:8b671ac218129d14 | path: genesis/docs/superpowers/plans/2026-12-26-planning-convergence-plan.md"
---

# When two communities say the same thing and mean something different

A neighbourhood kitchen and a growers' cooperative want to publish a common delivery schedule. Both keep a record of work. At the kitchen a shift appears only after the coordinator accepts it. At the cooperative a grower can record a delivery immediately and contest a rejection later. If we translate both records as *accepted work*, whose right to disagree did we just erase?

An **ontology** describes the kinds of things a community recognizes and the relationships from which it draws conclusions. A **crosswalk** proposes how one vocabulary relates to another. The useful question for Elohim is what a person on the receiving end could now reasonably infer. In this example both groups can report a delivery. Neither has to surrender its procedure for settling a dispute.

**Recommendation.** Give the people negotiating a translation a way to see a counterexample. Try the method first on our own planning history. Keep Open Ontologies available as an optional research instrument. The checker only noticed distinctions we knew to encode. One real example of that work appears below, in two meanings of *unattended* nine days apart.

## Start at home

The [manifesto](../docs/content/elohim-protocol/manifesto.md) asks what happens when a person declines, and later asks how a neighbour might benefit without joining (§ on unilateral generosity, lines 847–855). Read those together. A useful public schedule should reach a family without an account. That family need never learn who disputed a shift. A household can help keep the schedule accurate without giving an outside system access to its memory.

[Ubiquitous wisdom](../docs/content/elohim-protocol/architecture/ubiquitous-wisdom-dissolves-chokepoint.md) changes the economics of translation. Assume for a moment that every household has dependable local inference. Each agent can read its own exceptions, try the other community's proposed rule against local cases, and ask permission to share a minimal counterexample. A household can notice a changed charter a month later and reopen just the promises that depended on it. A central translator would have to collect those cases, miss them, or make the households do the comparison themselves.

The [viable system reading](elohim-as-viable-system-2026-06-04.md) §§2–4 calls this amplification. A person gains more ways to respond. Suppressing every difference behind a single word like *member* reduces the variety we can see. Some compression is useful too. A hundred households might send one agreed description of a scheduling conflict. Keep a separate route for the one household whose right to appeal disappeared.

Stafford Beer’s Viable System Model describes five jobs a group must do to keep adapting without losing its purpose. The labels S1 through S5 help us notice when a translation quietly moves a decision from one job to another.

| Function, repeated at household and collective scale | Work in this encounter | Failure to look for |
|---|---|---|
| S1 operations | Record the delivery and retain the local account | A translation rewrites the source |
| S2 coordination | Agree on dates, units and what a public slot means | A scheduling convention settles a dispute |
| S3 control and S3* audit | Allocate capacity and sample a claim back to its evidence | A summary hides who paid or who objected |
| S4 intelligence | Agents rehearse a proposed change against unfamiliar cases | Shared model ancestry produces the same blind spot everywhere |
| S5 identity and policy | The competent community sets limits and hears challenges | A majority of compatible graphs overrides a charter |

This is a proposed reading of the model. Measure the number of consequential exceptions preserved **alongside** questions people still have to answer. Fewer interruptions can mean better preparation or a silenced appeal. The [Noosphere review](noosphere-poc-reasoning-floor-research-2026-10-12.md) §§2–5 gives a parallel warning about confusing a check on an argument with the judgment it asks for.

✅ Today the storage gate can return PassThrough when no inference router is configured (`elohim/elohim-storage/src/services/elohim_gate.rs:406–422`). That path supplies no evidence of household failover. When inference is unavailable, reading a prior explanation and running a local comparison should remain possible. A new judgment can wait or be taken directly to the person. Neither silence nor a successful retry supplies consent.

## What already travels

✅ Source readings below use the main Elohim checkout at a6b958ea, with local changes. ◐ marks a documented claim or inference. ⚠ marks external documentation. Stories and proposed checks are illustrative. Nothing here reports a live federation trial.

| Question | Existing evidence | What is still open |
|---|---|---|
| Which record? | ✅ `elohim/epr/src/coupling.rs:11` couples knowledge, value and governance by content reference. `elohim/epr-rea/src/model.rs:64,82,352,377` separates process descriptions, intents, commitments and observed flows. | Identical bytes do not establish what another group owes. |
| Who can vouch for it? | ✅ `elohim/epr-rea/src/external.rs:7–30` scopes an outside claim to a disclosure offer, initially private. Jenkins is a concrete translator (`bridges/jenkins/src/translate.rs:361`). | Provenance can survive translation without conferring standing on the source. Check each consuming bridge. |
| What may be decided? | ✅ `elohim/epr/src/verdict.rs:8–65` distinguishes Permit, Refuse and Refer. `elohim/epr-rea/src/epistemic.rs:207–245` handles contested evidence. | A novel case, insufficient authority and disputed evidence need different explanations. A missing file alone establishes none of them. |
| Who agreed? | ✅ Imagodei's `qahal_coordinator.rs:163,196,266` creates and counter-attests collaboration agreements and instantiates a collective. `imagodei_integrity/src/qahal.rs:114–134` constrains initial trust. | A successful local action does not establish reciprocal recognition in a separate DNA. |
| Which state did I see? | ✅ Storage distinguishes gap filling from ordered canonical movement (`src/db/content_diesel.rs:2833–2857,7208,7286`). | Recovered bytes say nothing about renewed assent. A peer can still lack a later exception or revocation. |

Read the [substrate trust runbook](../docs/content/elohim-protocol/architecture/2026-07-12-substrate-trust-contract-runbook.md) with that last correction. On a shared DNA, Holochain validation and DHT publication can establish a common basis for checking an action. A disconnected observer may not yet see it. Across separate spaces, even a perfectly replicated source action still needs a receiving community willing and able to interpret it. Separate the DHT record, the P2P transfer of evidence, the local derived view and the public projection. A doorway outage should affect web access without determining which commitments exist.

## Two Elohim networks meet with the web edge switched off

**The native case comes first.** Take the kitchen and growers again. Both run Elohim. They already understand the shape of a commitment. They disagree over whether entering a delivery implies acceptance. Neither needs to learn another wire format. They need to discover the difference in their practice before a shared total turns disputed deliveries into settled obligations.

    Household A ↔ its chosen hub ↔ another hub ↔ Household B
          ↕            native EPR exchange             ↕
    A's rules and evidence                      B's rules and evidence
          ↘         proposed joint reading             ↙
                 each side decides its scope

Hubs are optional participants in this picture. A direct pair can ask the same question. The following is a source audit on December 29, not a live demonstration. Paths in the next table are relative to `elohim/elohim-storage/src`.

| Layer | What can travel natively | What still needs judgment or proof |
|---|---|---|
| Peer to peer | ✅ libp2p and iroh have EPR resolution and atom handlers. See `p2p/mod.rs` (`handle_epr_request`), `p2p_iroh/epr.rs:1–15`, `p2p_iroh/epr_backend.rs:1–20` and `main.rs:3991–4024`. Shared request types support common read semantics. Announcement and discovery differ. | Resolving the same content address settles which bytes to read. Ask who made the claim, what was disclosed and whether the recipient recognizes it. |
| Hub to hub | ✅ Native view requests exist on both transports. The daemon wires iroh dispatch in `main.rs:4057–4124`. `recursion.rs:1–22` retains constituent references and deficits. `graph_views/shefa/coverage.rs:25–38` applies that pattern to stewardship coverage. | These are separate capabilities. In the inspected household reader, `services/federator.rs:117–118,160–187` checks signature form and length and defers verification against a peer key. Do not count this as authenticated cross-community testimony. |
| Network to network | ✅ Holochain supplies validation within each DNA space. Mishpat records a precedent and Imagodei supports counter-attestation as described above. Two communities can disagree even when they share one space. | Separate DNA spaces have separate validation contexts. A connection between hubs creates no common DHT or joint jurisdiction. I found no end-to-end demonstration of unfamiliar networks negotiating and ratifying a common interpretation through these paths. |

**A proposed native exchange.** Each side states its question, the relevant version of its rule and the least evidence it may disclose. Each household agent tests the proposed reading locally. B can answer “one reported delivery, acceptance disputed” without exporting its private case history. Both can count the report if they agree it refers to the same delivery. Keep independent counts for accepted work until they agree on the conditions. Preserve a route from the aggregate to the disagreement, subject to reach. An inaccessible constituent stays visibly unresolved. A hub providing compute or continuity acquires no vote by doing that work.

The same process applies when the parties form a collaboration or new commons. Their authorized participants can agree on a limited shared practice and leave other precedents local. A council can ask for a narrower reading, recognize a decision within its scope or decline recognition. After a rule changes, re-evaluate only the joint conclusions that relied on it. The ontology question therefore arises **inside the native runtime**. A formal comparison could run on either participant's device or on authorized household compute. It need never become a mandatory protocol language or an external bridge.

### Can strangers find one another without Doorway today?

Separate discovery, relay, evidence transfer and decision authority. Removing a web gateway after peers have connected tests only part of independence.

- ✅ **libp2p.** Storage accepts explicit peer multiaddresses and has LAN mDNS discovery (`main.rs:3408–3442`, `p2p/mod.rs:4229,7211`). These provide paths without a web handoff. LAN discovery alone cannot introduce two distant households.
- ✅ **iroh.** In dual mode, libp2p gossip can introduce signed transport manifests. With only iroh and an empty book, gossip may have nobody to ask. The configured Doorway bulletin board can seed or repopulate the book. The client verifies announcements. With no URL this helper is inert (`main.rs:4391–4422`, `p2p_iroh/doorway_bootstrap.rs:1–35`). Local verification protects the binding while discovery availability can still depend on infrastructure.
- ✅ **Holochain.** The checked [production edge manifest](../orchestrator/manifests/edgenode/prod.yaml) lines 43–47 selects a Doorway bootstrap URL and a distinct relay URL. This is a deployment choice. It establishes neither universal dependence nor a tested independent cold start. A relay can carry native traffic without translating its meaning.

**Acceptance test still owed.** Start two independently governed households with empty discovery state and Doorway and external adapters unavailable. Record how each learns its first reachable address, including any invitation, bootstrap service or relay. Test libp2p alone, iroh alone and dual mode, and record Holochain discovery separately. Compare a direct pair with hub-mediated exchange. Withhold private evidence, disagree on acceptance, partition, change one rule and reconnect. Require both sides to recover the permitted report, retain dissent and explain the revised total without widening authority. Repeat with warm peers to distinguish continuity from first contact. The [peer recovery story](../a2o/features/resilience/peer-byteplane-reconstruction.feature) covers a narrower byte-recovery question.

Only when a participant needs another protocol does the ValueFlows translation below enter the story. Doorway serves web clients. Native hubs can scale availability, inference and aggregation independently of that outward projection.

## Three encounters

### 1. Two councils read the same word

    A's precedent → A's permitted summary → proposed correspondence
                                             ↓ test in B's context
    A's response  ← question about one case ← B's exception

Consider a member entitled to draw supplies in A. B admits members to meetings but reserves draws for designated workers. A previous B ruling also makes an emergency exception. The question for B is whether this particular visitor qualifies under that exception. The answer could leave both definitions intact.

✅ Mishpat's `create_precedent` (`elohim/holochain/dna/mishpat/zomes/mishpat/src/lib.rs:377–425`) records binding, status, supersession and who the caller says established the ruling. The integrity check (`mishpat_integrity/src/lib.rs:513–526`) checks the ID and binding vocabulary. That alone cannot establish authority. The coordinator uses the supplied scope JSON string as an index key. Reordered JSON can give two keys for the same scope. A shared key likewise cannot tell us whether a ruling binds a visitor. Fix representation mismatches cheaply before spending inference on interpretation.

Let each member's agent surface the relevant passage, date, dissent and smallest safely shareable example. Ask the competent elohim council to reconcile within its mandate. Preserve the affected person's route to the human appeal council and the community's power to reverse a decision. The [collaboration design](../docs/content/elohim-protocol/architecture/2026-05-23-multi-collective-collaboration-epr-design.md) lines 200–234 describes communication and ratification across levels. It does not establish that this entire journey runs.

If B changes the exception during a partition, retain the old answer with its date. Recheck the affected permission against current evidence before relying on it. If B cannot disclose its reason, report the limit. A missing explanation cannot authorize a draw. Agreement on vocabulary, recognition of a precedent and authorization of a particular act are three separate outcomes.

### 2. A joint project and a useful public service

    Kitchen and growers → agreed schedule → permitted public facts
                                                 ↓ bridge vocabulary
    Neighbour without an account ← Web 2.0 ← Doorway
    Partner's delivery report → scoped external claim → local review

The [Ostrom review](ostrom-design-principles-commons-governance-2026-10-10.md) §§6–7 and [commons composition study](commons-composition-at-scale-2026-10-15.md) §§7–12 distinguish two costs. Another person can copy the schedule cheaply. Maintaining it consumes scarce time, inference, bandwidth and delivery capacity. Before forming a new pool, identify its members and resources, adapt contribution and draw rules to local conditions, let members change them, monitor use and condition, and provide proportionate remedies and inexpensive dispute resolution. Ask neighbouring institutions to recognize the arrangement and settle shared concerns at the smallest appropriate level. Each member's agent can reconcile records and draft a notice. Admission, sanctions beyond notice and settlement remain with the authorized participants.

⚠ [ValueFlows](https://www.valueflo.ws/concepts/flows/) distinguishes a commitment from an economic event that can fulfil it. For this project the safe shared statement is that work was reported. Ask separately which promise, quantity, unit, recipient and evidence of acceptance apply. Even a real transfer says little about membership. A companion system could translate the public delivery window into its calendar without seeing a provider identifier or inheriting a right to the goods.

✅ The checked implementation is narrower. Storage dispatches `vf-graphql` in `elohim/elohim-storage/src/api/mod.rs:502–516`. The resolver in `bridges/valueflows/valueflows-bridge/src/schema/economic_event.rs` serves a fixture and records translation observations. `valueflows-tests/tests/m1_tracer_bullet.rs` expects fixture parties and a transfer. This proves neither live fulfilment nor a Doorway publication route for the schedule.

**Where Doorway helps.** Let a partner read definitions, units, provenance, freshness and known omissions beside a permitted service. A bridge can express these in the partner's vocabulary. Doorway can serve and cache that representation under native reach decisions. Multiple doorways should be replaceable. A stale copy needs a visible date and a correction path. Test what a recipient can infer by combining releases, even when names are absent. A family getting food more reliably without becoming a member is the external benefit. Count successful pickups and the pool's cost of keeping the service current. Downloads alone miss both.

### 3. Yesterday's project meets today's peer

    Original need → source passage → candidate station and dependencies
                                          ↓ compare dated evidence
    New peer ← remaining question ← what was observed and by whom

The [planning ontology](../docs/content/elohim-protocol/architecture/2026-12-13-planning-ontology-on-the-valueflow-fabric.md) gives a new participant a vocabulary for the work. A link supplies a reading lead. It does not enroll the linked material in a plan (`elohim/eprfs/epr-cli/src/flow/planning.rs:1–24`). The sprint reader considers disclosure completeness and freshness (`flow/sprint.rs:506–529,639`). Two readers may share a plan body and see different evidence or choose different work.

**Manual reconstruction from the sources.** These are candidate readings only.

| Source and tempting shortcut | Recoverable evidence | Question to carry forward |
|---|---|---|
| [CI/CD plan](../docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md) lines 912–936. The box for F4-ask-unattended is checked. | On Dec 16 the requester did not cue the peer. A live session acknowledged after 21 seconds. A sibling gate result was reused. The record distinguishes reuse from landing and reserves acceptance. | Under the Dec 25 rule, can a covered grant act without an answering session and stop on revocation? The [habit](../orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md) line 26 records fixtures and a live run owed at that date. Preserve both definitions of unattended. |
| [July verdict plan](../docs/superpowers/plans/2026-07-23-ontology-keel-slice1-verdict-spine-plan.md) lines 1–23. The code landed. | Own-device gate evidence covers parts of the verdict and epistemic work. The record excludes the negative schema cases in tasks 1 and 5 and the WIP epistemic-standing scenario. | Locate those specific checks and their revisions before claiming coverage. A peer unable to see them should report that limit. |
| [Planning convergence](../docs/superpowers/plans/2026-12-26-planning-convergence-plan.md) lines 47–61. A reader passed the doorway pilot. | The check missed A3 and the resolver choice. | Recover the prerequisite and who decides it. Recheck the client journey even if every term maps. |

The installed CLI rejected `epr flow planning`. These are document and source comparisons, with no live peer verdict. The practical first experiment for a planning steward is to hide the rightmost column, reconstruct it from the original passages, and have a fresh reader compare both directions. Count invented obligations as well as omissions. Repeat with a peer receipt withheld. A change in visibility must leave the historical claim intact.

## What Open Ontologies actually checks

✅ [Pinned source](https://github.com/fabio-rovai/open-ontologies/tree/2a9cc55f34f0f80c442fd33328fdbafca14a3572), MIT, Rust 2024, minimum Rust 1.89 per Cargo.toml. The graph uses Oxigraph and application state uses SQLite. The following paths refer to that tree. Tests are reading guides unless marked run.

| Stage | Mechanism | Boundary |
|---|---|---|
| Extract | `src/documents/{mod,gates,resolve}.rs` tracks chunks, checks the quote and object against the text and checks vocabulary. `tests/documents_facts_test.rs` covers extraction. | The subject may be a pronoun and is deliberately exempt from the text check. A real quote can still support a mistaken attribution. Keep source revision and actor with the claim. The CLI model client and MCP caller have different disclosure implications. |
| Propose | `src/align.rs:13–64,136–152` combines available signals including names and structure. See `tests/align_ties_test.rs`. | Similarity helps order review. Two identical labels can be the most consequential mismatch. |
| Compare | `src/crosswalk.rs:165–262,509–522` reasons over separate graphs and compares mapped ancestors. Missing correspondences limit comparison. See `tests/crosswalk_certify_test.rs`. | A downgrade challenges a proposed equivalence. An unchanged row may have nothing comparable. Siblings can look identical. |
| Challenge | `src/crosswalk.rs:535–659` adds translated subclass assertions and synthetic instances to a scratch target. It subtracts clashes present in the target with witnesses alone. See `tests/crosswalk_probe_cli_test.rs`. | Direction matters. The lookup keeps one target per source and ignores the predicate when carrying ancestors. Splits, weak matches and reverse implications need separate review. A clash concerns the strengthened hypothesis. |
| Keep contexts separate | `src/modules.rs:4–22` counts modules entailing a fact. See `tests/modules_k_of_n_test.rs`. | Three copies of one interpretation can outvote two independent readings. Counts cannot ratify a charter. |
| Change | `src/plan.rs:11–20,570` estimates affected triples and uses similarity for migration. `src/monitor.rs:97–110` can restore a saved version. `src/reason_incremental.rs` propagates additions. `src/truth_maintenance.rs` checks surviving support on withdrawal. | Restoring a graph cannot retract someone's reliance on a promise. Crosswalk file checks create fresh stores. Do not assume incremental savings for repeated file probes. |
| Explain | `src/provenance.rs` traces support. `tests/certificate_binds_to_store_test.rs` and `tests/lean_certificate_test.rs` distinguish graph binding and checking a derivation. | A checked derivation depends on the premises and rule fragment. A crosswalk report has no such general guarantee. I did not run the Lean checker. |

### Re-reading July

The [ontology survey](ontology-systems-survey-reach-reconciliation-2026-07-22.md) §4 already separated economic description from authorization, freshness, explanation costs and observer intent. Its last point anticipated distributed inference. [Graduating from OWL 2](owl2-graduation-floor-ceiling-ontology-2026-07-23.md) §6 rejected language adoption and asked for an explicit handoff to judgment. The verdict type now provides that handoff. A further question survives even with perfect native decisions. Can B tell which premise in A's explanation would change B's answer?

⚠ Use the standards for distinct questions. [OWL 2 profiles](https://www.w3.org/TR/owl2-profiles/) constrain inference. [SHACL](https://www.w3.org/TR/shacl/) can check required fields in a disclosed graph. [SKOS](https://www.w3.org/TR/skos-reference/#mapping) distinguishes associative from exact mappings. [SSSOM](https://mapping-commons.github.io/sssom/) carries mappings and their metadata. [PROV-O](https://www.w3.org/TR/prov-o/) describes attribution and derivation. None of those checks establishes who can accept this delivery. A missing acceptance field could mean a disclosure omitted it. It cannot establish that the recipient rejected the work.

Keep July's deletion test for the core. Removing an external vocabulary should change no native verdict. Reopen the question of using a disposable projection for comparison outside the decision path. If an agent cannot explain the discrepancy back in each party's own language, the projection has failed its purpose.

## Ten local trials

✅ I ran [the fixture generator](open-ontologies-trials.py) on Linux x86_64 against the [3.0.0 release](https://github.com/fabio-rovai/open-ontologies/releases/tag/v3.0.0). The release tag resolved to 7bcd208c, distinct from the inspected HEAD. The executable matched GitHub's release asset SHA-256. No upstream installation, model calls, household services or private records were needed.

```sh
# From the Elohim root, with the Linux release asset downloaded as ./oo
echo '0b9293763c52431c269f7677b24e7d234060226878615531a10aabb74176d9b1  oo' | sha256sum -c - &&
chmod +x oo &&
python3 genesis/research/open-ontologies-trials.py ./oo
```

Each case creates two tiny Turtle graphs and three mapping rows. The batch command reports how many rows it weakened. The probe exits 1 for an added clash. Read the JSON even on exit 0. Here are the counts from the same run.

| Case | Weakened | Added clashes | What the reviewer learns |
|---|---:|---:|---|
| translation | 0 | 0 | Work and Contribution both sit under Event. |
| unwritten-exception | 0 | 0 | Both say Member under Participant. The difference in draw rights exists only in the story. |
| partial | 1 | 0 | A requires acceptance, B leaves it open. Keep the event and ask about acceptance. |
| precedent | 1 | 1 | A implies eligibility, B explicitly excludes it. |
| weak | 0 | 1 | Changing only the member mapping to relatedMatch still carries the stronger implication in the probe. |
| legacy | 1 | 0 | The intentionally bad rule Landed implies Verified has no counterpart. |
| counterexample | 1 | 1 | Mapping the landed example to MissingCheck exposes the explicit incompatibility with Verified. |
| cached | 0 | 0 | Both versions initially grant eligibility. |
| reconnected | 1 | 1 | Replacing B's rule with exclusion changes the answer on replay. |
| public | 0 | 0 | Reverse the event vocabulary. A minimal shared category survives without any people in the input. |

These are investigator-written mappings. The disjoint classes are deliberately strong controls. Real missing checks or exceptional rights often need contextual conditions. The public case tests only a reduced vocabulary. The replay represents two snapshots, with no network or revocation protocol running. The engine reports coverage of 37 of 78 RL rules for the comparison. Its probe describes a limited set of clash rules. Zero is a count within those limits.

**Cost.** Twenty separate processes, including startup, took 15–70 ms each and peaked at 16,272–18,312 KiB RSS each in one run. These numbers exclude model inference, finding the evidence, constructing the graphs, peer traffic and review. With N independently changing communities there can be N(N−1) directed comparisons. Start with the actual collaborations and touched concepts. Measure how many decisions reopen per change before considering a persistent service. The small run says nothing about household availability or graph scale.

**What did the extra machinery buy?** The script also compares the supplied parent edges directly. For these one-step examples this simple baseline reproduces all twenty counts, including the weak-match pitfall. It knows nothing about indirect ancestry. A local reader recovered a date, an acknowledgment and an omitted prerequisite from prose that no graph contained. The engine made four explicit clashes reproducible, including the questionable weak-match clash. It also separated two cases of missing implication (partial and legacy) from contradiction. A reviewer who treated a clean result as permission would miss the planted unwritten exception. A reviewer who treated any clash as a veto would reject a merely associative link.

| Reading | Evidence obtained | Remaining work |
|---|---|---|
| Native records and checks | Original scopes, named verification conditions and dated evidence | Find vocabulary changes and recognize missing links |
| Contextual agent reading | This Codex reading recovered the F4 distinction and A3 from local text | Check attribution, contrary evidence and permissions. No household model benchmark ran. |
| Formal checks alone | Five cases with a weakened row and four with a clash | Supply the relevant distinctions and check mapping strength |
| Combined rehearsal | The reviewer can ask “which acceptance?”, “whose eligibility?” and “which version of unattended?” | Validate with the affected people. Human time saved, privacy against inference, model diversity and false-match rates on independent data remain unmeasured. |

A larger evaluation should give independent readers the same passages with and without tool output, hide the expected answers, and time corrections. Include an unrelated capability and a contested example. Count preserved exceptions, lost prerequisites, invented authority, unresolved questions and disclosures. Stop if the tool encourages false permission or loses a right of appeal. No claim of improved accuracy follows from writing the cases and their expected answers together.

## Decisions and outputs

| Role | Verdict and strongest objection | Evidence that would change it |
|---|---|---|
| Historical reconciliation | **Take** the dated counterexample method. A careful reader may do as well unaided. | Use the existing planning-convergence comparison. Keep tooling only if a fresh reader recovers more obligations without inventing status. |
| Household inference | **Study** local proposal and explanation. Repeated interpretation can cost more than the coordination it saves. | Compare independent local models, limited memory, inference outage and direct human challenge. Measure review burden and exception recall together. |
| Native peers and hubs | **Study** disagreement before aggregation. Common wire types may hide different local practices. | Run the cold-start and partition test above. Require descent to the disputed contribution without disclosing private history. |
| Bridges and Doorway | **Take** paired tests of what the recipient may infer. A stable typed adapter may already suffice. | Try a real partner vocabulary with a unit mismatch, a revoked permission and a public benefit the outsider can use. Compare with a hand-written adapter. |
| Councils | **Watch** separate contexts and explanations. **Leave** threshold voting over graphs and automatic equivalence. | Revisit advisory use if independent councils can inspect disagreement, retain dissent and reverse a translation without losing the original record. |

**T1** goes to [commons stewardship row 55](../data/timeline/backlog/commons-holonic-stewardship-backlog.md). **T2** belongs to the [existing planning comparison](../docs/superpowers/plans/2026-12-26-planning-convergence-plan.md#compare-meaning-and-order-before-repeating). **T3** releases runtime adoption. The decisive counterargument is that our tiny cases need no reasoner. Borrow the questions and the negative examples first.

**Method and credit.** Fabio Rovai and contributors supplied the upstream implementation and tests. Codex inspected the sources, wrote and ran the fixtures, and compared current Elohim records. Separate read-only passes checked household and council assumptions, substrate behavior and planning evidence. The planning reader corrected the easy misreading of the checked F4 box. The weak-match pair challenged the probe's interpretation directly. The first independent reader recovered the recommendation and flagged the unexplained Beer labels, now introduced above. Source checks used direct reads. No live acceptance, external endorsement or change to a community's rules follows from this study.
