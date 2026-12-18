---
title: The standing read for counting — which principal a signer counts as
id: standing-read-for-counting-principals-design
status: Draft
class: process-meta
process_subdomain: agents
serves: [build-earns-reach-by-attestation]
date: 2026-11-22
context-tier: disclosed
steward: human:matthew
author: "Claude (Fable 5.2), at the steward's direction; integrity-class, ruled by the session model"
refines: native-dev-plane-one-derivation-earned-reach-design
tags: [standing, reach, graduation, principals, roster, collective, mishpat, qahal, brit, integrity]
graduation-trigger: >-
  A storage test in which three keys bound to one human yield one qualifying voice passes through
  `resolve` and `count` of §3, and a record whose brit signer has no binding row is
  reported `unbound-signer` and counted zero by `epr peer verdicts`. Receipts are attached to
  build-earns-reach-by-attestation, which then names its first check.
cites:
  - "native-dev-plane-one-derivation-earned-reach-design | One derivation, earned reach | sha256:0b02026af76a4c60 | path: genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md"
  - "native-dev-tooling-over-peers-plan | Native developer CI/CD over peers | sha256:53f776dbb391476a | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "claim-backed-credentials-and-contextual-authority-design | Claim-backed credentials and contextual authority | sha256:c16fffbadbe818e9 | path: genesis/docs/superpowers/specs/2026-09-30-claim-backed-credentials-and-contextual-authority-design.md"
  - "commons-pool-as-collective-party-design | A commons pool is a collective that is party to its members' commitments | sha256:803fa69bf3735eb9 | path: genesis/docs/superpowers/specs/2026-10-04-commons-pool-as-collective-party-design.md"
---

# The standing read for counting — which principal a signer counts as

This is station F6-standing of the native dev tooling plan. Rulings D4 and D5 of the native dev
plane design say that reach is earned by principals with standing and that graduation carries one
standing proof per counted principal. Neither can be built until something answers one question:
**given a signature on a record, which principal does it count as, and is that principal distinct
from the others already counted?**

**Status, 2026-12-18.** Still a draft. Rulings S1 to S9 below carry the steward's rulings of
2026-12-18 on the eleven questions of the Claude-family integrity review
(`genesis/docs/superpowers/specs/2026-12-18-standing-read-claude-ruling-review.md`, §6, ruled in
its §8). Ten were ruled yes and are written into the rulings, each marked where it amends them.
Question 3, which DNA-side record is the one principal key for link c, is held and open (S3).
Whether this edit settles station F6-standing is for the seat that reads it, not for this text.

## 1. Why this is a narrower design than the one that failed

The claim-backed credentials design (§12, 2026-10-04) failed two reviews. It tried to settle
standing in general: how standing is first made, changed, recovered and made current, for every
use. Its open findings are about change. Old claims replay ("authentic is not current"), a lower
address can be ground to win a fork, and the founding authority's recovery power is named and not
limited. The operator's ruling after the second review was "final by witness": a change of
standing is provisional until a named body witnesses it.

Counting needs none of that settled. It needs a read, taken at one moment, by one act, inside one
space, that the space's own members can check. This design supplies only that read. It does not
say how standing is recovered, who the founding authority is, or what a person alone may do.
Those stay with the general redraft, and §7 lists what this design leaves to it.

Terms used below: a **signer** is a key that signed a record. A **principal** is a person or a
collective. A **space** is the collective whose policy governs a rung of reach. **k** is the
number of distinct principals counted toward that rung. A **rung** is one level of a result's
reach ladder, and **reach** is how widely a result is adopted (D4 and D5 of the parent design).
The **act** is the graduation act: the record that cites standing proofs and proposes a higher
rung for one result.

## 2. Rulings

