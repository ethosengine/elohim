---
title: "Reasoning on an EPR: three records we already keep, and one shape the network offers"
id: reasoning-on-an-epr-design
status: Draft
class: process-meta
date: 2026-12-19
steward: human:matthew
context-tier: disclosed
topic:
  - reasoning
  - mishpat
  - precedent
  - epr-flow
  - habit-register
  - plan-stations
serves: [agents-arrive-briefed]
graduation-trigger: >-
  An agent that understands a cause records it with one existing verb against the station or
  commitment it bears on, and the next agent to arrive at that target reads it there after the
  file has been edited. A position names the findings it rests on, what it costs and whom, what
  would change it and who answers for it, and an unstated part reads as unstated. A challenge to a
  position is an open record until a later record closes it. No entry type, note kind or register
  was added to do this.
cites:
  - "epr-meta-policy-registry-measure | Owns the policy registry and its lift: content becomes an EPR atom and standing a Precedent citing it; this design extends that mapping to say a position is that pair | sha256:474eee1686e3123b | path: genesis/docs/superpowers/specs/2026-07-02-epr-meta-policy-registry-measure-design.md"
  - "gate-challenge-and-indemnification-design | Owns challenge, review and outcome for a gate decision; this design keeps its rules and notes that it has no challenge to a position yet | sha256:395d5b5bd5c53d69 | path: genesis/docs/superpowers/specs/2026-04-19-gate-challenge-and-indemnification-design.md"
  - "accountable-correction-contract | Owns who may accept a correction at the protocol tier; a finding offered as counter-evidence becomes a correction under it | sha256:691e8b89f394214c | path: genesis/docs/superpowers/specs/2026-09-06-accountable-correction-contract.md"
  - "station-is-a-stage-of-its-habits-process-design | Defines habit, station and stations file as used here, and how the stations proposed in section 11 would be declared | sha256:f4b9ab3303da008c | path: genesis/docs/superpowers/specs/2026-12-10-station-is-a-stage-of-its-habits-process-design.md"
  - "station-records-cross-design | Built the crossing channel for five station record kinds and deferred the rest, which is why a finding does not cross today | sha256:875f6395a32f4916 | path: genesis/docs/superpowers/specs/2026-12-13-station-records-cross-design.md"
  - "epr-rea-valueflow-fabric | Defines the flow records a note, a commitment and a fulfilment are, on which the three doors rest | sha256:daeaea269b8ba814 | path: genesis/docs/superpowers/specs/2026-07-18-epr-rea-valueflow-fabric-design.md"
  - "agents-arrive-briefed-plan | The plan of the habit this design serves; owns landings L1 and L2 and says notes do not cross, which ruling R5 reverses | sha256:26a1214a7c89914a | path: genesis/docs/superpowers/plans/2026-11-22-agents-arrive-briefed.md"
  - "private-thought-governed-fruit | Sets the floor this design keeps: working notes are private and no surface may demand thoughts as the price of standing | sha256:2945eb608257be1e | path: genesis/docs/architecture/private-thought-governed-fruit.md"
  - "elohim-rust-style-guide | Its RS-GOV-04 divergence record is the example of a well-reasoned record the five-question shape was reduced from | sha256:30c95d2e27e9087f | path: genesis/docs/rust-style-guide.md"
  - "governed-space-share-boundary-collective-memory-design | Owns what each widening of reach owes and how a note reaches the steward other devices; this design defers both to it | sha256:032f316322c96f80 | path: genesis/docs/superpowers/specs/2026-11-26-governed-space-share-boundary-collective-memory-design.md"
  - "placement-read-and-notes-store-design | Owns the read that composes why the work is this way and the rule that only steward rulings are guide-stars; this design asks it for two additions | sha256:bcab6875653272a9 | path: genesis/docs/superpowers/specs/2026-11-23-placement-read-and-notes-store-design.md"
  - "feedback-as-a-lifecycle-item-design | Sibling design for a challenge that arrives as feedback: a reopen is counter-evidence owed to the author | sha256:5f797ee467872a33 | path: genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md"
  - "lens-version-dag-epr-policy-dependency-design | Owns the pin doctrine: which version of a position applies is a declared dependency, so a successor reaches a binding only when it re-declares | sha256:62e0f37f8f57c0ed | path: genesis/docs/superpowers/specs/2026-06-27-lens-version-dag-epr-policy-dependency-design.md"
  - genesis/research/apollo-sp287-what-made-apollo-a-success-cross-pollination-2026-11-26.md
  - genesis/data/timeline/backlog/agentic-harness-borrows-backlog.md
