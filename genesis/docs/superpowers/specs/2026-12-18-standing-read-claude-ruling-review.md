---
title: Claude-family integrity review of the standing read for counting principals
id: standing-read-claude-ruling-review
status: Draft
class: process-meta
process_subdomain: agents
serves: [build-earns-reach-by-attestation]
date: 2026-12-18
context-tier: disclosed
steward: human:matthew
author: "Claude (Opus 5.5), reviewer seat at the integrator's request; reads only, records no ruling"
reviews: standing-read-for-counting-principals-design
graduation-trigger: >-
  The steward rules on the questions in §6, and the standing-read design is revised to reflect each
  ruling (or records why it was not). This review is then superseded by that revision and can be
  withdrawn.
tags: [standing, reach, graduation, principals, review, integrity]
cites:
  - "standing-read-for-counting-principals-design | The standing read for counting | sha256:29dbb3fb634c863e | path: genesis/docs/superpowers/specs/2026-11-22-standing-read-for-counting-principals-design.md"
  - "native-dev-tooling-over-peers-plan | Native developer CI/CD over peers | sha256:53f776dbb391476a | path: genesis/docs/superpowers/plans/2026-10-29-native-dev-tooling-over-peers-plan.md"
  - "claim-backed-credentials-and-contextual-authority-design | Claim-backed credentials and contextual authority | sha256:c16fffbadbe818e9 | path: genesis/docs/superpowers/specs/2026-09-30-claim-backed-credentials-and-contextual-authority-design.md"
  - "verdict-is-an-attestation-on-an-artifact-design | A verdict is an attestation on an artifact | sha256:a462e54b6056be46 | path: genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md"
---

# Claude-family integrity review of the standing read for counting principals

This is the integrity review that station F6-standing asks for, written so that the steward can
rule. It reviews the design at
`genesis/docs/superpowers/specs/2026-11-22-standing-read-for-counting-principals-design.md` (called
"the design" below) against the code on dev `c3ef1baefd`. This review changes none of the design's
rulings. Where it proposes a change, it quotes the design's current text and the proposed text.
It records no verdict note and no ruling. Those belong to the steward.

**Verdict.** The design is ready for the steward's ruling once the amendments below are made. As
written, S4 and S5 are not sound. S4 contradicts the steward's ruling on sponsored runners. S5
counts one human's several agent keys as several voices, which is the exact case F6-k1 exists to
prevent. Neither fix is hard. Two further findings change what F6-k1 can build now. First,
`tally` counts Holochain agent keys, and the design's native resolver cannot read those (§1, S3).
Second, the graduation act's validator cannot fetch the membership or the agent binding by address,
because both live on other DNAs (§1, S6). The rest of the design holds up against the code. In
particular, its rule that unresolved signers count zero, its builder rule and its rule that
currency belongs to the witness are sound.

Code references are to dev `c3ef1baefd` unless a line says otherwise. Brit was read in the main
checkout (`/projects/elohim/elohim/brit`), because this worktree's brit submodule is not checked
out.

## 1. The rulings, one by one

| Ruling | Finding | Short reason |
|---|---|---|
| S1 | Sound, with an amendment | The act itself chooses which space governs the rung, so a builder can cite a space they founded |
| S2 | Sound, with an amendment | One clause overstates: a stolen or claimed key can add a voice that was never given, though never more voices than there are principals |
| S3 | Sound, with amendments | `PeerEndpoint` is signed by one key, not two; the new `channel-claim` path must not count as link a; "unrevoked" has no row kind behind it; link c names two different identity planes; one line reference is stale; `tally` needs link c read backwards |
| S4 | Not sound as written | A runner's record "counts as its sponsor, once", but the steward ruled that a runner counts zero; and the grant it cites is not an existing record type |
| S5 | Not sound as written | `member_cid` is an agent key, so one human with two agents (or one rotated key) holds two members and counts twice |
| S6 | Sound, with amendments | The validator cannot `must_get` records that live on another DNA, and the inline proof outgrows one entry |
| S7 | Sound, with an amendment | The witness must also certify that the agents counted as one principal are complete (the closure across their keys) |
| S8 | Sound as written | One steward with one roster gives k = 1, and that is correct |
| S9 (outside S1 to S8, read for completeness) | Sound, with an amendment | The builder is read from `provenance.builderAgent`, a string the builder writes and nothing checks |

