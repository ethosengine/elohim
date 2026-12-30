---
epr-stations-version: 1
habit: plural-lenses-remain-visible
version: 5
---

- **Conductor** — Verify author-lens on one conductor @requires:household-nodes

  Verify: Write and run a conductor test. Create a valid lens, reject a malformed payload and verify entry_hash against the committed entry retrieved by action_hash. Compare Mishpat DNA hashes at f43e7f89b and 7ff99ebcd with identical build settings and modifiers.

- **Storage** — Recheck projection, market and generated bindings

  Verify: Run the storage gate and schema checks on the same revision. Check anchor preservation, role refusal, sticky and early revocation, unanchored rows, scope isolation, empty scope, malformed rows and a missing aim. Validate the assembled market and an HTTP 200 body against the schema. Compare generated TypeScript bytes.

- **Live** — Observe both schools in the household lens market @requires:household-nodes

  After: Conductor, Storage

  Verify: Wire the missing market steps and run the two-school scenario in genesis/a2o/features/qahal/plural-mishpat-lenses.feature through real author-lens signals and the doorway route. For both real writes verify lenses.cid = entry_hash and dht_anchor_hash = action_hash. Verify schools and aims side by side without a winner, including when neither has votes.

- **PR5** — Separate disagreement across schools from contention within a lens before Wave-1 T7

  Verify: Compare opposed unanimous lenses with a split within one lens on the same EPR. Preserve both readings and check each lens independently before admitting T7 verdicts.

- **T7** — Ballot B2 (private source-chain + attested tally) and gaming-resistant inputs (gap #5) @requires:household-nodes

  After: PR5

  Verify: Before accepting verdicts, verify PR5 separates contention within a lens from disagreement across schools. Check that each ballot stays private and only the certified tally feeds affinity and contention.
