---
id: cd-read-selects-landing-replay
---
# Declared reads across 30 dev landings

The ordinary selection, omitted mode, explicit off and shadow agreed on all 30 landings and the separate historical incident. Add preserved every ordinary gate. The old shadow proposed 12 additions across the 30 landings. Four run a reader of the changed path (33.3%). Add selected three and all three run that reader (100%). The remaining true candidate is the eprfs integration test that imports a reader with a Rust path attribute on landing 20. Its call chain crosses files and remains outside this selector. Manual review classified every candidate in this sample.

Using the ThinkPad gate-cycle union's per-project p90, the old proposals would cost 5,606 extra gate-seconds, versus 2,952 for add. The execution estimate counts a project once per landing. It precedes reuse, deferral and parallel scheduling. The selector CLI itself took a median 1.044 seconds in omitted mode, 1.038 off, 1.453 shadow and 1.443 add. These are elapsed single-invocation readings on this host.

Shem supplied consecutive endpoints from its dev settlement log, peer note 6120. Every base is a verified ancestor of its head. Landing 8 reaches the settled base through the second parent of merge 185161daa. The path list is the actual endpoint diff for each push. The three attested submodules were checked out at the historical superproject pins. Both selectors used the same historical working tree, manifest registry and unfiltered path list. The pre-change selector came from dd16f2e33e.

| Landing | Base → head | Commits | Ordinary gates | Old true / classified | Added true / classified | Extra seconds in add |
| ---: | --- | ---: | ---: | ---: | ---: | ---: |
| 1 | `1351b11943..9d0cce5485` | 2 | 4 | — (0 candidates) | — (0 candidates) | 0 |
| 2 | `9d0cce5485..da7af436e6` | 1 | 3 | — (0 candidates) | — (0 candidates) | 0 |
| 3 | `da7af436e6..9cbd70f4f4` | 4 | 8 | — (0 candidates) | — (0 candidates) | 0 |
| 4 | `9cbd70f4f4..df51dd201d` | 1 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 5 | `df51dd201d..985011b0f1` | 3 | 11 | — (0 candidates) | — (0 candidates) | 0 |
| 6 | `985011b0f1..077e8500a5` | 1 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 7 | `077e8500a5..e2b9b424f9` | 71 | 13 | — (0 candidates) | — (0 candidates) | 0 |
| 8 | `e2b9b424f9..3b264fe147` | 13 | 10 | — (0 candidates) | — (0 candidates) | 0 |
| 9 | `3b264fe147..c85ae6354d` | 3 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 10 | `c85ae6354d..7cda2f1346` | 1 | 0 | — (0 candidates) | — (0 candidates) | 0 |
| 11 | `7cda2f1346..080b7a84de` | 1 | 1 | 1/1 | 1/1 | 238 |
| 12 | `080b7a84de..bbedd502b4` | 1 | 5 | 1/4 | 1/1 | 1,357 |
| 13 | `bbedd502b4..01275ab841` | 19 | 12 | — (0 candidates) | — (0 candidates) | 0 |
| 14 | `01275ab841..d79f0b7534` | 1 | 8 | — (0 candidates) | — (0 candidates) | 0 |
| 15 | `d79f0b7534..b5d0d6f7ce` | 7 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 16 | `b5d0d6f7ce..1eb3416302` | 3 | 4 | — (0 candidates) | — (0 candidates) | 0 |
| 17 | `1eb3416302..b8a74b1ab1` | 5 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 18 | `b8a74b1ab1..e8d5e3dab0` | 4 | 3 | — (0 candidates) | — (0 candidates) | 0 |
| 19 | `e8d5e3dab0..3897ee1376` | 18 | 29 | — (0 candidates) | — (0 candidates) | 0 |
| 20 | `3897ee1376..ef5d6f4a09` | 20 | 11 | 1/3 | — (0 candidates) | 0 |
| 21 | `ef5d6f4a09..afa23ad7ca` | 7 | 5 | — (0 candidates) | — (0 candidates) | 0 |
| 22 | `afa23ad7ca..a599c680e1` | 2 | 4 | — (0 candidates) | — (0 candidates) | 0 |
| 23 | `a599c680e1..6885cc5add` | 16 | 10 | — (0 candidates) | — (0 candidates) | 0 |
| 24 | `6885cc5add..6026299ac6` | 2 | 5 | 1/4 | 1/1 | 1,357 |
| 25 | `6026299ac6..900a4baeec` | 1 | 8 | — (0 candidates) | — (0 candidates) | 0 |
| 26 | `900a4baeec..c0d0b51b81` | 2 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 27 | `c0d0b51b81..518e533250` | 12 | 11 | — (0 candidates) | — (0 candidates) | 0 |
| 28 | `518e533250..3e09f99938` | 2 | 1 | — (0 candidates) | — (0 candidates) | 0 |
| 29 | `3e09f99938..aba8dd0cda` | 21 | 11 | — (0 candidates) | — (0 candidates) | 0 |
| 30 | `aba8dd0cda..dd16f2e33e` | 2 | 1 | — (0 candidates) | — (0 candidates) | 0 |

### Separate historical incident

The policies.yaml range `b8f60c283b..cecab9d08a` retained its six ordinary gates. The old shadow scored 1/13, add scored 1/1. Add selected eprfs (1,357 estimated extra seconds). The old proposals total at least 6,087 seconds. Unmeasured projects: browser-bridge, k8s-bridge, workspace-bridge, elohim-sdk, doorway, sweettest-check, elohim-placement.

### Evidence and reproduction

The adjacent replay.json contains the ordinary names, raw changed paths, pinned revisions, timing samples and classified candidates under each landing. A null trace reason identifies a reader without automatic execution proof. The manual review on that row records the actual recipe. Empty coverage outside the observed declarations is unmeasured. Submodule internals, undeclared reads, arbitrary shell, cross-file Rust calls, and unsupported feature or target expressions can hide real readers.

Run the adjacent replay.py with a row number, a checkout of that row's head with the recorded submodule pins, a selector checkout at dd16f2e33e, and this handover checkout. It checks the endpoints, old shadow and all four revised CLI modes, and compares their output with the recorded selections. Cost readings use gate-cost.mjs costOf with subjectFallback null, the nearest-rank p90 of up to ten recent successful runs per named gate. Sample counts and missing costs are in replay.json.

GATE_READ_SELECT defaults to off. The Jenkins rung and the ruling on default enablement belong to the integrator and steward.
