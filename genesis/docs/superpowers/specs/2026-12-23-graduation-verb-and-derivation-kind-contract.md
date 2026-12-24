---
title: The graduation verb and the derivation attestation kind — contract
id: graduation-verb-and-derivation-kind-contract
status: Draft
class: process-meta
process_subdomain: agents
serves: [build-earns-reach-by-attestation]
date: 2026-12-23
context-tier: disclosed
steward: human:matthew
author: "Claude (ThinkPad session, Opus 5.6), F6 part 2 as split by the Shem session"
refines: native-dev-plane-one-derivation-earned-reach-design
tags: [reach, graduation, attestation, derivation, principals, integrity, dna]
graduation-trigger: >-
  Every refusal of this page and one full graduation are shown with fixture people, by the native verb
  against the validator of the `derivation` kind, and §9.1 is ruled. Receipts are attached to
  build-earns-reach-by-attestation.
cites:
  - "native-dev-plane-one-derivation-earned-reach-design | Rulings D4, D5 and D7, which this contract builds | sha256:0b02026af76a4c60 | path: genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md"
  - "standing-read-for-counting-principals-design | Rulings S1 to S9: who counts as one principal | sha256:29dbb3fb634c863e | path: genesis/docs/superpowers/specs/2026-11-22-standing-read-for-counting-principals-design.md"
  - "standing-read-claude-ruling-review | The review whose question 6 the proposal of §9.1 replaces | sha256:e7918cec7f0b6b74 | path: genesis/docs/superpowers/specs/2026-12-18-standing-read-claude-ruling-review.md"
---

# The graduation verb and the derivation attestation kind

A build or gate result starts out trusted only by the person whose devices made it. **Graduation** is the
act that widens that: when enough other people have reproduced the result, a space says so once, in a record
others can check. This page fixes what the act takes, what it writes and every reason it refuses, so that the
native verb, the coordinator function and the validator can be built apart and still agree.

It builds rulings D4 and D5 of the native development plane design and rulings S1 to S9 of the standing read.
Where this page differs from a ruling the ruling holds. §9 holds what is ruled for this page and what is only **proposed**, each marked.

**Words.** A *record* is one signed `DerivationRecord` (`eprfs-core/src/derive.rs`). A *principal* is a person or
a collective, never a key, device or agent. A *space* is the collective whose policy governs a level of reach.
`required_k` is the number its policy asks for, `observed_k` the number counted. The *builder* is the signer of the
result's own content record (S9). The *actor* is the steward who performs the act. *Witnesses* are the space's named
body (S7).

**Done means** (steward, 2026-12-23): every refusal and one full graduation shown with fixture people. No fixture
person is written into the real roster or onto alpha. The first real graduation waits, as a backlog item, for another
steward to arrive.

## 0. What this page takes from elsewhere

**The four links** from a signature to a person of the space (S3):

| Link | From → to | Record | Proved by |
|---|---|---|---|
| a | record signer → device | `ParticipantRow::SignerBinding` in the participant roster | both keys sign the row |
| b | device → `human:<handle>` on one chain root | `ParticipantRow::Genesis` or `Binding`, same roster | the founding device signs a `Genesis`; both devices sign a `Binding` |
| c | handle and chain root → `identity_root`, the action hash of the person's `Human` on the imagodei DNA | the authenticated fact of §3.4; no record holds it today | the reader. A mishpat `DeviceBinding`, under a `binds-identity` commitment, shows only that a key may act for a root |
| d | person → member of the space | qahal's `Membership` on the imagodei DNA | an admission authored or countersigned by an existing member as sponsor, authenticated by the reader. Otherwise `unauthenticated-membership` |

**The rulings used**, in one line each. D4 and D5: principals are counted, not devices; graduation is a separate act by a steward. D7: signed bytes are kept and verified as
received, and a reader has three cases (§3.3). S1: a declaration made before the act names the space; this page asks for one made before the result. S2: what is not shown counts zero. S4: only people and
collectives count, a sponsored runner never. S5: several keys or roots of one person are one voice. S6: the proofs stay in the space, a digest is public. S7: a named,
independent body witnesses. S8: a small k is a correct answer. S9: the builder is never counted, and an unresolved builder refuses the act. Full text:
`genesis/docs/superpowers/specs/2026-11-04-native-dev-plane-one-derivation-earned-reach-design.md` (D) and `2026-11-22-standing-read-for-counting-principals-design.md` (S).

**The record.** The signed frame selects the epoch (2 for Brit derivation notes). The body has `key: {method, input: {form, cid}}`, `output`, `deterministic`, `computedBy` and
`basis`. Optional `ext` on the body and key carries no meaning. `basis` is a map tagged by `basis`, with `computed`, `under-grant` plus `grant`, or `recomputed` plus `checked`,
`against` and `matched`. `computedBy` must name the authenticated signer. `checked` and `against` name the other record's `output` and `computedBy`.

**The count.** `count(records, space, head, builder, resolver)` in `elohim-storage/src/services/release_attestation.rs` returns the distinct principals, the
counted records with their principals, the uncounted records each with one of eleven closed reasons (`Uncounted`), and the records excluded as the builder's; or it refuses with
`BuilderUnresolved`. It declares `NoCertifiedClosure` and never returns it: the verb itself has to enforce row 9. It compares principals by exact equality and groups nothing.

