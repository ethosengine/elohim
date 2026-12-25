# Build Lamad and check a content round trip

This directory builds the Lamad DNA, the learning part of the Elohim
Holochain application (hApp). **If you changed a Lamad zome, start with
`just pack` here.** That gives you one DNA bundle. Packaging the whole
application requires four more bundles.

## Build the learning DNA

Use a development shell with Rust, the `wasm32-unknown-unknown` target,
`just` and the Holochain CLI (`hc`). From the repository root, run

```bash
cd elohim/holochain/dna/elohim
nix develop
```

In that shell, keep Cargo's output in this DNA's own `target/` directory.
If you exported a native pool slot earlier, unset it in this shell.

```bash
unset CARGO_TARGET_DIR
just pack
hc dna hash workdir/lamad.dna
```

The local recipe sets the WebAssembly compiler flags, builds the zomes
and packs the files named in `dna.yaml`. Check that the hash command can
read `workdir/lamad.dna`. A native release build leaves the WebAssembly
files untouched. After a source change, repeat the pack step even if
you already compiled the zomes.

## Check a write and two reads

The `content_store` coordinator handles content calls. Follow
`content_publishes_and_retrieves_by_id` in
`../../tests/sweettest/src/tests/lamad.rs` for a one-conductor example.
The test creates a fresh cell so the same fixture ID can be reused on
the next test run.

1. Build a `CreateContentInput` using the test's `test_content` helper.
   Give it a fresh ID. A second create with that ID fails.
2. Call `create_content`. The returned `ContentOutput` contains the
   content, an entry hash and an action hash. Save `action_hash`.
3. Pass `QueryByIdInput { id }` to `get_content_by_id`. Check the ID and
   title. This lookup follows the link from the ID to the content.
4. Pass the saved action hash to `get_content`. Check the ID and content
   type again. This lookup reads the record directly.

Both reads return an optional `ContentOutput`. If only the ID lookup
fails, inspect the index link first. A successful round trip on one
conductor still leaves replication untested. The separate
`content_visible_across_agents` test covers that question.

Find the call types in `elohim/sdk/domains/lamad/types/src/lib.rs` from
the repository root. The stored entry and link definitions live here
in `zomes/content_store_integrity/src/lib.rs`.

## Package the whole application

Check each active role in [the hApp manifest](workdir/happ.yaml).
The paths below start at this directory.

| Role | Responsibility | Required bundle |
| --- | --- | --- |
| `lamad` | Learning content, paths and progress | `workdir/lamad.dna` |
| `infrastructure` | Doorway registration, heartbeats and federation | `workdir/infrastructure.dna` |
| `imagodei` | Identity, relationships and attestations | `workdir/imagodei.dna` |
| `mishpat` | Governance | `workdir/mishpat.dna` |
| `node_registry` | Node admission | `../node-registry/node-registry.dna` |

If a bundle is missing, follow the corresponding build and pack step in
[the DNA pipeline](../Jenkinsfile). Once all five files are current, run
`hc app pack workdir -o elohim.happ` from this directory.

Packing leaves installed cells unchanged. A coordinator-only change can
use a coordinator update. If the integrity code or DNA modifiers change
the DNA hash, plan the installation or migration for all participating
peers. Restarting an existing conductor can leave it on the previous DNA.
Preserve its identity and data when planning that transition.

## What happens when a content schema changes

The standard manifest lists one Lamad role. Reading data from a previous
version requires a deployment that also provides the `lamad-v1` role.
Check that assumption before relying on automatic migration.

At startup, `init_flexible_orchestrator` registers providers in memory.
When you look up content by ID, `healing_integration.rs` checks the
current version first. It can return an existing record marked degraded
if validation fails. On a miss or query error it tries the older role.
If the bridge returns a record, the code transforms it, validates it
and attempts to cache the result. An unavailable bridge or a failed
transformation check can leave the caller with `None`.

To support another entry type, follow `ContentProvider` in
`zomes/content_store/src/providers.rs`. Implement the conversion in
`healing_impl.rs`, register the provider in `lib.rs` and connect the
read path in `healing_integration.rs`. Test both a missing older role
and an invalid older entry. The shared framework lives in
`../../rna/rust/src/`.

For the learning model, see [Lamad](../../../../genesis/docs/content/elohim-protocol/lamad.md)
and the [protocol documents](../../../../genesis/docs/content/elohim-protocol/).
