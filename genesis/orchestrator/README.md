# Elohim orchestrator

This guide is for contributors adding, previewing, or diagnosing a CI pipeline.
The orchestrator is the central controller for Elohim CI/CD: it alone receives
GitHub webhooks and dispatches the other Jenkins pipelines.

Start from the repository root with Node, pnpm, and `just` available. A local
preview needs a Git checkout and manifests; observing a pushed build also needs
read access to the Jenkins orchestrator job. The safe first check is read-only:

```bash
node genesis/orchestrator/preview.mjs origin/dev
```

A healthy preview exits zero, prints `ORCHESTRATOR DECISION (preview)`, and
marks each non-manual manifest pipeline `BUILD` or `SKIP` for committed plus
uncommitted paths. Use **Pipeline configuration** to add a pipeline, **Commit-message
tags** to request a deliberate dispatch, and **Troubleshooting** when the preview
and Jenkins result disagree.

File names given without a directory are in `genesis/orchestrator/`, and "the
orchestrator Jenkinsfile" is `genesis/orchestrator/Jenkinsfile`.

## Terms

- **Conductor**: the local runtime a participant runs on their own device.
- **DNA**: an application's rule-set, whose content hash defines a distinct network.
- **Edge**: the node services `elohim-edge` deploys: a doorway (the web projection
  of protocol content), `elohim-storage`, and a conductor.
- **Alpha**: the development environment, `alpha.elohim.host`; the fleet is the
  alpha peer pods that `elohim-edge` rolls.
- **Genesis**: `elohim-genesis`, which seeds content and runs acceptance checks.
- **Cut**: the commit up to which the orchestrator treats a branch as settled. It is
  the `__global__` key of the saved `pipeline-baselines.json`, also called the global
  baseline. Each run compares its commit with the cut to select pipelines.
- **Settled**: the cut has reached that commit, so no later run compares its changes
  again. Settled does not always mean built.
- **Owed work**: the changes between the cut and the last run's commit, when that run
  did not move the cut. The next run that dispatches compares them again.
- **Undelivered pipeline**: one that a run sent and that delivered nothing, because its
  deploy was refused or its job does not exist, while the cut moved on. The orchestrator
  remembers its name and reminds you. It does not send it again by itself.

## How it works

1. **Select.** Changed paths and build-process hashes mark manifest steps stale;
   commit tags can force-include pipelines, and baseline debt can widen the
   changeset.
2. **Order.** `dependsOn` ranks only the selected pipelines. It never selects
   an absent prerequisite.
3. **Dispatch.** Each dependency level runs in parallel. A failed pipeline stops
   only the selected pipelines that depend on it, directly or through others. The
   rest still run, and the run ends `FAILURE`. A selected long-running producer is awaited through a detached
   completion barrier when a selected consumer depends on it; otherwise it stays
   fire-and-forget.
   Each pipeline declares its timeout in its Jenkinsfile. The check in
   `pipeline-budget.test.mjs` adds the orchestrator’s own stages to the longest
   dependency chain it can read. The orchestrator timeout must cover that sum.
   Treat it as a minimum. A level waits for its slowest job, and the slowest jobs
   in successive levels can belong to different chains. Check the sum of those
   waits too when estimating elapsed time. Look for ways to shorten a slow job
   before increasing a timeout.
4. **Run Genesis.** On `dev`, a selected pipeline that is to build or deploy (not only verify, measure or profile) and has
   `triggersGenesis: true` adds Genesis unless `SKIP_GENESIS` is set. Genesis runs
   last, unless a pipeline it depends on, directly or through others, returned an
   unsuccessful dispatch result (anything but `SUCCESS` or `UNSTABLE`).
   For a dependency-barrier producer that reflects completion; a standalone
   long-running producer retains its optimistic dispatch result.
5. **Record and reconcile.** Predicted and actual graph artifacts retain the
   plan, downstream results, timings, and stage annotations.

For example, an app-only selection selects only `elohim` before automatic
Genesis inclusion on `dev`; its absent edge and
Sophia prerequisites are not added. A change that selects DNA, edge, and app is
ordered [DNA + edge] → app → Genesis: DNA and edge start together, and edge waits for
the DNA result and refuses its deploy unless that is `SUCCESS`. If the DNA job does not
exist in Jenkins, edge gets no DNA run to wait for and deploys without that check. Step dependencies can make downstream steps
stale in Jenkins; the pipeline-level `cascades` field is retained as registry
metadata and does not itself expand the selected set.

## Local gate knobs

Jenkins is not the only place gates run. Before a push to `dev` reaches the
forge, the repository's pre-push hook (`.husky/pre-push.bash`) runs the local
gate for each project the push changes, through `gate-runner.mjs`. These two
knobs act on that local side only; they change nothing the orchestrator
dispatches.

Both concern gate reuse. With `GATE_EVIDENCE=reuse` (the pre-push default), a
gate whose input closure matches an earlier green verdict is not run again: that
verdict is reused. The input closure, or key, is a fingerprint of everything the
gate reads: its declared inputs, its manifest and recipe, the Rust compiler
version and the submodule pins. The knobs below re-run a reused gate afterwards,
to check that its key really captured what the gate depends on. The full set of
local gate knobs is in the root `CLAUDE.md`.

- `GATE_ENRICH_SAMPLE=on|off` (default `off`) starts one detached re-execution of
  the first reused project in a standalone gate-runner invocation and records
  whether the reused verdict still holds. The sample never
  delays a push and changes no gate decision. Under a push to dev with
  `GATE_REEXEC=on` it starts nothing: see `GATE_REEXEC`.
