---
epr-stations-version: 1
habit: private-feedback-loop
version: 6
---

- **FC-1** — every primitive the contract uses names the one existing type or schema that defines it, or is marked new

  Verify: one table in the sprint directory in which each primitive has exactly one defining home, cited by path, and every other use is listed as a use of it or as a difference to resolve. A reader who did not write it opens every cited path and finds what the row says.

- **FC-2** — the declaration a producer ships has one schema in the SDK, and brit's shipped table validates against it unchanged

  Verify: the schema file (a draft in the sprint directory until the move, then `elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json`) accepts the `claims.json` of the brit release that carries it, byte for byte, and refuses a row with an unknown field, a severity or polarity outside its list, or a `validityHorizon` that is not an ISO 8601 duration. After the ruling, the same file under `elohim/sdk/schemas/v1/manifest/` with its test in the SDK's schema test step.

- **FC-3** — the one call that records an observation has one written interface and two carriers that agree field for field

  Verify: one fixture expresses the same observation for each door; a test on each side reads the fixture; and the interface says, for every field, which door holds it where and which fields a door lacks.

- **FC-4** — the reading of a term and the summary that may leave a device are each one closed shape, shared by every consumer

  Verify: the readings and the summary are a draft schema in the sprint directory, with the precedence as a table-driven test that any implementation can run, and the story `genesis/a2o/features/devflow/feedback-drains-when-cured.feature` uses only readings the schema lists.

- **FC-5** — each act on a term names the existing command or record that performs it and the authority it needs

  Verify: a table, checked against the code, in which every act has one command or is marked not built, names the record kinds it writes, and names who may perform it. No act is listed as performable without an attributed actor.

- **FC-7** — what a producer must declare and call to be on the loop is one checklist, with brit as its worked example

  Verify: brit passes every line of the checklist against its landed release, and one other producer, an agent hook, is walked through it with no line that needs an interface the contract lacks.

- **FC-9** — the contract answers each line of the Observer Protocol's safeguards, or says why a line does not apply to tools

  Verify: one table with a row for each line of Part VIII, in which the feedback loop's answer cites the section of the lifecycle spec that holds it, or the row says the line does not apply and why. The checklist of FC-7 has the same three columns.

