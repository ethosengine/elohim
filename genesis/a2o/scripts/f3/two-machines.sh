#!/usr/bin/env bash
# One half of the landing-queue partition rehearsal, on throwaway repositories. Two machines each
# run one role; the text files in <dir>/out are carried between them by hand.
#
#   scripts/f3/two-machines.sh <dir> <a|b> <command> [args]
#
# `up` starts this role's box and `down` ends it; every other command runs inside it (see the list
# in two-machines.mts). The box is one process table for the whole role, because the peer daemon
# must outlive a command. It ends by itself after F3_LIMIT_S seconds (2400), and with it every
# process it holds. This script never signals a process.
#
# Needs EPR_BIN, EPR_SHA256 and BRIT_DIR (holding brit and brit-build-ref), node_modules installed
# in this checkout, and on PATH node, just, git, python3, cc and rustup with the toolchain the gate
# pins. F3_BOX is bwrap (the default) or podman; role a must use bwrap, since a kills its own
# processes. Neither downloads anything.
#
# Inside the box: <dir> is the only writable path. /usr, the tools, the toolchain folder and this
# checkout are read-only, and nothing else of the host is there: no home, no /run, no .git.
set -euo pipefail
[ $# -ge 3 ] || { sed -n '2,19s/^# \{0,1\}//p' "$0"; exit 2; }
mkdir -p "$1"
dir=$(cd "$1" && pwd -P) role=$2 command=$3
shift 3
a2o=$(cd "$(dirname "$0")/../.." && pwd -P)
root=$(cd "$a2o/../.." && pwd -P)
fail() { echo "two-machines: $*" >&2; exit 2; }
alive() { [ -e "$dir/box.pid" ] && kill -0 "$(cat "$dir/box.pid")" 2>/dev/null && [ ! -e "$dir/ended" ]; }

if [ "$command" != up ]; then
  alive || fail "no box is running for $dir; start it with: up"
  case $command in init | import) # The box sees only <dir>, so a named file is copied in.
    [ $# = 0 ] || { cp -- "$1" "$dir/in/" && set -- "$(basename "$1")"; } ;;
  esac
  request=$(mktemp "$dir/queue/XXXXXX")
  printf '%s\0' "$command" "$@" > "$request"
  mv "$request" "$request.ask"
  while [ ! -e "$request.code" ]; do
    alive || fail "the box ended; see $dir/box.log"
    sleep 0.2
  done
  cat "$request.out"
  exit "$(cat "$request.code")"
fi

case $role in a | b) ;; *) fail "the role is a or b" ;; esac
box=${F3_BOX:-bwrap} limit=${F3_LIMIT_S:-2400}
[ "$role$box" != apodman ] || fail "role a kills its own processes and runs only in bwrap"
! alive || fail "a box is already running for $dir"
[ -e "$dir/role" ] || [ -z "$(ls -A "$dir")" ] || fail "$dir is not empty"
[ "$(cat "$dir/role" 2>/dev/null || echo "$role")" = "$role" ] || fail "$dir belongs to the other role"
[ -d "$a2o/node_modules" ] || fail "install node_modules in $root first"
up=$dir
while [ "$up" != / ]; do
  [ ! -e "$up/.git" ] || fail "$dir is inside a repository"
  up=$(dirname "$up")
done
echo "$EPR_SHA256  $EPR_BIN" | sha256sum -c --quiet || fail "epr is not the one EPR_SHA256 names"
mkdir -p "$dir"/{home,tmp,queue,in,out,empty,root}
echo "$role" > "$dir/role"
rm -f "$dir/ended"