---

# Reasoning on an EPR

An agent sits in no meetings. What one seat understood reaches the next seat only if it was
written down, in a place the next seat is handed or can reach. This design says where a written
reason lives in the protocol, what shape it has, and how it is challenged. It adds no new kind of
record. Every part of a reason already has a home; what is missing is that nothing joins those
homes or asks an agent to use them.

Authorship: drafted by a Claude session on Shem, one of the steward's development workspaces, on
2026-12-19 in conversation with the steward, whose rulings are quoted in §2. Two read-only reviews
by AI agents supplied and then checked the file evidence; §12 says what each established.

## Terms

- **EPR**: an Elohim Protocol Record, the protocol's content-addressed reference to a thing: a
  document, a rule, a build, a record. Because the address is derived from the content, a reason
  written about an EPR is about exactly those bytes, and a changed thing is a different EPR.
- **Reach**: how far an EPR travels: one device, its steward's devices, a collective, the commons.
  Reach is earned. The collective-memory design this document cites tabulates what each step owes
  (its §7); this document names no reach tiers of its own.
- **Dev tier and protocol tier**: two stages of one model, not two systems. The dev tier is the
  files and command-line records this repository works in today. The protocol tier is the
  Holochain application modules (DNAs) those records are designed to lift into once ratified.
  Each table below says which tier a thing exists on.
- **Flow note**: a record written with `epr flow note`, held in one checkout's ledger
  (`.eprfs/status/flows.jsonl`). Its kinds are a closed set: failed-approach, correction,
  observation, ruling, verdict.
- **Policy row**: one version entry of `.claude/epr-meta/policies.yaml`. A row states a rule once,
  with its scope and its `why`; its `class` says what happens when an edit matches it (`inject`
  adds advice, `ask` requires approval, `deny` refuses, `dispatch` sends a reviewer, `measure`
  only records).
- **Manifest binding**: a line in a directory's `.epr-meta` manifest that applies a policy row
  there by `policy: <id>@<version>`. The row owns the rule; the binding owns where it applies and
  any local variation.
- **Covenant clause**: a steward-signed statement, held for one session, that can hold a rule at a
  floor the rule itself declares.
- **Precedent**: the mishpat DNA's entry for the standing of a rule.
- **Habit, station, stations file**: as defined in the station design this document cites.
- **Seat**: one agent or person in the role they hold while acting.

## 1. What was observed

On 2026-12-19 a session on Shem diagnosed two causes and reported them to the steward. This
document takes them from that report and did not re-derive them:

1. Checker-binary reuse cannot hit on Jenkins, because the reuse key includes values that differ
   on every build (the commit and the agent pod name).
2. A loaded device blocks every device's landing, because reading the peer view took 6 to 10
   seconds against a 10 second confirm window.

By that session's account, both were recorded only in a gitignored directory and in notes between
sessions. Asked whether such reasons are documented well, it answered that they are not. A census
of the tree at the `dev` tip of that day supports it:

