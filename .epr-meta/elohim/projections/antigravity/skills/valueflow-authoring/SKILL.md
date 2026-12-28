---
name: valueflow-authoring
description: "Orchestrate developer work on a station as an explicit REA valueflow: claim, produce, verify, fulfil, accept, rule and ratchet, with one command per verb and durable actor attribution."
metadata:
  runtime: antigravity
  sourceRuntime: elohim-agent
  master: package
  sourcePath: .epr-meta/elohim/packages/skills/valueflow-authoring.json
  packageKind: SkillPackage
governance: "epr:elohim-agent/skills/valueflow-authoring"
---

# Valueflow Authoring

Treat the REA authorship loop as the development process itself: claim, produce, verify, fulfil, accept, rule, ratchet, each on a station. A station is named work declared in its habit's stations file and addressed `<habit>/<name>`; declaring, reshaping, ordering and catching up stations is the `station-keeping` skill, and this skill begins once the station exists. The protocol verbs are the only designed friction; do not surround them with duplicate ledgers or prose that has to be reconciled later. Keep the standing WIP fence: at most two habits may be active at once.

There is no parameter ABI. The brief path, commitment, rulings in force, and base commit are the parameters. Pass them in every dispatch using this exact shape:

`Invoke skill X. Brief: <path>. Commitment: <habit>/<name>. Rulings in force: ... Base: <sha>.`

The next work for a session is the arrival line (`epr flow stations --arrival --session <id>`): the stations it holds, then the next unclaimed station under the active habits, not-waiting first.

## Continuing a sprint

If the brief starts from older work, use **Resume one unfinished feature** in `station-keeping`
before claiming. Reuse the previous comparison if its sources and evidence still match.
Follow incoming dependencies even when the arrival line shows no wait. Check the producing
station’s evidence for the result you need.
Carry the source section, backlog address where applicable, and outstanding check into the brief.
Coordinate an existing claim with its holder. Route fulfilled work to review or appointed acceptance,
and leave accepted scope closed. Claim only ready, unclaimed work in scope.

## Method

Each verb is one command or one dispatch. Do not combine verbs into an opaque script.

1. **Read the station.** `epr flow context <dir>/.epr-meta/<habit>.habit.md` gives its state, checks, lineage and what it waits on (`After:`). Work on a waiting station is allowed and shown, never refused. If the work has no station yet, declare it first with `station-keeping`; never claim a plan line by position to avoid declaring it.
2. **Claim.** Claim the station by its address, `epr flow claim --on <habit>/<name> --session <session> --brief <path>`, under a registered session (below). An unnamed checkbox in a plan is the author's draft, not a station, and is not claimed: work that needs a claim is declared as a station first. For appointed acceptance, use the registered-session sequence below. A claim with an explicit `--as agent:implementer@<model>` names a provider without an actor-claim binding, and a station refuses a fulfil made that way until the commitment is bound (below).
3. **Produce.** Dispatch one implementer with the `valueflow-implementer` skill and the exact dispatch prompt shape above.
4. **Fulfil.** For a discharging status, run `epr flow fulfill --on <habit>/<name> --session <session> --report <path> --status <DONE|DONE_WITH_CONCERNS>` once, as the claimant. The acting session must hold the registered actor claim the commitment is bound to, by either form: a direct pin, which a claim made from that registered session carries, or one `--bind-actor` ruling on the commitment (below). The device's standing never satisfies this. A refused fulfil prints the sequence that succeeds, in order, each line with the failing command's `--root`: `epr actor claim --as agent:<role>@<model> --session <id>` (when the session holds no claim; the role is the old claim's and the model this session's own, `<model>` to fill in when its envelope declares none), `epr flow claim --on <habit>/<name> --supersede --session <id> --json`, then the fulfil with every original argument kept (`--commit` and the rest) and `--on` set to the `commitment_cid` that claim printed; run them as printed, not shortened. A `--bind-actor` ruling is offered only when the commitment carries no direct pin. The reclaim always appends a new commitment naming the one it supersedes, so it becomes the newest; the earlier claim stays as history. A fulfil applies only to a station's newest commitment, by address or by exact CID; history is reached by exact CID for notes and reviews only. The verb ticks the station's box in the checkout where it runs; a box means fulfilled by a registered actor, so never type the tick.
5. **Verify.** Dispatch one reviewer with the `valueflow-reviewer` skill, the same brief and commitment, the rulings in force, and the base SHA. On a station the review follows the fulfil: its verdict names the station's newest commitment, which must already be fulfilled and unaccepted.
6. **Rule.** Record a binding decision once with `epr flow note --on <habit/name|exact commitment cid|plan> --kind ruling --reason '...'`.
7. **Ratchet.** Append one evidence delta line to the habit atom, then re-project the habit register once.

