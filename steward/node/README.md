# Try the Elohim node on a development machine

A household could leave a node running while its phones and laptops go
offline. This daemon implements parts of that design, including a blob
store, peer discovery, a sync engine and a web dashboard. **Keep another
copy of your data.** A running dashboard gives no assurance that another
node can restore your files.

## Build and check the command line

Use the repository development environment. Start at the repository root
with the native Rust toolchain and the Cargo pool tools available.

```bash
cd steward/node
cargo-pool key
```

Use the printed `slot_dev` for tests and `slot_release` for the release
binary. The following commands read those same paths. The local recipes
clear the WebAssembly flags for native Rust.

```bash
dev_slot=$(cargo-pool key | sed -n 's/^slot_dev=//p')
release_slot=$(cargo-pool key | sed -n 's/^slot_release=//p')
CARGO_TARGET_DIR="${dev_slot:?missing development slot}" just test
CARGO_TARGET_DIR="${release_slot:?missing release slot}" just build
node_bin="$release_slot/release/elohim-node"
"$node_bin" --help
```

Stop on a failed test or build. Check the help output for `--config`
and `status`. If you only need the command list, you can stop here.

## Run one test node

Use an isolated development machine where it is safe to open listeners.
The dashboard and blob server bind to all interfaces. Check that TCP
ports 8080 and 8090 are free. A local storage service might already own
8090. For a conflict, change the corresponding `http_port` below.

Save this example as `trial.toml` in `steward/node`. Pick a fresh writable
data directory. Keep your usual configuration and existing data separate.

```toml
[node]
id = "trial-node"
data_dir = "./trial-data"
cluster_name = "trial"

[sync]
max_document_size = 10485760
sync_interval_ms = 1000

[cluster]
mdns_enabled = true

[p2p]
listen_addrs = ["/ip4/127.0.0.1/tcp/4001", "/ip4/127.0.0.1/udp/4001/quic-v1"]
bootstrap_nodes = []

[storage]
http_port = 8090
max_capacity = "500GB"
shard_redundancy = 3

[api]
http_port = 8080

[pod]
enabled = false
```

The node reads the file before applying command-line overrides.
`node.id` is required in a supplied file, even though the older
`elohim-node.toml` example comments it out. A missing file silently
selects defaults. Check the path and the environment variables
`ELOHIM_NODE_ID`, `ELOHIM_DATA_DIR` and `ELOHIM_CLUSTER_NAME` before you
launch. This example disables the background operations manager (pod).
Peer discovery can still use multicast DNS.

```bash
test -f trial.toml && "$node_bin" --config trial.toml status
```

Check the startup lines for `trial-node` and the data directory you chose.
The `status` command creates a fresh pod and exits. Other commands such
as `actions`, `observations`, `rules` and `tick` also run in a separate
process. They cannot show the history of an already running daemon.

To start the daemon, omit the subcommand.

```bash
test -f trial.toml && "$node_bin" --config trial.toml
```

Look for `Blob store initialized`, `P2P sync layer started` and
`Dashboard listening`. Open `http://localhost:8080/metrics` to check the
dashboard server. Use your chosen port if you changed it. Stop the
foreground process with Ctrl+C.

| What you see | What to check |
| --- | --- |
| Dashboard responds but no peers appear | Look for `running without P2P`. The daemon can continue after swarm setup fails. The example uses loopback peer addresses and no bootstrap peers. |
| Agent routes are missing | `GET /elohim/health` and `POST /elohim/invoke` appear only if the agent service initializes. |
| Storage responds to blob requests but other calls fail | This process serves a minimal blob endpoint. See `elohim/elohim-storage` for the full storage service. |

## What the sync design aims to do

A phone reports the last position it saw, for example 42. The node sends
changes 43 through 50 and the phone contributes its local change 51.
The stream positions and merge logic live under `src/sync/`. Before
depending on this exchange, check that both peers can read the result.
In `src/main.rs`, the coordinator receives swarm events, but its outgoing
command receiver (`_swarm_cmd_rx`) has no consumer.

The design calls for redundant copies within a family and selective
replication between families. Discovery alone cannot establish either
property. To check recovery, take one test node offline and retrieve the
same content from the other. To check privacy, test a request from a peer
that lacks permission.

The prototype in `src/storage/reach.rs` considers where to put copies.
Its six levels are private, invited, local, neighborhood, municipal and
commons. The production code does not call that policy. A placement
choice cannot establish who may read a file or whether it is encrypted.
See the [reach vocabulary design](../../genesis/docs/superpowers/specs/2026-07-22-reach-ontology-vocabulary-split-spec.md).

Holochain records identities and attestations. Storage handles content
bytes and shards. The [sync design history](../../genesis/docs/content/elohim-protocol/history/2026-06-11-p2p-dataplane-sync-engine-design-arc.md)
explains the division. Check [the storage guide](../../elohim/elohim-storage/CLAUDE.md)
for the current data paths.

## How the components fit together in the design

```
┌─────────────────────────────────────────────────────────────────────────────┐
│                          ELOHIM INFRASTRUCTURE                               │
│                                                                              │
│   ┌─────────────────────┐     ┌─────────────────────┐                       │
│   │     elohim-node     │     │      doorway        │                       │
│   │                     │     │                     │                       │
│   │  • Always-on daemon │     │  • Web2 gateway     │                       │
│   │  • Device sync      │◄───►│  • Bootstrap node   │                       │
│   │  • Cluster sync     │     │  • Browser bridge   │                       │
│   │  • P2P backbone     │     │                     │                       │
│   └──────────┬──────────┘     └─────────────────────┘                       │
│              │                                                               │
│              │ uses                                                          │
│              ▼                                                               │
│   ┌─────────────────────┐     ┌─────────────────────┐                       │
│   │   elohim-storage    │     │   Holochain DNA     │                       │
│   │                     │     │                     │                       │
│   │  • Blob storage     │     │  • Identity         │                       │
│   │  • RS sharding      │     │  • Attestations     │                       │
│   │  • Content-address  │     │  • Trust graph      │                       │
│   └─────────────────────┘     └─────────────────────┘                       │
│                                                                              │
│   elohim-node orchestrates. elohim-storage stores. Holochain validates.     │
│                                                                              │
└─────────────────────────────────────────────────────────────────────────────┘
```

