@e2e @devflow @concern:runtime-upgrade-propagation @act:host @local @wip
Feature: A steward verifies a Brit release on a private test channel
  As a steward with two development devices
  I want to compare a release with the binaries my second device built
  So I can check what would be installed before changing either device

  Scenario: Publishing and reading a private release leaves the installed tool alone
    Given each device independently built the four Brit executables from the same commit
    And both builds used the release recipe and its pinned Linux build image
    And the receiving steward trusts the publishing device for this private trial
    When the publisher makes a manifest the first head of the private channel
    And the receiver retrieves that head by its signed announcement
    Then the receiver verifies the source, build method and target
    And each advertised content address matches the receiver's independently built executable
    And the advertised installation closure matches the receiver's independently computed closure
    And both closures include the rakia alias pointing to the brit executable
    And neither device switches its installed Brit

  Scenario: A different build of the same commit prevents staging
    Given a signed private head naming a release that passed its tests
    And the receiver built the same commit directly in its workspace
    When a workspace executable differs from its advertised content address
    Then the receiver refuses the release before making any staged installation available

  Scenario: Publication has its own outcome
    Given a tested release with no fulfilled commitments naming its source commit
    When publication fails because the private channel already has a head
    Then the test result stays green and the publication result is a refusal
    And the changelog reports missing provenance for that release
