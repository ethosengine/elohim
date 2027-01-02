---
id: "backlog-hosted-app-coordinator-coverage-gaps"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Two paths still leave a hosted person's app on old coordinators: apps provisioned after a coordinator-only release, and release adoption's early exit"
slug: "hosted-app-coordinator-coverage-gaps"
written: "2026-10-04"
author: "session e065030b (hosted-app coordinator sweep), with read-only findings from the integrator session"
status: "open"
priority: "medium"
jobs: [elohim-edge, elohim-holochain]
cluster: "arch-dataplane-refactor-backlog"
relatedNodeIds:
  - "backlog-upgrade-propagation-p2p-design-arc"
  - "habit:dataplane-convergence"
tags: [upgrade, coordinator-hot-swap, hosted-apps, doorway, release-adoption]
---

The conductor-wide coordinator sweep (2026-10-04, `happ_manager::sync_coordinators_all_apps`)
covers every installed app on the bundle's DNA lineage from three places: the boot path, the
node-local route with `allApps=true` (driven by `scripts/ci/fleet-coordswap.sh --all-apps`), and
the release-adoption coordinator vehicle. Two gaps remain. Both are read from code, not observed.

## 1. A person provisioned after a coordinator-only release starts behind

The doorway holds no bundle. `HAPP_BUNDLE_PATH=/opt/holochain/elohim.happ`
(`genesis/orchestrator/manifests/doorway/alpha.yaml`) is handed to the conductor as a path
(`AppBundleSource::Path`, `doorway/doorway-service/src/conductor/typed_admin.rs`), and the
conductor reads that file from its own pod, where the `happ-fetcher` init container wrote it at
pod start. A coordinator-only release does not restart the pod (the conductor roll is keyed on the
DNA hash set and `happ.yaml`), so the file stays at the previous bundle and every app installed
afterwards takes the previous coordinators.

Today's catch-up is the next driver run: a newly provisioned app is one more app on the lineage
and is swept then. Between the two it runs old coordinators.

Options: the sync route persists the bundle it applied to the conductor's bundle path; or the
doorway triggers a single-app sweep (`appId=<new app>`) after install. Decide which side owns it
before writing either; the sweep's ownership rule is that storage owns coordinators for everything
on its conductor.

Probe: provision a hosted person on the household after an all-apps apply of a variant bundle,
then dry-run the route for that app id. `drifted: true` is this gap.

**Closed in code 2026-10-04 (storage side, unit-proven; not yet measured on a mesh).** Storage keeps
the last bundle it applied at `<storage_dir>/coordinators/last-applied.happ` and a standing pass
(`coordinator_standing::spawn`, default 300 s) makes one `list_apps` call and sweeps app ids it has
not read against that bundle, eight per pass, the node's own app first. Storage owns it; the doorway
is unchanged. The probe above still stands as the mesh receipt. Design:
`coordinator-acceptance-tightening-contract.md`.

## 2. Release adoption exits before it reaches hosted apps

`verify::already_runs_target` (`elohim/elohim-storage/src/services/release_adoption/verify.rs`)
compares the release target with one app's installed roles, and `watch.rs` exits on it. When the
node's own app is current the vehicle never runs, so its sweep of the other apps never runs either.
The vehicle's sweep only helps on the pass where the node's own app is itself behind.

Fix shape: `InstalledReality` carries every lineage-matching app on the conductor, and "already
runs target" means all of them do. Not urgent while the fleet does not deliver coordinators through
a followed channel.

## 3. Hosted apps whose cells the conductor does not hold

Fleet, 2026-10-04, DNA #1482 and #1483: `update_coordinators` answered `CellMissing` for 107 roles
across 32 hosted apps (james 1 app, gertrude 11, susan 7, eve 13), most with exactly three roles
missing. `list_apps` reports those cells as provisioned and the dry run reports them drifted, so
the sweep attempts them on every run and they stay drifted. Not investigated: whether the apps are
disabled or paused, or the roles were never instantiated.

Since `616768fb0` the rolling driver names them on the peer's row and goes on
(`updated-with-unhealed`, `COORDSWAP: UNHEALED`), so they no longer stop a roll. Two things remain:

- Storage should report an app or role the conductor is not running as a skip row, not as drift
  that an apply will fail on. Needs an edge roll.
- The driver's log has no per-app `applied` row, so whether a named app was swapped cannot be read
  from it; only the failures are named.

