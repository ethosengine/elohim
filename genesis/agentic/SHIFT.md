# Bounded delivery shifts

> **Status: dormant.** Nothing starts a shift automatically (no devfile `postStart`, no hook). It runs only when
> invoked. Native host-envelope, baseline delegation and publication-lease adaptation are covered by
> the prerequisite tests; no unattended re-arming or completed delivery is implied. Current evidence
> and remaining obligations: `genesis/data/timeline/backlog/shift-launcher-lease-and-session-adaptation.md`.

The shift launcher carries one authorized task through a retained worktree, durable
evidence, independent native acceptance, and publication. Claude and Codex share
the launcher and its private `.claude/shifts/<id>/` state. The deadline is an
absolute UTC time, with a maximum objective budget of 2,400 minutes. Downtime counts.

```bash
just dev shift start .claude/shifts/my-task/declaration.json --runtime codex
just dev shift status my-task
just dev shift resume my-task
just dev shift resume my-task --runtime claude
just dev shift stop my-task
just dev shift recover
```

Run these from the owning isolated Git worktree. `start` takes JSON or YAML. Copy
`shift-contract.example.json` and fill its placeholders from the user's task and
the existing native flow records. The objective is separately validated against
`.claude/schemas/objective.schema.json`; its `measure.run` must print one finite
number and run in this worktree. Keep all private input files under the owning
worktree. Never embed runtime credentials in declarations or evidence.

The original authorization file needs `build: true`, `source` identifying the
user instruction, and the same `deadline` as the declaration. `landing: true` is
separate authority for gated landing and push. Household restarts additionally
need `household_lifecycle: true`. A separate revocation file starts with
`{"revoked": false}`; changing it to true stops execution. Do not rewrite original
authority to simulate a fresh grant. A covenant variance grants neither build nor
publication authority.

Freeze the completion boundary in `mode`. `delivery` retains the household,
gated publication and downstream CI requirements. `local-delivery` carries a
task to an independently accepted, clean committed revision on this device:
it requires the declared owner gates and consecutive objective measurements
at that exact revision, and refuses `household`, `lifecycle`, `land`, `push`
and `ci` operations. It may commit and fulfill the original native commitment;
its terminal state is `local-complete`, with no publication claim. `rehearsal`
remains limited to agent, measure and gate operations and establishes neither
fulfillment nor acceptance. Mode is immutable with the contract, checked again
on load/recovery, and a completed local delivery revalidates acceptance, current
clean source and its exact-revision evidence on resume. This boundary is covered
by `shift_test.py`'s local-delivery regressions and
`shift_initialization_test.py::Initialization::test_local_delivery_is_frozen_and_forbidden_effects_refuse_before_readiness`.

`intent`, `commitment`, `scope_cid`, and `habit` name the native claim made with
`epr flow claim --serves`. Preserve the intent's existing scope CID. A sprint ID,
branch name or conversation ID is never a substitute. The journal may evolve;
the objective, execution contract and original authorization are frozen.

Register the implementer before making a commitment that needs appointed
acceptance, then claim through that registered session:

```bash
epr actor claim --as <actor> --session <session>
epr flow claim --on <gap> --session <session> --brief <brief> --serves <habit>
epr flow context <original-scope-cid> --json
```

Do not add `--as` to that flow claim. Explicit named attribution intentionally
takes precedence over `--session`; it records the provider but does not pin the
registered actor claim. Direct named claims remain valid existing records, but
that name alone is insufficient for appointed acceptance. Readiness requires
native attribution eligibility for the exact commitment, including its exact
registered claim and original provider, before baseline or agent dispatch.
Absent native support, missing binding, corrupt records, or conflicts refuse.
Inspect `reconciliation.assertions[].commitments[].attribution` on that exact
commitment: `eligible` must be true, `actor_claim` names the registered claim,
`witness` names the binding ruling when one was needed, and `issues` must be
empty. These are native resolver results; never fill missing fields by inferring
identity from matching names.

