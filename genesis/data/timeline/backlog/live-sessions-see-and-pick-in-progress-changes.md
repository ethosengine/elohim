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
  - genesis/research/backstitch-realtime-scm-cross-pollination-2026-08-15.md
  - genesis/a2o/features/devflow/shared-working-versions.feature
tags: [seed, design-session-input, working-version, live-sessions, brit, attribution, cherry-pick, eprfs, crdt, steward-space, collision]
---

# Live sessions see and pick each other's unfinished changes

## What the operator asked for

2026-12-22, in their words:

> "live-sessions.. our files like Google docs should have a way we could see live changes on files..
> that don't impact the compiler, and don't cause conflicts as traditionally experienced but that we
> should be able to "see" and cherry pick live, even better is if the actual cherry-picked changes
> keep their meta trailers like the blame lines... but attribution meta from Brit I'm not sure if this
> is some kind of file tree shadow, or crdt sync.. over p2p, it needs design and boundaries..."

## What happened

On the night of 2026-12-21 to 22, three sessions on three devices worked on one epic.

- The Shem session fixed a time limit in `genesis/orchestrator/gate-recipe-key.test.mjs`. The
  ethosengine session had already made the same one-line fix. Neither could see the other's.
- Shem described the fix in a note. The commit was only on Shem's device, so the ethosengine session
  dropped its own copy on the strength of the description. It could check the actual change only
  after the landing (`f40233d59`).
- Backlog row number 275 was taken on several unlanded branches, and one session had to renumber.

Notes carried what each session said it was doing. Nothing carried the change itself.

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

This involves synced data, so the `p2p-design-gate` and `local-first` readings come before any
design.

## Done when

On two of the operator's devices, session B changes a line and saves without committing. Session A
sees that change with its author and age, and A's build inputs are byte-identical before and after. A
picks one of B's two hunks and commits. The credit read back for that line names B's session. A
branch marked private never appears on A.