2027-01-01, alpha, DNA #1584: nine such roles on adam (three apps) and fifteen on matthew (five
apps), all `CellMissing`. By reading the conductor (`initialize_conductor`), it loads the code of
every enabled app before it opens its admin port, so this answer means the app is installed and not
enabled. A restart loads enabled apps only, so it does not help either: adam gave the same count
before and after two restarts. Why those apps are not enabled is still open.

The unhealed verdict also made every DNA build roll all seven conductors, because the hApp's roll
key then follows the bundle bytes. When roles without a cell are the only ones left, the driver now
exits 6, the verdict is `NO-CELL`, and the key follows the DNA set as after a clean swap. Any other
failure on a hosted app, and any peer not reached, still rolls.

Probe: `POST /admin/coordinators/sync?apply=false&allApps=true` on gertrude; any app in the
unhealed list above reporting `drifted: true` is this gap.

## Not gaps

- The node's own app: unchanged, still swept on the readiness path.
- An app on another DNA lineage: reported as skipped (`no_role_on_bundle_lineage`) or, for a
  mixed app, per role as `dnaHashMismatch`. It needs the migration path, which mints a new key.

## 4. The standing pass can put an older coordinator back

Household, 2026-12-23, on a test household with both bundles at hand. `POST /admin/coordinators/sync`
swapped james's content_store at 03:04:50; at 03:05:00 the standing pass swapped it back to the
bundle recorded before. `run_pass` (`coordinator_standing.rs`) chooses and loads its bundle before it
takes `sweep_lock`, and the single-app route takes no lock at all, so a pass that began before the
apply finishes after it with the older bundle. The driver's verify step saw the drift and stopped the
rollout. The next pass, five minutes later, measured against the newly recorded bundle and swapped
forward again, with no hand on it.

One case does not heal, by reading the code and not yet shown: a storage pod beside an external
conductor (alpha since the split) whose recorded bundle was never replaced, because the hot-swap
stopped at an earlier peer (`fleet-coordswap.sh` stops at the first failure and the CI leg only
warns). The conductor pod then boots on the new bundle, and 300 s after the storage pod starts its
standing pass applies the older recorded one. A peer in that state refuses every release that needs a
vote count (`threshold_unchecked`); it never passes one wrongly.

- Fix shape: take `sweep_lock` before choosing the bundle, and take it on the single-app route too.
- For the second case the recorded bundle needs an order (which one is newer), or the pass must not
  apply over a coordinator that another bundle put there after its own record.
- Until then: after a DNA change reaches alpha, read the `COORDSWAP:` verdict and compare each peer's
  installed content_store coordinator (`installedReality` on `GET /admin/adoption`) with the bundle,
  once more than five minutes after the last storage pod started. The repair is to run the hot-swap
  again; no restart.

Alpha, 2026-12-23, DNA #1576: the first case happened on the fleet. Adam took the new content_store
on 19 apps at 15:29:27 to 15:29:33 UTC; at 15:30:07 a pass that had waited swapped 8 back, its own
app first; the driver's verify step counted 11 drifted (those 8 and 3 hosted apps answering
`CellMissing`, gap 3) and stopped, so the other six peers were not reached. The 15:35:11 pass swapped
the 8 forward again. The DNA build was SUCCESS, because the hot-swap leg only warns.

**Answered in code 2026-12-23, unit-proven, not yet on a peer.** The pass takes its turn before it
chooses the bundle. The boot sweep, the single-app route and release adoption hold the same turn over
the own app's swap and its record. For the second case the pass never moves the own app: it reads it
again before any hosted swap, and swaps nothing while it differs from the recorded bundle, logging
`record out of step`. Hosted apps then wait for the next hot-swap. Until storage carrying this runs on
every peer, the check above still applies after each DNA change.

**A third path, seen 2026-12-23 (20:26Z and 20:31Z, on adam and matthew): a hosted app with no running cell.** The
sweep's `update_coordinators` answers `CellMissing` for it, so it stays on the old `content_store`. An account that was
closed or asleep and wakes runs the old coordinator until the next sweep. Next: count them, and decide whether waking
an account should apply the update first.

Counted 2026-12-24: the swaps of DNA 1577 and 1578 met the same 8 hosted accounts with no running cell, 3 on adam and 5 on
matthew, and the conductor restart of Edge 2022 did not change that. 1578 printed twice as many lines only because it
changed two coordinators.
