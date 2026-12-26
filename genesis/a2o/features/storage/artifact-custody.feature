@e2e @storage @act:i @requires:household-nodes @requires:owned-substrate @wip @concern:artifact-custody
Feature: Shared artifacts keep their reach, safety, and consent promises
  Matthew needs private work to stay private and shared releases to remain
  recoverable without conscripting another person's device. Jessica and James
  need every admission, repair, safety action, and loss of authority to be
  visible, so a missing peer is never mistaken for missing evidence or content.

  Words used below:
  - The PUBLICATION DECISION is the step that evaluates an artifact's reach before any DHT action.
  - REACH is one of Private, SelfScope, Intimate, Trusted, or wider; below Trusted creates zero DHT heads.
  - A channel's HEAD is the release peers currently serve; it moves only through an admitted election.
  - A CUSTODY ADMISSION POLICY EPOCH is a versioned set of requirements a release must satisfy before shared custody. The ADOPTION DISCIPLINE is the part of a release that names the epoch it must be admitted under. The QUALIFICATION RULE is the current custody admission policy the head must satisfy.
  - An AUTHORIZED CUSTODY COMMITMENT is a peer's signed promise to hold and serve a release for a bounded window under that policy; it carries the peer's consent to serve, and consent withdrawal revokes it.
  - A FAILURE DOMAIN is a declared dimension with provenance, household first. A household is the unit of failure domain: two peers in the same household are one domain, and an undeclared domain never counts as independent. Matthew, Jessica and James are the Dowell household; Daniel (Jessica's brother) is a single-peer household in Tulsa.
  - STANDING means authority to act during an interval.

  Background:
    Given doorway "alpha" at "E2E_DOORWAY_ALPHA"
    And peer "matthew" at "matthew"
    And peer "jessica" at "jessica"
    And peer "james" at "james"
    And peer "daniel" at "daniel"
    And Matthew publishes artifacts through channel "Household builds"
    And James holds the household safety-steward role for channel "Household builds"

  Scenario Outline: Private, self, and intimate artifacts create no DHT heads
    Given Matthew has artifact "Family build" at reach <reach>
    And Matthew has saved its bytes on peer "matthew"
    And Matthew has a second device holding a copy of those bytes
    When peer "matthew" completes the publication decision
    Then the publication record reports zero DHT heads created
    And a DHT lookup for "Family build" returns zero heads
    And the save completes without requesting a custody quorum
    And the publication record lists the second device's copy as a local copy, not as custody

    Examples:
      | reach       |
      | "Private"   |
      | "SelfScope" |
      | "Intimate"  |

  @concern:blob-durability
  Scenario: A second device can restore the release without adding a steward
    Given Matthew's build device has the release and its method
    And a second device of Matthew has fetched and verified that output
    When the second device installs the output
    Then the install records a use and makes no promise to serve it
    When the second device explicitly takes custody under its serving policy
    And the build device is offline and GitHub is unavailable
    Then a fresh admitted device can restore the exact output from the second device
    And the restored derivation still names the original builder
    And Matthew has supplied no independent witness to his own build

  @concern:blob-durability
  Scenario: A peer sees the exercise separately from the observed network
    Given two devices serving the same release resolve to Matthew as their sole accountable steward
    And a Simulacra exercise for that release models Jessica and Daniel in two households
    And both modeled custodians satisfy the exercise policy
    When a peer reads the release's resilience
    Then the observed result names two verified devices, one steward and zero external stewards
    And a separate result names the exercise, its policy and two modeled stewards in two modeled households
    And the exercise cannot admit the release or change its observed shortfall
    And clearing the browser cache changes neither steward count

  @concern:blob-durability
  Scenario: An observer cannot establish who backs a copy
    Given a verified copy whose holder has no resolved principal or evidence origin
    When a peer reads the release's resilience
    Then the unresolved evidence is visible without contributing to either steward count
    And the peer cannot claim independent recovery from that copy

  @concern:blob-durability
  Scenario: Useful work in a simulation draws on the operator's real limits
    Given Matthew makes capacity available to two simulated communities under one limit
    And an admitted reader receives and verifies one release served by a character in each community
    When the reader and the serving devices report both deliveries twice
    Then Matthew's account shows two completed deliveries under the same limit
    And each delivery is allocated once to Matthew and the protocol commons under the applicable agreement
    And each community can model its own allocation without changing the real allocation
    When another character spends compute rehearsing a delivery that nobody receives
    Then the actual compute consumes the same limit without adding a completed delivery
    And adding more characters cannot increase the capacity available to Matthew

  @concern:blob-durability
  Scenario: Two operators let their simulated communities play together
    Given two separately resolved operators each volunteer capacity for a shared exercise
    And the policy requires a whole copy in each of two independent households
    And the receiving operator already holds the only qualifying copy in one declared household
    And the serving operator has a different declared household with verified provenance
    And both operators have the whole release but only the receiving operator has committed to serve it
    And each also runs a private exercise with some of the same character names
    And the serving operator grants the shared exercise permission to serve that release and to take custody of its second copy
    And the grant covers neither private exercise and any custody under it ends on withdrawal
    When a character in the shared exercise serves that release to a character in the receiving community
    Then the serving operator bears the work once under that operator's own limit
    And the shared exercise can model both characters without revealing either private roster
    And joining alone creates no custody commitment and gives no authority to admit a real channel head
    When the serving operator separately commits to serve a required second real copy under the shared grant
    And the receiving operator verifies a fresh draw from that second copy
    Then the two-household policy is satisfied
    When the serving operator withdraws the shared grant
    Then new work under that grant stops and completed service remains attributable
    And the observed release is one independent household short
    When the exercise replaces the lost custodian with a simulated character
    Then modeled coverage recovers while the observed shortfall remains

  @concern:blob-durability
  Scenario: The release survives losing the publisher and the forge together
    Given the admitted head names the source, build inputs, method and output by content address
    And two consenting external stewards in independent households each hold the whole release
    When the publisher and GitHub are both offline
    Then a reader with empty stores can discover and verify the whole release from either household alone
    And the head stays fixed while a missing replica is repaired

  Scenario: A maintainer reconciles a mirror restore against one service commitment
    Given a GitHub maintainer authorizes a pinned public revision and release on Elohim
    And the agreement identifies the provider, receiver, commitment, process and measurement rules
    When a cold client restores the revision and release with GitHub offline
    Then the client verifies both against the maintainer's published references
    And the maintainer can trace the accepted bytes to one delivery and its accountable steward
    And the serving observation, receiving observation and replayed receipt count once together
    And reusing the output records no new build execution
    When a second read is served entirely by the client's local cache
    Then the remote delivery total stays unchanged

  Scenario Outline: Either party can issue the same unpriced bill of sale
    Given a contract for object delivery to <receiver> with a named commitment and process
    And the fetching device has verified authority to act for that receiver
    And both parties have the same authorized evidence, contract window, cutoff and fold version
    When the operator and receiver independently compute the bill of sale in opposite event orders
    Then the ordered lines agree on the object CID, responsible steward, receiver and commitment
    And the process, accepted bytes, exceptions, evidence references and totals match
    And the bill contains no fiat amount, token amount or implied zero price
    And a missing receiver acknowledgment leaves mutual acceptance pending
    When both parties acknowledge the same report
    Then each can verify both acknowledgments without recording payment

    Examples:
      | receiver                            |
      | the network using its own compute   |
      | another steward on the peer network |
      | a GitHub project using a mirror     |

  Scenario: A local serving observation alone leaves a contract line pending
    Given a serving device recorded a completed draw with a requester, object CID and byte count
    But the observation has no verified link to a contract commitment or receiver receipt
    When the operator prepares the bill of sale
    Then the bytes remain visible as operator usage with the missing links identified
    And the draw adds no accepted delivery to the contract

  Scenario: Both parties can reproduce adjacent service windows from the same evidence
    Given one verified copy of 100 bytes is covered from 09:55 to 10:05 UTC on the same day
    And possession checks at 09:55, 10:00 and 10:05 fall inside the active grant
    And a verified delivery of 100 bytes completes at 10:00 UTC
    When both parties fold the evidence at the same cutoff for the two hours starting at 09:00 UTC
    Then each hour contains 30000 byte-seconds of retention
    And the first hour contains zero delivered bytes and the second contains 100
    And the combined window contains 60000 byte-seconds and 100 delivered bytes
    When a later correction disputes the receipt
    Then the new reading lists the 100 bytes as disputed and excludes them from accepted delivery
    And replay at the original cutoff still reproduces the original totals

  Scenario: Trusted reach admits an election only under its versioned custody policy
    Given Matthew proposes "Trusted build" as a release at reach "Trusted"
    And its adoptionDiscipline names custody admission policy epoch 7
    And policy epoch 7 names the release closure, coding parameters, tolerated failure, evidence ages, and retention window
    And Jessica declares the Dowell household as her failure domain
    And Daniel declares his own Tulsa household as a different failure domain
    And Jessica and Daniel each have an authorized custody commitment
    And each has a recent authenticated availability proof
    And each has a recent fetch whose bytes verified and that was served by that same peer
    And no device of publisher Matthew is counted as external custody
    When peer "jessica" evaluates the election under policy epoch 7
    Then the election outcome is "ADMITTED"
    And the admission record names policy epoch 7 and the evidence that satisfied each requirement
    And the admission record names the release closure, coding parameters, tolerated failure, evidence ages, and retention window, each with the evidence that satisfied it
    And the channel head moves only through that admitted election

  Scenario: An unknown custody policy epoch is held as a pending election with its reason
    Given "Trusted build" is proposed under custody admission policy epoch 8
    And peer "jessica" can verify the proposal's signature and wire format
    And peer "jessica" does not understand custody admission policy epoch 8
    When peer "jessica" evaluates the proposal
    Then the candidate is retained with election state "pending-election"
    And the recorded reason is "unknown custody admission policy epoch 8"
    And the candidate is neither admitted nor rejected
    And the current channel head is unchanged

  Scenario: A custody shortfall is detected and named
    Given "Trusted build" is admitted under a policy that must survive one whole-copy loss across two household failure domains
    And Jessica's copy in the Dowell household and Daniel's copy in his Tulsa household currently satisfy that policy
    And Jessica's counted availability evidence expires
    When peer "matthew" evaluates the release's current custody
    Then the release is reported "under-custodied" with Jessica's expired evidence as the reason
    And the channel head does not move because of the shortfall alone

  Scenario: Repair asks only an eligible peer and completes within the measured objective
    Given "Trusted build" is reported "under-custodied" because Jessica's availability evidence expired
    And Daniel's copy and evidence remain counted
    And peer "james" holds an authorized custody commitment for "Trusted build", consents to serve it, and is not one of publisher Matthew's devices
    And James is in the Dowell household and is the only eligible replacement for this repair window
    When the repair window opens
    Then only James is asked to replace the lost copy and he obtains it from Daniel
    And within the measured 900 second objective James verifies the full release and records fresh evidence that he served it
    And the repair record reports elapsed seconds and returns the release to its required custody level, counting the Dowell household and the Tulsa household

  Scenario: A repair that misses its objective reports its cause
    Given "Trusted build" is reported "under-custodied" because Jessica's availability evidence expired
    And peer "james" is the only eligible peer and is unreachable for the whole 900 second window
    When the repair window opens and the 900 second objective passes
    Then the repair is reported as missing its objective with cause "no eligible peer reachable"
    And the release stays "under-custodied"
    And the channel head does not move

  Scenario Outline: Quarantine is an expiring hold while refusal is terminal
    Given James can fetch release "Unsafe build" from peer "jessica"
    When the household's safety steward applies <action> to that release on peer "jessica"
    Then adoption, serving, and redistribution of "Unsafe build" are blocked
    And the decision is recorded as <decision>
    And the local payload is <payload state>
    And the decision reports <duration>
    And the signed decision proof remains available separately from the payload

    Examples:
      | action                                 | decision      | payload state                       | duration                         |
      | "quarantine expiring one day after the decision" | "QUARANTINED" | "retained but unavailable to serve" | "expiry one day after the decision"|
      | "refuse for verified harmful content" | "REFUSED"     | "destroyed on peer jessica"          | "terminal with no expiry"       |

  Scenario: Consent withdrawal retires replication and serving without deleting proof
    Given Matthew's consent authorizes peer "jessica" to replicate and serve "Trusted build"
    And Jessica has recorded the content address of that consent and its custody proof
    When Matthew withdraws that consent
    And peer "jessica" verifies the withdrawal
    Then replication and serving authority for "Trusted build" on peer "jessica" are retired with reason "consent-withdrawn"
    And peer "jessica" supplies no payload bytes for a later request
    And the former custody proof remains retrievable and verifiable at its recorded content address
    And that proof is reported as historical evidence, not current authority

  Scenario: Supersede, withdraw, and standing revocation remain separate lifecycle acts
    Given channel "Household builds" has releases "build-1", "build-2", and "build-3"
    And each release has separate eligibility, serving authority, retention, and authority evidence
    When an authorized election supersedes "build-1" with "build-2"
    And Matthew withdraws "build-2" from new adoption without electing a replacement
    And Matthew's standing to serve "build-3" is revoked for a named interval
    Then "build-1" records "superseded" and can return only through current qualification and a new election
    And "build-2" records "withdrawn", prevents new adoption, and names no replacement head
    And "build-3" records "standing-revoked" with the affected acts and interval
    And Matthew's standing at publication time for releases outside that interval remains assessable
    And no one of the three records is inferred from either of the others

  Scenario: No eligible head is explicit and an unreachable candidate is not absent
    Given the current release of "Household builds" no longer satisfies its qualification rule
    And a known candidate release has signed evidence but peer "james" is unreachable
    When peer "jessica" runs the channel election
    Then the channel reports "no-eligible-head" with the failed qualification rule
    And the known candidate is reported "unreachable" with its last evidence time
    And no report calls the unreachable candidate absent or deletes its evidence
    And the channel does not silently fall back to an earlier release

  Scenario: An older reader does not inherit another peer's admission of an epoch it cannot interpret
    Given peer "james" understands custody admission policy epoch 8 and has admitted "Trusted build" under it
    And peer "jessica" is an older reader that understands policy epoch 7 but not epoch 8
    When peer "jessica" receives the epoch 8 election and its verified evidence
    Then peer "jessica" records "unsupported-policy-epoch:8"
    And its local election state remains "pending-election"
    And peer "jessica" does not admit the election or move its channel head
    And the epoch 8 candidate remains retained by its content address for a reader that can interpret it
