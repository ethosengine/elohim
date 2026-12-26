---
epr-stations-version: 1
habit: doorway-failover
version: 5
---

- **Naming-design** — A doorway operator and a client agree on how a signed membership record reaches the address list

  Verify: Before starting design, resolve the roadmap A3 prerequisite with evidence of ordered conductor retries or a recorded sequencing ruling. Run the P2P design gate. Trace the signed DoorwayRegistration endpoint link, beacon publisher, relay, iroh discovery hook and client together. Record who can publish, how the client bootstraps without the registrar and how it rejects an unauthorized replacement.

- **Naming-authority** — A client can establish which signer may name members of a doorway set

  After: Naming-design

  Verify: Trace a registration from its trusted root to the signed endpoint list. Exercise valid rotation, expiry, an older serial and an unrelated beacon key. Only current authorized membership may direct a credentialed request.

- **Naming-deployment** — An operator can show which deployment serves the signed relay route

  After: Naming-design

  Verify: Enable DOORWAY_PKARR_RESOLVER_ENABLED in the reconciled orchestrator manifest. Prove signed write and read on doorway.elohim.host. Record revision and start time for both the external availability window and the fresh hub test. A patch outside the deployment path is insufficient.

- **Naming-relay** — A deployed doorway can serve signed Pkarr packets whenever the doorway itself is available

  After: Naming-deployment

  Verify: For gate #10 compare one week of external relay probes with doorway uptime. Distinguish an enabled cache miss from a disabled route throughout the week. Both return 404, so require the expected response body and a disabled negative control. Any additional outage fails the gate. Report missing samples as gaps in the evidence.

- **Naming-resolvers** — A new hub can discover a peer using only the operator’s doorway resolver

  After: Naming-deployment

  Verify: Use the reconciled relay deployment from the start of the soak. Configure a fresh hub with only doorway.elohim.host/pkarr in discovery_resolvers. Resolve a peer and verify from observed queries that n0 was never contacted. Remove the chosen resolver and check that no undeclared fallback masks failure. Preserve the operator’s ability to opt into n0.

- **Naming-publication** — The published address set follows the authorized membership as doorways join and leave

  After: Naming-authority

  Verify: Publish two members, withdraw one, then read the updated signed set from a fresh client. Verify the remaining member and show that stale data cannot reinstate the withdrawn member.

- **Naming-resolution** — The client resolves a known set identity into verified doorway candidates

  After: Naming-publication

  Verify: Resolve the published set through the SDK, preserve endpoint priority and reject untrusted or expired candidates. Demonstrate how the client locates the resolver without depending on the failed name.

- **Naming-continuity** — A learner can open the same lesson through a surviving doorway when conventional DNS fails

  After: Naming-resolution

  Verify: In a controlled household, start with only the declared trust and bootstrap inputs. With DNS unavailable and one member down, authenticate the survivor and read the expected lesson head. Remove the last trusted member and observe an explicit failure without credential disclosure.

- **Naming-independent** — The deployed client can discover the doorway set independently of the public naming provider

  After: Naming-continuity, Naming-relay, Naming-resolvers

  Verify: Correlate the deployment revision with the gate #10 record and repeat the continuity check against that revision under both DNS outage and a hostile registrar response. Withhold credentials from unauthorized destinations and verify the expected lesson head. Account for resolver discovery, certificate validation and any remaining dependence on the provider.
