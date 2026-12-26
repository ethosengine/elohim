---
title: "When dev moved on this device and the forge does not have it"
id: dev-moved-here-only-runbook
status: draft
class: process-meta
date: 2026-12-26
steward: human:matthew
serves: [sprint-lands-each-closure-once]
cites: []
---

# When dev moved on this device and the forge does not have it

You are here when `node genesis/orchestrator/landing-dev.mjs` ended with `not-on-forge`: this device's `dev` is at the
candidate and the forge does not have it. The program leaves it so on purpose, because other work may already stand on
the candidate. (Landing this way works only after the steward has switched it on; `epr flow landing mode` says so.)

Usually the forge's `dev` is still at the predecessor. `not-on-forge` can also mean that the two have parted, so read
both tips.

## Words and commands

| Word | Meaning | Command |
|---|---|---|
| the forge | the remote `origin` on GitHub | its `dev`: `brit ls-remote origin refs/heads/dev` |
| the candidate | the commit that was to land. `dev` here was moved to it | `candidate` in the JSON line the landing command printed last |
| the predecessor | the commit `dev` was at before | `predecessor` in the same line |
| both tips | where `dev` is here and on the forge | here: `brit rev-parse refs/heads/dev`; there: as above |
| the same command | `landing-dev.mjs` with exactly the arguments of the first time | `node genesis/orchestrator/landing-dev.mjs --root <served checkout> --worktree <dir> --remote origin --lander <did> --grant <cid> --predecessor <commit> --candidate <commit>` |
| `stands` | does the accepted landing still stand? | `epr flow landing stands --lander <did> --grant <cid> --ref refs/heads/dev --predecessor <commit> --candidate <commit> --json` |
| `admit` | may this landing be accepted? It names each red | `epr flow landing admit`, with the same arguments |
| a stop | the steward's or a device's halt of all these landings. Only a person at a terminal lifts one | `epr flow halts` (exit 0: none; 3: halted; 1 or 2: not known) |
| the lane | the lease that lets one session at a time land on `dev`. It ends by itself | read: `berth status`; give back: `berth release dev-integration --session <own id>` |
| the served checkout | the checkout this device's peer daemon reads | `store.root` in `~/.config/epr/peer/heads.json` |

`berth` is `genesis/agentic/bin/berth`.

Until this is settled: no other landing on this device, no second command beside this one, and nobody moves `dev` back.

## 1. Write down

- both tips, and `why` in the JSON line;
- what the command printed on stderr (the push log is in it), and the last line of `.git/landing/settle.log` if it names this candidate (after a red there may be none);
- who holds the lane, and until when. Read the time from `berth status`; the lane was renewed once and ends by itself.

Keep the worktree.

## 2. Read afresh

Read the forge's `dev`, `epr flow landing stands` for this landing, `epr flow halts`, and the lane in `berth status`.

If one of them cannot be read, stop here and read again later. Unknown is not "no".

If the program ended with `unknown` instead of `not-on-forge`, its `why` line says what could not be told, and the commit
can still arrive. Wait until no push of it runs any more, then read the forge again.

## 3. Choose by what you read

| The forge's `dev` is at | Reason | Do |
|---|---|---|
| the candidate | any | It landed. The same command again says so and releases the lane |
| the predecessor | temporary (network, busy store, lost lane), and `stands` says yes | The same command again. The move answers `already-there` and the push goes out |
| the predecessor | a check in the hook is red | Run that check afresh on the same commit, in the worktree, with the red it answers named: `GATE_ANSWERS=<device>/<CID> just gate <project>`. `stands` and `admit` print the value. Green, and `stands` says yes: the same command again. Red: step 4 |
| the predecessor | a stop, an ended permission, landings switched off, `moved-unlocked` or `found-unlocked` | Nothing goes out. Step 4 |
| anything else | someone pushed without the lane | The two have parted. Nothing is pushed or merged by itself. Step 4 |

A green run that does not name the red is not enough: the landing is then refused with `red-unanswered`.

`moved-unlocked` and `found-unlocked` mean that a stop may have come too late. The second one also follows a crash: a run
moved `dev` and ended before it recorded the landing. The same command again then records it, and `stands` still says
no, because nobody can tell whether the stops could still be heard when `dev` moved. That is expected. Running the command
once more does not change it. If the steward wants the candidate out as it is, it goes by an ordinary hooked push of it to
`dev`, with all checks and the lane, after the stops and the permission were read once more.

## 4. The steward decides

The steward has both tips and the reason in front of them. Whatever is chosen, read the stops and the permission once
more right before anything goes out.

### A. Repair forward (preferred for a red)

1. Put a commit on top of the candidate that repairs it.
2. Send it out by an ordinary hooked push to `dev`, with all checks and the lane. The landing command cannot do this: it
   wants the forge at the predecessor of what it lands.
3. Bring this device's `dev` forward by a fetch that only moves forward: `brit fetch origin dev:dev`.
4. That moves the name only. Bring the files of the served checkout to the same commit too, or the next landing stops.
   It stands on a branch of its own, because no worktree may have `dev` checked out:
   `brit -C <served checkout> merge --ff-only refs/heads/dev`.

