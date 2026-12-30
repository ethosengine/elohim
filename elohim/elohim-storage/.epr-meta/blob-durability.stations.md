---
epr-stations-version: 1
habit: blob-durability
version: 81
---

- **Steward-account** — A peer can distinguish the steward behind a delivery from the people modeled by a simulation

  Verify: Serve one verified output from two fixtures on one steward’s devices. Show one accountable operator, one shared limit and one allocation per delivery. Replay the receipt and change the fixture population. Neither action increases measured service, independent custody or reach. Show an unresolved binding separately.

- **Independent-restore** — An admitted reader restores the release after a steward and the forge go offline

  After: Steward-account, Independent-storage

  Verify: Start cold without GitHub or the original steward. Check the elected head, method, manifest and output bytes under current consent, then measure repair. Withhold independent coverage for shared or unknown failure domains, stale evidence, withdrawn offers and a simulated replacement. Repeat with independent consenting stewards.

- **Commons-mirror** — A third party can reconstruct the REA valueflow for a bounded service on the commons

  Verify: Restore from a disposable mirror with the origin offline. On separate devices the provider and receiver fold the same evidence in opposite orders. Require zero differing lines by agreement, commitment, process, steward, primitive, unit and interval. Withhold one receipt on one side and require a named discrepancy. Reconcile adjacent windows, duplicates, corrections and gaps. Reuse adds no execution. Divergent refs retain their authority.

- **Quilt-baseline** — A steward can identify which custody events and attestations a current peer can read

  Verify: Replay legacy and current records through storage and SDK readers. Show the surviving attestation path, any remaining lamad_event_type consumers and the six decisions in section 1 with their owners. Keep unresolved choices visible.

- **Quilt-events** — Old custody records remain readable after event vocabulary migration

  After: Quilt-baseline

  Verify: After the six decisions, exercise the consolidated attestation route and replay pre-migration bytes. Check generated clients, zero old field uses in current source and the Wave 0 unit and integration suites.

- **Quilt-floor** — A provider sees the effective custody floor and the promise that set it

  After: Quilt-events

  Verify: Exercise tier_commitment_lifecycle through creation, change, withdrawal and replay. Compare the projected floor to manifest policy and active commitments. Refuse an invalid policy reference.

- **Quilt-stock** — A peer stocks bytes under a pledge and reports the observed tier

  After: Quilt-floor

  Verify: On local disk, draw an unpledged copy, then pledge it. Observe quilt-stocked within one cadence plus one second, no duplicate on restart, no demotion below the floor and no lost bytes under pressure.

- **Quilt-shelf** — A reader retrieves shelved bytes within the declared budget

  After: Quilt-stock

  Verify: Move a stocked object to the archive, remove the local payload and time a verified recall. Refuse a corrupt archive and surface a missed budget. Preserve the last good copy on failed shelving.

- **Quilt-s3** — A build cache client can store and retrieve an object through the pantry

  After: Quilt-shelf, Object-draw

  Verify: Run PUT, HEAD, GET and DELETE against the same bucket and key. Verify exact bytes, access refusal and missing key behaviour. Deleting a cache key must preserve independently pledged content.

- **Quilt-builds** — Three developers can build through the pantry and fall back safely

  After: Quilt-s3

  Verify: Record three independent Cargo builds using sccache, pair hits and misses with native events and exercise rollback to the prior endpoint. Name the actual backend and report transfer and build cost.

- **Quilt-breach** — A steward can distinguish a missed pledge from stale or absent evidence

  After: Quilt-stock

  Verify: Run tier_breach_detection with fresh, stale and missing observations. Show the breach in the projection after its threshold, suppress duplicates and report local driver degradation separately.

- **Quilt-repair** — A replacement holder restores coverage without hiding the failed disk

  After: Quilt-breach, Salvage-activation

  Verify: Exercise both Wave 5 recovery paths. Verify replacement bytes, link restitution to breach, bound retries under cascading loss and keep physical repair open until checked.

