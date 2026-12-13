---
id: observed-input-cache-reuse-across-stewards-plan
title: Observed-input cache reuse across stewards
status: draft
date: 2026-12-13
serves: [push-gate-pays-once]
cites:
  - "on-demand-source-and-shared-builds-plan | The parent plan whose station 3R this plan answers and whose cache protocol it follows. | sha256:e33ee32d53f3727c | path: genesis/docs/superpowers/plans/2026-12-06-on-demand-source-and-shared-builds-plan.md"
  - "verdict-is-an-attestation-on-an-artifact-design | A verdict is an attestation on an artifact | sha256:a462e54b6056be46 | path: genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md"
---

# Observed-input cache reuse across stewards

- [ ] **3R** — Review observed-input cache reuse across stewards. (serves push-gate-pays-once)

## Provenance

Drafted by a gpt-6-astra design seat on 2026-12-13. Citations were checked by an independent claude-sonnet-5-5 seat (38 targets opened). No run or measurement has been made. Review advisories not applied: the next steps name no pass/fail test; the second modeled steward is unnamed; `result.json` binding covers the verdict only, not artifact bytes.

This plan addresses [station 3R](../../../orchestrator/.epr-meta/push-gate-pays-once.stations.md:76). The habit currently covers local and admitted sibling evidence and excludes sibling evidence from independent counts ([habit:7-8](../../../orchestrator/.epr-meta/push-gate-pays-once.habit.md:7)). The target here is **two different stewards**, each retaining authority over disclosure and reuse.

The parent plan requires source delivery before gate enrollment, then gate delivery before enabling reuse. It permits explicitly granted modeled stewards but separates that rehearsal from production standing ([parent plan:30](2026-12-06-on-demand-source-and-shared-builds-plan.md:30), [parent plan:40](2026-12-06-on-demand-source-and-shared-builds-plan.md:40)). This draft supplies design and verification protocols; independent review and results belong to the dispatching session.

## Candidate lookup

**Exists.** `gate-evidence.mjs` filters sibling candidates by project, closure and admission, then checks each candidate’s binding and selecting changes ([gate-evidence.mjs:1230](../../../orchestrator/gate-evidence.mjs:1230), [gate-evidence.mjs:1269](../../../orchestrator/gate-evidence.mjs:1269)). `epr peer verdicts` reads folded records from admitted sibling devices ([peer.rs:2171](../../../../elohim/eprfs/epr-cli/src/peer.rs:2171)). Artifact fetching already distinguishes discovery from authority: family lookup discovers compatible targets, while installation requires reconstructing the candidate key over local input ([family.rs:1](../../../../elohim/eprfs/epr-cli/src/artifact/family.rs:1), [family.rs:1-2](../../../../elohim/eprfs/epr-cli/src/artifact/family.rs:1)).

**Missing.** These paths do not supply discovery across stewards or a general two-phase lookup over observed dependencies. Target-family matching is narrower: it permits differences only in `target.*` ([family.rs:14](../../../../elohim/eprfs/epr-cli/src/artifact/family.rs:14)).

**Smallest next step.** Specify a bounded, report-only lookup for one enrolled operation. First discover candidates by stable method/toolchain identity; then validate each candidate’s complete observation set against the consumer’s pinned source and environment. Discovery must grant neither artifact access nor reuse authority. Keep observation-format and indexing choices open.

**Protocol.** Require an unrelated-file change to preserve eligibility; a discovered dependency change must reject it. Record candidate count, lookup cost and each refusal. These cases follow the parent cache protocol ([parent plan:38](2026-12-06-on-demand-source-and-shared-builds-plan.md:38)).

## Dependency capture

**Exists.** The input audit supplies static hints and explicit declarations, with whole-tree treatment for unaudited recipes. Device-head EPR reads have a specific observation mechanism ([gate-input-audit.mjs:2](../../../orchestrator/gate-input-audit.mjs:2), [gate-input-audit.mjs:19](../../../orchestrator/gate-input-audit.mjs:19), [gate-input-audit.mjs:34](../../../orchestrator/gate-input-audit.mjs:34)). Closure material includes recipes, tools, configuration, compiler identity, gitlinks, reads and environment ([gate-evidence.mjs:1524](../../../orchestrator/gate-evidence.mjs:1524)).

