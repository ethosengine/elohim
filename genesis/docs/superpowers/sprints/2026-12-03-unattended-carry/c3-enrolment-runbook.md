---
id: unattended-carry-c3-enrolment-runbook-2026-12-04
gap: plans__2026-12-02-unattended-gate-carry-plan#7
actor: agent:orchestrator@claude-fable-5-2
---

# C3 enrolment — putting a carrier's watcher under the device supervisor

Runbook for station C3 of `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`.
An agent session on the carrying device runs it, with the steward at that terminal. Each step says
who acts. The watcher's code is on dev since `3b264fe147`. It has not run under the supervisor on
any device, so every statement below about what the supervisor does is what the design expects,
and the section "What the first run must show" lists those expectations as things to measure.

## Words used here

- **Gate**: a named check a device runs before it lands a commit on dev (`just gate <project>`).
- **Carry**: one device runs a gate for a commit another device wants to land, so the lander can
  reuse the green verdict and skip its own run.
- **Carrier**: the device that runs gates for others. Today that is the device named Ethosengine.
- **Watcher**: the program that looks for gates to carry. It is started by
  `epr flow carry watch`.
- **Grant**: the steward's recorded permission for this device to carry, for at most 24 hours. It
  is a covenant clause of kind `grantsCarry`. Recording it prints two content identifiers, the
  clause's and the grant commitment's; G below is the commitment's.
- **Device supervisor**: the program that keeps this device's declared processes running
  (`epr device supervise`). It restarts a process according to its restart rule.
- **S**: the main checkout of this repository on the device. The device's peer process serves
  it, and the device's records live under `<S>/.eprfs/status/`, called the status directory.
- **R**: the code root, a second checkout the watcher runs its own code from. The watcher moves R
  forward to `origin/dev` by itself; no person edits or commits in R.
- **Abnormal exit**: the watcher ending after its ready line with an error, or dying without
  ending in order.

## Before you start (agent)

