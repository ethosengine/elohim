#!/usr/bin/env bash
# Build-context floor shared by the local and CI Rust-style wrappers.
# Never trust an inherited cache selection.
unset style_validated_pair

# Keep measurements off the checker's report channel. Preserve even signal exits.
style_phase() {
  local phase="$1" start="${EPOCHREALTIME:-}" rc=0
  shift
  "$@" || rc=$?
  if [[ "${RUST_STYLE_TIMING:-}" == 1 ]]; then
    printf 'rust-style-time phase=%s rc=%s start=%s end=%s\n' "$phase" "$rc" "$start" "${EPOCHREALTIME:-}" >&2 || true
  fi
  return "$rc"
}

rust_style_build_environment() {
  local style_repo_root="$1"
  local style_checker_root="$style_repo_root/genesis/orchestrator/rust-style"
  local style_config_root="$style_checker_root"
  local style_legacy_config
  local style_nested_config

  while true; do
    style_legacy_config="$style_config_root/.cargo/config"
    if [[ -e "$style_legacy_config" || -L "$style_legacy_config" ]]; then
      echo "Rust style UNMEASURED: legacy Cargo configuration is not an inventoried input: $style_legacy_config; remove it or migrate it to the reviewed config.toml." >&2
      return 2
    fi
    if [[ "$style_config_root" != "$style_repo_root" ]]; then
      style_nested_config="$style_config_root/.cargo/config.toml"
      if [[ -e "$style_nested_config" || -L "$style_nested_config" ]]; then
        echo "Rust style UNMEASURED: Cargo configuration below the repository root is not an inventoried input: $style_nested_config; only $style_repo_root/.cargo/config.toml is allowed." >&2
        return 2
      fi
    fi
    [[ "$style_config_root" == "$style_repo_root" ]] && break
    style_config_root="$(dirname "$style_config_root")"
  done

  if ! cd "$style_repo_root"; then
    echo "Rust style UNMEASURED: cannot enter repository root before invoking Cargo: $style_repo_root" >&2
    return 2
  fi

  export CARGO_BUILD_RUSTC=rustc
  export CARGO_BUILD_RUSTC_WRAPPER=
  export CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER=
  export RUSTC_WRAPPER=
  export RUSTC_WORKSPACE_WRAPPER=
  export CARGO_REGISTRY_GLOBAL_CREDENTIAL_PROVIDERS=cargo:token
  # Repository precedent: genesis/agentic/compute/Dockerfile.source declares this
  # non-secret sentinel for an endpoint that serves reads anonymously while
  # advertising auth-required metadata.
  if [[ ! -v CARGO_REGISTRIES_ELOHIM_TOKEN ]]; then
    export CARGO_REGISTRIES_ELOHIM_TOKEN=anonymous
  fi
}

