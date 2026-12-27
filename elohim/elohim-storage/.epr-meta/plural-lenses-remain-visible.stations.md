---
epr-stations-version: 1
habit: plural-lenses-remain-visible
version: 3
---

- **Conductor** — Verify author-lens on one conductor @requires:household-nodes

  Verify: Write and run a conductor test. Create a valid lens, reject a malformed payload and check cid equals entry_hash. Compare the Mishpat DNA hash with the baseline.

- **Storage** — Recheck projection, market and generated bindings

  Verify: Run the storage gate and schema checks on the same revision. Check anchor preservation, role refusal, sticky and early revocation, unanchored rows, scope isolation, empty scope, malformed rows and a missing aim. Validate the assembled market and an HTTP 200 body against the schema. Compare generated TypeScript bytes.

- **Live** — Observe both schools in the household lens market @requires:household-nodes

  After: Conductor, Storage

  Verify: Wire the missing market steps and run the two-school scenario in genesis/a2o/features/qahal/plural-mishpat-lenses.feature through real author-lens signals and the doorway route. Verify schools and aims side by side without a winner, including when neither has votes.