- `GATE_REEXEC=on|off` (default `off`) re-executes one reused verdict after each
  landing on dev when it is `on`. During the push, each reused gate appends a candidate to a
  scratch file, `<git-common-dir>/landing/reexec/<run id>.jsonl`, where
  `<git-common-dir>` is the main checkout's `.git` directory. The hook ends by
  starting a background process that waits for the transfer to finish and then
  appends its settle line to `<git-common-dir>/landing/settle.log`; a line
  `settle … landed …` means the push reached `dev`. A line `push <id> landed <commit>`
  before it names the push that landed it. Only then does that process
  start `landing-reexec.mjs`. The script picks the reused verdict executed the
  most commits before the landed commit (ties: project, closure, this device's
  own verdict before a sibling device's). It skips if a cargo, rustc, gate or
  sample process is running. Otherwise it re-runs that gate's recipe on the
  landed commit through `enrich-sample.mjs`, the program that also runs the
  `GATE_ENRICH_SAMPLE` re-execution, at `nice -n 19`, with every sample
  building in one shared Cargo target directory. It records the
  comparison with `epr flow enrich` in this device's flow store, the log of work and
  verdicts that `epr`, this repository's own command-line tool, keeps. A red
  re-execution of a reused green is a finding on that gate's key: the gate's
  next `GATE_GRADE` line for that key lists it under disagreements. The script
  writes its one line to `<git-common-dir>/landing/reexec.log`. It decides
  nothing about any landing. `off`, the default, offers and starts nothing: the
  re-run is a real gate run that can take hours and holds a cargo seat, so a
  device turns it on deliberately.

## Pipeline configuration

Each project declares steps and pipeline metadata in `build-manifest.json`.
`elohim/rakia/schemas/v1/build-manifest.schema.json` is authoritative: the
required top-level fields are `manifestVersion`, `pipeline`, `description`, and
`steps`, and every step requires `description`, `inputs`, `outputs`, `depends`,
and `executor`. Dispatchable pipelines also provide `jenkinsPath` (or the
explicit cross-repository job fields). Fields such as `dependsOn`, `manualOnly`,
`triggersGenesis`, `cascades`, `longRunning`, `gate`, and `deployment` are
optional and default in the registry when omitted. `manualOnly: true` keeps a
pipeline out of path-based selection: the orchestrator dispatches it only when a
`[build:*]` tag names it, and otherwise someone starts it in Jenkins.

### Abbreviated manifest shape

This is the manifest for the Elohim Protocol Record (EPR) codec,
`elohim/epr/build-manifest.json`, with its second step, its `gate` block, and its
empty `deployment` block left out:

```json
{
  "manifestVersion": "1.0",
  "pipeline": "elohim-epr",
  "jenkinsPath": "elohim/epr/Jenkinsfile",
  "manualOnly": false,
  "triggersGenesis": false,
  "cascades": false,
  "dependsOn": [],
  "description": "Elohim EPR codec — canonical CBOR + CIDv1 + Ed25519 for the graph substrate (Rust crate + TS SDK)",
  "steps": {
    "rust-build-test": {
      "description": "fmt + clippy + nextest for the elohim-epr and elohim-epr-rea Rust crates",
      "inputs": {
        "sources": ["elohim/epr/**", "elohim/epr-rea/**", "elohim/Cargo.toml", "elohim/Cargo.lock"],
        "buildProcess": ["elohim/epr/Jenkinsfile"]
      },
      "outputs": { "artifacts": ["elohim-epr-rlib"], "verify": null },
      "depends": [],
      "executor": { "stage": "Rust — tests", "function": null }
    }
  }
}
```

A step names the files that make it stale (`inputs.sources` globs, and
`inputs.buildProcess` files, where `File@function` hashes one Jenkinsfile
function), what it produces (`outputs`), the steps it needs first (`depends`,
written `pipeline:step` across manifests), and the Jenkins stage and helper
that run it (`executor`, with `null` for an inline stage). An optional `class`
says what kind of step it is: `build`, `deploy`, `verify`, `measure` or `profile`.
A step without one counts as `build`.

### How to add a new pipeline

1. Have the Jenkins job created. Only someone with a Jenkins administrator login
   can do it; ask the person who maintains this repository, and go on with steps 2
   to 4 meanwhile. The job is a Multibranch Pipeline named exactly as the
   manifest's `pipeline` value, with this GitHub repository as its branch source
   and `jenkinsPath` as its script path. The orchestrator dispatches to
   `<pipeline>/<branch>`, so a job under any other name is never found (see
   [A new pipeline is skipped as not provisioned](#a-new-pipeline-is-skipped-as-not-provisioned)).
2. Create `<project>/build-manifest.json` from the schema and an existing peer
   manifest. Declare source inputs, step dependencies, outputs, and the pipeline
   metadata that actually applies.
3. Add the Jenkinsfile named by `jenkinsPath`; it must accept only
   `UpstreamCause` or `UserIdCause`. Keep the Groovy mirror in
   `build-graph.groovy` aligned when changing graph algorithms; ordinary manifest
   additions need no hand-maintained registry entry.
4. From the repository root, regenerate and validate:

   ```bash
   git submodule update --init sophia
   node genesis/orchestrator/scripts/generate-pipeline-list.mjs
   just _gate-rakia-validate
   just _gate-pipeline-list-fresh
   just gate orchestrator
   node genesis/orchestrator/preview.mjs origin/dev
   ```

   `_gate-rakia-validate` is the schema validator (`rakia` is the manifest and
   build-graph library). It must accept every manifest, the freshness check must
   pass against the regenerated list, the orchestrator gate must pass, and the preview
   must show the new pipeline only for its declared inputs (a manual-only
   pipeline does not appear in the preview at all).
5. Commit the manifest, Jenkinsfile, generated `pipeline-list.json`, and any
   necessary graph/test updates together. After pushing, confirm the orchestrator
   build for that commit dispatched the expected pipelines, allowing the
   documented Genesis inclusion and step dependency propagation described below.

The orchestrator automatically discovers all manifests at startup. In Jenkins,
`build-graph.groovy` finds each `build-manifest.json` and builds the pipeline
registry from them; locally, `pipeline-registry.mjs` loads the same metadata for
`preview.mjs` and the gates. `scripts/generate-pipeline-list.mjs` writes
`pipeline-list.json` from that registry, and Jenkins does not read it. It is
committed for shell tooling that cannot import the registry module:
`scripts/count-pipeline-failures.sh` reads it to decide which Jenkins jobs to
count. That is why steps 4 and 5 regenerate and commit it, and why
`just _gate-pipeline-list-fresh` fails when the committed copy differs.

## Dependency graph

This table covers every pipeline in the generated `pipeline-list.json`, which
lists each manifest that names a `jenkinsPath`; manifests without a Jenkins
target remain local gate metadata.

| Pipeline | Builds | `dependsOn` | Dispatch behavior |
|---|---|---|---|
| `elohim-holochain` | DNA / hApp bundles | — | long-running; triggers Genesis |
| `elohim-conductor` | custom conductor image | — | cross-repository |
| `elohim-edge` | doorway, storage, conductor, edge image | DNA, conductor | triggers Genesis |
| `elohim` | Angular app | edge, Sophia | triggers Genesis |
| `elohim-sophia` | Sophia bundle | — | registered by the orchestrator Jenkinsfile (see below) |
| `elohim-storybook` | component Storybook | — | long-running |
| `elohim-epr` | EPR codec (Rust crate and TypeScript SDK) | — | independent |
| `elohim-eprfs` | EPR filesystem library crates | — | independent |
| `elohim-orchestrator` | this controller's checks | — | the orchestrator's own job, never dispatched; its checks run in the local gate (`just gate orchestrator`) |
| `elohim-steward` | desktop/device build | DNA | manual-only; long-running |
| `elohim-genesis` | seed and acceptance validation | edge, app | runs after the selected levels (see [Genesis](#genesis)) |

The Sophia manifest lives inside the `sophia` submodule, which the orchestrator's
checkout does not initialize, so the orchestrator Jenkinsfile registers
`elohim-sophia` itself. In Jenkins it builds only for `[build:sophia]` or a
manual start, never from Sophia's paths; the preview, with the submodule
initialized, can select it by path. Regenerating `pipeline-list.json` needs
`git submodule update --init sophia` first, or the list drops `elohim-sophia`.

`elohim-conductor` is the one pipeline whose Jenkins job tracks a different
repository: the `elohim-edgenode` job on che-devworkspaces (itself a submodule
of this repo, at `che-devworkspaces/`). Its manifest therefore pins `jenkinsJob`
and `jenkinsBranch`, and its dispatch carries a dedicated parameter set rather
than the standard downstream vocabulary (`FORCE_BUILD`, `DEPLOY_ONLY`,
`CHANGED_PATHS`), because that job declares none of those. `elohim-edge` depends
on it because the storage image embeds the conductor binary. Full chain:
`elohim/conductor-image/README.md`.

## Commit-message tags

Read from the full message of the tip commit on the push being analyzed. Which
tags a run honors depends on how the run started; see
[Which runs honor which tags](#which-runs-honor-which-tags).

Force-dispatch a pipeline regardless of changeset:
`[build:edge|dna|app|genesis|sophia|steward|conductor|eprfs|epr]`
(comma-separated, e.g. `[build:edge,app]`). `dna` names `elohim-holochain`,
`app` names `elohim`, and the other names add the `elohim-` prefix.

Four limits of these names:

- `[build:steward]` ends `NOT_BUILT`, because that job runs only for a person.
- `[build:all]` does nothing in Jenkins. Name each pipeline instead, for example
  `[build:edge,app,dna]`. (Jenkins expands the word before it has loaded the list of
  pipelines.)
- No name selects `elohim-storybook`.
- An unknown name is ignored, with a warning in the orchestrator log.

Three rules about commit tags are easy to get wrong:

- **`[build:*]` force-includes, never subtracts.** Changeset analysis still
  diffs the commit against the global baseline and adds every pipeline with
  matching changed files; per-pipeline baselines add nothing. Only an empty
  commit with no baseline debt dispatches exactly the tag set.
- **`[edge:validate-only]` isolates.** It suppresses the whole dependency
  graph, including force-included `[build:*]` pipelines on the same commit,
  by design: a recording run must not perturb the substrate. Use a separate
  push for anything else.
- **Tag regexes scan the full commit body** (`git log -1 --format=%B`), so
  quoting a tag in prose arms it. A commit body must never mention a bracketed
  tag it does not intend.

Modes:

| Tag | Effect |
|---|---|
| `[skip ci]` (or `[ci skip]`, `[no ci]`) | dispatch nothing. Commits that carry the tag are settled; an untagged commit in the same push, or work that an earlier run owes, stays owed. See "Owed work" below |
| `[owed:let-go]` | beside `[skip ci]` on the same tip: settle everything owed without building it, and forget every undelivered pipeline. Alone it does nothing |
| `[deploy-only]` | dispatch only `elohim-edge` (plus Genesis unless `SKIP_GENESIS` is set), which skips its build stages and redeploys image tags that are already in the project's container registry (Harbor). Webhook runs only |
| `[reseed]` | Genesis wipes `content.db` and reseeds from scratch. Webhook runs only |
| `[edge:validate-only]` | dispatch only `elohim-edge`, which skips build and deploy and runs its Dataplane Validation (the `@dataplane` acceptance scenarios) against alpha's live fleet, so measuring does not restart the pods |
| `[run:verify]`, `[run:measure]` or `[run:profile]` | dispatch every pipeline that declares a step of that class or a later one in the order verify, measure, profile, and run only those steps. So `[run:verify]` covers all three and `[run:profile]` only its own. Nothing is built or deployed, except a pipeline that `[build:*]` names on the same tip |

When tags combine, `[skip ci]` wins over everything, `[edge:validate-only]`
wins over `[deploy-only]` and `[build:*]`, and `[deploy-only]` replaces the
selected set with edge and Genesis. Before pushing `[edge:validate-only]`, run
the preflight checks under "Measuring without deploying" in the root
[CLAUDE.md](../../CLAUDE.md).

**Owed work.** Owed work can hold an Edge build, so a later push of documents
alone can roll the alpha fleet. The pre-push `fleet-roll` check cannot see it,
because it reads only the push's own range. Read the `[owed]` lines in the last
orchestrator log before you push.

**What a landing restarts.** On a push to dev, pre-push also prints
`restart-forecast`, one line each for alpha's storage, doorways, conductors and
website, compared with what the last deploying Edge run published. It only warns.
It prints nothing when the push's own range selects neither an Edge deploy nor
the app pipeline, so it does not announce owed work either.
`GATE_RESTART_FORECAST=off` skips it, and [restart-forecast.mjs](restart-forecast.mjs)
states its rules and limits.

What each run does to the cut:

| How the run ends | The cut | What is owed afterwards |
|---|---|---|
| green or `UNSTABLE`, with no `[skip ci]` on the tip | moves to this commit | nothing. An undelivered pipeline stays on the reminder list; see below for it and for work that is lost |
| red or aborted | stays | everything since the cut |
| `MODE=status`, any result | stays | everything since the cut |
| `[skip ci]`, nothing owed before, every new commit tagged | moves to this commit | nothing |
| `[skip ci]` over an untagged commit or over owed work | stays | everything since the cut |
| `[skip ci]` with `[owed:let-go]`, not red and not `MODE=status` | moves to this commit | nothing; the range was not built |

So there are two ways to clear owed work, whichever kind of run left it:

- **Build it.** Push a commit without `[skip ci]`, or start a run by hand with
  `MODE=auto`. When that run ends green, the work is settled.
- **Let it go.** Push a new tip with both `[skip ci]` and `[owed:let-go]`. This also
  releases work that an earlier red, aborted or `MODE=status` run left. An `[owed]`
  line prints the released range as `LET GO on purpose`; read it, because the tag
  speaks for the whole range from the cut.

If you do nothing, the next push without `[skip ci]` compares the owed work together with its
own changes and builds what both select.

Details of the table:

- On the first run of a branch or change request there is no cut yet. A `[skip ci]`
  tip then sets the cut to its own commit, unless the run ends red or is a
  `MODE=status` run.
- A settled commit can run again and end red. The cut is already that commit, so
  nothing is owed.
- To find untagged commits, a `[skip ci]` run needs the whole range since the
  previous run. If the shallow clone ends inside that range, the run fetches the
  full history once. If the range is still cut short, or Git gives no answer, the
  cut stays. `[owed:let-go]` settles the range in that case too.
- Letting work go removes its files from the next comparison. It does not remove
  changes of a build-process input, such as a Jenkinsfile, which the orchestrator
  also tracks by hash. If the new hash was not recorded by a planned run, the next
  run still selects the pipeline by it. This needs an earlier stored hash and a
  recorded successful commit; when either is missing, only the changed files count.

**Work that is lost without being let go.** `[edge:validate-only]`, `[deploy-only]`,
`[run:…]` and the fixed manual modes build only part of what the range selects, but
move the cut when they end green or `UNSTABLE`. No later run compares that range
again (row 321 of the [backlog file](../data/timeline/backlog/steward-device-arrival-open-items.md)). The same holds for a
Genesis that ran and failed. A long-running pipeline that fails after a dispatch
without waiting is not built again either: see [Baseline state](#baseline-state).

**Undelivered pipelines.** An `UNSTABLE` run moves the cut even when a pipeline it
sent delivered nothing. The checkpoint then keeps that pipeline's name, with the first
commit at which this happened, under the key `__undelivered__`. A name is stored when:

- the pipeline refused its deploy (its Jenkins description starts with
  `DEPLOY-REFUSED:`), also when it failed afterwards;
- Jenkins has no job for it;
- the call that starts Genesis failed, so Genesis never ran; or
- Edge did not deploy because the DNA build beside it did not end `SUCCESS`. DNA is
  then stored too.

The list is only a reminder. It never changes what a run selects or sends, nor the
run's result: a run can end green and still have a name on the list. Every run that has
one says `undelivered: <name> since <commit>` in its log and its Jenkins description,
with the tag that sends the pipeline.

To clear a name, get the pipeline built. A change to its own files does that, and so
does a build tag; for Edge use `[build:edge] [edge:roll]`, which restarts the alpha
fleet. `elohim-storybook` has no build tag. Or let the name go with `[skip ci] [owed:let-go]`, which clears the whole list. A
build clears the name of:

- DNA and the app, when the orchestrator waited for the build and it ended `SUCCESS`.
  It waits for DNA only when a pipeline that needs DNA, such as Edge, runs beside it,
  so `[build:dna]` alone does not clear DNA;
- Edge, Genesis and the others it waits for, when the build delivered, `SUCCESS` or
  `UNSTABLE`;
- Storybook and the steward app, as soon as Jenkins accepts them into its queue, because
  the orchestrator never waits for them. Whether they start and pass is not known.

If a run builds Edge while DNA is on the list and not built beside it, the log warns:
Edge can then deploy without that DNA. The run goes on. Row 322 of the same backlog
file lists the rarer cases in which a name is lost or stays too long.

The orchestrator log has three `[owed]` lines for this:

- one when a run loads a cut that is not the previous run's commit;
- one when a run leaves the cut where it was. It names the pipelines that were
  selected and not delivered, or says that the run did not work them out. A
  pipeline that went green below the class the range asked for, such as an Edge
  that only validated, counts as not delivered. When an untagged commit under a
  `[skip ci]` tip is the reason, a `[baseline]` line names that commit;
- `the cut moves past …`, when a run moves the cut over work it did not deliver.

`[conductor:…]` parameterizes the custom-conductor image build, so a variant can
be built from a commit message. The tag also dispatches `elohim-conductor`, so
it needs no `[build:conductor]` beside it. Items are comma-separated and the tag
can repeat:

| Item | Effect |
|---|---|
| `prof` | heap-profiling build with the `jemalloc-prof` allocator, published to the separate `elohim-edgenode-prof` image repository and never as the conductor tag edge deploys |
| `canary` | also build the deployable storage image embedding this conductor |
| `no-push` / `dry` | build only, no Harbor push |
| `hc=<branch>` | holochain fork branch, consulted only if the `elohim/holochain-conductor` submodule pointer is unreadable, since an exact SHA outranks a branch tip |
| `features=a+b+c` | raw `HC_FEATURES`, replacing the job's whole default feature set (`+` separates features because `,` separates items); overrides `prof` |
| `iroh` | accepted for old commit messages; selects the default feature set, so it has no effect |
| `tx5=<branch>` | accepted for old commit messages; parsed but not forwarded, so it has no effect |

```
git commit --allow-empty -m "build(conductor): allocator profile [conductor:prof,canary]"
```

The **conductor commit** comes from this repo's submodule pointer when readable,
so the image corresponds to committed source. If that pointer is unreadable,
the documented `hc=<branch>` fallback can select branch source instead.
The **default feature set** stays in the
job: a second copy here would drift, and the feature set without `jemalloc` is
the one carrying the conductor heap leak, so it must not be reachable by
mistyping a tag.

List `jemalloc` yourself in a `features=` item. Nothing checks the list, and a
list without `jemalloc-prof` is published as a production conductor under the
tags edge deploys.

The `[conductor:…]` grammar has one home, `commit-tag-parser.mjs`, which the
orchestrator Jenkinsfile calls. The `[build:*]` names Jenkins acts on live in
the `buildTagAliases` map in its Checkout stage, so a new pipeline has no name
until someone adds one to that map in `genesis/orchestrator/Jenkinsfile`.
That map is the one to change for a new pipeline. The parser has a copy of its own,
`BUILD_TAG_ALIASES`, which Jenkins does not use for these names and which may lack
some of them.

### Which runs honor which tags

The opening banner of every orchestrator run prints the run kind on its
`Trigger:` line, followed by the Jenkins build cause:

- A webhook run (`WEBHOOK`) was started by a GitHub push; its cause reads
  `Push event to branch <name>`.
- A timer run (`TIMER`) was started by the daily cron (see
  [Triggers](#triggers)); its cause reads `Started by timer`.
- A manual run (`MANUAL`) is any other start: a person pressing Build, a
  replay, or a branch-indexing scan.

| Tag | Webhook run | Timer run | Manual run |
|---|---|---|---|
| `[skip ci]` | honored | honored | honored |
| `[owed:let-go]`, beside `[skip ci]` | honored | honored | honored in every mode but `status` |
| `[build:*]` | honored | honored | honored in `auto` mode |
| `[conductor:…]` | honored | honored | honored in `auto` mode |
| `[edge:validate-only]` | honored | honored | honored |
| `[run:…]` | honored | honored | honored in `auto` mode |
| `[deploy-only]` | honored | ignored | ignored |
| `[reseed]` | honored | ignored | ignored |

A person who starts the job with a `MODE` other than `auto` (see
[Starting a run by hand](#starting-a-run-by-hand)) gets that mode's fixed
pipeline list, and `[build:*]` and `[conductor:…]` do not add to it.
The `[edge:validate-only]` commit tag overrides that fixed list and dispatches
only Edge; `[skip ci]` still suppresses all pipeline dispatch.

`[deploy-only]` and `[reseed]` are limited to webhook runs so that a timer run
or a replay of the same commit cannot redeploy or wipe content again unasked.
The force tags have no such limit (see [Triggers](#triggers)).

## Run behavior

### Skipped builds and result semantics

Each downstream Jenkinsfile in this repository sets
`overrideIndexTriggers(false)` and checks what started it; the cross-repository
conductor job does neither. Most run for the orchestrator (`UpstreamCause`) or a
person (`UserIdCause`). The app (`elohim`), `elohim-epr`, and `elohim-eprfs`
also accept `BranchIndexingCause`, and `elohim-steward` runs only for a person.
A build started any other way skips itself and ends `NOT_BUILT`. Orchestrator runs
of one branch queue; a newer run does not abort the active one.

`pipeline-results.mjs` holds the shared classification: `SUCCESS` and
`UNSTABLE` count as success, `FAILURE` is a failure, `ABORTED` is waste, and
`NOT_BUILT` is skipped. A `NOT_BUILT` build usually did not run (the exceptions are under
[A pipeline shows `NOT_BUILT`](#a-pipeline-shows-not_built)) and an `ABORTED` build
never reached a verdict, so neither is a pass. A downstream build ends
`ABORTED` when a person stops it or when the orchestrator run waiting on it is
aborted; a long-running pipeline keeps running even then. A newer Edge, DNA or Sophia
build also interrupts an older one of the same job and branch, for Edge even in the
middle of a deploy. A downstream readiness or measure step must not read
`NOT_BUILT`, `ABORTED`, or `UNSTABLE` as green or as zero failures. Before
trusting an authoritative pass, require `lastBuild.commit == HEAD` and a
terminal `SUCCESS` result. Advisory classifications do not establish readiness.

### Baseline state

A baseline is the last commit the orchestrator treats as built. Each run
archives `pipeline-baselines.json` as a build artifact. It holds a global
baseline (the `__global__` key, called the cut in this guide) and one baseline per pipeline. The next run
checks up to ten completed builds of that branch, newest first. If a checkpoint
is missing, incomplete or contains an unverified global from a failed run, it
retains newer pipeline commits and looks for an earlier verified dispatch base.
Build #1 can bootstrap. When a later run finds no usable checkpoint in that
window, a pull-request run compares its whole range from the target branch instead, when
Git can name where it left that branch. Any other run without `FORCE_COMMIT` stops with an
error and dispatches nothing.

To recover from that:

1. In Jenkins, open the job `elohim-orchestrator`, then its `dev` branch. There, open
   the last build before the gap whose console shows the dispatch range and
   a completed `[baseline:post] archived` checkpoint.
2. On that build's page, under **Build Artifacts**, open
   `pipeline-baselines.json` and read the full `__global__` SHA. Its first
   characters must match the post line in the log.
3. If that build was red, its log must also say that the input global was
   preserved. If the checkpoint names no pipeline, its `__emptyPipelineBaseline__`
   must equal its `__global__`, or the build must be a successful first build.
4. On the same branch, choose **Build with Parameters**, leave `MODE=auto` and
   enter that SHA as `FORCE_COMMIT`.
5. Check the recovery run: its `Comparing HEAD against` line names the SHA, and
   its last `[baseline:post] archived` line matches the new artifact.
6. Then let automatic runs go on.

If no build in the history passes steps 1 to 3, or the recovery run saves no
usable checkpoint, keep dispatch stopped.

Each run diffs the commit being built against the global baseline. Plan and
execute checkpoints retain the input global. A completed post checkpoint for
`SUCCESS` or `UNSTABLE` advances it to the commit the orchestrator built, so
the next push does not re-select that range. A pipeline that such a run sent without
delivering anything is remembered under `__undelivered__` (see "Undelivered pipelines"
under [Commit-message tags](#commit-message-tags)). Two kinds of run end green and
still keep the global they loaded: `MODE=status`, and a `[skip ci]` tip over
owed work without `[owed:let-go]` (see "Owed work" under
[Commit-message tags](#commit-message-tags)). When the run ends `FAILURE`,
`ABORTED`, or `NOT_BUILT`, the global baseline goes back to the one the run
loaded, so the next run diffs the same range again, plus any new commits, and
re-selects what failed. A per-pipeline baseline moves to the commit only when
the orchestrator waited for that pipeline and it returned `SUCCESS` or
`UNSTABLE` without refusing its deploy (for Edge, the DNA build beside it must also have
ended `SUCCESS`). An app deploy refused because the fleet was not ready for writes is sent
again by a later ordinary `auto` run that finds the fleet ready and dispatches nothing the
app depends on, even a run started by the timer or by an unrelated push. The baseline holds
on every other result: `FAILURE`, `ABORTED`, `NOT_BUILT`,
`ERROR` (a dispatch call that threw), or a job that is not provisioned. A
long-running pipeline that no selected pipeline depends on is dispatched
without waiting, so its baseline advances at dispatch. If it later fails, the
failure shows only in that pipeline's own Jenkins view, and the next push does
not re-dispatch it unless its files change again or a `[build:*]` tag names it.
Per-pipeline baselines never add a pipeline to the selection; every `auto` run without `FORCE_COMMIT` reads
them, through the already-built filter described below, to drop pipelines already built.

For example, a run builds DNA and edge together; DNA succeeds and edge fails. The DNA baseline moves to this commit and edge's
stays where it was. The run ends `FAILURE`, so the global baseline goes back,
and the next push re-dispatches both DNA and edge.

**The already-built filter.** The global baseline can stay behind while single
pipelines move on, so the global comparison alone selects too much. A run with
`FORCE_COMMIT` skips the filter, so it can rebuild what is already built and, on `dev`, roll
alpha. On every other `auto` run, whatever its trigger, `applyAlreadyBuiltFilter` looks at
the selected pipelines again:

1. It groups them by their own baseline in `pipeline-baselines.json`.
2. For each group it repeats the plan stage's manifest walk from that baseline.
3. It drops a pipeline only when that walk does not select it and no pipeline
   that stays still needs it. A `longRunning` producer that a remaining pipeline
   depends on always stays.

The filter reads only Git and the manifests, never Jenkins's build history. The
[filter's design](../docs/superpowers/specs/2026-09-22-orchestrator-already-built-filter-design.md)
gives the reason and the incidents behind it.

### Genesis

Its own changed inputs or `[build:genesis]` select Genesis, as does step 4 of
[How it works](#how-it-works), which applies only on `dev`. It runs outside the
dependency-level loop, after the other selected pipelines. Its `dependsOn` decides which
failures skip it: when a pipeline it needs, directly or through others, was waited for and
ended in anything but `SUCCESS` or `UNSTABLE`, Genesis is skipped. A failure elsewhere,
such as in `elohim-eprfs`, does not stop it, and neither does a Jenkins job that does not exist. A failed Genesis run marks the
orchestrator `UNSTABLE`. Genesis detects its target environment from the
branch (see [The wrong environment was targeted](#the-wrong-environment-was-targeted)).

A long-running pipeline that no selected pipeline depends on, such as a DNA
build forced alone with `[build:dna]`, is not awaited, so Genesis tests
whatever is already deployed and a green Genesis says nothing about that build.

#### Per-peer seeding

Genesis probes each peer's conductor before seeding, seeds the peers that are
ready, and reports the rest as unready instead of aborting the stage.
Partial-cluster is the steady state in P2P architecture, so readiness is judged
per peer and no single pod's health gates the whole seed. When some conductors
are unready, `runProbedSeeder` in `genesis/Jenkinsfile` marks the run `UNSTABLE`
and seeds the ready ones; when none is ready, it marks the run `UNSTABLE` ("All N
conductors unreachable — skipping seed") and skips the seed. The Verify Seeding
stage marks the run `UNSTABLE` for peers whose storage is unreachable and fails
it when a reachable peer is empty or no reachable peer has content.
`actual-build-graph.json` carries Genesis's per-peer readiness and seed details
under its result's `stageAnnotations`.

### Triggers

A push reaches the orchestrator through its Multibranch job, which starts the
branch job with the cause `Push event to branch <name>`: a webhook run. That job
indexes `dev` and pull-request branches; other branch names never reach it.
A run off `dev` and `main`, a pull request included, dispatches only `elohim-edge`, for its
quality gates and local builds. Changed files and tags add no other pipeline there, and
nothing is published or deployed. The
only trigger the orchestrator Jenkinsfile declares is a daily cron at 09:00 UTC,
which exists for the iroh parity soak (a nightly stage that runs
`elohim-storage`'s `iroh_*` tests with the iroh features). The branch job serializes
orchestrator runs: if a release cascade is active, a timer run or newer webhook
queues until it finishes rather than aborting it. Once started, each run uses the
existing milestones, trigger and tag checks, changeset analysis, and per-pipeline
baseline logic. A timer run plans like any other run and honors the tip commit's
tags as [Which runs honor which tags](#which-runs-honor-which-tags) shows. Like
every run, it then applies the already-built filter (see [Baseline state](#baseline-state)),
unless a `[build:*]` or `[conductor:…]` tag forces the pipeline. The anti-patterns
museum linked under [Troubleshooting](#troubleshooting) records the retired
webhook double-fire trap.

### Starting a run by hand

Someone with a Jenkins login can start a branch job of `elohim-orchestrator`
from its Build with Parameters page. Webhook and timer runs use the defaults.

| Parameter | Default | Effect |
|---|---|---|
| `MODE` | `auto` | `auto` selects from the changeset. `status` dispatches nothing and reports deployment status. `rebuild-all` dispatches DNA, edge, and app; `rebuild-edge` dispatches edge; `rebuild-app` dispatches the app; each adds Genesis unless `SKIP_GENESIS` is set. `genesis-only` dispatches Genesis alone |
| `SKIP_GENESIS` | off | in `auto` mode, skip the automatic Genesis include for a selected `triggersGenesis: true` pipeline; a Genesis selected by its own inputs or by `[build:genesis]` still runs. The manual modes and `[deploy-only]` check it for their fixed lists |
| `DEPLOY_ONLY` | off | the same as `[deploy-only]` |
| `RESET_STORAGE` | off | the same as `[reseed]` |
| `VERIFY_DEPLOYMENT` | on | run the Verify Deployment stage |
| `FORCE_COMMIT` | empty | diff from this commit instead of the global baseline |

### The gate worker

`gate-worker/` holds a separate Jenkins job that runs one named gate for one commit, as an early warning that no
gate decision reads. A person sets it up and starts it. The orchestrator never does. Setup, tests, first runs and undo:
[gate-worker/README.md](gate-worker/README.md).

### Health checks

The orchestrator keeps no list of health endpoints: each manifest's
`deployment.targets.<env>.healthCheck` names one per environment. The
Pre-flight Health Check stage probes the `alpha` endpoints and warns; the
Post-flight Health Check stage probes them after dispatch and marks the run
`UNSTABLE` if any is unhealthy. A dispatch to a pipeline that declares a health
check carries `FORCE_DEPLOY=true` (false on an `[edge:validate-only]` run). The
Verify Deployment stage compares deployed versions with the commit using the
hand-kept `VERSION_ENDPOINTS` map in the orchestrator Jenkinsfile, and a
mismatch only prints a warning.

## Before editing orchestrator dispatch logic

Read these modules before changing the Execute Builds stage, dispatch ordering,
or trigger logic:

- `graph-walker.mjs` (`walkGraph`) performs local changed-path detection for
  pre-push gates and `preview.mjs`; it reports affected pipelines but deliberately
  does not propagate staleness. `graph-walker.test.mjs` covers it.
- `build-graph.groovy` (`walkBuildGraph`) is Jenkins's server-side manifest walk;
  it propagates stale manifest steps through step dependencies and returns the
  selected pipeline/step map. No test exercises it directly.
- `preview.mjs` combines the local walker with registry metadata to print the
  pre-push prediction. It does not read a commit message, so commit tags take
  effect only in Jenkins.
- Jenkinsfile `groupByDependencyLevel` owns pipeline-level ordering of the final
  selected set; `triggerPipeline` owns dispatch and result classification.
- `timer-dispatch.mjs` owns the `groups`/`decide` phases of the already-built
  filter — git and manifest reads only, no glob matcher of its own.
- `commit-tag-parser.mjs` holds the `[conductor:…]` grammar that Jenkins calls, and copies of
  the `[build:…]` and skip rules for local tools. The orchestrator Jenkinsfile parses the other
  tags that decide what is dispatched (Checkout stage and its helpers). A few tags are read only
  downstream, such as `[conductor-roll]` in the Edge pipeline and `[dna:migrate]` in the DNA hash check.
- `reconcile-build-graph.mjs` compares `predicted-build-graph.json` against
  `actual-build-graph.json`, archives the result as `build-graph-reconciliation.json`
  and marks the orchestrator UNSTABLE on drift.

Key invariants that naive edits break: a failed pipeline in a dependency level must doom only its transitive dependents
(`doomDependents`) and still end the run `FAILURE`, while a failed Genesis only makes it `UNSTABLE`;
waited baselines advance only after confirmed success; standalone long-running
pipelines retain their deliberate optimistic baseline; and Genesis stays outside
the levels loop. Algorithm changes must keep the Groovy walker, local preview,
and their tests aligned. Manifest metadata changes need matching ordering tests,
not a second hard-coded registry.

## Build-graph evidence

The pipeline writes and archives `predicted-build-graph.json` before dispatch,
then `actual-build-graph.json` after dispatch. The actual artifact records
downstream results, durations, dependency levels, and hydrated stage
annotations. `reconcile-build-graph.mjs` compares them; a disconnect marks the
orchestrator UNSTABLE and supplies investigation pointers. `pipeline-registry.mjs`
loads pipeline metadata directly from manifests, so do not build a second
registry or result classifier.

## Troubleshooting

Before calling a red build a regression, or before changing a measure or the
baseline, read the
[recurring CI and orchestrator anti-patterns museum](../docs/content/elohim-protocol/history/2026-06-02-ci-orchestrator-recurring-anti-patterns-museum.md).
Each entry gives the symptom and the fix. Two further traps:
`process apparently never started` / `exit code -2` is not a launch flake until you
have ruled out an env value over 128 KiB, and a `NOT_BUILT` or `ABORTED` run is not
a measurement. A red alpha surface right after a push is
usually deploy lag or stale seed state, not a code bug: compare the running
image with `dev` before you change code
([eve cold-install shakeout](../docs/content/elohim-protocol/history/2026-06-24-eve-cold-install-timeout-overnight-shakeout.md)).
[`CI_RELIABILITY.md`](CI_RELIABILITY.md)
in this directory is a dated incident note on build-state persistence and the
Stage View layout.

Why a deploy stage cannot be dispatched as its own graph node (`DEPLOY_ONLY` is the tactical answer, brit attestations the strategic one):
[deploy is not a graph node](../docs/content/elohim-protocol/history/2026-06-02-deploy-is-not-a-graph-node.md).

### The preview and Jenkins disagree

The two start from different inputs. The preview does not read commit
messages, so tags change only the Jenkins run. It diffs against the base ref
you pass plus uncommitted files; Jenkins diffs against its global baseline,
which spans several pushes after a failed run. Jenkins also marks a step stale
when a build-process file's hash changed and propagates staleness through step
dependencies, while the local walker matches build-process files only when they
appear in the diff and does not propagate. Jenkins adds Genesis on `dev`, never dispatches the orchestrator itself, cannot see the Sophia
manifest, and on every `auto` run without `FORCE_COMMIT` drops pipelines already built at the commit unless
force-dispatched. To
compare Jenkins's own plan with what it dispatched, read the
`build-graph-reconciliation.json` that `reconcile-build-graph.mjs` archives on
the orchestrator build.

### A pipeline shows `NOT_BUILT`

It has not passed, and usually nothing ran. Something other than the orchestrator or a
person started the build and it skipped itself. Two other cases did run in part: an
Edge or DNA build that a newer one interrupted can end so, even after it began to deploy,
and so does a validate-only Edge run that could not measure the fleet. Check the orchestrator build for the same
commit to see whether the pipeline was selected and what it returned.

### The orchestrator run is `UNSTABLE`

The log names the cause: a dispatched pipeline returned `UNSTABLE`, a job is
not provisioned, Genesis failed, reconciliation found a disconnect, the
Post-flight Health Check found an endpoint unhealthy, or a later stage such as
Verify Deployment or the iroh parity soak (see [Triggers](#triggers)) hit an error.
Check the archived baseline and the `[baseline:post] archived` log line. An `UNSTABLE` run that
published its post checkpoint advances the global. If the agent died after
plan or execute and post never archived, the next run resumes at the input global.
To run a pipeline again at the same commit, push an empty commit with its
`[build:*]` tag.

### Genesis is not running

Check that Genesis was selected (it is added by itself only on `dev`) and that the
log does not show it as `SKIPPED-BY-UPSTREAM-FAILURE`; that line names the failed pipeline. `[edge:validate-only]` suppresses Genesis, and
`SKIP_GENESIS` suppresses the automatic include. On a timer run, the
already-built filter can leave no pipeline that adds Genesis. See
[Genesis](#genesis).

### A new pipeline is skipped as not provisioned

When a manifest declares a pipeline whose Jenkins job does not exist yet, the
orchestrator logs it as not provisioned, marks itself `UNSTABLE`, and continues.
That run moved the global baseline past the commit, so creating the job (step 1
of [How to add a new pipeline](#how-to-add-a-new-pipeline)) does not build the
pipeline. Until the orchestrator builds it, every run names it as undelivered in its log
and description.
Push an empty commit with its `[build:*]` tag, once `buildTagAliases` has a name for
it. A build that someone starts by hand in Jenkins builds it too, but the orchestrator
does not see that build and keeps the name.

### The wrong environment was targeted

Check the branch. The orchestrator passes branch info to pipelines: it runs
each downstream job on the pushed branch (the cross-repository conductor job
runs on its pinned branch), and each pipeline chooses its environment from the
branch name.

- dev → alpha; main → prod, and an orchestrated Edge deploy on main rolls alpha too, because the orchestrator sends `FORCE_BUILD` and `FORCE_DEPLOY`. Production is only recorded as paused in a comment; the Edge prod deploy stage has no check for it. From any other branch the orchestrator deploys nothing

Genesis, for example, sends `main` to `elohim.host`, `staging` and `staging-*`
to `staging.elohim.host`, and every other branch to `alpha.elohim.host`. Only
`dev` and pull-request branches reach the orchestrator (see
[Triggers](#triggers)); a pull-request run starts the `PR-<n>` Edge job,
which never deploys. On `dev`, the `elohim-edge` alpha deploy stage runs on every
orchestrator dispatch that is not below deploy. Below deploy are, for example,
`[edge:validate-only]`, a `[run:…]` tag with neither `[build:edge]` nor `[deploy-only]` beside it, and a change that makes only the
`dataplane-validation` step stale while no `[build:edge]` forces a full run. So any other
push to `dev` that selects edge can roll alpha's peer pods, unless the DNA build beside it
does not end `SUCCESS`. The comment above `VERSION_ENDPOINTS` in the orchestrator
Jenkinsfile records production as paused.

## Forecast a distributed build

Before a push, the forecast shows whether another of your devices is already running
the same local gate, so that you do not both pay for it. For what Jenkins will
dispatch, use the preview at the top of this guide instead.

Run `just status sprint forecast` or add `--json`. The forecast combines the
local origin/dev comparison, working changes and live local write declarations
with gate history and native verification requests. A possible duplicate is
a project overlap. Check the exact commit and closure before acting. Remote
capacity stays unknown when the only signal is head exchange. For agentic-tools, agentic-shift and memory-ceremony, compare
`items[].inputs.digest` for the same project across devices. A matching digest
(a hash of the files that gate declares as its input) covers declared inputs at HEAD only. To compare two pending requests, match
`project`, `commit` and `closure` in `items[].pending[]`. For example, two
EPRFS requests for the same commit with different closure hashes need separate
verification. The forecast cannot skip a gate.
Historical producer seconds and time spent after a failure are observations.
Neither establishes time saved by this change.

For a single wakeup use `just status sprint wait forecast` in the background.
Add `--notify codex` to queue a fixed notice in the invoking thread. The wait
ignores its starting backlog, then reports a newly available verification
request or a newly predicted gate estimated at ten minutes or more. Use
`--timeout 3600` for a one-hour limit. If the installed CLI predates sprint
reads, set EPR_BIN to the absolute path of a verified candidate. A one-shot
forecast can still show local work with the station ledger unavailable.

Run `GATE_CRATE_ATTEST=shadow just gate eprfs` on a clean commit to inspect
per-crate evidence. The runner signs separate shadow steps only after full
workspace success. `brit-build-ref` is a separate program installed with `brit`, this
repository's Git-compatible tool. Check each logged step using
`brit-build-ref --repo . build get --step gate:eprfs-crate-shadow-CRATE --commit SHA`
with the full commit ID. Compare inputsHash with the reported key and verify
the local signer by comparing agentId with the result of
`brit-build-ref --repo . signer --json` on the producing device. A missing or
mismatched signer leaves the result unconfirmed. Zero seconds means no independently measured crate duration.
Leave GATE_NARROW in shadow. Unset GATE_CRATE_ATTEST to stop writing shadow notes.
