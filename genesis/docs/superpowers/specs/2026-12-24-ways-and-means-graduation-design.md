---
title: "Ways and Means: how the lens graduates, and how to write your own"
id: ways-and-means-graduation-design
status: Draft
class: process-meta
date: 2026-12-24
steward: human:matthew
context-tier: disclosed
topic:
  - ways-and-means
  - graduation
  - viable-system-model
  - collaboration
serves: [way-reads-true]
graduation-trigger: >-
  A practitioner who took no part in this design writes a Way of their own from section 4, and it
  changes a question the authors had treated as settled.
cites: []
---

# Ways and Means: how the lens graduates, and how to write your own

The lens in `2026-12-24-ways-and-means-lens-design.md` is useful on one device. This document says what
would have to be true for it to become something more, who agrees at each step, and what a
practitioner receives. Step 1 is built. For step 2 a Way can be
signed, and nothing yet carries it to another device. Steps 3 to 6 are designed and not built.

## 1. Where the root is

The table below starts with one device because that is where a person can start today. It is not where
standing starts. **The root is the network: the stewards who tend it together afford a device, a key and a
Way whatever standing they have, and can restore it when any of them is lost.** A device's attestation is a
hard claim about itself and about nothing else.

Two things follow. A Way does not gather authority as it travels outward. At each step, people who already
hold standing extend some of it, and may withdraw it. And a Way signed on many devices by one person
has one voice behind it. What counts is distinct stewards, not distinct keys or devices: a device is
something a steward acts through, and it holds no trust of its own.

## 2. The steps

A step is earned by evidence from the one before it. No date and no count moves anything.

| Step | What crosses | Who consents | Evidence that it is ready |
|---|---|---|---|
| 1. One device reads | nothing | the person | they acted on a reading |
| 2. Their own devices | the signed Way | the person | the same records give the same reading on two devices, which adds a copy and no standing |
| 3. A collective takes it up | the Way, with standing | a Steward who did not write it | approved, or refused with reasons |
| 4. Another practitioner writes their own | their Way, naming ours as a source | them, on their terms | it changes a question we thought was fixed |
| 5. Two groups meet | an agreement naming both Ways, and a translation | both | the bridge is rewritten and the agreement survives |
| 6. Readings add up | named gaps, and totals that open to their parts | each group, each time | someone goes from a total down to its cause |

**The way back.** Each step can be undone by whoever consented to it. A withdrawal has to travel as far
as the thing did. Today a steward's withdrawal of a grant does not reach their other devices, so step 3
must not go beyond one device until it does.

**Step 5 uses what exists.** The agreement is the collaboration agreement of
`2026-05-23-multi-collective-collaboration-epr-design.md`, whose scope can hold text and addresses. The
translation says what each side's question becomes on the other side and what is lost. The bridge code
is disposable and the agreement is not: a bridge is proven when two implementations pass one test.

**Step 6 invents no arithmetic.** Limits already combine three ways: by the weakest part, by sum, and by
the worst-served member (`Composition` in `elohim/epr-rea/src/model.rs`). A total keeps the addresses it
was made from. What crosses is a group's own statement about itself, naming no member.

## 3. Why this layer, and not one above it

- **Scopes contain scopes.** An app sits in a household, a household in a street. The same fold runs at
  each, so nothing new is needed to go up.
- **The questions cover a viable system.** Purpose is its identity. Changing it is adaptation. What it
  needs and gives is allocation. How we know is audit. Who hears when it hurts is the pain channel.
  What it keeps doing is operations. Who takes part and how to leave are its boundary.
- **Civics, philosophies, practices, tools and runtimes** are either things being read or ways of
  reading. They are not floors of a building.
- **The Global Orchestra** (`global-orchestra.md`) is step 6 seen widely. It conducts nothing.
- **Under every Way is a floor** of safety and dignity which no Way can lower. A Way has no power to
  gate or permit, so it cannot try.

## 4. Writing your own Way

You need no permission. Copy no one's list until you have tried this.

1. **Name something real** you share with others: a meal, a garden, a repository.
2. **Recall a time it nearly failed.** What did nobody know? That is your first question.
3. **Ask what someone new should be able to find out** in five minutes, and what someone leaving needs.
4. **Keep it to about ten questions**, in words your people use. If a child could not ask it, rewrite it.
5. **For each, choose where an answer may come from**, using the names in the table below. If none fits,
   make up a name for the record you wish existed and put it in `from`. It will read `unread`, which is
   true, and `epr way check` lists it, so a slip of the pen shows up the same way.
6. **Say what is not yours to show.** Write `notOurs: "the reason"` in place of `from`. That is a complete
   answer.
7. **Say who you learned from** in `speaksFrom`, in plain words: a person, a book, a gathering. An empty list
   is fine. Do not write another people's tradition for them.
8. **Say why** in your own words, as ordinary text below the second `---`.
9. **Save it** as `<name>.way.md`. Run `epr way check <file>`, then `epr way show <folder> --way <file>` on something
   you know well.

