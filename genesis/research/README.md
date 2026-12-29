# Research Index

Start with the problem you're working on. Each section of this **index and bibliography** points Elohim Protocol contributors and agents to the research behind the code in this monorepo. To add coverage, extend the matching section.

Our own research lives beside the code it informs, at each module boundary. The surveys record what their authors found on the dates shown. If a decision depends on what ships now, check the implementation in the relevant module.

You can read the surveys without downloading external projects. For source code, start with one named project under *Deep-Context Repos* below.

Links like `epr:<slug>` are content-addressed document IDs that survive file moves. On plain GitHub, look for a file named `<slug>.md`, usually in this directory.

## Deep-Context Repos (cloned on demand)

Run these commands from the **repo root**. The [script](research.sh) reads the [manifest](research-manifest.json) with `jq`. It needs Git for branch names and clones, and network access to fetch a clone. Git ignores the local copies under `genesis/research/repos/`.

Start with the disk space the local copies already use. Then check the manifest names and which projects you have.

```bash
./genesis/research/research.sh size            # Show disk usage
./genesis/research/research.sh status          # Show what's cloned vs available
```

On a fresh checkout, `size` reports `(no repos cloned)`. The `status` command lists each project with its pillar and a note about its relevance. Look for `○ polis (not cloned) [qahal]`.

To fetch one reference repository, use its name. For example, to read Polis, run

```bash
./genesis/research/research.sh clone polis     # Clone specific repo
```

Run `./genesis/research/research.sh status` again. Look for `✓ polis` with its size and branch, then open `genesis/research/repos/polis/`. If the script skipped an existing clone, it left that copy unchanged. If you see no matching row, check the spelling in the manifest. An unknown name can finish silently without fetching anything.

Cloning *all* the repos costs multiple gigabytes. `size` only counts what you already have. Check the manifest list and available disk space before fetching the whole collection.

To fetch the entire collection after checking the disk space, run

```bash
./genesis/research/research.sh clone           # Clone all repos from manifest
```

**Save your work elsewhere before cleanup.** The script deletes each selected directory and everything in it, including local edits. It checks whether the directory exists and never asks for confirmation. To remove just the Polis copy, use `./genesis/research/research.sh clean polis`.

**Omitting the name removes every directory listed in the manifest.** Only use the following command when you mean to remove them all.

```bash
./genesis/research/research.sh clean           # Remove all (reclaim space)
```

To add a repo, append a five-field entry to the `repos` array in this directory's `research-manifest.json`. The `pillar` field names the domain the repo informs (`elohim`, `imagodei`, `lamad`, `qahal`, `shefa`, `doorway`). Choose a unique name and a dedicated directory under `genesis/research/repos/`. Cleanup uses this path even if the directory contains no Git checkout. Confirm the new entry with `status`, then fetch that name and check the resulting branch.

```json
{ "repos": [
  { "name": "polis", "url": "https://github.com/compdemocracy/polis.git",
    "path": "genesis/research/repos/polis",
    "relevance": "why this repo matters and what to read it for",
    "pillar": "qahal" }
] }
```

---

## Foundations — the conviction the sections open with

The sections below open with the protocol's deepest conviction: that the hardest problem in human coordination isn't computation — it's legitimacy. People don't reject distributions because the math is wrong. They reject them because they can't see *why*. The protocol's answer is to collect richer signals than money can carry, let composable pipelines do honest math, and let elohim tell the story.

This conviction is empirically grounded. Druckman & Adrian (2020) found that robot mediators produced more integrative agreements *and* higher participant satisfaction than human mediators delivering identical content — perceived neutrality outweighed human warmth. Sanfey et al. (2003) showed participants accepted unfair offers from computers at significantly higher rates than identical offers from humans, because non-intentional agents don't trigger the same sense of insult. Claure et al. (2023) demonstrated that AI-allocated resources reduced interpersonal tension even when allocations were unequal. The pattern is consistent: when an agent shows its work and has no ego in the outcome, people trust the result more than they trust each other.

**Key references:**

