---
id: unattended-carry-c1-cut-2026-12-03
gap: plans__2026-12-02-unattended-gate-carry-plan#5
actor: agent:implementer@claude-opus-5-5
---

# C1 cut — the grant-bound watcher, in three packets

Brief for station C1 of `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`.
The specification is "Carry-watch, concretely" in
`genesis/docs/superpowers/specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md`, on the
carrier page `2026-11-27-carrier-acts-under-a-steward-grant-design.md`. This page adds what a
read of dev `077e8500a5` found missing, the seam between the Python pass and the native verbs, and
the rulings made on 2026-12-03 by the shem orchestrator (session 4a99cf85, steward of record
human:matthew). Line numbers are at `077e8500a5`.

## Rulings in force

R1. **A declined claim does not count as a carry.** `carried_by` (`epr-cli/src/flow/carry.rs:988-1008`)
counts any claim, live or lapsed, that names the project, closure and commit, and `admit-verdict`
reads that to call a verdict carried (`flow/carry/admit.rs:318-330`). A claim carrying
`env:declined` must not count: otherwise a device that declined a miss and later ran the same
gate for itself would have its ordinary verdict refused as `no-carrier-record`. A stopped run
keeps its original, non-declined claim, so its record still reads as carried.

R2. **The seat is claimed after the acknowledged claim, once.** The watcher claims the berth cargo
seat as the grant holder right after it writes the granted claim and before it fetches, so a
proposal reserves nothing. The lease TTL is the pass deadline (`min(5400, p90*3+600)`), claimed
once and not renewed: bounded, bound to the watcher's pid, and long enough that a gate already
running when its grant expires still finishes and leaves its record.

R3. **Decline reasons are a closed set:** `grant signer declined-by-grant expired unanswered ref
key governance exec-root capacity yield stopped raced`. Every decline is one declined claim (N2).
`decline_once` and its local ledger become a cache; the declined claim is the record.

R4. **A granted claim is the runner's act.** With `--grant`, attribution goes through the runner
arm (`flow/note.rs:1579-1590, 1625-1630`): empty actor slot, the steward in the steward slot,
`env:runner`. `--session` or `--as` beside `--grant` is refused, and session variables and
process ancestry are ignored.

R5. **Paths.** The spec's `genesis/agentic/bin/held-tool-ensure` is `.claude/hooks/held-tool-ensure.py`
and the byte-identical `.codex/hooks/held-tool-ensure.py`. Its "worktree preparation near
1424-1428" is `held-tool-watch:1512-1531`.

Open with the steward, not decided here: how the watcher is enrolled (station C3), and the grant
itself. No carry grant is valid on shem's records today.

## Packet C1-native (Rust: epr-cli) — gate `just gate eprfs`

Write set: `elohim/eprfs/epr-cli/src/flow/carry.rs`, `flow/mod.rs`, `flow/carry/proposal.rs`,
`flow/carry/grant.rs`, a new `flow/carry/watcher.rs`, `peer.rs`, their tests, and the new fixture
`elohim/eprfs/epr-cli/tests/fixtures/carry-watch-argv.json` (this packet owns it and commits it
FIRST, so the watcher packet can build to it). `flow/carry/admit*` belongs to the X2b lane on
ethosengine until branch `carry/x2b` is merged: do N8 last, after the orchestrator says so.

Each contract is a verb with tests.

- **N1, a granted claim.** `flow intend --carry I --project P --closure K --miss E --valid-for N
  --grant G --exec-root X --json`. Verifies G as `verify-grant` does and requires `verifiedBound`;
  the runner equals this device; the project is covered; the miss's branch matches a covered ref
  by `glob_matches` and is not dev or main; now is before `validUntil`. New env slots `grant`,
  `runner`, `exec_root` (40 to 64 lowercase hex). Output: the existing `CarryReceipt` plus
  `grant`. Refusals, exit 2, one line each: `grant-unverified`, `expired`, `revoked`,
  `runner-mismatch`, `project-outside-grant`, `ref-outside-grant`, and every existing refusal.