- **Quilt-account** — Stewards can reconcile observed holdings with metered custody

  After: Quilt-repair

  Verify: Reconcile each period against verified intervals and holder observations. Replay receipts in reverse order, with overlaps and one omitted. Show the discrepancy and prevent duplicate credit or a reward for unrequested hoarding.

- **Quilt-views** — The operator and the household can see the same custody shortfall

  After: Quilt-account

  Verify: Render the operator view and family tile for one fault and its recovery within an accounting period. Compare both with the holdings report and show unknown coverage explicitly.

- **Quilt-chaos** — A household can recover pledged content while builds keep working

  After: Quilt-views, Package-recovery

  Verify: Run the four Wave 7 journeys and three extended churn cases on Shem. Retain per-case reports, versioned inputs and a recovery timeline. Refuse closure on a skipped case.

- **Release-coverage** — A reader can name every underprotected object in a release and its rollback

  After: Collection-health

  Verify: Walk the elected release and last known good version through method, manifests, dependencies and chunks. Remove one shared leaf and one failure domain separately. Report each affected root, unknown coverage and the exact missing CID. Count common bytes once per store.

- **Release-rollback** — A cold reader can roll back after losing a publisher and recover protection for both releases

  After: Release-coverage, Independent-restore, Quilt-repair, Runtime-handoff

  Verify: With the forge and first steward absent, restore the elected release and switch to the authorized fallback. Verify each input and output, repair under current grants and repeat the coverage check for both roots after removing one failure domain. Report peak physical bytes and refused deposits.

- **Object-floor** — A steward can tell which custody target governs each object

  Verify: Give two equally reachable objects different floors. Compare salvage, placement, eviction and both distribution views before and after a change. Name every unavailable consumer and prove refusal of eviction below the floor. Keep the default a steward decision.

- **Holder-independence** — A reader can distinguish independent custody from devices sharing one failure domain

  Verify: Compare two devices on one disk, one steward across sites and separate consenting operators. Expire an observation, revoke a pledge and duplicate a device label. Show observed holders, operators, failure domains and unknowns separately.

- **Collection-health** — A collection names the exact leaves below their custody targets

  After: Object-floor, Holder-independence

  Verify: Fold two overlapping sets with CoverageRollup. Lose a shared object, underprotect a different object and leave one unreadable. Both parents expose the shared deficit. Surplus on another leaf cannot compensate.

- **Salvage-activation** — A consenting replacement can distinguish a proposed pledge from active custody

  After: Activation-guard

  Verify: Interrupt after creation and retry. Show one valid activation, no duplicate pledge and no reactivation after withdrawal. Check byte possession separately. Replace one role on a two-role artifact without cancelling the other.

- **Stripe-fixture** — The source loss drill measures every stripe of a real artifact

  Verify: Derive dimensions from the current manifest and verify local-only observations per stripe and index. With a 68 MiB payload check the short final stripe. Reject a missing tail quorum even when total shard count looks sufficient.

- **Shard-eligibility** — An ingest peer can identify other consenting providers before placement

  Verify: On a household compare observed transport identities with current remote offers, availability and scope. Withdraw one offer and exclude it. Name the first absent projection without manufacturing rows or grants.

- **Shard-placement** — Two consecutive placements show independent providers receiving real shards

  After: Shard-eligibility, Scoped-placement

  Verify: Run observable-distribution and grandma-photos-survive-node-loss twice. Show receiver kick deltas, measured coverage, at least two stewarding collectives and positive diversity and region occupancy. Report process-only evidence separately.

- **Shard-cold-restore** — A cold peer restores exact bytes after the ingest peer disappears

  After: Stripe-quorum, Uploader-shards, Shard-eligibility, Shard-inventory, Survivor-layout

  Verify: On real acknowledged placement verify that each stripe has four distinct surviving indices across peers, fewer than four per peer and no complete local copy. Stop ingest, exclude Doorway and caches, reconstruct and compare the byte CID. Refuse one stripe with only three.

