# Habit: elohim/eprfs/.epr-meta/device-answers-to-one-limit.habit.md (declared unwired).
# Plan: the envelope station of genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md.
# @act:host runs on this device alone; @offline requires no network.
# @wip: these Gherkin steps are not wired. The slices that make them true (S1 to S4 of the
# envelope-station sprint) are not built yet, so no step has a runnable check today.

@e2e @devflow @act:host @offline @wip @concern:device-answers-to-one-limit
Feature: My device answers to one limit and offers only the share I declare

  As a developer who works on several devices, I want each device to know which limit it
  answers to, to offer others only the part of it I choose, and to say honestly how that limit
  is held. Then a run that asks for more than a device offers is turned away before it starts,
  and a run that breaks its bound is stopped and tells me whose run it was.

  The words this story uses, so it can be read cold.

  - A DEVICE is one machine or workspace container of mine that holds its own key. I am its
    STEWARD.
  - A LIMIT is a ceiling on one resource, such as memory or cores. A device is often boxed in
    more than once: the machine has a ceiling, and a cluster, a container or my login session
    may put a tighter one inside it. The device's GOVERNING LIMIT for a resource is the tightest
    one it can see. A limit the device cannot see stays unknown; the device does not read unknown as
    unlimited.
  - The ENFORCER of a limit is whoever makes it bind: the kernel on a plain machine, the cluster's
    node agent inside a cluster, or the device itself when I have given it the power to.
  - My SHARE is the part of the governing limit I declare that this device offers to carried
    work. CARRIED work is work another device asks this device to run for it, under my grant.
    The CARRIER is the device that runs it. My device's OWN work is whatever I run on it myself.
  - A RUN asks for what it needs, its REQUESTS, before it starts. Admission compares those
    requests with what the device offers and answers yes or no. A request reserves nothing: the
    answer is given again for each run.
  - The TIER names how the bound is held. "Enforced" means the device's own control group holds
    it. "Delegated" means an outer enforcer, such as the cluster, holds it. "Bounded" means only
    process limits and lowered priority hold it, with no control group. "None" means nothing
    holds it.
  - ARK is the device's own process supervisor, the one that starts and watches the runs I ask
    of it. "epr device capacity" is the command that prints what my device has and answers to.
  - A WITNESS is the record the device keeps of a run that was stopped, kept where I can read it
    with "ark witness ls".

  Background:
    Given I am a developer using a device that I steward
    And the device runs on Linux

  Scenario: A workspace on bare metal answers to the machine's limit
    Given my device is a workspace on a personal machine with no cluster and no container around it
    And my login session may delegate memory, cores and process counts
    When I run "epr device capacity"
    Then the memory and core figures are shown as what the kernel reports
    And the governing limit for each resource is the machine's own
    And the enforcer of that limit is named as the device itself
    And no outer enclosure is listed

  Scenario: A workspace inside a cluster answers to the workload's limit and still shows the machine's
    Given my device is a workspace inside a cluster workload whose memory limit is lower than the machine's
    When I run "epr device capacity"
    Then the governing limit for memory is the workload's limit
    And its enforcer is named as the cluster's node agent
    And the machine's larger figure is still shown, marked as what the kernel reports
    And the tier is "Delegated", not "Enforced"

  Scenario: A virtual machine's outer limit is not invented
    Given my device is a virtual machine whose host caps its memory below what the machine reports
    When I run "epr device capacity"
    Then the memory figure is marked as what the kernel reports
    And the line says the host's own limit is not visible from inside
    And no governing limit lower than the reported figure is shown

  Scenario: I declare a share and that share is what the device offers
    Given my device's governing memory limit is 30 GiB
    When I declare with the device's own command that this device offers half of it to carried work, as a fraction and not a fixed figure
    Then "epr device capacity" shows the offer as 15 GiB
    And the declaration is kept only on this device, in its own configuration directory
    When the governing limit later becomes 20 GiB
    Then the offer reads 10 GiB without my declaring anything again

  Scenario: A run that asks for more than the offer is refused before it starts
    Given my device offers 15 GiB of memory to carried work
    And the cluster workload around it, not my declaration, is what limits it to 30 GiB
    When another device asks it to carry a run that requests 20 GiB of memory
    Then the run is refused before any process starts
    And the refusal names my declared share as the limit it honoured
    And the refusal names what the asker can do instead
    And the same run asking for 10 GiB is accepted

  Scenario: A request reserves nothing
    Given my device offers 15 GiB of memory to carried work and no carried run is in progress
    When a carried run that requests 10 GiB is accepted and is now using 8 GiB
    And a second carried run asks for 10 GiB
    Then the second is judged against the 8 GiB in use now, and is refused
    And no 10 GiB was held back for the first run beyond what it uses
    And once the first finishes, a new request for 10 GiB is accepted again

  Scenario: A run that exceeds its bound is stopped and the stop is witnessed
    Given my login session lets the device hold bounds with its own control group
    And a carried run has been accepted with a memory request of 1 GiB
    When that run grows past its bound
    Then the device stops the run and no other run is stopped
    And a witness records that the run was stopped for exceeding its bound
    And the witness names the runner and its steward
    And the tier recorded with the witness is "Enforced"

  Scenario: Where no control group is delegated the tier says so
    Given my device is not allowed to create control groups of its own
    When I run "epr device capacity"
    Then the tier is "Bounded", not "Enforced"
    And the line says only process limits and lowered priority hold the bound

  Scenario: A device with no declared share offers nothing to carried work and still runs its own
    Given I have declared no share on this device
    When another device asks it to carry a run that requests 1 MiB of memory
    Then the run is refused and the refusal says no share has been declared
    And the refusal names this device's steward as the one who can declare it
    When I start a run of my own on the device
    Then it runs
    And "epr device capacity" shows the offer to carried work as nothing

  Scenario: A limit the device cannot see lets its own work run and refuses carried work
    Given the device cannot read its memory limit
    When I start a run of my own that states its memory request
    Then it runs and is marked as running without a known limit
    When another device asks it to carry a run
    Then the run is refused and the refusal says the limit is unknown
