# Doorway

> *"Knock, and the door will be opened to you."* — Matthew 7:7

The porch of the peer-to-peer network.

A physical porch has an address (so people can find you), a door (so people can enter), and a mailbox (so messages arrive). Doorway does the same for the Elohim Protocol: it gives the P2P network a web address, a way in, and a place for content to land, but itself is not the destination of the Elohim Protocol. 

A doorway does little on its own, any more than a door out of its frame, so this README explains what it is and why it is built this way; to see one standing in its frame, run `just dev start` from the repository root.

## Why Doorway Exists

Holochain, a framework for peer-to-peer applications, gives us agent-centric identity, content-addressed data, and cryptographic validation at the edges. What it doesn't give us is a URL. The web still runs on HTTP, DNS, and TLS. Billions of people navigate by typing addresses into browsers. Doorway is where those two worlds meet.

But a bridge can become a bottleneck — or worse, a chokepoint. Traditional federated systems (Mastodon, email) solve this by making instances authoritative for their users. If your instance goes down, you lose access to your data. If your admin decides to censor you, your content disappears.

Doorway refuses this bargain. A doorway is a **projection** of the distributed hash table (DHT) and peer fabric, not an authority over it. Your identity is your cryptographic key, not your doorway account. The DHT holds signed records that peers check against DNA rules (Holochain's name for an app's validation logic) that no single operator controls. Household storage peers hold the files. If your household goes offline, another doorway can still serve a file only if it has access to a copy and the reader has permission. A signed record alone cannot supply a missing photo. If a doorway misbehaves, you walk to the next one — or configure your own.

Running your own sounds like freedom until you're the one on call. Anyone who has self-hosted or run a fediverse instance knows three things wear you down: keeping it up, keeping it running, and answering for what it serves. Doorway is designed so that none of them falls on you alone.

**Uptime without the datacenter.** Your blog just has to work. But when your power flickers, your internet drops, or lightning finds your house, you go dark, and so does everything you host. That's why most people rent from a cloud provider. It's how a handful of companies turned high availability into rent and took the web's sovereignty along with it. Now the datacenters that sell it are going up in our neighborhoods, drawing on the same power grid our homes and communities depend on. With Doorway, your box is one of many. The peers you're connected to keep supplying what you'd otherwise rent: backup, failover, recovery, content delivery, and defense. When you go offline, your absence is felt, and the network moves to restore you. Defense works the same way. Several doorways can answer for the same name. If a flood overwhelms one doorway or a firewall blocks a domain, readers still need a route they can reach, a doorway with access to a copy and permission to read it.

**Operations without the toil.** Every doorway runs with an [elohim operator](../genesis/docs/content/elohim-protocol/resilience/README.md): an AI agent that does the job a household IT person would do, if the household had one. Its inference doesn't have to run on the doorway's own box. It tells you when a disk is wearing out, when to order more RAM, when a service tech should come out, and when a disaster means the whole box needs replacing. When your doorway is carrying more than its share, it renegotiates the balance with your neighbors. Hosting becomes a joy, not a chore.

**Serving with responsibility held in trust.** A doorway doesn't dodge responsibility for what it serves. It owns it honestly. Responsibility is held in trust upstream, through governance negotiated among the people involved, and [reach is earned before anything spreads](../genesis/docs/content/elohim-protocol/values-forward.md): content starts in the small circle where it belongs and earns a wider audience by proving its value there, so what arrives at your doorway has already been governed. You are not an unpaid moderator standing alone, answerable for whatever your instance carries. The hardest cases, like [CSAM detection](../genesis/research/witnessed-harm-limit-research-2026-08-09.md), are met with real care rather than promises, and the safety intelligence every network needs lives in the commons, not on your shoulders.

Attribution is held upstream too. The network doesn't borrow an outside copyright filter; it holds itself to a higher bar. Every contributor is recognized, and what their labor produced is theirs, [held in trust](../genesis/docs/content/elohim-protocol/shefa.md) until they claim it, even if they haven't joined yet. Beyond that, knowledge becomes [a true commons, the common inheritance of all humanity](../genesis/docs/content/elohim-protocol/values-forward.md), held in trust and in love. The network stakes that claim on stewardship of the tie that binds us all, not on anyone's landed claims. Your role and your right to take part are protected by the protocol's constitutional contract, not by the goodwill of whoever runs the next server over.

