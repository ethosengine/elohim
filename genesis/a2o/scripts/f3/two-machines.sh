#!/usr/bin/env bash
# One half of the landing-queue partition rehearsal, on throwaway repositories. Two machines each
# run one role; the text files in <dir>/out are carried between them by hand.
#
#   scripts/f3/two-machines.sh <dir> <a|b> <command> [args]
#
# `up` makes <dir> (it must not exist yet) and starts this role's box; `down` ends the box and
# returns once it is gone. After that, `up` on the same <dir> resumes. Every other command runs
# inside the box (see the list in two-machines.mts). The box is one process table for the whole
# role, because the peer daemon must outlive a command. It ends by itself after F3_LIMIT_S seconds
# (60 to 7200, default 2400), and with it every process it holds. This script signals no process
# and deletes nothing.
#
# Needs EPR_BIN, EPR_SHA256 and BRIT_DIR (holding brit and brit-build-ref), node_modules installed
# in this checkout, and on PATH the tools of the loop below, with the Rust toolchain the gate pins.
# F3_BOX is bwrap (the default) or podman; role a must use bwrap, since a kills its own processes.
# Neither downloads anything.
#
# Files in the box: <dir> is the only writable path. Read-only are /usr, the tools, the Rust
# toolchains and the parts of this checkout listed below. Nothing else of the host is there: no
# home, no /run, no .git, no .eprfs.
# Network in the box: open in both kinds, so the daemon can reach the relay; nothing limits it to
# the relay. bwrap has this host's own network, so services on its loopback and its abstract
# sockets can be reached. podman has a network of its own, so this host's loopback cannot; the
# LAN and the internet can. As root, podman has no pasta and uses its bridge.
set -euo pipefail
[ $# -ge 3 ] || { sed -n '2,25s/^# \{0,1\}//p' "$0"; exit 2; }
fail() { echo "two-machines: $*" >&2; exit 2; }
parent=$(cd "$(dirname "$1")" 2>/dev/null && pwd -P) || fail "there is no directory to hold $1"
[ "$parent" != / ] || fail "$1 is directly under /"
dir=$parent/$(basename "$1") role=$2 command=$3
shift 3
a2o=$(cd "$(dirname "$0")/../.." && pwd -P)
root=$(cd "$a2o/../.." && pwd -P)
# Each `up` makes its own box folder: <dir>/box-1, box-2 and so on. The last is the current one.
boxes=$({ find "$dir" -maxdepth 1 -name 'box-*' 2>/dev/null || true; } | wc -l) now=$dir/box-$boxes
alive() { [ -e "$now/pid" ] && kill -0 "$(cat "$now/pid")" 2>/dev/null && [ ! -e "$now/ended" ]; }

# What this script writes to must be yours and no link, or a write could land outside <dir>.
private() {
  local me bad
  me=$(id -u)
  [ ! -L "$dir" ] && [ "$(stat -c '%u %a %F' "$dir")" = "$me 700 directory" ] ||
    fail "$dir is not a directory of yours with mode 700"
  bad=$(find "$dir" -maxdepth 1 \( -type l -o ! -user "$me" \)
    [ ! -d "$now" ] || find "$now" -path "$now/root" -prune -o \( -type l -o ! -user "$me" \) -print)
  [ -z "$bad" ] || fail "a link, or not yours: $bad"
  [ "$(cat "$dir/role" 2>/dev/null)" = "$role" ] || fail "$dir was not made for role $role"
}

if [ "$command" != up ]; then
  [ -e "$dir" ] || fail "there is no $dir; start with: up"
  private
  alive || fail "no box is running for $dir; start it with: up"
  case $command in init | import) # The box sees only <dir>, so a named file is copied in.
    if [ $# != 0 ]; then
      cp -- "$1" "$now/in/"
      set -- "$(basename "$1")"
    fi ;;
  esac
  request=$(mktemp "$now/queue/XXXXXX")
  printf '%s\0' "$command" "$@" > "$request"
  mv "$request" "$request.ask"
  while [ ! -e "$request.code" ]; do
    alive || [ -e "$request.code" ] || fail "the box ended; see $now/log"
    sleep 0.2
  done
  cat "$request.out"
  code=$(cat "$request.code")
  while [ "$command$code" = down0 ] && alive; do sleep 0.2; done
  exit "$code"
fi

box=${F3_BOX:-bwrap} limit=${F3_LIMIT_S:-2400}
case $role in a | b) ;; *) fail "the role is a or b" ;; esac
case $box in bwrap | podman) ;; *) fail "F3_BOX is bwrap or podman" ;; esac
[ "$role$box" != apodman ] || fail "role a kills its own processes and runs only in bwrap"
[[ $limit =~ ^[1-9][0-9]{1,3}$ ]] && [ "$limit" -ge 60 ] && [ "$limit" -le 7200 ] ||
  fail "F3_LIMIT_S is a whole number of seconds from 60 to 7200"
[ -d "$a2o/node_modules" ] || fail "install node_modules in $root first"
up=$dir
while [ "$up" != / ]; do
  up=$(dirname "$up")
  [ ! -e "$up/.git" ] || fail "$dir is inside a repository"
done
echo "$EPR_SHA256  $EPR_BIN" | sha256sum -c --quiet || fail "epr is not the one EPR_SHA256 names"