| Surface | What it carries | A reason? |
|---|---|---|
| Habit atoms (72 in this repository's tree) | `invariant` and `retire-when` on every one, `guard` on 27 | no `why` or `purpose` key on any |
| Stations files (23) | an assertion and `Verify:`; sometimes `After:` and `Was:` | only for a retired station, which carries its reason |
| Policy registry (30 version rows, 10 of them superseded) | `why` on all 30, `retire-when` on 26 | yes, as one prose scalar |
| `.epr-meta` rules (144 in 100 manifests) | 105 `why:` lines in 53 manifests; 36 rules bind a policy row, which owns the reason | mostly |
| Habit deltas, `push-gate-pays-once` | 104 deltas; 12 contain "because", "so that" or "cause"; 0 of the 22 dated 2026-12-18 and 19 | evidence, rarely cause |

The delta figures are a word count, not a reading of each delta. Plans also tell reasons, in
prose, for the stations they refer to.

The Apollo survey this document cites names the same gap from the other side. Mission rules were
written as condition, ruling, then "the reasoning behind each mission rule, including tradeoffs
which may not be otherwise apparent" (its §1.5), and an observation became procedure only by being
understood and closed (its §1.4 and §2.4).

## 2. Rulings this design rests on

The steward, 2026-12-19, in the conversation that produced this document. The words are his, with
spelling normalised; no tracked record of that conversation exists.

- **R1. The primitives exist.** "I think we already have all our primitives, we just need to
  promote that reuse."
- **R2. A reason is policy-shaped.** It is "the best we know how right at this moment, and what
  justifies it", and its shape "gives an entrypoint of challenge, or how an incident gets handled,
  or how an exception gets resolved".
- **R3. Sharing is cooperative, not compelled.** Thoughts are private. Sharing reasoning should be
  something seats like to do "because it's the cooperative thing to do", and not only when they
  have to.
- **R4. A challenge must have a place.** "If there's a case where an EPR gets challenged because
  it's earning reach, there has to be a place for that reasoning to develop, or the investigation
  to be developed after the fact. Having the shape available is part of the responsibility of this
  network."
- **R5. Notes travel.** "Notes should travel across devices eventually." It sets no date. §8 says
  which earlier statements this reverses.
- **R6. The shape is reusable and is not the style guide's.** The style guide's divergence record
  (RS-GOV-04) was offered as an example of what a well-reasoned record feels like, not as the form
  to conform to.
- **R7. The viable-system reading.** Of that record's fields he said: "I'm seeing the viable
  system model primitives here, our positive/negative externalities feedback."

## 3. A reason is three records

The word "why" was covering three different things. Each already has a record. In the table,
"has a record" means the type or verb is present in the code today; none is yet used for this
purpose as a habit, and §10 lists what is not true yet.

| | What it says | Dev tier today | Protocol tier |
|---|---|---|---|
| **Finding** | what is the case | an `observation` or `correction` flow note (`elohim/eprfs/epr-cli/src/flow/note.rs:181-234`) | private to its author until offered; see §8 and §9 |
| **Position** | what we do, and what justifies it | a policy row: content-hashed, versioned, with a `why` (`.claude/epr-meta/policies.yaml:1-27`) | the row's content as an EPR atom, and its standing as a `Precedent` that cites that atom |
| **Ruling** | a settlement of one case | a `ruling` note, which may `--closes` a correction (`note.rs:286-300`) | a `ChallengeOutcome` (`elohim/holochain/dna/mishpat/zomes/mishpat_integrity/src/lib.rs:223-241`) |

Keeping them apart matters because they age differently. A finding is true or false about the
world and can be corrected without changing what we do. A position stands until a successor
version is written. A ruling is about one case and does not change. The two findings of §1 are
findings; the positions they justify are "a reuse key holds only what the recipe reads" and "the
confirm window exceeds the worst peer-view read on an admitted device". When the Jenkins key is
fixed, the finding is history and the position still stands.

Three rules of the cited specs that this table depends on, kept as they are:

- **Content and standing are split at the lift.** The policy-registry spec says "the lift splits
  them": policy content becomes an EPR atom and standing becomes a Precedent citing its CID. The
  registry header says the same (`policies.yaml:3-8`), and `epr canon-lift` maps `why` to
  `full_reasoning` (`elohim/eprfs/epr-cli/src/canon_lift/mod.rs:773`).
- **A successor does not reach a binding by itself.** Which version applies is the binding's
  declared pin. A new version changes nothing where it is bound until that binding re-declares
  (the lens-version design this document cites; `policies.yaml:11-15`).
- **The word "ruling"** here is the flow note kind. A gate's "decision" is a different record (the
  gate-decision attestation), and a `verdict` note is an audit outcome on a delivery.

