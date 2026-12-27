@e2e @devflow @requires:epr-cli @act:host @concern:planning-converges
Feature: A participant can read one feature in context
  When I join the work on doorway naming, I want to see what my device has recorded
  and what other devices have reported. I can follow a link to the wider plan
  when I need it. That plan has work of its own. An empty local ledger tells
  me nothing about claims that other devices have yet to share.

  The lens service gives a second example. A storage test can pass before
  anyone checks the conductor or sees both schools of thought on screen.
  These scenarios check the plans and their handoffs. Product checks remain open.

  Scenario: Read a short page of the doorway naming flow
    Given I start with the doorway naming plan
    When I ask for two stations from that plan
    Then the page lists exactly two doorway naming stations
    And I can see how many stations remain and where to continue
    And the view separates local evidence from household evidence
    And I can follow a link to the broader continuity plan

  Scenario: Recover the handoffs without a local claim
    Given I start with the doorway naming plan
    When I inspect the naming dependencies with an empty ledger
    Then design comes first and authority and deployment can then proceed in parallel
    And authority must precede publication, resolution and the lesson continuity check
    And one deployment supports both the relay week and the fresh hub check
    And the final cutover requires continuity and both deployment checks
    And the broader continuity plan links back to naming without inheriting its stations

  Scenario: Find what still needs proof before a member can see both schools of thought
    Given the lens service plan records a storage gate pass and eleven checked claims
    When I read the lens handoffs on a device with no claims
    Then the historical checks give no product station credit
    And conductor and storage checks can proceed while the version policy is unsettled
    And the live two-school check needs both results while planning can proceed independently
    And the Wave-1 ballot waits for per-lens contention and appears in its impact view
