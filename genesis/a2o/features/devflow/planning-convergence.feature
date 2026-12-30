@e2e @devflow @requires:epr-cli @act:host @concern:planning-converges
Feature: A newcomer can find prerequisites and distinguish local from household evidence
  I am taking over an old plan. Which work can I start, and what proof
  do I still owe? Planning convergence means matching old promises to
  current tasks and their evidence. I try the same view on two real plans
  in this repository. Doorway naming tests whether I can find the right
  order of work. The lens service tests whether I can spot missing proof
  even when the old checklist looks nearly complete.

  Each task is a station. A handoff tells me which station needs another’s
  result. A claim records who took responsibility for a task. My device
  keeps claims and evidence in a local ledger. Other devices in my household
  share their reports with me. I need to see the two sources separately.
  An empty ledger means I have no local record. It says nothing about
  whether someone did the work elsewhere.

  The December 2026 naming plan helps learners reach a lesson through
  a gateway called a doorway. Before we switch to the new names, the
  client must find the lesson using a name from an authorized publisher.
  We must also test the relay for a week and show that a new hub can
  find the gateway. A link to the wider continuity plan lets me see
  why these checks matter without mixing the two lists of tasks.

  The June 2026 lens service plan lets members compare two schools of
  thought about one resource. Georgists ask who benefits from land value.
  Beerians ask what keeps the system viable. Eleven ticks in the original
  checklist record what the authors said they finished. The recorded
  storage test covers only part of that work.

  Today I need four separate checks. Can storage keep both readings?
  Can the conductor accept them? Does the screen show both? Can we tell
  a split within one school from a difference between schools? A later
  ballot relies on that last distinction when tallying votes. Members
  still need to decide which revisions to show. I can map these gaps
  now, even though I cannot yet say all four checks pass.

  Scenario: Locate the next page of work and separate local from household evidence
    Given I start with the doorway naming plan
    When I ask for two stations from that plan
    Then the page lists exactly two doorway naming stations
    And I can see how many stations remain and where to continue
    And the view separates local evidence from household evidence
    And I can follow a link to the broader continuity plan

  Scenario: Find the order of work before switching to trusted doorway names
    Given I start with the doorway naming plan
    When I inspect the naming dependencies with an empty ledger
    Then design comes first and authority and deployment can then proceed in parallel
    And authority must precede publication, resolution and the lesson continuity check
    And one deployment supports both the relay week and the fresh hub check
    And the final cutover requires continuity and both deployment checks
    And the broader continuity plan links back to naming without inheriting its stations

  Scenario: Distinguish a storage result from proof that a member sees both schools
    Given the lens service plan records a storage gate pass and eleven checked claims
    When I read the lens handoffs on a device with no claims
    Then all four product checks still lack a local claim despite the eleven historical marks
    And conductor and storage checks can proceed while the version policy is unsettled
    And checking both schools on screen needs both results while planning can proceed independently
    And the ballot waits for the within-school check and that check lists the ballot as affected

  @concern:meaning-reconciliation
  Scenario: Keep the distinction between two readings of unattended work
    Given a second device found one build job without prompting and a live session agreed to run it
    When I compare that reading with execution without a live session
    Then I count one unprompted discovery and have no proof of execution without a live session
    And the comparison changes no station acceptance

  Scenario: A checklist does not establish that a feature survived reconciliation
    Given I start with the doorway naming plan
    When I ask for convergence with one station per page
    Then I see one station and a progress summary for all nine, with no measure of how much original scope survived
    And the reading separates local progress from household reports and grants no acceptance

  @regression
  Scenario: An unsupported check mark stays visible when I step back to the inventory
    Given I start with the doorway naming plan
    When I mark the design complete in a copy with no delivery evidence
    Then the plan and the inventory both show eight of nine stations with a clear local status
    And all nine still have no local claim

  @concern:meaning-reconciliation @regression
  Scenario: Finding the twelfth chapter does not establish custody
    Given the Resiliency plan identifies the chapter outside the eleven historical results
    When I compare custody admission before and after each source changes
    Then the two readers agree on the missing evidence and recover when the sources return
    And the comparison changes no station acceptance
