#!/usr/bin/env bash
# Hold genesis until every peer's conductor runs its cells, so that seeding and
# sign-up do not meet a conductor that is still starting. What is asked, the
# limits and their reasons: genesis/seeder/src/wait-for-cells.ts.
#
# Args:
#   $1 = conductor app URLs, comma-separated (getConductorAppUrls() in the Jenkinsfile)
#   $2 = file that receives one line naming the peers that are not ready
# Exit: 0 every peer ready; 2 a peer is not ready; anything else, the wait did not run.
set -euo pipefail

URLS="${1:?usage: wait-for-conductor-cells.sh <conductor-urls> <not-ready-file>}"
NOT_READY_FILE="${2:?usage: wait-for-conductor-cells.sh <conductor-urls> <not-ready-file>}"

rm -f "${NOT_READY_FILE}"
cd "$(dirname "${BASH_SOURCE[0]}")/../../seeder"
# A run that only tests (SEED_DATA off) has not installed the seeder.
[ -x node_modules/.bin/tsx ] || pnpm install --frozen-lockfile
exec npx tsx src/wait-for-cells.ts "${URLS}" "${NOT_READY_FILE}"
