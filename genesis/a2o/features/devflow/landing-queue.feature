@e2e @devflow @concern:sprint-lands-each-closure-once @act:host @requires:epr-cli @local
Feature: The landing queue — each change is checked once, against the dev it will land on
  As a developer whose workspaces and agent sessions all land their work on one shared dev branch
  I want each push checked before it takes the shared landing lock, against the dev it will actually land on
  So that these things hold:
    - when the hook acquires the lock on dev, it holds it only for the seconds needed to land;
    - a change already checked against the dev it lands on is not checked again: when dev moves under
      it, the push is refused once with "push again", and the second push lands with no check;
    - when something ahead of a change in the queue changes, only the checks whose inputs changed run
      again;
    - a missing epr tool or an unreachable device flow store stops the push before any check;
    - when the store is available but the queue listing fails, the push checks against dev alone
      and reports why it could not read the queue;
    - a change is recorded as landed only when the server has it.

  Before a push, a participant can inspect the queue against the locally fetched dev tree.
  Peers with the same evidence see the same proposed order, the contacts for each change and
  matching gate work. A contact names the device and author session on the intent. Gate work
  matches only for the same project and closure digest. A remote head older than the freshness
  window or an expired verification calls for refreshed evidence. A moved base calls for
  integration with the author. Stale participants
  remain visible without reserving a turn. No recommendation starts a push or takes a lease.

  The words this story uses, so it can be read cold.

  The repository and its checks

  - "matthew" is the fixture person. Every device and session in this story is his. The repository's
    DEV branch lives on a SERVER, here a local bare repository standing in for the forge.
  - A CHECKOUT is a working copy of the repository. One device may have several: the main one and
    LINKED WORKTREES. All checkouts of one device share one object store (the commits it has), one
    FLOW STORE and one device key. The flow store is a file of records the device only ever appends
    to, kept in a directory of the device's own state outside every checkout; the repository's
    "epr" tool reads and writes it, and the pre-push hook reaches it only through that tool.
  - A CHECK (also "gate") is the test a project must pass before its change may land. A PROJECT is a
    directory the repository declares as checked, with the command that checks it. This repository
    has one project, "app". Its check fails only when both "app/left.txt" and "app/right.txt" exist,
    and every time it runs it logs when it ran, so a scenario can count checks. In the two
    moved-dev scenarios each app check takes at least one second so its cost is visible in whole seconds.
  - A commit's TREE is its content snapshot, the files and nothing else. Two commits with
    different parents or messages but identical files have the same tree.
  - Every check is identified by its KEY: a fingerprint of everything the check reads. Here "app"
    reads the whole repository tree, so any changed file changes its key. Two runs with the same key
    must give the same verdict, so the repository keeps the verdict of each key it has checked on
    this device. "app" is REUSE-ENABLED: when the key of a change matches a key already checked
    green on this device, the verdict is reused and the check does not run. "No check runs" in this
    story is said of reuse-enabled projects only.
  - The repository also lists paths that CI ignores (here everything under "docs/"). A push that
    touches only such paths, or only files no project owns, selects no check at all.
  - The PRE-PUSH HOOK runs when a session pushes to dev. It queues the change, runs any checks
    needed during that push, and arranges the landing. A sibling may run a check separately and
    offer its verdict to the pushing session.

  The queue

  - A CHANGE-ID is a line "Change-Id: I" followed by 40 hexadecimal characters that the repository's
    commit-message hook adds to each commit. It names the change across rebases, so the same change
    keeps its name when its commit is rewritten.
  - A LANDING INTENT is the record a push writes first: "this change, with this tree, checked on top
    of this base, wants to land". It holds the Change-Id, the tree, the BASE (the tree ID of the dev commit it was checked
    on top of), the change class (below) and the key of each project. Its identity is its CONTENT
    ADDRESS (CID: a content identifier, the hash-derived name the repository's tools give every
    record). Raising the same live intent twice appends nothing. After withdrawal, retrying
    the same commit includes the withdrawn intent's CID as its predecessor. This link changes
    the retry's CID even when the trees and check keys stay the same.
    The device records the initial raise locally. After the full set of selected checks passes,
    the hook marks the intent verified. The peer daemon shares that announcement with matthew's
    other devices. A sibling matches a landing to the announcement by device and intent CID.
    A new dev commit changes the tip even if its tree is identical. The hook rebases
    onto that new commit and asks for another push. An unchanged base tree, candidate tree and
    set of check keys preserve the original ordinary intent.
  - The QUEUE is the set of live intents this device can read: its own, and those its sibling
    devices have announced. An intent is LIVE until it is landed, withdrawn, dismissed or replaced
    by a newer intent for the same change (SUPERSEDED). A new intent may also name an earlier
    intent for the same change as its PREDECESSOR whatever state that one is in; naming a dismissed
    intent as a predecessor does not change how it left the queue.
  - The CHAIN of a change is the line of live intents ahead of it, each checked on top of the one
    before, starting from dev. Its PREDICTED BASE is the tree dev will have once the chain ahead
    lands: the tree of the last intent in the chain, each intent's tree already holding the ones
    beneath it. A push checks its change on top of its predicted base, so a green chain lands one by one,
    each as a fast-forward (dev moves to the pushed commit, with nothing merged in between).
  - At a fork, the queue chooses one live intent on the current base. For a pair raised more
    than the policy's skew window apart (5 seconds here), the earlier one wins. Within the
    window, the lower device identifier wins, then the lower CID on the same device.
    For three or more, compare in ascending device and CID text order. Keep the winner of
    each pair to compare with the next candidate. For example, on one device let the intents
    at 0, 4 and 8 seconds have CIDs ordered highest, middle and lowest. Start with the 8-second
    intent. It wins against the 4-second intent by CID, then loses to the 0-second intent by
    time. The chain follows the 0-second intent. The other two still name the old base.
  - The queue never waits behind an intent of class GOVERNANCE (a change to the hook or the checks
    themselves, see below) and never behind an intent whose commit this device does not have; the
    chain ends just before such an intent. A chain also stops after 4 intents, and the push checks
    on top of the fourth.

  Preparing one local commit before a push

  - A direct push fixes its commit before the hook runs. With "just dev land", B first looks for
    a verified predecessor on the base of its one local commit. A may offer the checked bytes on
    "self/<Change-Id>" without posting misses. B can then fetch them and predict the combined
    tree in memory while A retries. If A offers no branch, B can get the bytes when A lands.
  - A device still sending heartbeats can have abandoned a push. After ten minutes from verification, the
    attempt stops counting for prediction even if the device keeps sending heartbeats. A can
    still retry the exact commit. Preparing B waits at most 30 seconds in total between reads
    of the server, without a lease. If dev stays put, B checks its own change against dev alone.
  - Only once the server confirms A on dev can B apply its local change above A. B checks that
    the resulting tree on a new local branch matches its prediction before starting the ordinary
    push. B keeps its original branch. At that point
    A has landed, so B records dev as the base, with no pending links. B's app key must match
    the check run on the combined tree. A different server tip stops preparation.

  The two phases of a push

  - PHASE V runs the checks without acquiring a landing lease. It computes the chain and predicted
    base, then the selected check keys. It raises the intent with those fields before running the
    checks. There is no provisional intent. When every check passes it prints
    "PRE-PUSH GATE: ALL CLEAR", the line that ends Phase V.
  - PHASE L is the landing. Only here does the push claim "dev-integration", the lock every
    checkout and device of matthew's honours before moving dev. The claim carries a time limit
    (10 minutes normally) after which it lapses even if never given back. Phase L confirms that dev
    is still the predicted base and then lets the push through to the server. The hook prints when
    it claimed the lock and the seconds from that claim to the hook's exit. The 120-second
    bound below covers only this interval. The lock remains held through transfer. A
    separate background step of the hook gives the lock back once git's transfer has finished and
    records whether the change landed. When the pushing session already holds the lock, Phase L
    renews its original claim and leaves release to that session. The observer still checks dev
    on the server before recording a landing.
  - When Phase L finds that dev moved after Phase V (something else landed first), it first releases
    the lease it acquired for this push. Outside that claim, the hook rebases the change onto the
    new dev in place and reruns only checks whose keys changed. After these checks pass, Phase L
    records verification on the original intent if its fields are unchanged. Otherwise it raises a
    replacement that supersedes the original. In both cases Phase L REFUSES the push with "candidate moved to" the rebased commit and "push again". The hook cannot change
    which commit git is sending, so this one refusal is owed. The second push finds its own intent
    already checked and lands with no check.
  - A RESUME POINT is a reference the hook keeps for each change in flight
    ("refs/landing/" followed by the Change-Id). It is removed when the change lands.
  - LANDED means observed: the device records an intent as landed only when its commit is on dev
    on the server. A landing record says whether the change landed as it was pushed ("ff") or after
    a rebase ("moved"): "ff" means the commit was pushed as it was checked, "moved" that the hook
    rebased it first. It also says how many seconds of checks the rebase cost.
  - An intent leaves the queue by a WITHDRAW record (its push was interrupted or abandoned) or a
    DISMISS record (the change behind it found the chain red, see below), written by the device
    that raised it. A record about an intent written by any other device is ADVISORY: it is
    printed, and a push does not queue behind an intent another device has written such a record about, but the intent stays live.
  - DISMISS: when a check is red on top of the predicted base, the hook checks the change once more
    on dev alone, to tell "the chain ahead made it red" from "it is red by itself". If it is green
    on dev alone, the push dismisses the whole chain ahead of it, never one "culprit", lands on dev
    alone, and writes a dismissal record with
    the key at the predicted base, the key at dev, the failing project, the intents in the chain,
    when it last heard from each device, and the time. Nothing is reverted: a dismissed change is
    pushed again by its author, on its own.
  - CHANGE CLASS: every push has one class, the highest of the classes of the files it changes. A
    file of the hook (under ".husky/") or of the checking code (the gate modules under
    "genesis/orchestrator/"), as the checking code's own classifier declares, is of class
    GOVERNANCE, so a push touching any of them is a governance
    push as a whole, even if it changes "app" files too. A governance push is judged by the checks
    as they were where its branch left dev (the MERGE BASE), never by the changed code itself, and
    it still reuses verdicts.

  Devices

  - A DEVICE is a machine or workspace container that holds its own signing key. Here device "A"
    is matthew's first and device "B" his second; both are admitted by his ROSTER, the list of
    devices that stand for him.
  - Each device has a BERTH: the tool that decides which session may use a shared resource such as
    "dev-integration". A SESSION (a Claude or Codex agent, or a person at a terminal) MOORS with the
    berth, registering its name on that device, before it may claim anything. A granted claim is a
    LEASE naming the device and session that HOLD it. The berth's LEDGER is its append-only record
    of claims, releases and overrides. A lock "held by" a session is named by that device and
    session. Several scenarios moor a session "holder-1" whose only job is to hold the lock open,
    so that the test can arrange what happens while a push waits for it.
  - Each device runs a PEER DAEMON that announces the device's shareable records as a signed HEAD
    and FOLDS (reads and keeps) the heads of matthew's other devices. Only record kinds on the
    device's ALLOW-LIST cross between devices; a record of any other kind is counted as REFUSED and
    dropped.
  - DORMANT: an intent from another device is dormant when this device last folded that device's
    head longer ago than the policy's freshness limit (20 seconds here), judged on this device's
    own clock. A dormant intent is skipped, never waited for.
  - OVERRIDE: when another device may hold the lock but has gone silent, the hook cannot know
    whether it holds it, so it writes an override record in its berth ledger and waits until the
    override TAKES EFFECT before claiming. It takes effect once any lease the silent device could
    have taken must have lapsed: the lock's time limit, plus the skew window, plus the berth's
    FENCE MARGIN (a few seconds the berth adds for clocks that disagree), counted from the last
    time this device folded the silent device's head. This covers exactly one silent device.
    The pushing device needs its own peer daemon to announce its claim. If that service is down,
    it cannot tell whether another device is silent, so it releases the claim and names the cure.
  - SETTLED: a landing is settled once its device has written the landing record. The background step
    of the hook writes it, so a device that dies after dev moved and before that step runs leaves
    a commit on dev and an intent that still reads as live. Nothing settles it later by itself.
    The repository has a command that a person runs to write the missing record.
  - A MIRROR is a second copy of dev that follows it. In the scenario that cuts the devices apart,
    each device lands on a private copy of dev of its own, and the shared server is the mirror.
    A commit may be mirrored only when a device's own records show all of this: it has heard from
    the other device within the lock's time limit, no landing it knows of is still unsettled,
    the commit has landed, and the commit contains the mirror's tip and every other landing it knows of.
    One commit CONTAINS another when the other is in its history.
    The scenario applies this rule itself. The repository has no program yet that writes a mirror.
  - A RECEIPT is the verdict of a check, signed by the device that ran it. The signed text names the
    commit, so a receipt copied to another commit reads as misplaced. It VERIFIES AWAY FROM ITS
    DEVICE when a separate repository, which does not have the signer's private key, confirms it.
  - The RIVAL PUSH is a plain Git push by a third clone, with no hook of this repository. It asked for
    A's old dev before A landed and sends its commit only afterwards, so A's copy must refuse it.
  - The PINNED SUBMODULE is a second repository that dev names at one exact commit. WITHOUT ITS SOURCE
    means the repository it was first fetched from is gone, so it must come from the device's own copy.
  - A HAND-OVER is a push whose every destination is a branch under "self" on the server (for
    example the branch "self" then "a1", named in the steps as the hand-over branch "a1"). It runs
    only the quick checks that take seconds (the hook's preflight and compose checks, no project
    check), and records which verdicts this device already holds for the pushed commit. Because no
    destination is dev, it does not move dev. It puts the commit on the server where matthew's
    other device can fetch it.
  - A VERDICT is the result of one check for one key, green or red, kept by the device that ran it.
    A verdict crosses to matthew's other devices like any allowed record, and a push that finds a
    sibling's green verdict for the key it needs REUSES it instead of running the check.
  - A MISS is a check a hand-over still needs: a project selected for the pushed commit for which
    this device holds no green verdict, named with its key. The hand-over raises the change's
    landing intent and writes its misses on it as one record that crosses. That record also names
    the commit, the hand-over branch, what each check usually costs this device, and the time
    after which this device means to stop waiting and run the check itself (its STOP-WAITING TIME). The
    stop-waiting time is for display: it binds nobody, and a miss stays open past it. A miss is
    OPEN until some device's verdict for its project and key is folded, or its intent is landed,
    withdrawn, dismissed or superseded, or the device that posted it lands the same change, or
    hands the same change over again under a newer intent. Each device lists the open misses it
    can read ("epr peer intents" with "--misses"), and a session that is only waiting on its berth
    inbox is told when one arrives: the berth prints a line of its own when it folds the record.
    That line is not a BERTH NOTE, which is a message one session sends another with "berth say".
    Whether to run a miss is each device's own decision; nobody is assigned one, and nothing waits
    on one.

  Tags and declared limits

  - "act:host" means the scenarios run on one workspace host, both devices inside one container.
    "requires:epr-cli" means they need the repository's epr tool. "wip" marks a scenario whose hook
    behaviour still awaits verification. Scenarios without that tag run as acceptance checks. The tag
    "concern:sprint-lands-each-closure-once" ties them to the habit they are the proof for.
  - "confined" scenarios cut links and kill processes. They refuse to start unless they run with no
    network and a process table of their own, which "scripts/f3/confined.sh" provides.
  - The two devices are two keys, stores, berths and daemons on one host. The confined scenarios do
    not show loss of power, transfer time over a real network, or a landing that changes which
    submodule commit dev names.
    No device keeps the other's commit until it fetches it; its records only name it.
  - The bound of 120 seconds is a 90th percentile, so it lets one hold in ten be longer. No hold is
    expected to be, and the scenario still requires every hold to be shorter than one check.
  - The mirror rule is only as good as a device's records. A change that selects no check is never
    announced to the other device, whether its landing is settled or not. Its own device will not
    mirror past it, but the other cannot know of it and may mirror its own landing alone. A commit
    with no Change-Id also lands, and neither device records it, so the rule cannot see it at all. The rule
    also assumes that a broken link stops both directions.
    An intent that a person withdrew or dismissed does not stop the mirror, because most of those never
    moved dev. If one of them had moved dev already, the mirror goes past it and leaves its commit behind.
  - Not observed here, and proven by unit tests of the queue's ordering instead: the device leg of
    the tie (one device has one identity), all arrival orders of the three-intent example above,
    and the limit of 4 intents (five live intents would take
    a quarter of an hour of test time).
  - A direct push cannot chain behind a missing sibling commit. Preparation can fetch it and
    predict across devices, but the ordinary push begins only after A lands or B stops waiting.
    This fixture observes A landing. It does not measure the ten-minute cutoff, the 30-second
    fallback or a different server tip during preparation.
  - Because "app" reads the whole tree, "only the checks whose key changed" here means the one
    check runs again exactly when the tree under it changed. Narrowing a key to the files a check
    really reads is another story's (push-gate-pays-once).
  - A device that has been retired but still has push access reaches the landing, waits out its
    override, and lands; withdrawing its access is a separate act.

  Background:
    Given a fixture repository of "matthew" whose dev branch lives on a local server
    And its one checked project is "app", reuse-enabled, whose check fails only when both "app/left.txt" and "app/right.txt" exist
    And matthew's device "A" has a checkout of the repository, its own berth, its own key and its own peer daemon
    And session "claude-1" is moored on device A

  Rule: One checkout, alone (a queue of one)

    Scenario Outline: A push is refused before any check runs, naming the cure
      Given <condition>
      When session "claude-1" pushes a change to "app/change.txt" to dev
      Then the push exits non-zero with the <refusal> line, which names the command that cures it
      And "app" was not checked
      And dev on the server has not moved

      Examples:
        | condition                                               | refusal                    |
        | "no epr tool is reachable from the push"                | "epr is required"          |
        | "the device's flow store is moved aside for the push"  | "flow store is unreachable" |

    Scenario: A push alone raises its intent first, is checked against dev, and holds the lock only to land
      When session "claude-1" pushes a change to "app/change.txt" to dev
      Then the first queue line of the push raises a landing intent for the commit's Change-Id on dev's current tip, with a chain of 0, before any check line
      And the original candidate has exactly one app check before the push takes the landing lease
      And every check of "app" finished before the push claimed "dev-integration"
      And the push reports "dev-integration" held for less than 120 seconds, a generous bound for a loaded test host
      And within 15 seconds of the push exiting, device A records the intent as landed "ff", with 0 seconds checked again
      And dev on the server is the pushed commit
      And the change's resume point is gone, and no session holds "dev-integration"

    Scenario Outline: A push that selects no check still takes the landing
      When session "claude-1" pushes a change to <path> to dev
      Then no check runs, because <why>
      And the push still claims "dev-integration" and reports how long it held it
      And within 15 seconds of the push exiting, device A records the intent as landed

      Examples:
        | path           | why                                                           |
        | "README.md"    | "no checked project owns that file"                           |
        | "docs/note.md" | "the repository marks every file in the push as one CI ignores" |

    Scenario: A session that already holds the landing lease records its fast-forward and keeps the lease
      Given session "claude-1" is moored on device A and holds "dev-integration" for 120 seconds
      When session "claude-1" pushes a change to "README.md" to dev
      Then within 15 seconds of the push exiting, device A records the intent as landed "ff", with 0 seconds checked again
      And dev on the server is the pushed commit
      And session "claude-1" renews its original "dev-integration" claim to a later expiry without a release or replacement

    Scenario: A server rejection leaves the session's pre-existing lease and the dev tip in place
      Given session "claude-1" is moored on device A and holds "dev-integration" for 120 seconds
      And the server refuses the next push to dev
      When session "claude-1" pushes a change to "README.md" to dev
      Then the push exits non-zero
      And the observer finishes without confirming the pushed commit on dev
      And dev on the server has not moved
      And device A has no landed record for the intent
      And the change's resume point is still there, and the intent is still live in device A's queue
      And session "claude-1" renews its original "dev-integration" claim to a later expiry without a release or replacement

    Scenario: A push the server rejects is never recorded as landed
      Given the server refuses the next push to dev
      When session "claude-1" pushes a change to "app/change.txt" to dev
      Then the push exits non-zero
      And within 15 seconds no session holds "dev-integration"
      And the observer finishes without confirming the pushed commit on dev
      And dev on the server has not moved
      And device A has no landed record for the intent
      And the change's resume point is still there, and the intent is still live in device A's queue

    Scenario: A change whose dev moved is rebased and checked once; the push is refused, and the second push lands with no check
      Given session "holder-1" is moored on device A and holds "dev-integration" for 600 seconds
      When session "claude-1" pushes a change to "app/change.txt" to dev
      And the original candidate has exactly one app check before the push takes the landing lease
      And while that push waits for "dev-integration", another commit changing "app/other.txt" lands on dev on the server
      And session "holder-1" releases "dev-integration"
      Then the push rebases the change onto the new dev in place, checks "app" once more, and is refused with "candidate moved to" the rebased commit and "push again"
      And the hook released its landing claim before starting the rebase and repeating the "app" check
      And on device A the original intent is superseded and the rebased intent is live
      When session "claude-1" pushes again
      Then the second push lands the rebased commit and raises no third intent
      And "app" is not checked again
      And device A records the rebased intent as landed "moved", with more than 0 seconds checked again
      And the landed commit carries exactly one "Change-Id:" line

    Scenario: A change whose tree is unchanged by a move of dev is not checked again; the push is refused once and the second lands
      Given session "holder-1" is moored on device A and holds "dev-integration" for 600 seconds
      When session "claude-1" pushes a change to "app/change.txt" to dev
      And the original candidate has exactly one app check before the push takes the landing lease
      And while that push waits for "dev-integration", an empty commit that changes no file lands on dev on the server
      And session "holder-1" releases "dev-integration"
      Then the push rebases the change, whose tree is the one already checked, and is refused with "candidate moved to" and "push again" without checking "app" again
      When session "claude-1" pushes again
      Then the second push lands as a fast-forward and "app" is not checked again
      And device A records exactly one intent for that Change-Id across both pushes, landed "moved" with 0 seconds checked again

    Scenario: A commit without a Change-Id lands without a place in the queue, and says how to get one
      Given session "claude-1" commits a change to "app/change.txt" with the commit-message hook skipped, so the commit has no Change-Id
      When session "claude-1" pushes it to dev
      Then the push prints that the commit has no Change-Id and no place in the queue, naming "git commit --amend" as the cure
      And the push lands
      And device A records no landing intent for it

    Scenario: An interrupted landing withdraws its intent and keeps its resume point
      When session "claude-1" starts pushing a change to "app/change.txt" to dev
      And the push and its hook are interrupted once the first app check starts
      Then the push fails and dev on the server has not moved
      And the push prints that its intent was withdrawn and names "git push origin HEAD:dev" to resume
      And device A holds a withdraw record for the intent, written by device A
      And the withdrawn intent is absent from device A's live queue before retry
      And the change's resume point still names the interrupted commit
      When the same session pushes the same commit again
      Then the retry lands that commit under a new intent naming the withdrawn predecessor and removes the resume point

    Scenario Outline: A queue the device cannot read is read as dev alone, and said so, never as an empty queue
      Given device A has a live intent adding "app/queued.txt" on the current dev
      And the push reaches an epr tool that <fault>
      When session "claude-1" pushes a change to "app/change.txt" to dev
      Then the push prints that the queue is unreadable, with the reason, and that it checks against dev
      And the only app check sees dev plus "app/change.txt" without "app/queued.txt"
      And no line of the push says the queue is empty
      And the push lands

      Examples:
        | fault                                                |
        | "has no command to list landing intents"             |
        | "lists landing intents as something other than JSON" |

  Rule: Two worktrees of one device (one object store, one flow store, one identity)

    Background:
      Given device A has two linked worktrees of the repository, "wt-a" and "wt-b"
      And session "claude-1" works in "wt-a" and session "claude-2" works in "wt-b"

    @wip
    Scenario: A change in one worktree is checked on top of the other worktree's change ahead of it
      Given session "holder-1" is moored on device A and holds "dev-integration" for 600 seconds
      When session "claude-1" pushes a change to "app/a.txt" from "wt-a" to dev
      And while that push waits for "dev-integration", session "claude-2" pushes a change to "app/b.txt" from "wt-b" to dev
      Then wt-b's push raises its intent with a chain of 1, naming wt-a's intent, on the tree of wt-a's change
      And "app" is checked once for wt-b's change, with wt-a's change beneath it
      When session "holder-1" releases "dev-integration"
      Then wt-a's change lands as a fast-forward
      And dev on the server has moved under wt-b's waiting push to wt-a's commit, which is the base wt-b's change was checked on
      And wt-b's push rebases its change onto wt-a's commit, keeps the checked tree for wt-b, and is refused once with "candidate moved to" and "push again", without checking "app" again
      When session "claude-2" pushes again from "wt-b"
      Then wt-b's change lands as a fast-forward and "app" is not checked again

    @wip
    Scenario Outline: When the intent ahead changes, a change is checked again only if its key changed
      Given session "holder-1" is moored on device A and holds "dev-integration" for 600 seconds
      And session "claude-1" has pushed a change to "app/a.txt" from "wt-a", whose push waits for "dev-integration" with its intent live
      And session "claude-2" has pushed a change to "app/b.txt" from "wt-b", whose intent chains on wt-a's and whose check of "app" ran with wt-a's change beneath it
      When wt-a's push <fate> the release of "dev-integration" by "holder-1"
      And session "claude-2" pushes from "wt-b" until its change lands
      Then "app" was checked <times> more for wt-b's change, because <why>

      Examples:
        | fate                 | times        | why                                                          |
        | "is withdrawn before"     | "once"       | "the dev it lands on is no longer the one it was checked on" |
        | "lands as predicted after" | "zero times" | "the dev it lands on is exactly the one it was checked on"   |

    Scenario Outline: Two intents raised on the same dev are put in the same order in both worktrees
      Given the landing policy's skew window is 5 seconds
      When session "claude-1" in "wt-a" and session "claude-2" in "wt-b" each raise an intent on the same dev, <gap> apart
      Then device A's raise stamps on the two intents are <side> 5 seconds apart, so the timing the test arranged really happened
      And for a third change both worktrees print the same one-intent chain with <first> first

      Examples:
        | gap         | side        | first                                  |
        | "8 seconds" | "more than" | "the intent raised earlier"            |
        | "1 second"  | "less than" | "the intent with the lower CID"        |

    @wip
    Scenario: A change red on top of its predicted base but green on dev dismisses the chain, with a record, and reverts nothing
      Given session "claude-1" in "wt-a" has a live intent for a change adding "app/left.txt"
      When session "claude-2" in "wt-b" pushes a change adding "app/right.txt"
      Then "app" is checked twice for wt-b's change: red on top of wt-a's change, because that tree has both "app/left.txt" and "app/right.txt", then green on dev alone
      And wt-b's push prints that it dismissed the chain, naming every intent between dev and its predicted base and the dismissal record, and names no single culprit
      And the dismissal record holds the key at the predicted base, the key at dev, the failing project, the intents in the chain, when each device was last heard from, and the time
      And wt-a's intent is no longer live in either worktree, because both speak for device A
      And wt-b's change lands, and dev on the server loses no commit
      When session "claude-1" pushes again from "wt-a"
      Then it raises a new intent that names the dismissed one as its predecessor
      And its check of "app" fails on top of the new dev, so the conflict is now wt-a's to resolve, and nothing is reverted

    @wip
    Scenario: A change to the checks themselves is judged by the checks at the merge base, and nothing queues behind it
      When session "claude-1" in "wt-a" pushes a change that edits a comment in "genesis/orchestrator/gate-evidence.mjs" and a line of "app/README.md"
      Then the push prints "change class: governance", judged by the checks at the commit where wt-a's branch left dev, with verdict reuse on
      When session "claude-2" in "wt-b" pushes a change to "app/b.txt" while wt-a's intent is live
      Then wt-b's push skips wt-a's intent as governance-class and checks against dev alone

  Rule: Two devices of one steward

    Background:
      Given matthew's second device "B" has its own checkout of the repository, its own berth, its own key and its own peer daemon
      And matthew's roster admits both devices
      And session "codex-1" is moored on device B
      And the link between the two devices is up, and each device has folded the other's current head

    @landing-coordination
    Scenario: Inspection agrees across devices and reserves no turn
      Given both devices see the same fresh intents and fetched dev tree
      And A proposes a change on dev and B proposes an empty commit on A's resulting tree
      And both changes have the same app check key
      When each device inspects the queue before pushing
      Then both suggest A followed by B with both author contacts and the shared app check
      And neither device claims a lease or pushes
      When both fetch a different dev tree that neither change uses as its base and inspect again
      Then both changes need reconciliation with their authors
      When A's head ages past the freshness window on B
      Then B lists A for refreshed evidence before reconsidering its base, outside the proposed order

    Scenario: A sibling can match a confirmed fast-forward to the intent that passed its checks
      When session "claude-1" on device A pushes a change to "app/a.txt" to dev
      Then dev on the server is the pushed commit
      And device B reads A's checked intent and its landing together, with the same app key and commit as A
      When both peer daemons restart
      Then device B still reads that confirmed landing under A's intent

    @wip
    Scenario: A lock held by the other device stops the landing after its checks, naming the holder, and the intent stays queued
      Given session "claude-1" on device A holds "dev-integration"
      When session "codex-1" on device B pushes a change to "app/b.txt" to dev
      Then B's checks run and the push prints "PRE-PUSH GATE: ALL CLEAR" before it is stopped
      And the push is stopped at the landing, needing "dev-integration", "held by" device A and session "claude-1"
      And B's intent is still live in B's queue

    Scenario: Preparing an ordinary landing checks the combined app once and leaves the forge in charge
      Given device A has a live intent for a change device B has never fetched
      And A makes the checked commit available on its own hand-over branch
      When B prepares its local app change while A retries the checked commit
      Then B predicts the combined tree before A lands and takes no lease to prepare it
      And B lands the predicted tree directly above A with no pending links and one app check matching B's intent key

    Scenario: A direct push without preparation reports missing sibling bytes and checks dev alone
      Given device A has a live intent for a change device B has never fetched
      When session "codex-1" on device B pushes a change to "app/b.txt" to dev
      Then B's push skips A's intent because its commit is not on this device, and checks against dev alone

    Scenario: A dormant sibling's intent never blocks the queue
      Given device A has a live intent for a change device B has never fetched
      And device A's peer daemon stops, and device B last folded A's head more than 20 seconds ago
      When session "codex-1" on device B pushes a change to "app/b.txt" to dev
      Then B's push prints that it skipped A's intent as dormant
      And B's change lands

    @wip
    Scenario: A withdraw written by a device that did not raise the intent is advisory, and the intent stays
      Given device A has a live intent
      When session "codex-1" on device B writes a withdraw record for A's intent
      Then A's intent is still live in device A's queue, and both devices list B's withdraw as advisory
      And a push from device B skips A's intent, printing an advisory withdraw by device B
      And a push of A's change from device A lands

    Scenario: A silent device is overridden at the landing only once the override takes effect, on the record
      Given device A's peer daemon stops
      And the time limit on "dev-integration" is lowered to 30 seconds for this test
      When session "codex-1" on device B pushes a change to "app/b.txt" to dev
      Then after its checks, B's push prints "override on the record" with when it takes effect and how long it waits
      And only after that wait does it print that it claimed "dev-integration"
      And B's change lands no later than 30 seconds after the override takes effect
      And B's berth ledger holds an override record naming device A

    Scenario: A push whose own peer daemon is down is refused at the landing, naming the cure
      Given device B's peer daemon is stopped
      When session "codex-1" on device B pushes a change to "app/b.txt" to dev
      Then the push is refused at the landing, printing that this device's peer daemon is down and naming "epr peer serve"
      And dev on the server has not moved

    @wip
    Scenario: A sibling whose allow-list predates landing records counts them as refused, and this device's landing is unaffected
      Given device B's peer daemon is restarted with an allow-list that does not admit landing records
      When session "claude-1" on device A pushes a change to "app/a.txt" to dev
      Then device B's peer status counts A's landing record as refused
      And A's change lands

    @wip
    Scenario: An interrupted hand-over write leaves the result uncertain
      Given device A has recorded a hand-over for a change with one missing gate
      When the native command posting the misses times out after 90 seconds with only a warning on stderr
      Then the hook reports that posting is unconfirmed and names the timed-out step and its duration
      And it points to "epr peer intents --misses" without retrying the write
      And it keeps the hand-over record and permits the hand-over push

    @wip
    Scenario: A hand-over names the checks it still needs, and the other device reads them from its own records with no note sent
      Given device A holds no verdict for "app" at the key of a change to "app/a.txt"
      When session "claude-1" on device A pushes that change to the hand-over branch "a1"
      Then the push prints that it posted 1 miss, for "app", on the change's landing intent
      And no berth note is sent by either session
      And within one fold device B lists one open miss for "app" from device A, naming the commit, the hand-over branch, the key and device A's stop-waiting time
      And a session on device B waiting on its berth inbox is told of the miss once

    @wip
    Scenario: A device that runs a miss closes it by its verdict, and the landing reuses that verdict
      Given device A has handed over a change to "app/a.txt" on the hand-over branch "a1" with one open miss for "app"
      When session "codex-1" on device B fetches that commit and runs the check for "app" on it, green
      Then within one fold neither device lists the miss as open
      And when session "claude-1" on device A pushes the change to dev, the push prints that "app" reused device B's green verdict, from a sibling
      And the check for "app" did not run on device A for that push

    @wip
    Scenario: The same hand-over pushed twice is one ask
      Given device A has handed over a change to "app/a.txt" on the hand-over branch "a1" with one open miss for "app"
      When session "claude-1" on device A pushes the same commit to the hand-over branch "a1" again
      Then device B still lists exactly one open miss for "app" from device A
      And a session on device B waiting on its berth inbox is not told of it a second time

    @wip
    Scenario: Nobody takes a miss, and the landing runs the check itself without waiting
      Given device A has handed over a change to "app/a.txt" on the hand-over branch "a1" with one open miss for "app"
      And device A's stop-waiting time for that miss has passed
      And no device has run the check for "app" on that commit
      Then device B still lists the miss as open, because a stop-waiting time closes nothing
      When session "claude-1" on device A pushes the change to dev
      Then the check for "app" runs on device A at once, with no wait for a sibling
      And the change lands, and within one fold neither device lists the miss as open

    @wip
    Scenario: A hand-over without a Change-Id is still handed over, posts no miss, and says how to get one
      Given session "claude-1" commits a change to "app/a.txt" with the commit-message hook skipped, so the commit has no Change-Id
      When session "claude-1" on device A pushes that commit to the hand-over branch "a1"
      Then the push succeeds and prints that the commit has no Change-Id, so no miss was posted, naming "git commit --amend" as the cure
      And device B lists no open miss from device A

    @wip @confined
    Scenario: Devices cut apart both land, one dies before its landing is settled, and the mirror waits for a merge of both
      Given each device lands on its own copy of dev and has checked out the pinned submodule, and the shared server is gone
      And a rival push to A's copy has read the old dev and waits to send its commit
      When the link is cut while both daemons run, both devices push to dev, and A's processes are killed once its dev has moved
      Then both devs moved from the same old commit, each under an override naming the other
      And the rival's push is refused by A's copy itself
      And the server returns first, and B may not mirror its landing because it has not heard from A
      When A restarts and the link returns, neither device may mirror B's landing any time it is asked, because A's landing is not settled
      Then A's dev still holds its commit, with no landing recorded and a claim never released
      And a new push that expects the old dev is refused by git and by brit
      When matthew settles A's landing by hand, and both daemons restart
      Then each device names both landings, and each copy of dev still holds its own commit whole
      And neither landing may be mirrored without the other, although a bare push would have moved the mirror
      When A merges B's landing into its own, the merge may not be mirrored before it lands, and A lands it
      Then a mirror that gained another commit refuses the merge and keeps that commit
      And the mirror fast-forwards to the merge, and B's copy of dev follows it
      And each landing's signed receipt verifies away from its device, and a receipt copied to another commit does not
      And the pinned submodule checks out at all three landings without its source

    @wip @confined
    Scenario: Ten landings in a row hold the lock only to land, never while a check runs
      Given each check of "app" takes 20 seconds
      When A and B take turns to land ten changes on the shared dev
      Then nine of the ten holds, from claim to release, are shorter than 120 seconds, and all ten are shorter than one check
      And each of the ten has a signed receipt that verifies away from its device

  Rule: A private peer can settle a disposable landing while the forge is offline

    @wip
    Scenario: The receiver imports new commits before comparing the advertised base
      Given the receiver advertises ten private refs at one fresh base
      And the sender alone holds two competing commits and their merge
      And the forge is a private mirror taken offline at that base
      When the sender supplies a signed request with both proposed updates per ref against that base
      Then at the first base comparison the receiver can already read all three imported commits
      When the receiver races the two proposals in that one request independently at each ref
      Then exactly one fast-forward wins each race while the forge is offline
      And retrying with the old advertised base, proposing a divergent update, or replaying the request cannot move the advanced ref
      And the reopened receiver retains both competing tips under refs/keep with no abandoned quarantine
      And the private mirror stays at base until every winning ref advances to the merge
      When the mirror comes back online after reconciliation
      Then every mirror ref catches up to that merge

  Rule: A gate selection check needs a signed verdict naming the tested commit

    @wip
    Scenario: A copied legacy note supplies no signed commit identity
      Given a verified build note whose signature omits the tested commit ID has been copied to another commit
      And the writer now signs the tested commit ID in each new verdict
      When the gate needs a base for comparing changed paths and no bound verdict qualifies
      Then the gate runs afresh without comparing paths against the note attachment
      And reading the new signed verdict returns the commit ID tested by that run
