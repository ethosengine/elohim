---
title: "Settings travel as elected releases: one way to turn something on, and back, that a community can account for"
id: settings-as-elected-releases-epic
status: Draft
class: protocol-canonical
context-tier: disclosed
steward: human:matthew
serves: [settings-change-by-election]
created: 2026-12-31
domain: D2
topic: [settings, feature-toggle, env-vars, release-channel, config-epr, latitude, brit, doorway]
graduation-trigger: >-
  Stations Alpha-flip and Two-households are accepted: a setting has gone on and back on both alpha
  doorways with no push between, and two households have run one release with different values, each
  able to say why.
cites:
  - "runtime-artifacts-elected-content | Runtime Artifacts as Elected Content | sha256:d0cc4156d432ab67 | path: genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md"
  - "what-every-app-inherits-placement-contract-design | What every app inherits | sha256:fe10f9dc966c2e9a | path: genesis/docs/superpowers/specs/2026-10-20-what-every-app-inherits-placement-contract-design.md"
  - "elohim-protocol-manifesto | The project's manifesto: where the four rules for protections come from | sha256:2340e502e2c1ad5a | path: genesis/docs/content/elohim-protocol/manifesto.md"
  - "constitution | The draft constitution: an override of a defence resolves slowly, and who declares an attack is open | sha256:969b36e084789d03 | path: genesis/docs/content/elohim-protocol/constitution.md"
  - genesis/data/timeline/backlog/upgrade-propagation-p2p-design-arc.md
  - genesis/data/timeline/backlog/manifest-config-archetype-cascade.md
---

# Settings travel as elected releases

> **Proposal, 2027-01-01.** What this proposes is not built. Where it describes what exists today, it
> says so. The steward has approved the plan of work, the rule that each setting declares who may
> differ, and the four rules for protections. The steward has not yet accepted this text as a whole.

## The person this is for

Someone looks after the machines a community depends on. They have built a new feature and want to try
it with real people using it. They need to turn it on, watch, and turn it off within minutes if it
goes wrong. The people who depend on those machines need to be able to ask what changed, who decided
and why, and to run something different where that is safe.

Most teams get the speed by keeping switches in a separate store beside the code. That works, and it
leaves two histories: one says what the code was, the other says how it was set, and nobody can say
with confidence which code ran with which settings last Tuesday.

This network has a road for software releases. A release is signed and has an address made from its
content. It is published on a channel, a named feed. The release a channel stands on now is called
its head, and each device that follows the channel takes up the head by itself. Before that it is a
candidate. A *canary*, a device that has agreed to try releases early, runs the candidate and signs a
*witness*, a record that it worked there. One witness is the usual number. Moving the head to an
earlier release is the way back. This epic puts settings on that road.

**A word about "elected".** Every device applies the same rule to the same signed records and so
settles on the same head. That is an election by rule. It is not a vote. Today the person who created
the channel moves its head, or someone they delegated, or the steward who founded the network. (A
steward is a person who answers for something. The steward of a device is the person it belongs to, and
this document mostly calls them its owner.) When
this document says a household or community chooses, it means the people who hold that community's
channel. Choosing a head by a community's own decision is later work.

## What we have today

Read from source at `58831b1a89` on 2026-12-31. Nothing was run for this epic.

- **The road carries code.** On a test household, the peers of a few people who live together, it has moved a peer's behaviour code and an app's
  files, forward and back. (A peer is the program on a person's own machine that holds their data and
  serves their apps.) One kind of release, called `config-epr` in the code, is
  built to carry settings. This document calls it a settings release.
- **Only the people named above can make a release the head.** Settings also need a canary to check
  who published a candidate, and only the device's own steward to change what it follows. Two stations
  prove those checks before any settings channel is used on alpha.
- **Nobody uses it for settings.** On alpha, our shared test network, seven people's peers follow
  release channels and none follows a settings channel. No test shows a release changing a live
  setting.
- **Going back is not safe for settings yet.** A settings release that does not mention the device's
  channels makes the device stop following all of them, so the release that would undo it never
  arrives. The backlog item `settings-release-path-gaps` lists this and three other reliability gaps, each
  with its place in the code.
- **The doorway cannot change while it runs.** A doorway is the public web address through which a
  peer's apps reach ordinary browsers. It will not follow a channel itself. It will ask the peer of
  the person who runs it. It reads about 129 settings, and each change is a deploy and a
  restart.
