---
title: "Fence-scope, the build: what is ready, what it waits for, and how to pick it up"
id: fence-scope-build-plan
status: active
class: process-meta
date: 2026-12-23
steward: human:matthew
author: "Claude (session 25dd1752, claude-opus-5-6, Shem), from the ThinkPad session's build brief and its outside review"
serves: [push-gate-pays-once]
tags: [fence, governance, sibling-reuse, deferred]
cites:
  - "fence-scope-per-gate-rule-design | The ruled design this plan builds; its section 9 holds the rulings. | sha256:e32a89c72a2f5aea | path: genesis/docs/superpowers/specs/2026-12-18-fence-scope-per-gate-rule-design.md"
  - "native-dev-tooling-over-peers-plan | The epic this work left on 2026-12-23; it declares station Fence-scope. | sha256:84d9939ce2108c81 | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
---

# Fence-scope, the build

**What it is.** A push may reuse another device's green for the same check on the same input. When a
push changes the checking code, today's rule (the fence) throws every such green away. Fence-scope
throws away only the greens the change could have affected.

**Where it stands.** Deferred out of the CI/CD epic on 2026-12-23, not dropped. Asked whether the larger
part may move, the steward answered: "If it's a good idea, yes not forget to get to it, let's make sure
we capture what work's in flight on that so it's easy to pick back up and finish when' all it's prereqs
are complete." And then: "but yes we can defer it for now."

On 2026-12-26 it came back into the epic. Pieces A and B are on dev; C, D and E are written as a shadow and
wait for their first compile in the real crate. The steward's words that day:
"keep the finished work on it's branch, not worth it now, but do what you need to do and come back
to it, anytime yo uget stuck waiting.. eventually the cost of finishing it is going to be cheaper
than not, and that's what we want to do deliver completion of this epic."

That evening the steward gave the six rulings below ("ok, go with your recommendations..") and added two
parts to the design: a reuse records what the device knew, and late news is compared when it arrives. Asked
whether to wait with the live rule until a count shows a saving, the steward said no: it is built now, on a
branch of its own, apart from the landings. It stays off. **Turning it on is not ruled.**

## Words

| Word | Meaning here |
|---|---|
| **shared judge** | The code that decides about every gate. Section `judge` of `genesis/orchestrator/gate-fence-scope.json` lists it: the runner, the evidence reader, all they import, and a few named files. |
| **governance path** | A path on `SIBLING_REUSE_GOVERNANCE_PATHS` (`genesis/orchestrator/gate-governance-paths.mjs`). A push that changes one is a governance landing, and today refuses every sibling's green. |
| **per-gate half** | Pushes that change a governance path, but neither the shared judge nor crossing code. Only the gates that run the changed file need to run again. |
| **crossing code, crossing half** | The code that carries a verdict from one device to another: section `substrate` of the same table. |
| **row** | One recorded gate result. An *unsigned* row is a device's word. A *signed, typed* row carries a signed derivation (which method, on which input, gave which result). A *build note* is a smaller signed statement beside a row; question S1 asks what it may count for. |
| **reader's release** | The installed `epr` that reads a sibling's rows. Its source commit is the one it was built from. |
| **F1r-long-gates**, **CD-fence-scope** | Stations in `genesis/orchestrator/.epr-meta/push-gate-pays-once.stations.md`. The first makes the long gates' rows carry a signature a sibling verifies. The second is ten landings in shadow, in which no gate the new rule would have skipped turns red. |

## Pick it up when

Station `push-gate-pays-once/Fence-scope` stays declared with `After: F1r-long-gates`, so
`epr flow stations` offers it as soon as that station is accepted. Before claiming it, check all four:

1. **F1r-long-gates is accepted.** The long gates' rows then carry a signed build note.
2. **A and B are on dev.** B is. A is there when `genesis/orchestrator/gate-fence-scope.json` on dev says `"version": 2`.
3. **The count was run again** ("Measure it again", below) over at least four weeks after the epic closed.
   The first count covers the weeks in which the checking code itself was being rebuilt.