**The parts** (who builds what): 1, the DNA rules, of which 1c is mishpat's integrity protection of `binds-identity`; 2, this page; 3, the writer of link a; 4, the verb and
its tests. **Fixture**: a run whose declared network stage is `Simulacra`, with made-up people. The content DNA is the one whose integrity zome is `content_store_integrity`.
Where a rule is marked *proposed*, build it as written; it can still change.

## 1. Three steps, one notarized entry

1. **Propose.** The actor's device checks everything it can and writes a *bundle* (the evidence) and a *decision* (what is
   to be published), both at the space's own reach. They confer nothing.
2. **Witness.** Each witness reads the space's evidence for itself, compares, and signs the decision's bytes.
3. **Mint.** With a quorum the coordinator writes one `attestation:derivation` entry at the target reach: the decision and its
   signatures. Readers act on this entry and on nothing before it.

S7 calls an unwitnessed act provisional and gives it no reach. The unsigned decision is that provisional act, and it is not
notarized. So no reader must know that some entry on the DHT does not count yet, and a result costs one head, not two.

## 2. Inputs

| Input | What it is | How it is read |
|---|---|---|
| `result_action` | the action hash of the result's signed content record. Its signer is the builder. One of its artifacts names the derivation and the output | by address. An entry hash is not enough: only the action names the signer |
| `derivation`, `output` | method, input **and its form** (projected root or raw CID), and the output CID | from that artifact; the caller repeats them and a difference refuses |
| `target_reach` | `trusted`, `familiar`, `community`, `public` or `commons` | from the caller |
| `declaration` | the record naming, for this kind of result and this reach, the space, its graduation policy and its witness policy | **the result's own signed record names it by action hash.** The actor never chooses it, and an older or newer declaration does not apply |
| `evidence` | every record, contest, membership, grant and binding that bears on this result or its input closure | from the sources of §3.1. The caller hands over no list |
| `actor` | the acting steward's registered claim, and the agent key that will author the entry | the session |

The caller supplies `result_action`, `derivation`, `output` and `target_reach`, and nothing else. An unknown field is refused.
An input is refused only when it does not parse: all eight reach names parse, and row 5 then refuses the narrow ones.

**The fields part 4 adds first** (*proposed*), both optional, so that every record signed before stays valid and answers `no-declaration`:

- on the release manifest: `declaration`, the action hash of the declaration record on the content DNA;
- on each `Artifact`: `derivation`, `{ "method": <CID>, "input": { "form": "projected" | "raw", "cid": <CID> } }`. The output is the artifact's `blobCid`.

The declaration maps `(manifest.artifactClass, target_reach)` to the two policy action hashes and names the space. After authenticating the result action, a missing declaration
field answers `no-declaration` before artifact matching. Otherwise rows 2–5 apply in order. The fixture reader supplies these records; how they are stored is §10.

**Native verb** (proposed name): `epr flow graduate propose|witness|mint`. It is not `epr flow memory graduate`, which
rehearses a memory contribution. Before `mint` calls the coordinator it asks the network whether its content DNA knows the
kind. Where it does not, as on today's alpha, `mint` says so. `propose` and `witness` work on any network: what they write confers nothing.

**The draft.** D5 keeps `to_attestation` as the draft constructor. The verb calls it once, on the first record in the order of §5 that was counted, with the *adopted head* of the
release channel that the result's own record names, read at the evidence snapshot; no adopted head is `unmeasured`. The draft stays in the bundle as a cross-check of the derivation and the output. Its subject (the head) and its
agent (`computed_by`) are **not** carried over: the graduation's subject is the output and its issuer is the acting steward.

**The reach a result already has** is the reach of its own signed record, widened by its live graduations, read whole. With no reach on the record it is `self`.

**Coordinator function** (`content_store`): `graduate_derivation({ decision, signatures }) -> AttestationOutput`. The generic
`issue_attestation` refuses this kind.

## 3. From evidence to k

### 3.1 What must be read

The space's graduation policy lists its **evidence sources**: the stores that together hold what the space holds. For each,
the reader records the head it read to. A read is **whole** when every listed source was read to its head and nothing was cut, skipped
or left unverified for want of data. A whole read can establish that something does not exist: a grant that is absent after a whole read is
`grant-invalid`. A read that is not whole establishes no absence, and the answer is `unmeasured`: this also holds for the result's own record. (`closure-uncertified`, row 9, is the other case: every read was whole, and a certificate that should exist does not.)

An answer that names a proof without giving it is not whole: a membership said to be signed with no signed record, or a key said to belong to someone with no proof, is `unmeasured`.

**A refusal once established stands.** If a later read comes back short, the verb still returns that refusal: more evidence could not take it back. A refusal that rests on something being
absent is established only by a whole read. `unmeasured` is the answer when no refusal is established.

Three things go into the bundle, kept apart: the **candidate records** of the requested derivation; the **input closure** itself, as the material it
is rebuilt from with every pinned version, and it must contain the requested input's own CID, or the act is `unmeasured`: an empty closure, or another result's, shows nothing; and the **dependency records** that settle or contest a check of that closure. A green
record for one dependency does not show that there is only one.