# Everything the box may read, at its own path.
see=(/usr "$root" "$(readlink -f "$EPR_BIN")" "$(cd "$BRIT_DIR" && pwd -P)")
path=$(cd "$BRIT_DIR" && pwd -P)
for tool in node just git python3 cc rustup; do
  at=$(dirname "$(readlink -f "$(command -v $tool)")") || fail "no $tool on PATH"
  path+=:$at
  case $at in /usr/* | /nix/store/*) ;; *) see+=("$at") ;; esac
done
rustup=${RUSTUP_HOME:-$HOME/.rustup}
for more in /nix/store "$rustup" /etc/alternatives /etc/ssl /etc/pki /etc/ca-certificates; do
  [ ! -e "$more" ] || see+=("$more")
done
vars=(PATH="$path:/usr/bin:/bin" LANG=C.UTF-8 TMPDIR="$dir/tmp" HOME="$dir/home"
  XDG_CONFIG_HOME="$dir/home/config" XDG_DATA_HOME="$dir/home/data" XDG_STATE_HOME="$dir/home/state"
  XDG_CACHE_HOME="$dir/home/cache" XDG_RUNTIME_DIR="$dir/home/run" EPR_BIN="$(readlink -f "$EPR_BIN")"
  EPR_SHA256="$EPR_SHA256" RUSTUP_HOME="$rustup" EPR_PEER_RELAYS="${EPR_PEER_RELAYS:-https://relay.alpha.elohim.host}"
  F3_DIR="$dir" F3_ROLE="$role" F3_BOX="$box" F3_LIMIT_S="$limit"
  F3_COMMIT="$(git -C "$root" rev-parse HEAD)")
# Bash is first in podman, to reap what the fixture orphans. In bwrap, bwrap does that.
run=(bash -c '"$@"; exit $?' f3-box node --import tsx scripts/f3/two-machines.mts)

args=()
if [ "$box" = bwrap ]; then
  for p in "${see[@]}"; do args+=(--ro-bind "$p" "$p"); done
  for p in bin sbin lib lib64; do
    [ ! -L "/$p" ] || args+=(--symlink "$(readlink "/$p")" "/$p")
  done
  for p in resolv.conf hosts passwd group; do args+=(--ro-bind "$(readlink -f "/etc/$p")" "/etc/$p"); done
  [ ! -d "$root/.git" ] || args+=(--ro-bind "$dir/empty" "$root/.git")
  args+=(--clearenv)
  for v in "${vars[@]}"; do args+=(--setenv "${v%%=*}" "${v#*=}"); done
  start=(timeout -k 10 "$limit" bwrap "${args[@]}" --bind "$dir" "$dir" --dev /dev --proc /proc
    --remount-ro / --unshare-pid --unshare-ipc --die-with-parent --new-session
    --chdir "$a2o" "${run[@]}")
else
  mkdir -p "$dir"/root/{etc,proc,dev,sys,run,tmp} "$dir/root$dir"
  for p in bin sbin lib lib64; do
    [ ! -L "/$p" ] || ln -sfn "$(readlink "/$p")" "$dir/root/$p"
  done
  for p in "${see[@]}"; do
    # Made here, so podman does not make them as another user and <dir> can be deleted plainly.
    if [ -d "$p" ]; then mkdir -p "$dir/root$p"; else mkdir -p "$dir/root${p%/*}" && : > "$dir/root$p"; fi
    args+=(-v "$p:$p:ro")
  done
  [ ! -d "$root/.git" ] || args+=(-v "$dir/empty:$root/.git:ro")
  for v in "${vars[@]}"; do args+=(-e "$v"); done
  start=(podman run --rm --timeout "$limit" --read-only --read-only-tmpfs=false --network=pasta
    --userns=keep-id --cap-drop=all --security-opt=no-new-privileges --security-opt=label=disable
    "${args[@]}" -v "$dir:$dir" -w "$a2o" --rootfs "$dir/root" "${run[@]}")
fi
setsid bash -c 'dir=$1; shift; "$@"; echo "box ended: $?"; : > "$dir/ended"' _ "$dir" "${start[@]}" \
  > "$dir/box.log" 2>&1 < /dev/null &
echo $! > "$dir/box.pid"
until grep -q '^ready' "$dir/box.log"; do
  alive || { cat "$dir/box.log" >&2; fail "the box did not start"; }
  sleep 0.2
done
echo "box: $box, role $role, everything under $dir, ends by itself after $limit s"