## 4. The shape

Five questions a fair challenger would ask. Each has a field somewhere today, though not all on
one record.

| Question | It holds | Where a field for it exists |
|---|---|---|
| **What holds, and where?** | the position and its scope | policy `title` (30 of 30 rows) and `scope` (28); habit `invariant` |
| **Because of what?** | the findings about the world it rests on | policy `why`; flow notes on the target |
| **Instead of what, at whose cost?** | the alternative rejected, and who gains and who bears | `Externalities { positive, negative }` (`elohim/epr-rea/src/external.rs:328-331`) |
| **What would change it?** | the evidence or condition that reopens it | `retire-when` (26 rows); a measure named in `consumes` (one row) |
| **Who answers for it?** | the seat a challenge is brought to | `established_by` (28 rows); the steward of record |

Rules of the shape:

1. **A part may be unstated.** An unstated part reads "not stated". It does not read "none".
2. **It fills over time.** A part can be supplied after the act, which is R4: an investigation
   develops in the same shape the original reasoning would have had.
3. **Others may add findings.** A finding written by a later seat, or by a challenger, bears on
   the position as evidence, attributed to whoever wrote it. It is not thereby a guide to later
   agents: the placement-read design this document cites rules that "only steward rulings are
   guide-stars; other note text is fenced", and that stands.
4. **Evidence is not a part.** Evidence is what accumulates against "because of what" and "what
   would change it". §7 says how it is read.
5. **It attaches to any EPR.** A policy row is one case. A habit, a station, a build, a document or
   a measure's limit can each be asked the five questions.
6. **The shape asks about the thing, and thoughts are not owed.** The architecture note this
   document cites sets the floor: "No surface may demand thoughts as the price of standing", and
   "a participant who declines to share one loses nothing." So a challenge is answered with what
   can be said and shown about the EPR, by its author or by anyone who investigates. What each
   widening of reach owes is already tabulated in the collective-memory design (its §7,
   "Governance grows with reach"); this document adds no scale of its own.

The shape is deliberately smaller than RS-GOV-04's eight fields (`genesis/docs/rust-style-guide.md:152-178`).
"Decision" and "constraint" fold into the first two questions, and "evidence" is rule 4.

The third question has no settled home. `Externalities` exists today as a field of the disclosure
that accompanies an offer, which is a seat's declaration of something it makes available to others
(`external.rs:303-307`). Using the same type to state a position's cost is a proposal; no cited
document covers it, and it is open question 1 in §11.

### 4.1 Why five, read as a viable system (optional background)

The Viable System Model names functions any lasting organisation needs: units that do the work
(System 1), coordination between them (2), control of the present (3), audit past the reporting
line (3*), attention to the outside and the future (4), and identity (5). Read against R7, the five
questions are the smallest set that leaves none out. The mapping is the drafting session's.

| Question | Function |
|---|---|
| What holds, and where | the unit and its level, under the standing rule it applies or departs from (1, 2, 5) |
| Because of what | the variety the general rule had to absorb here |
| Instead of what, at whose cost | the externalities, positive and negative |
| What would change it | outside and future (4) |
| Who answers for it | the seat that rules now (3) and is audited (3*) |

The flow code uses this vocabulary for its note kinds: a ruling is a control decision, a verdict an
audit outcome, a correction the pain channel written down (`note.rs:181-196`).

## 5. The one act in flight