4. **Question S1 is ruled**, if the crossing half is to be built. Without it only the per-gate half can be.

If the new count still shows about what the first one did, say so to the steward and propose closing the
station instead of building it.

## What it is worth

Counted on Shem from its own history of `origin/dev`, 47dc270d2 to e6c26024e, 350 moves:

| Landings that changed a governance path | 172 |
|---|---|
| also changed the shared judge, so everything reruns under any rule | 137 |
| changed crossing code (`eprfs-peer/**`, `epr-cli/src/peer.rs`) | 19 |
| neither: the per-gate half alone is enough | 16 |

Time, from Shem's verdict ledger (6006 rows, three devices): gates enrolled for reuse that were paid
although another device already had a green for the same project and closure.

| Half | Landings with such a green | Minutes in about 30 days |
|---|---|---|
| per-gate | 2 of 16 | 48 |
| crossing | 9 of 19 | 328, of which 176 in the push of 2026-12-12 |

This is an upper limit. It compares the times at which the runs were recorded, not when the green reached
the paying device, and it counts every paid run in a landing's range, not only the hook's. An earlier count of 5 in
77 was too low: it read a history in which one fetch covered several landings.

Counted again on Shem on 2026-12-26, to 8b030d3cb: 319 moves, 164 of them governance, 136 with a shared-judge
path. The per-gate half: 12 landings, 48 minutes. The crossing half: 16 landings, 264 minutes. Since
2026-12-23 alone: 26 moves, 20 governance, 17 shared judge; per-gate none, crossing 3 landings and 4 minutes.

## Rulings that stand

Questions 1 to 6, 8 and 9 of the design were ruled on 2026-12-18; read them there. In short: a change to
the shared judge keeps the whole-push fence; a governance path inside a gate's own key is no objection for
that gate; under crossing code only a signed, typed row counts; the hook belongs to the shared judge.

**Open until 2026-12-26, now ruled below:**

- **Question 7**, where the native check lives. Both sessions and the outside review (GPT-6.3 Astra)
  propose a new verb, `epr flow gate-fence`, and not a leg of `epr flow carry admit-verdict`. That call
  answers a different question, is advisory by default and can be switched off; a safety rule must not sit
  inside it. The verb answers once per push.
- **S1**, needed for the crossing half only: does a green with a verified build note count as the "signed,
  typed row" of ruling 3? A note proves that a key signed "this step, this closure, this result, this
  commit". It does not prove the method or the result bytes. Proposal: it may count only when the key's
  holder is one device in the roster.
- **The first switch-on.** The station's Verify needs one push that really reuses a green under the rule,
  before CD-fence-scope has its ten shadow landings. Proposal: allow it for that one push, with every
  reused check also run in full and compared.

**The six rulings of the steward, 2026-12-26.** They cover building the live rule switched off.

1. Question 7: the native check is its own command, `epr flow gate-fence`.
2. A gate's own machinery is only the programs its recipe runs (piece S).
3. Files that verify signatures and grants are held as strictly as the shared judge.
4. S1: a signed build note counts for crossing changes only if its key belongs to the one rostered device
   that made the row.
5. A green row beside a red signed note makes the gate run again. Both observations stay visible, and one
   conflict causes one run, never a loop.
6. One proving push, with every reused gate also run in full, and not before the new count.

## The pieces, in order

