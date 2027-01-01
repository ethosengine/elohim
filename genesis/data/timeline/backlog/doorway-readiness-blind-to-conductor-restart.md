---
id: "backlog-doorway-readiness-blind-to-conductor-restart"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Doorway readiness is blind to a conductor restart"
slug: "doorway-readiness-blind-to-conductor-restart"
written: "2026-11-08"
author: "claude (re-genesis 1 overnight shift, operator-directed)"
status: "refined"
priority: "high"
relatedNodeIds:
  - "genesis/a2o/features/dataplane/app-delivery-refuses-fast.feature"
  - "genesis/docs/superpowers/sprints/2026-11-05-regenesis-1/regression-classes.md"
tags: [doorway, readiness, health, conductor, boot-snapshot, push-delivers-within-budget]
shift_objective: |
  Make doorway /health/serving report a conductor that is restarting or gone as not ready,
  so the fleet write-readiness probe sees the window a conductor restart opens. Today the
  conductor-presence test is `rolesDiscovered = state.zome_configs.len()`
  (doorway/doorway-service/src/routes/health.rs ~596), a count filled at first discovery that a
  conductor restart does not empty. Done when station 2 of
  genesis/a2o/features/dataplane/app-delivery-refuses-fast.feature ("restarting every conductor
  opens a window the probe names, and the window closes on its own") passes on the household,
  with the probe answering cell-not-running or catching-up at least once during the restart.
---

# Doorway readiness is blind to a conductor restart

## What happens

The fleet write-readiness probe (`scripts/ci/fleet-write-readiness.sh`) asks each doorway's
`/health/serving` whether it can take a write. The doorway's answer counts the conductor as
present when `rolesDiscovered > 0`, and `rolesDiscovered` is the size of `state.zome_configs`, the
role map discovery fills when the doorway first reaches its conductor. Nothing visible empties that
map when the conductor restarts. So once a doorway has discovered its roles, `/health/serving` keeps
answering ready while its conductor is down and coming back.

## How it was found

Re-genesis 1, overnight 2026-11-08. The late-bind storage fix needed a household serving receipt
from `app-delivery-refuses-fast.feature`. Stations 1, 3 and 4 passed twice; station 2 failed both
times identically: the sampler asked every 3 s and got 3 answers, all ready, across a restart the
household finished in about 10 s. Shem pointed out that a 10 s window sampled every 3 s should yield
at least two not-ready answers if the probe looked at the conductor at all; the source confirms the
count above. On alpha after matthew's storage restart, `/health/serving` reported `rolesDiscovered`
5 as before.

The story is right and the signal is wrong. It is the third instance this sprint of one class —
a dependency's state captured once and treated as live — after storage's release adoption and
binding mint (fixed by lazy acquisition through the client registry). See
`regression-classes.md` class 7.

## Why it matters

A deploy that consults the probe during a conductor restart is told the fleet is ready and writes
into a window where it is not, which is exactly what the probe exists to prevent. The station-2
receipt stays red until this is fixed, so any change to a refuses-fast serving path has to be
admitted by an operator bypass.

## Readiness notes

- **Shape of the fix:** derive conductor presence from live state rather than a discovery-time
  count — the worker pool's connection state, or the app-socket liveness the doorway already
  tracks for `/health` (`conductor_is_connected(workers_live, roles_discovered)` in the same file
  takes `workers_live`; `/health/serving` does not consult it). Keep a read replica
  (`--projection-writer=false`) reporting "not observed here".
- **Proof:** station 2 on the household (`just test mesh features/dataplane/app-delivery-refuses-fast.feature`),
  then a doorway unit test that a dropped worker pool flips `/health/serving` to not ready.
- **Area knowledge:** `doorway/doorway-service/src/routes/health.rs` (`serving_check`, ~913-928;
  the `conductor_blind` branch was added 2026-08-21 for the boot-before-conductor case and covers
  only the empty map).

## Outcome (2026-12-22)

`/health/serving` now also reads the live app pool and reports it as `conductorConnected`; `false`
is a 503, and the probe names it `cell-not-running`. The pool's count also emptied at one idle
worker per second, because the workers took turns; each now re-checks on its own second. Doorway
test: `serving_probe_follows_the_conductor_down_and_back`. Household: station 2 answered not-ready
four times in a row from both doorways and closed on its own, 4 of 4 scenarios
(`sprint-report-household-20261222T224237Z-81f670f2`).

Left as they are, found in the review of the fix:

- **A conductor that hangs with its sockets open still reads as connected.** Nothing pings it, and
  authentication counts half a second of silence as success. The cure is a periodic request with a
  deadline, over the same session.
- **A busy worker cannot update the count.** No request goes through the default app pool today. If
  one ever does, a request taken just after a crash holds the count above zero for up to 30 s.
- **The pool is not the write path.** A deploy's content write is forwarded to storage, which uses its
  own conductor session; `storageServing` in the same answer covers that one. `conductorConnected`
  covers what the doorway itself asks its conductor. The readiness probe refuses on either, so a
  doorway that lost only its own sessions holds a deploy that storage could have taken.
- **`/health` and the status page can disagree with the probe.** With `DEV_MODE` on, as on both alpha
  writers, they can report the conductor connected beside `0/4 workers`.
- **A request whose caller has given up can still be sent.** A request that is still waiting for a
  worker is dropped (below). One a worker has already taken is not: the caller's cancellation does not
  reach the connection's own queue, and it gets its full time again there. One already sent may take
  effect in any case and needs idempotency or an explicit "outcome unknown".
- **An answer can reach the wrong caller.** The proxy passes each caller's own request id through, and
  a timed-out request keeps its place in the pending map, so a second caller that uses the same id on
  the same connection can be handed the first one's late answer. Older than this change, found by
  reading. The cure is ids owned by the connection, with the caller's id put back on delivery. **It
  must come before the item above:** giving a request one deadline frees its worker sooner and widens
  this window, which is why that repair was tried here and taken out again.
- **A failed token request also starts the 30 s interval.** One request tries for about 12 s by itself; a
  conductor that comes up later than that waits for the next one, near 31 s after the start. Counting
  only successful requests cures it, since the reconnect ladder already spaces the failures.
- **Nothing in the answer proves that a conductor call succeeds.** `conductorConnected` is an open,
  authenticated session, and storage's own serving answer accepts "unknown" and is judged over five
  roles, not the one a write needs. The cure is one design for both: storage makes a small read-only
  call on the role that takes the write (`services/cell_probe.rs` has one), keeps the time of the last
  success, and lets it expire; the write answer rests on that, and the pool is shown as diagnosis.
- **One storage timeout can leave a quiet doorway not-ready.** The breaker's error streak is cleared
  only by ordinary traffic: the serving probe does not touch the breaker and the recovery pass skips a
  closed circuit. Older than this change, found by reading. The cure is to let the recovery pass cover
  a closed circuit with a streak, or to let the streak expire.

A second review by another model (GPT-6.3 Astra, 2026-12-22) called the first version not sound.
Repaired from it, each with a test that failed first: a session opened before its first token was
minted no longer counts as connected; a connection attempt now has a deadline (10 s), so a peer that
accepts and never answers cannot stop the reconnect loop; a request whose caller gave up while
it still waited for a worker is dropped, where it used to run once the conductor returned; and a pool dropped while disconnected
ends its workers. The staging, staging-read and prod doorway manifests dialled port 4445 on a
Service that no longer has it, and now name the `-conductor` Service, as alpha does.

Two more reviews by the same model (2026-12-23) read the repaired version. Two further points were
repaired, each with a test that failed first. A connection owed its first token opened a socket without
it and asked again only when that socket closed, which a conductor may never do; it now asks for the
token first and opens nothing without one. After a restart refused the old token, a fresh one waited
out the whole reconnect step, up to 30 s; it is now tried at once. The last review found both closed.
The list above is what remains. This change makes none of it worse, with one deliberate exception: a
doorway that lost only its own sessions now says so.

## Evidence, 2026-12-31: `/health` read healthy while new accounts were refused

matthew's conductor on alpha appears to have restarted by itself at about 00:01Z and answered again at about 00:12Z (read from outside; the
restart itself was not confirmed). New accounts were refused in that time. The doorway's `/health` said healthy with 7 of 7 pools throughout.

Not known: why the conductor stopped, and which doorway build was serving, so whether the repairs of 2026-12-23 were in it.
