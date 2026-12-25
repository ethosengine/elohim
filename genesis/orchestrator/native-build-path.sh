#!/usr/bin/env bash
# The one PATH a recorded native build runs cargo under. The mesh build (hc-mesh.sh) and the eprfs and
# ark builds of the gate (gate-eprfs.sh, eprfs-ingest.sh, eprfs-produce.sh, ark-deliver.sh) source this.
#
# `epr artifact describe` records the PATH it runs under, because the PATH decides which cc and ld the
# build finds. A session's own PATH holds folders named after that session, so an unchanged build got a
# new key in every session (backlog steward-device-arrival-open-items row 328). Tests are not builds:
# they keep the session's PATH.
#
# Sourced, never run: it defines two functions and changes nothing in the caller.

native_build_path() {
  printf '%s\n' "${CARGO_HOME:-$HOME/.cargo}/bin:/usr/local/bin:/usr/bin:/bin"
}

# 0 when cargo, rustc, cc and ld are all found on that PATH. Otherwise one line on stderr names what is
# missing, and 1: the caller builds nothing. The session's PATH never stands in for it.
native_build_tools() {
  local path tool found missing=""
  path="$(native_build_path)"
  for tool in cargo rustc cc ld; do
    # `type -P` also answers with a file that cannot be run, when it finds no other.
    found="$(PATH="$path"; type -P "$tool")"
    [ -f "$found" ] && [ -x "$found" ] || missing="${missing:+$missing, }$tool"
  done
  [ -z "$missing" ] && return 0
  echo "build PATH: $missing not found on the fixed build PATH $path; nothing is built, and the session's PATH is not used instead. Cure: put it in one of these directories (cargo and rustc: set CARGO_HOME)" >&2
  return 1
}
