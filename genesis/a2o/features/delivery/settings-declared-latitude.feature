# Design: genesis/docs/superpowers/specs/2026-12-31-setting-declaration-and-latitude-design.md §2, §5-§9.
# Plan: genesis/docs/superpowers/plans/2026-12-31-settings-as-elected-releases-plan.md. Every scenario
# is held (@wip) until the plan's station named above it lands. Station names are for the people
# building this; a reader of the story can pass over them.
@e2e @delivery @wip @concern:settings-change-by-election @requires:household-nodes @act:i
Feature: People can set their own machines differently, within limits everyone can read

  matthew, jessica and james are one household. Each runs a peer: a program on
  their own machine that keeps their data and serves the apps they use. Their
  machines are not alike. james's is an old laptop with a small disk.

  A setting is one adjustable choice in how a program behaves. One setting
  says how many past versions of an app a peer keeps, in case someone needs to
  go back to one. The household has chosen twelve. For james's disk that is
  too many.

  Four voices can speak to a setting. The program's author gives a default.
  The network, meaning everyone whose peers run this software together, can
  have a value of its own. A community that uses the software together, such
  as a household or a co-op, can choose its own. And the owner of a machine
  can choose for that machine. The nearest voice wins: the owner's before the
  community's, the community's before the network's, and the network's before
  the default. Protections, described below, are the exception: for those the
  strictest voice wins. Each voice has people who act for it: here matthew acts for the
  household and for the food co-op, and each person acts for their own
  machine. Today the people who founded the network act for it; a way for its
  members to decide together is still to come.

  A community's choice about its own things, such as how its rota looks,
  applies only where that community's things are used. A choice about a whole
  machine, such as how many versions it keeps, can come from only one
  community, which the machine's owner picks. Here each has picked the
  household.

  The author also decides, for each setting, which of these voices may choose
  and how far they may go. That is the setting's declaration, and it comes
  with the program, so anyone can read it. For the number of past versions, a
  community or an owner may choose anywhere from two to fifty.

  The network and a community each publish their choices as a set: a signed,
  dated list of values with the reasons for them. Making an earlier set
  current again is how they go back. If a set does not mention a setting, the
  next voice's value applies.

  An ordinary set from a community or the network needs one witness before
  peers take it up: a signed record from a machine that did not write the set,
  saying it ran the set on a trial copy, away from anyone's real data, and saw
  it work. The story in settings-elected-release.feature follows an ordinary
  set through its witness, and the scenarios below mention witnesses only where
  they matter. A person's choice for their own machine needs none.

  Some settings protect people, and their declaration calls them protections.
  One decides what a peer does with a message whose signature it cannot
  confirm. It has three levels. At "off" the peer accepts the message
  silently, at "report" it accepts the message and tells its owner, and at
  "enforce" it turns the message away. Raising it has a price: a friend who
  has just changed phones may be turned away along with the strangers.

  The declaration also says who is at risk if the protection is lowered. For
  this one it is other people too, because the household shares what its peers
  accept. So the strictest level wins among the network, the community and
  the owner, not the nearest, and no one may go below a level set by a wider
  voice. While the network has not chosen, the author's default counts as its
  level.

  Any owner may raise it on their own machine, with no other machine
  reachable, giving a reason and a day to look at it again, and may take that
  raise back. The day is a reminder and not an end.

  Those who act for a community or the network may raise a protection for
  everyone in it. A lasting raise is an ordinary set. When there is no time to
  wait for a witness they may make an urgent raise, which ends by itself on a
  date they set. Everyone it covers is told why and can object, and they can
  all read the objection beside the raise. The declaration limits how many
  days of any month urgent raises may fill. Within that limit, more time needs
  new evidence and the agreement of someone who had no part in the raise.

  When a community's level harms someone it was not meant for, those who set it
  can correct it for that one person, and it stays in place for everyone else.
  A correction is a signed finding that the protection was applied to the
  wrong person. A second person must agree to it. Everyone the protection
  covers is told that there is one, but not whom it is for. Anyone a peer
  turns away is told so, and told how to ask for a correction. If they get
  one, they can read it.

  Lowering a protection for everyone is slow on purpose. A community may take
  back what it added, in an ordinary set. Only the network can lower its own
  level. It needs a set that names the lower level, witnesses from two
  different machines, and a notice of seven days in which people can object. There is no faster way,
  even in an emergency. Going back to an earlier set, or withdrawing a value,
  needs the same if it would leave the network's level lower. A network set
  that leaves out a protection the network has raised is always refused.

  Some protections guard only the owner of a machine. One keeps a private note
  for some days after its owner deletes it, in case they change their mind. No
  one else is at risk, so an owner may lower it as well as raise it, and their
  own choice wins.

  A value that turns out to do harm can be withdrawn by the people who act for
  the voice that chose it. That voice's sets can never bring it back, even
  when an earlier set that holds it becomes current. The next wider voice's
  value applies instead. An owner may still choose the same value for their own
  machine.

  No setting may single out a person. A setting is about a machine or a
  community. Only a correction names someone, and it can only make a
  protection easier on them.

  The owner of a peer can read every setting with its value, who chose it and
  why. Someone outside the household can learn only which of the network's
  sets a peer runs, and whether anything on that peer differs from it: yes or
  no, and nothing about what, or whose choice it was. This design accepts one
  limit to that: if a household keeps to the network's values, a yes from one
  of its peers does suggest that its owner, or another community they belong
  to, chose something.

  Background:
    Given matthew, jessica and james each run a peer in one household
    And the network's own value is ten past versions
    And matthew, acting for the household, has chosen twelve
    And the setting's declaration lets a community or an owner choose from two to fifty

  # Station Two-households.
  Scenario: james keeps fewer versions because his disk is small
    Given an app has twelve past versions on every peer
    When james sets his own peer to keep five, with the reason "small disk"
    Then james's peer holds only the newest five, and matthew's and jessica's peers keep twelve
    And james can read that the number is his own choice, that the household's is twelve, and his reason
    And someone outside the household who asks all three peers gets the same answer from each: it differs from the network's set
    And nothing in those answers shows that james chose differently from the household

  # Station Two-households.
  Scenario: A later household decision does not quietly undo james's
    Given james has set his own peer to keep five
    When matthew changes the household's number from twelve to fifteen
    Then matthew's and jessica's peers keep fifteen, and james's peer still keeps five
    And james can read that the household's number is now fifteen

  # Station Two-households.
  Scenario: A choice outside the limits is refused, and the limits are named
    Given james can read in the setting's declaration that an owner may choose from two to fifty
    When james tries to set his own peer to keep one
    Then his peer refuses, and says the number may be from two to fifty
    And his peer still keeps twelve

  # Station Layers-resolved.
  Scenario: Only one community decides for a whole machine, and the machine's owner picks it
    Given a food co-op that matthew and jessica belong to
    And jessica has picked the household as the community that decides for her whole machine
    When matthew, acting for the co-op, chooses twenty past versions
    Then jessica's peer still keeps twelve
    When jessica tries to pick the co-op as well as the household
    Then her peer refuses, and says that only one community can decide for a whole machine
    When jessica picks the co-op in place of the household
    Then jessica's peer keeps twenty, and matthew's and james's peers keep twelve

  # The protections below are other settings. The number of past versions plays no part in them.
  # Station Step-down-costs-more.
  Scenario: jessica makes her own machine stricter with no other machine reachable
    Given a protection, which is a different setting from the number of past versions, decides what a peer does with a message whose signature it cannot confirm
    And the network's level for messages a peer cannot confirm is "report"
    And jessica's machine can reach no other machine
    When jessica raises her own peer to "enforce", with a reason and a day to look at it again
    Then her peer says it is at "enforce"
    When her machine can reach others again, and a message arrives whose signature her peer cannot confirm
    Then her peer turns the message away
    When that day has passed
    Then her peer reminds her to look at the choice again
    And her peer is still at "enforce"
    When jessica takes back her own choice
    Then her peer is at "report", the network's level

  # Station Step-down-costs-more.
  Scenario: Neither an owner nor a household can go below the network's protection
    Given the network's level for messages a peer cannot confirm is "report"
    When james tries to set his own peer to "off"
    Then his peer refuses, and says that an owner cannot go below the network's level, because other people are at risk
    And james's peer is still at "report"
    When matthew, acting for the household, tries to set the household's level to "off"
    Then the peers refuse, and say that a household cannot go below the network's level
    And all three peers are still at "report"

  # Station Step-down-costs-more.
  Scenario: Until the network chooses, the author's default is the level no one may go below
    Given another protection makes a newly added device wait before it can read what the household shares
    And its declaration says that other people are at risk, that a longer wait is stricter, and that the default is one day
    And neither the network nor the household has chosen a wait
    When matthew, acting for the household, tries to set no wait at all
    Then the peers refuse, and say that the default of one day counts as the network's level until the network chooses
    When james tries to set no wait on his own peer
    Then his peer refuses for the same reason
    And all three peers still make a new device wait one day
    When james raises his own peer to three days, with a reason and a day to look at it again
    Then james's peer makes a new device wait three days, and matthew's and jessica's peers one day

  # Station Step-down-costs-more. The strictest voice here is not the nearest one.
  Scenario: A household's stricter choice covers a machine whose owner chose less
    Given the network's level for messages a peer cannot confirm is "off"
    And james has raised his own peer to "report"
    When matthew, acting for the household, raises the household to "enforce", with the reason "strangers have been writing to us"
    Then all three peers are at "enforce"
    And james can read that the household's choice is in force, that his own was "report", and the household's reason
    When james asks his own peer to run at "report" all the same
    Then his peer refuses, and says that an owner cannot go below the household's level

  # Station Step-down-costs-more.
  Scenario: The household raises a protection in a hurry, and the raise ends by itself
    Given the network's level for messages a peer cannot confirm is "report"
    And the setting's declaration lets urgent raises fill at most three days in any month
    When matthew, acting for the household, makes an urgent raise to "enforce" for two days, with the reason "someone is writing to us in jessica's name"
    Then all three peers are at "enforce", though no witness has been signed
    And jessica and james can each read who raised it, why, when it ends and how to object
    When james objects, saying "my teacher cannot reach me"
    Then matthew, jessica and james can each read his objection beside the raise
    And all three peers are still at "enforce"
    When matthew tries to make the raise last one day longer, with no new evidence and no one else's agreement
    Then the peers refuse, and say that a longer raise needs new evidence and the agreement of someone who had no part in it
    When the two days have passed, and james's machine can reach no other machine
    Then all three peers, james's among them, are at "report"

  # Station Step-down-costs-more.
  Scenario: An urgent raise is given one more day, for new evidence and with a second person's agreement
    Given the network's level for messages a peer cannot confirm is "report"
    And the setting's declaration lets urgent raises fill at most three days in any month
    And matthew, acting for the household, has made an urgent raise to "enforce" for two days, the first this month
    And james had no part in that raise
    When matthew asks for one more day, showing a message sent in jessica's name that morning, and james agrees
    Then all three peers stay at "enforce" when the two days have passed
    And jessica and james can each read the new evidence, who agreed and the new end date
    When matthew asks for a fourth day, with more new evidence, and james agrees
    Then the peers refuse, and say that urgent raises have filled their three days, so only an ordinary set can keep the level
    When the third day has passed
    Then all three peers are at "report"

  # Station Step-down-costs-more.
  Scenario: A friend who was turned away is let in, and the protection stays
    Given the network's level for messages a peer cannot confirm is "report"
    And the household's level is "enforce"
    And nancy, a neighbour, has a new phone whose signature the household's peers cannot confirm
    When nancy writes to jessica from her new phone
    Then jessica's peer turns the message away, and nancy is told so and told how to ask for a correction
    When nancy asks for a correction, and jessica calls on her and sees the new phone for herself
    And matthew, acting for the household, corrects the protection for nancy's new phone, with the reason "jessica saw it in nancy's hand"
    And jessica agrees to the correction
    And nancy writes again from her new phone
    Then jessica's peer accepts the message
    And nancy can read the correction and its reason
    And james is told that the household has made one correction, though not for whom
    And no one outside the household but nancy can learn of the correction from the household's peers
    When a message arrives from someone else whose signature the peers cannot confirm
    Then jessica's peer turns it away

  # Station Step-down-costs-more.
  Scenario: james lowers a protection that guards only him
    Given a protection keeps a private note for some days after its owner deletes it
    And its declaration says that only the owner is at risk, and lets them choose from none to thirty days
    And the network's level is seven days, and the household's is fourteen
    When james sets his own peer to keep deleted notes for no days, with the reason "when I delete it I mean it"
    And james and jessica each delete a private note
    Then james's note is gone from his peer
    And jessica can still bring hers back on her peer

  # Station Step-down-costs-more. The author's default for this protection is "off", so a set that
  # leaves the setting out would lower it.
  Scenario: The network can lower a protection only openly, slowly, and with more witnesses
    Given the network's level for messages a peer cannot confirm is "report"
    And the author's default for that setting is "off"
    And jessica has raised her own peer to "enforce"
    When a new network set leaves the setting out, and two machines have each signed a witness for it
    Then all three peers refuse the whole set, and say that leaving the setting out would lower a protection to the default of "off" without saying so
    And all three peers stay at the levels they had
    When the network goes back to an earlier set that said "off", and only one witness has been signed for doing so
    Then all three peers refuse, say that lowering a protection needs two witnesses, and stay at the levels they had
    When a new network set says "off" at once, calling it an emergency, and two machines have each signed a witness for it
    Then all three peers refuse, and say that lowering a protection needs seven days' notice
    When a new network set says "off" after seven days' notice, with its reason, and two machines have each signed a witness for it
    Then each owner is told that the network will lower a protection, when, why and how to object
    And all three peers stay at the levels they had
    When the seven days have passed
    Then matthew's and james's peers are at "off", and jessica's peer is still at "enforce"
    And jessica can read that the network's level is now "off", and that her own choice is stricter and so still counts

  # Station Withdrawn-stays-withdrawn.
  Scenario: A number found to be harmful does not come back by going back
    Given an earlier household set kept forty
    And matthew has withdrawn forty for the household, with the reason "it filled jessica's disk"
    When matthew makes that earlier household set current again
    Then all three peers keep ten, the network's number
    And each peer says that forty was withdrawn, and why
    When james sets his own peer to keep forty, with the reason "I have a bigger disk now"
    Then james's peer keeps forty, and matthew's and jessica's peers keep ten

  # Station One-bundle-two-communities.
  Scenario: Two communities run the same app with different settings
    Given a food co-op that matthew and jessica belong to and james does not
    And the household and the co-op use the same version of a rota app, for sharing out jobs
    And the rota app's own default is to show one week
    And neither the network nor the household has chosen anything for the rota
    And matthew, acting for the co-op, has set its rota to show four weeks, with the reason "we plan by the month"
    When jessica opens the co-op's rota
    Then it shows four weeks, and she can read that the co-op chose that and why
    When jessica opens the household's rota on the same machine
    Then it shows one week

  # Station One-bundle-two-communities.
  Scenario: A community cannot aim a setting at one member
    Given a food co-op that matthew and jessica belong to
    And matthew, acting for the co-op, has set its rota to show four weeks for everyone
    When matthew tries to make the co-op's rota show one week for jessica alone
    Then the change is refused, and the reason given is that a setting may not single out a person
    And the co-op's rota still shows jessica four weeks
