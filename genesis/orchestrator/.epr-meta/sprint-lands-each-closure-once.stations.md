---
epr-stations-version: 1
habit: sprint-lands-each-closure-once
version: 17
---

- **C** — brit signs `DerivationRecord` bodies and its notes carry them; a brit push keeps the fast-forward check under an explicit lease

  Verify: the design's signed-record vectors (a tampered body and an unknown non-`ext` field are
  refused, an unknown epoch is held), and a Claude-family adversarial review before it lands.

- **E** — the tier blob store: a local chunked put, the tolerant reader, and a `serve-blob` mount with scope enforcement

- **F3-probe** — one landing is attempted with the forge unreachable from this device, and stops at the first step that needs the forge

  Verify: a journal entry carrying the log line of the first forge-dependent step, or a landing
  recorded between the two workspaces while the forge was away.

- **F3** — a landing holds dev-integration only for the compare-and-set window, and the forge is a fast-forward-only mirror (S1b with D3)

  After: F3-ready-off

  Verify: one live landing of a backlog document on dev between two devices, asked for by real work, and the forge brought to the same
  commit as a fast-forward; and on the release that lands it, in a throwaway repository, a landing with the forge unreachable, the
  partition interleaving of design §8 and a run that dies during the move.

- **F4-probe** — one landing where another seat or another device pays one long gate with no new wire kind, and the lander reuses its verdict

  Verify: a landing log that shows two gates overlapping on one device, with ram-guard and io-guard
  under their soft lines, and its total against the serial figure; then a landing log that prints
  `independence: sibling` for a gate another device ran for that landing's commit. Either way the
  journal carries the seconds saved or the first blocker, and the blocker is appended here as a
  station.

- **F4-ask** — the ask to carry a gate is a record both devices read, raised before the gates, with a bound

  Verify: one landing where the hand-over push posts the misses, a second device's log shows it took
  one from `epr peer intents` with no note sent, and the lander's log shows the reuse line for it.

- **F3-transport** — a landing's compare-and-set goes to a peer-held ref (the signed dev head), not the forge

  Verify: rung 1 of F3-probe lands, or names the next step.

- **F3-submodules** — a fresh worktree checks out submodules from objects this device or a sibling holds

  Verify: `submodule update --init` in a new worktree with GitHub unreachable succeeds from a pinned local object source.

- **F4-ask-unattended** — a device takes a posted miss with no session being told

  Verify: a miss posted by a hand-over is taken, gated and answered by the second device with no note sent to it and no session cued, and the lander's log shows the reuse line.

- **S2** — variant selection and typed refusal in `devflow/device-declared-target.feature` and `devflow/sibling-fetches-the-build.feature`: a v2 device refuses a v3 variant before launch naming the unmet axis, and takes the v2 variant of the same pin

  Verify: as S1, with `@concern:sprint-lands-each-closure-once` and `@concern:dataplane-convergence` where the scenario already carries it.

- **A1** — a small pure crate under `crates/` holding the axis vocabulary, bundles, `Requires`, `Provides` and `admit`, returning `elohim_epr::verdict::Verdict`; registered in its `seam-registry.yaml`; vectors include requirements extracted from binaries built on the other device

  Verify: the crate's vector tests pass (v2 on v3 admitted, v3 on v2 refused, glibc floor both ways, unknown axis refused); `just gate rust-style` clean for the crate; the report states whether an unknown axis is a `Refuse` or a `Refer` and why.

- **K1** — the derivation input holds source and cargo configuration only; host tool identity moves into the method, derived from the build (effective linker from `rustc -vV`, link inputs the link read), retiring the fixed keyed-tool list in `artifact.rs`

- **K2** — the declared target under the reserved `target.` prefix of the method's non-path inputs; target-cpu lifted out of `RUSTFLAGS`; each recorded build-environment variable classified as target or method; `family_cid` as a named rule in `eprfs-core/src/derive.rs`

  Verify: existing method CIDs do not move for descriptors without `target.*`; v2 and v3 descriptors of one recipe share a family CID; unit tests in `derive.rs`.

