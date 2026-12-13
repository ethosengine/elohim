---
epr-stations-version: 1
habit: dataplane-convergence
version: 1
---

- **A4-declare-fanout** — retire the DECLARE_ONLY fan-out from the App pipeline; verifyProjectedHeads stays as the measurement

  After: N1, N2, N3

- **N1** — ArtifactClass::AppBundle and the release-manifest schema app-bundle class

- **N2** — verify.rs AppBundle shape, envelope skip and verify_app_bundle_boots

- **N3** — AppBundleVehicle writes every bound slug in one transaction, plus the head_adoption Held predicate

- **N4** — doorway candidate channel through storage handle_content_head for a bound slug

- **N6** — household app-bundle-elected-delivery.feature, then fleet; retire prologue leg 4b and the app to edge dependsOn

- **A4** — `just mesh preflight` prints one admitted-or-refused line per mesh binary

  Verify: preflight output on both devices; a deliberately foreign binary is refused with its axis.

- **K4** — a second output under one key narrows the holders (to the set's named CID, or by trust policy) and is recorded as divergence evidence, instead of refusing the fetch

  Verify: a test with two differing outputs under one key fetches from the agreeing holder and records one divergence observation.

- **K5** — holder lookup by output CID over the same `Produce` fold, and a fewer-than-N-holders warning read from it

  Verify: a lookup by `env:output` returns the same holders as the key lookup for a single-variant family.

- **K12** — `env:reach` on every `Produce`, derived as the narrowest input reach (`epr::Reach`), and the peer gate serving when the requester's relationship meets it, with `berth.artifacts.serves` as a narrowing list (spec §7.8). H12 ruled 2026-11-12 (option B, `sprints/2026-11-11-host-compatibility/rulings-2026-11-12.md`); K12 may start

  Verify: with an unchanged `pool-policy.json`, an admitted device of the person draws a `self` floor (an unattributed floor is `self`) and a `self` mesh build without a new grant row; a `private` artifact, or one with an input the derivation cannot classify, refuses; a record with no `env:reach` slot is served only by a `serves` row naming its method, as today; a `serves` row whose audience excludes the requester denies even when reach allows; nothing above `self` is served under H12.

- **V1** — a content-addressed `VariantSet` document; `ArtifactRef` and `RuntimeManifest` may pin one; the berth records the variant its device resolved

  Verify: one manifest CID resolves to different variants on the two devices; both berth records shown.

- **V3** — a second admission path in the fetch daemon for adapted variants: set CID and member CID with no key, with typed refusals `not-in-set`, `set-not-accepted`, `attestation-insufficient`

  Verify: one admitted and three refused fetches, each refusal naming its reason; output and chunk CID checks unchanged.

- **V6** — contribution to a binary family as an attributed, valued event (spec §7 framing): an adapted variant, a packed floor or a replication of a family's leaves is recorded as a `Commitment` naming the collective (an ordinary, network-type `Collective`; nothing binary-specific), reusing the commons-pool-as-collective-party shape (no new entry type), with REA `EconomicEvent`s when others draw on it. BLOCKED on the commons-pool slice (held, no habit) and on elohim-storage's per-object custody and collection health (`arch-dataplane-refactor-backlog` row 23)

  Verify: an adapted variant appended to a family on one device is credited to its contributor; a second device's fetch of it records a draw against the collective; the family's health reads the collection-health fold from elohim-storage, not an artifact-store count.

- **F1** — the five rails (attributed, addressed subject, declared kind and reach, one identity derivation, pain folded from a declared bound) proposed to the algedonic design's steward as an amendment to `2026-08-10-algedonic-feedback-signal-design.md`

  Verify: the amendment is in the algedonic spec with its steward's ruling noted, or the refusal and its reason are recorded on this plan.

- **F2** — an audit table in this plan's lane F report: each feedback implementation (CI, runtime and deprecation ledgers, gate tap, ark witness, brit attestations, `epr flow` notes, storage observations, a2o sprint reports, brit command use) against the five rails

  Verify: every implementation has a row with file references; each failed rail names the smallest change that would meet it.

- **F4** — convert one: the a2o sprint-report reporter also records each finding as a flow observation on the household attestation's system-under-test CID, following the Jenkins bridge and brit parity-observation pattern; the 12-hex fingerprint stays as an index key

  Verify: one household run's findings are read back with `epr flow` by subject CID and kind, alongside a ci finding projected by the Jenkins bridge.

- **F5** — the misfits recorded as open decisions on the rails amendment, not forced: witness identity for a node, service or ark; a verb for failure distinct from dismissal; close-by-delete in the runtime ledger vs append-only records

  Verify: each misfit has an owner and a stated question in the algedonic spec or this plan.

- **X2** — open frontier, each a later plan: second architecture (rung H6), the `Wasm` driver (H7), one accelerator axis (H8), the immune loop on two devices (H11), a finding reach narrower than the steward's crossing (review B4), and commons-rung holders for wider reach (review G4)

  Verify: each frontier item has a named home (backlog entry or spec section) before this plan closes.

- **V5** — probation before adoption: a new variant becomes current only after a health window; a death in the window restores the previous variant automatically, records the witness, and withdraws the variant's claim for that host class

  Verify: under emulation, a v3 variant adopted on a v2 host dies with an illegal instruction, the previous variant is running again with no person acting, and the witness names the variant and the ISA clause.

- **R2** — the walk as a recipe: propose a `host-reconciliation` process specification for `.claude/epr-meta/recipes.yaml` with one stage per step of spec §7.6 (exception, restore, pain, finding, variant, proof, reach) and the floor checks as edge validators; the registry's steward rules before it lands

  Verify: the proposed recipe is in the item's report with each validator named against an existing check or a gap item in this plan; the steward's ruling is recorded as a note on this plan.

- **R3** — dogfood one walk: an agent takes a real failure (the v3-on-v2 case from K6 or V5) through every step of the recipe, recording each step as a `Process` under it, and stops where a step's gap is still open, naming it

  Verify: `epr flow ledger` on the walk's first record shows the chain of steps taken; the report lists the step where it stopped and the gap item that blocks it.

- **S5** — a story for reuse through a channel: one device's elohim repairs a variant and publishes it on a repair channel at the steward's reach; a second device of the same class follows that channel and adopts the repair after probation; a third device of another class follows it and is told nothing there fits it

  Verify: `@concern:dataplane-convergence`; one fresh blind reader returns READY with no correctness finding.

- **S6** — the next scenarios in the unseen-device arc, extending S3's `devflow/unseen-device-builds-its-variant.feature` (or a new file that cites it, so the story stays in one place), for the binary as a collective (spec §7 framing): a person whose device class nobody has seen runs the family's portable variant on day one, contributes an adaptation for their hardware, and later sees that adaptation become what other devices of their class rely on, with the contribution credited to them

  Verify: `@concern:dataplane-convergence`; its author runs the a2o blind-reader loop (one fresh reader returns READY with no correctness finding; S3's run does not carry over); the story speaks of a generic collective and names no artifact-store-specific mechanism the framing table does not map to an existing EPR concept.

- **C1** — a channel head names a variant-set CID: resolve ark's `ArtifactRef::Channel` through the device's declared `follows`, reusing storage's release-channel id rule (`elohim/elohim-storage/src/release_channel.rs`) and the steward-space compare-and-swap head move

  Verify: one channel head resolves to different admitted variants on the two devices; a stale head move is refused and the second writer re-reads and appends.

- **C2** — creating a channel records its steward, reach (private by default), family and suite; a repair channel is opened by the R3 walk for its adapted variant

  Verify: the R3 walk's report names the repair channel and its record; the channel is not readable outside its reach.

- **C4** — channel discovery inside the steward's devices (channel id, family, suite; not followers), and the commons-reach listing named as a missing node with the commons rung of spec §7.2

  Verify: an elohim on one device lists the channels carrying a family from the steward space; the missing node for commons reach is recorded in the spec or the backlog.

- **K13** — `epr artifact requires --output <cid>`: a read-only verb that returns a recorded output's requirement (the `env:requires` CID and the document bytes) and whether this device recorded the `Produce`, checked against this device's key and not taken from a flag; it is the missing node A4 part 2 names

  Verify: on both devices the verb returns the mesh storage binary's requirement and `self: true`; for a sibling's fetched output it returns `self: false`; an output with no slot prints `unmeasured`.
