@e2e @devflow @concern:private-feedback-loop @act:host @requires:epr-cli @local
Feature: A refused Brit command can be recorded after EPR becomes available
  Brit gives each invocation an opaque identifier and each kind of refusal a claim.
  When the recorder is busy, Brit queues this structured observation on Matthew's device.
  The queue contains no command line. Each workspace recovers its own observations.

  Scenario: A later command recovers a refusal queued while the recorder was busy
    Given Brit queued invocation "queued-command" with refused claim "brit/unsupported-form" in Matthew's workspace
    When Matthew runs a successful command in that workspace
    Then the recorder holds one refusal for "queued-command" under "brit/unsupported-form" and the queue is empty
    When Matthew retries the deferred drain
    Then the recorder holds one refusal for "queued-command" under "brit/unsupported-form" and the queue is empty
