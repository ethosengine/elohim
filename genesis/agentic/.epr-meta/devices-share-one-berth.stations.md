---
epr-stations-version: 1
habit: devices-share-one-berth
version: 5
---

- **T0** — the devices-share-one-berth story and habit, born red
  - Create `genesis/a2o/features/devflow/devices-share-one-berth.feature`, tagged
  `@e2e @devflow @concern:devices-share-one-berth @act:host @wip`. It has four scenarios on two
  devices in one container: a held claim refused naming the holder; an offline device read as
  unconfirmed; a simultaneous claim settled once; a revoked device ignored. A fifth scenario,
  tagged `@requires:shem`, runs the first scenario across the two workspaces. Opus authors it,
  then a fresh `blind-reader` with the `a2o-story` profile reviews it until READY.
  - Create `genesis/agentic/.epr-meta/devices-share-one-berth.habit.md` with the invariant, checks
  and retire-when from spec §6. Set `status: red` and `active: false`.
  - Verify: `.claude/scripts/habits-project.py` regenerates `genesis/manifests/habits.yaml`, and
  `--check` passes. The blind reader's verdict is recorded in the item report.

- **T2** — the PeerEndpoint roster row and `epr actor device endpoint`
  - Tests first, in `elohim/epr-rea/src/participants.rs`:
  - `peer_endpoint_signing_message_is_stable`: the message bytes are pinned in a fixture.
  - `peer_endpoint_valid_for_genesis_device` and `peer_endpoint_valid_for_bound_controller`.
  - `peer_endpoint_refused_for_unbound_device` and `peer_endpoint_refused_after_binding_contest`.
  - `newest_peer_endpoint_supersedes`.
  - Implement the variant
  `ParticipantRow::PeerEndpoint { handle, chain_root, device, node_id, nonce, signature }`. Serde
  follows the enum's existing `tag = "kind"` and camelCase.
  - Implement `pub fn admitted_endpoints(rows: &[ParticipantRow], chain_root: &str) -> BTreeMap<String /*node_id*/, String /*device did*/>`.
  It applies the validity rules above, and contested or unbound devices are absent from its result.
  - Add the verb `epr actor device endpoint --node-id <id>` in `elohim/eprfs/epr-cli/src/actor.rs`,
  beside `binding_row` at `:1806`. It signs with this device's key and appends to
  `.eprfs/status/participants/<handle>.jsonl`. Test it in epr-cli: `device_endpoint_appends_one_signed_row`.
  - Verify: `just gate eprfs` passes. The rust-style report shows paydown in `epr-rea` and `epr-cli`.

- **T3** — the eprfs-peer crate: key, endpoint, admission
  - Create `elohim/eprfs/eprfs-peer/` and add it to the workspace `members` in
  `elohim/eprfs/Cargo.toml`. Give it a `.epr-meta` binding `rust-style-strict@1`, a
  `seam-registry.yaml`, and an entry in `seam-catalog.yaml` beside eprfs-serve.
  - Tests first:
  - `key_generated_once_with_mode_0600`.
  - `key_reused_across_restarts`.
  - `key_never_in_debug_output`: the Debug impl is redacted.
  - `admission_maps_node_id_to_device`, built on `admitted_endpoints` from T2.
  - Implement:
  - `pub struct PeerKey`, with `load_or_generate(dir: &Path) -> Result<PeerKey, PeerError>`.
  - `pub struct Admission`, with `from_roster(rows, chain_root) -> Admission`,
  `admits(&self, node: &iroh::NodeId) -> Option<&str>` and `reload(&mut self, rows)`.
  - `pub async fn bind(key: &PeerKey, relay: Option<Url>, alpns: Vec<Vec<u8>>) -> Result<iroh::Endpoint, PeerError>`.
  - Verify: `just gate eprfs` passes, `bash genesis/orchestrator/rust-style.sh --scope elohim/eprfs/eprfs-peer`
  reports strict files with 0 debt, and `seam_matrix_test.py` passes.

- **T4** — the tier ALPN with StewardDevicesGate
  - Tests first, in `eprfs-peer/tests/tier_alpn.rs`, using two in-process endpoints over iroh's
  test relay or direct addresses:
  - `admitted_device_reads_and_diffs_a_root`.
  - `stranger_gets_uniform_refusal_for_held_and_unknown_roots`, mirroring eprfs-serve's
  `an_unadmitted_requester_cannot_distinguish_private_and_unknown_roots`.
  - `contested_device_refused_after_admission_reload`, which covers review focus item 3.
  - Implement:
  - `pub const TIER_ALPN: &[u8] = b"/elohim/eprfs-tier/1.0.0"`.
  - `pub struct StewardDevicesGate`, implementing `eprfs_core::ReachGate`. Its `admit_root` and
  `admit_object` admit only a `Requester::authenticated(device_did, …)` that `Admission` produced.
  - `pub struct TierProtocol`, which implements iroh's `ProtocolHandler` over
  `TierEndpoint<StewardDevicesGate>`. Its frames are length-prefixed dag-cbor of eprfs-serve's
  existing request and answer types. Where those types lack `Serialize`/`Deserialize`, derive
  them in their home crate; that touch must pay down one finding.
  - Verify: `just gate eprfs` passes, including the existing `eprfs-serve/tests/endpoint.rs`,
  which must be unchanged.