- **K3** — `Produce` events gain additive `env:family` and `env:requires` slots; on an own-key miss, fetch reads by family, groups by key, admits each variant, chooses, re-derives the chosen variant's key itself and resolves holders for that key only

  Verify: a fetch on the v2 device of a family that holds a v2 and a v3 variant selects v2 and fetches it; the daemon's key re-check passes on the re-derived key.

- **K6** — a declared target with a pinned sysroot (itself a recorded derivation with a key and a requirement); F2r closes with one family in both directions (each device records its own key under it; H13), including the v3-on-v2 refusal under emulation

  Verify: the F2r receipt names the sysroot CID; each device records its own key under one family; each fetches the other's variant by family and admits or refuses it; the emulated v2 run refuses the v3 variant before launch. Keys are equal only when the compilers are too (H13, ruled 2026-11-12, `sprints/2026-11-11-host-compatibility/rulings-2026-11-12.md`).

- **K7** — re-run the artifact-store sprint's owed receipts (F1r sibling reuse, the F2r fetch half) on the new key, reuse by family between devices with different compilers (H13)

  Verify: both receipts in `sprints/2026-11-07-artifact-store/evidence/`, linked from its `RESULT.md`.

- **K8** — `put` extracts `Requires` from the bytes itself (arch, OS, loader, needed libraries, libc symbol floor, kernel ABI note, ISA level) with `host_contract::Requires` and writes `env:requires`; a caller-supplied `--requires` may only make a clause stricter; an artifact whose requirements cannot be extracted refuses

  Verify: recording the epr built on ethosengine yields the x86-64-v3 level with `source: extracted` and its sqlite3 evidence (`walIndexTryHdr` avx2, `sqlite3LogEst` lzcnt), plus `abi.libc ≥ glibc 2.39`. Measured 2026-11-11 (K8 evidence, `k8-extraction-ethosengine.json`): the clause also carries seven extras reached only from runtime-dispatched code (ring's `adx`, `aes`, `pclmulqdq`, `vpclmulqdq`, `vaes`, `sha_ni`; compiler_builtins' `fma4`), counted until K10 proves the dispatch. The same record admitted against a synthetic v2 `Provides` refuses naming the missing features; an unreadable artifact refuses.

- **K9** — the key's input lines are stored as a document by the input CID, readable by the person's own devices (reach `self`) like the method record, so another of their devices can diff its own lines against the record's

  Verify: on two devices of one person, the same descriptor's input documents are fetched and diffed, and the diff names exactly the differing lines (on ethosengine and shem: `link:Scrt1.o`, `link:crt1.o` and the macro dump); the stored document's CID equals the key's input CID; a requester that is not one of the person's devices is refused the document.

- **K10** — dispatch evidence (spec §3.2): the ISA extraction counts only code reached without a runtime feature check, on evidence bound to the bytes (compiler multi-versioning metadata or a build-time attestation naming guarded functions by content), not a symbol-name pattern; unproven dispatch counts as a requirement

  Verify: ark's blake3 `*_avx2` paths do not raise its extracted ISA clause when their guard is evidenced; with the evidence withheld, the same bytes extract v3; epr's sqlite3 v3 code stays a requirement. For epr, exactly v3 is an outcome of complete coverage, not a preset target: narrowing removes a feature only when every occurrence of it is certified, and the remaining instructions then decide the level. Withheld evidence keeps all seven K8 extras and refuses against the synthetic v3 `Provides`.

- **V2** — a conformance suite as a pinned `ProcessSpec`; a run's result recorded as an `Affirm` or `Dismiss` flow event on the variant CID naming the suite CID and the proven bundle names

  Verify: two variants judged by one suite with expectations minted by the other device's variant; a deliberately wrong variant is refused (rung H9).

- **V4** — landing a set member as a device tool is judged by membership in an accepted set, through an explicit recorded transition shaped like the bin store's lineage rebase

  Verify: an adapted member lands with its recorded transition; a non-member is refused as before.

