---
title: "Settings travel as elected releases: the order of work"
id: settings-as-elected-releases-plan
status: active
class: architecture
date: 2026-12-31
steward: human:matthew
author: "Claude (claude-opus-5-6), at the steward's direction of 2026-12-31"
serves: [settings-change-by-election]
tags: [settings, config-epr, release-channel, doorway, brit, latitude]
cites:
  - "settings-as-elected-releases-epic | Settings travel as elected releases: one way to turn something on, and back, that a community can account for | sha256:c483358f12bb4128 | path: genesis/docs/superpowers/specs/2026-12-31-settings-as-elected-releases-epic-design.md"
  - "setting-declaration-and-latitude-design | What a setting declares, how a value is chosen, and who may differ | sha256:7d18298b55c52bfd | path: genesis/docs/superpowers/specs/2026-12-31-setting-declaration-and-latitude-design.md"
  - "runtime-artifacts-elected-content | Runtime Artifacts as Elected Content | sha256:d0cc4156d432ab67 | path: genesis/docs/superpowers/specs/2026-09-01-runtime-artifacts-elected-content-design.md"
  - genesis/data/timeline/backlog/upgrade-propagation-p2p-design-arc.md
  - genesis/data/timeline/backlog/manifest-config-archetype-cascade.md
  - genesis/data/timeline/backlog/settings-release-path-gaps.md
---

# Settings travel as elected releases: the order of work

> **Proposal, 2027-01-01.** What this proposes is not built. Where it describes what exists today, it
> says so. The steward has approved the plan of work, the rule that each setting declares who may
> differ, and the four rules for protections. The steward has not yet accepted this text as a whole.

The epic says why and for whom. The design says what a setting declares and who may differ. This plan
says what to do first, who can work at the same time, and how each piece is shown to work.

## Finish line

A setting goes on and back on both alpha doorways with no push and no restart in between, and two
households run one release with different values that each can explain. Slices 1 and 3 end in those
two proofs.

## How the work is tracked

| Question | Where to look |
|---|---|
| What work exists, and what must each piece prove? | `elohim/elohim-storage/.epr-meta/settings-change-by-election.stations.md` |
| Who holds it, and is it accepted? | `epr flow context elohim/elohim-storage/.epr-meta/settings-change-by-election.habit.md` |
| What will a person experience? | the stories `settings-elected-release.feature` and `settings-declared-latitude.feature` in `genesis/a2o/features/delivery/` |
| What problem or ask does it answer? | the backlog items in the table near the end |

A **station** is a named piece of work with its own proof. One seat claims it and another reviews it.
The lines below only refer to the stations file. A seat that takes a station writes its brief then,
because writing a `task-*-brief.md` records a claim.

## Slice 1: on and back, with no release of code

The proof comes before the platform. This slice uses the release kind that exists, repairs it, and
shows it on the household and on alpha.

- [ ] **Mesh-flip** — a household elects a changed setting and then reverts it, and no program restarts (serves settings-change-by-election)

  *Files:* `genesis/a2o/steps/delivery/settings-elected.steps.ts` (new), reusing
  `genesis/a2o/scripts/release-ceremony.ts` and the packaging in `epr-release-package.ts`.
  *Setting:* `ELOHIM_RELEASE_RETENTION_DEPTH`, ten to twelve and back. It is live today, and raising it
  loses nothing.
  *Watch for:* a release replaces the whole settings file, and until Follows-kept it also replaces
  the follow list. The release must therefore name the list, and one list goes to all three peers. A
  list that makes james a canary makes everyone one. So this station proves only the story's first
  scenario, where every peer is a canary. The scenarios with one canary come with Follows-kept.
  *Also:* all three peers must run the same coordinator code, because the release is checked against
  it. See whether a release may leave that list empty; it was not refused in the code we read.

- [ ] **Follows-kept** — a settings release leaves the channels a device follows exactly as they were (serves settings-change-by-election)

  *Files:* `elohim/eprfs/device-runtime/src/manifest_store.rs` (`config_release`), test in
  `elohim/eprfs/device-runtime/tests/manifest_store.rs`.
  *Rule:* omitting the list keeps the follows; naming it is refused. The file seeded at deploy still
  may name it, because that is the device being set up and not a release. Change Mesh-flip's release
  in the same commit.
  *Tests that expect today's behaviour:* two in `device-runtime/tests/manifest_store.rs` and one in
  `release_adoption/watch/settled_rest.rs` apply a release that names the list. They change with the rule.

