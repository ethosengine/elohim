---
id: "backlog-brit-ci-and-workspace-limits-found-in-sprint-3"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "brit CI and workspace limits met during brit sprint 3: cross-platform blind spots, first-push style red, cargo pool eviction, and smaller items"
slug: "brit-ci-and-workspace-limits-found-in-sprint-3"
written: "2026-11-19"
author: "claude-opus-5-5 (brit sprint 3, session 0e0924d5, steward of record human:matthew)"
status: "backlog"
priority: "medium"
relatedNodeIds: []
tags: [brit, ci, cross-platform, cargo-pool, attribution, constraint]
cites:
  - genesis/agentic/pool-policy.json
  - genesis/data/timeline/backlog/brit-sprint-3-handoff-2026-11-19.md
---

# brit CI and workspace limits found in sprint 3

Each item below was met during brit sprint 3 (integration branch `sprint3/integrate`, pushed as
`run-ci/sprint3-integrate`).

## (a) Breaks the device's local lanes do not show: cross-platform and documentation

No non-Linux Rust target is installed on the device, so two compile breaks reached CI or were caught
only by a manual audit:

- a Unix-only permissions API in a new test (four Windows jobs red on run 44477093766);
- a function the lock lane called that the non-Linux stub defined but did not export (gitoxide-core
  would not have compiled on macOS or Windows).

A third class, the `small`/doc lint legs, caught dead code and private intra-doc links that the
default build never shows.

Two more classes were met later in the sprint:

- **Runtime differences on Windows that compile fine:** command-string splitting of paths (a test
  helper formatted a Windows path into a command string that `gix_testtools::git` splits, and the
  splitting ate the backslashes); a dependency's platform-dependent default (`globset` makes a
  backslash an escape on Unix and a path separator on Windows); and Git for Windows refusing to stage
  a path containing a backslash, found by reading before the push and gated. CI run 44481834878 showed
  four such test failures on both Windows runners, all from the build-inputs lane.
- **The documentation legs:** `just doc` builds with warnings denied and is part of the required
  `lint` job. Lane-level verification never ran it, and a public doc comment linking to an item in a
  private module broke it (caught at integration).

## (b) The first push of a new `run-ci/**` branch always fails brit-rust-style

`scripts/ci/rust-style-ci.sh` (brit repository) falls back to `origin/main` when the event has no
`before` id, and reports UNMEASURED when main is not an ancestor.

## (c) Journey snapshots and variants

A bash journey snapshot changed because a global option adds `[OPTIONS]` to subcommand usage lines.
The four journey variants (small, pure, async, max) are not all run by any local lane.

## (d) cargo-deny-advisories is red on main too

RUSTSEC-2026-0543 (chrono unmaintained) and a libz-sys heap overflow advisory. The job is not among
the jobs `Tests pass` requires.

## (e) The shared cargo pool evicts live lanes

The shared cargo pool is capped at 150 GB (`genesis/agentic/pool-policy.json`), and a hook allows one
cargo build at a time. Six parallel lanes pushed the pool to 157 GB, and its enforcement evicted live
lanes' build caches (twice for some), forcing cold rebuilds. A subagent pinned its slot against policy,
and the pin was removed. Practical width on this device is about four build lanes.

Build caches placed in session scratch sit on the same volume as the pool, and so sidestep its cap.
One lane did this (about 11 GB, removed).

## (f) Attribution UNMEASURED on every brit commit

After `epr setup` in the brit clone, every commit prints "Brit attribution UNMEASURED: EPR lookup failed
or timed out (requires session commit-trailers --json)". The hook never blocks. Trailers were written
by hand.

## (g) A tracked advisory file

`.claude/data/epr-meta-advice.json` was tracked in brit by accident (upstream merge `e8ec5252b8`). It is
untracked and ignored on the integration branch.

## (h) A journey test that reads the enclosing monorepo

`tests/cli-journey` `rakia.rs::fingerprint_emits_64_char_blake3_hex` reads the enclosing monorepo, and
fails on a host where that checkout is foreign-owned and over the reduced-trust pack cap (see
`brit-declared-trust-and-reduced-trust-pack-cap.md`).

## (i) An intermittent failure, seen once

`memory_object_store::explicit_limit_streams_sixty_four_mib_ofs_and_ref_deltas`: "At least one object
couldn't be looked up even though it must exist". Seen once and not reproduced in five reruns.

## (j) The main checkout's local `dev` diverged from origin/dev