- **FC-10** — each of the five doors onto this ground names the others in one line

  Verify: a reader who starts at any one of the five (the Observer Protocol, the observability epic, the seam map's section 3.16, the SDK pipeline, the lifecycle spec) reaches each of the others within two links, and `epr flow cites verify` reports no stale cite among the documents that cite the edited ones.

- **FB-1** — capture records an observation under its declared term once per session, in the session's participant's name, and device status says when the recorder is down

  Verify: twenty captures of one term in one session leave one record per producer, term, outcome and emitter (scenario "A refused command names its problem, and one session leaves one record"); a device with gap notes waiting reads `degraded` in `just status device` with its cure, and reads well after the catch-up command (scenario "A device that could not keep its records says so, and says how to catch up"); an older epr still reads the store. Still to verify, with the participant: a failing command in an attributed session followed by a passing one in a later session yields a recovery link.

- **FB-2** — the device reads the declarations of the producers it runs and gives each term one reading

  Verify: an occurrence from a release behind the device's head reads `stale-emitter`; once the store holds a later observation from the head release it reads `cure-available`, if the head's declaration lists the claim in `cures`.

- **FB-3** — a term whose burden crosses its declared bound is told to the device's steward at session start

  Verify: a term past its hard mark appears in `epr flow report --breaches` with its concern, and an observation read `stale-emitter` is not counted.

- **FB-4a** — a summary of a term is carried between the steward's own devices

  Verify: a term open on one device is counted on a second, and the record that carried it holds no session, no person and nothing typed.

- **FB-5** — a release that cites a term lets the device drain that term's records to a citation and a sentence

  Verify: after the curing release lands and a session retires the term, its records are one aggregate, one interpretation and one link, and the dropped count matches.

- **FB-6** — a term proven gone leaves one note that names the release that fixed it, and a recurrence reopens it

  Verify: the note survives a reclaim; a recurrence from the curing release reads `reopened` and names that release.

- **FB-7** — the agent-side brit hook reads brit's declaration and keeps no list of its own

  Verify: a brit older than the hook's table reads as pin lag with its cure, a newer one as a stale table, and the hook's refusal and brit's leave one record each in a session, under one shared run (the store identifies a source by producer, run and item, so two producers are two records).

- **FB-8** — the acceptance suite's results are read against the habit register

  Verify: a concern failed in one report and passed in two later ones reads `cure-available`, then `on-watch` once a session has retired it, then `retired` after its watch, and a report built on a device leaves records in that device's store.

- **FB-10** — a red or green gate step is recorded under its gate project and step

  Verify: a gate red on two pushes and green after a landing reads `cure-available` and names the landing, and `on-watch` once a session has retired it.

- **FC-11** — what the store does for the judge is one executable model with scripted lives, written before its prose: what compaction writes and how it is read back, what the retire command does when an address is already held, and what a note drained twice becomes

  Verify: a model of the store beside the judge's, in the orchestrator's suite, with scripted lives that state what the store holds after each act; each case in the spec's closing list of section 6 and node 10 of section 7a is either a life or is named as still undecided; the judge's lives still pass unchanged; and every statement in the spec's sections 7 and 7a about what the store holds names the life that shows it.

- **FC-12** — the author's closing record and fulfilment are scripted as lives in the store's model before either is built

  Verify: each of the two acts is a life or more of the store's model in which every step states what the store holds afterwards and where that outcome comes from (the store's code by cite, the steward's ruling by quote, or a registered question's position by its id), and no step is undecided; a closing record by someone who is not the record's named participant is refused with nothing written; a record a tool captured cannot be closed, and a kept record with no participant cannot be closed; compaction never replaces a record a commitment link names; a fulfilled group is kept while young and reclaimed when old, and kept when another flow record names it or another of its occurrences is unresolved; the register shows, for every question, either the steward's answer, the designer's position with the steward's sentence and what was weighed, or neither, and never two; the Rust store test still passes on the fixture generated from the lives; and the judge's model and its 155 tests are unchanged.

- **FC-13** — the judge knows a closed report and a released tie, and computes what a summary carries, as lives of its model before any Rust

  Verify: the committed regression script replays every base life and finds no changed reading or summary state; every probe distinguishes tied records from kept records and preserves authorship across a tie; the lives show each hold ending only on its own act and refuse a second differing commitment; every summary state counts a held stood-for record once, with the shared-session limit of section 5.5 named; no aggregate or note has a zero count, even when zero records were removed; each figure is computed only from fields the native record carries, with derived expectations distinguished from frozen regression pins; every step that rests on a positioned question names it, and none rests on a provisional one; the Rust judge equals the model on every life. The last check remains unmet until the port, and no life asserts Rust behavior today.

- **FC-14** — an append refused for capacity is shown as the committed act it is, as lives of the store's model driven on the real store

  Verify: each of the two refusals and the automatic reclaim is a life or more in which every step states what the store holds, the count of refused captures, the retained bytes and the receipts, by the store's code with its cite; a refused append that removed records is shown with the records gone, the receipt held and the incoming record absent; the same record refused twice counts two, and a later success leaves the count as it was; an exact fit is accepted and a held retry is returned with no capacity check; every existing life is unchanged when expanded; and the Rust store test drives these lives on the real store with a capacity of their own and compares the held records, the count of refused captures, the retained bytes and every field of a receipt, or names each life it cannot drive and why.

- **FB-2a** — the judge's reading is one pure Rust function that agrees with the model on every case

  Verify: a new test target, `elohim/eprfs/epr-cli/tests/feedback_judge.rs`, whose tests are named `live_corpus_…`, reads `fc4/precedence-cases.json` and `fc4/reading-to-state.json` and finds the Rust reading and summary state equal to the stated ones for all 73 cases; a case with a fact the Rust type does not know fails the test instead of being skipped. Two things make that test run, and without both it would pass the gate by never running: the eprfs workspace gate skips every `live_corpus_` test (`justfile:831`), and the `eprfs-live-corpus` gate runs only the test targets its recipe names (`justfile:845`, today `flow_cites flow_scope live_manifest_integrity`), so `feedback_judge` is added to that list; and the test file carries a `// gate-reads(eprfs-live-corpus): genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc4` line, as `tests/flow_cites.rs:257-263` does, so that a change to a life keys that gate and not the eprfs workspace. The recipe already fails a named target in which no `live_corpus_` test ran.