## Actor binding for appointed acceptance

Register the implementer, then claim without `--as`:

```bash
epr actor claim --as agent:implementer@<model> --session <session>
epr flow claim --on <habit>/<name> --session <session> --brief <path>
```

An explicit `--as` intentionally overrides `--session` and leaves the commitment
without a registered actor-claim pin. Inspect `epr flow context <scope-cid> --json`
for the exact commitment's native attribution eligibility before implementation
or appointment. Match the registered claim CID and original provider; a matching
actor name in prose is insufficient.

If an existing commitment is unbound, retain its bytes and CID and add only the
explicit attribution ruling:

```bash
epr flow note --on <exact-commitment-cid> --kind ruling --bind-actor <exact-registered-actor-claim-cid> --session <registered-session> --reason <text>
```

The named claim must be current for that session and its provider must exactly
match the original commitment. This cannot replace an existing direct pin or
resolve conflicting bindings. It grants attribution only; independent appointment
and acceptance remain separate. A fresh appointment must pin the binding ruling's
CID, so a later binding cannot validate an earlier invalid appointment. Never
rewrite its report or record a fulfillment to repair attribution; for an unbound
commitment the ruling, not a second claim, keeps its CID. The bounded shift launcher also checks this native eligibility
before starting work; see `genesis/agentic/SHIFT.md`.

## Resolving a station address

`<habit>/<name>` names one station. Each verb then reads only the station's newest commitment: `fulfill` takes it when it is a standing claim; a verdict, an appointment and an acceptance take it when it is fulfilled and unaccepted. Anything else refuses, naming the newest commitment and its state. Older commitments are history, reached by their exact commitment CID for notes and reviews; a fulfil by exact CID on history is refused. Observations keep their targeting, including an unclaimed station's intent. A station's acceptance also requires that its fulfilment was the bound claimant's own act and that the approving review's pinned registered claim names another actor in another session (the provider a review states is not used); otherwise it reads `not established` with the reason. There is no `epr flow accept` verb: an acceptance is `epr flow note --on <commitment|habit/name> --kind verdict --verdict approved --purpose acceptance --appointment <cid> --fulfillment <cid> --review <cid> --report <path> --session <id> --reason '...'`. Appointments and acceptances are recorded only in the main checkout's ledger: from a linked worktree they refuse and print the command with `--root '<main checkout>'`, the path shell-quoted; where the main checkout cannot be established (an unreadable `commondir`), they refuse with `cannot establish the main checkout` and never fall back to the worktree. The newest commitment on a station decides its state; every older commitment is listed as history with its own state. A station whose newest commitment sealed an earlier wording reads `stale: revalidate`; its commitments resolve as before, and a new claim carries the new wording. Clearing it is a ruling with `--wording <digest>` on the exact commitment (`station-keeping`, Reshape). Station state is this device's ledger, and a commitment's home device judges its acceptance. A seat on another admitted device of the same steward may review, appoint for or accept it: name the commitment by its exact CID under a registered `--session` claim; the act crosses as `station-record@2` and counts on the home device after its own checks, which name the independence criterion it met. Claim and fulfil a station on the device that will hold it.

## Brief and report frontmatter

Every `task-*-brief.md` carries `gap: <habit>/<name>` (the field keeps its old name and carries the station address) and `actor: agent:<role>@<model>` in YAML frontmatter. Every `task-*-report.md` carries those same fields plus `status: DONE|DONE_WITH_CONCERNS|NEEDS_CONTEXT|BLOCKED|HOLD` and optional `commits: [sha, ...]`. The PostToolUse observer mints the claim or fulfilment when the file is written (and an observation note for a non-discharging status), so a seat's terminal verb becomes a no-op fallback when the observer already recorded it. For appointed acceptance, inspect that existing claim's native actor binding before treating it as ready: the brief's `actor` field and an observer-created named claim do not prove a registered actor-claim pin. Preserve the existing record and use the explicit binding path above if necessary; do not mint a duplicate commitment.

## Do not

- Do not restate constants from the brief, plan, rulings, or repository governance in a dispatch prompt. Pass their addresses and let the seat read them.
- Do not write rulings only as prose in a progress file or report. The ruling note is the record; prose is a projection.
- Do not leave an anomaly met in flight in a report's prose. It closes one of two ways: as a claimed commitment with an owner and a date, or as a ruling note that says it is understood and needs no action and gives its two facts, the failure's history and the redundant path (or why none is needed).
- Do not exceed the WIP fence to make dispatch easier.
- Do not invent a parameter ABI around the prompt shape.
