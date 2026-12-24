# --- Extract holochain binaries from edgenode image ---
# This copies the conductor binary embedded into elohim-storage (embedded-conductor mode).
# CONDUCTOR_SOURCE_IMAGE = the jemalloc-PRODUCTION conductor — jemalloc as the global allocator
# with C-side malloc interposition (unprefixed_malloc_on_supported_platforms), profiling OFF.
# This is THE cure for the conductor's native glibc-arena heap leak (OOM ~8GB/~5h): jemalloc's
# decay/munmap returns the freed pages glibc pinned in chained 64MB secondary arenas.
# Built by che-devworkspaces jenkins/Jenkinsfile-elohim-edgenode (HC_FEATURES includes `jemalloc`;
# the isolated -prof and -iroh variant images can never satisfy the production pin).
#
# WHICH conductor is decided by the BUILD, not by this line. CI passes
# --build-arg CONDUCTOR_SOURCE_IMAGE=…:conductor-<hc12>-<tx512>, where the two
# suffixes are the commits this repo's `elohim/holochain-conductor` and `elohim/tx5`
# submodule pointers record
# (scripts/ci/build-storage-image.sh). The elohim-conductor pipeline publishes that
# tag from the same pointer, so bumping the submodule is the whole act of moving a
# conductor onto the fleet — see elohim/conductor-image/README.md.
#
# The default below is only for LOCAL/manual `docker build` without CI's build-arg. It
# is a moving tag and is NOT what the fleet gets. CI never falls back to it: if the
# pinned conductor tag is absent from Harbor the build FAILS with a remediation
# message, because a storage image whose conductor doesn't match its committed source
# is precisely the failure this pin exists to prevent.
#
# ⚠ ROLLBACK: do NOT roll back to a glibc conductor — ghcr.io/holo-host/edgenode (stock) and any
# pre-jemalloc edgenode build carry the heap leak. Roll back by moving the submodule pointer to
# the previous jemalloc conductor commit; the pin tag follows it automatically.
# (History: this ARG was a hand-edited sha256 digest, bumped by a human after each edgenode
# build — which meant a rebuilt conductor silently did NOT reach the fleet, and a GC'd digest
# 404'd the whole edge build with no diagnosis (edge #1261, 2026-07-29). The tx5
# zombie-PeerConnection theory (#194/#199) and go-pion were the WRONG RCA — deployed fleet-wide
# and the leak persisted. The 2026-06-18 jemalloc-PROF debug build localized it to glibc malloc
# arenas; the allocator swap is the fix. Details + the superseded-RCA trail:
# .claude/data/conductor-leak-jemalloc-prod-changeset-2026-06-19.md.)
ARG CONDUCTOR_SOURCE_IMAGE=harbor.ethosengine.com/ethosengine/elohim-edgenode:latest
FROM ${CONDUCTOR_SOURCE_IMAGE} AS conductor-source

# Build stage
# NOTE: Build context should be repo root directory
# Run: docker build -f elohim/elohim-storage/Dockerfile -t elohim-storage .
# Match dev environment Rust version for dependency compatibility
# `dep-sources` assembles everything the dependency compile needs (toolchain,
# apt packages, manifests, path-dependency trees, placeholder sources) and
# compiles NOTHING. Two branches sit on it: `deps` (release-profile dependency
# compile → `builder` → runtime) and `check-deps` (dev/test-profile dependency
# compile → `check`, CI quality gate, `--target check` only). So a source-only
# change never recompiles third-party crates in either path, and the quality
# gate never pays for the release dependency graph it does not use (edge #1555:
# 1466 s of the storage gate's 2691 s was that release compile).
FROM rust:1.100.0-slim-bookworm AS dep-sources

WORKDIR /app

