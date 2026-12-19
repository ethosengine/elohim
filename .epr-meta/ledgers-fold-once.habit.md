---
epr-habit-version: 1
id: ledgers-fold-once
invariant: >
  Every dev-system witness — a berth claim or shed, a guard event, a harvested finding, a
  quiesce verdict, a sovereignty landing, a governance decision — is one FlowEvent on one
  SidecarFlowStore per host, read through epr flow report; a second JSONL that a reader other
  than its own appender parses with its own cursor and closure rule is a defect.
status: red
active: false
checks:
  - "a2o @concern:ledgers-fold-once (genesis/a2o/features/devflow/ledgers-fold-once.feature — four kinds of witness land as four folds on one store and the scoreboard derives from the report; @wip @act:host)"
  - "epr flow report --bound ledger-planes-ceiling@1 (hard 1 over ledger-planes@1: .claude/data/*.jsonl and the berth ledger parsed by a script other than their appender; today 7)"
refs:
  - "canon: genesis/docs/content/elohim-protocol/observability/epic.md §7 (the fold is the dev system's one store), §13 ('.epr-meta is not the telemetry store')"
  - "the seven planes today: $CLAUDE_CONFIG_DIR/berth/ledger.jsonl; ram-guard and io-guard events.jsonl; .claude/data/{runtime-findings,ci-findings,quiesce-timeline,sovereignty-guard,governance-findings}.jsonl — each with its own cursor and closure rule; only dev-berth-held-by-measure@1 and sovereignty-landings reach the shared fold"
  - "the emitter: .claude/hooks/_observation.py (already the home of the JSON-accumulator retirement); the rotation question: genesis/data/timeline/backlog/witness-ledger-rotation-is-an-unsolved-design-question.md"
  - "sibling: dev-system-equilibrium (every stock drains at least as fast as it fills); measure-honesty-local (the kinds the folds must carry); the ark's <peer>/ark/.eprfs/status/flows.jsonl is one store per host and not a violation"
retire-when: >
  when the scripts that mint dev findings obtain their writer from epr flow by construction and
  no .claude/data/*.jsonl appender remains.
---
DELTA 2026-12-18 (RED preserved; Flow-root split, its first half built and unlanded). The steward ruled that `at the published head` means the same commit, that CI mints with `--any-commit`, and that retiring a removed station by a ruling is its own station; `Flow-root` is now `Flow-root-head` and `Flow-root-retire`. On branch `swarm3-flow-root-1218` (`04f97ecb04`, `b83e1722bd`) `epr flow project` reads HEAD against the device's published head (the epr tool's `source.publishedRef`, as `epr device status` reads it, as of the last fetch) and mints only at that commit with no uncommitted path the projector reads; otherwise it refuses with exit 3 and names both commits. `--dry-run` and `--any-commit` read any tree and name the commit. No record shape changed. Evidence: `cargo test -p elohim-epr-cli`, focused, four runs each EXIT=0 (`flow::published_head` 10 passed). Not run: the full crate suite, clippy, rust-style, the eprfs gate; the crate version is not bumped.

DELTA 2026-10-23 (RED preserved; first move landed, feat/workspaces-cooperate-as-devices, unlanded): berth now emits every ledger row as one dev-berth-events@1 fold (subject `.`, reason = kind, env = the row's fields); `python3 -m unittest genesis.agentic.berth_test` 46 ok; a live claim+release cargo on a temp BERTH_DIR landed `reason:claim` and `reason:release` folds in the worktree flows sidecar. The other six planes (harvesters, guards) still keep their own files, so ledger-planes@1 is unchanged.

DELTA 2026-10-22 (RED preserved; check now OBSERVABLE, branch feat/sense-organ, unlanded): ledger-planes@1 carries a `probe:` and `epr flow sense --measure ledger-planes@1` folds it; on the worktree root `epr flow report --bound ledger-planes-ceiling@1` reads `failed — 5 ledgers is past the hard watermark 1` (not `skipped`). Under the declared procedure the value is 5, not the 7 the check's prose counted on 2026-10-08: architecture-, ci-, runtime-findings, deprecations and seam-calibration are each parsed by a script other than their appender. Red holds at 5 ≥ 1.

DELTA 2026-10-16 (RED preserved; check currently unobservable): at origin/dev@42941449e, `epr flow report --bound ledger-planes-ceiling@1` reported `skipped ledger-planes-ceiling@1 · . — no fold for ledger-planes@1` and `0 passed · 0 failed · 1 skipped`, exit 0; the bound cannot be evaluated until a fold for ledger-planes@1 exists, so the check is currently unobservable and red holds.

DELTA 2026-10-08 (BORN red): the runtime inventory of 2026-10-08 counts seven accumulated JSONL ledgers with seven cursors and closure rules, of which two reach the shared fold. Tests the first code pass adds: `python3 -m unittest genesis.agentic.berth_test -k fold` (every Ledger.record(kind) emits dev-berth-events@1 through _observation.emit; a missing emitter costs the fold, never the lease) and a ledger-fold test over the harvesters and guards. FIRST MOVE: berth emits on every kind (consolidation order step 6), then the harvesters fold findings instead of keeping their own files. NO status change.

DELTA 2026-12-18 (Flow-root-head). Ten published-head tests passed on Ethosengine, including refusal ahead and behind the published commit. The isolated session fixture now explicitly requests its local commit (18/18 passed). The observer checks (2/2) and eight active run-plane scenarios (60 steps) passed with both the candidate and the installed executable selected directly. The default launcher in a live Codex session refused two scratch discharges for checkout mismatch. No retirement ruling is inferred.

DELTA 2026-12-18 (Flow-root-head, fixture correction). The installed CLI predates --any-commit and refused the session fixture in agentic-tools. The fixture now declares and sets its own published ref. The interrupted-close case passed with the installed and candidate binaries. The earlier explicit flag remains appropriate for isolated observer and run-plane repositories.

DELTA 2026-12-19 (Flow-root-head and Flow-root-retire, landed and reviewed, acceptance open). Both landed on dev at 19ce2f8be9aa from Shem. With the landed epr 0.3.3 on scratch fixtures, `epr flow project` refused ahead of and behind the published commit and under `--any-commit` named the commit it read; a retired station and one whose line was removed left the ranked open work and read as gone with their reason, and the claims they carried were named as open issues. Each station was fulfilled with concerns and approved by a reviewer in another session (verdicts bafyreidzvyrwzt… and bafyreierpz7lhf…). Acceptance waits on the steward: whether a `## Retired` entry is the ruling Flow-root-retire names, and who accepts. Follow-ups named by the review and not built: a plan-only station claimed before its line is removed has its claim named nowhere; `placement --ledger` counts no claim on a gone station; the commit a projection read is printed and not stored.
