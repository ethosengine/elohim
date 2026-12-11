@e2e @devflow @wip @concern:station-identity @requires:epr-cli @act:host
Feature: A plan's stations keep their records through every edit
  As a steward who keeps a plan as a living document
  I want each station's claims, deliveries, reviews and acceptance to stay with that station
  whatever I write around it
  So that my record of what is done and who checked it does not vanish when I journal, tick or
  reorder the plan, and the next session to pick up the work starts from that record.

  A habit is a behaviour the project declares it keeps, with a check that shows whether it does.
  A station is a named step of the work that serves one habit. Until the habit has a stations
  file of its own, a station is declared by one named checkbox line in a plan, for example
  "- [ ] **A — the gate keys on the slice** (serves push-gate-pays-once)", together with the
  "Verify:" paragraph under it that says how to check the work. The stations file is the habit's
  own list of its stations, kept beside the habit's definition. Once a habit has one, each of its
  stations is declared there, with its title, any capability tags such as "@requires:shem", its
  checks (the commands a machine can run) and its "Verify:" paragraph (the check in words), and a plan
  line that names the station only refers to it; the plan still tells the story of the work.
  Either way a station's identity is the habit it serves and its name ("A"), and nothing else, so
  moving or rewording the text around it cannot change which station it is. Renaming, splitting
  or retiring a station is done in the stations file, which records what a new station came from
  or why an old one was retired. Each claim records the version of the stations file it was made
  against, so whenever the list changes (a station added, renamed, split, merged or retired) the
  file's version must be raised; otherwise a later reader could not tell which list a claim was
  made under.

  A session is one working sitting of a person or an agent with the repository; before it acts it
  registers who it acts as, and every act it records is attributed to it.
  A station's work moves through four records: a session claims it, the session delivers it, a
  reviewer who did not do the work approves it, and the one the steward appointed to accept it
  accepts it. The steward, the person who owns the plan, acts through a session of their own,
  separate from the session that does the work. Each record is read back as the station's state:
  "claimed", then "fulfilled" once delivered, then "accepted". A reading can qualify a state:
  "fulfilled in worktree carry-x" names where the work was done, and "not established:
  self-review" says why an acceptance does not count. A plan line that names a station the habit
  has not declared reads "proposal". A station reads "stale" when the words a claim was made
  against have changed: its name, its title, its capability tags, its checks and its "Verify:"
  paragraph. Its checkbox and the text around it are not among them, so ticking a box or
  journalling never makes a station stale. "Stale" qualifies the state and does not replace it: a
  fulfilled station whose words changed still reads "fulfilled" and also "stale", and it is fresh again once a
  registered session checks the work against the new words and records a ruling that says so. A
  record that no longer belongs to any station is an orphan, which is what a station's identity
  exists to prevent.

  The same records brief a session when it starts. A session that restarts continues as a new
  generation of itself, its successor; the generation before is its predecessor. A successor does
  not inherit its predecessor's claims: it is shown them, labelled as the predecessor's, and claims
  a station for itself. The habit register marks the habits the steward has put in flight as
  active, and a starting session is also shown how many of their stations nobody has claimed and
  which one comes next. The records are kept per device, and the briefing is a reading taken at a
  moment, so it says which device it covers and how old it is: a station free here may already be
  claimed on the steward's other device, or since the reading was taken.

  To "ask native context" is to ask the repository's own command line for the records and state
  of a plan, a habit or a station. The "held" directory is where plans are parked when they are
  out of the current scope. A worktree is a second working copy of the repository; once the
  routine cleanup removes one, records made in it are shown as coming from a "retired" worktree,
  which is a removed working copy and not a retired station. A push to the remote runs quick
  checks first and long test runs after them.

  # These scenarios use a throwaway repository with one plan, one habit and a remote to push to;
  # they check that records stay attached to their stations, and do not accept real work.

  Background:
    Given an isolated repository with a plan whose stations serve one habit, and a remote it pushes to
    And the habit has no stations file unless a scenario says it has
    And the session that does the work is registered as an actor
    And a second session, the reviewer, is registered as an actor of its own
    And the steward's own session is registered as the steward

  Scenario: Journaling, ticking, inserting, rewording and moving the plan keep a station's records
    Given station "A" was claimed and delivered by the session, and approved by the reviewer
    When the steward appends a journal entry to the plan
    And the steward ticks the box on a different station
    And the steward inserts a new station above "A"
    And the steward rewords the title of a different station
    And the steward moves the plan to the held directory and back
    And the steward asks native context about the plan
    Then station "A" shows its claim, its delivery and its approving review
    And no record of station "A" is listed as an orphan
    And station "A" does not read "stale"

  Scenario: Recording a delivery ticks the station's box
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
    When the steward asks native context about the plan
    Then station "B" does not read "fulfilled"

  Scenario: Changing how a station's work is verified asks for it to be checked again
    Given station "A" was claimed and delivered by the session, and approved by the reviewer
    When the steward changes the "Verify:" paragraph of station "A"
    And the steward asks native context about the plan
    Then station "A" reads "stale" and asks for its check to be run again
    And its claim, delivery and review are still shown

  Scenario: The tick a delivery writes is not part of the promise, so a later journal entry leaves it fresh
    Given station "A" was claimed by the session while its box was empty
    And the session delivered station "A", which ticked its box after the claim was made
    When the steward appends a journal entry below the station list
    And the steward asks native context about the plan
    Then station "A" does not read "stale"

  @regression
  Scenario: Two plan lines that declare one station name are not resolved, not guessed
    Given the plan declares station "F3"
    And a second plan is added that also declares station "F3" serving the same habit
    When the steward asks native context about either plan
    Then neither line is treated as station "F3"
    And the reading names both lines and asks that one of them be renamed

  Scenario: Work done in a worktree is visible in the main checkout with its origin
    Given station "C" was claimed and delivered from a worktree named "carry-x"
    When the steward asks native context about the plan from the main checkout
    Then station "C" reads "fulfilled in worktree carry-x"
    And station "C" is not offered as work to start

  Scenario: The steward accepts in the main checkout work that was done in a worktree
    Given station "C" was claimed and delivered from a worktree named "carry-x"
    And the reviewer approved it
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
    And the steward appoints themselves as the one who may accept station "A"
    When the steward accepts station "A"
    Then station "A" reads "not established: self-review"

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

  Scenario: A station declared in the habit's stations file is listed under the habit
    Given the habit has a stations file that declares station "D"
    And a plan line names station "D"
    When the steward asks native context about the habit
    Then station "D" is listed with the stations file and the line where it is declared
    And the plan line that names station "D" is shown as a reference to it

  Scenario: Moving a plan's stations into the habit's stations file keeps their records
    Given the habit has no stations file
    And station "A" was claimed and delivered by the session, and approved by the reviewer
    When the steward moves the plan's stations into a new stations file for the habit
    And the steward asks native context about the habit
    Then station "A" is declared in the stations file and the plan line refers to it
    And station "A" shows its claim, its delivery and its approving review
    And station "A" does not read "stale", because its words did not change

  Scenario: A renamed station keeps its records, which read stale until checked again
    Given the habit has a stations file that declares station "A"
    And station "A" was claimed and delivered
    When the steward renames station "A" to "A1" in the stations file, recording that it was "A"
    And the steward asks native context about the habit
    Then station "A1" shows the claim and the delivery as made when it was named "A"
    And station "A1" reads "stale", because its name is part of the words that were promised

  Scenario: Splitting a station shows the old station's records as history, not as done
    Given the habit has a stations file that declares station "A"
    And station "A" was claimed and delivered
    When the steward splits station "A" into "A1" and "A2", recording that both came from "A"
    And the steward asks native context about the habit
    Then stations "A1" and "A2" each show the records of "A" as the history they descend from
    And neither "A1" nor "A2" reads "fulfilled"
    When the session claims station "A1"
    Then the claim is recorded and station "A1" reads "claimed"

  Scenario: A plan line that names a station the habit has not declared is a proposal
    Given the habit has a stations file that does not declare station "Z"
    And a plan line names station "Z" as serving that habit
    When the steward asks native context about the plan
    Then the line naming station "Z" reads "proposal"
    And the reading prints the command that declares station "Z" in the stations file
    When the session tries to claim station "Z"
    Then the claim is refused, saying station "Z" is not declared

  @regression
  Scenario: Changing the list of stations without raising the file's version is refused in seconds
    Given the habit has a stations file that declares station "A"
    When the steward adds station "E" to the stations file without raising its version
    And the steward pushes the change
    Then the push is refused within seconds, before any long test run starts
    And the refusal names the stations file and asks for its version to be raised

  @regression
  Scenario: Dropping a station without a reason or a successor is refused in seconds
    Given the habit has a stations file that declares stations "A" and "B"
    And station "B" was claimed by the session
    When the steward deletes station "B" from the stations file and raises its version
    And the steward pushes the change
    Then the push is refused within seconds, before any long test run starts
    And the refusal names station "B" and asks that it be retired with a reason or named by the station that continues it
    And station "B" and its claim are still shown, and no record of station "B" is listed as an orphan