## Core Components

```
steward/node/
├── src/
│   ├── main.rs              # Daemon entry point (clap CLI + tokio runtime)
│   ├── config.rs            # Node configuration (TOML + env + CLI overrides)
│   ├── elohim_service.rs    # elohim-agent wiring (axum POST /elohim/invoke, GET /elohim/health)
│   │
│   ├── sync/                # Automerge sync engine
│   │   ├── mod.rs           # SyncEngine core
│   │   ├── coordinator.rs   # SyncCoordinator (swarm event loop bridge)
│   │   ├── stream.rs        # Stream positions (Matrix-inspired)
│   │   ├── merge.rs         # CRDT conflict resolution
│   │   └── protocol.rs      # Sync wire protocol
│   │
│   ├── p2p/                 # libp2p networking (0.57.1)
│   │   ├── mod.rs           # Module exports (swarm builder lives in transport.rs)
│   │   ├── transport.rs     # QUIC/TCP transport + ElohimBehaviour + swarm builder
│   │   ├── protocols.rs     # /elohim/doc-sync, /elohim/shard, /elohim/cluster protocols
│   │   └── nat.rs           # NAT traversal
│   │
│   ├── pod/                 # Autonomous operations manager
│   │   ├── mod.rs           # Pod core (decision loop)
│   │   ├── cli.rs           # Pod subcommands (status, tick, actions)
│   │   ├── analyzer.rs      # Metrics analysis
│   │   ├── admission.rs     # Compute admission control types
│   │   ├── capacity.rs      # Capacity announcements (gossipsub compute discovery)
│   │   ├── compute_rea.rs   # REA compute accounting (economic event per invocation)
│   │   ├── consensus.rs     # Multi-node pod consensus
│   │   ├── decider.rs       # Rule-based decision engine
│   │   ├── executor.rs      # Action execution
│   │   ├── monitor.rs       # Health monitoring
│   │   ├── models.rs        # Pod data models
│   │   └── actions/         # Executable actions
│   │       ├── cache.rs     # Cache management
│   │       ├── config.rs    # Config adjustments
│   │       ├── debug.rs     # Debug actions
│   │       ├── recovery.rs  # Recovery procedures
│   │       └── storage.rs   # Storage operations
│   │
│   ├── network/             # Network operator layer
│   │   ├── mod.rs
│   │   ├── operator.rs      # Network operator lifecycle
│   │   ├── registration.rs  # Node registration
│   │   └── sync_state.rs    # Network sync state
│   │
│   ├── dashboard/           # Web dashboard (axum)
│   │   ├── mod.rs
│   │   ├── routes.rs        # HTTP routes
│   │   ├── setup.rs         # Dashboard state setup
│   │   ├── discovery.rs     # Peer discovery UI
│   │   └── metrics.rs       # Metrics endpoints
│   │
│   ├── update/              # Over-the-air updates
│   │   ├── mod.rs
│   │   ├── manifest.rs      # Update manifest parsing
│   │   ├── download.rs      # Binary download
│   │   └── apply.rs         # Update application
│   │
│   ├── cluster/             # Family cluster orchestration (TODO stubs — mDNS/Kademlia live in p2p/transport.rs)
│   │   ├── mod.rs
│   │   ├── discovery.rs     # Discovery stub
│   │   ├── membership.rs    # Cluster join/leave
│   │   └── leader.rs        # Leader election
│   │
│   ├── storage/             # Content-addressed storage
│   │   ├── mod.rs
│   │   ├── blobs.rs         # Blob store
│   │   └── reach.rs         # Placement policy prototype
│   │
│   └── api/                 # Control APIs (TODO stubs — live HTTP surface is dashboard/ + elohim_service.rs)
│       ├── mod.rs
│       ├── http.rs          # REST API for management
│       └── grpc.rs          # gRPC for device clients
│
├── tests/
│   ├── config_test.rs       # Configuration loading tests
│   ├── sync_engine_test.rs  # Sync engine integration tests
│   └── transport_test.rs    # P2P transport tests
│
├── Cargo.toml
└── README.md
```

## Explore simulation and packaging

The [simulation guide](simulation/README.md) describes a two-family test.
In `simulation/`, `./simulate.sh start --latency` adds simulated WAN
latency. Use `status` to inspect the topology, `partition` to separate
the families, `heal` to reconnect them and `stop` to end the test.
Run those actions only on a disposable test network. Check the content
on each side before and after a partition.

Check the build context first. Several Cargo dependencies live outside
`steward/node`. The Dockerfile copies only this crate's manifest and source,
and `nix/package.nix` also limits its source to this directory. A standalone
build lacks those sibling crates. Review the paths in `Cargo.toml` before
trying either packaging route.

The flake defines a development shell (`nix develop`), an `elohim-node`
package and a `dockerImage` target. The NixOS service options live in
[the module](nix/module.nix). Verify the resulting configuration,
especially the node ID, data directory and exposed ports, before trying
it on hardware. The [crate guide](CLAUDE.md) tracks unfinished work.
