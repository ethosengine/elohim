@act:i @concern:infrastructure-reciprocity @custody-rehearsal
Feature: A failing disk brings help from a second steward
  Matthew has promised to keep a build report available to a developer.
  In this local rehearsal a disk fault damages his only pledged copy.
  The developer still has a temporary copy. Jessica can volunteer storage
  under her own terms. Neither steward gains authority to approve builds.

  Scenario: Restore the storage promise and keep the disk repair visible
    Given the isolated build graph rehearsal
    When the rehearsal runs with separate stores for each participant
    Then damaged bytes are refused and Matthew sees a disk repair request for the affected promise
    And the developer's temporary copy alone cannot clear the shortfall
    And Jessica restores the graph from that copy under her own grant
    And verified availability recovers while hardware replacement awaits steward review
