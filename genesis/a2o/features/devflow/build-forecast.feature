@devflow @local @act:host @concern:push-gate-pays-once @build-forecast
Feature: See distributed verification opportunities before pushing
  Scenario: An idle developer hears about a long gate once
    Given my build forecast has no pending work
    When the forecast adds a gate estimated at 683 seconds
    Then I receive one coordination notice and no permission to execute
    And a changed estimate for that gate produces no second notice

# F4 proof, step 1: no device carries this commit.
# F4 proof, step 4: a sibling carries this commit.