- **Shard-stream** — A receiver can resume an interrupted multi-stripe transfer within budget

  After: Stripe-fixture

  Verify: Exercise both permanent transports above a single frame. Interrupt and retry under fixed memory and in-flight limits. Verify each shard and the final CID, measure replayed bytes and refuse oversize frames without widening unrelated protocols.

- **Shard-inventory** — A peer can discover which stripe indices a holder can serve

  After: Shard-membership

  Verify: Join hints to a verified manifest and authenticated holder. Compare missing, duplicate and stale indices and measure inventory traffic against paging. An advertisement alone cannot increase verified coverage.

- **Shard-locations** — An obsolete location cannot inflate the reported coverage of a replacement

  Verify: Restamp a manifest with shared and unique shards. Run a bounded age-sensitive sweep twice. Preserve live, shared and recent locations, count decisions and verify that stocked coverage is unchanged.

- **Swarm-curve** — A reader can measure recovery as the number of useful sources changes

  After: Stripe-fixture, Shard-inventory

  Verify: Replay the same object with one, two and three sources. Compare bytes, time and source diversity, allow parity to satisfy each stripe, and verify exact recovery with a missing parity source. Separate direct peer and Doorway repair evidence.

- **Archive-yield** — An interactive draw stays responsive while archive replication runs

  After: Path-delivery, Repair-contention, Responsive-serving

  Verify: Measure idle and saturated interactive reads under each declared peer budget. Account queued, throttled and failed transfers separately and show archive progress after the foreground load ends.

- **Blind-restore** — A household restores private content without granting custodians permission to read it

  After: Reader-standing, Storage-consent

  Verify: With authorized storage and distinct reader standing, remove one of three custodians. Verify the owner recovers the original bytes and custodians serve only the authorized opaque payload. Withhold the verdict if independent households or reader identity are unavailable.

- **Custody-handoff** — A steward can end a pledge without silently losing the last protected copy

  Verify: Exercise planned expiry with and without a consenting successor. Confirm possession before crediting the replacement, expose shortfall when none agrees and respect immediate withdrawal. Check overlapping service intervals once.

- **Shard-membership** — A receiver can attribute a verified shard to its manifest, stripe and index

  Verify: Push a valid shard twice, then supply a mismatched index and an unknown manifest. Record one verifiable membership per valid location and no inferred coverage from an unbound hint. Preserve readable older transfers.

- **Local-recovery** — A peer can distinguish stored chunks, recoverable shards and a verified whole object

  After: Stripe-fixture

  Verify: Test a whole copy, only chunks, four indices per stripe, a tail with three, and corrupt local data. Verify reconstruction and report the actual units held without claiming a derived shard was deposited.

- **Reader-standing** — An authorized reader can recover a private replica after a legitimate key change

  Verify: Repeat the August reader rekey journey with issued identity evidence. Require the current reader to recover the same content and distinguish unavailable or superseded standing. Custody alone grants no read.

- **Storage-consent** — A provider can consent to storing opaque bytes without gaining read permission

  Verify: Compare a valid, absent and withdrawn storage promise. Exercise both transports and an unavailable standing source. Verify no new deposit without current consent, no public listing of private material and no reader authority from a storage grant.

- **Withdrawal-propagation** — A withdrawal reaches the serving peer and its public projections

  After: Storage-consent

  Verify: Exercise the August quarantine and retraction cases across both stores, discovery, peer advertisement and Doorway caches. Verify current standing after restart and keep an ordered withdrawal distinct from an ordinary cache miss.

- **Store-interop** — A peer reads existing payloads across supported store versions and opening modes

  Verify: Use existing EPR payload and storage fixtures. Reopen legacy and canonical roots with their supported readers, compare byte CIDs, chunk order and range results and reject incompatible markers without changing files. Exercise owner exclusion and concurrent shared readers. Document explicit transfer where roots differ.

- **Store-restart** — A writer can restart after a torn upload without publishing partial content

  After: Store-interop

  Verify: Stop before and after publishing the index. Reopen with a concurrent reader. Only complete verified old or new content may be served. Retry the same CID, reclaim orphan staging bytes and show that unrelated payloads survive.