For an existing unbound commitment, an explicit native ruling can bind its
original provider to an exact registered claim:

```bash
epr flow note --on <exact-commitment-cid> --kind ruling --bind-actor <exact-registered-actor-claim-cid> --session <registered-session> --reason <text>
```

The named claim must be the session's current claim and its provider must match
the commitment exactly. This path cannot override an existing direct actor pin
or choose among conflicting witnesses. Preserve the original commitment and
fulfillment bytes and CIDs: the ruling adds attribution only, with no stock or
discharge change. Never replace the promise or fabricate fulfillment to repair
attribution. A fresh independent appointment pins the exact binding ruling CID;
a later ruling cannot rehabilitate an earlier invalid appointment or acceptance.
Binding grants no build, landing, or push authority and cannot clear a stop
marker or extend a deadline.

List private executable dependencies in `input_files`, including the objective
helper, household/CI wrappers and their private imports. `start` freezes their
SHA-256 hashes. Missing or changed bytes refuse readiness, dispatch, recovery and
closure. Direct private command targets must be listed; produced reports and
proof files are evidence outputs, not executable inputs. Tracked source scripts
remain bound to the verified Git revision.

Readiness requires an isolated worktree, installed tools and ark, Linux user/PID
namespace support, actual Claude/Codex authentication, successful tool canaries
under their normal approval/sandbox policies, available resource leases,
manifest-selected gates, and a completed numeric baseline. No permission bypass
flags are used. Each failed initialization retains its own evidence directory.
Before paid canaries, readiness probes native capacity by claiming and releasing
the required leases; an occupied resource is not necessarily full.
Retrying `start` with the identical input is allowed only before publication of
execution state. Changed input, corrupt state or an expired deadline refuses.

The exact generated session and governance-gate observer ledgers in
`shift-observer-paths.json` may remain modified and unstaged. Their set is pinned
in the contract. Their bytes are preserved; they are never staged with source.
All other source changes make readiness unclean, as do staged observer edits.
This exception is needed because authenticated runtime canaries execute the
repository's normal observation hooks and successful gates update architecture
findings, including below-ceiling recovery observations. It does not waive any
source gate or permit neighboring files to change.

Each operation has a frozen ID and arguments. Available kinds are:

| Kind | Declaration and result |
| --- | --- |
| `agent` | `prompt`, optional `readonly`; saved exact session ID and JSONL transcript |
| `measure` | `argv`; or `objective: true` to run the frozen objective oracle; optional `artifact` records built binary SHA-256 |
| `gate` | `project` from manifest-selected `verification`; runs `just gate <project>` |
| `household` | `argv`, `oracle`, `proof`, and `binary` linking a build operation and host PID record |
| `lifecycle` | Authorized `just mesh storage-restart <peers>` only; deterministic host execution |
| `native` | Frozen `epr flow ...` command; `commit_revision: true` on fulfillment appends the exact dispatch SHA as `--commit` |
| `commit` | `message`; stages explicit paths within frozen scope, refuses unrelated index contents |
| `land`, `push` | Current native acceptance, exact-revision evidence, separate authority, clean landing checkout on `dev` |
| `ci` | Frozen read-only inspection command and structured `proof` for declared `downstream` pipelines |