- **FB-2b** — the facts of a unit are one pure Rust function that agrees with the model at every step of every life

  Verify: a `live_corpus_…` test finds `facts(stock)` and `read(facts(stock))` equal to the model's at all 960 steps of all 140 lives and at every step of the extra both-posture runs; the model's own test still passes with the model in its module, its fault table killing the same faults; the generated file's freshness test runs in the orchestrator's gate. That gate runs each test in a copy of the tree that holds only the files the test is declared to read, so the test and its reads are added to the list of them, `genesis/orchestrator/suite-reads.json`.

- **FB-2c** — `epr feedback triage --readings` gives each unit in the device's store one reading from the declarations it can read, and says what it could not judge

  Verify: each of the twenty lives that use no retire, condition, horizon or watch event (twenty of the twenty-five with no retire event; 68 steps), turned into records in a fixture store and a producer view by a test helper, reads as the life states at every step through the binary; with a producer view that names a head and its landing time, an occurrence from a release behind the head, observed after the head landed, reads `stale-emitter`, and `cure-available` once the store holds a later observation from the head and the view's declaration lists the claim in `cures` (the stations plan's own probe for FB-2, here against a hand-written view; against the bin store it is FB-2d's); a unit whose emitter no declaration knows reads `unrecorded`; a declaration that its JSON Schema refuses (the producer-declaration schema, which station FC-2 of the stations plan wrote: `elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json`) is reported with the schema rule that refused it, for example `additionalProperties` or `enum`, and the place in the file, and its units read `unrecorded`, said apart from "no declaration"; a unit the model refuses as not modelled is listed under its own heading with the reason and a count, and is not dropped; the store's bytes are the same before and after the command.

- **FB-2d** — the declaration of a producer the device runs is read from that producer's head release in the bin store

  Verify: with a brit release that carries a declaration as the bin store's `current`, `epr feedback triage --readings` reads it with no `--declaration` argument, names the release it read it from, and an older release's unit reads `stale-emitter`.

- **BR1-gate** — The reviewed suite inventory covers the Brit feedback changes on current dev

  Verify: Review the suite-reads.json delta and its dispatch binding in gate-recipe-key.mjs against the fetched dev tip. Preserve the private fixture directories and carried package checks. Both named dispatch and coverage floor tests in gate-machinery-coverage.test.mjs and the full just gate orchestrator-tree must pass on the merged commit without an exemption.

- **BR1-land** — The reviewed Brit and EPR integration reaches dev and passes Edge validation

  After: BR1-gate

  Verify: On the reconciled tip record the selected gates, epr ready, lane readiness, executable worktree hook, hooked Brit push with settlement and release, device-scoped receipts, Jenkins deployment and dataplane verdict for that revision. Record any unmeasured leg separately.

- **BR2-live** — ThinkPad counts one eligible Shem recorder gap summary across an unattended restart

  After: BR1-land

  Verify: Verify the installed release, session pins, supervised peer and consent on each device. Preserve both queues and local stores before recovery and show a second drain adds zero. With no agent running on Shem, compare epr peer feedback --json on ThinkPad with the sender release and session count before and after a supervised restart and another exchange. Require one summary, zero private occurrences and an empty isolated receiver with consent disabled. Report Ethosengine separately.

- **FB-hooks** — an agent hook reports under its rule id through the producer call once per session, instead of printing lines that are counted nowhere

  Verify: a hook line repeated within one session is one observation under its rule id, and the hooks' decision log no longer holds one rule as thousands of separate rows (2,068 of 13,105 rows at the 2026-11-27 survey)

- **FB-app-errors** — the app has a global error handler that records an uncaught error under the observation terms its domain manifests already declare

  Verify: in the content viewer a held read, an outage and a missing item read as three distinct terms, not one Content not found
