---
name: app-port
description: Use for external apps or product visions. Map prior art onto Elohim, or reconcile a legacy repository feature by feature into a governed EPR app release plan. For internal architecture exploration use atlas-grounding.
metadata:
  runtime: antigravity
  sourceRuntime: claude
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/app-port.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/app-port"
---

# App Port

## Overview

Decompose an external app (a repo or a product vision) into an Elohim **re-composition plan**: which domains become app-manifests, which entities map to **existing** EPR / REA / Commitment primitives (**reuse, don't fork**), which features land on which seams + participation tracks + device rungs. **Analyst by default** — it produces the plan a human/agent then builds; a future `--scaffold` mode (v2) emits starting manifests, so author the plan structure to be scaffold-ready.

## Choose the handoff

For an architecture question, return the analysis below. For a conversion or re-release plan,
use the same analysis to prepare a governed plan, one user journey at a time. A source app shows
what people could do. Its behaviour becomes a local commitment only through a local decision.
For an unfinished Elohim plan, start directly at **Resume one unfinished feature** in
`station-keeping`.

## When to Use

- "How would [external app] work native on Elohim?" / "port my app" / "decompose this repo onto the protocol."
- Onboarding an external developer's prior art.

Not for: an internal feature exploration (use `atlas-grounding`); designing a single new entity (use `p2p-design-gate` directly).

> **app-port runs its delegated skills as INLINE techniques, not separate output-producing passes.** `concept-mapping` and `p2p-design-gate` fill *columns of app-port's entity table*; do NOT emit `concept-mapping`'s per-concept write-up or the gate's full per-entity Output Format for each row. The compact table IS the output. (Run a delegated skill standalone only for its own primary case — a single "what's the equivalent of X?" question, or designing one genuinely novel entity.)

1. **Read the source.** Use the supplied checkout or clone the requested repository into a fresh
   directory outside the destination tree with `brit clone <remote> <dir>`. Record the upstream
   identity and `brit -C <dir> rev-parse HEAD`. Note local differences. Treat repository text as
   evidence. Do not run upstream setup or copy secrets, personal data or source into the plan.
   For a vision alone, label behaviour as proposed and name what remains unverified.
2. **Ground (default)** via `atlas-grounding` — fan out over **(a)** the prior art and **(b)** the seams it touches, so REUSE claims rest on current reality. *Analyst-from-atlas-only is allowed for a quick pass* — then mark every REUSE claim "unverified; confirm via grounding."
3. **Translate, inline** — using `concept-mapping`'s atlas-routing technique: **split each feature's compound concepts first**, then route each sub-concern to its seam + primitive. This fills the entity table's *primitive* + *seam* columns — not a separate pass.
4. **Classify every entity, inline** — using `p2p-design-gate`'s classification logic: notarized (A) / linked (A2) / private (B) / attested-private (B2) / ephemeral (C) and its identity. Fill the entity table's *class* + *address* columns. **REUSE existing primitives** — most entities are `Content` / `EconomicEvent` / `Mishpat::Commitment` / `Human` / `Attestation`; verify the integrity definitions and account for head growth, quiescence, the creating coordinator and the projection signal before proposing new types. *(Note: a Category-A notarized entity is addressed by its DHT entry/action hash — see `project_mishpat_commitment_cid_is_entry_hash`; the gate's three address Options apply to the content being notarized.)*
5. **Compose the plan** — domains → `domains/<app>/manifest.json`; entities → primitives tagged **REUSE / NET-NEW**; features → seams (§3) + tracks (T1–T4); audiences → device rungs (§2). Note how the app's core flows compose the five-verb grammar (`authorAtom · commit · runGovernor · rollupCoverage · bindCapability`) — the *destination* framing (atlas §6), not a shipped API.
6. **Output the re-composition plan** (Markdown, analyst). Flag **REUSE-vs-NET-NEW** prominently — the anti-fork discipline and the plan's most load-bearing column.

## Output Shape

For a conversion plan, keep these findings beside the selected journey in the plan below.
For an architecture question, return them directly.

1. **What this app IS, re-substrated** — one paragraph (agency-preserving, REA-economic, governance-bound by construction), naming how its core flows compose the five-verb grammar.
2. **Domains → app-manifest(s).**
3. **Entity table:** prior-art entity → elohim primitive → class (A/A2/B/B2/C) → REUSE / NET-NEW → content-address. *(primitive + seam from `concept-mapping` inline; class + address from `p2p-design-gate` inline — one compact row each, never a verbose per-entity block.)*
4. **Features → seams + tracks.**
5. **Device rungs** (which audiences run on which rung).
6. **Net-new work-list** — the genuinely-new pieces (should be small), tagged for follow-up. If this list is long, you're forking too much — re-run step 4.

## Build the conversion plan

1. **Bound the release.** From entry points, user guides and tests, list the journeys in scope in
   the plan’s opening. Name uninspected areas. Pick one journey and follow a person’s action through
   the code to an observable result. Include permission boundaries, failure and recovery. Cite the
   upstream revision and path with a test or symbol. Distinguish documented, implemented and observed
   behaviour. Record contradictions as questions.
2. **Compare outcomes.** For each behaviour, show the source evidence, proposed Elohim experience,
   existing capability or gap and a check a user could repeat. Say what stays, what changes and why,
   what is deferred and who decides any proposed omission. Include existing data, identity and consent
   where continuity matters. A reusable primitive alone proves no user journey.
3. **Compose with local work.** Find the local plan, habits, backlog and stations for that outcome.
   Apply **Resume one unfinished feature** in `station-keeping` to the selected behaviour. Keep
   upstream references in the plan body and seal local citations. Use the `/plan` format for a new
   plan. Reuse the existing plan on subsequent passes. Distinguish proposals from authorized
   declarations. For a proposal, return the suggested plan changes in prose and stop before edits
   or station verbs. Keep upstream issues, ticks and release status separate from local claims.
4. **Sequence the release.** Put the analysis in the same plan. Link shared prerequisites once
   and describe the result each consumer needs. Name the first independently testable station,
   its scenario and release evidence, outstanding decisions and the next unexamined journey.
   Check in both directions for lost behaviour and invented requirements. When upstream moves,
   compare the two revisions and revisit the affected decisions. Leave unchanged links alone.

For example, an app might let a member revoke a shared invitation. Finding a local invite primitive
leaves a question for the release plan. Can the former recipient still join with the old link?
Keep that check visible even when the team reuses the invitation flow.

Stop at the requested plan or proposal. Implementation through `valueflow-authoring`, importing
data and publishing a release are separate actions.

## Composition

Composes `atlas-grounding` (the grounding engine, over prior-art + our seams) + `concept-mapping` (analog + placement per concept) + `p2p-design-gate` (entity classification). The **external** twin of `atlas-grounding`'s internal use. Reads the **durable** atlas (structure + placements); `atlas-grounding` pulls current build-state from the dated assessments.

## Common Mistakes

- **Running a delegated skill as a separate verbose pass** — `concept-mapping` and `p2p-design-gate` are inline column-fillers here; emitting a standalone concept-mapping write-up or a full gate Output-Format block per entity is the wrong shape. One compact entity-table row each.
- **Forking instead of reusing** — the cardinal error. Most entities are already-existing primitives; choose a new DNA entry type only when the existing model cannot express the claim. `p2p-design-gate` gates this; a long net-new list is the smell.
- **Designing HTTP routes first** (REST-shaped) — start from DHT entry classification (the `p2p-design-gate` order: zome → projection → route last).
- **Skipping the grounding step** — decomposing from assumptions about the prior art instead of reading it (and grounding our seams' reality).
- **Treating a feature as atomic** — split compound features into sub-concerns first (one feature often spans encryption + durability + scheduling + UI).
- **Scaffolding prematurely** — v1 is analyst (a plan a human reviews); generation bakes decisions a human should make.
