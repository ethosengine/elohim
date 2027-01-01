#!/usr/bin/env bash
# CD-jenkins-shadow: run the doorway gate the way a device runs it, once, in a gate-only Edge build,
# and leave its unsigned receipt as ./sponsored-gate.json. Advisory: its last line says
# what happened, and there is no file when the gate did not run to a verdict. A recipe that ends with a
# code other than 0 or 1 (cargo uses 101 for a failed test and a failed download alike) is no verdict.
#
# The quality gate beside it (scripts/ci/doorway-quality-gate.sh) runs other commands over another
# tree, so it cannot name the closure a device keys. Only gate-runner.mjs can.
#
# Why a BuildKit solve. The Edge builder container (ci-builder-nix) has no Rust compiler and a
# 10 GiB ephemeral-storage limit: a toolchain and a debug build of doorway there risk evicting the
# pod, which would change the build's result. The build's own BuildKit daemon already compiles
# doorway on every run, so the gate runs there in the official Rust image. The builder hands over
# its Node and five small pinned downloads.
set -eu
unset NPM_TOKEN
say() { printf '[doorway-observation] %s\n' "$1"; }

# Inside the solve: $2 is the checkout, $3 the directory that is exported.
if [ "${1:-}" = --in-image ]; then
    src=$2 out=$3
    mkdir -p "$out"
    export PATH="/tools:$PATH" BRIT_BIN=/tools/brit BRIT_BUILD_REF_BIN=/tools/brit-build-ref
    CARGO_TARGET_POOL_ROOT=$(mktemp -d)
    export CARGO_TARGET_POOL_ROOT CARGO_TARGET_POOL_FAMILY=jenkins
    # The gate reuses, records, asks and grades nothing here. None of these is in the key.
    export JENKINS_GATE_OBSERVATION=doorway GATE_RECORD=off GATE_EVIDENCE=off GATE_CARRY_WAIT=off \
        GATE_PREFLIGHT=off GATE_READ_SHADOW=off GATE_JENKINS_SHADOW=off GATE_FENCE_SCOPE=off \
        GATE_GRADE=off GATE_READ_NARROW=off GATE_READING=off
    status=0
    (cd "$src" && node genesis/orchestrator/gate-runner.mjs --target doorway) || status=$?
    say "gate-runner exit $status"
    if [ -f "$src/sponsored-gate.json" ]; then cp -- "$src/sponsored-gate.json" "$out/"; fi
    # The build output would otherwise be committed to a layer nobody reads.
    rm -rf -- "$CARGO_TARGET_POOL_ROOT"
    exit 0
fi

# [edge:gate-only:doorway]: this gate is all the build does, so its outcome is the build's. Early
# warning only: no landing reads it. No receipt is a failure too, never a quiet green.
if [ "${1:-}" = --verdict ]; then
    rm -f sponsored-gate.json
    status=0
    timeout -k 30 45m bash "${BASH_SOURCE[0]}" || status=$?
    if [ ! -f sponsored-gate.json ]; then
        say "NO VERDICT (exit $status). Read the gate lines above: a failed cargo test ends this way, and so does a gate that never ran."
        exit 2
    fi
    if grep -q '"result":"SUCCESS"' sponsored-gate.json; then
        say 'GREEN. Advice only: the landing still owes its own gate.'
        exit 0
    fi
    say 'RED: the doorway gate failed.'
    exit 1
fi

none() { say "no observation: $1"; exit 0; }
rm -f sponsored-gate.json
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
stage="${WORKSPACE_TMP:-$PWD@tmp}/doorway-observation"
rm -rf -- "$stage"
mkdir -p "$stage/context/tools" "$stage/context/node_modules" "$stage/out" || none 'STAGE_UNWRITABLE'
trap 'rm -rf -- "$stage"' EXIT

# fetch <file> <sha256> <url>: the file exists under its name only with the pinned bytes.
fetch() {
    curl -fsSL --retry 2 --max-time 120 -o "$stage/$1.part" "$3" 2>/dev/null || return 0
    if printf '%s  %s\n' "$2" "$stage/$1.part" | sha256sum -c - >/dev/null 2>&1; then
        mv -- "$stage/$1.part" "$stage/$1"
    fi
}
# brit, picomatch and yaml are the pins of scripts/ci/runner-gate-keys.sh; a test holds them equal.
fetch brit 56ddb375aac34f6a3b1a7040538cac03b3dfb4a126b4b2a0c6acd9f6a61d441b \
    https://github.com/ethosengine/brit/releases/download/brit-build-041c42cc567e/brit &
