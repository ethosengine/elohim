---
id: feedback-contract-fc13-five-questions
title: "Feedback contract, FC-13 — six questions for the steward"
date: 2026-11-30
status: OPEN
steward: human:matthew
author: shem session 3d494616 (Claude Fable 5.2), the designing session; the cases come from lives written by Codex (astra) and read by the integrating session's reviewing agent
serves: [private-feedback-loop]
cites:
  - "feedback-as-a-lifecycle-item-design | the design whose section 16, item 17, lists these six questions and whose sections 5.5, 6 and 7 say what each provisional choice does | sha256:5f797ee467872a33 | path: genesis/docs/superpowers/specs/2026-11-26-feedback-as-a-lifecycle-item-design.md"
  - "feedback-loop-contract-plan | the plan whose station FC-13 cannot be marked, and whose Rust port is held, until these six are answered | sha256:9a30685da4806dd2 | path: genesis/docs/superpowers/plans/2026-11-27-feedback-loop-contract-plan.md"
---

# FC-13: six questions for the steward

> **What became of these six (2026-12-01).** This document was put in front of the steward on
> 2026-11-30 and he did not answer it. On 2026-12-01 he typed to the designing session:
> "don't wait on me.. consult and confer with the other session here." The designing and integrating sessions
> conferred, and the designer took a position on each question. They are the recommendations
> written below, unchanged: 1 A, 2 A, 3a A, 3b A, 3c A, 4 A for now, 5 B, 6 A for now. Each is
> recorded in `fc11/undecided.json` as the designer's position with his sentence as typed and what
> was weighed. None is his answer, and he may overrule any of them by saying so; the entry and the
> lives that rest on it say which lines would change. Only question 5 changed what the model does.
> Two parts of question 3 stop being cheap to change once compaction writes real aggregates
> (3b and 3c), and are to be put to him again before that is built. The text below is kept as it
> was shown to him.

Written on 2026-11-30 by the designing session, for Matthew. About fifteen minutes. Each question has the
answers on offer, what each does to a person, the choice the model runs on today, and my
recommendation. None of the provisional choices is your ruling, and nothing here is built in Rust
or in a command.

**Why these are yours.** On 2026-11-29 you ruled that the author of a report may close it, that
fulfilment ends the hold of a record a commitment is tied to, and that a fulfilled group may be
reclaimed after its age. Teaching the judge those rulings turned up six cases you were not shown.
Each decides what a person sees, what leaves their device, what a number in their store means, or
what disappears. None was on the list you answered with "not my call".

**What waits on you.** The Rust judge is not ported, on the integrator's ruling, because in Rust
the order of readings and what each sends are code: porting any of it would assert an answer to
questions 1, 2 and 6. So station FC-13 stays on its branch, read and not landed, until you answer.
Two later stations wait on some of these as well: FB-5, which builds compaction, writes what
question 3 defines and meets what question 4 decides; FB-6, which builds retirement, depends on
question 4. Both also wait on your ruling on the retention policy. Nothing else in the sprint
waits on these six.

**Which answers are hard to change later.** Today none: no command compacts, nothing is sent, and
no record has been written under any of these choices. Once compaction runs on real stores, two
parts of question 3 are fixed in the records already written: whether every aggregate keeps the
keys of its sessions or only their number (3b below), and whether what was removed is a value
written when the act happens and never changed (3c below). A new word on
the wire (question 2, answer C, and question 6) changes the summary's format for every receiver.
The rest can be changed by changing code.

---

## 1. Does an author's close outrank evidence that a fix failed?

*The case.* Dana reports a failure. The producer ships a fix. Dana's next run fails again on the
fixed release, so the claim reads **reopened** and the producer is told so. Then Dana closes her
report.

- **A. Evidence first** (what the model runs today). The claim still reads reopened, and the
  producer is still told reopened. Dana's close changes nothing anyone else hears; on her own
  device the claim she closed still shows as reopened.
- **B. The close first.** The claim reads closed and nothing more is sent. The producer was told
  the fix failed and hears nothing further about it.

The same choice decides one more case. When a failure was recorded by a version of the tool
older than the one the device now has, and no run on the newer version has been seen yet, the
judge reads the claim as "stale emitter": it may already be fixed, and nobody knows. If Dana
closes such a report, A still reads it as stale emitter and B reads it as closed.

*I recommend A.* A failed fix is evidence about the producer's claim, not about Dana's report, and
it should reach the producer whoever closes what. The cost is on Dana's own screen, and could be
met later by showing her both facts.

## 2. Is a producer ever told that a claim was closed by its author?

*The case.* Dana reports a failure, the producer is told the claim is **open**, and Dana later
closes her report with no fix shipped.

- **A. Nothing is sent** (today). The producer's last word on the claim stays "open" for good.
- **B. It is sent as retired.** The producer sees the claim end, but "retired" means a fix was
  proven, and nothing was fixed.
- **C. A new word on the wire, "closed".** Truthful, but it is a change to the summary's format
  that every receiver must learn; a receiver that checks the list of states refuses it today.

*I recommend A for now, and C when the summary's format is next revised.* B says something false
in this case. Question 6 is the same question when a fix has shipped, where B is not false in the
same way.

## 3. What do the numbers mean when an aggregate stands for a record that is still held?

*The case.* A failure was captured, someone committed to repair it, and the repair was done, so
the record no longer holds its claim. A fix ships and the device compacts. The record cannot be
replaced, because the commitment's link names it, so the aggregate is written beside it and
*stands for* it. The record and the aggregate now describe the same failure.

Three parts.

