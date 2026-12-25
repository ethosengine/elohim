@e2e @dataplane @act:i @requires:household-nodes @concern:measure-runs-on-a-peer
Feature: The devices of a household have found each other and are connected
  A household keeps its content on its members' own devices, so that a lesson or a photo is still there
  when one device is off. That works only while the devices know of each other and are connected. A person
  who has just switched the devices on, or who is about to rely on them, wants a plain yes or no before
  trusting them with anything.

  The question is asked of the devices that are running now. It only reads: it stops nothing, stores
  nothing and changes nothing, so it can be asked at any time. When every step below passes the answer is
  yes; when one fails the answer is no, and the failed step says which device and what is missing.

  It is also the first question of a household that one device can ask another to answer in its place,
  which is why it carries the tag for measuring on another device.

  Words used below:
  - The HOUSEHOLD RECORD is a file, written when the household was set up, that lists its devices and the
    address of each. It stays when a device is switched off, so it does not show that a device is running;
    each device is therefore asked before anything else is checked.
  - Each device has an ID of its own on the household's network and states it when asked.
  - A device has FOUND another when it knows that the other exists and names it by its ID. It is CONNECTED
    when there is an open link between them. A device can find another without being connected to it. A
    device names those it has found, but gives only the number of its connections. So a yes does not prove
    which devices the links go to: a link to a device outside the household counts too.

  Scenario: Every device of the household has found all the others and has enough connections
    Given the household record lists at least two devices
    And each listed device answers and states an ID that no other listed device states
    When each device is asked which devices it has found and how many it is connected to
    Then each device has found every other device in the household record
    And each device is connected to at least as many devices as there are others in the household record