### 3.2 What the identity reader must supply

The reader answers two questions about identities, and each answer says whether it is whole:

- `roots_of(key)`: the `Human` this key itself created, and **every** standing binding of the key. It also says whether the key is current: a key that was closed,
  revoked or rotated away is a former key, also when it once created the `Human` itself;
- `keys_of(root)`: every key bound to that root, now or before, with rotations and shared chain roots (S5).

It starts from the builder, the actor, every signer whose signature verified (also when the record was then set aside) and every witness seat, and asks both in turn until no new key or root
appears. A key that joins two roots counts for this even if it never signed a result. If one answer is not whole, the act is `unmeasured`.
A shortened list must never give a larger count.

The fake reader can supply this now. **No reader in the code can.** imagodei's lookups return one `Human` or an error; mishpat's `my_bindings` sees the
calling cell and its newest 16; `identity_devices` stops at two records per author without saying that it stopped. A whole read in both directions is
an activation item (§8).

### 3.3 Which records support the result

1. **Admitted.** The signature is verified over the exact bytes received, and those bytes are kept. Then D7's three cases: a known epoch with known
   fields is decided; a known epoch with an unknown field outside `ext` is refused; an unknown epoch is named once and treated as absent. The derivation
   key equals the requested one, the input's form included, and `deterministic` equals what the authenticated method descriptor says, and `computedBy` names the signer. A record that fails here is set aside
   by itself, with its reason, and does not stop the proposal.
2. **Supports.** The method is deterministic: over any other, agreement means nothing. The basis is `computed` and the output is the requested one. Or it is `recomputed` with `matched: true`, `against` resolves to **another** admitted
   record of this derivation, by another signer, and all four agree: that record's output = `checked` = this record's output = the requested output. An
   unknown basis supports nothing.
3. **Grant.** An `under-grant` record is judged by itself, by its own grant, before anyone is counted, because `count` takes a signer
   and not a record. It never supports. It adds one fact: whom its signer represents.

Repeated bodies count once. Two bodies by one signer contradict only when their outputs differ, and then the signer contests the
result.

### 3.4 Whose they are

The principal is the action hash of a person's `Human` record, which mishpat calls `identity_root` (ruled, §9.2). A person is counted by
`identity_root` and never by `human_id`. A binding is taken only from the full read of §3.2: that one record passed validation is not enough.

**A right to act is not an identity.** A standing `DeviceBinding` shows that a key may act for a root. To *count* as that person the key also needs
positive evidence that it is theirs: it created that `Human` itself, or the person's own roster names it by a row that both keys signed (links a and b), on
the same person the space admitted (link d). The step from that roster row to a `Human` needs its own authenticated
fact, `(chain root, handle) → identity_root`, which the reader supplies and which must agree with the membership; without it the signer is `no-agent-binding`. A binding without that gives a relationship of representation and no voice. Being a controller in a steward
set or a recovery quorum is never such evidence.

**Then and now.** `keys_of` returns former keys too, because they join groups and exclude. They give no authority: whether someone may act as a steward or hold a seat is judged only by
the bindings that stand at the snapshot.

**A key can be tied to more than one root.** A node that began its own identity can later join another person's as a device and keep its own. The
reader takes all of them, never the first it finds:

| The key is | As a reproducer | As the builder |
|---|---|---|
| shown to be one person's, and tied to no other root | that person | that person's group is excluded |
| tied to one root by a binding alone | nobody (`no-agent-binding`) | `builder-unresolved` |
| tied to several roots | nobody (`contested`) | `builder-unresolved`, unless it created exactly one of them; then that one is the builder and the whole group is excluded |
| tied to none | nobody (`unbound-signer` or `no-agent-binding`, by the link that is missing) | `builder-unresolved` |

**A key tied to several roots joins them.** Those roots become one group, and so do groups that share a root. A group has at most one voice, whichever of
its keys signed, and if it holds the builder the whole group is excluded. Otherwise the shared key would count as nobody while another key of each root
still counted as two people. Joining can only lower k. A binding needs the key's own signature and the identity's approval, so nobody can
join a stranger's group alone; but two people who share a device do lose one voice, and the verb must tell them so.

**How this enters `count`.** The interface and the closed reasons of `count(records, space, head, builder)` stay unchanged. The verb prepares its input:

1. judge each record's grant and set aside, with its reason, every record that cannot count;
2. build the groups, and give each a canonical name (its lowest root in byte order). **From here on every principal is written by its group's name**: the builder, the actor, the
   seats, and both ends of every representation. A root left under its own name would slip past the exclusion;
3. resolve the builder to a principal of their own, and list everyone excluded with them: the builder's group, and whoever the builder represents or is
   represented by under a grant, from non-counting records too. If the builder is a collective, its members are on its side, and so are the members of a collective inside it;
4. apply S4's overlap: if a collective and one of its members both have a supporting record, set the collective's aside. A collective whose members hold the builder is excluded with
   the builder;
5. call `count` with a resolver over that snapshot, which returns the group's name as the principal and step 3's list as the builder's `represents`.

A missing complete set for the builder, the actor, a witness seat **or any counted principal** refuses the whole act (row 9). The bundle shows what steps 1 and 4 set aside beside `count`'s own
uncounted list, so that nothing disappears.

