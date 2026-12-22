---
id: "backlog-work-records-carry-comparable-times"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Work records carry times that can be compared, so any fold can be read as a series: when it happened, by whose clock, and which tree it was about"
slug: "work-records-carry-comparable-times"
written: "2026-12-22"
author: "claude-opus-5-6 (recording the operator's direction; input to a design pass)"
status: "open"
priority: "high"
relatedNodeIds:
  - "station-roll-up-read-design"
  - "backlog-brit-act-level-attribution-identity-chain"
  - "coupling-delay-observed-governed-primitive-design"
cites:
  - genesis/docs/superpowers/specs/2026-12-20-station-roll-up-read-design.md
  - genesis/docs/superpowers/specs/2026-06-09-coupling-delay-observed-governed-primitive-design.md
  - genesis/docs/content/elohim-protocol/architecture/2026-05-11-observation-event-layer-design.md
  - elohim/eprfs/epr-cli/src/flow/note.rs
  - elohim/epr-rea/src/actor.rs
  - elohim/epr-rea/src/model.rs
  - elohim/brit/brit-epr/src/elohim/attestation/build.rs
  - genesis/data/timeline/backlog/brit-act-level-attribution-identity-chain.md
tags: [valueflow, time, date-time, time-series, vsm, cybernetics, burndown, swimlane, attribution, cid, brit, avodah]
---

# Work records carry times that can be compared

## The direction

The operator, 2026-12-22: "a live-session (who took what lane), often looks like swim-lanes, swim
lanes' become a view over who delivered what in a valueflow (attribution). Honestly all our data
should have normalized DTMs so we can aggregate time-series for cybernetic and vsm feedback".

(DTM is read here as date-time.)

## What the records hold today

Read on 2026-12-22 from the ethosengine ledger (`.eprfs/status/flows.jsonl`, 49,522 records):

- **An event's main time is not when it happened.** `occurredAt` is the author date of a commit. Over
  4,256 gate verdicts that also carry `observedAt`, the middle gap is 24 minutes; for 1,018 it is over
  an hour, and the largest is 23 hours.
- **The real time is there for about two thirds.** 22,658 of 34,791 events carry `at` or `observedAt`
  in a side slot. The rest have only the commit's date, and 83 have an empty one.
- **It is written in several ways.** `at` is decimal seconds since 1970; `observedAt` is ISO text, with
  and without fractions, ending in `Z` or `+00:00`.
- **Claims have no time of their own.** They carry `valid_from`, which is also a commit's date. So "how
  long from claim to acceptance" cannot be read reliably.
- **Nothing says when a sibling's record was made**, once it has crossed.
- **A re-execution record has the wrong day and no true time.** The first enrichment of a real landing
  (`bafyreiftphist3hu6otae7ywd5luvempvg7y4h5wlmqiaog6b7pmfbvony`, for a7863dbea) was made on 2026-12-22
  and says 2026-12-18. `epr flow enrich` dates it by the HEAD of the checkout that holds the ledger
  (`enrich.rs:466`), here a main checkout four days old, and it has no `observedAt`. A verdict does.
  Smallest fix: give an enrichment `observedAt` too. A review from shem confirmed the cause.

## Why it is so, and what must be kept

The commit date is deliberate (`note.rs`, "Dating"). A record's address is computed from its contents,
so the same act written twice is one record. A clock reading taken on each write would make it two.
Dating by the commit also says which tree the act was about. That is true and useful. It is a different
fact from when it happened, and one field cannot carry both.

## What to build on: our own primitives, before git's

The operator, on the first draft: "remember brit/cidv1 we have richer attributive primitives than git
out-of-the-box, that's foundational to our network integrity". The first draft leaned on commits and
their dates. In plain git, a commit gives an author's name as text, a date anyone can set, and trailers
that are only text. The protocol already has, in code:

