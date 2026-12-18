---
epr-stations-version: 1
habit: ledgers-fold-once
version: 2
---

- **T1** — berth emits every record kind as one dev-berth-events@1 fold
  - Test first, in `genesis/agentic/berth_test.py`: `test_fold_every_kind_emits_once`. Each of
  moor, unmoor, claim, renew, release, override, say and shed calls the injected `obs` emitter
  exactly once, with measure `dev-berth-events@1`, subject = the resource (or `.` for moor/say),
  `reason` = the kind, and `env` holding every field of the record. Also
  `test_fold_emitter_missing_costs_fold_not_lease`: with an emitter that returns False, the lease is
  still written and the claim still exits 0.
  - Implement in `Berth.record(self, kind, **fields)`, `genesis/agentic/bin/berth:235`. After the
  ledger append, call `self._obs.emit(...)`, defaulting to `_observation.emit`, the same lazy
  import the class already uses. Declare the measure `dev-berth-events@1` wherever the measure
  vocabulary lives (find it with `epr flow note --measure` refusals).
  - Verify: `python3 -m unittest genesis.agentic.berth_test -k fold` passes. Run one live
  `berth claim cargo` plus `berth release cargo`, then show both events with
  `epr flow report --measure dev-berth-events@1`. Add a DELTA to `ledgers-fold-once.habit.md`;
  the status stays red.

- **Flow-root-head** — `epr flow project` mints only from a tree at the device's published head, or says which commit it read

  Was: Flow-root

  Verify: a projection from a checkout whose HEAD is not the commit `origin/dev` names refuses, or under an explicit flag mints and names the commit it read

- **Flow-root-retire** — a station removed from its document can be retired by a ruling

  Was: Flow-root

  Verify: a station whose line was removed from its document is retired by a ruling, and its minted intent no longer reads as open work
