---
epr-stations-version: 1
habit: settings-change-by-election
version: 22
---

- **Mesh-flip** — a household elects a changed setting and then reverts it, and no program restarts

  Verify: the first scenario of features/delivery/settings-elected-release.feature passes on a household, with every peer a canary: each reports the new value and the release it came from, then the old value and the earlier release, with the same conductor and storage process ids throughout. The release names the follow list, so this needs no code change.

- **Follows-kept** — a settings release leaves the channels a device follows exactly as they were

  After: Mesh-flip

  Verify: device-runtime tests, written failing first: a release that omits ELOHIM_RELEASE_CHANNELS, one that empties it and one that adds a channel each leave the follow set unchanged, and the later revert still arrives. Then the scenarios marked with this station pass on a household where only james's peer is a canary.

- **Refusals-named** — a settings release that would do nothing, or only part of what it says, is refused with the reason

  Verify: tests for an unknown key, a value that does not parse, a failed reload and a release whose class does not match its channel: each is refused by name, the earlier settings stay in force, and none reads as applied.

- **Known-author-only** — a canary checks who published a settings release before it tries it, and each device holds its own minimum number of witnesses

  Verify: on a household, a canary refuses, with the reason, a settings release from an author the channel would not accept, and a peer refuses one with fewer witnesses than its own minimum.

- **Steward-sets-follows** — only the device's own steward can change what the device follows

  Verify: a change to the follows made by the device's own steward is accepted and any other is refused; the household harness and the fleet's own callers still work.

- **Third-slot** — the register allows three active habits and this one is the third

  Verify: the fence reads three in every place that states it, its tests pass, habits-project.py --check is clean, and a fourth active habit is refused.

- **Doorway-reads** — a running doorway takes a setting from the peer of its own steward

  After: Refusals-named

  Verify: doorway tests: a changed value is taken up without a restart, the value is read from the agreed entry in GET /admin/runtime-config, an unreachable peer leaves the last value in force and its age reported, a setting that protects something is refused, and the environment variable set to off still wins.

- **Alpha-flip** — both alpha doorways turn hop timing up and back with no push and no restart

  After: Mesh-flip, Follows-kept, Refusals-named, Known-author-only, Steward-sets-follows, Doorway-reads

  Verify: each doorway's tier is read first; the same requests that pass through the resolve hop are sent before, during and after; its count, which only the full tier records, climbs after the election and stops after the revert, on both doorways, with process start times unchanged and no commit pushed between the two. The receipt names both releases.

- **Setting-schemas** — the declaration of a setting and the set of values a release carries each have a schema, and equal value sets have equal addresses

  Verify: schema tests; two devices seal the same values and get the same record CID; a declaration that omits protects is refused, and so are a protection without a notice, one the device may not raise and one whose risk is the owner's without a reviewer its author did not choose; a protection that does not say who is at risk reads as others, and one without an urgent limit allows no urgent raise; a value that looks like a secret is refused, and a named slot is accepted; a temporary setting past its retire-when fails its gate and no program stops.

