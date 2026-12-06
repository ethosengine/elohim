---
epr-meta-version: 1
id: elohim-orchestrator-governance
covers: subtree
purpose: >
  The CI/CD orchestrator. It is the one pipeline that receives GitHub webhooks: it walks every
  build-manifest.json into a dependency graph, selects and orders the pipelines a change needs,
  and dispatches them, and it keeps the per-run predicted/actual build-graph artifacts. It also
  hosts the local gate runner behind `just gate` and pre-push, the manifest schema and validator,
  the Jenkins helper scripts, the rendered k8s manifests (manifests/) and the per-human deployment
  records (data/). It hosts the habit atoms for end-to-end delivery (the promise that a push
  reaches every pipeline it planned within a bounded wall clock) and for submodule pin
  attestation. It carries no author-time rule: the drift this tree has suffered is arithmetic, not
  a lexical pattern — a downstream budget growing past the parent's, or a dependency edge that
  serialises levels. Tests guard that (pipeline-budget.test.mjs, validate-only-pipeline.test.mjs)
  and so do the habits' live checks, not an edit-time predicate.
rules:
  - id: orch-record-mjs
    policy: record-and-judge-are-native@1
    when:
      write: "*.mjs"
      new: true
      contains-any: ["appendFileSync(", "write_json_atomic", "state.json", "deadline =",
                     "monotonic() >=", ">= bound", "> bound", "age <= ", "age > "]
  - id: orch-record-sh
    policy: record-and-judge-are-native@1
    when:
      write: "*.sh"
      new: true
      contains-any: ["appendFileSync(", "write_json_atomic", "state.json", "deadline =",
                     "monotonic() >=", ">= bound", "> bound", "age <= ", "age > "]
  - id: orch-record-py
    policy: record-and-judge-are-native@1
    when:
      write: "*.py"
      new: true
      contains-any: ["appendFileSync(", "write_json_atomic", "state.json", "deadline =",
                     "monotonic() >=", ">= bound", "> bound", "age <= ", "age > "]
  - id: orch-held-mjs
    policy: held-state-is-the-incident@1
    when:
      write: "*.mjs"
      new: true
      contains-any: ["tool_use", "approval-evidence", "pending-approval", "held-state", "held_state",
                     "\"held\"", "'held'", ".held"]
  - id: orch-held-sh
    policy: held-state-is-the-incident@1
    when:
      write: "*.sh"
      new: true
      contains-any: ["tool_use", "approval-evidence", "pending-approval", "held-state", "held_state",
                     "\"held\"", "'held'", ".held"]
  - id: orch-held-py
    policy: held-state-is-the-incident@1
    when:
      write: "*.py"
      new: true
      contains-any: ["tool_use", "approval-evidence", "pending-approval", "held-state", "held_state",
                     "\"held\"", "'held'", ".held"]
---
# genesis/orchestrator — CI controller and governance package

What belongs here: the orchestrator's Node modules, each with a `*.test.mjs` beside it
(graph-walker, pipeline-registry, gate-runner, commit-tag-parser and the rest), the
`Jenkinsfile` and `build-graph.groovy`, `manifest.schema.json`, `environments/`, `scripts/`, and
the red-first `design-tests/`. `README.md` is the contributor guide. Commit tags, preview and
troubleshooting are documented there, not restated here.

The habit atoms here are projected into `genesis/manifests/habits.yaml` by
`.claude/scripts/habits-project.py`. Edit the atom, never the projection.

`covers: subtree` claims the directory. The two children keep their own manifests and rules:
`manifests/.epr-meta` (the rendered fleet manifests) and `data/.epr-meta` (deployments.json and
its resource-budget policies). No rule is added at this level. The orchestrator's drifts are
caught structurally, by its tests, `validate-manifests.mjs` and the Jenkinsfile size check.
`CI_RELIABILITY.md` is a single dated note; if dated incident notes recur at this root, they take
a dispatch route to the timeline backlog.

The same two advisory policies are bound here for `*.mjs`, `*.sh` and `*.py` (`record-and-judge-are-native@1`, `held-state-is-the-incident@1`; they never block). The reasons and the limits of the rule are in `genesis/agentic/.epr-meta/manifest.md`, section "One home for a record, many implementors". The orchestrator-specific line: a gate script is a thin caller of a native read. It enforces a local monotonic clock and does not compute a settlement or a deadline another device must agree with; `gate-carry-claim.mjs` is the case that prompted it (the native carry decision is `epr flow intend --carry-decision`).

