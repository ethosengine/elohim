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
  custody commitment. These drills measure process loss on one host.
  Loss of a physical household or network site needs separate evidence.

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

  In the single-reader trial, Matthew is down and James is online. Jessica must answer one direct request with the
  original bytes. For every stripe she must now hold at least four distinct
  indices and log a verified transfer of a previously missing shard from
  James during the read, identifying its CID and transport.

  The two-reader trial measures concurrent requests on this household fixture.
  Both clients ask Jessica at once before she has a complete copy. Each can retry
  once if Jessica names the requested artifact as syncing and says how long
  to wait. Both clients must verify their bytes within the same 60 seconds.
  That limit belongs only to the two household trials with two readers. Jessica logs when a search for a
  shard ends, even if she finds no peer to ask. Count background searches
  that finish during the reads. A separate trial requires two verified
  transfers to overlap on Jessica. James publishes another description
  after Matthew stops. Jessica starts recovering its missing bytes while
  adopting that description. Both clients ask before any shard arrives.
  Jessica must log both transfers starting before either verifies, then
  verify both and finish the repair for the new description. Her household
  profile allows two concurrent transfers and 8 MiB in flight. James can
  supply 4 MiB per second. The same retry and shared deadline apply.

  If James also goes offline before the first read, Jessica lacks the
  fourth index needed to reconstruct a stripe. She must report the
  incomplete artifact within ten seconds and keep her existing shards
  available for recovery. Jessica names a missing shard and its position.
  If the search is still running, she also names the artifact and tells
  the reader when to retry. A generic missing file or an unavailable
  storage service would leave the member guessing what happened.

  Each scenario uses fresh bytes. The harness restarts every process it
  stopped even after an assertion fails, checks all three peers' health,
  then releases the lock. A cleanup failure fails the scenario.

  # Run explicitly on an owned mesh with process control enabled.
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

  @wip @requires:owned-substrate @rs-concurrent
  Scenario: Two clients recover the same cold artifact from Jessica on the household test profile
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
    When with Matthew stopped the harness repeats both survivors' local-only checks immediately before two clients request the artifact together from Jessica
    Then both clients verify the original hash within 60 seconds total with at most one delayed retry each
    And the harness records how many background searches for these shards Jessica logged as finished during the reads
    And Matthew has no running storage process and does not answer direct storage requests
    And local-only checks show Jessica now holds at least four distinct indices in every stripe
    And Jessica logs a verified transfer from James during this read for every stripe, naming the transport and a shard CID absent from her pre-read inventory
    When the harness restores Matthew after the recovery drill
    Then all three storage peers respond successfully to their storage health checks

  @wip @requires:owned-substrate @rs-adoption
  Scenario: Jessica serves two readers while adopting a new description of the same artifact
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
    When James publishes a second description naming the artifact and Jessica starts fetching its missing shards in the background
    And the harness rechecks both local inventories and starts both clients before Jessica receives any new shard
    Then both clients verify the original hash within 60 seconds total with at most one delayed retry each
    And the harness records how many background searches for these shards Jessica logged as finished during the reads
    And Jessica starts a reader transfer and a background transfer before either verifies and checks both distinct shards from James within her device limits
    And Jessica finishes repairing the bytes for the second description
    And Matthew has no running storage process and does not answer direct storage requests
    And local-only checks show Jessica now holds at least four distinct indices in every stripe
    And Jessica logs a verified transfer from James during this read for every stripe, naming the transport and a shard CID absent from her pre-read inventory
    When the harness restores Matthew after the recovery drill
    Then all three storage peers respond successfully to their storage health checks

  @wip @requires:owned-substrate @rs-insufficient
  Scenario: A member gets an explicit incomplete result when the remaining peer cannot reconstruct the artifact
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
    When the harness also stops James before Jessica receives a read request
    Then Jessica has fewer than four indices of each stripe and no complete copy
    And a direct read from Jessica reports the artifact incomplete within ten seconds without changing her inventory
    When the harness restores James and Matthew
    Then all three storage peers respond successfully to their storage health checks