### S1 — standing for counting is membership in the space that owns the rung

The rule is right, and it is the steward's position that root authority is held by the network
and never by one seat. Membership is admitted by a collective's roster, not declared by a key.

The gap is how a space gets bound to a rung. S6 refuses an act when a `Membership.collective_cid`
is not "the space the cited policy names". But the acting steward picks which policy to cite. Any
agent can create a `Collective` and become its founder Steward
(`elohim/holochain/dna/imagodei/zomes/imagodei/src/qahal_coordinator.rs:58-88`, with
`sponsor_cid: Some("founder")`). So a builder can found a space, admit memberships into it, name a
witness policy for it, and cite it as the space that governs the rung. This is failure 7 of the
contextual-authority design again (§12.7: a threshold and a signer set "supplied" rather than
authenticated as eligible), moved from the signer set to the space. §6 of the design names "a
captured sponsor chain", but it treats this as a fault inside a legitimate space. It does not say
that the act chooses the space.

Proposed amendment (S1, add after its last sentence):

> Before: "It keeps the authority with the network: nobody declares themselves a second principal."
>
> After: "It keeps the authority with the network: nobody declares themselves a second principal.
> The act does not choose which space governs a rung. The result's own declaration does: the release
> channel's `adoptionDiscipline`, or the reach ladder of the artifact class. That declaration must
> exist before the act, and an act citing any other space is refused `space-mismatch`."

### S2 — the default is "the same", and unknown counts zero

This is sound, and the code already follows the same pattern: `release_attestation.rs` classifies
every unreadable entry as `Unresolved`, which can only lower a count (`classify`, lines 763-818).
The design states its guarantee as "the aim", not as "always", so it does not break the rule that
an absolute must cite its enforcement.

Two corrections. First, design §6 says of a stolen clone key that "it cannot raise k, by S2." It
can. If the victim never attested, the thief's record adds the victim's principal as a voice that
was never given. The bound that holds is weaker: k never exceeds the number of principals the read
can tell apart, and each stolen key adds at most one false voice. Second, "the same" has to hold at
every link, not only at the member. S5 below shows why.

> Before (§6): "Its records count as the device's principal until the row is contested. It cannot
> raise k, by S2."
>
> After: "Its records count as the device's principal until the row is contested. It can add that
> principal's voice where the principal gave none, at most once per principal. It cannot make k
> exceed the number of distinct principals."

### S3 — a signer resolves through a chain of cross-signed bindings

The chain is the right structure, and the ruling that each clone key is bound by a row signed by
two keys is right. The amendments are factual:

1. **`PeerEndpoint` is not cross-signed.** It is "Signed by `device` alone"
   (`elohim/epr-rea/src/participants.rs:89-91`), and the iroh NodeId never signs. The row the design
   wants should follow the two-halves shape of `Binding` (participants.rs:64-79: `sig_a`, `sig_b`
   and a nonce). It should also borrow `endpoint_admission`'s `conflicts` rule (participants.rs:
   430-441: one key claimed by two devices is admitted for neither), which is the design's
   `contested`.
2. **A weaker binding is now in the code.** `epr peer verdicts` reports
   `signerBinding: channel-claim` when the device's channel record names the brit signer in
   `env:agentId` (`elohim/eprfs/epr-cli/src/peer/verdict_derivation.rs:54-57, 398-403`). Only the
   device signs that claim, and the key never does, so device D can claim the key of device E. If
   that counted as link a, E's single computation would yield two voices, or would make E's key
   `contested` and zero E out. Sibling reuse inside one steward's devices may keep it
   (`genesis/orchestrator/gate-evidence.mjs:1178`). Counting must not.
3. **"Unrevoked" has no row behind it.** The roster has four row kinds and no revocation; a device
   is retired by an effective `Contest` (participants.rs:80-92, `contested` at 864-917). Write "not
   effectively contested".
4. **Link c names two identity planes.** One is mishpat's `DeviceBinding.intent.identity_root`,
   which lists the agent keys of one identity and carries `supersedes`
   (`elohim/holochain/dna/mishpat/zomes/mishpat/src/device_enrollment.rs:71-98`). The other is
   imagodei's `AgentKeyToHuman` link to a `Human` entry (`imagodei_integrity/src/lib.rs:960`;
   coordinator `imagodei/src/lib.rs:678`: "never creates a Human per device"). The DNA implementor
   needs exactly one principal key. This is ruling question 3 in §6.