**The least number.** The builder is never counted, so `required_k: 1` already needs two people. This page sets no higher floor; a
space may. All numbers here assume people the space admitted once each; S5 names the case where it did not.

## 4. Refusals

A refusal names its code, the record at fault and the cure if there is one. It writes nothing. The list is closed. The verb returns the
first that it can establish, in this order, and any others it had already established. It does not evaluate a policy it could not find.

*Who*: **V** the native verb, **W** each witness, **C** the coordinator, **I** the integrity validator. *DNA*: which part has to wait for
the batched DNA move. **V** and **W** can always be built and tested now, with fixtures.

| # | Code | Refused when | Who | Waits for the DNA | Test case |
|---|---|---|---|---|---|
| 1 | `malformed-input` | a caller's field is missing, unknown or does not parse | V C | no | The caller adds `space` and is refused, not ignored |
| 2 | `result-unnamed` | after a whole read the action is absent or unauthentic, or no artifact of it has this derivation and output | V W | no | Release 2's action offered for release 1's output, which release 2 does not contain |
| 3 | `no-declaration` | the result's record names no declaration, or it is absent, is not authorized by the space, or does not cover this kind and reach | V W | no | A result signed before the field existed |
| 4 | `policy-invalid` | a policy is absent, is for another space, is not authorized by the space, or can never be met (a quorum above 64, more seats asked than exist, or fewer than two different sources) | V W; C I for what is public | I | A real witness policy of another space; one that nobody of the space signed |
| 5 | `no-wider-reach` | the target is `private`, `self` or `intimate`, or is not wider than what this result already has | V W C; I for the names | I | To `intimate`; twice to `community` |
| 6 | `not-a-steward` | the actor is not a current steward of the space | V W | no | An agent session with no steward behind it |
| 7 | `builder-conflict` | the content record names a builder agent key that is not its signer. A legacy `user@host` is only shown | V W | no | Both forms: the key refuses, the legacy string does not |
| 8 | `builder-unresolved` | the builder cannot be shown to be one person or one collective (§3.4), which includes two roster rows for the builder's signer (`Contested`) | V W | no | A builder with no `Human` and no binding; one with a binding alone |
| 9 | `closure-uncertified` | all reads were whole, and the complete key set of the builder, the actor, a witness seat or a counted principal, or the overlap of people and collectives (collectives inside collectives too), is missing (`NoCertifiedClosure`) | V W | no | Ben counted, his second agent known, his key set not shown |
| 10 | `builder-is-actor` | the actor is in the builder's excluded set | V W | no | A builder who is a steward and has two honest outside reproductions |
| 11 | `inherited-debt` | the input closure holds a check read as `claimed` and not settled, or a pin that settled red and is still contested | V W | no | Both: the unsettled pin, and the pin that settled red |
| 12 | `output-diverges` | an admitted record of this derivation has another output | V W | no | Two agree and a third differs. All three outputs are shown |
| 13 | `contested` | an admitted `recomputed` record of this derivation with `matched: false`, or a standing contest | V W | no | One failed recomputation blocks an otherwise full count |
| 14 | `too-few-principals` | `observed_k` is below `required_k` | V W | no | **First test, below** |
| 15 | `evidence-omitted` | the witness holds something that bears on the result and the bundle lacks it | W | no | A second record by Ben, who is counted already, reaches the witness and not the actor. It is refused, although k would stay the same |
| 16 | `witness-policy-weak` | the witness policy asks for a quorum with `2 × quorum <= seats`, or gives two seats to one principal, or a seat to a collective: a seat is one person | V W C; I for the number | I | Two of four; two seats, one person |
| 17 | `witness-ineligible` | a signature is by a key with no seat, by the author, or by someone in the actor's or builder's sets | W; C I for seats and the author's key | C I | Two of three signed, one of them the actor |
| 18 | `witness-quorum-unmet` | signatures from fewer different seats than the policy asks were handed in | C I | C I | Three are asked, one signs three times |
| 19 | `decision-mismatch` | a signature does not verify over the decision's bytes, or the envelope or its author differs from the decision | C I | C I | The target reach is widened after signing; another steward mints it |
| 20 | `decision-stale` | it is minted before `read_at` or after `mint_by` | C I | C I | A membership is withdrawn, then the time runs out |
| 21 | `wrong-door` | the kind is offered to `issue_attestation`, or an entry is updated into it or out of it | C; I for updates | C I | An update that changes the target reach |
| 22 | `not-activated` | `mint`, or a reader acting on a graduation, outside a fixture while the switch of §8 is off | V (`mint`) C, and every reader | C | A complete, signed decision on alpha |

**Not refusals.** `unmeasured`: a source could not be read whole; the verb says which, exits with its own code and writes nothing. A single
record that is not authentic, or a signer who does not count, is listed in the bundle with its reason and stops nothing. Evidence or a bundle above
the size limit, and a walk past 4096 keys and identities together, are `unmeasured`, never cut. The size of the evidence is taken as it was read, before a record is
opened. Both limits are first values; nobody has measured them against a real space.

**The first test.** Ana builds. Ben signs with two devices and an agent of his. `observed_k` is 1: with `required_k: 2` the
answer is `too-few-principals`. Then Cleo signs once, and it is 2.

