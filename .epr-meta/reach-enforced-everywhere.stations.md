---
epr-stations-version: 1
habit: reach-enforced-everywhere
version: 1
---

- **PII-T1** — Field-level PII-in-public-entry CI lint (warn-mode + baseline) @requires:household-nodes

- **PII-T2** — Fix the doc-vs-behavior drift @requires:household-nodes

- **PII-T3** — Wire the lint into pre-push + CI (warn-mode) @requires:household-nodes

- **PII-T4** — Sweettest — assert the Human DHT entry is PII-free (failing test first) @requires:household-nodes

- **PII-T5** — Slim `Human`/`Agent` to PII-free anchors @requires:household-nodes

- **PII-T6** — Coarsen `NodeRegistration` location on the public entry @requires:household-nodes

- **PII-T7** — Projection home + handler for profile PII (the safe door) @requires:household-nodes

- **PII-T8** — Regenerate TS bindings + reconcile consumers @requires:household-nodes

- **PII-T9** — Flip the lint to error-mode (ratchet) for the drained entries @requires:household-nodes

- **PII-T10** — Enforce reach on storage projection read routes (`http-reach-enforcement-gap`) @requires:household-nodes
