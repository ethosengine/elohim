---
id: "backlog-live-sessions-see-and-pick-in-progress-changes"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Live sessions can see each other's unfinished file changes and pick from them, with attribution kept, before anything is pushed"
slug: "live-sessions-see-and-pick-in-progress-changes"
written: "2026-12-22"
author: "claude-opus-5-6 (recording the operator's direction; a seed for a design pass, not a design)"
status: "open"
priority: "high"
cluster: "native-peer-dev-channel-and-collective-memory-seed"
relatedNodeIds:
  - "shared-working-versions-social-coding-design"
  - "backlog-agent-presence-listens-to-the-space-by-default"
  - "backlog-brit-act-level-attribution-identity-chain"
cites:
  - genesis/docs/superpowers/specs/2026-10-13-shared-working-versions-social-coding-design.md
  - genesis/docs/superpowers/specs/2026-10-04-working-version-sdk-standard-design.md
  - genesis/docs/superpowers/specs/2026-10-14-live-session-plane-design.md
  - genesis/docs/superpowers/specs/2026-10-27-steward-space-landing-plane-design.md
  - genesis/docs/superpowers/plans/2026-11-02-brit-native-source-loop.md
  - genesis/data/timeline/backlog/native-dev-d3-fork-preserving-space-head-and-ff-only-mirror.md
  - genesis/research/backstitch-realtime-scm-cross-pollination-2026-08-15.md
  - genesis/a2o/features/devflow/shared-working-versions.feature
tags: [seed, design-session-input, working-version, live-sessions, brit, attribution, cherry-pick, eprfs, crdt, steward-space, collision]
---

# Live sessions see and pick each other's unfinished changes

## The story, in first draft

> Two sessions are working on one project from two of my devices. One fixes a line. The other is about
> to fix the same line, and sees it: who is changing it, how fresh it is, and whether they mean it yet.
> It takes that fix as it stands, credit included, and moves on to something else. Nobody's build
> notices, nobody writes the fix twice, and nobody finds out at the push.

On the night of 2026-12-21 it went the other way; see "What happened". This is a draft, not yet a
scenario. Its home is `genesis/a2o/features/devflow/shared-working-versions.feature`, which has
related `@wip` stories but none for seeing an overlap or picking one change with its credit.

## What the operator asked for

2026-12-22, in their words:

> "live-sessions.. our files like Google docs should have a way we could see live changes on files..
> that don't impact the compiler, and don't cause conflicts as traditionally experienced but that we
> should be able to "see" and cherry pick live, even better is if the actual cherry-picked changes
> keep their meta trailers like the blame lines... but attribution meta from Brit I'm not sure if this
> is some kind of file tree shadow, or crdt sync.. over p2p, it needs design and boundaries..."

They added, the same day:

> "it shows live.. so we have basic identity and attribution from the peer mesh and sync bytes, but
> when they use Brit it shows those lines become comsequential.. like you know you're going to need to
> sort of "rebase" before agreement.. so the ladder and covenant state is sort of seen visible live as
> you collaborate on an artifact"

## Each line shows how settled it is

This is a reading of the second quote, for the design pass to confirm. Everyone looking at a file sees
who is changing each line, and also what standing that change has:

| Rung | What puts a line there | What a collaborator learns |
|---|---|---|
| **Live** | Typing or saving. The peer mesh supplies the device and session | Someone is working here. It may vanish, and asks nothing of you |
| **Consequential** | Its author records it with brit, which adds the `Change-Id`, trailers and covenant | They mean to propose this. If your lines overlap, you will have to reconcile before agreeing |
| **Checked** | Gates or a review ran on that exact recorded version | What was tested, and by whom. Editing the line again drops it back to live |
| **Agreed** | The acceptance the covenant asks for, then landing | This is now the shared base. Your unfinished lines sit on top of it |

Two things follow. The need to rebase shows up while both people are still working, instead of at the
push. And attribution has two strengths: the mesh says which device and session sent the bytes, and
brit records a deliberate act. The view must not present the first as the second.

