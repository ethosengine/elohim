---
epr-habit-version: 1
id: device-answers-to-one-limit
invariant: >
  A device senses one governing limit per resource, from its own cgroup chain upward and never
  from the filesystem root, and marks what it cannot see as unknown. Its steward declares a share
  of that limit, which is all the device offers to carried work. A run is admitted by its
  requests against that share, before it starts, and a refusal names the owner of the limit it
  honoured. The device states the tier that enforces the bound (Enforced, Delegated, Bounded or
  None), and a run that exceeds its bound is stopped and the stop is witnessed naming the runner
  and its steward. A device with no declared share offers nothing to carried work and still runs
  its own.
status: unwired
active: false
first_move: >
  Slice S1 of the envelope-station sprint: the pure limit chain in elohim/ark/core/src/limits.rs
  and its one reader in elohim/eprfs/device-runtime, tested over fixture cgroup trees. Only then
  declare checks: `just gate elohim-ark`, `just gate eprfs`, and the a2o tag
  @concern:device-answers-to-one-limit on
  genesis/a2o/features/devflow/device-answers-to-one-limit.feature (already scaffolded @wip).
refs:
  - genesis/a2o/features/devflow/device-answers-to-one-limit.feature
  - genesis/docs/superpowers/plans/2026-12-02-unattended-gate-carry-plan.md
  - genesis/docs/superpowers/specs/2026-09-02-compute-envelope-tevah-design.md
  - genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md
retire-when: >
  when the limit chain, the declared share, the admission answer and the effective tier are all
  read from one implementation by the orchestrator gate Task, a carried gate and a Jenkins pod,
  the a2o scenario runs against a real device in a required gate, and ram-guard and io-guard no
  longer decide admission
---
DELTA 2026-12-12: Declared, unwired. No runnable check exists yet: nothing senses the limit chain, `EffectiveTier` is fixed at `None`, and the share and availability are undeclared. The envelope-station sprint (S0 to S4) has opened; slice S1 (the sensed chain) is the first check and moves this to red. The a2o scenario is written and carries `@wip` until its steps are wired; `checks:` stay undeclared until S1 gives a check that can run (see `first_move`).

DELTA 2026-12-12 (still unwired; parked topic `topic/envelope-device-limits` on dev c4f4c241c, unlanded): the sensed limit chain (`elohim/ark/core/src/limits.rs`, read once in `elohim/eprfs/device-runtime/src/limits.rs`), the declared share and availability (`epr device offer`, `elohim/ark/core/src/share.rs`), the admission answer (`elohim/ark/core/src/admission.rs`, `epr device admit`) and the cooperative cgroup bounding driver (`elohim/ark/core/src/enforce.rs`, `elohim/ark/supervisor/src/enforce.rs`) exist on that topic with their unit and fixture-cgroup tests, and the driver had a measured run under a delegated systemd user scope on a bare-metal device. The running supervisor does not yet construct the driver, no `checks:` are declared, and nothing of it is on dev.

DELTA 2026-12-12 (still unwired; same parked topic, unlanded): for the orchestrator gate's Task, `ark task run` now prints in shadow (`GATE_ADMIT=shadow`, the gate's default) one stderr line saying what `ark_core::admission` would answer it as the steward's own work, read through the one limit reader; it decides nothing (exit, stdout and status records match `off` on the scripted and native paths), and no `checks:` are declared.

DELTA 2026-12-12 (still unwired; same parked topic, unlanded): `ark run` now supervises with the bounding driver under the berth's lock (`elohim/ark/cli/src/main.rs`; `ARK_ENFORCEMENT=off` declines it and is recorded per child as `DeclinedByOperator`), and `epr device supervise` starts ark in a delegated systemd user scope where a user manager answers (`EPR_ARK_SCOPE=off`, or no manager, starts it plainly with one line saying why). Real runs on this Thinkpad: in the scope a child over its 64 MiB quota was killed at tier Enforced with a witness carrying `memory_peak`, one under its quota exited 0 at Enforced, and an unbounded child ran untouched; outside a scope the same children ran at Bounded by the data rlimit. The device manifest declares no bound, so the peer daemon still runs at tier None.

