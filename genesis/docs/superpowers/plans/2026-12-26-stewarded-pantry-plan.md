---
title: A steward can lend storage to a build and ask for help when a disk fails
id: stewarded-pantry-plan
status: active
class: architecture
date: 2026-12-26
steward: human:matthew
serves: [consuming-apps-serve-never-control]
domain: D5
sprint: verify-track
cites:
  - "quilt-evidence-temperature-composition-design | Separates working copies from pledged custody and reader reach. | sha256:da9837e3a28a8f72 | path: genesis/docs/superpowers/specs/2026-07-24-quilt-evidence-temperature-composition-design.md"
  - "artifact-custody-and-reciprocal-compute-plan | Defines who can take credit and how a third party can audit a delivery. | sha256:c22f9341b1c36245 | path: genesis/docs/superpowers/plans/2026-12-26-artifact-custody-and-reciprocal-compute-plan.md"
  - bridges/.epr-meta/consuming-apps-serve-never-control.habit.md
tags: [artifact-store, stewardship, pantry, compute, reciprocity]
---

# A steward can lend storage to a build and ask for help when a disk fails

A developer needs an archived build graph after the producer goes offline.
Matthew offers disk space to keep it available. When the disk fails, Jessica
can take custody from the developer's verified working copy. The developer can
work again. Matthew still needs a disk.

## Evidence ladder

- [ ] **Pantry-rehearsal** — An archived Jenkins graph survives source loss and a pantry failure with metered service and no Jenkins settlement (serves consuming-apps-serve-never-control)
The [December 26 review](../../../../bridges/.epr-meta/consuming-apps-serve-never-control.habit.md)
records five passing scenarios and 22 steps on a 1,179-byte graph. Both ledgers
showed no claim on December 28. Reproduce the original case before asking for
review. Preserve that receipt separately from the live service.

- [ ] **Pantry-receipt** — A delivery can be credited only to an authorized provider operation (serves consuming-apps-serve-never-control)

Start with a second read that omits the earlier provider operation in
`bridges/jenkins/tests/stewarded.rs`. Check replay, expiry and withdrawal against
`elohim/epr-rea/src/fold.rs` and the peer receipt path in
`elohim/eprfs/eprfs-peer/src/blob_mount.rs`. Run `just gate elohim-epr`, `just gate eprfs`
and `just gate jenkins-bridge`. The authorized service produces the receipt.
Jenkins supplies provenance. The receiver must recover the original on retry.
A missing provider history leaves credit unresolved.

- [ ] **Pantry-live** — Independent provider grants bind each verified transfer and repair to the steward on an owned household (serves consuming-apps-serve-never-control)

On the owned household, use the custody cases below with the scoped store from
`sprint-lands-each-closure-once/E` and the reach check from `dataplane-convergence/K12`.
Record the refusal after withdrawal and the replacement provider's distinct receipt.
Compare the accountable operators using `blob-durability/Steward-account` before
claiming independence. Pass the checked receipts to `blob-durability/Commons-mirror`.
The [delivery master](2026-05-11-tiered-quilt-delivery-master.md) names the
release inventory and rollback checks that inform capacity.
- [ ] **Pantry-canary** — A bounded hp-micro10 pantry yields to the registry under pressure (serves consuming-apps-serve-never-control)

## Reproduce the isolated rung

From the checkout run `just gate jenkins-bridge`. From `genesis/a2o` run
`pnpm exec cucumber-js -p custody-rehearsal`. The profile runs only its
own steps. To inspect the JSON reading from the same test, from
`bridges/jenkins` run

```sh
export CARGO_TARGET_DIR="$(cargo-pool key | sed -n 's/^slot_dev=//p')"
test -n "$CARGO_TARGET_DIR" && RUSTFLAGS="" CARGO_BUILD_JOBS=2 cargo test --locked --test stewarded offline_draw_and_repair -- --exact --nocapture
```

The payload is the archived graph for orchestrator 1903. Its edge entry
points at successful edge run 1483. Other branches of that graph include
failures. The stage observations come from that run's archived wfapi report.
The sum of stage milliseconds can include parallel work. CPU time, memory-time
and energy remain unknown. The Jenkins offer provides provenance only.
A native requester records the difference between the provider's two whole
Unix timestamps on new `compute-fulfilled` observations. A short job may
record zero or one second depending on whether it crossed a second boundary.
A replay with another completion time or a conflicting known duration is
refused. Rows without a duration keep it unknown. Run `just gate elohim-storage`
to exercise that separate path.

