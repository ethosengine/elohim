---
title: "What a setting declares, how a value is chosen, and who may differ"
id: setting-declaration-and-latitude-design
status: Draft
class: architecture
context-tier: disclosed
steward: human:matthew
serves: [settings-change-by-election]
created: 2026-12-31
domain: D2
topic: [settings, declaration, value-set, latitude, content-addressing, p2p-design-gate]
graduation-trigger: >-
  Station Step-down-costs-more is accepted with the shapes of sections 2 to 5 in use, and any
  difference between this text and the shipped schemas is corrected here.
cites:
  - "settings-as-elected-releases-epic | Settings travel as elected releases: one way to turn something on, and back, that a community can account for | sha256:9e2fee0bbcc97259 | path: genesis/docs/superpowers/specs/2026-12-31-settings-as-elected-releases-epic-design.md"
  - "runtime-artifacts-elected-content | Runtime Artifacts as Elected Content | sha256:d0cc4156d432ab67 | path: genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md"
  - genesis/data/timeline/backlog/manifest-config-archetype-cascade.md
---

# What a setting declares, how a value is chosen, and who may differ

> **Proposal, 2027-01-01.** What this proposes is not built. Where it describes what exists today, it
> says so. The steward has approved the plan of work, the rule that each setting declares who may
> differ, and the four rules for protections. The steward has not yet accepted this text as a whole.

Design for the epic `settings-as-elected-releases-epic`. It describes what we intend. Sections marked
**today** describe source at `58831b1a89`, read and not run.

**Words used here.** The epic explains these at length. In short:

| Word | Meaning |
|---|---|
| component | A program that reads settings, such as a peer's storage program or a doorway |
| release | A signed, unchanging package with an address made from its content. Here it carries a set of values |
| channel | A named feed of releases that a device may choose to follow |
| head | The release a channel stands on now. Devices that follow the channel take it up |
| staged release | A candidate: published on the channel, and not its head |
| canary | A device that has agreed to try staged releases early |
| trial | The time a canary runs a staged release before it reports |
| witness | A canary's signed record that the release worked there |
| bar | What a release must have before it may become the head: how many witnesses, after how long a trial |
| election | Making a release the head. Every device applies the same rule to the same signed records. It is not a vote |
| earned tier | The standing a release gains by being elected. An author whom the earned tier would accept is one who may elect on that channel: its creator, their delegate or the steward who founded the network |
| `config-epr` | The name, in the code, of the kind of release that carries settings |
| CID | A content identifier: an address computed from the bytes it names, so the same bytes have the same address everywhere |
| `brit` | The project's version-control tool |
| device archetype | A kind of device, such as a laptop or a home server, with defaults that suit it |

## 1. What exists today

`SettingSpec` (`elohim/elohim-settings/src/runtime_config.rs`) gives a setting a name, a kind, a
default and notes. A file of `KEY = "value"` lines is watched, and settings marked live change
without a restart. A `config-epr` release replaces that whole file: a key it leaves out returns to
the value the program started with. The device's private chain (`RuntimeManifest`) records its
follows, and stores the settings file beside the record without covering it by the record's address.

## 2. The declaration

A declaration ships with the code that reads the setting, so code and declaration cannot drift.

| Field | Meaning |
|---|---|
| `id` | Stable name. If the meaning changes, it is a new id. An old name is never reused, because a device still running old code would read the new value with the old meaning. |
| `type`, `bounds` or `steps` | What a legal value is |
| `default` | The value when nobody has chosen. May differ by device archetype |
| `applies` | `live`, or `start` when it is read only as the program starts |
| `kind` | `release` (temporary), `operations`, `experiment` (temporary) or `tuning` |
| `subject` | `process`, one value for the program, or `space`, a value for each community it serves |
| `differs` | Which of network, community, household and device may choose, as a set |
| `range` | How far each of those may go |
| `protects` | `none`, or who is protected, from what, and which direction weakens it. **Required** |
| `cost` | For a protection: who pays when it is raised, and any other protection it pulls against |
| `risk` | For a protection: who is at risk when it is lowered, `owner` or `others`. Left out or disputed, it is `others` |
| `urgent` | For a protection: how much of any period urgent raises may fill, such as three days in thirty. Given only when the effects of a raise can be undone. Left out, there is no urgent raise |
| `notice` | For a protection: how long people are told before the network's level goes down. Required for a protection |
| `affects` | `device`, `members` or `public` |
| `stewards` | The roles that answer for it. More than one is normal |
| `bar` | How many witnesses, and how long a trial, before election |
| `retire-when` | The condition that ends it. Required for the two temporary kinds, `release` and `experiment` |

