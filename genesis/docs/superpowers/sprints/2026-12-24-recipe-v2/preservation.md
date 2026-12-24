---
id: recipe-v2-recovery-notes-2026-12-24
status: review
---

# Where the original examples went

The review branch preserves the complete preceding guides at `acec06d52b`. The continuation inventory separately fingerprints the working copies that readers saw. Use the historical examples to understand design intent. Check current commands against the implementation before use.

## When a phone dies

The [node guide](../../../../../steward/node/README.md) keeps the worked exchange from position 42 to 51. The earlier diagrams made two different promises. Within a family, two blades discover each other over mDNS and aim to hold full copies so either blade can fail. Between families, one advertises an item and the other accepts only if its relationship and the item’s reach allow it. A recovery test must retrieve the item after a failure. A privacy test must try an unauthorized request.

The former five-row table proposed device keys for private copies, relationship keys for invited recipients, a cluster key for local copies, optional encryption for neighborhood copies and none for commons. It predates the municipal variant. These were design assumptions. The dormant placement code in [reach.rs](../../../../../steward/node/src/storage/reach.rs) establishes no encryption guarantee. The older estimates of 3,000 entries and 200–2,000 ms of gossip delay lack a reproducible benchmark. The separation between identity and bulk data stands without those numbers.

## When an operator investigates a block

In [the database guide](../../../../../elohim/holochain/tools/hc-dbtool/README.md), inspect the holding conductor first. The exact cell selector is the full DNA hash, a colon and the full agent hash, in that order. The [parser](../../../../../elohim/holochain/tools/hc-dbtool/src/main.rs) is the reference. A preview needs the conductor kept stopped too. The old process-wide stop and credential examples risk interrupting unrelated peers and exposing an argument. The operator’s service manager and credential procedure take their place. The rejoin check needs the same peer’s round count at two times.

## When a read fails after a schema change

The old quiz example sketched a provider with an entry type, validator and transformer. [ContentProvider](../../../../../elohim/holochain/dna/elohim/zomes/content_store/src/providers.rs) is a concrete model. Follow its registration and read path in the [Lamad guide](../../../../../elohim/holochain/dna/elohim/README.md). Test both a missing old role and a bad transformation. A one-conductor test cannot establish that a browser can create and retrieve the same ID through the deployed client. That remains a separate integration exercise.

## When a page loads in the wrong environment

The [Angular app](../../../../../app/elohim-app/README.md) can run locally while using shared data. Inspect the [staging](../../../../orchestrator/manifests/elohim-app/staging/configmap.yaml) and [production](../../../../orchestrator/manifests/elohim-app/prod/configmap.yaml) ConfigMaps, `elohim-config-staging` and `elohim-config-prod`. A staging build selects its compiled environment. A production build can read runtime JSON. A local port identifies neither a write destination nor the end-to-end test target.

## When a grant reaches only some peers

The [seeder guide](../../../../seeder/README.md) supersedes the held trial. Follow [the caller](../../../../seeder/src/corpus-trust.ts) to [the storage handler](../../../../../elohim/elohim-storage/src/api/seed_network_stakes.rs). A declaration can exist locally even if nobody receives it. One refusal leaves the others free to store it. Persistence and registry refresh have separate outcomes. Confirm activation before relying on a grant. No household was seeded for this review.

## When a storage promise has a quantity

For Carol’s proposed summary, the old sketches filtered accepted and in-progress commitments by provider and classification, including `encrypted-custody` and `storage-stewardship`. Keep that filter. Group custody by the party served. A sensitivity label cannot supply that party. “Quantity” in the [resilience guide](../../../content/elohim-protocol/resilience/README.md) is conceptual. Inspect `resourceQuantity` and `effortQuantity` separately and check their units. Neither a promise nor a share count establishes how many bytes a machine holds. For Gertrude, the two directions can be exercised independently even in the example where they share one agreement.

## When a partition leaves a path open

The [simulation guide](../../../../../steward/node/simulation/README.md) replaces the old topology picture with the four node addresses and the four storage addresses. The [helper](../../../../../steward/node/simulation/simulate.sh) targets the two primary nodes. The [Compose file](../../../../../steward/node/simulation/docker-compose.yml) also puts their storage services on the WAN. A successful disconnect therefore cannot establish the isolation needed to test a merge. The dashboard has no document-writing route. The four test goals remain, with a first inspection that starts no services.

## When a council reverses a ruling

The [regional term table](../../../content/elohim-protocol/governance-layers-architecture.md) gives community councils three months and regional councils four. Sarah sits on a regional council. The earlier Justice text gave her the community term. The explicit author ruling resolves the old ban on overrides. The same council that can reverse one decision cannot take ongoing command. It remains bound by the constitutional limits. The illustrative appeal rates show the denominator and make no claim about deployed performance.

The two manifestos retain the household’s right to refuse observation and the unresolved exception during an attack. Doubt alone warrants abstention. Limiting a contribution’s reach requires grounds the agent can show. The vision’s comparisons of health spending and investment returns are flagged for verification. They cannot support a real budget without dates, scope and evidence.