- **Authors have no tool for it.** `brit`, our version-control tool, signs records about code and has
  no notion of a setting. The app's flags are compiled in, with one build for each environment.

## What we want

1. **One road, and records that join.** A set of settings has an address, as code does. A device's own
   history lists each release it took up and each choice its owner made, by address. From that, the
   owner can say what ran last Tuesday, and why, without a second system.
2. **On and back are the same act.** Neither needs a build, a deploy or a restart. A device that is
   connected takes up a change within five minutes. Lowering a protection that others rely on is the
   exception, and is slow on purpose.
3. **Difference is allowed on purpose.** The person who writes a setting says who may differ and how
   far. A community, a household or a device's owner chooses inside that range and gives a reason.
4. **Nobody exempts themselves from a protection others rely on.** A *protection* is a setting that
   guards people, such as whether a device refuses a message whose signature it cannot confirm.
   Where other people bear the risk, no owner or community may go below the network's level. Where
   only the owner bears it, the owner decides. A *compatibility floor* is a rule two devices need in
   common to talk to each other, such as the message format, and it is not a setting at all.
5. **People can ask, and the answer fits who is asking.** A device's owner sees every value, who chose
   it and why. A member of a community sees the values that affect them there, with the reason.
   Someone outside sees which network release a device runs, and whether it differs at all.
6. **Switches end.** A temporary setting says at birth what will retire it.

**The rules in one place.** Suppose the network says ten, a household says twelve and james, who lives
there, says five. A household is one kind of community. Each of the three, network, community and owner,
is called a voice here.

- *An ordinary setting:* the nearest choice wins. The order is the device's owner, then one community
  they belong to, then the network, then the author's default. james's device uses five. An
  owner picks which one community decides for their whole machine, because one program has one value.
- *A protection others rely on:* the strictest choice wins, and its declaration says which direction is
  stricter. If higher were stricter here, james's device would use twelve. An owner or a community may
  raise it for themselves and take their own raise back. "Protections: four rules" below says how it is
  raised in a hurry, corrected and lowered.
- *A protection whose risk is only the owner's:* the owner's choice wins, in either direction. If the
  owner has not chosen, the strictest of the others applies.
- *Going back* moves one voice's choice to an earlier one. A choice made nearer the device stays. An
  owner who chose to run something keeps it until they change it.
- *Withdrawing* a harmful value stops the voice that chose it from ever bringing it back.
- *What a device follows:* the network's channels, for code and for settings, and a settings channel for
  one community. Leaving a community's settings channel changes nothing about code.
- *Reasons:* a release carries its author's reason, and a local choice carries its owner's. Going back
  records who did it and when. It has no place for a reason yet. The station
  Withdrawn-stays-withdrawn, listed under Lanes, will add one for every return, as well as for
  withdrawing.

The author declares whether a setting is a protection. A declaration that leaves the question out is
refused, and one that says "not a protection" needs a second person's review. Neither check is built
yet.

**Protections: four rules.** A protection is not a dial with one safe end. A device that turns away
every message it cannot confirm is safer from strangers, and it also turns away a friend whose key has
just broken. So a declaration says who is protected, who bears the cost when the protection is raised,
and who is at risk when it is lowered. If it does not say who is at risk, or that is disputed, the
answer is "others".

1. *Raising a protection for others can be fast.* Where the declaration allows it, the people who act
   for a community, or for the network, may raise one protection at once, without waiting for a
   witness. They record what they saw and why nothing narrower would do. The people it covers are told,
   and any of them may object. It ends on a date set when it is made. Extending it takes fresh evidence
   and the agreement of someone who had no part in it. The declaration limits how much of any period
   urgent raises may fill, so they cannot be strung together. A raise meant to last goes the ordinary
   way, with a witness.
2. *Correcting how a protection applies can be fast too.* When a protection harms someone it was not
   meant for, the people who set that level may correct it for that person, if someone who had no part
   in the request agrees. The level stays for everyone else, and they are told that an exception
   exists. A correction for everybody is a lowering under another name, and is refused. This will work
   for a community's own level. For the network's level we have no way to do it yet.