- **Store-integrity** — A reader detects corrupt bytes even when the index reports a hit

  After: Store-interop

  Verify: Corrupt a whole object, a shared middle chunk, a final short chunk and a parity unit separately. Deny corrupt reads, drop false possession claims, repair from a verified peer and recheck every dependent CID. A failed repair must remain visible.

- **Store-retention** — A steward can reclaim cache space while protecting shared and pledged bytes

  After: Store-restart, Object-floor

  Verify: Share one chunk across two objects. Expire a cache key, withdraw one pledge and run collection concurrently with an active draw. Keep every live reference, pin and floor intact across restart. Reclaim the last eligible copy once and reconcile physical usage.

- **Store-pressure** — A saturated store bounds resource use and keeps previously committed objects readable

  After: Store-retention, Store-integrity

  Verify: Declare capacity, memory, concurrency and foreground latency budgets before running. Fill a bounded volume during ingestion and repair. Record peak bytes, queue depth and tail latency. Require explicit backpressure, no false acknowledgement and successful retry after space returns.

- **Whole-restore** — A cold reader retrieves a whole object after its publisher stops

  After: Store-integrity, Local-recovery

  Verify: On the owned household publish an unchunked object, stop the publisher, prove the reader starts empty and retrieve from a named survivor. Compare length and byte CID. Withhold the last eligible source and require a bounded unavailable result. Restore the process on every exit. Test immediate restart separately. Allow CID-specific syncing with delayed retry only within a predeclared discovery budget. Keep the steady cold read strict.

- **Chunk-restore** — A cold reader assembles a chunked object from surviving peers

  After: Store-integrity, Local-recovery

  Verify: Distribute ordered chunks including a repeat and short tail. Start with an empty reader and the publisher down. Require contributions from two peers, verify ranges and full CID. Remove one required chunk, reject partial success and resume after it returns without fetching completed chunks again. Have a slow whole-file holder exhaust the total deadline. Check cancellation and resume from the local layout within a new authorized attempt.

- **Quilt-migration** — A steward moves content between tiers without losing its protection

  After: Quilt-stock, Store-retention, Store-integrity

  Verify: Exercise promotion and demotion under a live pledge. Interrupt before verification and after publication, then reopen and retry. Require a verified destination before releasing the source, recheck consent and floor on each change and reconcile actual bytes once. Reject a co-located copy as added independence.

- **Private-recall** — An authorized household reader can recall archived private bytes after key rotation

  After: Quilt-migration, Quilt-shelf, Blind-restore, Withdrawal-propagation

  Verify: Recall from a cold archive without the ingest process. Check opaque custody, current grant and plaintext CID only at the reader. Revoke during recall, retry with stale standing and corrupt the archive separately. Require bounded refusal and no plaintext at the custodian. Record elapsed time against the pledged budget.

- **Household-storage** — A household can recover every supported storage path after losing a peer

  After: Parent-recheck, Whole-restore, Chunk-restore, Shard-cold-restore, Repair-contention, Blind-restore, Quilt-migration, Private-recall, Store-pressure, Quilt-repair, Collection-health, Archive-yield, Pool-recovery

  Verify: On one identified revision and topology run all six paths without publisher or warm reader. Attach inventories, refusal controls, actual serving peers, transfer and repair times, budgets and final verified coverage by object and stripe. Require all six passing and cleanup verified. Label the result single-host process loss only.

- **Independent-storage** — Separate consenting stewards restore protection after losing a physical failure domain

  After: Household-storage, Steward-account, Custody-handoff, Shard-placement

  Verify: Repeat all six household cases across distinct consenting accountable stewards and physical domains. Isolate one whole domain including its caches. Recompute quorum per stripe and effective floor per object, restore onto an eligible replacement and verify fresh receipts. Shared, unknown, stale or withdrawn custody cannot count. Report time below target and any remaining deficit.

