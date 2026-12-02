---
id: feedback-contract-fc13-port-plan
title: "Feedback contract, FC-13 — the plan of the Rust port"
date: 2026-11-30
status: OPEN
steward: human:matthew
author: shem session 3d494616 (Claude Fable 5.2), orchestrating; the plan read from the source by Codex (astra), read-only, with nothing compiled or run
serves: [private-feedback-loop]
cites:
  - "feedback-loop-contract-plan | the plan whose station FC-13 this port completes; its hold was lifted on 2026-12-01 after the designer took positions on the six questions | sha256:d8ee19c794d48a4e | path: genesis/docs/superpowers/plans/2026-11-27-feedback-loop-contract-plan.md"
  - "feedback-contract-fc13-five-questions | the six questions this port waited on; the designer took positions on them on 2026-12-01, none of them the steward's answer | sha256:981d602d57ea3dbb | path: genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc13-five-questions.md"
---

# FC-13: the plan of the Rust port

## The hold is lifted (2026-12-01)

The integrating session held this port on 2026-11-30 because porting the judge would assert
answers to three of the six questions. On 2026-12-01 the steward typed to the designing session:
"don't wait on me.. consult and confer with the other session here." The two sessions conferred, the designer
took positions on the six (recorded in `fc11/undecided.json`, none of them his answer), and the
integrating session lifted the hold, which was its own ruling. Two conditions came with it. The
port enables no sending and no compaction: if a reading would cause either, the port stops and
says so. And its hand-over names each line that rests on a position, so that overruling one is a
known edit. The plan below is as it was written while the port was held; its statements about
waiting are of that day.

## What the port did (2026-12-01)

The port was written the same day against the positions, and not against the device this plan
proposes below for the time the six were provisional: there is no "undecided outcome" and no
filtered slice. `Closed` has the model's place in the order of readings, a closed claim maps to
no summary state, the seventeenth fact is read, and the generated truth table is compared in
full. Summary figures, sending, reclaim and compaction are not in Rust, and the port adds no
write. Every place in Rust that rests on a position carries a comment `// position: <register
id>`, for the positions of 2026-11-29 and 2026-11-30 as well as those of 2026-12-01, so that
overruling one is an edit at known lines. In `elohim/eprfs/epr-cli/`:

- `closed-precedence`: `src/feedback/judge.rs` at the order of readings, at the default reader's
  closed clause and at the dispatch of the alternate posture; `src/feedback/readings.rs` at the
  adapter's posture; one in each of `tests/feedback_judge.rs` and `tests/feedback_readings.rs`.
- `closed-summary` and `closed-with-cure-present`: `judge.rs`, the summary mapping of `Closed`.
- `closed-reading`: `judge.rs`, the `closed` fact and the hold of an author's report.
- `fulfilled-resolution` and `released-tie-cure`: `judge.rs`, the `covered_records` fact;
  `fulfilled-resolution` again at the hold of a tie.
- `closure-admission`, `closure-marker` and `unknown-author`: `readings.rs`, `closing_admitted`.

One thing a person can now see. `epr feedback triage --readings` can print the reading `closed`
for a report its author closed, with two notes, and it reads every tie as unreleased and says
so, because the real store has no reader of fulfilment. That is the only person-visible change
in the port.

Two things to know when the lives' form next changes. The readers of the lives and of the
generated stock are strict: an unknown key or event is refused, not skipped. And a retire's
`ruling` is read as exactly the two shapes the lives use, `true` and `"person"`; `false`, `null`
and any other value are refused, and a test says so (`LifeRuling` and
`a_retire_ruling_is_true_or_person_and_nothing_else` in
`elohim/eprfs/epr-cli/tests/feedback_readings.rs`). The counts in
the plan below are of 2026-11-30 and are stale; the tests pin today's, taken from the fixtures.

## Why this was held

Station FC-13 taught the judge's model a closed report and a released tie. The Rust judge is not ported, on the integrating session's ruling of 2026-11-30. In Rust the order of the readings and what each reading sends are code (`judge.rs`, `read` and `summary_state`), so a port that knows the reading `closed` asserts an answer to two of the five questions that are the steward's (`fc13-five-questions.md`), whichever lives its tests leave out. A staged port would have changed nothing a person can see: no reader of fulfilment exists, and a closed unit is the contested case. So the port waits for his answers and is done once.

