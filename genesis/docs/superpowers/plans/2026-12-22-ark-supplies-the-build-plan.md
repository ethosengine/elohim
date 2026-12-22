---
title: "Ark supplies the build: every input cargo takes from the machine or the network is declared, held and checked"
id: ark-supplies-the-build-plan
status: active
class: architecture
date: 2026-12-22
steward: human:matthew
author: "Claude (session 5bc59f30, claude-opus-5-6, ThinkPad), at the steward's direction of 2026-12-22"
serves: [builds-take-nothing-ambient]
tags: [ark, toolchain, cargo, offline-build, build-closure]
cites:
  - "compute-envelope-tevah | Ark's own design; section 9 rules that the envelope never fetches. | sha256:1b27c183982571b6 | path: genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md"
  - "host-compatibility-foundation-design | Defines the build closure: the toolchain, sysroot and source a build names. | sha256:2a32d608fe72292c | path: genesis/docs/superpowers/specs/2026-11-10-host-compatibility-foundation-design.md"
  - "native-dev-plane-one-derivation-earned-reach-design | Holds ruling I5: no wrapper on the compile path. | sha256:0b02026af76a4c60 | path: genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md"
  - "native-dev-tooling-over-peers-plan | The CI/CD sprint this plan waits behind. | sha256:e7d578e86385833a | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "on-demand-source-and-shared-builds-plan | Supplies the source tree on demand; this plan supplies everything outside it. | sha256:29d07ab4abe954fb | path: genesis/docs/superpowers/plans/2026-12-06-on-demand-source-and-shared-builds-plan.md"
---

# Ark supplies the build

Ark is this project's compute envelope: the program that starts a job on a device, supervises it
and records what happened. Today a Rust build run by ark still takes its compiler from whatever
`rustup` finds, and its packages from the cargo cache or the public registry. This plan closes
that gap one input at a time.

## Where it came from

On 2026-12-22 a test on ThinkPad began downloading a Rust toolchain in the middle of a check. The
steward's direction, in his words:

- "the fact we had to fix something outside of our runtime indicates that we've got a runtime leak
  somewhere.. that probably has a deeper architectural fix that should apply"
- "can that artifact come from our peer artifact-store, and it's lifecycle managed"
- "why can't ark cover everything, maybe not everything YET.. but we should eventually provide the
  lowest level primitives we're getting from cargo"
- "formalize the ark plan, do anything there that's really worth doing right now"

## Finish line

Station Whole-build-from-home, in slice 4, is the proof of this. A person's second device, with no vendor reachable, gets the compiler and the packages from their
first device, runs one of this repository's Rust builds as an ark task, and the record names every
input by content. Take any one input away and the build refuses before it starts, and says what to
do.

## Three rules the stations keep

1. **The toolchain lasts, the job does not.** A toolchain stays on a device while any checkout
   there names it. A job's directory goes when the job ends.
2. **Acquiring is its own act.** A check, a gate, an editor and an ark job each read what is there
   and refuse if it is not. Only a person, or a declared arrival step, acquires.
3. **The vendor's own archives are kept unchanged.** `rustup` installs from a local directory of
   them, so nothing repacks a toolchain. Repacking with `epr artifact sysroot pack` was rejected:
   it is sized for a small system root and drops execute permissions.

**The one exception is the peer daemon.** The steward named it on 2026-12-22: the daemon needs tools
"to understand on what and where it's running", and "to know things to protect the integrity of the
ark". It reads the machine directly (kernel, memory, limits, processor, system libraries) and the ark
installed on it, because those facts cannot be supplied from inside. Three limits keep the exception
small. It reads and never fetches. What it reads decides whether work may run and is never an input to
a build. The facts stay on the device, and only their effect, yes or no, crosses to a peer. The
host-compatibility design already rules the reading of the machine, and `epr device supervise` already
compares the bytes of the programs ark runs. Nothing was found that compares ark's own bytes, or that
has the daemon decline carried work on the answer; Ark-observed, in slice 2, does both.

Ark's part starts when a task declares an input and ends when the job directory is removed. It
gains no download path, as its design already rules.

## Stations, in order of attack

A station is a named piece of work with its own proof, which an agent claims and another reviews. The
stations file, `elohim/ark/.epr-meta/builds-take-nothing-ambient.stations.md`, holds each
station's proof and its `After:` edges. These lines only refer to it.

### Slice 1: nothing downloads by surprise

- [ ] **Refuse** — a check that finds the pinned toolchain absent refuses and names the cure, and never lets rustup download it (serves builds-take-nothing-ambient)