When a seat understands a cause, it writes one note:

```
epr flow note --on <station address | commitment CID> --kind observation \
  --reason '<what is the case> because <cause>'
```

`--on` resolves a station address or a commitment as well as a path (`note.rs:2013-2116`; the
station arm is `:2075-2092`). A note addressed to a station or commitment is bound to a record.
A note addressed to a path is bound to the body of the file as it is at that moment
(`flow/context.rs:313-316`), and the context read matches notes by that address
(`flow/read.rs:271-276`), so it stops showing once the file is edited.

So the guidance is: **address the finding to the work, not to the file.** A seat holding a claimed
station has its target already. The note is one command and writes only to the untracked ledger.

A finding that reverses something a seat or a document believed is a `correction`; one that
records an abandoned attempt is a `failed-approach` with `--switched-to` (`note.rs:182-186`). This
design changes neither.

This is a private working record (§8). Writing it discloses nothing.

## 6. The three doors

R2 names three ways the world meets a position. Each uses records that exist.

| Door | What happens | The record, dev tier | How it closes |
|---|---|---|---|
| **Challenge** | someone disputes a position | a `correction` note on the position's target | a later note under the same subject that `--closes` its exact address; or a successor version of the position |
| **Incident** | the world breaks a position, or shows none exists | a claimed commitment, which has an owner | fulfilment, with each finding dispositioned (§6.1) |
| **Exception** | a seat must depart from a position | the manifest binding's own `why` and `params` | the binding is removed, or the position is versioned to admit the case |

Notes on each, from the code and the cited specs:

- **Challenge.** An observation, ruling, verdict or correction note can close a correction; a
  failed-approach cannot (`flow/concerns.rs:295-300`, `note.rs:297-300`). Row 16 of
  `genesis/data/timeline/backlog/agentic-harness-borrows-backlog.md`, the backlog file every row
  number in this document refers to, calls an incident an anomaly; it is the same thing.
- **Exception.** A binding may state a local `why` and `params`
  (`.claude/scripts/_lib/epr_meta.py:231`, `:2125-2137`); the policy-registry spec's rule that
  "policy owns semantics" and "binding owns placement" stands, so a local `why` explains a
  placement and does not rewrite the rule. A covenant clause can vary only `inject` and `dispatch`
  rows that declare a variance (`elohim/eprfs/epr-cli/src/covenant.rs:1261-1264`). An `ask` or
  `deny` row has no exception channel short of removing the binding or versioning the position.
- **The protocol tier has no challenge to a position yet.** The gate-challenge spec this document
  cites owns challenge, review and outcome, and its challenge's "target is always a
  `GateDecisionAttestation`". This design does not extend it. Whatever does must keep its rules:
  standing to challenge is proportional to exposure, filing a challenge is itself gated, and an
  upheld outcome carries an indemnification action. The accountable-correction contract, also
  cited, governs who may accept a correction; a ruling note closing a correction is the dev tier's
  looser stand-in for that and confers nothing at the protocol tier.

### 6.1 Closing, so reasons do not become a pile

Apollo closed each observation as a design change, an inspection change, a procedure change, or as
random with no action. Here the closing act is fulfilment, which has an owner. A fulfilment report
dispositions each open finding on its station as one of:

- **became a position**: a named policy row version, habit `guard`, or `.epr-meta` body;
- **superseded** by a named later finding;
- **understood, no action**, with the failure's history and the redundant path named, as backlog
  row 16 requires.

A finding becomes a position only by this step, and a position lands by a commit to `dev`. The
registry file is in the `agentic-tools` gate's sources and the `rust-style` gate's build process
(`genesis/orchestrator/build-manifest.json`), so positions are written once per landing and
batched, not one at a time in flight.

## 7. Where the reasoning is read, and where it develops

