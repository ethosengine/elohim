---
epr-habit-version: 1
id: way-reads-true
invariant: >-
  A reading made through a way never says more than the records behind it. Every line it prints
  opens to a record this device holds; a question no record answers reads open; a record this
  device could not read reads unread and never open; a declared promise without current evidence
  reads said and never shown, and a status word in its own file is not evidence; a promise whose own record says it does not hold is never counted as
  kept; and a line resting on one party's own word, a device's attestation about itself included,
  is never printed as vouched for by the stewards who tend the network. A reading is computed, never stored, carries no score, and changes nothing it reads.
status: red
active: false
checks:
  - "cargo test -p elohim-epr-cli --features blob-store --lib way:: (the fold: every answer state, whose word a line rests on, two ways over one record, no score in the output; the command: arguments refused by name, and record text cannot pass for a line of its own)"
  - "cargo test -p elohim-epr-cli --features blob-store --test way (the command over real directories: missing, unreadable, failed and borrowed promises, new files, newer runs, limits nobody hears, a withdrawal and who made it, a read that leaves nothing behind)"
first_move: >-
  Wire the steps of way-reads-the-whole.feature, which is still @wip, so a person's reading is proved
  end to end and not only by the crates' own tests.
refs:
  - genesis/docs/superpowers/specs/2026-12-24-ways-and-means-lens-design.md
  - genesis/docs/superpowers/specs/2026-12-24-ways-and-means-graduation-design.md
  - genesis/a2o/features/devflow/way-reads-the-whole.feature
retire-when: >-
  every surface that prints a reading obtains it from the one fold, and a property test over that
  fold refuses a line without a record and a state above its evidence, so an untrue reading cannot
  be constructed.
---

DELTA 2026-12-24 (born UNWIRED): declared with the design, before the fold exists. The steward asked
for a lens over the existing primitives rather than a new record, so the thing worth keeping is that
the lens does not flatter what it reads. The same day the steward named the drift to watch: the root is
the network of stewards, not the device, so each line also says whose word it rests on.

DELTA 2026-12-24 (RED: its crate tests pass and its story does not run yet): the fold, `epr way show |
check | diff | sign` and their tests exist, and `just gate elohim-epr` and `just gate eprfs` run them. The first
outside check of a real reading, by the session that keeps the CI/CD epic, found it breaking this habit's own
rule: it copied a habit's status word onto its checks, so checks nobody saw run read as shown or failed.
Repaired, with that check's other points: only a recorded run on these files shows a check, an answer that does
not hold has a state of its own and is read first, a cut sentence is marked, and a gate line names what it
compared. Also learned today: with no network the landing reading was byte-identical; one shared meal, read with
real files, kept all nine questions and found three faults in the reader, now fixed; two fresh writers given only
the guide each wrote a Way that `epr way check` accepted (12 gaps found in the guide, then 7 smaller ones); two
blind-reader rounds ended READY on the epic and the story, and both were edited after that. Green waits for
the story's steps, and is worth more with a second device's reading and a Way approved by a second steward.

DELTA 2026-12-24 (still RED: two reviews found it broken again, and it is repaired): one review by this session's
readers and one by the CI/CD epic's session, each finding tried by a sceptic. Lines said more than their records:
a new uncommitted file did not count as a change, so a stale run read as shown; a newer failed run was dropped
without a word; "no gate covers it" and "nobody is named to hear it" were printed where records said otherwise; an
unreadable manifest read open. Each now has a test over a real repository, and writing them found one more: an edit
to the first file listed was missed. A second look by the same peer found the repair short in two places, now
mended: a failed gate still left its promise reading green from the directory above, and a repository kept inside
this one read as having no gate. A run also stops speaking once a file its gate declares as input changes.
Starting point for the design's own stopping rule: `genesis/orchestrator` leaves
3 of 9 questions open, `app/lamad` 6 of 9.

DELTA 2026-12-24 (still RED): `epr way sign` was lifted out. The steward ruled that signing is the CI/CD epic's
work and its call, and that epic chose to add it later, on the signed form its grants and notes will share. The fold moved from `epr-rea` into the `epr`
command, its only user, and this habit moved with it, so a repair to it restarts nothing.