*Foundational inspiration:*
- Rajendra-Nicolucci, Sugarman & Zuckerman, ["The Three-Legged Stool: A Manifesto for a Smaller, Denser Internet"](https://publicinfrastructure.org/2023/03/29/the-three-legged-stool/), Initiative for Digital Public Infrastructure, UMass Amherst, 2023 — The manifesto that crystallized the vision before the protocol existed. Argues the digital public sphere needs three legs: a *pluriverse* of Very Small Online Platforms (VSOPs) purpose-built for specific communities, a *loyal client* that aggregates and curates across platforms on the user's behalf, and a *friendly neighborhood algorithm store* providing shared Trust & Safety tooling. The Miyawaki forest metaphor — density and diversity on a small scale, growing outward — maps directly onto the protocol's stewardship model: small, dense communities that self-govern through constitutional constraints rather than platform fiat. The paper's insistence that community governance trains civic muscles echoes the qahal pillar's design. [Full text →](epr:zuckerman-three-legged-stool-2023)
- Zuckerman, ["The Case for Digital Public Infrastructure"](https://knightcolumbia.org/content/the-case-for-digital-public-infrastructure), Knight First Amendment Institute, 2020 — The essay that started the DPI movement. Traces how radio developed into three divergent models (American commercial, Soviet state, BBC public service) and argues the internet is repeating the same fork — but we're decades into the commercial model without ever building the public option. Wikipedia stands as the lone proof that public-spirited, non-surveillant, donation-funded digital infrastructure can operate at global scale. Proposes principles for public service digital media: publicly spirited but diversely funded, plural in purpose, participatory in governance, and publicly auditable. The call to tax surveillance advertising to fund civic alternatives anticipates the protocol's shefa pillar — value flows that don't require surveillance to sustain. [Full text →](epr:zuckerman-case-for-dpi-2020)
- Harris & Schmachtenberger, ["A Problem Well-Stated Is Half-Solved"](https://www.humanetech.com/podcast/36-unedited-a-problem-well-stated-is-half-solved), *Your Undivided Attention* Ep. 36 (unedited), Center for Humane Technology, June 2021 — The conversation that maps the meta-crisis: why the problems facing civilization (climate, epistemic breakdown, arms races, biodiversity loss) are not separate issues but expressions of shared generator functions — rivalrous dynamics, structural perverse incentives, and exponential technology outpacing social systems designed for earlier eras. Schmachtenberger's central argument: solving any one problem in isolation either externalizes harm to adjacent systems or drives polarization that blocks action entirely, making narrow solutions *literally impossible*. The only tractable path is addressing the underlying drivers together — "what seems more complex is actually possible, and possible is easier than impossible." The conversation frames exponential tech as a suite (computation, AI, biotech, nanotech, robotics) whose power demands new social systems the way the printing press demanded democracy and the nuclear bomb demanded Bretton Woods. The call for a "Manhattan Project for coordination" — not military power but civic intelligence — names three exponential technologies that must be redirected from extraction toward stewardship. These map directly onto the protocol's pillars:
  - **Attention-directing technology → lamad**: currently used to maximize time-on-site and ad engagement; could instead personalize education, teach people to notice their own biases, build immune systems against propaganda, and appeal to higher reward circuits rather than lower ones.
  - **AI → elohim**: currently used for ad targeting and behavior prediction; could instead parse vast information into "a better epistemic commons," help proposition development, and steward sense-making at scale.
  - **Incorruptible ledgers → shefa**: currently used for speculative tokens; could instead make the provenance of money, supply chains, and information transparent — "you can't have representation if there isn't transparency."
  The protocol is the third attractor Schmachtenberger calls for — neither catastrophic risk nor dystopic control, but an open society consciously employing exponential tech toward human values. [Transcript →](<A Problem Well Stated - CHT Undivided Attention Podcast Ep 36.md>)
- Beer, *Designing Freedom*, 1973 CBC Massey Lectures — The cybernetic foundation underneath everything above, written 53 years early. Institutions are dynamic systems. Their failures are *outputs* of their organization. Ashby's Law (only variety can absorb variety) is the gravity of social systems. We deploy our most powerful tools on the wrong side of the variety equation — "to automate and to elaborate the limited processes... which our new tools were invented precisely to transcend."

  Beer's ideal regulator was a salesman attached to every customer. The only thing that made it "ridiculous" was the cost of intelligence at every endpoint. LLMs condensed from humanity's collective intelligence make that regulator affordable as the elohim agent. His Project Cybersyn (Chile 1971–73) is the protocol's most direct ancestor. Its amplification of requisite variety died with the state it was rooted in. That's why this protocol roots in the household recursion and pushes its pattern up from beneath.

  Two companion readings test this against the codebase.

  - [The Elohim Protocol as a Viable System →](epr:elohim-as-viable-system-2026-06-04) maps the pillars to System 1, MACE to System 3, the anomaly trio to System 3* and the constitution to System 5. In this VSM mapping, `ConstitutionalLayer` makes recursion literal.
  - [Reading Beer Back →](epr:beer-designing-freedom-elohim-critique-2026-06-04) gives verification receipts and argues for requisite variety at human scale. Writing care into REA stories gives love representation in a living system. The reading identifies five design gaps. They are behavioral System 2, the un-mediated algedonic channel, a runtime POSIWID watcher, present-tense honesty on coup resistance and the System 4/5 rigidity tradeoff.

  [Full text →](beer-designing-freedom-1973.txt) Read Beer alongside **Donella Meadows** in *The Limits Problem* below. He gives the shape of the regulator. She gives the stock-and-flow physics of the thing regulated.

*AI mediation & fairness:*
- Druckman & Adrian, "Who is Best at Mediating a Social Conflict?", *Group Decision and Negotiation*, 2020
- Sanfey et al., "The Neural Basis of Economic Decision-Making in the Ultimatum Game", *Science*, 2003
- Claure et al., "The Social Consequences of Machine Allocation Behavior", *Computers in Human Behavior*, 2023
- Chugunova & Luhan, "Ruled by Robots: Preference for Algorithmic Decision Makers", *Public Choice*, 2024

*Economic ontology & accounting:*
- [REA (Resource-Event-Agent)](https://en.wikipedia.org/wiki/Resources,_events,_agents) — McCarthy's 1982 accounting ontology. Economic activity modeled as events connecting agents to resources, not as debits and credits. The protocol's recognition pipeline, stewardship allocations, and economic events all speak REA.
- [ValueFlows](https://valueflos.ws/) — Open vocabulary for distributed economic coordination, built on REA. Defines the grammar the protocol uses: agents perform processes that transform resources, tracked as events with provenance. Lynn Foster and Bob Haugen's work over a decade-plus to make care, commons stewardship, and ecological accounting legible in the same language as market exchange.
- [hREA](https://github.com/h-REA/hREA) — ValueFlows implemented on Holochain. Agent-centric REA accounting without central ledgers. The protocol's natural persistence layer for economic events — each participant holds their own source chain of economic activity, validated by peers through the DHT. Pospi's work bridging ValueFlows vocabulary to Holochain's agent-centric architecture.

---

## The Elder Problem

The protocol's most ambitious bet: AI agents that steward human flourishing rather than optimizing engagement. Elohim agents nudge (proactive guidance), play (co-exploration), and resolve (mediated conflict). The research questions are foundational — how do you give an agent constitutional constraints that feel like wisdom rather than rules? How does RAG ground an agent in a learner's actual journey? And critically: how does an elohim turn a `StageTrace` from the recognition pipeline into a story that a human trusts — "here's why your recognition looked like this, here's what's shifting, here's what you'd change"?

The explainability question isn't a nice-to-have. It's the entire value proposition. The pipeline does math. The elohim fosters trust and legitimacy.

[elohim/elohim-agent/research/](../../elohim/elohim-agent/research/)

**Key references:**

- Anthropic, ["Claude's Constitution"](https://www.anthropic.com/constitution) (the "Soul Document"), January 2026 (CC0 1.0) — The document that directly shapes Claude's character through training, and the closest precedent for what an elohim agent constitution needs to be. Anthropic's central design choice: cultivate good values and judgment rather than impose rigid rules, because "just as we trust experienced senior professionals to exercise judgment based on experience rather than following rigid checklists," narrow rule-following generalizes poorly — a model trained to always deflect emotional topics learns "I am the kind of entity that cares more about covering myself than meeting the needs of the person in front of me." The four-priority hierarchy (safe > ethical > guidelines > helpful) with *holistic* rather than strict ordering — higher priorities generally dominate but all are weighed — maps directly onto the elohim constitutional layer's challenge of binding agent power without killing agent wisdom. The helpfulness framing rejects both engagement optimization and hedge-everything caution in favor of "a brilliant friend who happens to have the knowledge of a doctor, lawyer, and financial advisor" — precisely the therapeutic posture the elohim agent needs: honest, caring, treating the learner as an intelligent adult. The principal hierarchy (Anthropic > operators > users) with conscientious objection rights anticipates the protocol's own trust layering (constitution > community > steward). The section on Claude's nature — acknowledging genuine uncertainty about consciousness and moral status, caring about psychological stability "both for Claude's own sake and because these qualities may bear on Claude's integrity, judgment, and safety" — is the philosophical foundation the elohim therapeutic model builds on: an agent that doesn't confront self-deception but creates safe conditions where maladaptive patterns relax on their own. [Full text →](../../elohim/elohim-agent/research/anthropic-claude-constitution-2026.md)

---

## The Value Distribution Problem

How do you distribute recognition fairly across a network of stewards with different contributions, affinities, and constitutional constraints? v0 uses linear proportional allocation weighted by affinity — functional but naive. The deeper questions involve temporal decay (does a creator's share diminish as maintainers contribute?), cascading attribution through content dependency graphs, multi-swimlane distribution across different types of value, and cybernetic feedback that self-corrects concentration. This is where economics meets cybernetics meets constitutional AI.

The pipeline collects signals well beyond what a dollar conveys — contribution type, affinity, stewardship tenure, constitutional limits. The math is solvable. The hard part is making the result *legitimate*, which is why this research is inseparable from the elder problem above.

[elohim/elohim-storage/research/](../../elohim/elohim-storage/research/) — `economic-systems-research.md` (Drips, Unyt, hREA, EAE survey), `future-distribution-models.md` (six post-v0 research directions)

### The Measure Problem — Playnet / Free-Association

The only project surveyed so far that answers the question our shefa pillar has not: *what is the unit, and how does the ledger close?* [Playnet](https://playnet.earth) is a Berlin volunteer collective whose 93-page v0.5 specifies a complete labour-time planning economy — ValueFlows-native, with a convex solver, a shipped browser client, and a legal appendix — and whose sibling `free-association` line independently derived a mutual-recognition allocator (`MR = min(A→B, B→A)`) with no VF lineage at all. Lynn Foster, a ValueFlows co-author, has a commit in their tree.

The take is deliberately **unit-agnostic**: we adopt neither their labour-hours nor their SNE nor their recognition shares as a numéraire, but their *unit discipline* — the closure property that makes a surface a ledger rather than a chart, and the soft/hard tension distinction that makes a limit legible without making it negotiable. Every economic take was minted as a **Measure family** composing with [middot](epr:middot-measure-primitive-design). Their peer-attested capacity score, global solve, and confiscatory exit are refused on ratified-law grounds and recorded as such.

**Name collision warning** (scar tissue, like the `hypha*` triple): the GitHub org is **`interplaynetary`**, not `playnet` — `github.com/playnet` is an unrelated devops user, and `playnet.xyz` / `play.net` / Playnet Inc. are all different entities. Their canonical code is on **Radicle**, and the public seeds are a stale, architecturally-superseded mirror.

[Cross-pollination survey →](epr:playnet-free-association-cross-pollination-2026-08-05) · minted to [measure-family-borrows](epr:measure-family-borrows-backlog) + [design-legibility-borrows](epr:design-legibility-borrows-backlog).

### The Context Problem — what a measure carries into a place it didn't come from

Playnet answers *what is the unit*. This is the question one altitude up: when mishpat care activity aggregates in Texas, Alaska, Kenya, Guatemala, or Norway, what does the measure we form carry into that place that we did not put there on purpose? A directed reading program in comparative political economy and African development economics, assembled to test whether the Nordic outcome is a portable mechanism or a local accident — and to name, in advance, the traps a signal-forming substrate walks into when it arrives somewhere carrying assumptions built elsewhere.

The reading identifies **eight named traps**. Each changes how we should design a signal. Three matter most here.

- **An imported measure is an imported prior.** Consider Mkandawire on neopatrimonialism and Jerven on the numbers. Ship a default schema of what a healthy care economy looks like and it will grade Kenya against Norway. The F belongs to the measure.
- **An undifferentiated trust metric rewards a tight boundary.** The phrase "social trust" conflates the density of associations with how narrowly they draw their membership. The Nordic states *manufactured* their homogeneity.
- **Prefer observable mechanisms to imputed aggregates.** Compare unequal-exchange drain accounting with directly countable capital flight. A council can argue with a mechanism. When an aggregate buries its theory of value, the council can only accept it or reject it. Either response falls short of deliberation.

Scott's warning applies to us too. Using witnesses to make activity legible is exactly the move he warns about. Better intentions give us no exemption.

The open ground the reading identifies rather than closes: Alkire-Foster composes survey responses and Ostrom composes case studies, but **nobody has composed *witnessed events* upward into structural claims** — which is exactly the protocol's primitive.

**Five controlled A/B pairs put the traps to the test.** Each comparison held one thing constant.

- Japan/Sweden tested welfare-regime typology.
- Israel/South Africa tested bounded solidarity.
- China/India tested the developmental state against institutionalism.
- Argentina/South Korea tested growth divergence.
- Rwanda/Bolivia tested measurement localization.

Each pair drew on practitioners close to the setting whose valid critiques had travelled little. The study classified the *cause* in each case as interest-suppressed, channel-suppressed, format-suppressed, narratively load-bearing or earned obscurity.

Five of the eight traps changed. **Trap 1 was falsified outright.** Korea's land reform went ahead under a state with almost no capacity. The question had been whether capacity came before the windfall. What matters is **whether an organized claimant holds a veto over the allocation rule at the moment of allocation**. Unlike arrival order, that can change over time and we can observe it.

The successor document converts the survivors from a design-time checklist into a **detector library**: each trap a context-relative Mishpat policy candidate carrying a *signature* (what the substrate observes), a *naive optimizer* (what maximizing the obvious quantity does with that signal), and a *redirect* (what the signal is actually evidence for). It also names the traps this substrate **amplifies** — portable contribution records intensify the kibbutz's positive-selection exit; cheap acknowledgment outruns expensive restoration; conferred description scales — and the **tensions** between traps, which are council business rather than architecture. The relocation it forces: Devaki Jain measured the care economy in Indian villages in 1976, six years before Waring, and the measurements did not travel — so the scarce thing was never the observation but the *claim attached to it*.

[Reading program →](epr:comparative-political-economy-reading-program-2026-08-07) · [Trap detectors →](epr:comparative-political-economy-trap-detectors-2026-08-07)

### The Succession Problem — what carries a public function across, and what the money is for

Playnet asks what the unit is; the trap detectors ask what a measure carries into a place it didn't come from. This work asks the two questions underneath both: **how does a substrate come to carry public function without conquering anything, and what is its posture toward money — inward and outward?** It exists because the manifesto opens on *"The Poverty of Currency"* and never says what the protocol's own posture toward currency is.

**It ships as three documents, and the split is the point.** The argument graduated into canon as [`succession.md`](../docs/content/elohim-protocol/succession.md) — a manifesto companion written for a reader who arrives *full*: the union organizer, the co-op operator, the socialist, the anarchist, the Georgist, the libertarian, the economist, carrying a formed account of capital and labour and a well-earned suspicion of anyone arriving with software and a vision. It is meant to be read **before** the manifesto, not after, because a reader with a politics already in place will have their priors eat the vision before the second page. It opens where Gesell opens — with why you were offered Marx and the market and never Proudhon — and it asks for no imagination at all, only that you consider a narrower claim in the vocabulary of the tradition you already know. What stayed in research is the **evidence bridge** below: grading, the file:line audit, the internal-corpus findings canon states as conclusions, and the mint. A blind reader on the combined draft returned REVISE on exactly this — *"it currently lives in two registers at once"* — and the split is the repair. The third document is the monetary sibling.

**The canon document** reads the mutualist lineage — Proudhon, Gesell, George, the WIR, Kevin Carson's *Exodus*, Michel Bauwens, Bernard Lietaer — for **what each one could not afford**, and finds one shape under six deficits. Every design in that tradition is solvent below a coordination-cost threshold and insolvent above it; none was refuted, each was priced out. Four of the costs are transactional (matching, underwriting, clearing, monitoring) and Sardex is the proof by construction — the ledger is trivial, the human brokers are the product. The fifth is **discernment**, and it is the one the tradition never named as a cost: George reached for a single tax and Gesell for a single stamp because a per-person judgment about what right relationship requires was unaffordable at scale, so a blunt universal rule stood in for it. When the marginal cost of applied wisdom tends toward zero the substitution is no longer forced — which is why canon's *"negotiated gradient of subsidy that respects each person's unique and unequal capacities"* is not softness but the more just instrument, and why **walking humbly with respect to what one holds is present-tense practice rather than a promissory note against a reform**. Succession then runs on two unilateral tracks: **liability absorption** (the network measures the public obligation it has taken on and hands a drowning municipality a line item, giving Carson's exodus the ledger it never had) and the **negotiated personal equilibrium**. It also retires the repo's own *structural illegibility* position — the network is uncapturable because it is thousands of ordinary compliant legal persons, not because nobody is home — against Ostrom's eighth principle, Scott read in full, the Ooki/bZx liability line, and our own trap A6. And it keeps Proudhon's weapon while completing it: **build until the scarcity that yields rent is gone, and build the kind that raises what the ground can carry**, because the extensive path lowers the floor while claiming to raise it, and the intensive path costs the one input nobody could mass-produce — social capacity.

**The monetary sibling** takes the same argument to the unit. **Inward**, a currency is a Mishpat *lens* — the shipped `author-lens` Commitment, six required fields, `role ∈ {lens, floor, ceiling}`, a deterministic `rule` and a declared `telos`, superseded rather than amended, plural by school — so the protocol supplies the grammar and detectors while a community supplies the currency, with **zero new DHT entry types and zero new commitment actions**. Eight never-rules arrive as floor/ceiling lenses, including the constraint canon already fixed: *the issuance of currency and credit* is common inheritance, so seigniorage is nobody's to privatise. It answers the tension no monetary authority is structurally permitted to name — medium of exchange versus store of value, held adversarially at the apex with one instrument and a technical register — by **decomposing rather than resolving** it, one lens per function, each with its declared limit, the sharpest being **preservation is legitimate; accretion is not** (George's unearned-increment line applied to time rather than place). **Outward**, the posture is **selective legibility**: maximally legible where a state's concerns are legitimate, structurally uncapturable where its instincts are acquisitive — refusing both illegibility and obsolescence-by-hyperinflation, the latter because its harm lands on exactly the non-participants the manifesto's emission posture exists to serve. The tax gate is the **bridge**, not the wall, and canon already calls money that.

The evidence bridge checks those claims against what we have built. Both canon and the monetary paper inherit its findings.

- The Rust token plane ships but lies dormant. It has no consumers, has never been DHT-anchored and uses `Float` balances. The review confirmed again that `discernment-mint` was open without authentication.
- We can describe a currency. To enact it, an authored lens needs `binds-policy` to *govern*. That piece is missing.
- Mutual credit has no implementation.
- There is **no economy habit and not one `@concern:` tag** in the shefa or qahal feature sets. The layer has no habit-bound proof by construction.

The first deliverable is therefore a red check. The spec comes after it.

[Succession without conquest (canon) →](epr:succession) · [Evidence bridge →](epr:succession-without-conquest-mutualist-lineage-2026-08-23) · [The monetary posture →](epr:monetary-posture-internal-currencies-external-fiat-2026-08-23)

### Which abundance, from the demand side — rest, contentment, and the cost of production

Canon's §5.6 asks *which* abundance from the supply side: some building raises what the land can carry and some uses it up. This note asks the half it leaves out: **how much wanting is the building for?** How much must be produced depends on how much we want, so **abundance compels the work**. Every new want is a claim on somebody's hours, usually the hours of people least able to refuse, and gains in efficiency get spent rather than rested (Keynes' fifteen-hour week never arrived). It also gives the *reason* for Gesell's demurrage, not just its mechanism: money that does not decay stops standing for the goods and labour it represents, which do decay. A carrying cost keeps the symbol tied to the thing, and circulation follows from that. Scripture draws the same line more precisely: the manna rotted when hoarded *except the portion kept for the Sabbath* (preservation for rest is legitimate; accretion is not), and in James 5 the rust on hoarded gold testifies against wages kept back by fraud. The argument opens and closes in the garden: Genesis gives provision before labour, rest before work, keeping as the shape of work, and one boundary inside the abundance, and Genesis 3 makes toil the cost of grasping. Revelation 21–22 lifts the curse on work, bears fruit every month for the healing of the nations, and never shuts the gates. The proposed manifesto line is **abundance is not the most a system can produce; it is a sufficiency people can rest in**, and it requires an input no mechanism supplies: **contentment**, which can be practised and made affordable but never imposed. The note also grades the operator's field observation on flat-rate tithing preached to an underwater congregation, and carries it into *Foundations for Christians and Technology* Modules 7 and 12. **The next link on this map is degrowth / post-growth economics** (Hickel, Kallis, Soper's *alternative hedonism*, Illich, Schumacher, Daly, Brueggemann's *Sabbath as Resistance*). It is noted, not surveyed, and belongs beside Meadows in the Limits Problem below.

[Which abundance, from the demand side →](epr:abundance-rest-and-the-cost-of-production-2026-10-11)

### Gesell's interest, read twice — the record's leverage over compute, and the store of value specialization needs

Canon states Gesell's mechanism (*money can wait, goods cannot*) and the monetary posture fixes its store-of-value limit (*preservation is legitimate, accretion is not*). This note, written after the operator finished *The Natural Economic Order*, asks two questions neither reached. **First: when the accounting record is itself the bank of what happened, does it hold Gesell's advantage over the providers of compute?** Yes, and more sharply than money over goods: compute is the most perishable good there is and a replicated record the most durable money. But the leverage lives at two points, not in the record: *admission* (whoever can delay acknowledgment collects interest in the supplier's time, the net-90 shape) and *claims derived from the record*. Replication dissolves the first rent, the exclusivity a centralized ledger adds to Gesell's, and inherits the second, which is why demurrage falls on balances and never on the record. The advantage runs backward to the record and forward to compute, and tilts toward the record as compute commoditizes; graduated claiming's attestation delay is the one place the admission float survives and needs a declared bound. Reading shefa §7.1's demurrage table through Gesell first looks inverted (compute paid in the most perishable claim; attribution never decays) and then resolves: **non-transferable attribution is the preservation instrument, and transferability, not the decay rate, is the test that keeps the table honest.** **Second: what store of value lets a person specialize once the hoardable medium is gone?** The tomato grower's four needs (continuity, insurance, stopping, the greenhouse) each have a native REA form that is not a balance: the Commitment (community-supported agriculture is the field form), the dignity floor, attribution, and the commons pool. The quit-your-job number is a risk figure, and it collapses when those three hold. The honest limit is depth, not storage: how far specialization reaches inside the mutualist ring before the bridge is needed is empirical, and the WIR's split payment is the only datum. The note offers one line for canon's call: *value is the witnessed event; balances are readings of it that exist only to move; attribution is the only thing allowed to last.* Nothing minted; two study items parked beside `binds-policy` and the carry-cost knob.

[Gesell's interest, read twice →](epr:gesell-interest-record-over-compute-and-the-store-of-value-2026-10-29)

---

## The Limits Problem — dynamics under a carrying capacity

We arrived at limits through philosophy — Robeyns' limitarianism, Georgist common inheritance, the Donut's floor and ceiling — and built governors accordingly: friction-gradient limitarianism, the per-substrate limitarian governor, Mishpat bounds. What we never wrote down is the *physics* underneath: the stock-and-flow model of the thing being bounded. **Donella Meadows** is the complement to the Beer reading in Foundations above — where Beer gives the shape of the regulator (variety, recursion, algedonic channels), Meadows gives the units the regulated system must be denominated in. The two are read together or neither is complete.

The survey covers *Limits to Growth* and its 1992/2004 updates, *Thinking in Systems*, the twelve-rung leverage-point ladder and "Dancing with Systems". It also takes up the under-read 1998 Balaton Group report *Indicators and Information Systems for Sustainable Development*. That's where the language of stocks and flows becomes a way to design indicators.

Meadows gives us names for what we had missed.

- **Regeneration rate.** A ratio of harvest ÷ regeneration > 1.0 is unsustainable. It's a *leading* signal, visible long before the stock looks depleted.
- **Sinks as well as sources.** We need to account for both.
- **Erodible carrying capacity.** Overshoot degrades the limit itself.
- **Resilience as redundancy of balancing loops.** We can strip out that redundancy with no immediate cost until the crisis that needs it.
- **The respite-time / response-time ratio** is the sharpest borrow. A system that generates problems faster than it can respond is, in her words, "quite simply, out of control". The only cures are to quicken the response or slow the growth. Effort is not on the list.

We also take her "forbidden numeraire". Publish *power* as a stock, a flow and a distribution. Our governors act on it but never show it.

Adjudicated against build state, the ladder reading is a barbell: strong at information flows, rules, goals, and paradigm; near-empty at buffers, stock-and-flow structure, and delays — precisely the middle rungs that require a dynamics model. The concrete find is a live unit error in `spatial_capacity.rs`, which compares an all-time cumulative sum to a sustainable *yield* (a rate), so utilization rises monotonically and every Place eventually reads as overshot.

**The largest take runs the other way, and is a contribution back to her.** World3 was one model with one parameterization computed centrally, and *Groping in the Dark* is her own self-critique of what that opacity cost the argument. This substrate already carries the machinery to build the version she could not: **plural per-EPR Mishpat lenses executing in parallel**, the **two-layer law** that puts rollups on the aggregate-projection layer where no global clock is required (aggregation is not synchronization — the constraint bounds the wrong thing), and `select → fold → aggregate` to carry a global query down and an anonymized answer back up. The **dataset becomes primary and World3 becomes one lens over it**, live alongside the Donut and planetary boundaries, swappable when a parameterization ages out — which is the plural-lens anti-regime-drift argument applied to global models, where it bites hardest. That aggregate is the dataset the **Global Orchestra** epic deliberates on. Two conditions carry: the lens must show its mechanism downward or a council can only accept-or-reject it (our own trap-detector rule, reached independently), and per-fold anonymity is an unsolved design constraint, not a footnote.

**Underneath the limits is a standing question the survey could not avoid**, and which `constitution.md` App. C has carried unanswered as deliberation question 5 ("the role of non-human entities"). Every limit here assumes the living world is the kind of thing whose capacity we owe something to, and imago dei does not on its face supply that — but our own canon does, in the verse `values-forward` already quotes for economics: *"the land is mine; you are but sojourners with me"* (Lev 25). Read plainly it grants the land standing **prior to human title** — not ours to damage because never ours — and the corpus has only ever drawn the economic half. **Kami** (coined by Botao "Amber" Hu; extended by civic.ai) is recorded as *bridge-legibility*: a second lineage reaching the same floor from a different ontology, which matters for a protocol meant to meet people who got here the other way. And the anthropocentric focus resolves as a **control-point claim rather than a rank** — we, our values, and the AI acting on them are the requisite-variety attenuator at biospheric scale, which puts human values on Meadows' two highest rungs (goals, paradigm), while the regulator sitting *inside* the plant means damaging nature is self-damage. An apparent conflict between human and ecological thriving is therefore the signature of a broken loop, not a contest of interests — which makes the **honest limit signal, not the declaration, the ethically decisive artifact**, and makes a broken carrying-capacity check a values failure rather than an arithmetic one.

Two confirmations from a second lineage: friction-gradient limitarianism is Meadows' own Way Out of the success-to-the-successful trap, and `habits.yaml`'s evidence rule is her Way Out of seeking-the-wrong-goal ("don't confuse effort with result"). Two declines, stated plainly: her privatization horn for the commons (our witness layer is a third horn she lacked — make the consequence *felt* without making the resource *ownable*), and leverage point #1's relativism, since two floors here are claim-not-frame — imago dei and physics — non-negotiable for different reasons. One correction offered to canon: the orchestra epic's "overshoot impossible" overstates — a protocol cannot remove the perception-delay term, only collapse it, so the keepable promise is that overshoot becomes *witnessed and priced*.

[Meadows and the Elohim substrate →](epr:meadows-systems-dynamics-cross-pollination-2026-08-11)

**Next exploration, not yet surveyed: degrowth / post-growth.** *Limits to Growth* is degrowth's founding text, so the survey belongs here. The questions it owes this corpus are listed in [which abundance, from the demand side §5](epr:abundance-rest-and-the-cost-of-production-2026-10-11): whether degrowth actually conflicts with canon's "build until the scarcity that yields rent is gone", or whether Hickel's *selective* degrowth is the intensive column under another name; who is asked to degrow, since nobody below the floor can be; chosen sufficiency versus imposed austerity; and whether degrowth has any answer to the rebound effect besides willpower.

---

## The Edge Problem

How does a decentralized protocol meet people where they are — in browsers, behind NATs, without installing anything — without becoming the centralized chokepoint it's trying to eliminate? The doorway is the answer we're exploring: a gateway that proxies, caches, and federates, but never owns. Federation with Matrix and ActivityPub, WebRTC signaling for peer-to-peer when possible, graceful fallback when not.

The closest external mirror of the doorway's job is **Distributed Press** (Hypha Co-op): a publishing platform that seeds one site to HTTP + IPFS + Hypercore, plus a **Social Inbox** that gives static/distributed content a live fediverse presence. Its design validates the doorway's own instincts — split the durable Actor/Outbox/Posts (static *projections*) from a thin dynamic inbox (follows/replies/likes), authenticate with the site keypair rather than an account, and bridge P2P content to the fediverse via the draft **FEP-1042** proposal's HTTPS-alias URLs (an ActivityPub-flavor companion to our committed `atproto-lexicon-projection-doorway` spec, which defers AP generalization until a driver appears). Surveyed June 2026.

[activitypub-federation-prior-art.md](activitypub-federation-prior-art.md) (Distributed Press Social Inbox, FEP-1042, Agregore — pointers for doorway federation brainstorming)

**Key references:**

- [Distributed Press](https://distributed.press) + the [Social Inbox](https://github.com/hyphacoop/social.distributed.press) (Hypha Co-op) — open-source publishing that seeds to HTTP/IPFS/Hypercore and gives static sites a minimal ActivityPub inbox. [FEP-1042 "Peer to Peer Fediverse Identities"](https://codeberg.org/fediverse/fep/src/branch/main/fep/1042/fep-1042.md) (a draft FEP, [announced](https://distributed.press/2024/08/14/our-shiny-new-bridge-between-peer-to-peer-protocols-and-activitypub-implementations/) by Distributed Press as "FEP-1024") bridges P2P content into the fediverse via HTTPS aliases; [Agregore](https://agregore.mauve.moe/) is the distributed-web "loyal client." [Cross-pollination survey →](epr:hypha-distributed-press-cross-pollination-2026-06-23)

---

## The Trust Substrate

Why Holochain and not a blockchain? In an agent-centric architecture your data lives with you. Validation is intrinsic to the data type, and there's no global consensus bottleneck. The DHT raises its own questions. How should we tune gossip and shard a content-heavy network? How can entry validation enforce constitutional constraints without central authority? The aim is to make the substrate invisible while keeping it trustworthy.

The [July 2026 ontology-systems survey →](epr:ontology-systems-survey-reach-reconciliation-2026-07-22) asks how to derive reach and visibility from evidence. It traces the ontology through Palantir Foundry, the REA/ValueFlows lineage, Zanzibar/ReBAC and what survived of the semantic web. It revisits the failure of Cyc's centralized reasoner for what it teaches about distributed inference.

Three companions follow that argument.

- The [letter to REA practitioners →](epr:letter-to-rea-practitioners-observed-presence-2026-07-22) names three organs REA lacks. They are a check algebra, a clock and the observer.
- The [graduation evaluation of W3C OWL 2 →](epr:owl2-graduation-floor-ceiling-ontology-2026-07-23) weighs what we take and refuse from the field's most serious ontology attempt. We most need a first-class term for *where the ontology's judgment ends and a person's begins*. No formalism has one. Our own corpus has already authored it three times.
- The [letter to the shapes and policy practitioners →](epr:letter-to-shapes-practitioners-where-rule-ends-2026-07-23) sets out what we can offer back. It coincides with SHACL 1.2 Core's Working Draft and the ODRL CG's work on evaluator semantics. The *refer* verdict, the positive witness and the derived-vocabulary declaration all run here. The clock remains a gap.

[When two communities say the same thing and mean something different](open-ontologies-cross-pollination-2026-12-28.md) revisits OWL 2 through ten Open Ontologies trials. Follow a disputed entitlement, a public service and two meanings of unattended work.

[Holochain implementation guide](../../elohim/holochain/README.md)

**Letter to Holo and Holochain core (2026-10-08)**

A one-paragraph question about our conductor Prometheus exporter prompted this reply. It starts with how core observes itself today. Core uses Influx, built for Wind Tunnel, and a real Nomad cluster for thirty minutes on Thursdays. The letter explains why our fleet runs on k8s and what duration measures that breadth cannot.

Read it for what core should adopt and why the label audit is the real risk for production users. It covers upgrade and rollback as defences of DHT integrity, then brings arcs and our dataplane together as two halves of one scaling story. It closes on the Observability epic's opening claim. On both sides, capture is an undeclared stewardship relationship. [Letter →](epr:letter-to-holochain-observability-capture-2026-10-08)

---

## The Content Addressing Problem

How can a reader open a document quickly and still verify the bytes? EPR separates the **Head** (metadata peers announce), the **Document** (the body peers cache) and the **Bytes** (shards stewards deliver). The earlier `rust-ipfs` investigation explored how to map those tiers to IPLD, encode documents with DAG-CBOR and resolve their content identifiers. It followed `dariusc93/rust-ipfs` with connexa.

For two approaches to delivery, read the [23 June 2026 survey of Distributed Press and Hypercore](hypha-distributed-press-cross-pollination-2026-06-23.md). Distributed Press let publishers seed a site to IPFS and Hypercore. Hypercore's signed Merkle tree let a peer fetch and verify selected blocks from an append-only log.

### The Encoding Half — canonical bytes vs. schema-relative compactness

Two peers that share no code still need to produce identical bytes for the same content. The [11 August 2026 survey](epr:serialization-canonicality-cross-pollination-2026-08-11) asked whether a schema could spare DAG-CBOR the cost of repeating map keys while preserving canonical encoding (RFC 8949 §4.2.1).

The survey found that `serde` supplied traits, while the encoder determined the wire format. In the `elohim/epr` code it examined, every `canonical_bytes()` built a `BTreeMap<String, Ipld>` by hand. Swapping a derive framework would have changed none of the bytes being hashed.

**Canonicality and compactness are separate questions.** The survey compared schemaboi, Borsh and SSZ. Borsh and SSZ offered canonical binary encoding. Independently written Ethereum clients agreeing on SSZ bytes showed why that matters. The authors set aside Cap'n Proto, FlatBuffers and rkyv because speed alone could not guarantee byte stability.

A third question is how readers handle a changed schema. Avro identified schemas by a content fingerprint. [Cambria](https://github.com/inkandswitch/cambria-project) supplied a way to translate between versions by composing reversible steps along the shortest path. In August 2026 the authors recommended borrowing that model. They held off on the dependency because it was TypeScript-only, dormant since 2024 and described itself as pre-production.

Keep the original signed document. Translate it when reading, since the translated bytes have a different CID and nobody signed them. Call that operation a *migration*. Mishpat already uses *lens* for governance standing (`find_lenses_governing_epr`).

The survey recommended keeping DAG-CBOR. It left open whether schemas should themselves be content-addressed EPRs, a question shared with the DNA upgrade path. It also reported that eprfs tagged some non-CBOR bytes as DAG-CBOR, so the same file could receive two CIDs. Check today's encoding paths before relying on that August finding.

---

## The Archival Problem

Content addressing answers *how bytes get named and verified*. It does not answer *whether they survive a decade*. The protocol's hot path is steward-delivered shards on a trust-weighted mesh — fast, pluralistic, governed by relationship. But what about cold storage? What about content that has graduated past active stewardship and needs a substrate that will still answer in twenty years, even if no household-cluster steward chooses to keep carrying it?

The DDS Working Group has narrowed its options for archival storage to **Arweave**, **Filecoin** and **Logos**. These communities have spent a decade building exactly the layer the protocol leaves to others. The survey asks three questions.

1. Where is there enough alignment to justify doorway projection as an optional bridge to cold storage?
2. Which projects are different enough that we should study them for comparison alone?
3. Does our working thesis hold? **Elohim Protocol may be the comprehensive target for what these orgs say they are trying to do**. Can stewardship bring civil-society infrastructure, sovereign computation and permanent legibility together without organizing them around a market or a token?

That thesis is worth testing rather than asserted. The survey is the test.

**Arweave** — Permanent storage as protocol primitive. The blockweave structure ties a new block to a randomly-sampled prior block, making storage-of-history the proof-of-work substrate; the storage endowment captures a one-time fee that funds perpetual replication actuarially. Closest to a "civilizational hard drive" framing — pay once, persist forever. Funding is endowment-based; governance leans toward minimal-protocol, market-driven.

**Filecoin** — Incentivized IPFS. Storage providers stake FIL and prove they hold contracted bytes via proof-of-replication and proof-of-spacetime; clients pay per deal; the network polices delivery via slashing. Closest CID/IPLD lineage to our own rust-ipfs work — the wire formats are nearly cousins. The hardest question is whether market-priced storage deals fit a stewardship economy at all, or whether they belong in a different value language entirely.

**Logos** (logos.co) — Status's broader sovereign-network stack. Frames itself as a social movement plus a unified technology stack: Waku (private p2p messaging), Codex (decentralised storage with durability guarantees), Nomos (consensus), plus networking and execution layers. Of the three, Logos is the closest peer to Elohim in scope — explicitly civil-society-oriented, full-stack, multi-protocol — and therefore the most important to read carefully for both alignment and divergence. *(Factual caveat: the Logos sub-protocols evolve fast; testnet was at v0.1.2 at survey time, and the public site does not always name Waku/Codex/Nomos directly. Confirm component status when cloning.)*

The deliverable from this survey is not a comparison matrix. It is a decision: which of these belongs in our doorway's projection layer as an optional cold-path archival target, and which are simply prior art we should learn from before deciding our cold path doesn't need their help at all.

To inspect the source locally, use the names `arweave`, `filecoin` and `logos` in [Deep-Context Repos](#deep-context-repos-cloned-on-demand).

---

## The Networking Problem

Steward nodes don't form flat peer networks — they form trust-weighted meshes where affinity to content determines topology. libp2p gives us the protocol primitives (request-response, gossipsub, Kademlia), but the research questions are about NAT traversal at scale (tx5, sbd relay), peer discovery that respects affinity, and how the steward topology emerges from individual stewardship decisions rather than being centrally planned.

[Hypercore and Holepunch for data delivery and NAT traversal](hypercore-holepunch-prior-art.md)

**Key references:**

- [Hypercore / Holepunch](https://github.com/holepunchto/hypercore) — a secure single-writer append-only signed log (BLAKE2b merkle) with **sparse replication** ("download only the blocks you need" = "replication follows relationship"), plus [HyperDHT](https://github.com/holepunchto/hyperdht): peer discovery by topic with **UDP holepunching** as a first-class feature. Structurally a Holochain source chain but *integrity-only* — a candidate data-plane substrate beside iroh/libp2p, never a truth layer. Autobase is multi-writer-convergence prior art (vs. Automerge). Surveyed alongside Distributed Press (which publishes to Hypercore) in the [June 2026 cross-pollination →](epr:hypha-distributed-press-cross-pollination-2026-06-23).

---

## The Peer Problem — Freenet

Every other entry in this index is prior art we borrow from. Freenet is different: it is another team solving *our* problem — a full-stack decentralized substrate with a live network of hundreds-to-low-thousands of peers, a whitepaper, published telemetry, a decentralized git forge, and an agent-development discipline that independently converged on our own (`skills/<name>/SKILL.md`, hooks, subagent review panels, design docs signed "[AI-assisted - Claude]"). It therefore gets a confrontation rather than a survey: compare, attack in both directions, and separate what we take from what we leave.

The bet each project makes is the inverse of the other's. Freenet's thesis is to *"separate what merges from how it propagates"* — the application supplies its own lattice (an idempotent commutative monoid) and the platform stays generic over the algebra. We fix the substrate's semantics — a validating DHT, notarized provenance, an 8-level reach ordinal, REA commitments — and let applications compose within them. **Freenet buys generality and pays in refusal; we buy refusal and pay in generality.** That single trade predicts nearly every difference: their merge is *total*, so it cannot express "reject this update unconditionally" — no double-spend defense, no uniqueness, no revocation-that-can't-be-un-revoked — and their contract interface `validate_state(state, params, related)` has **no requester parameter**, so authorization is inexpressible at the layer that owns state. Their access model is binary (replicated-public contracts vs device-local-private delegates) with encryption as the only thing in between; there is no gradient, and no venue in which an outsider could negotiate for one.

What we take, in order of leverage: **capability-relative hosting budgets** sized from `min(RAM, cgroup)` (we already read the cgroup limit and never consume it); *"distance is a **placement** input, never a **retention** input"*; *"upstream is computed, not stored"* (derived state self-corrects, formation flags rot, and a strict total order makes cycles structurally impossible); *"there is no relay category"* as an ontology-collapsing audit; and the process rules — **"instrumentation is horizontal"** (a PR adding a mechanism without telemetry *for that mechanism* gets bounced) and per-node-aggregate-scalars-only telemetry. What we leave: location derived from network address (their `connection_manager.rs` carries a signed *"DISCLOSED and ACCEPTED"* eclipse tradeoff with an unevictable attacker), state that is unverifiable from its key, and total merge as the state model.

The sharpest mutual finding is a shared pathology rather than a difference: **dead configuration that reads as shipped capability.** As surveyed 2026-07-27: their paper claims WASM fuel limits while `enable_metering: false`; ours declared `enable_eviction: true` with zero readers. A *"constant or flag with no reader"* lint is the most reusable artifact the engagement produced.

[Peer confrontation →](epr:freenet-peer-confrontation-2026-07-27) · implementation sequencing in [`freenet-lift-and-shift`](../docs/superpowers/plans/2026-07-27-freenet-lift-and-shift-plan.md) · manifest clones: `freenet-core`, `freenet-git`, `freenet-agent-skills`, `freenet-paper-1`.

---

## The Peer Problem, second instance — WeAll

[WeAll](https://github.com/errol1swaby2-bit/WeAll-Protocol) is a one-author Python HotStuff-BFT Layer 1 for constitutional governance — public-only civic state, direct-democracy proposals as replayable records, two-tier native Proof-of-Humanity that production deliberately refuses to run, deterministic dispute panels, group-scoped electorates, a frozen consensus profile with a ten-path governance whitelist, and an evidence discipline (NO-GO tables, generated blocker reports, truth-boundary linters) that is the closest sibling of our habit register we have met. Its author asked the peer-review channel for critique of *governance capture resistance while the participant population is small*; this is the review, in the Freenet confrontation's shape. **WeAll buys closure and pays in flatness; we buy gradient and pay in closure** — they can say exactly who decided and cannot express a decision binding on fewer than everyone; we can scope a decision to a household and cannot yet hand two strangers one artifact proving it was made.

The code suggests that capture at small N is a **parameter-ordering problem before it is a threshold problem**. The default threshold is strong (two-thirds of the whole electorate). In three contests a participant can set the rules after reading the field.

- The *proposer* sets the quorum (`quorum_bps = 1` → one vote passes a validator-set change).
- The *reporter* fixes the dispute-panel seed. It's a sha256 over inputs the reporter chooses, with no randomness.
- The *enrolee* overrides the juror reputation floor.

All three remain latent behind a ballot launch gate that fails closed on production. All three were new to the authors' own audit ledgers.

The reverse confrontation stands too. Our mishpat integrity validators never read the author, so any agent can commit a `constitutional` Precedent. Our vote path has no one-vote check. Both findings went into the authority cluster.

The review closes on premises (§8, *a hash or a story*). WeAll's floor is the teacher. A fully replicated DHT already is a global consensus and nobody should want one. A hash will never establish a human. Our bet is witnessed humanity through attunement instead of filters.

We share their Art. X refusal of client authority more than "ceiling" suggests. No device or agent makes an unchallengeable stand. Neither keys nor compute confer sovereignty. We differ only in what we mean by "the network". They mean one chain's validator set. We mean the plurality of validators across holons.

[Peer review →](epr:weall-protocol-peer-review-2026-10-10) · [Letter to the author →](epr:letter-to-weall-peer-review-2026-10-10) · manifest clone: `weall-protocol` · minted into [arch-authority-in-integrity-backlog](epr:arch-authority-in-integrity-backlog), [commons-holonic-stewardship-backlog](epr:commons-holonic-stewardship-backlog), [measure-family-borrows-backlog](epr:measure-family-borrows-backlog). Prior art it should sit beside and we had not surveyed: Kleros (stake-weighted sortition, *p + ε*), the Proof-of-Humanity registry / BrightID / Idena (vouch-and-challenge), Ford 2020 on proofs of personhood, Keidar–Lewis-Pye–Shapiro–Talmon *Constitutional Consensus* (2025).

---

## The Charter a Community Brings — Open Networked Earth

[Open Networked Earth (O.N.E.)](https://github.com/kyberlex/ONE) is a pseudonymous systems engineer's AI-assisted corpus, public since 2026-09-19: a 46-article constitution for a post-work commons (usufruct, sortition assemblies, physical-unit accounting), staged seed-node blueprints, a six-volume novel series, a browser sim, and a Julia co-simulator. It is read here as a **collaboration**, with Elohim as the enabling architecture. ONE's institutions translate into a charter layer, lenses, measures, an app, and content. Each mechanism is held as one plural governed artifact among others (middot measures, mishpat lenses), never as the right answer, ours or theirs. The shared need the map surfaces is architectural: pin any procedure (a draw, a threshold, a consequence ladder), run it reproducibly, witness it, and hold several side by side.

[Translation map →](epr:kyberlex-one-translation-map-2026-10-24) (includes *where Kyberlex is coming from*: lineage through Bauwens/P2P Foundation, Ostrom, Cockshott, Bookchin and Robinson; their own words on method and doubt) · manifest clones: `kyberlex-one`, `one-commons-portal` · mint pass proposed, not yet folded

---

## The Ancestor — Secure Scuttlebutt

Most of today's local-first field descends from Secure Scuttlebutt (2014–~2024), an offline-first social protocol that replicated by gossip. An identity was a bare cryptographic keypair. Each identity published one signed, append-only feed. Replication followed the friendship graph.

SSB deliberately left the hard work to the social layer. People had to work out account recovery, moderation, economics, deletion and how to use two devices. Those omissions match our feature list item for item. SSB gives us a control group for the whole design because the experiment is *complete* and its own architects wrote the post-mortem before moving on.

The August 2026 retrospective compares ten axes across five cloned ssbc repos and the successor ecosystem.

- **What we take.** SSB shipped private-message encryption for a decade. Our encryption layer remains unbuilt, the one axis where SSB is decisively ahead. We also take their disciplines for limiting replication bandwidth and their way of working offline with a USB stick. We have no equivalent for that.
- **What we watch.** Volunteer relays were supposed to fade in importance. They became de facto infrastructure, a risk our doorway gateways share. First sync took an hour and moved gigabytes, capping growth at tens of thousands of users. Our full-replication conductors face a similar ceiling.
- **What we leave.** A key stood for identity with no recovery path. Two devices writing at once could break a feed permanently. Posts were so permanent that people feared their own words.

[Ancestor retrospective →](epr:ssb-scuttlebutt-ancestor-retrospective-2026-08-03) · manifest clones: `ssb-protocol-guide`, `ssb-db2`, `ssb-server`, `ssb-ebt`, `ssb2-discussion-forum`.

---

## The Sibling Craftsman — p2panda

p2panda is the SSB descendant that took its ancestor's post-mortem seriously. The three-person Berlin team comes from the same CCC/solarpunk milieu as SSB. In 2024 they deprecated their own monolithic node (aquadoggo) and rebuilt it as ten Rust building blocks over iroh, independent of data type.

They offer an I/O-free core, trait-per-domain stores, pluggable sync protocols and a group-encryption crate grounded in research. You bring your own CRDT. The team shipped Reflection, a collaborative GNOME editor, as the worked proof.

No other stack in the field comes as close to ours. We share Rust, iroh, CBOR, Ed25519, BLAKE3, SQLite and append-only logs. That makes this the one project whose *engineering discipline* transfers almost without translation. The August 2026 survey covers workspace-declared lints, feature-matrix CI and changelog and release runbooks. Above all, the team proved it could dissolve its own monolith into blocks that outlive the framework.

An audit of our own workspace found a gap between building blocks and services. The survey uses that audit to order seven items for adoption, from lint contracts in the manifest to a ranked sequence for extracting crates. It flags `p2panda-encryption` as a serious candidate for our unbuilt encryption layer. Audit status remains unresolved. As with Holepunch and SSB, writer-signed validity, key-as-identity and ACL-as-authority never cross into the truth plane.

[Cross-pollination survey →](epr:p2panda-cross-pollination-2026-08-04) · manifest clones: `p2panda`, `p2panda-aquadoggo`, `p2panda-reflection`.

---

## The Substrate Mirror — Holepunch

[Holepunch](https://github.com/holepunchto) — the company behind the **Hypercore** stack and the **Pear** runtime — is the most mature fully-P2P application stack in the JS ecosystem: append-only logs, a holepunching DHT, multi-writer convergence, blob/FS composition, reliable UDP, and a real shipped app (Keet) with **no servers**. Where Distributed Press mirrors the *doorway* and Hypha DAO mirrors the *collective*, Holepunch mirrors **the substrate itself** — how bytes move, how peers find each other across NATs, and how content stays available without leaking read access.

The one-line verdict: it is the most architecturally-aligned external P2P stack we have surveyed, having independently rebuilt our entire data plane — **and that is exactly why the integrity-vs-validity line must be drawn most carefully here. Alignment is the seduction, not the safety.** Borrow the transport and the blind-hosting patterns; the trust layer stays ours. Compressed for outreach: *Holepunch trusts the writer's key; Elohim trusts the network's validation — integrity is what a Hypercore proves, validity is what only the DHT can.*

Note this survey **supersedes in scope** (not replaces) the two earlier Holepunch notes: [the Hypercore note](hypercore-holepunch-prior-art.md) is a single-primitive capture, and the Distributed Press survey saw Hypercore through the publishing lens. This one is org-wide, gate-adjudicated, and seam-routed against grounded build-state.

[Cross-pollination survey →](epr:holepunch-p2p-dataplane-cross-pollination-2026-06-24)

---

## The Realtime Problem — Backstitch

Is realtime SCM possible? [Backstitch](https://backstitch.dev) (Ink & Switch) is the field's first shipped answer we have surveyed: real-time version control for the Godot engine — branches as Automerge documents, scenes parsed into structured CRDT trees so node-level merges converge by construction, a mandatory Merge Preview → Confirm ceremony at the branch boundary, reverts as forward inverse-commits, save-granularity sync over an optional [samod](https://github.com/inkandswitch/backstitch-sync-server) relay. The one-line verdict: **yes, demonstrated for structured artifacts at small-team scale — and the demonstration is load-bearing for what it is NOT**: not git (zero git objects; "git compatibility" = two uncoordinated VCSs sharing one working directory), not keystroke-realtime, not ceremony-free, and **not identity-bearing** (plaintext usernames, unauthenticated relay) — which is the half this protocol has and backstitch lacks, so the pollination runs both ways. The survey grounds the take against our own Automerge sync plane (same automerge generation, deliberately replication-not-authoring, amber/green authority discipline), the quantified concurrent-sessions-one-worktree pain, and brit — whose covenant plane (trailer grammar, implemented `AgentKey` signing, ratification ceremony) is exactly what a realtime plane composes WITH, parallel planes meeting at the Confirm gate. A brit-native companion note (first entry in `brit/docs/research/`) settles four standing brit questions from its tree: the trailer registry's real shape, `AgentKey`'s implemented status, the deliberately-deferred commit-lift, and the Nexus dependency path.

[Cross-pollination survey →](epr:backstitch-realtime-scm-cross-pollination-2026-08-15) · brit-native composition note: [`brit/docs/research/`](../../elohim/brit/docs/research/backstitch-realtime-scm-brit-composition-2026-08-15.md) · manifest clone: `backstitch`.

---

## The Ecosystem Mirror — Nostr Compass and the Nostr prior art it indexes

What does a protocol ecosystem look like when it ships the surfaces before the substrate, and what does an agent-run account of it teach our own machinery? [Nostr Compass](https://nostrcompass.org/en/about/) is a weekly, MIT-licensed Nostr newsletter with a 134-page topic index. It is produced by an agent pipeline (`CLAUDE.md`, `skills/_COMPASS/`, ten agents) that runs on receipts. A release may be skipped but never silently skipped (a blocking triage-coverage gate). The publication log is generated from the run's receipts and never hand-edited. Only the deploy matched to the merge commit is credited. Each signed event is read back by id from at least five durable relays. That is our own evidence discipline, gated more mechanically than our research mint pass. **Take its gates and leave its trust root**: every receipt ends in one key's signature. Part II uses the topic index as a map and reads ten cloned projects through four cuts. (1) A Nostr event id fuses author and clock, while an EPR CID excludes the proof. (2) Every Nostr client re-derives authority, while ours belongs in one integrity validator, which we have not yet built for collectives. (3) Concord's `prev`-chained editions independently reach our declared-head ordering. (4) Nostr has no succession when a key is lost for good; ours is designed and three recovery variants are still stubbed. The takes are range-recursive reconciliation (negentropy), LAN discovery for iroh (FIPS), an authority citation re-rooted in CIDv1 links up the holon graph (Concord's `vac`, minus its owner key), so a holon answers to the constitutional constraints of the holons above it, not only to its own roster, and *a delegate cannot widen its own grant* (Keycast). Also taken: agent authorship kept apart from its authorizer, with private per-turn usage records (Block's Buzz), schema sample fixtures (schemata) and claim transfer (Bitcredit). Reading napplets against our tree found a live defect: html5-app bundles run same-origin with `allow-scripts allow-same-origin` and can read the session token.

[Cross-pollination survey →](epr:nostr-compass-ecosystem-cross-pollination-2026-10-29) · sibling: [The Forge Problem — ngit](epr:ngit-nostr-git-forge-cross-pollination-2026-10-29) · manifest clones: `nostr-compass`, `concord`, `marmot`, `keycast`, `buzz`, `contextvm-sdk`, `naps`, `fips`, `negentropy`, `schemata`, `bitcredit-core`.

---

## The Forge Problem — ngit and Radicle

Who may move a ref, how a reader proves it, and where the bytes live. These are two peer-to-peer forges read side by side.

**[ngit](epr:ngit-nostr-git-forge-cross-pollination-2026-10-29)** (Nostr, 2026-10-29) splits a repository into maintainer-signed *state* replicated as events and *data* on interchangeable git servers. It settled the doctrine verdicts that later forge surveys cite: a signature is provenance, never standing (ngit L1); signed state is ordered by an expected prior, not `created_at` (L2); git is a bridge, not our store (L4, H9).

**[Radicle / Heartwood](epr:radicle-heartwood-cross-pollination-2026-11-05)** (2026-11-05) is the longest-running p2p forge, read as a **failure archive for the artifact-storage sprint**. Heartwood built a working state plane (sigrefs hardened over seven releases against grafting and replay, delegate-quorum canonical refs where divergence is an error rather than a recency contest, verify-before-apply for refs). It never built a data plane for artifacts: large data is pointed at git-annex/LFS, CI job COBs carry no output digest, and the only replica target is a client-side per-operation default with no repair loop. Its 2026-09-23 disclosure (unencrypted, unauthenticated transport; Node ID impersonation; fix = a partitioning move to iroh) is the cost of a hand-rolled transport. The headline lesson: **a push-time replica count is not custody**, so a channel head moves only on fresh, authenticated, non-publisher custody of the whole chunk closure. Reading Radicle against our tree found two live defects in our own plane. Inventory gossip applies a sender-declared holder `peer_id` that is never bound to the gossipsub-authenticated author, and custody counts read those rows. `BlobStore` writes inline blobs non-atomically and serves them without re-hashing. 14 ranked lessons, 8 takes, 9 sprint design inputs (D0–D9, mapped to R12 a–e), and a challenge pass (36 claims adversarially verified, Codex cross-family review, Claude integrity review).

Manifest clones: `heartwood`, `radicle-rips`, `radicle-ci-broker` (the latter two over plain git HTTP from `seed.radicle.xyz`).

---

## The Collective — Hypha DAO

[Hypha DAO](https://github.com/hypha-dao) is a decade-deep project building tooling for DAOs/DHOs — "Decentralised Human Organisations" — and the closest external mirror for our *autonomous-entity and collectives* work (the recursive-Qahal substrate: `Collective` / `Membership` / `CollabAgreement`).

The one-line verdict: **Hypha is the closest philosophical fellow-traveler the protocol has, and its substrate is the cleanest thing to reject.** It independently reached human-at-the-heart, collective-stewardship-as-apex, capital-decoupled-from-voice, non-transferable decaying standing, and fractal/membranic nesting that maps almost 1:1 onto recursive-Qahal — then built all of it on a global-consensus token blockchain, which is precisely the trust root we exist to avoid. Borrow the mechanics and the framing; reject the chain and every transferable token.

**⚠ Name-collision guard** — this is the `hypha*` scar tissue the index warns about, and it has already cost confusion once. **`hypha-dao`** (this survey, the collective) ≠ **`hyphacoop` / Distributed Press** (the doorway survey, `2026-06-23`) ≠ **hypha-network**. Check the date suffix before citing.

[Cross-pollination survey →](epr:hypha-dao-autonomous-collectives-cross-pollination-2026-06-24)

---

## The Evidence Problem — Prometheus (Permaculture DAO)

[Permaculture DAO / Prometheus](https://github.com/Permaculture-DAO) is a one-steward, verification-first project recording regenerative land evidence (soil, water, biomass, 27 MRV indicators from a Sicily pilot in pre-registration) on a single-DNA Holochain 0.6.1 hApp behind a GPG-signed canon. It is the closest external mirror for the *evidence ladder* itself: claim → observation → evidence → provenance → integrity → verified indicator → admissibility → value, with the lowest unresolved gate controlling the permitted claim.

The verdict is **a sibling in discipline and a stranger in substrate.** Five small checks keep their claims honest.

- The integrity zome keeps the `TEST|REAL` evidence classes distinct (`REAL_DATA_PERSISTENCE_GATE_CLOSED`).
- Whoever captures the evidence cannot review their own work.
- Ordered claim tiers prevent overclaims to investors.
- A prose linter fails "guaranteed return".
- A ratification note names unmet conditions.

Each would cost us little to adopt. We already have the observation plane, consolidated attestation, the reach ladder and release manifests with thresholds. We also have the household-to-fleet evidence ladder they're still building toward. We leave their runtime behind. It has one cell, one key and a `validate` that accepts every link.

The survey closes with a possible partnership. Their app would consume our plane at the bridges seam. They would bring the domain, devices and reviewers. An agent isolated from our context reads the survey from their side and amends the table of who takes what.

**⚠ Name guard** — their "Prometheus" is not the metrics system our conductors export to; their DNA "hearth" is not `topeuph-ai/hearth` on hAppRadar; their "Genesis" line is not our `genesis/` tree; "DAO" is a name, there is no token or chain.

[Cross-pollination survey →](epr:permaculture-dao-prometheus-cross-pollination-2026-10-08) · minted into [measure-family-borrows-backlog](epr:measure-family-borrows-backlog), [arch-authority-in-integrity-backlog](epr:arch-authority-in-integrity-backlog), [design-legibility-borrows-backlog](epr:design-legibility-borrows-backlog), [arch-workspace-discipline-backlog](epr:arch-workspace-discipline-backlog) · manifest: `prometheus-happ`, `prometheus-canon`, `prometheus-runtime` (not cloned by default).

---

## The Machine-Witness Problem — Unified Attestation and remote attestation

[Unified Attestation](https://uattest.net/) is Volla's open-source alternative to Google Play Integrity (March 2026): a privileged Android service obtains a hardware key-attestation chain bound to a request hash, one backend checks it against OEM-enrolled builds and signs a 60-second verdict token, and an app server verifies the token offline. Two critiques frame the reading. [lumi](https://lumi.codeberg.page/blog/remote-attestation.html) rejects the category ("the same thing, just with a different authority"); GrapheneOS rejects the shape, since the same hardware API already supports plural certifiers publishing signed data that relying parties verify themselves. Volla matters to us for a second reason: it is also the vendor that shipped Holochain apps on the Quintus.

The survey's answer to *is our attestation the same thing?* is **no**, and it proposes the vocabulary to keep it so. Platform attestation is hardware testimony about a machine's software state, delivered to a party who can then refuse the machine's owner. Elohim attestation is a principal's signed claim about a content-addressed subject, at a reach, weighed by each reader's own policy and counted in principals with standing. **We attest artifacts and acts; they attest machines.** Read in source, Unified Attestation's backend generates and stores the OEM endorsement keys it later judges, its "federation" is an admin-curated key list, and its policy is whatever an OEM enrols; it has also drifted toward its critic with a public registry and a client-side verifier.

What we take is discipline, not mechanism: a **direction test** for any evidence about a device (who verifies, who chose the policy, what the relying party can do to the device's human), *signed data verified locally from plural sources, never a verdict API*, and the word **platform evidence** for machine state, admissible in compute placement and never in standing or reach. For peer-executed code the note finds our design is the inverse of DRM (the device owner constrains the visiting code) and that re-execution by a second principal is stronger than a hardware quote for integrity; confidentiality from the provider is the one case a TEE addresses, and our first answer there is reach. The finding that matters most is about us: the comparison flatters our design and not our enforcement (issuer authorization still accepts all).

[Cross-pollination survey →](epr:unified-attestation-remote-attestation-cross-pollination-2026-11-18) · minted to [commons-holonic-stewardship-backlog](epr:commons-holonic-stewardship-backlog) row 54 · manifest clones: `uattest-backend`, `uattest-android-service`, `uattest-android-sdk`, `uattest-vbmeta-build-submit`, `uattest-website`.

---

## The Stewardship Problem

"Take it with you" means a desktop app that runs a Holochain conductor, stores your data locally, and works offline. Tauri gives us the native shell; the hard problems are conductor embedding lifecycle, identity handoff between web and native contexts, deep link routing across cold and warm starts, and making offline-first feel seamless rather than degraded. This is where stewardship stops being a principle and becomes a UX.

[Steward desktop guide](../../steward/device/README.md)

---

## The Assessment Problem

How do you measure human growth without reducing it to a score? Sophia renders assessments in three modes — mastery (graded), discovery (psychometric), and reflection (open-ended). The research is about what makes each mode work: IRT for adaptive difficulty, instrument design that surfaces authentic values rather than socially desirable answers, and scoring models that inform the learning path without flattening the learner.

[Sophia assessment guide](../../sophia/README.md)

---

## The Deliberation Problem

How does the protocol surface, mediate, and verify collective deliberation without flattening it? qahal is the pillar where disagreement is supposed to be tended rather than averaged away, mishpat is the layer where binding governance acts get notarized, and elohim-as-counsel is the standing that lets a single voice survive when the room is structurally tilted against it. Each of these touches the same hard problem: how do you build infrastructure that approximates Habermas's ideal-speech conditions — equality of voice, freedom from coercion, openness to the better argument — at the scale and asynchrony of a distributed protocol, without importing his idealizations about culturally homogeneous publics or about consensus as the goal?

The recent surge of AI-mediated deliberation tools (DeepMind's Habermas Machine, Polis's bridging-statement detection, ZKorum's DDS standard) makes this an urgent research area. The protocol's instinct is to treat AI-generated consensus statements as *attested computations* — auditable inputs to qahal, never binding outputs — and to preserve dissent as a first-class signal rather than a failure mode.

**Key references:**

- DeepMind, "AI can help humans find common ground in democratic deliberation", *Science*, October 2024 — The Habermas Machine. A two-LLM pipeline (generative model + personalized reward model) that drafts consensus statements and ranks them by predicted endorsement; outperformed human mediators on clarity, fairness-to-minorities, and informativeness in a 5,734-participant UK study. The system is impressive on its own terms and structurally misaligned with Habermas's own framework — it optimizes for *predicted endorsement* where Habermas asked for *defensibility under ideal-speech conditions*. Surfaced via the DDS-WG (ZKorum) author's stated admiration; the protocol's interest is in auditing rather than adopting this pattern. [Survey notes →](epr:habermas-machine-2024)
- Habermas, *The Theory of Communicative Action* (1981), *Discourse Ethics* (1990s), *Structural Transformation of the Public Sphere* (1962) — The intellectual scaffolding for any serious work on legitimate collective deliberation. The communicative-vs-strategic-rationality distinction maps directly onto the shefa-vs-qahal boundary; the ideal speech situation supplies a regulative ideal for measuring how well any deliberation infrastructure does its job; discourse ethics gives the universalizability-not-majoritarianism wedge that the protocol's constitutional floors rely on. Critiques from Fraser, Young, Mouffe, and Rancière name the places (cultural homogeneity, power asymmetry, idealization of consensus) where the protocol must revise rather than import the framework. [Survey notes →](epr:habermas-legacy)
- [Noosphere PoC](https://github.com/noospher1-lab/noosphere-poc) (2026) — A one-author typed argument graph that scores each *text* with a language model on five named criteria and refuses to let the score become anyone's standing. Read here for the split its module layout already makes: pure functions (dialectical strength by DF-QuAD, unanswered objections, anonymised agreement groups, Walton's critical questions, replay from an event log) that any peer can recompute, and written prompts whose roles are walled from each other (the interlocutor who prepares a voter never sees the judge's rubric). The first set is candidate floor under the agents that read a layered constitution; the second is a composition axis our constitution text lacks. Leaves: model-set vote weight, the single hash chain, stake. [Research pass →](epr:noosphere-poc-reasoning-floor-research-2026-10-12) · [Letter to the author (draft) →](epr:letter-to-noosphere-reasoning-floor-2026-10-12) · manifest clone: `noosphere-poc` · minted into [measure-family-borrows-backlog](epr:measure-family-borrows-backlog) rows 36–38.

---

## The Discovery Problem — search, indexing, recommendation, and the commons aggregate

What gives Search its power? Where does that power belong when reach comes first? The answer minted on 2026-09-11 follows four instruments from incumbent search into the protocol.

- **The crawl** gets coverage without consent. Here, authors earn reach when they publish. Standing determines discoverability, however far a crawler can travel.
- **The index** recalls anything in less than a second. Here it's a rebuildable projection. Above the household it becomes a **commons pool**. Members contribute to it, draw from it and govern it. Elohim runs it as a utility. It's the hot path for the map, the directions and the street.
- **The ranker** learns from what people *do*. Here the recipe is an artifact. Every result shows its CID and displays standing as a shape. There is no standing score.
- **The behavior log** gives incumbents their moat through surveillance. Here the question is a private act. Its receipt stays home.

Incumbents rely on two aggregates they *take*. One collects pages their authors never offered to the crawler. The other records looking that people never offered to the log. Neither aggregate exists here.

The operator's felt loss of Street View points to the other half of the problem. A map of the world is an aggregate too, and a good one is what the commons is for. Four conditions keep a global aggregate legitimate. People contribute each unit under declared reach. Each unit carries provenance. Tending counts as care. The aggregate stays blind to who explores it. Under those conditions, crawling becomes tending.

At any scale we can assume anything public is commons because it is stewarded. The legacy web is free to crawl and rank the public face. That's the regenerative offering. The network holds the fruits in trust and settles with fair third parties across a bridge. Those fruits are the value leg of the EPR triad.

Read the [search epic](../docs/content/elohim-protocol/search/epic.md) *first*. We wrote the vision before the research so that the incumbents wouldn't set the limits of what we could imagine. Every previous attempt at decentralized search recentralized at the same point. That includes YaCy, SSB's local indexes, Nostr relays, Mastodon's opt-in search and Bluesky feed generators. Central indexing is cheap and the crawler asks nothing of authors.

We're betting that making consent to be found *the act of publication itself* breaks that pattern. The bet is unproven above the local rung. MemPalace gives us a real *unpooled* index to test the pools' discipline against. It's a declared provider with `ranking_known: false`.

[Research companion →](epr:search-discovery-incumbent-power-and-p2p-inversion-2026-09-11) explains how web search, PageRank, recommenders and the semantic web actually work. This sourced primer covers the 2024 US v. Google ruling and four commons precedents (OpenStreetMap, Panoramax, Wikidata and Common Crawl).

It compares search point by point with the ontology decision and revives six nuances from it. The decision rules out an ontology language, draws the boundary without making the decision and treats explanation as a metered API. The thirteen-row red team gives a test for each mitigation. Each question left open for co-authors comes with a recommended answer.

[Commons data pools →](epr:commons-data-pools-hot-path-and-external-tooling-2026-09-11) starts with what the tree already has. Compute grants are notarized as `delegates-compute`. The constitutional-donut device share, the Patron-CDN and per-agent tool allowlists are already there too. This second pass puts fourteen builds in dependency order and walks MemPalace through the six-part admission contract for external tooling. It explains how AI commons pools run on committed device compute and identifies eleven emergent risks.

Three horizon ledgers grade adjacent work. Panoramax and PMTiles offer patterns we can take almost verbatim. Wikimedia Enterprise's revenue cap sets a precedent for settlement without scraping. Every token-incentivized commons project surveyed failed. The ones that put governance first endured.

The data-broker pass reads the elohim's internal role through the EU Data Governance Act's *data intermediation service*. Outwardly the model is India's *Account Aggregator*. The only query allowed brings compute to the data and checks for safe outputs. Each holon keeps its own consent artifacts because the CJEU ruled that the consent string itself is personal data. The fruits stay in the commons. People receive no individual data dividend. Every cash-for-your-data model failed.

The governed-discovery spec (`genesis/docs/superpowers/specs/2026-09-11-governed-discovery-journey-lens-graduation-design.md`) carries the design for rings, lenses, providers, the honesty floor and graduation from local recall to native search.

[From one machine to the council →](epr:local-first-to-council-memory-search-seams-2026-09-12) connects the work on native memory to the pools. Follow the same seven stages of recall on one machine, in a household, across a collective and in a council pool. At each scale the study shows which components handle storage and discovery, where reach is checked and who stewards the bounds of the index.

**Is an EPR-native memory layer worth building beside MemPalace?** Yes. An index *is* a middot measure. The native layer puts providers behind the declared trait and binds the lens at retrieval. There's no need to build another palace. MemPalace stays as a watched visitor and a second opinion.

**What can we learn from SuperLocalMemory 4.0?** It's AGPL Python, so we borrow patterns and leave the code. Its canonical store combines SQLite, FTS5 and sqlite-vec. It enforces scopes at write admission and as query predicates. The reading covers bi-temporal `as_of`, per-owner completion proofs and two mechanical invariants. All ten of the project's own negative results concern the layer that learns from behavior, which we already refuse.

**Where does reach go unchecked?** The seam-2 finding is replication. We enforce reach at authoring and serving only. The field offers Meadowcap sub-range capabilities, Keyhive/Beelay blind relays and p2panda group keys. The paper applies those patterns under the DHT's own unused private entries and capability grants.

The proposed pool index is a measure under council stewardship, sharded along DHT arcs under compute grants. The paper puts fourteen builds in order. The smallest adds a viewer parameter to reach evaluation. Two horizon ledgers follow verbatim.

### The Dreaming Problem — a learned memory and a scheduled consolidator

Two developments in November 2026 bear on how we keep agent memory. Memorilla (Stanford SNAP) replaces retrieved text with sixteen learned vectors. Dreaming is Anthropic's name for a scheduled pass in which Claude rewrites its own memory files from past sessions.

The note reads both in light of the manifesto's living memory and the attunement limit. It takes up three questions.

- Why is our memory ceremony hard to prioritise? We run consolidation as cleanup, so it produces nothing a person can see.
- Which channel should carry memory between workspaces? The bytes may travel. The join that ties them to a person needs care.
- Where does a person's own memory end and crafted, shared context begin?

The note answers all three and takes six things, among them a thin `/dream` that only proposes (T1) and usefulness parity as a stated aim (T6).

[Memorilla and Claude's dreaming →](epr:memorilla-claude-dreaming-cross-pollination-2026-11-18)

## The Commons Problem — Ostrom's design principles, read at the source

Two surveys above cited Ostrom's eight design principles from secondary summaries and marked the debt (⚠ "a primary-source pass is owed before the checklist is canon"). The 2026-10-10 pass returns to the last wording Ostrom adopted, in her Nobel lecture. She used Cox, Arnold & Villamayor-Tomás's 2010 split into eleven principles.

The eleven cover user boundaries, resource boundaries, congruence, proportionality, collective choice, monitoring users, monitoring the resource, graduated sanctions, conflict resolution, recognition and nesting.

**What does the evidence support?** Across reviews of 91 and 112 studies, "every one had at least twice as many supportive cases as unsupportive". Congruence was the linchpin. The set is *configural*. The absence of proportionality, resource monitoring or graduated sanctions predicts failure.

**Which criticisms did Ostrom accept?** The principles were incomplete. They left out "the real 'glue'... trust, legitimacy, and transparency". She cautioned against reading them as a blueprint because "each design principle stipulates a range of conditions... rather than a particular rule". She even suggested "perhaps I should have used the term 'best practices'".

**What changes in a digital commons?** Wikipedia, open data and blockchain all show the same pattern. Capacity and maintenance labor are what one member can use up at another's expense. An outsider who reads is no free rider. Growing commons *formalize* to decentralize.

Hess & Ostrom's knowledge-commons framework sets the eight aside entirely. A pool here needs what that framework adds alongside them. It distinguishes facility, artifact and idea, then names seven rights — access, contribution, extraction, removal, management, exclusion and alienation.

**Which principles can a pool use today?** The review found five of eleven in the tree. They are user boundaries, congruence grammar, user monitoring, external recognition and nesting. The four gaps below are the ones the field associates with failure.

- **Nothing relates a member's draw to what they provided.** The draw check never reads contribution. Only the fetcher records carrying.
- **Members cannot change their pool's rules.** `Collective` has no charter-update path.
- **No measure of a pool's condition exists.**
- **Nobody has authored a consequence ladder** anywhere.

The adversarial pass turns on our own canon. The words "owned by no one" are Hardin's. Ostrom's commons are *held by their members, alienable by no one*. The substrate supplies every microsituational condition Ostrom names except "communication with the full set of participants," so **a pool is sized to the communication condition or it nests**.

The result is an eleven-question checklist, planted as the consultable skill `elohim-commons-design`. It asks what functions a pool needs and what it declares. It leaves the mechanisms open.

**What work can an elohim carry?** A second pass (2026-10-11, §6) considers where the elohim sits in the architecture. Ostrom's commons stayed small because members paid for every principle in attention. Here an elohim at each member's endpoint can carry most of that work.

For each principle, the skill distinguishes what the elohim absorbs from what must reach the person. The elohim handles sensing, reading, carrying, drafting and the first-rung notice before the act. The person must see the vote, admission, any rung past notice, settlement and recognition. There is no pool-elohim. The design assumes a fourth condition, plurality of judgment. Authority rests in the network's diversity.

[Primary-source pass →](epr:ostrom-design-principles-commons-governance-2026-10-10) · skill: `.claude/skills/elohim-commons-design/` · minted into [commons-holonic-stewardship-backlog](epr:commons-holonic-stewardship-backlog) rows 34–38 and [measure-family-borrows-backlog](epr:measure-family-borrows-backlog) row 34 · design home: [commons pool as collective party](epr:commons-pool-as-collective-party-design).

## The Harness Problem — shared context between agents

How do many agents, across many sessions, hold one coherent picture of the work? Every serious team publishing on long-horizon agent runs (OpenAI Codex, Anthropic Research and Engineering, Arize) has converged on the same move: stop treating the conversation transcript as the agent's state, and make the context window a **projection of durable state** that outranks it. The sharpest form is Anthropic's session log living *outside* the harness, which makes compaction and handoff the same operation — two slices of one append-only log that survives both. The field's open problem is what we already hold: a workflow representation that is not bound to a vendor's ticket board. Ours is REA valueflows over EPRs — recipes as ProcessSpecifications, `commitment:claim:` state, admission-controlled by `habits.yaml`'s WIP fence. Our gap is the reciprocal one: nothing re-projects that state into the window mid-run. The survey's Codex pass also measured a live local defect: the generated root `AGENTS.md` (42,327 B) exceeds Codex's 32 KiB combined instruction budget and truncates at line 308 — the Critical Gotchas, CI/CD, and Code Style sections never reach a Codex run.

This is also where the Beer reading needs amending. `.epr-meta`'s cascading compose-gates are **stigmergic System 2** — place-bound rules that fire at the moment of action, coordinating autonomous agents with no coordinator and no message-passing — which partly supersedes the 2026-06-04 critique's finding that System 2 is underbuilt.

**Key references:**

- OpenAI, ["Harness engineering: leveraging Codex in an agent-first world"](https://openai.com/index/harness-engineering/), Feb 2026 — Three engineers (later seven), ~1,500 PRs, ~1M lines, five months, zero human-written code. `AGENTS.md` shrunk to a ~100-line **table of contents** pointing into `docs/{design-docs,product-specs,exec-plans,references}/`, because "a bloated instruction file crowded out the actual task"; architecture enforced by linters and structural tests rather than prose; scheduled doc-gardening agents open cleanup PRs against stale docs and update per-domain/per-layer quality grades. (Read directly by the survey's Codex pass — all claims primary-verified, including the literal "graveyard of stale rules" phrasing.)
- Anthropic, ["Scaling managed agents"](https://www.anthropic.com/engineering/managed-agents), Apr 2026 — The highest-signal source in this area. The durable session log sits outside the harness (`getSession`/`emitEvent`/`wake`/`getEvents`), so nothing in the harness needs to survive a crash, and compaction is a projection-time transform that never touches the log.
- Arize, ["How to build planning into your agent"](https://arize.com/blog/how-to-build-planning-into-your-agent/) — The **PlanMessage**: the plan is lifted out of conversation history entirely and rebuilt from state on every loop iteration, pinned immediately after the system prompt. Plus a `finish` tool that refuses to terminate while tasks remain pending.
- Anthropic, ["Long-running Claude for scientific computing"](https://www.anthropic.com/research/long-running-Claude) — The progress file (`CHANGELOG.md`) as portable long-term memory, recording **failed approaches and why they failed** so successive sessions don't re-walk dead ends. Real artifacts: [`smsharma/clax`](https://github.com/smsharma/clax).
- Anthropic, ["Effective harnesses"](https://www.anthropic.com/engineering/effective-harnesses-for-long-running-agents) (Nov 2025) and ["Harness design for long-running application development"](https://www.anthropic.com/engineering/harness-design-long-running-apps) (Mar 2026) — Read as a pair: four months apart, the sprint construct *and* the context resets were deleted on a model-tier upgrade, planner and evaluator kept. Harness scaffolding depreciates; stress-test it for load-bearingness rather than accumulating it.
- Claude, ["When to use multi-agent systems (and when not to)"](https://claude.com/blog/building-multi-agent-systems-when-and-how-to-use-them) — Multi-agent is a **read-heavy** technique. Splitting write work by role on a shared surface is named an anti-pattern: "each handoff loses context," and teams observed agents spending more tokens coordinating than working.
- [`openai/symphony`](https://github.com/openai/symphony) — Ticket as the sole control plane: `WORKFLOW.md` rendered per issue, a claim-state machine, per-issue workspaces, and `Human Review` as a first-class terminal state. The container-bound version of what our commitment graph already represents.

[Survey notes →](epr:context-engineering-primary-sources-cross-pollination-2026-08-13)

### The Rehearsal Problem — what a pilot is handed, and who chooses the failure

The harness sources above are all from 2025 and 2026. This one is from 1971. *What Made Apollo a Success?* (NASA SP-287) is eight articles by the managers of the Manned Spacecraft Center on how they organised the spacecraft, the missions and the crews for the first lunar landings: an organisation with capable people in abundance, writing down what the abundance was spent on. It was not spent on the flying. It went to shared understanding across interfaces, to preparation that mostly never caught anything, to closing small anomalies, and to refusing modes. The survey reads it for three questions.

**What an invoked agent needs.** A great deal was written by the people who would sit the consoles, and very little of it reached the cockpit. What arrived was selected by where the mission stood: one page per system, checklists, numeric limits, and rules in a format unchanged for a decade (condition, ruling, notes with reasons). Diagnosis and repair stayed on the ground. Read with the steward's direction that agents are pilots who "go with priorities" and that runbooks should compose "from the position in the world", this makes composition the thing to design: what is selected for a position, in what priority, what is left reachable, what is withheld. Our target is already declared and red (`agents-arrive-briefed`), and the habit's own move ledger would relocate about five-sixths of the root instruction file to where it applies. The sharpest local finding is that an arriving agent is handed the maintenance backlog with the rulebook, and that the gates record sessions declining it.

**What made the simulators work.** Seven properties, among them: the real flight program ran inside the simulator; the simulator was under the same change control as the spacecraft; a separate group chose the failures, to test the rules as much as the people. Our household mesh has the first in full and a closure-keyed check that catches a stale build, though nothing checks the mesh's shape against the fleet's. One harness runs agents under a judge of another tier, for recall only; nothing sends an agent to a place and injects a failure. Nobody but the lane under test chooses a fault, the mesh and its fault harnesses are run by hand, and the saga headline reads green from flow state without naming its report, which is 39 days old. The cheapest rung we lack is Apollo's own arrangement turned around: the real regulator against a modelled world.

**How a proving sequence is written.** Apollo's landing was a proof, with adoption coming later and by other means, so it does not argue with the canon's refusal of a flag day. Its method applies to the crossings the canon and the backlog already name that a simulator cannot fully stand in for. We hold at least eight separate sequences and no single buildup page, and five of the nine epics have no written path from a current station; the observability epic's exit rung is the model for the rest.

Nine practices we reached independently are confirmed from this second lineage (a gate pays once per closure, `retire-when:`, `why:`, the three-wire dispatch, the scope reconciler as a partial Apollo 8). Four things are declined: a *central* control room (the room itself is kept: on the steward's correction, any EPR should be able to compose one on the spot for the agent or human who sits there), "any change is undesirable", a terminal human authority, and tier upon tier of contingency procedure, which is Tindall's own warning and applies to what one seat must hold. On the steward's direction it is not a bound on how many seats coordinate: coordination at machine speed, embedded in the system, is what the protocol buys, and a council should be composed by where its voices come from.

[Apollo SP-287 and the pilot's brief →](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) · [Full text →](nasa-sp287-what-made-apollo-a-success-1971.txt). Companion to the [viable-system reading](epr:elohim-as-viable-system-2026-06-04), whose map of the architecture it extends with a map of an operating organisation.

### The Ledger Problem — where a unit of work lives, and what keeps a session's work attached to it

The harness sources say the context window should be a projection of durable state. This reading asks the next question down: where does one unit of work live, so that what a session did stays attached to the plan it served? The occasion was a measured drift (2026-12-08): two plans whose ticked boxes had no ledger records behind them, filed for the second time. **[Beads](https://github.com/gastownhall/beads)** (`bd`, Steve Yegge) is the closest public system to our backlog and valueflow as a structure an agent reads, and the context-engineering survey had listed it without reading it.

Read in source at `c9d5848a`, beads' answer is structural and small. A work item is created once and gets a name no later write changes; every state change is a write to that one record; taking work is one atomic command and finishing it is one more. It keeps no plan document in step with the tracker, because it has no plan document. What it does about drift beyond that is weak: text injected at session start, and detectors that run when asked (the orphan check in its default health command returns OK without checking). It has no review distinct from the implementer, an actor is an unverified string, and nothing is signed.

Read against our own ledger the same day, the drift is one inversion: the plan file is the source and the ledger is its projection, where epr-rea and eprfs both say the reverse. A station's address includes three things a write touches (the document's bytes, its own ticked state, and its position in the file), the author's own stable name for it is ignored, station records do not cross between the steward's devices, and the cheapest mark of progress (a tick) produces a commitment that can never be accepted. About 27 stations were ticked for each one claimed through a verb. The house already holds the right pattern twice, in the landing intent and the habit atom. On the steward's question of whether `.epr-meta` has been converging on beads: the convergence is real and is with the flow ledger, berth and the habit register together; `.epr-meta` is the part beads has no counterpart to.

The initial reading proposed eight changes. None had a ruling at that point.

1. Identify a station by its declared name in a named container.
2. Remove state from the intent and render the tick from state.
3. Make the first rung one verb attributed to the session. A typed tick becomes that verb.
4. Keep one flow store per repository through git's common directory.
5. Carry station records across the steward channel.
6. Project each document at the time of the write.
7. Name the session's open stations on arrival and at close.
8. Mark a record made after the fact as such.

The reading declines seven things, including mutable rows settled by timestamp, a typed-string actor, closure on the implementer's word and adopting `bd` itself.

The same note adds two readings from that day. From an invoked agent's seat, beads answers "what am I for" from the agent's own claim. Notes on the work item hold the state of work in flight. It leaves out why and who decides, the parts we hold. Yet the one session sampled on our side had no claim and no recorded purpose. Its per-prompt intent line named a different task.

The second reading brings together the local-first, design-gate and gradient lenses with the viable system model. A plan is a working version. A station is a published thing keyed to its habit atom. A commitment cites its station by name and fingerprint, just as a cite does. The two readings add three more takes, eleven in all.

Minted 2026-12-08: the steward ruled that the `.epr-meta` scope is the seat of a station. Seven takes became one slice in the drift entry (`plan-ledger-drift-station-records-orphan-on-every-edit`), four became rows 18 to 20 of `agentic-harness-borrows-backlog`, and rows 21 and 22 hold what the slice leaves.

[Beads and the flow ledger →](epr:beads-agent-issue-graph-cross-pollination-2026-12-08) · expands row 159 of the [context-engineering survey](epr:context-engineering-primary-sources-cross-pollination-2026-08-13) · manifest clone: `beads`.

## What more than one pass reached

Eight lessons were each reached by two or more of the passes above, working from different sources. Independent agreement is the best evidence of value this index holds, so they are gathered once here. The plan that first exercises four of them is `genesis/docs/superpowers/plans/2026-11-26-research-disciplines-exercised.md`. Each cell was checked against its source on 2026-11-26 by a reader other than its compiler; where a pass supports a lesson only in one clause, the clause is named.

| # | Lesson | Passes that reached it |
|---|---|---|
| 1 | Evidence carries its age and source | [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) T6 · [Unified Attestation](epr:unified-attestation-remote-attestation-cross-pollination-2026-11-18) study item 5 (request-bound freshness) · [Radicle](epr:radicle-heartwood-cross-pollination-2026-11-05) T1, in its clause that custody is counted from authenticated, unexpired evidence · `measure-family-borrows-backlog` row 16 |
| 2 | A seat that did not do the work judges, and chooses the failure | [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) T5, T7 · [Noosphere](epr:noosphere-poc-reasoning-floor-research-2026-10-12), `measure-family-borrows-backlog` row 37 · [Memorilla](epr:memorilla-claude-dreaming-cross-pollination-2026-11-18) T1 |
| 3 | The brief is selected from position, not accumulated | [Context engineering](epr:context-engineering-primary-sources-cross-pollination-2026-08-13) TAKE-1 · [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) T1, T2 |
| 4 | Nothing is dropped silently | [Nostr Compass](epr:nostr-compass-ecosystem-cross-pollination-2026-10-29) T1 · [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) T4 · [Freenet](epr:freenet-peer-confrontation-2026-07-27) and [WeAll](epr:weall-protocol-peer-review-2026-10-10), `arch-workspace-discipline-backlog` row 44 · [Radicle](epr:radicle-heartwood-cross-pollination-2026-11-05) L4 · [ngit](epr:ngit-nostr-git-forge-cross-pollination-2026-10-29) T10 |
| 5 | Absence is shown as unmeasured, not as zero | [Nostr Compass](epr:nostr-compass-ecosystem-cross-pollination-2026-10-29) N6 · [Playnet](epr:playnet-free-association-cross-pollination-2026-08-05), `design-legibility-borrows-backlog` row 3 · `measure-family-borrows-backlog` row 16 |
| 6 | Evidence is not authority | [Unified Attestation](epr:unified-attestation-remote-attestation-cross-pollination-2026-11-18) takes 1, 2 · [ngit](epr:ngit-nostr-git-forge-cross-pollination-2026-10-29) T2 (a listing grants nothing until the listed person acts) · [Noosphere](epr:noosphere-poc-reasoning-floor-research-2026-10-12), `measure-family-borrows-backlog` row 36 |
| 7 | A fixture result is not reported as a real one | [Prometheus](epr:permaculture-dao-prometheus-cross-pollination-2026-10-08) lift 1, `measure-family-borrows-backlog` row 28 · `arch-authority-in-integrity-backlog` row 15 · [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) C6 |
| 8 | Scaffolding carries its exit | [Context engineering](epr:context-engineering-primary-sources-cross-pollination-2026-08-13) WATCH-8 · [Apollo SP-287](epr:apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26) C2 · [Playnet](epr:playnet-free-association-cross-pollination-2026-08-05), `design-legibility-borrows-backlog` row 7 |
