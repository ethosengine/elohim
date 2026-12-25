---
title: One baseline — the sprint's stations
id: one-baseline-plan
status: active
class: process-meta
date: 2026-11-19
steward: human:matthew
serves: [workspace-device-arrival, push-gate-pays-once]
cites:
  - "one-baseline-journal | the sprint journal whose definition of done and lanes this plan restates as stations | sha256:941a55543b453bd1 | path: genesis/docs/superpowers/sprints/2026-11-19-one-baseline/journal.md"
  - "native-throughput-journal | the closed sprint whose failed first line and open rows this sprint inherits | sha256:5aad581969ae3e02 | path: genesis/docs/superpowers/sprints/2026-11-17-native-throughput/journal.md"
  - genesis/data/timeline/backlog/steward-device-arrival-open-items.md
  - "native-dev-tooling-over-peers-plan | the epic's plan, whose section 8 carries the stations for the spec's tracks and joins | sha256:9819a12783a9f52f | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
---

# One baseline — the sprint's stations

The one-baseline sprint keeps its definition of done, lanes and rulings in its journal, and the
rows it inherited in the `steward-device-arrival-open-items` backlog. `epr flow project` reads
neither: it mints from `- [ ]` stations in documents under `plans/` and `specs/`. This file
restates each definition-of-done line, each lane and each inherited open row as one station, and
adds nothing to them. The journal stays the record of what happened. A station here is only the
claimable form of a line there.

Written on 2026-11-19 from the journal at dev b9ec59330 by shem session d9c6be9b, at the sprint
orchestrator's request. Nothing in it was re-measured; each State line repeats the journal or the
backlog.

Gap ids are positional. New stations are appended at the end; stations are ticked, not reordered
or removed. A tick is the sprint's claim that a line is met, and still awaits verification.

## Definition of done

- [ ] **DoD-1 — one device's release is the other's: two consecutive `dev` landings from ethosengine are followed on shem with `EPR_FOLLOW_SIBLING=1` and no local build, and the daemon restarts on the drawn bytes and serves** (serves workspace-device-arrival)

State: the experiment passed before anything landed. `epr` built on ethosengine with
`-march=x86-64` was fetched on shem in 4.4 s, ring's 13 C files all carry that flag, and it ran
as shem's peer daemon for 75 s. Two consecutive landings have not been drawn yet.

State, 2026-12-22: the line above is history. The journal records two consecutive ethosengine
landings, `b950d74b1` and `b077336ca`, drawn on shem on 2026-11-19 and 2026-11-20 with nothing
compiled there (22.8 s and 19.0 s). For those two the daemon was restarted by one typed command;
since `fcf1f3137` and `aeada1196` a follow restarts it when the following session holds the lease.
Not re-measured on 2026-12-22.

- [ ] **DoD-2 — a release nobody measured is refused before it is fetched: a sibling release without the `env:isa-c` marker is refused as unmeasured with zero bytes fetched, and the device builds its own** (serves workspace-device-arrival)

State: waits on lanes L2a and L2b.

State, 2026-12-22: no longer waiting. The journal records the line met on 2026-11-19: on shem's
store at `71069b1f5` an unmarked sibling release was refused as `unmeasured-requirement` with no
byte fetched, and shem built its own in 1,924 s. L2a and L2b have both landed since.

- [ ] **DoD-3 — a landing pays less: the orchestrator gate's wall on a docs-only landing is measured before and after on both devices, with the two slowest test files no longer paid in full on every landing** (serves push-gate-pays-once)

State: waits on lane T1.

State, 2026-12-22: not met. Shem has a like-for-like pair for the suite's wall, 270.6 s to 188.1 s.
Ethosengine's figures (153 to 188 s before, 198 s then 133 s after) have L1's new test files in
between, so they are not like for like, and one device of two is measured. A docs-only landing
does not select the orchestrator gates since E11, so the line as worded measures nothing; the
journal restates it and no ruling accepts the restatement. The suite has also grown: the closing
journal entry has December's seconds.

- [ ] **DoD-4 — the orchestrator suite keys on what it reads, soundly: the named half runs in a view holding only its declared reads, reuses on a docs-only landing, and `just gate orchestrator` still runs every test file** (serves push-gate-pays-once)

State: waits on the rework of `self/nt-e11`.

State, 2026-12-22: the rework landed as `0fd724eb2` on 2026-11-19, with a fix for the second
device in `00dd77dfb`, and both devices ran it green. The line is not met as worded: three limits
stand, as the journal's closing entry says. Ten test files are listed
in `suite-reads.json` `notInSuite` as run by no gate, so "every test file" means every file the
suite lists. Nothing confines a test to the view, so an absolute path still reaches the checkout
(`suite-run.mjs`, "Known limits"). And the reuse was measured on docs-only commits and not on a
docs-only landing, which selects neither half.