The rung is always read from the records behind it (sync, brit, gates, covenant). It is never a field
someone can set in the shared text. The October design already requires this for permissions and
keeps request, check, review and merge as separate facts; showing them **per line, live** is new.

## The visual interface (later)

The operator, the same day:

> "for the visual interface that comes later.. each of those states becomes like highlights of
> track-changes.. where agreed head becomes the settled editor default view"

- **The agreed head is the page.** An editor opens on the agreed text, plain and unmarked.
- **Everything not yet agreed is a tracked change on top of it.** Live, consequential and checked
  each have their own highlight, with the author one step away. When a change is agreed, its highlight
  goes and it becomes part of the page.
- **The reader chooses how much to see**: the agreed text alone, or with any of the layers above it.
- **Deletions and competing edits** show as such, as in track changes; neither is hidden.

The highlight needs a second cue besides colour, such as a mark or a label, so that people who cannot
tell the colours apart can still read it. This is not part of the first slice. It does set one
requirement on it: every shared change must name the agreed head it was made against, or there is
nothing to draw it on.

### Which head am I looking at? (ideas)

Asked what the page shows when a device holds an older agreed head, the operator offered ideas, not
rulings:

> "I'm kind of thinking that the agree head would be a contextual question.. that stays outside the
> editor.. that sort of warns you that you've left the room/live scope and are now looking at a
> historical artifact... This could be a gradient that sort of picks up on general staleness.. oh like
> a health bar in a video game..  also kept track of in an scm viewer like were familiar with on vs
> code, and maybe a simplified version of this like doc/version history we might see on Google
> docs/sheets/slides."

One way to read this is three surfaces over the same records, outside the text itself:

1. **The frame around the editor** says whether you are in the live room or looking at a historical
   version, and carries the health bar.
2. **A source-control panel**, like the one in VS Code, for people who want heads, sessions,
   overlaps and rungs in full.
3. **A version history**, like the one in Google Docs, for everyone else: named agreed versions, who
   took part, open one, go back to the room.

**The health bar stays, for live sessions.** The operator confirmed it after the fork ideas below: "I
still like the health bar for live-sessions.. we shouldn't lose that". Its home is the live room, where
people share one line and want to know at a glance whether they are keeping up with it.

Suggestions for how it behaves:

- **It measures drift, not age.** A file nobody has changed for a year is at full health. It drops as
  agreed changes to this artifact arrive that you do not have, and drops faster when they touch lines
  you are editing.
- **Unknown is not empty and not full.** With no peer reachable, the bar says it cannot tell. The
  sync-state contract already keeps caught-up, behind and unknown apart.
- **Old on purpose is not unhealthy.** Someone who opens last month's version sees "historical", not
  a drained bar.
- **It says what would restore it**, for example "3 agreed changes to take in, 1 touches your lines".

### A fork is a place, not an illness (ideas)

The operator then widened it:

> "there's more than a health bar analogy..  like if your intentionally exploring diversity,
> suggesting a fork, shouldn't look "unhealthy"..  it might suggest some visualisation of the fork
> your on/room your in. That might be the settled head but have a long common ancestor.. like
> encountering bespoke implementation of divergent networks, or it could be like a button that helps
> rediscover a map from what it is we're looking at.. to subjectively similar territory that could be
> searched from the known network commons..."

This adds to the health bar and does not replace it. The bar works inside a room, where there is one
line to keep up with. Between rooms there is no such line: there can be many, each with its own agreed
head, and none is the top one. So the frame answers two questions: **where am I?** and, in a live
session, **am I keeping up here?**

- **Place.** Which room or fork this is, whose agreement settles it, and where it parted from the
  others. A fork that has long since parted can be fully settled in its own right.
- **Keeping up.** In a live session, the health bar measures drift from that room's own line.
  Distance from another fork is shown as distance, in neutral terms, and never drains it.
- **Leaving on purpose.** Starting a fork is an ordinary act with its own look. It is not a warning.
  The new room has its own health bar, and it starts full.
- **The map.** One button goes from the artifact in view to its surroundings, of two kinds that must
  not be blended:

