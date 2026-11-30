---
title: The device gives each claim one reading — the plan for slice FB-2
id: feedback-fb2-device-reading-plan
status: active
class: process-meta
process_subdomain: feedback
date: 2026-11-28
steward: human:matthew
author: "Claude (session 3d494616 on shem, Fable 5.2), on the steward's pick of 2026-11-28; inventory read from the code by Codex (astra) and checked where this plan says so"
serves: [private-feedback-loop]
refines: feedback-loop-contract-plan
cites:
  - "feedback-loop-contract-plan | the stations plan whose station FB-2 this plan breaks into four claimable parts | sha256:d3dec467d44f117b | path: genesis/docs/superpowers/plans/2026-11-27-feedback-loop-contract-plan.md"
  - "feedback-as-a-lifecycle-item-design | the design whose section 6 (the judge, rules R1 to R18) this slice ports to Rust without adding a rule | sha256:4598d49df11837ac | path: genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md"
  - "feedback-contract-fc4-reading-and-summary-draft | the note that describes the model, the lives and the draft schemas the Rust judge must agree with | sha256:2e94260657b50a7c | path: genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4-reading-and-summary-draft.md"
---

# The device gives each claim one reading — the plan for slice FB-2

This is the plan for station FB-2 of the feedback loop's stations
(`2026-11-27-feedback-loop-contract-plan.md`): "the device reads the declarations of the
producers it runs and gives each term one reading". On 2026-11-28 the steward, choosing among
offered options for what this work's session takes up next, picked "Plan slice FB-2". The option
read: a plan under the designs' working postures, and no code until he has seen the plan. Later
on 2026-11-28, asked whether he had seen this document and whether code for it may start, he
picked "Seen: start FB-2a and FB-2b (Recommended)" among offered options. That option
said that neither station needs his answers to this plan's two questions, and that FB-2c still
waits on them. On 2026-11-29 he answered both, each by a pick among offered options (they are
told where the questions are asked, below). **So FB-2a, FB-2b and FB-2c are claimable for code;
FB-2d waits on a brit release.**

Words, for a reader who starts here. A **producer** is a tool that reports what went wrong or
right (brit is the first). A **claim** is one declared kind of observation, named by an id the
producer ships in a **declaration** (a file `{"claims": [...], "cures": [...]}`; a **cure** is a
release's statement that it fixed a claim). The **store** is the device's private feedback
store, written by `epr feedback capture`. A **unit** is one claim on this device, named by the
first release that reported it failing. The **judge** gives each unit one of nine **readings**,
tried in this order: `reopened`, `stale-emitter`, `cure-available`, `on-watch`, `retired`,
`superseded`, `review-due`, `unrecorded`, `open`. The judge's design is the lifecycle spec's
section 6 (rules R1 to R18). Today it exists only as a model in JavaScript, in
`genesis/orchestrator/reading-and-summary-schema.test.mjs`, pinned by 140 scripted **lives** of
one claim (960 steps) in `fc4/lives.json`. A **fact** is one of sixteen yes-or-no statements
about a unit (`fc4/facts.json`); what the model holds about one unit is its stock, and this
plan's Rust type for that is `Stock`. The reading is a function of the facts, and
`fc4/precedence-cases.json` holds 73 separate cases of that function alone: a set of facts and
the reading it must give. `fc4/reading-to-state.json` maps each reading to the summary state
it sends and the words a person is shown, and `fc4/term-reading.draft.schema.json` is the draft
JSON Schema of one printed reading. Paths that begin `fc4/` are under the sprint directory,
`genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/`.

Two of the steward's open decisions shape the judge. The one that matters here is decision 10
of the lifecycle spec: whether a claim can close while a **kept** record of it stands (a record
a person wrote, or one a commitment was tied to), without that record's author. When this plan
was written he had not ruled, and the model answered no behind one named switch; that default
was called its posture, and a life can be scripted under either value of the switch. On
2026-11-29 he ruled that it cannot (lifecycle spec, section 16, item 13), so the switch's
default is his ruling now, and the lives under its other value show what he turned down.

## What is true today (checked 2026-11-28, on dev `4199f94d9d`)

- **The store holds records and nothing else the judge needs.** Its record kinds are
  `Occurrence`, `Interpretation`, `CommitmentLink` and `EvidenceLink`
  (`elohim/epr-rea/src/feedback.rs:72-95`, read by Codex and opened by the integrator's reader). An occurrence carries the claim, the
  outcome, the time, the participant, the session key and the emitter
  (`elohim/eprfs/epr-cli/src/feedback/claim.rs:120-147`). It holds no aggregate, no note, no
  declaration, no cure, no validity horizon and no landing time. An older record's `automatic`
  field may be absent (`feedback.rs:167`: "None is historical, unknown capture provenance").
- **Nothing in `epr` reads a declaration**, and the brit on this device cannot print one. The
  device's head brit is 0.3.5 and has no `feedback` subcommand (checked: `brit feedback --help`
  answers "unrecognized subcommand"). Which brit release first ships
  `brit feedback claims --json` is not established here. A declaration that the judge can read
  today is the fixture brit's branch produced (`brit-0.3.10-a99143327.claims.json`, 72 claims,
  no cures) and any file written by hand.
- **The bin store knows what a device runs.** `elohim/eprfs/device-runtime/src/bin_store/`
  holds a registry of the tools the device follows (`mod.rs:125`), each tool's `current` head
  (`lifecycle.rs:56`) and a landing time (`landing.rs:448`). Read by Codex and opened by the
  integrator's reader; not opened by this session.
- **Without compaction, seven of the nine readings can occur.** `on-watch` and `retired` need
  aggregates, which only the retire command makes (stations FB-5 and FB-6, behind FC-11).
  Twenty-five of the 140 lives use no retire event (twenty-one of them under the default
  posture), counted by this session.
- **`epr feedback triage` exists** (`epr-cli/src/feedback/mod.rs:144`, `response.rs`) and the
  lifecycle spec names it as the command that gives the readings (its section 12, FB-2).
- **Where a change lands matters.** A change under `elohim/eprfs/epr-cli/` selects the eprfs
  pipeline and no Edge build. A change under `elohim/epr-rea/` selects the Edge build and six
  more pipelines, so it restarts the fleet (graph-walker, run by Codex for both paths). **This
  slice changes files under `elohim/eprfs/epr-cli/`, in the orchestrator's suite, and one line
  of the root `justfile`, twice** (the list of test targets the `eprfs-live-corpus` gate runs:
  FB-2a adds one target to it and FB-2c another, in separate landings). A change to the `justfile` selects no pipeline and seven gate projects, eprfs not
  among them (graph-walker, run by this session).

## The shape

Three parts, each a pure function or a reader, in `elohim/eprfs/epr-cli/src/feedback/`,
following the pattern of the `feedback recorder` line that `epr device status` prints
(`feedback_recorder_fact` gathers what is on disk, `feedback_recorder_check` is a pure reading
of what was gathered; `epr-cli/src/device/arrival.rs:939-1075`):

