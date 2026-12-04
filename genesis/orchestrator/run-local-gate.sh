#!/usr/bin/env bash
# Typed local gate executor. Arguments come only from validated build manifests.
set -euo pipefail

repo_root="$1"
project_name="$2"
project_dir="$3"
kind="$4"
recipe="$5"
workspace="${6:-}"
target_dir="${7:-}"
profile="${8:-dev}"
# `${9-...}` (unset-only), NOT `${9:-...}` (unset-or-EMPTY). `rustflags: ""` is
# the single most common declaration in the manifests — it is how a native crate
# clears the ambient WASM `--cfg getrandom_backend="custom"`. With `:-` the empty
# string collapsed to __inherit__, RUSTFLAGS was left alone, and every native gate
# died at link time with `undefined symbol: __getrandom_v03_custom`.
rustflags="${9-__inherit__}"
slot_wait_result="${10:-${GATE_SLOT_WAIT_RESULT:-}}"
runner_slot_lock="${11:-${GATE_SLOT_LOCK_PATH:-}}"

if [[ -n "$workspace" && -n "$target_dir" ]]; then
  echo "gate $project_name: cargo workspace and targetDir are mutually exclusive" >&2
  exit 2
fi

if [[ -n "$workspace" ]]; then
  # Use the cargo-pool's own family/slot functions. Do not infer a workspace by
  # walking Cargo.toml: storage and crates/* have deliberate explicit keys.
  source "$repo_root/genesis/agentic/bin/pool-lib.sh"
  family="$(detect_family "$repo_root")"
  target_dir="$(slot_path "$family" "$workspace" "$profile")"
fi

# Precedence: the declared rustflags and the cleared wrapper are set first and `run.cargo.env`
# after, so a key the env declares (RUSTFLAGS, RUSTC_WRAPPER, …) wins, as it did before the
# preflight moved below both. run-local-gate.test.mjs holds that order.
if [[ "$rustflags" != "__inherit__" ]]; then
  export RUSTFLAGS="$rustflags"
fi
export RUSTC_WRAPPER=""
export GIT_CEILING_DIRECTORIES="/tmp:/var/tmp${GIT_CEILING_DIRECTORIES:+:$GIT_CEILING_DIRECTORIES}"

# The declared cargo env and toolchain pin come before anything below runs cargo: the slot
# preflight's `cargo metadata` must not let the rustup default or a committed
# rust-toolchain.toml choose its toolchain. The pool slot above is resolved first, so a
# declared env cannot move it.
# Manifest-declared `run.cargo.env`, serialized as JSON by gate-runner.mjs into ONE
# variable rather than added to the positional contract (which is fixed at four cargo
# args and depended on by every caller). This is where a project declares its own
# resource cap — CARGO_BUILD_JOBS / RUST_TEST_THREADS — so a heavy crate's gate peaks
# below the workspace RAM guard's shed line instead of being killed at 80%.
if [[ -n "${GATE_CARGO_ENV:-}" && "${GATE_CARGO_ENV}" != "{}" ]]; then
  gate_cargo_exports="$(node <<'NODE'
const map = JSON.parse(process.env.GATE_CARGO_ENV || "{}");
const SQ = String.fromCharCode(39);
const shellQuote = (value) => SQ + String(value).split(SQ).join(SQ + "\\" + SQ + SQ) + SQ;
for (const [key, value] of Object.entries(map)) {
  if (!/^[A-Z][A-Za-z0-9_]*$/.test(key)) {
    console.error("gate: refusing malformed cargo.env key: " + key);
    process.exit(2);
  }
  console.log("export " + key + "=" + shellQuote(value));
}
NODE
  )"
  eval "$gate_cargo_exports"
  while IFS= read -r line; do
    [[ -n "$line" ]] && echo "  [$project_name] cargo env: ${line#export }"
  done <<< "$gate_cargo_exports"
  unset GATE_CARGO_ENV
fi