| Question | The primitive | What it adds |
|---|---|---|
| What was it about? | A content address (CIDv1) for any atom: a file, a tree, a result, a promise | The bytes prove themselves, anywhere, with no repository and no host |
| Who did it? | `ActorClaim`: role, model, session, the package it ran from, its collective | A run, not a name in a text field |
| For whom, answering to whom? | The act's provider and receiver, and its `steward:` slot | An agent's act keeps the person who answers for it |
| Under what promise? | `fulfills` and `satisfies`, as addresses | The act is tied to the exact promise, not to a ticket number |
| On whose word? | A brit build attestation: inputs, output, agent, `builtAt`, signature | Signed over its own contents, so a changed word breaks it |
| By what agreement? | A brit covenant clause | The steward's words, addressed and cited |

So the commit is one resource among many, and its date is a fact about that resource. Trailers and
blame lines are a rendering of these records for people and tools that read git. They are never the
source.

**What each does not prove.** An address proves the bytes, not who made them. An `ActorClaim` is a
claim. A signature proves which key signed, and is worth as much as the binding of that key to a device
and a person. A signed time is that device's word for the time.

## Proposed shape

`ActorClaim` has already met this problem and solved it (`elohim/epr-rea/src/actor.rs`). Its `claimedAt`
dates the tree the claim was made against. A second, optional field holds the wall-clock instant the
claim was recorded, supplied by the caller, and a claim made before that field existed keeps its
address. Extend that pattern to the acts that lack it, and invent no other:

1. **What it was about**: the resource's address. For an act on a tree, today's date stays, named as
   the tree's.
2. **When it was recorded, by whose clock**: the same optional field as `ActorClaim`, on promises and
   events, in one format (UTC, ISO 8601, milliseconds). It is taken once and carried through retries, so
   a repeated write stays one record. The clock is that of the device the act was made on, named with
   the time. Where a signed attestation exists, its own time stands and is not copied.
3. **When this device received it**: local only, never part of the record or its address.

Old records keep what they have, at the addresses they have. A reader shows a tree-dated act as "date
of the tree", never as the time of the act, and an unknown time stays unknown.

## Honest limits

- **Two devices' clocks disagree.** A duration measured on one device can be trusted; one that starts on
  one device and ends on another is an estimate and must say so. The coupling-delay design already
  separates these cases.
- **A time is a claim by the device that wrote it.** Order that matters, such as who landed first, is
  settled by the links between records and not by the clock.

## What it makes readable

These are examples, used to test whether the time is good enough. They are sketches and not the
requirement: the requirement is a time any fold can read, for views no one has drawn yet.

- **Swimlanes**: one lane for each session, person or device; each bar runs from claim to finish, then
  to review and acceptance; a hand-over crosses lanes. The attribution is in the records already; what
  is missing is the length of the bars. The lane credits who claimed, did, reviewed and accepted, and
  not only whoever finished.
- **Burndown and flow**: how much is open each day, and how much was added.
- **Feedback on the system itself**: how long work waits for a review, a landing slot or an acceptance;
  how long from a red to its fix; whether a delay is growing. A regulator needs the delay, not only
  the state.

**Boundary.** These series describe the work and its waits. They are not a score of a person's speed or
attention; the October 13 design excludes productivity surveillance. Lanes show who contributed. Any
series grouped by person is that person's to see and share.

## First slice

Settle the names and one format. Write "when it happened" on claims, fulfilments, reviews and
acceptances only, taken once per act. Carry it across devices with the record. Then read one plan's
work from it in two quite different ways, to show that the time serves neither one in particular. This changes the contents of records, so `p2p-design-gate` comes first, with the
question of whether a time belongs inside the record's address. `ActorClaim` already answers yes for
identity claims.

**Done when** a claim made on one device and accepted on another shows both times in one format with
their devices, repeating either write adds no record, and one fold gives the median wait from finished
to accepted, saying how many acts had no usable time.
