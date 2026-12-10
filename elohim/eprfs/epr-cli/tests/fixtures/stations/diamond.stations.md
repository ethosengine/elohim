---
epr-stations-version: 1
habit: diamond
version: 1
---

- **Top** — the one root.

- **Left** — one branch.

  After: Top

- **Right** — the other branch.

  After: Top

- **Bottom** — the join; its checks ride both incoming edges.

  After: Left, Right

  Checks: gate:eprfs
