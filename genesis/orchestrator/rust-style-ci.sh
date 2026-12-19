#!/usr/bin/env bash
# The orchestrator runs this before it dispatches any downstream pipeline.
set -euo pipefail
style_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# Selection shadow (station CD-ci-stage-selection, first rung): around the stage's own run, one
# line says whether the declared closure would have selected it and one whether the paid result
# agrees. It decides nothing: the paid run below is this script unchanged, run as a child, and
# its exit status is returned whatever the shadow prints or returns. rust-style-ci-shadow.sh.
if [[ $# -eq 0 && "${RUST_STYLE_CI_PAID:-0}" != 1 ]]; then
  style_shadow_script="$style_root/genesis/orchestrator/rust-style-ci-shadow.sh"
  style_shadow=unmeasured
  if [[ -r "$style_shadow_script" ]]; then
    style_shadow="$(bash "$style_shadow_script" before "$style_root" "${BASH_SOURCE[0]}" || true)"
  else
    echo 'rust-style selection shadow: unmeasured (rust-style-ci-shadow.sh is missing)' >&2
  fi
  style_paid_rc=0
  RUST_STYLE_CI_PAID=1 bash "${BASH_SOURCE[0]}" || style_paid_rc=$?
  if [[ -r "$style_shadow_script" ]]; then
    bash "$style_shadow_script" after "${style_shadow:-unmeasured}" "$style_paid_rc" || true
  fi
  exit "$style_paid_rc"
fi
# A missing baseline or a tool installation failure can end the paid body
# before Node is available. Preserve that failure and report no skip.
stage_unmeasured() {
  local stage
  for stage in 'Deduplication Guard' 'Checkout' 'Rust Style Gate' 'Post-flight Health Check' 'P2P Validation (Advisory)'; do
    printf 'ci-stage-shadow stage="%s" would-run reason=observation-unavailable evidence=-\n' "$stage" || true
  done
}
if [[ $# -eq 0 && "${CI_STAGE_SHADOW:-on}" != off && -n "${BUILD_NUMBER:-}" ]]; then
  trap stage_unmeasured EXIT
fi
source "$style_root/genesis/orchestrator/rust-style-build-env.sh"
rust_style_build_environment "$style_root" || exit $?
cd "$style_root"
# `[skip rust-style shadow]` in the HEAD commit message turns the successor's shadow off for this
# build; the v1 gate runs as usual. Read here and not in the Jenkinsfile: its plan script block is
# at the CPS method-size limit (the jenkinsfile lint refused 11,152 bytes against 11,000 on
# 2026-12-05 when the check sat there). `--print-shadow` prints the setting the check step will see.
style_message="$(git log -1 --format=%B 2>/dev/null || true)"
if grep -qiF '[skip rust-style shadow]' <<<"$style_message"; then
  export RUST_STYLE_SHADOW_V2=0
  echo 'Rust style shadow disabled for this commit. The v1 gate runs as usual.' >&2
fi
if [[ "${1:-}" == --print-shadow ]]; then
  printf '%s\n' "${RUST_STYLE_SHADOW_V2:-1}"
  exit 0
fi
if [[ -n "${CHANGE_TARGET:-}" ]]; then
  style_base="refs/remotes/origin/$CHANGE_TARGET"
elif [[ "${BRANCH_NAME:-}" != dev && "${BRANCH_NAME:-}" != main ]]; then
  # Feature branches owe paydown once over their integration change, not per build.
  style_base="refs/remotes/origin/dev"
else
  # Integration jobs compare with their last accepted build. A new job without
  # that evidence must refuse; HEAD^ would bless earlier untested commits.
  style_base="${GIT_PREVIOUS_SUCCESSFUL_COMMIT:-}"
  if [[ -z "$style_base" ]]; then
    echo 'Rust style UNMEASURED: integration job needs GIT_PREVIOUS_SUCCESSFUL_COMMIT from a trusted successful build.' >&2
    exit 2
  fi
fi
# The job clones 200 commits deep. A baseline older than that is outside the clone,
# and an integration job whose baseline advances only on success could then never
# measure again (orchestrator/dev #2474 onward, 2026-11-26: the baseline was 251
# commits behind). Deepen to full history before calling the object missing; the
# comparison below walks baseline..HEAD, so the baseline alone is not enough.
if ! git rev-parse --verify --quiet "$style_base^{commit}" >/dev/null; then
  # RUST_STYLE_CI_NO_FETCH=1 is the selection shadow's base read: it calls a baseline outside
  # the clone unmeasured and leaves the fetch to the paid run.
  if [[ "${RUST_STYLE_CI_NO_FETCH:-0}" != 1 && "$(git rev-parse --is-shallow-repository 2>/dev/null)" == true ]]; then
    echo "Rust style: baseline $style_base is outside the shallow clone; fetching full history." >&2
    # No credential is bound in this stage: the forge serves this repository publicly,
    # as the build-plan stage's own unshallow fetch relies on. Bounded, so a slow link
    # ends in the refusal below and not in a hung job.
    timeout 600 git fetch --no-tags --quiet --unshallow origin || true
  fi
fi
if ! style_base="$(git rev-parse --verify "$style_base^{commit}")"; then
  echo 'Rust style UNMEASURED: trusted baseline object missing; restore integration history in the checkout.' >&2
  exit 2
fi
if [[ "$style_base" == "$(git rev-parse HEAD)" && "${GIT_PREVIOUS_SUCCESSFUL_COMMIT:-}" == "$style_base" ]]; then
  # Only a rebuild of an already accepted commit can use its parent. This is
  # never the fallback for a first build or missing history.
  style_base="$(git rev-parse --verify 'HEAD~1^{commit}')"
fi
# A discipline-method bootstrap pins a new method at HEAD that the trusted
# baseline does not pin. The checker built from HEAD then refuses to read the
# baseline's policy ("discipline method differs from this installed checker"),
# and an integration job whose baseline advances only on success can never
# advance past it (orchestrator/dev #2220 onward). The earliest first-parent
# ancestor of HEAD that already pins HEAD's method is the oldest commit the
# installed checker can measure from: measure from it and say so. Commits
# before it were measured by the checker they pinned.
style_method_of() {
  git show "$1:.epr-meta/rust-style-policy.json" 2>/dev/null \
    | python3 -c 'import json,sys
try:
    print(json.load(sys.stdin)["discipline"]["method"]["cid"])
except Exception:
    print("")' 2>/dev/null || true
}
style_head_method="$(style_method_of HEAD)"
style_base_method="$(style_method_of "$style_base")"
if [[ -n "$style_head_method" && "$style_base_method" != "$style_head_method" ]]; then
  for style_candidate in $(git rev-list --first-parent --reverse "$style_base..HEAD"); do
    if [[ "$(style_method_of "$style_candidate")" == "$style_head_method" ]]; then
      echo "Rust style baseline moved: $style_base pins discipline method ${style_base_method:-(none)}; HEAD pins $style_head_method, first pinned at $style_candidate (a method bootstrap landed between). Measuring $style_candidate..HEAD." >&2
      style_base="$style_candidate"
      break
    fi
  done
fi
if [[ "${1:-}" == --print-base ]]; then
  printf '%s\n' "$style_base"
  exit 0
fi
export CARGO_TARGET_DIR="$style_root/.rust-style-target" RUSTFLAGS="" CARGO_BUILD_JOBS=1
export RUST_STYLE_TIMING=1
export -f style_phase
# The official Rust image has no Node; the shared lint driver needs it in CI.
if ! command -v node >/dev/null 2>&1; then
  style_phase apt-update apt-get update
  style_phase node-install apt-get install -y --no-install-recommends nodejs
fi
# The official Rust image uses the minimal profile.
style_phase toolchain rustup component add rustfmt clippy
if [[ "${CI_STAGE_SHADOW:-on}" != off && -n "${BUILD_NUMBER:-}" ]]; then
  trap - EXIT
  timeout 30 node "$style_root/genesis/orchestrator/ci-stage-shadow.mjs" "$style_base" || stage_unmeasured
fi
# A supervisor supplies a read-only environment identity, public key and
# artifact store. No private key is available to a candidate checkout.
cache_driver=genesis/orchestrator/rust-style/cache.mjs
cache_key=
unset style_fixture_marker
if [[ -r /etc/elohim/rust-style/environment && -f "$cache_driver" ]] &&
   cache_dir=$(mktemp -d); then
  trap 'rm -rf -- "$cache_dir"' EXIT
  if cache_key=$(timeout 30 node "$cache_driver" restore "$cache_dir"); then
    echo "rust-style cache hit $cache_key" >&2
    style_validated_pair="$cache_dir/epr-rust-style"
    RUST_STYLE_SHADOW_V2="${RUST_STYLE_SHADOW_V2:-1}" rust_style_reach "$style_root" "$style_validated_pair" --base "$style_base" --head HEAD
    exit $?
  fi
  cache_key=$(timeout 30 node "$cache_driver" key) || cache_key=
  export style_fixture_marker="$cache_dir/fixtures-ok"
  echo 'rust-style cache miss, running full validation' >&2
else
  echo 'rust-style cache unavailable, running full validation' >&2
fi
# Warm locked dependencies separately. Cargo in the paid steps still decides
# whether missing dependencies prevent validation.
for manifest in genesis/orchestrator/rust-style/{,checks/}Cargo.toml; do
  if [[ -f "$manifest" ]]; then
    style_phase dependencies cargo fetch --locked --manifest-path "$manifest" || true
  fi
done
bash "$style_root/genesis/orchestrator/gate-steps.sh" \
  fmt -- style_phase fmt cargo fmt --manifest-path genesis/orchestrator/rust-style/Cargo.toml --check \
  ::: lint -- style_phase lint node genesis/orchestrator/cargo-lint.mjs --locked --manifest-path genesis/orchestrator/rust-style/Cargo.toml --all-targets -- -D warnings \
  ::: test -- style_phase test cargo test --locked --manifest-path genesis/orchestrator/rust-style/Cargo.toml \
  ::: checks-fmt -- style_phase checks-fmt cargo fmt --manifest-path genesis/orchestrator/rust-style/checks/Cargo.toml --check \
  ::: checks-lint -- style_phase checks-lint node genesis/orchestrator/cargo-lint.mjs --locked --manifest-path genesis/orchestrator/rust-style/checks/Cargo.toml --all-targets -- -D warnings \
  ::: checks-test -- style_phase checks-test cargo test --locked --manifest-path genesis/orchestrator/rust-style/checks/Cargo.toml \
  ::: check -- bash -c 'source "$1/genesis/orchestrator/rust-style-build-env.sh" && style_phase build cargo build --locked --manifest-path genesis/orchestrator/rust-style/Cargo.toml --bin epr-rust-style && RUST_STYLE_SHADOW_V2="${RUST_STYLE_SHADOW_V2:-1}" RUST_STYLE_SHADOW_FIXTURES="${RUST_STYLE_SHADOW_FIXTURES:-1}" rust_style_reach "$1" "$CARGO_TARGET_DIR/debug/epr-rust-style" --base "$2" --head HEAD' _ "$style_root" "$style_base"

# Only offer a complete green run with passing shadow fixtures. A missing
# offer or a publication error cannot change the verdict.
if [[ -n "$cache_key" && -f "${style_fixture_marker:-}" ]]; then
  timeout 30 node "$cache_driver" offer "$CARGO_TARGET_DIR/offer-$cache_key" "$cache_key" >&2 || true
fi
