@e2e @devflow @act:host @requires:epr-cli @concern:runtime-upgrade-propagation @wip
Feature: A device checks a runtime release while its owner is away
  Matthew wants a new release to prove it can exchange updates while the current
  peer keeps serving. A new session can use a promoted release while an existing
  session keeps its pin. He can read the outcome when he returns.

  Scenario: The peer keeps serving through an unattended upgrade
    Given my device follows EPR and permits unattended installation
    And a sibling offers a newer verified release
    When the daemon finds it without a session starting
    Then the installed peer keeps serving while Ark tries the candidate in isolation
    And promotion waits for sustained readiness and fresh peer exchange
    And the receipt names the previous release, candidate and outcome

  Scenario: A failed candidate cannot displace the serving release
    Given the device has a serving peer and an open session pinned to its release
    When a new peer dies during its trial
    Then the previous peer is serving and the session keeps its pin
    And the failure and recovery are visible in update status

  Scenario: A quiet device recovers its supervisor
    Given the peer has found a newer Ark release on a quiet device
    When the replacement fails to restore a previously ready child
    Then the previous Ark takes over and the device records the failed release

  Scenario: Session arrival respects a supervisor's refusal
    Given Ark can try a newer EPR release
    When the session starts and Ark refuses that trial
    Then arrival keeps the installed release without retrying through the legacy path
