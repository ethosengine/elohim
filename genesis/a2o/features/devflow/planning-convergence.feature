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
    Then design comes first and authority and deployment can then proceed in parallel
    And authority must precede publication, resolution and the lesson continuity check
    And one deployment supports both the relay week and the fresh hub check
    And the final cutover requires continuity and both deployment checks
    And the broader continuity plan links back to naming without inheriting its stations

  @concern:meaning-reconciliation
  Scenario: Keep the distinction between two readings of unattended work
    Given another device found the work without a requester cue and a session acknowledged it
    When I compare that reading with execution without a live session
    Then I can count discovery without a cue and see that execution without a session remains unproven
    And the comparison changes no station acceptance
