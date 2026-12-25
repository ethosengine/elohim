---
title: "When may a device say no stop stands"
id: landing-stop-doubt-design
status: Draft
class: process-meta
date: 2026-12-24
steward: human:matthew
context-tier: disclosed
topic:
  - peer-landing
  - landing-stop
  - peer-heads
serves: [sprint-lands-each-closure-once]
graduation-trigger: >-
  The cases of section 4 are tests that fail without their line, and two devices settle a mark on
  a real link while one of them is busy.
cites: []
---

# When may a device say "no stop stands"?

This is a proposal for backlog row 312 (`steward-device-arrival-open-items`), inside `F3-ready-off`; peer landing stays off until it is built.
Read at a611482d5. By reading only: nothing was built or run. Line counts are estimates.
P = `elohim/eprfs/eprfs-peer/src`, C = `elohim/eprfs/epr-cli/src/flow`. B is the reading device, A a sibling.
A "root" names one full state of A's channel. A "head" is A's signed message `{device, root, seq, at}`.

**In short.** Keep a list of devices that are "not settled". A device goes on the list when it names a root that B has not recorded,
and after every whole fold. It leaves the list by itself in one way only: B asks A directly, and A says that its latest root is the one
B holds whole. A person at B can also accept the doubt (section 5). The question exists on the wire already (`TierRequest::Head`, P/tier.rs:171). Folding does not change. No wire change.

## 1. Today
| Field in heads.json | Meaning | Written |
|---|---|---|
| `devices[A]` | last head folded whole, with `coverage {events, log_offset}` | `folded()`, P/announce.rs:302 |
| `channel.advertised[A]` | highest number heard; one above the last folded when A counts again | `judge()`, P/announce.rs:229-241 |

The stop reader says "in doubt" when `advertised != devices[A].seq` (C/carry/halt.rs:361-366). The signer check, the lane check and
the presence view compare the same numbers (C/carry.rs:2009, epr-cli/src/peer/lane.rs:296, C/presence/read.rs:69 and 150). The lease
reader (P/lease_view.rs) does not read `advertised`; it uses the coverage and the acknowledgements.

### Gap 1: a whole fold of one root vouches for records of another (false clear)
1. H1 stands. A lifts it (U) and pulls its own stop H2. Both are in root R2, seq 6.
2. B folds R2 and is cut short: the log has U and not H2. `advertised` = 6.
3. A late head, seq 5 on the older root R1, is folded whole. The coverage counts all records held from A, U too (P/fold.rs:1012-1016,
   P/daemon.rs:3109-3115). The numbers still differ, so B says unknown. So far good.
4. The roster stops admitting A. While the daemon has not reloaded the roster, or is stopped, `devices[A]` is still there, so U lifts H1
   (C/carry/halt.rs:213-221). The doubt is asked only of admitted devices (line 312). B says **clear**, although H2 stands.

### Gap 2: a number cannot say which root is in doubt (false clear)
1. B has folded seq 7 on R. A's head seq 8, also on R, is delayed.
2. A loses heads.json, counts from 1, and announces seq 1 on S, which holds a stop. B marks 8 (P/announce.rs:236-241).
3. The delayed seq 8 arrives. Its root is the recorded one, so B records it without a fetch (P/daemon.rs:2933-2947). Now both numbers
   are 8, and B says **clear** until A's next head.

### Gap 3: a device that comes back with new numbers (unknown for weeks)
A was at 100,000 and leaves the roster: `devices[A]` goes, `advertised` stays (P/announce.rs:321-338). It comes back without its table
and counts from 1. B folds every head whole and still says **unknown**, for about 35 days at one head per 30 s. All five readers do.

### Gap 4: two clocks for silence
`reading()` judges silence by the time it runs (C/carry/halt.rs:380). The decision takes its own, later time (C/carry/update.rs:902).

## 2. What must be true
> B says "clear" only if, for every admitted device, the recorded root is held whole here, and that device has itself named it as its
> latest root after every head with another root that B heard.

Why this is enough:
- **The latest root has every stop of the older ones.** No policy can withhold a stop (P/allow.rs:295-298), and a root is made from the
  whole log (P/channel.rs:216-232). Two exceptions: A lost records (section 7), or A cannot build a new root, and then it goes on
  announcing the old one (P/daemon.rs:2840-2848).
