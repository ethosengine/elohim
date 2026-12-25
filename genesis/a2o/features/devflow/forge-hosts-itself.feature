@e2e @devflow @act:host @requires:epr-cli @local @wip
Feature: The project is built, landed, released and run on its own devices, and other people can rely on them too
  Matthew's project helps people keep their work on devices they own, connected to one another. Yet the
  project itself has been made on rented services: GitHub keeps the code, Jenkins builds it, and other
  companies' servers hold its programs. If one of those services stops or changes its terms, the work stops
  too. Matthew does not want to ask others to depend on something the project does not depend on itself.
  These stories describe the day he can stop worrying about it: his own devices carry a change from an edit
  to a running program, they recover without him, they can say who answers for every program, and another
  person can use the same service and still leave whenever they like. They also do it quickly, because every
  other part of the project is delivered this way. The work slows down only where someone chose that it should.

  Words used below:
  - The FORGE is everything that takes a change from being written to running: the shared code, the checks,
    the builds, the stored programs, and the releases.
  - An OUTSIDE SERVICE is any server the project does not run on its own devices: GitHub, Jenkins, the
    image and package stores named Harbor and Nexus, and the public sites that compilers and packages come
    from. An internet connection and the AI models Matthew works with are not counted
    here. The project still depends on those.
  - The LINUX KERNEL, the core of the operating system, is something Matthew has chosen to build on. These stories
    do not try to replace it.
  - A BASE SYSTEM is what a machine has when Linux has just been installed: the kernel, and the few libraries and
    commands that come with it.
  - The STARTER PACKAGE is the one thing a new machine is given by hand. It is a small Linux package, made by the
    project, with the programs that let a machine join Matthew's devices and take everything else from them.
  - Matthew's DEVICE LIST names the devices he accepts as his own. They reach one another directly.
  - A CHECK is a set of tests a change must pass. A device signs the result of each check it runs.
  - A RECORD is a signed note of something that happened, such as a check that passed, a build, a landing or a
    permission. The devices send each other their records, and each device keeps its own copy.
  - MAIN is the shared history of the project's code. A change LANDS when main moves to include it. Each device holds a copy
    of main. While one device lands a change it holds the LANDING LOCK, so that no other lands at that moment.
  - An OVERRIDE is a recorded decision to land without waiting for a device that has not answered. That is
    normal for a device that is switched off. For a device that is running, it means the device answered too late.
  - A DELIBERATE STOP is a wait or a refusal that a person asked for or a written rule requires: an approval,
    a failed check, a permission taken back, or Matthew's order that all landings stop.
  - An ACCIDENTAL DELAY is any other lost time: a running device that answers late, a missing tool, a repair by
    hand, or a check run again although its result still holds. Lost time nobody can explain counts here too.
  - The FINGERPRINT of a file is computed from its bytes, so a changed file has another fingerprint.
  - A BUILD KEY is computed from everything a build reads: the source, the tools and the settings. Devices
    with the same key can use one another's build.
  - The STORAGE PROGRAM is the project's largest program, about 534 MB, and it is slow to build.
  - A TOOL is a program people use to work on the project. A SERVICE is a program that keeps running.
  - A RELEASE offers a built program to devices that follow it. APPROVING it is a person's signed act.

  Background:
    Given Matthew's device list includes "study", "laptop" and "travel", which he writes code on
    And each of them holds the code the project really ships, not a copy made for a test

  Rule: A working day needs no outside service

    @concern:sprint-lands-each-closure-once
    Scenario: A change lands while GitHub and Jenkins are away, and GitHub catches up afterwards
      Given neither GitHub nor Jenkins can be reached from any of Matthew's devices
      And "laptop" has run a long check on Matthew's change, and it passed
      When Matthew lands that change from "study"
      Then "study" uses the signed result from "laptop" and does not run that check again
      And main on "study", "laptop" and "travel" includes the change
      And the landing record names "study" as the device that landed it and "laptop" as the device that ran the check
      When GitHub can be reached again
      Then GitHub's copy of main moves forward to the same change, and no earlier change is lost

    @concern:sprint-lands-each-closure-once
    Scenario Outline: Either device can take the storage program from the other instead of building it
      Given <builder> has built the storage program from the current main
      And <taker> needs the same program, does not hold it, and has the same build key for it
      And no outside service can be reached
      When <taker> asks Matthew's devices for the storage program
      Then <taker> receives it from <builder> and installs it without compiling anything
      And the installed program has the fingerprint that <builder> signed
      And the record shows how long the transfer took beside how long <builder> took to build it
      And the transfer took less time than the build

      Examples:
        | builder  | taker    |
        | "study"  | "laptop" |
        | "laptop" | "study"  |

    @concern:sprint-lands-each-closure-once
    Scenario Outline: A damaged or missing store never gives a wrong program
      Given "laptop" is taking the storage program from "study"
      When <fault>
      Then "laptop" <recovery>
      And it says that <reason>
      And the program it installs in the end has the fingerprint its record names

      Examples:
        | fault                                              | recovery                                   | reason                                   |
        | "study" is switched off part-way                   | builds the program itself                  | "study" stopped answering                |
        | one received piece does not match its fingerprint  | discards that piece and asks for it again  | the piece was damaged                    |
        | Matthew has emptied the program store on "study"   | builds the program itself                  | no device holds the program              |

    @concern:push-gate-pays-once
    Scenario: The same source and tools give the same program on two devices
      Given "study" and "laptop" have the tools that the project declares, at the declared versions
      And Matthew's terminal sessions on the two devices use different search paths
      When each device builds the storage program from the same main without using the other's build
      Then both builds have the same build key
      And both programs have the same fingerprint

    @concern:push-gate-pays-once
    Scenario: When two devices cannot share a result, the forge says what differs
      Given "laptop" has a different version of Node, one of the declared tools, from the version the project declares
      And "study" has the declared version and has already passed a check that uses Node
      When "laptop" needs the result of that check
      Then "laptop" runs the check itself
      And it names Node as the difference, shows both versions, and says how to install the declared one

  Rule: The forge looks after itself: it recovers, passes on what Matthew decides, and keeps working for weeks

    @concern:devices-share-one-berth
    Scenario: A device that restarts is always heard again
      Given "study" and "laptop" are exchanging records
      When the program on "laptop" that exchanges records is killed and started again 50 times, and "laptop" writes a new record after each start
      Then "study" receives each new record within 60 seconds of that start
      And nobody restarts anything else to make that happen

    @concern:sprint-lands-each-closure-once
    Scenario: A device that loses power while landing finishes the landing itself
      Given "study" holds the landing lock and its copy of main has just moved to Matthew's change
      And "study" loses power before it records that the landing is finished
      When "study" starts again
      Then "study" finds the unfinished landing, records it as finished and releases the lock
      And "laptop" can land the next change, which contains Matthew's
      And Matthew has not typed a repair command on either device

    @concern:sprint-lands-each-closure-once
    Scenario: A permission Matthew takes back stops counting on every device
      Given Matthew gave "laptop" permission for 24 hours to run checks for his other devices
      And "laptop" is running a check for "study" under that permission
      When Matthew takes the permission back on "study"
      And "laptop" next exchanges records with "study"
      Then "laptop" stops the check and signs no result for it
      And neither device accepts a result that "laptop" finished under that permission after Matthew took it back

    @concern:devices-share-one-berth
    Scenario: A device's history can outgrow one message without hiding the newest record
      Given "study" has written 40,000 records, more than the roughly 30,600 that fit in one message between devices
      When Matthew records on "study" that all landings must stop
      Then "laptop" receives that newest record
      And "laptop" refuses to land a change until Matthew lifts the stop

    @concern:sprint-lands-each-closure-once
    Scenario: Twenty ordinary landings in a row need no rescue
      Given each of Matthew's three devices has ordinary changes to land
      And the count of landings starts at zero
      And each of these sets the count back to zero: overriding a device that is running, a repair by hand, a deliberate stop that was bypassed, or any other accidental delay that keeps a change from landing
      And a deliberate stop that was respected, or an override for a device that is switched off, leaves the count as it is
      When the devices take turns landing their changes until the count reaches twenty
      Then the record lists every attempt to land, with the reason for each time the count went back to zero
      And at least 18 of the 20 held the landing lock for less than 120 seconds
      And all three devices end with the same main

  Rule: The forge runs on programs it built itself

    @concern:runtime-upgrade-propagation
    Scenario: The change Matthew lands is running on his household machine, which then helps land the next one
      Given Matthew's household machine "attic" is also on his device list and runs the project's own services, including the storage program
      And one of the project's own programs starts those services on "attic" and restarts them if they stop
      And "attic" holds a note that Matthew saved last week
      And Matthew's change to the storage program has landed on main
      And no outside service can be reached
      When "laptop" builds the new storage program and Matthew approves its release
      Then "attic" takes the new program from "laptop" and restarts the storage service on it
      And Matthew can still read last week's note from "attic"
      When Matthew's next change needs a check
      Then "attic" runs that check while serving on the new program
      And "study" lands the change using the signed result from "attic"

    @concern:builds-take-nothing-ambient
    Scenario: A blank machine becomes a working device with only Matthew's other devices to learn from
      Given "bench" is a new machine with only a base system, and none of the project's code, tools or packages
      And no outside service can be reached, including the one that Linux itself installs programs from
      And "study" has made the starter package, and Matthew has carried it to "bench" on a memory stick
      When Matthew sees that its fingerprint on "bench" is the one "study" shows, and installs it
      And he adds "bench" to his device list and connects it to "study"
      Then "bench" receives the code, the compiler, the packages and the project's own tools from "study"
      And "bench" checks each one against the fingerprint the project records for it
      And "bench" builds one of the project's programs and passes its check
      And the programs it received run with the libraries they brought, and not with those of the base system
      When "bench" is switched off and on again
      Then the project's own services start by themselves, and "bench" is connected to "study"
      When "study" is switched off and another blank machine is given a starter package made by "bench"
      Then that machine can receive the same things from "bench"

  Rule: Someone answers for every program, and other people can rely on the forge without being held by it

    @concern:build-earns-reach-by-attestation
    Scenario: Matthew asks a running program where it came from, and who answers for it
      Given "attic" is running a storage program released by Matthew's devices
      And "attic" is disconnected from every other device
      When Matthew asks "attic" where that running program came from
      Then "attic" names the exact source it was built from and the person or agent who wrote each change since the last release
      And it names the device that built it, the checks it passed and the device that ran each check
      And it names Matthew as the person who approved the release
      And "attic" verifies the signature on each of those records from what it already holds
      And anything that has no record is shown as unknown

    @concern:runtime-upgrade-propagation
    Scenario: A release that turns out to be wrong is taken back everywhere, and the record keeps the reason
      Given "attic" and "travel" run a release that Matthew approved
      And "laptop" repeats one of that release's checks and it fails
      When Matthew takes the release back and gives the failed check as the reason
      Then "attic" and "travel" each return to the release they ran before, once they hear of it
      And no device that follows Matthew's releases installs the withdrawn one
      And the record still shows the approval, the failed check, and the withdrawal with its reason

    @concern:build-earns-reach-by-attestation
    Scenario: Caleb relies on Matthew's forge, and keeps everything when he stops
      Given Caleb is another person, with his own device "workshop" and his own device list
      And Matthew has shared one of the project's tools and its source with Caleb, and nothing else
      When Caleb asks Matthew's devices for the tool
      Then "workshop" receives the tool and the records that say who answers for it
      And "workshop" installs it only after Caleb approves it by his own rules
      When "workshop" builds the tool from the shared source and gets the same fingerprint
      Then the tool's record counts two people who built it with the same result, Matthew and Caleb
      And when another of Matthew's devices builds it too, the count stays at two, because it counts people and not devices
      When Matthew's devices go away for good
      Then Caleb can still run the tool, build it, change it, and land his change on his own copy
      And Caleb can share his version with others without an account or a permission from Matthew

  Rule: Work moves fast, and slows down only where someone chose that it should

    @concern:push-gate-pays-once
    Scenario: A small change pays once, and only for what it touches
      Given Matthew's change touches one program, and the project has checks for that program and for many others
      And the change contains a formatting mistake that a check of a few seconds can find
      When Matthew asks "study" to land the change
      Then "study" reports the mistake before it starts any check that takes longer than two minutes
      When Matthew corrects the mistake and asks again
      Then each check that the change can affect runs once, on one of Matthew's devices
      And no check that the change cannot affect runs on any of them
      And the change lands

    @concern:push-delivers-within-budget
    Scenario: Changes to the rest of the project reach a running program sooner than they did on rented services
      Given ten changes to parts of the project other than the forge itself, such as the learning app and the storage program
      And the times that Jenkins took to deliver its last ten changes, from the request to land to the running program
      When Matthew's devices land, build and release the ten changes and "attic" runs each of them
      Then the record divides the time of each change into work, deliberate stops and accidental delays
      And leaving out the deliberate stops, both the median time and the second-longest time of the ten are shorter than those of Jenkins
      And every accidental delay is listed with its cause, the longest first

    @concern:runtime-upgrade-propagation
    Scenario Outline: The same release meets more care the more people rely on the device it reaches
      Given Matthew has released a new version of one of the project's tools
      And <device> follows that tool, and is <use>
      When <device> hears of the release
      Then <device> <what happens>
      And any wait is recorded as a deliberate stop, with the person or the rule that asked for it

      Examples:
        | device     | use                                            | what happens                                                                          |
        | "travel"   | where Matthew tries out new work               | installs it at once, and goes back to the old version if the new one does not stay up |
        | "attic"    | the machine Matthew's household relies on      | waits until Matthew approves the release                                              |
        | "workshop" | the device of Caleb, who is another person     | waits until Matthew and Caleb have both approved it, and for the time Caleb has set   |
