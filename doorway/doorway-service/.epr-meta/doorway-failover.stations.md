---
epr-stations-version: 1
habit: doorway-failover
version: 2
---

- **Naming-authority** — A client can establish which signer may name members of a doorway set

  Verify: Trace a registration from its trusted root to the signed endpoint list. Exercise valid rotation, expiry, an older serial and an unrelated beacon key. Only current authorized membership may direct a credentialed request.

- **Naming-relay** — A deployed doorway can serve signed Pkarr packets whenever the doorway itself is available

  Verify: Show the reconciled configuration and a signed write and read through the deployed route. For gate #10 compare one week of relay probes with doorway uptime. Any additional outage fails the gate. Report missing samples as gaps in the evidence.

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

  After: Naming-continuity, Naming-relay

  Verify: Correlate the deployment revision with the gate #10 record and repeat the continuity check against that revision. Account for resolver discovery, certificate validation and any remaining dependence on the provider.
