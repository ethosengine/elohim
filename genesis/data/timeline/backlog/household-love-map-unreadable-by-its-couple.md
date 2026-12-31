---
id: "backlog-household-love-map-unreadable-by-its-couple"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Matthew and Jessica cannot read their own love map on the household: the intimate path has no steward recorded, so no one passes the intimate reach check"
slug: "household-love-map-unreadable-by-its-couple"
written: "2026-09-27"
author: "FCT v2 flight on the household mesh (steward: human:matthew)"
status: "open"
priority: "medium"
area: "elohim-storage/reach, genesis seed fixtures"
domain: "protocol"
jobs: [elohim-genesis]
relatedNodeIds:
  - "habit:reach-enforced-everywhere"
  - "backlog-security-content-head-route-bypasses-reach-gate"
tags: [reach, intimate-reach, love-map, household, fixtures, trustful-declared]
---
## Observed (household mesh, 2026-09-27)
`love-map-matthew-jessica` is seeded at intimate reach with `created_by = NULL`. After the read
routes gained a reach gate, anonymous readers are refused (correct). But reading as either member of
the couple also fails: `X-Agent-Cid: human-matthew-manager` or `human-jessica-spouse` answers
403 "No mutual intimate relationship with content steward", or "Reach authorization required" on a
peer where that human is not resolvable. With no steward on the row, there is no one to hold the
intimate relationship with.

## Why it matters
A love map exists to be read by the two people it maps. The reach gate now does its job against
everyone else; the fixture has to let the couple through, or the intimate tier has no positive path
anywhere on the household and every story that needs one can only prove refusals.

## Fix direction
Seed the love maps with their stewards (and the couple's consented intimate relationship) so the
positive path exists, then add the positive case to the reach-gate route tests (they currently use
`self` reach for the steward case because no mesh human can satisfy intimate).

## Update 2026-12-31: do not take the fix direction above as written

**Steward's word:** "that one is supposed to be a private path that's between matthew and jessica."

**Closed to visitors.** Read signed out on alpha.elohim.host and elohim.host: neither lists the path,
and asking for it by id answers 403 `requiredReach: intimate`. Signed in as Adam it is not listed
either. Not tested: any member of the couple, or their family.

**Recording the couple as stewards would let two more people in.** The `intimate` arm of
`authorize_reach_for_human` (`elohim-storage/src/epr_service.rs`) admits anyone who has a consented
`intimate` relationship with *a steward* of the content. In `genesis/data/humans/humans.json` James
and Susan each have an `intimate` relationship with Matthew. With Matthew as a steward, and those
relationships consented, both would pass. The story in
`genesis/a2o/features/lms/intimate-reach-household.feature` says James must be refused; it avoids the
problem by assuming he has no such relationship, which the cast data contradicts.

The same arm never asks whether the reader is a steward, so a sole steward cannot read their own
intimate content.

**The path already names its two people, and nothing on the server reads it.** The seed file carries
`participantIds`; `buildPathInput` (`genesis/seeder/src/content-input.ts`) drops it, and no code in
`elohim-storage` looks for it. `seed-stewardship.ts` reads `stewardedBy` from content files only, not
path files, and otherwise falls back to Matthew alone as steward, which is the case that admits James
and Susan and refuses Matthew.

**What the rule has to be.** For content shared between named people, the reader must be one of them.
A close relationship with one of them is not enough. That needs the participants to be part of the
signed record, not a field the serving node can be told, so it goes through the P2P design gate first.

**Closes when** Matthew and Jessica each open the path, and James, Susan, Adam and a visitor are each
refused, with James's and Susan's `intimate` relationships present.