Rules:

- A declaration without `protects` is refused. One that says `none` needs a reviewer who did not
  write it. Leaving out a protection by accident is the mistake this catches.
- A protection that says `risk: owner` needs a reviewer whom its author did not choose. On a machine that several
  people use, or that keeps other people's data, a risk is seldom the owner's alone.
- A protection always lets the device choose, and its range always reaches the strictest step, so that
  an owner can raise it.
- A change that could leave anyone less protected, or widens a range or lowers a bar, is itself a
  weakening. Examples are shortening `notice`, lengthening `urgent`, a weaker default, turning `risk`
  from `others` to `owner`, narrowing a range past a level someone holds, and retiring a protection's
  id for a new one. A retired id names what replaces it. Where others are at risk, the release that
  carries the change waits out the old `notice`. The gate
  compares the declaration with the last released one and asks for the higher review. Local choices
  that relied on the old declaration lapse until someone affirms them again. A choice that raised a
  protection does not lapse.
- Reaching `retire-when` blocks a new election of that setting and fails its gate. It never stops a
  running program.

## 3. The value set

```
{ schema, values: { <component>: { <setting id>: value } }, handles: { <setting id>: <slot name> } }
```

- Encoded as canonical dag-cbor, a format that gives the same values the same bytes whoever writes them.
  Its identity is that record's CID (`bafyrei…`). A release carries
  the same bytes as an artifact, under a byte CID (`bafkr4i…`).
- It names no community, no declaration and no date. Two communities that choose the same values get
  the same address, and an old set stays valid when the declaration moves on.
- A secret never appears: not its value, not a file path and not a hash of it. `handles` names a slot,
  an empty labelled place for a secret. Each device fills its own slots, and each slot belongs to one
  setting.
- Every program knows the ids that each kind of program declares, from the shared schemas. An id that
  none declares is refused everywhere. A program checks the values in its own section only, and
  reports and passes over a section belonging to another, so one release can serve a peer and its
  doorway. A program given a value it cannot use keeps the one it had and says so.

## 4. The release

The existing `config-epr` kind on a channel named `runtime:<class>:<network>:<name>`. It keeps the
release design's rules and adds these:

- It never changes what a device follows. To follow a channel is to agree to run what it carries, so
  that is the device's own act. A release that names the follow list is refused.
- A `config-epr` release is accepted only on a channel whose `<class>` is `config`, and such a channel accepts
  nothing else. Other classes keep their present rules; several live channels are not named after the
  kind they carry.
- It is applied whole or refused whole. An unknown key, a value that does not parse and a failed
  reload are refusals with a name, and the earlier settings stay in force. **This reverses a deliberate
  rule.** Today an unknown key is carried, so that a peer one build behind can take a release that
  added a key. The new rule has a cost and an order: the program that reads a key is on every peer
  that follows the channel before a release names it. We accept that, because a release that reports
  success and does nothing is worse than one that waits.
- A network release that leaves out a protection the network's lasting set holds is refused. Otherwise
  silence lowers it. Dropping the dated line of an urgent raise (section 7) is not leaving it out. A community's release may leave out its own raise. That takes it back, and its members are
  told.
- A canary takes a staged release only from an author the earned tier would accept. The device also
  holds a minimum number of witnesses of its own. It is one, fixed in
  the program, until the declaration's `bar` replaces it. The one exception is an urgent raise
  (section 7), and the device checks for itself that the release is one.
- Going back makes the earlier release itself the head again. It does not make a new release out of
  old contents. That release already has its
  witness, so it needs no new one. Having once been the head is not enough: a release that never met
  the bar is refused on the way back too, unless it is an urgent raise (section 7).

**Release manifest 2.1** makes the conductor roles optional for this kind and adds two fields. One is
the dated line of an urgent raise. The other is `requires`: another
channel, and the oldest release of it this one works with. Today's reader refuses any version but
2.0, so the order is fixed: a reader that accepts both, then every peer running it, then the first 2.1
release. Two limits stand until station Roles-optional lands:

- A peer finds the channel's head through its conductor, so with the conductor down it learns of no
  release of any kind. It also keeps what it has resolved in memory only.