**Restoring trust to the web.** Governed serving pays off beyond the network itself. A site served through a doorway carries the frame of an EPR (Elohim Protocol Record), visible to anyone on the ordinary web. A visitor who has never heard of Elohim can see that the site answers for its own story on the commons. They can inspect its claims, the governance behind it, and the story it presents. If something seems wrong, whether misinformation, a missing claim, or anything else, [every piece of content carries a feedback channel](../genesis/docs/content/elohim-protocol/architecture/social-reach-nervous-system.md) where they can talk it through with an agent, and the network owes them a response. Its shared intelligence [tells a genuine complaint from someone spamming the form](../genesis/docs/superpowers/specs/2026-07-15-sense-respond-governance-classifier-design.md), and a genuine one can pull back a surface's reach while it's reviewed. It's the same care that helps a steward negotiate a decision against a limit their council has set, and the whole network carries it together, through the inference commitments everyone shares. The site's standing is earned, not bought or merely asserted. As bad faith rips through the legacy internet, and AI slop turns the dead-internet theory into everyday experience, that matters. It's a human-centered answer for a web lost in a firehose of falsehood: a place where trust can be earned again.

**A doorway into stewardship.** A doorway is also where people first discover the network, and it is built as a flywheel, not a destination. Someone arriving from the ordinary web starts with a hosted account, and while they stay there, they live under the familiar architecture of the legacy web: the doorway holds their keys, and their standing rests on its care. That is the honest cost of a front door. It is also a cost that can't grow into a platform, and the network's shape is why. Elohim is built from [holons](../genesis/docs/content/elohim-protocol/architecture/2026-09-06-holons-are-spaces-how-we-use-holochain.md#2-what-holonic-was-always-supposed-to-mean): wholes that are also parts, like a household within a village. Every member of a holon is [a full participant](../genesis/docs/content/elohim-protocol/architecture/2026-09-06-holons-are-spaces-how-we-use-holochain.md#6-the-hard-constraints-stated-once), carrying a share of its memory and gossip. A hosted person is a full participant running on the doorway's own hardware, so each one costs the doorway real memory and bandwidth, and a doorway can carry dozens of people, not millions. Hosting is unscalable by design: a hosted account is a place to start, not a couch to settle into.

The hosted person feels that cost too. Their trust contract with the doorway operator carries a price, paid to the operator, and it climbs the more they lean on it. It may begin as a free tier and be paid in money or in a share of what they contribute, but it is never hidden. The relationship is [kept as an open economic record](../genesis/docs/content/elohim-protocol/shefa.md), so the cost that data brokers once buried in fine print becomes plain, and meaningful to the person paying it. That rising curve is the flywheel. The doorway's real work is to graduate them onto their own devices, holding their own keys, into the full agency and standing of a member of their community and a participant in the commons: the freedom and value that can only be realized through trust. Every graduation lightens the doorway's load and adds a steward to the network ([the graduation flywheel](doorway-service/SCALING.md#the-graduation-flywheel)). Some of those stewards will open the next doorway.

And the operator never carries a runaway bill, as fediverse admins do today. What you can reasonably offer the commons, in kind, sets the size of your flywheel, and you are compensated for the compute, infrastructure, and effort it takes to supply it. No more passing the hat to cover the cloud bill: the contract exists from the start, with its limits and bounds set when each relationship begins.

## What a Doorway Steward Does

Running a doorway is an act of stewardship. You provide compute, bandwidth, DNS, and a projection cache so that your community's content is accessible from the web. In return, the protocol makes your contribution legible — the work you do is measurable, governable, and valued through shefa (the economic pillar).

A doorway steward for a PTA, a church, a co-op, or a neighborhood is doing the same thing a community librarian does: making knowledge accessible while respecting the relationships that govern it. The difference is that the governance is cryptographic, the catalog is a DHT, and the building is a box on a shelf or in a closet.

### The Steward's Own Identity

The steward is also a human in the network. Their identity lives in the conductor pool (the Holochain runtime that runs each person's share of the network) alongside hosted users — same DNA, same DHT participation. The only difference is that they control the hardware. They are the first peer in their own doorway.

## How Content Reaches the World

Content flows through doorway in two paths:

**Visitors** — people browsing from the open web — hit the projection cache. No Holochain identity needed. No conductor cells consumed. This is a web server reading from a database. Every scaling technique the web already knows applies here.

**Hosted humans** — people who have created accounts but haven't yet graduated to their own devices — write through the conductor. Their custodial keys live in doorway's memory. Their cells (each one a person's running share of the network) participate in the DHT. This costs real resources: RAM, CPU, gossip bandwidth.

The beautiful thing is that the second group shrinks over time. As people graduate to running their own nodes, their conductor cells are freed. The steward's identity-hosting load *decreases as doorway succeeds*. Meanwhile, the projection layer may be busier than ever — because the content is good, and the world is reading it.

## Federation Without Lock-In

Doorways federate with each other, but the federation is fundamentally different from the fediverse:

| | Traditional Fediverse | Doorway Federation |
|-|----------------------|-------------------|
| **Authority** | Instance owns user data | Peers validate shared records under common rules |
| **Lock-in** | Users tied to home instance | Users switch doorways freely |
| **Replication** | Instance-to-instance only (O(n^2)) | Hybrid: DHT gossip carries authority and trust up from the holons below; doorway-to-doorway projection meets the scale of the legacy web |
| **Validation** | Trust between instances | Cryptographic, edge-enforced |
| **Identity** | Instance-relative (@user@host) | Agent keys (portable) |
| **Censorship** | Switch instances, lose history | Switch doorways, keep everything |

Peers can register with multiple doorways for redundancy, account recovery, and geographic distribution. Doorways share projection caches. The network doesn't need one giant doorway — it needs many small ones, each serving their community, each with content worth reading and people worth hosting.

## The Escape Hatch

If a doorway misbehaves, users can:
1. **Switch to another doorway** — choose one that can reach a copy you’re allowed to read
2. **Run their own** — doorway is open source, runs anywhere
3. **Go direct** — connect to Holochain without any doorway at all
4. **Verify independently** — all data is content-addressed and signed

A doorway is operationally useful but architecturally replaceable. It cannot create entries without agent signatures, cannot modify data that fails DNA validation, cannot prevent users from leaving, cannot access private data without authorization, and cannot censor content that other doorways will serve.

This is the design constraint that keeps doorway honest: it's useful *because* it can't capture you.

## Into the House

Everything above is a promise a doorway makes, and the doorway can keep it only because of what lies behind the door: the house, and the neighborhood it belongs to.

**The house holds the stuff.** A household is what it sounds like: the people who share a home and the devices they keep together, usually including one always-on box on a shelf. That box runs the household's storage peer, which keeps the actual bytes, the photos, videos, and pages, and passes them to other households over the peer fabric (peer-to-peer connections built on libp2p and iroh, two open networking toolkits), the way neighbors stock and share a pantry. When a doorway needs a fresh copy of a page, it reads from one of these households.

**The neighborhood keeps it honest.** No household vouches for itself. Integrity comes from the distributed hash tables that households share with their neighbors. There is not one table but many, one for each group that shares rules: a family's own devices, a church or co-op, the commons of the whole network. In each, the members check every record against the rules they hold in common and keep a small signed record of who said what and what each household has promised to keep, never the bytes themselves. That shared ground is the true commons: no single house owns it, and no single operator can rewrite it.

The two work as one. Each household reads what its neighborhoods say it has promised to keep, compares that with what it actually holds, and mends the difference. It takes no neighbor's word for what is current until its own copy of the shared record agrees. The page a doorway serves is fast because the house is stocked, and trustworthy because the neighborhood checked it.

To keep walking:

- [The house](../elohim/elohim-storage/README.md): how a household holds the bytes, moves them to its neighbors, and heals what goes missing.
- [The neighborhood](../elohim/holochain/README.md): how households that share rules decide together what is true, who said it, and what each has promised to keep.

## What's Here

```
doorway/
  doorway-service/   Rust gateway — bootstrap, signal, conductor proxy,
                     route registry, projection cache, identity hosting
  doorway-app/       Angular operator dashboard — node health, federation,
                     graduation pipeline, hosted-account care
```

See [`CLAUDE.md`](CLAUDE.md) in this directory for developer guidance.