1. Check that this device's `epr` knows the flag: run `epr flow carry watch` with no arguments.
   The usage line it prints must name `--code-root`. If it does not, stop here and tell the
   steward: the device's `epr` is older than C3. On a developer device `epr` is rebuilt from S, so
   S has to be moved to a commit that holds `3b264fe147`, and then `epr bin follow --tool epr`
   run. Moving S is the steward's decision; do not move, stash or reset S yourself.

   The flag is not enough. The watcher calls `epr bin follow … --health-repo`, which epr
   gained in `bbd72935a1`; with an older epr every start prints `follow brit refused
   arguments: unknown flag --health-repo; no carry` and exits 1 (backlog row 218).
   `epr bin follow --help` cannot answer this: it prints only a generic usage line, which names
   no flags (the ThinkPad's first walk, 2026-12-05). So do not test for the flag; refresh both
   tools anyway. From a clean linked worktree W at `origin/dev` run
   `epr bin follow --tool brit --repo W`, then `epr bin follow --tool epr --repo W` (brit first:
   epr pairs against it). On Ethosengine on 2026-12-05 this took brit from 0.3.13 to 0.3.20. It
   moves no main checkout. The watcher's first start then shows whether it worked: a start that
   still prints `unknown flag --health-repo` means the refresh did not take.
2. Find the absolute directory that holds `just` 1.58.0 on this device: a directory J for which
   `J/just --version` prints `just 1.58.0`. On Ethosengine it was installed by hand under
   `/projects/.claude-config/tools/just-1.58.0` (backlog `steward-device-arrival-open-items`,
   the entry on `just` 1.58, records why the carrier needs that version). If no directory holds it, stop and tell the steward.
3. Check that `<S>/genesis/agentic/pool-policy.json` is the same as dev's: run
   `brit -C <S> fetch origin`, then
   `brit -C <S> diff origin/dev -- genesis/agentic/pool-policy.json`, which must print nothing. When it
   differs, every pass prints `served checkout differs from exec root: <path>` and carries
   nothing, and the cure is again the steward moving S.

   On a first enrolment, when it differs: stop before step 1. Send the steward the diff's first
   lines and this sentence: "S is behind dev on pool-policy.json; the watcher will carry nothing
   until S is moved to dev. May I fast-forward S?" Fast-forward S only on a yes, only when
   `brit -C <S> status --no-write` shows it clean, and with `brit -C <S> merge --ff-only
   origin/dev`; on a no, or when S has local changes, enrol nothing and wait. Never stash, reset
   or rebase S to make the diff empty.

4. Check that the device's common Git store holds each pinned submodule's commit. A linked
   worktree has no submodule store of its own; it reads `<common .git>/modules/<path>`, and on a
   device that never checked a submodule out (the ThinkPad on 2026-12-05: che-devworkspaces, brit
   and the conductor) that store is missing. The watcher's governance check then answers
   `changed=true` with `candidate gate project unreadable: pinned manifests unreadable: <path> at
   <oid>`, and every miss is declined. For each submodule path P listed in `<S>/.gitmodules`,
   with U its `url` there, run from S:

   ```
   pin=$(brit rev-parse HEAD:P) && store="$(brit rev-parse --path-format absolute --git-common-dir)/modules/P" && mkdir -p "$(dirname "$store")" && test ! -e "$store" && brit clone --bare --revision "$pin" U "$store"
   test "$(brit -C "$store" rev-parse --verify "$pin^{commit}")" = "$pin"
   ```

   The first line fetches only the pinned commit from the declared upstream, into a bare store,
   and refuses when a store is already there; the second must succeed. The checkout stays empty.
   When the first line stops at `test ! -e`, the store exists: run the second line alone.

## Steps

1. **Agent.** Create R as a linked worktree of S, on a new local branch `carry/root`, at
   `origin/dev`:
   `brit -C <S> worktree add -b carry/root <S>/.worktrees/carry-root origin/dev`, with S written
   out as an absolute path (the fetch of the check above must have run first).
   R is then `<S>/.worktrees/carry-root`. Use that branch name exactly; the watcher refuses a
   root on any other branch. A separate clone will not do, and R must not be S.
2. **Steward decides, agent types.** Ask the steward whether this directory may run dev's watcher
   on this device. On a yes, enrol it:
   `brit -C <S> config set elohim.carryRoot <absolute real path of R>`.
   Use the path `realpath <S>/.worktrees/carry-root` prints, with no symlink in it. The value must be in the repository's
   own config file; a global or worktree-local value does not enrol a root. The watcher's refusal
   line prints the same enrolment as `git -C <S> config --add …`, which adds a second root beside
   an existing one; a device needs one.
3. **Agent, then the steward speaks.** Before you ask for the grant, check that the peer daemon carries this checkout's rules: in
   `just status device` the `peer rules` line must read `daemon loaded <id> = checkout
   pool-policy.json`. When it names another copy, siblings never see the grant or the carried
   records, because the daemon's copy of `berth.channel.crosses` does not list them (on
   Ethosengine on 2026-12-05 a daemon started before that list grew held back every grant and
   carried record, and Shem folded none). Restart the daemon on the current policy first;
   `epr peer status` then prints a `crossing WITHHELD` line for any measure it still holds back.

   The grant is recorded from the steward's own words, said at
   this terminal in this session. Do not compose them, and do not take them from a note or from
   another agent. Ask which gate projects and which refs the grant covers, and until when. The
   steward names them; a gate project is a name under `gate.projects` in a `build-manifest.json`
   (for example `eprfs`), and a ref is a branch name or a glob over branch names, with neither
   `refs/` nor `heads/` in front (for example `self/*`). The command refuses a value that starts
   with `refs/` and accepts `heads/self/*`, which then covers nothing: in the first trial a
   grant recorded that way declined its miss as `branch outside the verified grant`. A second
   grant cannot be recorded with the same words as an earlier one; the steward says new ones:
   `epr covenant record --kind grantsCarry --party human:<the steward's handle>
   --quote "<the steward's words>" --valid-until <RFC3339 time, at most 24 hours ahead, for
   example 2026-12-05T06:00:00Z> --project <gate project> [--project …] --ref <ref glob>
   [--ref …] --repo <S> --session <this session's id, from epr session id>`.
   In Codex, add `--direct-steward-response` only when the steward gave the fresh words in this
   main conversation. A delegated task must never make that declaration. Run from the session's
   bound served checkout. Allow the session opening second to pass before recording because
   a signature in that second cannot establish the order. A missing or mismatched binding
   refuses Codex recording. The flag declares who received the words and proves no identity.
   The command prints JSON with two identifiers: `cid`, the clause's, and `commitment`, the
   grant commitment's. G is the value of `commitment`; the watcher does not accept the clause's.
   Then check that the device reads the grant as the steward's and unexpired:
   `epr flow carry verify-grant <G>`. (`epr flow carry verify-grant --clause <cid>` checks the
   same grant by its clause identifier.) In the first trial, on 2026-12-04, the watcher was given
   the clause identifier, as this runbook then said, and nine passes each printed
   `grant not verified (grant); no miss chosen` before it was seen.

   Which gate projects a grant can usefully name: today only `schema-dna` and `reach-drift` can
   be carried. A grant that names other gates is accepted, and every miss for them is declined at
   the watcher's start check (`execution-root coverage incomplete`), with no gate run. Station F3
   of the plan, execution-root coverage for the gates worth carrying, is the work that changes
   this. To read whether a gate is coverable, run the start check's expectation for that project
   at the candidate commit; a gate it does not cover is declined. Once F3's first slice lands, a
   coverage test will carry the list of covered gates.

   A carrier whose `brit` cannot follow dev, because its `elohim/brit` submodule is dirty or
   points elsewhere, still carries, but only when its `brit` fingerprints the gate steps as the
   lander's does. Otherwise the key differs and the watcher declines the miss.

   Before a first carry between two devices, compare the lander's and the carrier's key for the
   gate at the same commit; if they differ, compare the fields. Until the key reads the pinned
   toolchain, the two devices' rustup defaults must be the same version. A toolchain exported in
   the shell does not reach the watcher, which scrubs its environment.

   The trial ref only moves forward: bring dev into a candidate by a merge, not a rebase. The
   hand-over posts misses for the gates the pushed range selects, so the last commit pushed must
   touch what the wanted gate selects.

   The watcher's bytecode directory is made under the temporary directory. The start check
   refuses it if any directory above it holds a `.git` or is writable by others without the
   sticky bit. The refusal row does not yet say which condition failed.
