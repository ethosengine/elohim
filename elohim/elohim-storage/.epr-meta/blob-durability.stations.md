---
epr-stations-version: 1
habit: blob-durability
version: 17
---

- **Steward-account** — A peer can distinguish the steward behind a delivery from the people modeled by a simulation

  Verify: Serve one verified output from two fixtures on one steward’s devices. Show one accountable operator, one shared limit and one allocation per delivery. Replay the receipt and change the fixture population. Neither action increases measured service, independent custody or reach. Show an unresolved binding separately.

- **Independent-restore** — An admitted reader restores the release after a steward and the forge go offline

  After: Steward-account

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

  After: Quilt-shelf

  Verify: Run PUT, HEAD, GET and DELETE against the same bucket and key. Verify exact bytes, access refusal and missing key behaviour. Deleting a cache key must preserve independently pledged content.

- **Quilt-builds** — Three developers can build through the pantry and fall back safely

  After: Quilt-s3

  Verify: Record three independent Cargo builds using sccache, pair hits and misses with native events and exercise rollback to the prior endpoint. Name the actual backend and report transfer and build cost.

- **Quilt-breach** — A steward can distinguish a missed pledge from stale or absent evidence

  After: Quilt-stock

  Verify: Run tier_breach_detection with fresh, stale and missing observations. Show the breach in the projection after its threshold, suppress duplicates and report local driver degradation separately.

- **Quilt-repair** — A replacement holder restores coverage without hiding the failed disk

  After: Quilt-breach

  Verify: Exercise both Wave 5 recovery paths. Verify replacement bytes, link restitution to breach, bound retries under cascading loss and keep physical repair open until checked.

- **Quilt-account** — Stewards can reconcile observed holdings with metered custody

  After: Quilt-repair

  Verify: Reconcile each period against verified intervals and holder observations. Replay receipts in reverse order, with overlaps and one omitted. Show the discrepancy and prevent duplicate credit or a reward for unrequested hoarding.

- **Quilt-views** — The operator and the household can see the same custody shortfall

  After: Quilt-account

  Verify: Render the operator view and family tile for one fault and its recovery within an accounting period. Compare both with the holdings report and show unknown coverage explicitly.

- **Quilt-chaos** — A household can recover pledged content while builds keep working

  After: Quilt-views, Quilt-builds

  Verify: Run the four Wave 7 journeys and three extended churn cases on Shem. Retain per-case reports, versioned inputs and a recovery timeline. Refuse closure on a skipped case.

- **Release-coverage** — A reader can name every underprotected object in a release and its rollback

  Verify: Walk the elected release and last known good version through method, manifests, dependencies and chunks. Remove one shared leaf and one failure domain separately. Report each affected root, unknown coverage and the exact missing CID. Count common bytes once per store.

- **Release-rollback** — A cold reader can roll back after losing a publisher and recover protection for both releases

  After: Release-coverage, Independent-restore, Quilt-repair

  Verify: With the forge and first steward absent, restore the elected release and switch to the authorized fallback. Verify each input and output, repair under current grants and repeat the coverage check for both roots after removing one failure domain. Report peak physical bytes and refused deposits.