The code is on branch `self/thinkpad-toolchain-leak` on the forge, with the finding it answers
(backlog `steward-device-arrival-open-items`, Row 133, delta of 2026-12-22). It lands before this plan.

### Slice 2: the compiler is ours to give

- [ ] **Pin-record** — one tracked record names the pinned toolchain's component archives by version, vendor URL, vendor sha256, size and payload CID (serves builds-take-nothing-ambient)
- [ ] **Offline-install** — one command installs the pinned toolchain from a directory of its archives with the vendor unreachable, and refuses a wrong or missing archive (serves builds-take-nothing-ambient)
- [ ] **Content-checked** — the installed toolchain is compared with its archives file by file, so an altered compiler is found and not only a missing one (serves builds-take-nothing-ambient)
- [ ] **Install-receipts** — each toolchain and component the project installs leaves a receipt, and nothing without a receipt, or in use by a live process, is ever replaced or removed (serves builds-take-nothing-ambient)
- [ ] **Compiler-story** — a story, written first, in which a person's new device gets its compiler from their other device while the vendor cannot be reached (serves builds-take-nothing-ambient)
- [ ] **Drawn-from-a-sibling** — a device draws the toolchain's archives from another of the person's devices by CID, and is then itself recorded as a holder (serves builds-take-nothing-ambient)
- [ ] **Reclaim** — an old toolchain is removed by an explicit command that gives a reason for each one kept or removed (serves builds-take-nothing-ambient)
- [ ] **Toolchain-declared** — a task declares its toolchain by content, and ark refuses the task before it starts when that toolchain is absent or fails its check (serves builds-take-nothing-ambient)
- [ ] **Ark-observed** — the peer daemon reads the machine and the ark it stands on directly, from one declared list, and takes no carried work while the ark on the device is not the release it expects (serves builds-take-nothing-ambient)
- [ ] **Compiler-on-ark** — one Rust gate runs as an ark task from its declared toolchain without rustup, and gives the same verdict as its normal run (serves builds-take-nothing-ambient)

