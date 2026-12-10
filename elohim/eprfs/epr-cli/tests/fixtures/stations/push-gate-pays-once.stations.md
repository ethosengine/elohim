---
epr-stations-version: 1
habit: push-gate-pays-once
version: 1
---

Copied from the named stations that serve `push-gate-pays-once` in the two CI/CD plans on dev,
read at feeb71eb55 on 2026-12-10 (carry plan, then parent plan, each in plan order). The
titles and `Verify:` paragraphs are as the plans write them; the plan line's box and
`(serves …)` suffix are dropped, because a stations file names its habit and carries no state.

- **A** — eprfs-core slice 4 is what the gate keys on: a component's view can be asked for by its `.epr-meta` root, and ark's closure-metadata projection is retired

  Verify: the `P` vectors are green, and ark keys one task on a projected root of real source trees.

- **B** — gate selection resolves through `brit build affected`, with no `rakia` name left on the reuse path

  Verify: a reuse hit on a device with no `rakia` on PATH; with sibling worktrees present, a `sophia`
  change selects `elohim:build-angular`.

- **F1r-producer** — on a real push the gate hands ark a projected view of source trees and records `Use` and `Produce` events with quantities

  After: A

  Verify: a `basis: Computed` sibling row with its `Use` event, from a gate that ran as an ark task.

- **Fence-scope** — a governance-changing push refuses a sibling verdict only for gates whose own judge or recipe changed, ruled and adversarially reviewed before it is built

  Verify: a push that changes only a governance path reuses a sibling's green for each gate whose judge and recipe did not change, and the lander's log names each refusal's own cause.

- **CD-reading** — every gate and pre-push leg writes one row per run (its key or the written reason it has none, whether the key changed since its last green, ran, reused or skipped, and its seconds), and a native report reads them

  Verify: the report has been read for ten dev landings on shem and on ethosengine, and it names every step that ran with an unchanged key and every step with neither a key nor a reason.

- **CD-read-selects** — a file a gate declares it reads selects that gate

  Verify: in shadow, replayed against the diff of `cecab9d08`, the line names eprfs among the gates the read-set would add.

- **CD-always-run** — every leg that runs with no change test in front of it has a written reason, an owner and a retire-when, and a test fails for a leg with neither a key nor a reason

  Verify: the test fails on a fixture leg that has neither, and passes on dev with every such leg listed.

- **CD-no-fingerprint** — a gate that declares inputs and no steps gets a fingerprint over its declared inputs, so the gates withheld only for "no fingerprint" can be judged for reuse

  Verify: in shadow, each such gate prints a key that moves when a declared input is changed and holds when nothing it declares is.

- **CD-ci-stage-selection** — the orchestrator's Rust style stage and the other unconditional stages select on their whole comparison closure, and run when evidence is missing

  Verify: each orchestrator run's console prints a shadow line per stage saying whether it would have run, and for ten runs no stage it would have skipped differs in result from the run that was paid.

- **CD-key-moves** — for each enrolled gate a test mutates one declared input and one declared read and the key moves, and one reused verdict per dev landing is re-executed afterwards and compared

  Verify: the mutation test fails for a gate whose key ignores a declared read; a re-execution that disagrees with its reused verdict is a red finding on that gate's key.

- **CD-jenkins-shadow** — beside a gate's real reuse decision the runner prints whether Jenkins holds a green for that exact closure, and admits nothing

  Verify: on one landing the line prints for a closure Jenkins built in gate-only mode, and the landing's decisions are byte-identical with the shadow on and off.

- **CD-rust-style-once** — every cargo gate in a landing reads the same Rust style comparison, computed once for each baseline and tree

  Verify: one landing's log shows one comparison per baseline and tree, and the same verdicts as a run with the dedupe off.
