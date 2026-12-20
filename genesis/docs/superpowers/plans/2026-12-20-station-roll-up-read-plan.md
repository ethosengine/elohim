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
here. The read should answer in one command, in seconds, and say both what this device holds and
what the household holds.

Three things were settled on the way, each by the steward's word, and each is recorded in the
design with its date:

- The network holds the root, not a device. A sibling's record names its store and the admitted
  devices that passed it, never a maker, and the household reading is the answer to where a plan
  stands.
- Both readings are held together. The difference between them says what this device has yet to
  receive. A sibling's record still changes no state, review or acceptance on this device.
- Trust makes computation cheaper, above a deterministic floor. A sibling's recorded acceptance is
  taken at its word in the household reading.

## What was measured

Half the all-stations read (10.4 to 13.0 s of 21 to 28 s on Shem) is this device establishing again
the evidence of its own commitments. Everything done with sibling records costs under 0.3 s, and
decoding the ledger about 1 s. No index over the ledger is needed.

## Order of attack

- [ ] **Rollup-cost** — the seconds of the all-stations read and of the plan-level context read are attributed to their legs before any roll-up is built (serves agents-arrive-briefed)

  Start here. The timing switch is built on branch `feat/rollup-cost-profile` (bca54d9d, f1b9ad0b) and three runs are in the design's section 10. What is owed is the landing of that branch and the shares written as a delta in the habit atom.

- [ ] **Read-computes-once** — within one read, a judgment over the same records is computed once and the actor store is decoded once (serves agents-arrive-briefed)

  The first saving, and it needs no trust question. One read decodes the actor store 3,849 times and validates 152 records 608 times; compute each once and keep nothing after the read ends. Measure with the timing switch before and after.

- [ ] **Rollup-scope** — the station read takes a habit or a plan as its scope and prints every station that scope refers to, each with this device's own state (serves agents-arrive-briefed)

  The steward's question. Give the all-stations read `--sprint --on <habit atom | plan>`; a scope prints every station it refers to and lifts the inactive-habit skip. Keep `station-sprint@1` readable by `genesis/orchestrator/sprint.mjs`.

- [ ] **Presence-declared** — the brief presence read shows a sibling's record against the station it belongs to, and reads not declared here only for a station this device does not declare (serves agents-arrive-briefed)

  Independent and small. The brief presence read passes an empty declaration set, so every sibling record reads not declared here; it must fit the hook's seven seconds.

- [ ] **Rollup-witnesses** — a sibling's record beside a station names the store it belongs to and every admitted device that serves it, and reads crossed, not bound when no serving device binds (serves agents-arrive-briefed)

  Independent. Expose beside `CrossedReading.device` the set of admitted devices that passed copies of a store, and the replayed state. Add no field to the crossing record and do not repurpose `device`.

- [ ] **Rollup-why** — each roll-up row carries the count and addresses of its station's open findings and rulings, from the one selection the fulfilment report uses (serves agents-arrive-briefed)

  Extract the selection the fulfilment report already makes (`fulfill.rs:574-609`), share one closure index across rows, add ruling selection. If it filters the ledger itself it is a second read and will drift.

- [ ] **Rollup-household** — the station read gives two readings side by side, what this device's own records hold and what the steward's admitted devices hold between them, and names the stations where the two differ (serves agents-arrive-briefed)

  The two readings side by side and the stations where they differ. A sibling's record changes no state, review or acceptance here. Needs a second device for its Verify.

- [ ] **Rollup-view** — the Avodah progress view reads a plan's roll-up through the reconciliation reader it reads today, with the household reading beside the device's (serves agents-arrive-briefed)

  Decide whether the household reading travels as a separate reading or the Avodah view compares the device reading only (`work-progress.ts:71-72` compares the whole of a subject's readings today).

- [ ] **Established-once** — a commitment's evidence is established when it is acted on and attested, and a read takes that attestation at its word while the records under it are unchanged (serves agents-arrive-briefed)

  Shadow first, and not on the path to the finish line. Its key must be shown closed over everything the judgment reads, on two devices, before any read relies on it. Read section 10a and its review before starting.

- [ ] **Rollup-in-seconds** — a steward asks where a plan stands and gets every station, what this device holds, what the household holds and where the two differ, in one read, in seconds (serves agents-arrive-briefed)

  The finish line: the two scenarios in `genesis/a2o/features/devflow/station-identity.feature` pass, and the 39-station plan reads within ten seconds three times on Shem and once on a second device.

## What is not in this plan

Records crossing in any new way, a review recorded against a commitment only a sibling holds,
anything above the household, and a consequence for a record that fails a challenge. The design
names each as a missing node or points to the design that owns it.