| # | Piece | Kind | State on 2026-12-26 |
|---|---|---|---|
| A | The shadow follows the ruled table (table version 2, all recorded fields) | JavaScript | on dev. What the shadow does not cover is listed in `genesis/orchestrator/ci-fence-scope.md` |
| B | Today's fence tightened: hook, `push-changed-files.sh` and the fence table join the list; a checkout that replaces or grafts commits refuses a sibling's green; the push's real destination is used | JavaScript | on dev since 2026-12-23, 7db4d7aa7 |
| S | Separate "kept in the inventory that certifies a carried run" from "this gate really runs this file" | JavaScript | the shadow does it (piece A); the live per-gate check needs the same exception (ruling 2) and is not written |
| C | A test that every admission passes the fence; a ledger check that names a governance landing without a fence row | JavaScript | written, `gate-fence-count.mjs`; on the branch with D and E |
| D | The native verb: reads table, judge set, crossing set and range from Git objects at the destination, and the reader's release | Rust | written, `epr-cli/src/flow/gate_fence.rs`; tested in a throwaway crate, not yet compiled in the real one |
| E | The runner requires that answer; still shadow | JavaScript | written, `gate-fence-ask.mjs` and `gate-fence-answer.mjs`; reads `unobserved` until each device runs an epr with D |
| F | Crossing code: drop unsigned rows, bind signed ones | JavaScript, perhaps Rust | not started; ruling 4 is given |
| G | The proving push; the ten landings belong to station CD-fence-scope | none | not started |

**S is the piece that is easy to miss.** `gate-bootstrap-inventory.mjs` selects every path on the governance
list, and that inventory joins every recipe gate's machinery. So `gate-evidence.mjs` refuses again right after the
whole-push return is removed, and the rule would recover almost nothing. Test it with the real inventory
file, not an invented one. No path may leave both sets.

## What a builder must hold

- For B, the destination: no `GATE_PUSH_REFS` (a gate run by hand) keeps today's base; a new branch is held
  to its merge base with dev; a zero destination for dev or main refuses; a destination commit that is not
  in the local store refuses, without fetching; with several refs, the strictest answer holds.
- One failed read refuses a sibling's green for every gate of that push. The hook asks before the gates and hands them one answer bound to the
  candidate, destination, ref, table version and reader release. A missing answer, or one for another
  candidate, is a refusal. A rebase inside the hook asks again.
- No setting of `GATE_CARRY_ADMIT` may switch the fence off.
- The reader's source commit must be on the destination for every fenced push, not only under crossing code.
- A live rule requires a readable device head; without one it refuses.
- A refused typed row must not fall through to an old unsigned one.
- The ledger's reading row refuses unknown fields (`epr-cli/src/flow/reading.rs`), so new fields need a
  reader first.
- The hook asks a second time after the last gate and records whether the answer held; without `same` a push does
  not count (ci-fence-scope.md, "The landed epr is asked twice", with what that leaves open). Before any `on`, that
  comparison must run from outside the pushed checkout.
- Every piece changes judge code and pays full gates. Land them together, apart from other work.

Tests: section 7 of the design, and one for each line above.

## Considered and not built

Taking `gate-*.test.mjs` and `suite-reads.json` off today's list. Of the 16 per-gate landings, 13 changed
nothing else on it. It would have saved at most those 48 minutes, and it loosens a live check.
Reopen it only if a later count shows more.

## Measure it again

1. **Where the rule could act.** Walk the reflog of `origin/dev` on the device that fetches most often. For
   each move, list the changed paths. Keep the moves with a path on `SIBLING_REUSE_GOVERNANCE_PATHS`. Sort each
   by the first that applies: a shared-judge path, a crossing path, neither.
2. **What it would have saved.** From the `gate-verdict@1` rows in `.eprfs/status/flows.jsonl`, take those
   whose commit lies in such a move. A row counts when its project is enrolled in `gate_reuse` and another
   device has an earlier green for the same project and closure. Add its `seconds`. Rows without
   `observedAt` take the record's `occurredAt`; leaving them out loses the older half.

The scripts are kept on Shem, untracked: `genesis/local-dev/acceptance-shem-1222/fence-recount.mjs` and
`fence-saving.py`. The full brief with code references, and the outside review, are on ThinkPad and in the
same folder on Shem (`tp-FENCEBRIEF.md`). They help; nothing above depends on them.
