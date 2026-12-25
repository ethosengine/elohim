---
id: "backlog-runtime-shem-edgenode-container-exit-139-chronic"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "The shem-node edgenode containers (susan, eve, gertrude) die with exit 139 (SIGSEGV) several times an hour under seed load — chronic across two storage builds, no Rust panic line, and every genesis run accelerates it"
slug: "runtime-shem-edgenode-container-exit-139-chronic"
written: "2026-08-28"
author: "shift 2026-08-28T03-25-shakeout-landing-perf-trust-hybrid (post-close)"
status: "open"
priority: "high"
jobs: [elohim-edge, elohim-genesis]
tags: [runtime, conductor, shem, sigsegv, restart-churn, measurement]
---

## Measured (Prometheus kube-state + cadvisor, 2026-08-27 → 2026-08-28T14:45Z)

- `kube_pod_container_status_last_terminated_exitcode{container="elohim-node"}` = **139** on susan, eve, gertrude and matthew (reason `Error`, not `OOMKilled`; working sets 13–53 % of limit).
- Restart counters (reset at each pod recreation: edge #1386 ~23:26Z 08-27, the 09:29Z cluster reboot, edge #1388 ~11:50Z 08-28): on **9a207277** 08-27 daytime eve 8→10 · gertrude 15→16 · susan 5→6; 08-27 night eve 1→4 · gertrude 0→4 · susan 1→6; on **6e4fa438** 12:20–14:40Z susan 1→4→10 · eve 1→4 · gertrude 2→4 · matthew 0→1. adam/james/jessica: 0 throughout. So the class predates the 2026-08-28 storage diff (two commits, no `unsafe`/FFI) and lives on the shem-node pods (3 CPU / 3 GiB, CPU-throttled 75–99 % for hours).
- Today's acceleration (susan 9 deaths in 2 h) coincides exactly with genesis #1512/#1513/#1514 (12:38–14:37Z) — three consecutive seed storms dispatched by docs-only pushes (dispatch over-trigger, fixed in the same commit as this entry). Each seed storm = restart churn = the E2E measure reds on doorway unavailability; genesis #1513 (no churn in front of it) measured 2 failures, #1514 (mid-churn) measured 6.
- No `panicked at` in any elohim-node log over the window; the pre-death lines on susan are the HcClient reconnect loop hitting `CellDisabled(imagodei)` on her own conductor plus `attach_app_interface AddrInUse` — a container that is restarting faster than its conductor re-enables its cells. Which process takes the SIGSEGV (storage vs the in-container conductor, jemalloc/kitsune2/tx5 native code) is NOT established — Loki carries no core-dump marker; the kubelet's container exit is the only signal.

## Why it matters

The shem trio is the multi-tenant canvas (`@requires:shem`); a peer that segfaults every 10–15 minutes never finishes a reconcile sweep, so the fleet's `converged=0` plateau has a mechanical floor here, and susan is the fleet's expensive sync edge (`sync-edge-susan-timeouts-per-edge-observability`).

## Next (ordered, first two bounded)

1. Runtime: capture the signal — `RUST_BACKTRACE`/a SIGSEGV handler that logs the faulting thread name (storage) and the conductor's own crash output to stdout so Loki carries it; or `kubectl describe`/`dmesg` on shem by the operator to see which PID faulted.
2. Pipeline: the genesis dispatch over-trigger is fixed (`genesis/build-manifest.json`: `genesis/data/**` → the consumed subdirs; timeline prose no longer dispatches a seed storm). Separately, gate genesis's E2E on doorway `caughtUp` sustained after its own doorway restart (see `ci-genesis-doorway-503-seed-phase-wedge`).
3. Substrate: raise the shem pods' CPU (3 → 4+) or stop co-scheduling three tenants on one 3-core node during seeds; conductor-saturation class per `project_conductor_arc_resources`.

## 2026-12-23: the process that dies is elohim-storage

- Eve's `elohim-node` container ended itself twice after the e6c26024e roll. Its last log lines are at 20:29:22Z and
  21:09:26Z, and it started again at 21:09:32Z. The reason is `Error`; the exit code was not read this time. There is no
  panic line and no shutdown line, and the working set was 0.47 GiB.
- The conductor now has a pod of its own, which did not restart. So the process that dies is elohim-storage, which the
  entry above left open.
- `/metrics` still answered at 21:08:28Z, so this was not a liveness probe starved over a long time.
- Both deaths fell inside a running CPU sample (pprof 0.15, started 4.1 s and 0.5 s earlier). This is WEAK evidence:
  samples run for about 14 of every 15 seconds. Test: set `ELOHIM_PPROF_ENABLED` off on one shem machine for a week and
  compare. It needs a restart, so take it along with another one.
- Starts per pod over seven days, rolls included: eve 9, james 9, gertrude 7, matthew 5, jessica 4, susan 4, adam 3. It
  is no longer only the shem trio.

## 2026-12-24: about six more in one morning, and the profiler is switched off as the test

The cluster operator read exit code 139 from the cluster for `elohim-node`: jessica at 11:14:51Z, susan at about 11:00Z and
11:42Z, gertrude at 12:07Z and once earlier, eve at 12:15:00Z. jessica is not a shem machine.

- jessica's last line is "starting cpu profiler". susan and eve died 0.5 s and 1.6 s after a sample began, gertrude 11 s after.
  With the two from 2026-12-23 (4.1 s and 0.5 s), three of the five deaths with a known offset fall within two seconds of a
  start. Samples begin every 15 seconds, so chance alone would put about 0.7 there. A strong lead, and still not proof.
- The test: the shared template now sets `ELOHIM_PPROF_ENABLED` to `false` and turns its scrape off, for six peers. adam, on
  its own manifest, keeps the profiler; no crash of adam's is recorded here, so adam is no control for the others. The
  comparison is each peer against its own past.
- Read after a week. The rule first written here, to switch the profiler back on at any exit 139, is withdrawn: see below.

## 2026-12-24, evening: the cause is found, it is the CPU profiler

The cluster operator read the node journals. This report was not measured again from the repository.

- 33 kernel segfault records, 27 on shem and 6 on ethosengine, all fault at one place: offset `0x158ee` of `libgcc_s.so.1`, at
  address `0x1` or `0x5`. The code there is the stack unwinder's fallback, which reads the return address of a frame that has
  no unwind information. When that address is junk, the read faults.
- pprof 0.15 runs that unwinder inside its SIGPROF handler, on whichever thread is busy. So each sample can kill
  `elohim-storage`.
- That adam and james had fewer crashes, or none, while they sampled too is chance and workload. It does not clear the
  profiler. james had its first exit 139 in 24 hours at 23:48Z, matthew one at about 23:06Z, both before the new setting
  was live.
- Switching the profiler off is therefore the repair and not only a test. Release `84ea91c6f2` does it for six peers. adam's
  own manifest says `false` since 2026-12-25 and takes effect at its next roll.
- **If a peer with the profiler off ends with exit 139 again,** read the fault address in the node's journal before anything
  else. The same offset means that the process does not read the setting. Another offset is another fault. Neither is a
  reason to switch the profiler back on.
- To have CPU profiles again: pprof's `frame-pointer` feature with `-C force-frame-pointers=yes`, or a later pprof that does
  not unwind this way in a signal handler. Prove it on the household mesh under seed load before it reaches alpha.
- The conductor's memory kills and the Holochain panic are separate faults. This change does not touch them.
