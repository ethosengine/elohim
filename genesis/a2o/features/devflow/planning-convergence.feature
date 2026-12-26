@e2e @devflow @requires:epr-cli @act:host @concern:planning-converges
Feature: A participant can read one feature in context
  When I join the work on doorway naming, I want to see what my device can verify
  and what other devices have reported. I can follow a link to the wider plan
  when I need it. That plan has work of its own.

  Scenario: Read a short page of the doorway naming flow
    Given I start with the doorway naming plan
    When I ask for two stations from that plan
    Then the page lists exactly two doorway naming stations
    And I can see how many stations remain and where to continue
    And the view separates local evidence from household evidence
    And I can follow a link to the broader continuity plan

  Scenario: Recover the handoffs before any product work is claimed
    Given I start with the doorway naming plan
    When I inspect the naming dependencies with an empty ledger
    Then design leads to independent authority and deployment work
    And one deployment supports both the relay week and the fresh hub check
    And independence requires continuity and both deployment checks
    And the roadmap points back without inheriting the naming stations
