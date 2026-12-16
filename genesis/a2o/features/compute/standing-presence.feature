@act:i @compute @concern:standing-presence
Feature: A steward can share relay capacity without surrendering control
  A station is a shared task. A participant can show teammates which station they
  are working on and withdraw that signal. A relay forwards it on their behalf.
  Each slot covers one active sender. Sharing a signal never completes the task.
  A station can reference a private file. Holding its encrypted shards gives a
  relay no right to read it, and ending a signal leaves custody unchanged.
  These isolated checks use simulated time for expiry and temporary keys for peers.

  Scenario Outline: <change>
    Given an isolated station placement fixture
    When <change>
    Then <outcome>

    Examples:
      | change                                                                                | outcome                                                                                 |
      | a roster device outside the station room connects                                      | it cannot send or receive focus through the relay or on the direct fallback path          |
      | a steward adjusts an offer and the issuer later raises its ceiling                    | the new agreement offers zero slots until the steward consents again                    |
      | a station goes from idle to two senders and back to idle                              | the relay reserves two slots on demand and returns both on withdrawal                   |
      | two spaces each request two slots from a device offering three                        | the second request is refused and the first reservation survives                        |
      | another workload tries to use the live session grant                                  | placement refuses the unrelated work                                                    |
      | a host cannot enforce its resource limits                                             | the sender delivers directly and the host reserves nothing                              |
      | a sender can reach a reader only through a relay                                      | the reader sees the signed station and its withdrawal and the host releases its slot    |
      | the host records the same delivery count twice                                        | only new deliveries count and no station is marked complete                             |
      | an outsider knows the room address                                                    | the outsider cannot join or read the station                                            |
      | a reader removes a sender from its admitted set                                       | the station signal disappears immediately and replay cannot restore it                  |
      | hosts disconnect one at a time and return together                                    | placement selects two hosts then one then none then two                                 |
      | one host disconnects and the other loses and regains permission                       | the reader sees updates through the survivor then directly then through the relay again |
      | a one day pilot grant reaches its deadline                                            | the original credential stops working                                                   |
      | the issuer key goes offline at renewal, returns, then the steward withdraws the offer | renewal fails without the key, succeeds on return and stops on withdrawal or expiry     |
      | a custodian holds all encrypted shards and a reader loses one shard                   | the reader recovers the private file while the custodian sees only ciphertext           |
      | the claimant supplies an explicit fulfilment for the station                          | the station records the contribution as fulfilled                                       |