- A settings release is checked against the coordinator code the peer runs. If that code has changed
  since a release was made, going back to that release is refused.

## 5. Four layers

| Layer | Who chooses | Where the choice is kept |
|---|---|---|
| Default | the author, by archetype | the declaration |
| Network | the channel's root author or delegate | the network's settings channel |
| Group | a community's or household's steward | that group's settings channel |
| Device | the device's steward | the device's private chain |

- The nearest layer that may differ, and stays in range, wins. **For a protection with `risk: others`
  the strictest layer wins instead.** Otherwise a device that raised itself one step would be left
  behind when the network went further. For a protection with `risk: owner` the device's choice wins in
  either direction, and if the device has not chosen, the strictest of the other layers does.
- An urgent raise sits on top of its layer's lasting choice until its end date, and the lasting choice
  then counts again. The release carries both (section 7), and each device reads the date for itself,
  so the raise ends even when no peer can be reached.
- A device that stops following the network's settings keeps the last network level it knew for each
  protection with `risk: others`.
- A choice that would go below a wider layer's level for such a protection is refused when it is made. One
  made earlier, which a wider layer has since passed, is kept and outranked.
- The default is not one of the layers compared: it applies only when no layer has
  spoken, so a network may openly settle below a strict default. For
  a protection with `risk: others` the default stands as the network's level until the network has
  chosen. So no community or owner may go below it, and a first choice by the network that does is a
  step down, to which section 7 applies. A value outside the range is refused
  when it is made. If the range later narrows past it, the value is passed over and reported.
- A `process` setting takes at most one group, because one program has one value. A second group is
  refused, never merged. A `space` setting is resolved by the community being served.
- The result always names its layer, its release or record, who chose it and the reason.
- The device's private chain records each settings release it takes up as well as each choice made on
  it, by address. So the values in force at an earlier time can be rebuilt on that device, by its
  steward. Nobody outside can rebuild them.
- This carries out the steward's direction of 2026-08-03 that configuration cascades from device
  archetypes. `peer-policy.toml`, where a household already states how much storage it will offer, and
  the settings file seeded at deploy become inputs to these layers.

## 6. Reporting what is in force

The steward of a device sees every value with its layer, release, who and why. Someone outside sees
the network release and one yes or no: does this device differ locally? A fuller public answer would
let a stranger map which homes run which weaknesses.

A witness covers only what its machine runs. A canary with no doorway checks that a doorway's section
is well formed and did no harm to the peer, and its witness says so. Before a protection reaches
doorways, the bar must count a witness from a device that runs one.

A canary's witness names the settings release, the code release and that same yes or no. A trial on a
device that differs is not evidence about the plain release.

## 7. Protections, and acting alone

The epic states four rules for protections, and where they come from. This section says how each one
works. Except where a point says otherwise, it is about protections with `risk: others`.

**Raising for others**

- A protection arrives in steps, usually `off`, then `report`, then `enforce`. Each lasting step up is
  an ordinary election, with its witness.
- An *urgent raise* skips the wait for a witness. It is a release on the same channel, by the people
  who may elect there. It carries the value set already in force, at the same address, and beside it one
  dated line: this protection, this level, until this date. It names the lasting release it stands over.
- A device accepts an urgent raise only if all four of these hold:
  1. The release it names is the last one the channel stood on before this raise was first elected,
     passing over other urgent raises.
  2. That release met its bar.
  3. The value set is the same as that release's.
  4. The level in the dated line is stricter than that layer's lasting level.
- So an urgent raise cannot change anything else, and a device that first sees it during the raise still
  has the lasting values. Once the date has passed, the line is ignored and the release counts as the
  lasting one it stands over.
- The dated line is a field of release manifest 2.1 (section 4), since the value set holds no dates.
- A return to an urgent raise is checked as the raise was. It keeps its first end date and is not an
  extension.
- It records what was seen, why nothing narrower would do, and who decided. The people it covers are
  told all of that at once, with its end date and how to object.
- The next ordinary release either repeats the dated line unchanged or ends the raise early. Ending it,
  or reaching its date, is not a step down.
- Any more urgent time for the same protection in the same period is an extension, whichever layer asks.
  It carries fresh evidence and the signature of someone who had no part in the first raise and was
  not appointed by those who did. Each device adds up the urgent time it has been under, for every
  layer together. Past the declaration's `urgent`, only an ordinary election can raise the level.

