@e2e @devflow @concern:runtime-upgrade-propagation @act:host @local @wip
Feature: A steward checks a private tool release before installing it
  As a steward preparing an update
  I want to retrieve every required executable into an empty store
  So I can check the proposed release without changing my running tools

  Scenario Outline: A verified release can be retrieved without a second build
    Given a tested <tool> build for the receiving device's architecture and instruction set
    And the steward has verified its source commit, compiler, build inputs and test evidence
    When the steward publishes a private release naming those inputs and the expected content identifier of each executable
    And retrieves that release into a new empty store
    Then the store makes <inventory> available together only after verifying all their bytes
    And the receiving device ran no build during retrieval
    And the report distinguishes passing tests, publication and retrieval from independent reproduction
    And the installed tool stays unchanged

    Examples:
      | tool | inventory          |
      | EPR  | epr and bin-launch |
      | Ark  | ark                |

  Scenario: A steward rechecks the archived Brit 0.4.3 release
    Given the steward has the previously accepted Brit release and its pinned executable identifiers
    When the steward republishes the archive privately and retrieves it into a new empty store
    Then brit, brit-build-ref, brit-rebase-retained and brit-verify must all match the archived identifiers
    And the report attributes the compiler and test results to the original release
    And the report leaves independent reproduction unmeasured
    And the installed tools stay unchanged

  Scenario: A failed retrieval leaves the previous installation usable
    Given a private EPR release requires both the executable and its launcher
    When retrieval stops after staging the executable and before staging the launcher
    Then neither file appears in the verified release directory
    And the steward can retry the same release without changing the installed EPR
