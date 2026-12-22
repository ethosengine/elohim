---
epr-stations-version: 1
habit: builds-take-nothing-ambient
version: 1
---

- **Refuse** — a check that finds the pinned toolchain absent refuses and names the cure, and never lets rustup download it

  Verify: a commit through the real hook with an empty `RUSTUP_HOME` and a stub `rustup` first on `PATH` is refused; the cure is printed, the stub's marker is absent and `RUSTUP_HOME` is still empty. The gate key's compiler read refuses the same way. Each of the steward's three devices runs the probe once and its result is in the report, as is whether the ark task identity moved.

- **Pin-record** — one tracked record names the pinned toolchain's component archives by version, vendor URL, vendor sha256, size and payload CID

  After: Refuse

  Verify: the record also pins the vendor's channel manifest; the vendor's signatures were verified once when it was written, and the key is recorded. It is the source the existing copies of the version (`pool-policy.json` and `elohim/epr/rust-toolchain.toml`) are tested against, not a third copy, and its shape can also name `just`, whose archive and binary hashes are recorded today but checked by nothing. The report gives the size per device that `workspace-device-arrival/X1` asks for. The record is an entry in the `tools` of `genesis/orchestrator/manifests/runtime/workspace-device.manifest.json` with its own source kind, and no second record exists.

- **Offline-install** — one command installs the pinned toolchain from a directory of its archives with the vendor unreachable, and refuses a wrong or missing archive

  After: Pin-record

  Verify: with real vendor archives in a temporary `RUSTUP_HOME` on each of the three devices, the install succeeds with the network refused, and rustfmt, clippy, one compile-and-run and one wasm32 build pass. A changed byte and a missing archive are each refused without contacting the vendor. The command works on a device without `epr`, checking sha256.

- **Content-checked** — the installed toolchain is compared with its archives file by file, so an altered compiler is found and not only a missing one

  After: Offline-install

  Verify: with one byte of an installed `rustfmt` changed, the check names the file and refuses, where `rustup toolchain install` answers `unchanged`. The time of a full comparison is measured, and the report says which callers run it and which read only presence.

- **Install-receipts** — each toolchain and component the project installs leaves a receipt, and nothing without a receipt, or in use by a live process, is ever replaced or removed

  After: Offline-install

  Verify: repairing a damaged toolchain keeps the components a person added under the same version. A repair asked for while a process runs from that toolchain waits or refuses and says which process. A toolchain with no receipt is listed as a person's own and left alone.

- **Compiler-story** — a story, written first, in which a person's new device gets its compiler from their other device while the vendor cannot be reached

  Verify: a feature file under `genesis/a2o/features/devflow/` tagged `@concern:builds-take-nothing-ambient`, with a station for each refusal: no sibling, the sibling's daemon down, and wrong bytes. One considered fresh read returns no open correctness finding.

- **Drawn-from-a-sibling** — a device draws the toolchain's archives from another of the person's devices by CID, and is then itself recorded as a holder

  After: Content-checked, Compiler-story

  Verify: Compiler-story passes on two devices with the vendor unreachable, ending in one real gate. The record says `acquired`, never `built`. After the draw a third device can draw from the second with the first one stopped. The copies left on disk after a draw are counted. This stands on the signed records and the settlement of `sprint-lands-each-closure-once/F3-recovery`, so it is not begun before that station is accepted.

- **Reclaim** — an old toolchain is removed by an explicit command that gives a reason for each one kept or removed

  After: Install-receipts, Drawn-from-a-sibling

  Verify: with three versions present the dry run names a reason for each. A version named by any worktree on the device is kept, as is an archive held on no other device. A removed version reinstalls from archives. The command is not in `pool-lib.sh`, so no cargo gate is re-keyed.

- **Toolchain-declared** — a task declares its toolchain by content, and ark refuses the task before it starts when that toolchain is absent or fails its check

  After: Content-checked

  Verify: with the toolchain removed, and again with one byte of it changed, the task refuses before it starts, names the cure, and no connection is attempted. A task that declares none keeps its identity, shown by a test on its CID. An ark too old to read the field refuses such a task, so an old carrier is told apart before the task is offered; `runtime-upgrade-propagation/F5-ark` is what brings carriers up to date. The landing selects Edge, so it carries the steward's roll word.