# Build and run the separate successor under a single process-group deadline.
rust_style_prepare() {
  local style_root="$1" style_binary="$2" style_rc=0 style_log
  shift 2
  style_log=$(mktemp) || return 2
  local budget=120
  if [[ "${RUST_STYLE_TRIAL:-0}" == 1 && "${1:-}" == --paired ]]; then budget=900; fi
  timeout --kill-after=1s "$((budget - 1))s" bash -c '
    root="$1" binary="$2"; shift 2
    if [[ "${1:-}" == --paired ]]; then
      shift
      cargo build --quiet --locked --manifest-path "$root/genesis/orchestrator/rust-style/Cargo.toml" --bin epr-rust-style || exit 2
      cargo build --quiet --locked --manifest-path "$root/genesis/orchestrator/rust-style/checks/Cargo.toml" --bin epr-rust-style-checks || exit 2
      set -- --against "$binary" --against-checks "${binary}-checks" "$@"
    fi
    if [[ "${1:-}" == --validated-pair ]]; then
      shift
      exec "${binary}-v2" --root "$root" "$@"
    fi
    cargo build --quiet --locked --manifest-path "$root/genesis/orchestrator/rust-style/shadow/Cargo.toml" --bin epr-rust-style-v2 || exit 2
    if [[ "${1:-}" == --export-method || "${1:-}" == --method-cid ]]; then
      exec "${binary}-v2" "$@"
    elif [[ "${RUST_STYLE_SHADOW_FIXTURES:-0}" == 1 ]]; then
      check_rc=0
      "${binary}-v2" --root "$root" "$@" || check_rc=$?
      if ((check_rc <= 1)); then
        RUST_STYLE_SHADOW_BIN="${binary}-v2" cargo test --quiet --locked --manifest-path "$root/genesis/orchestrator/rust-style/Cargo.toml" --test reach -- --include-ignored >&2 || exit 2
        if [[ -n "${style_fixture_marker:-}" ]]; then touch "$style_fixture_marker" || true; fi
      fi
      exit "$check_rc"
    else
      exec "${binary}-v2" --root "$root" "$@"
    fi
  ' _ "$style_root" "$style_binary" "$@" 2>"$style_log" || style_rc=$?
  if grep -q "shadow timed out after 120s" "$style_log"; then
    echo "[rust-style-shadow] oracle timed out after 120s; v1 remains authoritative" >&2
    style_rc=124
  elif [[ "$style_rc" == 124 || "$style_rc" == 137 ]]; then
    echo "[rust-style-shadow] timed out after ${budget}s; v1 remains authoritative" >&2
    style_rc=124
  else
    cat "$style_log" >&2
  fi
  rm -f -- "$style_log"
  return "$style_rc"
}

# A shadow disagreement is reported for review while the installed v1 checker decides the gate.
rust_style_check_with_shadow() {
  local style_root="$1" style_binary="$2" style_rc=0
  shift 2
  style_phase scan "$style_binary" --root "$style_root" "$@" || style_rc=$?
  if [[ "${RUST_STYLE_SHADOW_V2:-0}" == 1 ]]; then
    local -a style_shadow_args=()
    local -a style_pair_arg=()
    if [[ "${style_validated_pair:-}" == "$style_binary" ]]; then style_pair_arg+=(--validated-pair); fi
    local style_arg
    for style_arg in "$@"; do
      [[ "$style_arg" == --json ]] || style_shadow_args+=("$style_arg")
    done
    if style_phase shadow rust_style_prepare "$style_root" "$style_binary" "${style_pair_arg[@]}" --against "$style_binary" "${style_shadow_args[@]}" >/dev/null; then
      :
    elif [[ $? != 1 && $? != 124 ]]; then
      echo '[rust-style-shadow] parity unconfirmed; v1 remains authoritative' >&2
    fi
  fi
  return "$style_rc"
}

# Preserve the addressed scanner's report and shadow protocol. Reach requires
# both verdicts. Non-reach operations (including prospective stdin) stay v1.
rust_style_reach() {
  local root="$1" binary="$2" arg
  shift 2
  local -a checks=()
  for arg in "$@"; do
    case "$arg" in
      --help|--export-discipline|--stdin|--path) "$binary" --root "$root" "$@"; return $? ;;
      --json) ;; # stdout belongs to v1. Companion diagnostics go to stderr.
      *) checks+=("$arg") ;;
    esac
  done
  local primary=0 extra=0
  rust_style_check_with_shadow "$root" "$binary" "$@" || primary=$?
  if (( primary > 1 )); then return "$primary"; fi
  if [[ "${style_validated_pair:-}" != "$binary" ]]; then
    style_phase checks-build cargo build --quiet --locked --manifest-path "$root/genesis/orchestrator/rust-style/checks/Cargo.toml" --bin epr-rust-style-checks || return 2
  fi
  style_phase checks-scan "${binary}-checks" --root "$root" "${checks[@]}" || extra=$?
  if (( extra > primary )); then return "$extra"; fi
  return "$primary"
}
