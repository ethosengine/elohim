---
id: doorway-naming-plan
title: Find a trusted doorway when conventional DNS fails
status: Active
serves: [doorway-failover]
relatedNodeIds:
  - backlog:doorway-utility-plane-and-borrowed-infra-exit-doctrine
  - genesis/docs/superpowers/plans/2026-08-23-doorway-federated-continuity-roadmap.md
  - genesis/docs/content/elohim-protocol/architecture/2026-05-08-iroh-libp2p-complementarity.md
  - genesis/orchestrator/manifests/ci-infra/RUNBOOK-pkarr-resolver-2026-05-10.md
  - backlog:wan-nat-federation-dataplane-discovery-gap-2026-06-23
cites:
  - "doorway-federated-continuity-roadmap | A5 defines the naming work and T0′ identifies a separate bootstrap consumer. | sha256:c0d18aeb90cacccc | path: genesis/docs/superpowers/plans/2026-08-23-doorway-federated-continuity-roadmap.md"
  - "iroh-pkarr-resolver | Gate #10 defines the week of relay evidence required before cutover. | sha256:589150a22f167bad | path: genesis/docs/superpowers/plans/2026-05-10-iroh-pkarr-resolver.md"
  - "dual-wan-utility-plane-failover | The DNS fallback is the baseline against which independent naming must be demonstrated. | sha256:86f425b0045ce6d0 | path: genesis/docs/superpowers/specs/2026-07-16-dual-wan-utility-plane-failover-design.md"
---

# Find a trusted doorway when conventional DNS fails

A learner knows the identity of a doorway set. When the public name stops resolving,
their client can still find a serving member and open the same published lesson.
If it cannot establish trust, the client explains why and keeps credentials private.

This plan bounds the naming work in **A5** of the doorway continuity roadmap.
Start with `epr flow planning --on genesis/docs/superpowers/plans/2026-12-26-doorway-naming-plan.md`.
Start with Naming-design. The roadmap orders conductor retries (A3) before the A5 design gate.
Check that handoff or obtain a sequencing ruling before starting design. After design, authority and deployment can proceed in parallel. One deployment starts
two checks. A new hub can exercise its resolver choice while the relay accumulates a week
of availability evidence. Neither has to wait for the other.

## Evidence to recheck

Source inspection on 2026-12-26 found these starting points. Runtime proof remains open.

| Evidence | What it establishes | What still needs proof |
|---|---|---|
| Infrastructure zome `sign_doorway_endpoints` and `bridges/pkarr/pkarr-bridge` | The registration has a signed endpoint list and serial. | Who authorizes set membership and how a client learns the trusted root. |
| `doorway/relay-addr-beacon/src/sinks/pkarr.rs` | A beacon key signs public IP addresses. | How those addresses bind to authorized members and change when one leaves. |
| `doorway/doorway-service/src/services/pkarr_resolver.rs` and `elohim/elohim-storage/src/p2p_iroh/endpoint.rs` | The relay source implements signed packet storage and retrieval. Iroh can register a publisher and resolver. | A reconciled fleet deployment and the gate #10 availability record. The opt-in patch under `genesis/orchestrator/manifests/ci-infra/` alone proves neither. |
| `doorway-address-resolver.ts` and `keep/peer-register.ts` in the service SDK | Callers can distinguish configuration, signed registration and gossip. | A client that reads a Pkarr doorway set and can reach and authenticate a member during DNS loss. |

The SDK baseline passed 16 tests on 2026-12-26. From
`app/elohim-library/projects/elohim-service`, run
`pnpm exec vitest run keep/peer-register.spec.ts client/doorway-address-resolver.spec.ts`.
The register tests explicitly distinguish a provenance label from verified authority.
These tests cover configured and registered addresses. The Pkarr journey still needs its own proof.

## Work in this flow

- [ ] **Naming-design** — A doorway operator and a client agree on how a signed membership record reaches the address list (serves doorway-failover)

- [ ] **Naming-authority** — A client can establish which signer may name members of a doorway set (serves doorway-failover)

- [ ] **Naming-deployment** — An operator can show which deployment serves the signed relay route (serves doorway-failover)

- [ ] **Naming-relay** — A deployed doorway can serve signed Pkarr packets whenever the doorway itself is available (serves doorway-failover)

- [ ] **Naming-resolvers** — A new hub can discover a peer using only the operator’s doorway resolver (serves doorway-failover)

- [ ] **Naming-publication** — The published address set follows the authorized membership as doorways join and leave (serves doorway-failover)

- [ ] **Naming-resolution** — The client resolves a known set identity into verified doorway candidates (serves doorway-failover)

- [ ] **Naming-continuity** — A learner can open the same lesson through a surviving doorway when conventional DNS fails (serves doorway-failover)

- [ ] **Naming-independent** — The deployed client can discover the doorway set independently of the public naming provider (serves doorway-failover)

## How the original work fits together

The first pass at 4958dba055 treated authority and relay availability as independent starts.
The May task 7 test uses an in-process relay. For A5 we choose one deployed revision and one
deployment record for both checks. This adds a field test to the original local test.
The roadmap also requires the A3 handoff before design. A3 remains
external. Until the conductor team supplies evidence or the steward changes the order,
Naming-design has an unresolved prerequisite even if EPR shows it as available.

| Original concern | Where to follow it and what remains |
| --- | --- |
| August roadmap A5 and design gate | Naming-design joins the four components. Check the proposed link from the existing signed registration against today's ephemeral health membership. Naming-authority, publication and resolution carry that decision to the SDK. |
| May resolver plan tasks 3–5, 8 and 10 and roadmap A5 | Both requests for a deployed route converge on Naming-deployment. Naming-relay uses the external probe from the operator runbook. Its status-only check can pass with the resolver disabled. Check the body too and test the disabled case. |
| May architecture, n0 mitigation step 2 and resolver tasks 6–7 | Naming-resolvers exercises operator choice with a fresh hub. The client lesson check cannot establish which resolver the hub used. |
| Utility-plane backlog, logical anycast and registrar seizure | Naming-continuity covers loss of DNS. Naming-independent brings together that journey, availability and resolver choice on the same revision. The new hostile redirect check exercises the original seizure concern. A failed lookup alone cannot prove resistance to substitution. |

## What stays with other flows

- The May resolver plan retains the federation schema (task 2), devfile and Compose options
  (task 8), optional rate limiting (task 9), operator rollback (task 10) and final validation
  (task 11). Verify existing artifacts before claiming delivery. The May architecture keeps
  production resolver diversity, per-hub trust declarations and the three-resolver alpha
  threshold separate (steps 1, 3 and 4). Follow the WAN discovery backlog for the latter.
- The utility-plane backlog retains public DHT distribution, CA policy, shared signal and
  BGP anycast. A direct relay does not prove registrar independence. The design owner must
  settle bootstrap and certificate trust before cutover. The dual-WAN DNS path is a baseline.
- The roadmap keeps A1 health membership, A2 apex rollout, A3 conductor retry, A4 fetch
  cleanup and A6 set-wide proof. T0′ can consume the result or use a manifest endpoint.
  No decision here requires T0′ to choose Pkarr. No broader request is discharged.
