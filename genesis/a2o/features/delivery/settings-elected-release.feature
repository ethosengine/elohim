# Design: genesis/docs/superpowers/specs/2026-12-31-setting-declaration-and-latitude-design.md §4.
# Plan: genesis/docs/superpowers/plans/2026-12-31-settings-as-elected-releases-plan.md. Every scenario
# is held (@wip) until the plan's station named above it lands.
@e2e @delivery @wip @concern:settings-change-by-election @requires:household-nodes @act:i
Feature: A household changes how its machines behave, and changes it back, without restarting anything

  matthew, jessica and james are one household. Each runs a peer: a program on
  their own machine that keeps their data and serves the apps they use.
  matthew looks after how the three peers are set up.

  A setting is one adjustable choice in how a program behaves. The one in this
  story is how many past versions of an app a peer keeps, in case someone
  needs to go back to one. The household keeps ten. When this story says a
  peer "keeps twelve", it means the peer is working to a limit of twelve and
  says so. The extra versions gather as apps are updated, and a peer clears
  the oldest by itself every few minutes when it holds more than its limit.
  Going back restores the setting and not the versions removed.

  matthew would like the household to keep twelve for a while. He does not
  want to visit three machines, and he does not want anyone's peer to stop
  while someone is using it. If keeping twelve turns out badly he wants ten
  back, just as easily. And if jessica asks him next month why her peer keeps
  twelve, the answer should be there to read.

  So a change of settings travels the way the household's software already
  does: on a channel, a named feed that peers follow. The household has one
  channel for software and one for settings. matthew writes a settings
  release: a signed, unchangeable record of the household's settings, all of
  them and not only the one he is changing, with his reason. He publishes it
  on the settings channel. The release a channel currently stands on is its
  head, and each peer takes up the head by itself. Each looks about once a
  minute, and the checks below allow five.

  A new settings release is only a candidate at first. james has agreed that
  his peer tries candidates before anyone else's does, which makes it the
  canary. Once it has run the candidate for a set time and stayed healthy, it
  signs a witness by itself, a record that the release worked there. A witness
  is the machine's word and not james's approval. If james objects he tells
  matthew, who decides. In this household one witness from a machine that did
  not write the release is enough, and james's peer is the one that usually
  gives it. A witness cannot be skipped here. The one exception, a setting that
  protects people and is raised in a hurry, belongs to another story. matthew
  can promote a candidate, which makes it the head, but no peer takes up a promoted release that has no
  witness. To go back, he makes an earlier release the head again. That is
  called a revert. An earlier release that was taken up already has its
  witness, so a revert waits for no new one. A release that never had a
  witness is refused then too, so if matthew promotes one by mistake, he goes
  back to the release before it or publishes the change again for james's peer
  to try. Each time matthew names a head, the channel records it as a new act,
  and a canary tries only candidates published after the last time matthew
  named a head. So to withdraw a candidate, matthew names the present head
  once more, and the canary goes back to it.

  matthew created the channel, and he alone may promote and revert on it.
  Each peer checks who published a candidate. It tries one only from someone
  who may promote on that channel. Here that is matthew.

  Following a channel means agreeing to run what arrives on it. Only the owner
  of a machine may agree to that, so no settings release can change which
  channels a peer follows. A release that tries to is refused whole. A release
  that says nothing about channels leaves them as they are.

  A doorway is a public web address through which a peer's apps reach the
  ordinary web. Doorway "alpha" runs on matthew's machine, and it takes its
  settings from matthew's peer. When pages are slow he wants to see where the
  time goes, so the doorway has a setting for how closely it times its own
  work. At "basic" it times each request as a whole, and at "full" it also
  times each step inside a request. One settings release can hold settings for
  peers and for doorways. Every program knows the names that each kind of
  program accepts, so a name none of them knows is refused everywhere. Only
  the program that uses a setting checks its value. If a doorway is given a
  value it cannot use, it keeps the one it had and says so, on the peer it
  takes its settings from. james's machine runs no doorway, so for a doorway's
  setting his peer's witness says only that the release is sound and did no
  harm to a peer.

  Background:
    Given matthew, jessica and james each run a peer in one household
    And all three peers follow the household's settings channel, and james's peer is its canary
    And the head of the settings channel is a release in which each peer keeps ten past versions and doorways time their work at "basic"
    And doorway "alpha" takes its settings from matthew's peer

  # Station Mesh-flip. The simplest form of the story: everyone tries the change at once.
  Scenario: A household where every peer tries candidates makes a change and undoes it
    Given jessica's and matthew's peers are canaries too
    And matthew has noted when each program on the three machines was last started
    When matthew publishes a settings release that keeps twelve
    Then all three peers keep twelve within five minutes, and each names that release as the one that set it
    When james's peer has signed a witness and matthew promotes the release
    And matthew reverts the settings channel to the release that keeps ten
    Then all three peers keep ten within five minutes, and each names the earlier release as the one that set it
    And no program on the three machines has been started again since matthew looked

  # Station Follows-kept.
  Scenario: The household keeps twelve versions instead of ten, and nothing restarts
    Given matthew has noted when each program on the three machines was last started
    And jessica is using an app on her own peer
    When matthew publishes a settings release that keeps twelve, with the reason "trying a longer way back"
    Then james's peer keeps twelve within five minutes
    And matthew's and jessica's peers, having looked at the channel since, still keep ten
    When james's peer has signed a witness and matthew promotes the release
    Then all three peers keep twelve within five minutes
    And jessica can read on her own peer that the number is twelve, that matthew's release set it, and why
    And no program on the three machines has been started again since matthew looked
    And the app jessica is using has answered her throughout

  # Station Follows-kept.
  Scenario: The number changes what a peer really keeps
    Given all three peers have taken up the release that keeps twelve
    And an app has since been updated until twelve past versions have gathered on jessica's peer
    When matthew reverts the settings channel to the release that keeps ten
    Then within ten minutes the two oldest are gone from jessica's peer, and the newest ten remain

  # Station Follows-kept.
  Scenario: Going back is as easy as going forward
    Given all three peers have taken up matthew's release that keeps twelve
    And matthew has noted when each program on the three machines was last started
    When matthew reverts the settings channel to the release that keeps ten
    Then all three peers keep ten within five minutes
    And each peer names the earlier release as the one that set the number
    And no program on the three machines has been started again since matthew looked

  # Station Follows-kept.
  Scenario: A change that james finds too much for his machine goes no further
    Given james's peer is trying a candidate that keeps twelve, and matthew has not promoted it
    When james tells matthew that his disk is filling up
    And matthew names the release that keeps ten as the head once more
    Then james's peer keeps ten within five minutes
    And matthew's and jessica's peers have kept ten throughout

  # Station Known-author-only.
  Scenario: A change that no machine has tried is not taken up, even when promoted
    Given james's machine is switched off
    And matthew has published a settings release that keeps twelve, so no peer has tried it or signed a witness for it
    When matthew promotes the release anyway
    Then matthew's and jessica's peers, having looked at the channel since, refuse it, and jessica can read on her own peer that it has no witness
    And matthew's and jessica's peers still keep ten

  # Station Follows-kept.
  Scenario: A machine goes on listening after a settings release that does not mention channels
    Given each peer also follows the household's software channel
    And matthew publishes a settings release that keeps twelve and says nothing about channels
    When james's peer has signed a witness and matthew promotes the release
    Then all three peers keep twelve within five minutes
    And every peer still follows both channels
    When matthew reverts the settings channel to the release that keeps ten
    Then all three peers keep ten within five minutes

  # Station Follows-kept.
  Scenario: A settings release cannot sign a machine up to a new channel
    When matthew publishes a settings release that keeps twelve and would also make each peer follow a new channel
    Then james's peer refuses the whole release, and james can read on his own peer that only a machine's owner may change what it follows
    And james's peer does not follow the new channel
    And james's peer still keeps ten

  # Station Refusals-named.
  Scenario: A release that names a setting no program knows changes nothing and says why
    When matthew publishes a settings release that keeps twelve and also names a setting no kind of program knows
    Then james's peer refuses the whole release, and james can read on his own peer which setting was unknown
    And james's peer still keeps ten
    And when the time a trial takes has passed, james's peer has signed no witness for that release

  # Station Known-author-only.
  Scenario: A stranger's settings are not tried on james's machine
    Given a stranger on the network, who may not promote on the household's settings channel
    When the stranger publishes a candidate on that channel that keeps only one version
    Then james's peer refuses to try it, and james can read on his own peer that its author may not promote on this channel
    And james's peer still keeps ten

  # Station Doorway-reads.
  Scenario: The doorway takes up a setting while visitors are using it
    Given a visitor is reading pages through doorway "alpha"
    And matthew publishes a settings release that sets the doorway's timing to "full"
    When james's peer has signed a witness and matthew promotes the release
    Then doorway "alpha" begins timing each step inside a request within five minutes
    And matthew can read how long each step of a visitor's request took
    When matthew reverts the settings channel to the release it stood on before
    Then doorway "alpha" stops timing each step within five minutes
    And doorway "alpha" has been running without a restart throughout
    And the visitor could read pages throughout

  # Station Doorway-reads.
  Scenario: A doorway given a value it cannot use keeps the one it had
    Given a visitor is reading a page through doorway "alpha"
    And matthew publishes a settings release that keeps twelve and sets doorway timing to "sometimes"
    When james's peer has signed a witness, which says nothing about doorway values, and matthew promotes the release
    Then doorway "alpha" still times its work at "basic", and matthew can read on his own peer that "sometimes" is not a value it can use
    And all three peers keep twelve
    And the visitor's page still loads