While a stop stands, or after the permission was taken back, nothing goes out, this repair included, until the steward
lifts the stop or says so in words for that commit. The ordinary push hook does not ask about stops, so people keep this
rule.

### B. Give the candidate up

A person does this by hand.

1. Read that no landing command, and no `epr` that one of them started, still runs on this device: it could move `dev`
   again. Then read that no other branch, worktree or offer here stands on the candidate, and that no worktree has `dev`
   checked out.
2. Keep the candidate on a branch: `brit branch create self/given-up-<first 9 of the candidate> <candidate>`.
3. Move `dev` back only if it is still at the candidate. brit has no command for this. The Git form names both commits,
   so it fails when `dev` has moved meanwhile: `git update-ref refs/heads/dev <predecessor> <candidate>`.

The same candidate cannot land again under the same permission: the answer is `landed-before`. It needs a new permission
and a new offer. That is meant, or the old permission would land it again with nobody having asked.

### C. They have parted

Make an ordinary merge commit, checked and pushed like any other. Never force.

## 5. Tell the others

One note to every session (`berth say --session <own id> '<text>'`): both tips, the choice, the time. Then give the lane
back if this session still holds it. When the session held the
lane before the push, the hook writes only its intent to `settle.log`, so do not wait for an end line there. The proof is
the end of the push (exit 0) and both tips read afresh.

## When the forge gives no answer: landing here first

A landing can be made on this device alone while the forge is away, and go out when it is back. Use it only when the
work cannot wait, and never for a check that is red: nothing about the checks, the stops or the permission is relaxed.

1. Ask the other devices first (`berth say --session <own id> '<text>'`). If one of them reaches the forge, that one
   lands, in the ordinary way.
2. The candidate has to be held here. If it was made on another device, take it from a file:
   `node genesis/orchestrator/landing-candidate.mjs unpack <file> <predecessor> <candidate>`. That device made the file
   with `pack` and the same three.
3. The same command with `--forge away` at its end.

| It ends with | Exit | Meaning | Do |
|---|---|---|---|
| `landed-here` | 5 | `dev` moved here, the landing is recorded and stands. Nothing was pushed | Read `lane` in the JSON line: `released`, or why it was not. Tell every session. When the forge answers: the same command without `--forge away` |
| `stopped` | 3 | nothing moved; `why` gives the reason | If the forge answers: leave out `--forge away`. The ordinary command also says whether the forge has the candidate already |
| `not-on-forge` | 4 | an earlier run moved `dev` here, and now the forge answers without having the candidate | What `why` says: usually the same command without `--forge away` |
| `unknown` | 4 | `dev` moved here, or may have, and something after it could not be told or says no. The lane is not given back | What `why` says. When the forge answers, the same command without `--forge away` says what is left, and this page goes on from there |

What it goes on from is the forge's tip as this device last read it. An ordinary landing reads it before and after.
The push hook reads it after a push that landed on `dev`, except when the session held the lane before the push and the
push named no landing of its own. By hand, while the forge answers:
`epr flow landing forge-tip --ref refs/heads/dev`.

One landing at a time can wait like this: until it has gone out, the next one without the forge is refused. Another
device may follow it with the same option, under a permission of its own. If the forge's `dev` has moved elsewhere by the
time it is back, the two have parted: step 4 above, way C.

## What stays in the records

`epr flow landing forge-tip --ref refs/heads/dev` says "which the forge does not have" while `dev` here is at such a commit,
whoever put it there. Ask it when the forge is back.

The record "accepted here" stays after A and after B. It closes nothing, and it blocks no landing while the forge answers.
After B it does block later landings with `--forge away`: they are refused with `baseline`, because their predecessor lacks
the candidate that was given up. Until that is repaired, such a device lands only while the forge answers.

A run that died, or that could not write its record, leaves a file in `.git/landing/moving`. The finished landing takes
it away. When the forge got the candidate from another device meanwhile, the same command says `already-there` and the
file stays. It blocks nothing then: a landing with `--forge away` goes past it once the last confirmed tip of the forge contains its candidate.
Until then such a landing is refused, and `why` names the file.

Asked about the old candidate, `stands` then says no. That is expected and needs no repair. It names the first reason it
meets: after way A that can still be `red-unanswered`, although `dev` has moved on.

## What was tried

Rehearsed on 2026-12-26 by the Ethosengine device in throwaway repositories on one computer, with the programs of
`22514ff0a`. `landing-dev.mjs` has changed in its wording and its order of questions since.

| Case | Seen |
|---|---|
| a red that stays red | way A, then a later landing by the command went through, after the served checkout was brought to the repaired commit |
| a red answered by a fresh green | the same command finished it; without the red named it was refused `red-unanswered` |
| a stop pulled after the move | the command was refused `landing-halted` three times |
| the forge moved by someone else | refused, both tips named |
| way B | the old permission was refused `landed-before`; with a new permission and a new offer it landed |

Not tried: an ordinary push while a stop stands, and any of this between two computers.
