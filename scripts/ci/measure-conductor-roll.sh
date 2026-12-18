#!/usr/bin/env bash
# Deploy image, bash and coreutils. Leave a readable receipt even on interrupted capture.
set -eu
here=$(dirname "$0")
if [[ $1 == --summary ]]; then
  mkdir -p "$3"
  measured=0
  for report in "$3"/*/recovery.md; do
    [[ -s $report ]] || continue
    if grep -q 'last role' "$report" && ! grep -q UNMEASURED "$report"; then
      measured=$((measured+1))
    fi
  done
  printf '{"changed":%s,"measured":%s}\n' "$2" "$measured" | tee "$3/summary.json"
  exit 0
fi
peer=$1
namespace=$2
export ROLL_STARTED=$3
mkdir -p "$4"
root=$(mktemp -d "$4/$namespace--$peer.XXXXXX")
report="$root/recovery.md"
printf '| conductor restart → cells RUNNING again · %s | — | UNMEASURED — collection incomplete |\n' "$peer" > "$report"
if [[ $ROLL_STARTED =~ ^[0-9]+$ ]] &&
   timeout 60 bash "$here/capture-rollout-evidence.sh" --since-conductor "$peer" "$namespace" "$root"; then
  status=0
  bash "$here/conductor-recovery-receipt.sh" "$root" > "$root/rows.tmp" || status=$?
  if [[ ( $status == 0 || $status == 3 ) && -s $root/rows.tmp ]]; then
    mv "$root/rows.tmp" "$report"
  fi
fi
cat "$report"