Declare `resource: cargo|mesh|disk-heavy` on operations that use one lease, or an
explicit list such as `resource: [cargo, mesh]` when a storage build also checks
household ownership. Publication may explicitly name `dev-integration`,
`jenkins-dispatch`, `alpha-fleet`, and `lane:<id>`; their native peer verdict must
still admit the hold. `measurement_resource` accepts the same forms for the
readiness baseline; omitted/null or an empty list means no lease. Names must be
known and unique. The host claims the set in sorted order, rolls back its own
claims if acquisition fails, and releases every held resource after the operation,
including failed readiness attempts. Nested commands in the PID namespace
delegate checks only for a requested member of that held set, validated against
its current host lease; they cannot renew its TTL, release it, change class, or
expand to another resource.
The readiness baseline uses the same authenticated host delegation as execution.
Readiness and each guardian incarnation open their own native process-owned
envelope and close it through `epr session close`, retaining both receipts. These
envelopes never take the caller's identity, actor appointment or acceptance authority.
The household verify lease retains its original 1,800-second limit; publication
leases are bounded to 600 seconds. Both baseline and guardian fence the entire
operation at the shortest original lease budget, without renewal; a late success
receipt cannot establish success during recovery. The only
persisted workload environment overrides are `MESH_DIR`, `MESH_TRANSPORT_BACKEND`,
and `CARGO_TARGET_POOL_FAMILY`; runtime authentication remains in the runtime's own
configuration. Pin `MESH_DIR` when using a retained household outside this worktree.

Native context, original commitments and the served habit must resolve within the
declared worktree's repository. The launcher has no separate native-record root;
a parent checkout cannot claim a nested repository's habit by copying its declaration.

Household and CI commands receive `SHIFT_CONTRACT_SHA256`, `SHIFT_OPERATION`,
`SHIFT_ATTEMPT`, `SHIFT_PREPARED_AT`, `SHIFT_REVISION`, and `SHIFT_PROOF_PATH`.
Write the declared proof as JSON with matching `contract_sha256`, `operation`,
integer `attempt`, `revision`, `success: true`, current numeric UTC `observed_at`,
nonempty `observations`, and `evidence: [{path, sha256}]` pointing to retained raw
artifacts inside the worktree. The launcher snapshots the proof immutably and
checks those raw artifacts again at closure.

A household proof also names the exact declared `oracle` and
`scenarios: {passed: N, failed: 0, skipped: 0}`, where N is positive. Its `binary`
declaration names `build_operation` and the absolute `pid_file` written by the
mesh (`<host-pid> <start-ticks>`). The guardian checks the running executable
against the build receipt before and after the oracle. A CI proof has `builds`
with exactly one selected build per required pipeline: `pipeline`, `number`,
HTTPS `url`, `revision`, `building: false`, actual `result`, and an `evidence`
reference also present in the proof's retained raw evidence list. The frozen
`ci_policy` defaults to `success`, requiring every build to succeed. Explicit
`inspect` accepts terminal build records with their actual outcome. Every build
also declares `execution_state`: `completed` for `SUCCESS`, `FAILURE`, or `UNSTABLE`;
`interrupted` for `ABORTED`; `not_executed` for `NOT_BUILT`. Each non-success build
must include a nonempty `diagnosis`, `remaining_obligations` list, and
`diagnosis_evidence` references to retained raw artifacts. Missing build records
or running builds do not establish completed inspection. The proof repeats `ci_policy` and reports
`all_succeeded` from the actual outcomes. Its `success` means the frozen policy
was satisfied; inspection does not turn a failed pipeline green. Required local
gates, native acceptance, household proof and exact revision checks still apply.
Conflicting builds, stale proof, skipped scenarios and a command that merely
exits zero do not establish delivery.

The guardian runs outside contained PID namespaces and owns the execution flock,
original deadline and operation children. Ark restarts the contained controller
under its bounded policy. Heartbeats are 15 seconds; a controller confirmed
stopped for 60 seconds is recovered. Output silence is not a stall. A controller
can disappear while a host-owned measurement finishes and persists its receipt.
Loss of the guardian kills contained execution, including detached descendants.
This containment does not change conductor supervision defaults.

`resume` uses the exact saved same-runtime session. A runtime switch creates a new
conversation over the same durable evidence. `stop` writes a persistent marker;
automatic recovery never clears it. `recover` scans Git's registered worktrees,
so there is no second registry. Legacy journals remain readable but cannot launch.
The devfile startup action runs this command. Existing Che workspaces must adopt
the updated configuration normally; command testing is not a verified host reboot.

