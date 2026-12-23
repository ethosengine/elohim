---
id: "backlog-economic-records-have-no-private-form"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "An intent or an economic event has no private form: what a family wants to sell is readable by its peers"
slug: "economic-records-have-no-private-form"
written: "2026-12-23"
author: "agent:claude-opus-5-6, while grounding an essay on errands"
status: "backlog"
priority: "high"
area: "protocol/dna-integrity"
domain: "shefa"
jobs: [elohim]
relatedNodeIds:
  - "habit:attention-witnessed-privately"
---

# Economic records have no private form

| # | Problem | Evidence | State |
|---|---|---|---|
| 1 | `Intent`, `Commitment` and `EconomicEvent` are ordinary shared entries. A person who records "I want to sell this piano" tells every peer that can read the DHT that their household is selling. | `elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs`: these variants carry no `#[entry_type(visibility = "private")]`; in that file only `AttentionTending` does. The Shefa page says such events "are designed to be encrypted and disclosed selectively" (`genesis/docs/content/elohim-protocol/shefa.md`). Read in code on 2026-12-23; no live record was inspected. | open |

**What it costs a person.** An errand is spoken once, for one purpose. Written into the shared record it
becomes a lasting fact about the family, which is the harm the protocol says it exists to avoid.

**Not a design.** Two questions come first, through the P2P design gate:

- Which of these records need a counterparty or a witness, and so cannot be wholly private? An
  accepted commitment has two parties; a wish has one.
- What does a witness need to see: the terms, a digest, or only that a promise exists?

A change of entry visibility is an integrity change, so it moves the DNA hash and belongs with the
next planned crossing. Until then, no surface should invite a person to record a private wish as an
`Intent`.