- [ ] **Refusals-named** — a settings release that would do nothing, or only part of what it says, is refused with the reason (serves settings-change-by-election)

  *Files:* `elohim/elohim-storage/src/services/release_adoption/apply.rs` (`ConfigEprVehicle` and the
  choice of vehicle by class), `watch/settled_rest.rs` for tests, `elohim/elohim-settings` for the
  registry. Register `DOORWAY_HOP_METRICS` as a key another program reads, or alpha would refuse it.
  *Reverses:* the comment and behaviour in `apply.rs` that carry unknown keys on purpose. The design's
  section 4 gives the reason and the order it imposes. `settled_rest.rs` applies a release with an
  unknown key and expects success; that test changes too.
  *Class check:* only `config-epr` on a `config` channel, both ways. Do not extend it to other kinds.
  *Also in this landing:* the text on `ELOHIM_RELEASE_CHANNELS` still says `observe` is the only legal
  mode. `canary` and `apply` are legal too. Correcting it alone would cost a full storage gate.

- [ ] **Known-author-only** — a canary checks who published a settings release before it tries it, and each device holds its own minimum number of witnesses (serves settings-change-by-election)

  Decided on the peer, which needs no zome change. The minimum is one witness, fixed in the
  program for now. It must not refuse a return to a
  release that has its witness, and must refuse a return to one that never had any.
  *Leaves open:* who may stage, for every kind of release (design, section 9).

- [ ] **Steward-sets-follows** — only the device's own steward can change what the device follows (serves settings-change-by-election)

  First list what changes the follows now (household scripts, stories, pipeline), so that each keeps
  working.

- [ ] **Doorway-reads** — a running doorway takes a setting from the peer of its own steward (serves settings-change-by-election)

  *Files:* `doorway/doorway-service/src/settings_follow.rs` (new, shaped like
  `render/bundle_heads.rs`) and its module line, one line in `main.rs`, and `metrics.rs`.
  *Watch for:* the timing tier is fixed at start on purpose, so one count never mixes two meanings. A
  tier that can move breaks that. The proof compares counts inside a window, and the doorway must
  report which tier it is at and when that last changed.
  *Limit:* until Step-down-costs-more, the doorway refuses any setting that protects something.

- [ ] **Third-slot** — the register allows three active habits and this one is the third (serves settings-change-by-election)

  The steward ruled this on 2026-12-31. *Files that state the number:*
  `.claude/scripts/_lib/epr_habits.py` and its test, `.claude/scripts/habits-status.py`,
  `.epr-meta/habits-covenant.md`, `elohim/eprfs/epr-cli/src/flow/{project,stocks}.rs`,
  `elohim/eprfs/epr-cli/tests/flow_edges.rs`, `.claude/epr-meta/policies.yaml`, and the packages behind
  the root guide and the `elohim-epr-metafile` and `valueflow-authoring` skills. Edit packages, then
  re-project.

- [ ] **Alpha-flip** — both alpha doorways turn hop timing up and back with no push and no restart (serves settings-change-by-election)

  *Files:* follow entries for matthew and adam under `runtimeManifest.follows` in
  `genesis/orchestrator/data/deployments.json`, then re-render (`runtimeConfig` is generated from it),
  with the render test. One landing carrying `[edge:roll]` installs everything. After it, nothing is pushed
  for a flip.
  *Check before building on it:* that a changed follow entry reaches a peer that already keeps its own
  history. The reviewer could not establish it from the code. If it does not, each peer's
  steward changes it there.
  *First reading:* both peers report the same coordinator code, or one release cannot suit both. Then
  find each doorway's tier before the flip. It is worked out from the processors the
  doorway is allowed, so it may be `off`, `basic` or `full` today, and no deploy file sets it. If a
  doorway already reads `full`, flip it to `basic` and back instead.
  *Judge by* the count for the `resolve` hop, which only the `full` tier records. The `serve` hop is
  recorded at `basic` too, so it would prove nothing. Ordinary page views may never reach `resolve`; the
  one path found is `GET /api/v1/cache/{type}/{id}`. Send the same requests before, during and after.
  *Watch for:* compare the settings files of the two peers first. If they differ in anything besides
  what they follow, give each its own channel. One whole-file release would erase the difference.
  *Also in this landing:* the comment in `_edgenode-consolidated.template.yaml` that says an edited
  ConfigMap reaches a running peer. It does not, and correcting it alone could select an Edge build.
  *Needs the steward's word:* the roll restarts alpha's peers and doorways.