- [ ] **DoD-5 — the sessions do not collide: every landing that touches `genesis/orchestrator`, `elohim/eprfs` or `elohim/ark` is announced one line ahead, and no landing dispatches Edge by accident** (serves devices-share-one-berth)

State: one near miss is recorded. The brit session's branch that moved a reader into
`elohim-device-runtime` selected `elohim-edge`; it ran the dispatch walker, saw it, and is
rebuilding the change with nothing under device-runtime.

State, 2026-12-22: the half about Edge is held by a check. `fleet-roll` landed as `0f48e02fb` and
`pool-policy.json` `fleet_roll_guard.mode` is `refuse`. The half about announcing every landing
has no count in the journal, so it is not established.

- [ ] **DoD-6 — the record is current: the journal, backlog rows 28 to 30, and one delta line in each habit atom the sprint moves** (serves push-gate-pays-once)

State, 2026-12-22: rows 28, 29 and 30 carry a delta of this date checked against code at
`6a4374f0c`, and the journal has a closing entry with the state of all six lines. The three
habit atoms the sprint moved carry a delta of this date: push-gate-pays-once,
devices-share-one-berth and workspace-device-arrival.

## Lanes

- [x] **E12-b — the gate's environment-key pattern is widened, and `pool-lib.sh` is keyed for every cargo gate** (serves push-gate-pays-once)

State: landed at dccd7a963 ("row 28, the slot library every cargo gate sources is in every
gate's key"). Owner: ethosengine a222db7c.

- [ ] **L1 — the per-triple record, the gate's exported flag, the seconds check, a producer that withholds an unmeasured offer, the pin test, and cc at 1.11.1 or later in the eprfs lock** (serves workspace-device-arrival)

State: owner ethosengine a222db7c. Ruled with the experiment: L1 records the C flags as inputs
only and does not declare a target at put.

State, 2026-12-22: landed at `71069b1f5` on 2026-11-19. `elohim/eprfs/Cargo.lock` holds cc 1.11.1
and `pool-policy.json` `declared_targets` holds the record.

- [ ] **L2a — the producer side in `epr-cli`: the C variables are recorded, put checks them, and the `env:isa-c` marker is written only after the checks pass** (serves workspace-device-arrival)

State: owner ethosengine a222db7c. `describe` swallowing the argument after
`--target-cflags=...` is a bug for this lane.

State, 2026-12-22: landed as `b950d74b1` on 2026-11-19 and hardened in `b077336ca` on 2026-11-20.
The first real Produce records with the marker came from the first of these.

- [ ] **L2b — the receiver side in `epr-cli`: the marker rule before fetch, the bundled-C exercise before ingest and before current, the explicit-CID routes, and the honest-draw story** (serves workspace-device-arrival)

State: owner shem (builder). Contract with L2a: the slot is `env:isa-c`, its value is the
declared isa string (`x86-64` for `x86_64-unknown-linux-gnu`), and a triple with no record
writes none.

State, 2026-12-22: landed at `71069b1f5`, in one push with L1. The bin store's own judge (held
releases, pins, bootstrap) is outside this lane and still open: backlog row 29.

- [ ] **T1 — the orchestrator suite's slowest test files are no longer paid in full on every landing, with their proof preserved** (serves push-gate-pays-once)

State: owner shem (builder).

State, 2026-12-22: the files that were slowest on 2026-11-19 were cut and landed (`61ebe79d`,
review fixes `c269111c`, `dfd108f1`), 270.6 s to 188.1 s on shem. The suite has grown since and
its slowest files today are different ones, paid in full whenever their half runs. A lane is
working on those; nothing it has done is counted here.

- [ ] **E11-rework — the named half of the orchestrator suite runs in a view of its declared reads, and the read fence leaves the trust path** (serves push-gate-pays-once)

State: owner ethosengine a222db7c, after L2a.

State, 2026-12-22: shem built it, not ethosengine, and it landed as `0fd724eb2` on 2026-11-19.
The view is `genesis/orchestrator/suite-run.mjs`. No read fence is on dev: that file names it only
as an offline tracer kept on `self/nt-e11`.

- [ ] **Brit-ref-spellings — `rev-parse`, `ls-remote`, `for-each-ref` and a global `-C` are discoverable spellings over verbs brit already has** (serves workspace-device-arrival)

State: owner shem (builder), handed back to brit sprint 3 as patches. The capability exists in
brit 0.2.6 as `revision resolve`, `remote refs` and `-r`; the gap is the spelling.

State, 2026-12-22: the pinned brit is 0.4.4 (`6a4374f0c`). On ethosengine its `rev-parse` with a
global `-C` answered, and `ls-remote --help` and `for-each-ref --help` exit 0.

## Rows left open by the native-throughput sprint

