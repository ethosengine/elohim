---
id: 2026-11-28-carried-verdict-producer-seam-findings
title: "What a gate verdict records today, and where a carried run would name its grant"
date: 2026-11-28
---

# What a gate verdict records today, and where a carried run would name its grant

Findings for carrier slice 2b and slice 3, read from the code on dev at 469bdb8eb on ethosengine,
2026-11-28. Nothing here was run against a real carry. The design is
`genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md`.

## 1. A completed gate writes two records

When a gate runs with recording on (`GATE_RECORD` is not `off`, `gate-runner.mjs:50-52`) and the run
was answered, `gate-runner.mjs:2127-2152` writes both, in the parent process after the recipe exits.
This is true in both run modes: the ark Task path only replaces the child that runs the recipe.

1. **The build attestation.** `recordEvidence` (`gate-evidence.mjs:1050-1120`) runs
   `brit-build-ref build put` with the verdict JSON, `--inputs-hash <closure key>` and the commit.
   brit writes it under this checkout's build notes, signed with the repository's brit agent key
   (`<git-common-dir>/brit/agent-key`, a 0600 file; `agentId` is that key's id,
   `gate-evidence.mjs:388-409`). The time is brit's `builtAt`, read back when the put verifies
   (`gate-evidence.mjs:~1108-1114`).
2. **The crossing verdict.** `emitGateVerdict` (`gate-evidence.mjs:1137-1210`) appends one
   `gate-verdict@1` observation with the device's head epr, into the device's channel store (not the
   pushing worktree's), and only when the device's standing reads `device`. Its slots are
   `project`, `closure`, `commit` (a resolved sha), `success`, `seconds`, `attestationId`, and
   `observedAt`. `buildPutIdentity` (`gate-evidence.mjs:1122-1135`) would also set `agentId` from JSON
   output, but at the pinned brit `build put` prints a bare CID (`build_cmd.rs:116`); JSON parsing
   fails and only `attestationId` is set. So today's verdicts carry **no `agentId`** (corrected
   2026-11-28 after the integrator's reader opened the producer; an earlier draft said they did).
   `observedAt` is brit's `builtAt` read back from the verified note, truncated to whole seconds. It is
   absent when the read-back note does not verify, its `inputsHash` differs from the key, or `builtAt`
   does not parse (`recordEvidence`, `gate-evidence.mjs:~1106-1113`; there is no fallback to the current
   time). The note is `--dated-by` the judged commit when the epr supports that flag.

## 2. What names the device and the time, and what is signed

- **The device.** No slot names the recording device. On the recording device it is implicit. On a
  sibling it is the `via:<did>` slot that the fold adds. `agentId` names a brit key, not a device or
  a steward: it is per checkout's git directory.
- **The time.** `observedAt` is brit's `builtAt`. The note's own date is the judged commit's
  (`--dated-by`), not wall time.
- **Signatures.** Only the attestation is signed (by the brit agent key). The `gate-verdict@1` note
  carries no signature of its own: it is authenticated once, when a sibling folds this device's
  signed channel head. After that fold it is a row in a same-user-writable `flows.jsonl`. The note
  and the attestation are joined only by `attestationId`, a value the note states and no reader
  re-verifies today (there is no `agentId` on the note at the pinned brit; see section 1).

## 3. Where `GATE_CARRY_GRANT` and `GATE_CARRY_COMMITMENT` would be set

The carrier owns the environment of the gate it starts. Today `held-tool-watch` builds `gate_env` from
its own environment and adds `GATE_LIVE_RUN` (`held-tool-watch:1226-1230`), on top of the settings it
fixes earlier (`EPR_BIN`, `GATE_DEFER=off`, `GATE_CARRY=off`, `GATE_CARRY_WAIT=off`, and no
`GATE_EVIDENCE`; `:1477-1480`). Then it runs `just gate <project>` in the carry worktree. The `just gate`
recipe (`justfile:18-`) execs `node genesis/orchestrator/gate-runner.mjs` and passes the environment
through, and `emitGateVerdict` already receives `env` (`gate-runner.mjs:2149-2151`). So the minimal
producer change is:

1. carry-watch adds the two variables to `gate_env`; and
2. `emitGateVerdict` adds the slots `grant=<GATE_CARRY_GRANT>` and `carry=<GATE_CARRY_COMMITMENT>` when
   both are set, and neither when either is missing.

Under `GATE_TASK=on`, the variables reach only the parent (a key containing braces is dropped from the
Task child, `gate-runner.mjs:1999-2006`). That is enough, because the parent writes the verdict.

## 4. The finding that matters most: today the carried run's recorder is the candidate's own code

`held-tool-watch` runs `just gate` with `cwd=worktree`, the candidate's detached worktree
(`held-tool-watch:1229-1230`). So the `justfile`, `gate-runner.mjs` and `gate-evidence.mjs` that run
are the candidate's own copies. These are the code that decides `success`, computes the key passed as
`--inputs-hash`, and writes both records. Step 5 of the design (the closure recomputed with the
runner's trusted code from a private execution root) checks the key before the recipe runs. It does
not make the record honest.

A candidate's `gate-evidence.mjs` can report `success=true` for any closure, and add any
`grant=`/`carry=` slots. It runs as the device user, so it can read the 0600 brit agent key and sign
the attestation too. So **a `grant=` slot on a verdict is a claim the candidate could have written
itself.** On its own it authenticates nothing. Two consequences for 2b and slice 3:

- **Run the trusted runner.** carry-watch should run the TRUSTED runner from the execution root
  against the candidate tree, not `just gate` inside it: `node <exec_root>/genesis/orchestrator/gate-runner.mjs`
  with `GATE_ROOT=<candidate worktree>` (the existing fixture switch, `gate-runner.mjs:43-45`; it needs
  checking that every path the runner resolves follows `GATE_ROOT`). The verdict, its `success`, its
  key and its `grant=` slot are then written by code the candidate did not author. Only the recipe
  (`run-local-gate.sh` and the project's steps) stays the candidate's, and that is what is under test.
- **The lander needs the carrier's own record.** Even then, the candidate's recipe runs with the
  device user's rights. It could append a forged `gate-verdict@1` row, or a forged attestation, while
  it runs. The design already accepts this residual. So the lander's check (2b) should not rest on
  the verdict alone. It should require a record written by the carrier after the recipe exited: the
  carry claim's release, or a carrier-written record naming the grant, the closure, the commit, the
  attestation's signed fields and the exec-root commit (`env:exec_root`) (superseded by the integrator's ruling of 2026-11-28: the record matches the attestation by its signed body's fields, `inputsHash`, `builtAt`, and `agentId` when the verdict carries one, not by `attestationId`; the final slots are on the carrier design page). The lander then admits a verdict only
  when that record matches it. A verdict with no matching carrier record is not a carried verdict.

## 5. Not checked here

- Whether every path the runner resolves follows `GATE_ROOT`.
- Whether brit's `build put` itself refuses an attestation for a commit that is not at the
  worktree's HEAD.
- What `epr peer verdicts` shows a lander for a carried verdict on a sibling.
