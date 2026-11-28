---
id: 2026-11-28-gate-root-coverage-findings
title: "Can a trusted runner gate a candidate tree through GATE_ROOT? Not today"
date: 2026-11-28
---

# Can a trusted runner gate a candidate tree through GATE_ROOT? Not today

**Question.** Carrier slice 3 would run the gate runner from a trusted execution root against the
candidate's worktree, by setting `GATE_ROOT`. Every piece of gate code would then come from the
trusted root, and every input from the candidate, except the recipe under test. The companion page
`2026-11-28-carried-verdict-producer-seam-findings.md` recommended this. This page checks whether it
works today. It also answers the brit `build put` question.

**How this was established.** A read-only audit of the code on dev at 469bdb8eb on ethosengine,
2026-11-28. Nothing was run. The author checked these citations against the files: the ROOT
definition, the run-local-gate.sh spawn, the rust-style spawn, pool-lib, the ledger path,
`.ci-ignore`, run-local-gate.sh's sources, the Task artifact and the `just gate` recipe. Other line
numbers are the audit's.

## Verdict: GATE_ROOT is a fixture switch

The code says so: `// GATE_ROOT lets a fixture repository drive the CLI (the a2o pin-attestation
story)` (`gate-runner.mjs:43-46`). Every caller that sets it is a test or fixture.

With `GATE_ROOT` set, the data reads mostly follow the candidate: the manifest registry, the git
objects that make up the key, the brit notes, slot naming and the flow writes. The code does not
follow. Below the runner, every executable step is taken from the candidate's working tree:

- **The gate's own scripts.** `run-local-gate.sh` (`gate-runner.mjs:2008`, and `:1423` for
  `--recipe`). That script then sources the candidate's `pool-lib.sh` and runs the candidate's
  `gate-tap.mjs` (`run-local-gate.sh:29-31`, `:44-48`).
- **Code that runs before the recipe.** `rust-style.sh` (`gate-runner.mjs:1504-1507`) builds and
  runs candidate Rust code first, for every cargo project. `pool-lib.sh` is also sourced for the
  slot path (`:592-596`).
- **The ark Task path.** The Task artifact is the candidate's `run-local-gate.sh`
  (`gate-task.mjs:191`), and the ark binary comes from the candidate's slot (`:78-83`).
- **The gate recipe itself.** `just gate` runs `{{root}}/genesis/orchestrator/gate-runner.mjs`
  (`justfile:23`, `:36`), which is the runner beside that justfile. So running it in the candidate
  runs the candidate's runner. That is today's carrier (`held-tool-watch:1229-1230`), and also
  `gate-carry.mjs:306`.

Some inputs and policy come from the wrong tree:

- **Policy from the candidate.** `pool-policy.json` is read from the candidate: the cargo
  environment, which gates may be reused or narrowed, and `gate_on_red` (`gate-runner.mjs:451`,
  `:515`, `:1521`, `:1715`; `gate-preflight.mjs:73`). The cycle ceilings in `measures.yaml` come
  from it too (`:1484`). So the candidate declares its own reuse eligibility.
- **Inputs from the trusted root.** `.ci-ignore` is the root's own (`ci-ignore.mjs:25-26`).
  The fleet-roll check reads the root's policy and manifests (`fleet-roll-guard.mjs:90-91`).
  `just gate` computes the changed files and `GATE_LIVE_REF` from its own directory
  (`justfile:21`, `:27-35`).
- **Inherited GIT_\* variables.** Git calls use `cwd: root` and inherit the environment. `GIT_DIR` and
  `GIT_WORK_TREE` are scrubbed only for the recipe child (`gate-runner.mjs:534`). The pre-push hook
  exports both (`.husky/pre-push.bash:60-62`), so a runner started under a hook reads the hook's
  repository.
