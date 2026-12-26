@act:i @concern:service-contribution-accounted @custody-rehearsal
Feature: Matthew can see what each service supplied
  Matthew sponsors a storage worker that serves a developer a copy of Jenkins'
  archived build graph. In this local rehearsal the worker promises to hold the
  graph for a measured interval on a simulated clock. After a disk fault,
  Jessica takes over storage for a second interval. Only the first provider
  served the developer. The Jenkins stage report
  is an observation. It cannot authorize payment or approve a build.

  Scenario: Retrying the same request does not multiply the contribution
    Given the isolated build graph rehearsal
    When the rehearsal runs with separate stores for each participant
    Then Jenkins stage time stays separate from unknown CPU and energy use
    And a partial draw and a retry leave one completed delivery to the developer
    And the storage providers receive separate byte-time totals for verified custody
    And replaying the evidence leaves the same totals without settling a Jenkins claim
