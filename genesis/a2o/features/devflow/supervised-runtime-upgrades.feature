@e2e @devflow @act:host @requires:epr-cli @concern:runtime-upgrade-propagation @wip
Feature: A device checks a runtime release while its owner is away
  Matthew relies on the EPR peer to exchange updates with his other devices.
  Ark supervises that peer. Matthew wants upgrades to leave his open sessions
  on the versions they started with and to see what changed when he returns.

  Background:
    Given my device follows EPR and permits unattended installation
    And Ark is supervising a serving EPR peer

  Scenario: A successful trial upgrades the peer and future sessions
    Given an idle session is pinned to the installed release
    And the device reports all sessions idle
    When the serving EPR peer finds a newer verified EPR release from a sibling
    Then the installed peer keeps serving while Ark tries the candidate in isolation
    And after the candidate serves and exchanges fresh updates for at least 120 seconds Ark promotes it
    And the device verifies the promoted peer is serving after restart
    And update status names the previous release and the successful replacement
    And a new session uses the replacement while my idle session keeps its original release

  Scenario: A failed candidate cannot displace the serving release
    Given an idle session is pinned to the installed release
    And Ark is trying a new peer in isolation while the installed peer serves
    When the new peer dies during its trial
    Then the previous peer keeps serving and the session keeps its pin
    And update status names the failed candidate and confirms the previous release is serving

  Scenario: The device restores service after a supervisor upgrade fails
    Given the device reports all sessions idle
    And the peer has found a newer Ark release that my device follows
    When the replacement supervisor fails to bring the peer back into service
    Then the previous Ark takes over and the EPR peer serves again
    And the device records which Ark release failed and which one restored service

  Scenario: Session arrival respects a supervisor's refusal
    Given Ark can try a newer EPR release
    When I start a session and Ark refuses that trial
    Then the session starts on the installed release
    And the session does not try to install the refused release on its own
