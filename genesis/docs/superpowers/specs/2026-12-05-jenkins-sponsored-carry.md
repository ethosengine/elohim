---
id: jenkins-sponsored-carry
title: A device can ask a sponsored Jenkins runner to carry a gate
status: Draft
class: process-meta
context-tier: disclosed
date: 2026-12-05
steward: human:matthew
serves: [push-gate-pays-once]
graduation-trigger: A requester verifies a granted execution from an edge runner, reuses it for one deterministic gate, reports zero independent witnesses, and can still run alone.
cites: []
---

# A device can ask a sponsored Jenkins runner to carry a gate

**Request.** A device that lacks a reusable verdict posts its existing landing intent and miss, naming the project, commit, ref and closure key. It can immediately run the gate locally. Publishing a miss reserves zero executors. For Jenkins, the proposed transport is a read-only projection of the requester's signed miss feed, polled by an operator-side bridge outside a Jenkins build. This is a missing adapter. It reads open misses as the device watcher's `epr peer intents --misses --json` does. Berth sessions and a CI webhook are unnecessary. An unreachable feed or a busy runner costs the requester zero wait.

**Claim and execute.** Each edge runner has its own service signing key held by its supervisor outside candidate jobs. Its public key identifies the actor in a steward-issued, expiring grant kept in the steward's EPR-REA flow store. The runner gets the signed scope and grant CID. The grant names the sponsor, answerable live agent, permitted refs and gate projects, validity and compute limits. Matthew issues and revokes it and controls which gates can consume sponsored results. Two runners under his sponsorship contribute zero independent witnesses. The bridge's governed offer can advertise recipes. Its `observe` and `translate` produce external Process and FlowEvent claims, which convey no delegation.

Before allocating a pod, the supervisor checks current grant standing, capacity and recipe requirements. For example, agentic-shift requires user namespace containment. The ThinkPad cannot map its UID under the current host policy. It declines that claim so a capable peer can run it. The decline produces no failed gate verdict. A bounded carry claim references the miss and suppresses a second runner attempt while live. It expires if abandoned. The requester can still run locally. Only the claim or decline crosses. Recompute the closure in the approved execution root with its pinned bootstrap tools. On equality, execute the exact selected recipe against the candidate. A mismatch releases the claim before recipe launch. The candidate cannot access the signing key. Initially only a gate with verified execution-root coverage is eligible. Today that is eprfs. Orchestrator key measurements alone cannot qualify its execution.

**Return and decide.** The supervisor observes the actual exit and signs the existing gate verdict and carrier evidence binding the miss, claim, grant CID, service public key, project, commit, closure, execution root, exit and UTC exit time. Return those records by content address through the bridge to the requester's flow store. The miss-feed export and signed return/import both need implementation. Jenkins build numbers and harvested `ci:` notes remain provenance. They cannot substitute for signed execution evidence.

Extend the native `epr flow carry admit-verdict` source selector with a sponsored service key alongside own/device. Resolve it by grant and verified signer, never by hostname or a sibling roster entry. If authoritative grant standing is unreadable, decline reuse. Verify the record chain, scope, expiry and revocation at exit, expected execution root, exact key and commit, successful exit, and the requester's current reuse policy. A wrong closure, expired or revoked authority at execution, missing evidence, known red, or ordinary CI note leaves the requester owing the gate. Its decision reports `carrier: Jenkins; basis: under-grant; independence: none`. Track time and compute saved only when that decision actually displaces a local run. The requester's ruleset and recipe remain part of the closure, including for future non-Rust gates.

This uses existing private requests, commitments and peer-verifiable evidence. The bridge's polling state can be rebuilt. No additional DHT entry, link, coordinator or per-run public head is needed. The first trial is shadow-only on an exact closure, with admission activation reserved to the steward.

## Stations this design is carried by

Reference line to the station whose shadow stage this design proposes (native-dev plan line 910; the unattended-carry plan, line 626, records the spec as rung 4's shadow stage). The two missing adapters (miss-feed export; signed return and import) are named here and not yet stations.

- [ ] **CD-jenkins-shadow — beside a gate's real reuse decision the runner prints whether Jenkins holds a green for that exact closure, and admits nothing** (serves push-gate-pays-once)

- [ ] **Jenkins-miss-feed — an operator-side bridge outside any Jenkins build polls a read-only projection of a device's signed miss feed, and an unreachable feed or a busy runner costs the requester no wait** (serves push-gate-pays-once)

- [ ] **Jenkins-carry-return — a sponsored runner's supervisor, holding the runner's own service key outside candidate jobs, runs a granted miss only on execution-root equality and returns the signed gate verdict and carrier evidence by content address into the requester's flow store** (serves push-gate-pays-once)

- [ ] **Jenkins-carry-admit — epr flow carry admit-verdict admits a sponsored service key resolved by grant and verified signer, never by hostname or roster row, and reports carrier Jenkins, basis under-grant, independence none** (serves push-gate-pays-once)

- [ ] **Jenkins-key-shadow — a shadow stage archives each Jenkins runner's gate-key material as build artifacts, so each field can be compared byte for byte with a device's** (serves push-gate-pays-once)
