---
id: "backlog-alpha-b-doorway-502-through-shem-ingress-controller-after-roll"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "elohim.host and signal.elohim.host answer 502 through the shem-node ingress controller since the 2026-12-07 roll recreated the doorway pods"
slug: "alpha-b-doorway-502-through-shem-ingress-controller-after-roll"
written: "2026-12-07"
author: "shem carry session (docs round 11), from the orchestrator's notes of 08:25Z and 08:30Z"
status: "backlog"
priority: "high"
ci_status: resolved
jobs: [elohim-edge, elohim-genesis, elohim-orchestrator]
relatedNodeIds: []
tags: [alpha, doorway, ingress, shem, live-fault, operator-owned, after-roll, false-deploy-ok]
cites:
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1973/
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1974/
  - https://jenkins.ethosengine.com/job/elohim-genesis/job/dev/1810/
  - https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2585/
  - genesis/data/timeline/backlog/ci-edge-rollout-watch-death-read-as-failed-rollout.md
  - genesis/data/timeline/backlog/ci-alpha-cluster-degraded-substrate.md
---

## The fault

Since the roll of 2026-12-07 recreated the two doorway pods (07:16Z to 07:17Z), `https://elohim.host`
and `https://signal.elohim.host` answer 502 from nginx on every path tried, while
`doorway-alpha.elohim.host`, `alpha.elohim.host` and `relay.elohim.host` answer 200 (the
orchestrator's public curl from Shem at 08:20Z; an outside fetch at 08:28Z got 502 on
`elohim.host` and 200 on `alpha.elohim.host`). The roll was Edge #1973 inside orchestrator #2585
on dev `f7ae34cf8df2`, the first alpha roll since 2026-12-01.

## Evidence

- Edge #1974, the validation sibling (validate-only, fire-and-forget; FAILURE): the quiesce gate
  polled once a minute from 07:27Z to 08:11Z with `A-content=200 B-content=502` on every poll,
  then printed `FLEET-CHURNING: deadline 2700s exceeded — DID NOT MEASURE` (console line 406).
  `verify-projected-head.sh https://elohim.host elohim-host-landing auto` then failed with
  `reason=HTTP-502` (line 686). The seam smokes before it read `B=HTTP:502` on
  `/admin/bootstrap-coherence` and on `https://elohim.host/db/p2p/conductor-diagnostics`.
- Genesis #1810 (UNSTABLE): api 22 of 515 scenarios passed, 4 failed; browser 4 of 99 passed,
  1 failed. The orchestrator's note says its previous eight builds had none failed (not re-read
  here).
- Edge #1973: Deploy OK. The archived rollout evidence shows pod
  `elohim-doorway-alpha-b-6cd6d566f-pd2wx` on node shem, podIP 10.1.79.24, 3 of 3 Ready,
  restartCount 0 (the orchestrator's note of 08:30Z; the Ready time is in
  `ci-edge-rollout-watch-death-read-as-failed-rollout`). Its console line 5672 printed
  `WARNING: federation peer (elohim.host / alpha-b) failed its public /health check`, and the
  build went on.
- Read-only diagnosis by curl, by an Opus agent and re-checked by the orchestrator (no cluster
  command): through ingress address 136.50.76.79 every doorway hostname answers 200 on `/health`;
  through 10.99.0.2, the ingress controller on the shem node, `elohim.host` answers 502 in about
  20 ms and both doorway A hostnames answer 504 after 15 s, while relay and other older pods
  answer 200 through the same controller. Public DNS (1.1.1.1) sends `elohim.host` and
  `signal.elohim.host` to 136.50.16.133, the shem-node address, and `alpha.elohim.host` to
  136.50.76.79.
- Doorway manifests and doorway source are unchanged between the Edge baseline `501af520fe` and
  `f7ae34cf8d` (by brit log, the orchestrator's note). Last known good: Edge #1952 on 2026-12-02.

## Reading

The pods are healthy, and one ingress controller fails exactly the two pods recreated in this roll.
The seat read it as a stale list of upstreams in that controller and marked it UNVERIFIED, because
confirming it needs a cluster read. The steward's operator-side session confirmed it (below).

## Current decision

No repository change cures it. A re-roll would give the doorway pods new addresses, which that
controller may also miss. The cure is the operator's: read that controller pod's logs for connect
failures naming an address other than 10.1.79.24, compare them with the endpoints of
`elohim-doorway-alpha-b`, and restart that one controller pod. The steward was sent a push
notification at 08:30Z. The roll child (`origin/self/roll-join-11` `c5b707af03`) is held until this
is cured, and no `[edge:roll]` push goes out meanwhile (the orchestrator's ruling, household note
#6543). Would close it: `https://elohim.host/health` answers 200 through 10.99.0.2, and the next
validation run measures B-content 200.

## Pipeline observations, filed as rows rather than fixed here

Two rows in `steward-device-arrival-open-items` (235 and 236): `verify-projected-head.sh` fails the
build after the quiesce gate has already closed as DID NOT MEASURE; and a deploy reports Deploy OK
while the public hostname of a doorway it has just rolled answers 502, with only a WARNING line.

## Cured, 2026-12-07

Duration: about 07:17Z to 13:30Z. `https://elohim.host` answered 502 on every five-minute check
from 09:10Z to 13:26Z and 200 at 13:31:25Z; at 13:31Z both doorway hostnames answered 200 through
both ingress addresses, and both doorways reported about 22,500 s of uptime, so neither had
restarted since the roll (the orchestrator's note of 13:33Z).

Cure, as the steward reported it from his operator-side session (pasted into the Shem session at
about 13:35Z): the ingress controller pod on shem was replaced; the new pod
`nginx-ingress-microk8s-controller-m2tgk` came up Ready with no `Failed to watch` errors, loaded the
current doorway-B endpoints, and traffic now reaches the healthy pod at 10.1.79.24 instead of the
old address. So the stale-upstream mechanism is confirmed.

Symptoms on the old controller, as he reported them: `connect() … failed (22: Invalid argument)`,
and EndpointSlice list timeouts.

Open, in his words: why the old controller's EndpointSlice list kept timing out when the same
request from inside that pod worked. If it recurs, dig there.

Nothing alerted on the six hours (row 240 of `steward-device-arrival-open-items`).