- **The answer is never older than a head heard before the question.** A saves a head, then puts it where the question is answered,
  then sends it (P/daemon.rs:2025-2029).
- **The answer is never from before A's present start.** Today it can be: the answered head is filled from heads.json before the log is
  read (P/daemon.rs:618). An older heads.json with a whole log would then confirm a root without the newest stop. So it starts empty,
  and only the first head announced in this run fills it. Until then A answers "no head". It is emptied again while A's last projection has
  failed, so A does not confirm an old root when it knows that it could not build the new one, and while its log lacks records it announced.

## 3. The rule
### State
```
channel.unsettled: Option<BTreeSet<did>>     in heads.json; None = written by a daemon that does not know this rule
asking: HashMap<did, {number, clean, owed}>   in memory; one question is out. clean = no head with another root was heard since;
                                             owed = something asked for another question meanwhile
```

### Mark (put the device in `unsettled`)
1. In `judge()`: any verified head of an admitted device that names another root than the recorded one, or when none is recorded,
   **whatever its number, its time and the verdict**. The table is saved before a fold can add a row (P/daemon.rs:2877-2881). An ignored
   head marks too: its question can be lost, and then nothing would ask again before A's next head.
2. In `folded()`: whenever a fold wrote a new coverage. That coverage counts all rows held from A, so it needs a new answer.
3. In `judge()`: a head that verifies, from a device that is **not admitted but still has a row**, and that names another root than the row.
   While the roster cannot be read B admits nobody and keeps the rows on purpose (`reload_roster`), so such a head was dropped without a
   trace. It gets a mark and nothing else: no number, no fold, no question until the device is admitted again. Marking every device after a
   failed read would let a sleeping one block.
4. In `forget_unadmitted()`: each device whose recorded head is dropped because a roster that was read does not admit it. Without a row,
   what it announces while it is off the roster leaves no trace, and a stop in that would read as clear once it is admitted again. A
   roster file that is missing for a moment reads as an empty one and marks every recorded device. One that is away then stays unknown
   until it is back.

A periodic head on the recorded root marks nothing. It is recorded at once, as today, also while A is marked.

### Ask (one `Head` request, on a task of its own, at most 5 s)
- After a whole fold, and after each head of A that started no fold, if A is marked.
- Only if a head of A is recorded, no fold of A runs, and no question to A is out. If one is out, it is **owed**: ask when it returns.
- On every tick, if A is marked and no question to A is out: at once after a start or a new mark, and after an answer that did not settle
  A with a growing wait (5 s to 10 min). So A is asked although no head of A arrives here. The wait bounds it; it cannot run in a loop.
- Each question has a number. Only the answer to the question that is out can **settle**, so an answer from before A left the roster and
  returned settles nothing. An answer that does not confirm marks A whatever its number, and makes the question that is out not clean.
  The recorded root must still be the one the question was asked about.

### When the answer comes
| Answer | Effect |
|---|---|
| signed by A, names the recorded root, the question still clean | **settled**: remove the mark, set `advertised[A]` to the recorded `seq`, save |
| the same, but not clean | nothing; ask again |
| signed by A, names another root | mark. If its number is above the recorded one, give it to `heard()`, so it is folded now |
| A answers "no head" | stays marked, or is marked, and is asked again after the wait: A is there and does not confirm (it does not admit B, or it has not announced since its start) |
| no connection, no answer in time or bad signature | nothing; ask again after the wait |
| A is no longer admitted, or the number is not the one out | it settles nothing. If it names another root or is "no head", mark as `judge()` does (not admitted: only with a row), and ask again if A is admitted |

Any head with another root than the recorded one makes the question that is out not clean, and so does a fold that writes a new coverage.
A recovery probe that is answered "no head" marks as well.

Setting `advertised` closes gap 3 for the signer check and the contact part of presence with no edit there. For them it is stronger
evidence than the numbers: A itself named the recorded root as its latest. **It does not mend the lane check and the station part of
presence.** They also compare a cached statement (epr-cli/src/peer/lane.rs:294-296, C/presence/read.rs:148-150), and the cache refuses a
lower number (`cache_statement`). After A counts again from 1, both keep refusing until the old number is passed. That is safe and stays
open: a settled device should be able to replace its statement.