If the reading tells you nothing you did not know, change the questions.

You need no permission to write one. For others to rely on it is theirs to give: someone who tends the
thing with you, and did not write the Way, says it stands.

Every field in the example below is required, except that `notOurs` may stand in place of `from`. `id` is a short
name of your choosing in lower case, with hyphens if you like; the file need not be named after it. `wayVersion` is
always 1. Any other field is refused.

`epr way check` also says whether this device keeps a signature over your text. None is normal. Signing records which
device wrote it, and gives it no more weight.

A minimal Way:

```yaml
---
wayVersion: 1
id: shared-garden
speaksFrom: ["Rosa, who kept the garden before us"]
questions:
  - { id: water, ask: "Who waters it, and when?", from: [habits] }
  - { id: away,  ask: "What happens when they are away?", from: [stations, corrections] }
  - { id: take,  ask: "What may I take?", from: [offer-terms, governance] }
---
We lost the beans in July because each of us thought someone else had watered them.
```

**Where answers may come from.** Each name is a kind of record people already keep. Give a question as many
as could help: all of them are read, and the answer is only as strong as its weakest line.

| Name | What it holds |
|---|---|
| `purpose`, `charter` | what the thing is for; what the group that keeps it says it stands for |
| `collective`, `steward` | the group it belongs to; the people who hold the trust and answer for it |
| `offers`, `needs`, `bundles` | what it gives others; what it cannot do without; the app a person opens |
| `habits`, `checks` | what it promises to keep doing; how each promise is tested |
| `gate`, `adoption` | what must pass before a change is let in; what this device has installed of it |
| `bounds`, `corrections` | limits it has set itself; what somebody has said is wrong |
| `governance`, `stations` | the rules for changing it; work named and still to do |
| `offer-terms`, `revocation`, `follow` | the terms of what it gives; what was withdrawn; what this device follows, and how to stop |
| `local-first` | what works with nobody else present. Nobody keeps this record yet |

`open` means the tool looked and nobody has answered. `unread` means it could not look: the record is out of
reach, or is a kind it does not know.

**Where a group without software keeps them.** Today, as short files in a shared folder that this tool can
read, which means somebody comfortable with a repository has to help. A choir with no such folder can write
and share a Way, and use it by asking the questions aloud. The tool will answer `open` to nearly all of them.

## 5. Three worked examples

**The landing process.** A shared path by which many sessions deliver changes. It promises a lot and
checks most of it. Its weak answer is leaving: a permission given to carry work can be withdrawn here,
and the other devices do not hear of it.

**Two strangers' software.** One person keeps recipes, another keeps a food-bank stock list. Neither will
adopt the other's format. Each reads their own side with their own Way. The agreement says what they
owe each other: today's surplus, in time to cook it. Their AI writes the bridge and rewrites it when either
side changes. The translation admits that "best before" on one side is only "received on" on the other.

**A shared meal.** For: six households eat together. Who: whoever comes, tended by this week's cook. Means:
food, one kitchen, two hours. Keeps: every Thursday; nut-free. Shown: people ate; nobody was ill. Hurts: tell the
cook, and the meal changes before anyone discusses it. Changes: whoever cooks may, except the nut rule. Leaves:
stop coming; take your pot. Alone: you can still cook. The nine questions of `common-life`, the Way this
repository starts from, hold. They are one list and not a required one. The meal does raise one
thing the software did not: some knowledge is known to one person only, and that is itself the risk.

The meal was also written down as real records and read with the tool. Purpose, promises and their checks
read as a person would say them. Two things did not fit. The invitation could not be recorded, because an
offer today can be made only to a software service (section 6). And until somebody is on record as holding
the trust, the tool cannot say whose table it is, which is true of the group and not a fault in the reading.

## 6. Missing nodes

Found while designing, in mintable form.

- chain: a thing's promises / between *declared* and *used alone* / missing node: a record of what works
  with nobody else present, and the test that showed it / current state: no record kind.
- chain: an invitation / between *a household offers a place* and *a neighbour takes it up* / missing node: an
  offer whose receiver is a person or a household / current state: `OfferDeclaration` accepts only
  `service:<name>` as receiver.
- chain: withdrawal / between *a steward withdraws a grant* and *every device stops honouring it* / missing
  node: the withdrawal crosses and each device acknowledges / current state: a device's own refusal crosses,
  a steward's withdrawal does not.
- chain: app release / between *a verdict on the source* and *the release a family runs* / missing node: the
  release names its build verdict / current state: the release records its source and has no field for the verdict.

## 7. Questions left open on purpose

- Does a Way deserve its own `EprKind`? When a reader must treat it differently from other content, or
  when step 4 has happened twice. Backlog: `ways-and-means-graduation`.
- How does a people prove a Way is theirs? Not by a registry of traditions.
- When two groups read one shared thing differently and must act, who hears it? Existing governance
  does. A Way does not decide.
