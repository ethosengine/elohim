@e2e @devflow @wip @concern:station-identity @requires:epr-cli @act:host
Feature: A plan's stations keep their records through every edit
  As a steward who keeps a plan as a living document
  I want each station's claims, deliveries, reviews and acceptance to stay with that station
  whatever I write around it
  So that my record of what is done and who checked it does not vanish when I journal, tick or
  reorder the plan, and the next session to pick up the work starts from that record.

  A station is one named checkbox line in a plan, for example
  "- [ ] **A — the gate keys on the slice** (serves push-gate-pays-once)", together with the
  "Verify:" paragraph under it that says how to check the work. Its identity is the habit it
  serves and its name ("A"), and nothing else in the plan, so moving or rewording the text around
  it cannot change which station it is.
  A station's work moves through four records: someone claims it, delivers it, a reviewer who did
  not do the work approves it, and the steward accepts it. Each act is attributed to the session
  that did it, which is why a session must first register who it acts as.
  The same records brief a session when it starts. A session that restarts continues as a new
  generation of itself, its successor; the generation before is its predecessor. A successor does
  not inherit its predecessor's claims: it is shown them, labelled as the predecessor's, and claims
  a station for itself. The habit register marks at most two habits active, the work the steward
  has put in flight, and a starting session is also shown how many of their stations nobody has
  claimed and which one comes next.

  # The records live in the repository's append-only ledger, which the epr CLI reads and writes.
  # "Asks native context" means running the CLI's context reading for the plan, which reports each
  # station's records and state. The "held" directory is where plans are parked when they are out
  # of the current scope. These scenarios use a throwaway repository with one plan and one habit;
  # they check that records stay attached to their stations, and do not accept real work.

  Background:
    Given an isolated repository with one plan whose stations serve one habit
    And the session holds a registered actor claim

  Scenario: Journaling, ticking, inserting and moving the plan keep every station's records
    Given station "A" was claimed, delivered and approved by a reviewer who did not do the work
    When the steward appends a journal entry to the plan
    And the steward ticks the box on a different station
    And the steward inserts a new station above "A"
    And the steward rewords the title of a different station
    And the steward moves the plan to the held directory and back
    And the steward asks native context about the plan
    Then station "A" shows its claim, its delivery and its approving review
    And no record of station "A" is listed as an orphan

  Scenario: A ticked box means the station was delivered by a registered actor
    Given station "A" was claimed by the session
    When the session records its delivery of station "A"
    And the steward asks native context about the plan
    Then the box on station "A" is ticked in the plan
    And station "A" reads "fulfilled"

  @regression
  Scenario: A box ticked by hand with no delivery behind it is named, not trusted
    Given station "B" has no claim and no delivery
    When the steward ticks the box on station "B" by hand and pushes the plan
    Then the push prints a warning that a box means delivered by a registered actor
    And the warning names the command that records the delivery of station "B"

  Scenario: Changing a station's check asks for its work to be checked again
    Given station "A" was claimed, delivered and approved by a reviewer who did not do the work
    When the steward changes the "Verify:" paragraph of station "A"
    And the steward asks native context about the plan
    Then station "A" reads "stale" and asks for its check to be run again
    And its claim, delivery and review are still shown

  Scenario: A journal entry after a delivery that ticked the box does not make a station stale
    Given station "A" was claimed and delivered
    And the delivery ticked the box on station "A"
    When the steward appends a journal entry below the station list
    And the steward asks native context about the plan
    Then station "A" does not read "stale"

  @regression
  Scenario: Two lines that give one station the same name are refused, not guessed
    Given a second plan that also declares a station named "F3" serving the same habit as the first
    When the steward asks native context about either plan
    Then neither line is treated as station "F3"
    And the reading names both lines

  Scenario: Work done in a worktree is visible in the main checkout with its origin
    Given station "C" was claimed and delivered from a worktree named "carry-x"
    When the steward asks native context about the plan from the main checkout
    Then station "C" reads "fulfilled in worktree carry-x"
    And station "C" is not offered as work to start

  Scenario: The steward accepts in the main checkout work that was done in a worktree
    Given station "C" was claimed and delivered from a worktree named "carry-x"
    And a reviewer who did not do the work approved it
    And the steward appoints themselves as the one who may accept station "C"
    When the steward accepts station "C" from the main checkout
    And the steward asks native context about the plan
    Then station "C" reads "accepted"
    And its delivery is shown as coming from worktree "carry-x"

  @regression
  Scenario: A worktree's records survive its removal
    Given station "C" was claimed and delivered from a worktree named "carry-x"
    When the routine cleanup of finished worktrees removes the worktree "carry-x"
    And the steward asks native context about the plan from the main checkout
    Then station "C" reads "fulfilled in retired carry-x"

  @regression
  Scenario: An approval by the one who did the work does not establish acceptance
    Given station "A" was claimed and delivered by the session
    And the same session recorded an approving review of station "A"
    When the steward accepts station "A"
    Then station "A" reads "not established: self-review"

  @wip
  Scenario: A restarted session is shown its predecessor's station and the next station in flight
    Given the habit that the stations serve is marked active in the habit register
    And station "A" was claimed by the session
    And station "B" has no claim
    When the session restarts and its successor starts on the same device
    Then the successor is shown station "A" labelled as its predecessor's claim, naming that generation
    And station "A" is not listed among the successor's own claims
    And the successor is shown the command that claims station "A" for itself
    And it is told how many seconds ago that reading was taken
    And it is told that the reading covers this device only
    And it is told how many stations under the active habit have no claim, with station "B" as next
