# genesis/agentic/bin — the dev workspace's guards and tools

This directory holds the scripts that keep the Elohim development workspace (a container shared by
several people and coding agents at once) working: the cargo target pool that keeps Rust builds
from filling the disk, the guards that stop memory and disk-write pressure from restarting the
workspace, worktree cleanup, and a set of smaller tools for agent sessions, the editor and landings.

It is written for two readers: a person or agent who runs one of these scripts by hand, and one
who wants to know what the hooks did on their own. Most scripts run without being asked, from
Claude Code hooks (`.claude/settings.json`) or the workspace definition (`devfile.base.yaml`).
The ones a person runs by hand are `cargo-pool`, `worktree-retire`, `ram-guard` and the landing
helpers; each has a section below.

**Prerequisites.** `bash`, `git`, `python3` and the GNU core tools (`find`, `flock`, `df`). The
pool's hooks also need `jq` and do nothing without it. In the workspace container, the devfile
puts this directory of the main checkout (`/projects/elohim/genesis/agentic/bin`) on `PATH`, so
`cargo-pool` works as a bare command and runs the main checkout's copy. Anywhere else, run a
script by its path from the repository root, for example `bash genesis/agentic/bin/cargo-pool status`.

## Contents

| Section | What you will find |
|---|---|
| [Common situations](#common-situations) | The usual problems and the command for each |
| [Index of scripts](#index-of-scripts) | One line for every file here, and what runs it |
| [Words used here](#words-used-here) | family, slot, HWM, stewardship, native workspace |
| [The cargo target pool](#the-cargo-target-pool) | Your first build, how slots are chosen, commands, what the hooks do, the policy file |
| [Retiring a worktree](#retiring-a-worktree-worktree-retire) | `worktree-retire`, and what pool cleanup keeps |
| [RAM guard](#ram-guard-ram-guard) | The memory shedder, and `io-guard` for disk writes |
| [Landing helpers](#landing-helpers-landing-pick-landing-retrailer-landing-tagged-tip) | Three named Git operations for assembling a landing |
| [Sessions and stalls](#sessions-and-stalls-berth-and-the-stasis-loop) | `berth` and the stasis scripts, briefly |
| [Pool environment variables](#pool-environment-variables) | The pool's settings |

## Common situations

| You see | Do this |
|---|---|
| A disk banner, or heavy cargo refused because the volume is nearly full | `cargo-pool enforce` shows the eviction plan; `cargo-pool enforce --yes` applies it ([commands](#commands)) |
| Cargo refused because `CARGO_TARGET_DIR` is not set | `cargo-pool key` in that cargo workspace, then the export it prints ([your first build](#your-first-build)) |
| `Budget SHORT` at session start | `cargo-pool estimate` in that worktree; it names the cleanup to run first |
| A build ended by SIGTERM or SIGKILL with nothing of yours wrong | `ram-guard status` shows recent sheds; build with fewer jobs ([RAM guard](#ram-guard-ram-guard)) |
| A hand-run cargo returned exit 147 to 150 | `io-guard` paused it under disk pressure; it resumes later and this is not a verdict ([RAM guard](#ram-guard-ram-guard)) |
| A finished worktree under `.worktrees/` | `worktree-retire <path> --dry-run`, then without `--dry-run` ([Retiring a worktree](#retiring-a-worktree-worktree-retire)) |

## Index of scripts

Each script's own header comment is its full reference; this table says what each is for and
what starts it.

| Script | What it does | What runs it |
|---|---|---|
| `cargo-pool` | Operator CLI for the cargo target pool | You (and `.husky/pre-push`, `.claude/scripts/clean-caches.sh`) |
| `pool-lib.sh` | The pool's shared functions; sourced, never run | The other pool scripts, `genesis/orchestrator/run-local-gate.sh`, the LSP tools |
| `pool-preflight.sh` | Pool report at session start; starts worktree cleanup | Claude Code SessionStart hook |
| `pool-postflight.sh` | Worktree cleanup, size sampling and eviction at session end | Claude Code Stop hook |
| `pool-artifact-hashes.py` | Lists superseded Cargo build outputs that eviction may remove | `pool-lib.sh` |
| `worktree-retire` | Removes one linked worktree, archiving its records first | You |
| `ram-guard` | Sheds build processes before the workspace runs out of memory | Daemon; started by `.claude/hooks/ram-guard.py` at session start |
| `io-guard` | Pauses or stops builds when the disk is saturated (see [RAM guard](#ram-guard-ram-guard)) | Daemon; started by the same hook |
| `cargo-jobs-flag` | Prints `-j1` when the RAM guard reports too little headroom | `elohim/elohim-storage/justfile` |
| `berth` | The register of which sessions work here, what shared resources they hold, and the notes they send each other (see [Sessions and stalls](#sessions-and-stalls-berth-and-the-stasis-loop)) | Hooks, `justfile` mesh recipes, `.husky/pre-push`; you (`berth status`) |
| `held-tool-watch` | Notices a session's tool call left waiting (an unseen prompt) and tells other sessions | Daemon; kept alive by `.claude/hooks/held-tool-ensure.py` |
| `peer-liveness` | Restarts this device's peer daemon when sibling devices stop exchanging; dry run by default | You; nothing calls it automatically |
| `stasis-probe`, `stasis-coordinator`, `stasis-audit`, `stasis-policy-pin` | The dialogue stasis loop, which answers stalled sessions (see [Sessions and stalls](#sessions-and-stalls-berth-and-the-stasis-loop)) | The coordinator from a session hook; the other three by hand |
| `lsp-attach`, `lsp-flycheck`, `lsp-null.py` | Editor diagnostics: attach to the device's language server, run rust-analyzer's check in a pool slot, or answer with an empty server when none is available | The `elohim-lsp` plugin and `pool-policy.json` `lsp` |
| `editor-watcher-excludes` | Copies the editor's file-watcher exclusions into the workspace file | Devfile postStart |
| `embed-model-provision` | Puts the pinned embedding model where the memory index finds it | Devfile postStart |
| `device-memory-sync` | Copies Claude Code's auto-memory into the repository's gitignored device folder | Devfile postStart |
| `landing-pick`, `landing-retrailer`, `landing-tagged-tip` | Named Git operations used while assembling a landing | You |
| `dup-census` | Counts files that implement known duplicated code patterns | You |
| `federation-routing-dryrun.mjs` | A past shift's measure for doorway routing in `elohim/holochain/Jenkinsfile` | Nothing in the repository calls it now |

## Words used here

- **Main checkout and linked worktree**: the repository's original working tree
  (`/projects/elohim` in the workspace container) is the main checkout; a linked worktree is a
  second working tree of the same repository, made with `git worktree add` (or `brit worktree
  add`), sharing the main checkout's history. In this repository they live under `.worktrees/` or
  `.claude/worktrees/`.
- **Native workspace**: a Rust (cargo) workspace whose build output belongs in the pool. The list is
  `NATIVE_WORKSPACES` in `pool-lib.sh`: `elohim/elohim-storage`, `doorway/doorway-service`,
  `steward/node`, `elohim/holochain/tests/sweettest`, `elohim/holochain/tools/hc-dbtool` and
  `crates` (the top-level `crates/` directory of standalone crates). DNA and WASM workspaces are never pooled: `hc dna pack` expects `./target` in the tree.
- **Slot**: one cargo target directory in the pool, the place `CARGO_TARGET_DIR` points to. Its path
  is `<pool root>/family/<family>/<workspace>/<profile>`, where `<workspace>` is the workspace path
  with `/` written as `__` (`elohim__elohim-storage`) and `<profile>` is `dev` or `release`.
- **Family**: a short name derived from the branch, such as `iroh` for `feat/iroh-pkarr`. A family
  groups slots, so work on one line of branches keeps reusing warm build output (see
  [How a slot is chosen](#how-a-slot-is-chosen)).
- **HWM** (high-water mark): the largest size seen for a slot, in bytes, kept in `<slot>/.peak-size`.
  It only ever rises. `cargo-pool estimate` uses it to predict the disk the next build needs.
- **Stewardship** (pool cleanup): the pass that walks the pool's worktree directory and removes the
  worktrees whose work is finished. It runs from both pool hooks and from `cargo-pool steward`.

Tools of this repository that the README names (the repository's root `CLAUDE.md` introduces each):

- **Claude Code**: the coding-agent command line most sessions here run in. `.claude/` is its
  project configuration directory; the hooks it lists in `.claude/settings.json` run inside its
  sessions (at session start, before and after each tool call, at session end). It sets
  `CLAUDE_PROJECT_DIR` (the checkout the session opened, `/projects/elohim` in the workspace
  container) and `CLAUDE_CONFIG_DIR` (`/projects/.claude-config` there).
- **The devfile** (`devfile.base.yaml`): the definition of the workspace container (an Eclipse Che
  devworkspace): its image, environment variables and `PATH`, and the `postStart` commands that
  run each time the container starts.
- **`just`**: the repository's task runner; `just --list` names its recipes (`just gate <project>`
  runs a project's checks).
- **`epr`**: the repository's own command line for work records, sessions and devices.
- **`brit`**: the Git replacement the repository prefers for agent work; Git remains the fallback.
- **`berth`**: in this directory; see [Sessions and stalls](#sessions-and-stalls-berth-and-the-stasis-loop).

## The cargo target pool

Each checkout that builds Rust in its own `target/` directories costs many gigabytes (about 18 GB
per worktree, measured 2026-05; `cargo-pool status` shows today's sizes), and parallel worktrees once filled the volume. The pool moves
native build output into slots under one root (in the workspace container the devfile sets it to
`/projects/.cargo-target-pool`; elsewhere see [the variables](#pool-environment-variables)), shares
it where sharing is safe, and evicts it by a written policy (`genesis/agentic/pool-policy.json`).

Nothing redirects cargo for you. You set `CARGO_TARGET_DIR` yourself; `just gate` sets it for its
own builds. An agent that runs a heavy cargo command in a native workspace without
`CARGO_TARGET_DIR` is refused by the `.claude/hooks/cargo-disk-guard.py` hook, whose message names
the slot to use.

### Your first build

From inside the cargo workspace you want to build, in any checkout:

```sh
cargo-pool status        # pool root, volume use, and one row per family
cargo-pool key           # the slot for this directory
```

`cargo-pool key` prints lines like these (illustrative, for `elohim/elohim-storage` in a linked
worktree named `my-branch` whose branch is `feat/iroh-pkarr`):

```text
family=iroh
workspace=elohim/elohim-storage
rule=linked-worktree suffix=-wt-my-branch
slot_dev=/projects/.cargo-target-pool/family/iroh/elohim__elohim-storage/dev-wt-my-branch
slot_release=/projects/.cargo-target-pool/family/iroh/elohim__elohim-storage/release-wt-my-branch

# Use:
#   export CARGO_TARGET_DIR="/projects/.cargo-target-pool/family/iroh/elohim__elohim-storage/dev-wt-my-branch"
#   cargo build
```

Run the two `# Use:` lines. A first build into a new slot is cold; later builds in the same slot
are incremental. When `key` says `is not inside a git worktree` or `no Cargo.toml found`, change to
a directory inside a cargo workspace of a checkout and run it again.

### How a slot is chosen

**The family** is the first of these that answers:

1. the `CARGO_TARGET_POOL_FAMILY` variable;
2. a `.family` file at the checkout's top directory, holding one name;
3. the family this checkout recorded earlier, in `<git-dir>/cargo-pool-family` (untracked, one per
   checkout, removed with it). Step 4 writes this record the first time it answers, so a later
   branch rename, a hand-over under another prefix (`claude/<name>`, `self/<name>`) or a detached
   head keeps building in the same warm family. To let the checkout follow its branch again, delete
   that file: `rm "$(git rev-parse --git-dir)/cargo-pool-family"`;
4. the branch name: drop a leading `feat/`, `feature/`, `fix/`, `chore/` or `worktree-`, keep the
   rest up to its first `-` or `/`, and lowercase it. `iroh-pkarr`, `feat/iroh-phase12-manifest`
   and `worktree-iroh-parallel-stack` all give `iroh`; `epr-phase-2b-batch-c` gives `epr`; `dev`
   gives `dev`;
5. otherwise (a detached head with no record, or a branch that gives no usable name) the checkout's
   directory name, lowercased, with other characters turned to `-`. Nothing is recorded.

A family must be one path component of letters, digits, `.`, `_` and `-`; any other value is
ignored with a warning on stderr and the next step answers.

**Who shares a slot.** The main checkout builds in `<profile>` itself. A linked worktree's hand-run
or agent cargo builds in its own `<profile>-wt-<worktree directory name>`, because two worktrees
building tests into one directory once ran each other's test binaries. `just gate` is the exception:
its cargo gates build in the family's shared `<profile>` slot even from a linked worktree, and
the gate runner (`genesis/orchestrator/gate-runner.mjs`, which `just gate` calls) lets only one
gate hold a slot at a time. Cargo's own lock (`.cargo-lock`) serializes two
builds that do share a directory.

### Commands

`cargo-pool --help` prints the full usage. Commands that delete ask for confirmation, show what
they would remove, and act without asking only with `--yes`.

| Command | What it does |
|---|---|
| `status` | Pool root and size, volume use, one row per family, and recoverable legacy and incremental space |
| `key` | The slot for the current directory, with its HWM when one is recorded |
| `estimate [worktree]` | Gigabytes the next build in that checkout needs, per native workspace, and a verdict |
| `watermark [show\|update]` | Each slot's HWM and current size; `update` samples now |
| `steward [--dry-run]` | Runs stewardship now (see [What the hooks do](#what-the-hooks-do)) |
| `orphans` | Merged worktrees that were not removed because they had changes, and a live scan of changed worktrees no process works in |
| `log [-n N]` | The last N lines (default 20) of the pool's `steward.log` |
| `enforce [--yes] [--quiet]` | The policy's eviction ladder; a plan without `--yes` |
| `prune --stale-incrementals [--older-than-days N]` | Removes cargo incremental directories older than N days (default 3; the policy's `stale_incremental_days` applies only to `enforce`) |
| `prune --older-than <7d\|36h>` | Removes slots whose last build is older than that |
| `prune family <name>` | Removes one family's whole slot tree |
| `legacy-targets [--clean]` | Lists `target/` directories outside the pool by class; `--clean` removes only the `native` class |
| `node-modules [--clean [--stale\|--all]]` | Lists `node_modules` trees; cleaning removes the `stale` class, or with `--all` everything not in use |
| `angular-cache [--clean] [--older-than-days N]` | Lists `.angular` caches; cleaning removes those older than N days (default 7) |
| `doctor [--heal\|--probe-writes\|--heal-fingerprint-enoent]` | Diagnoses broken slot links or failing writes; read-only unless a flag says otherwise |

Notes on what these measure and remove:

- **`estimate`** adds, for each native workspace the checkout holds: the slot's HWM × 1.2 when one
  is recorded; 3 GB for a slot that exists with no HWM yet; for a slot not yet created, the largest
  HWM any family has for that workspace × 1.2, or 10 GB when there is none. The verdict compares
  the free space on the volume with the total: `ok` when free ≥ 1.5 × estimate, `tight` when free
  ≥ the estimate, `short` below that.
- **`enforce`** is what the hooks run. In order it removes stale incremental directories,
  superseded build outputs (an older compiled copy of a unit whose newer build sits in the same slot;
  `pool-artifact-hashes.py` finds them and keeps anything it cannot identify), native legacy targets and stale `node_modules`, then applies each
  family's disposition in `pool-policy.json` (`evict-on-merge`, `ttl` or `keep-warm`), then evicts
  the least recently used slots until the pool is under `pool_max_gb` and the volume under
  `volume_soft_pct`. **It never touches the current
  session's family, a family a live process works in, or a slot whose `.cargo-lock` a running cargo
  holds.** `touch <slot>/.pin` keeps a slot through `keep-warm` trimming.
- **`legacy-targets`** classes: `native` (inside a native workspace; the pool rebuilds it),
  `wasm` (under `elohim/holochain/dna/`, beside a `dna.yaml` or `happ.yaml`, or a `cdylib` crate;
  never removed), `typesrc` (under `elohim/sdk/domains/*/types/`; left alone), `unknown` (reported,
  never removed).
- **`node-modules`** classes: `stale` (the lockfile is newer than the install), `fresh`, `active`
  (a process works in the project directory; never removed), `unknown` (no lockfile; left alone).
  Run `pnpm install` in each cleaned project before building it.
- `legacy-targets`, `node-modules` and `angular-cache` scan the main checkout and the worktrees
  under the pool's worktree directory, to a depth of six directories; the sophia submodule's
  `node_modules` are never listed.

### What the hooks do

**At session start**, `pool-preflight.sh` prints a short block to the session:
the pool root, the volume's percent used and the family; a disk banner at 80 % (warn) or 90 %
(critical) naming `cargo-pool enforce --yes`; the result of the last stewardship pass with its age,
when it removed or logged anything; and one `Budget SHORT` line for a worktree created since the
last stewardship pass whose `estimate` verdict is `short`; when you see that line, run
`cargo-pool estimate` in that worktree, which names the cleanup commands to run before building.
Claude Code stops this hook after 15 s (its timeout in `.claude/settings.json`), so stewardship
runs in the background (a process that keeps going after the hook returns, so the session need
not wait for it): the hook reports the last completed pass and starts a new one when that report is missing or at least
120 s old. A separate asynchronous SessionStart hook, `.claude/scripts/clean-caches.sh`, runs
`cargo-pool enforce --yes`.

**At session end**, `pool-postflight.sh` starts one detached pass, skipped when another is still
running: stewardship, then HWM sampling of every slot, then `enforce`.

**Stewardship** looks only at worktrees in the pool's worktree directory, `POOL_WORKTREES_DIR`
(by default `.claude/worktrees/` in the main checkout). For each one, the first row that matches
decides:

| Worktree state | What stewardship does |
|---|---|
| A running process has its working directory inside it | Leaves it (logged as `active-subagent`) |
| `.git` broken or directory missing | Leaves it |
| Branch merged into the main checkout's local `dev`, and `git status --porcelain` empty (ignored files do not count) | Removes it, after archiving its flow store and record folders; other ignored files such as `target/` are deleted. See [Retiring a worktree](#retiring-a-worktree-worktree-retire) for what survives and what a failure leaves |
| Branch merged into `dev`, with changes or untracked files | Leaves it and logs it once to `orphan-worktrees.tsv` in the pool root (`cargo-pool orphans`) |
| Branch not merged, and present on `origin` | Leaves it |
| Branch not merged, and not on `origin` | Leaves it (a deleted remote branch and a never-pushed one look the same) |

"Merged" means `git branch --merged dev` in the main checkout lists the branch: every commit on it
is reachable from the local `dev`. A local `dev` that is behind leaves a finished worktree in place
until `dev` moves and stewardship runs again (the next session start or end, or
`cargo-pool steward`). Removal never deletes the branch. A merged branch is judged by the merged rows even when `origin` still has it. Every pass also
archives the flow store of a directory there that no longer is a registered worktree, names any
tombstone a failed removal left (a worktree renamed to `.<name>.tombstone-<time>` partway through
removal; [Retiring a worktree](#retiring-a-worktree-worktree-retire) says how to finish it), and reclaims a `-wt-` slot whose worktree is no longer registered
(unless a running build holds it). A failed archive prints `cargo-pool: <worktree>: step <n>: …`
and is recorded in `steward.log`.

To stop stewardship for one session, set both `CARGO_TARGET_POOL_PREFLIGHT_DRY=1` and
`CARGO_TARGET_POOL_POSTFLIGHT_DRY=1` before starting Claude Code: the end-of-session pass removes
worktrees too, so the first switch alone does not prevent removal.

### The policy file

`genesis/agentic/pool-policy.json` is shared by several tools; each `_`-prefixed key is a comment
explaining its neighbour. The keys the tools in this README read:

| Key | Read by | Meaning |
|---|---|---|
| `pool_max_gb` | `enforce` | The pool's size limit, in GB |
| `volume_soft_pct`, `volume_hard_pct` | `enforce`, `cargo-disk-guard.py` | Volume use at which eviction aims to stop, and at which heavy cargo is refused |
| `stale_incremental_days` | `enforce` | Age at which incremental directories are removed |
| `artifact_hash_keep`, `artifact_min_mb`, `artifact_min_age_hours` | `enforce` | Which superseded build outputs may be removed |
| `keep_warm_slot_days` | `enforce` | How long a `keep-warm` family's freshest slot per workspace is always kept |
| `families` | `enforce` | Each family's disposition (`evict-on-merge`, `ttl` with `ttl_days`, `keep-warm` with `max_gb`); `*` is the default |
| `ram` | `ram-guard` | Thresholds (`soft_pct`, `high_pct`, `hard_pct`), poll interval and grace period |
| `io` | `io-guard`, `cargo-disk-guard.py` | Pressure thresholds, mode (`guard_mode`) and build seats |
| `lsp` | The device's language server (`epr lsp`, which `lsp-attach` reaches) | The language servers, their environment and slots; it names `lsp-flycheck` as rust-analyzer's check command |
| `berth` | `berth` | The resources sessions can lease, and how many of each |

The other keys (`gate_reuse`, `gate_narrow`, `cargo_env_overrides`, `gate_on_red`,
`fleet_roll_guard` and the rest) belong to the gate runner and landings, not to this directory.

The pool's original design document (`genesis/docs/plans/cargo-target-pool-design.md`, which the
scripts' headers still name) was archived out of the repository in commit `dfa4c712`; read its
May 2026 version with `brit show 'dfa4c712^:genesis/docs/plans/cargo-target-pool-design.md'`. It predates per-worktree
slots and `enforce`. **Gap:** no current design document exists; the comments in `pool-lib.sh` and
`pool-policy.json` are the reference.

## Retiring a worktree (`worktree-retire`)

A worktree's **flow store** is its `.eprfs/status/` directory. It holds the records `epr flow` (this
repository's work-tracking command line) wrote while work ran there (claims, fulfilments, verdicts and notes), and Git does not track it.
Removing a worktree deletes the store, so those records are lost unless it is archived first.
Archived stores live in the main checkout under `.eprfs/status/retired/<worktree>-<time>/`. The
design is section 7.1 ("Archiving at removal") of
`genesis/docs/superpowers/specs/2026-12-08-station-seated-in-habit-scope-design.md`.

Two paths archive a store before they remove its worktree:

- **Pool cleanup** (stewardship, above) does it without being asked, but only for worktrees under
  `POOL_WORKTREES_DIR` (default `.claude/worktrees/`) whose branch is merged to dev, whose status
  is clean and that no process works in. It leaves every other worktree alone, including unmerged
  or dirty ones in its own directory.
- **`worktree-retire`** does it for one linked worktree you name, wherever it lives. Hand-made
  worktrees in this repository live under `.worktrees/`, which pool cleanup never visits, so a
  finished `.worktrees/` worktree is retired with this command; nothing removes it otherwise. It
  also works on a pool worktree that pool cleanup leaves alone.

A bare `brit worktree remove` (or `git worktree remove`) still deletes the store unread.

**What survives, and what is deleted** (for both paths). Committed work survives on its branch.
The store survives in the archive, and so do the report and evidence files its records name:
records name a file by its path (`report-path:`) or by the content hash of its text (`evidence:`,
`report-cid:`), and the matching files in the worktree are copied into the archive's `files/`
under the same relative paths. The **record folders** hold campaign state and durable receipts (work in progress, helper scripts,
checkpoints and local-mesh state under `local-dev/`; recovery and test reports under
`genesis/a2o/reports/`), whose ignored files nothing can regenerate:
every folder named `local-dev/` at any depth (most often `genesis/local-dev/`), and
`genesis/a2o/reports/`. These two are the whole list. Each is copied, whole and only when it
holds at least one file git ignores (a wholly tracked folder is already in history), into the archive's `kept/` under the same
relative path, before anything moves. If that copy fails, the partial copy is removed and nothing
else changes: `retired/` holds nothing new. The list is `POOL_RECORD_DIRS` in `pool-lib.sh`.
Every other ignored file (`target/`, `node_modules/`, other scratch output) is deleted, by design.
`worktree-retire` refuses rather than delete anything else: tracked changes, untracked files that
are not ignored, and commits on a detached HEAD that no ref holds each stop it. Pool cleanup leaves
such worktrees in place. When archiving fails, a failure at step 1 leaves the worktree untouched
and a later failure leaves a tombstone, for both paths (see "After exit 3").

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
record folder prints `archive=none` and is still removed. Unlike pool cleanup, it does not check
whether the branch is merged: the branch and its commits are kept and only the checkout goes, so
unmerged committed work stays reachable by its branch name.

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
- *another filesystem*: the store cannot be moved in one rename. Copy `.eprfs/status/` into the
  main checkout's `.eprfs/status/retired/<name>-<time>/` by hand, delete it from the worktree,
  then run the command again (with no store left, it only removes the worktree).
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
  `git worktree prune` (it drops git's registration of a worktree whose directory is gone; without
  it `git worktree list` still names the dead entry). One step-2 failure differs: when the line says the kept record folders
  could not be moved, the archive exists (store included) and the copies are at the
  `….kept-staging` path the line names; rename that to the archive's `kept/`, then delete the
  tombstone and prune. The report and evidence files are still in the tombstone if you want to
  copy them into the archive's `files/` first.
- *Step 3 or 4* failed: the store is already archived, and the line names the archive. Copy any
  report or evidence file you need from the tombstone into the archive's `files/`, then delete the
  tombstone and run `git worktree prune`.

Only tombstones under pool cleanup's own directory are named again by its later passes; a
tombstone under `.worktrees/` is reported only by that one line. To find any left behind, run
`find .worktrees .claude/worktrees -maxdepth 1 -name '.*.tombstone-*'` from the main checkout.
`git worktree list` shows each registered worktree, and marks a locked one `locked`.

## RAM guard (`ram-guard`)

The pool's sibling for memory. On 2026-08-29 the workspace reached its container memory limit
(31 GiB) while a `rustc` and seven linkers ran beside three conductors (the long-running Holochain
runtime processes of the local test network), and because the container
was set to kill every process on one out-of-memory event, the whole workspace restarted. The guard
prevents that in three layers, with its thresholds in the `ram` block of `pool-policy.json`:

1. **Kernel settings**, re-applied every tick: one out-of-memory event kills one process, never
   the workspace (`memory.oom.group=0`); the kernel throttles and reclaims in a band below the
   limit (`memory.high`); and when the kernel must still kill, it picks a build before a conductor
   or an agent (`oom_score_adj`).
2. **A shedder** that every 2 s compares committed memory (page cache is not counted) with the
   limit. At `soft` it only advises; at `high` it kills compile trees (cargo, rustc, linkers),
   newest first; at `hard` it goes on to JS builders and test runners, then dev servers and
   headless browsers. It sends SIGTERM, then SIGKILL after a grace period, and measures again
   between kills. Processes it does not recognise, and critical ones (the editor, agents,
   conductors, storage, doorway, shells, the guard), are never shed.
3. **Session notices**, from `.claude/hooks/ram-guard.py`: it starts the daemon at session start,
   shows each session the sheds it has not seen, and refuses new heavy builds at `high` and `hard`.

```bash
genesis/agentic/bin/ram-guard start|stop          # the background daemon
genesis/agentic/bin/ram-guard status [--brief]    # also: just status ram
genesis/agentic/bin/ram-guard plan                # what would be shed at hard, right now (changes nothing)
genesis/agentic/bin/ram-guard once --dry-run      # one tick that logs instead of signalling
```

Its state, events and log are in `/projects/.claude-config/ram-guard/` in the workspace container
(more exactly `$CLAUDE_CONFIG_DIR/ram-guard/`, Claude Code's configuration directory), outside the
repository. Tests:
`python3 .claude/hooks/tests/test_ram_guard.py`. While a build runs hot, the cheapest relief is
fewer parallel jobs (`CARGO_BUILD_JOBS`) and one clippy at a time while conductors are up.

**`io-guard`** is the same kind of daemon for disk writes. It reads the host's I/O pressure
(`/proc/pressure/io`) first and this container's write rate second, and acts only after a level
has lasted a while: at `soft` it advises; at `high` it pauses (SIGSTOP) one compile tree per tick
and resumes it once pressure has stayed below `soft`; at `hard` it kills compile trees and pauses
JS builders and test runners. Critical and unrecognised processes are never touched. It acts only
in `enforce` mode (the `io` block of `pool-policy.json` sets it; `IO_GUARD_MODE=observe` makes it
log instead). A paused build finishes later; a cargo you started by hand in a shell with job
control may report exit 147 to 150 while paused, which is not a verdict. Commands:
`io-guard start | stop | status [--brief] | plan | run | once [--dry-run] | resume-all`.

## Landing helpers (`landing-pick`, `landing-retrailer`, `landing-tagged-tip`)

Finished work reaches the shared `dev` branch in a **landing**: in a linked worktree you prepare a
branch on top of `dev` holding the commits to land, then push it to `dev`. Preparing it can mean
picking commits from other branches (`landing-pick`), giving commits made without the commit-message
hook the session trailers that hook adds (`landing-retrailer`), and making a separate branch whose
tip is an empty commit carrying a CI tag such as `[build:app]`, which asks CI to build that pipeline
(`landing-tagged-tip`). These three steps need Git operations that `brit` lacks or handles unsafely
here, so they are named scripts: a reviewer judges a name once instead of a raw Git
sequence each time, and the `.claude/hooks/command-shape.py` hook suggests them when it sees
`git cherry-pick`, `git rebase --exec` or `git commit-tree`.

```sh
genesis/agentic/bin/landing-pick -C <worktree> <commit>...
genesis/agentic/bin/landing-pick -C <worktree> --continue|--abort
genesis/agentic/bin/landing-retrailer -C <worktree> <base>
genesis/agentic/bin/landing-tagged-tip -C <worktree> --tag '[build:app]' --subject '<text>' --branch <new-local-branch>
```

- **`landing-pick`** applies commits, or two-dot ranges, in order. On a conflict it prints the
  conflicted paths and exits 4; stage your resolutions and run `--continue`, or run `--abort`.
- **`landing-retrailer`** re-runs the commit-message hook over `<base>..HEAD`, so commits made
  without it gain their session trailers. Changed messages give new commit IDs, so it refuses any
  commit a remote-tracking branch already contains.
- **`landing-tagged-tip`** creates a new branch whose tip is an empty commit on top of HEAD, with
  the subject and bracket tag (for example a CI dispatch tag such as `[build:app]`) and the body
  `Not for merge.`. It leaves HEAD where it was and prints the new commit's full SHA.

All three print their Git fallback reason first, unset `EPR_BIN`, and end a success by printing
HEAD's short SHA. Usage errors exit 2 and safety refusals exit 3. They refuse the main checkout,
the `dev` and `main` branches, a detached HEAD, and tracked changes (except that `--continue` and
`--abort` accept the conflict in progress). They never switch branches. After a safety refusal,
move to a feature branch in a linked worktree and resolve the tracked changes, then retry. Tests:
`bash genesis/agentic/landing_scripts_test.sh`.

## Sessions and stalls: `berth` and the stasis loop

**`berth`** keeps a register of the sessions (agents, or a person at a terminal) working in this
workspace. A session **moors** to say it is here and what it is working on; it **claims** a
**lease** on a shared resource for a bounded time and **releases** it after (the resources and
their counts are the `berth` block of `pool-policy.json`: two cargo build seats, one household
mesh, the landing lane and others); and sessions **say** short notes to each other, read with
`berth inbox`. A refused claim exits 3 and is not queued. Hooks moor every Claude Code session and
renew it, so you mostly read: `berth status` shows each live session, what it holds and how long
ago it last acted, on this workspace and on the same person's other devices. `berth --help`
prints every command; the design is
`genesis/docs/superpowers/specs/2026-09-03-workspace-berth-carrying-capacity-design.md`.

**The dialogue stasis loop** handles a session that has stalled: a permission prompt nobody
answered, a turn that ended in a question, or a person waiting on silence. Its aim is the cheapest
sufficient answer before a person is interrupted, and it never approves on a person's behalf.
`stasis-coordinator` is its per-device coordinator (it only records what it would do unless run
with `--live`), started through `genesis/agentic/stasis_control.py` from a session hook. The other
three are run by hand: `stasis-probe` tests which Claude Code hook capabilities this version
actually has; `stasis-audit` prepares the evidence for auditing the loop's decisions (a dry run
unless `--write`); `stasis-policy-pin` prints the content ID of the loop's policy file and the
ruling command only the steward (the person with authority over this repository) may run to pin
it. Operating steps: `genesis/agentic/stasis-policy-operations.md`; design:
`genesis/docs/superpowers/specs/2026-10-30-dialogue-stasis-loop-design.md`.

## Pool environment variables

| Variable | Default | Purpose |
|---|---|---|
| `CARGO_TARGET_POOL_ROOT` | `/projects/.cargo-target-pool` when that directory exists, else the `cargoPool` path saved in the device layout (`epr device layout show`), else `/projects/.cargo-target-pool` | Where the slots live (the devfile sets it). On your own machine, outside the container: create a directory and save it once with `CARGO_TARGET_POOL_ROOT=<dir> epr device layout save --field cargoPool`, or export the variable in every shell |
| `CARGO_TARGET_POOL_FAMILY` | unset | Overrides family detection |
| `CARGO_TARGET_POOL_POLICY` | `genesis/agentic/pool-policy.json` | The eviction policy file |
| `CARGO_TARGET_POOL_NO_ENFORCE` | unset | `1` stops the hooks from running `enforce` |
| `POOL_PARENT_REPO` | `$CLAUDE_PROJECT_DIR`, else `/projects/elohim` | The main checkout |
| `POOL_WORKTREES_DIR` | `$POOL_PARENT_REPO/.claude/worktrees` | The worktrees stewardship looks at |
| `CARGO_TARGET_POOL_PREFLIGHT_DRY` | unset | `1` makes the session-start stewardship a plan only |
| `CARGO_TARGET_POOL_POSTFLIGHT_DRY` | unset | `1` makes the session-end pass a plan only, with no sampling or eviction |
| `CARGO_TARGET_POOL_POSTFLIGHT_GC_DAYS` | unset | Older opt-in: the session-end hook also removes slots unbuilt for N days (`enforce` supersedes it) |