5. **The line reference is stale.** `standing_human_pinned` is now at participants.rs:1291, not
   1125.
6. **`tally` counts the wrong namespace for the native resolver.** `tally`'s voices are
   `issuer_cid` values from the `AttestationToSubject` link walk (`release_attestation.rs:909-935`),
   which are Holochain agent keys (`uhCAk…`). The native implementor covers links a and b
   (brit key, then device `did:key`, then handle), and none of those is an agent key. So §3's
   sentence "Under this design it counts `resolve` results" cannot be met by the native implementor.
   `tally` needs link c read backwards, from agent key to principal. That is a coordinator-side read
   (the conductor's DHT), not a roster read. See §4 and §5 of this review.

> Before (S3 table, link a): "a signed roster row beside `PeerEndpoint`, which already binds an
> iroh NodeId to a device this way"
>
> After: "a roster row signed by both the device key and the clone key, in the two-halves shape of
> `Binding`, read under `endpoint_admission`'s conflict rule. (`PeerEndpoint` is signed by the
> device alone and is not a precedent for the second signature.) A brit signer that
> `epr peer verdicts` reports as `channel-claim` has no link a and resolves `unbound-signer`."

### S4 — only `Person` and `Collective` members are counted

The `ElohimAgent` exclusion is sound, and so is the rule that an agent counts as the human who
issued its grant. Agents in this repository sign with the device key (participants.rs:858-860: "A
witness agent signs from the device key"), so an agent's record already resolves to the human
through links a and b.

The runner sentence is not sound. The steward ruled that a CI runner is a sponsored service agent
that "counts as zero independent witnesses". The verdict design records it as "never a principal,
and its result buys speed and never counts as an independent witness"
(`genesis/docs/superpowers/specs/2026-11-24-verdict-is-an-attestation-on-an-artifact-design.md:90-96,
295`). `GATE_GRADE` lists a runner "apart and counted zero". The design instead says the runner's
"record counts as its sponsor, once". That lets Jenkins, sponsored by Matthew, add Matthew's voice
to Adam's build without Matthew acting. The sentence is also ambiguous whenever a runner holds
compute grants from several providers, which the steward allows.

The grant is also not an existing record. `StewardshipGrant`
(`imagodei_integrity/src/stewardship.rs:133-170`) scopes device capabilities (content filtering,
time limits) and has no field for a kind of work. The existing shapes for acting under a steward
are mishpat's `delegates-compute` commitment, which is the runner precedent, and the native carry
grant from the 2026-11-27 carrier design. The steward's rule is that subject acts ride an existing
grant and no new role is coined.

> Before: "A CI runner is a sponsored service agent with no standing of its own; its record counts
> as its sponsor, once."
>
> After: "A sponsored runner or carrier acting under a grant (a `delegates-compute` commitment, or
> the native carry grant) counts zero: its record is evidence of a run, never a voice, and it does
> not stand in for its sponsor. A principal counts only through a record it signed itself.
> `Uncounted` gains the reason `sponsored-runner`."

### S5 — distinctness is the space's admission and nothing else

This is not sound as written. A `Person` member is an agent key. `create_collective` sets
`member_cid` to `encode_agent_cid(agent_initial_pubkey)` (qahal_coordinator.rs:60-61, 79-80).
The same human can hold two such members in three ordinary ways:

- two devices, each with its own Holochain agent key, both admitted, with no bad intent;
- a key rotation (`KeyRotation`, `imagodei_integrity/src/recovery_v2.rs:132-139`), after which
  the superseded key's `Membership` stays unwithdrawn;
- a re-enrolled device (`DeviceIntent.supersedes`, device_enrollment.rs:80-81).

S5 says "the read does not judge whether two members are two humans". But the read already holds
evidence that they are one human: link b names one chain root, and link c names one identity root.
S2's default ("the same unless positively shown distinct") already demands that these collapse.
S5's words "and nothing else" overrule S2. This is also the F6-k1 case word for word: "one human
with two devices and an agent counts as one voice".

