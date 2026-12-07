---
id: "backlog-ci-sweettest-target-cache-outlives-nix-shell"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Sweettest target cache outlives the nix shell that built it (stale build script → ENOENT)"
slug: "ci-sweettest-target-cache-outlives-nix-shell"
written: "2026-12-07"
author: "ci-failure-triage"
status: "wip"
priority: "high"
ci_status: in-progress
fingerprints: [1b6b9c047409]
jobs: [elohim-holochain/dev, elohim-orchestrator/dev]
relatedNodeIds: []
tags: [ci, elohim-holochain, dna-integration, sweettest, cargo-target, nix, holonix, infra]
cites:
  - https://jenkins.ethosengine.com/job/elohim-holochain/job/dev/1543/
  - https://jenkins.ethosengine.com/job/elohim-holochain/job/dev/1544/
  - https://jenkins.ethosengine.com/job/elohim-holochain/job/dev/1562/
  - https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1972/
  - https://jenkins.ethosengine.com/job/elohim-orchestrator/job/dev/2584/
  - elohim/holochain/dna/Jenkinsfile
  - elohim/holochain/dna/elohim/flake.nix
  - elohim/holochain/dna/elohim/flake.lock
  - scripts/ci/cargo-stale-build-script-heal.sh
  - scripts/ci/cargo-stale-build-script-heal.test.sh
  - genesis/orchestrator/manifests/ci-infra/nix-cache-pvc.yaml
  - "ci-orchestrator-recurring-anti-patterns-museum | History/ADR: CI / orchestrator recurring anti-patterns | sha256:6ae2432c01dd626f | path: genesis/docs/content/elohim-protocol/history/2026-06-02-ci-orchestrator-recurring-anti-patterns-museum.md"
---

## The failure

Stage "DNA Integration (bootstrap-steward)" of `elohim-holochain/dev`, in every
build from #1544 (checkout 3897ee1376, 2026-12-05) to #1562 (checkout
f9fdac5e52, 2026-12-07). #1562 console lines 1349–1358:

```
   Compiling bindgen v0.72.1
error: failed to run custom build command for `bindgen v0.72.1`
Caused by:
  could not execute process `/cargo-target/release/build/bindgen-63e225aaddda4122/build-script-build` (never executed)
Caused by:
  No such file or directory (os error 2)
warning: build failed, waiting for other jobs to finish...
error: command `…/cargo-1.95.0-…/bin/cargo test --no-run --message-format json-render-diagnostics --release` exited with code 101
```