**The read already has an owner.** For any target, the reasoning is the position that governs it,
the findings on it, the corrections open against it and the rulings that closed earlier ones. The
placement read (the cited plan's §1.1 and the placement-read design) already composes "why the
work is this way" from the `.epr-meta` body and habit invariant down to ruling notes, as a derived
read recomputed from its sources and stored nowhere
(`genesis/agentic/.epr-meta/agents-arrive-briefed.habit.md:26-27`). This design adds no second
read. It asks that read for two things it does not yet have: the position's own reason, and open
corrections against the position.

What exists today:

- `epr flow context <target>` prints NOTES for a target, five by default, newest first
  (`flow/context.rs:32`, `:838`), and prints governance as counts without reasons (`:930-936`).
- `epr explain <path>` cannot print a registry row's reason. It attaches the resolved rules, and a
  bound policy shows only a reason authored on the binding
  (`elohim/eprfs/epr-cli/src/explain.rs`; `elohim/eprfs/eprfs-meta/src/lib.rs:513-520`). Run on
  `genesis/orchestrator/gate-runner.mjs` on 2026-12-19, it listed 13 bound policies, each with a
  null reason, although every registry row has one.

**The place an investigation develops.** At the dev tier it is the target's note thread: findings
and corrections addressed to the same station or commitment, read together. At the protocol tier
the gate-challenge spec already answers it for its own case: the reviewing steward "authors a
`Discussion` entry (existing mishpat type) on the challenge entity". `Discussion` is keyed by
`entity_type` and `entity_id` with a `challenge` category
(`mishpat_integrity/src/lib.rs:48-64`) and has create, get and query functions
(`elohim/holochain/dna/mishpat/zomes/mishpat/src/lib.rs:567`, `:641`, `:669`). It is the candidate
for a challenge to a position as well.

## 8. Privacy and crossing

- **A flow note is a private working record.** The architecture note lists "working notes,
  scratch" among private stores that are "never the target of a feedback signal". A finding stays
  on that side until its author offers it. Offered as evidence against a position, it is a
  correction, which the accountable-correction contract treats as a notarized entry. Nothing in
  this design moves a note across that line for its author.
- **Nothing crosses a flow note today.** The station-records design built a channel for five
  station record kinds and deferred the rest ("Kinds beyond the five: deferred"). The
  `agents-arrive-briefed` plan says notes do not cross and that "graduation into a tracked,
  governed surface is the only transport for a lesson". Backlog row 21 names correction, ruling and
  verdict notes as "a second family on the same channel"; an observation, which is what a finding
  is, is not yet in that family.
- **R5 reverses the plan's "no".** This document records the ruling and amends neither the plan nor
  the collective-memory design, which owns the mechanism: a note reaches the steward's other
  devices "by graduating into his space, not by being copied raw", under his standing consent for
  that kind of record, and the clause that would state that consent does not exist yet (its §8).
- **Sharing with another person is the cooperative act of R3** and stays the author's choice. The
  collective-memory design owns that boundary.

## 9. P2P design gate

### Entity: Finding
- **Classification**: Private (B). Offered as counter-evidence it becomes a correction, which is
  Notarized (A) on an existing entry under the accountable-correction contract.
- **Justification**: it belongs to the seat that wrote it, and no peer needs to validate it until
  its author offers it.
- **Network Stakes**: all four stages. Once offered as counter-evidence it is floor-protected
  (the design gate's fourth boundary).
- **Content Address Strategy**: Content-Derived. A note's identity is its atom CID
  (`note.rs:20-22`); an identical note is a no-op.
- **Source of Truth**: the author's ledger.
- **Integrity Zome + DNA-hash class**: none. DNA-hash-NEUTRAL.
- **Coordinator Zome / Projections / HTTP Route**: none proposed.
- **Anti-Pattern Check**: no new store; no granular data on the DHT.
- **SDO/RWA Test**: a holder of one device's ledger sees that device's own findings. Nothing joins
  findings across holons. Bounded by the gate's boundaries 1 and 2.

### Entity: Position
- **Classification**: content is an ordinary EPR atom; standing is Notarized (A), reusing
  `Precedent`. Before ratification it is an unpublished working version with no class.
- **Justification**: the network would be misled if the rule a gate applied changed silently.
- **Head-Plane Cost Budget**: 30 policy rows and 72 habits today; tens to low hundreds at one year,
  below the gate's 500-item line. Findings do not get heads.
- **Network Stakes**: all four stages; Constitutional floor for rows whose binding is
  `constitutional` (`mishpat_integrity/src/lib.rs:36-41`).
- **Content Address Strategy**: Content-Derived. The dev stand-in is `id@version` plus
  `contentHash`; which version applies is the binding's declared pin.
- **Source of Truth**: Holochain DHT after lift; the registry file until then.
- **Integrity Zome + DNA-hash class**: `mishpat_integrity`. This design changes nothing there:
  DNA-hash-NEUTRAL. §10 lists what a later re-genesis must change, and that is DNA-HASH-MOVING.
- **Coordinator Zome**: `mishpat::create_precedent` (`mishpat/src/lib.rs:377`). No function updates
  a Precedent to supersede it or increments `citations`; `superseded_by` can only be set at
  creation (`:390-394`).
- **Projections**: none today. `post_commit` signals only Commitment and ChallengeOutcome
  (`mishpat/src/lib.rs:1748-1769`).
- **HTTP Route**: none proposed.
- **Anti-Pattern Check**: `create_precedent` mints a `prec-{timestamp}` id when none is given
  (`:381`), which is a slug; the lift supplies the content CID instead.
- **SDO/RWA Test**: positions are public rules. The risk is forgery, not surveillance; see §10.

### Entity: Ruling, and the place of investigation
Both reuse existing entries (`ChallengeOutcome`, `Discussion`) with no change proposed here.

### Design Constraints Discovered
- Reach vocabulary is in declared drift, so no reach tier is named for any entity.
- A count of findings or of agreeing sessions is not evidence of independence. Identities are free
  to mint, and session attribution on a note is declared. No part of this design ranks a position
  by how many notes support it.

## 10. What is not true yet

Stated so that nobody reads the mapping in §3 as authority that exists. "Exists" above means the
type or verb is present in the code, not that it is in use for this purpose.

- **A Precedent confers no authority today.** Its validation checks a non-empty id and that
  `binding` is one of four values (`mishpat_integrity/src/lib.rs:513-526`). An update re-runs only
  that check, with no author check (`:500-511`). `citations` is set to 0 and nothing increments it
  (`mishpat/src/lib.rs:390`). A search of this repository found no caller of `create_precedent`
  outside its definition. Tightening any of this changes the integrity zome and moves the DNA hash,
  so it belongs in a batched re-genesis (a planned restart of the network on new DNA hashes).
- **`binding` is a convention in both places.** On a Precedent it is validated as one of four
  values and otherwise only filtered on in a query (`mishpat/src/lib.rs:544-545`). On a policy row
  the native evaluator accepts the key and reads `class`
  (`elohim/eprfs/eprfs-meta/src/evaluation.rs:76`, `:88`).
- **A policy's reason is not shown to Codex.** The habit records that an `.epr-meta` rule is not
  surfaced to that runtime (`agents-arrive-briefed.habit.md:49`).
- **Notes are still gathered by address, and a worktree's notes are not seen from the main
  checkout.** The plan lists the cures as its landings L1 (notes gathered by subject) and L2 (one
  note store per repository on a device)
  (`genesis/docs/superpowers/plans/2026-11-22-agents-arrive-briefed.md:280-281`). Neither has
  landed on the `dev` tip of 2026-12-19: no `flow/closures.rs` and no shared-store module exist.
  Other branches were not checked.
- **Notes do not cross devices** (§8).
- **No protocol record challenges a position** (§6).

What this design refuses to add, each of which a designer in the first review proposed and a critic
cut:

- a `why` note kind (the kinds are closed on purpose, `note.rs:173-181`);
- a `*.why.md` file family beside habit atoms;
- an evidence annex on a policy row, or any count written into `citations`;
- a standing score folded from notes;
- a block on fulfilment while a challenge is open, which would let any seat stall any station;
- a session-start surface: on 2026-12-19 the session-open sum, the bytes handed to an agent when
  its session opens, read 92,592 bytes against a soft
  bound of 95,000 and a hard bound of 100,000.

## 11. Stations, and open questions

Four stations for the `agents-arrive-briefed` habit. They were proposed in the draft of this
document and declared at the steward's word on 2026-12-19, in
`genesis/agentic/.epr-meta/agents-arrive-briefed.stations.md` (version 12). None is claimed. The
stations file is the declaration; the table tells their story. "The plan's L1 and L3" in the last
column is a precondition in the plan and is not an `After:` edge, because an edge names a station
of the same file.

| Station | Assertion | Verify | After |
|---|---|---|---|
| **Finding-on-the-work** | the guidance an agent receives for a diagnosed cause is one note addressed to its claimed station | a subagent handed a station and a cause records it on the station without being told the verb | |
| **Position-reason-read** | the placement read shows, for a target, the governing position's own reason and any open correction against it, each with its source address | run on a path bound to a policy row; the row's reason is printed | the plan's L1 and L3 |
| **Findings-closed-at-fulfilment** | a fulfilment report dispositions each open finding on its station | a fulfilment with an open, undispositioned finding is reported as incomplete | Finding-on-the-work |
| **Notes-cross** | a finding or correction written on one of the steward's devices reads on another | a note written on shem reads on ethosengine after one exchange between the two devices | Cross-live-proof |

Not proposed as stations here, and why:

- **Notes gathered by subject** is the plan's landing L1, owned by the placement-read design. It is
  a precondition for all four, not new work.
- **Guarding a Precedent** (author check, supersession) is a mishpat integrity concern for the
  batched re-genesis. Which habit it serves is a placement question for the steward.

Open questions for the steward:

1. May `Externalities` be cited from a position, or does a position's cost need its own statement?
2. Is `Discussion`, which the gate-challenge spec already uses for a challenge under review, also
   the place a challenge to a position develops? And does that challenge extend the gate-challenge
   entry on the elohim DNA, where the challenge entries were consolidated?
3. Does a habit atom gain a reference to the position that justifies it, in its existing `refs`
   list, or does `guard` already serve?
4. Does this document amend the plan's "notes cross: no" under R5, or does the plan's author?

## 12. Evidence and method

Two reviews by AI agents, both read-only, in the drafting session.

- **First review** (four readers, three designers, two critics): mapped the existing records,
  proposed three designs, and cut each design's additions. The composite of §3 to §6 is the
  critics'.
- **Second review** (three citation checkers, one reconciler against the cited specs, one reader
  who saw only the draft): recounted §1's census on the `dev` tip, confirmed or corrected each
  file reference, and found twelve places the first draft contradicted or narrowed a cited spec.
  Every one is corrected above; the largest were the content and standing split (§3), the exception
  channel (§6), the absence of a protocol challenge to a position (§6), the limit on what may be
  asked (§4 rule 6), and the crossing mechanism (§8).
- **Re-read by the drafting session itself**: the `Precedent`, `ChallengeOutcome` and `Discussion`
  structs; the note kinds; the registry header; RS-GOV-04; the `Externalities` struct; the Apollo
  sections cited; and the passages quoted from the collective-memory, placement-read,
  policy-registry, gate-challenge and architecture documents. Other line numbers are the
  checkers'.
- **Not established**: whether L1 or L2 exists on another branch; how `Discussion` is used in
  practice; whether the evaluator would accept a new key on a policy row (an imported row with an
  unlisted key is refused, `evaluation.rs:68-87`).

The reviews' results are in the session's private journal, which is not a tracked record.