> Before: "**S5 — Distinctness is the space's admission and nothing else.** Two members are
> distinct because the space admitted two members, …"
>
> After: "**S5 — Distinctness needs the space's admission, and admission alone is not enough.**
> Two counted proofs are distinct principals only when the space admitted two members, each by a
> sponsor who is already a member and who authored or countersigned the admission, *and* the proofs
> name different chain roots at link b, different identity roots at link c, and neither key is
> superseded by the other under a `KeyRotation` or `DeviceIntent.supersedes` the act cites. Proofs
> that share any of these are one principal and count once. …"

Even after this amendment, one Sybil-class residual stays. A person who founds a second chain root
and a second identity root, and gets admitted twice, still counts twice. Design §6 already names
this ("One human admitted twice"), and the steward has ruled that residuals of this kind do not
block landing.

### S6 — a standing proof is a set of records a validator re-reads for authenticity

Limiting the validator to authenticity is correct: an integrity zome has only `must_get_*`. But
`must_get_action` and `must_get_valid_record` take an `ActionHash` alone
(`hdi-0.8.0/src/entry.rs:59, 105`), so they read the validating cell's own DHT. The graduation act
is D5's attestation on the elohim DNA (`content_store_integrity`). `Membership` and `Collective`
live on imagodei, and `binds-identity` lives on mishpat. So the act's validator cannot fetch
"links c and d … by address", as S6 says. It can only check them in one of two ways:

- They are carried inline with the author's signature, which the validator checks with
  `verify_signature` (`hdi-0.8.0/src/ed25519.rs:11`). That proves who signed the record. It does
  not prove the record was valid on its own DNA. For example, it cannot show that a `Membership`
  was accepted by imagodei's validator, or that it is unwithdrawn.
- The act lives on the DNA that holds the membership.

Either way, more weight falls on the witness in S7.

The inline proof is also bigger than one entry. Each counted principal carries a two-signature
signer row, a two-signature device binding, the founding record, links c and d and a grant, which
comes to roughly 1 to 1.5 KB. At k = 3 that is above the target of about 1 KB per entry. The
contextual-authority design ran into the same thing (§12.7, finding 6) and answered it with a
bounded proof bundle whose digest goes in the entry.

> Before: "links c and d, any grant, and the `Membership` by address; and the `Collective` entry of
> the space, by address. An integrity validator re-derives the principal from them."
>
> After: "links c and d, any grant, the `Membership` and the space's `Collective`, each as a signed
> record. These sit in a bounded proof bundle, and its digest is in the act. The act's validator
> lives on the elohim DNA and cannot fetch records held on imagodei or mishpat, so it checks each
> record's author signature and the shape of the chain, and nothing about validity on that
> record's own DNA. The witness of S7 certifies that validity, and also currency."

The refusal "when two proofs resolve to one member" should read "to one principal", in step with S5.

### S7 — currency is the witness's alone

This is sound. It applies the steward's ruling of 2026-10-04 ("final by witness") to one act. It
names a body that is independent of the steward and of the builder, so no single seat holds the
final word, which matches the steward's position. The design is honest that no space can graduate
anything until a body is named (§7).

One amendment. The witness already certifies the overlap closure between persons and collectives.
After the S5 amendment it must also certify the principal closure: every agent key, chain root,
rotation and re-enrolment that belongs to each counted principal. A steward who leaves out a
`KeyRotation` can make one human look like two, in the same way that leaving out a membership hid
the overlap in round 2.

> Add to S7: "The witness also certifies, for each counted principal, the complete set of agent
> keys, chain roots, rotations and re-enrolments the space holds for it. The validator applies the
> S5 collapse to that certified set, and an act without it is refused."

### S8 — one steward alone graduates nothing

This is sound as written. It matches the roster code: one `Roster` has one chain root
(`members`, participants.rs:836-858), so one handle gives k = 1. It also matches the label the gate
plane already uses for reuse between one steward's own devices (`independence: sibling`).

### S9 — the builder's principal must resolve (read beyond S1 to S8)