Before retrying an interrupted operation, inspect existing task, build, commit,
receipt and native flow records. A prepared operation is different from one whose
dispatch was persisted. Arbitrary shell effects may remain unresolved; the
launcher does not promise exactly-once execution. A failed operation retains its
evidence and an explicit frontier. Never delete state to make an uncertain act
look undispatched.

The launcher can reconcile an exact commit trailer, observed landing/push, or
native fulfillment whose original report, actor, commitment and commit were pinned
before dispatch. It records a new witness without replaying the act. Known failed
agent/gate operations and measures explicitly declaring `readonly: true` can retry
within the original objective's iteration ceiling per operation. Gates and such
measures refresh after a revision change. Each attempt keeps its own log and
receipt; a later uncertain dispatch cannot hide behind an older successful receipt.
Objective stability reads every attempt in completion order. A failed or invalid
sample resets the consecutive-success count; an explicitly read-only objective
can be measured again within its original attempt budget to establish stability.

An optional frozen `repair: {agent, commit, prompt}` names an existing writable
agent and later host commit. An executed gate failure or read-only objective
failure then returns to that agent with the failed receipt's exact operation,
attempt, revision and hash. Same-runtime repair resumes its saved session;
switching runtimes starts fresh from that evidence. Successful repair must change
scoped source. If a commit already preceded the failure, a new host commit must
finish before verification retries; otherwise normal operation order reaches the
first commit. Every stale gate and read-only measurement refreshes at the new
revision. Agent, commit and verification attempts consume the original iteration
budget; a no-change repair leaves an explicit unfinished frontier. Commit trailers
include the attempt so interruption after a second commit cannot duplicate it.
Failed receipts remain immutable. Repair closes after any household artifact,
lifecycle, household oracle, fulfillment or publication dispatch, including an
uncertain effect, and after current native fulfillment. Authority or acceptance
refusals never become repair instructions. No repair expands scope or deadline.

Each loop records its agedonic signal (pain or relief), response, cost or operator
intervention, and evidence of relief in the existing receipts, journal, or native
flow observations. Distinguish authority and acceptance refusals from mechanical
fixture friction: useful pain exposes an unmet obligation; unnecessary friction
calls for a scoped repair with evidence. Never weaken checks for comfort. Retain
baseline CI fault diagnoses and remaining obligations when inspection completes.

The actor-binding lesson is exercised through the real claim CLI followed by
independent appointment: `--as` plus `--session` exposes the missing pin,
session-only claiming pins it, and an explicit legacy binding permits a fresh
appointment without changing the original promise. Keep this integration proof
in `elohim/eprfs/epr-cli/tests/flow_attribution.rs`
(`named_session_claim_needs_explicit_binding_before_independent_appointment`);
a hand-built pinned commitment misses the instruction defect. The proposed
four delivery loops to one learning loop
remains operating guidance, not a quota or another register. Use existing
receipts and observations to retain the measured pain, repair, and successor
safeguard within the original scope and deadline.

Closure follows claim → immutable implementation report/fulfillment → technical
review → appointed independent acceptance → native reconciliation. The acceptor
runs or inspects the declared oracle at the exact revision. Later verification
creates new evidence and acceptance reports, with explicit supersession when
needed; it never rewrites original fulfillment. Current native acceptance is
rechecked even when the checkpoint says complete. Both delivery modes require
stable objective measurements and all declared gates at the clean delivered
revision. `delivery` additionally requires household proof, authorized publication
and downstream CI; `local-delivery` closes at independent local acceptance.
A cross-runtime mutation rehearsal is a separate verification run;
it cannot fulfill, publish, or manage the shared household.

Run `just gate agentic-shift` for the launcher regression suite. It requires real
ark and namespace support and fails explicitly if either is unavailable. Process
tests use deterministic adapter executables; readiness canaries exercise the
authenticated real CLIs. Keep both forms of evidence distinct in sprint reports.

