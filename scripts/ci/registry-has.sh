#!/usr/bin/env bash
# Ask a registry whether it holds one version of a package, so that a publish step can tell
# "this version is not there" from "the registry could not be asked".
#
#   registry-has.sh npm   NAME VERSION REGISTRY_URL
#   registry-has.sh cargo NAME VERSION INDEX_FILE_URL   (the crate's own file in the sparse index)
#
# Exit status:
#   0  present
#   3  absent: the registry answered, and the version is not there. The only status that allows a publish
#   4  could not ask: refused, no such host, timeout, 401, 403, 429, 5xx, or an answer that cannot be read
# Callers treat any other status like 4.
#
# Only "could not ask" is tried again. Tuning, in whole numbers:
#   REGISTRY_ASK_TRIES    how many times to ask (3)
#   REGISTRY_ASK_PAUSE    seconds between tries (5)
#   REGISTRY_ASK_TIMEOUT  seconds one try may take (30)
# A tuning value that is not such a number is a wrong call (2).
set -uo pipefail

if [ $# -ne 4 ] || [ -z "$2" ] || [ -z "$3" ] || [ -z "$4" ]; then
  echo "usage: registry-has.sh npm|cargo NAME VERSION URL" >&2
  exit 2
fi
kind="$1" name="$2" version="$3" url="$4"
tries="${REGISTRY_ASK_TRIES:-3}" pause="${REGISTRY_ASK_PAUSE:-5}" limit="${REGISTRY_ASK_TIMEOUT:-30}"
# 0 tries would never ask, and to curl and timeout 0 seconds means no limit.
if [[ ! "${tries}" =~ ^[1-9][0-9]*$ || ! "${pause}" =~ ^[0-9]+$ || ! "${limit}" =~ ^[1-9][0-9]*$ ]]; then
  echo "registry-has.sh: not usable: REGISTRY_ASK_TRIES=${tries} REGISTRY_ASK_PAUSE=${pause} REGISTRY_ASK_TIMEOUT=${limit}" >&2
  exit 2
fi

work="$(mktemp -d)" || exit 4
trap 'rm -rf "${work}"' EXIT

# The whole list is asked for, not NAME@VERSION: for a version that is not there some npm versions
# print nothing and exit 0, which looks the same as an answer that npm could not read.
# Credentials come from .npmrc as usual. A scope's own registry in .npmrc would win over --registry,
# so it is set too. The cache is new each time: npm may answer from an old one when the registry is down.
ask_npm() {
  local scope=() rc list
  case "${name}" in @*/*) scope=("--${name%%/*}:registry=${url}") ;; esac
  timeout -k 2 "${limit}" npm view "${name}" versions --json --registry="${url}" ${scope[@]+"${scope[@]}"} \
    --cache="${work}/npm" --fetch-retries=0 --fetch-timeout="$((limit * 1000))" --loglevel=error --color=false \
    </dev/null >"${work}/out" 2>"${work}/err"
  rc=$?
  if [ "${rc}" -eq 124 ] || [ "${rc}" -eq 137 ]; then reason="no answer in ${limit} s"; return 4; fi
  if [ "${rc}" -ne 0 ]; then
    # npm 9 and older write "npm ERR!", newer ones "npm error".
    if grep -qE '^npm (ERR!|error) code E404$' "${work}/err"; then return 3; fi
    reason="$(sed -nE 's/^npm (ERR!|error) //p' "${work}/err" | sed -n '1,4p' | tr '\n' ' ')"
    reason="npm exited ${rc}: ${reason:-no reason given}"
    return 4
  fi
  list="$(tr -d '[:space:]"[]' <"${work}/out")"
  if [[ ! "${list}" =~ ^[0-9]+\.[0-9]+\.[0-9]+[^,]*(,[0-9]+\.[0-9]+\.[0-9]+[^,]*)*$ ]]; then
    reason="the answer lists no versions"
    return 4
  fi
  case ",${list}," in *",${version},"*) return 0 ;; esac
  return 3
}

# A sparse index file holds one JSON object per line, one line per version.
ask_cargo() {
  local code
  if ! code="$(curl -sSL --max-time "${limit}" -o "${work}/out" -w '%{http_code}' "${url}" 2>"${work}/err")"; then
    reason="$(tr '\n' ' ' <"${work}/err")"
    return 4
  fi
  if [ "${code}" = 404 ]; then return 3; fi
  if [ "${code}" != 200 ]; then reason="HTTP ${code}"; return 4; fi
  if ! tr -d ' \t\r' <"${work}/out" | grep . >"${work}/lines"; then reason="the answer is empty"; return 4; fi
  if grep -qvE '^\{.*"vers":"[^"]+".*\}$' "${work}/lines" || grep -qvF "\"name\":\"${name}\"" "${work}/lines"; then
    reason="the answer is not an index file for ${name}"
    return 4
  fi
  if grep -qF "\"vers\":\"${version}\"" "${work}/lines"; then return 0; fi
  return 3
}

case "${kind}" in
  npm|cargo) ;;
  *) echo "registry-has.sh: unknown registry kind ${kind}" >&2; exit 2 ;;
esac

reason=""
for ((try = 1; ; try++)); do
  "ask_${kind}"
  answer=$?
  if [ "${answer}" -ne 4 ]; then exit "${answer}"; fi
  if [ "${try}" -ge "${tries}" ]; then break; fi
  sleep "${pause}"
done
# An address may carry a user and password: they are not printed.
sed -E 's#//[^/@ ]*@#//#g' >&2 <<MESSAGE
ERROR: registry unreachable: ${url}
       Could not ask it for ${name} ${version} (tries: ${try}): ${reason}
MESSAGE
exit 4
