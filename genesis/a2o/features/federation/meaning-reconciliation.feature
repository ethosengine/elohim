@e2e @federation @concern:meaning-reconciliation @requires:epr-cli @meaning-fixture
Feature: Two collectives agree on what a delivery report means
  A grower records a delivery before the kitchen accepts it.
  Both groups want to count reports while leaving disputes open.

  Scenario: A third peer checks the agreement
    Given the growers and kitchen meet over libp2p and iroh without a doorway
    And the kitchen disputes one reported delivery
    When both stewards approve counting reports for the same reconciliation
    Then the third peer can trace the count of one report to the two definitions and votes
    And a reported delivery alone earns no acceptance or right to draw supplies
    When a steward withdraws while the third peer is offline
    Then the returning peer can explain the earlier count and cannot use the withdrawn agreement to count a new report
