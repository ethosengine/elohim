---
epr-stations-version: 1
habit: root-held-by-network
version: 7
---

- **Issuer-is-author** — the network refuses a record or a vote whose named issuer or voter is not its author

  Verify: an integrity test refuses each of the two, and a second peer refuses one that was written past the coordinator.

- **Identity-checked** — the network itself checks who controls an identity, each device that joins it and each withdrawal

  Verify: for each of the three, a record that does not meet the rule and was written past the coordinator is refused by another peer; the largest record the rule allows is timed once.

- **Rules-on-the-network** — both rules and the derivation kind are part of the network that every peer runs

  After: Issuer-is-author, Identity-checked

  Verify: both refusals are shown on the household mesh first; after the crossing every peer reports the new DNA hash.

- **Recovery-share** — a recovery share is stored on a device only after the network itself holds that a record's named issuer is its author

  Was: build-earns-reach-by-attestation/F6-recovery-after

  After: Rules-on-the-network

  Verify: an integrity test refuses a record whose named issuer is not its author, and a storage test refuses to store a share on a network without that rule.

- **Recovered-by-the-community** — a person who lost every device is enrolled on a new one by more than one peer, and keeps their contributions, standing and claims

  After: Rules-on-the-network, Recovery-share

  Verify: the stories root-secured-at-first-contact and identity-key-lineage-recovery pass on the household mesh, with every step wired.

- **Graduation-recorded** — a graduation that the witnesses signed is recorded on a running network, and only where the network's own rules protect it

  After: Rules-on-the-network

  Verify: with fixture people on a throwaway network that has the rules: the signed graduation becomes one record at the reach it names, every peer reads it, and one signed by too few witnesses is refused by a second peer; the place where a space keeps its witness policy is decided and read.
