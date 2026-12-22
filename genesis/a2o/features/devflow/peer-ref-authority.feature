@e2e @devflow @concern:sprint-lands-each-closure-once @act:host @requires:epr-cli @local @wip
Feature: A device moves a shared branch only for a change it can vouch for itself
  Dana develops on several devices of her own. Usually a forge, the hosted service that keeps the shared
  copy of the code, decides which changes may join a shared branch. When the forge cannot be reached, her
  devices can still exchange work directly. Then each device that keeps a copy of the branch must decide
  for itself, from records it already holds, so that an outage is not a way around her rules.

  Words used below:
  - A PROPOSING device offers a change. A KEEPING device holds a copy of the shared branches and decides
    whether one of them moves.
  - A branch MOVES when it stops pointing at one version of the code and starts pointing at a newer one.
  - Dana's DEVICE LIST names the devices she accepts as her own. Each keeping device holds its own copy
    and decides from that copy. She can RETIRE a device by marking it on the list.
  - A PERMISSION is Dana's recorded word that one device may propose changes to certain branches until a
    stated time.
  - A TEST RECORD says that one exact version of the code passed or failed its tests, and which device
    ran them. A pass counts only from the device that proposes the change. A failure counts from any
    device on the device list.
  - A CHALLENGE is what a keeping device sends to invite an offer. It names the version its branches start
    from and an expiry time, and the keeping device signs that starting version together with it.
  - An offer is ACCEPTED when the keeping device has checked it and saved its changes. No branch has moved
    yet: every later move is checked again.

  - A COMBINED VERSION contains the content of both changes.

  None of these stories touches the team's real branches.

  Background:
    Given a throwaway copy of the code with ten practice branches, all at the same starting version
    And two keeping devices, "study" and "attic", that each hold their own records
    And two proposing devices, "laptop" and "desktop", that are on both device lists
    And "laptop" and "desktop" each hold a permission for the practice branches that has not ended
    And each keeping device has sent both proposing devices a challenge that has not expired
    And the forge cannot be reached

  Scenario: Two devices propose competing changes, and neither change is lost
    Given "laptop" and "desktop" each made a different change to the same starting version
    And each device has a passing test record for its own change
    And "laptop" has combined the two changes into one version and has a passing test record for that too
    And "study" and "attic" have each received these records and an offer answering their own challenge
    When every connection between the devices is closed, so that each decides from its own records alone
    And each keeping device accepts its offer
    Then no practice branch has moved yet
    When both changes race to move each practice branch
    Then exactly one change wins on each branch
    And each keeping device still holds the change that lost
    When each keeping device moves its branches on to the combined version
    Then every practice branch on "study" and "attic" contains both changes

  Scenario Outline: A reason to refuse stops the branch on every keeping device
    Given "laptop" has sent "study" and "attic" an offer that is sound except that <problem>
    When "laptop" tries to move a practice branch on each keeping device
    Then each keeping device refuses and says that <reason>
    And the branch still points at the version it pointed at before
    And trying again without changing anything is refused for the same reason

    Examples:
      | problem                                                       | reason                                      |
      | Dana retired "laptop" on both device lists after acceptance   | the device is no longer accepted            |
      | the permission reached its end time after acceptance          | the permission is not valid at this time    |
      | no test record exists for that exact version of the code      | that version has not been tested            |

  Scenario: A refusal can be put right without starting again
    Given "study" refused an offer from "laptop" because the exact version offered had no test record
    When "laptop" runs the tests on that version, they pass, and the record reaches "study"
    Then "study" accepts the same offer in answer to the same challenge

  Scenario: A failed test that arrives late still counts
    Given "study" accepted an offer from "laptop" whose changes had all passed their tests
    When a record reaches "study" that "desktop" tested one of those changes and it failed
    Then "study" refuses to move any more branches to that change

  Scenario: Someone rewrites the challenge to give an old offer more time
    Given "study" signed a challenge that names a starting version and an expiry time
    When the saved challenge is replaced by one with a later expiry time
    And an offer arrives that matches the replacement
    Then "study" refuses because it never signed that challenge
    And no branch moves

  Scenario: A keeping device restarts after the challenge has expired
    Given "study" moved every practice branch to the combined version before the challenge expired
    When "study" restarts after the expiry time
    Then it can still show, from its own records, the signed starting version and both original changes
    And it can say which device proposed each change
    And it can bring an out-of-date copy of the branches forward to the combined version
    But it refuses to accept a new offer that answers an expired challenge
