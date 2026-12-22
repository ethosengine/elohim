#!/usr/bin/env bash
# Run a command from genesis/a2o with no network, its own process table and a throwaway home, so a
# fixture that cuts links and kills processes cannot reach this host. The host's files are read-only,
# which does not stop a connection to a Unix socket, so /run and every socket bound now are hidden.
# A socket the host binds outside /run after the start is not.
#   EPR_BIN=<epr> BRIT_DIR=<dir with brit and brit-build-ref> scripts/f3/confined.sh \
#     node_modules/.bin/cucumber-js --profile partition-recovery
# F3_NODE_FROM names a prepared checkout to borrow node_modules from when this one has none.
# EPR_SHA256 accepts an epr built elsewhere by its digest, in place of the check of its file time.
# The report is reports/recovery/f3-recovery/${F3_RUN:-run}.json
set -euo pipefail
a2o=$(cd "$(dirname "$0")/../.." && pwd)
root=$(cd "$a2o/../.." && pwd)
for tool in "${EPR_BIN:?}" "${BRIT_DIR:?}/brit" "$BRIT_DIR/brit-build-ref"; do
  [ -x "$tool" ] || { echo "not executable: $tool" >&2; exit 2; }
done
out=$a2o/reports/recovery/f3-recovery
mkdir -p "$out"
up=$(cd "${TMPDIR:-/tmp}" && pwd -P)
while :; do
  [ ! -e "$up/.git" ] || { echo "TMPDIR is inside a git repository: $up" >&2; exit 2; }
  [ "$up" != / ] || break
  up=$(dirname "$up")
done
run=$(mktemp -d "${TMPDIR:-/tmp}/f3-recovery-XXXXXX")
trap 'rm -rf -- "$run"' EXIT
mkdir "$run/home" "$run/tmp"
sha256sum "$EPR_BIN" "$BRIT_DIR/brit" "$BRIT_DIR/brit-build-ref"

box=(--ro-bind / /)
if [ ! -e "$a2o/node_modules" ]; then
  # Links made in a throwaway layer, so none is left in the checkout.
  box+=(--overlay-src "$root" --tmp-overlay "$root"
    --symlink "${F3_NODE_FROM:?this checkout has no node_modules}/node_modules" "$root/node_modules"
    --symlink "$F3_NODE_FROM/genesis/a2o/node_modules" "$a2o/node_modules")
fi
box+=(--tmpfs /run)
while read -r socket; do
  [ ! -S "$socket" ] || box+=(--ro-bind /dev/null "$socket")
done < <(sed -n 's|^[^/]* \(/.*\)|\1|p' /proc/net/unix | grep -v '^/run/' | sort -u)
box+=(--bind "$out" "$out" --bind "$run" "$run" --dev /dev --proc /proc)
bwrap "${box[@]}" --unshare-net --unshare-pid --die-with-parent --new-session --clearenv \
  --setenv PATH "$BRIT_DIR:$PATH" --setenv LANG C.UTF-8 \
  --setenv HOME "$run/home" --setenv TMPDIR "$run/tmp" --setenv EPR_BIN "$EPR_BIN" \
  ${EPR_SHA256:+--setenv EPR_SHA256 "$EPR_SHA256"} \
  --setenv RUSTUP_HOME "${RUSTUP_HOME:-$HOME/.rustup}" \
  --setenv CUCUMBER_JSON_REPORT "$out/${F3_RUN:-run}.json" \
  --chdir "$a2o" "$@"
