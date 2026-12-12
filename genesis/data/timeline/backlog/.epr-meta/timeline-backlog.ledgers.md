---
epr-ledgers-version: 1
id: timeline-backlog-ledgers
ledgers:
  - "*-backlog.md"
  - 2026-08-10-algedonic-phase2-network-phase3-dedupe.md
  - brit-daily-driver-handoff-2026-10-27.md
  - upgrade-propagation-p2p-design-arc.md
  - subject-routing-locus-census.md
---
# Row ledgers of the backlog

This declaration names the backlog files whose `#`-headed tables are row ledgers: each numbered
row of such a table is a backlog item with its own address, `backlog:<slug>/row-<N>`, and its
own intent (design `genesis/docs/superpowers/specs/2026-12-12-backlog-items-as-intents-design.md`
§2). `epr flow backlog` and `epr flow project` read it; nothing else does.

The default is not a ledger. A `#` column numbers measurement samples, the links of an attack
chain and call sites as often as it numbers work, and an intent once minted is never withdrawn:
a row this list leaves out can be added later, a false row cannot be taken back. A table whose
header's first cell is `Row`, and a heading `## Row <N> — …`, declare their rows in any file and
need no entry here.

Each entry is a file-name glob in this directory. The list was settled by the integration pass of
2026-12-12 against the 816 files at dev `3d03d883ec`, from where rows are actually cited by
number:

- `*-backlog.md` — the cluster ledgers this directory's manifest names ("fold it as a row in the
  matching arch-*-backlog cluster file"). It matches 16 files; 14 hold numbered `#` tables, and
  `lamad-teacher-authoring-backlog.md` has a `#` table with no numeric rows, so it adds none.
- `2026-08-10-algedonic-phase2-network-phase3-dedupe.md` — a cluster listed in `CLUSTERS.md` under
  its frontmatter id, without the `-backlog` name; its row 8 is cited in
  `genesis/research/commons-composition-at-scale-2026-10-15.md`. Its two tables both count from 1,
  so rows 1 to 6 name no row until one table is renumbered.
- `brit-daily-driver-handoff-2026-10-27.md` — its "wins" table; row 6 is cited by the native
  dev-tooling plan and the radicle cross-pollination survey.
- `upgrade-propagation-p2p-design-arc.md` — its payment ladder; "ladder row 6" is cited in
  `genesis/manifests/habits.yaml`.
- `subject-routing-locus-census.md` — its census, each locus with an action and a priority; row 15
  is cited by the island-recompose-gate steward records.

Left out on purpose: tables of samples, chain links, wedge sites, call sites and cost paths
(`self-heal-alpha-ssr-post-bundle-swap-cold-fetch-stall`, the two `security-*` chains,
`dataplane-reanchor-dead-remaining-rekeyed-peer`, `browser-session-bearer-interceptor`,
`eprfs-status-perf`), and two that read as work but are cited by row nowhere
(`brit-0-3-0-release-findings-2026-11-20`, `conductor-startup-lifecycle-ownership`). Add a file
here when its rows are work that someone will cite by number.