**Correcting for someone it harms**

- A correction says that a protection was applied to the wrong person. It is made by the people who
  act for the layer whose level did the harm, and it changes nothing for anyone else.
- It is not a setting and no value set holds it, because a setting may not name a person (section 8).
  It may only ease a protection for that person. They can read it, and it gives its reason.
- Each correction names one person and the finding about them. One that names a group, or everyone, is a
  step down and is refused.
- It eases the protection for one person and can put the others at risk from that person. So a second
  person, who did not ask for it, signs it too. Everyone covered by the protection is told that a
  correction was made and how many stand, without the name.
- A community corrects only its own level. If the network's level alone would still turn the person
  away, the community's correction does not help them.
- How a correction travels is not settled; section 9 says what is missing.

**Lowering for everyone**

- A step down of the network's level needs the higher bar and the declaration's `notice`. Each device
  counts the notice from when it first learned of the release, and keeps the stricter level until then.
  Its owner is told at the start. No release can shorten the notice, and there is no urgent form.
- A new release that lowers a protection changes nothing else, compared with the release before it on
  the channel, so nothing unrelated waits with it. On a device that meets the lower level later, or
  through a return, only the protection waits out the notice. A later release that keeps the same lower
  level does not start the count again.
- What counts as a step down is the result, not the act. A release that says so, one that leaves the
  protection out, a return to an earlier release and a withdrawal each need the higher bar and the
  notice if they would leave the network's level lower. Leaving it out of a network release is refused whatever the
  bar.
- So the rule that a return needs no new witness (section 4) does not hold for a return that lowers a
  protection.
- A witness for such a release comes from a machine that tried it apart from its everyday use, because
  no peer will adopt it before the bar is met.
- A community may take back its own raise in an ordinary release, which its members are told about. It
  may not go below the network's level, in an emergency or otherwise. An owner may not go below a
  level their community has set.
- An owner's own raise survives when the network lowers its level. A community's raise covers its
  members' machines. An owner who disagrees may stop following that community's channel.
- When it is settled, the top step becomes the default and the lower steps leave the code.

**On your own machine**

- Where the declaration says `risk: owner`, the owner may choose any level in the range, above or below
  the network's, and gives a reason.
- A device can always act for itself with nothing else reachable. It may raise a protection, one step
  at a time, giving a reason and a time to look again. After that time the reminder grows louder. The
  step does not undo itself. The same person may take it back, down to the level the network and their
  community have set and, with `risk: others`, never below it.

**Telling the person who was turned away**

- Whichever layer's level it was, a person turned away is told so, and told how to ask for a
  correction. The request carries no message, or it would be a way round the protection. They are not
  told whose level it was or why, because a stranger could use that to learn how a home is guarded.

**Where comparing levels is not enough**

- "The strictest wins" is a holding rule. It keeps people covered until someone looks, and it only works
  when the levels have an order. When two protections pull against each other, a device keeps the levels
  it has and shows the conflict to the people affected. It does not work out an answer for them.
- A trial of a change to a protection looks for people shut out as well as for harm let in, and its
  witness reports both.
- Reading your own data and leaving are never subject to a setting.

## 8. Limits on power over people

- No layer may target a named person. A setting reaches a device or a space.
- A value whose `affects` is `members` is shown to those members with its reason, where they meet its
  effect.
- A group may not raise the observation of its members above the network's value.

## 9. Not yet held

**A correction has no carrier.** It names a person, so it must not sit on a record the whole network can
read, and it still has to reach each device that applies the protection. Within one community that is a
small group. For the network's own level it is every device, and we have no private way to do that.
Step-down-costs-more settles the community's case. The network's case stays open.

**What the limits do not stop.** Two protections that shut out the same people can each be raised
urgently, and the limits count them apart. Many corrections, one at a time, could hollow a protection or
leave one person as the only one it still stops. People see the count and can object, and no rule stops
it. Until a declaration's `risk` can be disputed on the record, `owner` rests on its reviewer alone.

**Nobody is bound to answer an objection.** An objection is shown beside the change to everyone the
change covers. The councils the manifesto describes for appeals do not exist for settings, and the
constitution's draft leaves open who declares an attack. Until that changes, the end date, the notice
and the record are what limit a wrong decision.

