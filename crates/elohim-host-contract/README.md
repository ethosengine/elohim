# Host compatibility contract

`elohim-host-contract` (Rust library `host_contract`) compares what an artifact
requires with what a host provides. The crate lives in `crates/elohim-host-contract`.
Paths in this README start at the repository root unless stated otherwise.

Three consumers use this comparison.

- ark (`elohim/ark`) is the envelope that launches a device's programs.
- placement (`elohim/placement`) decides which peer runs a task.
- The artifact store (`elohim/eprfs`) shares build outputs between devices.

The comparison is pure. The crate does no host discovery, I/O, launch, fetch,
authorization or capacity accounting. Its one first-party dependency is the
protocol's core record crate, `elohim-epr` (`elohim/epr`). It supplies the
`Verdict` type (`elohim/epr/src/verdict.rs`) and the CID helpers.
The design spec is `genesis/docs/superpowers/specs/2026-11-10-host-compatibility-foundation-design.md`.

Axes are open, namespaced strings; a new axis needs no code change here. The spec's
initial axes (§3.1) are `arch`, `os`, `isa.x86`, `isa.arm`, `isa.riscv`,
`kernel.linux`, `abi.libc`, `abi.loader`, `lib`, `accel.<api>` and `engine.wasm`;
only the x86-64 Linux rows are proven so far.

Build `Requires` with `Requires::try_from(Vec<Clause>)`. Each clause names an
open `AxisId` and a `Predicate` (`Equal`, `Subset`, `AtLeast`, `Present`).
Its `ClauseSource` tells you where the requirement came from.

- `Declared` means the build's inputs named it.
- `Extracted` means it was read from the artifact's bytes.
- `Proven` means the exact bytes ran on a host of that class.

Merging takes the union of feature or name sets and the higher numeric
version within one named line. Conflicting scalar values, kinds or version lines
return `MergeError`. Handle that error before admitting an artifact. Original
evidence and declared/extracted disagreements survive merging and serialization.

Construct `Provides::default()`, then call `observe(axis, value)` for actual
observations or `mark_unobserved(axis)` for recognized axes that could not be
measured. A failed observation removes a stale value. `Provides` implements
neither Serialize nor Deserialize; synthetic test hosts use a separate fixture
shape. The caller must observe the host on the device that
will run the bytes. That includes reading CPU flags, the loaded libc and loader
paths. In ark, `elohim/ark/supervisor/src/driver.rs` defines the interface.
The native driver calls `observe_host()` in `elohim/ark/supervisor/src/host.rs`.

The x86-64 supplement to the System V ABI is the processor-specific ABI
(psABI). It defines the microarchitecture levels v2, v3 and v4. If you read
Linux `/proc/cpuinfo`, map its flags to the psABI names used here. Exactly
two spellings differ for the shipped x86-64 bundles.

| `/proc/cpuinfo` flag | name used here |
|---|---|
| `pni` | `sse3` |
| `abm` | `lzcnt` |

Every other bundle feature has the same name in both.

`admit(&requires, &provides)` returns `elohim_epr::verdict::Verdict` from the
protocol's core record crate (`elohim/epr`, package `elohim-epr`), with one check per merged
axis. An unknown or unobserved axis refuses; an empty requirement permits.
Each check's `observed` object contains `required`, original `evidence`, `host`
and an optional typed `refusal`. Keep this host-bearing verdict local: disclose
only its effect, such as a selected variant. Compatibility does not grant
execution permission or prove fitness for wider reach.

`X86_64_V2.to_bundle()` and `X86_64_V3.to_bundle()` create the shipped psABI
feature documents. `Bundle::cid()` addresses the name, axis and sorted features
using `elohim-epr`'s canonical DAG-CBOR (IPLD's deterministic CBOR) encoder (`elohim_epr::cbor`) and its
record CID helper (`elohim_epr::cid`), so every peer derives the same CID.

From the repository root:

```sh
just gate host-contract
```

The gate runs `cargo fmt --check`, clippy with `-D warnings` and `cargo test`.
It uses the cargo target slot named in `crates/elohim-host-contract/build-manifest.json`
and the repository's pinned Rust toolchain (1.100.0, edition 2021).
Check that the contract tests, vector tests and `compile_fail` doctests all pass.
The doctests prove that serializing `Provides` does not compile.

For the fixture paths below, start in `crates/elohim-host-contract/`.
To add a synthetic conformance case, copy a JSON file in `tests/vectors/`. Every
`*.json` there is loaded automatically. Each fixture needs three fields.

- `requires` holds an array of original clauses.
- `provides` holds an `observed` axis map and an `unobserved` axis list.
- `expected` is `{"type":"permit"}` or `{"type":"refuse"}`.

Refusing cases
include `expected_refusals` in axis order. Optional `merge`, `expected_merged`
and `expected_disagreements` exercise conjunction. Keep real device inventories
out of fixtures; a sibling device may contribute extracted artifact requirements
against a synthetic host. See `tests/vectors/declared-extracted-floor.json` for
the merge format. In the design spec, §3 is the contract, §4 says why `Provides`
stays on the device and §10 lists the consumers that call `admit`.
