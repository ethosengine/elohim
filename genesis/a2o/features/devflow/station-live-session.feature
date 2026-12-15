@devflow @concern:agents-arrive-briefed @concern:devices-share-one-berth @act:host @requires:epr-cli @local @station-live-session @station-roundtrip
Feature: Share only the station I am working on in my steward space
  Scenario: Expiring direct focus leaves my durable work available offline
    Given two devices of "matthew", "A" and "B", each with its own berth, its own key and its own peer daemon
    And matthew's roster admits both devices
    And both devices declare the same station "work/A"
    And a separately enrolled fixture device knows A's address but does not share its steward space
    And session "claude-1" is moored on device A and session "codex-1" is moored on device B
    And the link between the two devices is up, and each device has folded the other's current head
    When a moored contributor declares station work
    Then a signed focus reaches the other admitted device directly
    And renewing it leaves just one current focus
    And the device outside the space cannot receive that focus
    When the sender goes offline without withdrawing its work
    Then focus expires on the receiver and the original work intent survives