What follows is the plan as a read-only agent wrote it from the source on 2026-11-30, at commit `e9bcea980a498cab6556461c44fd0164bcb46374` of branch `feedback/fc13b`. Nothing in it was compiled or run: its list of what fails is derived from reading the tests. Its option of a staged port with an explicit undecided outcome is the one that was not taken. Its counts are the ones a port's tests should assert, and they must be recounted if the lives change before the port.

## The plan, as written

The port needs an explicit boundary for undecided outcomes. Filtering lives alone does **not** prevent Rust’s truth-table test from asserting provisional precedence.

References below: **J** = [judge.rs](elohim/eprfs/epr-cli/src/feedback/judge.rs), **JT** = [tests/feedback_judge.rs](elohim/eprfs/epr-cli/tests/feedback_judge.rs), **R** = [readings.rs](elohim/eprfs/epr-cli/src/feedback/readings.rs), **RT** = [tests/feedback_readings.rs](elohim/eprfs/epr-cli/tests/feedback_readings.rs). **M** means `genesis/orchestrator/reading-and-summary-model.mjs`; FC4/FC11 mean the specified sprint directories.

**A. What breaks today**

These are source-derived failures, not executed test results.

| Test function | Expected → actual; failure location |
|---|---|
| JT `live_corpus_precedence_cases` | Successful `Case` decoding → unknown fact `closed`, first at `closed-and-reopened` (FC4 `precedence-cases.json:825`). JT:97–98 fails before comparison at :104. Later cases also contain unknown reading `closed`. |
| JT `live_corpus_reading_to_state` | Nine mappings → ten; :127 fails. Subsequently `closed` cannot deserialize at :130–131. |
| JT `live_corpus_stock_facts_and_readings` | Strict `StockRun` → additional `closedPrecedence` and `provisional`; header decoding fails at :220–222. After fixing that, start stock rejects `closedPrecedence` (:251); records reject `measurement`, then other additions (:298); facts reject `closed` (:307), readings reject `closed` (:283). Columns remain **five**, unchanged. |
| JT `live_corpus_all_fact_combinations` | Known reading vocabulary → `closed` rejected at :332–333. Subsequent obsolete expectations: 16 facts →17 (:337–338), 10 reading entries including null →11 (:340), 65,536 codes →131,072 (:343/:369). ASCII-digit decoding (:357–360) rejects `a`, now the code for `open`. |
| RT `live_corpus_twenty_record_lives_through_the_binary` | 20 selected lives →38 at :958; 68 steps →130 at :959–964. Removing counts exposes unsupported `close`, `fulfil`, `reclaim`, and record-ID commits requiring changes to :906–939. |
| RT `live_corpus_every_emitted_term_matches_the_draft_schema` | First new unsupported event: `close-one-of-two-kept-reports`, step 3, `close`; panic at :939 through :1069. It never reaches its obsolete 66-term assertion (:1086). |

There is **no strict life-step deserializer** here: RT uses `Value` (:948). `figures`, `figuresSource`, `figuresNote`, `provisional`, `stock` do not themselves fail these Rust tests.

No fixture-induced failure identified in `feedback_no_readings::readings_is_refused_in_a_build_without_the_feature` (:15–42). Likewise `feedback_store_lives::code_fixed_lives_use_the_real_store` (:135–278) still receives supported `append/link/reclaim` acts: 18 driven/prefix lives, 50 steps. Its other tests have no changed expectations. JT’s release-order and reading-name tests likewise have no new fixture-induced failure.

**B. Step and stock records**

FC4 steps carry `event, reading, state, rule`, optionally `stock, unchanged, figures, figuresSource, figuresNote, provisional`. Read event/reading, applicable state, stock assertions, unchanged checks, and provisional metadata; explicitly accept but ignore figure expectations for this judge port. Reject unknown keys/events rather than blanket-disabling strictness.

Generated records carry `session, kind, participant, measurement`, optionally `at,id,commitment,closed,authored,fulfilled`; the model also supports `automatic`. `measurement` is `{session,day,bytes}`.

Aggregates carry `cure,participant,at,session,count,detail`, optionally `standsFor`; notes carry `cure,at,count,detail`. Detail contains `dropped,sessions,first-day,last-day,bytes` (M:137–210, 229–254). Read identity, authorship, holds and `standsFor`; figure metadata may remain unused. Validate positive counts without equating count with removals. Historical life `stock` assertions use a projection omitting measurements and usually count/detail, unlike generated stock (M:272–281).