### Read (only the stop reader changes)
- `unsettled` is None: unknown for this device, with the cure "restart `epr peer serve` with this epr". It takes a minute.
- A is admitted and marked: unknown, with today's cause NOT_FOLDED in new words (section 5).
- **An unhalt from a device that the roster does not admit does not count.** This closes gap 1 at its root. It is what the module says
  already (C/carry/halt.rs:11-13); today it becomes true only when the daemon has forgotten the device. A stop that only such a device
  had lifted stands again until it is lifted here. Its own stops still count.
- One clock: read the table a third time, then take the time once, and use it for the silence and for the decision (gap 4).

### Crash points
| Stopped after | On disk | After the restart |
|---|---|---|
| the mark was saved, before the first row | mark | unknown; the next head starts the fold again |
| some or all rows, before the save of the fold | mark, old coverage | the same. Rows after the old coverage lift nothing (C/carry/halt.rs:215) |
| the save of the fold | head, coverage, mark | unknown; the next head is recorded without a fetch, then the question is asked |
| the answer, before its save | mark | the same |

### First start, and two versions of epr
- When the daemon starts and finds None, it marks **every** device it knows, in the first save. The numbers of an older table can agree
  and hide a doubt (gap 2). Each device's next head brings the question, and its answer ends the mark. The price: a device that is away
  at that start reads unknown until it is back, or until a person acts.
- A device that the loaded roster does not admit is forgotten and marked at every start, as by a reload. The stamp of
  the roster is taken before it is read, and the first tick reads the policy again, so a file replaced during the start is not missed.
- Old daemon after a new one: it drops the field when it saves, so the new reader says unknown. Safe, and it names the cure.
- Old CLI beside a new daemon: it ignores the field and reads the numbers, as today.
- Old sender: `Head` exists since 5e17e03e8 (2026-11-26); an epr before it never settles. An epr between that and this landing can answer
  with a head from before its start, and can hold a stop back by its policy. **So the floor for every admitted device is the epr of this
  landing.** Check it on each device before the switch is asked for.
- **Form of heads.json.** The field is left out when it is None, and the sample keeps None, as for `highest_at`
  (P/head_table.rs:410-411, epr-cli/src/state_forms/tests.rs:593). So the sample is not edited. This is allowed because an unknown field
  does not make an older epr fail (state_forms.rs:17-18): it only drops the field, which is the case above. A test must show that.

### With the size design
- `complete` keeps its meaning. When a reader learns `channel/parts`, a fold is complete only when all parts are covered. Nothing here changes.
- Dropping old berth records is safe: nothing compares held records with the listing.
- **One condition for its step 3: the writer keeps every stop and unhalt in `channel/events`, whatever its age.** The kinds are named in
  one place (`LANDING_STOP_KINDS`). A copy in a part does no harm. Then a reader without parts (a fall back, a new device) cannot miss
  a stop through the split. "All readers first" is only an order of releases, not a guard. Write this into the size design.

## 4. Cases
| Case | Today | After |
|---|---|---|
| Delayed older head | can end the doubt: false clear | the mark stays; A names another root |
| Sender lost its table | false clear possible | unknown until its next higher head is folded and confirmed, about 30 to 60 s |
| Sender lost its table and its clock is behind | clear until its number or clock passes | marked at its first head |
| Receiver lost its table | unknown, then a late head can settle it | the same as a new device; see the limit in section 7 |
| Device leaves and returns | false clear, or weeks of unknown | its unhalts do not count while it is off; one confirmed fold settles it |
| Fold cut short | unknown | unknown, also after a restart |
| Quiet device, restart of B | recorded with no listing | the same, and one question if it was marked |
| Link too slow for a whole listing | a new root by a diff | the same: the question itself needs no listing |
| Direct connection fails, heads come through a third device | recorded; a lease sees the acknowledgement | the same |
| Busy sender | unknown while its number runs ahead | the same, plus one round trip that must be quiet |

