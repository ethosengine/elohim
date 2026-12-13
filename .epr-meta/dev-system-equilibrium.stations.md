---
epr-stations-version: 1
habit: dev-system-equilibrium
version: 1
---

- **FC-6** — a store's limits are one declared shape, and a native probe counts the stores no rule covers

  Verify: the shape is schema; the feedback store's existing rule validates against it; and `epr flow sense` reports a count of stores that no rule covers, with the feedback store read as covered.

- **FC-8** — a session that is about to create a log, an error list, a findings ledger or a store is pointed at the contract before it writes

  Verify: an edit that adds a new append-only ledger under `.claude/data/`, or a new closed list of failure names in a first-party crate, shows the pointer once per session, and an edit that does neither does not.