**Working at the same time, landing once.** A change to the source of storage or of the doorway selects
an Edge build, and the push is refused unless it carries `[edge:roll]`. So work in parallel on branches,
and land everything that touches those two trees together, as the one landing Alpha-flip describes.

| Device | Takes | When it lands |
|---|---|---|
| one | Mesh-flip, then the household runs for the rest | Mesh-flip lands by itself. It touches only the stories |
| two | Follows-kept, Refusals-named, Known-author-only, Steward-sets-follows, and all of Third-slot | in the one landing |
| three | Doorway-reads | in the one landing |

Two hand-overs join them. Once Mesh-flip has landed, its steps file passes to device two, whose
Follows-kept changes what the release contains. Device three works against this entry, which
Refusals-named adds to the `textSettings` list of `GET /admin/runtime-config`:

```json
{ "name": "DOORWAY_HOP_METRICS", "value": "full", "readBy": "doorway" }
```

Both sides keep the entry as a shared test fixture, because the two programs share no code that would
catch a mismatch. The field names are ours to settle in Refusals-named, and the fixture is what holds.

Gates: run what `just gate changed` selects, not a list from here. For a2o the project is `genesis-a2o`.
The storage gate's recorded median is 202 minutes, so a second landing would pay that twice. Another
session has uncommitted doorway edits in `server/http.rs` and `auth/`; device three stays out of both
and agrees the landing order first.

## Slice 2: settings are declared

- [ ] **Setting-schemas** — the declaration of a setting and the set of values a release carries each have a schema, and equal value sets have equal addresses (serves settings-change-by-election)

  *Files:* `elohim/sdk/schemas/v1/settings/` (new), `elohim/elohim-settings` (grow `SettingSpec`),
  sealing in `elohim/eprfs/device-runtime`. Add the schemas to the sources the storage pipeline
  watches. This station frees most of what follows, so take it first.

- [ ] **Layers-resolved** — one function decides the value in force from the default, the network, one chosen group and the device (serves settings-change-by-election)

  *Files:* `elohim/elohim-settings` for the pure function; `apply.rs` to read a sealed value set beside
  today's text; `RuntimeManifest.settings` in `elohim/ark/core/src/manifest.rs`, with
  `runtime-manifest.schema.json`, for the device's choice. The program that reads that field ships
  one release before any that writes it.

- [ ] **In-force-reported** — a running program says which value is in force, who chose it and why, and tells outsiders only which network release it runs (serves settings-change-by-election)

  *Files:* `elohim/elohim-storage/src/runtime_passport.rs`, `GET /admin/runtime-config`, and the
  doorway's version report.

- [ ] **Roles-optional** — a settings release does not depend on which coordinator code a peer runs, or on its conductor being up at that moment (serves settings-change-by-election)

  *Order:* `elohim/rakia`'s `release-manifest.schema.json`, its release and pin, a reader of 2.0 and
  2.1 in `release_adoption/verify.rs`, that reader on every peer, and then the first 2.1 release.
  `watch.rs` and `state.rs` change as well: the head a peer resolved must be saved, because today it is
  kept in memory only. An
  older peer refuses 2.1 outright. It also ignores `requires` without saying so, so no release may
  rely on `requires` before this lands.

- [ ] **Brit-settings** — brit writes, checks, compares and seals a value set, and publishes it at the staging tier (serves settings-change-by-election)

  *Files:* the brit repository only, until its pin moves here. *Verbs:* `brit settings new`,
  `check`, `diff`, `seal`, `propose`. The seat that takes it first writes brit's own spec at
  `elohim/brit/docs/specs/`, because brit's habits and gates are its own. *Limit:* it can propose and
  never promote.