This is sound, and the round-2 cure (`count` takes the builder) is right. The gap is where the
builder comes from. `ChannelAdoptionDiscipline::for_release` excludes by
`manifest.provenance.builder_agent` (release_attestation.rs:427-434). That string is written by
whoever writes the manifest, and `verify.rs:433` checks only that it is not empty. A builder who
names someone else as builder gets their own attestation counted. This hole is in today's C1, not
only in the design. S9 should read the builder from the signed build record (the derivation note's
signer, or the manifest's authenticated author), not from a field.

> Add to S9: "The builder is the signer of the build's own signed record, not a field the
> manifest declares. A manifest whose `provenance.builderAgent` does not resolve to the same
> principal as that signer is refused `builder`."

Two smaller inconsistencies. §3 still writes `count(records, space, head)` without the builder that
S9 adds. And §3 lists `builder` as an `Uncounted` reason, while S9 says an unresolved builder
refuses the whole act. The contract should keep per-record `Uncounted` reasons separate from
refusals of the whole act (§5 of this review). The items in §5 of the design are numbered 1, 2, 3,
5, 4.

## 2. Is each recorded adversarial finding answered in the text?

| Finding | Answered in the text? |
|---|---|
| R1 B1, a withdrawn member still counts | Yes: S6 limits the validator to authenticity, and S7 gives currency to the witness |
| R1 B2, a membership forged by naming a real sponsor | Yes, as a precondition: S5 states the gap and §5 item 3 closes it in the DNA move |
| R1 B3, an unresolved builder excludes nothing | Yes: S9. The builder's identity is still taken from a self-declared field (S9 above) |
| R1 M1, a person counted directly and through a collective | Partly: S4 hands the exclusion to the witness's certified closure. How a collective's steward act is told from that steward acting alone is still open, and the design says so |
| R1 M2, a grant asserted rather than cited | Partly: it is a fifth link and has `grant-invalid`. It names no existing grant record, and its runner rule contradicts a steward ruling (S4 above) |
| R1 M3, one clone key bound under two devices | Yes: `contested`. The `channel-claim` path that has since landed would reopen it if it were read as link a (S3 above) |
| R1 M4, nothing tied a membership to the policy's space | Yes for membership to space (`space-mismatch`). No for policy to rung: the act picks the space (S1 above) |
| R1 minor, reason list, the join, git rows | Partly: the list has grown, but it lacks `sponsored-runner` and the refusals of the whole act. The join between native and DNA identity is named as §5 item 4, not answered. Git rows are carried inline and the witness checks currency, which answers it |
| R2 B1, who chooses the witness | Yes: a prior policy, authenticated signatures and an independent quorum. In a space the builder founded, that independence is only as good as the admissions (S1 above) |
| R2 B2, the overlap needs complete input | Yes: the witness certifies the closure. The principal closure is missing (S7 above) |
| R2 B3, a builder resolving through a friend's grant | Yes: S9 excludes every principal the builder represents |

## 3. Adversarial pass: one human as two voices, or two humans as one

Each row says whether the design, amended or as written, refuses the case, where it does so, and
what remains.

| Path | One counted as two, or two as one? | Refused? | Residual |
|---|---|---|---|
| Two devices of one human, each with its own Holochain agent key, both admitted | One as two | As written: no (S5). Amended S5: yes, because they share a chain root or identity root | None, if both devices enrolled under one identity |
| An agent key rotated by `KeyRotation`, with the old `Membership` unwithdrawn | One as two | As written: no. Amended S5 and S7: yes, if the witness certifies the rotation | A rotation the witness cannot see |
| A restored device, by a new `Binding` under the same handle | One as two | Yes: `members()` puts both under one chain root (participants.rs:836-858) | None |
| A restored person, by a fresh genesis and new handle and identity root | One as two | No. Recovery is left to the general redraft (§7) | Sybil-class; named |
| An agent claim, such as `agent:orchestrator@…` | One as two | Yes: agents sign with the device key, and `standing_human` refuses agent claims (participants.rs:1268-1272) | An agent can witness a new `human:` handle with a fresh device key, because handles are claimed by their holder ("the floor stays honor-system", participants.rs:1240-1242). A native count of handles is therefore free to inflate, and only DNA-side admission bounds it |
| Several brit clone keys on one device | One as two | Yes: each resolves to the device (S3) | None |
| A brit key claimed by another device (`channel-claim`) | One as two, or a voice taken from another | Yes, if the S3 amendment is made. Today the label is printed and nothing refuses | — |
| A stolen clone key | A voice never given | Bounded: it counts until contested, and at most one voice per principal | Restate §6 (S2 above) |
| A sponsored runner (Jenkins) | A voice given by nobody | As written: no, it counts as the sponsor. Amended S4: yes, it counts zero | None |
| An `ElohimAgent` membership | — | Yes: `agent-kind` | None |
| A stale fold that misses a `Contest` row | A retired device counts | The validator cannot see it. The witness does (S7) | Native readings before witnessing are stale by the fold's age; such readings confer no reach |
| A stale fold that misses a new `Binding` row | Under-count | Yes: `device-not-in-roster` counts zero, or refuses the act when it is the builder's device (S9) | None |
| A roster history rewritten from another root | One as two | Yes, once the reader has pinned the root (`standing_human_pinned`, participants.rs:1291); the first read trusts whatever it sees | The first read |
| A space the builder founded, with members the builder sponsored | One as many | As written: no. Amended S1: yes, the act cannot choose the space | Sybil at admission in a legitimate space; named |
| `builderAgent` naming someone else | The builder counts | As written: no. Amended S9: yes | Today's release promotion C1 |
| A forged `AgentKeyToHuman` link from a victim's agent to the attacker's `Human` | Two as one (lowers k) | Lowering only: the victim collapses into the attacker, or is excluded as someone the builder represents | Denial of the victim's voice until link c is authenticated in the DNA move (§5 item 3) |
| A shared family device bound to one handle | Two as one | Not refused. It is an under-count, which S2 accepts | Each person needs their own device or key |

## 4. P2P design gate for the standing record

**Classification.** The standing proof is part of D5's graduation attestation, which is Notarized
(A) on the elohim DNA (`content_store_integrity`); this review assumes D5's new `derivation` kind.
The signer binding row is not Private (B) in the gate's sense. The roster is a tracked file that
travels by git (`.eprfs/status/participants/<handle>.jsonl`, present in this worktree) and is not a
private source chain. Its nearest class is Attested-Private (B2) in shape: the raw row lives on the
native roster, and its effect becomes verifiable by peers only when it is carried, signed, inside
the A act. `Membership` and `Collective` are existing A entries (imagodei). The agent binding is an
existing A entry (mishpat `Commitment`, `binds-identity`) or an A2 link (imagodei
`AgentKeyToHuman`).

**Existing entry types.** imagodei's `#[hdk_entry_types]` (`imagodei_integrity/src/lib.rs:890-919`)
already holds `Human`, `Agent`, `KeyStewardship`, `KeyRotation`, `StewardshipGrant`,
`DevicePolicy`, `AgentRetirement`, `AgentPeerBinding`, `Collective` and `Membership`. mishpat
(`mishpat_integrity/src/lib.rs:309-321`) holds `Commitment`, which carries `binds-identity` and
`delegates-compute`. The standing read needs no new entry type. The `derivation` attestation kind
is D5's one new kind.

**Head-plane cost at one year.** The read itself adds zero heads. Roster rows are one per clone key
per device, so tens a year, and they are not heads. The cost that matters is D5's: one A head per
graduated (derivation, output). If every landed gate closure graduates, that is on the order of
10^4 heads a year, above the gate's 500 line. That needs a bundling shape (a composite root per
release or per landing, or a corpus digest) or the steward's sign-off, and it is D5's to answer.
The standing proof adds no heads, but it does add bytes per head (S6 above).