**C. `closed`: code versus oracle**

Rust’s `summary_state` is **code**, J:136–146; mapping data is its test oracle, JT:51–81. Rust precedence is **code**, J:79–129; precedence cases and generated table test it.

(i) Adding `Closed` in the default model order permits exhaustive 131,072-row equivalence and every-combination coverage. But that **asserts provisional counter-evidence-first precedence**, even after excluding provisional lives. Mapping `Closed→None` additionally asserts provisional silence. This option cannot ship unchanged under your constraint.

(ii) Without `Closed`, filter mappings, precedence cases and stock/life replays involving it. Table comparison can exhaust the **closed=false slice**, not all 17-fact combinations or ten readings. The existing JS every-combination check can remain exhaustive as a model check; it proves nothing about Rust’s omitted region. This option also postpones the nonprovisional designer position.

A complete staged port therefore needs `Closed` plus an explicit **undecided outcome** for contested precedence/summary decisions, rather than silently choosing either.

**D. Exact filter and counts**

Use nonempty step `provisional` arrays, validated against FC11 entries having a `provisional` object; reject unknown sources. Six register IDs represent five behaviours, counting `reclaimed-unit` with `reclaim-ends-watch` (FC11 `undecided.json:958,1080,1122,1156,1191`; closed-summary :844).

Exclude the **whole life** if any step is marked. Assert:

- Total: **165 lives / 1,072 steps**.
- Excluded: **20 lives /108 steps**.
- Replayed: **145 lives /964 steps**.
- Only **36 individual steps** are marked; 1,036 unmarked steps are not equivalent to safely independent replays.

Generated stock: **175 runs /1,126 rows**, exclude **20/108**, replay **155/1,018**. Cross-check run marks against source lives (generator:89).

Truth-table rows have no marks. Conservative rule: exclude `closed=true`: **65,536 excluded, 65,536 compared**. Precedence: **5 excluded,73 compared**. Assert exact totals, partitions and nonzero replay; never filter merely on expected reading, since contested rows expect `reopened`/`stale-emitter`.

**E. Real-store adapter**

R:259 must produce `tied`, preserving authored status and commitment identity. Closing recognition can use `store.read()` (:306): an Interpretation with objective `close`, naming existing reports, whose author equals each named participant, with automatic provenance not true. Validate the whole closing act before applying marks (M:116–121).

Recognition is **PORT NOW**; the store’s broader admission is not a reason to postpone it. Store `validate_links` checks evidence/author/summary, not ownership (`elohim/epr-rea/src/feedback_store.rs:189–200`).

No fulfilment reader exists: stock carries `fulfilled=false`/unknown-as-unreleased; explain that limitation in tied-unit notes. Keep the occurrence tally unchanged (R:504–509), preserve provenance notes, and explain ignored closing interpretations. Add no writes.

**F. Ordered edits**

1. **PORT NOW — JT/RT, fixture readers:** explicit metadata types, filters/counts, base-36 decoding; prove with partition assertions. ~120–180 lines.
2. **PORT NOW — J, Stock types/Facts/facts:** independent authored/commitment holds, closed predicate, released-tie eligibility and representation; generated-stock comparisons plus focused closed/fulfilled tests. ~100–150 lines. `Release` unchanged.
3. **PORT NOW — J, Reading/read/summary_state:** `Closed`; explicit undecided contested outcomes. **HOLD:** default contested ranking and `Closed→None`. Prove uncontested readings and pending outcomes. ~40–80 lines.
4. **PORT NOW — R, stock/gather; RT, LifeStore:** tied links, exact record targeting, closing recognition; test close/fulfil independence through pure stock fixtures, new events in test replay, and differing-commitment refusal already enforced by store :207–208. Preserve byte-comparison and no-write checks. ~180–260 lines.
5. **HOLD:** summary figures, sending, reclaim-ending-watch/unit disappearance, latest-note policy. Do not invent fulfilment integration or production event writes.

Estimate: **440–670 changed lines**, mainly tests.

**G. Undetermined**

Runtime failures and final implementation size remain unverified. No cargo, gate, commit or file write ran. The steward’s pending decisions cannot be inferred from generated expectations.