`GATE_READ_SELECT=off|shadow|add` (default `off`; `gate-runner.mjs` `reportDeclaredReadSelection`, `gate-input-audit.mjs` `declaredReadSelection`, `gate-read-recipe.mjs`) proposes a gate whose recipe runs a test that reads a changed path. `shadow` prints and decides nothing. `add` may only add a gate to the ordinary selection. It never removes one. The rule is union: under `add` a push behaves exactly as an `off` push whose ordinary selection had included the added names (orchestrator, 2026-12-06). So a docs-only push can become a gated push, every check a selected gate brings (preflight, compose, receipts, attestation, sweettest, PVC, carry, hand-over misses) applies to an added one, and an added gate that cannot run on the device, or runs red, refuses the push like any selected gate. Any failure inside selection gives back the unmodified selection. The pre-push hook (`read_select`) asks once per push, before its early returns. Shadow discards the selector's output. Add takes it only whole: the selector exits 0, its last line `read-select-end N` counts the N names above it, and every name is listed by `gate-runner.mjs --list`. The selector and the listing share one 60 s deadline (`GATE_READ_SELECT_DEADLINE_S`; the selector measured 4 to 8 s and the listing 1.6 s) and each may print at most 64 KiB. A non-zero exit, a signal, the deadline, the cap, a count that is not a plain decimal of at most four digits equal to the names, one unknown or malformed name, or a failed listing adds nothing and prints one stderr line: exactly `off`. Valid names, de-duplicated, seed the selection, so no early return is taken while it is non-empty. The ordinary selection (taken with the runner's own read selection off) runs first, the added names not already in it follow in the selector's cost order, and the hook has no other read-select branch (`read-select-hook.test.mjs`, an equivalence test against `off`). The hook is not pinned in `gate-bootstrap-inventory.json`, so a change to it re-keys no gate and no pin checks its bytes. What it cannot see is the line between a reader it can prove and one it misses. A miss leaves the ordinary selection to stand; it is not evidence that no gate reads the path:
- Only pre-push and `--changed-file-list` run it. `--target` (a direct `just gate <project>`) never does, and a standalone changed-list caller must pass the unfiltered paths itself (`--read-select-unfiltered` with `GATE_CHANGED_FILES`).
- Only declared reads count: a `// gate-reads` line in a `.rs` file outside submodules, or a read listed in `suite-reads.json` for the named orchestrator suite. Inferred reads, undeclared reads, reads in non-Rust code outside the named suite, and anything inside a submodule are not examined. Projects with no cargo step sources, and `orchestrator-tree`, are listed as outside the scan.
- The recipe must be a form this tree reads statically: `[cd <dir> &&] cargo test …`, `gate-steps.sh` test legs, or the reviewed eprfs scripts pinned by hash. Other shell, a wrapper, `--exclude`, a cargo `--target <triple>`, `--exact`, ignored-test flags, or more than one filter give a candidate and no addition.
- The witness is lexical. It needs a direct call chain, inside one module of one file, from an enabled `#[test]` (attributes only `test`, `cfg(test)`, `cfg(feature = "<enabled>")`) to the read. That file is the target's root or a plain `mod <name>;` sibling of a lib or bin root. Calls across modules or files, duplicate function names, `#[path]` modules, a crate-level `#![cfg]`, and any other attribute (`#[ignore]`, `#[should_panic]`, `#[tokio::test]`) give no witness. A call the test never reaches at run time (a branch not taken) still counts.
- A test filter and `--skip` match as libtest matches them: a substring of `<sibling module>::<inline modules>::<fn>`. The tests are ten synthetic fixture recipes plus the two committed eprfs forms (`live_corpus_` as a filter and as `--skip`), on a fixture lib target.
- Directory and `**/<name>` declarations cover every file below the directory, or every file with that basename. One documentation edit can therefore add a long gate. Measure the worst case for one file before changing the default.

The default stays `off` (orchestrator ruling, 2026-12-06). Reasons: the cost, since common files each add eprfs at about 40 minutes (measured worst case: at most two gates per file, 2,537 s at p90; only orchestrator, eprfs, eprfs-live-corpus and elohim-ark can ever be added); an added gate's device-dependent red reds the push; and the witness is lexical. What would reopen it: cross-device runs that show useful detections, an added latency judged acceptable, and no refusal outside an added gate.

A test that reads this device's head epr declares `gate-reads: device-epr-head`. What is enforced: a read through `device-epr.mjs` (`deviceHead` or `resolveDeviceEpr`) during a gate recipe is recorded, with the store it resolved, and the gate runner turns a read of its own device store that the gate does not declare red, recording no evidence. A test in the named orchestrator suite gives device acts a fixture store (a `BIN_STORE` with a fake head), so the named gate stays free of the device-epr key; a test that must see the real device is a reader and belongs to orchestrator-tree, where it declares the read. A read by an inventoried gate program outside the tests it runs is a device act and is not observed: `gate-eprfs.sh` and `eprfs-ingest.sh` resolve the head to decide whether to ingest the built release, so they make that one call with the record variable removed (`env -u`), under a comment, in pinned bytes a review reads; keying it would end sibling reuse, since devices hold different head CIDs for one commit. Three reads are not observed, by accepted residual: a child that drops the record variable from its env, a detached descendant that appends after the runner collects, and a test that finds the bin store without `device-epr.mjs`.
