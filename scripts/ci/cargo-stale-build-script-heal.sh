#!/usr/bin/env bash
# cargo-stale-build-script-heal.sh — run a cargo build once; when it fails ONLY because
# cargo could not execute cached build scripts ("could not execute process
# `<target>/<profile>/build/<crate>-<hash>/build-script-build` (never executed)" caused by
# "No such file or directory (os error 2)"), remove that stale state and retry ONCE.
#
# Usage: cargo-stale-build-script-heal.sh <log-file> <command> [args...]
#   CARGO_TARGET_DIR  absolute path of the persistent target directory (required for a heal)
#
# Why (backlog ci-sweettest-target-cache-outlives-nix-shell, elohim-holochain/dev
# #1544-#1562): the DNA sweettest stage keeps its cargo target on a PVC
# (/cargo-target) while /nix/store is fresh in every pod, and the flake re-locks
# holonix to its branch tip on every run. A build script compiled under one glibc
# keeps its ELF interpreter path; when the toolchain moves, cargo still reads the
# binary as fresh (its fingerprint does not cover the dynamic linker), and the
# kernel answers execve with ENOENT because the interpreter is gone. A build
# script whose file is truly missing gives the same error.
#
# Heals only when EVERY "failed to run custom build command" block carries, inside
# that block, the never-executed signature and "No such file or directory", and the
# only other error line is the nextest wrapper's "command `…` exited with code N".
# Then it removes, and nothing else:
#   - each named crate's <profile>/build/<crate>-<hash> directories and its
#     <profile>/.fingerprint/<crate>-<hash> directories (exact crate name, 16-hex hash);
#   - when a named build script EXISTS but its ELF interpreter does not, every
#     regular executable under <profile>/build/*/ and <profile>/deps/ whose
#     interpreter is also absent, with its exact fingerprint.
# Containment: the target is resolved once with realpath and refused when it is `/`,
# the repository root or a parent of it; the profile, its build/ and .fingerprint/
# must not be symlinks; each entry's resolved parent must be the resolved build/,
# .fingerprint/ or deps/ directory; sweeps never follow a symlink.
#
# Exits: cargo's code when no heal applies; a removal that fails stops the heal with
# cargo's first code and no retry; otherwise the retry's code. A failed tee is a
# helper failure: never exit 0 on it (74 when cargo itself succeeded). 64 is usage.
# Runs with bash + coreutils + grep/sed/awk/find; readelf is used when present (it is,
# inside the nix dev shell) and its absence is printed.
set -uo pipefail

TAG='[cargo-heal]'

if [ "$#" -lt 2 ]; then
  echo "${TAG} usage: $0 <log-file> <command> [args...]" >&2
  exit 64
fi
LOG="$1"
shift
CMD=("$@")
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd -P)"

run_once() { # $1 = tee mode: "" (truncate) or "-a" (append); returns cargo's code
  # shellcheck disable=SC2086 # $1 is a tee flag or empty, by construction
  "${CMD[@]}" 2>&1 | tee $1 "$LOG"
  local st=("${PIPESTATUS[@]}")
  if [ "${st[1]}" -ne 0 ]; then
    echo "${TAG} writing ${LOG} failed (tee exit ${st[1]}); cargo exited ${st[0]}."
    [ "${st[0]}" -ne 0 ] && exit "${st[0]}"
    exit 74
  fi
  return "${st[0]}"
}

run_once ""
RC=$?
[ "$RC" -eq 0 ] && exit 0