## Local planning pilots

Use one contract per capability. Set `mode` to `local-delivery`, `habit` to
`planning-converges` and `baseline_revision` to the full starting commit.
Add a `planning` object with the following fields.

| Field | Value |
| --- | --- |
| `plan` | Repository-relative pilot plan path |
| `sourceRevision` | Full commit ID of the original plan before repair. Required for every new shift. Previously frozen contracts default to their starting revision. |
| `station` | `planning-converges/Resiliency` or `planning-converges/Lenses` |
| `methodCid`, `authorityCid` | Pins from the authorized focus read |
| `coordinator` | Registered actor claim CID of the delegated appointing seat |
| `reader`, `replay` | IDs of two separate read-only agent operations |

Copy `planning`, `commitment`, `scope_cid`, `baseline_revision` and `deadline` into
the original authorization. Omit landing and household grants. Inspect
`epr flow planning --on <plan> --perspective focus --dependencies --station <station> --convergence --json`.
The launcher checks the newest commitment and the evidence required by that
station at selection and again before commitment, fulfillment, replay and closure.
If evidence regresses, preserve the receipts and inspect the failed dependency.
Other product stations can remain open.

Start from a clean retained checkout. A changed baseline needs a new
declaration under current authority. Preserve the earlier initialization.
Use the runtime that owns the registered implementer session. Each writing
step, including repairs and reporting, resumes that session. A clean
unchanged baseline gets a no-change receipt and no empty commit. Run all
verification steps even when the author found no changes.

The host gives the isolated Claude reader the plan text and a fixed question
without author tools or shift history. The writer stays on its own runtime.
Inspect the answer and ensure the reader registers its own distinct native
session before acceptance. A lost or unverifiable identity leaves review open.
Only the reader and replay can be read-only agents in a planning contract.

Fulfill with a single native step using `--session` of the bound implementer,
without `--as`, and set `commit_revision: true`. The host adds
`--defer-planning-tick` for the two pilot stations so the native record
preserves the reviewed revision. After recording the exact dispatch, the
host pauses. The registered writer runs `just dev shift fulfill <id>`
from the retained checkout in its own live session. This checks ownership,
the report, the revision, dependencies, gates and measurements again.
Read fulfillment from the ledger. If the writer lost its session or the
result is uncertain, inspect the pending operation and the ledger before
recovery. Never repeat a dispatched write on the strength of a missing receipt.
Use `just dev shift resume <id>` after the independent decision to run replay.
The reviewer starts the technical
verdict reason with `revision=<full SHA> fulfillment=<event CID>` followed by
the findings. The coordinator appoints an independent acceptor on that commitment.

The acceptor checks the original concern, both directions of the comparison,
the exact revision, the technical verdict, the gates and current dependencies.
Keep the acceptance report inside the shift directory. Run appointment and
acceptance against the main checkout. Use paths relative to that checkout,
including the retained worktree prefix. In addition to the fulfillment, pin
the latest reader, gate and objective receipt files in the report's `evidence`.
Add `planning` to the native acceptance report. Carry forward `sourceRevision`
when declared. Include the original `plan`,
`station`, `methodCid`, `authorityCid`, `commitment` and `baseline_revision`.
Record the source-to-result and result-to-source comparisons in nonempty
`forward` and `reverse` arrays of strings. Record `fitness` as `retain`, `revise`,
`suspend` or `retire`. In `sessions`, give the native session IDs for
`coordinator`, `implementer`, `reviewer`, `acceptor` and `reader`. The launcher
checks five distinct identities against their native claims and the reader's
operation receipt. A missing seat leaves acceptance outstanding.

