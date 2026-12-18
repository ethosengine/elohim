---
id: "backlog-algedonic-phase2-network-phase3-dedupe"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Algedonic phase 2 (network) + phase 3 (dedupe/burn-down) — the arc after local-first"
slug: "algedonic-phase2-network-phase3-dedupe"
written: "2026-08-10"
author: "claude (phase-1 Task 6 capture, operator-directed)"
status: "backlog"
priority: "medium"
tags: [algedonic, feedback-signal, epr-rea, ci-cd, network, dedupe, research-derived]
cites:
  - "algedonic-feedback-signal | Algedonic Feedback Signal | sha256:d0b1b524dc7240fc | path: genesis/docs/superpowers/specs/2026-08-10-algedonic-feedback-signal-design.md"
  - "algedonic-phase1-epr-local-first | Algedonic Phase 1 | sha256:a70d7eab56d40189 | path: genesis/docs/superpowers/plans/2026-08-10-algedonic-phase1-epr-local-first-plan.md"
  - "algedonic-slice1-delivery-flow | Algedonic Slice 1 | sha256:66054e651d33f3a4 | path: genesis/docs/superpowers/plans/2026-08-10-algedonic-slice1-delivery-flow-plan.md"
  - "vision-gap-limit-governor-stub | Vision-Gap STUB | sha256:14ea8f3e81cd87c8 | path: genesis/docs/superpowers/plans/2026-06-14-vision-gap-limit-governor-stub.md"
  - "project-ghost-declaration-deadlock-batch3 | Batch-3 = ghost-declaration deadlock, not missing anchors | sha256:7fe93f5aae2072bc | path: .claude/memory/project_ghost_declaration_deadlock_batch3.md"
  - elohim/epr-rea/src/epistemic.rs
  - genesis/research/meadows-systems-dynamics-cross-pollination-2026-08-11.md
---

# Algedonic phase 2 + phase 3 — the arc after local-first (2026-08-10)

Phase 1 (`algedonic-phase1-epr-local-first`) closed the loop at the EPR level, local-first: the
devspace producer → stock/limit → addressed signal → consumer pattern is typed, validated, and
demonstrably closed with real pain (`elohim/epr`, `epr-rea`, epr-meta measure mint, habits
renderer). This is the single re-surfacing point for what comes next — phase 2 graduates the
pattern to the network (CI/CD-produced signals), phase 3 burns down what the pattern subsumes.
**Fold new algedonic-arc concerns here — do not mint siblings.**

## Phase 2 — network (graduate the local-first pattern past the devspace)