**The two-identities test.** Ana's node has its own `Human` and is also bound as a device of Ben. It reproduces her build. It counts as
nobody, and it joins Ana and Ben into one group, even in a build it did not sign: Ben's own laptop, reproducing the same build, is excluded with her. If Cleo built it
instead, and Ana's phone and Ben's laptop both reproduced it, `observed_k` is 1 and not 2.

**The representation test.** Ana builds and acts for Ben under a grant. A shared key joins Ben and Cleo, whose root sorts first. Ben reproduces. `observed_k` is 0: Ben is excluded
under his group's name.

**The unread binding.** As before, but the shared key's binding lies beyond what the reader could read. The answer is `unmeasured`, never 2.

**The full passing case.** Fixture people: Ana builds; Ben and Cleo each reproduce; Dov is a steward and acts; Eli, Fay and Gus hold the three
witness seats, and the quorum is 2. The policy asks `required_k: 2`, lists two evidence sources and allows ten minutes from reading to
minting. Space, declaration, policies, memberships and bindings are older than the build, and Ana's record names the declaration. All seven
are separate groups by a whole read, and each key is shown to be its person's own. The result starts at `intimate`, with no live graduation. The input closure, rebuilt
from the bundle, has exactly one check, settled green. No record contests anything, and both sources hold the bundle. Dov proposes at 12:00. Eli and Fay read both sources whole, find the same evidence and
sign; Gus does nothing. Dov mints at `community` at 12:05. Expected: one entry; a second mint answers `no-wider-reach`; nothing in the entry
names Ben or Cleo. Ana's key can be found through `result_action` by anyone who can read her record. Then Dov revokes, and the reach
is back where it was, also when Dov mints the same decision again before 12:10 with the signatures in another order, in whichever order the two signals arrive and however often they are replayed.

## 5. The bundle and the decision

Both are canonical DAG-CBOR with `epoch: 1`: map keys in canonical order, lists sorted by the encoded DAG-CBOR bytes of their items, times as whole seconds since 1970, UTC. Where this page orders action hashes, as for a group's lowest root, it orders their printed
text, byte by byte.
Part 4 ships one test vector of each, with its bytes, and one variant for each changed author, reach, deadline and bundle that must fail.

- **Bundle**, private, at the space's reach, addressed by its CID: the content record; the input closure's material; candidate and dependency records as signed bytes; every
  contest; for the builder, the actor, each counted principal and each witness seat the signed proofs of links a to d, grants and the complete key
  set; every binding that joins a group and every grant that excludes someone, also when that key signed no result; which counted people belong to which counted collectives; for each evidence source the head read; `observed_k`; everything not
  counted, with its reason; and a random 32-byte `salt`. At most 4 MiB. The space keeps it for as long as the graduation stands.
- **Decision**, the thing signed and published: the fields listed in §6. It names the bundle by CID and carries every public choice, the author's key included. It does
  not contain its own address. **Its bytes are carried in the entry as they were signed**, with the signatures beside them. Every reader verifies those bytes first,
  then decodes them, and nobody encodes them again (D7). So nothing public can be changed after signing.

**A witness signs only when** their own whole read, at the source heads the bundle names or later ones, leads to the same records, dispositions, groups and decision, records that
count zero included. If something relevant is new, they sign nothing and answer `evidence-omitted`; the actor proposes again. They also check that the
policy's seats belong to different people, none in the actor's or builder's group; that the bundle can be fetched, by its CID, from at least two of the
space's sources; and that `read_at` is not in their future (two minutes' tolerance) and `mint_by` has not passed. `mint_by` is exactly `read_at` plus the policy's age limit,
so there is one interval and not one per step.

A withdrawal after the entry is minted does not undo it (S7). A peer network cannot prove that no record exists anywhere. The honest
claim is: every signing witness read every source the space listed, whole, at that time, and knew of nothing more. That a quorum is more than half the seats, that
two sources hold the bundle, and the limit of 64 signatures are choices this page **proposes**; S7 asks only for a named, independent body.

## 6. The kind: `attestation:derivation`

`Content` with `content_type: "attestation:derivation"`, issued by the actor. No new entry type.

| Common field | Value |
|---|---|
| `subject_kind` / `subject_cid` | `computation` / the output CID |
| `validation_method` | `M-of-N-vote`, set by `graduate_derivation` itself. The generic function derives it from a governance parent. This kind has none, and an entry that carries one is invalid. Without that rule the governance projector would read a graduation as a vote |
| `proof_evidence` | `{ "class": "witness" }`: the issuer's signed action. `confirmation` does not fit: the schema and the DNA ask for different fields, and its chain means public attestations |
| `expires_at` | null. A graduation does not lapse; its issuer revokes it |
| `evidence_json.summary_metric` | the object below. In a revocation it is empty |

**Schema**, to become `elohim/sdk/schemas/v1/attestation/subtypes/derivation-metadata.schema.json`. The whole entry stays under the 64 KiB
that the attestation reader accepts.

