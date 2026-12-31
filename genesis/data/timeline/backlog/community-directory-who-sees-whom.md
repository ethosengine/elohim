---
id: "backlog-community-directory-who-sees-whom"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The community directory answers everyone with everyone: what should a visitor, a member and a neighbour each see?"
slug: "community-directory-who-sees-whom"
written: "2026-12-31"
author: "claude (frontend sweep, operator-directed)"
status: "open"
priority: "medium"
area: "qahal/directory"
domain: "protocol"
relatedNodeIds:
  - "backlog-http-reach-enforcement-gap"
  - "backlog-security-browser-bundle-ships-doorway-api-key"
cites:
  - genesis/data/timeline/backlog/http-reach-enforcement-gap.md
  - elohim/elohim-storage/src/http.rs
  - app/elohim-app/src/app/qahal/components/community-directory/community-directory.component.ts
tags: [reach, privacy, qahal, directory, collectives, steward-decision]
---

# Who sees whom in the community directory

**Steward's word, 2026-12-31:** "what should people see. The concern is valid, but I'm not sure I
want to resolve it now." Recorded and left undecided. Do not change who sees what on the strength of
this row.

## What happens today

Signed out on alpha, `/community/directory` lists people whose `profileReach` is `community`, and
collectives whose stated reach is `intimate` or `trusted`, households among them. The collectives
answer also carries descriptions; one names a town and a family relation.

In `elohim-storage/src/http.rs`, `handle_list_humans` ignores the request, and
`handle_collectives_list` calls `list_collectives` without looking at who is asking. Neither filters
by reach, and the `/db/humans` route does not require a session. The page applies no filter either;
hiding rows there would not protect them, because the answer has already left the server.

## The question

What does each of these see: a visitor with no session, a signed-in person, a member of the same
collective, someone with a consented relationship? For each, three separate answers are needed:

1. **Existence.** May they learn that this person or household is here at all?
2. **Name.** May they read what it is called?
3. **Description.** May they read the free text, where places and relations end up?

A person's own stated reach is the obvious starting rule. It leaves one tension to settle: a directory
that hides everyone cannot help a newcomer find anybody.

## When it must be decided

Before anyone other than the steward is hosted, or before the directory holds a real person who has
not agreed to be listed.

## Closes when

The steward has ruled, both lists honour the ruling on the server, and an a2o scenario shows a
visitor and a member getting the different answers it calls for.