- **Toolchain choice from the candidate.** `rustc -vV` runs in the candidate's project directory
  (`gate-evidence.mjs:368`), so the candidate's `rust-toolchain` file picks the rustc. `cargo
  metadata` runs in the candidate too (`cargo-affected.mjs:19-27`), so its `.cargo/config.toml`
  applies before the recipe starts. The existing `execution` option would move these to a trusted
  directory; only held-tool-watch passes it (`:673-674`).
- **Writes into the main checkout.** When the candidate is a worktree, several writes land in its
  repository's main checkout:
  - the tracked `.claude/data/architecture-findings.jsonl` (`gate-runner.mjs:602-606`);
  - the verdict crossing (`gate-evidence.mjs:1148-1215`);
  - the live-run directory (`gate-live.mjs:120`).

## So the slice is bigger than a switch

Making a trusted runner gate a candidate takes four changes:

1. **Draw the machinery line.** The scripts `run-local-gate.sh`, `gate-steps.sh`, `cargo-lint.mjs`,
   `pool-lib.sh`, `gate-tap.mjs` and `rust-style.sh` are hashed into the key, which argues they are
   under test. But they also enforce slot ownership and the cargo environment, which argues they are
   machinery. That line is a design ruling. Where they are machinery, they come from the root:
   `gate-runner.mjs:1423`, `:1504`, `:594`, `:2008`; `gate-task.mjs:78`, `:118`, `:191`;
   `run-local-gate.sh:29`, `:44` (from the script's own directory); and the `_gate-*` recipes'
   `{{justfile_directory()}}` references.
2. **Read policy from the trusted root**, as held-tool-watch already does (`:666-668`).
3. **Read the wrong-tree inputs from the candidate:** `.ci-ignore`, the fleet-roll inputs and the
   changed-file list.
4. **Isolate the runner:** scrub `GIT_*` from its own git calls, run the toolchain probes from a
   trusted directory (pass `execution`), and bind the main-checkout writes explicitly.

That is a change to the gate runner across about a dozen sites in five files. It is in the
integrator's code and it rolls nothing.

**A cheaper first step.** Because of the next section, a trusted runner alone still would not make a
carried verdict trustworthy. The candidate's recipe runs with the device user's rights. So the
first producer step can be the carrier-written record alone: carry-watch writes, after the recipe
exits, a record of the grant, closure, commit, the attestation's signed `inputsHash`, `builtAt` and
`agentId`, and `exec_root` (superseded by the integrator's ruling of 2026-11-28: the record matches the attestation by its signed body's fields, `inputsHash`, `builtAt`, and `agentId` when the verdict carries one, not by `attestationId`; the final slots are on the carrier design page). It writes it from
trusted code, and the gate's exit status is what carry-watch itself observed. The lander admits
only against that record (the integrator's call of 2026-11-28). The trusted-runner work above then
narrows what the candidate can forge, rather than being what makes admission safe.

## brit `build put` and a commit that is not HEAD

`build put` signs whatever it is given. The commit, the inputs hash and success all come from the
caller's flags. `put_build_ref` only resolves the commit to an object in the repository
(`brit-epr/src/elohim/refs.rs:466-475`). In the code read, nothing in that path compares it to HEAD or to the working tree.

The signed body (`brit-build-ref/src/build_cmd.rs:96-110`) carries the manifest CID, step, inputs
hash, output CID, agent id, hardware, duration, `builtAt` and success. **It does not carry the
commit.** Which commit an attestation belongs to is "the notes tree's, not the signer's"
(`refs.rs:481`). So a valid signed attestation can be placed against a different commit without
breaking its signature.

A lander that admits by attestation must therefore check the commit against something signed
elsewhere, such as the carrier record above. A signature check alone is not enough.

## The integrator's rulings on this page (2026-11-28, integrator's derivation, to go to the steward with the 2b questions)

1. **Machinery, not recipe under test.** These come from the exec root on a carried run:
   `run-local-gate.sh`, `gate-steps.sh`, `cargo-lint.mjs`, `pool-lib.sh`, `gate-tap.mjs`,
   `rust-style.sh`, `gate-runner`, `gate-evidence`, `gate-task`, the justfile gate recipes and
   `pool-policy.json`.

   A candidate that changes any of them can still be tested, but its verdict is not admissible as a
   carried verdict: the lander runs that gate itself. Sibling reuse already has this rule, and its
   list is reused: `SIBLING_REUSE_GOVERNANCE_PATHS` (`gate-evidence.mjs`).
2. **The carrier-written record comes first**, written by carry-watch after the recipe exits, with
   the exit status carry-watch observed. It carries `machinery=exec-root|candidate` and the exec
   root's commit. The lander admits only `exec-root`.

   Until the sites above are changed, every record says `candidate`, honestly, and is refused.
   Nothing is admitted on a promise.
3. **brit's attestation.** The lander matches the verdict's commit, and the attestation's signed fields
   (`inputsHash`, `builtAt`, and `agentId` when the verdict carries one), against the carrier record,
   and never takes the commit from the signature (superseded by the integrator's ruling of 2026-11-28: the record matches the attestation by its signed body's fields, `inputsHash`, `builtAt`, and `agentId` when the verdict carries one, not by `attestationId`; the final slots are on the carrier design page). That the signed body should carry
   the commit is filed for the brit lane (backlog `steward-device-arrival-open-items`, row 137).
4. **Data must follow the candidate.** `.ci-ignore`, the fleet-roll inputs and the changed-file list
   are data, so they follow the candidate, in the same slice. (Scrubbing `GIT_*` for the runner's own
   repository reads is NOT part of the carried slice: correction (d) below shows the carrier's
   environment carries none, and the inheritance bites only runs started under pre-push. It stays a
   pre-push follow-up.)
5. **What a carried run writes.** It writes only its own run log, the carrier record and the
   verdict crossing. It writes nothing in another session's working files (see the table below).

### What `SIBLING_REUSE_GOVERNANCE_PATHS` holds, and what it lacks

It holds `COMPILER_GATE_INPUTS` (`cargo-lint.mjs`, `gate-steps.sh`, `pool-lib.sh`,
`gate-evidence.mjs:449-453`). It also holds `gate-evidence.mjs`, `gate-runner.mjs` and the glob
`genesis/orchestrator/gate-*.mjs`, which covers `gate-tap`, `gate-task`, `gate-live`,
`gate-preflight`, `gate-oracle`, `gate-attest`, `gate-cycle` and the rest. The remaining entries are
`suite-run.mjs`, `suite-reads.json`, `suite-inventory.mjs`, `suite-skips.mjs`, `pool-policy.json`,
`elohim/eprfs/eprfs-peer/**`, `epr-cli/src/peer.rs` and `.claude/epr-meta/measures.yaml`.

**Machinery this audit found that the list lacks.** Each runs or decides on a carried gate. Paths are
under `genesis/orchestrator/` unless stated.

| file | why it is machinery |
|---|---|
| `run-local-gate.sh` | spawns every recipe |
| `rust-style.sh` and `rust-style/**` | the checker crate, built and run before every cargo recipe |
| `justfile` (the root's) | holds the `gate` and `_gate-*` recipes |
| `ci-ignore.mjs` | the selection filter's code |
| `cargo-affected.mjs` | `cargo metadata` and rustc for selection |
| `crate-keys.mjs` | key inputs |
| `device-epr.mjs` | which epr writes the verdict |
| `graph-walker.mjs`, `manifest-utils.mjs`, `pipeline-registry.mjs` | manifest loading and selection |
| `scripts/brit-attest.mjs` | attestation reads |
| `fleet-roll-guard.mjs`, `doc-cut-guard.mjs`, `c-baseline.mjs` | the preflight checks |
| `enrich-sample.mjs` | runs when `GATE_ENRICH_SAMPLE=on` |

**Cost of the justfile line.** The `justfile` entry is whole-file. So any change to any root recipe
would make every gate non-carryable for that candidate. A narrower test is possible: compare only the
gate recipes in `just --dump` of the base and the candidate, as `gate-recipe-key.mjs` already reads
them. That narrowing is a choice for the slice.

**Not machinery.** These are data and follow the candidate (ruling 4): `.ci-ignore`, the
`build-manifest.json` files, and the step sources.

### What a carried run writes today, and what it should write

| write | where today | on a carried run |
|---|---|---|
| live-run log (`gate-live`) | the main checkout's `.eprfs/status/gate-live` (`gate-live.mjs:120`) | keep: it is this run's own log, which live failures and carry-watch's yield checks read |
| verdict crossing (`gate-verdict@1`) | the device channel store (`gate-evidence.mjs:1148-1215`) | keep, with the carrier record beside it |
| carrier record | (not built) | write, from carry-watch, into the device channel store |
| brit build attestation | the repository's build notes (`gate-evidence.mjs:1089-1102`) | keep; the lander matches it to the carrier record |
| `.claude/data/architecture-findings.jsonl` (tracked) | the main checkout (`gate-runner.mjs:602-606`) | do not write: a tracked file in another session's working tree |
| cycle observation and readings | the candidate's `.eprfs` (`gate-cycle.mjs`, `gate-runner.mjs:1081`) | skip, or bind explicitly; they would vanish with the carry worktree |
| ark Task state | the candidate's `.eprfs/status/ark` (`gate-task.mjs:152`) | fine: it is removed with the worktree |
| `.gate-owner` in the cargo slot | the shared slot (`run-local-gate.sh:60-61`) | keep: slot ownership needs it |
| enrich-sample child | runs the main checkout's code (`gate-runner.mjs:921`) | off on a carried run |

## The integrator's reader on this page (2026-11-28), and what it changes

The reader opened every line reference against dev 469bdb8eb. It found the page accurate on its
central claims, and corrected five wordings:

- **(a) The verdict's `agentId`.** `buildPutIdentity` (`gate-evidence.mjs:1122-1135`) would take it from
  the put's JSON stdout, but at the pinned brit `build put` prints a bare CID (`build_cmd.rs:116`), so
  the verdict carries no `agentId` today. The signer read is `signerIdentity` (`:396-417`).
- **(b) run-local-gate.sh's sources.** It sources `pool-lib.sh` and `gate-tap.mjs` from `$repo_root`,
  which is its argument. Its own directory is only a fallback when `gate-tap.mjs` is absent
  (`run-local-gate.sh:46`).
- **(c) The changed-file list.** It is built (`justfile:27-35`) only for `target=changed`. The
  carrier passes a project name, so this does not reach a carried run.
- **(d) Inherited `GIT_*`.** `gateChildEnv` is also the environment of the rust-style child
  (`gate-runner.mjs:1506`). The carrier's own environment carries no `GIT_*`, so this bites runs
  started under pre-push, not carried runs. It is not part of the carried slice.
- **(e) Re-placing an attestation.** Placing it against another commit is mechanically possible, but
  the signed body carries `inputs_hash`, which is the closure key. So a re-placed note matches only a
  commit with the same closure, which is what reuse permits anyway. The lander still matches the
  commit and the attestation's signed fields against the carrier record; 2b need not do more (superseded by the integrator's ruling of 2026-11-28: the record matches the attestation by its signed body's fields, `inputsHash`, `builtAt`, and `agentId` when the verdict carries one, not by `attestationId`; the final slots are on the carrier design page).

**suiteDecision, traced by the author: it cannot turn a red into a green.** For a suite's named half,
`suiteDecision` (`suite-inventory.mjs:442-463`) reads the result file the attempt wrote. The status
comes from the process alone: 0 only when `exit === 0` and there is no signal. A missing or
mismatched result verdict turns a passing exit red (`:445-447`). Every other check decides only
whether the pass or red is recorded (`:449-462`): expected against written fields, HEAD moved,
declared paths changed. The candidate's `suite-reads.json` and `suite-skips.mjs` feed only
`expected`, so they too affect only recording.

So the written result adds no power beyond the exit status, which the recipe under test controls by
definition. On this axis a trusted runner is enough. Changing the tests themselves is not a carrier
hole: it changes the commit, and the key with it.

**Gaps the reader found:**

- **(1)** The suiteDecision point above, now traced.
- **(2)** The carrier never calls `siblingGovernanceChange`, so `held-tool-watch` does not decline a
  candidate whose diff touches gate machinery.
- **(3)** The toolchain pin `RUSTUP_TOOLCHAIN` comes from the candidate's `pool-policy.json` `"*"`
  entry through `gateChildEnv`.
- **Two more files for the governance list:** `genesis/agentic/bin/held-tool-watch` and `.ci-ignore`.

**Not gaps (closed).**

- The carrier's `worktree add` runs with `core.hooksPath=/dev/null`, and attributes and LFS disabled
  (`held-tool-watch:1393-1400`).
- It runs no `pnpm` and no `just dev prep`.
- The justfile has `dotenv-load` false, no imports and no top-level backticks.
- gate-runner imports only node builtins and relative modules.

**Size, corrected.** Not "about a dozen sites in five files", but about ten files and two dozen
sites, plus the suite inputs. The files are `gate-runner`, `gate-task`, `run-local-gate.sh`, the
`justfile`, `gate-evidence`, `cargo-affected`, `gate-preflight`, `ci-ignore`, `fleet-roll-guard` and
`gate-live`. Parameterising the justfile's root collapses its 59 references into one.

**Order (the reader's, adopted by the integrator):**

1. **The carrier-written record.** Trusted carry-watch writes it after the recipe exits. Its fields
   are the observed exit status and its time, grant, closure, the attestation's signed `inputsHash`,
   `builtAt` and `agentId`, commit, exec-root commit, and `machinery`, which says `candidate` today
   (superseded by the integrator's ruling of 2026-11-28: the record matches the attestation by its signed body's fields, `inputsHash`, `builtAt`, and `agentId` when the verdict carries one, not by `attestationId`; the final slots are on the carrier design page). The record's shape is agreed byte for byte with the
   reader that 2b's `admit-verdict` builds.
2. **Extend `SIBLING_REUSE_GOVERNANCE_PATHS`, and have the carrier decline a candidate whose diff
   touches it.** This closes the machinery-edit route now. It is its own commit, and it needs a
   second-device run before it counts as met. The `justfile` entry takes the narrower form chosen by
   the integrator: the gate recipes compared as `gate-recipe-key.mjs` reads them from `just --dump`,
   not the whole file.
3. **Policy from the trusted root:** `pool-policy.json` including the toolchain pin, `measures.yaml`,
   and the suite expectations. The cheaper refusal form comes first: the carrier refuses a candidate
   whose policy differs from the trusted root's.

The runner work of the earlier sections comes after these three.

## Not checked

- Whether ark's Task child sees the same `GIT_*` scrub as the direct child.
- How `epr peer verdicts` presents a carried row on a sibling.
- Whether brit's notes ref for a worktree and its main checkout is one ref. The audit says they
  share the common git directory.