## 5. The way out for a person
`epr flow halts` names the device and the cause. For the mark the text should say:
1. Turn that device on and let both hear each other. This ends it, usually within a minute.
2. If it is on and this stays, put right which of these is so: its epr is too old to answer, its roster does not admit this device, it
   cannot project its log (`epr peer status` there says NOT PROJECTING), or this device cannot open a connection to it.
3. If it is lost or will be away for long: take it off the roster. Its own stops here still count.
4. If it stays admitted and cannot come back soon: ask its user whether it pulled a stop. If yes, or if nobody knows, run
   `epr flow halt` here. If it did not, run `epr flow accept-doubt <device> --why <one line>` here, while `epr peer serve` runs. This
   accepts only what was heard so far: the next new root, and the next whole fold, mark it again.

`accept-doubt` shows what is in doubt, with the reason for each quarantined record. When the device announced a root that this one does
not have, it says that too. Then it asks for a typed code at a terminal, as `unhalt` does. The code comes from a digest of what is shown,
so it is another one for each doubt and for each new reason. It does not prove that a person answered.

Then the command writes down in this device's own log who asked for what (`doubt-accept-asked`), and leaves one request for the daemon.
Only the daemon writes heads.json. It takes away the mark and the refused and quarantined records that were shown, and nothing else. It
changes nothing when:
- its own log does not hold that record, uncrossed, for just this doubt and not older than 60 s, or says that it was carried out before;
- the recorded root, the root that is missing here, the mark or those records are no longer as they were shown;
- that device gave any new reason for doubt since, or its records are being folded;
- the daemon was started after the doubt was shown.

No clock says what is new. The daemon counts the reasons each device gives (`channel.doubts`) in one run (`channel.run`), and the request
names both numbers. An older epr drops both when it saves the table. Then nothing can be accepted until a newer daemon has started, and no
mark goes away.

When the daemon does it, it first records that (`doubt-accepted`), with the CID of the record that asked. So a record that asked and that
no other names was not carried out. The reverse can fail: when the table cannot be saved, `doubt-accepted` is on record and the doubt still
stands. If no daemon takes the request within 20 s, the command takes it back. Neither record names a measure,
so they cross under no policy.

`epr flow halts` lists each acceptance under `accepted` until the device gives a new reason for doubt, is folded whole, or says itself that
its recorded root is its latest. A `clear` with such a line rests on a person's word.

After a record was accepted, the next head of that device is listed whole, also when it names the same root and after a restart. So a
record that is still offered and still refused is back at once, and that whole fold also marks the device again. The table keeps this in
its own list, `channel.to_list_whole`. A device leaves it only when such a fold has ended well: not when it confirms its root, not when it
gives a new reason for doubt, and not when a fold fails. While it is on the list, an answer that confirms its root does not end the
acceptance.

Parts of a device's event list may not have been read here, because an older epr took it in (`channel.parts_unread`). Then the text says
so, the record that asks says `env:parts_unread=true`, and the code depends on it. Accepting leaves the device on that list, because a
person's word reads nothing. So its next head is listed whole, also when its root did not move, and only that whole fold takes it off. The
list alone is no doubt: once the mark is accepted, `epr flow halts` does not count it again.

Accepting a refused record also takes it off the list that this device sends to its sibling. So a stop that was refused here and then
accepted reads `folded` on the device that pulled it. That was so with the edit by hand too, and it is why the person must ask there first.

Step 4 does not help where records of the device are held and no whole fold is recorded (NEVER_WHOLE): there only 1 or 3 end it.

## 6. Edits
| # | File | Edit | Lines |
|---|---|---|---|
| 1 | C/carry/update.rs, halt.rs | one clock; `reading()` is given the time | 12 |
| 2 | P/head_table.rs | the field, the marking at the first start, the module text | 25 |
| 3 | P/announce.rs | mark in `judge()` and `folded()`; `doubt(device)`, `settle(device)`; text of `judge` | 30 |
| 4 | P/daemon.rs | `probe()` can run on a task; ask in `heard()` and `fold_done()`; one more arm in the loop for the answer; drop `asking` for a device no longer admitted; `served_head` starts empty; numbers, the owed question and the wait | 120 |
| 5 | C/carry/halt.rs, epr-cli/src/peer.rs:1870 | `unreadable()` reads the mark; None is unknown; `standing()` is given the admitted devices; texts | 35 |
| 6 | C/carry/update.rs | `heads_moved` compares `unsettled`; remove lines 51-53; in 55-56 only the older-head half goes | 5 |

