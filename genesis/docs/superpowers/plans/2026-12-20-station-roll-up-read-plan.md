---
id: station-roll-up-read-plan
status: Active
serves: [agents-arrive-briefed]
cites: []
---

# Plan: the roll-up read for stations

The design is `genesis/docs/superpowers/specs/2026-12-20-station-roll-up-read-design.md`. Read its
sections 3, 4 and 10 before any station, and section 13 for what two reviews changed. The stations
are declared in `genesis/agentic/.epr-meta/agents-arrive-briefed.stations.md`; the lines below
refer to them and declare nothing.

## Why this work exists

On 2026-12-20 the steward asked where a 39-station plan stood. The answer took nine per-habit reads
and a hand parser, and ten stations that were delivered on another of his devices read as open
here. The work of a household was done; what was missing was a shared picture of it.

The target is that picture. A person or an agent arriving cold asks where a plan stands and can act
on the answer: what is done, which device holds what, what is open and why, and where this device's
picture differs from the household's. Attention then goes to the work and to each other, and not to
reconciling records by hand. The read being quick matters only because a slow answer is asked less
often and costs the attention it was meant to save; it is one clause of the finish line's check and
not the goal.

Three things were settled on the way, each by the steward's word, and each is recorded in the
design with its date:

- The network holds the root, not a device. A sibling's record names its store and the admitted
  devices that passed it, never a maker, and the household reading is the answer to where a plan
  stands.
- Both readings are held together. The difference between them says what this device has yet to
  receive. A sibling's record still changes no state, review or acceptance on this device.
- A household takes its members at their word. A sibling's recorded acceptance stands in the
  household reading as recorded, above a floor anyone can check; that this also costs less to
  compute is a result of the trust and not its purpose.

## Order of attack

- [ ] **Rollup-scope** — the station read takes a habit or a plan as its scope and prints every station that scope refers to, each with this device's own state (serves agents-arrive-briefed)

  Start here: this is the steward's question. Give the all-stations read `--sprint --on <habit atom | plan>`; a scope prints every station it refers to and lifts the inactive-habit skip. Keep `station-sprint@1` readable by `genesis/orchestrator/sprint.mjs`. It answers the question on one device even before anything is faster.

- [ ] **Presence-declared** — the brief presence read shows a sibling's record against the station it belongs to, and reads not declared here only for a station this device does not declare (serves agents-arrive-briefed)

  Small, and it is what an arriving agent sees first. The brief presence read passes an empty declaration set, so every sibling record reads not declared here.

- [ ] **Rollup-witnesses** — a sibling's record beside a station names the store it belongs to and every admitted device that serves it, and reads crossed, not bound when no serving device binds (serves agents-arrive-briefed)

  Who in the household vouches for a record. Expose beside `CrossedReading.device` the set of admitted devices that passed copies of a store, and the replayed state. Add no field to the crossing record and do not repurpose `device`.

- [ ] **Rollup-household** — the station read gives two readings side by side, what this device's own records hold and what the steward's admitted devices hold between them, and names the stations where the two differ (serves agents-arrive-briefed)

  The two readings side by side and the stations where they differ: the picture a household shares. A sibling's record changes no state, review or acceptance here. Needs a second device for its Verify.

- [ ] **Rollup-why** — each roll-up row carries the count and addresses of its station's open findings and rulings, from the one selection the fulfilment report uses (serves agents-arrive-briefed)

  What is open on a station and why, so an agent arrives knowing the reasons and not only the states. Extract the selection the fulfilment report already makes (`fulfill.rs:574-609`), share one closure index across rows, add ruling selection. If it filters the ledger itself it is a second read and will drift.

- [ ] **Rollup-view** — the Avodah progress view reads a plan's roll-up through the reconciliation reader it reads today, with the household reading beside the device's (serves agents-arrive-briefed)

  The same picture for a person who is not at a terminal. Decide whether the household reading travels as a separate reading or the Avodah view compares the device reading only (`work-progress.ts:71-72` compares the whole of a subject's readings today).

- [ ] **Plan-stands-answered** — a steward asks where a plan stands and gets every station, what this device holds, what the household holds and where the two differ, with what is open on each and why, in one read, and can act on it without reconciling records by hand (serves agents-arrive-briefed)

  The finish line: the two scenarios in `genesis/a2o/features/devflow/station-identity.feature` pass, and a session that did not do the work can answer from one read. The seconds are one clause of its check.

## Supporting work

These serve the read and set none of its order. A measurement on Shem found that half the
all-stations read is this device establishing again the evidence of its own commitments, and that
everything done with sibling records costs under 0.3 s. That finding says the household picture
is cheap to add; it is not why the picture is built.

- [ ] **Rollup-cost** — the seconds of the all-stations read and of the plan-level context read are attributed to their legs before any roll-up is built (serves agents-arrive-briefed)

  The timing switch is built on branch `feat/rollup-cost-profile` and three runs are in the design's section 10. What is owed is the landing of that branch and the shares as a delta in the habit atom.

- [ ] **Read-computes-once** — within one read, a judgment over the same records is computed once and the actor store is decoded once (serves agents-arrive-briefed)

  One read decodes the actor store 3,849 times and validates 152 records 608 times; compute each once and keep nothing after the read ends. Only the finish line's seconds clause waits on it.

- [ ] **Established-once** — a commitment's evidence is established when it is acted on and attested, and a read takes that attestation at its word while the records under it are unchanged (serves agents-arrive-briefed)

  An optimisation held as theory, and not on the path. Read section 10a and its review before starting; its key must be shown closed on two devices before any read relies on it.

## What is not in this plan

Records crossing in any new way, a review recorded against a commitment only a sibling holds,
anything above the household, and a consequence for a record that fails a challenge. The design
names each as a missing node or points to the design that owns it.
