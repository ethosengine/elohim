#!/usr/bin/env bash
# cargo-stale-build-script-heal.sh — run a cargo build once; when it fails ONLY because
# cargo could not execute a cached build script ("could not execute process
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
# What it removes, and nothing else:
#   - each named crate's release/build/<crate>-<hash> directories and its
#     release/.fingerprint/<crate>-<hash> directories (exact crate name, 16-hex hash);
#   - when a named build script EXISTS but its ELF interpreter does not, every
#     executable under <profile>/build/*/ and <profile>/deps/ whose interpreter is
#     also absent, with its exact fingerprint (the same stale toolchain built them;
#     without this the retry would stop at the next such build script).
# Any other failure, including a mix of this signature and a compiler error,
# exits with cargo's code and no retry. A second failure exits with its own code.
# Exit 64 is a usage error. Runs with bash + coreutils + grep/sed; readelf is used
# when present (it is, inside the nix dev shell) and its absence is printed.
set -uo pipefail

TAG='[cargo-heal]'

if [ "$#" -lt 2 ]; then
  echo "${TAG} usage: $0 <log-file> <command> [args...]" >&2
  exit 64
fi
LOG="$1"
shift

run_once() { # $1 = tee mode: "" (truncate) or "-a" (append)
  # shellcheck disable=SC2086 # $1 is a tee flag or empty, by construction
  "${CMD[@]}" 2>&1 | tee $1 "$LOG"
  return "${PIPESTATUS[0]}"
}

CMD=("$@")
run_once ""
RC=$?
[ "$RC" -eq 0 ] && exit 0

# ---- classify: is this failure exactly the stale build-script signature? -------------
SIG_RE='could not execute process `([^`]+)/build-script-build` \(never executed\)'
if ! grep -Eq "$SIG_RE" "$LOG" || ! grep -Fq 'No such file or directory (os error 2)' "$LOG"; then
  exit "$RC"
fi
# Every error line must belong to the signature: cargo's "failed to run custom build
# command" and the nextest wrapper's "command `…` exited with code N". A compiler error
# or any other error alongside it is a real failure and is not retried.
OTHER_ERRORS="$(grep -E '^error' "$LOG" \
  | grep -Ev '^error: failed to run custom build command for `[^`]+`$' \
  | grep -Ev '^error: command `.*` exited with code [0-9]+$' || true)"
if [ -n "$OTHER_ERRORS" ]; then
  echo "${TAG} not healing: the log has errors besides the stale build-script signature:"
  printf '%s\n' "$OTHER_ERRORS" | head -5 | sed "s/^/${TAG}   /"
  exit "$RC"
fi

T="${CARGO_TARGET_DIR:-}"
T="${T%/}"
case "$T" in
  /?*) ;;
  *) echo "${TAG} not healing: CARGO_TARGET_DIR is not an absolute path ('${T}')"; exit "$RC" ;;
esac
if [ ! -d "$T" ] || [ -L "$T" ]; then
  echo "${TAG} not healing: CARGO_TARGET_DIR ${T} is not a directory (or is a symlink)"
  exit "$RC"
fi

# ---- resolve the named build-script directories, refusing anything outside $T ---------
REL_RE='^(([A-Za-z0-9_-]+/){1,2})build/([A-Za-z0-9_-]+)-([0-9a-f]{16})$'
NAMED_DIRS=()
while IFS= read -r dir; do
  [ -n "$dir" ] || continue
  rel="${dir#"$T"/}"
  if [ "$rel" = "$dir" ] || [[ "$rel" == *..* ]] || ! [[ "$rel" =~ $REL_RE ]]; then
    echo "${TAG} not healing: ${dir} is not a build-script directory under ${T}"
    exit "$RC"
  fi
  NAMED_DIRS+=("$dir")
done < <(grep -Eo "$SIG_RE" "$LOG" | sed -E "s|^could not execute process \`([^\`]+)/build-script-build\`.*|\\1|" | sort -u)
[ "${#NAMED_DIRS[@]}" -gt 0 ] || exit "$RC"

interp_of() { # prints the ELF interpreter of $1, or nothing
  readelf -l "$1" 2>/dev/null | sed -n 's/.*Requesting program interpreter: \(.*\)\]$/\1/p' | head -1
}
HAVE_READELF=1
command -v readelf >/dev/null 2>&1 || HAVE_READELF=0

REMOVED=()
remove() { # $1 = path under $T
  [ -e "$1" ] || [ -L "$1" ] || return 0
  rm -rf --one-file-system -- "$1" && REMOVED+=("${1#"$T"/}")
}

STALE_INTERP=""
for dir in "${NAMED_DIRS[@]}"; do
  rel="${dir#"$T"/}"
  [[ "$rel" =~ $REL_RE ]]
  prof="${T}/${BASH_REMATCH[1]%/}"
  crate="${BASH_REMATCH[3]}"
  bin="${dir}/build-script-build"
  if [ ! -e "$bin" ]; then
    echo "${TAG} ${crate}: ${rel}/build-script-build is missing while cargo's fingerprint says it is built."
  elif [ "$HAVE_READELF" -eq 1 ] && interp="$(interp_of "$bin")" && [ -n "$interp" ] && [ ! -e "$interp" ]; then
    echo "${TAG} ${crate}: ${rel}/build-script-build exists but its ELF interpreter ${interp} is not in this shell; it was linked under another toolchain."
    STALE_INTERP="$interp"
  else
    echo "${TAG} ${crate}: ${rel}/build-script-build could not be executed (No such file or directory)."
  fi
  for d in "${prof}/build/${crate}-"* "${prof}/.fingerprint/${crate}-"*; do
    base="${d##*/}"
    [[ "$base" =~ ^(.+)-[0-9a-f]{16}$ ]] && [ "${BASH_REMATCH[1]}" = "$crate" ] && remove "$d"
  done
done

# The interpreter case: the whole cache was linked by a toolchain this shell lacks. Remove
# exactly the executables whose interpreter is absent, with their exact fingerprints.
if [ -n "$STALE_INTERP" ]; then
  PROFILES=()
  for dir in "${NAMED_DIRS[@]}"; do
    rel="${dir#"$T"/}"
    [[ "$rel" =~ $REL_RE ]]
    p="${BASH_REMATCH[1]%/}"
    [[ " ${PROFILES[*]-} " == *" ${p} "* ]] || PROFILES+=("$p")
  done
  for p in "${PROFILES[@]}"; do
    prof="${T}/${p}"
    for f in "${prof}"/build/*/build-script-build "${prof}"/deps/*; do
      [ -f "$f" ] && [ -x "$f" ] && [ ! -L "$f" ] || continue
      case "${f##*/}" in *.*) continue ;; esac
      interp="$(interp_of "$f")"
      [ -n "$interp" ] && [ ! -e "$interp" ] || continue
      if [ "${f##*/}" = "build-script-build" ]; then unit="${f%/build-script-build}"; else unit="$f"; fi
      base="${unit##*/}"
      [[ "$base" =~ ^.+-[0-9a-f]{16}$ ]] || continue
      remove "$unit"
      remove "${prof}/.fingerprint/${base}"
    done
  done
elif [ "$HAVE_READELF" -eq 0 ]; then
  echo "${TAG} readelf is not on PATH: removing only the named crates."
fi

echo "${TAG} removed ${#REMOVED[@]} stale path(s) under ${T} so cargo rebuilds them:"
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
