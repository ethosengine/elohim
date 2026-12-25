@e2e @devflow @act:host @requires:epr-cli @local @wip @concern:sprint-lands-each-closure-once
Feature: A device carries a sibling's gate miss unattended, under its steward's grant, and answers for it
  Matthew develops on more than one of his own devices. When one device hands work over and its gate has
  no evidence yet, another of his devices can run that gate while no session on it was told to. Nothing
  runs unattended in his name unless he said so: his words grant it, for a short time, and the grant can
  be traced back to the session in which those words were recorded. Each run reads as the device's work, not as Matthew's own
  labour. His grant is enough for a carry to start: no agent has to say yes first. The live agents on that
  device are told of each carry, and one of them, asked while it runs, says what the carrier is doing.

  Words used below:
  - A MISS is a gate result a device posts when it has no evidence yet for the exact inputs of a gate. It
    names the commit, the gate and the KEY: a fingerprint of everything the gate reads. Some records call
    the same fingerprint the CLOSURE.
  - A VERDICT is the recorded outcome of one gate run for one commit and key: passed or failed.
  - CARRYING a miss means another device runs that gate for that commit and records the verdict, so the
    device that posted the miss can reuse it instead of running the gate again. When a carry is declined,
    or no device carries the miss, nothing is lost: the device that posted it runs the gate itself when it
    lands, as it would with no carrier at all.
  - The CARRIER is the background process on a device that carries misses with no session driving it. It
    runs under the device SUPERVISOR, the process that keeps a device's background services running.
  - A GATE is one named check a change must pass before it lands (the "orchestrator" gate, for instance, runs
    the tests of the build orchestrator). A gate's RECIPE is the commands the gate runs, taken from the commit
    being checked. The recipe is the first code from that commit that runs, so a carry declined before its
    recipe ran none of that commit's code.
  - The LIVE CORPUS GATE, "eprfs-live-corpus", checks the repository's own documents. Its DRIVER is the
    program that runs its five test programs and counts the tests that passed in each. A PRODUCE is the
    signed record of one such run. A USE records which Produce another device relied on when it skipped
    that run.
  - The LEDGER is the list of records each device keeps and exchanges with Matthew's other devices. Misses,
    carry claims and verdicts travel in it, so a carrier finds a miss there without a note from anyone.
  - The LANDER is the hand-over step that moves work onto the shared integration branch. Before running a
    gate itself it looks for a verdict a sibling carried, and reuses it only if it can vouch for it.
  - A HAND-OVER BRANCH is a branch one of Matthew's devices pushes so another device can pick the work up;
    its name starts with "self/".
  - A GRANT is Matthew's permission for one device's carrier to carry, recorded with his own words, the
    session and time it was recorded, the gates and branches it covers, and an expiry at most 24 hours
    ahead. A grant cannot cover the shared branches "dev" or "main": landing work there is the lander's. It can be recorded only in the main conversation of a session on the device that will carry,
    not by a helper agent that session started. The carrying device keeps it as two things that must agree:
    the CLAUSE, which holds his words, and the PERMISSION the carrier reads (which device, which gates and
    branches, until when). Before each carry, the carrier checks that the two agree. His words stay on that device: what other devices receive is a record of the permission, signed
    by the carrying device's key, that points at the clause without carrying the words. He can revoke a grant before it expires, in the same
    way he gave it.
  - The ANSWERING SESSION is a live agent session on the carrying device that answers for a carry when
    asked. A session is MOORED on a device when it has registered there and receives the notes addressed
    to it.
  - The ACKNOWLEDGE SETTING is part of the rules that all of Matthew's devices share. It says what a carry
    needs besides a grant. Set to "grant", the carrier asks nobody, tells each moored session,
    and stops the gate when the grant ends. Set to "session", the carrier waits 120 seconds for a live
    session to acknowledge the carry, and with none it declines the carry as "unanswered". A run that a
    session acknowledged may finish after the grant has ended, unless it uses the household, but no lander
    reuses a verdict recorded after that end.
  - A session's MAIN CONVERSATION is the one Matthew types into; a HELPER AGENT is another agent that
    session starts to do part of its work, and it does not talk with him directly.
  - A FEEDBACK ITEM is a record addressed to a person, kept on the device, that the next session to open
    there shows them until they have read it.
  - A STANDING device is one that Matthew's device roster, the list of devices he has admitted as his own,
    binds to him. The carrier checks the device that posted a miss against that roster before anything else.
  - A CARRY CLAIM is the record a carrier writes when it takes a miss, or declines one with a reason. A
    declined carry is born expired: its claim is already past its end when it is written, so no device waits
    on it. A carry claim, and the verdict it leads to, names an ACTOR (the person whose labour it was), a
    STEWARD (the person who answers for it) and a RUNNER (the device that did it). Machine work names no actor,
    so it never counts as anyone's own labour.
  - A grant ends before its expiry in one of two ways. Matthew REVOKES it, which is his own act in his own
    words. Or a live session on the carrying device checks the grant, finds that it does not hold, and
    records that it is VOID: that record says what failed and which session found it, and is never written
    as Matthew's act. The carrier makes the same check before it looks for a miss, and again before each carry
    and its gate. When the check fails before it looks, it carries nothing and says so in its log: it has
    taken up no miss, so it records no declined carry. When a check fails later, for a miss it has taken up,
    it records a declined carry. It voids nothing itself. Nothing is carried under a grant after it is revoked or void. A BREACH OBSERVATION is a record,
    kept on the carrying device, that a grant in Matthew's name failed that check; it names the session that
    recorded the grant.
  - The HOUSEHOLD of a device is the set of Matthew's running peers there that checks can be made against.
    Holding it is exclusive: a carried run borrows it, and gives it back when a person's session on that
    device asks for it, because the device is there for the people who work on it.
  - Each device has a setting for whose verdicts its landings reuse. Set to reuse only GRANTED RUNS, it asks
    for every carried verdict whether a grant covered the run, and runs the gate itself when none did.

  Background:
    Given two standing devices of Matthew, "laptop" and "workstation"
    And "workstation" runs a carrier under its device supervisor, and "laptop" runs none
    And an answering session is moored on "workstation" and reading each note addressed to it as it arrives
    And the acknowledge setting is "grant"

  Scenario: a granted carrier carries a miss without asking any session, and the record names who did what
    Given Matthew said, in a session on "workstation", that its carrier may carry orchestrator gates on his hand-over branches for the next eight hours
    And that session's main conversation recorded the grant with his words
    And no session on "workstation" was given notice of the coming hand-over
    When "laptop" hands over a branch and posts a miss for its orchestrator gate
    Then the answering session is told of the carry and is not asked to acknowledge it
    And the carrier runs the gate and records a verdict for the exact commit and key the miss named
    And the carry claim and the verdict name no actor, so the work is not counted as Matthew's own labour
    And they name Matthew as the steward who answers for it
    And they name "workstation" as the runner
    And they cite the grant
    And on "laptop", Matthew can read who carried it, under which grant, until when, and how it ended
    And the grant record "laptop" received points at Matthew's words and does not contain them

  Scenario: with no live answering session, a granted carry still runs, and its record says so
    Given a valid grant for the carrier on "workstation"
    But no session is moored on "workstation"
    When "laptop" posts a miss the grant covers
    Then the carrier runs the gate and records a verdict for the exact commit and key the miss named
    And the record of that run says that no session acknowledged it

  Scenario: when the setting asks for a session and none answers, the carrier declines instead of running alone
    Given the acknowledge setting is "session"
    And a valid grant for the carrier on "workstation"
    But the answering session on "workstation" has stopped reading its notes
    When "laptop" posts a miss the grant covers
    Then no acknowledgement arrives within 120 seconds
    And the carrier records a declined carry with the reason "unanswered" and runs nothing
    And the declined carry is already expired when it is recorded
    And no device waits on it

  Scenario Outline: a miss outside the grant's bounds is declined before any of its code runs
    Given a valid grant for the carrier on "workstation" that covers orchestrator gates on hand-over branches
    When a miss arrives that <differs>
    Then the carrier records a declined carry with the reason "<reason>"
    And it declined at the step that checks it, before the gate's recipe from that commit ran

    Examples:
      | differs                                                        | reason            |
      | was posted by a device that does not stand for Matthew         | signer            |
      | names a commit not reachable from a branch the grant names     | ref               |
      | names a key that differs from the key the carrier recomputes   | key               |

  Scenario: a miss for a gate the grant does not name is left alone
    Given a valid grant for the carrier on "workstation" that covers orchestrator gates on hand-over branches
    When "laptop" posts a miss for another gate
    Then the carrier does not take it up, so it runs nothing and records no declined carry
    And the miss stays open for a device whose grant does name that gate

  Scenario Outline: a grant recorded anywhere but the carrying device's main conversation is refused
    When <where> tries to record a grant for the carrier on "workstation"
    Then the grant is refused with the reason "<reason>"
    And the carrier carries nothing under it

    Examples:
      | where                                                   | reason                      |
      | a helper agent started by a session on "workstation"    | not the main conversation   |
      | the main conversation of a session on "laptop"          | not the carrying device     |

  Scenario Outline: a grant asked for beyond its limits is refused when it is recorded
    When Matthew's session on "workstation" records a grant that <asks>
    Then the grant is refused with the reason "<reason>"
    And the carrier carries nothing under it

    Examples:
      | asks                                                 | reason        |
      | expires more than 24 hours after it is recorded      | too long      |
      | covers branches that include "dev" or "main"         | shared branch |

  Scenario: with no grant, the carrier carries nothing
    Given no grant for the carrier on "workstation" has been recorded
    When "laptop" posts a miss for its orchestrator gate
    Then the carrier runs nothing and says in its log that it has no grant that holds
    And it records no declined carry, because it took up no miss

  Scenario: a grant that does not match its own record is void, and traced to the session that wrote it
    Given a session on "workstation" recorded a grant whose permission covers more gates than its clause
    And no miss the grant covers has arrived yet
    When the answering session checks the grant
    Then the check fails, and that session records that the grant is void and which check failed
    And that record is not written as an act of Matthew's
    And no declined carry is recorded, because there was no miss to decline
    And the carrier carries nothing under that grant afterwards
    And a breach observation on "workstation" names the session that recorded the grant
    And a feedback item addressed to Matthew, saying a grant in his name did not check out, is recorded

  @requires:carrier-address
  Scenario: when asked what it is doing, the answering session answers for the carry
    Given the carrier on "workstation" is carrying a miss under a valid grant
    When a session on "laptop" asks "workstation" what its carrier is doing
    Then the answering session replies with the gate, the commit, the grant and its expiry, and Matthew as the steward who answers for it
    And the reply is built from the carry's own records, so it is right even when the answering session started after the carry began

  Scenario: a grant Matthew revokes carries nothing after he revokes it
    Given a valid grant for the carrier on "workstation" that covers orchestrator gates on hand-over branches
    When Matthew revokes the grant in a session on "workstation", in his own words
    And "laptop" then posts a miss the grant would have covered
    Then the carrier runs nothing and says in its log that the grant did not hold
    And it records no declined carry, because it took up no miss

  Scenario: an expired grant carries nothing
    Given a grant for the carrier on "workstation" that expired an hour ago
    When "laptop" posts a miss the grant would have covered
    Then the carrier runs nothing and says in its log that the grant has expired
    And it records no declined carry, because it took up no miss

  Scenario: a gate that is still running when its grant ends is stopped and leaves no verdict
    Given a valid grant for the carrier on "workstation"
    And the carrier is running the gate for a miss that "laptop" posted, and no session acknowledged the carry
    When the grant expires before the gate has finished
    Then the carrier stops the gate
    And no verdict is recorded, so the gate does not count as failed
    And the carrier records a declined carry that says the run was stopped
    And "laptop" can run the gate itself without waiting

  Scenario: a person who wants the household gets it back from a run that was carried for another device
    Given a valid grant for the carrier on "workstation" that covers a check of the running household
    And the carrier is running that check against the household on "workstation"
    When a session on "workstation" asks for the household
    Then the session is told until when the run could last, that it was told to give way, and when to ask again
    And the carrier ends the run and gives the household back
    And no verdict is recorded, so the check does not count as failed
    And the carrier records a declined carry that says the household was wanted here
    And no carrier takes the household again before that session has had it, has ended, or five minutes have passed

  Scenario: a carried run in the household ends with its grant, even when a session acknowledged it
    Given the acknowledge setting is "session", and the answering session acknowledged a carry on "workstation"
    And that carry is running a check against the household on "workstation"
    When its grant expires before the check has finished
    Then the carrier ends the run and gives the household back, without anyone asking for it
    And no verdict is recorded, so the check does not count as failed

  Scenario: a lander does not reuse a verdict whose grant expired before the verdict was finished
    Given the acknowledge setting is "session", and the answering session acknowledged a carry on "workstation"
    And its grant expired before the gate finished, so the verdict was recorded after the expiry
    When "laptop" lands the branch and finds that carried verdict
    Then the lander does not reuse it
    And the reason it gives is that the grant was not valid when the verdict was recorded
    And the lander runs the gate itself

  Scenario: a sibling relies on the exact signed run of the live corpus gate
    Given the workstation holds a valid grant for "eprfs-live-corpus" on "self/*"
    When the laptop hands over a matching miss and the workstation finds it in the ledger, with no note from any session
    And each of the driver's five test programs passes at least one test
    Then the workstation publishes a signed Produce after checking once more that the grant holds and that its checkout is still the commit it was asked about
    And the laptop checks the five counts, the driver, the key, the commit, the carry and the grant
    And the landing reports "independence: sibling", which says that another of Matthew's devices ran the gate
    And the laptop records a Use naming that Produce and its output

  Scenario: a live corpus run whose record was not published does not count as a carried success
    Given all five test programs passed on the workstation for a miss its grant covers
    When publication of the signed Produce is interrupted before confirmation
    Then the carrier records the publication failure
    And it emits no fallback verdict for that run
    And a laptop set to reuse only granted runs refuses that run even if a late verdict arrives
    And it runs the gate locally and records no Use for that verdict
