#!/usr/bin/env bash
# From nothing to the app running in your browser, in one command.
#
#   curl -fsSL https://raw.githubusercontent.com/ethosengine/elohim/dev/setup.sh | bash
#   ./setup.sh              the same, from inside a clone
#   ./setup.sh --no-start   prepare everything, start nothing
#   ./setup.sh --check      say what is missing, change nothing
#
# It never uses sudo and never edits your shell profile. A missing Node is downloaded from
# nodejs.org, checked against the published SHA-256, and kept in its own directory
# (~/.local/share/elohim/tools). To undo the setup, delete that directory and the clone.
#
# The page shows live content read from the public alpha network. No account is needed.
# Rust is not needed here: without the WASM cache module the app uses its TypeScript version.
set -euo pipefail

REPO_URL="${ELOHIM_REPO_URL:-https://github.com/ethosengine/elohim.git}"
CLONE_DIR="${ELOHIM_DIR:-$PWD/elohim}"
TOOLS="${XDG_DATA_HOME:-$HOME/.local/share}/elohim/tools"
PORT=4200
URL="http://localhost:$PORT/"
# Built before the app can start; the dev server resolves them from their dist directories.
PACKAGES=(
  "@elohim/storage-client:elohim/sdk/storage-client-ts"
  "elohim-core:app/elohim-elements/elohim-core"
  "elohim-imagodei:app/elohim-elements/elohim-imagodei"
  "elohim-qahal:app/elohim-elements/elohim-qahal"
)

say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
note() { printf '  %s\n' "$*"; }
die() {
  printf '\nsetup stopped: %s\n' "$1" >&2
  shift
  local line
  for line in "$@"; do printf '  %s\n' "$line" >&2; done
  exit 1
}

# Runs a step quietly and shows its output only when it fails.
quietly() {
  local what=$1 log t0=$SECONDS
  shift
  log="$(mktemp)"
  printf '  %s ... ' "$what"
  # stdin is closed because under `curl | bash` it is the rest of this script.
  if "$@" >"$log" 2>&1 </dev/null; then
    printf 'done (%ss)\n' "$((SECONDS - t0))"
    rm -f "$log"
  else
    printf 'failed\n\n'
    tail -n 30 "$log" >&2
    die "$what failed" "The full output is in $log"
  fi
}

need_basics() {
  local missing=() tool
  for tool in git curl tar sha256sum; do
    command -v "$tool" >/dev/null || missing+=("$tool")
  done
  [ ${#missing[@]} -eq 0 ] && return 0
  die "this machine is missing: ${missing[*]}" \
    "On Ubuntu or Debian: sudo apt install git curl tar coreutils" "Then run this again."
}

inside_clone() { [ -f pnpm-workspace.yaml ] && [ -d app/elohim-app ]; }

# The root package.json asks for 24.15 or later; stay in the 24 line that .nvmrc pins.
node_is_ready() {
  local v
  v="$(node --version 2>/dev/null)" || return 1
  v="${v#v}"
  [ "${v%%.*}" = 24 ] && [ "$(cut -d. -f2 <<<"$v")" -ge 15 ]
}

get_node() {
  local version arch name tmp
  version="$(tr -d 'v[:space:]' <.nvmrc)"
  case "$(uname -s)-$(uname -m)" in
    Linux-x86_64) arch=linux-x64 ;;
    Linux-aarch64) arch=linux-arm64 ;;
    *) die "no automatic Node install for $(uname -s) $(uname -m)" \
      "Install Node $version from https://nodejs.org and run this again." ;;
  esac
  name="node-v$version-$arch"
  if [ ! -x "$TOOLS/$name/bin/node" ]; then
    mkdir -p "$TOOLS"
    tmp="$(mktemp -d "$TOOLS/.download.XXXXXX")"
    quietly "Downloading Node $version" \
      curl -fsSL -o "$tmp/$name.tar.gz" "https://nodejs.org/dist/v$version/$name.tar.gz"
    quietly "Downloading its checksums" \
      curl -fsSL -o "$tmp/SHASUMS256.txt" "https://nodejs.org/dist/v$version/SHASUMS256.txt"
    if ! (cd "$tmp" && grep " $name.tar.gz\$" SHASUMS256.txt | sha256sum -c --status -); then
      rm -rf "$tmp"
      die "the Node download does not match its published checksum" \
        "Nothing was installed. Try again, and report it if it happens twice."
    fi
    tar -xzf "$tmp/$name.tar.gz" -C "$tmp"
    mv "$tmp/$name" "$TOOLS/$name"
    rm -rf "$tmp"
  fi
  export PATH="$TOOLS/$name/bin:$PATH"
}

# pnpm at the version package.json pins, through the corepack that ships with Node 24.
get_pnpm() {
  export COREPACK_ENABLE_DOWNLOAD_PROMPT=0
  command -v corepack >/dev/null || die "Node is here but corepack is not" \
    "Install corepack (npm install -g corepack) and run this again."
  mkdir -p "$TOOLS/bin"
  corepack enable --install-directory "$TOOLS/bin" pnpm </dev/null
  export PATH="$TOOLS/bin:$PATH"
}