On ethosengine, merge base `e239f3393`; local-only commits `a807b7ff6` and `5d53c7ac8`. Reported to the
steward, untouched.

## (k) Agents stall silently

On 2026-11-19:

- two reviewers sat 3 h and 2 h on one shell command each that never started: no process, held for an
  approval with nobody present;
- a scout waited five hours on an unbounded `while kill -0 <pid>`;
- a retired integrator left nine wait loops of the form `until ! pgrep -f '<script>'`, each matching
  its own command line;
- the coordinating session itself was held about two hours on an edit outside the working directory;
- a sibling session on shem had the same, with a builder stalled four hours.

Triggers: the suspects first listed were a long compound shell with a function definition, `source`,
`chown -R`, or files written outside the session scratch directory. Corrected: all three subagent calls
that hung on 2026-11-19 defined a shell function inline in the Bash command; that is the one pattern
common to all three. The coordinator's own two-hour hold was an edit outside the working directory.

Detected only when the sibling reported its own. What worked: compare each agent's transcript mtime
with the clock, list the session's child processes, stop the held agent and message it (it resumes
with its context).

## (l) Orphaned hook shells and scratch directories after journey runs

After journey runs, eight orphaned hook shells (pre-commit, pre-push, pre-receive under
git-receive-pack) from the `mutation_lock` journeys were still polling, some six hours old, cwd
deleted, confirmed by their environment. A test-hygiene item for the lock follow-up. Thirteen leftover
`/tmp/.brit-checkout-*` directories were on the host (see `brit-rebase-cost-gitlinks-and-stranding.md`).

## (m) Pool arithmetic

Almost everything evictable in the 150 GB pool was this sprint's. The integration slot held 26 GB of
incremental-compilation cache; with `CARGO_INCREMENTAL=0` a lane slot is 3–5 GB where it was about 10.
Another session's landing gate grew its own family to 57 GB at the same time. The pool reached 153 GB
once and was trimmed by hand. See also (e).

## (n) A lane that changes the error layout must run the bash journeys

Eight snapshots went stale, and only the integrator's run found them (updated in `e2b94f2da7`).

## (o) A path-rendering unit test failed on Windows after the journeys were gated

A unit test of path rendering failed on Windows after the journeys for the same cause had been gated,
costing one CI run (run 44528984349, `relative_paths_match_git`).

## (p) Destructive removals must use literal paths

A destructive removal written with shell variables is refused by the harness's safety check and must
use literal paths.

## (q) This host runs as root

Tests that stage unreadable paths with chmod, or guard themselves on uid 0 / EPERM, never exercise
their claim here, and CI's runners are not root. The test
`brit-cli::repository_slots::an_unreadable_alternate_pack_directory_does_not_fail_the_open` skipped
through its author's run, three review passes and the integrator's verification, then failed on
non-root Linux in run 44544779620 (see `brit-declared-trust-and-reduced-trust-pack-cap.md`).

A non-root leg works on this host: `setpriv --reuid=65534 --regid=65534 --clear-groups <built test
binary>` with `TMPDIR=/tmp`, a throwaway HOME and `GIT_CONFIG_NOSYSTEM=1` (`/etc/gitconfig` is 0640
root:1234). Run it twice: with a plain HOME, and with a HOME holding `[safe] directory = *`. Session
scratch under `/tmp/claude-0` is not reachable by that user. On the final integration head the two HOMEs (plain, and one with
`[safe] directory = *`) gave identical results over 123 binaries.

The converse gap: CI never exercises REAL foreign ownership. `foreign_owned.rs` is all `#[ignore]`
(it needs root to chown), and `full_to_reduced_discovery_sizes_slots_from_the_indexes_present` and the
safe.directory promotion fingerprint test skip their foreign-ownership portion on EPERM, so on non-root
CI they pass without asserting it. Only a root container runs them.

In the monorepo, the same non-root leg run for `feat/ark-declared-trust` (uid 65534, both HOME modes)
passed every test of that branch, and found failures that are not the branch's: 19–22 other epr-cli
tests fail unprivileged. Causes: git children that lose `GIT_CONFIG_NOSYSTEM` and meet the unreadable
`/etc/gitconfig`; `epr peer serve --check` reading the real bin-store rather than a test home; three are
cured by `safe.directory = *`. ark's root-only cross-uid test hard-codes uid 65534, so it cannot work
when run as that user.

## (r) An aggregate job must allow-list

