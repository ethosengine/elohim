---
epr-stations-version: 1
habit: example-habit
version: 3
---

- **Probe** — the lane's readiness can be asked without taking the lease.

  Checks: gate:orchestrator

  Verify: `berth claim dev-integration --ready` answers in under 20 s and writes no record.

- **Window** — a landing holds the lane only for the compare-and-set window.

  After: Probe

  Was: Hold

  Checks: concern:example-habit, gate:orchestrator

  Verify: one landing on a real push holds the lease for under 120 s.

## Retired

- **Mirror** — folded into the forge's own configuration on 2026-12-01; nothing left to build.