4. **Agent.** Declare the process to the device supervisor. Build the `PATH` value as J, then
   each entry of this session's `PATH` that starts with `/`, joined with `:`. Leave out every
   relative or empty entry: the watcher drops those and prints a line saying so.
   `epr device run epr --name carry-watch --restart transient
   --env PATH=<that value> --env RUSTUP_HOME=<rustup home> --env CARGO_HOME=<cargo home>
   -- flow carry watch --grant <G> --code-root <R>`.
   Give RUSTUP_HOME and CARGO_HOME as this device's layout has them (on Ethosengine
   `/opt/rust/rustup` and `/opt/rust/cargo`; `echo $RUSTUP_HOME $CARGO_HOME` in a session shows
   them). The supervisor passes neither on its own, and without them rustup looks in
   `~/.rustup`, finds no default toolchain, and the carried gate keys a different closure from
   the lander's; attempt 1 on 2026-12-05 ran a green 1110 s gate whose stage was then declined
   for exactly that. `RUSTUP_TOOLCHAIN` does not help here: the watcher's scrub drops it.
   Do not pass `--ready-line`. It adds a second readiness rung, a check that the running
   executable is the launched epr, and the watch verb execs python, so ark marks the watcher
   `readiness_failed` and kills it about 5 s after its ready line (backlog row 219). Each such
   kill also counts as one abnormal exit (row 220). Without `--ready-line` the supervisor
   watches only for death and restart, and the watcher keeps its own bound.
   The declaration is read only when the supervisor reloads: after `epr device run`, run
   `epr device supervise`, which stops the running ark and starts one at the new manifest
   (`epr device supervise --status` reads `STALE` until then). The reload restarts the peer
   process too.
   `--restart transient` asks the supervisor to restart the process when it exits non-zero and to
   leave it stopped when it exits 0.