**Identity.** A member is its `member_cid`, which is an agent key: an agent-scoped composite, not
a CID. After amendment, a principal is keyed by its chain root (native) and its identity root
(DNA). The signer binding row is addressed like every roster row, by a dag-cbor CID over its
canonical body (participants.rs `from_jsonl` checks it, 800-815).

**Coordinator, zome and DNA hash.** No new coordinator function is needed for the read. The
validation is integrity work on three DNAs, not one: elohim (`content_store_integrity`, the act),
imagodei (`imagodei_integrity`, sponsor authorship on `Membership`) and mishpat
(`mishpat_integrity`, authenticating `binds-identity`). All three moves change their DNA's hash and
belong in the one batched DNA move. The design says it "moves the DNA hash", in the singular.

**SDO and RWA test.** A standing proof published at the attestation's reach links each counted
principal's brit key, device key, handle, agent key and membership. That is a correlation across
namespaces, which hard boundary 5 makes a consent act. It also discloses participation, which
boundary 6 covers. The worst holder learns who belongs to which space and which keys are theirs.
The bound I propose: the proof bundle's reach is the space's own reach, only its digest rides on
the public attestation, and each counted principal's own signed attestation is that principal's
consent to be correlated in it. The steward should rule on this (question 7 in §6).

## 5. What F6-k1 can build now, against a fake resolver

