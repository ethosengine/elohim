@resilience @local @concern:blob-durability @dataplane @confined @pool-reservoir
Feature: A collective restores a lost copy without spending another collective's reserve
  The library promises two copies of a public release. The workshop offers
  some of its spare storage to the library. The workshop also keeps a reserve
  for its own members. The library can request help only within that offer.

  This drill uses two fixture collectives and real storage peers over local
  libp2p connections. The grant and membership are fixtures. A second copy
  on this host proves recovery after peer loss, not independent durability.

  Scenario: One repair restores the library's coverage
    Given the workshop permits one library repair if enough space remains for its members
    When a library peer disappears and the surviving peer sends the release to the workshop
    Then the workshop reads the stored copy back and verifies its content address
    And the library has two verified copies and the workshop keeps its reserve
    And the workshop recognizes the completed repair and spends no further capacity

  Scenario: A shortage stays visible when no eligible peer can help
    Given the workshop permits one library repair if enough space remains for its members
    When the repair would take the workshop below its reserve
    Then the library still needs a copy and the workshop receives no bytes
