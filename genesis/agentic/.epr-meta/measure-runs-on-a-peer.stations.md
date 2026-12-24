---
epr-stations-version: 1
habit: measure-runs-on-a-peer
version: 5
---

- **F4** — carrying is the one offload path: a peer carries a job from a projected view, and `just measure` runs on that path

  Verify: a `basis: UnderGrant` record, and `NotCarried` when no carrier is present.

- **S1** — refine the four harvest stations (backlog 2026-10-22, spec rung H5) into `compute/measure-on-a-peer.feature`, `compute/peer-executed-stage.feature` and `compute/ci-runner-stewarded.feature`; the on-target station carries `@requires:owned-substrate` @requires:owned-substrate

  Verify: each scenario carries `@concern:measure-runs-on-a-peer`; one fresh blind reader returns READY with no correctness finding; round counts recorded.

- **P1** — a compatibility stage in `elohim/placement/core/src/eligibility.rs` between the gate stage and the capacity stage, with its own `IneligibleReason`; the provider evaluates the task's variant set against its own `Provides`, kept beside `DeviceFacts` and not serialized

  Verify: placement tests refuse an incompatible variant with the new reason and admit the compatible one; consent and gate ordering unchanged. The task's `Requires` or variant set is read from its commitment (`CommitmentDraft`), not from a side channel, so what was promised includes what the work needs to run.

- **P2** — the same admission inside `ark task run` (`elohim/ark/cli/src/task.rs`, the carried-here step) and beside the executor resolution in `genesis/agentic/compute/measure.sh`

  Verify: `MEASURE_DRY_RUN=1 just measure <feature> --on jessica` prints the admitted variant or the refusal before launch. A completed run's fulfilment (`FulfilmentDraft`) carries the admitted variant CID, the providing device and its steward, the admission verdict and the measured cost beside the commitment's expected budget; a run on the steward's own device records the same, settled in kind. A death after admission is joined to that fulfilment by F3's witness. The commitment and fulfilment are written as `elohim/epr-rea` flow events into the store `epr flow` reads, on the plane `RecordPlane` chooses, so `epr flow report` shows them beside the artifact store's `Produce` events; as of 2026-11-12 the placement drafts have no caller outside `elohim/placement/core` and reach no store.

- **2R** — **Review one carried gate for enrollment.** Deliver an independently reviewed focused plan naming the gate, its discovered input, actual worker mount capability, eager baseline, evidence authority and tested rollback procedure.

- **2D** — **Carry the enrolled gate through its normal invocation.** Prove cold and warm mounted runs on a peer under grant, eager parity, a lost mount, an absent carrier and rollback. Identify the mode that actually produced each verdict.

- **P1-refusal-crosses** — a provider's `Incompatible` refusal (the effect only, no axis detail) crosses to the other peers, so each drops that provider from its chosen set and re-ranks; today `elohim/placement/core/src/decide.rs` treats every peer host as admitting

  After: P1

  Verify: a placement test with two peers: the provider refuses a need as incompatible in its own pass, and the requester's next pass no longer shows that provider as chosen and pending. Required before any producer emits variant sets for a need that names no carrier.

- **F4-unattended** — a measurement is asked for, carried and used while no session on either device acts on it

  After: F4

  Verify: the steward's 2026-11-27 ruling, which asks a live session to acknowledge each carry, is answered first; then, under a live grant and with no session acting between the ask and the answer, one green measurement ends as `carried:` in the asker's log, and under an expired grant the same ask ends as `NotCarried` and the asker runs it itself

- **F4-household** — a measurement whose feature needs the household network is carried

  After: F4

  Verify: one feature that needs the household runs on the carrier's own household under a grant, its record names that household, and the asker uses the result while its own `mesh` lease stays free; a carrier without a running household declines before launch and names what is missing

- **F4-projected-view** — a carried measurement reads its inputs from a projected view and not from a checkout

  After: F4

  Verify: the record of a carried run names the view it read; a repository file the view leaves out cannot be read by the job; the same commit run from a checkout gives the same key and the same result