- **T5** — channel tree, signed heads, gossip and `epr flow fold`
  - Tests first, in `eprfs-peer`:
  - `channel_tree_holds_only_allowed_kinds`, which covers review focus item 5.
  - `head_signature_verifies_against_device_did` and `forged_head_dropped_and_counted`.
  - `lower_seq_head_refused_as_rollback`, which covers review focus item 4.
  - `fold_is_idempotent_by_event_cid`.
  - `fold_records_via_device_provenance`.
  - `folding_a_newer_head_reannounces_with_updated_ack`: after folding B's head with seq `s`, A's
  next head carries `folded[B] == s`.
  - Implement:
  - `pub fn project_channel(store: &SidecarFlowStore, allow: &CrossingAllowList) -> Result<BlobCid, PeerError>`.
  - `pub struct ChannelHead { device, root, seq, at, folded: BTreeMap<String, u64>, signature }`,
  with `sign(...)` and `verify(&self, device_did: &str) -> Result<(), PeerError>`. `folded` is
  inside the signed bytes.
  - `pub struct HeadTable`: per device, the last folded `seq`, `root`, head `at`, its `folded`
  vector, and the local `folded_at`. It is persisted as JSON under the peer state dir, and T6
  reads it.
  - `pub fn topic_for(chain_root: &str) -> iroh_gossip::proto::TopicId`, which is blake3 of
  `"elohim/steward-channel/1/" ‖ chain_root`.
  - `pub struct Channel`, holding announce, debounce (1 s), re-announce (30 s) and a per-device
  last-folded `(seq, root)`.
  - Read the allow-list from `pool-policy.json` at `berth.channel.crosses`.
  - Add the verbs `epr peer serve`, `epr peer status` and `epr flow fold --from <device> --root <cid>`
  in epr-cli. The fold verb appends events through `SidecarFlowStore::transaction`
  (`elohim/epr-rea/src/store.rs:224`).
  - Verify: `just gate eprfs` passes. A two-daemon smoke in one container (two `XDG_CONFIG_HOME`s,
  two `BERTH_DIR`s, two fixture device keys bound under a test roster) shows each side's
  `epr peer status` listing the other's head within 5 s.

- **T6** — steward-scoped resources and the lease view
  - Tests first, in Rust (`eprfs-peer`, or `epr-cli` if the fold lives there):
  `steward_lease_view` covers six cases:
  - Every other device's head acknowledges the claim's seq: the lease is `Effective`.
  - A device has not acknowledged: `Pending` before `confirm_wait_s` has passed, then
  `Unconfirmed { device, last_seen }`. This is review focus item 1.
  - A folded overlapping lease: `HeldBy { device, session, since }`.
  - A concurrent pair: the tie-break holds and both sides compute the same winner. This is review
  focus item 2.
  - A folded lease from a device whose binding is contested is ignored (spec §3.1, amended).
  - No other admitted device: `Effective` at once.
  - Implement `pub fn steward_lease_view(own: &[LeaseEvent], folded: &[LeaseEvent], heads: &HeadTable, admitted: &Admission, now, confirm_wait_s) -> BTreeMap<Resource, LeaseVerdict>`.
  Expose it as `epr peer leases --json`. A berth claim polls it, in-process or at short intervals,
  until the verdict leaves `Pending` or `confirm_wait_s` (10 s, `berth.channel.confirm_wait_s`) has
  passed.
  - In `genesis/agentic/bin/berth`:
  - Resources declared `scope: steward` in `pool-policy.json` call `epr peer leases --json` on
  claim and on `owner-check`.
  - `Unconfirmed` and `HeldBy` exit 3 with the spec's wording.
  - `--offline-ok` takes the lease and writes `kind: override`.
  - With no other admitted device, the lease is effective at once.
  - Tests in `berth_test.py` use a stub `epr`:
  `test_steward_claim_unconfirmed_names_device`, `test_steward_claim_held_names_holder`,
  `test_offline_ok_writes_override`, `test_single_device_steward_claim_effective` and
  `test_container_scope_never_calls_peer`.
  - Declare `dev-integration`, `jenkins-dispatch`, `alpha-fleet` and the `lane:` prefix as
  `scope: steward` in `genesis/agentic/pool-policy.json`. Set `berth.channel.freshness_s: 90` and `berth.channel.confirm_wait_s: 10`.
  - Verify: `python3 -m unittest genesis.agentic.berth_test` passes, `just gate eprfs` passes, and
  the orchestrator gate passes (`pool-policy.json` is shared with `rust-toolchain-pin.test.mjs`).