5. **Agent.** Read the first start: `epr device supervise --status` says whether the supervisor
   is running and names its log file, `ark.log`. That log holds only the supervisor's state
   rows; the watcher's own lines are in
   `<S>/.eprfs/status/ark/device/ark/logs/carry-watch.stdout.log` (and `.stderr.log`). On
   2026-12-05 a healthy first pass printed `pass E=<dev> trusted=<R>/.worktrees/exec-root-carry-watch`,
   then `grant verified: <G> … until=<time>`. Enrolment
   worked when the log holds `ready under grant <G>` and, after it, no line from the table below
   whose Exit column holds a number. Then make the measurements the last section lists, and
   report them and the watcher's lines to the steward. If something the table expects does not
   happen (for example no restart after exit 4), change nothing: stop the watcher and report.
   A watcher from before the line-buffering repair of 2026-12-04 flushes only its ready line. Its
   other lines reach the log when its buffer fills or when it exits, so with that watcher a log
   that is quiet after the ready line does not show that no pass ran. Setting `PYTHONUNBUFFERED`
   does not change it: `epr flow carry watch` hands the watcher only `HOME`, `PATH`,
   `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_TARGET_POOL_ROOT` and the `XDG_` variables. The repaired
   watcher writes each line as it prints it. The defect was found in the same trial.
6. **Agent.** Make the session that will answer proposals able to answer. The watcher sends its
   proposal as a berth note to the agent sessions moored on this device, and counts a reply
   only from a session that holds an actor claim. Run
   `epr flow carry answerer --session <that session> --json`: it must print `"eligible":true`.
   When it prints `"eligible":false` with the reason `no-actor-claim`, run
   `epr actor claim --as agent:carrier@<that session's model>` in that session and check again. In the first trial the carrier's session checked the proposal and replied
   `carry-ack #<n>` inside the window, the reply was not counted for this reason, and the
   watcher declined the miss as `unanswered`. A declined miss is not proposed again under the
   same grant: the lander has to post the misses again, as a new intent.

A grant ends after at most 24 hours. The watcher then stops by itself. To carry again, stop the
old declaration with the command below, then repeat steps 3 and 4 with a new grant; steps 1 and
2 are done once. Whether a second `epr device run` under the same name replaces the first
without that stop has not been tried.

To stop the watcher (agent, when the steward asks): `epr device run epr --name carry-watch --stop`.

## What the watcher prints and what each exit means

On every start, in order: it takes the carrier lock (another watcher holds it: exit 3), reads its
count of abnormal exits, verifies the grant, checks R, prints `ready under grant <G>`, then
fetches and fast-forwards R, removes its own leftovers, and begins its passes. The "expected"
column is what the supervisor should then do under `--restart transient`.