**3a. Counted once or twice?**
- **A. Once** (today). The failure is one session and one occurrence in what the producer is told,
  and "dropped" counts only records actually removed (here, none).
- **B. Twice.** The producer is told of a session and a removal that did not happen.
- **C. The aggregate carries nothing for that record until the record is reclaimed.** Truthful, but
  the store would have to rewrite a record later, and it rewrites none.

*I recommend A.*

**3b. A limit that comes with A.** If a person's report and a captured record share a session, and
the captured record was *replaced* by an aggregate, that session is counted twice. The device
cannot see the overlap, because an aggregate keeps a number of sessions and not which ones.
- **A. Accept the limit** (today).
- **B. Aggregates keep their sessions' keys.** The count becomes exact. Each aggregate grows by a
  key for every session, and session identity stays in the store after the records are gone.

*I recommend A.* B keeps more about a person's sessions than the design otherwise does.

**3c. Where "what was removed" lives.**
- **A. Its own value, beside the bytes** (today). "Count" always means occurrences stood in for;
  "dropped" is written when the act happens and never changes.
- **B. Derived: count less the stood-for records still held.** No new value, but a figure the
  producer was already sent changes later, when the record is finally reclaimed.

*I recommend A.*

One thing A produces that you may not expect: a claim whose only record was such a repaired
failure ends with the producer told "retired, nothing dropped, zero bytes".

## 4. May a reclaim end a watch without a word?

*The case.* After a fix ships, the claim is on watch: the producer has been told **cured**, and the
device is waiting for a clean run before it calls the claim retired. Your ruling lets a fulfilled
group be reclaimed once it is old enough. If that happens during the watch, every record of the
claim goes, and the claim vanishes from the device.

- **A. It vanishes silently** (today). The producer was told cured and never hears whether it held.
- **B. The group is held until the watch ends.** The producer always gets the last word. Retention
  would then depend on the judge's reading, which the store does not know today.
- **C. Something is sent when the claim vanishes.** Needs a word for it on the wire.

*I recommend A for now, and to decide it again when compaction is built on the real store.* No
command compacts or reclaims a watched group today, so nothing is lost by waiting, and B is a
change to what the store must know.

## 5. Which figures are sent when a note and a later aggregate are both held?

*The case.* A claim was fixed, watched and retired: the device holds one archival note. It fails
again, is fixed again, and the device compacts the new records into a new aggregate. It now holds
the old note and a newer aggregate the note does not cover.

- **A. The note's figures alone** (today; it is what the design's sentence implies). The newer
  batch is held and left out of what the producer is told.
- **B. The note and the later batches, summed.** Their sessions, dropped and bytes are added and
  the days span both. A session that is in the note and in a later batch is counted twice: a note
  and an aggregate each keep a number of sessions and not which ones, so this carries the limit of
  3b.
- **C. Nothing until a new note is written.**

*I recommend B.* It tells the producer of everything the device holds, at the cost of that
double count; A leaves a held batch out. I left the model on A only so that nothing a summary
would send changed before you had seen it.

---

## 6. A closed report when a fix has shipped: is the producer told anything?

*The case.* Dana reports a failure. The producer ships a fix. Dana's device has not yet had a
clean run on the fixed release, and Dana closes her report. (Or she closes it first and the fix
ships afterwards: the model reads both orders the same.)

- **A. Nothing is sent** (today). The claim reads closed. The producer shipped the fix and never
  hears "cured" or "retired" for this claim: its last word stays "open".
- **B. It is sent as cured, or as retired.** The producer hears that its fix was taken. But no
  clean run proved the fix on Dana's device, which is what those words mean everywhere else.
- **C. The new word "closed"**, as in question 2: truthful, and a change to the format.

This differs from question 2 because here the producer did the work. Under B the summary would
say a little more than the device knows; under A a producer that fixed something hears nothing.

*I recommend A for now and C when the format is next revised, as for question 2.* The device has
not seen the fix work, and Dana's reason for closing is hers; I would not have the device say
"cured" on a guess. I hold this one less firmly than question 2.

## Found, for later

Two things came up while reading how the real store behaves when it is full. Neither is asked
of you now. They are here so that the whole frontier is in one place.

**A refused record can still cost old records, and the counter counts attempts.** When a new
record does not fit, the store first reclaims old records that are safe to drop, and writes a
receipt. If the new record still does not fit, it is refused, and the reclaim stays done: the old
records are gone and the new one was never written. That is what the code does today, and nothing
shows it to a person. A counter of refused captures goes up on every refusal, so the same record
tried three times counts three. A record that is simply too large is refused without the store
noting how full it is; a record refused because the store is full is noted. When that counter is
first shown to you or sent anywhere, whether it counts attempts or distinct records will be
yours to say. Station
FC-14 is writing these behaviours down as lives of the store's model, by the code, and choosing
nothing.

**A compaction could stop half-way.** No command compacts today. When one is built (stations FB-5
and FB-6), it removes records and writes an aggregate in their place. If the aggregate cannot be
written, the same kind of half-done effect is possible. The choices are to allow it, to write the
aggregate before removing anything so that a refusal removes nothing, or to make the replacement
one indivisible act. It is registered as an open question against those stations, with no choice
made, and it is yours because it decides what can disappear.

**Where the detail is.** The register entries `closed-precedence`, `closed-summary`,
`stood-for-figures`, `reclaim-ends-watch` (with `reclaimed-unit`), `note-beside-later-aggregates`
and `closed-with-cure-present`
in `fc11/undecided.json` carry each choice with what was weighed. Every life step that rests on
one says so. The lifecycle spec's section 16, item 17, lists them. The file keeps its first name,
from when the questions were five.