3. *Lowering a protection for everyone is slow, and has no emergency shortcut.* Only the network can
   lower its own level. It names the lower level, needs more witnesses than usual, and waits out a
   notice period in which people can object. An owner's own raise survives it. A community can take
   back a protection it added. It cannot take its members below the network's level, even openly and
   even in an emergency. Leaving the network's settings channel does not change that: a device keeps
   the last network level it knew.
4. *On your own machine, you decide where the risk is only yours.* You may always raise a protection
   there. You may lower one below the network's level only when its declaration says that nobody else
   is at risk.

**Where the rules come from.** On 2026-12-31 the steward ruled that each setting declares its own
range, that local choices win inside it, and that protections and compatibility floors never
differ. ("The steward" here is the person who answers for this project. This document calls the person
a device belongs to its owner.) They then said that protection "is a complex systems question" and asked
what matches the manifesto. On 2027-01-01 they accepted the four rules, which settle what "never
differ" means for protections. Compatibility floors still never differ.

The rules apply passages of the project's manifesto
(`genesis/docs/content/elohim-protocol/manifesto.md`) and of the draft constitution beside it
(`constitution.md`) to settings. Those texts do not
mention settings, and they are strictest about limits on which lives depend. Most settings are nowhere
near that.

- "What no majority gets is an exemption from a limit that protects everyone else." This is rule 3.
- "*You applied this to the wrong person* is a judgment they can make. *We vote to exempt ourselves* is
  precisely the judgment the limit exists to prevent." This separates rule 2 from rule 3.
- Someone defended against their will is owed the evidence, the reason nothing narrower would do, an
  end date, and independent review of any extension. This is rule 1, with two differences. The passage
  is about defending one person, and here it covers a whole community. It asks for reviewers at a
  higher layer, and rule 1 asks only for someone who was not involved, because no higher layer can
  review a setting yet.
- "You can understand a risk and choose to take it." This is rule 4.
- In the constitution's draft, an override of a defence "resolves slowly". This is rule 3 again.

**The epic is done** when every station below is accepted. Two sights sum it up: a setting has gone on
and back on both alpha doorways with nothing pushed in between, and two households have run one release
with different values, each able to say why. The first of these is worth having on its own, and comes
early.

## The flow of value

The table follows one setting from birth to retirement. The work of building it (who took which
station, who reviewed it) is recorded separately, in the project's own ledger of work, which the `epr flow` command keeps. That ledger
points to a release by its address and never copies the network's record of it.

| Step | Who acts | What it produces | Where it is recorded |
|---|---|---|---|
| Declare a setting | the author of the code that reads it | a declaration, shipped in that code's release | the component's release |
| Propose a value | an author, with `brit` | a signed set of values with an address, and the reason | brit's commit, then the staged release |
| Try it | a canary device | a witness: this release, on this code, worked here | an attestation on the release |
| Elect it | the channel's root author or their delegate | the channel's head | the network |
| Take it up | each device, by itself | the value in force | the device's own report |
| Differ | a device's owner, or a community | a recorded choice with a reason | the device's own private history, or the community's channel |
| Go back | the same people who may elect | an earlier release at the head again | the network |
| Retire it, if it was temporary | the author | the value the network settled on is written into the code, and the switch goes. Lasting settings, and the differences they allow, stay | the component's next release |

## Lanes

A *habit* is something this system is meant to do reliably, tied to a check. This epic has one:
`settings-change-by-election`. A *station* is a named piece of its work, with its own proof, that one
person or agent claims and another reviews. The stations file
(`elohim/elohim-storage/.epr-meta/settings-change-by-election.stations.md`) says what each must prove,
and the plan (`genesis/docs/superpowers/plans/2026-12-31-settings-as-elected-releases-plan.md`) gives
the order. The names in the last column are an index into those two files.

| When this lane is done | It delivers | Stations |
|---|---|---|
| A settings release does what it says or says why not, only comes from someone who may send it, and can always be undone | wants 1 and 2 | Mesh-flip, Follows-kept, Refusals-named, Known-author-only, Steward-sets-follows |
| A running doorway takes a setting, and every doorway setting is accounted for | want 2 | Doorway-reads, Alpha-flip, Doorway-registry |
| Each setting is declared, one rule picks the value in force, and a device can say which and why, in full to its owner, in part to a community's members, and as one yes or no to anyone else. A temporary setting past its end fails a check | wants 3, 5 and 6 | Setting-schemas, Layers-resolved, In-force-reported, Roles-optional |
| An author can write, compare and propose a value, and can tell a setting for building from one for running | want 1 | Brit-settings, Build-env-declared |
| Households and communities differ safely, protections hold, and a harmful value stays gone | wants 3 and 4 | Two-households, Step-down-costs-more, Withdrawn-stays-withdrawn, One-bundle-two-communities |
| Deploy files no longer hold values a release can carry | want 1 | Yaml-retired |