**S1 — Standing for counting is membership in the space that owns the rung.** A principal counts
toward a rung only as a member of the collective whose policy governs that rung, admitted by that
collective's own roster. No key, device, credential or attestation held by the principal confers
it. This is the existing rule that a holon's authority comes only from its own roster
(`arch-authority-in-integrity` backlog row 19), applied to counting. It keeps the authority with
the network: nobody declares themselves a second principal. The act does not choose which space
governs a rung. The result's own declaration does: the release channel's `adoptionDiscipline`, or
the reach ladder of the artifact class. That declaration must exist before the act, and an act
citing any other space is refused `space-mismatch`. (Amended 2026-12-18, review question 1:
otherwise a builder could found a space, admit members into it and cite it as the rung's space.)

**S2 — The default is "the same", and unknown counts zero.** Two signers are the same principal
unless the read positively shows two distinct members. A signer that does not resolve counts as
nothing and is reported as unresolved. "The same" holds at every link, not only at the member
(S5). The bound this design aims to hold, and no code enforces yet, is that k does not exceed the
number of distinct principals the read can tell apart. It is not that every failure lowers k: a
stolen or wrongly claimed key can add the voice of a principal who gave none, at most once per
principal (§6). (Restated 2026-12-18, review question 10.) Short of that, a failure of this read
lowers k or leaves it unchanged, so an error can delay a graduation and cannot produce one. A
validator cannot see every failure, so S6, S7 and S9 say which failures it catches, which the
witness catches, and where an unresolved signer refuses the act outright because counting it as
nothing would raise k.

**S3 — A signer resolves through a chain of cross-signed bindings, and every link is checked.**

| Link | From → to | Record | State on dev 6934782dc |
|---|---|---|---|
| a | record signer → device `did:key` | a roster row signed by both the device key and the clone key, in the two-halves shape of `Binding` (`sig_a`, `sig_b`, a nonce), read under `endpoint_admission`'s conflict rule. (`PeerEndpoint` is signed by the device alone and is not a precedent for the second signature.) A brit signer that `epr peer verdicts` reports as `channel-claim` has no link a and resolves `unbound-signer` | Missing for brit: its signer is a separate key per clone (`brit-build-ref/src/git_dir.rs:35`) and no row binds it. The iroh NodeId is bound by `PeerEndpoint`, signed by the device alone |
| b | device → `human:<handle>` on one chain root | `ParticipantRow::{Genesis, Binding}`; read by `standing_human_pinned` (`elohim/epr-rea/src/participants.rs:1125`; at 1291 on dev c3ef1baefd) | Built. Proves which handle a device speaks for. Proves nothing about distinctness |
| c | handle and chain root → Holochain agent | one DNA-side principal key, not yet chosen: mishpat's `DeviceBinding.intent.identity_root` under the `binds-identity` commitment (`device_enrollment.rs:84`), or imagodei's `AgentKeyToHuman` link to a `Human` entry. Held (question 3, below) | Both built in the coordinator. Neither authenticated in an integrity zome |
| d | agent → member of the space | qahal `Membership{member_cid, member_kind, collective_cid, sponsor_cid, withdrawn_at}` (`qahal.rs:37`) | Built. No reader uses it for counting |

Link a is the first refusal station F6-probe found. Of the two ways to close it, this design
rules the binding row and not a change of signing key: brit keeps one key per clone, and a clone's
key counts only while a row signed by both that key and the device key names it. A clone with no
row signs records that are valid and count zero. A signer that is named by two or more binding rows,
none of which is effectively contested, resolves `contested` and counts zero; the roster has no revocation
row kind, and a device is retired by an effective `Contest` (participants.rs:80-92), so "not
effectively contested" is the test. Records are deduplicated before principals are: one record
counts once, whoever's proofs point at it.

The `channel-claim` label is weaker than link a. `epr peer verdicts` prints it when a device's
channel record names a brit signer in `env:agentId` (`epr-cli/src/peer/verdict_derivation.rs`);
only the device signs that claim and the key does not, so one device can claim another's key.
It is refused as link a for counting. It stays usable for reuse between one steward's own devices
(`genesis/orchestrator/gate-evidence.mjs`), which counts nothing. (Amended 2026-12-18, review
question 8; the table's link a row and the sentence on `contested` were corrected the same day
from the review's §1, S3.)

Link c is held. Question 3 of the review asks which DNA-side record is the one principal key:
mishpat's `identity_root` or imagodei's `AgentKeyToHuman` to `Human`. The steward held it on
2026-12-18 and did not rule it, because it commits a DNA choice; it is decided when F6 proper is
designed. Until then the design names both and chooses neither. Station F6-k1 codes to the
resolver interface of §3 and needs neither answer.

`tally` reads the other direction. Its voices are Holochain agent keys (`uhCAk…`) from the
`AttestationToSubject` link walk, and links a and b do not reach an agent key. So the storage count
needs link c read backwards, from agent key to principal, which is a coordinator-side read of the
conductor's DHT, not a roster read (§3).

Links a and b are roster rows that travel by git, so no validator can fetch them by address. The
act carries them inline, and a row left out (a `Contest`) is invisible to the validator. S7 gives
that check to the witness.

**S4 — Only `Person` and `Collective` members are counted.** A `Membership` whose `member_kind`
is `ElohimAgent` never counts, and neither does any agent, device or runner acting under a grant.
A principal counts only through a record it signed itself. An agent working for a principal on
that principal's own device signs with the device key (`participants.rs:858-860`: "A witness agent
signs from the device key"), so its record resolves through links a and b as the principal's own
record, with no grant needed. A grant that a record cites is a fifth cited link: authored by the
issuer, scoped to the kind of work the record is, and current under S7. The existing shapes for it
are mishpat's `delegates-compute` commitment and the native carry grant; `StewardshipGrant` scopes
device capabilities and has no field for a kind of work. A record whose grant is absent, out of
scope or not authored by the claimed issuer resolves `grant-invalid`. A sponsored runner or carrier
acting under a grant counts zero: its record is evidence of a run and not a voice, and it does not
stand in for its sponsor. `Uncounted` gains the reason `sponsored-runner`. A cited grant still
names whom the actor represents, which S9's exclusion of the builder reads. (Amended 2026-12-18,
review question 2, which restates the steward's standing ruling that a sponsored runner counts
zero. The earlier text said a runner's record "counts as its sponsor, once", which would let a
runner add its sponsor's voice without the sponsor acting.)

A signer resolves to exactly one member of the space. A `Collective` member counts only through an
act of its own steward under that collective's roster, never through any one of its members'
devices. (How a steward's act for the collective is told from that steward acting for themselves
is not encoded; it is open, §8, still open after round two.) A `Person` counted directly excludes every collective they belong to from the same
count, and a collective counted excludes its members. The exclusion needs the whole overlap, and
the acting steward cannot be trusted to cite it: a `Membership` is one edge and records nothing
about completeness (`imagodei_integrity/src/qahal.rs:37`), so citing a person's membership in the
space and a collective's, while omitting the person's membership in that collective, would evade
it. The witnessing body of S7 certifies the complete overlap closure for the counted members, the
validator applies the exclusions to that certified set, and an act without a certified closure is
refused.

**S5 — Distinctness needs the space's admission, and admission alone is not enough.** Two counted
proofs are distinct principals only when the space admitted two members, each by a sponsor who is
already a member and who authored or countersigned the admission, *and* the proofs name different
chain roots at link b, different principal keys at link c (an identity root or a `Human`,
whichever question 3 settles on), and neither key is superseded by the other under a
`KeyRotation` or `DeviceIntent.supersedes` the act cites. Proofs that share any of
these are one principal and count once. (Amended 2026-12-18, review question 4. The earlier
heading, "Distinctness is the space's admission and nothing else", overruled S2: a `Person`
member's `member_cid` is an agent key (`qahal_coordinator.rs:60-61, 79-80`), so one human with two
devices, a rotated key or a re-enrolled device held two members and counted twice, which is the
case F6-k1 exists to prevent.) Today `Membership` validation is pure data, requires a sponsor only
for the `Steward` role and accepts the literal `founder` (`imagodei_integrity/src/qahal.rs:91`), so
a membership naming a real member as sponsor can be authored by anyone; §5 item 3 is what makes
this ruling true, and until it lands a membership resolves `unauthenticated-membership`. Beyond
the shared roots and lineage above, the read does not judge whether two members are two humans.
That judgment is the space's, made at admission and open to challenge there; a person who founds
a second chain root and a second identity root and is admitted twice still counts twice (§6). A
space that wants more (a humanness attestation, a witness in person) states it in its own policy,
and the graduation act checks the policy it cites.

**S6 — A standing proof is a set of records a validator re-reads for authenticity, never an
assertion.** For each counted principal the graduation act carries: the record's signer; links a
and b inline; links c and d, any grant, the `Membership` and the space's `Collective`, each as a
signed record (which record link c is stays held, S3 and review question 3). These sit in a bounded proof bundle, and its digest is in the act. The act's
validator lives on the elohim DNA and cannot fetch records held on imagodei or mishpat
(`must_get_*` takes an address alone and reads the validating cell's own DHT), so it checks each
record's author signature and the shape of the chain, and nothing about validity on that record's
own DNA. The witness of S7 certifies that validity, and also currency. The validator re-derives
the principal from the bundle. It refuses the act when any link is not authentic, when a
`Membership.collective_cid` is not the space the result's prior declaration names (S1), when two
proofs resolve to one principal (S5), or when the builder's own signer does not resolve (S9).
(Amended 2026-12-18, review question 6: the act stays D5's kind on the elohim DNA rather than
moving onto imagodei. The earlier text had links c and d fetched by address, which a validator on
another DNA cannot do.)

The bundle is held at the space's own reach, and only its digest rides on the public attestation.
Each counted principal's own signed record is that principal's consent to be correlated in it: the
bundle links a principal's brit key, device key, handle, agent key and membership, which is a
correlation across namespaces and a disclosure of who belongs to the space. (Ruled 2026-12-18,
review question 7.)

The validator checks authenticity and nothing about currency. A withdrawal is an update on the
`Membership` create (`qahal_coordinator.rs:716`), and an integrity zome has `must_get_*` only, so
the create it checks, fetched or carried in the bundle, always reads as never withdrawn. The same
holds for a superseded device binding and for a roster `Contest` the steward did not include. The
acting steward chooses which
records to cite, so the validator alone would let the steward decide who counts.

**S7 — Currency is the witness's alone, and a provisional act confers no reach.** The space's
named witnessing body checks what the validator cannot: that each cited membership, binding and
grant is current when it witnesses, that no contest or revocation was left out, and that the
cited records are the whole of what the space holds for those signers. Until it has witnessed,
the act is provisional, readers ignore it, and the result's reach is unchanged. The body is not
the acting steward's to choose. It is named by a witness policy the space authorised before the
act; its signatures are authenticated; and its quorum is independent of the acting steward and of
the builder, neither of whom counts toward it. An act witnessed by its own steward is
unwitnessed. The witness also certifies, for each counted principal, the complete set of agent
keys, chain roots, rotations and re-enrolments the space holds for it. The validator applies the
S5 collapse to that certified set, and an act without it is refused; otherwise a steward who left
out a `KeyRotation` could make one human look like two. (Amended 2026-12-18, with review question
4.) The witness's duties are therefore three, and a witness protocol built from this ruling
alone must carry all of them: currency and completeness of the cited records; the certified key
set the S5 collapse is applied to; and the certified person-and-collective overlap closure that S4
requires. No space graduates anything until its witnessing body is named, and that does not block
station F6-k1 (ruled 2026-12-18, review question 11; naming the body stays with the general
redraft, §7). This is the operator's ruling of 2026-10-04, "final by witness", applied to one act.
A member who withdraws later does not undo a graduation. A member shown to have been wrongly
counted is a ground for the space to narrow the result's reach, which D5 already allows in that
direction only.

**S8 — One steward alone graduates nothing, and that is a correct answer.** With one roster and
one human, every signer resolves to one principal and k = 1. Native reuse between that steward's
devices is unaffected: it is labelled `self` or `sibling` and never needed a count.

**S9 — The builder's principal must resolve, or the act is refused.** The builder is excluded from
the count of their own work. Excluding "nothing" because the builder's signer did not resolve
would let the builder's second clone or device count as an independent voice, which is a failure
that raises k. So an unresolved builder refuses the graduation and is never treated as zero.

Resolution alone is not enough either. A builder whose signer resolves through a grant to a
friend would have only the friend excluded, leaving the builder's own second device countable.
So the exclusion covers the builder's own authenticated identity and every principal the builder
represents under any grant cited in the act. `count` therefore takes the builder as an argument:
`count(records, space, head, builder)`.

The builder is read from the signed record, namely the signer of the release's content record
(the manifest author), and not from `provenance.builderAgent`, a string whoever writes the
manifest supplies and that release adoption checks only for being non-empty
(`release_adoption/verify.rs:433`). A legacy `user@host` builder field is a diagnostic only and
does not refuse adoption, so existing manifests still adopt. A builder field that names an agent
key which conflicts with the signer is refused. (Ruled yes 2026-12-18 on review question 9, then
amended by the steward the same day to this softer reading; see the review's §8. Ethosengine's
work on backlog row 265 of `steward-device-arrival-open-items` implements it. Until it lands,
today's release promotion excludes the builder by the unbound field, a residual named in §6.)

## 3. The read, as a contract

One pure function, with at least the two implementors the plan's §9 requires:

`resolve(signer, space, roster_head) → Counted(principal, represents) | Uncounted(reason)`

`represents` lists the principals the signer acts for under grants the act cites (S9).

`roster_head` is the native implementor's source for links a and b. The storage and DNA
implementors take the same signer and space and read their links from their own source: the
conductor's DHT, and the act's proof bundle (S6). What the implementors share is the result type
and its reasons, not the third argument.

`Uncounted` reasons are closed and per record: `unbound-signer`, `device-not-in-roster`,
`contested`, `no-agent-binding`, `not-a-member`, `unauthenticated-membership`, `space-mismatch`,
`withdrawn`, `agent-kind`, `grant-invalid`, `sponsored-runner`. Refusals of the whole act are kept
apart from them: an unresolved builder (S9) and a missing certified closure (S4, S7) refuse the
count and are not reasons on a record. `count(records, space, head, builder)` returns the set of
distinct principals, the list of uncounted records with their reasons, and the records excluded as
the builder's, or a refusal of the whole act. A caller receives all of them and may not drop the
uncounted list. `withdrawn` can be produced only where the `Membership`
update is readable, which is the storage implementor's DHT read. An act's validator checks the
create, which always reads as never withdrawn (S6), so for an act withdrawal is the witness's
check (S7). (Amended 2026-12-18: the earlier list carried `builder` as a per-record reason and
the earlier signature had no builder, against S9; `sponsored-runner` comes from S4. The interface
F6-k1 codes to is the one in §5 of the review.)

- **Native implementor** (epr-rea, beside `standing_human_pinned`): links a and b only. It
  answers "which handle", and with one roster it answers k = 1. Its signers are brit keys and
  device keys, not Holochain agent keys.
- **Storage implementor** (for `tally`): link c read backwards, from agent key to principal, a
  coordinator-side read of the conductor's DHT (S3). It does not exist yet, and which record it
  reads is question 3, held.
- **DNA implementor**: links c and d, in the integrity validator of the graduation act. Nothing
  joins link b to link c today: the native side names `human:<handle>` and the DNA side an agent
  hash (§5 item 4). Native k = 1 therefore says nothing about the DNA side until that join exists.
- **Fake** for tests: a table. It is what station F6-k1's tests run against first.

`tally` in `elohim-storage/src/services/release_attestation.rs` counts distinct issuer strings
today, and those strings are Holochain agent keys. Under this design it counts `resolve` results
through a resolver seam, and `for_release`'s exclusion of the builder becomes exclusion of the
builder's principal, refused under S9 when it does not resolve. Because no agent-to-principal read
exists yet, F6-k1 lands that seam in shadow: the default resolver reproduces today's count, each
agent its own principal, and is labelled so, while a shadow line reports the count S2 would give.
A resolver that followed S2 by default today would resolve nothing and turn every release
promotion to zero qualifying voices. Switching the default to S2 is the steward's word. (Ruled
2026-12-18, review question 5.)

## 4. P2P design gate

- **Class.** The space holds the bounded bundle of signed records described in S6 at its own
  reach. Only its digest goes into the public graduation act, which D5 rules as one notarized
  attestation (A, on the DNA). The signer binding of link a is a private roster row (B), like
  `PeerEndpoint`, and travels by git.
- **Existing entry types.** `Membership`, `Collective`, the `binds-identity` commitment and the
  `AgentKeyToHuman` link exist. This design adds no entry type. It adds validation on three DNAs:
  elohim (the act), imagodei (sponsor authorship on `Membership`) and mishpat (authenticating
  `binds-identity`). Each is an integrity change and moves that DNA's hash, so all three ride the
  batched DNA move D5 names. (Corrected 2026-12-18 from the review's §4; the text said "the DNA
  hash", in the singular.)
- **Reach.** The proof bundle is held at the space's reach, with only its digest public (S6).
- **Head-plane cost.** Zero new heads. One roster row per clone per device natively: tens a year.
- **Identity.** A member is its `member_cid`. A signer binding is content-addressed over (device,
  signer key, both signatures).
- **Coordinator and signal.** None new. The graduation verb is D5's.

## 5. What must be true in code before the first graduation

1. Counting requires a roster row signed by the brit clone's signer and the device key.
   Without it, the signer resolves to `unbound-signer` and contributes zero voices. A
   `channel-claim` remains usable for reuse between the same steward's devices under S3.
   This native check requires no DNA change.
2. `resolve` and `count` exist with the closed reason list, and `tally` counts through them by a
   resolver seam that lands in shadow (§3). Test, against a fake resolver: three keys of one human
   yield one voice. (Station F6-k1; no DNA move; needs no answer to question 3.)
3. Links c and d are authenticated in an integrity zome. A `Membership` of any role is valid only
   when it is authored or countersigned by its sponsor's agent and cites the sponsor's own
   `Membership` by address; `founder` is accepted only from the author of the `Collective` entry.
   An agent binding is valid only when the human's chain root signed it. Which record is the
   agent binding is question 3, held until F6 proper is designed. (Batched DNA move.)
4. `AgentRef` is documented as a Holochain agent hash (`epr-rea/src/model.rs:22`) and
   `standing_human` returns `human:<handle>` in it. One of the two is corrected before a
   validator compares them.
5. A witnessing body is named for a space, and readers of reach ignore an unwitnessed act (S7).

## 6. What this design does not prevent

- **One human admitted twice.** A space whose members sponsor a second membership for a person
  already in it has k inflated by one. S5 places that control at admission, where people who know
  each other decide. The attestation floors that could help are accept-all today
  (`attestation_validator.rs:65-80`). This is a Sybil-class residual and is named, not closed.
- **A captured sponsor chain.** Every member traces to the collective's founder. A founder who
  admits their own second identity first has seeded the roster. A space's charter is where a
  founding quorum is required; this read cannot see it.
- **A stolen clone key before its binding is contested.** Its records count as the device's
  principal until the row is contested. It can add that principal's voice where the principal gave
  none, at most once per principal. It cannot make k exceed the number of distinct principals.
  (Restated 2026-12-18, review question 10; the text said "It cannot raise k, by S2", which was
  wrong when the victim had not attested.)
- **A builder named by an unbound field, today.** Until backlog row 265 lands the reading of S9,
  release promotion excludes the builder by `provenance.builderAgent`, which nothing binds to the
  build's signer, so a builder who names another agent there has their own attestation counted.
  (Named 2026-12-18 with review question 9.)

## 7. Left to the general standing redraft

How standing is first made, recovered and changed; who the witnessing body of a space is and how
it is named; the case of one person alone; the council roster
(`2026-09-03-holochain-evolution-epic-design.md:208`), which has no implementation. S7 depends on
the witnessing body being named for a space before that space graduates anything, and until then
no space can.

## 8. Adversarial review, 2026-11-22

One review by a fresh reader (Claude, red-team brief: raise k above the number of real people, or
get an act accepted that should not be). Every finding was accepted on the evidence and cured
above by the session model.

| Finding | What it showed | Cure |
|---|---|---|
| B1 | A withdrawn member still counts: withdrawal is an update a validator cannot see, and the steward picks the records. This repeated the earlier design's "authentic is not current" | S6 limited to authenticity; S7 gives currency to the witness, and a provisional act confers no reach |
| B2 | A membership can be forged by naming a real sponsor; non-steward roles need no sponsor | S5 states today's gap; §5 item 3 requires the sponsor's authorship |
| B3 | An unresolved builder excludes nothing, so a failure raises k | S9 |
| M1 | One person counted directly and again through a collective | S4, last paragraph |
| M2 | A grant was asserted, not cited | S4: the grant is a fifth link; `grant-invalid` |
| M3 | One clone key bound under two devices counts one machine's work twice | S3: such a signer is `contested`; records deduplicate first |
| M4 | Nothing tied a cited membership to the policy's space | S6: `space-mismatch`, the `Collective` fetched by address |
| minor | Reason list incomplete; native and DNA implementors do not join; git rows cannot be fetched by address | §3 and S3 |

The review found that S2 held on the day only because no witnessing body is named and so nothing
can graduate. That is recorded here as the design's condition of safety: it is sound to build
§5 items 1 and 2, and unsound to graduate anything before items 3 and 5.

### Round two, 2026-11-22

A second fresh reader (gpt-6-astra, read-only) was asked whether, with round one's cures applied,
k could still exceed the number of real distinct people, or an act be accepted that should not
be, other than by §6's residuals. It found three more ways; all were accepted and cured.

| Finding | What it showed | Cure |
|---|---|---|
| B1 | S7 named a witnessing body and did not constrain who chooses it; a steward could witness their own stale selection | S7: a prior witness policy, authenticated signatures, a quorum independent of steward and builder |
| B2 | S4's exclusion had no evaluator and no complete input; one of two overlapping memberships could simply be left uncited | S4: the witness certifies the overlap closure, the validator applies it, no closure refuses |
| B3 | A builder resolving through a friend's grant excluded only the friend | S9: the builder's own identity and every represented principal are excluded; `count` takes the builder |

Its verdict for §5 items 1 and 2: fix first, the fix being builder-aware counting, which S9 now
states. Graduation stays behind witness independence, overlap completeness and a represented-role
proof.

Still open after round two: a complete witnessed snapshot protocol for currency (withdrawal
updates exist at `qahal_coordinator.rs:752`, and nothing yet says how a witness reads all of
them); and how an act of a collective's steward is told from that steward acting for themselves,
which S4 requires and does not encode. The earlier list follows as round one left it.

Still open after round one: whether a witnessing body can itself read
currency completely; how a collective's steward act is told apart from that steward acting for
themselves; and one review is not the two rounds the earlier design received (round two has since been run,
above).

Blind read, 2026-12-18. After the rulings were written into S1 to S9, one context-isolated reader
read this document alone. It found no contradiction between rulings and none between an amended
ruling and its unamended remainder. Its six correctness findings are answered in the text: the
witness's overlap-closure duty is now named in S7; the open collective-steward question is marked
in S4; the contract says what `roster_head` is for and what the implementors share; S6 marks link
c as held; `withdrawn` says who can produce it; and the stale round-one clause is marked. Three
legibility findings are answered too: the `contested` sentence, the witness's duties in one place,
and the terms rung, reach and act. Two are left: §5's items carry no stated dependency order for
item 4, and the reason list does not map each reason to its implementor.