build_package() {
  local name=${1%%:*} dir=${1#*:}
  if [ -d "$dir/dist" ] && [ -z "$(find "$dir/src" "$dir/package.json" -newer "$dir/dist" -print -quit)" ]; then
    note "$name is already built"
    return
  fi
  quietly "Building $name" pnpm --filter "$name" run build
  touch "$dir/dist"
}

# The commit hook reads the project's formatting rules with it. Ubuntu usually has it already.
can_commit() { python3 -c 'import yaml' 2>/dev/null; }
commit_note() {
  can_commit || note "Before your first commit: sudo apt install python3-yaml (the commit check needs it)."
}

port_in_use() { (exec 3<>"/dev/tcp/127.0.0.1/$PORT") 2>/dev/null; }

check_only() {
  need_basics
  note "git, curl, tar: ready"
  if inside_clone; then note "source: ready (this clone)"; else note "source: would be cloned to $CLONE_DIR"; fi
  if node_is_ready; then
    note "Node: ready ($(node --version))"
  elif compgen -G "$TOOLS/node-v24.*/bin/node" >/dev/null; then
    note "Node: ready (this script's own copy in $TOOLS)"
  else
    note "Node: $(node --version 2>/dev/null || echo none) here; the right one would go in $TOOLS"
  fi
  if inside_clone && [ -d node_modules ]; then note "packages: present"; else note "packages: would be installed"; fi
  if can_commit; then note "python3-yaml, for commits: ready"; else commit_note; fi
  if port_in_use; then note "port $PORT: in use"; else note "port $PORT: free"; fi
}

start_app() {
  port_in_use && die "port $PORT is already in use" \
    "If the app is already running, open $URL" "Otherwise stop the program using it and run this again."
  say "Starting the app. The first start takes about a minute."
  note "It will be at $URL   Stop it with Ctrl-C."
  (
    until curl -fsS -m 5 -o /dev/null "$URL" 2>/dev/null; do sleep 2; done
    say "Ready: $URL"
    note "Change a file under app/elohim-app/src and the page follows."
    note "To share a change, see \"Contributing\" in README.md."
    if [ -t 1 ] && [ -n "${DISPLAY:-}${WAYLAND_DISPLAY:-}" ] && command -v xdg-open >/dev/null; then
      xdg-open "$URL" >/dev/null 2>&1 || true
    fi
  ) &
  watcher=$!
  trap 'kill "$watcher" 2>/dev/null || true' EXIT
  # Only this machine can reach it; without --host the dev server answers the whole network.
  pnpm --filter elohim-app run start:alpha --host 127.0.0.1 </dev/null
}

main() {
  local start=yes brought_node=no arg
  for arg in "$@"; do
    case "$arg" in
      --no-start) start=no ;;
      --check) check_only; return ;;
      -h | --help) echo "usage: setup.sh [--check | --no-start]"; return ;;
      *) die "unknown option: $arg" "usage: setup.sh [--check | --no-start]" ;;
    esac
  done

  need_basics
  say "1 of 4  Source"
  if ! inside_clone; then
    [ -e "$CLONE_DIR" ] || quietly "Cloning the repository" git clone "$REPO_URL" "$CLONE_DIR"
    cd "$CLONE_DIR"
    inside_clone || die "$CLONE_DIR exists and is not a clone of elohim" \
      "Set ELOHIM_DIR to another place and run this again."
  fi
  note "in $PWD"

  say "2 of 4  Tools"
  if ! node_is_ready; then
    get_node
    brought_node=yes
  fi
  get_pnpm
  note "Node $(node --version), pnpm $(pnpm --version 2>/dev/null </dev/null)"

  say "3 of 4  Packages"
  # pnpm drops the whole .npmrc, with only a warning, when ${NPM_TOKEN} is unset, as it is for every
  # newcomer. That loses the hoisting the app needs: without it esbuild and the geojson types are missing.
  export npm_config_shamefully_hoist=true
  quietly "Installing from npmjs.org" pnpm install --frozen-lockfile

  say "4 of 4  Shared parts of the app"
  for arg in "${PACKAGES[@]}"; do build_package "$arg"; done
  quietly "Fetching fonts" bash app/elohim-app/scripts/fetch-fonts.sh
  quietly "Building the service worker" pnpm --filter elohim-app run build:sw

  say "Set up in ${SECONDS}s."
  if [ "$brought_node" = yes ]; then
    note "To use the same Node and pnpm in your own terminal:"
    note "export PATH=\"$TOOLS/bin:$(dirname "$(command -v node)"):\$PATH\""
  fi
  commit_note
  if [ "$start" = yes ]; then start_app; else note "Start the app with: cd $PWD && ./setup.sh"; fi
}

main "$@"