```json
{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "$id": "https://elohim.protocol/schemas/v1/attestation/subtypes/derivation-metadata.schema.json",
  "$comment": "Source of truth: Holochain DHT (sub-shape of attestation:derivation's evidence_json.summary_metric). Category A.",
  "title": "DerivationAttestationMetadata",
  "description": "A signed decision that a space's policy was met for one output of one derivation at one reach, as the bytes its witnesses signed.",
  "type": "object",
  "additionalProperties": false,
  "required": ["decision", "signatures"],
  "properties": {
    "decision": { "type": "string", "contentEncoding": "base64", "maxLength": 8192 },
    "signatures": {
      "type": "array", "minItems": 1, "maxItems": 64,
      "items": {
        "type": "object", "additionalProperties": false, "required": ["signer", "signature"],
        "properties": {
          "signer": { "type": "string", "pattern": "^uhCAk[A-Za-z0-9_-]{48}$" },
          "signature": { "type": "string", "contentEncoding": "base64", "maxLength": 88 }
        }
      }
    }
  }
}
```

**The decision's fields**, all required, no others outside `ext` in epoch 1:

| Field | Type |
|---|---|
| `epoch` | 1 |
| `author_agent` | agent key (`uhCAk…`), the entry's author |
| `method_cid`, `input_cid`, `output_cid`, `bundle_cid` | CIDv1 |
| `input_form` | `projected` or `raw` |
| `result_action` | action hash (`uhCkk…`) of the result's signed record |
| `declaration_action`, `graduation_policy_action`, `witness_policy_action` | action hashes on the content DNA |
| `space_action` | action hash of the `Collective`. It is on imagodei's DNA, so the validator only compares it; Qahal writes it `collective:<this value>` |
| `target_reach` | `trusted`, `familiar`, `community`, `public` or `commons` |
| `required_k` | integer, 1 or more |
| `read_at`, `mint_by` | seconds since 1970, UTC |

**Manifest entry**, in `elohim/sdk/domains/infrastructure/manifest.json`, beside `attestation:device-health`, which releases
ride on today and D5 refuses for this:

```json
"attestation:derivation": {
  "description": "One graduation: a space's policy was met for one output of one derivation at one reach. Minted only by graduate_derivation.",
  "subject_kinds": ["computation"],
  "metadata_schema": { "$ref": "../../schemas/v1/attestation/subtypes/derivation-metadata.schema.json" },
  "authorization_predicate": { "type": "graduation-decision" },
  "uniqueness_anchor": "attestation:derivation:{subject_cid}",
  "default_expiration_days": null,
  "revocable_by": ["issuer", "governance"]
}
```

The manifest schema accepts any predicate and anchor text, and the code generator takes only the kind's name and its pillar from it. So
these two fields describe and do not protect. What protects is the hand-written validator branch below.

**What the integrity validator checks for this kind**, with nothing but the entry, its action and what it can fetch by address on the content DNA, its own.
The declaration and both policies must therefore be records on the content DNA.

- **Issuance**, with no revocation in it:
  - the schema, and the whole envelope of the table above: `attestation_kind` agrees with `content_type`, `author_id` with the action's author, no
    governance parent, no vote value or weight, and the serialized entry within its size;
  - the signatures are sorted by signer, each signer once, and each key is the full agent key rebuilt from its own 32 bytes, so one key has one spelling, in the policy's seats too;
  - each signature over the decision's bytes as carried; every signer's key belongs to exactly one seat, each seat counts once, none is the author, and there are at least as many as the quorum,
    which is itself more than half the seats;
  - the decision decodes canonically, and every field has the type and the bounds of its table, whatever the JSON schema let through;
  - the decision against the envelope: `output_cid` is `subject_cid`, `target_reach` is the entry's `reach`, `author_agent` is the action's author;
  - the time: `mint_by` is `read_at` plus the witness policy's age limit, and the action lies between them;
  - the chain, in one direction. The result's record contains an artifact with exactly this method, input form, input and output, and names the declaration. The
    declaration names the two policies for this kind and reach, and their addresses and the space are the ones in the decision. A record cannot vouch for its own signer: who may sign for the space
    is certified by the witnesses, and becomes checkable here only with an authority record whose own authority comes from elsewhere (§10). `required_k` is the graduation policy's.
- **Revocation**, with no decision in it. The envelope and author checks above hold here too. It names the graduation's entry hash (`supersedes_cid`), **its action hash and the hash of its decision's bytes**.
  It ends that decision, so the same decision in another entry, with other signatures or another order, is ended too. The validator fetches the action,
  because an entry alone does not show who wrote it, and requires the same entry, author, subject, kind and decision, and that the target is an issuance.
- **Update**: both the old and the new entry are looked at, and the kind may be neither.
- **Delete**: a delete of an entry of this kind, of a declaration or of either policy is invalid, in the entry form and in the record form of the operation. Every reader of them also
  reads with details and disregards deletes: what ends a graduation is a revocation and nothing else. Test: someone who is not the issuer writes a delete, and the reach stays.