# A declared RUSTUP_TOOLCHAIN that is not installed must refuse, not fall back to the default.
if [[ -n "${RUSTUP_TOOLCHAIN:-}" ]]; then
  if ! rustup toolchain list 2>/dev/null | awk '{print $1}' | grep -Eqx "${RUSTUP_TOOLCHAIN}(-.*)?"; then
    echo "gate $project_name: pinned Rust toolchain '$RUSTUP_TOOLCHAIN' is not installed; run: rustup toolchain install $RUSTUP_TOOLCHAIN" >&2
    exit 2
  fi
  echo "  [$project_name] rust toolchain: $RUSTUP_TOOLCHAIN"
fi

if [[ -n "$target_dir" ]]; then
  [[ "$target_dir" = /* ]] || target_dir="$repo_root/$target_dir"
  backing="$(readlink -m "$target_dir")"
  expected_slot_lock="${backing}.gate.lock"
  if [[ -z "$runner_slot_lock" || "$(readlink -m "$runner_slot_lock")" != "$expected_slot_lock" ]]; then
    echo "gate $project_name: runner did not name the cargo slot lock $expected_slot_lock" >&2
    exit 2
  fi
  # A busy inode proves only that somebody owns it. The tap's token additionally proves, from
  # /proc, the holder pid/start, its open descriptor and its supervised ancestry to this recipe.
  gate_tap="$repo_root/genesis/orchestrator/gate-tap.mjs"
  if [[ ! -f "$gate_tap" ]]; then
    gate_tap="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/gate-tap.mjs"
  fi
  if ! node "$gate_tap" --verify-slot-owner "$expected_slot_lock" "$backing/.gate.holder"; then
    echo "gate $project_name: runner did not prove ownership of cargo slot lock $expected_slot_lock" >&2
    exit 2
  fi
  mkdir -p "$backing"
  export CARGO_TARGET_DIR="$target_dir"
  echo "  [$project_name] cargo target: $CARGO_TARGET_DIR"
  # One slot, many checkouts: cargo keys workspace members by their path RELATIVE to the
  # workspace root and judges freshness by source mtime, so a second worktree whose files are
  # older than the slot's last build silently reuses the FIRST worktree's compiled crates (a
  # gate once passed on a deleted worktree's test binary, 2026-09-26). When the slot changes
  # checkout, forget this workspace's own crates only — third-party deps stay cached.
  owner_file="$backing/.gate-owner"
  owner="$(readlink -m "$repo_root")"
  # An unmarked slot predates this guard: its owner is unknown, so it is treated as foreign once.
  previous="$(cat "$owner_file" 2>/dev/null || echo 'an unknown checkout')"
  if [[ "$previous" != "$owner" ]]; then
    # A non-Rust consumer can build a declared native workspace (the renderer's
    # epr). Invalidate that workspace's members, not the consumer directory.
    cargo_dir="$repo_root/$project_dir"
    if [[ -n "$workspace" && -f "$repo_root/$workspace/Cargo.toml" ]]; then
      cargo_dir="$repo_root/$workspace"
    fi
    if [[ ! -f "$cargo_dir/Cargo.toml" ]]; then
      # No manifest where the runner looks (manifest-hygiene's recipe builds a manifest under
      # elohim/holochain/tests with dir "."; a candidate can delete or move one), so no crate can
      # be named. There is no path that stamps a new owner without invalidating: forget every
      # fingerprint in the slot, for every profile, third-party crates too.
      dropped=0
      for fp in "$backing"/*/.fingerprint/* "$backing"/*/build/*/*/fingerprint; do
        [[ -e "$fp" ]] || continue
        rm -rf "$fp"
        dropped=$((dropped + 1))
      done
      echo "  [$project_name] slot last built by $previous; no Cargo.toml at $cargo_dir to name its crates, so the whole slot was invalidated: forgot $dropped fingerprint(s)"
    else
      # An enumeration that cannot be trusted never stamps the new owner: forgetting nothing and
      # stamping would let this checkout reuse the previous one's compiled crates, the false green
      # this guard exists for. The owner stays unchanged, so the next run tries again.
      # The source is wrong (exit 2, a red for the closure): the manifest lists no package, or a
      # name outside cargo's alphabet.
      refuse_source() {
        echo "gate $project_name: the cargo workspace at $cargo_dir cannot be enumerated for the slot preflight: $1; the slot owner is unchanged and nothing ran. Cure: $2" >&2
        exit 2
      }
      # The environment failed (exit 73, the not-run convention gate-runner.mjs shares with a busy
      # slot: no evidence, verdict or cycle is recorded). Every failure not shown to be the
      # source's lands here: a blocked gate with no verdict is safe, a false red is recorded
      # evidence. The reason rides on the slot-wait result file gate-runner reads back.
      refuse_environment() {
        local line="gate $project_name: BLOCKED (environment): the local crates of $cargo_dir could not be enumerated to forget them: $1; the slot owner is unchanged and no verdict is recorded. Cure: $2"
        echo "$line" >&2
        if [[ -n "$slot_wait_result" ]]; then
          printf 'blocked\t%s\n' "$(printf '%s' "$1" | tr '\t\n' '  ')" >> "$slot_wait_result" 2>/dev/null || true
        fi
        exit 73
      }
      # -I -S: no working-directory or script-directory import path, no PYTHON* environment, no
      # user site and no site initialisation, so nothing in the cargo directory can shadow json.
      if ! python3 -I -S -c 'import json, sys' </dev/null >/dev/null 2>&1; then
        refuse_environment "python3 -I -S could not start or import json" \
          "install python3 (3.4 or newer) on PATH and check that \`python3 -I -S -c 'import json'\` succeeds"
      fi
      metadata_err="$(mktemp)"
      if ! metadata="$(cd "$cargo_dir" && cargo metadata --no-deps --format-version 1 2>"$metadata_err")"; then
        cause="$(head -c 300 "$metadata_err" | tr '\n' ' ')"
        rm -f "$metadata_err"
        # cargo's message alone cannot tell a broken manifest from a missing toolchain component or
        # an unreachable registry, so this is the environment class.
        refuse_environment "cargo metadata --no-deps failed (${cause:-no message})" \
          "run \`cargo metadata --no-deps\` in $cargo_dir and repair what it reports"
      fi
      rm -f "$metadata_err"
      if ! members="$(printf '%s' "$metadata" | python3 -I -S -c 'import json,sys; print("\n".join(p["name"] for p in json.load(sys.stdin)["packages"]))')"; then
        refuse_environment "the member filter (python3 -I -S) failed on cargo's output" \
          "check that \`cargo metadata --no-deps --format-version 1\` in $cargo_dir prints JSON with a packages list"
      fi
      # A Cargo.toml always names at least one package: a package manifest is one, and a virtual
      # workspace that lists none builds nothing a gate could test.
      [[ -n "$members" ]] || refuse_source "cargo metadata listed no packages" \
        "a gate's cargo directory must hold at least one package; check $cargo_dir/Cargo.toml"
      while IFS= read -r name; do
        # Each name becomes a path component below; only cargo's ASCII name alphabet is accepted.
        [[ "$name" =~ ^[A-Za-z0-9_-]+$ ]] || refuse_source "malformed package name '${name:0:80}'" \
          "package names in $cargo_dir must use only ASCII letters, digits, - and _"
      done <<< "$members"
      dropped=0
      while IFS= read -r name; do
        # Cargo <1.100 keeps <profile>/.fingerprint/<pkg>-<hash>; 1.100's build-dir layout keeps
        # <profile>/build/<pkg>/<hash>/fingerprint. Forget both so a toolchain move keeps the guard.
        for fp in "$backing"/*/.fingerprint/"$name"-* "$backing"/*/build/"$name"/*/fingerprint; do
          [[ -e "$fp" ]] || continue
          rm -rf "$fp"
          dropped=$((dropped + 1))
        done
      done <<< "$members"
      echo "  [$project_name] slot last built by $previous; forgot $dropped local-crate fingerprint(s)"
    fi
  fi
  printf '%s' "$owner" > "$owner_file"
fi


case "$kind" in
  just)
    exec just --justfile "$repo_root/$project_dir/justfile" \
      --working-directory "$repo_root/$project_dir" "$recipe"
    ;;
  root-just)
    exec just --justfile "$repo_root/justfile" \
      --working-directory "$repo_root" "$recipe"
    ;;
  *)
    echo "gate $project_name: unsupported run kind '$kind'" >&2
    exit 2
    ;;
esac
