#!/usr/bin/env bash
# Sourced-mode unit tests for hc-mesh.sh's peer transport and footprint helpers.
# Sourcing never starts anything (dispatch guard at the bottom of hc-mesh.sh).
set -u
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$here/hc-test-report.sh"
fail=0
t() { local hc_test_scenario="$1"; if eval "$2"; then echo "ok   $1"; else echo "FAIL $1" >&2; fail=1; fi; }

# 1. unset knob → every peer inherits MESH_TRANSPORT_BACKEND
( set +e; MESH_PEERS=matthew,jessica MESH_TRANSPORT_BACKEND=dual MESH_PEER_TRANSPORTS= \
  source "$here/../hc-mesh.sh" >/dev/null 2>&1
  t "inherit: matthew=dual"  '[ "$(peer_transport matthew)" = dual ]'
  t "inherit: jessica=dual"  '[ "$(peer_transport jessica)" = dual ]'
  exit $fail ) || hc_test_block_failed "inherited transport"

# 2. partial map → named peer gets its own, the other inherits
( set +e; MESH_PEERS=matthew,jessica MESH_TRANSPORT_BACKEND=dual MESH_PEER_TRANSPORTS="jessica=iroh" \
  source "$here/../hc-mesh.sh" >/dev/null 2>&1
  t "map: matthew inherits dual" '[ "$(peer_transport matthew)" = dual ]'
  t "map: jessica=iroh"          '[ "$(peer_transport jessica)" = iroh ]'
  t "overlay carries the PEER mode, not the global" \
    'restart_env_overlay /dev/null jessica | grep -qx "ELOHIM_TRANSPORT_BACKEND=iroh"'
  exit $fail ) || hc_test_block_failed "per-peer transport override"

# 3. invalid mode is refused at source time
( set +e; MESH_PEERS=matthew,jessica MESH_PEER_TRANSPORTS="jessica=quic" \
  source "$here/../hc-mesh.sh" >/dev/null 2>&1; rc=$?
  t "invalid per-peer mode refused (rc=$rc)" '[ "$rc" -ne 0 ]'
  exit $fail ) || hc_test_block_failed "invalid transport"

# 4. footprint is a function of what is RUNNING, formatted for grep
( set +e; MESH_PEERS=matthew,jessica source "$here/../hc-mesh.sh" >/dev/null 2>&1
  out="$(mesh_footprint 2>/dev/null)"
  t "footprint prints a total line" 'grep -q "^footprint total rss=[0-9]*MB" <<<"$out"'
  exit $fail ) || hc_test_block_failed "mesh footprint"

# 5. doorway-less overlay omits the doorway URL
( set +e; MESH_PEERS=matthew,jessica MESH_DOORWAYS=0 source "$here/../hc-mesh.sh" >/dev/null 2>&1
  t "MESH_DOORWAYS=0 overlay has no ELOHIM_DOORWAY_URL" '! restart_env_overlay /dev/null matthew | grep -q ELOHIM_DOORWAY_URL'
  exit $fail ) || hc_test_block_failed "doorway-less overlay"

# 6. capability detection must drain a large binary under pipefail. The marker
# occurs before enough trailing strings to fill a pipe, as in debug builds.
( set +e; MESH_PEERS=matthew,jessica source "$here/../hc-mesh.sh" >/dev/null 2>&1
  set -o pipefail
  fixture="$(mktemp)" || exit 1
  trap 'rm -f "$fixture"' EXIT
  printf 'elohim_storage::p2p_iroh\n' >"$fixture"
  printf 'trailing debug string %s\n' {1..20000} >>"$fixture"
  t "Iroh marker before a large tail is accepted under pipefail" \
    'storage_has_iroh_feature "$fixture"'
  printf 'migration mentions p2p_iroh, without the tracing target\n' >"$fixture"
  t "source-path-only marker is refused" '! storage_has_iroh_feature "$fixture"'
  t "unreadable binary is refused" '! storage_has_iroh_feature "$fixture/missing"'
  exit $fail ) || hc_test_block_failed "storage capability under pipefail"

# 7. Current iroh-only storage repeats its NodeId in both fields. A dual
# peer instead reports its libp2p identity in peerId.
( set +e; MESH_PEERS=matthew,jessica source "$here/../hc-mesh.sh" >/dev/null 2>&1
  node_id="$(printf '%064d' 1)"
  pure="$(jq -nc --arg id "$node_id" '{peerId:$id,irohNodeId:$id}')"
  both="$(jq -nc --arg id "$node_id" '{peerId:"12D3KooWPCH8",irohNodeId:$id}')"
  fixture_first="$pure"
  second="$pure"
  curl() {
    if [[ "$*" == *":$(http_port 0)/"* ]]; then echo "$fixture_first"; else echo "$second"; fi
  }
  t "iroh-only is distinct from dual" '[ "$(mesh_transport_backend_from_status)" = iroh ]'
  second="$both"
  t "mixed stamp uses the same live identities" '[ "$(mesh_transport_backend_from_status)" = matthew=iroh,jessica=dual ]'
  fixture_first="$both"
  t "dual reports two distinct identities" '[ "$(mesh_transport_backend_from_status)" = dual ]'
  fixture_first="$(jq -c 'del(.irohNodeId)' <<<"$pure")"
  second="$pure"
  t "older iroh peers may omit irohNodeId" '[ "$(mesh_transport_backend_from_status)" = iroh ]'
  fixture_first='{"peerId":"12D3KooWPCH8"}'
  second="$fixture_first"
  t "libp2p has no NodeId" '[ "$(mesh_transport_backend_from_status)" = libp2p ]'
  second='{}'
  t "missing identity leaves the stamp unknown" '[ "$(mesh_transport_backend_from_status)" = unknown ]'
  exit $fail ) || hc_test_block_failed "observed peer transport"

exit $fail
