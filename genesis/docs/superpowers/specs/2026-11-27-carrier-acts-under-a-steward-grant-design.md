---
title: "The carrier acts as its device under a steward's expiring grant, and a live agent answers for it"
id: carrier-acts-under-a-steward-grant-design
status: Draft
class: process-meta
date: 2026-11-27
steward: human:matthew
context-tier: disclosed
topic:
  - carry
  - service-without-agent
  - steward-grant
  - accountability
  - feedback
  - algedonic
serves: [sprint-lands-each-closure-once, acts-attributed-to-participants]
graduation-trigger: >-
  the scenario genesis/a2o/features/devflow/carry-under-steward-grant.feature passes: a miss posted by one
  device's hand-over is taken, gated and answered by a second device's supervised carry-watch with no note
  sent and no session cued; the carry claim, the verdict and any feedback it captured each name the device as
  the one acting and human:matthew as the steward answering, and cite the grant; and from the first device
  `epr flow carry show` answers who carried it, under whose grant and until when
cites: []
---

# The carrier acts as its device under a steward's expiring grant, and a live agent answers for it

Plan station F4-ask-unattended (`2026-10-29-native-dev-tooling-over-peers-plan.md`) wants a device to take a
posted miss with no session told. The script that does it today (`held-tool-watch carry`) has three defects
(no build role read, yields only to `dev-integration`, nothing sets `GATE_LANDING_INTENT`) and could not hold a
cargo seat because no session stands behind it. This page settles who acts, under what, how it is asked, and
what keeps the candidate's code from running before it is vouched for.

**Words this page uses.** A **miss** is a gate result a device posts when it holds no evidence for the exact
inputs of a gate; it names the commit, the gate project and the closure. The **closure** is the fingerprint of
everything that gate reads, and its **key** is the verdict's address. To **carry** a miss is for another device
to run that gate on that commit and record the verdict, so the posting device can reuse it. A **carry claim** is
the signed record a carrier writes when it takes a miss (and, declined, when it refuses one); it is valid for
a bounded time (at most 2 hours today, `held-tool-watch`'s `MAX_CARRY_VALID_S`). The **lander** is the
pre-push step that moves work onto `dev`; it may reuse a carried verdict instead of running the gate. A **cargo
seat** is one of the device's slots for heavy cargo builds, held as a berth lease on `cargo`. To **fold** is to
read another device's signed records into this device's view; a record **crosses** when the device exchange
carries it to the steward's other devices, which `berth.channel.crosses` in the pool policy allows kind by kind.
A **station** is a named step of the plan (`2026-10-29-native-dev-tooling-over-peers-plan.md`); a **slice** is
one commit-sized piece of this design, numbered 0 to 5 at the end of the page.

The tools it names, one line each: a **gate** is a named check a change must pass before it lands (`just gate
<project>`); **berth** is the device's tool for session moorings, leases on shared resources such as cargo
seats, and notes between sessions; **brit** is this repository's git implementation, which also stores signed
covenant clauses as notes; **epr** is the repository's flow, session and covenant command line; **ark** is the
device runtime that supervises background processes and runs placement tasks; **REA** is the
resource-event-agent accounting model whose records (here a Commitment) epr keeps in the flow store; an **Edge
roll** is a deploy of the Edge pipeline that restarts the fleet's pods (about twenty minutes of churn), which
some paths select; the **roster** is the tracked list of devices Matthew has admitted as his own.

Every command this page names that does not exist yet is marked with the slice that builds it at its first use.

## The steward's words

All said by human:matthew on 2026-11-27 in ethosengine session `d6cfb7e1-ee3c-4e45-bfb2-ae04ec4b50a3`, quoted
as typed. Everything else on this page is derivation, marked as such where it might be mistaken for his.

- ~17:35Z, the actor: "a service agent sponsored by the device/working under the steward's authorization... is
  the right instict there, the point though is it has to traceback to the steward of record somewhere.. so if
  something is happening somewhere, it can be asked.. what are you doing here, and acconutability is always
  there.. and it's possible the question/feedback can get get back to the steward if warrented/carried back by
  the chain. I don't think we have a direct consumer for this yet beside ourselves.. but that's a deliverable
  of the elohim protocol so that wholistic limits can be understood in relationship to the human stewards"
- ~17:40Z: "service agents need epr-level acconutability.. they just don't have an "agent" of themselves.. they
  need to be in communication with a live agent that can review/answer for th stward."
- ~17:45Z: "oh just a note.. there's feedback and algedonic signals.."
- ~18:00Z, on Jenkins: "i'm thinking jenkins sholud have it's grants.. as long as it's results can carry the
  accountability, and it's runtime can be asked.. and can reach the elohim network to consider and answer the
  question if necessary then I think it's ok."
- ~18:04Z: "because jenkins has access to pods and such.. whatever compute it has available.. as long as it's
  own limits are anserable to the elohim network.. then it can be honestly subject to governance and trust if it
  does something that an agent with an acconutable steward can undrstand, answer and respond to."
- ~18:08Z, why the boundary exists: "it's a safe assumption that the cluster IS my stewarded compute.. elohim
  protocol actually shares the same compute limit as all my other infra we're trying to subsume.. the elohim
  protocol network should be able to model this.. BUT that model has to assume that i could instead be using a
  cloud provider, and have a billionare patron that's affording me virtually unlimited compute.. elohim
  protocol needs to understand the limit to KNOW how it needs to relate to what it's getting... because an
  steward with that kind of backing CAN create a conflict of interest or a nexus of power that if unknowable..
  launders it's value into the network.. that's why this bonudary exists." Then: "that's what informs the
  ruiremnets here."
- ~18:15Z: "whatever touches the network is auditable by agents.. so that a service worker caught in a lie.. is
  held acconutable"
- ~18:20Z, four calls asked of him in this session:
  1. Grant issue: "quoted words suffice, because as long as the words are traceable.. there's a chain of
     acconutability.. back to my own act."
  2. Attribution: "visibily the devices.. but note this auth is the device, but could be the system.. because
     jenkins has a RBAC service grant of it's own.... to operate on k8s pods.. but that grant is for jenkins..
     so it CAN be more than just a device.., so we might actually need to think about how containers that are
     created are epr-service compliant, so the accountability is automatically extendable in that kind of
     system."
  3. The residual risk (below): "Acceptable, bounded".
  4. The gate-key change in the same lane (a separate commit): "Yes, with shem's guard".

- ~18:40Z, two more calls asked of him in this session (his choices among offered options, quoted as the option
  labels he chose): on checking a quote, "Digest at the turn" (nothing reads conversation text later: when he
  speaks, the harness records only a digest of his turn on the device, and a grant's quote is checked against
  that digest); on covenant content, "Both, quote stays home" (a carry grant may outlive its session, at most
  24 hours, and its signed summary crosses to his other devices without his quoted words, which stay on the
  recording device).
- ~19:15Z, asked whether grants are EPRs and offered the grant as a native REA Commitment instead of tags on
  other records: "yes that sounds resonable".
- ~20:00Z, told that "Digest at the turn" fails twice (an agent with a shell can append and sign a forged turn,
  since the device key is a plain file of the same user, and the chain catches only rewrites; and the log is a
  standing, easily reversed record of every turn he types), he chose the offered option "Approve in the portal":
  only grants are witnessed, by his approval in the consent portal on one of his devices, and no log of his
  turns exists. This replaces the ~18:40Z "Digest at the turn".
- ~22:20Z, on the integrator's staging question (portal consent done properly is its own work: a presence
  factor, a field binding the record to the grant, resolving the signer against his controllers, a node on each
  device, an Edge roll and a brit release; option 1, make it a station and keep the supervised script until then;
  option 2, ship the native carrier on a same-device covenant clause asked through the main conversation, the
  residual he already accepted as bounded, and upgrade to portal consent when that station lands): "go with
  option 2 then."

## Who acts: the options and what each costs

