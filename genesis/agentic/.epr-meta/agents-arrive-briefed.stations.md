---
epr-stations-version: 1
habit: agents-arrive-briefed
version: 8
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
