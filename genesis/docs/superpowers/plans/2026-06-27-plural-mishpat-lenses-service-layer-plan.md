---
title: "Plural Mishpat Lenses over an EPR — service-layer vertical slice (DNA teeth → DAO → service → route)"
id: plural-mishpat-lenses-service-layer-plan
status: claimed-not-verified
serves: [planning-converges, plural-lenses-remain-visible]
verified_by: "PARTIAL 2026-11-26: Storage legs of S2–S8 only. S1 conductor proof absent. Steward device own signed gate:elohim-storage attestation success:true at bd7b1094a60a (2026-10-26), a descendant of 7ff99ebcd on origin/dev (mishpat_commitment_facing.rs and elohim-facings lens_affinity.rs present). NOT covered: S1 sweettest on a 1-conductor stack and S9 live render on household-nodes, the plan own open gap; the checked FIXED boxes are not evidence. Status stays claimed-not-verified."
class: protocol-canonical
domain: D7
sprint: vision-deferred   # D7 collective-governance ranks below the household seed; this is the read+write vertical proof, not a scheduled sprint
topic: [governance, mishpat, lens-market, service-layer, facing-adapter, dao, diesel, projection, author-lens, affinity, contention, regime-drift, hash-neutral, vertical-slice, household-nodes]
refines:
  - genesis/docs/superpowers/plans/2026-06-27-plural-mishpat-lenses-wave1-plan.md
  - genesis/docs/superpowers/specs/2026-06-27-plural-mishpat-lenses-over-epr-design.md
cites:
  - plural-mishpat-lenses-wave1-plan | the parent Wave-1 plan; THIS plan sharpens its storage legs (T1/T3/T4/T5/T10/T11) into one bottom-up testable vertical slice and DEFERS its T6-emit/T7/T8/T9 (breach-emit, ballots, elections, bounty) | path: genesis/docs/superpowers/plans/2026-06-27-plural-mishpat-lenses-wave1-plan.md
  - plural-mishpat-lenses-over-epr-design | the charter spec; the entity model (I5 classes), the binding-key (A3 slug-id), and the §8 regime-drift fusion | path: genesis/docs/superpowers/specs/2026-06-27-plural-mishpat-lenses-over-epr-design.md
  - resilience-facings-select-fold-aggregate-design | the select-fold-aggregate facing idiom (free-fn static dispatch, no-diesel firewall) the lens facing-adapter follows | path: genesis/docs/superpowers/specs/2026-06-19-resilience-facings-select-fold-aggregate-design.md
  - elohim/elohim-storage/src/db/mishpat_commitments.rs
  - elohim/elohim-storage/src/db/models.rs
  - elohim/elohim-storage/src/services/mishpat_commitment_facing.rs
  - elohim/elohim-storage/src/mishpat_projection.rs
  - elohim/elohim-storage/src/signals.rs
  - elohim/elohim-storage/src/api/mod.rs
  - elohim/elohim-storage/src/api/resilience.rs
  - elohim/elohim-storage/src/views_convert/lamad.rs
  - crates/elohim-views/src/lens.rs
  - elohim/elohim-facings/src/folds/lens_affinity.rs
  - elohim/elohim-facings/src/folds/lens_contention.rs
  - elohim/elohim-facings/src/folds/lens_selector.rs
  - elohim/holochain/dna/mishpat/zomes/mishpat/src/commitments.rs
  - elohim/sdk/schemas/v1/views/lens-market-view.schema.json
# Environment requirements are per check. Live requires household-nodes.
---

# Plural Mishpat Lenses — service-layer vertical slice

## What remains to verify

A member should see two schools’ readings of one EPR together, even before
anyone votes. Neither school gains authority by ranking first. The June
implementation and October storage gate support part of that promise.
**The conductor and live market still need proof.**

- [ ] **Lenses** — Reconcile the lens service claims with their verification boundaries (serves planning-converges)

Trace every historical claim to evidence or a named gap and every new check
back to a source. Require a fresh reading, independent review, appointed
acceptance and unchanged authoring replay to close planning. The following
product checks can stay open. This review authorizes planning only. New
product tests, fixes and live runs need separate authorization.