brit's deny-list aggregate `Tests pass` failed only on `failure`, `cancelled` and `skipped`, and passed
on an `abandoned` result (a matrix leg that never got a runner). Cause, evidence and the allow-list
fix: the handoff entry's "Evidence behind the steward's items", "A brit pin must name a commit whose own CI run included the
aggregate fix" (`brit-sprint-3-handoff-2026-11-19.md`).

## (s) macOS runners abandoned

macOS legs were abandoned on runs 44544779620 and 44567300304 (from about 14:30Z on 2026-11-19). On
run 44575030094 (head `1bf96648cb`) the macOS leg got a runner and passed, the first macOS result
since `9945331577`. On run 44583007601 (head `080f305797`) it was cancelled without a runner on all
three attempts, so that head has no macOS result. On run 44635383858 (head `99227182ad`) it got a
runner and passed. Results per run: the handoff entry's push table.

## (t) An unbounded background follower holds its parent

An agent's unbounded background follower (`tail -f <file> | grep …`) keeps its parent reporting
"waiting on background work" indefinitely. Bound every follower with `timeout`, or use bounded reads.

## (u) A verification that needs a local-only edit is not repeatable across agents

The bash journeys' git:// sections need a git-daemon this host lacks; earlier integrators skipped them
with a local-only edit to `tests/helpers.sh` (handoff runbook §4). For the readonly-shem merge the
session's automatic permission check refused that edit, so three of four variants ran only up to their
first git:// section. Proposal, not done: a tracked skip in `tests/helpers.sh`, switched by an
environment variable, in place of the local edit.

## (v) A CI tool install can fail a required job

On run 44583007601 `test-journey` failed in its `extractions/setup-just` step ("Server Error"), before
any journey ran. Under the allow-list aggregate that fails `Tests pass` for the head. A re-run of the
failed jobs (attempt 2) ran it green.

## (w) A lane's verification and its reviews must run every journey CI runs

Four independent reviews of the rebase recovery lane passed, and none ran CI's memory step
(ci.yml:480). The integration pass found `tests/cli-journey/tests/memory_replay.rs`, a file neither
side touched, red: 8 passed / 1 ignored before the merge, 2 passed / 6 failed after (details:
`brit-rebase-cost-gitlinks-and-stranding.md`, Phase 4g). A lane's own verification and each review of
it must run every journey CI runs, the memory step included.

The same lane showed the converse limit of fixture-led review. The four reviews that passed each
checked the lane against fixtures. The fifth and sixth reviews were asked to search the limits (the
smallest admitting and completing scratch limit of each shape, and the shapes between them) rather
than to run fixtures, and each found must-fix shapes the earlier four had not: an edit-and-amend and a
diff3 conflict refused after admission (fifth), and an ordinary three-edit rebase refused at the real
1 GiB limit (sixth). A review of a resource bound must be asked to search for the bound, not to
confirm fixtures.

## (x) A margin measured against path- or nonce-bearing records needs asserted slack

Round 6 of the recovery lane pinned its own margin in a test,
`public_edit_stop_child_records_fit_their_allowance` (child records 9.37 and 9.62 times the state
image against an allowance of 10). An independent verification run of that test failed, as root and as
uid 65534, at 10.22 state images on a fixture under a longer path. Margins measured against record
sizes that carry a path or a nonce move with the path and the nonce; the slack has to be part of the
test's assertion (measured over the longest path the test may run under), not left to the distance
between the measured value and the allowance. Details: `brit-rebase-cost-gitlinks-and-stranding.md`,
sixth review.

## (y) Times written ahead of the clock

The coordinator wrote times into this sprint's record that were ahead of the clock three times before
it began reading the clock (`date -u`) before writing any time. A time in this record is one read from
the clock, a log or an API at the moment of writing, or one given by whoever observed it.

## (z) `brit fetch` writes packs other uids cannot read, and no reverse index

Found after the sprint, on 2026-12-06; owner: the brit lane, with the hand-over owed by the gate
carry orchestrator. Measured on one device (Ethosengine) at 18:26Z, brit 0.3.20 against git 2.52.0,
umask 022, as root: two fresh repositories, one commit in the source. `brit fetch` into the
destination writes the pack and its index with mode 0600 and writes no `.rev` file; the same fetch
with stock git (`fetch.unpackLimit=1`) writes `.pack`, `.idx` and `.rev`, all 0444. So a pack brit
fetched cannot be read by any other uid (the gate's stage guest is uid 65534), and unlike stock
git's it stays writable. On that device's main checkout one fetch left two packs at 0600, one at
0400 and one at 0444. Would close it: match stock git's modes and write the reverse index.
