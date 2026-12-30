#!/usr/bin/env bash
# Publish the elohim-epr crate, and the addressing kernel it depends on
# (`elohim-address`, crates/elohim-address), to the internal Nexus registry (`elohim`).
# The kernel goes first: elohim-epr's registry manifest names it by version.
#
# Idempotent and 409-safe: if the version in Cargo.toml is already on the
# index, this is a no-op success — so the stage can run on every main build
# and only actually publishes when the version is bumped.
#
# The index is asked about both crates before either is published (registry-has.sh).
# If it cannot be asked, nothing is published and this exits non-zero.
#
# Auth: a Nexus npm Bearer token authenticates cross-format, so we reuse the
# CI user's npm token — bind the Jenkins `ee-nexus-npm-token` secret to
# NEXUS_NPM_TOKEN and this derives the cargo header. (The CI user must hold
# repository-view add/read on cargo-internal — role `cargo-deployer`.)
# Override path: set CARGO_REGISTRIES_ELOHIM_TOKEN directly (e.g. a User Token
# as `Basic <base64>`) and it's used verbatim.
set -euo pipefail

if [ -z "${CARGO_REGISTRIES_ELOHIM_TOKEN:-}" ] && [ -n "${NEXUS_NPM_TOKEN:-}" ]; then
  export CARGO_REGISTRIES_ELOHIM_TOKEN="Bearer ${NEXUS_NPM_TOKEN}"
fi

REPO_ROOT="${WORKSPACE:-$(git rev-parse --show-toplevel)}"
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# NEXUS_CARGO_INDEX moves only the question (tests use it); cargo publishes to its own `elohim` registry.
INDEX_BASE="${NEXUS_CARGO_INDEX:-https://nexus.ethosengine.com/repository/cargo-internal}"

# Native crates: clear the WASM getrandom flag and any sccache wrapper.
export RUSTFLAGS=""
export RUSTC_WRAPPER=""
export CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS="cargo:token"

# crate_version MANIFEST_DIR: the version in the crate's Cargo.toml
crate_version() {
  local manifest="$1/Cargo.toml" version
  version="$(grep -m1 '^version = ' "${manifest}" | sed -E 's/.*"([^"]+)".*/\1/')" || true
  [ -n "${version}" ] || { echo "ERROR: could not parse version from ${manifest}" >&2; return 1; }
  echo "${version}"
}

# on_index NAME VERSION: sets `found` to 1 or 0, or ends the script when the index cannot be asked.
# The sparse-index path is {c1}{c2}/{c3}{c4}/{name}, for names of 4 letters or more.
on_index() {
  local name="$1" version="$2" rc=0
  echo "${name} target version: ${version}"
  bash "${SCRIPT_DIR}/registry-has.sh" cargo "${name}" "${version}" "${INDEX_BASE}/${name:0:2}/${name:2:2}/${name}" || rc=$?
  case "${rc}" in
    0) found=1; echo "${name} ${version} already on the index — nothing to publish." ;;
    3) found=0 ;;
    *) echo "ERROR: could not ask the index for ${name} ${version}. Nothing was published." >&2; exit 1 ;;
  esac
}

# publish_crate NAME VERSION PACKAGE_DIR
#   PACKAGE_DIR   directory `cargo publish` runs from (its workspace root)
publish_crate() {
  local name="$1" version="$2" package_dir="$3"
  local out rc

  if [ -z "${CARGO_REGISTRIES_ELOHIM_TOKEN:-}" ]; then
    echo "ERROR: no cargo registry credential — bind ee-nexus-npm-token to NEXUS_NPM_TOKEN" >&2
    echo "       (or set CARGO_REGISTRIES_ELOHIM_TOKEN directly)." >&2
    exit 1
  fi

  set +e
  out="$(cd "${package_dir}" && cargo publish -p "${name}" --registry elohim 2>&1)"
  rc=$?
  set -e
  echo "${out}"

  if [ ${rc} -ne 0 ]; then
    # Lost a race or rebuilt the same version — treat "already published" as success.
    if echo "${out}" | grep -qiE 'already (exists|uploaded)|409|conflict'; then
      echo "${name} ${version} already present (409) — treating as success."
      return 0
    fi
    exit ${rc}
  fi
  echo "Published ${name} ${version} to the elohim registry."
}

address_version="$(crate_version "${REPO_ROOT}/crates/elohim-address")"
epr_version="$(crate_version "${REPO_ROOT}/elohim/epr")"
on_index elohim-address "${address_version}"; address_found="${found}"
on_index elohim-epr "${epr_version}"; epr_found="${found}"

if [ "${address_found}" = 0 ]; then publish_crate elohim-address "${address_version}" "${REPO_ROOT}/crates/elohim-address"; fi
if [ "${epr_found}" = 0 ]; then publish_crate elohim-epr "${epr_version}" "${REPO_ROOT}/elohim"; fi
