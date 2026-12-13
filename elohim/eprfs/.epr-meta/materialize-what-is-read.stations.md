---
epr-stations-version: 1
habit: materialize-what-is-read
version: 1
---

- **P0** — apply the verified claim corrections, the coherence findings and the design-lens findings to the spec

  Verify: every correction upheld by its skeptics is applied; `epr flow cites verify` passes on the spec.

- **B0** — the before: bytes and wall-clock of a clone and a worktree setup of this monorepo today, and the actual read set of a typical agent session, recorded so every later slice states its gain against it

  Verify: the numbers and the commands that produced them are in the item's report; nothing is landed.

- **I1** — interfaces document: the crate graph and dependency direction, every trait and type signature with its contract, the schema shapes, the TypeScript SDK surface, the extension points, and one worked example per seam

- **I2** — adversarial seam check: each interface tested against the existing code that must implement or adapt it (EprfsStorage implementors, PlacementStrategy, ark-core berth and intent, the app manifest, the service worker)

  Verify: a judge panel's synthesis, then every seam survives its check or is revised; the document's
  cites verify.

- **E1** — View and the view-scoped walk over any EprfsStorage, bounded by TreeLimits on the visited spine, beside load_verified_tree

- **E2** — the three queries over a verified walk: read one path, list one directory, diff two tree roots under a view

- **E3** — tests: the counting-storage spine proof on a 10,000-entry tree under a three-path view, limit refusals, external boundaries, absent paths named; `just gate eprfs` green

- **E5** — the acceptance probe from the start: a tree root of this monorepo, sealed by brit, walked under an agent session's real read set, reporting nodes and bytes visited against the B0 baseline

- **E4** — eprfs seam governance: the eprfs-core .epr-meta teaches the view-walk seam; seam-registry rows for the new decision points; the habit moves from unwired to red with its check

  Verify: `just gate eprfs` with `EXIT=$?` echoed on its own line; a reviewer seat checks reuse of
  `tree.rs` verification and the IoC shape against Lane I.

- **S1** — closure and view as SDK objects (a tree root plus path prefixes)

- **S2** — the manifest needs block of spec §6, optional and additive in the app manifest

- **S3** — the placement intents: a placement need, a berth offer and a posture

- **S4** — the placement parameter set: the ceiling's declared, versioned input to the floor

- **S5** — schema tests pass and codegen is fresh; every existing manifest still validates

  Verify: `pnpm run schema:test` and the existing manifest validations pass; a reviewer seat checks each
  schema against `elohim/sdk/schemas/v1/views/CONVENTIONS.md` and the p2p design gate.

- **T1** — bytes-layer stories

- **T2** — compute and placement stories

- **T3** — contract stories

- **T4** — live channel, attention and connectivity stories

- **T5** — identity, agent standing and inference stories

- **T6** — edge stories: reach, publication and bridges

- **T7** — lifecycle and proof stories

  Verify: per story, the rounds and per-class finding counts recorded in the item's report, as the a2o
  rule requires; a new feature subdirectory carries its own `.epr-meta` or a reviewed inheritance.

- **H1** — one evidence delta per habit served, then re-project the habit register

- **P0b** — apply the three design-lens findings under rulings R1–R6, and make every absolute in the spec cite its enforcer or point at its missing node

- **C1** — seam-contracts: ruling 7's `Unanswered<R>`, `PendingStatus` and status cursor, and the probe `Reading<T>`, with contract tests

- **C2** — elohim-compute's runtime feature split, then the new pure crate elohim/placement/core with every floor and ceiling interface, the built-in ranking, the ranking contract and rails R-P1 to R-P8

- **C3** — ark-core task.rs: the task spec, berth offer and task kind, under the existing purity rail

- **C4** — eprfs: the slice-1 renames, the defaulted EprfsStorage methods, tier, reach and view-declaration types, rails R-E1 to R-E3, the eprfs-serve crate with the tier contract harness, and the pure eprfs-ts package with shared vectors

- **C5** — elohim-storage adapters: the PlacementStrategy shim onto placement-core's ranking, the blob-store tier and root reach gate, and rail R-P8

- **C6** — TypeScript: verifyAddress in @elohim/epr, the HttpTier and placement status in storage-client-ts, and the service worker's CacheTier with rail R-T2

- **1R** — **Review source resolution and editable workspaces.** Deliver an independently reviewed focused plan for a cold compiler and two editable Brit workspaces. Specify the source metadata contract, peer authorization, write isolation, commit path and failure probes.

- **1D** — **Run a cold build and commit an isolated workspace edit.** On Linux, an unmodified compiler on a second device discovers an include from a pinned root. Output matches an eager build. Two workspaces reuse immutable bytes, isolate conflicting edits, and pass a Brit diff, commit and reopen round trip.