| | Related by descent | Similar territory |
|---|---|---|
| Says | These share an ancestor, and parted here | These seem to be about the same thing |
| Rests on | Recorded history, which can be checked | A judgment, by some chosen measure |
| Finds | Forks and other networks' own versions | Independent work with no shared history |
| Must show | The common ancestor and what each side changed | Which measure was used, and that it is a suggestion |

Picking works across the map too: taking one good idea from a distant fork, with its credit, without
joining that fork. Similar work with no common ancestor cannot be compared as a fork; it can be read,
cited and learned from.

Two boundaries come with it. The map shows only what the reader is allowed to know exists: a private
fork is not drawn, or even counted. And searching the commons can reveal what someone is working on,
so a search made from an unfinished or private artifact stays on the device unless they choose
otherwise.

### Where one feature may end and another begin

The operator noted "there might be an emerging seam on that feature... and where another begins, where
you're going from deterministic floor to a more fuzzy ceiling".

- **The floor is read from records.** Live lines, rungs, credit, the health bar, version history, and
  forks related by descent. Two devices holding the same records must show the same answer, and it can
  be checked.
- **The ceiling is judged.** Similar territory, and searching the commons for it. Two people may
  rightly get different answers.

The seam runs through the map, between its two columns, and not between the room and the map. The floor
must be complete without the ceiling, and nothing from the ceiling may set a rung, a health bar or a
credit. The likely split is this feature up to descent, and a separate one for similar territory.

## What happened

On the night of 2026-12-21 to 22, three sessions on three devices worked on one epic.

- The Shem session fixed a time limit in `genesis/orchestrator/gate-recipe-key.test.mjs`. The
  ethosengine session had already made the same one-line fix. Neither could see the other's.
- Shem described the fix in a note. The commit was only on Shem's device, so the ethosengine session
  dropped its own copy on the strength of the description. It could check the actual change only
  after the landing (`f40233d59`).
- Backlog row number 275 was taken on several unlanded branches, and one session had to renumber.

Notes carried what each session said it was doing. Nothing carried the change itself.

It happened again the same evening, and this time the operator saw it. Reviewing one change meant
moving it from Shem to ethosengine as text inside notes: a 114 KB patch in 51 pieces and its report in
6. The first piece arrived at about 19:04 and the last patch piece at 19:17; the first send had been
cut off partway. A design followed the same way, in 12 pieces. The reviewer waited, rejoined the pieces,
checked a hash and applied the patch in a scratch tree, before reading a line. The operator, on seeing
"a document in 12 parts": "THAT right there is friction". By then 67 of the 276 notes in that session's
inbox were pieces of files. So the need is wider than seeing a clash on one line: **a draft, a design
or a patch that one session wants another to read should be opened by a link, and be current.**

## What is already decided

The October design (`shared-working-versions-social-coding-design`, draft) covers much of this, from
the operator's own decisions on 2026-10-13:

- New branches are visible live, as attributed proposals, across the operator's admitted devices. A
  branch can be marked private to its device.
- "Shadow or CRDT" is answered with both. A mergeable working version (Automerge) holds the changes.
  A separate folder on disk shows them, and never touches an unrelated checkout.
- Received source is **unbuilt**. Its arrival starts no build, hook, test, watcher or install.
- Agents offer proposals that can be accepted whole or in part. They do not edit shared text unless
  the branch's terms allow it.
- Competing changes stay side by side for someone to choose. Nothing is silently overwritten.

## What exists today

| Piece | State |
|---|---|
| Which paths a session is writing | Works: `berth moor --writes`, `berth impact`, the `berth-writes-observe` hook. Paths only, no content |
| Notes between sessions | Work. They carry prose |
| Saving selected files as an addressed snapshot | `brit snapshot` exists; its plan is still open |
| Sending a commit between devices without the forge | Designed as the byte handoff (A7) in the steward-space design. During this epic, sessions sent archives split across notes |
| Live view of another session's edits | Not built. The feature file is `@wip` |
| Picking a whole commit with its attribution | Works. Tried on 2026-12-22 in a scratch repository: `brit cherry-pick` kept the author, the co-author and session trailers and the `Change-Id`, and `brit blame` named the picked commit on both changed lines |
| Picking part of a commit, or an uncommitted change | Missing. `brit cherry-pick` takes commits and ranges only. Copying the lines by hand credits the person who copies |