**Missing.** These mechanisms are not a complete runtime dependency transcript. The existing plan explicitly leaves observed-read design to the steward ([baseline plan:140-142](2026-11-19-one-baseline-plan.md:140)).

**Smallest next step.** Define capture coverage for the enrolled operation before choosing an interception mechanism: successful reads, missing-path probes, directory listings, symlink resolution, relevant metadata, executable identities, environment and subprocesses. Bind observations to an immutable input snapshot and the exact method. A producer’s completeness assertion requires an admitted capture boundary; a signature alone cannot establish completeness.

**Protocol.** Change an included file; create a previously absent higher-priority include; change a consumed directory listing, environment value or toolchain. Each must reject reuse. Interrupt capture or mutate inputs during execution and require an incomplete result, following the parent requirement that incompletely observed operations remain ineligible ([parent plan:38](2026-12-06-on-demand-source-and-shared-builds-plan.md:38)).

## Output verification

**Exists.** Typed peer verdicts verify derivation-note CID, signature, signer claim and the output tree containing `result.json`. The gate separately requires a full keyed pass and matching local method/input ([verdict_derivation.rs:9](../../../../elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs:9), [gate-evidence.mjs:1166](../../../orchestrator/gate-evidence.mjs:1166)). Artifact fetching verifies manifests, chunks and the complete output before installation; unsuccessful installation leaves the destination untouched ([fetch.rs:4](../../../../elohim/eprfs/eprfs-peer/src/fetch.rs:4), [fetch.rs:1308](../../../../elohim/eprfs/eprfs-peer/src/fetch.rs:1308)).

**Missing.** Verifying a verdict’s `result.json` does not verify every build product. The sibling artifact path does not establish a cross-steward binding between declared outputs, the observation set and consumer admission.

**Smallest next step.** Specify that binding using existing CID-addressed derivation and output records. Reuse the artifact verifier for bytes; retain a separate consumer decision about whether those verified bytes satisfy the requested operation. Output-CID fetching must not be presented as a locally reconstructed derivation ([fetch.rs:10](../../../../elohim/eprfs/eprfs-peer/src/fetch.rs:10)).

**Protocol.** Substitute a manifest, corrupt a chunk, omit an output, supply an inaccessible artifact and mismatch the signed result. Require refusal without partial installation. Compare eligible output bytes with the enrolled eager baseline.

## Producer admission

**Exists.** `epr peer verdicts` depends on sibling roster admission. Its derivation reader distinguishes a device-key binding from a channel claim, and the gate currently accepts either binding form ([peer.rs:2171](../../../../elohim/eprfs/epr-cli/src/peer.rs:2171), [verdict_derivation.rs:14](../../../../elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs:14), [gate-evidence.mjs:1173](../../../orchestrator/gate-evidence.mjs:1173)). Core interfaces place trust policy and failure-domain judgment with the reader ([derive.rs:630](../../../../elohim/eprfs/eprfs-core/src/derive.rs:630)). `gate-grant.mjs` defaults to shadow; enforcement is explicit ([gate-grant.mjs:7](../../../orchestrator/gate-grant.mjs:7)).

**Missing.** Another steward’s producer cannot inherit sibling standing. The carry reader expressly documents same-user residual trust and treats remote grant Cites as authenticated statements, not the original grant ([admit.rs:33, 42-43](../../../../elohim/eprfs/epr-cli/src/flow/carry/admit.rs:33)).

**Smallest next step.** Specify the consumer-verifiable chain from producer key to steward authority, operation scope and execution boundary. Keep producer, holder, runner and steward distinct. Leave acceptable bindings and required independent evidence to the steward.

**Protocol.** Exercise an unauthorized signer, wrong scope, holder impersonating producer, invalid delegation and conflicting outputs. Record admission separately from signature and byte verification.

## Consent

**Exists.** Artifact reach derives from hashed inputs, defaults unknown classes to private and is capped at `self` ([reach.rs:1](../../../../elohim/eprfs/epr-cli/src/artifact/reach.rs:1)). Fetching discovers custody through the person’s other devices ([fetch.rs:30](../../../../elohim/eprfs/eprfs-peer/src/fetch.rs:30)). Carry grants bind the runner to the steward on its pinned roster ([grant.rs:465](../../../../elohim/eprfs/epr-cli/src/flow/carry/grant.rs:465)).

**Missing.** These rules do not authorize disclosure or consumption between different stewards. An execution grant cannot silently widen the artifact reach ceiling.