End with a fresh read-only replay of the first authoring prompt. The host
compares the original and delivered plans with the current projection.
The answer must account for every station by address before ending with
`UNCHANGED`. When the plan has a meaning comparison, check both dated definitions. Include
`MEANING <proposalCid> <left.sourceCid> <right.sourceCid>` on its own line.
Start a separate line with each unmatched, excluded or conflicting predicate
CID and describe its disposition. Missing pages or changed sources hold replay.
The host rechecks the approval CID, scope, prerequisite seals,
validator evidence and clean revision. A superseding approval, changed
evidence or request for another edit prevents closure. On interruption, inspect
`just dev shift status <id>` and resume the original shift. Keep the original
deadline. A local planning decision grants no product or wider method approval.

### Optional planning comparison for a shared review

Keep the original report private. The existing prose arrays remain valid. When sharing is authorized, publish just the reviewed planning fields as a JSON report under `genesis/docs/superpowers/sprints/`. Link its repository path from `planningReview` in plan frontmatter before measuring. Read `epr flow planning --on <path> --convergence --explain --json`. This gives the current scope and method even while the expected report is missing.

The report's `planning` object carries `plan`, the full original `sourceRevision`, distinct `sessions.implementer` and `sessions.reader` references approved for disclosure, and a `comparison` object. Keep the private report's focus method separate. Copy `convergence.method.cid` into `comparison.methodCid` and `convergence.scopeCid` into `comparison.scopeCid`.

- `sources` maps one to 64 governed Markdown paths to raw file CIDs. Include the plan itself at `sourceRevision` and trace at least one original assertion to it. For other sources, pin durable passages in docs, timeline records or habit atoms. Keep each source and the report within 2 MiB. Exclude private logs, symlinks and personal memory.
- `forward` lists the reader's original assertions. Each has a unique `id`, `source` path, verbatim `passage`, `disposition`, `home` and `reason`. For an original checklist item, quote the complete line or its full task wording. Use `lines` for the current nonstation candidate line numbers reported by the explanation. Keep a task under its governing station. The surviving home is a station address or verified backlog address. Give unscheduled backlog work a concrete `next` action or an owner and reason to revisit.
- Use `mapped`, `subsumed`, `duplicate` with a `survivor` assertion ID, `partial` with a `residual` assertion ID mapped, subsumed or deferred at a different home, or `deferred` with a backlog address. For `reference`, `retired` and `superseded`, cite the exact `decision` passage in a pinned source and the surviving home or source path. A steward verifies authority. Keep `contested` and `abandoned` open for a ruling.
- `reverse` maps each home back to the array of original IDs. List `counterexamples`, `missingDependencies` and `decisions` as arrays of outstanding questions. If a meaning comparison applies, include its `meaningCid` and list the relevant predicate CIDs in each assertion's `predicates`. Check both definitions and preserve every extra condition.
- Reopen the feature after publishing. Match the source passages, evidence heads and review findings. Never use a favorable reading as an appointment, an acceptance receipt or permission to disclose more material.

## Notes from a sandboxed step

An agent step's sandbox admits its worktree and not the device's flow store, which
sits in the main checkout's `.eprfs/status/`. The sandbox is never widened to that
store. Contract `flow-note-relay@1` carries one verb across instead:

1. Before every `agent` step the launcher makes a directory,
   `operations/<step>/note-relay-<attempt>`, inside the worktree and exports its path
   as `EPR_FLOW_NOTE_RELAY`. Every runtime gets it. A new attempt's directory is
   empty. When the same attempt is dispatched again, its directory is reused, not
   emptied: requests already drained keep their outcomes and are not run again.
2. In the step, `epr flow note` asks first whether the device store is writable.
   When it is not, the verb runs every check it can without writing: arguments,
   target, attribution and the record's address. A bad note is refused there, where
   its author can fix it. A good one is written as one request file in the relay
   directory. The file carries the contract id, the verb's arguments as given, the
   resolved session, the worktree and the time. The verb exits 0 and prints a
   `DEFERRED:` line; no CID exists yet. These checks serve an honest step and
   protect nothing: the step can write a request file without `epr`, so the
   launcher is the boundary.
