#!/usr/bin/env bash
# Real receive-pack and Brit, with a synthetic folded inbox. Never uses a network remote.
set -euo pipefail
root=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null PYTHONDONTWRITEBYTECODE=1
session=01a28c29-cd3a-7351-8fbf-7cd4668c2d44
for repo in sender receiver; do
  bash "$root/fixture.sh" "$session" "$scratch/$repo" >/dev/null
done
cd "$scratch"
export PATH="$scratch:$PATH"
cat >berth <<'STUB'
#!/bin/sh
cat inbox.json
STUB
chmod +x berth
cp "$root"/{request,receive}.py receiver/hooks/
cat >receiver/hooks/pre-receive <<'HOOK'
#!/bin/sh
exec python3 -B hooks/receive.py "$PWD/.." local
HOOK
chmod +x receiver/hooks/pre-receive
ref=refs/heads/fixture-01
base=$(brit -C sender rev-parse refs/heads/base)
left=$(brit -C sender rev-parse refs/heads/left)
right=$(brit -C sender rev-parse refs/heads/right)
merge=$(brit -C sender rev-parse refs/heads/merge)
mkdir receiver/refs/keep
cp receiver/refs/heads/{left,right} receiver/refs/keep/
cp receiver/refs/heads/base "receiver/$ref"
advance() {
  brit -C sender push --ff-only "--force-with-lease=$ref:$1" "$scratch/receiver" "refs/heads/$2:$ref"
}
echo '[]' >inbox.json
if advance "$base" left; then exit 1; fi
test "$(brit -C receiver rev-parse "$ref")" = "$base"
PYTHONPATH="$root" python3 -c 'import json,test_receive; print(json.dumps([test_receive.note]))' >inbox.json
advance "$base" left
if advance "$base" right || advance "$left" right; then exit 1; fi
test "$(brit -C receiver rev-parse "$ref")" = "$left"
advance "$left" merge
if advance "$base" left; then exit 1; fi
test "$(brit -C receiver rev-parse "$ref")" = "$merge"
test "$(brit -C receiver rev-parse refs/keep/right)" = "$right"