1. **`judge::read(&Facts) -> Option<Reading>`** and `judge::summary_state`, pure. `Reading` is
   a closed enum of the nine names; `None` is a unit with no failure on record.
2. **`judge::facts(&Stock) -> Facts`**, pure. `Stock` is what the model calls a unit: its
   records (session, kind `covered` or `kept`, participant, release, time), its declaration
   entries, the head release, and the rest of the model's fields. It carries aggregates and
   notes as data, because the lives do; nothing on a device fills them until FB-5.
3. **A gatherer and the command.** The gatherer reads the store's occurrences and commitment
   links, groups them into units, reads the declarations, and builds a `Stock` for each unit.
   `epr feedback triage --readings [--json]` prints one line per unit: the claim, the reading,
   and the facts that decided it. It writes nothing.

The judge is ported from the model, not designed again. A rule changes in the lives first, then
in the model, then here: this plan adds no rule.

## Stations

- [x] **FB-2a — the judge's reading is one pure Rust function that agrees with the model on every case** (serves private-feedback-loop)

State: its Verify is met as of 2026-11-29. That is a statement about this station's own checks and not the steward's acceptance. The mark rests on two things. One is a reading made on 2026-11-29 by a reviewing agent that the integrating session runs and that did not write the station: it read commit `a0efb9bd7ea86988072c4bca5debd91b215808ef` (the commit as it stood before it was replayed onto dev to land; on dev it is `e60c5e4236d86a6aab48aae8278c955ee98032aa`, and its documents are `a87b18a60105ae4f5e81d08979885c8a1ac4e613`) against the Verify line below and found it satisfied with one limit, that the run of the test target was the author's own. The other answers that limit: the gate of the landing that put the station on dev (dev `94002eec0bdcba126816351613dadfb7502639ef`), run on the device shem by the integrating session, which did not write it, printed "[gate] eprfs-live-corpus: --test feedback_judge passed 5 live leg(s)" and "[gate] eprfs-live-corpus evidence: recorded bafyreignbs2vabk…" (as the integrator quoted them from its push log). Two of those five legs are this station's, the 73 precedence cases and the mapping from a reading to a summary state. The target's one test that reads no sprint file runs in the eprfs workspace gate, and no line of that gate is quoted here. What is built: `Reading`, `Facts`, `read` and `summary_state` are in `epr-cli/src/feedback/judge.rs`, public so that a test target can call them; nothing calls them yet outside that test. On the device that built it the test target's three tests pass, and two faults put into `read` and `summary_state` on purpose each made it fail. The crate keeps a register of its decision points, `elohim/eprfs/epr-cli/seam-registry.yaml`, in which each function that gives a verdict names its answer to the sixteen concern classes of the table below and the test that pins each; `feedback::judge::read` has its row there. That row marks one class answered, the one this station's tests pin (C3, liveness); every class the table below answers through FB-2b or FB-2c is marked partial there until that station is built.

Verify: a new test target, `elohim/eprfs/epr-cli/tests/feedback_judge.rs`, whose tests are named `live_corpus_…`, reads `fc4/precedence-cases.json` and `fc4/reading-to-state.json` and finds the Rust reading and summary state equal to the stated ones for all 73 cases; a case with a fact the Rust type does not know fails the test instead of being skipped. Two things make that test run, and without both it would pass the gate by never running: the eprfs workspace gate skips every `live_corpus_` test (`justfile:831`), and the `eprfs-live-corpus` gate runs only the test targets its recipe names (`justfile:845`, today `flow_cites flow_scope live_manifest_integrity`), so `feedback_judge` is added to that list; and the test file carries a `// gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4` line, as `tests/flow_cites.rs:257-263` does, so that a change to a life keys that gate and not the eprfs workspace. The recipe already fails a named target in which no `live_corpus_` test ran.

- [x] **FB-2b — the facts of a unit are one pure Rust function that agrees with the model at every step of every life** (serves private-feedback-loop)

