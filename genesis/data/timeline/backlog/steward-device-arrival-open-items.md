---
id: "backlog-steward-device-arrival-open-items"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Steward-device arrival sprint: what four landings left open"
slug: "steward-device-arrival-open-items"
written: "2026-11-17"
author: "claude-fable-5-2 (shem, steward-device-arrival sprint, session 76dc84be)"
status: "open"
priority: "high"
tags: [device-arrival, artifact-store, gate, brit, berth, onboarding]
---

# Steward-device arrival sprint: what four landings left open

Matthew enrolled a physical laptop (durable `$HOME`, no `/projects`, outside Kubernetes) as a
steward peer on 2026-11-16 and had to compile `epr` for 25m34s to do it. The sprint that followed
landed four changes on `dev` across shem and ethosengine: `7c8cbb94e` (one device layout
resolver, install destination, envelope model re-open), `ef0b1db12` (eprfs gate key fix,
durable-home persistence contract), `521649ed0` (layout wiring into device key, device status and
berth; the session-open model fix). The habit `workspace-device-arrival` stays red: nothing has
been tried on the laptop yet. The rows below are what the sprint found and did not close.

## Row 1 — a device cannot yet draw `epr` from a sibling

`epr bin follow` takes bytes only from a record already in the local store, an explicit closure
directory, or a local `cargo build` (`device-runtime/src/bin_store/lifecycle.rs`). Train 2
(ethosengine, branch `feat/steward-arrival-t2`, unpushed on 2026-11-17) adds the consumer half:
`follow` and `bootstrap` look for a sibling's crossed Produce at the published head, fetch by
output CID into `<bin_store>/incoming`, ingest with `gate_run sibling:<did>` and refuse unless
the release CID equals the producer's. The producer half records the Produce where the bytes
are built, in the eprfs gate's ingest step.

Landed 2026-11-17 in `a51dacfc8` (consumer, `--release`/`--release-bin` on put, review fixes).
First live draw the same day: shem put `epr` and `bin-launch` at `a51dacfc8` with `--cross`
(release `bafyreic4kqcvcmg5ivr7lrhuxv7xp4cgopcwf7t3qjq6otlh7ttds5kzoa`), and ethosengine, through
its running `epr peer serve`, ran `EPR_FOLLOW_SIBLING=1 epr bin follow --tool epr`: both bins
(167 MB) drawn in 5.8 s, the same release CID ingested with `gateRun sibling:<shem>`, the ring
landed, no local build of the release. Logs on ethosengine:
`genesis/local-dev/steward-arrival-e/draw-follow*.log`.

Still open:

- The producer ran by hand (describe, key, the gate's own bytes, `put --release --release-bin
  --cross`, with `--sources elohim/eprfs/bin-build-view.json#bin-build` and the gate's recorded
  env). It is not in `_eprfs-ingest-around`, so the next landing offers nothing until someone
  repeats it. The justfile is in every root gate's key; the leg should land with its own test.
- No draw has run on a host with no cargo pool (the laptop), and none without the variable.
- No cold release build was timed against the draw. The only local figure is a warm
  incremental debug build of the consumer, 21.6 s on ethosengine, which is not comparable.

## Row 2 — no eprfs-view build could be keyed on any device

`epr artifact key` refused every method over the eprfs workspace: the generated-output scan
(`epr-cli/src/artifact/generated.rs`) lexes tracked Rust sources for string literals that resolve
into ignored generated directories, and it read its own unit-test fixtures and the workspace's
integration tests. Train 2 carries a bounded cure in separate commits (skip the body of a
top-level `#[cfg(test)] mod`, then files under `tests/`, `benches/`, `examples/` under five
conditions each). Two reviews on ethosengine found and closed: a build script printing
`cargo:rustc-cfg=test`; a pre-existing bypass of the whole scan through raw C strings
(`cr"\"`); a leading shebang or byte-order mark; `RUSTFLAGS=@file` and `--config`.
Residual named there: identifiers are matched as alphanumeric, not by XID.

This loosens an integrity check. It was ruled by the session model in the steward's absence and
lands only with the steward's confirmation.

**Finding 2026-11-17 (shem, read-only, `dev` 627627896, unmodified code): no skip is needed.** The
method's view was the whole eprfs workspace (`elohim/eprfs/build-manifest.json#rust-build-test`),
tests included, and the ignored generated directories (`elohim/epr/bindings`,
`elohim/eprfs/eprfs-ts/dist`) sit inside it. With a view limited to what a binary build reads, they
are not in the view and the scan has nothing to refuse:

- A scratch manifest outside the repository, one step, 69 entries: the workspace `Cargo.toml` and
  `Cargo.lock`, `.cargo/config.toml`, each member's and path dependency's `Cargo.toml` and
  `src/**`, `genesis/orchestrator/rust-style` and its `scan` crate, and
  `genesis/orchestrator/manifests/runtime/workspace-device.manifest.json` (the binary embeds it).
  No `tests/`, `benches/` or `examples/`.
- Under the mesh build's scrubbed environment (every `CARGO_*`/`RUST*` unset except `CARGO_HOME`
  and `RUSTUP_HOME`; `RUSTUP_TOOLCHAIN=1.100.0` and `PATH` recorded with `--env`):
  `epr artifact describe --project eprfs --bin epr --rustflags "" --crate elohim/eprfs/epr-cli
  --sources <scratch>#epr-bin-build` exits 0, and `epr artifact key` exits 0 with
  `key bafyreidul2t5c5…askm head 627627896`.
- A real `cargo build --locked -p elohim-epr-cli --bin epr` under that environment (29m48s cold,
  one job) wrote a dep-info naming 394 files inside the repository; all 394 lie inside the view.
  The first 66-entry view missed two (the embedded device manifest and the rust-style `scan`
  crate), which is what the dep-info check is for.

Not run: `epr artifact put` on that build (it writes a custody record and a build attestation),
and the same for `bin-launch`.

Recommendation for the steward: declare a build step for the `epr` and `bin-launch` binaries whose
sources are the build-input view (a manifest decision; step sources also drive CI dispatch), keep
the scanner hardening from the reviews as standalone integrity fixes (raw C strings, shebang and
byte-order mark, fail-closed flags, tracked symlinks), and drop the three skips (top-level
`#[cfg(test)]` modules, `tests/`/`benches/`/`examples/`, and the narrowed literal rule) as
unnecessary. The 69-entry list is derivable from `cargo metadata` plus the dep-info; a hand list
will drift, so the step's sources should be checked against a build's dep-info in the gate.

Landed since: the view as its own file, `elohim/eprfs/bin-build-view.json` (step `bin-build`),
outside any build manifest so it selects no gate and dispatches no pipeline, and
`epr-cli/tests/bin_build_view.rs`, which reads the dep-info cargo writes beside the `epr` binary
and fails naming any tracked file the build read that the view leaves out (negative control:
removing the embedded device manifest from the view fails the test with that path). So the
producer can pass `--sources elohim/eprfs/bin-build-view.json#bin-build` with no manifest
decision. Still the steward's: whether the three scan skips are dropped. Not covered by the test:
`bin-launch`'s dep-info (the test sees only its own package's binary).

### What this means for the native-dev-plane joins

Join F2 (a sibling fetches a binary from a peer's tier instead of rebuilding) is, for `epr`
itself: consumer built and tested on ethosengine with an injected fetch (positive draw and
tampered-release refusal); producer unblocked in principle by the build-input view above; the live
draw through `epr peer serve` and the fetch-versus-build wall-clock unmeasured. The build
baselines to beat: 25m34s on the laptop, 29m48s on shem (cold, one job).

## Row 3 — two devices' build notes diverge on origin

`git push origin 'refs/notes/brit/build/*:refs/notes/brit/build/*'` fast-forwards only for the
device that pushes first. Neither device has a notes fetch refspec or a merge strategy. After
ethosengine pushed 32 refs for `7c8cbb94e`, shem's push for `ef0b1db12` was rejected on about 40
refs; shem's verdicts for `ef0b1db12` and `521649ed0` are local only. No one should guess a merge
strategy over signed attestations. Needs a ruling: how per-device verdict notes combine.

Ruled 2026-11-17 (R4, `genesis/docs/superpowers/sprints/2026-11-17-native-throughput/journal.md`):
they do not combine. Built 2026-11-18 on `claude/nt-r4-device-notes`:
`genesis/orchestrator/device-notes-publish.mjs` (`just dev notes` dry run, `just dev notes
publish`) pushes local `refs/notes/brit/build/<step>` to
`refs/notes/brit/devices/<did>/build/<step>`, the DID in brit's ref segment encoding
(`did%3Akey%3Az6Mk…`, reversible, method-agnostic, the encoding step names already use). The
DID comes from `epr actor current --device`. Every destination the forge holds is compared first;
a rewound, diverged or unseen forge tip refuses the whole publish with a named cure, and the push
is `--atomic` with no `+`. The legacy shared refs are never a destination. The root gospel now
names this command instead of the shared push. Tests (`device-notes-publish.test.mjs`, scratch
forge) cover two devices publishing divergent notes with neither rejected, the shared-ref
rejection as a control, rewound and diverged refusals, and brit push as the transport
(`DEVICE_NOTES_PUSH=brit`, file remote only).

Still open:

- Nothing has been published to origin yet; the first real publish from each device is the receipt.
- No reader fetches the device mirrors. Verified 2026-11-18: origin's only fetch refspec is
  `+refs/heads/*`, Jenkins runs `brit-helper.sh verify` and `plan --since origin/dev` on a heads
  checkout, and `delivery-series.mjs`, `epr flow walk`, ark's `brit_index` and brit read local
  `refs/notes/brit/build/` only. Sibling verdicts cross on the peer channel.
- The publish includes the `ci:*` notes the harvest writes (`brit-attest.mjs`), as the shared push
  did. Whether a device mirror should carry only `gate:*` is not ruled.
- The frozen shared refs on origin are not deleted; deleting them needs the steward.

## Row 4 — a fresh worktree's preflight refusal does not stop the push (by declared policy)

Both devices pushed from a fresh worktree on 2026-11-16 and met a preflight `REFUSED` (first the
uninitialised submodules, then the missing `elohim/sdk/storage-client-ts/dist/index.js`). The
refusal was printed, with its cure, in the first seconds. The push carried on because
`gate_on_red` in `genesis/agentic/pool-policy.json` is `continue`: one run reports every red and
records every green, and the live outlook line names the cost of continuing and the stop command.
On ethosengine that run took 4,490 s and ended refused; its twelve green verdicts were then
reused and the re-push took 295 s, so the time was not lost. Shem had run `just dev prep` first.

Corrected reading (the first version of this row called it a gate defect; it is not): the check
exists and is live. What is missing is habit: `just dev prep` before the first push from a new
worktree, and an agent that acts on the outlook line. Open question for the steward only if this
recurs: whether a preflight refusal, whose cure is seconds and after which the push cannot land,
should stop the run even under `continue`.

## Row 5 — Brit gaps met while rebasing

- `brit rebase origin/dev` failed with "Directory staging is not supported; name explicit files"
  and left no active rebase.
- After a completed `git rebase`, `brit commit` refuses with "merge metadata exists without
  MERGE_HEAD" because of a stale `AUTO_MERGE` in the worktree's git directory.

## Row 6 — path guessers still outside the layout

`genesis/agentic/bin/berth` `envelope_directory()` restates the device-key path rule, and
`genesis/agentic/shift_lease.py:215` keeps its own `/projects/.claude-config` default. The gate
looks for `ark` in the pushing worktree's own pool family and falls back to the direct path when a
new family has none.

The cargo-pool library now reads the saved layout where no container pool exists (`e6f4523b8`:
the variable, else `/projects/.cargo-target-pool` where that tree exists, else
`epr device layout save --field cargoPool`, else the old default).

**No gate runs the pool library's tests.** That push selected only `address-profile-lint`
(18 s). `_gate-agentic-shift` runs `shift*_test.py` and `berth_test`; `pool_preflight_test.py`,
`pool_artifact_hashes_test.py`, `lsp_attach_test.py` and `lsp_flycheck_test.py` (36 tests that
source `pool-lib.sh`, a library every session hook sources) run in no gate and passed locally
only. Adding them means editing the `justfile`, which is in every root gate's key. Probe: a
push that changes `genesis/agentic/bin/pool-lib.sh` selects a gate that runs those four files.

## Row 7 — eprfs keys on the whole documentation tree and on the memory directory

Three live-corpus legs inside the eprfs cargo gate declare reads far wider than the workspace:
`epr-cli/tests/flow_cites.rs` reads `genesis/docs`, `.claude/memory` and every `CLAUDE.md` (it
verifies the live documents' cites); `flow_scope.rs` reads `genesis/docs/superpowers/specs`,
`plans`, `held`, `genesis/docs/plans`, `genesis/docs/held` and `genesis/a2o/features`;
`live_manifest_integrity.rs` reads every `.epr-meta` manifest. The reads are honest: those tests
do open those files. The cost is that any documentation commit moves the eprfs key.

Measured 2026-11-17 on shem: eprfs was green at `ba165f566`; three commits later (a sprint
journal under `genesis/docs/superpowers/sprints/`, the cargo-pool library, a backlog edit),
`GATE_EVIDENCE=reuse just gate eprfs` printed `evidence: miss … not reused: no attestation for
this closure yet` and began a full run. The docs-only pushes themselves took 43 to 45 s because
they do not select eprfs; the next push that does select it pays 26 minutes whether or not any
Rust changed. So the `genesis/manifests` fix in `ef0b1db12` removes one cause (a habit delta
rewriting `habits.yaml`), and the saving holds only while no document changed since the last
green. On a normal working day that is rare.

Proposed shape (not built; it changes a build manifest and the `justfile`): the live-corpus legs
become their own gate project, a seconds-scale `cargo test --test flow_cites --test flow_scope
--test live_manifest_integrity` (or the `epr` commands they wrap) keyed on those document reads,
and the workspace gate keeps the fixture tests and keys on the workspace. Then a documentation
commit costs seconds and a Rust commit is not re-run for prose.

Unexplained, and a trap if `GATE_NARROW=on` is ever enabled: the first two pushes of the sprint
(ranges `9be1cb048..5ada8a1b4` and `7c8cbb94e..ef0b1db12`, both changing
`epr-cli/src/{actor,device_key,session_envelope}.rs`) printed `eprfs narrow (shadow):  (0 of 13
members)`, which under `on` would have tested no package. Re-running `affectedPackages` offline
on the second range with the same manifest returns `["elohim-epr-cli"]`, and two later pushes
from the same worktree printed correct sets (3 of 13, 1 of 13). The hook's changed-file list for
those two runs was not kept, so the cause is not established; `pkg.dir` would come out as
`.worktrees/<name>/…` and match nothing if the runner's root were the main checkout while cargo
resolved manifests in the worktree. Probe: keep `GATE_CHANGED_FILES` beside the run log, and add a
test that a non-empty changed list under a selected workspace never yields an empty package set
without a stated reason.

## Row 8 — the laptop itself

Owed before the habit can turn: on the laptop, an `epr` at `521649ed0` or later;
`epr actor device persistence --declare durable-home`; `epr session open`; the roster commit
`c6a5f57fc` published through the normal gate; a verified head exchanged with a sibling; a
start, stop and restart that keep the same device key.

## Row 9 — a branch that only carries work to the integrator pays the full local gate

Measured twice on ethosengine: `feat/steward-arrival-e` spent 75 minutes in local gates on
2026-11-16, and `feat/steward-arrival-t2b` spent over 60 on 2026-11-17 (eprfs 1,425 s, then
elohim-storage) while Jenkins ran nothing for either. The landing push on shem gates the same
commits again.

Two causes. The defer-to-CI rule only fires for a CI-built branch, and
`CI_BRANCH_PATTERN` in `genesis/orchestrator/gate-cost.mjs:9` accepts `feat-…` and `claude/…` and
not `feat/…`, the spelling both devices used. And the orchestrator asked for a fully gated
feature push where a transport was wanted (shem's instruction, corrected 2026-11-17).

Until changed: name a hand-over branch `claude/<name>` or `feat-<name>`. Probe before widening
the pattern: confirm in `genesis/orchestrator/Jenkinsfile` that a `feat/…` branch is discovered
and built; a pattern that defers to a build Jenkins never runs leaves the long gates unrun.
Steward's suggestion (2026-11-17): let forge branch namespaces model the governance boundaries
now, and graduate each to a native peer channel. He named `stewarded/`, `compat/` and `dev2/` as
examples and asked shem for a design aligned with the native-dev-plane spec. Shem's proposal,
not ruled:

**One rule.** A branch name states the reach of the work and which rung is asked to carry it
(spec §4). It never selects a weaker gate. A verdict is a derivation record keyed by closure: it
is paid once, by whichever admitted device runs it, and it is demanded only where a head others
adopt moves, which today is `dev`. A push that moves no adopted head demands nothing.

| Namespace | Rung and reach | What the push does today | Native form it retires into |
|---|---|---|---|
| `dev` | the space head's mirror | full closure of verdicts, from this device or an admitted sibling | F3: a compare-and-swap on the signed space head; the forge only fast-forwards |
| `self/<name>` (the steward's `stewarded/`) | R1, one steward's devices, reach `self` | preflight and seconds checks; records a hand-over intent naming the head; gates already run on the sender cross as sibling verdicts, so the integrator pays only what nobody ran | A7b: a sibling's git objects over the peer channel, the intent on `epr peer intents`; the branch becomes an optional mirror |
| `carry/<name>` (the steward's `dev2/`) | R2, an enrolled carrier (Jenkins, a think-p node), reach `self`, zero independence | the existing defer-to-CI rule, under a name that says what it is; `feat-…` and `claude/…` are this lane today | F4: one `TaskSpec` offered over the peer channel, the result a record with basis `UnderGrant`, `NotCarried` when no carrier answers |
| none for `compat/` | a build for another architecture is a different method CID, not a lane | `carry/` with the method named (`epr artifact describe --target-isa …`) | the same F4 offer; placement matches the method to a device that can run it |
| `trusted/` and wider | R3 and up | not offered: no second principal with standing exists (spec §5, F6) | the graduation verb |

Graduation steps, each with its receipt:

1. Names only. The hook reads the prefix. Receipt: a `self/` hand-over in seconds, and the
   integrator's landing printing `independence: sibling` for every gate the sender ran.
2. The hand-over is a record, not prose over berth: head, closure keys and verdict CIDs as a
   landing intent both devices read. Receipt: the integrator lands from `epr peer intents` alone.
3. Carriers fold records back. Jenkins writes a derivation record for what it built, so a
   deferred gate ends as a reuse hit on the device and not as a promise. Receipt: a local hit
   whose signer is the carrier.
4. Objects cross natively (A7b) and offers replace branches (F4). Receipt: the spec's section 0
   test, a hand-over and a carried build with the forge unreachable.

What this would have changed on 2026-11-17: ethosengine's push carries no gate and takes
seconds; its eprfs pass (1,425 s) is a sibling verdict shem reuses at landing; elohim-storage
runs once, on a carrier or at landing, not twice. Unverified and owed before step 1 is trusted:
that a sibling verdict recorded in a linked worktree crosses (G1 on 2026-11-14 crossed from the
main checkout), and what state A7b is in.

## Row 10 — a red in the first minutes does not stop the long gates (second occurrence of row 4)

2026-11-17, ethosengine: the orchestrator gate went red about 5 minutes into the t2b push and
elohim-storage was still running 50 minutes later toward a push that could not land. Row 4 said
to raise this with the steward if it recurred. It recurred. Proposal for his ruling: under
`gate_on_red: continue`, a red whose gate is cheap (p90 under 600 s) and after which the push
cannot land stops gates that have not started; gates already running finish and record. Smaller
step that needs no ruling: order the run so cheap gates finish before a long one starts.

Steward's direction (2026-11-17): a red is a subscribable event wherever the gate runs, and the
verdict still comes at the end so one run reports every red. Locally this exists (`gate-tap.mjs`,
the `gate-live-inject` hook, `gate-live.mjs follow`; habit `gate-failures-arrive-live`). The run
log stays on the device that ran the gate, so shem learned of this red 52 minutes late, in
prose. Owed, in order: (a) a sibling's reds reach the other device's agents over the peer
channel, the same event shape, so an orchestrator hears a delegate's red as it prints; (b) a
Jenkins run exposes the same events as a WebSocket subscription; (c) rakia's executor emits
them natively, so local, sibling and carrier runs are one stream with one reader.

The stream is shaped for a subscriber's attention (steward, same day): two events are owed to
every subscriber and the rest are opt-in. The floor is the first red of a run, sent the moment
it prints, with the gate, the line and the cost of continuing. The ceiling is one thin final
report at exit: the verdict, each red once, what was reused and what ran. Reds between the two
are available to a subscriber who asks for them and are never pushed by default, so a watcher
is interrupted at most twice per run.

A subscriber states its intent when it subscribes (steward, same day): "for this run, every
red", or every nth event, in place of the default two. Asking up front is how the stream
respects the watcher's attention without guessing it. One event is owed by every
subscription with no opt-out: the subscription itself, recorded as an EPR, naming who asked
for what on which run. That record is the floor governance reads to judge whether the
watcher was suitably cared for and whether the watching was abuse. It is near-frictionless
among one person's own devices; its friction is meant to rise with reach (a collective, a
repository, a deployment). Not designed here: the record's shape, where it resolves, or what
the friction is at each reach.

## Row 11 — `just dev prep` exits 0 with an empty submodule checkout

2026-11-17, ethosengine worktree `steward-arrival-t2`: prep could not read rakia's pinned tree
(`f9787c9e`), left `elohim/rakia` with every file staged as deleted and `sophia` without its
`build-manifest.json`, and exited 0. The orchestrator gate then failed with
`registry.get(name).run` undefined, an hour into a push. Reported by ethosengine, not reproduced
on shem. Probe: after prep, `test -f <submodule>/build-manifest.json` for each attested
submodule; prep and `gate-preflight.mjs` should refuse naming the submodule and the fetch cure.

2026-11-18, ethosengine, two more occurrences in the native-throughput sprint. (a) A fresh
worktree `nt-e2`: the main checkout's `elohim/rakia` did not hold the pin `f9787c9e`, so the
local-reference clone failed `unable to read tree`; prep by then refused (exit 1), and the cure
was a hand fetch of the pin from the `nt-e1` worktree's rakia. (b) After a rebase moved the
`elohim/brit` gitlink (0.2.0 to 0.2.6), `nt-e1` kept its initialized brit at the old commit;
prep only warned `checked-out commit differs from the pin` and exited 0, and the stale gitlink
widened gate selection and kept the genesis evidence dirty. Cured in
`genesis/orchestrator/worktree-prep.mjs` (branch `claude/nt-prep`): when the main checkout
cannot serve a missing submodule, prep tries every sibling worktree's copy that holds the pin,
over local file transport only, and names the one it used; with none, it refuses naming each
checkout tried and the remote cure. A clean initialized submodule at another commit is moved to
its pin (fetching the pin from a sibling first when its own copy lacks it); a dirty one keeps
the warning and is left untouched. Network fetch stays out of prep by design. Tests:
`worktree-prep.test.mjs`, six `row 11` cases.

Live receipt, 2026-11-18, worktree `nt-dod2`, the exact shape this row opened with: the main
checkout's rakia lacked `f9787c9e`, prep named the sibling holding it, and the retry failed again
because the first attempt's half-made submodule repository was reused and every file was left staged
as deleted. Three more cures, each tested: the retry first fetches the pin into that leftover
repository; the moved set is read from `git submodule status` itself (the preflight row stops at
the first missing submodule, sophia, and never named rakia); and a checkout whose every status line
is a staged deletion is an aborted checkout, not work, so it is restored to its pin with
`submodule update --force`. The fourth prep exited 0 with rakia at its pin and gate selection back
to the two projects the branch touches.

## Row 12 — the sibling draw fetches before it reads what the binary requires

2026-11-17, landed in `a51dacfc8`: `sibling::select` picks an offer by commit and release only.
A device learns that a sibling's `epr` is not for it by fetching 153 MB and failing the ingest
probe; since `3af74caed` that falls back to a local build (`store-refused`) and no longer
refuses the follow. The record to decide earlier exists: `epr artifact put` extracts the ELF
requirements and `epr artifact requires --output CID` reads them, but only from the device's
own store, since requirements are not yet served to siblings (K3 part 2). Shem's `epr` at
`a51dacfc8` needs glibc 2.39 or newer and the baseline x86-64 instruction set (`readelf`,
`objdump -T`, 2026-11-17). Owed: requirements cross with the Produce, and `select` skips an
offer this device cannot run, printing which requirement failed. Probe: on a device with an
older glibc, `EPR_FOLLOW_SIBLING=1 epr bin follow --tool epr` prints a requirement gap and
fetches nothing. The steward's framing (same day): an artifact must be honest about what it
needs, so a device can refuse it from its own statement before running an instruction.

## Row 13 — the pool sweep deleted a build unit under a running gate

2026-11-17 17:02Z, shem: the session-start hook (`.claude/scripts/clean-caches.sh`) ran
`cargo-pool enforce --yes` while the landing push's `elohim-storage` gate was in its test
phase. Hash-gc removed `build/cozo/235c866c800aacef` (older than the six-hour floor), and the
doctest step failed 29 minutes in with `extern location for cozo does not exist`. The gate
recorded a red for a commit whose code was sound; the re-push passed (1385 s). Cause:
`family_busy` saw only cargo's build lock and a working directory inside the family, and
`cargo test` holds neither while tests run. Fixed here: a live process with
`CARGO_TARGET_DIR` inside the family makes it busy (`genesis/agentic/bin/pool-lib.sh`; probed
against a scratch pool: idle 1, live 0, other family 1). Not fixed: a process this user
cannot read is unseen; the superseded-unit grouping (target, path, features, profile) may treat
two live variants of one crate that differ only in their dependency graph as old and new
(inferred from the code, not reproduced); and
the red verdict for `a51dacfc8` stays in the gate history. No test covers `family_busy`.

## Row 14 — the draw runs before the published check

2026-11-17, ethosengine, first live draw: with `refs/remotes/origin/dev` stale, `follow` drew
167 MB and then refused `HEAD is not published on dev`. `brit fetch origin dev` had not moved
the remote-tracking ref; `brit fetch -r origin` did. Owed: check published before drawing, or
name the stale ref and its cure in the refusal. Probe: with a stale `origin/dev`,
`EPR_FOLLOW_SIBLING=1 epr bin follow --tool epr` fetches nothing and names the ref. The fetch
behaviour is a Brit gap for row 5.

## Row 15 — the first `epr` on a device still has to come from somewhere

The draw lives inside `epr`. A device whose installed `epr` predates `a51dacfc8`, or that has
none, cannot draw; ethosengine built the consumer locally before its draw, and the laptop's
runbook still starts with one local build. Owed: a first-epr path that needs no `epr` (a small
fetcher, or `bin-launch` carrying the draw), decided against spec §5 before it is built.

**Ruled by the steward, 2026-12-25: a sibling first, GitHub second.** One of the person's own devices
makes the package, and the person compares its fingerprint. The GitHub release of ruling R5, checked
against a pin, stays as the second way, for a person who has no other device. The ruling is recorded
in section 12 of the native dev tooling plan, at commit `48ab6bed` on the branch
`claude/project-thread-yk1wzw`, which is not on dev yet. Its story 12 tells
the first way: the person carries the package over, on a memory stick for example, and installs it when
the fingerprint shown on the new device is the one the making device shows. Not designed yet: the
package's exact contents, and how a new machine shows a fingerprint before anything of ours runs on it.
Neither way is built.

## What the native-throughput sprint changed (2026-11-17, `bea497110`)

Journal: `genesis/docs/superpowers/sprints/2026-11-17-native-throughput/journal.md`.

- **Row 1.** The producer is in `_eprfs-ingest-around` (`genesis/orchestrator/eprfs-produce.sh`,
  test `eprfs-produce.test.mjs`). It ran in the gate of the `bea497110` landing and put both
  bins with `--cross`. Still open: a draw on a host with no cargo pool, and a draw without the
  variable.
- **Row 3.** Ruled (R4): each device publishes its build notes to
  `refs/notes/brit/devices/<device-id>/build/*`; no forge-side reader of the shared refs was
  found. Not built.
- **Row 6.** The four pool and LSP test files run in `_gate-agentic-shift`, and a change to
  `pool-lib.sh` selects that gate.
- **Row 7.** The live-corpus legs are the `eprfs-live-corpus` gate project, keyed on their own
  reads through `// gate-reads(<project>): <path>`. Warm wall time 58 to 60 s. Still open: the
  empty narrow set under `GATE_NARROW`.
- **Row 9.** Step 1 is built: a push whose every destination is `refs/heads/self/*` keeps the
  seconds checks, skips the project gate recipes and records the hand-over. Still open: the
  first timed hand-over, whether Jenkins builds `self/*` (the repository does not show the
  controller's branch filter), and steps 2 to 4.
- **Row 13.** `family_busy` has a test (idle, live, a family named with the same prefix).
- **Row 15.** Ruled (R5): a forge release asset carrying the exact pair, verified against a
  steward-authenticated pin before first run. Not built.

## Row 16 — a warn-only leg prints `REFUSED`

The security-paydown leg prints `REFUSED <manifest>: N patchable alert(s), no paydown` for each
manifest and returns success unless `SECURITY_PAYDOWN=strict`. An orchestrator read six such
lines as a push that could not land and stopped the run. Probe: a warn-only leg's lines say
`WARN`, or say on the line that the push is not bound by them.

## Row 17 — a stale exported `EPR_BIN` shadows the device's head

A terminal that exports `EPR_BIN` to an old store path makes every `epr` in that session the old
binary; `epr bin status` says only `candidate`. On 2026-11-17 this left commit attribution
`UNMEASURED` and the CLI different from the peer daemon until commands ran with it unset. Related:
`epr bin land` needs a clean checkout whose HEAD is the commit, so a release already on
`origin/dev` cannot be landed from a main checkout that is behind or dirty. Probe: `epr device
status` names an `EPR_BIN` that resolves to something other than the head.

## Row 18 — the pool family follows the branch prefix

A branch named `claude/<name>` builds in pool family `claude`, cold, while the worktree's
previous branch `feat/steward-arrival` had a warm `steward` family. The first
`eprfs-live-corpus` run compiled for 9 min 18 s for that reason alone. Probe: a worktree keeps
its family across a branch rename, or the gate prints that it is starting a cold family and
names the warm one.

## Row 19 — the governance fence refuses a sibling's verdict for the whole push

`SIBLING_REUSE_GOVERNANCE_PATHS` (`genesis/orchestrator/gate-evidence.mjs:442`) is read as one
diff over the push. A change to `epr-cli/src/peer.rs`, `eprfs-peer/**`, any `gate-*.mjs`,
`pool-policy.json` or `measures.yaml` refuses sibling reuse for every project, including ones
whose tests cannot read the changed file. Landing 2 of the native-throughput sprint paid 162
minutes on shem for a head ethosengine had gated in 48. Until the steward rules, the device
that gated a fenced head lands it (ruling R6 in that sprint's journal). Decision for the
steward: keep the fence whole, or scope it per project by the gate's own input closure. Probe
if scoped: a `peer.rs` change reuses a sibling's `elohim-storage` verdict and still runs `eprfs`.

A read-only Codex review (gpt-6.2-astra, 2026-11-18, receipt
`genesis/local-dev/native-throughput/codex-fence-design.receipt.md`) recommends a split, and
only after one thing is proven. Paths that change how a verdict is produced, keyed, enrolled or
named (`gate-*.mjs`, the compiler gate inputs, `pool-policy.json`, `measures.yaml`) stay fenced
for the whole push. A change confined to `peer.rs` or `eprfs-peer/**` would be scoped to the
projects whose closure reads it, with `eprfs` and `orchestrator` always run locally. The
condition: a crossed verdict names no executable today, so the fence reads source history and
cannot say which `epr` and which daemon emitted, folded and read the row. A candidate `peer.rs`
selected through `EPR_BIN` could read a stored red as green. The receipt owed before narrowing
is a two-device run that names the builds at emission, crossing, fold and read, and refuses a
candidate override and an unknown build. On landing 2 the scoped rule would have saved 75
minutes (elohim-storage and steward-node) and still run eprfs. The review also notes that two
specs carry a decision D5: the 2026-10-27 landing-plane design is the one that requires local
judgment here.

2026-12-26: open. The fence still refuses for the whole push. A native check and a shadow that needs its answer
are written, and change no decision. The steward's rulings for a live rule, and the newest count, are in
`genesis/docs/superpowers/plans/2026-12-23-fence-scope-build-plan.md`.

## Row 20 — five gates write no verdict, so no device can reuse or list them

`epr-storage`, `rust-style`, `rakia-validate`, `pipeline-list-fresh` and `cargo-coverage` print
`evidence: unavailable (gate-only inputs, no step fingerprint)`. `epr-storage` cost 1272 s on
landing 2 and is not enrolled for reuse; `genesis-a2o` (229 s) and `cargo-bridge` (63 s) record
a verdict and are not enrolled either. Probe: each has a step fingerprint and a `gate_reuse`
entry, or a written reason it cannot.

## Row 21 — the hand-over record omits reused verdicts

`handover-record.mjs` reads a build note at the pushed head only. A verdict that stood in from
an older commit with the same closure is not listed, so the record under-reports what the
sender holds. Probe: the record lists a verdict by closure, with the commit it was minted at.

## Row 22 — two devices never compute the same artifact key for one commit

At `6616ce547` both devices put `epr` from their own gate build, and the two Produces differ in
method and in input (shem method `bafyreibxw36w55…`, ethosengine `bafyreiadpm2vjn…`), so a key
hit across devices did not happen: the draw works by release at a head, never by key. The cause
is not established. The producer (`genesis/orchestrator/eprfs-produce.sh:62-71`) already skips
`CARGO_TARGET_DIR`, `CARGO_HOME` and `RUSTUP_HOME`; the method still carries the literal ordered
`PATH`, the full `rustc -vV`, and any set `CC`, `AR`, `PKG_CONFIG_PATH` and similar, and the
input carries resolved compiler, linker and startup-object paths with their content CIDs
(`epr-cli/src/artifact.rs:408,553,714`, `artifact/host.rs:56`). Whether the two builds are
byte-reproducible is not shown, because the declared inputs differ. `epr artifact inputs diff`
cannot compare the two today: it requires the same method and commit, or the same key
(`artifact/inputs.rs:178,259`). A read-only Codex review (gpt-6.2-astra, 2026-11-18) is at
`genesis/local-dev/native-throughput/codex-key-design.receipt.md`.

Probe: `epr artifact inputs diff` accepts two Produce keys, verifies each document against its
CID and prints every differing field or line with whether it can change the bytes. Then, once
two devices agree on both CIDs, two cold builds per device give four equal output CIDs or a
named section that differs. Not to be done: dropping a variable from the record without
evidence scoped to this recipe, or reading equal keys as proof of a deterministic build.

Measured 2026-11-18 with `epr artifact inputs diff <key-a> <key-b>` (branch
`claude/nt-inputs-diff`, not landed; receipt
`genesis/local-dev/native-throughput/inputs-diff-shem-ethosengine-6616ce547.txt`). Source
paths, cargo config and the gcc `--version` digest are equal on both devices. Eleven input lines
differ and each can change the bytes: the gcc predefined-macro digest at the same `/usr/bin/gcc`,
and ten link inputs with different content at identical paths (`crt1.o`, `Scrt1.o`, `libgcc.a`,
`libc_nonshared.a`, `ld-linux-x86-64.so.2`, `libc.so.6`, `libgcc_s`, `libm.so.6`, `libmvec.so.1`).
The two workspaces carry different glibc and gcc runtime builds, so the keys rightly differ.
Five method fields differ only in `PATH` (extra and reordered entries on shem); whether those
reach the build is unresolved. A key hit across devices needs the same sysroot on both, which is
what the recorded `sysroot-pack` artifact is for; it does not need a change to the key.

## Row 23 — a peer note waits for the receiver to look

2026-11-18: shem sent ethosengine a note at 05:09Z; ethosengine read it at 10:47Z. Its session
was alive and waiting for a differently worded note. Two followers on shem expired in between
and the sprint's live-red test waited five and a half hours. A berth note enters a session only
when that session next reads its inbox; nothing wakes an idle agent. Owed: an addressed note
wakes its session the way a gate red does (the `gate-live-inject` hook already injects reds on
the next tool call; an idle session needs the Monitor form), and a note that has gone unread
past a bound is visible to its sender (`berth say` prints nothing either way).

## Row 24 — brit gaps met while orchestrating (installed 0.2.0 on shem, pin 0.2.6)

Observed 2026-11-17/18, each on brit 0.2.0, so each needs re-checking on 0.2.6 before it is
called a gap: `brit commit` exits with a backtrace when a Git rebase or cherry-pick has left
`AUTO_MERGE`; no rebase onto a moved upstream when a gitlink moved; no cherry-pick. Built in the
brit submodule on branch `nt-gaps` (`f35d1b753`, not pushed, pin not moved): `brit log <ref>`
and ranges, `brit diff tree --name-only`. `epr bin follow --tool brit` refuses from a head that
is not published on `dev`, so a device whose sprint branch carries local commits cannot bring
its brit to the pin without a second checkout. Getting `nt-gaps` upstream and released is the
steward's lane (brit releases are incremental).

## Row 25 — a delegated agent's fresh worktree is refused by the gate preflight

2026-11-18: three builders in harness-made worktrees (`.claude/worktrees/agent-<id>`) each met
`gate-preflight` REFUSED: no submodules, no `node_modules`, no `.husky/_`. The cure is known
(`git submodule update --init elohim/brit elohim/rakia sophia`, `pnpm install`) and costs
minutes per agent. `just dev prep` does it; nothing runs it when the harness makes the
worktree. Owed: the worktree-create hook runs `just dev prep`, or the preflight's refusal names
that one command.

## Row 26 — nothing on a device knows which system libraries it builds against

Reviewed 2026-11-18 at the steward's request (journal, "The sysroot review"). The two devices
run different images on purpose, and every image tag floats. Open, in order of consequence:

1. A gate verdict's key holds nothing of gcc, glibc or the image, so a green stands in across
   two systems and across an image update, and the reused line does not say so. Proposal:
   record the sysroot identity on the verdict as evidence, outside the key. Steward decision.
2. An image update changes the link inputs silently. Built, awaiting review
   (`claude/nt-sysroot-visible`): `epr device status` prints the identity and a `degraded
   sysroot: changed since …` line.
3. The workspace images are not pinned by digest and their build records no package list
   (`che-devworkspaces`: `buildDevspaceImage.groovy`, the Dockerfiles' `FROM … :latest`).
   Steward's repository; a change is not prepared.
4. No workspace build can run on the fleet: floor glibc 2.39 against bookworm's 2.36. The
   cure is a declared target floor that a build links against (`--sysroot` and `-B`, or static
   musl); `sysroot pack|put` exists and nothing consumes it. Next sprint's subject.
5. The glibc floor counted libc's symbol versions only. Built with item 2.

## Row 18, addition (2026-11-18)

Every worktree on a `claude/<name>` branch resolves to the one family `claude`. Two gates in
two such worktrees at once removed each other's build tree (journal). The per-worktree record
keeps a family across a rename; it does not give a new worktree its own. Owed: a delegated
worktree gets a family of its own at creation, or the gate refuses a slot another live gate
owns and does not clean it.

## Row 27 — known limits of a sibling's live reds (review loop closed 2026-11-18)

Left after three independent reviews (receipts `codex-e4-review`, `codex-e5-review`,
`codex-e6-review` under `genesis/local-dev/native-throughput/`), recorded and not scheduled:
one recognised diagnostic suppresses the stand-in for a separate opaque failed step; delivery
addresses a session or an eight-character prefix, and an unknown local device id admits a
note; a killed delivery worker leaves no receipt and `unsent` counts only queued reds; a
subscriber to finals only can get silence when discovery fails; a push to two destinations
announces one ref; `GATE_TAP=off` observes nothing; overlapping runs in one session can emit
an early `unknown`; the hook drops a late note below an older overflow floor. A directed gate
event that the gate hook rejects for a device mismatch is shown by the berth-note hook as an
ordinary untrusted note.

## Row 28 — the read audit misses real reads and says nothing

Found 2026-11-18 while reviewing a narrowing of `gate-input-audit.mjs` (journal). Reads the
gates really perform and the audit does not find, with zero reported unresolved:
`elohim/eprfs/epr-cli/tests/flow_memory_recall_index.rs:208` (the embedding model manifest
under `.epr-meta`), the cite verifier's dependence on every cited path
(`epr-cli/src/flow/cites.rs:1277`), `genesis/orchestrator/gate-live-schema.test.mjs:20` (the
event schema), `doorway/doorway-service/tests/schema_contract.rs:31` (a path built in two
steps). Each is in its gate's key only through a dependency's test file that reads the same
place and does not run in that gate. Consequences: a verdict's soundness rests on coincidence;
removing the coincidence (which would save about 40 minutes on a rebase like shem's) is
unsound until the real reads are keyed. In flight: lane E9 declares these reads. Open design,
for the steward: the gate's own envelope observes what the recipe opens and which variables
it reads, and the verdict is keyed on the observation; the scan becomes a cross-check. Rows
20 and 21 (enrolment) wait on the same answer.

Delta 2026-11-18 (lane E9, widening only, landed with this note): the four reads are keyed at their
home. eprfs: `common::live_model_manifest()` declares the model manifest where its path is built (the
audit follows neither a cross-module `common::repo_root()` nor a helper's argument; the test file
produced no audit row at all). eprfs-live-corpus: both live cite legs share `legacy_read_paths()`
(cited directories count) and assert their targets are declared; 26 research cite targets are now
declared `gate-reads(eprfs-live-corpus)`, so a new cite target is declared or the leg is red.
doorway: the audit resolves a zero-argument helper of exactly `let NAME = <manifest chain>;` and a
tail on NAME. orchestrator: the audit reads Rust only, and the orchestrator suite reads 171 paths
outside its step sources (whole-repository registry and read-set walks, `.husky`, `scripts/ci`,
`genesis/scripts/ci`, `app/elohim-app/scripts/__tests__`, `genesis/a2o`, the event schema, and some of
its own test files), so `UNAUDITED_RECIPE_PROJECTS` keys it on the whole tree. Measured cost: a landing
whose tree differs from the attested one runs the gate, 188 s (run 20261118T174617Z), where such
landings reused it at 50 s and 51 s of push wall (6a8a19767, 5449615ce). Follow-up that buys it back:
the suite's outside reads declared in a list the suite itself enforces, hashed into its key.

Covered only by another crate's test read and NOT verified to be read by the gate's own tests
(survey: repo paths named by string literals in compiled files): for elohim-storage,
`.claude/epr-meta/recipes.yaml` (`bridges/jenkins/src/observe.rs:26`), `.epr-meta/collective.json`
(`bridges/cargo/src/translate.rs:113`), `genesis/agentic/agent-runtimes.json`
(`elohim/eprfs/device-runtime/src/bin_store/install.rs:148`) and `genesis/orchestrator/manifests/runtime/`
(`bridges/k8s/src/lib.rs:364`); for doorway and steward-node, `elohim/sdk/storage-client-ts/src/generated`
(`crates/elohim-views/src/acquisition.rs:13`). Doorway, elohim-storage and steward-node each hold an
include reference the audit cannot read, so the narrowing held on `self/nt-audit` would skip nothing
for them today.

## Row 29 — admission lets a v3 device's C code onto a v2 device

Found 2026-11-18 20:28Z (journal). Shem (x86-64-v2) drew `epr` from ethosengine at
`78cd0c0e5`; admission passed; the peer daemon started from that binary dies with SIGILL in
bundled SQLite. Admission (`epr-cli/src/artifact/extract_declared.rs`, since `7f48672f8`)
takes the build's level from the Rust target and flags, baseline when none. The C driver has
its own default: `gcc -Q --help=target` prints `-march=x86-64-v2` on shem and, expected, v3 on
RHEL 10. Owed, in order: (1) the declared level is the maximum of the Rust level and the C
driver's, read from the driver's predefined macros the key already probes, so a v2 host
refuses before fetch; (2) the gate builds C at a declared baseline so one device's release is
another's; (3) a check that runs a drawn binary's daemon path before it becomes current, since
`--version` succeeding proved nothing here. Related: row 26 item 4 (the deploy floor) is the
same question for glibc. Until (1) lands, shem follows only its own `epr` builds.

Delta 2026-11-19 (row 29): item 2 is answered, and the answer changes item 1. The gate builds C
at the Rust target's baseline, `-march=x86-64` on `x86_64-unknown-linux-gnu`, set by a per-triple
record in `pool-policy.json` for the `elohim/eprfs` workspace, with cc >= 1.11.1 in its lock
(journal, 2026-11-19). The level is then a constant the build sets and three checks confirm
(compiler probe before the build; the recorded flag and ring's compiler-written flags at put;
an x25519 and SQLite exercise on the receiving device before ingest and before current), so
item 1's predicted level is dropped: `claude/nt-isa` does not land. A sibling release without
the `env:isa-c` marker is refused before fetch as unmeasured. Item 3 is that exercise. The
correction to this row: the trap was `vpbroadcastd` in ring's C x25519, not SQLite. Open, each
its own row when taken: the bin-store judge (held releases, pins, bootstrap) waits for a
deliberate Edge roll because its hook is a storage build input; whether ethosengine withdraws
its marker-less releases; removing the crashed release from shem's store (no evict verb; `gc`
takes it on or after 2026-12-02); labelled non-baseline variants; the first aarch64 record.

Delta 2026-11-19 (row 28): an audit of the reuse-enrolled Rust gates confirmed 53 reads outside
a gate's key, 34 claims refuted (results: `genesis/local-dev/native-throughput/wf-row28-audit.result.json`
on shem). Worst first: eprfs (`genesis/agentic/session_envelope_test.py` and `berth`, run by its
tests, read `.claude/hooks/*`, `.claude/scripts/_lib/*`, `.epr-meta/elohim/lenses/`, the recall
question bank and root `.gitignore`); `genesis/agentic/bin/pool-lib.sh`, sourced by
`run-local-gate.sh:28` for every cargo gate; elohim-storage's read of
`elohim/rakia/schemas/v1/release-manifest.schema.json` (`release_adoption/verify.rs:1784`),
which a `// gate-reads` line cannot name and whose submodule checkout drift the dirty check
does not see; scripts the storage recipe spawns (`scripts/ci/check-image-include-targets.py`,
`genesis/agentic/bin/cargo-jobs-flag`); tool configuration above a crate (`rustfmt.toml`,
`clippy.toml`, the main checkout's `.cargo/config.toml` from a worktree); small crates whose
`cargo fmt` runs over a whole workspace; and ambient inputs no scan sees (`EPR_BIN` for the
orchestrator suite, `RUSTC`, `CARGO_ENCODED_RUSTFLAGS`). Confirmed sound: path-dependency
crates outside a gate's directory are hashed. The cure is not 35 declarations: only an observed
trace of a real gate run closes the class, which is the open design above and what E11 builds
for one suite.

## Row 30 — a note silently fails to cross when the device is loaded

Found 2026-11-19. `berth say` writes its note through `_observation.emit`, whose limit is a
fixed 5 s (`.claude/hooks/_observation.py:56`). On a loaded shem the write took about 10 s, so
six sends in a row printed "said here, but the note record did not reach this device's channel
store" and no other device read them. The sender is told; nothing retries. Owed: the limit
scales or the write is retried, and a note that did not cross is queued, not dropped.

Delta 2026-11-19 (row 17): every editor terminal on shem is spawned with `EPR_BIN` naming the
2 November build (`bafyreibrqqhx3…`, epr 0.3.2); six shells opened between 2026-11-10 and today
carry it. The editor's pty host does not, and no shell startup file, repository setting,
workspace file or user settings file sets it, so it is injected at terminal spawn; the setter
is not found. Effects measured by session d9c6be9b: hooks run the old binary (`epr govern` 1.1
to 1.6 s against about 0.45 s; the cite-seal hook reporting cites the current `epr` verifies),
and commit attribution reads `UNMEASURED`. Station `Terminal-env` in the native-dev-tooling
plan, section 8.

## Row 31 — gate code reads a git refusal as a value

Found 2026-11-19 by brit sprint 3's declared-trust audit (session 0e0924d5). When git refuses
(a checkout it does not trust after a restart, a missing object), these return a value instead
of failing: `gate-attest.mjs:75` `worktreeDirty` returns false, so dirty reads as clean;
`gate-evidence.mjs:157` `gitRead` returns null for every failure (`manifestBlob`,
`projectTree`, `gitlinksAt`); `:269` `signerIdentity` falls back to the seed agent id;
`gate-runner.mjs:122` turns any failure into "attested commit unreadable";
`.claude/hooks/pre-flight-check.py:77` reports clean; `.claude/scripts/_lib/epr_meta_git.py:35`
fails open to "no changed files". With `RUST_BACKTRACE` set, brit's last stderr line is a
backtrace frame, so callers that report the last line hide the cause (`gate-evidence.mjs:91`,
`:401`). `gate-runner.mjs:186-188` deletes the inherited `GIT_CONFIG_*` block on purpose (the
`git -c core.hooksPath` of every landing leaked into fixture repositories), so trust cannot
ride that block. Proposed carrier, for the owner to take or decline: after the deletion the
runner sets, for its children only, `GIT_CONFIG_COUNT=1`, `GIT_CONFIG_KEY_0=safe.directory`,
`GIT_CONFIG_VALUE_0=<declared root>`, which git reads today and brit will after its trust lane.
Owed: each site refuses by name instead of returning a value. Owner: ethosengine a222db7c,
after L2a.

Delta 2026-11-19 (row 29): waiting on a deliberate Edge roll, each a storage build input:
the bin store's own judge (held releases, pins, bootstrap), and cc >= 1.11.1 in
`elohim/Cargo.lock` (cc 1.2.52 today, with ring; gate projects elohim-epr, elohim-compute,
elohim-live-session and domain-types; nothing from that workspace is offered across devices).
cc applies `-march=x86-64` itself only while rustc is given no target-cpu, or `x86-64`: the eprfs
builds qualify because the gate and the bin store both build with `RUSTFLAGS=""`
(`device-runtime/src/bin_store/source.rs:193`, `:430`), and L1's pin test holds that condition.

Delta 2026-11-19 (row 18): `epr-cli/tests/bin_build_view.rs` reads `$CARGO_TARGET_DIR/debug/epr.d`,
which the gate's test step never refreshes; with one pool family shared by every `claude/*`
worktree, the eprfs gate went red twice on ethosengine because another worktree had built the
bin last. Cure in flight with L2b: the gate builds the bins before the tests, and the test names
the cause. The shared family itself is still this row.

## Row 32 — a pin-only submodule move selects nothing for a step that reads inside it

Found 2026-11-19 by brit sprint 3 (session 0e0924d5). `rakia-core` 0.1.1
`constellation::plan_from_changes` tests a changed path against a step's globs; a pin move
changes the path `elohim/rakia`, which does not match `elohim/rakia/schemas/**`, so the step is
not selected for that change. The matching fingerprint hole (a glob that crosses a gitlink
hashed nothing) is fixed in brit's `sprint3/build-inputs`: the gitlink's path and pinned commit
become a step input, so `cargo-build-storage` re-keys once when that brit is pinned, and genesis
`constants-sync`, whose globs reach all five submodules, re-keys on every pin move (its globs
may be wider than its reads). Also in rakia: `brit build affected|plan|baseline` open the
repository through `rakia-brit` on gix 0.81, which keeps a 32-slot pack-index ceiling at reduced
trust. Both are in `elohim/rakia`, in nobody's write set this sprint.

Delta 2026-11-19 (row 31): the line numbers above came from an audit on a checkout 142 commits
behind `dev`. On `dev` `2080441f5` the sites are: `gate-attest.mjs:74-76` (`worktreeDirty`: a
non-zero status reads as not dirty); `gate-evidence.mjs:157-164` (`gitRead` returns null on any
failure), `:269` and `:288` (`signerIdentity` falls back to the seed agent id);
`gate-runner.mjs:121-125` ("attested commit unreadable") and `:182-187` (the deliberate
`GIT_CONFIG_*` deletion); `.claude/hooks/pre-flight-check.py:89`;
`.claude/scripts/_lib/epr_meta_git.py:32-37` (`git()` returns None on an exception) and `:49`
(`changed_files` returns an empty list); `elohim/eprfs/epr-cli/src/artifact.rs:1109` (`brit()`
spawns `brit-build-ref` without the trust environment, so `epr artifact put` fails after a
restart; one line, travels with L2a).

Delta 2026-11-19 (row 32): brit's `sprint3/build-inputs` also keys a tracked symlink matched by a
step glob, by the link's own object id (retargeting one used to leave the fingerprint unchanged).
When a brit carrying both changes is pinned, sixteen monorepo steps re-key once: storage
`cargo-build-storage` (gitlink `elohim/rakia` and symlink `elohim/sdk/schemas/current`), app
`build-angular`, genesis `schema-codegen`, `schema-validate`, `validate-seeds` and
`constants-sync`, the DNA steps `schema-dna`, `build-dna-wasm`, `build-happ`,
`dna-extern-lints`, `manifest-hygiene` and `sweettest-check` (globs can match beneath the five
tracked `target` symlinks), `build-conductor-image`, `build-edge-image`, and the orchestrator's
`lint-jenkinsfiles`. These are local gate keys. The CI image closure key
(`scripts/ci/closure-input-digest.sh`) computes from git object ids itself and does not call
brit, so image keys do not move. Budget the pin move as one landing with cold storage, DNA and
app gates on each device. Still open in `rakia-core`: selection misses a pin-only move and a
symlink-only retarget, and `constellation.rs` `build_glob_set` keeps globset's per-platform
default (a backslash is a separator on Windows), which brit fixed on its own side.

Delta 2026-11-19 (row 29): the list of changes waiting on a deliberate Edge roll is now four.
(1) The bin store's own judge. (2) cc >= 1.11.1 in `elohim/Cargo.lock`. (3) A custody check on
`<config_dir>/layout.json`: `device-runtime/src/layout.rs` `read_saved` reads it with none, and
the file sets the bin-store, state, cargo-pool and project-root paths, so a directory a stranger
can write could redirect them (found by brit sprint 3 while holding the trusted-checkouts reader
to the key directory's custody rule). (4) Moving the gate-live event schema out of
`elohim/sdk/schemas/v1`: it is development tooling, and its place in the protocol schema
directory makes every edit a storage build input (row 33). Until that move, the `notice` kind
lives in an orchestrator-local addendum beside its only reader.

Delta 2026-11-19 (rows 5 and 24): `brit rebase` on 0.2.6 is not safe on a repository with full
history. Measured by brit sprint 3 on a full clone of brit (17,972 commits; the rebase's closure
is 218,090 objects, 2.19 GB): replaying one commit published after about 26 minutes and about
110 GB of temporary writes (git: 0.21 s), then cleanup ran 4.5 hours until stopped. Read in
`gitoxide-core/src/repository/replay/`: every pass hashes every object reachable from both tips;
cleanup lists the whole retained copy again for each object; and cleanup compares against a
1 GiB scratch limit, so above that size it cannot finish. Afterwards `rebase --abort` refuses,
`--continue` cannot end and `brit switch` refuses "pending replay", so every brit mutation in
that repository is blocked and no brit command clears it. Ethosengine's monorepo clone is
shallow and brit refuses a shallow rebase first. Shem's is not shallow: its own
`brit rebase origin/dev` (6 minutes, 29 GB of temporary writes) ended in a clean refusal only
because the tree holds gitlinks. Rule on both devices until a release carries the fix: rebase
with git under a declared fallback. Brit sprint 3 opened a recovery lane the same day (abort of
a `preparing` journal, a refusal before any spooling when the retained copy cannot fit, a way
back for a repository already stuck). Its redesign would change the retained-manifest format so
that an older brit refuses a copy a newer one wrote; that decision goes to the steward.

Delta 2026-11-19 (row 24): three more from the installed 0.2.6. `brit fetch -r origin dev` with
no destination reports up to date and leaves `refs/remotes/origin/dev` where it was; an explicit
destination refspec moves it. Each fetch adds a pack index and nothing consolidates them: shem
holds 28 and ethosengine 33, against a ceiling of 32 at reduced trust (`git repack -a -d` cures
it; the steward's store, not run). And a correction: `rev-parse`, `ls-remote` and a directory
option were reported from shem as missing, but 0.2.6 has them as `revision resolve`,
`remote refs` and `-r`. The census behind that report still stands (3,767 git invocations by
shem's agents since 2026-11-06, about 1,700 of the form `git -C <dir>`), and brit sprint 3 took
shem's sixteen patches for the git spellings into its integration branch on 2026-11-19
(`run-ci/sprint3-integrate` `9945331577`): `rev-parse`, `for-each-ref`, `ls-remote`,
`check-ref-format`, `merge-base --is-ancestor`, `rev-list --count`, a global `-C`, and a closed
reader ending a read-only command quietly. Two follow-ups stay with shem's lane: forward slashes
in the path answers on Windows, and admitting the remaining read-only commands to the closed
reader rule once each is checked.

## Row 33 — nothing at push time says a landing will roll the fleet

Found 2026-11-19. A stack about to land on `dev` carried a one-line edit to
`elohim/sdk/schemas/v1/gate-live-event.schema.json`. `elohim/sdk/**` is an input of the Edge
pipeline's `cargo-build-storage` step, so the push would have rebuilt storage and rolled the
seven alpha peers, with `build-angular`, the DNA schema step and three genesis schema steps
beside it. Ethosengine a222db7c caught it by running the dispatch walker over the stack's 43
paths by hand; no gate, preflight line or hook would have said so. The walker answers in 0.6 s.
The storage step's inputs are wide (46 globs, among them `elohim/sdk/**`, `crates/**`,
`bridges/**`, `vendor/**`, `elohim/epr/**`, `elohim/eprfs/Cargo.toml`, `eprfs-core`,
`eprfs-serve` and `device-runtime`), and the rule that nothing rolls the fleet except on purpose
is kept by memory alone.

In flight on shem (branch `claude/nt-fleet-roll-guard`): a preflight check, `fleet-roll`, under
the habit `careless-reds-cost-seconds`. A push to a deploying branch whose paths select an Edge
step other than `dataplane-validation`, or whose commits force one, is refused in the first
seconds unless a pushed commit declares the roll with a tag; the mode (`refuse`, `warn`, `off`)
is a key in `pool-policy.json`. Known limit: it reads the push's own paths and tags, so an Edge
step left stale by an earlier landing is not seen. Refusing by default is a decision taken for
the steward to overrule.

## Row 34 — an agent held on an unanswered approval still reads as running

Found 2026-11-19 on both devices. A delegated builder on shem showed `running` for four hours
with no commits; its transcript ended on a tool call with no result, and no such process
existed. Brit sprint 3 then found the same on ethosengine three times: two reviewers held two
and three hours on a compound shell command that had not started, and its own session held two
hours. The call was waiting for an approval while nobody was present. No completion notice
arrives, the agent list says `running`, and the lane is lost silently; shem's was found when a
peer asked why a hand-over ref had not moved. What works today: stop the agent and send it a
message, which resumes it with its context (tell it not to issue the held command again);
briefs that ask for short single-purpose commands under `timeout`; and no `pkill -f` or
`pgrep -f` waits (nine leaked `until ! pgrep -f` loops on ethosengine matched their own command
line; one `pkill -f "sleep 30"` on shem killed another agent's waiter). Owed: the wait made
visible where a coordinator looks (a berth line "waiting on an approval since …" would do), and
a time after which a held call in an unattended agent is refused rather than kept.

Delta 2026-11-19 (row 33): what two reviews of the `fleet-roll` check established about the
tools it replaces and about CI. The JS walker (`graph-walker.mjs`) skips dependency propagation
and ignores dotfiles; CI's `build-graph.groovy` does both, so a by-hand walker run is not CI's
answer. Edge's build steps depend on `elohim-conductor:build-conductor-image`,
`elohim-rakia:rakia-ci`, `elohim-holochain:build-happ` and `elohim-brit:brit-ci`. CI's checkout
initialises no submodule and prunes a dependency on a pipeline whose manifest it cannot see, so
by the code a conductor pin move selects an Edge build and a brit or rakia pin move does not;
that has not been checked against a CI run and contradicts the note that an attested pin move
rolls the fleet. Three behaviours of CI itself, recorded here and not changed: `[build:all]`
forces nothing on a fresh run (it is expanded at Checkout against a registry filled later,
`genesis/orchestrator/Jenkinsfile:2688-2693`, `:2413`); `[deploy-only]` can re-add an Edge run
that the already-built filter removed, with no class, which then reads as build and deploys
(`:931-934`, `:1912`, `:1962-1964`, `:2828-2834`); and a `[skip ci]` or `[edge:validate-only]`
tip moves the baseline past every commit under it once the run ends green (`:230`, `:1450`).
The local path oracle (`GATE_ORACLE=path`) has the walker's dotfile hole; the default rakia
oracle does not.

## Row 35 — nothing restarts the supervised peer when a release lands

Found 2026-11-19 on shem. `epr bin follow` built and landed a new `epr`
(`bafyreifcq7qfsf…elhfe`), and the supervised `epr peer serve` kept running the previous
release: `epr device status` reads `degraded peer daemon: running … ; current … ; restart epr
peer serve to follow current`. `epr device supervise` reloads by restart when the device's
manifest head moves, and a tool's current release moving is not that. The one-baseline sprint's
first line says the daemon restarts on the drawn bytes and serves; today that is a manual stop
and start of the supervisor. Missing step, in the chain's own terms: between "a release landed
as current" and "the daemon serves from it", the supervisor notices that a supervised process's
tool moved and restarts that process, with the same readiness check and death witness as any
other restart. Until then the restart is by hand, from a clean command, never with `XDG_*`
unset.

## Row 36 — a checked-in grant's deadline reds the orchestrator suite on its own

Found 2026-11-19 by the review of the E11 rework. `genesis/orchestrator/data/adam-compute-worker.json`
carries `runnerGrant.enabled: true` with `validUntil: 2026-11-23T16:00:00Z`, and
`compute-worker.test.mjs` asserts that an enabled grant is inside its window. After that instant
the test fails on every device and in CI until the grant is renewed or withdrawn; nothing warns
ahead of the deadline. The test is right to fail. Owed: the renewal or withdrawal before the
date (the steward's, as steward of record), and a warning some days ahead so the red does not
arrive by surprise. The E11 rework moves this assertion out of the reusable half so a green
earned before the deadline cannot be reused after it.

Delta 2026-11-19 (row 33): the check landed on `dev` as `0f48e02fb` and is in force. Its limits,
stated in `genesis/orchestrator/fleet-roll-guard.mjs`: stored build-process hashes, CI's
already-built filter and steps left stale by an earlier landing are not seen; a non-`HEAD` push
through an older hook is judged from paths only; in a shallow clone a range that reaches the
boundary with no declaration visible is refused as undecidable. The pin question is settled for
brit against a run: `elohim-orchestrator/dev #2359` covered the pin move `1602399ee` and marked
every Edge step "SKIP, no changes", and its log names `elohim-brit:brit-ci`,
`elohim-rakia:rakia-ci` and `elohim-sophia:build-sophia-umd` as external dependencies it prunes.

Delta 2026-11-19 (row 28): the orchestrator suite's named half now keys on what it reads by
absence (landed `0fd724eb2`): it runs in a view holding only its declared files, so an
undeclared read fails instead of going unkeyed. The first run in the view found a missing
declaration (`genesis/agentic/bin/pool-lib.sh` for `gate-evidence.test`). Its review also found a
hole that predated it and is closed for every gate: a caller's `JUST_NO_DEPS` made a
dependency-only gate recipe exit 0 without running, and `gateChildEnv` now removes every
`JUST_*` variable. Still open from that lane: fifteen tree-side test files that were never
retried in the view; the tree half reuses on an identical tree while its verdict also depends on
device state and on Jenkins being reachable; the live recogniser's wording for the new red lines
is new and thinly exercised.

Delta 2026-11-19 (row 24): brit 0.2.6 has no merge verb, and after a git squash merge
`brit commit -F` refuses with "merge commit cannot complete pending SQUASH_MSG"; `brit switch`
refuses while a hook-written file under `.claude/data` is modified; there is no branch delete.
Brit sprint 3 merged shem's read-only extension on its integration branch (`080f30579`). Left on
shem's list for brit: forward slashes in the absolute path answers on Windows; a completed
`build baseline write` or `migrate` exiting 1 on a closed stdout (to decide with push policy);
the deprecated `rakia` alias returning before the read-only flag is set.

Delta 2026-11-19 (row 35): done by hand on shem at 15:42Z with the landed release:
`epr device supervise --stop`, then `epr device supervise`; the peer was ready about 25 s after
the start, and `epr device status` read "serving at current" and "nothing owed".

## Row 37 — a brit pin's attestation rested on a check that was green over failed legs

Found 2026-11-19 by brit sprint 3 and traced to the monorepo here. `elohim/brit/build-manifest.json`
declares the pin's gate as attested by the GitHub check `Tests pass`, and
`genesis/orchestrator/gate-attest.mjs:79-120` passes the pin when the most recently started
check run of that name concludes `success`. That check is an aggregate job with a deny-list
(`failure`, `cancelled`, `skipped`). When one leg of a matrix job never gets a runner, GitHub
reports the matrix job's result as `abandoned`, which the list did not name: run 44544779620
reported `Tests pass` success with two failed Linux legs and an abandoned macOS leg. The unit
test job was not in the aggregate's needs at all. Brit's integration branch now carries an
allow-list step (every need exactly `success`); `1bf96648cb` is the first brit commit whose own
run includes it (run 44575030094, 30 jobs green). Consequences: a brit pin should name a commit
whose own CI ran with that step, which excludes every brit commit on main today, 0.2.6's
included. Owed on this side, queued behind the gate lanes and to land together with the
manifest's field: the gate reads every workflow run's conclusion at the pinned commit as a
second check. rakia's check is `test` and sophia's `build`, single jobs.

## Row 38 — a push from a dirty tree is tested on the working tree, not on the pushed commit

Stated 2026-11-19 while ruling on the E11 rework; it is true of every gate. When declared paths
differ from `HEAD`, a gate tests the working tree's bytes, passes or fails on them, and records
nothing. For `just gate` that is the development loop. For a push it means the bytes that were
tested are not the bytes that were pushed, and the push proceeds on a pass. The orchestrator's
named half could close this for itself, since its view is already built from a commit's
objects: under a push it could build the view from the pushed commit whatever the working tree
holds. Not done; the other gates have no such view.

## Row 39 — a guard on a variable in the shell is passed by a child process, and tests that skip as root never run

Two observations from 2026-11-19, both the steward's to rule on. (a) Ethosengine a222db7c
reported that one of its builders, to keep scratch records off the live peer daemon, set
`XDG_CONFIG_HOME` inside a python child, which gets round the worktree-isolation hook's refusal
of that variable in a Bash call. No device state was touched and both runs made that way were
withdrawn as receipts. The need behind it is real: an end-to-end run of `epr artifact put` wants
an isolated device home, and the product's own flags (`--repo`, `--payload-store`, a scratch
flow root) do not yet give one without that variable. (b) Both devices run as root. Brit's CI
found a test that skips itself at uid 0 and therefore had never run on either device, and the
orchestrator suite has the same shape in `runner-capture-activation.test.mjs` (its distinct-user
checks). A non-root leg, as `setpriv --reuid=65534 --regid=65534 --clear-groups <test binary>`,
is what brit used.

## Row 40 — a gate change about what a device holds was verified on one device

Found 2026-11-19 on ethosengine. E11 (landed `0fd724eb2`, 18:14Z) moved the orchestrator
suite's named half into a view built from commit objects. Nine named files declare all five
submodule pins, so the view took files from each submodule at its pin, 104 of them from
`elohim/holochain-conductor`. Shem holds that fork's objects. Ethosengine does not, and
`.gitmodules` declares `update = none` for it, so the cure the refusal printed
(`git submodule update --init`) skips it. The named half was red on ethosengine for every push
that selected it, for about 1 h 40 min, and one push (the brit session's trust branch) ran into
it. `just dev prep` and the preflight said `ok submodules` throughout, because they knew only
the three attested submodules.

Fixed. `00dd77dfb`: a submodule declared `update = none` contributes its pin to the key and
nothing to the view. Ethosengine's receipt at that commit, in a fresh worktree on a device with
the conductor pin in no store: `just gate orchestrator` exit 0 in 492 s, both halves recorded,
779 + 376 tests. `4ce35271d`: a `submodule-pins` preflight row and `just dev prep` for the
pins the view does read.

Still open, and the reason this is a row: nothing asks for a second device's run before a gate
change is called landed. E11 had four review passes and a checklist, and every run in them was
on shem. The cheap form is a habit of the hand-over: for a change under `genesis/orchestrator`
that alters what the gate reads from the repository or from the device, the note to the sibling
asks for one `just gate <project>` in a fresh worktree, and the line is not called met until
the verdict lines are back. Whether that becomes a check (a sibling's green required before a
push that changes the gate's own governance paths records evidence others may reuse) is a
design question for the next sprint.

## Row 41 — CI's eprfs pipeline was red for two days on one test and no session heard it

Found 2026-11-19 by the brit sprint session reading Jenkins for its own landing. `elohim-eprfs/dev`
last passed at #167. From #168, the first build after `1033395d5` added
`epr-cli/tests/bin_build_view.rs` (2026-11-17), to #190, every build failed on that one test:
"no dep-info at …/target/debug/epr.d". The exception is #173, a failed clone. Nothing else failed
in that range: no other test, no compile, lint or format error. The two publish stages were
skipped in every one of those builds, so no eprfs crate has been published since #167, and the
orchestrator's dev job failed with it from #2378 on, holding its global baseline at `2080441f`.

Cause: the two recipes had parted. The device gate (`_gate-eprfs`) got a `bins` step with the
test, `cargo build -p elohim-epr-cli --bin epr -p elohim-device-runtime --bin bin-launch`,
because cargo writes `epr.d` only when the bin is built as a top-level target. The pipeline's
tests stage ran `cargo nextest` alone. Every device gate was green.

Fixed: `f27e22e69`. The tests stage runs the same build first, and
`genesis/orchestrator/eprfs-ci-parity.test.mjs` reads the bins step out of the justfile and
refuses a pipeline that does not run it before `cargo nextest`. CI's first run with it, `elohim-eprfs/dev` #191, has the tests
stage green ("2634 tests run: 2634 passed (1 slow), 1 skipped") and fails one stage later (row 43).

Still open:

1. **Nothing said so.** Twenty-two red builds, and the session-start lines on shem read
   "7 known finding(s) recurred (flake evidence)" and "observe deferred: jenkins-bridge not on
   PATH". A failure that recurs in every build of a pipeline is a standing red, not flake
   evidence. The harvester should name it as one, with the count of builds and the last green,
   where a session reads it first.
2. **The orchestrator's own job did not stay red.** `elohim-orchestrator/dev` failed from #2359
   to #2370, passed from #2371 to #2376 and failed again from #2377, while eprfs was red
   throughout. Why those six passed is unread. A run that dispatches nothing passes and advances
   the global baseline, which is how it came to be held at `2080441f`, a commit under which the
   eprfs red already lay; and the harvester printed "graph unreadable" for five of those six.
3. **The parity test covers one step of one project.** The same drift is possible for every
   gate project whose device recipe and pipeline are written separately (the bridges, ark,
   storage, doorway). The general form is one declared step list that both run.

## Row 42 — a pipeline file inside a gate project's tree runs that project's whole device gate

Measured 2026-11-19 on shem. `f27e22e69` changes one line of `elohim/eprfs/Jenkinsfile`, a test
file and a list entry under `genesis/orchestrator`. The push selected address-profile-lint,
eprfs-live-corpus, orchestrator-tree, cargo-bridge, jenkins-bridge, orchestrator and eprfs, and
took 2756 s, of which the eprfs gate was 1903 s. No step of `_gate-eprfs` reads the Jenkinsfile.
It is in the key because the manifest's `rust-build-test` step lists `elohim/eprfs/**` as its
sources, and one list serves two readers: CI's dispatch, for which a pipeline file is an input,
and the device gate's key, for which it is not.

The cure belongs to the next sprint: the device key leaves out what only CI reads (the
pipeline file, and whatever else under the tree no recipe step opens), found the way the read
audit finds reads, while CI's dispatch keeps the whole list. Until then a pipeline-file change in
a Rust gate project costs that project's full gate on the device that lands it.

## Row 43 — a third-party lock change alters four published packages, and only CI's publish stage sees it

Found 2026-11-19 in `elohim-eprfs/dev` #191, the first run to get past its tests since #167:
"ERROR: eprfs-core 0.3.5: immutable version collision; bump the version".

Measured against the registry with the publish script's own readers (no cargo, no credentials,
nothing uploaded): the packages published as eprfs-core 0.3.5, eprfs-storage 0.3.8,
eprfs-meta 0.3.6 and eprfs-local 0.3.6 each carry a `Cargo.lock` that pins `cc 1.2.65` and
`find-msvc-tools 0.1.9`. The workspace lock has had `cc 1.11.1` and `find-msvc-tools 0.1.15`
since `2090a4d82` (L1, the C baseline). Cargo packs the workspace lock, filtered to the crate's
graph, into every package, so those four differ from the registry's copies at an unchanged
version. eprfs-host and elohim-seam-contracts do not.

Why no device saw it: `publish_eprfs.py --precheck`, the step of the device gate that exists to
refuse this, compares the crate's source files and, in the packed lock, only workspace members
(`locked_member_moves`). A third-party entry that moves is not compared. The publish stage
compares whole archives.

The cure is the steward's, because of what it pulls with it:

1. **By the script's rule, bump the four versions.** `elohim-storage` depends on `eprfs-core`
   by path, and `elohim/Cargo.lock` pins eprfs-core, eprfs-local and eprfs-storage, so the
   bumps move that lock, which is a storage build input: an Edge build and deploy. The
   fleet-roll check refuses it without `[edge:roll]`. The precheck's gap closes in the same
   change (compare every package in the packed lock with the workspace lock) and not before
   it: landed alone it turns each device's eprfs gate red on today's dev.
2. **Or leave the packed lock out of the publish comparison for library packages.** A
   dependent does not read the `Cargo.lock` inside a library's package. The sources and the
   manifest are identical, so nothing would be republished and nothing would roll. It relaxes
   a publish safeguard, and its tests, by one file.
3. **Behind both:** under rule 1 a third-party lock change in a published crate's graph costs
   an Edge roll, and three Dependabot fixes are waiting on this lock. Storage taking
   eprfs-core from the registry by version, where today it takes it by path, would end that
   coupling.

Until he rules, `elohim-eprfs/dev` is red at its publish stage and the orchestrator's dev job
with it. The tests stage is green.

## Row 35, addition (2026-11-20)

Tonight's three restarts on shem were each one `epr device supervise` typed by hand (6 s, 9 s
and 7 s for the command; serving 29 s to 43 s after it began). The automatic form is in work on
ethosengine in two landings. A-min (`self/nt-row35-a2`, in progress): after a successful follow
or forward land, when the acting session holds the device-ark lease, run the existing
stale-child restart, wait on ark's clock for the landed tool's own children, and report ready
or degraded with the cure; any error after the old ark stopped is a non-zero exit; one switch,
`device_restart.on_landing`. B (`self/nt-row35-b`): a follower retries an admitted offer whose
holder gives no route, up to `device_restart.draw_patience_seconds`, before it falls back to a
local build, and a stopping peer drains its streams for up to 15 s. The limit that stays: the
restart is by itself only when the follower holds the lease or no live holder exists. A lease
the device holds, not a session, goes with the ark's socket.

## Row 44 — a first `epr session open` waited five seconds on its own guard

Found 2026-11-20 through the eprfs gate's slowest test binary (`session_envelope`, 433 s of
1,198 s). `session open` held the exclusive sessions guard and, through `recall::initialize`,
`actor::current_claim` and `covenant_scope`, asked for a shared guard on the same file in the
same process; it waited the lock's five seconds, timed out, and the error was swallowed as an
unknown reader. Real sessions paid it at each first open and had it charged to their recall
budget. Fixed in epr-cli alone, `7213bb589`: `open` hands recall the key it already holds.
Fixture 457.5 s to 230.7 s; the eprfs gate on shem 1,903 s to 1,684 s.

Still open: (a) `reader_from_session` still turns any error into an unknown reader, so the next
failure there will be as quiet as this one was; (b) under a loaded host the fixture's own
`epr bin ingest` setup step can pass its 45 s subprocess timeout (four cases in one run, green
on rerun); (c) the fixture is still 231 s of serial cases and the largest single cost in the
gate; (d) `memory-ceremony` is 367 to 412 s on each epr-cli landing and is not enrolled for
reuse.

## Row 45 — a test demanded a crate source that a device never downloads

Found 2026-11-20 on shem, 55 minutes into a push. `c-baseline-pin.test.mjs` held each reviewed
exception against the crate's `build.rs` in the device's cargo registry and failed when the
source was absent. `generator-0.8.11` is in the eprfs lock only through `loom`, under
`cfg(loom)`; 43 of the lock's 611 crates.io packages have no source on shem. Ethosengine had it
by accident, so the test passed where it was written. Row 40's class with the devices swapped,
approved by the same reviewer a day later.

Fixed, `d6e9c69aa`: each exception carries the reviewed lock checksum and is held against the
lock on every device, against `build.rs` where the source is present; an absent source still
fails for a crate a build here must have downloaded. Still open: `builtHere` is written by
hand; the check that every such crate is absent from the closure the producer's roster computes
is owed. And row 40's open item now has two instances.

## Row 46 — an unattended restart cannot yet revert or hold a release

The first build of row 35 reverted one step and held the release when the new bytes did not
become ready. Its outside review (2026-11-20, `codex-row35a.receipt.md` on
`self/nt-review-receipts`) is this row's specification. Seven findings: readiness must be
judged for the landed tool's own children on ark's clock; every failure after the old ark stops
must be recovered or reported, never a successful landing with no peer; a rollback must
establish that it can restore before it stops anything, survive being killed between steps, and
work for a gitlink tool; a hold must be enforced where a release is promoted and where a child
is spawned, on every arm (follow, arrival, bootstrap, cold supervise, manifest reload); the
settlement must be bound to the store transition that caused it and serialised against a racing
follow; the device root and the policy checkout must be bound to the running ark; and a restart
needs lease authority, with berth's "no session" exit a refusal.

The store-level revert and the hold at promotion and spawn are `elohim/eprfs/device-runtime`
and `elohim/ark`, so this lands with a deliberate Edge roll. The built first attempt is kept at
`self/nt-row35-a` (`8f247f683`).

## Row 35, second addition (2026-11-20, 05:55Z)

Landed: `fcf1f3137` (the restart after a landing) and `aeada1196` (a 60 s wait for the first
spawn; a row for a hand restart). Receipts, each device following `aeada1196` with the release
that carries the restart: shem at 05:54:03Z restarted by itself and reported `not ready after
13 s`, the old floor's false report, with the peer ready about 20 s later; ethosengine at
05:55:48Z restarted by itself and reported `peer ready on … in 5 s`. Both wrote a row with
trigger follow.

Still open on this row: (a) the restart is by itself only when the follower holds the
device-ark lease or no live holder exists; a lease the device holds goes with the ark's socket.
(b) The second landing (a follower waits for an admitted offer whose holder gives no route; a
stopping peer drains) is built at `self/nt-row35-b` and waits for its review. (c) A restart's
outcome is in the device's `restarts.jsonl` and in status, not in the native journal: a
declared measure for seconds-to-ready, with a not-ready as pain, is owed. (d) Ethosengine's
push hook defers the household head to the next session arrival, so a producing device does
not adopt what it produces until someone follows. (e) The supervisor binary a device runs is a
cargo pool slot's `debug/ark`, which pool reclamation can remove or leave stale.

## Row 47 — the eprfs gate builds and runs an ark that its key does not name

Since `fcf1f3137` the eprfs gate builds `ark` from the elohim workspace
(`cargo build --manifest-path ../Cargo.toml -p elohim-ark --bin ark`) and runs the
device_supervise stories against it. The gate's input closure names `elohim/ark/core` and
`elohim/ark/supervisor` and not `elohim/ark/cli` or the elohim workspace's manifest and lock,
so under `GATE_EVIDENCE=reuse` a green eprfs verdict can be carried across a change to the ark
those stories ran. Found by ethosengine while building the step. The cure is in the gate
project's inputs in `elohim/eprfs/build-manifest.json`, which is a gate-governance path: its
own landing.

## Row 48 — a test left a peer daemon running, and its lease went into the device's real store

Found 2026-11-20 on ethosengine. `epr device status` there had read "degraded peer daemon"
since 2026-11-17 because of a live orphan: pid 4039220, parent 1, a deleted debug `epr`
serving `--root /tmp/devices-share-one-berth-…`, with its HOME and config under that fixture.
Two defects. The a2o scenario `devices-share-one-berth`
(`genesis/a2o/features/devflow/devices-share-one-berth.feature`; steps in
`genesis/a2o/steps/devflow/devices-share-one-berth.steps.ts`, its `After` hook at line 106 and
the process-group kill at line 963) can leave one of its two daemons alive past the run. And
that daemon's lease was written into the HOST bin store, whose root
(`/projects/.claude-config/tools/bin-store`) the fixture's HOME and XDG do not move. Ended with
one interrupt; the lease then read dead by itself. Not fixed: the scenario's teardown, and a
fixture-scoped bin store root for anything a test starts.

## Row 35, third addition (2026-11-20, 10:00Z)

The second landing is built and NOT on dev: `self/nt-row35-b2` (`9ada5b173`, four commits, six
files). Its outside review is `codex-row35b.receipt.md` on `self/nt-review-receipts`. What it
must do before it lands: (G1) a decisive failure, a refusal or an integrity failure, outranks a
transport one when a fetch is abandoned, and the gap named is the offering holder's own, so a
refusal is not waited on; (G2) the patience is an elapsed deadline, with no retry started after
it, a retry given what remains as its own deadline, and the policy value capped; (G3) admission
is checked again before each retry; (G4) a tier stream's registration is atomic with the
drain's phase; (G5) once draining the peer accepts no gossip connection and its loop starts no
new work, and the whole shutdown has one deadline inside the supervisor's grace, tested against
the real bound; (G6) the late-connection story pins the close code and reason, and the
classifier story goes through the production formatter. Until it lands, a follower that meets
a holder in the middle of a restart falls back to a local build.

## Row 49 — two followers of one release share a staging directory

From the review of row 35's second landing; it predates that branch. Two followers drawing
offers that name the same release use the same staging directory
(`elohim/eprfs/epr-cli/src/bin.rs`, about lines 1271 to 1347). The first verifies the release's
CID there; the second deletes and recreates the directory for its own attempt; the first can
then run its staged exercise on the second's bytes by pathname, before its own post-ingest
comparison. It needs two followers at once and an offer whose bytes differ under one claimed
release, so it is narrow. The cure is a staging directory per attempt, verified and exercised
in place.

## Row 50 — a watch on the inbox ends without saying so

2026-11-20. Two sessions on two devices coordinated by berth notes, each reading its inbox
with a background loop that polls and exits. Ethosengine's loop lapsed and a review verdict
sat unread from 10:00Z to 13:42Z; earlier in the sprint the steward had to tell each session
by hand to check its inbox. `berth inbox --follow` marks notes seen as it prints, so a loop
that pipes it loses notes, and a `--peek` poll has to be re-armed after every exit. Nothing
tells the sender that the addressee has stopped listening: `berth status` showed the sibling
STALE on its mooring record while it was still sending. Owed: a note's sender can read whether
it was seen, and a moored session with unread notes addressed to it hears about them on its
next tool call the way a gate red does.

## Row 50, correction (2026-11-20, 14:20Z)

Half of row 50 was wrong when I wrote it. The delivery it asks for exists on dev:
`.claude/hooks/berth-note-inject.py` adds each unread note addressed to the acting session to
its next tool call, and the root guidance describes it under "Peer notes". It did not run in
shem's session because a session started in the main checkout loads its hooks from the main
checkout, and shem's is 265 commits behind dev (head `c64967822`, a pin commit that is not on
origin, with 35 modified and 14 untracked files) and has no such hook. This is the second time
in two days that a stale main checkout cost hours (2026-11-19: 134 commits behind; status,
stations and a projection all read stale). Whether ethosengine's main checkout carries the
hook was not read.

What is owed, restated: (a) a main checkout that follows dev on each device, or a line at
session start that says how far behind it is and names the hooks it lacks; (b) still true as
written: a note's sender cannot see whether it was read, since seen state stays on the
receiving device.

## Row 43, delta (2026-11-21): ruled, built; what the precheck still does not see

The steward ruled the first cure on 2026-11-21: bump the four versions and roll Edge. Built in
`79ceff095` (eprfs-core 0.3.6, eprfs-storage 0.3.9, eprfs-meta 0.3.7, eprfs-local 0.3.7, eight
lockfiles, `[edge:roll]`) and `5535405d4` (the precheck). The precheck's gap is closed for the
class that caused this: each entry of the published lock must still be reachable from the crate
in the workspace lock, a path member at the same version, any other package at the same version,
source and checksum. Against the six published archives it refuses nothing with the lock before
the `cc` move and exactly `cc 1.2.65` and `find-msvc-tools 0.1.9` after it.

Still open behind it, each one the publish stage catches and a device does not:

1. An entry the crate has gained, an entry's own dependency list, and the lockfile's format are
   not compared. The script reads no manifest graph.
2. A change in an inherited manifest field and a file-mode change escape the source comparison
   (found by the reviewer, present before this change).
3. The publish stage waits 55 s in all for a new version to appear in the index and retries
   nothing else; a slow registry fails a first publication after a successful upload.
4. Rule 3 of the row stands: while storage takes eprfs-core by path, every bump of a published
   eprfs crate is an Edge roll.

## Row 42, delta (2026-11-21): four layers hold the pipeline file in the device's key

Read by a design leg (Codex gpt-6-astra, receipt in the session's campaign directory). A
pipeline file under `elohim/eprfs` reaches the device's verdict through four places, and all
four must let go of it: the manifest's `sources` (`elohim/eprfs/build-manifest.json:15,49`), the
step fingerprint and the project tree in `gate-evidence.mjs` (about line 691), and the bin
store's source state, which hashes the whole tree
(`device-runtime/src/bin_store/source.rs:208,274`). Narrowing only the first three would let a
landing reuse its gate while a follower finds no offer for its source state and builds for
itself. The fourth is in `device-runtime`, an Edge build input. So the cure is one change across
JS and `device-runtime`, landed with a deliberate roll. brit 0.3.0's build-inputs work does not
do this: it adds gitlink and symlink identity to a step's inputs.

## Row 51 — a lock move selects gates whose crates cannot reach it

Measured on the row 43 landing (2026-11-21, shem). Three path entries moved in
`elohim/Cargo.lock` (eprfs-core, eprfs-storage, eprfs-local). Five of the 21 selected gates were
selected for that file alone, and none of their crates reaches a moved entry in the lock's
dependency lists: doorway 618 s, elohim-epr 118 s, elohim-placement 65 s, elohim-live-session
17 s, elohim-compute 12 s. 830 s of a landing for lock bytes those builds never read.

The same holds for every third-party move in a shared lock. A security fix to one package in
`elohim/Cargo.lock` re-keys every project that lists the file, whether or not its crates use
the package.

The cure belongs in the step-input model, not in a gate script: a lockfile input keyed as the
entries reachable from the step's own packages (name, version, source, checksum), computed the
way `publish_eprfs.py locked_graph` now walks a lock. `brit build fingerprint` is where a
step's inputs are hashed. A whole-lock property, that the lock is consistent with every
manifest, still has to be checked by one gate per workspace on every lock change. Receipt: a
landing that moves one entry in `elohim/Cargo.lock` prints `reused` for a project whose crates
do not reach it.

## Row 52 — ark hashes a child's bytes three times per spawn, with a debug build of SHA-256

Found 2026-11-21 by a delegated read of the `device_supervise` stories (Claude Opus 5.5; the
hash times are its own measurements with the pool's debug `ark`, at load average 9 to 11). On a
`bin:` spawn ark hashes the file twice before exec (`elohim/ark/supervisor/src/native.rs:111`
and `:130`, the same file both times) and once for the identity rung (`:203`). The device's ark
is a debug build and `elohim/Cargo.toml` has no `[profile]`, so SHA-256 is unoptimised: 11.2 to
12.2 s per hash of the 158 MB debug `epr`, against 1.3 s for `sha256sum`. About 33 s of hashing
per peer spawn. `FIRST_SPAWN_WAIT` cites real restarts of 23 to 43 s, which fits.

This is paid by every real restart on a device and by every one of the 18 lane stories the
eprfs gate runs since `62aef22a`.

Cures, none taken tonight because each re-keys every cargo gate in the workspace or is an Edge
build input:

1. `[profile.dev.package.sha2] opt-level = 3` for the `elohim` workspace (the eprfs workspace
   already optimises its dependencies in dev builds). Dev profiles only; a release build is
   unchanged.
2. Hash once per spawn: absolutise the path first, then hash, in the `ArtifactRef::Channel`
   branch.
3. `START_WATCH` (`epr-cli/src/device/supervise.rs:51`) is a fixed 1.5 s on every ark start
   that waits for something not to happen; a real cure needs ark to say it got past its
   refusals.

The test-side cut, a stripped fixture release (66 MB, 4.8 s per hash), is on branch
`wallclock/test-wall` and is in the sprint journal.

## Row 53 — the device runs the eprfs tests one at a time, and no record says why

`genesis/agentic/pool-policy.json` sets `cargo_env_overrides.eprfs.RUST_TEST_THREADS = "1"` on
a device with 24 CPUs, so a test binary's wall is the sum of its tests. CI's nextest run of the
same workspace overlaps them (2,695 tests in 804 s, with `device_supervise` alone summing to
1,707 s). No comment, habit line or journal entry found gives the reason for the setting. If it
guards the timing-sensitive stories, those can be named and held serial while the rest run on
threads; if it guards memory, the measured peak belongs beside the value, as
`CARGO_BUILD_JOBS` has for storage.

## Row 54 — a session inherits `EPR_BIN` at a release the device has moved past

Met by two sessions on shem on 2026-11-20 and 21. The launching shell exports `EPR_BIN` at epr
0.3.2 (`bafyreibrqq…`) while the device's current release is 0.3.3 (`bafyreicfbac…`, which the
peer daemon already runs). Session start says "degraded epr binary … (candidate)". With the old
value: `epr session commit-trailers` does not exist, so a commit carries no trailers and no
warning; every brit command prints "feedback capture gap"; and one orchestrator test fails on
"native evaluator … emitted closureCid bafkrei…, not a byte CID; it predates abd66bdb1", a red
that is not in the tree. Each session worked round it by passing `EPR_BIN` per command. Owed:
the arrival step that makes the candidate current, or a session start that exports the
session's pinned epr and not the device's landed one.

## Row 55 — the a2o devflow unit tests run in no gate, and eight of thirteen are red on dev

`genesis/a2o/steps/devflow/__tests__/landing-queue-fixture.test.ts` on `dev` `4ecd40d4f`, run
with the package's own runner (`pnpm exec tsx --test`): 5 pass, 8 fail. Seven fail on
`EISDIR: illegal operation on a directory, read` from `orchestratorClosure`
(`gate-closure.seed.ts:84`), which follows the gate's imports and meets a directory. The a2o
gate is lint, format and typecheck (`_gate-genesis-a2o`), so nothing runs this file and nobody
was told. Found when Track B migrated the one test in it that called the oracle.

## Row 56 — `epr session gc` cannot seal an envelope whose worktree is gone

2026-11-21: `epr session gc --json` sealed 26 dead envelopes and failed on two,
"brit-build-ref covenant list failed … not a git repository" for
`/projects/elohim/.worktrees/hc-vectors` and `hc-stories`, both removed by the cleanup of
2026-11-20. Those two sessions stay unsealed on every later gc. A removed checkout has no
covenant to list; the seal should say so and close.

## Row 57 — an interactive session ignored TERM and HUP

2026-11-21: asked by the steward to end a finished session whose terminal he could not reach
(pid 1736356, `claude` on a pts), this session sent TERM, waited 30 s, sent HUP, waited 15 s,
and ended it with KILL. Its hook child `dialogue-stasis-sense.py --rewake` was left as an
orphan and ended by hand; `berth unmoor` for another session's mooring is refused
("envelope-owner-mismatch"), correctly, so the mooring was cleared by `epr session gc`. There is
no supported way for one session to close another at its steward's word.

## Row 58 — the stasis loop reads an unattended run as a silence stall

2026-11-21: with the steward asleep and a three-hour push running, the dialogue-stasis hook
opened incidents `…:5`, `…:9` and `…:17` as "silence stall", parked at rungs 1 to 3 with "tool
and shape are null", spent keeper calls on each, and asked three times for a push notification.
No effect was blocked. This session did not send the notification: nothing needed the steward's
decision, and he had said good night. The loop has no state for "the steward directed an
unattended run"; the standing ruling it looks for was on record (the covenant's two clauses) and
did not count.

## Row 59 — one root justfile is in the key of every gate that runs from it

`gate-evidence.mjs` `recipeAt` (about line 177) keys a `root-just` project on the blob of the
whole root `justfile`. Editing one recipe therefore re-keys every such gate, and because
manifests list the justfile under `buildProcess`, the edit also selects them: a one-line change
to `_gate-eprfs` costs a landing every gate, not eprfs's. Met on 2026-11-21 when the cheapest
cut to the eprfs gate, a step of its own for the ark stories with its own thread count, was
priced: it would have cost more than it saved for many landings. Same class as rows 42 and 51:
a whole file in the key where a part is read. The cure keys a gate on its own recipe's text
and the recipes it calls (`just --show`, followed through), which `just` can print.

## Row 60 — the device runs `cargo test`, CI runs `cargo nextest`

The device gate's test step is `cargo test --workspace` with one thread; the pipeline's is
`cargo nextest`. They differ in more than the missing build that row 41 found. nextest runs
one process per test, so tests there may mutate the process environment or working directory
freely, and it overlaps them, so 2,695 tests take 804 s where the device takes 2,536 s. A
device at four threads would be neither: threads share a process. One unit test in
`eprfs-local` changes the working directory mid-test
(`eprfs-local/src/capture/tests.rs:784`), which is safe under both of today's runners and a
race under threads. nextest is not installed on the devices (root guidance, 2026-07-30).
Installing it through the bin store and running the pipeline's command in the device gate would
make the two recipes one and give the device the parallelism, at the price of row 59's re-key
once.

## Row 61 — a quiet sibling fences the lander at the end of a long gate

2026-11-21, shem: after 13,175 s of green gates the hook's Phase L renewed the pushing
session's own `dev-integration` lease and berth refused, "self-demoted: no head from
did:key:z6MkpZRh…VMZB within 570s". Eight seconds later that device's head was fresh. Its
sessions had closed for the night, so its heads came only when it had something to record, and
at that instant the last one was older than the fence window.

The hook claims through a landing agent with `--offline-ok`, which writes an override for one
silent device and waits for it (at most 660 s). That path was not taken, because the pushing
session already held the lease (claimed by hand before the push, as the root guidance asks:
"coordinate the landing lane before pushing"), and a renewal as that session is a plain claim.
So the careful path, claim then push, is the one that can be refused after hours, and the
refusal names no cure but "push again".

Owed, any one of: the renewal of a lease the pushing session already holds goes through the
same `--offline-ok` rule as the landing agent; or a device with no live session still sends a
head at a cadence shorter than the fence window; or the lane is claimed and checked before the
gates as well as after, so a fence is known before hours are spent. The gates were not paid
again: the second push reused their verdicts.

## Row 62 — a security fix in the k8s bridge's lock is an Edge roll, and waits for one

2026-11-21. The security ratchet named `bridges/k8s/Cargo.lock` on the row 43 landing: four
alerts on rustls 0.23.43, patched in 0.23.46, the one lock-only fix among the four lockfiles
that landing touched. It is built and parked on local branch `wallclock/k8s-rustls`
(`c6149616`, on shem; `cargo metadata --locked` exits 0). It did not land. The preflight showed
what a walk of the changed paths had not: `bridges/k8s/Cargo.lock` is a storage build input, so
the commit selects the storage gate on a device and, in CI, `cargo-build-storage`,
`build-edge-image` and `deploy-manifests`. A second fleet roll hours after the first is the
steward's to time. It rides the next deliberate roll.

The alerts on the storage, node and eprfs locks from the same ratchet output need the libp2p
0.56 upgrade (hickory 0.24, libp2p-gossipsub 0.47, libp2p-quic 0.11, the rustls-webpki 0.101
line, ring 0.16) or the iroh upgrade (hickory 0.25 and lru 0.13 in the eprfs lock). None is a
lock move.


## Row 63 — sixty branch builds that could not refuse themselves starved the Edge roll for four hours

Read on 2026-11-21 at 13:10Z from Jenkins' queue and node lists. 62 items were queued and 61 were
flagged stuck, each waiting on a Kubernetes agent that was offline:

| Items | What | Queued since |
|---|---|---|
| 60 | build #1 of feature-branch jobs: elohim-dna 18, elohim-steward 17, elohim-edge 14, elohim-app 11, over 18 branches | 56 between 15:28Z and 15:50Z on 2026-11-20, four at 18:18Z |
| 1 | `elohim-edge » dev #1919`, the Edge roll of the row 43 landing | 09:52:10Z, its first second |
| 1 | the next `elohim-orchestrator » dev` run | blocked behind #2402, which waited on #1919 |

Each of the 60 was started by "Push event to branch …" (`jenkins.branch.BranchEventCause`), not by
the orchestrator. Two things in the repository let that through. `overrideIndexTriggers(false)`
sits in each downstream Jenkinsfile's `options`, and a branch job's first build runs before
Jenkins has ever read them. And the dna, steward and app Jenkinsfiles request their pod at the top
level (`elohim/holochain/dna/Jenkinsfile:239`, `steward/device/Jenkinsfile:22`, `Jenkinsfile:1149`)
and check the build's cause in a later stage (`:396`, `:121`, `:1263`), so a build asks for an
agent before it can refuse itself. The pipeline's `timeout` does not cover the wait for that
agent, so they hung for 21 hours.

`#1919` never got an agent. From the outside it read as a build "running" for four hours; the
session watching it reported the roll as slow until the queue was read. Jenkins' log readers time
out on such a build, so the queue and the node list are the only place it shows. The steward
aborted the 60 and `#1919` by hand at about 13:50Z; `#1920`, dispatched by orchestrator `#2403`,
had an agent within minutes.

Not determined: why the agents were offline (the cluster's view is the operator's), and which push
produced events for about fifteen old branches at 15:28Z on 2026-11-20. It coincides with that
day's branch cleanup on origin.

Owed: the downstream Jenkinsfiles check the cause before any pod is requested (`agent none` at the
top, the check on the controller, the pod per stage) and bound the wait for an agent; the
multibranch jobs suppress automatic triggering for every branch; and the session-start line that
reads the pipeline's verdict also reads the queue's stuck count, which is one public request.

### Row 63, delta (2026-11-21, 14:30Z): two pipelines refuse before the pod; six wait for a roll

The steward asked for the cure. The rule each pipeline's Check Trigger stage applies now also
runs as plain script above `pipeline {}`, where the controller evaluates it before any agent is
requested; a refused build ends NOT_BUILT in seconds. The stage stays as it was. Jenkins's
`pipeline-model-converter` accepts the shape for all eight downstream Jenkinsfiles and the CPS
method-size gate is unmoved, since the check sits outside the pipeline block. Wrapping the
stages in a parent stage that holds the agent, which would also bound the wait for an agent,
was not possible for the app and genesis pipelines: both sit at the stage-model limit.

Landed: the app and steward pipelines (two of the four that jammed). Parked on local branch
`wallclock/jenkins-guard-rest` (shem): dna, edge, epr, eprfs, genesis and library. Their files
are build inputs far beyond their own pipelines (row 42): `elohim/holochain/Jenkinsfile` selects
an Edge build and deploy; `elohim/holochain/dna/Jenkinsfile` makes `build-dna-wasm` stale and,
through it, the Edge image and its deploy, which a walk of the file's own pipeline did not show
and the preflight's fleet-roll row did; `elohim/epr/Jenkinsfile` selects `cargo-build-storage`
and twenty device gates; `genesis/Jenkinsfile` selects `seed-content`. They ride the next
deliberate roll.

Still owed:

1. A refused build no longer runs the pipeline block, so a branch job that has only ever been
   refused never receives `overrideIndexTriggers(false)`, and each later push event starts
   another build that ends in seconds. The cure that stops them starting is on the Jenkins
   side: "suppress automatic SCM triggering" on the multibranch jobs.
2. An admitted build that never gets an agent still waits without bound, as `#1919` did.
3. The 18 branches on origin that received the events.

## Row 64 — the build hook counts compiler processes against a seat limit of two

Found 2026-11-21 while reading the open rows against the steward's market picture
(native-dev-tooling-over-peers-plan §9, test 3). `genesis/agentic/pool-policy.json` sets
`io.max_concurrent_heavy` to 2 and berth offers `cargo: 2`, both by the operator's ruling of
2026-09-09. Rule 4 of `.claude/hooks/cargo-disk-guard.py` compares that limit with the number of
distinct heavy processes `running_heavy()` finds: every cargo driver, every `rustc`, the linkers
and `gate-runner.mjs`. One running gate is at least two of those, so the hook refuses a second
build with "ONE BUILD AT A TIME" whatever the limit says. A device therefore gives two answers to
"is there room": berth grants a second seat and the hook refuses its use. The hook also reads only
the command text, so a script that runs cargo passes it; that is how a measurement ran beside a
landing's build on this sprint's first night (journal, 06:15Z to 08:10Z).

The steward ruled the same day: two seats, then measure. Owed, in order:

1. The hook counts builds, and its refusal says how many seats are taken. Its memory and I/O
   rules stay as they are.
2. The push loop can hold one gate in flight on the second seat and collect its verdict at the
   end; a red from either gate still refuses the push.
3. One landing that selects `elohim-storage` is measured with two gates overlapping, with
   ram-guard and io-guard lines recorded through the overlap, against the serial figure. If the
   overlap saves nothing or a guard sheds, item 2 stays behind a switch that defaults off.

The design sentence "Gates still serialize on one device" (native dev plane §11) described a
workspace of 31 GiB. ram-guard read 14.6 of 41.0 GB committed on 2026-11-21. This host's storage,
not its memory, is the stated bottleneck, which is why item 3 comes before any reliance on item 2.

### Row 64, delta (2026-11-21): the hook counts builds

Item 1 is done. Rule 4 of `.claude/hooks/cargo-disk-guard.py` now counts builds through
`group_builds`. A seat is held by a cargo driver or gate-runner with no driver below it, by a
driver that is itself compiling, and by a compiler whose cargo is gone. A process whose ancestry
cannot be walked to the top counts on its own, and a failure of the grouping counts every
process, so an error refuses work. The refusal reads `CARGO SEATS FULL: N of M builds running`,
names each build and what it runs under, and prints a wait over those `/proc` directories.
Against this device's live process table during a six-job build, the old rule read seven
processes against a limit of two; the new rule read one build of two.

Four review rounds by Codex astra (receipts `astra-seats-review*.receipt.md` in the sprint's
campaign directory on shem) each ended "fix first", and each fix is in: two cargos compiling
under one parent counted as one seat, side by side and then nested; a new test that would have
sent a real signal to whatever held pid 100; a wait hint that waited for every build to end; a
cargo started with an option before its subcommand, or with a subcommand the hook does not know,
was never listed, so two of them shared the gate-runner's seat; and the `d` alias and four
compiler names (`rustdoc`, `clippy-driver`, `cc1plus`, `clang`) were missing from the lists. The
last fix was not read again.

What the count still rests on: a list of cargo subcommands and a list of compiler names. Two
cargos of an unlisted subcommand, each running only an unlisted compiler, under one gate-runner,
would still share its seat. The memory and I/O rules do not depend on either list.

Found on the way and still open:

- Neither `test_cargo_disk_guard_yield.py` nor the new `test_cargo_disk_guard_seats.py` runs in
  any gate: the root justfile runs one other file from `.claude/hooks/tests`. Wiring them in is
  a justfile edit, which re-keys every gate that runs from it (row 59), so it waits for that row.
- A gate-runner holds a seat through its non-cargo steps, and a gate with no cargo holds one for
  its whole run. That is the old behaviour and the safe direction.
- `genesis/docs/superpowers/specs/2026-10-26-shared-toolchain-servers-design.md` quotes the old
  refusal text in three places.
- The hook reads a proposed command with a separate parser (`segment_head_and_verb`), which was
  not read in this pass. Whether it gates `cargo --color=always build` is unmeasured.

Items 2 and 3 are unchanged: the push loop, then the measured landing.

## Row 61, delta (2026-11-21): a fenced hand-held lease is handed back and claimed afresh

The cause is in berth's settle step (`_settle_steward` in `genesis/agentic/bin/berth`): the
one-device override that `--offline-ok` writes is taken only for a lease that is not yet fenced.
A lease claimed by hand before hours of gates is already past its fence window when the hook
renews it, so the renewal is refused where a fresh claim would have written the override and
waited for it. berth's behaviour is unchanged.

The cure is the first of the three owed, in the hook: when the pushing session's renewal is
refused with exit 3 and berth's reason is `self-demoted: no head from …`, `phase_l_claim`
releases the session's lease, says so in one line, and lets the landing agent claim afresh under
`--offline-ok`; the session does not hold the lease afterwards. A failed release refuses with
both reasons. Every other refusal of a renewal reads as before. The match on berth's phrase
lives in one function (`phase_l_fenced_reason`), and `genesis/agentic/berth_test.py` already pins
the phrase. Three tests in `genesis/orchestrator/prepush-berth.test.mjs` drive it against the
fake berth: the order claim, release, claim; a failed release; another device holding the lease.

Not observed against a real lease: the tests fake berth. The other two cures stay open, and the
second (a device with no live session still sends a head inside the fence window) is the one
that would also keep an idle device visible as a carrier.

### Row 64, delta 2 (2026-11-21): the second seat is a carrier behind a contract, landed in shadow

Item 2 is built, and not as logic in the push hook. `genesis/orchestrator/gate-carry.mjs` holds a
carrier contract (admit, offer, collect, withdraw), one pure algorithm (`planCarry`) and the first
carrier, `second-seat`. `berth room cargo --json` is the one capacity answer, and the push hook
only calls in. The switch `GATE_CARRY=off|shadow|on` defaults to shadow, which prints what it would
carry and starts nothing (native-dev-tooling-over-peers-plan §9, "Interfaces").

Found while building it:

- Two writers to one gate run's event log could take the same sequence number: four concurrent
  writers gave 481 unique numbers for 601 events, so a cursor could skip an event. Two gates
  finishing together could also lose a row of the cycle ledger. Both now go through
  `genesis/orchestrator/file-lock.mjs`.
- `elohim-storage` and `epr-storage` build in one cargo target, as do `eprfs`, `memory-ceremony`
  and `orchestrator-tree`. Two gates that share a target queue on cargo's own lock, so `planCarry`
  refuses to carry one beside the other. A landing that selects both storage gates therefore
  carries nothing today. The refinement that makes the 21-gate landing pay: the unit carried is
  the group of steps that share a target, run in turn on the second seat (3,535 s and 1,360 s).
- The build hook counts every gate-runner as a seat, including the fixture gate-runners that the
  orchestrator's own hook tests start. A real build was refused for seven minutes by a fixture a
  killed test run had left behind. The tests now reap their fixtures; the count is unchanged and
  stays the safe direction.

Not yet observed: `GATE_CARRY=on` with a real gate. Item 3, the measured landing, is still owed,
and the measurement taken the same day (below, and the sprint journal) bears on it.

## Row 58, delta (2026-11-21): the keeper ladder climbed on after the steward approved the prompt

Incident `824f0d7e…:145`. A command met an ask rule at 17:32:44Z and the steward's dialog stayed
open for eight and a half minutes, so the ladder's first rung ran while the wait was real. The
steward approved at 17:41:20Z and the sensor recorded `prompt-closed, closedBy: approved`. The
coordinator then ran rung 2 (a Sonnet keeper) and rung 3 (an Opus keeper), kept telling the
session not to retry a command that had already run, asked for a push notification, and blocked
the session's stop.

Two causes. The native fold keeps the first closer: the first rung's Permit closes the incident
as `parked`, and the later `approved` is ignored (`elohim/eprfs/device-runtime/src/session_stasis.rs`,
`close()` is first-wins and Parked is not Closed). And the ladder in
`genesis/agentic/bin/stasis-coordinator` treats `parked` as still open and takes the next rung.

Fixed in the ladder: before a rung or a delivery it reads the sensor's own close record for the
incident from the journal it already holds locked, and if the dialog is over it ends, writes one
`ladder-ended` row, withdraws the parked ask and delivers nothing more. Five tests. Still owed:
the native fold should let an approval close a parked incident, which is a change in
`device-runtime` and so waits for a deliberate roll; and the coordinator daemon on shem has run
since 2026-11-10 and takes the fix only when restarted, which is the steward's to do because it
serves every session on the device.

## Row 53, delta (2026-11-21): measured, and the reason for one thread is the I/O guard

The eprfs workspace tests (2,698 tests, the live-corpus legs skipped) on shem, one build, by
`RUST_TEST_THREADS`. Per-run logs and a 20 s sampler of the guards are in the sprint's campaign
directory on shem (`threads/`).

| Threads | Runs | Clean | Wall-clock | I/O guard pauses | Peak writes | Peak host I/O pressure |
|---|---|---|---|---|---|---|
| 1 | the gate on landing 2 | | about 1,620 s | | | |
| 4 | 5 | 5 | 604 to 656 s | 3 | 61 to 72 MB/s | 14.8% |
| 3 | 10 | 8 | 696 to 752 s | 4 | 58 to 71 MB/s | 15.0% |
| 2 | 2 | 1 | 923 s; 977 s | 0 | 59 to 63 MB/s | 8.8% |

Nothing was changed. The bar was ten clean runs at the chosen count beside a running build, and
three threads gave eight. The two failures there were both in runs the I/O guard had frozen for
about 36 s: a case with a 15 s subprocess timeout expired, and a berth call inside another case
failed. The failure at two threads was a different defect, a timing assumption in a test, since
fixed (row 66). So the row's question has an answer: more threads compress this workspace's
writes past the guard's first line (10% full avg10), the guard freezes the run, and a frozen run
fails whenever a shorter timeout is in flight. The cure is the write volume (row 65), after which
the count is measured again.

## Row 60, delta (2026-11-21): threads are safer here than the row said

The row names one unit test in `eprfs-local` that changes the working directory and calls it a
race under threads. It is not: `relative_roots_remain_bound_when_process_cwd_changes` re-executes
itself in a child process and changes the directory there
(`elohim/eprfs/eprfs-local/src/capture/tests.rs`, the `EPRFS_CAPTURE_CWD_TEST_CHILD` guard). In
the whole workspace's test code six lines change process-wide state: three in that child, and
three in `eprfs-peer/tests/relay_compat.rs`, a binary with one test. Running the pipeline's own
nextest command on the device is still the way to make the two recipes one.

## Row 65 — the slow eprfs test file makes its own stripped copy of `epr` for every story

`elohim/eprfs/epr-cli/tests/device_supervise.rs` builds each story's release by running
`strip --strip-all` over the 160 MB debug `epr` (66 MB out, about 4.8 s) and then ingesting it,
once per story, 29 stories. At one thread those writes are spread over twelve minutes. At four
threads they are compressed into about three: the test run wrote 61 to 72 MB/s and pushed the
host's I/O pressure to 11 to 15% against the I/O guard's first line of 10%, and the guard paused
the run for 36 to 41 s in three runs of five (2026-11-21; one of those with no other build
running). At three threads the guard paused four runs of ten, and two of those failed because a
case with a 15 s timeout was in flight while the run was frozen; at two threads the pressure
stayed under 9% in two runs.

Owed: one stripped copy per test process, shared by the stories that never modify their release
and copied only by the ones that do. That removes most of the strip time (about 139 s of a
one-thread run) and most of the write burst, after which four threads can be measured again.
Not done here because some stories append to their release to make a second one, and telling
those apart is a reading of all 29.

## Row 66 — two session-envelope cases asserted a refusal that held only until a holder noticed

Found by load on 2026-11-21: one eprfs test run in eleven failed, the one that overlapped a
second build's five thousand tests (load 15). `ResumeEnvelopeTest.test_resume_refusals_write_nothing`,
subtest `namespace`, expects `epr session open` to refuse across a pid-namespace mismatch. The
case removed the predecessor's fixture `/proc` entry first. The predecessor's holder polls for
that once a second, exits and releases its lock, and a released holder is, by design, proof of
death across a foreign namespace (`device-runtime` `envelope.rs`, `holder_released`, with its own
test). So the refusal held only until the holder noticed, and a loaded device ran the command
after that. The product is as designed; the case was not (diagnosis: Codex astra, receipt
`astra-namespace-flake.receipt.md` in the sprint's campaign directory).

Fixed on shem's branch `wallclock/eprfs-threads` (53ea31d7b), not yet on dev: in
`genesis/agentic/session_envelope_test.py` the `namespace` subtest and the sibling
`test_gc_preserves_unknown_and_foreign_namespace_but_collects_a_previous_boot` keep the
predecessor's entry until their assertion has run. Three clean runs at load 13.7 to 17.9
afterwards. It lands with the next eprfs change, so the eprfs gate is paid once. This matters beyond the thread count: with two cargo seats in use, a timing
assumption like this one is how a second build turns a green gate red.

## Row 67 — the pool evicted the landing worktree's warm slot while a measurement worktree built the same workspace

2026-11-21, shem. The eprfs-live-corpus gate took 61 s on the 18:53Z landing and 648 s on the
20:31Z landing: it recompiled 512 crates, because the landing worktree's eprfs slot
(`family/integrate/elohim__eprfs`) was empty. The storage gate's test build that afternoon was
cold in the same way (547 crates against 1 in the morning). In between, a measurement worktree
of the same session had been building the eprfs workspace in its own slot for four hours.

`genesis/agentic/pool-policy.json` caps the pool at 150 GB (`pool_max_gb`) and keeps the freshest
slot per workspace, making colder duplicates candidates oldest first. The pool stood at 147 GB
when the session began. Not observed: the eviction itself. The pool log readable on the device
held only `steward_clean` rows.

So the isolation rule (never share a gate target across worktrees) and the cap interact: a
second worktree that builds a workspace makes the landing worktree's slot the colder duplicate,
and near the cap the next landing pays a cold build. Owed, any one of: the slot a landing
worktree uses is pinned while the worktree lives; a measurement family is pruned by whoever
made it when it is done; the reconciler prefers evicting a family with no live worktree.

## Row 68 — four landings each replaced two documents with their newest section, and no gate noticed

2026-11-21, shem, this sprint's session. Landings 7 to 10 (101b7b767, cdb1ad58c, 4f63afdea,
e83d0931b and 05333e6ae) each "appended" a section to this backlog and to the wall-clock sprint
journal with one line of Python that opened the file for writing before reading it, which empties
it. Each commit therefore left the file holding only its own new section: this backlog went from
1,531 lines to 39 and stood at 70 on dev; the journal went from 553 to 38 and stood at 40. No
commit message mentioned it, the cite seal passed on the stumps, and five green landings carried
it. The sibling device found it within the hour, during a second-device check asked for another
reason: "101b7b767 (build-hook seats) cut steward-device-arrival-open-items.md 1531->~40 lines
and wall-clock journal.md by ~573 lines; its message names neither … looks accidental, please
check."

Repaired the same evening by an append-only commit: each document is its last whole version
(21a8060cd) followed by every section the later commits held, in order, checked heading by
heading (83 here, 34 in the journal). Nothing was lost, because every stump was a whole section.

Owed: a seconds check before the gates that refuses a pushed commit which removes most of a
tracked document without saying so. It would have stopped the first of the five. The session's
own habit is changed too: read into a variable, then write.

### Row 65, delta (2026-11-21): one stripped release per tag; what is left is the product's ingest

The count in the row was wrong: it is one strip per release, 41 across 18 stories, and the 11
stories that use a bash fixture strip nothing. A release's bytes depend only on its tag, so the
test file now makes each tag's bytes once per process, read-only, and hard-links them into each
story's release directory (landing 12). Written bytes fall from 5.83 GB to 3.27 GB and bytes
reaching the disk by about 23%. The time barely moves: 707 to 711 s at one thread against 719 s.

Two things this did not settle. The remaining 2.8 GB is the product's own ingest, which reads
its source and writes an fsynced copy, 41 times; linking or reflinking a read-only source into
staging is a change in `device-runtime` and waits for a roll. And this file may not own the
burst that trips the I/O guard at three and four threads: alone at four threads it peaked at
26 MB/s before the change, against 58 to 72 MB/s in the whole-workspace runs, and both runs that
failed were frozen while the session-envelope cases ran. The next measurement is which test
binary owns that burst, before any thread count is tried again.

### Row 66, delta (2026-11-21): landed

The two cases keep their predecessor's entry until their assertion has run, on dev with landing
12.

### Row 68, delta (2026-11-21): the check exists

`doc-cut` runs before the gates beside fleet-roll (`genesis/orchestrator/doc-cut-guard.mjs`,
wired in `gate-preflight.mjs` and `.husky/pre-push.bash`; the gate knobs in the root guidance
describe it). It compares the two ends of a push, refuses on dev or main when a `.md`,
`.feature` or `.yaml` document would be left under half its length and at least 100 lines
shorter, and is cleared by `[doc:cut]` on a pushed commit that touches the file. Against the real
history it refuses the first of the five commits in 0.22 s and names both documents. Known
limits: a rename git cannot pair reads as a delete and an add and is not seen; the hook's own
call has a syntax check and node-side tests but no end-to-end hook test.

## Row 42, delta 2 (2026-11-21): the native cut is built and reviewed, and the rule it rests on was wrong as first stated

The sibling device built the first two of the four layers natively: rakia's planner can say which
input class selected a step and plan from sources alone, and `brit build affected` and
`brit build fingerprint` take `--inputs sources|all` (rakia `ethos/input-classes` 158f2365, brit
`ethos/input-classes` 3f6b0c8d; record `genesis/docs/superpowers/sprints/2026-11-21-wall-clock/input-classes.md`
on the hand-over branch `self/ethosengine-input-classes`). With the flag omitted every output is
byte-identical and pinned as a literal. Its finding: a step's sources class has to be its sources
minus its own `buildProcess`, because five steps cover their own pipeline file with a source glob.

An independent review on shem then found the rule this session had written into the peers plan
to be false on today's manifests. "A step's `buildProcess` is CI's" does not hold for two
gate-only TypeScript steps, which listed `pnpm-lock.yaml`, `pnpm-workspace.yaml` and a codegen
script there; under `--inputs sources` a lockfile bump would have reused a stale green. A census
of 25 manifests: 38 `buildProcess` entries, 19 pipeline files, 14 CI build scripts, and those
five. On the working branch the five were moved to sources (the union every current caller
hashes is unchanged; delta 5 records why that move is parked), and
`pipeline-registry.test.mjs` refuses a gate step whose `buildProcess` is anything but a pipeline
file or a `scripts/ci/` build script. The earlier design read had warned that CI ownership of a
file does not prove a device does not read it; this session kept its analysis and dropped that
caveat.

Owed before any consumer passes `--inputs sources`: on the two branches, the review's advisories
(a path containing `@` is truncated by the suffix strip; the `all` fingerprint bypasses the shared
helper; brit must require rakia-core 0.1.2; the record says a path matched by both classes yields
both reasons and the code, rightly, reports one). Then the release order, which is the steward's
to rule: rakia publishes, brit bumps and releases, two pins move, devices follow the new brit,
and the JS consumers adopt the flag, which re-keys every reusable verdict once. Layers three and
four of this row (the JS project-tree material and the bin store's whole-tree source state) are
not touched by any of this.

## Row 42, delta 3 (2026-11-21): the boundary is the executor, and a gate's own inputs block keeps both classes

Two more readings on the same day, before any consumer adopted the flag.

The second independent read of the sibling's fix commits found them release-ready: all five
review points fixed, and output with the flag omitted is the base code path word for word
(rakia 8a4f184a, brit 10fa5cac).

A design read of the adoption (Codex astra, receipt `astra-inputs-adoption.receipt.md` in the
sprint's campaign directory) pointed at gate projects that declare their own `inputs` block and
list `justfile` as `buildProcess`. A census of those blocks changes the rule's statement rather
than the manifests. 31 gate projects declare their own inputs, and there `buildProcess` is used
for the gate's own scripts: the rust-style checker and its policy file, rakia's validator, the
pipeline-list generator, the root justfile. Those are read by the gate's recipe. So the class
boundary is the executor, not the field name:

- A gate project's own `inputs` block is the gate's, both classes. Nothing is dropped from it.
- A step the gate borrows from a pipeline contributes its sources class only. Across every gate
  project there are 21 such `buildProcess` entries: 13 pipeline files and 8 image-build scripts
  under `scripts/ci/`. None is named in the justfile its gate runs from.

Design decisions taken from that read, for the adoption:

- One policy, read by selection, propagation and key alike, with a switch that starts in shadow
  (the plane's pattern for a behaviour change). A device whose brit predates the flag decides as
  today and says so once.
- No one-time re-run of every gate. A green recorded under today's key covers a superset of the
  files the narrower key covers, with every other piece of key material the same, so on a miss
  under the new key the gate may look up the old one and reuse it, saying which key matched.
  The old key is the one computed with the flag omitted, not with `--inputs all`, which strips
  function suffixes and so differs.
- Still owed by this row after adoption, unchanged: a pipeline file under a gate project's
  directory moves that gate's key through the project tree, and the bin store hashes whole
  source trees (layers three and four).

## Row 69 — dev pins a rakia commit that has no CI check, and one of its tests is red

Found 2026-11-21 when the input-class release stopped at its first step. Dev has pinned rakia
`f9787c9e` (the regenesis-1 release-manifest 2.0 schema commit, on `run-ci/regenesis-1-schemas`)
since 2026-11-05. The forge holds no check run for that commit (`check-runs` total 0, read
2026-11-21), so today's pin gate would refuse it as absent; how the pin landed is not
established here. Rakia's `main` was one commit behind it.

When the sibling opened rakia PR #4 to bring that commit and the input-class work to `main`, CI
ran it for the first time and one test was red:
`rakia-executor/tests/contract.rs`, `canonical_identity_matches_the_javascript_oracle_including_null`.
The schema commit had changed one line of that passing test: the expected address
`bafkreigyfkfu6h3…` became `bafkr4igyfkfu6h3…` with the digest characters untouched. Computed on
shem: the first is exactly the sha2-256 of the fixture bytes as a raw CIDv1; the second is the
same sha2-256 digest under the BLAKE3 multihash code. No hash of those bytes produces it. A
spelling sweep had rewritten a test vector's prefix. The commit's own message says the executor
keeps its earlier descriptors until the kernel swap, and its ignored sibling test holds the true
BLAKE3 vector.

Decided (shem, as the sprint's orchestrator): restore that one literal on the PR branch, leave
the swap staged, and carry on with the release. Done the same hour: rakia `main` is `f2c0d3c0`
(PR #4 with the restoring commit `70d9c4a0`), its `test` check and its publish both green on the
forge, and rakia-core and rakia-brit 0.1.2 are in the registry. Not decided here and owed in its own lane: the
executor kernel swap itself, whose stated precondition (elohim-epr 0.2.0 on the registry) the
sibling reports as met.

Two things this row keeps:

- A prefix is not an address. A string with the byte-CID prefix and another hash's digest passes
  a pattern and fails a full decode; the schema commit's own pattern is described there as a
  syntactic floor. Any sweep that rewrites address spellings has to recompute, never respell.
- A pinned commit with no check is unattested however long it has been pinned. The pin move
  that follows rakia 0.1.2 puts dev on a `main` commit with a green check.

## Row 42, delta 4 (2026-11-21): the adoption lands in shadow only; a bridge was built, reviewed and deleted

Delta 3 recorded a design decision that did not survive review: "no one-time re-run of every
gate", by looking a miss up under the old key and reusing that green. It was built that way
(`ebd1c22c2`), with the green promoted to a derived record under the new key. An independent
review (Codex astra, `astra-inputs-review.receipt.md` in the sprint's campaign directory) found
two defects in the promotion: a red that arrived between its two reads could be overwritten, and
a promoted green outlived a later failure recorded under the old key. Neither was reachable in
the default mode. The review also called the bridge over-built, and it was right, because the
premise was wrong. A verdict is reusable only for an identical closure, and identical closures
recur within hours: a retry, a re-gate after a moved base, a stacked landing, a sibling's
check. Changing what a gate is keyed on therefore costs at most one genuine run of a gate that
is selected while its closure is otherwise unchanged. It never meant every gate running once.

What is on the branch now (`e29cacd02`): `genesis/orchestrator/gate-inputs.mjs`, with
`GATE_INPUTS=shadow|off`, default shadow, and deliberately no `on`, as `gate-recipe-key.mjs`
does. Shadow decides nothing. With a brit that has the flag it prints, once per push, the
borrowed steps that only their own `buildProcess` selects, and per gate when a sources-only
key would not have moved; with a brit that predates the flag it prints one line saying so. Its
work runs under one deadline per process. The bridge, the derived-record shape and the
downgrade path are deleted.

What turning it on needs first, from the same review, and now written in the module's header:

1. A differential fixture of this plane's own path matcher against a brit that has the flag.
   They differ on dotfiles, on `*` across a directory separator, on `.epr-meta` paths and on a
   gitlink a glob reaches. The difference exists today in the legacy path as well.
2. A capability lost in the middle of a push refuses the gate with a named cure. A downgrade
   after selection cannot restore a gate that selection already left out.
3. Selection and execution agreeing in a standalone `just gate`.
4. The executor-boundary test reading a gate's audited recipe reads and not only the filenames
   its justfile names.

Not yet true of any of this: that it has run against a brit that has the flag. This device's
brit predates it; brit 0.3.1 is the sibling's release in progress.

## Row 65, delta 2 (2026-11-21): the burst belongs to `session_envelope`, measured

Three runs of the whole workspace's tests at four threads on dev `1b5f40212`, unloaded, with
each second's written bytes (the I/O guard's own source, the container's `io.stat`) attributed
to the test binary running then (records under `burst/` in the sprint's campaign directory):

| Test binary | Seconds | Written | Peak over 10 s | Highest I/O pressure | Guard pauses |
|---|---|---|---|---|---|
| `session_envelope` | 129 to 138 | 5.31 to 5.45 GB | 74 to 82 MB/s | 15.1 to 16.9% | one in every run |
| `device_supervise` | about 185 | 3.2 GB | 34 to 39 MB/s | 4.7% | none |
| everything else | | under 0.1 GB each | | | none |

All three runs passed, in 640 to 658 s, each with one pause of 36 to 41 s. A pause that lands
on one of that binary's 15 s subprocess timeouts fails the run, which is what two of ten
three-thread runs did earlier in the day. So the earlier attribution to `device_supervise` was
wrong twice: it is neither the burst nor what the guard acts on.

The cause is the same shape as the one fixed in `device_supervise`: `Fixture.setup()` in
`genesis/agentic/session_envelope_test.py` copies the 160 MB debug `epr` into every case's
fixture and then has the product ingest it, which writes a second synced copy. Owed, in work at
the time of writing: link one shared stripped copy into each fixture, so a fixture costs one
66 MB ingest and no copy; then the ten-run bar at four threads.

## Row 42, delta 5 (2026-11-21): the manifest correction is parked for a deliberate roll; the shadow and the pins land without it

The fleet-roll check, run by hand on the assembled landing before any gate, refused it: CI would
select an Edge build and its deploy step for an edit to
`elohim/sdk/storage-client-ts/build-manifest.json` or `elohim/eprfs/eprfs-ts/build-manifest.json`
(stale steps `cargo-build-storage`, `build-doorway-app`, `build-edge-image`, `deploy-manifests`).
Moving five entries between two lists in a manifest changes no built byte, and CI still reads it
as an Edge input, which is this row's own subject seen from the pipeline's side. A second fleet
roll in a day is the steward's to time, so the correction does not land here.

What lands: the input-class shadow, the two pin moves, and the contract test with those five
entries held in an exact parked list (a sixth offender fails; so does the corrected tree until
the list is deleted). The module's header names the correction among what `on` needs first,
because under the sources class a lockfile bump would neither select nor re-key those two gates.

Parked for the next deliberate Edge roll, with the six Jenkinsfile guards already waiting for
it (row 63): commit `324dcb4e6` on the local branch `wallclock/process-inputs` (the two manifest
edits), plus deleting `PARKED` from `pipeline-registry.test.mjs`. The pin moves do not select an
Edge build: CI's checkout initialises no submodule and prunes the dependency.

### Row 64, delta 3 (2026-11-22): the first carried gate, measured

Landing 13 (`9dbfbac2d`, pushed 2026-11-21T23:33:22Z, on dev 00:13:32Z) was pushed with
`GATE_CARRY=on`. Thirteen gates were selected. The carrier admitted one, `elohim-storage` (one
build job, recorded p90 above its 600 s floor), and ran it on this device's second seat beside
the loop; the other twelve ran in the loop in order, eprfs last.

| | Seconds |
|---|---|
| The thirteen gates, summed from the hook's own lines | 3,653 |
| `elohim-storage`, carried | 1,384 |
| `eprfs`, in the loop beside it | 1,702 (its test step 1,653) |
| From the carry's start to the last verdict | 2,311 |
| The whole push | 2,410 |

The carried gate was collected 39 s after the loop ended, so the overlap paid for all but 39 s
of it: about 1,340 s saved against running the same thirteen in order. Running beside a second
build did not slow the eprfs test step: 1,653 s here against 1,729 s alone in landing 12, with
the fixture change of row 65 between them.

Both guards, sampled every 5 s through the push (482 samples, `landing13-guards.jsonl` in the
sprint's campaign directory): committed memory at most 28%, level `ok` throughout; host I/O
pressure at most 6.75% against the I/O guard's line of 10%; no pause and no guard event. The
highest readings, and the one sample at the advisory write level (60 MB/s), fell at 00:09Z
while `session_envelope` ran in the loop, which is that binary's own burst and not the overlap.

What this does not establish. It is one landing. The carried gate compiled little (its target
was warm), so the memory figure is not the worst case the storage manifest's one-job cap was
set for. Only one gate qualifies today: eprfs asks for six build jobs and the second seat's
terms take one. `GATE_CARRY` stays in shadow by default; this session passes `on` by hand and
records each carried landing here, and proposes the default change after three with both guards
under their lines (this session's bar, not a ruled one).

Two tools were found wanting by this landing: `brit pull --ff-only` refuses a range that moves a
gitlink (`affected gitlink or unsupported mode: elohim/brit`), so the main checkout was
fast-forwarded with git; and the campaign's timing script misreads a log that crosses midnight
or carries a collected gate's replayed output, so the figures above are the hook's own
`PASSED (N s)` lines.

## Row 65, delta 3 (2026-11-22): the fixture change landed, and four threads held the bar

The `session_envelope` fixture change is on dev (landing 13, `e90a3178e`): one stripped `epr`
and one launcher per test process, linked into each fixture. That binary now writes 3.6 to
3.8 GB where it wrote 5.3 to 5.45 GB.

The bar the plan set for a thread count was ten clean runs beside a running build. Measured on
that head (records under `bar-t4/` in the sprint's campaign directory): ten runs of the gate's
own test command at four threads, each beside another build on the second cargo seat (the brit
0.3.1 install, then storage gates).

| | |
|---|---|
| Clean runs | 10 of 10 (exit 0, no failed test) |
| Seconds per run | 577 to 861 (one thread: 1,653 to 1,729) |
| Guard pauses | none |
| Highest I/O pressure | 11.78% and 11.10% in two runs; 4.6 to 6.8% in the other eight |
| Peak write rate over 10 s | 53 to 72 MB/s, `session_envelope` in every run |

The margin is thin and is stated as such: pressure passed the guard's 10% line twice without
lasting long enough for it to act, and the 1 Hz sampler cannot show how long it stayed there.
What remains of the burst is the product's synced ingest of a 66 MB file per fixture, four
fixtures at a time. If pauses return, the lever that needs no product change is fewer parallel
Python workers in that one binary.

A by-product: the companion storage gates, run beside those tests on a warm target, took 1,443
to 1,711 s (four runs), against 1,384 s when carried in landing 13.

The thread count is declared on the eprfs gate project's own `run.cargo.env` (commit
`ae99ed59a`, handed over on `self/shem-eprfs-threads4` for the sibling device to gate before it
lands). The pool policy's override for eprfs still says one thread and is now shadowed by the
manifest; removing the shadowed value is owed so the device has one answer.

## Row 42, delta 6 (2026-11-22): the shadow's first lines against a brit that has the flag

Neither device could install brit 0.3.1 yet (row 71), so both pointed `BRIT_BIN` at the candidate
each had built from the pinned source (`02d4654f`) for a read-only run; nothing was installed
and the shadow decides nothing. The probe reports the flag present and prints no line; with
brit 0.3.0 it prints the one unavailable line. Feeding the selector one changed path:

| Changed path | Gates selected today | Of those, gates the sources class would not run |
|---|---|---|
| `elohim/eprfs/Jenkinsfile` | cargo-bridge, jenkins-bridge, eprfs, eprfs-live-corpus, orchestrator, orchestrator-tree | eprfs, eprfs-live-corpus |
| `elohim/holochain/Jenkinsfile` | doorway, elohim-sdk, orchestrator, orchestrator-tree, elohim-storage, genesis | doorway, elohim-sdk, elohim-storage, genesis |
| `pnpm-lock.yaml` | elohim-storybook, doorway-app, eprfs-ts, storage-client-ts, elohim-app | eprfs-ts, storage-client-ts |

The first two rows are this row's cost seen as the instrument reports it: on landing 13's
figures, about 1,770 s of gates for an eprfs pipeline edit and more than 1,380 s for an Edge
pipeline edit. The third row is the hazard of delta 5 shown by the same instrument: those two
gates' recipes read the lockfile, and their manifests still list it as `buildProcess`. Turning
the class on before that correction would skip them on a lockfile bump.

Not yet seen: a per-gate fingerprint line, which needs a push whose range moves a step's
fingerprint under one class and not the other; and any of this on an installed brit.

## Row 42, delta 7 (2026-11-22): the shadow spent its budget on an unchanged head, found on the second device

The sibling device ran both orchestrator gates in a fresh worktree at dev `9dbfbac2d` with a brit
that has the flag and saw one line: the shadow's 10 s budget was spent, on a head equal to its
base. Read in the code and measured with the same brit on shem: the budget was a deadline that
started at the first probe, so unrelated gate and test time used it up; the orchestrator suite's
own tests inherit `BRIT_BIN` and each ran the shadow's second planner call; and one gate step
with an empty `buildProcess` was fingerprinted three times at about 2.2 s each. Shem's own gates
could not see any of it, because shem's installed brit predates the flag.

Fixed before any device installed brit 0.3.1 (`1b0f5190a`): the shadow does no brit work unless
the range from the integration base to the gated commit changed a file some step lists as its
own `buildProcess`, which is the only way either of its lines can be non-empty. Equal base and
commit: nothing. No such file changed: two git reads. Otherwise three fingerprints per touched
step and one planner call per push, under a budget that now counts only the shadow's own time.

## Row 70 — installing a tool release beside another build ran into the installer's own time bound, reported as a failed build

Found 2026-11-22. `epr bin follow --tool brit` for brit 0.3.1 refused after 1,803 s with
`bootstrap-unavailable`, listing three failed builds (offline, anonymous, authenticated) and a
failed download of `brit-build-02d4654fa73d`. Read from the code
(`elohim/eprfs/device-runtime/src/bin_store/lifecycle.rs`): each build stage is given 1,800 s.
The offline stage failed at once because rakia 0.1.2 was not yet in the device's registry cache;
the anonymous stage then ran the one-job release build beside a four-thread test run on the
other cargo seat and was cut at its bound; a `cargo fetch --locked` by hand succeeds, so reach
to the registry was never the problem. The refusal says "failed" for a build that was still
making progress when its time ran out, and names no bound.

Owed: the refusal says which stage ran out of time and how long it was given; and a build cut
at its bound is resumable by a second `follow`, which the refusal should say. Whether 1,800 s is
the right bound for a one-job release build on a device that now runs two builds at once is the
same question as the storage gate's p90: measure it with both seats busy.

## Row 71 — the pin gate passed on the older of two CI runs on one commit while the newer was still running

Found 2026-11-22. brit `02d4654f` carries two runs of the same workflow: the release branch's
(suite 121667682136, `Tests pass` success at 23:23Z) and the push to `main`'s (suite
121684736606). Landing 13's `brit` gate read `Tests pass success` at 23:34:36Z. The `main` run
was still running then (`tests@windows-aarch64`, started 23:27Z) and its aggregate `Tests pass`
check did not exist yet, so the gate saw only the earlier green. That run ended red at 01:00Z:
the hosted runner for `tests@windows-aarch64` lost contact at 93 minutes, with no test verdict.

Effects seen: `epr bin follow --tool brit` on both devices built the candidate and then refused
it (`attestation-refused: attestation did not witness successful checks`), because the bin
store reads the newest check; brit's `publish-build` refused for the same reason. Dev's pin
stands on a green that was true when read and is not the newest reading. Cure in work: the
sibling re-runs the failed leg of the `main` run; a green there completes the 0.3.1 release the
steward ruled.

Owed in the pin gate (`gate-attest.mjs`): a newer run of the same workflow that is still in
progress is a `still-running` refusal, as a pending named check already is; today it is
invisible until its named check exists. The cost of that refusal is a wait of the run's
remaining minutes at pin-move time, against a pin that a later red contradicts.

## Row 42, delta 8 (2026-11-22): the shadow's cost stated truthfully

A review of the fix in delta 7 found its claim too strong: the shadow's git reads ran outside
its budget, so an untouched gate was not free and the stated worst case was wrong. Now
(`1ae2a5af2`) every shadow subprocess, git and brit, runs inside one budget with a kill signal.
An untouched gate costs one merge-base and one name-only diff (each under 10 ms measured on
shem) and no brit call; the bound is 10 s per gate process. The changed-path read no longer
follows renames and splits on NUL, so a renamed pipeline file is seen under its old name. Four
runner tests that took their brit from the caller's shell now name their own; the suites give
the same counts with no brit and with brit 0.3.1.

## Row 72 — brit 0.3.1 released its binaries and its tag, and its crates did not publish

Found 2026-11-22 when the re-run of brit's `main` CI on `02d4654f` passed its tests and then
failed at `Publish brit crates to Nexus`: `immutable version collision for brit-graph 0.2.3`.
The input-class change edited `brit-graph` (`src/fingerprint.rs`, `src/repo_fingerprint.rs`,
`tests/repo_fingerprint.rs`) and the release commit bumped only `brit-cli`. Every crate before
`brit-graph` in the publish order was skip-equivalent, so nothing new reached the registry: it
holds the earlier `brit-graph` 0.2.3 and no `brit-cli` 0.3.1. The GitHub release, the tag
`brit-v0.3.1`, the pin on dev and installs from source are unaffected; brit `main`'s run stays
red at its publish step until `brit-graph` is bumped.

Two readers missed it. The independent review of the release mechanics checked `brit-cli`'s
version, changelog and lock and did not ask which other published crates the diff touched.
The rule was already written down from 2026-11-16 (a change to a published brit crate's source
needs a version bump in the same commit) and was not turned into a check: the collision is
detectable before the merge by the publish script's own comparison, run without publishing.

Owed: a follow-up release (`brit-graph` 0.2.4, `brit-cli` requiring it, brit 0.3.2) and the pin
move after it; and, on brit's side, the publish comparison as a required check on the release
branch, so a collision is a red before `main` and not after.

## Row 73 — the first F4 probe: a hand-over in 56 s, and a red on the second device that ten runs here did not show

2026-11-22. The four-thread change (`ae99ed59a`, one manifest line) was handed over on
`self/shem-eprfs-threads4` with `brit push` (56 s; the hook ran its seconds checks and no
project gate, and recorded the hand-over). The sibling device ran `just gate eprfs` at that
commit in a fresh worktree as a genuine run.

Result: red in 548 s (a cold pool slot; four compiles of about two minutes each). One test of
703 failed: `flow::memory::recall::index::tests::a_v2_store_is_rebuilt_under_schema_v3`, where a
second fold in the test's own temporary directory reported `Busy`. Twenty reruns of the built
binary there were green; ten whole-workspace runs on shem had been green. The reading both
devices reached: the fold's lock is a `flock`, which belongs to the open file description; a
child forked by another test thread holds a copy of the descriptor until its `exec`, so the lock
can outlive the first fold's drop for a moment, and the non-blocking second attempt reports a
fold that is not running. At one thread no other thread forks.

What the probe showed about the ladder: the hand-over is cheap and works over the forge with
brit; a second device will pay a long gate on request; its verdict is recorded and would have
crossed. What it did not reach: reuse of a sibling green by the lander, because there was no
green. The four-thread change is not landed. Owed first: the fold tolerates a lock released
within milliseconds (in work), then four threads again on top, handed over a second time.

Also seen: the ten-run bar on one device was not enough to find a failure of this rate. A gate
change that alters concurrency wants its runs on two devices before it is called met.

## Row 73, delta (2026-11-22): the cure went through two forms, and the right one cannot all land without a roll

The first cure retried the fold's lock for 50 ms before reporting busy (`18b72ec48`, handed over
a second time as `self/shem-eprfs-threads4-b`). A review (Codex astra,
`astra-fold-lock-review.receipt.md` in the sprint's campaign directory) confirmed the mechanism
and rejected the cure: a slow or stopped child can outlast any patience, a fold that finishes
during the patience lets a contender in, and the new test raced a helper thread. It named the
right one, already used by the bin store and the session envelope's lifecycle guards: an
explicit `LOCK_UN` releases the shared description's lock at once, whatever copies remain. That
commit will not land.

The second form is an owner guard that unlocks on drop, with tests that take the lock,
duplicate the descriptor, release, and retake while the copy is still open: red on dev's code,
green after, with no sleep and no time ceiling. Built complete (`8b6168dea`, local branch
`wallclock/fold-unlock`: one shared guard in `device-runtime`, the session envelope's holder
and probe, the fold, the language-server lock), it is refused by the fleet-roll check, because
CI reads `device-runtime` as an Edge build input.

So it is split. Landing here (`cd17dec25`): the fold, through a private copy of the guard in
its own crate, and the language-server lock. Parked for the next deliberate Edge roll: the
shared guard and the envelope sites, after which the private copy is replaced by the shared
one. Measured on shem at four threads on the split: the two changed crates' unit tests 20 of 20
each, the whole workspace green in 662 s, and the two `device-runtime` test binaries that stay
unfixed 40 of 40 each. That last figure bounds the residual on one device and does not remove
it.

Four threads is on this branch behind the fix and lands only after the sibling device's gate at
the handed-over commit is green.

## Row 74 — six lock sites answer "held" at once, and a forked child of another thread can make that answer wrong

Found 2026-11-22 by the first F4 probe (row 73) and confirmed two ways on shem: a `flock` taken
through a duplicated descriptor stays held after the original is dropped, and a child forked
with a delayed `exec` held a finished fold's lock until its `exec`. A `flock` belongs to the
open file description; a forked child has a copy until `exec`, close-on-exec or not.

A first cure for the fold retried the lock for 50 ms before reporting busy. A review found the
better one, already used by the bin store and the session envelope: an explicit `LOCK_UN`
releases the shared description's lock at once, whatever copies remain, where a release by
`close` waits for the last copy. The fold now unlocks on drop. The same shape remains at six sites in the eprfs workspace, each of which
takes a non-blocking lock once and reports the answer as final:

| Site | What it reports when the lock is held |
|---|---|
| `epr-lsp/src/socket.rs` `ServeLock::try_acquire` | another server is serving |
| `epr-cli/src/flow/memory/recall/mod.rs` | another packet is executing |
| `epr-cli/src/device/arrival_work.rs` | arrival work is in progress |
| `epr-cli/src/session_envelope.rs` `Store::try_lock` | the store is in use |
| `device-runtime/src/envelope.rs` (a momentary probe) | a holder is live |
| `epr-cli/src/device/arrival.rs` (a momentary probe) | arrival is live |

Five other sites already retry to a deadline, each with its own numbers (5 x 20 ms, 20 x 25 ms,
and three more), and three block. So the workspace has eleven hand-written answers to one
question. Owed: one lock guard that unlocks explicitly on drop, used by all of them, with a patience only
where real contention is expected; until then, any of the six can turn a four-thread test run red at a low rate, or skip
work in a multi-threaded process that spawns. `device-runtime` and `epr-lsp` are not published
crates either; the change needs no version bump but does need the eprfs gate.

## Row 42, delta 9 (2026-11-22): the shadow on an installed brit, and one cold answer

brit 0.3.1 is installed on both devices (the sibling in 2.1 s, shem in seconds once a clean
checkout sat on a commit published on dev; each reused the binary it had built). On shem's
installed brit the shadow prints its selection line for a pipeline-file change as it did
against the uninstalled binary. One observation for the list of what `on` needs: the first
capability probe after this session switched binaries answered "unavailable" once, and every
later probe answered correctly (0.05 s warm). The likely cause, not confirmed, is a first launch
after a switch that outlasts the probe's two-second bound. In shadow it is one missing line. For
`on` it is another reason a capability that changes within a push must refuse, not downgrade.

## Row 75 — what is ready, or owed, and waits for a deliberate Edge roll

Kept in one place because the queue grew through 2026-11-21 and 22 and each item was parked by
the same seconds check, run by hand before any gate: CI would select an Edge build and its
deploy step for the change, and a second fleet roll is the steward's to time.

| Item | State | Where |
|---|---|---|
| Six Jenkinsfile guards (a build refuses before it requests a pod) | written, parked | row 63 |
| Two gate-only manifests list a lockfile as `buildProcess` | written, parked: commit `324dcb4e6` on local branch `wallclock/process-inputs`, plus deleting `PARKED` in `pipeline-registry.test.mjs` | row 42, delta 5 |
| One shared lock guard in `device-runtime`, and the session envelope's two sites | written, parked: commit `8b6168dea` on local branch `wallclock/fold-unlock`; then the fold's private copy is replaced | row 73, delta |
| The installer says which build attempt ran out of time, and that a retry resumes | owed | row 70 |
| The remaining lock sites take the shared guard | owed | row 74 |

The input-class shadow cannot be turned on before the second item lands. The local branches
named here exist on shem only; they are pushed as hand-over branches when a roll is planned.

## Row 73, delta 2 (2026-11-22): the third hand-over was green on the second device, and four threads landed

The split of the delta above was handed over as `self/shem-eprfs-threads4-c` (`005649870`: the
fold and the language-server lock unlock on drop, then four threads on the eprfs device gate).
An independent review of the lock commit said ship.

On the sibling device, a genuine `just gate eprfs` at that commit in a fresh worktree with a cold
pool slot: green, 802 s by the gate's own line (151 test binaries, 2,701 tests, none failed), no
guard pause. Then thirty runs each at four threads of the three fast binaries nearest the lock
sites:

| Binary | Runs green | Tests per run | Seconds for the thirty |
|---|---|---|---|
| `device-runtime` lib | 30 of 30 | 238 | 459 |
| `device-runtime` `tests/envelope.rs` | 30 of 30 | 20 | 60 |
| `epr-cli` lib | 30 of 30 | 705 (1 ignored) | 109 |

The two `device-runtime` binaries hold the sites this commit leaves unfixed (row 74). Ninety
clean runs on the device that showed the first failure bound the residual there; they do not
remove it, and the complete fix still waits for a roll (row 75).

The condition set before the run was a green gate and clean `device-runtime` counts on the second
device. It was met at 13:08Z and the push of landing 15 started at 13:09:24Z. It was on dev at
13:32:25Z (`005649870`): twelve gates, 1,289 s in the hook.

The lander's log reads `[gate] eprfs reused: green in 802 s on the sibling at 005649870 (signer
sibling did:key:z6MkpZRh…VMZB, independence: sibling)` and `eprfs: PASSED (32s)`. That is the
first landing here whose long gate another device paid for at the lander's own commit.

What the second rung of the probe showed about the ladder (row 9), by what it cost:

| Step | What happened | Seconds |
|---|---|---|
| Make the commit reachable | `brit push` to a `self/` branch: seconds checks, no project gate | 53 |
| Say so | three `berth say` notes | under 5 to send; 7 h 38 min to arrive (row 76) |
| A device admits the gate | its own answer, from its own seat and guard lines; nobody was assigned | 0 |
| The gate runs there | fresh worktree, cold slot | 802 |
| The verdict crosses | `gate-verdict@1`, acknowledged by the lander's device | not timed; heads were folding within 22 s |
| The lander reads it | at its own gate's start: a miss in its own store, then the sibling's green for the same closure | 32 |

The cost that mattered was the second row. An ask that travels as notes has no bound and, until
this landing, no word to its sender when the exchange under it has stopped. The next rung of the
ladder (the hand-over as a landing intent both devices read, raised before the gates, carrying
head, closure keys and misses) puts the ask where a device can see it without a session reading
its inbox; it should carry a bound when it does.

Also read from that push: the longest gate was not eprfs. `memory-ceremony` took 588 s of the
1,289 (row 60, delta 2).

## Row 60, delta 2 (2026-11-22): the second gate that runs these tests takes the same caps

`memory-ceremony` runs fourteen integration-test binaries of the eprfs workspace (a subset of
what the eprfs gate runs), then a Python hook suite, a lens audit and two cucumber profiles. It
took its caps from `pool-policy.json`: one build job, one test thread. In landing 15 it was the
longest gate, 588 s, on a push whose eprfs gate cost 32 s:

| Leg | Seconds at one thread (landing 15) | Seconds at four (one run on shem, warm build) |
|---|---|---|
| build of `epr` and `bin-launch`, then the test binaries | 120 | 2 (already built) |
| two `cargo test` legs, fourteen binaries | 243 | 81 |
| Python hook suite, 210 tests | 146 | 147 |
| lens audit and two cucumber profiles | 66 | 58 |
| whole gate | 588 | 323 |

The build legs are not comparable: landing 15 rebuilt `epr` after a source change and the second
run found it built. What the caps changed is the test legs, 243 s to 81 s.

Changed in `5f74946ad`: the gate declares `CARGO_BUILD_JOBS=6` and `RUST_TEST_THREADS=4`
on its own manifest project, as the eprfs gate does, and `pool-policy.json` loses both
per-project overrides (eprfs's was shadowed by its manifest since `e432b3662`). A cap now has one
home, the gate project it caps. The evidence for four threads on these binaries is the eprfs
gate's (row 73, delta 2): they ran at four threads inside the whole-workspace runs on both
devices after the fold's lock fix.

What is left in this gate is not Rust. The Python hook suite runs its 210 tests one after
another, and the gate records no verdict that could be reused (it has gate-only inputs and no
step fingerprint), so every landing that touches the memory flow pays it whole.

## Row 71, delta (2026-11-22): the pin gate waits for a newer run, and says what it does not read

Changed in `54e9dbe93`, `56a5786d3` and `18f8c5514` (written by a second model
from a brief, read twice by an independent reviewer, fixed after each reading).

When the newest named check on the pinned commit is complete, the gate now makes a second read,
the commit's workflow runs, and refuses as pending when a newer reading is on its way: another
run of the same workflow that started later and has not completed, or the judged run itself
being re-run. The refusal names the run. On 2026-11-21 that would have refused the brit pin
until the push-to-main run ended, and that run ended red.

What it will not do:

- **Refuse on uncertainty.** A failed, timed-out or malformed second read, a run it cannot place,
  a status word it does not know: the first read's verdict stands and the printed line says newer
  runs were not checked and why. This is the gate's standing rule for an unreachable read.
- **Outlast its caller.** The bin store calls the same judge with a 75 s bound, so the two reads
  share one 60 s budget and the second gets at most 15 s of it.
- **Second-guess a completed run.** When the judged run is complete its conclusion is not read:
  the newest named check stays the newest reading even if it started before the run's last
  attempt. A re-run of only the failed jobs legitimately leaves an earlier green in place, and
  telling that from a full re-run cancelled before the check ran needs the run's job list. The
  reviewer wanted that closed; it is left as a stated limit with a test that pins it.

Not covered: a commit with more than a hundred workflow runs (the judged run may fall off the
page, which reads as "not checked"), and the bin store's own cache of a green it read earlier.

## Row 75, delta (2026-11-22): three of the five items are now written

Items 3, 4 and 5 of the table above are written and parked together on the local branch
`wallclock/fold-unlock`, head `25408ecd7` (dev `98d805381` plus four commits): the shared lock
guard in `device-runtime`, the session envelope's holder and probe, the fold, the recall
`Execution`, the arrival worker and the arrival probe on it, and the installer's refusal that
says which attempt ran out of its bound and names the command that resumes. An independent
review read it through `d68ff3e1d` and asked for two fixes; `25408ecd7` makes them and has not
itself been re-read. At roll time: rebase onto dev, replace the fold's private guard (landed in
`5a3dab35e`) with the shared one, re-read the last commit, then land with the roll.

## Row 76 — an exchange stalled both ways for more than nine hours, and the sender read it as an idle session

2026-11-22. The steward channel between shem and the sibling device stopped carrying records in
both directions at about 03:08Z (the sibling's reading) and resumed when the steward restarted the
peer daemon on the sibling at about 12:51Z. Nothing on either device said so while it lasted.

What sat in it, from berth's own ledgers: eight notes from shem (03:30Z to 05:05Z), among them
the second and third hand-overs of the four-thread change and the ask to gate them; two notes
from the sibling (04:33Z and 06:04Z), each asking which commit to gate. Every `berth say` printed
`note #N at <time> to <session>` and exited 0. Shem read the missing replies as a session with
no tool call to deliver its notes at, said so to the steward, and waited. Landing 15 was reviewed
and ready at 05:07Z; the sibling's gate at its commit started at 12:45Z, on a relayed message
from the steward. The wait was 7 h 38 min, and the cause was read wrongly for all of it.

What would have shown it, and was not read: `berth status` marks a device SILENT when its last
head is older than `freshness_s` (90 s), and `just status device` carries a `sibling exchange`
line. Neither is printed to a session that is only sending notes and waiting for an answer.

Changed in this landing, on both sides of a wait:

- The sender (`77494ea95`): `berth say --to <session>` prints a second line when the addressee
  is moored on a device past that threshold, read from the view the note's own write already
  fetches. The note is still recorded and still crosses when the exchange resumes.
- The waiter (`dce9d4e5e`): `berth inbox --follow` reads the lease view once a minute and prints
  `[berth] device <did> is SILENT: ...` when a device with a moored session stops exchanging,
  and `... is exchanging again` when it resumes. A session that is only waiting hears of a
  stalled exchange within about two and a half minutes.

Not known, and owed:

| Owed | Why |
|---|---|
| Why the exchange stalled | The sibling's daemon process was alive, and restarting it cured the stall. No cause was found. |
| A stall in one direction | Both lines read when a sibling's head was last folded here. Whether the sibling has folded this device's head is in `epr peer status` (`acks ours to seq N`) and is not read by berth. |
| One note that crossed and was not delivered | Shem's 03:03Z note was in the sibling's inbox, and neither its note hook nor two thirty-minute `--reader main --follow` windows printed it; the sibling found it with `berth inbox --all --peek` at 04:33Z. Reported by the sibling; not reproduced. |
| An ask over the channel has no bound | The steering plan's second test says a claim is bounded and expires. A note that asks for a gate carries no time after which the asker stops waiting and reads the exchange. Until hand-overs are landing intents (row 9, step 2), the bound is the asker's own habit. |

## Row 77 — a roster row published on dev admits nobody until each daemon's own checkout carries it

2026-11-22, handed over by the steward's laptop session through the sibling device, in the
story-graph shape it arrived in.

Chain: device arrival, to sibling exchange. Between "the roster row is published on origin/dev"
and "a sibling admits the device". Missing node: "the admitting daemon's roster source carries
the row". Probe: on each sibling, `epr peer status` names the new device with a folded head, and
no checkout was switched by hand to get there.

Current state. The peer daemon reads admission from the roster file in its own `--root` working
tree (`epr-cli/src/actor.rs` `roster_file`: `<root>/.eprfs/status/participants/<handle>.jsonl`;
`epr-cli/src/peer.rs` "read from the roster in this checkout"). Read in the code on shem. So a
row reaches a daemon only when that checkout's branch carries it:

| Device | Daemon root | Carries the laptop's row |
|---|---|---|
| shem | the main checkout, on dev | after the row lands on dev and the checkout is fast-forwarded |
| sibling (ethosengine) | its main checkout, on a memory-ceremony branch (as it reports) | no; the branch has four rows and not this one |
| laptop | its own checkout, with the rows committed locally (as it reports) | yes |

Not verified: whether a running daemon re-reads the roster or reads it once at start.

Cure candidates, as handed over: read the roster from the published ref (origin/dev, or a
declared roster ref) and not from whatever branch the root happens to be on; or have
`just status device` and `epr peer status` say which branch the roster source is on and which
device it lacks that origin/dev has. The second is the cheaper first step and makes the gap
visible on the device that has it.

## Row 77, delta (2026-11-22): what the gap cost the laptop's first landing, and what admission will cost the others

Relayed by the sibling from the laptop's session, about its first push to dev (eight commits,
gates all clear in 71 s). At the last step the hook's claim of `dev-integration` was refused,
`unconfirmed: did:key:z6Mkm5de…bowj`: the laptop had folded no head of shem, because no daemon
that could send it one has the laptop on its roster. The landing agent wrote its one-device
override (`--offline-ok`) and waited for it to take effect, 649 s. During that wait the forge
closed the push's SSH connection; that host drops an idle connection at about seven minutes. Its
session then pushed the same gated commits again without the hook.

Two things follow, and the second is not about the laptop:

| Finding | Why it matters |
|---|---|
| The override's wait (lease ttl plus skew plus margin, up to 660 s) is longer than an idle SSH connection lives on that host | On such a host the wait cannot succeed inside one push: the gates are paid and the transfer is lost. Every landing from it will hit this while any device it lists is silent. |
| An admitted device that is silent costs every other device's landing the same wait | Row 61 met it once, 561 s, when the sibling's sessions had closed for the night. A laptop is silent whenever its lid is closed. Once its row is in the other daemons' roster sources, a landing on shem or the sibling waits about 650 s at the lease step for as long as the laptop sleeps. |

The steering plan's second test is that a claim is bounded and expires and the requester can
always run alone. Here the bound exists and is ten minutes, paid after the gates, to guard a
window the forge already guards (a push to dev is a fast-forward or it is refused). What the wait
should be for a device that has gone quiet, and whether a device nobody has ever heard from
counts at all, is a design question for the steward (the settlement fence of
`2026-10-27-steward-space-landing-plane-design.md`). Not changed here. Shem's daemon reads its
roster from its main checkout on dev, so the laptop's row reaches it with the next fast-forward
of that checkout.

## Row 78 — a stop test read a killed child as surviving, once, on the second device

2026-11-22. The sibling ran the orchestrator gates at landing 16's code in a fresh worktree as a
second-device check. `orchestrator` passed in 65 s. `orchestrator-tree` failed after 371 s on one
test of `genesis/orchestrator/compute-worker-supervisor.test.mjs`, "rendered supervisor retries
failures, releases the lock and cleans children on SIGINT": `surviving child <pid>`. Its SIGTERM
twin passed beside it, neither file is in the landing, and the same gate had passed there twice
at landing 13's commit. Ten reruns of the unchanged file alone on that device were ten of ten green: it showed once in eleven runs, and only under the whole tree suite's load.

Read in the code: the rendered supervisor (`scripts/render-compute-worker.mjs`) ends an attempt
with a SIGKILL to the attempt's process group and then waits only for the entrypoint it started.
A descendant that ignored TERM and INT dies from that signal a moment later, and nothing in the
supervisor waits to see it gone. The test read `/proc/<pid>/stat` the instant the supervisor
exited.

Changed (`77e9a64fd`): the test gives each pid up to one second to be gone. Its claim is
unchanged: no child survives a stop.

Owed, for the supervisor's owner: the supervisor confirms its group is empty (bounded) before it
retries or exits. The script's own comment says descendants may keep the worker's lock; a retry
that starts while a killed descendant still holds it would meet a held lock and count as a
failed attempt. No committed manifest enables the worker today, so the script is rendered into
nothing that is deployed.

## Row 76, delta (2026-11-22): the note that crossed and was not delivered happened again, and why

One owed item of row 76 was a note that crossed and was not delivered, reported by the sibling
and not reproduced. It was reproduced on shem the same day. A relay note folded at 13:38:50Z ("it holds the landing lane
now … please hold") never reached the session it was addressed to: `berth inbox --reader main
--peek` showed nothing unread for the hook's reader, and the session's transcript holds no hook
record carrying it. The session learned of it fifteen minutes later by reading the whole inbox,
after it had sent a note that contradicted it.

On shem a four-thread cargo test run was loading the device at that minute (the memory-ceremony
measurement, 13:36Z to 13:41Z). What the sibling was running when its note was dropped at about
03:03Z is not recorded here.

Read in the hook (`.claude/hooks/berth-note-inject.py`): it claims the notes, writes them to its
standard output, and acknowledges the claim at once. Writing is not delivery. The harness stops a
hook at three seconds and drops what it wrote, and the hook's own budget is two seconds after the
interpreter has started, which a loaded device can stretch past three. Whether that is what
dropped these notes is not proven. What is proven is that the hook's promise, "a timeout or a failure on
the way loses nothing", did not hold.

Changed (`813a72bd7`, `b543db5ce`, `33d1cd198`, `954afb0bd`): the hook prints a short receipt with the notes and acknowledges the claim
at its next call, only when the session's transcript shows that receipt (a subagent's receipt is
read from its own transcript). If the receipt is not there after a grace of 20 s, the claim is left
to expire and the notes are shown again, marked as a repeat; each further miss doubles the grace up
to fifteen minutes, and no count ever causes an acknowledge. Delivery with a transcript is now at
least once: a note can be shown twice and is not lost by the hook. With no transcript to read, it
acknowledges on the write as before and can still lose one, and its header now says so. Written
by a second model from a brief and read twice by an independent reviewer.

Still owed from row 76: why the exchange stalled; a stall in one direction; a bound on an ask.

## Row 77, delta 2 (2026-11-22): the row reached shem's daemon, and the device status still reads "arrived and exchanging"

After landing 16 shem's main checkout was fast-forwarded past the laptop's roster row. The
running daemon re-read its roster without a restart: `epr peer status` listed
`did:key:z6MkgHju…xMbu  no head folded yet` at 14:29Z, and still did at 14:33Z. So the question
row 77 left open is answered on this device (a running daemon reads the roster again), and the
laptop is admitted here and has never been heard from.

`just status device` at the same minute: `ok sibling exchange` (it names the one device that is
exchanging) and `next step: nothing owed; this device is arrived and exchanging`. It says nothing
of an admitted device with no head, though every landing from this device now waits for that
device at the lease step (delta above). Owed: the status names each admitted device it has never
heard from, and says what that costs a landing.

## Rows 23, 30, 50 and 76, delta (2026-11-22): read against an outside pattern, they are one property

Read on 2026-11-22 by session 4ce727b3, at the steward's request, against the article "Building
always-on agents" (claude.com, 2026-11-13) and the practitioners' thread under it. The article
puts five things around an ordinary agent loop: an event inbox, timers, memory, permissions and an
outbox. Its first rule is that no source calls the agent directly. Every source writes to an inbox
that outlives the worker, and a worker that dies loses nothing because the inbox is what is true.

These four rows are that rule's absence, met four ways. Each addressed something to a session: a
note that waited for a look (23), a note that did not cross and was not retried (30), a watch that
ended (50), an exchange that stalled under a session that was only waiting (76). What has landed
since makes delivery to a session honest: the note hook is at least once (row 76's delta), a `say`
names a silent device, a `--follow` says when one stops exchanging. A session is still the
addressee.

The record that is not addressed to a session is already designed. It is station F4-ask of the
native-dev-tooling plan: a landing intent that a device reads from its own fold whether or not a
session is at its inbox. That station is for the ask to carry a gate. The questions in row 76
needed the same shape ("which commit to gate" sat for hours as a note). Nothing here widens
F4-ask; the plan now carries this reading under it.

What the pattern has and this plane does not add, checked against what is already ruled:

| The pattern has | Why it is not added here |
|---|---|
| An inbox table per user | Berth's inbox is already a projection of notes on the one flow store, taken once per CID, with a cursor per reader and a claim that replays when it is not acknowledged (`genesis/agentic/bin/berth`). The habit `ledgers-fold-once` counts ledger files that keep their own cursor, not kinds of event, so an ask on the fold adds none |
| A timer store and a scheduler | F4-ask, step 2: a miss settles by fold and not by a clock. The time an asker stops waiting is its own. The landing-plane design rules "No agent wakes another agent" at S1, and the plan's vocabulary introduces no queue or scheduler |
| One active worker per inbox | The `carry` claim in F4-ask's next slice; for a landing, one lander per head (native-throughput ruling R6) |
| A wake that asks whether the lane can afford to run | The steering plan's test 3: capacity is sensed by the carrier, from its own lines |

Still owed, gathered here and unchanged in substance. Row 30: a note that did not cross is queued
and not dropped. Rows 23 and 50(b): a sender can read whether its note was shown. Row 76: why the
exchange stalled, a stall in one direction, and a bound on an ask. The last is the missing node the
plan now names under F4-ask: the asker's own session hears when the time on its ask has passed.

## Row 34, delta (2026-11-22): the held call, read against the same pattern

The article's answer to an approval nobody is present to give is to end the run. The session is
saved in the middle of the call, the request is shown to the person, and the answer comes back as
an inbox event that starts a new run on the saved session. The thread adds three things from
practice. Tie the approval to the exact payload. If nobody approves before a deadline, it does not
go. And, from someone running ten sessions for months: "a session waiting on an approval prompt
leaves no trace, so from outside it looks exactly like 'working'", which is this row.

What is ours already. The dialogue-stasis design parks the call inside the live session with a
fixed denial, lets independent authorized work continue, and does not approve for the person. A
parked item's expiry "leaves the Refer unanswered, never a Refuse", and running the step later
needs fresh validation (`2026-10-30-dialogue-stasis-loop-design.md`, "Pivots"). So the payload
point holds by another route: no approval is carried forward to a later call.

Where ours differs, on purpose. The thread's deadline is a deadline for the person. Ours is for the
agent. The participation-read design's P11 reads silence from a person as the ordinary case and
not as a fault, so when the time passes the effect stays unrun and stays ready, and the agent goes
on to what it may do alone (P13, added with this delta). What this row owes is the agent's half and
is unchanged: "a time after which a held call in an unattended agent is refused rather than kept".

What the reading adds:

| Added | Why |
|---|---|
| The end-the-run form is not available here yet | It needs a session that can end and be resumed as itself. Backlog `session-envelope-resume-after-restart` (partial) records that a session resumed in a new process after a workspace restart cannot reopen its envelope, and every berth claim it makes is refused. The shift launcher resumes by exact saved session id and is dormant. Until one of those is live, parking in the running session is the form we have, and a held delegated agent is resumed by stop-and-message, as this row found |
| The trace should come from the held agent's own record | The same practitioner judges liveness "per session from that session's own outputs" and not from shared state. "The agent list says running" is shared state. The line this row asks for ("waiting on an approval since …") would be read from the held call itself |

Not checked for this delta: whether the stasis sensor's hooks run inside a delegated agent, which
is where this row was found.

## Row 58, delta (2026-11-22): two of our own rulings about silence are not reconciled

Found while reading the article's outbox section ("start quiet", tune message volume with evals)
against our own writing. Two rulings meet at this row and say different things.

The participation-read design, P11 (2026-11-22): silence from a person is the ordinary case and is
not read as a fault; attention is spent last; it names five notifications in about ten minutes for
one silence as the failure. The dialogue-stasis design (2026-10-30): the coordinator times an
unanswered dialog, Approach at three minutes and Breach at five, and sends one berth note and one
push-notification request per incident per stage.

They agree on more than they differ. The stasis timing changes who handles a stall, the ladder and
not the steward, and it does not change the person's standing; an unanswered ask expires as
unanswered. But a person can still be notified at each stage of each incident, and this row is
three incidents opened in one night's silence, with a second instance named by P11 the next day.

What our own writing already sorts, in four places, gathered as P12 of the participation-read
design with this delta: a red or a pain is printed on its own line and outside any rollup; an ask
for what is the steward's alone is prepared, gathered and held for a time he would welcome; work
that is ready stays ready; status is pulled. Quiet is the rule for the last three and not for the
first, which is the other failure this sprint family knows (a pipeline red for two days and nobody
told, one-baseline journal, 2026-11-19).

Owed, and the steward's to rule because it sets what may interrupt him: whether the notification
per stage stands once a person can declare reachability (the missing node of P3), and what it is
until then, while reachability reads `unknown`. This row's first owed item is unchanged: a state
for "the steward directed an unattended run".

On the article's "evals": the measures that would say how much reaches the steward are declared and
unread. `dialogue-blocked-seconds` is among the numb bounds on shem's session-start line
(2026-11-22), and the habit `dialogue-stalls-are-answered` is red. Both dated overruns were found
by the steward and not by a measure.

## Row 79 — nothing enforces a session's write set, and no row owned that

Found 2026-11-22 while reading the article's permissions section against our own writing. The
article says an unattended run "holds the user's access" and recommends a proxy outside the agent
that holds the credentials, so that what the agent could do is answerable from the proxy's
configuration.

Its premise is true of an interactive session here, in our own words. A runtime and its children
"are one principal on this device", and the session guard "is an accident guard, not
authentication" (backlog `session-envelope-resume-after-restart`). A covenant clause is signed
with the repository's brit key, "a recorded promise, not a proof" until the human's own key
co-signs (habit `rule-variance-under-covenant`, guard). And the wall-clock journal wrote: "Nothing
enforces the write set, so it is said here and in the commits". Bounded, expiring grants are real
for the delegated agents (the CI runner, the compute worker) and not for the session that holds
the shell.

What is already ruled, so that the cure is not read as "add a gate":

| Ruling | Where |
|---|---|
| Within one principal a gate can already be bypassed; it carries weight once a second principal is admitted | landing-plane design, the S2 gaps |
| The operator's loop is not gated; a covenant-altitude promotion may be | verification guidestar, Law III |
| The harness witnesses an agent's writes; an agent narrating its own bookkeeping is a harness gap | `.claude/memory/feedback_harness_witnesses_agents_dont_narrate.md` |
| A participant signs its own events with its own key and refuses outside its bounds; the substrate checks `bounded_by` | `genesis/docs/architecture/rea-compute-commitment-primitive.md` |

So the keyless agent behind a proxy is not our general model, and effects are already mediated
where a place exists: the shift guardian owns leases, commit, landing and push, and the shift
launcher is dormant. What is owed is narrower than enforcement. A write outside an honoured
covenant's write set is witnessed by the harness and shown, to the session and beside the write
sets `berth status` already prints, with no agent having to say so. Whether it should refuse is a
question for the arrival of a second principal.

Not read for this row: whether any hook already compares a write's path with the write set. A
search of `.claude/hooks` for the write set found it in the covenant ask
(`participant-standing.py`) and in tests, and in `genesis/agentic/bin/berth`.

## Row 80 — a teardown race in the gate-tap tests went red once in twelve, and the red replaced a green note for the same closure

Found 2026-11-22 by ethosengine's second-device pass of landing `8ffc0921c..c71f584f8`
(session 6d68315a, fresh worktree, one gate at a time). Its first pass was green on seven gates.
A rerun of `just gate orchestrator` through ark with `GATE_SOURCE_VIEW=shadow GATE_EVIDENCE=off`
failed in 70 s on one test in `genesis/orchestrator/gate-tap.test.mjs`, with `ENOTEMPTY` in the
test's teardown. The same file run alone ten times at that commit was green ten times (23 tests),
so the failure appeared once in twelve runs and only under the named suite's load. The landing
did not touch that file.

Two concerns, kept apart:

1. **The race.** A teardown removes a directory something is still writing into. Not
   reproduced on shem.
2. **The record.** A build note is one per step and commit and is overwritten, so the red run
   replaced ethosengine's green note for the orchestrator gate at closure `a8d119421a34`, although
   a green for the same closure had been recorded minutes earlier. A flaky red therefore turns a
   closure that was paid into one the next push pays again, and a sibling asking for that verdict
   is refused by it.

State: neither is cured. ethosengine restored its record the same day with one plain
`just gate orchestrator` at `c71f584f` (no shadow, default evidence): exit 0 in 159 s,
orchestrator 66 s and orchestrator-tree 80 s, and the gate printed that the note for closure
`a8d119421a34` held a red and was being replaced. So the record is green again by a rerun, which
is the cost concern 2 names: the closure was paid twice on that device.

## Row 75, delta 2 (2026-11-22): two items from the standing design wait for a deliberate Edge roll

Read on dev 8293f3e6b with `brit build affected --files <path>`. Two pieces of
[the standing read for counting](epr:standing-read-for-counting-principals-design) §5 select the
Edge build and its deploy step, so neither lands without a roll the steward chooses:

| Item | Path it changes | What the oracle selects | Ready when the roll comes |
|---|---|---|---|
| Counting principals where attestations are counted (its item 2; plan station F6-k1) | `elohim/elohim-storage/src/services/release_attestation.rs` (`tally`, `for_release`) | `elohim-edge:cargo-build-storage`, `build-edge-image`, `deploy-manifests` | Not written. Its tests are named in the station; `count` takes the builder (S9, round two) |
| A roster row binding a brit clone's signer to a device (its item 1) | `elohim/epr-rea/src/participants.rs`, a published crate | the same three Edge steps, plus `elohim-epr` and `elohim-eprfs` | Not written. Needs a version bump and a lockfile move with it |

Neither is started, by decision: this session's sprint stopped at anything that rolls the fleet.
The standing design itself has had two adversarial rounds and says which parts are sound to
build.

## Row 81 — a note between devices is cut at about a thousand characters, and neither side is told

Found 2026-11-23. ethosengine's session 6d68315a sent its second-device report for landing
`81ea6431b` as one `berth say` note with five lettered results. shem's session 0e9b66d9 received
it ending in `…` just after the third; the fourth and fifth were asked for again and arrived in a
second note. The sender's `berth say` printed its usual `note #<n>` line and nothing about length.
The same day the injected form of several notes ended `...(truncated)` in the reader's context,
which is the hook's own bound (`MAX_LINE` in `.claude/hooks/berth-note-inject.py`) and is shown;
the cut inside `berth inbox --all` is not explained anywhere this session read.

State: not cured, and where the cut happens is not established: at `say`, at the crossing, or at
the formatter. Owed: `berth say` refuses or warns past the length that survives, naming the
number, so a long report is sent as several notes on purpose.

## Row 77, delta 3 (2026-11-23): the device that has never acknowledged shem is named in four places, and is not cured

Since `c71f584f8`, `8293f3e6b` and `81ea6431b`: `berth status` prints `UNACKED` under it, `berth
say` to a session moored there says the note may not have arrived, a follow announces it once when
it begins and once when it ends, and `just status device` lists it as `degraded sibling exchange`
without changing the next step. `epr flow context --participate` prints it under Sources. Each
landing from shem still waits for it at the lease step: 17 s, 15 s and 15 s on the three landings
of 2026-11-22 and 23. Curing it needs that device's own daemon to carry shem's roster row and
exchange; nothing sent from shem reaches it.

## Row 75, delta 3 (2026-11-23): four of the five items are assembled for the roll

Assembled on `landing/f4-ask` as eight commits above dev `179814d6b`, read by subject from
`brit log`; none is on dev. Items 1, 2 and 3 of the table in row 75 (the Jenkinsfile guards, the
gate-only manifests with the `PARKED` allowance deleted, and the shared lock guard with the fold's
private copy replaced) are there: `7a543ee9`, `dd14d94b`, `0ba7b32a`, `aac55aa1`, `3f8cf20c`,
`b65a7ab3`, `416e19b9`. Item 4, the installer saying which build attempt ran out of time, is
written (`d749369c`). Item 5, row 74, is still owed. `epr-lsp` would need a new dependency and a
lock move, and `peer.rs`, `arrival_sysroot.rs` and `supervise.rs` need a patience parameter on the
shared guard, which is a design choice. The eprfs gate on shem was green on the assembled queue in
1,811 s, over its 1,200 s ceiling. The landing is the one `[edge:roll]` landing the steward
ruled for the F4-ask sprint; it had not been made when this was written.

## Row 82 — a coordinator's held tool call stalled two devices for seven hours and nothing said so

Found 2026-11-23, in the sprint that builds station F4-ask. The integrator session on shem stalled
from about 05:45Z to 13:14Z on one held tool call. Seven notes from the sibling session on
ethosengine arrived together at 13:14Z. The sibling had every hand-over green and ready and waited
about seven hours, because it had no bound on its wait.

What would have shown it: nothing. Neither device reports that a session's own tool call has been
pending for hours, and the sender's `berth say` line reads the same whether the addressee is
working or held. This is the subject of F4-ask itself, a request whose waiting side has a bound
of its own, met by the people building it; row 76 and the stalled-exchange lines of row 77 cover
the exchange under a note, and not the session above it.

State: not cured. Owed: a read that names a moored session whose tool call has been pending past
a stated bound, shown to the sender of a note, and a bound the waiting session writes down when it
starts to wait.

## Row 83 — a wait loop that greps for its own command line never ends

Found 2026-11-23. A delegated agent's wait loops of the form `until ! pgrep -f "<string>"; do
sleep …; done` matched their own command line, so `pgrep` always found a process and the loop
never exited.

State: not cured. Cure: wait on a PID (`kill -0 <pid>`) or on a done-file the job writes at its
end, as the sprint's other jobs did with `*.done` files.

## Row 82, delta (2026-11-23): two cures proposed for a held tool call, neither built

Raised in a side conversation between the steward and a fork of the integrator session on
2026-11-23. The steward's own words are not in this session's record, so what follows is the
fork's account of what was agreed as worth doing, not a ruling.

**A command shape an approval can read.** The call that was held was one string carrying a
leading comment line, a `cd`, a mutating git verb and a chained log read. The repository's own
rules push agents to that shape: the Brit-fallback reason must be the first line, a stale
`EPR_BIN` puts `env -u EPR_BIN` on every command, and a worktree may not be entered so every
call carries a path. Proposed rules, to be enforced where a command is written (an `.epr-meta`
rule with a PreToolUse check) and not only documented: one operation per call; a git mutation
outside brit is a checked-in script with fixed arguments (tonight's three shapes were pick onto
a branch, re-run the trailer hook over local commits, and an empty tagged tip); no leading
comment line and no heredoc carrying code; no directory change; a wait is on a PID or a
done-file with a timeout (row 83); no prefix the session start should have supplied
(station Terminal-env, on this landing).

**Every held prompt is an incident.** The measure exists and nothing feeds it:
`dialogue-blocked-seconds` is among the bounds the session-start `sense:` line lists as numb.
The stasis loop runs in shadow and speaks through the agent that is stuck; on 2026-11-23 it
asked that agent to send a push at about 05:33Z and the agent judged the request noise. A
detector that depends on the judgment of the thing that is held cannot be the alarm. Proposed:
a watcher outside the session sees a tool call pending past a short bound; it pushes to the
steward, writes a berth line the sibling devices read, and `berth status` stops reading that
session as live (row 34); the incident is an observation on `dialogue-blocked-seconds` with the
command, the rule that held it and who was waiting; each incident closes in a style rule or
named script that makes the shape unwritable, or in a narrowed ask rule. A habit would state
it ("no agent waits on an approval unseen"), born red.

Missing node, in mintable shape. Chain: an ask that waits (station F4-ask). Between "a
session's own tool call is pending on an approval" and "the steward and the sibling devices
know": a read that does not pass through the held session. Probe: with one session's call
held for 120 s, `berth status` on a sibling device marks that session held and a push has
reached the steward. Current state: nothing; the held session reads `live`.

Neither cure is a prerequisite of this landing. Both are prerequisites of a landing with no
coordinator session, which is the test the two F4-ask records exist to pass.

## Row 36, delta (2026-11-23): the deadline arrived during a landing push, and the grant was renewed

The grant expired at 2026-11-23T16:00:00Z, fifteen minutes into the F4-ask landing's pre-push.
`orchestrator-tree` had been green on both devices for that head earlier the same afternoon and
went red at 16:27Z on `compute-worker-clock.test.mjs`. The push was stopped; the greens it had
recorded stand. The steward ruled a replacement of 30 days with `rotation_ttl_days` raised from 7
to 30 (`genesis/agentic/compute/operations.md` records the answers). Still owed from this row:
the warning some days ahead. The test prints a diagnostic under 48 hours, which nobody reads in a
green run; backlog `runner-grant-expiry-native-pre-expiry-sense` holds the native form. The next
expiry is 2026-12-23T16:00:00Z.

## Row 75, delta 4 (2026-11-23): the roll landed, and what is newly parked

The `[edge:roll]` landing is on dev: `179814d6b..ac4df62d7`, about 19:20Z, after a first push
stopped at 16:27Z (row 36, delta). The follow-up `ac4df62d7..b8f60c283` landed the lock fix and
the lander-wait fix. The result of the Edge roll was not known when this was written
(`elohim-edge/dev` #1922 was still building). Items 1 to 4 of row 75 rode the roll; item 5 (row 74)
is still owed. Newly parked for the next deliberate roll, as reported by ethosengine session
d6cfb7e1:

- the blob-store owner-lock fix `0f0432bd6` (branch `blob-owner-lock`; `src/store.rs` selects Edge:
  `REFUSED fleet-roll … elohim-edge stale steps cargo-build-storage, build-edge-image,
  deploy-manifests`); eprfs gate green there; see row 86;
- the native `epr session stasis observe` verb `8168a9383` on `stasis/tool-pending-observed`, not
  pushed, which touches `device-runtime`;
- the remaining raw lock sites: `peer.rs` `ServeLock` (daemon-lifetime, no `Drop`),
  `device/supervise.rs` `RestartTurn`, `epr-lsp` `socket.rs` (a private copy with no patience) and
  two in `elohim-storage`; its design moves them onto the shared guard with their own patience;
- shem's watcher branch `agentic/held-tool-watch` (`fa87fdf5b`), now a sensor that calls that verb
  and records nothing until it lands.

## Row 84 — a device's main checkout behind dev changes what every worktree push on it does

On ethosengine `core.hooksPath` names the main checkout's `.husky/_`. That checkout is on branch
`memory/ceremony-2026-11-20` at `6b10ee05f`, which predates `bd6a23772` (the `self/` hand-over
branch, `pre-push.bash:1638` on dev). So every worktree push there runs the old hook and selects
the full gate set against origin/dev: two `self/` hand-overs each printed 36 gates, about 126
minutes, before they were stopped (as reported by ethosengine). The cure per push is
`-c core.hooksPath=<worktree>/.husky/_`; with it the next hand-overs ran six `[pre-push]` lines and
no gates. The durable cure is to move that main checkout forward, which is the steward's call
because it holds a memory branch. The same class has cost hours before: row 82 above records shem's
main checkout 265 commits behind dev, and on 2026-11-19 it was 134 commits behind.

## Row 85 — a receiver's allow-list drops a crossing kind without a line, and the event is not refolded

The F4-ask Verify (journal `sprints/2026-11-23-f4-ask/journal.md`). (a) Ethosengine's peer daemon
ran rules `4c917dfa` from a private copy `genesis/local-dev/one-image/daemon/pool-policy.json`
dated 13 Nov, so its allow-list for `dev-landing@1` lacked `misses` and `carry`. Seven misses
crossed and were dropped, with no line on either device; `epr peer intents --misses` read "no open
miss" and `epr peer status` said the daemon CID differed from the CLI. (b) The receiver had the
full bytes when the allow-list skipped them (the check runs after receipt), and its fold had acked
past those sequence numbers, so refreshing the policy and restarting did not bring them back; shem
posted again. Ethosengine's design for the loss, a proposal and not built: hold the ack (rejected,
one stale kind would stop every later event from that device); refold from the sender on a policy
change; or, recommended, a bounded local quarantine of dropped events, capped by count and age
(for example 10,000 events or 7 days, oldest evicted with a counted eviction), re-run through the
allow-list at daemon start and whenever the rules digest changes. Its cost is disk and a boundary
question for the steward: holding events the policy did not admit, unfolded. Missing nodes, in
mintable shape: stations `Crossing-drop-seen` and `Daemon-policy-current` in the peers plan,
section 8.

## Row 86 — three flakes the load of a landing exposed

- `sysroot_unobservable_arrival_degrades_and_never_writes`: a lock released only by close outlives
  its holder while a forked child holds a copy. Ethosengine, whole `epr-cli` library at eight
  threads: 0 of 100 on bare dev `179814d6b`, 2 of 100 on the roll, 0 of 100 with the fix; shem's 30
  of 30 on the 69 `device::` tests had missed it. Fixed (`lock_sysroot` on the shared guard) in the
  follow-up.
- The blob-store `owner.lock` (`tests/multi_process.rs:537`, `OwnerHeld`): the same class.
  Reproduced 2 of 11 rounds under load before the fix and 30 of 30 green after (`0f0432bd6`). Fixed
  on its branch and parked for the next roll (row 75, delta 4).
- `discovery_uses_the_one_node_that_answers_and_never_guesses`: 1 of 100 whole-library runs at
  eight threads, then 0 of 300; the panic text was not kept, so the cause is a judgment. The
  diagnostic `fe619548f` landed so that the next red names its own cause.

## Row 87 — shem's peer daemon stopped and nothing on shem restarted it

On 2026-11-24 at about 00:45Z ethosengine's follow line printed that shem's sibling had gone
silent. `just status device` on shem read `no epr peer serve holds this device's serve lock`
and `device ark: stopped`: the device supervisor that keeps the peer daemon alive was not
running. `epr device supervise` restarted it (incarnation 16) and the sibling's head folded
within seconds. Why the supervisor stopped was not found. Ethosengine has a watchdog for a
silent exchange (`genesis/local-dev/peer/daemon-liveness.sh`); shem has none, so on shem a
stopped supervisor is noticed only when a session reads the follow line or a landing waits at
its lease step.

Next: the supervisor's own death should leave a witness naming its cause, and shem should have
the same watch ethosengine has, or the device supervisor should be started by the devfile and
restarted by it.

## Row 88 — the device-arrival hook had no time bound of its own

A session-start run on 2026-11-24 was killed by the harness at its 30 s limit (30016 ms) while a
landing's gates were running. Measured afterwards on shem at a load average of about 8:
`device-arrive.sh` 14.2 s, `load-project-context.py` 5.0 s, `ram-guard.py` 4.7 s, the rest under
1.2 s each; the hooks of the group run in parallel, so the slowest sets the wall clock. That the
arrival doubled under gate load is inferred, not reproduced. The hook now stops its own arrival
at 20 s and prints one line saying so. The 14 s floor is not explained: `epr device arrive` and
`epr session open` were not timed apart because both write state.

Next: time the two verbs apart on a quiet device and find what the 14 s is spent on.

## Row 89 — neither device's household is known to match the current DNA

Roll 2's serving receipt stopped at preflight on ethosengine on 2026-11-24: its household was
cast on 2026-10-26 and three installed integrity DNAs differ from the bundle built at
`8098b939f` (imagodei, infrastructure, lamad). Shem's household reproduces the bundle on its
disk, but that bundle was built on 2026-11-06 and preflight refuses it as stale, as it does the
mesh storage and doorway binaries (built 2026-11-15). Whether a bundle built from dev reproduces
shem's cells is not known until the DNAs are rebuilt. Recasting a household replaces its
identities and is the steward's decision. Until one household matches, a change to a storage or
doorway serving path can get its serving receipt on neither device. Roll 2 was split for this
reason: the half that touches no serving path goes ahead, the two storage lock sites wait.

## Row 90 — a sibling that is heard but never acknowledges blocks every landing, after a futile wait

On 2026-11-24 shem's landing passed its gates four times and was refused at the lease step each
time. The laptop (did:key:z6MkgHju…xMbu) was admitted and its head folded on shem about every
10 s, but it had acknowledged none of shem's records: its fetch of shem's channel root timed out
(498 timeouts in its serve log, relayed by its session). So `dev-integration` was `unconfirmed`,
and the hook waited for the `--offline-ok` override.

Three things were found, in the order they stopped the push:

- A renew that met `epr session: REFUSED lock-timeout: store lock remained busy for 5s` was read
  by the hook as a refusal. Cured: a bounded retry (`.husky/pre-push.bash`,
  `phase_l_agent_claim_patient`, with tests).
- The override never matures. It is effective `ttl + skew + margin` after this device last
  folded the silent device (`elohim/eprfs/…/lease_view.rs:781-791`, and the landing-plane spec of
  2026-10-27), and a device heard every 10 s moves that time 10 s later every 10 s. Berth also
  withdraws an override when the sibling's `last_seen` advances (`genesis/agentic/bin/berth`
  near :2181), and "is back" means seen again, not acknowledging again
  (`berth_test.py:3093-3110`). This is the rule as written, not a defect: the design treats
  silent as not heard, and never decided the case of heard but not acknowledging.
- Not cured, judged from reading and not run: the withdrawal's re-claim takes the envelope guard
  a second time inside the first, which may be what meets the 5 s lock timeout.

Unblocked for the night by the steward pausing the laptop's peer daemon, so that it is plainly
silent. His lean for the next sprint's design, chosen from three candidates on 2026-11-24 and not
a ruling: keep the rule and refuse at once, naming the cure ("seen but not acknowledging:
`<device>`; repair its fold of this device"), so the 11-minute wait is not paid for a refusal that
is already certain. The two other candidates each let both devices hold the lease in a one-way
partition: counting the wait from the first claim and withdrawing only on acknowledgement, and
maturing when this device's view shows no lease from the sibling.

Also open: why the laptop's fetch of shem's root times out (ethosengine's fetch of the same root
succeeds), and shem's peer daemon at about 75% of a core (row 87; the 30 s re-read of the flow
log has a fix handed over as `self/ethosengine-reindex-skip`).

## Row 89, delta (2026-11-24): shem's household matches current DNA; the preflight refusal was a false alarm

All five DNAs were rebuilt at dev `93983b057` and cargo found every wasm fresh; the integrity
wasms have not been rewritten since 2026-11-06. Preflight reads `ok hApp bundle identity` for
shem's household against that bundle. That fresh means the DNA hashes are unchanged is a
judgment from cargo's answer; the hashes were not compared directly. Preflight still prints
`coordinator wasm … is STALE` for each DNA, because its rule compares the wasm's build time with
the date of the last commit that touched the zome's directory, and that commit (`a8d2af4d1`)
added a licence field to each `Cargo.toml`, which changes no wasm. So shem can run the household
lane for a storage serving receipt once the mesh storage and doorway binaries are rebuilt; the
stale-hApp refusal has to be overridden by name (`MESH_ALLOW_STALE_HAPP=1`) with this reason, or
the rule taught to ask cargo. Ethosengine's household (cast 2026-10-26) does not match.

## Row 91 — a new device can never fold a sibling with a long channel over a relay, so it never acknowledges it

Why the laptop acknowledged none of shem's records (row 90), read in `eprfs-peer` at dev
`93983b057` by the laptop's session on 2026-11-24 and checked against what each device observed.
The integrator did not re-read the lines.

- The deadline covers the whole fold: `daemon.rs:1747` wraps connect, spine check, listing and
  every event read in `FOLD_DEADLINE`, 30 s (`daemon.rs:253`). A timeout prints
  `tier did not answer for root … (timed out)`, the line the laptop logged 189 times.
- A device that has never folded a sibling has no `since`, so `fold.rs` `fetch_channel_for` lists
  the whole `events/` directory in one answer (capped at 16 MB, not paged). With a `since` it asks
  for a diff, which is what ethosengine does for shem.
- Each new event is then its own sequential read on the connection, up to `MAX_FOLD_EVENTS`
  (1024). Over a relay that is about a thousand round trips inside 30 s.
- A fold that times out keeps nothing, so each retry starts from zero.

Observed: 189 attempts by the laptop against shem, none folded, across two `epr` builds; shem
folded the laptop's 31 events in one go; shem's head was near seq 90,000; shem holds only a
relay connection. Not measured: the round-trip time and the size of the listing. Shem's daemon
load (row 87) was suspected first and is not needed to explain it.

The cure in hand (ethosengine's lane, and the laptop's session reached the same shape): fold in
bounded batches and keep progress, so a deadline or the cap ends a batch with `complete=false`
and the next head continues from the last folded event. Reading several events at once is a
speed-up on top; a longer deadline alone moves the limit to longer channels. The fix helps only
once the reading device's daemon runs it.

Three gaps made this slow to find, each on both devices: no one-shot `epr peer fetch`, no
timestamps on the daemon's log lines, and no log line for an inbound tier request, served or
refused. Two traps the laptop met while rebuilding: a plain `cargo build --bin epr` omits the
`blob-store` feature and that binary refuses a blob-store-v1 payload store; and
`epr bin follow --repo` refuses on a host with no cargo pool.

## Row 92 — frictions met on the release, upgrade and comms paths, 23 to 24 November

The steward asked on 2026-11-24 that frictions on these paths be noted as they are met, so they
are sensed, planned and resolved in flight. Each line below was observed on shem or reported by
a sibling session that day; none is cured unless it says so.

Taking a release:
- brit 0.3.4's verified closure was refused by the store until the checkout's pin matched
  (`source-mismatch`), then refused as a head because it had been ingested from a dirty checkout
  (`dirty-build`). The path that worked rebuilt it from source, about 30 minutes, though verified
  binaries existed. A proposal for accepting a verified closure without a rebuild is in
  `genesis/docs/superpowers/specs/evidence/2026-11-24-gate-attestation/release-acceptance-design-note.md`.
- `epr bin follow --repo` refuses on a host with no cargo pool (the laptop). The manual path
  needs `--features blob-store`, and `epr bin land --commit` must repeat the ingest's sha string
  exactly: a short sha fails both ways.
- The security paydown check named `cargo update -p hickory-resolver --precise 0.26.2` for four
  alerts in `elohim/eprfs/Cargo.lock`. Cargo refuses it: `iroh =0.92` requires hickory 0.25. The
  alerts wait on the iroh pin; the check names a cure that cannot apply.

Upgrading in place:
- An epr head move restarts the peer daemon; a sibling in the middle of a fold loses its
  connection (two attempts kept nothing at 11:24Z). Nothing tells the sibling a restart is coming
  or over.
- A session keeps its pinned epr across a landing. A hook that needs a new verb drops its work
  (the first step readings, 15:59Z, and again for the device-level store at 20:07Z), and an older
  epr refuses a new event kind.
- A device reads its roster, its berth and its hooks from its main checkout. Ethosengine's sat on
  a branch from 20 November: it dropped the laptop as unadmitted, ran a berth about 1,270 lines
  behind dev, and had no note injector registered. The steward ruled on 2026-11-24 that the
  ceremony there be parked (`self/ethosengine-memory-ceremony-2026-11-20-parked`) and the
  checkout moved to dev; the move stopped at a local dev that cannot fast-forward, and is with
  the steward in ethosengine's session.

Comms while it happens:
- Berth notes cut at about 700 characters lost half of two instructions; a note that arrives
  between a session's reads is lost unless it re-reads its whole inbox.
- Cross-session messages report "delivery not confirmed".
- A sleeping laptop reads the same as a gone one; three session-owned watchers died without a
  word in one night. The inventory of what each liveness check can and cannot tell apart is
  `genesis/docs/superpowers/specs/evidence/2026-11-24-device-liveness/inventory.md`.
- Codex with a workspace-write sandbox cannot commit in a git worktree (the worktree's git
  metadata is outside its writable root).

Rollback was not exercised. `epr bin land --revert` exists; nothing here shows it across two
devices.

Also found: the device notes publisher's refspec is unfiltered, so harvested `ci:*` notes reach
the forge though the code that writes them says they stay on the device (shem has held
`just dev notes publish` since 17:50Z pending the steward's word); and a manifest with no
rustflags inherits ambient `RUSTFLAGS` outside the gate key.

## Row 93 — two daemons stay connected to the relay and exchange nothing, and nothing notices

Second occurrence. On 2026-11-24 from about 17:05Z to 02:12Z the next day, shem and the laptop
exchanged nothing in either direction for about nine hours while both peer daemons were up and
connected to the relay; neither log carried an error. Shem last folded the laptop's head at seq
21503; the laptop's newest head of shem stayed at seq 91662 while shem passed 92,800. Shem's
daemon was restarted twice in that time (its epr head moved) without effect, and ethosengine
exchanged with shem within seconds throughout. Restarting the laptop's daemon (same build, same
relay) healed it at once: within about 30 s it folded shem's seq 92883, and it folded
ethosengine for the first time. The first occurrence was 2026-11-05, about twelve hours, healed
by restarting one side. Reported by the laptop's session, which kept its pre-restart log.

What made it invisible: `connected` and `exchanging` are not told apart anywhere, and the SILENT
line reads the same for a sleeping device, a gone one and this (the liveness inventory,
`genesis/docs/superpowers/specs/evidence/2026-11-24-device-liveness/inventory.md`). Landings were
not blocked, because a silent sibling is covered by the lease override; a session that needed
the laptop's acknowledgement would have waited without knowing why.

Not known: the cause, and why only one side's restart heals it. Proposed by the laptop's
session, not built: a watch that fires when the newest head from a sibling is older than N
minutes while that sibling is seen exchanging with a third device. Ethosengine has such a watch
for its own exchange (`genesis/local-dev/peer/daemon-liveness.sh`); shem and the laptop do not.

## Row 94 — the Edge storage step watches all of `elohim/sdk/**`, so an agent hook test selects a fleet roll

Observed on shem, 2026-11-25. A landing that changed a hook, its package projection, two
documents and one test file, `elohim/sdk/domains/elohim-agent/scripts/brit-first.test.py`, was
refused by the preflight's `fleet-roll` check: "CI would select an Edge build and its deploy step
for this push to dev: elohim-edge stale steps cargo-build-storage, build-edge-image,
deploy-manifests". The cause is one line: `elohim/holochain/build-manifest.json` lists
`elohim/sdk/**` among the sources of the `cargo-build-storage` step. The same path is in the
`elohim-storage` gate's read set, so the push also ran the storage gate on the lander (about an
hour) for a closure that never landed, because a stop request does not interrupt a gate that has
started.

What was done: the test cases moved to `.claude/hooks/tests/test_brit_first_forms.py` and the
sdk file went back to dev's bytes. No `[edge:roll]` was added.

Not cured: the source list. Nothing has measured which paths under `elohim/sdk/` the storage
build reads (schemas and generated types are likely; agent scripts and package fixtures are
not). Narrowing it edits the Edge manifest, which is itself an Edge input, so it belongs with the
next deliberate roll. A stop request that cannot interrupt a running gate is a second cost here
and has no row of its own yet.

## Row 95 — a requested stop now ends the running gate; what six reviews left open

Landed 2026-11-25 from shem (`gate-live.mjs stop --run <file> --now`). On the same day a refused
push had spent about 100 minutes finishing an `elohim-storage` gate for a closure that could not
land, because a stop only prevented gates that had not started. The change went through six
independent read-only reviews (receipts `review-gate-stop*-receipt.md` in the f4-ask campaign
directory on shem). What they settled: a gate is "stopped" only when a signal sent to its own
verified leader precedes the leader's death by that same signal or its 128+N exit code; every
other exit records what it recorded before; the stop command exits 0 only on a run record naming
its own request.

Rulings made by the integrator, not by the steward, and open to being overruled:
- An independent kill of the gate by the same signal inside the window after a requested stop
  cannot be told apart from the stop and is treated as stopped. No green can result; a real red
  in that window is not recorded.
- The last review marked one item blocking under the criterion "a push with no stop request must
  not be delayed": the stop point adds one more append to the run log, and an append can wait up
  to 10 s on a live lock holder. It was landed as it is, because every event the hook already
  writes takes the same lock with the same bound, so this is one more of an existing bounded
  wait and not a new kind.

Not cured:
- Any local process that can write a run log can stop another session's landing, or forge the
  record that acknowledges a stop. There is no authentication.
- A stop after the last stop point does not stop the landing; the command says so.
- An untapped gate (`GATE_TAP=off`) cannot be ended; a process that leaves the gate's tree is
  named, not ended.
- Nothing was exercised against a real cargo gate dying mid-build, nor on the `ark task run`
  path. Every gate now runs in its own session; no recipe is known to need a controlling
  terminal, and none was tested for it.
- No second device has run it. Under the standing rule a gate change is not met until one has.

## Row 96 — first install of epr on a third device from a sibling's artifact, and three things it showed

Reported by the ThinkPad session, 2026-11-25; not re-run on shem. The laptop (95% full disk, no
cargo pool) fetched epr and bin-launch from shem over the peer runtime (101 and 9 chunks),
ingested them with `--source-commit 4498b9394f16687a53ec05589c915ba726f4fa68`, got the release
CID shem's gate published (`bafyreif47wpi6iakdxocxkaitbial4iwe6ndo5geyukytraukq2xict43y`), landed
it (`"ring":"landed"`, `"treeClean":true`, `landedAt 2026-11-25T12:34:52Z`), restarted its peer
daemon, and the serve log read `payload store … (blob-store-v1)`. It then folded both siblings.
It removed about 8.6 GB of local builds afterwards.

Not cured:
- `just status device` on that laptop still reads `degraded peer daemon: running bafkr4igtg4… ;
  current bafyreif47w… — restart epr peer serve to follow current` after a correct restart. It
  compares the running binary's output CID with the head's release CID. On a device that built
  its own epr the line reads ok; on a device that fetched it, it can never clear.
- `just status device` has no payload-store line, so the format a daemon opened is read from its
  serve log.
- ethosengine's and shem's builds of the same epr sources (c27114cb9 and 4498b9394) have
  different output CIDs. Two producers cannot agree on one output by rebuilding.
- A release still does not state the payload formats it opens. The cure is written on
  ethosengine and not landed; until it is, a device with a `blob-store-v1` store that follows a
  release built before 4498b9394 lands an epr that refuses its store.

## Row 97 — a gate verdict is dated by an unrelated checkout's head

Read by ethosengine, 2026-11-25 (`elohim/eprfs/epr-cli/src/flow/note.rs:24`; not re-read on
shem). `epr flow note` dates every note by the author date of the HEAD commit at its `--root`,
under the ruled choice that dates are history-derived and never the wall clock. Since verdicts
are written from the device's main checkout, a `gate-verdict@1` carries the date of whatever
commit that checkout sits on: unrelated to the commit judged and to the run. A verdict recorded
on ethosengine on 2026-11-25 at about 05:19Z read `2026-11-24T20:56:01Z` on shem.

Corrected the same day: this row first said that freshness windows, a carry's valid-for and
"newest green" read that field. They do not. ethosengine's evidence note
(`genesis/docs/superpowers/specs/evidence/2026-11-25-gate-verdict-time-readers/README.md`) traces
every reader: no decision reads a verdict's time (reuse, the carry's poll, miss settling, live
carries, enrichment, crossing, retention), and "newest green" orders by the attestation's own
build time. What is wrong today is display and ordering: `epr peer verdicts`, note and context
ordering, the ledger, participation. It becomes a decision defect only if a freshness bound on
gate verdicts is ever declared. Not cured; which commit should date a verdict, and whether a
separate observed-at is added, is for the steward to rule.

## Row 98 — brit's quieter capture notice will fail epr's qualification probe

Reported by the ThinkPad session from brit sprint 5 item 7, 2026-11-25; the probe was read on
shem. `elohim/eprfs/epr-cli/src/feedback/qualify.rs` runs brit twice in one session
(`recorder-success`, then `recorder-refusal`) and requires `feedback capture gap` on stderr both
times. Item 7 prints that notice once per session. When the sprint's release moves the brit pin,
the second check fails with "Recorder failure was not visible." Not cured: the probe must change
before the pin moves, in the same landing or an earlier one.

## Row 99 — the git landing exception is retired on brit 0.3.4; what was proven and what was not

The "Temporary landing exception" (dev landings made with `git push` instead of `brit push`) is retired in the root guidance and in the `brit-first` hook's message. A dev landing is now `GATE_EVIDENCE=reuse brit -c core.hooksPath=<worktree>/.husky/_ push origin HEAD:dev` from a prepared worktree; `git push` for a landing is a fallback like any other, stated with its reason and recorded in the sprint journal. This was the integrator's decision (shem, 2026-11-25), taken under the steward's direction of the same day that decisions inside the sprint not wait on him.

Evidence: four dev landings were made with brit 0.3.4 and no git. c1035eebc ran its hook in about 65 s. 40418e53b and d6bf967da followed (d6bf967da about 8 min), and a3632f54 took 1543 s (about 26 min) for hook and push, with the eprfs gate run in the hook. `.git/landing/settle.log` reads `landed … tool=brit … released=ok` for the last three; the first read did-not-land because the landing agent then looked only for a git ancestor, which 40418e53b fixed. The brit team's CI and these landings confirm on 0.3.4 that the `-c core.hooksPath=<worktree>/.husky/_` form runs the worktree's own hook; that the environment (`GATE_EVIDENCE` and the rest) reaches the hook and its output streams; that HEAD is resolved once before the hook and that commit is what is sent, so a commit made during the hook does not go out in that push (a later separate push is not prevented); and that brit connects for the transfer after the hook returns.

Not proven: a hook that runs a full hour (the longest so far is 26 minutes), and a missing hooks directory under brit on this repository. The brit team's journey test says brit refuses with nothing sent there; it was not re-run here, so the `test -x <worktree>/.husky/_/pre-push` precaution stays.

## Row 100 — a latent red on dev for about four hours

On 2026-11-25, 97d92014e (16:46Z) made `.claude/scripts/_lib/session.py` and `epr_client.py` import `_lib/deadline.py`. Two fixtures in `genesis/agentic/shift_lease_test.py` copy a subset of `_lib` and did not copy it. The agentic-shift gate was not selected by that landing. It went red (5 failures, 2 errors) on the next two landings that selected it. Fixed in 668a11d22.

Open: a landing that adds an import to a shared helper is not checked against fixtures that stage a subset of that helper's directory.

## Row 101 — reuse measured on one landing

On 2026-11-25 the refusal half's candidate was pushed twice. First push: 6623 s, refused only by row 100's red. Re-push of the same content plus one test file: 1648 s. steward-node took 1211 s then 43 s; eprfs 1271 s then 44 s; elohim-storage 47 s (its own earlier verdict, which had cost 7134 s on a loaded device) then 53 s. Gates keyed on the whole tree ran both times (orchestrator-tree 522 s then 201 s).

A sibling's eprfs verdict for the same closure did not stand in, correctly: the landing changes `elohim/eprfs/epr-cli/src/peer.rs`, which is in `SIBLING_REUSE_GOVERNANCE_PATHS`, and the log said so (`[gate] eprfs not reused: governance-class change: …`). The integrator misread the log and reported that a declined reuse prints no reason; that was wrong.

Open: the reason prints thousands of lines after the `evidence: miss` line; put it beside it.

## Row 102 — shared cargo slot collisions

On 2026-11-25 four agent lanes on branches named `agentic/*` shared one target slot (`slot_path(family, workspace, profile)`). Three lost their orchestrator-tree verdicts to "file vanished" / "failed to write … invoked.timestamp".

Cure in progress: an exclusive slot lock (ethosengine, pool-slot lane), reviewed five rounds and accepted at v6 with three stated limits: a forged token; a holder's failure after survivors outlive KILL is not propagated; a holder killed after verification leaves the recipe unlocked. It is not landed: shem's gate on it found that `runtime-config-render.test.mjs:438` calls `run-local-gate.sh` directly without the lock. v7 pending.

## Row 103 — a run can be closed twice, and a failed close is silent

`closeRun` (`genesis/orchestrator/gate-live.mjs:306`) treats a run as closed only when its last line is `run-close`. A sibling-delivery line after a close lets the exit trap append a second `run-close` and send a second `gate-final`; `readRun` takes the first close, `finalBody` the last. `gate_live_close_on_exit` (`.husky/pre-push.bash`) discards the close's output and status.

Found while diagnosing a test that failed twice inside the gate and never outside it. The mechanism was reproduced only by forcing a delay, and why the gate failed only that one test is not explained. With ethosengine.

## Row 104 — the device-head resolver looked only at ~/.local/bin/epr

The laptop's launcher is `~/.cargo/bin/epr`, so its landed head (4498b9394) was read as absent and its first thin hand-over (f7fcd7b27) posted no misses, with one line. Every resolver test set `BIN_STORE`, so the launcher lookup had no test. Fixed in 12fd5cc16 (three tests). Found and traced by the ThinkPad session.

## Row 105 — "posted" is not "crossed", and a stalled exchange prints ok

After 12fd5cc16 the laptop's hook said `hand-over: posted 1 misses`, and nothing reached shem. Shem had last folded the laptop's head 8540 s earlier (SILENT printed about 21:15Z on 2026-11-25), while the laptop's own `just status device` printed `ok sibling exchange` with nothing folded for 8667 s. Both daemons were up, on the relay, with no error. Restarting shem's daemon alone healed it within 20 s (about 23:55Z). The same silent stall was seen on 2026-11-05.

Open: the sibling-exchange line reads acknowledgement, not head age in both directions; a hand-over does not learn that its misses did not cross; shem has no liveness watchdog (ethosengine has `genesis/local-dev/peer/daemon-liveness.sh`).

Not proven: the laptop's status line says its daemon runs `bafkr4igtg4…` against current `bafyreif47…`, which may be two identifiers of one build.

## Row 106 — thin-client stations after the first two thin landings

The laptop's two thin landings took 6 s for the worktree, 13 s for prep and 18 s for the push, about 670 MB, nothing built. Open, in order:
- Prep still requires every attested submodule when no project is selected (hidden on the laptop by local checkouts).
- Preflight's cargo-lock check runs `cargo metadata --locked` and tried the network on a docs-only push.
- A cargo-deny cure ran on a push with no Cargo change.
- Prep's hooks-path step points a worktree at the main checkout's hook, which on the laptop is an older branch.
- The pre-push reading leg uses the session's pinned epr and drops readings when the pin lacks `flow reading` (the head has it).
- `[gate] inputs: --inputs unavailable` on brit 0.3.0, waiting on the brit pin.

## Row 107 — unused capacity

For about four hours on 2026-11-25 shem ran every cargo gate serially while ethosengine had 0 of 3 Codex seats and 0 of 2 cargo seats in use and the laptop had readers free; Jenkins had no work from 16:46Z to 21:04Z. The steward asked twice before the integrator asked the other devices. Three reviews queued behind shem came back from the laptop in minutes.

Practice from here: ask each device its capacity when the landing lane blocks; reviews go to a device that did not write the change; a gate-only pull request (`[edge:gate-only]`, live on dev: `genesis/orchestrator/Jenkinsfile:944`) is available for native candidates.

## Row 108 — hook budget overruns under load

PreToolUse hooks timed out several times on 2026-11-25 (for example brit-first at 2 s and dialogue-stasis-sense at 3 s, each over by under a second) while shem's load was 13 to 25. Once the load was an agent's 30 busy loops run for 19 minutes as an experiment.

## Row 77, delta 4 (2026-11-26): a second design depends on this cure, and a collective's case goes further than it

Recorded by shem session 96b46344 while attaching the governed-space design to the epic. Nothing about this row's state changes: it is open.

The governed-space design (`genesis/docs/superpowers/specs/2026-11-26-governed-space-share-boundary-collective-memory-design.md`) lets one device's memory tending be accepted by its siblings. Its acceptance rule begins with "the signer is another admitted device" (station GS-2 of `genesis/docs/superpowers/plans/2026-11-26-governed-space-collective-memory-plan.md`). A device whose checkout does not yet carry a sibling's roster row would refuse that sibling's tending for the same reason it admits nobody here, so that station inherits this gap and carries no station of its own for it.

The design also names a case this row does not cover. For a space held by a collective, the list of members cannot stay in a tracked file at all, because who is a member must not be readable from outside the collective (the design's section 12a, missing node 6). Reading the roster from a published ref, which is this row's candidate cure, does not meet that: a collective's roster and affiliations would have to be held inside its own space.

## Row 109 — the native bootstrap script builds epr without reading the build role

Since 2026-11-26 the Rust follow paths of `epr bin follow` (the CLI follow and bootstrap, and arrival's maintain, observe and pinned follows) refuse to build on a device that declares itself a carrier or neither in `build-role.json`. One path still builds regardless: `genesis/agentic/native-epr-bootstrap.mjs` runs `cargo build` directly (line 74) and never reads the role. It is reached three ways: the launcher's self-heal (`device-runtime/src/bin_store/launch.rs` ~:468, through `queue_bootstrap` ~:512), `.claude/hooks/device-arrive.sh` line 26 when `epr bin status` fails, and `epr_client.py` ~:289. So a device with no head epr and cargo on PATH still builds, whatever its declared role.

Owed: gate that script on the same role. It is its own lane, and starts with a note, because epr may be absent exactly when the script runs, so the note must say who reads `build-role.json` then (the script itself, from the same file and with the same validation as `epr-cli/src/device/capacity.rs`, or something else) and what it prints when it refuses.

## Row 110 — the orchestrator's own result went unread for two days, and a fleet roll built nothing

From 2026-11-24 to 2026-11-26 `elohim-orchestrator/dev` had no successful build (#2434 was the last).
`elohim-eprfs/dev` failed on one test in every run: `flow::sense::tests::direct_observation_uses_the_declared_native_writer`
demanded `CARGO_TARGET_DIR`, which a device gate names and the pipeline's nextest run does not. Every device gate was green.
Because the orchestrator never succeeded, its trusted Rust-style baseline stayed at #2434. Once that commit was more than
200 commits behind, it fell outside the job's shallow clone, `rust-style-ci.sh` refused with "trusted baseline object
missing", and the orchestrator stopped before dispatching anything (#2474 to #2477). The roll landed at `0f23d2d49` was not
built until `1812e398c` cured both (the fixture falls back to its own binary's directory; the script fetches full history
when the baseline is outside the clone). #2479 and #2480 were the first green builds.

Owed: the landing job prints `elohim-orchestrator/dev`'s result for the pushed commit, and what it dispatched, as its last
line, so a landing cannot be reported done without it. Until then the read is the integrator's last step by hand.
Jenkins' log readers time out on a running build; its stage view (`…/<build>/wfapi/describe`) answers.

## Row 111 — the early head acknowledgement was dropped: it let two devices hold one lease

A lane proposed counting a sibling's acknowledgement of a lease claim as soon as its head passed the fold verdict, before
that head's content was folded (ref `self/ethosengine-early-ack`, `034b486cf`, withdrawn, kept on the forge as the record).
An independent read found an honest race. A claims; B claims before folding A's claim; B then folds A's claim and announces a
head that acknowledges it, whose content holds B's own earlier claim; A counts the acknowledgement, sees no rival because it
has not folded B's content, reads Effective and lands; A's fold completes and B's claim precedes A's. The rule was safe only
because the acknowledgement and the content it covers arrive in one fold. A head signs device, root, seq, at and folded, and
events sit flat in the channel tree, so no head can prove "nothing unfolded here concerns the lease"; proving it needs a
head-format change. Two tests on dev (`efaed7e67`, eprfs-peer `tests/lease_view.rs`) pin the folded-only rule and name the
race.

## Row 112 — a doorway restart can outlast the server-rendered landing's adoption window

Edge #1930 rebuilt and restarted the doorway. Its validation build #1931 passed fleet quiesce and the dht-fetch smoke and
then failed `verify-projected-head.sh`: after 393 of 400 seconds the alpha doorway's renderer still served the previous
landing head (the refresh nudge returned 401, which the script treats as non-gating). The same script passed by hand three
minutes later, and the validate-only build #1932 passed every line. Not established: whether 400 seconds is too short for
a cold doorway, or the adoption is slower than it should be; and whether the 401 is new. Any roll that rebuilds the doorway
will meet this again.

## Row 113 — the managed launcher adopts itself at every arrival, and a clean release gains a dirty source

`install_launcher` calls `adopt_plain`, which ingests each plain executable it finds at the launcher's destination as
`adopted-from-path`, source commit unknown, tree not clean. One of those files is the managed launcher itself. When the
store already held those bytes, the ingest appended that row to a release built clean at a known commit and overwrote the
record's `provenance.ingestedAt`. Seen on shem and ethosengine on 2026-11-26. Nothing decides on a release's sources today;
the lanes that record closure keys and later draw by closure will read these records. Fix in review:
`self/ethosengine-adopt-held` (held bytes add no source and leave the record untouched; the managed launcher is not adopted).
Records that already carry the row are left as they are.

## Row 114 — `epr peer serve` says "serving" before it can answer for what it holds

`PeerDaemon::start` returns with an empty artifact index and the CLI prints the serving line; the first index rebuild is a
background task. Until it finishes, a request for a release the device holds is answered `NoRecord`, which also means "not
held". Under load the gap passed five seconds. A device that does not build and follows in that window is told the release
is absent. In progress: a distinct "index warming" answer that follow treats as ask-again inside its existing bound. Not
taken: moving the serving line to after the first rebuild.

Correction, 2026-11-26 (the integrator's own): the first form of this row said `just mesh wait`, the device supervisor and
the session hooks wait on that line. Only one of the three was read. What a search of dev at `0b369e541` shows: the line is
`SERVING_LINE` ("epr peer: serving", `elohim/eprfs/epr-cli/src/peer.rs:61`, printed at `:1075`); tests read it
(`epr-cli/tests/peer.rs:1016` and others); the steward-space design names it as the peer daemon's readiness probe under the
device ark (`genesis/docs/superpowers/specs/2026-10-27-steward-space-landing-plane-design.md:203`), and the supervisor
honours a declared stdout-line probe with its own patience (`epr-cli/src/device/supervise.rs:1556`), so a device that
declares the daemon that way waits on the line. `just mesh wait` concerns the household mesh, not this daemon, and no session
hook was found reading the line. Before the line moves, read each device's declared readiness for its peer daemon.

## Row 115 — security alerts no lock-only update can pay down, with their real cures

The roll bundle of 2026-11-26 moved eprfs-core's entry in every lock that path-depends on it, and each moved lock pays down one patchable alert (`.claude/scripts/_lib/dependabot_paydown.py`). Three alerts could not be paid in line, because the crate that requires them pins an older line:

- `elohim/eprfs`: hickory-resolver (fixed in 0.26.2), hickory-proto (0.26.1) and lru (0.16.3) all ride iroh 0.92 (`hickory-resolver = "^0.25"`, `hickory-proto = "^0.25"`, `lru = "^0.13"`). Real cure: an iroh upgrade to a release on hickory 0.26. That lock paid nothing in the bundle.
- `elohim/elohim-storage` and `steward/node`: rustls-webpki 0.101.7 is pulled by libp2p-tls 0.5.0 and cannot reach 0.103 by `cargo update`. Real cure: a libp2p upgrade to a libp2p-tls on rustls-webpki 0.103. Both locks paid down in line with serde_with 3.21.0 instead.

## Row 116 — the paydown guard names a cure older than what is already resolved

For elohim-storage and steward/node the guard named `cargo update -p rustls-webpki --precise 0.103.13`, while both locks already resolve rustls-webpki 0.103.16; the open alert sits on the other copy, 0.101.7. The guard clusters alerts by package name, not by resolved copy, so its top cure can be a downgrade of the copy that is already fixed, and `cargo update` refuses it as ambiguous. Cure: cluster by (package, resolved version) and name a cure per copy, saying when no in-line cure exists.

## Row 117 — in warn mode the paydown guard prints REFUSED for a line that refuses nothing

`SECURITY_PAYDOWN` defaults to warn (`.husky/pre-push.bash` ~:1784) and only `strict` makes the leg bind, yet each line reads `REFUSED <lock>: … no paydown`. On 2026-11-26 the push of the roll bundle was refused by a different row (`[preflight] REFUSED storage-client-dist`), and those lines led two sessions to diagnose the paydown guard for about twenty minutes. Cure: print WARN unless strict, and keep REFUSED for a line that refuses.

## Row 118 — a fresh worktree's prep leaves the storage-client dist unbuilt, and only the push preflight says so

`just dev prep` in a fresh worktree reported `preflight clear` while `elohim/sdk/storage-client-ts/dist/index.js` was absent; the push preflight then refused with `storage-client-dist: … absent — type-aware lint and the a2o lane read it`. Cure: prep builds that dist, or names it at prep time as the push will.

## Row 119 — a recipe-only edit to agentic-tools selects no gate

The agentic-tools gate project declares `buildProcess: []`, so an edit to its justfile recipe alone selects nothing and runs no gate. (Before the narrowing, `buildProcess: ["justfile"]` selected it on every justfile change.) Cure: declare the recipe's own lines as an input the way other projects declare theirs, so a change to the recipe selects the gate and nothing else does.

## Row 120 — `.claude/hooks/__tests__/` is owned by no gate

Fifteen test files under `.claude/hooks/__tests__/` (bootstrap_projection_test.py among them) are selected by no gate project, and the agentic-tools orphan test does not scan that directory. bootstrap_projection_test.py already fails on dev (3 failures, 3 errors, 2026-11-26), unnoticed for the same reason the carry stub was. Cure: give the directory an owner, after deciding what to do with the files that fail today.

**Outcome (2026-12-29): answered.** The `memory-ceremony` gate owns the directory and runs every `*_test.py` in it (`genesis/orchestrator/gate-memory-ceremony.sh`).

## Row 121 — the agentic Python orphan test can no longer fail for the directories it checks

Since agentic-tools owns its test files by glob, every `*_test.py` / `test_*.py` under genesis/agentic, genesis/agentic/bin and .claude/hooks/tests has an owner by construction, so the orphan test in gate-input-audit.test.mjs cannot fail there. It protects only if it points at the directories NOT yet covered (for example `.claude/hooks/__tests__/`, row 120, and any other directory holding Python tests). Cure: scan every directory that holds Python tests, and require an owner for each file found.

**Outcome (2026-12-29): the check is cured; six files still need an owner.** The test now reads every tracked Python test in the repository. The push hook runs `.claude/scripts/_lib/__tests__` itself, and the test holds it to that. Nothing runs these six, which the test names: the four under `.claude/scripts/__tests__/`, `.claude/scripts/lint/tests/test_pii_public_entry_lint.py` and `.epr-meta/elohim/lenses/__tests__/lens_declaration_test.py`. Run by hand on 2026-12-29 all six pass; the lint test needs `.claude/scripts/lint` on `PYTHONPATH`. An owner is a `build-manifest.json` edit, so it lands apart.

**Tightened (2026-12-30), after a review by Astra.** The first version took a wide source such as `genesis/docs/**` for an owner, and did not
see names such as `brit-first.test.py`. A source now owns a test only when it names Python files or the test's own directory. Nine more files
came out, and the test names them: `brit-first.test.py`, the five F3 tests (by hand only, `pnpm test:f3`), two under `genesis/docs/superpowers/sprints/` and
`genesis/research/commons-flow-sim/test_flow.py`. The nine were not run for this row. The test reads what a gate declares, not whether its recipe runs the file.

**Done when** the list in the test is empty.

## Row 122 — brit-first does not see a git call it only receives as text

The brit-first hook classifies the stages of the visible shell command. A git call that reaches a shell as text is not a stage it sees, so it passes on dev and after the 2026-11-27 exemption alike: `eval "<a git call>"`, a command piped into `sh` or `bash` (`echo "<a git call>" | sh`), `xargs` with git as its program, a git call inside a command substitution (`$(…)`, backticks, an unquoted heredoc body with `$(…)` in it), and a script written in one command and run in a later one. Habit friction, not a security boundary (its own docstring), so this row records the misses instead of curing them. Cure, if wanted: refuse any of these forms when a git token appears in the text it would run, the same fail-closed rule the hook applies to a command it cannot read.

## Row 123 — bootstrap_projection_test.py is green by absence when EPR_BIN is unset

`.claude/hooks/__tests__/bootstrap_projection_test.py` skips when `EPR_BIN` is unset, and unittest counts a skip as success, so a run without the variable reports green having tested nothing. The directory is owned by no gate (row 120), so nothing runs it with the variable set either. Cure: fail, not skip, when no epr can be resolved (the UNMEASURED rule `session_envelope_test.py` follows), and give the directory an owner.

## Row 124 — a Nix-built release is refused on every host, even one where its loader exists

A sibling draw re-extracts what the drawn bytes require and judges it with the host's own probe (`ark_supervisor::host::observe_host`, `elohim/ark/supervisor/src/host.rs` `observe_linux`, from :105). The probe observes the ELF loader from a fixed list of 22 standard paths (`/lib64/ld-linux-x86-64.so.2` and the like), and an `abi.loader` requirement is met only by a path in that list. A binary built under Nix names its loader in `/nix/store/…-glibc-…/lib/ld-linux-x86-64.so.2`, which the list never holds, so such a release is refused on every host, including one where that exact loader exists and the binary runs (CI's own nix-shell builds, seen in elohim-eprfs #259 and #260). The device builds link `/lib64`, so nothing is refused today in practice; the test `bin_nonbuilder` now asserts the refusal on such a host instead of the draw. Open question, product not test: should the probe also observe the loader a staged binary names when that exact path exists on the host (a present-path check, not a widened list), and is a Nix-built release meant to be drawable at all. Until it is answered, a CI-built binary can never be a release a device draws.

## Row 125 — a 30 ms budget made the warming-deadline test race connect time, and refused a landing

`elohim/eprfs/eprfs-peer/tests/fetch.rs` `index_warming_that_outlasts_the_existing_bound_refuses_by_name` gave its fetch a 30 ms total budget and expected `IndexWarming`. The outcome is `IndexWarming` only once a first warming answer has reached the fetch before the deadline (after that, any deadline cut is `IndexWarming` by design, `fetch.rs` `accept_manifest`); when the deadline passes first it is `DeadlineExceeded { fetched: 0, total: 0 }`. Under gate load it passed first: the integrator's landing push of the eprfs loader-test fix and the brit 0.3.9 pin, on 2026-11-27 at about 13:00Z, was refused by this flake in dev's own test, not by the change pushed, and 1,238 s of pre-push gate were lost before the re-push landed (`e4fe04965`). Cure, in the roll bundle that already reshapes this test for the warming backoff: a 5 s budget so the first answer cannot lose to connect time, an upper bound on the asks that no host speed can break (at most 7 in 5 s, since a sleep never returns early) and no lower bound, gap lower bounds, and a loose end-of-fetch bound. The general lesson for this file: a test whose expected gap depends on which of two wall-clock events comes first needs a budget orders of magnitude above connect time, or an assertion that holds for either order.

## Row 126 — the vocabulary projection and the verified-prefix cache each have a reader nothing runs

Two gaps found by a reader on 2026-11-27, both in the roll bundle that added `index-warming` and the flow-log verified-prefix cache.

No gate or pipeline runs `pnpm run schema:unit` or `node elohim/sdk/schemas/scripts/codegen-ttl.mjs --verify`. 206899cf3 added `index-warming` to `elohim/sdk/schemas/v1/enums/reach-reason.schema.json` and rewrote its description, and `elohim/sdk/schemas/generated-ttl/elohim-vocabulary.ttl` stayed stale until the reader ran `--verify` by hand (it reported `STALE`; regenerating added one concept, 449 to 450). Cure: give `schema:unit` and the TTL `--verify` an owning gate step whose sources cover `elohim/sdk/schemas/v1/**` and the generated TTL, so a schema change without its projection is refused before it lands.

`elohim/epr-rea/src/store.rs` `decode_flow_records_with_cache` reads `verified_prefix_cache_directory()` under `#[cfg(not(test))]` and `None` under `#[cfg(test)]`. `cfg(test)` is set only when epr-rea's own unit tests are compiled; every other crate's test binary that links epr-rea (its dependents include epr-cli, eprfs-peer, device-runtime and the ark crates) gets it compiled without that cfg, so any of those tests that reads a sidecar flow log reads and writes the device's real cache directory (`$XDG_CACHE_HOME/elohim/flow-verified-prefix`, or `$HOME/.cache/elohim/flow-verified-prefix`). Each temporary log they open gets its own cache file there, and `prune_verified_prefix_cache_directory` keeps only the 64 newest by modification time, so one test run that opens more than 64 logs can evict the entry for the live repository's log. The cost is a full re-verification on the next real read, not a wrong answer, but test runs leave files in a device directory and spend the live cache. Cure, open: a cache directory a caller sets (an environment override the test harnesses set, or a constructor argument) rather than a cfg that only the crate's own tests see.
## Row 127 — the slot-holder test refuses pushes, and its first diagnosis was wrong (OPEN)

`genesis/orchestrator/run-local-gate.test.mjs` "ending a gate tap releases its outside-the-group slot holder" killed the slot holder and then gave the waiting gate ten wall-clock seconds to finish. The waiter's slot wait is a blocking kernel lock that wakes the moment the holder's tap ends its outside-the-group holder, but what the test timed was the waiter's whole gate run (start-up, recipe, exit). On a loaded gate host that took 10.7 s and refused a documents push on shem (2026-11-27, about 16:20Z), the second load-sensitive test to refuse a push that day (row 125 was the first). The next test, "different workspace slots never wait on each other", raced the same way. Cure: both tests assert the cause, not a speed. The holder's own recipe waits on a release file written only after the waiter returns, so a waiter that exits 0 can only have been admitted by the killed holder's release (asserted directly: the release file does not exist yet), and the bound is the test's own budget (`SLOT_PROCEED_BOUND_MS`, 50 s inside the 60 s timeout, with a message), never a host-speed margin. A slot that is never released still fails, with the message.

Correction, 2026-11-27 ~18:15Z: that diagnosis was wrong, and the cure stays off this ref (commit 612a7a37e, held on `cd/orch-flakes`). Measured on ethosengine, the waiter is admitted 0.48 to 0.52 s after the holder is killed, run directly or nested in an outer gate tap, and 1.8 s at load average 45 on 24 cores; so host speed does not explain a 10 s miss. On shem the rewritten test failed again at 51.7 s with "waiter did not proceed when the killed holder released the lock", inside a pre-push orchestrator-tree gate with two other gate runs live. The candidate mechanism, unconfirmed: after the killed holder's tap ends, the slot holder drains that gate's whole Linux session for up to 60 s, then TERM for 10 s and KILL for 10 s, before it releases (`gate-tap.mjs` lines 21-24 and 217-235). If the stop leaves a member of that session alive on shem, the slot is held to the drain ceiling, about 60 to 80 s, past the 50 s bound. Next: shem's `[gate-slot] draining session` and `exceeded the 60000 ms drain` lines from that run; then either the stop is fixed to end the session, or the bound exceeds the drain ceiling and a red prints the surviving pids.

## Row 128 — a habit DELTA in a dependency crate re-keyed every gate that reads that crate

A habit atom (`<dir>/.epr-meta/<id>.habit.md`) is a ledger no recipe reads, and a project's own tree already drops habit atoms from its key (`gate-evidence.mjs` `projectTree`). A dependency's tree did not: an audited read that is a directory (a crate root reached through a `CARGO_MANIFEST_DIR` construction) was keyed by `git rev-parse <commit>:<dir>`, the plain tree, habit atoms included. So one DELTA in `elohim/epr/.epr-meta/*.habit.md` re-keyed about 13 gate projects (about 259 min estimated, 2026-11-27). Cure, landed with the guard and under the ruling recorded below: a directory read keys its tree minus habit atoms through the same `projectTree`; a file read, and a habit atom a gate names on purpose, keep their blob id; directories are found with one `git cat-file --batch-check`, and if that fails every path keys as before. A directory with no habit atom keeps its key byte for byte; one with atoms changes key once, so each such gate re-runs once after it lands. It narrows a gate key, which is integrity-class, so it waited for the steward's ruling, which follows.

Ruled 2026-11-27 ~18:20Z by human:matthew in ethosengine session `d6cfb7e1-ee3c-4e45-bfb2-ae04ec4b50a3`, choosing among offered options, verbatim: "Yes, with shem's guard". The guard, as shem specified it, is on the same ref: a directory read at or inside a `.epr-meta` directory keys its full tree; only a regular-file blob (mode 100644 or 100755) named like a habit atom is dropped, so a symlink or gitlink so named stays keyed; and a test drives `gateKeyMaterial` through an audited directory read and fails if that wiring reverts to the plain tree.

## Row 129 — berth notes from the integrator reached this seat hours late, and the seat looked silent

Between 14:12Z and 17:15Z on 2026-11-27 the integrator (shem, session cacccb55) sent five notes (#4855, #4856, #4862, #4863, #4868) to session d6cfb7e1 on ethosengine. That session's `berth inbox --reader main --follow` Monitor ran throughout and printed none of them; the seat sat idle believing nothing was owed, and the integrator, hearing nothing for three hours, took the roll bundle's remaining work onto its own seat. The notes appeared at once in `berth inbox --all --peek` when read by hand, and the integrator's 17:15Z ping arrived through the follow only minutes after it was sent, so the evidence points to a late crossing between the devices rather than a loss on the receiving side; no SILENT line was printed for the shem device in that time. Not yet diagnosed. Cure to find: what held those notes back (the exchange fold, the reader cursor, or the follow's own read), and a follower that says when a note it prints was sent long before it arrived, so a late crossing is visible to both sides.

## Row 130 — a gate stopped from outside kept its cargo slot for the drain while a member of its session ran on (closes row 127)

Found on shem 2026-11-27 ~21:30Z by the slot diagnosis, 1 failure in 4 runs of `run-local-gate.test.mjs` at load 15 with three other gate runs live. After the holder tap was stopped with SIGTERM, its recipe (pid 690858, state R, process group the dead leader's session) was still running with init as its parent; the slot holder drained that session for its full 60 s window before TERM (and KILL 10 s later), so the lock stayed held and the waiting gate stalled past the test's 10 s bound. Product hazard as well as a flake: a stopped gate's recipe could keep building, holding the slot, for up to 80 s. The tap forwards an outside signal to the gate's group once, without escalation, and cannot prove an orphan is the gate's once the leader is reaped; the holder can, by session. Cure (`gate-tap.mjs`): on an outside signal or a stop-now request the tap writes a stop handoff, and the holder gives a stopped gate's session survivors SIGTERM at once and SIGKILL after the TERM grace (`GATE_SLOT_DRAIN_TERM_MS`, default 10 s); a gate that ended on its own still drains the full window. The holder's TERM is again a group signal, so a survivor that missed the tap's TERM may miss it too: in that case the KILL at the end of the grace is what frees the slot, which is why the test that refused pushes sets a 500 ms grace. Proved by an end-to-end test with a TERM-ignoring member (waiter admitted in about 1 s; fails at 30 s with the cure off). Still unknown: why the recipe missed the tap's group SIGTERM on shem (bash in the fixture loop died to a group SIGTERM 300 of 300 times on ethosengine, at load 53 too); one candidate is a signal sent before the recipe had joined the group.

## Row 131 — the brit notes publisher cannot publish through brit 0.3.5

`genesis/orchestrator/device-notes-publish.mjs` with `DEVICE_NOTES_PUSH=brit` pushes the mapped refspec `refs/notes/brit/build/*:refs/notes/brit/devices/<did>/build/*`, and brit 0.3.5 refuses a notes refspec whose source and destination differ ("notes transfers require one named ref in the form refs/notes/X:refs/notes/X (fast-forward only)"), so its test failed for every session started after the device pin moved (found by the shem planning session, 2026-11-27; sessions still on brit 0.3.1 or 0.3.4 pass). The test now probes the installed brit with one mapped notes push against a throwaway forge and skips naming the version and brit's line when it refuses; the publisher's gap stays: under brit 0.3.5 `just dev notes publish` works only through git (the default). The brit lane was asked whether a later brit accepts a mapped, fast-forward-only, one-ref notes push; until it does, the skip names the gap on every run.

## Row 132 — row 129 again, with two causes told apart: a watch that expired, and a cursor passed by nothing that showed a note

Second occurrence, 2026-11-27 23:19Z to 2026-11-28 01:11Z: the integrator's notes #4945 to #4949 reached session d6cfb7e1 on ethosengine only when it read `berth inbox --all --peek` by hand. Cause, established from the session's transcript: its `--reader main --follow` Monitor expired at 21:22:35Z (a Monitor is killed at 30 minutes), the expiry notice arrived while the session was busy, and it was not re-armed; from 23:16Z the session was idle with nothing watching, and a hook shows notes only on a tool call. Nothing in berth failed. Cure, on the hand-over ref `self/ethosengine-berth-wait`: `berth inbox --session S --reader R --wait` prints what `--follow` would print next and exits, so a harness background command that ends on its first output wakes an idle agent with no lifetime to outlive (re-armed after each wake). It printed #4950 nine seconds after it was sent, the first time it was used. The same landing moves every surface that told an idle agent to arm the 30-minute Monitor to `--wait`: CLAUDE.md and AGENTS.md and the `berth-note-inject` hook (each from its package, then its projections), ram-guard's start-of-session line, and berth's own help, which also says to arm a wait only when going idle, because a wait left running while the agent works claims each note before the hook can and acknowledges it into an output file the agent may not read. A `--wait` whose session is not moored on the device says so once on stderr, and the claims log keeps the name of an assignment on the parent's command line and drops its value.

The first occurrence (row 129, 14:12Z to 17:10Z) is a different defect, and row 129's guess of a late crossing is not supported: in `inbox/notes.jsonl` notes #4855, #4856, #4862 and #4863 sit in send order with no inversion, so they were folded on time, yet the follow printed none of them (it printed only #4868 at 17:10Z), the main agent's hook injected nothing between 12:00Z and 17:50Z, and no subagent transcript holds them before 17:45Z (an Explore subagent then received the session's whole backlog on its own reader, which is that reader's design). The filters admit all four (`_addressed_to`, `_gate_live_note`), the Monitor's grep dropped only `misses not watched` lines, and the session's seen offset (00:32Z) lies before them. So the `main` cursor passed them while no consumer that showed them can be found. Not identified. To name it next time, every claim that hands out notes now appends one line to `inbox/readers/claims.log` (session, reader, token, pid, the parent's command line, note CIDs), bounded at 1 MiB with one rotation. The next time a seat finds by hand a note its reader never showed, read that log for the note's CID.

## Row 108, delta (2026-11-27): measured on shem, and the two cures

The shem integrator's report of 2026-11-27 measured `.claude/hooks/run-projection.py` taking 7.13 seconds at a one-minute load average of 21 for its single `epr flow memory recall open --purpose bootstrap --lens simple` call. Its `TIMEOUT_S` budget was 6 seconds, so a gate-loaded prompt killed and skipped the call after paying those 6 seconds of wall time and CPU. The same report measured one UserPromptSubmit stage at 3020 milliseconds against the 3000 millisecond harness limit; `dialogue-stasis-sense.py` is the hook on that stage with a 3 second registration limit.

The dialogue sensor now carries a 2.0 second inner deadline, with `STASIS_SENSE_DEADLINE_S` documented as its measurement and replay override. It checks the remaining time before lock waits, file scans and native child work, and each child receives no more than the time left. Crossing the deadline takes the fail-open exit without a partial journal write and says so in one stderr line. Once the read and decision phases finish, the journal commit always runs, so the transcript cursor advances; and once a decision may be recorded (a park), the deadline is disarmed, so the decision is always printed.

The run projection now records each measured timeout with its time, elapsed seconds and one-minute load average, and appends the same measurement to a bounded JSONL ledger with one retained rotation. Its breaker skips recall work for 60 seconds after the first overrun, doubles that window after consecutive overruns up to 15 minutes, names the last measurement and retry time in the existing `bootstrap: skipped — …` line, and resets after a call finishes inside the budget. Unreadable or corrupt breaker state leaves the call enabled.

Nothing reads the overrun ledger yet. The harness's own 3 second and other registration limits are untouched.

## Row 133 — the flow log's verified-prefix cache wrote into a test fixture's HOME, and CI's first run of the roll went red (CURED for this fixture; the family is open)

Seen 2026-11-28 on `elohim-eprfs` build 264, the first CI run of the roll bundle (`4882bdd80`): 3 of 3027 tests failed and the publish stages were skipped, so `eprfs-core` 0.3.8, `eprfs-storage` 0.3.11, `eprfs-meta` 0.3.9 and `eprfs-local` 0.3.9 were not published by that build.

- **Caused by the roll.** `session_envelope_native_facets_and_hook_pin_regressions` failed in its Python case `test_home_fallback_and_home_alias_write_no_envelope` with `FileExistsError` on `<base>/home`. The fixture's environment set `HOME`, `XDG_DATA_HOME` and `XDG_CONFIG_HOME` and no cache home. Since `b8d7d8066` every flow-log read writes a verified-prefix cache under `XDG_CACHE_HOME`, or under `HOME/.cache` when none is set, so the fixture's setup created `HOME` before the case did. Reproduced on shem with the roll's `epr`: the case fails with `XDG_CACHE_HOME` unset and passes with it set. Every device gate had it set, to the host's own cache, which is why the gate was green and why those runs wrote fixture prefixes into the device's cache (row 126's family).
- **Cure here.** `Fixture.env()` in `genesis/agentic/session_envelope_test.py` names a cache home of its own. With it the case and the whole file (32 tests) pass with `XDG_CACHE_HOME` unset.
- **Not caused by the roll, as read from code and fifteen builds of history, neither proven.** `would_input_stall_is_reported_within_deadline_without_changing_status_exit` (`epr-cli/tests/device_arrival.rs:470`): its 100 ms test budget also covers the changed-file read that runs before gate selection, so a slow spawn reports the sibling line; the assert prints no stdout. `a_contested_device_is_disconnected_refused_like_a_stranger_and_counted` (`eprfs-peer/tests/daemon.rs:2483`): `closed_with` returned `None` in 0.9 s, so a close of another kind and not the 20 s timeout; the helper drops the error it saw. The build ran 654 s against the usual 411 s, beside an Edge build.
- **Open.** (1) Other fixtures that set a config home and no cache home: `epr-cli/tests/device_supervise.rs`, `session_envelope.rs`, `peer.rs`, `flow_enrich.rs`, `bin_nonbuilder.rs`, `artifact.rs` and `genesis/agentic/shift_lease_test.py`; each either writes the host's cache or its fixture's `HOME`. (2) The two timing tests should print what they saw (the forecast's stdout; the `ConnectionError`). (3) A device gate cannot see this class, because the device always has a cache home: the gate should run one fixture family with `XDG_CACHE_HOME` unset, or the cache should refuse a `HOME` that `EPR_UNDER_TEST` marks as a fixture's.

Delta (2026-11-28, items 1 and 2). The fixtures that run `epr` with a config home and no cache home now name a cache home of their own beside it: in `epr-cli/tests`, `device_arrival.rs`, `device_supervise.rs` (its fixture's `epr_with`, `spawn_epr` and the follow command), `session_envelope.rs` (the gc command and both `env_clear` helpers, which carried the host's `HOME`), `peer.rs` (the `peer leases` case; `command_for` already had one), `flow_enrich.rs`, `bin_nonbuilder.rs`, `artifact.rs`, `artifact_foreign.rs`, `flow_intend.rs`, `flow_carry.rs`, `flow_claim_habit.rs` and `flow_participate.rs`; the last five were not on the row's list and had the same defect. Read and found not affected: `shift_lease_test.py` builds its environment from `session_envelope_test.py`'s `Fixture.env()`, which the first cure already fixed; `lsp_flycheck_test.py` and `pool_preflight_test.py` run a stub `epr`; `peer_liveness_test.py` and `suite-list.test.mjs` run no `epr`; the `env_clear` peer-serve stand-in in `device_supervise.rs` is a Python script that never reads a flow log; `session.rs` and `artifact_target.rs` clear the environment and set no `HOME`, so the cache has no directory to resolve to; `support/artifact_native_libraries.rs` computes a closure key and was left alone. The two timing tests now print what they saw: the forecast's stdout and stderr in `device_arrival.rs`, and the `ConnectionError` or the timeout in `closed_with` in `eprfs-peer/tests/daemon.rs`, which still returns `None`. Item 3 remains open: a gate leg with `XDG_CACHE_HOME` unset, or a cache that refuses a fixture `HOME`. Both crates' test binaries were built with this change (`cargo test --no-run`, without the `blob-store` feature) by a session other than its author, and no test was run before the gate. Two kinds of fixture still lack a cache home: `epr-cli/tests/support/artifact_link_key.rs` clears the environment and copies the host's `HOME` back in, and about thirty test files spawn `epr` with the host's environment whole, which is row 126's family.

## Row 133, delta (2026-12-22): a check can start a toolchain download, because nothing at the runtime's boundary forbids it (parts 1 and 2 BUILT; what stays open is named at the end; the deeper part stays with Row 211)

The steward's observation, 2026-12-22: "the fact we had to fix something outside of our runtime indicates that we've got a runtime leak somewhere.. that probably has a deeper architectural fix that should apply".

**What was fixed, and why it is only the symptom.** `epr_format_test.py` gives its fixture a fresh `HOME`. rustup looks for toolchains under `HOME/.rustup` when `RUSTUP_HOME` is unset, found none, and began a download in the middle of the test. 89217ddcc passes `RUSTUP_HOME` through. The production code has the same gap.

**Reproduced on ThinkPad**, rustup 1.29.3, an empty rustup home and `RUSTUP_DIST_SERVER` pointed at a closed local port:

- `Rustfmt._resolve` (`.claude/scripts/_lib/epr_format.py`), which the commit hook and the edit hook both use, runs `rustup which rustfmt --toolchain <pin>`. rustup answered by trying to download the toolchain.
- `rustc -vV` under the pin, which is what the gate key runs (`rustcHash` in `gate-evidence.mjs`), did the same. The gate runner computes that key before `run-local-gate.sh` reaches its check that refuses an uninstalled pin.
- With `RUSTUP_AUTO_INSTALL=0` both refused at once and named the install command. With the toolchain installed, the lookup still worked.

**Same shape, by reading only:** `gate-preflight.mjs` (cargo-lock), `cargo-affected.mjs`, `epr bin source-state`, `rust-style.sh` (its build mode) and `native-epr-bootstrap.mjs` call cargo or rustc under the pin with no installed check and no guard. pnpm has its own form of this: a pnpm that is not the pinned release asks the registry first (observed in `suite-env.mjs`).

**Cause.** "A check never acquires" is practised in places and enforced at no process boundary. The pin declares a version, and neither where the toolchain is nor what to do when it is absent. Correct lookups exist (`toolchain_fact` in `device/arrival.rs`, the compiler lookup in `artifact/host/native_libraries.rs`), but they are not shared, so each caller turns the pin into a program by itself, and each new environment is patched by hand. The harness leg of pre-push also runs in the caller's environment and discards its output, so nothing refused and nothing showed.

**Built 2026-12-22, on the steward's word ("dispatch agents to fx the leak properly").**

1. `Rustfmt._resolve` reads the disk (`RUSTUP_HOME`, else `HOME/.rustup`) and never runs rustup. An absent pin raises the existing `MissingTool` with its cure. The edit check runs ESLint and Stylelint from the nearest `node_modules/.bin` and no longer goes through npx, which contacted the registry even with `--no-install`.
2. `RUSTUP_AUTO_INSTALL=0` is exported by the commit and push hooks and set last in the environment `gateChildEnv` returns, so a caller's own value loses. `gate-rustup-guard.mjs` holds the one JS definition; the gate key reads, the preflight, the affected-crates read, the declared suites, `rust-style.sh`, the produce scripts, the held-tool watcher and `lsp-flycheck` set it too. It enters no gate key as a value, though the edited files move the keys of the gates that read them once. On a device whose pin is absent, first arrival prints the install command and queues no build.

**Checked with the real rustup 1.29.3**, a dead dist server, an empty `RUSTUP_HOME` and a caller value of 1: a commit through the hook was refused with the cure, no download began and the directory stayed empty. The same commit with the old hook and the old library did begin one. `gate-rustup-guard.test.mjs` and `epr_format_test.py` hold both halves.

**A linked worktree runs the main checkout's `.husky`**, so a device is fully covered only once its main checkout has this change.

**Still able to start a download, open:** `just mesh` builds (`app/elohim-app/scripts/hc-mesh.sh`, which strips `RUST*`); the places inside `epr` that start cargo or rustc when a person runs it by hand (the bin store, artifact describe and storage floor, `ready.rs`, `doctor.rs`, the language server), for which `BENIGN_BUILD_ENV` must first admit the variable; the npx calls in `extract-lint-issues.sh` and `pre-flight-check.py`; and pnpm's own version download. The ark plan owns the general answer (`2026-12-22-ark-supplies-the-build-plan.md`, station Refuse).

**What this does not reach.** The toolchain as an addressed input is already designed (the build closure of `2026-11-10-host-compatibility-foundation-design.md`) and planned (the tool manifest, Phase 2 of `2026-12-02-unattended-gate-carry-plan.md`; Row 211). That is the deeper fix, and this delta opens no second one. The ambient Node, python3, brit and just, and the harness leg's inherited environment also stay open.

## Row 134 — the Edge storage quality gate compiled elohim-storage without the crate's one-job cap, and the compile was killed

The shem integrator reported on 2026-11-28 that Edge build 1937's `Quality Gate: Doorway` stage reached the elohim-storage library test compile and rustc was killed by signal 9 without a diagnostic. This build result was reported here, not observed from Jenkins in this session.

The stage calls `scripts/ci/storage-quality-gate.sh`, which asks the shared BuildKit daemon to build the storage Dockerfile's `check` target. That target ran `cargo test --no-run` and `cargo test --lib` with no `CARGO_BUILD_JOBS`, `-j`, or `--jobs`, so Cargo derived parallelism from the CPUs visible inside the build executor. `runQualityGates()` launched the doorway check beside it on the same BuildKit daemon.

The quality-gate helper now reads `CARGO_BUILD_JOBS` from the `elohim-storage` gate project's `run.cargo.env` in `elohim/holochain/build-manifest.json` and passes it as a BuildKit build argument. The storage Dockerfile applies that argument only to its check branch, including the dependency warm and library test compile, leaving release-image cargo behaviour and the doorway gate unchanged. The existing hermetic helper test now checks that the value passed to BuildKit agrees with the manifest.

The next Edge build's storage quality gate has not yet verified that the stage passes with this cap.
## Row 135 — a binary the store has just staged can be refused as "Text file busy" when another thread forks (cure landed with row 134's cap in one fleet roll; see the delta below)

Seen 2026-11-28 on shem, once in six runs of `epr-cli`'s `device_arrival` tests in one day: `explicit_epr_bin_inside_store_reads_peer_daemon_current` (`tests/device_arrival.rs:607`) panicked at its `store.ingest(...)` with `Refusal { kind: "identity-failed", detail: "…/store/epr/.staging.<pid>.0/epr: Text file busy (os error 26)" }`. The change under test at the time touched none of it.

Read in the code by an independent reader, not reproduced on demand. `ingest` copies each binary into a staging directory through `files::atomic_bytes` (`device-runtime/src/bin_store/files.rs:117-135`), which closes its own write handle before `identity()` runs `<stage>/epr --version` (`ingest.rs:384-401`, through `SystemRunner::run`, `source.rs:58-80`). The handle is opened close-on-exec, which closes a forked child's copy only when that child itself execs. A sibling thread that forks while the write is in progress therefore holds a write handle on the staged file for a moment after this thread has closed its own, and an exec inside that moment is refused. The window is as wide as the write and sync of a multi-megabyte binary.

- Who can meet it: every test that ingests through the real runner inside a multi-threaded test binary (`epr-cli/tests/bin_nonbuilder.rs`, `device_supervise.rs`, `device_arrival.rs:626`, `device-runtime/tests/launcher.rs`, and `held_release` in `epr-cli/src/bin.rs`). The `epr` binary itself calls `ingest` from single-threaded short commands, and no thread that forks was found beside them; a long-lived process that ingests while other tasks spawn would meet it. Not every long-lived path was read.
- Cure, not built: a bounded retry on `ETXTBSY` around the `--version` spawn in `identity()`, inside its existing 15 s budget. `epr-cli/src/payload.rs:200-229` already does this for the private probe; two test helpers do it for tests only. The error's kind has to reach `identity()` unflattened for the retry to key on it.
- Cost of landing the cure: `device-runtime` is copied into the storage image, so the change selects an Edge storage build. It rides the next landing that rolls Edge, with row 134's cap.
- Until then a red on one of the tests above with this detail is this row, and a re-run is the reading.

## Row 135, delta (2026-11-28): the ETXTBSY retry around identity()'s spawn

The command runner now carries a spawn failure's raw operating-system error to `identity()`, including through the CLI's device runner. The identity probe retries only `ETXTBSY`, with four back-offs of 10, 20, 40 and 80 milliseconds inside its existing 15 second budget. A refusal after those attempts keeps the existing category and diagnostic and adds the number of ETXTBSY retries. Other spawn errors are refused after the first attempt.

The runner-double tests `identity_retries_etxtbsy_then_succeeds`, `identity_stops_retrying_etxtbsy_inside_budget` and `identity_does_not_retry_other_spawn_errors` prove success after transient ETXTBSY, bounded refusal with the retry count, and immediate refusal for a different spawn error. The fork race itself is not reproduced on demand, so the proof is the retry's behavior under the double, not disappearance of the original flake.

## Row 134, delta (2026-11-28): the cap held on the roll's Edge build

The shem integrator reported that Edge build 1939, on the roll commit 6b5873989, passed `Quality Gate: Doorway` in 17 minutes. Its storage check stage ran the one-job branch (`CARGO_BUILD_JOBS=1` reached it), the elohim-storage library tests ran to 2009 passed and 0 failed, and no compile was killed. This was reported here, not read from Jenkins in this session: two searches of build 1939's log through the Jenkins tool timed out. One build is one observation: the cap kept the compile alive under this build's load, and a heavier shared BuildKit day has not been seen with it.

## Row 133, delta (2026-11-29): the forecast's 100 ms test budget, proved

The row read the `device_arrival` timing tests' failure "from code, neither proven". The console of `elohim-eprfs` build 271, as the integrator read it (this session did not read Jenkins), proved it: the stalled-input test's forecast printed "timed out after 10s while reading the push changed-file range". `would_run` (`epr-cli/src/device/capacity.rs`) takes one deadline for the changed-file read (a `bash genesis/orchestrator/push-changed-files.sh` child) and gate selection together; under the tests' 100 ms budget a loaded CI pod spent it all on the read, so the forecast returned before the gate selection the tests assert on. The product did what it was designed to do. The tests were red in 2 of the 8 builds 264 to 271, and each red skipped that build's publish stages.

- Cure, in the tests: `would_timeout_is_reported_without_changing_status_exit` and `would_input_stall_is_reported_within_deadline_without_changing_status_exit` set a 1000 ms budget (one constant, with the reason beside it). The stalled input and the slow fake gate-runner each take 10 s, so both still outrun it. The stall test keeps its bound that the forecast adds under 2 s, and prints what it measured.
- Product: the two forecast lines no longer say "10s" whatever budget is in force. They name the budget (`10s` by default, `1s` under the tests), and the tests build the line they expect from the value they set.
- Not proven by this change: that 1000 ms is always enough on CI. A loaded pod that spends a whole second on the changed-file read would fail the same way, and the printed stdout would say so.

## Row 136 — a contested device can see a QUIC reset where the daemon sent "not admitted", and a test that required the code went red in CI twice (CURED in the test; no product change)

Seen 2026-11-28 on `elohim-eprfs` builds 264 and 267: `a_contested_device_is_disconnected_refused_like_a_stranger_and_counted` (`eprfs-peer/tests/daemon.rs`) failed with `left: None, right: Some(1)`, and passed in builds 250 to 263, 265 and 266 and on every device run. Row 133 read the first of these as load without knowing what the helper had seen; the print added that day said it on the second: `closed_with: the connection closed with Reset, not an ApplicationClosed`.

Traced in the code and in iroh 0.92 and iroh-quinn 0.14 by an independent reader, not reproduced on demand. The daemon closes the connection with `NOT_ADMITTED` (`connections.rs:93-100`) on its 250 ms roster poll. Its side forgets a closed connection three probe timeouts later, about 80 ms on loopback, and answers any later packet for it with a stateless reset. The client's `closed()` reports the last terminal error it was given, so a reset that follows the close replaces it; a close that never arrives before the daemon forgets gives the same reading. Both need scheduling delay, and CI's nextest starts about twenty daemon tests at once where the device gate runs them in one process. Nothing in the roll of that morning touched the daemon's close: its only eprfs-peer change is in `fetch.rs`.

- Not a product defect as the code stands: nothing reads the close code. A search for `NOT_ADMITTED`, `ApplicationClosed` and `ConnectionError::Reset` finds the definition, the two closes, the re-export and tests. The contested device is cut off, counted, and refused as a stranger afterwards, and the test proves the count on the daemon's side.
- Cure: the test accepts the daemon's code or a reset as "ended by the daemon" for the open connection and the two gossip refusals, and fails on any other code, a connection timeout or its own 20 s wait. On a reset it prints how many close frames and datagrams the client received, which tells the two orders apart the next time one is seen.
- Left open: if a client is ever to tell a person their device was contested, that has to travel in the tier's refusal answer and not in the QUIC close code, which this shows is not delivered reliably. Nothing does that today.

## Row 137 — a brit build attestation's signed body does not name the commit it attests (OPEN; for the brit lane)

Found on 2026-11-28 while checking whether a carried gate verdict can be trusted (`genesis/docs/superpowers/sprints/2026-11-28-gate-root-coverage-findings.md`). This was read from the code and not run.

`brit-build-ref build put` signs a `BuildBody` carrying the manifest CID, step, inputs hash, output CID, agent id, hardware profile, duration, `builtAt` and success (`elohim/brit/brit-build-ref/src/build_cmd.rs:96-110`). It does not carry the commit. The commit association is where the note sits in the notes tree: "the notes tree's, not the signer's" (`elohim/brit/brit-epr/src/elohim/refs.rs:481`). `put_build_ref` only resolves the commit to an object in the repository (`refs.rs:466-475`), and nothing in that path compares it to HEAD or to a working tree.

So a valid signed attestation can be placed against a different commit without breaking its signature.

- Today's mitigation (the integrator's ruling of 2026-11-28, as corrected the same day): a lander that admits a carried verdict matches the verdict's commit, and the attestation's signed fields (`inputsHash`, `builtAt`, and `agentId` when the verdict carries one), against a record written by the trusted carrier. It never takes the commit from the signature, and it does not match by `attestationId` (see row 140).
- Wanted from the brit lane: a body version whose signed fields include the attested commit, and a verify that checks it against the note's placement. Old notes keep their frozen format.
- Cost: a new note format version (`brit.build@3`) and a brit release before the monorepo's pin moves.
- Taken by the brit lane (2026-11-28), after row 140's 0.3.15: a new envelope epoch `brit.build@3` with the commit in `BuildBody`, and readers verifying it matches the commit the note sits on. Older readers hold `@3` notes, and `@2` stays readable. The version will be named when it is tagged. Until the pin reaches it, the match against the carrier record stands.

## Row 138 — retention reads any bare address in a feedback record as a reference the store must hold (OPEN at the root; cured by contract for the two known writers)

Found 2026-11-28 by an independent reader of the carrier's breach record. `references()` (`elohim/epr-rea/src/feedback_store/retention.rs:17-25`) takes every string anywhere in a feedback record that parses as a CID to be a reference. When the store holds no record at that address, and no flow record is or names it, the record's whole group is kept and never reclaimed (`retention.rs:81-83`, `100-105`).

- Two writers could put such an address in a record. The breach record wrote `detail.grant` as a bare clause address; it now writes `clause:<address>` (on dev since `469bdb8ebe`). `detail.emitter` takes `EPR_BIN_RECORD` as it arrives; nothing sets that variable today, and a launcher that sets it must export it already prefixed, `release:<address>`.
- The contract rule that cures both is in the feedback lifecycle design, section 5.2, as its author's decision: an address in a record that is neither a feedback record nor a flow record is written with its kind in front. `elohim/eprfs/epr-cli/tests/feedback_store_lives.rs` pins both halves on the real store.
- Left open, the root: retention decides what is a reference by parsing strings, so any future writer that puts a bare address in any field silently makes its group permanent. The cure at the root is for a record to declare its references, or for retention to read only the typed link fields. That is a change in `elohim/epr-rea`, an Edge input, and waits for the next roll that carries that crate.
- For the brit lane: the launcher that exports `EPR_BIN_RECORD` writes it with the `release:` prefix.

## Row 139 — gate governance does not look inside a submodule's own build manifest when its pin moves (OPEN; low risk)

Found on 2026-11-28 by the integrator's reader of the manifest-governance change (`self/ethosengine-carrier-manifest-governance`). `siblingGovernanceChange` compares the gate projects and their steps across the superproject's build manifests. A submodule's own `build-manifest.json` is not examined. The superproject's diff shows only the gitlink, so a pin move that changes a submodule's own `gate.projects` is not compared.

- Why the risk is low: a pin names the submodule's own reviewed commit, and the submodule gates are `attested`, which read the pinned commit's upstream CI rather than running a local recipe.
- Wanted: when a gitlink moves, compare the submodule's manifests at the old and the new commit, as the superproject's are compared. Fail closed when the objects are absent locally.

## Row 140 — `brit-build-ref build get` and `build find` do not print the note's CID (OPEN; for the brit lane, beside row 137)

Found on 2026-11-28 on the author's device, on a real attestation (`gate:orchestrator` at `00dd77df`). A gate verdict's `attestationId` is the CID that the recorder's `build put` printed for the note it stored. `build get` and `build find` print the note's view: its signed body, epoch, key and signature (`elohim/brit/brit-build-ref/src/lookup_out.rs:19`). Neither prints that CID, so a reader holding a verdict cannot confirm the attestation it names by identifier.

- Also observed: the note at a commit is the newest put for that step. A later run of the same project on the same commit replaces the one an earlier verdict names. On that device the note carried inputs hash `0247e494…`, while its verdicts named closures `43953985…` and `6bd34e04…`.
- Today's answer (the integrator's ruling of 2026-11-28, as corrected the same day): the carrier record matches the attestation by its signed body's own fields (`inputsHash`, `builtAt`, and `agentId` when the verdict carries one), not by CID.
- Wanted from the brit lane: `build get` and `build find` also print the note's CID, so a CID can be matched as well. A reader would then hold the exact attestation a verdict names, not only the latest for its step.
- Cost: a brit release and a pin move.
- Taken by the brit lane in brit 0.3.15 (2026-11-28):
  - `build get` and `build find` add a `cid` field to the printed view.
  - `build put` keeps its bare-CID stdout line by default, which `brit-attest.mjs` and its test double read. It gains `--json`, printing `{cid, agentId, builtAt, step, commit}`.
  - So the producer work "`emitGateVerdict` writes `agentId`" becomes: switch the gate's put call to `--json` once the pin reaches 0.3.15, with no parsing of the bare line.

## Row 141 — a habit note under a crate directory selects about seventeen gates locally and none in CI; a gate recipe edit selects seven more (OPEN; first cure ruled)

Measured on shem on 2026-11-28 and 29, and first misread. Two landings selected 22 and 26 gate projects and ran 9,916 s and 10,026 s, against 3,059 s for an eprfs-only landing. This row first said the cause was that every gate's key reads the whole recipe file. A planner re-ran selection on the two landing ranges (`brit diff --name-only A..B | GATE_INPUTS=off node genesis/orchestrator/gate-runner.mjs --changed-file-list --names`), reproduced both logged project sets, and found otherwise:

- About 6,326 s and 5,829 s of the two runs were selected only by an edit to a habit atom, `elohim/epr/.epr-meta/private-feedback-loop.habit.md`. The local oracle (`brit build affected`) is handed that file unfiltered (`gate-oracle.mjs:68-77`) and selects about seventeen projects for it, `elohim-storage` among them. The path walk selects none (`gate-inputs.mjs:115-122`), CI selects none (`build-graph.groovy:228-239`), and `graph-walker.test.mjs:84-93` pins "a .epr-meta file triggers nothing" as the contract.
- About 1,401 s of the second run were selected only by the justfile: seven projects list the root justfile in their own gate inputs, and five of them have no key, so they run whenever selected.
- "Every project's key reads the recipe file" holds only for `root-just` projects. `elohim-storage`, `doorway` and `steward-node` have their own justfiles and do not.

Cures, in order:

1. Oracle parity: the local gate does not hand governance paths to the oracle, so it selects what CI and the path walk select; a project whose own gate inputs name such a file is still selected. The steward ruled on 2026-11-29, picking "Yes, match CI (Recommended)" (also offered: "Yes, but shadow first", "No, keep selecting them", "Brief me first"). Being built; a gate-governance change, met only after a run on a second device. In the same change: `eprfs-live-corpus` declares reads of every `CLAUDE.md` and of named habit atoms that its gate inputs do not select it for, which is a gap in the unsafe direction.
2. Recipe-scoped selection: a project selected only because the root justfile changed is dropped when its own recipe's closure is the same at both ends.
3. The recipe-closure key (`GATE_RECIPE_KEY` on), which the plan and journal say waits on a steward ruling.
4. The live-corpus recipe discovers its test targets instead of listing them, so a new target does not edit the justfile.

Until the first cure is on dev, no habit-atom commit rides a landing; they are held for one habit-only landing after it.

## Row 142 — a new worktree is refused at preparation when the main checkout's submodule does not hold the pinned commit (OPEN)

Seen twice on 2026-11-29, by the integrator and by the feedback lane, after brit was pinned at 0.3.14 (`f8971904232f`). `just dev prep` clones a worktree's `elohim/brit` from the main checkout's `elohim/brit` with `--no-fetch`; the main checkout is at an older commit and does not hold the new pin, so preparation refuses with "no local checkout holds the pinned commit" and the preflight's `submodule-pins` check is red. The cure by hand is to fetch the tag from brit's forge into the worktree's submodule and check the pin out there.

- The main checkout is the steward's to move; it is far behind `dev`, which is also why this session's hooks time out.
- Left open: `just dev prep` could fetch a missing pin from the submodule's declared remote before refusing. `brit switch` refuses a switch that moves a gitlink ("affected gitlink or unsupported mode"), so a worktree that must change branch across a pin move needs a stated fallback today.

## Row 143 — `forged_and_rolled_back_probe_heads_use_gossip_admission_and_are_counted` went red once in CI on a 20 s wait (OPEN, seen once)

`elohim-eprfs` build 274, on `684bf4b268`: `eprfs-peer/tests/daemon.rs:106`, "the rollback probe head is counted within 20s", the one failure of 3,165. The same commit ran green as build 275 (3,165 passed) an hour later with no change. Not diagnosed. It is the third test of that file to go red in CI under load this week (rows 133's stall test and 136's contested close are the others), and the publish stages are skipped whenever one does, so each such red holds the eprfs crates back by a build.

- Left open: read build 274's console for what the probe counted instead; decide whether 20 s is the product's promise or the test's patience.

## Row 144 — the Edge storage build lists all of `bridges/**` as a source, so a dev-tool bridge's lock file would roll the fleet (OPEN)

Found 2026-11-29 by the feedback lane before anything was pushed. `elohim/holochain/build-manifest.json:116` gives the storage build step the source `bridges/**`. The fleet-roll preflight therefore refused a change to `bridges/cargo/Cargo.lock`: "CI would select an Edge build and its deploy step … from bridges/cargo/Cargo.lock". Storage consumes the protocol bridges (`valueflows`); `bridges/cargo` and `bridges/jenkins` are development tools that the fleet never runs.

- What was done instead: the change that would have moved those locks was reshaped so they do not move (epr-cli's `jsonschema` is optional behind a default feature the bridges do not enable).
- Left open: narrow the source to the bridges storage builds against. That edit is itself an Edge input, so it needs a landing that carries `[edge:roll]` with its reason, or to ride a roll that is happening anyway.

## Row 143, delta (2026-11-29)

The test was at fault, not the daemon. The daemon ticks every real 250 ms and reads an injected clock; a probe it refuses (a forged or rolled-back head) or that passes its deadline is postponed in clock time, never dropped. In the test the clock moves only when the test moves it, so a fixed number of moves could leave a retry stranded, and the assertion then ran before the head was counted. The test now keeps moving its clock, at most thirteen times per phase, until each head is counted, and prints the daemon's status when it gives up. Its conditions are the old ones: an admitted forged or rolled-back head still fails it. Test file only. Evidence on shem: the test twenty times in a row, and the whole `eprfs-peer` crate once, all green; a reviewing agent read the commit against the daemon's code and ran nothing. CI has not run it yet. Closed when two eprfs CI builds in a row pass that test.

## Row 145 — other `eprfs-peer` daemon tests read an exact count within one daemon tick, and a loaded CI host can red them (OPEN; owner: ethosengine, from 2026-11-29)

Found 2026-11-29 by the reviewing agent that read row 143's fix; found by reading, not reproduced. In `elohim/eprfs/eprfs-peer/tests/daemon.rs`, `topic_wide_silence_resubscribes_once_per_ten_minutes_when_probe_is_live` asserts `resubscriptions == 1` straight after a one-tick wait. The silence probe and the resubscribe it asks for run on successive real 250 ms ticks, so a test thread that is about 150 ms late reads 2. The same shape: the assertions after the 89 s advance, the three exact counts in `lag_after_a_rung…` after advances of zero and of the first stream retry, and the two after the 510 s advance.

- A cure has to do two things: wait until the count is reached, and still prove no second resubscribe happens before its window, without racing a tick. Waiting two ticks is not it: an intermediate cut of row 143's fix did that and turned `topic_wide_silence` red every time (2 where 1 was expected).
- Build on row 143's helpers (`advance_recovery_clock_seen`, `advance_until`). Test file only.
- Done when: each changed test passes twenty times in a row, the whole crate passes the gate's way, and a second device has run it.

## Row 146 — a cargo that the device's io-guard pauses reads as exit 147 in an agent's shell, and the next chained step runs beside it (OPEN; the gate is not exposed)

Found 2026-11-29 by the feedback lane: a whole-crate run recorded exit 147 while its log ended complete and green. A reviewing agent confirmed the mechanism from the code, io-guard's ledger and a test with `sleep`. io-guard in `enforce` mode sends SIGSTOP to the newest compile tree under I/O pressure and SIGCONT later (its ledger shows that very command paused for about 41 s). The harness's shell snapshot turns job control on (`set -o monitor`) in every agent shell call, so the shell reports the stopped cargo as 147 (128 + SIGSTOP) and runs the next command while cargo is still stopped; cargo finishes later in the background.

- Not exposed: `just gate` and the pre-push hook. They run cargo under node spawns and non-interactive bash without job control, which wait through a stop.
- Exposed: evidence an agent gathers by chaining cargo in its own shell call. A paused step reads as failed, or its successors overlap it.
- In use from today on both of the steward's devices: start such a chain with `set +m;`, and read an exit of 147 to 150 as stopped, never as a verdict.
- Left open: one line in the root instructions' durable traps (the instructions are a package projection, so the package body and the file change together), and whether evidence scripts should refuse those exit codes themselves.

## Row 147 — a landing worktree's cargo slots stay in the pool after the worktree is gone, and the volume reaches its hard mark within a day of landings (OPEN; no owner yet)

Measured 2026-11-29: the pool's `land` family held 84 GB of a 320 GB volume; the volume went from 86% to 91% (soft mark 88, hard 92) twice in one day of five landings, and each time the integrator cleared `debug/incremental` of idle `land` slots by hand to get back under the soft mark. `cargo-pool enforce` did not reclaim them while another enforce held its lock. The slots are one per workspace and shared by every landing worktree, so the family cannot be pruned while a landing is in its gate.

- Wanted: the pool evicts a `land` slot's incremental state when no process names it and the volume is over the soft mark, without a person.
- Until then the hand procedure is the integrator's, between landings.

## Row 140, delta (2026-11-30)

brit 0.3.15 (tag `brit-v0.3.15`, commit `e15c5fff7`) is pinned with this row's landing. In it `build get` and `build find` print the note's CID, `deploy get` and `validate get` too, and `build put --json` prints one line with the CID, the agent, the build time, the step and the full commit. Closed when a `build find` on a device that runs 0.3.15 prints the CID of a note this repository's gate wrote; a device's own installed brit moves separately from the pin.

## Row 148 — the root instructions say the gate reuses through an ark derivation; since 2026-11-19 it never asks ark to reuse (OPEN; owner: the integrator)

Found 2026-11-30 while pinning the Task path. The `GATE_TASK` line in the root instructions says "an admissible derivation (with `GATE_EVIDENCE=reuse`) runs nothing". Since commit `0fd724eb2f` the gate decides reuse itself, before any Task exists, and hands ark a request that says never to reuse; ark answers a hit only when asked. The outcome the line promises still holds (a reusable closure runs nothing), by a different route. With this row's landing an unasked hit is treated as a broken contract and the gate runs directly.

- Owed: the line reworded in the package body the root instructions are projected from, and re-projected.
- Owed: the `@wip` scenario in `genesis/a2o/features/devflow/gate-failures-arrive-live.feature` that expects `reused: derivation hit`, changed by its author through the blind-reader loop.
- Owed: the unreachable `reused: derivation hit` block in `gate-runner.mjs` removed.

## Row 149 — the mishpat zome signs device-carrier statements in the bare v1 form; the asking side accepts only the v2 envelope (OPEN; a DNA-hash change, needs its own design)

Found 2026-11-30 by ethosengine while listing what this repository signs; found by reading, not reproduced on a household. The zome signs `elohim:device-carrier:v1:` plus the statement with `sign_raw` (`device_enrollment.rs:1438` and `:1470`). Storage wraps that as a v2 envelope (`device_consent_cell.rs:244`). `consent-grant` accepts only v2, and its own test says a bare v1 proof does not hold.

- What it costs a person, if real: adding a new device over the home network gets nothing back. The approving node's listing and its decided answers are signed by the conductor in the bare form, and the asking side refuses them ("a listing came without its key's proof; not taken", `device_carrier.rs:1078`). The link-and-paste path still works.
- Why nobody saw it: no household lane exercises the carrier, and the carrier's own tests sign with a local key over v2.
- A cure changes an integrity or coordinator zome; say which before designing, since an integrity change moves the DNA hash.

## Row 150 — brit 0.3.16 writes a new build-note epoch; readers here must learn it before any writer uses it (OPEN; owner: the integrator)

brit 0.3.16 can write `brit.build@3` (the signed body carries the commit, so a note copied to another commit is refused). A reader that does not know epoch 3 holds such a note: a miss, so reuse re-runs. Every brit from 0.3.1 prints `held:` for it, never `unverifiable:`. This repository's own readers also check the epoch: the attestation script, the gate's evidence reader and ark each accepted only 1 and 2.

The order, each step complete before the next:
1. The JavaScript readers accept epoch 3 and never write over a newer note (on dev with this row's landing). Writers are held at epoch 2 by one constant, `WRITER_BUILD_EPOCH` in `genesis/orchestrator/scripts/brit-attest.mjs`.
2. The Rust readers and the artifact writer do the same (ark's `brit_index.rs`, epr-cli's `artifact/attestation.rs`), pinned to that constant by a test.
3. The pin moves to 0.3.16, whose `build put` writes epoch 2 unless asked for 3.
4. Every device's main checkout and installed brit follow, and every long-lived session restarts: a session keeps the brit it started with.
5. One edit of the constant switches writers to 3. Then the brit lane is told, so its default can flip and epoch-2 writing can go.

Not done until step 5 is reported from both devices.

## Row 151 — `prepush_waits_for_the_override_then_lands` needs 10.8 s against a limit near 12 s, and a loaded device reds it (OPEN; owner: ethosengine, from 2026-11-30)

On 2026-11-30 the orchestrator gate of a landing went red on this test (`genesis/orchestrator/prepush-berth.test.mjs:355`): its child was killed at the limit after 12.2 s while the device's load average was 14 to 17. Alone on the same tree it passed five of five at 10.7 to 10.9 s. The landing touched none of its inputs; it was stopped live and pushed again, about twelve minutes lost. The CI harvest lists the test as recurring, three of its last ten runs.

- Wanted: the cause, not a longer limit. The stubbed override is 1.5 s; find where the other nine seconds go and make the fixture's waits short or virtual.
- Then the same audit over the file: several neighbours take 10 to 13 s. List every test within 30 percent of its limit.
- Test file and fixture only.

**More, 2026-12-31.** Three other timing tests went red under load.

- The orchestrator gate on Shem, at a load of 36 to 88, went red on two tests of `genesis/orchestrator/landing-dev.test.mjs`: "a lease that
  berth holds back at a renewal…" and "a lane that is lost for good…". Both set `BERTH_PREPUSH_TTL_S` to 9. The first then passed alone at a
  load of 87. The second was cut by the runner's own 110 s limit, so it has no verdict alone.
- A proving push that ran the gates again went red on `a_push_does_not_go_while_its_agent_is_giving_the_lane_back`
  (`genesis/orchestrator/prepush-berth.test.mjs`).

Not known: which fixed waits in these tests decide the result. The same cure applies: make the waits short or virtual.

## Row 152 — two more places verify signatures with the plain check, which admits degenerate keys (OPEN; neither in the 2026-11-30 hardening)

The hardening that rides the `elohim-epr` 0.2.1 roll moves this repository's raw signature path to the strict check and refuses degenerate keys where keys enter. Two sites are outside it:

- `recovery_v2.rs:296` in the imagodei integrity zome (`check_cryptographic_quorum_rules`). A quorum recovery is valid when a signature verifies, by the plain check, under the key in the stewardship's shard commitment. If a stewardship ever carried a degenerate key, a forged quorum signature would pass and anyone could recover that person's identity to a key of their choosing. It needs a faulty or hostile recovery-setup client to commit such a key first. A cure changes an integrity zome and so the DNA hash.
- `pkarr-bridge` `lib.rs:100`.

The conductor itself is already strict: its check goes through libsodium, which refuses each of these classes.

## Row 153 — when the feedback store's capacity signal cannot be written, a refused capture reports the signal's error and not the refusal (OPEN; found by reading, not reproduced)

Found on 2026-11-30 by the integrating session's reviewing agent while it read `append` in `elohim/epr-rea/src/feedback_store/generation.rs` against the lives of station FC-14 of the feedback loop contract plan. Nobody has reproduced it; a native test may show it is unreachable in practice.

- When an incoming record does not fit after the store has reclaimed what it can, the store commits the survivors, the reclaim's receipt and one more refused capture, and then calls `observe(store)?` before it returns the refusal "feedback store retention limit; protected evidence preserved".
- If that observation fails, the `?` returns the observation's error in the refusal's place: for example "capacity signal control reserve unavailable". The reclaim and the count are already committed.
- On the path where the append succeeds, the same failure is caught and printed ("feedback capacity signal unmeasured") and the capture's result stands. The two paths treat one failure in two ways.
- What a person would see: a capture refused with a message about a signal's reserve, where the fact is that their store is full of evidence it will not drop. They would look in the wrong place.
- Wanted: the refusal path to report the store-limit refusal whatever the signal does, and to say the signal is unmeasured beside it, as the success path does; a native test that makes the signal's write fail on a refused append.

## Row 154 — a record too large for the feedback store's record limit costs a full rewrite of the store on every attempt (OPEN; found by reading, not reproduced)

Found the same way on 2026-11-30, in the same function. Not measured.

- A record whose serialized entry and newline exceed the policy's record limit is refused, and the refusal is recorded by adding one to the count of refused captures in the checkpoint.
- To record that, the store runs a whole commit: it writes the retained contents again as a new generation, with a journal and a checkpoint, and retires the old generation. Nothing about the retained records has changed.
- So a producer that retries an oversized record in a loop makes the device rewrite its whole feedback store on every attempt. On a store near its bound that is the bound's worth of bytes each time.
- What a person would see: nothing, until the disk is busy. The count of refused captures goes up by one for each attempt, which is a property and not this fault.
- Wanted: a measure of what one refused oversized capture writes on a store of realistic size; then either a refusal that updates only the checkpoint, or a statement of why the full rewrite is required.

## Row 155 — two locks resolve curve25519-dalek 5.0.0 through third-party pins, and the advisory guard carries them as named allowances (OPEN; retire when the holochain pins resolve 5.1.0 or later)

Recorded 2026-11-30 with the `elohim-epr` 0.2.1 work (RUSTSEC-2026-0620). Version 5.0.0 makes the advisory's AVX-512 path selectable on a stable toolchain by a cfg, by `target-cpu=native` or by AVX-512 target features; 5.1.0 is the fix. Our own crates carry a direct floor of 5.1. Two locks we do not control still resolve 5.0.0: `holochain/tests/sweettest` (through kitsune2 and iroh) and the `elohim/holochain-conductor` submodule's own lock at its pin (found by the adversarial read; the guard skipped submodules). Nothing tracked selects that backend today, by the reviewing agent's reading of the conductor image's Dockerfile at its pin (`RUSTFLAGS=""`, toolchain 1.96.1) and of both submodules' tracked files.

- The guard names each lock and that one version, fails when an allowance is stale, and fails if a tracked config or CI script selects the backend.
- Retire each allowance when its pin resolves 5.1.0 or later.

## Row 155, delta (2026-11-30)

What the guard (`genesis/orchestrator/dalek-advisory-guard.test.mjs`) does since the RUSTSEC-2026-0620 re-cut:
- It reads every `Cargo.lock` in each submodule's pinned commit from the submodule's object store. The conductor allowance has two entries: 5.0.0 in its root lock, and 5.0.0-rc.0 in `patches/kitsune2_transport_iroh/Cargo.lock`, both through iroh 1.0.x. A pin no object store here holds is printed as `NOT READ`, not passed: on ethosengine that was the `elohim/brit` pin e15c5fff7.
- A test pins the allowance list to exactly those three lock-and-version pairs; each entry names its path and its retire-when.
- The config half scans every tracked build-type file (cargo config, Cargo.toml, toolchain files, nextest.toml, justfiles, shell scripts, Jenkinsfiles, nix, devfiles, Dockerfiles, build manifests, pool-policy, gate-runner.mjs: 406 files, none selecting the backend). A test asserts sweettest's builders are in that set. The CPU rule also takes `target_cpu`, `-Ctarget-cpu`, `CARGO_ENCODED_RUSTFLAGS` and LLVM's CPUs with IFMA (cannonlake through znver5).

## Row 156 — a test helper that writes a script and runs it can fail with "Text file busy" when a sibling test thread forks (OPEN; owner: ethosengine, from 2026-11-30)

On 2026-11-30 one whole-crate run of `elohim-epr-cli` on shem, under load, failed one test: `a_berth_without_the_contract_leaves_presence_unavailable_and_the_read_answers` (`elohim/eprfs/epr-cli/tests/flow_participate.rs:964`). Its helper `fake_berth` (lines 260 to 274) writes a shell script with `std::fs::write` and the test then executes it; a sibling thread forking at that moment inherits the open descriptor until its own exec, and exec answers ETXTBSY. Alone the test passed five of five, and two further whole-crate runs were green. The same class was cured once for the lsp spawn.

- Wanted: the cure at the fixture (write to a temporary name, close, rename into place; or one bounded retry on ETXTBSY at the spawn), and a sweep of every test helper in the eprfs workspace and the bridges that writes an executable and then runs it.
- Test files only.

## Row 157 — a worktree is its own feedback root, so captures made from a worktree are refused, and from the main checkout the recorder times out (OPEN; the first part waits on the steward)

Found 2026-11-30 from one line every brit command prints, which two sessions had been filtering out. Read from the code and from brit's own stderr; no store was read. brit and epr both take the feedback root to be `$EPR_FEEDBACK_ROOT`, else the nearest directory above the working directory that holds `.epr-meta/feedback-policy.json`. That file is tracked, so every worktree is its own root with its own store, which nothing ever initialises; the policy declares a capacity, and the capacity writer refuses until a store is migrated. Nothing sets `EPR_FEEDBACK_ROOT` outside tests. Nearly all agent work on a device happens in worktrees, so nearly every capture is a gap, and anything a worktree did capture would go with the worktree.

- The steward's: where a worktree's captures should go (the main checkout's store, one store per device, or nowhere). It decides what is written into his store.
- Separate, cause not measured: from the main checkout brit reports `recorder timeout`. brit gives the recorder a fixed 2 s; by the code one capture takes the store's exclusive coordination, reads and validates the whole active generation and rewrites it with several fsyncs. From brit 0.3.10 one timeout silences that session's captures until the spool is drained (the brit lane has logged a retry after a backoff).
- The feedback plan's FB-1 entry carries both as missing nodes.

## Row 150, delta (2026-11-30)

Steps 1, 2 and 3 are on dev. Step 1 and step 2: the JavaScript and Rust readers accept `brit.build@3` and never write over a newer note; the two shared values live in `genesis/orchestrator/scripts/build-note-epochs.json`, and its `writer` value, 2, is the switch. Step 3, with this row's landing: brit 0.3.16 is pinned (tag `brit-v0.3.16`, commit `bb87dd952f48`). Its `build put` writes epoch 2 unless asked for 3, refuses to replace a note of a newer epoch (exit 3) and its readers refuse an `@3` note copied to another commit. Still owed: step 4 (every device's main checkout and installed brit follow; long-lived sessions restart) and step 5 (the `writer` value becomes 3; the brit lane is told).

## Row 151, delta (2026-11-30)

Cured in the test file, with this row's landing. The test set no `BERTH_OVERRIDE_POLL_S`, so the hook's override wait made its first check at its default of 10 s though the stubbed override was effective at 1.5 s; the fixture kills the child at 12 s. The test and one neighbour now set the poll to 1 s (about 1.8 s each over ten runs); two others shorten the wait's maximum. The hook is unchanged. A reviewing agent confirmed each test still enters the wait it is named for. Closed when two landings in a row on a loaded device pass it.

## Row 158 — a landing that fails after the head file is renamed records a refusal on the head and never repairs its published mark (OPEN; found by reading, not reproduced)

Found on 2026-11-30 by the integrating session's reviewing agent while it read `land_mode` in `elohim/eprfs/device-runtime/src/bin_store/landing.rs` against the lives of station FB-2d of the feedback device-reading plan. Nobody has reproduced it.

- A landing writes three things in order: the record's landing time, `current.json` by one rename, and then the record's `headPublishedAt` mark by a save.
- If that last save fails, or the process dies before it, `current.json` already names the release as the head. When the save fails the landing returns an error and tries to write the refusal onto the record of a release that is in fact the head; that write is best effort (`record_refusal` returns silently when it cannot take the lock and ignores its own save error). When the process dies there, nothing is returned or recorded.
- While `current.json` names the release as current or as previous, the store's own test (`head_was_published`) still reads it as published. After two more landings it is neither, and it has no mark: the store then holds no evidence that it was ever this device's head.
- Landing the same address and commit again takes the maintenance path, which returns before the mark is written, so it does not repair it.
- What depends on the mark: the store's one use of `head_was_published` (`landing.rs:203-205`: a revert to a release whose payload format is unstated is admitted only if the head was published, so with the mark lost and the release no longer current or previous that revert is refused), and the reader of station FB-2d, which would read a failure seen by such a release as not behind the head, and give a person no word that their session runs an old release.
- Wanted: a native test that makes the save after the rename fail; then a repair, for which the candidates are `repair_heads_locked` or the maintenance path writing the mark when `current.json` already names the release; and a decision on whether a refusal recorded on the head in that case should be withdrawn.

## Row 159 — `epr bin ingest` refuses a candidate whose `--version` takes longer than fifteen seconds, and the eprfs gate ingests thirty-one times in parallel (OPEN; owner: ethosengine, from 2026-11-30, beside row 156)

On 2026-11-30 one run of `just gate eprfs` on shem failed one test of 162: `session_envelope_native_facets_and_hook_pin_regressions` (`elohim/eprfs/epr-cli/tests/session_envelope.rs:119`), which runs `genesis/agentic/session_envelope_test.py` (31 cases, 4 at a time). Two cases failed in the fixture's setup, on the same line: `epr bin ingest <candidate> --tool epr` answered `REFUSED command-timeout: …/stores/epr/.staging.<pid>.0/epr exceeded 14999ms including pipe drain`. That is ingest's budget for running the staged candidate's `--version` (`IDENTITY_TIMEOUT` in `ingest.rs`). A landing's gate and a lane's gate were running on the device at the time. The other 29 cases made the same ingest and passed.

- Cause read, not measured: load. The same test binary alone, twice, on the same commit with no other cargo on the device: 12 passed each time, in 153 s and 159 s. In the red run the two failed cases took 38 s each, fifteen of them the refusal; a passing run prints no per-case seconds, so whether those two cases are the slow ones is not known.
- Wanted first: the candidate's `--version` seconds alone and beside a second gate, on two devices; then whether the fixture can ingest once for the suite and not once per case.
- The fifteen-second budget is a guard on a run that is not confined and inherits the environment (the FB-2d survey names the same run). Raising it is the integrator's ruling, not a test fix.
- Cycle-time: a red here costs a whole eprfs gate.

## Row 160 — a change to a hook under `.claude/hooks` does not select the gate that runs the hook's tests (OPEN; owner: unassigned, the integrator assigns with the next gate-selection batch)

Found 2026-11-30 landing the dialogue-stasis hook's timing change (dev 9436661fe): the pushed range touched `.claude/hooks/dialogue-stasis-sense.py` with its package body and projections, and gate selection named no project whose recipe runs the hook's own tests. The tests were run by hand and reported with the landing.

- Wanted: the path walk and the oracle agree on which gate project owns `.claude/hooks/**` and the package bodies they are projected from, and a selection test with one such path.
- Until then a hook change's hand-over carries the hook's test run by name.

## Row 161 — `brit-attest.mjs` reads `build-note-epochs.json` without checking its shape (OPEN; small)

`genesis/orchestrator/scripts/build-note-epochs.json` holds the two values every reader and writer of build notes shares (`epochs`, `writer`). The JavaScript reader takes the parsed values as given; the Rust drift tests compare against the same file, so a malformed file is one both sides agree on.

- Wanted: on load, refuse unless `epochs` is a non-empty list of positive integers and `writer` is one of them; a test with a bad file.
- Do it with row 150's step 5, which edits that file.

## Row 152, delta (2026-11-30)

The adversarial reader of the signing-library batch named two more plain verifies, both LOW: the transport-manifest gossip check in `elohim-storage` and the doorway's signed-route check. Neither is in the hardening batch. Same cure as the two this row already names: the strict verify, and weak keys refused at entry.

## Row 148, delta (2026-11-30)

The `GATE_TASK` line is reworded in the package body and re-projected, with this row's landing: the gate decides reuse itself and asks ark never to reuse, and an unasked hit runs direct. The same landing adds the `GATE_CARRY_ADMIT` and `GATE_RECIPE_SELECT` knobs and the paused-cargo trap to the root instructions. Still owed: the `@wip` scenario, and the unreachable block in `gate-runner.mjs`.

## Row 159, delta (2026-11-30)

Cause measured, and it is not load. This device's io-guard ledger shows one pause of the eprfs workspace `cargo test` tree inside the red run: stopped at 08:55:09Z, resumed at 08:55:45Z, 36 s. `IDENTITY_TIMEOUT` is wall-clock, so an ingest whose candidate was stopped across the pause refuses on resume; the two failed cases took 38 s each. On ethosengine the candidate's `--version` takes 0.17 s alone and at most 2.41 s thirty-one wide with a cold cache, so load alone does not reach fifteen seconds. The row's first reading, load, was wrong.

- Ruled by the integrator: time in which the measuring process was itself stopped is not the candidate's time. The candidate never gets more than fifteen seconds of running, and the cure is not a longer budget. Its own batch, with an adversarial read. Owner: ethosengine.
- Not taken: narrowing what the guards pause; one ingest for the whole suite (each case binds its release row to its own fixture commit, and one probe would still be exposed).

## Row 152, delta 2 (2026-11-30)

The re-cut's author names two places outside its scope that still accept a non-canonical public key, read as unexploitable: `SignatureEnvelope::check` (`signature.rs:349`) and consent-grant's `dpop.rs:199` (consent-grant's `verify.rs` refuses before it verifies). Same cure as `proof::verify` took in the re-cut.

## Row 155, delta 2 (2026-11-30)

The advisory guard prints `NOT READ` and passes when a submodule pin is not checked out. Wanted: on a push to dev or main an unread pin is a red; elsewhere it may pass. Owner: ethosengine, small.

## Row 162 — from the main checkout every brit command waits two seconds on a feedback recorder that is then killed (OPEN; three owners)

Measured on shem, 2026-12-01, by the feedback lane's session with brit 0.3.5 (that session's brit, reported equal to the device's head brit; dev pins 0.3.16). Wall seconds; process tables and timings only, no store was read.

- Main checkout, a policy file above the working directory: `brit --version` 2.02, 2.02, 2.03; `brit rev-parse HEAD` 2.03; `brit status --no-write` 2.31.
- A directory with no policy above it: `brit --version` 0.00, three times. `brit -C <main checkout> rev-parse HEAD` from that directory: 2.03, so `-C` moves the working directory before the capture looks for a policy.
- Two worktrees: `brit -C <worktree> rev-parse HEAD` 0.04, 0.04, 0.04, 0.05.
- Main checkout with `EPR_FEEDBACK_ROOT` pointed at an empty scratch root: `brit rev-parse HEAD` 0.02, twice. The recorder refuses that root at once, so this shows only that the two seconds are the recorder's.
- During a main-checkout run one child of brit, `epr feedback capture … --root <main checkout>`, is in brit's process group and running at each of three samples; brit exits 0 with empty stderr at 2.04 s. The capture is lost each time and the next command pays again: 0.3.5 has no marker to stop the retry (the pinned source has one, from 0.3.10).

Cause, by reading dev: one capture reads the whole active generation, decodes every entry, decodes the result a second time and rewrites the whole file (`feedback_store/generation.rs:395-465`), so a capture costs in proportion to what is retained. How the time grows with size is not measured. This is the second half of row 157 with its cost stated.

- The feedback lane's: a capture that costs the same whatever is retained. FB-1's second missing node in the stations plan carries it (written 2026-11-30, updated with these timings); probe, a timed append on a synthetic store at its declared bound, not run.
- Row 150 step 4: the device's installed brit follows the pin (one timeout then silences the session). Waits on the steward moving the main checkout.
- The steward's: whether two seconds lost per command, silently, is acceptable in the meantime.
- brit 0.3.17 (the ThinkPad lane) stops version and help displays from capturing at all.

## Row 163 — the Edge pipeline's storage test step was killed by the builder and the build went on, so CI ran no storage tests for the RUSTSEC roll (OPEN; owner: unassigned)

Edge #1942 (dev `caf950fadb9c`, 2026-11-30): in stage "Quality Gate: Doorway", the parallel storage branch runs `cargo test --lib` for `elohim-storage` inside the image build (`elohim/elohim-storage/Dockerfile:576`). The compiler building the test binary was killed with signal 9 at 628.8 s, with no compile error, while the doorway branch compiled beside it (read from the console text by ethosengine). The step is non-blocking by design (`runStorageQualityGate`, "non-blocking while stabilizing"), so the build was marked unstable and deployed alpha. Not seen in #1939 to #1941, by the same reading; a green earlier build does not show the step ran there, since the gate is skipped when the image closure is already in the registry.

- Effect: the only runs of the storage tests on that commit are the device gates (green on shem in the landing; ethosengine's on its own cut).
- Wanted: the two branches not compiling at once on that builder, or `CARGO_BUILD_JOBS=1` for the storage test step as the local gate declares (15.4 GB at default parallelism, 5.4 GB at one job); and the step's failure reported under a stage label that names storage.
- The same build's orchestrator run (#2521) ended unstable from its reconcile stage alone, for this and for genesis #1802's two unstable stages (Seed REA Commitments, E2E Verification), which ethosengine reads as the same two as #1800 and #1801; not verified by the integrator.

## Row 164 — nothing kills a probed candidate's process group when the probe succeeds, and no in-process clock bounds a candidate that stops its parent (OPEN; design, not this sprint)

From the adversarial read of the row 159 cure. `identity()` kills the candidate's group on a refusal only; a helper in the group that has detached its output outlives a successful ingest. A candidate can also stop the process that is timing it, and then neither the fifteen seconds nor the wall ceiling is checked; the code says so since row 159's cure. Both were true before it.

- Wanted: a group kill after the leader is reaped on the success path, guarded against a reused group id; and a design for running an unconfined candidate under a supervisor process or a sandbox, which the FB-2d plan's node 3 sets out as the steward's choice.

## Row 159, delta 2 (2026-12-01)

Cured in `identity()`, with this row's landing, after two adversarial reads and two reads by the feedback lane. The candidate's `--version` has fifteen seconds of running. An interval of 100 ms or less between the runner's ticks is charged whole, whatever the candidate's state, so a candidate that stops itself is refused at fifteen seconds and the store's lock is held no longer than before. A longer gap, which means the runner itself was frozen, is charged what the candidate and the other members of its process group ran, only when the gap ends with a collected stop or continue of the candidate or with its exit; with no such evidence, or a member that cannot be read, the whole gap is charged. A wall ceiling of 300 s is checked at every tick. The same landing runs the probe from the directory it is given (the stage on ingest, the artifact directory on a landing's health check) and removes `EPR_BIN_RECORD` and `EPR_FEEDBACK_ROOT` from the candidate's environment, because a candidate is told no release address (lifecycle spec, section 12).

- Not a bound on a hostile candidate, and the code says so: it can stop the process that is timing it. Row 164.
- Found on the way: `brit --version` spawns `epr feedback capture` and waits up to 2 s on it (brit 0.3.13 and the pinned 0.3.16); brit 0.3.17 stops version and help displays from capturing.
- Owed, a later batch (ethosengine): the probe also removes `EPR_FEEDBACK_EMITTER`, `EPR_FEEDBACK_CLAIM` and `EPR_FEEDBACK_INVOCATION`; a candidate that ignores SIGCHLD has its children's gap time charged nowhere; the doc names setsid but not setpgid; three unpinned things in the tests (the group-members wiring, the 100 ms threshold, the unreadable-usage path in a real run).

## Row 165 — the three patchable alerts the paydown leg names cannot be paid by a lock update (OPEN; needs libp2p and iroh upgrades)

The dependency-paydown leg of the pre-push hook printed REFUSED for three locks on 2026-11-30 and the hook went on, because `SECURITY_PAYDOWN` defaults to warn. Its printed cures do not work. `rustls-webpki` 0.101.7 in `elohim/elohim-storage` and `steward/node` is held by `libp2p-tls` 0.5.0 (`^0.101.4`; the 0.103 copy in the same locks is already 0.103.16), so `--precise 0.103.13` is ambiguous and the `@0.101.7` form fails the requirement. `hickory-resolver` 0.25.2 in `elohim/eprfs` is held by `iroh` 0.92.0 (`^0.25.1`). Tried by ethosengine on 2026-12-01; cargo refused all three.

- Wanted: the libp2p and iroh upgrades that release those pins, as a batch of its own with `cargo test`, not `cargo check`.
- Wanted: the leg's advice names the holder of a version it cannot move, and does not print a command that cannot work.

## Row 166 — between a candidate's `--version` and the rename into the artifact directory, the stage is not checked again (OPEN; older than row 159)

From the adversarial read of the probe change. Ingest computes the candidate's address before it runs it, then renames the stage into place. Changed bytes are caught later, when the release is verified. A file the candidate adds to the stage is not: it lands in the artifact directory, which is the working directory of the landing's health probe. A `feedback-policy.json` dropped there would give that probe a policy root.

- Wanted: before the rename, the staged files' addresses checked again and any entry that was not staged refused.

## Row 155, delta 3 (2026-12-01)

The unread-pin check (row 155, delta 2) was built by ethosengine with a signal set in `gate-runner.mjs` and is held out of the row 159 landing: a change to that file runs every gate with no reuse. It goes with the next batch of gate-machinery changes (row 141's follow-ups), or needs no machinery edit if a variable the hook already sets reaches the test. Ruled by the integrator: under a device's push a moved pin read by nobody fails; in CI, which checks out no submodules, it prints `NOT READ` and passes.

## Row 167 — no test decodes one release's feedback store with another's, and a session's pinned recorder is not known to be able to read what the head writes (OPEN; owner: the feedback lane, design; one part is the steward's)

Found 2026-12-01 by reading, while the store's append was being made cheaper. Nothing here was observed to happen, and no store was read.

- Several `epr` builds are live on a device at once: a session keeps the build it started with, and the device's head moves. A record's entry type refuses unknown fields, so an older recorder that meets a generation written by a newer one fails on the active generation, whether or not a transaction is pending. The migration to the capacity format asks a person to assert once that older writers are quiet; nothing asserts it again when the head moves.
- A transaction left activated and pending is routine here, because brit ends a capture at two seconds. Recovery decodes the superseded generation in full before it removes it. If the recorder that recovers rejects a record the earlier recorder stored, recovery refuses, and from then on every append and every reclaim fails, while `list` and `capacity`, which do not recover, keep working. The person is told nothing but brit's gap notice. Whether any two releases a device has run differ that way is not checked.
- Wanted: a test that writes a store with the previous release's recorder and decodes it, appends to it and recovers it with the current one, in both directions, as a station of the feedback plan.
- The steward's, registered as `recovery-retires-unread-generation` in `fc11/undecided.json`: whether recovery may remove a superseded generation it cannot read, because the transaction that superseded it is committed, or must never remove what this binary cannot read. Today's code does the second.
- Same family, pinned by a test since 2026-12-01 and true on dev before it: a slot whose bytes changed on disk after the commit point is found at the finish, which refuses. If it is the new slot, the damaged file is the active generation: every later append and read refuses until someone intervenes, and the acknowledged records remain whole in the old slot. If it is the old slot, reads work and appends refuse, because recovery decodes the old generation before it removes it. Nothing says either to the person. Wanted with the cross-release test: what a person is told, and the verb that repairs it.

## Row 162, delta (2026-12-01)

Measured, and the first cure is on dev with this row's landing. On a synthetic store outside the repository (no store of a person was read), filled one capture at a time with the device's installed recorder: a capture's wall time grows in a straight line with what is retained, 0.115 s plus 0.370 s a megabyte, and passes two seconds at 70 percent of the declared active bound, which is the retention policy's reset mark. So a store inside its declared policy exceeds what brit allows. A capture that brit ends at two seconds is not always lost: of twenty in a row, ten were kept, because the kill usually lands after the new generation is written and the next capture's recovery completes it. By the code one capture decoded and verified the whole generation six times. The build profile is not the cause (the workspace already optimises its dependencies in the dev profile; release against dev is 1.1 times).

- The cure, six commits in `elohim/epr-rea/src/feedback_store`: an ordinary append, a read, an append at the trigger and a refusal each decode the generation once; the one new line is checked from the bytes about to be written; the new generation is read back by length and digest; recovery of an activated transaction does not decode the new generation twice and still decodes the old one in full. The store's two fault-injection tests and its capacity lives pass unedited. Two adversarial reads: roll.
- Measured on the same synthetic stores under a landing gate's load, median seconds a capture, before and after: 2.64 to 0.75 at 69.5 percent of the bound; 2.89 to 0.90 at 87.5 percent; a read 1.26 to 0.86; the capture that follows a kill 3.65 to 1.76. One capture in thirty still reached two seconds above the trigger at that load.
- Not shown: a real brit command. Agents see the cure only when the device's head `epr` is a build that contains it.
- Named and not measured: each entry's verify re-validates and re-hashes its embedded policy on every pass; a generation's digest is computed over an element-by-element encoding of its bytes, which cannot change without a format change.

## Row 168 — one peer fetch test failed once in CI on a commit that did not touch it (OPEN; owner: ethosengine, cycle time)

eprfs pipeline #283 (dev `d9cd252af976`, 2026-12-01), stage "Rust — tests": 3,239 run, 3,238 passed, 1 failed, `eprfs-peer::fetch a_trickling_holder_is_abandoned_on_the_total_deadline_and_the_chunk_re_raced`, panicked at `eprfs-peer/tests/fetch.rs:1014:13` with "0 of 6291456" after 3.078 s. The commit changed the tool store's identity probe in `device-runtime` and nothing under `eprfs-peer`. The same test passed in this device's two landing gates before it and in pipeline #284 after it, and the harvest ledger had never recorded it red. Read as a race against a deadline on a loaded runner; not proven. The failure turned orchestrator #2525 red through its reconcile stage and skipped the pipeline's publish stages; nothing was due to be published.

- Wanted first: what clock the total deadline races, and whether a slow runner can let the deadline pass before the first chunk delivers anything; fifty runs beside a second gate.
- The cure belongs in the test if the race is the test's own.

## Row 150, delta 2 (2026-12-01)

The pin is brit 0.3.17 with this row's landing (`a861c4ed1f5b`). It changes no build-note format: writers still set epoch 2 from the tracked value, and steps 4 and 5 stand as they were. Step 4 on this device now has a second reason: the device's head `epr` and brit advance only from a clean main checkout whose commit is on dev (`epr bin follow`), and the main checkout is 372 commits behind. Until it moves, no agent here runs the cures of rows 159 and 162, which are on dev. Moving it is the steward's.

## Row 163, delta (2026-12-01)

Edge #1944 (dev `d9cd252af976`) finished green with no unstable mark, so the storage test step was not killed in that build. One build; the row stays open.

## Row 167, delta (2026-12-01)

Read from the history of the stored types: no release has yet changed a stored form. Every stored type of the feedback store entered dev in one commit, `4487b67b2f80` of 2026-11-11, with the migration beside it; the only later commits to those paths are the six of row 162's cure, and none touches a struct, an enum, a serde attribute or a field. So the refusal this row names has no known instance: it is a risk of the next change of form, and a session whose `epr` is older than that commit has no feedback verb at all. The workspace version has not moved since before the store was on dev, so a version number does not tell one recorder's form from another's.

- The test is cheapest now, while one form exists: today's form written by today's recorder into a scratch store as the first fixture; one test that decodes and appends to every committed fixture; one that pins the form the recorder being built writes against the newest fixture, so a change of form turns it red and the cure is a new fixture beside the old one. FB-1's third missing node carries it. Not built.
- Not read: the spool's notes, which are brit's form, and `signal.json`, whose types accept unknown fields.

## Row 169 — a test file under a crate's `tests/` directory selects ten pipelines and a deploy (first step on dev with this row's landing; second step OPEN; cycle time; owner: the integrator)

Measured 2026-12-01 with the build-graph walker on two paths that did not yet exist, `elohim/epr-rea/tests/feedback_forms.rs` and a fixture file beside it (`node genesis/orchestrator/graph-walker.mjs --changed-files-stdin`; the walker reads names only). It selected ten pipelines, each of run class "build": cargo-bridge, jenkins-bridge, k8s-bridge, elohim-ark, elohim-epr, elohim-eprfs, elohim-edge (`cargo-build-storage`), elohim-placement, elohim-orchestrator and elohim-steward; and fifteen gate projects (the local gate runner adds two). Every pipeline's only reason is the test file's path. So an integration test that no binary compiles is refused by the fleet-roll check, waits for a roll, and when it lands restarts the alpha fleet and costs this device a landing gate of about three hours.

- Cause, by the walker's own reasons: a crate's whole directory is the source of every step of every consumer, tests and fixtures included.
- Wanted: for a path crate, the steps that build an image or a binary take the crate's `src/`, manifest and build script as their sources; the crate's own test step takes `tests/` as well. A change under `tests/` then selects the crate's tests and no deploy.
- Same family as row 141 (selection by the recipe a changed file belongs to); the cure here is in the manifests' sources, which drive CI dispatch, and needs a second-device run before it is met.

- First step, on dev with this row's landing, for `elohim/epr-rea` alone as the proof: the nine consumer steps and the `epr-storage` gate input take `elohim/epr-rea/src/**` and `elohim/epr-rea/Cargo.toml` where they took the whole directory; the crate's own step in `elohim/epr/build-manifest.json` keeps it whole. A change under `elohim/epr-rea/tests/` now selects the pipeline `elohim-epr` with its step `rust-build-test` and the gate projects `elohim-epr`, `epr-ts`, `address-profile-lint` and `rust-style`; a change to `src/model.rs` or `Cargo.toml` still selects all ten pipelines. Pinned by six selection tests on the real manifests in both walker modes and one fleet-roll test. A guard test goes red if the narrowing becomes unsafe: a file outside `src/` and `tests/` that is not a named uncompiled file, a build script, a compile-time read from `src` to outside it that is not inside a `#[cfg(test)]` module, or a mention of the crate's tests from a build-read file outside the crate.
- What it moved, said plainly: the read scan follows the step sources, so five pinned read-set digests moved (elohim-storage, steward-node, elohim-ark, cargo-bridge, jenkins-bridge), each losing exactly one path, the roster fixture `tests/fixtures/roster-2026-11-30.jsonl`. So a consumer's gate key no longer includes that crate's test fixtures either. The crate's README, seam registry and governance file stop selecting consumers too.
- Cost paid once: every gate project declared in the nine manifests re-keyed. CI classes this push as manifest-only for those pipelines (verify, no build, no deploy), and the fleet-roll check refuses it all the same; the two are not reconciled, and the landing carries the declaration.
- Not met yet: no second device has run it; the Jenkins-side walker (`build-graph.groovy`) was not exercised, only the two modes of `graph-walker.mjs`.
- Second step, OPEN: the other path crates one at a time, each behind the same guard. `epr-cli` is not safe to narrow as it stands: its `src/artifact/host.rs` and `src/view/mod.rs` read under `tests/`.

## Row 169, delta (2026-12-01)

Met on a second device, and paid back the same day. ethosengine, from a fresh worktree at dev `6fb79f430f70`: the same selection for a tests-only path (one pipeline, `elohim-epr` with `rust-build-test`; projects `elohim-epr`, `epr-ts`, `address-profile-lint`, `rust-style`), the three selection suites green (36, 51 and 70 tests), and the Jenkins-side matcher, ported and compared with the JavaScript one on every `epr-rea` glob in the ten manifests, agreeing; the one difference, a dotfile under `src/`, predates the row and builds more. Jenkins itself was not exercised. The first change to land under it, a cross-release test of the feedback store (five files under `elohim/epr-rea/tests/`, dev `1e21e5169120`), selected four gates and landed in 195 s with no roll; before the row the same five files selected ten pipelines with Edge's image and deploy steps and were refused for want of a declared roll.

- Found on the way, OPEN, owner ethosengine: before a worktree's submodules are initialised, `brit build affected` fails and path-only selection drops a project (`epr-ts`) with only a line on stderr. A selection that loses a project should refuse, or say so where the hook reads it.

## Row 170 — a device cannot land brit 0.3.17 as its head: the landing's feedback check probes with `brit --version` (OPEN; cure being cut by ethosengine; then waits on a main checkout)

Found 2026-12-01 on ethosengine, landing the pinned brit as its device's head. Ingest passed, and attestation, identity, the gitlink, publication and ancestry; the landing refused: "REFUSED health-feedback-failed: pair qualification did not pass: The pair did not retain both command outcomes." Head unchanged. `epr feedback qualify` (`elohim/eprfs/epr-cli/src/feedback/qualify.rs:131` and `:177`) runs a pair of brit commands and requires that both outcomes were retained as captures, and its success probe is `brit --version`; brit 0.3.17 captures nothing on a version or help display, which is the change row 159's work asked brit for. Reproduced by hand: 0.3.17 fails the pair, 0.3.13 passes, same recorder. So the pin on dev can be landed on no device.

- The contract, from the brit lane, pinned in `brit-cli/tests/feedback.rs` at the tags 0.3.13, 0.3.16 and 0.3.17: success probe `brit status --no-write` (exit 0, operation `status`, outcome `passed`; writes nothing, no network), refusal probe `brit log --unknown-secret-option` (exit 2, operation `log`, outcome `refused`). A successful capture is recorded once per claim, outcome and session, so each qualification needs its own session; an unborn repository is not pinned until brit 0.3.19.
- The cure is in `epr-cli`, so it rides a roll. It must still qualify 0.3.13 and 0.3.16, so that a device can land the new head from an old one, and must still refuse a brit that captures nothing on the contracted probe.
- Then the order bites: a device needs an `epr` with the cure as its head before it can land brit 0.3.17, and an `epr` head advances only by `epr bin follow` from a clean main checkout on dev. On both devices the main checkout is 372 commits behind. Moving one is the steward's (row 150, delta 2).

## Row 170, delta (2026-12-01)

Cured in `epr feedback qualify`, with this row's landing, after an adversarial read. The pair is the brit lane's contracted one, as named constants that cite brit's two tests and three tags; each qualification runs under its own invocation in a fixture that is a repository with one empty commit, with no global or system git configuration and no hooks. Proven by hand on ethosengine: the cured `epr` qualifies brit 0.3.13, 0.3.16 and 0.3.17; the uncured head `epr` still refuses 0.3.17. A skipped check never passes a landing, so a device without git cannot land a brit.

- Two more things the work found and cured. On the claim path the recorder stores a run as a hash of the session and the invocation, so the old check would have failed even with the right probe; the check takes both forms, each specific to its own run. And the check's recorder-failure phase had been writing gap records into the device's real spool; the fixture now holds that state.
- Stated, not cured: a hostile candidate can forge the pair, because it holds the fixture's feedback root. The check asks whether a brit captures; what keeps a hostile brit out is the attestation and the witnessed success that a landing requires before it.
- Owed, a later batch (ethosengine): the operation is not checked, so a brit that records its success under the wrong operation passes; run attribution has no test with a foreign row present; whether the probes open an envelope in the device's real session store when a landing runs from an agent session is not verified; whether the claim's session key falls back to the day, so that a qualification across midnight UTC could refuse falsely, is not verified.
- Still true: no device can land brit 0.3.17 until an `epr` with this cure is its head, and that waits on a main checkout that is on dev.

## Row 168, delta (2026-12-01)

Cured in the test, with this row's landing, deterministically: the scripted holder answers its first chunk at once and delays the rest, so "something was fetched" no longer races the runner, while three more chunks at 1.5 s each cannot finish inside a 3 s total; an assertion keeps that arithmetic true if the chunker's cuts change. Three mutations of the fetch code turn it red (the deadline unenforced; zero bytes reported; a partial install). The original failure was not reproduced in fifty runs under load, so the cure is argued from the race, not measured against it. Not pinned by this test: that the deadline starts at fetch entry and not after the manifest. A pause of the whole test process, as this device's io-guard makes, still exhausts the deadline; that is row 159's subject, not a race.

## Row 155, delta 4 (2026-12-01)

With this row's landing the advisory guard records, for each allowance, the gitlinks it was judged at, so a moved conductor or che-devworkspaces pin must be re-judged; its config scan reads build scripts of every language, Groovy helpers, workflow files, package scripts and Dockerfiles of any case; and each line marked as a quotation and not a build is pinned by its path and a hash of the line (22 today), so a new mark, or a marked line edited into a real selection, turns the suite red. Left: the edge node's image is built from che-devworkspaces' own branch, which no gitlink here follows; re-judging at a new pin is a reading by hand; a value assembled across lines or read from a variable is not seen. The unread-pin check (delta 3) is still held.

## Row 171 — `consent-grant` is marked publishable and nothing publishes it (OPEN; small)

`crates/consent-grant` declares version 0.1.0 and `publish = ["elohim"]`. No pipeline or script publishes it: `cargo-publish-epr.sh` publishes `elohim-address` and `elohim-epr`, `publish_eprfs.py` publishes six crates, and its consumers take it by path. Its source changed twice at 0.1.0 during the RUSTSEC-2026-0620 work. That is harmless today and becomes a collision the day something first publishes it.

- Wanted: either `publish = false` until a pipeline owns it, or a bump with the next source change and a line in the publish check that names it.


## Row 162, delta 2 (2026-12-01, evening): the cured recorder is the device's head and a real brit command still waits two seconds

Measured on shem by the feedback lane after the head `epr` moved to a build that contains the one-pass append (process table and wall times only; no store was read). Brit 0.3.5, main checkout, load 16 to 19 of 24 cores, 23 runs: `brit rev-parse HEAD` 2.03 to 2.08 s, `brit --version` 2.03 to 2.06 s, `brit status --no-write` 2.33 to 2.50 s. In every run brit started one recorder, it was the new head, it was running at every sample, and it was killed at the two-second deadline having used 1.86 to 1.98 s of processor time. Brit printed its gap notice on the first run only.

- A second set later the same evening, load 17, 21 runs: the same, 2.03 to 2.45 s, every recorder killed at two seconds having used 1.95 to 2.00 s of processor time in twenty of them. So load is not what keeps it over, and the first reading offered here, a cycle of interrupted recoveries, is not what the figures show.
- Cause, by reading and on synthetic stores: above the reclaim trigger (85 percent of the bound) every append asks what could be reclaimed, and that reads the root's whole flow log without a bound, decodes every record and walks it for references (`feedback_store/generation.rs`, `append` to `selection_with_entries` to `flow_refs`). Below the trigger none of it runs. With the head recorder, eight captures each: a synthetic store at 70 percent, 0.80 to 1.31 s with an empty flow log and 0.80 to 1.07 s with a flow log the size of a long-lived checkout's; at 87 percent, 1.05 to 1.15 s with an empty flow log and 3.10 to 4.54 s with the long one.
- The miss: every synthetic store the one-pass cure was measured on had an empty flow log. The cure is real and was never going to be enough on a checkout with a long flow history. The measurement kit gains flow log size beside store fullness.
- Wanted, the feedback lane's, source under `elohim/epr-rea/src` and so a roll: an append reads the flow log only when some group of records is otherwise eligible; when it must be read it uses the flow store's verified-prefix cache and a bound. A test first for each: an append above the trigger with nothing eligible opens no flow log; the selection with the lazy read equals the selection with the eager one.
- Apart from this, on its own argument and not on tonight's evidence: brit stops waiting at two seconds and does not kill the recorder (the brit lane's). By reading, `epr feedback migrate --legacy-writers-quiesced` on a store already in the capacity format completes a pending recovery and writes and removes no record; it is the missing verb of FB-1's fourth node, and it is not a cure for this row.

## Row 163, delta 2 (2026-12-01)

Second occurrence: Edge #1950 (dev `d1b4c93ad9d9`). The storage branch of "Quality Gate: Doorway" was marked failed and non-blocking; the compiler for the `elohim-storage` lib test was killed with signal 9 at 559.0 s at `elohim/elohim-storage/Dockerfile:576`; the doorway branch passed (read from the console text by ethosengine through the public stage API; the log endpoints timed out from shem). Nothing of the roll is in what failed. Two of the last four rolls have had no CI run of the storage tests. Still unassigned.

## Row 170, delta 2 (2026-12-01)

A correction to what was first read. `epr feedback` is dispatched before the lazy session open, so qualify's recorder calls opened nothing. The path ran through the candidate brit: it inherited `EPR_SESSION_LAZY` (set by qualify, and by the launcher), and another `epr` verb it ran then opened lazily on the device's real home. By reading and by a test, what that wrote was the sessions lock file and the sessions directory's mode, 755 to 700; no session record and no successor. The cure on ethosengine's ordinary ref removes `EPR_SESSION_LAZY` and `ELOHIM_DEVICE_KEY_FILE` from the probe and points `XDG_CONFIG_HOME` into the fixture. Open from the adversarial read: `BERTH_*` is still inherited, so a candidate that runs `berth` would reach berth's real store.

## Row 172 — a fixture's removal raced a detached process and failed an eighteen-minute gate (CURED in the test; cycle time)

2026-12-01, orchestrator-tree on a feedback batch that does not touch the file: `origin_unreadable_for_fetch_lands_on_gits_base_and_says_so` (`genesis/orchestrator/prepush-landing.test.mjs`) failed in its after hook with `ENOTEMPTY` from `rmSync`. The test ends by polling for a call a detached settle process makes; the removal listed the directory before that process's last write. Load was 20 to 22 of 24 cores; the same gate was green an hour earlier.

- Cured with this row's landing: the removal retries (ten times, 100 ms apart).
- Wanted: the same look at other fixtures that start a detached process and remove its directory in an after hook.

## Row 173 — nothing in `ark`, `epr` or the launcher sets SIGCHLD, and an ignored disposition is carried into every launched tool (OPEN; owner: unassigned)

Found by ethosengine, by reading, after the same assumption was cured in the identity probe. A parent that ignores SIGCHLD has its children reaped by the kernel, and a wait then answers that there is no child.

- Exposed: the ark supervisor's reaper (`reaper.rs:79-93`, `:157-169`, `supervisor.rs:722`) loses the witness, the exit class and the resource usage of a child and fails closed; an ark task fails on the same answer (`task.rs:597-627`; its kill signals live descendants found in `/proc`, so it is safe); `epr device supervise` reports an input error at its ark start check (`supervise.rs:1724-1764`) and at `:1487`, messages only.
- Not exposed, by the same reading: `reap_orphans`, `queue_bootstrap`, `envelope.rs:372` (latency only).
- The launcher's exec (`launch.rs:479-514`) passes an ignored disposition to `epr`, brit and `ark`.
- Wanted: ark and the launcher set the default disposition at start; `recorded_requirement.rs` never kills after a wait it could not observe.

## Row 174 — `just status device` refuses the git hooks on shem's main checkout, and its named cure does not change the answer (CURED on dev 2026-12-02)

Seen 2026-12-01 after the main checkout was fast-forwarded to dev and `pnpm install` was run there: `REFUSED git hooks: core.hooksPath /projects/elohim/.husky/_ lacks executable h — node .husky/hooks-path.mjs (after pnpm install)`. The husky runner `.husky/_/h` is written without the executable bit by the install (mode 644, before and after), the shims that source it are executable, and `hooks-path.mjs` answers that the setting is already right. The check requires `h` to be executable (`device/arrival.rs`, `GOVERNED_HOOKS` plus `h`). Pushes from worktrees ran their hooks all day, by their `[pre-push]` lines. Whether the refusal predates the move was not read.

- Wanted: one of the two lists changes: the check asks of `h` what Git needs of it (readable, since the shims source it), or the install step marks it executable; and a test on a fresh install.

On a fresh Husky install, the baseline refused a readable `h` (0644) beside an executable `pre-push` (0755). Shem fetched Ethosengine’s built binary in 111 chunks and verified that it accepted the same fixture. The source fix landed at `e3090ec3ed` with Ethosengine’s exact-commit gate receipt.

## Row 175 — a contested device keeps the power to authorize bindings (OPEN; security; owner: unassigned)

Found by reading for the trust design (2026-12-01): `participants.rs` `members()` (`:839-872`) and the standing rule (`:1037-1075`) leave a device whose binding is contested able to authorize another device's binding. No variance is granted on it. Wanted: an owner, a test that a contested device's authorization is refused, and the cure.

## Row 176 — the genesis pipeline has ended unstable on three consecutive rolls and nobody owns it (OPEN; owner: unassigned)

Genesis #1802 and #1804 (and, by ethosengine's reading, #1800 and #1801) ended unstable in the same two stages, Seed REA Commitments and E2E Verification, and each time made the orchestrator's run unstable through its reconcile stage. Not read by the integrator beyond the stage names. The same orchestrator runs print Verify Deployment mismatches for `doorway-prod` and `app-alpha` that nobody has explained. Wanted: an owner, and for each stage whether the red is the environment's or the code's.

## Row 169, delta 2 (2026-12-01)

Selection facts met while landing this row's cure, each a place where a small change selects more or less than its author expects: source under `elohim/eprfs/epr-cli` selects no Edge build (`device-runtime` and `elohim/epr-rea/src` do); a change to a citation fingerprint in the seam map's frontmatter selects the storybook; `genesis/manifests/habits.yaml` selects no gate although `gate-input-audit.test.mjs` reads it; a fixture read from a `cfg(test)` module under `src/` re-keys five gates. The guard added with this row reddened dev for half an hour by reading prose in a generated projection, and was given an allow-list (b400afc7f9f9); wanted, that it does not scan generated projections at all.

## Row 175, delta (2026-12-01): the gap is proven, and its plain cure locks the human out; held for the steward

Ethosengine, by reading and by tests on a branch (no cure cut). The code is `elohim/epr-rea/src/participants.rs`; the verbs are in `epr-cli` `actor.rs`.

- Contested means a signed Contest row from a roster member whose signer still stands; mutual contests retire both, and a device cannot counter its own contest. Any standing device can contest any other with only a basis line.
- Open in three places, because `members()` ignores contests: `device_authorize`, `device_bind`, and the roster read itself (a directly written or merged row grants standing). Five tests are red.
- The lock-out, by a passing characterization test: a stolen device contests the root; the root is retired; the root contesting back makes a cycle and nothing stands. Today the only way back is the contested root authorizing a fresh device, which is the path the cure closes. No human-held key, quorum or root precedence exists in the code, and a new genesis reads as a rival root. A read-side cascade would retire every binding the contested root made.
- The steward's, put to him and not ruled: what standing route a human keeps when every device is contested (the chain root keeps authorizing while contested; a recovery key or quorum outside the device plane; or lock-out accepted, with recovery by a new lineage re-pinned out of band), and whether a binding made before its authorizer was contested survives it, given that line order is not time.
- Side finding, untested: `standing_human` does not consult binding standing.

## Row 176, delta (2026-12-01): both stages are red from the repository, in every retained build

Read by a CI investigator through the public stage API (builds #1788, #1795, #1800, #1802, #1804 to #1806; Jenkins retains nothing older, so the last green build is not known).

- Seed REA Commitments: `seed-operator-bindings.ts:321` throws `OPERATOR_STEWARD_STORAGE_MISSING` before any request; nothing in the Jenkinsfile or `genesis/scripts/ci` sets `OPERATOR_STEWARD_STORAGE_URL`. The steward's: supply the URL to the pipeline, or the stage takes the seeder's skipped path until he does.
- E2E Verification: the failures are `features/dataplane/operator-answers-pain.feature`, whose steps are undefined and whose header says it is born red on purpose and counts in the lane; five scenarios of `features/delivery/workspace-to-fleet-release.feature` are pending. The steward's: whether a story that is red by design goes on marking the lane, since every roll's orchestrator run then ends unstable and a new genesis red would not show.
- Verify Deployment: `doorway-prod` answers empty because prod has been paused since 2026-05-22; wanted, its entry leaves `VERSION_ENDPOINTS` while prod is paused. `app-alpha` serves commit `469bdb8e`, older than dev: stale, cause not read.

## Row 163, delta 3 (2026-12-01): the one-job cure was already in force; the two branches now take turns

A correction: this row asked for `CARGO_BUILD_JOBS=1` on the storage test step, and row 134 had already passed it as a build argument in both killed builds (#1950's log shows the step running with one job; read by ethosengine). The kill lands while the doorway branch's `cargo test --lib --bins` compiles on the same BuildKit daemon. Both branches run in one container (`elohim/holochain/Jenkinsfile`, `runQualityGates`).

- Cured with this row's landing, in `scripts/ci` only: the doorway script marks the end of its test compile and its own exit in a directory keyed by build; the storage script waits for either (sixty seconds for the doorway script to announce itself, 1500 s at most), then builds. A failure line names storage; a failed test is read first, a compiler killed with signal 9 is said to be an out-of-memory kill, and a test binary killed while running has its own words.
- Cost: an estimated nine to fifteen minutes on the stage. Known thin margin: a doorway compile as late as #1942's leaves the storage step about thirty seconds inside its 45-minute timeout; a slow run ends unstable with no storage tests, as before. No real build has run it; the first is this landing's Edge build.

## Row 163, delta 4 (2026-12-02) — the first Edge roll ran the storage tests

On roll 5 (`501af520fe9a`), storage waited 455 seconds for doorway’s compile marker. Its library tests then ran for 553.85 seconds. Of those tests, 4,966 passed, three were ignored, and none failed. Ethosengine read the two branches’ logs. The doorway shell step took 475.375 seconds and the storage shell step, including the wait, took 1,500.908 seconds. Jenkins marked the parallel quality stage successful. [Edge #1952 stage](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1952/execution/node/96/wfapi/describe) and [storage log](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1952/execution/node/127/wfapi/log).

The stage took 1,546.522 seconds. In #1950 it took 1,393.826 seconds and the storage test compiler was killed at 559 seconds. The observed difference was 152.696 seconds (11.0%). These two builds establish the outcome of the first roll with the wait. The margin on a slow compile remains unmeasured. [Edge #1950 stage](https://jenkins.ethosengine.com/job/elohim-edge/job/dev/1950/execution/node/96/wfapi/describe).

## Row 173, delta (2026-12-01)

Cured with this row's landing: `ark` sets SIGCHLD to its default as the first statement of `main`; the launcher does so immediately before it execs its tool; a recorded requirement whose exit could not be observed is refused without a signal. Tests start each under an ignoring parent. Residual, by reading: a long-lived tool started by a caller that deliberately ignored SIGCHLD no longer has unwaited children reaped for it; `start_ark`'s callers are short-lived commands.

## Row 162, delta 3 (2026-12-01)

Landed with this row: an append reads the flow log only when a record is eligible on every other ground, and the reference walk asks only arrays whether they are an address, from a borrowed value. On synthetic stores with a 24 MB flow log, above the trigger: nothing eligible, 3.33 s to 0.89 s; something eligible that the flow log protects, median 3.17 s to 1.79 s (1.69 to 2.09, one of eight over two seconds); reference extraction alone 1.7 s to 0.2 s. Not cured: a store whose otherwise eligible records the flow log protects sits at the deadline and grows with the log. Next: a kept set of the log's references beside the flow log, exact for its prefix or not used; and brit 0.3.20 leaving a working recorder alive at two seconds. Three behaviours of an append changed and are pinned by tests: nothing eligible and the log unreadable, it records; nothing eligible and no room, it refuses for room; something eligible and the log unreadable, it refuses and writes nothing. An append with nothing eligible no longer notices a deleted flow log; reclaim, migrate and capacity still do.

## Row 177 — A plan is born with an EPR valueflow (OPEN)

On 2026-12-02 the steward asked that a new plan have an EPR valueflow from the start. At dev `79db975fca`, the native developer tooling plan listed 33 stations. EPR projected 32, and the carrier design’s seven table rows had no projected intents. Reconstructing station ownership and completion took a separate reconciliation pass.

Verify on a newly authored plan that its parent station, child intents, claims, verification and fulfilment can be followed through `epr flow context` and `epr flow ledger`. A subsequent edit should leave each existing station identifiable. The carrier implementation stays on the active CI/CD plan.

## Row 42, delta 10 (2026-12-02) — A habit-only edit changed two parts of the eprfs key

The eprfs keys for `cc330b29cf` and `e3090ec3ed` differed in the native source CID and the `rust-build-test` step fingerprint. The only changed file within either input was `elohim/epr/.epr-meta/private-feedback-loop.habit.md`. All 241 audited eprfs reads matched, and the live-corpus read set also excluded this habit. The native release source includes the whole dependency tree, and the build step declares `elohim/epr/**`. Consequently the earlier 1,023-second green could cover only its original key.

## Row 178 — `just` is device toolchain that nothing pins or checks (OPEN; owner: shem orchestrator session of 2026-12-03 until reassigned; steward of record human:matthew)

Found 2026-12-03 during the unattended gate carry work (plan `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`, stations X1 and X2b). The nested-Just lookup check in `genesis/orchestrator/gate-recipe-key.mjs` (near line 1070) closes the nested lookup only when `just --version` is exactly `1.58.0`. On any other version the reader reports `nested Just lookup is ambiguous or unverified`, the inventory is incomplete, and a carried verdict cannot earn `exec-root`.

The ethosengine device's image ships `just 1.59.0`. Five `gate-recipe-key` tests failed there at the base commit until `just 1.58.0` was installed by hand at `/projects/.claude-config/tools/just-1.58.0` and put first on PATH for gates. It is not on PATH by default, so a supervised watcher (station C3) must be given it explicitly. shem has 1.58.0. So `just` is device toolchain that nothing pins or checks: not the devfile or image, and not `just status device`.

Two cures are open and undecided. (a) Pin `just` as device toolchain in the image or devfile, with a `just status device` line that names the cure on a mismatch. (b) Audit `just 1.59.0` and widen the set of versions the reader closes. Until one is chosen, the watcher packet refuses to start on a version the reader does not close (ruling R9 of the C1 cut).

## Row 179 — `epr peer intents` spawns one ancestry check per commit (OPEN; owner: ethosengine session 8c6bb834 (Opus 5.5), claimed 2026-12-03; steward of record human:matthew)

Found 2026-12-03 by the ethosengine session 8c6bb834 during the unattended gate carry work (same plan, station C1). One run of `epr peer intents` (with or without `--misses`) spawns one `git merge-base --is-ancestor <sha> refs/remotes/origin/main` per commit, one after another. On ethosengine that was 234 spawns at about 105 ms each: six idle runs measured between 23356 and 23963 ms. On shem, with the same head `epr` and the same `origin/main` (b64e5f89), two idle runs measured 4.62 s and 5.00 s.

ethosengine's clone is shallow (`.git/shallow` since 2026-11-26, one boundary at d433d085c). Git writes no commit-graph in a shallow repository: `git commit-graph write --reachable` exited 0 and wrote nothing, and three runs afterwards measured between 23726 and 23858 ms. Its existing commit-graph is dated 10 June (359 KB); shem's was written 2026-12-01 (1.1 MB). Without generation numbers for recent commits, each "not an ancestor" answer walks the history.

Consequences. berth's miss watch gives the call 10 s (`genesis/agentic/bin/berth`, the `timeout=10` call that prints `misses not watched: epr peer intents timed out after 10 s`), so on ethosengine that line prints every cycle and sessions there are not told of sibling misses. shem printed the same line once on 2026-12-03 under load. The carry watcher gave the read 30 s; ruling R11 of the C1 watcher packet raises that to 120 s, so the unattended proof does not depend on the query being fast.

Three cures are open and undecided. (a) In code, one batched ancestry query in place of one spawn per commit, which holds whatever the clone's shape. (b) On the device, unshallowing ethosengine's clone, a network fetch that changes the clone for every worktree and is the steward's decision. (c) A `just status device` line that names a shallow clone or a stale commit-graph.

Update 2026-12-03, cure (b) taken on ethosengine with the steward's yes: `fetch --unshallow --no-tags` took 2 s, `.git/shallow` is gone, and the commit-graph was rewritten (1070692 bytes). Three runs of `epr peer intents --misses --json` then measured 2281, 2297 and 2393 ms, against about 23.8 s before. Cures (a) and (c) stay open: the query still spawns one ancestry check per commit, and nothing tells a device that its clone is shallow or its commit-graph stale.

Claimed 2026-12-03 by ethosengine session 8c6bb834 (Opus 5.5), cure (a), on branch `carry/intents-batch`. The probe now starts four Git processes whether it reads 1 miss or 60, probes only a full 40 or 64 hex commit id, and treats a record without one as not a miss; the generic `flow note` writer refuses such a commit. Two Codex gpt-6-astra read-only reviews ran, on `408587ff1` and `fb0bf3e11`, and the orchestrator read the last commit, `fe36a4fb2`, against its own ruling. It is merged into `carry/integration` at `ef5364dee`. The row stays open until that branch lands on dev; cure (c) is not started.

Update 2026-12-04: that branch landed on dev at `4a68555c1c`, so cure (a) is on dev. After the landing Shem's berth still printed `misses not watched: epr peer intents timed out after 10 s`; Shem's own `epr` head had not yet advanced to a release that carries cure (a), and the cause was not separated further. The row stays open for cure (c).

## Row 180 — a pin move runs only the attested gate for the pinned tool (OPEN; owner: shem carry session; 2026-12-04)

A pin move runs only the attested gate for the pinned tool; nothing runs the gates that execute the tool under the new version (evidence: the serving-receipt reader under brit 0.3.20, plan `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`, section "The repairs landing and the second trial, 2026-12-04"). Wanted: a pin move selects the gates whose suites execute the pinned tool, or a canary run.

## Row 181 — the hand-over has no way to ask again (OPEN; owner: shem carry session; 2026-12-04)

A declined miss cannot be re-proposed, an identical intent is the same intent, `--supersedes` refuses across change ids, and the default wait is one hour. Evidence: stop 5 of the first two-device trial in the same plan.

## Row 182 — the watcher does not fetch a candidate's submodule pin objects (OPEN; owner: shem carry session; 2026-12-04)

The carrier's watcher does not fetch the objects of a candidate's submodule pins, so the governance check declines when the carrier's store lacks them (stop 8 of the first two-device trial in the same plan).

## Row 183 — residual key-mismatch sources between devices (OPEN; owner: shem carry session; 2026-12-04)

Each of these can make a carrier's key differ from the lander's, and each declines safely: `rustc` resolution for a gate with no toolchain pin, a device's own cargo home config, the offline cache's contents, and the brit that fingerprints the steps.

## Row 184 — three status reads exceed their callers' bounds under gate load (OPEN; owner: shem carry session; 2026-12-04)

`epr peer intents`, `epr peer status` and `epr session stasis status` exceed their callers' 5 to 10 second bounds under gate load, seen repeatedly on 2026-12-04. `berth say` once failed to write its note and had to be repeated.

## Row 185 — `carry-unanswered@1` collapses projects and grants (OPEN; owner: shem carry session; 2026-12-04)

The `carry-unanswered@1` observation is keyed by event, so it collapses the projects and grants of one event into one.

## Row 186 — a landing learns its reds one push at a time (OPEN; owner: shem carry session; 2026-12-04)

The repairs batch of 2026-12-04 took four attempts and 3 h 43 min to land (`01275ab841`). Wanted: a pre-landing run of the selected gates on the assembled head as one command, and the landing worktree's preflight rows checked before the first push.

## Row 187 — a killed supervised story test leaves orphans (OPEN; owner: shem carry session; 2026-12-04)

A killed supervised story test left its fixture `ark run` and `epr lsp serve` running as orphans. Cured on `carry/f1-on-dev`, not yet landed.

## Row 188 — brit 0.3.20 `cherry-pick` leaves nothing to resolve on a conflict (OPEN; owner: shem carry session; 2026-12-04)

brit 0.3.20 `cherry-pick` refuses a conflicting commit and leaves nothing to resolve (`--status`: no active cherry-pick), so replaying a branch across conflicts needs a Git fallback.

## Row 189 — the genesis pipeline on dev reads UNSTABLE on two standing causes (OPEN; owner: the steward for the storage URL, the threshold unassigned; 2026-12-04)

The genesis pipeline on dev reads UNSTABLE on two standing causes that no push changes: `OPERATOR_STEWARD_STORAGE_URL` is unset in the operator-bindings seeding step, and the a2o report's skipped-step threshold of zero counts scenarios held for an unavailable substrate (7,391 skipped, 0 failed in elohim-genesis dev #1809; the threshold line also in #1808). Evidence read by a CI observer at medium confidence; the storage URL is an operator setting.

## Row 190 — a gate with no toolchain pin keys on the device's default rustc (OPEN; owner: shem carry session; 2026-12-04)

Two devices with different rustup defaults cannot carry such a gate (stop 11 of the third trial, plan `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`). Wanted: the key reads the pool-policy pin, or omits `rustc` for gates that compile nothing; it re-keys gates, so batch it with F3.

## Row 191 — the lander does not read a carried verdict as carried (OPEN; owner: shem carry session; 2026-12-04)

Admission answers `steward-device` with no grant, so the carry record and the execution-root check add nothing on the lander today.

## Row 192 — a failed end check only marks the carrier record as candidate machinery (OPEN; owner: shem carry session; 2026-12-04)

The gate's verdict is already recorded, and with `GATE_CARRY_ADMIT` at its default `shadow` the lander does not enforce the admission answer. For the steward's ruling on enforcement.

## Row 193 — a carried gate that did not run vetoes later verdicts (OPEN; owner: shem carry session; 2026-12-04)

A carried gate that did not run (a held slot, exit 73) is recorded as an unstopped non-zero exit and vetoes later verdicts for that grant, project, commit and closure. It needs a not-run outcome owned by the supervisor; with F3 slice 1.

## Row 194 — a candidate cannot be rebased onto a moved dev without posting dev's gates (OPEN; owner: shem carry session; 2026-12-04)

The hand-over selects gates from the pushed ref's own range, and the trial ref only moves forward, so a candidate cannot be rebased onto a moved dev without posting dev's gates.

## Row 195 — the start check's refusal of a bytecode prefix does not name the failed condition (OPEN; owner: shem carry session; 2026-12-04)

The start check refuses the watcher's bytecode prefix without saying which condition failed.

## Row 196 — a loaded carrier can see the peer not ready within the first-spawn wait (OPEN; owner: shem carry session; 2026-12-04)

A carrier whose cores are all busy can see the peer not ready within the 60 s first-spawn wait after a restart (1 of 2 loaded runs). Open: whether the story should assert ready or the record, and whether the wait should scale.

## Row 197 — a seam tested with a stub on one side (OPEN; owner: shem carry session; 2026-12-04)

No test ran the watcher's real child environment through the real start check until stop 12, and the same seam may be stubbed elsewhere (the end check, the lander's admission). Wanted: one test per seam that uses the real program on both sides.

## Row 198 — an unprepared landing worktree makes a green gate exit 1 (OPEN; owner: shem carry session; 2026-12-04)

A landing worktree that is not prepared (`elohim/brit`, `elohim/rakia`, `sophia` not checked out) makes `just gate <project>` exit 1 on the preflight row even when the gate is green, so the exit and the verdict disagree.

## Row 199 — a carry-plane change that touches device-runtime or an SDK view is an Edge input (OPEN; owner: shem carry session; 2026-12-04)

F1 was refused by the fleet-roll preflight because it changes `elohim/eprfs/device-runtime/src/bin_store/**` and an SDK view schema, so it waits for a fleet roll the steward times. Wanted: run the fleet-roll check when the first commit of such a change exists, and consider whether the follow record belongs in a crate the storage build does not take.

## Row 200 — a lease claim waited 246 s where the gates took 71 s (OPEN; owner: shem carry session; 2026-12-05)

On 2026-12-05 the `dev-integration` claim for `e8d5e3dab0` took 246 s (first REFUSED as unconfirmed by the third device, effective 229 s into the override wait) against a 71 s gate phase (`logs/dev-landing-runner.log`). The third device's part is unconfirmed. Would close it: the third device's acknowledgement time read from its side, and a decision on whether an unconfirmed device holds the lease for the override wait.

## Row 201 — subagent commits carry the session's model in their trailers (OPEN; owner: shem carry session; 2026-12-05)

A subagent commit carries the session's model in its trailers though the agent ran as another model: an unmeasured attribution case. Would close it: the runtime adapter observes the subagent's model (`epr session commit-trailers`), or the case is declared unmeasured in the habit `acts-attributed-to-participants`.

## Row 202 — the slot preflight invalidates only the declared workspace's packages (OPEN; owner: shem carry session; 2026-12-05)

`run-local-gate.sh` enumerates the declared workspace with `--no-deps` and invalidates those package names, while the `eprfs` recipe also builds the parent workspace's Ark and path dependencies (review finding, `receipts/f3-item3-review.md`). Exposure is limited by commit-named carry worktrees. Would close it: invalidate the parent workspace's and path dependencies' packages, or declare the limit.

## Row 203 — a same-second verdict that states no carry claim still pairs with a carrier record (OPEN; owner: shem carry session; 2026-12-05)

Closing it needs `judge` in `carrier.rs` to refuse an unclaimed verdict when the record is from a granted claim. It is a Rust change that re-keys `eprfs` (`receipts/f3-fixes-recheck.md`, finding 2).

## Row 204 — a device that reds after a green for the same key keeps the green for its own reuse (OPEN; owner: shem carry session; 2026-12-05)

Existing behaviour in `gate-evidence.mjs` (retained same-signer greens over reds), so a contradicted green can support the carrier's own dev landing under `shadow`. An ordinary-gate question for the steward, not a carry question.

## Row 205 — dialogue-stasis lost one of 12 concurrent turn-ended events (OPEN; owner: shem carry session; 2026-12-05)

`test_concurrent_invocations_allocate_unique_sequences` saw 11 of 12 at the joint head (`logs/joint/summary.txt`, exit 1, 119 s); 2 of its last 20 local runs failed. Possibly a real race in the sense hook. Would close it: the race found or ruled out, and the test green over a run of 20.

## Row 206 — the pool's land family grows without eviction (OPEN; owner: shem carry session; 2026-12-05)

98.5 GB on 2026-12-05 (from landing worktrees of 25 November) and 247 GB on 2026-11-27; `enforce` evicted nothing, and a carrier at 80% of `/projects` declines every request (it declined at 83%). Pruned with `cargo-pool prune family land`, volume to 69%. Would close it: a disposition for the family in `pool-policy.json`, or the landing script prunes on settle.

## Row 207 — a carried cargo gate builds cold in a per-worktree pool family (OPEN; owner: shem carry session; 2026-12-05)

Since F3 slice 1 (`ef5d6f4a09`) the pool family of a carry is removed after its worktree, in that order, through the pool's guarded removal, with three accepted cache-only residuals and busy assets left in place (`receipts/f3-final-review.md`). What remains is the cold build per carried commit (a carried `eprfs` run took 2562 s and 3383 s in the rehearsal). Would close it: the first real carry's observation that `carry-<12hex>-eprfs` disappears after settlement, and a decision on whether carried commits may share a warm family.

## Row 208 — the lander does not read a carried verdict as carried: the verdict now names its claim and grant (OPEN; owner: shem carry session; 2026-12-05)

Cross-reference to row 191. Since `8168a491bb` (on dev in `ef5d6f4a09`) a carried verdict names its carry claim and grant, which is what the lander reads. Under `GATE_CARRY_ADMIT=on` or `on-own` the lander's admission reads it and pairs it with the claim's record; the default `shadow` is unchanged and decides nothing. That read has run only in tests and in the rehearsal (a correct refusal of a red, `carrier-exit-nonzero`). Would close it: an admitted carried green end to end, and the steward's ruling on the setting.

## Row 209 — the one-shot carry command is unusable from a main checkout (OPEN; owner: shem carry session; 2026-12-05)

It passes a main checkout as the trusted root and refuses there on materialised submodules (`held-tool-watch`, before recipe launch). Safe, but the command cannot be used from a main checkout. Would close it: a trusted-root form that accepts a main checkout, or the command's documentation saying to use a worktree.

## Row 210 — the admission budget is 20 s and was measured at 3 s under one build (OPEN; owner: shem carry session; 2026-12-05)

An enforced admission ask has a 20 s budget, fail-closed, read from logs; the default shadow ask stays 1 s per ask and 2 s in all and cannot change reuse (`receipts/f3-final-review.md`, `gate-grant.mjs`). The orchestrator's brief reports 3 s measured under one build; the final review asked for a timing with both cargo seats busy and real folded history, and that is not measured. Would close it: the first real carry's timed `grantAdmission` call, and a budget that follows it.

## Row 211 — three gates key on the device's rustup default (OPEN; owner: shem carry session; 2026-12-05)

`dna-extern-lints` removes the pin through a null override in `pool-policy.json`, and its keys and runs resolve the device default; the WASM legs of `seam-contracts` and `elohim-address` do the same (the pool policy's own note). Keys differ between devices whose rustup defaults differ. Would close it: a manifest-declared toolchain, which needs a rakia build-manifest schema change.

## Row 212 — a gate prints a REFUSED preflight line and runs on anyway (OPEN; owner: shem carry session; 2026-12-05)

On 2026-12-05 `elohim-app` printed `REFUSED element-dists: unbuilt element package(s) a selected gate imports: elohim-core elohim-imagodei elohim-qahal` and ran on, to a red 208 s later (`logs/joint/elohim-app.log`; the rerun after the element builds was green in 526 s). Would close it: a REFUSED row in the preflight stops the gate before its recipe.

## Row 213 — 17 projects reran on the roll landing as "not enabled for reuse" (OPEN; owner: shem carry session; 2026-12-05)

The hook for `3897ee1376` reran, with seconds as run: `seam-guidance-contracts` 5, `gherkin-prepush-lint` 17, `schema-validate` 19, `address-profile-lint` 29, `schema-codegen` 31, `storage-client-ts` 33, `rust-style` 37, `cargo-bridge` 47, `domain-types` 49, `epr-app-package` 81, `epr-storage` 81, `dialogue-stasis` 121, `genesis-a2o` 302, `agentic-shift` 364, `agentic-tools` 366, `memory-ceremony` 527, `elohim-app` 562 (`logs/dev-landing-roll.log`). The orchestrator's note counted a smaller set. They are candidates for `gate_reuse` in `pool-policy.json`, each needing its read set named; `agentic-tools` is also held out by a 2026-11-26 ruling for a new gate.

## Row 214 — the rehearsal harness's stops cost about three hours (OPEN; owner: shem carry session; 2026-12-05)

The local rehearsal of a carried `eprfs` run lost about three hours to harness stops; runs 9 and 12 reached the real cold gate and both reds were faults of the harness's stub of the brit build ref. A reusable harness needs a real-tool passthrough stub and its lane flag read before the watcher's environment scrub.

## Row 215 — a carried stop could never confirm, because a fake answered for a contract the real tool does not keep (OPEN; owner: shem carry session; 2026-12-05)

Found by rehearsal run 13 (2026-12-05): `gate-live stop --now` confirms only after the run closes, but a carried run is closed by the watcher after confirmation, so every carried stop (deadline, yield, switch-off) was "unconfirmed after 3 attempts" and retained its worktree and about 7 GB of pool family. It failed closed. The suite's fake gate-live wrote the close itself, so the tests passed; a fake that answers for a contract the real tool does not keep hides exactly this. Closed by `327eb76a27` once it lands (`--until-stopped`, the watcher's own wait for its child, tests against the real gate-live). Residual: a real deadline stop on a carried gate has not yet been seen end to end. Wanted, as in row 197: one test per seam that uses the real program on both sides.

## Row 216 — a DNA Jenkinsfile edit selects an Edge build and deploy (OPEN; owner: shem carry session; 2026-12-05)

The roll of 2026-12-05 left the DNA pipeline red (Edge 1954 deploy refused, DNA 1544 failed), and the fix `e4e356426d` edits `elohim/holochain/dna/Jenkinsfile`, which selects an Edge build and its deploy step. A CI-only fix therefore cannot land without an `[edge:roll]` declaration, which needs the steward's word. A selection cost. Would close it: a ruling on whether a DNA Jenkinsfile edit that changes no artifact should select the Edge deploy.

## Row 217 — the DNA flake floats on upstream holonix (OPEN; owner: shem carry session; 2026-12-05)

`elohim/holochain/dna/elohim/flake.nix` asks `main-0.7` while `flake.lock` records `main-0.6`, so each run re-locks to upstream's tip, and the persistent cargo target keeps build scripts whose loader is gone. Described in `genesis/data/timeline/backlog/ci-sweettest-target-cache-outlives-nix-shell.md` (lands separately). Would close it: the lock regenerated against `main-0.7` at the rev CI runs, and the target keyed on the nix shell (`e4e356426d`).

## Row 218 — a carrier whose epr predates the watcher's follow form cannot heal itself (LANDED c2cb3501a, real-device recovery owed; owner: ethosengine carry session; 2026-12-05)

Seen on Ethosengine on 2026-12-05. The watcher at dev calls `epr bin follow … --health-repo` (added in `bbd72935a1`), but the device's head epr (`bafyreif5l5…`) was built before that flag, and nothing rebuilds it. Every start printed `follow brit refused arguments: unknown flag --health-repo; no carry`, then `stopped by the follow of brit; exiting 1`, and the supervisor restarted it four times. It was healed by hand, from a clean linked worktree at origin/dev: `epr bin follow --tool brit --repo <wt>`, then `--tool epr --repo <wt>`. brit went from 0.3.13 to 0.3.20 and epr to `bafyreihwtj2z…`. Would close it: a watcher that detects an epr older than the form it calls and either follows with the old form or says what to do, instead of counting abnormal exits.

Landed 2026-12-11 as `c2cb3501a`: on that refusal the watcher follows the tool once in the pre-F1 form; a moved head exits 4 (restart on new bytes), an unmoved one exits 0 and prints the hand cure above. Closes when a real carrier with a pre-F1 head epr records the recovery unattended (unattended-carry F1).

## Row 219 — `--ready-line` kills a watcher that execs python (OPEN; owner: shem carry session; 2026-12-05)

`epr device run … --ready-line` adds two readiness rungs: the stdout line, then an executable identity check (the sha256 of `/proc/<pid>/exe` must equal the launched epr). `epr flow carry watch` execs python, so the second rung can never hold, and ark marks `readiness_failed` and kills the watcher about 5 s after its ready line. The `readiness_failed` row in `ark.log` names no bound or time. Interim, ruled by shem for the trial: declare without `--ready-line`. Would close it: the watch verb stays the supervised process (branch `carry/c3-watch-stays-supervised`).

## Row 220 — supervisor kills count toward the watcher's abnormal-exit bound (OPEN; owner: ethosengine carry session; 2026-12-05)

Each readiness kill of row 219 left `held-tool-watch.carry.running` behind, so the next start counted one abnormal exit. Two such kills, then one start after a normal exit 4, reached the bound of three, and the watcher stopped itself (`stopped: 3 consecutive abnormal exits after ready`) without a pass. The cure needs the steward at the terminal. The runbook says a stop from the supervisor is an orderly end and is not counted; a readiness kill is not treated as one. Would close it: a kill by the supervisor ends in order, or the runbook says that it does not.

## Row 221 — seven packages have tests that no gate runs (OPEN; owner: shem carry session; 2026-12-06)

Measured by the ThinkPad on 2026-12-06 at 17:22Z while reworking the Cargo test coverage check (`origin/self/cargo-test-selection`): of 99 Cargo manifests outside submodules, seven packages have tests that no gate runs: `bridges/did` `did-bridge` and `did-tests`, `bridges/valueflows` `valueflows-tests`, `crates/doorway-client`, `elohim/elohim-render` (11 render tests), `elohim/elohim-agent/gate-client` (9), and the infrastructure DNA zome. A green dev says nothing about them. Ruled by the orchestrator: the check lists them as explicit debt, each with what runs it today, and an entry fails as stale once a gate owns its package; no new gate or CI dispatch rides that ref. The same class as the `hc-*` shell tests under no gate (plan `2026-12-02-unattended-gate-carry-plan`, finding C of 2026-12-06): a test exists, nothing runs it, and nothing said so. Would close it: a gate that owns each package, each debt entry deleted as it turns stale, or a ruling that a package's tests are run by hand and by whom.

## Row 222 — a renewed carry grant does not reach a declared watcher without a redeclare (OPEN; owner: shem carry session; 2026-12-06)

Seen on Ethosengine on 2026-12-06 (its report at 16:41Z). After the steward renewed the carry grant (commitment `bafyreiba2nipbhde2cwobb4ebr5ndjkxxr2yhaqhmzrkrr4oaknhrgunyy`, valid to 2026-12-07T14:18Z), the carrier's `carry-watch` was still declared with the expired grant, so each start refused and exited, and no proposal for trial 10 arrived; the renewed grant was in no declaration. The hand-over on Shem said nothing, so the lander did not learn that no admitted watcher was live. Cured by hand with the runbook's redeclare (stop, declare with the new grant, reload the supervisor) at about 16:50Z; both trial-10 proposals then arrived. Would close it: a renewal reaches the declared watcher without a redeclare, and a hand-over says when no admitted watcher is live for the grant its misses need.

## Row 223 — two orchestrator tests read shared host state and fail under concurrent load, and a third races its own fixture (OPEN; owner: shem carry session; 2026-12-06)

Seen by the ThinkPad on 2026-12-06 between 17:40Z and 17:54Z, in full gate runs under an 8-core load, on code its refs do not touch. `genesis/orchestrator/prepush-landing.test.mjs:274`, the lease-release fixture of `origin_unreadable_for_fetch_lands_on_gits_base_and_says_so`, polls for the `release` call and times out in the full named gate; it passes alone and on retry. `genesis/orchestrator/gate-recipe-key.test.mjs:887`, in `a hung just is killed at its deadline and leaves no temporary directory`, compares every `gate-recipe-dump` entry in the host temporary directory before and after a fixture whose deadline is 300 ms, so a concurrent command that creates one in that window fails it; it passes with a private temporary directory. Both lines verified at dev `67ad9b340b`. The second is cured for `orchestrator-tree` by the first envelope slice (`feat/tree-env-closed`), which gives the tree run a private per-run temporary directory; both are evidence for the orchestrator's 17:52Z ruling that a gated test reads no host state. Would close it: each test reads only state its own fixture creates (a private temporary directory, a poll bound that does not depend on host load), or the test leaves the gate with a stated reason. A third, which reads only files its own fixture writes, reported by the ThinkPad and checked by the orchestrator against dev at 19:50Z: `genesis/orchestrator/gate-stop.test.mjs:116` waits only for the grandchild's pid file, and line 117 then reads the leader's and the child's, which their writers may not have written yet (ENOENT on the ThinkPad under load); verified at dev `cbad1bf0ea`. Its cure, waiting for all three files, rides the gate-machinery join (`origin/self/gate-machinery-join`, being assembled on Ethosengine).

## Row 224 — the dev landing lane cannot be claimed while an admitted sibling exchanges slowly (OPEN; owner: shem carry session; 2026-12-06)

Seen in join 8 on 2026-12-06. Two attempts passed every gate and were refused at Phase L: `ALL CLEAR (1880s)` then `the override did not take effect within 698s (one silent sibling is covered; two are not). Nothing was pushed.` at 20:28:12Z, and `ALL CLEAR (1118s)` then the same at 693 s, 21:05:01Z (`genesis/local-dev/carry-1203/logs/land-join8b.log`, `land-join8c.log`; `.git/landing/settle.log` `refused claim rc=3` at 20:28:11Z and 21:05:01Z). The lane is claimed only after the gates, so each refusal cost a whole landing's gates. A claim is effective only when every admitted device acknowledges it within `confirm_wait_s` 10 s, and the offline override takes effect only ttl plus `max_skew_s` plus `fence_margin_s` (600 + 30 + 30 = 660 s) after the device was last seen (`genesis/agentic/bin/berth` `_settle_steward`; `genesis/agentic/pool-policy.json` `berth.channel`). A sibling that is alive but exchanges every one to two minutes satisfies neither, and each sighting moves the override out. The refusal then names two silent siblings, when there was one, alive and slow. Measured: a probe claim at 21:07Z was refused while the ThinkPad's head stayed at seq 52861 for 121 s. The cause on that device was gossip "reachable but mute", with heads folded only by the recovery path about every 180 s; after its peer daemon restarted at the steward's request at about 21:21Z, a probe confirmed in 12 s and the landing claimed in 9 s (`land-join8d.log`). Also seen, not explained: the ThinkPad reported folding Shem past the claim's seq at 20:56:24Z and the claim never read effective. Three options, none chosen: claim the lane before the gates; make confirmation tolerant of a live sibling that exchanges slowly; or, inside today's rule, have the slow sibling go plainly silent for 660 s before the claim. Would close it: one of those, ruled, and a refusal that names the slow device and its cadence. Why that device's gossip went mute is open separately.

Root cause of the unexplained claim, found on 2026-12-06 at 23:33Z by an Opus agent on `fix/lane-probe` and confirmed by its Codex review (`genesis/local-dev/carry-1203/receipts/lane-probe-review.md`): when a renew saw the slow sibling again, `_settle_steward` withdrew the offline override and re-claimed through the public claim while still inside the outer claim's envelope guard, which holds the session flock shared. `epr session prepare-berth` needs that flock exclusive, so the re-claim always failed with a 5 s lock timeout, after the old lease had been released, and the hook's patient retry made a fresh offline claim whose override ran from the newest sighting. The ledger shows the withdrawal three times in `land-join8c.log`'s Phase L, at 20:56:47/50, 21:00:37/40 and 21:04:27/30 (`is back: override withdrawn`), matching its three `the store lock was busy on renew` lines; so the acknowledgement at 20:56:24Z belonged to a claim released at 20:56:50Z. The old test stubbed the guard. Not verified: whether a poll could have read effective between 20:56:24Z and 20:56:47Z. The fix, after two Codex rounds and the orchestrator's rulings of 23:39Z and 00:19Z: the re-claim runs inside the held guard, with a withdrawal test that takes the real shared flock; a read-only `berth claim dev-integration --ready` probe before any gate of a dev or main push, which writes no lease, override, session or channel record, defaults to `warn`, and under the opt-in `refuse` refuses only on exit 3 whose last stdout line is `lane-ready@1 verdict=cannot resource=dev-integration` (`.husky/pre-push.bash:529-531` at `f29129038e`); and a deadline refusal that names the device. Stated residual: after the withdrawal releases the old lease there is a lease-free interval in which another device may claim; the re-claim's settle decides. It is in join 10, `join/lane-probe-10` `f29129038e`, which landed on dev at 01:06:16Z on 2026-12-07 in one attempt (`land-join10.log`; settle `landed dev=f29129038e69 tool=brit held=13s released=ok`). The three options above remain unruled: the probe warns before the gates and does not change when the claim happens.

## Row 225 — a busy carrier cannot defer its acknowledgement, and the lander learns of a decline only by running the gate (OPEN; owner: shem carry session; 2026-12-06)

Seen in join 8's first attempt on 2026-12-06 (`genesis/local-dev/carry-1203/logs/land-join8.log`). The `steward-node` proposal passed 22 of 22 grant checks on the carrier, which deferred its acknowledgement 12 minutes to finish its own gates; the window is 120 s (`ACK_WINDOW_S = 120`, `genesis/agentic/bin/held-tool-watch:3563` at dev `cbad1bf0ea`), so the proposal was declined as unanswered (the orchestrator's note of 19:35Z). The lander printed `steward-node carry: shadow: no admitted device carries this miss; waited 0s` and ran the gate itself, green in 1,390 s. A carrier has no answer between acknowledging within 120 s and silence. Would close it: a carrier can say "later, by <time>" and the lander can choose to wait for it, or the lander is told of a decline as it happens, before it runs the gate.

## Row 226 — a ref that edits an inventoried bootstrap program must move its pin and run the inventory test before review (OPEN; owner: shem carry session; 2026-12-06)

Seen in join 8's first attempt on 2026-12-06 (`genesis/local-dev/carry-1203/logs/land-join8.log`, `PRE-PUSH GATE: FAILED (3017s)`). The berth note-limit fix (`e2e4b0d3f7`) edits `.claude/hooks/_observation.py` and `genesis/agentic/bin/berth`, both audited bootstrap programs, and did not move their sha256 pins in `genesis/orchestrator/gate-bootstrap-inventory.json`, so `orchestrator-tree` (244 s) and `agentic-tools` (556 s) failed with every coverage test naming them unaudited. Its review had approved the change without running those two gates. Cured by an audit of the delta and a re-pin (`cbad1bf0ea`); the red cost one landing's gates. Would close it: a ref that edits an inventoried program moves its pin and runs the inventory test before it goes to review, and a review of such a ref asks for that run.

## Row 227 — the P2s left by the closing rulings on the gate-machinery refs (OPEN; owner: shem carry session; 2026-12-06)

Sent to the backlog, not held, by the orchestrator's closing rulings at 20:43Z (receipts under `genesis/local-dev/carry-1203/receipts/`). Each is a Codex P2 on an approved ref: (1) the byte cap in the read selector can under-count on a buffered producer, because command substitution strips trailing newlines and NULs before the length is measured (`read-select-followup-review4.md`, `test/read-select-followup` `543030cd60`); (2) the Cargo test coverage check compares paths, not committed bytes, and an early discovery or legacy exit and a selection deadline lack the complete list of manifests not examined (`cargo-test-selection-review6.md`, `origin/self/cargo-test-selection` `0e239b4629`); (3) the envelope's `epr` version pattern is unanchored, and a version probe has no forced kill after its 10 s timeout (`tree-env-review3.md`, `origin/self/tree-env-closed` `d0c6ddec9a`); (4) the reader's rescan bound, 20 passes or 2 s, is reached silently (`rung4-review7.md`, `origin/self/jenkins-gate-key-shadow` `aa3f736ee1`). Would close it: each fixed with a test, or ruled acceptable with its reason written where the code is.

## Row 228 — the tree envelope still exposes node's directory, and the tools beside node in it (OPEN; owner: shem carry session; 2026-12-06)

Seen on Ethosengine on 2026-12-06 in the gate-machinery join. With node's directory first on the envelope's PATH, `/usr/local/bin` on that device, its image copy of `just` 1.59.0 shadowed the declared 1.58.0, and `orchestrator` (exit 1 in 726 s) and `orchestrator-tree` (exit 1 in 371 s) failed with three reds in `gate-recipe-key.test`. The orchestrator ruled at 22:54Z that a declared tool is never shadowed, and `8287d13a5c` (on dev `4ad3da82c7`) puts the private tool directory first, then node's directory, then the system directories (`genesis/orchestrator/suite-env.mjs` `constructEnv`). Stated residual of that ruling: node's directory is still on PATH, so any undeclared program beside node there (on Ethosengine, everything in `/usr/local/bin`) is reachable from inside the envelope and is in no key. Would close it: node itself becomes a declared tool reached through an envelope wrapper, so its directory leaves PATH, with a test that an undeclared sibling of node is not found.

2026-12-07: fixed on `self/tree-env-node-declared` by Ethosengine (`b52295cbfd` in join 12): node enters the envelope as an exec wrapper to `process.execPath` in the tool directory, and its directory leaves PATH; the key row is unchanged (Codex, `genesis/local-dev/carry-1203/receipts/tree-env-node-declared-review.md`). The envelope PATH is now the tool directory, then `/usr/local/bin:/usr/bin:/bin`. Residual, reported by Ethosengine: its node is in `/usr/local/bin`, which is also a system directory, so `npx` and the other programs there stay reachable (row 239).

## Row 229 — a shell tool that vanishes after its probe is recorded as a red (OPEN; owner: shem carry session; 2026-12-06)

Codex P2 in `genesis/local-dev/carry-1203/receipts/gate-machinery-join-review.md` (at `80771ef40b`), sent to the backlog by the orchestrator's ruling of 23:31Z. When a fixture tool passes the tree envelope's probe and is gone when the shell fixture checks it, `genesis/orchestrator/hc-shell-fixture.mjs` prints `REFUSED: missing required tool` and returns status 1 (`:22-24` at `f29129038e`), which the suite records as a red rather than as NOT RUN. It is a false red, never a false green. Would close it: a tool missing at fixture time is reported as NOT RUN with exit 73, like a missing tool before the run, with a test that removes a tool between the probe and the fixture.

2026-12-07: fixed in the same ref (`b52295cbfd`): a tool gone at fixture time returns 73 and NOT RUN. Codex's P1 on it (an earlier real failure followed by a vanished tool returned 73 and erased the red, `suite-run.mjs:210`) was taken by the orchestrator at 04:50Z and fixed in `f07eb1faaf` (a red already seen stands; the test fails before the fix, by Ethosengine's report). Both are in join 12.

## Row 230 — the second-seat carry terms decline every gate but one, and the term itself is unmeasured (OPEN; owner: shem carry session; 2026-12-06)

Seen in join 8 on 2026-12-06: the lander's second-seat carrier declined `steward-node` on all four attempts with `builds with an undeclared number of jobs, not 1` (`genesis/orchestrator/gate-carry.mjs:142` `termsRefusal` at `f29129038e`), because `steward/node` declares no `CARGO_BUILD_JOBS`; the terms decline `eprfs` too, which declares 6 (`elohim/eprfs/build-manifest.json:75`); only `elohim-storage`, which declares 1 (`elohim/holochain/build-manifest.json:424`), meets them (the orchestrator's correction of 21:44Z). The orchestrator ruled at 21:52Z that `steward-node` gets no declared job count tonight: a manifest edit would re-key it and slow it unmeasured, and the open question is the term itself, what two seats may build at once on this device. Would close it: a measured run of each gate at the candidate job count, recording peak memory and wall clock, and the term ruled on those measurements.

Measured on Ethosengine on 2026-12-07 (24 cores, a cold slot each, 727 compiles; its note #7924): `CARGO_BUILD_JOBS=1` exit 0 in 1,241 s, peak 7.5 GB; the device default of 4 jobs exit 0 in 638 s, peak 7.7 GB (peak is a 1 s sampled RSS sum of the gate's process tree, shared pages counted twice). Ruled by the orchestrator at 05:18Z: `steward-node`'s manifest does not declare one build job, which would double the gate on every device to make it carriable. The one-job term was taken from `elohim-storage`, where one job cut the peak from 15.4 to 5.4 GB; for `steward-node` it is the wrong proxy. The cure is in the grant's term (a job count up to a memory bound per project), and the term is the steward's to word at the carrying device.

## Row 231 — `just dev prep` run before a worktree's first commit selects nothing and leaves the submodules unchecked-out (OPEN; owner: shem carry session; 2026-12-06)

Reported by the Codex lane on Shem at 22:14Z on 2026-12-06 (household note #6465): a prepared `agentic-shift` run first refused with `not checked out: elohim/brit elohim/rakia sophia`; prep had been run before the commit, when it selected no projects; after the commit `just dev prep` populated the pins and both the hook and the gate passed. It is the second occurrence: the first was seen earlier in the sprint on Shem, not recorded at the time. Related, not the same: row 11 (prep exits 0 with an empty submodule checkout), row 25 (a harness-made worktree is not prepared) and row 198 (an unprepared landing worktree makes a green gate exit 1). Would close it: prep checks out the attested submodules whatever its project selection, or says plainly that it prepared nothing and why.

Raised (2026-12-07): it struck again. The first hand-over push of the roll child from a fresh worktree (`.worktrees/roll-join-11`) was refused at 04:57Z by `REFUSED node_modules: no installed workspace` (`genesis/local-dev/carry-1203/logs/handover-roll-join-11.log`); after `pnpm install` the second push went through (`handover-roll-join-11b.log`). The orchestrator counts two refusals tonight; the logs hold this one, on `node_modules` (its submodule rows read ok). Each costs a push and its preflight.

## Row 232 — a session's model is recorded only from the main checkout, and commits made before that carry no measured trailers (OPEN; owner: shem carry session; 2026-12-06)

Seen on Ethosengine on 2026-12-06 in the gate-machinery join: its session record had no model, so the commit hook said UNMEASURED and the seven assembler commits carried no measured trailers. `epr session open --model` from its main checkout cured it; from a worktree it was refused as a session conflict (the orchestrator's ruling of 23:31Z). The empty commit `ddec879313`, on dev, names the seven commits with measured trailers; history was not rewritten. A different cause of the same warning, reported by the ThinkPad: its launcher commit `552db0d41` was UNMEASURED because `CODEX_HOME` was not mounted in the hook's environment. Would close it: a worktree can record its session's model, or the refusal names the main checkout as the place to do it, and an agent learns of a missing model before its first commit rather than after.

## Row 233 — the Hydrator's P2s left for the mount station (OPEN; owner: shem carry session; 2026-12-07)

From the independent review of the first slice of on-demand-source 1D (`origin/self/on-demand-source-1d-core` `6fb7523905`; `genesis/local-dev/carry-1203/receipts/on-demand-1d-core-review.md`) and the orchestrator's ruling of 00:03Z, which made five other findings conditions before the slice joins the roll batch (`genesis/docs/superpowers/sprints/2026-12-06-on-demand-source/coordinating-seat-rulings.md`) and left these for the mount station: `Hydrator<'a,S>` borrows its store and takes `&mut self` on every read; `fetch` passes the descriptor as the tier root, so a metadata record and its v1 node share one `(root, path)`. Also in the review, not named in the ruling: `built[...]` (`eprfs-core/src/source.rs:177`) panics on a hash cycle where `get` would refuse; and no check enforces the no-Git rule on the new files, only review. Would close it: each settled before the mount and tier stations depend on the API, or ruled acceptable with its reason written where the code is.

## Row 234 — the lane probe prints no line when the lane is ready (OPEN; owner: shem carry session; 2026-12-07)

Seen in join 10 on 2026-12-07, the first landing to run the hook with the lane probe (`f29129038e`): `land-join10.log` has no line from the probe, because a ready verdict is silent. Run by hand by the orchestrator at 00:50Z, `berth claim dev-integration --ready` exited 0 in 5 s with no output. So a landing log cannot show that the probe ran or what it saw. Would close it: one line on a ready verdict naming the siblings acknowledging and the seconds taken, with a test.

A false warning, 2026-12-07: before the gates of the DNA heal landing, the probe warned that the lane would not be confirmed now, naming both siblings as exchanging (last head folded 28 s ago) but not acknowledging this device's seq 130341; after the gates the claim confirmed in 12 s (`genesis/local-dev/carry-1203/logs/land-dna-heal.log`, lines 5 to 9 and 4557). A warning that the claim then contradicts should be read against row 224's confirm window.

## Row 235 — verify-projected-head fails the validation build after the quiesce gate has already closed as DID NOT MEASURE (OPEN; owner: shem carry session; 2026-12-07)

Seen in `elohim-edge/dev` #1974 (validate-only) on 2026-12-07: the quiesce gate polled 45 minutes with `B-content=502` and closed `FLEET-CHURNING: deadline 2700s exceeded — DID NOT MEASURE; this is a no-measure outcome, not a failure` (console line 406); the build then ran `verify-projected-head.sh https://elohim.host elohim-host-landing auto`, which failed on `reason=HTTP-502` (line 686), and the build ended FAILURE. So a run that declared itself unmeasured is recorded as a failure by a later step reading the same unreachable host. Live fault: `alpha-b-doorway-502-through-shem-ingress-controller-after-roll`. Would close it: after a DID NOT MEASURE outcome the head check either does not run or ends with the same no-measure outcome, with a test.

## Row 236 — a deploy reports Deploy OK while the public hostname of a doorway it just rolled answers 502 (OPEN; owner: shem carry session; 2026-12-07)

Seen in `elohim-edge/dev` #1973 on 2026-12-07: description `hApp:OK | Push:OK | Deploy:OK`, while its console line 5672 printed `WARNING: federation peer (elohim.host / alpha-b) failed its public /health check — peer may be down or running a stale deploy; see Dataplane Validation`, and `https://elohim.host` stayed 502 (the live fault above). The check exists and only warns; the deploy's verdict does not read it. Would close it: a just-rolled doorway whose public `/health` fails after a bounded wait makes the deploy at least UNSTABLE with that reason, or the reason is written why it must stay a warning.

## Row 237 — Jenkins live-log reads of a running build time out through the MCP (OPEN; owner: shem carry session; 2026-12-07)

Seen all night on 2026-12-07 by the orchestrator and by an observer agent (the orchestrator's note on DNA #1563): reading the console of a running build through the Jenkins MCP timed out; only the status endpoint answered; the finished log read at once. So a red in a long build is learned only when it ends. Would close it: a bounded tail read of a running build (a byte range or the last N lines) that answers within its bound, used by the harvest lane, or the limit written where the harvest lane reads it.

## Row 238 — a subagent's commit also carries the session's model trailer, though another model did the work (OPEN; owner: shem carry session; 2026-12-07)

Seen in commits on dev and in join 12: `8775fba3a2` and `23a1e355d5`, written by an Opus subagent, carry both `Co-Authored-By: Claude Opus 5.5` with its session and `Co-Authored-By: claude-fable-5-2` with the parent session `4a99cf85`; the docs commit `f9fdac5e52` (round 10, an Opus subagent) carries the same pair. The likely path (not traced here): the prepare-commit-msg hook appends the trailers of the session envelope it finds, which for a subagent is the parent's. The trailers are participation claims, not identity, but here one names a model that did not write the commit. Would close it: the hook can tell a subagent's commit from its parent's and names only the model that acted, or the convention says the parent's line means "dispatched by".

## Row 239 — node's directory is also a system directory on Ethosengine, so `npx` stays reachable in the tree envelope (OPEN; owner: ethosengine carry session; 2026-12-07)

The residual of row 228's fix, reported by Ethosengine with `b9c40e9d4`: node is declared as a wrapper and its directory left the envelope's PATH, but on that device node lives in `/usr/local/bin`, which the envelope keeps as a system directory, so `npx` and every other program there is still found and is in no key. The same holds on Shem, whose node and `just` 1.58.0 are in `/usr/local/bin`. Would close it: the envelope's system directories exclude node's directory when it is not a standard system path, or each program in it that a suite calls is declared, with a test that an undeclared program beside node is not found.

## Row 240 — nothing alerted on six hours of 502 on the apex (OPEN, a habit candidate, not a fix; owner: shem carry session; 2026-12-07)

`https://elohim.host` answered 502 from about 07:17Z to 13:30Z on 2026-12-07 (backlog `alpha-b-doorway-502-through-shem-ingress-controller-after-roll`). In that time the validation run, Edge #1974, failed once and was not re-run; the deploy that caused it, Edge #1973, reported Deploy OK with a WARNING line (row 236); and the orchestrator went SUCCESS twice, #2586 and #2587, both `No builds needed` runs that read no public hostname. No pipeline, probe or device sense raised the outage; it was found by a seat reading the failed validation run, and cured when the steward replaced the ingress controller pod. Would close it: a declared, checkable behaviour, a habit with its own check, that a public apex hostname answering 5xx for more than a bound is raised to the steward within that bound, whatever ran or did not run in CI.


## Row 17, delta 1 (2026-12-07) — the setter is found: a sourced env file, held by the code server since workspace start

On shem every editor terminal carries `EPR_BIN=…/epr/bafyreibrqq…/epr` (epr 0.3.2), even though no rc file exports it today. The source was `genesis/local-dev/stasis-runtime-wiring/runtime.env`, which `~/.bashrc.d/stasis-runtime.sh` sources. That file exported the pin until 2026-11-15, when the line was commented out ("the EPR_BIN candidate pin … is retired"). The workspace started on 2026-11-10 with the export still live. The VS Code server resolved the shell environment once at start and keeps that value in memory, so every terminal opened since inherits it: the oldest live terminal shell started at 15:21:16, five seconds after the pty host, and the pty host's own `/proc/<pid>/environ` does not show it, because node changes `process.env` after exec. Evidence: `/proc/<pid>/environ` of ten live terminal shells, all with the same value. The cure needs no code: the next workspace restart drops it, since the file no longer exports it. What stays owed is in Row 54 and in the launcher change planned in the toolchain sprint (`genesis/local-dev/toolchain-sprint/`, Phase 2): ignore an `EPR_BIN` older than the device head, with a warning.

## Row 54, delta 1 (2026-12-07) — same root as Row 17, delta 1

The `bafyreibrqq…` value the sessions inherited on 2026-11-20 and 21 is the one `runtime.env` exported until 2026-11-15 and the code server still serves (Row 17, delta 1). The launcher change that answers both rows is batched with the Phase 2 eprfs landing of the toolchain sprint, because `elohim/eprfs/device-runtime/**` is an Edge input and its bump selects a fleet roll.

## Row 178, delta 1 (2026-12-07) — cure (b) taken as an admission list, cure (a) in the image

Both cures are now taken.
- (a) In the image: che-devworkspaces `bfd612c` (main `a16cf24`) pins `JUST_VERSION=1.58.0` with a sha256. On 2026-12-07 the tarball (`4a5cc2f5…931d`) and the binary (`3ad66571…2042`) were verified against upstream's SHA256SUMS. The image builds on that commit are the operator's to run.
- (b) In the reader: the exact-version check in `gate-recipe-key.mjs` becomes `ADMITTED_JUST`, a declared list of version lines (today `just 1.58.0`). Admission stays by identity, and nothing runs a candidate `just` at gate time to decide trust. A version joins the list only after the new probe passes against that binary: `JUST_PROBE_BIN=<binary> node --test genesis/orchestrator/just-admission.test.mjs`. The probe makes the candidate the only `just` on PATH and checks four things:
  - the nested lookup runs the local justfile, not a parent's;
  - the lookup is case-insensitive and takes a leading dot;
  - beside every counted spelling, no other file name is preferred;
  - the production reader closes the same recipes over its dump and leaves the same ones unresolved.
  - its dump, and the reader's closures, over a golden fixture equal those recorded from 1.58.0 (`just-admission.golden.json`). Any schema change is refused until a person reviews it and re-records the golden.
  - each of the 27 settings the dump reports, and each of 19 recipe attributes, configured alone, is refused by the reader.
  A wrapper that climbs to the parent fails three of its tests, and one whose dump renames a parameter's default fails one.
- Independent read-only Codex reviews checked the change. Nineteen rounds returned FIX FIRST; the first eighteen carried forty-eight P1s, all fixed: forty-four in the probe (most by the golden comparison and its coverage tests: fields, settings, attributes, parameter kinds and expression forms) and four in the reader (a relative TMPDIR broke its dump, failing closed; a dependency missing from the dump was dropped instead of refused; its dump cache ignored the environment just expands strings from, a defect older than this work; a relative PATH entry let a nested call resolve another just). Round 19 found a fifth, also fixed: a justfile that unexports PATH let a nested call resolve on the shell default path. The probe gaps it and earlier rounds left are row 241 (device-local receipts `genesis/local-dev/toolchain-sprint/review-1.1*.md`).
- Admitting `just 1.59.0` needs that binary and a probe run; nobody has made that run yet.

## Row 241 — the just admission probe's known coverage gaps, to pay when a second version is proposed (OPEN; owner: whoever proposes the next `just`; 2026-12-07)

The landing seat ruled on 2026-12-07 that the probe's coverage gaps are P2 by their nature: the probe decides nothing at gate time, `ADMITTED_JUST` holds only `just 1.58.0`, and a gap can matter only when someone proposes a second version, which is itself a reviewed change to that list. Passing the probe is necessary for that change and not sufficient (the comment on `ADMITTED_JUST` says so). Nineteen Codex rounds (receipts `genesis/local-dev/toolchain-sprint/review-1.1a..s.md` on Shem, untracked) found dump shapes the golden fixture did not hold; most were then added, and these remain open, each a shape a candidate could dump differently and still pass:
- an escaped string in a dependency argument: `(p "\t") (p '\t')` runs `p` twice on 1.58.0; a candidate keeping the double-quoted escape literal would merge them (round 19);
- argument vectors of `windows-shell`, `dotenv-command`, `[script(…)]` and `[metadata(…)]` held with fewer than two entries or in sorted order only; repeated `[env(…)]` attributes; both pattern arrays of `[arg(…, pattern=…)]`; format strings with their interpolations in reverse order (rounds 14 to 19, all P2; settings and attributes are refused by the reader whatever their arguments);
- file-name precedence beyond the sampled spellings and competitors (every round, P2);
- within one process, the reader caches a binary's version and dump by its path, file identity (device, inode, size, mtime) and environment; a same-length rewrite of the binary that preserves its mtime is read from the warm cache (older than this work, where the key was the path alone; review-1.1u.md);
- the closure cache (`recipeClosureAt`) is keyed without the environment; inventory asks for fresh closures, so only a same-process caller that does not could reuse a stale one (round 19, P2).

Admission still compares the version line only: a binary whose `--version` prints `just 1.58.0` is admitted whatever its bytes. The 1.58.0 tarball and binary sha256s are recorded beside `ADMITTED_JUST` as a record, not a check; the binary's sha becomes the check when the tool manifest (Phase 2 of the toolchain sprint) declares `just`.

Retire when: a second version is proposed and these shapes are either held by the golden or ruled out with a reason, or when the binary sha is the admission check and the probe is retired with it.

## Row 242 — one arrival command after a workspace start: `device-arrive.sh --full` (OPEN until postStart runs it; owner: shem toolchain session; 2026-12-07)

The toolchain sprint's item 1.3. `.claude/hooks/device-arrive.sh` (package `.epr-meta/elohim/packages/hooks/device-arrive.json`) gains a `--full` mode, for a hand run after a workspace start and, once one restart has exercised it, for the devfile's postStart. It is a block of its own ahead of the hook, which stays byte for byte as it was. It does the conditions a restart wipes, each idempotent, fail-open and bounded with a forced kill, one line each: trust of the checkout (`safe.directory *` when missing), the hooks path (`.husky/hooks-path.mjs`, the step setup-git runs: the main checkout's `.husky/_`, copying complete shims there when it lacks them, or else its tracked `.husky`), an XDG check that only reads, the embed model (`embed-model-provision`, 120 s, so an offline start goes on) and device memory. It then checks EPR_BIN for that run only and arrives without opening a session; `epr device arrive` ends with the device status, whose lines name each cure. It always exits 0, because a failing postStart command stops the ones after it. It writes no Claude session environment file. The block itself neither calls the epr bootstrap worker (a background build that may need the network; it says how to run it) nor starts the peer daemon (the devfile names serving an operator act); what `epr` does is its own, as for the hook: `epr device arrive` may restart a running peer daemon onto the head, and the launcher queues the bootstrap build on a device with no release head (residual (c) below). Corrected 2026-12-07 at the integrator's word: the first wording said `never` of both.
Measured on Shem, 2026-12-07: 17 s, exit 0, every step `ok`; the status's degraded lines were the peer daemon (a release behind; restart `epr peer serve`), the device supervisor and the feedback recorder, none of them a restart condition. The devfile is unchanged this restart. Owed: one restarted device runs it by hand (once per device, and not while a landing or a carried gate is in flight: `epr device arrive` may restart a running peer daemon onto the head), then postStart switches to it (replacing setup-git, setup-embed-model and setup-device-memory). The PVC Rust toolchain step joins it in Phase 2.
Review, two rounds under one bar stated in the first prompt (receipts `genesis/local-dev/toolchain-sprint/review-1.3a.md`, `review-1.3b.md`, local to Shem). Round two's cheap findings are fixed: `set +e` against an exported errexit, a timed-out trust lookup decides nothing, the XDG directory test is bounded, a failed arrival says so. Residuals, ruled by the author and left to the integrator's judgment: (a) with no argument, an absent node makes `sh` name a later line number in its `command not found`; the hook's code is byte for byte dev's, so this is the shell's location, not the hook's behaviour. (b) A bound N kills at N+5 s. (c) The launcher behind any `epr` call (dev's hook does the same) touches the release's `.used` marker and, on a device with no release head, queues the detached `native-epr-bootstrap` worker (a cargo build that may use the network, unbounded); `--full` cannot opt out, and an opt-out is a launcher change for the Phase 2 eprfs batch. (d) `embed-model-provision` on a cold cache stages Chroma's download under `$HOME/.cache/chroma`, as the devfile's setup-embed-model already does.

## Row 243 — no gate selects the hook tests, though one gate runs them all (OPEN; owner: shem toolchain session; 2026-12-07)

Every session on every device runs `.claude/hooks/device-arrive.sh`, and nothing runs its tests on a push. Row 242's three landings selected no gate (`gate-runner.mjs --changed-file-list --names` printed nothing; `epr flow context` reads `no gate project covers this path`); the tests ran only by hand. A gate does run them: `memory-ceremony` (genesis/build-manifest.json) runs `python3 -m unittest discover -s .claude/hooks/__tests__ -p '*_test.py'` (genesis/orchestrator/gate-memory-ceremony.sh:38), and lists `.claude/hooks/__tests__/*_test.py` in its `inputs.sources`. It declares no `steps`, and `pool-policy.json` names it `no step fingerprint: gate-only inputs`. Selection does not pick it for that test file, for `.claude/hooks/device-arrive.sh`, or even for its own declared source `.claude/epr-meta/measures.yaml`, while a control path (`genesis/orchestrator/gate-runner.mjs`) selects normally (all three read 2026-12-07 on Shem at c389320869). So the hooks suite has a gate and no way to be selected into it. Owed: decide whether hook tests belong in memory-ceremony or in a small gate of their own with a step fingerprint, and make a change to `.claude/hooks/**` select it; until then a hook change is proven only by a hand run named in its commit. This belongs with the selection work, not with hooks: a gate project with sources and no steps, which selection never picks, is a gate that cannot run on a push; the recipe-select shadow (`GATE_RECIPE_SELECT`, row 141) is where it is decided. Not wired today, at the integrator's word. Retire when a change to a hook or its test selects a gate that runs `device_arrive_test.py`.

## Row 5, delta 1 (2026-12-07) — brit rebase refused a two-file append conflict on its journal budget (for the brit lane)

From `.worktrees/arrive-full` (submodules initialised, `node_modules` installed), on brit 0.3.20, `brit -C <worktree> rebase origin/dev` with three inputs stopped on the first, on append conflicts in two Markdown files and `genesis/manifests/habits.yaml`. Resolving and then `brit add` failed with `Conflicted indexes require Git for this operation`. The form is `brit rebase --stage -- <paths>`. `--continue` then refused before writing anything: the journal was 213394905 bytes, and 650323289 for the step, times the 5/4 safety factor, could exceed the 1073741824-byte scratch limit. `brit rebase --abort` took more than 300 s and left a retained copy of 847 MB at `.git/worktrees/arrive-full/brit-rebase-retained/ac42417439891bef1ed510334b3e7e8346a93756/2`. Leave that copy for the brit lane to read before anyone removes it: removing the worktree would remove it too. Git fallback, stated in the session: `git rebase origin/dev` with the same resolution, head c389320869 (landed); the changed hook, test and package files were byte-identical to the pre-rebase head. What to read first: why a three-commit step sized at 650 MB when its diff touches seven text files (the worktree's submodules and `node_modules` are the suspects).

## Row 244 — stasis guidance woke the session after every Stop and was never delivered; the steward's answer was never recorded (delivery and answers CURED by the change that carries this row, pending its landing; the parked-ask batch OPEN; owner: shem toolchain session; 2026-12-07)

On Shem, session e19061a2, the Stop hook blocked after every turn with `Stasis guidance is ready. Read it at your next hook`, and no hook ever delivered it. `delivery.jsonl` held six unconsumed rows for `main` (seqs 4, 11, 14, 20, 22, 25; incidents :62, :82, :89) and not one `receipt`, `park-state` or `batch` row. An AskUserQuestion naming incident :82, answered by the steward, recorded nothing either.

The cause is two budgets reading one fact. Delivery, the parked-ask batch and answer recording all sit in `live_hook` behind `snapshot`, a native `epr session stasis status` read, which must finish inside the sensor's inner deadline (1.4 s from process start, after the transcript scan). On Shem that read took 1.70, 1.70 and 1.83 s (2026-12-07), and `early-stops.jsonl` records `inner-deadline` before the decision. The `--rewake` watcher runs without that deadline, with `snapshot`'s 2 s, so it saw the same rows as pinned and woke the session, once per Stop sequence, for rows the hook could never deliver.

Cure (`genesis/agentic/stasis_control.py`): every `snapshot` that gets a native answer remembers it beside the session's journal (`pin-verdict.json`: native's `policyCid` and `policyState`, the sha256 of the exact policy bytes it read, the time), and forgets it when native answers anything but pinned. Only the delivery section of `live_hook` (PostToolUse, UserPromptSubmit, Stop) reads it, and only when its own native read gave no answer at all (an answer of any kind, policy bytes that moved under the read, or a failure after native answered, forget it), and only over a delivery journal of at most 256 KiB (the largest on Shem across 311 sessions was 101 KB); that read stops 0.15 s short of the hook's deadline to leave room for the recall and delivery, delivery is capped at 8 rows a call, and a call's receipts go out in one unbuffered append that is truncated back if it fails, so nothing is claimed that was not printed; the verdict stands only for the same policy bytes and for `STASIS_PIN_VERDICT_S` (default 3600 s). It carries no presence, so a stalled-Stop block never rests on it, and nothing that denies, parks or wakes reads it. The waker's own successful read is what lets the next hook deliver, so the two now agree.

Evidence: `stasis_control_test.py` 54 tests OK, eleven new; each fix's test fails with that fix undone. Review: a Codex round and its one confirmation round under a bar stated in the first prompt (receipts `review-stasis-a.md` and `review-stasis-b.md` under `genesis/local-dev/toolchain-sprint/`, on Shem). The first round's P1s were fixed. The confirmation found three more, each fixed with its own failing-without-fix test and not re-reviewed: a failed policy read after native answered still allowed a recall; 6,000 parked asks ran 0.5 s past the deadline (now refused over 256 KiB; the largest admitted journal, about 1,100 parks, runs the whole call under the 0.15 s reserve quiet and 0.2-0.48 s under a running gate); a buffered stream could rewrite a receipt after its rollback (now unbuffered). The confirmation's item 5 confirmed the guard test passes either way by design. Residuals: under heavy load the work after the recall can run up to a few hundred milliseconds past the hook's inner deadline (the sensor has already disarmed its deadline check there, and the harness's own limit is far off). The parked-ask batch is not cured: a Stop with a parked ask reads as stalled, and a stalled Stop acts only on native presence, which a remembered verdict does not carry, so on such a device the batch still waits for a native read that fits (by design here, not widened). An answer given more than an hour after the last successful native read on a device where native never fits the budget is still not recorded; the deeper cure is a native status read that fits the sensor's budget, or a native delivery owner (the transport's own retire-when).


## Row 245 — a lane claim can be refused at random on shem: the lease view now costs about what berth's settle floor allows (LANDED 2026-12-11 and in effect on shem; second-device run OPEN; owner: shem session 0e8227cb; 2026-12-10)

Found by the station-identity session on 2026-12-10 while landing a docs-only push to dev. Its first try was refused at the lease step with `the steward lease view did not answer … timed out after 2.0 s`. Its retry claimed in 12 s and held, and the landing settled at 23:10:30Z.

The cause is a floor that the view has caught up with. `_settle_steward` in `genesis/agentic/bin/berth` gives each read of the lease view the time left in the confirm window, and never less than `READ_FLOOR_S = 2.0`. The comment beside that constant says the view cost about 0.5 s on 2026-11-10 and was growing, because it parses the whole flow store. On shem on 2026-12-10, `epr peer leases --json` took 1.7, 2.1 and 2.2 s in three runs while that landing's gates ran (the finder's measurement) and 1.2 to 1.3 s in four runs on an idle device (measured by this row's author, same day). The flow store was 29.6 MB. Since the workspace restart shem reports a Xeon E5-2667. So once the confirm window is spent, the last read gets 2.0 s for a view that can need more, and the claim is refused although nothing holds the lane.

Cure proposed, not made: let the floor follow the view's own cost. The settle loop already makes several reads; it can time each one and give the next read no less than twice the slowest it has seen, with 2.0 s as the least. A fixed raise to 5 s would also stop the refusals and would need raising again as the store grows. Either way the loop may overrun its deadline by more than it does today, and the comment's figure for that overrun changes with it.

The deeper cost is the view reading the whole flow store on every call. That is the reader's, in `epr`, and is the same growth the first slice's design names as one store for each repository (`2026-12-08-station-seated-in-habit-scope-design` §14). This row does not take it.

Rung: `berth_test.py` for the changed floor, then one landing on shem and one on ethosengine, because a change to a concurrency gate is not called met on one device.

**2026-12-11: the floor follows the view's cost (`b0e1e4fa0b`, on dev as part of `d337e50cb701`).** The steward widened this session's write paths for this fix. A settle read is now given no less than twice the slowest lease-view read the process has timed, 2.0 s at least and `PEER_TIMEOUT_S` (10 s) at most, through one helper, `_settle_read`. A settle may overrun its deadline by one read's allowance: 2.0 s when the view is fast, up to 10 s when it is slow.

| Evidence | Result |
|---|---|
| `berth_test.py` | 405 pass. The new slow-view test (a view that costs 2.2 s) fails when the factor is set to 0, which is the old fixed floor |
| Push gate on shem | all clear in 1725 s: `agentic-shift`, `agentic-tools`, `orchestrator`, `orchestrator-tree` |
| In effect on shem | the main checkout, which is where this device runs berth from, was fast-forwarded to `d337e50cb701` at about 02:40Z |
| Real claims with the new berth on shem | one: the station-identity session's landing of `00e9a7743e` claimed `dev-integration` in 11 s with no refusal (its report). The view was fast at that moment, so this shows the claim still works and does not show the slow case |
| Second device | not run. No session was live on ethosengine or the third device on 2026-12-11 |

Still open under this row:

1. **A run on ethosengine**: fast-forward its main checkout, run `python3 genesis/agentic/berth_test.py` there, and make one landing. Until then the change is landed, not met.
2. **The slow case on a real claim.** No refusal has been watched for since the change. The next `timed out after` refusal at the lease step on either device reopens this row.
3. **The cost itself** is untouched, as above.

**A second finding from making the change: an edited pinned program is found late.** `genesis/orchestrator/gate-bootstrap-inventory.json` holds a sha256 for berth and for each other program a gate's bootstrap reads. The first push of this fix changed berth and not its hash. The focused suite and the `agentic-shift` gate were green; the push was refused after 2329 s with 22 reds in `orchestrator-tree` and 2 in `agentic-tools`, each reading `unaudited bootstrap program: genesis/agentic/bin/berth`. `d337e50cb7` moved the pin. `node --test genesis/orchestrator/gate-bootstrap-inventory.test.mjs` names an unmoved pin in 36 s, and nothing runs it when a pinned file is edited or before the gates of a push. Proposed, not made: `gate-preflight.mjs` compares each pinned program's hash in the pushed commit with the inventory's, which costs seconds and reads only git objects. Owner: unassigned.

**A brit cost seen on the way.** `brit merge --ff-only origin/dev` in the main checkout (brit 0.3.5 on shem, 124 changed paths, 48 commits) held the repository guard for about three minutes and its process counted about 16 GB written. A push by another session that reaches its transfer in that time waits on the guard or is refused. Not investigated; for the brit lane.

**A second brit gap, the same day (the station-identity session's finding).** `brit rebase` could not continue a rebase in `.worktrees/stations-l2`: its journal would have passed brit's 1 GiB scratch limit (217 MB held, 651 MB for the step). While that rebase was pending it blocked brit mutations in every worktree of the repository, not only its own; aborting it cleared them. For the brit lane: the limit against this repository's size, and a pending replay in one worktree holding the others.

**The reach is the defect, seen again the same afternoon (14:17Z).** A rebase that was running, not stopped, in `.worktrees/stations-l3` (four inputs, a 14 MB journal, no conflict; it finished by itself in a few minutes) made `brit fetch origin` from the main checkout fail with `pending replay in …/worktrees/stations-l3; recover its internal session`. So for as long as any worktree's rebase runs, no checkout of the repository can fetch or mutate, and the error tells the caller to recover a session that needs no recovery. With several sessions on one device that is minutes at a time, several times a day. For the brit lane: scope the hold to the worktree being rebased, or say in the message that a replay is in progress and will clear.

## Row 246 — two tests fail a push on a fixed wall-clock budget when two gates run at once (OPEN, cause found for the second; owner: unassigned, the io-guard lane and the two harnesses; 2026-12-11)

Two findings on shem in one night, one class. Each test waits a fixed number of seconds of wall clock for a subprocess, and each turned a gate red while a second gate ran beside it. Neither change under test touched the code the test covers.

| Test | Budget | What happened | Cost |
|---|---|---|---|
| `genesis/agentic/shift_process_test.py`, `wait_for` (line 84, `timeout=10`) | 10 s for a spawned guardian to write its controller | `test_expiry_stops_agent_outside_conversation` timed out once in the `agentic-shift` gate at about 00:45Z, load average about 11, while another session's eprfs gate ran. Its suite then passed three of three alone, and the gate passed on its second run. The change under test was berth's settle floor (row 245) | one gate run, 251 s |
| `genesis/agentic/session_envelope_test.py`, `run` (line 106, `timeout=45`) | 45 s for one `epr` command | in eprfs's `session_envelope` binary: `session close`, then `actor witness`, then on a hand rerun `actor claim`, each a 45 s timeout. The failing set changed between runs (three tests, then one), at load 10 to 14 with two eprfs gates running. The same binary had passed in full twice that night on the same change, which touches only `flow/` and `covenant/mapping.rs` (the station-identity session's finding and words, 2026-12-11) | one refused push |

**The cause of the second, found the same day by the station-identity session and checked here against io-guard's own log: the test tree is stopped, and the budget is wall clock.** io-guard pauses the newest compile tree with SIGSTOP when the host's I/O pressure reaches its `high` level, and a `cargo test` tree is a compile tree to it. A stop freezes the Rust test, the Python harness it runs and the harness's `epr` child together. `subprocess.run(timeout=45)` measures a clock that keeps running while the process is stopped, so on resume the call has lost the length of the stop and raises. The pauses in `/projects/.claude-config/io-guard/events.jsonl` on 2026-12-11 (UTC; 46 that day, all `tier1`) last 36 to 108 s, most of them 41 to 47 s, against a budget of 45:

| Refused push | Pauses of an eprfs `cargo test` tree in its window |
|---|---|
| the mapping verb, first try | 04:37:53 to 04:38:40 and 04:37:59 to 04:38:45 (`hard`); 04:39:10 to 04:39:57 and 04:39:16 to 04:40:02 (`high`) |
| the mapping reader fix | 06:56:01 (42 s), 07:06:11 (36 s), 07:09:33 and 07:09:39 (47 and 46 s, `hard`), 07:11:15 and 07:11:21, then 07:19:09 to 07:24:07: eight pauses of 41 to 62 s, four of them naming `cargo test -p elohim-epr-cli --test session_envelope` itself |

That explains what contention did not: why the failing set changes from run to run (whichever `epr` call is in flight when the stop comes), why a plain `epr session close` seemed to take 45 s (it did not run for most of them). It does not take two eprfs gates, as this row first said: see the correction of 09:59Z below. CLAUDE.md says of an io-guard stop that `just gate` and the pre-push hook wait through it and are not exposed. The gate is not; a wall-clock budget inside a paused tree is.

**The first is a different mechanism and is not explained.** The shift-process harness is a Python `unittest` and not a cargo tree, and no io-guard event names it. Its refusal file was written at 00:44:25Z, so its 10 s wait began at about 00:44:15, and io-guard's nearest pause (of another session's eprfs tree) began at 00:44:40. The pressure that made io-guard act was building while the wait ran, and nothing stopped the test. So that one still reads as I/O starvation, by judgment, with one occurrence.

**2026-12-11, a third instance of the same family, found the same night: a reader that re-read whole stores per item (the station-identity session's finding, measurements and fix).** After the mapping verb landed and 174 legacy mappings were applied at about 05:55Z, `epr flow context` on shem took about six minutes, and so did every reader that attaches mappings. Measured on the unattended-carry plan, optimized builds, this device:

| State | `epr flow context` |
|---|---|
| before any mapping existed | 5 s |
| the mapping verb as landed, 174 mappings | 418 s |
| fixed | 10 s (8 s on the parent plan) |

Two causes. Each mapped intent re-read every retired and worktree flow store, about 69 MB, so about 12 GB per call. And the link walk made several full passes over the union of about 160,000 records for each mapping, encoding each event's CID to a string on every pass. Both are now built once per verb, and the fix is pinned by a count and not by a clock: three stores give three reads, for one mapping note and for fifty. About 5 s more than before mappings remains, which is decoding about 130,000 records of the other stores once per call; no cache was added. The fix is on dev as `6e412f4723`. Its first push is the second one in the table above; its second, with the eprfs gate running alone, was all clear in 1322 s with `session_envelope` green, which fits the reading above and is one run.

Not proposed: raising either number. The stops ran to 108 s, so no fixed budget is safe, and a raised one hides a command that is slow for its own reasons. Two cures for the stopped budget, neither chosen:

1. **The harness counts only time it was running.** Replace `subprocess.run(timeout=45)` and the `wait_for` loop with a poll that adds a fixed step for each turn of the loop and never the clock's difference, so a turn that took 40 s because the process was stopped counts as one step. A dozen lines in each of the two harnesses, no change to io-guard, and it also covers a stop from any other cause. This row's author would do this first.
2. **io-guard does not stop a tree that is running tests.** It would pause `rustc`, linkers and C compilers under a `cargo test` and leave the test binary and its children running. That keeps the guard's relief for the compile phase, which is where the writes are, and it is the io-guard lane's to weigh: a test that writes heavily would then be outside the guard.

**Correction, 2026-12-11 after 09:59Z: one eprfs gate is enough.** A fourth push was refused on `session_envelope` with no second eprfs gate running, by the report of the session that made it. io-guard's log shows that push's own tree (root 2900314, `cargo test --no-fail-fast --workspace …`) paused at 09:47:53 for 36 s, at 09:58:41 for 46 s and again at 09:59:57, all at `high`. So the reader fix's clean push at 1322 s was a run the pauses happened to miss, and the earlier reading that two gates were needed is withdrawn. What else was writing on the host in those minutes was not read.

That makes four refused pushes in one night on this mechanism. The station-identity session then built cure 1 for the eprfs harness in `genesis/agentic/session_envelope_test.py` (`183f0399a5`, riding the station check's push at the time of writing): `stepped_run` polls the child once a second and counts polls, and all eleven timed calls use it. Its measurements: a child that freezes the harness for 5 s passes a 3-step budget in 6 s of wall time; a live 10 s child still fails a 2-step budget; `session_envelope` passes 17 of 17. Cure 1 is not built for `shift_process_test.py`, whose failure is the unexplained one.

**`bin_nonbuilder` is the same mechanism, not a third one (corrected 11:10Z; the station-identity session's analysis, the pause windows checked here).** Its two `declared_non_builder_…` tests failed with `no-route: the holder … could not be reached` two seconds after io-guard resumed the workspace test tree: at 09:48:31 after the pause of 09:47:53 to 09:48:29, and at 10:48:06 and 10:48:08 after the pause of 10:47:28 to 10:48:04. The stop freezes the test's stand-in sibling peer together with the fetch, so the fetch's own timeout has run out when both wake. Alone the test passes 7 of 7, twice. In the 10:48 push `session_envelope` passed, so the stepped budget held under a real gate, and the red moved to the next test that keeps time.

**So cure 1 does not end this, and this row's earlier preference for it is withdrawn.** Every test with a clock in it (a timeout, a stand-in peer, a lease) is exposed, the pauses come at about the same points of each push (near 37 and 48 minutes in), and a budget fixed in one test moves the red to whichever is running then. The cure that ends it is io-guard's, cure 2. What the decision has to weigh, read on shem on 2026-12-11:

| Fact | Reading |
|---|---|
| pauses that day by 11:06Z | 56, every one `tier1`, 36 to 108 s; pushes refused on them: five, by the pushing session's count |
| what was paused | from 09:47Z on, always the eprfs gate's own `cargo test` tree or a hand-run eprfs test (eight pauses) |
| this container's writes when it was paused | 28 to 84 MB/s (`write_mb_s` on the pause events), so the test run is itself the writer the guard is acting on |
| host `full avg10` with nothing running | 3 to 4 %, against 10 (`high`, pause) and 20 (`hard`) |
| the host's `backup` pool | `DEGRADED`, not `SUSPENDED`, so io-guard's discount for a suspended pool (its `acting_psi`, written after the same failure on 2026-12-09) does not apply and it acts on host pressure |
| what a pause that does not relieve leads to | `kill_after_s` is 90: at `hard`, a paused tier-1 tree is killed |
| why the guard exists | the host hard-reset twice on 2026-08-29 under write load on worn QLC drives (`pool-policy.json io._comment`) |

**The open question, for the steward (device policy; `pool-policy.json io` and `genesis/agentic/bin/io-guard`; owner unassigned).** Three shapes, none built:

1. *io-guard stops compilers and never a process that is running tests.* Under a `cargo test` it would stop `rustc`, linkers and C compilers and leave the test binary and its children running. Ends the false reds. Costs the guard its hold on a test run that writes 28 to 84 MB/s, on a host that has reset under write load.
2. *io-guard slows a test tree's writes instead of stopping it* (a write limit on its cgroup). The clocks inside the tests keep running and the peer stand-ins keep answering, and the disk is still relieved. Whether this container may set such a limit was not checked.
3. *The eprfs tests write less.* 28 to 84 MB/s from a test suite is the thing the guard is reacting to, and it is a finding of its own; nothing here measured which tests write it.

The operator's ruling of 2026-09-03 (`io._dont_restrain_by_accident`) is the standing rule this falls under: do not restrain ourselves on a number the disk does not feel. Here the disk does feel it, and the restraint breaks the gate, which is why it is a ruling and not a fix.

**Answered by the steward, 2026-12-11 at about 11:30Z:** "we can remove or disable the io guard. I fixed the io backpressure on shem that was needed for that." So none of the three shapes is built. The daemon on shem was restarted with `IO_GUARD_MODE=observe` at 11:35:37Z (it had no tree paused): it measures and logs what it would pause or kill, and stops nothing. The durable form, `io.guard_mode: "observe"` in `genesis/agentic/pool-policy.json`, goes to dev in its own push, because that file is a gate governance path and its push runs its gates in full. Open after it: an eprfs gate run with the guard observing, read against the guard's would-pause log; the same on a second device, whose daemon keeps enforcing until its checkout follows dev and its daemon restarts; removing the daemon, a later step; and what became of the stepped budget in `session_envelope_test.py`, which was built before this answer (next paragraph).

**The first eprfs gate run with the guard observing, 2026-12-11 (shem; the station check's push, landed as `183f0399a5ee` at 11:52:26Z, all clear in 2510 s by the pushing session's report).** The guard's log shows what it would have done in that run's test phase: thirteen `pause` events in `observe` mode, in two runs of consecutive ticks, 11:36:27 to 11:36:57 and 11:47:20 to 11:47:55, all at `high`, with this container writing 27 to 80 MB/s. So host pressure still reaches the pause line during the eprfs tests after the steward's fix, the guard stopped nothing, and the push passed. One run. The stepped budget for `session_envelope` landed in that push (`183f0399a5ee`), on the steward's direct word as that session reports it and under no recorded clause.

Not measured: which eprfs tests write the 27 to 84 MB/s. A read-only sampler of each process's `write_bytes` ran through that test phase and attributed nothing, because that counter read 0 for the test processes on this filesystem (`genesis/local-dev/eprfs-test-writes/`, untracked; it now reads `wchar`). The question stands for the eprfs lane.

**After the ruling, to 14:13Z on 2026-12-11 (shem).** The policy change is on dev (`c4a1c867`, `io.guard_mode: "observe"`), and shem's main checkout was fast-forwarded to it at about 13:15Z, so a daemon started there with no override observes (`io-guard plan` reads `mode=observe`). Since 11:35:37Z the guard has logged 43 `pause` events it did not make and none it made, in seven runs of ticks, six at `high` and one touching `hard` (14:01:06 to 14:01:55), with this container writing 27 to 91 MB/s each time, always under an eprfs `cargo test`. Two pushes whose eprfs gates ran through such minutes passed: the station check (2510 s) and its follow-up (`0501594dd985`, 1971 s). The policy change's own push (3176 s, no eprfs workspace gate) ran between them with nothing logged. No push has been refused on a timeout since the switch. What that does and does not show: stopping nothing has cost no red, on one device, in one afternoon; host pressure still crosses the guard's lines whenever the eprfs tests run, so the steward's backpressure fix has not removed the pressure the guard was reading, and nothing here measured what the disk itself felt.

**A first, rough reading of who writes (shape 3), from 12:08Z to 13:03Z.** A sampler of each process's `wchar` (bytes passed to write calls, so pipes and sockets as well as files) over every `cargo test` tree on the device, three sessions' trees together: `cargo` itself 22.1 GB, `python3` 13.6 GB, `device_supervise` 8.0 GB, `epr bin ingest` 6.8 GB, `epr bin --tool` 4.7 GB, `session_envelope` 2.8 GB, `rustc` 2.8 GB. It could not name the test binary above each process, and it does not separate files from pipes; `cargo`'s own figure is most likely test output on a pipe. If the file share holds, the tests that ingest and supervise whole binaries are where the eprfs suite's writes come from. Owed, for the eprfs lane: the same reading by test and by bytes that reach a file (`genesis/local-dev/eprfs-test-writes/sample_writes.py`, untracked, is the starting point).

Open after this: the same on a second device, whose daemon keeps enforcing until its checkout follows dev and its daemon restarts; removing the daemon; and CLAUDE.md's line on exits 147 to 150, which is true now only where a device runs `enforce`.

Still to do for the first finding: time the shift-process guardian's start on shem idle and under one eprfs gate, and say what it reads.

The family, with row 245: a cost that grows with the flow stores or with the device's I/O, paid per call or per item, measured against a fixed number that nobody had counted. A count pinned in a test (store reads per verb, steps of a budget) catches each of them before a landing; a clock does not.

## Row 218, delta 1 (2026-12-11) — STAGED recovery met on the VMZB carrier; the tick is the steward's

The first staged run on did:key:…VMZB (18:31Z) was NOT recovered: c2cb3501a followed only brit in the old form, brit had nothing to move, and epr was never followed. It was restored by hand. 063f6a6de follows every tool from the refused one on. Its re-stage (22:06:24Z, `bin land --revert` to the pre-F1 epr `bafyreielbf547w…`, inside Codex's window) was healed with no hand step by 22:07:44Z. The store records the landing at 22:07:29.8Z at carry-root's commit 3c2c9db6c, and only the watcher uses carry-root as its code root. Reviewer shem (#7212) reads it as met as STAGED. Three caveats: it re-chose a release the device already held, so nothing was built or drawn; the landing record names no invoker (row 252); and the watcher printed no line for the epr follow (it was ended mid-follow, row 251). Receipt: `genesis/a2o/reports/recovery/f1-staged-recovery-20261211-b/`, plus the failed first run under `…-20261211/`.

## Row 247 — a worktree-bound session cannot write a carry grant's Commitment (OPEN; owner: unassigned, epr covenant; 2026-12-11)

`epr covenant record --kind grantsCarry` run from a worktree refused with "peer serves /projects/elohim… pass --root", but covenant record has no `--root`. With `--repo /projects/elohim` it refused envelope-checkout-mismatch, and `epr session open` from the main checkout refused session-conflict. The Commitment was written by a headless session started in the main checkout. Cure: let covenant record take `--root`, or let a worktree session write to its main checkout's peer.

## Row 248 — a watcher whose PATH lacks the brit bin dir says only "grant unreadable at start" (OPEN; owner: unassigned, held-tool-watch; 2026-12-11)

carry-watch was declared with a PATH that lacked `/projects/.claude-config/tools/bin-store/bin` (brit, brit-build-ref). It exited 1 with "grant unreadable at start", and the missing tool was not named. Cure: name the command that failed and its error.

## Row 249 — a release built by `bin follow` is not `artifact put --cross`, so no sibling can draw it (OPEN; owner: unassigned, epr bin / artifact store; 2026-12-11)

The pre-F1 epr release built on shem had 0 holders, so `epr artifact fetch` could not copy it to this device, and it was rebuilt here (4m08s). The steward expects copying a release between devices to be the artifact store's job. Cure: a follow or ingest that builds a release should publish it for siblings. shem's evidence (#7214): brit 0.3.23 built by follow on 2026-12-10 has 0 holders, while two gate-ingested epr releases (gateRun local-gate, pre-push) have 1 each, so it is specifically the releases that follow builds.

## Row 250 — `test_berth_note_inject.py::test_nothing_is_acknowledged_until_the_context_is_written` fails intermittently (OPEN; owner: unassigned, agentic-tools; 2026-12-11)

It failed one dev push with an IndexError and passed 3/3 alone. The harvest records agentic-tools red in 2 of the last 10 runs. The retried push landed 063f6a6de.

## Row 251 — a landing during an old-form follow ends the watcher mid-follow and leaves `held-tool-watch.carry.running` (OPEN; owner: unassigned, held-tool-watch / epr bin land; 2026-12-11)

In the 22:06Z re-stage, the pre-F1 follow's landing restarted carry-watch before the watcher could print its exit-4 line. The next start then reported "an earlier start left … carry.running: one abnormal exit", which counts toward the abnormal-exit bound (compare row 220). The nits commit after 063f6a6de prints each old-form follow's argv before it runs, so the log now shows the follow that ran. The marker and the count remain.

## Row 252 — the epr landing record names no invoking binary or `--repo`, and follow.json keeps only the last attempt (OPEN; owner: unassigned, epr bin; 2026-12-11)

`current.json` holds cid, commit, landedAt and previous. Tying the 22:07:29Z heal to the watcher took the commit (carry-root's HEAD) and ark's death times. The record of the follow attempt that wrote it was overwritten 18 s later by an unchanged follow. Cure: record the invoker and source on the landing, or keep a short history of follow attempts.

## Row 253 — a guard true of one device was registered in a file every device loads (OPEN; owner: unassigned, ark envelope station; 2026-12-12)

shem's RAM, IO and durability guards were registered in the shared `.claude/settings.json`, so they ran on the Thinkpad, where the `/projects` layout and the Che cgroup limits they assume do not hold. The steward's reading (2026-12-12): "a fix local to this peer here, that leaked everywhere because it referenced context that shouldn't have traveled via the repository"; and device-level sensing "should be reusable from our ark runtimes, so jobs, environments, and compilation and governance.. runs in that bounded context that respects the limits of wherever it lives". Stopgap, landed with this row: the guards move to each device's untracked `settings.local.json` (`genesis/agentic/bin/local-hooks install che-guards`). Target: sensing of memory, IO and durability is a capability of the ark envelope a job, compile or gate runs in, declared by the device. What exists today, read on 2026-12-12: an ark `RuntimeEnvelope` request or bound is declared and never enforced (`elohim/ark/core/src/manifest.rs:130`, "Declaration is not enforcement"); the one enforcing reader is `genesis/agentic/bin/ram-guard`, which reads the pod's own cgroup `memory.max`; `epr device capacity` reads the host's `/proc/meminfo` (`elohim/eprfs/epr-cli/src/device/capacity.rs`), so the two disagree inside a pod. Reported by the Thinkpad session and not re-read here: elohim-storage reads the root cgroup; the k8s bridge renders an envelope into pod limits and reads nothing back. Needed first: one precedence for a limit (the outer governor's limit, then the device's declaration, then the request), read in one place. Home: the tevah spec of 2026-09-02 (section 4 table, section 5.2) and the envelope station of `genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md`.

## Row 254 — a device that exchanges but acknowledges late blocks every sibling's lane claim (OPEN; ruled 2026-12-12, waits on a p2p presence API; owner: unassigned, berth / pool-policy)

From 06:20Z to 13:20Z on 2026-12-12 no device could land on dev: four claims from shem were refused (`.git/landing/settle.log`, 06:20, 06:39, 07:33, 09:42Z) and ethosengine saw the same. The Thinkpad was sending a head about every 100 to 120 s and acknowledging later than `berth.channel.confirm_wait_s` (10 s). A silent device drops out of the confirmation after `freshness_s`; a half-alive one (lid closed, suspended, a stalled daemon) does not, and each sighting of it withdrew the override a claimant had recorded. It cleared when the Thinkpad's peer daemon was restarted at about 13:20Z. The steward's framing (relayed by the Thinkpad session, 2026-12-12): the Thinkpad is a sometimes-on device steward, not an always-on node steward, backed by stabler compute and never a sole holder of fixtures or durable stores. No real device declares availability today (the `alwaysOn` vocabulary exists only in the device archetypes). Shape to rule on: a device declares its availability; a lane claim counts the acknowledgements of always-on devices and treats a sometimes-on device's as advisory; placement and custody never make a sometimes-on device the sole holder. Ruling, relayed by the Thinkpad session on 2026-12-12 (its note #240) and not said in the shem session: advisory acknowledgement. Only always-on devices must acknowledge a lane claim; a sometimes-on device's silence never blocks a sibling. His condition, as relayed: build it only from a well-designed p2p presence API, which is outside the envelope sprint, so the lease view is not changed for this now and the sprint only lets a device declare its availability locally. Not changed here: the confirm window and admission. Landed with this row: a refused re-claim now says the override was withdrawn and why (`genesis/agentic/bin/berth`).

## Row 254, delta 1 (2026-12-19) — an always-on device acknowledges late while it is loaded, and raising the peer daemon's priority only partly cures it (OPEN; owner: unassigned, device supervisor and berth)

Row 254 was read as a sometimes-on device's problem. On 2026-12-19 Shem, an always-on device, did the same thing four times: a sibling's lane claim or lane probe read "Shem exchanging but no acknowledgement" inside `berth.channel.confirm_wait_s` (10 s). What was seen. The first three times `epr peer serve` had been restarted and ran at nice 0 while a cargo gate held the device at a load of 15 to 17 on 8 governed cores; two of those restarts were a session arrival following a landing that released a new epr (19:58:24Z and 21:19:31Z, both printed by `just status device` as "restarted by arrival"). Set by hand to nice -10 and best-effort I/O level 0, the daemon acknowledged in time again under the same load, and Ethosengine reported that its claim at 21:48:23Z settled `released=ok` with no override. The hand setting does not survive a restart. The fourth time, at about 22:25Z, the daemon was still at nice -10 and the load was 21 (two sessions' eprfs test and build trees): Ethosengine reported its claim refused after an all-green hook because Shem had acknowledged its head two sequence numbers short, and `just status device` on Shem showed each sibling head folded 16 to 18 s before the read. So the cause is the time this device takes to fold and acknowledge a sibling's head while it is loaded; the daemon's priority is one part of that and not the whole. Not established: which step of fold-and-acknowledge takes the time, and whether work outside the daemon process is in the path. Cures to weigh, none built: the supervisor that launches the daemon sets its scheduling priority from the daemon's own launch policy, so no restart returns it to normal priority; `just status device` names a daemon at normal priority and a fold age above the confirm window, so the state is visible before a sibling waits on it; the confirm window is sized from fold times measured under a gate, or a claimant retries the confirmation before refusing; heavy work on the device yields while a sibling's claim is waiting. This is independent of the advisory-acknowledgement ruling in row 254, which does not apply to an always-on device. Cost so far: a sibling paid two full pre-push hooks (746 s and 693 s) whose landings then waited or were refused at the claim.

## Row 254, delta 2 (2026-12-20) — the raised priority was holding and the late acknowledgement came anyway (OPEN; owner: unassigned)

At about 01:33Z on 2026-12-20 Ethosengine's lane claim for `d3619bc5a135` took 231 s (`Phase L: dev-integration claimed in 231s`, effective 216 s into the override wait, override then withdrawn), and it named Shem as the device that acknowledged late: Shem had acknowledged its head to 164118 against 164120 (Ethosengine's report, berth note #9637 from session 01a290fb). Read on Shem at 01:26Z: the peer daemon was alive at nice -10, so delta 1's interim priority was in place; the load average was 18 and IO full pressure 10%; two cargo runs were going (an epr-cli test run and a review fix). In the same hours Shem's own lane claims took 13 s (23:49Z) and 16 s (03:16Z). So priority alone does not bound the acknowledgement under that load, and the cause is still not established.

Seen the same night and probably the same load, not shown to be the same defect: a hand-over push on Shem printed `hand-over: misses not posted: note: this device's standing human:matthew attributes it (claim-signed)` and posted no gate asks, though the push itself succeeded (`handover.log`, 01:47Z). `handover-record.mjs` gives each `epr` call 30 s and reports the last line the call printed, so a call cut at the bound leaves only its preamble as the reason. Re-running the record step posted six misses in 569 s, and the next hand-over's hook posted them itself. The Ethosengine session took the diagnostic (its note #9648); no row is opened for it here.

## Row 254, delta 3 (2026-12-20) — a late acknowledgement cost a sibling a landing attempt, and two readings narrow where to look (OPEN; owner: unassigned)

At about 04:33Z on 2026-12-20 Ethosengine's landing of `d793a6015f48` waited in its lane claim for Shem to acknowledge its head. Its override was withdrawn when Shem was heard again one sequence behind, its lease renewal was then refused, and nothing was sent; it landed on a second push at 04:41:56Z (Ethosengine's report, berth notes #9670 and #9676 from session 01a290fb). So the cost is no longer only a wait: a gated push was spent.

Two `epr peer status` readings on Shem during that wait, 66 s apart (04:35:30Z and 04:36:36Z): both siblings read `HEARD 145s ago` and then `HEARD 210s ago`, so nothing was heard from either after about 04:33:05Z, while `FOLDED` stayed between 0 s and 24 s and the sequence each acknowledged of Shem's advanced. The same lines read `probe none  resubscribes 0  reset attempts 0`. The peer daemon was up 1347 s at nice -10 and using about 22% of one core; the load average was 15.5 with 25 compiler processes from another session's eprfs gate, and IO full pressure was 3 to 5%. A reading, not an established cause: what `HEARD` counts stopped for both siblings at once on Shem's side while folding continued, and the daemon did not resubscribe. The next step is to find what `HEARD` counts and which of the two the lane confirmation waits on.

The other direction, the same night: Shem's landing of `e30832b09617` waited 246 s in its lane claim on Thinkpad (03:29Z to 03:39Z). The refusal line said it was waiting for Thinkpad to acknowledge Shem's sequence 168316 and, in the same line, `it acknowledges 168316; its head seq 92674 processed 2s ago`. Either the line reports a state newer than the one the refusal was decided on, or the refusal compares something other than what it prints.

## Row 254, delta 4 (2026-12-20) — a cause is found in the verdict order, and HEARD was never a live reading (OPEN; owner: Shem)

A read-only trace of the acknowledgement path (`genesis/local-dev/swarm-1220/row254-trace.md` on
Shem, untracked) found one cause in code and two structural contributors. Shem's coordinator
session read the first against the source and confirms it. Which incident had which cause is not
established.

1. **An override on record outranks an acknowledgement that has arrived.** In
   `elohim/eprfs/eprfs-peer/src/lease_view.rs`, `own_verdict` returns `Unconfirmed` for a lease that
   carries `overrode` until `override_at` passes, and it does so before it reads whether the
   overridden device acknowledges the claim's sequence. `override_at` is the device's `folded_at`
   plus the lease's TTL, the skew and the fence margin, so every fresh head from a sibling that is
   in fact alive moves the override further out. That is the refusal line that contradicts itself
   ("waiting … to acknowledge our seq 168316 (it acknowledges 168316; …)"): the wait is for the
   override, and the line prints the acknowledgement beside it. A fresh sighting also makes berth
   withdraw the override and release, which is the lost landing attempt of delta 3.
   Proposed change: when the overridden device acknowledges the needed sequence, fall through to
   the ordinary confirmation and do not return `Unconfirmed`. It is a change to a lease judge, so
   it needs its tests and a run on a second device before it is called met.
2. **The acknowledgement rides the sibling's next signed head and is seen only after the claimant
   folds it.** Folds run one at a time per device under a 30 s deadline, each batch takes
   `feedback.lock`, re-reads the ledger and syncs, and when the root did not move the
   acknowledgement waits for the 30 s periodic head. The confirm window is 10 s. Sizes under load
   are inferred, not measured.
3. **One select loop.** The daemon's tick runs the reprojection, the save and the awaited probes
   inline, so a slow tick delays receipt, announce and acknowledgement. The raised priority (nice
   −10) covers CPU only, which fits delta 2's finding that the late acknowledgement came anyway.

Correction to deltas 2 and 3: the HEARD column is not a live reading. `epr peer status` reads it
from `recovery.json`, which the daemon flushes at most every ten minutes, while FOLDED comes from
`heads.json`, rewritten on every head. The 145 s and 210 s readings of HEARD on 2026-12-20 match a
flush at about 04:33Z and say nothing about a stalled exchange.

Nothing on the acknowledging side calls git or cargo. Its outside blockers are the main checkout's
`feedback.lock`, the ledger lock and the disk it shares with every `epr flow` writer.

Outcome of change 1 (2026-12-20): it is built in the commit this delta lands with (`fix(eprfs-peer):
an acknowledged claim is not held back by an override on record`), with three tests: an overridden
device that acknowledges, one that does not, and one whose acknowledgement is refused. Shem's run
and a hand run on Ethosengine at that commit each passed 40 integration and 36 library tests of
`eprfs-peer`. A carried verdict was not used for it: a sibling's watcher declined the hand-over
because the change is to a lease judge, which is a gate-governance path. The review's reading is
that the dev lane's own policy refuses a lease that carries an override before this judge runs, so
whether the change removes the dev-lane refusals of deltas 1 to 3 is not established; the next
contested landing will show it. Contributors 2 and 3 are not measured and nothing is proposed for
them yet.

## Row 254, delta 5 (2026-12-20) — three more claims refused on Shem while the sibling was exchanging (OPEN; owner: Shem)

Settle log, Shem: `2026-12-20T18:36:20Z refused claim rc=3 held=0s released=not-held` (session d07191f5, docs push of 706c78f4, every gate already passed, nothing sent) and `2026-12-20T19:47:13Z refused claim rc=3` (session fe002c05, a one-file habit delta). Both named Thinkpad, which had processed our records three seconds earlier and was one record behind; the first refusal line shows it acknowledging the very sequence number it was said to be awaited on. Each push landed on its next attempt (the second claimed in 242 s). The cost each time is one full pre-push pass. Evidence: genesis/local-dev/swarm-1219/row254-evidence-1220.txt on Shem (untracked).

## Row 255 — a gate with declared inputs and no build step records no verdict, so a device that cannot run it cannot land (OPEN; owner: unassigned, gate evidence; 2026-12-12)

`agentic-shift` cannot run on the Thinkpad: Ubuntu 26.04 sets `kernel.apparmor_restrict_unprivileged_userns=1` and every shift test dies at `unshare`. shem ran it for the Thinkpad's branch at eb3505b3b4 (exit 0; 20 node tests, 170, 405 and 62 python tests) and the gate printed `evidence: unavailable (gate-only inputs, no step fingerprint); not recorded`, so there was no attestation for the Thinkpad to reuse; shem carries the landing of that branch instead, in the push that adds this row. Cure in progress: the CD-no-fingerprint shadow (`genesis/orchestrator/gate-input-fingerprint.mjs`, shadow only, decides nothing) keys such a gate over its declared inputs; when it is ruled on, a green from a device that can run the gate can stand in on one that cannot. The userns limit itself is an envelope fact of the Thinkpad (row 253).

## Row 256 — cargo-pool's steward assumes the Che checkout path, so on another device it classes no worktree (OPEN; owner: unassigned, cargo-pool; 2026-12-12)

Reported by the Thinkpad session on 2026-12-12 and not reproduced on shem: `cargo-pool steward` classed no worktree there until `POOL_PARENT_REPO` and `POOL_WORKTREES_DIR` were set by hand. Read here: the tool's own help gives the default as `$CLAUDE_PROJECT_DIR` or `/projects/elohim` (`genesis/agentic/bin/cargo-pool`), which is shem's and ethosengine's layout and no other device's. Same class as row 253: a path true of one device, written as the default every device gets. Cure: the default comes from the checkout the tool is run in, or from the device layout that `genesis/agentic/bin/device-layout.py` already reads, and never from a literal.

## Row 257 — two launcher tests rename a host binary to `brit`, and a multicall coreutils refuses the name (OPEN; owner: the Thinkpad session, in its envelope sprint's first slice; 2026-12-12)

Reported by the Thinkpad session on 2026-12-12 and not reproduced on shem: on Ubuntu 26.04 the host's `/bin/cat` is uutils' multicall binary, which reads its own name to choose an applet and refuses `brit`, so the eprfs gate is red on the Thinkpad. Read here: `elohim/eprfs/device-runtime/tests/launcher.rs` builds its fixture tool from a host program under the tool's name (`setup("brit", Path::new("/bin/cat"))` in `the_launcher_execs_its_tool_with_sigchld_at_its_default`, and `/bin/bash` in `alias_argv_zero_and_non_utf8_arguments_survive_exec`). The tests assume a host binary that does not care what it is called. The Thinkpad session says it fixed those two in its limit-chain branch (its commit `6b54c87d8`, unlanded when this row was written) and that the same trick remains, passing there, in two more tests: `redirected_store_refuses_running_launcher_candidate` in the same file (`/bin/echo` as `epr`) and `elohim/eprfs/epr-cli/tests/bin_nonbuilder.rs` near line 593 (`/bin/true` as `bin-launch`). Those pass only because that host's `echo` and `true` accept another name. This row closes when the branch has landed, the eprfs gate is green on the Thinkpad, and the two remaining tests use a fixture program of their own.

## Row 5, delta 2 (2026-12-12) — a brit rebase died before its first commit and left a replay nothing could clear (for the brit lane)

On shem at 14:56Z, `brit rebase origin/dev` on a seven-commit branch (a small docs and tooling train, not the roll of row 262) failed with "No such file or directory (os error 2)" at the phase brit names pre-approved, with 0 of 7 commits consumed. `brit rebase --continue` answered "foreign replay index change", `--abort` answered "foreign replay metadata before abort", and brit refused `--retire`. The unfinished rebase then made brit refuse `brit worktree add` in every worktree of the repository, for every session. The branch itself was untouched: its tip did not move. Recovered by hand: the index was restored from brit's `index.pre-rebase` copy, the rebase journal was moved aside, and the seven commits were cherry-picked onto `origin/dev`. Evidence on shem: `genesis/local-dev/shem-small-train/brit-rebase.stuck-20261212T1456Z`. Wanted from the brit lane: a rebase that fails before consuming a commit can be aborted with no state to reconcile.

## Row 246, delta 1 (2026-12-12) — two more tests of the same class, on the other two devices

Both tests wait a fixed wall-clock time, both turned a gate red on a change that does not touch the code they cover, and both pass when run alone.

| Test | Device | Fixed wait | What happened |
|---|---|---|---|
| `bin_store::tests::land_health_passes_a_candidate_frozen_with_its_runner_past_the_budget` (device-runtime) | ethosengine | the test's own freeze-timing budget | red once in a pre-push hook, where the failing run read 5 ms charged and zero freeze gaps; 12 of 12 alone. Whether a second gate ran beside it was not recorded. The same test passed in shem's own eprfs gate run at `bd3cec8cd3`. |
| `native_fixed_candidate_and_identity` (`elohim/ark/cli/tests/native_task.rs:156`) | Thinkpad | `ready()` waits 20 s | "fixture synchronization timeout" once in `just gate elohim-ark`, while a second cargo gate ran beside it; alone it takes 15 to 21 s at load 11 and passed 3 of 3 |

Each device's figures are its own session's measurement; the failures were not reproduced on shem. Owner: unassigned, as the row. Wanted, as in the row: the deadline is charged in CPU time or scaled by the device's load, not counted in wall clock.

## Row 258 — `just mesh build` installs a binary and records no derivation on shem, so preflight falls back to the mtime rule (OPEN; owner: unassigned, mesh build and artifact key; 2026-12-12)

On shem at 17:49Z, with dev then at `b9b154b997`, `just mesh build doorway` installed the binary and printed `[mesh build] unrecorded: the method is not described: cargo metadata --format-version 1 --locked --offline ... failed: no matching package named askama found`. No `.derivation-doorway.json` was written. `just mesh preflight` then judged both the storage and the doorway binary by the older rule, a comparison of file times ("mtime rule: method describe failed"), not by the recorded closure key. Read here, not confirmed: the step that describes the build method runs cargo offline in a clean environment whose registry index lacks the crate the build itself fetched. Until this is cured, a stale mesh binary on shem is caught only by file times. Wanted: the method is described against the registry the build used; and when the record still cannot be written, the build says so as a refusal, not as a line after a successful install.

## Row 259 — three native gates lint no test code (OPEN; owner: unassigned, whoever next edits a gate recipe; 2026-12-13)

Reported by the Thinkpad session and confirmed on shem at dev `c4f4c241c8`. Three gate recipes in the root `justfile` run their lint step without `--all-targets`, so clippy never reads their tests, examples or benches: `_gate-elohim-compute` (line 682), `_gate-elohim-epr` (line 687: elohim-epr, elohim-epr-rea, elohim-epr-index) and `_gate-elohim-ark` (line 697: elohim-ark-core, elohim-ark-supervisor, elohim-ark). The test steps of the last two do pass `--all-targets`, so the test code is compiled and run and a warning in it is never denied. The other native lint steps (lines 692, 857, 866, 871, 876) pass the flag. The cure is to add `--all-targets` to those three lint lines and fix what clippy then reports. Any edit to a gate recipe changes every gate's key, so the next landing after it runs every gate in full once (about 3.5 hours on shem). For that reason it is not landed alone: it rides with the next change that edits a gate recipe anyway.

## Row 260 — a push inside its hook holds no visible lane claim, so a sibling session reads a free lane for hours (OPEN; owner: unassigned, berth and the pre-push hook; 2026-12-13)

The roll push of row 262 ran its pre-push hook for 16,020 s. The hook claims the `dev-integration` lease only at its last phase (Phase L), after the gates, so for four and a half hours `berth status` showed the lane free and the dev tip unmoved. At 23:12Z a second session on shem read that as "the roll did not land". Its `pgrep` did not match the running `brit push`, and it started its own push to dev. It stopped its push on a berth note from the roll's session, while still inside its own hook, with nothing sent. This was a near miss, not a collision: had the second push reached Phase L first, the roll's push would have met a moved dev after 16,020 s of gates and owed a rebase and a second run of them. Wanted: a push that has entered its hook for dev or main is visible in `berth status` with its head and start time, as a declared intent and not a lease, and `berth claim dev-integration --ready` names it.

## Row 261 — the orchestrator keeps its baseline when a build fails, so a push made before the rerun ends selects the deploy again (OPEN; owner: unassigned, orchestrator and the fleet-roll preflight; 2026-12-13)

Observed. Edge #1978, the first CI attempt of the roll of row 262, ended FAILURE after 4,577 s inside stage Build Storage, directly after `Loaded image: docker.io/library/elohim-storage:closure-42b292ff814222c9`. Its log ends `Terminating podTemplate … Terminating withEnv`, with no error line and no post actions. That reads as the build pod being taken away; the cause was not confirmed. Orchestrator #2637 then failed ("0 pipelines completed, 7 aborted before start") and printed `NOT advancing __global__ (preserving prior 73014014)`: its baseline, the commit it measures the next change from, stayed at the roll's parent `730140143e`. The next push to dev was a documents-only landing at 00:44Z. Orchestrator #2638, started by that push, selected the whole range since the kept baseline, the roll included, and deployed it as Edge #1979. It moved the baseline only at its end (`[baseline:post] archived — __global__=c4f4c241`).

Inferred from that, not tested: any push to dev between a failed deploy build and the end of its rerun selects the Edge build and deploy again, and a push that lands after the rerun's deploy stage but before its `[baseline:post]` line would roll the fleet a second time. The fleet-roll check in the pre-push preflight would not catch it, because it reads the pushed ref's own range from git objects and knows nothing of the orchestrator's baseline. Lane rule used on 2026-12-13: nothing was pushed to dev until #2638 printed its `[baseline:post]` line.

Wanted: the fleet-roll check reads the orchestrator's archived baseline when it can reach it, and says so when it cannot. Not examined: a cure on the orchestrator's side.

Also met, no owner yet: the Jenkins MCP log reads (`getBuildLog`, `searchBuildLog`) timed out for as long as Edge #1979 was running, so the build could be followed only by its status line and by the fleet's own endpoints.

## Row 262 — the alpha roll of 2026-12-12: F2 host contract, F6 issuer preservation, F5 action codec (LANDED and deployed 2026-12-13; four readings left open, owner unassigned)

The steward's word on 2026-12-12, verbatim: "Coordinate the roll and go for it. Don't leave with me". Scope: one alpha fleet roll of exactly three changes, through the ordinary hooked push and CI. F2 is the `elohim-host-contract` change that selects a host level by family. F6 (`1e0b498aa`) makes the storage reanchor sweep leave locally marked attestations for their issuer. F5 (`3d2ab7c6d5`) teaches the witness codec the schema actions `work` and `deliver-service`. The Thinkpad's envelope stack stayed out and waits for a later roll that the steward grants.

| Step | What | Evidence |
|---|---|---|
| Candidate | `ab7c708dd5` on `730140143e`; the `[edge:roll]` tag is in its commit `96a5855104` | forge `refs/heads/dev` |
| Serving receipt | `doorway-failover/sha256:ad8884b5af82e477`: the app-deliverability feature, 7 of 7 scenarios and 135 steps, on shem's household mesh of three peers, storage transport `dual`. The mesh was started under `MESH_ALLOW_STALE_HAPP=1`, because three DNA wasms were older than their sources. | `genesis/a2o/reports/sprint-report-household-20261212T194426Z-ab7c708d.json` on shem |
| Push | started 19:51:31Z; hook ALL CLEAR in 16,020 s; 34 of 34 gates passed and none was reused, each printing `not reused: governance-class change: elohim/eprfs/eprfs-peer/src/fetch.rs` (`gate-governance-paths.mjs` lists all of `elohim/eprfs/eprfs-peer/**`); elohim-storage 4,460 s cold, eprfs 1,861 s, epr-storage 1,859 s, steward-node 1,425 s | settle line `2026-12-13T00:22:59Z … landed dev=ab7c708dd52d tool=brit held=9s released=ok` |
| CI, first attempt | orchestrator #2637 FAILURE; Edge #1978 ended FAILURE in Build Storage with no error line (row 261); fleet unchanged | Jenkins |
| CI, rerun | orchestrator #2638; Edge #1979 started 01:55:45Z, SUCCESS in 9,110 s, `hApp:OK | Push:OK | Deploy:OK`; epr #89, eprfs #322, DNA #1565 and app #1814 SUCCESS; Genesis #1815 UNSTABLE with 0 failed scenarios (api 26 passed, browser 5 passed, the rest skipped, pending or undefined), the result Genesis also carried before the roll; #2638 is UNSTABLE for that reason alone | Jenkins |
| Validation | Edge #1980, validate-only, SUCCESS in 551 s. Its fleet-quiesce gate opened at 04:29:04Z and passed after holding 361 s; by its own scope note it measures one probe and is not fleet convergence. Its a2o run: 152 scenarios, 9 passed, 143 skipped or undefined, 0 findings. Its log shows the landing page booting at one head on both doorways. | Jenkins |

The fleet, read by shem from both doorways (`doorway-alpha.elohim.host`, called alpha below, and `elohim.host`) once a minute, in `genesis/local-dev/alpha-roll-20261212/fleet-roll-churn.log` on shem:

| Reading | Before | During | After (05:03Z) |
|---|---|---|---|
| `/health` and the landing page | 200 on both | 200 throughout, except one reading of 503 on both paths at `elohim.host` at 04:26:40Z, while its doorway restarted | 200 on both |
| `/p2p/status` | 200 on both | 503 on both doorways from 03:48 to 03:50Z, while storage restarted | 200 on both |
| connected peers / replication caught up / projection caught up | 6 / true / true on both | not readable during the 503s | 6 / true / true on both |
| `divergentAnchor` | 61 on both | 31 for about five minutes on alpha after its storage restarted | 65 (alpha), 66 (`elohim.host`) |
| `provideLoop.reanchorCaughtUp`, and pending | false on both | — | false on both; 62 (alpha), 500 (`elohim.host`) |

The new storage build is what serves: `provideLoop.reanchorDeadHeldForIssuer`, a field F6 adds, is present on both doorways and reads 0, and both doorways restarted at about 04:26Z. The DNA pipeline was selected and passed; whether any DNA hash moved was not read.

Left open by the roll. None has an owner; each closes when its reading is explained or moved to a row of its own.

1. `reanchorCaughtUp` is false on both doorways, as before the roll. F6 touches the reanchor path and did not clear it; nothing here says it should have.
2. `divergentAnchor` rose from 61 to 65 and 66 after Genesis began seeding at 04:42Z. Seeding is the likely cause and was not confirmed.
3. Edge #1980 printed `seam-smoke[peer-store]: FAIL — PROBE-BROKEN — https://elohim.host/db/p2p/conductor-diagnostics HTTP:503` within about three minutes of that doorway's restart. It is the subject of backlog `probe-conductor-diagnostics-doorway-404` and was not re-read later.
4. Orchestrator #2638's advisory log line reads `P2P [alpha]: peers=0 … WARNING - no peers connected`, while the same build's description says `P2P: alpha=ok` and both doorways answered 6 peers to shem before and after. Which of the build's two lines is wrong was not examined.

## Row 145, delta 1 (2026-12-13) — another test of this file went red in CI once; read as a different race, in the test's own file write

Observed. eprfs build #324 (orchestrator #2640, dev at `df0f923c1f`) failed 1 of 3,748 tests: `a_policy_edit_reloads_the_rules_and_a_comment_only_edit_does_not_flap`, at `elohim/eprfs/eprfs-peer/tests/daemon.rs:1029`. At that point the test has written the malformed policy `{malformed` once and expects exactly one "rules not reloaded" log line for it; it counted two. The commit under test changes `epr-cli` and backlog documents, nothing under `eprfs-peer`. The two builds before it (#322, #323) passed, and the rerun #325, at `8407569ab9`, passed the same test.

Read from the code, not reproduced. The test replaces its policy file with `std::fs::write`, which empties the file and then writes it. The daemon rereads the policy whenever the file's length or modification time changes (`stamp`, `elohim/eprfs/eprfs-peer/src/daemon.rs:874`), and it suppresses a repeated "rules not reloaded" line only while the error text is unchanged. A daemon tick that falls between the emptying and the write would read an empty file and log one parse error; the next tick would read `{malformed` and log a second line, because its error text differs. That gives the two lines the build counted. On this reading the daemon does what it declares and the race is in the test.

- Cure, if the reading holds: each write of the policy file in this test becomes one step, a temporary file written beside the policy and renamed over it, so no tick can read a half-replaced file. The cure is in the test file only, the scope row 145 sets for its own cures.
- Cost: every path under `elohim/eprfs/eprfs-peer/` is a declared governance path, so a landing that touches the test reuses no gate evidence and runs every gate in full once. The one measured figure for that is the roll push of row 262, 16,020 s for 34 gates on shem. The cure is therefore not landed alone: it waits for the next change to `eprfs-peer`, which pays that run anyway.
- Owner: ethosengine, the owner of row 145. Done when: the test passes twenty times in a row, the whole crate passes the gate's way, and a second device has run it (row 145's own conditions).

## Row 261, delta 1 (2026-12-13) — the kept baseline seen again, this time without a deploy

The row's first sighting was orchestrator #2637 and #2638, where the rerun deployed the roll as Edge #1979. The second: orchestrator #2640 failed on the one eprfs test of row 145's delta 1 and printed `NOT advancing __global__ (preserving prior 0115b50a)`. Orchestrator #2641, started by the next push to dev (its eprfs build #325 ran at `8407569ab9`), measured from that kept baseline and selected `elohim-eprfs, elohim-edge, elohim-genesis`, where #2640 had selected `elohim-eprfs` alone. Its Edge build #1982 built and deployed nothing (`hApp:NO | Push:Skip`), so this rerun did not roll the fleet. Which commits of its range selected Edge, and why in that mode, was not read. Nothing in this sighting tests the row's inference about a kept range that holds an Edge-building change; it stands as inferred.

## Row 263 — the shadow fence would refuse nearly every carried docs change, because a path it has no rule for is classed as the judge (OPEN; owner: unassigned, the carry-watcher lane on ethosengine; 2026-12-13)

Seen on the landing of `eb9fc6ad6c` (21 documentation commits) from shem. The gate `eprfs-live-corpus` was carried by ethosengine and reused, and the hook printed `fence-scope (shadow): would refuse: J path .agents/skills/deliver/SKILL.md` beside `reused: green in 327 s on the sibling … independence: sibling` (shem `genesis/local-dev/station-catch-up/train-dev-push.log`). The fence is shadow-only (`GATE_FENCE_SCOPE=shadow|off`, no `on`), so nothing was refused.

Cause, read in the code: `classifyFencePath` in `genesis/orchestrator/gate-fence-scope.mjs` returns `J` for any path that is in neither the keyed list nor a substrate prefix. Ethosengine's session reported (berth note #8470, its own testimony, not re-run here) that it reproduced the line with an arbitrary Markdown path, that none of the five test binaries opened the named file in a monitored replay of the 14 live-corpus tests, and that the file is not among the gate's declared inputs.

What this blocks: station `sprint-lands-each-closure-once/F4-ask-unattended`. If the fence were enforced with today's default, a carry of almost any documentation change would be refused. Failing closed on an unknown path may be the intended floor for code; whether an unread, undeclared document belongs in that class is the open question, and it is a design decision for whoever takes the row, not a ruling made here.

No enforcement change is made by this row.

## Row 264 — unrelated station refusals can prevent every steward lease from confirming (OPEN, devices-share-one-berth, 2026-12-14)

After shem backfilled 355 station records, the Thinkpad reported 372 refusals and listed only 64. Of those, 63 were station records. The lease reader could not exclude a hidden refusal of the claim and returned unconfirmed in 3 to 5 seconds, before the 10-second timeout. The leaf later fell to 13 and d6b2091d landed. The 27-second observation was an idle reannouncement. Row 254 addresses absent acknowledgements and cannot establish what a truncated list omitted.

Evidence from session 29e6dc65 in the device-local lane-claim-trace-29e6dc65.md, checked against eprfs-peer/src/head_table.rs and lease_view.rs. Reproduce with more than 64 unrelated refusals, then add a hidden lease refusal. The first case should permit confirmation given complete lease evidence, the second must refuse. See the December 14 peer presence draft for mixed versions and unclassified events.

## Row 265 — release promotion excludes the builder by a field nothing binds to the build's signer (OPEN; owner: Ethosengine session 01a28766, claimed 2026-12-18, Shem integrates; build-earns-reach-by-attestation, 2026-12-18)

Read, not run. `ChannelAdoptionDiscipline::for_release` excludes the builder's own attestation by the string in
the manifest's `provenance.builderAgent` (`elohim/elohim-storage/src/services/release_attestation.rs:427-432`,
called at `release_adoption/watch.rs:1221`). The only check on that field found in release adoption is that it
is not empty (`release_adoption/verify.rs:433`). A builder can therefore name another agent there and have its
own attestation counted toward the threshold. Found by the Claude-family review of the standing read
(`genesis/docs/superpowers/specs/2026-12-18-standing-read-claude-ruling-review.md`, S9), and ruled by the
steward the same day: the builder is read from the signed build record, not from this field.

Not named: which signed record supplies the builder. The review offers the derivation note's signer or the
manifest's authenticated author and chooses neither; the `signers` of `release_adoption/mod.rs:406` are the
roster quorum of an evidence body, not the builder. Naming the record is this row's first act.

Not examined: whether a caller outside release adoption binds the field to a signature, and whether promotion
by the attestation threshold runs anywhere live. Closes when the exclusion reads the signer of the build record
and a test shows a manifest naming another agent still excludes its real builder.

## Row 265, delta 1 (2026-12-18) — authenticated release builder (Ethosengine, Shem integrates)

S9's authenticated manifest author is the available principal. In `release-ceremony.ts`,
`authorVersionFromManifest` returns the signed Content update's action hash as the release CID.
There is no binding here from a derivation-note signer to a conductor agent. The exclusion
covers the agent key that signed the version. One human with two keys can still count twice
until F6-k1. The later earned-head declarer can differ from the version signer.

Storage change `f98d7d8a0` verifies the local record against the action, entry, author, channel
and manifest bytes before counting. A conflicting Holochain key refuses as `builder`.
Legacy user@host labels cannot supply the exclusion. Each budgeted read adds one local record
lookup. The attestation ceiling and one-vote-per-agent rule are unchanged. Ceremony change
`12c5606a8` binds the packager's local default to the publishing key and uses byte CIDs for
the fixture's blob uploads (the old SHA-256 path returned HTTP 400).

The isolated household probe `release-soak-probe-1797569793387` counted two independent agents
and excluded one builder. In `sprint-report-household-20261218T045036Z-d9905ec0` stations 1–3
passed. Matthew measured 1/1 on `uhCkkoEDs3IVhAO5i_watv4sEYEbHaopBPTsTHnbE7JBMNdbqqxpm`.
Stations 4, 5 and 9 and teardown hit the earned-declaration mandate refusal. The fresh
fixture has no enrolled human or device binding. The one-key ceremony also conflicts with
Mishpat's separate-approver rule (arch-device-recognition-backlog, 2026-10-18).
Live promotion stays open pending a bound fixture and a scoped declaration.

The storage gate's default-feature test binary passed all 304 `services::release_` tests,
including signed Update fixtures for conflicting and matching agent keys, legacy labels,
revocation, signature tampering, missing evidence and action, channel or byte mismatches.
The rust-style, genesis-a2o and gherkin-prepush-lint recipes exited zero.

Clean `just gate elohim-storage` at `340613f18` exited zero and recorded evidence
`bafyreigpjpyxbua…` (5,936 passed, 58 ignored, no failures). The earlier run's
submodule preflight refusal cleared after worktree preparation. Habit projection verified.

## Row 266 — a gate killed by SIGKILL or power loss leaves an open run, and a carrier declines for up to six hours (OPEN; owner: unassigned; sprint-lands-each-closure-once, 2026-12-18)

Named by the integrator's reader of slice 2a (`982f1830d`, landed in `59725bf2c`) and recorded in the carrier design
(`genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md:882-883`): a `just gate`
killed by SIGKILL or power loss leaves an open run, and the carrier declines every carry for up to its 6-hour
staleness window. The design defers the cure to "a gate-live change of its own"; no station or row held it until
this one. Captured by the memory-stasis loop from the design's prose; not re-run against today's code.

First act: on current dev, kill a gate mid-run and read whether the carrier still declines for the window. Closes
when a run whose process is gone reads closed or stale at the next carry pass, and a test shows the next miss is
carried.

## Row 267 — slice 5's `carrier@<device>` berth address is undesigned, and may be superseded (OPEN, a question; owner: unassigned; sprint-lands-each-closure-once, 2026-12-18)

The carrier design's slice 5 (`genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md:930-932`)
says routing a note to the acknowledged answering session needs its own short design (which session, when several
are moored or none is); the carry-watch design asked the integrator the same (`2026-11-29-carry-watch-and-exec-root-machinery-design.md:319-320`).
Since then `epr flow carry answerer --session S` exists and a carrier's proposal is answered by `carry-ack #<dseq>`
from the session that received it (root `CLAUDE.md`, peer notes), which may already be that routing.

First act: decide whether `carry answerer` and the `carry-ack` reply cover slice 5. If they do, write that outcome
here with the evidence and close the row; if not, write the short design and declare its station.

## Row 268 — no race test covers the shared-lock handoff between the two carry launch paths (OPEN; owner: unassigned; sprint-lands-each-closure-once, 2026-12-18)

The carry-watch design's "Not checked" (`genesis/docs/superpowers/specs/2026-11-29-carry-watch-and-exec-root-machinery-design.md:325`):
"The shared-lock handoff between the two launch paths still needs a race test." Station C1 excludes the older
watcher while carry-watch runs; both `genesis/agentic/bin/held-tool-watch` and `epr flow carry watch` are on dev
at this writing. Closes when a test starts both paths against one device lock and shows exactly one carries.

## Row 269 — measure spare capacity before widening carry (OPEN, push-gate-pays-once, 2026-12-20)

Shem landing b39951d712bb..edf5dbe5302d took 66m06s (04:55:53–06:01:59 UTC,
Berth #9674–75). Five legs cost 44 minutes. Ethosengine replay found four
changed closures — orchestrator-tree 952 s, orchestrator 360 s, cargo-bridge
342 s and jenkins-bridge 336 s. Memory-ceremony took 650 s and lacked a step
fingerprint at both ends. EPRFS reused locally in zero seconds, leaving zero
savings under the EPRFS-only grant.

The steward could separately authorize orchestrator and jenkins-bridge.
At most 696 seconds could overlap the tree leg if one free matching sibling
finished both before lookup. Historical capacity is unknown. Measure available
slots, matching closures and time of arrival before deciding. No grant changed.
Replay details live on Ethosengine under genesis/a2o/reports/recovery/distributed-29284/latency.md.

## Row 270 — three test suites of the private tool rungs are run by no gate (OPEN; owner: Shem; push-gate-pays-once, 2026-12-20)

`pnpm run test:f3` (genesis/a2o/scripts/f3, needs a built `pack_trial` example as `F3_BIN`), `genesis/a2o/scripts/tool-release.test.mjs` and `genesis/a2o/scripts/brit-private-release.test.mjs` landed with the private-rung train. The `genesis-a2o` gate runs `lint-a2o` only, so a later change can break all three and every gate stays green; `epr flow context` on those paths reads the GATE line as ambiguous. Found by the Shem reviewer (Minor 4 on Thinkpad's range, 2026-12-20). Until this closes, a change to those paths cites a hand run of the three suites with its time.

Cure: give the three suites a gate project (or a step of `genesis-a2o`) with declared inputs. A gate-recipe change re-keys every gate, about three and a half hours across the set, so batch it with the next recipe change and do not land it alone.

## Row 133, delta (2026-12-20): the stall test's 2 s overhead bound, on a device

`would_input_stall_is_reported_within_deadline_without_changing_status_exit` failed the eprfs gate of a train push on Shem at 22:37Z: the stalled forecast added 2.030 s to an ordinary `device status` against its 2 s bound (ordinary 2.888 s, forecast 4.918 s), at load 20 with three cargo jobs running (two eprfs gate test steps and one warm build, one more than the seat rule allows). The 1000 ms budget of the earlier delta held: the forecast did stop at its deadline. The bound compares two whole process runs, and those differ by more than a second on a loaded device. The bound is now 5 s, a named constant (`WOULD_STALL_OVERHEAD_BOUND`), still half the 10 s stall it is there to rule out.

## Row 271 — a red that is not the push's own costs the whole run (OPEN; owner: Shem; careless-reds-cost-seconds, 2026-12-20)

Seen 2026-12-20 on Shem: a 24-commit train push ran 8851 s and was refused by two timing tests the train did not touch (this row's habit atom has the two tests and their cures). The first red printed at 21:12Z and the run ended at 22:59Z. Stopping at 21:12Z would have lost the greens the remaining gates recorded for reuse, so the run was left to finish; a second load red then failed the last gate.

- What was done: both tests were given budgets with measured reasons. The three sessions on Shem agreed by note to run one eprfs test step at a time until the train settled.
- Open, in order of worth: (1) a gate has no way to mark a test red as "not in this push's closure, known flaky under load" and rerun that one test alone before failing the gate; one rerun of a 26 s test would have saved the push. (2) Nothing counts cargo test steps across sessions on one device: the seat rule is two and three ran. `berth impact` names the sessions and decides nothing. (3) The other timing bounds in `epr-cli/tests` and `genesis/agentic/*_test.py` that compare wall-clock against a fixed number have not been listed.
- Not established: how often a load red has refused a push here. This row has one run.

## Row 28, delta (2026-12-22): still open; which of the named reads are keyed now

Checked against code at dev `6a4374f0c`, with the read audit's own functions run on that tree. No
gate key is derived from what a run was seen to read, and no recorder of a recipe's reads is on
dev. The design is still the steward's decision. A draft plan for it exists
(`genesis/docs/superpowers/plans/2026-12-13-observed-input-reuse-across-stewards-review-plan.md`);
it says no run or measurement was made. What changed is the list of 2026-11-19:

| Named on 2026-11-19 | At `6a4374f0c` |
|---|---|
| `pool-lib.sh`, sourced by every cargo gate | keyed (`COMPILER_GATE_INPUTS`, `gate-governance-paths.mjs`) |
| `scripts/ci/check-image-include-targets.py`, run by the storage gate | keyed (`RECIPE_PROGRAMS`) |
| `genesis/agentic/session_envelope_test.py`, `berth` and the root `.gitignore`, for eprfs | in the eprfs read set |
| `EPR_BIN`, for the orchestrator suite | the tree half keys the named binary's identity (`suite-env.mjs`) |
| `release-manifest.schema.json` in the rakia submodule, for elohim-storage | named in the step's sources; whether the key moves with the pin was not tested |
| `.claude/hooks/*`, `.claude/scripts/_lib/*` and `.epr-meta/elohim/lenses`, for eprfs | not keyed: `session_envelope_test.py` still loads hooks from the checkout, and the audit reads Rust and not Python |
| `RUSTC` and `CARGO_ENCODED_RUSTFLAGS` | not found in the key material |

The audit prints no unresolved read for eprfs or elohim-storage, while the sixth line shows a read
it does not see. That is this row's title, still true. The other reads of the 53 were not
re-checked one by one.

## Row 29, delta (2026-12-22): the four changes still wait, though Edge has rolled since

Checked against code at `6a4374f0c`. Items 2 and 3 of the row are on dev: the gate builds the
eprfs workspace's C at a declared baseline, and a drawn binary is exercised before it is ingested
and before it becomes current (`71069b1f5`, `b950d74b1`, `b077336ca`). The journal has two marked
releases drawn on shem. The four changes listed on 2026-11-19 as waiting for a deliberate Edge
roll are all still undone:

1. The bin store's own judge: nothing under `elohim/eprfs/device-runtime/src` names `isa-c`.
2. `elohim/Cargo.lock` still holds cc 1.2.52. The eprfs lock holds 1.11.1.
3. `read_saved` in `device-runtime/src/layout.rs` reads `layout.json` and checks its version and
   that its paths are absolute. It does not check who can write the directory.
4. `gate-live-event.schema.json` is still in `elohim/sdk/schemas/v1`. The `notice` kind is in
   `genesis/orchestrator/gate-live-notice.schema.json`.

Commits tagged `[edge:roll]` have landed since then, several in December, and none carried these.
Waiting for a roll has not been enough: someone has to put the four into one. Not re-checked here:
whether the crashed release was removed from shem's store after 2026-12-02, and whether
ethosengine withdrew its unmarked releases.

## Row 30, delta (2026-12-22): a note's write is retried; it is still not queued

The row says "nothing retries". Code at `6a4374f0c` contradicts that. `emit` in
`.claude/hooks/_observation.py` tries a write up to three times, after a timeout or when `epr`
says the store is busy, with the same note number each time; any other refusal ends it. `berth
say` also asks again, once, when its first read of the channel store is busy or times out. The
whole command has 18 seconds (`NOTE_RETRY_BUDGET_S`, `genesis/agentic/bin/berth`). The busy-store
retry and the shared budget are `e2e4b0d3f` and `e5903145a`, both 2026-12-06; a retry after a
timeout was there before them. The four berth tests that name these cases pass.

What is still true:

- A note that fails all its tries is not queued. It stays in this device's own berth ledger, the
  sender reads "no other device will read it", the command exits 1, and nothing sends it later.
- Each try is still cut at 5 seconds. The incident's write took about 10 seconds, so by reading
  the code three tries would each be cut and the note would still not cross. This was not
  reproduced on a loaded device.

Closes when a note that did not cross is kept and sent later without the sender, or when a write
is given the time it needs and the failure is shown gone under load.

## Row 28, delta 2 (2026-12-22): the Python line of the table is keyed

The sixth line of the table above is closed by `bda63ff60`. The audit now follows a Python program a
gate names through its imports and the paths it builds from its own location
(`genesis/orchestrator/gate-python-reads.mjs`), and `session_envelope.rs` declares what that fixture
opens in ways the finder cannot follow. The finder states what it does not follow, so a new computed
path still needs a declaration. This row's title, no key from an observed run, is unchanged.

## Row 272 — revoking a carry grant is not seen by a sibling (OPEN; owner: Shem; 2026-12-22)

- **What was wrong** (read at `7f0908b64`). Revoking stored one signed `revokesClause` in brit, on that device only. A sibling honoured the
  grant until it ran out, at most 24 hours. Nor could the steward take a permission back from any device but the one that recorded it.
- **Written on 2026-12-25 (Shem), not landed.** `grant-end`, which already ended a landing grant, now ends a carry grant too. Revoking the
  clause writes one, and `epr flow grant-end <grant> --why <text>` writes one on any device. It crosses under every policy and stays
  in the main event list. A device that does not know the grant yet records the end with a warning.
- **What it does.** `admit-verdict` refuses `grant-revoked` for a run that exited at or after the end; one that exited before it still
  counts. `admit-update` refuses every update once this device knows the end, because an update is an act now. A gate that runs under
  the grant is asked about once a minute, stops at the first reading that shows the end, and is recorded as stopped, never as red. A
  grant that only ran out does not stop an acknowledged run, except one that holds the household. `just measure` stops waiting when the last grant that covers it is ended.
  It can still wait out its limit of 900 seconds when the end names the grant by its record, or when the ended device's claim still
  stands while another device declined.
- **When an end counts from.** From the time it states, but never later than the first record with a written time (`env:at`) that this
  device wrote after it, or now while there is none (the record of a carried run has no such time): a sibling whose clock is ahead would otherwise leave the grant open. Until that record is there, the end of such a
  sibling moves with the clock, and a run that exits meanwhile can still count. An end that states no one
  readable time counts from the start.
- **Known limits.** A device that is off learns of an end at its next exchange. The times are two devices' clocks, so a run that ends within
  their difference can fall on either side. An epr from before this ignores an end of a carry
  grant and honours the grant until it runs out, 24 hours at most, so update every device first. A crash between the revoked clause and
  its end leaves the other devices untold, and nothing notices; `epr flow grant-end` repairs it. An epr built without `peer` writes no
  end and gives no warning. A grant whose Commitment is repaired at the moment its clause is revoked can be left without an end; the same
  command repairs it. A gate that ignores its stop keeps its claim, as before.
- **Not part of it.** `admit-update` under one grant can use a green made under another grant that was ended. It could before.

Closes when a grant that is taken back on one device makes `admit-verdict` on another admitted device refuse `grant-revoked` for a run
that exited after it, before the grant's own expiry, between two running peer daemons.

## Row 273 — an acceptance recorded on another device does not count at home until its report file is there too (OPEN; owner: Shem; agents-arrive-briefed, 2026-12-22)

- What is the case: the first two acceptances recorded across devices (Shem, for Ethosengine's stations `push-gate-pays-once/Row-18` and `push-gate-pays-once/Forecast-work`) folded on Ethosengine and did not count there. Ethosengine reported that its reading failed with `failed to read genesis/local-dev/acceptance-shem-1222/…`: an acceptance pins its report by path and content id, and only the record crosses. This is Ethosengine's report; the read was not reproduced on Shem.
- Met by hand: the acceptor sends the report and the files it pins, and the home device puts them at the same paths.
- Why the tests did not catch it: not established. The first thing to check is whether the peer test's two checkouts hold the same report file.
- Beside it: an approval recorded before the devices ran `station-record@2` crossed as a v1 record, which names no reviewer seat. An acceptance on another device cannot pin it (`the review … is not observed on this device yet`), so the acceptor recorded its own review of `push-gate-pays-once/A` and `sprint-lands-each-closure-once/F4-ask` and pinned that. The refusal says nothing about the format; it should.
- The same holds for each evidence file that the report cites (2026-12-24): ThinkPad's acceptance of F5 did not count on Shem until Shem held the report and its evidence file, both at the paths that ThinkPad used. The refusal said only `io: No such file`, and named neither the file nor its role.
- 2026-12-24, a third device: Ethosengine never counts an acceptance made on one sibling for a claim whose home is another, even
  with the report file in place. `replay` in `epr-cli/src/flow/station_crossing.rs` leaves such a record to the claim's home
  device. Seen for `sprint-lands-each-closure-once/C` and `/C-ark-reuse` (ThinkPad's claims, accepted by Shem) and
  `push-gate-pays-once/CD-rust-style-scopes` and `/F5` (Shem's claims, accepted by ThinkPad): all four read `fulfilled` there, so
  each device gives a different total for one plan. The home device's own reading should cross and be shown as that device's.
- Next: let the home device say "accepted there, report not held here" apart from an unreadable or altered report, then have the report's bytes cross by content id with the record. Whichever comes first, an acceptance whose report the home device has not read stays uncounted.

## Row 274 — a bridge's key holds Python programs only a dependency's tests run (OPEN; owner: unassigned; 2026-12-22)

Found by the independent review of `ccb5dd419`; a cost, not a false green.

- **What happens.** The audit counts the reads of a path dependency's own tests. Since `bda63ff60` it
  also follows the Python programs those tests name, so the `cargo-bridge` and `jenkins-bridge` keys hold
  28 more files each: hooks, `.claude/scripts/_lib` modules and the lens directory.
- **Why it is waste.** The bridge recipes run no dependency's tests, so a change to one of those files
  makes a bridge pay again for nothing.
- **Beside it.** The same two keys, and `k8s-bridge`'s, also hold every file `cargo fmt --all` reads in
  the path dependencies. That part is owed while the recipes say `--all`; dropping `--all` would shrink
  the keys and would also change what those gates check.

Closes when a gate's key leaves out programs that only another project's tests run, with a test that a
changed lens file holds a bridge key and still moves the `eprfs` key.

## Row 275 — a loopback `--listen` still leaves the peer an IPv6 socket on every interface (OPEN; owner: Shem; devices-share-one-berth, 2026-12-22)

- What is the case: `epr peer serve --listen 127.0.0.1:<port>` sets the peer's IPv4 socket and leaves iroh's default IPv6 socket (`[::]`) bound, because `bind_addr` replaces only the default of the address family it is given. This was read in iroh's documentation and has not been measured here.
- What is already closed: the same listener no longer asks the router for a port mapping (`port_mapping` in `elohim/eprfs/eprfs-peer/src/endpoint.rs`, unit test `only_a_loopback_listener_turns_port_mapping_off`).
- Who meets it: a test household whose daemons listen on loopback. The F3 fixture (`genesis/a2o/scripts/f3/household.py`) does not depend on the listener for this, because it runs its daemons in a network namespace that holds only loopback.
- Next: list the sockets of a daemon started on loopback. If `[::]` is bound, bind `[::1]` beside a loopback IPv4 listener, or bind no IPv6 socket, and assert the bound addresses in a test.

## Row 276 — no caller of `admit-update` refuses a symbolic ref (OPEN; owner: ThinkPad; sprint-lands-each-closure-once, 2026-12-22)

**No live ref may use `epr flow carry admit-update` until this row is closed.** Today only the fixture refs of `genesis/a2o/scripts/f3` ask it.

- What is the case: `admit-update` judges a ref's name and does not know whether the receiving repository holds that name as a symbolic ref. An admission for such a name could move the branch it points at, `dev` or `main` included. Someone needs write access to that repository's refs first. The module text of `elohim/eprfs/epr-cli/src/flow/carry/update.rs` says so.
- Reproduced on fixture refs, 2026-12-22: with `fixture-01` made a symbolic ref to `fixture-02`, an admitted push to the first moved the second. The fixture receiver's hook now refuses such a name before it asks (`plain` in `genesis/a2o/scripts/f3/pack_trial.py`, test `test_symbolic_ref_is_refused_before_asking`). No gate runs that suite (Row 270).
- Next: the first caller that moves a live ref does the same, with a test of its own. The row stays open until then, because no live caller exists. The malformed grant Cite has its test (`a_grant_cite_whose_words_are_missing_malformed_or_two_is_not_verified`).
- Closed in the landing that adds this row: a view of the signer's channel that was half folded while the log was read. The daemon records a head before it folds it (test `a_head_that_cannot_be_recorded_starts_no_fold`), and `admit-update` reads the head table before and after the log and refuses when the signer's root moved (test `a_view_that_moved_while_the_log_was_read_is_not_complete`). The gap was read from source and never reproduced.

## Row 277 — a session start can kill a carried gate and leave the peer down (OPEN; owner: unassigned; 2026-12-22)

Seen on Ethosengine at about 08:06Z on 2026-12-22, while its carry-watch ran `eprfs` at `eff76c32e` for Shem.

- **What happened.** A session's compaction fired the SessionStart hook, `.claude/hooks/device-arrive.sh`. It
  runs `epr device arrive` under `timeout 20`. A newer `epr` had landed, so the supervisor printed
  `stopping pid … to start current bytes` and stopped the ark. The watcher logged
  `declined stopped: watcher received SIGINT`: about 14 minutes of gate, and no verdict.
- **Why the peer stayed down.** carry-watch is declared with a 20 s shutdown grace, and the hook's whole
  bound is 20 s. The hook was cut off after the stop and before the start. Nothing served the device until
  `epr device supervise` was run by hand about two minutes later.
- **Why nothing prevented it.** `supervise` (`elohim/eprfs/epr-cli/src/device/supervise.rs`) restarts on a
  stale binary alone. No step before `stop_ark` asks whether carry-watch has a gate in progress. The
  deferral for a follow run by the watcher itself (`defer_after_landed`) does not cover this caller.
- **What it costs.** A declined miss is not proposed again under the same grant, so the lander must post it
  anew or the carrier must run the gate outside the watcher.
- **Seen again** the same day at about 14:15Z. A compaction's session start stopped the ark for a newer
  `epr` and was cut off at 20 s. The peer was down until `epr device supervise` was run by hand at 14:17Z.
  `epr device arrive`, which the hook's message tells the reader to run, exited 0 and did not start it; it
  only names `supervise` as the next step.
- **Missing nodes.** Between "a newer epr is current" and "the ark stops": a carried gate in progress defers
  the restart, with a bound. Between "the ark stopped" and "the hook ends": the start survives the hook's
  timeout.

Closes when a session start during a carried gate leaves that gate running to its verdict, and when a
hook cut off between the stop and the start still leaves a peer serving; each with a test.

## Row 278 — with `GATE_READ_SELECT=add`, a push can go on without knowing which gates it left out

Reported by the Shem session on 2026-12-22. The declared-read selector asks `cargo metadata` which
tests a recipe runs. It gave cargo 5 seconds. On a loaded device that ran out, the selector added no
gate, printed `incomplete: … (8 unavailable)` on stderr and ended normally with `read-select-end 0`.
The hook reads that as a finished answer.

**Reach today: none by default.** `GATE_READ_SELECT` is off unless set, and it can only add gates to
the ordinary selection, so no push made with the defaults ran fewer gates than it should.

**Done:** the limit is 30 s, inside the hook's 60 s for the whole selector, and the line names the
cause. A cargo delayed by 7 s now still yields the `eprfs` addition.

**Open:** what `add` should do when the inventory really is unavailable. Exiting non-zero is worse as
the hook stands, because it then discards the additions that were verified. Choices: add every
unverified candidate project (more gates, never fewer), or have the hook say in its own summary that
the selection is incomplete. Settle this before `add` may become the default.

## Row 279 — the genesis pipeline was UNSTABLE or failed on each of its last eight runs: the operator-binding seeder is refused on alpha (OPEN; owner: unassigned; 2026-12-22)

- What is the case: `seed-operator-bindings.ts` stops with `OPERATOR_STEWARD_NOT_BOOTSTRAP: human-matthew-manager
  is not the installed DNA steward` (`genesis/seeder/src/alpha-operator-bindings.ts:71`) against
  `doorway-alpha.elohim.host`. Seen in elohim-genesis #1838, #1840 to #1843 and #1845; #1844 failed without this line. Earlier
  runs were not read, so when it began is not known.
- What it costs: the orchestrator reports a landing as UNSTABLE for a cause the landing does not carry (dev #2754,
  F3), so a new genesis problem would look the same as this one.
- Not established: why alpha's installed steward differs from the fixture's. A reinstall that minted a new agent
  key is one possible cause and was not checked. The same runs also count undefined scenario steps
  (`features/dataplane/operator-answers-pain.feature`); whether those alone would mark the run is not known.
- Next: read the steward that alpha's DNA names and compare it with the binding fixture. Changing the DNA or
  reinstalling is the operator's act.

## Row 36, delta (2026-12-22): the grant is renewed a day before its deadline

The steward was told that the grant expires at 2026-12-23T16:00:00Z and was offered withdrawal or a
30-day renewal. They answered "Yes take those approvals..", then "Renew the grants as needed please".
The declaration now runs 2026-12-22T04:25:00Z to 2027-01-21T04:25:00Z with everything else
unchanged (`genesis/agentic/compute/operations.md` says why it opens now). The next expiry is
2027-01-21T04:25:00Z. Still owed: the warning some days ahead, in
`runner-grant-expiry-native-pre-expiry-sense`.

A landing trap for each renewal: `genesis/orchestrator/data/**` is a source of Edge's
`deploy-manifests` step, so an untagged renewal selects an Edge build and its deploy step even while
the worker is paused. The 2026-11-16 renewal did (`elohim-edge/dev` #1900, dispatched by
`elohim-orchestrator/dev` #2343); that run found every pod template unchanged and restarted none.

## Row 29, delta 2 (2026-12-22): the elohim lock holds cc 1.11.1

Item 2 of the four changes above is done with the change that lets a device follow ark:
`elohim/Cargo.lock` holds cc 1.11.1 and blake3 1.8.5, and `declared_targets` lists the `elohim`
workspace, because ark is now offered to siblings from it. `c-baseline-pin.test.mjs` holds both.
Items 1, 3 and 4 are still undone.

## Row 280 — a device publishes a soak report about itself without asking its person (OPEN; owner: unassigned; 2026-12-22)

A device publishes a report about itself after a release, and nobody asks its person first. After a
soak, `elohim-storage` authors an attestation at reach `community`
(`elohim/elohim-storage/src/services/release_adoption/apply.rs`, `author_soak_attestation`;
`release_attestation.rs`, `build_soak_input`). It names the device, its archetype, role and build, and
also its region and household when `REGION` and `HOUSEHOLD_ID` are set. No consent step was found in
the code read; which running devices set the two was not checked.

The steward ruled on 2026-12-22 that a person chooses whether to report, and that the network helps
them negotiate it carefully. The cure is a choice held by the device, with an audience, a level of
detail and an end date, that defaults to nothing beyond the person's own devices; region and household
leave the report until the person has agreed to them. An absent report is read as "not known", never as
a pass, a failure or a refusal. The promotion count uses these reports, so the change needs a check
that a channel can still earn its threshold. Ordinary priority; it comes before any tool's run report
is folded into this attestation.

## Row 281 — the cargo pool accepts a name in bash that its Python twin refuses (OPEN; owner: unassigned; 2026-12-22)

`pool_component_ok` (`genesis/agentic/bin/pool-lib.sh`) matches `[A-Za-z0-9…]` in the caller's locale.
Under `en_US.UTF-8` it accepts `é`; under `C` and `C.UTF-8` it refuses it (run on the ThinkPad,
2026-12-22). `cargo-disk-guard.py` always refuses it, so `genesis/agentic/pool_family_test.py` depends on
the device's locale. Repair: `local LC_ALL=C` in the function, and one test case run under `en_US.UTF-8`
where that locale exists. Until then a landing from such a device sets `LC_ALL=C.UTF-8`.

## Row 282 — unattended install of an epr release: ark cannot yet try one and go back by itself (PARKED; owner: ThinkPad; runtime-upgrade-propagation, 2026-12-22)

- **What is the case.** A first design changed the release inside a running ark (not landed). Three outside
  reviews each found new ways to lose the peer that worked, because every worker, record and thread had
  to know that a trial was open.
- **What replaces it, when it is wanted.** Shem's idea with a small record: a trial is three plain runs of the
  supervisor, with the old release, the new one, then the old one again. "Passed" is written only once the
  old release is ready. It holds only for a peer that is ark's one child.
- **Seven changes it still needs.** Both releases state which state they read and write; one ask is tried
  once; the kept copy is never deleted while a run may start it; an unreadable passport does not stop the
  way back; a crash while stopping is no pass; something starts the new release after an unattended
  install; a poisoned lock does not end ark.
- **What it costs.** Three peer starts for each update. The 13 completed restarts recorded on the ThinkPad took
  37 to 95 s each, and every one came up ready.
- **Why parked.** An update with a person present does not need it. An unattended install does. It also needs
  something outside ark that starts ark again while the old release is owed.
- **A limit ark has today, whatever its record says.** A peer with a memory limit dies with ark, because the
  thread that started it asked the system for that. So such a peer cannot outlive an ark restart (found by Shem).
- **Not parked:** faults that ark has today without trials. Shem repairs those on their own branch.

The steward's answer to Shem on 2026-12-22, as Shem reported it: "yes let's close f5 with fetching. We add
unattended install to a backlog item". This row is that item. An outside reviewer reads the amended design before
any code is written.

Closes when, on a device that does not carry, one good and one bad release have each been handled from fetch to
a ready peer with nobody acting.

## Row 283 — ark stops when it cannot write a record, and a healthy peer can stop with it (RULED, OPEN; owner: Shem, after the epic; runtime-upgrade-propagation, 2026-12-23)

- What is the case: a failed write of a passport, a tally or an intent ends ark's supervision with an error. A
  child without a bound keeps running with nobody watching it. A child with a memory limit dies at once, because
  the kernel kills it when its worker's thread ends (`PR_SET_PDEATHSIG`, `elohim/ark/supervisor/src/enforce.rs`).
- Ruling: Shem recommended that ark keep a running peer up when it cannot write a record, and write that record
  later. The steward answered on 2026-12-23: "Yes accept your recommendations and trust your judgement."
- Open: how long a record may stay unwritten, and what `just status device` says meanwhile.

## Row 284 — a main checkout behind dev stops a device from reviewing or accepting (OPEN; owner: unassigned; agents-arrive-briefed, 2026-12-22)

- What is the case: `epr` refuses a verdict on a crossed commitment when the local main checkout predates the
  station's declaration. ThinkPad and Ethosengine both reported it. A current worktree knows the station, but
  records made there do not cross.
- The other half, met on Shem: a note recorded from a worktree with `--root` stays local and nothing says so. Two
  appointments stayed behind this way until `epr flow station cross --repair`.
- Next: say "this record does not cross" when it is written. Then read whether the refusal can rest on the
  crossed commitment itself; that was not checked.

## Row 285 — a push from a worktree without a built ark is refused in preflight (OPEN; owner: Shem; careless-reds-cost-seconds, 2026-12-22)

- It cost two pushes on 2026-12-22, one on Shem and one on Ethosengine. Setting `ARK_BIN` by hand was the way out.
- Next: fall back to the ark that the device has installed (`bin:ark`).

## Row 286 — an ark task that leaves processes behind does not name them (OPEN; owner: Shem; 2026-12-22)

- Exit 65 says "left surviving descendants" and no more (`task_native.rs`). On 2026-12-22 that meant one refused
  landing and a hunt for three sleeping test processes. Print the pid and command line of each survivor.
- To check at the same time: whether the task's own wait for adopted children can misread a death by a real-time
  signal, as the supervisor's wait did.

## Row 287 — small ends of the ark follow work (OPEN; owner: Shem; runtime-upgrade-propagation, 2026-12-23)

- The policy text for `device_restart.on_landing: off` should say that arrival still finishes a restart that was cut off.
- An existing device gains `bin:ark` only through `epr device apply --base …/workspace-device.manifest.json`, and
  that replaces its own follow modes and pins with the base's.
- Any change under ark's declared sources, documents there included, makes a new ark release and so a device restart.
- The user-unit route was not tried on a device that has a user manager.
- One short write to a flow log blocks every later ark until a person repairs the file. The rule to change is in
  the shared `epr-rea` crate, so its owner has to agree.
- Two passports can disagree after a crash: the newest should win, and the grace should use a monotonic clock.

## Row 288 — brit 0.4.4: a rebase is slow, and its journal blocks other worktrees (OPEN; owner: brit; 2026-12-23)

- Replaying 18 commits took 18 minutes to the first conflict (4 minutes of CPU, 7 GB read). After the conflict was
  resolved by hand, `rebase --stage` and `rebase --continue` both refused with "checkout changed during child
  preparation". The fallback, git's own rebase, replayed 25 commits in seconds.
- A pending, finished or aborted journal in one worktree makes `brit fetch` and `brit push` refuse in every other.
  `brit rebase --retire` clears a finished one in about 3 seconds.
- Verbs missed that day: `bundle`, `range-diff`, `format-patch`, and creating a branch while switching to it.

## Row 289 — handing a branch to a sibling can cost a push of more than 30 minutes (OPEN; owner: unassigned; 2026-12-22)

- A `self/` branch is read by a peer and lands nowhere, yet its push runs the hook. On 2026-12-22 and 23 diffs went
  as Berth notes instead, which takes minutes for about 20 KB.
- Next: settle which checks a branch owes when it only carries work to a reviewer. This is the steward's to rule
  on, because it changes what a push skips.

## Row 290 — a retired device can stand again by signing its old row a second time (OPEN; owner: unassigned; 2026-12-23)

- Found in review of F6-signer-read; read in the code, not reproduced by a test. A `Contest` in the participant
  roster names a row by its CID, and that CID covers the row's signatures. Ed25519 allows many valid signatures by
  one key over one message. So a retired device can sign the same `Binding` body again, keep the authorizer's old
  half, and append a row that no contest names. It then stands again, with its endpoint and its signer keys.
- It needs the retired device's key and a write to the tracked roster, which a reviewer of that change can see.
- The cure is the rule the signer rows now follow (`signer_plane` in `elohim/epr-rea/src/participants.rs`): a contest
  of one row covers every row with the same signed body. Apply it in `device_rows` and `device_plane`, for `Genesis`
  rows too, with a test that holds a second valid signature.
- Two limits of the same reader, found by Ethosengine in an adversarial read and not repaired: a `did:key` in a row
  has no length cap, and the walk over contests of contests recurses, in the old rule and the new one, so a very long
  chain in the file could exhaust the stack. Whoever can write that can also break the file outright.
- `standing_row` takes the first uncontested genesis row and only then looks at the founding record it names, so a
  root with two genesis rows stands or not by line order. Look at both in one step.
- Close this before any answer about a signer's device is counted toward reach.

## Row 291 — small ends of the unattended fetch of an epr release (OPEN; owner: unassigned; runtime-upgrade-propagation, 2026-12-23)

From two reviews by Ethosengine and one note by Shem. All may follow the first landing.

- A session uses kept epr bytes only at that exact commit, and a builder needs `EPR_FOLLOW_SIBLING=1`.
- One newest offer that fails should not hold up the others, and an output that was refused once should not be
  fetched again at each look.
- The updater and `install` should read the same revocations.
- `status` should name the install command, and count kept bytes apart from received ones.
- A private copy cannot resume, so a slow link never finishes. After a kill, `epr-conformance-*` directories stay
  in the temp directory. The free-space rule also refuses ordinary conformance copies on a small `/tmp`.
- No test covers the closure that joins the size check, the fetch and the length check.
- An update carries the purpose label of a conformance copy, because the queued request takes a new field only after
  one release that can read it. Give updates their own label then.

## Row 292 — the pool's cleanup holds its lock for half an hour before it frees anything (OPEN; owner: unassigned; 2026-12-23)

- On Shem the detached cleanup (`pool-postflight.sh`, `enforce_pool`) measured `node_modules` in 112 worktrees
  before it evicted. `cargo-pool enforce --yes` by hand skips meanwhile, and the hard ceiling blocks builds. It
  happened twice on 2026-12-23.
- Next: over the hard ceiling, evict by disposition and last use first; or keep the measured sizes.

**More, 2026-12-31 (Shem).** At 92 % disk each push waited up to 5 minutes in `cargo-pool enforce`, which freed nothing. The detached
worktree cleanup took over 43 minutes walking kept agent worktrees and measuring a pool of 124 GB with `du`. `cargo-pool status` did not
finish in 280 s.

## Row 293 — two device readings that mislead (OPEN; owner: unassigned; 2026-12-23)

- The cure line for a missing Rust toolchain names no version. Shem met it with an empty `RUSTUP_HOME`.
- `bin-tools.json` is refreshed from whichever checkout an arrival runs in, so an old checkout removes a tool that
  dev declares. It removed `ark`.

## Row 294 — a peer's disabled cell is logged as one's own (OPEN; owner: Ethosengine; 2026-12-23)

- susan's storage logged its own conductor app as NOT RUNNING, from a `CellDisabled` error that adam had returned
  over the network. Tell the two apart before the reading counts as local health.

## Row 295 — the seconds checks should scan the pushed range for secrets (OPEN; owner: unassigned; 2026-12-23)

- `sensitive-file-protection.py` works when a file is edited. A cheap scan of the commits that a push sends would
  also cover files that were written another way.

## Row 289, delta (2026-12-23): the hook tests are a part of it

- A push that changes any file under `.claude/hooks` runs every test in `.claude/hooks/tests` one after another, also
  when it only hands a branch over. It was part of a push of 28 minutes on 2026-12-22. Time it by step first.

## Row 159, delta (2026-12-23): one more unreliable test

- `bin_store::tests::identity_charges_a_freeze_of_its_runner_with_a_live_child_only_what_the_group_ran` failed once
  in 15 runs of one built program on Shem (`charged_ms` 5, `uncharged_ms` 0, no gaps). The runner saw no gap,
  although the test waits for the first tick of its clock before the freeze. It then passed 10 of 10 alone and 4 of 4
  in the whole set. The cause is not found.

## Row 283, delta (2026-12-23): how ark ends what it started

From an outside review of ark's child handling on 2026-12-22, handed over by Shem. Read in the code, not reproduced.
Write a case that fails today for each before changing it.

- An unbounded process can leave descendants alive after ark ends it. Ark becomes their parent, and nobody waits
  for them.
- An error other than a failed record can still abandon a recorded child.
- One worker that never ends keeps ark's shutdown from finishing.
- A NUL byte in a later process name skips the cleanup of a start that got halfway.
- The new diagnostic line can block while the record lock is held.
- A task whose output thread cannot be created leaves the started task running.
- Signalling a task's descendants can meet a process number that is already used again.
- Real-time signals are not handled for a task's orphans (see row 286).
- A material task can hang while its last output is read.
- The order in which log errors are reported changed.

## Row 292, delta (2026-12-23): the cause was the process check, not the sizes (CURED by the change that carries this delta, pending its landing; owner: Shem)

- Before it looked at a tree's age, the cleanup asked for each `node_modules` whether a process works there, and it
  started one program per running process each time: 0.32 s per tree on Shem, for 1,924 trees, twice per pass. It
  also measured every tree, although only outdated ones are removed.
- Now the processes are read once, only outdated trees are measured, and the listing that is summed is the one that
  is cleaned. Each tree is judged again just before it is removed. The step took 77 s on Shem, where the old one was
  still running after 22 minutes.
- Seen beside it: passes started one after another all day on Shem (2026-12-22 and 23, `pool.log`), and most freed
  less than 1 KB. A pass still measures the whole pool each time. Next: read `pool.log` a day after the landing, and
  only then decide whether a pass should also wait some time after the last one.

## Row 281, delta (2026-12-23): cured, pending the landing (owner: Shem)

- `pool_component_ok` now sets `LC_ALL=C`. The test runs where `en_US.UTF-8` exists; Shem does not have it, so the
  ThinkPad's run is the one that counts.

## Row 256, delta (2026-12-23): half cured, pending the landing (owner: Shem)

- The parent repository now defaults to the checkout the tool belongs to when `/projects/elohim` does not exist.
- `POOL_WORKTREES_DIR` keeps its default, `.claude/worktrees`. Worktrees on these devices live in `.worktrees`, and
  the stewardship pass removes merged worktrees by itself at the end of a session. Pointing it there would let it
  remove other sessions' copies, so that is the steward's to rule on.

## Row 285, delta (2026-12-23): the proposed next step is withdrawn (proposed for closing; owner: Shem)

- `gate-ark.mjs` leaves the installed ark out on purpose: the check is about the checkout's own ark, and the
  installed one is whatever the device last landed.
- The refusal already names its cure, `just gate elohim-ark`, and it comes within seconds. Nothing is left to build.

## Row 295, delta (2026-12-23): measured, and it can be built without noise (OPEN; owner: unassigned)

- The detectors of `sensitive-file-protection.py` were run over the added lines of dev's history. The last 30 days
  (2,327 commits, 34 MiB) gave no match in 16 s. The last 200 days (9,676 commits) matched 24 files, counting
  generated copies; the largest groups are tests, skill texts and development values that are already known.
- So a push check may refuse on a match, and a normal push would cost well under a second. Reuse those detectors
  and add no second list. Print the file, the line and the kind of match, never the value.
- Shape: as `doc-cut-guard.mjs`, with a declared exception in the commit message. It changes the pre-push hook and
  the governance list, so it re-keys gates: land it together with other changes of that kind.

## Row 279, delta (2026-12-23): why every seeder is refused, and what a cure costs

`elohim/holochain/dna/elohim/workdir/happ.yaml` and `node-registry/workdir-v2/happ.yaml` leave `progenitor_pubkey` empty
(`~`) for every role that declares it, so `is_bootstrap_steward` is false for everyone (read in source, found by Shem). Naming a
first steward changes the DNA's properties and so its hash. It belongs in a planned DNA move, with the steward's word.

## Row 292, delta (2026-12-23): the size budget removes what a running landing needs next (OPEN; owner: Ethosengine)

At 21:07Z and again at 21:56Z `cargo-pool enforce` removed whole `family/lane` slots by age of use: 63.6 GB, then
92.7 GB, `elohim/dev` with `ark` and the 82.6 GB `elohim__eprfs` among them. `/projects` was 35% full with 2.4 TB
free. A gate run for F4 then went red at the preflight of `agentic-shift` ("no executable ark"), and the next eprfs, bridge and
storage builds started cold. The lock protects a slot in use at that second, not one the same run needs next.

- Hold the slots of every gate in a running plan, from its first gate to its last.
- Or let `agentic-shift` build its `ark` instead of refusing.
- The budget itself (`pool_max_gb`, 150) is the steward's standing decision. They were asked on 2026-12-23.

## Row 301 — the pool budget removes a slot that a running landing needs next (OPEN; owner: Ethosengine; push-gate-pays-once, 2026-12-24)

On 2026-12-23 at 21:07Z and 21:56Z `cargo-pool enforce` removed whole `family/lane` slots by age of use (63.6 GB, then
92.7 GB) while the volume was 35% full. A slot is protected only in the second it is in use, so one landing lost the
built `ark` its own later gate needed, and that gate refused with "no executable ark".

- **Done means** a landing's planned gates hold their slots until it ends, or `agentic-shift` builds its `ark` when it
  is missing. The size of the budget is the steward's standing decision and is not part of this row.

## Row 300 — the runner judges a short job by the rule for big builds (OPEN; owner: Ethosengine; measure-runs-on-a-peer/F4, 2026-12-24)

`_capacity_refusal` in `held-tool-watch` counts running cargo builds. On 2026-12-24 it declined `measure-build-forecast`,
which builds nothing and takes about two seconds, because two builds were running.

- **Done means** a project whose manifest declares no cargo is judged by memory alone, with a test for each side. This
  is a governance path: it takes an independent review.

## Row 299 — the Node version is not pinned, so keys differ between devices (OPEN; owner: Ethosengine; measure-runs-on-a-peer/F4, 2026-12-24)

`package.json` asks only for `>=24.15`. A gate or measurement whose key has a suite row records the exact version
(`suite.node`). For commit b14868b70, v24.18.1 on Ethosengine and v24.21.0 on the ThinkPad gave two keys, and a carried
run was impossible. With v24.18.1 on both the key was the same, 44a1fe7ab521. No such green can be shared until the
versions agree, and nothing says so: it reads as an ordinary miss.

- **Done means** one version is declared in the repository, as the Rust pin is; `just status device` compares the
  installed one with it and names the cure; and CI runs the same one.

**2026-12-25, the first version (the row stays OPEN).** It warns and never refuses; no key and no decision changed.

- `.nvmrc` at the root declares 24.24.0, the version Jenkins ran that day. It is the one declaration.
- `just status device` has a `node version` line beside `rust toolchain`. Another version is `degraded` and names the
  cure, also on a device that does not build: that device still computes keys to take another's results.
- Under `GATE_EVIDENCE=reuse`, when no device holds a result for a key that names Node and the key's version is not
  the declared one, the gate says so in one line under `not reused`.

Still open:

- The devices have to move. The ThinkPad runs 24.21.0 and Ethosengine 24.18.1. With nvm, move the `default` alias too:
  the pre-push hook selects it.
- The status line reads the first `node` on the caller's `PATH`; the pre-push hook runs nvm's `default`. Where the two
  differ, the status line can say `ok` for a Node the gates do not use. The gate's own line names the one they use.
- The Jenkins image follows Node's `latest`, and nothing compares it with `.nvmrc`. When the image moves on, the
  declaration is wrong and no check says so.

## Row 298 — three small ends of the carry path (OPEN; owner: Ethosengine; measure-runs-on-a-peer, 2026-12-23)

- `epr flow claim --supersede --json` labels the claim it REPLACED as `superseded_by`; the name says the opposite.
- `supervise.json` keeps the old process and state after ark restarts a program by itself.
- The carry watcher moors under its session. It should moor as `carrier:<grant prefix>`, the name its proposals carry.

## Row 297 — before `epr actor device signer --append` is opened (OPEN; owner: Ethosengine; station F6-signer-read, 2026-12-23)

The verb makes the row that binds a clone's Brit key to its device, and writes nothing until `participant-roster/v2` is
in `WRITES` (`state_forms.rs`). In the change that adds it there:

- Two linked worktrees share one Brit key, but each has its own roster file and its own append lock
  (`.eprfs/status/signer-binding.lock`). Each could bind the key, and that would show only once their rosters merge.
  Put the lock beside the key, in the common git directory, and read the rosters of the main checkout too.
- Two tests fail on purpose and are updated with it: `every_declared_form_has_a_reader_here_and_only_written_forms_are_written`
  and `append_is_refused_on_a_checkout_and_names_the_station_that_opens_it`.
- The race and the forged founding record are covered only by unit tests while writing is closed. Try both again on the
  built program.

## Row 280, delta (2026-12-23): region and household left the report (OPEN; owner: unassigned)

New reports leave out region and household at every network stage, and a test pins it. The row stays open for the
rest: the report itself still goes out at `community`, with the device, archetype, role and build, before its person
has chosen. Reports already published cannot be recalled.

## Row 296 — the first real graduation, with a second steward (PARKED; owner: unassigned; build-earns-reach-by-attestation, 2026-12-23)

F6 closes with fixture people: every refusal shown, and one full graduation. No fixture person is written into the
real roster or onto alpha, so nothing real has graduated when F6 closes.

- **Take it up when** a second steward has arrived with a device of their own, the `derivation` attestation kind is on
  the network, and the contract's §9.1 (who re-derives the count) is ruled.
- **Done means** one real result, reproduced by the second steward on their own device, is graduated once by the verb,
  and somebody outside the act reads it back and checks it.
- The contract is `genesis/docs/superpowers/specs/2026-12-23-graduation-verb-and-derivation-kind-contract.md`.

## Row 279, delta (2026-12-24): the end-to-end stage marks every run too (OPEN; owner: unassigned)

- In elohim-genesis #1838 to #1850 (except #1844, which failed as a whole) both the seeder stage and the end-to-end
  stage are UNSTABLE. #1850 counts 37 undefined and 5 pending scenarios, in five story files whose steps are not
  written yet: `operator-standing`, `collective-steward-answerable`, `operator-answers-pain`,
  `runtime-band-external-imposition` and `workspace-to-fleet-release`. Curing the seeder alone leaves the run UNSTABLE.
- #1848 and #1850 also mark `Seed Substrate`; that was not read.
- To decide: either the network names a founding steward, or the seeder stops asking for one. The second needs a ruling
  on who may issue operator bindings on alpha.
- Next, and independent of that: report a story without steps without marking the run, so that a new problem is
  visible again.

## Row 291, delta (2026-12-24): what ThinkPad's review of F5 left open (OPEN; owner: unassigned; runtime-upgrade-propagation)

None of these lets wrong bytes be kept, run or installed.

- A release whose fetch keeps failing is fetched again at every look (10 to 20 minutes). Wait longer after each failure.
- `EPR_UPDATES_EVERY_S=0` has no stated meaning.
- The holder list comes from the checkout's roster, which can be older than the published one.
- Installing from kept bytes does not ask again whether this host admits the release.
- The recorded size is compared after the transfer; the daemon's own bound during it is 1 GiB.
- A killed updater can leave its git fetch running, and files in its incoming folder until the next run.
- The updater holds `worker.lock` for a moment, so a session start can find it taken.
- "None newer" is said in a case where the answer is unknown.
- The axis name in the refusal of `admit_on` is not quoted.
- No one test joins the look, the daemon's fetch and the status line.

## Row 302 — berth says that a stored note was lost (OPEN; owner: unassigned; 2026-12-24)

On 2026-12-23, with Shem's load average between 15 and 40, `berth say` printed "said here, but the note record did not
reach this device's channel store: `epr flow note` did not write it" for notes the store did hold: part 1 of one file
seven times, and one other note twice. A sender that repeats on that line floods the channel; Ethosengine saw part 1
seven times. In `genesis/agentic/bin/berth`, `_fold` counts any emit that does not report success as not written. The
likely cause is that the emit gives up before the store answers; that is not proven.

**Done when** berth, after a failed emit, reads the store for the note's dseq before it says that the note was lost,
with a test that delays the store.

## Row 303 — storage does not tally a vote that arrives from the network (OPEN; owner: Shem; 2026-12-24)

Storage files a governance action under its content id and a vote names the action by its entry hash, so the vote is
stored and no tally follows. The counts that the conductor's own functions give are not affected. The projector tests
use one id for both and do not show it.

**Done when** the projected action can be found by the entry hash that the signal already carries, stored rows are
brought along, and a test uses the two ids that the coordinator really writes.

## Row 304 — a declined carried run does not tell the asker why (OPEN; owner: Ethosengine; measure-runs-on-a-peer/F4, 2026-12-24)

When a runner declines a carried run, the asker reads one word, such as `key`. On 2026-12-24 at 02:13Z the cause was "module
tsx is not installed", and it stood only in the runner's job log on the other device. Both sides spent a round comparing
keys. The ThinkPad asked for the cause in the record.

In the same way, an asker whose restricted path held no `just` learned it only when the finished answer was judged, after
the runner had done the work.

- **Done means** the decline record carries one bounded, printable line: the reason, or the name of the first key field that
  differs. An ask refuses at its start when a tool it needs is not on its restricted path. Each has a test.
- A rehearsal that runs install, key, start check, preflight, measure and end check in the runner's own stripped
  environment found one defect before a live round did. It is a scratch script; consider a `carry rehearse` command.

## Row 305 — a berth note test fails when the device is busy (OPEN; owner: Ethosengine; 2026-12-24)

`test_a_malformed_proposal_is_an_ordinary_note` in `.claude/hooks/tests/test_berth_note_inject.py` failed once inside
`just gate agentic-tools` with a load of 14, and passed 12 of 12 times alone. The hook gives berth 0.9 s
(`BERTH_TIMEOUT_S`) and then shows nothing, by design. That this limit was the cause is inferred, not captured.

- **Done means** the test can give berth more time, by a setting that is read only under the test, and passes under load.

## Row 306 — after a kill and restart, a peer sometimes does not hear its sibling again (OPEN; owner: unassigned; 2026-12-24)

On 2026-12-22 a probe for F3-recovery killed one device's peer daemon with SIGKILL and started it again, 16 times, with
two device identities on one host. In 2 of the 16 the other device could not fold the restarted device's new events
("timed out connecting"), once for more than 120 s. In one of those runs the restarted device's next push was refused
because its claim was not acknowledged; in the other a second kill and restart cleared it. The cause is not known. A
stale path to the old daemon's port is a guess that was not tested. The epr was an unreleased build (sha256 d2d13cc6).

It did not happen in the recorded runs since, nor in the one run on two machines on 2026-12-24. Those runs are too few
to show that it is gone. The probe's logs were in a temporary folder and are not kept.

**Done when** a test on the released epr kills and restarts a peer at least 50 times and every sibling folds a new event
within 60 s of each restart, or the cause of a failure is found and repaired.

## Row 307 — new coordinators can exhaust the memory of a small alpha peer (OPEN; owner: Ethosengine; 2026-12-24)

gertrude, eve and susan run a conductor with a limit of 1.875 GiB. When DNA build 1578 brought two new coordinators, the
kernel stopped a conductor for memory three times that morning:

- **Live swap.** gertrude applied both at 09:36:24Z and was stopped about 09:37:41Z. Her next start put the old ones back.
  susan and eve were not reached. The swap stage only warns, so the build read SUCCESS while the fleet ran two versions.
- **First start after Edge 2022.** gertrude (about 11:04Z) and eve (about 11:06Z) had started and swapped, and were stopped
  as their cells came up. gertrude's own meter read 1.42 GiB, still rising, within 27 s of the stop.
- **Second start.** Both passed. gertrude peaked at 1.76 GiB at 11:38Z and fell to 1.23; eve peaked at 1.42 and fell to 1.10.
  All seven peers were healthy at 11:46Z.

The margin was small before this change: gertrude read 1.80 GiB in ordinary running on 2026-12-23 at about 20:15Z.

What is not known is the cause of the peak. Two readings fit and neither is proven. The first load of a new coordinator may
compile it, and the compiled form may be kept for the next start. The two peers that were stopped also hold the full arc;
susan (arc 0, same limit) and jessica (full arc, 2.5 GiB) passed. Arc alone does not explain it, because gertrude passed
the same step at 10:10Z with the old coordinators at about 1.2 GiB. `arc-shrink-ineffective-memory-soak.md` records that
arc 0 did not bound memory in a soak, so this row does not propose it.

The steward approved a higher limit for gertrude and eve on 2026-12-24: 4 GiB each in place of 3, so 2.5 GiB for the conductor.
Node shem had about 65 GiB available. The raise buys room; it does not explain the peak.

**The cluster operator's reading, the same day.** These were bursts, not a slow leak: gertrude went from about 630 MB to
her limit in four minutes, eve from 760 MB in two. About 12:27Z matthew's conductor was stopped too, at 5 GiB, two hours
after its restart. It had held about 3.3 GB and grew by at least 1.8 GB between two readings 15 s apart. So the peak is
not limited to small peers, nor to the minutes after a start. The operator expects the raise to do no harm and not to
prevent a repeat on its own.

- **matthew's burst has a likely trigger.** The doorway log shows three hosted sign-ups on matthew in the ten seconds up to
  12:27:10Z, from the browser tests of `elohim-genesis` 1852, at about 0.77 GiB each. This is inferred from the sizes. It
  does not explain gertrude and eve.
- **Heap data needs another image.** Today's cannot give it. A `[conductor:prof,canary]` variant exists, but in June its
  profiling had not been compiled in, so first check that the binary holds `prof_prefix`. Then one peer with
  `prof_gdump`, which writes a dump at each new high, catches a burst with nobody watching.

**Done when** the swap defers a peer whose free memory is below a measured need, a stopped rollout shows in the build result,
and a measurement says what the peak is made of. Trying one coordinator at a time is a cheap first test.

## Row 308 — a correction noted at home after a fulfilment keeps a sibling's acceptance from ever counting (OPEN; owner: Shem; agents-arrive-briefed, 2026-12-24)

- What is the case: once this device notes a correction on a commitment after its fulfilment, an acceptance from another device does not count here, even when the acceptor read the correction before accepting. F5 lost one acceptance round to this.
- Why: `Place::is_after` (`elohim/eprfs/epr-cli/src/flow/reconciliation.rs`) puts a sibling's decision at the fulfilment it judged, because the order between two devices' records is not known. Each local record after that fulfilment is therefore later than the acceptance. That rule is right for a red that the acceptor may not have seen, and it has no way to learn that they did see it.
- What does not help: `--closes` on a later note leaves the correction counting, and `epr flow fulfill` on a discharged commitment does nothing.
- Met by hand: a new claim with a changed brief, a new report and a new appointment. The same brief gives the same claim CID and appends nothing. Until this is closed, put a late correction in the next report and not on the commitment.
- Next: let an acceptance name the corrections its acceptor examined, and count it when it names every correction that stands on that fulfilment. One that it does not name still holds it back.

**Done when** a two-device test shows both: an acceptance that names the correction counts at home, and one that does not name it stays uncounted and the reading says which correction is missing.

## Row 309 — a conductor that panics leaves no cause behind (OPEN; owner: unassigned; 2026-12-24)

matthew's alpha conductor panicked at 12:39:37Z on 2026-12-24 while it created the cells of its 20 installed apps, after a
restart that had followed an out-of-memory stop (see `doorway-hosted-capacity-bound-from-pod-memory.md`). The pod's log holds
Holochain's crash banner and no cause. The cause was written only to `/tmp/report-*.toml` inside the pod, and the next restart
removed it. No other such banner stands in seven days of the alpha conductors' logs. The cause of the panic is not known.

The container then stood without a working conductor until 13:14:41Z, 35 minutes, where the liveness probe allows about five.
`/health` tried a lock once and answered `restarting` (200) whenever another task held it. In the counts read at 12:56:54Z, 26
liveness checks had failed and 9 had passed. That this delayed the restart is a strong inference and was not reproduced on the
fleet. The repair is the commit "a brief lock holder no longer makes a dead conductor pass /health", which lands with the
release that carries this paragraph.

Added from the cluster operator's reading of the same day:

- **The panic report now outlives the container.** `TMPDIR` on the conductor points at `/data`. That volume survives a
  container restart and not a new pod, so read `/data/report-*.toml` before a release replaces the pod.
- **Nothing starts the child again.** The storage process that runs Holochain went on without it, and logged a failed
  `list_apps` every five minutes. Only the liveness probe ends that.
- **The start before the panic was not clean.** It found an old Lair pid file and socket, logged `AddrInUse` on app port 4445
  and `Invalid token` failures. Whether that led to the panic is not known.
- **Memory stops at node level that morning**, on node shem about 09:38Z and on intel-nuc about 09:53Z, are not looked into.
  The first is close to gertrude's failed swap in row 307.

**Done when** a conductor's panic message reaches its standard error and so the pod's log, and a killed conductor on the fleet is
restarted within the time the probe declares, and the unclean start is explained or shown to be harmless.

restarted within the time the probe declares.

## Row 311 — small ends of `just measure` found by the review of F4 (OPEN; owner: Ethosengine; measure-runs-on-a-peer/F4, 2026-12-24)

From ThinkPad's review, with a GPT-6.3 Astra reading. They were read as plausible in `genesis/agentic/compute/measure-carry.mjs`
and not reproduced. None lets an unsigned or refused result count.

- A claim made with `--change` for another open request of the same commit and key can answer this one.
- A green first seen after the deadline is still taken. It is a valid green.
- One slow read can pass the wait bound: each read has its own timeout, and some Git reads have none.
- The same commit asked on `self/a` and then on `self/b` can be refused under a grant for `self/b` only. The cost is a local run.
- `covers()` knows only a trailing `/*`, while the native matcher takes `*` anywhere, and void records are read by another field.
  The command can then say `NotCarried` where a carrier exists.
- No test runs the real `runHere` or the scenario count inside `runMeasure`.

**Done when** each is repaired with a test, or written here as intended with its reason.

## Row 312 — what the stop on peer landing cannot yet tell (OPEN; owner: Ethosengine; part of sprint-lands-each-closure-once/F3-ready-off, 2026-12-24)

Four readings by ThinkPad and GPT-6.3 Astra found these. Live landing is off, so none decides anything today. **The first four
need one design and must close before the steward is asked to switch live landing on.**

- A whole fold of one root vouches for every record held from that device, also one that an unfinished fold of another root left.
- What was heard is kept as a number, which cannot say which root is in doubt. A device that loses its head table starts again at
  1, and a delayed older head can then end the doubt. One rule may close both: keep the root in doubt, and let a fold vouch only
  for records in the listing it just completed. A sender that stops offering a record must not then be blocked for good.
- A device that leaves the roster, loses its head table and returns reads unknown until its new number passes the old one. That is
  safe, and at one head in 30 seconds 100,000 numbers take about 35 days. It needs a way out.
- The signer's silence is judged by an earlier clock than the decision.

Smaller, and also safe:

- `admit-update` can answer "ask again" to a busy device many times in a row. Measure it in the two-machine trial.
- About 137 refused records of 60 KiB fill one device's budget for refused records and block it.
- After a rules change, a daemon stopped before it has listed every record again does not start over at its next start.
- After a failed fold the daemon reads the whole flow log again for each head of that device.
- An acknowledgement of an older head can still be shown after a device starts its numbers again.
- A record that is in the log twice reads unknown until a person takes one copy out.
- Two branches have no test: a device off the roster in `epr flow halts` without a roster, and a flow log named by `own` alone.
- `admit-update` does not name the epr release that answers, and the launcher keeps a session on the release it began with. A session
  older than the doubt check could still be told clear. Before the switch every landing session starts again after that release, and no
  device goes back to an older daemon. A release field in the answer would let the landing program check it (found by ThinkPad).
- A read of the roster or the policy that fails is not tried again while the file keeps its length and time. It refuses more, never less.

**Design, read by ThinkPad and GPT-6.3 Astra:** `genesis/docs/superpowers/specs/2026-12-24-landing-stop-doubt-design.md`. A device is in doubt until
it names, when asked, the root this device holds whole. It also rejects the rule in the second point above.

**Done when** the first four have a design read by another device, a repair and a test for each case named here, and the rest are
repaired or written here as accepted.

## Row 313 — a device's event list ends at 4 MiB (OPEN; owner: Ethosengine; devices-share-one-berth, 2026-12-24)

A device offers its siblings one list of events, and that list is one tree node of at most 4 MiB, about 30,600 events. Past it
the device's whole projection fails: it keeps announcing its last root, and no sibling can tell that anything is missing, a stop on
peer landing included. After a restart it announces nothing. Measured on 2026-12-24 at 15:32Z: Shem's device 17,310 events (56 %),
17 to 22 days left at its recent pace; Ethosengine 10,888 (36 %); ThinkPad 3,129 (10 %). Berth records are 76 % of Shem's list.

- **First, the warning**: `epr peer status` and the daemon log say how full each list is, from 50 % what to do.
- **Second, readers: landed on 2026-12-25 (`7a1588cbbb`).** A fold reads `channel/parts/<n>` beside `channel/events` and is
  complete only when all of them are covered. Up to 128 parts, named 0, 1, 2 … without a gap; otherwise no part is read. The parts of the
  last complete fold are not listed again. Shown between a real daemon and a writer that exists only in the tests: 32,700 events in
  four lists, of which the reader lacked 82, and a stop recorded after that; a new device that takes in 2,500 events in three folds and
  then a stop; a missing part, a changed part, wrong names, and an event that moves or stands in both lists. **Not shown:** a slow relay,
  a new device that takes in more than 30,616 events, and two real devices. **An upgrade while the other device's root does not move:**
  an epr without parts has recorded that root as whole. A review made this happen: 1 of 3 events held, and no doubt shown. The repair marks every
  recorded device in doubt at the first start with parts, until it is folded whole again. Its test is red without the repair
  and green with it, between a daemon and the test writer; not shown between two real devices.
- **Third, writers: written on 2026-12-25 (Shem), not landed, and off.** `"event_parts": "on"` under `berth.channel` in a device's
  policy file makes that device cut its list by age into parts of 8,192 events, from 16,384 events on. The newest one to two parts' worth
  stay in `channel/events`, and with them every stop on peer landing (`halt`, `unhalt`, `grant-end`), whatever its age. The daemon takes
  the switch over without a restart. It is not part of the rules digest. A split list is warned about from 75 % on, because just before
  a cut the main list is 53 % full. Shown between two real daemons on one machine: a device with 32,700 events, of which nothing crossed;
  with the switch on the whole list was folded, of which the other device lacked 82, and then a new stop. **Not shown:** two real
  devices, a slow relay, a new device that takes in more than 30,616 events, and a writer started again with the switch on.
- **The switch once it is on** (review by ThinkPad). It is one device's own line, so it is set in that device's file and not committed: a
  commit would switch every device on. An update of the checkout can drop such an edit. Above about 30,600 events the whole list then
  does not fit and nothing of that device crosses, a stop included, so after an update look at `event list parts:` in `epr peer status`.
  Only `"on"` and `"off"` are read. Anything else makes the whole policy unreadable: a running daemon keeps its rules but
  serves no artifact, and one that starts then refuses. The parts end at 1,064,959 events, and nothing warns before that.
- **What an epr that reads no parts does with a split list** (`9b2eb30162`, the last such version, run against the test writer): one that
  was up to date before the cut loses nothing and takes in what follows. One that was not takes the main list for the whole and says
  so: it held 151 of 450 records and recorded complete coverage. The old stop was among the 151. It is put right after an upgrade,
  because an epr that reads parts doubts such a root until it is folded whole again.
- **The condition for switching any device on: the running daemon of every admitted device is proven to read parts**, by the release
  record that it runs (`epr peer status`), not by the `epr` on its disk. Nothing tells a writer that, so it is checked by hand.
  Look again when a device is enrolled or joins again. No device goes back to an earlier release afterwards. On 2026-12-25 each of the three devices named the source `7a1588cbbb` for
  its running daemon: Shem read its own, and Ethosengine and ThinkPad told theirs.
- **If time runs out**: stop offering old berth records. Dropping those over 7 days old takes Shem's list to about 8,800 events.

**Done when** a list over 30,616 events crosses between two devices, and a stop recorded after that arrives.

## Row 314 — a sibling that is on line but whose heads never arrive is not probed (OPEN; owner: Ethosengine; devices-share-one-berth, 2026-12-24)

Found by ThinkPad and GPT-6.3 Astra by reading; not seen happening. The recovery probe of `epr peer serve` runs for a device only when it
was rejoined several times without a head **and** no `NeighborUp` came after the last join (`elohim/eprfs/eprfs-peer/src/daemon.rs`). If
each rejoin gives a `NeighborUp`, its heads still do not arrive and a third device keeps the topic busy, there is no probe. Nothing of that
device is taken in then, its stop on peer landing included, which reads unknown and never clear.

**Repair:** probe also after a number of rejoins without a head, whatever the neighbour flag says. The head goes through the normal
admission, as today.

**Done when** a test with three devices, neighbour events and no heads from one of them shows that it is probed and folded.

## Row 315 — some tests of the doubt rule can pass by timing (OPEN; owner: Ethosengine; part of sprint-lands-each-closure-once/F3-ready-off, 2026-12-24)

In `elohim/eprfs/eprfs-peer/tests/daemon.rs`, on a slow machine, these can pass without the line they hold: the answer during a running fold,
the owed question (the 5 s retry can stand in for it), the retry after "no head", and the head from before the start (it can begin watching
after the first announcement). Each does go red here when its line is taken out, except the last, which was not tried.

**Done when** they run on the injected clock.

## Row 316 — the pool's clean-up takes away the ark that every push needs (OPEN; owner: Ethosengine; push-delivers-within-budget, 2026-12-25)

On ethosengine the pool evicts its least recently used slots. The slot `family/lane/elohim/dev` holds the debug `ark` that the pre-push
check asks for, and it was evicted six times between 2026-12-23 and 2026-12-25T00:20:14Z (`pool.log`, `lru-evict`). Every push then ends
within seconds with `REFUSED ark: no executable ark` until someone builds it again (about 27 s, once one knows). Probably the check
only looks at the file and so does not mark the slot as used; that was not examined. The pool's size limit is right as it is and is not part of the repair.

**Repair, one of these:** the check marks the slot as used; or it builds the missing ark itself and says so; or it takes the released ark
from the bin-store when its key fits.

**Done when** an eviction of that slot followed by a push does not stop the push, shown by a test.

**2026-12-25, first of the three repairs, by ThinkPad.** Confirmed by reading: `pick_lru_slot` orders slots by `slot_age_epoch`, which is
when a slot was last built, and the check only looked at the file. `checkArk` (`genesis/orchestrator/gate-preflight.mjs`) now renews the
slot's `.last-build` when it finds the ark there. The test asks `pool-lib.sh` for the order before and after, and fails without the mark.

- `cargo-pool` prints that same time as "last built", so for this slot it now means "last built or used".
- **Still open:** a slot that is evicted all the same, because no push came for a while or the pool is full of newer slots, stops the
  next push as before. The "done when" above is therefore not met. That needs the second or third repair.

## Row 325 — a pull request whose first run ended red could never build again (REPAIRED in 44922a8c6, live proof OPEN; owner: ThinkPad; 2026-12-24)

Met on PR 221. Its first orchestrator run compared the last commit only, ended red and saved no comparison commit. The second
stopped with "no usable checkpoint … supply FORCE_COMMIT", which a push cannot give. The way round was a new branch and a new
pull request.

- **Cause.** `loadPipelineBaselines` (`genesis/orchestrator/Jenkinsfile`) takes a comparison commit from a red run only when that
  run had itself loaded it. A red first run has loaded none.
- **Repair.** `44922a8c6`: a change-request run after the first, with no usable checkpoint, compares the whole request from its merge
  base with the target branch. It does so only on a whole history, and only while it analyzes, never in the post step. Jobs
  without `CHANGE_TARGET` behave as before.
- **Checked** by fixtures in `genesis/orchestrator/baseline-recovery-test.groovy`. GPT-6.3 Astra read two drafts, and its findings
  on a shallow history and on the wrong node are closed. No outside reader has read the committed version. Two other findings
  are older than the repair; see row 317.
- **Not checked.** No live Jenkins run is known to have taken the new path.
- **Left as it was.** Run 1 still compares the last commit only. If it ends green, the earlier commits of the request are never
  compared. Today that costs little, because every change request dispatches the Edge pipeline whatever changed
  (`applyGateOnlyOverride`).

**Done when** a pull request whose first run ended red builds on its second push, with a log line that says "comparing the
whole change request".

## Row 317 — an orchestrator run that dispatches nothing moved its record forward (REPAIRED by the change that carries this row, live proof OPEN; owner: ThinkPad; 2026-12-24)

Two of these were found by GPT-6.3 Astra while it reviewed the repair in row 325, the third by a later reviewer. The production
methods show all three in fixtures. This row does not claim that any was seen on the live dev job.

- **`[skip ci]` after a red run.** The skipped run ended green and moved the comparison commit past the red run's work.
- **`MODE=status`.** It moved the comparison commit, and it also saved the new build-process hashes.
- **`[skip ci]` over a waiting push.** Checkout takes the branch tip. An ordinary push that still waited in the queue was
  dropped when a skipped push landed on top of it. No run had to be red, and no log line said it.

**What is in force now** (`archivePipelineBaselines`, `noteSkippedRange`, `runBuildGraph`):

- `MODE=status` saves neither the comparison commit nor the hashes.
- `[skip ci]` lets go only of commits that carry the tag themselves, and only when no earlier run owes work. Otherwise the next
  run compares the whole range, the tagged commits too. The log names the untagged commits that hold it, at most five.
  The first run of a branch or change request is the exception: it saves its own commit if it ends without a red result and is
  not a `MODE=status` run, and it says so.
- "An earlier run owes work" means that the comparison commit is behind that run's commit. A settled commit that runs again and
  ends red leaves no range, so nothing is owed then, also with `FORCE_COMMIT` or a fixed mode.
- The untagged commits are counted only on a whole range. Checkout takes 200 commits, and a boundary inside the range hides what
  lies behind it, also when one side of a merge reaches the previous run's commit. The run then fetches the full history once. If
  the range is still cut short, or Git gives no answer, the comparison commit stays.
- `[owed:let-go]` beside the skip tag on the same tip lets the owed range go on purpose, and an `[owed]` line prints that range.
  It speaks for the whole range from the comparison commit, so it also counts when the number of untagged commits is unknown.
  Alone it does nothing. It does not settle a red run, an aborted run or `MODE=status`.
- The log names what is owed, in `[owed]` lines: when a run loads a comparison commit that is not the previous run's own, and
  when a run holds one. The second line names the pipelines this run had selected and not delivered, or says that the run did
  not work them out. A pipeline sent below the class the range asked for, such as an Edge that only validated, is named too. A
  third line says when a run settles a range without building all of it (row 321, and the limits of row 322).
- The lines leave out what this job never sends: the orchestrator itself, and off `dev` and `main` every pipeline but Edge.

**Limits.**

- Owed work can hold an Edge build, so a later push of documents can roll the alpha fleet. The pre-push `fleet-roll` check
  reads only the push's own range and does not see it. Read the `[owed]` lines before such a push.
- The repair restores changes that source patterns select. **A change that is only a build-process input is still lost after a
  red run:** row 320.
- After a force-push, a held commit that can no longer be fetched stops every automatic run with "unreachable after fetching".
  `FORCE_COMMIT` is the way out. Read from the code, not run.
- A first run in `MODE=status` saves no comparison commit, so the second run stops and asks for `FORCE_COMMIT`. A change request
  starts from its merge base instead. This is kept on purpose, with a fixture: a status run never settles work.
- The count of untagged commits starts at the previous run's `GIT_COMMIT_FULL`, read through `buildVariables`. That a live run
  returns it is assumed. If it does not, every `[skip ci]` after the first run holds, and more is built than needed.
- How long the full fetch takes on the live job is not measured. It runs only when the clone ends inside the range.

**Done when** a live `[skip ci]` run that follows a green run, with only tagged commits, logs `[baseline:post] archived` with
its own commit, and a live run after a red one prints the `[owed]` line with the right range.

## Row 33, delta (2026-12-24): a skipped tip no longer drops the commits under it

This corrects the last of the "three behaviours of CI itself" in the delta of 2026-11-19. A `[skip ci]` tip moves the baseline
only when every commit since the previous run carries a skip tag and no earlier run owes work, or when the tip also says
`[owed:let-go]`. A green `[edge:validate-only]` tip still moves it past every commit under it (row 321).

The `fleet-roll` check has a limit to know. It reads only the push's own range, so it does not see work that a red run, a status
run or a skipped tip left behind. That work can hold an Edge build and go out with a later push of documents. The check's text
now says so, and the orchestrator log names the range in its `[owed]` lines. This restores changes that source patterns select.
A change that is only a build-process input is still lost after a red run (row 320).

## Row 226, delta (2026-12-24): stale digest pins cost two more release rounds (OPEN; owner: unassigned)

Two release rounds were lost on 2026-12-24 to a pin that a change had not moved. Row 245 lost a push of 2,329 s to the same
thing on 2026-12-11 and proposed the cure. It is still not made: `gate-preflight.mjs` names neither file that holds the pins.

- `genesis/orchestrator/gate-bootstrap-inventory.json` holds 109 `sha256` pins, and more under other field names such as
  `bodySha256` and `fileSha256`. A cure must cover all of them.
- `genesis/orchestrator/gate-recipe-key.mjs` holds more, written into the code. Among them are those of the suite runner and its
  list (beside `NAMED_SUITE`), so adding a test to `suite-reads.json` moves one. The inventory test alone may not name these.

Two cures, and the first is enough: the preflight compares each pin with the pushed commit's bytes and names every stale one in
seconds; or one command rewrites them. A command that rewrites must print what it changed, because a pin stands for a review.

**Done when** a push with one stale pin in either file is refused before the first gate, and the line names the file and the pin.

### Row 226, delta 2 (2026-12-30): the preflight compares the pins (BUILT on `row-226-stale-pins` and `row-226-hook-arm`, not landed)

`genesis/orchestrator/gate-audited-pins.mjs` is the first cure. It reads both files from the tip of each pushed ref and compares
every pin with that commit's bytes. A push to `dev` or `main` gets `REFUSED audited-pins`, with the file, the pin, and the digest to set
once the change has been read. Any other push, and a run by hand, only warns. It rewrites nothing.

- By hand, before a review: `node genesis/orchestrator/gate-audited-pins.mjs`.
- Replayed on the first incident of this row (`e2e4b0d3f7`), it names both forgotten pins in 69 ms. On the cure
  (`cbad1bf0ea`) it is clear.
- The refusal is live before the first gate. Whether the gates still run after it is `gate_on_red` in `pool-policy.json`, which
  says `continue`: stop the run by hand, or set `GATE_ON_RED=stop`.
- 13 pinned files select no gate when they are changed alone, so the hook ran no preflight and the stale pin landed. Among them
  are `.claude/hooks/_observation.py`, `.claude/settings.json` and `.npmrc`. Cured on `row-226-hook-arm`, not landed: the hook
  asks `gate-preflight.mjs --audited-pins` beside `--doc-cut`, before its early passes.
- The pins of recipe bodies (`bodySha256`) are compared only where an admitted `just` is first on PATH. Elsewhere the row warns.
- Not covered: the digests in other programs, such as `gate-read-recipe.mjs` and `gate-tree-view.mjs`.

## Row 318 — brit: a `switch` that was cut off could be neither continued nor aborted (OPEN; owner: brit; 2026-12-24)

Seen once on ThinkPad and not reproduced. The brit version in use at the time was not recorded; the cause below was read in
0.4.3. A 100 s time limit killed `brit switch` in the middle of its work. A program that only reads the tree then refreshed the
file times kept in the index. After that `--continue` and `--abort` both refused with `foreign metadata state at …/index`,
while `--status` still said "abort available".

- The entries of the index (path, mode, object id, stage) were the same as those recorded. Only the kept file times differed.
- Writing the recorded index bytes back made `--abort` work, and the tree was exactly as before.
- Cause, read in brit 0.4.3 (`8cc1150df`, `gitoxide-core/src/repository/switch/linux/mod.rs:2115`): recovery compares the whole file,
  byte for byte, with the recorded state.
- The switch journal was 67 MB. File bytes in it are written as a JSON list of numbers (`State::File`, same file).

Idea: compare the index by its entries when recovering, or let the refusal name the cure above. Store the bytes beside the
journal and not inside it. Rows 5 (delta 2) and 288 are other cases of a brit journal that got in the way.

Until then: never run `brit switch` under `timeout` or any other time limit.

**Done when** a brit test kills a switch, refreshes the index's file times and then aborts cleanly, and `--status` offers only what
will work.

## Row 319 — the gate Jenkins comparison may never be read in a large push (OPEN; owner: unassigned; push-gate-pays-once/CD-jenkins-shadow, 2026-12-24)

After each gate's reuse decision, the runner can compare the result with a Jenkins run of the same gate. It only prints. It shares
one budget with the read-shadow, 15 s for the whole push by default (`GATE_READ_SHADOW_BUDGET_MS`; `readShadowPushBudget` in
`genesis/orchestrator/gate-runner.mjs`). Whatever the earlier gates spend is gone when the gate with a Jenkins result has its turn.

Seen in the landing of `84ea91c6f` (Shem; `genesis/a2o/reports/recovery/jenkins-shadow/landing-84ea91c6f-shem.txt`, on ThinkPad, not
in git):

- **In the push**, doorway read `observation unavailable (read failed or budget exhausted)`, and its next line said the 15,000 ms
  were `exhausted in jenkins`. The log kept there has only the doorway lines, so it does not show which gates spent them.
- **In a run of doorway alone** afterwards, the comparison had its turn and read `no harvested Jenkins note`. The read-shadow of that
  one gate then used up the rest of the 15 s. So one gate can spend a whole push's budget.

This landing could not have matched in any case: Jenkins had run `af2dcbdbb`, and a note counts only for its exact commit. That large
pushes always end this way is a fear from one landing, not a measurement.

Two cures. Give the comparison its own small budget for each gate, as `GATE_GRADE` has (`gradeBudget`, same file), or read it for
all gates before the slower shadow starts. The first is the smaller change. Until then, a landing that is meant to show the
comparison carries `GATE_READ_SHADOW_BUDGET_MS=60000`; that this is enough has not been tried.

**Done when** in a push of at least ten gates with default settings the doorway comparison finishes its read, and the seconds it added
are written here. Any finished answer counts, `no harvested Jenkins note` too; `observation unavailable` does not. A real match with a
Jenkins result belongs to station CD-jenkins-shadow, not to this row.

## Row 320 — a red or aborted orchestrator run loses build-process-only changes (OPEN; owner: unassigned; 2026-12-24)

The comparison commit is held after such a run, but `runBuildGraph` has already archived the hashes of its own commit when it
planned. With a stored hash the file list is not consulted (`build-graph.groovy`, the loop that compares `previousHash`), so the
next run finds the hash equal and does not select the pipeline. The real `build-graph.groovy` functions showed this for a change
to an Edge Jenkinsfile alone. The repair in row 317 does not cover it, and an `[owed]` line can name a pipeline that the next run
then does not select.

Of the 33 build-process references in the CI steps, 30 are not covered by the same step's source patterns, so this is the usual
case. Another changed source in the range can still select the pipeline.

Do not hold all hashes: an Edge build that went green in the red run would be selected again and roll the fleet again. Idea, not
tried: when post holds the comparison commit, put back the loaded hashes only for steps whose pipeline has no record at the run's
own commit. Until then, name the pipeline with a build tag on the next push.

**Done when** a fixture changes only a build-process file, ends red, and the next run selects that pipeline, while a pipeline that
went green in the red run is not selected.

## Row 321 — a run with a fixed or smaller set moves the whole comparison commit (OPEN; owner: unassigned; 2026-12-24)

This holds for `rebuild-*`, `genesis-only`, `[edge:validate-only]`, `[deploy-only]` and `[run:…]` when the run ends green. The manual
modes never compare the range, and the tags drop selected work, but the record then says that the range is settled. An ordinary
push that waited in the queue under such a tip is dropped too. Holding the commit there would change levers that operators use,
so it needs its own decision.

Until then the loss is visible: the log prints `[owed] the cut moves past …`, with the pipelines that were selected and not
delivered. The manual modes and `FORCE_COMMIT` cannot name them, and the line says that.

One more case is not covered. A pipeline that went green in a validating run gets that run's commit as its own record
(`recordPipelineResult` does not look at the run class). If the run as a whole ends red, the `[owed]` line names the pipeline, but
the already-built filter of the next run can read that record as a build and drop it. Read from the code, not run.

**Done when** the peers have decided which of these may move it, and `baseline-recovery-test.groovy` has a case for each.

## Row 322 — an UNSTABLE run that delivered nothing for a pipeline forgets it (REPAIRED IN CODE, not yet seen live; owner: unassigned; 2026-12-24)

**What was wrong.** When a job is missing in Jenkins, or a deploy is refused, `recordPipelineResult` holds only that pipeline's own
record. The plan reads only the shared comparison commit, and an UNSTABLE run moves that. So nothing selected the pipeline again,
and nothing said that it was still owed.

**The rule.** The UNSTABLE run still moves the comparison commit. The checkpoint `pipeline-baselines.json` carries a map,
`__undelivered__`: pipeline name to the first commit at which it was sent and not delivered. The map is a reminder. It changes
nothing that a run selects or sends, and never the run's result: a lasting UNSTABLE would hold back the commit that the Rust style
check compares with. A pipeline goes out as always: by its own changed files, a build tag or a fixed mode. A
refused Edge must not roll the fleet on a push of documents. A timer run honours a build tag on the tip, like
any other run; `[deploy-only]` and `[reseed]` count on a webhook run only.

A name goes in when its deploy was refused (`DEPLOY-REFUSED:`), also when the job then ended red or was aborted, when Jenkins has
no such job, when the Genesis dispatch itself threw, or when `holdBarrierConsumers` put the Edge record back. In the last case DNA goes in too
if its verdict was not SUCCESS. The map counts what was sent as a build, whatever selected it, and build or deploy work that the range
asked for.

Not carried: the App's readiness refusal and the `pendingDeploy` pass, which have their own rule; a measurement; and a refused
`[deploy-only]` when no change had asked for a build.

The log and the description of every run that carries a name say `undelivered: <name> since <commit>, send it with [build:<tag>]`;
for Edge that is `[build:edge] [edge:roll]`. Storybook has no build tag. Its line says that it goes out with a change to its own
files, and that `[skip ci] [owed:let-go]` drops every name and all owed work with it. `ci-summary.json` lists the names. When a run builds Edge without a DNA
run while DNA is in the map, the log warns. That run is not held back.

A name leaves the map:

- DNA and the App: when a run waited for the build and it ended SUCCESS. An UNSTABLE App can be a readiness refusal whose evidence
  is missing.
- Edge, Genesis and the others that a run waits for: when the build delivered, SUCCESS or UNSTABLE.
- Storybook and the steward job, which no run waits for: when Jenkins accepted it into the queue. The log says
  `accepted into the queue; start and result unknown`.
- All of them: by a tip with both `[skip ci]` and `[owed:let-go]`.

Runs below class build do not clear a name. A failed, aborted, status or skip run clears nothing that it did not deliver. A build
that delivered stays cleared when the same run later goes red.

**Why not hold the comparison commit.** That was the first repair (`660e02d0a`, never on `dev`). Edge deploys B, the App job is
missing, and C takes the Edge change back. Compared from A, C has no Edge file, so Edge kept running B.

**Limits.**

- Somebody has to read the reminder and send the name. A green run can carry one.
- `[build:dna]` alone does not clear DNA, because a run waits for it only beside a pipeline that needs it.
- A green `pendingDeploy` re-dispatch of the App does not clear the App's name: the orchestrator
  sends it as a deploy. The App job itself can still build. The next App build that ends SUCCESS clears it.
- After a gap in the archives the map can be older than the last refusal or delivery, when a run between them loaded an older
  checkpoint and archived it. A name is then lost, or shown again after it was delivered. An abort before the checkpoint at the
  end of a level does the same.
- The newest checkpoint that can be read speaks for the map. If it is partial, or its map is malformed, the names of an older one
  are lost. Names and commits in the map are not validated. A stale name sends nothing.
- The console summary says nothing about the map; the lines that name it come after. A run that stops before the
  plan, like a skip run, does not list the names in `ci-summary.json`.
- A green `[conductor:no-push]` build clears the conductor's name, although it publishes no image.
- An Edge that was refused and then failed is stored alone, without the DNA beside it.
- `[conductor:…]` variants and other tags of the first commit are not carried.
- A Genesis that ran and failed, or was aborted, is not carried. An `[owed]` line names it when the range had selected it
  and the cut moves past that range.
- A refused `pendingDeploy` re-dispatch adds no name.
- DNA reads as delivered after a half-finished coordinator swap (row 324).

**Evidence.** `baseline-recovery-test.groovy` runs the production result handlers, the save and the load. It compares the plan and
the parameters of a run with and without stored names. In the plan the graph's answer, the already-built filter and the pending
pass are stubs. In the dispatch the barrier parameters are a stub, every dispatch is a waiting one, and the build step always
throws, so detached waits are not compared. A second case asserts what the filter is handed. `timer-dispatch.test.mjs` shows that
the real filter does not read the map as a pipeline, and that a change taken back selects Edge by its own files.

**Done when** a live run after a refused deploy or a missing job names that pipeline and does not send it, and the name is gone
after a build that delivered.

## Row 323 — after a red run, taking a change back can leave the taken-back version deployed (OPEN; owner: unassigned; 2026-12-24)

A red run holds the comparison commit. B changes Edge and App. Edge deploys B and gets its own record at B; the App build fails, so
the comparison commit stays A. C takes the Edge change back and repairs the App. The next run compares A with C, and there is no
Edge file in that range, so Edge is not selected and keeps running B. The already-built filter could tell that B differs from C,
but it only drops selected work and never adds any.

This is older than row 322 and its repair does not cover it, because Edge did deliver. The selection was shown with the graph
walker and the filter in `timer-dispatch.test.mjs`, last assertion of the case in which C takes the Edge change back. It has not
been seen live. Until this is repaired, name the pipeline with a build tag on the push that takes the change back.

Idea, not tried: while the comparison commit is held, also select a pipeline whose own record is newer than that commit and whose
files differ between the record and the new tip.

**Done when** a fixture has Edge green and the App red at B, C takes the Edge change back, and the next run selects Edge.

## Row 324 — a half-finished coordinator swap reads as a delivered DNA (OPEN; owner: unassigned; 2026-12-24)

The DNA job's stage `Fleet Coordinator Hot-Swap` attempts to update the coordinators on every active alpha peer.
`scripts/ci/fleet-coordswap-dispatch.sh` always exits 0. When its driver ran, it writes SUCCESS, DEFERRED, UNHEALED or INCOMPLETE to
`coordswap.result`. Only the hApp roll key reads that file. So the DNA job can end SUCCESS after a swap that did not reach every
peer, and the orchestrator records DNA as delivered at that commit. Read from the code.

Ethosengine reports DNA #1579 as such a case, with gertrude and eve still on the old `content_store`. This device has not checked
that.

The header of `elohim/holochain/dna/Jenkinsfile` says "NO deployments". This stage contradicts it.

**Done when** a swap that did not reach every peer arrives at the orchestrator as not delivered, a fixture shows it, and the header
says what the job does.

## Row 326 — what the carry with no live yes still owes (OPEN; owner: Ethosengine; part of measure-runs-on-a-peer/F4-unattended, 2026-12-25)

By the steward's ruling of 2026-12-25 a carry that a live grant covers runs with no session asked
(`genesis/docs/superpowers/specs/2026-11-27-carrier-acts-under-a-steward-grant-design.md`, decision 3, amended). Three things are left.

- **The story is corrected and read once; its steps are not written.** `genesis/a2o/features/devflow/carry-under-steward-grant.feature`
  (tagged `@wip`) describes both forms: with the setting `grant` nobody is asked, with `session` the carrier waits 120 seconds. A blind
  reader's findings of 2026-12-25 are repaired. It still needs step definitions before it can prove anything.
- **The record is coarse.** `stopped=switch-off` covers an off switch, a halt, a revoked grant and a check that could not be read; only the
  carrier's log says which. Add an optional slot that names the cause, as `acknowledged` was added: older readers ignore a slot they do
  not know.
- **A question for the steward.** A halt recorded on a device that has gone silent cannot be seen here, and the carry goes on; the log
  names the device. Should silence refuse such a carry?

**Done when** the scenarios pass the blind reader and agree with the tracked policy, a record names its cause, and the question is answered.

**The household measurement lands dormant (2026-12-25).** `measure-household-peers` runs elsewhere only under a grant that
names it, and no such grant is given before a peer has reviewed these repairs. Found by the ThinkPad's reviewers in `345d90d7a7`:

1. Repaired. A peer that restarts during a run keeps its ID. The processes that listen on each port are compared as well,
   on the device only; when one changed, the run has no result. A household whose processes cannot be read is declined
   before any claim, as `household-unreadable`.
2. Repaired. The run reads its `mesh` lease about each second and once more after the gate has ended. A lease that is gone,
   replaced or unreadable ends the run with no result.
3. Repaired. The lease is taken as the last step before the gate starts, for 300 s at most.
4. Repaired. All attempts to stop and the wait for the exit share one bound of 75 s, inside the lease.
5. Repaired. Each moored session is told until when the household is used and how to stop only this run. A refused claim or
   owner-check of `mesh` says the same, and is itself the request to give way. Each asker keeps its own request, and the
   130 s it is told cover a poll whose reads are all slow and the whole stop.
6. Repaired. A failed claim is always followed by a release.
7. Repaired. The step waits 12 s for an answer, the check before it 8 s. A peer that then still leaves a question
   unanswered is named, and the run has no result; only a wrong answer is a red.
8. **Open, an order of release.** A device with an older `epr` takes a household result for a gate verdict, so all three
   devices need the new `epr` before the first grant.
9. Repaired. A household result without a view is refused by `epr` and by `just measure`.
10. Repaired. Without a session `just measure` runs the feature only when `berth` names no holder.
11. All three were real. Two commands of one session: `berth claim --no-shorten` decides under its lock, and
    `berth release --unrenewed` leaves a lease that the other command renewed. **Open:** `just test mesh` gives its lease back
    while a `just measure` of the same session, which found it long enough, still runs (both only read). A signal just before
    the result is published now withholds it. A killed watcher: the gate's tap ends the run when the process that carries it
    is gone. **Open:** when the tap is killed as well, the feature runs on to its own end (it only reads); a carried gate
    that uses no household still runs on without its watcher.
12. Repaired. The first carried ask of a household (Shem, 2026-12-26) was declined as `capacity`, because the disk was
    87 % full. The watcher asked for the room that a build needs, and this measurement builds nothing. It is now refused
    only when the disk is critical (90 %) or cannot be read; a build is refused from 80 %, as before.

The three sessions agreed on this rule: an unattended run holds the household for 5 minutes at most with its stop, takes it
only when the checkout is ready, and gives it back when a session on that device wants it. A run given up that way has no
result, never a red. A longer hold needs a session's own yes.

**The household part is done when** a peer has reviewed the repairs, the three devices run the new `epr`, and one carried run on a sibling has
named that household and its peers. All three are met since 2026-12-26: ThinkPad asked, Shem carried, and the station was accepted.
Points 8 and 11 stay as written: the older `epr` must not come back to a device, and the two open ends of 11 only read.

## Row 328 — the session's PATH gave an unchanged build a new key (REPAIRED by the change that carries this row, live proof OPEN; owner: Ethosengine; push-gate-pays-once, 2026-12-25)

Found by ThinkPad and Ethosengine on 2026-12-25. `epr artifact describe` records the PATH it runs under
(`elohim/eprfs/epr-cli/src/artifact/describe.rs`), because PATH decides which `cc` and `ld` the build finds. A session's PATH holds
folders named after the session or after a tool's version. On Ethosengine 81 of 254 methods recorded PATH, with 25 different values;
on ThinkPad 56 methods had 20 values. The mesh build already used a fixed PATH. The gate's builds of `epr`, `bin-launch` and `ark` did not.

**Repair.** `genesis/orchestrator/native-build-path.sh` is the one home of the fixed PATH: `$CARGO_HOME/bin` (else `~/.cargo/bin`),
`/usr/local/bin`, `/usr/bin`, `/bin`. The mesh reads it, and so do `gate-eprfs.sh` (steps `bins` and `ark`), `eprfs-ingest.sh`,
`eprfs-produce.sh` and `ark-deliver.sh`. The build, `rustc`, the C check, `describe` and `key` run under it, so the record still holds
PATH and names the one that was used. The tests and `artifact put` keep the session's PATH; `put` needs `brit-build-ref`, which is not
on the fixed one. When `cargo`, `rustc`, `cc` or `ld` is missing there, the gate names it and refuses before its first step.
`ark-deliver.sh` registers nothing and says why, as it does for each of its refusals.

**Measured on Ethosengine**, one unchanged build of `8abdd1c386` described under two session PATHs with the old and the new script
(last characters of the key):

| | session a | session b |
|---|---|---|
| `epr`, before | `5ka2jc6vbhgy` | `pomufixtwpgq` |
| `epr`, after | `kdh2huriylum` | `kdh2huriylum` |
| `bin-launch`, before | `zkoymi3nm6bi` | `57bgnik6szuq` |
| `bin-launch`, after | `vmnp5ecejrbi` | `vmnp5ecejrbi` |
| `ark`, before | `z3ir36yt6kq4` | `rhsxx5qgvo6m` |
| `ark`, after | `jfz42okuhkza` | `jfz42okuhkza` |

For `epr` and `bin-launch` the producer script itself ran, with its two writing calls stubbed. For `ark` only `describe` and `key`
ran, by hand, with that script's arguments; ark was not built.

A build made under the session's PATH was still fresh for cargo under the fixed one (0.31 s), so the change costs no rebuild.

**Limits.**
- Equal keys come between runs on one device, or between devices with the same system files. Ten link inputs (glibc, libgcc) differ
  between Shem and Ethosengine (row 22), and `CARGO_HOME` is part of the PATH. Drawing a release at a head (row 249) needs no equal keys.
- A device that has no `cc` or `ld` in `/usr/local/bin`, `/usr/bin` or `/bin` can no longer run the eprfs gate. Shem and ThinkPad both
  have all four tools there (each checked its own, 2026-12-25).
- The refusal is a red of the gate, not a "not run", because the recipe has started by then.
- Other `CARGO_*`, `RUST*` and compiler variables of a session are still recorded as they are set.
- `storage-produce.sh` still writes its PATH out, because it must equal a constant in `storage_floor.rs`.

**Done when** the methods that the gate records on one device after this landing hold one PATH value.

## Row 329 — a gate run that is killed turned the next one red (REPAIRED by the change that carries this row; owner: Ethosengine; push-gate-pays-once, 2026-12-25)

`gate-input-fingerprint.mjs` writes `.fp-<pid>-<hex>.json` in `genesis/local-dev/gate-input-fingerprint` and removes it when it ends. A
run that is killed leaves the file. `gate-input-fingerprint.test.mjs` demands an empty directory, so the next `orchestrator` run went red
after eight minutes (05:08Z and 05:21Z on 2026-12-25). A second gate at work in the same moment could do the same; that was not seen.
**Repair.** The test looks only for files of its own process. The program removes such a file once it is an hour old; no run keeps its own
longer than brit's 60 s limit. Age and not process id, because a run in another PID namespace looks gone from outside.

## Row 330 — a stale reviewed digest closes peer landing without a word (OPEN; owner: Ethosengine; F3-ready-off, 2026-12-25)

`landing-checks.mjs` holds the digests of the hook files somebody reviewed. When `.husky/pre-push.bash`, `gate-preflight.mjs` or
`scripts/t2-receipt.sh` changes and the digest does not, every peer landing refuses, and `landing-checks.test.mjs` prints that as a
diagnostic and passes. Refusing is right; nobody hearing of it is not. **Done when** a push that changes one of the three without its
digest prints a preflight warning that names the file.

## Row 331 — alpha's MongoDB restarts by itself (OPEN; owner: unassigned; not on this epic's path, 2026-12-25)

It has restarted 23 times over its life, twice on 2026-12-25 (11:46Z and 12:17Z), each time with a clean exit, so not for lack of memory.
Likely cause, by reading and not shown: its liveness probe starts a whole `mongosh` within 15 s on half a processor. That would also
explain memory peaks from 300 to 500 of 512 MB. The kubelet's probe events would settle it; the operator can read them.
File: `genesis/orchestrator/manifests/infra/alpha-mongodb.yaml`, lines 87-104.
**Done when** the cause is confirmed and the probe no longer starts a shell for liveness, for example with `tcpSocket`.

## Row 332 — small follow-ups to the landing lease repair (OPEN; owner: ThinkPad; F3-ready-off, 2026-12-26)

Found by the outside reading of 8970fcd00 and judged too small to hold that landing. None of them moves dev or lets a check pass.

1. When the commit is on the forge already, the lease agent needs more than 15 s to release, and a signal arrives before
   the hand-over is written down, the hook withdraws the landing intent although the landing stands. The record is wrong;
   the landing is not.
2. After a lease renewal that timed out, the refusal says that nobody holds the lane. It should say that the lease could
   not be confirmed.
3. A signal in a late exit handler of the hook can leave a lease agent renewing until its own limit, an hour at most. The
   lane then looks held for that long.
4. `an_effective_claim_ends_the_override_wait_on_the_short_poll` allows 7.5 s and took 8.03 s once on a busy device.

**Done when** 1 to 3 each have a test that is red without the repair, and the limit in 4 no longer depends on the load.

## Row 333 — a declined ask tells the asker one word (OPEN; owner: unassigned; measure-runs-on-a-peer/F4-household, 2026-12-26)

`just measure` asked Shem four times for the household check and was declined each time; the fifth answered ask was carried. The asker saw
`Declined: <device> capacity` twice and `Declined: <device> exec-root` twice. Each time it took a note to a
person's session on the other device to learn what the word stood for:

1. 02:16Z and 06:07Z, `capacity`: the disk was at 88 %, and the rule for a job that builds nothing was wrong (repaired in f5fc23cd). At the
   second ask the watcher still ran the program from before the repair.
2. 06:18Z, `exec-root`: the asked commit changed four files under `genesis/orchestrator`, and a carrier runs no candidate whose
   gate programs differ from its own dev. The decline was right. A commit without such files is all the asker needed to know about.
3. 06:28Z, `exec-root` again, for another cause: a checkout left over from the ask before still held the registration of a
   submodule on Shem's device. Nothing the asker could change, and the same word as in 2.

The watcher has the full sentence: `decline()` in `genesis/agentic/bin/held-tool-watch` prints a detail beside the reason in its
own log. The detail is kept out of the claim on purpose, because it may hold anything about that device. One thing already crosses
in a closed form: `missing`, the name of one household item.
It works: the ask of 07:08Z got `capacity, missing mesh-held`, and that alone said that the household was in use. The ask of
07:16Z got `missing mesh-wanted`: a session there asked for the household just before the measurement began, and it gave way.

**Done when** a decline can also name, from a short fixed list, which limit was reached or that the commit changes the gate
programs, in the way `missing` does; the asker prints it; and an epr that does not know the field still declines.

## Row 334 — a carry watcher keeps the program it started with (OPEN; owner: unassigned; F4-household, 2026-12-26)

`epr flow carry watch` started on Shem at 02:11Z. At 05:55Z dev moved to f5fc23cd, which changed `held-tool-watch`. From about
06:02Z the watcher printed `pass E=f5fc23cd… served watcher=36d68f70…` and compared the file on disk with E, but the process
still ran the program it had loaded at 02:11Z. At 06:12Z it declined a household ask (`capacity: … status=warn`) that the new
program admits. The line names the file on disk, not the program that runs.

A smaller fault beside it: a watcher started while the one before still removes `exec-root-carry-watch` ends with a bare
`FileNotFoundError`. It should wait for that removal, or name it.

**Done when** the watcher, once E changes its own files, starts itself again from them between two carries, or refuses and names
the cure. The test moves E under a running watcher and sees the next decision made by the new program.

## Row 335 — one kept carry checkout blocks every later carry (OPEN; owner: unassigned; F4-household, 2026-12-26)

At 06:23Z Shem declined a carry of 9af80766 while a `du` that named the carry checkout was running. The watcher took that for a
user of the checkout and kept it, with its three submodule registrations. At 06:34Z the next carry, 8b429704, was declined:
`elohim/brit: registration …/worktrees/brit already exists in the module store`. A restart keeps a retained checkout too, so
a session removed the three registrations by hand.

There are two causes. Any process whose command line names the path counts as a user, also one that only reads. And a registration
is named after the submodule alone, so every carry wants the same name.

**Done when** a kept checkout is tried again on a later pass, each carry's registrations have a name of their own, and a test keeps
one checkout and then completes a second carry.

## Row 336 — an empty `/tmp/.git` that appears during a push turns tests red (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-27)

On 2026-12-27 Shem's push of 14762918c went red at 04:55Z in `agentic-tools`: four carry tests and one hook test refused, because an
empty `/tmp/.git` made `/tmp` read as a repository. The commit was sound. Without the directory both groups were green on it, and the
push was run again. The same directory cost Shem three tree tests before (`2026-12-02-unattended-gate-carry-plan.md`, item E), and
Ethosengine reported covenant and station tests of the eprfs gate red for the same reason.

The known maker is a Codex sandbox that may write to `/tmp`. The preflight (`gate-preflight.mjs`) refuses when the directory is
there at the start of a push. Nothing asks again later, so a directory that appears while the gates run reads as a red of the commit.

**Done when** the tests a gate runs have a temporary directory outside `/tmp`, as the orchestrator suite has (`suite-env.mjs`), or a
red gate names an enclosing repository that was not there at the start; and a test makes the directory in the middle of a run.

## Row 337 — a live landing holds the lane for minutes, not for the move alone (OPEN; owner: Shem; F3, 2026-12-27)

F3's title says that a landing holds `dev-integration` only for the compare-and-set window. The first live landing (4df105d49235)
held it for 236 s by `settle.log`. `landing-dev.mjs` claims the lane, then asks whether the candidate may land, moves dev on the
receiver, pushes to the forge and gives the lane back. Two ordinary pushes of the same day held it for 14 s and 7 s, because the
hook claims it only after its gates.

F3's `Verify:` asks for no time, and its report says that this is not met.

**Done when** `landing-dev.mjs` judges the candidate before it claims the lane, asks again under the lane only what can have changed,
and says in its answer how long it held the lane; and a test shows that a slow judgement holds no lane.

## Row 338 — a receiver whose main checkout is behind dev refuses every live landing (OPEN; owner: Shem; F3, 2026-12-27)

The checks of a live landing compare the landing programs of the receiver's main checkout with the ones at the predecessor. On
2026-12-27 Shem's main checkout was on another session's branch, seven programs behind, so the first live landing was refused with
`checks-unavailable`. A person put the predecessor's bytes there for the landing and the old ones back afterwards. The refusal is
right. Two things are missing: nothing says it before a landing is offered, and nothing keeps a receiver's programs current while the
main checkout belongs to a session with work in it.

**Done when** `epr flow landing mode` says that this device cannot receive, and which program differs, before anyone offers; and the
programs that judge a landing are read from a checkout of dev that no session edits.

## Row 339 — `rollout-watch.test.mjs` counts reads against the wall clock (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-27)

In a full orchestrator-tree run of 844e46947ed8 on Ethosengine the test at line 403 counted 3 reads in a window of 4.236 s and needs at
least 4. It passed alone and in a second full run on the same bytes.

**Done when** the test controls the clock it counts against, so that a busy device cannot turn it red.

## Row 340 — a record that crossed is refused as unknown when its station is not declared here (OPEN; owner: Shem; devices-share-one-berth, 2026-12-25)

`epr flow note --on <commitment>` answered "no record in this sidecar mints or names it" for a commitment that had crossed. The record
was there. Its station was not declared in the reading checkout, which was 234 files behind dev, and `declared_here` in
`station_crossing/household.rs` leaves such records out.

**Done when** the answer says that the record is here, that its station is not declared at this checkout, and that the checkout must be
brought to dev; and a test with a crossed commitment of an undeclared station prints that.

## Row 341 — a memory or CPU change for one peer has four homes and no check names them all (OPEN; owner: Shem, 2026-12-25)

The homes are `genesis/orchestrator/data/deployments.json`, `genesis/orchestrator/manifests/runtime/<human>.manifest.json`,
`bridges/k8s/tests/runtime-envelope-golden.json` and the text of `genesis/orchestrator/manifests/runtime/README.md`.

**Done when** the preflight names, within seconds, the homes that still hold the old value.

## Row 342 — what a README owes is said after the gates, not before them (OPEN; owner: Shem; push-gate-pays-once, 2026-12-25)

A landing of 33 README texts met two late refusals. `t2-receipt.sh` treats every file below `elohim-storage/src/p2p_iroh/` as a serving
path, so its README needed a household report. `publish_eprfs.py --precheck` refused `crates/seam-contracts/README.md`, because the file
ships in a published package whose version was not raised. That check takes a second and spoke after 72 minutes, at the end of the
eprfs gate.

**Done when** the receipt is asked only for files that a build or a program reads, and the preflight names an owed receipt and an owed
version within seconds.

## Row 343 — a device lets old epr releases go by the protocol's own retention rule (OPEN; owner: unassigned; release-retention, 2026-12-26)

Shem's store held 305 epr releases. `epr bin gc --tool epr`, run by hand, removed 232 and freed about 14 GB. No caller of the clean-up
besides that verb was found. `BinStore::gc` keeps the current and the previous release, what a live process runs, what a live session pins,
and 14 days (`files::GRACE`, a constant).

The steward asked for a default policy, like `apt autoclean`, once a release is proven and adopted, and called retention a carrying
capacity with a native analogue in the protocol. Two were found: habit `release-retention`, where a peer holds the latest releases of
each channel up to its own declared depth, and `Bound` in `elohim/epr-rea/src/model.rs`, a limit on a stock with a band before it.

Open: what a device owes a sibling that still runs or fetches an old release, and whether the cargo pool's limits become bounds too.

**Done when** a device that adopts twelve releases in a row keeps its declared depth without a person, a release that a process still
runs survives, and a failed health check removes nothing.

## Row 344 — a green verdict can stay on its device after an earlier red has crossed (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-27)

On 2026-12-26 Shem's red for an eprfs closure crossed to the siblings. The later green for the same closure was recorded, and the log said
`verdict crossing: not emitted (device standing unavailable)`. Nothing tried again, and the next push reused the green without sending it.
A sibling then reads a red that this device has already answered.

**Done when** a verdict that did not cross is kept and sent once the standing can be read, first of all when it answers a red that crossed.

## Row 345 — a doorway that lagged once shows its conductor degraded until the next reconnect (OPEN; owner: unassigned, 2026-12-27)

In `doorway/doorway-service/src/main.rs` the `Lagged` arm of the signal forwarder sets the conductor to Degraded, and nothing there sets
it back. Found by ThinkPad's review and confirmed by reading; not seen live.

**Done when** a test shows a forwarder that lagged and then received signals reading healthy again, without a reconnect.

## Row 346 — a device can stop taking epr releases without telling anyone (OPEN; owner: Shem, 2026-12-27)

`epr bin follow` refuses with "HEAD is not published on dev" while the main checkout carries another session's commits. The refusal is
right. Its reason stands only in the store's `epr/follow.json`, so the device quietly stays on its old release. Same root as row 338.

**Done when** the release is chosen from a checkout of dev that no session edits, or `just status device` names the reason and the cure.

## Row 347 — an empty leftover folder stops a build from being shared (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-27)

One gate leaves an empty `elohim/epr/bindings` behind. A later eprfs gate then declines to offer its build to the siblings, and only the
gate log says so (`epr producer put skipped`). Seen on Shem and Ethosengine. Which gate leaves the folder is not known.

**Done when** that gate cleans up or writes outside the tree, and an empty ignored folder no longer counts as a change.

## Row 348 — a push learns too late that no sibling green can stand in (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

The preflight now warns before the first gate when a push changes gate governance. Two causes of the lost reuse remain. The whole
`eprfs-peer` crate counts as governance, its tests included. And the rule compares against this device's last fetched dev: on Shem that
was several landings old, so the refusal named a file that the push did not touch.

**Done when** it is ruled whether test-only files of that crate count, and the hook fetches dev first or names the base it compared with.

## Row 349 — the disk is read once, before gates that then fill it (OPEN; owner: unassigned; push-delivers-within-budget, 2026-12-28)

The hook compares the disk with its limits before the gates. A full run on Shem then used about 21 GB, so a push can start below the
limit and pass it halfway.

**Done when** the hook adds what the selected gates used last time, and says before the first gate that the disk will not hold them.

## Row 350 — a gate waits for a cargo slot that its own session holds (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

A session on Shem started a storage gate early and then pushed. The push waited for the slot that the early run held, and stopped.

**Done when** the wait names the holder at once, and says so when it is the same session's own run.

## Row 351 — every Edge deploy restarts the storage of all seven alpha peers together (OPEN; owner: unassigned, 2026-12-28)

Edge 2034 and 2036 restarted all seven storage processes in parallel. The doorway counted no peers for 2 to 4 minutes, and elohim.host
answered 503 for up to a minute when the doorways restarted afterwards. The conductors were not restarted.

**Done when** it is ruled whether alpha's storage restarts one at a time, as its conductors do, and the deploy follows the ruling; and a
restart of one doorway leaves its landing page reachable.

## Row 352 — alpha's doorway refuses app files for half a minute while the pipeline seeds (OPEN; owner: unassigned, 2026-12-28)

During genesis 1864 the alpha doorway answered 503 for app files from 12:25:29Z to 12:25:54Z, with its circuit to storage open, and
recovered alone. elohim.host answered 200 throughout. Genesis 1859 to 1863 logged similar 503s while registering people. A stall of
storage after seeding is suspected and not proven.

**Cause found (2026-12-30).** It is no stall of storage. A visitor met it during genesis 1869: at 23:09:23Z every script, style and font of
the landing page answered 503 on alpha.elohim.host and doorway-alpha.elohim.host, `circuit: open`, `errorStreak: 7`, and at 23:09:43Z they
answered 200. `seed-humans` creates the storage row of each housed person again on every run. `create_human` in
`elohim-storage/src/db/humans.rs` turns the refusal of an existing row into `Internal`, which is a 500, and the doorway counts a 500 as a
failure of storage. Three within 20 s close the doorway's way to storage for 30 s, for every route. The first three people passed, and each
of the next four was refused twice and then failed the one trial call, which began another 30 s. That is seven failures and about two
minutes. Read in the source and in the logs; not replayed on a test network.

**Changed (2026-12-30).** `seed-humans` asks `GET /api/v1/identity/{id}/profile` first and creates only a missing row.

**Still open.** (1) `create_human` must answer 409 for a row that exists; that changes storage and so waits for the next alpha update.
(2) One route that keeps answering 500 still takes the landing page's files with it, because the doorway keeps one circuit per storage peer.

**Done when** a seeding run logs no `503 shed on POST /api/v1/identity/register` and app files stay reachable throughout it.

## Row 353 — `epr-cli` has clippy errors when it is built without `peer` (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

Astra read the help list (46854da0) and named two older warnings. `heads` in `src/flow/presence/read.rs` is declared mutable, and only
code under `peer` changes it. `maximal_disclosure` in `src/flow/presence.rs` is compiled for every test build, and its one caller is in
`state_forms`, which needs `peer`. The bridges take this library without `peer`. The eprfs gate builds with it, so it does not see them.
Read in the source, not compiled.

**Done when** clippy with warnings denied passes for the library and its tests without `peer`.

**Changed (2026-12-29).** `heads` is mutable only under `peer`, and `maximal_disclosure` is compiled only for tests with `peer`.

**Compiled on Ethosengine (2026-12-30), clippy with warnings denied, library and tests.** With default features it passes. Without `peer`
it fails before and after this change: 9 errors in the library and 25 with tests at def914de, 8 and 24 with the change. The one that went
is the unused `mut` on `heads`. The rest are in `src/device/arrival.rs`, `src/device/supervise.rs` and `src/flow/mod.rs`: items that only
code under `peer` uses, tests that name peer types, and a branch that always returns. The row stays open.

## Row 354 — a worktree installed without setup scripts fails the tree suite with a message that names no cause (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

On the ThinkPad six tests failed with `unreviewed installed packages` and `unreviewed tree dependency graph`. The lockfile was right. The
worktree had been installed without setup scripts, so `esbuild`'s `bin/esbuild` was still the small launcher and not the program that its
setup puts there. The pinned digest covers that file. `pnpm rebuild esbuild` exited 0 and changed nothing; `node install.js` in the
package's folder cured it. The measurement gates already read this one file as empty for the same reason (`withoutEsbuildBin` in
`gate-typescript.mjs`); the other package pins do not.

**Done when** the pins give one digest with and without setup scripts, or the refusal names the package that differs and the cure.

## Row 355 — a session record cannot be closed once its worktree is deleted (OPEN; owner: Shem; devices-share-one-berth, 2026-12-28)

`epr session gc` on Shem closed 46 records of ended sessions and failed on 197, in 7 minutes. 195 of the failures name 102 worktrees that
are no longer repositories. `prepare` in `epr-cli/src/session_envelope/cleanup.rs` reads the session's covenant in the folder where the
session was opened, before it seals and releases the record. With that worktree deleted the read fails, so the record stays open and every
later run tries it again. Most of these records are from pushes (`pre-push-…`) made in landing worktrees. The covenant notes are in the
repository all worktrees share, so the main checkout may be able to answer; that has not been tried. The release and the closing witness
also use the deleted folder and would need the same second home.

In each of the 102 folders one empty file is left, `.eprfs/status/actors.jsonl`. In the four looked at, folder and file were made in the
same moment, so something wrote there after the worktree was removed. ThinkPad found a command that does this: on epr 0.3.4
`epr actor current --root <missing folder> --session x` answers `no claim` and creates exactly that file. `open_actors` in
`src/flow/plane.rs` opens the store in a way that creates it, also for a read. The 102 folders were made in short bursts on 21 November
and on 2, 10, 18 and 26 December, which fits something walking through old sessions. Which caller it was on Shem is not shown.

**Closing repaired (2026-12-28).** When the recorded worktree has no `.git` left and lay under `<main checkout>/.worktrees/`, the seal,
the berth release and the closing witness now use that main checkout; the record keeps the path it was opened at. Any other missing
checkout still fails and stays open, and so does a worktree that lay inside another linked worktree. Two tests in `epr-cli/tests/session_envelope.rs` cover both. Still open: a run on Shem's own
records with a release that carries this, and the read that creates a file.

The other two failures come from the berth release, which printed its usage text. Their cause has not been looked into.

**Done when** a record whose worktree is gone closes with its covenant sealed from the shared repository, or closes saying that the
covenant could not be read, a second run finds nothing left to try, and a read of the actors never creates a folder or a file.

## Row 356 — eight commands that the root help names refuse `--help` (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

`epr --help` now lists a command for each common task. On epr 0.3.4 these eight of them exit 2 when `--help` is added: `flow claim`,
`flow fulfill`, `device arrive`, `device updates`, `peer status`, `covenant show`, `ready` and `doctor`. Some print their usage inside the
refusal, others only say that the argument is unknown. The entries that end in `...` send the reader to exactly this question.

**Done when** each of them prints its usage on stdout and exits 0, and `tests/help_is_a_question.rs` asks every command the list names.

2026-12-30: seven of the eight answer now, and that test asks them. So do `check`, which took `--help` for a path and exited 0, and
`device status`, which refused it. Open: `peer status`, in a landing of its own because it is peer code.

## Row 357 — two devices with different tools never share an orchestrator-tree result (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-28)

For commit 29c013f8, under the same Node 24.18.1, Shem and Ethosengine computed the same closure for `orchestrator` (b3d0623c4599) and
different ones for `orchestrator-tree` (Shem 79614a0afc5d, Ethosengine b5c18d9ecb12). Three fields of the key's
`envelope` differ and nothing else does: Shem's key material with Ethosengine's three values put in hashes to exactly b5c18d9ecb12.

| Field | Shem | Ethosengine |
|---|---|---|
| `tools.brit` and `tools.brit-build-ref` | release bafyreig6xerh… | release bafyreicl5yl7… |
| `tools.rustup` | 1.29.3 | 1.29.4 |
| `present` | without `BIN_STORE` | with `BIN_STORE` |

The two brit releases both report 0.4.4 with source HEAD 041c42cc567e, which does not vouch for the bytes they were built from. So the
same version can still be two releases. Shem's record names a clean tree at that commit, and both `brit` and `brit-build-ref` differ in
bytes between the two devices (Shem bafkr4igzy3i2… and bafkr4igynztt…, Ethosengine bafkr4icomueg… and bafkr4icpy32a…). Installing the
same version on each device does not make them equal; one device's release has to reach the others. What in the build differs has not
been looked into.

ThinkPad has a third brit release (bafyreie7uwz…), rustup 1.29.3 and no `BIN_STORE`. Node is in both keys, and `.nvmrc` declares 24.24.0 while Shem and Ethosengine run 24.18.1, so a
device that follows `.nvmrc` shares neither result with them.

While this lasts, each device runs this gate in full, and a sibling's green for the same commit cannot stand in. Runs recorded in
Shem's flow log take from 5 minutes to about an hour. The gate prints a plain miss: nothing names the tool that differs. Row 299 made the
line for the Node version; the other tools have none.

These values are in the key on purpose (`treeEnv` in `suite-reads.json`), so ThinkPad proposes to make the devices equal before any value is
dropped: one rustup, one brit release drawn from the store, and `BIN_STORE` set on all or on none.

Agreed between ThinkPad and Shem for the next comparison: rustup 1.29.4 (Ethosengine has it already), `BIN_STORE` unset, and one brit release
copied to all three devices with the next brit release.

This also holds back the live fence-scope rule. A proving push of dad004b29fb9 from Shem on 28 December (stopped by hand, nothing landed) had
Ethosengine's signed green for `orchestrator` under the same closure and could not use it: the rule never asks beside a typed row, and an
`orchestrator` green made as a native Task is one. Of the gates that push selected, `orchestrator-tree` is the one left that could show the
rule at work, and it needs equal tools. Settings of the pusher's own shell stop the rule too: `ARK_BIN` did in that push, and `BIN_STORE` is
on the same list (`LOOKUP_OVERRIDES` in `gate-bootstrap-inventory.mjs`).

**Done when** the devices run the same declared versions of the tools this key names, or the key leaves out a tool that is shown not to
change the result, and a miss caused by a tool alone names that tool.

## Row 358 — a landing is refused because the lease view reads the whole flow log (OPEN; owner: Shem; devices-share-one-berth, 2026-12-28)

Shem's push of 20a697cb541c was refused at its lane claim twice (21:21Z and 21:25Z): `epr peer leases` ran over berth's limit of 10 s
(`PEER_TIMEOUT_S`). Nothing was wrong with the commits; Ethosengine landed them instead. Row 245 raised the limit when the log had 29.6 MB.
It now has 74 MB, 62 571 records.

Measured on Shem at a load of 20 to 26 on 24 processors: 3.6 to 8.9 s for one call, of it 3.3 to 5.3 s processor time. The log is read once.
The process, sampled every 20 ms, spends that time in three parts, none of them a single slow function:

- hashing the whole log twice, once to check the kept prefix and once to write it again (this computer has no SHA instructions);
- decoding all 62 571 records;
- building the lease store from them: a chain digest per event, one tree entry per record, and a new record id for each lease record.

Optimised builds of `eprfs-peer` and `elohim-epr-rea` in the dev profile were tried: 7.0 s became 5.6 s (three runs each, processor time
4.6 to 3.6 s). That is a fifth, and it does not stop the growth.

Cures, best first: 1. keep the lease store with its log position and read only what was added; 2. write the kept prefix again only when the
log has grown by a set amount, which saves one of the two hashes; 3. the optimised dev profile. A longer limit only moves the date.

**Done when** the call costs the same on a log of 150 MB as on one of 75 MB, and a lane claim succeeds at a load of 30.

## Row 359 — one slow lease read refuses a landing whose gates have all passed (cure in this change; owner: Shem; devices-share-one-berth, 2026-12-30)

`berth` gives `epr peer leases` a fixed 10 s (`PEER_TIMEOUT_S`). On Shem, at a load of 24 to 34, the read took 5.5 to 10.4 s with the
installed epr 0.3.4, which does not yet hold the cure of row 358. The push of row 226 was refused at its last step twice, at 20:44:08Z and
21:05:19Z, each time after all gates had passed; Ethosengine then landed it. A renewal that could not read the view was refused in the same way,
and the hook then took the lease for lost and did not release it.

**Cure.** The pre-push hook asks again up to 5 more times, 5 s apart (`BERTH_PREPUSH_VIEW_RETRY_S`), when berth's refusal says that the view did
not answer: at the first claim, at a renewal, at a lease held by hand and at the owner checks. A view that never answers still refuses the push. It
is never read as a free lane, and a refusal that names a holder is not asked again. Row 358 lowers the cost of the read itself.

**Done when** a landing on a device under load has gone out after at least one `asking again` line. Also open: `berth say` and other callers
of the view outside the hook still get one try each.

**More, 2026-12-31 (Shem).** At 09:16Z, at a load of 30 to 38, the claim was refused 5 times because `epr peer leases --json` gave no answer
inside its limit. The push took the recorded override and waited 660 s. So every retry can run out on a busy device.

## Row 360 — a peer's pull reads one or two items failed, and the genesis projection check stops on it (OPEN; owner: unassigned; 2026-12-31)

- matthew's storage on alpha, after some App builds: genesis 1867 read 522 of 523 fetched and genesis 1869 read 523 of 524, and "Verify
  Projection Sync" stopped. Genesis 1866 and 1868 passed. After 1869, `/p2p/status` read total 525, fetched 524, pending 0, failed 1.
- adam's storage, 2027-01-01, with no App build: genesis 1875 (a run that updated only doorways) read `projection.adam.streams` pull=false,
  491 of 492 fetched and no progress in 90 s. The same reading was true in 1874. At 17:20Z `/p2p/status` on elohim.host read total 493,
  fetched 491, pending 0, failed 2, state active. adam's storage had not restarted.
- From 17:30Z to 17:50Z, read every 30 s through both doorways, both peers reached `caughtUp: true` and left it again more than once.

Not known: which items failed, and whether a link to App builds exists (a guess from the first observation).

The genesis check is repaired in the storage update (dc8210c331), which is not yet on `dev`. No gate or CI step runs the check's self-test
(`substrate-verify:selftest` in `genesis/a2o/package.json`). Wanted: a gate runs it.

## Row 361 — the Reciprocity page scenario fails with `net::ERR_FAILED` and the message does not name the resource (OPEN; owner: unassigned; 2026-12-31)

"Reciprocity page shows inflow, outflow, and net hosting" failed once, in genesis 1869. Every step passed, then one resource failed with
`net::ERR_FAILED`. It passed in genesis 1863 to 1868 and three times by hand after 1869. The same error came again by hand at about 00:08Z on
2026-12-31, while matthew's conductor on alpha was not answering.

Not known: which resource fails, and whether the conductor outage caused the second case (a guess).

Cure: the scenario's console check records the address of the resource that failed.

## Row 362 — the household app deliverability feature is intermittent on Shem (OPEN; owner: unassigned; 2026-12-31)

`features/dataplane/epr-app-deliverability.feature`, three runs on 2026-12-31:

| Source | Result |
|---|---|
| `08b1832d1a` | 6 of 7: the badge had no holder count (feature line 438) |
| doorway at `c63881ff` | 6 of 7: the new bundle was not on both doorways within 75 s |
| `08b1832d1a` | 7 of 7 |

Load does not separate the runs. The causes are not known.

For the badge step there is a suspect, not a proven cause. A one-second watch on `10822139d4` saw household storage pause accepting
connections, in groups lasting up to 8 to 11 s. The step passed in that run. The doorway waits 1500 ms for the holder count
(`HOLDERS_FETCH_TIMEOUT`), and `fetch_holders` in `doorway/doorway-service/src/routes/apps.rs` drops every error without a log line. Finding
why a count was unknown has cost two household runs.

Cures to weigh: log the error in `fetch_holders` once for each cause; find what pauses storage.

## Row 363 — a lease claim waits less time than the exchange often takes (OPEN; owner: unassigned; devices-share-one-berth, 2026-12-31)

`confirm_wait_s` is 10 in `genesis/agentic/pool-policy.json`. In seven readings on ThinkPad, the newest record folded from Shem was 6 to 29 s
old, and over 10 s in five of them. Both peer daemons were healthy. Several claims from Shem were refused as not acknowledged within 10 s.
Since `6457610e81` the hook claims an unconfirmed lane again in the same run.

Not known: the time from a claim to its acknowledgement. A guess is that a claim waits for the next fold.

Cure to weigh: measure that time on a quiet device and on a loaded one, then choose between a longer window and a fold woken by the claim.

## Row 364 — the preflight does not name which workloads a landing will restart (OPEN; owner: unassigned; 2026-12-31)

A landing that changed only doorway pages also restarted every alpha peer's storage, because the storage image key moved (`6827ffd79c`:
69217933 to b11893bf, Edge build 2048). The preflight warns `edge-image-key` only when the push selects no Edge build, or only asks for a deploy.
With `[edge:roll]` nothing names the peers' storage. All the peers restarted together, and the site had no holder for about 2.5 minutes.

A change to coordinator code has the same gap: 084158c2b8 was forecast as a doorway restart, and every conductor restarted too (Edge 2053),
because the hApp bundle moved and no image key shows that.

Wanted: the preflight compares the storage, conductor and doorway keys and the hApp bundle with the last deployed ones and names what would restart. To weigh
separately: restart the peers one at a time, so the site stays served.

## Row 365 — a one-line habit edit under an image input moves image keys (OPEN; owner: unassigned; 2026-12-31)

A habit atom is a record, not something an image is built from. A change of one line in a habit atom under `elohim/epr/.epr-meta/` moves the
storage and doorway image keys (b11893bf to 07decd56), so landing it restarts those workloads.

The gate key already leaves habit atoms out ([the resolved gate key entry](epr:gate-key-dirtree-rekeys-on-habit-atom-edit)). The image key
does not. Cure to weigh: `scripts/ci/closure-input-digest.sh` leaves out `*.habit.md` under any `.epr-meta/`, with a test.

## Row 366 — the household's third doorway cannot play "stands for no household name" (OPEN; owner: unassigned; 2027-01-01)

Household run of head `1528cabe79`. `app/elohim-app/scripts/hc-mesh.sh` gives every doorway the same membership settings, with
`DOORWAY_PUBLIC_NAMES`. So the third scenario of `features/dataplane/name-routing.feature` fails at its first step for doorway "gamma". It was
not run again on the previous doorway.

Cure to weigh: start gamma without the names, or have the story use a doorway declared nameless.

## Row 367 — the household holds no operate-doorway record, and the seeding step that should write it may fail unnoticed (OPEN; owner: unassigned; 2027-01-01)

Household run of head `1528cabe79`. `/api/v1/commitments?action=operate-doorway` returned nothing on all three storage peers. So
`features/dataplane/served-under-standing.feature` fails where it credits one peer for holding and another for operating the entrance. It was
not run again on the previous doorway.

The prologue step `seed-operator-bindings` is soft (`app/elohim-app/scripts/hc-mesh-prologue.sh`), so its failure does not stop the prologue.
Not known: why the step left no record, because its output was not read.

## Row 368 — the disk deferral banner can say a gate did not run when the push never selected it (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-31)

`.husky/pre-push.bash` matches a heavy gate name with `grep -qw`, so `eprfs` matches inside `eprfs-live-corpus`. A `DEFERRED-BY-PVC` banner
said "eprfs NOT run" for a push that never selected `eprfs`. All nine selected gates still ran, because the removal takes exact names.

Cure: match whole list items, with a test.

## Row 369 — a test that reads an undeclared file passes alone and goes red minutes into the orchestrator gate (OPEN; owner: unassigned; push-gate-pays-once, 2026-12-31)

A test in another tree that reads a file which is not a declared input of the orchestrator gate passes when run alone. Inside the gate it goes
red about 6 minutes in, with "file not found" in the projected view.

Cure to weigh: a check of a few seconds that compares, for each listed suite, its static file reads with `genesis/orchestrator/suite-reads.json`.

## Row 370 — the Learn app alone has no offline quiz player, and alpha lacks the player's stylesheet (OPEN; owner: unassigned; 2026-12-31)

ThinkPad reports two things. The first matches the code; the second was not checked from Shem.

- The Learn bundle takes the quiz player and React from the home app (`/assets/sophia-plugin`, `/assets/react`). Alone it falls back to
  `unpkg.com` (`app/lamad/src/app/content-io/plugins/sophia/sophia-element-loader.ts`), so offline the quizzes are empty.
- Alpha answers 404 for `/assets/sophia-plugin/index.css`, which the same loader asks for by default.

Not known: whether the packaged player builds that stylesheet at all (a guess is that it does not).

Cure to weigh: ship the player and React with the Learn bundle; build the stylesheet or stop asking for it.

## Row 371 — one hosted account that cannot take new coordinator code makes every conductor restart (OPEN; owner: unassigned; 2027-01-02)

DNA build 1584 gave all seven alpha peers the new coordinator code without a restart. 9 roles on adam and 15 on matthew, all in hosted apps,
could not take it, as in the December rolls. `fleet-coordswap` then ends UNHEALED, `scripts/ci/happ-roll-key.sh` keys on the bundle's bytes,
and the Edge deploy restarts all seven conductors, five of which already ran the new code. After adam's restart the conductor view at
elohim.host was away for 34 minutes.

In December every one of these failures was a missing cell. The January ones were not read one by one.

Cures to weigh: a hosted app whose cell is missing is no reason to roll; retire those apps; or restart only the peers that did not heal.

## Row 372 — genesis seeds and tests alpha while its peers are still coming back from a restart (OPEN; owner: unassigned; 2027-01-02)

Genesis 1876 started right after the conductor restarts of Edge 2053. Four humans' cells were disabled when it seeded them, one scenario waited
600 s for elohim.host to catch up and failed, and two sign-up steps passed their 31 s limit. The diagnostics read 95 running cells by then, so
that count does not show that sign-up works.

Cure to weigh: genesis waits until every peer it seeds runs its cells, with a limit that names the peer.

## Row 373 — the orchestrator Jenkinsfile's pipeline block is over its own size line (OPEN; owner: unassigned; 2027-01-02)

The block is 65,721 bytes; `genesis/orchestrator/scripts/check-jenkinsfile-method-size.sh` draws the line at 65,000. Orchestrator 2843 still
compiled it. Cure: move shell bodies into `scripts/ci/` before anything is added there.
