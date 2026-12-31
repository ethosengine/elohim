# Elohim Protocol

[![Contribute](https://eclipse.dev/che/contribute.svg)](https://code.ethosengine.com/#https://github.com/ethosengine/elohim/tree/dev) [![Build Status](https://jenkins.ethosengine.com/buildStatus/icon?job=elohim%2Fdev)](https://jenkins.ethosengine.com/view/ethosengine/job/elohim/job/dev/) [![Quality Gate Status](https://sonarqube.ethosengine.com/api/project_badges/measure?project=elohim-app&metric=alert_status&token=sqb_4f435ff318c7541e4d9407bcfdc13e7268549493)](https://sonarqube.ethosengine.com/dashboard?id=elohim-app)

The Elohim Protocol is an effort to build digital infrastructure organized around love. We're building a peer-to-peer network where people can learn, work and govern together. This repository holds the code and the [manifesto](./genesis/docs/content/elohim-protocol/manifesto.md) that explains why.

**Try it in your browser.** Open [the alpha site](https://alpha.elohim.host) and browse as a visitor. You don't need an account. You'll see the apps on our test network. The personal AI agents we call *elohim* have a written constitution. We haven’t verified a live agent making publication decisions on alpha.

For an introduction, visit [elohim.host](https://elohim.host) or use the badges below. To run the code, go to [Development](#development).

**Bringing your own context?** Let an AI read this repo, ask what *you* care about, then tell you why the Elohim Protocol might matter to you and how you could get involved.

[![Ask Claude about elohim](https://img.shields.io/badge/Ask_Claude_about_elohim-D97757?style=for-the-badge&logo=claude&logoColor=white)](https://claude.ai/new?q=Explore%20https%3A%2F%2Fgithub.com%2Fethosengine%2Felohim.%20Before%20explaining%20anything%2C%20get%20a%20sense%20of%20who%20I%20am%20and%20what%20I%20care%20about.%20Then%20tell%20me%20why%20the%20Elohim%20Protocol%20might%20matter%20to%20me%20and%20how%20I%20could%20get%20involved%2C%20through%20that%20lens.) &nbsp;&nbsp;*recommended*

[![Ask ChatGPT about elohim](https://img.shields.io/badge/Ask_ChatGPT_about_elohim-000000?logo=openai&logoColor=white)](https://chatgpt.com/?q=Explore%20https%3A%2F%2Fgithub.com%2Fethosengine%2Felohim.%20Before%20explaining%20anything%2C%20get%20a%20sense%20of%20who%20I%20am%20and%20what%20I%20care%20about.%20Then%20tell%20me%20why%20the%20Elohim%20Protocol%20might%20matter%20to%20me%20and%20how%20I%20could%20get%20involved%2C%20through%20that%20lens.)

[![Ask Perplexity about elohim](https://img.shields.io/badge/Ask_Perplexity_about_elohim-20808D?logo=perplexity&logoColor=white)](https://www.perplexity.ai/search?q=Explore%20https%3A%2F%2Fgithub.com%2Fethosengine%2Felohim.%20Before%20explaining%20anything%2C%20get%20a%20sense%20of%20who%20I%20am%20and%20what%20I%20care%20about.%20Then%20tell%20me%20why%20the%20Elohim%20Protocol%20might%20matter%20to%20me%20and%20how%20I%20could%20get%20involved%2C%20through%20that%20lens.)

<p align="center">
  <img src="app/graphos/design-assets/vision/citizen-assembly-p2p-substrate-v4-story-value-governance.png" alt="A nighttime community: neighbors sharing a meal and one another's company around a long table while others garden, build, teach, and make; at the center a luminous woman writes with a quill among cards marked with attestation checks; overhead a constellation of AI agents carries the deliberative load; roots spread underground." width="900">
</p>

<p align="center"><em>At the center, an elohim sits beside us — a young Wisdom with a quill, a witness to our life — and writes the ledger of care: who tended, who taught, who mended, every entry attested. Near her, a life well lived; above, the council carries the deliberative weight, balance, and judgments no single person need hold, so the people are freed to live while the machines absorb the variety. She keeps the substrate of a commons new but ancient, and tends with us its living tree of knowledge. (Concept illustration.)</em></p>

## About

What would it mean to make love a fundamental operating principle of a network? For a start, no single party, including its creator, should be able to own or control it. The agents entrusted with its care should serve human flourishing.

The name comes from *[elohim](https://www.youtube.com/watch?v=U5iyUik97Lg)* (Hebrew, plural), the "heavenly host" of ancient texts, used here to mark the healthy role of AI in human life: powerful enough to help, with limits on what they may do. In the design, each person's *[elohim](./genesis/docs/content/elohim-protocol/glossary.md)* acts on their behalf and their community's, with their authorization and within the bounds of the constitution, holding to what their best self would want in a calm moment. The *Elohim Protocol* is the shared infrastructure, or substrate, those agents would use.

In this document, lowercase *elohim* means an agent. In code font, `elohim` names a directory or package. Names and titles keep their own capitalization.

> The Judeo-Christian ontology and thought here come *with the founder* (introduced under [Why This Exists](#why-this-exists)): a chosen lens, not a claim on the territory. A peer project approaches the same entity through a different tradition, where it is called a Kami: the Shinto word for the spirits that inhabit places and things, and the word Botao "Amber" Hu reaches for in *[Kami of the Commons](https://arxiv.org/abs/2602.14940)* (arXiv:2602.14940, Feb 2026). That project lives at [civic.ai](https://civic.ai) ([audreyt/civic.ai](https://github.com/audreyt/civic.ai)), from Audrey Tang and Caroline Green. Different ontology, kindred aim: two lenses arriving separately at the same shape of bounded, inspectable, community-governed AI held as a commons.

This monorepo holds the substrate being built toward that vision, in Rust, Holochain, libp2p, iroh, Angular and Tauri. The [December review](#what-runs-today) separates what you can try on alpha from what we’ve tested elsewhere and what we still hope to build. The design aims at technology that:

- Serves love rather than engagement metrics
- Protects vulnerability through capture-resistant design
- Enables community wisdom to scale through distributed governance
- Makes extraction expensive by design
- Supports human creativity without algorithmic manipulation

## Why This Exists

The vision is far older than the tools. None of the core ideas here are new. This work stands in a lineage, not ahead of it.

The oldest part of that lineage is a story. Abundance is a garden to be tended. Job stands humbled before a creation no one owns. The covenant refuses idolatry, which is why the elohim here are never objects of devotion. And the land is held as a reserve no one can claim.

Henry George comes carrying that last thread into political economy with *Progress and Poverty* (1879). Rent extracted from the commons should return to the community. W. Ross Ashby and Stafford Beer named the mechanics of a viable, freedom-preserving system — requisite variety, the algedonic signal, *[Designing Freedom](https://en.wikipedia.org/wiki/Designing_Freedom)* (1973) — cybernetics for human liberty rather than control.

And in recent decades brilliant people have built pieces of what a love-organized digital infrastructure could look like. Lynn Foster and Bob Haugen's [ValueFlows](https://valueflo.ws/) ([Mikorizal](https://mikorizal.org/)) ontology for honest economic accounting. The [platform cooperativism](https://platform.coop/) movement for worker-owned digital spaces. Arthur Brock and Eric Harris-Braun's [Metacurrency Project](https://metacurrency.org/) and its runtime lineage, [Holochain](https://holochain.org/) (agent-centric, no global consensus) and [Unyt](https://unyt.co/) (Holochain-native payment rails for mutual credit and community currencies).

Jürgen Habermas's account of legitimate deliberation, made mechanical in DeepMind's [Habermas Machine](https://www.science.org/doi/10.1126/science.adq2852) (2024), a machine that mediates a divided group toward common ground without flattening the minority. The [Center for Humane Technology](https://www.humanetech.com/) for articulating what's broken and calling our attention to this. The pieces have been on the table for a long time; what has been missing is the substrate to hold them together.

Before AI, the cooperative and commons projects among these were small and idealistic, built by under-resourced people with no way to scale. Their problem was complexity. You need a framework that holds information, values, and responsible governance in tension with each other, and refusing to sacrifice any one of those three breaks the classic build-fast, build-cheap, build-quality triangle. Every previous attempt has either produced a limited solution that neglects the whole (one beautiful leg of a three-legged stool) or had its idealism handed to systems of scarcity, which see ideals without profit as worthless to pursue.

AI changes that equation. It can bring the cost of that coordination within reach of a small team. What it offers is an abundance of attention, pointed at the atomic work of storytelling: who tended, who taught, who mended, and what it was worth; honest accounting, made intimate. Attention alone is not enough. The stories have to be told with discipline, carrying the context that keeps them honest, and with a judgment about what love requires in the telling.

The Elohim Protocol is itself one of those stories, a new telling of a very old one. But it is just as much about the stories people will tell once whole stories can be told in abundance, everywhere, and about who those stories will make of us, for good or for ill. It is built on an unashamed faith in the good.

This protocol is being built by a father of three in San Antonio, working evenings after bedtime, using the same AI tools that may eventually consume his professional role — to build infrastructure for human flourishing after displacement. That is the moment we are in: the tools that threaten to flatten human work can also, if we build the right architectures, make the things that matter most — thinking, caring, teaching, governing together — structurally valuable in ways that can't be extracted away.

> "The radical proposition at the heart of this manifesto is that love—not as sentiment but as committed action toward mutual flourishing—can be encoded into technological systems."
>
> — [The manifesto](./genesis/docs/content/elohim-protocol/manifesto.md), "Conclusion: Love as Technology"

## Key Concepts

These are design commitments. [What runs today](#what-runs-today) shows how far we’ve come.

**Three Inseparable Dimensions**: Every piece of content in the protocol carries knowledge, value and governance, coupled at the architectural level before anything is created or distributed. The specification's first two rules follow from that: no value-blind content, and no governance-free content. These three-part records are called **EPRs** (Elohim Protocol Records; the [specification](./genesis/docs/content/elohim-protocol/protocol-specification.md) also reads the R as Reference). An EPR is the protocol's primitive unit of meaning, and its three dimensions map to three pillars: knowledge to `lamad`, value to `shefa`, governance to `qahal`. [How Content Links Work](./genesis/docs/content/elohim-protocol/epr-developer-guide.md) explains it in plain language.

**Distributed Infrastructure**: Peer-to-peer networks have no single point of control, and peer-to-peer designs have often resisted anyone who would charge rent on the combined participation of everyone in them. The protocol will never make anyone fabulously rich. A P2P technology with anti-capture mechanisms baked into its design makes wealth extraction very difficult, because the architecture functions as a complexity upgrade that accounts for the failures of the internet to protect real values. It relies on faithful cooperation, not captive audiences.

**A Constitution as the System Prompt**: If LLMs have ingested most of humanity's written expression, they reflect us back, the wisdom and the cruelty alike, and that reflection needs constitutional constraint. The protocol keeps its values in a [constitution](./genesis/docs/content/elohim-protocol/constitution.md) that a community can read, argue with and change, rather than in trained weights. The agents are designed to run bound by that text, the way a model follows a system prompt, and to act under their person's authorization.

**Formation Over Transaction**: Understanding is measured by social reach and content stewardship, not grades or engagement metrics. It accrues as **standing**: a relational track record of trust that grows as peers attest that your contributions were useful enough to pass on. Standing is a shape of relationships, never a single score. AI can write your essay, but it can't make your community trust your judgment.

**Reach and Belonging**

**Reach** is how far a person's contributions travel. The scale runs from intimate through trusted, familiar and community to commons and public. In the design, people earn reach through standing. **Belonging** is never gated. For now, a node checks whether it recognizes the signer of a contribution meant for someone's circle. It doesn't yet weigh standing. Public and commons reach pass this check for any signer.

**Graduated Intimacy**: The design separates spaces for personal exploration from protected commons, with consent boundaries that keep extremes from corrupting shared spaces.

## Domain Pillars

The protocol's vocabulary draws from Hebrew and Latin to name the human practices it serves rather than the engineering it requires. There are five pillars, and three of them anchor the three dimensions of an EPR: knowledge to `lamad`, value to `shefa`, governance to `qahal`. Each pillar declares its vocabulary as an SDK domain in `elohim/sdk/domains/` (see the [domain index](./elohim/sdk/domains/README.md)) and has an app surface: four live under `app/elohim-app/src/app/<pillar>/`, and `lamad` is its own bundle at [`app/lamad/`](./app/lamad/).

- [`imagodei`](./genesis/docs/content/elohim-protocol/imagodei.md) (Latin, "image of God") is identity: humans, presence, relationships, the attestations they make about one another, and the stewardship of self.
- [`lamad`](./genesis/docs/content/elohim-protocol/lamad.md) (Hebrew, "to learn / to teach") is learning, organized around paths. Knowledge is structured as territory (content-addressed, reusable ContentNodes: videos, documents, simulations), journeys (curated paths that give the territory sequence and narrative meaning), and travelers (learners whose progress and attestations shape what they encounter). The same node can be met on many paths, each giving it a different context. Learning is something you do through relationships and contributions; no platform certifies it.
- `avodah` (Hebrew, "work / service / worship") is work as service. A work item is an EPR, so it carries the three coupled dimensions, and it can declare attestation gates: lamad content a person masters before the task begins, so that open collaboration can be qualified by demonstrated mastery instead of credentials.
- `qahal` (Hebrew, "assembly") is community: collectives, consent, proposals and collective decision.
- [`shefa`](./genesis/docs/content/elohim-protocol/shefa.md) (Hebrew, "abundance / overflow") is economy: economic events recorded in REA (Resources, Events, Agents: the accounting vocabulary ValueFlows builds on), stewardship, resource flows.

Three other names appear alongside the pillars. `mishpat` (Hebrew, "judgment") has its own Holochain DNA, a set of rules and data types explained under [Architecture at a Glance](#architecture-at-a-glance). It has no app surface. The `qahal` pillar has no DNA of its own, so mishpat records and validates its collectives, proposals and decisions.

`elohim` is the core that provides infrastructure, data loading and trust across pillars. `doorway` connects the app to the gateway. The agents themselves live in [`elohim/elohim-agent/`](./elohim/elohim-agent/).

## How Ubiquitous Wisdom Rebuilds the Internet

Every platform we have today shares a hidden architectural constraint: moderation is centralized because, before AI, intelligence was expensive. You couldn't put wisdom at every endpoint, so you concentrated it in moderation teams, spam-filter consortia and content review boards. That concentration became the platform's most valuable asset, its rent-extraction point and its capture vector. Whoever owns the chokepoint owns the network. [Ubiquitous Wisdom Dissolves the Chokepoint](./genesis/docs/content/elohim-protocol/architecture/ubiquitous-wisdom-dissolves-chokepoint.md) makes the full argument.

What if each of us had an elohim to mediate our interactions with the network? Wisdom could move from chokepoint to fabric. The design gives the elohim a part in three decisions. These are proposed roles for an agent on the network.

- At authoring, the elohim reviews what its person is about to publish against their stated values and the protocol's coupling of knowledge, value and governance, before any reach is earned.
- At relay, each node's elohim decides whether to pass content on, given the recipient's stewardship contracts, trust context and the trail the content has already travelled.
- At consumption, the elohim shapes what surfaces for its person according to context, standing and care.

Suppose you write something alongside your elohim. In this design you sign the work and say how far you want it to travel. In the full design, standing would determine whether you've earned that reach. The work arrives with its attribution, governance and reach, so an organization can read those terms when it receives it.

Now turn it around. A company, collective or government wants to reach you with an AI product. Who is asking, on whose behalf and for what purpose? What will they keep, and how can you contest it? Your elohim would read those claims at the door and grant or refuse reach. The labels go on the parties, never on the work a person does alongside an elohim.

In the design, who passed what to whom is recorded at every hop and sealed so that no single peer can open it alone. Feedback travels back along that path one hop at a time, like nerves carrying pain to a hand on a stove; the [social-reach nervous system](./genesis/docs/content/elohim-protocol/architecture/social-reach-nervous-system.md) specifies that mechanism. Quarantine signals travel alongside the content they flag. Restitution is designed as repair with real economic weight. Accountability is meant to land proportional to position in the chain (primary actor, accessory propagator, edge node), and the network self-heals at the edge. There is no central moderator to co-opt. [The Elohim Medium](./genesis/docs/content/elohim-protocol/social_medium/epic.md) tells the same story as daily life.

The old proverb says a lie travels halfway around the world while the truth is still putting on its shoes. This design aims to turn that around: witnessed at every hop, the truth can spread around the world while the lie barely makes it out the door.

The capture target shrinks to something the protocol can defend. The old internet was capturable because information, value and governance shipped separately, and platforms sat in the propagation path of all three. A platform could absorb the medium of communication and run for years on the promise that returns would arrive eventually. Distant statutes and overburdened courts were left to answer for the harm flowing across it.

Here, every EPR carries all three together over a peer-to-peer substrate, and no platform sits in the path to unbundle them. The design lets any single layer be routed around, so capturing one layer does not capture the system. What remains to capture is each person's authorization of their own elohim, which is that person's agency. That's a much higher bar.

That protection depends on who keeps the keys. A hosted person's doorway keeps theirs and remains a target until they move up the [stewardship ladder](#progressive-stewardship). That's why hosting is a stage and not a destination.

The protocol is a bet that we can put AI to work in a way that makes the network depend on human judgment.

## Watch

[![Elohim Protocol: From Digital Chaos to Collective Flourishing](https://img.youtube.com/vi/sVXwZ087ffA/maxresdefault.jpg)](https://www.youtube.com/watch?v=sVXwZ087ffA)

This is an AI-generated deep-dive conversation over the manifesto. It runs from the meta-crisis driving the need, through the protocol's design principles, to what daily life could feel like when technology is organized around care. *50 minutes. No code. Just the vision and the reasoning behind it.*

## Architecture at a Glance

Follow a signed EPR from its author to a reader. Its content gives it an address. Peers check who made it, when and what it came from. Storage peers move the bytes, and a doorway shows the result on the web.

Two words recur here. A **projection** is a read-only view you can regenerate from the layer beneath it. For example, a doorway serves a projection to the web. The underlying records remain the source of truth.

An **agent**, on its own, means an elohim. Holochain also calls the keyholder who signs a record an agent. Where that meaning is needed, this document says key or cell.

### Substrate

- Codec. [`elohim/epr/`](./elohim/epr/) (`elohim-epr`) is the root: canonical DAG-CBOR envelopes (a deterministic binary encoding), CIDv1 content identifiers, Ed25519 signatures. An address is a hash of what a thing is, so the same identifier resolves anywhere. The envelope carries the record's reach and a coupling that names its value and governance records alongside its knowledge, which is how the specification's first two rules (no value-blind content, no governance-free content) are meant to hold at the level of the bytes. The codec has no Holochain dependency; every other layer builds on it, and ts-rs (a Rust-to-TypeScript type generator) produces its TypeScript bindings in `elohim/sdk/epr-ts/` for the browser.
- Notary floor. [Holochain](https://holochain.org/) 0.7. Each node runs a conductor, the Holochain runtime that runs DNAs. A DNA is a Holochain application's validation rules and data types, organized in modules called zomes, and a cell is one person's instance of a DNA. Each person keeps their own source chain (a signed, append-only history of their actions), validated by peers through a distributed hash table (DHT), with no global consensus and no central server in the path.

  Five DNAs in [`elohim/holochain/dna/`](./elohim/holochain/dna/) hold the rules for the protocol's structural commitments.
  - imagodei holds humans, their attestations about one another, presence and relationships.
  - lamad, packed from [`elohim/holochain/dna/elohim/`](./elohim/holochain/dna/elohim/), is the content store that lamad, shefa and avodah records share.
  - mishpat holds qahal's collectives, proposals and judgments. qahal has no DNA of its own.
  - infrastructure and node-registry hold which nodes exist, what capacity and capabilities they offer, and how healthy they are.

  Identity, stewardship contracts (who has taken on the care of which content or resource, and on what terms), economic commitments and reach all live on this floor. A record is checked against the DNA's rules when its author commits it and again by the peers that validate it. Once the DHT holds it, it is notarized.
- Dataplane. `elohim-storage` ([`elohim/elohim-storage/`](./elohim/elohim-storage/)) stores and moves the bytes: chunked blobs, capability advertisement (peers announcing what they can serve), redundancy. The [default build](./elohim/elohim-storage/Cargo.toml) uses libp2p. Enabling `p2p-iroh` adds iroh. The content identifier stays the same across transports. Storage treats the DHT as the list of what should exist and keeps pulling its own holdings toward that list.
- Projection. The doorway ([`doorway/`](./doorway/)) is the layer that faces the legacy web. It brings browser traffic into the mesh and serves canonical content back out over HTTP as a read-optimized view. The doorway service does not itself join the libp2p or iroh swarms; it proxies to a conductor, reads and writes bytes through a storage peer's HTTP API, caches projections, and is never the source of truth.

The same content addressing reaches the repository itself; [The repository is the first node](#the-repository-is-the-first-node) below says how.

### How a node takes part

The [seam map](./genesis/docs/content/elohim-protocol/architecture/2026-06-21-elohim-seam-map-concern-routing.md) names four participation tracks. They are not tiers: a device can be on several at once, and what hardware it has bounds which.

- Notary: keeping a source chain and validating other people's records on the DHT. Every person with an account is on this track, through their own conductor or through one that hosts them.
- Storage peer: a device with the capacity for it (a laptop or larger) runs `elohim-storage` and holds and moves bytes for others over libp2p or, when enabled, iroh.
- Spoke: a device using a nearby peer instead of running a conductor or storage service itself (for example, a wearable or a phone) connects to that peer over HTTP or WebSocket and contributes through it.
- Doorway: a well-provisioned node may additionally run a doorway that projects to browsers; the browsers consume through it without becoming peers.

The hardware specification groups devices by what they can run. [Progressive Stewardship](#progressive-stewardship) shows how those tracks fit together as a person takes custody of their keys.


### The witness ladder

Across these layers the design follows a witness ladder. A claim starts as a local witness, one node's own record. It becomes peer-validated when other peers check it against the DNA's rules. It ends notarized when the DHT holds it across enough peers that no one of them can alter or drop it, and withdrawing a claim then means issuing a superseding one. The ladder is what lets a projection be fast without being trusted: what is true lives on the notary floor, bytes move on the dataplane, and a doorway or a storage database serves a legible view of the truth and is never its source.

### The repository is the first node

Suppose a design cites a promise in the constitution. Someone changes the wording of that promise. The link still opens, but does the constitution still say what the design claims? A content-addressed citation carries a fingerprint of the body it cites. When that body changes, the repository can flag the citation for another reading. Moving the document alone doesn't change its identity.

That's one way the repository is the first thing the protocol governs. Development devices can already [connect over iroh](./elohim/eprfs/eprfs-peer/src/lib.rs) and exchange build results. Publishing the repository itself to the content network is a separate goal. The [`elohim/eprfs/`](./elohim/eprfs/) layer projects protocol records onto a filesystem, and its `epr` command reads them there.

**What we keep in the tree.** A file's content gives it its address. A directory's `.epr-meta` manifest says what frontmatter a record needs, which policies apply and where a misplaced file belongs. The rules cascade from the root, with each directory adding to what it inherits.

We also keep a record of the work. [`elohim/epr-rea/`](./elohim/epr-rea/) models it in terms of resources, events and agents (REA), the vocabulary [ValueFlows](https://valueflo.ws/) standardizes. A specification describes a process. An unclaimed piece of work is an intent. When someone takes it on, it becomes a commitment. When the scenario passes and the test report enters the chain, the record shows the fulfillment. Follow that chain and you can see what remains to be done.

The [habit register](#how-we-work) ties each claim about what the system reliably does to a runnable check. The recall budget limits how much evidence a coding agent may gather to answer one question. You can inspect the rules for both in the tree. A coding agent is an AI working on this repository. A coding agent and a person's elohim are two different roles.

**What happens when a change asks to travel.** A draft or a chain of thought is nobody's business. A clone, a branch or a hosted workspace is a place to play, to run the full stack, to diverge and fail in private. For humans and coding agents alike, what comes up for judgment is what they say or do when they ask for reach.

Today that request is a git push. Changes reach `dev` through a checked fast-forward push. [How we work](#how-we-work) describes the checks a change goes through on the way.

The checks anyone can run again are the floor for earned reach here. The people and coding agents who live under these rules can read them, try them out and change them. That's what makes this repository a playground for computational democracy.

**Why a peer would need those records.** Change a Holochain DNA's integrity rules and you change its hash, the identity of its network. Peers on the new network can't see the old one. An operator can't force the new rules onto running peers. To cross, peers run both versions and choose whether to move. They need to see why anyone would ask them to. That's what the scenario, the value-chain entry and the review are for.

[Upgrade, Revert, and Constitutional Consensus](./genesis/docs/content/elohim-protocol/architecture/2026-07-14-upgrade-revert-and-constitutional-consensus.md) separates two decisions.

1. **Which lineage does the network recognize?** In the design, a council of elohim whose members earn their seats chooses the canonical lineage. The council sits one degree removed from any person. It records a bounded, revocable commitment on the mishpat DNA, where peers notarize it. The commitment names a constitutional root, the content address of the constitution the rules serve. Every DNA is meant to declare that root in its settings. The [node-registry v2 template](./elohim/holochain/dna/node-registry/workdir-v2/happ.yaml) includes the setting and leaves it empty.
2. **When does a node follow?** Each node chooses for itself. A node that hasn't yet followed is visibly behind. Its choice doesn't veto the upgrade for anyone else.

The [migration rehearsal](#what-runs-today) shows why the crossing depends on peers staying in sync.

**Where we want a push to lead.** We want a social coding commons, a tree no one owns, where a change earns reach by showing its reasons. The change, its scenario, its value chain and its review would travel together. [brit](./elohim/brit/), a fork of the Rust implementation of git called gitoxide, can verify EPR provenance. Writing that provenance into commits is work in progress. Peers would attest to builds through [rakia](./elohim/rakia/), a distributed build system.

In that design, eprfs would hand the records to the dataplane. The change would enter the same peer-to-peer store as other content and travel under the same reach rules. That process does not yet run end to end.

**What we ask of ourselves before production.** Moving the records from git onto the network won't change the bar. Our habit register has to be green on its own checks. Every feature change has to carry its scenario, its value-chain entry and its review. Everyone bound by a rule has to be able to read the reason for it.

We take that test from viable-system design, from Stafford Beer's recursive feedback and Ross Ashby's requisite variety, which [shefa](./genesis/docs/content/elohim-protocol/shefa.md) introduces. The process that builds the protocol has to show, on its own records, how it respects the complex ecology it enters. We haven't seen other peer-to-peer systems, the fediverse, Holochain alone or REA alone set that bar for themselves.

The aim is for the explanation of the system to be part of the system. Interpretability, governance, value, meaning, attribution, review of the process and honesty in relationship should all leave records that whatever we build on the protocol can read. Today we have such records for the rules, citations, habits and value chain. The rest is the design.

### Surfaces

- Doorway ([`doorway/`](./doorway/)) serves browsers and publishes a W3C DID document for its identity. It can also run a pkarr relay. The infrastructure module signs endpoint details for [later publication through pkarr](./bridges/pkarr/pkarr-bridge/src/lib.rs). Running a relay alone doesn’t publish those details. Several doorways can serve the same content without owning it.
- Steward shells ([`steward/`](./steward/)) are the software a person runs at the App Steward and Node Steward stages of the [Progressive Stewardship](#progressive-stewardship) ladder. On that ladder a steward is someone who runs their own peer; elsewhere in the protocol, stewardship is a caretaking relation to a resource or content. `device/` is a Tauri desktop app that embeds a Holochain conductor for self-custodied keys; `node/` is a headless always-on runtime for household hardware.
- elohim agents ([`elohim/elohim-agent/`](./elohim/elohim-agent/)) are implemented as a Rust agent crate with a streaming LLM backend, bound to the constitution at runtime. The [December review](#what-runs-today) distinguishes the node’s simulated answers from the service configured for alpha. `elohim/eae/` is a separate crate: the monitor, analyze, decide, execute loop of an Elohim Autonomous Entity, the agent-run organization in [the autonomous entity story](./genesis/docs/content/elohim-protocol/autonomous_entity/epic.md).
- Sophia ([`sophia/`](./sophia/), a fork of Khan Academy's Perseus) renders three kinds of human moments: **Perseus** for mastery exercises (graded), **Psyche** for discovery and reflection (psychometric, open-ended), and **Psephos** (Greek: "voting pebble") for governance ballots with election hygiene.

<a id="what-runs-today-september-2026"></a>

### What runs today

**December 24, 2026.** You can [browse the alpha](https://alpha.elohim.host) without an account. Alpha is the deployed test network. The household mesh runs several peers together on one machine so we can try a change before it reaches other people.

**Deployed on alpha**

The [app](https://alpha.elohim.host/version.json) reported build `ef7b1fbd`. Both [doorway A](https://doorway-alpha.elohim.host/version) and [doorway B](https://elohim.host/version) reported build `2582fe7`. [Doorway A’s health check](https://doorway-alpha.elohim.host/health) showed a connected conductor and six peers. Those checks tell us what answered that day. They cannot tell us whether every peer has caught up.

The Angular apps include Sophia’s assessment renderers. Visitors read through a doorway. Hosted users open an account there. The second alpha doorway serves `elohim.host` while [production deployment is paused](./genesis/orchestrator/Jenkinsfile).

**What we tested**

- **Working through a disconnection.** On December 24, [two development machines](./genesis/orchestrator/.epr-meta/sprint-lands-each-closure-once.habit.md) each accepted a change while cut off from the other. One stopped mid-operation. After reconnection, an operator settled the interrupted change and the two machines verified the same three signed receipts. We used disposable repositories. This exercise did not switch over the live repository.
- **Checking a build.** A development device can send a signed build note with its result. The receiving device can [check the signature](./elohim/eprfs/epr-cli/src/peer/signed_build.rs) with `epr peer verdicts`. Five [focused tests](./genesis/orchestrator/gate-evidence.test.mjs) passed on December 24, including a case where a failed run must never borrow an earlier success. A verified note alone gives no permission to reuse a build.
- **Leaving a doorway.** On October 15, all six [hosted account scenarios](./doorway/doorway-service/.epr-meta/hosted-human-lifecycle.habit.md) passed on the household mesh. The next day, four of six [checks for moving to a node’s own key](./doorway/doorway-service/.epr-meta/graduates-onto-own-key.habit.md) passed. Two lacked a test node. A complete move through the browser remains unverified.
- **Changing network rules.** In the [September 5 migration rehearsal](./elohim/holochain/.epr-meta/happ-lineage-migration.habit.md), nine of ten scenarios passed together. A network partition left one peer with an outdated view of a neighbor’s records. It could only carry over the records it had seen. The [test council](./genesis/a2o/features/delivery/happ-lineage-migration.feature) used the bootstrap steward’s key. We have no evidence of a complete crossing on alpha.

**What the code does**

- On publication, [storage](./elohim/elohim-storage/src/services/epr_store.rs) checks who signed a record before storing it. Any signer passes the reach check for public or commons content. For a narrower audience a database-backed node must recognize the signer. In-memory tests without a database skip that lookup. The publication path does not yet use the [standing evaluator](./elohim/elohim-storage/src/services/epr_compose.rs) to decide whether the author has earned that audience.
- [Feedback](./elohim/elohim-storage/src/api/epr.rs) can include a [quarantine signal](./elohim/elohim-storage/src/p2p/feedback_signal.rs). A peer queues the referenced action for verification. With the necessary keys and a way to send it, the peer can try to pass the signal one hop back toward the source. A correction affects standing only after the original author accepts it, and [counts once](./elohim/elohim-storage/src/services/feedback_projector/tests.rs).
- The [steward node](./steward/node/src/elohim_service.rs) can answer an agent request with a simulated response. The alpha configuration also lists an agent service beside the doorway. Neither establishes that a live model decides what anyone can publish, pass along or read.
- [Repository checks](#the-repository-is-the-first-node) flag stale citations. `epr flow` shows how work moves from a proposal to a commitment and its fulfillment. The desktop app and node runtime build from source. Their release pipeline runs on demand.

**Still in the design**

The protocol would ask a person’s elohim for help with difficult reach decisions. Relay and reading decisions, stopping quarantined content at a relay and recording restitution as economic events remain design goals. A work item can display the attestations it requires. Enforcement when someone bids or accepts work remains unverified.

The proposed feed (`/elohim/feed/1.0.0`), AT Protocol and ActivityPub bridges, and publishing a change with its review and build evidence directly to the peer network remain future work.
To see what a person can do in each app, read the habit register in [`genesis/manifests/habits.yaml`](./genesis/manifests/habits.yaml) in your browser or run `just status habits` in a clone. Each habit names a runnable check. [How we work](#how-we-work) explains how the register changes.

For the full picture, read the architecture [index](./genesis/docs/content/elohim-protocol/architecture/INDEX.md) and [map](./genesis/docs/content/elohim-protocol/architecture/MAP.md), the [seam map](./genesis/docs/content/elohim-protocol/architecture/2026-06-21-elohim-seam-map-concern-routing.md), and [How Content Links Work](./genesis/docs/content/elohim-protocol/epr-developer-guide.md).

## Repository Structure

Organized by system boundary: core runtime, frontend apps, interop bridges, deployment shells, the web2 doorway, and content and operations. Each directory's own README.md or CLAUDE.md is the authority for what it holds; this is a selection of paths checked on December 24, 2026. To read the code, start with `elohim/epr/` (the codec every layer builds on), then `elohim/elohim-storage/`, then `doorway/`. Git submodules and forks are marked. Build output (`target/`, `target-pool/`, `node_modules/`) is omitted.

```
├── elohim/                        # Core runtime (Rust + Holochain)
│   ├── epr/                       # elohim-epr: canonical EPR codec (DAG-CBOR, CIDv1, Ed25519), the content-addressing root
│   ├── epr-rea/                   # REA / ValueFlows economic domain layer over EPRs
│   ├── eprfs/                     # Filesystem projection layer: epr-cli is the `epr` governance tool, eprfs-cli the projection tool
│   ├── elohim-storage/            # P2P content storage service: chunked blobs, redundancy, reconciliation
│   ├── elohim-error/              # Storage error types, split out of elohim-storage
│   ├── elohim-settings/           # Storage boot settings and hot-reloadable runtime settings, split out of elohim-storage
│   ├── elohim-cache-core/         # Caching primitives (blob, chunk, extraction), native and WASM
│   ├── elohim-compute/            # Compute capacity and health reporting types
│   ├── elohim-live-session/       # Session state shared across a person’s devices
│   ├── placement/core/            # Rules for choosing where work can run
│   ├── elohim-facings/            # Read-only summaries of who holds what, where (no database access)
│   ├── elohim-peer-fabric/        # Peer ranking and traffic defense shared by storage and doorway
│   ├── elohim-render/             # Server-side JavaScript renderer for pages served before the app loads
│   ├── elohim-chrome-asset/       # Pre-built omnibar widget served by doorway and storage
│   ├── elohim-token/              # Interface for bridging value to outside settlement rails
│   ├── elohim-hub/                # Reserved name for a future home-node cluster runtime (README only)
│   ├── elohim-bitswap/            # IPFS Bitswap block exchange
│   ├── constitution/              # Loads the constitution and enforces it in an agent process
│   ├── eae/                       # Elohim Autonomous Entity: agent decision loop and governance escalation
│   ├── elohim-agent/              # Agent runtime
│   │   ├── elohim-agent-service/  # Rust agent crate: LLM backends, streaming, capability registry
│   │   ├── elohim-agent-sdk/      # TypeScript agent sidecar
│   │   ├── gate-client/  gate-client-zome/  gate-types/   # Authoring and relay gate: native client, zome shim, shared types
│   │   ├── specialists/  research/  spec/                 # Specialist agents, research notes, gate interface spec
│   │   └── mcp-servers/           # Model Context Protocol server that turns docs into content-graph seed data
│   ├── ark/                       # Supervises conductors and runs development tasks
│   ├── lvi/                       # Peer-to-peer dev workspace runtime (design stage, no code)
│   ├── conductor-image/           # CI manifest that dispatches the custom Holochain conductor build
│   ├── sdk/                       # Protocol SDK
│   │   ├── schemas/               # Protocol JSON Schemas (v1), the source of truth for generated types
│   │   ├── domains/               # Domain vocabularies: the five pillars plus mishpat, infrastructure, elohim, elohim-agent
│   │   ├── epr-ts/                # TypeScript bindings for the EPR codec
│   │   ├── storage-client-ts/     # Generated TypeScript wire types plus a hand-written HTTP and dataplane client
│   │   ├── scripts/  fixtures/    # App packaging scripts; conformance test vectors
│   │   └── src/                   # Legacy Holochain zome-call SDK (@elohim/holochain-sdk)
│   ├── holochain/                 # Holochain layer
│   │   ├── dna/                   # Five DNAs: lamad, imagodei, mishpat, infrastructure, node-registry (archive/ holds v1)
│   │   ├── tools/hc-dbtool/       # Operator tool: see and lift a blocked cell in a conductor's databases
│   │   ├── edgenode/              # Container packaging for one edge node (conductor + storage)
│   │   ├── elohim-wasm/           # Browser-side WASM blob verification
│   │   ├── rna/                   # DNA-to-DNA data migration toolkit
│   │   └── docs/  tests/          # Developer docs for this layer; multi-conductor sweettests and DNA manifest checks
│   ├── brit/                      # Fork of gitoxide; verifies EPR provenance in commits, writing it is in progress (git submodule)
│   ├── rakia/                     # Distributed build system: rakia-core, rakia-brit, rakia-executor (git submodule)
│   └── holochain-conductor/       # The pinned conductor fork the fleet's conductor image is built from (git submodule)
│
├── app/                           # Frontend applications (Angular 22)
│   ├── elohim-app/                # Main Angular platform
│   │   └── src/app/<pillar>/      # four pillars (imagodei · avodah · qahal · shefa) plus elohim (core) and doorway (gateway)
│   ├── lamad/                     # Lamad learning app, built and served as its own bundle
│   ├── imagodei-portal/           # Sign-in portal for stewards running their own peer
│   ├── elohim-elements/           # Lit web components, one package per pillar
│   ├── graphos/                   # Design spec, vocabulary and design assets (the design system's home)
│   ├── elohim-library/            # Shared Angular libraries (eight projects, including elohim-service, elohim-identity, graphos)
│   ├── scripts/                   # Lint rules shared by every app (route literals, SSR entry, cross-workspace imports)
│   └── workspace-runtime/         # The one place that knows the dev-workspace hostname convention
│
├── bridges/                       # Adapters for external tools and protocols
│   ├── browser/  workspace/        # Browser and development workspace integration
│   ├── cargo/  jenkins/           # Build and CI integration
│   ├── did/                       # W3C DID documents for elohim identities
│   ├── k8s/                       # Renders and checks Kubernetes resource manifests (no live cluster access)
│   ├── pkarr/                     # Signed doorway endpoint records for later projection
│   └── valueflows/                # ValueFlows / hREA (VF-GraphQL)
│
├── crates/                        # Shared Rust crates for addresses, views, consent, blobs, host contracts and clients
│
├── sophia/                        # Assessment engine, forked from Khan Academy's Perseus (git submodule, 18 packages)
│   └── packages/                  # sophia-element/-core/-editor/-linter/-score, perseus-core/-score,
│                                  #   psyche-survey, psephos/-element, plus math and markdown utilities
│
├── steward/                       # Deployment shells
│   ├── device/                    # Tauri desktop app (embeds a Holochain conductor)
│   └── node/                      # Headless always-on runtime for household hardware (libp2p)
│
├── doorway/                       # Web2 doorway (bootstrap, signal, conductor gateway, projection cache)
│   ├── doorway-service/           # Rust service
│   ├── doorway-app/               # Angular dashboard for doorway operators
│   ├── iroh-relay/                # Container packaging for the stock iroh relay that conductors home to, run beside the doorway
│   └── relay-addr-beacon/         # Keeps a home relay's changing WAN address published in DNS and pkarr
│
├── genesis/                       # Content, operations and CI
│   ├── orchestrator/              # CI controller: webhook → changeset → downstream pipelines
│   │   └── manifests/             # Kubernetes deployments per service and environment; ci-infra/ holds operator-applied CI infra and its runbooks
│   ├── manifests/                 # cluster-state.yaml and the generated habits.yaml projection of the habit register
│   ├── a2o/                       # Alpha-to-omega end-to-end tests (BDD scenarios, page-render tools)
│   ├── docs/                      # Protocol writing in content/ (manifesto, specification, epics); design specs and plans (superpowers/)
│   ├── data/                      # Seed inputs, fixtures, timeline backlog
│   ├── agentic/                   # Scripts and resource guards for agent-driven development
│   ├── seeder/                    # Content seeding pipeline (TypeScript)
│   ├── plans/                     # Archive of earlier plans (live plans: genesis/docs/superpowers/plans/)
│   └── research/  blobs/  assets/  scripts/   # Research surveys, seed blob pack, images, ops scripts
│
├── che-devworkspaces/             # Eclipse Che, Jenkins and dev container images (git submodule)
├── vendor/                        # Patched dependencies documented in vendor/SECURITY.md
├── scripts/                       # Repo-wide tooling (CI job bodies, local dev, Sophia releases)
└── patches/                       # pnpm patches for @angular/build and rimraf
```

## Progressive Stewardship

The Elohim Protocol meets people where they are, with a gradual path from curious visitor to node steward, so that no one is excluded by technical barriers.

| Stage | How you take part | Data location |
|-------|-------------|---------------|
| **Visitor** | Browse through a doorway as an anonymous visitor without an account. | Visitor progress in local browser storage |
| **Hosted** | Open an account with a doorway. You still read through it and now join the notary track. The doorway keeps your keys and runs your cell on its conductor. The design lets you change doorways without losing anything. | DHT network (hosted) |
| **App Steward** | Keep your own keys. The desktop app runs a conductor. When the storage service starts alongside it, you also act as a storage peer. | Local device + DHT |
| **Node Steward** | Keep both services running around the clock. You can also host spokes and a doorway for others. | Self-hosted + DHT |

Moving up a stage is designed to preserve your identity, content, history and standing. For a move that keeps the same key, the [desktop app](./steward/device/src-tauri/src/lib.rs) can save an encrypted bundle from the [doorway](./doorway/doorway-service/src/routes/auth_routes.rs). You must choose to confirm the move. The app then signs a confirmation to prove you hold the key. That step alone doesn’t show that your local conductor has taken over. A different route links your account to a node’s own key. The [household tests](#what-runs-today) cover only part of that second route.

If you lose a device, the proposed recovery process would let people you trust confirm it's you. Hosted people sign in at their doorway. Stewards sign in at their own runtime's portal. Apps never own a login.

The [hardware specification](./genesis/docs/content/elohim-protocol/hardware-spec.md) holds the canonical ladder, where the stages are named Visitor, Hosted User, App User and Node Operator; this README uses the names the app's code and the desktop steward app use. [Stewardship Over Sovereignty](./genesis/docs/architecture/stewardship-over-sovereignty.md) explains why the top rung is community-grounded autonomy rather than key custody.

## The Choice

We can accept digital feudalism, or we can build something structurally different.
We can encode extraction, or we can encode love.

**The time to build technology organized around love is now.**

## Development

### How we work

Humans and coding agents work in this repository side by side, and the way of working is written down once for both. [CLAUDE.md](./CLAUDE.md) is the operating manual: it carries the commands, the traps that bite, and where each concern lives, and [`AGENTS.md`](./AGENTS.md) projects the same text for other agent runtimes.

The scenario is the specification. Feature work starts from a Gherkin scenario under [`genesis/a2o/features/`](./genesis/a2o/features/) that describes the experience a person should have; the implementation is done when the scenario passes, and the two land together.

What the system reliably does is kept in a habit register, each habit bound to a runnable check. A habit's status flips only on evidence (a build, a live probe, a test run), never on intention, and `just status habits` renders the register (`just` is the command runner; the root `justfile` defines its recipes). The work at any moment is to move the top red habit toward green with proof.

Run `just gate` to build and test the affected projects. The pre-push hook runs the same gates. For a feature, test the Gherkin scenario on the multi-peer household mesh before looking for confirmation on the alpha fleet.

A directory's `.epr-meta` declares the rules an edit there must satisfy. Where the coding agent's tools support it, a hook checks them before the write. The pre-push hook checks the rules across the whole push for everyone. When a habit changes, it also checks that the generated summary is current. Before a README or scenario lands, a fresh reader gets the finished document without the author's context. [The repository is the first node](#the-repository-is-the-first-node) explains why we govern the repository this way.

Run `just --list` for the available commands. CLAUDE.md explains the eight core verbs — `gate`, `test`, `dev`, `mesh`, `seed`, `look`, `status` and `codegen`.

### Running it

Choose where to work, then which network the app will use. Run the commands from the repository root unless a step says otherwise.

- **On your machine**, clone [the repository](https://github.com/ethosengine/elohim). When the app starts, open http://localhost:4200/.
- **In Eclipse Che**, use the Contribute badge at the top. You'll need an account on code.ethosengine.com. The workspace image carries the toolchain. Run the same commands in its terminal, then open the workspace's `angular-dev` endpoint on port 4200.

**See it running, in one command.** This is the shortest path. On Ubuntu or another glibc Linux with `git` and `curl`:

```bash
curl -fsSL https://raw.githubusercontent.com/ethosengine/elohim/dev/setup.sh | bash
```

It clones the repository into `./elohim`, prepares the web app and starts it. Allow a few minutes and about 2.5 GB of disk. When it's ready it prints `Ready: http://localhost:4200/` and, on a desktop, opens that address in your browser. You should see the landing page with content read from doorway-alpha. In a clone you already have, run `./setup.sh` from its root; `./setup.sh --check` says what is missing and changes nothing. It never uses `sudo`. If you don't have Node 24.15 or a later 24.x release, it keeps its own copy under `~/.local/share/elohim/tools`. The other commands in this section need that Node and pnpm on your `PATH`; the script prints the line that adds them.

We have tested the script on Ubuntu 26.04 only, and not on macOS or Windows. You don't need Rust, submodules, a local backend or an account. Save write tests for a local backend. Assessments won't render on this path because the dev server runs without Sophia's renderers. A production build fetches them as a prebuilt bundle.

**Run the full stack locally.** Choose this path for your own conductor, storage peer and doorway. You'll need Node 24.15 or a later 24.x release, pnpm 10 (the root `package.json` pins 10.30.3), Rust with the `wasm32-unknown-unknown` target, [`wasm-pack`](https://github.com/wasm-bindgen/wasm-pack), [`just`](https://just.systems/), and [Holochain](https://developer.holochain.org/get-started/) 0.7 with both `holochain` and `hc` on your `PATH`. CLAUDE.md covers variants and common problems.

1. Run `git submodule update --init --recursive` and `pnpm install`.
2. Start the backend with `just dev start`.
3. Run `pnpm app:dev` and open the app. You should see the landing page served through your own doorway. On a fresh stack the page has no content yet.
4. To add content, run `just seed apply local content` from the repository root in a second terminal and reload the page.

For the multi-peer household mesh, use `just mesh start` in place of the single-peer backend. The mesh needs the pinned conductor fork. The recursive command above skips that fork by default. Check [conductor selection and mesh setup](./.claude/skills/hc-dev-orchestrator/SKILL.md) before starting it.

### Contributing

Open an issue on [GitHub](https://github.com/ethosengine/elohim), or fork the repository and open a pull request against `dev`, the integration branch. We release from `main`.

Run [`just gate`](#how-we-work) before every push. Include the scenario with a new feature. For fixes and docs, that gate is the only check contributors need to run. Maintainers arrange the blind read of a README before it lands on `dev`.

That path still assumes a maintainer's machine. After `setup.sh` alone, `just gate` stops because it wants the pinned Rust compiler, even for a change to a web page, and the push check asks for a submodule that isn't public (`elohim/rakia`). We're tracking both in [what a newcomer's clean machine ran into](./genesis/data/timeline/backlog/newcomer-first-contribution-friction.md). If either one stops you, open an issue that describes your change.

Your contribution is offered under the licence the crate or package already declares. There's no contributor licence agreement or DCO. [LICENSING.md](./LICENSING.md) explains the tiers, and [License](#license) lists the paths and exceptions.

### CI

The [orchestrator](./genesis/orchestrator/README.md) selects jobs for a change and runs them in dependency order. Selected builds from `dev` deploy to alpha. The Steward pipeline runs on demand. See [What runs today](#what-runs-today) for the production pause.

## Further Reading

### Start here

- [Manifesto](./genesis/docs/content/elohim-protocol/manifesto.md): the vision.
- [Glossary](./genesis/docs/content/elohim-protocol/glossary.md): plain definitions of the terms the other documents use.
- [Values Forward](./genesis/docs/content/elohim-protocol/values-forward.md): where the protocol stands, so you can refuse it before entering.
- [Constitution](./genesis/docs/content/elohim-protocol/constitution.md): the law, written as a system prompt the agents are bound by.
- [The Confession](./genesis/docs/content/elohim-protocol/confession.md): the theology beneath the vision, stated plainly.
- [The Theology](./genesis/docs/content/elohim-protocol/theology.md): the same theology argued out as a disputation.
- [Succession Without Conquest](./genesis/docs/content/elohim-protocol/succession.md): the mutualist lineage read for what it could not afford; read it first if you arrive with a formed politics.

### Stories

- [The Elohim Value Scanner: How a Boy Buying Strawberries Changes Everything](./genesis/docs/content/elohim-protocol/value_scanner/epic.md): a family's care work made visible, starting at the corner store.
- [The Elohim Medium: When Social Media Becomes Sacred Space](./genesis/docs/content/elohim-protocol/social_medium/epic.md): a day in a social medium where reach is earned.
- [The Elohim Economic Coordination: Beer's Cybersyn on P2P](./genesis/docs/content/elohim-protocol/economic_coordination/epic.md): Stafford Beer's Cybersyn completed on a peer-to-peer network, told through one family.
- [The Elohim Autonomous Entity: When AI Buys Your Boss](./genesis/docs/content/elohim-protocol/autonomous_entity/epic.md): an exit to community for a franchise restaurant and its crew.
- [The Elohim Governance Story: When Agents Serve Without Ruling](./genesis/docs/content/elohim-protocol/governance/epic.md): how people keep powerful agents accountable.
- [The Elohim Public Observer: When AI Becomes Your Town's Memory](./genesis/docs/content/elohim-protocol/public_observer/epic.md): a school board meeting a parent can finally follow.
- [Living Memory](./genesis/docs/content/elohim-protocol/living_memory/epic.md): what human-scale data means, and why "right to be forgotten" means something different here.
- [Found, Not Crawled](./genesis/docs/content/elohim-protocol/search/epic.md): what search means in the protocol, and why the question stays home.
- [Dust — The Keepers of the Dust](./genesis/docs/content/elohim-protocol/dust/epic.md) follows a missing orchard harvest through ledgers, photographs and the geometry of language. What does each kind of database help us remember?
- [The Elohim Global Orchestra: When the World Learns to See Itself](./genesis/docs/content/elohim-protocol/global-orchestra.md): planetary coordination without a world government, built from aggregated value flows.

### Go deeper

- [Protocol Specification](./genesis/docs/content/elohim-protocol/protocol-specification.md): the v0.2 design spec for EPRs.
- [Shefa](./genesis/docs/content/elohim-protocol/shefa.md): the economic whitepaper on value accounting, stewardship and commons held in trust (a 2025 draft with a 2026 reading note).
- [Imago Dei](./genesis/docs/content/elohim-protocol/imagodei.md): a framework for human-centered digital identity.
- [Lamad](./genesis/docs/content/elohim-protocol/lamad.md): the learning pillar as a reference implementation of the protocol.
- [The Elohim Observer](./genesis/docs/content/elohim-protocol/observer-protocol.md): observation as witness rather than surveillance.
- [Resilience](./genesis/docs/content/elohim-protocol/resilience/README.md): mutual aid as substrate.
- [Hardware specification](./genesis/docs/content/elohim-protocol/hardware-spec.md): the device tiers and the four stages of participation.
- [Constitutional AI](https://arxiv.org/abs/2212.08073) (Bai et al., 2022): the training-time approach whose values this protocol moves out of the weights and into editable text (constitution, Appendix B).

### Build

- [Architecture index](./genesis/docs/content/elohim-protocol/architecture/INDEX.md) and [map](./genesis/docs/content/elohim-protocol/architecture/MAP.md): the graph of architecture specs, and a developer's walk through it.
- [Seam map](./genesis/docs/content/elohim-protocol/architecture/2026-06-21-elohim-seam-map-concern-routing.md): where each concern lives, from smartwatch to home storage rack.
- [How Content Links Work](./genesis/docs/content/elohim-protocol/epr-developer-guide.md): what an EPR link carries, explained without jargon.
- [SDK domains](./elohim/sdk/domains/README.md): the vocabulary each pillar declares.
- [elohim.host](https://elohim.host): the project site.

## License

**Using or contributing code.** Look first at the licence in the crate's `Cargo.toml` or the package's `package.json`. That declaration gives the legal terms for the code. The root `LICENSE` (Apache-2.0) covers code that doesn't declare otherwise. The licence texts are in `LICENSES/`.

**Taking part in the network.** [EPR-LICENSE-1.0.md](./EPR-LICENSE-1.0.md) says how participants account for value and hold the commons. It binds participants alone, through the network's validation rules and governance. Its “What runs today” section distinguishes what the network enforces from what people undertake to uphold. A fork can drop `EPR-LICENSE-1.0.md` without changing the grants the code licences make.

The three main code licences follow the work the code does. Primitives carry MPL-2.0. Services that serve people (`elohim-storage`, `doorway-service` and `steward/node`) carry AGPL-3.0. The apps, tooling and a2o suite generally carry Apache-2.0. Use this table to find a path and check its exceptions.

| Licence | Paths |
|---|---|
| MPL-2.0 | `elohim/epr`, `elohim/epr-rea`, `elohim/epr-index`, `crates/elohim-address`, `crates/elohim-views`, `crates/elohim-host-contract`, `crates/elohim-blob-store`, `elohim/elohim-facings`, `elohim/sdk/epr-ts`, `elohim/sdk/domains/*/types`, every zome under `elohim/holochain/dna/*/zomes/` |
| AGPL-3.0 | `elohim/elohim-storage` and related crates and packages (`elohim/sdk/storage-client-ts`, `elohim/elohim-error`, `elohim/elohim-settings`, `elohim/holochain/tools/hc-dbtool`, `crates/elohim-storage-client`, `crates/elohim-sdk`, `crates/consent-grant`, `crates/seam-contracts`, `bridges/workspace`, `bridges/browser`), `doorway/doorway-service`, `steward/node` |
| Apache-2.0 | `elohim/eprfs`, `elohim/elohim-agent`, `elohim/ark`, `elohim/elohim-compute`, `app/*`, `doorway/doorway-app`, `genesis/` tooling, `steward/device`, and `bridges/*` except `bridges/workspace` and `bridges/browser`. The root `LICENSE` covers other code, including the rest of `elohim/*`, unless marked otherwise. |
| MIT OR Apache-2.0 | `doorway/relay-addr-beacon`, `elohim/elohim-bitswap`, `elohim/holochain/rna` |
| upstream's own | `elohim/holochain-conductor` (a fork of Holochain, CAL-1.0), `sophia` (built from Khan Academy's Perseus, MIT), `elohim/brit`, `elohim/rakia`, `vendor/*` |

The checker `genesis/orchestrator/licence-tiers-check.mjs` looks for licence declarations in tracked first-party manifests and checks designated packages against their tiers. [LICENSING.md](./LICENSING.md) explains the reasoning.

**Sharing the foundational prose.** Every document under `genesis/docs/content/elohim-protocol/`, including the manifesto, constitution and pillar papers, carries **CC BY-SA 4.0**. The text is in that directory's `LICENSE` and in `LICENSES/`. You may share, translate and build on this work, commercially or otherwise. Credit the source and share adaptations under the same licence. The licence checker confirms that the directory's `LICENSE` is present.

The constitution (section I.1) says the commons "is owned by no one, including its authors, and is tended by its rules and by the people and agents who care for it". The protocol's steward, Matthew Dowell, is the copyright holder of record. No trust deed exists. Two commitments matter here.

- **The licence** protects what's already shared. A CC BY-SA grant is irrevocable, even if the copyright changes hands by inheritance or otherwise.
- **The covenant** addresses what the holder might do next. The grant alone would leave the holder free to offer a second licence or add to the work privately. In [COVENANT.md](./COVENANT.md), the steward pledges to offer this prose and additions to it only under CC BY-SA 4.0. This is a public pledge answerable to the constitution. It isn't a legal instrument.

## Support

If the Elohim Protocol vision inspired you today, consider supporting the work by sending a coffee to the developer. A contribution creates space, energy, and time for the future exploration of what technology organized around love could look like.

![Buy me a](https://img.shields.io/badge/Buy_me_a-6B6157?style=for-the-badge&labelColor=6B6157) [![Buy me a coffee](https://img.shields.io/badge/-%24_COFFEE-B8664F?style=for-the-badge)](https://www.buymeacoffee.com/mbd06b)

---

*"Another world is not only possible, she is on her way. On a quiet day, I can hear her breathing."* —Arundhati Roy
