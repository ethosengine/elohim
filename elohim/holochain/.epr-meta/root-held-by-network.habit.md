---
epr-habit-version: 1
id: root-held-by-network
invariant: >
  A person's identity root is held by the network and never by one device alone. Every peer checks for
  itself who may act for an identity and who may change that, and refuses a record that does not meet it.
  Losing every device does not lose the person, and no single peer can act for them.
status: unwired
active: false
checks: []
first_move: >
  Issuer-is-author and Identity-checked, on the branch for the next network crossing, each shown by a test
  that writes past the coordinator and is refused by another peer.
refs:
  - "story, not a check yet: a2o @concern:root-held-by-network (genesis/a2o/features/auth/recovery/root-secured-at-first-contact.feature; Act I, held @wip: no step is wired yet)"
  - "story, not a check yet: a2o @concern:identity-lineage-recovery (genesis/a2o/features/auth/recovery/identity-key-lineage-recovery.feature; Act I, held @wip: a recovered person keeps their contributions, standing and claims)"
  - "genesis/docs/superpowers/plans/2026-07-17-identity-head-key-lineage-plan.md"
  - "genesis/docs/superpowers/specs/2026-10-20-what-every-app-inherits-placement-contract-design.md"
  - "genesis/docs/superpowers/specs/2026-12-23-graduation-verb-and-derivation-kind-contract.md"
  - "genesis/docs/superpowers/sprints/2026-11-12-regenesis-2/plan.md"
retire-when: >
  when an identity that one device alone holds can only be written as provisional, so that a root the
  network does not hold can no longer be represented as secured.
---

DELTA 2026-12-26 (born unwired). The steward ruled on 2026-12-23 that an identity root is "a protected
value held by the network not "a device" alone", and on 2026-12-26 that the network's half of station F6
of `build-earns-reach-by-attestation` belongs here. The two stories named above were written in July and
October and no habit named them. Neither runs yet, so nothing observes this habit.

DELTA 2026-12-27 (status unchanged). One station came from F6 of `build-earns-reach-by-attestation`:
Graduation-recorded, after Rules-on-the-network. Today `graduate_derivation` refuses on every network,
because no place is decided for a space's witness policy. Its checks and the entry it would write have tests.
