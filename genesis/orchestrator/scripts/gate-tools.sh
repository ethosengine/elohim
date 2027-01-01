#!/usr/bin/env bash
# The five pinned downloads a device gate needs on a machine that is no device: brit, its note
# reader, just, and the gate runner's two packages. doorway-gate-observation.sh sources this file;
# gate-worker/worker.mjs runs it as `gate-tools.sh <directory>`, which then holds bin/ and node_modules/.

# gate_tools <stage> <bin directory> <package directory>: all three exist. On failure it
# returns 1 and GATE_TOOLS_MISSING names the first tool that is absent or not the pinned bytes.
gate_tools() {
    local stage=$1 bin=$2 packages=$3 name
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
    for name in brit brit-build-ref picomatch.tgz yaml.tgz just.tgz; do
        GATE_TOOLS_MISSING=$name
        [ -f "$stage/$name" ] || return 1
    done
    GATE_TOOLS_MISSING=brit
    install -m 0755 "$stage/brit" "$stage/brit-build-ref" "$bin/" || return 1
    # The worker's root holds no CHOWN, so the archives' own owners are never restored.
    GATE_TOOLS_MISSING=just
    tar --no-same-owner -xzf "$stage/just.tgz" -C "$bin" just || return 1
    for name in picomatch yaml; do
        GATE_TOOLS_MISSING=$name
        mkdir -p "$packages/$name" || return 1
        tar --no-same-owner -xzf "$stage/$name.tgz" -C "$packages/$name" --strip-components=1 || return 1
    done
    GATE_TOOLS_MISSING=
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
    set -eu
    to=${1:?expected a directory}
    mkdir -p "$to/stage" "$to/bin" "$to/node_modules"
    gate_tools "$to/stage" "$to/bin" "$to/node_modules" || { echo "tool unavailable: $GATE_TOOLS_MISSING" >&2; exit 1; }
    rm -rf -- "$to/stage"
fi
