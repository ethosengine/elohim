---
id: on-demand-source-and-shared-builds-plan
title: On-demand source and shared builds across workspaces and CI peers
status: active
date: 2026-12-06
steward: human:matthew
serves: [materialize-what-is-read, measure-runs-on-a-peer, push-gate-pays-once, build-earns-reach-by-attestation]
refines:
  - genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
cites:
  - "native-dev-tooling-over-peers-plan | Sets the original acceptance conditions for projected source, peer execution and reach across principals. | sha256:1455a29677956d18 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "placement-contract-interfaces-design | Defines the view and Hydrator interfaces the mounted source review must evaluate. | sha256:de0208f9b6e426db | path: genesis/docs/superpowers/specs/2026-10-20-placement-contract-interfaces-design.md"
  - "brit-native-source-loop-2026-11-02 | Supplies the eager native execution baseline for the cold build comparison. | sha256:96c63c3e32cf7bba | path: genesis/docs/superpowers/plans/2026-11-02-brit-native-source-loop.md"
  - "verdict-is-an-attestation-on-an-artifact-design | Separates producer standing and admission from output verification in the cache rehearsal. | sha256:b4b0ee6c8912fcb2 | path: genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md"
---

# On-demand source and shared builds

A developer opens a workspace at a Brit revision. A peer builds the same revision without first copying every source file. Later, a consumer can use the producer’s build when the observed dependencies match and the consumer admits that producer. The first two roles can run on the same Linux workstation or on different machines. A workspace must support edits by a person or agent. A CI peer must run under a grant against immutable source.

## Claimable stations

- [ ] **1R — Review source resolution and editable workspaces.** Deliver an independently reviewed focused plan for a cold compiler and two editable Brit workspaces. Specify the source metadata contract, peer authorization, write isolation, commit path and failure probes. (serves materialize-what-is-read)
- [ ] **1D — Run a cold build and commit an isolated workspace edit.** On Linux, an unmodified compiler on a second device discovers an include from a pinned root. Output matches an eager build. Two workspaces reuse immutable bytes, isolate conflicting edits, and pass a Brit diff, commit and reopen round trip. (serves materialize-what-is-read)
- [ ] **2R — Review one carried gate for enrollment.** Deliver an independently reviewed focused plan naming the gate, its discovered input, actual worker mount capability, eager baseline, evidence authority and tested rollback procedure. (serves measure-runs-on-a-peer)
- [ ] **2D — Carry the enrolled gate through its normal invocation.** Prove cold and warm mounted runs on a peer under grant, eager parity, a lost mount, an absent carrier and rollback. Identify the mode that actually produced each verdict. (serves measure-runs-on-a-peer)
- [ ] **3R — Review observed-input cache reuse across stewards.** Deliver an independently reviewed focused plan covering candidate lookup, dependency capture, output verification, producer admission, consent, expiry and unobservable inputs. (serves push-gate-pays-once)
- [ ] **3D — Reuse builds both ways in a granted multi-steward rehearsal.** A workspace and a CI peer reuse one another’s eligible outputs, reject stale inputs or invalid authority, and record avoided execution and transfer. (serves build-earns-reach-by-attestation)

Keep these six checkboxes in order. R means a prior-art review and focused plan. D means delivery and executable proof. Each delivery waits for its own reviewed plan. Establish the cold source result before enrolling a gate, and the gate result before enabling reuse. Reviews can proceed against current evidence and must be rechecked if an upstream decision changes their assumptions.

## Evidence for each station

**1. Source.** Compare ABFS metadata-first access with the placement design’s Hydrator, Brit snapshot sealing, existing EPRFS path reads and tier membership, and Ark native task admission. Directory entries omit file length. Ark currently reads the complete local input before spawning a process. Address both in the focused plan. Start with an empty worker source cache and count verified directory objects, file bodies and transferred bytes. Listing and statting unrelated files must fetch zero unrelated bodies. Repeat the include read warm. Exercise corrupt bytes, missing content and denied reach. Preserve ordinary executable, symlink and source-boundary semantics. Compare byte-identical output with an eager build using the same toolchain. After editing the same path differently in two workspaces, commit one edit, reopen the new revision and verify both workspaces’ contents. Record an actual mounted run. See [the ABFS overview](https://www.infoq.com/news/2026/12/google-abfs-large-git-repos/).

**2. CI.** Start from the Ark source-view shadow and the carried gate’s execution-root checks. Compare eager and mounted execution side by side, then exercise the normal carried invocation. Record the revision, authorized source root, grant, execution root, mode, observed transfers, outputs, verdict and elapsed time. Retain the gate’s existing admission and reuse rules. A successful eager fallback is evidence for recovery only.

**3. Cache.** Review two-phase lookup against the gate input audit, derivation records, artifact custody and verifier policy. Change an unrelated file and preserve a hit. Change a discovered include, create a previously missing higher-priority include, change a directory listing read by the build, or change the toolchain and require a miss. Include environment dependencies and declared outputs. An incompletely observed operation stays ineligible. Refuse corrupt output, inaccessible artifacts, and wrong-scope or expired producer authority. Keep raw access observations inside their authorized work context. Record verified hits, misses, refusal reasons, transfer and work avoided.

Matthew’s workstations may host distinct modeled stewards under explicit rehearsal grants. Verify the participating identities, permitted sources and artifacts, and grant scope before exercising reuse. Mark the result as a modeled rehearsal. Broader production reach and independent-principal standing require their own evidence and ruling.

## Reconciliation and handoff

This work supplies evidence to the native tooling plan’s A (gap 1), F1r-producer (gap 6), F4 (gap 9) and F6 stations. F4 also requires the measure path and F6 requires its own graduation act. Reconcile each parent against its original assertion. The December 6 planning read saw historical candidates under earlier parent scopes. Verify linkage before assigning prior ownership, fulfillment or acceptance.

Read this plan with `epr flow context genesis/docs/superpowers/plans/2026-12-06-on-demand-source-and-shared-builds-plan.md --json`. Use `epr flow ledger` with the same path for dated acts. Record the selected intent and commitment CIDs when handing work to another seat. A content edit changes scope. Reconcile historical CIDs explicitly.

The implementer claims one gap through a registered session with its brief and habit. The independent reviewer receives the same brief, exact commitment, base revision and rulings. Keep the report, technical verdict and appointed acceptance distinct. At delivery, add the evidence delta to the served habit and re-project the register. For peer measurements retain the durable receipt and identify both devices. A skipped test, an available FUSE device or an offered cache candidate cannot discharge a delivery assertion.