# ---- classify, block by block ----------------------------------------------------------
# OK <dir>    a build-script block that is exactly the never-executed ENOENT signature
# BAD <line>  a build-script block that is anything else (the script ran and failed, …)
# OTHER <l>   an error line outside those blocks that is not the nextest wrapper's summary
CLASS="$(awk '
  function close_block() {
    if (inb) {
      if (nsig == 1 && enoent) print "OK\t" sig; else print "BAD\t" head
      inb = 0
    }
  }
  /^error: failed to run custom build command for `[^`]+`$/ {
    close_block(); inb = 1; nsig = 0; enoent = 0; sig = ""; head = $0; next
  }
  /^error/ {
    close_block()
    if ($0 ~ /^error: command `.*` exited with code [0-9]+$/) next
    print "OTHER\t" $0; next
  }
  /^warning: build failed/ { close_block(); next }
  inb && /could not execute process `[^`]+\/build-script-build` \(never executed\)/ {
    nsig++; s = $0
    sub(/.*could not execute process `/, "", s); sub(/\/build-script-build` \(never executed\).*$/, "", s)
    sig = s; next
  }
  inb && /No such file or directory \(os error 2\)/ { enoent = 1; next }
  END { close_block() }
' "$LOG")"

grep -q '^OK' <<<"$CLASS" || exit "$RC"
if grep -qv '^OK' <<<"$CLASS"; then
  echo "${TAG} not healing: the log has failures besides cached build scripts that never executed:"
  grep -v '^OK' <<<"$CLASS" | cut -f2- | head -5 | sed "s/^/${TAG}   /"
  exit "$RC"
fi

# ---- containment ------------------------------------------------------------------------
T="${CARGO_TARGET_DIR:-}"
case "$T" in
  /*) ;;
  *) echo "${TAG} not healing: CARGO_TARGET_DIR is not an absolute path ('${T}')"; exit "$RC" ;;
esac
T="${T%/}"
RT="$(realpath -e -- "${T:-/}" 2>/dev/null)" || RT=""
if [ -z "$RT" ] || [ ! -d "$RT" ]; then
  echo "${TAG} not healing: CARGO_TARGET_DIR ${T} does not resolve to a directory"; exit "$RC"
fi
if [ "$RT" = "/" ] || [ "$RT" = "$REPO_ROOT" ] || [[ "$REPO_ROOT" == "$RT"/* ]]; then
  echo "${TAG} not healing: CARGO_TARGET_DIR ${T} resolves to ${RT}, which is / or holds the repository"; exit "$RC"
fi

REL_RE='^(([A-Za-z0-9_-]+/){1,2})build/([A-Za-z0-9_-]+)-([0-9a-f]{16})$'
NAMED=()   # "<profile>\t<crate>\t<dirname>"
while IFS= read -r dir; do
  rel=""
  for root in "$T" "$RT"; do
    [[ "$dir" == "$root"/* ]] && { rel="${dir#"$root"/}"; break; }
  done
  if [ -z "$rel" ] || [[ "$rel" == *..* ]] || ! [[ "$rel" =~ $REL_RE ]]; then
    echo "${TAG} not healing: ${dir} is not a build-script directory under ${T}"; exit "$RC"
  fi
  NAMED+=("${BASH_REMATCH[1]%/}"$'\t'"${BASH_REMATCH[3]}"$'\t'"${rel##*/}")
done < <(grep '^OK' <<<"$CLASS" | cut -f2- | sort -u)

