---
id: "backlog-reading-list-what-the-blanks-taught"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "What finishing 48 blank reading-list pages taught us: six faults in the product and eleven questions we cannot answer yet"
slug: "2026-12-31-reading-list-what-the-blanks-taught"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "open"
priority: "medium"
area: "qahal, lamad, canon"
domain: "protocol"
relatedNodeIds:
  - "backlog-economic-records-have-no-private-form"
  - "backlog-founding-documents-open-blanks"
cites:
  - genesis/data/timeline/backlog/qahal-governance-dimension-gap-ledger.md
  - genesis/data/timeline/backlog/economic-records-have-no-private-form.md
  - genesis/docs/content/elohim-protocol/architecture/MAP.md
tags: [learning, reading-list, governance, challenges, statements, comments, open-questions]
---

# What the blanks taught us

**Steward's word, 2026-12-31:** "where we have placeholders, think about resolving them in such a way
that we learn something, rather than just clearing them out."

Forty-eight reading-list pages each asked a real question that nobody had answered. Each now has an
invented scene, an honest account of what we could do about it today, and the question left over. To
write the middle part, every claim was checked against code, tests and stories. This file keeps what
that turned up. The pages are under `genesis/docs/content/elohim-protocol/*/`.

Everything below was found by reading. No test was run to reproduce a fault. When one is fixed, search
the pages for the sentence that says it does not work, and change it.

## Faults: a person is shown something that does not happen

### Row 1 — An objection to a guardian's decision is answered "filed" and then thrown away

`handle_file_appeal` in `elohim/elohim-storage/src/api/stewardship.rs` checks the fields, replies
"Appeal for grant … filed", and stores nothing. This is the worst of the six: the person it fails is
the one under someone else's authority, and they are told it worked. Until it is real it should refuse.

### Row 2 — Only the person who first complained can appeal

The appeal route in `elohim/elohim-storage/src/api/governance.rs` always stores the original
challenger as the appellant, whoever sent it. The other side cannot ask for a second look in their own
name, and the record says something untrue about who did.

### Row 3 — Nobody can vote on a proposal

A button turns shared statements into a proposal saved as `open`. The group page asks only for
`active` ones (`feedback-mechanism-gateway.component.ts:372`), so it never appears. The ballot itself,
`app-psephos-ballot`, is used in `psephos-ballot-wrapper.component.ts` without being imported, and a
custom-elements schema hides the error.

### Row 4 — The page for shared statements has no way in

Its only link waits for responses on the group's page. That page takes none, because nothing calls
`create_governance_state` (`elohim-storage/src/db/governance.rs`). The page itself works by address.
Eleven of the 48 pages wanted to point people to it, more than to any other part of the product.

**Outcome, 2026-12-31 (frontend sweep; tested in the browser code, not against a live write).** A group's
page now has a link, "Where people agree", as soon as the group has loaded. The storage service has the
page's five read and write addresses and declares each of them, so a doorway forwards them. The old
condition could never be met through a doorway: the two addresses it asked
(`/api/v1/governance/{type}/{id}/mechanism` and `/accumulation`) are handled but not declared, and answer
404 (`ci-governance-mechanism-accumulation-routes-not-in-manifest`). The link to a group's challenges was
hidden by the same failure and is now always there. The button that offered to put shared statements to a
vote now keeps them as a proposal and says that nobody can vote on it yet (row 3 is unchanged). Ten
reading pages were corrected, nine for this row. **Still open:** anyone can read the page, not only
members.

### Row 5 — The comment box on a lesson keeps nothing

`elohim-gate-feedback-trigger` announces what was typed, and `lesson-view` has no listener for it.

**Outcome, 2026-12-31 (frontend sweep; tested in the browser code, not against a live write).** The box
is gone from the lesson. In its place "Raise a concern" opens the governance part of the record's own page,
which asks a visitor to sign in first and says, before anyone writes, what becomes of the words. It says
a concern was recorded only once the server accepts it, and keeps the words in the dialog when it does not. **Still open:** the server stores feedback, flags and
reports with the writer's account id, answers anyone who asks for them, tells nobody, and no page shows
them. A challenge is listed on the record's page, and nobody is told of that either.