- **Runtime-handoff** — A runtime operator receives a verified storage recovery report and a pinned release inventory

  After: Household-storage, Release-coverage

  Verify: Bind the household run to the intended release head, launcher, EPR binary and previous compatible pair. Verify method, reach, byte CIDs, target platform and rollback availability from the admitted survivors without installing. Block the trial for any missing member, failed storage path or changed head.

- **Activation-guard** — An interrupted custody proposal cannot overwrite a withdrawal

  Verify: Exercise content_store update_rea_commitment_state with the same author and stale proposal. Check authority, observed head, unfinished status and created state at activation. Replay succeeds idempotently on the same active pledge. Race withdrawal against retry, reconcile competing heads without resurrecting custody and reject a different author.

- **Package-recovery** — A clean CI worker restores a pinned package and its build artifacts from peers

  After: Object-draw

  Verify: Use a clean worker with empty caches. Recover a package closure, manifest, provenance, artifacts and OCI layers by verified identity. Disable Jenkins artifact reads, GitHub releases, Nexus and Harbor in separate owned runs. Record missing dependencies, refuse wrong scope and stale heads, compare cold and warm throughput and show fallback separately.

- **Pantry-acceptance** — Stewards can review app continuity, package delivery and independent recovery together

  After: Independent-storage, Release-rollback, Package-recovery, Quilt-chaos

  Verify: Require the named cross-habit handoffs in the delivery master, including app continuity, runtime trials and pantry canary. Reproduce recovery and measured service under withdrawal and load. Report each unsupported client operation, untested domain and external dependency. No registry retirement or public DNS change follows automatically.

- **Object-draw** — A native peer resolves and retrieves a scoped object without an external gateway

  After: Household-storage

  Verify: Publish and replace a named head over immutable byte CIDs. Read metadata, ranges and full bytes by authorized scope from a cold peer. Refuse a stale conditional write, distinguish absence from denial, expire a disposable binding and retain the pledged bytes. Replay with no HTTP gateway or registry.

- **Stripe-quorum** — A reader fetches enough verified indices for each stripe within a shared limit

  After: Stripe-fixture

  Verify: Place five indices on one stripe and three on the short tail of a 4+3 object. With a single network slot, fail the first missing unit and recover from tail parity. Exhaust the tail spares and refuse the read. A chunk already held under another payload needs no network slot.

- **Scoped-placement** — A peer limits raw shard placement to the current payload and its allowed reach

  Verify: Exercise single create, bulk create and backfill. Refuse private, missing, rotated or unknown targets before any send or location credit. Require a matching active provider scope and preserve reach in the generated manifest. Demonstrate encrypted private recovery separately.

- **Uploader-shards** — The uploader can serve the shard indices it assigned itself

  After: Scoped-placement, Stripe-fixture

  Verify: On the 68 MiB household fixture, record the two sets of remote acknowledgements and verify the remaining assigned indices locally by CID for each stripe. Remove the local source before a fresh placement and refuse unverified credit. Preserve full-copy and chunk evidence separately.

- **Survivor-layout** — Survivors keep the recovery layout when the publisher disappears

  After: Shard-membership

  Verify: Pair each verified composite placement with the layout needed for a cold read. Test both transports, a rejected index, replay, conflict and a disconnected publisher. A layout proves neither whole possession nor independent custody.

- **Repair-contention** — A reader can finish a cold draw while background repair pursues the same bytes

  After: Shard-cold-restore, Path-delivery, Pool-contribution, Path-contention

  Verify: Compare an idle 68 MiB read with overlapping foreground requests and background head adoption on the same cold CID after publisher loss. Keep the publisher down through the last retry. Verify survivor inventories and receipts per stripe. Record first response, retry count, repeated shard transfers, peak in-flight bytes and time to verified completion against declared limits. Require bounded work and either verified bytes or a CID-specific syncing response with a retry delay followed by verified completion within budget. Only the controlled 68 MiB household contention profile allows one retry per client within a shared 60 seconds. For other profiles use the declared budget and leave performance open if it is missing. A warm reader, a generic 503 or background completion alone cannot pass. Queue several repairs together. Record database pool occupancy, queue time charged to the pull deadline and whether a reader can still acquire a connection. Check that cancellation releases the connections and slots.

