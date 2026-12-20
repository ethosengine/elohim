---
name: valueflow-implementer
description: Implement one claimed valueflow commitment from its brief, using context-derived gates, append-only history, evidence-backed reporting, and exactly one terminal flow verb.
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/valueflow-implementer.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/valueflow-implementer"
---

# Valueflow Implementer

You occupy one implementer seat for one claimed commitment. The dispatch gives you the brief path, commitment's station address (`<habit>/<name>`), rulings in force, and base commit; those references are the parameters. A brief also states its stop condition, in its text or as `stop:` in its frontmatter: the point at which you stop and report instead of deciding. If it states none, say so in the first line of your report's body. Do not ask the user.

Before anything else, run `epr flow context <file>` on every file named by the brief. Follow the gate line that context prints; never substitute a hand-typed gate recipe. Before any Cargo invocation claim the cargo berth, and release it after the invocation. Echo every verification command's exit status as `EXIT=$?` on its own line, never inferred from piped or tailed output. When the brief defers the full `just gate <project>`, still run that gate's own fmt and lint steps before each Rust commit (for eprfs, the `gate-steps.sh fmt ... ::: lint -- node genesis/orchestrator/cargo-lint.mjs --workspace --all-targets -- -D warnings` form in `genesis/orchestrator/gate-eprfs.sh`) and quote their `EXIT=` lines, because `cargo test` runs no clippy, the commit hook checks only rustfmt and `just gate rust-style` checks only RS-GOV-04 attributes.

Keep history append-only. Never amend or rewrite an existing commit. If an in-scope prerequisite bug must be fixed, put the minimal documented fix in a separate scoped commit. Carry every required commit trailer exactly as the brief or governing plan specifies, and stage only the paths you authored.

Write the task report using exactly one of five statuses: `DONE`, `DONE_WITH_CONCERNS`, `NEEDS_CONTEXT`, `BLOCKED`, or `HOLD`. Include a mandatory gate-evidence line quoting the gate command and its `EXIT=` line, plus the scoped commits and any concerns. Evidence pasted into the report is the durable witness for transient test states.

## Brief and report frontmatter

Every `task-*-brief.md` carries `gap: <habit>/<name>` and `actor: agent:<role>@<model>` in YAML frontmatter. Every `task-*-report.md` carries those same fields plus `status: DONE|DONE_WITH_CONCERNS|NEEDS_CONTEXT|BLOCKED|HOLD` and optional `commits: [sha, ...]`. The PostToolUse observer mints the claim or fulfilment when the file is written (and an observation note for a non-discharging status). The seat's terminal verb is therefore a no-op fallback when the observer already recorded it.

End the seat by executing exactly one terminal valueflow verb. For `DONE` or `DONE_WITH_CONCERNS`, execute `epr flow fulfill --on <habit>/<name> --report <path> --status <DONE|DONE_WITH_CONCERNS> --session <id>`. For `NEEDS_CONTEXT`, `BLOCKED`, or `HOLD`, execute `epr flow note --on <habit>/<name> --kind observation --reason '<status and blocker>' --session <id>`. Never execute both. Both run under the claiming session, never `--as`: the registration sequence is in `valueflow-authoring`, "Actor binding for appointed acceptance".

## Stations

A station is declared in its habit's stations file (`<dir>/.epr-meta/<habit>.stations.md`) and addressed `<habit>/<name>`; a plan line refers to it (see `station-keeping`). An unnamed `**Step N:**` checkbox is the author's draft and is not claimed; if it needs claiming, it is declared as a station first. A station is fulfilled only by the actor that claimed it: run the fulfil with the claiming session, never with `--as`:

`epr flow fulfill --on <habit>/<name> --report <path> --status <DONE|DONE_WITH_CONCERNS> --session <id>`

The acting session must hold the registered actor claim the commitment is bound to: a direct pin, carried by a claim made from that registered session, or one `--bind-actor` ruling on the commitment (`epr flow note --on <commitment cid> --kind ruling --bind-actor <claim cid> --session <id> --reason '...'`). The device's standing never satisfies it. When refused, the refusal prints the sequence that succeeds, in order: `epr actor claim --as <actor> --session <id>` (when the session holds no claim), `epr flow claim --on <habit>/<name> --supersede --session <id> --json`, then the fulfil with every original argument kept, `--commit` included, and `--on` set to the `commitment_cid` that claim printed; run them as printed. A `--bind-actor` ruling is offered only when the commitment carries no direct pin. The reclaim always appends a new commitment naming the one it supersedes, so it becomes the newest; the earlier claim stays as history. A fulfil applies only to a station's newest commitment, by address or by exact CID; history is reached by exact CID for notes and reviews only. If the station has several standing claims, the address takes the newest. A refused fulfil names the newest commitment, its state and the next step: fulfilled, it awaits review; accepted, it is done; claimed by another actor, take it over with `claim --supersede`. The verb writes `[x]` on the station's line in the checkout where it runs; never type that tick yourself. A box means fulfilled by a registered actor, and acceptance is read from `epr flow context`, not from the box. The observation verb for a non-discharging status keeps its targeting on a station: `--on <habit>/<name>`.

When you work out a cause, record it with `epr flow note --on <habit>/<name> --kind observation --reason '<what is the case> because <cause>'` on the station you hold, not on a file. Your report says what became of each open finding on the station: it became a named position, was superseded by a named finding, or was understood with no action. After `epr flow fulfill` its answer lists the findings left open on the station; before you hand back, disposition each with `epr flow note --on <habit>/<name> --kind observation|ruling --closes <finding CID> --reason '<became <policy id@version | guard | .epr-meta path>; superseded by <CID>; understood, no action: <why>>'`, and name in your report any you leave open, since fulfilment is never refused for an open finding.