About 225 lines of code and 280 of tests. P/fold.rs, P/tier.rs, P/lease_view.rs and the three other readers are not touched.
Edit 1 can land alone. Edits 2 to 6 are one landing.

Tests, smallest first (each must fail when its line is taken out):
1. head.rs: gap 2 as listed: still marked after the late 8. A periodic head on the recorded root marks nothing and keeps a mark.
2. head.rs: a whole fold marks, also of the recorded root. `settle` puts `advertised` to the recorded number, also from 100,000.
3. head_table.rs: save and load; None is not written; the first start marks every known device; a device removed by hand stays gone.
4. state_forms: the installed form still reads a table with the field; the sample is unchanged.
5. halt/tests.rs: gap 1 step 4: A off the roster and still in the table: U does not count, H1 stands. A admitted and settled: it counts.
6. halt/tests.rs: marked is unknown; None is unknown; a stop lifted long ago does not show as standing while A is marked.
7. daemon.rs: a new root: folded, asked once, settled. An unmarked device with an unchanged root: no question.
8. daemon.rs: a head with another root between question and answer: still marked, settled at a later head.
9. daemon.rs: an answer with another root, with no head, with another signer, or none at all: as in the table of section 3.
10. daemon.rs: an ignored head with another root (number and time lower) marks at once; with a lost answer the mark stays.
11. daemon.rs: while A is marked, `seq`, `folded` and `folded_at` still move with each periodic head. This is what leases need.
12. daemon.rs: after a restart, a marked device with an unchanged root settles with no listing. An old tier (`OlderTier`,
    tests/daemon.rs:143) answers nothing at all; this needs a tier that folds and refuses only `Head`: it folds and never settles.
13. lease_view.rs: all present tests, unchanged.
14. daemon.rs: with an older table on disk, `Head` answers "no head" until the first announcement of this run.
15. daemon.rs: an answer to an earlier question, after the device left and returned, settles nothing.
16. daemon.rs: a fold that ends while a question that is not clean is out is followed by a question without a new head.
18. daemon.rs: a head that arrives while the roster cannot be read, then a roster that reads: that device is marked and asked,
    and a device that was silent meanwhile is not marked.
19. daemon.rs: after a failed projection `Head` answers "no head"; after the next one that succeeds and is announced it answers again.
20. daemon.rs: at the first start every recorded device is marked; one that answers is settled, one that is away stays marked.
21. head.rs, daemon.rs: a settled device leaves the roster, or the roster file is missing for a moment; it announces a new root meanwhile
    and is admitted again: it is marked, and its next confirmed fold ends that.
22. daemon.rs: a late answer with another root, to a question from before the roster failed for a moment, keeps the mark.
23. daemon.rs: a device that left the roster while the daemon was down is forgotten and marked at the start.
24. daemon.rs: a recovery probe answered "no head" marks.
25. daemon.rs: a marked device that answers and sends no head is settled, also when its first answer is "no head".
26. daemon.rs: a late answer with another root marks a device that a later question had settled.
27. daemon.rs: a fold of the recorded root: an answer during it, or from before its end, settles nothing.
28. daemon.rs: a policy replaced between its reading and the start is in force after the start.
17. update.rs: `heads_moved` is true when only `unsettled` changed; the clock is read after the third read of the table.

In test 8 the recorded root must stay the same between question and answer, or it passes for another reason. Test 9 starts marked.

**A sender that knows it lost records does not confirm (second landing, before the switch).** If A is served from another clone, or its log
was replaced, its latest root truly lacks the old stop, and B would say clear. A can see this: `own_log` does not match the log. The
projection reads all events at the start and at each change, and compares there (`ChannelTree::holds`). While they differ, A answers
"no head" and B stays marked. When a person has followed OWN_LOG_LOST (it removes `own_log`), the check passes again. The daemon's cached
`own_lost` is not used: it is only renewed when an index is rebuilt, so A could stay silent after the repair.
It lasts only while one of the last 1,024 announced roots names the old log, about 21 hours.