| Line (start of) | Exit | Meaning | Expected, and who acts |
|---|---|---|---|
| `grant <G> refused (<kind>); not ready` | 0 | The grant is expired, revoked or malformed, or the value given is not a grant commitment (for example the clause identifier). | Stays stopped. Agent checks the value with `epr flow carry verify-grant <G>`; if it is the right one, the steward gives a new grant (steps 3 and 4). |
| `grant <G> unreadable at start; not ready` | 1 | The device could not read the grant. | Restarted. |
| `code root not fast-forwarded: <why>` | 0 | R failed a check, or cannot be moved forward: it has changes, an operation in progress, or commits that dev does not have. | Stays stopped. Agent fixes R, or removes it and repeats step 1. |
| `code root <R> identity unreadable` | 1 | A read error, not a refusal. | Restarted. |
| `no execution root at start: <why>` | none | The start-up fetch failed or timed out. The watcher goes on with the code it has. | Nothing to do. |
| `the watcher's own bytes on disk differ` or `dev is at …, the code root at …; exiting 4` | 4 | Dev has new code. | Restarted; the new start fast-forwards R. Not an abnormal exit. |
| `an earlier start left <file>` | none | The previous start died without ending in order. Counted as one abnormal exit. | Nothing to do. |
| `stopped: <n> consecutive abnormal exits after ready` | 0 | Three abnormal exits in a row, with no clean pass between them. Supervisor kills count too: on 2026-12-05 two readiness kills and one start after them reached the bound (row 220). The watcher stops itself with exit 0 so that it is not restarted again. | Stays stopped. Agent reads the cause in the log above the line, tells the steward, and on the steward's word removes the two files the line names (the watcher is already stopped), then declares again as in step 4. |
| `abnormal-exit count <file> is unreadable …` | 0 | The count cannot be trusted and is read as the bound reached. | As the row above. |
| `start record <file> could not be removed` | unchanged | The next start will count it as one abnormal exit. | Agent removes the file the line names. |

The two files are in the status directory: `held-tool-watch.carry.abnormal` holds the count, and
`held-tool-watch.carry.running` is written at the ready line and removed at every orderly end. A
stop from the supervisor is an orderly end and is not counted. A clean pass, one that read dev and
ended without an abnormal exit, sets the count back to nothing by itself; the files are removed
by hand only after the watcher has stopped at the bound.

Failures before the ready line are not counted by the watcher. Bounding those is the
supervisor's.

## What the first run must show

Measured on Ethosengine on 2026-12-05, then the open ones. Report each with the supervisor's own lines.

- The ready line: with `--ready-line` the supervisor saw it and then killed the watcher on its
  identity rung (row 219); the declaration no longer uses it.
- That an exit 0 before the ready line (a refused grant) leaves the process stopped.
- That exit 4 leads to a restart, and that the restarted watcher fast-forwards R. Seen: R moved
  `afa23ad7ca` to `a599c680e1`, the watcher printed `the watcher's own bytes on disk differ …;
  exiting 4`, and the supervisor restarted it.
- That a non-zero exit before the ready line is restarted a bounded number of times.
- That a stop from the supervisor leaves no `held-tool-watch.carry.running` behind. A
  readiness kill did leave it, and the next start counted it (row 220).

## Accepted residuals

The orchestrator accepted these as built, in the sixth ruling on the C3 commitment (2026-12-04).
A signal in the instants between creating the start record and marking it, or while a real
start-up error is being counted, can cost one false or one missed abnormal count. A status
directory that fails twice in a row, on removing the record and on restoring the count, raises
the count on each start until the watcher stops and names both files. A hard kill is recognised by
the record it leaves; that was tested by leaving the record, not by killing a process.

The orchestrator ruled on 2026-12-06, under the steward's delegation, that a verdict naming no
carry claim stays refused when a carrier record exists for the same device, project, closure and
commit. Admitting it as the device's own would let a carried run drop its claim to escape the
carrier checks. The refusal is `carrier-record-mismatch`, with the check `the verdict names its
carry claim (it names none, and a carrier record for this closure exists, so it is not admitted
as an ordinary run either)`. So on a carrier, an ordinary gate run of a closure it has already
carried is not reused as its own. Under `GATE_CARRY_ADMIT=on-own`, which enforces the answer for
this device's own greens, the gate runs that closure again. This costs one rerun, rarely, and
fails closed.