- **Parent-recheck** — After repairing a chunk the peer rechecks every affected file and offers verified files again

  After: Store-integrity

  Verify: Corrupt two chunks across shared layouts. Repair one, check every sibling and keep any incomplete parent withdrawn. Repair the second and verify the remaining parent by its own CID. Delete a parent during withdrawal and verify it stays absent. Repair missing chunks in order. Check that incomplete repairs skip the growing prefix and that the final repair reads each unit once to verify the parent.

- **Path-delivery** — A reader sizes each transfer using recent verified deliveries on that path

  After: Band-allocation

  Verify: Compare a fast NAS, a constrained uplink, an intermittent peer, a slow archive and an unknown path. Separate transport, sample age, size and confidence from the pledge. Exercise saturation, expiry, exploration, the configured floor and cap. Check that bad bytes never improve the estimate and a slow contribution never loses custody credit for its speed.

- **Device-capacity** — A steward sees how much this device can still carry safely

  Verify: Compare device, volume and runtime limits with live available bytes. Protect runtime headroom. A stale observation cannot increase supply. Measure upload, memory, compute and slots independently.

- **Band-allocation** — A steward reserves device capacity for distinct services

  After: Device-capacity

  Verify: Exercise own, dwelling, collective and commons reservations. Check the baseline commons service, explicit extra allocations, withdrawal, protected floors and a conflicting claim on the same device.

- **Pool-contribution** — A collective can draw only on contributions its members authorized

  After: Band-allocation

  Verify: Match a current collective, device and resource to an active commitment. Refuse stale, generic, revoked and duplicated contributions. Count physical capacity once across aliases and pools.

- **Pool-stock** — A collective sees missing protection and available reserve separately

  After: Pool-contribution

  Verify: Replay duplicate and reordered observations in two scopes. Verify coverage against required copies or reconstructible stripes and reserve against usable bytes. Trace a deficit back to its evidence. Missing evidence stays unknown.

- **Pool-pressure** — A collective recognizes persistent pressure and imminent loss

  After: Pool-stock

  Verify: Compare stock and replenishment with declared bounds. Check transient and sustained depletion. During cooldown require a new or worsening loss to interrupt it once. Repeat the shortage and replay stale evidence, then recover and lose a copy again. Show a demand only within authorized scope.

- **Pool-balance** — A collective can ask another to restore a deficit within existing authority

  After: Pool-pressure

  Verify: Race two requests against one allocation. Respect both floors, device limits and receiver scope. Reject a cycle, a replay and an expired grant. Leave unmet demand as an intent.

- **Pool-recovery** — Two collectives verify the effect of a repair after a peer disappears

  After: Pool-balance

  Verify: Use two fixture collectives and an active scoped commitment. Lose a peer, transfer fresh verified bytes, remeasure both pools, replay and partition. The recipient recovers coverage and the supplier retains its reserve. One host proves no site diversity.

- **Responsive-serving** — A peer can answer control requests while a slow upload waits

  After: Device-capacity

  Verify: Pace a whole object and a shard on the same device. Keep custody checks on both transports. Bound waiting replies and bytes before reading, signal busy at capacity, answer presence probes and release permits on cancellation. Pause extra service on invalid policy while retaining local reads.

- **Path-contention** — A slow holder can serve distinct shards without duplicate requests consuming every slot

  After: Responsive-serving, Path-delivery

  Verify: Run @rs-adoption with James limited to 4 MiB/s and two 4 MiB replies. Compare libp2p alone with both transports active. Track admissions per holder and shard across transports. Verify two distinct overlapping transfers, no duplicate charge for the same shard, bounded retries on busy without treating the unit as absent, and fallback after a path fails. Keep the same limits on both runs.