State: its Verify is met as of 2026-11-29. That is a statement about this station's own checks and not the steward's acceptance. The mark rests on two things. One is a reading made on 2026-11-29 by a reviewing agent that the integrating session runs and that did not write the station: it read commits `4340c6fd5b99c5c72024bb180d805332c0a16a8d` (the generator and its generated files; on dev `23d541a492d231b7c6ac6bab72aa4f6504a4b6a0`) and `9360de0b97e804cb2894523d9e64510d95c34b4f` (the Rust; on dev `7eb7994af9f0a8964fd4d4bb5f58accf49e90a5a`), as they stood before they were replayed onto dev to land, against the Verify line below, and found it satisfied with one limit, that the Rust run was the author's own. The other answers that limit: the gate of the landing that put the station on dev (dev `94002eec0bdcba126816351613dadfb7502639ef`), run on the device shem by the integrating session, printed "[gate] eprfs-live-corpus: --test feedback_judge passed 5 live leg(s)" (as the integrator quoted it from its push log). Three of those five legs are this station's: the facts and reading at every generated step, the reading for every combination of the sixteen facts, and the order of releases. What the mark does not cover is what this station never claimed, said in the paragraph after this one: that real records become the stock these tests read. What is built: `Stock` and `facts` are in `epr-cli/src/feedback/judge.rs` beside `read`; the generator is `genesis/orchestrator/reading-and-summary-stock.mjs`, and the generated file is `fc4/stock.generated.jsonl` (1,014 steps, 287 kB), with two more beside it that this station added beyond its Verify line: the model's reading for every combination of the sixteen facts, and the model's ordering of a table of release values. On the device that built it the test target's six tests pass, and three faults put in on purpose were each caught. The model's event handlers are not ported. The model lives inside a test file today, and importing that file runs its whole suite, so the model first moves, bytes unchanged, to a module of its own (`genesis/orchestrator/reading-and-summary-model.mjs`) that the test imports; the test's table of deliberate faults then reads the module's text. A script in the orchestrator's suite imports the module, replays the lives and writes, for each step, the unit the model holds, its facts and its reading, to one generated file in the sprint directory; a test in the same suite fails when that file is not what the script writes today. The file carries the 960 steps of `lives.json`, each life under its own posture, and, labelled apart, the extra runs the model's test makes of a few lives under both postures (`f-only-kept` and the lives whose names begin `a-commitment-`; the test's lines 394 to 429). The Rust test, in the same target as FB-2a's, reads the generated file.

What this proves and what it does not: that Rust's `facts` equals the model's `facts` on stock the model produced. It does not prove that real records become that stock; that is FB-2c's, and only in part.

Verify: a `live_corpus_…` test finds `facts(stock)` and `read(facts(stock))` equal to the model's at all 960 steps of all 140 lives and at every step of the extra both-posture runs; the model's own test still passes with the model in its module, its fault table killing the same faults; the generated file's freshness test runs in the orchestrator's gate. That gate runs each test in a copy of the tree that holds only the files the test is declared to read, so the test and its reads are added to the list of them, `genesis/orchestrator/suite-reads.json`.

- [x] **FB-2c — `epr feedback triage --readings` gives each unit in the device's store one reading from the declarations it can read, and says what it could not judge** (serves private-feedback-loop)

State: its Verify is met, with two limits, as of 2026-11-29. That is a statement about this station's own checks, on fixtures, and not the steward's acceptance. The mark rests on two things. One is a reading made on 2026-11-29 by a reviewing agent that the integrating session runs and that did not write the station. It read the station's commits as they stood before they were replayed onto dev to land, and went through the Verify line below item by item: the command and its tests (`13a451d557a9044a6168f266365f2153fb7a8fe2`; on dev `b3b73420bd14d2936ababd211bbca2dfe26af21d`), the corrections it had itself asked for (`965fbe3cfcc2ebdb65ae1173b6ed5042567e684d` and `231712b51c9ea06b93dff50f70e419ecd2c9d06c`; on dev `f9a47a5dea24e4b0f80cd98741285d05f1641051` and `113b239e5b5df7a459922cb5ba4dd41620ab2bd6`), and the change that made the schema library an optional dependency (`85fc2ac4fb19a0f26deb67c4d6e70e7b3a658761`; on dev `57a2ff78e92850705e09a9f6d02d2867cc959a92`). It found all six items of the Verify line met, two of them with a limit. The first limit: four of the twenty lives are scripted under the posture in which a machine's record may close a claim, which the command does not have, so they are checked against the lives with the same events under the default posture. The second: a failure from an emitter no view lists, observed after a served head landed, reads `stale-emitter`, which is stated and tested and is this station's rule, not the model's. The other thing is the gate of the landing that put the station on dev (dev `9cf186ff3399a1c1ec1f26a5c36ba0fd6dc09b42`), run on the device shem by the integrating session, which did not write it. It printed "[gate] eprfs-live-corpus: --test feedback_readings passed 2 live leg(s)" (as the integrator quoted it from its push log), and its eprfs gate ran the whole workspace, fifteen of this station's seventeen tests among them; the other two are the live legs that line counts, so all seventeen ran across that landing's two gates. Two earlier tries at that landing were stopped on this station's account, and the journal tells both: two bridge crates' lock files, and a test that lists what a build of `epr` may read (the fix is on dev as `65935f22b39afba06ec432163eddb559a2518102`). What the mark does not cover is in "Not covered by this station" below, and the rules the command was built to are engineering decisions, of which the steward has ruled on one, which outcomes count against a claim. What is built: the command is `epr-cli/src/feedback/readings.rs`, behind the default feature `feedback-readings`, and its tests are `epr-cli/tests/feedback_readings.rs` (seventeen tests, each of which runs the built binary; the two that read this sprint's files are `live_corpus_` tests and run in the eprfs-live-corpus gate) and `epr-cli/tests/feedback_no_readings.rs` (one test, of the refusal in a build without the feature, which no gate runs). The rules it was built to, and their two limits, are under "The rules the command was built to" below. `--readings` is a second output of the `triage` verb and does not share its grouping: `triage` today groups records into experiences (`response.rs:89`), and a reading is of a unit, which is a claim and the first release that reported it failing.

The judge needs more about a producer than its declaration: which release is the device's head for that producer, when that head landed, and which releases are known. A declaration file carries none of the three. In this station they come from one hand-written file, a **producer view** (`{"producer", "declaration", "head", "landedAt", "knownReleases"}`), named with `--producer-view`; the test helper writes one, and a person may. `.epr-meta/feedback-claims.json`, in the directory that holds the feedback policy (the nearest directory at or above the working directory with `.epr-meta/feedback-policy.json`, which every `epr feedback` verb already finds), is read as a declaration with no head: its units cannot read `stale-emitter`, and a cure in it counts whatever its release. Filling the producer view from the bin store is FB-2d.

How a stored record becomes the model's observation is designed in this station and is its least-proved part. The model keeps two orders, and they are not the same thing. One is the order in which the device came to hold its records: the model's tick, which every event advances and which most facts compare. The other is whether an observation was *made* after the head landed: an input on each failure event (`afterHead`), which only rule R11 (`stale-emitter`) reads. They differ for a record that arrives late: life `g-late-own-emitter` is "an old-emitter record made before head landing arrives after the note; no pin lag", and step 4 of `semantic-release-precedence` is a failure from an older release that the device comes to hold after the head landed, marked as made before it, which reads `cure-available` and not `stale-emitter`. A spool note drained days later is such a record. (The spool is a directory in which brit leaves one small file, a note, for each session in which it could not reach epr's recorder; `epr` later drains it, which means it turns each note into a record in the store and removes the file. `epr-cli/src/feedback/spool.rs`.) (The first cut of this plan derived the tick from `observed_at` and `afterHead` from the tick. The integrator's reader showed that this gives `stale-emitter` at that step where the life states `cure-available`. Replayed over the 139 lives the model had at that time (it has 140 now), deriving `afterHead` from the tick changes 42 steps in 19 lives. The lives and R11 agree with each other; the plan's rule was wrong.)

The rules, each from a field the record has: the model's tick is the record's position in this device's own log, which is the order the store returns; `afterHead` is the record's `observed_at` later than the producer view's `landedAt`; the session number is the record's session key, numbered in order of first appearance; a record is `kept` when a person wrote it (`automatic` is false) or a `CommitmentLink` names it, `covered` when capture wrote it (`automatic` is true) and no link names it, and `kept` when `automatic` is absent (question 1 below, and the steward's pick there). The model's `condition`, `horizon` and `watch` events have no source on a device yet (the spec leaves open when a `path:` or `bound:` condition holds and what day a horizon is counted from), so no unit read by this station has a condition cure or a passed horizon. The test helper realises a late arrival as the lives script it: it appends the record after the release, with an `observed_at` earlier than the view's `landedAt`.

Three things this mapping leaves open, named so that a green test is not read as more than it is. A store that has taken in a sibling device's records has no single arrival order; this station reads one device's own log and says nothing about a merged one. The helper chooses the session keys, so the test cannot show that real session keys number the way the model's sessions do; for the model's events that reuse a session (two of the commit lives) the check is circular. And the view's `landedAt` is written by hand in the same form as `observed_at`, while the bin store's landing time is a nanosecond timestamp from another writer (`landing.rs:448`): that the two compare correctly with `observed_at` is FB-2d's to show, and FB-2c passing on a view does not show it.

**Whose clock `observed_at` is, since one reading now rests on it.** A record that `epr feedback capture` writes takes its time from the epr process's own clock at the moment of capture (`claim.rs:139`): this device's clock. A record made from a spool note takes the time written inside the note (`spool.rs:176`, `spool.rs:212`), which brit wrote and which is not the time of the drain; the spool directory can be written by any process of the same user. So for the very record this plan names as the real late arrival, "made before the head landed" is the emitter's own statement. A note writer can date a failure before the landing so that it does not read `stale-emitter`, or after it so that it does, and a failure read `stale-emitter` is not counted toward the claim's burden (lifecycle spec, section 6, R11); a clock that was wrong when the note was written does the same by accident. The rule this plan takes: the judge reads `observed_at` as it is stored, for both kinds of record. Its cost is the one just said: for a drained note one reading, and whether a failure counts, rests on a time the device did not observe. The alternative is to give a drained note the time of its drain. That is the device's own clock, and it is refused here because it loses the fact the model needs: every note drained after a head landed would read as made after it, and a real failure of the release that was then current would be read as this device's lag and not counted. A note is the emitter's claim in every field, its claim id and cause included, and on the steward's own device the floor is the same user's processes; this plan leans on that and says so, and does not ask the steward to rule on it. If he wants it otherwise, the place is this paragraph. No bound is added. A drained record carries no time of its drain, so the only bound to hand is the command's own time of reading, and that would make a reading depend on when it is asked for; nor would it stop a note dated after the landing from reading `stale-emitter`, since any time after the landing already reads as made after it. The reach of all this is narrow today: the drain accepts only notes whose claim is `epr/recorder-unavailable:<cause>` (`spool.rs:172`), so the only records whose time is an emitter's claim are brit's notes that the recorder could not be reached, and the reading at stake is that claim's own. It widens if the spool ever carries a producer's other claims.

Which store FB-2c reads. The command reads through the store's own `read`, whose order for the append-only log is the file's order (`elohim/epr-rea/src/feedback_store.rs:31-60`). Once the store has been reclaimed it is held in another form (`.eprfs/status/feedback/state.json`, read through `generation::read`). The first cut of this plan said the command would refuse a store in that form until its order was known to be the order of arrival. It is known now, from the code: a reclaim writes the surviving lines in the order they had and reads them back unchanged (`elohim/epr-rea/src/feedback_store/generation.rs:282`, `:513`, `:147`). So the command reads both forms. What supports that, said exactly: the order after a reclaim rests on that reading of the code, and no test of this station checks the order of a store from which a reclaim removed records. The twenty lives run on a store in the newer form, so their readings do depend on its order where nothing was removed; and one test runs the command on each form, one of them after a real reclaim, and checks that it succeeds and leaves the bytes alone.

**The rules the command was built to.** Building it meant deciding what this section had left as "designed in this station". They were decided on 2026-11-29 by this plan's author, which is the designing session and not the agent that wrote the code. The build corrected them twice: the agent writing the code (Codex) was told to stop wherever a rule contradicted a life, and it stopped twice before writing a line. They are engineering decisions, like the clock rule, and the steward may overrule any of them.

- *Claim and unit.* A record's claim is its subject; a subject that is not a claim id (the older `brit:<verb>` form, for one) is the claim `<producer>/unclassified`, with the record's own producer. The lifecycle spec says so ("Output that no declaration covers is one claim per producer, `<producer>/unclassified`", section 5.1), and the first build of this command had it wrong: it put every such record under `brit/unclassified`, whatever its producer. The integrator's reader found it. On a store whose records predate claim ids and come from several producers, the first build shows one merged unit where the spec gives one for each producer. A unit is one claim, named by the emitter of its first record that did not pass. A claim with no such record has no unit. Every record of the claim that is an observation (next rule) is an observation of the unit, in the store's order.
- *Which outcomes are observations.* The store has nine outcomes and the model has two events, `pass` and `fail`, where `fail` stands for an observation that did not pass. The mapping: `passed` is the pass. `failed`, `refused`, `reported`, `bridge-declared` and `fallback-declared` are observations that did not pass, because the lifecycle spec's first sentence is "A warning, a refusal or a failure is one observation of a claim", and a report a person wrote is the kept record the design turns on (a report a tool ingests is a covered record like any other captured one, `epr-cli/src/feedback/genesis.rs:169`; that holds in the store's newer form, and in its older form an ingested report carries no provenance and so reads as kept, which its line says); a unit that holds any of the last four says so on its line, with the count of each. `skipped`, `unmeasured` and `unsupported` are not observations: a check that did not run observed nothing, and the model has no event for it. Such a record enters no unit and is listed under "Not judged", one row for each claim and outcome with its count. The first build read every outcome but `passed` as a failure and said nothing; the integrator's reader found it. Whether a record is kept or covered does not follow from its outcome: it follows from who wrote it, as before. So a `refused` record that does not say whether a tool or a person wrote it is read as kept, and under the default of decision 10 it holds its unit open; the line says how many of its records are read as kept for that reason. This rule decides what the steward first sees. It was put to him as a question (below), and on 2026-11-29 he picked it as built.
- *Not judged, listed with a reason and a count, never dropped:* the records of the last rule; a claim whose first failing record names no emitter; a claim in which a later failing record comes from an emitter older than the unit's (the design does not say which unit that record joins); a claim that holds compacted or retired records (a later station reads those); anything else the model refuses.
- *The producer view* is `{"producer", "declaration", "head", "landedAt", "knownReleases"}`, where `knownReleases` maps an emitter, as records carry it, to its version. It serves the claims whose id begins with its producer. Its declaration is checked against the declaration schema before any release is read from it; a refused one is reported with the schema keyword and the place, and its units read `unrecorded`, flagged as refused. `.epr-meta/feedback-claims.json`, if it exists beside the policy, serves every other claim as a declaration with no head. With no head, every cure in it counts, whatever its release: a unit read from it can have a cure the device's head does not hold, which is a state the model cannot reach, and such a unit also cannot read `stale-emitter`. The file does not exist in this repository today. The view's `head` and the versions in `knownReleases` are read by the judge's own release grammar, which is looser than the declaration schema's (it admits a bare whole number, a leading zero and build metadata); the view has no schema of its own, and gets one in FB-2d, where these values come from the bin store.
- *Superseded.* A unit is superseded when the declaration that serves it holds a claim whose `supersedes` list names the unit's claim. No release is consulted: the declaration is the head's, or the claims file's.
- *An unknown emitter.* The lifecycle spec says "An unknown emitter is ordered as the earliest release" (section 6, the list of what the model does not handle), and the model's `known` event changes one flag and leaves every observation its release. So an emitter the view does not list carries the release `0.0.0-0`, and the unit's `known` is false when its own emitter is not listed. The consequence: a failure from an unknown emitter that was observed after the head landed reads `stale-emitter`, because the earliest release is behind any head; observed before it, or with no head, it reads `unrecorded`.
- *Dating.* The model keeps two orders, and a device's store records only one of them against a head: it has no record of where in its log a head landed. The command takes "made after the head landed" from the record's own time against the current head's `landedAt`, and sets the model's `landed` to one less than the position of the first record made after it. The model has its own guard for this, `at > landed`: a failure counts as made after the head only if the device also came to hold it after the head landed. That guard changes a reading at two steps in all 140 lives (`mutation-b-failure-before-head` step 2 and `reviewer-A1-second-cure-before-compaction-then-fail-on-r1` step 7). The command reads both steps as the model does, provided a record the device held before a landing also carries a time before it. A clock that was right gives that.
- *Records.* A failing record is `covered` when capture wrote it and `kept` otherwise, including when its provenance is unknown (the steward's pick of 2026-11-29, recorded under "For the steward" below); session records and commitments follow the model's `fail` and `commit` cases.
- *Output.* One line per unit: claim, emitter, reading, the facts that are true. Under a unit's line, a note for each thing its reading rests on that a reader could not see from the reading: an emitter no view lists; outcomes other than `failed` read as not passing; records read as kept because they do not say who wrote them; records of the same claim listed as not judged; and the dating rule. Then, only when not empty, "Not judged", a count of occurrences, and "Declarations". With `--json`, each unit's `term` is valid against the draft schema of a reading as it stands, and its facts and notes sit beside it.
- *Every occurrence is counted.* Each occurrence in the store ends in exactly one of three places: a judged unit, the not-judged list, or a claim in which nothing failed to pass. The command prints the three counts and their total, and if they do not add up to the number of occurrences it reports nothing and fails. Links and other records that are not occurrences are not in the count. One claim can be in two places, judged for its observations and listed for its checks that did not run, and its line says so. A record whose time cannot be read is named, with its position and claim, in the reason its units are not judged; the store refuses such a record when it is written (`elohim/epr-rea/src/feedback_store.rs:185`), so no test makes one.

Two limits follow from those rules, and the command says each on the line where it bites, as a note, so that a steward who reads a line can tell what it rests on. One: a unit that holds a record from an emitter no view lists says that emitter was ordered as the earliest release. Two: a unit whose newest record that did not pass is from a release behind its head says which way that record's own time fell against the head's landing, with both times, whatever the unit reads. The second limit is real in both directions. A record whose own time says after the landing although the device held it before (a clock that ran ahead, or a `landedAt` written too early by hand) reads `stale-emitter` on a device where the model, which knows the order of arrival, reads `open`. And a failure really made after the landing, stamped before it by a clock that ran behind or a `landedAt` written too late, reads `open` or `cure-available` where the model reads `stale-emitter`. The first build said only the first direction; the integrator's reader found the second.

What the tests show beyond the Verify line: an empty store, in either form, gives no unit and no error; the command leaves every byte of the fixture as it was in every form it has (with and without a view, plain and JSON, and with a view the schema refuses), where the fixture holds the store, its locks, and the cache and state homes the command is given; a producer view with a field it does not define is an error and not a default; that an outcome is read by the rule above and every occurrence is counted (one test that holds every outcome, with the sum checked); that a line resting on two rules at once carries both notes; that a record read as kept for want of provenance is said on its line; that a subject that is no claim id reads as its own producer's unclassified claim; and five deliberate faults, each made alone in the command and then undone, each fail at least one test (unknown provenance read as covered; an unknown emitter ordered late; a record made exactly at the landing counted as after it; the landing placed one record late; a second covered record allowed in one session). The third fault passed every test at first. The comparison "later than the landing" was written in two places in the command, and with the fault in one place the other still gave the right reading. It is written in one place now (`made_after`), and with the fault there a test fails.

How the twenty lives are checked, exactly. Sixteen are read against the reading each step states. The other four are scripted under the posture in which a machine's record may close a claim, and the command has one posture, the default, as the judge's own switch has. Each of the four has a twin among the lives with the same events under the default posture, and the test finds the twin by comparing events, not names, and checks each step against what the model reads for the twin (from FB-2b's generated stock). The test fails if any of the 68 steps goes unchecked.

Verify: each of the twenty lives that use no retire, condition, horizon or watch event (twenty of the twenty-five with no retire event; 68 steps), turned into records in a fixture store and a producer view by a test helper, reads as the life states at every step through the binary; with a producer view that names a head and its landing time, an occurrence from a release behind the head, observed after the head landed, reads `stale-emitter`, and `cure-available` once the store holds a later observation from the head and the view's declaration lists the claim in `cures` (the stations plan's own probe for FB-2, here against a hand-written view; against the bin store it is FB-2d's); a unit whose emitter no declaration knows reads `unrecorded`; a declaration that its JSON Schema refuses (the producer-declaration schema, which station FC-2 of the stations plan wrote: `elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json`) is reported with the schema rule that refused it, for example `additionalProperties` or `enum`, and the place in the file, and its units read `unrecorded`, said apart from "no declaration"; a unit the model refuses as not modelled is listed under its own heading with the reason and a count, and is not dropped; the store's bytes are the same before and after the command.

Not covered by this station, said so that nobody reads it as proved: the mapping of the store's nine outcomes to the model's two events is this station's rule and no life scripts it, since the lives know only `fail` and `pass`; a `CommitmentLink` that names an occurrence whose outcome is no observation is passed over without a word; the branch that refuses a subject with no claim id from a producer whose name is not a producer word has no test, because the store admits only the producers its policy names (`elohim/epr-rea/src/feedback_store.rs:78`); the dating rule is a limit in both directions and the note says so on the line, which makes it visible and does not make it right; the view's `head` and `knownReleases` are checked by no schema; a unit served by the claims file can hold a cure no head has; the model's `known`, `supersede` and `commit` events do pass through the view and the store in the twenty lives (one `known` event, three `supersede`, six `commit`), and a separate test shows a `CommitmentLink` turning the covered record of the session it names into a kept one, but the helper chooses which record a commit names, so this does not show that a real link names the record the model's `commit` means; the 120 lives outside those twenty are checked natively only through FB-2b's generated stock, never from records (the twenty are 68 of the 960 steps and reach six of the nine readings: `reopened`, `stale-emitter`, `cure-available`, `superseded`, `unrecorded` and `open`); the helper that turns a life into records is written by hand and is itself unchecked; no reading here rests on a condition, a horizon or a watch; and no declaration is read from a release.

- [ ] **FB-2d — the declaration of a producer the device runs is read from that producer's head release in the bin store** (serves private-feedback-loop)

State: not built. It does not wait on brit, and it is further off than this entry said on 2026-11-30, when it called the station startable: a read of the launcher, the bin store and the readings command that day found missing nodes in front of it, four as it stands, set out below the Verify line, and questions that are the steward's. Until 2026-11-30 this entry said it waited on a brit release that ships `claims.json` or prints it. That was stale: the brit lane reports that every release archive since 0.3.10 carries `claims.json` beside the binary and that `brit feedback claims --json` prints the same bytes, which are the SDK's accepted fixture. The designing session had tested the command on its own session's pinned brit, which is 0.3.5 and prints nothing, and took that for the state of the releases. What the station needs is on this side, read from the bin store's code on 2026-11-30 and not yet designed. The bin store keeps only a release's registered executables (`elohim/eprfs/device-runtime/src/bin_store/ingest.rs`), so a declaration shipped as a file in an archive never reaches it; the head's own executable prints the declaration, and ingest already runs that executable once to read its version. The head is an address. This entry said that a record's emitter is the release identity the launcher gives the tool; that is what the lifecycle spec prescribes (its section 12) and not what is built: no launcher sets it, so every emitter captured on a device today is the tool's own fallback, `unrecorded:` with a version and a hash, and no reading can name a release. What names a release is its content address and never a version string: the brit lane said on 2026-11-30 that `brit --version` on a published binary prints the crate's version on its first line, that a local build made after a release prints the same line, and that no test pins that output's layout. So an emitter is the head release if and only if its content address equals the head's; a locally built brit carries the same version label and must not read as the head; and the release record's `version`, optional today, is a label to show a person and not what the judge compares. When a release became the head is recorded (`landedAt`, written at landing). The releases the device has known are the release records it still holds, with a mark on those that were head; nothing builds the producer view from them, which the command reads today only from a file it is handed. It fills the producer view of FB-2c (the declaration, the head, its landing time, the known releases) from the bin store.

Verify: with a brit release that carries a declaration as the bin store's `current`, `epr feedback triage --readings` reads it with no `--declaration` argument, names the release it read it from, and an older release's unit reads `stale-emitter`.

Four missing nodes, the first three found on 2026-11-30 by reading the code and the fourth by scripting the second (`elohim/eprfs/device-runtime/src/bin_store/`, `elohim/eprfs/epr-cli/src/feedback/readings.rs` and `judge.rs`). The chain is the same for all of them: a tool runs on a device, a record of what it observed is captured, and the judge gives the claim a reading that depends on which release observed it. Each is written so that it can be minted as a station of its own.

1. **The launcher tells a tool which release it is.** Between "a tool is started through the device's launcher" and "a captured record's emitter names a release". Missing node: the launcher sets `EPR_BIN_RECORD` to `release:` and the release's content address when what it starts is a release of the store, and removes the variable when what it starts is a candidate named by an override, so that a tool never carries its parent's identity. Probe: tests in `elohim/eprfs/device-runtime/tests/launcher.rs` that start a fixture tool through the built launcher: a release of the store sees its own address though the caller's environment carried another; a launched tool that starts a second launched tool gives the second its own address; a candidate sees no address. Current state: not built; `launch.rs` starts the resolved binary without the variable. Both readers of it exist and need no change (`epr-cli/src/feedback/claim.rs`, `current_emitter`; brit uses the value as it arrives). It asks the steward nothing, since the spec prescribes it, and it is being built first as its own batch. It is production code in `device-runtime`, which the Edge build reads, so it lands with a fleet roll that is already coming and not alone. What it changes on a device: from the first tool a session starts after its launcher is replaced, records carry `release:` and an address where they carried `unrecorded:`, and each claim is captured once more for a session, because brit's markers are keyed on the emitter. What it does not do: make an emitter trustworthy. A tool started by a direct path from inside a launched tool, outside the launcher, still inherits its parent's value; the cure for that is a requirement of the next node.

2. **A release's address is given an order.** Between "a record's emitter names a release by its address" and "the judge knows whether that release is the device's head, is behind it, or is unknown". Missing node: a reader that answers four things for one emitter from the bin store's records of one producer: whether the emitter is known; whether it is the head; whether it is behind the head; and which version label relates it to a cure. A requirement of this reader, so that the launcher's limit above is covered: it accepts a release address only if that address is one of that producer's own releases the store still holds; an address of another tool's release, an address the store no longer holds, a bare address without `release:` in front and every `unrecorded:` identity are unknown. Whether it is the head is equality of addresses and never of labels. Probe: scripted lives of this reader first, in the sprint directory, each step fixed by the bin store's code, by the spec or by a stated choice; then a Rust test with a temporary bin store that holds two releases of a fixture tool. Current state: the judge orders releases by version (`judge.rs`, `Release::parse` and `compare`) and the command maps an emitter to a version through a table it is handed in a file, ordering an emitter it does not find as `0.0.0-0` (`readings.rs`); nothing builds that table from the store, whose reads of the head, of one record and of all records are private to its crate. What is not settled by any of them, and is the work of this node: what puts one release behind another when identity is an address. Version labels cannot do it alone: a release record's label is optional; two releases can carry one label, as a local build shares its label with the release before it; and a tool built from this repository's workspace carries the workspace's version, which many successive builds share. The store does record when a release was landed as the head and whether it was published as one, keeps one previous head beside the current one, rewrites the landing time when a release is landed again, and may remove a record it no longer needs. A cure still names a release by its version, so a label is needed to relate a cure to an emitter while never being the emitter's identity. This reader is scripted, as of 2026-11-30, as lives of a small model of its own and nothing else: `genesis/orchestrator/release-order-model.mjs` with its test, and in the sprint directory `fb2d/lives.json` (28 lives, 125 steps) and the register `fb2d/undecided.json`. It is a separate model on purpose, because the judge's model and its lives are changed on a branch that is held, and it changes neither. Every step is fixed by one line of the store's code that the test finds exactly once in its file, by the spec, or by one of five stated positions of the designer; nobody who did not write the lives has read them yet, and no Rust exists. The positions: an emitter is known only as `release:` and an address of a record the store holds for that producer; it is the head only when that address is the one `current.json` names; it is behind the head when it is known, is not the head, and the store's own test says it was a published head (the mark written after `current.json` is renamed, or being named there as current or previous), with no comparison of times or labels; a release that was ingested and never a published head is not behind; and the label handed on for a cure is the record's version only when the judge can parse it. One life rests on a provisional choice that is the steward's and is not made here (`head-moved-back`): when the head is moved back to an older release, a failure seen by the newer release that was the head in between reads as behind. What scripting them found in the code. The store's cleanup keeps the current head, the previous one, releases ingested or used in the last fourteen days and releases a session is pinned to, and removes the rest, older published heads among them; a record captured by a removed release then reads as unknown, which is the cost of the first position and is shown as a life. Landing the same address again with another commit keeps the previous head as it was. And ingest takes a record's version in a way that differs by tool (`ingest.rs`, the function that runs `--version`): for epr it is the `version` field of the JSON epr prints, which is the crate's version, a label the judge can parse and one that many successive builds share; for brit it is the whole first line brit prints, which is the tool's name, a space and the number, and which the judge cannot parse, so by the fifth position every brit release has no label today; and a tool that is neither is refused at that step. Nothing waits on that, since whether an emitter is known, is the head or is behind needs no label and brit lists no cure; but a cure names a release by version, so before one can be related to an emitter a brit record needs a version the judge can read (`label-source`: a working position of the designer since the brit lane answered the same day, and node 4 below). What the comparison of a cure does for an emitter with no label is the second open question (`cure-needs-a-label`), and depends on the first.

3. **The device holds the head release's declaration.** Between "the head release is known by its address" and "the judge reads that release's declaration". Missing node: for the head release of a producer the device holds the bytes of its declaration, or the plain fact that the release has none, bound to the release's address, and the reading names the release they came from. Probe: this station's Verify line. Current state: nothing; the command reads a declaration from a file it is handed or from this repository's `.epr-meta/feedback-claims.json`, which is bound to no release. There are four places the bytes could come from, and the choice among the first three is not a mechanism's: run the head's executable for its declaration when the release is ingested, as ingest already runs it once for its version; run it when a reading is made; keep the file a release archive ships beside the binary, which means whatever installs a release hands that file to ingest, since ingest receives executables and not archives; or keep a declaration in the repository. The existing way of running a tool at ingest gives it fifteen seconds, ends its process group when the time is up, gives it no confinement of files or network, lets it inherit the environment and puts no limit on what it prints. A brit older than 0.3.10 prints no declaration, and for such a head the command must say that the declaration is absent and must not invent an empty one. The design gate for the declaration is already recorded in the lifecycle spec's section 13 (content-derived, part of the producer's own release, no DHT entry type, no DNA change, no HTTP route), and keeping a declaration's address on the release record is inside what it answered.

4. **A brit release's record carries a version the judge can read.** Between "a brit release is ingested" and "a cure that names a release by version can be related to an emitter". It stands behind node 1 and beside node 2, which does not need it. Missing node: the brit arm of the function that runs `--version` at ingest (`elohim/eprfs/device-runtime/src/bin_store/ingest.rs`) reads the `version` field of `brit --version --json` for a brit that prints it, and for an older brit takes the second word of the first line of `--version` when the judge can parse it. Probe: a test in device-runtime that ingests a fixture brit printing the JSON form and one printing only `brit 1.2.3`, and finds `1.2.3`-shaped versions on both records; then the life `brits-version-line` of node 2's model, which today shows no label for either, changes with it. Current state: not built; today the record's version is brit's whole first line. What it rests on is the brit lane's statement of 2026-11-30, relayed by the integrating session: brit 0.3.17 will print `brit --version --json` as one object (`id`, `version`, `sourceCommit`, `sourceState`, `frontendPresets`), its keys pinned by a test and with no address in it, since the device hashes the bytes; and the first line of `--version` is pinned as exactly `brit` and a version, which brits up to 0.3.16 already print. The lane's caveat stands: a local build between releases reports the last bumped version, so the version is a label and never the identity. Not chosen: what is done for records already ingested, which keep the whole line (the reader applies the same second-word rule to a stored version, or the releases are ingested again). It is production code in `device-runtime`, so it lands with a fleet roll, and not the one the launcher rides: the launcher's commit is not widened for it.

The questions these nodes raise, sorted, with none answered here. The steward's, because each decides what the device does with a tool's binary or what a person is shown: whether the device may run a tool's binary to read its declaration, or may only keep a file shipped beside it; if it may run it, when (at ingest, before the release is the head; at landing; when a reading is made; or only when asked) and with what access to files and network; what a person is shown about the release a reading rests on (its address, or a label with the address one step away); what a head that prints no declaration reads as (the reading stops, the claim reads as unrecorded, or the repository's declaration is used and labelled as such); and that none of it leaves the device. They are to be put to him in one document with the eight questions of station FB-3 of the contract plan, after he has answered the six of station FC-13, and not before. The designer's, because no person sees them: the shape of the read-only view the bin store offers the command; whether a declaration's bytes are kept on the release record or beside it under their address; how the order is drawn from the store's landing records, with a release landed twice, a head moved back to an older release, two releases landed at one instant and a record the store has removed; how equality of addresses sits beside the comparison of versions that a cure needs; the time and output limits of any run; what is done for releases ingested before any of this existed; and the words the command prints for a head with no declaration.

## What this plan decides, and what it leaves

Decided here, as engineering, each reversible:

- The command is a flag on the existing `triage` verb, as the spec names it, and not a new verb.
- The lives reach Rust through a generated file in the sprint directory and `live_corpus_…`
  tests. The other way, copying fixtures into the crate, would make every change to a life pay
  the eprfs gate (about 45 minutes on this device).
- `Stock` has the shape of the model's unit as it is today, aggregates and notes included.
  That is the judge's current input and not a ruling on the store. The model remembers every
  observation; a store that has compacted records holds counts in their place, and nothing yet
  says how each rule is computed from a count. Station FC-11 (the store's contract, which the
  steward ruled gets its own station, lives first) may change what the judge is given. If it
  does, the model changes, FB-2b's file is generated again and `Stock` follows.

- The judge reads a record's time as it is stored, whichever clock wrote it. For a record
  drained from the spool that is the emitter's own statement, and `stale-emitter` can rest on
  it (station FB-2c, "Whose clock `observed_at` is", with the cost and the alternative).

Taken from the designs as working postures, none of them decided here:

- **Decision 10** (described above). The Rust judge carries
  the same named switch as the model, `true` until the steward rules, and the conformance test
  runs both values.
- **What counts as a release.** The Rust takes as a release a whole number (the lives' short
  form of MAJOR.0.0) or `MAJOR.MINOR.PATCH` with optional pre-release identifiers and build
  metadata, and refuses anything else. The model's comparison does not check what it is given
  and compares eight spellings that are not releases (`1.2.3.4`, `1.2.3-`, `0x10.0.0` and the
  like). The difference is kept on purpose, found when the comparison was ported for FB-2b:
  `fc4/release-order.generated.json` lists the eight, the Rust test requires each to be
  refused, and a test in the orchestrator's suite shows the declaration schema's own pattern
  for a release refuses each of them. Decided as engineering, like the clock rule; the steward
  may overrule it.
- **The ten things the model does not handle** (lifecycle spec, end of section 6). Rust does
  what the model does for each; where the model refuses an input as not modelled, the command
  reports the unit as not judged.
- **A record with unknown provenance** (`automatic` absent). Read as `kept`, which under the
  default holds its unit open. The spec does not say; it was the first question for the steward
  below, and on 2026-11-29 he picked "Kept (Recommended)".

For the steward, before FB-2c starts. Both were put to him on 2026-11-29 and he answered each
by a pick among offered options; the question is kept as it was asked here, with his pick after
it.

1. Is a record whose provenance is unknown a kept record (it can hold a claim open) or a
   covered one (it can be compacted)? This meets decision 10. Under its default nothing in the
   design releases a hold (lifecycle spec, section 6, "Nothing in this design releases the
   hold"; section 7a, node 8), so "kept" means every claim with such an old record reads `open`
   for good, until decision 10 is ruled or a way to release a hold is designed. Cost of
   "covered": if one of those records was a person's report, it can be counted away with the
   rest. Recommendation: kept, because the first cost is visible and reversible and the second
   is neither. **His pick: "Kept (Recommended)"; the other option offered was "Covered".** The
   option he picked said that such a record is treated like a person's report, never compacted
   or closed by the machine, and that it may leave old claims open for good.
2. May FB-2c ship reading only hand-written producer views and `.epr-meta/feedback-claims.json`,
   with brit's own declaration waiting on a brit release (FB-2d)? Cost of yes: until FB-2d,
   every brit claim on this device reads `unrecorded` unless a person writes a view, and the
   command must say so. Cost of no: nothing on a device gives a reading until a brit release
   ships a declaration and the bin store's interface has been read, and FB-2c's mapping from
   records, its least-proved part, waits untested behind both. Recommendation: yes. **His pick:
   "Yes, ship on hand-written views (Recommended)"; the other option offered was "No, wait for
   brit's release".** The option he picked said that the command says plainly where each
   declaration came from, and that reading brit's own declaration follows the brit release.

Not a question, and his to overrule: the clock rule in the list of things decided above. It
stands unless he says otherwise.

For the steward, after FB-2c was built. Put to him on 2026-11-29, and answered by a pick among offered options; the question is kept as it was written, with his pick after it:

3. Which outcomes count against a claim. The store records nine outcomes, and the command had
   to say which of them is an observation that a claim did not pass. It reads `failed`,
   `refused`, `reported`, `bridge-declared` and `fallback-declared` as not passing, with a note
   on the line that counts each, and lists `skipped`, `unmeasured` and `unsupported` as not
   judged. The other readings he might prefer: only `failed` counts (then a refusal or a
   declared detour is listed, not judged), or everything but `passed` counts (then a skipped
   check opens a claim). One consequence he may not expect, which follows from his pick on
   question 1: a `refused` record that does not say who wrote it is read as kept, so under the
   default of decision 10 it holds its unit open until a person acts. It decides what his first
   screen shows. No figure from a device's store is given here: a device's records are its
   holder's, and the numbers are his to look at, not this document's to publish. **His pick: "As
   built (Recommended)"; the other options offered were "Only 'failed' counts" and "Everything
   but 'passed' counts".** The option he picked named the consequence above. The rule is in the
   lifecycle spec, section 16, item 15.

The same day he was asked whether he wanted to rule on this plan's engineering decisions (the
clock rule, what counts as a release, and the rules the command was built to, with their two
limits). He picked "Leave them as engineering (Recommended)"; the other option was "I want a
brief first". They stay the author's, he may overrule any of them, and that pick is not a
ruling on them.

## Design gate (run 2026-11-28, before this plan was written)

No entity here is notarized, linked or sent to a peer. There is no entry type, no coordinator
function, no table, no route and no sync message.

| Thing | Class | Address | Source of truth |
|---|---|---|---|
| A feedback occurrence (exists already; unchanged) | Private | the store's own content address | the device's private store |
| A producer's declaration | Ephemeral on the device: read from the producer's release, rebuilt by reading it again | content-derived: the release that carries it, named by the bin store's `current`, a declared head, not "the newest" | the producer's release |
| `Stock`, `Facts`, a `Reading` | Ephemeral: computed at each run and stored nowhere | none | recomputed from the two rows above |

- **Head-plane cost:** none; nothing is notarized. Items at one year on the DHT: zero.
- **Network stakes:** the judge behaves the same at every stage; none of its cost is priced by
  stage.
- **Back-fill check:** there is no coordinator function and no route, so no hash is returned
  or accepted; no integrity zome is touched and no DNA hash moves; the quiesce number does not
  change.
- **What a person can do alone:** everything in this slice works on one device with nothing
  else reachable. A declaration from a newer release adds cures when it arrives and is not
  required.
- **Identity:** a unit names a release (the emitter) and a participant already in the record.
  No tier, role or capability is introduced.
- **The worst holder:** whoever holds the device sees what its private store already holds.
  This slice adds no store and no aggregator, and sends nothing anywhere; the summary that may
  leave a device is station FB-4a.

The concern canon, for `judge::read` and the command. The lifecycle spec's section 14 answers
it for the design as a whole; these are the answers this slice's code must pin, each by the
test named, and each a row in the crate's seam registry when the code is written:

| Class | Planned state | What pins it |
|---|---|---|
| C0 plane location | answered | the device's private store and local files; no network call in the command (FB-2c) |
| C1 anti-self-election | answered | a producer's cure entry yields `cure-available` and not `retired`; only the device's own later observations and the retire command close a claim (lives, FB-2b) |
| C2 monotonic authority | partial | the command changes no record; nothing yet refuses an older declaration replacing a newer (the spec's own gap) |
| C3 liveness | answered | `read` is total by construction: its match ends in `open` or none for every set of facts; the 73 cases check it against the model, they do not prove totality (FB-2a) |
| C4 honest absence | answered | no declaration, a refused declaration, an unreadable store and a unit not modelled are four different answers (FB-2c) |
| C5 evidence, not authority | partial | a declaration is the producer's claim and the reading is re-derived from the device's own records (FB-2b); the gap, taken knowingly: the time of a record drained from the spool is the emitter's claim, and `stale-emitter` rests on it (FB-2c, "Whose clock") |
| C6a bounded work | partial | one pass over a store whose size its policy bounds; the command has no deadline of its own |
| C6b idempotent effect | answered | the store's bytes are unchanged by the command (FB-2c) |
| C7 advertise equals serve | answered | the help text names the flag, and the `--json` output is checked against `fc4/term-reading.draft.schema.json` (FB-2c) |
| C8 observability per decision | partial | each line carries its reading and deciding facts; no counter persists until FB-3's measure |
| C9 identity lineage | answered | a claim replaced by a new id reads `superseded`, not orphaned (lives) |
| C10 contract evolution | answered | a declaration with an unknown field is refused by its schema and named, not defaulted (FB-2c) |
| C11 backpressure | n-a | a local read with no caller to push back on |
| C12 consent | n-a | the device's own participant reads the device's own store; nothing crosses |
| C13 graduated authority | partial | decision 10's switch is a scaffold that names its successor, the steward's ruling |
| C14 witnessed residual | answered | a unit that cannot be judged is listed with its reason and counted (FB-2c) |

## What it costs to land

Each of FB-2a, FB-2b and FB-2c is a change to `epr-cli` and pays the eprfs gate once (about 45
minutes on this device, one cargo seat). None selects an Edge build. FB-2a also changes one word
of the root `justfile`, which re-keys the seven gate projects that read it. The published eprfs crates
do not change, so no version moves (`scripts/ci/publish_eprfs.py` does not publish `epr-cli`).
FB-2b also adds one script and one generated file to the orchestrator's suite.

FB-2c costs more than the other two. The command checks a declaration against its schema at run
time, so `epr-cli` links `jsonschema`, which until then only its tests used. It links it as an
optional dependency behind a feature, `feedback-readings`, that is on by default: the `epr`
binary has the command, and a build without the feature refuses `triage --readings` in one
sentence. The reason for the feature is outside this crate. cargo-bridge and jenkins-bridge
depend on `epr-cli` by path, with default features off, and each keeps its own lock file; a
plain dependency of `epr-cli` would have had to enter both locks, and any change under
`bridges/` selects an Edge build and its deploy step (`elohim/holochain/build-manifest.json`
lists `bridges/**` for the storage build). The first cut of this station made the dependency a
plain one, checked only the eprfs workspace's lock, and was caught at the landing's assembly;
the journal tells it. With the feature, none of the three lock files changes. The debug `epr`
binary grows from 170,297,960 to 176,060,224 bytes (5.8 MB, 3.4%), measured before the feature
was added.
The command embeds the declaration schema from `elohim/sdk/schemas/v1/manifest/`, so two gate
projects whose key covers `epr-cli` (cargo-bridge and jenkins-bridge) each gain that one read and
their pinned read sets move. And it adds a fifth target to the root `justfile`'s live-corpus
recipe, which is a gate recipe change.

## Not in this slice

The measure that reads a claim's burden (FB-3); a summary leaving the device (FB-4a); the retire
command, compaction and notes (FB-5, FB-6, behind FC-11); the device status line for readings;
any change to the store's record shapes.
