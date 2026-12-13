---
epr-stations-version: 1
habit: happ-lineage-migration
version: 1
---

- **HE-T1** — **Task 1 deliverable: `export_records` returns bounded, cursor-resumable pages of the agent's own signed actions with a chain digest, tested in sweettest, and is live on the mesh via a rung-5 coordinator-bundle release (cycle-time row recorded).**

- **HE-T2** — **Task 2 deliverable: `create_commitment` accepts a well-formed `migrates-lineage` and `sunsets-lineage` payload with ≥1 verified signature and refuses malformed ones with a named field; sweettest green; shipped to the mesh's mishpat cell by rung-5 coordinator hot-swap.**

- **HE-T3** — **Task 3 deliverable: a `happ-lineage` manifest validates against the schema only when it carries `migrateFrom`, `lineage` and `path.commitmentCid`; the packager emits it; unit test green.**

- **HE-T4** — **Task 4 deliverable: `verify` accepts a `happ-lineage` release whose `migrateFrom` equals the installed hash and whose path evidence is `active` + unrevoked + quorum-met + same root, and refuses each failure with its named reason; `DnaLineageMismatch` unchanged for every other class; unit tests green.**

- **HE-T5** — **Task 5 deliverable: `install_lineage` installs `elohim@<hash12>` beside `elohim` under the same agent key with the lineage property set, idempotently; verified against the household mesh with `list_apps` showing both apps for one key.**

- **HE-T6** — **Task 6 deliverable: every `call_zome` for a role routes to the role's AUTHORING app id via `LineageRoles`; node-registry is registry-backed; with no window open the mesh behaves byte-for-byte as before (`just gate elohim-storage` green, Act I mesh subset green).**

- **HE-T7** — **Task 7 deliverable: applying a verified `happ-lineage` release on a mesh peer installs v2 beside v1 under the same key, carries every v1 record with a witness, flips the role to authoring-on-v2, and returns a `CarryReceipt` whose `carried == v1_count` and `digest == v1_digest`.**

- **HE-T8** — **Task 8 deliverable: `GET /version` on a dual-celled peer shows the role with both cells, which one authors, under one key; `GET /admin/adoption` names `path not notarized` / `quorum unmet` / `root mismatch` / `lineage mismatch` verbatim as the refusal reason strings the story quotes.**

- **HE-T9** — **Task 9 deliverable: `carry_from` on v2 pulls one bounded page from v1 across cells, re-creates own records natively (same entry hash), held-carries others, commits one witness per page, and returns cursor + digest; sweettest drives it to the end and matches the export digest; CI archives `node-registry-v2.dna`.**

- **HE-T10** — **Task 10 deliverable: `just test mesh @concern:happ-lineage-migration --name '^Station 1'` runs against a mesh where v1 is the baseline, the v2 candidate is minted from `node-registry-v2.happ`, and the harness can notarize/revoke commitments under the steward's key; the fixture converges the fleet to baseline before and after every run (rung 5's lesson, 8181d60a8).**

- **HE-T11** — **Task 11 deliverable: Stations 1, 2, 3, 4, 5, 9, 10 pass on the household mesh in one run (`cucumber-stations-mvp-r<N>.{log,json}` under `genesis/a2o/reports/release-ceremony/<date>/`), the habit atom carries the receipt id, and the epic's §11.2 board flips those rows green.**

- **HE-T12** — **Task 12 deliverable: a record jessica authors on v1 during the window is readable on james's v2 within one sweep interval, held with jessica's signature; the passport reports backward carry unavailable; Station 6 green.**

- **HE-T13** — **Task 13 deliverable: revoking the migration commitment inside its horizon returns every peer to v1 authoring, leaves v2 cells disabled and intact, re-authors james's window-time v2 record on v1 with the same entry hash, reports the rest as pending; Station 7 green.**

- **HE-T14** — **Task 14 deliverable: after fleet convergence and a notarized sunset, every peer seals close→open in order, v1 stays readable, the harness's post-close write on v1 is accepted by the conductor but its carried proof is refused by v2 as "after close" on every peer, and a post-sunset revocation changes nothing; Station 8 green.**

- **HE-T15** — **Task 15 deliverable: a measured yes/no with the diff size, recorded in the epic §9 and §11.**

- **HE-T16** — **Task 16 deliverable: a commitment signed by an agent that is not on the earned roster is refused `quorum_unmet` on every peer; Station 10 arm 1 green.**

- **HE-T17** — **Task 17 deliverable: a path whose `constitution_root` differs from the installed role's is refused `root_mismatch`; Station 10 green.**

- **HE-T18** — **Task 18 deliverable: a neighbour's v1 record is carried into v2 as a held-carry with the courier's witness; default DNA hash unchanged.**

- **HE-T19** — **Task 19 deliverable: a revoked path is refused `path_revoked` on every peer, not only the author's; Station 7's revocation half green.**

- **HE-T20** — **Task 20 deliverable: a retried carry commits no duplicate entries or witnesses; the "one witness per carried entry" property holds under retry.**

- **HE-T21** — **Task 21 deliverable: a receiving peer's integrity validation rejects a lineage commitment whose signers are not on a roster that chains to the declared root; storage's `verify_path` roster check becomes a coherence check over a validated fact.**

- **HE-T22** — **Task 22 deliverable: no agent can revoke or activate a path it did not author or lawfully revoke; storage's lifecycle read becomes a verified fact.**

- **HE-T23** — **Task 23 deliverable: Station 8's "every peer" claim holds — a post-close v1 fact is refused by v2 regardless of which courier carries it.**

- **HE-T24** — **Task 24 deliverable: carrying N records costs O(N) record loads, not O(N²/64); default `node-registry.dna` hash unchanged.**

- **HE-T25** — **Task 25 deliverable: after-close validation is O(1) per witness once the close travels in the witness; hash-moving, lands with Tasks 21–23.**

- **HE-T26** — **Task 26 deliverable: a carry or re-adoption between lineage ends can never re-create a record as the wrong type; the type travels by name.**

- **HE-T27** — **Task 27 deliverable: a non-authoring peer discovers the sunset that names its migration; the sunset arm is live on the canary; Station 8 can seal there.**

- **HE-T28** — **Task 28 deliverable: on the mesh a multi-page carry's second and later pages report `scanned` ≪ the chain length (R1's metric), because the pin actually reaches the zome.**

- **HE-T29** — **Task 29 deliverable: on the household mesh a courier's held view of a neighbour reaches the neighbour's real chain head (the ten-station receipt goes 10/10); the page names which view answered.**

- **HE-T30** — **Task 30 deliverable: `hc-mesh.sh blocks james` lists the BlockSpan rows and the rejected node-registry ops that caused them; after `unblock` and a conductor restart, a node-registry gossip round completes and every peer's storage arc goes FULL on the household mesh (watcher receipt).**

- **HE-T31** — **Task 31 deliverable: two consecutive ten-station runs on a fresh household mesh leave `hc-mesh.sh blocks` empty on all three peers, and a run against a peer with a closed base chain refuses by name at the pre-flight.**

- **HE-T32** — **Task 32 deliverable: on the household mesh a `storage-restart` after a sunset adds no action to the closed v1 chain, and a partitioned space is named in the passport within two probe samples.**

- **HE-T33** — **Task 33 deliverable: a crossing can name its v1; Station 8 seals a run-scoped chain; two consecutive ten-station runs on a fresh household mesh leave every peer's block list empty.**