DELTA 2026-12-13 (still unwired; same parked topic, unlanded): `epr device supervise` takes ark's scope only where it cannot shorten ark's life (this user lingers, or supervise already runs under `user@<uid>.service`), takes `systemd-run` from fixed paths only, and records a pid only once `/proc/<pid>/exe` is the ark binary it was given; ark's switches are the arguments `--no-enforcement` and `--no-scope` of one start, never environment, never a manifest declaration, and not carried by a restart epr makes itself (a real `epr bin follow` landing dropped an earlier decline and said so). ark strips `ARK_ENFORCEMENT` from every child; a bounding SIGKILL reaches the child's group without a leaf; a declared cpu share can only lower a child's weight. A real logout was not exercised; the device manifest still declares no bound, and no `checks:` are declared.

DELTA 2026-12-13 (still unwired; topic `topic/envelope-device-limits-on-dev-20261213`, unlanded): a second review round on `epr device supervise`. A child of the running ark is refused `--no-enforcement`, `--no-scope` and a start with ARK_BIN (one line naming the ark pid; a guard, not a security boundary), and ark carries no ARK_BIN to its children; a recorded pid is signalled only when it is proven to be this data root's ark; the scope is decided (and probed by systemd-run itself) before any ark is stopped, reaches the user manager by /run/user/<uid>, and a start records whether it is scoped; a non-ELF ARK_BIN, a zombie and an unreadable passport are refused. Real runs on a scratch device: a scoped start in its own `.scope` with `--status` printing `scoped: yes`, a declared child running `device supervise --no-enforcement` refused naming ark's pid, a `--stop` against a sleep's pid refused with nothing signalled, a `--no-scope` start with no systemd-run executed, a wrapper ARK_BIN refused before any spawn. The device manifest still declares no bound, and no `checks:` are declared.

DELTA 2026-12-13 (still unwired; same topic, unlanded): a third review round. A restart asked from under ark is carried by a transient user unit with only the named variables, or refused before the stop (a real carry brought up a new scoped ark); an unreadable passport is judged before any stop and never costs the device its ark (an unknown tier or confinement reads lowest); a record carries the executable ark started as, and `--data-root` is absolute at parse; a landing restart from a child ignores ARK_BIN and says so; a stop where pidfd_open is ENOSYS or EPERM signals by pid after the same proofs; ark's scope is the innermost `.scope`; a pid that became neither systemd-run nor ark waits STOP_MARGIN. Recorded, not built: ark's environment and binary are its restarter's and unverified against the bin store; passport.json is child-writable; a stored tier is trusted beside an unknown Applied; a child's `--data-root <other> --no-enforcement`, `setsid -f`, double fork, `systemd-run --user` or a cgroup move evade the guard; a neither-pid start is retried plainly; the caller's SYSTEMD_* reach systemd-run and each probe makes a transient unit; no test pins the probe before the stop; a carried restart rereads the device head; the arrival path carries no --root; the deferred worker's output is captured nowhere; after_landed's landing_ark call is pinned by a scratch run only. The device manifest still declares no bound, and no `checks:` are declared.

DELTA 2026-12-13 (still unwired; same topic, unlanded): a fourth review round. ark refuses a required tier this build does not know instead of meeting it. A restart is carried or refused only where ark's stop would reach its caller: a declared child, its process group, or a bounded leaf. A deferred worker and a bare supervise from an unscoped ark's holder restart in place. A carried unit acts only on the head its asker judged, and a child of ark may not name `--root`. The unit runs as `Type=exec` in a lingering manager under a 10 s deadline; a deleted or non-executable exe, or an unreadable own tick, is refused before the stop. Restart rows say `refused` and `carried`, and the unit writes its own final row. A real carried hand restart wrote none until the unit stopped counting its asker's `carried` row as its own. Real runs on a scratch device show each of these, a landing from a child with ARK_BIN carried with ARK_BIN ignored, and the deferred worker's output in restart-after.log. Recorded, not built: an unbounded child's own session is not counted as dying with ark (ark never signals it); no test discriminates the WNOWAIT-before-killpg order; after_landed's expect-head arm has no test of its own; an unreachable user manager is shown through the Host seam only. The device manifest still declares no bound, and no `checks:` are declared.