Two things can be built now. First, `tally` stops keying voices on the agent string and keys them
on a principal returned by a resolver. Second, the builder exclusion becomes exclusion of the
builder's principal. Both are pure functions in `release_attestation.rs`: `tally` (lines 853-882)
and `classify` (763-818). Both can be tested with a table, with no conductor and no DNA move. The
three adversarial tests are:

- three agent keys mapped to one principal yield one qualifying voice;
- a builder whose agent key resolves to principal P excludes every attestation that resolves to P;
- an unresolved builder refuses the promotion, and an unresolved attester counts zero under its
  own reason.

Do not wire a production resolver that follows S2 by default yet. No agent-to-principal read
exists today, so a resolver that resolves nothing would turn every release promotion to
`qualifying = 0`. The resolver should land as a seam. The default implementor reproduces today's
count, with each agent treated as its own principal, and is labelled so. Beside it, a shadow line
reports the count S2 would give. This follows the repository's usual shadow pattern, and switching
it on is the steward's call (question 5 in §6).

The interface to code to:

```rust
/// Which namespace a signer is in. Never compared across variants by string.
pub enum Signer {
    BritKey(String),        // `ed01…` multikey hex, as `epr peer verdicts` prints it
    Device(String),         // `did:key:…`
    HolochainAgent(String), // `uhCAk…`, as `tally`'s link walk yields it
}

/// The principal a signer counts as: a chain root (native) or an identity root (DNA).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Principal(pub String);

pub enum Uncounted {
    UnboundSigner, DeviceNotInRoster, Contested, NoAgentBinding, NotAMember,
    UnauthenticatedMembership, SpaceMismatch, Withdrawn, AgentKind, GrantInvalid,
    SponsoredRunner,
}

pub enum Resolution {
    Counted { principal: Principal, represents: Vec<Principal> }, // `represents`: under cited grants (S9)
    Uncounted(Uncounted),
}

pub trait StandingResolver {
    /// Pure over the resolver's own snapshot; `space` and `head` name what it read.
    fn resolve(&self, signer: &Signer, space: &str, head: &str) -> Resolution;
}

pub enum CountRefusal { BuilderUnresolved(Uncounted), NoCertifiedClosure }

pub struct Count<R> {
    pub principals: std::collections::BTreeSet<Principal>,
    pub uncounted: Vec<(R, Uncounted)>, // a caller may not drop this
    pub builder_excluded: Vec<R>,
}

pub fn count<R: Clone>(
    records: &[(R, Signer)], space: &str, head: &str, builder: &Signer,
    resolver: &dyn StandingResolver,
) -> Result<Count<R>, CountRefusal>;
```

Records are deduplicated before principals are counted, as S3 requires. Refusals that apply to the
whole act are kept apart from per-record reasons, which settles the `builder` inconsistency. The
fake resolver is a `BTreeMap<String, Resolution>`.

The design's graduation trigger asks for a storage test that "passes through the native `resolve`".
That should read "through `resolve`". The storage implementor reads agent keys and is not the
native, roster-based one (S3, item 6).

## 6. What the steward is asked to rule

Each question can be answered in one sentence. My recommendation follows each.

1. **Does the result's own prior declaration fix which space governs a rung, so that the act never
   chooses it?** Recommendation: yes. Bind it to the release channel's `adoptionDiscipline` or the
   artifact class's reach ladder.
2. **Does a sponsored runner's record count zero, never as its sponsor?** Recommendation: zero,
   as the steward has already ruled for runners and as `GATE_GRADE` already counts them.
3. **Which DNA-side record is the one principal key for link c: mishpat's `identity_root`, or
   imagodei's `AgentKeyToHuman` to `Human`?** Recommendation: mishpat's `identity_root`. It is
   what device enrolment and `epr identity standing` already rest on, and it carries `supersedes`.
4. **Is admission necessary but not sufficient, so that proofs sharing a chain root, an identity
   root or a rotation lineage count once (amended S5)?** Recommendation: yes.
5. **Does F6-k1 land the resolver seam in shadow, with today's count as the default, until a real
   agent-to-principal read exists?** Recommendation: yes. Switching to S2 is the steward's word.