**Withdrawal.** A value found to be harmful should not return through a revert. That needs a lasting
record, on an existing kind of attestation, that every layer checks. It is station
Withdrawn-stays-withdrawn. Until it is accepted, reverting past a bad value can bring it back, and an
operator must check.

**A reason for going back.** Making an earlier release the head again leaves no place to say why, or
which release is being undone. A reader sees that the head moved and who moved it. A carrier for the
reason is part of Withdrawn-stays-withdrawn.

**Who may stage.** Who may publish a candidate is a question for every kind of release. It belongs to
the release work and not to this design.

## 10. P2P design gate

One output for each entity. No entry type is added and no integrity zome changes, so all are
DNA-hash-NEUTRAL. None has an HTTP route of its own beyond node-local reports.

The headings and the letters A, B and C are those of the project's `p2p-design-gate` skill, which
explains them. The **SDO/RWA test** asks what someone who wants to dominate could see, join or compel
if they held this record, and what would let many others carry it out for them. The letters stand for
social dominance orientation and right-wing authoritarianism, two terms from psychology.

### Entity: Setting declaration
- **Classification**: Notarized (A), as part of the component's release and not an entity of its own.
- **Head-plane cost**: 0 new heads. About 150 declarations inside a handful of component releases.
- **Address**: content-derived, dag-cbor. The component's channel declares which applies.
- **Stakes**: all four stages. Checking `protects` is floor-protected.
- **Source of truth**: the component's release on the DHT.
- **SDO/RWA test**: the worst holder sees which settings exist, which the source already shows.

### Entity: Elected value set
- **Classification**: Notarized (A), as the payload of a release.
- **Head-plane cost**: 0 new heads.
- **Address**: content-derived (section 3). Transport affinity `auto`; it is a few kilobytes.
- **Stakes**: all four. Parsing and range checks are floor-protected.
- **Source of truth**: the release on the DHT.
- **SDO/RWA test**: the worst holder sees a community's chosen values. Section 8 bounds what those
  can say about a person. A private community's channel must not be readable from outside it.

### Entity: Settings release
- **Classification**: Notarized (A), existing `Content` entry, existing `config-epr` kind.
- **Head-plane cost**: one head for each scope's channel: 1 to 3 at first, tens in a year. Hundreds
  of versions a year sit under those heads. Below the 500-item line; if every household ran a
  channel the count would follow households, and the design must be priced again before that.
- **Address**: content-derived. The applicable release is the channel's elected head, never the newest.
- **Stakes**: trial length may be priced by stage. Signature, author and range checks may not.
- **Source of truth**: DHT. Written by the existing content coordinator in `content_store`.
- **SDO/RWA test**: the worst holder is a root author who sends a harmful value to many. Bounded by
  the higher bar and the notice for protections, a device's own minimum, and the device's right to act
  alone. An urgent raise could be used to shut people out. It is bounded by its end date, the limit on urgent time, its being shown to everyone it covers, and the road
  to a correction. Section 9 says what those do not stop.

### Entity: Local choice
- **Classification**: Private (B), on the device's own chain (`RuntimeManifest.settings`).
- **Head-plane cost**: none. **Address**: content-derived record in a private chain.
- **Source of truth**: the device. It is carried to a new base release, and a program that can read it
  ships one release before any program that writes it.
- **SDO/RWA test**: never leaves the device except as the single yes or no of section 6.

### Entity: Values in force
- **Classification**: Ephemeral (C), rebuilt from the layers at every change.
- **Address**: a digest for comparing, never fetched.
- **SDO/RWA test**: the full view is for the device's steward only.

### Entity: Correction
- **Classification**: Private (B) as a working answer, kept by the people who made it, the devices that
  must apply it and the person it is about. Peers outside that group have no need to check it.
- **Head-plane cost**: none intended. **Address**: a composite of who made it, the person and the
  protection.
- **Stakes**: floor-protected. A wrong one lets harm in.
- **Source of truth**: not settled, and neither is how it travels (section 9). This entry is finished
  before any code is written for it.
- **SDO/RWA test**: the worst holder learns who was shut out and why, or collects corrections until the
  protection is hollow. So it never reaches the network's record, each one names a single person with
  its own finding and a second signer, and those covered see the count. Section 9 says what remains.

### Entity: Objection
- **Classification**: Private (B) within the community or network the change covers, as a working answer.
- **Head-plane cost**: none intended. **Address**: a composite of who objects and the release.
- **Source of truth**: not settled. It shares the correction's problem of reaching everyone covered, and
  is settled with it, before any code is written for it.
