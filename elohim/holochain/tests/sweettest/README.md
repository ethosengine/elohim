# Elohim Sweettest

Rust-native integration tests for all 5 Elohim DNAs (`imagodei`, `mishpat`,
`lamad`, `node_registry`, `infrastructure`), using Holochain's
[sweettest](https://docs.rs/holochain/latest/holochain/sweettest/index.html)
framework.

## Why a separate workspace

- Sweettest pulls in `holochain` (native) and `tokio` — these must not land
  in the WASM build graph for the DNAs themselves.
- Each DNA is its own Cargo workspace. This directory is **not** a member of
  any DNA workspace, so default `cargo build` inside a DNA does not pull
  native deps.
- For a compile check from the repository root, run `just gate sweettest-check`.
  This builds the test targets without running any scenarios.

## Layout of the five baseline suites

```
elohim/holochain/tests/sweettest/
├── Cargo.toml                 # standalone workspace
├── README.md                  # this file
└── src/
    ├── lib.rs                 # re-exports `common::*`
    ├── common/
    │   ├── mod.rs
    │   ├── conductors.rs      # SweetConductor spin-up + DNA load with modifiers
    │   ├── fixtures.rs        # DNA path resolution + network seed defaults
    │   └── mirrors.rs         # DHT sync/propagation wait helpers
    └── tests/
        ├── imagodei.rs        # bootstrap-steward is configured + non-steward check
        ├── mishpat.rs         # governance baseline
        ├── lamad.rs           # content-store baseline
        ├── node_registry.rs   # node admission baseline
        └── infrastructure.rs  # federation-native baseline (no bootstrap steward)
```

The `[[test]]` targets in `Cargo.toml` map each test file to its own binary
so you can select a single suite with `--test <name>`. See the manifest for additional suites.

## Running

1. **Pack the DNAs your tests need.** For example, from the repository
   root run `(cd elohim/holochain/dna/elohim && just pack)` for Lamad.
   Check for `workdir/lamad.dna` in that directory. Keep the native target
   override out of the WASM build. For other bundles see the packing
   steps in `elohim/holochain/dna/Jenkinsfile`.
   The loader checks the DNA’s own workdir, the shared hApp workdir and
   standalone paths such as `dna/node-registry/node-registry.dna`.
   If you set `SWEETTEST_DNA_DIR`, it requires `<name>.dna` there.
2. From the repository root, enter the native workspace and find its pool slot.

   ```sh
   cd elohim/holochain/tests/sweettest
   cargo-pool key
   ```

   Set `CARGO_TARGET_DIR` to the absolute `slot_release` path it prints.
   Stay in that directory and run

   ```sh
   RUSTFLAGS="" CARGO_TARGET_DIR="${CARGO_TARGET_DIR:?set the native pool slot}" cargo test -p elohim_sweettest --release
   ```

3. Check which binaries and scenarios ran. To exercise ignored tests too,
   append `-- --include-ignored` after checking their fixture requirements.
   The original plan was to remove each DNA’s ignore markers only after
   Jenkins had demonstrated a passing run.
   CI does not run ignored tests: a green DNA build says nothing about them
   (backlog `sweettests-ci-skips-and-twelve-that-fail`).

## Adding a new test

1. Extend an existing per-DNA file with a new `#[tokio::test(flavor = "multi_thread")] async fn …`.
2. If you need cross-agent behavior, pull `two_agent_conductors()` from
   `common::conductors`.
3. If you need to wait on gossip, use `common::mirrors::settle_dht` or
   `wait_for`.
4. For a brand-new DNA, add a new `src/tests/<dna>.rs` and a matching
   `[[test]]` entry in `Cargo.toml`.

## Pipeline integration — baseline coverage

Sprint 1.B scaffolded the workspace; the Wave 1 bodies sprint (2026-04-24)
filled the per-DNA baselines. Each file at `src/tests/<dna>.rs` covers:

| DNA | Scenarios |
|---|---|
| `imagodei` | `bootstrap_steward_is_identifiable`, `second_agent_is_not_bootstrap_steward`. Scenario 3 (validator rejection of bootstrap-only actions from non-stewards) is deliberately absent — see the test file's header comment; the bootstrap-steward pattern is identity, not a capability gate. |
| `mishpat` | `bootstrap_steward_is_configured`, `proposal_round_trips_across_agents` (two-agent create/read via `create_proposal` + `get_proposal_by_id`). |
| `lamad` | `content_store_is_reachable`, `content_publishes_and_retrieves_by_id` (single agent create + read by id + read by action hash), `content_visible_across_agents` (two-agent create + cross-agent read). |
| `node_registry` | `node_registry_has_bootstrap_steward`, `register_node_round_trips` (single agent), `admission_visible_across_agents` (two-agent `register_node` + cross-agent `get_nodes_by_region`). |
| `infrastructure` | `infrastructure_installs_without_bootstrap_steward`, `doorway_self_registers`, `doorway_visible_across_agents_and_operator_only_can_update` (self-registration succeeds, cross-agent read after settle, second-agent `update_doorway` rejected by coordinator). |

When a scenario needs to wait for DHT propagation, look for
`common::mirrors::settle_dht`. Fixture factories
(`common::fixtures::node_registration`) keep the 26-field `NodeRegistration`
construction out of the test body.

## Build environment

Start with the repository’s Eclipse Che environment or the Nix environment
used by `elohim/holochain/dna/Jenkinsfile`. The native test workspace has
its own `Cargo.lock`. Check that lockfile before changing your machine.

Older builds compiled `libdatachannel` through `datachannel-sys`.
They needed CMake, Clang headers and zlib. A workaround added
`find_package(ZLIB REQUIRED)` before the OpenSSL lookup.
The current lockfile has no `datachannel-sys` entry. Leave Cargo’s registry
sources untouched. If bindgen reports missing headers on a bare laptop,
check the installed Clang resource directory before setting
`BINDGEN_EXTRA_CLANG_ARGS`. The include path varies by installation.

## Husky compile-check gate

The `sweettest-check` project in `elohim/holochain/dna/build-manifest.json`
lists the inputs that select the check, including zome and Sweettest sources.
The pre-push hook normally runs it for selected changes headed to `dev` or
`main`. It catches signature drift before Jenkins. A successful check says
nothing about whether two conductors can exchange data.

## Jenkins stage

After the DNA build, look for `DNA Integration (bootstrap-steward)` in
`elohim/holochain/dna/Jenkinsfile`. The pipeline builds a release archive
with Cargo Nextest and partitions tests across shards. Check the selected
binaries and shard results before claiming coverage of a particular DNA.
