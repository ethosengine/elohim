---
epr-stations-version: 1
habit: push-delivers-within-budget
version: 1
---

- **A1** — fleet-write-readiness.sh: single-shot readiness precondition per doorway, exit 0/3/2, never sleeps

- **A2** — App delivery in concern-scoped timed phases; readiness refuses UNSTABLE in seconds with deploy-intent.json

- **A3** — event-driven re-dispatch: hold the app baseline on a readiness UNSTABLE, pendingDeploy, deploy-pending timer pass

- **B2** — edge and app build manifests declare step run classes

- **B3** — orchestrator derives the run class and sends RUN_CLASS to every downstream; [run:*] commit tag

- **B4** — root and edge Jenkinsfiles gate stages by class (classAllows), shouldRunStep learns the class

- **B5** — orchestrator Brit Plan (advisory) stage guarded by catchError so a launch flake cannot abort dispatch

- **C1** — app-delivery-refuses-fast.feature: four household stations for the not-ready window

- **C2** — T2 receipt contract: t2-receipt.sh SERVING_RE and serving-receipt.mjs admit this feature as the receipt, strict

- **D1** — delivery-series --stages: per-stage p50/p90 and cost per delivered bundle; stage-wallclock@1, delivery-cost@1 declared

- **D2** — ci-harvest STAGE_OVER_BUDGET findings addressed to their habit, durationMillis a field only

- **D3** — scripts/ci .epr-meta inject: a long *_SECS default names the habit that prices it

- **D4** — habits-status joins pain, last evidence and cost on one row per active red

- **E1** — plant the algedonic-designer persona package and its projection

- **E2** — cadence: /pain-sweep command, delivery-stasis pain-sweep station, daily surprise-auditor cloud routine

- **E3** — first firing self-test: stage-wallclock@1 fires red on archived app #1719-#1725 and stays quiet on a second pass

- **E4** — delivery-stasis pain-sweep station merges origin pain/* branches into dev locally

- **K0** — measure before moving: bisect the pin on the batch-C tree and measure the post-restart window for both pins

- **K1** — publish the fork: fast-forward elohim-0.7, push perf/k2-dht-model-sargable-arc, open its PR (operator pushes)

- **K2** — move the conductor gitlink to e0bfc6c7a and [build:conductor]

- **K3** — one staggered roll with a per-pod restart-to-RUNNING cycle-time row

- **G1** — epr flow walk/status --json gains tier and cost per commitment; the cost: headline slot

- **G2** — reports:serve page renders the pipeline graph with per-node tier and cost
