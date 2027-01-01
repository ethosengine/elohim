---
id: "backlog-settings-release-path-gaps"
kind: "backlog"
contentType: "backlog-item"
contentFormat: "markdown"
title: "Gaps in the settings release path, found by reading it before relying on it"
slug: "settings-release-path-gaps"
written: "2026-12-31"
author: "session a64a4e87 (settings-as-elected-releases epic)"
status: "open"
priority: "high"
jobs: [elohim-edge]
cluster: "arch-dataplane-refactor-backlog"
relatedNodeIds:
  - "backlog-upgrade-propagation-p2p-design-arc"
  - "backlog-manifest-config-archetype-cascade"
  - "habit:settings-change-by-election"
tags: [config-epr, release-channel, runtime-config, upgrade-propagation]
---

Read from source at `58831b1a89` on 2026-12-31. **Nothing was run**, on a household or on alpha, so
each row says what the code does and not what has been seen to happen. No peer follows a settings
channel today, so none of these is known to have harmed anyone.

| Row | Gap | Where | Station proposed |
|---|---|---|---|
| 1 | A settings release that omits `ELOHIM_RELEASE_CHANNELS` replaces the device's follow list with nothing. The device then follows no channel, so the release that would revert it cannot arrive. No test covers it. | `elohim/eprfs/device-runtime/src/manifest_store.rs`, `config_release` | `settings-change-by-election/Follows-kept` |
| 2 | An unknown key, a value that does not parse and a failed reload are still reported as `Applied`. | `release_adoption/apply.rs`, `ConfigEprVehicle` | `settings-change-by-election/Refusals-named` |
| 3 | The class in a channel's name does not limit the kind of release it may carry. | `release_adoption/apply.rs` | `settings-change-by-election/Refusals-named` |
| 4 | A peer whose conductor is down cannot take a settings release. It finds the channel's head through the conductor and keeps what it found in memory only. The manifest also binds a settings release to conductor roles, so once a peer's coordinator code changes it refuses to go back to a release made before. | `release_adoption/watch.rs`, `state.rs`, `verify.rs` | `settings-change-by-election/Roles-optional` |

Rows keep their numbers. Write an outcome in the row when its station is accepted.