The journal lists these as not in this sprint. They are stations so that they stay claimable.

- [ ] **Row-15 — a device's first `epr` is in a package that one of the person's own devices makes, and the person compares its fingerprint; for a person who has no other device, the second way is the GitHub release, checked against a pin (ruling R5) before either file runs** (serves workspace-device-arrival)

State: held. Three review rounds, each ending FIX FIRST. A fix round for the third is committed
at b629535e0 on `claude/nt-r5-first-epr` (not pushed, not reviewed); whether it is kept is the
steward's call, and the pin commit is his.

2026-12-25: the steward ruled that one of the person's own devices makes the package and the person
compares its fingerprint. Ruling R5's GitHub release, checked against a pin, is the second way. The
held fix round is older than this ruling; read it against the ruling before it is taken up.

- [x] **Row-18 — a delegated worktree gets a pool family of its own at creation, or the gate refuses a slot another live gate owns** (serves push-gate-pays-once)

State: a family record survives a branch rename (5e47f38f0). Every `claude/<name>` worktree
still resolves to the one family `claude`; two gates removed each other's build tree on
2026-11-18.

State, 2026-12-22: the second alternative is on dev. Since `c4ecbcd32` and `0bcc04a40`
(2026-11-26) a gate holds an exclusive lock on its cargo slot for its whole run; another gate waits
for it and exits 73 when the wait ends, recording nothing (`gate-tap.mjs`). A new worktree still
gets no family of its own.

- [x] **Row-20 — every gate writes a verdict with a step fingerprint and a `gate_reuse` entry, or a written reason it cannot** (serves push-gate-pays-once)

State: enrolment is held by ruling on `claude/nt-gate-verdicts` (fbbbe6234): widening the key to
hold the ambient environment does not converge, so the declared envelope is the input.

State, 2026-11-23: written on ethosengine as `b274eb426` (on `landing/f4-ask` as `dd421e0c` and
`aa45fd2b`), not yet on dev. As reported by ethosengine session d6cfb7e1: every non-attested
registry gate is in `gate_reuse.projects` (25) or in `gate_reuse.withheld` (36, one-line reason
each), and `gate-reuse-coverage.test.mjs` holds exactly one of the two; a gate with no key prints
`not recorded — <reason>`, and a withheld gate still computes its key. No reuse decision moved.
The first version failed its own orchestrator gate, because with submodules present the registry
held the attested brit, rakia and sophia gates; attested pins are now outside `gate_reuse`.
Reported: gate-evidence 96 of 96, orchestrator gate green on ethosengine. It touches
`pool-policy.json gate_reuse`, a governance path, so its landing reuses no sibling verdict.

State, 2026-12-22: on dev, as `aa45fd2b` and what it stands on. `gate_reuse` now lists 25 projects
and withholds 37 with a reason each.

- [x] **Row-21 — the hand-over record lists a verdict by closure, with the commit it was minted at** (serves push-gate-pays-once)

State: held with row 20. `handover-record.mjs` reads a build note at the pushed head only.

State, 2026-12-22: no longer so. `closureVerdict` in `handover-record.mjs` looks a verdict up by
closure key, attested at any commit; the note at the head is read only when no key can be computed.

- [ ] **Row-26.3 — the workspace images are pinned by digest and their build records a package list** (serves workspace-device-arrival)

State: the images live in the steward's `che-devworkspaces` repository; no change is prepared.

- [ ] **Row-26.4 — a build links against a declared target floor, so a workspace-built binary can run on the fleet** (serves workspace-device-arrival)

State: the floor is glibc 2.39 against the fleet's 2.36. `sysroot pack` and `put` exist and
nothing consumes them.

- [ ] **Row-28 — a gate verdict is keyed on the reads and variables its own envelope observed, not on a static scan** (serves push-gate-pays-once)

State: E9 declared the real reads the audit missed (1bb6d1c90, widening only), and E12-b keyed
the slot library. The observed-read design is the steward's open decision.

State, 2026-12-22: still open, and still the steward's decision. No gate key is derived from an
observed run. Some of the reads named in 2026-11 are keyed now and some are not: backlog row 28,
delta of this date.

- [ ] **Row-30 — a `berth say` note that did not cross is queued and retried, not dropped** (serves devices-share-one-berth)

State: the write limit is a fixed 5 s (`.claude/hooks/_observation.py`). On a loaded shem six
sends in a row did not reach the channel store. The sender is told; nothing retries.

State, 2026-12-22: "nothing retries" is no longer true. A note's write is tried up to three times
inside an 18 s budget for the whole `berth say` (`e2e4b0d3f`, `e5903145a`, 2026-12-06). Each try is
still cut at 5 s, and a note that fails all of them is still not queued, so the station stays open:
backlog row 30, delta of this date.