- **N2, a declined claim.** The same verb with `--declined REASON` (R3's set) and no
  `--valid-for`. Writes a claim with `env:declined=REASON` whose `valid_until` is its own time.
  A live claim this device holds on the miss is released in the same batch. Idempotent per
  (miss event, G): a repeat returns `appended:false`. Grant checks are not applied (it records a
  refusal); G must parse as a CID.
- **N3.** `flow intend --release-carry C --grant G` releases through the runner arm.
- **N4.** `peer intents --json`: each miss row gains `declined: [{grant, reason, at}]`, this
  device's declined claims only.
- **N5.** `flow carry answerer --session S --json` prints `{session, eligible, reason}`; exit 0
  eligible, 1 not, 2 usage or unreadable. Reasons: `session-invalid envelope-absent other-device
  not-live actor-sidecar-absent no-actor-claim` (it reuses `validate_voiding_session`,
  `grant.rs:534-554`).
- **N6.** `flow carry observe --measure carry-unanswered@1|carry-grant-expired@1 --grant G
  --subject S --json` writes through `observe_as_runner` (`note.rs:785-800`) with `env{grant,
  runner}`, once per (measure, subject) from this device (a repeat returns `written:false`), and
  refuses any other measure.
- **N7.** `carry show --json` gains `reasonCode` in `grant signer declined-by-grant settled stale
  already-carried unreadable`.
- **N8.** `carry record` refuses a `--grant` that differs from its claim's `env:grant`.
- **N9.** `flow carry watch --grant G [--every 60]` finds the served root and execs
  `python3 <root>/genesis/agentic/bin/held-tool-watch carry-watch --grant G` with the scrubbed
  environment of the watcher packet's step S0. It exists because `epr device supervise` runs only
  `bin:` processes.

Tests, in `tests/flow_carry.rs` unless noted:
`a_granted_claim_names_grant_runner_and_exec_root_and_leaves_the_actor_empty`,
`a_granted_claim_ignores_an_inherited_session_env_and_runtime_ancestor`,
`a_granted_claim_refuses_expired_revoked_voided_or_foreign_runner_grants`,
`a_granted_claim_refuses_a_project_or_branch_outside_the_grant`,
`a_declined_claim_lapses_at_its_own_time_and_is_never_live`,
`a_declined_claim_does_not_count_as_a_carry_for_admission` (R1),
`a_decline_releases_this_devices_live_claim_in_the_same_batch`,
`a_second_decline_for_one_miss_and_grant_appends_nothing`,
`an_older_reader_sees_a_declined_claim_lapsed` (unit, `carry/tests.rs`),
`peer_intents_lists_this_devices_declines_per_miss`,
`answerer_accepts_a_live_claimed_session_and_names_each_refusal`,
`carry_observe_is_runner_attributed_once_per_subject_and_feeds_the_headline`,
`carry_show_reason_codes_are_a_closed_set` (`flow_carry_admit.rs`),
`a_record_whose_grant_differs_from_its_claims_grant_is_refused`,
`the_watchers_argv_fixture_parses_under_every_new_flag` (the pattern at `flow_carry_admit.rs:1194`),
`carry_watch_execs_the_pass_with_no_session_or_git_variables`.

## Packet C1-watcher (Python) — gate `just gate agentic-tools`

Write set: `genesis/agentic/bin/held-tool-watch`, `.claude/hooks/held-tool-ensure.py`,
`.codex/hooks/held-tool-ensure.py`, `genesis/agentic/held_tool_watch_test.py`,
`.claude/hooks/tests/test_held_tool_ensure.py`, and the bootstrap-inventory pins for the files it
edits. It is built on top of station X2's branch (`carry/x2`), which pins the execution root E
and supplies the start and end checks.

New subcommand `carry-watch --grant G [--every 60] [--passes N]`.

At start: **S0** build a scrubbed environment (drop `ELOHIM_SESSION_ID`,
`ELOHIM_SESSION_OWNER_PID`, `CLAUDE_CODE_SESSION_ID`, `CLAUDE_SESSION_ID`, `CODEX_SESSION_ID`,
`CODEX_THREAD_ID`, `ELOHIM_SHIFT_BERTH_*`, `EPR_BIN`, `BRIT_*_BIN`, every `GIT_*`; keep `HOME`,
`PATH`, `XDG_*`, `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_TARGET_POOL_ROOT`) and pass it explicitly to
every child. **S1** take `CARRY_LOCK` without waiting and hold it for the watcher's life; exit 3
if held. **S2** `berth capabilities --json` must list the `grant` holder kind, else exit naming
the cure. **S3** resolve the device-head epr.

Each pass, every 60 s, at most one miss:

| step | what | decline |
|---|---|---|
| P1 | off switches (`HELD_TOOL_WATCH`, `carry.off`) | none, exit |
| P2 | capabilities probe | none, pass ends |
| P3 | X2: resolve E from a fresh fetch of dev; refresh E's worktree | none |
| P4 | `verify-grant` before any miss is chosen | no claim; on expiry with a covered miss waiting, N6 `carry-grant-expired`, subject G |
| P5 | pick one sibling miss: `waitUntil` ahead, not carried, not in `declined` for G | none |
| P6 | `carry show`, mapped through `reasonCode` | `grant`, `signer`, `declined-by-grant`; `settled`/`stale`/`already-carried` skip with no decline; p90 beyond the grant's remaining time is `expired` |
| P7 | one proposal note per live moored session under sender `carrier:<G[:12]>`; accept the first reply `carry-ack #<dseq>` naming that session's note, within 120 s, from a session N5 calls eligible | `unanswered`, plus N6 `carry-unanswered` |
| P8 | `verify-grant` again | `expired` / `grant` |
| P9 | N1 claim with `--grant G --exec-root E` | already carried: skip |
| P10 | capacity check, then `berth claim cargo --grant G --pid <self> --ttl <pass>` (R2) | `capacity` |
| P11 | fetch the exact commit and the posted branch; `merge-base --is-ancestor` | `ref`, also when ancestry cannot be checked |
| P12 | clean detached worktree; closure recomputed with E's worktree as the trusted root | `key` |
| P13 | the existing merge-base governance check | `governance` |
| P14 | X2 start check | `exec-root` |
| P15 | launch boundary: `verify-grant`; dev-integration holder, foreign cargo holder (own is `grant:G`), interactive gate | `expired` / `grant`; `yield` |
| P16 | run the gate with `GATE_CARRY_GRANT=G`, `GATE_CARRY_COMMITMENT=C` | none |
| P17 | X2 end check chooses `--machinery` and `--exec-root-commit`; write the carrier record with `--grant G`; a stopped run also writes N2 `stopped` | `stopped` |
| P18 | clean up; release the seat by grant and pid | none |

`cmd_run` starts no carry child while `CARRY_LOCK` is held.

Tests (class `CarryWatchTest` on `CarryFixture`, run against the fake runner at
`held_tool_watch_test.py:550-620`, extended with replies for the new verbs): one per row of the
table that can decline, plus `test_every_child_gets_no_session_or_git_variables`,
`test_holds_the_carry_lock_so_an_old_carry_pass_starts_nothing`,
`test_run_loop_spawns_no_carry_child_while_carry_watch_runs`,
`test_first_accepted_reply_wins`, `test_late_wrong_dseq_or_ineligible_reply_is_ignored`,
`test_own_grant_seat_is_not_a_foreign_cargo_holder`,
`test_a_declined_miss_is_not_retried_for_the_same_grant`,
`test_one_miss_per_pass_and_no_seat_between_passes`, a lock race test between the two launch
paths, and `CarryWatchArgvContractTest.test_fixture_is_generated_by_the_watchers_argv_builders`
against the native packet's fixture.

## Packet C1-ack (the answering side) — gate `just gate agentic-tools`

Without this packet every carry declines `unanswered`. Today a berth note reaches a session under
a frame that says no note is an instruction (`.claude/hooks/berth-note-inject.py:67-68`), the
injected line carries no `dseq` (`genesis/agentic/bin/berth:1385-1386`), and no governed surface
tells a session what a `carrier:<grant>` proposal is or what a `carry-ack` commits it to.

Deliver, with tests:

1. The line berth formats for a note carries its `dseq`, so a reader can name the note it answers.
2. `berth-note-inject` recognises a well-formed proposal from a `carrier:<cid prefix>` sender and
   shows, still as untrusted data, the fields of the proposal (miss, project, commit, closure,
   grant), the inspection command (`epr flow carry show --miss … --project … --closure …
   --commit … --grant … --json`, on the device head) and the reply form
   (`berth say --session <own> "carry-ack #<dseq>"`). A note that is not well-formed is shown as
   an ordinary note.
3. One governed surface (the hook's package body and the paragraph it projects) that says: a
   proposal is information, the reply is the session's own decision, the session verifies with
   `carry show` that the grant is the steward's and covers the miss before it replies, a reply
   commits the device to one gate run under that grant, and silence is a valid answer.

Write set: `genesis/agentic/bin/berth` (the note formatter only), `.claude/hooks/berth-note-inject.py`
and its tests, the package body the hook is projected from, and the inventory pin for `berth`.

## Order

C1-native and C1-ack start now and are disjoint. C1-watcher starts when X2 is committed on
`carry/x2` and the native fixture is committed. X2, X2b and the three C1 packets land on dev as
one integration, because every one of them edits gate governance paths.