## 7. What stays open
- **A program of the same user can accept a doubt.** It can write the log and the request, as it can write an `unhalt`. It cannot do it
  without a record in the log: the daemon looks for one and adds its own.
- **An older epr that saves the table in between** drops `another_root`, `accepted` and `to_list_whole`. Then the text says only that
  records may be missing, and `halts` does not list the acceptance. It drops `parts_unread` too. So the next newer daemon marks every
  recorded device and lists it whole, and an accepted record that the device still offers is back then. While the older daemon runs it is
  not.
- **A late old head that arrives just before its device goes off** leaves that device unknown until it is back, or until a person uses
  section 5. The numbers so far say this is rare: 2 ignored heads on the ThinkPad with its siblings at about 185,000 and 182,000.
- **A receiver whose own table was put back or lost.** An older heads.json restored on B has no mark and still agrees with the log. If A
  does not come back, B says clear. The same when the table is gone and no record of A is held. Marking every device at each start would
  close it, and would block on every device that is away, which was decided against.
- **A stop its own device lost**, when A also lost its head table, was restored from a backup, or announced 1,024 more roots.
- A stop on a device not heard since. It is named in `notHeard` and blocks nothing, as decided before.
- **A device that cannot project its log**, for example with an event list over the size limit, goes on announcing its old root and answers
  "no head". If it is marked here, it stays marked: B says unknown until the projection succeeds. If it was settled before, B hears only the
  root it has recorded, asks nothing, and says **clear**: it cannot know more than that root holds. A stop pulled there in that time is
  not sent, and `epr flow halt` there says so (exit 3).
- **A device heard only while the roster cannot be read, with no recorded head and no mark**, leaves no trace. If it goes off before the
  roster reads again, B says clear, with the device in `notHeard`. A mark for every stranger would let the list grow without a bound.
- In one double fault a device looks silent. When its gossip is mute, a recovery probe used to get its saved head, and that kept its
  record fresh. If it also cannot project its log, it now answers "no head". A lease or a lane then confirms less, never more.
- A receiver's log replaced by one with equal counts: without end. It needs an edit by hand. A sender's log changed in the middle is noticed
  by the digest over all events that each `own_log` entry carries. Entries from before that field vouch only for their last event, so
  after the release this gap closes for later losses when the last of them has left `own_log`, about 21 hours at the usual pace.
  A record lost before the release is never found this way: the first digest is made over the log as it then is.
- **Accepted limits of that check** (second reading, 2026-12-25):
  - An older daemon drops every digest when it saves. Accepted, because the switch needs one release on all devices anyway: that release
    must not be older than the commit that adds the digest.
  - A log replaced while the daemon runs, by one with the same length and the same time, and with no failed projection in between, is not
    seen until a restart. Accepted, because it needs an edit by hand that also sets the time back. No program here does that.

  Closed since: a digest written as `null` now reads as a lost log, and a test takes one lost middle record through the daemon and
  `halts` together.
- A fall back to an old daemon and forward again marks every device the table still knows, as a first start does. A device that only the
  mark named (it said "no head" and has no row, number or record here) is lost with the field, and reads clear while it is away. So no
  older daemon runs on any device after the switch.
- The first save of a mark fails, for example on a full disk. The daemon stops, and the old table stays readable, also after its
  heads are older than the freshness limit: then `halts` lists the device as not heard and can still say clear, and only the check on the
  signer refuses. That is no worse than a daemon that was off and heard nothing.
- A read of the roster or the policy that fails is not tried again while the length and the time of the file stay the same, for example
  after access was taken away and given back. Older than this change, and it refuses more, never less.
- A very busy sender can stay marked: with a new root every 1.25 s and a fold of 2 s it never settles. The answer is unknown, never a
  wrong clear.
- A marked device without a row is not asked: there is no recorded root to ask about. It is unknown until one of its heads arrives and is
  folded. If its heads never arrive although it is on line, that lasts without end (backlog row 314).
- Between the record of a stop and its announcement the stopping device still answers with its older root.
- Not measured: how long a busy device stays marked (it needs one round trip with no new root and no waiting fold), and what one more connection per changed root costs. Measure both in the two-machine trial,
  under real load, with a number that counts as failure, written down before the trial.