**Smallest next step.** Prepare the consent contract for steward ruling: who may discover metadata, inspect dependency evidence, fetch sources and outputs, execute, reuse and redistribute. Scope each permission to the relevant operation and resources. Keep raw observations within their authorized work context, as the parent requires ([parent plan:38](2026-12-06-on-demand-source-and-shared-builds-plan.md:38)).

**Protocol.** Withhold each permission independently. Require refusal before the corresponding disclosure or effect; verify that a grant for one source root cannot expose another.

## Expiry

**Exists.** Starting under a carry grant checks its current expiry and pinned steward binding ([grant.rs:457](../../../../elohim/eprfs/epr-cli/src/flow/carry/grant.rs:457)). Reusing a carried verdict evaluates authority at the carrier’s `exitedAt`; subsequent expiry or revocation preserves that verdict, while a void denies it ([admit.rs:21](../../../../elohim/eprfs/epr-cli/src/flow/carry/admit.rs:21)). Cross-device verdict clocks do not determine ordering ([gate-evidence.mjs:1235](../../../orchestrator/gate-evidence.mjs:1235)).

**Missing.** Historical permission to execute does not answer whether another steward may fetch or reuse the output now. Cross-steward admission lifetime, revocation freshness and offline behavior remain unspecified by these paths.

**Smallest next step.** Separate execution-time validity from present disclosure and reuse validity. Draft the decision table without choosing TTLs, clock tolerance or revocation semantics.

**Protocol.** Cover expiry before execution, during execution and between execution and reuse; revocation and void; stale authority information; and clock uncertainty. Preserve the existing carry interpretation unless the steward explicitly changes it.

## Unobservable inputs

**Exists.** The method descriptor declares tools, execution specification, paths, non-path inputs and determinism; deserialized projected roots remain writer claims ([derive.rs:31](../../../../elohim/eprfs/eprfs-core/src/derive.rs:31), [derive.rs:89](../../../../elohim/eprfs/eprfs-core/src/derive.rs:89)). Static audit fallbacks cover repository uncertainty, not every ambient dependency ([gate-input-audit.mjs:19](../../../orchestrator/gate-input-audit.mjs:19)).

**Missing.** These declarations do not prove complete observation of network responses, clocks, randomness, host services, credentials or subprocess behavior.

**Smallest next step.** Give the enrolled operation an explicit coverage inventory. Each dependency must be pinned, constrained by the execution boundary, or classified as unobservable. Incomplete coverage makes cross-steward reuse ineligible, as required by the parent ([parent plan:38](2026-12-06-on-demand-source-and-shared-builds-plan.md:38)).

**Protocol.** Inject an ambient dependency and a capture failure; require ineligibility rather than a false hit. For rollback, disable the proposed cross-steward consumer path, retain evidence, and invoke the ordinary local gate. Verify that rollback does not depend on unavailable peers or disable gate checks; artifact fetch already specifies local computation on a gap ([fetch.rs:30](../../../../elohim/eprfs/eprfs-peer/src/fetch.rs:30)).

## Open questions for the steward

- Which operation and two steward identities should the rehearsal cover? The parent permits modeled identities but requires explicit grants ([parent plan:40](2026-12-06-on-demand-source-and-shared-builds-plan.md:40)).
- Which capture boundary and observation representation are acceptable? Observed-read design remains open ([baseline plan:140-142](2026-11-19-one-baseline-plan.md:140)).
- What authority permits artifact reach beyond `self`, and which metadata may cross ([reach.rs:23](../../../../elohim/eprfs/epr-cli/src/artifact/reach.rs:23))?
- Which producer bindings and independent evidence suffice? The documented single-producer reading applies to the steward’s own devices; higher-reach counts remain unset ([attestation design:536](../specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md:536)).
- What are reuse-time expiry, revocation-freshness and offline rules, distinct from historical execution validity ([admit.rs:21](../../../../elohim/eprfs/epr-cli/src/flow/carry/admit.rs:21))?

**Handoff protocol.** Seal `cites:` after saving; give the independent reviewer the exact revision, brief and rulings. For subsequent delivery, record hits, misses, refusals, transferred bytes and avoided execution, keeping results, technical review and appointed acceptance separate ([parent plan:38](2026-12-06-on-demand-source-and-shared-builds-plan.md:38), [parent plan:48](2026-12-06-on-demand-source-and-shared-builds-plan.md:48)).