- **Layers-resolved** — one function decides the value in force from the default, the network, one chosen group and the device

  After: Setting-schemas

  Verify: a peer reads a sealed value set as well as today's text file, and this reader is on every peer before the first such release. Table tests cover every combination of layers, including two layers that raise a protection others rely on (the strictest wins), a protection whose risk is only the owner's (the owner's choice wins, up or down), an urgent raise before and after its end date with no peer reachable, a value outside the range, a second group for a process setting and a layer that may not differ; each answer names its layer and reason. The device's own chain lists each release taken up and each choice by address, and an earlier state is rebuilt from it.

- **In-force-reported** — a running program says which value is in force, who chose it and why, and tells outsiders only which network release it runs

  After: Layers-resolved

  Verify: the steward's view lists every live setting with its layer, release and reason; the public view of the same peer carries the network release and one yes or no about local differences, and a test proves nothing else appears.

- **Roles-optional** — a settings release does not depend on which coordinator code a peer runs, or on its conductor being up at that moment

  After: Setting-schemas

  Verify: a peer that reads release manifests 2.0 and 2.1 is on every fleet peer before the first 2.1 release. A settings release is no longer refused because coordinator code has changed since it was made. A household peer with its conductor stopped applies a head it had resolved and saved before the stop, and reports a newer one as not yet resolved.

- **Brit-settings** — brit writes, checks, compares and seals a value set, and publishes it at the staging tier

  After: Setting-schemas, Layers-resolved

  Verify: from a clean checkout: author a change, see it compared with what is elected, seal it, publish it as staging and see a canary take it. brit signs no second record of the release and keeps no history of its own.

- **Build-env-declared** — every environment variable a build reads is declared by the step that reads it

  Verify: rakia step inputs name them; changing a declared variable changes the step's key, changing an undeclared one is reported, and one list tells build-time settings from run-time settings.

- **Doorway-registry** — every doorway setting is declared as live, read at start, a secret slot or part of starting up

  After: Setting-schemas, Doorway-reads

  Verify: a count of environment names the doorway reads equals the count declared, checked in the doorway gate; network exposure and DEV_MODE are not settings.

- **Two-households** — two households run the same release with different values, inside one declared range, and each can see why

  After: Layers-resolved, In-force-reported

  Verify: settings-declared-latitude.feature on a household: a device's choice inside the range is kept across a later network change, one outside it is refused with the range, and each peer names the layer and reason.

- **Step-down-costs-more** — a protection is raised quickly, corrected for one person, and lowered for everyone only slowly; an owner may take a risk that is only theirs

  After: Layers-resolved, Roles-optional

  Verify: one test for each of the epic's four rules, on peer and doorway. Raising for others: an urgent raise takes effect without a witness, is shown to everyone it covers with its evidence, reason and end date, and ends by itself, leaving the lasting values, also on a device that first saw it during the raise or after its end; one that changes anything else, lowers a level or passes the declared limit is refused, and so is more urgent time from any layer without fresh evidence and an uninvolved signer; everyone covered can read an objection. Correcting: a correction eases a community's own level for one person, the level stays for everyone else, they see the count without the name, one that names a group or lacks a second signer is refused, and nothing outside the community shows it except to the person it is about; a person turned away is told so and told how to ask. Lowering: a release, or a return to an earlier release, that would lower the network's level is refused without the higher bar, takes effect only after the notice, and has no urgent form; a network release that omits the protection is always refused; a community can take back its own raise, and cannot go below the network's level by election, omission or leaving the network's channel. Your own machine: an owner's raise survives a lowering; a device that raises one step offline is reminded at its review time; an owner goes below the network's level only where the declaration says the risk is theirs. A declaration that weakens a protection fails its gate without a second reviewer. The report says that objections are recorded and that nobody is yet bound to answer them, and that a correction of the network's own level has no carrier.

- **Withdrawn-stays-withdrawn** — a value that was withdrawn cannot come back through a revert

  After: Layers-resolved, Step-down-costs-more

  Verify: withdraw a value, revert to a release that carried it: each layer passes over it, names the withdrawal, and falls to the next wider layer's value, or the default; a withdrawal that would lower the network's level needs the higher bar and the notice; a peer that was offline learns this when it returns.

- **One-bundle-two-communities** — one build of an app runs with two communities' settings, and a member can see both the value and the reason

  After: Layers-resolved, In-force-reported

  Verify: one app CID and two value-set CIDs served by the same peers; opening the app in each community shows that community's value; a setting naming one person is refused.

- **Yaml-retired** — no deploy manifest or pipeline substitution holds a value that a release can carry

  After: Doorway-registry, In-force-reported

  Verify: a census of homes per setting reads one for every live setting; manifests keep only what is needed to start, identity, endpoints and secret slots. The census is recorded before and after.