- **SDO/RWA test**: the worst holder learns who dissents. People are told that before they object, and an
  objection is shown only to those the change covers.

### Entity: Withdrawal
- **Classification**: Notarized (A), on an existing attestation kind; which kind is settled in its
  station.
- **Head-plane cost**: a few a year. **Stakes**: floor-protected as counter-evidence.
- **SDO/RWA test**: the worst holder withdraws a protection to weaken others. Withdrawal of a value
  falls to the next wider layer's value, or to the default if no wider layer has chosen. One that would
  lower the network's level needs the higher bar and the notice.

### Constraints found
- Whole-file replacement (section 1) and layers cannot both stand. Until Layers-resolved, one release
  suits only peers whose files are otherwise the same.
- `elohim-settings` allows itself one first-party dependency, and a test holds it there. Addresses
  are strings in that crate; sealing and checking live in `device-runtime`.
- `RuntimeManifest` must not hold the values in force, which would put a changing report in a chain of
  decisions.

## 11. Concern canon

The canon is the project's list of questions that every design like this one must answer. In the last
column, a name such as Layers-resolved is the station whose proof will settle the answer. The stations
file, `elohim/elohim-storage/.epr-meta/settings-change-by-election.stations.md`, says what each must
prove. `Existing` means that releases already work this way, `partial` that some of the answer is open,
and `unbound` that nothing holds it yet.

| Concern | Answer | State |
|---|---|---|
| C0 plane | declaration with code, election on the network, choice on the device | answered by design |
| C1 self-election | a builder cannot witness its own release; a canary takes only known authors | Known-author-only |
| C2 monotonic authority | nearest permitted layer wins; for a protection others rely on the strictest wins, and the network steps down only at the higher bar and after the notice; where the risk is only the owner's, the owner's choice wins | Layers-resolved, Step-down-costs-more |
| C3 liveness | a peer out of contact keeps its last value and reports its age | Doorway-reads |
| C4 honest absence | `never set`, `unreachable` and `passed over` are separate answers | In-force-reported |
| C5 evidence, not authority | witnesses inform an election and never perform one | existing |
| C6a bounded work | today's sweep reads eight channels each minute; settings add one or two for each peer | partial: the limit is not raised |
| C6b same effect twice | applying the release already in force does nothing | existing |
| C7 advertise and serve | a peer reports only a release it applied whole | Refusals-named |
| C8 observable decisions | each refusal and each layer choice names its reason | Refusals-named, Layers-resolved |
| C9 identity continuity | the signer is resolved through the author's lineage, as for other releases | existing; the doorway's check is Step-down-costs-more |
| C10 contract evolution | new meaning, new id; the reader is everywhere before the writer, for a new key, a sealed value set and manifest 2.1 | Roles-optional |
| C11 back-pressure | settings wait under the same pressure rules as other releases | existing |
| C12 consent | following is the device's act and no release can change it; an owner may take a risk that is only theirs | Follows-kept, Steward-sets-follows, Step-down-costs-more |
| C13 graduated authority | the bar, the notice and the longest urgent raise come from the declaration; who hears an objection is open | Step-down-costs-more; partial |
| C14 witnessed residual | withdrawal is not held until its station; section 9 says so | unbound |

## 12. What a person can do alone

With one device and nothing else reachable, a person can read every value in force with its reason,
change any setting their device may differ in, raise a protection, and lower one whose risk is only
theirs. An urgent raise made by others ends on its date. They cannot learn of a newer
election or a withdrawal until they reach a peer, and the report shows how old the last answer is. A
doorway is never needed for any of this.

## 13. What we chose against

- **A settings service beside the network.** It is the second history this work exists to end.
- **A signed settings record in `brit`.** The release is already that record. `brit` makes the value
  set and proposes it.
- **A value set that names its declaration.** Every declaration change would make every old set
  unusable, including the one a revert needs.
- **Merging two groups' values.** A merged value is one that nobody chose.
- **An emergency road for lowering a protection.** The same road would serve an attacker. A correction
  is meant to reach the person who is harmed while everyone else stays covered. For the network's own
  level that is not possible yet, and we accept that cost.
- **Letting a community openly go below the network's level in an emergency.** The manifesto says: "What
  no majority gets is an exemption from a limit that protects everyone else." We apply that to settings.