- **T7** — integration through the channel: pre-push, build tags, status
  - `.husky/pre-push.bash`, for a push to `dev` or `main`:
  - Run `berth claim dev-integration --class verify --ttl 1800` before the gates, and release it
  on exit (trap).
  - Exit 3 refuses the push and prints berth's reason line.
  - Exit 4 (no session) proceeds unleased and says so.
  - A `[build:edge]` in the pushed commits also needs `alpha-fleet`; any `[build:*]` also needs
  `jenkins-dispatch`.
  - `berth status` adds a section for other devices: moorings, steward leases and lane claims.
  - Tests use the pre-push harness pattern the hook already has (find it under `.husky/` or
  `genesis/orchestrator/*.test.mjs`): `prepush_refuses_while_peer_holds_dev_integration`,
  `prepush_releases_on_gate_failure` and `build_edge_requires_alpha_fleet`.
  - Verify: the hook tests pass, and the a2o scenarios from T0 lose `@wip` and pass with
  `cd genesis/a2o && pnpm exec cucumber-js --tags '@concern:devices-share-one-berth and not @requires:shem'`.
  Add a DELTA to the habit atom. It flips green only on the T8 receipt.

- **T8** — the cross-workspace receipt @requires:shem
  - Add a devfile command `peer-serve`, on demand and never in postStart, to both workspace devfiles.
  - On each workspace: `epr actor device endpoint`, then commit and push the roster row, then
  `epr peer serve`.
  - Run the `@requires:shem` scenario. Store the receipt under
  `genesis/a2o/reports/recovery/devices-share-one-berth/`.
  - Verify: the graduation trigger in spec §1 holds as written. The habit flips green with the
  receipt as its evidence.

- **Crossing-drop-seen** — an event a receiver's allow-list refuses is counted and shown on both ends, and is not lost

  Verify: with a receiver whose allow-list lacks a kind, a sender's event of that kind shows as dropped in `epr peer status` on both devices, and is folded when the allow-list is refreshed, with no re-post.

- **Daemon-policy-current** — a peer daemon's loaded rules are the checkout's policy, or status says they differ

  Verify: `just status device` on a device whose daemon holds an older copy of the policy than its checkout prints the difference and its cure.

- **DoD-5** — the sessions do not collide: every landing that touches `genesis/orchestrator`, `elohim/eprfs` or `elohim/ark` is announced one line ahead, and no landing dispatches Edge by accident

- **Row-30** — a `berth say` note that did not cross is queued and retried, not dropped

- **GS-4** — a space's boundary node is addressed by its content, holds the steward's consent clause for the kinds of record it covers, and each device reports the boundary version it has applied against the newest it holds

  Verify: a change to the boundary made on one device is reported as pending on the others until they accept the tending that introduced it, and a boundary version that arrives without an accepted tending is not applied. The channel's list is produced from the boundary's clauses, and a hand edit to it is detected.

- **GS-5b** — the peer link's serving scope classifies a space's root, refuses a root outside the asking device's boundary, and spaces that share the same holders are announced under one head

  Verify: an admitted device asking for a space root outside its boundary is refused with a typed reason. After a second space is created for the same three devices, each device still announces one head per interval.

- **GS-7** — a test runs peer daemons under two different chain roots in one container, each admitting only its own devices

  Verify: two daemons under two chain roots run in one container, each folds its own siblings' heads and neither admits a device of the other root.

- **Refusal-coverage** — A complete lease refusal summary distinguishes unrelated overflow from a hidden lease refusal

  Verify: New and legacy peers, unknown events, explicit refusals and overflow under @concern:devices-share-one-berth

- **Lane-presence** — Only always-on devices land directly and sometimes-on silence leaves dev-integration available

  Verify: Show stable role activation, late replies, two claimants, a restart and a normal gated handoff under @concern:devices-share-one-berth

- **Lane-revision** — Peers can safely change landing roles repeatedly while ordinary work continues

  After: Lane-presence

  Verify: Reject partial transitions, stale epochs and racing renewals across restart, then activate twice on a fixture roster.

- **Landing-coordination** — Agents agree on an advisory integration order and share gate work before a deliberate landing

  Verify: Simulate concurrent candidates, a changing base and offline participants without granting permission to push.