Pin-record and Offline-install are worth having by themselves: 158,081,936 bytes per device for each
compiler change (the vendor's stated sizes for five components and the wasm32 library), and a device
can then be repaired offline. An adversarial review of the toolchain design, run on ThinkPad on
2026-12-22 and kept only in that session's own records, approved Refuse and these two and asked that
the rest wait until three things exist: a check of content
and not only presence, protection for a toolchain in use, and a record that a device which drew
the archives now holds them. The first two are stations of their own; the third is part of
Drawn-from-a-sibling.

### Slice 3: the packages are ours to give

- [ ] **Packages-held** — the package archives a `Cargo.lock` names are held in the device's store by content, and the artifact record stops listing `build-inputs.dependency-sources` as a gap (serves builds-take-nothing-ambient)
- [ ] **Packages-drawn** — a device draws the package archives one workspace needs from another of the person's devices, with the registry unreachable (serves builds-take-nothing-ambient)
- [ ] **Offline-build** — one workspace builds from held packages with the network refused (serves builds-take-nothing-ambient)
- [ ] **Scripts-named** — what build scripts and procedural macros read beyond their own package is listed, and an unlisted read is refused or recorded as a gap (serves builds-take-nothing-ambient)

The three gaps are already named in the code
(`elohim/eprfs/epr-cli/src/artifact/cargo_project.rs`): dependency sources, build scripts, and
compiler inputs that nothing attests. Each is reported today. None refuses a record, but
while any one is open the record's reach is held at `self`, so all three must close before a build can
be shared more widely. Closing them is the measure of this slice and the next. This slice does not wait for
slice 2.

### Slice 4: the whole build runs on ark

- [ ] **Build-on-ark** — one workspace's build runs as an ark task with its compiler and its packages declared, and ark's receipt binds them to the output bytes (serves builds-take-nothing-ambient)
- [ ] **Whole-build-from-home** — a person's second device builds one workspace with its compiler and packages drawn from their first device and no vendor reachable, and refuses before it starts when any one input is taken away (serves builds-take-nothing-ambient)
- [ ] **Cargo-front** — a `cargo` typed by a person, or started by an editor, is answered by an ark task with the same declared inputs, or says plainly that it ran outside one (serves builds-take-nothing-ambient)
- [ ] **Grain-ruling** — the steward rules, on measurements, whether compiled results may be shared one package at a time (serves builds-take-nothing-ambient)

Ruling I5 of the native development design says "No wrapper sits on the compile path": an old wrapper
failed to start in about 1.7% of compiles under load. Cargo-front stands in front of the whole `cargo`
command and not between cargo and rustc. Whether that fits I5 is asked of the steward below. Sharing compiled results one package at a time
would change that ruling, so it is a question for the steward and not a station to build.

## Work that belongs elsewhere

| Work | Its home | What this plan does with it |
|---|---|---|
| The sysroot, and one build family across two devices | `sprint-lands-each-closure-once/K6` | uses it. The host-compatibility plan (its K11 paragraph) and a comment in the code also give K6 the registry sources and the build-script inputs, while K6's own station text names neither. K6 has no claimant, so the split is put to the steward below |
| The tool manifest | the re-keying batch of `2026-12-02-unattended-gate-carry-plan.md` | that plan names it in one line and gives it no shape. Pin-record is its toolchain entry and not a second record: an entry in `tools` of `genesis/orchestrator/manifests/runtime/workspace-device.manifest.json`, agreed with the session on Shem on 2026-12-22. That file is not edited until Shem's ark entry has landed |
| How a toolchain is named by content in a devspace | lvi's `DevspaceSeed` (`elohim/lvi/docs/specs/2026-07-20-elohim-native-devspace-design.md`), which left it open | Pin-record's record is the candidate answer |
| Naming and sizing what a new device needs first | `workspace-device-arrival/X1` | Pin-record supplies the compiler's row |
| A new device's first `epr` | `workspace-device-arrival/Row-15` | not solved here, so Pin-record's command works without `epr` |
| Installing and updating ark itself | `runtime-upgrade-propagation/F5-ark` | waits for it: a carrier needs a new enough ark before it is offered a task that declares a toolchain. The updater that fetches a release is a separate act, outside ark: ark may start a release already on the device to try it, and never fetches or installs one |
| Admission of a variant inside `ark task run` | `measure-runs-on-a-peer/P2` | Compiler-on-ark waits for it: no further gate becomes a placed task before P2 |
| Source on demand, and builds reused between stewards | the six stations of `on-demand-source-and-shared-builds-plan` | not repeated. That plan supplies the source tree, this one everything outside it |
| The compiler of the three wasm gates | backlog Row 211 | waits for its manifest change |
| Moving `RUSTUP_HOME` to storage that survives a workspace restart | the tool manifest batch of `2026-12-02-unattended-gate-carry-plan.md` | on the workspace devices, comes before any claim that a toolchain lasts |

## What comes first

The CI/CD sprint comes first; this plan does not take one of the two active places. Refuse is done
now, because a check that can download is a fault in the push gate itself. Drawn-from-a-sibling, and
everything after it, waits for `sprint-lands-each-closure-once/F3-recovery` for a technical reason:
that sprint supplies the signed records, the settlement and the peer exchange it stands on. The other
stations wait only because the sprint has priority.

If a device has spare time before then, Pin-record and then Offline-install are the ones to take. They
need no `epr` release and no roll of the running fleet.

## Decisions that are the steward's

1. May the arrival step contact the vendor by itself when no other device holds the archives, or
   only when a person asks? Until ruled: only when a person asks.
2. May each device set `rustup set auto-install disable`, so that hand-typed commands and editors
   stop downloading too? Until ruled: not set.
3. How many old toolchains are kept? Until ruled: every one that a checkout names, plus the
   previous one.
4. Should a toolchain's content become part of a gate's key? Until ruled: no; the key keeps
   reading `rustc -vV`.
5. When may Toolchain-declared land? It changes a file that rebuilds and restarts the running fleet
   (an `[edge:roll]` tag in the commit). Until ruled: it is held for the next planned restart.
6. Does a front before the whole `cargo` command fit ruling I5? Until ruled: Cargo-front is not
   claimed.
7. Do Packages-held and Scripts-named take the registry sources and the build-script inputs, leaving
   K6 the sysroot and the two-device build family? Until ruled: neither is claimed. On yes, the
   host-compatibility plan's K11 paragraph and the code comment are corrected.
8. Grain-ruling, when its measurements exist.

## Journal

- 2026-12-22: plan, habit and stations declared. The habit (a declared behaviour with a runnable
  check) is `unwired`: nothing watches it until Refuse lands. Two reviews the same day found that no
  station moved packages between devices and that the last build step could pass with build-script
  inputs undeclared; Packages-drawn and Whole-build-from-home were added, and Pin-record and
  Compiler-on-ark were each split in two.
