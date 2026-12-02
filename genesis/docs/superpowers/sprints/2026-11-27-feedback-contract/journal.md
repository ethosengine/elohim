---
id: feedback-contract-sprint-journal
title: Feedback contract — sprint journal
date: 2026-11-27
status: OPEN
steward: human:matthew
author: shem session 3d494616 (Claude Fable 5.2), designing; shem session cacccb55 integrating
serves: [private-feedback-loop, dev-system-equilibrium]
cites:
  - "feedback-loop-contract-plan | the plan whose FC stations are this sprint | sha256:d8ee19c794d48a4e | path: genesis/docs/superpowers/plans/2026-11-27-feedback-loop-contract-plan.md"
  - "feedback-as-a-lifecycle-item-design | the spec the sprint takes into a contract | sha256:5f797ee467872a33 | path: genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md"
  - "one-loop-for-every-producer-design | the companion that sketches the contract and the producers it must serve | sha256:e7361b750b95dce3 | path: genesis/docs/superpowers/specs/2026-11-27-one-loop-for-every-producer-design.md"
---

# Feedback contract — sprint journal

## What the sprint is for

The steward, 2026-11-27, as typed: "let's start a sprint making sure we've got the right
primitives/interfaces/compositions to take this spec into it's contract so we can help drive
consistency through other sprints.."

The spec is the lifecycle spec and its companion. The contract is what a producer declares and
calls to join the loop: its terms, one call, one reading, a few acts and a store's limits. The
sprint fixes those as shapes other work can cite, before more of the loop is built against them.
Its stations are FC-1 to FC-10 of the plan
(`../../plans/2026-11-27-feedback-loop-contract-plan.md`).

## What the steward has and has not said

- He stands as steward of record for the designing session (covenant clause `bafyreihb7a…aucuu`, in his words).
- He directed that the two specs be committed, joined to the plan and pushed, and that this sprint start. The designing session reads that as direction to proceed with the contract. It is not a ruling on any of the nine decisions in the lifecycle spec's section 16 or the three in the companion's section 12.
- The session's covenant still asks its purpose and the paths it may write. He has not stated paths, so no purpose clause is recorded.

## Order

1. FC-1, the inventory of primitives. It decides where FC-2 to FC-5 put things.
2. FC-2, the declaration's schema, checked against brit's real table.
3. FC-3 to FC-5, the call, the reading and the acts.
4. FC-7, the checklist, with brit as the worked example.
5. FC-8, the pointer that carries the contract into other sprints.
6. FC-6, a store's limits, when the steward has ruled on bringing stores under rules.

FB-1, the founding slice of code, is built by the designing session and not on ethosengine. The
integrator relayed the steward's question to it (as relayed by the integrator, 2026-11-27: "i
think, we should let that planning session work on minting that founding slice what do you
think?") and his answer; the steward then
confirmed to the designing session directly, as typed: "yes, but coordinate with the integrator,
if we could save wall-clock by using emerging integration primitives we've been working on
elsewhere.. the integrator can help you." The brief written for ethosengine is not sent. The slice
stays inside `elohim/eprfs/epr-cli`, changes no record shape, and waits on none of the steward's
open decisions.

## Who does what

- The designing session writes the FC stations' documents and schemas and hands commits to the integrator in closed batches.
- The shem integrator lands on dev. No other session pushes dev.
- The brit lane on thinkpad owns brit's side of the seam; its diffs are read by the designing session before brit main.
- The founding slice of code (FB-1) is built by the designing session in its own worktree. It does not review its own code: the integrator puts an independent reader on every hand-over before any gate. Later code stations are not assigned.

## Entries

### 2026-11-27, opening

- State of the designs: the lifecycle spec and the story landed on dev in the integrator's first landing of this work; the companion and the plan are in the next batch.
- brit: `run-ci/feedback-f1` at `9e14426e0` reads clean against the seam; nothing further is asked before brit main. Read, not built or run.
- Found while reading brit's diff: brit 0.3.9 sends an operation word no epr accepts. The cure on brit's side is in that branch. The cure on the epr side is part of FB-1.
- Reported and not fixed: the app's issue report sends a diagnostic bundle with no preview; six domain manifests declare feedback vocabulary no runtime code reads. Both are read from code by a survey.
- Owed to this sprint by nobody yet: an isolated read of the companion's sections on self-review, the retirement gradient and the levels of the loop, which were written after its one read.
- The steward asked that this work be reconciled with the Observer Protocol before anything was finalised. As typed: "this is us re-discovering the observer epic from the perspctive of logs/telementry/observations we need as developers... and not as visionaries". The companion's section 1b now sets the three side by side, names seven seams and eleven pieces one of them has and the others need, and lists the doors. Stations FC-9 and FC-10 came from it. FC-10 edits canonical documents; he gave his word the same day, as typed: "yeah, let's make sure we get those pointers.. we'd want those edges to surface if an agent returns and is graph walking, or there's an embedder that could benefit from the relationship..." Four of its five pointers are in this batch.
- The first landing attempt was refused. A habit line under `elohim/epr/` put that crate's tree into the closure of about thirteen gate projects for a documents landing, and one of those gates failed on a test of its own. Nothing reached dev. The work was rebuilt as one documents commit and one habit commit, which the integrator carries separately.
- The integrator's reader found one error of fact, since corrected: the feedback store has three write verbs (`capture`, `ingest-genesis`, `record`), not one.
- The steward, on what the day showed, as typed: "Discoverability.. that's been a bit a latecomer in the designs we've pursued". The evidence is in this sprint's own history: five survey lanes and a prior-art pass did not surface the Observer Protocol or the SDK pipeline's named gaps until he pointed at them. Recorded as a datapoint on backlog item `progressive-discovery-substrate-emergent-concern`.

### 2026-11-27, the founding slice is built

Who did what: the designing session wrote a contract for the slice and orchestrated; astra (Codex)
read the code before it was written and reviewed it after; one Opus agent built it in its own
worktree; the integrator's reader reads it before any gate of the integrator's.

What the reading and the building corrected in the design:

- **The participant is not stamped.** The session envelope names a steward and no participant,
  and its lookup takes a lock that can wait five seconds; brit gives the recorder two. The slice
  leaves the participant as the policy names it. The missing node is a read that answers "for
  whom does this act, and under what authority" without that lock.
- **Two producers leave two records.** The store identifies a source by producer, run and item.
  The design said one record per term per session; it is one per producer, term, outcome and
  emitter, under one shared run.
- **The emitter is part of the item**, so a tool replaced in the middle of a session is a second
  source and not refused as conflicting evidence.
- **A holding place with only unreadable files does not read as well.**

The same day the ethosengine coordinator, designing a service that runs unattended under a
steward's grant, asked what a record should name when there is no session. The two sessions
agreed, as design and not as ruling: the participant is the steward the grant traces to; the
grant's address rides one new closed detail key, `grant`; the answering session is never named;
and the read above is designed once, for sessions and for such services. That design is
`2026-11-27-carrier-acts-under-a-steward-grant-design.md` on ethosengine's branch, not on dev
when this was written.

