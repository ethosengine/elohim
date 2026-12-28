@e2e @resilience @local @concern:blob-durability @dataplane @act:i
Feature: A household artifact remains readable after its storing peer stops
  As a household member entrusting a large artifact to consenting peers
  I want a surviving peer to recover the same bytes when the original peer stops
  So that losing one storage process does not require an operator to restore my artifact.

  The owned test mesh has three storage peers. Matthew is the ingest peer and receives the original
  artifact; Jessica and James are the designated surviving peers. This drill isolates recovery between storage peers:
  requests go directly to storage, without a doorway gateway. The test harness owns these processes and their
  test data, so it may stop and restart them. Test-integrity controls make the
  observation trustworthy: the exclusive drill lock prevents
  another fault test from changing the measured topology. Each eligible peer
  has declared its consent to hold public artifacts through an active commons
  custody commitment. The reconstruction behavior remains an open acceptance
  obligation awaiting evidence. This proves process loss on one host, not loss
  of a physical household or network site.

  Each run creates a fresh 68 MiB artifact and records its byte CID, the
  content hash used to check the final read. Reed–Solomon encoding splits
  the artifact into four 16 MiB stripes and a final 4 MiB stripe. Each
  stripe has four data shards and three parity shards. Shards are 4 MiB
  each in the first four stripes and 1 MiB each in the last. Any four
  distinct shard indices recover their stripe. A missing fourth index in
  the last stripe makes recovery impossible even with all other stripes intact.

  Publishing a description naming those bytes to Matthew triggers placement.
  Matthew must log each survivor's acknowledgement by stripe, index and
  shard CID. Before stopping Matthew, the harness checks all seven shard
  indices per stripe across the household. It checks the two survivors
  again immediately before the read. Both checks inspect local storage
  without fetching data. Neither survivor may hold a complete copy or
  enough shards to reconstruct any stripe alone.

  With Matthew down, Jessica must answer one direct request with the
  original bytes. For every stripe she must now hold at least four distinct
  indices and log a verified transfer of a previously missing shard from
  James during the read, identifying its CID and transport.

  Harness lifecycle invariant: an After-scenario hook always restores Matthew
  if this drill stopped him, including when any assertion fails. That hook
  verifies storage health and releases the lock; cleanup failures fail the
  scenario. The final steps additionally exercise successful-path restoration.

  # WIP is an unfulfilled acceptance obligation. Explicit owned-mesh runs can
  # measure it with A2O_RUN_WIP=1.
  @wip @requires:owned-substrate @rs-source-loss
  Scenario: One surviving peer reconstructs fresh bytes from the surviving shard holders
    Given the harness holds the exclusive drill lock on its owned household mesh
    And Jessica and James have active commons consent commitments and are eligible for public-artifact placement
    And an artifact of 68 MiB, above the erasure-coding threshold
    And the artifact is unique to this run and its original content hash is recorded
    When the harness sends the artifact to Matthew by PUT under its recorded content hash
    Then Matthew returns HTTP 200 or 201 for the artifact
    When the harness publishes a content record to Matthew naming this artifact to request peer custody
    Then Matthew logs each survivor's shard acknowledgements and local-only checks find all seven indices of every stripe across the household
    And local-only checks show Jessica and James hold at least four distinct indices together in every stripe, fewer than four each and no complete copy
    When the harness stops Matthew after placement is proven
    Then Matthew has no running storage process and does not answer direct storage requests
    When with Matthew stopped the harness repeats both survivors' local-only checks immediately before the client requests the artifact directly from Jessica
    Then the returned bytes match the original artifact hash
    And Matthew has no running storage process and does not answer direct storage requests
    And local-only checks show Jessica now holds at least four distinct indices in every stripe
    And Jessica logs a verified transfer from James during this read for every stripe, naming the transport and a shard CID absent from her pre-read inventory
    When the harness restores Matthew after the recovery drill
    Then all three storage peers respond successfully to their storage health checks
