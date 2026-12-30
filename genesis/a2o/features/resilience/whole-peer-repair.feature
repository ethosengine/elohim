@e2e @resilience @local @concern:blob-durability @dataplane @act:i @whole-peer-repair @requires:owned-substrate
Feature: Jessica recovers a whole artifact when its publisher goes offline
  As a household member who needs a small release while Matthew's storage is offline
  I want Jessica's peer to retrieve verified bytes from James and repair a damaged copy
  So that a local disk fault cannot silently change the release I install.

  This drill owns three storage processes on one machine. It tests process loss,
  not independent stewards or physical sites. The harness places two fresh 32 KiB
  artifacts directly on Matthew and James. Neither object is split into chunks.
  It uses the second object only to check what happens with both sources offline.
  Only the first object's disposable copy on Jessica can be damaged. A cleanup
  hook restores stopped processes and checks their health even on failure.

  Jessica has two announcement cycles (60 seconds here) from the start
  of her restart to get the artifact. First-request success counts even if
  she has already discovered James. She may retry only when the peer reports that exact
  CID as syncing and tells her how long to wait. After discovery both the
  cold read and the repair must succeed on the first request.

  @wip @whole-startup
  Scenario: A reader asks for a release after restarting
    Given the harness holds the exclusive drill lock on its owned household mesh
    And Matthew and James hold two fresh whole artifacts and Jessica holds neither
    When the harness starts the discovery timer and restarts Jessica
    And the harness stops Matthew after verifying both artifacts on each source
    Then Matthew has no running storage process and does not answer direct storage requests
    When Jessica requests the first artifact without waiting for discovery
    Then Jessica receives all original bytes within 60 seconds of starting the restart and retries only after the stated delay for that syncing CID
    And Jessica receives the original bytes from James and persists them under their byte CID
    When the harness restores Matthew after the recovery drill
    Then all three storage peers respond successfully to their storage health checks

  @wip @whole-steady
  Scenario: A cold read and a repair both need a verified source
    Given the harness holds the exclusive drill lock on its owned household mesh
    And Matthew and James hold two fresh whole artifacts and Jessica holds neither
    When the harness stops Matthew after verifying both artifacts on each source
    Then Matthew has no running storage process and does not answer direct storage requests
    And Jessica has discovered James on a peer transport
    When Jessica requests the first artifact with an empty local store for that CID
    Then Jessica receives the original bytes from James on the first request and persists them under their byte CID
    When the harness flips one bit in Jessica's disposable copy and requests that artifact again
    Then Jessica receives the original bytes on that same request, quarantines the damaged copy and persists the replacement from James
    When the harness stops James after the verified repair
    Then neither James nor Matthew has a running storage process or answers direct requests
    When Jessica requests the uncached second artifact while both sources are offline
    Then Jessica reports the second artifact unavailable within ten seconds, either missing or syncing with a retry delay, and persists no copy
    When the harness restores James and Matthew
    Then all three storage peers respond successfully to their storage health checks
