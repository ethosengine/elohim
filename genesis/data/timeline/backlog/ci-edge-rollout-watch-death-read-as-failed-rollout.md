---
id: "backlog-ci-edge-rollout-watch-death-read-as-failed-rollout"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Edge deploy goes UNSTABLE when kubectl rollout status's watch dies although the rollout succeeded (doorway-alpha-b, edge #1973)"
slug: "ci-edge-rollout-watch-death-read-as-failed-rollout"
written: "2026-12-07"
author: "ci-failure-triage"
status: "wip"
priority: "high"
ci_status: in-progress
fingerprints: [5af3f81c7dd4]
jobs: [elohim-edge, elohim-orchestrator]
relatedNodeIds: []
tags: [ci, elohim-edge, deploy, rollout-watch, kubectl-watch, false-unstable, museum-unstable-deploy-not-failed-rollout]
cites:
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1973/
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1973/artifact/rollout-evidence/elohim-alpha--deployment--elohim-doorway-alpha-b/pods.yaml
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1973/artifact/rollout-evidence/elohim-alpha--deployment--elohim-doorway-alpha-b/workload.yaml
  - https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2585/
  - scripts/ci/rollout-watch.sh
  - scripts/ci/rollout-watch.test.mjs
  - elohim/holochain/Jenkinsfile
  - genesis/orchestrator/suite-reads.json
  - "ci-orchestrator-recurring-anti-patterns-museum | History/ADR: CI / orchestrator recurring anti-patterns | sha256:6ae2432c01dd626f | path: genesis/docs/content/elohim-protocol/history/2026-06-02-ci-orchestrator-recurring-anti-patterns-museum.md"
  - genesis/data/timeline/backlog/ci-alpha-cluster-degraded-substrate.md
---

## The failure

Edge #1973 (commit f7ae34cf, the first Edge deploy since 2026-12-01) ended UNSTABLE with the
description `hApp:OK | Push:OK | Deploy:OK | Dataplane Validation: owed by sibling run`. The deploy
log, around lines 5585-5600:

```
elohim-doorway-alpha-b: pod inputs changed (sha256:76f6…a4d -> sha256:4861…771) — restarting doorway
+ kubectl rollout restart deployment/elohim-doorway-alpha-b -n elohim-alpha
+ bash …/scripts/ci/rollout-watch.sh deployment elohim-doorway-alpha-b elohim-alpha 300s
Waiting for deployment "elohim-doorway-alpha-b" rollout to finish: 0 out of 1 new replicas have been updated...
E1207 07:25:13.741824   29978 reflector.go:227] "Failed to watch" err="context deadline exceeded" …
error: timed out waiting for the condition
+ bash …/scripts/ci/capture-rollout-evidence.sh deployment elohim-doorway-alpha-b elohim-alpha
Actual pod readiness for deployment/elohim-doorway-alpha-b in elohim-alpha: 1/1 pods Ready — elohim-doorway-alpha-b-6cd6d566f-pd2wx=Running/Ready[node=shem;…]
ERROR: doorway-alpha-b federation peer deploy failed (see junit testcase — common cause: ingress hostname conflict on elohim.host)
ERROR: deployment/elohim-doorway-alpha-b rollout failed with exit 1; evidence capture exit 0, …
Edge rollout partial failure: 1/2 rollout testcases failed — elohim-doorway-alpha-b.
```

The junit testcase `elohim-edge.deploy.alpha-doorway.elohim-doorway-alpha-b` is ledger fingerprint
`5af3f81c7dd4`. That fingerprint is owned by `ci-alpha-cluster-degraded-substrate` (seen 25,
builds 1038-1656, blocked), because the same testcase name also failed for real on a degraded
cluster. The harvester had not recorded #1973 when this entry was written. A recurrence of that
fingerprint after this fix lands is read against both entries: real pod readiness in the evidence
bundle means this concern, pods not Ready means the substrate one.

## Verdict

**False UNSTABLE: infra (client watch), not the rollout.** The archived evidence bundle settles it:

- `workload.yaml`: `kubectl.kubernetes.io/restartedAt: "2026-12-07T07:16:43Z"`, generation 1106 =
  observedGeneration 1106, replicas/updated/ready/available all 1, `Available` since 07:17:40Z.
- `pods.yaml`: pod created 07:17:09Z, containers started 07:17:14-27Z, `Ready` 07:17:39Z.
- `capture.meta`: captured 07:25:22Z.

The pod was Ready **56 s after the restart, well inside the 300 s window**. The watch delivered its
first event (the list, `0 out of 1 new replicas`) and nothing after it; its terminal line is
stamped 07:25:13, about 510 s after the restart. Why the deadline landed 210 s later than
restart + 300 s is not visible in the log (the stage prints no timestamps; it may be client setup
before the 300 s context started). It does not change the verdict.

