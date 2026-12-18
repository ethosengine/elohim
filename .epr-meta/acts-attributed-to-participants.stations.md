---
epr-stations-version: 1
habit: acts-attributed-to-participants
version: 2
---

- **GS-1** — the acts on a memory contribution (who contributed it, who reviewed it, what it supersedes) carry a measure and a kind, are carried between the steward's devices, and the memory index reads the acts carried from siblings

  Verify: each act names one measure and one kind, and the channel's list names them. A contribution imported on one of the steward's devices reads as attributed on the other two with no git operation carrying the act. A verdict made on one device is honoured on the others as the same steward's verdict and adds nothing to a count of distinct people.

- **GS-6** — each act on a memory contribution is signed by the device that made it, and a receiving device checks that signature without trusting the device that relayed the record

  Verify: a record whose signature does not match the device it names is refused and counted on the receiving device, and the refusal says which of absent, unverifiable and refused it was.

- **Tick-guard-refuse** — the station tick guard refuses a ticked reference line that no fulfilment backs, once crossed station records have their live proof between the steward's devices

  Verify: a pre-push or hook run on a plan with a typed tick and no fulfilment is refused, naming the line; a tick written by epr flow fulfill passes
