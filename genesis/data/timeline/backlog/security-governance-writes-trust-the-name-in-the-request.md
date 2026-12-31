---
id: "backlog-security-governance-writes-trust-the-name-in-the-request"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Governance writes store whoever the request says it is: a vote, challenge or statement can be made in another person's name"
slug: "security-governance-writes-trust-the-name-in-the-request"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "open"
priority: "high"
area: "elohim-storage, doorway"
domain: "protocol"
relatedNodeIds:
  - "backlog-security-browser-bundle-ships-doorway-api-key"
  - "backlog-reading-list-what-the-blanks-taught"
cites:
  - elohim/elohim-storage/src/api/governance.rs
  - genesis/data/timeline/backlog/2026-08-23-governance-ratification-single-write-capturable.md
  - elohim/holochain/dna/.epr-meta/one-human-one-vote.habit.md
tags: [security, governance, identity, votes, challenges]
---

# Who voted is whoever the request says voted

**Found by reading the source on 2026-12-31. Nothing was sent to a live server to prove it.**

`elohim/elohim-storage/src/api/governance.rs` takes the acting person from the JSON body:

- casting a vote stores `input.human_id`, and the vote's own id is built from it, so a second request
  naming the same person replaces that person's vote;
- filing a challenge stores `input.challenger_id`;
- statements, ranked votes and answers store `input.human_id` the same way.

I found no check in that file that compares the name with the session, and no step in the doorway that
replaces the name with the signed-in person before forwarding. The second half is a search that came up
empty, not a trace of a request; confirm it first.

If it holds, anyone who can write at all can vote as somebody else, change a vote already cast, or file a
challenge that appears to come from a neighbour. Together with
`2026-08-23-governance-ratification-single-write-capturable`, one request could pass a proposal in
another person's name.

The same shape was reported in `elohim/elohim-storage/src/api/presence.rs`: `begin_stewardship` and
`initiate_claim` take `stewardAgentId` and `claimingAgentId` from the body, and the handler does not compare
them with the caller. Those routes require a sign-in. Whether an earlier layer makes the comparison was not
established.

## Why it can wait, and for how long

No page can take a vote today, and nobody but the steward's household is hosted. Do this before a page
offers voting, and before hosting anyone else.

## Fix shape

The doorway or the storage node supplies the person from the verified session and refuses a body that
names someone else. A test signs in as one person, names another, and expects a refusal for each write.

## Closes when

That test exists for votes, ranked votes, challenges, statements and appeals, and passes.