What the independent review found, all fixed before hand-over, each with a test that fails
without the fix: the new `--dir` option was accepted by every feedback verb, which changed what a
legacy capture call does; a release address could be shaped like a path; two gap notes of one
session from two releases collided in the store and blocked the catch-up command for good (a
defect in the orchestrator's own ruling); a note could be read through a link, block on a pipe, or
be deleted after being swapped; and the scan of the holding place had no bound. The review found
the session key equal to brit's.

Version bumps: none. `elohim-epr-cli` is not published, and no lockfile moved.

### 2026-11-27, the slice's gate run, and the inventory of primitives (FC-1)

The gate run on the slice. The designing session ran every selected gate once at the slice's
tip (`dd59d312f`, on dev's tip `e957207d0`), from 18:42Z to 20:09Z. Eleven of twelve were green,
among them the eprfs workspace's format, lint and tests on the pinned toolchain and the
acceptance suite's own gate. One was red: in the orchestrator's tree suite,
`device-notes-publish.test.mjs` "DEVICE_NOTES_PUSH=brit publishes through brit push". brit 0.3.5
refuses that push because its source and destination refs differ. The test fails the same way
when its file is run alone, and the slice touches nothing under `genesis/orchestrator`. It was
reported to the integrator and not changed. The integrator's account: its own session still
runs brit 0.3.4, which accepts that push, so the test passes in its pre-push and will fail in
every session started since the device's brit moved; it has put the gap to the brit lane. No CI
lane runs the two scenarios the slice un-tagged; local runs are their only evidence.

The inventory. `fc1-primitives-inventory.md` in this directory is station FC-1's table: 38
primitives, each with the type or schema that defines it today, or marked new. Codex (astra) read
it from the code; a Claude Haiku agent that had not written it opened every citation, about 149,
and found no mismatch; the designing session re-read one row against brit's later tip.

What it shows the next stations:

- **Three pieces have several lists of values.** Reach or ceiling has four (eight rings, five
  observation scopes, two ceilings in brit's table, four rungs in the lifecycle spec). Severity
  has three. Polarity has one list of two values that means two different things.
- **Six pieces are in the designs and in no code or schema**: the reading of a term, the summary
  that may leave a device, the grant a service acts under, the retire act, and the ask, answer and
  release of a sample.
- **Smaller differences** a schema will have to settle: time as an RFC 3339 string or as epoch
  seconds, two patterns for an observation kind's name, and a duration pattern that accepts
  anything starting with `P`.

The table chooses nothing. FC-2 to FC-5 choose, and where a choice is the steward's it waits for
him.

### 2026-11-27, a draft declaration schema (FC-2) and the table of acts (FC-5)

Who did what: Codex (astra) drafted the schema with its fixtures and check script, and separately
read the code for the table of acts; a Claude Haiku agent opened the table's code citations; a
Claude scribe agent wrote the table's prose; the designing session set the working rules, ran
every check itself, corrected what the checks and the readers found, and placed the documents.

FC-2. `fc2-declaration-draft.md` and `fc2/` hold a draft schema for the file a producer ships. To
check it against real bytes the designing session built brit 0.3.10 from brit's branch at
`a99143327`, in its own cargo slot, since no installed brit prints the declaration. The schema
accepts that output unchanged (72 claims, no cures) and refuses twenty-four fixtures. It is a
draft outside the SDK, and where it lives is still the steward's to decide. The integrator
advised that a check script in a documents directory would be run by no gate, so the script is
held back and comes as a test in the orchestrator's suite in its own batch.

FC-5. `fc5-acts-and-authority.md` is the table. Its finding is that the station's condition does
not hold today: nine of the eighteen acts that write need no named actor, and where one is needed
the code checks only that a string was given. The designing session's own slice is one of the
nine. Astra's first table had three citations that did not support their cell, found by the agent
that opened them, and the scribe's prose changed the meaning of six cells, found by the designing
session reading it against the code. All nine are corrected.

Not done: no gate ran for these documents beyond the address lint on the staged tree, and the
schema's check is not yet a test.

### 2026-11-27, the schema's check becomes a test

`genesis/orchestrator/producer-declaration-schema.test.mjs` now carries the FC-2 checks, with one
entry in the suite's list of reads. Codex (astra) wrote it from the hand-run script; the designing
session ran it (6 passed), made it fail three ways and restored it, and ran the orchestrator gate
on the commit: the named suite was green in 198 s. The same run's tree suite was red on the one
notes-publish test already recorded above, which depends on the session's brit and not on this
change.

Two corrections from the integrator's reader, applied: brit's code allows two ceilings and all 72
rows it ships say `device`; and the session key is a hash only when a session or invocation is
named, and a count of days otherwise.

The integrator's first push of the founding slice was refused by a different test of the tree
suite, one that fails when two gate runs overlap on the device, and not by the slice. Dev did not
move. The integrator pushes again when the device is quiet.

### 2026-11-27, the safeguards table (FC-9), and the design's judge corrected by its own schema draft

FC-9. `fc9-observer-safeguards.md` sets every line of the Observer Protocol's Part VIII beside
what the feedback designs answer and what is built. Codex (astra) made the mapping; a Claude
Haiku agent opened about 95 citations and searched again for every line marked unanswered,
finding one answer the mapping had missed, in the companion; a Claude scribe agent wrote the
prose; one blind reader found nothing to correct. Of eighteen lines, four are answered and partly
built, six are answered on paper and not built, one does not apply to a tool, and seven have no
answer: enabling stalking or harassment, preserving evidence only with consent or emergency,
cryptographic proof of operation, when observation happens, how patterns get used, access to
one's own data, and deletion on request. The table answers none of them. Where an answer decides
what a person is owed, it is the steward's.

FC-4, and what it found in the design. The designing session asked Codex (astra) for draft
schemas of the reading and the summary, with the order of the nine readings as cases any
implementation can run. Astra reported its draft incomplete and listed why: as the lifecycle
spec's section 6 was written, a cure that is still present reads `cure-available` again after
compaction, and that reading comes before `on-watch` and `retired` in the order, so neither could
ever be read. The fault was in the design, written by the designing session, and not in the
draft.

The designing session amended sections 5.5, 6 and 7 of the lifecycle spec and put them to three
fresh blind readers in turn, each asked whether the judge and the summary could be written from
the page without a guess. The first found the order repaired and four seams between the
sections; the second found four more; the third found two, which were corrected and not read
again. What the spec now says that it did not: one reading is of one claim and failing emitter;
which of the three cure readings holds follows from what records the device still has; a
reopening belongs to the unit it reopens; a summary reports what the device has done, so a claim
whose watch is met sends `cured` until its note is written; a summary carries a cure only when
the cure is a release; and where a watch cannot be met, a person's ruling with `--as` writes the
note. These are the designing session's corrections to its own proposal. No decision of
section 16 is touched.

FC-4 itself is not delivered. The draft is re-briefed against the amended sections.

### 2026-11-27, the integrator's reader finds two more faults in the judge, and FC-4 is drafted

The integrator's reader read the amended lifecycle spec and returned it: fix first. It found two
faults that three blind readers and Codex had missed.

- A claim retired by a person's ruling kept its aggregates, since no recovery link is written for
  them, and so still met the words for `on-watch`, which comes before `retired` in the order. It
  would have read `on-watch` for good, and a second ruling would have written a second note.
  The spec itself says this is how nearly all of today's records close.
- `reopened` was defined as observed again "from an emitter at or after its cure". Where the cure
  is a condition and not a release, that has no meaning, so such a claim failing again could not
  read `reopened`.

Both are corrected in the spec: a note for a claim's current cure ends its watch whether or not
the aggregates are still held, and a second note for the same cure is refused; and where the cure
names no release, a failing observation after compaction reopens the claim. "Nothing observed
since" now reads "no failing observation since". Three lines of the plan that described readings
in the old way are corrected (FB-2, FB-8, FB-10). This correction has been read by nobody but its
author.

The lesson the designing session takes: each of five readers found faults the one before had
not, and the one who found the deepest was the one asked whether the change was safe to land,
not whether the page read well. A design of a state machine wants its cases written down and run
before it is called read.

FC-4 is drafted. `fc4-reading-and-summary-draft.md` and `fc4/` hold the two draft schemas, the
mapping, fifteen facts, forty-one cases and forty-eight fixtures. Codex (astra) wrote them in two
rounds and wrote the test, `genesis/orchestrator/reading-and-summary-schema.test.mjs`; the
designing session added four cases for the reader's two findings, ran the test (8 passed), and
made it fail three ways and restored it, one of those being the reader's first finding put back.
One blind reader read the note; its findings are applied. The orchestrator gate has not been run
on the test: the integrator has asked for no gate runs until its landing is through.

To spare a Storybook build in CI for one fingerprint line, the seam map's cite of the lifecycle
spec is put back as it was and left stale. The corpus's stale count is 372 for that reason, one
more than before.

### 2026-11-27, a third fault of the same kind, and a test that tries every combination

The integrator's reader closed its two findings and returned the revision once more. A unit
whose only remaining records are ones compaction may not replace, a person's own or one tied to
a commitment, had no reading once a cure was present: the reference function in the test ended
by returning nothing. The reader had found it by trying all the combinations of the facts by
hand, and proposed that the test do the same.

The designing session did that. `open` is now what remains when no other reading holds, so the
rule is total; `retired` holds on the note for the current cure alone, which made one fact
unnecessary; and three consequences are written out in the spec, one of them stated as not
designed (how a unit of kept records closes). The test now runs every one of the 16,384
combinations of the fourteen facts and requires one reading for each where something failed, none
where nothing did, and all nine reachable. With the old rule put back, that test fails. Four
cases were added, making forty-five, and every line citation in the cases and facts was
remapped to the spec as it now stands and checked against the quoted words.

What the designing session did wrong, said plainly: it amended a state machine in prose four
times and asked readers to find what was missing, when the complete check was an afternoon's
loop over fourteen booleans. The integrator's reader found three faults that way before the
session wrote the loop.

Still open, by the reader's notes and now stated in the spec: a unit once closed by a ruling and
later cured again closes by a ruling again; and how a unit of kept records closes is not
designed.

### 2026-11-27, the producer checklist (FC-7), and a mistake of the design's that brit's code exposed

`fc7-producer-checklist.md` is the checklist: 22 lines a producer must meet to be on the loop as
the contract stands, with brit walked through each at its branch tip `a99143327` and one agent
hook walked through each to find where a script has no place. Codex (astra) derived it and made
both walk-throughs. It marked four of brit's lines as failing. A Claude Haiku agent then opened
about 170 of the cited places and read brit's marker and spool functions in full, and none of
the four stood as written: one is latent, one differs from a principle and not from the seam,
one is a real difference, and one was the design's own error. The lifecycle spec had said brit's
repeat marker lives under `feedback-notices/`; brit keeps it under `feedback-markers/` and uses
the other directory for a different thing, and brit's own documentation says so. The spec is
corrected. A Claude scribe agent wrote the prose.

The three differences are written in the document for the brit lane as observations to
reconcile and were passed to the integrator the same hour. Nothing in them says what brit should
do.

For the contract, the finding is the hook's: nothing says who admits a script as a producer,
what a script's emitter is, or how a script leaves a gap note. Those are three things FB-7 needs
before the hook can report on the loop.

The same hour the integrator reported that its four-hour landing of other work had failed in the
eprfs gate on two tests that refuse a key file "inside the git repository at /tmp". The cause was
this session's Codex legs: launched with a write sandbox that includes `/tmp`, they make `/tmp`
look like a git repository for moments at a time. The cure was already written down on this
device and the designing session had used half of it. Every write leg since is launched with
`/tmp` excluded, and the banner is checked.

### 2026-11-27, the judge is rebuilt from rules that are run

The integrator's reader closed its third finding and found two more, of a kind no check of
single states can catch: after its first recurrence a claim fixed by a condition read `reopened`
for good, and a claim could read `retired` on a note for a fix it had since reopened against.
The first is the ordinary life of a test that goes red and green.

The designing session stopped amending the prose and withdrew the five commits that carried it
from the integrator's queue. It wrote the judge down once as sixteen numbered rules. Codex
(astra) built a small model of one claim's life in the orchestrator's test and fifteen scripted
lives, 105 steps, with the reading and the summary state stated after every step. The designing
session ran them, read the main lives step by step, and put each of the two faults back: six
lives fail with one, one with the other. A Claude scribe agent rewrote the spec's section 6 from
the sixteen rules; the designing session checked that nothing outside that section and one
bullet of section 7 had changed, defined one term the rewrite had dropped, and put back seven
true statements it had removed.

What a person's own report cannot do is now said where the steward will see it: a claim reported
only by records a person wrote, or records tied to a commitment, reads `open` even after a fix,
because compaction may not replace such records and nothing else closes them. It is missing node
8 of the spec's section 7a and a tenth decision in its section 16.

Not done: nobody but the designing session has read the rewritten section; the integrator's
reader is asked to attack the lives. No gate has run on any of it.

### 2026-11-27, the model is attacked, and four more faults fall out in one pass

The integrator put a reader on the lives, as asked. It copied the model, wrote twenty-one lives
of its own, and changed the model twenty-four ways to see which changes any life would notice.
The five earlier faults each held. It found four new ones and seven changes that nothing
noticed.

- A reopening whose record a person wrote, arriving during the watch, was later retired under
  the very cure it counted against. `on-watch` and both ways of reading `retired` now require
  that nothing has counted against the current cure since it became current.
- The text and the model disagreed about when a reopening against a release ends, and neither
  was exact. A failure now counts against the latest taken release, at or before its emitter,
  that lists the claim, and the reopening ends when a later listing release has been taken.
- The text said a cure is present only while the running release lists the claim, which would
  drop every cure at the next release. The model was right and the text is corrected.
- A claim from an unknown release was sending summaries, which section 5.5 forbids. It sends
  none.

The rules are now seventeen. The reviewer's lives are kept under their own names beside the
others: forty-three lives, 295 steps, forty-nine cases, 55 tests. With the first of the four
faults put back, three lives fail.

What this showed: six rounds of readers on prose found five faults one at a time. One pass with
the model found four, and told the designing session which of its own lives were too weak to
notice a change. Two things the model cannot express are now said in the spec as not designed:
records dated out of the order they arrive in, and two units of one claim side by side.

The integrator also stopped the designing session's gate run 35 seconds in, because its own next
landing had just entered the same suite; only the address lint had run. No gate has run on any
of this since.

### 2026-11-27, the reader closes its four findings and names two more

The integrator's reader ran fourteen more lives and thirty-five changes against the revised
model. Its four findings are closed, and it judged every rule consistent with the model except
R4. Two things remained.

- When a release cure and a condition cure are both present, nothing said which one compaction
  acts on, and the model preferred the condition, after which a later release could not cure
  the claim again. The release cure now takes precedence, as rule R4 states.
- A device that skips the release that listed a claim never sees the cure, though it runs the
  fix. shem itself took brit 0.3.5, 0.3.9 and 0.3.10 in a day, and none of brit's 72 rows has a
  clearing condition, so for brit this is the ordinary case. The designing session did not
  design a cure for it: the answer is either a cumulative list on brit's side of the seam or a
  read of the releases in between on the device's side, and neither is its to choose alone. It
  is section 7a's node 9 and section 16's decision 11, and a life named for the gap pins what
  happens today.

The model now runs forty-eight lives, 325 steps, and 60 tests, and one guard the reader showed
to be redundant is removed. The reader's view is that a draft with a model that says what it
does not model can go on improving on dev.

### 2026-11-27, one more gap stated, and brit's answer on skipped releases

The integrator's reader made a last pass: the precedence finding is closed, the skipped-release
gap is stated adequately, every change to the model it had found unnoticed is now noticed. One
sequence remained. A claim compacted under a condition cure and then reopened stays `reopened`
after the device takes a release that lists the claim, and neither the retire command nor a
ruling moves it. The text and the model agree with each other and the outcome is still wrong. It
is stated in the spec as a second known gap and pinned by a life, to be settled with the first.

The brit lane answered the first the same hour, through the integrator. It prefers a cumulative
`cures` list and will ship it in brit 0.3.12: each entry `{claim, release, state, cite, summary}`,
append-only and pinned by a test, with a claim's state read from its latest entry in the
declaration of the head release. The designing session accepted, as a design position and not a
ruling, and asked for one change that brit took: the second state is `withdrawn`, not
`reopened`, because `reopened` is what a device reads from what it observes and a withdrawal is
the producer taking back its own claim. Brit has fixed that shape. The batch that followed changed the lives
first, then the rules, then the draft schema, and it replaced this statement of the gap and its
life before either reached dev: the two were handed over, accepted, and then folded into one
range with the batch the next entry describes.

### 2026-11-27, brit makes the list of cures cumulative, and one question goes to the steward

The gap a scripted life had pinned, a device that skips the release that carried a fix, went to
the brit lane through the shem integrator with two ways to close it. Brit chose a cumulative
`cures` list for its release 0.3.12 and fixed the shape: `{claim, release, state, cite,
summary}`, append-only and pinned by a test, a claim's state read from its latest entry in the
head release's declaration, releases ordered by semantic-version precedence. It took the
designing session's one request: the second state is `withdrawn`, since `reopened` is what a
device reads from what it observes. It also took a bound on its two marker directories (4,096
entries, seven days, lock files kept) and will write its limits into its own documentation. These
are design positions agreed between two lanes, not rulings.

The model was changed before any sentence of the spec. Codex (astra) did it in three rounds, each
launched with `/tmp` excluded from its sandbox. The first stopped honestly at two steps the rules
did not decide: after a fix is withdrawn and a later release fixes the claim again, the device
holds nothing new to compact, so the claim could not be watched or closed under the new fix. Two
rules were added for that: a release cure ends a reopening of either kind, which also closes the
second known gap; and a claim whose cure has been counted against moves to a later cure when the
retire command is next run, and its watch starts again. The third round stopped at one step
where the designing session's own brief had expected the wrong reading; the rule was right.

The integrator's reader judged the model sound against thirteen more lives. It also said that
one thing the new rule does is not the designing session's to decide, and the designing session
agrees. When a person's own report reopens a claim and a later release then fixes it, the new
rule would let a machine-checked recovery close the claim while that report stands; yet the same
report standing alone keeps a claim open for good. That is a sharper form of decision 10 of the
lifecycle spec's section 16. The model holds it behind one named switch, set so that the
person's report holds the claim open, and scripts both outcomes as paired lives. It is put to the
steward and not settled here.

The spec's sections 5.4, 5.5, 6, 7a, 12 and 16 were then written from one statement of the rules,
by a scribe agent, and checked by the designing session against the six places it was allowed to
change. The draft declaration schema follows brit's five fields and refuses build metadata in a
version; brit 0.3.10's own file is byte-identical and still accepted.

Counts: 61 lives, 432 steps, 63 cases, 16 facts, 80 tests across the two test files.

### 2026-11-28, two sentences where the prose and the model differed

The integrator's fresh reader walked twenty lives through the prose alone and then compared the
result with the model. Everything agreed except two sentences, and the model was right in both.
The spec said a watch starts at the compaction that made an aggregate; the model starts it at
the retire that made the unit's current cure current, so a claim moved to a later cure is watched
again, and it also requires at least one aggregate, without which "every aggregate" is true of
nothing. And the spec said a withdrawal counts only while it is the latest entry; the model
counts every withdrawn entry in the head's declaration, which is what lets a unit move to the
cure that follows it. Both sentences are corrected, with three statements of what brit "does"
changed to what brit has said it will do.

### 2026-11-28, the one call has four doors that agree on nothing (FC-3)

`fc3-one-call-four-doors.md` sets every field of an observation against the four doors that
record one today: `epr feedback capture`, `ingest-genesis` and `record`, which write to a device's
private store, and `POST /api/v1/observations`, which writes to storage. Codex (astra) read the
code; a Claude Haiku agent opened about 150 citations, confirmed every refusal message character
for character, tested the central claim itself and corrected four citations and one list; a
Claude scribe agent wrote the prose; the designing session corrected one row the scribe had
taken from an imprecise line of its brief.

The finding is that the station's condition cannot be met as things stand. No field is carried
by all four doors in one form; the time of observation is the only one that means the same thing
at all four, and it comes in two forms. One blind reader read the table; its two correctness
findings, a headline that said more than the rows and a row under the wrong heading, are fixed.
The same four names, `run`, `subject`, `kind` and one detail key, mean different things by
door. The table proposes no interface. What it gives the next station is the list of what an
interface would have to translate or leave out.

### 2026-11-28, a person's report is its own record

The integrator's reader had named two corners of the first rule that the prose did not mention
and no life exercised. Pinning them showed the model was wrong, not merely silent. It kept one
record per session and applied that to a person's own report as well: a report written in a
session that already held an automatic record replaced that record, and one written after that
record had been compacted left no record. The design says a record a person wrote is kept as it
is. The rule now says an automatic record is at most one per session and every report a person
writes is its own record, which replaces nothing and is not dropped. Codex (astra) changed the
model after the designing session wrote the rule; one earlier life changed its readings, and a
new life with its twin shows two reports in one session under both outcomes of decision 10.

The same batch removed a guard the reader had shown to be redundant, replaced the working names
in the lives' notes with the design's rule numbers and made the test refuse such names, and
settled three points of wording. Nothing of it has been read by anyone but the designing
session. 66 lives, 465 steps, 85 tests across the two files.

### 2026-11-28, a kept record comes about in two ways, and FC-8

A fresh blind reader of the lifecycle spec, asked about the four sentences the last entry
changed, found that the corrected first rule disagreed with section 5.2 and with the table of
section 7, which both still said one record per session. Codex (astra) then read the store,
read-only, and the designing session checked the lines it quoted. The same-source rule compares
the whole source: a repeat that differs only in its time returns the record already held, and
different evidence under one source is refused. A record a person writes carries the source its
author gives it. A commitment link names one occurrence and protects every record joined to it by
reference. So a kept record comes about in two ways, and the rule had stated one. The model
gained the event `commit`, three lives and two checked changes; a commitment tied where the unit
holds no covered record is refused as not modelled, and the spec lists it as the eighth thing the
model does not handle. The designing session added one life by hand, a person's report made
before the cure beside a covered record. It showed something the spec had not said: such a unit
closes on its covered record while the person's record stands, under either value of the
constant that holds decision 10. The spec now says so and says that whether it should is part of
that decision. 70 lives, 488 steps, 91 tests across the two files.

Station FC-8. Codex (astra) read the edit-time resolver, read-only; a Claude Haiku agent opened
all 54 of its citations (50 supported, 4 in part); a Claude scribe wrote the note,
`fc8-pointer-rule.md`; a fresh blind reader read it as intended and five of its points were
taken. The ledger case already had an advisory rule in `.claude/data/.epr-meta`, and one point
was added to it, in a commit of its own. The failure-list case cannot be written as a rule
today. The station stays open, with five missing nodes named and none proposed as work.

### 2026-11-28, the hold is the question as first asked

The integrator's reader copied the model and ran 27 lives under both values of the constant that
holds decision 10, and 16 changes to the model. Two findings, both where the model and the
spec's own words disagreed. With the constant true, a person's report that a fix had failed
stopped holding the claim once any covered record was also held, or when it was written before
the device compacted, so the claim closed under the default. And a record kept because a
commitment was tied to it never held, because the hold matched a record to its observation by a
field the new event did not carry. The reader said plainly that section 16 gave the steward a
wrong description of the default to decide on, and told him so.

The designing session did not repair the boundary. It had been drawn around which cure a record
counted against, and three corrections had each moved it. The constant now means the question
as section 16 first asked it: can a claim close while a kept record of it stands, without that
record's author. True, the default: a unit that holds any kept record is not compacted, watched
or closed. False: kept records hold nothing. The matching of records to observations is gone
from the model. Codex (astra) made the change, ported twelve of the reader's lives, and added
eight checked changes that each die by a reading. Eight earlier lives changed and keep their old
readings as twins, the life this session wrote by hand among them: what the last entry said it
showed is now true only of its twin. Section 16 puts three things to the steward: which
outcome; whether he wants the narrower rule, which is not modelled; and what releases a held
claim. 107 lives, 784 steps, 73 cases, 34 checked changes, 147 tests across three files.

### 2026-11-28, a held unit that was already archival

The integrator's reader re-ran its first 25 lives under both values and closed both findings.
It left one, small and blocking. Section 7 said a unit that holds a kept record does not leave
the first step. In the model a unit already on watch or archival that then receives a person's
report goes back to `open` and stays, holding its aggregates and its note, so the device sends
`open` after `cured` or `retired` with no recurrence. Section 7 and section 5.5 now say so, and
the reader's life for it is ported with five more: a held unit still reads `superseded`,
`review-due` and `unrecorded`, and `stale-emitter` still comes first. The reader also answered a
doubt this session had sent it: under the default the quiet-watch clause of `retireWhen` cannot
be observed at all (it searched every continuation of four events), so the spec cites the twin
for it. Not even a person's ruling closes a held unit, since a ruling acts on `on-watch`; the
spec says that now, in section 6 and in decision 10. Codex (astra) ported the lives and made the
`commit` event consistent. 120 lives, 848 steps, 40 checked changes, 160 tests across three
files.

### 2026-11-28, a commitment names its record

The integrator's reader passed the batch through station FC-8 as safe to land and left seven
points for a later one. The first was the only one with a consequence: an unnamed commitment
tied the newest session's record, and where that session held only a person's record it tied
nothing, silently, even when an older session held a covered one. The store has no unnamed form,
since a commitment link names one occurrence, so the model's was removed: `session` is required.
The reader's three lives for it are ported, with its life for a kept record that is itself a
recurrence after a note, which reads `reopened` first; section 7 now says so. The check of the
model's changes records how each one dies. Of the eleven that had no witness under the default,
three have one now, one went with the rule it changed, and seven cannot have one because the
hold hides the difference; the quiet-watch clause is among those. Section 5.5's rule for which
numbers a summary carries is prose that nothing checks, and the spec lists that with what the
model does not handle. Codex (astra) did the model side. 132 lives, 918 steps, 41 checked
changes, 172 tests across three files.

### 2026-11-28, a cold reader finds the seam between the judge and the store

The last two changes to the design had had no blind reader, so a fresh one (a Claude Opus agent
that was given the document and nothing else) read all of it as an engineer who would have to
build from it. Its verdict was to revise. It found the order of the nine readings and the hold of
decision 10 stated the same way wherever they appear. What it could not build from was the place
where the judge meets the store: what a unit groups, how many stored records one session leaves,
how one instance of a condition cure is told from the next, what moving an aggregate does in a
store that only appends, and how a receiver checks an emitter.

Codex (astra) checked each of its 23 findings, read-only, against the model, the 132 lives and
the store code, and sorted them: wording the lives already settle, cases nothing decides, and
misreadings. The designing session opened the lives and the code lines it cited before changing
a sentence. No rule changed and no life was added. Twelve conflicts of wording were corrected
from the lives or the code, among them: a unit holds failures from newer emitters too (the
definition said one emitter); a person may rule on any claim on watch (section 14 said only
where no condition is checkable); the spool's run and the zero byte in the session key; the
archival step is left by a late record from the unit's own emitter; and a skipped release, which
section 0 still called a gap after decision 11 settled it. Where the reader had misread, the
sentence it missed was usually far from the one it met, so four of those got a clause where it
stumbled: the verb that writes a commitment link, that a later pass starts a watch's quiet again,
where the judge's terms are defined, and that a captured record has no author for decision 10 to
ask about.

The cases nothing decides went onto the page as such, and a second fresh reader read the result
with one question: where would a builder not know to ask. It too said revise, and it too found
the readings and decision 10 consistent. It went one layer further into the store. Once records
are compacted the store holds aggregates where the model still remembers every observation, and
nothing says how the rules are computed from an aggregate. A late record compacted under a cure
that already has an aggregate would be refused by the store as different evidence under one
source. A person's record has a run its author chose, so the rules that speak of its session
cannot be applied to it. It also caught four of the new gap sentences stating as open what
another section stated as settled, and those were narrowed. Seven more conflicts of wording were
corrected, among them the aggregate's key (the stored tuple has the emitter; R2 did not), the
clause of R10 no reader could parse (the model's rule is that the claim stays reopened until
every cure counted against is cured again), and section 12's session key, which now gives the
form epr's capture writes.

Section 6 now closes with what is not designed on the store side, in three groups: records and
counting, what compaction writes and how it is read back, and what crosses devices and surfaces.
None of it is decided here. The loop is closed on the author's judgment and not on a clean read:
two cold readers in a row agreed on the judge and each found a deeper layer of the same
undesigned thing, which is the contract of the retire command with the store. That is a design
station of its own and not more wording; section 7a names it as node 10, and it is put to the
steward as such. The integrator's
reader reads this change as it does every batch. No rule changed, no life was added and no test
changed: 132 lives, 172 tests across three files.

### 2026-11-28, a reopening is not a latch, and a count that was wrong

The integrator's reader passed the last batch and attacked the two sentences of section 6 this
session had changed without changing a life. R2 it could not part from the model. R10 it could.
The new sentence said a claim reads `reopened` until every cure counted against has been cured
again, which reads as a latch: once cured again, done. The model has no latch. A reopening
against a condition cure is ended by a release cure only while that release cure is present, and
when the producer withdraws it the claim reads `reopened` again with no new observation. The
same story told against a release cure reads `open` at the end, because the entry that cured the
claim again still stands in the cumulative list. Three lives of the reader's pin this as the
model has it (W1, W2, W3); the sentence and the cell of R10 now say "for as long as"; and the
difference between the two endings is listed with what the model does not handle, as undecided.
The model did not change.

The reader also showed that a count in the last entry but one was wrong. That entry said seven
of the model's deliberate changes cannot be caught under the default, because the hold hides the
difference. One of the seven is caught by a four-step life under the default, and another
change, `e`, by a two-step one. Replayed at the earlier commit there were twelve such changes
and not eleven. The note for station FC-4 now gives all twelve by name: four die by a reading
under the default, one was removed with its rule, two die under the default by a stock check
only, and five die only in a twin. For those seven the reason is reasoned from the model and
not searched, apart from the quiet-watch clause. The earlier entry is left as written.

Three wordings followed the reader as well: section 6 says it is the model that compacts beside
a kept record under the other outcome; node 10 of section 7a says what is missing is what the
command does when an address is already held, since section 7 does give each address; and the
table of section 7 says "at each compaction". Codex (astra) did the model side. 137 lives, 946
steps, 41 checked changes, 177 tests across three files.

### 2026-11-28, two more changes get a life under the default, and what the slice's reader left

The integrator's reader had named two checked changes of the model that still listed only a
twin as their witness. Codex (astra) ran both against the 102 lives under the default and found
none that catches either, then searched. One, a commitment refused on a compacted unit, is
caught under the default by a five-step life that ends in the refusal. The other, a commitment
naming a kept record that falls back to the newest covered one, is caught under the default
only in the stock of records: the readings agree, because the kept record holds the unit open
whichever record the commitment marks. Codex's first witness for it caught a counter and not
the record, and to satisfy the check it had added a stock check to an existing twin. The
designing session replaced the witness with one that pins the records, restored the twin, and
changed the check so that a required life names its own kind. It then searched six events deep
for a difference in the reading or the summary state under the default and found none. 139
lives, 954 steps, 154 tests in the reading test.

The founding slice's follow-up fixes passed their independent reader as safe to land, with
seven things for a later batch. Four are code and are in that batch: the drain names each note
it could not remove and why; a relative `HOME` gets a message and a cure that fit it; names
that are not notes are counted apart, so the count of notes read cannot pass 256; and a cure is
not printed with a path a terminal cannot show safely. Two belong to brit, and the brit lane
answered through the integrator that it will change: `HOME` counts only when absolute, no
directory when it is unset, only `*.json` counted toward the limit of 256, and temporary files
older than an hour removed under the spool's lock. The feedback reader already resolves the
directory by that rule. That is brit's statement of intent for its next release, not yet a
release.

The seventh is a missing node, and it is recorded here in the shape the chain wants. Chain:
the capture gap, from brit's note to a held record. Between "the drain appends the note's
record" and "the store reclaims a group it may reclaim", missing node: what a retried note
does after its record was reclaimed. Assertion wanted: a note drained twice is one record for
as long as the note exists. Probe: drain with a note that cannot be removed, reclaim, drain
again. Current state, as the reader found it and this session has not run: the second drain
records it again, once for each reclaim, because the store answers "already held" only while
it holds the address. It belongs with the retire command's contract with the store (node 10
of section 7a), which has no design station yet.

### 2026-11-28, four answers from the steward, and one cost the question left out

With the founding slice and its readers' follow-ups landed or handed over, nothing in this
work's lane could move without the steward. Four questions were put to him as offered options,
and he picked one option of each. His picks, as the labels read:

- What this session takes up next: "Plan slice FB-2". The option said: a plan for the device
  reading its producers' declarations and giving each claim one reading, natively in Rust,
  under the designs' working postures, and no code until he has seen the plan.
- Whether the store's contract gets its own design station before any drain is built: "Own
  station, lives first". It is station FC-11 of the plan now.
- Where the two draft schemas live: "Declaration now, rest later". The producer-declaration
  schema and its test go to `elohim/sdk/schemas/v1/manifest/`; the reading-and-summary schemas
  stay drafts until decision 10 is ruled.
- The fourteen older branches and the `feedback-range` worktree, which cannot be proved
  commit by commit to be on dev: "Keep until the sprint closes".

Not asked, and still his: decision 10's three asks, which acts must name an actor (FC-5), the
seven safeguards FC-9 leaves unanswered, one interface or two carriers (FC-3), whether FC-8's
second case is worth new resolver code, and the difference between how a reopening ends
against a condition cure and against a release cure.

The third question was put without its cost. A file under `elohim/sdk/schemas/v1/manifest/`
selects four pipelines, one of them the Edge storage build, and an Edge build restarts the
fleet. The designing session found that only when it ran the selection for the path, after he
had answered, and stopped to tell the integrator before assembling anything. So "now" is "with
the next planned roll": the move is one closed commit that the integrator holds for a roll
already forming, and it carries no roll tag of this session's. The lesson is the cheap check
that was skipped: run the selection for a path before asking whether to put a file there.

### The declaration schema is in the SDK (lands with a fleet roll)

This entry lands in the same push as the move it describes. The producer-declaration schema is
at `elohim/sdk/schemas/v1/manifest/producer-declaration.schema.json`, its thirty-six fixtures
under `elohim/sdk/schemas/tests/fixtures/producer-declaration/`, and its test is an SDK script
that the orchestrator's test imports, because no gate on a device runs the SDK's own schema
test script. Codex (astra) made the move. The designing session caught two things in it. The
orchestrator's gate runs each named test in a view that holds only the reads the suite
declares, so the moved files had to be declared in `suite-reads.json` or the test would have
passed by hand and failed in the gate; a hand run of the named suite in that view was green.
And Codex had added the test to two scripts in the root `package.json`, one of them by
mistake. Neither edit is kept: a change to that file selects the doorway app, the Edge image
and the storybook by itself, and the shem integrator ruled it out of the roll, so the test
runs in the orchestrator's gate and in no package script. The SDK README's
one line is the fifth pointer of FC-10. The path selects the Edge storage build because the
storage crate's schema contract test loads every schema in that directory as a possible target
of a reference; no view refers to this one.

### 2026-11-28, the store gets its own model, and reading its code finds a rule the contract lacked

Station FC-11 began as the steward picked it ("Own station, lives first"): a model of the store
beside the judge's, with scripted lives, before any prose. Codex (astra) wrote the model and the
lives from the store's Rust and the spec; the designing session set the rule that no step may
state an outcome nobody fixed (each step names the code or the spec words that fix it, or the
model stops at a registered question), read each round, and decided what was its to decide. The
integrator's reader read every commit against the Rust.

What the first rounds corrected. The first model quietly decided two things nobody had decided
(which sessions a compaction selects, and that a protected machine-written record holds its unit
as a kept record does): both became registered questions. Its cite checks could be satisfied by
any text anywhere in a file: a cite's quote must now occur exactly once in its source, and a
cite of the spec's field table must equal a whole row. And an earlier entry of this journal, and
the stations plan, said a spool note read again after its record was reclaimed is recorded
twice. That cannot happen to a spool note today: its record is a failure that names no
participant, and retention never selects one. The general case is real and is a life.

Three questions were the designer's to decide in lives, and two are decided (the steward has
not ruled on either, and both are now in the spec). In the lives, each step that rests on one
of the two says so, so a reader can tell it from a step the steward's design fixes, and the
mark comes off with one edit when he rules. A second compaction of a claim appends its
own aggregate. The records one compaction replaces are its batch, and the aggregate's
`source.item` now ends with a part that names the batch: the address of the list of those
records' addresses, sorted. So the same batch compacted again is the aggregate already held,
and a later batch is a new one. And an aggregate already held is never rewritten
when its unit moves to a later cure: it keeps the cure its batch was compacted under. Neither
needs a change to the store. The judge's model, which rewrote every held aggregate's cure at a
retire, was brought into line by one life written first; no reading changed at any of its 960
steps. The third question, how one instance of a recurring condition cure is told from the
next, is not decided: it waits on how a device observes a condition, and goes to the steward
with a recommendation.

What reading the store found. Retention treats any text in a record that is, whole, a content
address as a reference to something the store must hold, `detail` included, and keeps for good
the whole group of a record that names an address neither the store nor a flow record holds.
The spec had the emitter as a bare release address. And a second piece of work on this
repository, by a session on a sibling device, carries a steward's grant to a service that runs
unattended (the notes call it the carrier); the record it writes into the feedback store when
such a grant fails names the grant's covenant clause by a bare address. A bare release address
would make its record, and everything linked to it, impossible to reclaim, since no flow record
names a release; a bare clause address would do the same wherever no flow record names that
clause, and a report can be about a grant that was never recorded. Nothing sets the release
address yet, so no record was lost to it. The cure is a rule of the contract: an address that names
something held elsewhere carries its kind in front (`release:`, `clause:`). The designing
session wrote it into the spec's section 5.2 as its own decision, in words agreed with the
integrating session and the carrier's author; the steward has not ruled on it. The same reading left one question registered and open
(`compaction-evidence-identity`): what a compaction's interpretation and release link carry in
the fields that give them their identity, and what address a release link's evidence names.

The lives are driven against the real store. A Rust test in the CLI crate reads a fixture
generated from the lives, holding only the steps code fixes, and performs them on a real
store; its first case pins the rule above. It reads a fixture inside its own crate, and not the
documents tree, because it pins what the store's code does and must run in the gate a change
to the store pays; a test in the orchestrator's suite fails when the fixture is not what the
lives give. Driving the real refusal texts corrected one life at once (the store's words for a
retry that tries to change protection are longer than the model's were). Of the 25 lives that
the store's code fixes entirely, ten run to their end there and two part of the way. The other
thirteen cannot be driven as the test stands: three need the clock to move between two
reclaims, two sit within a day of an age boundary, and the others need a drain, a flow record
or an input that the store's explicit reclaim and append do not take, or name references in a
form the stored record does not. The remaining 22 lives each have a step that the spec fixes
and no code implements: no command compacts or retires yet, so nothing on the real store shows
the two rules above, which are designed outcomes and not implemented ones. The fixture lists
every life that is not driven with its reason.

A cost, named. `fc11/lives.json` reached 1.84 MB in four rounds, because the model's addresses
are text that nests inside text and every life states its whole store after every step. The
integrator named it a debt to pay before the next landing. The file is now kept in a short
form (about 246 kB for the same 47 lives), each repeated part stored once, and read by the test
through a loader; expanding the short file gives exactly the long one, and one command prints a
life in full for a reader. The earlier, long versions are in history up to 822 kB.

Not done by this entry's work: the spec's sections 7 and 7a do not yet name the life behind
each statement; eleven questions are open, three of them the steward's; and a scratch replay of
the judge's default lives against the store's model (80 of 104 ran to their end, the rest
stopping at two of the open questions) is not a test in the suite.

### 2026-11-28, the plan for FB-2, and what its first draft would have let pass

The steward picked "Plan slice FB-2": a plan under the designs' working postures, and no code
until he has seen it. The plan is
`genesis/docs/superpowers/plans/2026-11-28-feedback-fb2-device-reading-plan.md`. It cuts the
station in four: the judge's `read` in Rust, checked against the 73 precedence cases (FB-2a);
the facts derived from a unit's stock, checked at every step of every life through a generated
file (FB-2b); `epr feedback triage --readings` over the device's real store (FB-2c); and the
declarations read from the bin store, where a device keeps each release of a tool with its record (FB-2d), which cannot start until the device's brit has a
`feedback` subcommand.

The integrator's reader found the first draft unsafe in three places, and each was corrected
in the plan before it was put in front of the steward. Its Rust tests were named so that the
workspace gate would skip them, and the one gate recipe that runs such tests (the live-corpus
recipe, for tests that read the documents tree) runs only the test targets it names, so nothing
would ever have run them: the plan now adds its target to that recipe's list. It read a
producer's head release and the time that head landed, and named no source for either: FB-2c
now reads a producer view, a small file written by hand that gives a producer's declaration,
its head release and the time the head landed, and says so. And it decided, in passing, what a device
does with a store whose records were reclaimed, which is station FC-11's to say: it now
refuses that store form until FC-11 says how its order is read.

One correction was to the designing session's own rule. The plan derived "was this observation
made after the head landed" from the order in which the device came to hold its records. The
model keeps those two orders apart, on purpose: a record can be made before the head landed
and arrive after. Replayed over the 139 lives the model then had, deriving the one from the
other changed 42 steps in 19 lives. The lives and R11 agree with each other, and the plan was
wrong. It now takes the flag from the record's own time against the time the head landed, and
says whose clock that time is: a captured record's is this device's; a drained note's is the
emitter's own claim, read as stored. That last is an engineering decision of the plan, listed
where its decisions are listed, and the steward may overrule it.

The plan asks the steward two things: whether a record whose provenance is unknown counts as
kept or as covered (kept is recommended; under decision 10's default those claims then read
`open` for good), and whether FB-2c may ship reading hand-written producer views and the
repository's own claims file while brit's declaration waits on a brit release (yes is
recommended). He has not answered yet. Nothing of FB-2 is built.

### 2026-11-28, section 7 names the life behind each statement

The entry above on the store's model ended with what it had not done: the spec's sections 7
and 7a did not name the life behind each statement. Section 7 now ends with a table that does,
statement by statement, and with a list of what the section says that no life shows, because it
is one of the eleven registered questions; each is named with who decides it. Node 10 of
section 7a, which asked for the retire command's contract with the store, says which half is
now designed in lives (what is written when the address is already held) and which is open
(how the judge's facts are read back once the session records are gone). The table changes no
rule. It also says which lives are performed on the real store and which are shown by the
model only: every compaction and every retirement is the model's alone, because no command
compacts or retires yet. The stations plan's FC-11 State sets the Verify line's items beside
their answers and leaves the station unmarked until someone who did not write this reads it.

### 2026-11-28, FC-11's Verify is read as met, with two limits

The integrating session's reader, which did not write the station, read the committed files and
went through FC-11's Verify line item by item, twice finding the last item unmet. The first
time, one row of section 7's new table cited a life that showed less than the row said, and one
statement of the section had no life and was not listed as unshown. The second time, one
decided statement still had no life: that a record a commitment is tied to holds its whole unit
from compaction. The designing session had narrowed the row sooner than change a life for a
table's sake; the reader's answer was that here the life was the gap, and it was right. The life
gained one step, a covered failure beside the tied record, and the reader then showed the step
proves something: the same life with the commitment link taken out compacts both failures into
one aggregate, so only the tie holds the covered one.

The reading then called the Verify line satisfied, with two limits that the station's State
line now carries: eleven of the spec's 41 cases are classed as outside the store, a class the
Verify line does not name; and the judge's lives pass with no existing life or reading changed,
but one life was added and one line of the judge's model was changed. The designing session
marked the station on that reading. The mark says the station's own checks are answered. It is
not the steward's acceptance of the model or of the two rules its author decided, and the State
line says what stays open.

### 2026-11-28, the steward has seen the FB-2 plan, and two of its stations may start

Asked whether he had seen the plan for FB-2 and whether code for it may start, the steward
picked "Seen: start FB-2a and FB-2b (Recommended)" among four offered options. The others were
to hold all code, to have the plan sent again, and to change it first. The option he picked
said what it covers: FB-2a ports the judge's reading into Rust and checks it against the 73
precedence cases; FB-2b derives the facts of a unit and checks them at every step of every
life; neither needs his answers to the plan's two questions. It also said what it does not
cover: FB-2c, the command, still waits on those answers. He has not been asked them again
since, and has not answered them.

The question was put alone, on the integrating session's advice, because everything else in
FB-2 hangs on it. Until it was answered the designing session started nothing of FB-2 and did
not read his silence as sight.

### 2026-11-28, FB-2a: the judge's reading in Rust, and the model in a module of its own

Two pieces of FB-2 were built on the steward's pick. The judge's model moved out of its test
file into `genesis/orchestrator/reading-and-summary-model.mjs`, so that a script can import it
without running the suite; the text the fault table cuts and alters is byte for byte what it
was, and the 42 checked changes die as before. And FB-2a: `read` and `summary_state` in Rust,
ported clause for clause from the model by Codex (astra) and compared with it line by line by
the designing session, with a test that reads the model's own 73 precedence cases and its
reading-to-state mapping from the sprint directory. It compiled and passed at the first run;
with the summary of `on-watch` altered both tests of the cases failed, and with `superseded`
tested first the case `adjacent-retired-superseded` caught it.

Two corrections came out of reading the draft. The crate's register of decision points had the
new entry marked "answered" for eight concerns that only later stations will pin, which that
register's own rules call a claim with nothing behind it: they are marked partial, each naming
the station that will pin it, and one is answered. And `fc4/facts.json` still described the
`aggregates` fact with "retire on cure-available moves existing aggregates to the present
cure", after the rule that a held aggregate is never rewritten had landed: the prose commit's
author and the integrator's reader both missed that sentence. It now says what the rule says.

Not built: the facts of a unit in Rust (the rest of FB-2b), and the command (FB-2c), which waits
on the steward's answers to the plan's two questions. Nothing on a device calls the judge yet.

### 2026-11-29, four answers from the steward: three rules stand, and FB-2c may be built

Four questions were put to the steward in one dialog, each with its options and what each
would mean, and he answered each by a pick. They are recorded as picked. The labels and the
descriptions of the options quoted here and in the FB-2 plan are from the designing session's
own record of that dialog (session `3d494616-084c-40cc-8b6a-5e04ae473ca6` on the device shem,
the questions put at 2026-11-29T00:11:54Z). That record is the session's private transcript on
the device. It is not in this repository, so a reader of the repository can check the picks
against each other across these documents, and cannot check them against the dialog.

The three rules the designing session had decided as the spec's author (a second compaction of
a claim appends its own count; a stored count is never rewritten when its claim moves to a later
fix; an address in a feedback record carries its kind in front): he picked "Let all three stand
(Recommended)". The other options were "Leave them unruled for now" and "I want a brief first".
The spec's section 16 now has an item for what he has ruled, and the three passages point to it;
the 26 steps of the store's lives that carried the mark of an unruled rule have lost it. One
other thing about those steps changed with it: where a step cites the spec sentence that was
reworded to say the rule is ruled, the step's quote follows the new wording. What each step
holds and reads did not change. That pick is his ruling on the rules. It is not his acceptance
of the store's model or of station FC-11, and the stations plan says so.

A record that does not say whether a tool captured it or a person wrote it: he picked "Kept
(Recommended)"; the other option was "Covered". The option said what it costs: such a record is
never compacted or closed by the machine, and may leave old claims open for good.

Whether FB-2c may ship reading hand-written producer views and this repository's own claims
file until brit releases its declaration: he picked "Yes, ship on hand-written views
(Recommended)"; the other option was "No, wait for brit's release". So FB-2c is claimable for
code, and FB-2d still waits on brit.

Whether the Rust test that performs the store's lives on the real store joins the checks of
habit `private-feedback-loop`: he picked "Add it (Recommended)"; the other option was "Leave
the checks as they are". The habit's declaration is changed in its own commit, on that word.

What he was not asked, and is still his: the three questions about the store that are
registered as his (`linked-neighbor`, `fulfilled-link`, `kept-closure`) with decision 10, and
the eight the designing session is to bring him with a recommendation.

### 2026-11-29, FB-2b: the facts of a unit in Rust, checked at every step

`facts`, the function that turns what a device holds for a claim into the sixteen yes-or-no
statements the judge reads, is in Rust beside `read`. A Rust test cannot run the model, so a
generator replays the lives through the model's module and writes what the model holds, derives
and reads at each step; the Rust rebuilds each step from that file and must agree. It agreed at
all 1,014 steps at the first compile (the 960 steps of the lives, and 54 of the extra runs under
both postures of decision 10). Codex (astra) wrote the port and the generator; the designing
session read the port against the model, ran it, and put three faults in on purpose, each of
which the tests caught at a named place.

The generated file would have been 1.05 MB written whole, in the documents tree, a day after
that tree's lives file had to be shrunk. It is 287 kB: each line holds only the unit's keys that
changed, the facts that are true, and the reading; and rebuilding every step from it and running
the model's own functions on the result agrees everywhere, so nothing is lost.

Two checks were added on the integrating session's and its reader's advice, beyond what the
plan asked. The model's reading for all 65,536 combinations of the sixteen facts is written
out once and the Rust `read` must equal it at each, which pins agreement on combinations no
case names. And the ordering of releases, which is new Rust, has a table of its own from the
model's comparison.

That table found a difference. The model's comparison checks nothing about what it is given,
and orders eight spellings that are not releases; the Rust refuses them. The designing session
kept the Rust strict and did not loosen it to match: the table lists the eight apart, the Rust
test requires each to be refused, and a test shows the declaration schema refuses each as a
release, so a valid declaration cannot carry one. That is an engineering decision recorded in
the FB-2 plan, which the steward may overrule.

Not built: FB-2c, the command, which the steward's answers of this day make claimable.

### 2026-11-29, FB-2c: the command that reads a device's own records

`epr feedback triage --readings [--json] [--producer-view <file>]` is built
(`epr-cli/src/feedback/readings.rs`). It reads the store through the store's own `read`, groups
the records into units, builds for each the stock that FB-2b's `facts` reads, and prints one
line per unit: claim, emitter, reading, and the facts that are true. Then, when there are any,
the claims it could not judge, each with its reason, and the declarations it read, refused or
did not find. It writes nothing.

The FB-2 plan had left the mapping from a stored record to the model's observation as "designed
in this station". It is designed now, as seven rules written into the plan's FB-2c station, and
they are engineering decisions the steward may overrule. Two of them were corrected by the build
before a line of the command existed. The agent that wrote the code (Codex, model gpt-6-astra)
was told to stop wherever a rule contradicted a life, and it stopped twice.

- The first cut dated a record by the life's own "made after the head" flag alone. Life
  `mutation-b-failure-before-head` has a failure flagged that way before any head exists, and
  the model's guard (`at > landed`) reads it as before the head that lands later. A device's
  store has no record of where in its log a head landed, so the command takes "made after the
  head landed" from the record's own time against the current head's landing time. The limit:
  a record whose own time says after the landing, although the device held it before, reads
  `stale-emitter` where the model reads `open`. In the 140 lives that guard decides a reading
  at two steps.
- The first cut gave an unknown emitter no release. The model's `known` event changes one flag
  and leaves each observation its release, and with no release the model's comparison throws.
  The lifecycle spec already says "An unknown emitter is ordered as the earliest release", so
  an emitter the view does not list carries `0.0.0-0`. The consequence, stated in a test: a
  failure from an unknown emitter observed after the head landed reads `stale-emitter`; before
  it, or with no head, `unrecorded`.

The integrator asked that these two limits be said where they bite and not only in the plan.
A unit whose reading rests on either carries a note on its own line: that an emitter no view
lists was ordered as the earliest release, or that "behind the head" rests on the record's own
time being later than the landing.

What was run, on this device, with the integrator's word for the cargo seat:
`cargo test -p elohim-epr-cli --features elohim-epr-cli/blob-store --test feedback_readings`:
fifteen tests passed, each of which runs the built binary; `--test feedback_judge` six, and
`--test feedback` (the verb's existing tests) twenty; `cargo fmt --check` and the lint leg
clean. Five deliberate faults were made in the command one at a time and undone. Four failed
at least one test. One did not at first: counting a record made exactly at the landing as made
after it passed every test, because the comparison was written in two places and each covered
for the other. It is written once now (`made_after`), and that fault fails too.

The twenty lives with no retire, condition, horizon or watch event (68 steps) are turned into
records and a producer view by a helper and read through the built binary at every step.
Sixteen are checked against the reading each step states. Four are scripted under the posture
in which a machine's record may close a claim, which the command does not have; each is checked
against what the model reads for the life with the same events under the default posture.

What this costs, which is why the integrator lands it alone: `jsonschema` moves from the
test-only dependencies of `epr-cli` to its dependencies (the lock file is unchanged); the debug
binary grows from 170,297,960 to 176,060,224 bytes; the command embeds the declaration schema,
so the pinned read sets of cargo-bridge and jenkins-bridge each gain that one file; and the
root `justfile`'s live-corpus recipe gains a fifth target.

Not shown, and said in the plan: that a real `CommitmentLink` names the record the model's
`commit` means (the helper chooses it); that real session keys number as the model's sessions
do; that a landing time from the bin store compares correctly with a record's time (FB-2d);
anything about a store that has taken in another device's records. No reading here rests on a
condition, a horizon or a watch, and no declaration is read from a release. The station's box
is not flipped: nobody who did not write this has read it against its Verify line.

### 2026-11-29, FB-2c read by someone else: two defects, and a rule that was wrong

The integrator's reader read FB-2c's committed files. It found the station's Verify items met
or met with a limit, and found things the build's own tests had not. They are corrected in the
command, and the FB-2 plan's rules say what changed.

The command read every outcome but `passed` as a failure, and said nothing about it. The store
has nine outcomes and the model has two events. A claim whose only records were skipped or
unmeasured checks got a reading where the model has no unit. The rule now: `failed`, `refused`,
`reported`, `bridge-declared` and `fallback-declared` are observations that did not pass (the
spec's first sentence counts a warning, a refusal and a failure, and a report a person wrote is
the kept record the design turns on), and a line that rests on any of the last four says so
with their counts; `skipped`, `unmeasured` and `unsupported` are no observation, enter no unit
and are listed as not judged. That is this station's rule, no life scripts it, and it will be
put to the steward as a question, because it decides what he first sees.

The dating rule was said in one direction only. A clock that ran ahead was noted on the line;
a clock that ran behind, which turns a `stale-emitter` into `open` or `cure-available`, was
silent, and a test of mine asserted that silence. The note is now on any unit whose newest
record that did not pass is from a release behind its head, with both times.

One rule was wrong against the spec, and that is the author's error, not a gap. The spec says
output no declaration covers is one claim for each producer, `<producer>/unclassified`. The
command put every such record under `brit/unclassified`, whatever its producer. On a store
whose records predate claim ids, that is one merged unit as the first thing anyone sees. It
follows the spec now.

Also from that reading: the command counts every occurrence into one of three places and
reports nothing if the counts do not add up; a record whose time cannot be read is named; a
line says how many of its records are read as kept only because they do not say who wrote
them, and when its claim also has records listed as not judged; and the plan states three
things it had left unsaid (how `supersedes` is read, that a unit served by the claims file can
hold a cure no head has, and that the view's releases are checked by no schema).

A first cut of this entry and of the plan's rules gave counts taken from a device's own store.
They are removed. A device's records are its holder's; a tracked document is not the place for
them, and the rules stand on the spec and on fixtures.

Run on the building device after the corrections: `--test feedback_readings` 17 passed,
`--test feedback_judge` 6, `--test feedback` 20. Six faults put into the new rules one at a time
each failed a test (a skipped check read as not passing; every unclassified record under brit;
the dating note's direction reversed; an occurrence left out of the count; the provenance note
inverted; the listed-elsewhere note withheld), and a seventh, an outcome left with no rule, the
compiler refused. The station's box stays unmarked
until the same reader has read the corrections.

### 2026-11-29, FB-2a's Verify is read as met

Station FB-2a of the FB-2 plan is marked. The integrator's reader read it on 2026-11-29 at
commit `a0efb9bd7e` (on dev, `e60c5e4236`) and found its Verify satisfied with one limit: the test run
was the author's. The landing that put it on dev ran the station's tests in its own gate, on
the device shem, by a session that did not write them: "[gate] eprfs-live-corpus: --test
feedback_judge passed 5 live leg(s)". That is a statement about the station's checks. It is not
the steward's acceptance of the judge or of anything it reads.

### 2026-11-29, FB-2b's Verify is read as met

Station FB-2b of the FB-2 plan is marked. The integrator's reader read it on 2026-11-29 at
commits `4340c6fd5b` and `9360de0b97` (on dev, `23d541a492` and `7eb7994af9`) and found its Verify satisfied
with one limit: the Rust run was the author's. The same gate line that marks FB-2a answers it,
three of its five live legs being this station's. The mark says that Rust's `facts` equals the
model's on stock the model produced. It does not say that real records become that stock, which
is FB-2c's to show, and it is not the steward's acceptance.

### 2026-11-29, eight answers from the steward, and counts taken out

Two dialogs were put to the steward after the integrator's reader had read station FB-2c, each
question with its options and what each would mean. He answered each by a pick. They are
recorded as picked, in the lifecycle spec's section 16 (items 13 to 15) and, for the store's
three questions, in the store model's register. The options' words are from the designing
session's own record of the dialogs, as before; that record is not in this repository.

His to make, about the store. Whether the machine may close a claim that still holds a kept
record without that record's author: "No, kept records hold it (Recommended)"; also offered
were "Yes, machine may close around them", "Narrower rule: I want a brief" and "Leave it
unruled for now". How the author of a kept record closes a claim only kept records hold: "An
authored closing record (Recommended)"; also offered were "Author releases the evidence" and
"No release". What fulfilment does to a commitment's protection: "Reclaimable after its age
(Recommended)"; also offered were "Protected for good" and "Replace the tie". Whether, if the
machine could close around kept records, compaction may replace a tied record's neighbours:
"Leave open unless 10 is 'Yes' (Recommended)"; also offered were "Whole group remains" and
"Split the group". So that last question is not ruled. It stays open, by his pick.

His to leave or change. Which outcomes count against a claim: "As built (Recommended)"; also
offered were "Only 'failed' counts" and "Everything but 'passed' counts". Whether to rule on
the FB-2 plan's engineering rules: "Leave them as engineering (Recommended)"; the other option
was "I want a brief first". That leaves them the author's and is not a ruling on them.

What these picks do not do. They answer the questions as put. They are not his acceptance of
the judge, the store's model, its lives or any station. And two of them name things nobody has
designed: an authored closing record, and a retention policy that reads fulfilment. The store
model keeps both acts stopping at their question, now marked with his pick, until lives script
them; the judge's switch for decision 10 stays as it was and is his ruling now. The model's own
comment on that switch says so now. One line of code still says "not yet ruled" (the comment on
the same switch in `judge.rs`); it changes with the next change to that crate, since this batch
touches no Rust.

About his store. He was asked what to do about figures taken from this device's feedback
store, and picked three things. The counts an earlier survey had put into the lifecycle spec's
section 3, and that two of the spec's later sentences repeated, are taken out, as he picked. One
sentence of the stations plan repeated them too and is corrected with them; the plan was not
named in his option, and that removal follows his pick and is not itself his pick; three lines of the habit's ledger repeat them too, and their correction is cut and held
(the note below says why); the shape they showed is kept, since the design rests
on the shape. Another design, `2026-11-27-one-loop-for-every-producer-design.md`, repeats one
of them in a table and is not this lane's document; it is named here so that its author can
decide. The designing session's local notes on this device are scrubbed of the figures passed
to it this day. And the read itself is recorded, in the words of the session whose reader made
it:

On 2026-11-29, while reviewing station FB-2c, the integrating session's reviewing agent read
this device's feedback store, read-only, without the steward having asked: it listed the
store's directory (file names, sizes and times); counted records by kind and by outcome, and
by outcome and provenance flag; counted occurrences by whether their subject was a valid claim
id, by producer and outcome; and listed, by producer, the first fifteen distinct subjects that
are not claim ids among the records that did not pass, with their counts. The integrating
session passed some of those counts to the
feedback lane, which wrote them into a draft of this journal and of the FB-2 plan; they were
removed before anything landed. No figure from that read is in this repository. The steward
was told the same day, and this sentence is here on his word.

The local branch that still holds the withdrawn drafts is deleted once FB-2c is on dev, which
is what he picked; the other superseded branches stay until the sprint closes, as he picked
before.

A reader who had seen none of this read the spec's sections 3 and 16 cold. It could tell each
ruling from a posture and said back what each of items 13 to 15 decides and leaves undesigned.
It found section 6 still saying the steward had not ruled on decision 10, which is corrected;
a table row in section 3 whose consequence did not follow from its fact; and a station named
without its plan. It also found that section 3 said counts were taken out while two findings
still give counts. Those are of other things, rows in ledger files this repository tracks and
sprint reports the acceptance suite left on the device, and section 3 now says which counts
went and which stay. Whether those others should go too was not asked of the steward.

### 2026-11-29, a blocker at the landing's assembly: two lock files this lane never looked at

FB-2c was closed by its reader and handed over for landing when the integrator's `just dev
prep`, run on the assembled tree, refused it: the lock files of cargo-bridge and jenkins-bridge
lagged their manifests. Both crates depend on `epr-cli` by path and keep a lock of their own.
FB-2c had made `jsonschema` a plain dependency of `epr-cli`, and a path dependency's
dependencies belong in the dependent's lock. This lane's hand-over had said "the lock file is
unchanged" after checking one lock, the eprfs workspace's, and had run the publish precheck,
which does not look at the bridges. Their gates build with `--locked` in CI, so the landing
would have gone red there after a full run of every gate.

The first cure was asked for and was wrong in a way neither session saw until it was checked:
bring both locks up to date. It was built, with each lock gaining the same 59 packages at the
versions the eprfs lock already holds. The fleet-roll check then refused it. The Edge
pipeline's manifest lists every file under `bridges/` as an input of its storage build, so a
dev tool's lock file would have rebuilt and redeployed the fleet. That commit was discarded
before it was handed over, and the integrator has a backlog row for the width of that input.

The cure that landed changes no lock. The bridges take `epr-cli` with default features off and
never ran the command, so `jsonschema` is an optional dependency behind a feature that is on by
default. The `epr` binary is as it was; a build without the feature refuses `triage --readings`
in one sentence and prints none of the older triage output, and a test shows that. No gate
builds this crate's tests without default features, so that test runs by hand only.

What changes in how this lane hands work over: after any change to a crate's dependencies, run
the whole gate preflight in the worktree, which names a lagging lock; look for crates that
depend on the changed crate by path and keep their own lock; and ask the pipeline graph about
every file outside the crate that the change forces. The integrator's check caught this one,
not this lane's.

The integrator's reader read this batch and corrected it in four places. The account of the
read above is now the reading agent's own, which was fuller than the first one given. Decision
10 was ruled, and two places still said it was not. And "ruled in part" named the wrong
part: the third thing it asks is answered for a record a person wrote and is open for a
record tied to a commitment, which has no author. That open half is registered as a twelfth
question, `tied-hold-release`, his, and not yet put to him. The register had filed all three
of his answers under a key that said ruling, though one of them leaves its question open; the
key says answer now. And an older line of the habit's ledger still gave two figures from the
store; its correction is cut and held with the others.

### 2026-11-29, three more answers: the tied record, the record of the read, the report counts

A third dialog was put to the steward, with the question the reader's finding had opened and
two things that were his to see.

A record tied to a commitment holds its claim and has no author; when the commitment is
fulfilled, does the hold end? He picked "Fulfilment ends the hold (Recommended)". Also offered
were "Held until the record is reclaimed", "The responder writes a closing record" and "Leave
it open for now". So decision 10's third question is answered in both halves: a person's
record is closed by its author's closing record, and a tied record's hold ends with its
commitment's fulfilment. Neither is designed. How the store learns that a commitment was
fulfilled is section 7a's node 2, still missing.

The sentence above that records the read of his store had changed after he was first told of
it, so its final text was shown to him whole and he was asked whether it goes in. He picked
"Yes, as written (Recommended)"; also offered were "Shorter: only that it happened" and "Take
it out".

The lifecycle spec's section 3 still counts the sprint reports the acceptance suite left on
this device. He was asked whether those go too and picked "Keep them (Recommended)"; the other
option was "Remove them too". They stay.

The reader of these last answers asked for three corrections of wording, which are made, and
left one judgement to the designer: how the store learns that a commitment was fulfilled was
said in prose and registered nowhere. It is registered now as `fulfilment-evidence`, a
thirteenth question, the designer's to bring to the steward with a recommendation. Both of his
answers about fulfilment rest on it.

### 2026-11-29, the habit's ledger is corrected in a landing of its own, later

Three commits of this lane change the habit's own file: the delta for FB-2a and FB-2b, and two
that take the store's counts out of three older lines. None of them is on dev with this entry.
A planner of the integrating session measured, on 2026-11-29, why two landings of this day took
as long as they did, by re-running gate selection on the two landing ranges (`brit diff
--name-only A..B | GATE_INPUTS=off node genesis/orchestrator/gate-runner.mjs
--changed-file-list --names`). The local oracle (`brit build affected`) is handed a habit atom
under a crate directory unfiltered and selects about seventeen gate projects for it; the path
walk and CI select none. Of the two landings' 9,916 s and 10,026 s, about 6,326 s and 5,829 s
were selected only by the habit atom, and about 1,401 s of the second only by the root
`justfile`. So no habit file rides a landing until the selector treats such a file as CI does.
The steward was asked in the integrating session on 2026-11-29, "May the local gate stop
handing habit and governance files to that selector, so it selects what CI already selects?",
and picked "Yes, match CI (Recommended)"; also offered were "Yes, but shadow first", "No, keep
selecting them" and "Brief me first". These are the integrating session's words for its own
measurement and for a dialog this lane did not see. The cure is being built. Until the landing that follows it, the habit's
ledger on dev still gives the counts it has given since 2026-11-11 and 2026-11-27. The steward
was told so in the designing session.

### 2026-11-29, FB-2c's Verify is read as met, with two limits

Station FB-2c of the FB-2 plan is marked. The integrator's reader read it on 2026-11-29, found
two defects and a rule that was wrong, read the corrections, and then found all six items of
its Verify line met on fixtures, two with a limit: four lives are checked against their twins
under the default posture, and an unknown emitter observed after a served landing reads
`stale-emitter`. The landing that put the station on dev (`9cf186ff33`) ran its tests in its own gate,
on the device shem, by a session that did not write them: "[gate] eprfs-live-corpus: --test
feedback_readings passed 2 live leg(s)".

It took three tries. The first was stopped at assembly, before any push, for two lock files;
the second was pushed, ran most of a full gate and was refused for a test this lane had never
run; the third landed. Both refusals were of things a whole-crate run or the whole gate preflight would have
shown in this lane, and neither was run here until the integrator's checks named them.

The mark is about the command reading records in a fixture store. It is not the steward's
acceptance, and nobody has run the command on a real store for this station. The habit's own
line for it is cut later, with the other habit commits that are held.

### 2026-11-29, the open list is the designer's, and two ruled acts are scripted as lives

The steward was shown what was still open (whether the tests of the device's reading join the
habit's checks, three small corrections, the design of the closing record and of fulfilment
with the questions that were the designer's to bring him, and the station that waits on brit)
and answered: "not my call, dispatch agents to weigh pros/cons whatever you need to take a working position, and get it done". So those are decided by the designer, as working positions he may overrule, and recorded as
positions and never as his rulings. The integrator at first held that a habit's checks were
still his to promise and withdrew that when told the item was on the list he had answered.

An agent weighed the ten questions against the code and the spec, and a second, read-only,
surveyed the two acts he had ruled and nobody had designed. The survey found that neither needs
a new record kind, which matters because an older epr cannot read a store that holds one: the
closing record is an interpretation the store already accepts, and a fulfilment is a flow event
that names the commitment. It also found nine details that nothing fixed. The designer took a
position on each and on the earlier ones (lifecycle spec, section 16, item 16).

The lives came first. Fourteen were written into the store's model by Codex, to a brief that
forbade choosing an outcome: every step rests on the store's code, the steward's ruling or a
registered position, and none is undecided. The leg stopped twice before writing anything, both
times rightly: the brief named input files in a place its checkout does not have, and then it
had misdescribed two of the model's own tools. The model's test puts every life into the
fixture the Rust store test reads, so that generated file changed too.

Positions that deserve saying in plain words. A kept record that names no participant can never
be closed under the rulings; that is the consequence his earlier pick named, and it stays. The
closing record checks a reported name and authenticates nobody. The tests of the device's
reading are not added to the habit's checks, because they check the judge and not what this
habit promises. And the judge does not yet know a closed or released record: these lives say
what the store holds, and their readings are the unchanged judge's.

Not built: anything in the store, any command, the judge's part. One question stays open with
no position (how one instance of a condition cure is told from the next), and one by the
steward's own pick.

### 2026-11-29, the lives were run by someone else, and one let a tie go

The integrator's reader ran the fourteen lives before any of the prose above was final, and
found what their author had not looked for. The model admitted a closing record whenever its
author was the participant the record named. A record a tool captured names a participant too,
and nobody authored it. With a commitment tied to such a record, a close and then a compaction
removed the tied record and left the link naming nothing: a participant had released a tie
without fulfilment, against the ruling that fulfilment is what ends it. It is cured twice over.
A close is admitted only for a record a person wrote or one of unknown origin, and compaction
never replaces a record a commitment link names. Six more lives and eight more faults in the
model's table guard it.

Two more findings. The lives asserted the unchanged judge's reading after a close or a
fulfilment, where the ruling gives another; those steps now state no reading and say why. And
the register recorded positions with no weighing, though the steward's own sentence had said to
weigh. Each position now carries what is for it, what is against it and why it was taken.

The integrator ruled on whose the positions are: the designer's, kept, with the cautious ones
said to be so and the others named to the steward as ones he may want to override. Of four that
were not cautious, one is moved: who may close is the store's own refusal now, not the
command's alone. Three are kept and named in the spec's item 16 with their alternatives.

Two sentences of the prose were wrong as first written and are corrected: reading a fulfilment
from the flow log is a position about a reader that does not exist, since retention today reads
no fulfilment and protects every commitment link; and the reserved word in `objective` gives a
field its own comment calls a proposal a second meaning.

### 2026-11-30, the station's box, and what was found after it was handed over

Station FC-12 reached dev early on 2026-11-30 with its box unmarked, and stayed unmarked until
its cure landed later the same day, because faults were found in it after it was handed over.
None was found by the agent that wrote them. The first two were found in the designing session's
own lane, by an agent weighing the next station's questions; the rest by the integrator's reader.

An agent weighing the next station's questions noticed that one life's compaction step spoke of a
record the life does not have. The note and a cite had been copied from another life, and so had
the interpretation the step handed the model: it named an aggregate built from the other life's
record. The model accepted an interpretation naming an occurrence the store did not hold. The
real store refuses that. The designing session had compared every compaction step by eye and by
a script and called them clean; the script compared against what the store held, and an earlier
batch's aggregate is held.

The integrator asked its reader for the class and not the instance, three times, and each time
the class was wider. The model's link rules were only "the address is held", where the real
store's rule set is a dozen conditions. A compaction's handed records were not checked to be that
act's own, and thirteen steps in lives that had been on dev since FC-11 were wrong in one of
three ways. The store's admission rules for an append were taken on trust. What ended it was a
list: every place the store's code and the feedback commands can refuse a write, each marked
modelled, not representable or not modelled with its reason, kept in the model's test. The
reader then checked every row against the code itself and found one verb missing.

Three things the designing session got wrong in the cure, and says. It ran the tree suite on a
commit from before the list existed and reported it green; on the batch's tip it failed, because
the suite gives each test a sealed view of declared paths and the list's test read files that
were not declared. It let the list pin source files by their hash, which would have turned the
orchestrator's suite red for any lane that edited them; the integrator ruled the pins out and
names, error texts and counts took their place. And, earlier, it wrote in the spec that a replay
had shown the judge's 960 steps unchanged under a coming change, with nothing in the repository
behind the sentence; the reader caught it and the sentence was withdrawn.

The station's mark is now made, on the reader's reading of its eight checks, with four limits
that the plan states. It is a mark on the model. Nothing of the two acts is built.

A question the cure answered by the designer's position, the same day: a compaction that creates
several aggregates writes one release link for each, because the store's link names one
occurrence.

### 2026-11-30, a refusal that is not an exception, and a recorder that had been refusing for days

Station FC-14 began as a debt named in the cure of FC-12: the store's model said plainly that it
did not model an append refused for capacity, because a bare refusal would have lied. A read of
the code showed why. When a record does not fit, the store first reclaims what is old enough and
writes a receipt; if the record still does not fit it is refused, and the reclaim stays done. A
refused append is a committed act. The model's own machinery assumed that an error meant nothing
had changed. Eight lives now state the two refusals and the reclaim between them, every step by
the code, and one of them was asked for by the integrator so that each fact is a single step a
person can read: a store refusal that removed records; the same record refused again and counted
again; the same record accepted when the store's own rule has made room.

When that was written none of it was checked against the real store. Later the same day the Rust
test learned to drive these lives: eight of ten in full, one for six of its steps, one not at
all, each named. A reader put what that proves exactly: the lives' expectations are the model's
output, so the drive shows that the model and the code agree, and only the byte sizes worked out
by hand, the refusal texts and the digests are independent of the model. The harness was written
without compiling and compiled the first time; whether it could fail was not taken on trust, and
mutating the fixture showed one hole, a swap of two lives, which was then closed. One limit
stays: the store's signal file is rewritten only when the signal's state changes, so the test
cannot show that a refused oversized record leaves capacity unobserved.

The whole crate failed once on the way, on a test in another lane whose fixture writes a script
and runs it while a sibling thread forks. It passed five times alone and the crate passed on the
next run; the integrator gave the flake a row and an owner.

Two premises of the designing session were wrong and were corrected by others the same day. It
had written into two plans, and told the steward, that no brit release ships a declaration. The
brit lane showed that every release since 0.3.10 does; the session had run the command on its own
pinned brit, which is 0.3.5. And the integrator noticed what the session had been filtering out of
its own output for days: every brit command on this device ends by saying its capture was a gap,
because a store has not been migrated to the capacity format and nothing tells a device so. The
session then wrote that up as a fact about "this device's store", and that was wrong too. The
integrator ran brit from the main checkout and from a worktree and read only brit's own line: a
store belongs to a checkout. A worktree is its own root with no store of its own, so every
capture from a worktree is refused; from the main checkout the recorder times out instead, for a
reason nobody has measured. The decision that had been put to the steward, to migrate, was
withdrawn. Station FB-1's entry now carries two missing nodes and decides neither: where a
worktree's captures should go is the steward's question.

The brit lane also settled what names a release: its content address, never the line `--version`
prints, which a local build shares with the release before it.

### 2026-11-30, a release has an address and no order

Station FC-14 is marked. Its eight commits landed with another lane's Rust work so that the long
gate was paid once; the first attempt was refused on a test of that other commit, and the second
went through with the capacity lives' test passing on the real store.

The next station looked close and was not. Reading a producer's declaration from the device's
tool store had been called startable. A survey found that no launcher tells a tool which release
it is, though the spec says it should and the designing session had written that it did: every
emitter captured so far is a tool's own fallback. Behind that stood a second gap. A release's
identity is its address, and the judge orders releases by version; nothing gives an address an
order. That reader is now scripted as lives of a model of its own, kept apart from the judge's
model because that one is changed on a held branch.

The lives were read by someone who did not write them, against the store's code, and matched it.
The reader then found what the designer had claimed too much for. A rule that accepts only a
producer's own release addresses refuses another tool's address; it cannot refuse a tool's own
address carried by a process that is not that release, and a local build started by path inside a
launched tool is exactly that. And a head can lack the store's mark of having been published,
under today's code, when a save fails after the head file is renamed. Both are lives now, and
the second is a row in the device backlog.

Two smaller corrections came the same way. Ingest takes a release's version differently for each
tool, and the session had written brit's way as everyone's. And a commit went in with a test red
and a message that said green, because the command did not stop on the test; nobody had been
given it, and it was replaced.

### 2026-11-30, the judge learns two acts, and five questions go back to the steward

The judge's model now knows the author's close and the release of a commitment's tie. A tied
record is counted apart from kept records, and an authored report can be tied: closing the
report ends one hold, fulfilment the other. A compaction can stand for a released tied record
without replacing it, and its aggregate and the record go together when their resolved group
is reclaimed after its age. A report whose author closed it can read `closed`. These are lives
of the model, not the Rust judge or a command. The judge holds 165 lives and 1,072 steps; the
store holds 69 lives and 305 steps.

The committed account of the implementation (`5dea194c8c`) records four legs, three of which
stopped at a point nothing fixed and came back with a registered question. Each stop was right:
a life needs an outcome fixed by code, a ruling or a named position, and a leg cannot supply
one by guessing. That account does not name the question at each stop. The regression script
that was first kept in scratch is now committed (`67735a78df`): it replays the base's 140 lives
and 960 steps through both models and finds no changed reading or summary state. It does not
compare summary figures, which the base did not compute.

The integrator's reader found something in each of three rounds. The first (`8c35dba358`)
found a double count that nothing computed: an aggregate stood for a still-held record, and
the summary rule counted both, while reading dropped from a count that included a record
never removed. The model now computes the figures and the lives assert them. There are now
114 step expectations derived by hand and 931 frozen from the model as regression pins. The
latter are not independent evidence.

The second round (`581de064af`) found a figure the native store could not compute. The model
had kept a list of sessions in every aggregate and used it to remove overlaps; a native
aggregate keeps their number, not their keys. Those lists are gone and a probe forbids reading
fields the native record does not carry. The reader's example of two kept reports in one
session beside an aggregate did not change: it is two sessions, not three. The designer was
right about that example. The sentence saying sessions were summed was not exact enough.

The third round (`e9bcea980a`) found an overlap the native store can see: a held report shares
a session with a held stood-for record, whose own run still names it. That session is now
counted once. It also found that count meant two things: represented occurrences on an
aggregate and removed records on a note, which could make the note's count zero and fail the
real store's admission. Count now has one positive meaning on both; `detail.dropped` and
`detail.bytes` hold actual removals. The designer was wrong about the invented session list
and wrong about the two meanings of count, and right about the two-report example. The
shared session of a held record and a replaced record remains counted twice, because nothing
held identifies that overlap. The lives now show days moving both earlier on late arrival and
later on reclaim of the earliest group.

Six questions go back to the steward: `closed-precedence`, `closed-summary`, `closed-with-cure-present`,
`stood-for-figures` in three parts, `reclaim-ends-watch` with `reclaimed-unit`, and
`note-beside-later-aggregates`. Each decides what one of his rulings does in a case he was not
shown, and none was on the list his delegation answered. Their provisional choices and
alternatives are in the lifecycle spec, section 16, item 17. The Rust judge does not assert
them. FC-13 stays unmarked until the Rust port and its comparison on every life that rests on
none of them. No command performs either act.

### 2026-12-01, the store's own run of a candidate is an emitter

Another device's session cured the time limit of ingest's `--version` run, and reading its
change twice turned up something that is this sprint's. `brit --version` is not one process: at
its exit brit starts the recorder and waits on it, like any other brit command, when a feedback
policy lies above the working directory. The other session measured that; this one found it the
same hour by reading the pinned brit. So the store's run of a candidate is an emitter. Since the
launcher began to tell a tool which release it is, that candidate inherits the address of the
tool running the store, and a brit candidate ingested by a launched epr would write, under
producer brit, the address of an EPR release. The reader already refuses another tool's address,
so the record reads as unknown; it is still wrong where it is written. The designer's position is
that a candidate the store runs is told nothing and given no store, by parity with the spec's rule
for a candidate named by an override. It is a register entry, a life and node 1a of the FB-2
plan, not built; the session changing that function was asked to build it in the same roll, and
the brit lane is ending capture on a version or help display.

The same check measured what FB-1's second missing node had left unmeasured. From the main
checkout each brit command waits two seconds on a recorder that is then killed, and the recorder
is working for those two seconds, not waiting. The session had written that node the day before
and, after a summary of its own context, found it again as if new; the plan was read before
anything was added to it, and the node was updated and not doubled.

### 2026-12-01, what a capture costs, measured, and a cure that changes only the cost

The node the session had found twice was measured once. On a synthetic store outside the
repository one capture cost a tenth of a second plus more than a third of a second for each
megabyte the store retained, and passed brit's two seconds at the very mark the retention
policy reclaims down to. A store working inside its declared policy was losing captures by
design of the arithmetic, and no store was read to learn it.

Three things the session said and had to take back, each caught by running the thing. That a
killed capture is lost: about half are kept, because the next capture's recovery finishes the
killed one. That the build profile might be the larger lever: it is a tenth, because the
workspace already optimises its dependencies. And a first cut of the cure reworded four lines
the store's lives quote, which one gate showed before anyone had been handed it; the cut was
withdrawn and made narrower, and the gate is now run before every hand-over that touches a
quoted file.

The cure rests on one observation, that decoding a generation is a fold over its lines, so a
generation verified once, plus one line checked against it, is a generation verified. The
integrating session's adversarial reader accepted that and asked for the check of the new
line to be pinned by a test that hands the store a line that is not its entry's. A delegated
leg, asked to extend the saving to recovery, stopped at the old generation: this process has
not read it, and a newer recorder may not be able to. That became a question for the steward,
written into the store's register with no position.

### 2026-12-01, the cure is on dev and in no recorder anyone runs

The six commits landed with a roll, and the landing's gate printed the test that counts one
whole decode where there were six. Nothing changed for an agent. A session runs the recorder
it started with, the device's head is an older build still, and from the main checkout every
brit command waits its two seconds as before. The plan now says so in the node itself: on dev,
not reached, the real command not timed. A cure in source is not a cure a person has, and the
distance between the two is an ingest and a landing that belong to another lane.

Reading the cure turned up the next node. The store refuses any field it does not know, each
entry carries its whole policy, and a device ordinarily runs two recorders at once, the one a
session started with and the head. No test decodes one release's store with another's. The
integrating session wrote the risk as a backlog row; the node is written into the plan as a
proposal, with a probe built from synthetic generations and never from a person's store.

One correction of the session's own. The entry above and two lines elsewhere were dated a day
ahead: the session carried a date across a summary of its own context and did not look at the
clock. They are corrected to the day the device's clock and the commits give.

The node was hours old when its premise was read against history. The integrating session asked
which past releases had changed a stored form, so that the fixtures' list would be known before
anyone built an old recorder. A delegated reading of the stored types' history, checked commit by
commit, answered none: the store's types entered dev in one commit and nothing since has touched
their form. The fear has no instance yet. That makes the test cheaper and not less needed: the
first fixture is today's form and can be written by today's recorder, and the day to commit it is
the day before the form first changes. It also showed that the version number has not moved since
before the store existed, which is the same fact the release-order station met from the other
side: a recorder is told apart by its address and by nothing else.

The test was written the day the node was. A delegated leg wrote it without a compiler and it
compiled the first time; the designing session read it, changed where it kept its scratch, and
broke the store twice on purpose to see both tests go red. Then the gate that pins what other
gates read went red for a reason nobody had planned: the fixture directory had become an input
of five gates that build what is deployed, and a file under a crate's tests had selected ten
pipelines and a fleet roll. The integrating session ruled one way, built the cure for the
selection, found that the cure moved those same pins, and ruled the other way within hours,
saying which of its own statements had been wrong. The batch that landed is the smaller one,
five files, in 195 seconds.

What the test holds is narrower than its name. It does not run an older recorder. It shows that
the recorder being built reads every form that was ever committed, and that what it writes for
fixed inputs is byte for byte what a recorder of that form wrote. The journal of an interrupted
append, which is exactly what a replaced recorder meets at recovery, is not in it yet.

### 2026-12-01, the questions that were waiting, and what was done with them

For a day the session ended each report with a list headed "waiting on you": move the main
checkout, six questions on the judge, where a worktree's captures go, a question about recovery.
The steward replied in one line, typed to the designing session: "don't wait on me.. consult and confer with the other session here." A register that labels a question "the steward's"
says who may overrule it. It had been read as a reason to stop.

So the two sessions conferred, and the integrating session set the limit that makes the rest
safe: a sentence typed to one session releases the holds that were the sessions' own and lets the
designer take positions, and it does not stand in for him on any act that writes into his record,
touches his uncommitted files or restarts his device. Two such acts it prepared and put to him
directly on 2026-12-01, with an inventory of the main checkout in hand: fast-forwarding the main
checkout and landing a new epr head, and what to do with an uncommitted brit draft found there.
As the integrating session reports his picks, he chose "Yes, after the roll (Recommended)" and
"Leave it; brit waits". He answered those two acts. He answered none of the six questions and
none of the positions.

The positions are recorded as the designer's, each with his sentence as typed and what was
weighed, and none as his answer. Six are the recommendations he had already been shown. One of
them changes what the model does, and it was changed in the lives first: when a note and a later
batch are both held, the figures a producer would be told are of both. Three had no
recommendation and were weighed by a delegated reading, which corrected the session's own lean on
the first: it had meant to route worktree captures into the main checkout's store, and the
weighing found that a capture today carries no one's name and that a commitment made in one
checkout does not protect a record kept in another. The position became the opposite of the
lean: nothing is recorded from a worktree for now, and the device is to say so.

What this cost was a day. What it did not cost is anything of his: no variable was set, nothing
was sent, nothing was written into his store.

The first hand-over of this batch, the one that took these positions into the models, was wrong in a way worth keeping. The designing session called
a batch green that changed fixtures two other test files read, without running those files; the
port plan inside the same batch listed the six tests that would fail. It was caught by reading
that plan again before anything was queued, and the tests were then run red before the cure was
written, so that the cure had something to answer.

### 2026-12-01, what an interrupted write leaves, and a record a tool was told had failed

The form a store is left in when a write is stopped half-way is committed now too, for each of
six points after its journal exists, and a test recovers every one of them. It could not live
beside the first fixtures: stopping a write on purpose needs a seam that exists only inside the
crate. The integrating session bounded it before it was written. The same recorder writes and
recovers these fixtures, and the test says nothing about a copy the recovering recorder cannot
read, because that is a question about what may disappear and it was not the test's to settle.

Running it settled something the plan had not said. A read does not recover. It answers from
whatever checkpoint the interruption left, and when a write is stopped at the moment its new
checkpoint has become the active one, or after, a read returns the record whose write had told
its caller it failed. A person can read a record their tool was told had failed. Nothing was
changed to make that so or to stop it. It is written into the plan as a fact, and it goes into
the register beside the recovery question when that entry next lands, since it holds whichever
way that question is answered.

### 2026-12-01, the cure that was measured on the wrong stores

The first real timing after the cure was installed showed that nothing had changed for the
person: two seconds on every brit command from the main checkout, the new recorder killed each
time, computing throughout. The designing session's first explanation was a cycle of kills and
recoveries, and it proposed a recovery by hand as the relief. Both were wrong. Waiting for a
quieter device and measuring again would have told nothing: the recorder already had a whole
core to itself, so load was not what kept it over. What told was the code read again with one question, what else does an append
read, and a synthetic store given a flow log of real size. Every store the cure had been
measured on had an empty flow log, so its figures were true of the store alone.

The cure for that is small, and its claim is narrower than its figures. A second reader, told to
find faults, found the state it does not help: records that would be reclaimable except that the
flow log refers to them. The session then built that state on a synthetic store to have a
figure, and learned how it arises: not from a note that mentions a record, but from a proposed
response to it. It had also told the integrating session that a wrong set of references could
only over-protect, and a design draft showed that false: a record that refers to something the
store does not hold is protected for as long as that reference is unknown, and it stops being
unknown once the flow log holds it, so an extra reference can take a protection away. A kept set
of references must be exact or not used.

Then it guessed where the remaining time went, in the copying of each value, wrote the change,
proved it the same, and measured it: a small part of what was hoped. The time was in asking two
million nodes a question whose answer is no. The second reader had already named the change that
answers that, asking only the nodes that could say yes, and with it the collecting went from 1.7
seconds to 0.2. The state the first change does not help came down to the deadline and not under
it, which is where the session stopped and said so. Two of its own checks failed it on the way:
a test that read fixtures from the wrong place re-keyed five other gates, and a script ran its
checks on the commit before the one it was given. The first was caught by the audit that exists
for it; the second by reading the first line of the log. The measuring kit now varies the flow
log's size beside the store's fullness, a guess about cost is measured before it is written as a
cause, and a script that checks a commit first checks that it is standing on it.