# Every profile a diagnostic names: no symlink at the profile, build/ or .fingerprint/.
PROFILES=()
for n in "${NAMED[@]}"; do
  p="${n%%$'\t'*}"
  [[ " ${PROFILES[*]-} " == *" ${p} "* ]] && continue
  PROFILES+=("$p")
  probe="$RT"
  checks=()
  for part in ${p//\// }; do probe="${probe}/${part}"; checks+=("$probe"); done
  checks+=("${RT}/${p}/build" "${RT}/${p}/.fingerprint")
  for c in "${checks[@]}"; do
    if [ -L "$c" ]; then
      echo "${TAG} not healing: ${c} is a symlink"; exit "$RC"
    fi
  done
done

resolved_parent_is() { # $1 entry, $2 directory it must sit in (both absolute)
  local parent
  parent="$(realpath -e -- "$(dirname -- "$1")" 2>/dev/null)" || return 1
  [ "$parent" = "$(realpath -e -- "$2" 2>/dev/null)" ]
}

REMOVED=()
remove() { # $1 entry, $2 directory it must sit in; a failed removal stops the heal
  [ -e "$1" ] || [ -L "$1" ] || return 0
  if ! resolved_parent_is "$1" "$2"; then
    echo "${TAG} skipped ${1}: it does not resolve inside ${2}"; return 0
  fi
  if ! rm -rf --one-file-system -- "$1"; then
    echo "${TAG} could not remove ${1}; not retrying (cargo exited ${RC})."
    exit "$RC"
  fi
  REMOVED+=("${1#"$RT"/}")
}

interp_of() { # prints the ELF interpreter of $1, or nothing
  readelf -l "$1" 2>/dev/null | sed -n 's/.*Requesting program interpreter: \(.*\)\]$/\1/p' | head -1
}
HAVE_READELF=1
command -v readelf >/dev/null 2>&1 || HAVE_READELF=0

SWEEP_PROFILES=()
for n in "${NAMED[@]}"; do
  IFS=$'\t' read -r p crate dname <<<"$n"
  prof="${RT}/${p}"
  bin="${prof}/build/${dname}/build-script-build"
  if [ ! -e "$bin" ]; then
    echo "${TAG} ${crate}: ${p}/build/${dname}/build-script-build is missing while cargo's fingerprint says it is built."
  elif [ "$HAVE_READELF" -eq 1 ] && interp="$(interp_of "$bin")" && [ -n "$interp" ] && [ ! -e "$interp" ]; then
    echo "${TAG} ${crate}: ${p}/build/${dname}/build-script-build exists but its ELF interpreter ${interp} is not in this shell; it was linked under another toolchain."
    [[ " ${SWEEP_PROFILES[*]-} " == *" ${p} "* ]] || SWEEP_PROFILES+=("$p")
  else
    echo "${TAG} ${crate}: ${p}/build/${dname}/build-script-build could not be executed (No such file or directory)."
  fi
  for sub in build .fingerprint; do
    while IFS= read -r d; do
      base="${d##*/}"
      [[ "$base" =~ ^(.+)-[0-9a-f]{16}$ ]] && [ "${BASH_REMATCH[1]}" = "$crate" ] && remove "$d" "${prof}/${sub}"
    done < <(find -P "${prof}/${sub}" -xdev -mindepth 1 -maxdepth 1 -name "${crate}-*" 2>/dev/null)
  done
done

# The interpreter case: the cache was linked by a toolchain this shell lacks. Remove exactly
# the regular executables whose interpreter is absent, with their exact fingerprints.
for p in "${SWEEP_PROFILES[@]}"; do
  prof="${RT}/${p}"
  if [ -L "${prof}/deps" ]; then
    echo "${TAG} skipped the deps sweep: ${prof}/deps is a symlink"
  fi
  while IFS= read -r f; do
    [ -x "$f" ] || continue
    case "${f##*/}" in *.*) continue ;; esac
    interp="$(interp_of "$f")"
    [ -n "$interp" ] && [ ! -e "$interp" ] || continue
    if [ "${f##*/}" = "build-script-build" ]; then unit="${f%/build-script-build}"; in="${prof}/build"; else unit="$f"; in="${prof}/deps"; fi
    base="${unit##*/}"
    [[ "$base" =~ ^.+-[0-9a-f]{16}$ ]] || continue
    remove "$unit" "$in"
    remove "${prof}/.fingerprint/${base}" "${prof}/.fingerprint"
  done < <(
    find -P "${prof}/build" -xdev -mindepth 2 -maxdepth 2 -type f -name build-script-build 2>/dev/null
    [ -L "${prof}/deps" ] || find -P "${prof}/deps" -xdev -mindepth 1 -maxdepth 1 -type f 2>/dev/null
  )
done
if [ "${#SWEEP_PROFILES[@]}" -eq 0 ] && [ "$HAVE_READELF" -eq 0 ]; then
  echo "${TAG} readelf is not on PATH: removing only the named crates."
fi

echo "${TAG} removed ${#REMOVED[@]} stale path(s) under ${RT} so cargo rebuilds them:"
for i in "${!REMOVED[@]}"; do
  [ "$i" -lt 40 ] || { echo "${TAG}   … and $(( ${#REMOVED[@]} - 40 )) more"; break; }
  echo "${TAG}   ${REMOVED[$i]}"
done
echo "${TAG} retrying once: ${CMD[*]}"

run_once "-a"
RC2=$?
if [ "$RC2" -eq 0 ]; then
  echo "${TAG} the retry succeeded after removing the stale build-script state."
else
  echo "${TAG} the retry failed too (exit ${RC2}); not retrying again."
fi
exit "$RC2"