| # | Item | What + why | Gate/blocker | Owner shape |
|---|------|------------|---------------|-------------|
| 1 | **Runtime-harvest concern threading** (slice-1 Task 3, held) | `evaluate()` needs a context param so exhaustion findings in `runtime-findings.jsonl` carry the same `@concern` address that `ci-harvest`'s `route()` call gives CI findings — the address book (slice-1 Task 1, landed `8a05236a7`) already exists; only the runtime-harvest call site is unwired. Spec [§5 slice 1](epr:algedonic-feedback-signal). | none — bounded, mirrors the landed ci-harvest wiring | quality-deep / small |
| 2 | **Pre-push `[build:edge]` tag / changeset coherence deny** (slice-1 Task 4, held) | One deny clause in the existing pre-push hook makes measurement-by-deploy unwritable at push time — a `[build:edge]` dispatch tag with no edge-relevant changeset in the commit range gets refused, so "just to measure" can't restart the fleet it's measuring. Spec [§5 slice 1](epr:algedonic-feedback-signal). | needs the hook's existing tag-parse surveyed before the deny clause lands | rust-architect / small |
| 3 | **Live CI validation of the ci-harvest concern + no-measure wiring — re-verify the feedstock, don't assume batch-3** | Slice-1 Task 2 (landed `11f334120`) wired the `ci-no-measure` finding class on the no-measure feedstock as understood at authoring time. That understanding has since shifted: the alpha "~2000 unanchored rows" batch-3 residual was **re-diagnosed as anchored rows with phantom declared heads** (dead incarnations wedging the anti-self-election guard), not a missing-anchor/no-measure gap — cured by ghost-declaration decay, commit `a9f9d781b` (memory: `project_ghost_declaration_deadlock_batch3`). Phase-2 planning must re-verify which no-measure causes are still live against the current fleet state rather than planning against the superseded batch-3 backfill framing. Spec [§5 slice 1](epr:algedonic-feedback-signal). **Done-in-wave (final whole-arc review, 2026-08-10):** the unconditional-banner-scan defect is fixed — `collect_build_findings` now always checks the console tail for the NO_MEASURE banner even when failed-test findings already exist for the build, instead of swallowing it behind `if not findings`; see `.claude/scripts/ci-harvest.py` (`_scan_for_banner`, `collect_build_findings`) + `.claude/scripts/_lib/__tests__/ci_harvest_no_measure_test.py`. | needs a live CI run + fresh ledger read before scoping | ci-investigator survey → rust-architect if causes remain |
| 4 | **CI/CD emitting typed algedonic signals tracked by EPRs/epr-meta** (network→local-first) | The devspace producer role (epr-meta measure mint, phase-1 Task 4) graduates to CI/CD pipelines themselves as producers — a pipeline stage becomes a first-class algedonic emitter addressed at an `@concern`, not just the sentinel ledgers mirroring it locally. This is the actual "graduate to network" step the phase-1 plan named and deferred. Spec [§5 slice 2](epr:algedonic-feedback-signal); phase-1 plan operator-steering note. Graduation also carries a referent-translation leg: `bound_ref` is a CID on the wire but the local ledger form is `<policy-id>@<version>#<manifest-relpath>` — a CI/CD producer must translate between the two forms, not assume they're interchangeable. | depends on #3 (re-verified feedstock) and slice-2's zome whitelist (phase 3 #6) | rust-architect design pass |
| 5 | **`bound_stock` determinism decision** | `bound_stock` (epr-rea's fold, phase-1 Task 3) sums in event order, not CID order — two peers folding the same events in different arrival order could disagree by one ULP at an exact band edge on whether the threshold was crossed. `elohim/epr-rea/src/epistemic.rs:136` (`ordered.sort_by_key(\|e\| e.event_cid)`) already sorts by CID for exactly this reason; `fold::fulfillment` has the same unfixed property and has never needed determinism because fulfillment ratios aren't consensus-visible the way algedonic pain crossing a band edge is. Decide (sort-by-CID in the fold, or an explicit tolerance band) **before** the network rung, where cross-peer agreement on crossing matters. Ledgered in phase-1 Task 3's report as a known unknown. | design decision only — no blocker | rust-architect decision **Observability epic 2026-10-08:** determinism now matters — clears and absence breaches cross peers; fold in CID order before any signal is notarized (epic §7 step 4). |
| 6 | **Respite-time / response-time ratio — the algedonic layer's missing denominator** | [Meadows](epr:meadows-systems-dynamics-cross-pollination-2026-08-11) §3.5, credited in the Balaton report to Wouter Biesiot (Groningen): *"A reactor with a response time longer than its respite time is inherently unsafe. So is any system in which problems are generated faster than they can be responded to… **Any system in which the rate of growth of a problem is significantly faster than the rate of response is, quite simply, out of control.** There are only two ways to bring it back… either quicken the response rate (if possible) or slow the growth rate of the problem (or both)"* (Indicators pp.31–32). She calls the ratio *"a critical — and usually critically missing — indicator."* **We measure both halves and never divide them:** `compute_lag_seconds` (`projector/status.rs:148-160`) and `τ_loop` ([coupling-delay](epr:coupling-delay-observed-governed-primitive-design)) are response times; algedonic pain fires on **thresholds crossed**, which is a level signal. A signal saying *"this is getting worse faster than we can respond"* is strictly stronger than *"this is bad"*, because it names the only two available cures and **rules out trying harder** — which is otherwise the default response and is the effort-vs-result trap. Proposed as the graduation criterion past threshold-firing. **Honest bound:** the numerator is only cleanly measurable where both endpoints are one node's clock, exactly as the coupling-delay spec argues for `τ_loop`; the cross-agent case is advisory-only and must be labelled so | Needs the honest-numerator scoping the coupling-delay spec already models for `τ_loop`; composes with #5's determinism decision (a ratio at a band edge has the same ULP exposure) | rust-architect design pass **Observability epic 2026-10-08:** becomes the severity criterion — `critical` only when growth_rate_of_stock ÷ response_rate > 1; otherwise `warn` (epic §6, §7 step 4). |
| 7 | **Absence is a floor breach declared by the expectant holon; `Sense` and `ClearPolicy` enter the type** | A period that closed with no observation is a floor breach whose stock is observations received and whose limit is the kind's `diversity_threshold.min_count`, carried with `Confidence{claim: Witnessed, unknown_reason: NoObservations}`, declared by the holon whose period closed empty, never by the silent producer — the typed inverse of `heartbeat.rs:368` (free storage defaults to 100% on probe failure). The reset is `should_clear(open, now, ClearPolicy{clear_pct, hold_secs})` emitting `algedonic-clear`; the alert rules' `for:` durations (30 m / 6 h in `alpha-doorway-alerts.yaml`) become `hold_secs`. Canon: [Observability epic](genesis/docs/content/elohim-protocol/observability/epic.md) §7 step 4. | Blocked on the first production emitter (the operator's post-observation compare, epic §4); the PrometheusRule file stays as a SHADOW until every alert it would fire was preceded by a signal that reached the holon first. | elohim/epr/src/algedonic.rs + the operator emitter in elohim-storage; small |
| 8 | **`reliance-account-closed@1` emitter with emit and clear hysteresis per holon** (extends row 7) | Minted from [commons composition at scale](epr:commons-composition-at-scale-2026-10-15) §15 MN-10. `should_emit` (`elohim/epr/src/algedonic.rs:381`) has no production caller and no clearing predicate (guidestar spec:342-343). Read the measure per holon at its own reach: a dead cite fires one notice to the holon's person, and repairing it clears that notice without re-firing. Uses row 7's `ClearPolicy`. | Row 7 (`ClearPolicy` in the type); the reliance `CoverageDomain` (dependency-graph entry) | elohim/epr/src/algedonic.rs; small |
| 9 | **`epr feedback` — a person's words about a surface, born discoverable and gathered when asked** (operator, 2026-10-10, during the manual two-workspace device join) | The operator typed `epr device feedback "…"` and `epr device status` on shem and neither existed (`status` and did-you-mean hints landed the same day: dev `2dc2a08e1`, `d2b3ccb01`). Operator's statements: (a) feedback is authored at the CLI, local-first, with an explicit `--reach` intent at authorship; (b) it may be born at a reach that is available for network discovery — a PULL signal, not a push: the network asks "how is everyone feeling about `epr(<hash>:<cli-view-slug>)`" and that question is an event asking peers to aggregate their feedback on that EPR toward a developer peer; (c) a higher reach can carry urgency and become a PUSH signal; (d) the agentic reach gate must apply to this command, so an agent authoring feedback at a widened reach is gated like any other reach-crossing act; (e) EPRs carry every native network signal local-first, and the same feedback is visible when the EPR is viewed in a peer-based app. Agent's interpretation, not yet ruled: the target is the EPR of the command surface (typing it under `epr device` supplies the subject); the carrier is the existing `/elohim/feedback-signal/<target>` topic and `create_feedback_signal`, so this is a door onto the algedonic signal rather than a new record type; aggregation is a projection a steward reads, and pickup as a bug or enhancement is the governance act. Operator's rulings, 2026-10-10: (f) an answer carries BOTH layers — the anonymous measure always (who is experiencing it and why: device, locality, version numbers, tags or categories; and what it is), and the person's words when they pushed them; for words the person did not push, the asker makes a polite ask of that person rather than taking them; (g) the asker is a steward of the code or collective, governed and in good standing, and WHO may collect depends on the stakes the reach gate returns — a sensitive issue is collected with discretion, a zero-day is high stakes and is collected only by a higher-trusted steward ("go get your high-trusted superior to collect"). Agent's interpretation: the stakes class is a property of the feedback set by its author or by the gate, and it selects the standing an asker needs; still to design: what the anonymous measure may contain before it identifies a person on a small network (device plus locality plus version can be one person), and how the polite ask is carried and declined. | p2p-design-gate before any route or entry type; rides row 6 of the phase-3 table (zome `SIGNAL_KINDS` + kind-gates) for the DHT leg; the reach gate leg needs the feedback verb named in the PreToolUse policy table; scenario owed under `genesis/a2o/features/` before implementation | epr-cli verb + storage signal projection; one design pass first |
| 10 | **The app's issue report sends a diagnostic bundle the person has not seen** (one-loop design, 2026-11-27; captured 2026-12-18) | Choosing "report" in the gate-feedback modal collects recent warnings and errors, the current address, the health response and correlation ids, and submits them with the person's text, with no preview (`app/elohim-app/src/app/elohim/components/gate-feedback/gate-feedback-modal.component.ts:201-213`, `diagnostic-collector.service.ts`, `issue-report.service.ts`; read from code on 2026-12-18, not exercised in a running app). That is the opposite of row 9's rule that words and evidence leave only when a person is shown the exact bytes; [the one-loop design](../../../docs/superpowers/specs/2026-11-27-one-loop-for-every-producer-design.md) §4 calls it a present breach of the consent rule and small (§10 item 3). | The steward's decision 3 of that design's §12: whether the preview is fixed ahead of the rest of the loop. No other blocker read. | One app change in the `elohim` pillar with its a2o scenario; closes when the person sees and may edit or drop the exact bundle before it is sent, and declining sends only their words. |

### Row 9 extension — EPR owns experience and feedback (operator, 2026-11-08)

Exceptions and feedback are first-class protocol experiences. A Brit fallback and a failure
loading the Elohim landing page must both be capturable locally, understandable by an agent
acting through that surface, and traceable through repair to a verified change in the original
experience. The operator places the common contract in **EPR**; **Brit inherits and implements
that interface**. This extends row 9 beyond a feedback command. It remains backlog scope, not
a claim that the interface or end-to-end path is implemented.

**Scope clarification (operator, same session).** Compute exceptions are one common channel
of this primitive, not its defining case. The common contract must also admit human-authored
feedback, unmet needs, experienced friction, observations about commitments and their effects,
and evidence of improvement or recovery. These are illustrative channels, not a closed taxonomy
or newly minted signal kinds. Preserve each channel's meaning: feedback is not necessarily an
error, disagreement is not necessarily a breach, and an observation is not automatically a
witness or attestation. The shared loop is experience → local record → interpretation →
consented response and sharing → verified effect; the failure-to-recovery chain below is its
first proving slice. Design the EPR contract from that broader purpose, with compute adapters
implementing it rather than defining it through stack traces, exit codes or mandatory bounds.

**Ownership.** EPR owns the shared feedback contract, lifecycle and consent/reach semantics,
composing the existing observation, algedonic, REA commitment and attestation primitives.
Its device-side implementation must record and read without a repository, HEAD, conductor or
network connection. Brit supplies operation/version context, typed failure or declared bridge,
fallback outcome and replay evidence. LVI supplies composition/lifecycle context; Rakia supplies
build/input and verification evidence; browser and agent-view adapters supply the failed
interaction and its capture. These are consumers/producers of the same contract, not separate
feedback authorities. This follows Brit's existing ownership table in
`elohim/brit/docs/plans/2026-09-27-native-developer-through-line.md`: `epr flow` owns intent,
commitment, attribution, review and acceptance; Brit owns orchestration, not another governance
ledger. Native typed exceptions remain useful; the shared interface records their experienced
effect without replacing each tool's error model.

**Concrete missing joins, inspected 2026-11-08.** The package-authored Brit guard
(`.epr-meta/elohim/packages/hooks/brit-first.json`) returns “fallback recorded in this tool
call” without persisting a record. A guard refusal, a declared Git bridge, a missing capability
and a failed Brit operation must remain distinguishable; the quoted path-history fallback is
a reported capability claim until tested against the named binary. Codex shell-adapter coverage
in this session is explicitly unsupported, not zero fallbacks. The app's
`app/elohim-app/src/app/elohim/services/issue-report.service.ts` posts issue-report content
over HTTP; its logger retains only an in-memory buffer. `genesis/a2o/scripts/look.ts` already
persists browser captures. `epr flow note` already appends CID-addressed records through
`SidecarFlowStore`, but its repository/HEAD requirement prevents it from being the general
offline client interface. Adapt these producers and stores behind EPR; do not start a Brit-only
JSONL ledger or a telemetry service as the authority.

**Local-first reading.**

- **Alone, key on device:** capture a bounded private occurrence, retain the affected surface
  version and evidence, prepare a feedback draft, and sign a fixed submission locally. Transport
  and acknowledgement wait for a recipient; recording and investigation do not.
- **Alone, key held by doorway:** keep the local occurrence and draft across restart; fixing and
  addressing the submission works locally, signing waits. Show “only on this device; not saved
  to your account.” A hosting doorway can read what is sent to it and sign for its participant.
- **Alone, no key:** capture and inspect during the visit; disclose that nothing survives the
  visit. Durable account attribution is not invented for an anonymous visitor.
- **Working version:** author-only feedback draft, separate from the fixed occurrence and from
  published feedback. An agent proposes a draft under its granted scope; widening its audience
  requires the participant's consent or an applicable existing grant.
- **Each kind of state:** selection is device-only; live activity is passing; the feedback text
  is a working version; shared evidence and accepted repair claims are fixed publications.
- **Arrivals:** another authorized personal device adds continuity and learns only the permitted
  records; a peer or collective steward adds corroboration/triage and learns the consented
  submission; an always-on copy adds availability and learns content or ciphertext plus timing
  according to its grant; a doorway adds hosting; a public pool may process approved public
  evidence only, never private diagnostics. Loss of each leaves local capture, drafts and held
  evidence usable. The person's own node can perform the local and signing steps without a host.
- **Shown to the person:** local-only versus shared, unsigned versus signed versus witnessed,
  each copy caught up/behind/unknown, submission pending/elected/not current, and exactly what
  is waiting. A repaired release and recovery on this device are separate facts.
- **Refusals:** no automatic raw command/URL/log upload, no silent reach increase, no publishing
  failure that erases the original local experience, and no recursive error storm if capture
  itself fails. Declare retention and bounded occurrence aggregation; retain visible capture
  gaps. Local collection and sharing are separately governed.
- **Stands as is:** reuse the existing producers, flow records, observations and repair
  commitments. The missing home is an EPR-owned local intake/read contract with adapters.

**P2P design boundary before implementation.** Rebuildable self-sense and priority views are
Ephemeral (C); a retained occurrence or authored draft cannot be called rebuildable merely
because it is local. Its Private (B) holding/source-chain binding needs to be designed with
the browser and native adapters together. A signature alone is not an independent witness.
Consented attestations of outcomes use the existing observation-to-fruit discipline; private
capture adds zero DHT heads, and raw occurrences must not become one public head each.
Budget one-year network cost by admitted incidents/transitions and retention before selecting
the publication carrier. Consent permits sharing; evidence and collective governance determine
earned reach and acceptance. Neither substitutes for the other.

The current `create_feedback_signal` accepts a target ActionHash and returns an ActionHash;
its integrity whitelist does not admit algedonic kinds. Extending that whitelist moves the DNA
hash. The documented interim `CommitmentByState` link returns a link ActionHash and links a
commitment EntryHash to a proof event ActionHash; it supplies discoverability, not proof of
acceptance. Preserve these distinctions when finishing the p2p-design-gate; row 9's earlier
carrier suggestion is not an approved mapping. No new entry type, route or wire schema is
chosen by this note. **SDO/RWA boundary:** a collector may learn only what the participant's
crossing act admits; no cross-holon join of raw activity, no identifying “anonymous” diagnostic
bundle, and no compelled private words. Shared counter-evidence retains its constitutional floor.

**Acceptance chain to make runnable before implementation:** experience → durable private
capture → addressed concern/promise → consented feedback → governed development commitment →
repair and independent verification → delivered version → safe replay of the original
experience → evidence-backed recovery. This is the VSM sense/respond loop through the native
developer experience, not closure by a status-field edit. Brit/LVI/Rakia contribute their
evidence to EPR collectives; qualified stewards can prioritize and accept without owning the
participant's private log. A measured bound crossing may produce algedonic escalation; an
ordinary exception with no declared bound remains feedback, not an invented breach.

The first two stories must exercise the same contract: (1) a Brit fallback with its observed
reason and outcome; (2) a landing-page failure captured with no server reachable, surviving a
signed-in participant's browser restart, then deliberately shared. Both must show repair evidence
and recovery on the affected version. Add restart/offline, duplicate-report, declined-sharing,
missing-adapter and recurrence cases; an unsafe mutation is never automatically replayed.
Backlog priority is a declared read over impact, observed recurrence, workaround cost, unresolved
age, coverage and corroboration. Preserve sampling/attempt denominators; absent capture is
unknown, report volume is not independent attestation, and a workaround is not recovery.

This is a design requirement capture. No runnable scenario, production adapter, new measure,
attestation or green habit is claimed by this update.

## Phase 3 — dedupe / burn-down (slice-2 spec items this arc subsumes)

| # | Item | What + why | Gate/blocker | Owner shape |
|---|------|------------|---------------|-------------|
| 1 | **Vision-gap limit-governor stub supersession check** | `2026-06-14-vision-gap-limit-governor-stub.md` is cited by the phase-1 plan as the band-edge design source; check whether epr-rea's landed `Bound`/`bound_stock` (phase-1 Task 3) supersedes the stub outright or whether the stub still carries live scope the fold doesn't cover. | needs a read-through diff, not new design | quality-deep survey |
| 2 | **`rate-limit-exceeded` wire-schema alignment to the algedonic evidence shape** | The existing `rate-limit-exceeded.schema.json` predates the algedonic `evidence: {stock, limit, bound_ref}` shape (slice-1 Task 6, landed) — align its fields to the same envelope so consumers don't special-case one kind. Source of truth stays the DHT `FeedbackSignal` entry; this is wire-contract cleanup only. Spec [§5 slice 2](epr:algedonic-feedback-signal). | none — schema-only edit + `pnpm run schema:test` | rust-architect / small **Observability epic 2026-10-08:** align `rate-limit-exceeded` to the same evidence shape WITH a typed `sense` (Ceiling|Floor) so a floor is never read as a ceiling (epic §7 step 4). |
| 3 | **C15 algedonic-channel minting in the concern canon** | Slice-2 item, unchanged from the spec: mint the algedonic channel as a first-class C15 concern-canon entry. Spec [§5 slice 2](epr:algedonic-feedback-signal). | rides #6 (zome whitelist) for the entry-type leg | rust-architect |
| 4 | **App-manifest `algedonicHandler` field** | Slice-2 item: the app manifest needs a declared handler surface for algedonic kinds, mirroring how other signal kinds are routed. Spec [§5 slice 2](epr:algedonic-feedback-signal). | none standalone; useful once #6 lands | angular-architect / small |
| 5 | **`.epr-meta` ask-policy on EprKind-birth surfaces** | `elohim/epr/src/kind.rs` and `elohim/sdk/domains/*/manifest/` are where new EPR kinds (including future algedonic sub-kinds) are born; they need an `.epr-meta` ask-policy so a new kind can't be minted without the do/do-not canon (phase-1 Task 2) being consulted. Spec [§5 slice 2](epr:algedonic-feedback-signal). | needs the epr-meta authoring pattern (see `elohim-epr-metafile` skill) | rust-architect / small |
| 6 | **Zome `SIGNAL_KINDS` whitelist + kind-gates + `CounterEvidence` floor routing** | Slice-2's protocol-wiring core: `SIGNAL_KINDS` whitelist extension + kind-gates in `create_feedback_signal` (algedonic requires `evidence` + `bound_ref`), plus `FloorClass::CounterEvidence` routing + property-test extension. This is the DHT-side leg every other phase-3 item assumes. Spec [§5 slice 2](epr:algedonic-feedback-signal). | p2p-design-gate already cleared at spec-authoring (Category A, existing entry type) — needs a zome-change pass | rust-architect shift **Observability epic 2026-10-08:** the whitelist gains `algedonic-approach|breach|clear` with kind gates, notarized ONLY when the target commitment is itself notarized and cross-holon (reach ≥ community); pain about a self-sensed stock is not a notary fact; the absence breach is never notarized alone (epic §7 step 4, §9). |

**Sequencing note:** phase-2 #1-#2 are independent, bounded re-pickups of held slice-1 work and can
land any time. #3 (re-verify feedstock) should run before #4 (CI/CD as producer) — no sense
designing the network producer role against a feedstock assumption already known to be stale. #5
(bound_stock determinism) is a standalone decision, cheap to make now, expensive to discover live
once cross-peer signals exist. Phase-3 items 3-6 are the slice-2 spec's protocol-wiring core and
gate on #6 (zome whitelist) as the shared DHT-side leg; items 1-2 are independent cleanup.

## Review residue (frozen RIDES — final whole-arc review 2026-08-10)

**This file has ONE coordinator for this wave.** Parallel/Codex claimants take
table rows only — never edit this file's structure or other rows. Claim a row
by committing the test change referencing it (fingerprint the claim in the
commit message, e.g. "closes review-residue row 2"); do not restructure or
renumber the table.

TESTS-ONLY unless marked otherwise — production-code changes are forbidden on
these rows; the allowlist column is the write-set.

Numbered `R<n>` (not bare digits) deliberately — this table is NOT part of
the phase-2/phase-3 row count `CLUSTERS.md` tracks via `grep -c '^| [0-9]'`;
a bare-digit lead here would silently inflate that count.

| Item | Exact path allowlist | Constraint | Acceptance |
|------|----------------------|------------|------------|
| R1. `concern_routes` later-active fixture | `.claude/scripts/_lib/__tests__/concern_routes_test.py` ONLY | tests-only | Fixture has two habit blocks: the FIRST is `@concern:`-tagged but `active: false`; the SECOND is `active: true` and also tagged. Expect the resolved concern to be the SECOND (active) block's concern, not the first tagged-but-inactive one. |
| R2. `concern_routes` both-keys context test | same file | tests-only | A single context dict carries BOTH an explicit `concern` key and `active_concern`. Expect the explicit `concern` to win — resolution prefers an explicit address over the inferred active-habit address. |
| R3. ci-harvest banner+taxonomy same-tail budget test | `.claude/scripts/_lib/__tests__/ci_harvest_no_measure_test.py` | tests-only | A single console tail carries BOTH the NO_MEASURE banner AND taxonomy-matching lines. Assert the combined finding count for that tail respects `MAX_CONSOLE_FINDINGS_PER_BUILD` and that the banner finding — being unconditional per this wave's fix — is never displaced by taxonomy matches competing for the same budget. |
| R4. habits cross-concern suppression fixture | `.claude/scripts/_lib/__tests__/habits_status_pain_test.py` | tests-only | Pain is live on concern X while the top-red habit's concern is Y (X ≠ Y). Expect NO headline pain suffix (cross-concern pain must not bleed into an unrelated habit's headline). While in this file: also remove the dead `check_true(..., True)` assertion at ~line 89 (a tautology that always passes and asserts nothing). |
| R5. `deny_unknown_fields` decision on `AlgedonicWire` | none — **NOT tests-only** | production-code decision, deferred | **BLOCKED-BY: slice-2** (zome-gate rung). Do not attempt in this wave or as a tests-only claim; the decision belongs with the slice-2 protocol-wiring pass (`SIGNAL_KINDS` whitelist + kind-gates, phase-3 #6 above). **Observability epic 2026-10-08:** resolved by a typed `sense` inside `AlgedonicEvidence` (deny_unknown_fields once sense is typed). |
| R6. `_scan_console` docstring accuracy | `.claude/scripts/ci-harvest.py` docstring only | done-in-wave | **Done-in-wave (final whole-arc review, 2026-08-10):** the docstring claimed concern is "omitted (never guessed) unless resolved" as if that were `_scan_console`'s own behavior; in fact a resolved-but-falsy/`None` concern can be present on a dict this layer returns (banner path) and the omission-from-the-persisted-entry only happens downstream, in `reconcile`. Docstring reworded to say so; see `_scan_for_banner` and `_scan_console` in `.claude/scripts/ci-harvest.py`. |
