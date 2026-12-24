@e2e @devflow @concern:way-reads-true @requires:epr-cli @act:host @wip
Feature: One reading says what a thing is for, what it promises and what nobody has answered
  As someone who depends on an app or a shared process that other people built
  I want its purpose, its promises and its open questions read out in plain words,
  each with the record it came from
  So that I can decide whether to rely on it, help with it or leave it, without
  first learning the dozen files its builders keep.

  A "way" is a short list of questions somebody cares about. Anyone can write one. Reading
  an app with a way answers its questions from records the work already keeps, such as the
  app's stated purpose, its promises and their checks, and any offer to share it. The reading is worked out each time
  and is not saved.

  Every answer says how well it is backed. "Shown" means there is current evidence. "Only said"
  means somebody declared it and this device has seen nothing that backs it up. "Not holding" means
  a check failed, or the promise's own record says it is broken or not proven yet. "Open" means
  nobody has answered, and "unread" means this device could not read the record.
  When several lines answer one question, it is only as well backed as the weakest of them.

  An answer also says whose word it is: its author's own, or vouched for by a steward,
  who is someone the community trusts to tend a thing and answer for it.

  # These scenarios use a throwaway repository with invented records. They prove how
  # the reading behaves, not that any real product is good.

  Background:
    Given a throwaway repository with a small app that states its purpose and declares two promises
    And one promise has a check that ran on the app as it is now and passed, on this device's record
    And the other promise has no check
    And the "common way", which is kept in that repository and asks these questions among others:
      | What is it for?                          |
      | What does it promise to keep doing?      |
      | How do we know?                          |
      | How do you leave, and what do you keep?  |

  Scenario: A person sees which promises are backed by evidence and which are only words
    When they read the app with the common way
    Then the answer to "What is it for?" is the app's own stated purpose
    And the promise with the passing check reads as shown
    And the promise with no check reads as only said
    And the answer to "What does it promise to keep doing?" reads as only said, as weak as its weakest promise
    And each line names the record it came from

  Scenario: A promise that only calls itself kept is not read as shown
    Given a third promise whose own file says it is kept and names a check
    And no run of that check is on this device's record
    When they read the app with the common way
    Then that promise reads as only said
    And the answer to "How do we know?" says its check was not seen to pass

  Scenario: A question nobody has answered is named instead of hidden
    Given nothing in the repository says how to leave the app
    When they read the app with the common way
    Then the answer to "How do you leave, and what do you keep?" reads as open
    And the reading gives no score, grade or percentage

  Scenario: A promise whose check has failed is not read as kept
    Given the first promise's check has since failed on record
    When they read the app with the common way
    Then that promise reads as not holding
    And the answer to "What does it promise to keep doing?" says some of it does not hold

  Scenario: Two communities ask different things of the same records
    Given a second way that asks who may take part and how disputes are settled
    When they read the app with the common way and then with the second way
    Then the two readings ask different questions
    And a promise that appears in both is traced to the same record
    And neither reading changes the app or the other reading

  Scenario: A device's word is not taken for a steward's
    Given the app's author has also offered the app to a neighbouring school, and nobody else has approved the offer
    When they read the app with the common way
    Then the offer reads as only said, and as its author's own word
    When a steward who did not write the offer approves it
    And they read the app again
    Then the line names that steward as having vouched for it
    And approvals from any number of the author's own devices would not have changed it

  Scenario: A record this device cannot open is not mistaken for a missing one
    Given a way that asks for a kind of record this device does not know how to read
    When they read the app with that way
    Then that question reads as unread, with the reason
    And it does not read as open

  Scenario: The reading works with no network and nobody else present
    Given they have read the app once with the common way
    And the device then loses its network connection
    When they read the app with the common way again
    Then the second reading is the same as the first
    And nothing was sent and nothing was saved