The same directory hash appears in every failing build, and nothing else
compiles first: every other unit reads as fresh. The sccache stats read 0
compile requests, which shows nothing, because the stage unsets
`RUSTC_WRAPPER`. Ledger `1b6b9c047409`: seen 18, first build 1544, last
build 1561 when this entry was written. The six builds before #1544
(#1538–#1543) were green.

Every orchestrator run since then is red on it (`elohim-orchestrator/dev`
#2566–#2584): DNA fails, elohim and genesis are skipped by the upstream
failure, and edge refuses its deploy ("a fleet never rolls on an
unattested DNA"), holding its baseline at 501af520fe (2026-12-01).

## Verdict

**infra** (environment), not a code regression and not a flake. The range
that first failed touched nothing under `elohim/holochain/`.

## Root cause

1. **The DNA flake floats.** `elohim/holochain/dna/elohim/flake.nix` asks for
   `github:holochain/holonix?ref=main-0.7`; `flake.lock` still records
   `original.ref = main-0.6` (rev 2fec8bf, 2025-12-01). Nix re-locks holonix
   to the branch tip on every run. #1543 console line 215–217: `Updated input
   'holonix': 2fec8bf (2025-12-01) → a6cdfbd (2026-11-02)`; #1562 lines
   214–216: `→ a6153c5 (2026-12-04)`, with glibc `2.42-103` on PATH. The CI
   toolchain moved between #1543 and #1544 with no repository commit.
2. **The persistent target is keyed narrower than its inputs.** `/cargo-target`
   is the `sweettest-target-cache-holochain` PVC and only this stage mounts it
   (no pruner, `cargo-sweep` or second pipeline writes it; checked in the
   Jenkinsfiles, `scripts/ci/` and the ci-infra manifests). `/nix/store` is
   fresh per pod. Cargo's fingerprint for a build-script compile covers rustc
   and flags, not the linker or its glibc, so the cached `build-script-build`
   reads as built. bindgen's build script re-runs because it tracks
   `LIBCLANG_PATH`, which is a nix store path and moved. Executing it fails
   with ENOENT.

Which ENOENT is **UNVERIFIED** (the PVC cannot be read from here): either the
binary exists and its ELF interpreter (`/nix/store/…-glibc-2.42-67/lib/ld-linux-x86-64.so.2`
or similar) is absent from the new pod, or the file is gone. The first is the
likely one: the toolchain move lines up exactly with the first red, and cargo
re-creates the uplifted `build-script-build` hard link even for a fresh unit,
so a missing file with an intact fingerprint has no mechanism in the
repository. Nothing in the repository deletes files on that volume.

Self-heal before the fix: **none.** Each run re-locks to the same tip, finds
the same fresh-looking unit, and fails the same way.

Museum gate: kin to trap #5 (a persistent cache poisoned across a change it
does not key on), not that trap: sccache is not in this compile path. Not in
the museum yet. A candidate row if it recurs: "a persistent cache keyed
narrower than its inputs".

## Current decision

**Chosen: the heal** (coordinator, 2026-12-07), over the unpushed keyed-target
fix, because it heals under either hypothesis (binary gone, or binary present
with its interpreter gone) and reuses the warm target instead of starting a
cold one per toolchain.

- **Heal (this entry's fix).** The sweettest archive build runs through
  `scripts/ci/cargo-stale-build-script-heal.sh`. It heals only when every
  "failed to run custom build command" block in the output carries, inside
  that block, the never-executed signature and "No such file or directory",
  and the only other error line is the nextest wrapper's summary. It then
  removes the named crate's `release/build/<crate>-<hash>` and
  `release/.fingerprint/<crate>-<hash>` directories; when the named binary
  exists but its ELF interpreter does not, it also removes every regular
  executable under `release/build/*/` and `release/deps/` whose interpreter
  is absent, with its exact fingerprint (otherwise the retry would stop at
  the next such build script). It prints what it removed and why, and
  retries once. Containment: the target is resolved once with `realpath` and
  refused when it is `/`, the repository root or a parent of it, or when the
  profile, its `build/` or `.fingerprint/` is a symlink; each entry's
  resolved parent must be the resolved directory it was found in; sweeps run
  `find -P -xdev`, regular files only. A failed removal stops the heal with
  cargo's code and no retry; a failed `tee` never exits 0. Any other failure
  or a second failure exits as cargo did. The first run after landing
  recompiles what it removed, inside the 150-minute stage budget.

Two cause-level follow-ups, both open:

1. **Re-lock the DNA flake (needs a seat with nix and network).** Re-lock
   `elohim/holochain/dna/elohim/flake.lock` against `main-0.7` at the rev CI
   already runs (a6153c5137e524a3fd37515db39b3e9372822967), so the toolchain
   moves only by commit. This workspace has no `nix`, and a lock needs the
   `narHash` of every input. Until then each holonix push costs one healed
   rebuild instead of a red. Shard pods re-lock independently, so a holonix
   push between the archive build and the shards can still split their glibc.
2. **Key the target on the nix shell.** `fix/ci-sweettest-target-keyed-by-nix-shell`
   (a0e208490a, worktree `.worktrees/ci-sweettest-target-keyed`, 2026-12-05,
   not pushed) keys the target directory on the shell's store roots, with
   lock-coordinated pruning. It touches the same Jenkinsfile lines as the
   heal and would need rebasing onto it.

## Fix trail

- 2026-12-05: first triage (fingerprint `1b6b9c047409`, build #1544) wrote the
  cause and the keyed-target fix on `fix/ci-sweettest-target-keyed-by-nix-shell`;
  that branch and its copy of this entry were never pushed.
- 2026-12-07, branch `fix/dna-stale-build-script` from dev f9fdac5e52, commit
  878b945127: `scripts/ci/cargo-stale-build-script-heal.sh` and its test, the
  sweettest stage calls it, and the DNA manifest's `build-dna-wasm` sources
  name both files so a change to either dispatches the DNA pipeline. Local:
  `bash scripts/ci/cargo-stale-build-script-heal.test.sh` 9/9 (heals, fails
  again with exactly two runs, fails differently with one run and nothing
  removed, the signature mixed with a compiler error, the absent-interpreter
  sweep, a path outside the target, no target, usage); two mutants of the
  script each failed the test. `genesis/orchestrator` jenkinsfile-cps-scope,
  non-dev-publishes-nothing and dalek-advisory-guard 42/42;
  `scripts/ci/content-keyed-roll.test.sh` passes.
- 2026-12-07, Codex review (`genesis/local-dev/carry-1203/receipts/dna-stale-heal-review.md`)
  requested changes: deletion contained by lexical path only, classification
  over the whole log instead of per block, removal and `tee` failures
  swallowed. Fixed in one commit on the same branch; test 17/17, adding an
  empty target, a crate name with `/`, a symlinked `release/build`, a build
  script that ran and failed beside the signature, a different failure after
  the heal, a failed removal, a target resolving to `/` or the repository,
  and a failed `tee`. Three mutants (crate-name match, retry, symlink
  refusal) each fail the test. Not pushed; confirmation is the DNA job's
  green streak.
- 2026-12-07, closing check (`genesis/local-dev/carry-1203/receipts/dna-stale-heal-review2.md`,
  at `0a1d0f8901`): the three P1s closed. Codex held the branch on one more P1, that a failed
  `find` scan is discarded, so the retry can run and exit 0. The orchestrator ruled at 04:56Z that
  it is not a blocker: a retry that exits 0 is the second cargo run succeeding on its own, and a
  failed scan only means less was removed than could have been, so nothing false is reported. It
  is P2 here, with two others (below).
- 2026-12-07 05:10:25Z, landed on dev as `f7ae34cf8df2` in one attempt, four commits on
  `f9fdac5e52`: `878b945127`, `3311ddcd6f` (this entry), `0a1d0f8901`, and the empty
  `f7ae34cf8d` carrying the `[edge:roll]` mark (`genesis/local-dev/carry-1203/logs/land-dna-heal.log`,
  `ALL CLEAR (900s)`).
- 2026-12-07, confirmation: `elohim-holochain/dev` #1563 SUCCESS in 4,324 s on `f7ae34cf8df2`,
  the first green DNA build since #1543. Its log (the orchestrator read lines 1352 to 1401; lines
  1358, 1359, 1956 and 1982 re-read for this entry): the old error (`bindgen-63e225aaddda4122`
  build script never executed); the wrapper printed that the file exists but its ELF interpreter
  `/nix/store/avld9cdn23zab2ssl30h2r6444rqh6ms-glibc-2.42-67/lib/ld-linux-x86-64.so.2` is not in
  this shell; it removed 524 stale paths under `/cargo-target` (build and fingerprint directories
  of bindgen, rayon-core, fs-err, iroh-dns, anyhow, aws-lc-rs, wasmer, holochain_sqlite and
  others) and retried once; line 1956 reads `the retry succeeded after removing the stale build-script state` and line 1982 `DNA Integration: PASSED`. So the first hypothesis
  above, the binary present and its interpreter gone, is now verified from the heal's own output.
  Orchestrator #2585 on the same commit finished UNSTABLE (all four pipelines delivered), the
  first orchestrator run not red since #2565.

## P2s left by the closing check (2026-12-07)

1. A failed `find` scan is discarded; print it as a warning line.
2. The check-then-remove gap: a symlink swapped in between the containment check and the removal
   could win it. Left as P2 because only this pipeline writes the volume.
3. Tests for a symlinked `release/` and a symlinked `.fingerprint/` directory.

The two cause-level follow-ups above (re-lock the flake; key the target on the nix shell) stay
open. The re-lock needs a seat with nix and network.