3. A request may ask for one thing: a finding or a correction on a target, with a
   reason. That is `--on <target>`, `--kind observation|correction` and
   `--reason <text>`, each exactly once, its value in the next argument. Every other
   record refuses: any other kind (a ruling, a verdict, an acceptance), any other
   flag (`--closes`, `--session`, `--as`, `--root`, `--json`, `--report`,
   `--bind-actor`, a measurement, a mapping), the `--flag=value` form, a
   positional, and a value that reads as a flag. A step never closes a note from
   the sandbox: it names its dispositions of open findings in its report, and they
   are recorded from outside the sandbox. So do `epr flow claim`, `epr flow fulfill` and
   `epr actor claim`: in a shift those are `native` steps the launcher runs itself.
4. After the step, whatever its exit, the launcher drains the relay. The relay must
   be a real directory, reached without following a link, directly inside the
   step's operation directory; otherwise the operation refuses with nothing run
   and nothing written through it. Each request must be a regular file, never a
   link, FIFO or directory. A request file name may be at most 128 bytes
   (`NOTE_RELAY_MAX_NAME_BYTES`); a longer one is refused by name, left unrun and
   given no outcome. At most 32 requests are drained per relay, the rest are
   refused by name and left unrun. A request file may be at most 64 KiB and its
   reason at most 16 KiB. The launcher checks the contract id and that the
   request's worktree is this contract's. It parses the arguments against the
   list above and builds the command itself:
   `epr flow note --on … --kind … --reason … --session <s> --json`,
   in the worktree, outside the sandbox, with `EPR_FLOW_NOTE_RELAY` removed.
   Nothing but `epr flow note` is ever run from a request. Before it runs, the
   launcher looks at the `--on` value inside the worktree only. An absolute value
   strictly under the worktree (compared lexically, after normalising, with no
   lookup) is made worktree-relative, then checked and passed to epr in that form.
   Any other absolute value (the worktree itself included), or one that leaves the
   worktree (`../…`), is refused without any lookup. A relative one is reached one
   component at a time below the worktree without following a link; a link on the
   way is refused. When it names an existing path, that path must be a regular file (never a FIFO, device or directory) of at most
   16 MiB (`NOTE_RELAY_MAX_TARGET_BYTES`), because the verb reads it whole outside
   the sandbox. Otherwise the request gets a refusal outcome and epr is not run. A
   value that names no path (a station, a CID) is left to epr. One drain takes at
   most 600 s in all (`NOTE_RELAY_DRAIN_BUDGET`): a request is given no more than
   what is left of it, within its own 300 s, and requests not reached when it is
   spent get a refusal outcome saying so.
5. The session a relayed note carries is always the launcher's, never the step's
   word. A Claude step's note carries the session the launcher gave it
   (`--session-id`, or the one it resumes); the request must name exactly that one.
   A Codex step's note carries the thread id the launcher observed in that
   attempt's transcript. The request's own session is only checked for form: it
   must be that thread, or epr's fallback `codex-<pid>-<start>` when the runtime
   exported no thread id to it, and it is never passed to epr. When no thread was
   observed for the attempt, the request is refused. Other runtimes do not relay.
6. Only an attempt's own drain runs its requests: the drain after its step, or the
   recovery of that attempt when it has no finished receipt. A drain of an earlier
   attempt's relay runs nothing. A request it finds there without an outcome
   (written later by another step, or one whose outcome could not be written) gets a
   refusal outcome saying it has none and is not run by this drain, and is named
   against the attempt now running, which makes that attempt a refusal.