6. **Does the graduation act check only signatures and shape on records from other DNAs, leaving
   validity and currency to the witness, rather than moving the act onto imagodei?**
   Recommendation: yes. Keep D5's kind on the elohim DNA and carry a bounded proof bundle.
7. **Is the standing proof bundle held at the space's reach, with only its digest public and each
   counted principal's own signature as its consent to the correlation?** Recommendation: yes.
8. **Is a `channel-claim` brit signer refused as link a for counting, while it stays usable for
   reuse between one steward's own devices?** Recommendation: yes.
9. **Is the builder read from the signed build record instead of `provenance.builderAgent`?**
   Recommendation: yes. Until that lands, name today's C1 gap as a residual.
10. **Is the guarantee restated as "k never exceeds the distinct principals the read can tell
    apart", which admits that a stolen key can add one voice that was never given?**
    Recommendation: yes.
11. **Does no space graduate anything until its witnessing body is named, without blocking
    F6-k1?** Recommendation: yes, as the design already says. Naming that body stays with the
    general redraft.

## 7. Not examined

- The text of D4 and D5 in the native dev plane design, and the commons-pool design. The design's
  reading of them was taken as given.
- How mishpat's integrity zome validates `binds-identity`, and the authorship rules for imagodei
  links. The design's description ("not authenticated in an integrity zome") was not re-derived.
- Whether release promotion by the attestation threshold runs anywhere live. That decides how
  urgent question 5 is.
- The 2026-11-27 carrier-grant design and the native `epr covenant grant` record shape.
- Brit at this worktree's pin. Its submodule is absent here, so `git_dir.rs` was read in the main
  checkout.
- No test, gate, cargo build or mesh was run. This is a reading.

## 8. Steward rulings, 2026-12-18

Matthew ruled on the eleven questions of section 6 on 2026-12-18, in session d07191f5 on Shem. He was shown
each question with the reviewer's recommendation and the session's own, and answered "Agreed.. carry on".
The session's recommendation, which is what he agreed to:

- Questions 1, 2 and 4 to 11: ruled yes, as recommended in section 6. Question 2 restates his standing ruling
  that a sponsored runner counts zero.
- Question 3 (which record is the one principal key, mishpat's `identity_root` or imagodei's
  `AgentKeyToHuman`): held, not ruled. It commits a DNA choice and is decided when F6 proper is designed.
  F6-k1 codes to the resolver interface of section 5 and needs neither answer.
- Question 9 is also a gap in today's code and is opened as backlog row 265 of
  `steward-device-arrival-open-items`.

These rulings settle the review's questions. They do not amend the design of 2026-11-22: its S1 to S9 text
still reads as it did, and the amendments of section 1 are owed as an edit to that design. Station
F6-standing stays open until that edit is made and read.

**Amendment, 2026-12-18 (question 9).** The steward amended the ruling on question 9 to a softer
reading the same day. The builder is read from the signed record, namely the signer of the
release's content record (the manifest author), and not from `provenance.builderAgent`. A legacy
`user@host` builder field is a diagnostic only and does not refuse adoption, so existing manifests
still adopt. A builder field that names an agent key which conflicts with the signer is refused.
Ethosengine's row 265 work implements this reading. Matthew accepted it the same day in session
d07191f5 on Shem. It replaces the refusal proposed for S9 in section 1, under which any
`builderAgent` that did not resolve to the signer's principal was refused.

## Stations this design is carried by

Reference lines to the stations this review serves: F6-standing (the redraft it reviews) and F6-k1 (section 5, what can be built now against a fake resolver); story in the native-dev plan, lines 548 and 741.

- [x] **F6-standing — the standing record and council roster are redrafted as a Claude-ruled integrity design** (serves build-earns-reach-by-attestation)

- [x] **F6-k1 — one human with two devices and an agent counts as one voice wherever attestations are counted toward reach** (serves build-earns-reach-by-attestation)

- [x] **F6 — a second principal: the signer to `agent_cid` binding, the graduation verb, the `derivation` attestation kind and D5's three integrity fixes, in the batched DNA move** (serves build-earns-reach-by-attestation)

Scope, 2026-12-27: the tick above covers F6 as `build-earns-reach-by-attestation.stations.md` words it today, a
graduation shown with fixture people. D5's three integrity fixes and the DNA move are not covered by it. What
the network itself has to check belongs to the habit `root-held-by-network`.
