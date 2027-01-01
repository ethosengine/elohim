---
epr-habit-version: 1
id: settings-change-by-election
invariant: >
  A setting that can change on a running program changes in one of two ways: its channel elects a
  signed release, or the device's own steward makes a recorded choice inside the range the setting
  declares. Each running program can say, for every such setting, which value is in force, who
  chose it and why. Going back is the same act as going forward and needs no build and no
  restart, except that lowering a protection others rely on is slower by rule.
status: unwired
active: false
checks: []
first_move: >
  Station Mesh-flip: write the steps for genesis/a2o/features/delivery/settings-elected-release.feature
  so that a household elects a changed setting and then reverts it, with every process still running.
refs:
  - "planned check: a2o @concern:settings-change-by-election (genesis/a2o/features/delivery/settings-elected-release.feature and settings-declared-latitude.feature; @wip, no steps yet)"
  - "epic: genesis/docs/superpowers/specs/2026-12-31-settings-as-elected-releases-epic-design.md"
  - "design: genesis/docs/superpowers/specs/2026-12-31-setting-declaration-and-latitude-design.md"
  - "plan: genesis/docs/superpowers/plans/2026-12-31-settings-as-elected-releases-plan.md"
  - "elohim/elohim-storage/src/services/release_adoption/apply.rs (ConfigEprVehicle)"
  - "elohim/elohim-settings/src/runtime_config.rs"
retire-when: >
  when a setting's value has no other home left to change in (no deploy manifest, pipeline
  substitution or compiled flag holds one), so a change made any other way cannot be expressed.
---
DELTA 2026-12-31: declared unwired and inactive. The steward ruled that this epic takes a third active slot; it becomes active when station Third-slot raises the fence from two to three. No evidence yet. Read from source at 58831b1a89, not run: the config-epr release class exists and a test shows a release reaching the settings file, but nothing shows an elected release changing a live setting, and on alpha no peer follows a settings channel.
DELTA 2026-12-31 (cold reads of the two stories, a fresh reader each round; counts are correctness/interpretability/preference): settings-elected-release closed at round 9 (4/5/1, 3/7/2, 1/11/2, 2/5/1, 2/6/1, 3/5/3, 1/7/1, 1/7/3, 0/5/3). settings-declared-latitude closed at round 6 (3/8/3, 1/6/1, 2/10/2, 2/9/2, 1/5/2, 0/7/1); one sentence on what counts as lowering was made clearer after that read. The commit message of 17cc246bd7 says round 5 and is wrong. All correctness findings are resolved. Open and named: how long a trial runs and what healthy means; a doorway is called an address and is also a program; whether anyone but james's peer gives a witness; whether followed channels count among the household's settings; the refusal scenarios look only at james's peer; who picks the one community that decides for a whole machine; no scenario yet for an owner choosing a withdrawn value or a community taking back its own raise; whether removed versions can still be had from another peer; which peer tells matthew his change was refused. Mesh-flip and Two-households settle these when they write the steps.
DELTA 2027-01-01 (protections): the steward said that protection "is a complex systems question", asked what matches the manifesto, and accepted four rules: raising a protection for others can be fast and ends by itself; correcting it for one person it harms can be fast; lowering it for everyone is slow with no emergency road; on your own machine you decide where the risk is only yours. The epic, the design, the latitude story and stations Setting-schemas, Layers-resolved, Step-down-costs-more and Withdrawn-stays-withdrawn now say so, and the invariant says that lowering is slower. Read by fresh readers before commit. Counts are correctness/interpretability/preference, a fresh reader each round. settings-declared-latitude: 0/9/2, 0/4/2, 0/5/1. settings-elected-release, after one changed sentence: 0/3/2. Epic: 0/5/2, 0/5/3. Open and named in the stories: the background about past versions does not concern the protection scenarios; "set" is a common word used as a term; "withdrawing" appears before it is explained; whose note is meant by "its owner"; the word election is only in the tag; how long a trial runs. Coherence, canon and closure reviews: 18, 8, 1, all closed or named as open; the last fix was made after the last read. Still open by the documents' own words: nobody is bound to answer an objection, a correction of the network's own level has no carrier, and two protections with the same effect are limited apart. Nothing is built and no check runs yet.
