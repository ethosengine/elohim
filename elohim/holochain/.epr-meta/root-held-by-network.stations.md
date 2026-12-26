---
epr-stations-version: 1
habit: root-held-by-network
version: 3
---

- **Issuer-is-author** — the network refuses a record whose named issuer is not its author

  Verify: an integrity test refuses such a record, and a second peer refuses one that was written past the coordinator.

- **Identity-checked** — the network itself checks who controls an identity, each device that joins it and each withdrawal

  Verify: for each of the three, a record that does not meet the rule and was written past the coordinator is refused by another peer; the largest record the rule allows is timed once.

- **Rules-on-the-network** — both rules and the derivation kind are part of the network that every peer runs

  After: Issuer-is-author, Identity-checked

  Verify: both refusals are shown on the household mesh first; after the crossing every peer reports the new DNA hash.