## 8. Other ways, and why not
1. **Root and count on disk, and the question inside the fold** (the first version of this design). It needs two ways to settle, a change in
   P/fold.rs, a whole listing after a restart, and it delays the acknowledgements that leases need.
2. **No new field: keep `advertised` one above `seq` until A confirms.** Smaller on disk, but a reader could not see that an old daemon
   wrote the table, the sums have traps when heads wait behind a fold, and lanes would wait for the answer too.
3. **Add `at` to the number.** After a clock was far ahead and set back it stays unknown until the clock passes: gap 3 again.
4. **Keep and fold each root in doubt.** A keeps 16 roots (P/channel.rs:118), a median of 9 minutes. After that a root cannot be fetched.
5. **Coverage only if every held record is in the listing** (the review's rule). A narrower policy or dropped berth records would block for
   good. It also weakens leases: with no coverage the lease reader counts every row (P/lease_view.rs:358, 387-396).

## Open choices for the steward
None. The command for step 4 of section 5 is built: `epr flow accept-doubt`. It replaces the edit of heads.json by hand.

## Findings and what became of them
| # | Finding | Outcome |
|---|---|---|
| 1 | A heard head can be ignored by number and clock | True. After the peers' reading: such a head marks |
| 2 | A sender that serves from another clone | True, and so today. Second landing, with a check that does not use the cached flag |
| 3 | A missing field means "use the numbers" | True. Accepted: unknown for the stop. The other readers keep the numbers |
| 4 | The split list can hide a stop from a reader without parts | True. Accepted as a condition of step 3 of the size design |
| 5 | After a restart the question is a whole listing | True. Gone: the question is outside the fold |
| 6 | Acknowledgements wait while a mark stands | True. Gone: an unchanged root is recorded as today; test 11 |
| 7 | The landing breaks the rule for shared forms | True. Decided: left out when None, the sample stays, one release |
| 8 | First start marks too many | Not taken in the end: every known device is marked, see the review of the code. The second part needs no early "forget": off the roster, an unhalt never counts |
| 9 | Settling by root trusts a clean start | True. Gone: always ask, and every new coverage marks again |
| 10 | The question is asked at the wrong end | True. Accepted: after the fold |
| 11 | Smaller claims | Accepted: failed projection in section 2, lines 55-56 stay in part, date of `Head`, the answer goes to `heard()` |
| S | Ask outside the fold | Taken, with four additions: marks after each new coverage, "no head" marks, `advertised` is set at the settling (without it gap 3 stays for the signer, lanes and presence), and only the stop reader changes |

**Read by the ThinkPad session and by GPT-6.3 Astra (2026-12-24, on cd58ffc8b).** The core holds. They found three wrong "clear" answers
in the first text, and all are taken: a head served from before the start, an ignored head that only asked, and an answer without its
question's number. Also taken: the owed question, the version floor, the two limits in section 7 and tests 14 to 17.

**Read by the Shem session and a Codex reader (2026-12-24, on cd58ffc8b).** Taken: the mark for a head heard while the roster is unreadable (in the narrower form ThinkPad proposed), "no head" while the
projection fails, the root in the question, one question to everybody at the first start, and tests 18 to 20. Their point that an answer to a
question that is not clean must leave the device marked is met by marking every head with another root. If a busy sender fails the trial, one way is
an answer that carries the stops that stand on A. That changes the wire and is not proposed now.

**The code read by the ThinkPad session, GPT-6.3 Astra and a separate reader (2026-12-24, on e63fde56b).** Taken: a late answer that does not
confirm marks, a probe answered "no head" marks, every known device is marked at the first start, the start forgets as a reload does and
takes its stamps first, a failed save after forgetting stops the daemon, and a new coverage makes the question that is out not clean.

**The repairs read again by the same three (2026-12-24, on 396179eba), and by ThinkPad and Astra (on a70891aec).** Taken: the question on
every tick, the policy read again on the first tick, the corrected limits in section 7 and tests 25 to 28. Result: ready to land. The
points left open are in backlog rows 312, 314 and 315.