| Option | What it is | Cost | Verdict |
|---|---|---|---|
| A. a new `ParticipantRef` kind (today there are three: agent, human, service) | `runner:<role>@<did>` | a new kind makes an older epr refuse the WHOLE flow log (`FlowRecord` has no catch-all, store.rs:22-32; an unknown prefix parses as a malformed agent, actor.rs:310); epr-rea selects an Edge roll (holochain build-manifest.json:131); and it names the service as an agent, against the ruling | rejected for now (decision 1) |
| B. `agent:carrier@<build>` | the agent form | no AI model stands behind it | rejected |
| C. `service:carrier` | the provenance form | `service:` is not an actor by definition (actor.rs:269-272; enforced: elohim/epr-rea/src/actor.rs `parse_acting_participant`, :321) | rejected |
| D. **the runner as itself, under a steward grant** | a device's did:key (or a system's identity, below) acts; the steward answers | no ontology change; needs one change to attribution (the next section) and a home for the grant | **recommended** (the author's derivation, not a ruling) |
| E. the Holochain `delegates-compute` grant | elohim-storage api/compute_grants.rs:85-161 | names a Holochain AgentPubKey, lives behind the storage daemon | later home |
| F. the affiliation record (eprfs-agent memory.rs `sponsor` / `acts_for`) | a sponsored line in the local Steward fold | it models membership in a collective, not authority to run work; weighed and not reused, but its sponsor-chain check is the precedent for the grant's | not reused |

## Attribution: visibly the runner's, answered for by the steward

Today, with no session, `resolve_attribution_on` (flow/note.rs:1419-1452) gives actor = steward =
`human:matthew`, so unattended machine work reads as his own labour, told apart only by a tag, while actor.rs:
256-262 says the substrate must tell them apart. His call 2 ("visibily the devices") asks that the act read as
the runner's. What this design can give without option A's cost is less than "visibly": the device is named,
but not in the actor slot.

The runner cannot go in the actor slot as it is: a bare `did:key` is no `ParticipantRef` form, and every reader
that parses that slot would refuse or misread it as a malformed agent (actor.rs:310): `named_identity` and
`parse_acting_participant` (note.rs:1375-1382, used by carry, claim, fulfill, intend, note and habits), the
author-equality check at note.rs:1234, the recall index's acting filter (recall/index.rs:508) and memory import
(import.rs:1369). That would be option A's cost by the side door. So the record uses forms those readers
already accept: the **actor slot is left empty**, the existing authored arm (`Attribution::authored`,
note.rs:1335), which every reader handles as "no participant"; the **steward slot names `human:matthew`**; and
the **runner is named by its signature and `env:runner=<did>`**. The one resolver gains this case (empty
actor, steward set) rather than a second resolver beside it. A human's labour is then not inferred from a
machine's act, and no reader parses a new form. The cost, stated: a reader that looks only at the actor slot
sees nobody, not the device; it must read `env:runner` to see who ran. Moving the runner into the slot is
option A, with its roll. He ruled on that cost (2026-11-28, choosing among offered options): "Beside now, slot
later": the device is named beside the actor slot in these slices, and moving it into the slot is its own later
station, with its roll.

## The grant: his quoted words, traceable to the act that said them

This is the interim stage. A grant's authority here rests on his quoted words being traceable to the session
that recorded them; station F4-portal-consent replaces it with his own approval in the consent portal (his rulings
of ~18:40Z, ~20:00Z and ~22:20Z, quoted above, set that order).

His call 1: a grant needs no act only he can perform, provided the words are traceable to his own act. His call
of ~22:20Z ("go with option 2 then") sets the first stage: a **same-device covenant clause asked through the main
conversation**, with portal consent as a later upgrade (station F4-portal-consent, below).

**Two records, one act.** The words are recorded as a covenant clause on the carrying device (the
`grantsCarry` kind exists in brit 0.3.13, pinned in f07f678d8; epr's side of it is slice 1, not built): `epr covenant
record --kind grantsCarry --party human:matthew --quote "<his words>" --valid-until <RFC3339>` (covenant.rs:993-1060:
quote, validity, revocation, the prior steward affirmation; the clause is a brit-signed note and stays on the
device). The **grant itself is a native REA `Commitment`** (in REA, a Commitment is a promise of a future economic
event: here, his promise that the runner may use his standing to carry, until the expiry) in the same device's flow store (epr-rea
model.rs:352-371), minted by the same command: slice 1 extends `epr covenant record` so that, for
`grantsCarry` only, it stores the clause and then writes the Commitment naming it. The carrier reads the
Commitment, so a clause whose Commitment was not written grants nothing: a failure between the two fails
closed. The contract (slice 1): if the Commitment write fails, the command exits non-zero naming the stored
clause's CID, `verify-grant` reports such a clause as an orphan, and the same command given that clause CID
writes the missing Commitment once (the words are already recorded, so the new-words rule does not apply to it). The Commitment's fields:

| Field | Value |
|---|---|
| `action` | `use` (the steward lends the use of a runner's compute and standing) |
| `provider` | `human:matthew` |
| `receiver` | the repository agent, as on every carry commitment (flow/carry.rs): the work is received by the repository's scope, and both forms are ones every reader already parses |
| `resourceSpec.classifiedAs` | a list of strings (epr-rea's `classified_as: Vec<String>`), in this order: `carry-grant@1`, `runner:<did>`, one `project:<name>` per covered gate (or the single `project:*`), one `ref:<glob>` per covered branch, `words:<clause cid>` |
| `validUntil` | the expiry, at most 24 hours after `validFrom`, the time it was recorded |
| `state` | `Active`; revocation is a later record that settles it, as a released carry does |
| `inScopeOf` | the repository scope, as every carry record |

Its CID is the grant's address. The record binds his words **by hash only** (`words:<clause cid>`): the quote
itself stays on the device (his ruling "Both, quote stays home"): no record that crosses includes it.

- **Where it may be recorded.** Only in the main conversation of a session on the device the grant names as its
  runner, and the recording device's did must equal `runner:<did>`. What enforces that today, and what does not:
  `epr covenant record` names the recording session in the clause and, through `live_guard`
  (session_envelope.rs:409-444), requires that session's envelope on this device to be live and bound to this
  checkout; the `covenant-subagent-stamp` hook refuses `covenant record` or `covenant put` from a tool call that
  carries an `agent_id`, so a subagent's attempt is refused. The hook records nothing (nothing in the clause says
  "main conversation"), and it is a string match (its own docstring: it guards against honest drift, not a
  determined forger). The steward extended recording to Codex on 2026-12-14 for NextGen CI/CD.
  Only the main conversation that received the steward's fresh words directly may record. Never
  relay approval through a peer note, helper or delegated task. The runner checks its local berth
  mooring against the session envelope. Codex requires both, the exact live runtime-ancestor
  session, and the issuer's explicit `--direct-steward-response` declaration. The Claude Code
  standalone recording path is unchanged. Verification requires the exact envelope generation for both.
  A Codex envelope must predate the signing second. A later binding or a tie cannot establish
  that the session existed when the steward clause was signed.

  Codex checks its own indexed state-v5 metadata. Missing metadata, agent roles, attachment or
  spawn links and unknown sources refuse issuance. A TUI-created task can look identical to a
  user thread. The flag is the issuer's declaration at issuance only. Neither the flag nor this
  metadata proves who spoke. The durable evidence remains the private signed clause, its named
  session and its matching Commitment. No conversation content is read. The residual below
  applies equally to both runtimes. What of
  the trace survives a workspace restart: the clause (a brit note at `refs/notes/brit/covenant/<session>/<cid>`
  in the repository's git store), the Commitment (the flow sidecar `.eprfs/status/flows.jsonl`) and the
  recording session's own transcript (under the harness's config directory) all live on the persistent
  volume; `/tmp` holds none of it.
- **This changes what a clause means.** A clause is honoured within its own session today (covenant.rs:1-5: the
  steward answers once per agent session, and each answer is a clause for that session). `grantsCarry` is
  honoured beyond its session: it authorises a sessionless process after the session that recorded it ends,
  until it expires or is revoked (his ruling "Both, quote stays home" allows this).
- **The clause's payload** is a closed set, agreed with the brit lane (`deny_unknown_fields`, so it cannot
  grow once shipped): `runner`, a `did:key:z…` whose key is ed25519 (brit refuses any other key type);
  `projects`, a non-empty list of gate project names, or exactly `["*"]`; `refs`, a non-empty list of branch
  globs without the `refs/heads/` prefix (`self/*`), `*` the only metacharacter, matching any run of characters
  including `/`. Under his ruling of 2026-11-28 ("Refuse dev and main"), slice 1 refuses at record time a grant
  any of whose `refs` would match `dev` or `main`, saying so (reason `shared branch`); brit's shape check is
  unchanged. The quote is the clause's own quote field, the validity its signed body's `validFrom` and
  `validUntil`, the steward its party. The clause does not name the Commitment (the Commitment names the
  clause). Brit checks shape only; whether the runner stands for the steward and whether a run falls inside the
  coverage stay with epr.
- **Expiry.** `--valid-until` is required for `grantsCarry` and at most 24 hours ahead. The reader-side check is one
  validator, `verify-grant`'s, which refuses a grant whose `validUntil` is more than 24 hours after its
  `validFrom` whoever wrote it; the carrier (slice 3), the lander and `carry show` (slice 4) each call it rather
  than check on their own. In brit the bound is a well-formedness check on the
  clause's signed body (`CovenantClauseBody`), beside the payload check. A grant that expires mid-carry stops
  nothing already claimed: the carry finishes and records its verdict, but no new claim starts under it, and a
  lander does not reuse a verdict recorded after `validUntil` (it runs the gate itself). That compute is spent
  knowingly, for the record. To keep it rare (the author's derivation, for slice 3): the carrier does not claim a
  miss whose gate's p90 is longer than the time the grant has left. *(Since 2026-12-25 a carry that no session
  acknowledged is stopped when its grant ends: decision 3, amended.)*
- **Renewal needs new words.** An extension is a new clause whose quote differs from every earlier `grantsCarry`
  clause of the same party on that device, checked against those clauses only (there is no turn log); reusing an
  old quote is refused (today `covenant record` refuses only an empty quote, covenant.rs:1005-1009). A renewal is
  a new grant with its own Commitment. A **revocation** is a clause by the same route whose `revokesClause`
  names the grant's clause CID (brit's field, which takes any clause CID), and the grant fails verification from
  that moment, before its expiry. Corrected (found while planning slice 2b, the integrator, 2026-11-28): nothing writes a record that settles the Commitment. The
  only Commitment write sets it Active (grant.rs:93); a revocation is read from the recording device's covenant
  notes (`grant_is_revoked`, grant.rs:583, :629), and the only records that cross are the grant Cite and a void.
  So a revocation was invisible on a sibling. Since 2026-12-25 it also writes a `grant-end`, which crosses (see
  "Revocation on a sibling"). In today's code no
  path writes a `grantsCarry` successor or revocation except `covenant record` run in a session, and slice 1's
  design adds no other writer.
- **How it crosses.** A Commitment stays on the device that wrote it, so the grant crosses as one signed `Cite`
  event on the Commitment, a new kind `grant` under `dev-landing@1` built by the landing module's one event builder
  as the carry claim is (flow/carry.rs, "Two records"), with the Commitment's fields in its env slots (slice 1):
  `env:grant=<commitment cid>`, `env:runner=<did>`, one `env:project=` and one `env:ref=` per entry,
  `env:valid_from=` and `env:valid_until=`, `env:words=<clause cid>`, `env:clause_session=` and `env:clause_at=`;
  and carry claims carry `env:grant=<commitment cid>`. The Cite also carries the clause's session and recording time, so
  a second device has them without the clause. The kind joins `KINDS` (flow/intend.rs) and the policy's
  `berth.channel.crosses` entry. A receiver whose policy lacks `grant` drops the event and counts it, and
  `just status device` shows the Degraded crossing-drop line, whose cure is to refresh the policy and restart
  through `epr device supervise` (device/arrival.rs:2860-2940). Every receiver needs that before its lander can
  check a grant; until then it finds no grant and reuses no carried verdict, so it fails closed.
  The writer places the Commitment CID in the second classification slot on both the grant Cite and its
  verifier-authored void. The peer channel reads the measure and kind after that slot. Earlier writers
  omitted the slot from both records, so those signed records stay local even after a policy refresh.
  Repeating a grant or void does not republish it, and a channel cursor may already have passed it.
  A new grant still requires new steward words. A raw covenant revocation remains local as described above.
- **Addresses.** `words:<clause cid>` is brit's own stored clause CID, over the signed clause's canonical bytes
  (brit-epr/src/elohim/attestation/covenant.rs:228-236), signature included. Without the signature every other
  field of the clause is known or crosses (kind, session, party, payload, validity, agent), so a short quote
  ("Carry 8h") would be recoverable by guessing, which would break "quote stays home". The new-words rule reads
  clauses across sessions with `brit-build-ref covenant list --kind grantsCarry` (no `--session`), which brit
  adds in the same release.

**The residual of this stage, accepted by the steward.** Nothing witnesses that he said the quoted words: a
session that types a quote he did not say writes a grant that verifies. The false grant is not caught; it is
**attributable**: the clause names the session that recorded it and that session's claim, so asking that device
which session wrote it, and reading that session's own records, traces the lie to its writer. His rulings accept
this for now ("quoted words suffice, because as long as the words are traceable.. there's a chain of
acconutability.. back to my own act"; the residual "Acceptable, bounded"; "go with option 2 then"). Station
F4-portal-consent removes it.

**Who audits the grant, and when.** The verifier is one read, `epr flow carry verify-grant <cid>` (slice 1a, built; its void in 1b), run (1) by the
answering session before it acknowledges the first claim under a grant (the carrier's claim note names the
grant's CID, so a grant the session has not verified is how it learns of a new one) and (2) by the lander before
it reuses a carried verdict.
On the recording device it checks that the clause exists in the covenant notes, is signed, names the steward,
names a session whose device envelope records `claude-code` or `codex`, and matches the Commitment
(runner, coverage, expiry). A
lander elsewhere checks that the Cite was folded via a device admitted on its roster now, the recording device's
standing for the steward, the expiry and the coverage (slice 2b, not built). Corrected (found while planning slice 2b, the integrator, 2026-11-28): a crossed event
has no signature of its own to check. It is authenticated once, at fold time (the signed channel head, the
CID-checked spine, the iroh node id admitted by the roster); after the fold it carries a `via:<did>` slot in a
same-user-writable flows.jsonl that no reader re-verifies. Per-event signatures would touch epr-rea, an Edge input. The grant `Cite` is not the grant: a receiver cannot recompute the
Commitment's CID from it (its receiver, scope and provider are not all in the env slots), so 2b must not treat the
Cite's fields as the grant itself. A grant that fails is carried under by nobody.

What it checks, as built (slice 1a, with its review's fixes): 22 named checks in a fixed order, each with a
result, a detail and a basis (`content` or `unreadable`); plain output is `verified`, `orphan` or `failed: <first
failing check>`, and the exit is 0 only for `verified`. Among them: the clause's signer must be this repository's
brit key (brit verifies a signature against the key the record itself names and leaves "which agent signed" to its
reader); one validator over the signed clause body (brit's closed payload shape, no ref matching `dev` or `main`,
the party's standing, at most 24 hours after `validFrom`, unexpired) runs at record time, on repair and here; no
`revokesClause` names the clause; and no void names the Commitment. What the signer check does not close: the key
file is readable by any process of the same user, so this raises the bar against a planted clause and does not
remove it.

What reading costs: `verify-grant` writes no record, but on a checkout with no actor log it creates
`.eprfs/status/` and an empty `actors.jsonl` (epr-rea's `open_log`, a create-if-absent), which a pre-push caller in
a clean checkout (slice 2b) should expect.

What its callers must do (slices 2b and 3): call `verify-grant` with a brit path they resolve themselves and a
cleaned environment, since `verify-grant` takes brit from `BRIT_BUILD_REF_BIN` or `PATH` like `covenant show`; and
re-check a revocation or void recorded after their verification and before a carry starts, which is theirs to
catch. Slice 3's matcher for a miss's branch must be the same exact-byte `glob_matches` the record-time check uses.

What "standing" means here: the recording session's claimed human if it has one, else the device's roster-bound
standing; so check 21 passes for any human the recording session claimed, not only the steward of record.

A cheap denial, stated: one unverifiable covenant note of any kind under `refs/notes/brit/covenant/` fails brit's
strict listing, which blocks every grant record, every cross-session revocation and every verification on that
device. It fails closed.

**The void (slice 1b), not a revocation.** A verifier revoked nothing, so it writes no clause in the steward's name
(this replaces the earlier wording "voids the grant with a revocation"). A void is the grant's own record: a second
`grant` Cite on the Commitment carrying `env:void=<first failing check>` and `env:voided_by=<verifying session>`,
written only by `verify-grant <cid> --void-on-failure --session <S>`. Who may write one: a live session on the
recording device that carries an actor claim; any other `--session` is refused before a check runs. Admitted
residual: a caller can name another live, claimed session's id that it does not own, since nothing proves the
caller is that session. The void and its observation name no actor: they are attributed through the
sessionless-runner arm (actor empty, the steward in the steward slot, `env:runner` this device), so a machine
verifier's void never reads as his own act. Their provider is that same steward slot, never HEAD's commit author,
whose name and address would otherwise ride a record that crosses. The steward slot is the DEVICE's standing human
(`actor::standing_here`), else the collective's declared steward, not the grant's party: the act is the device's,
so the person who answers for the device is named; the two can differ, and the grant's party is in the grant. When it newly
writes the void, and only then, it records one `carry-grant-unverified@1` observation naming that check and the
clause's recording session, and captures one feedback item addressed to the clause's party: subject
`epr/carry-grant-unverified`, the grant in its detail, the emitter's release record or `unrecorded:` form, and
the verifying session's hashed key. The participant is the steward on purpose (only he can link a recovery). The report is
written at most once per Commitment on a device, on the run that newly writes the void. The cost of that: if the
observation or the feedback write fails after the void is written, the run exits 2, the void stays, and no later
run writes the report (the void is no longer new); and a void folded from a sibling suppresses the local report
too. Both leave a voided grant with no local report, which is safe (the grant fails) and quiet. Nothing yet declares `epr`'s claims to
the feedback loop: that is this repository's `.epr-meta/feedback-claims.json`, which does not exist and belongs to
the feedback lane.

What voids: only a failure internal to the grant's own records, that is check 7 (provider matches the clause's
party), 10 (the clause's runner matches the Commitment's), 12 and 13 (projects and refs as sets), 14 (validUntil),
15 (at most 24 hours after validFrom), 19 (payload shape) and 20 (refs exclude dev and main). Every other failure
fails the verification and writes nothing, whatever its cause: a verifier that cannot read (brit missing, a signer
read error, an unverifiable or held clause, an unreadable flow log, device key, envelope store or actor log), a
verifier whose environment differs (no session store, no brit agent key, another human's standing), and a grant's
lawful end (expired, or revoked). The verification output carries each check's `voids` flag.

So these fail WITHOUT a void, by choice, and a reader should not take a void as the mark of every bad grant: a
clause signed by a key that is not this repository's (check 18), a runner that is not this device (11), a party
without standing here (21), and any voiding fault that an earlier non-voiding failure masks (a failure of 8, 9,
11, 16, 17 or 18 comes first in the order and stops the void). Each of these still fails the verification, so a
forged grant is never carried under; it just does not always leave a void behind.

Three rules, agreed with the integrator:

- Any void fails the grant, wherever it came from: the check counts every `grant` Cite carrying `env:void`, written
  here or folded from a sibling. So any process of the same user, or any sibling whose void crosses, can void a
  good grant. A sibling's void is seen only where the device fold appends into the flow log that
  `verify-grant` reads, the served root's `.eprfs/status/flows.jsonl`; a worktree's own log does not receive them.
  Either way it is a denial, never a grant; he grants again with new words.
- A void is final: nothing removes or supersedes one, and repairing the fault that caused it does not restore the
  grant.
- A revocation ends a grant silently: any verified `revokesClause` naming the clause, from any party or signer, fails
  the grant without a void or feedback. That fails closed, and it also means a revocation he did not make is not
  reported to him; making a stranger's revocation a reported failure is left to a later slice.

An older epr reading a flow log that holds a `grant` Cite decodes it as an ordinary event and ignores the kind it
does not know in its intent, carry, misses and landing projections; an older peer fold counts an offered `grant`
event as refused and goes on with the batch. A test pins that a grant Cite leaves the carry and misses answers
unchanged.

**Station F4-portal-consent (the upgrade, its own work).** A grant is then witnessed by his approval in the
consent portal (`crates/consent-grant`'s ceremony), which needs, per the integrator's sixth read: a presence factor
only he can give for the `carry.grant` act (a passkey, or a secret re-entered with no echo), and refusing
`epr device approve --yes` for it (approver.rs:46 lets any shell on a signed-in device approve today); a field the
`ConsentRecord`'s address covers that holds the Commitment's CID or body hash (optional, so existing record CIDs
hold); resolving the signer against his identity's controllers (a DHT read, or a controller set the roster pins),
since a signature alone proves only the key (verify.rs); a node that approves for the real steward on each device
(the household mesh's matthew is a fixture); the Edge roll that `crates/consent-grant/**` selects, with every
portal upgraded before the new act is asked (an older node refuses an unknown act); and a brit release. It also
moves the crate's boundary from recognition to authority (act.rs:8-9; lib.rs:33-34). Cross-device grants belong to
that station, not this stage: a grant approved on whichever of his devices he is at names exactly one recipient
device; the recipient admits it only when its own roster fold shows both devices bound to the same steward; carry
show verifies the approval against the device it names as issuer. At most 24 hours; a revocation crosses as a new
record; a recipient that has folded no head of the issuer within berth's `freshness_s` takes no new carries.

## The record a carry act leaves, and the trace

| Record | Names | Trace to the steward |
|---|---|---|
| carry claim (crosses) | actor empty; steward = human:matthew; signer = the device did; `env:runner=<did>`, `env:grant=<commitment cid>`, `env:carry=<id>`, the miss, commit, closure | the grant clause names the steward and the session that recorded it |
| gate verdict (`gate-verdict@1`, crosses) | the device signer, the closure, `env:grant` | same |
| feedback item (device-local) | `participant` = the steward; detail key `grant` = `clause:<cid>`, the clause CID with its kind prefixed (the feedback contract rule of 2026-11-28: a CID that is neither a feedback nor a flow record is written `<kind>:<cid>`, because retention reads any bare CID as a reference the store must hold), and `commitment` = the Commitment CID, bare, since it is a flow record; `EPR_FEEDBACK_INVOCATION` = the carry id | its closing rule reads `participant` |
| algedonic observation | `carry-unanswered@1`, `carry-grant-expired@1`, `carry-grant-unverified@1` (the clause and the Commitment disagree) | each needs a declaration in the measure registry, a bound and a named reader, and a slot in the headline, which today renders a closed set (report.rs:100-140, 2367-2385): both are in the carry-watch slice. A measure with no reader is not declared (proposed, below) |

The readers and bounds proposed for the two measures slice 3 declares (`carry-grant-unverified@1` is declared
by slice 1b). `carry-unanswered@1`, value 1 per carry that declined `unanswered` or whose answering session went
away mid-carry: read by the steward in the carrying device's start headline, where it tells him that his grant
is idle for want of an open session with the wake armed; bound hard 1 (the first shows). `carry-grant-expired@1`,
value 1 per grant that reached `validUntil` while a miss it covers was still waiting (an expiry with nothing
waiting records nothing): read by the steward in the same headline, to decide whether to grant again; bound hard 1.

The answering session is in none of these records (sessions are replaced; the grant resolves who answers now),
and the device did appears only on what leaves the device.

`epr flow carry show [--device <did>] [--carry <id>]` (slice 4, not built) answers from the folded carry claims: the runner, the
steward, the grant (decoded, its CID recomputed, the clause's session and time), its expiry, the miss, commit,
closure, since when and the outcome. **Who answers now** is not in those records, so carry show reports it only
on the carrying device (from its berth state); from another device it says so and names the device to ask.

A **lander** checks the grant before reusing a carried verdict: a verdict whose grant is expired, void or does
not cover the project is not reused, and the lander runs the gate itself. Without that check the grant would be
accountability only.

Found while planning slice 2b (the integrator, 2026-11-28), and binding on slices 2b and 3:
- **Where the check goes.** Not `gate-carry.mjs`, which is the second-seat carrier (its collect always answers
  basis `computed`, gate-carry.mjs:359-370), but the reuse decision: `decideReuse` (gate-runner.mjs:211-244, one
  call site :1742, the Task path too) and `reusableHit` (gate-evidence.mjs:734-781), on both branches.
- **On the recording device a carried verdict is the device's OWN green.** held-tool-watch runs the carry as a
  plain `just gate` (held-tool-watch:1230, :1477-1480), recording is on by default, the attestation is written
  under this repository's brit key, and a later lander takes the own-green branch (gate-evidence.mjs:760-765);
  `epr peer verdicts` drops own rows (peer.rs:2105-2107). So the check cannot rest on a verdict being a sibling's.
- **Nothing writes `env:grant` yet: 2b defines the producer contract slice 3 writes to.** The `gate-verdict@1`
  slots today are project, closure, commit, success, seconds, attestationId and observedAt
  (gate-evidence.mjs:1165-1187); there is no agentId at the pinned brit (build put prints a bare CID, so
  buildPutIdentity sets none), observedAt is absent when the read-back attestation does not verify, and a
  verdict carrying two agentId slots is a mismatch the lander refuses, and the carry claim is `flow intend --carry … --valid-for` with no grant.
  `emitGateVerdict` adds `env:grant=<commitment>` and `env:carry=<claim commitment>` when the carrier exports
  `GATE_CARRY_GRANT` and `GATE_CARRY_COMMITMENT`; the verdict note uses the runner arm (`epr flow note --runner
  <did>`); the carry Cite carries `env:grant`, `env:runner` and `env:exec_root`. A verdict that names its own
  grant also closes a fold race: a verdict folded before its claim would otherwise read as no carry.
- **The ref checked is the MISS's, not the landing's.** The landing ref is always `dev`, which no grant may
  cover; the miss carries `env:ref=refs/heads/self/…` (misses.rs:28, :302).
- **Valid when recorded, not when read.** `verify-grant` judges expiry at the moment it runs
  (`validate_grant_clause(…, Utc::now())`) and gives validFrom and validUntil only inside detail strings, so
  "was the grant valid when this verdict was recorded" cannot be read from its output. 2b adds an as-of time
  through `validate_grant_clause`/`verify_one` and a read-only `epr flow carry admit-verdict --project P
  --closure K --commit C (--device <did> | --own) --json` with a closed list of admit and refuse reasons.
- **No glob port.** Coverage and timing are decided in Rust, with the one `glob_matches`; the JS side
  (`gate-grant.mjs`, wired into `decideReuse`) calls the Rust and never filters a red; anything unreadable
  refuses and the gate runs. The Rust must be the head epr on every lander device before the JS lands, or every
  sibling green is refused there.

## The carrier record: what the trusted carrier writes after the recipe exits

Found while planning slice 2b and settled with the integrator on 2026-11-28; the integrator's derivation, not
the steward's ruling. The findings behind it are on two pages in `genesis/docs/superpowers/sprints/`
(2026-11-28 carried-verdict producer seam; 2026-11-28 GATE_ROOT coverage).

**Why the verdict alone admits nothing.** A carried run today executes the candidate's own gate runner in the
candidate's worktree, and that runner writes the `gate-verdict@1` note and puts the brit attestation, with the
device user's rights (the brit agent key is a 0600 file that user can read). So a `grant=` slot on a verdict
is a claim the candidate could have written itself. The lander (2b) therefore admits a granted verdict only
against a **carrier record**, written by the trusted carrier, and matched field for field.

**The record.** A `dev-landing@1` Cite whose resource is the carry claim's Commitment, classified
`dev-landing:carried` with reason `carried`, built by the landing module's one event builder (as the carry claim
and the grant Cite are). To cross, `carried` must be in `KINDS` and in `berth.channel.crosses` (without it no
record crosses and every sibling answers `no-carrier-record`); the writer's stack adds both (below). Its env
slots, each AT MOST once, are the ones the lander's parser and producer contract define in
`elohim/eprfs/epr-cli/src/flow/carry/admit/carrier.rs`, the one definition of both sides: the writer builds the
record through a constructor there, whose slot names are the same constants the parser reads: `grant` (optional; a CID when present; absent when
the run was under no grant, which the lander refuses), `project`, `closure` (the key the carrier recomputed from the trusted side), `inputsHash` (the attestation's
signed `inputsHash` as the carrier read it), `commit` (all required), `builtAt` (required, RFC3339) and `agentId`
(required, the signer's key id), both also read from the attestation's signed body, `machinery` (required: `exec-root` or `candidate`), `execRootCommit` (required for
`exec-root`, optional for `candidate`; 40 or 64 lowercase hex), `exitStatus` (required, an integer) and
`exitedAt` (required, RFC3339). A record with a missing, repeated or malformed slot is refused as
`carrier-record-malformed`; so is a run with no attestation found, since `builtAt` and `agentId` are required.

**How each slot is filled, and from where.** Every value comes from the trusted side:

- `exitStatus` is the exit the carrier observed from its own child process, never one read from a file.
- `exitedAt` is the carrier's own clock at that exit (RFC3339 UTC). The lander judges the grant as of
  `exitedAt` and refuses a verdict whose stated `observedAt` is later, so a recorder cannot back-date.
- `closure` is the key the carrier recomputed with trusted code before the run (held-tool-watch's
  `recompute_closure`), never the key the candidate's runner printed or put. `inputsHash` is a separate slot: what
  the attestation's signed body says. The lander requires BOTH to equal the requested closure; an `inputsHash`
  that differs is the latest-put-wins case below and refuses.
- `builtAt`, `agentId` and `inputsHash` come from the attestation's SIGNED BODY, read by the carrier after the exit
  with this device's brit from the trusted root: `brit-build-ref build get --step gate:<project> --commit <commit>`
  (the step is `gate:<project name>`, `attestationStep` in `gate-evidence.mjs`). How the lander matches them, as
  corrected by the integrator on 2026-11-28 after its reader opened the producer code:
  - `agentId` is compared ONLY when the verdict itself carries an `agentId`. Today none does: at the pinned brit
    `build put` prints a bare CID, so `buildPutIdentity` sets only `attestationId`. The comparison becomes live when the gate's put
    call uses `build put --json` (brit 0.3.15, taken by the brit lane on 2026-11-28; it prints `{cid, agentId,
    builtAt, step, commit}`), so the verdict carries `agentId`. Switching the call is producer work in this stack:
    a gate-evidence change of the governance class that needs a second-device run.
  - The verdict's `observedAt` is `builtAt` truncated to whole seconds, so the lander floors the record's `builtAt`
    to the second and requires equality. A verdict has NO `observedAt` when the read-back note does not verify,
    its `inputsHash` differs from the key, or `builtAt` does not parse (`recordEvidence`; it never falls back to
    the current time). Such a carried run is refused `no-recorded-time`: an honest refusal, fail closed.
  - `observedAt` must be at or before `exitedAt`. No attestation CID is compared (ruled on 2026-11-28: the signed
    body's own fields now; brit printing the note's CID so a CID could be matched too is backlog row 140).
  Why not the CID: checked on the author's device on 2026-11-28, `build get` prints the note's view (its signed
  body, epoch, key and signature) and no CID, while the verdict's `attestationId` is the CID the recorder's `build
  put` printed.
  The latest put wins: the note at a commit is the newest put for that step, so a later run of the same project on
  the same commit replaces it (on that device the orchestrator note at `00dd77df` carried inputs hash `0247e494…`
  while its verdicts named closures `43953985…` and `6bd34e04…`). So the carrier reads the attestation
  immediately after the exit, while it still holds the cargo seat. If the `inputsHash` it reads differs from the
  closure it recomputed, it writes the record anyway with what it observed, and the lander refuses it.
  The attestation is still PUT by the candidate's recorder, so its fields are what the candidate placed; they are
  usable only because the carrier binds them to the exit it observed and the closure it recomputed.
- `machinery` says `candidate` until the runner work of the GATE_ROOT page makes a carried run execute the
  exec root's gate machinery; until then every record is refused, honestly, and nothing is admitted on a promise.

**When it is written, and how the lander reads it.** A verdict is CARRIED when a carry claim from that device (its
project and closure, and its miss naming the commit) or any carrier record naming the commit and closure exists,
whatever the verdict says about itself; so a recorder that leaves `env:grant` off a verdict does not escape the
granted path. A carried verdict is judged as of `exitedAt`, and a verdict whose `observedAt` is later refuses. The
lander refuses `no-carrier-record` without a record; any record for the run with `candidate` machinery or a
non-zero exit refuses, whatever another says; and records that agree but differ in `exitedAt` refuse. So: exactly
one record per run, for EVERY carried run, pass or fail, written after the exit; ALWAYS, even when the grant has
expired or been revoked by then, because the record is the trusted statement that a carried run happened and how
it exited, and refusing an expired or revoked grant is the lander's decision by the record's own `exitedAt`, not
the carrier's silence (the integrator's call, 2026-11-28). `epr flow carry admit-verdict` exits 0 to admit, 1 for a
decided refusal (its JSON still printed) and 2 for a usage error or an unreadable log.

A closure carried RED once at a commit is not admitted as carried at that commit (enforced:
elohim/eprfs/epr-cli/src/flow/carry/admit/carrier.rs, `judge`): the any-nonzero rule spans claims, so a later green carry of the same project, closure and commit is refused too. That is by design: a red
and a green for one closure is a flake, and the lander runs that gate itself. `execRootCommit` is checked for
format only (40 or 64 lowercase hex), against nothing.

**The writer.** `epr flow carry record <carry claim> …`, beside `verify-grant` and `admit-verdict`, writes the
record; held-tool-watch calls it with the device HEAD epr after each carried run it saw exit. Both land with
this page, on the integrator's stopped-slot parser (dev 684bf4b268). The verb parses the event it built before
appending, so it cannot write a record the lander calls malformed; its provider is the steward slot, else the
runner, as for the grant's void; and its time is the carrier's `exitedAt`. The record must name the claim's own
project and closure and the commit of the miss the claim names, or it is refused; one claim is one run, so a
second differing record on a claim is refused whatever its `exitedAt` (an identical replay is a no-op); an
`exitedAt` more than 30 s ahead of the writer's clock, or a `builtAt` later than `exitedAt` when one is given,
is refused; and the runner is this device, read from the device key, not an argument (enforced:
elohim/eprfs/epr-cli/src/flow/carry/admit/carrier.rs, `write_record_once`).

A run the CARRIER stopped (it yielded to a landing, a cargo seat or an interactive gate; it was switched off or
its parent exited; its deadline passed; its supervision failed) is recorded like any other, with one more slot,
`stopped`, from a closed set: `yield`, `switch-off`, `deadline`, `supervision`; any other value is malformed. A
stopped record is refused as such (`carrier-stopped`), and the lander keeps it out of both cross-run rules
(any-nonzero, and differing `exitedAt`), so a yielded carry does not poison the next one (the integrator's
ruling, 2026-11-29; enforced: carrier.rs, `judge`). A verdict is paired with an agreeing clean record before
any stopped one: a carrier that read the attestation after a run it stopped would read the latest put, so a
stopped run that did not reach its own put could carry a clean run's `builtAt`, and pairing it first would refuse that clean
run's honest verdict. For the same reason the carrier states no attestation for a run it stopped, and reads
none. `stopped` is the carrier's own word, and as forgeable by code with the device user's rights as every
other slot (the non-boundary below). With `stopped` or a non-zero exit, `inputsHash`, `builtAt` and `agentId`
are optional, so an honest red whose attestation could not be read is not called malformed; at exit 0 with no
`stopped` they stay required, and their absence is the anomaly the lander names. One rule decides that for the
writer and the parser alike (carrier.rs, `attestation_owed`).

The one carried run that leaves no record BY DESIGN: one whose stop or close the carrier could not confirm
(held-tool-watch's `gate_settled` false). No exit was observed, so there is no exit to state. Two more leave
none, as failures and not by design: a run whose stop reason the carrier cannot map to one of the four words,
and a run whose record the verb refuses or fails to write (an exit 0 whose attestation could not be read, a
clock more than 30 s ahead, a record that does not match its claim). In every one of these the claim is kept,
and a carry claim from that device naming the commit and closure still makes any verdict of that run carried,
which the lander then refuses `no-carrier-record`.

**A forged recorder.** A verdict claiming success beside a carrier record with a non-zero exit is evidence that
the recorder lied. The carrier, which saw the exit, writes that as a breach record; the read-only lander only
refuses. Designed here, not in the first commit.

**What the record is not.** It is a statement by the trusted carrier, written to the same flow log that the
recipe's user can also append to. It is not a boundary against code running with the device user's rights:
the recipe could append a forged record of its own while it runs, and the duplicate rule above makes such a
forgery refuse only when it disagrees with the carrier's own record. The boundary against that code is the
recipe's execution envelope (an ark Task with real isolation), which does not exist today (`ark task run` gives
`Isolation::None`); until it does, this record narrows what is admitted and is accountability, not containment.

**Revocation on a sibling.** The lander reads an optional `revoked_at` slot (RFC3339) on a folded grant Cite and
refuses `grant-revoked` for an `exitedAt` at or after the earliest. Nothing writes that slot. Since 2026-12-25 the taking back crosses as a
`grant-end` event that names the Commitment, the kind that also ends a landing grant. `epr covenant record --kind revokesClause` writes one
for each grant of the clause, and `epr flow grant-end` writes one on any admitted device. It is read as another revocation time: the
earlier of the time that it states and the time by which this device had it. A run that is still going under the grant is stopped, and is
recorded as stopped. Adding the clause's party to the grant Cite is still a follow-up to slice 1b.

## The live agent that answers for it

*Since 2026-12-25 a job covered by a live grant runs without this acknowledgement (decision 3, amended). This
section describes the attended form.*

His "in communication with a live agent", made checkable (today proved twice that a moored session with a
follow can sit for hours without reading a note). Nothing starts or keeps alive an answering session for the
carrier: it is any session Matthew has open on the carrying device, moored by the start hook, that arms the
`berth inbox --wait` wake and acknowledges the carrier's notes. With none, carries decline. The answering
session is **on the carrying device** (a berth
acknowledgement is visible only on the reader's device), and a carry claims only after that session has
**acknowledged** the claim note within 120 seconds (decision 3).

What acknowledges is an explicit REPLY, not a read: a printed note is not an answer, and decision 3 is about a
live agent that can answer (the integrator's derivation, 2026-11-28, not the steward's ruling). The answering
session replies `berth say --session <S> "carry-ack #<dseq>"`, naming the claim note by the `dseq` that `berth
say` printed for it (local and exact, because the reply is on the same device as the note). carry-watch accepts
a reply only when all of these hold: it names that claim note's `dseq` exactly; it was said after that note and
within the 120 s bound; and the session that said it passes the same check as a voider (a live session envelope
on this device with an actor claim: the code reuses `validate_voiding_session`, not a second liveness rule). One
reply acknowledges one claim: there is no standing or wildcard acknowledgement, and a reply naming an unknown or
already-settled `dseq` is ignored, not an error. Admitted residual, as everywhere else in this design: any process
of the same user can say a note as a live session, so a reply proves that a process on this device answered in
that session's name. Whatever tells an agent to reply (the answering session's skill or hook text) must say what
replying commits it to: it answers for the carry, so it must be able to say what is being carried and under which
grant (it runs `carry show` first); otherwise agents reply by reflex and the acknowledgement means nothing.

`berth acked --session <S> --note <dseq>` (slice 3's berth half) is only the cheap pre-check before waiting for
a reply: it exits 0 once reader `main` of that session has acknowledged printing the note (for a `--follow` or
`--wait`, a write to its pipe or file; for the hook's reader, its receipt in that agent's transcript), and a
subagent's reader, a plain `berth inbox` or any other reader does not count. berth refuses a `dseq` that is not a
note addressed to that session. No acknowledgement in time declines the carry, recorded. If the answering session goes away
mid-carry, the job in flight finishes (it holds a seat and a worktree; stopping it would waste the work without
making it safer) and records `carry-unanswered@1`; no new carry starts until an answering session acknowledges
again (step 3 below is that check). The reply needs no address for the carrier, since carry-watch reads what the session said on its own
device. Only the claim note itself needs routing to an answering session: `carrier@<device>` is new berth work for
that alone, listed below.

Three cases a stranger asks about. When several sessions are open on the carrying device, the first whose reply
carry-watch accepts answers for that carry. A grant voided (revoked, or failing its check) while a carry
under it runs is treated as an expiry: the carry finishes and records, and no lander reuses its verdict. Two
devices each holding a grant for the same miss: a claim on a miss that another device's unexpired claim already
holds is refused, but only when that claim has already been folded here (flow/carry.rs, `decide` returning
`AlreadyCarried`, :373-394). Two devices that claim inside one exchange window each succeed. So after claiming,
carry-watch waits `CARRY_RACE_WAIT_S` (30 s, proposed; every carry pays it in wall clock) and re-reads the fold;
if another device's claim on the same miss is now folded, the loser releases with a declined claim, reason
`raced`, before fetching anything. The tie-break is total and the same on both sides: the earlier claim time
wins, and equal times go to the lower device did, so exactly one releases. This is best effort: when the exchange
is slower than the wait both still run, their verdicts agree, and the cost is one gate's wall clock. The slice's
test folds two claims in each order and finds one survivor (the integrator's derivation, 2026-11-28, not the steward's ruling).

*What was built, 2026-12-25.* The 30-second wait was not. The tie-break follows the code, not the paragraph
above: the claim with the lowest commitment CID keeps the miss (`flow/carry.rs`), so `carriedBy` in
`epr peer intents` now names each claim's commitment. A carry that no session acknowledged reads the claims once
more right before its gate starts, after the fetch and the install, and declines `raced` when a sibling's claim
goes before its own. A claim that arrives later than that, or from an epr that names no commitment, is not seen,
and then both devices run the gate.

## One attribution resolver

The read feedback capture needs and the carrier needs are one: for whom does this act, and under what
authority, from files only (the session envelope and claim, the roster, and the grant Commitment read from the flow sidecar without taking its lock), within capture's 2 s
and without the store lock. It is the existing resolver extended, not a second one beside it. A read that
cannot resolve refuses the ACT (the carrier does not carry), not the record of a problem: capture stores an
unresolved one as "no participant" within its 2 s, so a tool's report of a problem is not lost.

The same gap already exists in a landed store: of the eighteen `epr feedback` write acts, nine take no named actor
(capture, ingest-genesis, record, drain-spool, link, repair, reclaim, migrate, qualify), an ordinary append can
start a reclaim with no actor named (generation.rs:437-440), and where `--as` is required the check is only that
it is non-empty (mod.rs:285-290): nothing under the feedback code calls `parse_acting_participant` (actor.rs:321),
so `service:jenkins` passes as an author (the feedback lane's acts table,
`genesis/docs/superpowers/sprints/2026-11-27-feedback-contract/fc5-acts-and-authority.md`, confirmed by an
independent reader). It is cited here, not fixed here.

## The carry-watch, its isolation, and which commits it may run

- `epr flow carry-watch` (slice 3, not built) is an ark `processes[]` child under `epr device supervise`. It finds misses by polling,
  as `held-tool-watch carry` does today: it reads the device fold with `epr peer intents --json` every 60 s
  (`DEFAULT_CARRY_EVERY_S`), takes at most one miss per pass, and between passes holds nothing. Correction to the first
  draft: the supervisor does not hold `device-ark`; the session that runs `epr device supervise` claims it
  with a TTL, and the sessionless path refuses (supervise.rs:1434-1462; berth:4030 "no P1 session"). A cargo
  seat held under a grant with no session is therefore a **new berth holder kind**, scoped to `cargo`: its
  holder names the grant's Commitment CID and the carry-watch pid instead of a session, and it is live while the
  grant is valid and that pid is alive (berth's existing pid-liveness check). Its record (slice 3, not built):
  `{"kind": "grant", "commitment": "<cid>", "pid": <n>, "since": <time>, "ttl": <s>}`, and berth is to refuse
  that holder for any resource but `cargo` (slice 3, not built).
- **What today's carrier inherits, and why carry-watch must not** (found on this device 2026-11-28). The
  `held-tool-watch run` that holds today's carry pass is spawned detached by the `held-tool-ensure` hook from
  whichever session's tool call first finds its lock free, with that session's environment minus `GIT_*`, and it
  keeps that session's name after the session ends (on the author's device, a runner started 2026-11-26 still
  carried the starting session's `CLAUDE_CODE_SESSION_ID`). Its cargo seat names a synthetic berth session
  `held-tool-carry-<pid>` (held-tool-watch:1356, :1088), which berth refuses ("no P1 session"), so on that
  device no carry has run: the one attempt declined there. NOT verified: what its `flow intend --carry` (no
  `--session`) resolves to from that inherited environment, so whose act a carry claim records today is open.
  carry-watch is an ark child with no session, takes
  its seat as a grant holder, and names no session on any record it writes.
- **Where a grant claim can run** (af390054e, read from the code). A grant claim from inside a
  contained shift is refused, never forwarded: the shift-lease proxy admits only `--session --class --ttl --note
  --offline-ok` on a claim (shift_lease.py:26) and requires the guardian's own session, and berth routes every
  call there while `ELOHIM_SHIFT_BERTH_*` is set; carry-watch runs under the host's device supervisor, not as a
  shift guest.
- **What another device can see** (b747846a3). A main checkout can also be the store its peer serves.
  Berth keeps the grant's claim, renew and release in the local audit. It emits each observation with
  `reason:grant-local`, which the existing channel policy excludes, and retains the original verb in
  `env:kind`. An ordinary cargo takeover or override can still cross with the prior grant identifier removed.
  The updated peer also filters older records carrying those identifiers when serving or receiving them.
  A device that already received a record retains its copy. A device running the older serving-peer
  binary needs the peer update to protect its historical records.
- **An older berth does not know that holder, and reads it as free.** `holder_is_live` (berth:1610-1618) ends
  in `is_live(mooring(holder))`; a grant holder has no mooring, so an older berth reads it as NOT live, takes the
  seat, and `berth reap` (berth:1351-1389) deletes the lease. The berth on PATH is the main checkout's copy, one
  per device. So carry-watch refuses to start unless the berth on PATH reports the grant holder kind (a
  capability report berth gains in this slice), naming the cure: the device's main checkout predates slice 3.
  It probes at start AND before each seat claim, because the berth on PATH changes when the main checkout moves.
  No second kind of liveness is added for the transition: a sessionless mooring that an older berth would read
  as live was considered and refused, because it would sit outside the envelope guard (the integrator's derivation, 2026-11-28, not the steward's ruling).
- **The bounds he accepted, each with where it is enforced, in this order.** Every refusal records a declined
  carry claim: the same carry-claim record with `env:declined=<reason>`, which crosses like any carry claim and shows in `carry show`. An older
  epr ignores the `env:` tag, so a declined claim also carries a `valid_until` at or before its own time: every
  reader, old or new, sees it lapsed and does not wait on it.
  0. *At record time* (slice 1): a grant longer than 24 hours (`too long`) or whose refs would match `dev` or
     `main` (`shared branch`) is not recorded at all.
  1. *At grant admission* (when carry-watch loads the grant): the carrying device is on the roster standing for
     the grant's steward, the grant names this device, and it verifies as above. Else no carries; reason
     `grant`.
  2. *On reading a miss, before any fetch:* the miss's signer is a device on the roster standing for the same
     steward, and its gate project is one the grant covers. Else reason `signer` or `declined-by-grant`.
  3. *At claim:* the grant is unexpired and its answering session has acknowledged (above). Else reason
     `expired` or `unanswered`. *(Since 2026-12-25 a job that a live grant covers needs no acknowledgement:
     decision 3, amended.)*
  4. *Fetch, with no checkout:* the commit the miss names is fetched by exact id into the runner's object store,
     and must be reachable from a ref the grant names (`merge-base --is-ancestor`). Else reason `ref`.
  5. *A detached worktree, read as data:* as held-tool-watch does today (:47-60, :1064-1090), a detached
     worktree is created with checkout hooks, LFS and attribute filters disabled and checked clean, and the
     Cargo home kept outside it. The closure is then recomputed with the RUNNER's trusted orchestrator code from
     a private execution root (a read-only worktree of the commit `origin/dev` named at the runner's last
     fetch, outside the candidate's tree; trusted because every commit on `dev` passed the full gate when it
     landed, and it is not the candidate's; refreshed at the start of each pass, never during a carry; the
     author's derivation, for slice 3). The commit is resolved ONCE per pass, from the fetch just made, and that
     commit id (not the ref name, which is same-user writable and so movable by a candidate's recipe) is used
     everywhere in the pass and recorded on the carry claim as `env:exec_root=<commit>`, so `carry show` can say
     which orchestrator code computed the closure (the integrator's derivation, 2026-11-28, not the steward's ruling) , reading the worktree as data (the closure includes cargo-derived and directory
     reads, so a key from the object store alone exists nowhere today), and must equal the miss's key. Else
     reason `key`, and the worktree is removed.
  6. *Only then* the vouched-for recipe runs in that worktree. The candidate's code first runs here.
- **What isolates, stated plainly:** `ark task run` gives no isolation today (`EffectiveTier::None` →
  `Isolation::None`, ark core task.rs:666). Only the separate worktree and the disabled hooks and filters
  separate the candidate; its recipe runs with the device user's rights. That is part of the residual below.
- **Residual risk, accepted by the steward ("Acceptable, bounded"):** anyone who can push a branch the grant
  names and get a miss posted by one of his standing devices gets that branch's recipes run unattended under
  the grant, on his own devices, with the device user's rights. Bounded by steps 1-6, the 24-hour expiry and the
  audit trail.
- It yields to any held cargo lease that is not its own, to `dev-integration`, and to an open interactive gate
  run (`gate-live`). Yielding is what slice 2a built into `held-tool-watch carry` (landed in 59725bf2c): before
  claiming, and repeatedly during the run, it reads `berth who cargo` and the open gate-live runs
  (held-tool-watch:1430-1514); if a foreign holder or an interactive gate appears it stops the gate with
  `gate-live stop --now`, which records no verdict, and releases its claim unrecorded (so a stop is not yet
  recorded once: see the known gaps below). A gate-live run left open by a killed `just gate` reads as live until its
  6-hour staleness window passes (`STALE_MS`, gate-live.mjs:25). The lander sets `GATE_LANDING_INTENT` in
  pre-push.
- **`GATE_CARRY_WAIT=on` waits for the lander's grant check.** Slice 2a (landed in 59725bf2c) gives every dev
  gate its landing intent, but `GATE_CARRY_WAIT` stays `shadow` until the lander checks the grant: turned on
  before that, a matched intent could hold a landing up to the wait's hard cap (1800 s) on a carry no grant
  vouches for. It is turned on by a later commit that flips its default, made by the integrator once every
  lander runs an epr with the grant check (the pin lag below has ended).
- **The lander's check has a pin lag:** a lander running an epr older than this change ignores `env:grant` and
  reuses a carried verdict without checking it, until every lander is upgraded. Until then the grant is
  accountability, not a gate, on those landers. It ends when every device that lands has moved its epr pin past
  the grant check (`just status device` shows each device's epr against the head).

## Runners other than a device, and the work they spawn

His call 2: the acting authority "CAN be more than just a device": Jenkins holds an RBAC service grant of its
own to operate on k8s pods, and the containers such a system creates should be "epr-service compliant, so the
accountability is automatically extendable". Derivation (his ruling, decision 5, defers its shape to the first such runner): a **runner** is whatever identity acts
under a grant (a device did today; a system identity such as Jenkins's later). Work a runner spawns (a pod, a
container, an ark task) carries its grant forward: the spawned workload receives the grant's CID and its
parent runner in its environment or labels, its results cite both, and a child grant is a narrowing of its
parent's (a check to build with it: a child naming a project or ref its parent does not cover is refused). Then a result from any depth traces to the runner that started it and to the steward,
without each container being separately enrolled. Not built in any slice here; the first carrier is a device.

## The four conditions every grant must meet, and what is wired today

From his words on Jenkins (~18:00Z, ~18:04Z): (1) results carry the accountability; (2) the runtime can be
asked; (3) it can reach the network to consider and answer. And (4) "its own limits are answerable to the elohim
network". The rest of this paragraph is derivation. For (4) a runner declares its compute and its reach and
whose compute it is and who affords it (his ~18:08Z words: own hardware, a provider, a patron). A declaration
home exists: ark `RuntimeManifest.envelope` (manifest.rs:20-48, 133-150), whose own documentation says a
declaration is not enforcement. **Condition 4 is UNWIRED for both runners today**: nothing observes a carry
exceeding its envelope (`EffectiveTier::None`, task.rs:666; plan row 16: no dispatch reads capacity; measured
today are per-step seconds, the RAM guard and the cargo-seat count), and for Jenkins nothing can detect a result
from beyond its declared reach. Saying a granted Jenkins result "does not count" adds nothing, because
gate-grade.mjs:14-20 already counts sponsored results zero. Wiring it is its own station, F4-limits-answerable in the plan (not started).

## Working postures (defaults until the steward rules otherwise)

- **Narrowing:** a grant may name fewer gate projects than every miss (`"*"` by default), checked against the
  gate registry at issue and at claim; capacity admission still applies on top; a miss the grant does not cover
  is recorded `declined-by-grant`, visible in carry show.
- **Jenkins:** acts under a grant as a runner, not an actor; its results cite the grant. He ruled that a granted
  Jenkins result counts as a sibling device's does (decision 6); until the integrator's follow-on changes
  `gate-grade.mjs`, its shadow reading still lists it apart and counts it zero.

## The steward's rulings on the seven decisions

Ruled earlier: a grant outliving its session and its signed summary crossing without the quote ("Both, quote
stays home", ~18:40Z); no log of his turns ("Approve in the portal", ~20:00Z, which also retired the turn digest);
the first stage being a same-device clause, portal consent its own station ("go with option 2 then", ~22:20Z). A
grant said on one device for another is not possible in this stage.

The seven decisions below were put to him on 2026-11-28 in ethosengine session
`d6cfb7e1-ee3c-4e45-bfb2-ae04ec4b50a3`, as multiple-choice questions, decisions 1 and 4 at about 12:50Z and the
other five at about 13:15Z. For each, what was offered is quoted as shown to him (the option label, then its
description; the recommended option's label carried "(Recommended)"), and what he did was choose one option. He
typed nothing beyond the choice, so the label he chose is the whole of his words for that decision. Each also
keeps the reasoning given before it was asked. One point is not a decision but a gap: whether two devices that
each hold a grant can both claim one miss is not established (above, "Three cases a stranger asks about").

1. **Attribution: the device beside the actor slot.** Asked: "Carrier attribution: you asked that unattended
   carry work be 'visibily the devices'. As designed, a carry record leaves the actor slot empty, names you as the
   steward, and names the device by its signature and an env:runner tag. Putting the device in the actor slot
   itself needs a new participant kind, which makes every older epr refuse the whole flow log until it's
   upgraded, and needs an Edge roll. Which do you want?" Offered: "Beside now, slot later (Recommended)": "Ship
   with the device named beside the actor slot (no roll, no reader changes). Moving it into the actor slot becomes
   its own later station with its roll."; "Beside the slot is enough": "Device named by signature and env:runner;
   actor slot stays empty for machine work, permanently."; "In the actor slot now": "Add the new participant kind
   in slice 1: every epr reader must upgrade first, and it rides an Edge roll." **He chose "Beside now, slot
   later".** The cost of the later move is that work plus a migration of the records written meanwhile.
2. **Ship the first carrier before station F4-limits-answerable.** Asked: "Carrier decision 2: no part of the
   system yet watches whether a carry uses more of the device than it declared (that monitoring is a separate
   station not yet started). This is a different risk from the one you already called 'Acceptable, bounded',
   which was about a branch's code running on your device. Ship the first carrier before that monitoring exists?"
   Offered: "Ship now, say it's unwired (Recommended)": "Carry show states that limits are unwatched. The runner
   is your own device, and every grant ends within 24 h. The limits question bites first for compute someone else
   pays for."; "Wait for the monitoring": "No carrier until that station lands (not started). Meanwhile each
   device keeps running its own missed gates, as today." **He chose "Ship now, say it's unwired".** So `carry show`
   (slice 4) states that condition 4 is unwired.
3. **The liveness standard.** Asked: "Carrier decision 3: how a carry knows a live agent is answering for it.
   Yesterday a session with a running watch read nothing for hours, which is why an explicit acknowledgement is
   proposed." Offered: "Acknowledge within 120 s (Recommended)": "The carrier claims only after the answering
   session acknowledges its note within 120 s, else declines 'unanswered'. A miss it declines is run by the
   posting device, as it is today with no carrier."; "A live wake is enough": "No acknowledgement: a session with
   a running wake on the device counts. This is the kind of watch that failed yesterday."; "Acknowledge within 10
   min": "Same rule, longer bound: a miss can wait up to 10 minutes before being declined." **He chose
   "Acknowledge within 120 s".** The basis offered for 120 s is the author's: the `--wait` wake delivered a note in
   9 seconds when first used, and a session busy in a long tool call acknowledges at its next call.
   **Amended 2026-12-25.** Asked: "May a device run a job for another without a live yes, as long as you've
   already given a permission that covers it?" **He answered "Yes".** The condition put to him: only under a
   permission already given, for the project it names, until it expires. So a job that a live, verified grant
   covers now runs with no session asked, and the 120-second acknowledgement no longer applies to it. The choice
   above stays as history, and as the rule wherever `berth.carry.acknowledge` in the pool policy is not `grant`.
   What replaces the acknowledgement: the device's stops and the grant are read before the claim, again right
   before the gate starts and again before its result is published, and one that cannot be read refuses the
   carry. While the gate runs, both are read once a minute (a slow answer can make that up to about 20 s
   later), and a definite halt or revocation stops it; an answer
   that cannot be read then is left to the check before publication. Neither the gate nor its cargo seat is given
   more time than the grant has left, so the gate is stopped when the grant ends. A gate that ran and left no
   published verdict is declined for that miss and not run again. A stop here is the device's own off switch or a standing halt (`epr flow halts`); that a halt on peer
   landing also stops these carries is this amendment's reading, not something he was asked. A device
   that is only silent is not a stop, as for peer landing: a halt recorded there cannot be seen here until the
   exchange resumes, and the carrier's log names each device it has not heard from. Whether silence should refuse
   such a carry was not put to him. A result whose grant ended or was revoked is not published; before, the carry
   finished and recorded. Each session moored on the device gets one note at the claim, saying which job this
   device will run if its checks pass and under which grant, and nothing waits for a reply. The
   carrier record says `acknowledged=none`. A grant that has expired still leads to `NotCarried`, and the device
   that asked runs the job itself. All else in this design stands.
4. **What a branch glob covers.** Asked: "Carrier grant branch patterns: a '*' in a grant's branch list matches
   across '/', so a grant naming '*' would cover every branch, dev and main included. The carrier is meant to
   carry hand-over (self/) branches; landings onto dev are the lander's job. What should a grant be allowed to
   cover?" Offered: "Refuse dev and main (Recommended)": "Keep the matching, but refuse at record time any grant
   whose branch patterns would match dev or main. Changes nothing in the brit release."; "Keep it as is": "'*'
   matches across '/', and a grant can cover any branch, dev and main included."; "'*' stops at '/'": "A '*'
   matches within one path segment only, so 'self/*' covers 'self/x' but not 'self/x/y'." **He chose "Refuse dev
   and main".** Slice 1 builds it (bound 0 above, reason `shared branch`).
5. **Grant-forwarding for work a runner spawns.** Asked: "Carrier decision 5: work a runner spawns (a pod, a
   container, a task) and the grant it acts under — you asked that such work be 'epr-service compliant, so the
   accountability is automatically extendable'. Nothing in these slices spawns workloads. How should a spawned
   workload carry its accountability?" Offered: "Decide with the first such runner (Recommended)": "No cost now;
   the shape is chosen when the first non-device runner (e.g. Jenkins pods) is built, with it in view."; "Forward
   the grant, narrowed": "As derived: the child carries the grant's CID and its parent runner, and a child's grant
   can only narrow its parent's. Needs a forwarding check in every runner that spawns work."; "Enrol each
   workload": "Each pod or container is enrolled on its own, so the roster grows with every spawned workload."
   **He chose "Decide with the first such runner".** The derivation above ("Runners other than a device") stays a
   proposal until then.
6. **Whether a granted Jenkins result counts toward sufficiency.** Asked: "Carrier decision 6: should a Jenkins
   result run under a grant ever count as evidence that lets a landing skip running its own gate?" Offered:
   "Counts zero for now (Recommended)": "It counts zero until Jenkins's resource limits are watched and
   answerable. That's what gate-grade.mjs does today; a landing still runs its own gate."; "Count like a device":
   "It counts as a sibling device's result does, even though nobody can see the limits of the compute that
   produced it." **He chose "Count like a device"**, not the recommended option.
   What that does and does not change today: `gate-grade.mjs` is a shadow reading with no `on`. It prints one line
   per gate, and it reads against the proposed graded table of the verdict-attestation design, which is a
   proposal, not a ruling. So today the ruling changes what that printed line and the proposed table would say
   for a granted Jenkins result (counted as a sibling's, where it is now listed apart and counted zero); it changes
   no verdict, no reuse and no landing. It would become a rule a landing obeys only when a graded table is ruled
   in. How it sits with condition 4: the page calls condition 4 (a runner's limits answerable to the network)
   UNWIRED for Jenkins, so a Jenkins result counted as a sibling's while nothing observes its envelope is the
   combination the option's own description named. The integrator owns the follow-on (it changes what a gate
   reading counts, the governance class) and will ask him about that combination in its own session before
   changing `gate-grade.mjs`. Nothing in slices 0 to 5 waits on it.
   **He is not settled on it.** About 14:30Z the same day he wrote, as typed: "hey.. just so you know .. I'm a
   little torn about the answer I gave you regarding how a jenkins run can satisfy a gate, because I see
   tradeoffs either way.. but the reason I gave a yes answer there, was because I was thinking about the
   inclusive developer story, where someone with a thin-client like a chromebook or tablet, needs options for
   "offloading" heavy compilation to another device.. and if it actutually would help to dispatch jenkins jobs to
   cover gates, and reduce waiting, if you could work on something else in the meantime. We already give the
   option to skip gates, and land on CI.. and that increases the likelyhood of failing, but if it does succeed
   then that would be nice to feedback.. anyway.. just wanted to let you know I'm not entirely settled on it. I
   think the bigger unlock is the lvi option, where gates could be run on the remote machine on behalf of the
   thin client.. our "lvi" epic.. but there might be cases to offload jobs to test stuff you're not sure about
   ... like compatibility/architectur matrixes or something, so it unblocks other work seems to be the best
   reason for valuaing gate reuse, IF it allows the dev workspace to shorten/incrementalize it's own push
   ladder." And then: "yeah.. the paramid's weren't built in a day.. and I think that's the strongest case for
   enabling jenkins to build incremental gate coverage.. that allows a developer to shorten their own gats, one
   module at a time or something, ideally that grant should enable incremnetal feedback (ie incremental gate
   coverage)". So the ruling's purpose, in his words, is offloading for a thin client and incremental gate
   coverage that lets a workspace shorten its own push ladder, with lvi named as the bigger unlock. He then
   clarified what lvi means here, as typed: "lvi, gates run on a remote machine for the thin client, as the
   bigger unlock.. is about the ecilpse-che like analogue over our p2p-dataplanes (ie.. replacing k8s) for this
   kind of developer workspace." So lvi is the developer workspace itself served over the p2p dataplanes, an
   Eclipse Che analogue that replaces k8s, in which a thin client's gates run on the machine that hosts its
   workspace. The follow-on is to be asked with that purpose in view, not
   built from the option label.
7. **When station F4-portal-consent starts.** Asked: "Carrier decision 7: when should the portal-consent station
   start? It replaces quoted words with your own approval in the consent portal, and rolls the fleet." Offered:
   "After slice 3 has carried (Recommended)": "Start once carry-watch ships and has carried under real grants.
   The risk of an unwitnessed quote stays until then."; "Start now, in parallel": "Begin now, beside slices 1-5.
   It competes with them for the same work, and it rolls the fleet on its own." **He chose "After slice 3 has
   carried".**

## Known gaps in slice 2a, from its review

The integrator's reader passed slice 2a (`self/ethosengine-lander-intent`, 982f1830d, landed in 59725bf2c) as safe
to land and named these; each says where it is to be cured:

- A `just gate` killed by SIGKILL or power loss leaves an open run, and the carrier declines for up to its 6-hour
  staleness window. Deferred: a gate-live change of its own.
- Any other cargo claim, a rust-analyzer check among them, stops a carry each time, and a stopped carry is not
  recorded once, so the watcher may retry and stop again until the miss's wait ends. Slice 3, proposed:
  carry-watch records a stop once, as a declined claim.
- One failed `berth who cargo` read mid-gate stops the gate. Slice 3, proposed: one failed read is retried before
  it stops.
- The mid-gate check spawns two berth reads a second for the gate's life. Slice 3, proposed: carry-watch reads
  berth's state at a slower cadence.
- Untested: main and `self/*` pushes skipping the lookup, `LANDING_INTENT=off`, a preset `GATE_LANDING_INTENT`
  winning, two live intents sharing a Change-Id, and a malformed Change-Id. Slice 2b, beside the lander's grant
  check, in the integrator's code.

## Story first, then slices, and what rolls

Each slice is its own commit. What each needs first, and what it costs to land:

0. **The story and this page.** `genesis/a2o/features/devflow/carry-under-steward-grant.feature`, through the
   blind-reader loop, with this design. No code. Status: ready to land.
1. **The grant, in epr** (epr-cli, the eprfs gate). Needs brit 0.3.13, which is landed (f07f678d8): brit refuses a
   clause kind it does not know (covenant.rs:14-52, the closed kind enum and its `FromStr`) and validates each
   kind's payload (`validate_payload`, :94-115), so the `grantsCarry` kind, its payload, the body's 24-hour check
   and the cross-session list came first. An older brit decodes the clause as unverifiable and lists it so, which
   fails closed. Built in two parts: **1a**, `covenant record --kind grantsCarry` with bound 0's checks, the
   Commitment and its orphan repair, and a read-only `carry verify-grant`; **1b**, the signed `Cite` of kind
   `grant` (with `KINDS` and the policy's `berth.channel.crosses` entry), the attribution case, and verify-grant's
   void, measure and feedback. Status: 1a read and cleared, landing after the Edge roll of 2026-11-28; 1b built and
handed over for its read. Selects the eprfs and orchestrator gates (epr-cli, the policy's crossing list); rolls
nothing.

   In the 2026-12-02 crossing trial, two separately enrolled fixture devices exchanged a genuine signed grant over loopback. Before `49bcbaeef5`, the lander folded the carrier’s claim, exit record and signed verdict, then returned `no-grant`. With the corrected writer, it folded the matching grant Cite and read the same clause and execution time as the carrier. The grant Commitment and private covenant stayed on the issuing device. The verifier then voided a separate Commitment whose project list disagreed with its signed clause. The lander received the void once across a retry and refused that Commitment as `voided`. The valid grant stayed verified. These checks complete the cross-device delivery in slice **1b**. The receiver held neither the issuer’s raw covenant words nor its cargo-lease record.

2. **The lander.** **2a**, the lander's intent and the carrier's yields: LANDED in 59725bf2c. **2b**, the lander's
   grant check: the lander calls `epr flow carry admit-verdict` (as of the verdict's time) before reusing a
   carried verdict, in `decideReuse` and `reusableHit`, the reuse code the integrator owns (corrected while
   planning 2b; it was named `gate-carry.mjs` here). Needs slice 1. Status: not built; the integrator's change.
3. **carry-watch.** Under the supervisor, with steps 1-6, the grant-held cargo lease, the acknowledged answering
   agent and the three measures with their registry declarations and headline slot, together, so no carrier ships
   without an answering agent (since 2026-12-25 a job that a live grant covers needs none: decision 3, amended).
   Needs slice 1 (verify-grant) and, before `GATE_CARRY_WAIT` turns on, slice 2b. Its
   `processes[]` entry in `genesis/orchestrator/manifests/runtime/workspace-device.manifest.json` is an Edge watch
   glob (holochain build-manifest.json:127), and anything under `device-runtime/**` is one too (:126), so it rides
   an authorised roll bundle. The grant-held cargo holder is a berth change in this slice (berth is the agentic
   tools gate). berth runs from each device's own checkout, so a device whose checkout predates the slice does
   not know the holder kind. Corrected 2026-11-28: an earlier draft said an older berth reads an unknown holder as
   held; it does not. It reads it as free and `berth reap` deletes it (above), so carry-watch's capability probe
   refuses to run beside such a berth. The berth half ships FIRST, as its own ref with its own reader (the
   holder kind, the capability report, `acked`), because it must be on the devices' main checkouts before
   carry-watch can start anywhere; carry-watch is a second ref on top. Status: not built.
4. **carry show.** Needs slices 1 and 3. Status: not built. Rolls nothing.
5. **The `carrier@<device>` berth address.** Routing a note to the acknowledged answering session needs a
   resolution rule this page does not give (which session, when several are moored or none is); slice 5 gets its
   own short design. Needs slice 3. Status: not designed.

Station F4-portal-consent rolls the fleet on its own.

## Stations this design is carried by

Reference lines to the stations that carry this design: the unattended carry it rules on (native-dev plan line 820, ruling at line 830) and the grant-bound carry pass and execution-root machinery its slices became (`2026-11-29-carry-watch-and-exec-root-machinery-design.md`).

- [x] **F4-ask-unattended — a device takes a posted miss with no session being told** (serves sprint-lands-each-closure-once)

- [x] **C1 — Give the watcher a grant-bound carry pass. Check grant validity and ref reachability, claim a berth seat, obtain a local agent’s reply, record a decline or stop once, drop inherited session and Git variables, and exclude the older watcher.** (serves sprint-lands-each-closure-once)

- [x] **C2 — Declare `carry-unanswered@1` and `carry-grant-expired@1`. Expose both in the headline alongside `carry-grant-unverified@1`.** (serves sprint-lands-each-closure-once)

- [x] **X2 — Identify the execution-root commit and compare both worktrees with it before and after a carried gate. Keep the candidate’s merge-base check and test that matching the execution root cannot excuse a governance change.** (serves sprint-lands-each-closure-once)

- [ ] **F4-ask — the ask to carry a gate is a record both devices read, raised before the gates, with a bound** (serves sprint-lands-each-closure-once)

- [ ] **C3 — Enrol the watcher as a device-local supervised process, declared on the carrier and not in the base device manifest.** (serves sprint-lands-each-closure-once)

- [ ] **F4-portal-consent — a carry grant is approved in the steward's consent portal with a presence factor only he can give, bound to the grant Commitment and signed by one of his identity's controllers, replacing the same-device covenant clause** (serves sprint-lands-each-closure-once)

- [ ] **F4-limits-answerable — a runner acting under a grant declares its compute, its reach, and whose compute it is and who affords it, in ark's RuntimeManifest envelope, and a carry that exceeds that envelope is observed** (serves sprint-lands-each-closure-once)