Use [the planning shift guide](../../../agentic/SHIFT.md#local-planning-pilots)
for review and replay. To see what must pass first, run
`epr flow planning --on <plan> --dependencies` with this file’s repository
path. A task can appear for discussion in `flow context` while it still
waits for another result.

**Unscheduled work awaiting placement.** The plan steward still needs to
locate or assign backlog addresses for the selection writer
(`lens-selection-write-path-slice`, §A6 and finding #6), the shared anchor
helper (finding #9) and the duplicated loader error policy (finding #10).
Until then, keep these three asks here. Seeded selections can exercise
the fold without establishing that members can record a choice in production.
The two cleanups can proceed independently of the live check.

For authorized implementation, keep the June checks for every affected
project. Run the applicable sweettest, formatting, Clippy with warnings
denied, binding export, schema contract and A2O checks.

- [ ] **Conductor** — Verify author-lens on one conductor (serves plural-lenses-remain-visible)

Pass when the conductor rejects malformed input, accepts valid input and
the returned `entry_hash` matches the entry retrieved by `action_hash`.
Record both hashes. To verify the original coordinator change, build
Mishpat at `f43e7f89b` and its child `7ff99ebcd` with identical build
settings and DNA modifiers. Require identical DNA hashes. A comparison
with today's dev branch cannot isolate the June change. Record the revision
used for the current conductor test separately.

- [ ] **Storage** — Recheck projection, market and generated bindings (serves plural-lenses-remain-visible)

Add the missing tests below. Keep failures open for repair and rerun the
storage gate and the storage checks for S2–S8 on one revision.
Include early revocation, schema checks on the assembled market and an
actual HTTP 200 body, and a byte comparison of both bindings. Other checks
can proceed while the lens policy steward decides what a member should see
when an aim is missing. Keep Storage open until that ruling is recorded and
tested.

- [ ] **Live** — Observe both schools in the household lens market (serves plural-lenses-remain-visible)

For each real write, match `lenses.cid` to `entry_hash` and `dht_anchor_hash`
to `action_hash`. Check the actual screen shows both schools and aims side
by side without a winner, including at zero votes. A response alone cannot
establish rendering.

Start Conductor and Storage independently. For this pilot we require both
checks to pass on the same revision before closing Live, including the
missing-aim ruling and its test. These extra conditions keep evidence
comparable. The original two-school scenario uses two known aims.
Run the authorized scenario on that revision against a live household
stack, locally or on the Matthew pod, as S9 permits. Record the actual
doorway URL, signed-in viewer scope and observations. The launcher can
set `E2E_DOORWAY_ALPHA` from `DOORWAY_URL`. The variable name alone
cannot identify the deployment.

The target is the member’s lens market for `epr:lamad-spa`. Show
the Georgist and Beerian readings from the two-school scenario. The app
search found generated market types but no confirmed screen route. Locate
the actual route first. If the view is absent, leave Live blocked until a
separately authorized product change provides it.

| Original work | Evidence and limits at the planning review | Next check |
| --- | --- | --- |
| S1 | The Mishpat coordinator has validator tests for valid and malformed payloads. Calling the validator directly leaves the conductor path untested. | Conductor must exercise both cases through `create_commitment`, check the returned entry hash and compare DNA hashes. |
| S2–S4, PR2–PR3 | The gate recorded above at `bd7b1094a60a` covers storage. The current tree includes synthetic signal tests in `signals.rs`, role checks in `mishpat_projection.rs` and replay tests in `db/lenses.rs`. | Storage must preserve the anchor and revocation on replay and exclude revoked, unanchored and out-of-scope rows. |
| S5–S7, PR1 | `services/lens_facing.rs` tests seeded lenses and degraded rows. `api/epr.rs` selects the route. The `http.rs` manifest check alone cannot establish hosted reachability. | Storage must check the schema and empty scope. Live must exercise the actual doorway. |
| S8 | `f43e7f89b` records code generation. Both generated view files exist. | Storage must regenerate both bindings and compare bytes before claiming freshness. |
| S9 | The [two-school scenario](../../../a2o/features/qahal/plural-mishpat-lenses.feature) remains `@wip`. A seeded response skips authoring and signal delivery. | Live must follow two real writes through projection and show both schools and aims together. |

- [ ] **PR5** — Separate disagreement across schools from contention within a lens before Wave-1 T7 (serves plural-lenses-remain-visible)

Before Wave-1 T7 supplies verdicts, demonstrate that two unanimous schools
that disagree produce no within-school split. Include a split within one lens
as a positive control. This check can proceed independently of Live.

The S4 migration stores raw `lens_selections` and `lens_verdicts` as operational
inputs. Check that storage computes affinity and contention on read. The
June table names describe the proposed outputs. Empty inputs can yield a
valid zero-vote market without exercising the deferred write paths.

The [PR4 backlog](../../../data/timeline/backlog/lens-version-dag-policy-dependency.md)
calls the design sealed and marks it SPECCED. The [draft version policy](../specs/2026-06-27-lens-version-dag-epr-policy-dependency-design.md)
still says Draft. Ask the steward to reconcile those statuses.
Keep all heads visible until a declared binding selects one. PR5 must pass
before Wave-1 T7 supplies verdicts. Live can proceed without PR5. The current contention fold pools verdicts
by scope, so disagreement between schools can look like a split within one
school. The fold must count verdicts separately per lens to pass PR5.
The market schema exposes one `contentionIndex`. The lens policy steward
must decide how to summarize the per-lens results or whether to expose
them separately. Keep that decision with PR5.
PR4 and PR5 can both remain open for the zero-vote observation. Section A6 retains
the separate selection, ballot, election, breach and bounty work.

### Missing tests and open decisions

Write the conductor test for both payloads. The only `author-lens` reference
found in the DNA source was in the coordinator. Wire the market steps for
the two-school scenario before counting a live run. The route classification
and a schema check on a hand-built view leave two gaps. Validate the assembled
market and the body of an actual HTTP 200 response against the schema.

Deliver a revocation before its lens and verify that the lens stays out of
the market when it arrives. Replaying an existing row misses this case.
The insert in `db/lenses.rs` takes the incoming revocation time. It can
miss an earlier revocation if the incoming lens lacks that time. Reproduce
this suspected defect through the signal path before judging the outcome.
Also try a valid telos without a summary.
The current view can mark it valid with a blank aim. Ask the lens policy steward what the member
should see before counting that case as proof of visible aims.

For PR5, compare two unanimous schools that disagree with a split within
one school. For the selection write path, verify isolation by `h_app_id`
before sharing rows across apps. Keep that work open even if the version
policy lands. Confirm the policy’s approval status with its steward before
treating the draft as binding. Verify the current ballot vocabulary before
implementing the historical A6 proposal.

## Original design and implementation record

The June inventory below describes the tree **before** `7ff99ebcd`. See
“Decomposition status” for the actual file locations. The eleven checked
items (PR1–PR3 and S1–S8) and two open items (PR5 and S9) retain their
original marks as text. Their historical claims carry no new acceptance.
The October descendant recorded above supersedes the June merge reminder
for that revision. No new merge or deployment is part of this review.

**Compose, don't fork.** This plan does **not** re-spec anything. It takes the
[Wave-1 plan](2026-06-27-plural-mishpat-lenses-wave1-plan.md)'s storage legs and re-orders them as **one
bottom-up, end-to-end testable vertical slice**: the *service layer the operator asked for*, plus everything
underneath it that does not yet exist. On-disk audit (2026-06-27) confirms the scaffold commit `b8e902e6d`
landed only the **pure ends** — folds (`elohim-facings`), the contract (schema + `LensMarketView`/
`LensBindingView` + `contention-breach` signal + generated TS), and the docs. **The DAO does not exist**: no
tables, no migrations, no `db/*.rs`, no `find_lenses_governing_epr`, no projection, no facing service, no
route. So "the service layer above the DAO" requires building the DAO underneath it.

**Slice boundary (operator decision 2026-06-27 — "include the DNA teeth"):** the full **author → project →
DAO → service → serve** read+write loop. **IN:** the `author-lens` coordinator arm (teeth), the projection
write-arm, the DAO read+write, the facing service, the composite assembler, the route, the ts-rs leg.
**OUT (deferred to the Wave-1 remainder — captured §A6):** elections (T8), ballots (T7), bounty write-path
(T9), and the active `contention-breach` *emit* sweep (T6-emit). Consequence: `regime_status` is rendered
**read-only** (via `classify_regime`), `open_bounty_cid` is always `None` until the bounty leg lands, and
affinity/contention render over whatever selection/verdict rows exist (zero ⇒ a still-valid plural market:
*two lenses surfaced side-by-side, no collapse* — which is the spec's headline demo).

**Why this slice is safe to build now:** it is **fully hash-neutral** (the `author-lens` arm is a coordinator
hot-swap; everything else is storage + manifest data — see §A3), so it deploys without a DNA reinstall and is
provable on `household-nodes`.

---

### Part A — Historical architecture

Do not execute this inventory. Use the implementation changes in “Decomposition status” and the current checks above.

## A1. Crate placement (unchanged from Wave-1 A1 — fold into existing homes, no new crate)

| Piece | Home (new files marked +) |
|-------|---------------------------|
| `author-lens` validator (teeth) | `elohim/holochain/dna/mishpat/zomes/mishpat/src/commitments.rs` (new `validate_author_lens` + arm) |
| Projection parse + signal-arm | `elohim/elohim-storage/src/mishpat_projection.rs` (`parse_author_lens`) + `signals.rs` (extend the `CommitmentCommitted` arm — **no new signal type**) |
| DAO: Queryable/Insertable structs | `elohim/elohim-storage/src/db/models.rs` (mirror `MishpatCommitment` @ ~L590) |
| DAO: tables + CRUD + scope query | `db/lenses.rs` +, `db/lens_bindings.rs` +, `db/lens_affinity.rs` +, `db/epr_contention.rs` + + migrations |
| **Service layer** (the ask) | `elohim/elohim-storage/src/services/lens_facing.rs` + (mirror `mishpat_commitment_facing.rs` @ L63–82) |
| Composite assembler | `elohim/elohim-storage/src/views_convert/lens.rs` + (`build_lens_market_view`; register in `views_convert/mod.rs`) |
| HTTP route | `elohim/elohim-storage/src/api/lens.rs` + + dispatch arm in `api/mod.rs` (~L170) |
| ts-rs views / signal | already landed (`elohim-views/src/lens.rs`, `manifest.json`) — codegen only |

## A2. The contract is the schema + manifest (backend-authoritative — already landed)

The front↔back contract is the **view schema** (`sdk/schemas/v1/views/lens-market-view.schema.json`, SoT for
field names, validated by `schema_contract.rs::lens_market_view_matches_schema`) plus the **manifest signal
vocabulary** (`sdk/domains/elohim/manifest.json → contention-breach`). Both shipped in `b8e902e6d`. The Rust
view (`elohim-views/src/lens.rs`) CONFORMS; ts-rs `export_bindings` + `schema:codegen:ts` are the mechanical
TS projections. **This plan authors NO new wire shape** — it fills the body underneath an already-fixed
contract. The front end senses/inspires; the backend decides — the seam is locked, so the service body falls
out against it.

## A3. Projection-class + binding-key contract (the two load-bearing rules; spec I5 / A3)

- **A-class** (`lenses`): `cid TEXT PRIMARY KEY` (= **entry_hash**, the read/scope key — *never* action_hash),
  nullable `dht_anchor_hash` (NULL ⇒ un-notarized, fail-closed), source-of-truth = DHT. Migration template:
  `2026-06-09-000000_mishpat_commitments/up.sql` (has `dht_anchor_hash TEXT`). Upsert template:
  `db/mishpat_commitments.rs::upsert_with_anchor` (L35–94, conditional anchor rewrite).
- **C-class** (`lens_affinity`, `epr_contention`): **no `dht_anchor_hash` column**, slug PK, `Queryable +
  Serialize` only, recompute path = a facing fold. Migration template:
  `2026-06-10-020000_concentration_snapshot/up.sql` ("DELIBERATELY NOT DHT-ANCHORED").
- **Binding key = EPR slug-id** (`epr:lamad-spa`), NOT the dag-cbor CID. `find_lenses_governing_epr` mirrors
  `db/mishpat_commitments.rs::find_active_delegates_compute` (L172–187: filter action + scope slug + state +
  revocation + anchor-not-null, order desc) — a pure SQL scope projection, zero new DHT anything.

## A4. Hash-neutrality ledger (the deployment contract for THIS slice)

| New thing | Class | Verdict |
|-----------|-------|---------|
| `author-lens` arm + `validate_author_lens` | coordinator action | **HASH-NEUTRAL** (`update_coordinators` hot-swap) |
| `parse_author_lens` + `CommitmentCommitted` signal-arm | storage projection | **HASH-NEUTRAL** |
| `lenses`/`lens_affinity`/`epr_contention` tables + CRUD + `find_lenses_governing_epr` | storage | **HASH-NEUTRAL** |
| `lens_facing.rs` + `build_lens_market_view` + `api/lens.rs` route | storage | **HASH-NEUTRAL** |
| ts-rs codegen of the landed views | codegen | **HASH-NEUTRAL** |

**No integrity bytecode is touched** ⇒ no DNA hash move ⇒ deploy by coordinator hot-swap, no agent re-key.

## A5. Gospel guardrails (non-negotiable — carried from Wave-1 A5)

- **`cid == entry_hash`** (read/scope key); `action_hash` is *only* `dht_anchor_hash`. Returning action_hash
  as CID passes per-task tests but silently breaks every scope projection.
- **Closed coordinator default** — `author-lens` MUST get a `validate_commitment_payload` arm or
  `create_commitment` rejects it; do **NOT** add a `commitment_action_requirements` integrity arm (that is
  the hash-moving line). Commitments are immutable → lens versioning = new `create` + `version_parent`.
- **Fail-closed per row** — an unparseable/invalid lens degrades *its own row* (`filter_map` + `warn!`,
  template `db/rea_commitments.rs`), never empties the lens set (the EprRouter lesson:
  `[[project_epr_router_empties_on_poisoned_scope]]`).
- **Cross-namespace `h_app_id` consistency** — selection/affinity rows that join household/agent data use one
  consistent `h_app_id`; never raw-compare `agent_cid` against a transport id (the resilience-card dormancy
  precedent: `[[project_dataplane_next_lens_diversity_placement]]`).
- **NO `is_service_path` gate in elohim-storage** — that shadow gate is doorway-only
  (`[[project_doorway_main_route_needs_is_service_path]]`); storage routes match inline via the `api/mod.rs`
  prefix dispatcher. (If/when doorway proxies `/api/v1/epr/.../lens-market`, the doorway gate applies there.)

## A6. Complementary work captured (kept OUT of this slice's scope — backlog)

- **Ballots (T7), elections (T8), bounty write-path (T9), contention-breach emit-sweep (T6-emit)** — the
  Wave-1 remainder. This slice renders `regime_status` read-only and `open_bounty_cid: None`; those legs make
  affinity/contention non-trivial (real intensity input) and light the active breach→bounty renewal loop.
  → already enumerated as Wave-1 plan tasks; no new backlog row needed, but note the dependency: the bounty
  field on `LensMarketView` stays `None` until T9.
  **Frontend sensing (operator note 2026-06-27):** the human voting/intensity *input* surface is **already
  rendered by `psephos`** in the sophia package (`sophia/packages/psephos` — widgets: `dot-vote`,
  `score-vote`, `approval`, `consent`, `ranked-choice`; `psephos-element` web-component bundle;
  `psephos-ballot` skill + `psephos-ballot.schema.json`). Completeness unverified — *sense before building*
  (`[[feedback_frontend_review_eyes_first]]`: render it first). When T7/T8 land, the ballot/election input is
  a **binding to psephos** (its score/RCV/quadratic widgets carry the intensity signal `contention_index`
  reads — spec §8), NOT a new input control. Backend stays authoritative
  (`[[feedback-backend-authoritative-frontend-senses]]`): the ballot **tally** is the B2 attestation the
  folds read; psephos is the sensing/capture layer that inspires the payload shape, never dictates it.
- **Selection write-path** — affinity folds over `LensSelectionRow` (who exercised which lens). This slice
  seeds selection rows directly in the integration test (S5) to prove the fold renders ranked affinity; the
  *production* selection endpoint (a B2 attestation or C-class operational record) is its own slice. → backlog
  one-liner: `lens-selection-write-path-slice`.

---

### Part B — Historical implementation instructions

Do not repeat these steps. See “Decomposition status” for changes in file location and “What remains to verify” for the current checks.

Discipline: **TDD**. Per-touched-tree pre-push gates per task (`[[feedback_sprint_dod_includes_prepush_gates]]`):
storage → `RUSTFLAGS="" cargo nextest run`/`clippy -D warnings`/`fmt` with `CARGO_TARGET_DIR` set
(`[[feedback_cargo_target_dir_for_native_builds]]`); zome → sweettest (`RUSTFLAGS=""`, `just pack`); views →
`cargo test export_bindings`. **CI-green ≠ binding-correct** — the slice closes only on a live `household-nodes`
render (S9).

### S1 — `author-lens` validator (the teeth) · Wave-1 T1
- **Test first:** a Mishpat sweettest: `create_commitment{action:"author-lens", payload:<valid>}` succeeds and
  `<malformed>` is **rejected** (closed-coordinator default); assert the returned `cid == entry_hash`.
- **Implement:** `validate_author_lens(&payload)` + arm in `commitments.rs::validate_commitment_payload`
  (template the existing `delegates-compute`/`sets-authority-arc` arms). Author the payload contract as
  `sdk/schemas/v1/commitments/author-lens.schema.json` (mirror `delegates-compute.schema.json`). **No
  integrity arm** (A4/A5).
- **Verify:** sweettest green on a 1-conductor stack; mishpat DNA hash unchanged vs `origin/dev`.

### S2 — `lenses` A-class DAO (table + structs + anchor upsert) · Wave-1 T3 (DAO leg)
- **Test first:** `db/lenses.rs` test — `upsert_with_anchor` inserts a row with `cid` PK = entry_hash and
  `dht_anchor_hash = Some(action_hash)`; re-delivery with a later anchor is anchor-preserving (no clobber to
  NULL); `find_by_cid` round-trips.
- **Implement:** migration `…_lenses/up.sql` (A-class template, header `-- Source of truth: Holochain DHT …
  Classification A`); `Lens`/`NewLens` structs in `db/models.rs` (mirror `MishpatCommitment` @ ~L590);
  `db/lenses.rs::{upsert_with_anchor, find_by_cid, list_in_scope}` (template `db/mishpat_commitments.rs`).
- **Verify:** storage tests green.

### S3 — Projection write-arm (parse + signal-arm) · Wave-1 T3 (write leg)
- **Test first:** a storage test feeds a **synthetic** `CommitmentCommitted{action:"author-lens", payload,
  action_hash, entry_hash}` and asserts a `lenses` row is upserted (PK=entry_hash, anchor=Some). A malformed
  payload `warn!`-skips that row only (never panics, never empties).
- **Implement:** `parse_author_lens` in `mishpat_projection.rs::parse_commitment_payload`; extend the existing
  `CommitmentCommitted` arm in `signals.rs` to route `author-lens` → `db::lenses::upsert_with_anchor`.
  Per-row `Err => warn!` skip (template `db/rea_commitments.rs`).
- **Verify:** storage tests green; the projection is exercisable **without the DNA** (synthetic signal), so
  S3 stands alone.

### S4 — Forward index + C-class tables (the rest of the DAO) · Wave-1 T4/T5/T10 (DAO legs)
- **Test first:** `find_lenses_governing_epr(conn, epr_slug_id)` returns exactly the lenses bound to that
  slug-id (ignores other scopes, revoked, anchor-NULL); the `lens_affinity` + `epr_contention` C-class tables
  round-trip and have **no `dht_anchor_hash` column** (assert via schema introspection or a compile-time
  Selectable that omits it).
- **Implement:** `db/lens_bindings.rs::find_lenses_governing_epr` (slug-id SQL scope projection, template
  `find_active_delegates_compute` @ L172–187); C-class migrations for `lens_affinity` + `epr_contention`
  (template `concentration_snapshot`); their `Queryable` structs + read fns (`affinity_rows_in_scope`,
  `contention_rows_in_scope`).
- **Verify:** storage tests; a poisoned/extra-scope row proves the query is correctly scoped.

### S5 — Service layer: `lens_facing.rs` (DB → fold → `LensBindingView`) · the operator's ask (a)
- **Test first:** seed (directly) `lenses` + `lens_affinity` selection rows for scope `epr:lamad-spa` with
  two lenses (`georgist`, `beerian`); `build_lens_bindings(conn, scope)` returns **two** `LensBindingView`s,
  affinity-ranked (`lens_affinity::affinity_by_lens` fold), `BTreeMap`-deterministic, **no collapse**; a
  poisoned lens row degrades to `valid:false` (surfaced, excluded from rank) — never empties the vec.
- **Implement:** `services/lens_facing.rs` (mirror `mishpat_commitment_facing.rs` L63–82): `load_*`
  (impure, `&mut conn`, `Err => warn! + Vec::new()`), `to_view` per-row (→ `LensBindingView`), `build_*`
  orchestrator. Imports `elohim_facings::folds::{lens_affinity, lens_contention}` + `elohim_views::*`.
- **Verify:** storage tests; fail-closed-per-row case green.

### S6 — Service layer: composite assembler (`build_lens_market_view`) · the operator's ask (b)
- **Test first:** `build_lens_market_view(conn, scope)` assembles a full `LensMarketView`: `lenses` (S5),
  `contention_index` (`lens_contention::contention_index` fold), `regime_status` (`lens_selector::
  classify_regime` over current vs prior C-class snapshot → `stable|drifting|breached`), `open_bounty_cid:
  None`, `computed_at` (RFC3339, injected — not `Date::now()` in a fold). For an unknown scope it returns an
  **empty-but-valid** market (lenses `[]`, contention `0.0`, regime `stable`), never an error.
- **Implement:** `views_convert/lens.rs::build_lens_market_view` (register `pub mod lens;` in
  `views_convert/mod.rs`). Time injected by the caller (handler) for testability.
- **Verify:** storage tests + `schema_contract.rs::lens_market_view_matches_schema` green (the assembled
  shape validates against the **already-landed SoT contract** — `lens-market-view.schema.json` from
  `b8e902e6d`; this task authors NO new schema, source-of-truth is unchanged).

### S7 — HTTP route `GET /api/v1/epr/{scope}/lens-market` · new (read-projection; **entry type = the S1 `author-lens` DHT commitment**, route follows it)
- **Test first:** a handler/integration test: `GET /api/v1/epr/epr:lamad-spa/lens-market` → `200` + body that
  jsonschema-validates against the landed SoT contract `lens-market-view.schema.json`; an unknown scope →
  `200` empty-valid market (not `404`). This route is a pure read-projection of the A-class `lenses` table
  (notarized in the DHT via S1) — it adds NO entry type and NO new source-of-truth.
- **Implement:** `api/lens.rs::handle(req, method, resource_path, pool, ctx, …)` (signature template
  `api/resilience.rs` L25–60); parse `{scope}` from the path, `get_conn(pool)?`, call
  `build_lens_market_view`, `response::ok(&view)`. Add the dispatch arm in `api/mod.rs` (~L170) routing the
  `epr/.../lens-market` suffix to `lens::handle` (NOT a doorway `is_service_path` change — storage is inline).
- **Verify:** route test green; manual `curl` against a local storage stack returns the shape.

### S8 — ts-rs codegen + From-impls drift-free · Wave-1 T11
- **Test first:** `cargo test export_bindings` from `elohim/elohim-views/` regenerates `LensMarketView.ts` /
  `LensBindingView.ts` with **no drift** (sha256-stable vs the committed generated files); `pnpm run
  schema:codegen:ts` clean.
- **Implement:** any `views_convert/lens.rs` From-impls needed; ensure `INTERFACE_FILES` (already has the
  entry) + the pre-push freshness gate pass.
- **Verify:** generated TS byte-identical to committed; `schema_contract` green.

### S9 — Live proof on `household-nodes` (the real DoD) · Wave-1 T12 (subset)
- **Test first (this IS the spec):** `genesis/a2o/features/qahal/` scenario — *two lenses authored over one
  EPR both surface in the market, side by side, no collapse* (the plural-observation headline). `@requires:
  household-nodes`.
- **Implement:** wire the a2o steps to the S7 route; author two real lenses through the S1 `author-lens` path
  (real signal → S3 projection → S2 table), then GET the market.
- **Verify:** a2o green, **then render the loop live** on a `household-nodes` stack (`pnpm hc:start:seed` or
  the matthew pod): author 2 lenses → `GET …/lens-market` returns both, plural. CI-green ≠ binding-correct.

---

## Definition of Done (this slice)

Historical criteria only. Live supersedes the S9 HTTP check for rendering.
1. S1–S9 green; the author→project→DAO→service→serve loop renders two co-valid lenses over one EPR.
2. Per-touched-tree gates pass (sweettest, `clippy -D warnings`, `fmt`, `export_bindings`, `schema_contract`,
   a2o).
3. **No DNA hash move** — mishpat DNA hash unchanged vs `origin/dev` (the hash-neutral proof; A4).
4. The market renders **live on `household-nodes`** (not just CI).
5. Deferred legs (ballots/elections/bounty/breach-emit, selection write-path) remain captured (§A6), so
   `regime_status` read-only + `open_bounty_cid: None` are *intended*, not gaps.

## Decomposition status (2026-06-27 — landed on `feat/frontend-eyes-sprint` @ `7ff99ebcd`, codegen `f43e7f89b`)

**`[x]` here means CLAIMED, not verified** (decompose convention: a checked box is a *claim* — `checked ≠
done`). S1–S8 are **code-complete and gate-green locally** (fmt + clippy `-D warnings`, schema_contract, 379
`export_bindings` tests, hash-neutral: coordinator hot-swap + storage + manifest, no integrity bytecode → no
DNA reinstall). They remain **CLAIMED-to-VERIFY** until the dev-merge soak + the S9 live render close them.

**Implementation deltas vs the PART A file map** (consolidations; verified against the `7ff99ebcd` diff —
update A1 mentally when navigating):
- **S7 route landed in `src/api/epr.rs` (+67), NOT a new `api/lens.rs`** — the `epr/{scope}/lens-market`
  suffix dispatches from the existing EPR handler. (`api/lens.rs` does not exist; don't grep for it.)
- **S4 C-class tables folded into one `db/lens_market.rs` (+150) + the `2026-06-27-130000_lens_market`
  migration** — not the planned separate `db/lens_bindings.rs` / `lens_affinity` / `epr_contention` files.
- **S6 assembler lives with the service** (`services/lens_facing.rs` +377 + `db/lens_market.rs`), not a
  separate `views_convert/lens.rs`.
- S1 teeth: `dna/mishpat/zomes/mishpat/src/commitments.rs` (+189) + `schemas/v1/commitments/author-lens.schema.json` (+51).
- S9 scenario authored: `genesis/a2o/features/qahal/plural-mishpat-lenses.feature` (+63); the **live render is the open gap**.

**June remaining work (historical). Use “What remains to verify” for current closure.**

The GET in item 1 proves only the response. Live also requires a screen observation.

1. **S9 live render** on a `household-nodes` stack (operator-gated — needs the stack run): author 2 lenses
   through the real `author-lens` path → `GET …/lens-market` returns both, plural, no collapse.
2. **Mishpat sweettest** — the conductor-level `author-lens` proof (rides the ~75min DNA CI gate; validator
   logic already unit+integration covered).
3. **dev-merge** — integrator owns the push/merge (`[[feedback_commit_only_integrator_pushes]]`).
4. Wave-1 remainder (ballots/elections/bounty/breach-emit) stays **captured in §A6, not a gap of this slice**
   — `regime_status` read-only + `open_bounty_cid: None` are *intended*, per DoD #5.

## Post-review gaps (2026-06-27 — `/code-review high`, workflow `wf_15274bda-9d1`; 10 findings, all verified)

The review cross-checks against §A6/DoD#5. **Tier-3 below CONFIRMS the documented deferrals** (not defects).
**Tier-1/2 are real gaps the slice introduced, NOT covered by the deferrals** — tracked here as OPEN so the
ledger stays honest. (Verdicts: 8 CONFIRMED, 2 PLAUSIBLE.)

**Tier 1 — real gaps (close before S1–S8 can move CLAIMED→verified):**
- `[x]` PR1 — **doorway-reachability** — ✅ FIXED (CLAIMED): `epr/{scope}/lens-market` was missing from the `http.rs` route manifest (`build_manifest()`), so on doorway/hosted it fell through to the SPA bootstrap (HTML not JSON) → unreachable except storage-direct/Tauri, S9's hosted render would fail. Registered the route alongside the epr siblings + `test_manifest_builds` now asserts it (RED→GREEN verified). (`[[project_doorway_main_route_needs_is_service_path]]`) @requires:household-nodes
- `[x]` PR2 — **projection guard fail-open on role** — ✅ FIXED (CLAIMED): `parse_author_lens` accepted any non-empty role; since the S1 validator is a coordinator hot-swap, a stale-coordinator peer/replay could store an out-of-enum `role` (e.g. `dictator`) into `lenses.role` (floor/ceiling governance seam). Now re-validates `role ∈ {lens,floor,ceiling}` at the projection layer, fail-closed (2 tests, RED→GREEN; `action` is already routed by the dispatcher so the enum is the real gap). @requires:household-nodes
- `[x]` PR3 — **lens revocation unwired + resurrection** — ✅ FIXED (CLAIMED): the `revokes-commitment` arm only revoked `mishpat_commitments` (0 rows on a lens CID → silent no-op), and `upsert_with_anchor` clobbered `revoked_at = None` on replay (fail-open resurrection). Added `db::lenses::set_revoked_at`, wired it into the revoke arm alongside the commitments call (each no-ops on the other table's CIDs), and made `revoked_at` sticky-on-set in the upsert (mirrors the `dht_anchor_hash` preservation). 2 tests, RED→GREEN. This is the substrate primitive a future "revert/yank" builds on (`[[project_versioned_entity_head_is_declared_dependency]]`). @requires:household-nodes
- ~~PR4 — version supersession~~ **DEFERRED to design (2026-06-27 architect call), NOT a recency bug.** Which HEAD applies to an EPR is a *declared* dependency (package.json/lockfile; cid-pin = lockfile), not a `find_lenses` recency inference; versions are a DAG (fork/revert/merge), the binding picks the head. Surfacing all heads is the honest default until the binding-declaration layer lands. Seed: `genesis/data/timeline/backlog/lens-version-dag-policy-dependency.md` (needs `p2p-design-gate`). `find_lenses` left unfiltered on purpose; `[[project_versioned_entity_head_is_declared_dependency]]`.

**Tier 2 — latent (correct-looking now; wrong when a deferred leg lands):**
- `[ ]` PR5 — **contention conflates distinct lenses**: `contention_index(&verdict_rows, epr_scope)` (lens_facing.rs:171) tallies ALL verdicts in scope regardless of `lens_cid` — two internally-unanimous lenses (one agreed, one disagreed) read as a perfectly-split 1.0 "high contention." Inert in prod today (no verdict producer) but fires false controversy the moment the verdict/ballot write-path (Wave-1 T7) lands. Make contention per-lens. @requires:household-nodes

**Tier 3 — CONFIRMS the documented deferrals (intended per §A6/DoD#5 — NOT defects, captured for closure):**
- `regime_status` permanently `"stable"` — `classify_regime(now==prev)` can't drift without a prior temporal snapshot (finding #5). Matches DoD#5 "regime_status read-only"; lands non-trivial with the T-series temporal snapshot.
- `affinity` inert in prod — `lens_selections` has no producer (migration 130000 DORMANT), so ranking collapses to CID-order outside seeded tests (finding #6). Matches §A6 backlog one-liner `lens-selection-write-path-slice`.

**Tier 4 — quality cleanups (non-blocking):**
- `upsert_with_anchor` is the **5th** hand-rolled copy of the anchor-preserving two-step idiom (mishpat_commitments / rea_commitments / economic_events / content_diesel / lenses) — extract a shared helper before the copies drift further (finding #9). · `load_selection_rows`/`load_verdict_rows` are structural twins with duplicated error policy (finding #10).

## Historical task checklist

Use “What remains to verify” for current closure. Each original mark or FIXED label below records a claim awaiting verification.
- `[x]` S1 — `author-lens` validator arm + payload schema (teeth); sweettest; `cid==entry_hash`; no integrity arm @requires:household-nodes
- `[x]` S2 — `lenses` A-class DAO (**source of truth: Holochain DHT**, projected from the S1 `author-lens` entry; A3): migration + `db/models.rs` structs + `db/lenses.rs` anchor-preserving upsert @requires:household-nodes
- `[x]` S3 — projection write-arm: `parse_author_lens` + `CommitmentCommitted` signal-arm → upsert; per-row warn-skip @requires:household-nodes
- `[x]` S4 — forward index `find_lenses_governing_epr` (slug-id SQL projection) + C-class tables (**source of truth: operational/reconstructable, NOT notarized**; A3) — landed folded into `db/lens_market.rs` @requires:household-nodes
- `[x]` S5 — service layer `services/lens_facing.rs`: DB→fold→`LensBindingView`, affinity-ranked, fail-closed per row @requires:household-nodes
- `[x]` S6 — composite assembler `build_lens_market_view` → `LensMarketView` (contention + classify_regime + empty-valid); schema_contract green @requires:household-nodes
- `[x]` S7 — HTTP route `GET /api/v1/epr/{scope}/lens-market` (**route FOLLOWS the S1 `author-lens` DHT entry type**, not vice-versa; read-projection of the A-class `lenses` table) — landed in `api/epr.rs`; unknown scope → empty-valid @requires:household-nodes
- `[x]` S8 — ts-rs `export_bindings` + codegen drift-free (sha256-stable); pre-push freshness gate @requires:household-nodes
- `[ ]` S9 — a2o qahal plural-observation scenario + live `household-nodes` render of the loop (scenario authored; **live render OPEN — operator-gated**) @requires:household-nodes
