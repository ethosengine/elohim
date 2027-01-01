#!/usr/bin/env bash
# Jenkins writes structured fallback artifacts from the exit status and one reason.
# `--tools <timestamp>` runs first, in the builder container: it hands that container's Node and
# the name of the pod's machine to the Rust container, whose own Node is too old for the reader.
# The reading itself runs in the Rust container, because a gate key holds `rustc -vV`.
set -eu
unset NPM_TOKEN
tools="${WORKSPACE_TMP:-$PWD@tmp}/runner-gate-tools"
if [ "${1:-}" = --tools ]; then
    rm -rf -- "$tools"
    mkdir -p "$tools/bin"
    printf '%s\n' "${EDGE_RUNNER_NODE:-}" > "$tools/runner-node"
    cp -- "$(command -v node)" "$tools/bin/node"
    printf '%s\n' "${2:?expected invocation timestamp}" > "$tools/prepared"
    exit 0
fi
export GATE_INPUTS_STATE=
out=runner-gate-keys
# This directory belongs exclusively to the shadow stage. Its cleanup runs
# within the same coreutils timeout as collection.
# This shell is root, and Jenkins writes its index beside these files as another user. Every report
# is born writable for it, so a killed run leaves nothing it cannot replace. The tools are not.
tool_umask=$(umask)
umask 000
rm -rf -- "$out"
mkdir -p "$out"
printf '%s\n' "${1:?expected invocation timestamp}" > "$out/collection-id"

# keep <file> <sha256>: the file exists under its name only with the pinned bytes.
keep() {
    if printf '%s  %s\n' "$2" "$tools/$1.part" | sha256sum -c - >/dev/null 2>&1; then
        mv -- "$tools/$1.part" "$tools/$1"
    fi
}
# fetch <file> <sha256> <url>
fetch() {
    curl -fsSL --max-time 15 -o "$tools/$1.part" "$3" 2>/dev/null || return 0
    keep "$1" "$2"
}
node_can_read() {
    "$1" -e 'process.exit(typeof require("node:path").matchesGlob === "function" ? 0 : 1)' >/dev/null 2>&1
}

# Only this build's own hand-over counts. Without one, the tools on PATH are used, as on a device.
prepared=
if [ -r "$tools/prepared" ]; then
    read -r prepared < "$tools/prepared" || true
fi
if [ "$prepared" = "$1" ]; then
    umask "$tool_umask"
    read -r EDGE_RUNNER_NODE < "$tools/runner-node" || true
    export EDGE_RUNNER_NODE
    node_can_read "$tools/bin/node" || rm -f -- "$tools/bin/node"
    # The published build of the brit commit in its name, and the reader's two packages at
    # versions pnpm-lock.yaml holds. A missing one shows in the reading as its own reason.
    fetch brit 56ddb375aac34f6a3b1a7040538cac03b3dfb4a126b4b2a0c6acd9f6a61d441b \
        https://github.com/ethosengine/brit/releases/download/brit-build-041c42cc567e/brit &
    fetch picomatch.tgz 515b5ab666558ed9a117483a310892aede54a68dd78f2d8db6604513e578571c \
        https://registry.npmjs.org/picomatch/-/picomatch-4.0.4.tgz &
    fetch yaml.tgz 9539805d7447def2bed5c5b4acacc283362c5e80abc5d93472b2f35f0cbf85ad \
        https://registry.npmjs.org/yaml/-/yaml-2.8.3.tgz &
    wait
    # The eprfs key needs a native epr, and no build publishes one a pod can read without a
    # credential. Whoever supplies one names its path in this container and its sha256. Without
    # both, the reading says EVALUATOR_UNAVAILABLE.
    if [ -n "${RUNNER_GATE_EPR:-}" ] && cp -- "$RUNNER_GATE_EPR" "$tools/epr.part" 2>/dev/null; then
        keep epr "${RUNNER_GATE_EPR_SHA256:-}"
    fi
    for native in brit epr; do
        [ -f "$tools/$native" ] || continue
        chmod 0755 "$tools/$native"
        mv -- "$tools/$native" "$tools/bin/$native"
    done
    # Named outright, so no other brit or epr can answer in their place.
    export BRIT_BIN="$tools/bin/brit" EPR_BIN="$tools/bin/epr" PATH="$tools/bin:$PATH"
    # The orchestrator's checkout installs no packages; these two leave again with the script.
    if [ ! -e node_modules ]; then
        trap 'rm -rf -- node_modules' EXIT
        for package in picomatch yaml; do
            [ -f "$tools/$package.tgz" ] || continue
            mkdir -p "node_modules/$package"
            tar -xzf "$tools/$package.tgz" -C "node_modules/$package" --strip-components=1
        done
    fi
    umask 000
fi
printf '%s\n' "${EDGE_RUNNER_NODE:-}" > "$out/runner-node.txt"
if ! command -v node >/dev/null; then
    reason='NODE_UNAVAILABLE (CommandNotFound)'
elif ! node_can_read node; then
    reason='NODE_INCOMPATIBLE (Error)'
# A startup error can contain environment values. Jenkins archives fixed reason codes.
elif node genesis/orchestrator/scripts/runner-gate-keys.mjs "$GIT_COMMIT_FULL" "$out" >/dev/null 2>&1; then
    exit 0
else
    reason='COLLECTOR_EXIT (Error)'
fi
printf '%s\n' "$reason" > "$out/collector-error.txt"
exit 1