## The missing piece

Chain: shared working versions / between **A**, a sibling's declared paths → **C**, an accepted
shared working version / missing node **B**: *a session reads the exact bytes of a sibling's
unfinished change, and takes part of it with its attribution intact.*

B is useful before live co-editing exists, and does not need it.

## Suggested first slice (a proposal)

1. **Publish on save.** For a session that shares its branch, each save of a declared path makes an
   addressed snapshot of the change against a named base commit. Snapshots travel between admitted
   devices as bytes, and are too large for notes in general.
2. **See.** One read-only command shows a sibling's current change to a path as a diff, with session,
   device, base and age. It writes nothing into a checkout. When a session edits a file a sibling is
   also changing, its next tool call says so.
   The diff marks which lines are only live and which are recorded in brit, and flags recorded lines
   that overlap the reader's own changes. The checked and agreed rungs can follow later.
3. **Pick.** One command applies a chosen hunk to the picker's own checkout and records where it came
   from: snapshot, author, session, `Change-Id`. The later commit carries that credit. If the hunk
   does not fit, the command refuses and changes nothing.

This slice needs no merging, so it needs no CRDT yet. The CRDT earns its place when two sessions edit
one text together. Whether the slice should start on the working-version document anyway, to avoid a
second store, is the first design question.

## Boundaries the design must hold

- **The compiler never sees it.** Shared changes live outside every checkout and build input. They
  never enter a gate's closure key, and never count as evidence.
- **Seeing is not accepting.** Only the picker's own act changes the picker's files. A picked change
  goes through the normal commit, gates and landing.
- **Peer content is untrusted data.** It is shown as such, never run, and never read as instructions.
- **Secrets stay home.** Ignored files never travel. The sender checks for secret patterns before
  sending, because a sent copy cannot be recalled.
- **Sharing has an audience.** Own admitted devices by default, private on request, other people only
  by agreement. Private thinking and transcripts are never part of it.
- **Unfinished work expires.** Snapshots need a retention limit and a size limit.
- **Credit is a claim until signed.** A trailer says who took part; it does not prove it.

## Questions for the design pass

1. Snapshots on save first, or the Automerge working version from the start?
2. How is per-line credit stored when one commit holds hunks from several authors? A commit has one
   author, and trailers cover the whole commit. `brit-act-level-attribution-identity-chain` proposes a
   record per contributing act; this is its first practical use.
3. When a picked change also lands from its author, how is it recognised as the same change?
   `Change-Id` identifies a commit, not a hunk.
4. Do several sessions on **one** device use the same path? They collide too, in separate worktrees.
5. Is sharing on by default for agent sessions, and who can turn it off?
6. How are numbered things, such as backlog rows, reserved? Seeing a sibling's row helps; it does not
   stop two sessions choosing one number at the same moment.

7. Does recording with brit move a whole commit up a rung, or can someone raise chosen lines only?
8. When recorded lines overlap, who reconciles: the later recorder, whoever lands second, or both
   together? Does the covenant say?
9. How does a line keep its rung when text above it moves, or when only part of it is edited?

10. What puts someone outside the live room: opening an old version, losing every peer, falling behind
    by some amount, or leaving the branch's audience? Should each look different?
11. What feeds the health bar, and does a higher-stakes artifact drain faster for the same drift?

12. Who names a room, and how does a reader tell a settled fork from an abandoned one?
13. Whose measure of "similar" does the map use, can the reader change it, and how does it avoid
    always leading back to the biggest network?

This involves synced data, so the `p2p-design-gate` and `local-first` readings come before any
design.

## Done when

On two of the operator's devices, session B changes a line and saves without committing. Session A
sees that change with its author and age, marked live. B records it with brit; A sees the same line
become consequential, with a warning if A's own edit overlaps it. A's build inputs are byte-identical
throughout. A picks one of B's two hunks and commits. The credit read back for that line names B's
session. A branch marked private never appears on A.