fetch brit-build-ref 79c1bb59b56ca07669fcc717e22570c7c40315ff208c3d9192ba26c5a4eda632 \
    https://github.com/ethosengine/brit/releases/download/brit-build-041c42cc567e/brit-build-ref &
fetch picomatch.tgz 515b5ab666558ed9a117483a310892aede54a68dd78f2d8db6604513e578571c \
    https://registry.npmjs.org/picomatch/-/picomatch-4.0.4.tgz &
fetch yaml.tgz 9539805d7447def2bed5c5b4acacc283362c5e80abc5d93472b2f35f0cbf85ad \
    https://registry.npmjs.org/yaml/-/yaml-2.8.3.tgz &
fetch just.tgz 4a5cc2f53e6f0f8c59092a6cc38291eb729d46a7dd95d3ae582008881b84931d \
    https://github.com/casey/just/releases/download/1.58.0/just-1.58.0-x86_64-unknown-linux-musl.tar.gz &
wait
tools="$stage/context/tools"
for name in brit brit-build-ref picomatch.tgz yaml.tgz just.tgz; do
    [ -f "$stage/$name" ] || none "TOOL_UNAVAILABLE ($name)"
done
install -m 0755 "$stage/brit" "$stage/brit-build-ref" "$tools/" || none 'TOOL_UNAVAILABLE (brit)'
tar -xzf "$stage/just.tgz" -C "$tools" just || none 'TOOL_UNAVAILABLE (just)'
for package in picomatch yaml; do
    mkdir -p "$stage/context/node_modules/$package"
    tar -xzf "$stage/$package.tgz" -C "$stage/context/node_modules/$package" --strip-components=1 \
        || none "TOOL_UNAVAILABLE ($package)"
done
# `node` on PATH can be a wrapper; process.execPath is the program itself.
node=$(node -p 'typeof require("node:path").matchesGlob === "function" ? process.execPath : ""' 2>/dev/null) || node=
[ -n "$node" ] || none 'NODE_INCOMPATIBLE'
install -m 0755 "$node" "$tools/node" || none 'NODE_INCOMPATIBLE'

# The commit and what it adds to dev, as objects: no workspace file and no Git configuration of this
# checkout. The gate's Rust style check compares with the merge base of origin/dev, which a pull
# request checkout does not hold. The forge serves this repository publicly, so no credential is used.
# A submodule can be private, so a pin that moved on dev must not be followed.
repo="$stage/context/src"
git fetch -q --no-tags --recurse-submodules=no https://github.com/ethosengine/elohim.git \
    +refs/heads/dev:refs/doorway-observation/dev || none 'DEV_UNAVAILABLE'
base=$(git merge-base refs/doorway-observation/dev HEAD) || none 'BASE_UNAVAILABLE'
depth=$(( $(git rev-list --count "$base..HEAD") + 1 ))
{ git init -q "$repo" \
    && git -C "$repo" fetch -q --depth "$depth" --no-tags "file://$PWD" HEAD \
    && git -C "$repo" update-ref --no-deref HEAD FETCH_HEAD \
    && git -C "$repo" update-ref refs/remotes/origin/dev "$base"; } || none 'SOURCE_UNAVAILABLE'

status=0
buildctl --addr unix:///run/buildkit/buildkitd.sock build \
    --frontend dockerfile.v0 \
    --local "context=$stage/context" \
    --local "dockerfile=$here" \
    --opt filename=doorway-gate-observation.Dockerfile \
    --opt "build-arg:BRANCH_NAME=${BRANCH_NAME:-}" \
    --opt "build-arg:BUILD_NUMBER=${BUILD_NUMBER:-}" \
    --output "type=local,dest=$stage/out" \
    --progress plain || status=$?
[ "$status" = 0 ] || none "SOLVE_FAILED (exit $status)"
[ -f "$stage/out/sponsored-gate.json" ] || none 'NO_VERDICT (see the gate lines above)'
install -m 0644 "$stage/out/sponsored-gate.json" sponsored-gate.json || none 'RECEIPT_UNWRITABLE'
say 'receipt written'