- **P3** — ruling H10 put to the rakia steward: the declared target as an input of a rakia step, and building and proving as separate planned steps, with execution staying in `ark task run`; no rakia schema change before the ruling

  Verify: the ruling is recorded as an `epr flow note --kind ruling` on this plan; spec §12 H10 updated to match.

- **G1** — a live two-device receipt of sibling gate reuse (the artifact-store sprint's owed F1r, K7): one device gates a clean commit, the other pushes the same commit with `GATE_EVIDENCE=reuse` and its log prints `reused … independence: sibling` for at least one cargo project

  Verify: the push log line and the `run-kind=sibling-reused` cycle row, linked from the habit `push-gate-pays-once` as a DELTA; the seconds the landing lane was held, beside the previous landing's.

- **G2** — the gate verdict names what the closure key does not see: a `gate-verdict@1` row carries the recording device's coarse host class (proven bundle names only, H7), and the reuse line prints it beside the reusing device's own

  Verify: a reuse line showing both classes; a test that a row with no class still reuses and prints `class unmeasured`.

- **I1** — the record shapes lanes V and P read, as interfaces only: the `VariantSet` document (V1), the recordable admission verdict (A3, A5), and the commitment and fulfilment as `elohim/epr-rea` flow events on the plane `RecordPlane` chooses (P2); types, seam-registry rows and vector tests, no behaviour

  Verify: the three types land with vector tests and seam-registry rows; V1, P1 and P2's briefs cite them by path; no behaviour change in `just gate elohim-ark`, `eprfs` or `elohim-compute`.

- **X1** — Use one machinery inventory for row 141’s recipe key and the governance check. Verify coverage of imports, spawned programs, recipe paths and policies. An unresolved lookup withholds an equality result.

- **X2** — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change.

- **X2b** — Have the lander verify that the execution-root commit is in its own dev history and that the candidate’s covered machinery matches before admitting an `exec-root` record.

- **X3** — Suppress tracked findings, cycle observations and reading writes during a carried gate while preserving the signed gate result.

- **C1** — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher.

- **C2** — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`.

- **C3** — Enrol the watcher as a device-local supervised process, declared on the carrier and not in the base device manifest.

- **F1** — Have a carrier’s `brit` and `epr` heads follow the enrolled code root unattended, `brit` first, with the health checks still read from the served checkout and every landing invariant kept. A refused or unfinished follow carries nothing on the old head.

- **F2** — Have berth and the watcher read the device’s gate policy from the enrolled code root, for every berth caller on the device, keeping the comparison of the policy actually used.

- **F3-exec-root** — Give the gates worth carrying execution-root coverage: extract the long gates’ recipes into audited committed scripts with exact bindings and lookup contracts, add cargo-bootstrap support, start with `eprfs`, without loosening the inventory to accept what it cannot account for. Met when a real second-device `eprfs` miss is carried green with start and end checks and reused on the lander.

- **F3b-exec-root** — Give the remaining long gates the same execution-root coverage as `eprfs`: an audited inventory for each, in the form F3-exec-root set. Three inventories are complete. Split from F3-exec-root (then named F3) on 2026-12-06, when F3 was ticked on its own “Met means” sentence.

- **K7-runtime** — Verify and activate compatible peer releases on both devices in confirmed quiet windows

  Verify: Record release and rollback CIDs, custody, supervisor readiness and fresh head exchange on Ethosengine and Shem.

- **K7-conformance** — Judge both retained storage outputs against the pinned suite on isolated copies

  After: K7-runtime

  Verify: Verify signed membership for the two distinct producer keys and confirm both ordinary caches remain cold.

- **K7-draw** — Fetch storage by method in both directions without compilation

  After: K7-conformance

  Verify: Run the reciprocal receipt checker, including membership, linked Uses, transferred bytes and the v2 admission and v3 refusal probes.

- **K7-F1r** — Reuse a fresh Ethosengine gate during a hooked Shem landing after governance lands

  After: K7-runtime

  Verify: Preserve historical G1. Require a new eligible commit, sibling independence in the push log, signed Use linked to Produce, and successful lane settlement.

- **F4-portal-consent** — a carry grant is approved in the steward's consent portal with a presence factor only he can give, bound to the grant Commitment and signed by one of his identity's controllers, replacing the same-device covenant clause

  Verify: a grant whose consent record is missing, does not match the Commitment, or is signed by a key that is not one of his controllers carries nothing, on any device

- **F4-limits-answerable** — a runner acting under a grant declares its compute, its reach, and whose compute it is and who affords it, in ark's RuntimeManifest envelope, and a carry that exceeds that envelope is observed

  Verify: a fixture carry that exceeds its runner's declared envelope is observed and recorded against the grant that authorised it; today nothing observes it (ark task.rs EffectiveTier::None)

- **Plan-declared-retired** — the plan-declared reading is removed from the station reader once epr flow context reports no plan-declared station on dev

  Verify: before the removal, epr flow context over every plan on dev lists no plan-declared line; after it, the reader has no plan-declared class

- **Red-episode-process** — a habit's red episode reads as a Process of its habit's spec, with its episode commitment as the promise on the green stage

  Verify: the episode commitment CIDs flow/habits.rs records are byte-identical before and after the join, shown before the join is built

- **C-ark-reuse** — Ark checks the signed build commit before reusing this device’s green

  After: C

  Verify: Run just gate elohim-ark. A legacy green, a malformed commit and a copied epoch 3 note must miss before selection. Only a signed full commit matching the attachment may reach the selector. Keep the current gate-runner calls to Ark reuse disabled. Run the Jenkins harvest twice against verified archived evidence. Check that the first pass upgrades an identical legacy CI note to epoch 3 and the second preserves its bytes and timestamp.

- **F3-authority** — Bind disposable peer ref updates to the admitted signer, grant, predecessor and tested candidate

  After: F3-transport

  Verify: With the forge offline, two independently admitted receivers reject a stale grant, a revoked signer and an untested candidate before taking the lease. Restart each and verify the signed predecessor and both competing tips.

- **F3-recovery** — Rehearse partition recovery and mirror reconciliation before the steward authorizes a switch

  After: F3-authority, F3-submodules

  Verify: Replay the design section 8 partition across two disposable devices with pinned submodules. Kill the winner after compare-and-set, restart, and prove that both tips survive and a conflicting mirror stops. Reconcile by fast-forward and show signed receipts and p90 below 120 seconds over ten actual lease holds.

- **F3-ready-off** — every part a live landing needs is built, tried on disposable refs and switched off

  After: F3-recovery

  Verify: On two devices with the forge unreachable, two landings in a row move a disposable dev ref. The receiver refuses a candidate that changes the judge (admission rules, roster, stop, manifests, policy, selector or gate programs), refuses a grant whose record or whose end it cannot read or that the landing device recorded for itself, and names a missing typed signed pass. It runs the push's own checks on that predecessor and candidate, and judges again right before the compare-and-set. One small gate shows a pass admitted, a pass missing and a red answered by a fresh run. A live tool moves the mirror by fast-forward only and stops on a conflict. The stop is pulled once from each device and holds. With every setting at its default, a landing on dev decides exactly as before.

- **F3-short-hold** — a landing gives the shared lane back without keeping it through the hooked push to the forge

  After: F3

  Verify: the hold of ten landings on dev is measured, split into the judgement, the move and the hooked push (the settle log gives only the total); then either the judgement and the push run outside the hold and the partition interleaving of design §8 passes again, or the report says which of them cannot leave it and why.

- **F4-handoff** — a session hands a finished commit over with one command and goes on committing, and the same device lands it with the normal gates and hook

  Verify: one candidate handed over with `landing-handoff.mjs` while the session commits something unrelated lands with `[pre-push]` lines and a `landed` settle line, and a second with a planted red reaches the session and does not land. The seconds until the session was free are recorded.
