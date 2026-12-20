@e2e @devflow @concern:sprint-lands-each-closure-once @act:host @local @wip
Feature: A receiving steward resumes a private landing after losing the receiver
  As the steward receiving two competing changes while the forge is offline
  I want to retain verified parts of the transfer through a restart
  So I can finish the landing without sending either change twice or losing the other proposal

  Background:
    Given two devices trust one another for a disposable trial with ten private branch heads
    And the receiver and its offline mirror start with all ten heads at the same commit
    And the receiver signs a fresh challenge naming the base and an expiry time
    And the sender signs an offer for that challenge naming both devices, two competing tips and their merge
    And the offer identifies the ordered parts, exact size and digest of a pack containing those commits

  Scenario: The receiver restarts before accepting the pack
    When the receiver stops after verifying and saving the first part
    Then every branch head still points to the base
    When the receiver restarts before expiry with the same signed offer
    Then it fetches only missing payload bytes and verifies the assembled pack against the offer
    And it validates the objects in quarantine before advancing any head
    When the two tips race to replace the base at each of the ten heads
    Then exactly one tip wins at each head and the receiver retains both proposals
    And the steward sees the duration of each race and the bytes saved by resuming
    When the receiver advances every winning head to the merge and restarts again
    Then the returning mirror can fast-forward all ten heads from the base to the merge
    When the sender replays the original signed offer before expiry
    Then the receiver refuses the replay without moving any head or leaving objects in quarantine

  Scenario: A different offer tries to use the saved progress
    Given the receiver has saved one verified part
    When the sender submits a newly signed offer for a different merge under the same challenge
    And its ordered parts, size and digest match the replacement pack
    Then the receiver refuses to resume and leaves all ten heads at the base