Four temporary directories use the common payload store. The graph is small
enough for an in-memory transfer. Payload and chunk paths can independently
supply verified bytes, so the fault affects both on the first provider.
The test clock advances in seconds. A verified deposit opens an interval and
a second possession check closes it. Both checks require active grants. The
fixture knows nothing about possession between the checks. A check exactly
at expiry is too late. Schedule the final check before expiry and leave the
remaining time uncredited. For one grant and
resource, adjacent intervals count separately and overlap refuses the total.
The single delivery grant identifies one draw here. Replaying its receipt
counts once. Contradictory evidence for one operation names the operation
and failure. The fixture tracks a pending disk repair by the affected grant
and checks its identity again after recovery.
All grants and people in the rehearsal are fixtures. No human signs, no new
DHT head is published and no money or standing changes hands.

## What must travel to the next rung

The fold assumes its caller has verified the receipts. Before any live caller,
require a receipt type that only native verification can construct. A caller
could otherwise relabel a Jenkins quantity and omit its external provenance.
Bind each distinct draw to its own request CID and retrieve the original
receipt on retry. Before live use, enforce one promise per operation for
each verified provider across its grant history. The fold rejects conflicting
uses it sees together, even across promises. It cannot see a receipt withheld
from its input. A different provider cannot cancel honest service by copying
an operation ID. Keep the active commitment version and its CID alongside
withdrawal evidence in the grant history. State changes alter the CID. Resolve
the version and standing at service time so later withdrawal stops new work
without erasing previously earned service. Establish the maximum gap between
possession checks before making any claim of continuous availability.

The [runner story](../../../a2o/features/compute/ci-runner-stewarded.feature)
separates sponsorship from provider capacity. Apply both checks to each
operation on the owned mesh. Bind a service key to the hosting grant and a
specific storage offer to the service, permitted reader, artifact, reach and
expiry. Check withdrawal before serving. Preserve producer attribution.
Use the [sibling fetch cases](../../../a2o/features/devflow/sibling-fetches-the-build.feature)
for transfer budgets and the [custody cases](../../../a2o/features/storage/artifact-custody.feature)
for consent and repair. Prove authorization with actual signed receipts before
counting a live service. A temporary draw alone contributes no pledged copy.

Keep the pantry's temperature separate from reader reach and required
redundancy. Start with stocked disk. Shelving needs a demonstrated retrieval
budget. Warm service needs an explicit pledge. When comparing providers,
count independent stewards and physical failure domains separately. Two
directories on one disk demonstrate neither. Audit verified byte-time,
requests and outcomes by provider. Give the steward a repair intent for
review, with the affected commitment and the measured shortfall. Keep
allocation and concentration decisions with the community.

## Before a canary

Measure seven days of CPU, available memory, I/O stalls, physical placement,
replication cost and Nexus and Harbor latency. Demonstrate enforced I/O and
space isolation before adding load. Start with one transfer and at most
20 GiB of the offered space. Withdraw on OOM, eviction, registry errors or
a p95 latency regression over 5 percent for either Harbor layer pulls or
Nexus package downloads. Compare each 30-minute window against the same
time of day over the previous seven days, matching object size and concurrency.
Hold expansion when either sample is too small to compare. Rehearse withdrawal and
fallback before expanding. Keep current registries and build paths available.
A working local rehearsal gives no authority to deploy.

## How much storage is enough?

Use 20 GiB as the first physical quota. Both CI peers reported no workload
that needs a larger start. [Shem's storage build](../sprints/2026-11-07-artifact-store/evidence/f2r-produce-shem.md)
produced 468,343,856 bytes. Forty-five outputs that size would fit only if
each occupied its payload size alone. Measure the actual allocated bytes.

Over a full build, release and rollback cycle, identify the consumers and
retention deadlines for each required CID. Include the last known good build
and the dependencies needed to restore it with the producer offline. Count
shared bytes once per physical store. Measure the peak simultaneous footprint
of those retained objects, their chunks and indexes, temporary transfers,
quarantine and the space needed to repair one failed copy. Record refused
deposits too, since a full store hides unmet demand. Verify that the remaining
providers can serve a restore after removing any one failure domain.

If the required working set or a restore exceeds 20 GiB, size the next quota
to the measured peak including the refused work, up to 100 GiB. Keep one
transfer at a time and the same host and registry protections. Require the
baseline comparison, withdrawal drill and a verified restore before expanding.
Reserve host and registry space outside the quota. If those reserves would be
consumed, another steward is needed. A second provider is also needed when
the gap is independent custody. More space on hp-micro10 cannot fill that gap.