Two of these names need a word. *Roles-optional* lets a peer take up a settings release even when the
code it runs on the shared network has changed since the release was made. It also lets the peer apply a
release it already knew of while its connection to that network is down. *One-bundle-two-communities*
shows one version of an app serving two communities, each with its own settings.

One more station, Third-slot, is bookkeeping. The project lets only two habits be marked active at a
time, so attention is not spread thin. The steward ruled that this one may be the third.

## Where it lives

| Concern | Home |
|---|---|
| What a setting is, and which choice wins | `elohim/elohim-settings` (exists, and grows) |
| Schemas for a declaration and a value set | `elohim/sdk/schemas/v1/settings/` (new) |
| Sealing, checking, and the device's own choices | `elohim/eprfs/device-runtime` |
| Taking up a release | `elohim/elohim-storage/src/services/release_adoption/` |
| Writing and proposing a value | `elohim/brit` |
| The release manifest and which variables a build reads | `elohim/rakia` |
| The doorway taking a value from its steward's peer | `doorway/doorway-service/src/settings_follow.rs` (new) |
| An app's settings | the app's manifest, delivered with the page |
| Starting up, identity, endpoints, secret slots | deploy manifests, and only these |

## What this epic does not do

- It adds no channel system, no new kind of network record and no second history in `brit`.
- It does not let anyone opt out of current code. A device may differ in a value inside its range,
  never in whether it stays current. That keeps the position of the release design,
  `runtime-artifacts-elected-content`, section 4.
- It does not make into settings the ports a machine opens, how much is at stake on a network (a
  test network or a real one), or `DEV_MODE`. Those are facts about a place, declared with the place.
- It does not build the features waiting for it, such as a doorway checking its steward's signed
  statement of who may use it. Each registers its own setting when its code lands.

## Where the idea came from

The steward described, on 2026-12-31, the "trunk dev" practice from their working life: many small
releases, with switches held apart from the code. They asked for that agility with configuration
referenced by content address, so it is signed, repeatable and answerable to the covenant, the
recorded promises this project's work is done under. They
called it "a governable diversity enabling epic".

The rule that the author of a setting declares who may differ echoes a survey, made that same month, of
web tiles: small apps whose host decides what each may do. The survey says nothing about configuration.

## Open questions

1. **May a community keep an older value than the one the whole network uses?** The design
   `what-every-app-inherits-placement-contract-design` leaves this open (section 19,
   question 11). Working answer for ordinary settings: yes inside the declared range, and outside it
   only by openly leaving the network's settings channel for one of their own. For a protection others
   rely on the answer is no, by rule 3. The steward rules on it before One-bundle-two-communities is
   accepted.
2. **Who may change what a device follows?** Working answer: only the device's own steward. Station
   Steward-sets-follows proves it.
3. **Who decides that something is urgent, and who hears an objection?** The constitution's draft
   leaves open who declares an attack. The manifesto sends an appeal to a council of ordinary people
   drawn by lot, and no such council exists for settings. Working answer: the people who act for a
   community or the network decide that a raise is urgent, and the short end date limits a wrong call.
   An objection is recorded and shown beside the change. Nobody is yet bound to answer it. That is a
   gap, and Step-down-costs-more must not be accepted as though it were closed.
4. **What helps someone whom the network's own level harms?** A correction names a person, and we have no
   private way to carry one to every device. Lowering the level for everyone is slow. So today nothing
   helps them quickly. This is the cost of rule 3, and the reason to solve it. No station of this epic
   solves it: Step-down-costs-more covers a community's own level, and its report must say that the
   network's is still open.
5. **Who acts for the network today?** The person who created the settings channel, or their delegate.
   Rules 1 to 3 therefore rest on very few people until a community can choose a head by its own
   decision.
