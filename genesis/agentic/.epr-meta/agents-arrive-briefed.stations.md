---
epr-stations-version: 1
habit: agents-arrive-briefed
version: 17
---

- **GS-1b** — each memory contribution carries a scope marker that records where it sits (this device, the steward's space, the collective's space, personal, stale) and what its author said about sharing it

  Verify: a new contribution cannot be recorded without a marker, the marker is shown wherever the contribution is listed, and a contribution marked for this device is not offered to a sibling.

- **GS-8** — a collective's space admits the devices of its current members, and a new member's agent arrives briefed from that space alone

  Verify: a fresh session for the fixture developer, admitted by membership and holding only the collective's space, can do a first task without being walked through it, and can fetch nothing from the steward's own space.

- **Peer-claim** — Fresh bound station claims leave unclaimed and next on every caught-up device without preventing a local claim

  Verify: Two peers, then a lagging fold, expiry, revocation, and competing local work under @concern:agents-arrive-briefed

- **Work-intents** — A contributor can declare work, withdraw an offer or fulfil a linked station commitment without losing its history

  After: Peer-claim

  Verify: An open work offer survives disconnection. A station claim satisfies its requirement and the acting session’s matching offer. Review and acceptance stay independent.

- **Work-brief** — Both agent runtimes receive a local brief with contacts, overlap and changes since the previous read

  After: Work-intents

  Verify: Start both runtimes, change one peer intent and reconnect. The next brief reports the change and names the peer without blocking edits.

- **Work-follow** — People and agents follow relevant local reconciliation changes without losing updates or treating silence as withdrawal

  After: Work-brief

  Verify: Exercise local edits, fresh and stale peers, gaps, expiry and bounded delivery through both runtime adapters.

- **Live-relays** — Admitted devices choose bounded live session hosts and retain direct collaboration when hosts disappear

  After: Work-brief

  Verify: Check signed focus, replay, dual paths, isolated fixture circles, expiry, quota and direct fallback.

- **Cross-live-proof** — a real station claimed on Shem or ethosengine reads claimed on that device on the other within one fold, and its fulfilment follows, with both devices on the landed dev and serve restarted

  Verify: the crossing design's four live-proof steps: each serve start prints its statement and incarnation; epr peer status shows no withheld, missing-shape or unevented row; the claim reads on the other device within one fold; the fulfilment follows and the arrival line counts the station

- **Tick-guard-refuse** — the tick guard refuses a typed tick with no fulfilment behind it, landed after the crossing live proof with root CLAUDE.md and agents-arrive-briefed section 1.4 corrected in the same landing

  After: Cross-live-proof

  Verify: a plan line ticked by hand with no fulfilment is refused, and a tick written by epr flow fulfill passes

- **Finding-on-the-work** — the guidance an agent receives for a diagnosed cause is one note addressed to its claimed station

  Verify: a subagent handed a station and a cause records the cause on that station without being told the verb

- **Position-reason-read** — the placement read shows, for a target, the governing position's own reason and any open correction against it, each with its source address, once notes are gathered by subject

  After: Notes-by-subject

  Verify: run on a path bound to a policy row, the row's reason is printed with its source address, and an open correction on that row is listed

- **Findings-closed-at-fulfilment** — a fulfilment report dispositions each open finding on its station as became a position, superseded, or understood with no action

  After: Finding-on-the-work

  Verify: a fulfilment with an open, undispositioned finding on its station is reported as incomplete

- **Notes-cross** — a finding or correction written on one of the steward's devices reads on another

  After: Cross-live-proof

  Verify: a note written on shem reads on ethosengine after one exchange between the two devices

- **Notes-by-subject** — the context read gathers a target's notes by address and by subject, marks a note written against different bytes, and omits closed corrections

  Verify: a correction on a file still shows in epr flow context after the file is edited

- **One-note-store** — a note written in a worktree is read from the main checkout and survives the worktree's removal

  Verify: a note written in a fresh worktree reads from the main checkout after the worktree is removed, on shem and on ethosengine

- **Attribution-fail-closed** — an attributed record is refused, naming the store and the cause, when the device actor store is present and cannot be read, and the reader waits a bounded time for the lock before it says so

  After: One-note-store

  Verify: with an undecodable actor log, epr flow note, claim and fulfil each refuse naming the store; under ordinary lock contention the same commands succeed

- **Reads-write-nothing** — a read-only epr command writes nothing on the device, so a seat in a read-only sandbox can run it

  Verify: epr flow context and epr session id run to exit 0 inside a Codex read-only sandbox
