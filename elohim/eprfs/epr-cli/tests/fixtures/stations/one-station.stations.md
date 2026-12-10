---
epr-stations-version: 1
habit: one-station
version: 1
requires_env: [household-nodes]
owner: an unknown key, ignored by the parse and counted only in the file fingerprint
---

# One station

Prose before the first station belongs to no station.

Checks: concern:not-typed-before-a-station

- **Only** — the habit's single station is declared. @requires:shem
  The declaring paragraph runs on to the first blank line.

  A prose paragraph between the declaring paragraph and the typed ones.

  Verify: a reader lists `Only` under this habit
  and nothing else.

```text
- **Fenced** — a station line inside a fence is prose.
Checks: concern:fenced
```
