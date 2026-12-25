@e2e @dataplane @act:i @requires:household-nodes @concern:measure-runs-on-a-peer
Feature: The devices of a household have found each other
  A household keeps its content on its members' own devices, so that a lesson or a photo is still there
  when one device is off. That works only while the devices know of each other and are connected. A person
  who has just switched the devices on, or who is about to rely on them, wants a plain yes or no before
  trusting them with anything.

  The question is asked of the devices that are running now. It only reads: it stops nothing, stores
  nothing and changes nothing, so it can be asked at any time.

  Words used below:
  - The HOUSEHOLD RECORD is a file, written when the household was set up, that lists its devices and the
    address of each. It stays when a device is switched off, so it does not show that a device is running.
  - Each device has an ID of its own on the household's network and states it when asked.

  Scenario: Every device of the household has found all the others
    Given the household record lists at least two devices
    And each listed device answers and states an ID that no other listed device states
    When each device is asked which devices it has found and how many it is connected to
    Then each device has found every other device in the household record
    And each device is connected to at least as many devices as there are others in the household record
