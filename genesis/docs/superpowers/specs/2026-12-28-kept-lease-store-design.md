---
title: "The lease view keeps its store and reads only what was added"
id: kept-lease-store-design
status: Draft
class: process-meta
date: 2026-12-28
steward: human:matthew
context-tier: disclosed
topic:
  - berth
  - lease-view
  - flow-log
serves: [devices-share-one-berth]
graduation-trigger: >-
  A lane claim succeeds on Shem at a load of 30, and the call stays within the time in section 8 on a
  log of 150 MB.
cites: []
---

# The lease view keeps its store and reads only what was added

Answers backlog row 358 (`steward-device-arrival-open-items`). Section 7 says how it was built. Shem writes the
Rust; Ethosengine builds and reviews it. GPT-6.3 Astra reviewed the first draft on 2026-12-28 ("sound with
corrections"), and Ethosengine the second ("conditional yes"); the corrections of both are worked in.

## 1. The problem

`epr peer leases` decides whether a device may hold the landing lane. On every call it reads the whole
flow log, hashes it, decodes every record, and builds the lease store from the records. When lines were
added since the last read, which berth does all the time, it also hashes the whole log a second time to
store a new checkpoint. On Shem that is 3.3 to 5.3 s of processor time for 74 MB, and berth stops
waiting after 10 s. Landings were refused for that reason alone.

Most of that work is for records the lease view does not use. Counted on ThinkPad's log on 2026-12-28:

| | Records | Size |
|---|---|---|
| Whole log | 51 078 | 64.5 MB |
| Berth records | 31 216 | 44.9 MB |
| Records that can change a lease (`moor`, `claim`, `renew`, `release`, `override`, `unmoor`) | 14 088 | 16.5 MB |
| The fields a `LeaseEvent` takes from those, as text | 14 088 | about 3.4 MB |

## 2. The rule that must hold

**The store read from the kept file plus the added lines equals the store built from the whole log, or
the kept file is not used.** `LeaseStore` already derives `PartialEq`, so a test can state exactly this.
A wrong answer here could let two devices hold the lane at once, so every doubt ends in the full build
that runs today, never in a guess.

The rule rests on three conditions. The first is already true of today's reader:

- **The log is only appended to while someone reads it.** `sidecar.rs` relies on this. A log cut and
  written again *in place* during a read can give a mixture of two logs, today as well. Maintenance that
  rewrites a log replaces the file, or stops the readers first. A cut or an edit *between* two calls is
  covered: the digest finds it.
- **Only this account writes the kept file.** Section 6 says how that is checked.
- **The program that wrote it built it correctly.** A kept file with a wrong store and a right digest over its
  fields passes every check of an ordinary call. Nothing in that call can find it. The tests of section 9 are
  what stands behind this condition, and `--rebuild` (section 6) is how a person checks it.

## 3. What is kept

One file for each log and each `epr` executable, in the same cache root as the present checkpoint:
`<cache>/elohim/lease-store/<hash of the log's canonical path>/<hash of the reader identity>`.

| Field | Why |
|---|---|
| Format number | A changed layout is a miss. |
| Reader identity, in full | The running executable and the log's canonical path, see below. Compared field by field; the file name is only a way to find it. |
| `prefix_len`, `prefix_digest` | The part of the log this store was built from. |
| `own`, `folded` | The lease events, as `LeaseEvent` holds them. |
| Event CIDs, chain digests, event offsets | `EventChain` and `event_offsets`. |
| `record_offsets`, `via_offsets` | Needed by `coverage_offset`. |
| Digest of all of the above | Finds a torn or damaged file. |

**The reader identity is stronger than today's.** `ReaderIdentity` looks the executable up by its path and
compares path, length and modification time. A different `epr` put at the same path with the same length
and time would pass, and its version field does not help: it is the version of `epr-rea`, which rarely
moves. Open `/proc/self/exe` instead, which is the running program even after its path was replaced, and
take device, inode, length, modification time and change time from that open file. A program cannot set the
change time. Where that is not available, do not use a kept file.

There is no separate counter for the position of the next event. It is the number of events held, plus one.
On reading, the lists of event CIDs, chain digests and event offsets must have the same length.

Every field of `LeaseStore` is kept. A field added later must be added here too: build the kept form by
destructuring `LeaseStore` without `..`, so that the compiler refuses a forgotten field.

DAG-CBOR (`serde_ipld_dagcbor`, already a dependency of `eprfs-peer`) with CIDs and digests as bytes.
Expected size on ThinkPad's log: 7 to 10 MB. JSON would work and is slower to read.

## 4. One call

1. Open the log once. Take its length under the shared lock, as `flow_contents` does. All later reads use
   this open file and stop at this length.
2. Read the kept file. Missing, unreadable, damaged, another format or another reader: go to step 6.
3. If `prefix_len` is greater than the captured length: step 6. Otherwise read exactly `prefix_len` bytes
   in blocks through the digest. A different digest: step 6.
4. Read the bytes after the prefix into memory and decode them **with** the CID check, the check for a
   newer writer and the check for an unterminated line, exactly as the present tail is decoded. An error
   here is the call's error, with the text a full build would give: a UTF-8 error names its position in the
   whole log, and a short read says that the log shrank.
5. Push the new records onto the kept store through the same function the full build uses, with offsets
   from `prefix_len`. Set `log_end` to the captured length. Go to step 7.
6. Full build: decode the whole captured prefix with every CID checked, and build as today.
7. Write a new kept file if step 6 ran, or if the added part was larger than the limit in section 5.
   A failed write is reported once and never fails the call.

What follows from this:

- The prefix is hashed at every call and never decoded, so its text need not be held in memory.
- The digest for a new kept file is the prefix's digest continued over the very bytes that were decoded.
  It never comes from reading the log again.
- `prefix_len` must be 0 or follow a newline. Check it when the file is written and when it is read.

**The digest is BLAKE3, not SHA-256.** It runs over the whole prefix at every call. Shem's processor has no
SHA instructions, so SHA-256 costs it 0.4 to 0.7 s of processor time for each pass over 74.5 MB. BLAKE3 took
0.073 to 0.076 s there: five passes in one thread, 0.108 to 0.145 s elapsed at a load of 25, measured by Shem on
2026-12-28 with the C code of version 1.8.5, the version in the eprfs lock file. `eprfs-peer` already depends
on the Rust crate, which was not timed. The kept file names its digest by its format number, so nothing compares one kind with
the other.

## 5. When the kept file is written again

Only when the added part exceeds **2 MB**. ThinkPad's log took in 0.9 to 5.0 MB of berth records on each
of the last seven days counted, so that is about once or twice a day here. The limit decides when to write. It
does not bound the work of step 4: after a long pause, or one very large append, the added part can be
bigger, and that one call takes longer.

The writer does **not** take the log's lock. The present checkpoint takes the exclusive lock and syncs to
disk while holding it, which makes an appender wait. Kept files have a lock of their own, one for each
reader identity, that no appender ever takes:

- a call that extended a kept file **tries** the lock and skips the write when it is taken. Holding it, it
  writes only if the kept file is still the one it read (same digest over the fields);
- a full build waits for the lock for at most one second, and writes only if it got it. `--rebuild` says so if it did not.

Without this, a call that had read a wrong kept file could finish after a rebuild and put the wrong store
back.

Further:

- the file is written under a name of its own (process id and a random part) in the same directory and
  then renamed over the old one, so a reader sees an old file or a new one, never a mixture;
- the digest over the fields finds a file cut short by a crash, so no sync is needed.

Keep at most four kept files for a log and delete the oldest, as the present checkpoint keeps four readers.
Deleting one takes the lock of **that** file's reader identity, by trying; when it is taken, skip the file this
time. Lock files are never deleted: two processes could otherwise hold "the" lock on two different files.
They are empty, one for each `epr` that ever ran here. Also remove leftover temporary files older than an hour.

**The first call of a new `epr` is a full build**, as slow as today, and must not be a lane claim. The daemon
calls `lease_events` when it starts. If it runs the same executable, that call writes the kept file.
Confirm this when building; otherwise the step that starts a new daemon should make one call.

## 6. What is trusted, and what is not

The present checkpoint already lets a digest stand in for checking each CID in the prefix again. That is
kept: the kept file is only ever written after every line in its prefix was checked, by the same
executable that reads it.

**Check that nobody else could have written it.** Create the directory with mode 0700 and the files with
0600. That is not enough by itself, because `XDG_CACHE_HOME` can name a directory that already exists. So on
the *opened* kept file, before using it: a regular file, owned by this account, not writable by group or
others, and not reached through a symbolic link. The same for the directory before writing. If not, the
kept file is not used, and one line says so.

One thing is new. Today a person who wants to falsify the prefix must change the log as well as the
checkpoint. With this design, changing the kept file alone, and its digest, changes what this device
believes about leases, while the log still tells the truth. Both files belong to the same account, and
that account can also append to the log or replace `epr` itself, so this gives no new power to anyone.
It does remove one trace. That remaining risk is accepted, not solved. The remaining check is a full build, so there must
be a way to ask for one, `epr peer leases --rebuild`:

1. Take the log's length once. Both sides below stop there, so a line appended meanwhile changes neither.
2. Build the first store as an ordinary call does: the kept file plus the added lines, with every check.
3. Build the second from the whole log up to the same length, checking the CID of **every** line. It uses neither
   the kept file nor the older checkpoint of `store.rs`, which is itself a thing to be checked.
4. Report one of: `agree`; `differ`; `no kept file`; `kept file not usable: <why>`. The last two are not a
   difference and must not read like one.
5. Answer from the second store and write the kept file anew.

`differ` is a defect in this design or a kept file somebody changed. It should be loud, and exit with an
error code of its own.

## 7. Where the change goes

- `elohim/epr-rea/src/store.rs`: a way to capture the log once (open file and length), digest a prefix of
  it, and decode the lines after an offset with every check. It refuses an offset that does not follow a
  newline. `decode_flow_record_segment` already does the decoding.
- `elohim/eprfs/eprfs-peer/src/lease_view.rs`: the kept form, reading, extending and writing.
  `lease_events(store)` keeps its signature, so its callers (`peer leases`, the lane claim, the presence
  view and the daemon's check of its siblings) all gain without a change. An inner function takes the
  cache directory as an argument; tests always use that one, so none writes to a real home directory.
- `flow/carry/halt.rs` builds a `LeaseStore` from records it needs for other reasons. Leave it.

**A smaller step that can go first.** In `store.rs`, write the present checkpoint again only when the
added part exceeds the same 2 MB. That removes the second hash, the lock and the sync from almost every
call after an append, and helps every other reader of the log. It changes no format and no answer. The test
`verified_prefix_cache_extends_after_append` expects a new checkpoint after one small record and has to
change with it.

`eprfs-peer` is code that carries verdicts between devices, so while this change is in a push, a
sibling's green is not taken for its gates, and it cannot serve as a proof for the fence rule.

**As built on 2026-12-29**, four things differ from the text above:

- Nothing in `epr-rea` changed. Alpha's storage is built from that crate, so a change there restarts the
  fleet. The captured log is read in `eprfs-peer/src/lease_view/captured.rs`, with the decoder that
  `epr-rea` already offers. The smaller step in `store.rs` waits for the next update alpha itself needs.
- The directory of a log that no longer exists stays. A missing path does not show that nobody reads or
  writes there: an open log outlives its name and a path can come back, so removing the directory could
  remove a lock somebody holds. Scratch checkouts therefore leave a directory behind; a cleanup is later work.
- Test 33 is not built as written. The full build never reads the older checkpoint, so none is planted; the
  test shows that a line which does not match its CID is refused.
  Test 31, an append while `--rebuild` runs, is not built either: both sides stop at one length taken first,
  so a mistake there could only report a false `differ`.
- `epr peer leases --rebuild` exits 6 on `differ`.

Measured on Shem with a log of 74.7 MB at a load of 31 to 39, with the release build made before the reader
moved out of `epr-rea`: 5.7 to 8.8 s a call before, 0.27 to 0.31 s after, and 2.8 s for the first call of a
new `epr`. The answers were the same and `--rebuild` said `agree`. A log of 150 MB was not measured.

## 8. Done when

Row 358 asks that a log of 150 MB cost the same as one of 75 MB. This design does not meet that to the
letter, because it hashes the whole prefix each time. Skipping the hash would meet it, and would no
longer notice an edited log. Proposed instead:

- on Shem, at a load of 30, a call on a 150 MB log takes under 2 s, and a lane claim succeeds;
- going from 75 MB to 150 MB adds no more than 0.5 s of processor time.

Three things still grow with the log: the hash of the prefix, reading the kept file, and the replay of all
lease records into a view. The last is as today. Report them apart, so that the next limit is known before
it is reached. If the replay becomes the largest, the next step is to drop lease records that can no longer
matter, which is a change of meaning and needs a design of its own.

**Measure before building:** the replay alone on Shem's log, and one pass of the BLAKE3 Rust crate in the profile
`epr` ships with. The C code took 0.073 s of processor time (section 4), so about 0.15 s is expected at 150 MB. If
the crate takes more than 0.1 s for the 74 MB log, look at its build settings first.

## 9. Tests

Each compares with a full build of the same log unless it says otherwise. "Kept" means a kept file was
written before the change described. Every test also asserts **which path ran** (kept, or full build), because
code that always built in full would pass a comparison of results.

**The same answer**

1. No kept file: result equals the full build, and a kept file now exists.
2. Kept, nothing added: equal. A counter shows that no line was decoded.
3. Kept, lines added of every lease kind, own and folded (`via:`), plus records that are not events:
   equal, including every `written` position, every offset and the chain digests.
4. The same log cut at **every** record boundary: keep the first part, add the rest, compare. This is the
   main test; use a log of about 200 mixed records.
5. As 4, but extended in several steps, each written and read back.
6. The lease **view** from both stores is equal, through `lease_view_with_presence` with a landing policy, as
   the command calls it. `steward_lease_view` passes no policy and would miss a lost `lane_revision`. Cases: a
   held lease, a lapsed one, an override, a forced release, a sibling whose fold is incomplete, and claims of
   both devices under the current and under a retired revision. Fixtures: `tests/lease_view.rs`.
7. `counted`, `holds_own` and `fold_coverage` agree on both stores, with a coverage boundary before,
   exactly at and after `prefix_len`.
8. Blank lines and `\r\n` endings, before and after `prefix_len`: equal offsets.

**The log was changed**

9. One byte changed in the prefix, same length: not used.
10. Log shorter than `prefix_len`: not used.
11. Log cut and grown again past `prefix_len` with other records: not used.
12. Log replaced by a valid log of the same length and other content: not used. Replaced by a copy with the
    same content: used.
13. Log cut to exactly `prefix_len`: used, and equal.
14. In 9 to 12, a claim that existed only in the old log is absent from the answer. A line damaged in the
    prefix gives the same integrity error as today.
15. Added part: a wrong CID, a field from a newer writer, an unterminated last line. Each gives today's
    error, and the kept file stays as it was. The same for invalid UTF-8, with its position in the whole
    log, and for a log that shrinks after its length was taken, with today's message.

**The kept file is bad**

16. Empty, cut at several lengths, one byte changed in each field, random bytes: not used, no panic, and
    replaced by a good one.
17. A correct file under the right name with another reader identity, another log path or another format
    number: not used.
18. A huge length or count inside the file does not reserve memory for it.
19. The executable is replaced: not used once, then a new file. Also when the new one has the same path,
    length and modification time, and when it is replaced while the identity is being read.
20. A kept file that is a symbolic link, that group or others can write, or that lies in a directory others
    can write: not used, one line of warning. (Another owner needs a second account; test that check as a
    function on the metadata.)
21. The three lists of events have different lengths, with a correct digest: not used.

**Several at once**

22. Eight readers on one log while another process appends: each answer equals a full build of the prefix
    that reader captured.
23. Two writers with different prefixes, in both orders: the next call is right.
24. A call reads a wrong kept file and extends it past the limit; `--rebuild` then writes the right one; the
    first call then tries to write: the right one stays.
25. A writer stopped between writing and renaming: the old file is still used, and the leftover is removed
    later.
26. An appender is never made to wait: hold the kept file's lock and append meanwhile.

**The surroundings**

27. No cache directory, a read-only one, a full disk: the right answer, one line of warning, exit 0.
28. An added part just under and just over 2 MB: no write, one write.
29. A fifth reader identity removes the oldest file and no other log's file.
30. `--rebuild` on a good kept file says `agree`. On one altered with a matching digest it says `differ`,
    answers from the log and replaces the file. An ordinary call on that altered file does give the wrong
    answer: that is the third condition of section 2, and this test writes it down.
31. `--rebuild` with a good kept file, a small added claim that is not yet kept, and an append while it runs:
    `agree`, at the length taken first.
32. `--rebuild` with no kept file, and with a damaged one: each says so, and neither says `differ`.
33. `--rebuild` with an older checkpoint of `store.rs` that vouches for a line with a wrong CID: the integrity
    error of a read without a checkpoint.
34. The oldest kept file is due for deletion while its lock is held: it stays, the call succeeds, and a later call
    deletes it. No lock file is ever deleted.

**Speed, on Shem, not in the gate**

35. `epr peer leases` on logs of 75 and 150 MB, idle and at a load of 30: five runs each, processor time
    and elapsed time, before and after, with hash, kept file and replay apart. Also one call with an added
    part of 10 MB.

Tests 4, 6, 9 to 12, 19, 22, 24, 31 and 33 carry the safety of the lane. See each fail once: with the prefix digest not
compared (9, 11, 12), the length not compared (10), positions started at 1 again for the added part (4),
`lane_revision` not kept (6), the identity taken from the path (19), and the kept file's lock and comparison
removed (24).