# Install build dependencies
# - build-essential: provides make, gcc for native builds (libsodium-sys-stable)
# - libsodium-dev: prebuilt libsodium to avoid compiling from source
# - perl: openssl-src (pulled by the holochain 0.7 client family through the keystore's
#   vendored sqlcipher+openssl; feature unification, not this crate's choice) runs
#   OpenSSL's perl Configure — elohim-edge #1424 (2026-09-03) failed without it.
RUN apt-get update && apt-get install -y \
    pkg-config \
    libssl-dev \
    build-essential \
    libsodium-dev \
    perl \
    && rm -rf /var/lib/apt/lists/*

# rustfmt for the `check` stage's fmt gate. Lives HERE (right after apt, before
# any COPY) so the layer caches until the base-image pin bumps — placed later
# it would re-download from static.rust-lang.org on every path-dep source
# change (frequent), making upstream flake a spurious gate failure.
RUN rustup component add rustfmt

# Copy manifests and local crates first for dependency caching.
# `COPY crates ./crates` is wholesale, so crates/seam-contracts (the
# elohim-seam-contracts leaf crate, a path-dep of elohim-storage since the
# 2026-08-02 seam-concern adoption) rides along with no separate COPY. It
# declares its OWN `[workspace]` table (that is what gives it its own Cargo.lock,
# which its `no_heavy_deps_in_dep_tree` boundary test reads via include_str!) —
# cargo treats such a path-dep as a separate workspace root rather than
# auto-membering it, so the flattened /app layout needs no `[workspace]` strip
# and no workspace-field inline (the crate declares every field literally).
# Only the relative path needs rewriting, in the sed block below.
COPY elohim/elohim-storage/Cargo.toml elohim/elohim-storage/Cargo.lock ./
COPY crates ./crates
COPY elohim/constitution ./constitution
COPY elohim/elohim-cache-core ./elohim-cache-core
COPY elohim/elohim-compute ./elohim-compute
COPY elohim/epr ./epr
# elohim-error: the StorageError vocabulary (step 1 of the storage
# decomposition, 2026-09-19). The bottom crate of the stack — src/error.rs is a
# re-export shim over it — and a non-optional path-dep, so like every sibling
# below it must exist before the dep-cache stage's first `cargo build` or the
# resolve aborts: "failed to read /elohim-error/Cargo.toml: No such file".
# Flattened /app layout; sed-rewritten below.
COPY elohim/elohim-error ./elohim-error
# elohim-settings: the boot Config + the watched runtime-config registry (step 3
# of the storage decomposition, 2026-09-19). src/config.rs and
# src/runtime_config.rs are re-export shims over it, so it is a non-optional
# path-dep and must exist before the dep-cache stage's first `cargo build` or
# the resolve aborts: "failed to read /elohim-settings/Cargo.toml: No such file".
# Flattened /app layout; sed-rewritten below. (Its own `../elohim-cache-core`
# dep resolves correctly in the flattened layout — no rewrite, same as
# elohim-facings' path dep.) Like elohim-error it declares every
# package field literally, so no workspace-inheritance inline is needed.
COPY elohim/elohim-settings ./elohim-settings
# elohim-facings: the pure lens crate (select→fold→aggregate folds over the
# holder-relation); a path-dep of elohim-storage since the 2026-06-19 facings
# extraction. Without this COPY the build aborts at resolve time:
# "failed to read /elohim-facings/Cargo.toml: No such file". (Its own
# `../../crates/elohim-views` dep is rewritten below to the flattened /app layout.)
COPY elohim/elohim-facings ./elohim-facings
# elohim-peer-fabric: std-only path-dep (storage serve-routing feature). Flattened /app layout;
# sed-rewrite below. Without this COPY the build aborts: "failed to read /elohim-peer-fabric/Cargo.toml".
COPY elohim/elohim-peer-fabric ./elohim-peer-fabric
# elohim-render: optional path-dep (Cargo.toml: optional = true) gated by the `ssr`
# feature. Cargo resolves path-deps at metadata time even when the feature is inactive,
# so the Cargo.toml must point at a real directory or the resolve aborts. The default
# build does NOT enable ssr (lean, no V8); pass --build-arg STORAGE_FEATURES=ssr to
# produce the SSR-enabled variant (app-serving nodes). Both share this COPY layer.
COPY elohim/elohim-render ./elohim-render
# elohim-chrome-asset: non-optional path-dep — storage serves the runtime-served
# EPR omnibar client element from the sidecar (/chrome route). Cargo resolves
# path-deps at metadata time regardless of features, so the directory must exist
# or the build aborts at resolve: "failed to read /elohim-chrome-asset/Cargo.toml".
COPY elohim/elohim-chrome-asset ./elohim-chrome-asset
# elohim-ark-core (tevah/ark, 2026-09-02): non-optional path-dep of elohim-storage
# since the ark spool ingest (c25728639). Flattened /app layout: from /app/ark/core its
# own deps resolve as ../../epr → /app/epr and ../../elohim-compute → /app/elohim-compute
# (both COPYd above), ../../epr-rea → /app/epr-rea (COPYd here — first image consumer of
# elohim-epr-rea), and ../../../crates/seam-contracts → /crates, which does NOT exist in
# this layout — sed-rewritten below to ../../crates/seam-contracts. Both crates use
# workspace inheritance; inlined below. Without these COPYs the build aborts at resolve:
#   error: failed to read `/ark/core/Cargo.toml` (edge #1421, 2026-09-03).
COPY elohim/ark/core ./ark/core
COPY elohim/epr-rea ./epr-rea
# elohim-epr-index (Lane S, 2026-09-24): non-optional path-dep of elohim-storage — the
# content search fold. From /app/epr-index its deps resolve as ../epr and ../epr-rea (both
# COPYd above); it uses workspace inheritance, inlined below.
COPY elohim/epr-index ./epr-index
# elohim-placement-core + eprfs-core (2026-10-20, placement contract items C2-C5): non-optional
# path-deps of elohim-ark-core (task.rs) and of elohim-storage itself (the PlacementStrategy shim,
# the eprfs tier adapters). Flattened layout: from /app/ark/core they resolve as
# ../../placement/core → /app/placement/core and ../../eprfs/eprfs-core → /app/eprfs/eprfs-core.
# eprfs-serve is a dev-dependency only (the tier contract harness the `check` stage's
# `cargo test --lib` runs). All three use workspace inheritance; inlined below.
COPY elohim/placement/core ./placement/core
COPY elohim/eprfs/eprfs-core ./eprfs/eprfs-core
COPY elohim/eprfs/eprfs-serve ./eprfs/eprfs-serve
# The private declaration writer and its embedded offline base travel with storage.
COPY elohim/eprfs/device-runtime ./eprfs/device-runtime
COPY genesis/orchestrator/manifests/runtime/workspace-device.manifest.json /genesis/orchestrator/manifests/runtime/workspace-device.manifest.json
# Wave 3 — valueflows bridge crates (hREA / VF-GraphQL interop) are
# unconditional path-deps in Cargo.toml; copy them in so the
# build-context contains their source.
COPY bridges ./bridges
# Test fixtures the crate's unit tests read by RELATIVE path from the crate root
# (release_adoption/{mod,verify}.rs: `../../genesis/a2o/scripts/__tests__/fixtures/*.json`
# — the release-manifest fixtures shared with the a2o TS tests, one source of truth). In
# the flattened /app layout that resolves to /genesis/…, which did not exist, so the
# `check` stage's `cargo test --lib` failed 52 tests with "No such file or directory"
# (edge #1430, 2026-09-05 — "Quality Gate: Storage - failures (non-blocking while
# stabilizing)", i.e. every storage image since the fixtures were introduced shipped
# with that gate silently red). Copied to the path the tests already name; ~50 KB.
# NOT copied: `../rakia/schemas/v1/release-manifest.schema.json` (the T1 schema one
# verify.rs test reads) — `elohim/rakia` is a git submodule no pipeline checkout
# initialises, so the build context holds an empty dir and a COPY of it fails the whole
# image build (edge #1431, 2026-09-06). That single test stays red in the non-blocking
# gate until the schema is either vendored into the crate with a drift guard or the
# edge checkout initialises the submodule — an operator decision, tracked in the backlog.
COPY genesis/a2o/scripts/__tests__/fixtures /genesis/a2o/scripts/__tests__/fixtures

# Substrate-rea-replication-fix (2026-05-26): elohim-storage's
# conductor_writes facade depends on `shefa-types` and `lamad-types` as
# `path = "../sdk/domains/<dna>/types"`. From /app/Cargo.toml's perspective
# that's `/sdk/...`. The read elohim/sdk subtrees are COPYd to /sdk further
# down for the bootstrap_manifests include_str! paths, but cargo
# resolves Cargo.toml path-deps at the dep-cache stage above — so the
# two type crates MUST be present BEFORE line 130's first `cargo build`.
# Without these COPYs the build aborts:
#   error: failed to read `/sdk/domains/shefa/types/Cargo.toml`
#   Caused by: No such file or directory (os error 2)
# (This was the silent-deploy-failure that stalled edge #1007 onwards
# until this Dockerfile fix.)
COPY elohim/sdk/domains/shefa/types /sdk/domains/shefa/types
COPY elohim/sdk/domains/lamad/types /sdk/domains/lamad/types

# Cargo resolves local patches before the first build. See vendor/SECURITY.md.
COPY vendor /vendor

# Fix the paths to local crates (now relative to /app)
RUN sed -i 's|path = "../../crates/doorway-client"|path = "crates/doorway-client"|' Cargo.toml && \
    sed -i 's|path = "../../crates/elohim-sdk"|path = "crates/elohim-sdk"|' Cargo.toml && \
    sed -i 's|path = "../../crates/seam-contracts"|path = "crates/seam-contracts"|' Cargo.toml && \
    sed -i 's|path = "../../crates/consent-grant"|path = "crates/consent-grant"|' Cargo.toml && \
    sed -i 's|path = "../../crates/elohim-blob-store"|path = "crates/elohim-blob-store"|' Cargo.toml && \
    sed -i 's|path = "../../elohim/epr"|path = "../../epr"|' crates/consent-grant/Cargo.toml && \
    sed -i -e 's|path = "../../crates/elohim-address"|path = "../crates/elohim-address"|' -e 's|, registry = "elohim"||' epr/Cargo.toml && \
    sed -i 's|path = "../../crates/elohim-address"|path = "../crates/elohim-address"|' elohim-render/Cargo.toml && \
    sed -i 's|path = "../constitution"|path = "constitution"|' Cargo.toml && \
    sed -i 's|path = "../elohim-cache-core"|path = "elohim-cache-core"|' Cargo.toml && \
    sed -i 's|path = "../elohim-compute"|path = "elohim-compute"|' Cargo.toml && \
    sed -i 's|path = "../elohim-error"|path = "elohim-error"|' Cargo.toml && \
    sed -i 's|path = "../elohim-settings"|path = "elohim-settings"|' Cargo.toml && \
    sed -i 's|path = "../../crates/elohim-views"|path = "crates/elohim-views"|' Cargo.toml && \
    sed -i 's|path = "../elohim-facings"|path = "elohim-facings"|' Cargo.toml && \
    sed -i 's|path = "../elohim-peer-fabric"|path = "elohim-peer-fabric"|' Cargo.toml && \
    sed -i 's|path = "../elohim-render"|path = "elohim-render"|' Cargo.toml && \
    sed -i 's|path = "../elohim-chrome-asset"|path = "elohim-chrome-asset"|' Cargo.toml && \
    sed -i 's|path = "../epr"|path = "epr"|' Cargo.toml && \
    sed -i 's|path = "../epr-rea"|path = "epr-rea"|' Cargo.toml && \
    sed -i 's|path = "../epr-index"|path = "epr-index"|' Cargo.toml && \
    sed -i 's|path = "../ark/core"|path = "ark/core"|' Cargo.toml && \
    sed -i 's|path = "../placement/core"|path = "placement/core"|' Cargo.toml && \
    sed -i 's|path = "../eprfs/eprfs-core"|path = "eprfs/eprfs-core"|' Cargo.toml && \
    sed -i 's|path = "../eprfs/eprfs-serve"|path = "eprfs/eprfs-serve"|' Cargo.toml && \
    sed -i 's|path = "../eprfs/device-runtime"|path = "eprfs/device-runtime"|' Cargo.toml && \
    sed -i 's|path = "../../bridges/valueflows/valueflows-bridge"|path = "bridges/valueflows/valueflows-bridge"|' Cargo.toml && \
    sed -i 's|path = "../../bridges/valueflows/valueflows-types"|path = "bridges/valueflows/valueflows-types"|' Cargo.toml && \
    sed -i 's|path = "../../bridges/did/did-bridge"|path = "bridges/did/did-bridge"|' Cargo.toml && \
    sed -i 's|path = "../../bridges/did/did-types"|path = "bridges/did/did-types"|' Cargo.toml

# elohim-blob-store (artifact-store E4, 2026-11-09): the payload store, a non-optional path-dep
# (src/blob_store.rs is a shim over it). It rides the wholesale `COPY crates`, declares its own
# `[workspace]` and every package field literally, so only its paths need re-rooting to the
# flattened layout (../../elohim/epr → /app/epr, ../../elohim/eprfs/* → /app/eprfs/*) and its
# `registry = "elohim"` keys dropping (the registry is configured only in the repo's
# .cargo/config.toml). Without this the resolve aborts: "failed to read /elohim/epr/Cargo.toml".
RUN sed -i \
    -e 's|path = "../../elohim/epr"|path = "../../epr"|' \
    -e 's|path = "../../elohim/eprfs/eprfs-core"|path = "../../eprfs/eprfs-core"|' \
    -e 's|path = "../../elohim/eprfs/eprfs-serve"|path = "../../eprfs/eprfs-serve"|' \
    -e 's|, registry = "elohim"||' \
    crates/elohim-blob-store/Cargo.toml && \
    grep -q 'path = "../../epr"' crates/elohim-blob-store/Cargo.toml && \
    if grep -n 'elohim/' crates/elohim-blob-store/Cargo.toml | grep -v '^[0-9]*:#' | grep 'path = '; then \
      echo "elohim-blob-store still names an in-repo path (lines above); add a rewrite to this RUN" >&2; exit 1; \
    fi

# elohim-views lives under crates/ (2026-09-23), so the crates/<name> path deps (`../elohim-views`)
# resolve inside the copied crates/ tree. elohim-facings is COPY'd flattened to /app/elohim-facings,
# so its `../../crates/elohim-views` dep is re-rooted to the flattened layout.
# Its `../sdk/domains/lamad/types` dep (folds/content_chrome.rs) would read /app/sdk/... from
# /app/elohim-facings; the type crate is COPYd to /sdk above, so it is re-rooted to
# `../../sdk/...` — the SAME /sdk/domains/lamad/types elohim-storage resolves, one package.
# Without this the build aborts at resolve: "failed to read /app/sdk/domains/lamad/types/Cargo.toml".
RUN sed -i \
    -e 's|path = "../../crates/elohim-views"|path = "../crates/elohim-views"|' \
    -e 's|path = "../sdk/domains/lamad/types"|path = "../../sdk/domains/lamad/types"|' \
    elohim-facings/Cargo.toml && \
    grep -q 'path = "../../sdk/domains/lamad/types"' elohim-facings/Cargo.toml


# Constitution crate uses workspace inheritance — inline the values since
# the workspace root (elohim/Cargo.toml) isn't copied into the build context
RUN sed -i \
    -e 's|version.workspace = true|version = "0.1.0"|' \
    -e 's|edition.workspace = true|edition = "2021"|' \
    -e 's|license.workspace = true|license = "Apache-2.0"|' \
    -e 's|authors.workspace = true|authors = ["Elohim Protocol"]|' \
    -e 's|tokio.workspace = true|tokio = { version = "1.43", features = ["full", "sync"] }|' \
    -e 's|async-trait.workspace = true|async-trait = "0.1"|' \
    -e 's|serde.workspace = true|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    -e 's|serde_yaml.workspace = true|serde_yaml = "0.9"|' \
    -e 's|sha2.workspace = true|sha2 = "0.10"|' \
    -e 's|hex.workspace = true|hex = "0.4"|' \
    -e 's|thiserror.workspace = true|thiserror = "2.0"|' \
    -e 's|tracing.workspace = true|tracing = "0.1"|' \
    -e 's|chrono.workspace = true|chrono = { version = "0.4", features = ["serde"] }|' \
    -e 's|uuid.workspace = true|uuid = { version = "1.16", features = ["v4", "serde"] }|' \
    -e 's|ts-rs = { workspace = true, optional = true }|ts-rs = { version = "10.0", optional = true }|' \
    -e 's|tokio-test = { workspace = true }|tokio-test = "0.4"|' \
    constitution/Cargo.toml

# elohim-epr crate uses workspace inheritance too — inline the values.
# Unlike constitution, epr uses inline-feature forms for serde and ts-rs.
RUN sed -i \
    -e 's|version.workspace = true|version = "0.1.0"|' \
    -e 's|edition.workspace = true|edition = "2021"|' \
    -e 's|serde = { workspace = true, features = \["derive"\] }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    -e 's|chrono.workspace = true|chrono = { version = "0.4", features = ["serde"] }|' \
    -e 's|thiserror.workspace = true|thiserror = "2.0"|' \
    -e 's|ts-rs = { workspace = true, features = \["chrono-impl", "serde-compat"\] }|ts-rs = { version = "10.0", features = ["chrono-impl", "serde-compat"] }|' \
    -e 's|hex.workspace = true|hex = "0.4"|' \
    epr/Cargo.toml

# elohim-compute crate uses workspace inheritance too — inline the values. Its `runtime` feature
# (2026-10-20, placement item C2) made serde_json, dashmap and chrono optional, so both forms are
# inlined.
RUN sed -i \
    -e 's|serde = { workspace = true }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json = { workspace = true }|serde_json = "1.0"|' \
    -e 's|dashmap = { workspace = true }|dashmap = "6.1"|' \
    -e 's|chrono = { workspace = true }|chrono = { version = "0.4", features = ["serde"] }|' \
    -e 's|serde_json = { workspace = true, optional = true }|serde_json = { version = "1.0", optional = true }|' \
    -e 's|dashmap = { workspace = true, optional = true }|dashmap = { version = "6.1", optional = true }|' \
    -e 's|chrono = { workspace = true, optional = true }|chrono = { version = "0.4", features = ["serde"], optional = true }|' \
    elohim-compute/Cargo.toml

# elohim-render crate uses workspace inheritance too — inline the values.
# Added when storage gained the optional `ssr` feature (elohim-render path-dep):
# the workspace root (elohim/Cargo.toml) isn't in the build context, so cargo
# fails "error inheriting `edition` from workspace root ... failed to find a
# workspace root" at metadata time — even for the lean (no-ssr) build, since
# cargo resolves the optional dep's manifest regardless. Same fix as constitution/epr.
RUN sed -i \
    -e 's|version.workspace = true|version = "0.1.0"|' \
    -e 's|edition.workspace = true|edition = "2021"|' \
    -e 's|license.workspace = true|license = "Apache-2.0"|' \
    -e 's|serde.workspace = true|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    -e 's|sha2.workspace = true|sha2 = "0.10"|' \
    -e 's|thiserror.workspace = true|thiserror = "2.0"|' \
    -e 's|tracing.workspace = true|tracing = "0.1"|' \
    -e 's|async-trait.workspace = true|async-trait = "0.1"|' \
    -e 's|tokio = { workspace = true }|tokio = { version = "1.43", features = ["full", "sync"] }|' \
    -e 's|deno_core.workspace = true|deno_core = "0.339.0"|' \
    -e 's|deno_error.workspace = true|deno_error = "0.5.7"|' \
    -e 's|reqwest.workspace = true|reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "stream"] }|' \
    elohim-render/Cargo.toml

# elohim-chrome-asset uses workspace inheritance too — inline the values since
# the workspace root (elohim/Cargo.toml) isn't in the build context. Only the
# fields its manifest actually inherits: version/edition/license + sha2 +
# serde/serde_json (ChromeContext, 2026-07-11 — missing these two broke edge
# #1174 at dep-resolve: "failed to find a workspace root").
RUN sed -i \
    -e 's|version.workspace = true|version = "0.1.0"|' \
    -e 's|edition.workspace = true|edition = "2021"|' \
    -e 's|license.workspace = true|license = "Apache-2.0"|' \
    -e 's|sha2.workspace = true|sha2 = "0.10"|' \
    -e 's|serde.workspace = true|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    elohim-chrome-asset/Cargo.toml

# elohim-ark-core + elohim-epr-rea (2026-09-02) use workspace inheritance too — inline
# the values (versions = elohim/Cargo.toml [workspace.dependencies]); ark-core's
# seam-contracts path needs one fewer `../` in the flattened layout.
RUN sed -i \
    -e 's|path = "../../../crates/seam-contracts"|path = "../../crates/seam-contracts"|' \
    -e 's|serde = { workspace = true }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json = { workspace = true }|serde_json = "1.0"|' \
    -e 's|serde_ipld_dagcbor = { workspace = true }|serde_ipld_dagcbor = "0.6"|' \
    -e 's|cid = { workspace = true }|cid = { version = "0.11", features = ["serde-codec"] }|' \
    -e 's|chrono = { workspace = true }|chrono = { version = "0.4", features = ["serde"] }|' \
    -e 's|thiserror = { workspace = true }|thiserror = "2.0"|' \
    -e 's|sha2 = { workspace = true }|sha2 = "0.10"|' \
    -e 's|hex = { workspace = true }|hex = "0.4"|' \
    ark/core/Cargo.toml && \
    sed -i \
    -e 's|serde = { workspace = true, features = \["derive"\] }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    -e 's|chrono.workspace = true|chrono = { version = "0.4", features = ["serde"] }|' \
    -e 's|thiserror.workspace = true|thiserror = "2.0"|' \
    epr-rea/Cargo.toml

# elohim-placement-core inherits the same [workspace.dependencies] forms as ark-core (versions =
# elohim/Cargo.toml); its seam-contracts and elohim-host-contract paths need one fewer `../` in the
# flattened layout (/app/placement/core → /app/crates/*, never /crates/*).
RUN sed -i \
    -e 's|path = "../../../crates/seam-contracts"|path = "../../crates/seam-contracts"|' \
    -e 's|path = "../../../crates/elohim-host-contract"|path = "../../crates/elohim-host-contract"|' \
    -e 's|serde = { workspace = true }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json = { workspace = true }|serde_json = "1.0"|' \
    -e 's|serde_ipld_dagcbor = { workspace = true }|serde_ipld_dagcbor = "0.6"|' \
    -e 's|cid = { workspace = true }|cid = { version = "0.11", features = ["serde-codec"] }|' \
    -e 's|thiserror = { workspace = true }|thiserror = "2.0"|' \
    -e 's|sha2 = { workspace = true }|sha2 = "0.10"|' \
    placement/core/Cargo.toml && \
    if grep -n 'path = "../../../' placement/core/Cargo.toml | grep -v '^[0-9]*:#'; then \
      echo "elohim-placement-core still names a path above /app (lines above); add a rewrite to this RUN" >&2; exit 1; \
    fi

# elohim-host-contract (host-compatibility, station measure-runs-on-a-peer/P1, 2026-12-13): the
# pure admission placement-core's compatibility stage calls, so storage resolves it through
# placement-core. Same shape as elohim-blob-store above: it rides the wholesale `COPY crates`,
# declares its own `[workspace]` and every package field literally, so only its epr path is
# re-rooted (../../elohim/epr → /app/epr) and its `registry = "elohim"` key dropped (the registry
# is configured only in the repo's .cargo/config.toml). Without this the resolve aborts:
# "failed to read /elohim/epr/Cargo.toml".
RUN sed -i \
    -e 's|path = "../../elohim/epr"|path = "../../epr"|' \
    -e 's|, registry = "elohim"||' \
    crates/elohim-host-contract/Cargo.toml && \
    grep -q 'path = "../../epr"' crates/elohim-host-contract/Cargo.toml && \
    if grep -n 'elohim/' crates/elohim-host-contract/Cargo.toml | grep -v '^[0-9]*:#' | grep 'path = '; then \
      echo "elohim-host-contract still names an in-repo path (lines above); add a rewrite to this RUN" >&2; exit 1; \
    fi

# eprfs-core + eprfs-serve inherit from elohim/eprfs/Cargo.toml's [workspace.package] and
# [workspace.dependencies] — inline them. Their `registry = "elohim"` keys name the publish
# registry, which is configured only in the repo's .cargo/config.toml (not in this context), so
# they are dropped; the path wins for an in-tree build either way. The family version is read from
# the eprfs workspace manifest, so a version bump needs no edit here (a hardcoded "0.2.0" broke
# edge #1707 at the 0.3.0 bump). A key form no rule inlines fails here by name instead of as
# cargo's "failed to find a workspace root".
COPY elohim/eprfs/Cargo.toml /eprfs-workspace/Cargo.toml
RUN EPRFS_VERSION="$(sed -n 's/^version = "\(.*\)"$/\1/p' /eprfs-workspace/Cargo.toml | head -n1)" && \
    test -n "$EPRFS_VERSION" && \
    sed -i \
    -e "s|version.workspace = true|version = \"$EPRFS_VERSION\"|" \
    -e 's|edition.workspace = true|edition = "2021"|' \
    -e 's|license.workspace = true|license = "Apache-2.0"|' \
    -e 's|authors.workspace = true|authors = ["Elohim Protocol"]|' \
    -e 's|repository.workspace = true|repository = "https://github.com/ethosengine/elohim"|' \
    -e 's|async-trait.workspace = true|async-trait = "0.1"|' \
    -e 's|bytes.workspace = true|bytes = "1"|' \
    -e 's|bytes = { workspace = true, features = \["serde"\] }|bytes = { version = "1", features = ["serde"] }|' \
    -e 's|serde.workspace = true|serde = { version = "1", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1"|' \
    -e 's|serde_json = { workspace = true, optional = true }|serde_json = { version = "1", optional = true }|' \
    -e 's|thiserror.workspace = true|thiserror = "2"|' \
    -e 's|tokio.workspace = true|tokio = { version = "1", features = ["macros", "rt-multi-thread"] }|' \
    -e 's|path = "../../../crates/seam-contracts"|path = "../../crates/seam-contracts"|' \
    -e 's|path = "../../../crates/elohim-address"|path = "../../crates/elohim-address"|' \
    -e 's|, registry = "elohim"||' \
    eprfs/eprfs-core/Cargo.toml eprfs/eprfs-serve/Cargo.toml eprfs/device-runtime/Cargo.toml && \
    if grep -nE 'workspace *= *true' eprfs/eprfs-core/Cargo.toml eprfs/eprfs-serve/Cargo.toml eprfs/device-runtime/Cargo.toml; then \
      echo "eprfs crates still inherit from the eprfs workspace (lines above); add an inline rule to this RUN" >&2; exit 1; \
    fi

# elohim-epr-index inherits its dependency versions from elohim/Cargo.toml's
# [workspace.dependencies] — inline them (its rusqlite stays feature-less: the one SQLite in
# this binary is lair's bundled SQLCipher build).
RUN sed -i \
    -e 's|cid.workspace = true|cid = { version = "0.11", features = ["serde-codec"] }|' \
    -e 's|serde = { workspace = true, features = \["derive"\] }|serde = { version = "1.0", features = ["derive"] }|' \
    -e 's|serde_json.workspace = true|serde_json = "1.0"|' \
    -e 's|sha2.workspace = true|sha2 = "0.10"|' \
    -e 's|thiserror.workspace = true|thiserror = "2.0"|' \
    -e 's|tempfile.workspace = true|tempfile = "3"|' \
    epr-index/Cargo.toml

# Create dummy src + bench placeholders to build dependencies.
# Any `[[bin]]`, `[[bench]]`, or `[[example]]` entry declared in Cargo.toml
# requires a matching file at manifest-parse time; the dep-cache stage builds
# before the real sources are COPY'd, so we satisfy every declared target with
# an empty placeholder. The cleanup step below removes them all before the
# real COPY, so this layer only ever caches third-party crates.
RUN mkdir -p src benches && \
    echo 'fn main() { println!("placeholder"); }' > src/main.rs && \
    echo 'pub fn placeholder() {}' > src/lib.rs && \
    echo 'fn main() {}' > benches/graph_traversal.rs

# ═══════════════════════════════════════════════════════════════════════════
# deps: the release-profile dependency warm (release path only:
# dep-sources → deps → builder → runtime).
# ═══════════════════════════════════════════════════════════════════════════
FROM dep-sources AS deps

# Build dependencies (this layer gets cached).
# Mirror the real build's `--features p2p-iroh` (below) so the iroh / iroh-blobs
# / iroh-gossip dependency crates land in THIS cached layer instead of
# recompiling cold in the real-source stage. The placeholder src/ has no
# p2p_iroh module — the feature only activates the optional dep entries here.
RUN RUSTFLAGS='--cfg getrandom_backend="custom"' cargo build --release --features p2p-iroh

# Remove placeholder src/benches and uplifted binaries/libraries at the profile root.
# Cargo 1.100: build/{diesel*,elohim*} removes whole package trees, including each
# unit's fingerprint/ and out/ artifacts. This forces embed_migrations! to run
# again with real migrations instead of reusing the empty placeholder result.
# Older Cargo: build/ removes build-script output, deps/ removes compiled elohim
# artifacts, and .fingerprint/ invalidates diesel/elohim units. Keep these legacy
# operands even though 1.100 has no profile-root deps/ or .fingerprint/.
RUN rm -rf src benches target/release/elohim-storage target/release/libelohim* \
    target/release/deps/elohim* target/release/deps/libelohim* \
    target/release/build/diesel* target/release/.fingerprint/diesel* \
    target/release/build/elohim* target/release/.fingerprint/elohim*

# ═══════════════════════════════════════════════════════════════════════════
# check-deps: dev-profile dependency warm for the quality gate — branched off
# dep-sources, BESIDE the release path: the default build (deps → builder →
# runtime) never pays for it, and `--target check` never pays for the release
# dependency compile in `deps` (the dep-sources cache chain includes every
# path-dep source tree, so it churns far more often than "manifest changes").
# Requires BuildKit: a legacy builder executes ALL stages in file order — CI
# uses buildkitd; local one-off builds need DOCKER_BUILDKIT=1.
# ═══════════════════════════════════════════════════════════════════════════
FROM dep-sources AS check-deps
# Placeholder targets: dep-sources already wrote these; rewriting them is
# idempotent and keeps this stage correct if that step ever moves.
RUN mkdir -p src benches && \
    echo 'fn main() { println!("placeholder"); }' > src/main.rs && \
    echo 'pub fn placeholder() {}' > src/lib.rs && \
    echo 'fn main() {}' > benches/graph_traversal.rs
# Debug-info trim — mirrors the repo root .cargo/config.toml policy (validated
# 2026-06-04, −57% target size), which is NOT copied into the image: without
# this the test build emits full DWARF (multi-GB layers, heavier links).
RUN mkdir -p .cargo && printf '[profile.dev]\ndebug = "line-tables-only"\n[profile.dev.package."*"]\ndebug = false\n' > .cargo/config.toml
# Warm the dev+test dependency graph against placeholder src: without this,
# every quality-gate run cold-compiles the full graph.
RUN RUSTFLAGS='--cfg getrandom_backend="custom"' cargo test --no-run
# Same cleanup as release: src/benches and profile-root uplifted artifacts;
# 1.100 build/{diesel*,elohim*} package trees (fingerprint/ + out/); older Cargo
# build-script output plus deps/ artifacts and .fingerprint/ invalidation.
# The check stage must re-run embed_migrations! with the real migrations.
RUN rm -rf src benches target/debug/elohim-storage target/debug/libelohim* \
    target/debug/deps/elohim* target/debug/deps/libelohim* \
    target/debug/build/diesel* target/debug/.fingerprint/diesel* \
    target/debug/build/elohim* target/debug/.fingerprint/elohim*

# ═══════════════════════════════════════════════════════════════════════════
# Quality gate (CI `--target check`) — the CI home for the storage lib suite.
# The release image build alone proves "compiles", NOT "passes": storage-logic
# regressions rode green edge builds until 2026-07-01 (1835 lib tests incl.
# the CRDT sync/heal proofs had no CI home). Mirrors doorway's `check` target:
# built ONLY via `--target check`; the default build path never descends here.
# Keep this stage's COPY block in sync with builder's.
# Deliberately test+fmt only (no clippy): clippy's check-profile dep compile
# is a third full graph; lint debt is covered by the pre-push heavy gates.
# Deliberately NO CACHE_BUST: COPY layers key on content hashes, so an
# unchanged tree is a full cache hit and a changed tree re-runs exactly once.
# ═══════════════════════════════════════════════════════════════════════════
FROM check-deps AS check
# scripts/ci/storage-quality-gate.sh reads this value from this crate's gate
# project in elohim/holochain/build-manifest.json and passes it to BuildKit.
# Only this stage is capped: it holds the library test compile that the cap
# exists for (Edge 1937 killed it at 429.9 s), while the check-deps warm above
# passed uncapped and keeps its cache. Release images never descend from here.
# The cap alone did not stop the kill: Edge 1942 and 1950 ran at CARGO_BUILD_JOBS=1
# and lost the library test rustc to signal 9 while the doorway check compiled its
# own tests beside it, so storage-quality-gate.sh also waits for that solve (row 163).
ARG CARGO_BUILD_JOBS
RUN case "$CARGO_BUILD_JOBS" in ''|*[!0-9]*|0) echo "check target requires a positive CARGO_BUILD_JOBS build arg" >&2; exit 1;; esac
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}
# blob_store's chunker test include_str!s the kernel's shared tree vectors
# (src/../../eprfs/fixtures from /app/src resolves to /eprfs/fixtures).
COPY elohim/eprfs/fixtures/tree-vectors.json /eprfs/fixtures/tree-vectors.json
# services/graduation.rs embeds the graduation fixtures that the native verb and the coordinator
# also read (../../../eprfs from /app/src/services resolves to /eprfs). Test inputs only.
COPY elohim/eprfs/epr-cli/tests/fixtures/graduation-decision-vectors.json /eprfs/epr-cli/tests/fixtures/graduation-decision-vectors.json
COPY elohim/eprfs/epr-cli/tests/fixtures/graduation-passing-case.json /eprfs/epr-cli/tests/fixtures/graduation-passing-case.json
# search::measure include_str!s the governed content search declarations from
# $CARGO_MANIFEST_DIR/.epr-meta/elohim/algorithms/ — their CIDs print on every answer.
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/content-lexical-index.json ./.epr-meta/elohim/algorithms/content-lexical-index.json
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/content-search-recipe.json ./.epr-meta/elohim/algorithms/content-search-recipe.json
COPY elohim/elohim-storage/migrations ./migrations
COPY elohim/elohim-storage/src ./src
COPY elohim/elohim-storage/benches ./benches
# observation::recipe include_str!s the governed lifestream recipe from
# $CARGO_MANIFEST_DIR/.epr-meta/elohim/algorithms/ — same path in the image.
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/observation-lifestream-recipe.json ./.epr-meta/elohim/algorithms/observation-lifestream-recipe.json
# config/: include_str! targets (policy/config.rs reads
# ../../config/peer-policy.example.toml, in tests and in PolicyConfig::builtin());
# edge #1137's first test-layer run failed compile on it. The builder stage copies it too.
COPY elohim/elohim-storage/config ./config
# bridges/did/schemas: same class — services/did_identity_store.rs cfg(test)
# include_str!("../../../../bridges/did/schemas/did-document-1.1.schema.json")
# clamps to the container-absolute /bridges/did/schemas from /app/src/services,
# so the release path never needed it but cargo test --lib does (mirrors
# doorway/doorway-service/Dockerfile). Kept UNSTABLE since the Wave C1 DID work.
COPY bridges/did/schemas /bridges/did/schemas
# elohim/sdk: only the subtrees this crate reads, at the same /sdk paths (the two types crates
# arrive from dep-sources above). The list equals cargo-build-storage's elohim/sdk sources in
# elohim/holochain/build-manifest.json, so the image closure keys only what the build and its
# tests open; genesis/orchestrator/storage-build-inputs.test.mjs refuses a drift between them.
# Evidence: genesis/docs/superpowers/specs/evidence/2026-11-25-edge-sdk-reads/README.md.
COPY elohim/sdk/domains/avodah/manifest.json /sdk/domains/avodah/manifest.json
COPY elohim/sdk/domains/elohim/manifest.json /sdk/domains/elohim/manifest.json
COPY elohim/sdk/domains/elohim-agent/manifest.json /sdk/domains/elohim-agent/manifest.json
COPY elohim/sdk/domains/imagodei/manifest.json /sdk/domains/imagodei/manifest.json
COPY elohim/sdk/domains/infrastructure/manifest.json /sdk/domains/infrastructure/manifest.json
COPY elohim/sdk/domains/lamad/manifest.json /sdk/domains/lamad/manifest.json
COPY elohim/sdk/domains/lamad/manifest /sdk/domains/lamad/manifest
COPY elohim/sdk/domains/mishpat/manifest.json /sdk/domains/mishpat/manifest.json
COPY elohim/sdk/domains/qahal/manifest.json /sdk/domains/qahal/manifest.json
COPY elohim/sdk/domains/shefa/manifest.json /sdk/domains/shefa/manifest.json
COPY elohim/sdk/fixtures /sdk/fixtures
COPY elohim/sdk/schemas/v1/attestation /sdk/schemas/v1/attestation
COPY elohim/sdk/schemas/v1/commitments /sdk/schemas/v1/commitments
COPY elohim/sdk/schemas/v1/enums /sdk/schemas/v1/enums
COPY elohim/sdk/schemas/v1/feedback-signals /sdk/schemas/v1/feedback-signals
COPY elohim/sdk/schemas/v1/inputs /sdk/schemas/v1/inputs
COPY elohim/sdk/schemas/v1/intents /sdk/schemas/v1/intents
COPY elohim/sdk/schemas/v1/manifest /sdk/schemas/v1/manifest
COPY elohim/sdk/schemas/v1/manifest-payloads /sdk/schemas/v1/manifest-payloads
COPY elohim/sdk/schemas/v1/manifests /sdk/schemas/v1/manifests
COPY elohim/sdk/schemas/v1/objects /sdk/schemas/v1/objects
COPY elohim/sdk/schemas/v1/p2p /sdk/schemas/v1/p2p
COPY elohim/sdk/schemas/v1/views /sdk/schemas/v1/views
# holochain/dna/mishpat: same cfg(test) include_str! class — services/commitment_record.rs pins
# the Commitment entry index against the INTEGRITY zome source and dna.yaml
# ("../../../holochain/dna/mishpat/…" clamps to /holochain/dna/mishpat from /app/src/services).
# Two small in-repo files, always present in the context; edge #1434's test layer failed
# compile without them (couldn't read … No such file → the E0282 that followed was downstream).
COPY elohim/holochain/dna/mishpat/zomes/mishpat_integrity/src/lib.rs /holochain/dna/mishpat/zomes/mishpat_integrity/src/lib.rs
COPY elohim/holochain/dna/mishpat/dna.yaml /holochain/dna/mishpat/dna.yaml
# content_store integrity source: rea_commitment_record_tests.rs pins
# COMMITMENT_ENTRY to the Commitment variant's EntryTypes index with a
# cfg(test) include_str! at the same container-absolute /holochain path. Keep
# this test input out of the release builder; only check compiles that module.
COPY elohim/holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs /holochain/dna/elohim/zomes/content_store_integrity/src/lib.rs
# rakia/schemas: the T1 release-manifest schema the release_adoption::verify mirror test reads at
# runtime ("../rakia/schemas/v1/…" from /app → /rakia/schemas). The Checkout stage initialises
# the submodule under ee-bot-pat (scripts/ci/init-rakia-submodule.sh) and, on a fetch failure,
# leaves an EMPTY elohim/rakia/schemas/v1 placeholder so this COPY never fails the build — the
# mirror test then reads red honestly in the non-blocking gate instead of taking the deploy down.
COPY elohim/rakia/schemas /rakia/schemas
RUN cargo fmt --check
RUN CARGO_INCREMENTAL=0 RUSTFLAGS='--cfg getrandom_backend="custom"' cargo test --lib

# ---------------------------------------------------------------------------
# SDK feature-matrix gate (CI `--target sdk-check` only) — never on the
# default build path. Same pattern as `check`: the CI builder image carries NO
# Rust toolchain (by design — see scripts/ci/storage-quality-gate.sh), so the
# matrix runs in here. Deliberately NOT `FROM dep-sources`/`deps`: crates/elohim-sdk is its
# own workspace root whose `../elohim-views` path deps expect the
# REPO shape, not the flattened /app layout — and an independent stage keeps
# its layer cache keyed on crates/** + elohim-views alone. The script it runs
# is the SAME file the local pre-push gate runs (single source of matrix
# truth); inside this stage cargo is on PATH so the script takes its direct
# path.
FROM rust:1.100.0-slim-bookworm AS sdk-check
# libsqlite3-dev: the SDK's `native` feature links SYSTEM sqlite via
# rusqlite→libsqlite3-sys (no `bundled` feature) — present in the dev
# container, absent from slim-bookworm.
RUN apt-get update && apt-get install -y \
    nodejs \
    pkg-config \
    libssl-dev \
    build-essential \
    libsqlite3-dev \
    && rm -rf /var/lib/apt/lists/*
RUN rustup component add rustfmt clippy
WORKDIR /sdk-gate
COPY crates ./crates
COPY scripts/ci/elohim-sdk-feature-matrix.sh ./scripts/ci/elohim-sdk-feature-matrix.sh
COPY genesis/orchestrator/cargo-lint.mjs genesis/orchestrator/gate-steps.sh ./genesis/orchestrator/
RUN bash scripts/ci/elohim-sdk-feature-matrix.sh

# ═══════════════════════════════════════════════════════════════════════════
# Release build stage (the default image path: dep-sources → deps → builder → runtime).
# ═══════════════════════════════════════════════════════════════════════════
FROM deps AS builder

# Cache buster — pass --build-arg CACHE_BUST=$(git rev-parse HEAD) to invalidate
# when source changes but Docker thinks COPY layers are identical
ARG CACHE_BUST=unknown
ARG GIT_COMMIT_SHORT=unknown
ARG GIT_COMMIT_FULL=unknown
ARG BUILD_TIMESTAMP=unknown
ARG RUSTC_VERSION=unknown

# Copy actual source, migrations, and benches (every declared Cargo target
# must have its files present at manifest-parse time; missing benches/ aborts
# `cargo build` before the binary even compiles).
# Migrations must be present for diesel embed_migrations! proc macro.
# search::measure include_str!s the governed content search declarations from
# $CARGO_MANIFEST_DIR/.epr-meta/elohim/algorithms/ — their CIDs print on every answer.
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/content-lexical-index.json ./.epr-meta/elohim/algorithms/content-lexical-index.json
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/content-search-recipe.json ./.epr-meta/elohim/algorithms/content-search-recipe.json
COPY elohim/elohim-storage/migrations ./migrations
COPY elohim/elohim-storage/src ./src
COPY elohim/elohim-storage/benches ./benches
# observation::recipe include_str!s the governed lifestream recipe from
# $CARGO_MANIFEST_DIR/.epr-meta/elohim/algorithms/ (the recipe's CID is BLAKE3
# over these bytes). Without this COPY the build fails with "couldn't read
# …/observation-lifestream-recipe.json".
COPY elohim/elohim-storage/.epr-meta/elohim/algorithms/observation-lifestream-recipe.json ./.epr-meta/elohim/algorithms/observation-lifestream-recipe.json
# config/: PolicyConfig::builtin() include_str!s config/peer-policy.example.toml in
# the RELEASE lib (a node with no policy file runs under the shipped example), so
# the builder needs it as well as the check stage. Edge #1541 failed compile here.
COPY elohim/elohim-storage/config ./config

# bootstrap_manifests.rs uses include_str!("../../../sdk/schemas/v1/manifests/...")
# which resolves to /sdk/... in this WORKDIR /app layout (../../.. from
# /app/src/services/ lands at /). Copying the read elohim/sdk subtrees to /sdk satisfies that
# compile-time path. Without this, cargo build fails with "couldn't read
# bootstrap-{standing,tending}-policy.json: No such file or directory".
# elohim/sdk: only the subtrees this crate reads, at the same /sdk paths (the two types crates
# arrive from dep-sources above). The list equals cargo-build-storage's elohim/sdk sources in
# elohim/holochain/build-manifest.json, so the image closure keys only what the build and its
# tests open; genesis/orchestrator/storage-build-inputs.test.mjs refuses a drift between them.
# Evidence: genesis/docs/superpowers/specs/evidence/2026-11-25-edge-sdk-reads/README.md.
COPY elohim/sdk/domains/avodah/manifest.json /sdk/domains/avodah/manifest.json
COPY elohim/sdk/domains/elohim/manifest.json /sdk/domains/elohim/manifest.json
COPY elohim/sdk/domains/elohim-agent/manifest.json /sdk/domains/elohim-agent/manifest.json
COPY elohim/sdk/domains/imagodei/manifest.json /sdk/domains/imagodei/manifest.json
COPY elohim/sdk/domains/infrastructure/manifest.json /sdk/domains/infrastructure/manifest.json
COPY elohim/sdk/domains/lamad/manifest.json /sdk/domains/lamad/manifest.json
COPY elohim/sdk/domains/lamad/manifest /sdk/domains/lamad/manifest
COPY elohim/sdk/domains/mishpat/manifest.json /sdk/domains/mishpat/manifest.json
COPY elohim/sdk/domains/qahal/manifest.json /sdk/domains/qahal/manifest.json
COPY elohim/sdk/domains/shefa/manifest.json /sdk/domains/shefa/manifest.json
COPY elohim/sdk/fixtures /sdk/fixtures
COPY elohim/sdk/schemas/v1/attestation /sdk/schemas/v1/attestation
COPY elohim/sdk/schemas/v1/commitments /sdk/schemas/v1/commitments
COPY elohim/sdk/schemas/v1/enums /sdk/schemas/v1/enums
COPY elohim/sdk/schemas/v1/feedback-signals /sdk/schemas/v1/feedback-signals
COPY elohim/sdk/schemas/v1/inputs /sdk/schemas/v1/inputs
COPY elohim/sdk/schemas/v1/intents /sdk/schemas/v1/intents
COPY elohim/sdk/schemas/v1/manifest /sdk/schemas/v1/manifest
COPY elohim/sdk/schemas/v1/manifest-payloads /sdk/schemas/v1/manifest-payloads
COPY elohim/sdk/schemas/v1/manifests /sdk/schemas/v1/manifests
COPY elohim/sdk/schemas/v1/objects /sdk/schemas/v1/objects
COPY elohim/sdk/schemas/v1/p2p /sdk/schemas/v1/p2p
COPY elohim/sdk/schemas/v1/views /sdk/schemas/v1/views

# Build the release binary.
# CACHE_BUST is interpolated into the command so BuildKit treats it as a new layer
# when the value changes (ARG alone is insufficient for BuildKit cache invalidation).
#
# `p2p-iroh` is ALWAYS built into the image (not a cargo default feature) so the
# co-resident dual-stack (`TransportBackend::Dual`, activated at runtime via
# `ELOHIM_TRANSPORT_BACKEND=dual`) ships. Default features (`p2p`, `graph-native`)
# stay on, so the image carries both transport stacks; the runtime picks which to
# run. STORAGE_FEATURES ADDS optional cargo features on top of p2p-iroh:
#   default (empty) — p2p-iroh only (lean, no V8; suitable for all nodes)
#   ssr             — p2p-iroh + elohim-render + V8; for app-serving nodes that
#                     materialize and serve the Angular SSR bundle from the substrate
# Pass --build-arg STORAGE_FEATURES=ssr to CI/operator to produce the SSR variant
# (it becomes `--features p2p-iroh,ssr`).
ARG STORAGE_FEATURES=""
RUN echo "Building at ${CACHE_BUST}" && \
    RUSTFLAGS='--cfg getrandom_backend="custom"' \
    GIT_COMMIT_SHORT=${GIT_COMMIT_SHORT} \
    GIT_COMMIT_FULL=${GIT_COMMIT_FULL} \
    BUILD_TIMESTAMP=${BUILD_TIMESTAMP} \
    RUSTC_VERSION=${RUSTC_VERSION} \
    cargo build --release --features "p2p-iroh${STORAGE_FEATURES:+,$STORAGE_FEATURES}"

# Verify migrations are actually embedded in the binary.
# If embed_migrations! ran against an empty dir, none of our CREATE TABLE statements appear.
RUN strings target/release/elohim-storage | grep -q "CREATE TABLE content" \
    || (echo "FATAL: embed_migrations! did not pick up migrations. Binary has no schema embedded." && exit 1)

# Runtime stage
FROM debian:bookworm-slim

# Re-declare the global build arg in this stage so the selected conductor
# source image remains observable after build time. Direct locally-built
# binaries do not carry this image ENV; runtime consumers must report its
# absence as "unknown".
ARG CONDUCTOR_SOURCE_IMAGE
ENV CONDUCTOR_IMAGE_TAG=${CONDUCTOR_SOURCE_IMAGE}

WORKDIR /app

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    libssl3 \
    libsodium23 \
    curl \
    && rm -rf /var/lib/apt/lists/*

# Create non-root user
RUN useradd -m -u 1000 storage

# Create data directory
RUN mkdir -p /data && chown storage:storage /data

# Conductor data directory (lair keystore, chain state)
RUN mkdir -p /var/local/lib/holochain && chown storage:storage /var/local/lib/holochain

# Copy binary from builder
COPY --from=builder /app/target/release/elohim-storage /usr/local/bin/elohim-storage

# Holochain conductor binary — for embedded conductor mode.
# Extracted from the pinned edgenode image. Take /bin/holochain — the path the
# edgenode Dockerfile (che-devworkspaces/containers/elohim-edgenode) writes its
# freshly built fork binary to and the path its entrypoint launches — NOT
# /usr/bin/holochain. The holo-host base ships a stock `usr/bin/holochain` with
# `bin -> usr/bin` as a symlink; a COPY to /bin/holochain over that base can
# leave the base's stock binary at /usr/bin/holochain untouched, and copying
# /usr/bin/holochain from here then ships the STOCK conductor under the fork's
# pin tag. Measured 2026-08-30 (edge #1391, pin conductor-c9a6c4439293…): every
# fleet pod logged the pre-fix `access.rs:192` saturation line and the
# sys-validation spin the pinned commits remove — three source-line
# fingerprints of a 0.6.3-lineage binary without the fork's commits. When
# /bin is a plain symlink this line is byte-identical to the old one; when it
# is shadowed, this is the only line that reaches the built binary.
COPY --from=conductor-source /bin/holochain /usr/local/bin/holochain

# Set ownership
RUN chown -R storage:storage /app

USER storage

# Default ports:
# 8090 - HTTP API (blobs, import queue)
EXPOSE 8090

# Health check
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD curl -f http://localhost:8090/health || exit 1

# Run elohim-storage
ENTRYPOINT ["elohim-storage"]
CMD ["--http-port", "8090", "--storage-dir", "/data"]