7. The outcome (exit, output cut to 16 KiB a stream, the note's CID) is created
   beside each request, whole and once, never through a link, at most 256 KiB
   (`NOTE_RELAY_MAX_OUTCOME_BYTES`). A request up to its 64 KiB bound and its
   outcome join the receipt's evidence; one swapped later for anything but a
   regular file within that bound reads as changed evidence. Nothing that goes
   wrong while one request is handled stops the drain: a request that cannot be
   read or parsed for any reason gets a refusal outcome like any other refused
   request, and an error the launcher meets on it (the outcome write failing for
   a full disk, say) makes that request a named refusal, and the drain goes on.
   A request whose outcome could not be written has none for the next drain: if
   that drain is its attempt's own recovery it runs the request again, so its note
   may be recorded twice; any later attempt's drain refuses it as late.

   A request that fails a check, or whose verb fails, makes its own attempt a
   refusal (exit 125) that names it. That refusal counts once, against that attempt
   only: the next attempt runs as any retry does, its drain carries the earlier
   requests and outcomes as evidence and does not name them again. A request with an outcome is never run again, a failed
   one included; the retried step may ask again in its own relay.

When the launcher dies before it drains, recovery drains what waits as it
reconciles the interrupted attempt, before it checks the retry budget, so the last
attempt in the budget still has its requests recorded. That is the attempt's own
drain; it also refuses, unrun, any late request its step left in an earlier relay.
If a request beside that attempt was refused or failed, or a late one was found,
recovery writes the attempt's own failed receipt and refuses once, naming it; the
next recovery retries. Otherwise the requests and outcomes are carried into the
next attempt's receipt. A request with an outcome is never run again, so a drain
repeated after a crash runs only what has none; a crash between a request's run
and its outcome, like a failed outcome write, can record its note twice. A request
still waiting when its worktree is removed is lost: it was never a note.

The request is transient. The only durable record is the ordinary flow note the
launcher writes, read from the main checkout like any other. The note is dated by
the worktree's HEAD when the launcher runs it, so a step that commits after its
note is dated by its last commit.

## Ubuntu hosts with restricted user namespaces

If the containment probe reports a refusal writing `/proc/self/uid_map`, check
the kernel audit log for AppArmor denials. On Ubuntu hosts with the enforcing
`unprivileged_userns` profile and both namespace and unconfined transition
restrictions enabled, run these commands as the Shift operator from the
checkout root. Installation requires local administrator authentication.
The check needs a static C toolchain and the AppArmor utilities. Installation
also uses the ACL tools and the system Python 3 interpreter.

```sh
genesis/agentic/shift-apparmor/provision check
genesis/agentic/shift-apparmor/provision install
genesis/agentic/shift-apparmor/provision verify
just gate agentic-shift
```

The installer places a root-owned static entry point in
`/usr/local/lib/elohim-shift` and grants the invoking account execute access.
The entry point accepts one form, fixes the namespace flags and starts the
installed Shift PID 1. A local AppArmor child profile grants namespace setup
to that invocation of `/usr/bin/unshare`. The mandatory transition to Ubuntu's
capability-denying profile precedes Python and workload execution.
The account can submit arbitrary workloads inside this restricted environment.
The launcher grants no authority to claim a lease or publish a change.

Ordinary `unshare` must still fail the user mapping probe. The verifier also
checks the namespace parent, UID and GID mapping, child profile and refusal
of a nested user mapping. The full Shift gate exercises guardian death and
lease delegation. Keep existing hosts on the original launch path when the
helper is absent. A failed launch never retries with weaker isolation.

AppArmor can clear a parent-death signal across an executable transition.
The v2 launcher passes two Linux process descriptors to PID 1 so it can
observe guardian and wrapper exit independently. A missing owner prevents
dispatch. If either exits during work, PID 1 exits and the kernel reaps
the namespace, including detached descendants.

To update the launcher and PID 1 under an unchanged profile, stop active
shifts and run `genesis/agentic/shift-apparmor/provision refresh` as the
original operator. Then rerun the Shift gate. Older launchers reject
the v2 invocation. Use a matching checkout and installed launcher.

After active shifts have stopped, run
`genesis/agentic/shift-apparmor/provision remove` from the installing revision
to remove the helper and unload its policy. The installer refuses to overwrite
an existing installation. No sysctl change or reboot is required.