### Row 6 — A statement shown without a name still sends the writer's account to every reader

`StatementView` carries `human_id` (`elohim-storage/src/views_convert/qahal.rs`). Someone who reads
"no name shown" as "nobody can tell" is wrong, and the cost falls on whoever most needed it.

**Outcome, 2026-12-31 (frontend sweep).** The page now says, above the place to write or answer, that
no names are shown but every reader is sent the writer's account id. The answers carry the id too.
**Still open:** the server still sends it. Stop sending it to readers, or show the name.

## Questions the scenes left open

Each needs a ruling or a design before anyone can build. The page named holds the scene.

### Row 7 — Where can a concern be written so the people it is about can read it and cannot remove it?

A miner's gas alarm that the company's own log never recorded. A challenge today is kept on one
machine, which may be the employer's. (`integrity_institute`, `forward_labs`)

### Row 8 — How does someone speak safely, and still be checked?

A tenant phoning in about a bribed inspector; a garment worker whose name on a complaint would point
her out. We have no way to show "I work there" without showing who. (`home_2021_edemocracy_network`,
`sustainable_shopping`, `democracy_earth_foundation`)

### Row 9 — When a record of need would itself do harm, what do we record?

A battery bill, a list of kindnesses on a refrigerator, a payment made in confidence. Our giving
records are open to other households' machines, so the right advice today is to leave these out. How
large must a group be before "someone relied on this" protects anybody? (`powerledger`,
`our_philosophy`, `open_collective`; see `economic-records-have-no-private-form`)

### Row 10 — Do we credit the household or the person?

A thirteen-year-old sharpens the shared mower and her father is thanked. We count some things by
household and others by person and have never said who chooses. (`commons_engine`)

### Row 11 — How does the reason for a rule travel with the rule?

"Not Alder. We promised." Nobody left knows what, or to whom. We can keep the file alive after its
authors leave; we cannot hand over a duty or keep a reason beside it. (`transitiontowns`,
`humane_by_design`)

### Row 12 — How do we tell an objection that was answered from one that was worn down?

The second door is still painted shut and the notes read "objection resolved". Nothing here would tie a
reworded proposal to the objection behind it. (`sociocracy`, `ethelo`)

### Row 13 — Who is missing from the room, and who writes that down before the vote?

Our rule for shared statements stops a large majority carrying one alone. It cannot see people who were
never invited, or a child who has given up on the road. (`international_idea`, `not_just_bikes`,
`design_justice_network`)

### Row 14 — What do we owe people before our own rules change?

In our household test one person approved an update and the other machines took it up; nobody else was
asked. We tell councils to give notice and give none ourselves. (`blockchaingov`,
`design_justice_network`)

### Row 15 — What should a disputed record say to the next reader, and to those who already acted on it?

The pear trees next door were planted on the strength of a record that was wrong. A challenge here is
not shown to anyone who relied on the thing challenged. (`about_71dz7IZU`, `ground_news`)

### Row 16 — How can a claim carry the assumption it leans on?

Two people quote the same table correctly and disagree. We can prove they hold the same report. The
sentence that limits a figure does not travel with it. (`climate_town`, `solutions_ecochain`)

### Row 17 — When is the careful choice too slow to be a choice?

Six weeks of paperwork against one tick, and an inhaler that runs out in two. Should a yes given in a
hurry expire by itself? (`wij_willen_het_internet_terug_publicspaces`)

## Limits of this pass

The remaining open questions stay on their own pages. Two sources could not be opened: the Google
Podcasts address for `future_thinkers` is dead, and its page says so. An earlier question about how a
saved lesson should state its own age was displaced by a better scene and is on no page now.

## Closes when

Rows 1 to 6 are each fixed or made to refuse honestly, with the pages that mention them corrected; and
rows 7 to 17 have each graduated to a design, a story or a ruling, or been declined by the steward.