- [ ] **Build-env-declared** — every environment variable a build reads is declared by the step that reads it (serves settings-change-by-election)

  *Files:* rakia's step inputs (`stepInputs` has no field for variables today), then the
  `build-manifest.json` files. It waits on nothing here. Changing step inputs re-keys gates, so land
  it with other changes that do.

- [ ] **Doorway-registry** — every doorway setting is declared as live, read at start, a secret slot or part of starting up (serves settings-change-by-election)

## Slice 3: difference is governed

- [ ] **Two-households** — two households run the same release with different values, inside one declared range, and each can see why (serves settings-change-by-election)

  *First real case:* `max_storage_pct` in `peer-policy.toml`, where a household already says how much
  of its disk it offers.

- [ ] **Step-down-costs-more** — a protection is raised quickly, corrected for one person, and lowered for everyone only slowly; an owner may take a risk that is only theirs (serves settings-change-by-election)

  This adds the doorway's check of who signed, which lets the first protection reach the doorway.

  *First step:* settle how a correction and an objection travel inside a community, and finish their
  entries in the design's section 10, before any code. Then the urgent raise, the notice on lowering,
  the correction and the owner's own risk. If that is more than one seat can prove at once, split the
  station by rule. A correction of the network's own level is not part of it: the design's section 9
  says it has no carrier.

- [ ] **Withdrawn-stays-withdrawn** — a value that was withdrawn cannot come back through a revert (serves settings-change-by-election)

- [ ] **One-bundle-two-communities** — one build of an app runs with two communities' settings, and a member can see both the value and the reason (serves settings-change-by-election)

  Extends `space-scoped-channel.feature` and delivers through the `ChromeContext` island. The steward
  first rules on the epic's open question 1.

## Slice 4: one home is left

- [ ] **Yaml-retired** — no deploy manifest or pipeline substitution holds a value that a release can carry (serves settings-change-by-election)

  *Files:* `genesis/orchestrator/manifests/doorway/`, the substitutions in
  `elohim/holochain/Jenkinsfile`, `genesis/orchestrator/environments/`. The switches of the developer
  gates (`GATE_*`) are read before any peer is running, so they stay in their policy file. They
  should still gain a declaration; that is a later proposal and not a station.

## What waits on other habits

| Needs | From | What releases the wait |
|---|---|---|
| Changing who may stage, on the network and not only on the peer | `runtime-upgrade-propagation`, and the notary's own work | not needed for any station here |
| The steward's signed statement on the doorway | the doorway-naming work | it registers its own setting, with steps, when its code lands |
| A community electing its own head | later release work | nothing here depends on it, and no document here claims it |

## Backlog this answers

`epr flow station` has no `satisfy` verb in the installed release, so these links are proposals.

| Backlog item | Station | What remains |
|---|---|---|
| `settings-release-path-gaps`, each row | named in its row | |
| `manifest-config-archetype-cascade` | Layers-resolved, Yaml-retired | the whole item |
| `runtime-config-fleet-mount-subpath-never-propagates` | Alpha-flip | true for peers without a device manifest; the others now have a file they can write |
| `fleet-per-human-runtime-config-follow-channels` | Alpha-flip | built; following a settings channel is not |
| `upgrade-propagation-p2p-design-arc` | the epic | this is its settings branch |

## Risks

- **A bad value reaches every peer at once.** The canary, the peer's own minimum of witnesses and a
  tested way back answer this. That is why Follows-kept lands before anything elects a setting on
  alpha.
- **The proof passes on something trivial.** Hop timing changes nothing a visitor sees. It shows the
  road works, and it does not show that a protection can be trusted to it. Step-down-costs-more does.
- **Two ways live side by side.** From Slice 2 until Yaml-retired a value may have two homes. The
  report names the layer that won, and the census in Yaml-retired counts what is left.
- **The names multiply.** Every temporary setting has a condition that ends it, and passing that
  condition fails a gate.

## Verification

Each station carries its own. For the whole:

1. All of `just test mesh features/delivery/settings-elected-release.feature`, under a verify lease.
2. The alpha receipt of Alpha-flip.
3. `just test mesh features/delivery/settings-declared-latitude.feature`.

The habit leaves `unwired` when Mesh-flip gives it a check that runs. It turns green on 1 and 2.
