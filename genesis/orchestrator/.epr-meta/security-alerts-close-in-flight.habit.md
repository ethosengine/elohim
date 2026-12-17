---
epr-habit-version: 1
id: security-alerts-close-in-flight
invariant: >
  Dependency edits expose open security package clusters to agents. Pushed
  dependency scopes introduce no new patchable vulnerable resolutions and pay
  down at least one existing patchable alert; the next harvest measures closure.
status: red
active: false
checks:
  - "python3 .claude/scripts/dependabot-paydown.py --base origin/dev --head HEAD (SECURITY_PAYDOWN=warn by default; strict enforces the ratchet)"
  - "python3 .claude/scripts/dependabot-harvest.py --clusters (next harvest measures closure)"
  - "python3 .claude/scripts/_lib/__tests__/dependabot_paydown_test.py"
  - "python3 .claude/scripts/_lib/__tests__/dependabot_inflight_test.py"
guard: >
  Unpatchable alerts never block paydown. Missing evidence is unmeasured, not
  clean. A fix commit or passing fixture does not establish live closure.
retire-when: >
  Open patchable Dependabot alerts on dev stay at 0 critical and 0 high for
  30 consecutive days.
---

Steward ruling, 2026-11-12: "we need to have an aggressive loop on closing
security issues in-flight so every agent fights forward on that universal
responsibility."

Baseline measured 2026-11-12 from the GitHub API by the orchestrator:
478 open (16 critical, 190 high, 213 medium, 59 low; 10 unpatchable).
Fixed by month: July 510 / Aug 16 / Sep 15 / Oct 0 / Nov 0.

2026-12-17 — At d6095d45da, 392 of 408 GitHub alert numbers no longer matched local resolutions, including all four criticals. Strict paydown still refuses the service manifest over shared glob 7.2.3. Status stays red pending a post-landing harvest.

2026-12-17 — Integration includes the peer upgrade to iroh 1.7 and Sweettest ZIP 9.9.0. The side checkout reported 276 peer tests, 81 storage iroh tests, 57 steward tests, two Bitswap tests and three Sweettest helpers passing. The prior dev scan still showed 21 open alerts. A fresh scan must confirm closure after integration.