- **Ark-observed** — the peer daemon reads the machine and the ark it stands on directly, from one declared list, and takes no carried work while the ark on the device is not the release it expects

  Verify: the ark a device expects is the landed `current` of `bin:ark` in its own store; ark is never on trial, so there is no second answer. One tracked list names every fact the daemon reads from the machine and every host program it starts to do so, and a test refuses a read that is not on it. With one byte of the installed ark changed, and again with an older ark running, the daemon says so, names the cure and declines carried work, while local work goes on. The answer comes from the daemon's own read of the file and of the running process, never from what ark reports about itself. No reading fetches anything, and no fact about the machine leaves the device. It reuses the comparison `epr device supervise` makes of the bytes of ark's children, and the host observation that `sprint-lands-each-closure-once/A1` and `measure-runs-on-a-peer/P1` own.

- **Compiler-on-ark** — one Rust gate runs as an ark task from its declared toolchain without rustup, and gives the same verdict as its normal run

  After: Toolchain-declared, Ark-observed

  Verify: `elohim-ark` is the first gate moved. It gives the same verdict as an ark task and as its normal run on two devices, with rustup absent from the task's `PATH`. This waits for `measure-runs-on-a-peer/P2`: an earlier recorded answer moves no further gate to placed tasks until P2 puts admission inside `ark task run`.

- **Packages-held** — the package archives a `Cargo.lock` names are held in the device's store by content, and the artifact record stops listing `build-inputs.dependency-sources` as a gap

  Verify: every registry package and every package drawn from a repository in one workspace's lock is held, and matches the lock's checksum or commit. `epr artifact describe` no longer names the gap for it, and names it again when one archive is removed. The steward has ruled whether this station or `sprint-lands-each-closure-once/K6` captures registry sources.

- **Packages-drawn** — a device draws the package archives one workspace needs from another of the person's devices, with the registry unreachable

  After: Packages-held, Drawn-from-a-sibling

  Verify: on two devices with the registry unreachable, the second starts with none of the packages and ends holding all of them, each matching the lock's checksum or commit. It is then recorded as a holder of each. With the first device stopped part-way, the draw stops and says what is missing.

- **Offline-build** — one workspace builds from held packages with the network refused

  After: Packages-held

  Verify: from an empty `CARGO_HOME`, inside an environment with no network route, the build and its tests pass. With one held package removed the build refuses before it compiles anything and names the package. The lock file is unchanged afterwards.

- **Scripts-named** — what build scripts and procedural macros read beyond their own package is listed, and an unlisted read is refused or recorded as a gap

  After: Offline-build

  Verify: the steward has ruled whether this station or `sprint-lands-each-closure-once/K6` closes this gap, because the host-compatibility plan gives it to K6. For one workspace, the reads seen while its build scripts run are compared with the declared list, and a script changed to read one undeclared file is caught. The artifact record then stops listing `build-inputs.build-scripts` for that workspace only.

- **Build-on-ark** — one workspace's build runs as an ark task with its compiler and its packages declared, and ark's receipt binds them to the output bytes

  After: Compiler-on-ark, Offline-build, Scripts-named

  Verify: the task's receipt names the toolchain, the package set and the output, and the artifact record stops listing `build-inputs.compiler-inputs-unattested` for that output. A second device runs the same task and the report says whether the bytes match and, if not, where they differ.

- **Whole-build-from-home** — a person's second device builds one workspace with its compiler and packages drawn from their first device and no vendor reachable, and refuses before it starts when any one input is taken away

  After: Build-on-ark, Packages-drawn, Drawn-from-a-sibling

  Verify: on two devices with no vendor and no registry reachable, the second starts with neither compiler nor packages and finishes the build as an ark task. The record names every input by content and carries no `build-inputs` gap. The compiler, one package and one declared build-script input are then removed in turn; each time the build refuses before it starts and names the cure.

- **Cargo-front** — a `cargo` typed by a person, or started by an editor, is answered by an ark task with the same declared inputs, or says plainly that it ran outside one

  After: Build-on-ark

  Verify: a hand-typed build, test and check, and one editor session, are served this way for a day of real use on one device. The added seconds on a no-change build are measured and are within a bound the person agreed to beforehand. Turning it off restores the plain command. Under parallel load no build fails because the front could not start, which is the fault ruling I5 records of the old wrapper. The steward has ruled that a front before the whole `cargo` command fits I5; it puts nothing between cargo and rustc.

- **Grain-ruling** — the steward rules, on measurements, whether compiled results may be shared one package at a time

  After: Build-on-ark

  Verify: the report gives, for one week of real builds, how much compile time whole-build sharing already saves and how much per-package sharing would add, and what replaces the rustc wrapper that failed under load and led to ruling I5. The ruling is recorded with `epr flow note --kind ruling`. If it is yes, the work gets its own station then; if no, this habit is complete without it.
