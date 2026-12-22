---
epr-stations-version: 1
habit: agents-arrive-briefed
version: 33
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

- **Rollup-cost** — the seconds of the all-stations read and of the plan-level context read are attributed to their legs before any roll-up is built

  Verify: a profile on Shem names the share of ledger decode, declaration history, binding verification, actor-store decode and per-station evidence in each of the two reads, recorded as a delta in this habit's atom

- **Presence-declared** — the brief presence read shows a sibling's record against the station it belongs to, and reads not declared here only for a station this device does not declare

  Verify: with push-gate-pays-once/A declared on this device, the brief presence read shows the sibling's fulfilment against A and not as undeclared, inside the seven seconds its hook allows

- **Read-computes-once** — within one read, a judgment over the same records is computed once and the actor store is decoded once

  After: Rollup-cost

  Verify: with the timing switch on, the all-stations read decodes the actor store once and validates each record once; its output is byte-identical to the read before the change on the same ledger; nothing is kept after the read ends

- **Established-once** — a commitment's evidence is established when it is acted on and attested, and a read takes that attestation at its word while the records under it are unchanged

  After: Read-computes-once

  Verify: in shadow first: over every commitment on Shem's ledger and on a second device, the attested result equals the result established afresh, and a fixture that changes each input the judgment reads in turn changes the key; an attestation whose signed result was altered is found on a controlled draw; a disagreement is appended by an explicit act and never by a read; restoration needs the disputed key established again and the steward's ruling; an attestation from a device the steward has not admitted counts for nothing

- **Rollup-scope** — the station read takes a habit or a plan as its scope and prints every station that scope refers to, each with this device's own state

  Verify: for a plan that refers to 39 stations across nine habits, one read prints 39 rows with none left for a further request, a station of an inactive habit with no claim included, and each state equals the context read's state for that station

- **Rollup-witnesses** — a sibling's record beside a station names the store it belongs to and every admitted device that serves it, and reads crossed, not bound when no serving device binds

  Verify: where two admitted devices serve one store the row names the store and both devices; a station with records from two stores shows both; an unbound record leaves this device's action as it was and reads crossed, not bound with its reason; the crossing record gains no field

- **Rollup-why** — each roll-up row carries the count and addresses of its station's open findings and rulings, from the one selection the fulfilment report uses

  After: Notes-by-subject, Rollup-scope

  Verify: the fulfilment report and the roll-up call one shared selection and for one station list the same open findings; a steward's ruling prints in its own words and another session's as an address; the read stores nothing and says its notes are this device's only

- **Rollup-household** — the station read gives two readings side by side, what this device's own records hold and what the steward's admitted devices hold between them, and names the stations where the two differ

  After: Rollup-scope, Rollup-witnesses, Cross-live-proof

  Verify: run on Shem and on a second device: each habit shows the device reading, the household reading from bound records and the stations that differ; a sibling's fulfilment moves the household reading and the difference and changes no state, review or acceptance on this device; each device shows the age of its last folded head and the age of each sibling record reads unknown

- **Rollup-view** — the Avodah progress view reads a plan's roll-up through the reconciliation reader it reads today, with the household reading beside the device's

  After: Rollup-scope

  Verify: the view renders a plan's stations from the roll-up, and a sibling's record arriving moves the household reading and is not reported as this device's evidence changing

- **Plan-stands-answered** — a steward asks where a plan stands and gets every station, what this device holds, what the household holds and where the two differ, with what is open on each and why, in one read, and can act on it without reconciling records by hand

  Was: Rollup-in-seconds

  After: Rollup-household, Rollup-why, Rollup-view, Read-computes-once

  Verify: the two scenarios tagged @concern:agents-arrive-briefed in station-identity.feature pass; on Shem and on a second device, a session that did not do the work answers from that one read which stations of the 39-station plan are done, which are held on a sibling and which are open with a finding, each answer checked against the records; and the read returns within the seconds the design states, so the question is asked as often as it is needed

- **Sandboxed-step-writes-notes** — a Codex shift step working in a linked worktree records a flow note in the device's one note store

  After: One-note-store

  Verify: one Codex step launched with the argument list shift_runtime.command builds, working in a linked worktree, records a note that then reads from the main checkout; and no setting gives that step raw write access to more of the device than the verb needs

- **Review-crosses** — a review, appointment and acceptance recorded by a seat on one admitted device counts for a station fulfilled on another, so one session per device suffices

  After: Cross-live-proof

  Verify: in the household fixture, A fulfils and B (one session) reviews and accepts; after one fold, A reads accepted, and the acceptance names the independence criterion it met (another admitted device of the same steward). It is refused for an unadmitted or revoked sender, a reviewer device whose statement lists A's store, self-appointment, a missing or reordered prefix, a contested chain, or a superseded commitment. Live: a station fulfilled on one device is accepted by a seat on another.

- **Crossed-acceptance-reads** — a station accepted on its home device through a sibling's acceptance reads accepted in every admitted device's roll-up, on the home device's judgment and never on the accepting device's own record

  After: Review-crosses

  Verify: in the household fixture, after A reads work/A accepted through B's acceptance, the sprint roll-up on B and on a third device reads it accepted with the criterion it met; when A stops reading it accepted (the reviewer's statement lists A's store, or its sender is no longer admitted) they stop within one fold; an acceptance the home device has not judged reads accepted on no device.

- **Crossed-review-live** — a station fulfilled on one device is reviewed and accepted by a seat on another, live, and its home device reads it accepted

  After: Review-crosses

  Verify: on the live household, never a fixture: a commitment, fulfilment and appointment recorded on device X; a review and an acceptance recorded by a seat on device Y; X's own sprint roll-up reads the station accepted. The evidence names how the report files the acceptance pins reached X.