## Root cause

`scripts/ci/rollout-watch.sh` returned `kubectl rollout status`'s own exit, so a watch that died
or stalled was indistinguishable from a rollout that failed. `waitForRolloutWithEvidence`
(`elohim/holochain/Jenkinsfile`) then raised the error, and `deployDoorwaysWithTestShape`'s
`catchError` marked the stage UNSTABLE.

Museum: this is the paragraph "An UNSTABLE deploy stage does not mean the rollout failed" (edge
#1349, 2026-08-14) in the anti-patterns museum record, which taught readers to check the pods
before believing the stage. This entry makes the deterministic layer do that check itself. It is
not a new trap.

## Current decision

Fixed in the script (commit ad65acaeb6 on `fix/rollout-watch-verifies`): when `kubectl rollout
status` exits non-zero, except the crashloop fast-fail exit 4, the rollout is judged by state.
Plain bounded `kubectl get` reads (no watch, `timeout --signal=KILL 15`) run every 5 s until the
rollout's own timeout, counted from the script's start, plus a 30 s grace. A Deployment passes on
observedGeneration >= generation, updated = available = total replicas = spec.replicas, and
Progressing not `ProgressDeadlineExceeded`. A StatefulSet passes on RollingUpdate,
observedGeneration >= generation, currentRevision = updateRevision, and ready = updated = total =
spec.replicas. A pass prints one line on stdout and exits 0. Anything else prints the last state
(or the failed read) and keeps kubectl's exit code.

Not changed: the catchError message "common cause: ingress hostname conflict on elohim.host" is
misleading, since `check-ingress-conflicts.sh` had PASSED two steps earlier in #1973. It lives in
`elohim/holochain/Jenkinsfile`, and that file is a material of every Edge image closure key
(`scripts/ci/closure-input-digest.sh`). Editing it re-keys storage, doorway, doorway-app and the
agent SDK, so CI would rebuild and roll the fleet; the fleet-roll check reports exactly that for a
Jenkinsfile change. Fold the message fix into the next Edge change that rolls the fleet anyway.

## Fix trail

- ad65acaeb6 `fix(ci): rollout-watch judges a failed watch by the workload's state`, covering
  `scripts/ci/rollout-watch.sh`, `scripts/ci/rollout-watch.test.mjs` (20 new cases),
  `genesis/orchestrator/suite-reads.json` (the test joins the orchestrator-tree suite; before
  this no gate or pipeline ran it) and `genesis/orchestrator/build-manifest.json`
  (`scripts/ci/rollout-watch*` now selects the orchestrator gates).
- Local: `node --test scripts/ci/rollout-watch.test.mjs`: 39/39 pass, EXIT=0. The image closure
  keys are unchanged (c3371d12…, bfa76144…, 3673fdbf…, 932b73c9…, equal to #1973's tags), and
  the fleet-roll check selects no Edge build for the change.
- Confirmation: the next Edge run that deploys. A watch failure on a rolled-out workload should
  print `… but the deployment is rolled out by state: …` and pass the testcase.
- Codex review (`genesis/local-dev/carry-1203/receipts/rollout-watch-review.md`,
  `f7ae34cf8df2..2530c29e2c`): APPROVED, no blocking item. It ran nothing: the 39 cases, the gates
  and live behaviour are UNVERIFIED in the receipt. The branch went into join 12 as `8775fba3a2`
  (authored as `ad65acaeb6`) and this entry as `23a1e355d5` (authored as `2530c29e2c`).
- Not yet exercised by a real deploy. The confirmation above still stands as the test.

## P2s from the review (open)

1. The bound is about `max(watch elapsed, T) + 45 s`, counting the final read, not strictly
   `T + 30 s` as the decision above says (`rollout-watch.sh:228`).
2. Each `kubectl get` is bounded by a 15 s process kill (`:158`), not by `--request-timeout`.
3. A missing count reads as 0 and a missing `spec.replicas` as 1, so an empty field does not
   always fail; an observed Deployment scaled to zero can pass.
4. No explicit exclusion for a paused Deployment (an unfinished update still fails the counts).
5. A partitioned StatefulSet update can fail the check although it is healthy (conservative).
6. Missing tests: zero replicas, a missing updated, total or whole status, an absent spec, a
   paused Deployment, a partition, whitespace in a number, and a get that hangs.
7. The misleading `common cause: ingress hostname conflict on elohim.host` message stays, for the
   reason given above (the Edge Jenkinsfile is an input to every Edge image key).