# What the box may read: a path of this host, and where it is in the box.
from=() at=()
see() { [ ! -e "$1" ] || { from+=("$1"); at+=("${2:-$1}"); }; }
see /usr
for p in node_modules .husky .claude/{epr-meta,hooks,scripts} genesis/{agentic,orchestrator} \
  .ci-ignore .gitmodules .epr-meta/elohim/algorithms/recall-contract.json \
  genesis/a2o/{node_modules,package.json,scripts,steps,tsconfig.json}; do
  see "$root/$p"
done
see "$(readlink -f "$EPR_BIN")"
path=$(cd "$BRIT_DIR" && pwd -P)
see "$path"
for tool in node just git python3 cc rustup rustc cargo; do
  link=$(command -v $tool) || fail "no $tool on PATH"
  file=$(readlink -f "$link")
  case $file in
    /usr/* | /nix/store/*) path+=:$(dirname "$file") ;;
    *) path+=:$(dirname "$link") && see "$file" "$link" ;; # This one file, not its whole folder.
  esac
done
rustup=${RUSTUP_HOME:-$HOME/.rustup}
for p in "$rustup"/{toolchains,settings.toml} /nix/store /etc/alternatives /etc/ssl /etc/pki \
  /etc/ca-certificates; do
  see "$p"
done

if [ -e "$dir" ] || [ -L "$dir" ]; then
  private
  ! alive || fail "a box is already running for $dir"
else
  mkdir -m 700 "$dir"
  echo "$role" > "$dir/role"
fi
mkdir -p "$dir"/{home,tmp,out}
now=$dir/box-$((boxes + 1))
mkdir "$now" "$now"/{queue,in,root}

vars=(PATH="$path:/usr/bin:/bin" LANG=C.UTF-8 TMPDIR="$dir/tmp" HOME="$dir/home"
  XDG_CONFIG_HOME="$dir/home/config" XDG_DATA_HOME="$dir/home/data" XDG_STATE_HOME="$dir/home/state"
  XDG_CACHE_HOME="$dir/home/cache" XDG_RUNTIME_DIR="$dir/home/run" EPR_BIN="$(readlink -f "$EPR_BIN")"
  EPR_SHA256="$EPR_SHA256" RUSTUP_HOME="$rustup"
  EPR_PEER_RELAYS="${EPR_PEER_RELAYS:-https://relay.alpha.elohim.host}"
  F3_DIR="$dir" F3_NOW="$now" F3_ROLE="$role" F3_BOX="$box"
  F3_COMMIT="$(git -C "$root" rev-parse HEAD)")
# Bash is first in podman, to reap what the fixture orphans. In bwrap, bwrap does that.
run=(bash -c '"$@"; exit $?' f3-box node --import tsx scripts/f3/two-machines.mts)

args=()
if [ "$box" = bwrap ]; then
  for i in "${!from[@]}"; do args+=(--ro-bind "${from[i]}" "${at[i]}"); done
  for p in bin sbin lib lib64; do
    [ ! -L "/$p" ] || args+=(--symlink "$(readlink "/$p")" "/$p")
  done
  for p in resolv.conf hosts passwd group; do args+=(--ro-bind "$(readlink -f "/etc/$p")" "/etc/$p"); done
  args+=(--clearenv)
  for v in "${vars[@]}"; do args+=(--setenv "${v%%=*}" "${v#*=}"); done
  start=(timeout -k 10 "$limit" bwrap "${args[@]}" --bind "$dir" "$dir" --dev /dev --proc /proc
    --remount-ro / --unshare-pid --unshare-ipc --die-with-parent --new-session
    --chdir "$a2o" "${run[@]}")
else
  mkdir -p "$now"/root/{etc,proc,dev,sys,run,tmp} "$now/root$dir"
  for p in bin sbin lib lib64; do
    [ ! -L "/$p" ] || ln -s "$(readlink "/$p")" "$now/root/$p"
  done
  for i in "${!from[@]}"; do
    # Made here, so podman does not make them as another user and <dir> can be deleted plainly.
    to=$now/root${at[i]}
    if [ -d "${from[i]}" ]; then mkdir -p "$to"; else mkdir -p "${to%/*}" && : > "$to"; fi
    args+=(-v "${from[i]}:${at[i]}:ro")
  done
  for v in "${vars[@]}"; do args+=(-e "$v"); done
  net=(--network=pasta --userns=keep-id)
  [ "$(id -u)" != 0 ] || net=(--network=bridge)
  start=(podman run --rm --timeout "$limit" --read-only --read-only-tmpfs=false "${net[@]}"
    --cap-drop=all --security-opt=no-new-privileges --security-opt=label=disable
    "${args[@]}" -v "$dir:$dir" -w "$a2o" --rootfs "$now/root" "${run[@]}")
fi
setsid bash -c 'now=$1; shift; "$@"; echo "box ended: $?"; : > "$now/ended"' _ "$now" "${start[@]}" \
  > "$now/log" 2>&1 < /dev/null &
echo $! > "$now/pid"
until grep -q '^ready' "$now/log"; do
  alive || { cat "$now/log" >&2; fail "the box did not start"; }
  sleep 0.2
done
echo "box: $box, role $role, everything under $dir, ends by itself after $limit s"
