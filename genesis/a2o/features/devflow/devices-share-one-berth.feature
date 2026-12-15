@e2e @devflow @concern:devices-share-one-berth @act:host @requires:epr-cli @local
Feature: Devices share one berth — a shared resource is held once across all of a person's workspaces
  As a developer who works in two development workspaces that are both my devices
  I want a claim on a resource the two workspaces share to count only after my other device has seen it
  So that these things hold:
    - between admitted devices, a landing on dev from one workspace never runs while a landing from
      the other is in flight; and a push that would start a build, or a deploy to the test fleet,
      is also stopped while the other side has claimed a build or deploy it is watching.
    - why it matters: a collision would deploy one side's unfinished work over the other's test, or leave a merge
      to untangle by hand.
    - a silent workspace is never read as an idle one.
    - the declared exceptions are a session that deliberately overrides a silent device, and the
      pre-push hook, which overrides by rule and covers exactly one silent device; each leaves a
      named record that binds that device from the moment the record reaches it until the
      overriding lease ends.

  The words this story uses, so it can be read cold.

  People and devices

  - "matthew" is the fixture person. He develops in two WORKSPACES (development containers, each
    with its own checkout of the repository), and agent SESSIONS (Claude or Codex) work inside both.
  - A DEVICE is a machine or workspace container that holds its own signing key; the key is made on
    the device and never copied off it. Here the two workspaces are matthew's devices "A" and "B".
    In the real-workspace scenario, THIS WORKSPACE means the workspace running that half of the test.
  - The ROSTER is matthew's list of the devices that stand for him, kept as a file in the repository.
    A device listed there is ADMITTED: its peers will talk to it. A CONTEST row, valid only when
    signed by one of matthew's admitted devices, names one device's entry as no longer valid, and that
    REVOKES the device. Revocation withdraws the device's standing in coordination; it does not take
    away its access to the repository, which is withdrawn separately, and a revoked device can still
    collide with the others until that access is withdrawn too. Each device reads admission
    from the roster file in its own checkout, so a Contest written on a device takes effect there at
    once, and any other device keeps counting the revoked one until the row reaches its checkout.
    Roster rows travel to the other devices by git, with the repository; the coordination records
    below never do. Keeping coordination off git and off servers that can read it keeps those records
    private to matthew's devices and lets them arrive in seconds instead of at the next push.

  The berth and its resources

  - A STATION is a shared work item. A fresh station claim removes it from suggestions.
    Other agents can still claim it and edit the same files. Only a resource lease is exclusive.
  - The BERTH is the per-workspace tool that decides which session may use a resource. A session
    MOORS (registers itself) with the berth, then CLAIMS a resource. A granted claim is a LEASE: a
    record of who holds the resource, from which device and session, and since when. Each lease
    names its HOLDER as the device and session that claimed it. A CONTENDER is a device and session
    that claims a resource another holder already holds. A lease binds until its holder
    releases it or its time limit (set on the claim, or defaulted by the kind of work) runs out.
  - "berth status" shows the moorings and leases of every admitted device, grouped by device, read
    from this device's own records and what it has folded from the others (see below).
  - A CONTAINER-SCOPED resource belongs to one workspace alone: its mesh, its build slots ("cargo")
    and its disk-heavy work. Each workspace has its own, so a claim on one never asks the other device.
  - A STEWARD-SCOPED resource is shared by every device of the same person (the steward). There are
    four: "dev-integration" (landing work on the shared dev branch), "jenkins-dispatch" (starting a
    build on the shared build server), "alpha-fleet" (deploying to the shared test fleet), and LANE
    claims named "lane:" followed by a lane name, which declare who is working on a piece of work.
    Lane claims use the same mechanism as the other three; the real-workspace scenario uses one.
    Not tested here either: a landing with no build tag proceeding while a deploy is watched, an
    unwatched build or deploy not being protected at all, a lease running out at its time limit, the
    pre-push hook's wait for its override to take effect and its landing afterwards (the hook's own
    tests prove those), an override that is not yet in effect because the silence is recent (the
    claim exiting 3 until it takes effect; berth's own tests prove it), a revoked device that is left to wait landing once its override takes
    effect, because revocation does not withdraw repository access, and both devices overriding
    during the same break in the link; all are described in this story but no scenario exercises
    them.
  - A RUN NAME is a name chosen once for one cross-workspace test run and given to both halves.
    It is a label, not a coordination record. The lane named for this run is "lane:t8-receipt-"
    followed by that run name.

  How the two devices stay in step

  - Each device keeps a CHANNEL: the subset of its berth's records that it may share (moorings,
    claims, releases, overrides, notes) and other permitted records, including station records.
  - Each device runs a PEER DAEMON. It announces the device's channel as a signed HEAD, with a
    sequence number that only ever grows, after every change and at least every 30 seconds. It serves
    the records a head covers to admitted devices of the same person and to no one else. And it FOLDS
    the other device's heads: it fetches the records a head covers, checks each one, and adds them to
    this device's own copy. A berth reads the other device's leases only from what it has folded.
  - Every head also carries an ACKNOWLEDGEMENT: for each other device, the newest of that device's
    heads this device has folded. A device that folds a new head announces its own head again within
    about a second, so while both are up an acknowledgement comes back within a couple of seconds.
  - The two peer daemons talk over their own LINK: directly to each other, or through a relay that
    forwards only encrypted traffic it cannot read. The real peer daemon uses iroh QUIC, a transport
    that encrypts traffic between the two devices even when our relay, "relay.alpha.elohim.host",
    forwards it. The relay step of the real-workspace scenario relies on that guarantee; it does not
    inspect relay packets or determine whether the exchange took a direct or relayed path.
  - "epr peer status" prints one line per other device: its last head, how old that head is, how many
    records were folded from it, and how many of its connections were refused.
  - A RECEIPT is the local record each half writes of its commands, the berth status it captured
    while the other's lease was held, and the other's folded heads and acknowledgements. It lists
    the channels used to carry coordination. After both halves finish and their receipts are present,
    the "t8-receipt" script, run on any checkout, joins the two receipts to check the combined outcome.
    The receipts never carry coordination between the halves.

  Claims on a shared resource

  - A claim on a steward-scoped resource first writes a PENDING lease, which the device's next head
    carries to the other device. By default every other admitted device is required. The signed
    policy under "Device roles constrain landing, never editing" changes the required set only
    for dev-integration. An acknowledgement proves the peer processed a head. A peer can still
    refuse individual records. A CID is the content identifier of one such record. For a claim
    the peer view reports refused_by on an explicit refusal of that CID, or unconfirmed when
    incomplete coverage could hide one. It checks the public list, then a separate authenticated
    summary of all lease-related and unclassified refusals if the full list exceeded 64 entries.
    A missing summary on overflow leaves coverage incomplete.
    A claim becomes EFFECTIVE, and the command exits 0, when all three conditions hold:
      (a) every required device has acknowledged it within 10 seconds,
      (b) no responding peer has refused the claim or supplied incomplete lease coverage, and
      (c) no live lease of another holder overlaps it (a pending lease counts as live), or the
          tie-break below gives this claim precedence.
    Otherwise the berth REFUSES: it exits with code 3,
    releases the pending lease, and prints a reason. Common examples include
      held by <device>/<session> since <time>
      unconfirmed: <device> last seen <age> ago
    A claim that already sees a folded lease of another holder that OVERLAPS it (same resource, both
    leases still live) refuses at once, without waiting. An absent device is never read as a free
    resource. When only one device is admitted, there is no one to wait for, and a claim is effective
    at once.
  - The contender's REFUSAL MOORING is a second session registration made only after its claim
    was refused; seeing it tells the holder it can release without racing that claim. It is how the
    two halves of the real-workspace scenario keep time with each other, not part of the berth's
    own rules, so only that scenario uses it.
  - Two claims are CONCURRENT when each was made before its device had folded the other's. The
    TIE-BREAK settles them the same way on both devices: the earlier claim time wins; on equal times,
    the device whose signing key sorts lower wins. Each claim carries the claim time its own device
    stamped on it, and both devices compare those same recorded values, never their own clocks.
  - Under the original policy "--offline-ok" can override an unconfirmed claim caused by silence.
    It cannot override a holder, an explicit refusal or incomplete refusal coverage. Even if a
    hook records an override attempt, incomplete coverage keeps the claim unconfirmed and the push
    cannot land. For silence the claim waits its 10 seconds first, then writes the OVERRIDE record:
    the named record that the silent device's absence was deliberately overridden, shown in "berth
    status" with the overriding device and session. The override takes effect once the silent
    device's last head is older than the lease time plus two margins: the CLOCK MARGIN (30 seconds,
    the difference allowed between two devices' clocks) and the FENCE MARGIN (30 seconds, how long
    before its lease ends a holder whose renewals no other device has acknowledged stops counting
    itself as the holder). A holder RENEWS a lease by claiming it again before its time limit runs
    out; the pre-push hook renews every third of its lease. With a 60-second lease, for example, an
    override takes effect once the silent device's last head is 120 seconds old. A device silent
    longer than that already is overridden at once, and the claim exits 0; otherwise the claim exits
    3 with the reason line ending "— override on the record" and the time it takes effect, and a later
    claim by the same session takes the lease then, without writing a second record. An agent session
    may override on its own judgment; the pre-push hook does so by rule for "dev-integration" and
    waits for the override to take effect before landing. The record reaches the other device when it is back, and from then on that device's
    berth refuses its own sessions on that resource, naming the overriding device and session, until
    the overriding lease is released or runs out. The berth cannot stop a revoked device that chooses
    to override; revocation only means its peers no longer acknowledge or count it. And if both
    devices override during the same break in the link, both hold the resource until the link
    heals; then the tie-break settles them, and the losing device's berth reports the refusal on
    that fold and releases its lease.

  Pushes, builds and deploys

  - A BUILD TAG is a marker in a commit message, such as "[build:edge]" or "[build:app]", that asks
    the shared build server to build when the commit reaches dev; "[build:edge]" also deploys to the
    test fleet. The PRE-PUSH HOOK runs the repository's checks before a push. A push's LANDING is
    what follows its checks: the transfer to dev and the moment it is read back. For a push to dev
    the hook claims "dev-integration" for its landing only: a lease of 600 seconds, held by the hook's own
    session on behalf of the pushing session and released once the transfer is read back from the
    repository. At its landing it also checks that no other holder holds "alpha-fleet" (when a pushed
    commit carries "[build:edge]") or "jenkins-dispatch" (any build tag); it claims neither. A refusal
    stops the push at its landing, after its checks; the checks it paid are recorded, so the next push
    reuses them. A session that watches a build or a deploy through to the end takes its own explicit
    claim on that resource for as long as it watches. A landing with no build tag may go ahead while
    a deploy is being watched, because it starts no build and reaches no fleet; a build or deploy that
    no session watches is not protected at all. Under the original policy the hook claims with "--offline-ok": when
    the other device is silent it writes the override, waits until the override takes effect (at most
    the lease time plus the clock and fence margins, 660 seconds) and then lands. That covers exactly
    one silent device; with two, the push is refused.

  Tags

  - The tag "act:host" means the scenario runs on a workspace host, not on a household mesh or the
    fleet. The implemented scenarios under "Two devices inside one container" give each device
    its own berth, key and peer daemon. The rule "Two real workspaces", tagged "requires:shem",
    runs them in two real workspaces,
    which needs both machines, the first ("ethosengine") and the second ("shem"); without the
    second that scenario is held, not failed.
    Each workspace runs its own half, holder on A and contender on B, with the same run name.
    The refusal mooring defined above tells the holder when to release.
    After the contender takes the released lane, it keeps that lease until the holder registers
    that it has read the contender's mooring and lease in its own berth status.
    Each half writes its own receipt, as defined above.
  - The tag "wip" marks scenarios whose steps are not implemented yet. The tag
    "concern:devices-share-one-berth" ties these scenarios to the habit they are the proof for. A
    HABIT is something this repository commits to doing reliably, each bound to a check that proves it.

  The roster root is the device that created the roster. Either A or B can be that
  device because the labels follow key order. For a lane revision its acknowledgement
  is a signature on the proposed policy. Its signature comes first and pauses landing.

  A cursor identifies the previous report. If B cannot recover it, B reports the gap
  and starts with a full current view. A newer verified binding is a later signed
  statement from A. When it lists no offer, B reports that the offer is no longer
  observed. Silence alone supplies no such statement or evidence of completion.

  Rule: Two devices inside one container

    Background:
      Given two devices of "matthew", "A" and "B", each with its own berth, its own key and its own peer daemon
      And matthew's roster admits both devices
      And session "claude-1" is moored on device A and session "codex-1" is moored on device B
      And the link between the two devices is up, and each device has folded the other's current head

    @work-presence @concern:agents-arrive-briefed
    Scenario: A contribution offer reaches a peer without claiming the landing lane
      When the agent on A offers to help with dev-integration
      Then B sees the offer from A and the lane remains free
      When the same agent withdraws that offer on A
      Then B sees the offer disappear without a release

    @work-presence @work-follow @concern:agents-arrive-briefed
    Scenario: A teammate resumes from a missing cursor and observes an explicit withdrawal
      Given B is following dev-integration from a missing cursor
      When the agent on A offers to help with dev-integration
      Then B's running report shows the current offer from A
      When the same agent withdraws that offer on A
      Then B's report loses the offer on a newer verified binding without claiming completion

    @work-presence @live-contacts @concern:agents-arrive-briefed
    Scenario: An agent can leave while the offer to help remains open
      When the agent on A offers to help with dev-integration
      Then B sees the offer from A and the lane remains free
      And B finds the note address for "claude-1" on A with activity unknown and no task, tool, process ID or file paths
      When "claude-1" leaves the berth on A
      Then B loses that contact and still sees the offer from A

    @work-presence @station-roundtrip @concern:agents-arrive-briefed
    Scenario: Agents see each other's station claims and can still contribute independently
      Given both devices declare the same station "work/A"
      When "claude-1" on A claims the station "work/A"
      Then B leaves "work/A" out of suggestions because A has claimed it
      When "codex-1" on B also claims "work/A" and edits its own checkout
      Then A sees both contributors to "work/A" without adopting the edit

    @lane-revision
    Scenario: The designated integrator waits for the second signature and the drain
      When both devices propose the roster root as the only direct integrator
      Then both devices still use the old policy and can withdraw readiness
      When the designated integrator acknowledges first and restarts its peer
      Then it cannot take the landing lane even with an offline override
      When the other device acknowledges that same revision and restarts its peer
      Then both devices report the same drain deadline and no direct landing yet

    Scenario: A claim on a shared resource held by the other device is refused naming who holds it
      Given session "claude-1" on device A holds the steward-scoped resource "dev-integration"
      And device B has folded the head from device A that carries that lease
      When session "codex-1" on device B claims "dev-integration"
      Then the claim exits with code 3
      And the reason line reads "held by" device A and session "claude-1" since the time A claimed it
      And device B's berth status lists that lease under device A, read from B's own fold
      And a claim by "codex-1" with "--offline-ok" is refused the same way, "held by" naming device A, because an override never overrides a held lease
      When session "claude-1" releases "dev-integration"
      And device B folds the head from device A that carries the release
      And session "codex-1" on device B claims "dev-integration" again
      Then the claim waits until device A's head acknowledges it, within 10 seconds, and exits 0

    @berth-push
    Scenario Outline: A push that would land, build or deploy is stopped while the other device holds what it needs
      Given session "claude-1" on device A holds the steward-scoped resource <resource> because <held_because>
      And device B has folded the head from device A that carries that lease
      When session "codex-1" on device B pushes to dev commits that carry <build_tag>
      Then the pre-push hook stops the push at its landing, after its checks
      And it prints the reason line "held by" device A and session "claude-1" for <resource>
      And no commit from device B reaches dev
      And device B holds none of "dev-integration", "alpha-fleet" or "jenkins-dispatch" afterwards

      Examples:
        | resource           | held_because                                                  | build_tag      |
        | "dev-integration"  | "its own push to dev is at its landing"                       | "no build tag" |
        | "alpha-fleet"      | "it claimed it explicitly to watch a deploy through to the end" | "[build:edge]" |
        | "jenkins-dispatch" | "it claimed it explicitly to watch a build through to the end"  | "[build:app]"  |

    Scenario: A silent device is read as unconfirmed, never as free
      Given no session on either device holds "dev-integration"
      And device A's peer daemon stops, and the last head device B folded from A is 3 minutes old
      When session "codex-1" on device B claims "dev-integration"
      Then the claim waits 10 seconds for device A's acknowledgement and exits with code 3
      And the reason line reads "unconfirmed:" naming device A, last seen about 3 minutes ago
      And no line of the output says the resource is free
      And device B holds no lease on "dev-integration"
      But a claim by "codex-1" on the container-scoped resource "cargo" is effective at once

    Scenario: An override taken while the other device is silent binds that device until the lease ends
      Given no session on either device holds "dev-integration"
      And device A's peer daemon stops, and the last head device B folded from A is 3 minutes old
      When session "codex-1" on device B, on its own judgment, claims "dev-integration" with "--offline-ok" and a 60-second lease
      Then the claim waits 10 seconds for device A's acknowledgement and exits 0, its override already in effect
      And device B's berth records an override naming device B and session "codex-1"
      When device A's peer daemon starts again and folds device B's next head
      Then device A's berth status shows B's lease on "dev-integration" marked as an override of A's silence, naming device B and session "codex-1"
      And a claim by "claude-1" on "dev-integration" on device A exits 3 with the reason line "held by" device B and session "codex-1"
      And once "codex-1" releases "dev-integration" and device A folds that release, a claim by "claude-1" on device A exits 0

    Scenario Outline: Two concurrent claims are settled once, the same way on both devices
      Given device A's signing key sorts lower than device B's
      And the link between the two devices is down
      When session "claude-1" on device A claims "dev-integration", stamped <a_time> by device A
      And session "codex-1" on device B claims "dev-integration", stamped <b_time> by device B
      And the link comes back before either claim's 10-second wait ends, and each device folds the other's head
      Then the claim on <winner> exits 0 and the claim on the other device exits 3
      And the losing claim's reason line reads "held by" <winner> and names its session
      And the losing device holds no lease on "dev-integration"
      And the berth status on device A and on device B names the same holder

      Examples:
        | a_time         | b_time         | winner     |
        | "12:00:00.200" | "12:00:00.700" | "device A" |
        | "12:00:00.700" | "12:00:00.200" | "device B" |
        | "12:00:00.200" | "12:00:00.200" | "device A" |

    @berth-push
    Scenario: A retired device stops counting without restarting the device that stays
      Given device B is an old workspace whose work matthew has moved to device A, and it is still running
      And session "codex-1" on device B still holds "alpha-fleet", left over from a deploy it was watching
      And device A has folded that lease, so a claim by "claude-1" on "alpha-fleet" on device A is refused naming device B
      When matthew, on device A, contests device B's entry, signing the Contest row on A and writing it into A's own roster file
      Then device A's berth status no longer lists device B or its lease on "alpha-fleet", with no pull and no restart
      And a claim by "claude-1" on "alpha-fleet" on device A exits 0 at once, with no other admitted device to wait for
      And device A drops device B's connections and refuses new ones exactly as it refuses a stranger's
      And "epr peer status" on device A counts the refused connections from device B
      And a push to dev from session "codex-1" on device B reaches its landing, where its claim on "dev-integration" is refused with the reason line "unconfirmed:" naming device A
      And that push writes one override record and waits for the override to take effect
      And when the test interrupts that wait, no commit from device B reaches dev and device B gives "dev-integration" back
      And device A's next push to dev is not blocked, and it carries the Contest row to the repository
      And device A's peer daemon was never restarted, so the sessions moored on A and the leases they hold were not interrupted

  Rule: Two real workspaces

    @requires:shem
    Scenario: Across two real workspaces, a held lane claim is refused naming who holds it, over the devices' own private link
      Given device A is the workspace on "ethosengine" and device B the workspace on "shem", both devices of "matthew"
      And device A takes the holder's half and device B the contender's half, each running these steps on its own workspace
      And this workspace's peer daemon has folded a fresh head from the other admitted device over their own link
      When the holder claims the lane named for this run and the contender then claims that lane after folding the holder's lease
      Then the holder's claim exits 0 and the contender's claim exits 3 naming the holder's device and session
      And the holder releases the lane after seeing the contender's refusal mooring
      And the contender's fresh claim after that release exits 0 and is released
      And the berth status each half captured while the other's lease was held lists the other's moorings and leases, read from its own fold
      And any relay on the path between the two peer daemons saw only encrypted traffic, inferred from the daemon's iroh QUIC guarantee and recorded with the declared relay URL in the receipt
      And this workspace's receipt records that every head and acknowledgement from the other device arrived through the peer daemon's link, and lists only the peer link as a coordination channel

  Rule: An incomplete list cannot hide a refusal of a landing
    # Shem saw 372 refusals, with only 64 CIDs listed, after 355 station records crossed.
    @wip
    Scenario Outline: A station backfill exceeds the public refusal list
      Given only devices A and B are admitted and no other lease overlaps my dev-integration claim on A
      And A has folded a fresh head from B acknowledging the head that carried my claim within 10 seconds
      And B refused 355 unrelated station records, filling its public list of 64 identifiers
      When B's signed head supplies the following separate coverage of additional lease or unknown refusals: <coverage>
      Then A reports my claim as <result>

      Examples:
        | coverage                              | result      |
        | complete with no lease refusals       | effective   |
        | complete with my claim refused        | refused_by  |
        | missing on an older peer              | unconfirmed |
        | incomplete with 65 unclassified CIDs  | unconfirmed |

  Rule: Device roles constrain landing, never editing
    The first role policy changes only dev-integration. Every admitted device must first
    sign the same list of members and always-on devices. Each freezes new claims and renewals
    before signing. Activation waits for old leases and the clock and fence margins to expire.
    After activation only always-on devices may land. Each needs acknowledgements from all
    other always-on devices. A sometimes-on laptop owes no acknowledgement. If it responds,
    an explicit refusal or incomplete refusal coverage still blocks settlement. No offline
    override is available under this policy.

    @wip
    Scenario: A laptop asks an always-on peer to land its candidate
      Given the only members are always-on devices A and B and sometimes-on laptop C
      And all three have activated the same signed policy and the lane is free
      When C publishes its candidate to a self/ branch on the shared forge
      And C sends its candidate ref and base to A through the berth inbox and disconnects
      And A fetches the candidate, reconciles it with dev and passes the normal gates
      And A claims dev-integration and folds B's fresh acknowledgement within 10 seconds
      And neither peer has reported a refusal and the lease evidence is complete
      Then A's lease is effective without C's acknowledgement
      And B sees A holding the lane and cannot obtain an overlapping lease
      When A completes its fast-forward push and releases the lane
      Then the forge's dev branch contains the reconciled candidate

    @wip
    Scenario: Restart does not erase a pending role change
      Given the roster requires signatures from A, B and C
      And A and B have frozen dev-integration and A holds both signatures naming A and B as always-on
      When A restarts before receiving C's agreement
      Then A refuses a direct landing and a renewal even with an offline override
      When A receives C's verified signature naming only A as always-on and the drain interval has elapsed
      Then A still reports the lane frozen and cannot start a new lease

    @wip
    Scenario: The steward changes landing roles a second time without interrupting station work
      Given each admitted device has activated the same landing policy
      When the devices stage a successor naming its predecessor and the full roster
      Then the prior policy still governs until the transition begins
      And a missing stage or a live landing prevents the first acknowledgement
      When every device has signed the successor and the lease drain has elapsed
      Then the successor governs even after a peer restart
      And neither a retired claim nor a renewal under the retired revision can settle
      And a participant on any device may still edit a station
