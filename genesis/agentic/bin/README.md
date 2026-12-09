# cargo target pool — operator notes

This directory holds the cargo target pool's hooks and operator CLI. Per-
worktree `target/` dirs each cost ~18GB of disk (storage 5.8G + doorway
7.7G + sweettest 4.7G). With 4 parallel worktrees on the same family
that's ~72GB; six abandoned worktrees on 2026-05-10 hit 100% disk.

The pool keeps a single shared `target/` per (family, workspace, profile),
so parallel agents on the iroh family share one `elohim-storage/target`,
one `doorway-service/target`, etc. Worktree stewardship cleans up
worktrees whose branches have already merged to dev.

**Design:** `genesis/docs/plans/cargo-target-pool-design.md`.

## How it works

- **Pre-flight (SessionStart hook).** `pool-preflight.sh` runs at every
  session start. It walks `.claude/worktrees/*` and classifies each
  worktree by branch state:

  | Classification | Action |
  |---|---|
  | **process CWD inside** (any classification) | `active-subagent` → left alone (race-safe override) |
  | branch merged to dev, clean status (`git status --porcelain` empty; ignored files do not count) | removed, after its flow store (the worktree's `.eprfs/status/` records) and its record folders (below) are archived; other ignored files such as `target/` are deleted. What survives and what a failure leaves: "Retiring a worktree" below |
  | branch merged to dev, dirty status | log to `orphan-worktrees.tsv` (deduped by wt+branch+class) |
  | branch active on origin | left alone |
  | branch not merged + not on origin | left alone (conservative; can't tell `deleted-upstream` from `never-pushed`) |
  | broken `.git` or missing dir | left alone |

  Then it computes the slot path for the current worktree's family and
  emits an `additionalContext` block telling the agent which
  `CARGO_TARGET_DIR` to set for each native cargo workspace.

  The preflight block also surfaces:

  | Trigger | Banner |
  |---|---|
  | volume ≥90% used | `!! CRITICAL DISK PRESSURE` with one-command cleanups |
  | volume ≥80% used | `!  Disk pressure` with prune suggestion |
  | legacy `target/` outside pool > 256MB recoverable | `!  Legacy target/` with `legacy-targets --clean --yes` |
  | stale incremental hash dirs >1GB | `!  Stale incremental` with `prune --stale-incrementals --yes` |
  | newly-created worktree since last preflight + free disk < estimate × 1.5 | `!! BUDGET SHORT` (or `!  Budget tight`) with pre-dispatch cleanup |
  | stale `node_modules` + old `.angular` caches > 2GB combined | `!  JS-cache pressure` with per-class clean commands |

- **Post-flight (Stop hook).** `pool-postflight.sh` re-runs stewardship
  to catch worktrees that finished during the session (typical case:
  agent merged its branch right before stopping). Idempotent; always
  safe.

- **Cargo concurrency.** Two agents on the same family share the same
  `target/`. Cargo's intra-target advisory lock (`.cargo-lock`)
  serializes their `rustc` invocations naturally — and that
  serialization is *desired*, since A's incremental fingerprints warm
  B's build. There is no per-cargo-invocation holder file in this
  design; the pool is hooks-only.

- **DNA / WASM workspaces are exempt.** `hc dna pack` canonicalizes
  `./target` and breaks if the artifact lives elsewhere (this regressed
  in shift `2026-05-09T16-30-orchestrator-clean-cascade`). Don't redirect
  WASM target dirs.

## Family detection

The hook derives the family for a worktree from the first of these that
answers:

1. `CARGO_TARGET_POOL_FAMILY` env var (override).
2. `<worktree-root>/.family` file (per-worktree pin).
3. A remembered step-4 result: `<git-dir>/cargo-pool-family`. The first
   time step 4 answers for a worktree, its result is written there
   (untracked, per worktree, removed with the worktree), and from then on
   this step answers first. So a branch rename, a hand-over under another
   prefix (`claude/<name>`, `self/<name>`), or a detached head in the same
   worktree keeps building in the warm family. To let the worktree follow
   its branch again: `rm "$(git rev-parse --git-dir)/cargo-pool-family"`.
4. The branch name: strip the first matching prefix of `feat/`, `feature/`,
   `fix/`, `chore/`, `worktree-`; the family is the remainder up to its
   first `-` or `/`, lowercased.
   - `iroh-pkarr` → `iroh`
   - `feat/iroh-phase12-manifest` → `iroh`
   - `worktree-iroh-parallel-stack` → `iroh`
   - `epr-phase-2b-batch-c` → `epr`
   - `dev` → `dev`
5. Sanitized worktree directory name (last-resort fallback; a detached head
   with no record lands here and writes no record).

## Operator commands

The `cargo-pool` script is on PATH (via devfile PATH addition).

```sh
cargo-pool status            # families table — disk + pressure indicators
cargo-pool steward --dry-run # preview stewardship; respects active-subagent override
cargo-pool steward           # apply stewardship now
cargo-pool key               # print slot path for current PWD; shows HWM if observed
cargo-pool estimate [wt]     # GB cost of next cargo in this worktree (uses HWM × 1.2)
cargo-pool watermark         # print observed peak size per slot
cargo-pool watermark update  # re-sample now (postflight does this automatically)
cargo-pool legacy-targets    # find target/ dirs outside pool; classifies native/wasm/typesrc/unknown
cargo-pool legacy-targets --clean --yes  # remove the `native` class
cargo-pool node-modules      # find node_modules; classifies stale/fresh/active/unknown
cargo-pool node-modules --clean --yes        # remove stale (default); --all for everything non-active
cargo-pool angular-cache     # find .angular caches; by age
cargo-pool angular-cache --clean --older-than-days 7 --yes
cargo-pool prune family iroh # nuke a family slot tree (interactive)
cargo-pool prune --older-than 7d --yes        # GC slot subdirs untouched > 7 days
cargo-pool prune --stale-incrementals --yes   # GC per-crate incremental hash dirs >3d old
cargo-pool prune --stale-incrementals --older-than-days N --yes
cargo-pool log -n 20         # tail steward.log
cargo-pool orphans           # deduped merged-dirty history + live dirty-no-process scan
```

### What each pressure command actually does

- **`prune --stale-incrementals`** walks `family/*/*/*/{debug,release}/incremental/*-<hash>/`
  and removes per-crate fingerprint dirs whose mtime is older than N days
  (default 3). These are the cargo-incremental remnants of source diffs from
  branches that have been merged and removed — Cargo never GCs them.
  Naive (mtime-only) — branch-aware variant deferred until naive proves
  insufficient.

- **`legacy-targets`** finds `target/` directories outside the pool root and
  classifies each:
  - `native`: under a known cargo workspace (`elohim/elohim-storage`,
    `doorway/doorway-service`, `steward/node`, `elohim/holochain/tests/sweettest`,
    `crates`). Safe to remove — pool will rebuild on next cargo invocation.
  - `wasm`: under `elohim/holochain/dna/*` or sibling of `dna.yaml`/`happ.yaml`
    or has `crate-type = ["cdylib"]`. **Never removed by `--clean`** — `hc dna
    pack` canonicalizes `./target` and would break.
  - `typesrc`: under `elohim/sdk/domains/*/types/*`. Small TS-codegen artifacts;
    not on the disk-pressure path; left alone.
  - `unknown`: anything else (e.g., workspace-root invocations bypassing
    `CARGO_TARGET_DIR`). Reported, not auto-cleaned.

- **`estimate`** sums per-workspace cost for every `NATIVE_WORKSPACES` entry
  present in the worktree. Prefers observed peaks (`<slot>/.peak-size`) ×
  1.2 safety margin; falls back to a sibling family's HWM for cold slots;
  falls back to hardcoded 10G cold / 3G warm when nothing is observed.
  Per-workspace breakdown labels each number with its source. Verdict is
  `ok` / `tight` / `short` based on free disk vs estimate × 1.5.

- **`watermark`** prints (or updates) the per-slot HWM file
  `<slot>/.peak-size`. Postflight (Stop hook) automatically samples after
  every session, so HWMs rise monotonically as builds get bigger. After ~5
  sessions of real activity the estimator is grounded in this workspace's
  actual cargo footprint rather than guessed constants.

- **`node-modules`** finds `node_modules/` trees outside the pool root and
  outside the sophia submodule. Classifications:
  - `stale`: pnpm-lock.yaml (or package-lock.json/yarn.lock) is newer than
    `.modules.yaml`. The install has drifted from the lockfile — reinstall
    needed anyway, safe to remove.
  - `fresh`: lockfile matches the install marker.
  - `active`: a process has CWD inside the *project directory* (parent of
    the node_modules, not the whole worktree — narrower than the cargo
    steward check, because a shell at the repo root would otherwise mark
    every sub-project node_modules as active).
  - `unknown`: no lockfile found nearby. Left alone.

  `--clean --stale` (default) removes only stale class. `--clean --all`
  nukes everything non-active. Either way, `pnpm install` is required in
  each cleaned project before the next build.

- **`angular-cache`** finds `.angular/` cache directories with size + age in
  days. `--clean --older-than-days N` removes those exceeding N days
  (default 7). Always safe — Angular CLI rebuilds on next start/build.

- **`orphans`** combines the dedup view of `orphan-worktrees.tsv` (merged-dirty
  history, one row per `wt+branch+class` tuple) with a live `git status`
  scan of every worktree, filtering out any whose CWD is held by a live
  subagent process. The live scan surfaces crash-recovery candidates without
  storing them.

## RAM guard (`ram-guard`)

The disk pool's sibling for memory. Evidence 2026-08-29 17:12Z: the workspace
pod hit `memory.max` (31 GiB) and, because the container cgroup carries
`memory.oom.group=1` (kubelet's cgroup-v2 default), ONE OOM event killed all
35 processes and PID 1 — the whole workspace restarted (mesh, agents,
terminals). The trigger was a `rustc` (4.3 GB) + seven `rust-lld` linkers on
top of three conductors (~1.2 GB RSS each).

Policy: `pool-policy.json` `ram` block. Store (PVC, outside the repo):
`$CLAUDE_CONFIG_DIR/ram-guard/{state.json,events.jsonl,guard.log,guard.pid}`.

Three layers, kernel first:

1. **Kernel steering** (re-asserted every tick): `memory.oom.group=0` (an OOM
   kills one process, never the workspace); `memory.high = memory_high_pct`
   of `memory.max` (the kernel throttles + reclaims in that band instead of
   killing); `oom_score_adj` builds → 1000, critical set → 0 (k8s default
   869), so even the kernel's own last resort picks a `rustc`, not a
   conductor or a `claude`.
2. **User-space shedder** — 2 s poll on the pod cgroup's COMMITTED memory
   (`anon+kernel+shmem+unevictable`; page cache is reclaimable and is not
   counted) vs `memory.max`: `soft` advisory · `high` shed tier1 (compile
   trees: cargo/rustc/rust-lld/cc/ld) newest first · `hard` tier1 → tier2
   (ng build/test, vitest, jest, tsc, esbuild, playwright, cucumber, eslint)
   → tier3 (ng serve, storybook, sonarqube-mcp, SonarLint, headless chrome).
   SIGTERM root-first, SIGKILL after `grace_seconds`, re-measure between
   kills. **Critical and unclassified processes are never shed** (checode/IDE,
   claude, holochain, hc, elohim-storage, doorway, mongod, shells, the guard).
3. **Agent notification** — `.claude/hooks/ram-guard.py`: SessionStart
   ensures the daemon (idempotent `start`) and prints one status line;
   UserPromptSubmit / PostToolUse banner sheds a session has not yet seen
   (per-session cursor under `seen/`) plus the pressure line at soft+;
   PreToolUse Bash denies NEW heavy work (heavy cargo, `just gate|test`, JS
   builders/test runners) at high/hard, advisory at soft, never on stale state.

```bash
genesis/agentic/bin/ram-guard start|stop      # detached daemon (setsid, flock pidfile)
genesis/agentic/bin/ram-guard status [--brief]  # = just status ram
genesis/agentic/bin/ram-guard plan            # what WOULD be shed at hard, right now (dry)
genesis/agentic/bin/ram-guard once --dry-run  # one tick, logs instead of signalling
```

Tests: `python3 .claude/hooks/tests/test_ram_guard.py`. Cheapest lever while
a build runs hot: `CARGO_BUILD_JOBS=4` (seven concurrent linkers was the
spike), one feature-set clippy at a time while conductors are up.

## Retiring a worktree (`worktree-retire`)

A worktree's **flow store** is its `.eprfs/status/` directory. It holds the records `epr flow`
wrote while work ran there (claims, fulfilments, verdicts and notes), and Git does not track it.
Removing a worktree deletes the store, so those records are lost unless it is archived first.
Archived stores live in the main checkout under `.eprfs/status/retired/<worktree>-<time>/`. The
design is section 7.1 ("Archiving at removal") of
`genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md`.

Two paths archive a store before they remove its worktree:

- **Pool cleanup** (the pre-flight and post-flight hooks above) does it without being asked, but
  only for worktrees under `POOL_WORKTREES_DIR` (default `.claude/worktrees/`) whose branch is
  merged to dev, whose status is clean and that no process works in. It leaves every other
  worktree alone, including unmerged or dirty ones in its own directory.
- **`worktree-retire`** does it for one linked worktree you name, wherever it lives. Hand-made
  worktrees in this repository live under `.worktrees/`, which pool cleanup never visits, so a
  finished `.worktrees/` worktree is retired with this command; nothing removes it otherwise. It
  also works on a pool worktree that pool cleanup leaves alone.

A bare `brit worktree remove` (or `git worktree remove`) still deletes the store unread.

**What survives, and what is deleted** (for both paths). Committed work survives on its branch. The store survives
in the archive, and so do the report and evidence files its records name: records name a file by
its path (`report-path:`) or by the content hash of its text (`evidence:`, `report-cid:`), and the
matching files in the worktree are copied into the archive's `files/` under the same relative
paths. The **record folders** hold campaign state and durable receipts: every folder named
`local-dev/` at any depth (most often `genesis/local-dev/`), and `genesis/a2o/reports/`. One is
copied, whole and only when it holds at least one file git ignores (a wholly tracked folder is
already in history), into the archive's `kept/` under the same relative path, before anything
moves. If that copy fails, the partial copy is removed and nothing else changes: `retired/` holds
nothing new. The list is `POOL_RECORD_DIRS` in `pool-lib.sh`. Every other ignored file (`target/`, `node_modules/`, other
scratch output) is deleted, by design.
`worktree-retire` refuses rather than delete anything else: tracked changes, untracked files that
are not ignored, and commits on a detached HEAD that no ref holds each stop it. Pool cleanup leaves
such worktrees in place. When archiving fails, a failure at step 1 leaves the worktree untouched and
a later failure leaves a tombstone, for both paths (see "After exit 3").

**Prerequisites.** You need `bash`, `git` and `python3` on PATH. The worktree must be on the same
filesystem as the main checkout. Give the worktree's path relative to where you run the command,
or absolute; the command finds the main checkout itself.

**Rehearse first, then retire.** The example runs from the main checkout only so the relative paths
resolve; any directory works if the paths do:

```bash
genesis/agentic/bin/worktree-retire .worktrees/my-branch --dry-run
genesis/agentic/bin/worktree-retire .worktrees/my-branch
```

Each prints one line. Illustrative output (the archive's name carries the time of the run):

```text
would-retire /projects/elohim/.worktrees/my-branch archive=/projects/elohim/.eprfs/status/retired/my-branch-20261209T225033Z kept=1
retired /projects/elohim/.worktrees/my-branch archive=/projects/elohim/.eprfs/status/retired/my-branch-20261209T225041Z
```

An archive looks like this (each part only when there was something to put in it):

```text
.eprfs/status/retired/my-branch-20261209T225041Z/
  flows.jsonl ...     the worktree's store, renamed here whole (step 2)
  files/<path>        report and evidence files its records name (step 3)
  kept/<path>/        the record folders (step 0)
```

Nothing reads or prunes archives automatically yet; open them with ordinary file tools.

`--dry-run` runs every refusal check and names the archive it would create, but moves and deletes
nothing; `kept=` counts the record folders it would copy. A worktree with neither a store nor a
record folder prints `archive=none` and is still removed. Unlike pool cleanup,
it does not check whether the branch is merged: the branch and its commits are kept and only the
checkout goes, so unmerged committed work stays reachable by its branch name.

**What it does, in order:**
0. It copies the record folders into the archive's `kept/`. A failure here is a refusal (exit 1).
1. It renames the worktree to a **tombstone** beside it, `.<name>.tombstone-<time>`. From that
   moment the old path is no longer a usable checkout, and an interruption leaves one whole
   directory instead of a half-deleted worktree.
2. It renames the tombstone's store, in one rename, into the archive.
3. It copies the named report and evidence files from the tombstone into the archive's `files/`.
4. It deletes the tombstone and drops the worktree's registration.

**Exit codes, and what to do next:**

| Exit | Meaning | Next step |
|---|---|---|
| 0 | Retired (with `--dry-run`: it would retire). | Nothing. The printed archive holds the store. |
| 1 | `refused <path>: <reason>`. Nothing changed, and `retired/` holds nothing new. This includes a failure at step 0 or step 1. | See "Refusals" below. |
| 2 | Usage error. | Run it as `worktree-retire <path> [--dry-run]`. |
| 3 | `tombstone <path>: step <n>: …`. It failed at step 2, 3 or 4. The line names the tombstone, and the archive once it exists. | See "After exit 3" below. |

**Refusals** (exit 1), and the cure for each:
- *the main checkout* or *not a registered worktree*: give the top directory of a linked worktree
  of this repository, not the main checkout or a subdirectory.
- *locked*: run `git worktree unlock <path>` if the work is truly finished.
- *tracked changes*: commit or discard them.
- *untracked files that are not ignored*: commit, move or delete them.
- *detached HEAD that no ref holds*: create a branch at it (`git branch <name>` inside the
  worktree), then retire.
- *a running process works inside it*: stop the process the line names (its pid and command).
- *another filesystem*: the store cannot be moved in one rename. Copy `.eprfs/status/` into the main
  checkout's `.eprfs/status/retired/<name>-<time>/` by hand, delete it from the worktree, then run
  the command again (with no store left, it only removes the worktree).
- *step 0*: a record folder could not be copied (a full disk, or an unreadable file). Fix that
  and run it again.
- *step 1*: the worktree could not be renamed beside itself (permissions, or a full disk). Fix
  that and run it again.

**After exit 3**, the line names the step that failed and the tombstone, which keeps the rest of
the worktree whole:
- *Step 2* failed: no archive was made, and the copied record folders were removed again; the
  store and the record folders are still in the tombstone. Fix the reason, move
  `<tombstone>/.eprfs/status/` to a new `.eprfs/status/retired/<name>-<time>/` in the main
  checkout, copy the record folders into its `kept/`, then delete the tombstone and run
  `git worktree prune`. One step-2 failure differs: when the line says the kept record folders
  could not be moved, the archive exists (store included) and the copies are at the
  `….kept-staging` path the line names; rename that to the archive's `kept/`, then delete the
  tombstone and prune. The report and evidence files are still
  in the tombstone if you want to copy them into the archive's `files/` first.
- *Step 3 or 4* failed: the store is already archived, and the line names the archive. Copy any
  report or evidence file you need from the tombstone into the archive's `files/`, then delete the
  tombstone and run `git worktree prune`.

Only tombstones under pool cleanup's own directory are named again by its later passes; a
tombstone under `.worktrees/` is reported only by that one line. To find any left behind, run
`find .worktrees .claude/worktrees -maxdepth 1 -name '.*.tombstone-*'` from the main checkout.
`git worktree list` shows each registered worktree, and marks a locked one `locked`.

## Env vars

| Variable | Default | Purpose |
|---|---|---|
| `CARGO_TARGET_POOL_ROOT` | `/projects/.cargo-target-pool` | Where slots live |
| `CARGO_TARGET_POOL_FAMILY` | (heuristic) | Override family detection |
| `POOL_PARENT_REPO` | `$CLAUDE_PROJECT_DIR` or `/projects/elohim` | The main repo |
| `POOL_WORKTREES_DIR` | `$POOL_PARENT_REPO/.claude/worktrees` | Where worktrees live |
| `CARGO_TARGET_POOL_PREFLIGHT_DRY` | unset | If `1`, preflight runs stewardship in dry-run mode |
| `CARGO_TARGET_POOL_POSTFLIGHT_DRY` | unset | Same for postflight |
| `CARGO_TARGET_POOL_POSTFLIGHT_GC_DAYS` | unset | If set, postflight prunes slot dirs older than N days |

## Devfile re-roll required

Adding `CARGO_TARGET_POOL_ROOT` and the PATH change to `devfile.yaml`
requires a workspace **restart-from-local-devfile** (commit + push
first; plain restart won't pick up env changes). Until then the hooks
will use the default pool root and the wrappers won't be on PATH —
operator can run them via absolute path:

```sh
bash genesis/agentic/bin/cargo-pool status
```

## Safety notes

- Preflight and postflight stewardship REMOVE worktrees whose branches
  have merged to dev and whose `git status --porcelain` is empty
  (ignored files such as `target/` do not count, and are deleted). What
  survives, and what a failed archive leaves, is stated once in
  "Retiring a worktree" ("What survives, and what is deleted", and
  "After exit 3"): pool cleanup runs the same steps, prints
  `cargo-pool: <worktree>: step <n>: …` on a failure and records it in
  `steward.log`.
- Merged-dirty worktrees (merged + uncommitted or untracked, not counting ignored files) are NOT removed;
  they get logged to orphan-worktrees.tsv for operator review.
- Branches not merged + not on origin are LEFT ALONE. Conservative.
- To inhibit stewardship for one session, set both
  `CARGO_TARGET_POOL_PREFLIGHT_DRY=1` and
  `CARGO_TARGET_POOL_POSTFLIGHT_DRY=1` in your shell before launching
  Claude Code: postflight stewards worktrees too, so the preflight
  switch alone does not stop removal at session end.

## Files

- `pool-lib.sh` — shared functions (worktree/family detection, classify,
  steward).
- `pool-preflight.sh` — SessionStart hook.
- `pool-postflight.sh` — Stop hook.
- `cargo-pool` — operator CLI.

## Related

- Sccache substrate: `project_garage_sccache_substrate_2026_05_09.md` in
  agent memory. Sccache caches *compile outputs* across worktrees;
  the target pool shrinks the *materialized* `target/` footprint.
  Orthogonal mechanisms; both wanted.
- Worktree creation: `superpowers:using-git-worktrees` skill.


## Landing helpers

Run these Bash scripts with Git installed and an existing linked worktree:

```sh
genesis/agentic/bin/landing-pick -C <worktree> <commit>...
genesis/agentic/bin/landing-pick -C <worktree> --continue|--abort
genesis/agentic/bin/landing-retrailer -C <worktree> <base>
genesis/agentic/bin/landing-tagged-tip -C <worktree> --tag '[build:app]' --subject '<text>' --branch <new-local-branch>
```

`landing-pick` applies commits (or two-dot ranges) in order. Conflicts print
paths and exit 4; stage resolutions before `--continue`, or use `--abort`.
`landing-retrailer` rewrites local history, re-running the commit-message hook
over `<base>..HEAD`; changed messages produce new commit IDs. It refuses
commits reachable from remote-tracking refs. `landing-tagged-tip` creates a
branch at an empty child commit with body `Not for merge.`, leaving HEAD in place.
It prints the new full SHA before the final, unchanged HEAD short SHA.

All three print their Git fallback reason first, unset `EPR_BIN`, and finish
success with HEAD's short SHA. Usage errors exit 2; safety refusals exit 3.
They refuse the main checkout, `dev`, `main`, and tracked changes, except that
pick recovery permits the in-progress conflict or staged resolution. They do
not switch branches. For a safety refusal, use a feature branch in a linked
worktree and resolve tracked changes before retrying. Run the isolated tests with
`bash genesis/agentic/landing_scripts_test.sh`.