**Every record fetched by address** (the result, the declaration, both policies, a revocation's target) is checked by the validator itself, whatever the fetch reported: the entry type by
zome and index, public visibility, that the decoded entry hashes to the action's entry hash, and then this list's own rules for that record. Readers do the same (§8).

It does not check who anyone is: that a signer's seat is a different person from the actor's or builder's other keys, or that the author is still a
steward, is what the witnesses certify (§9.1). It needs the validation callback to pass the action on; today it hands over the content
alone.

**Projection.** The row is named by the graduation's own entry hash, kept apart from `Content.id`, which is part of what is hashed.

Separately, the signal's `entry_hash` field carries the action hash today and has to carry
the entry's. Today's id is made of kind, issuer and subject, so two reaches of one
output would overwrite each other. Live reach is the graduations minus those whose decision a valid revocation names, whatever the order of
arrival; a replayed signal cannot bring one back. The projector needs the kind's manifest reference, or the row's `manifest_ref` is
`unknown`.

## 7. P2P design gate

- **Bundle, unsigned decision:** Private (B), at the space's reach. Identity: CID.
- **Graduation:** Notarized (A), entry type `Content`, integrity zome `content_store_integrity`, **DNA-hash-moving**. Identity:
  entry hash, as `cid`; the action hash is only the anchor.
- **Coordinator:** `content_store::graduate_derivation`. Useless before the kind exists.
- **Projection:** the existing attestation projector. No new route.
- **Head cost:** one head per result and reach. Releases are tens to low hundreds a year. Gate results would be thousands,
  above the 500 at which the gate asks for bundling, so they do not graduate one by one (§10).
- **Stakes:** the same rules at every declared stage. Fixture people are allowed at Simulacra; a weaker rule is not. Contests are
  never filtered.
- **What an outsider learns:** that this space vouched for this result at this reach and time; how many people its policy asks
  for; who issued it; and the witnesses' keys. In a small or well-known space that may be enough to guess who reproduced it, so
  this page promises no anonymity. The salt in the bundle keeps two graduations by the same people from being linked by an equal
  digest. `observed_k` stays inside the space. The result itself is a public reference: whoever can read it learns the builder's key, and a witness who also reproduced the result is not hidden as a witness.
- **Alone:** a person with one roster keeps every use of their own results. The verb tells them k is 0 or 1 and what would
  change that, and it is a correct answer (S8).

## 8. Before any graduation counts for real

One switch, off until the steward turns it on, stands for this whole list. `mint`, the coordinator **and every reader that would act on a graduation** refuse outside fixtures while it is off. A check in the command
alone would protect nothing. Switching release promotion over stays the steward's own act.

1. D5's three: the content DNA authenticates an attestation's issuer; release promotion counts principals, not in shadow; the
   reanchor backfill skips attestations (its query does today; the regression test stays).
2. Each of the three passes the test of one human, two devices and an agent.
3. Links a, c and d are authenticated, and `binds-identity` is protected by mishpat's integrity rules, not only by its coordinator
   (part 1c; the steward's condition on §9.2).
4. The reads of §3.2 exist for real, whole in both directions, and say so when they are not. Today's enumerations are bounded, and one does not report its own limit.
   Each record they return is checked as §6 asks of the validator.
5. A space has a declaration, a graduation policy with its sources, and a witness policy, on the content DNA.
6. The rulings of §9.
7. (Proposed.) Whoever acts on a projected graduation first reconciles that projection with the network, which may hold a revocation that has not arrived.
8. (Proposed.) The verb's reader authenticates each answer itself, and passes on none that only a storage peer vouches for.
9. (Proposed.) The coordinator checks the public chain that the validator will check: the result's record names the declaration; the declaration names the graduation policy and the witness policy for this kind, reach and space; and `required_k` is the graduation policy's. It needs the storage form that §10, item 1 leaves open.
10. (Proposed.) A record that cannot be read holds a graduation back only where it could change the answer.
11. (Proposed.) A signature from the seat that holds the author's key does not count, whichever key of that seat made it.
12. (Proposed.) Every general reader of projected attestations shows a graduation as ended once it is revoked, and shows none where row 22 refuses.
13. (Proposed.) A change to the shared test vectors selects the tests of all three programs that read them, and `content_store`'s unit tests run in a named gate or job.
14. (Proposed.) A witness's refusal names the reading that differs, the adopted head included, and says what the actor can do.
15. A ruling on whether the holder of a witness seat must be a member of the space (link d of §5).

## 9. Rulings

### 9.1 Who re-derives the count (S3, S4, S6, S7 and the interface)

S6 asks two things that cannot both hold on an open network. The validator, which runs on every peer of the content DNA,
re-derives each principal from the bundle; and the bundle stays inside the space, with only its digest public. A validator may
read the entry and what it can fetch by address on its own DNA, and nothing else.

*State: ruled.* On 2026-12-24 the steward of record, given the fuller account below and asked first-hand "Do you agree that the
witnesses vouch for signatures, memberships, sponsorship and excluding the builder, as well as the count?", answered "yes."
(session 25dd1752). Other passages of this page marked *proposed* keep that mark.

> **Before (S6):** "The validator re-derives the principal from the bundle. It refuses the act when any link is not authentic,
> when a `Membership.collective_cid` is not the space the result's prior declaration names (S1), when two proofs resolve to one
> principal (S5), or when the builder's own signer does not resolve (S9)."
>
> **After:** "Each witness checks every record's author signature and the shape of its chain, and re-derives every principal from the
> bundle. A witness refuses to sign when any link of a counted record is not authentic, when a `Membership.collective_cid` is not the space the
> result's prior declaration names (S1), when two principals claimed as different resolve to one (S5), when a complete key set or the overlap is
> missing, or when the builder's own signer does not resolve (S9). The validator checks what is public: the chain of
> declaration and policies, the seats, the quorum, the signatures, the author, the time, and that the entry is what the witnesses signed. Any member of
> the space can fetch the bundle, re-derive the count and contest it."
>
> **Before (S4):** "the validator applies the exclusions to that certified set" — **After:** "each witness applies the exclusions to
> that complete set"
>
> **Before (S7):** "The validator applies the S5 collapse to that certified set, and an act without it is refused" — **After:** "Each
> witness applies the S5 collapse to that complete set, and signs nothing without it"

The refusal's name `NoCertifiedClosure` stays. The same move changes who acts, and nothing else, in: S3's closing paragraph (the bundle, not the public act, carries the roster rows);
S6's heading and its sentences on author signatures, on the shape of the chain and on the carried create; the standing contract, where the resolver of links c and
d runs at the witness and not in the DNA; and questions 6 and 7 of the 2026-12-18 review, of which 6 is replaced. S5, S9 and S7's duty of
completeness stay as they are.

**What it costs.** People outside the space trust its witnesses for more than a number: that signers and memberships are real, that no
sponsored runner counted, that the builder is resolved and excluded, that people and collectives do not overlap, and that the evidence exists. A dishonest
quorum could certify any of these falsely. The space's members could show it, but only while they can fetch the bundle; hence the rule in §5
that witnesses confirm this before signing. The network could not show it.

**Recommendation: adopt the change.** Publishing the bundle instead would tell everyone who belongs to the space and which keys are theirs.

### 9.2 Which record is the one principal key (link c, question 3)

*Ruled* (steward, 2026-12-23, relayed by another working session): the principal is mishpat's `identity_root`, on the condition that it is agreed and protected by the
DHT and not held by one device. It is the action hash of the person's imagodei `Human` record, so the other candidate, the target of
`AgentKeyToHuman`, is the same value when both speak of the same person.

**What proves it: proposed.** A standing `DeviceBinding` proves only that a key **may act for** an identity. A node that has its own `Human` can join another person's
identity as a device and keep its own; the sweettest `a_node_with_its_own_identity_joins_as_it_is` does it.

> **Proposed:** "A key counts as a person only when it is shown to be that person's own, by the `Human` it created or by the person's roster row that both keys signed, and when a
> whole read ties it to no other `identity_root`. A key tied to several counts as nobody and joins those identities into one group, which has at most one voice and is excluded whole
> when it holds the builder. `AgentKeyToHuman` is an index for finding these records, and never proof: integrity does not authenticate who wrote it. A controller of an identity is
> not thereby that person."

**What it does not solve.** A person with two `Human` records and separate keys for each is two principals, unless a shared chain root, an admission or a rotation joins
them (S5). A collective has no `Human`: its principal key is its own `Collective` record.

## 10. Not decided here

1. **How these records are stored, and who may sign them for the space:** the declaration, the graduation policy with its evidence sources, and the witness policy with its seats, keys, quorum and
   age limit. Signing with a key made for the space, not one's own, would disclose less.
2. **Gate results in bulk:** many results under one head.
3. **A race.** Two stewards on a split network can both mint. The entries say the same thing and are read as one.
4. **Narrowing by the space.** The integrity rule accepts a revocation only from the original issuer, so the manifest's
   `governance` has no effect yet.
5. **A steward acting for a collective**, told apart from that steward acting for themselves (open in S4).
6. **Two collectives that share a member.** S4 settles a collective and its own member. Whether two collectives with a member in common are two voices is not ruled.
   Until it is, both count, which is the larger number, so it has to be ruled before activation (§8). The same question covers a second collective that holds a member of a
   collective builder: it counts today, while it would be excluded if that member had built in person. Proposed: collectives that share a member have one voice between them, and
   one that holds anyone inside the builder is on the builder's side. Both can only lower k.
7. **A former key as a reproducer.** Former keys join groups, exclude, and give no authority. Whether a record signed by a key that is no longer current still gives its
   person's voice is not ruled. It gives one today.
8. **A grant that ended after the build.** A grant counts for the exclusion if it stands at the snapshot, so one that lapsed after the build excludes nobody. Whether the time of
   the build should decide instead is not ruled.
9. **A seat holder outside the space.** §5 asks for the membership proof of the actor and of each seat, but no row refuses a seat holder who is not a member. Either row 16 gains
   that case, or §5 allows the proof to be absent.

The release-manifest schema in rakia does not yet declare the result's `declaration` or an artifact's `derivation`. It has to, before anything writes them.

## 11. Order of building

1. Part 4a, no DNA change: the declaration's fields, `propose` with every **V** row, and against the fake reader the first, two-identities, representation and unread-binding tests.
2. Part 4b, no DNA change: `witness`, the signed decision with its test vector, two devices with fixture people, `evidence-omitted`.
3. Part 1, on its own branch for the planned re-genesis: the kind, the validator branch, issuer authentication, votes by author, and mishpat's own protection of `binds-identity`;
   proven in sweettest with fixture people.
4. `graduate_derivation`, the projector and the full passing case of §4.
